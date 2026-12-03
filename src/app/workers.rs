//! 【Worker 编排】【生命周期与回传协调】处理 `agy-tui worker` 控制命令（spawn/send/list/status/cancel/close）、
//! 创建者会话自动识别、侧边栏 Worker 快照聚合以及 Worker Turn 结束自动将最后一条正文回复给创建者。

use std::collections::{HashSet, VecDeque};
use std::time::Instant;

use crate::acp::AcpCommand;
use crate::background::BackgroundTracker;
use crate::input::InputEditor;
use crate::transcript::Transcript;
use crate::worker::{
    WorkerControlCall, WorkerPermissionPolicy, WorkerRpcRequest, WorkerRpcResponse,
    parse_worker_slot_key, resolve_acp_spec, worker_slot_key,
};

use super::session_slot::{SessionSlot, WorkerMeta};
use super::{App, QueuedMessage};

impl App {
    /// 按 `backend_id` 查找对应的 ACP 客户端（`0` 指向宿主默认客户端，`>0` 指向 Worker 独立后端）。
    ///
    /// 参数:
    /// - `backend_id`: ACP 后端编号
    ///
    /// 返回:
    /// - 找到时返回 `Some(&AcpClient)`
    pub(super) fn client_for_backend(&self, backend_id: u64) -> Option<&crate::acp::AcpClient> {
        if backend_id == 0 {
            self.client.as_ref()
        } else {
            self.workers.clients.get(&backend_id)
        }
    }

    /// 返回当前前台会话所绑定的 ACP 客户端。
    ///
    /// 返回:
    /// - 前台会话对应的 `Option<&AcpClient>`
    pub(super) fn active_client(&self) -> Option<&crate::acp::AcpClient> {
        self.client_for_backend(self.active_backend_id)
    }

    /// 返回当前前台会话的唯一槽位键（Worker 返回 `worker:<id>`，普通会话返回其 `session_id`）。
    ///
    /// 返回:
    /// - 存在标识时返回 `Some(String)`
    pub(super) fn active_slot_key(&self) -> Option<String> {
        if let Some(w) = &self.active_worker {
            return Some(worker_slot_key(&w.worker_id));
        }
        self.transcript.session_id.clone()
    }

    /// 【Worker 编排】【处理控制请求】接收本地控制端口转发的 `agy-tui worker` 子命令并即时或异步回复。
    ///
    /// 参数:
    /// - `call`: 包含请求载荷与 `oneshot` 回复通道的调用项
    pub fn handle_worker_control_call(&mut self, call: WorkerControlCall) {
        let WorkerControlCall { request, reply } = call;
        match request {
            WorkerRpcRequest::Spawn {
                cwd,
                acp,
                model,
                effort,
                mode,
                name,
                prompt,
                permission,
                oneshot,
                wait,
                parent_session_id,
                depth,
            } => {
                self.handle_worker_spawn(
                    cwd,
                    acp,
                    model,
                    effort,
                    mode,
                    name,
                    prompt,
                    permission,
                    oneshot,
                    wait,
                    parent_session_id,
                    depth,
                    reply,
                );
            }
            WorkerRpcRequest::Send {
                target,
                prompt,
                wait,
            } => {
                self.handle_worker_send(&target, prompt, wait, reply);
            }
            WorkerRpcRequest::List => {
                let workers = self.collect_worker_summaries(false);
                let msg = if workers.is_empty() {
                    "当前暂无 Worker 会话".into()
                } else {
                    format!("共 {} 个 Worker 会话", workers.len())
                };
                let _ = reply.send(WorkerRpcResponse::Ok {
                    message: msg,
                    worker: None,
                    workers,
                    reply: None,
                });
            }
            WorkerRpcRequest::Status {
                target,
                include_last,
            } => {
                let resp = match self.find_worker_slot_key(&target) {
                    Some(slot_key) => match self.worker_summary_for_key(&slot_key, include_last) {
                        Some(summary) => WorkerRpcResponse::Ok {
                            message: String::new(),
                            worker: Some(Box::new(summary)),
                            workers: Vec::new(),
                            reply: None,
                        },
                        None => WorkerRpcResponse::Err {
                            message: format!("未找到 Worker: {target}"),
                        },
                    },
                    None => WorkerRpcResponse::Err {
                        message: format!("未找到 Worker: {target}"),
                    },
                };
                let _ = reply.send(resp);
            }
            WorkerRpcRequest::Cancel { target } => {
                let resp = self.cancel_worker(&target);
                let _ = reply.send(resp);
            }
            WorkerRpcRequest::Close { target, all } => {
                let resp = self.close_workers(target.as_deref(), all);
                let _ = reply.send(resp);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_worker_spawn(
        &mut self,
        cwd: String,
        acp: Option<String>,
        model: Option<String>,
        effort: Option<String>,
        mode: Option<String>,
        name: Option<String>,
        prompt: Option<String>,
        permission: WorkerPermissionPolicy,
        oneshot: bool,
        wait: bool,
        parent_session_id: Option<String>,
        caller_depth: usize,
        reply: tokio::sync::oneshot::Sender<WorkerRpcResponse>,
    ) {
        // 1. 校验嵌套深度与并发存活 Worker 上限
        let next_depth = caller_depth.saturating_add(1);
        if next_depth > self.workers.max_depth {
            let _ = reply.send(WorkerRpcResponse::Err {
                message: format!(
                    "超过 Worker 最大嵌套派生深度限制（max_depth={}）",
                    self.workers.max_depth
                ),
            });
            return;
        }
        let alive_count = self.count_alive_workers();
        if alive_count >= self.workers.max_workers {
            let _ = reply.send(WorkerRpcResponse::Err {
                message: format!(
                    "存活 Worker 数量已达上限（max_workers={}），请先 close 已完成的 Worker",
                    self.workers.max_workers
                ),
            });
            return;
        }

        // 2. 解析创建者会话、ACP 协议预设并分配唯一 Worker 标识
        let parent_key = self.resolve_parent_session_key(parent_session_id.as_deref());
        let resolved_acp = resolve_acp_spec(acp.as_deref(), &self.workers.default_acp_cmd);
        let (worker_id, default_name) = self.workers.alloc_worker_id();
        let worker_name = name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or(default_name);
        let slot_key = worker_slot_key(&worker_id);

        // 3. 拉起独立 ACP 后端子进程
        let backend_id = match self.workers.spawn_backend(
            resolved_acp.program,
            resolved_acp.args,
            cwd.clone(),
            slot_key.clone(),
            next_depth,
        ) {
            Ok(id) => id,
            Err(err) => {
                let _ = reply.send(WorkerRpcResponse::Err {
                    message: format!("启动 Worker ACP 后端失败: {err}"),
                });
                return;
            }
        };

        // 4. 在并行会话池中建立独立 Worker 槽位（首条任务排队等待 SessionReady 与模型配置生效）
        let mut queued_messages = VecDeque::new();
        if let Some(text) = prompt.filter(|p| !p.trim().is_empty()) {
            queued_messages.push_back(QueuedMessage {
                text,
                images: Vec::new(),
                already_displayed: false,
            });
        }
        let fallback_model = model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| "连接中…".into());
        let meta = WorkerMeta {
            worker_id: worker_id.clone(),
            name: worker_name.clone(),
            parent_session_id: parent_key,
            acp_label: resolved_acp.label,
            acp_cmd: resolved_acp.raw_cmd,
            requested_model: model.filter(|s| !s.trim().is_empty()),
            requested_effort: effort.filter(|s| !s.trim().is_empty()),
            requested_mode: mode.filter(|s| !s.trim().is_empty()),
            permission_policy: permission,
            oneshot,
            depth: next_depth,
            pending_config_acks: 0,
            closed: false,
            turns_completed: 0,
            last_reply: None,
            last_error: None,
        };
        let mut transcript = Transcript::new();
        transcript.title = Some(worker_name.clone());
        let slot = SessionSlot {
            session_id: String::new(),
            backend_id,
            worker: Some(meta),
            cwd,
            transcript,
            editor: InputEditor::new(),
            pending_images: Vec::new(),
            image_seq: 0,
            config_options: Vec::new(),
            modes: Vec::new(),
            current_mode: "default".into(),
            fallback_model_name: fallback_model,
            background: BackgroundTracker::default(),
            subagents: self.subagents.fresh_with_same_root(),
            todo_call_ids: HashSet::new(),
            todo_bar_expanded: true,
            busy: false,
            queued_messages,
            in_flight_prompts: Vec::new(),
            async_turn_last_event: None,
            async_turn_saw_usage: false,
            connecting: true,
            pending_resume: None,
            scroll: 0,
            auto_follow: true,
            permission: None,
            elicitation: None,
            has_unread_done: false,
            last_activity_at: Instant::now(),
            updated_at: chrono::Utc::now().to_rfc3339(),
        };
        self.parallel_sessions.insert(slot_key.clone(), slot);
        self.toast(format!("已创建 Worker：{worker_name} ({worker_id})"), false);

        if wait {
            self.workers
                .wait_replies
                .entry(worker_id)
                .or_default()
                .push(reply);
        } else {
            let summary = self.worker_summary_for_key(&slot_key, false).map(Box::new);
            let _ = reply.send(WorkerRpcResponse::Ok {
                message: format!("已创建 Worker {worker_id} ({worker_name})"),
                worker: summary,
                workers: Vec::new(),
                reply: None,
            });
        }
    }

    fn handle_worker_send(
        &mut self,
        target: &str,
        prompt: String,
        wait: bool,
        reply: tokio::sync::oneshot::Sender<WorkerRpcResponse>,
    ) {
        let Some(slot_key) = self.find_worker_slot_key(target) else {
            let _ = reply.send(WorkerRpcResponse::Err {
                message: format!("未找到 Worker: {target}"),
            });
            return;
        };
        let worker_id = parse_worker_slot_key(&slot_key)
            .unwrap_or(target)
            .to_string();

        // 1. 若目标 Worker 正位于前台，直接复用前台发送/排队逻辑
        if self.active_slot_key().as_deref() == Some(slot_key.as_str()) {
            if self.active_worker.as_ref().is_some_and(|w| w.closed) {
                let _ = reply.send(WorkerRpcResponse::Err {
                    message: format!("Worker {worker_id} 已关闭，无法继续发送指令"),
                });
                return;
            }
            if self.is_generating()
                || self.connecting
                || self
                    .active_worker
                    .as_ref()
                    .is_some_and(|w| w.pending_config_acks > 0)
            {
                self.queued_messages.push_back(QueuedMessage {
                    text: prompt,
                    images: Vec::new(),
                    already_displayed: false,
                });
            } else {
                self.dispatch_prompt(QueuedMessage {
                    text: prompt,
                    images: Vec::new(),
                    already_displayed: false,
                });
            }
        } else if let Some(slot) = self.parallel_sessions.get_mut(&slot_key) {
            // 2. 目标 Worker 在后台槽位中：压入队列并在就绪空闲时立即派发
            if slot.worker.as_ref().is_some_and(|w| w.closed) {
                let _ = reply.send(WorkerRpcResponse::Err {
                    message: format!("Worker {worker_id} 已关闭，无法继续发送指令"),
                });
                return;
            }
            slot.queued_messages.push_back(QueuedMessage {
                text: prompt,
                images: Vec::new(),
                already_displayed: false,
            });
            self.dispatch_background_queued_prompts();
        } else {
            let _ = reply.send(WorkerRpcResponse::Err {
                message: format!("未找到 Worker: {target}"),
            });
            return;
        }

        if wait {
            self.workers
                .wait_replies
                .entry(worker_id)
                .or_default()
                .push(reply);
        } else {
            let summary = self.worker_summary_for_key(&slot_key, false).map(Box::new);
            let _ = reply.send(WorkerRpcResponse::Ok {
                message: format!("已向 Worker {worker_id} 投递指令"),
                worker: summary,
                workers: Vec::new(),
                reply: None,
            });
        }
    }

    fn cancel_worker(&mut self, target: &str) -> WorkerRpcResponse {
        let Some(slot_key) = self.find_worker_slot_key(target) else {
            return WorkerRpcResponse::Err {
                message: format!("未找到 Worker: {target}"),
            };
        };
        if self.active_slot_key().as_deref() == Some(slot_key.as_str()) {
            self.cancel_turn();
            return WorkerRpcResponse::Ok {
                message: format!("已发送中断信号给 Worker {target}"),
                worker: self.worker_summary_for_key(&slot_key, false).map(Box::new),
                workers: Vec::new(),
                reply: None,
            };
        }
        if let Some(slot) = self.parallel_sessions.get_mut(&slot_key) {
            slot.queued_messages.clear();
            let backend_id = slot.backend_id;
            let sid = slot.session_id.clone();
            if !sid.is_empty()
                && let Some(client) = self.client_for_backend(backend_id)
            {
                client.send(AcpCommand::Cancel { session_id: sid });
            }
            return WorkerRpcResponse::Ok {
                message: format!("已发送中断信号给 Worker {target}"),
                worker: self.worker_summary_for_key(&slot_key, false).map(Box::new),
                workers: Vec::new(),
                reply: None,
            };
        }
        WorkerRpcResponse::Err {
            message: format!("未找到 Worker: {target}"),
        }
    }

    fn close_workers(&mut self, target: Option<&str>, all: bool) -> WorkerRpcResponse {
        let keys: Vec<String> = if all {
            self.all_worker_slot_keys()
        } else if let Some(t) = target {
            match self.find_worker_slot_key(t) {
                Some(k) => vec![k],
                None => {
                    return WorkerRpcResponse::Err {
                        message: format!("未找到 Worker: {t}"),
                    };
                }
            }
        } else {
            return WorkerRpcResponse::Err {
                message: "请指定 Worker ID/名称或 --all".into(),
            };
        };

        let mut closed_ids = Vec::new();
        for key in keys {
            if let Some(wid) = self.close_single_worker(&key, true) {
                closed_ids.push(wid);
            }
        }
        if closed_ids.is_empty() {
            return WorkerRpcResponse::Ok {
                message: "当前没有可关闭的 Worker".into(),
                worker: None,
                workers: Vec::new(),
                reply: None,
            };
        }
        let msg = format!("已关闭 Worker: {}", closed_ids.join(", "));
        self.toast(msg.clone(), false);
        WorkerRpcResponse::Ok {
            message: msg,
            worker: None,
            workers: Vec::new(),
            reply: None,
        }
    }

    /// 关闭指定 Worker 的独立 ACP 后端进程，并按 `remove_slot` 决定移除槽位或保留只读记录。
    ///
    /// 参数:
    /// - `slot_key`: Worker 槽位键（`worker:<id>`）
    /// - `remove_slot`: `true` 表示彻底移除；`false` 表示保留为只读已关闭记录（用于 `--oneshot`）
    ///
    /// 返回:
    /// - 成功处理的 `worker_id`
    pub(super) fn close_single_worker(&mut self, slot_key: &str, remove_slot: bool) -> Option<String> {
        let wid = parse_worker_slot_key(slot_key)?.to_string();
        self.workers.resolve_waiters(
            &wid,
            WorkerRpcResponse::Err {
                message: format!("Worker {wid} 已在完成前关闭"),
            },
        );
        if self.active_slot_key().as_deref() == Some(slot_key) {
            let backend_id = self.active_backend_id;
            self.workers.close_backend(backend_id);
            if let Some(w) = &mut self.active_worker {
                w.closed = true;
            }
            self.busy = false;
            self.connecting = false;
            self.in_flight_prompts.clear();
            self.queued_messages.clear();
            self.permission = None;
            self.elicitation = None;
            if remove_slot {
                // 若正在前台查看被显式关闭的 Worker，自动切回其创建者或任意非 Worker 会话
                let fallback = self
                    .active_worker
                    .as_ref()
                    .map(|w| w.parent_session_id.clone())
                    .filter(|p| !p.is_empty() && self.parallel_sessions.contains_key(p))
                    .or_else(|| {
                        self.parallel_sessions
                            .keys()
                            .find(|k| parse_worker_slot_key(k).is_none())
                            .cloned()
                    });
                self.active_worker = None;
                self.active_backend_id = 0;
                if let Some(target_key) = fallback
                    && let Some(slot) = self.parallel_sessions.remove(&target_key)
                {
                    self.restore_session_slot(slot);
                }
            }
            return Some(wid);
        }

        if remove_slot {
            if let Some(slot) = self.parallel_sessions.remove(slot_key) {
                self.workers.close_backend(slot.backend_id);
                return Some(wid);
            }
        } else if let Some(slot) = self.parallel_sessions.get_mut(slot_key) {
            let backend_id = slot.backend_id;
            if let Some(w) = &mut slot.worker {
                w.closed = true;
            }
            slot.busy = false;
            slot.connecting = false;
            slot.in_flight_prompts.clear();
            slot.queued_messages.clear();
            slot.permission = None;
            slot.elicitation = None;
            self.workers.close_backend(backend_id);
            return Some(wid);
        }
        None
    }
}

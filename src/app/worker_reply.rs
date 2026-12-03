//! 【Worker 编排】【回传与状态聚合】负责 Worker Turn 结束自动提取最后一条正文回传创建者、
//! 创建者会话反推、Worker 查询摘要与右侧边栏独立分区数据聚合。

use crate::transcript::short_id;
use crate::worker::{WorkerRpcResponse, WorkerSummary, parse_worker_slot_key, worker_slot_key};

use super::session_slot::{
    SessionLiveStatus, SidebarWorkerItem, has_active_command_tool, last_turn_assistant_text,
};
use super::{App, QueuedMessage};

impl App {
    /// 【Worker 编排】【Turn 结束自动回传创建者】提取本轮最后一条助手正文，唤醒 `--wait` 等待者或回传创建者会话。
    ///
    /// 参数:
    /// - `slot_key`: 完成本轮的 Worker 槽位键
    /// - `stop_reason`: ACP 结束原因（`end_turn` / `rejected` / `cancelled` 等）
    /// - `error_msg`: 失败时的错误信息（成功时为 `None`）
    pub(super) fn on_worker_turn_finished(
        &mut self,
        slot_key: &str,
        stop_reason: &str,
        error_msg: Option<&str>,
    ) {
        let lower_stop = stop_reason.trim().to_ascii_lowercase();
        if matches!(lower_stop.as_str(), "cancelled" | "canceled") {
            if let Some(wid) = parse_worker_slot_key(slot_key) {
                self.workers.resolve_waiters(
                    wid,
                    WorkerRpcResponse::Err {
                        message: format!("Worker {wid} 本轮任务已中断"),
                    },
                );
            }
            return;
        }

        let is_fg = self.active_slot_key().as_deref() == Some(slot_key);
        let (worker_id, name, parent_key, acp_label, model_label, oneshot, reply_text) = if is_fg {
            let text = last_turn_assistant_text(&self.transcript);
            let model_label = self.model_label();
            let Some(w) = self.active_worker.as_mut() else {
                return;
            };
            w.turns_completed = w.turns_completed.saturating_add(1);
            if let Some(err) = error_msg {
                w.last_error = Some(err.to_string());
            } else {
                w.last_error = None;
                if let Some(t) = &text {
                    w.last_reply = Some(t.clone());
                }
            }
            (
                w.worker_id.clone(),
                w.name.clone(),
                w.parent_session_id.clone(),
                w.acp_label.clone(),
                model_label,
                w.oneshot,
                text,
            )
        } else {
            let Some(slot) = self.parallel_sessions.get_mut(slot_key) else {
                return;
            };
            let text = last_turn_assistant_text(&slot.transcript);
            let model_label = slot.model_label();
            let Some(w) = slot.worker.as_mut() else {
                return;
            };
            w.turns_completed = w.turns_completed.saturating_add(1);
            if let Some(err) = error_msg {
                w.last_error = Some(err.to_string());
            } else {
                w.last_error = None;
                if let Some(t) = &text {
                    w.last_reply = Some(t.clone());
                }
            }
            (
                w.worker_id.clone(),
                w.name.clone(),
                w.parent_session_id.clone(),
                w.acp_label.clone(),
                model_label,
                w.oneshot,
                text,
            )
        };

        let body = if let Some(err) = error_msg {
            format!("执行失败: {err}")
        } else {
            reply_text
                .clone()
                .unwrap_or_else(|| "（本轮未产生助手正文回复）".into())
        };
        let status_word = if error_msg.is_some() {
            "failed"
        } else {
            "completed"
        };

        // 1. 若有 `--wait` 同步等待者，直接返回正文结果而不重复向创建者推送
        let summary = self.worker_summary_for_key(slot_key, true).map(Box::new);
        let wait_resp = if let Some(err) = error_msg {
            WorkerRpcResponse::Err {
                message: format!("Worker {worker_id} ({name}) 执行失败: {err}"),
            }
        } else {
            WorkerRpcResponse::Ok {
                message: format!("Worker {worker_id} ({name}) 已完成"),
                worker: summary,
                workers: Vec::new(),
                reply: Some(body.clone()),
            }
        };
        let consumed_by_waiter = self.workers.resolve_waiters(&worker_id, wait_resp);

        // 2. 异步模式：将本轮最后一条正文封装为回执投递给创建者会话（空闲立即唤醒，忙碌自动排队）
        if !consumed_by_waiter && !parent_key.is_empty() {
            let envelope = format!(
                "[Worker 回复] name={name} id={worker_id} acp={acp_label} model={model_label} status={status_word}\n{body}"
            );
            let delivered = self.deliver_reply_to_parent(&parent_key, envelope);
            if delivered {
                self.toast(format!("Worker [{name}] 已完成并回复创建者"), false);
            }
        }

        // 3. 若标记了 `--oneshot`，释放子进程但保留只读记录供侧栏点击复盘
        if oneshot {
            self.close_single_worker(slot_key, false);
        }
    }

    /// 将 Worker 完成回执投递到创建者会话（支持创建者在前台、后台并行池或本身也是父 Worker）。
    ///
    /// 参数:
    /// - `parent_key`: 创建者会话 ID 或槽位键
    /// - `message`: 封装后的 Worker 回复文本
    ///
    /// 返回:
    /// - 成功投递或入队返回 `true`
    pub(super) fn deliver_reply_to_parent(&mut self, parent_key: &str, message: String) -> bool {
        // 1. 创建者当前位于前台
        if self.active_slot_key().as_deref() == Some(parent_key)
            || self.transcript.session_id.as_deref() == Some(parent_key)
        {
            if self.is_generating() || self.connecting {
                self.queued_messages.push_back(QueuedMessage {
                    text: message,
                    images: Vec::new(),
                    already_displayed: false,
                });
            } else {
                self.dispatch_prompt(QueuedMessage {
                    text: message,
                    images: Vec::new(),
                    already_displayed: false,
                });
            }
            return true;
        }
        // 2. 创建者停泊在后台并行池中
        if let Some(slot) = self.parallel_sessions.get_mut(parent_key) {
            slot.queued_messages.push_back(QueuedMessage {
                text: message,
                images: Vec::new(),
                already_displayed: false,
            });
            self.dispatch_background_queued_prompts();
            return true;
        }
        false
    }

    /// 结合显式 `--parent` / 环境变量与进行中的命令工具调用，精确解析创建者会话键。
    ///
    /// 参数:
    /// - `explicit`: 显式传入的父会话 ID 或 `AGY_TUI_SESSION_ID`
    ///
    /// 返回:
    /// - 创建者的唯一会话键
    pub(super) fn resolve_parent_session_key(&self, explicit: Option<&str>) -> String {
        if let Some(raw) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
            return raw.to_string();
        }
        // 1. 在所有非 Worker 会话中查找正在执行命令类工具的会话，唯一命中即精准归属
        let mut active_exec: Vec<String> = Vec::new();
        if self.active_worker.is_none()
            && has_active_command_tool(&self.transcript)
            && let Some(sid) = &self.transcript.session_id
        {
            active_exec.push(sid.clone());
        }
        for (key, slot) in &self.parallel_sessions {
            if slot.worker.is_none() && has_active_command_tool(&slot.transcript) {
                active_exec.push(key.clone());
            }
        }
        if active_exec.len() == 1 {
            return active_exec.remove(0);
        }
        // 2. 其次回退至当前前台会话，或池中首个普通会话
        if let Some(key) = self.active_slot_key() {
            return key;
        }
        self.parallel_sessions
            .keys()
            .find(|k| parse_worker_slot_key(k).is_none())
            .cloned()
            .unwrap_or_default()
    }

    /// 按 `worker_id` 或名称查找对应槽位键（覆盖前台与后台并行池）。
    pub(super) fn find_worker_slot_key(&self, target: &str) -> Option<String> {
        let needle = target.trim();
        if needle.is_empty() {
            return None;
        }
        if let Some(w) = &self.active_worker
            && (w.worker_id.eq_ignore_ascii_case(needle) || w.name.eq_ignore_ascii_case(needle))
        {
            return Some(worker_slot_key(&w.worker_id));
        }
        for (key, slot) in &self.parallel_sessions {
            if let Some(w) = &slot.worker
                && (w.worker_id.eq_ignore_ascii_case(needle) || w.name.eq_ignore_ascii_case(needle))
            {
                return Some(key.clone());
            }
        }
        None
    }

    pub(super) fn all_worker_slot_keys(&self) -> Vec<String> {
        let mut keys = Vec::new();
        if let Some(w) = &self.active_worker {
            keys.push(worker_slot_key(&w.worker_id));
        }
        for (key, slot) in &self.parallel_sessions {
            if slot.worker.is_some() {
                keys.push(key.clone());
            }
        }
        keys
    }

    pub(super) fn count_alive_workers(&self) -> usize {
        let fg = usize::from(self.active_worker.as_ref().is_some_and(|w| !w.closed));
        let bg = self
            .parallel_sessions
            .values()
            .filter(|s| s.worker.as_ref().is_some_and(|w| !w.closed))
            .count();
        fg + bg
    }

    pub(super) fn collect_worker_summaries(&self, include_last: bool) -> Vec<WorkerSummary> {
        let mut out: Vec<WorkerSummary> = self
            .all_worker_slot_keys()
            .into_iter()
            .filter_map(|k| self.worker_summary_for_key(&k, include_last))
            .collect();
        out.sort_by(|a, b| a.worker_id.cmp(&b.worker_id));
        out
    }

    pub(super) fn worker_summary_for_key(
        &self,
        slot_key: &str,
        include_last: bool,
    ) -> Option<WorkerSummary> {
        if self.active_slot_key().as_deref() == Some(slot_key) {
            let w = self.active_worker.as_ref()?;
            let status = if w.closed {
                "closed"
            } else {
                live_status_code(self.current_session_live_status())
            };
            return Some(WorkerSummary {
                worker_id: w.worker_id.clone(),
                name: w.name.clone(),
                status: status.into(),
                acp: w.acp_label.clone(),
                acp_cmd: w.acp_cmd.clone(),
                model: self.model_label(),
                cwd: self.cwd.clone(),
                parent_session_id: w.parent_session_id.clone(),
                session_id: self.transcript.session_id.clone(),
                permission: w.permission_policy,
                oneshot: w.oneshot,
                depth: w.depth,
                turns_completed: w.turns_completed,
                last_reply: include_last.then(|| w.last_reply.clone()).flatten(),
                last_error: w.last_error.clone(),
            });
        }
        let slot = self.parallel_sessions.get(slot_key)?;
        let w = slot.worker.as_ref()?;
        let status = if w.closed {
            "closed"
        } else {
            live_status_code(slot.live_status())
        };
        Some(WorkerSummary {
            worker_id: w.worker_id.clone(),
            name: w.name.clone(),
            status: status.into(),
            acp: w.acp_label.clone(),
            acp_cmd: w.acp_cmd.clone(),
            model: slot.model_label(),
            cwd: slot.cwd.clone(),
            parent_session_id: w.parent_session_id.clone(),
            session_id: (!slot.session_id.is_empty()).then(|| slot.session_id.clone()),
            permission: w.permission_policy,
            oneshot: w.oneshot,
            depth: w.depth,
            turns_completed: w.turns_completed,
            last_reply: include_last.then(|| w.last_reply.clone()).flatten(),
            last_error: w.last_error.clone(),
        })
    }

    /// 构造右侧边栏「Workers」独立分区的实时展示列表（按 待输入 > 运行中 > 已完成 > 空闲 > 已关闭 排序）。
    ///
    /// 返回:
    /// - 排序后的 `SidebarWorkerItem` 列表
    pub fn build_sidebar_workers(&self) -> Vec<SidebarWorkerItem> {
        let mut items: Vec<(u8, String, SidebarWorkerItem)> = Vec::new();
        if let Some(w) = &self.active_worker {
            let status = if w.closed {
                SessionLiveStatus::Inactive
            } else {
                self.current_session_live_status()
            };
            let key = worker_slot_key(&w.worker_id);
            items.push((
                status.sort_rank(),
                w.worker_id.clone(),
                SidebarWorkerItem {
                    slot_key: key,
                    name: w.name.clone(),
                    acp_label: w.acp_label.clone(),
                    model_label: self.model_label(),
                    is_current: true,
                    closed: w.closed,
                    status,
                },
            ));
        }
        for (key, slot) in &self.parallel_sessions {
            let Some(w) = &slot.worker else {
                continue;
            };
            let status = slot.live_status();
            items.push((
                status.sort_rank(),
                w.worker_id.clone(),
                SidebarWorkerItem {
                    slot_key: key.clone(),
                    name: w.name.clone(),
                    acp_label: w.acp_label.clone(),
                    model_label: slot.model_label(),
                    is_current: false,
                    closed: w.closed,
                    status,
                },
            ));
        }
        items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        items.into_iter().map(|(_, _, item)| item).collect()
    }

    /// 返回前台若正在查看 Worker 时的顶部提示元信息 `(name, acp_label, parent_short_id, closed)`。
    pub fn active_worker_header_info(&self) -> Option<(String, String, String, bool)> {
        let w = self.active_worker.as_ref()?;
        let parent_short = if let Some(pwid) = parse_worker_slot_key(&w.parent_session_id) {
            pwid.to_string()
        } else if w.parent_session_id.is_empty() {
            "-".into()
        } else {
            format!("#{}", short_id(&w.parent_session_id))
        };
        Some((w.name.clone(), w.acp_label.clone(), parent_short, w.closed))
    }
}

const fn live_status_code(status: SessionLiveStatus) -> &'static str {
    match status {
        SessionLiveStatus::WaitingInput => "waiting_input",
        SessionLiveStatus::Running => "running",
        SessionLiveStatus::ActiveIdle { .. } => "idle",
        SessionLiveStatus::Inactive => "closed",
    }
}

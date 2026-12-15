//! 【Worker 编排】【合并、中断与回收】负责隔离 Worktree 的代码归并（`merge`）、
//! 运行中 Worker 的中断（`cancel`）以及单个/全部 Worker 的优雅关闭、Worktree 清理与屏障唤醒（`close`）。

use crate::acp::AcpCommand;
use crate::worker::worktree::{merge_worktree, remove_worktree};
use crate::worker::{WorkerRpcResponse, parse_worker_slot_key};

use super::App;

impl App {
    /// 【Worker 编排】【归并隔离 Worktree】将隔离工作树的改动合并回源仓库，默认合并后清理关闭 Worker。
    ///
    /// 参数:
    /// - `target`: Worker ID 或名称
    /// - `squash`: 是否以 `--squash` 暂存方式合入
    /// - `keep`: 是否在合并后保留 Worker 与 worktree
    ///
    /// 返回:
    /// - 结构化 RPC 响应
    pub(super) fn handle_worker_merge(
        &mut self,
        target: &str,
        squash: bool,
        keep: bool,
    ) -> WorkerRpcResponse {
        let wk = &crate::i18n::m().worker;
        let Some(slot_key) = self.find_worker_slot_key(target) else {
            return WorkerRpcResponse::Err {
                message: crate::i18n::fmt(&wk.not_found, &[("target", target)]),
            };
        };
        let (name, worktree) = if self.active_slot_key().as_deref() == Some(slot_key.as_str()) {
            match &self.active_worker {
                Some(w) => (w.name.clone(), w.worktree.clone()),
                None => {
                    return WorkerRpcResponse::Err {
                        message: crate::i18n::fmt(&wk.not_found, &[("target", target)]),
                    };
                }
            }
        } else if let Some(slot) = self.parallel_sessions.get(&slot_key)
            && let Some(w) = &slot.worker
        {
            (w.name.clone(), w.worktree.clone())
        } else {
            return WorkerRpcResponse::Err {
                message: crate::i18n::fmt(&wk.not_found, &[("target", target)]),
            };
        };

        let Some(handle) = worktree else {
            return WorkerRpcResponse::Err {
                message: crate::i18n::fmt(&wk.no_worktree, &[("name", &name)]),
            };
        };

        match merge_worktree(&handle, &name, squash) {
            Ok(msg) => {
                if !keep {
                    self.close_single_worker(&slot_key, true);
                }
                self.toast(crate::i18n::fmt(&wk.merged_toast, &[("name", &name)]), false);
                WorkerRpcResponse::Ok {
                    message: msg,
                    worker: keep
                        .then(|| self.worker_summary_for_key(&slot_key, false).map(Box::new))
                        .flatten(),
                    workers: Vec::new(),
                    reply: None,
                    capabilities: None,
                }
            }
            Err(err) => WorkerRpcResponse::Err {
                message: format!("{err:#}"),
            },
        }
    }

    /// 【Worker 编排】【中断任务】向指定 Worker 发送 `session/cancel` 并清理其待发队列。
    ///
    /// 参数:
    /// - `target`: Worker ID 或名称
    ///
    /// 返回:
    /// - 结构化 RPC 响应
    pub(super) fn cancel_worker(&mut self, target: &str) -> WorkerRpcResponse {
        let wk = &crate::i18n::m().worker;
        let Some(slot_key) = self.find_worker_slot_key(target) else {
            return WorkerRpcResponse::Err {
                message: crate::i18n::fmt(&wk.not_found, &[("target", target)]),
            };
        };
        if self.active_slot_key().as_deref() == Some(slot_key.as_str()) {
            self.cancel_turn();
            if let Some(w) = &mut self.active_worker {
                w.exit_reason = Some("cancelled".into());
                w.turn_started_at = None;
                w.waiting_approval_since = None;
            }
            return WorkerRpcResponse::Ok {
                message: crate::i18n::fmt(&wk.cancel_sent, &[("target", target)]),
                worker: self.worker_summary_for_key(&slot_key, false).map(Box::new),
                workers: Vec::new(),
                reply: None,
                capabilities: None,
            };
        }
        if let Some(slot) = self.parallel_sessions.get_mut(&slot_key) {
            slot.queued_messages.clear();
            let backend_id = slot.backend_id;
            let sid = slot.session_id.clone();
            if let Some(w) = &mut slot.worker {
                w.exit_reason = Some("cancelled".into());
                w.turn_started_at = None;
                w.waiting_approval_since = None;
            }
            if !sid.is_empty()
                && let Some(client) = self.client_for_backend(backend_id)
            {
                client.send(AcpCommand::Cancel { session_id: sid });
            }
            return WorkerRpcResponse::Ok {
                message: crate::i18n::fmt(&wk.cancel_sent, &[("target", target)]),
                worker: self.worker_summary_for_key(&slot_key, false).map(Box::new),
                workers: Vec::new(),
                reply: None,
                capabilities: None,
            };
        }
        WorkerRpcResponse::Err {
            message: crate::i18n::fmt(&wk.not_found, &[("target", target)]),
        }
    }

    /// 【Worker 编排】【批量关闭】关闭指定或全部 Worker 并回收其独立后端与隔离 Worktree。
    ///
    /// 参数:
    /// - `target`: 可选目标 Worker ID 或名称
    /// - `all`: 是否关闭全部 Worker
    ///
    /// 返回:
    /// - 结构化 RPC 响应
    pub(super) fn close_workers(&mut self, target: Option<&str>, all: bool) -> WorkerRpcResponse {
        let wk = &crate::i18n::m().worker;
        let keys: Vec<String> = if all {
            self.all_worker_slot_keys()
        } else if let Some(t) = target {
            match self.find_worker_slot_key(t) {
                Some(k) => vec![k],
                None => {
                    return WorkerRpcResponse::Err {
                        message: crate::i18n::fmt(&wk.not_found, &[("target", t)]),
                    };
                }
            }
        } else {
            return WorkerRpcResponse::Err {
                message: wk.close_need_target.clone(),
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
                message: wk.close_none.clone(),
                worker: None,
                workers: Vec::new(),
                reply: None,
                capabilities: None,
            };
        }
        let ids_s = closed_ids.join(", ");
        let msg = crate::i18n::fmt(&wk.closed_list, &[("ids", &ids_s)]);
        self.toast(msg.clone(), false);
        WorkerRpcResponse::Ok {
            message: msg,
            worker: None,
            workers: Vec::new(),
            reply: None,
            capabilities: None,
        }
    }

    /// 关闭指定 Worker 的独立 ACP 后端进程，并按 `remove_slot` 决定移除槽位或保留只读记录；
    /// 彻底移除时自动清理关联的隔离 Git Worktree 并唤醒相关屏障等待者。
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
                message: crate::i18n::fmt(&crate::i18n::m().worker.closed_before_done, &[("id", &wid)]),
            },
        );
        if self.active_slot_key().as_deref() == Some(slot_key) {
            let backend_id = self.active_backend_id;
            self.workers.close_backend(backend_id);
            let mut worktree_to_clean = None;
            if let Some(w) = &mut self.active_worker {
                w.closed = true;
                w.turn_started_at = None;
                w.waiting_approval_since = None;
                if remove_slot {
                    worktree_to_clean = w.worktree.take();
                }
            }
            if let Some(wt) = worktree_to_clean {
                remove_worktree(&wt);
            }
            self.busy = false;
            self.connecting = false;
            self.in_flight_prompts.clear();
            self.queued_messages.clear();
            self.permission = None;
            self.elicitation = None;
            if remove_slot {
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
            self.check_barrier_waiters();
            return Some(wid);
        }

        if remove_slot {
            if let Some(mut slot) = self.parallel_sessions.remove(slot_key) {
                self.workers.close_backend(slot.backend_id);
                if let Some(wt) = slot.worker.as_mut().and_then(|w| w.worktree.take()) {
                    remove_worktree(&wt);
                }
                self.check_barrier_waiters();
                return Some(wid);
            }
        } else if let Some(slot) = self.parallel_sessions.get_mut(slot_key) {
            let backend_id = slot.backend_id;
            if let Some(w) = &mut slot.worker {
                w.closed = true;
                w.turn_started_at = None;
                w.waiting_approval_since = None;
            }
            slot.busy = false;
            slot.connecting = false;
            slot.in_flight_prompts.clear();
            slot.queued_messages.clear();
            slot.permission = None;
            slot.elicitation = None;
            self.workers.close_backend(backend_id);
            self.check_barrier_waiters();
            return Some(wid);
        }
        None
    }
}

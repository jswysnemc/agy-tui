//! 【常驻 Bot】【Worker 消息】按提交时的目标发送文本，回执只处理原标签中的同一份草稿
#![allow(dead_code)]

use super::App;
use super::child_tabs::ChildKind;

impl App {
    /// 【常驻 Bot】【提交指令】读取当前子标签的文本与目标，成功发起后登记请求编号
    pub(super) fn submit_child_message(&mut self) {
        let Some(tab) = self.child_tabs.current() else {
            return;
        };
        if tab.kind != ChildKind::Interactive || tab.pending_send.is_some() {
            return;
        }
        let Some(worker_id) = tab.worker_id.clone() else {
            return;
        };
        let prompt = tab.editor.expanded_text();
        if matches!(prompt.trim(), "/context info" | "/ctx info") {
            self.child_tabs.current_mut().unwrap().editor.take_and_record();
            self.open_context_inspector();
            return;
        }
        if matches!(prompt.trim(), "/model" | "/effort") {
            let model = prompt.trim() == "/model";
            self.child_tabs
                .current_mut()
                .unwrap()
                .editor
                .take_and_record();
            use crate::ui::overlay::PickerKind;
            if model {
                self.open_config_picker("model", "选择模型", PickerKind::Model);
            } else {
                self.open_config_picker("thought_level", "选择思考等级", PickerKind::Effort);
            }
            return;
        }
        if prompt.trim().is_empty() {
            return;
        }
        self.child_tabs.next_send = self.child_tabs.next_send.wrapping_add(1);
        let id = self.child_tabs.next_send;
        let _ = (worker_id, prompt, id);
    }

    /// 【常驻 Bot】【投递消息】向 bot_id 管理的 worker_id 发送 prompt，request_id 仅用于子标签，返回是否已发起
    #[allow(dead_code)]
    pub(super) fn send_daemon_worker(
        &mut self,
        bot_id: String,
        worker_id: String,
        prompt: String,
        request_id: Option<u64>,
    ) -> bool {
        let _ = (bot_id, worker_id, prompt, request_id);
        self.toast("外部 ACP 模式不支持向守护进程 Worker 发送消息", true);
        false
    }

    /// 【常驻 Bot】【确认投递】按 bot_id、worker_id 和 request_id 匹配请求，仅在 ok 且草稿仍为 prompt 时清除，并显示 message
    pub(crate) fn finish_child_send(
        &mut self,
        bot_id: &str,
        worker_id: &str,
        request_id: Option<u64>,
        prompt: &str,
        ok: bool,
        message: String,
    ) {
        if self.current_bot_id().as_deref() != Some(bot_id) {
            return;
        }
        if let Some(id) = request_id {
            let Some(tab) = self.child_tabs.tabs.iter_mut().find(|tab| {
                tab.worker_id.as_deref() == Some(worker_id) && tab.pending_send == Some(id)
            }) else {
                return;
            };
            tab.pending_send = None;
            if ok {
                if tab.editor.expanded_text() == prompt {
                    tab.editor.take_and_record();
                }
                tab.follow = true;
            }
        }
        self.toast(format!("{worker_id} · {message}"), !ok);
    }
}

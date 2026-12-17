//! 【终端】【退出确认】本地工作无法脱离终端，退出前提示将中断的本地会话数。

use super::{App, SessionLiveStatus};
use crate::i18n::{is_en, t};
use crate::ui::overlay::{PickerItem, PickerKind, PickerState};

impl App {
    /// 【终端】【退出范围】返回退出会中断的本地运行中会话数。
    fn exit_local_count(&self) -> usize {
        let mut local = 0usize;
        for status in self
            .parallel_sessions
            .values()
            .map(|slot| slot.live_status())
            .chain(std::iter::once(self.current_session_live_status()))
        {
            if matches!(
                status,
                SessionLiveStatus::Running | SessionLiveStatus::WaitingInput
            ) {
                local += 1;
            }
        }
        local
    }

    /// 【终端】【请求退出】有在途任务或停留在 Worker 子标签时打开选择器，否则结束主循环。
    pub(super) fn request_quit(&mut self) {
        self.last_ctrl_c = None;
        let local = self.exit_local_count();
        if local == 0 && self.child_tabs.active.is_none() {
            self.should_quit = true;
            return;
        }

        let lang = self.tool_labels;
        let en = is_en(lang);
        let title = if local > 0 {
            if en {
                format!("Quit agy-tui? {local} local session(s) will stop")
            } else {
                format!("退出 agy-tui 将中断 {local} 个本地会话")
            }
        } else {
            t(lang, "退出 agy-tui？", "Quit agy-tui?").to_owned()
        };
        let mut items = vec![PickerItem::simple(
            "cancel",
            t(lang, "取消退出", "Cancel"),
            "",
            false,
        )];
        let label = if local > 0 {
            t(lang, "停止本地会话并退出", "Stop local sessions and quit")
        } else {
            t(lang, "退出 agy-tui", "Quit agy-tui")
        };
        items.push(PickerItem::simple("leave", label, "", false));
        self.picker = Some(PickerState::new(
            PickerKind::Quit,
            title,
            items,
            usize::from(local == 0),
        ));
    }

    /// 【终端】【确认退出】选择离开后结束主循环。
    pub(super) fn confirm_quit(&mut self, choice: &str) {
        if choice == "leave" {
            self.should_quit = true;
        }
    }

    /// 【终端】【停止回执】保留接口兼容旧事件，外部 ACP 模式无后台 Bot 需等待停止。
    #[allow(dead_code)]
    pub(crate) fn finish_bot_quit(&mut self, stopped: bool) {
        self.picker = None;
        if stopped {
            self.should_quit = true;
        }
    }
}

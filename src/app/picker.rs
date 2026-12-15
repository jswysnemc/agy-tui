//! 权限审批抽屉与模态选择器（模型/思考等级/模式/历史会话/主题/状态/帮助）交互。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::acp::{AcpCommand, SessionSummary};
use crate::clipboard;
use crate::theme;
use crate::transcript::short_id;
use crate::ui::overlay::{
    PickerItem, PickerKind, PickerState, ResumeScope, format_relative_time, parse_timestamp_secs,
    same_directory,
};
use crate::ui::rows::ToolLabelStyle;

use super::{App, QueuedMode};

impl App {
    pub(super) fn handle_permission_key(&mut self, key: KeyEvent) {
        let Some((req, sel)) = &mut self.permission else {
            return;
        };
        let len = req.options.len();
        match key.code {
            KeyCode::Up => {
                if len > 0 {
                    *sel = if *sel == 0 { len - 1 } else { *sel - 1 };
                }
            }
            KeyCode::Down => {
                if len > 0 {
                    *sel = (*sel + 1) % len;
                }
            }
            KeyCode::Enter => {
                let opt_id = req.options.get(*sel).map(|o| o.option_id.clone());
                self.answer_permission(opt_id);
            }
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                let opt_id = req
                    .options
                    .iter()
                    .find(|o| o.kind.contains("allow"))
                    .or_else(|| req.options.first())
                    .map(|o| o.option_id.clone());
                self.answer_permission(opt_id);
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                let opt_id = req
                    .options
                    .iter()
                    .find(|o| o.kind.contains("reject"))
                    .map(|o| o.option_id.clone());
                self.answer_permission(opt_id);
            }
            KeyCode::Char(c) if ('1'..='9').contains(&c) => {
                let idx = (c as usize) - ('1' as usize);
                if let Some(opt) = req.options.get(idx) {
                    let id = opt.option_id.clone();
                    self.answer_permission(Some(id));
                }
            }
            _ => {}
        }
    }

    pub(super) fn answer_permission(&mut self, option_id: Option<String>) {
        if let Some((req, _)) = self.permission.take()
            && let Some(client) = self.active_client()
        {
            client.send(AcpCommand::AnswerPermission {
                rpc_id: req.rpc_id,
                option_id,
            });
        }
        self.sync_wechat_state();
    }

    pub(super) fn handle_picker_key(&mut self, key: KeyEvent) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        let mut selection_moved = false;
        match key.code {
            KeyCode::Esc => {
                self.dismiss_picker();
                return;
            }
            KeyCode::Tab | KeyCode::BackTab if picker.kind == PickerKind::Resume => {
                picker.toggle_scope();
            }
            KeyCode::Up => {
                picker.move_up();
                selection_moved = true;
            }
            KeyCode::Down => {
                picker.move_down();
                selection_moved = true;
            }
            KeyCode::PageUp => {
                picker.page_up(5);
                selection_moved = true;
            }
            KeyCode::PageDown => {
                picker.page_down(5);
                selection_moved = true;
            }
            KeyCode::Backspace
                if !matches!(
                    picker.kind,
                    PickerKind::Help
                        | PickerKind::Status
                        | PickerKind::Queue
                        | PickerKind::ToolLabels
                        | PickerKind::ThoughtDisplay
                        | PickerKind::TodosDisplay
                        | PickerKind::Wechat
                ) =>
            {
                picker.query.pop();
                picker.selected = 0;
                selection_moved = true;
            }
            KeyCode::Char(c)
                if !matches!(
                    picker.kind,
                    PickerKind::Help
                        | PickerKind::Status
                        | PickerKind::Queue
                        | PickerKind::ToolLabels
                        | PickerKind::ThoughtDisplay
                        | PickerKind::TodosDisplay
                        | PickerKind::Wechat
                )
                    && !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT) =>
            {
                picker.query.push(c);
                picker.selected = 0;
                selection_moved = true;
            }
            KeyCode::Enter => {
                self.confirm_picker_selection();
                return;
            }
            _ => {}
        }
        if selection_moved {
            self.preview_selected_theme();
        }
    }

    /// 取消并关闭当前模态选择器；若处于主题实时预览状态则还原原主题与背景设置。
    pub(super) fn dismiss_picker(&mut self) {
        self.picker = None;
        if let Some((orig_id, orig_paint_bg)) = self.theme_preview_origin.take() {
            theme::restore_state(&orig_id, orig_paint_bg);
        }
    }

    /// 在主题选择器中实时预览当前高亮条目，不写入用户偏好文件。
    pub(super) fn preview_selected_theme(&mut self) {
        let Some(picker) = &self.picker else {
            return;
        };
        if picker.kind != PickerKind::Theme {
            return;
        }
        let Some((_, orig_paint_bg)) = &self.theme_preview_origin else {
            return;
        };
        if let Some(item) = picker.selected_item() {
            let _ = theme::preview_by_id(&item.id, *orig_paint_bg);
        }
    }

    /// 确认并执行当前模态选择器中的高亮条目，随后关闭弹窗。
    pub(super) fn confirm_picker_selection(&mut self) {
        let Some(picker) = self.picker.take() else {
            return;
        };
        let kind = picker.kind;
        if let Some(item) = picker.selected_item().cloned() {
            self.theme_preview_origin = None;
            self.apply_picker_choice(kind, item);
        } else if let Some((orig_id, orig_paint_bg)) = self.theme_preview_origin.take() {
            theme::restore_state(&orig_id, orig_paint_bg);
        }
    }

    pub(super) fn apply_picker_choice(&mut self, kind: PickerKind, item: PickerItem) {
        let pk = &crate::i18n::m().picker;
        let cm = &crate::i18n::m().commands;
        match kind {
            PickerKind::Model => {
                self.set_config_option("model", &item.id);
                self.toast(crate::i18n::fmt(&pk.toast_model, &[("label", &item.label)]), false);
            }
            PickerKind::Effort => {
                self.set_config_option("thought_level", &item.id);
                self.toast(crate::i18n::fmt(&pk.toast_effort, &[("label", &item.label)]), false);
            }
            PickerKind::Mode => {
                self.set_mode(&item.id);
                self.toast(crate::i18n::fmt(&pk.toast_mode, &[("label", &item.label)]), false);
            }
            PickerKind::Resume => {
                self.load_session(item.id);
            }
            PickerKind::UserMessages => {
                if let Ok(eid) = item.id.parse::<u64>()
                    && let Some(&target_row) = self.last_hits.entry_starts.get(&eid)
                {
                    self.auto_follow = false;
                    self.scroll = target_row;
                }
            }
            PickerKind::Theme => {
                if let Some(label) = theme::set_by_id(&item.id) {
                    self.save_prefs();
                    self.toast(crate::i18n::fmt(&cm.theme_switched, &[("label", &label)]), false);
                }
            }
            PickerKind::Status => match item.id.as_str() {
                "compact" => self.submit_text("/compact".into()),
                "copy_id" => {
                    if let Some(sid) = self.transcript.session_id.clone() {
                        clipboard::copy_text(&sid);
                        self.toast(crate::i18n::fmt(&pk.toast_copied_sid, &[("sid", &sid)]), false);
                    }
                }
                "model" => self.open_config_picker("model", pk.title_model.as_str(), PickerKind::Model),
                _ => {}
            },
            PickerKind::Queue => match item.id.as_str() {
                "mode:queue" => self.set_queued_mode(QueuedMode::Queue),
                "mode:steer" => self.set_queued_mode(QueuedMode::SendImmediately),
                "send_next" => {
                    if !self.send_queued_head_immediately() {
                        self.toast(cm.queue_empty.as_str(), false);
                    }
                }
                "recall_last" => {
                    if !self.recall_last_queued_to_editor() {
                        self.toast(cm.queue_empty.as_str(), false);
                    }
                }
                "clear" => {
                    let cleared = self.clear_queued_messages().to_string();
                    self.toast(crate::i18n::fmt(&cm.queue_cleared, &[("count", &cleared)]), false);
                }
                _ => {}
            },
            PickerKind::Language => {
                if let Some(loc) = crate::i18n::Locale::parse(&item.id) {
                    self.set_locale(loc);
                }
            }
            PickerKind::ToolLabels => {
                if let Some(style) = ToolLabelStyle::parse(&item.id) {
                    self.set_tool_labels_style(style);
                }
            }
            PickerKind::ThoughtDisplay => match item.id.as_str() {
                "compact" => self.set_thought_compact(true),
                "preview" => self.set_thought_compact(false),
                "expanded" => {
                    self.thought_compact = false;
                    self.transcript
                        .apply_thought_display_all(crate::transcript::ThoughtDisplay::Expanded);
                    self.save_prefs();
                    self.toast(cm.thought_expanded.as_str(), false);
                }
                _ => {}
            },
            PickerKind::TodosDisplay => match item.id.as_str() {
                "compact" => self.set_todos_compact(true),
                "expand" => self.set_todos_compact(false),
                _ => {}
            },
            PickerKind::Wechat => match item.id.as_str() {
                "session_toggle" => self.set_wechat_session_enabled(!self.wechat.enabled),
                "default_toggle" => self.set_wechat_default_enabled(!self.wechat.persisted_enabled),
                "login" => self.open_wechat_login_overlay(),
                "logout" => self.logout_wechat(),
                _ => {}
            },
            PickerKind::Help => {}
        }
    }


    pub(super) fn open_config_picker(&mut self, config_id: &str, title: &str, kind: PickerKind) {
        let Some(opt) = self
            .config_options
            .iter()
            .find(|c| c.id == config_id || c.category == config_id)
        else {
            self.toast(
                crate::i18n::fmt(
                    &crate::i18n::m().picker.unsupported_option,
                    &[("title", title)],
                ),
                true,
            );
            return;
        };
        let items: Vec<PickerItem> = opt
            .options
            .iter()
            .map(|o| {
                PickerItem::simple(
                    o.value.clone(),
                    o.name.clone(),
                    if o.description.is_empty() {
                        o.value.clone()
                    } else {
                        o.description.clone()
                    },
                    o.value == opt.current_value,
                )
            })
            .collect();
        let selected = items.iter().position(|i| i.active).unwrap_or(0);
        self.picker = Some(PickerState::new(kind, title, items, selected));
    }

    pub(super) fn open_mode_picker(&mut self) {
        let pk = &crate::i18n::m().picker;
        if self
            .config_options
            .iter()
            .any(|c| c.id == "mode" || c.category == "mode")
        {
            self.open_config_picker("mode", pk.title_mode.as_str(), PickerKind::Mode);
            return;
        }
        let items: Vec<PickerItem> = self
            .modes
            .iter()
            .map(|m| {
                PickerItem::simple(
                    m.id.clone(),
                    m.name.clone(),
                    m.description.clone(),
                    m.id == self.current_mode,
                )
            })
            .collect();
        if items.is_empty() {
            self.toast(pk.unsupported_modes.as_str(), true);
            return;
        }
        let selected = items.iter().position(|i| i.active).unwrap_or(0);
        self.picker = Some(PickerState::new(
            PickerKind::Mode,
            pk.title_mode.as_str(),
            items,
            selected,
        ));
    }

    fn build_resume_items(&self) -> Vec<PickerItem> {
        let cur = self.transcript.session_id.as_deref();
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();

        // 1. 优先置顶展示并行池中活跃的会话（含新建后尚未被 ListSessions 返回的会话）
        for slot in self.parallel_sessions.values() {
            seen.insert(slot.session_id.clone());
            let st = slot.live_status();
            let rel = format_relative_time(&slot.updated_at);
            let meta = if rel.is_empty() {
                format!("[{}]", st.badge_label())
            } else {
                format!("[{}] {rel}", st.badge_label())
            };
            out.push(PickerItem {
                id: slot.session_id.clone(),
                label: slot.display_title(),
                detail: slot.cwd.clone(),
                meta,
                same_cwd: same_directory(&slot.cwd, &self.cwd),
                active: false,
            });
        }

        // 2. 合入历史会话列表，并为每条标注实时状态（运行中 / 待输入 / 已激活 / 未激活）
        let mut sessions: Vec<&SessionSummary> = self.recent_sessions.iter().collect();
        sessions.sort_by(|a, b| {
            let ta = parse_timestamp_secs(&a.updated_at).unwrap_or(0);
            let tb = parse_timestamp_secs(&b.updated_at).unwrap_or(0);
            tb.cmp(&ta)
        });
        for s in sessions {
            if !seen.insert(s.session_id.clone()) {
                continue;
            }
            let title = if s.title.trim().is_empty() {
                crate::i18n::fmt(
                    &crate::i18n::m().picker.untitled_session_numbered,
                    &[("id", &short_id(&s.session_id))],
                )
            } else {
                s.title.clone()
            };
            let st = self.session_live_status_for(&s.session_id);
            let rel = format_relative_time(&s.updated_at);
            let meta = if rel.is_empty() {
                format!("[{}]", st.badge_label())
            } else {
                format!("[{}] {rel}", st.badge_label())
            };
            out.push(PickerItem {
                id: s.session_id.clone(),
                label: title,
                detail: s.cwd.clone(),
                meta,
                same_cwd: same_directory(&s.cwd, &self.cwd),
                active: cur == Some(s.session_id.as_str()),
            });
        }
        out
    }

    pub(super) fn refresh_resume_picker_items(&mut self) {
        let is_resume_open = self
            .picker
            .as_ref()
            .is_some_and(|p| p.kind == PickerKind::Resume);
        if !is_resume_open {
            return;
        }
        let items = self.build_resume_items();
        if let Some(picker) = &mut self.picker {
            let prev_empty_cur = picker.current_dir_count() == 0;
            picker.items = items;
            if prev_empty_cur && picker.current_dir_count() > 0 && picker.query.is_empty() {
                picker.scope = ResumeScope::CurrentDir;
            }
            let len = picker.filtered().len();
            if len == 0 {
                picker.selected = 0;
            } else {
                picker.selected = picker.selected.min(len - 1);
            }
        }
    }

    pub(super) fn open_resume_picker(&mut self) {
        if let Some(client) = &self.client {
            client.send(AcpCommand::ListSessions { cwd: None });
        }
        let items = self.build_resume_items();
        let has_current_dir = items.iter().any(|i| i.same_cwd);
        let scope = if has_current_dir {
            ResumeScope::CurrentDir
        } else {
            ResumeScope::All
        };
        let mut picker = PickerState::new(
            PickerKind::Resume,
            crate::i18n::m().picker.title_resume.as_str(),
            items,
            0,
        );
        picker.scope = scope;
        picker.current_cwd = self.cwd.clone();
        if let Some(pos) = picker.filtered().iter().position(|(_, item)| item.active) {
            picker.selected = pos;
        }
        self.picker = Some(picker);
    }

    pub(super) fn open_theme_picker(&mut self) {
        // 1. 每次打开时自动扫描自定义主题目录，保证新增/编辑的 JSON 即刻可见
        let custom_count = theme::reload_custom_themes();
        let cur_id = theme::current_theme_id();
        self.theme_preview_origin = Some((cur_id.clone(), theme::paint_bg()));
        let list = theme::list_themes();
        let items: Vec<PickerItem> = list
            .into_iter()
            .map(|t| {
                let active = t.id.eq_ignore_ascii_case(&cur_id);
                PickerItem::simple(t.id, t.label, t.detail, active)
            })
            .collect();
        let selected = items.iter().position(|i| i.active).unwrap_or(0);
        let pk = &crate::i18n::m().picker;
        let title = if custom_count > 0 {
            let count_s = custom_count.to_string();
            crate::i18n::fmt(&pk.title_theme_custom, &[("count", &count_s)])
        } else {
            pk.title_theme.clone()
        };
        self.picker = Some(PickerState::new(PickerKind::Theme, title, items, selected));
    }

    pub(super) fn open_status_picker(&mut self) {
        use crate::transcript::format_short;
        let used = self.transcript.context_used;
        let win = self.transcript.context_window;
        let pct = if win > 0 {
            (used as f64 / win as f64) * 100.0
        } else {
            0.0
        };
        let denom = self.transcript.total_input + self.transcript.total_cached_read;
        let hit = (self.transcript.total_cached_read * 100)
            .checked_div(denom)
            .unwrap_or(0);
        let pk = &crate::i18n::m().picker;
        let sid = self
            .transcript
            .session_id
            .as_deref()
            .unwrap_or(pk.disconnected.as_str())
            .to_string();

        let used_s = format_short(used);
        let win_s = format_short(win);
        let pct_s = format!("{pct:.1}");
        let model_label = self.model_label();
        let in_s = format_short(self.transcript.total_input);
        let out_s = format_short(self.transcript.total_output);
        let hit_s = hit.to_string();

        let items = vec![
            PickerItem::simple(
                "compact",
                pk.status_compact_label.as_str(),
                crate::i18n::fmt(
                    &pk.status_compact_detail,
                    &[("used", &used_s), ("win", &win_s), ("pct", &pct_s)],
                ),
                true,
            ),
            PickerItem::simple(
                "model",
                crate::i18n::fmt(&pk.status_model_label, &[("model", &model_label)]),
                crate::i18n::fmt(
                    &pk.status_model_detail,
                    &[("input", &in_s), ("output", &out_s), ("hit", &hit_s)],
                ),
                false,
            ),
            PickerItem::simple("copy_id", pk.status_copy_id_label.as_str(), sid, false),
        ];
        self.picker = Some(PickerState::new(
            PickerKind::Status,
            pk.title_status.as_str(),
            items,
            0,
        ));
    }

    pub(super) fn open_lang_picker(&mut self) {
        let cur = crate::i18n::current();
        let pk = &crate::i18n::m().picker;
        let items = vec![
            PickerItem::simple(
                crate::i18n::Locale::Zh.id(),
                crate::i18n::Locale::Zh.display_name(),
                pk.lang_zh_desc.as_str(),
                cur == crate::i18n::Locale::Zh,
            ),
            PickerItem::simple(
                crate::i18n::Locale::En.id(),
                crate::i18n::Locale::En.display_name(),
                pk.lang_en_desc.as_str(),
                cur == crate::i18n::Locale::En,
            ),
        ];
        let selected = items.iter().position(|i| i.active).unwrap_or(0);
        self.picker = Some(PickerState::new(
            PickerKind::Language,
            pk.title_lang.as_str(),
            items,
            selected,
        ));
    }

    /// 打开工具描述风格选择弹窗（中文标签 vs 语义英文动词）。
    pub(super) fn open_tool_labels_picker(&mut self) {
        let pk = &crate::i18n::m().picker;
        let items = vec![
            PickerItem::simple(
                ToolLabelStyle::Zh.id(),
                ToolLabelStyle::Zh.label(),
                pk.tools_zh_desc.as_str(),
                self.tool_labels == ToolLabelStyle::Zh,
            ),
            PickerItem::simple(
                ToolLabelStyle::Semantic.id(),
                ToolLabelStyle::Semantic.label(),
                pk.tools_en_desc.as_str(),
                self.tool_labels == ToolLabelStyle::Semantic,
            ),
        ];
        let selected = items.iter().position(|i| i.active).unwrap_or(0);
        self.picker = Some(PickerState::new(
            PickerKind::ToolLabels,
            pk.title_tools.as_str(),
            items,
            selected,
        ));
    }

    /// 打开思考块展示形态选择弹窗（单行收起 / 末尾 3 行预览 / 展开全部）。
    pub(super) fn open_thought_picker(&mut self) {
        let cur = self.transcript.default_thought_display;
        let pk = &crate::i18n::m().picker;
        let items = vec![
            PickerItem::simple(
                "compact",
                pk.thought_compact_label.as_str(),
                pk.thought_compact_desc.as_str(),
                self.thought_compact || cur == crate::transcript::ThoughtDisplay::Collapsed,
            ),
            PickerItem::simple(
                "preview",
                pk.thought_preview_label.as_str(),
                pk.thought_preview_desc.as_str(),
                !self.thought_compact && cur == crate::transcript::ThoughtDisplay::Preview,
            ),
            PickerItem::simple(
                "expanded",
                pk.thought_expanded_label.as_str(),
                pk.thought_expanded_desc.as_str(),
                !self.thought_compact && cur == crate::transcript::ThoughtDisplay::Expanded,
            ),
        ];
        let selected = items.iter().position(|i| i.active).unwrap_or(0);
        self.picker = Some(PickerState::new(
            PickerKind::ThoughtDisplay,
            pk.title_thought.as_str(),
            items,
            selected,
        ));
    }

    /// 打开待办 Todos 展示形态选择弹窗（默认单行收起 vs 展开清单）。
    pub(super) fn open_todos_picker(&mut self) {
        let pk = &crate::i18n::m().picker;
        let items = vec![
            PickerItem::simple(
                "compact",
                pk.todos_compact_label.as_str(),
                pk.todos_compact_desc.as_str(),
                self.todos_compact,
            ),
            PickerItem::simple(
                "expand",
                pk.todos_expand_label.as_str(),
                pk.todos_expand_desc.as_str(),
                !self.todos_compact,
            ),
        ];
        let selected = items.iter().position(|i| i.active).unwrap_or(0);
        self.picker = Some(PickerState::new(
            PickerKind::TodosDisplay,
            pk.title_todos.as_str(),
            items,
            selected,
        ));
    }

    /// 打开用户消息跳转弹窗（列出当前会话全部用户消息并支持搜索定位）。
    pub(super) fn open_user_messages_picker(&mut self) {
        let prompts: Vec<(u64, String)> = self
            .transcript
            .user_prompts(usize::MAX)
            .into_iter()
            .filter(|(_, text)| !text.is_empty())
            .collect();
        if prompts.is_empty() {
            self.toast(crate::i18n::m().picker.no_user_messages.as_str(), false);
            return;
        }
        // 标记当前视口顶部附近对应的用户消息为活跃项
        let active_eid = if self.auto_follow {
            prompts.last().map(|(id, _)| *id)
        } else {
            prompts
                .iter()
                .rev()
                .find(|(id, _)| {
                    self.last_hits
                        .entry_starts
                        .get(id)
                        .is_some_and(|&start| start <= self.scroll)
                })
                .map(|(id, _)| *id)
                .or_else(|| prompts.first().map(|(id, _)| *id))
        };
        let total = prompts.len();
        let items: Vec<PickerItem> = prompts
            .into_iter()
            .enumerate()
            .rev()
            .map(|(idx, (eid, text))| {
                let mut item = PickerItem::simple(
                    eid.to_string(),
                    text,
                    format!("#{} / {}", idx + 1, total),
                    active_eid == Some(eid),
                );
                item.meta = format!("#{}", idx + 1);
                item
            })
            .collect();
        let selected = items.iter().position(|i| i.active).unwrap_or(0);
        let title = crate::i18n::m().picker.title_user_messages.as_str();
        self.picker = Some(PickerState::new(
            PickerKind::UserMessages,
            title,
            items,
            selected,
        ));
    }

    /// 打开微信接入控制弹窗（当前会话按需接入、启动默认策略、扫码登录二维码、注销凭证）。
    pub(super) fn open_wechat_picker(&mut self) {
        let state_label = self.wechat.state.label();
        let pk = &crate::i18n::m().picker;
        let session_toggle_label = if self.wechat.enabled {
            pk.wechat_disconnect.as_str()
        } else {
            pk.wechat_connect.as_str()
        };
        let default_toggle_label = if self.wechat.persisted_enabled {
            pk.wechat_auto_on.as_str()
        } else {
            pk.wechat_auto_off.as_str()
        };
        let items = vec![
            PickerItem::simple(
                "session_toggle",
                session_toggle_label,
                crate::i18n::fmt(&pk.wechat_status_detail, &[("state", &state_label)]),
                self.wechat.enabled,
            ),
            PickerItem::simple(
                "default_toggle",
                default_toggle_label,
                pk.wechat_default_detail.as_str(),
                self.wechat.persisted_enabled,
            ),
            PickerItem::simple(
                "login",
                pk.wechat_login_label.as_str(),
                pk.wechat_login_detail.as_str(),
                false,
            ),
            PickerItem::simple(
                "logout",
                pk.wechat_logout_label.as_str(),
                pk.wechat_logout_detail.as_str(),
                false,
            ),
        ];
        self.picker = Some(PickerState::new(
            PickerKind::Wechat,
            crate::i18n::fmt(&pk.title_wechat, &[("state", &state_label)]),
            items,
            0,
        ));
    }

    pub(super) fn open_help_picker(&mut self) {
        let pk = &crate::i18n::m().picker;
        let items = pk
            .help_rows
            .iter()
            .map(|[k, v]| PickerItem::simple(k, format!("{k:<24}"), v, false))
            .collect();
        self.picker = Some(PickerState::new(
            PickerKind::Help,
            pk.title_help.as_str(),
            items,
            0,
        ));
    }

}

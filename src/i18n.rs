//! Centralized bilingual internationalization (`zh` default / `en`) backed by `locales/*.json`.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::LazyLock;

use crate::ui::rows::ToolLabelStyle;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    #[default]
    Zh,
    En,
}

impl Locale {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Zh => "zh",
            Self::En => "en",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Zh => "中文 (zh)",
            Self::En => "English (en)",
        }
    }

    pub const fn toggled(self) -> Self {
        match self {
            Self::Zh => Self::En,
            Self::En => Self::Zh,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "zh" | "zh-cn" | "zh-hans" | "cn" | "chinese" => Some(Self::Zh),
            "en" | "en-us" | "en-gb" | "english" => Some(Self::En),
            _ => None,
        }
    }

    pub const fn default_tool_labels(self) -> ToolLabelStyle {
        match self {
            Self::Zh => ToolLabelStyle::Zh,
            Self::En => ToolLabelStyle::Semantic,
        }
    }

    const fn to_u8(self) -> u8 {
        match self {
            Self::Zh => 0,
            Self::En => 1,
        }
    }

    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::En,
            _ => Self::Zh,
        }
    }
}

static ACTIVE_LOCALE: AtomicU8 = AtomicU8::new(0);

#[cfg(test)]
thread_local! {
    static TEST_LOCALE: std::cell::Cell<Option<Locale>> = const { std::cell::Cell::new(None) };
}

/// Set active UI locale. In unit tests, stores into thread-local override to avoid cross-test races.
pub fn set(locale: Locale) {
    #[cfg(test)]
    TEST_LOCALE.with(|c| c.set(Some(locale)));

    #[cfg(not(test))]
    ACTIVE_LOCALE.store(locale.to_u8(), Ordering::Relaxed);
}

/// Initialize global locale on startup (also sets process-wide atomic fallback).
pub fn init(locale: Locale) {
    ACTIVE_LOCALE.store(locale.to_u8(), Ordering::Relaxed);
    #[cfg(test)]
    TEST_LOCALE.with(|c| c.set(Some(locale)));
}

pub fn current() -> Locale {
    #[cfg(test)]
    if let Some(loc) = TEST_LOCALE.with(|c| c.get()) {
        return loc;
    }
    Locale::from_u8(ACTIVE_LOCALE.load(Ordering::Relaxed))
}

static ZH: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../locales/zh.json"))
        .expect("locales/zh.json must be valid and match Catalog schema")
});

static EN: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../locales/en.json"))
        .expect("locales/en.json must be valid and match Catalog schema")
});

pub fn catalog(locale: Locale) -> &'static Catalog {
    match locale {
        Locale::Zh => &ZH,
        Locale::En => &EN,
    }
}

pub fn m() -> &'static Catalog {
    catalog(current())
}

/// Single-pass named placeholder formatter (`"{key}"` -> `val`).
/// Avoids re-expanding placeholders that may appear inside replacement values.
pub fn fmt(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len() + args.len() * 8);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find('}') {
            let key = &after_open[..close];
            if let Some((_, val)) = args.iter().find(|(k, _)| *k == key) {
                out.push_str(val);
            } else {
                out.push('{');
                out.push_str(key);
                out.push('}');
            }
            rest = &after_open[close + 1..];
        } else {
            out.push_str(&rest[open..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

pub fn is_connecting_label(s: &str) -> bool {
    s == ZH.app.connecting || s == EN.app.connecting
}

pub fn is_waiting_handshake_label(s: &str) -> bool {
    s == ZH.app.waiting_handshake || s == EN.app.waiting_handshake
}

pub fn is_demo_banner_label(s: &str) -> bool {
    s == ZH.app.demo_banner || s == EN.app.demo_banner
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub cli: CliMessages,
    pub app: AppMessages,
    pub commands: CommandsMessages,
    pub picker: PickerMessages,
    pub home: HomeMessages,
    pub input: InputMessages,
    pub overlay: OverlayMessages,
    pub pulse: PulseMessages,
    pub queue: QueueMessages,
    pub elicitation: ElicitationMessages,
    pub ui_misc: UiMiscMessages,
    pub session_status: SessionStatusMessages,
    pub time: TimeMessages,
    pub keyboard: KeyboardMessages,
    pub mouse: MouseMessages,
    pub subagent: SubagentMessages,
    pub clipboard: ClipboardMessages,
    pub editor: EditorMessages,
    pub acp: AcpMessages,
    pub theme: ThemeMessages,
    pub worker: WorkerMessages,
    pub tool_labels_ui: ToolLabelsUiMessages,
    pub question_card: QuestionCardMessages,
    pub demo: DemoMessages,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CliMessages {
    pub about: String,
    pub sub_wechat: String,
    pub sub_worker: String,
    pub arg_cmd: String,
    pub arg_cwd: String,
    pub arg_resume: String,
    pub arg_theme: String,
    pub arg_transparent: String,
    pub arg_no_sidebar: String,
    pub arg_lang: String,
    pub arg_tool_labels: String,
    pub arg_wechat: String,
    pub arg_no_wechat: String,
    pub arg_demo: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppMessages {
    pub demo_banner: String,
    pub waiting_handshake: String,
    pub connecting: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandDescriptions {
    pub model: String,
    pub effort: String,
    pub mode: String,
    pub queue: String,
    pub resume: String,
    pub new: String,
    pub clear: String,
    pub image: String,
    pub theme: String,
    pub lang: String,
    pub tools: String,
    pub thought: String,
    pub todos: String,
    pub wechat: String,
    pub bg: String,
    pub sidebar: String,
    pub todo: String,
    pub copy: String,
    pub mouse: String,
    pub help: String,
    pub quit: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandsMessages {
    pub descriptions: CommandDescriptions,
    pub acp_not_ready: String,
    pub queue_empty: String,
    pub queue_cleared: String,
    pub queue_usage: String,
    pub workspace_ambiguous: String,
    pub workspace_not_found: String,
    pub bg_on: String,
    pub bg_off: String,
    pub copy_empty: String,
    pub copy_all_ok: String,
    pub copy_nth_ok: String,
    pub copy_no_reply: String,
    pub mouse_on: String,
    pub mouse_off: String,
    pub theme_reloaded: String,
    pub theme_exported: String,
    pub theme_dir_copied: String,
    pub theme_dir_err: String,
    pub theme_switched: String,
    pub theme_not_found: String,
    pub lang_usage: String,
    pub lang_switched: String,
    pub tools_usage: String,
    pub tools_switched: String,
    pub sidebar_shown: String,
    pub sidebar_hidden: String,
    pub thought_expanded: String,
    pub thought_usage: String,
    pub thought_compact: String,
    pub thought_preview: String,
    pub todos_usage: String,
    pub todos_compact: String,
    pub todos_expand: String,
    pub wechat_auto_usage: String,
    pub wechat_on: String,
    pub wechat_off: String,
    pub wechat_status: String,
    pub wechat_usage: String,
    pub mode_switched: String,
    pub todo_empty: String,
    pub todo_expanded: String,
    pub todo_collapsed: String,
    pub interrupt_sent: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PickerMessages {
    pub title_model: String,
    pub title_effort: String,
    pub title_mode: String,
    pub title_resume: String,
    pub title_status: String,
    pub title_lang: String,
    pub title_tools: String,
    pub title_thought: String,
    pub title_todos: String,
    pub title_user_messages: String,
    pub title_help: String,
    pub title_theme: String,
    pub title_theme_custom: String,
    pub title_wechat: String,
    pub toast_model: String,
    pub toast_effort: String,
    pub toast_mode: String,
    pub toast_copied_sid: String,
    pub unsupported_option: String,
    pub unsupported_modes: String,
    pub untitled_session_numbered: String,
    pub disconnected: String,
    pub status_compact_label: String,
    pub status_compact_detail: String,
    pub status_model_label: String,
    pub status_model_detail: String,
    pub status_copy_id_label: String,
    pub lang_zh_desc: String,
    pub lang_en_desc: String,
    pub tools_zh_desc: String,
    pub tools_en_desc: String,
    pub thought_compact_label: String,
    pub thought_compact_desc: String,
    pub thought_preview_label: String,
    pub thought_preview_desc: String,
    pub thought_expanded_label: String,
    pub thought_expanded_desc: String,
    pub todos_compact_label: String,
    pub todos_compact_desc: String,
    pub todos_expand_label: String,
    pub todos_expand_desc: String,
    pub no_user_messages: String,
    pub wechat_disconnect: String,
    pub wechat_connect: String,
    pub wechat_auto_on: String,
    pub wechat_auto_off: String,
    pub wechat_status_detail: String,
    pub wechat_default_detail: String,
    pub wechat_login_label: String,
    pub wechat_login_detail: String,
    pub wechat_logout_label: String,
    pub wechat_logout_detail: String,
    pub help_rows: Vec<[String; 2]>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomeMessages {
    pub connecting: String,
    pub theme_prefix: String,
    pub transparent_prefix: String,
    pub dir_prefix: String,
    pub hint_send_newline: String,
    pub hint_send: String,
    pub chip_resume: String,
    pub chip_theme: String,
    pub chip_todos: String,
    pub chip_thought: String,
    pub chip_help: String,
    pub recent_current_dir: String,
    pub recent_all: String,
    pub recent_meta_scoped: String,
    pub recent_meta_all: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputMessages {
    pub attached_images_full: String,
    pub attached_images_short: String,
    pub steer_recall_hint: String,
    pub line_pos_queued: String,
    pub line_pos: String,
    pub queued_title: String,
    pub steer_title: String,
    pub ph_home: String,
    pub ph_queue_multi: String,
    pub ph_queue_one: String,
    pub ph_busy_steer: String,
    pub ph_busy_queue: String,
    pub ph_chat: String,
    pub atom_pasted_multiline: String,
    pub atom_pasted_singleline: String,
    pub toast_pasted_block: String,
    pub toast_clipboard_empty: String,
    pub image_chip_fmt: String,
    pub toast_attached_images: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverlayMessages {
    pub hint_browse: String,
    pub hint_select: String,
    pub hint_confirm: String,
    pub hint_close: String,
    pub hint_tab_scope: String,
    pub hint_resume: String,
    pub search_filter: String,
    pub no_matches: String,
    pub resume_title: String,
    pub resume_zero: String,
    pub tab_cur_dir: String,
    pub tab_all_sessions: String,
    pub resume_filter_placeholder: String,
    pub empty_cur_dir: String,
    pub empty_filtered: String,
    pub empty_none: String,
    pub tag_cur_dir: String,
    pub tag_active: String,
    pub comp_commands: String,
    pub comp_files: String,
    pub comp_enter_run: String,
    pub comp_enter_insert: String,
    pub comp_esc_close: String,
    pub perm_title: String,
    pub perm_tool_prefix: String,
    pub perm_esc_deny: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PulseMessages {
    pub bottom_btn_trans_end: String,
    pub bottom_btn_trans: String,
    pub bottom_btn_end: String,
    pub bottom_btn: String,
    pub esc_interrupt_sep: String,
    pub esc_interrupt: String,
    pub bg_more_elapsed: String,
    pub bg_failed: String,
    pub bg_completed: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueMessages {
    pub mode_wait_label: String,
    pub mode_steer_label: String,
    pub mode_wait_short: String,
    pub mode_steer_short: String,
    pub image_preview_count: String,
    pub worker_closed: String,
    pub acp_not_ready: String,
    pub steer_sent: String,
    pub demo_notice: String,
    pub enqueued: String,
    pub recalled: String,
    pub mode_switched: String,
    pub interrupted_with_queue: String,
    pub steer_rejected: String,
    pub picker_title: String,
    pub picker_queue_desc: String,
    pub picker_steer_desc: String,
    pub picker_send_next: String,
    pub picker_recall: String,
    pub picker_clear_label: String,
    pub picker_clear_desc: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElicitationMessages {
    pub title_multi: String,
    pub title_single: String,
    pub btn_open_link: String,
    pub btn_submit: String,
    pub btn_cancel: String,
    pub hint_text_multi: String,
    pub hint_text_single: String,
    pub hint_custom: String,
    pub hint_multi: String,
    pub hint_single_multi: String,
    pub hint_single: String,
    pub tab_question: String,
    pub scroll_both: String,
    pub scroll_below: String,
    pub scroll_above: String,
    pub custom_prefix: String,
    pub custom_placeholder: String,
    pub bool_yes: String,
    pub bool_no: String,
    pub err_select: String,
    pub err_min: String,
    pub err_max: String,
    pub err_empty: String,
    pub err_number: String,
    pub err_int: String,
    pub err_valid_number: String,
    pub custom_answer_fmt: String,
    pub opened_link: String,
    pub default_message: String,
    pub default_other_title: String,
    pub awaiting_confirm: String,
    pub awaiting_confirm_dots: String,
    pub confirmed: String,
    pub cancelled: String,
    pub waiting_answer: String,
    pub unanswered: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiMiscMessages {
    pub footer_queue: String,
    pub diff_omitted: String,
    pub read_next_line: String,
    pub read_empty_file: String,
    pub tool_no_changes: String,
    pub tool_no_preview: String,
    pub tool_img_unavailable: String,
    pub md_image_prefix: String,
    pub open_original_image: String,
    pub ttft_prefix: String,
    pub turn_cancelled: String,
    pub session_kind_label: String,
    pub switched_session: String,
    pub bg_perm_wait: String,
    pub bg_elicit_wait: String,
    pub bg_done: String,
    pub resumed_session: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionStatusMessages {
    pub waiting: String,
    pub running: String,
    pub done: String,
    pub active: String,
    pub inactive: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimeMessages {
    pub unknown: String,
    pub just_now: String,
    pub mins_ago: String,
    pub hours_ago: String,
    pub today_fmt: String,
    pub yesterday_fmt: String,
    pub compact_now: String,
    pub compact_mins: String,
    pub compact_hours: String,
    pub compact_yesterday: String,
    pub compact_days: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyboardMessages {
    pub copied_selection: String,
    pub cleared_input_confirm: String,
    pub ctrl_c_again: String,
    pub details_expanded: String,
    pub details_collapsed: String,
    pub input_and_queue_empty: String,
    pub ext_editor_unchanged: String,
    pub ext_editor_replaced: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MouseMessages {
    pub removed_image: String,
    pub opened_image: String,
    pub opened_preview: String,
    pub image_unavail: String,
    pub opened_target: String,
    pub opened_tool_image: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubagentMessages {
    pub model_prefix: String,
    pub type_prefix: String,
    pub session_prefix: String,
    pub task_prefix: String,
    pub tool_prefix: String,
    pub tokens_fmt: String,
    pub reply_prefix: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipboardMessages {
    pub file_not_found: String,
    pub read_failed: String,
    pub image_too_large: String,
    pub unsupported_format: String,
    pub clip_too_large: String,
    pub unsupported_mime: String,
    pub invalid_bmp: String,
    pub unsupported_dib: String,
    pub invalid_bmp_size: String,
    pub bmp_too_large: String,
    pub unusual_bmp: String,
    pub bmp_overflow: String,
    pub bmp_incomplete: String,
    pub png_header_err: String,
    pub png_write_err: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditorMessages {
    pub write_tmp_err: String,
    pub launch_err: String,
    pub exit_err: String,
    pub read_err: String,
    pub wait_save_msg: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcpMessages {
    pub spawn_err: String,
    pub stdin_err: String,
    pub stdout_err: String,
    pub stderr_err: String,
    pub pipe_write_err: String,
    pub exited: String,
    pub exited_tail: String,
    pub read_err: String,
    pub unknown_rpc_err: String,
    pub permission_title: String,
    pub image_placeholder: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemePresetMessages {
    pub miyu_lavender: String,
    pub miyu_night: String,
    pub catppuccin_mocha: String,
    pub rose_pine: String,
    pub kanagawa_wave: String,
    pub nord: String,
    pub everforest_dark: String,
    pub gruvbox_dark: String,
    pub dracula: String,
    pub miyu_forest: String,
    pub catppuccin_latte: String,
    pub miyu_day: String,
    pub miyu_paper: String,
    pub terminal: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeMessages {
    pub config_dir_err: String,
    pub custom_transparent: String,
    pub custom_tag: String,
    pub invalid_name: String,
    pub mkdir_err: String,
    pub custom_name_fmt: String,
    pub serialize_err: String,
    pub write_err: String,
    pub cat_transparent: String,
    pub cat_light: String,
    pub cat_dark: String,
    pub presets: ThemePresetMessages,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerMessages {
    pub artifacts_compacted_path: String,
    pub artifacts_compacted_no_path: String,
    pub backend_agy: String,
    pub backend_codex_ok: String,
    pub backend_codex_missing: String,
    pub backend_claude_ok: String,
    pub backend_claude_missing: String,
    pub backend_host_default: String,
    pub cli_missing_addr: String,
    pub cli_missing_token: String,
    pub cli_wait_needs_prompt: String,
    pub cli_send_needs_prompt: String,
    pub cli_wait_needs_target: String,
    pub cli_close_needs_target: String,
    pub cli_cwd_read_err: String,
    pub cli_not_dir: String,
    pub cli_prompt_read_err: String,
    pub cli_connect_err: String,
    pub cli_closed_empty: String,
    pub cli_parse_resp_err: String,
    pub cli_cap_header: String,
    pub cli_cap_backends: String,
    pub cli_avail: String,
    pub cli_not_installed: String,
    pub cli_default_tag: String,
    pub cli_cap_roles: String,
    pub policy_out_of_scope: String,
    pub policy_deny: String,
    pub role_researcher_desc: String,
    pub role_researcher_prompt: String,
    pub role_coder_desc: String,
    pub role_coder_prompt: String,
    pub role_reviewer_desc: String,
    pub role_reviewer_prompt: String,
    pub role_qa_desc: String,
    pub role_qa_prompt: String,
    pub role_not_found: String,
    pub server_bind_err: String,
    pub server_addr_err: String,
    pub server_host_closed: String,
    pub server_host_no_reply: String,
    pub server_bad_token: String,
    pub server_bad_json: String,
    pub server_read_timeout: String,
    pub wt_need_git_repo: String,
    pub wt_need_head: String,
    pub wt_mkdir_err: String,
    pub wt_create_err: String,
    pub wt_snapshot_err: String,
    pub wt_no_changes: String,
    pub wt_merge_conflict: String,
    pub wt_squashed: String,
    pub wt_merged: String,
    pub wt_git_exec_err: String,
    pub wt_git_exit_err: String,
    pub not_found: String,
    pub group_not_found: String,
    pub no_wait_target: String,
    pub group_note: String,
    pub wait_timeout: String,
    pub wait_done: String,
    pub replied_single: String,
    pub replied_group: String,
    pub replied_parallel: String,
    pub approval_alert: String,
    pub hard_timeout: String,
    pub reply_envelope_header: String,
    pub summary_envelope_header: String,
    pub elicit_waiting: String,
    pub elicit_toast: String,
    pub msg_chunk: String,
    pub thought_chunk: String,
    pub perm_waiting: String,
    pub perm_toast: String,
    pub backend_disconnected: String,
    pub config_not_found: String,
    pub no_worktree: String,
    pub merged_toast: String,
    pub cancel_sent: String,
    pub close_need_target: String,
    pub close_none: String,
    pub closed_list: String,
    pub closed_before_done: String,
    pub turn_cancelled: String,
    pub exec_failed: String,
    pub no_reply_body: String,
    pub wait_failed: String,
    pub wait_done_ok: String,
    pub cap_snapshot: String,
    pub list_empty: String,
    pub list_count: String,
    pub max_depth: String,
    pub max_workers: String,
    pub worktree_init_err: String,
    pub backend_start_err: String,
    pub spawned_toast: String,
    pub spawned_reply: String,
    pub worker_closed: String,
    pub sent_reply: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolLabelsUiMessages {
    pub style_zh_label: String,
    pub style_en_label: String,
    pub fold_above_full: String,
    pub fold_above_compact: String,
    pub fold_more_full: String,
    pub fold_more_compact: String,
    pub fold_step_full: String,
    pub fold_step_compact: String,
    pub fold_all_full: String,
    pub fold_all_compact: String,
    pub fold_exact_above_full: String,
    pub fold_exact_above_compact: String,
    pub fold_exact_more_full: String,
    pub fold_exact_more_compact: String,
    pub fold_full_file: String,
    pub fold_full_file_compact: String,
    pub fold_collapse: String,
    pub fold_collapse_compact: String,
    pub img_hide_arrow: String,
    pub img_hide: String,
    pub img_show_arrow: String,
    pub img_show: String,
    pub img_hide_multi: String,
    pub img_show_multi: String,
    pub open_image: String,
    pub img_count_one: String,
    pub img_count_many: String,
    pub cache_hit_full: String,
    pub cache_hit_compact: String,
    pub read_group_failed: String,
    pub top_more_compact: String,
    pub top_more_count: String,
    pub sticky_jump: String,
    pub sidebar_untitled: String,
    pub sidebar_worker_meta: String,
    pub sidebar_worker_closed: String,
    pub sidebar_context: String,
    pub sidebar_usage: String,
    pub sidebar_subagents: String,
    pub sidebar_hover_status: String,
    pub sidebar_hover_jump: String,
    pub sidebar_usage_io: String,
    pub sidebar_sessions: String,
    pub sidebar_more_count: String,
    pub sidebar_badge_run: String,
    pub sidebar_badge_ask: String,
    pub sidebar_badge_err: String,
    pub sidebar_badge_done: String,
    pub sidebar_tag_waiting: String,
    pub sidebar_tag_running: String,
    pub sidebar_tag_err_closed: String,
    pub sidebar_tag_err: String,
    pub sidebar_tag_closed: String,
    pub sidebar_tag_done_elapsed: String,
    pub sidebar_tag_done: String,
    pub sidebar_tag_idle: String,
    pub sidebar_tag_inactive: String,
    pub sidebar_tag_empty: String,
    pub sidebar_more_workers: String,
    pub sidebar_scroll_both: String,
    pub sidebar_scroll_below: String,
    pub sidebar_scroll_above: String,
    pub sidebar_wait_cnt: String,
    pub sidebar_run_cnt: String,
    pub sidebar_live_cnt: String,
    pub sidebar_wait_tag: String,
    pub sidebar_run_tag: String,
    pub sidebar_workers_hint_stop: String,
    pub sidebar_workers_hint_focus: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionCardMessages {
    pub multi_summary: String,
    pub q_multi: String,
    pub q_single: String,
    pub a_base: String,
    pub a_prefix: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoMessages {
    pub title: String,
    pub recent_2_title: String,
    pub recent_3_title: String,
    pub user_prompt: String,
    pub plan_1: String,
    pub plan_2: String,
    pub plan_3: String,
    pub plan_4: String,
    pub thought: String,
    pub assistant_md: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::collections::BTreeSet;

    fn extract_placeholders(s: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut rest = s;
        while let Some(open) = rest.find('{') {
            let after = &rest[open + 1..];
            if let Some(close) = after.find('}') {
                let inner = &after[..close];
                // Ignore JSON/code-like braces inside multi-line demo markdown
                if !inner.is_empty()
                    && inner
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    out.insert(inner.to_string());
                }
                rest = &after[close + 1..];
            } else {
                break;
            }
        }
        out
    }

    fn assert_value_parity(path: &str, zh: &Value, en: &Value) {
        match (zh, en) {
            (Value::Object(zm), Value::Object(em)) => {
                let zk: Vec<&String> = zm.keys().collect();
                let ek: Vec<&String> = em.keys().collect();
                assert_eq!(zk, ek, "Key mismatch at {path}");
                for (k, zv) in zm {
                    let ev = &em[k];
                    let child = if path.is_empty() {
                        k.clone()
                    } else {
                        format!("{path}.{k}")
                    };
                    assert_value_parity(&child, zv, ev);
                }
            }
            (Value::Array(za), Value::Array(ea)) => {
                assert_eq!(za.len(), ea.len(), "Array length mismatch at {path}");
                for (i, (zv, ev)) in za.iter().zip(ea.iter()).enumerate() {
                    assert_value_parity(&format!("{path}[{i}]"), zv, ev);
                }
            }
            (Value::String(zs), Value::String(es)) => {
                assert!(!zs.trim().is_empty(), "Empty zh string at {path}");
                assert!(!es.trim().is_empty(), "Empty en string at {path}");
                assert_eq!(
                    extract_placeholders(zs),
                    extract_placeholders(es),
                    "Placeholder mismatch at {path}: zh={zs:?} vs en={es:?}"
                );
            }
            _ => panic!("Type mismatch between zh and en at {path}"),
        }
    }

    #[test]
    fn catalogs_deserialize_and_match_parity() {
        assert!(!catalog(Locale::Zh).cli.about.is_empty());
        assert!(!catalog(Locale::En).cli.about.is_empty());

        let zh_val: Value = serde_json::from_str(include_str!("../locales/zh.json")).unwrap();
        let en_val: Value = serde_json::from_str(include_str!("../locales/en.json")).unwrap();
        assert_value_parity("", &zh_val, &en_val);
    }

    #[test]
    fn locale_switch_and_parse_work_for_zh_and_en() {
        assert_eq!(Locale::default(), Locale::Zh);
        assert_eq!(Locale::parse("en"), Some(Locale::En));
        assert_eq!(Locale::parse("ZH-CN"), Some(Locale::Zh));
        assert_eq!(Locale::parse("unknown"), None);
        assert_eq!(Locale::En.toggled(), Locale::Zh);
        assert_eq!(Locale::Zh.default_tool_labels(), ToolLabelStyle::Zh);
        assert_eq!(Locale::En.default_tool_labels(), ToolLabelStyle::Semantic);

        let prev = current();
        set(Locale::En);
        assert_eq!(current(), Locale::En);
        assert_eq!(m().app.connecting, "Connecting…");
        assert!(is_connecting_label(&m().app.connecting));
        assert!(is_connecting_label("连接中…"));
        set(prev);
    }

    #[test]
    fn fmt_replaces_without_double_expansion() {
        let out = fmt("a={a}, b={b}, c={c}", &[("a", "{b}"), ("b", "X")]);
        assert_eq!(out, "a={b}, b=X, c={c}");
    }
}

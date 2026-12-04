//! 右侧边栏（参考 LiteMiyu `ui/sidebar.rs`）：
//! 会话信息、工作区、待办、上下文进度条、Workers、最近会话与用量统计。

use std::time::Instant;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::app::{SessionLiveStatus, SidebarSessionItem, SidebarWorkerItem};
use crate::background::BackgroundTask;
use crate::linebreak;
use crate::theme;
use crate::transcript::{Transcript, short_id};
use crate::ui::HoverTarget;
use crate::ui::activity;
use crate::ui::overlay::format_compact_time;
use crate::ui::rows::ToolLabelStyle;

/// 后台任务旋转指示符（4 帧顺时针几何圆点，避免 Emoji）。
const BG_SPINNER: [&str; 4] = ["◐", "◓", "◑", "◒"];

#[derive(Default, Debug, Clone)]
pub struct SidebarHits {
    pub area: Rect,
    pub context_area: Rect,
    pub todo_area: Rect,
    pub todo_entry_id: Option<u64>,
    pub bg_rows: Vec<(u16, u64)>,         // (screen_y, entry_id)
    pub subagent_rows: Vec<(u16, u64)>,
    pub session_rows: Vec<(u16, String)>, // (screen_y, session_id)
    /// 侧边栏最大可滚动行数（`total_lines - visible_height`）
    pub max_scroll: usize,
}

pub struct SidebarData<'a> {
    pub transcript: &'a Transcript,
    pub cwd: &'a str,
    pub mode_label: &'a str,
    pub tier: Option<&'a str>,
    pub busy: bool,
    pub tick: usize,
    pub background_tasks: &'a [BackgroundTask],
    pub subagents: &'a [crate::subagent::Agent],
    pub started_at: Instant,
    pub sidebar_workers: &'a [SidebarWorkerItem],
    pub sidebar_sessions: &'a [SidebarSessionItem],
    pub active_worker_header: Option<&'a (String, String, String, bool)>,
    pub tool_labels: ToolLabelStyle,
    pub hover: &'a HoverTarget,
    pub sidebar_scroll: usize,
}

pub fn draw(frame: &mut Frame, area: Rect, data: &SidebarData<'_>) -> SidebarHits {
    let mut hits = SidebarHits {
        area,
        ..SidebarHits::default()
    };
    if area.width < 12 || area.height < 4 {
        return hits;
    }

    // 左侧柔和竖线分隔符
    let sep_lines: Vec<Line<'static>> = (0..area.height)
        .map(|_| Line::styled("│", theme::faint()))
        .collect();
    frame.render_widget(
        Paragraph::new(sep_lines),
        Rect::new(area.x, area.y, 1, area.height),
    );

    let inner = Rect::new(
        area.x + 2,
        area.y + 1,
        area.width.saturating_sub(3),
        area.height.saturating_sub(2),
    );
    let w = inner.width;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut bg_marks: Vec<(usize, u64)> = Vec::new();
    let mut subagent_marks = Vec::new();
    let mut session_marks: Vec<(usize, String)> = Vec::new();

    // 1. 会话（查看 Worker 时在顶部明确标识协议与创建者，适配当前语义语言风格）
    if let Some((w_name, w_acp, parent_short, closed)) = data.active_worker_header {
        let heading = format!("Worker · {w_name}");
        lines.push(Line::styled(linebreak::clip(&heading, w), theme::accent_bold()));
        let w_meta = data.tool_labels.sidebar_worker_meta(w_acp, parent_short, *closed);
        lines.push(Line::styled(linebreak::clip(&w_meta, w), theme::dim()));
    } else {
        let title = data
            .transcript
            .title
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| data.tool_labels.sidebar_untitled_session());
        lines.push(Line::styled(linebreak::clip(title, w), theme::side_title()));
        if let Some(sid) = &data.transcript.session_id {
            lines.push(Line::styled(format!("  #{}", short_id(sid)), theme::dim()));
        }
    }
    let meta = data.tool_labels.sidebar_mode_meta(data.mode_label, data.tier);
    lines.push(Line::styled(linebreak::clip(&meta, w), theme::faint()));

    // 2. 工作区（紧凑单行尾部优先路径，避免深层目录在侧栏顶部占据 4~5 行）
    lines.push(Line::default());
    lines.push(Line::styled(
        data.tool_labels.sidebar_workspace_title(),
        theme::side_title(),
    ));
    let collapsed_cwd = crate::paths::collapse_home_dir(data.cwd.trim());
    let short_cwd = crate::ui::format::shorten_path_left(&collapsed_cwd, w.saturating_sub(2).max(4));
    lines.push(Line::styled(format!("  {short_cwd}"), theme::dim()));

    // 2.5 子代理与后台运行任务（统一左对齐状态符 + 右对齐耗时 + 超限计数提示）
    let hover_bg = theme::palette().row_focus_bg;
    let spin_idx = ((data.started_at.elapsed().as_millis() / 250) as usize) % BG_SPINNER.len();
    let spinner = BG_SPINNER[spin_idx];
    if !data.subagents.is_empty() {
        lines.push(Line::default());
        lines.push(Line::from(vec![
            Span::styled(data.tool_labels.subagent_label(), theme::side_title()),
            Span::styled(format!(" ({})", data.subagents.len()), theme::dim()),
        ]));
        let mut recent: Vec<_> = data.subagents.iter().rev().collect();
        recent.sort_by_key(|agent| agent.phase.finished());
        let content_room = usize::from(w.saturating_sub(2));
        for agent in recent.iter().take(3) {
            subagent_marks.push((lines.len(), agent.entry_id));
            let hovered = *data.hover == HoverTarget::SidebarSubagent(agent.entry_id);
            let row_bg = if hovered {
                Style::new().bg(hover_bg)
            } else {
                Style::new()
            };
            let (sym, sym_style) = match agent.phase {
                crate::subagent::Phase::Failed => ("✕ ", theme::error().patch(row_bg)),
                crate::subagent::Phase::Completed => ("✓ ", theme::good().patch(row_bg)),
                crate::subagent::Phase::Stopped => ("○ ", theme::faint().patch(row_bg)),
                crate::subagent::Phase::Launched => ("◌ ", theme::dim().patch(row_bg)),
                crate::subagent::Phase::Launching | crate::subagent::Phase::Running => (
                    match spinner {
                        "◐" => "◐ ",
                        "◓" => "◓ ",
                        "◑" => "◑ ",
                        _ => "◒ ",
                    },
                    theme::accent().patch(row_bg),
                ),
            };
            let text_style = if hovered {
                theme::text().add_modifier(Modifier::BOLD).patch(row_bg)
            } else if agent.phase == crate::subagent::Phase::Stopped {
                theme::faint().patch(row_bg)
            } else {
                theme::dim().patch(row_bg)
            };
            let elapsed_str = agent.elapsed_label();
            let elapsed_w = elapsed_str.width();
            let headline = agent.headline_styled(data.tool_labels);
            let spans = if !elapsed_str.is_empty() && content_room > elapsed_w + 6 {
                let title_room = (content_room - elapsed_w - 1) as u16;
                let clipped = linebreak::clip(&headline, title_room);
                let pad = content_room.saturating_sub(clipped.width() + elapsed_w).max(1);
                vec![
                    Span::styled(sym, sym_style),
                    Span::styled(clipped, text_style),
                    Span::styled(" ".repeat(pad), row_bg),
                    Span::styled(elapsed_str, theme::faint().patch(row_bg)),
                ]
            } else {
                vec![
                    Span::styled(sym, sym_style),
                    Span::styled(linebreak::clip(&headline, w.saturating_sub(2)), text_style),
                ]
            };
            lines.push(pad_hover_line(spans, w, hovered, hover_bg));
        }
        if data.subagents.len() > 3 {
            lines.push(Line::styled(
                data.tool_labels.sidebar_more_count(data.subagents.len() - 3),
                theme::faint(),
            ));
        }
    }
    if !data.background_tasks.is_empty() {
        lines.push(Line::default());
        lines.push(Line::from(vec![
            Span::styled(data.tool_labels.background_tasks_label(), theme::side_title()),
            Span::styled(
                format!(" ({})", data.background_tasks.len()),
                theme::accent(),
            ),
        ]));
        let content_room = usize::from(w.saturating_sub(2));
        for task in data.background_tasks.iter().take(3) {
            let row_idx = lines.len();
            bg_marks.push((row_idx, task.entry_id));
            let is_hover =
                matches!(data.hover, HoverTarget::SidebarBackground(id) if *id == task.entry_id);
            let row_bg = if is_hover {
                Style::new().bg(hover_bg)
            } else {
                Style::new()
            };
            let lead = Span::styled(format!("{spinner} "), theme::accent().patch(row_bg));
            let text_style = if is_hover {
                theme::text().add_modifier(Modifier::BOLD).patch(row_bg)
            } else {
                theme::text()
            };
            let elapsed_str = activity::format_elapsed(task.elapsed());
            let elapsed_w = elapsed_str.width();
            let elapsed_style = if is_hover {
                theme::dim().patch(row_bg)
            } else {
                theme::faint()
            };
            let spans = if content_room > elapsed_w + 6 {
                let title_room = (content_room - elapsed_w - 1) as u16;
                let clipped = linebreak::clip(&task.label, title_room);
                let pad = content_room
                    .saturating_sub(clipped.width() + elapsed_w)
                    .max(1);
                vec![
                    lead,
                    Span::styled(clipped, text_style),
                    Span::styled(" ".repeat(pad), row_bg),
                    Span::styled(elapsed_str, elapsed_style),
                ]
            } else {
                vec![
                    lead,
                    Span::styled(linebreak::clip(&task.label, w.saturating_sub(2)), text_style),
                ]
            };
            lines.push(pad_hover_line(spans, w, is_hover, hover_bg));
        }
        if data.background_tasks.len() > 3 {
            lines.push(Line::styled(
                data.tool_labels
                    .background_more_label(data.background_tasks.len() - 3),
                theme::faint(),
            ));
        }
    }

    // 2.6 待办 Todos（默认单行摘要节省侧栏空间；展开或关闭紧凑模式时显示步骤窗口）
    let todo_rows = super::sidebar_telemetry::append_todos_section(&mut lines, data, w, hover_bg);

    // 3. 上下文（整段可点击查看状态/触发压缩）
    let context_rows =
        super::sidebar_telemetry::append_context_section(&mut lines, data, w, hover_bg);

    // 4. 高频行动区前置：Workers 与最近会话优先于被动统计，保证首屏可达
    super::sidebar_workers::append_workers_section(
        &mut lines,
        &mut session_marks,
        data.sidebar_workers,
        w,
        spinner,
        data.tool_labels,
        data.hover,
        hover_bg,
    );

    if !data.sidebar_sessions.is_empty() {
        lines.push(Line::default());
        let waiting_cnt = data
            .sidebar_sessions
            .iter()
            .filter(|s| s.status == SessionLiveStatus::WaitingInput)
            .count();
        let running_cnt = data
            .sidebar_sessions
            .iter()
            .filter(|s| s.status == SessionLiveStatus::Running)
            .count();
        let active_cnt = data
            .sidebar_sessions
            .iter()
            .filter(|s| s.status != SessionLiveStatus::Inactive)
            .count();
        let sessions_title = data.tool_labels.sidebar_sessions_title();
        let mut header_spans = vec![Span::styled(sessions_title, theme::side_title())];
        let mut header_used = sessions_title.width();
        let max_hdr = usize::from(w);
        if waiting_cnt > 0 {
            let tag = match data.tool_labels {
                ToolLabelStyle::Zh => format!("{waiting_cnt}待输入"),
                ToolLabelStyle::Semantic => format!("{waiting_cnt} wait"),
            };
            if header_used + 3 + tag.width() <= max_hdr {
                header_spans.push(Span::styled(" · ", theme::faint()));
                header_spans.push(Span::styled(
                    tag.clone(),
                    theme::warn().add_modifier(Modifier::BOLD),
                ));
                header_used += 3 + tag.width();
            }
        }
        if running_cnt > 0 {
            let tag = match data.tool_labels {
                ToolLabelStyle::Zh => format!("{running_cnt}运行"),
                ToolLabelStyle::Semantic => format!("{running_cnt} run"),
            };
            if header_used + 3 + tag.width() <= max_hdr {
                header_spans.push(Span::styled(" · ", theme::faint()));
                header_spans.push(Span::styled(tag, theme::accent()));
            }
        } else if waiting_cnt == 0 && active_cnt > 1 {
            let tag = match data.tool_labels {
                ToolLabelStyle::Zh => format!(" ({active_cnt}并行)"),
                ToolLabelStyle::Semantic => format!(" ({active_cnt} live)"),
            };
            if header_used + tag.width() <= max_hdr {
                header_spans.push(Span::styled(tag, theme::dim()));
            }
        }
        lines.push(Line::from(header_spans));

        // 左侧固定 4 列（2 列焦点箭头 + 2 列状态符号），右侧预留状态徽标或时间
        let content_room = usize::from(w.saturating_sub(4));
        for s in data.sidebar_sessions.iter().take(10) {
            let row_idx = lines.len();
            session_marks.push((row_idx, s.session_id.clone()));
            let is_cur = s.is_current;
            let is_hover =
                matches!(data.hover, HoverTarget::SidebarSession(sid) if sid == &s.session_id);
            let row_bg = if is_hover {
                Style::new().bg(hover_bg)
            } else {
                Style::new()
            };
            let focus_lead = if is_cur {
                Span::styled("❱ ", theme::accent_bold().patch(row_bg))
            } else if is_hover {
                Span::styled("› ", theme::accent().patch(row_bg))
            } else {
                Span::styled("  ", row_bg)
            };
            let (status_sym, status_sym_style, right_tag, right_style) = match s.status {
                SessionLiveStatus::WaitingInput => (
                    "◈ ",
                    theme::warn().add_modifier(Modifier::BOLD).patch(row_bg),
                    match data.tool_labels {
                        ToolLabelStyle::Zh => "待输入".to_string(),
                        ToolLabelStyle::Semantic => "Wait".to_string(),
                    },
                    theme::warn().add_modifier(Modifier::BOLD).patch(row_bg),
                ),
                SessionLiveStatus::Running => (
                    match spinner {
                        "◐" => "◐ ",
                        "◓" => "◓ ",
                        "◑" => "◑ ",
                        _ => "◒ ",
                    },
                    if is_cur {
                        theme::accent_bold().patch(row_bg)
                    } else {
                        theme::accent().patch(row_bg)
                    },
                    match data.tool_labels {
                        ToolLabelStyle::Zh => "运行中".to_string(),
                        ToolLabelStyle::Semantic => "Running".to_string(),
                    },
                    theme::accent().patch(row_bg),
                ),
                SessionLiveStatus::ActiveIdle { unread_done: true } => (
                    "◉ ",
                    theme::good().add_modifier(Modifier::BOLD).patch(row_bg),
                    data.tool_labels.sidebar_status_tag("done", None),
                    theme::good().patch(row_bg),
                ),
                SessionLiveStatus::ActiveIdle { unread_done: false } => {
                    let t = format_compact_time(&s.updated_at);
                    let tag = if t.is_empty() {
                        data.tool_labels.sidebar_status_tag("idle", None)
                    } else {
                        t
                    };
                    (
                        "● ",
                        theme::good().patch(row_bg),
                        tag,
                        if is_hover {
                            theme::text().patch(row_bg)
                        } else {
                            theme::dim().patch(row_bg)
                        },
                    )
                }
                SessionLiveStatus::Inactive => {
                    let t = format_compact_time(&s.updated_at);
                    let tag = if t.is_empty() {
                        data.tool_labels.sidebar_status_tag("inactive", None)
                    } else {
                        t
                    };
                    (
                        "○ ",
                        theme::faint().patch(row_bg),
                        tag,
                        if is_hover {
                            theme::dim().patch(row_bg)
                        } else {
                            theme::faint().patch(row_bg)
                        },
                    )
                }
            };
            let title_style = if is_hover || is_cur {
                theme::text().add_modifier(Modifier::BOLD).patch(row_bg)
            } else {
                match s.status {
                    SessionLiveStatus::WaitingInput => theme::warn().patch(row_bg),
                    SessionLiveStatus::Running
                    | SessionLiveStatus::ActiveIdle { unread_done: true } => {
                        theme::text().patch(row_bg)
                    }
                    SessionLiveStatus::ActiveIdle { unread_done: false } => {
                        theme::dim().patch(row_bg)
                    }
                    SessionLiveStatus::Inactive => theme::faint().patch(row_bg),
                }
            };
            let label = if s.title.trim().is_empty() {
                format!("#{}", short_id(&s.session_id))
            } else {
                s.title.clone()
            };
            let tag_w = right_tag.width();
            let spans = if !right_tag.is_empty() && content_room > tag_w + 4 {
                let title_room = (content_room - tag_w - 1) as u16;
                let clipped = linebreak::clip(&label, title_room);
                let pad = content_room.saturating_sub(clipped.width() + tag_w).max(1);
                vec![
                    focus_lead,
                    Span::styled(status_sym, status_sym_style),
                    Span::styled(clipped, title_style),
                    Span::styled(" ".repeat(pad), row_bg),
                    Span::styled(right_tag, right_style),
                ]
            } else {
                vec![
                    focus_lead,
                    Span::styled(status_sym, status_sym_style),
                    Span::styled(linebreak::clip(&label, w.saturating_sub(4)), title_style),
                ]
            };
            lines.push(pad_hover_line(spans, w, is_hover, hover_bg));
        }
    }

    // 5. 紧凑用量遥测（合并为 2~3 行置于底部；用户消息跳转已迁至正文顶部右侧 `more` 弹窗）
    super::sidebar_telemetry::append_usage_section(&mut lines, data);

    let max_h = usize::from(inner.height);
    let total_lines = lines.len();
    let overflow = total_lines > max_h && max_h >= 2;
    let body_h = if overflow { max_h - 1 } else { max_h };
    let max_scroll = total_lines.saturating_sub(body_h);
    let scroll = data.sidebar_scroll.min(max_scroll);
    hits.max_scroll = max_scroll;

    let visible_end = scroll + body_h;
    hits.subagent_rows.extend(
        subagent_marks
            .into_iter()
            .filter(|(row, _)| *row >= scroll && *row < visible_end)
            .map(|(row, entry)| (inner.y + (row - scroll) as u16, entry)),
    );
    if let Some((start, end)) = todo_rows {
        let vis_start = start.max(scroll);
        let vis_end = end.min(visible_end);
        if vis_start < vis_end {
            hits.todo_area = Rect::new(
                inner.x,
                inner.y + (vis_start - scroll) as u16,
                inner.width,
                (vis_end - vis_start) as u16,
            );
            hits.todo_entry_id = data.transcript.latest_plan_entry_id;
        }
    }
    if let Some((start, end)) = context_rows {
        let vis_start = start.max(scroll);
        let vis_end = end.min(visible_end);
        if vis_start < vis_end {
            hits.context_area = Rect::new(
                inner.x,
                inner.y + (vis_start - scroll) as u16,
                inner.width,
                (vis_end - vis_start) as u16,
            );
        }
    }
    for (row_idx, eid) in bg_marks {
        if row_idx >= scroll && row_idx < visible_end {
            hits.bg_rows.push((inner.y + (row_idx - scroll) as u16, eid));
        }
    }
    for (row_idx, sid) in session_marks {
        if row_idx >= scroll && row_idx < visible_end {
            hits.session_rows
                .push((inner.y + (row_idx - scroll) as u16, sid));
        }
    }

    let mut shown: Vec<Line<'static>> = lines.into_iter().skip(scroll).take(body_h).collect();
    if overflow {
        let below = max_scroll.saturating_sub(scroll);
        let hint = data.tool_labels.sidebar_scroll_hint(scroll, below);
        if !hint.is_empty() {
            shown.push(Line::styled(linebreak::clip(&hint, w), theme::faint()));
        }
    }
    frame.render_widget(Paragraph::new(shown), inner);
    hits
}

/// 悬停高亮行时补齐右侧底色到侧边栏净宽，使高亮条左右齐整。
///
/// 参数:
/// - `spans`: 行内片段
/// - `width`: 侧边栏净宽
/// - `hovered`: 是否处于悬停态
/// - `bg`: 悬停底色
///
/// 返回:
/// - 构造完毕的 `Line`
pub(super) fn pad_hover_line(
    mut spans: Vec<Span<'static>>,
    width: u16,
    hovered: bool,
    bg: ratatui::style::Color,
) -> Line<'static> {
    if hovered {
        let used: usize = spans.iter().map(|s| s.content.width()).sum();
        let pad = usize::from(width).saturating_sub(used);
        if pad > 0 {
            spans.push(Span::styled(" ".repeat(pad), Style::new().bg(bg)));
        }
    }
    Line::from(spans)
}

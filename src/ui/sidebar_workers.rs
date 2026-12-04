//! 【Worker 编排】【侧边栏独立分区渲染】在右侧边栏中将 Worker 会话与普通会话分离展示：
//! 顶部常驻总览锚点（跑/审/错/完）、待审与报错置顶高亮、1-9 快捷编号、单行心跳动作/耗时与快捷刹车提示。

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::app::{SessionLiveStatus, SidebarWorkerItem};
use crate::linebreak;
use crate::theme;
use crate::ui::HoverTarget;

/// 将 Worker 列表渲染为侧边栏行并登记每行的点击切换映射。
///
/// 参数:
/// - `lines`: 侧边栏待输出行缓冲区
/// - `session_marks`: `(行索引, slot_key)` 点击热区集合（复用会话切换通道）
/// - `workers`: 排序后的 Worker 快照列表（待审与报错已置顶）
/// - `w`: 侧边栏内容区列宽
/// - `spinner`: 当前帧的旋转指示符
/// - `hover`: 当前鼠标悬停目标
/// - `hover_bg`: 悬停底色
pub(super) fn append_workers_section(
    lines: &mut Vec<Line<'static>>,
    session_marks: &mut Vec<(usize, String)>,
    workers: &[SidebarWorkerItem],
    w: u16,
    spinner: &str,
    hover: &HoverTarget,
    hover_bg: Color,
) {
    if workers.is_empty() {
        return;
    }

    // 1. 顶部常驻总览锚点（如 `Workers (4) · 2跑 · 1审 · 1错 · 1完`）
    lines.push(Line::default());
    let waiting_cnt = workers
        .iter()
        .filter(|item| !item.closed && item.status == SessionLiveStatus::WaitingInput)
        .count();
    let error_cnt = workers
        .iter()
        .filter(|item| item.has_error && item.status != SessionLiveStatus::WaitingInput)
        .count();
    let running_cnt = workers
        .iter()
        .filter(|item| !item.closed && item.status == SessionLiveStatus::Running)
        .count();
    let done_cnt = workers
        .iter()
        .filter(|item| {
            !item.has_error
                && (item.closed || matches!(item.status, SessionLiveStatus::ActiveIdle { .. }))
        })
        .count();

    let mut header_spans = vec![Span::styled(
        format!("Workers ({})", workers.len()),
        theme::side_title(),
    )];
    if waiting_cnt > 0 {
        header_spans.push(Span::styled(" · ", theme::faint()));
        header_spans.push(Span::styled(
            format!("{waiting_cnt}审"),
            theme::warn().add_modifier(Modifier::BOLD),
        ));
    }
    if error_cnt > 0 {
        header_spans.push(Span::styled(" · ", theme::faint()));
        header_spans.push(Span::styled(
            format!("{error_cnt}错"),
            theme::error().add_modifier(Modifier::BOLD),
        ));
    }
    if running_cnt > 0 {
        header_spans.push(Span::styled(" · ", theme::faint()));
        header_spans.push(Span::styled(format!("{running_cnt}跑"), theme::good()));
    }
    if done_cnt > 0 && (running_cnt > 0 || waiting_cnt > 0 || error_cnt > 0) {
        header_spans.push(Span::styled(" · ", theme::faint()));
        header_spans.push(Span::styled(format!("{done_cnt}完"), theme::dim()));
    }
    lines.push(Line::from(header_spans));

    let content_room = usize::from(w.saturating_sub(4));
    for (idx, item) in workers.iter().take(10).enumerate() {
        let is_cur = item.is_current;
        let is_hover =
            matches!(hover, HoverTarget::SidebarSession(sid) if sid == &item.slot_key);
        let row_bg = if is_hover {
            Style::new().bg(hover_bg)
        } else {
            Style::new()
        };
        let focus_lead = if is_cur {
            Span::styled("❱ ", theme::accent_bold().patch(row_bg))
        } else if is_hover {
            Span::styled("› ", theme::accent().patch(row_bg))
        } else if idx < 9 {
            Span::styled(format!("{} ", idx + 1), theme::faint().patch(row_bg))
        } else {
            Span::styled("  ", row_bg)
        };

        let elapsed_tag = item.elapsed_secs.map(format_compact_elapsed);
        let (status_sym, status_sym_style, right_tag, right_style) = if item.status
            == SessionLiveStatus::WaitingInput
            && !item.closed
        {
            (
                "◈ ",
                theme::warn().add_modifier(Modifier::BOLD).patch(row_bg),
                "待审".to_string(),
                theme::warn().add_modifier(Modifier::BOLD).patch(row_bg),
            )
        } else if item.has_error {
            (
                "✖ ",
                theme::error().add_modifier(Modifier::BOLD).patch(row_bg),
                if item.closed {
                    "异常".to_string()
                } else {
                    "报错".to_string()
                },
                theme::error().add_modifier(Modifier::BOLD).patch(row_bg),
            )
        } else if item.closed {
            (
                "○ ",
                theme::faint().patch(row_bg),
                elapsed_tag.unwrap_or_else(|| "已关".into()),
                theme::faint().patch(row_bg),
            )
        } else {
            match item.status {
                SessionLiveStatus::WaitingInput => (
                    "◈ ",
                    theme::warn().add_modifier(Modifier::BOLD).patch(row_bg),
                    "待审".to_string(),
                    theme::warn().add_modifier(Modifier::BOLD).patch(row_bg),
                ),
                SessionLiveStatus::Running => (
                    match spinner {
                        "◐" => "◐ ",
                        "◓" => "◓ ",
                        "◑" => "◑ ",
                        _ => "◒ ",
                    },
                    theme::good().add_modifier(Modifier::BOLD).patch(row_bg),
                    elapsed_tag.unwrap_or_else(|| "运行".into()),
                    theme::good().patch(row_bg),
                ),
                SessionLiveStatus::ActiveIdle { unread_done: true } => (
                    "● ",
                    theme::good().add_modifier(Modifier::BOLD).patch(row_bg),
                    elapsed_tag
                        .map(|t| format!("完 {t}"))
                        .unwrap_or_else(|| "已完成".into()),
                    theme::good().patch(row_bg),
                ),
                SessionLiveStatus::ActiveIdle { unread_done: false } => (
                    "● ",
                    theme::dim().patch(row_bg),
                    elapsed_tag.unwrap_or_else(|| "空闲".into()),
                    if is_hover {
                        theme::text().patch(row_bg)
                    } else {
                        theme::dim().patch(row_bg)
                    },
                ),
                SessionLiveStatus::Inactive => (
                    "○ ",
                    theme::faint().patch(row_bg),
                    "已关".to_string(),
                    theme::faint().patch(row_bg),
                ),
            }
        };

        let title_style = if is_hover || is_cur {
            theme::text().add_modifier(Modifier::BOLD).patch(row_bg)
        } else if item.status == SessionLiveStatus::WaitingInput && !item.closed {
            theme::warn().add_modifier(Modifier::BOLD).patch(row_bg)
        } else if item.has_error {
            theme::error().patch(row_bg)
        } else if item.closed {
            theme::faint().patch(row_bg)
        } else {
            match item.status {
                SessionLiveStatus::Running
                | SessionLiveStatus::ActiveIdle { unread_done: true } => {
                    theme::text().patch(row_bg)
                }
                SessionLiveStatus::ActiveIdle { unread_done: false } => {
                    theme::dim().patch(row_bg)
                }
                SessionLiveStatus::WaitingInput => theme::warn().patch(row_bg),
                SessionLiveStatus::Inactive => theme::faint().patch(row_bg),
            }
        };

        // 2. 首行：编号/焦点 + 状态色标 + Worker 名称 + 右侧状态/耗时
        let right_w = right_tag.width();
        let name_room = content_room.saturating_sub(right_w + 1).max(4);
        let clipped_name = linebreak::clip(&item.name, name_room as u16);
        let used = clipped_name.width();
        let pad = content_room.saturating_sub(used + right_w).max(1);

        let row_idx = lines.len();
        session_marks.push((row_idx, item.slot_key.clone()));
        lines.push(pad_line(
            vec![
                focus_lead,
                Span::styled(status_sym, status_sym_style),
                Span::styled(clipped_name, title_style),
                Span::styled(" ".repeat(pad), row_bg),
                Span::styled(right_tag, right_style),
            ],
            w,
            is_hover,
            hover_bg,
        ));

        // 3. 次行：单行心跳（优先展示当前动作；否则展示 ACP/模型/分组）与聚焦快捷刹车提示
        let meta_text = build_worker_subline(item);
        let meta_style = if is_hover {
            theme::dim().patch(row_bg)
        } else {
            theme::faint().patch(row_bg)
        };
        let sub_idx = lines.len();
        session_marks.push((sub_idx, item.slot_key.clone()));
        lines.push(pad_line(
            vec![
                Span::styled("    ", row_bg),
                Span::styled(linebreak::clip(&meta_text, w.saturating_sub(4)), meta_style),
            ],
            w,
            is_hover,
            hover_bg,
        ));
    }

    // 4. 底部紧凑快捷键提示（仅在多 Worker 或存在运行中 Worker 时提示 Alt+1..9 秒切与 Esc 刹车）
    if workers.len() > 1 || running_cnt > 0 || waiting_cnt > 0 {
        let hint = if workers.iter().any(|item| item.is_current && item.status == SessionLiveStatus::Running) {
            "  Alt+1..9 切入 · Esc 中断"
        } else {
            "  Alt+1..9 秒切聚焦"
        };
        lines.push(Line::styled(
            linebreak::clip(hint, w),
            theme::faint(),
        ));
    }
}

fn build_worker_subline(item: &SidebarWorkerItem) -> String {
    if let Some(action) = item
        .current_action
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !item.closed
    {
        return format!("{} · {}", item.acp_label, action);
    }
    let mut parts = vec![item.acp_label.clone()];
    if let Some(r) = &item.role {
        parts.push(r.clone());
    }
    if !item.model_label.trim().is_empty() && item.model_label != "连接中…" {
        parts.push(item.model_label.clone());
    }
    if let Some(g) = &item.group {
        parts.push(format!("#{g}"));
    }
    parts.join(" · ")
}

fn format_compact_elapsed(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else {
        format!("{}m{}s", secs / 60, secs % 60)
    }
}

fn pad_line(
    mut spans: Vec<Span<'static>>,
    width: u16,
    highlight: bool,
    bg: Color,
) -> Line<'static> {
    if highlight {
        let used: usize = spans.iter().map(|s| s.content.width()).sum();
        let pad = usize::from(width).saturating_sub(used);
        if pad > 0 {
            spans.push(Span::styled(" ".repeat(pad), Style::new().bg(bg)));
        }
    }
    Line::from(spans)
}

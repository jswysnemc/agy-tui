//! 【Worker 编排】【侧边栏独立分区渲染】在右侧边栏中将 Worker 会话与普通会话分离展示，
//! 清晰呈现每个 Worker 的实时状态（待输入 / 运行中 / 已完成 / 空闲 / 已关闭）以及所绑定的 ACP 协议与模型。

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
/// - `workers`: 排序后的 Worker 快照列表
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

    lines.push(Line::default());
    let waiting_cnt = workers
        .iter()
        .filter(|item| item.status == SessionLiveStatus::WaitingInput)
        .count();
    let running_cnt = workers
        .iter()
        .filter(|item| item.status == SessionLiveStatus::Running)
        .count();
    let mut header_spans = vec![Span::styled(
        format!("Workers ({})", workers.len()),
        theme::side_title(),
    )];
    if waiting_cnt > 0 {
        header_spans.push(Span::styled(" · ", theme::faint()));
        header_spans.push(Span::styled(
            format!("{waiting_cnt}待输入"),
            theme::warn().add_modifier(Modifier::BOLD),
        ));
    }
    if running_cnt > 0 {
        header_spans.push(Span::styled(" · ", theme::faint()));
        header_spans.push(Span::styled(format!("{running_cnt}运行"), theme::accent()));
    }
    lines.push(Line::from(header_spans));

    let content_room = usize::from(w.saturating_sub(4));
    for item in workers.iter().take(10) {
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
        } else {
            Span::styled("  ", row_bg)
        };
        let (status_sym, status_sym_style, right_tag, right_style) = if item.closed {
            (
                "○ ",
                theme::faint().patch(row_bg),
                "已关闭".to_string(),
                theme::faint().patch(row_bg),
            )
        } else {
            match item.status {
                SessionLiveStatus::WaitingInput => (
                    "◈ ",
                    theme::warn().add_modifier(Modifier::BOLD).patch(row_bg),
                    "待输入".to_string(),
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
                    "运行中".to_string(),
                    theme::accent().patch(row_bg),
                ),
                SessionLiveStatus::ActiveIdle { unread_done: true } => (
                    "● ",
                    theme::good().add_modifier(Modifier::BOLD).patch(row_bg),
                    "已完成".to_string(),
                    theme::good().patch(row_bg),
                ),
                SessionLiveStatus::ActiveIdle { unread_done: false } => (
                    "● ",
                    theme::good().patch(row_bg),
                    "空闲".to_string(),
                    if is_hover {
                        theme::text().patch(row_bg)
                    } else {
                        theme::dim().patch(row_bg)
                    },
                ),
                SessionLiveStatus::Inactive => (
                    "○ ",
                    theme::faint().patch(row_bg),
                    "已关闭".to_string(),
                    theme::faint().patch(row_bg),
                ),
            }
        };

        let title_style = if is_hover || is_cur {
            theme::text().add_modifier(Modifier::BOLD).patch(row_bg)
        } else if item.closed {
            theme::faint().patch(row_bg)
        } else {
            match item.status {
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

        // 1. 首行：状态图标 + Worker 名称 + 右侧状态徽标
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

        // 2. 次行：ACP 协议与模型短标签（同样支持点击切换）
        let meta_text = if item.model_label.trim().is_empty() || item.model_label == "连接中…" {
            item.acp_label.clone()
        } else {
            format!("{} · {}", item.acp_label, item.model_label)
        };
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

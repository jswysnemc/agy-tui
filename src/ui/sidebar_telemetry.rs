//! 侧边栏待办（Todos）、上下文进度条与紧凑用量遥测区块渲染。

use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

use crate::linebreak;
use crate::theme;
use crate::todo::{self, TodoStatus};
use crate::transcript::format_short;

use super::HoverTarget;
use super::sidebar::{SidebarData, pad_hover_line};

/// 追加侧边栏待办（Todos）区块：即使左侧停靠条收起为单行，右侧侧边栏仍始终保持多行步骤排版。
///
/// 参数:
/// - `lines`: 侧边栏行缓冲
/// - `data`: 侧边栏只读状态快照
/// - `w`: 侧边栏内容净宽
/// - `hover_bg`: 悬停态行背景色
///
/// 返回:
/// - `Some((start_row, end_row))` 待办区块行区间，供点击命中计算；无待办时返回 `None`
pub(super) fn append_todos_section(
    lines: &mut Vec<Line<'static>>,
    data: &SidebarData<'_>,
    w: u16,
    hover_bg: Color,
) -> Option<(usize, usize)> {
    if data.transcript.latest_plan.is_empty() {
        return None;
    }

    // 1. 构建标题与完成进度计数
    lines.push(Line::default());
    let todo_start = lines.len();
    let todo_hover = matches!(data.hover, HoverTarget::SidebarTodo);
    let row_bg = if todo_hover {
        Style::new().bg(hover_bg)
    } else {
        Style::new()
    };
    let counts = todo::count_items(&data.transcript.latest_plan);
    let all_done = counts.all_done();
    let title_style = if todo_hover {
        theme::accent_bold().patch(row_bg)
    } else if all_done {
        theme::good()
    } else {
        theme::side_title()
    };
    let count_style = if all_done {
        theme::good().patch(row_bg)
    } else if counts.failed > 0 {
        theme::error().patch(row_bg)
    } else {
        theme::accent().patch(row_bg)
    };
    let head_spans = vec![
        Span::styled(data.tool_labels.plan_title(), title_style),
        Span::styled(
            format!(" ({}/{})", counts.finished(), counts.total),
            count_style,
        ),
    ];
    lines.push(pad_hover_line(head_spans, w, todo_hover, hover_bg));

    // 2. 侧边栏始终保持多行滑动窗口步骤展示，悬停时仅叠加底色以保留 Failed/Completed 原语义色
    let (window, above, below) = todo::visible_window(&data.transcript.latest_plan, 6);
    let text_room = w.saturating_sub(4).max(4);
    if above > 0 {
        lines.push(pad_hover_line(
            vec![Span::styled(
                data.tool_labels.todo_omitted_above(above, true),
                theme::faint().patch(row_bg),
            )],
            w,
            todo_hover,
            hover_bg,
        ));
    }
    for item in window {
        let st = todo::parse_status(&item.status);
        let (sym, sym_style, text_style) =
            todo::status_visual(st, data.busy && st == TodoStatus::InProgress, data.tick);
        let shown_text_style = text_style.patch(row_bg);
        lines.push(pad_hover_line(
            vec![
                Span::styled("  ", row_bg),
                Span::styled(format!("{sym} "), sym_style.patch(row_bg)),
                Span::styled(linebreak::clip(&item.content, text_room), shown_text_style),
            ],
            w,
            todo_hover,
            hover_bg,
        ));
    }
    if below > 0 {
        lines.push(pad_hover_line(
            vec![Span::styled(
                data.tool_labels.todo_omitted_below(below),
                theme::faint().patch(row_bg),
            )],
            w,
            todo_hover,
            hover_bg,
        ));
    }

    Some((todo_start, lines.len()))
}

/// 追加侧边栏上下文窗口占用区块（含 75% 告警与 90% 危险阶梯染色，适配当前语义语言风格）。
///
/// 参数:
/// - `lines`: 侧边栏行缓冲
/// - `data`: 侧边栏只读状态快照
/// - `w`: 侧边栏内容净宽
/// - `hover_bg`: 悬停态行背景色
///
/// 返回:
/// - `Some((start_row, end_row))` 上下文区块行区间；窗口未知时返回 `None`
pub(super) fn append_context_section(
    lines: &mut Vec<Line<'static>>,
    data: &SidebarData<'_>,
    w: u16,
    hover_bg: Color,
) -> Option<(usize, usize)> {
    if data.transcript.context_window == 0 {
        return None;
    }

    lines.push(Line::default());
    let ctx_start = lines.len();
    let ctx_hover = matches!(data.hover, HoverTarget::SidebarContext);
    let ctx_title_style = if ctx_hover {
        theme::accent_bold().bg(hover_bg)
    } else {
        theme::side_title()
    };
    let ctx_meta_style = if ctx_hover {
        theme::text().bg(hover_bg)
    } else {
        theme::dim()
    };
    lines.push(pad_hover_line(
        vec![Span::styled(
            data.tool_labels.sidebar_context_title(),
            ctx_title_style,
        )],
        w,
        ctx_hover,
        hover_bg,
    ));

    let used = data.transcript.context_used;
    let win = data.transcript.context_window;
    let pct = (used as f64 / win.max(1) as f64) * 100.0;
    lines.push(pad_hover_line(
        vec![Span::styled(
            format!("  {} / {} · {:.1}%", format_short(used), format_short(win), pct),
            ctx_meta_style,
        )],
        w,
        ctx_hover,
        hover_bg,
    ));

    let bar_w = usize::from(w.saturating_sub(2)).clamp(8, 22);
    let raw_filled = ((used as f64 / win.max(1) as f64) * bar_w as f64).round() as usize;
    let filled = if used > 0 { raw_filled.max(1) } else { 0 }.min(bar_w);
    let empty = bar_w.saturating_sub(filled);
    let bar_pad = if ctx_hover {
        Style::new().bg(hover_bg)
    } else {
        Style::new()
    };
    let bar_fill_style = if pct >= 90.0 {
        theme::error()
    } else if pct >= 75.0 {
        theme::warn()
    } else {
        theme::accent()
    };
    lines.push(pad_hover_line(
        vec![
            Span::styled("  ", bar_pad),
            Span::styled("▰".repeat(filled), bar_fill_style.patch(bar_pad)),
            Span::styled("▱".repeat(empty), theme::faint().patch(bar_pad)),
        ],
        w,
        ctx_hover,
        hover_bg,
    ));

    Some((ctx_start, lines.len()))
}

/// 追加侧边栏底部的紧凑用量遥测区块（总计、缓存命中率及输入输出统计，适配语义语言风格）。
///
/// 参数:
/// - `lines`: 侧边栏行缓冲
/// - `data`: 侧边栏只读状态快照
pub(super) fn append_usage_section(lines: &mut Vec<Line<'static>>, data: &SidebarData<'_>) {
    let total_io = data.transcript.total_input + data.transcript.total_output;
    if total_io == 0 {
        return;
    }

    lines.push(Line::default());
    let denom = data.transcript.total_input + data.transcript.total_cached_read;
    let cache_suffix = if denom > 0 && data.transcript.total_cached_read > 0 {
        let hit = (data.transcript.total_cached_read * 100) / denom;
        format!(" · {}", data.tool_labels.cache_hit_label(hit, false))
    } else {
        String::new()
    };
    lines.push(Line::from(vec![
        Span::styled(data.tool_labels.sidebar_usage_title(), theme::side_title()),
        Span::styled(
            format!(
                " · {}{cache_suffix}",
                format_short(total_io + data.transcript.total_cached_read)
            ),
            theme::dim(),
        ),
    ]));
    lines.push(Line::styled(
        data.tool_labels.sidebar_usage_io(
            &format_short(data.transcript.total_input),
            &format_short(data.transcript.total_output),
        ),
        theme::dim(),
    ));
}

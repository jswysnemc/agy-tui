//! 主视图顶部黏性用户消息条与顶部右侧 `more` 消息跳转入口（独立导航着色，避免与正文消息混淆）。

use std::collections::HashMap;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::linebreak;
use crate::theme;
use crate::transcript::{EntryKind, Transcript};

use super::HoverTarget;
use super::rows::ToolLabelStyle;

/// 顶部黏性用户消息条与右侧 `more` 弹窗入口的鼠标命中热区。
#[derive(Default, Debug, Clone)]
pub struct StickyPromptHit {
    /// 点击跳转至黏性用户消息的热区（不含右侧 `more` 按钮）
    pub area: Rect,
    pub entry_id: Option<u64>,
    /// 顶部右侧 `more` / `更多` 按钮热区（点击弹出全部用户消息跳转弹窗）
    pub more_area: Rect,
}

/// 构造顶部右侧 `more` 导航徽标的视觉片段与占用列宽（使用 `picked` 专属导航色与胶囊/方括号形态，与正文消息严格区分）。
///
/// 参数:
/// - `label`: 文本标签（如 `more (11) ▾` / `更多 (11) ▾`）
/// - `hovered`: 当前是否处于悬停态
/// - `on_sticky_bar`: 是否嵌入在黏性条上（不透明主题下使用更高一层底色区分胶囊）
///
/// 返回:
/// - `(渲染片段列表, 总显示列宽)`
fn build_more_badge_spans(
    label: String,
    hovered: bool,
    on_sticky_bar: bool,
) -> (Vec<Span<'static>>, usize) {
    let p = theme::palette();
    let transparent = p.surface == Color::Reset;
    if transparent {
        let total = label.width() + 2;
        if hovered {
            return (
                vec![Span::styled(format!("[{label}]"), theme::picked_bar())],
                total,
            );
        }
        return (
            vec![
                Span::styled("[", theme::faint()),
                Span::styled(label, theme::picked()),
                Span::styled("]", theme::faint()),
            ],
            total,
        );
    }
    let padded = format!(" {label} ");
    let total = padded.width();
    let style = if hovered {
        theme::picked_bar()
    } else {
        let chip_bg = if on_sticky_bar {
            p.row_focus_bg
        } else {
            p.surface
        };
        theme::picked().bg(chip_bg)
    };
    (vec![Span::styled(padded, style)], total)
}

/// 解析当前视口上方最近一条已滚出的用户消息（直接按 `entry_start < scroll` 判定，避免回合分隔空行导致闪烁消失）。
///
/// 参数:
/// - `transcript`: 当前会话记录
/// - `entry_starts`: 各条目在正文渲染行中的起始行号映射
/// - `scroll`: 当前视口顶部行偏移
///
/// 返回:
/// - 存在已滚出视口顶部的用户消息时返回 `Some((entry_id, 用户消息原文))`，否则返回 `None`
pub(super) fn resolve<'a>(
    transcript: &'a Transcript,
    entry_starts: &HashMap<u64, usize>,
    scroll: usize,
) -> Option<(u64, &'a str)> {
    if scroll == 0 {
        return None;
    }
    for entry in transcript.entries.iter().rev() {
        if !matches!(entry.kind, EntryKind::User { .. }) {
            continue;
        }
        let Some(&start) = entry_starts.get(&entry.id) else {
            continue;
        };
        if start < scroll {
            let trimmed = entry.text.trim();
            if !trimmed.is_empty() {
                return Some((entry.id, trimmed));
            }
        }
    }
    None
}

/// 【主视图】【顶部黏性用户条】在主栏顶部单行渲染滚出视口的上条用户消息，并在最右侧附带专属导航着色的 `↑ Jump` 与 `more` 胶囊入口。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `area`: 黏性条所在矩形（单行）
/// - `entry_id`: 关联用户消息条目 ID
/// - `raw_text`: 用户消息原始文本
/// - `user_prompt_count`: 当前会话的用户消息总数
/// - `tool_labels`: 当前语义语言风格
/// - `hover`: 当前鼠标悬停目标
///
/// 返回:
/// - 包含跳转热区与 `more` 按钮热区的 `StickyPromptHit`
#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    frame: &mut Frame,
    area: Rect,
    entry_id: u64,
    raw_text: &str,
    user_prompt_count: usize,
    tool_labels: ToolLabelStyle,
    hover: &HoverTarget,
) -> StickyPromptHit {
    if area.width < 12 || area.height == 0 {
        return StickyPromptHit::default();
    }

    // 1. 压缩多行用户消息为紧凑单行摘要
    let one_line: String = raw_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if one_line.is_empty() {
        return StickyPromptHit::default();
    }

    let p = theme::palette();
    let transparent = p.surface == Color::Reset;
    let is_prompt_hover = matches!(hover, HoverTarget::StickyUserPrompt(id) if *id == entry_id);
    let is_more_hover = matches!(hover, HoverTarget::TopMore);
    let base_bg = if transparent {
        Style::new()
    } else {
        Style::new().bg(p.surface)
    };
    let prompt_bg = if is_prompt_hover {
        Style::new().bg(p.row_focus_bg)
    } else {
        base_bg
    };
    let bar_style = if is_prompt_hover {
        theme::accent_bold().patch(prompt_bg)
    } else {
        theme::user_bar().patch(base_bg)
    };
    let text_style = if is_prompt_hover {
        theme::text().patch(prompt_bg)
    } else {
        theme::dim().patch(base_bg)
    };
    // 顶部右侧 `↑ Jump` 采用专属 `accent` 导航色，悬停反白为 `picked_bar`，与灰色消息正文严格区分
    let jump_style = if is_prompt_hover {
        theme::picked_bar()
    } else {
        theme::accent().patch(base_bg)
    };

    // 2. 右侧布局：`↑ Jump  [more (N) ▾]`（窄屏自动省略 `↑ Jump` 与计数，确保 `more` 始终清晰可达）
    let total_w = usize::from(area.width);
    let compact_more = total_w < 50;
    let more_label = tool_labels.top_more_label(user_prompt_count, compact_more);
    let (more_spans, more_w) = build_more_badge_spans(more_label, is_more_hover, true);
    let show_more = user_prompt_count > 0 && total_w >= more_w + 10;

    let jump_text = if transparent {
        tool_labels.sticky_jump_hint().to_string()
    } else {
        format!(" {} ", tool_labels.sticky_jump_hint())
    };
    let jump_w = jump_text.width();
    let sep_w = 1usize;
    let show_jump = if show_more {
        total_w >= jump_w + sep_w + more_w + 18
    } else {
        total_w >= jump_w + 16
    };

    let right_content_w = if show_more && show_jump {
        jump_w + sep_w + more_w
    } else if show_more {
        more_w
    } else if show_jump {
        jump_w
    } else {
        0
    };
    let right_reserved = if right_content_w > 0 {
        right_content_w + 2
    } else {
        0
    };
    let text_room = total_w.saturating_sub(2 + right_reserved).max(4);
    let clipped = linebreak::clip(&one_line, text_room as u16);

    let mut spans = vec![
        Span::styled("┃ ", bar_style),
        Span::styled(clipped.clone(), text_style),
    ];
    let left_used = 2 + clipped.width();
    let gap = total_w.saturating_sub(left_used + right_content_w);
    if gap > 0 {
        spans.push(Span::styled(" ".repeat(gap), prompt_bg));
    }
    if show_jump {
        spans.push(Span::styled(jump_text, jump_style));
        if show_more {
            spans.push(Span::styled(" ", base_bg));
        }
    }
    let more_area = if show_more {
        spans.extend(more_spans);
        let mw = u16::try_from(more_w).unwrap_or(0).min(area.width);
        Rect::new(area.right().saturating_sub(mw), area.y, mw, 1)
    } else {
        Rect::default()
    };

    frame.render_widget(Paragraph::new(Line::from(spans)), area);
    let prompt_w = if more_area.width > 0 {
        more_area.x.saturating_sub(area.x)
    } else {
        area.width
    };
    StickyPromptHit {
        area: Rect::new(area.x, area.y, prompt_w, 1),
        entry_id: Some(entry_id),
        more_area,
    }
}

/// 【主视图】【顶部右侧 more 入口】未展示黏性条时，在主栏顶部最右侧渲染独立专属导航着色的 `more` 胶囊按钮。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `area`: 顶部行矩形（单行）
/// - `user_prompt_count`: 当前会话用户消息总数
/// - `tool_labels`: 当前语义语言风格
/// - `hover`: 当前鼠标悬停目标
///
/// 返回:
/// - `more` 按钮点击热区；无用户消息或宽度不足时返回默认空 `Rect`
pub(super) fn draw_top_more(
    frame: &mut Frame,
    area: Rect,
    user_prompt_count: usize,
    tool_labels: ToolLabelStyle,
    hover: &HoverTarget,
) -> Rect {
    if user_prompt_count == 0 || area.width < 10 || area.height == 0 {
        return Rect::default();
    }
    let compact = area.width < 26;
    let label = tool_labels.top_more_label(user_prompt_count, compact);
    let is_hover = matches!(hover, HoverTarget::TopMore);
    let (spans, total_w) = build_more_badge_spans(label, is_hover, false);
    let hit_w = u16::try_from(total_w).unwrap_or(0).min(area.width);
    if hit_w == 0 {
        return Rect::default();
    }
    let hit = Rect::new(area.right().saturating_sub(hit_w), area.y, hit_w, 1);
    frame.render_widget(Paragraph::new(Line::from(spans)), hit);
    hit
}

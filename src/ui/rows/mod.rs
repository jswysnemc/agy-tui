//! 正文时间线行构建器与 Markdown 宽度缓存。

use std::collections::HashMap;
use std::sync::Arc;

use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::acp::ToolDiff;
use crate::diff;
use crate::linebreak;
use crate::markdown::{self, MdRenderResult};
use crate::term_image::{self, ImageProtocol};
use crate::theme;
use crate::transcript::{
    Entry, EntryKind, FoldSection, ThoughtDisplay, Transcript, format_duration, format_short,
};

mod fold;
mod plan;
mod read_group;
mod read_preview;
mod subagent;
mod tool;
mod tool_image;
pub mod tool_labels;
mod tool_meta;
mod user_image;

pub use fold::{InlineAction, InlineButton};
pub use tool_labels::ToolLabelStyle;
use tool::build_tool;

pub(super) const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

#[derive(Debug, Clone, Copy, Default)]
pub struct RowCopyMeta {
    /// 正文起始列偏移（相对 `body_area.x`，划词复制时自动跳过左侧装饰列）
    pub content_left: u16,
    /// 纯装饰行（如代码块语言标签行、用户消息上下空边框），多行框选时自动跳过
    pub decorative: bool,
    /// 软折行产生的续行，复制时无缝拼接到上一行
    pub join_previous: bool,
}

#[derive(Debug, Clone)]
pub struct RenderRow {
    pub entry_id: u64,
    pub spans: Vec<Span<'static>>,
    pub links: Vec<(u16, u16, String)>,
    pub buttons: Vec<InlineButton>,
    pub action: RowAction,
    pub copy_meta: RowCopyMeta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAction {
    None,
    Toggle,
    ToggleReadGroup,
    Fold(FoldSection),
}

#[derive(Hash, PartialEq, Eq)]
struct CacheKey {
    entry_id: u64,
    width: u16,
    theme_revision: u64,
    protocol: ImageProtocol,
}

#[derive(Hash, PartialEq, Eq)]
struct ThoughtCacheKey {
    entry_id: u64,
    width: u16,
}

pub struct MdCache {
    entries: HashMap<CacheKey, (usize, MdRenderResult)>,
    thoughts: HashMap<ThoughtCacheKey, (usize, Vec<String>)>,
    diffs: HashMap<(u64, usize), (usize, usize, diff::ComputedDiff)>,
    read_files: HashMap<String, Option<Arc<Vec<String>>>>,
}

impl MdCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            thoughts: HashMap::new(),
            diffs: HashMap::new(),
            read_files: HashMap::new(),
        }
    }

    /// 读取并缓存本地文件按行切分结果，避免读取预览在每帧重绘时重复读盘。
    ///
    /// 参数:
    /// - `path`: 本地文件路径
    ///
    /// 返回:
    /// - 文件可读且不超过 2MB 时返回按行切分的共享切片
    pub(super) fn read_local_file(&mut self, path: &str) -> Option<Arc<Vec<String>>> {
        if let Some(cached) = self.read_files.get(path) {
            return cached.clone();
        }
        if self.read_files.len() > 128 {
            self.read_files.clear();
        }
        let loaded = std::fs::metadata(path)
            .ok()
            .filter(|m| m.is_file() && m.len() <= 2 * 1024 * 1024)
            .and_then(|_| std::fs::read_to_string(path).ok())
            .map(|content| {
                let norm = crate::sanitize::normalize_line_endings(&content);
                Arc::new(norm.lines().map(String::from).collect())
            });
        self.read_files.insert(path.to_string(), loaded.clone());
        loaded
    }

    /// 渲染或命中缓存的 Markdown 行集合（同一 entry 流式增长时原地覆盖，避免清空历史缓存）。
    ///
    /// 参数:
    /// - `entry_id`: 对话条目唯一 ID
    /// - `text`: Markdown 源码
    /// - `width`: 渲染宽度
    ///
    /// 返回:
    /// - 已渲染的 `MdLine` 切片
    pub fn render(&mut self, entry_id: u64, text: &str, width: u16) -> &MdRenderResult {
        let key = CacheKey {
            entry_id,
            width,
            theme_revision: theme::revision(),
            protocol: term_image::detect_protocol(),
        };
        if self.entries.len() > 512 && !self.entries.contains_key(&key) {
            self.entries.clear();
        }
        let text_len = text.len();
        let slot = self
            .entries
            .entry(key)
            .or_insert_with(|| (usize::MAX, MdRenderResult::default()));
        if slot.0 != text_len {
            slot.0 = text_len;
            slot.1 = markdown::render_rich(text, width);
        }
        &slot.1
    }

    /// 缓存思考文本按宽度的折行结果，避免每 32ms 重跑历史思考的字素切分与折行。
    ///
    /// 参数:
    /// - `entry_id`: 思考条目 ID
    /// - `trimmed`: 去除首尾空白后的思考文本
    /// - `inner_w`: 可用列宽
    ///
    /// 返回:
    /// - 折行后的字符串切片
    pub fn wrap_thought(&mut self, entry_id: u64, trimmed: &str, inner_w: usize) -> &[String] {
        let key = ThoughtCacheKey {
            entry_id,
            width: u16::try_from(inner_w).unwrap_or(u16::MAX),
        };
        if self.thoughts.len() > 512 && !self.thoughts.contains_key(&key) {
            self.thoughts.clear();
        }
        let text_len = trimmed.len();
        let slot = self
            .thoughts
            .entry(key)
            .or_insert_with(|| (usize::MAX, Vec::new()));
        if slot.0 != text_len {
            let clean = crate::sanitize::sanitize_multiline(trimmed, 4);
            let mut wrapped = Vec::new();
            for raw_line in clean.lines() {
                let cells: Vec<&str> = raw_line.graphemes(true).collect();
                for range in linebreak::lines(&cells, inner_w) {
                    wrapped.push(cells[range].concat());
                }
            }
            slot.0 = text_len;
            slot.1 = wrapped;
        }
        &slot.1
    }

    /// 缓存工具调用的 Myers Diff 计算结果，避免折叠或历史编辑记录每帧重复计算。
    ///
    /// 参数:
    /// - `entry_id`: 工具条目 ID
    /// - `diff_idx`: 条目内第几个文件 diff
    /// - `td`: 原始新旧文本
    ///
    /// 返回:
    /// - 缓存的 `ComputedDiff` 副本
    pub fn compute_diff(
        &mut self,
        entry_id: u64,
        diff_idx: usize,
        td: &ToolDiff,
    ) -> diff::ComputedDiff {
        let key = (entry_id, diff_idx);
        if self.diffs.len() > 512 && !self.diffs.contains_key(&key) {
            self.diffs.clear();
        }
        let old_len = td.old_text.len();
        let new_len = td.new_text.len();
        if let Some((ol, nl, cached)) = self.diffs.get(&key)
            && *ol == old_len
            && *nl == new_len
        {
            return cached.clone();
        }
        let computed = diff::compute(&td.old_text, &td.new_text);
        self.diffs.insert(key, (old_len, new_len, computed.clone()));
        computed
    }
}

/// 正文时间线中的内联图片占位块（当整块完整落入视口且无弹窗遮挡时，叠加高清图形协议绘制）。
#[derive(Debug, Clone)]
pub struct BodyImageBlock {
    pub slot_key: String,
    pub row_index: usize,
    pub col_offset: u16,
    pub cols: u16,
    pub rows: u16,
    pub content_hash: u64,
    pub source: crate::term_image::ImageSource,
    /// 为 `true` 时在原生图形叠绘前清空该行半块占位像素；行内/表格公式本身已用透明空格占位，置 `false` 保护同行文本与表格竖线
    pub clear_halfblocks: bool,
    pub placement_kind: crate::term_image::PlacementKind,
}

pub struct BuiltBody {
    pub rows: Vec<RenderRow>,
    pub entry_starts: HashMap<u64, usize>,
    pub inline_images: Vec<BodyImageBlock>,
}

pub fn build_body(
    transcript: &Transcript,
    subagents: &[crate::subagent::Agent],
    width: u16,
    busy: bool,
    tick: usize,
    tool_labels: ToolLabelStyle,
    cache: &mut MdCache,
) -> BuiltBody {
    let width = width.max(16);
    let mut rows = Vec::new();
    let mut entry_starts = HashMap::new();
    let mut inline_images = Vec::new();

    let entries = &transcript.entries;
    let mut idx = 0usize;
    while idx < entries.len() {
        if idx > 0 {
            let need_gap = !matches!(
                (&entries[idx - 1].kind, &entries[idx].kind),
                (EntryKind::Tool { .. }, EntryKind::Tool { .. })
            );
            if need_gap {
                rows.push(blank_row(entries[idx].id));
            }
        }

        // 连续 2 条及以上纯文本读取归并为紧凑「探索 aa bb cc」；展开后原地展示逐条「读取 ...」
        if read_group::is_groupable_read_entry(&entries[idx], subagents) {
            let mut end = idx + 1;
            while end < entries.len()
                && read_group::is_groupable_read_entry(&entries[end], subagents)
            {
                end += 1;
            }
            if end - idx >= 2 {
                let group = &entries[idx..end];
                let group_id = group[0].id;
                if !transcript.is_read_group_expanded(group_id) {
                    let row_start = rows.len();
                    for e in group {
                        entry_starts.insert(e.id, row_start);
                    }
                    read_group::build_collapsed_read_group(group, width, tick, tool_labels, &mut rows);
                    idx = end;
                    continue;
                }
                read_group::build_expanded_read_group_header(group, width, tick, tool_labels, &mut rows);
                for entry in group {
                    entry_starts.insert(entry.id, rows.len());
                    if let EntryKind::Tool {
                        name,
                        title,
                        kind,
                        status,
                        raw_input,
                        output,
                        diffs,
                        images,
                        expanded,
                        image_collapsed,
                        ..
                    } = &entry.kind
                    {
                        build_tool(
                            entry.id,
                            transcript,
                            name,
                            title,
                            kind,
                            status,
                            raw_input.as_ref(),
                            output,
                            diffs,
                            images,
                            *expanded,
                            *image_collapsed,
                            width,
                            tick,
                            tool_labels,
                            cache,
                            &mut rows,
                            &mut inline_images,
                        );
                    }
                }
                idx = end;
                continue;
            }
        }

        let entry = &entries[idx];
        entry_starts.insert(entry.id, rows.len());
        match &entry.kind {
            EntryKind::User { images } => {
                build_user(entry, images, width, &mut rows, &mut inline_images)
            }
            EntryKind::Thought {
                started,
                elapsed,
                display,
            } => build_thought(
                entry,
                transcript
                    .fold_reveal(entry.id, FoldSection::Thought)
                    .effective_limit(3),
                *started,
                *elapsed,
                *display,
                width,
                tick,
                tool_labels,
                cache,
                &mut rows,
            ),
            EntryKind::Tool { expanded, name, .. } if crate::subagent::is_subagent_family_tool(name)
                && subagents.iter().any(|agent| agent.entry_id == entry.id) => {
                subagent::append(entry.id, subagents, *expanded, width, tool_labels, &mut rows);
            }
            EntryKind::Tool {
                name,
                title,
                kind,
                status,
                raw_input,
                output,
                diffs,
                images,
                expanded,
                image_collapsed,
                ..
            } => build_tool(
                entry.id,
                transcript,
                name,
                title,
                kind,
                status,
                raw_input.as_ref(),
                output,
                diffs,
                images,
                *expanded,
                *image_collapsed,
                width,
                tick,
                tool_labels,
                cache,
                &mut rows,
                &mut inline_images,
            ),
            EntryKind::Assistant { done_line } => {
                build_assistant(
                    entry,
                    done_line.as_deref(),
                    width,
                    cache,
                    &mut rows,
                    &mut inline_images,
                )
            }
            EntryKind::Plan { items, expanded } => {
                plan::build_plan(
                    entry.id,
                    items,
                    *expanded,
                    width,
                    busy,
                    tick,
                    tool_labels,
                    &mut rows,
                )
            }
            EntryKind::Notice { is_error } => build_notice(entry, *is_error, width, &mut rows),
        }
        idx += 1;
    }

    BuiltBody {
        rows,
        entry_starts,
        inline_images,
    }
}

fn build_user(
    entry: &Entry,
    images: &[crate::transcript::ImageChip],
    width: u16,
    out: &mut Vec<RenderRow>,
    inline_images: &mut Vec<BodyImageBlock>,
) {
    let bar = Span::styled("┃ ", theme::user_bar());
    let inner_w = usize::from(width.saturating_sub(2)).max(1);
    let chip_style = theme::md_image().bg(theme::palette().surface);

    out.push(RenderRow {
        entry_id: entry.id,
        spans: vec![bar.clone()],
        links: Vec::new(),
        buttons: Vec::new(),
        action: RowAction::None,
        copy_meta: RowCopyMeta {
            content_left: 2,
            decorative: true,
            join_previous: false,
        },
    });
    let fallback_labels = (entry.text.trim().is_empty() && !images.is_empty()).then(|| {
        images
            .iter()
            .map(|c| c.label.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    });
    let display_text = fallback_labels
        .as_deref()
        .unwrap_or_else(|| entry.text.trim_matches('\n'));

    let clean_display = crate::sanitize::sanitize_multiline(display_text, 4);
    for raw_line in clean_display.split('\n') {
        let cells: Vec<&str> = raw_line.graphemes(true).collect();
        for (wrap_idx, range) in linebreak::lines(&cells, inner_w).into_iter().enumerate() {
            let text = cells[range].concat();
            let (styled_spans, line_buttons, line_links) =
                user_image::style_user_image_chips(&text, images, chip_style, 2);
            let mut spans = Vec::with_capacity(1 + styled_spans.len());
            spans.push(bar.clone());
            spans.extend(styled_spans);
            out.push(RenderRow {
                entry_id: entry.id,
                spans,
                links: line_links,
                buttons: line_buttons,
                action: RowAction::None,
                copy_meta: RowCopyMeta {
                    content_left: 2,
                    decorative: false,
                    join_previous: wrap_idx > 0,
                },
            });
        }
    }
    user_image::push_user_image_controls_and_previews(
        entry.id,
        images,
        &bar,
        width,
        out,
        inline_images,
    );
    out.push(RenderRow {
        entry_id: entry.id,
        spans: vec![bar],
        links: Vec::new(),
        buttons: Vec::new(),
        action: RowAction::None,
        copy_meta: RowCopyMeta {
            content_left: 2,
            decorative: true,
            join_previous: false,
        },
    });
}

/// 构建思考块渲染行：常态展示末尾 3 行，支持点击完全收起为单行或展开全部正文。
#[allow(clippy::too_many_arguments)]
fn build_thought(
    entry: &Entry,
    preview_limit: usize,
    started: std::time::Instant,
    elapsed: Option<std::time::Duration>,
    display: ThoughtDisplay,
    width: u16,
    tick: usize,
    tool_labels: ToolLabelStyle,
    cache: &mut MdCache,
    out: &mut Vec<RenderRow>,
) {
    let busy = elapsed.is_none();
    let dur = elapsed.unwrap_or_else(|| started.elapsed());
    let icon = if busy {
        SPINNER[tick % SPINNER.len()]
    } else {
        "◇"
    };
    let word = tool_labels.thought_label(busy);
    let trimmed = entry.text.trim();
    let has_body = !trimmed.is_empty();
    let is_collapsed = display == ThoughtDisplay::Collapsed;
    let is_expanded = display == ThoughtDisplay::Expanded;
    let est_tokens = trimmed.chars().count() as u64 / 3;
    let mut header = format!("{icon} {word} · {}", format_duration(dur));
    if est_tokens > 0 {
        header.push_str(&format!(" · {}", format_short(est_tokens)));
    }
    let hint = if !has_body {
        ""
    } else if is_collapsed {
        " ▸"
    } else {
        " ▾"
    };
    let header_style = if busy { theme::accent() } else { theme::dim() };

    // 1. 拼装单行标题；思考中且被手动完全收起时，在同行剩余列宽内保留最新一句暗色摘要
    let hint_w = hint.width();
    let max_header_w = usize::from(width).saturating_sub(hint_w).max(6);
    let header_clipped = linebreak::clip(&header, u16::try_from(max_header_w).unwrap_or(u16::MAX));
    let mut header_spans = vec![Span::styled(header_clipped.clone(), header_style)];
    if is_collapsed && busy && has_body {
        let used_w = header_clipped.width();
        let preview_room = max_header_w.saturating_sub(used_w + 3);
        if preview_room >= 8
            && let Some(tail) = trimmed
                .lines()
                .rev()
                .map(str::trim)
                .find(|line| !line.is_empty())
        {
            let clean_tail = linebreak::clip(tail, u16::try_from(preview_room).unwrap_or(u16::MAX));
            if !clean_tail.is_empty() {
                header_spans.push(Span::styled(" · ", theme::faint()));
                header_spans.push(Span::styled(clean_tail, theme::thought()));
            }
        }
    }
    if !hint.is_empty() {
        header_spans.push(Span::styled(hint, theme::faint()));
    }

    out.push(RenderRow {
        entry_id: entry.id,
        spans: header_spans,
        links: Vec::new(),
        buttons: Vec::new(),
        action: if has_body { RowAction::Toggle } else { RowAction::None },
        copy_meta: RowCopyMeta::default(),
    });

    // 2. 完全收起态或无正文时到此结束，严格只占 1 行
    if is_collapsed || !has_body {
        return;
    }

    // 3. 常态预览末尾 3 行（支持步进展开），展开态展示完整正文
    let inner_w = usize::from(width.saturating_sub(2)).max(1);
    let wrapped = cache.wrap_thought(entry.id, trimmed, inner_w);
    let shown: &[String] = if is_expanded || wrapped.len() <= preview_limit {
        wrapped
    } else {
        &wrapped[wrapped.len() - preview_limit..]
    };

    if !is_expanded && wrapped.len() > preview_limit {
        if let Some(bar) = fold::action_bar(
            entry.id,
            fold::ActionBarOptions {
                fold: Some((FoldSection::Thought, wrapped.len() - preview_limit)),
                show_full_file: false,
                show_collapse: true,
            },
        ) {
            out.push(bar);
        }
    }

    for line in shown {
        out.push(RenderRow {
            entry_id: entry.id,
            spans: vec![
                Span::styled("│ ", theme::faint()),
                Span::styled(line.clone(), theme::thought()),
            ],
            links: Vec::new(),
            buttons: Vec::new(),
            action: RowAction::Toggle,
            copy_meta: RowCopyMeta {
                content_left: 2,
                decorative: false,
                join_previous: false,
            },
        });
    }

    // 展开态或已步进展开超过默认 3 行时，在底部提供收起按钮（点击直接缩回单行）
    if is_expanded || preview_limit > 3 {
        out.push(fold::collapse_bar(entry.id));
    }
}

fn build_assistant(
    entry: &Entry,
    done_line: Option<&str>,
    width: u16,
    cache: &mut MdCache,
    out: &mut Vec<RenderRow>,
    inline_images: &mut Vec<BodyImageBlock>,
) {
    let base_row = out.len();
    let md = cache.render(entry.id, &entry.text, width);
    for line in &md.lines {
        let lead_w: u16 = line
            .lead
            .iter()
            .map(|s| u16::try_from(s.content.width()).unwrap_or(0))
            .sum();
        let links = line
            .folded
            .links
            .iter()
            .map(|(a, b, url)| (a.saturating_add(lead_w), b.saturating_add(lead_w), url.clone()))
            .collect();
        out.push(RenderRow {
            entry_id: entry.id,
            spans: line.to_spans(),
            links,
            buttons: Vec::new(),
            action: RowAction::None,
            copy_meta: RowCopyMeta {
                content_left: line.content_offset,
                decorative: line.decorative,
                join_previous: line.folded.joined,
            },
        });
    }
    for (idx, img) in md.images.iter().enumerate() {
        inline_images.push(BodyImageBlock {
            slot_key: format!("md:{}:{}:{idx}", entry.id, img.kind_label),
            row_index: base_row.saturating_add(img.row_index),
            col_offset: img.col_offset,
            cols: img.cols,
            rows: img.rows,
            content_hash: img.content_hash,
            source: img.source.clone(),
            clear_halfblocks: img.clear_halfblocks,
            placement_kind: img.placement_kind,
        });
    }

    if let Some(meta) = done_line {
        if !entry.text.trim().is_empty() {
            out.push(blank_row(entry.id));
        }
        out.push(RenderRow {
            entry_id: entry.id,
            spans: vec![Span::styled(
                linebreak::clip(meta, width),
                theme::faint(),
            )],
            links: Vec::new(),
            buttons: Vec::new(),
            action: RowAction::None,
            copy_meta: RowCopyMeta::default(),
        });
    }
}

fn build_notice(entry: &Entry, is_error: bool, width: u16, out: &mut Vec<RenderRow>) {
    let style = if is_error { theme::error() } else { theme::dim() };
    let prefix = if is_error { "✕ " } else { "• " };
    let inner_w = usize::from(width.saturating_sub(2)).max(1);
    let clean = crate::sanitize::sanitize_multiline(&entry.text, 4);
    for (i, raw) in clean.lines().enumerate() {
        let cells: Vec<&str> = raw.graphemes(true).collect();
        for (j, r) in linebreak::lines(&cells, inner_w).into_iter().enumerate() {
            let lead = if i == 0 && j == 0 { prefix } else { "  " };
            out.push(RenderRow {
                entry_id: entry.id,
                spans: vec![
                    Span::styled(lead, style),
                    Span::styled(cells[r].concat(), style),
                ],
                links: Vec::new(),
                buttons: Vec::new(),
                action: RowAction::None,
                copy_meta: RowCopyMeta::default(),
            });
        }
    }
}

fn blank_row(entry_id: u64) -> RenderRow {
    RenderRow {
        entry_id,
        spans: Vec::new(),
        links: Vec::new(),
        buttons: Vec::new(),
        action: RowAction::None,
        copy_meta: RowCopyMeta::default(),
    }
}

pub fn row_to_line(row: &RenderRow) -> Line<'static> {
    Line::from(row.spans.clone())
}

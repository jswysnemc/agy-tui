//! Markdown 渲染主入口（参考 LiteMiyu `markdown/mod.rs`）。
//! 支持标题、段落、完整框线表格（超宽自动变卡片）、多语言语法高亮代码块、列表/任务列表、引用、
//! 粗体/斜体/删除线/行内代码、数学公式、裸链接与优雅短链接展示。

pub mod code;
pub mod diff_block;
pub mod dollars;
pub mod inline;
pub mod mermaid;
pub mod path_style;
pub mod rich_block;
pub mod shell_highlight;
pub mod table;

use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use ratatui::style::Style;
use ratatui::text::Span;
use unicode_width::UnicodeWidthStr;

use crate::linebreak;
use crate::rich_media::MediaKind;
use crate::theme;
use inline::{Folded, Piece, fold};
pub use rich_block::{MdImageBlock, MdRenderResult};
use table::Cell;

#[derive(Debug, Clone)]
pub struct MdLine {
    pub lead: Vec<Span<'static>>,
    pub folded: Folded,
    /// 本行正文起始列偏移（相对渲染起点，供划词复制跳过代码块边距等装饰列）
    pub content_offset: u16,
    /// 是否为纯装饰行（如代码块语言标签），多行划词复制时自动忽略
    pub decorative: bool,
}

impl MdLine {
    fn plain(lead: Vec<Span<'static>>, folded: Folded) -> Self {
        let lead_w: usize = lead.iter().map(|s| s.content.width()).sum();
        Self {
            lead,
            folded,
            content_offset: u16::try_from(lead_w).unwrap_or(u16::MAX),
            decorative: false,
        }
    }

    pub fn is_blank(&self) -> bool {
        self.folded.spans.is_empty()
            && self
                .lead
                .iter()
                .all(|s| s.content.trim().is_empty() || s.content.as_ref() == "│ ")
    }

    pub fn to_spans(&self) -> Vec<Span<'static>> {
        let mut out = Vec::with_capacity(self.lead.len() + self.folded.spans.len());
        out.extend(self.lead.iter().cloned());
        out.extend(self.folded.spans.iter().cloned());
        out
    }
}

/// 渲染 Markdown 为文本行列表（供单元测试快捷断言文本行）。
#[cfg(test)]
pub fn render(text: &str, width: u16) -> Vec<MdLine> {
    render_rich(text, width).lines
}

/// 渲染 Markdown 为文本行与内联富媒体图像锚点（支持块级 LaTeX 公式、Mermaid 图表与 SVG 渲染）。
///
/// 参数:
/// - `text`: Markdown 原始文本
/// - `width`: 正文可用列宽
///
/// 返回:
/// - 包含所有文本行与 `MdImageBlock` 的 `MdRenderResult`
pub fn render_rich(text: &str, width: u16) -> MdRenderResult {
    let expanded = crate::sanitize::sanitize_multiline(text, 4);
    let processed = dollars::dollars(&expanded);
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
        | Options::ENABLE_FOOTNOTES;

    let mut r = Renderer {
        width: width.max(12),
        out: Vec::new(),
        images: Vec::new(),
        containers: Vec::new(),
        lists: Vec::new(),
        styles: Vec::new(),
        link_starts: Vec::new(),
        pieces: Vec::new(),
        code: None,
        html_svg_buf: rich_block::SvgHtmlBuffer::default(),
        table: None,
        fresh_item: false,
    };

    for event in Parser::new_ext(&processed, options) {
        r.event(event);
    }
    r.finish()
}

enum Container {
    Quote,
    Item { marker: String, used: bool },
}

struct TableState {
    aligns: Vec<Alignment>,
    head: Vec<Cell>,
    rows: Vec<Vec<Cell>>,
    row: Vec<Cell>,
}

const BULLETS: [&str; 3] = ["•", "◦", "▪"];

struct Renderer {
    width: u16,
    out: Vec<MdLine>,
    images: Vec<MdImageBlock>,
    containers: Vec<Container>,
    lists: Vec<Option<u64>>,
    styles: Vec<Style>,
    link_starts: Vec<(String, usize)>,
    pieces: Vec<Piece>,
    code: Option<(String, String)>,
    html_svg_buf: rich_block::SvgHtmlBuffer,
    table: Option<TableState>,
    fresh_item: bool,
}

impl Renderer {
    fn event(&mut self, event: Event) {
        // 0. 正在缓冲裸 `<svg>...</svg>` 片段时，将后续 Html / InlineHtml / Text / 换行归并至闭合标签
        if self.html_svg_buf.is_active() {
            match &event {
                Event::Html(s) | Event::InlineHtml(s) | Event::Text(s) => {
                    if let Some(raw) = self.html_svg_buf.push(s) {
                        self.flush();
                        self.gap();
                        let _ = self.emit_rich_media(MediaKind::Svg, &raw, true);
                    }
                    return;
                }
                Event::SoftBreak | Event::HardBreak => {
                    let _ = self.html_svg_buf.push("\n");
                    return;
                }
                Event::End(TagEnd::Paragraph) => return,
                _ => self.html_svg_buf.clear(),
            }
        }
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => match &mut self.code {
                Some((_, body)) => body.push_str(&text),
                None => self.text(&text),
            },
            Event::Code(text) => {
                // 若反引号内为明确的文件路径，执行分层路径着色并保留点击打开能力
                if self.link_starts.is_empty() && path_style::looks_like_file_path(&text) {
                    let (target, _) = path_style::strip_line_suffix(&text);
                    self.pieces
                        .extend(path_style::style_path_pieces(&text, Some(target)));
                } else {
                    self.push(&text, theme::md_code());
                }
            }
            Event::SoftBreak => {
                if self.table.is_some() {
                    self.push(" ", Style::new());
                } else {
                    self.push("\n", Style::new());
                }
            }
            Event::HardBreak => self.push("\n", Style::new()),
            Event::Rule => self.rule(),
            Event::TaskListMarker(done) => {
                if let Some(Container::Item {
                    marker,
                    used: false,
                }) = self.containers.last_mut()
                {
                    *marker = if done { "☑ " } else { "☐ " }.to_string();
                }
            }
            Event::InlineMath(tex) => {
                let piece = rich_block::build_inline_math_piece(&tex, self.room());
                self.pieces.push(piece);
            }
            Event::DisplayMath(tex) => {
                let tex = tex.trim_matches('\n');
                if self.table.is_some() {
                    let piece = rich_block::build_inline_math_piece(tex, self.room());
                    self.pieces.push(piece);
                    return;
                }
                self.flush();
                self.gap();
                if !self.emit_rich_media(MediaKind::Math, tex, false) {
                    let text = if tex.contains('\n') {
                        format!("$$\n{tex}\n$$")
                    } else {
                        format!("$${tex}$$")
                    };
                    self.emit(vec![Piece::new(text, theme::md_math())], true);
                }
            }
            Event::FootnoteReference(name) => self.push(&format!("[{name}]"), theme::dim()),
            Event::Html(html) | Event::InlineHtml(html) => self.handle_html_fragment(&html),
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Paragraph => {
                if !std::mem::take(&mut self.fresh_item) {
                    self.flush();
                    self.gap();
                }
            }
            Tag::Heading { level, .. } => {
                self.flush();
                self.gap();
                let style = match level {
                    HeadingLevel::H1 => theme::md_h1(),
                    HeadingLevel::H2 => theme::md_heading(),
                    _ => theme::md_title(),
                };
                self.styles.push(style);
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.gap();
                self.containers.push(Container::Quote);
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                self.gap();
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split_whitespace().next().unwrap_or("").to_string()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((lang, String::new()));
            }
            Tag::List(start) => {
                self.flush();
                if self.lists.is_empty() {
                    self.gap();
                }
                self.lists.push(start);
            }
            Tag::Item => {
                self.flush();
                let depth = self.lists.len();
                let marker = match self.lists.last_mut() {
                    Some(Some(n)) => {
                        let m = format!("{n}. ");
                        *n += 1;
                        m
                    }
                    _ => format!("{} ", BULLETS[depth.saturating_sub(1).min(2)]),
                };
                self.containers.push(Container::Item {
                    marker,
                    used: false,
                });
                self.fresh_item = true;
            }
            Tag::Emphasis => self.styles.push(theme::md_italic()),
            Tag::Strong => self.styles.push(theme::md_bold()),
            Tag::Strikethrough => self
                .styles
                .push(Style::new().add_modifier(ratatui::style::Modifier::CROSSED_OUT)),
            Tag::Link { dest_url, .. } => {
                self.styles.push(theme::md_link());
                self.link_starts
                    .push((dest_url.to_string(), self.pieces.len()));
            }
            Tag::Image { dest_url, .. } => {
                self.styles.push(theme::md_image());
                self.link_starts
                    .push((dest_url.to_string(), self.pieces.len()));
                self.push("[图片: ", Style::new());
            }
            Tag::Table(aligns) => {
                self.flush();
                self.gap();
                self.table = Some(TableState {
                    aligns,
                    head: Vec::new(),
                    rows: Vec::new(),
                    row: Vec::new(),
                });
            }
            Tag::TableCell => {
                self.pieces.clear();
            }
            Tag::FootnoteDefinition(name) => {
                self.flush();
                self.gap();
                self.containers.push(Container::Item {
                    marker: format!("[{name}] "),
                    used: false,
                });
                self.fresh_item = true;
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.flush(),
            TagEnd::Heading(_) => {
                self.styles.pop();
                self.flush();
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.containers.pop();
            }
            TagEnd::CodeBlock => self.code_block(),
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
            }
            TagEnd::Item | TagEnd::FootnoteDefinition => {
                self.flush();
                self.containers.pop();
                self.fresh_item = false;
            }
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {
                self.styles.pop();
            }
            TagEnd::Link => {
                self.styles.pop();
                if let Some((url, start)) = self.link_starts.pop() {
                    // 如果链接没有可见文本，显示 URL 本身
                    if self.pieces.len() == start {
                        self.pieces
                            .push(Piece::linked(url.clone(), theme::md_url(), &url));
                    }
                }
            }
            TagEnd::Image => {
                self.styles.pop();
                if let Some((url, _)) = self.link_starts.pop() {
                    self.pieces.push(Piece::linked("]", theme::md_image(), &url));
                }
            }
            TagEnd::TableCell => {
                let cell = std::mem::take(&mut self.pieces);
                if let Some(t) = &mut self.table {
                    t.row.push(cell);
                }
            }
            TagEnd::TableHead => {
                if let Some(t) = &mut self.table {
                    t.head = std::mem::take(&mut t.row);
                }
            }
            TagEnd::TableRow => {
                if let Some(t) = &mut self.table {
                    let row = std::mem::take(&mut t.row);
                    t.rows.push(row);
                }
            }
            TagEnd::Table => {
                if let Some(t) = self.table.take() {
                    for folded in table::render(&t.head, &t.rows, &t.aligns, self.room()) {
                        self.push_plain_line(folded, true);
                    }
                }
            }
            _ => {}
        }
    }

    fn text(&mut self, text: &str) {
        if !self.link_starts.is_empty() {
            self.push(text, Style::new());
            return;
        }
        let style = self.current_style();
        let mut at = 0;
        for (start, end, kind) in path_style::find_urls_and_paths(text) {
            self.push(&text[at..start], Style::new());
            let seg = &text[start..end];
            match kind {
                path_style::SpanKind::Url => {
                    self.pieces
                        .push(Piece::linked(seg, style.patch(theme::md_url()), seg));
                }
                path_style::SpanKind::Path => {
                    let (target, _) = path_style::strip_line_suffix(seg);
                    self.pieces
                        .extend(path_style::style_path_pieces(seg, Some(target)));
                }
            }
            at = end;
        }
        self.push(&text[at..], Style::new());
    }

    fn push(&mut self, text: &str, extra: Style) {
        if text.is_empty() {
            return;
        }
        let style = self.current_style().patch(extra);
        let link = self.link_starts.last().map(|(url, _)| url.clone());
        self.pieces.push(Piece {
            text: text.to_string(),
            style,
            link,
            graphic: None,
            math_tex: None,
        });
    }

    fn current_style(&self) -> Style {
        let quoted = self
            .containers
            .iter()
            .any(|c| matches!(c, Container::Quote));
        let base = if quoted {
            theme::md_quote()
        } else {
            theme::text()
        };
        self.styles.iter().fold(base, |s, next| s.patch(*next))
    }

    fn code_block(&mut self) {
        let Some((lang, body)) = self.code.take() else {
            return;
        };
        let p = theme::palette();
        let code_bg = p.md_code_bg;
        let room = usize::from(self.room());
        // 参考 `sai`：无边框、无竖线装饰符，仅以柔和底色卡片与静谧语言标签区分代码块，
        // 避免划词或终端原生拖选时混入任何装饰字符。
        let left_inset = usize::from(room >= 20);
        let right_inset = usize::from(room >= 20);
        let inner_pad_left = 1usize;
        let inner_pad_right = 1usize;
        let card_w = room.saturating_sub(left_inset + right_inset).max(4);
        let code_w = card_w
            .saturating_sub(inner_pad_left + inner_pad_right)
            .max(2);
        let bg_style = Style::new().bg(code_bg);

        let lang_trimmed = lang.trim();

        // 0. 公式与 SVG 代码块优先光栅化为透明底高清图形；解析失败则平滑回退源码
        if rich_block::is_math_lang(lang_trimmed)
            && self.emit_rich_media(MediaKind::Math, &body, true)
        {
            return;
        }
        if rich_block::is_svg_lang(lang_trimmed)
            && self.emit_rich_media(MediaKind::Svg, &body, true)
        {
            return;
        }

        let mut is_first_row = true;
        if !lang_trimmed.is_empty() {
            let tag = linebreak::clip(lang_trimmed, code_w as u16);
            let pad = card_w.saturating_sub(inner_pad_left + tag.width());
            let mut spans = Vec::with_capacity(4);
            if left_inset > 0 {
                spans.push(Span::raw(" ".repeat(left_inset)));
            }
            spans.push(Span::styled(" ".repeat(inner_pad_left), bg_style));
            spans.push(Span::styled(tag, theme::dim().bg(code_bg)));
            if pad > 0 {
                spans.push(Span::styled(" ".repeat(pad), bg_style));
            }
            let lead = self.lead(is_first_row);
            let lead_w: usize = lead.iter().map(|s| s.content.width()).sum();
            is_first_row = false;
            self.out.push(MdLine {
                lead,
                folded: Folded {
                    spans,
                    links: Vec::new(),
                    graphics: Vec::new(),
                    joined: false,
                },
                content_offset: u16::try_from(lead_w + left_inset + inner_pad_left)
                    .unwrap_or(u16::MAX),
                decorative: true,
            });
        }

        // 1. Mermaid 代码块优先走纯 Rust Unicode 框线渲染；暂不支持的类型回退到高亮源码
        if mermaid::is_mermaid_lang(lang_trimmed)
            && let Some(diagram_lines) = mermaid::render(&body, code_w)
        {
            for diagram_line in diagram_lines {
                let mut used_w = 0usize;
                let mut spans = Vec::with_capacity(diagram_line.spans.len() + 3);
                if left_inset > 0 {
                    spans.push(Span::raw(" ".repeat(left_inset)));
                }
                spans.push(Span::styled(" ".repeat(inner_pad_left), bg_style));
                for span in diagram_line.spans {
                    used_w += span.content.width();
                    spans.push(Span::styled(span.content, span.style.bg(code_bg)));
                }
                let pad = card_w.saturating_sub(inner_pad_left + used_w);
                if pad > 0 {
                    spans.push(Span::styled(" ".repeat(pad), bg_style));
                }
                let lead = self.lead(is_first_row);
                let lead_w: usize = lead.iter().map(|s| s.content.width()).sum();
                is_first_row = false;
                self.out.push(MdLine {
                    lead,
                    folded: Folded {
                        spans,
                        links: Vec::new(),
                        graphics: Vec::new(),
                        joined: false,
                    },
                    content_offset: u16::try_from(lead_w + left_inset + inner_pad_left)
                        .unwrap_or(u16::MAX),
                    decorative: false,
                });
            }
            return;
        }
        // 1.5 原有 Unicode 框线暂不支持的 Mermaid 图表类型（如 pie / gantt / erDiagram / mindmap）
        //     统一转为透明底高清图片渲染；仅解析失败时回退高亮源码
        if mermaid::is_mermaid_lang(lang_trimmed) {
            let saved_header = self
                .out
                .last()
                .is_some_and(|l| l.decorative)
                .then(|| self.out.pop())
                .flatten();
            if self.emit_rich_media(MediaKind::Mermaid, &body, true) {
                return;
            }
            if let Some(hdr) = saved_header {
                self.out.push(hdr);
            }
        }

        let is_shell_block = matches!(
            lang_trimmed.to_ascii_lowercase().as_str(),
            "sh" | "bash" | "zsh" | "shell" | "powershell" | "pwsh" | "ps1" | "cmd" | "bat"
        );
        let is_diff_block = diff_block::is_diff_lang(lang_trimmed);
        let mut diff_hl = is_diff_block.then(diff_block::DiffBlockHighlighter::new);
        let mut hl = code::Highlighter::new(code::find_language(lang_trimmed));
        for raw_line in body.trim_end_matches('\n').split('\n') {
            let (pieces, row_bg_override) = if let Some(dhl) = &mut diff_hl {
                dhl.line(raw_line)
            } else if is_shell_block {
                (shell_highlight::highlight_shell_line(raw_line, Some(lang_trimmed)), None)
            } else {
                (hl.line(raw_line), None)
            };
            let pieces = if pieces.is_empty() {
                vec![Piece::new("", theme::text())]
            } else {
                pieces
            };
            let line_bg = row_bg_override.unwrap_or(code_bg);
            let line_bg_style = Style::new().bg(line_bg);
            for folded_line in fold(&pieces, code_w as u16) {
                let mut used_w = 0usize;
                let mut spans = Vec::with_capacity(folded_line.spans.len() + 3);
                if left_inset > 0 {
                    spans.push(Span::raw(" ".repeat(left_inset)));
                }
                spans.push(Span::styled(" ".repeat(inner_pad_left), line_bg_style));
                for span in folded_line.spans {
                    used_w += span.content.width();
                    spans.push(Span::styled(span.content, span.style.bg(line_bg)));
                }
                let pad = card_w.saturating_sub(inner_pad_left + used_w);
                if pad > 0 {
                    spans.push(Span::styled(" ".repeat(pad), line_bg_style));
                }
                let lead = self.lead(is_first_row);
                let lead_w: usize = lead.iter().map(|s| s.content.width()).sum();
                is_first_row = false;
                self.out.push(MdLine {
                    lead,
                    folded: Folded {
                        spans,
                        links: Vec::new(),
                        graphics: Vec::new(),
                        joined: folded_line.joined,
                    },
                    content_offset: u16::try_from(lead_w + left_inset + inner_pad_left)
                        .unwrap_or(u16::MAX),
                    decorative: false,
                });
            }
        }
    }

    fn rule(&mut self) {
        self.flush();
        self.gap();
        let w = usize::from(self.room() / 3).clamp(16, 40);
        self.emit(vec![Piece::new("─".repeat(w), theme::faint())], true);
    }

    fn flush(&mut self) {
        let pieces = std::mem::take(&mut self.pieces);
        if !pieces.is_empty() {
            self.emit(pieces, true);
        }
    }

    fn emit(&mut self, pieces: Vec<Piece>, first: bool) {
        let room = self.room();
        for (i, folded) in fold(&pieces, room).into_iter().enumerate() {
            self.push_plain_line(folded, first && i == 0);
        }
    }

    fn push_plain_line(&mut self, folded: Folded, first: bool) {
        let lead = self.lead(first);
        let lead_w: u16 = lead
            .iter()
            .map(|s| u16::try_from(s.content.width()).unwrap_or(0))
            .sum();
        let row_idx = self.out.len();
        rich_block::collect_inline_graphics(&folded, row_idx, lead_w, &mut self.images);
        self.out.push(MdLine::plain(lead, folded));
    }

    fn emit_rich_media(&mut self, kind: MediaKind, source: &str, show_header: bool) -> bool {
        let room = self.room();
        let containers = &mut self.containers;
        let out = &mut self.out;
        let images = &mut self.images;
        rich_block::try_push_rich_media(
            kind,
            source,
            room,
            show_header,
            |first| build_lead(containers, first),
            out,
            images,
        )
    }

    /// 捕获裸 `<svg>...</svg>` HTML 片段与 `<br>` 换行标签。
    fn handle_html_fragment(&mut self, html: &str) {
        let trimmed = html.trim();
        if trimmed.eq_ignore_ascii_case("<br>")
            || trimmed.eq_ignore_ascii_case("<br/>")
            || trimmed.eq_ignore_ascii_case("<br />")
        {
            self.push("\n", Style::new());
            return;
        }
        if let Some(raw) = self.html_svg_buf.start_or_complete(html) {
            self.flush();
            self.gap();
            let _ = self.emit_rich_media(MediaKind::Svg, &raw, true);
        }
    }

    fn lead(&mut self, first: bool) -> Vec<Span<'static>> {
        build_lead(&mut self.containers, first)
    }

    fn room(&self) -> u16 {
        let lead: usize = self
            .containers
            .iter()
            .map(|c| match c {
                Container::Quote => 2,
                Container::Item { marker, .. } => marker.width(),
            })
            .sum();
        self.width
            .saturating_sub(u16::try_from(lead).unwrap_or(0))
            .max(1)
    }

    fn gap(&mut self) {
        if self.out.last().is_none_or(MdLine::is_blank) {
            return;
        }
        self.out.push(MdLine::plain(Vec::new(), Folded::default()));
    }

    fn finish(mut self) -> MdRenderResult {
        if let Some(raw) = self.html_svg_buf.take_if_valid() {
            self.flush();
            self.gap();
            let _ = self.emit_rich_media(MediaKind::Svg, &raw, true);
        }
        self.flush();
        while self.out.last().is_some_and(MdLine::is_blank) {
            self.out.pop();
        }
        MdRenderResult {
            lines: self.out,
            images: self.images,
        }
    }
}

fn build_lead(containers: &mut [Container], first: bool) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    for container in containers {
        match container {
            Container::Quote => {
                spans.push(Span::styled("│ ", theme::faint()));
            }
            Container::Item { marker, used } => {
                let text = if first && !*used {
                    marker.clone()
                } else {
                    " ".repeat(marker.width())
                };
                spans.push(Span::styled(text, theme::md_list()));
                if first {
                    *used = true;
                }
            }
        }
    }
    spans
}

#[cfg(test)]
mod tests;


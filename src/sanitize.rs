//! 终端控制序列与不可打印控制字符清洗模块。
//!
//! 防止工具输出或外部文本中的 `\r\r\n`、孤立 `\r`、ANSI/VT 转义序列以及 C0/DEL/C1 控制字符
//! 写入 `ratatui` 单元格后触发终端硬件光标回退或跳行，导致 TUI 画面错位与右侧文字残影悬浮。

use std::borrow::Cow;

use ratatui::buffer::Buffer;
use unicode_width::UnicodeWidthChar;

/// 判断字符是否属于会破坏终端单元格排版或移动硬件光标的危险控制字符（不含 `\n`）。
#[inline]
fn is_unsafe_cell_char(ch: char) -> bool {
    let cp = ch as u32;
    cp < 0x20 || cp == 0x7f || (0x80..=0x9f).contains(&cp)
}

/// 快速检测字符串是否包含需要清洗的回车、制表、ESC 或 C0/DEL/C1 控制字符。
#[inline]
fn needs_multiline_sanitize(text: &str) -> bool {
    for &b in text.as_bytes() {
        if (b < 0x20 && b != b'\n') || b == 0x7f {
            return true;
        }
        // UTF-8 中 U+0080..=U+009F 均以首字节 0xC2 编码
        if b == 0xc2 {
            return text.chars().any(is_unsafe_cell_char);
        }
    }
    false
}

/// 剥离常见 ANSI/VT 终端转义序列（CSI / OSC / DCS / SOS / PM / APC / 双字节 ESC）。
///
/// 参数:
/// - `text`: 可能包含终端着色或光标控制转义码的原始文本
///
/// 返回:
/// - 不含转义码的借用或新分配文本
pub fn strip_ansi(text: &str) -> Cow<'_, str> {
    let bytes = text.as_bytes();
    if !bytes.contains(&0x1b) {
        return Cow::Borrowed(text);
    }

    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    let mut seg_start = 0usize;

    while i < bytes.len() {
        if bytes[i] != 0x1b {
            i += 1;
            continue;
        }
        out.push_str(&text[seg_start..i]);
        i += 1;
        if i >= bytes.len() {
            seg_start = i;
            break;
        }
        match bytes[i] {
            // 1. CSI 序列：ESC [ <参数字节 0x30..=0x3F>* <中间字节 0x20..=0x2F>* <终结字节 0x40..=0x7E>
            b'[' => {
                i += 1;
                while i < bytes.len() && (0x20..=0x3f).contains(&bytes[i]) {
                    i += 1;
                }
                if i < bytes.len() && (0x40..=0x7e).contains(&bytes[i]) {
                    i += 1;
                }
            }
            // 2. OSC 序列：ESC ] ... (BEL | ST)，遇未闭合换行停止以避免吞噬后续正文
            b']' => {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == 0x07 {
                        i += 1;
                        break;
                    }
                    if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                        i += 2;
                        break;
                    }
                    if bytes[i] == b'\n' {
                        break;
                    }
                    i += 1;
                }
            }
            // 3. DCS / SOS / PM / APC 字符串序列：ESC P/X/^/_ ... ST
            b'P' | b'X' | b'^' | b'_' => {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                        i += 2;
                        break;
                    }
                    if bytes[i] == b'\n' {
                        break;
                    }
                    i += 1;
                }
            }
            // 4. nF 多字节转义序列（如字符集切换 ESC ( B）
            0x20..=0x2f => {
                while i < bytes.len() && (0x20..=0x2f).contains(&bytes[i]) {
                    i += 1;
                }
                if i < bytes.len() && (0x30..=0x7e).contains(&bytes[i]) {
                    i += 1;
                }
            }
            // 5. 双字节 Fe/Fp/Fs 转义序列（如 ESC M / ESC 7）
            0x30..=0x7e => {
                i += 1;
            }
            // 6. 孤立 ESC 后紧跟控制符或非 ASCII 字节，仅丢弃 ESC 本身
            _ => {}
        }
        seg_start = i;
    }

    if seg_start < text.len() {
        out.push_str(&text[seg_start..]);
    }
    Cow::Owned(out)
}

/// 规范化文本换行符：将任意 `\r+\n`（含 PTY 二次转义产生的 `\r\r\n`）折叠为 `\n`，
/// 丢弃末尾孤立 `\r+`，并将行中孤立 `\r+` 转为 `\n`，保留原始制表符不变。
///
/// 参数:
/// - `text`: 原始文本
///
/// 返回:
/// - 不含 `\r` 的规范化文本
pub fn normalize_line_endings(text: &str) -> Cow<'_, str> {
    if !text.contains('\r') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            // 1. 吞掉连续的 \r（例如 GitHub CRLF 经过 PTY ONLCR 后变成 \r\r\n）
            while chars.peek() == Some(&'\r') {
                chars.next();
            }
            // 2. 若后接 \n 则整体折叠为单个 \n；若在文本末尾则直接忽略；否则转为换行防回写错位
            match chars.peek() {
                Some(&'\n') => {
                    chars.next();
                    out.push('\n');
                }
                None => {}
                Some(_) => out.push('\n'),
            }
        } else {
            out.push(ch);
        }
    }
    Cow::Owned(out)
}

/// 清洗多行终端展示文本：剥离 ANSI 转义码、规范化 `\r\r\n`/`\r`、按列展开 Tab 并剔除 C0/DEL/C1 控制符。
///
/// 参数:
/// - `text`: 待渲染的多行文本（工具输出、命令正文、Markdown、思考块等）
/// - `tab_width`: 制表符对齐列宽
///
/// 返回:
/// - 可安全送入折行与 `ratatui` 渲染的纯多行文本
pub fn sanitize_multiline(text: &str, tab_width: usize) -> String {
    if !needs_multiline_sanitize(text) {
        return text.to_string();
    }
    let stripped = strip_ansi(text);
    let normalized = normalize_line_endings(&stripped);
    let tab = tab_width.max(1);

    let mut out = String::with_capacity(normalized.len());
    let mut col = 0usize;
    for ch in normalized.chars() {
        match ch {
            '\n' | '\u{0085}' => {
                out.push('\n');
                col = 0;
            }
            '\t' => {
                let spaces = tab - (col % tab);
                for _ in 0..spaces {
                    out.push(' ');
                }
                col += spaces;
            }
            c if is_unsafe_cell_char(c) => {}
            c => {
                out.push(c);
                col += c.width().unwrap_or(0);
            }
        }
    }
    out
}

/// 清洗单行代码或明细行文本：剥离 ANSI 转义码、按列展开 Tab 并剔除换行与一切 C0/DEL/C1 控制符。
///
/// 参数:
/// - `line`: 已按行切分出的单行源码或 Diff 文本
/// - `tab_width`: 制表符对齐列宽
///
/// 返回:
/// - 不含换行与控制字符的安全单行文本
pub fn sanitize_code_line(line: &str, tab_width: usize) -> String {
    if !needs_multiline_sanitize(line) && !line.contains('\n') {
        return line.to_string();
    }
    let stripped = strip_ansi(line);
    let tab = tab_width.max(1);
    let mut out = String::with_capacity(stripped.len());
    let mut col = 0usize;
    for ch in stripped.chars() {
        if ch == '\t' {
            let spaces = tab - (col % tab);
            for _ in 0..spaces {
                out.push(' ');
            }
            col += spaces;
        } else if !is_unsafe_cell_char(ch) {
            out.push(ch);
            col += ch.width().unwrap_or(0);
        }
    }
    out
}

/// 清洗单行标题/标签文本：剥离 ANSI 转义码，将换行/回车/制表折叠为空格，并剔除其余控制符。
///
/// 参数:
/// - `text`: 单行展示的标题、摘要或标签文本
///
/// 返回:
/// - 可安全单行截断与渲染的纯文本
pub fn sanitize_inline(text: &str) -> String {
    if !needs_multiline_sanitize(text) && !text.contains('\n') {
        return text.to_string();
    }
    let stripped = strip_ansi(text);
    let mut out = String::with_capacity(stripped.len());
    let mut prev_space = false;
    for ch in stripped.chars() {
        match ch {
            '\r' | '\n' | '\t' | '\u{0085}' => {
                if !prev_space {
                    out.push(' ');
                    prev_space = true;
                }
            }
            c if is_unsafe_cell_char(c) => {}
            c => {
                out.push(c);
                prev_space = false;
            }
        }
    }
    out
}

/// 帧缓冲兜底清洗：在 `ratatui` 冲刷到终端前扫描整帧单元格，确保绝无 C0/DEL/C1 控制符漏出。
///
/// 参数:
/// - `buf`: 本帧待提交的 `ratatui` 屏幕缓冲区
pub fn sanitize_buffer(buf: &mut Buffer) {
    for cell in &mut buf.content {
        if cell.skip {
            continue;
        }
        let sym = cell.symbol();
        let has_unsafe = sym
            .as_bytes()
            .iter()
            .any(|&b| b < 0x20 || b == 0x7f || b == 0xc2)
            && sym.chars().any(is_unsafe_cell_char);
        if has_unsafe {
            let cleaned: String = sym
                .chars()
                .filter(|&c| !is_unsafe_cell_char(c))
                .collect();
            if cleaned.is_empty() {
                cell.set_symbol(" ");
            } else {
                cell.set_symbol(&cleaned);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    use super::{
        normalize_line_endings, sanitize_buffer, sanitize_code_line, sanitize_inline,
        sanitize_multiline, strip_ansi,
    };

    #[test]
    fn collapses_double_cr_lf_from_pty_github_release() {
        let raw = "=== WINC v0.2.0 RELEASE ===\r\nWinc Apache-2.0\r\r\n\r\r\n### ✨ Feature\r\r\n- Shape complex scripts\r\r\n";
        let clean = sanitize_multiline(raw, 4);
        assert!(!clean.contains('\r'), "must not retain CR: {clean:?}");
        assert_eq!(
            clean.lines().collect::<Vec<_>>(),
            vec![
                "=== WINC v0.2.0 RELEASE ===",
                "Winc Apache-2.0",
                "",
                "### ✨ Feature",
                "- Shape complex scripts",
            ]
        );
    }

    #[test]
    fn strips_ansi_csi_osc_and_control_chars_preserving_unicode() {
        let raw = "\x1b[1;32mOK\x1b[0m \x1b]8;;https://example.com\x07link\x1b]8;;\x1b\\ \x07\x08\x7f\u{009b}中文✨\tX";
        assert_eq!(strip_ansi(raw), "OK link \x07\x08\x7f\u{009b}中文✨\tX");
        // "OK link 中文✨" 宽度 8 + 2 + 2 + 2 = 14，对齐到 4 列制表位 16 需补 2 个空格
        assert_eq!(sanitize_multiline(raw, 4), "OK link 中文✨  X");
        assert_eq!(sanitize_code_line("a\tb\r\x1b[31m!\x1b[0m", 4), "a   b!");
        assert_eq!(sanitize_inline("hello\r\r\n\tworld\x1b[31m!\x1b[0m"), "hello world!");
    }

    #[test]
    fn normalize_line_endings_handles_bare_cr_and_trailing_cr() {
        assert_eq!(normalize_line_endings("10%\r100%\r"), "10%\n100%");
        assert_eq!(normalize_line_endings("a\r\r\nb\r\nc"), "a\nb\nc");
    }

    #[test]
    fn sanitize_buffer_strips_injected_cr_from_cells() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 4, 1));
        buf[(0, 0)].set_symbol("s\r");
        buf[(1, 0)].set_symbol("\r");
        buf[(2, 0)].set_symbol("\u{009b}");
        buf[(3, 0)].set_symbol("✨");
        sanitize_buffer(&mut buf);
        assert_eq!(buf[(0, 0)].symbol(), "s");
        assert_eq!(buf[(1, 0)].symbol(), " ");
        assert_eq!(buf[(2, 0)].symbol(), " ");
        assert_eq!(buf[(3, 0)].symbol(), "✨");
    }

    #[test]
    fn expanded_tool_output_with_double_cr_lf_and_ansi_never_leaks_control_chars_to_buffer() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        use crate::app::App;
        use crate::theme::{self, ThemePreset};

        theme::init(ThemePreset::CatppuccinMocha, true);
        let mut app = App::new(None, "/tmp/agy-tui".into(), None, false, false);
        app.connecting = false;
        app.transcript.push_user("看看 release".into(), Vec::new());

        let raw_output = concat!(
            "Created At: 2026-11-30T04:24:06+09:00\n",
            "Command output:\n",
            "=== WINC v0.2.0 RELEASE ===\r\n",
            "https://github.com/DEEIX-AI/Winc/releases/tag/v0.2.0\r\n",
            "Winc is licensed under GPL-3.0-or-later from this version; earlier versions remain under Apache-2.0\r\r\n",
            "\r\r\n",
            "### ✨ Feature\r\r\n",
            "\r\r\n",
            "- Shape complex scripts in the editor and terminal, each cluster drawn in the cells of its own characters\r\r\n",
            "- Set the editor font weight apart from the interface (`editor.fontWeight`) (#539)\r\r\n",
            "\x1b[32m- ANSI colored line\x1b[0m\rprogress\x07\r\r\n",
        );
        let tid = app.transcript.upsert_tool(
            "cmd-1".into(),
            Some("run_command".into()),
            Some("python3 fetch_release.py".into()),
            Some("execute".into()),
            Some("completed".into()),
            Some(serde_json::json!({ "CommandLine": "python3 fetch_release.py" })),
            Some(raw_output.into()),
            Vec::new(),
        );
        app.transcript.toggle_entry(tid);

        let mut term = Terminal::new(TestBackend::new(100, 32)).unwrap();
        term.draw(|f| app.render(f)).unwrap();
        let buf = term.backend().buffer();
        use unicode_width::UnicodeWidthStr;

        let mut rendered = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                let sym = buf[(x, y)].symbol();
                assert!(
                    !sym.chars().any(super::is_unsafe_cell_char),
                    "unsafe control char leaked into buffer cell ({x},{y}): {sym:?}"
                );
            }
            let mut x = 0u16;
            while x < buf.area.width {
                let sym = buf[(x, y)].symbol();
                rendered.push_str(sym);
                x += u16::try_from(sym.width()).unwrap_or(1).max(1);
            }
            rendered.push('\n');
        }
        assert!(rendered.contains("WINC v0.2.0 RELEASE"), "missing header:\n{rendered}");
        assert!(rendered.contains("### ✨ Feature"), "missing feature heading:\n{rendered}");
        assert!(rendered.contains("ANSI colored line"), "missing ANSI-stripped line:\n{rendered}");
        assert!(rendered.contains("progress"), "missing bare-CR split line:\n{rendered}");
    }
}

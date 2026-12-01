//! 连续读取工具归并模块：将连续多条纯文本文件读取折叠为紧凑单行「探索 aa bb cc」，
//! 点击后原地展开为逐条「读取 aa」「读取 bb」并支持再次点击收起。

use ratatui::text::Span;
use unicode_width::UnicodeWidthStr;

use crate::linebreak;
use crate::theme;
use crate::transcript::{Entry, EntryKind};

use super::read_preview::{extract_read_path, file_basename, is_read_tool_call};
use super::tool_image::resolve_tool_images;
use super::{RenderRow, RowAction, RowCopyMeta, SPINNER, ToolLabelStyle};

/// 判断单条时间线记录是否可并入连续读取「探索」分组。
///
/// 规则：仅归并无 Diff、无图片预览且非子代理的普通读取工具，确保读图工具仍直接展示小图。
///
/// 参数:
/// - `entry`: 待判断的时间线条目
/// - `subagents`: 当前活跃子代理列表
///
/// 返回:
/// - 可并入连续读取分组时返回 `true`
pub(super) fn is_groupable_read_entry(
    entry: &Entry,
    subagents: &[crate::subagent::Agent],
) -> bool {
    let EntryKind::Tool {
        name,
        title,
        kind,
        raw_input,
        output,
        diffs,
        images,
        ..
    } = &entry.kind
    else {
        return false;
    };
    if !is_read_tool_call(name, kind) || !diffs.is_empty() {
        return false;
    }
    if crate::subagent::is_subagent_family_tool(name)
        && subagents.iter().any(|agent| agent.entry_id == entry.id)
    {
        return false;
    }
    let clean_title = crate::sanitize::sanitize_inline(title);
    let read_path = extract_read_path(&clean_title, raw_input.as_ref());
    // 读图工具需保留小图直出体验，不收进纯文本探索条
    resolve_tool_images(images, read_path.as_deref(), output, raw_input.as_ref()).is_empty()
}

/// 聚合连续读取组的状态图标、样式与运行态标志（任意执行中展示转圈，任意失败标红，其余已完成打勾）。
fn aggregate_status(
    entries: &[Entry],
    tick: usize,
) -> (&'static str, ratatui::style::Style, bool, bool) {
    let mut any_running = false;
    let mut any_failed = false;
    let mut any_pending = false;
    for entry in entries {
        if let EntryKind::Tool { status, .. } = &entry.kind {
            match status.as_str() {
                "completed" => {}
                "failed" | "error" | "cancelled" => any_failed = true,
                "pending" => any_pending = true,
                _ => any_running = true,
            }
        }
    }
    if any_running {
        (SPINNER[tick % SPINNER.len()], theme::accent(), false, true)
    } else if any_failed {
        ("✕", theme::error(), true, false)
    } else if any_pending {
        ("◈", theme::warn(), false, true)
    } else {
        ("✓", theme::good(), false, false)
    }
}

/// 提取单条读取工具的简短文件名标签（如 `mod.rs`、`tool.rs`）。
fn read_entry_label(entry: &Entry) -> String {
    let EntryKind::Tool {
        name,
        title,
        raw_input,
        ..
    } = &entry.kind
    else {
        return String::new();
    };
    let clean_title = crate::sanitize::sanitize_inline(title);
    let read_path = extract_read_path(&clean_title, raw_input.as_ref());
    read_path
        .as_deref()
        .map(file_basename)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if clean_title.eq_ignore_ascii_case(name) || clean_title.is_empty() {
                name.clone()
            } else {
                clean_title
            }
        })
}

/// 将连续读取组渲染为收起态单行摘要：`✓ 探索 aa bb cc ▸` 或 `✓ Explored aa bb cc ▸`。
///
/// 参数:
/// - `entries`: 连续可归并的读取条目切片（长度 >= 2）
/// - `width`: 正文可用列宽
/// - `tick`: 动效帧计数
/// - `tool_labels`: 当前工具标签语言风格
/// - `out`: 正文渲染行向量
pub(super) fn build_collapsed_read_group(
    entries: &[Entry],
    width: u16,
    tick: usize,
    tool_labels: ToolLabelStyle,
    out: &mut Vec<RenderRow>,
) {
    let Some(first) = entries.first() else {
        return;
    };
    let (icon, icon_style, has_err, any_running) = aggregate_status(entries, tick);
    let text_style = if has_err { theme::error() } else { theme::dim() };

    // 1. 收集展示文件名（保持首次出现顺序去重，避免分段读同一文件时刷屏重复文件名）
    let mut names: Vec<String> = Vec::with_capacity(entries.len());
    for entry in entries {
        let lbl = read_entry_label(entry);
        if !lbl.is_empty() && !names.iter().any(|n| n == &lbl) {
            names.push(lbl);
        }
    }
    let total_reads = entries.len();
    let count_suffix = if names.len() < total_reads {
        tool_labels.read_group_count_suffix(total_reads)
    } else {
        String::new()
    };

    // 2. 在可用宽度内尽量按完整文件名拼装分组摘要，超出时优雅截断为 `… (+N)`
    let prefix = tool_labels.read_group_prefix(any_running);
    let fold_mark = " ▸";
    let fixed_w = 2 + prefix.width() + count_suffix.width() + fold_mark.width();
    let names_budget = usize::from(width).saturating_sub(fixed_w).max(6);

    let mut joined = String::new();
    let mut used = 0usize;
    let mut shown = 0usize;
    for (idx, name) in names.iter().enumerate() {
        let sep_w = usize::from(idx > 0);
        let name_w = name.width();
        let remaining_after = names.len().saturating_sub(idx + 1);
        let tail_reserve = if remaining_after > 0 {
            format!(" … (+{remaining_after})").width()
        } else {
            0
        };
        if idx == 0 {
            if name_w + tail_reserve <= names_budget {
                joined.push_str(name);
                used = name_w;
                shown = 1;
            } else {
                let clipped = linebreak::clip(name, names_budget.saturating_sub(tail_reserve).max(4) as u16);
                joined.push_str(&clipped);
                shown = 1;
                break;
            }
        } else if used + sep_w + name_w + tail_reserve <= names_budget {
            joined.push(' ');
            joined.push_str(name);
            used += sep_w + name_w;
            shown += 1;
        } else {
            break;
        }
    }
    let hidden = names.len().saturating_sub(shown);
    if hidden > 0 {
        joined.push_str(&format!(" … (+{hidden})"));
    }

    let mut spans = vec![
        Span::styled(format!("{icon} "), icon_style),
        Span::styled(prefix, text_style),
        Span::styled(joined, text_style),
    ];
    if !count_suffix.is_empty() {
        spans.push(Span::styled(count_suffix, theme::faint()));
    }
    spans.push(Span::styled(fold_mark, theme::faint()));

    out.push(RenderRow {
        entry_id: first.id,
        spans,
        links: Vec::new(),
        buttons: Vec::new(),
        action: RowAction::ToggleReadGroup,
        copy_meta: RowCopyMeta::default(),
    });
}

/// 为已展开的连续读取组输出顶部折叠控制行：`✓ 探索 · N 次读取 ▾` 或 `✓ Explored · N reads ▾`（再次点击整组收起）。
///
/// 参数:
/// - `entries`: 连续读取条目切片
/// - `width`: 正文可用列宽
/// - `tick`: 动效帧计数
/// - `tool_labels`: 当前工具标签语言风格
/// - `out`: 正文渲染行向量
pub(super) fn build_expanded_read_group_header(
    entries: &[Entry],
    width: u16,
    tick: usize,
    tool_labels: ToolLabelStyle,
    out: &mut Vec<RenderRow>,
) {
    let Some(first) = entries.first() else {
        return;
    };
    let (icon, icon_style, has_err, any_running) = aggregate_status(entries, tick);
    let text_style = if has_err { theme::error() } else { theme::dim() };
    let label = tool_labels.read_group_expanded_header(entries.len(), any_running);
    let clipped = linebreak::clip(&label, width.saturating_sub(4).max(6));
    out.push(RenderRow {
        entry_id: first.id,
        spans: vec![
            Span::styled(format!("{icon} "), icon_style),
            Span::styled(clipped, text_style),
            Span::styled(" ▾", theme::faint()),
        ],
        links: Vec::new(),
        buttons: Vec::new(),
        action: RowAction::ToggleReadGroup,
        copy_meta: RowCopyMeta {
            content_left: 0,
            decorative: true,
            join_previous: false,
        },
    });
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use unicode_width::UnicodeWidthStr;

    use crate::acp::ToolImage;
    use crate::app::App;
    use crate::term_image::{self, ImageProtocol};
    use crate::theme::{self, ThemePreset};

    fn read_screen(term: &Terminal<TestBackend>) -> String {
        let buf = term.backend().buffer();
        let mut s = String::new();
        for y in 0..buf.area.height {
            let mut x = 0u16;
            while x < buf.area.width {
                let sym = buf[(x, y)].symbol();
                s.push_str(sym);
                x += u16::try_from(sym.width()).unwrap_or(1).max(1);
            }
            s.push('\n');
        }
        s
    }

    #[test]
    fn consecutive_reads_collapse_into_explore_row_and_expand_on_click() {
        theme::init(ThemePreset::CatppuccinMocha, true);
        let mut app = App::new(None, "/tmp/agy-tui".into(), None, false, false);
        app.connecting = false;
        app.transcript.push_user("看看几个文件".into(), Vec::new());

        for (cid, name, content) in [
            ("r1", "src/aa.rs", "1: fn aa() {}"),
            ("r2", "src/bb.rs", "1: fn bb() {}"),
            ("r3", "src/cc.rs", "1: fn cc() {}"),
        ] {
            app.transcript.upsert_tool(
                cid.into(),
                Some("read_file".into()),
                Some(name.into()),
                Some("read".into()),
                Some("completed".into()),
                Some(serde_json::json!({ "Path": name })),
                Some(content.into()),
                Vec::new(),
            );
        }

        let mut term = Terminal::new(TestBackend::new(90, 26)).unwrap();

        // 1. 默认收起态：合并为单行「✓ 探索 aa.rs bb.rs cc.rs ▸」，不单独平铺「读取 · aa.rs」
        term.draw(|f| app.render(f)).unwrap();
        let collapsed = read_screen(&term);
        assert!(
            collapsed.contains("探索 aa.rs bb.rs cc.rs ▸"),
            "missing collapsed explore summary:\n{collapsed}"
        );
        assert!(
            !collapsed.contains("读取 · aa.rs"),
            "individual read rows should be hidden while group is collapsed:\n{collapsed}"
        );

        // 2. 点击探索行：展开为分组头 + 逐条「读取 · aa.rs」「读取 · bb.rs」「读取 · cc.rs」
        let (&group_row, _) = app
            .last_hits
            .read_group_rows
            .iter()
            .next()
            .expect("collapsed explore row should register hitbox");
        let click_col = app.last_hits.body.x + 4;
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: click_col,
            row: group_row,
            modifiers: KeyModifiers::NONE,
        });
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Up(MouseButton::Left),
            column: click_col,
            row: group_row,
            modifiers: KeyModifiers::NONE,
        });

        term.draw(|f| app.render(f)).unwrap();
        let expanded = read_screen(&term);
        assert!(expanded.contains("探索 · 3 次读取 ▾"), "missing expanded group header:\n{expanded}");
        assert!(expanded.contains("读取 · aa.rs"), "missing expanded aa.rs:\n{expanded}");
        assert!(expanded.contains("读取 · bb.rs"), "missing expanded bb.rs:\n{expanded}");
        assert!(expanded.contains("读取 · cc.rs"), "missing expanded cc.rs:\n{expanded}");

        // 3. 展开后仍可继续点击单条「读取 · aa.rs」查看源码预览
        let aa_row = expanded
            .lines()
            .enumerate()
            .find(|(_, l)| l.contains("读取 · aa.rs"))
            .map(|(y, _)| y as u16)
            .expect("find aa.rs row");
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: click_col,
            row: aa_row,
            modifiers: KeyModifiers::NONE,
        });
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Up(MouseButton::Left),
            column: click_col,
            row: aa_row,
            modifiers: KeyModifiers::NONE,
        });
        term.draw(|f| app.render(f)).unwrap();
        let detail = read_screen(&term);
        assert!(detail.contains("fn aa() {}"), "clicking individual read row should open preview:\n{detail}");

        // 4. 再次点击顶部「探索 · 3 次读取 ▾」整组收起回「探索 aa.rs bb.rs cc.rs ▸」
        let (&hdr_row, _) = app
            .last_hits
            .read_group_rows
            .iter()
            .next()
            .expect("expanded group header should register hitbox");
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: click_col,
            row: hdr_row,
            modifiers: KeyModifiers::NONE,
        });
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Up(MouseButton::Left),
            column: click_col,
            row: hdr_row,
            modifiers: KeyModifiers::NONE,
        });
        term.draw(|f| app.render(f)).unwrap();
        let recollapsed = read_screen(&term);
        assert!(
            recollapsed.contains("探索 aa.rs bb.rs cc.rs ▸"),
            "clicking group header should re-collapse:\n{recollapsed}"
        );
        assert!(!recollapsed.contains("读取 · aa.rs"));
    }

    #[test]
    fn image_read_is_not_swallowed_into_explore_group() {
        theme::init(ThemePreset::CatppuccinMocha, true);
        term_image::probe::test_override::set(Some(ImageProtocol::Halfblock));

        let mut app = App::new(None, "/tmp/agy-tui".into(), None, false, false);
        app.connecting = false;
        app.transcript.push_user("读代码和图片".into(), Vec::new());
        app.transcript.upsert_tool(
            "r1".into(),
            Some("read_file".into()),
            Some("src/main.rs".into()),
            Some("read".into()),
            Some("completed".into()),
            Some(serde_json::json!({ "Path": "src/main.rs" })),
            Some("1: fn main() {}".into()),
            Vec::new(),
        );
        let img_id = app.transcript.upsert_tool(
            "r2".into(),
            Some("read_file".into()),
            Some("preview.png".into()),
            Some("read".into()),
            Some("completed".into()),
            None,
            None,
            Vec::new(),
        );
        app.transcript.attach_tool_images(
            img_id,
            vec![ToolImage {
                path: None,
                mime_type: Some("image/png".into()),
                base64_data: Some(term_image::generate_demo_png_base64()),
            }],
        );

        let mut term = Terminal::new(TestBackend::new(90, 26)).unwrap();
        term.draw(|f| app.render(f)).unwrap();
        let screen = read_screen(&term);
        assert!(!screen.contains("探索 "), "single text read + image read must not group:\n{screen}");
        assert!(screen.contains("读取 · main.rs"));
        assert!(screen.contains("读取 · preview.png"));
        assert!(screen.contains('▀'), "image read thumbnail must still render");

        term_image::probe::test_override::set(None);
    }
}

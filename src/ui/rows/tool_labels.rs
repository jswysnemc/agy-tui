//! 工具调用展示风格配置与中英文语义动词映射。
//! 支持在传统中文标签（执行 / 读取 / 编辑 / 探索）与按执行状态区分时态的语义英文标签
//! （Running / Ran、Reading / Read、Editing / Edited、Exploring / Explored 等）之间实时切换。

use serde::{Deserialize, Serialize};

/// 工具调用标题栏的语言与语义风格。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolLabelStyle {
    /// 传统中文简短标签（执行 / 读取 / 编辑 / 搜索 / 探索）
    #[default]
    #[serde(alias = "cn", alias = "chinese")]
    Zh,
    /// 语义英文动词标签（按进行中/已完成区分 Running/Ran、Reading/Read、Editing/Edited、Exploring/Explored）
    #[serde(rename = "en", alias = "semantic", alias = "english")]
    Semantic,
}

impl ToolLabelStyle {
    /// 返回用于在选择器与提示中展示的完整名称。
    ///
    /// 返回:
    /// - 当前风格的中文展示名称与标识
    pub const fn label(self) -> &'static str {
        match self {
            Self::Zh => "中文标签 (zh)",
            Self::Semantic => "语义英文 (en)",
        }
    }

    /// 返回配置标识字符串（用于序列化说明与选择器 ID）。
    ///
    /// 返回:
    /// - `"zh"` 或 `"en"`
    pub const fn id(self) -> &'static str {
        match self {
            Self::Zh => "zh",
            Self::Semantic => "en",
        }
    }

    /// 在中文标签与语义英文之间翻转切换。
    ///
    /// 返回:
    /// - 切换后的目标 `ToolLabelStyle`
    pub const fn toggled(self) -> Self {
        match self {
            Self::Zh => Self::Semantic,
            Self::Semantic => Self::Zh,
        }
    }

    /// 解析命令行参数或 `/tools` 命令子参数。
    ///
    /// 参数:
    /// - `raw`: 用户输入的风格标识字符串
    ///
    /// 返回:
    /// - 匹配时返回对应 `ToolLabelStyle`，无法识别返回 `None`
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "zh" | "cn" | "zh-cn" | "chinese" | "中文" => Some(Self::Zh),
            "en" | "eng" | "english" | "semantic" | "英文" | "语义" => Some(Self::Semantic),
            _ => None,
        }
    }

    /// 根据工具类别、工具名称与运行状态生成标题动词标签。
    ///
    /// 参数:
    /// - `kind`: ACP 工具类别（如 `read`、`edit`、`execute`、`search`、`fetch`）
    /// - `name`: 原始工具名（用于细化 `write_file`、`ask_question` 及兜底展示）
    /// - `status`: 工具当前状态（如 `in_progress`、`pending`、`completed`、`failed`）
    ///
    /// 返回:
    /// - 用于单条工具卡片标题栏的动词标签
    pub fn tool_verb<'a>(self, kind: &str, name: &'a str, status: &str) -> &'a str {
        match self {
            Self::Zh => match kind {
                "read" => "读取",
                "edit" => "编辑",
                "execute" => "执行",
                "search" => "搜索",
                "fetch" => "网络",
                "delete" => "删除",
                _ if name.eq_ignore_ascii_case("ask_question") => "提问",
                _ => name,
            },
            Self::Semantic => {
                let in_progress = is_in_progress_status(status);
                let lower = name.to_ascii_lowercase();
                // 1. 优先按标准 ACP 工具类别区分进行中与已完成时态
                match kind {
                    "read" => {
                        if in_progress {
                            "Reading"
                        } else {
                            "Read"
                        }
                    }
                    "edit" => {
                        if is_write_tool_name(&lower) {
                            if in_progress { "Writing" } else { "Wrote" }
                        } else if in_progress {
                            "Editing"
                        } else {
                            "Edited"
                        }
                    }
                    "execute" => {
                        if in_progress {
                            "Running"
                        } else {
                            "Ran"
                        }
                    }
                    "search" => {
                        if in_progress {
                            "Searching"
                        } else {
                            "Searched"
                        }
                    }
                    "fetch" => {
                        if in_progress {
                            "Fetching"
                        } else {
                            "Fetched"
                        }
                    }
                    "delete" => {
                        if in_progress {
                            "Deleting"
                        } else {
                            "Deleted"
                        }
                    }
                    _ if lower == "ask_question" => {
                        if in_progress {
                            "Asking"
                        } else {
                            "Asked"
                        }
                    }
                    // 2. 其他未归类工具按原名透出，避免丢失自定义 MCP 工具语义
                    _ => name,
                }
            }
        }
    }

    /// 生成多行命令展开态的标题副文案（如 `3 行命令` / `3 lines`）。
    ///
    /// 参数:
    /// - `line_count`: 非空命令总行数
    ///
    /// 返回:
    /// - 格式化后的行数说明
    pub fn multiline_command_meta(self, line_count: usize) -> String {
        match self {
            Self::Zh => format!("{line_count} 行命令"),
            Self::Semantic => {
                if line_count == 1 {
                    "1 line".to_string()
                } else {
                    format!("{line_count} lines")
                }
            }
        }
    }

    /// 返回连续纯文本读取折叠条的前缀标签（含尾部空格）。
    ///
    /// 参数:
    /// - `any_running`: 分组内是否存在仍在执行中的读取调用
    ///
    /// 返回:
    /// - 如 `"探索 "`、`"Exploring "` 或 `"Explored "`
    pub const fn read_group_prefix(self, any_running: bool) -> &'static str {
        match self {
            Self::Zh => "探索 ",
            Self::Semantic => {
                if any_running {
                    "Exploring "
                } else {
                    "Explored "
                }
            }
        }
    }

    /// 返回连续读取去重合并后的总次数后缀（如 ` · 4 次` / ` · 4 reads`）。
    ///
    /// 参数:
    /// - `total_reads`: 原始读取工具条数
    ///
    /// 返回:
    /// - 格式化后的次数后缀
    pub fn read_group_count_suffix(self, total_reads: usize) -> String {
        match self {
            Self::Zh => format!(" · {total_reads} 次"),
            Self::Semantic => format!(" · {total_reads} reads"),
        }
    }

    /// 返回已展开连续读取组的顶部控制行文案（如 `探索 · 3 次读取` / `Explored · 3 reads`）。
    ///
    /// 参数:
    /// - `total_reads`: 分组包含的读取工具条数
    /// - `any_running`: 分组内是否存在仍在执行中的读取调用
    ///
    /// 返回:
    /// - 格式化后的分组头标题
    pub fn read_group_expanded_header(self, total_reads: usize, any_running: bool) -> String {
        match self {
            Self::Zh => format!("探索 · {total_reads} 次读取"),
            Self::Semantic => {
                let verb = if any_running { "Exploring" } else { "Explored" };
                format!("{verb} · {total_reads} reads")
            }
        }
    }

    /// 返回子代理正文卡片前缀标签。
    ///
    /// 返回:
    /// - `"子代理"` 或 `"Subagent"`
    pub const fn subagent_label(self) -> &'static str {
        match self {
            Self::Zh => "子代理",
            Self::Semantic => "Subagent",
        }
    }
}

/// 判断工具状态是否属于未完成/进行中态（用于语义英文选择进行时动词）。
fn is_in_progress_status(status: &str) -> bool {
    !matches!(
        status.trim().to_ascii_lowercase().as_str(),
        "completed" | "failed" | "error" | "cancelled" | "canceled" | "done" | "succeeded"
    )
}

/// 判断编辑类工具名称是否语义偏向整文件写入/创建（展示 Writing / Wrote）。
fn is_write_tool_name(lower_name: &str) -> bool {
    lower_name.starts_with("write") || lower_name.starts_with("create")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_serializes_tool_label_styles() {
        assert_eq!(ToolLabelStyle::default(), ToolLabelStyle::Zh);
        assert_eq!(ToolLabelStyle::parse("zh"), Some(ToolLabelStyle::Zh));
        assert_eq!(ToolLabelStyle::parse("中文"), Some(ToolLabelStyle::Zh));
        assert_eq!(ToolLabelStyle::parse("en"), Some(ToolLabelStyle::Semantic));
        assert_eq!(ToolLabelStyle::parse("semantic"), Some(ToolLabelStyle::Semantic));
        assert_eq!(ToolLabelStyle::parse("语义"), Some(ToolLabelStyle::Semantic));
        assert_eq!(ToolLabelStyle::parse("unknown"), None);

        assert_eq!(serde_json::to_string(&ToolLabelStyle::Zh).unwrap(), "\"zh\"");
        assert_eq!(serde_json::to_string(&ToolLabelStyle::Semantic).unwrap(), "\"en\"");
        assert_eq!(
            serde_json::from_str::<ToolLabelStyle>("\"semantic\"").unwrap(),
            ToolLabelStyle::Semantic
        );
        assert_eq!(
            serde_json::from_str::<ToolLabelStyle>("\"chinese\"").unwrap(),
            ToolLabelStyle::Zh
        );
    }

    #[test]
    fn semantic_verbs_reflect_tool_kind_and_tense() {
        let s = ToolLabelStyle::Semantic;
        assert_eq!(s.tool_verb("execute", "run_command", "in_progress"), "Running");
        assert_eq!(s.tool_verb("execute", "run_command", "completed"), "Ran");
        assert_eq!(s.tool_verb("read", "read_file", "in_progress"), "Reading");
        assert_eq!(s.tool_verb("read", "read_file", "completed"), "Read");
        assert_eq!(s.tool_verb("edit", "edit_file", "in_progress"), "Editing");
        assert_eq!(s.tool_verb("edit", "edit_file", "completed"), "Edited");
        assert_eq!(s.tool_verb("edit", "write_file", "in_progress"), "Writing");
        assert_eq!(s.tool_verb("edit", "write_file", "completed"), "Wrote");
        assert_eq!(s.tool_verb("search", "grep_search", "completed"), "Searched");
        assert_eq!(s.tool_verb("fetch", "web_fetch", "completed"), "Fetched");
        assert_eq!(s.tool_verb("other", "ask_question", "completed"), "Asked");
        assert_eq!(s.tool_verb("other", "custom_mcp", "completed"), "custom_mcp");
        assert_eq!(s.read_group_prefix(true), "Exploring ");
        assert_eq!(s.read_group_prefix(false), "Explored ");
        assert_eq!(s.read_group_expanded_header(3, false), "Explored · 3 reads");
    }

    #[test]
    fn switching_tool_labels_command_and_picker_updates_rendered_rows_live() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;
        use unicode_width::UnicodeWidthStr;

        use crate::app::{App, UserPrefs};
        use crate::theme::{self, ThemePreset};
        use crate::ui::overlay::PickerKind;

        fn screen_text(term: &Terminal<TestBackend>) -> String {
            let buf = term.backend().buffer();
            let mut out = String::new();
            for y in 0..buf.area.height {
                let mut x = 0u16;
                while x < buf.area.width {
                    let sym = buf[(x, y)].symbol();
                    out.push_str(sym);
                    x += u16::try_from(sym.width()).unwrap_or(1).max(1);
                }
                out.push('\n');
            }
            out
        }

        theme::init(ThemePreset::CatppuccinMocha, true);
        let mut app = App::new(None, "/tmp/agy-tui".into(), None, false, false);
        app.connecting = false;
        app.transcript.push_user("检查并修复代码".into(), Vec::new());

        // 1. 构造连续读取组、命令执行与编辑工具
        for (cid, path) in [("r1", "src/a.rs"), ("r2", "src/b.rs")] {
            app.transcript.upsert_tool(
                cid.into(),
                Some("read_file".into()),
                Some(path.into()),
                Some("read".into()),
                Some("completed".into()),
                Some(serde_json::json!({ "Path": path })),
                Some("1: fn demo() {}".into()),
                Vec::new(),
            );
        }
        app.transcript.upsert_tool(
            "c_run".into(),
            Some("run_command".into()),
            Some("cargo test".into()),
            Some("execute".into()),
            Some("completed".into()),
            Some(serde_json::json!({ "CommandLine": "cargo test" })),
            Some("ok".into()),
            Vec::new(),
        );
        app.transcript.upsert_tool(
            "c_edit".into(),
            Some("edit_file".into()),
            Some("src/a.rs".into()),
            Some("edit".into()),
            Some("completed".into()),
            None,
            None,
            Vec::new(),
        );

        let mut term = Terminal::new(TestBackend::new(90, 26)).unwrap();

        // 2. 默认中文风格渲染
        term.draw(|f| app.render(f)).unwrap();
        let zh = screen_text(&term);
        assert!(zh.contains("探索 a.rs b.rs ▸"), "expected zh explore group:\n{zh}");
        assert!(zh.contains("执行 · $ cargo test"), "expected zh execute row:\n{zh}");
        assert!(zh.contains("编辑 · src/a.rs"), "expected zh edit row:\n{zh}");

        // 3. 通过 /tools en 实时切换为语义英文风格
        app.submit_text("/tools en".into());
        assert_eq!(app.tool_labels, ToolLabelStyle::Semantic);
        term.draw(|f| app.render(f)).unwrap();
        let en = screen_text(&term);
        assert!(en.contains("Explored a.rs b.rs ▸"), "expected en explored group:\n{en}");
        assert!(en.contains("Ran · $ cargo test"), "expected en ran row:\n{en}");
        assert!(en.contains("Edited · src/a.rs"), "expected en edited row:\n{en}");

        // 4. 通过无参 /tools 打开选择器并回车切回中文
        app.submit_text("/tools".into());
        assert!(app.picker.as_ref().is_some_and(|p| p.kind == PickerKind::ToolLabels));
        app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.picker.is_none());
        assert_eq!(app.tool_labels, ToolLabelStyle::Zh);

        // 5. 旧版缺少 tool_labels 字段的 prefs.json 反序列化应平滑回退默认值 Zh
        let legacy: UserPrefs = serde_json::from_str(r#"{"theme":"nord"}"#).unwrap();
        assert_eq!(legacy.tool_labels, ToolLabelStyle::Zh);
        let semantic: UserPrefs =
            serde_json::from_str(r#"{"theme":"nord","tool_labels":"en"}"#).unwrap();
        assert_eq!(semantic.tool_labels, ToolLabelStyle::Semantic);
    }
}

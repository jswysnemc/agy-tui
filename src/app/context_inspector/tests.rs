//! 【TUI】【上下文回归】验证快照隔离、双语布局、交互与长内容复制。

use super::*;
use crate::acp::ToolDefinitionSnapshot;
use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{Terminal, backend::TestBackend};
use unicode_width::UnicodeWidthStr;

/// 【TUI】【上下文样本】无参数，返回有用量、文件与调用结果的离线会话。
fn sample() -> App {
    let mut app = App::new(None, "/workspace".into(), None, true, false);
    app.connecting = false;
    app.tool_labels = UiLang::Zh;
    app.primary_host.is_builtin = true;
    app.fallback_model_name = "example/model".into();
    let tr = &mut app.transcript;
    tr.session_id = Some("test".into());
    tr.push_user("检查工作区里的配置文件".into(), vec![]);
    for (name, path, body) in [
        ("read", "src/lib.rs", "fn report() {}\n".repeat(96)),
        ("bash", "cargo test", "test result: ok".into()),
    ] {
        tr.upsert_tool(
            name.into(),
            Some(name.into()),
            Some(path.into()),
            Some(name.into()),
            Some("completed".into()),
            Some(serde_json::json!({"path":path})),
            Some(body),
            vec![],
        );
    }
    tr.append_assistant("已检查 **项目配置**，测试通过。");
    tr.context_used = 32_000;
    tr.context_window = 128_000;
    tr.total_cached_read = 8_000;
    tr.total_input = 2_000;
    app
}

/// 【TUI】【内核样本】无参数，返回含两类技能和未解锁工具的只读快照。
#[allow(dead_code)]
fn snapshot() -> SystemPromptSnapshot {
    let tool = ToolDefinitionSnapshot {
        name: "read".into(),
        namespace: "fs".into(),
        description: "读取工作区文件".into(),
        parameters_json: "{\"type\":\"object\"}".into(),
        estimated_tokens: 170,
        direct: true,
        unlocked: true,
    };
    SystemPromptSnapshot {
        session_id: "test".into(),
        model_label: "example/model".into(),
        api_protocol: "native".into(),
        execution_mode: "default".into(),
        tool_mode: "direct".into(),
        cwd: "/workspace".into(),
        frozen: true,
        instruction_file: None,
        system_prompt: concat!(
            "## 工作规则\n按项目规范编写代码。\n",
            "<sai_builtin_skills>builtin</sai_builtin_skills>\n",
            "<available_skills>design</available_skills>"
        )
        .into(),
        system_prompt_tokens: 192,
        direct_tools_tokens: 170,
        runtime_contexts: vec!["<runtime-context>项目提醒</runtime-context>".into()],
        direct_tools: vec![tool.clone()],
        deferred_tools: vec![ToolDefinitionSnapshot {
            direct: false,
            unlocked: false,
            name: "unavailable".into(),
            ..tool
        }],
        skills_summary: String::new(),
    }
}

/// 【TUI】【离屏绘制】按宽高绘制 app，返回按终端列宽还原的纯文本。
fn screen(app: &mut App, w: u16, h: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| app.render(f)).unwrap();
    let buf = term.backend().buffer();
    (0..h)
        .map(|y| {
            let mut line = String::new();
            let mut x = 0;
            while x < w {
                let symbol = buf[(x, y)].symbol();
                line.push_str(symbol);
                x += symbol.width().max(1) as u16;
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 【TUI】【鼠标点击】从 app 查找对应 action 的实际热区并点击，无返回值。
#[allow(dead_code)]
fn click(app: &mut App, action: Action) {
    let rect = app
        .context_inspector
        .as_ref()
        .unwrap()
        .layout
        .targets
        .iter()
        .find(|(_, a)| *a == action)
        .unwrap()
        .0;
    for kind in [
        MouseEventKind::Moved,
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        app.handle_mouse(MouseEvent {
            kind,
            column: rect.x,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        });
    }
}





/// 【TUI】【窄屏检视】无参数，验证英文界面、搜索、粘贴隔离、超长内容翻页与复制，无返回值。
#[test]
fn narrow_external_search_and_long_content() {
    let mut app = sample();
    app.primary_host.is_builtin = false;
    app.tool_labels = UiLang::Semantic;
    let original = "中文\n".repeat(12_345);
    app.transcript.push_user(original.clone(), vec![]);
    let size = app.transcript.entries.len();
    app.editor.insert_char('x');
    app.submit_text("/context info".into());
    let text = screen(&mut app, 42, 16);
    assert!(text.contains("Visible history") && text.contains("Messages"));
    assert!(!text.contains('…'));
    assert!(text.contains("32k / 128k"));
    app.handle_key(KeyCode::Char('r').into());
    let refreshed = screen(&mut app, 42, 16);
    assert!(refreshed.contains("Refreshed") && refreshed.contains("/ Search"));
    app.handle_key(KeyCode::Char('/').into());
    app.handle_paste("中文".into());
    app.handle_key(KeyCode::Enter.into());
    assert_eq!(app.context_inspector.as_ref().unwrap().matches.len(), 1);
    app.handle_key(KeyCode::Enter.into());
    screen(&mut app, 42, 16);
    app.handle_key(KeyCode::End.into());
    screen(&mut app, 42, 16);
    let v = app.context_inspector.as_ref().unwrap();
    assert!(v.detail.pages > 1 && v.detail.page + 1 == v.detail.pages);
    assert_eq!(v.copy_text(), Some(original.as_str()));
    for (w, h) in [(1, 1), (24, 6), (28, 8), (90, 14), (180, 40)] {
        screen(&mut app, w, h);
    }
    app.handle_key(KeyCode::Char('q').into());
    assert_eq!(app.editor.text(), "x");
    assert_eq!(app.transcript.entries.len(), size);
}





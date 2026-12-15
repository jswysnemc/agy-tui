//! 离线 `--demo` 预览模式的示例内容构造（表格、代码块、思考折叠、Diff 与内联图像样例）。

use crate::acp::{SessionSummary, ToolDiff};

use super::App;

impl App {
    /// 载入离线 `--demo` 预览模式的示例会话内容与最近会话列表。
    pub fn load_demo_content(&mut self) {
        let d = &crate::i18n::m().demo;
        self.transcript.session_id = Some("demo-8a9f2c11".into());
        self.transcript.title = Some(d.title.clone());
        self.transcript.context_used = 18_400;
        self.transcript.context_window = 1_048_576;
        self.transcript.total_input = 16_000;
        self.transcript.total_output = 2_400;
        self.transcript.total_cached_read = 11_200;
        self.tier = Some("Google AI Ultra".into());

        let now = chrono::Local::now();
        self.recent_sessions = vec![
            SessionSummary {
                session_id: "demo-8a9f2c11".into(),
                cwd: self.cwd.clone(),
                title: d.title.clone(),
                updated_at: (now - chrono::Duration::minutes(3)).to_rfc3339(),
            },
            SessionSummary {
                session_id: "demo-3c71b402".into(),
                cwd: self.cwd.clone(),
                title: d.recent_2_title.clone(),
                updated_at: (now - chrono::Duration::hours(2)).to_rfc3339(),
            },
            SessionSummary {
                session_id: "demo-9f02a718".into(),
                cwd: r"D:\Code\Systemui-dev".into(),
                title: d.recent_3_title.clone(),
                updated_at: (now - chrono::Duration::days(1)).to_rfc3339(),
            },
        ];

        self.transcript.push_user(d.user_prompt.clone(), Vec::new());
        self.transcript.update_plan(vec![
            crate::acp::PlanItem {
                content: d.plan_1.clone(),
                status: "completed".into(),
            },
            crate::acp::PlanItem {
                content: d.plan_2.clone(),
                status: "completed".into(),
            },
            crate::acp::PlanItem {
                content: d.plan_3.clone(),
                status: "in_progress".into(),
            },
            crate::acp::PlanItem {
                content: d.plan_4.clone(),
                status: "pending".into(),
            },
        ]);
        self.transcript.append_thought(&d.thought);
        self.transcript.finish_open_thoughts();
        self.transcript.upsert_tool(
            "call_demo_read".into(),
            Some("read_file".into()),
            Some(r"D:\Code\Systemui-dev\src\com\android\systemui\keyguard\ui\viewmodel\OffToLockscreenTransitionViewModel.kt".into()),
            Some("read".into()),
            Some("completed".into()),
            Some(serde_json::json!({
                "Path": "D:/Code/Systemui-dev/src/com/android/systemui/keyguard/ui/viewmodel/OffToLockscreenTransitionViewModel.kt",
                "StartLine": 44,
                "EndLine": 49
            })),
            Some("44: val lockscreenAlpha: Flow<Float> =\n45:     transitionAnimation.sharedFlow(\n46:         duration = 250.milliseconds,\n47:         onStep = { it },\n48:     )\n".into()),
            Vec::new(),
        );
        self.transcript.upsert_tool(
            "call_demo_cmd".into(),
            Some("run_command".into()),
            Some("cargo test --release && git status -sb".into()),
            Some("execute".into()),
            Some("completed".into()),
            Some(serde_json::json!({ "CommandLine": "cargo test --release && git status -sb" })),
            Some("test result: ok. 17 passed; 0 failed".into()),
            Vec::new(),
        );
        self.transcript.upsert_tool(
            "call_demo_1".into(),
            Some("edit_file".into()),
            Some("OffToLockscreenTransitionViewModel.kt".into()),
            Some("edit".into()),
            Some("completed".into()),
            Some(serde_json::json!({ "Path": "D:/Code/Systemui-dev/src/com/android/systemui/keyguard/ui/viewmodel/OffToLockscreenTransitionViewModel.kt" })),
            None,
            vec![ToolDiff {
                path: r"D:\Code\Systemui-dev\src\com\android\systemui\keyguard\ui\viewmodel\OffToLockscreenTransitionViewModel.kt".into(),
                old_text: "val lockscreenAlpha: Flow<Float> =\n    transitionAnimation.sharedFlow(\n        duration = 250.milliseconds,\n        onStep = { it },\n    )\n".into(),
                new_text: "val lockscreenAlpha: Flow<Float> =\n    transitionAnimation.sharedFlow(\n        duration = 250.milliseconds,\n        onStep = { it },\n        onFinish = { 1f },\n    )\n".into(),
            }],
        );
        let demo_img_id = self.transcript.upsert_tool(
            "call_demo_img".into(),
            Some("read_file".into()),
            Some("demo-state-machine.png".into()),
            Some("read".into()),
            Some("completed".into()),
            None,
            None,
            Vec::new(),
        );
        self.transcript.attach_tool_images(
            demo_img_id,
            vec![crate::acp::ToolImage {
                path: None,
                mime_type: Some("image/png".into()),
                base64_data: Some(crate::term_image::generate_demo_png_base64()),
            }],
        );
        self.transcript.append_assistant(&d.assistant_md);
        self.transcript
            .finish_turn("Gemini 4 Neon · High", "end_turn", None);
    }
}

//! 【补全引擎】【技能发现与内置/外部隔离单元测试】验证触发检测、斜杠命令与 `#` 技能分离、
//! `sai` 内置技能防外部目录覆盖、补全徽标与不同后端的 `#skill` 转译行为。

use super::*;

#[test]
fn detects_command_skill_and_file_triggers_without_email_or_url_false_positives() {
    assert_eq!(
        detect_trigger("/mod", "/mod"),
        Some(CompletionTrigger {
            kind: CompletionKind::Command,
            query: "mod".into(),
            replace_start: 0,
        })
    );
    assert_eq!(
        detect_trigger("请用 #code-re", "请用 #code-re"),
        Some(CompletionTrigger {
            kind: CompletionKind::Skill,
            query: "code-re".into(),
            replace_start: "请用 ".len(),
        })
    );
    assert_eq!(
        detect_trigger("看看 @src/ma 吧", "看看 @src/ma"),
        Some(CompletionTrigger {
            kind: CompletionKind::File,
            query: "src/ma".into(),
            replace_start: "看看 ".len(),
        })
    );
    // 邮箱和 URL 锚点不能误触发
    assert_eq!(detect_trigger("foo@bar.com", "foo@bar.com"), None);
    assert_eq!(detect_trigger("https://a.io#top", "https://a.io#top"), None);

    // 单行 `/` 子命令触发需光标位于末尾；光标在行中时不触发，避免覆盖尾部文本
    assert_eq!(
        detect_trigger("/goal pa", "/goal pa"),
        Some(CompletionTrigger {
            kind: CompletionKind::Command,
            query: "goal pa".into(),
            replace_start: 0,
        })
    );
    assert_eq!(detect_trigger("/goal pause", "/go"), None);
    assert_eq!(detect_trigger("/goal\npause", "/goal\npause"), None);

    // `/` 命令后输入 `@` 或 `#` 时优先触发文件/技能补全
    assert_eq!(
        detect_trigger("/goal 检查 @src/ma", "/goal 检查 @src/ma"),
        Some(CompletionTrigger {
            kind: CompletionKind::File,
            query: "src/ma".into(),
            replace_start: "/goal 检查 ".len(),
        })
    );
    assert_eq!(
        detect_trigger("/goal 使用 #code-re", "/goal 使用 #code-re"),
        Some(CompletionTrigger {
            kind: CompletionKind::Skill,
            query: "code-re".into(),
            replace_start: "/goal 使用 ".len(),
        })
    );
}

#[test]
fn separates_skills_from_slash_commands_and_rewrites_mentions_for_backend() {
    let skills = vec![
        SkillEntry {
            name: "code-review".into(),
            description: "Review changes".into(),
            path: PathBuf::from("/skills/code-review/SKILL.md"),
            source: SkillSource::Workspace,
        },
        SkillEntry {
            name: "local-only".into(),
            description: "Local helper".into(),
            path: PathBuf::from("/skills/local-only/SKILL.md"),
            source: SkillSource::User,
        },
    ];
    let remote_cmds = vec![
        SlashCommandInfo {
            name: "compact".into(),
            description: "Compact context".into(),
        },
        SlashCommandInfo {
            name: "code-review".into(),
            description: "Review changes".into(),
        },
    ];

    // 1. `/` 命令列表应过滤掉已归入 `#` 的 code-review，保留 compact 与本地命令
    let cmds = build_command_items("", &[("model", "切换模型")], &remote_cmds, &skills);
    assert!(cmds.iter().any(|c| c.label == "/model"));
    assert!(cmds.iter().any(|c| c.label == "/compact"));
    assert!(!cmds.iter().any(|c| c.label == "/code-review"));

    // 2. `#` 列表包含 code-review 与 local-only
    let skill_items = build_skill_items("rev", &skills, &remote_cmds);
    assert_eq!(skill_items.len(), 1);
    assert_eq!(skill_items[0].label, "#code-review");
    assert_eq!(skill_items[0].insert_text, "#code-review ");

    // 3. 发送转译：后端广播过的转 `/code-review`，仅本地存在的附带 SKILL.md 路径
    let rewritten = rewrite_skill_mentions(
        "#code-review 检查一下 并结合 #local-only",
        &skills,
        &remote_cmds,
    );
    assert!(rewritten.starts_with("/code-review 检查一下"));
    assert!(rewritten.contains("[Skill local-only: /skills/local-only/SKILL.md]"));
}

#[test]
fn scans_skills_and_fuzzy_matches_workspace_files() {
    let root = std::env::temp_dir().join(format!(
        "agy_tui_completion_test_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join(".agents/skills/my-skill")).unwrap();
    std::fs::create_dir_all(root.join("src/ui")).unwrap();
    std::fs::create_dir_all(root.join("target/debug")).unwrap();
    std::fs::write(
        root.join(".agents/skills/my-skill/SKILL.md"),
        "---\nname: my-skill\ndescription: \"Demo skill for test\"\n---\n# Body\n",
    )
    .unwrap();
    std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
    std::fs::write(root.join("src/ui/sidebar.rs"), "").unwrap();
    std::fs::write(root.join("target/debug/ignored.rs"), "").unwrap();

    let found_skills = scan::discover_skills_in_roots(&[root.join(".agents/skills")]);
    assert_eq!(found_skills.len(), 1);
    assert_eq!(found_skills[0].name, "my-skill");
    assert_eq!(found_skills[0].description, "Demo skill for test");
    assert_eq!(found_skills[0].source, SkillSource::Workspace);

    let files = scan_workspace_files(root.to_str().unwrap());
    assert!(files.iter().any(|f| f == "src/main.rs"));
    assert!(files.iter().any(|f| f == "src/ui/sidebar.rs"));
    assert!(!files.iter().any(|f| f.starts_with("target/")));

    let hits = build_file_items("sbar", &files);
    assert_eq!(hits[0].insert_text, "@src/ui/sidebar.rs ");
    let _ = std::fs::remove_dir_all(&root);
}





#[test]
fn nonblocking_file_completion_supports_loading_swr_and_generation_isolation() {
    let mut cache = CompletionCache::default();
    let cwd = "/tmp/nonblocking-demo";

    // 1. 冷启动时非阻塞查询不触盘，立即返回 loading=true 与 needs_scan=true
    let (menu, needs_scan) = cache.build_menu_nonblocking(cwd, "@main", "@main", &[], &[]);
    assert!(needs_scan);
    let m = menu.expect("冷启动应返回加载态菜单");
    assert!(m.loading);
    assert!(m.items.is_empty());

    // 2. 标记进入扫描态后重复查询不重复触发扫描
    let gen1 = cache.mark_files_scanning(cwd);
    let (_, needs_again) = cache.build_menu_nonblocking(cwd, "@main", "@main", &[], &[]);
    assert!(!needs_again);

    // 3. 首批渐进结果到达：立即可选且仍保持 loading=true
    assert!(cache.apply_scanned_files(cwd, gen1, vec!["src/main.rs".into()], false));
    let (partial_menu, _) = cache.build_menu_nonblocking(cwd, "@main", "@main", &[], &[]);
    let pm = partial_menu.expect("首批到达后应立即可选");
    assert!(pm.loading);
    assert_eq!(pm.items[0].insert_text, "@src/main.rs ");

    // 4. 最终批次到达且旧代际被丢弃
    assert!(!cache.apply_scanned_files(cwd, gen1.wrapping_sub(1), vec!["stale.rs".into()], true));
    assert!(cache.apply_scanned_files(
        cwd,
        gen1,
        vec!["src/main.rs".into(), "src/lib.rs".into()],
        true
    ));
    let (done_menu, needs_after) = cache.build_menu_nonblocking(cwd, "@lib", "@lib", &[], &[]);
    assert!(!needs_after);
    let dm = done_menu.expect("完成后应匹配 lib.rs");
    assert!(!dm.loading);
    assert_eq!(dm.items[0].insert_text, "@src/lib.rs ");

    // 5. invalidate() 后采用 SWR：旧缓存立即可用不阻塞，同时请求后台静默刷新
    cache.invalidate();
    let (swr_menu, needs_refresh) = cache.build_menu_nonblocking(cwd, "@main", "@main", &[], &[]);
    assert!(needs_refresh);
    let sm = swr_menu.expect("invalidate 后旧文件缓存仍应即时可用");
    assert_eq!(sm.items[0].insert_text, "@src/main.rs ");
}

#[test]
fn progressive_workspace_scan_emits_early_batch_and_respects_cancellation() {
    use std::sync::atomic::AtomicBool;

    let root = std::env::temp_dir().join(format!(
        "sai_core_progressive_scan_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let sub_a = root.join("dir_a");
    let sub_b = root.join("dir_b");
    std::fs::create_dir_all(&sub_a).unwrap();
    std::fs::create_dir_all(&sub_b).unwrap();
    for i in 0..220 {
        std::fs::write(sub_a.join(format!("file_{i:03}.rs")), "").unwrap();
    }
    std::fs::write(sub_b.join("deep_target.rs"), "").unwrap();

    // 1. 超过 EARLY_BATCH_FILES 时应先回传增量批次再回传最终批次
    let cancel = AtomicBool::new(false);
    let mut batches = Vec::new();
    let all = scan_workspace_files_progressive(root.to_str().unwrap(), &cancel, |files, done| {
        batches.push((files.len(), done));
    });
    assert!(all.iter().any(|p| p == "dir_b/deep_target.rs"));
    assert!(
        batches.len() >= 2 && !batches[0].1 && batches.last().unwrap().1,
        "应至少包含一次增量批次与一次完成批次，实际: {batches:?}"
    );

    // 2. 取消令牌置 true 时立即返回空结果且不推送批次
    let cancelled = AtomicBool::new(true);
    let mut cancelled_calls = 0usize;
    let empty =
        scan_workspace_files_progressive(root.to_str().unwrap(), &cancelled, |_, _| {
            cancelled_calls += 1;
        });
    assert!(empty.is_empty());
    assert_eq!(cancelled_calls, 0);

    let _ = std::fs::remove_dir_all(&root);
}

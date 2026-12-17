//! 【终端入口】【CLI 参数与子命令定义】集中定义 agy-tui 顶层参数与子命令枚举，
//! 保持 main.rs 精简专注于主循环驱动。

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::wechat::cli::WechatCliArgs;
use crate::worker::cli::WorkerCliArgs;

#[derive(Subcommand, Debug)]
pub enum RootCommand {
    /// 微信接入管理与发文件子命令（login / send-file / send-text / status）
    Wechat(WechatCliArgs),
    /// 供运行中的 Agent 调用的 Worker 并行会话编排子命令（spawn / send / wait / backends / merge / list / status / cancel / close）
    Worker(WorkerCliArgs),
}

#[derive(Parser, Debug)]
#[command(
    name = "agy-tui",
    version,
    about = "面向 Antigravity CLI（agy）等外部 ACP v1 后端的高颜值轻量终端前端"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<RootCommand>,

    /// 启动时接入外部 ACP v1 后端别名或命令（如 agy / codex / claude / gemini / opencode / "agy acp --sandbox"）
    #[arg(long, alias = "ACP")]
    pub acp: Option<String>,

    /// 自定义 ACP 后端命令（兼容旧版参数，等价于 --acp）
    #[arg(long)]
    pub cmd: Option<String>,

    /// 显式启用 YOLO 全自动执行模式
    #[arg(long, conflicts_with_all = ["plan", "mode"])]
    pub yolo: bool,

    /// 启动时进入 Plan 只读规划模式
    #[arg(long, conflicts_with_all = ["yolo", "mode"])]
    pub plan: bool,

    /// 显式指定初始执行模式（default / accept-edits / yolo / plan）
    #[arg(long, conflicts_with_all = ["yolo", "plan"])]
    pub mode: Option<String>,

    /// 会话工作目录（默认当前目录）
    #[arg(long)]
    pub cwd: Option<PathBuf>,

    /// 启动时直接恢复指定会话 ID
    #[arg(short, long)]
    pub resume: Option<String>,

    /// 指定自定义或内置主题 ID（如 catppuccin-mocha / rose-pine / kanagawa-wave / nord / miyu-paper / terminal）
    #[arg(long)]
    pub theme: Option<String>,

    /// 透明背景（继承宿主终端底色，不铺主题底色）
    #[arg(long)]
    pub transparent: bool,

    /// 启动时隐藏右侧边栏
    #[arg(long)]
    pub no_sidebar: bool,

    /// 界面语言与工具标签统一开关（zh 中文 / en English；兼容旧 --tool-labels）
    #[arg(long = "lang", alias = "language", alias = "tool-labels")]
    pub lang: Option<String>,

    /// 启动时强制启用微信接入异步守护（覆盖配置）
    #[arg(long, conflicts_with = "no_wechat")]
    pub wechat: bool,

    /// 启动时禁用微信接入异步守护（覆盖配置）
    #[arg(long = "no-wechat", conflicts_with = "wechat")]
    pub no_wechat: bool,

    /// 离线预览渲染效果（不启动后端，直接展示复杂表格/代码块/思考折叠样例）
    #[arg(long)]
    pub demo: bool,
}

/// 【终端入口】【后端参数】验证两种大小写均将同一后端传给 ACP 启动流程。
#[test]
fn accepts_both_acp_spellings() {
    for flag in ["--acp", "--ACP"] {
        let cli = Cli::try_parse_from(["agy-tui", flag, "codex"]).unwrap();
        assert_eq!(cli.acp.as_deref(), Some("codex"));
    }
}
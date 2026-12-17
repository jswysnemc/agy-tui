//! 【轻量兼容工具层】agy-tui 不包含 sai 的内置 Agent 内核与 Personal Agent / Server 运行时；
//! 本模块仅提供被 TUI 复用的纯数学/枚举工具、本地 ACP 配置存取与少量纯类型占位。
#![allow(dead_code)]

pub mod context_budget;

pub mod agent {
    pub mod hooks {
        /// 执行模式（与 `--mode` / 偏好持久化 / Worker 继承共用）。
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
        pub enum ExecutionMode {
            #[default]
            Default,
            AcceptEdits,
            Yolo,
            Plan,
        }

        impl ExecutionMode {
            /// 解析模式 ID 字符串。
            pub fn parse(raw: &str) -> Option<Self> {
                match raw.trim().to_ascii_lowercase().as_str() {
                    "default" | "ask" => Some(Self::Default),
                    "accept-edits" | "accept_edits" | "auto-edit" => Some(Self::AcceptEdits),
                    "yolo" | "auto" | "full-auto" | "bypass" | "dangerously-skip-permissions" => {
                        Some(Self::Yolo)
                    }
                    "plan" | "readonly" | "read-only" => Some(Self::Plan),
                    _ => None,
                }
            }

            /// 返回标准模式 ID。
            pub const fn as_str(self) -> &'static str {
                match self {
                    Self::Default => "default",
                    Self::AcceptEdits => "accept-edits",
                    Self::Yolo => "yolo",
                    Self::Plan => "plan",
                }
            }
        }
    }
}

pub mod ai {
    /// 思考强度档位（用于在切换模型时按距离收敛到最近可用档位）。
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub enum ThinkingLevel {
        #[default]
        Off,
        Minimal,
        Low,
        Medium,
        High,
        XHigh,
        Max,
    }

    impl ThinkingLevel {
        /// 解析字符串形式思考等级（大小写不敏感）。
        pub fn parse(raw: &str) -> Option<Self> {
            match raw.trim().to_ascii_lowercase().as_str() {
                "off" | "none" | "disabled" => Some(Self::Off),
                "minimal" | "min" => Some(Self::Minimal),
                "low" => Some(Self::Low),
                "medium" | "med" => Some(Self::Medium),
                "high" => Some(Self::High),
                "xhigh" | "x-high" | "extra-high" => Some(Self::XHigh),
                "max" | "maximum" => Some(Self::Max),
                _ => None,
            }
        }

        /// 返回档位序号（越大思考越强）。
        pub const fn rank(self) -> u8 {
            match self {
                Self::Off => 0,
                Self::Minimal => 1,
                Self::Low => 2,
                Self::Medium => 3,
                Self::High => 4,
                Self::XHigh => 5,
                Self::Max => 6,
            }
        }
    }
}

/// 本地 ACP 后端配置文件的轻量存取（独立 `acp.json`，兼容旧 `models.json` 内嵌 `acp` 字段）。
pub mod config_store {
    use std::path::{Path, PathBuf};

    use anyhow::Result;

    use crate::acp::AcpConfig;

    fn sibling(path: &Path, name: &str) -> PathBuf {
        if path.is_dir() || path.extension().is_none() {
            return path.join(name);
        }
        if path.file_name().is_some_and(|n| n == "models.json") {
            return path.with_file_name(name);
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("agy-tui");
        path.with_file_name(format!("{stem}.{name}"))
    }

    fn default_models_path() -> Option<PathBuf> {
        crate::paths::kernel_models_path()
    }

    /// 从独立 `acp.json` 读取 ACP 配置；缺失或损坏时回退旧 `models.json` 内嵌字段。
    pub fn load_acp_config(path: Option<&Path>) -> AcpConfig {
        let resolved = path
            .map(Path::to_path_buf)
            .or_else(default_models_path);
        let Some(file_path) = resolved else {
            return AcpConfig::default();
        };
        let acp_path = sibling(&file_path, "acp.json");
        if let Ok(raw) = std::fs::read_to_string(&acp_path)
            && let Ok(cfg) = serde_json::from_str::<AcpConfig>(&raw)
        {
            return cfg;
        }
        if file_path != acp_path
            && let Ok(raw) = std::fs::read_to_string(&file_path)
            && let Ok(doc) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(acp) = doc.get("acp").cloned()
            && let Ok(cfg) = serde_json::from_value::<AcpConfig>(acp)
        {
            return cfg;
        }
        AcpConfig::default()
    }

    /// 校验并规范化后写回独立 `acp.json`。
    pub fn save_acp_config(path: &Path, acp: &AcpConfig) -> Result<()> {
        acp.validate().map_err(|msg| anyhow::anyhow!(msg))?;
        let normalized = acp.normalized();
        let acp_path = sibling(path, "acp.json");
        if let Some(parent) = acp_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = if normalized.is_empty() {
            serde_json::json!({})
        } else {
            serde_json::to_value(&normalized)?
        };
        let mut text = serde_json::to_string_pretty(&body)?;
        text.push('\n');
        std::fs::write(&acp_path, text)?;
        Ok(())
    }

    /// `agent.json` 中与 Worker 派发有关的子集配置。
    #[derive(Debug, Default, Clone, serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct SubagentSettings {
        #[serde(default, alias = "max_parallel")]
        pub max_parallel: Option<usize>,
    }

    /// 轻量 Agent 配置快照（仅读取子代理并行上限等与前端有关的字段）。
    #[derive(Debug, Default, Clone, serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct CompatAgentConfig {
        #[serde(default)]
        pub subagent: Option<SubagentSettings>,
    }

    /// 严格读取与 `path` 同目录的 `agent.json`；文件缺失时返回 `Ok(None)`。
    pub fn load_config_checked(path: &Path) -> Result<Option<CompatAgentConfig>> {
        let agent_path = sibling(path, "agent.json");
        if !agent_path.is_file() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(&agent_path)?;
        Ok(Some(serde_json::from_str(&raw)?))
    }
}

/// Personal Agent / 内置 Bot 在 Worker 运行时代码中的最小类型占位（agy-tui 不启用该功能）。
pub mod personal {
    use std::path::PathBuf;

    use serde::{Deserialize, Serialize};

    use crate::compat::agent::hooks::ExecutionMode;

    pub const ENV_SAI_BOT_ID: &str = "SAI_BOT_ID";
    pub const ENV_SAI_WORKER_ID: &str = "SAI_WORKER_ID";
    pub const ENV_SAI_WORKER_NAME: &str = "SAI_WORKER_NAME";

    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "kebab-case")]
    pub enum BotPermissionMode {
        ReadOnly,
        #[default]
        Ask,
        AcceptEdits,
        FullAccess,
    }

    #[derive(Debug, Clone, Default)]
    pub struct PolicyEngine {
        pub mode: BotPermissionMode,
        pub grants: Vec<()>,
    }

    #[derive(Debug, Clone, Default)]
    pub struct BotExecutionGuard {
        pub bot_id: String,
        pub bot_name: String,
        pub bot_store: Option<()>,
        pub task_key: String,
        pub owner_request: bool,
        pub max_concurrent_workers: usize,
        pub max_daily_worker_spawns: usize,
        pub workspaces: Vec<PathBuf>,
        pub state_root: Option<PathBuf>,
        pub routine_id: Option<String>,
        pub policy: PolicyEngine,
        pub unattended: bool,
    }

    pub mod worker_quota {
        /// 日配额占位（agy-tui 无 Bot 日配额）。
        pub struct WorkerSlot;

        impl WorkerSlot {
            pub(crate) fn reserve(
                _parent: &super::BotExecutionGuard,
            ) -> anyhow::Result<Self> {
                Ok(Self)
            }
            pub(crate) fn commit(self) {}
        }
    }

    pub fn map_bot_permission_to_execution_mode(mode: BotPermissionMode) -> ExecutionMode {
        match mode {
            BotPermissionMode::ReadOnly => ExecutionMode::Plan,
            BotPermissionMode::Ask => ExecutionMode::Default,
            BotPermissionMode::AcceptEdits => ExecutionMode::AcceptEdits,
            BotPermissionMode::FullAccess => ExecutionMode::Yolo,
        }
    }

    pub fn extract_bot_id_from_session_key(_key: &str) -> Option<String> {
        None
    }

    pub fn redact_secrets(text: &str) -> String {
        text.to_string()
    }

    pub fn build_worker_protocol_instruction(
        _bot_id: &str,
        _worker_id: &str,
        _worker_name: &str,
        _label: &str,
        _role: Option<&str>,
        _full: bool,
    ) -> String {
        String::new()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn format_worker_event_wakeup(
        _worker_id: &str,
        name: &str,
        status: &str,
        detail: &str,
        _changed_files: &[String],
        diff_stat: Option<&str>,
        _artifact_path: Option<&str>,
        _recent_user_messages: &[String],
    ) -> String {
        match diff_stat {
            Some(stat) if !stat.trim().is_empty() => format!("[{name}] {status}: {detail} ({stat})"),
            _ => format!("[{name}] {status}: {detail}"),
        }
    }
}

pub mod tools {
    pub mod im {
        use std::path::PathBuf;

        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        pub enum ImFileKind {
            #[default]
            Auto,
            File,
            Image,
            Video,
        }

        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct ImFileRequest {
            pub path: PathBuf,
            pub caption: Option<String>,
            pub kind: ImFileKind,
        }
    }
}

pub mod session {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static ENTRY_SEQ: AtomicU64 = AtomicU64::new(0);

    /// 生成唯一入口 ID（时间戳 + 进程内序号，避免外部依赖）。
    pub fn generate_entry_id() -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let seq = ENTRY_SEQ.fetch_add(1, Ordering::Relaxed);
        format!("{:x}{:x}{:x}", nanos, std::process::id(), seq)
    }
}
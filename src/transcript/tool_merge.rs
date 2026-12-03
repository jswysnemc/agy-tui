//! 【ACP 适配】【工具条目增量合并】负责将 `tool_call` / `tool_call_update` / 流式输出增量合并到会话时间线，
//! 防止占位名覆盖真实工具名，并在补齐 `rawInput` 或 `diffs` 后自动重归一化语义标题。

use serde_json::Value;

use crate::acp::ToolDiff;
use crate::acp::tool_norm::{is_placeholder_name, refine_merged_tool};

use super::{Entry, EntryKind, Transcript};

impl Transcript {
    /// 插入或增量合并一条工具调用记录（兼容 Codex / Claude 分步补全元信息的更新序列）。
    ///
    /// 参数:
    /// - `call_id`: ACP 工具调用唯一标识
    /// - `name`: 可选工具名
    /// - `title`: 可选工具标题
    /// - `kind`: 可选工具类别
    /// - `status`: 可选状态
    /// - `raw_input`: 可选入参 JSON
    /// - `output`: 可选完整输出文本
    /// - `diffs`: 可选文件差异列表
    ///
    /// 返回:
    /// - 对应时间线条目 ID
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_tool(
        &mut self,
        call_id: String,
        name: Option<String>,
        title: Option<String>,
        kind: Option<String>,
        status: Option<String>,
        raw_input: Option<Value>,
        output: Option<String>,
        diffs: Vec<ToolDiff>,
    ) -> u64 {
        self.finish_open_thoughts();
        // 1. 优先命中已有同 call_id 的工具条目，安全合并非占位字段并重归一化标题
        for e in self.entries.iter_mut().rev() {
            if let EntryKind::Tool {
                call_id: cid,
                name: n,
                title: t,
                kind: k,
                status: s,
                raw_input: ri,
                output: out,
                diffs: existing_diffs,
                ..
            } = &mut e.kind
                && *cid == call_id
            {
                if let Some(v) = name
                    && (!is_placeholder_name(&v) || is_placeholder_name(n))
                {
                    *n = v;
                }
                if let Some(v) = title
                    && !v.trim().is_empty()
                {
                    *t = v;
                }
                if let Some(v) = kind
                    && (v != "other" || *k == "other")
                {
                    *k = v;
                }
                if let Some(v) = status {
                    *s = v;
                }
                if let Some(v) = raw_input {
                    *ri = Some(v);
                }
                if let Some(v) = output {
                    *out = v;
                }
                if !diffs.is_empty() {
                    *existing_diffs = diffs;
                }
                let refined = refine_merged_tool(n, k, t, ri.as_ref(), existing_diffs);
                *n = refined.name;
                *k = refined.kind;
                *t = refined.title;
                return e.id;
            }
        }

        // 2. 首次出现时归一化并新建工具条目
        let id = self.alloc_id();
        self.note_turn_token();
        let raw_name = name.unwrap_or_else(|| "tool".into());
        let raw_kind = kind.unwrap_or_else(|| "other".into());
        let raw_title = title.unwrap_or_else(|| raw_name.clone());
        let refined = refine_merged_tool(&raw_name, &raw_kind, &raw_title, raw_input.as_ref(), &diffs);
        self.entries.push(Entry {
            id,
            text: String::new(),
            kind: EntryKind::Tool {
                call_id,
                name: refined.name,
                title: refined.title,
                kind: refined.kind,
                status: status.unwrap_or_else(|| "in_progress".into()),
                raw_input,
                output: output.unwrap_or_default(),
                diffs,
                images: Vec::new(),
                expanded: false,
                image_collapsed: false,
            },
        });
        id
    }

    /// 向指定 `call_id` 工具条目追加流式终端或 MCP 输出增量片段。
    ///
    /// 参数:
    /// - `call_id`: ACP 工具调用 ID
    /// - `chunk`: 新增输出片段
    ///
    /// 返回:
    /// - 命中并追加成功时返回 `true`
    pub fn append_tool_output_delta(&mut self, call_id: &str, chunk: &str) -> bool {
        if call_id.is_empty() || chunk.is_empty() {
            return false;
        }
        for e in self.entries.iter_mut().rev() {
            if let EntryKind::Tool {
                call_id: cid,
                output,
                ..
            } = &mut e.kind
                && cid == call_id
            {
                output.push_str(chunk);
                return true;
            }
        }
        false
    }
}

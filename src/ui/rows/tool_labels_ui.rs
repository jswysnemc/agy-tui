//! 工具描述风格扩展 UI 文案：统一管理折叠条、图片控制条、连接态与底栏缓存的双语展示。

use crate::transcript::FoldSection;

use super::tool_labels::ToolLabelStyle;

impl ToolLabelStyle {
    /// 返回当前工具描述风格对应的集中式 UI 文案目录。
    pub fn ui_messages(self) -> &'static crate::i18n::ToolLabelsUiMessages {
        let loc = match self {
            Self::Zh => crate::i18n::Locale::Zh,
            Self::Semantic => crate::i18n::Locale::En,
        };
        &crate::i18n::catalog(loc).tool_labels_ui
    }

    /// 返回正文折叠条的剩余行数前缀提示（如 `⋮ 剩余 24 行` / `⋮ 24 more lines`）。
    ///
    /// 参数:
    /// - `section`: 折叠分区类型（思考块为向上追溯，其余为向下剩余）
    /// - `omitted`: 隐藏的视觉行数
    /// - `compact`: 窄屏紧凑模式（省略多余修饰词）
    ///
    /// 返回:
    /// - 格式化后的前缀字符串
    pub fn fold_omitted_prefix(self, section: FoldSection, omitted: usize, compact: bool) -> String {
        let ui = self.ui_messages();
        let om_s = omitted.to_string();
        let tmpl = match (section == FoldSection::Thought, compact) {
            (true, false) => &ui.fold_above_full,
            (true, true) => &ui.fold_above_compact,
            (false, false) => &ui.fold_more_full,
            (false, true) => &ui.fold_more_compact,
        };
        crate::i18n::fmt(tmpl, &[("omitted", &om_s)])
    }

    /// 返回折叠条的步进展开按钮文案（如 `+40 行` / `+40`）。
    ///
    /// 参数:
    /// - `step`: 单次展开步长
    /// - `compact`: 是否为窄屏紧凑文案
    ///
    /// 返回:
    /// - 格式化后的步进按钮标签
    pub fn fold_reveal_step_label(self, step: usize, compact: bool) -> String {
        let ui = self.ui_messages();
        let step_s = step.to_string();
        let tmpl = if compact {
            &ui.fold_step_compact
        } else {
            &ui.fold_step_full
        };
        crate::i18n::fmt(tmpl, &[("step", &step_s)])
    }

    /// 返回折叠条「展开全部」按钮文案。
    pub fn fold_reveal_all_label(self, compact: bool) -> &'static str {
        let ui = self.ui_messages();
        if compact {
            ui.fold_all_compact.as_str()
        } else {
            ui.fold_all_full.as_str()
        }
    }

    /// 返回剩余行数不超过步长时的一次性展开按钮文案。
    ///
    /// 参数:
    /// - `section`: 折叠分区类型
    /// - `omitted`: 剩余隐藏行数
    /// - `compact`: 是否为窄屏紧凑文案
    ///
    /// 返回:
    /// - 精确展开按钮标签
    pub fn fold_reveal_exact_label(self, section: FoldSection, omitted: usize, compact: bool) -> String {
        let ui = self.ui_messages();
        let om_s = omitted.to_string();
        let tmpl = match (section == FoldSection::Thought, compact) {
            (true, false) => &ui.fold_exact_above_full,
            (true, true) => &ui.fold_exact_above_compact,
            (false, false) => &ui.fold_exact_more_full,
            (false, true) => &ui.fold_exact_more_compact,
        };
        crate::i18n::fmt(tmpl, &[("omitted", &om_s)])
    }

    /// 返回「查看完整文件」按钮文案。
    pub fn fold_full_file_label(self, compact: bool) -> &'static str {
        let ui = self.ui_messages();
        if compact {
            ui.fold_full_file_compact.as_str()
        } else {
            ui.fold_full_file.as_str()
        }
    }

    /// 返回底部统一收起按钮文案。
    pub fn fold_collapse_label(self, compact: bool) -> &'static str {
        let ui = self.ui_messages();
        if compact {
            ui.fold_collapse_compact.as_str()
        } else {
            ui.fold_collapse.as_str()
        }
    }

    /// 返回小图预览展开/收起按钮文案（统一使用 `▴` 表示收起动作）。
    ///
    /// 参数:
    /// - `expanded`: 当前小图是否处于展开态
    /// - `with_arrow`: 是否在文案前附带方向指示符
    ///
    /// 返回:
    /// - 对应语言的控制标签
    pub fn image_toggle_label(self, expanded: bool, with_arrow: bool) -> &'static str {
        let ui = self.ui_messages();
        match (expanded, with_arrow) {
            (true, true) => ui.img_hide_arrow.as_str(),
            (true, false) => ui.img_hide.as_str(),
            (false, true) => ui.img_show_arrow.as_str(),
            (false, false) => ui.img_show.as_str(),
        }
    }

    /// 返回「打开原图」行内按钮文案。
    pub fn open_image_label(self) -> &'static str {
        self.ui_messages().open_image.as_str()
    }

    /// 返回多图数量徽标文案（如 `2 张图片` / `2 images`）。
    pub fn image_count_label(self, count: usize) -> String {
        let ui = self.ui_messages();
        if count == 1 {
            ui.img_count_one.clone()
        } else {
            let count_s = count.to_string();
            crate::i18n::fmt(&ui.img_count_many, &[("count", &count_s)])
        }
    }

    /// 返回底栏与侧边栏缓存命中率展示文案（侧边栏清晰可读，底栏采用极简紧凑写法）。
    ///
    /// 参数:
    /// - `pct`: 缓存命中百分比
    /// - `compact`: 是否启用底栏紧凑写法
    ///
    /// 返回:
    /// - 如 `缓存 93%` / `Cache 93%` 或紧凑 `缓93%` / `C93%`
    pub fn cache_hit_label(self, pct: u64, compact: bool) -> String {
        let ui = self.ui_messages();
        let pct_s = pct.to_string();
        let tmpl = if compact {
            &ui.cache_hit_compact
        } else {
            &ui.cache_hit_full
        };
        crate::i18n::fmt(tmpl, &[("pct", &pct_s)])
    }

    /// 返回连续读取组存在失败条目时的精简后缀（如 ` · 1 失败` / ` · 1 failed`）。
    ///
    /// 参数:
    /// - `failed_count`: 分组内读取失败的条目数
    ///
    /// 返回:
    /// - 格式化后的失败计数后缀
    pub fn read_group_failed_suffix(self, failed_count: usize) -> String {
        let count_s = failed_count.to_string();
        crate::i18n::fmt(&self.ui_messages().read_group_failed, &[("count", &count_s)])
    }

    /// 返回主对话顶部右侧「更多消息跳转」按钮文案（带用户消息条数或简洁触发标签）。
    ///
    /// 参数:
    /// - `count`: 当前会话用户消息总数
    /// - `compact`: 窄宽度时是否省略计数
    ///
    /// 返回:
    /// - 如 `更多 (4) ▾` / `more (4) ▾` 或紧凑 `更多 ▾` / `more ▾`
    pub fn top_more_label(self, count: usize, compact: bool) -> String {
        let ui = self.ui_messages();
        if compact || count <= 1 {
            ui.top_more_compact.clone()
        } else {
            let count_s = count.to_string();
            crate::i18n::fmt(&ui.top_more_count, &[("count", &count_s)])
        }
    }

    /// 返回顶部黏性用户消息条右侧的跳转提示文案。
    pub fn sticky_jump_hint(self) -> &'static str {
        self.ui_messages().sticky_jump.as_str()
    }

    /// 返回侧边栏默认未命名会话标题。
    pub fn sidebar_untitled_session(self) -> &'static str {
        self.ui_messages().sidebar_untitled.as_str()
    }

    /// 返回侧边栏 Worker 顶部协议与父会话元信息行。
    pub fn sidebar_worker_meta(self, acp: &str, parent_short: &str, closed: bool) -> String {
        let ui = self.ui_messages();
        let mut s = crate::i18n::fmt(
            &ui.sidebar_worker_meta,
            &[("acp", acp), ("parent", parent_short)],
        );
        if closed {
            s.push_str(&ui.sidebar_worker_closed);
        }
        s
    }

    /// 返回侧边栏「上下文」区块标题。
    pub fn sidebar_context_title(self) -> &'static str {
        self.ui_messages().sidebar_context.as_str()
    }

    /// 返回侧边栏「用量」区块标题。
    pub fn sidebar_usage_title(self) -> &'static str {
        self.ui_messages().sidebar_usage.as_str()
    }

    /// 返回侧边栏「子代理」区块标题（英文采用复数 `Subagents`）。
    pub fn sidebar_subagents_title(self) -> &'static str {
        self.ui_messages().sidebar_subagents.as_str()
    }

    /// 返回侧边栏可点击标题悬停时的轻量动作提示（透明模式下强化可交互感知）。
    pub fn sidebar_hover_action(self, kind: &str) -> &'static str {
        let ui = self.ui_messages();
        match kind {
            "status" => ui.sidebar_hover_status.as_str(),
            "jump" => ui.sidebar_hover_jump.as_str(),
            _ => "",
        }
    }

    /// 返回侧边栏用量输入/输出统计行（无前导缩进，适配统一 0 列对齐网格）。
    pub fn sidebar_usage_io(self, input: &str, output: &str) -> String {
        crate::i18n::fmt(
            &self.ui_messages().sidebar_usage_io,
            &[("input", input), ("output", output)],
        )
    }

    /// 返回侧边栏「最近会话」区块标题。
    pub fn sidebar_sessions_title(self) -> &'static str {
        self.ui_messages().sidebar_sessions.as_str()
    }

    /// 返回侧边栏通用 `+N 更多` 省略提示。
    pub fn sidebar_more_count(self, more: usize) -> String {
        let more_s = more.to_string();
        crate::i18n::fmt(&self.ui_messages().sidebar_more_count, &[("more", &more_s)])
    }

    /// 返回侧边栏会话/Worker 状态微标（运行、待审、报错、完成、未激活、空闲、空）。
    pub fn sidebar_badge_running(self, count: usize) -> String {
        let c = count.to_string();
        crate::i18n::fmt(&self.ui_messages().sidebar_badge_run, &[("count", &c)])
    }

    /// 返回侧边栏待审计数徽标。
    pub fn sidebar_badge_waiting(self, count: usize) -> String {
        let c = count.to_string();
        crate::i18n::fmt(&self.ui_messages().sidebar_badge_ask, &[("count", &c)])
    }

    /// 返回侧边栏报错计数徽标。
    pub fn sidebar_badge_error(self, count: usize) -> String {
        let c = count.to_string();
        crate::i18n::fmt(&self.ui_messages().sidebar_badge_err, &[("count", &c)])
    }

    /// 返回侧边栏完成计数徽标。
    pub fn sidebar_badge_done(self, count: usize) -> String {
        let c = count.to_string();
        crate::i18n::fmt(&self.ui_messages().sidebar_badge_done, &[("count", &c)])
    }

    /// 返回侧边栏会话或 Worker 行尾状态标签。
    pub fn sidebar_status_tag(self, kind: &str, elapsed: Option<&str>) -> String {
        let ui = self.ui_messages();
        match kind {
            "waiting" => ui.sidebar_tag_waiting.clone(),
            "running" => elapsed.unwrap_or(&ui.sidebar_tag_running).into(),
            "error_closed" => ui.sidebar_tag_err_closed.clone(),
            "error" => ui.sidebar_tag_err.clone(),
            "closed" => elapsed.unwrap_or(&ui.sidebar_tag_closed).into(),
            "done" => elapsed
                .map(|t| crate::i18n::fmt(&ui.sidebar_tag_done_elapsed, &[("elapsed", t)]))
                .unwrap_or_else(|| ui.sidebar_tag_done.clone()),
            "idle" => elapsed.unwrap_or(&ui.sidebar_tag_idle).into(),
            "inactive" => ui.sidebar_tag_inactive.clone(),
            "empty" => ui.sidebar_tag_empty.clone(),
            _ => String::new(),
        }
    }

    /// 返回侧边栏 Workers 超限省略提示。
    pub fn sidebar_more_workers(self, more: usize) -> String {
        let more_s = more.to_string();
        crate::i18n::fmt(
            &self.ui_messages().sidebar_more_workers,
            &[("more", &more_s)],
        )
    }

    /// 返回侧边栏纵向溢出时的滚轮浏览提示。
    pub fn sidebar_scroll_hint(self, above: usize, below: usize) -> String {
        let ui = self.ui_messages();
        let ab_s = above.to_string();
        let bl_s = below.to_string();
        match (above > 0, below > 0) {
            (true, true) => crate::i18n::fmt(
                &ui.sidebar_scroll_both,
                &[("above", &ab_s), ("below", &bl_s)],
            ),
            (false, true) => {
                crate::i18n::fmt(&ui.sidebar_scroll_below, &[("below", &bl_s)])
            }
            (true, false) => {
                crate::i18n::fmt(&ui.sidebar_scroll_above, &[("above", &ab_s)])
            }
            _ => String::new(),
        }
    }
}

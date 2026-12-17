//! 【模型选择】【目录合并】按 ACP 后端选项分组展示模型列表。

use crate::acp::ConfigOption;
use crate::i18n::t;
use crate::ui::overlay::{PickerItem, PickerKind, PickerState};

use super::App;

/// 【模型选择】【生成选项】根据后端选项返回按服务商/渠道分组的模型列表。
fn model_items(option: &ConfigOption) -> Vec<PickerItem> {
    let mut items = Vec::new();
    for choice in &option.options {
        let provider = choice
            .value
            .split_once('/')
            .map_or_else(|| choice.description.as_str(), |(id, _)| id);
        let label = if choice.name.is_empty() {
            &choice.value
        } else {
            &choice.name
        };
        items.push(PickerItem::simple(
            &choice.value,
            label,
            provider,
            choice.value == option.current_value,
        ));
    }
    // 1. 【模型选择】【解析渠道】完整标识保留中间渠道路径
    for item in &mut items {
        if let Some((_, model)) = item.id.split_once('/')
            && let Some((source, leaf)) = model.rsplit_once('/')
            && !source.is_empty()
            && !leaf.is_empty()
        {
            item.meta = source.to_owned();
            if item.label == model || item.label == item.id {
                item.label = leaf.to_owned();
            }
        }
    }
    // 2. 【模型选择】【排列分组】同一渠道保留原有顺序，外部后端的无前缀选项保持原位
    if items.iter().all(|i| i.id.contains('/')) {
        items.sort_by(|a, b| (&a.detail, &a.meta).cmp(&(&b.detail, &b.meta)));
    }
    items
}

impl App {
    /// 【模型选择】【打开列表】以标题 title 和后端选项 option 创建弹窗，无返回值。
    pub(super) fn open_model_picker(&mut self, title: &str, option: ConfigOption) {
        let items = model_items(&option);
        if items.is_empty() {
            self.toast(
                t(
                    self.tool_labels,
                    "当前 ACP 后端未提供可选模型",
                    "The current ACP backend did not expose any models",
                ),
                true,
            );
            return;
        }
        let selected = items.iter().position(|i| i.active).unwrap_or(0);
        let picker = PickerState::new(PickerKind::Model, title, items, selected);
        self.picker = Some(picker);
    }

    /// 【模型选择】【应用刷新】外部 ACP 模型列表直接来自后端配置选项，无需后台目录刷新。
    #[allow(dead_code)]
    pub(super) fn apply_model_refresh(&mut self, _key: String, _models: Option<Vec<serde_json::Value>>) {}

    /// 【模型选择】【切换模型】按模型键 id 直接下发 ACP 配置变更，返回是否已下发切换。
    pub(super) fn choose_model(&mut self, id: &str) -> bool {
        self.set_config_option("model", id);
        true
    }
}

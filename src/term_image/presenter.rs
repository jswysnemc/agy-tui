//! 同步帧终端图片提交器：挂接 `draw_frame` 的 DEC Mode 2026 原子帧，
//! 负责 Kitty/iTerm2/Sixel 图片放置、旧放置定向清理与硬件光标还原。

use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::sync::Arc;

use crossterm::{cursor, queue};
use ratatui::layout::Rect;

use super::encode::{EncodedGraphic, KITTY_DELETE_ALL_PLACEMENTS};
use super::probe::{ImageProtocol, detect_protocol};
use super::{ImagePlacement, encode_placement_cached};

#[derive(Debug, Clone)]
struct ActivePlacement {
    rect: Rect,
    content_hash: u64,
    crop_top_rows: u16,
    total_rows: u16,
    graphic: Arc<EncodedGraphic>,
}

/// 跨帧维护已呈现的终端图形放置，避免普通打字重传图片并在移动/消失/遮挡时定向清理。
#[derive(Default)]
pub struct TerminalImagePresenter {
    active: HashMap<String, ActivePlacement>,
    transmitted_kitty_ids: HashSet<u32>,
}

impl TerminalImagePresenter {
    /// 创建空白图形提交器。
    pub fn new() -> Self {
        Self::default()
    }

    /// 在 `terminal.draw(...)` 之后、`EndSynchronizedUpdate` 之前同步提交本帧图形放置。
    ///
    /// 参数:
    /// - `out`: 带缓冲的终端输出流
    /// - `placements`: 本帧所有未被遮挡且完整可见的高清图片放置列表
    /// - `cursor_pos`: 若本帧需要恢复硬件光标显示，传入 `(col, row)`
    ///
    /// 返回:
    /// - 写入终端成功返回 `Ok(())`
    pub fn present<W: Write>(
        &mut self,
        out: &mut W,
        placements: &[ImagePlacement],
        cursor_pos: Option<(u16, u16)>,
    ) -> io::Result<()> {
        let protocol = detect_protocol();
        if !protocol.uses_native_graphics() {
            if !self.active.is_empty() {
                self.active.clear();
            }
            return Ok(());
        }

        let mut next_keys: HashSet<&str> = HashSet::with_capacity(placements.len());
        for p in placements {
            next_keys.insert(p.slot_key.as_str());
        }

        let mut wrote_any = false;

        // 1. 清理本帧已消失、被弹窗遮挡或位置/尺寸发生变化的旧 Kitty 放置
        let stale_keys: Vec<String> = self
            .active
            .iter()
            .filter_map(|(k, prev)| {
                let unchanged = placements.iter().any(|cur| {
                    cur.slot_key == *k
                        && cur.rect == prev.rect
                        && cur.content_hash == prev.content_hash
                        && cur.crop_top_rows == prev.crop_top_rows
                        && cur.total_rows == prev.total_rows
                });
                (!unchanged || !next_keys.contains(k.as_str())).then(|| k.clone())
            })
            .collect();
        for key in stale_keys {
            if let Some(old) = self.active.remove(&key)
                && !old.graphic.cleanup.is_empty()
            {
                out.write_all(old.graphic.cleanup.as_bytes())?;
                wrote_any = true;
            }
        }

        // 2. 放置新增、位移或 iTerm2/Sixel 需要每帧补绘的图片（Kitty 未变放置跳过零重传）
        for p in placements {
            let already_active = self.active.get(&p.slot_key).is_some_and(|prev| {
                prev.rect == p.rect
                    && prev.content_hash == p.content_hash
                    && prev.crop_top_rows == p.crop_top_rows
                    && prev.total_rows == p.total_rows
            });
            if already_active && protocol == ImageProtocol::Kitty {
                continue;
            }
            let Some(graphic) = encode_placement_cached(p, protocol) else {
                continue;
            };
            if graphic.protocol == ImageProtocol::Kitty
                && let Some(tx) = &graphic.transmission
                && self.transmitted_kitty_ids.insert(graphic.image_id)
            {
                out.write_all(tx.as_bytes())?;
                wrote_any = true;
            }
            if !graphic.payload.is_empty() {
                queue!(out, cursor::MoveTo(p.rect.x, p.rect.y))?;
                out.write_all(graphic.payload.as_bytes())?;
                wrote_any = true;
            }
            self.active.insert(
                p.slot_key.clone(),
                ActivePlacement {
                    rect: p.rect,
                    content_hash: p.content_hash,
                    crop_top_rows: p.crop_top_rows,
                    total_rows: p.total_rows,
                    graphic,
                },
            );
        }

        // 3. 若本帧写入了图形放置指令，还原硬件光标回输入框位置，防止光标漂移到图片末尾
        if wrote_any && let Some((cx, cy)) = cursor_pos {
            queue!(out, cursor::MoveTo(cx, cy), cursor::Show)?;
        }

        Ok(())
    }

    /// 清除屏幕上全部 Kitty 图片放置并重置状态（用于外置编辑器暂停或退出程序）。
    pub fn clear_all<W: Write>(&mut self, out: &mut W) -> io::Result<()> {
        if detect_protocol() == ImageProtocol::Kitty && !self.active.is_empty() {
            out.write_all(KITTY_DELETE_ALL_PLACEMENTS.as_bytes())?;
        }
        self.active.clear();
        self.transmitted_kitty_ids.clear();
        Ok(())
    }
}

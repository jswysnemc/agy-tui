//! 终端图片多协议编码器：支持 Kitty Graphics（传输/放置分离 + 定向清理）、iTerm2、Sixel 与 ratatui 真彩半块。

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::Result;
use base64::Engine;
use image::{DynamicImage, ImageEncoder, Rgb, RgbImage};
use ratatui::style::{Color, Style};
use ratatui::text::Span;

use super::probe::ImageProtocol;

const KITTY_CHUNK_SIZE: usize = 4096;
const SIXEL_COLOR_STEPS: [u8; 6] = [0, 51, 102, 153, 204, 255];

/// 删除当前终端全部 Kitty 图片放置（保留或清理图库，用于退出或切换外置编辑器）。
pub const KITTY_DELETE_ALL_PLACEMENTS: &str = "\x1b_Ga=d,d=a,q=2\x1b\\";

/// 原生图形协议编码产物（传输载荷与轻量放置指令分离）。
#[derive(Debug, Clone)]
pub struct EncodedGraphic {
    pub protocol: ImageProtocol,
    pub image_id: u32,
    pub transmission: Option<String>,
    pub payload: String,
    pub cleanup: String,
}

/// 将 RGB 画布编码为指定原生图形协议载荷。
///
/// 参数:
/// - `canvas`: 目标像素画布
/// - `cols`: 声明占用的终端列数
/// - `rows`: 声明占用的终端行数
/// - `protocol`: 目标图形协议
///
/// 返回:
/// - 编码后的 `EncodedGraphic`
pub fn encode_native_graphic(
    canvas: &RgbImage,
    cols: usize,
    rows: usize,
    protocol: ImageProtocol,
) -> Result<EncodedGraphic> {
    let cols = cols.max(1);
    let rows = rows.max(1);
    match protocol {
        ImageProtocol::Kitty => {
            let png = encode_rgb_png(canvas)?;
            let image_id = kitty_image_id(&png);
            let placement_id = next_kitty_placement_id();
            let transmission = kitty_transmission_payload(image_id, &png);
            let payload = format!(
                "\x1b_Ga=p,q=2,C=1,i={image_id},p={placement_id},c={cols},r={rows}\x1b\\"
            );
            let cleanup = format!("\x1b_Ga=d,d=i,q=2,i={image_id},p={placement_id}\x1b\\");
            Ok(EncodedGraphic {
                protocol,
                image_id,
                transmission: Some(transmission),
                payload,
                cleanup,
            })
        }
        ImageProtocol::Iterm => {
            let png = encode_rgb_png(canvas)?;
            let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
            let payload = format!(
                "\x1b]1337;File=inline=1;width={cols};height={rows};preserveAspectRatio=1:{b64}\x07"
            );
            Ok(EncodedGraphic {
                protocol,
                image_id: 0,
                transmission: None,
                payload,
                cleanup: String::new(),
            })
        }
        ImageProtocol::Sixel => {
            let payload = encode_sixel_rgb(canvas);
            Ok(EncodedGraphic {
                protocol,
                image_id: 0,
                transmission: None,
                payload,
                cleanup: String::new(),
            })
        }
        ImageProtocol::Halfblock => Ok(EncodedGraphic {
            protocol,
            image_id: 0,
            transmission: None,
            payload: String::new(),
            cleanup: String::new(),
        }),
    }
}

/// 将任意 `DynamicImage` 转为适合原生图形显示的整格 RGB 画布（透明区域混合至底色）。
///
/// 参数:
/// - `img`: 已解码图片
/// - `cols`: 目标终端列数
/// - `rows`: 目标终端行数
/// - `cell_px`: 终端单元格像素 `(pw, ph)`
/// - `bg_rgb`: 透明混合底色
///
/// 返回:
/// - 与 `(cols * pw, rows * ph)` 精确对齐的 `RgbImage`
pub fn rasterize_inline_rgb(
    img: &DynamicImage,
    cols: usize,
    rows: usize,
    cell_px: (usize, usize),
    bg_rgb: [u8; 3],
) -> RgbImage {
    let target_w = (cols.saturating_mul(cell_px.0)).clamp(8, 1280) as u32;
    let target_h = (rows.saturating_mul(cell_px.1)).clamp(8, 960) as u32;
    let fitted = img.thumbnail(target_w, target_h).to_rgba8();
    let mut canvas = RgbImage::from_pixel(target_w, target_h, Rgb(bg_rgb));
    let left = (target_w.saturating_sub(fitted.width())) / 2;
    let top = (target_h.saturating_sub(fitted.height())) / 2;
    for (x, y, px) in fitted.enumerate_pixels() {
        let a = u32::from(px[3]);
        let inv = 255 - a;
        let blended = [
            ((u32::from(px[0]) * a + u32::from(bg_rgb[0]) * inv + 127) / 255) as u8,
            ((u32::from(px[1]) * a + u32::from(bg_rgb[1]) * inv + 127) / 255) as u8,
            ((u32::from(px[2]) * a + u32::from(bg_rgb[2]) * inv + 127) / 255) as u8,
        ];
        if left + x < target_w && top + y < target_h {
            canvas.put_pixel(left + x, top + y, Rgb(blended));
        }
    }
    canvas
}

/// 将图片渲染为 `ratatui` 原生真彩半块字符行（每格垂直承载 2 个像素，全终端通用零乱码）。
///
/// 参数:
/// - `img`: 已解码图片
/// - `cols`: 目标终端列数
/// - `rows`: 目标终端行数
/// - `bg_rgb`: 透明背景混合 RGB
///
/// 返回:
/// - 长度为 `rows` 的 `Span` 行集合，每行显示宽度严格等于 `cols`
pub fn encode_halfblock_rows(
    img: &DynamicImage,
    cols: usize,
    rows: usize,
    bg_rgb: [u8; 3],
) -> Vec<Vec<Span<'static>>> {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let px_h = rows * 2;
    let resized = img
        .resize_exact(
            cols as u32,
            px_h as u32,
            image::imageops::FilterType::Triangle,
        )
        .to_rgba8();
    let blend = |px: &image::Rgba<u8>| -> Color {
        let a = u32::from(px[3]);
        if a >= 250 {
            return Color::Rgb(px[0], px[1], px[2]);
        }
        let inv = 255 - a;
        Color::Rgb(
            ((u32::from(px[0]) * a + u32::from(bg_rgb[0]) * inv + 127) / 255) as u8,
            ((u32::from(px[1]) * a + u32::from(bg_rgb[1]) * inv + 127) / 255) as u8,
            ((u32::from(px[2]) * a + u32::from(bg_rgb[2]) * inv + 127) / 255) as u8,
        )
    };

    let mut out = Vec::with_capacity(rows);
    for row in 0..rows {
        let y_top = (row * 2) as u32;
        let y_bot = y_top + 1;
        let mut spans = Vec::with_capacity(cols);
        for x in 0..cols as u32 {
            let fg = blend(resized.get_pixel(x, y_top));
            let bg = blend(resized.get_pixel(x, y_bot));
            spans.push(Span::styled("▀", Style::new().fg(fg).bg(bg)));
        }
        out.push(spans);
    }
    out
}

fn encode_rgb_png(canvas: &RgbImage) -> Result<Vec<u8>> {
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png).write_image(
        canvas.as_raw(),
        canvas.width(),
        canvas.height(),
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(png)
}

fn kitty_transmission_payload(image_id: u32, png_bytes: &[u8]) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(png_bytes);
    let mut out = String::with_capacity(encoded.len() + 128);
    let mut chunks = encoded.as_bytes().chunks(KITTY_CHUNK_SIZE).peekable();
    if let Some(first) = chunks.next() {
        let more = usize::from(chunks.peek().is_some());
        out.push_str(&format!(
            "\x1b_Ga=t,t=d,f=100,q=2,i={image_id},m={more};{}\x1b\\",
            String::from_utf8_lossy(first)
        ));
    }
    while let Some(chunk) = chunks.next() {
        let more = usize::from(chunks.peek().is_some());
        out.push_str(&format!(
            "\x1b_Gm={more};{}\x1b\\",
            String::from_utf8_lossy(chunk)
        ));
    }
    out
}

fn kitty_image_id(bytes: &[u8]) -> u32 {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    let id = h.finish() as u32;
    if id == 0 { 1 } else { id }
}

fn next_kitty_placement_id() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    if id == 0 { 1 } else { id }
}

/// 精简 216 色 Sixel 编码器（支持 RLE 游程压缩，不带尾部换行，由布局层控制占位）。
fn encode_sixel_rgb(canvas: &RgbImage) -> String {
    let width = canvas.width() as usize;
    let height = canvas.height() as usize;
    let quant = |c: u8| -> usize { ((usize::from(c) * 5 + 127) / 255).min(5) };

    let mut palette_indices = Vec::with_capacity(width * height);
    let mut used = [false; 216];
    for px in canvas.pixels() {
        let idx = quant(px[0]) * 36 + quant(px[1]) * 6 + quant(px[2]);
        used[idx] = true;
        palette_indices.push(idx as u8);
    }

    let mut out = format!("\x1bPq\"1;1;{width};{height}");
    for (idx, is_used) in used.iter().enumerate() {
        if !is_used {
            continue;
        }
        let r = (u32::from(SIXEL_COLOR_STEPS[idx / 36]) * 100 + 127) / 255;
        let g = (u32::from(SIXEL_COLOR_STEPS[(idx / 6) % 6]) * 100 + 127) / 255;
        let b = (u32::from(SIXEL_COLOR_STEPS[idx % 6]) * 100 + 127) / 255;
        out.push_str(&format!("#{idx};2;{r};{g};{b}"));
    }

    for band_y in (0..height).step_by(6) {
        let mut band_colors = [false; 216];
        let band_h = (height - band_y).min(6);
        for dy in 0..band_h {
            let row_off = (band_y + dy) * width;
            for x in 0..width {
                band_colors[usize::from(palette_indices[row_off + x])] = true;
            }
        }
        let mut first_color = true;
        for (color_idx, active) in band_colors.iter().enumerate() {
            if !active {
                continue;
            }
            if !first_color {
                out.push('$');
            }
            first_color = false;
            out.push_str(&format!("#{color_idx}"));

            let mut run_ch: Option<char> = None;
            let mut run_len = 0usize;
            let flush = |dst: &mut String, ch: Option<char>, len: usize| {
                if let Some(c) = ch {
                    if len >= 4 {
                        dst.push_str(&format!("!{len}{c}"));
                    } else {
                        for _ in 0..len {
                            dst.push(c);
                        }
                    }
                }
            };
            for x in 0..width {
                let mut mask = 0u8;
                for dy in 0..band_h {
                    if usize::from(palette_indices[(band_y + dy) * width + x]) == color_idx {
                        mask |= 1 << dy;
                    }
                }
                let ch = char::from(b'?' + mask);
                if run_ch == Some(ch) {
                    run_len += 1;
                } else {
                    flush(&mut out, run_ch, run_len);
                    run_ch = Some(ch);
                    run_len = 1;
                }
            }
            flush(&mut out, run_ch, run_len);
        }
        if band_y + 6 < height {
            out.push('-');
        }
    }
    out.push_str("\x1b\\");
    out
}

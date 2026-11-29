//! 富媒体纯 Rust 渲染引擎：统一调度 LaTeX 数学公式、Mermaid 图表与 SVG 矢量图光栅化，
//! 提供进程内有界内存缓存、主题配色自适应以及点击打开原图用的临时 PNG 缓存。

pub mod math;
pub mod mermaid;
pub mod svg;

use std::collections::VecDeque;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use base64::Engine;
use ratatui::style::Color;

use crate::term_image::ImageSource;
use crate::theme;

const MEDIA_CACHE_MAX: usize = 96;
const DISK_CACHE_MAX: usize = 64;

/// 富媒体资产类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Math,
    InlineMath,
    TableMath,
    Mermaid,
    Svg,
}

impl MediaKind {
    /// 返回用于界面标签和缓存文件名的短标识。
    pub const fn label(self) -> &'static str {
        match self {
            Self::Math => "math",
            Self::InlineMath => "inline-math",
            Self::TableMath => "table-math",
            Self::Mermaid => "mermaid",
            Self::Svg => "svg",
        }
    }
}

/// 渲染完成并缓存的富媒体 PNG 产物。
#[derive(Debug, Clone)]
pub struct RenderedMedia {
    pub source: ImageSource,
    pub open_path: Option<String>,
    pub width_px: u32,
    pub height_px: u32,
}

/// 提取当前主题下用于公式与图表着色的前景/背景/强调 RGB 配色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct MediaThemeColors {
    pub fg: [u8; 3],
    pub math_fg: [u8; 3],
    pub bg: [u8; 3],
    pub surface: [u8; 3],
    pub accent: [u8; 3],
}

impl MediaThemeColors {
    /// 从当前生效的 `theme::palette()` 计算富媒体配色（自动兼容暗色、亮色与透明终端主题）。
    pub(crate) fn current() -> Self {
        let p = theme::palette();
        let to_rgb = |c: Color, fallback: [u8; 3]| match c {
            Color::Rgb(r, g, b) => [r, g, b],
            _ => fallback,
        };
        let bg = to_rgb(p.background, [24, 24, 37]);
        let luma = (u32::from(bg[0]) * 299 + u32::from(bg[1]) * 587 + u32::from(bg[2]) * 114) / 1000;
        let is_light = luma >= 145;
        let fg = to_rgb(p.text, if is_light { [36, 40, 56] } else { [220, 226, 244] });
        let math_fg = to_rgb(p.md_math, fg);
        let surface = to_rgb(
            p.surface,
            if is_light { [238, 240, 248] } else { [36, 39, 58] },
        );
        let accent = to_rgb(p.accent, [137, 180, 250]);
        Self {
            fg,
            math_fg,
            bg,
            surface,
            accent,
        }
    }

    /// 将 RGB 三元组格式化为 `#rrggbb` 十六进制颜色字符串。
    pub(crate) fn hex(rgb: [u8; 3]) -> String {
        format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
    }
}

/// 渲染指定类型的富媒体源码并返回缓存产物（支持公式、Mermaid 与 SVG）。
///
/// 参数:
/// - `kind`: 资产类型
/// - `source`: 原始文本源码
///
/// 返回:
/// - 渲染成功返回 `Some(Arc<RenderedMedia>)`，解析或光栅化失败返回 `None`（交由调用方回退源码）
pub fn render_cached(kind: MediaKind, source: &str) -> Option<Arc<RenderedMedia>> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return None;
    }
    let colors = MediaThemeColors::current();
    let mut hasher = DefaultHasher::new();
    kind.hash(&mut hasher);
    trimmed.hash(&mut hasher);
    // SVG 自带显式配色不随主题失效；公式与 Mermaid 随主题配色自动刷新
    if kind != MediaKind::Svg {
        colors.hash(&mut hasher);
    }
    let key = hasher.finish();

    static CACHE: OnceLock<Mutex<VecDeque<(u64, Option<Arc<RenderedMedia>>)>>> = OnceLock::new();
    let lock = CACHE.get_or_init(|| Mutex::new(VecDeque::new()));
    if let Ok(guard) = lock.lock()
        && let Some((_, cached)) = guard.iter().find(|(k, _)| *k == key)
    {
        return cached.clone();
    }

    // 1. 按资产类型执行纯 Rust 渲染管线生成 PNG 字节
    let png_bytes = match kind {
        MediaKind::Math => math::render_display_math_png(trimmed, colors).ok(),
        MediaKind::InlineMath => math::render_inline_math_png(trimmed, colors, false).ok(),
        MediaKind::TableMath => math::render_inline_math_png(trimmed, colors, true).ok(),
        MediaKind::Mermaid => mermaid::render_mermaid_png(trimmed, colors).ok(),
        MediaKind::Svg => svg::render_svg_markup_to_png(trimmed).ok(),
    };

    let built = png_bytes.and_then(|bytes| {
        let (width_px, height_px) = png_dimensions(&bytes)?;
        let disk_path = save_rendered_png(kind, key, &bytes);
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        let open_path = disk_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());
        Some(Arc::new(RenderedMedia {
            source: ImageSource::Base64 {
                mime_type: "image/png".to_string(),
                data: b64,
                path: disk_path,
            },
            open_path,
            width_px,
            height_px,
        }))
    });

    if let Ok(mut guard) = lock.lock() {
        while guard.len() >= MEDIA_CACHE_MAX {
            guard.pop_front();
        }
        guard.push_back((key, built.clone()));
    }
    built
}

/// 从 PNG 字节头快速解析宽高像素（避免二次完整解码）。
fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.into_dimensions().ok()
}

/// 将渲染后的高清 PNG 写入有界临时缓存目录，供用户点击后用系统看图器（`xdg-open`）查看原图。
fn save_rendered_png(kind: MediaKind, key: u64, bytes: &[u8]) -> Option<PathBuf> {
    let dir = std::env::temp_dir().join("agy-tui-rendered");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{}-{key:016x}.png", kind.label()));
    if !path.is_file() {
        std::fs::write(&path, bytes).ok()?;
        prune_disk_cache(&dir, DISK_CACHE_MAX);
    }
    Some(path)
}

fn prune_disk_cache(dir: &std::path::Path, max_keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            Some((
                meta.modified().unwrap_or(std::time::UNIX_EPOCH),
                e.path(),
            ))
        })
        .collect();
    if files.len() <= max_keep {
        return;
    }
    files.sort_by_key(|(mtime, _)| *mtime);
    let remove_count = files.len().saturating_sub(max_keep);
    for (_, path) in files.into_iter().take(remove_count) {
        let _ = std::fs::remove_file(path);
    }
}

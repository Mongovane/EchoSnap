use std::io::Cursor;

use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::{imageops::FilterType, DynamicImage, ImageFormat, Rgba, RgbaImage};
use xcap::Monitor;

use crate::{PlatformError, PlatformResult};

/// Metadata about a captured monitor snapshot kept in memory during snipping.
#[derive(Debug, Clone)]
pub struct CapturedFrame {
    pub monitor_id: u32,
    pub monitor_name: String,
    pub x: i32,
    pub y: i32,
    pub logical_width: u32,
    pub logical_height: u32,
    pub scale_factor: f32,
    pub target_hwnd: Option<isize>,
    pub image: RgbaImage,
}

/// Normalized `[0.0..=1.0]` crop selection reported by the snipping overlay.
/// Eliminates DPI rounding drift between WebView2 CSS pixels and physical pixels.
#[derive(Debug, Clone, Copy, serde::Deserialize, serde::Serialize)]
pub struct NormalizedRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Captures the monitor that currently contains the pointer (or primary fallback).
pub fn capture_active_monitor(target_hwnd: Option<isize>) -> PlatformResult<CapturedFrame> {
    let monitors = Monitor::all().map_err(|e| PlatformError::Capture(e.to_string()))?;
    if monitors.is_empty() {
        return Err(PlatformError::Capture("未检测到可用显示器".to_string()));
    }

    let cursor_point = crate::elevation::cursor_position();
    let chosen = cursor_point
        .and_then(|(cx, cy)| Monitor::from_point(cx, cy).ok())
        .or_else(|| monitors.iter().find(|m| m.is_primary().unwrap_or(false)).cloned())
        .unwrap_or_else(|| monitors[0].clone());

    let monitor_id = chosen.id().unwrap_or(0);
    let monitor_name = chosen.name().unwrap_or_else(|_| "显示器".to_string());
    let x = chosen.x().unwrap_or(0);
    let y = chosen.y().unwrap_or(0);
    let raw_w = chosen.width().unwrap_or(0);
    let raw_h = chosen.height().unwrap_or(0);
    let scale_factor = chosen.scale_factor().unwrap_or(1.0).max(0.5);

    let image = chosen
        .capture_image()
        .map_err(|e| PlatformError::Capture(e.to_string()))?;

    let (logical_width, logical_height) = if cfg!(target_os = "macos") {
        (raw_w, raw_h)
    } else if raw_w > 0 && raw_h > 0 {
        (raw_w, raw_h)
    } else {
        (
            ((image.width() as f32) / scale_factor).round() as u32,
            ((image.height() as f32) / scale_factor).round() as u32,
        )
    };

    Ok(CapturedFrame {
        monitor_id,
        monitor_name,
        x,
        y,
        logical_width,
        logical_height,
        scale_factor,
        target_hwnd,
        image,
    })
}

/// Crops an `RgbaImage` using normalized `[0.0..=1.0]` coordinates.
pub fn crop_normalized(image: &RgbaImage, rect: NormalizedRect) -> PlatformResult<RgbaImage> {
    let w = image.width() as f64;
    let h = image.height() as f64;
    let x0 = (rect.x.clamp(0.0, 1.0) * w).round() as u32;
    let y0 = (rect.y.clamp(0.0, 1.0) * h).round() as u32;
    let cw = (rect.width.clamp(0.0, 1.0) * w).round() as u32;
    let ch = (rect.height.clamp(0.0, 1.0) * h).round() as u32;

    if cw < 6 || ch < 6 {
        return Err(PlatformError::Capture("选区过小，请重新框选聊天区域".to_string()));
    }

    let x0 = x0.min(image.width().saturating_sub(1));
    let y0 = y0.min(image.height().saturating_sub(1));
    let cw = cw.min(image.width().saturating_sub(x0));
    let ch = ch.min(image.height().saturating_sub(y0));

    let cropped = image::imageops::crop_imm(image, x0, y0, cw, ch).to_image();
    Ok(cropped)
}

/// Downscales an image if either dimension exceeds `max_dim` (required by WinRT OcrEngine).
pub fn clamp_max_dimension(image: RgbaImage, max_dim: u32) -> RgbaImage {
    let (w, h) = image.dimensions();
    if max_dim == 0 || (w <= max_dim && h <= max_dim) {
        return image;
    }
    let ratio = (max_dim as f32 / w as f32).min(max_dim as f32 / h as f32);
    let nw = ((w as f32 * ratio).round() as u32).max(1);
    let nh = ((h as f32 * ratio).round() as u32).max(1);
    image::imageops::resize(&image, nw, nh, FilterType::Triangle)
}

/// Upscales tiny game-chat crops and adds a matched-brightness padding border
/// so WinRT `OcrEngine` recognizes single-line CJK chat text reliably.
pub fn enhance_for_ocr(image: RgbaImage, max_dim: u32) -> RgbaImage {
    let pad: u32 = 16;
    let inner_max = max_dim.saturating_sub(pad * 2).max(64);
    let (w, h) = image.dimensions();

    let scale = if h < 42 {
        3.0f32
    } else if h < 90 {
        2.0f32
    } else {
        1.0f32
    };

    let scaled = if scale > 1.0 && w > 0 && h > 0 {
        let clamped_scale = scale
            .min(inner_max as f32 / w as f32)
            .min(inner_max as f32 / h as f32)
            .max(1.0);
        if clamped_scale > 1.05 {
            let nw = ((w as f32 * clamped_scale).round() as u32).max(1);
            let nh = ((h as f32 * clamped_scale).round() as u32).max(1);
            image::imageops::resize(&image, nw, nh, FilterType::CatmullRom)
        } else {
            image
        }
    } else {
        clamp_max_dimension(image, inner_max)
    };

    // Sample average RGB from top/bottom border rows so padding matches chat background.
    let (sw, sh) = scaled.dimensions();
    let (mut r_sum, mut g_sum, mut b_sum, mut n) = (0u64, 0u64, 0u64, 0u64);
    let step = (sw / 16).max(1);
    let mut x = 0;
    while x < sw {
        for y in [0, sh.saturating_sub(1)] {
            let p = scaled.get_pixel(x, y);
            r_sum += p[0] as u64;
            g_sum += p[1] as u64;
            b_sum += p[2] as u64;
            n += 1;
        }
        x += step;
    }
    let fill = if n > 0 {
        Rgba([
            (r_sum / n) as u8,
            (g_sum / n) as u8,
            (b_sum / n) as u8,
            255,
        ])
    } else {
        Rgba([0, 0, 0, 255])
    };

    let mut padded = RgbaImage::from_pixel(sw + pad * 2, sh + pad * 2, fill);
    image::imageops::overlay(&mut padded, &scaled, pad as i64, pad as i64);
    padded
}

/// Detects near-pure-black frames, which commonly occur when capturing
/// Windows games running in Fullscreen Exclusive mode.
pub fn is_mostly_black(image: &RgbaImage) -> bool {
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        return true;
    }
    let step_x = (w / 32).max(1);
    let step_y = (h / 32).max(1);
    let mut total = 0usize;
    let mut dark = 0usize;
    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let p = image.get_pixel(x, y);
            total += 1;
            if p[0] < 4 && p[1] < 4 && p[2] < 4 {
                dark += 1;
            }
            x += step_x;
        }
        y += step_y;
    }
    total > 0 && (dark * 100 / total) >= 98
}

/// Encodes an `RgbaImage` as lossless PNG bytes in memory (for OCR).
pub fn encode_png(image: &RgbaImage) -> PlatformResult<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    image.write_to(&mut buf, ImageFormat::Png)?;
    Ok(buf.into_inner())
}

/// Encodes an `RgbaImage` as a compact JPEG `data:image/jpeg;base64,...` URI for fast overlay display.
/// Reduces 2K/4K IPC payload ~10x compared to lossless PNG while OCR still uses the raw RGBA frame.
pub fn encode_preview_data_url(image: &RgbaImage) -> PlatformResult<String> {
    let preview = clamp_max_dimension(image.clone(), 2560);
    let rgb = DynamicImage::ImageRgba8(preview).into_rgb8();
    let mut buf = Vec::with_capacity(256 * 1024);
    let mut encoder = JpegEncoder::new_with_quality(&mut buf, 82);
    encoder.encode_image(&rgb)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(buf);
    Ok(format!("data:image/jpeg;base64,{b64}"))
}

use std::path::Path;
use std::process::Command;

use crate::error::CoreResult;
use crate::preview::ImagePreview;

#[derive(Debug, Clone)]
pub struct PdfPreview {
    pub page_count: usize,
    pub current_page: usize,
    pub page_image: Option<ImagePreview>,
    pub fallback_text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct VideoPreview {
    pub duration_secs: f64,
    pub current_secs: f64,
    pub width: u32,
    pub height: u32,
    pub codec: String,
    pub frame: Option<ImagePreview>,
    pub info_note: Option<String>,
}

pub fn load_pdf_preview(path: &Path, requested_page: usize) -> CoreResult<PdfPreview> {
    let page_count = detect_pdf_page_count(path).unwrap_or(1).max(1);
    let current_page = requested_page.clamp(1, page_count);

    // 1. Prefer `pdftoppm` (Poppler) for crisp print-ready PNG page rasterization
    if let Some(img) = render_pdf_page_with_pdftoppm(path, current_page) {
        return Ok(PdfPreview {
            page_count,
            current_page,
            page_image: Some(img),
            fallback_text: None,
        });
    }

    // 2. Fallback to `mutool draw` (MuPDF)
    if let Some(img) = render_pdf_page_with_mutool(path, current_page) {
        return Ok(PdfPreview {
            page_count,
            current_page,
            page_image: Some(img),
            fallback_text: None,
        });
    }

    // 3. Fallback to `pdftotext` for text-only preview
    if let Ok(output) = Command::new("pdftotext")
        .args([
            "-f",
            &current_page.to_string(),
            "-l",
            &current_page.to_string(),
        ])
        .arg(path)
        .arg("-")
        .output()
        && output.status.success()
    {
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        return Ok(PdfPreview {
            page_count,
            current_page,
            page_image: None,
            fallback_text: Some(text),
        });
    }

    Ok(PdfPreview {
        page_count,
        current_page,
        page_image: None,
        fallback_text: Some(
            "Install `poppler` (`pdftoppm`) or `mupdf-tools` (`mutool`) for print-ready PDF page rendering."
                .to_string(),
        ),
    })
}

fn detect_pdf_page_count(path: &Path) -> Option<usize> {
    if let Ok(output) = Command::new("pdfinfo").arg(path).output()
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            if let Some(rest) = line.strip_prefix("Pages:")
                && let Ok(n) = rest.trim().parse::<usize>()
            {
                return Some(n);
            }
        }
    }

    // Lightweight pure-Rust heuristic: count `/Type /Page` markers (excluding `/Pages`)
    let bytes = std::fs::read(path).ok()?;
    let hay = String::from_utf8_lossy(&bytes);
    let count = hay
        .match_indices("/Type")
        .filter(|&(idx, _)| {
            let after = hay[idx + 5..].trim_start();
            after.starts_with("/Page") && !after.starts_with("/Pages")
        })
        .count();
    if count > 0 { Some(count) } else { Some(1) }
}

fn render_pdf_page_with_pdftoppm(path: &Path, page: usize) -> Option<ImagePreview> {
    let page_str = page.to_string();
    let output = Command::new("pdftoppm")
        .args([
            "-png",
            "-r",
            "130",
            "-f",
            &page_str,
            "-l",
            &page_str,
            "-singlefile",
        ])
        .arg(path)
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.is_empty() {
        return None;
    }
    decode_png_bytes(&output.stdout, "PDF")
}

fn render_pdf_page_with_mutool(path: &Path, page: usize) -> Option<ImagePreview> {
    let page_str = page.to_string();
    let output = Command::new("mutool")
        .args(["draw", "-F", "png", "-r", "130", "-o", "-"])
        .arg(path)
        .arg(&page_str)
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.is_empty() {
        return None;
    }
    decode_png_bytes(&output.stdout, "PDF")
}

pub fn load_video_preview(path: &Path, seek_secs: f64) -> CoreResult<VideoPreview> {
    let (duration_secs, width, height, codec) =
        probe_video_metadata(path).unwrap_or((0.0, 0, 0, "unknown".to_string()));

    let clamped_seek = if duration_secs > 0.0 {
        seek_secs.clamp(0.0, (duration_secs - 0.1).max(0.0))
    } else {
        seek_secs.max(0.0)
    };

    let seek_arg = format!("{clamped_seek:.2}");
    let frame = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-ss", &seek_arg, "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "scale='min(1280,iw)':-1",
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "-",
        ])
        .output()
        .ok()
        .filter(|o| o.status.success() && !o.stdout.is_empty())
        .and_then(|o| decode_png_bytes(&o.stdout, "VIDEO"));

    let info_note = if frame.is_none() {
        Some("Install `ffmpeg` to enable video frame preview and timeline scrubbing.".to_string())
    } else {
        None
    };

    Ok(VideoPreview {
        duration_secs,
        current_secs: clamped_seek,
        width,
        height,
        codec,
        frame,
        info_note,
    })
}

fn probe_video_metadata(path: &Path) -> Option<(f64, u32, u32, String)> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,codec_name:format=duration",
            "-of",
            "default=noprint_wrappers=1",
        ])
        .arg(path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut width = 0u32;
    let mut height = 0u32;
    let mut codec = "video".to_string();
    let mut duration = 0.0f64;

    for line in stdout.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "width" => width = v.trim().parse().unwrap_or(0),
                "height" => height = v.trim().parse().unwrap_or(0),
                "codec_name" => codec = v.trim().to_string(),
                "duration" => duration = v.trim().parse().unwrap_or(0.0),
                _ => {}
            }
        }
    }

    Some((duration, width, height, codec))
}

fn decode_png_bytes(bytes: &[u8], label: &str) -> Option<ImagePreview> {
    let img = image::load_from_memory(bytes).ok()?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(ImagePreview {
        width,
        height,
        rgba: rgba.into_raw(),
        format_label: label.to_string(),
    })
}

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::model::FileKind;

const MAGIC_READ_LEN: usize = 512;

/// Detect file kind using magic bytes first, refined by file extension.
pub fn detect_file_kind(path: &Path, is_dir: bool) -> FileKind {
    if is_dir {
        return FileKind::Directory;
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());

    let mut buf = [0u8; MAGIC_READ_LEN];
    let bytes_read = File::open(path)
        .and_then(|mut f| f.read(&mut buf))
        .unwrap_or(0);
    let header = &buf[..bytes_read];

    detect_from_bytes_and_ext(header, ext.as_deref())
}

pub fn detect_from_bytes_and_ext(header: &[u8], ext: Option<&str>) -> FileKind {
    // 1. Strong magic-byte signatures
    if header.starts_with(b"%PDF-") {
        return FileKind::Pdf;
    }
    if header.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
        || header.starts_with(&[0xFF, 0xD8, 0xFF])
        || header.starts_with(b"GIF87a")
        || header.starts_with(b"GIF89a")
        || (header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"WEBP")
    {
        return FileKind::Image;
    }

    // Video magic bytes (MP4/MOV ftyp, MKV/WebM EBML, AVI RIFF, Ogg)
    if (header.len() >= 12 && &header[4..8] == b"ftyp")
        || header.starts_with(&[0x1A, 0x45, 0xDF, 0xA3])
        || (header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"AVI ")
    {
        return FileKind::Video;
    }

    // ZIP container: could be DOCX, XLSX, ODT, ODS, or standard ZIP archive
    if header.starts_with(&[0x50, 0x4B, 0x03, 0x04])
        || header.starts_with(&[0x50, 0x4B, 0x05, 0x06])
        || header.starts_with(&[0x50, 0x4B, 0x07, 0x08])
    {
        return match ext {
            Some("docx" | "odt") => FileKind::Document,
            Some("xlsx" | "ods") => FileKind::Spreadsheet,
            _ => FileKind::Archive,
        };
    }

    // Legacy Microsoft OLE2 Compound File Binary (.doc, .xls)
    if header.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        return match ext {
            Some("xls") => FileKind::Spreadsheet,
            _ => FileKind::Document,
        };
    }

    // Other archive magic bytes: 7z, RAR, GZIP, BZIP2, XZ, ZSTD, TAR (ustar at 257)
    if header.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C])
        || header.starts_with(b"Rar!\x1A\x07")
        || header.starts_with(&[0x1F, 0x8B])
        || header.starts_with(b"BZh")
        || header.starts_with(&[0xFD, 0x37, 0x7A, 0x58, 0x5A, 0x00])
        || header.starts_with(&[0x28, 0xB5, 0x2F, 0xFD])
        || (header.len() >= 262 && &header[257..262] == b"ustar")
    {
        return FileKind::Archive;
    }

    // 2. Extension-based classification
    if let Some(ext) = ext {
        match ext {
            "md" | "markdown" | "mkd" => return FileKind::Markdown,
            "html" | "htm" | "xhtml" => return FileKind::Html,
            "pdf" => return FileKind::Pdf,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" => {
                return FileKind::Image;
            }
            "mp4" | "mkv" | "webm" | "avi" | "mov" | "ogv" | "m4v" => return FileKind::Video,
            "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "7z" | "rar" => {
                return FileKind::Archive;
            }
            "doc" | "docx" | "odt" | "rtf" => return FileKind::Document,
            "xls" | "xlsx" | "ods" | "csv" => return FileKind::Spreadsheet,
            "txt" | "rs" | "ts" | "js" | "json" | "toml" | "yaml" | "yml" | "xml" | "css" | "c"
            | "h" | "cpp" | "py" | "sh" | "ini" | "cfg" | "conf" | "log" | "spec" => {
                return FileKind::Text;
            }
            _ => {}
        }
    }

    // 3. Content heuristics for HTML / plain UTF-8 text
    if !header.is_empty()
        && !header.contains(&0)
        && let Ok(text) = std::str::from_utf8(header)
    {
        let trimmed = text.trim_start().to_ascii_lowercase();
        if trimmed.starts_with("<!doctype html") || trimmed.starts_with("<html") {
            return FileKind::Html;
        }
        return FileKind::Text;
    }

    if header.is_empty() {
        FileKind::Text
    } else {
        FileKind::Binary
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_pdf_by_magic_without_extension() {
        assert_eq!(
            detect_from_bytes_and_ext(b"%PDF-1.7\n", None),
            FileKind::Pdf
        );
    }

    #[test]
    fn detects_png_and_webp_by_magic() {
        assert_eq!(
            detect_from_bytes_and_ext(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A], None),
            FileKind::Image
        );
        assert_eq!(
            detect_from_bytes_and_ext(b"RIFF\x24\x00\x00\x00WEBP", None),
            FileKind::Image
        );
    }

    #[test]
    fn distinguishes_zip_docx_xlsx_odt_ods() {
        let zip_magic = &[0x50, 0x4B, 0x03, 0x04, 0x14, 0x00];
        assert_eq!(
            detect_from_bytes_and_ext(zip_magic, Some("zip")),
            FileKind::Archive
        );
        assert_eq!(
            detect_from_bytes_and_ext(zip_magic, Some("docx")),
            FileKind::Document
        );
        assert_eq!(
            detect_from_bytes_and_ext(zip_magic, Some("odt")),
            FileKind::Document
        );
        assert_eq!(
            detect_from_bytes_and_ext(zip_magic, Some("xlsx")),
            FileKind::Spreadsheet
        );
        assert_eq!(
            detect_from_bytes_and_ext(zip_magic, Some("ods")),
            FileKind::Spreadsheet
        );
    }

    #[test]
    fn detects_ole2_doc_and_xls() {
        let ole2 = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        assert_eq!(
            detect_from_bytes_and_ext(ole2, Some("doc")),
            FileKind::Document
        );
        assert_eq!(
            detect_from_bytes_and_ext(ole2, Some("xls")),
            FileKind::Spreadsheet
        );
    }

    #[test]
    fn detects_html_from_content() {
        assert_eq!(
            detect_from_bytes_and_ext(b"  <!DOCTYPE html><html><body>Hi</body></html>", None),
            FileKind::Html
        );
    }
}

use std::fs::File;
use std::io::Read;
use std::path::Path;

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::archive::{read_archive_entry_bytes, split_archive_path};
use crate::detect::detect_from_bytes_and_ext;
use crate::error::{CoreError, CoreResult};
use crate::media::{PdfPreview, VideoPreview, load_pdf_preview, load_video_preview};
use crate::model::FileKind;
use crate::office::{
    SheetData, load_docx_blocks, load_legacy_doc_blocks, load_odt_blocks,
    load_spreadsheet_from_bytes,
};

const MAX_TEXT_BYTES: usize = 1024 * 1024; // 1 MB
const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024; // 32 MB
const MAX_OFFICE_BYTES: usize = 32 * 1024 * 1024; // 32 MB
const MAX_HEX_BYTES: usize = 64 * 1024; // 64 KB

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocBlock {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(Vec<DocSpan>),
    CodeBlock {
        lang: Option<String>,
        code: String,
    },
    ListItem {
        ordered: bool,
        index: usize,
        spans: Vec<DocSpan>,
    },
    Quote(String),
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Rule,
}

#[derive(Debug, Clone)]
pub struct ImagePreview {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub format_label: String,
}

#[derive(Debug, Clone)]
pub enum PreviewContent {
    PlainText {
        text: String,
        truncated: bool,
    },
    Document {
        title: Option<String>,
        blocks: Vec<DocBlock>,
        raw_source: String,
    },
    Spreadsheet {
        sheets: Vec<SheetData>,
    },
    Image(ImagePreview),
    Pdf(PdfPreview),
    Video(VideoPreview),
    HexDump {
        dump: String,
        total_bytes: u64,
    },
    Unsupported {
        message: String,
    },
}

#[derive(Debug, Clone)]
pub struct PreviewData {
    pub path: String,
    pub file_name: String,
    pub kind: FileKind,
    pub size: u64,
    pub content: PreviewContent,
}

pub fn load_preview(path_str: &str) -> CoreResult<PreviewData> {
    let (bytes, total_size, file_name, ext) =
        if let Some((archive_path, internal_path)) = split_archive_path(path_str) {
            let fname = internal_path
                .rsplit('/')
                .next()
                .unwrap_or(&internal_path)
                .to_string();
            let ext = Path::new(&fname)
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase());
            let max_len = match ext.as_deref() {
                Some("png" | "jpg" | "jpeg" | "gif" | "webp") => MAX_IMAGE_BYTES,
                Some("doc" | "docx" | "odt" | "xls" | "xlsx" | "ods" | "csv") => MAX_OFFICE_BYTES,
                _ => MAX_TEXT_BYTES,
            };
            let (data, size) = read_archive_entry_bytes(&archive_path, &internal_path, max_len)?;
            (data, size, fname, ext)
        } else {
            let path = Path::new(path_str);
            if !path.exists() {
                return Err(CoreError::NotFound(path_str.to_string()));
            }
            if path.is_dir() {
                return Ok(PreviewData {
                    path: path_str.to_string(),
                    file_name: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path_str.to_string()),
                    kind: FileKind::Directory,
                    size: 0,
                    content: PreviewContent::Unsupported {
                        message: "Directory selected. Press Enter to open.".to_string(),
                    },
                });
            }
            let fname = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path_str.to_string());
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase());
            let meta = std::fs::metadata(path)?;
            let total_size = meta.len();

            // Peek magic header first so we know how much to read
            let mut f = File::open(path)?;
            let mut header = [0u8; 512];
            let n = f.read(&mut header)?;
            let kind_hint = detect_from_bytes_and_ext(&header[..n], ext.as_deref());

            let max_len = match kind_hint {
                FileKind::Image => MAX_IMAGE_BYTES,
                FileKind::Document | FileKind::Spreadsheet => MAX_OFFICE_BYTES,
                FileKind::Text | FileKind::Markdown | FileKind::Html => MAX_TEXT_BYTES,
                FileKind::Pdf | FileKind::Video => 512,
                _ => MAX_HEX_BYTES,
            };

            let mut data = Vec::with_capacity((total_size as usize).min(max_len));
            data.extend_from_slice(&header[..n]);
            if data.len() < max_len {
                let remaining = (max_len - data.len()) as u64;
                f.take(remaining).read_to_end(&mut data)?;
            }
            (data, total_size, fname, ext)
        };

    let header_len = bytes.len().min(512);
    let kind = detect_from_bytes_and_ext(&bytes[..header_len], ext.as_deref());

    let content = match kind {
        FileKind::Image => decode_image_preview(&bytes),
        FileKind::Markdown => {
            let raw = String::from_utf8_lossy(&bytes).into_owned();
            let blocks = parse_markdown_blocks(&raw);
            PreviewContent::Document {
                title: Some(file_name.clone()),
                blocks,
                raw_source: raw,
            }
        }
        FileKind::Html => {
            let raw = String::from_utf8_lossy(&bytes).into_owned();
            let (title, blocks) = parse_html_blocks(&raw);
            PreviewContent::Document {
                title: title.or_else(|| Some(file_name.clone())),
                blocks,
                raw_source: raw,
            }
        }
        FileKind::Text => {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            PreviewContent::PlainText {
                text,
                truncated: total_size > bytes.len() as u64,
            }
        }
        FileKind::Document => {
            let host_path = if split_archive_path(path_str).is_some() {
                None
            } else {
                Some(Path::new(path_str))
            };
            let blocks_res = match ext.as_deref() {
                Some("docx") => load_docx_blocks(&bytes),
                Some("odt") => load_odt_blocks(&bytes),
                _ => load_legacy_doc_blocks(host_path, &bytes),
            };
            match blocks_res {
                Ok(blocks) => PreviewContent::Document {
                    title: Some(file_name.clone()),
                    blocks,
                    raw_source: String::new(),
                },
                Err(e) => PreviewContent::Unsupported {
                    message: format!("Could not render document: {e}"),
                },
            }
        }
        FileKind::Spreadsheet => match load_spreadsheet_from_bytes(&bytes, ext.as_deref()) {
            Ok(sheets) => PreviewContent::Spreadsheet { sheets },
            Err(e) => PreviewContent::Unsupported {
                message: format!("Could not render spreadsheet: {e}"),
            },
        },
        FileKind::Pdf => {
            if split_archive_path(path_str).is_some() {
                PreviewContent::Unsupported {
                    message: "Extract PDF from archive with F5 to view rendered pages.".to_string(),
                }
            } else {
                match load_pdf_preview(Path::new(path_str), 1) {
                    Ok(pdf) => PreviewContent::Pdf(pdf),
                    Err(e) => PreviewContent::Unsupported {
                        message: format!("Could not render PDF: {e}"),
                    },
                }
            }
        }
        FileKind::Video => {
            if split_archive_path(path_str).is_some() {
                PreviewContent::Unsupported {
                    message: "Extract video from archive with F5 to preview frames.".to_string(),
                }
            } else {
                match load_video_preview(Path::new(path_str), 1.0) {
                    Ok(video) => PreviewContent::Video(video),
                    Err(e) => PreviewContent::Unsupported {
                        message: format!("Could not preview video: {e}"),
                    },
                }
            }
        }
        FileKind::Archive => PreviewContent::Unsupported {
            message: "Archive file. Press Enter to browse its contents natively.".to_string(),
        },
        FileKind::Binary | FileKind::Directory => PreviewContent::HexDump {
            dump: format_hex_dump(&bytes[..bytes.len().min(MAX_HEX_BYTES)]),
            total_bytes: total_size,
        },
    };

    Ok(PreviewData {
        path: path_str.to_string(),
        file_name,
        kind,
        size: total_size,
        content,
    })
}

fn decode_image_preview(bytes: &[u8]) -> PreviewContent {
    let fmt_label = image::guess_format(bytes)
        .map(|f| format!("{f:?}").to_uppercase())
        .unwrap_or_else(|_| "IMAGE".to_string());

    match image::load_from_memory(bytes) {
        Ok(img) => {
            let rgba = img.to_rgba8();
            let (width, height) = rgba.dimensions();
            PreviewContent::Image(ImagePreview {
                width,
                height,
                rgba: rgba.into_raw(),
                format_label: fmt_label,
            })
        }
        Err(e) => PreviewContent::Unsupported {
            message: format!("Could not decode image: {e}"),
        },
    }
}

pub fn parse_markdown_blocks(input: &str) -> Vec<DocBlock> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);

    let parser = Parser::new_ext(input, opts);
    let mut blocks = Vec::new();

    let mut cur_spans: Vec<DocSpan> = Vec::new();
    let mut bold = false;
    let mut italic = false;
    let mut in_heading: Option<u8> = None;
    let mut in_code_block: Option<(Option<String>, String)> = None;
    let mut in_quote = false;
    let mut quote_buf = String::new();
    let mut list_stack: Vec<(bool, usize)> = Vec::new();
    let mut in_list_item = false;

    // Table state
    let mut in_table = false;
    let mut in_table_head = false;
    let mut table_headers: Vec<String> = Vec::new();
    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Vec<String> = Vec::new();
    let mut cur_cell = String::new();

    for event in parser {
        match event {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    let lvl = match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        HeadingLevel::H4 => 4,
                        HeadingLevel::H5 => 5,
                        HeadingLevel::H6 => 6,
                    };
                    in_heading = Some(lvl);
                    cur_spans.clear();
                }
                Tag::Paragraph => {
                    if !in_list_item && !in_quote {
                        cur_spans.clear();
                    }
                }
                Tag::CodeBlock(kind) => {
                    let lang = match kind {
                        pulldown_cmark::CodeBlockKind::Fenced(l) if !l.is_empty() => {
                            Some(l.to_string())
                        }
                        _ => None,
                    };
                    in_code_block = Some((lang, String::new()));
                }
                Tag::BlockQuote(_) => {
                    in_quote = true;
                    quote_buf.clear();
                }
                Tag::List(start) => {
                    if let Some(first) = start {
                        list_stack.push((true, first as usize));
                    } else {
                        list_stack.push((false, 0));
                    }
                }
                Tag::Item => {
                    in_list_item = true;
                    cur_spans.clear();
                }
                Tag::Strong => bold = true,
                Tag::Emphasis => italic = true,
                Tag::Table(_) => {
                    in_table = true;
                    table_headers.clear();
                    table_rows.clear();
                }
                Tag::TableHead => {
                    in_table_head = true;
                    cur_row.clear();
                }
                Tag::TableRow => {
                    cur_row.clear();
                }
                Tag::TableCell => {
                    cur_cell.clear();
                }
                _ => {}
            },
            Event::End(tag_end) => match tag_end {
                TagEnd::Heading(_) => {
                    if let Some(level) = in_heading.take() {
                        let text: String = cur_spans.iter().map(|s| s.text.as_str()).collect();
                        blocks.push(DocBlock::Heading { level, text });
                        cur_spans.clear();
                    }
                }
                TagEnd::Paragraph => {
                    if !in_list_item && !in_quote && !cur_spans.is_empty() {
                        blocks.push(DocBlock::Paragraph(std::mem::take(&mut cur_spans)));
                    }
                }
                TagEnd::CodeBlock => {
                    if let Some((lang, code)) = in_code_block.take() {
                        blocks.push(DocBlock::CodeBlock { lang, code });
                    }
                }
                TagEnd::BlockQuote(_) => {
                    in_quote = false;
                    let trimmed = quote_buf.trim().to_string();
                    if !trimmed.is_empty() {
                        blocks.push(DocBlock::Quote(trimmed));
                    }
                    quote_buf.clear();
                }
                TagEnd::List(_) => {
                    list_stack.pop();
                }
                TagEnd::Item => {
                    in_list_item = false;
                    let (ordered, idx) = if let Some((ord, count)) = list_stack.last_mut() {
                        let current = *count;
                        if *ord {
                            *count += 1;
                        }
                        (*ord, current)
                    } else {
                        (false, 0)
                    };
                    if !cur_spans.is_empty() {
                        blocks.push(DocBlock::ListItem {
                            ordered,
                            index: idx,
                            spans: std::mem::take(&mut cur_spans),
                        });
                    }
                }
                TagEnd::Strong => bold = false,
                TagEnd::Emphasis => italic = false,
                TagEnd::TableCell => {
                    cur_row.push(cur_cell.trim().to_string());
                    cur_cell.clear();
                }
                TagEnd::TableHead => {
                    in_table_head = false;
                    table_headers = std::mem::take(&mut cur_row);
                }
                TagEnd::TableRow => {
                    if !in_table_head {
                        table_rows.push(std::mem::take(&mut cur_row));
                    }
                }
                TagEnd::Table => {
                    in_table = false;
                    blocks.push(DocBlock::Table {
                        headers: std::mem::take(&mut table_headers),
                        rows: std::mem::take(&mut table_rows),
                    });
                }
                _ => {}
            },
            Event::Text(t) => {
                if let Some((_, ref mut code)) = in_code_block {
                    code.push_str(&t);
                } else if in_table {
                    cur_cell.push_str(&t);
                } else if in_quote {
                    quote_buf.push_str(&t);
                } else {
                    cur_spans.push(DocSpan {
                        text: t.to_string(),
                        bold,
                        italic,
                        code: false,
                    });
                }
            }
            Event::Code(c) => {
                if in_table {
                    cur_cell.push_str(&c);
                } else if in_quote {
                    quote_buf.push_str(&c);
                } else {
                    cur_spans.push(DocSpan {
                        text: c.to_string(),
                        bold,
                        italic,
                        code: true,
                    });
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if in_quote {
                    quote_buf.push('\n');
                } else if !in_table {
                    cur_spans.push(DocSpan {
                        text: " ".to_string(),
                        bold: false,
                        italic: false,
                        code: false,
                    });
                }
            }
            Event::Rule => blocks.push(DocBlock::Rule),
            Event::TaskListMarker(checked) => {
                cur_spans.push(DocSpan {
                    text: if checked { "[x] " } else { "[ ] " }.to_string(),
                    bold: true,
                    italic: false,
                    code: true,
                });
            }
            _ => {}
        }
    }

    blocks
}

pub fn parse_html_blocks(input: &str) -> (Option<String>, Vec<DocBlock>) {
    let mut title: Option<String> = None;
    let mut blocks: Vec<DocBlock> = Vec::new();

    let mut skip_depth = 0usize;
    let mut in_title = false;
    let mut title_buf = String::new();
    let mut in_pre = false;
    let mut pre_buf = String::new();
    let mut heading_level: Option<u8> = None;
    let mut in_quote = false;
    let mut in_list_item = false;
    let mut ordered_list = false;
    let mut list_index = 1usize;
    let mut bold = false;
    let mut italic = false;
    let mut inline_code = false;
    let mut cur_spans: Vec<DocSpan> = Vec::new();

    // Table state
    let mut in_table = false;
    let mut in_header_row = false;
    let mut table_headers: Vec<String> = Vec::new();
    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Vec<String> = Vec::new();
    let mut cur_cell = String::new();

    let flush_text_block = |blocks: &mut Vec<DocBlock>,
                            cur_spans: &mut Vec<DocSpan>,
                            heading_level: &mut Option<u8>,
                            in_quote: bool,
                            in_list_item: bool,
                            ordered_list: bool,
                            list_index: &mut usize| {
        let non_empty = cur_spans.iter().any(|s| !s.text.trim().is_empty());
        if !non_empty {
            cur_spans.clear();
            return;
        }
        if let Some(level) = heading_level.take() {
            let text: String = cur_spans.iter().map(|s| s.text.as_str()).collect();
            blocks.push(DocBlock::Heading {
                level,
                text: text.trim().to_string(),
            });
            cur_spans.clear();
        } else if in_quote {
            let text: String = cur_spans.iter().map(|s| s.text.as_str()).collect();
            blocks.push(DocBlock::Quote(text.trim().to_string()));
            cur_spans.clear();
        } else if in_list_item {
            let idx = *list_index;
            if ordered_list {
                *list_index += 1;
            }
            blocks.push(DocBlock::ListItem {
                ordered: ordered_list,
                index: idx,
                spans: std::mem::take(cur_spans),
            });
        } else {
            blocks.push(DocBlock::Paragraph(std::mem::take(cur_spans)));
        }
    };

    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            // HTML comment <!-- ... -->
            if input[i..].starts_with("<!--") {
                if let Some(end) = input[i + 4..].find("-->") {
                    i += 4 + end + 3;
                    continue;
                }
                break;
            }
            if let Some(rel_end) = input[i + 1..].find('>') {
                let raw_tag = input[i + 1..i + 1 + rel_end].trim();
                i += rel_end + 2;

                let is_closing = raw_tag.starts_with('/');
                let tag_name = raw_tag
                    .trim_start_matches('/')
                    .split(|c: char| c.is_whitespace() || c == '/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();

                if matches!(tag_name.as_str(), "script" | "style" | "noscript") {
                    if is_closing {
                        skip_depth = skip_depth.saturating_sub(1);
                    } else if !raw_tag.ends_with('/') {
                        skip_depth += 1;
                    }
                    continue;
                }
                if skip_depth > 0 {
                    continue;
                }

                match tag_name.as_str() {
                    "title" => {
                        if is_closing {
                            in_title = false;
                            let t = title_buf.trim().to_string();
                            if !t.is_empty() {
                                title = Some(t);
                            }
                            title_buf.clear();
                        } else {
                            in_title = true;
                            title_buf.clear();
                        }
                    }
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        flush_text_block(
                            &mut blocks,
                            &mut cur_spans,
                            &mut heading_level,
                            in_quote,
                            in_list_item,
                            ordered_list,
                            &mut list_index,
                        );
                        if !is_closing {
                            heading_level = tag_name[1..].parse::<u8>().ok();
                        }
                    }
                    "p" | "div" | "section" | "article" | "header" | "footer" => {
                        flush_text_block(
                            &mut blocks,
                            &mut cur_spans,
                            &mut heading_level,
                            in_quote,
                            in_list_item,
                            ordered_list,
                            &mut list_index,
                        );
                    }
                    "br" => {
                        if in_pre {
                            pre_buf.push('\n');
                        } else {
                            cur_spans.push(DocSpan {
                                text: "\n".to_string(),
                                bold: false,
                                italic: false,
                                code: false,
                            });
                        }
                    }
                    "hr" => {
                        flush_text_block(
                            &mut blocks,
                            &mut cur_spans,
                            &mut heading_level,
                            in_quote,
                            in_list_item,
                            ordered_list,
                            &mut list_index,
                        );
                        blocks.push(DocBlock::Rule);
                    }
                    "blockquote" => {
                        flush_text_block(
                            &mut blocks,
                            &mut cur_spans,
                            &mut heading_level,
                            in_quote,
                            in_list_item,
                            ordered_list,
                            &mut list_index,
                        );
                        in_quote = !is_closing;
                    }
                    "ul" => {
                        flush_text_block(
                            &mut blocks,
                            &mut cur_spans,
                            &mut heading_level,
                            in_quote,
                            in_list_item,
                            ordered_list,
                            &mut list_index,
                        );
                        ordered_list = false;
                        if is_closing {
                            in_list_item = false;
                        }
                    }
                    "ol" => {
                        flush_text_block(
                            &mut blocks,
                            &mut cur_spans,
                            &mut heading_level,
                            in_quote,
                            in_list_item,
                            ordered_list,
                            &mut list_index,
                        );
                        ordered_list = !is_closing;
                        list_index = 1;
                        if is_closing {
                            in_list_item = false;
                        }
                    }
                    "li" => {
                        flush_text_block(
                            &mut blocks,
                            &mut cur_spans,
                            &mut heading_level,
                            in_quote,
                            in_list_item,
                            ordered_list,
                            &mut list_index,
                        );
                        in_list_item = !is_closing;
                    }
                    "pre" => {
                        if is_closing {
                            in_pre = false;
                            blocks.push(DocBlock::CodeBlock {
                                lang: None,
                                code: std::mem::take(&mut pre_buf),
                            });
                        } else {
                            flush_text_block(
                                &mut blocks,
                                &mut cur_spans,
                                &mut heading_level,
                                in_quote,
                                in_list_item,
                                ordered_list,
                                &mut list_index,
                            );
                            in_pre = true;
                            pre_buf.clear();
                        }
                    }
                    "strong" | "b" => bold = !is_closing,
                    "em" | "i" => italic = !is_closing,
                    "code" => inline_code = !is_closing,
                    "table" => {
                        flush_text_block(
                            &mut blocks,
                            &mut cur_spans,
                            &mut heading_level,
                            in_quote,
                            in_list_item,
                            ordered_list,
                            &mut list_index,
                        );
                        if is_closing {
                            in_table = false;
                            blocks.push(DocBlock::Table {
                                headers: std::mem::take(&mut table_headers),
                                rows: std::mem::take(&mut table_rows),
                            });
                        } else {
                            in_table = true;
                            table_headers.clear();
                            table_rows.clear();
                        }
                    }
                    "tr" => {
                        if is_closing && in_table {
                            if !cur_row.is_empty() {
                                if in_header_row && table_headers.is_empty() {
                                    table_headers = std::mem::take(&mut cur_row);
                                } else {
                                    table_rows.push(std::mem::take(&mut cur_row));
                                }
                            }
                            in_header_row = false;
                        } else if in_table {
                            cur_row.clear();
                            in_header_row = false;
                        }
                    }
                    "th" | "td" => {
                        if is_closing && in_table {
                            cur_row.push(cur_cell.trim().to_string());
                            cur_cell.clear();
                        } else if in_table {
                            if tag_name == "th" {
                                in_header_row = true;
                            }
                            cur_cell.clear();
                        }
                    }
                    _ => {}
                }
                continue;
            }
        }

        // Plain text until next '<'
        let next_lt = input[i..].find('<').map(|o| i + o).unwrap_or(bytes.len());
        let raw_text = &input[i..next_lt];
        i = next_lt;

        if skip_depth > 0 {
            continue;
        }
        let decoded = decode_html_entities(raw_text);
        if in_title {
            title_buf.push_str(&decoded);
        } else if in_pre {
            pre_buf.push_str(&decoded);
        } else if in_table {
            cur_cell.push_str(&collapse_whitespace(&decoded));
        } else {
            let collapsed = collapse_whitespace(&decoded);
            if !collapsed.is_empty() {
                cur_spans.push(DocSpan {
                    text: collapsed,
                    bold,
                    italic,
                    code: inline_code,
                });
            }
        }
    }

    flush_text_block(
        &mut blocks,
        &mut cur_spans,
        &mut heading_level,
        in_quote,
        in_list_item,
        ordered_list,
        &mut list_index,
    );

    (title, blocks)
}

fn collapse_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}

fn decode_html_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        if let Some(semi) = rest.find(';')
            && semi <= 10
        {
            let entity = &rest[1..semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &rest[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

pub fn format_hex_dump(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (row_idx, chunk) in bytes.chunks(16).enumerate() {
        let offset = row_idx * 16;
        out.push_str(&format!("{offset:08x}  "));
        for i in 0..16 {
            if let Some(b) = chunk.get(i) {
                out.push_str(&format!("{b:02x} "));
            } else {
                out.push_str("   ");
            }
            if i == 7 {
                out.push(' ');
            }
        }
        out.push_str(" |");
        for &b in chunk {
            let ch = if (0x20..=0x7E).contains(&b) {
                b as char
            } else {
                '.'
            };
            out.push(ch);
        }
        out.push_str("|\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_markdown_headings_lists_and_tables() {
        let md = "# Title\n\nHello **world** with `code`.\n\n- item one\n- item two\n\n| A | B |\n|---|---|\n| 1 | 2 |\n";
        let blocks = parse_markdown_blocks(md);
        assert!(matches!(
            blocks.first(),
            Some(DocBlock::Heading { level: 1, text }) if text == "Title"
        ));
        assert!(
            blocks
                .iter()
                .any(|b| matches!(b, DocBlock::ListItem { .. }))
        );
        assert!(blocks.iter().any(|b| matches!(
            b,
            DocBlock::Table { headers, rows } if headers == &["A", "B"] && rows.len() == 1
        )));
    }

    #[test]
    fn parses_html_and_strips_scripts() {
        let html = "<!doctype html><html><head><title>Doc &amp; Print</title><style>body{color:red}</style></head><body><h1>Header</h1><script>alert(1)</script><p>Hello <b>Rust</b>!</p></body></html>";
        let (title, blocks) = parse_html_blocks(html);
        assert_eq!(title.as_deref(), Some("Doc & Print"));
        assert!(matches!(
            blocks.first(),
            Some(DocBlock::Heading { level: 1, text }) if text == "Header"
        ));
        assert!(!format!("{blocks:?}").contains("alert(1)"));
        assert!(!format!("{blocks:?}").contains("color:red"));
    }

    #[test]
    fn formats_hex_dump_cleanly() {
        let dump = format_hex_dump(b"FileRift\x00\xff");
        assert!(dump.starts_with("00000000  46 69 6c 65"));
        assert!(dump.contains("|FileRift..|"));
    }
}

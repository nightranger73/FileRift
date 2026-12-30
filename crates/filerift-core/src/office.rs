use std::io::{Cursor, Read};
use std::path::Path;
use std::process::Command;

use calamine::{Reader, open_workbook_auto_from_rs};
use quick_xml::Reader as XmlReader;
use quick_xml::events::Event as XmlEvent;

use crate::error::{CoreError, CoreResult};
use crate::preview::{DocBlock, DocSpan};

const MAX_PREVIEW_ROWS: usize = 500;
const MAX_PREVIEW_COLS: usize = 64;

#[derive(Debug, Clone)]
pub struct SheetData {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    pub total_rows: usize,
    pub total_cols: usize,
}

pub fn load_spreadsheet_from_bytes(bytes: &[u8], ext: Option<&str>) -> CoreResult<Vec<SheetData>> {
    if matches!(ext, Some("csv")) {
        let text = String::from_utf8_lossy(bytes);
        return Ok(vec![parse_csv_sheet(&text)]);
    }

    let mut workbook = open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|e| CoreError::Archive(format!("Spreadsheet error: {e}")))?;

    let sheet_names = workbook.sheet_names().to_vec();
    let mut sheets = Vec::with_capacity(sheet_names.len());

    for name in sheet_names {
        if let Ok(range) = workbook.worksheet_range(&name) {
            let (total_rows, total_cols) = range.get_size();
            let mut rows = Vec::with_capacity(total_rows.min(MAX_PREVIEW_ROWS));
            for row in range.rows().take(MAX_PREVIEW_ROWS) {
                let cells: Vec<String> = row
                    .iter()
                    .take(MAX_PREVIEW_COLS)
                    .map(|c| c.to_string())
                    .collect();
                rows.push(cells);
            }
            sheets.push(SheetData {
                name,
                rows,
                total_rows,
                total_cols,
            });
        }
    }

    if sheets.is_empty() {
        sheets.push(SheetData {
            name: "Sheet1".to_string(),
            rows: Vec::new(),
            total_rows: 0,
            total_cols: 0,
        });
    }

    Ok(sheets)
}

fn parse_csv_sheet(text: &str) -> SheetData {
    let mut rows = Vec::new();
    let mut total_rows = 0usize;
    let mut total_cols = 0usize;

    for line in text.lines() {
        total_rows += 1;
        if rows.len() >= MAX_PREVIEW_ROWS {
            continue;
        }
        let cells = split_csv_line(line);
        total_cols = total_cols.max(cells.len());
        rows.push(cells.into_iter().take(MAX_PREVIEW_COLS).collect());
    }

    SheetData {
        name: "CSV".to_string(),
        rows,
        total_rows,
        total_cols,
    }
}

fn split_csv_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => {
                out.push(std::mem::take(&mut cur));
            }
            _ => cur.push(ch),
        }
    }
    out.push(cur);
    out
}

pub fn load_docx_blocks(bytes: &[u8]) -> CoreResult<Vec<DocBlock>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| CoreError::Archive(format!("DOCX error: {e}")))?;
    let mut doc_xml = String::new();
    zip.by_name("word/document.xml")
        .map_err(|e| CoreError::Archive(format!("Missing word/document.xml: {e}")))?
        .read_to_string(&mut doc_xml)?;
    Ok(parse_docx_xml(&doc_xml))
}

pub fn parse_docx_xml(xml: &str) -> Vec<DocBlock> {
    let mut reader = XmlReader::from_str(xml);
    reader.config_mut().trim_text(false);

    let mut blocks = Vec::new();
    let mut in_paragraph = false;
    let mut heading_level: Option<u8> = None;
    let mut bold = false;
    let mut italic = false;
    let mut in_text = false;
    let mut cur_spans: Vec<DocSpan> = Vec::new();

    // Table state
    let mut in_table = false;
    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Vec<String> = Vec::new();
    let mut in_cell = false;
    let mut cur_cell = String::new();

    loop {
        match reader.read_event() {
            Ok(XmlEvent::Start(e)) => {
                let qname = e.name();
                let name = local_name(qname.as_ref());
                match name {
                    "tbl" => {
                        in_table = true;
                        table_rows.clear();
                    }
                    "tr" if in_table => cur_row.clear(),
                    "tc" if in_table => {
                        in_cell = true;
                        cur_cell.clear();
                    }
                    "p" => {
                        in_paragraph = true;
                        heading_level = None;
                        cur_spans.clear();
                    }
                    "r" => {
                        bold = false;
                        italic = false;
                    }
                    "pStyle" => {
                        for attr in e.attributes().flatten() {
                            if local_name(attr.key.as_ref()) == "val"
                                && let Ok(val) = attr.unescape_value()
                            {
                                heading_level = parse_heading_style(&val);
                            }
                        }
                    }
                    "b" => bold = true,
                    "i" => italic = true,
                    "t" => in_text = true,
                    _ => {}
                }
            }
            Ok(XmlEvent::Empty(e)) => {
                let qname = e.name();
                let name = local_name(qname.as_ref());
                match name {
                    "pStyle" => {
                        for attr in e.attributes().flatten() {
                            if local_name(attr.key.as_ref()) == "val"
                                && let Ok(val) = attr.unescape_value()
                            {
                                heading_level = parse_heading_style(&val);
                            }
                        }
                    }
                    "b" => bold = true,
                    "i" => italic = true,
                    "br" if in_paragraph => {
                        if in_cell {
                            cur_cell.push('\n');
                        } else {
                            cur_spans.push(DocSpan {
                                text: "\n".to_string(),
                                bold: false,
                                italic: false,
                                code: false,
                            });
                        }
                    }
                    "tab" if in_paragraph => {
                        if in_cell {
                            cur_cell.push(' ');
                        } else {
                            cur_spans.push(DocSpan {
                                text: "    ".to_string(),
                                bold: false,
                                italic: false,
                                code: false,
                            });
                        }
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::Text(t)) => {
                if in_text && let Ok(decoded) = t.unescape() {
                    if in_cell {
                        cur_cell.push_str(&decoded);
                    } else if in_paragraph {
                        cur_spans.push(DocSpan {
                            text: decoded.into_owned(),
                            bold,
                            italic,
                            code: false,
                        });
                    }
                }
            }
            Ok(XmlEvent::End(e)) => {
                let qname = e.name();
                let name = local_name(qname.as_ref());
                match name {
                    "t" => in_text = false,
                    "p" => {
                        in_paragraph = false;
                        if in_cell {
                            if !cur_cell.is_empty() && !cur_cell.ends_with('\n') {
                                cur_cell.push(' ');
                            }
                        } else if cur_spans.iter().any(|s| !s.text.trim().is_empty()) {
                            if let Some(level) = heading_level.take() {
                                let text: String =
                                    cur_spans.iter().map(|s| s.text.as_str()).collect();
                                blocks.push(DocBlock::Heading {
                                    level,
                                    text: text.trim().to_string(),
                                });
                                cur_spans.clear();
                            } else {
                                blocks.push(DocBlock::Paragraph(std::mem::take(&mut cur_spans)));
                            }
                        } else {
                            cur_spans.clear();
                        }
                    }
                    "tc" if in_table => {
                        in_cell = false;
                        cur_row.push(cur_cell.trim().to_string());
                        cur_cell.clear();
                    }
                    "tr" if in_table => {
                        if !cur_row.is_empty() {
                            table_rows.push(std::mem::take(&mut cur_row));
                        }
                    }
                    "tbl" => {
                        in_table = false;
                        if !table_rows.is_empty() {
                            let headers = table_rows.remove(0);
                            blocks.push(DocBlock::Table {
                                headers,
                                rows: std::mem::take(&mut table_rows),
                            });
                        }
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::Eof) | Err(_) => break,
            _ => {}
        }
    }

    blocks
}

pub fn load_odt_blocks(bytes: &[u8]) -> CoreResult<Vec<DocBlock>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| CoreError::Archive(format!("ODT error: {e}")))?;
    let mut content_xml = String::new();
    zip.by_name("content.xml")
        .map_err(|e| CoreError::Archive(format!("Missing content.xml: {e}")))?
        .read_to_string(&mut content_xml)?;
    Ok(parse_odt_xml(&content_xml))
}

pub fn parse_odt_xml(xml: &str) -> Vec<DocBlock> {
    let mut reader = XmlReader::from_str(xml);
    reader.config_mut().trim_text(false);

    let mut blocks = Vec::new();
    let mut heading_level: Option<u8> = None;
    let mut in_text_block = false;
    let mut in_list_item = false;
    let mut cur_text = String::new();

    // Table state
    let mut in_table = false;
    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Vec<String> = Vec::new();
    let mut in_cell = false;
    let mut cur_cell = String::new();

    loop {
        match reader.read_event() {
            Ok(XmlEvent::Start(e)) => {
                let qname = e.name();
                let name = local_name(qname.as_ref());
                match name {
                    "table" => {
                        in_table = true;
                        table_rows.clear();
                    }
                    "table-row" if in_table => cur_row.clear(),
                    "table-cell" if in_table => {
                        in_cell = true;
                        cur_cell.clear();
                    }
                    "list-item" => in_list_item = true,
                    "h" => {
                        in_text_block = true;
                        cur_text.clear();
                        let mut lvl = 1u8;
                        for attr in e.attributes().flatten() {
                            if local_name(attr.key.as_ref()) == "outline-level"
                                && let Ok(v) = attr.unescape_value()
                                && let Ok(n) = v.parse::<u8>()
                            {
                                lvl = n.clamp(1, 6);
                            }
                        }
                        heading_level = Some(lvl);
                    }
                    "p" => {
                        in_text_block = true;
                        heading_level = None;
                        cur_text.clear();
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::Empty(e)) => {
                let qname = e.name();
                let name = local_name(qname.as_ref());
                if name == "s" && in_text_block {
                    if in_cell {
                        cur_cell.push(' ');
                    } else {
                        cur_text.push(' ');
                    }
                } else if name == "tab" && in_text_block {
                    if in_cell {
                        cur_cell.push(' ');
                    } else {
                        cur_text.push_str("    ");
                    }
                } else if name == "line-break" && in_text_block {
                    if in_cell {
                        cur_cell.push('\n');
                    } else {
                        cur_text.push('\n');
                    }
                }
            }
            Ok(XmlEvent::Text(t)) => {
                if in_text_block && let Ok(decoded) = t.unescape() {
                    if in_cell {
                        cur_cell.push_str(&decoded);
                    } else {
                        cur_text.push_str(&decoded);
                    }
                }
            }
            Ok(XmlEvent::End(e)) => {
                let qname = e.name();
                let name = local_name(qname.as_ref());
                match name {
                    "list-item" => in_list_item = false,
                    "h" | "p" => {
                        in_text_block = false;
                        if in_cell {
                            if !cur_cell.is_empty() && !cur_cell.ends_with('\n') {
                                cur_cell.push(' ');
                            }
                        } else {
                            let trimmed = cur_text.trim().to_string();
                            if !trimmed.is_empty() {
                                if let Some(level) = heading_level.take() {
                                    blocks.push(DocBlock::Heading {
                                        level,
                                        text: trimmed,
                                    });
                                } else if in_list_item {
                                    blocks.push(DocBlock::ListItem {
                                        ordered: false,
                                        index: 0,
                                        spans: vec![DocSpan {
                                            text: trimmed,
                                            bold: false,
                                            italic: false,
                                            code: false,
                                        }],
                                    });
                                } else {
                                    blocks.push(DocBlock::Paragraph(vec![DocSpan {
                                        text: trimmed,
                                        bold: false,
                                        italic: false,
                                        code: false,
                                    }]));
                                }
                            }
                        }
                        cur_text.clear();
                    }
                    "table-cell" if in_table => {
                        in_cell = false;
                        cur_row.push(cur_cell.trim().to_string());
                        cur_cell.clear();
                    }
                    "table-row" if in_table => {
                        if !cur_row.is_empty() {
                            table_rows.push(std::mem::take(&mut cur_row));
                        }
                    }
                    "table" => {
                        in_table = false;
                        if !table_rows.is_empty() {
                            let headers = table_rows.remove(0);
                            blocks.push(DocBlock::Table {
                                headers,
                                rows: std::mem::take(&mut table_rows),
                            });
                        }
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::Eof) | Err(_) => break,
            _ => {}
        }
    }

    blocks
}

pub fn load_legacy_doc_blocks(path: Option<&Path>, bytes: &[u8]) -> CoreResult<Vec<DocBlock>> {
    // 1. Optional high-fidelity fallback via `antiword` or `catdoc` when available on host
    if let Some(p) = path {
        for tool in ["antiword", "catdoc"] {
            if let Ok(output) = Command::new(tool).arg(p).output()
                && output.status.success()
            {
                let text = String::from_utf8_lossy(&output.stdout);
                let blocks = text_to_paragraphs(&text);
                if !blocks.is_empty() {
                    return Ok(blocks);
                }
            }
        }
    }

    // 2. Pure-Rust OLE2/CFB stream extraction from `WordDocument`
    let mut comp = cfb::CompoundFile::open(Cursor::new(bytes))
        .map_err(|e| CoreError::Archive(format!("Legacy .doc OLE2 error: {e}")))?;

    let mut stream_bytes = Vec::new();
    if let Ok(mut stream) = comp.open_stream("WordDocument") {
        let _ = stream.read_to_end(&mut stream_bytes);
    }

    let extracted = extract_printable_runs(&stream_bytes);
    let blocks = text_to_paragraphs(&extracted);
    if blocks.is_empty() {
        Ok(vec![DocBlock::Paragraph(vec![DocSpan {
            text: "Legacy .doc binary detected. Install `antiword` or `catdoc` for enhanced formatting.".to_string(),
            bold: false,
            italic: true,
            code: false,
        }])])
    } else {
        Ok(blocks)
    }
}

fn text_to_paragraphs(text: &str) -> Vec<DocBlock> {
    text.split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            DocBlock::Paragraph(vec![DocSpan {
                text: line.to_string(),
                bold: false,
                italic: false,
                code: false,
            }])
        })
        .collect()
}

fn extract_printable_runs(bytes: &[u8]) -> String {
    // Extract readable ASCII/Latin-1 runs >= 12 chars from OLE2 WordDocument binary stream
    let mut out = String::new();
    let mut run = String::new();
    for &b in bytes {
        if (0x20..=0x7E).contains(&b) || b == b'\t' {
            run.push(b as char);
        } else if b == b'\r' || b == b'\n' {
            if run.trim().len() >= 12 {
                out.push_str(run.trim());
                out.push('\n');
            }
            run.clear();
        } else {
            if run.trim().len() >= 20 {
                out.push_str(run.trim());
                out.push('\n');
            }
            run.clear();
        }
    }
    if run.trim().len() >= 12 {
        out.push_str(run.trim());
    }
    out
}

fn local_name(full: &[u8]) -> &str {
    let s = std::str::from_utf8(full).unwrap_or("");
    s.rsplit(':').next().unwrap_or(s)
}

fn parse_heading_style(val: &str) -> Option<u8> {
    let lower = val.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("heading") {
        let digits: String = rest.chars().filter(|c| c.is_ascii_digit()).collect();
        return digits.parse::<u8>().ok().map(|n| n.clamp(1, 6));
    }
    if lower == "title" {
        return Some(1);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_docx_xml_headings_paragraphs_and_tables() {
        let xml = r#"
        <w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
          <w:body>
            <w:p>
              <w:pPr><w:pStyle w:val="Heading1"/></w:pPr>
              <w:r><w:t>Report Title</w:t></w:r>
            </w:p>
            <w:p>
              <w:r><w:t>Hello </w:t></w:r>
              <w:r><w:rPr><w:b/></w:rPr><w:t>DOCX</w:t></w:r>
            </w:p>
            <w:tbl>
              <w:tr><w:tc><w:p><w:r><w:t>Col A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Col B</w:t></w:r></w:p></w:tc></w:tr>
              <w:tr><w:tc><w:p><w:r><w:t>10</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>20</w:t></w:r></w:p></w:tc></w:tr>
            </w:tbl>
          </w:body>
        </w:document>"#;

        let blocks = parse_docx_xml(xml);
        assert!(matches!(
            blocks.first(),
            Some(DocBlock::Heading { level: 1, text }) if text == "Report Title"
        ));
        assert!(blocks.iter().any(|b| matches!(b, DocBlock::Paragraph(_))));
        assert!(blocks.iter().any(|b| matches!(
            b,
            DocBlock::Table { headers, rows } if headers == &["Col A", "Col B"] && rows.len() == 1
        )));
    }

    #[test]
    fn parses_odt_xml_headings_and_lists() {
        let xml = r#"
        <office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
                                 xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
          <office:body><office:text>
            <text:h text:outline-level="2">Section Two</text:h>
            <text:p>Paragraph body.</text:p>
            <text:list><text:list-item><text:p>Bullet item</text:p></text:list-item></text:list>
          </office:text></office:body>
        </office:document-content>"#;

        let blocks = parse_odt_xml(xml);
        assert!(matches!(
            blocks.first(),
            Some(DocBlock::Heading { level: 2, text }) if text == "Section Two"
        ));
        assert!(
            blocks
                .iter()
                .any(|b| matches!(b, DocBlock::ListItem { .. }))
        );
    }

    #[test]
    fn parses_csv_with_quoted_commas() {
        let csv = "Name,Notes\n\"Smith, Alice\",Active\nBob,Pending\n";
        let sheet = parse_csv_sheet(csv);
        assert_eq!(sheet.total_rows, 3);
        assert_eq!(sheet.rows[1][0], "Smith, Alice");
        assert_eq!(sheet.rows[1][1], "Active");
    }
}

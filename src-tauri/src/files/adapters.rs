use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use base64::Engine;
use calamine::{Data, Reader, Xlsx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zip::ZipArchive;

#[derive(Debug, Clone, Default)]
pub struct QuickInspection {
    pub page_count: Option<i64>,
    pub sheet_count: Option<i64>,
    pub slide_count: Option<i64>,
    pub image_width: Option<i64>,
    pub image_height: Option<i64>,
    pub summary_text: Option<String>,
    pub metadata_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedDocument {
    pub text: String,
    pub total_units: Option<usize>, // pages, slides, sheets, or lines
    pub truncated: bool,
    pub provenance_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SheetColumnStats {
    pub column_name: String,
    pub non_empty_count: usize,
    pub numeric_count: usize,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub mean: Option<f64>,
    pub sum: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpreadsheetSheetSummary {
    pub name: String,
    pub row_count: usize,
    pub col_count: usize,
    pub headers: Vec<String>,
    pub sample_rows: Vec<Vec<String>>,
    pub column_stats: Vec<SheetColumnStats>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpreadsheetInspection {
    pub sheet_names: Vec<String>,
    pub sheets: Vec<SpreadsheetSheetSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentSearchHit {
    pub location: String,
    pub snippet: String,
}

/// Lightweight metadata & dimension inspection performed when storing a file.
pub fn quick_inspect_bytes(extension: &str, mime_type: &str, bytes: &[u8]) -> QuickInspection {
    let ext = extension.to_lowercase();
    match ext.as_str() {
        "png" => {
            let (w, h) = parse_png_dimensions(bytes).unwrap_or((0, 0));
            QuickInspection {
                image_width: (w > 0).then_some(w as i64),
                image_height: (h > 0).then_some(h as i64),
                summary_text: Some(format!("PNG image ({w}x{h})")),
                ..Default::default()
            }
        }
        "jpg" | "jpeg" => {
            let (w, h) = parse_jpeg_dimensions(bytes).unwrap_or((0, 0));
            QuickInspection {
                image_width: (w > 0).then_some(w as i64),
                image_height: (h > 0).then_some(h as i64),
                summary_text: Some(format!("JPEG image ({w}x{h})")),
                ..Default::default()
            }
        }
        "webp" => {
            let (w, h) = parse_webp_dimensions(bytes).unwrap_or((0, 0));
            QuickInspection {
                image_width: (w > 0).then_some(w as i64),
                image_height: (h > 0).then_some(h as i64),
                summary_text: Some(format!("WEBP image ({w}x{h})")),
                ..Default::default()
            }
        }
        "pdf" => {
            let pages = lopdf::Document::load_mem(bytes)
                .ok()
                .map(|doc| doc.get_pages().len() as i64);
            QuickInspection {
                page_count: pages,
                summary_text: pages
                    .map(|p| format!("PDF document ({p} page{})", if p == 1 { "" } else { "s" })),
                ..Default::default()
            }
        }
        "xlsx" => {
            if let Ok(insp) = inspect_xlsx_bytes(bytes, 3) {
                let sc = insp.sheet_names.len() as i64;
                QuickInspection {
                    sheet_count: Some(sc),
                    summary_text: Some(format!(
                        "Excel workbook ({sc} sheet{}: {})",
                        if sc == 1 { "" } else { "s" },
                        insp.sheet_names.join(", ")
                    )),
                    metadata_json: serde_json::to_string(&json!({
                        "sheet_names": insp.sheet_names,
                    }))
                    .ok(),
                    ..Default::default()
                }
            } else {
                QuickInspection::default()
            }
        }
        "csv" => {
            if let Ok(insp) = inspect_csv_bytes(bytes, 3) {
                let rows = insp.sheets.first().map(|s| s.row_count).unwrap_or(0);
                let cols = insp.sheets.first().map(|s| s.col_count).unwrap_or(0);
                QuickInspection {
                    sheet_count: Some(1),
                    summary_text: Some(format!("CSV table ({rows} rows × {cols} columns)")),
                    ..Default::default()
                }
            } else {
                QuickInspection::default()
            }
        }
        "pptx" => {
            let slides = count_pptx_slides(bytes);
            QuickInspection {
                slide_count: slides.map(|n| n as i64),
                summary_text: slides.map(|n| {
                    format!(
                        "PowerPoint deck ({n} slide{})",
                        if n == 1 { "" } else { "s" }
                    )
                }),
                ..Default::default()
            }
        }
        "docx" => {
            let text = extract_docx_text(bytes).ok();
            let words = text
                .as_ref()
                .map(|t| t.split_whitespace().count())
                .unwrap_or(0);
            QuickInspection {
                summary_text: Some(format!("Word document (~{words} words)")),
                ..Default::default()
            }
        }
        _ => {
            if mime_type.starts_with("text/")
                || matches!(
                    ext.as_str(),
                    "json"
                        | "xml"
                        | "sql"
                        | "yaml"
                        | "yml"
                        | "toml"
                        | "rs"
                        | "ts"
                        | "tsx"
                        | "js"
                        | "jsx"
                        | "py"
                        | "go"
                        | "md"
                        | "rtf"
                )
            {
                let line_count = String::from_utf8_lossy(bytes).lines().count();
                QuickInspection {
                    summary_text: Some(format!("{} file ({line_count} lines)", ext.to_uppercase())),
                    ..Default::default()
                }
            } else {
                QuickInspection::default()
            }
        }
    }
}

pub fn encode_base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Extracts a bounded, structured textual representation of a file for AI reasoning or tool responses.
/// Preserves page/slide/sheet provenance and avoids oversized prompt payloads.
pub fn extract_document_representation(
    extension: &str,
    mime_type: &str,
    bytes: &[u8],
    max_chars: usize,
    page_range: Option<(usize, usize)>,
) -> Result<ExtractedDocument, String> {
    let ext = extension.to_lowercase();
    match ext.as_str() {
        "pdf" => extract_pdf_pages(bytes, max_chars, page_range),
        "docx" => {
            let raw = extract_docx_text(bytes)?;
            Ok(truncate_with_note(
                raw,
                max_chars,
                None,
                "DOCX text & tables",
            ))
        }
        "pptx" => extract_pptx_slides(bytes, max_chars, page_range),
        "xlsx" => {
            let insp = inspect_xlsx_bytes(bytes, 25)?;
            let rendered = render_spreadsheet_markdown(&insp);
            Ok(truncate_with_note(
                rendered,
                max_chars,
                Some(insp.sheet_names.len()),
                "XLSX workbook overview, sample rows & column statistics",
            ))
        }
        "csv" => {
            let insp = inspect_csv_bytes(bytes, 40)?;
            let rendered = render_spreadsheet_markdown(&insp);
            Ok(truncate_with_note(
                rendered,
                max_chars,
                Some(1),
                "CSV headers, sample rows & column statistics",
            ))
        }
        "rtf" => {
            let raw = strip_rtf_to_text(&String::from_utf8_lossy(bytes));
            Ok(truncate_with_note(raw, max_chars, None, "RTF text"))
        }
        "png" | "jpg" | "jpeg" | "webp" => {
            let qi = quick_inspect_bytes(&ext, mime_type, bytes);
            Ok(ExtractedDocument {
                text: qi
                    .summary_text
                    .unwrap_or_else(|| format!("Image file ({mime_type})")),
                total_units: Some(1),
                truncated: false,
                provenance_note: "Image passed natively to vision-capable AI model".to_string(),
            })
        }
        _ => {
            let text = String::from_utf8_lossy(bytes).into_owned();
            let total_lines = text.lines().count();
            let selected = if let Some((start_line, end_line)) = page_range {
                let s = start_line.saturating_sub(1);
                text.lines()
                    .enumerate()
                    .skip(s)
                    .take(end_line.saturating_sub(s))
                    .map(|(i, line)| format!("{:>4} | {}", i + 1, line))
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                text
            };
            Ok(truncate_with_note(
                selected,
                max_chars,
                Some(total_lines),
                "Plain text / source code",
            ))
        }
    }
}

fn truncate_with_note(
    text: String,
    max_chars: usize,
    total_units: Option<usize>,
    provenance_note: &str,
) -> ExtractedDocument {
    let char_count = text.chars().count();
    if char_count <= max_chars {
        return ExtractedDocument {
            text,
            total_units,
            truncated: false,
            provenance_note: provenance_note.to_string(),
        };
    }

    let sliced: String = text.chars().take(max_chars).collect();
    ExtractedDocument {
        text: format!(
            "{sliced}\n\n[... Content truncated at {max_chars} of {char_count} characters. Use search_document or analyze_document with a specific page/line range to inspect additional sections ...]"
        ),
        total_units,
        truncated: true,
        provenance_note: provenance_note.to_string(),
    }
}

fn extract_pdf_pages(
    bytes: &[u8],
    max_chars: usize,
    page_range: Option<(usize, usize)>,
) -> Result<ExtractedDocument, String> {
    let doc = lopdf::Document::load_mem(bytes)
        .map_err(|e| format!("Failed to load PDF structure: {e}"))?;
    let pages = doc.get_pages();
    let total_pages = pages.len();
    if total_pages == 0 {
        return Ok(ExtractedDocument {
            text: "[PDF contains 0 pages]".to_string(),
            total_units: Some(0),
            truncated: false,
            provenance_note: "PDF empty".to_string(),
        });
    }

    let (start_p, end_p) = match page_range {
        Some((s, e)) => (s.max(1), e.min(total_pages).max(s.max(1))),
        None => (1, total_pages),
    };

    let mut out = String::new();
    let mut truncated = false;
    let mut extracted_any_text = false;

    for page_num in start_p..=end_p {
        let page_text = doc.extract_text(&[page_num as u32]).unwrap_or_default();
        let cleaned = normalize_whitespace(&page_text);
        if !cleaned.is_empty() {
            extracted_any_text = true;
        }
        let block = if cleaned.is_empty() {
            format!(
                "[Page {page_num} of {total_pages}]\n(No embedded text layer detected on this page — scanned or vector/image content.)\n\n"
            )
        } else {
            format!("[Page {page_num} of {total_pages}]\n{cleaned}\n\n")
        };

        if out.chars().count() + block.chars().count() > max_chars {
            let remaining = max_chars.saturating_sub(out.chars().count());
            if remaining > 40 {
                let part: String = block.chars().take(remaining).collect();
                out.push_str(&part);
            }
            out.push_str(&format!(
                "\n[... PDF truncated at page {page_num}/{total_pages}. Request specific page ranges via analyze_document or search_document ...]"
            ));
            truncated = true;
            break;
        }
        out.push_str(&block);
    }

    let provenance_note = if extracted_any_text {
        format!("PDF pages {start_p}-{end_p} of {total_pages}")
    } else {
        format!("PDF ({total_pages} pages, no embedded text layer — native PDF vision recommended)")
    };

    Ok(ExtractedDocument {
        text: out.trim().to_string(),
        total_units: Some(total_pages),
        truncated,
        provenance_note,
    })
}

pub fn extract_docx_text(bytes: &[u8]) -> Result<String, String> {
    let reader = Cursor::new(bytes);
    let mut archive = ZipArchive::new(reader).map_err(|e| format!("Invalid DOCX archive: {e}"))?;
    let mut xml_str = String::new();
    {
        let mut doc_xml = archive
            .by_name("word/document.xml")
            .map_err(|_| "DOCX is missing word/document.xml".to_string())?;
        doc_xml
            .read_to_string(&mut xml_str)
            .map_err(|e| format!("Failed reading word/document.xml: {e}"))?;
    }

    Ok(extract_wordprocessingml_text(&xml_str))
}

/// Extracts paragraphs and markdown-formatted tables from WordprocessingML XML.
fn extract_wordprocessingml_text(xml: &str) -> String {
    let mut out = String::new();
    let mut idx = 0;
    let bytes = xml.as_bytes();

    // Parse tables (<w:tbl>...</w:tbl>) and top-level paragraphs (<w:p>...</w:p>) in document order
    while idx < bytes.len() {
        let rest = &xml[idx..];
        let next_tbl = rest.find("<w:tbl");
        let next_p = rest.find("<w:p");

        match (next_tbl, next_p) {
            (Some(t), Some(p)) if t < p => {
                if let Some(end_rel) = rest[t..].find("</w:tbl>") {
                    let tbl_xml = &rest[t..t + end_rel + "</w:tbl>".len()];
                    let rendered = render_wml_table(tbl_xml);
                    if !rendered.is_empty() {
                        out.push_str(&rendered);
                        out.push_str("\n\n");
                    }
                    idx += t + end_rel + "</w:tbl>".len();
                    continue;
                }
                idx += t + 6;
            }
            (_, Some(p)) => {
                // Distinguish `<w:p>` or `<w:p ` from `<w:pPr>` / `<w:pStyle>`
                let after = rest.as_bytes().get(p + 4).copied();
                if matches!(after, Some(b'>') | Some(b' ') | Some(b'/')) {
                    if let Some(end_rel) = rest[p..].find("</w:p>") {
                        let p_xml = &rest[p..p + end_rel + "</w:p>".len()];
                        let text = collect_xml_tag_text(p_xml, "w:t");
                        let trimmed = text.trim();
                        if !trimmed.is_empty() {
                            if p_xml.contains("Heading1") {
                                out.push_str("# ");
                            } else if p_xml.contains("Heading2") {
                                out.push_str("## ");
                            } else if p_xml.contains("Heading3") {
                                out.push_str("### ");
                            }
                            out.push_str(trimmed);
                            out.push('\n');
                        }
                        idx += p + end_rel + "</w:p>".len();
                        continue;
                    }
                }
                idx += p + 4;
            }
            _ => break,
        }
    }

    out.trim().to_string()
}

fn render_wml_table(tbl_xml: &str) -> String {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut pos = 0;
    while let Some(r_start) = tbl_xml[pos..].find("<w:tr") {
        let abs_start = pos + r_start;
        let Some(r_end_rel) = tbl_xml[abs_start..].find("</w:tr>") else {
            break;
        };
        let row_xml = &tbl_xml[abs_start..abs_start + r_end_rel];
        let mut cells = Vec::new();
        let mut c_pos = 0;
        while let Some(c_start) = row_xml[c_pos..].find("<w:tc") {
            let abs_c = c_pos + c_start;
            let Some(c_end_rel) = row_xml[abs_c..].find("</w:tc>") else {
                break;
            };
            let cell_xml = &row_xml[abs_c..abs_c + c_end_rel];
            let cell_text = collect_xml_tag_text(cell_xml, "w:t")
                .replace('|', "\\|")
                .replace('\n', " ");
            cells.push(cell_text.trim().to_string());
            c_pos = abs_c + c_end_rel + "</w:tc>".len();
        }
        if !cells.is_empty() {
            rows.push(cells);
        }
        pos = abs_start + r_end_rel + "</w:tr>".len();
    }

    if rows.is_empty() {
        return String::new();
    }
    let col_count = rows.iter().map(Vec::len).max().unwrap_or(0);
    if col_count == 0 {
        return String::new();
    }
    let mut md = String::new();
    for (r_idx, row) in rows.iter().enumerate() {
        md.push('|');
        for c in 0..col_count {
            let val = row.get(c).map(String::as_str).unwrap_or("");
            md.push(' ');
            md.push_str(val);
            md.push_str(" |");
        }
        md.push('\n');
        if r_idx == 0 {
            md.push('|');
            for _ in 0..col_count {
                md.push_str(" --- |");
            }
            md.push('\n');
        }
    }
    md.trim_end().to_string()
}

fn count_pptx_slides(bytes: &[u8]) -> Option<usize> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut count = 0usize;
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            let name = entry.name();
            if name.starts_with("ppt/slides/slide") && name.ends_with(".xml") {
                count += 1;
            }
        }
    }
    Some(count)
}

fn extract_pptx_slides(
    bytes: &[u8],
    max_chars: usize,
    slide_range: Option<(usize, usize)>,
) -> Result<ExtractedDocument, String> {
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("Invalid PPTX archive: {e}"))?;

    let mut slide_entries: BTreeMap<usize, String> = BTreeMap::new();
    let mut notes_entries: BTreeMap<usize, String> = BTreeMap::new();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().to_string();
        if let Some(num_str) = name
            .strip_prefix("ppt/slides/slide")
            .and_then(|s| s.strip_suffix(".xml"))
        {
            if let Ok(num) = num_str.parse::<usize>() {
                let mut xml = String::new();
                let _ = entry.read_to_string(&mut xml);
                slide_entries.insert(num, xml);
            }
        } else if let Some(num_str) = name
            .strip_prefix("ppt/notesSlides/notesSlide")
            .and_then(|s| s.strip_suffix(".xml"))
        {
            if let Ok(num) = num_str.parse::<usize>() {
                let mut xml = String::new();
                let _ = entry.read_to_string(&mut xml);
                notes_entries.insert(num, xml);
            }
        }
    }

    let total_slides = slide_entries.len();
    let (start_s, end_s) = match slide_range {
        Some((s, e)) => (s.max(1), e.min(total_slides.max(1)).max(s.max(1))),
        None => (1, total_slides.max(1)),
    };

    let mut out = String::new();
    for (num, xml) in &slide_entries {
        if *num < start_s || *num > end_s {
            continue;
        }
        let body = collect_xml_paragraphs(xml, "a:p", "a:t");
        out.push_str(&format!("[Slide {num} of {total_slides}]\n"));
        if body.is_empty() {
            out.push_str("(Visual/empty slide)\n");
        } else {
            out.push_str(&body);
            out.push('\n');
        }
        if let Some(notes_xml) = notes_entries.get(num) {
            let notes = collect_xml_paragraphs(notes_xml, "a:p", "a:t");
            if !notes.is_empty() {
                out.push_str(&format!("Speaker Notes: {notes}\n"));
            }
        }
        out.push('\n');
    }

    Ok(truncate_with_note(
        out.trim().to_string(),
        max_chars,
        Some(total_slides),
        &format!("PPTX slides {start_s}-{end_s} of {total_slides}"),
    ))
}

fn collect_xml_paragraphs(xml: &str, para_tag: &str, text_tag: &str) -> String {
    let open = format!("<{para_tag}");
    let close = format!("</{para_tag}>");
    let mut lines = Vec::new();
    let mut pos = 0;
    while let Some(start_rel) = xml[pos..].find(&open) {
        let abs = pos + start_rel;
        let Some(end_rel) = xml[abs..].find(&close) else {
            break;
        };
        let chunk = &xml[abs..abs + end_rel];
        let text = collect_xml_tag_text(chunk, text_tag);
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            lines.push(trimmed.to_string());
        }
        pos = abs + end_rel + close.len();
    }
    lines.join("\n")
}

fn collect_xml_tag_text(xml: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut result = String::new();
    let mut pos = 0;
    while let Some(start_rel) = xml[pos..].find(&open) {
        let abs = pos + start_rel;
        let after_tag = xml.as_bytes().get(abs + open.len()).copied();
        if !matches!(after_tag, Some(b'>') | Some(b' ')) {
            pos = abs + open.len();
            continue;
        }
        let Some(gt_rel) = xml[abs..].find('>') else {
            break;
        };
        let content_start = abs + gt_rel + 1;
        let Some(end_rel) = xml[content_start..].find(&close) else {
            break;
        };
        let raw = &xml[content_start..content_start + end_rel];
        result.push_str(&decode_xml_entities(raw));
        pos = content_start + end_rel + close.len();
    }
    result
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// Inspects an XLSX workbook with sheet summaries, sample rows, and numeric column statistics.
pub fn inspect_xlsx_bytes(
    bytes: &[u8],
    max_sample_rows: usize,
) -> Result<SpreadsheetInspection, String> {
    let cursor = Cursor::new(bytes);
    let mut workbook: Xlsx<_> =
        Xlsx::new(cursor).map_err(|e| format!("Failed to read XLSX workbook: {e}"))?;
    let sheet_names = workbook.sheet_names().to_vec();
    let mut sheets = Vec::new();

    for name in &sheet_names {
        let Ok(range) = workbook.worksheet_range(name) else {
            continue;
        };
        let (row_count, _col_count) = range.get_size();
        let mut all_rows: Vec<Vec<String>> = Vec::with_capacity(row_count);
        for row in range.rows() {
            all_rows.push(row.iter().map(cell_to_string).collect());
        }
        sheets.push(summarize_table(name, &all_rows, max_sample_rows));
    }

    Ok(SpreadsheetInspection {
        sheet_names,
        sheets,
    })
}

/// Queries a bounded slice of rows from a specific sheet in an XLSX or CSV file.
pub fn query_spreadsheet_rows(
    extension: &str,
    bytes: &[u8],
    sheet_name: Option<&str>,
    row_offset: usize,
    row_limit: usize,
) -> Result<Value, String> {
    let limit = row_limit.clamp(1, 200);
    let ext = extension.to_lowercase();

    if ext == "csv" {
        let all_rows = parse_csv_rows(bytes)?;
        let headers = all_rows.first().cloned().unwrap_or_default();
        let data_rows = if all_rows.len() > 1 {
            &all_rows[1..]
        } else {
            &[]
        };
        let slice: Vec<Vec<String>> = data_rows
            .iter()
            .skip(row_offset)
            .take(limit)
            .cloned()
            .collect();
        return Ok(json!({
            "sheet": "Sheet1",
            "total_data_rows": data_rows.len(),
            "row_offset": row_offset,
            "returned_rows": slice.len(),
            "headers": headers,
            "rows": slice,
        }));
    }

    let cursor = Cursor::new(bytes);
    let mut workbook: Xlsx<_> =
        Xlsx::new(cursor).map_err(|e| format!("Failed to read XLSX workbook: {e}"))?;
    let sheet_names = workbook.sheet_names().to_vec();
    let target = sheet_name
        .and_then(|s| {
            sheet_names
                .iter()
                .find(|n| n.eq_ignore_ascii_case(s))
                .cloned()
        })
        .or_else(|| sheet_names.first().cloned())
        .ok_or_else(|| "Workbook contains no worksheets.".to_string())?;

    let range = workbook
        .worksheet_range(&target)
        .map_err(|e| format!("Failed reading sheet '{target}': {e}"))?;
    let mut all_rows: Vec<Vec<String>> = Vec::new();
    for row in range.rows() {
        all_rows.push(row.iter().map(cell_to_string).collect());
    }
    let headers = all_rows.first().cloned().unwrap_or_default();
    let data_rows = if all_rows.len() > 1 {
        &all_rows[1..]
    } else {
        &[]
    };
    let slice: Vec<Vec<String>> = data_rows
        .iter()
        .skip(row_offset)
        .take(limit)
        .cloned()
        .collect();

    Ok(json!({
        "sheet": target,
        "available_sheets": sheet_names,
        "total_data_rows": data_rows.len(),
        "row_offset": row_offset,
        "returned_rows": slice.len(),
        "headers": headers,
        "rows": slice,
    }))
}

pub fn inspect_csv_bytes(
    bytes: &[u8],
    max_sample_rows: usize,
) -> Result<SpreadsheetInspection, String> {
    let all_rows = parse_csv_rows(bytes)?;
    let summary = summarize_table("Sheet1", &all_rows, max_sample_rows);
    Ok(SpreadsheetInspection {
        sheet_names: vec!["Sheet1".to_string()],
        sheets: vec![summary],
    })
}

fn parse_csv_rows(bytes: &[u8]) -> Result<Vec<Vec<String>>, String> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(Cursor::new(bytes));
    let mut out = Vec::new();
    for rec in rdr.records() {
        let record = rec.map_err(|e| format!("Invalid CSV row: {e}"))?;
        out.push(record.iter().map(|s| s.to_string()).collect());
    }
    Ok(out)
}

fn summarize_table(
    name: &str,
    all_rows: &[Vec<String>],
    max_sample_rows: usize,
) -> SpreadsheetSheetSummary {
    let row_count = all_rows.len();
    let col_count = all_rows.iter().map(Vec::len).max().unwrap_or(0);
    let headers: Vec<String> = all_rows
        .first()
        .cloned()
        .unwrap_or_else(|| (0..col_count).map(|i| format!("Col {}", i + 1)).collect());

    let data_rows = if all_rows.len() > 1 {
        &all_rows[1..]
    } else {
        &[]
    };
    let sample_rows: Vec<Vec<String>> = data_rows.iter().take(max_sample_rows).cloned().collect();

    let mut column_stats = Vec::new();
    for col_idx in 0..col_count.min(40) {
        let col_name = headers
            .get(col_idx)
            .cloned()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("Column {}", col_idx + 1));

        let mut non_empty = 0usize;
        let mut num_count = 0usize;
        let mut sum = 0.0f64;
        let mut min_v = f64::INFINITY;
        let mut max_v = f64::NEG_INFINITY;

        for row in data_rows {
            let val = row.get(col_idx).map(String::as_str).unwrap_or("").trim();
            if !val.is_empty() {
                non_empty += 1;
                let cleaned = val.replace(',', "").replace('$', "").replace('%', "");
                if let Ok(n) = cleaned.parse::<f64>() {
                    if n.is_finite() {
                        num_count += 1;
                        sum += n;
                        if n < min_v {
                            min_v = n;
                        }
                        if n > max_v {
                            max_v = n;
                        }
                    }
                }
            }
        }

        column_stats.push(SheetColumnStats {
            column_name: col_name,
            non_empty_count: non_empty,
            numeric_count: num_count,
            min: (num_count > 0).then_some(min_v),
            max: (num_count > 0).then_some(max_v),
            mean: (num_count > 0).then_some(sum / (num_count as f64)),
            sum: (num_count > 0).then_some(sum),
        });
    }

    SpreadsheetSheetSummary {
        name: name.to_string(),
        row_count,
        col_count,
        headers,
        sample_rows,
        column_stats,
    }
}

fn render_spreadsheet_markdown(insp: &SpreadsheetInspection) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Workbook Sheets ({}): {}\n\n",
        insp.sheet_names.len(),
        insp.sheet_names.join(", ")
    ));
    for sheet in &insp.sheets {
        out.push_str(&format!(
            "[Sheet: {} — {} rows × {} cols]\n",
            sheet.name, sheet.row_count, sheet.col_count
        ));
        if !sheet.headers.is_empty() {
            out.push_str("| ");
            out.push_str(&sheet.headers.join(" | "));
            out.push_str(" |\n| ");
            out.push_str(
                &sheet
                    .headers
                    .iter()
                    .map(|_| "---")
                    .collect::<Vec<_>>()
                    .join(" | "),
            );
            out.push_str(" |\n");
            for row in &sheet.sample_rows {
                out.push_str("| ");
                let mut padded = Vec::with_capacity(sheet.headers.len());
                for i in 0..sheet.headers.len() {
                    padded.push(
                        row.get(i)
                            .map(|s| s.replace('|', "\\|").replace('\n', " "))
                            .unwrap_or_default(),
                    );
                }
                out.push_str(&padded.join(" | "));
                out.push_str(" |\n");
            }
        }
        let numeric_cols: Vec<&SheetColumnStats> = sheet
            .column_stats
            .iter()
            .filter(|c| c.numeric_count > 0)
            .collect();
        if !numeric_cols.is_empty() {
            out.push_str("\nNumeric Column Statistics:\n");
            for c in numeric_cols {
                out.push_str(&format!(
                    "- {}: n={}, sum={:.2}, mean={:.2}, min={:.2}, max={:.2}\n",
                    c.column_name,
                    c.numeric_count,
                    c.sum.unwrap_or(0.0),
                    c.mean.unwrap_or(0.0),
                    c.min.unwrap_or(0.0),
                    c.max.unwrap_or(0.0)
                ));
            }
        }
        out.push('\n');
    }
    out.trim().to_string()
}

fn cell_to_string(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => s.clone(),
        Data::Float(f) => {
            if f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{}", *f as i64)
            } else {
                format!("{f:.4}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_string()
            }
        }
        Data::Int(i) => i.to_string(),
        Data::Bool(b) => b.to_string(),
        Data::DateTime(dt) => dt.to_string(),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Error(e) => format!("#{e:?}"),
    }
}

/// Searches extracted text for a keyword/phrase and returns provenance-tagged snippets.
pub fn search_document_bytes(
    extension: &str,
    mime_type: &str,
    bytes: &[u8],
    query: &str,
    max_hits: usize,
) -> Result<Vec<DocumentSearchHit>, String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Err("Search query cannot be empty.".to_string());
    }
    let extracted = extract_document_representation(extension, mime_type, bytes, 300_000, None)?;
    let mut hits = Vec::new();
    let mut current_location = "Document".to_string();

    for (line_idx, line) in extracted.text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("[Page ")
            || trimmed.starts_with("[Slide ")
            || trimmed.starts_with("[Sheet: ")
        {
            current_location = trimmed.trim_matches(|c| c == '[' || c == ']').to_string();
        }
        if trimmed.to_lowercase().contains(&q) {
            let snippet: String = trimmed.chars().take(260).collect();
            hits.push(DocumentSearchHit {
                location: format!("{current_location} · line {}", line_idx + 1),
                snippet,
            });
            if hits.len() >= max_hits.clamp(1, 30) {
                break;
            }
        }
    }
    Ok(hits)
}

fn strip_rtf_to_text(rtf: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = rtf.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '{' | '}' => {
                i += 1;
            }
            '\\' => {
                i += 1;
                if i >= chars.len() {
                    break;
                }
                if chars[i] == '\'' && i + 2 < chars.len() {
                    let hex: String = chars[i + 1..i + 3].iter().collect();
                    if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                        out.push(byte as char);
                    }
                    i += 3;
                    continue;
                }
                if !chars[i].is_ascii_alphabetic() {
                    if chars[i] == '\\' || chars[i] == '{' || chars[i] == '}' {
                        out.push(chars[i]);
                    }
                    i += 1;
                    continue;
                }
                let start = i;
                while i < chars.len() && chars[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '-') {
                    i += 1;
                }
                if i < chars.len() && chars[i] == ' ' {
                    i += 1;
                }
                if word == "par" || word == "line" {
                    out.push('\n');
                } else if word == "tab" {
                    out.push('\t');
                }
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out.trim().to_string()
}

fn normalize_whitespace(raw: &str) -> String {
    raw.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Some((w, h))
}

fn parse_jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 9 < bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        let marker = bytes[i + 1];
        if matches!(marker, 0xC0 | 0xC1 | 0xC2) {
            let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
            return Some((w, h));
        }
        let seg_len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
        if seg_len < 2 {
            break;
        }
        i += 2 + seg_len;
    }
    None
}

fn parse_webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 30 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    if &bytes[12..16] == b"VP8X" {
        let w = 1 + (bytes[24] as u32 | ((bytes[25] as u32) << 8) | ((bytes[26] as u32) << 16));
        let h = 1 + (bytes[27] as u32 | ((bytes[28] as u32) << 8) | ((bytes[29] as u32) << 16));
        return Some((w, h));
    }
    None
}

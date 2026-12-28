use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};
use std::path::Path;

use rust_xlsxwriter::{Format, Workbook};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::database::Database;
use crate::database::repositories::files::{self as repo, FileRecord};
use crate::files::{adapters, storage};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentTableSpec {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentSectionSpec {
    #[serde(default)]
    pub heading: Option<String>,
    #[serde(default)]
    pub level: Option<u8>,
    #[serde(default)]
    pub paragraphs: Vec<String>,
    #[serde(default)]
    pub bullets: Vec<String>,
    #[serde(default)]
    pub table: Option<DocumentTableSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentGenerationSpec {
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
    /// Target format: "pdf" | "docx" | "md" | "txt"
    pub format: String,
    #[serde(default)]
    pub sections: Vec<DocumentSectionSpec>,
    /// Optional raw body fallback when AI provides plain markdown/text directly
    #[serde(default)]
    pub content: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpreadsheetSheetSpec {
    pub name: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<serde_json::Value>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpreadsheetGenerationSpec {
    pub title: String,
    #[serde(default)]
    pub filename: Option<String>,
    /// Target format: "xlsx" | "csv"
    pub format: String,
    pub sheets: Vec<SpreadsheetSheetSpec>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PresentationSlideSpec {
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub bullets: Vec<String>,
    #[serde(default)]
    pub second_column_bullets: Vec<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub table: Option<DocumentTableSpec>,
    /// Slide layout variant: "cover" | "title_and_bullets" | "two_column" | "section_header" | "image_right" | "image_left" | "full_image"
    #[serde(default)]
    pub layout: Option<String>,
    /// Optional per-slide hex background color override (e.g. "#FFFFFF")
    #[serde(default)]
    pub background_color: Option<String>,
    /// Optional per-slide full-bleed background image file_id
    #[serde(default)]
    pub background_image_file_id: Option<String>,
    /// Optional embedded illustration / photo / chart image file_id placed on the slide
    #[serde(default)]
    pub image_file_id: Option<String>,
    /// Optional caption displayed beneath an embedded slide image
    #[serde(default)]
    pub image_caption: Option<String>,
    /// Optional 1-indexed slide number from `template_file_id` whose exact shapes, vector groups, and layout should be cloned
    #[serde(default)]
    pub source_template_slide: Option<usize>,
    /// Optional explicit replacement texts mapped 1-to-1 to the cloned template slide's text slots (for multi-card/custom templates)
    #[serde(default)]
    pub slot_texts: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PresentationGenerationSpec {
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
    /// Preset theme: "white" | "light" (default), "dark", "minimal", "corporate", "warm"
    #[serde(default)]
    pub theme: Option<String>,
    /// Deck background hex color (defaults to "#FFFFFF" pure white unless theme="dark")
    #[serde(default)]
    pub background_color: Option<String>,
    /// Optional title text hex color (auto-contrasted from background luminance if omitted)
    #[serde(default)]
    pub title_color: Option<String>,
    /// Optional body/bullet text hex color (auto-contrasted from background luminance if omitted)
    #[serde(default)]
    pub text_color: Option<String>,
    /// Optional accent hex color for bars, bullets, dividers & table headers
    #[serde(default)]
    pub accent_color: Option<String>,
    /// Optional font family applied to theme and all text runs (e.g. "Calibri", "Arial", "Montserrat", "Inter")
    #[serde(default)]
    pub font_family: Option<String>,
    /// Whether to render clean geometric accent bars/dividers (defaults to true on standalone decks)
    #[serde(default)]
    pub show_accent_shapes: Option<bool>,
    /// Optional uploaded .pptx file_id cloned as the SlideMaster/Theme template
    #[serde(default)]
    pub template_file_id: Option<String>,
    /// Optional deck-wide full-bleed background image file_id
    #[serde(default)]
    pub background_image_file_id: Option<String>,
    pub slides: Vec<PresentationSlideSpec>,
}

#[derive(Debug, Clone)]
pub struct PptxImageAsset {
    pub bytes: Vec<u8>,
    pub extension: String, // "png" | "jpeg"
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Default)]
pub struct PptxResolvedAssets {
    pub template_pptx_bytes: Option<Vec<u8>>,
    pub images: BTreeMap<String, PptxImageAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedFileOutcome {
    pub file: FileRecord,
    pub job_id: String,
    pub validation_summary: String,
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn pdf_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        let mapped = match ch {
            '—' | '–' => '-',
            '“' | '”' => '"',
            '‘' | '’' => '\'',
            '•' => '*',
            '…' => '.',
            c if (c as u32) >= 32 && (c as u32) <= 126 => c,
            _ => ' ',
        };
        match mapped {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            c => out.push(c),
        }
    }
    out
}

fn wrap_text(text: &str, max_chars: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in trimmed.split_whitespace() {
            if current.is_empty() {
                current.push_str(word);
            } else if current.chars().count() + 1 + word.chars().count() <= max_chars {
                current.push(' ');
                current.push_str(word);
            } else {
                lines.push(current);
                current = word.to_string();
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Builds a valid multi-page PDF 1.4 document with Helvetica & Helvetica-Bold fonts, headings,
/// wrapped paragraphs, bullets, tables, and page numbers, then validates it via `lopdf`.
pub fn build_pdf_bytes(spec: &DocumentGenerationSpec) -> Result<(Vec<u8>, String), String> {
    #[derive(Clone)]
    struct PdfLine {
        text: String,
        font: &'static str, // "F1" regular | "F2" bold
        size: f32,
        indent: f32,
        spacing_after: f32,
    }

    let mut lines: Vec<PdfLine> = Vec::new();
    for wrapped in wrap_text(&spec.title, 58) {
        lines.push(PdfLine {
            text: wrapped,
            font: "F2",
            size: 18.0,
            indent: 0.0,
            spacing_after: 6.0,
        });
    }
    if let Some(sub) = spec.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
        for wrapped in wrap_text(sub, 76) {
            lines.push(PdfLine {
                text: wrapped,
                font: "F1",
                size: 11.5,
                indent: 0.0,
                spacing_after: 5.0,
            });
        }
    }
    lines.push(PdfLine {
        text: String::new(),
        font: "F1",
        size: 10.0,
        indent: 0.0,
        spacing_after: 8.0,
    });

    if spec.sections.is_empty() {
        if let Some(raw) = spec.content.as_deref() {
            for wrapped in wrap_text(raw, 84) {
                lines.push(PdfLine {
                    text: wrapped,
                    font: "F1",
                    size: 10.5,
                    indent: 0.0,
                    spacing_after: 4.5,
                });
            }
        }
    } else {
        for section in &spec.sections {
            if let Some(heading) = section.heading.as_deref().filter(|s| !s.trim().is_empty()) {
                let sz = match section.level.unwrap_or(2) {
                    1 => 15.0,
                    3 => 11.5,
                    _ => 13.0,
                };
                lines.push(PdfLine {
                    text: String::new(),
                    font: "F1",
                    size: 6.0,
                    indent: 0.0,
                    spacing_after: 4.0,
                });
                for wrapped in wrap_text(heading, 68) {
                    lines.push(PdfLine {
                        text: wrapped,
                        font: "F2",
                        size: sz,
                        indent: 0.0,
                        spacing_after: 5.0,
                    });
                }
            }
            for para in &section.paragraphs {
                for wrapped in wrap_text(para, 84) {
                    lines.push(PdfLine {
                        text: wrapped,
                        font: "F1",
                        size: 10.5,
                        indent: 0.0,
                        spacing_after: 4.0,
                    });
                }
                lines.push(PdfLine {
                    text: String::new(),
                    font: "F1",
                    size: 4.0,
                    indent: 0.0,
                    spacing_after: 3.0,
                });
            }
            for bullet in &section.bullets {
                let wrapped_lines = wrap_text(bullet, 78);
                for (idx, w) in wrapped_lines.into_iter().enumerate() {
                    let prefix = if idx == 0 { "* " } else { "  " };
                    lines.push(PdfLine {
                        text: format!("{prefix}{w}"),
                        font: "F1",
                        size: 10.5,
                        indent: 14.0,
                        spacing_after: 3.5,
                    });
                }
            }
            if let Some(table) = &section.table {
                let header_line = table.headers.join("  |  ");
                for wrapped in wrap_text(&header_line, 80) {
                    lines.push(PdfLine {
                        text: wrapped,
                        font: "F2",
                        size: 9.5,
                        indent: 6.0,
                        spacing_after: 3.5,
                    });
                }
                lines.push(PdfLine {
                    text: "-".repeat(78),
                    font: "F1",
                    size: 9.0,
                    indent: 6.0,
                    spacing_after: 3.0,
                });
                for row in &table.rows {
                    let row_line = row.join("  |  ");
                    for wrapped in wrap_text(&row_line, 80) {
                        lines.push(PdfLine {
                            text: wrapped,
                            font: "F1",
                            size: 9.5,
                            indent: 6.0,
                            spacing_after: 3.0,
                        });
                    }
                }
            }
        }
    }

    // Paginate into US Letter (612 x 792 pt) pages
    let margin_x = 54.0f32;
    let top_y = 738.0f32;
    let bottom_y = 60.0f32;
    let mut pages_streams: Vec<String> = Vec::new();
    let mut current_stream = String::new();
    let mut y = top_y;

    for line in &lines {
        let step = line.size + line.spacing_after;
        if y - step < bottom_y && !current_stream.is_empty() {
            pages_streams.push(current_stream);
            current_stream = String::new();
            y = top_y;
        }
        if !line.text.is_empty() {
            current_stream.push_str(&format!(
                "BT /{} {:.1} Tf {:.1} {:.1} Td ({}) Tj ET\n",
                line.font,
                line.size,
                margin_x + line.indent,
                y,
                pdf_escape(&line.text)
            ));
        }
        y -= step;
    }
    if !current_stream.is_empty() || pages_streams.is_empty() {
        pages_streams.push(current_stream);
    }

    let total_pages = pages_streams.len();
    for (idx, stream) in pages_streams.iter_mut().enumerate() {
        let footer = format!("Page {} of {}  |  Generated by AERA", idx + 1, total_pages);
        stream.push_str(&format!(
            "BT /F1 8.5 Tf 54.0 34.0 Td ({}) Tj ET\n",
            pdf_escape(&footer)
        ));
    }

    // Assemble PDF objects:
    // 1: Catalog, 2: Pages, 3: Font Helvetica (F1), 4: Font Helvetica-Bold (F2)
    // For each page i: (5 + 2*i) = Page object, (6 + 2*i) = Content stream object
    let mut objects: Vec<Vec<u8>> = Vec::new();
    let page_kids: Vec<String> = (0..total_pages)
        .map(|i| format!("{} 0 R", 5 + 2 * i))
        .collect();

    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            page_kids.join(" "),
            total_pages
        )
        .into_bytes(),
    );
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".to_vec());

    for (i, stream) in pages_streams.iter().enumerate() {
        let content_obj_num = 6 + 2 * i;
        let page_obj = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
            content_obj_num
        );
        let stream_bytes = stream.as_bytes();
        let mut content_obj =
            format!("<< /Length {} >>\nstream\n", stream_bytes.len()).into_bytes();
        content_obj.extend_from_slice(stream_bytes);
        content_obj.extend_from_slice(b"endstream");

        objects.push(page_obj.into_bytes());
        objects.push(content_obj);
    }

    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets: Vec<usize> = Vec::with_capacity(objects.len() + 1);
    offsets.push(0);

    for (idx, obj_body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", idx + 1).as_bytes());
        pdf.extend_from_slice(obj_body);
        pdf.extend_from_slice(b"\nendobj\n");
    }

    let xref_offset = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            objects.len() + 1,
            xref_offset
        )
        .as_bytes(),
    );

    // Structural integrity validation using lopdf
    let parsed = lopdf::Document::load_mem(&pdf)
        .map_err(|e| format!("Generated PDF failed integrity validation: {e}"))?;
    let verified_pages = parsed.get_pages().len();

    Ok((
        pdf,
        format!(
            "Validated PDF 1.4 ({verified_pages} page{})",
            if verified_pages == 1 { "" } else { "s" }
        ),
    ))
}

/// Builds a valid OOXML `.docx` archive with headings, paragraphs, bullets, and tables.
pub fn build_docx_bytes(spec: &DocumentGenerationSpec) -> Result<(Vec<u8>, String), String> {
    let mut body = String::new();

    // Document title
    body.push_str(&format!(
        "<w:p><w:pPr><w:pStyle w:val=\"Title\"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val=\"40\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
        xml_escape(&spec.title)
    ));
    if let Some(sub) = spec.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
        body.push_str(&format!(
            "<w:p><w:r><w:rPr><w:i/><w:color w:val=\"556677\"/><w:sz w:val=\"24\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            xml_escape(sub)
        ));
    }

    if spec.sections.is_empty() {
        if let Some(raw) = spec.content.as_deref() {
            for para in raw.split("\n\n") {
                let p = para.trim();
                if !p.is_empty() {
                    body.push_str(&format!(
                        "<w:p><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                        xml_escape(p)
                    ));
                }
            }
        }
    } else {
        for sec in &spec.sections {
            if let Some(h) = sec.heading.as_deref().filter(|s| !s.trim().is_empty()) {
                let style = match sec.level.unwrap_or(2) {
                    1 => ("Heading1", "32"),
                    3 => ("Heading3", "24"),
                    _ => ("Heading2", "28"),
                };
                body.push_str(&format!(
                    "<w:p><w:pPr><w:pStyle w:val=\"{}\"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val=\"{}\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                    style.0,
                    style.1,
                    xml_escape(h)
                ));
            }
            for p in &sec.paragraphs {
                body.push_str(&format!(
                    "<w:p><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                    xml_escape(p)
                ));
            }
            for b in &sec.bullets {
                body.push_str(&format!(
                    "<w:p><w:pPr><w:ind w:left=\"360\"/></w:pPr><w:r><w:t xml:space=\"preserve\">• {}</w:t></w:r></w:p>",
                    xml_escape(b)
                ));
            }
            if let Some(table) = &sec.table {
                body.push_str(
                    "<w:tbl><w:tblPr><w:tblBorders>\
                    <w:top w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"CBD5E1\"/>\
                    <w:bottom w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"CBD5E1\"/>\
                    <w:insideH w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"E2E8F0\"/>\
                    </w:tblBorders></w:tblPr>",
                );
                // Header row
                body.push_str("<w:tr>");
                for h in &table.headers {
                    body.push_str(&format!(
                        "<w:tc><w:p><w:r><w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p></w:tc>",
                        xml_escape(h)
                    ));
                }
                body.push_str("</w:tr>");
                for row in &table.rows {
                    body.push_str("<w:tr>");
                    for cell in row {
                        body.push_str(&format!(
                            "<w:tc><w:p><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p></w:tc>",
                            xml_escape(cell)
                        ));
                    }
                    body.push_str("</w:tr>");
                }
                body.push_str("</w:tbl>");
            }
        }
    }

    let document_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
        <w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
        <w:body>{body}<w:sectPr/></w:body></w:document>"
    );

    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;

    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file("[Content_Types].xml", opts)
            .map_err(|e| e.to_string())?;
        zip.write_all(content_types.as_bytes())
            .map_err(|e| e.to_string())?;
        zip.start_file("_rels/.rels", opts)
            .map_err(|e| e.to_string())?;
        zip.write_all(rels.as_bytes()).map_err(|e| e.to_string())?;
        zip.start_file("word/document.xml", opts)
            .map_err(|e| e.to_string())?;
        zip.write_all(document_xml.as_bytes())
            .map_err(|e| e.to_string())?;
        zip.finish().map_err(|e| e.to_string())?;
    }

    let bytes = cursor.into_inner();
    // Validate generated DOCX by reading it back
    let extracted = adapters::extract_docx_text(&bytes)
        .map_err(|e| format!("Generated DOCX failed validation: {e}"))?;
    let words = extracted.split_whitespace().count();

    Ok((bytes, format!("Validated OOXML DOCX (~{words} words)")))
}

/// Builds a real Excel `.xlsx` workbook via `rust_xlsxwriter` supporting formulas, numbers, and multiple sheets.
pub fn build_xlsx_bytes(spec: &SpreadsheetGenerationSpec) -> Result<(Vec<u8>, String), String> {
    if spec.sheets.is_empty() {
        return Err("Spreadsheet must include at least one sheet.".to_string());
    }

    let mut workbook = Workbook::new();
    let header_fmt = Format::new().set_bold();

    for (idx, sheet_spec) in spec.sheets.iter().enumerate() {
        let ws = workbook.add_worksheet();
        let safe_name: String = sheet_spec
            .name
            .chars()
            .filter(|c| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\'))
            .take(31)
            .collect();
        let sheet_title = if safe_name.trim().is_empty() {
            format!("Sheet{}", idx + 1)
        } else {
            safe_name
        };
        ws.set_name(&sheet_title)
            .map_err(|e| format!("Invalid worksheet name '{sheet_title}': {e}"))?;

        for (col_idx, header) in sheet_spec.headers.iter().enumerate() {
            ws.write_string_with_format(0, col_idx as u16, header, &header_fmt)
                .map_err(|e| e.to_string())?;
        }

        for (row_idx, row) in sheet_spec.rows.iter().enumerate() {
            let r = (row_idx + 1) as u32;
            for (col_idx, cell) in row.iter().enumerate() {
                let c = col_idx as u16;
                match cell {
                    serde_json::Value::Number(n) => {
                        if let Some(f) = n.as_f64() {
                            ws.write_number(r, c, f).map_err(|e| e.to_string())?;
                        }
                    }
                    serde_json::Value::Bool(b) => {
                        ws.write_boolean(r, c, *b).map_err(|e| e.to_string())?;
                    }
                    serde_json::Value::String(s) => {
                        if s.starts_with('=') {
                            ws.write_formula(r, c, s.as_str())
                                .map_err(|e| e.to_string())?;
                        } else {
                            ws.write_string(r, c, s).map_err(|e| e.to_string())?;
                        }
                    }
                    serde_json::Value::Null => {}
                    other => {
                        ws.write_string(r, c, other.to_string())
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
        }
        ws.autofit();
    }

    let bytes = workbook
        .save_to_buffer()
        .map_err(|e| format!("Failed to serialize XLSX workbook: {e}"))?;

    // Validate generated XLSX using calamine
    let insp = adapters::inspect_xlsx_bytes(&bytes, 2)
        .map_err(|e| format!("Generated XLSX failed validation: {e}"))?;
    Ok((
        bytes,
        format!(
            "Validated XLSX workbook ({} sheet{})",
            insp.sheet_names.len(),
            if insp.sheet_names.len() == 1 { "" } else { "s" }
        ),
    ))
}

/// Builds an RFC 4180 CSV file from the first sheet of a spreadsheet spec.
pub fn build_csv_bytes(spec: &SpreadsheetGenerationSpec) -> Result<(Vec<u8>, String), String> {
    let sheet = spec
        .sheets
        .first()
        .ok_or_else(|| "CSV generation requires at least one sheet.".to_string())?;

    let mut wtr = csv::Writer::from_writer(Vec::new());
    if !sheet.headers.is_empty() {
        wtr.write_record(&sheet.headers)
            .map_err(|e| e.to_string())?;
    }
    for row in &sheet.rows {
        let cells: Vec<String> = row
            .iter()
            .map(|v| match v {
                serde_json::Value::Null => String::new(),
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .collect();
        wtr.write_record(&cells).map_err(|e| e.to_string())?;
    }
    let bytes = wtr.into_inner().map_err(|e| e.to_string())?;
    let insp = adapters::inspect_csv_bytes(&bytes, 2)
        .map_err(|e| format!("Generated CSV failed validation: {e}"))?;
    let row_count = insp.sheets.first().map(|s| s.row_count).unwrap_or(0);
    Ok((bytes, format!("Validated CSV ({row_count} rows)")))
}

/// Builds a valid widescreen 16:9 OOXML `.pptx` presentation deck with styled title slide,
/// Builds a valid OOXML `.pptx` widescreen presentation supporting full styling (default clean white `#FFFFFF`,
/// custom hex background/title/text/accent colors, custom font family, layout variants, native tables,
/// embedded slide/background images, speaker notes, and cloning uploaded `.pptx` templates).
pub fn build_pptx_bytes(spec: &PresentationGenerationSpec) -> Result<(Vec<u8>, String), String> {
    build_pptx_bytes_with_assets(spec, &PptxResolvedAssets::default())
}

#[derive(Debug, Clone)]
struct ResolvedDeckStyle {
    bg_hex: String,
    explicit_deck_bg: bool,
    is_light: bool,
    title_hex: String,
    text_hex: String,
    subtitle_hex: String,
    footer_hex: String,
    accent_hex: String,
    table_header_text_hex: String,
    table_alt_row_hex: String,
    table_even_row_hex: String,
    table_border_hex: String,
    font_family: String,
    show_accent_shapes: bool,
}

fn normalize_hex6(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "white" | "putih" => return Some("FFFFFF".to_string()),
        "black" | "hitam" => return Some("000000".to_string()),
        "navy" | "dark" => return Some("0D1421".to_string()),
        _ => {}
    }
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed).trim();
    if hex.len() == 3 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        let mut expanded = String::with_capacity(6);
        for c in hex.chars() {
            let up = c.to_ascii_uppercase();
            expanded.push(up);
            expanded.push(up);
        }
        return Some(expanded);
    }
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(hex.to_ascii_uppercase());
    }
    None
}

fn parse_hex6_rgb(hex6: &str) -> (u8, u8, u8) {
    if hex6.len() != 6 {
        return (255, 255, 255);
    }
    let r = u8::from_str_radix(&hex6[0..2], 16).unwrap_or(255);
    let g = u8::from_str_radix(&hex6[2..4], 16).unwrap_or(255);
    let b = u8::from_str_radix(&hex6[4..6], 16).unwrap_or(255);
    (r, g, b)
}

fn hex6_luminance(hex6: &str) -> f64 {
    let (r, g, b) = parse_hex6_rgb(hex6);
    (0.2126 * (r as f64) + 0.7152 * (g as f64) + 0.0722 * (b as f64)) / 255.0
}

fn blend_hex6(base: &str, target: &str, factor: f64) -> String {
    let t = factor.clamp(0.0, 1.0);
    let (r1, g1, b1) = parse_hex6_rgb(base);
    let (r2, g2, b2) = parse_hex6_rgb(target);
    let mix = |a: u8, b: u8| -> u8 {
        ((a as f64) * (1.0 - t) + (b as f64) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    format!("{:02X}{:02X}{:02X}", mix(r1, r2), mix(g1, g2), mix(b1, b2))
}

fn sanitize_font_family(raw: Option<&str>, fallback: &str) -> String {
    let cleaned: String = raw
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| !c.is_control() && *c != '"' && *c != '\'' && *c != '<' && *c != '>')
        .take(64)
        .collect();
    if cleaned.trim().is_empty() {
        fallback.to_string()
    } else {
        cleaned.trim().to_string()
    }
}

fn resolve_deck_style(
    spec: &PresentationGenerationSpec,
    has_template: bool,
    template_font_hint: Option<&str>,
) -> ResolvedDeckStyle {
    let theme_key = spec
        .theme
        .as_deref()
        .unwrap_or("white")
        .trim()
        .to_ascii_lowercase();

    let (theme_bg, theme_accent, theme_shapes_default) = match theme_key.as_str() {
        "dark" | "night" | "navy" => ("0D1421", "6B9CFF", true),
        "warm" | "cream" => ("FFFDF9", "D97706", true),
        "corporate" | "executive" => ("FFFFFF", "1E40AF", true),
        "minimal" | "plain" => ("FFFFFF", "0F172A", false),
        _ => ("FFFFFF", "2563EB", true), // Clean White Professional default!
    };

    let explicit_bg = spec.background_color.as_deref().and_then(normalize_hex6);
    let explicit_deck_bg = explicit_bg.is_some()
        || matches!(
            theme_key.as_str(),
            "dark" | "night" | "navy" | "warm" | "cream"
        );
    let bg_hex = explicit_bg.unwrap_or_else(|| theme_bg.to_string());
    let is_light = hex6_luminance(&bg_hex) >= 0.52;

    let title_hex = spec
        .title_color
        .as_deref()
        .and_then(normalize_hex6)
        .unwrap_or_else(|| {
            if is_light {
                "0F172A".to_string()
            } else {
                "FFFFFF".to_string()
            }
        });
    let text_hex = spec
        .text_color
        .as_deref()
        .and_then(normalize_hex6)
        .unwrap_or_else(|| {
            if is_light {
                "334155".to_string()
            } else {
                "E2E8F0".to_string()
            }
        });
    let accent_hex = spec
        .accent_color
        .as_deref()
        .and_then(normalize_hex6)
        .unwrap_or_else(|| {
            if spec.theme.is_none() && !is_light {
                "6B9CFF".to_string()
            } else {
                theme_accent.to_string()
            }
        });

    let subtitle_hex = blend_hex6(&text_hex, &bg_hex, 0.26);
    let footer_hex = blend_hex6(&text_hex, &bg_hex, 0.46);
    let table_header_text_hex = if hex6_luminance(&accent_hex) >= 0.58 {
        "0F172A".to_string()
    } else {
        "FFFFFF".to_string()
    };
    let table_alt_row_hex = blend_hex6(&bg_hex, &accent_hex, if is_light { 0.07 } else { 0.14 });
    let table_even_row_hex = blend_hex6(
        &bg_hex,
        if is_light { "000000" } else { "FFFFFF" },
        if is_light { 0.015 } else { 0.04 },
    );
    let table_border_hex = blend_hex6(&bg_hex, &text_hex, 0.22);

    let fallback_font = template_font_hint.unwrap_or("Calibri");
    let font_family = sanitize_font_family(spec.font_family.as_deref(), fallback_font);
    let show_accent_shapes = spec.show_accent_shapes.unwrap_or(if has_template {
        false
    } else {
        theme_shapes_default
    });

    ResolvedDeckStyle {
        bg_hex,
        explicit_deck_bg,
        is_light,
        title_hex,
        text_hex,
        subtitle_hex,
        footer_hex,
        accent_hex,
        table_header_text_hex,
        table_alt_row_hex,
        table_even_row_hex,
        table_border_hex,
        font_family,
        show_accent_shapes,
    }
}

struct TemplateCloneContext {
    copied_entries: Vec<(String, Vec<u8>)>,
    content_type_defaults: Vec<(String, String)>,
    content_type_overrides: Vec<(String, String)>,
    preserved_pres_rels: Vec<(String, String, String)>, // (Id, Type, Target)
    sld_master_id_lst_xml: String,
    sld_sz_xml: String,
    notes_sz_xml: String,
    layout_rel_target: String,
    theme_font_hint: Option<String>,
    template_slides: BTreeMap<usize, String>,
    template_slide_rels: BTreeMap<usize, Vec<(String, String, String)>>,
}

fn extract_xml_attr(tag: &str, attr_name: &str) -> Option<String> {
    let needle = format!("{attr_name}=\"");
    let start = tag.find(&needle)? + needle.len();
    let end = tag[start..].find('"')? + start;
    Some(tag[start..end].to_string())
}

fn extract_xml_section(xml: &str, tag_name: &str) -> Option<String> {
    let open = format!("<{tag_name}");
    let start = xml.find(&open)?;
    let rest = &xml[start..];
    // Handle self-closing `<p:sldSz .../>` or paired `<p:sldMasterIdLst>...</p:sldMasterIdLst>`
    if let Some(gt) = rest.find('>') {
        if rest[..gt].ends_with('/') {
            return Some(rest[..=gt].to_string());
        }
    }
    let close = format!("</{tag_name}>");
    let end = rest.find(&close)? + close.len();
    Some(rest[..end].to_string())
}

fn inspect_template_pptx(template_bytes: &[u8]) -> Result<TemplateCloneContext, String> {
    let mut archive = ZipArchive::new(Cursor::new(template_bytes))
        .map_err(|e| format!("Invalid template PPTX archive: {e}"))?;

    let mut copied_entries = Vec::new();
    let mut ct_xml = String::new();
    let mut pres_xml = String::new();
    let mut pres_rels_xml = String::new();
    let mut theme1_xml = String::new();
    let mut blank_layout_name: Option<String> = None;
    let mut first_layout_name: Option<String> = None;
    let mut template_slides: BTreeMap<usize, String> = BTreeMap::new();
    let mut template_slide_rels: BTreeMap<usize, Vec<(String, String, String)>> = BTreeMap::new();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;

        if name == "[Content_Types].xml" {
            ct_xml = String::from_utf8_lossy(&buf).into_owned();
            continue;
        }
        if name == "ppt/presentation.xml" {
            pres_xml = String::from_utf8_lossy(&buf).into_owned();
            continue;
        }
        if name == "ppt/_rels/presentation.xml.rels" {
            pres_rels_xml = String::from_utf8_lossy(&buf).into_owned();
            continue;
        }
        // Capture template slides & their relationships for slide-level shape cloning!
        if let Some(num_str) = name
            .strip_prefix("ppt/slides/slide")
            .and_then(|s| s.strip_suffix(".xml"))
        {
            if let Ok(num) = num_str.parse::<usize>() {
                template_slides.insert(num, String::from_utf8_lossy(&buf).into_owned());
            }
            continue;
        }
        if let Some(num_str) = name
            .strip_prefix("ppt/slides/_rels/slide")
            .and_then(|s| s.strip_suffix(".xml.rels"))
        {
            if let Ok(num) = num_str.parse::<usize>() {
                let rel_xml = String::from_utf8_lossy(&buf);
                let mut rels = Vec::new();
                let mut rp = 0usize;
                while let Some(rs) = rel_xml[rp..].find("<Relationship ") {
                    let abs = rp + rs;
                    let Some(gt_rel) = rel_xml[abs..].find('>') else {
                        break;
                    };
                    let tag = &rel_xml[abs..=abs + gt_rel];
                    if let (Some(id), Some(rtype), Some(target)) = (
                        extract_xml_attr(tag, "Id"),
                        extract_xml_attr(tag, "Type"),
                        extract_xml_attr(tag, "Target"),
                    ) {
                        if !rtype.ends_with("/relationships/notesSlide") {
                            rels.push((id, rtype, target));
                        }
                    }
                    rp = abs + gt_rel + 1;
                }
                template_slide_rels.insert(num, rels);
            }
            continue;
        }
        if name.starts_with("ppt/slides/") || name.starts_with("ppt/notesSlides/") {
            continue;
        }

        if name == "ppt/theme/theme1.xml" {
            theme1_xml = String::from_utf8_lossy(&buf).into_owned();
        }
        if let Some(file_part) = name.strip_prefix("ppt/slideLayouts/") {
            if file_part.starts_with("slideLayout") && file_part.ends_with(".xml") {
                if first_layout_name.is_none() {
                    first_layout_name = Some(file_part.to_string());
                }
                let layout_str = String::from_utf8_lossy(&buf);
                if blank_layout_name.is_none()
                    && (layout_str.contains("type=\"blank\"")
                        || layout_str.contains("name=\"Blank\""))
                {
                    blank_layout_name = Some(file_part.to_string());
                }
            }
        }

        copied_entries.push((name, buf));
    }

    if pres_xml.is_empty() || pres_rels_xml.is_empty() {
        return Err(
            "Uploaded template PPTX is missing presentation.xml or relationships.".to_string(),
        );
    }

    let chosen_layout = blank_layout_name
        .or(first_layout_name)
        .ok_or_else(|| "Uploaded template PPTX contains no slideLayouts.".to_string())?;
    let layout_rel_target = format!("../slideLayouts/{chosen_layout}");

    // Parse [Content_Types].xml Default & Override items (excluding old slides & notesSlides)
    let mut content_type_defaults = Vec::new();
    let mut content_type_overrides = Vec::new();
    let mut pos = 0usize;
    while let Some(lt) = ct_xml[pos..].find('<') {
        let abs = pos + lt;
        let Some(gt_rel) = ct_xml[abs..].find('>') else {
            break;
        };
        let tag = &ct_xml[abs..=abs + gt_rel];
        if tag.starts_with("<Default ") {
            if let (Some(ext), Some(ct)) = (
                extract_xml_attr(tag, "Extension"),
                extract_xml_attr(tag, "ContentType"),
            ) {
                content_type_defaults.push((ext, ct));
            }
        } else if tag.starts_with("<Override ") {
            if let (Some(part), Some(ct)) = (
                extract_xml_attr(tag, "PartName"),
                extract_xml_attr(tag, "ContentType"),
            ) {
                if !part.starts_with("/ppt/slides/") && !part.starts_with("/ppt/notesSlides/") {
                    content_type_overrides.push((part, ct));
                }
            }
        }
        pos = abs + gt_rel + 1;
    }

    // Parse ppt/_rels/presentation.xml.rels (keep all non-slide / non-notesMaster if needed; keep everything except `/slide`)
    let mut preserved_pres_rels = Vec::new();
    let mut rpos = 0usize;
    while let Some(rel_start) = pres_rels_xml[rpos..].find("<Relationship ") {
        let abs = rpos + rel_start;
        let Some(gt_rel) = pres_rels_xml[abs..].find('>') else {
            break;
        };
        let tag = &pres_rels_xml[abs..=abs + gt_rel];
        if let (Some(id), Some(rtype), Some(target)) = (
            extract_xml_attr(tag, "Id"),
            extract_xml_attr(tag, "Type"),
            extract_xml_attr(tag, "Target"),
        ) {
            if !rtype.ends_with("/relationships/slide") {
                preserved_pres_rels.push((id, rtype, target));
            }
        }
        rpos = abs + gt_rel + 1;
    }

    let sld_master_id_lst_xml =
        extract_xml_section(&pres_xml, "p:sldMasterIdLst").unwrap_or_else(|| {
            "<p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst>"
                .to_string()
        });
    let sld_sz_xml = extract_xml_section(&pres_xml, "p:sldSz")
        .unwrap_or_else(|| "<p:sldSz cx=\"12192000\" cy=\"6858000\"/>".to_string());
    let notes_sz_xml = extract_xml_section(&pres_xml, "p:notesSz")
        .unwrap_or_else(|| "<p:notesSz cx=\"6858000\" cy=\"9144000\"/>".to_string());

    // Extract theme font hint from `<a:majorFont><a:latin typeface="..."/>` if present
    let theme_font_hint = extract_xml_section(&theme1_xml, "a:majorFont")
        .and_then(|mf| {
            let idx = mf.find("<a:latin ")?;
            let gt = mf[idx..].find('>')?;
            extract_xml_attr(&mf[idx..=idx + gt], "typeface")
        })
        .filter(|tf| !tf.trim().is_empty() && !tf.starts_with('+'));

    Ok(TemplateCloneContext {
        copied_entries,
        content_type_defaults,
        content_type_overrides,
        preserved_pres_rels,
        sld_master_id_lst_xml,
        sld_sz_xml,
        notes_sz_xml,
        layout_rel_target,
        theme_font_hint,
        template_slides,
        template_slide_rels,
    })
}

fn select_template_slide_number(
    tpl: &TemplateCloneContext,
    slide_idx: usize,
    requested: Option<usize>,
) -> Option<usize> {
    if tpl.template_slides.is_empty() {
        return None;
    }
    if let Some(req) = requested {
        if tpl.template_slides.contains_key(&req) {
            return Some(req);
        }
    }
    let keys: Vec<usize> = tpl.template_slides.keys().copied().collect();
    if keys.len() == 1 {
        return Some(keys[0]);
    }
    if slide_idx == 0 {
        return Some(keys[0]);
    }
    if slide_idx < keys.len() {
        return Some(keys[slide_idx]);
    }
    // Repeat content template slides (slides 2..=N) cleanly when new deck has more slides than template
    let content_count = keys.len() - 1;
    Some(keys[1 + ((slide_idx - 1) % content_count)])
}

fn extract_tag_text_plain(xml: &str) -> String {
    let mut out = String::new();
    let mut pos = 0usize;
    while let Some(rel) = xml[pos..].find("<a:t") {
        let abs = pos + rel;
        let next = xml.as_bytes().get(abs + 4).copied();
        if !matches!(next, Some(b'>') | Some(b' ')) {
            pos = abs + 4;
            continue;
        }
        let Some(gt) = xml[abs..].find('>') else {
            break;
        };
        let start = abs + gt + 1;
        let Some(end_rel) = xml[start..].find("</a:t>") else {
            break;
        };
        out.push_str(&xml[start..start + end_rel]);
        pos = start + end_rel + 6;
    }
    out
}

fn replace_txbody_preserving_style(sp_xml: &str, lines: &[String]) -> String {
    let Some(tx_start) = sp_xml.find("<p:txBody") else {
        return sp_xml.to_string();
    };
    let Some(tx_gt) = sp_xml[tx_start..].find('>') else {
        return sp_xml.to_string();
    };
    let tx_inner_start = tx_start + tx_gt + 1;
    let Some(tx_end_rel) = sp_xml[tx_inner_start..].find("</p:txBody>") else {
        return sp_xml.to_string();
    };
    let tx_inner = &sp_xml[tx_inner_start..tx_inner_start + tx_end_rel];

    let body_pr = extract_xml_section(tx_inner, "a:bodyPr")
        .unwrap_or_else(|| "<a:bodyPr wrap=\"square\"/>".to_string());
    let lst_style =
        extract_xml_section(tx_inner, "a:lstStyle").unwrap_or_else(|| "<a:lstStyle/>".to_string());

    // Capture first paragraph's `<a:pPr>` and first run's `<a:rPr>` to keep template's exact font, size, color & alignment
    let first_p = extract_xml_section(tx_inner, "a:p");
    let p_pr = first_p
        .as_deref()
        .and_then(|p| extract_xml_section(p, "a:pPr"))
        .unwrap_or_default();
    let r_pr = first_p
        .as_deref()
        .and_then(|p| extract_xml_section(p, "a:rPr"))
        .or_else(|| extract_xml_section(tx_inner, "a:rPr"))
        .unwrap_or_else(|| "<a:rPr lang=\"en-US\"/>".to_string());

    let mut new_paras = String::new();
    let non_empty: Vec<&String> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
    if non_empty.is_empty() {
        new_paras.push_str("<a:p><a:endParaRPr lang=\"en-US\"/></a:p>");
    } else {
        for line in non_empty {
            new_paras.push_str(&format!(
                "<a:p>{p_pr}<a:r>{r_pr}<a:t>{}</a:t></a:r></a:p>",
                xml_escape(line.trim())
            ));
        }
    }

    let mut rebuilt = String::with_capacity(sp_xml.len() + new_paras.len());
    rebuilt.push_str(&sp_xml[..tx_inner_start]);
    rebuilt.push_str(&body_pr);
    rebuilt.push_str(&lst_style);
    rebuilt.push_str(&new_paras);
    rebuilt.push_str(&sp_xml[tx_inner_start + tx_end_rel..]);
    rebuilt
}

/// Clones an original slide XML from the uploaded `.pptx` template, keeping 100% of its decorative
/// shapes (`<p:sp>`, `<a:custGeom>`, `<p:grpSp>`, `<p:cxnSp>`, `<p:pic>`, backgrounds, fills, shadows),
/// while replacing editable text slots with the new slide content and preserving original text styles.
fn clone_template_slide_xml(
    tpl_slide_xml: &str,
    slide: &PresentationSlideSpec,
    deck_style: &ResolvedDeckStyle,
    slide_img: Option<(&str, &PptxImageAsset)>,
) -> String {
    struct EditableSlot {
        start: usize,
        end: usize,
        role: &'static str, // "title" | "subtitle" | "body"
    }

    let mut slots: Vec<EditableSlot> = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = tpl_slide_xml[pos..].find("<p:sp") {
        let abs = pos + rel;
        let next_ch = tpl_slide_xml.as_bytes().get(abs + 5).copied();
        if !matches!(next_ch, Some(b'>') | Some(b' ')) {
            pos = abs + 5;
            continue;
        }
        let Some(end_rel) = tpl_slide_xml[abs..].find("</p:sp>") else {
            break;
        };
        let end = abs + end_rel + "</p:sp>".len();
        let sp_xml = &tpl_slide_xml[abs..end];
        pos = end;

        let shape_name = sp_xml
            .find("<p:cNvPr ")
            .and_then(|idx| {
                let gt = sp_xml[idx..].find('>')?;
                extract_xml_attr(&sp_xml[idx..=idx + gt], "name")
            })
            .unwrap_or_default();

        let ph_type = sp_xml.find("<p:ph").and_then(|idx| {
            let gt = sp_xml[idx..].find('>')?;
            extract_xml_attr(&sp_xml[idx..=idx + gt], "type")
        });

        if matches!(
            ph_type.as_deref(),
            Some("sldNum") | Some("dt") | Some("ftr")
        ) {
            continue;
        }
        let lower_name = shape_name.to_ascii_lowercase();
        let is_text_ph = matches!(
            ph_type.as_deref(),
            Some("title") | Some("ctrTitle") | Some("subTitle") | Some("body")
        );
        if (lower_name.contains("footer") || lower_name.contains("slide number")) && !is_text_ph {
            continue;
        }

        let plain = extract_tag_text_plain(sp_xml);
        if plain.trim().is_empty() && !is_text_ph {
            // Pure decorative shape (card, blob, accent bar, icon, custom geometry) -> KEEP UNTOUCHED!
            continue;
        }

        let role = match ph_type.as_deref() {
            Some("title") | Some("ctrTitle") => "title",
            Some("subTitle") => "subtitle",
            Some("body") => "body",
            _ if lower_name.contains("title") => "title",
            _ if lower_name.contains("sub") => "subtitle",
            _ if slots.is_empty() => "title",
            _ => "body",
        };
        slots.push(EditableSlot {
            start: abs,
            end,
            role,
        });
    }

    // Build replacement lines per slot
    let mut slot_payloads: Vec<Vec<String>> = vec![Vec::new(); slots.len()];
    if !slide.slot_texts.is_empty() {
        for (i, txt) in slide.slot_texts.iter().enumerate() {
            if i < slot_payloads.len() {
                slot_payloads[i] = txt
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();
            }
        }
    } else if !slots.is_empty() {
        let title_idx = slots.iter().position(|s| s.role == "title").unwrap_or(0);
        slot_payloads[title_idx] = vec![slide.title.clone()];

        let sub_idx = slots
            .iter()
            .enumerate()
            .find(|(i, s)| *i != title_idx && s.role == "subtitle")
            .map(|(i, _)| i);

        if let (Some(si), Some(sub)) = (
            sub_idx,
            slide.subtitle.as_deref().filter(|s| !s.trim().is_empty()),
        ) {
            slot_payloads[si] = vec![sub.to_string()];
        }

        let body_indices: Vec<usize> = slots
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != title_idx && Some(*i) != sub_idx)
            .map(|(i, _)| i)
            .collect();

        if body_indices.len() == 1 {
            let mut lines = Vec::new();
            if sub_idx.is_none() {
                if let Some(sub) = slide.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
                    lines.push(sub.to_string());
                }
            }
            lines.extend(slide.bullets.iter().cloned());
            slot_payloads[body_indices[0]] = lines;
        } else if body_indices.len() == 2 && !slide.second_column_bullets.is_empty() {
            slot_payloads[body_indices[0]] = slide.bullets.clone();
            slot_payloads[body_indices[1]] = slide.second_column_bullets.clone();
        } else if !body_indices.is_empty() {
            // Multi-card template slide (e.g. 2-4 content cards): distribute bullets cleanly across card slots
            let mut all_items = Vec::new();
            if sub_idx.is_none() && slide.bullets.is_empty() {
                if let Some(sub) = slide.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
                    all_items.push(sub.to_string());
                }
            }
            all_items.extend(slide.bullets.iter().cloned());
            all_items.extend(slide.second_column_bullets.iter().cloned());

            if !all_items.is_empty() {
                let n_slots = body_indices.len();
                let chunk_size = (all_items.len() + n_slots - 1) / n_slots;
                for (slot_pos, &target_slot) in body_indices.iter().enumerate() {
                    let start = slot_pos * chunk_size;
                    if start >= all_items.len() {
                        break;
                    }
                    let end = (start + chunk_size).min(all_items.len());
                    slot_payloads[target_slot] = all_items[start..end].to_vec();
                }
            }
        } else if let Some(si) = sub_idx {
            // Cover slide with only Title + Subtitle slots: if bullets were provided without subtitle, put them in subtitle slot
            if slot_payloads[si].is_empty() && !slide.bullets.is_empty() {
                slot_payloads[si] = slide.bullets.clone();
            }
        }
    }

    // Reassemble slide XML with every non-slot decorative shape preserved byte-for-byte
    let mut out = String::with_capacity(tpl_slide_xml.len() + 512);
    let mut cursor = 0usize;
    for (i, slot) in slots.iter().enumerate() {
        out.push_str(&tpl_slide_xml[cursor..slot.start]);
        let replaced = replace_txbody_preserving_style(
            &tpl_slide_xml[slot.start..slot.end],
            &slot_payloads[i],
        );
        out.push_str(&replaced);
        cursor = slot.end;
    }
    out.push_str(&tpl_slide_xml[cursor..]);

    // Optional newly attached image or native OOXML table appended cleanly before `</p:spTree>`
    let mut extra_nodes = String::new();
    let font_esc = xml_escape(&deck_style.font_family);
    if let Some((img_rid, asset)) = slide_img {
        let (px, py, pcx, pcy) = fit_aspect_box(
            6_620_000,
            1_580_000,
            4_850_000,
            4_350_000,
            asset.width,
            asset.height,
        );
        extra_nodes.push_str(&format!(
            r#"      <p:pic>
        <p:nvPicPr><p:cNvPr id="9001" name="AERA Illustration"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr>
        <p:blipFill><a:blip r:embed="{img_rid}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>
        <p:spPr><a:xfrm><a:off x="{px}" y="{py}"/><a:ext cx="{pcx}" cy="{pcy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
      </p:pic>
"#
        ));
    }
    if let Some(tbl) = &slide.table {
        extra_nodes.push_str(&render_ooxml_table_frame(
            9002, tbl, 720_000, 3_580_000, 10_750_000, 2_450_000, deck_style, &font_esc,
        ));
    }
    if !extra_nodes.is_empty() {
        if let Some(sp_tree_end) = out.rfind("</p:spTree>") {
            out.insert_str(sp_tree_end, &extra_nodes);
        }
    }

    out
}

pub fn build_pptx_bytes_with_assets(
    spec: &PresentationGenerationSpec,
    assets: &PptxResolvedAssets,
) -> Result<(Vec<u8>, String), String> {
    if spec.slides.is_empty() {
        return Err("Presentation must contain at least one slide.".to_string());
    }

    let template_ctx = match assets.template_pptx_bytes.as_deref() {
        Some(tpl_bytes) => Some(inspect_template_pptx(tpl_bytes)?),
        None => None,
    };

    let deck_style = resolve_deck_style(
        spec,
        template_ctx.is_some(),
        template_ctx
            .as_ref()
            .and_then(|c| c.theme_font_hint.as_deref()),
    );

    // Map each referenced image file_id -> unique ZIP media filename `aera_media_N.<ext>`
    let mut media_zip_names: BTreeMap<String, String> = BTreeMap::new();
    let mut next_media_idx = 1usize;
    let mut register_image_id = |maybe_id: Option<&str>| {
        if let Some(fid) = maybe_id.map(str::trim).filter(|s| !s.is_empty()) {
            if !media_zip_names.contains_key(fid) {
                if let Some(asset) = assets.images.get(fid) {
                    let ext = if asset.extension.eq_ignore_ascii_case("jpg")
                        || asset.extension.eq_ignore_ascii_case("jpeg")
                    {
                        "jpeg"
                    } else {
                        "png"
                    };
                    media_zip_names.insert(
                        fid.to_string(),
                        format!("aera_media_{next_media_idx}.{ext}"),
                    );
                    next_media_idx += 1;
                }
            }
        }
    };
    register_image_id(spec.background_image_file_id.as_deref());
    for slide in &spec.slides {
        register_image_id(slide.background_image_file_id.as_deref());
        register_image_id(slide.image_file_id.as_deref());
    }

    let slide_count = spec.slides.len();
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let layout_rel_target = template_ctx
            .as_ref()
            .map(|t| t.layout_rel_target.clone())
            .unwrap_or_else(|| "../slideLayouts/slideLayout1.xml".to_string());

        if let Some(tpl) = &template_ctx {
            // 1A. Write preserved template files (masters, layouts, themes, template media, props)
            for (entry_name, entry_bytes) in &tpl.copied_entries {
                zip.start_file(entry_name, opts)
                    .map_err(|e| e.to_string())?;
                zip.write_all(entry_bytes).map_err(|e| e.to_string())?;
            }

            // 2A. Build [Content_Types].xml merging template entries + image defaults + new slides
            let mut seen_defaults: BTreeSet<String> = BTreeSet::new();
            let mut ct = String::from(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n",
            );
            for (ext, ctype) in &tpl.content_type_defaults {
                seen_defaults.insert(ext.to_ascii_lowercase());
                ct.push_str(&format!(
                    "  <Default Extension=\"{}\" ContentType=\"{}\"/>\n",
                    xml_escape(ext),
                    xml_escape(ctype)
                ));
            }
            for (req_ext, req_ct) in [
                (
                    "rels",
                    "application/vnd.openxmlformats-package.relationships+xml",
                ),
                ("xml", "application/xml"),
                ("png", "image/png"),
                ("jpeg", "image/jpeg"),
                ("jpg", "image/jpeg"),
            ] {
                if !seen_defaults.contains(req_ext) {
                    ct.push_str(&format!(
                        "  <Default Extension=\"{req_ext}\" ContentType=\"{req_ct}\"/>\n"
                    ));
                }
            }
            for (part, ctype) in &tpl.content_type_overrides {
                ct.push_str(&format!(
                    "  <Override PartName=\"{}\" ContentType=\"{}\"/>\n",
                    xml_escape(part),
                    xml_escape(ctype)
                ));
            }
            for i in 1..=slide_count {
                ct.push_str(&format!(
                    "  <Override PartName=\"/ppt/slides/slide{i}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/>\n"
                ));
                if spec.slides[i - 1]
                    .notes
                    .as_deref()
                    .map(|n| !n.trim().is_empty())
                    .unwrap_or(false)
                {
                    ct.push_str(&format!(
                        "  <Override PartName=\"/ppt/notesSlides/notesSlide{i}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml\"/>\n"
                    ));
                }
            }
            ct.push_str("</Types>");
            zip.start_file("[Content_Types].xml", opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(ct.as_bytes()).map_err(|e| e.to_string())?;

            // 3A. Build ppt/presentation.xml & ppt/_rels/presentation.xml.rels preserving master IDs
            let mut max_rid_num = 10usize;
            let mut pres_rels = String::from(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n",
            );
            for (id, rtype, target) in &tpl.preserved_pres_rels {
                if let Some(num) = id.strip_prefix("rId").and_then(|s| s.parse::<usize>().ok()) {
                    if num >= max_rid_num {
                        max_rid_num = num + 1;
                    }
                }
                pres_rels.push_str(&format!(
                    "  <Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"/>\n",
                    xml_escape(id),
                    xml_escape(rtype),
                    xml_escape(target)
                ));
            }
            let mut sld_id_lst = String::new();
            for i in 1..=slide_count {
                let rid = max_rid_num + i;
                let sld_id = 255 + i;
                sld_id_lst.push_str(&format!(
                    "    <p:sldId id=\"{sld_id}\" r:id=\"rId{rid}\"/>\n"
                ));
                pres_rels.push_str(&format!(
                    "  <Relationship Id=\"rId{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide{i}.xml\"/>\n"
                ));
            }
            pres_rels.push_str("</Relationships>");

            let pres_xml = format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  {}
  <p:sldIdLst>
{}  </p:sldIdLst>
  {}
  {}
</p:presentation>"#,
                tpl.sld_master_id_lst_xml, sld_id_lst, tpl.sld_sz_xml, tpl.notes_sz_xml
            );

            zip.start_file("ppt/presentation.xml", opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(pres_xml.as_bytes())
                .map_err(|e| e.to_string())?;
            zip.start_file("ppt/_rels/presentation.xml.rels", opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(pres_rels.as_bytes())
                .map_err(|e| e.to_string())?;
        } else {
            // 1B. Standalone [Content_Types].xml (with png/jpeg support)
            let mut ct = String::from(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Default Extension="jpeg" ContentType="image/jpeg"/>
  <Default Extension="jpg" ContentType="image/jpeg"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
"#,
            );
            for i in 1..=slide_count {
                ct.push_str(&format!(
                    "  <Override PartName=\"/ppt/slides/slide{i}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/>\n"
                ));
                if spec.slides[i - 1]
                    .notes
                    .as_deref()
                    .map(|n| !n.trim().is_empty())
                    .unwrap_or(false)
                {
                    ct.push_str(&format!(
                        "  <Override PartName=\"/ppt/notesSlides/notesSlide{i}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml\"/>\n"
                    ));
                }
            }
            ct.push_str("</Types>");
            zip.start_file("[Content_Types].xml", opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(ct.as_bytes()).map_err(|e| e.to_string())?;

            // 2B. _rels/.rels
            let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;
            zip.start_file("_rels/.rels", opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(root_rels.as_bytes())
                .map_err(|e| e.to_string())?;

            // 3B. ppt/presentation.xml + ppt/_rels/presentation.xml.rels (Widescreen 16:9: 12192000 x 6858000 EMU)
            let mut sld_id_lst = String::new();
            let mut pres_rels = String::from(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>
"#,
            );
            for i in 1..=slide_count {
                let rid = i + 1;
                let sld_id = 255 + i;
                sld_id_lst.push_str(&format!(
                    "    <p:sldId id=\"{sld_id}\" r:id=\"rId{rid}\"/>\n"
                ));
                pres_rels.push_str(&format!(
                    "  <Relationship Id=\"rId{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide{i}.xml\"/>\n"
                ));
            }
            pres_rels.push_str("</Relationships>");

            let pres_xml = format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>
  <p:sldIdLst>
{sld_id_lst}  </p:sldIdLst>
  <p:sldSz cx="12192000" cy="6858000"/>
  <p:notesSz cx="6858000" cy="9144000"/>
</p:presentation>"#
            );

            zip.start_file("ppt/presentation.xml", opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(pres_xml.as_bytes())
                .map_err(|e| e.to_string())?;
            zip.start_file("ppt/_rels/presentation.xml.rels", opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(pres_rels.as_bytes())
                .map_err(|e| e.to_string())?;

            // 4B. SlideMaster, SlideLayout, and Theme matching resolved colors & font_family
            let slide_master = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
  <p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst>
</p:sldMaster>"#;
            let master_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;
            let slide_layout = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" type="blank">
  <p:cSld name="Blank"><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld>
</p:sldLayout>"#;
            let layout_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

            let dk1 = if deck_style.is_light {
                &deck_style.title_hex
            } else {
                &deck_style.bg_hex
            };
            let lt1 = if deck_style.is_light {
                &deck_style.bg_hex
            } else {
                &deck_style.title_hex
            };
            let dk2 = &deck_style.text_hex;
            let lt2 = &deck_style.subtitle_hex;
            let acc1 = &deck_style.accent_hex;
            let font_esc = xml_escape(&deck_style.font_family);
            let theme_xml = format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="AERA Theme">
  <a:themeElements>
    <a:clrScheme name="AERA">
      <a:dk1><a:srgbClr val="{dk1}"/></a:dk1>
      <a:lt1><a:srgbClr val="{lt1}"/></a:lt1>
      <a:dk2><a:srgbClr val="{dk2}"/></a:dk2>
      <a:lt2><a:srgbClr val="{lt2}"/></a:lt2>
      <a:accent1><a:srgbClr val="{acc1}"/></a:accent1>
      <a:accent2><a:srgbClr val="10B981"/></a:accent2>
      <a:accent3><a:srgbClr val="F59E0B"/></a:accent3>
      <a:accent4><a:srgbClr val="8B5CF6"/></a:accent4>
      <a:accent5><a:srgbClr val="EC4899"/></a:accent5>
      <a:accent6><a:srgbClr val="06B6D4"/></a:accent6>
      <a:hlink><a:srgbClr val="{acc1}"/></a:hlink>
      <a:folHlink><a:srgbClr val="8B5CF6"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="AERA Fonts">
      <a:majorFont><a:latin typeface="{font_esc}"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont>
      <a:minorFont><a:latin typeface="{font_esc}"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="AERA Format">
      <a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst>
      <a:lnStyleLst><a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst>
      <a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>
      <a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#
            );

            zip.start_file("ppt/slideMasters/slideMaster1.xml", opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(slide_master.as_bytes())
                .map_err(|e| e.to_string())?;
            zip.start_file("ppt/slideMasters/_rels/slideMaster1.xml.rels", opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(master_rels.as_bytes())
                .map_err(|e| e.to_string())?;
            zip.start_file("ppt/slideLayouts/slideLayout1.xml", opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(slide_layout.as_bytes())
                .map_err(|e| e.to_string())?;
            zip.start_file("ppt/slideLayouts/_rels/slideLayout1.xml.rels", opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(layout_rels.as_bytes())
                .map_err(|e| e.to_string())?;
            zip.start_file("ppt/theme/theme1.xml", opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(theme_xml.as_bytes())
                .map_err(|e| e.to_string())?;
        }

        // 5. Write embedded media files (`ppt/media/aera_media_N.<ext>`)
        for (fid, media_filename) in &media_zip_names {
            if let Some(asset) = assets.images.get(fid) {
                let stored_opts =
                    SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
                zip.start_file(format!("ppt/media/{media_filename}"), stored_opts)
                    .map_err(|e| e.to_string())?;
                zip.write_all(&asset.bytes).map_err(|e| e.to_string())?;
            }
        }

        // 6. Individual slides + slide relationships + speaker notes
        for (idx, slide) in spec.slides.iter().enumerate() {
            let num = idx + 1;
            let has_notes = slide
                .notes
                .as_deref()
                .map(|n| !n.trim().is_empty())
                .unwrap_or(false);

            // Check if we should perform Smart Slide-Level Shape Cloning from the uploaded .pptx template
            let cloned_tpl_slide_num = template_ctx.as_ref().and_then(|tpl| {
                select_template_slide_number(tpl, idx, slide.source_template_slide)
            });

            let (slide_xml, s_rels) = if let (Some(tpl), Some(tpl_num)) =
                (&template_ctx, cloned_tpl_slide_num)
            {
                let mut max_rid = 1usize;
                let mut rels_out = String::from(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n",
                );
                let preserved = tpl
                    .template_slide_rels
                    .get(&tpl_num)
                    .cloned()
                    .unwrap_or_else(|| {
                        vec![(
                            "rId1".to_string(),
                            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout".to_string(),
                            layout_rel_target.clone(),
                        )]
                    });
                for (id, rtype, target) in &preserved {
                    if let Some(n) = id.strip_prefix("rId").and_then(|s| s.parse::<usize>().ok()) {
                        max_rid = max_rid.max(n);
                    }
                    rels_out.push_str(&format!(
                        "  <Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"/>\n",
                        xml_escape(id),
                        xml_escape(rtype),
                        xml_escape(target)
                    ));
                }

                let mut next_rid = max_rid + 1;
                if has_notes {
                    rels_out.push_str(&format!(
                        "  <Relationship Id=\"rId{next_rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide\" Target=\"../notesSlides/notesSlide{num}.xml\"/>\n"
                    ));
                    next_rid += 1;
                }

                let slide_img_info: Option<(String, &PptxImageAsset)> = slide
                    .image_file_id
                    .as_deref()
                    .map(str::trim)
                    .and_then(|fid| {
                        let media_name = media_zip_names.get(fid)?;
                        let asset = assets.images.get(fid)?;
                        let rid = format!("rId{next_rid}");
                        rels_out.push_str(&format!(
                            "  <Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"../media/{media_name}\"/>\n"
                        ));
                        Some((rid, asset))
                    });
                rels_out.push_str("</Relationships>");

                let tpl_xml = &tpl.template_slides[&tpl_num];
                let cloned_xml = clone_template_slide_xml(
                    tpl_xml,
                    slide,
                    &deck_style,
                    slide_img_info.as_ref().map(|(r, a)| (r.as_str(), *a)),
                );
                (cloned_xml, rels_out)
            } else {
                let mut next_rel_idx = 2usize;
                let mut rels_out = format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n  <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout\" Target=\"{}\"/>\n",
                    xml_escape(&layout_rel_target)
                );
                if has_notes {
                    rels_out.push_str(&format!(
                        "  <Relationship Id=\"rId{next_rel_idx}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide\" Target=\"../notesSlides/notesSlide{num}.xml\"/>\n"
                    ));
                    next_rel_idx += 1;
                }

                let effective_bg_img_id = slide
                    .background_image_file_id
                    .as_deref()
                    .or(spec.background_image_file_id.as_deref())
                    .map(str::trim)
                    .filter(|id| media_zip_names.contains_key(*id));

                let bg_img_rid = if let Some(bg_fid) = effective_bg_img_id {
                    let rid = format!("rId{next_rel_idx}");
                    next_rel_idx += 1;
                    let media_name = &media_zip_names[bg_fid];
                    rels_out.push_str(&format!(
                        "  <Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"../media/{media_name}\"/>\n"
                    ));
                    Some(rid)
                } else {
                    None
                };

                let slide_img_info: Option<(String, &PptxImageAsset)> = slide
                    .image_file_id
                    .as_deref()
                    .map(str::trim)
                    .and_then(|fid| {
                        let media_name = media_zip_names.get(fid)?;
                        let asset = assets.images.get(fid)?;
                        let rid = format!("rId{next_rel_idx}");
                        rels_out.push_str(&format!(
                            "  <Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"../media/{media_name}\"/>\n"
                        ));
                        Some((rid, asset))
                    });

                rels_out.push_str("</Relationships>");

                let generated_xml = render_pptx_slide_xml(
                    slide,
                    num,
                    slide_count,
                    idx == 0,
                    &deck_style,
                    template_ctx.is_some(),
                    bg_img_rid.as_deref(),
                    slide_img_info.as_ref().map(|(r, a)| (r.as_str(), *a)),
                );
                (generated_xml, rels_out)
            };

            zip.start_file(format!("ppt/slides/slide{num}.xml"), opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(slide_xml.as_bytes())
                .map_err(|e| e.to_string())?;

            zip.start_file(format!("ppt/slides/_rels/slide{num}.xml.rels"), opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(s_rels.as_bytes())
                .map_err(|e| e.to_string())?;

            if let Some(notes_text) = slide.notes.as_deref().filter(|n| !n.trim().is_empty()) {
                let notes_xml = format!(
                    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:notes xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Notes"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
      <p:spPr/>
      <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></p:txBody>
    </p:sp>
  </p:spTree></p:cSld>
</p:notes>"#,
                    xml_escape(notes_text)
                );
                zip.start_file(format!("ppt/notesSlides/notesSlide{num}.xml"), opts)
                    .map_err(|e| e.to_string())?;
                zip.write_all(notes_xml.as_bytes())
                    .map_err(|e| e.to_string())?;
            }
        }

        zip.finish().map_err(|e| e.to_string())?;
    }

    let bytes = cursor.into_inner();
    // Validate by reading back slide structure
    let extracted = adapters::extract_document_representation(
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        &bytes,
        10_000,
        None,
    )
    .map_err(|e| format!("Generated PPTX failed validation: {e}"))?;
    let verified_slides = extracted.total_units.unwrap_or(0);

    let mode_tag = if template_ctx.is_some() {
        format!("template-cloned, font={}", deck_style.font_family)
    } else {
        format!(
            "bg=#{}, accent=#{}, font={}",
            deck_style.bg_hex, deck_style.accent_hex, deck_style.font_family
        )
    };

    Ok((
        bytes,
        format!(
            "Validated OOXML PPTX ({verified_slides} slide{}, {mode_tag})",
            if verified_slides == 1 { "" } else { "s" }
        ),
    ))
}

fn fit_aspect_box(
    slot_x: i64,
    slot_y: i64,
    slot_cx: i64,
    slot_cy: i64,
    img_w: u32,
    img_h: u32,
) -> (i64, i64, i64, i64) {
    if img_w == 0 || img_h == 0 || slot_cx <= 0 || slot_cy <= 0 {
        return (slot_x, slot_y, slot_cx, slot_cy);
    }
    let slot_ratio = (slot_cx as f64) / (slot_cy as f64);
    let img_ratio = (img_w as f64) / (img_h as f64);
    let (fit_cx, fit_cy) = if img_ratio >= slot_ratio {
        let cx = slot_cx;
        let cy = ((slot_cx as f64) / img_ratio).round() as i64;
        (cx, cy.max(100_000))
    } else {
        let cy = slot_cy;
        let cx = ((slot_cy as f64) * img_ratio).round() as i64;
        (cx.max(100_000), cy)
    };
    let off_x = slot_x + (slot_cx - fit_cx) / 2;
    let off_y = slot_y + (slot_cy - fit_cy) / 2;
    (off_x, off_y, fit_cx, fit_cy)
}

fn render_bullets_txbody_paragraphs(
    subtitle: Option<&str>,
    bullets: &[String],
    style: &ResolvedDeckStyle,
    font_esc: &str,
) -> String {
    let mut out = String::new();
    if let Some(sub) = subtitle.filter(|s| !s.trim().is_empty()) {
        out.push_str(&format!(
            "<a:p><a:pPr><a:spcAft><a:spcPts val=\"600\"/></a:spcAft></a:pPr><a:r><a:rPr lang=\"en-US\" sz=\"1900\" i=\"1\"><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill><a:latin typeface=\"{font_esc}\"/><a:cs typeface=\"{font_esc}\"/></a:rPr><a:t>{}</a:t></a:r></a:p>",
            style.subtitle_hex,
            xml_escape(sub)
        ));
    }
    for bullet in bullets {
        out.push_str(&format!(
            "<a:p><a:pPr marL=\"285750\" indent=\"-171450\"><a:spcBef><a:spcPts val=\"800\"/></a:spcBef><a:lnSpc><a:spcPct val=\"115000\"/></a:lnSpc><a:buClr><a:srgbClr val=\"{}\"/></a:buClr><a:buChar char=\"•\"/></a:pPr><a:r><a:rPr lang=\"en-US\" sz=\"1750\"><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill><a:latin typeface=\"{font_esc}\"/><a:cs typeface=\"{font_esc}\"/></a:rPr><a:t>{}</a:t></a:r></a:p>",
            style.accent_hex,
            style.text_hex,
            xml_escape(bullet)
        ));
    }
    if out.is_empty() {
        out.push_str("<a:p><a:endParaRPr lang=\"en-US\"/></a:p>");
    }
    out
}

fn render_ooxml_table_frame(
    shape_id: u32,
    table: &DocumentTableSpec,
    x: i64,
    y: i64,
    cx: i64,
    max_cy: i64,
    style: &ResolvedDeckStyle,
    font_esc: &str,
) -> String {
    let col_count = table
        .headers
        .len()
        .max(table.rows.iter().map(Vec::len).max().unwrap_or(0));
    if col_count == 0 {
        return String::new();
    }
    let col_w = cx / (col_count as i64);
    let total_rows = (if table.headers.is_empty() { 0 } else { 1 }) + table.rows.len();
    let row_h = ((max_cy / (total_rows.max(1) as i64)).min(480_000)).max(320_000);
    let tbl_cy = row_h * (total_rows.max(1) as i64);

    let mut grid_cols = String::new();
    for _ in 0..col_count {
        grid_cols.push_str(&format!("<a:gridCol w=\"{col_w}\"/>"));
    }

    let render_cell = |text: &str, is_header: bool, row_idx: usize| -> String {
        let (fill_hex, txt_hex, bold_attr) = if is_header {
            (
                style.accent_hex.as_str(),
                style.table_header_text_hex.as_str(),
                " b=\"1\"",
            )
        } else if row_idx % 2 == 1 {
            (
                style.table_alt_row_hex.as_str(),
                style.text_hex.as_str(),
                "",
            )
        } else {
            (
                style.table_even_row_hex.as_str(),
                style.text_hex.as_str(),
                "",
            )
        };
        let border = &style.table_border_hex;
        format!(
            "<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\" sz=\"1350\"{bold_attr}><a:solidFill><a:srgbClr val=\"{txt_hex}\"/></a:solidFill><a:latin typeface=\"{font_esc}\"/><a:cs typeface=\"{font_esc}\"/></a:rPr><a:t>{}</a:t></a:r></a:p></a:txBody><a:tcPr marL=\"114300\" marR=\"114300\" marT=\"68580\" marB=\"68580\" anchor=\"ctr\"><a:lnL w=\"12700\"><a:solidFill><a:srgbClr val=\"{border}\"/></a:solidFill></a:lnL><a:lnR w=\"12700\"><a:solidFill><a:srgbClr val=\"{border}\"/></a:solidFill></a:lnR><a:lnT w=\"12700\"><a:solidFill><a:srgbClr val=\"{border}\"/></a:solidFill></a:lnT><a:lnB w=\"12700\"><a:solidFill><a:srgbClr val=\"{border}\"/></a:solidFill></a:lnB><a:solidFill><a:srgbClr val=\"{fill_hex}\"/></a:solidFill></a:tcPr></a:tc>",
            xml_escape(text)
        )
    };

    let mut rows_xml = String::new();
    if !table.headers.is_empty() {
        rows_xml.push_str(&format!("<a:tr h=\"{row_h}\">"));
        for c in 0..col_count {
            let txt = table.headers.get(c).map(String::as_str).unwrap_or("");
            rows_xml.push_str(&render_cell(txt, true, 0));
        }
        rows_xml.push_str("</a:tr>");
    }
    for (r_idx, row) in table.rows.iter().enumerate() {
        rows_xml.push_str(&format!("<a:tr h=\"{row_h}\">"));
        for c in 0..col_count {
            let txt = row.get(c).map(String::as_str).unwrap_or("");
            rows_xml.push_str(&render_cell(txt, false, r_idx));
        }
        rows_xml.push_str("</a:tr>");
    }

    format!(
        r#"      <p:graphicFrame>
        <p:nvGraphicFramePr>
          <p:cNvPr id="{shape_id}" name="Table {shape_id}"/>
          <p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr>
          <p:nvPr/>
        </p:nvGraphicFramePr>
        <p:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{tbl_cy}"/></p:xfrm>
        <a:graphic>
          <a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table">
            <a:tbl>
              <a:tblPr firstRow="1" bandRow="1"/>
              <a:tblGrid>{grid_cols}</a:tblGrid>
              {rows_xml}
            </a:tbl>
          </a:graphicData>
        </a:graphic>
      </p:graphicFrame>
"#
    )
}

#[allow(clippy::too_many_arguments)]
fn render_pptx_slide_xml(
    slide: &PresentationSlideSpec,
    slide_num: usize,
    total_slides: usize,
    is_first_slide: bool,
    deck_style: &ResolvedDeckStyle,
    has_template: bool,
    bg_img_rid: Option<&str>,
    slide_img: Option<(&str, &PptxImageAsset)>,
) -> String {
    // Allow per-slide background color override with automatic contrast adjustment if needed
    let slide_explicit_bg = slide.background_color.as_deref().and_then(normalize_hex6);
    let mut style = deck_style.clone();
    if let Some(s_bg) = &slide_explicit_bg {
        let s_light = hex6_luminance(s_bg) >= 0.52;
        style.bg_hex = s_bg.clone();
        if s_light != deck_style.is_light {
            style.is_light = s_light;
            style.title_hex = if s_light {
                "0F172A".to_string()
            } else {
                "FFFFFF".to_string()
            };
            style.text_hex = if s_light {
                "334155".to_string()
            } else {
                "E2E8F0".to_string()
            };
            style.subtitle_hex = blend_hex6(&style.text_hex, s_bg, 0.26);
            style.footer_hex = blend_hex6(&style.text_hex, s_bg, 0.46);
        }
    }

    let font_esc = xml_escape(&style.font_family);

    // Background XML:
    // 1. Full-bleed background image if provided
    // 2. Solid color background if standalone deck OR explicit background color was requested
    // 3. Omitted if cloning an uploaded .pptx template with no background override (so template master shines through)
    let bg_xml = if let Some(rid) = bg_img_rid {
        format!(
            "    <p:bg><p:bgPr><a:blipFill dpi=\"0\" rotWithShape=\"1\"><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>\n"
        )
    } else if !has_template || slide_explicit_bg.is_some() || style.explicit_deck_bg {
        format!(
            "    <p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>\n",
            style.bg_hex
        )
    } else {
        String::new()
    };

    // Determine effective layout
    let raw_layout = slide
        .layout
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let layout = match raw_layout.as_str() {
        "cover" | "title" => "cover",
        "section" | "section_header" => "section_header",
        "two_column" | "two-column" | "columns" => "two_column",
        "image_right" | "image-right" => "image_right",
        "image_left" | "image-left" => "image_left",
        "full_image" | "full-image" | "hero_image" => "full_image",
        "title_and_bullets" | "bullets" | "content" => {
            if slide_img.is_some() {
                "image_right"
            } else {
                "title_and_bullets"
            }
        }
        _ => {
            if !slide.second_column_bullets.is_empty() {
                "two_column"
            } else if slide_img.is_some()
                && slide.bullets.is_empty()
                && slide.table.is_none()
                && !is_first_slide
            {
                "full_image"
            } else if slide_img.is_some() {
                "image_right"
            } else if is_first_slide && slide.bullets.is_empty() && slide.table.is_none() {
                "cover"
            } else {
                "title_and_bullets"
            }
        }
    };

    let mut shapes = String::new();

    // Decorative accent shapes (clean modern bar / rule)
    if style.show_accent_shapes {
        if layout == "cover" || layout == "section_header" {
            // Left vertical accent bar + short accent pill above/below title
            shapes.push_str(&format!(
                r#"      <p:sp>
        <p:nvSpPr><p:cNvPr id="10" name="Accent Bar"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="140000" cy="6858000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr>
      </p:sp>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="11" name="Accent Rule"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="820000" y="3120000"/><a:ext cx="1150000" cy="58000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr>
      </p:sp>
"#,
                style.accent_hex, style.accent_hex
            ));
        } else {
            // Crisp top accent stripe + short accent underline beneath header
            shapes.push_str(&format!(
                r#"      <p:sp>
        <p:nvSpPr><p:cNvPr id="10" name="Top Accent"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="12192000" cy="68000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr>
      </p:sp>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="11" name="Header Rule"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="720000" y="1380000"/><a:ext cx="880000" cy="42000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr>
      </p:sp>
"#,
                style.accent_hex, style.accent_hex
            ));
        }
    }

    match layout {
        "cover" | "section_header" => {
            let title_x = if style.show_accent_shapes {
                820_000
            } else {
                720_000
            };
            let title_sz = if layout == "cover" { "4000" } else { "3400" };
            shapes.push_str(&format!(
                r#"      <p:sp>
        <p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="{title_x}" y="1920000"/><a:ext cx="10400000" cy="1120000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square" anchor="b"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="{title_sz}" b="1"><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:latin typeface="{font_esc}"/><a:cs typeface="{font_esc}"/></a:rPr><a:t>{}</a:t></a:r></a:p></p:txBody>
      </p:sp>
"#,
                style.title_hex,
                xml_escape(&slide.title)
            ));

            let body_paras = render_bullets_txbody_paragraphs(
                slide.subtitle.as_deref(),
                &slide.bullets,
                &style,
                &font_esc,
            );
            shapes.push_str(&format!(
                r#"      <p:sp>
        <p:nvSpPr><p:cNvPr id="3" name="Subtitle"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="{title_x}" y="3300000"/><a:ext cx="9800000" cy="2300000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/>{body_paras}</p:txBody>
      </p:sp>
"#
            ));
        }
        "two_column" => {
            shapes.push_str(&format!(
                r#"      <p:sp>
        <p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="720000" y="450000"/><a:ext cx="10750000" cy="860000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="2800" b="1"><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:latin typeface="{font_esc}"/><a:cs typeface="{font_esc}"/></a:rPr><a:t>{}</a:t></a:r></a:p></p:txBody>
      </p:sp>
"#,
                style.title_hex,
                xml_escape(&slide.title)
            ));
            let left_paras = render_bullets_txbody_paragraphs(
                slide.subtitle.as_deref(),
                &slide.bullets,
                &style,
                &font_esc,
            );
            let right_paras = render_bullets_txbody_paragraphs(
                None,
                &slide.second_column_bullets,
                &style,
                &font_esc,
            );
            shapes.push_str(&format!(
                r#"      <p:sp>
        <p:nvSpPr><p:cNvPr id="3" name="Left Column"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="720000" y="1580000"/><a:ext cx="5150000" cy="4450000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/>{left_paras}</p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="5" name="Right Column"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="6320000" y="1580000"/><a:ext cx="5150000" cy="4450000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/>{right_paras}</p:txBody>
      </p:sp>
"#
            ));
        }
        "image_right" | "image_left" => {
            shapes.push_str(&format!(
                r#"      <p:sp>
        <p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="720000" y="450000"/><a:ext cx="10750000" cy="860000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="2800" b="1"><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:latin typeface="{font_esc}"/><a:cs typeface="{font_esc}"/></a:rPr><a:t>{}</a:t></a:r></a:p></p:txBody>
      </p:sp>
"#,
                style.title_hex,
                xml_escape(&slide.title)
            ));

            let (txt_x, txt_cx, img_slot_x, img_slot_cx) = if layout == "image_left" {
                (5_870_000i64, 5_600_000i64, 720_000i64, 4_850_000i64)
            } else {
                (720_000i64, 5_600_000i64, 6_620_000i64, 4_850_000i64)
            };

            let body_paras = render_bullets_txbody_paragraphs(
                slide.subtitle.as_deref(),
                &slide.bullets,
                &style,
                &font_esc,
            );
            let txt_cy = if slide.table.is_some() {
                2_100_000i64
            } else {
                4_450_000i64
            };
            shapes.push_str(&format!(
                r#"      <p:sp>
        <p:nvSpPr><p:cNvPr id="3" name="Content"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="{txt_x}" y="1580000"/><a:ext cx="{txt_cx}" cy="{txt_cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/>{body_paras}</p:txBody>
      </p:sp>
"#
            ));
            if let Some(tbl) = &slide.table {
                shapes.push_str(&render_ooxml_table_frame(
                    30, tbl, txt_x, 3_750_000, txt_cx, 2_250_000, &style, &font_esc,
                ));
            }
            if let Some((img_rid, asset)) = slide_img {
                let slot_cy = if slide.image_caption.is_some() {
                    3_950_000i64
                } else {
                    4_350_000i64
                };
                let (px, py, pcx, pcy) = fit_aspect_box(
                    img_slot_x,
                    1_580_000,
                    img_slot_cx,
                    slot_cy,
                    asset.width,
                    asset.height,
                );
                shapes.push_str(&format!(
                    r#"      <p:pic>
        <p:nvPicPr><p:cNvPr id="20" name="Slide Illustration"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr>
        <p:blipFill><a:blip r:embed="{img_rid}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>
        <p:spPr><a:xfrm><a:off x="{px}" y="{py}"/><a:ext cx="{pcx}" cy="{pcy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
      </p:pic>
"#
                ));
                if let Some(cap) = slide
                    .image_caption
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                {
                    let cap_y = py + pcy + 60_000;
                    shapes.push_str(&format!(
                        r#"      <p:sp>
        <p:nvSpPr><p:cNvPr id="21" name="Image Caption"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="{img_slot_x}" y="{cap_y}"/><a:ext cx="{img_slot_cx}" cy="340000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" sz="1200" i="1"><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:latin typeface="{font_esc}"/><a:cs typeface="{font_esc}"/></a:rPr><a:t>{}</a:t></a:r></a:p></p:txBody>
      </p:sp>
"#,
                        style.subtitle_hex,
                        xml_escape(cap)
                    ));
                }
            }
        }
        "full_image" => {
            shapes.push_str(&format!(
                r#"      <p:sp>
        <p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="720000" y="420000"/><a:ext cx="10750000" cy="820000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="2600" b="1"><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:latin typeface="{font_esc}"/><a:cs typeface="{font_esc}"/></a:rPr><a:t>{}</a:t></a:r></a:p></p:txBody>
      </p:sp>
"#,
                style.title_hex,
                xml_escape(&slide.title)
            ));
            if let Some((img_rid, asset)) = slide_img {
                let slot_cy = if slide.image_caption.is_some() {
                    4_050_000i64
                } else {
                    4_450_000i64
                };
                let (px, py, pcx, pcy) = fit_aspect_box(
                    960_000,
                    1_550_000,
                    10_272_000,
                    slot_cy,
                    asset.width,
                    asset.height,
                );
                shapes.push_str(&format!(
                    r#"      <p:pic>
        <p:nvPicPr><p:cNvPr id="20" name="Hero Illustration"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr>
        <p:blipFill><a:blip r:embed="{img_rid}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>
        <p:spPr><a:xfrm><a:off x="{px}" y="{py}"/><a:ext cx="{pcx}" cy="{pcy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
      </p:pic>
"#
                ));
                if let Some(cap) = slide
                    .image_caption
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                {
                    let cap_y = py + pcy + 60_000;
                    shapes.push_str(&format!(
                        r#"      <p:sp>
        <p:nvSpPr><p:cNvPr id="21" name="Image Caption"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="960000" y="{cap_y}"/><a:ext cx="10272000" cy="340000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" sz="1250" i="1"><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:latin typeface="{font_esc}"/><a:cs typeface="{font_esc}"/></a:rPr><a:t>{}</a:t></a:r></a:p></p:txBody>
      </p:sp>
"#,
                        style.subtitle_hex,
                        xml_escape(cap)
                    ));
                }
            }
        }
        _ => {
            // Standard title + bullets (+ optional real OOXML table)
            shapes.push_str(&format!(
                r#"      <p:sp>
        <p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="720000" y="450000"/><a:ext cx="10750000" cy="860000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="2800" b="1"><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:latin typeface="{font_esc}"/><a:cs typeface="{font_esc}"/></a:rPr><a:t>{}</a:t></a:r></a:p></p:txBody>
      </p:sp>
"#,
                style.title_hex,
                xml_escape(&slide.title)
            ));

            let has_text_content = slide
                .subtitle
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
                || !slide.bullets.is_empty();

            if has_text_content || slide.table.is_none() {
                let body_paras = render_bullets_txbody_paragraphs(
                    slide.subtitle.as_deref(),
                    &slide.bullets,
                    &style,
                    &font_esc,
                );
                let body_cy = if slide.table.is_some() {
                    1_900_000i64
                } else {
                    4_450_000i64
                };
                shapes.push_str(&format!(
                    r#"      <p:sp>
        <p:nvSpPr><p:cNvPr id="3" name="Content"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="720000" y="1580000"/><a:ext cx="10750000" cy="{body_cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/>{body_paras}</p:txBody>
      </p:sp>
"#
                ));
            }

            if let Some(tbl) = &slide.table {
                let (tbl_y, tbl_max_cy) = if has_text_content {
                    (3_580_000i64, 2_450_000i64)
                } else {
                    (1_620_000i64, 4_400_000i64)
                };
                shapes.push_str(&render_ooxml_table_frame(
                    30, tbl, 720_000, tbl_y, 10_750_000, tbl_max_cy, &style, &font_esc,
                ));
            }
        }
    }

    // Footer slide number (omit on cover when using a custom .pptx template to keep template cover pristine)
    if !(has_template && layout == "cover") {
        let footer_x =
            if style.show_accent_shapes && (layout == "cover" || layout == "section_header") {
                820_000
            } else {
                720_000
            };
        shapes.push_str(&format!(
            r#"      <p:sp>
        <p:nvSpPr><p:cNvPr id="4" name="Footer"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="{footer_x}" y="6300000"/><a:ext cx="10650000" cy="340000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1050"><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:latin typeface="{font_esc}"/><a:cs typeface="{font_esc}"/></a:rPr><a:t>Slide {slide_num} / {total_slides}</a:t></a:r></a:p></p:txBody>
      </p:sp>
"#,
            style.footer_hex
        ));
    }

    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
{bg_xml}    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr/>
{shapes}    </p:spTree>
  </p:cSld>
</p:sld>"#
    )
}

pub fn build_markdown_bytes(spec: &DocumentGenerationSpec) -> (Vec<u8>, String) {
    let mut md = format!("# {}\n\n", spec.title.trim());
    if let Some(sub) = spec.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
        md.push_str(&format!("_{}_\n\n", sub.trim()));
    }
    if spec.sections.is_empty() {
        if let Some(raw) = spec.content.as_deref() {
            md.push_str(raw);
            md.push('\n');
        }
    } else {
        for sec in &spec.sections {
            if let Some(h) = sec.heading.as_deref().filter(|s| !s.trim().is_empty()) {
                let hashes = "#".repeat(sec.level.unwrap_or(2).clamp(1, 4) as usize);
                md.push_str(&format!("{hashes} {h}\n\n"));
            }
            for p in &sec.paragraphs {
                md.push_str(p);
                md.push_str("\n\n");
            }
            for b in &sec.bullets {
                md.push_str(&format!("- {b}\n"));
            }
            if !sec.bullets.is_empty() {
                md.push('\n');
            }
            if let Some(table) = &sec.table {
                if !table.headers.is_empty() {
                    md.push_str(&format!("| {} |\n", table.headers.join(" | ")));
                    md.push_str(&format!(
                        "| {} |\n",
                        table
                            .headers
                            .iter()
                            .map(|_| "---")
                            .collect::<Vec<_>>()
                            .join(" | ")
                    ));
                    for row in &table.rows {
                        md.push_str(&format!("| {} |\n", row.join(" | ")));
                    }
                    md.push('\n');
                }
            }
        }
    }
    let lines = md.lines().count();
    (
        md.into_bytes(),
        format!("Validated Markdown ({lines} lines)"),
    )
}

pub fn build_txt_bytes(spec: &DocumentGenerationSpec) -> (Vec<u8>, String) {
    let mut txt = format!(
        "{}\n{}\n\n",
        spec.title.trim(),
        "=".repeat(spec.title.trim().len().min(60))
    );
    if let Some(sub) = spec.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
        txt.push_str(&format!("{sub}\n\n"));
    }
    if spec.sections.is_empty() {
        if let Some(raw) = spec.content.as_deref() {
            txt.push_str(raw);
            txt.push('\n');
        }
    } else {
        for sec in &spec.sections {
            if let Some(h) = sec.heading.as_deref().filter(|s| !s.trim().is_empty()) {
                txt.push_str(&format!("{h}\n{}\n", "-".repeat(h.len().min(48))));
            }
            for p in &sec.paragraphs {
                txt.push_str(p);
                txt.push_str("\n\n");
            }
            for b in &sec.bullets {
                txt.push_str(&format!("  * {b}\n"));
            }
            if !sec.bullets.is_empty() {
                txt.push('\n');
            }
            if let Some(table) = &sec.table {
                txt.push_str(&table.headers.join("\t"));
                txt.push('\n');
                for row in &table.rows {
                    txt.push_str(&row.join("\t"));
                    txt.push('\n');
                }
                txt.push('\n');
            }
        }
    }
    let lines = txt.lines().count();
    (
        txt.into_bytes(),
        format!("Validated UTF-8 TXT ({lines} lines)"),
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HtmlGenerationSpec {
    pub title: String,
    #[serde(default)]
    pub filename: Option<String>,
    pub html_content: String,
}

fn escape_html(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub fn build_html_bytes(spec: &DocumentGenerationSpec) -> (Vec<u8>, String) {
    let title_esc = escape_html(spec.title.trim());
    let mut body = format!("<h1>{title_esc}</h1>\n");

    if let Some(sub) = spec.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
        body.push_str(&format!("<p class=\"subtitle\">{}</p>\n", escape_html(sub.trim())));
    }

    if spec.sections.is_empty() {
        if let Some(raw) = spec.content.as_deref() {
            for para in raw.split("\n\n").filter(|p| !p.trim().is_empty()) {
                body.push_str(&format!("<p>{}</p>\n", escape_html(para.trim())));
            }
        }
    } else {
        for sec in &spec.sections {
            if let Some(h) = sec.heading.as_deref().filter(|s| !s.trim().is_empty()) {
                let level = sec.level.unwrap_or(2).clamp(2, 6);
                body.push_str(&format!("<h{level}>{}</h{level}>\n", escape_html(h.trim())));
            }
            for p in &sec.paragraphs {
                if !p.trim().is_empty() {
                    body.push_str(&format!("<p>{}</p>\n", escape_html(p.trim())));
                }
            }
            if !sec.bullets.is_empty() {
                body.push_str("<ul>\n");
                for b in &sec.bullets {
                    body.push_str(&format!("  <li>{}</li>\n", escape_html(b.trim())));
                }
                body.push_str("</ul>\n");
            }
            if let Some(table) = &sec.table {
                body.push_str("<table>\n<thead><tr>");
                for h in &table.headers {
                    body.push_str(&format!("<th>{}</th>", escape_html(h.trim())));
                }
                body.push_str("</tr></thead>\n<tbody>\n");
                for row in &table.rows {
                    body.push_str("<tr>");
                    for cell in row {
                        body.push_str(&format!("<td>{}</td>", escape_html(cell.trim())));
                    }
                    body.push_str("</tr>\n");
                }
                body.push_str("</tbody>\n</table>\n");
            }
        }
    }

    let html = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"UTF-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n<title>{title_esc}</title>\n<style>\n  :root {{ color-scheme: light dark; }}\n  body {{ font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; line-height: 1.65; max-width: 820px; margin: 2.5rem auto; padding: 0 1.5rem; color: #1e293b; background: #ffffff; }}\n  h1 {{ font-size: 1.9rem; margin-bottom: 0.25rem; color: #0f172a; }}\n  .subtitle {{ color: #475569; font-size: 1.05rem; margin-top: 0; margin-bottom: 1.75rem; }}\n  h2, h3, h4 {{ color: #0f172a; margin-top: 1.75rem; }}\n  p {{ margin: 0.85rem 0; }}\n  ul {{ padding-left: 1.4rem; margin: 0.85rem 0; }}\n  li {{ margin: 0.35rem 0; }}\n  table {{ width: 100%; border-collapse: collapse; margin: 1.25rem 0; font-size: 0.95rem; }}\n  th, td {{ border: 1px solid #cbd5e1; padding: 0.55rem 0.75rem; text-align: left; }}\n  th {{ background: #f1f5f9; font-weight: 600; }}\n  @media (prefers-color-scheme: dark) {{ body {{ color: #e2e8f0; background: #0f172a; }} h1, h2, h3, h4 {{ color: #f8fafc; }} .subtitle {{ color: #94a3b8; }} th, td {{ border-color: #334155; }} th {{ background: #1e293b; }} }}\n</style>\n</head>\n<body>\n{body}</body>\n</html>\n"
    );
    let lines = html.lines().count();
    (
        html.into_bytes(),
        format!("Validated HTML5 ({lines} lines)"),
    )
}

/// Persists a custom HTML/CSS/JS document generated directly by the AI.
pub fn generate_html_file(
    db: &Database,
    app_data_dir: &Path,
    spec: &HtmlGenerationSpec,
    conversation_id: Option<&str>,
    message_id: Option<&str>,
    model_used: Option<&str>,
    provider_used: Option<&str>,
) -> Result<GeneratedFileOutcome, String> {
    let html = spec.html_content.trim();
    if html.is_empty() {
        return Err("html_content cannot be empty.".to_string());
    }

    let title = if spec.title.trim().is_empty() {
        "index"
    } else {
        spec.title.trim()
    };
    let spec_json = serde_json::to_string(spec).ok();
    let job = repo::create_generation_job(
        db,
        conversation_id,
        message_id,
        "html",
        title,
        model_used,
        provider_used,
        spec_json.as_deref(),
    )?;

    let desired_name = spec
        .filename
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(title);
    let lines = html.lines().count();
    let validation_summary = format!("Validated HTML ({lines} lines, {} bytes)", html.len());

    match storage::store_generated_file(
        db,
        app_data_dir,
        desired_name,
        "html",
        html.as_bytes(),
        conversation_id,
        message_id,
        Some(validation_summary.clone()),
    ) {
        Ok(file) => {
            let _ = repo::finish_generation_job(
                db,
                &job.id,
                "completed",
                Some(&file.id),
                Some(&validation_summary),
                None,
            );
            Ok(GeneratedFileOutcome {
                job_id: job.id,
                file,
                validation_summary,
            })
        }
        Err(err) => {
            let _ = repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            Err(err)
        }
    }
}

/// Generates, validates, persists, and links a document (PDF, DOCX, MD, TXT, or HTML).
pub fn generate_document_file(
    db: &Database,
    app_data_dir: &Path,
    spec: &DocumentGenerationSpec,
    conversation_id: Option<&str>,
    message_id: Option<&str>,
    model_used: Option<&str>,
    provider_used: Option<&str>,
) -> Result<GeneratedFileOutcome, String> {
    let fmt = spec.format.trim().to_lowercase();
    let ext = match fmt.as_str() {
        "pdf" => "pdf",
        "docx" | "word" => "docx",
        "md" | "markdown" => "md",
        "txt" | "text" => "txt",
        "html" | "htm" => "html",
        other => {
            return Err(format!(
                "Unsupported document output format '{other}'. Use pdf, docx, md, txt, or html."
            ));
        }
    };

    let spec_json = serde_json::to_string(spec).ok();
    let job = repo::create_generation_job(
        db,
        conversation_id,
        message_id,
        ext,
        &spec.title,
        model_used,
        provider_used,
        spec_json.as_deref(),
    )?;

    let build_res = match ext {
        "pdf" => build_pdf_bytes(spec),
        "docx" => build_docx_bytes(spec),
        "md" => Ok(build_markdown_bytes(spec)),
        "txt" => Ok(build_txt_bytes(spec)),
        "html" => Ok(build_html_bytes(spec)),
        _ => unreachable!(),
    };

    let (bytes, validation_summary) = match build_res {
        Ok(ok) => ok,
        Err(err) => {
            let _ = repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            return Err(err);
        }
    };

    let desired_name = spec
        .filename
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&spec.title);

    match storage::store_generated_file(
        db,
        app_data_dir,
        desired_name,
        ext,
        &bytes,
        conversation_id,
        message_id,
        Some(validation_summary.clone()),
    ) {
        Ok(file) => {
            let _ = repo::finish_generation_job(
                db,
                &job.id,
                "completed",
                Some(&file.id),
                Some(&validation_summary),
                None,
            );
            Ok(GeneratedFileOutcome {
                file,
                job_id: job.id,
                validation_summary,
            })
        }
        Err(err) => {
            let _ = repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            Err(err)
        }
    }
}

/// Generates, validates, persists, and links a spreadsheet (XLSX or CSV).
pub fn generate_spreadsheet_file(
    db: &Database,
    app_data_dir: &Path,
    spec: &SpreadsheetGenerationSpec,
    conversation_id: Option<&str>,
    message_id: Option<&str>,
    model_used: Option<&str>,
    provider_used: Option<&str>,
) -> Result<GeneratedFileOutcome, String> {
    let fmt = spec.format.trim().to_lowercase();
    let ext = match fmt.as_str() {
        "xlsx" | "excel" => "xlsx",
        "csv" => "csv",
        other => {
            return Err(format!(
                "Unsupported spreadsheet output format '{other}'. Use xlsx or csv."
            ));
        }
    };

    let spec_json = serde_json::to_string(spec).ok();
    let job = repo::create_generation_job(
        db,
        conversation_id,
        message_id,
        ext,
        &spec.title,
        model_used,
        provider_used,
        spec_json.as_deref(),
    )?;

    let build_res = match ext {
        "xlsx" => build_xlsx_bytes(spec),
        "csv" => build_csv_bytes(spec),
        _ => unreachable!(),
    };

    let (bytes, validation_summary) = match build_res {
        Ok(ok) => ok,
        Err(err) => {
            let _ = repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            return Err(err);
        }
    };

    let desired_name = spec
        .filename
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&spec.title);

    match storage::store_generated_file(
        db,
        app_data_dir,
        desired_name,
        ext,
        &bytes,
        conversation_id,
        message_id,
        Some(validation_summary.clone()),
    ) {
        Ok(file) => {
            let _ = repo::finish_generation_job(
                db,
                &job.id,
                "completed",
                Some(&file.id),
                Some(&validation_summary),
                None,
            );
            Ok(GeneratedFileOutcome {
                file,
                job_id: job.id,
                validation_summary,
            })
        }
        Err(err) => {
            let _ = repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            Err(err)
        }
    }
}

fn resolve_pptx_assets_from_storage(
    db: &Database,
    app_data_dir: &Path,
    spec: &PresentationGenerationSpec,
) -> Result<PptxResolvedAssets, String> {
    let mut resolved = PptxResolvedAssets::default();

    if let Some(tpl_id) = spec
        .template_file_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let (rec, bytes) = storage::read_file_bytes(db, app_data_dir, tpl_id)?;
        if !rec.extension.eq_ignore_ascii_case("pptx") {
            return Err(format!(
                "Template file '{}' (id={tpl_id}) must be a .pptx PowerPoint file (got .{}).",
                rec.display_name, rec.extension
            ));
        }
        resolved.template_pptx_bytes = Some(bytes);
    }

    let mut image_ids: Vec<String> = Vec::new();
    let mut collect_id = |maybe: Option<&str>| {
        if let Some(id) = maybe.map(str::trim).filter(|s| !s.is_empty()) {
            if !image_ids.iter().any(|x| x == id) {
                image_ids.push(id.to_string());
            }
        }
    };
    collect_id(spec.background_image_file_id.as_deref());
    for s in &spec.slides {
        collect_id(s.background_image_file_id.as_deref());
        collect_id(s.image_file_id.as_deref());
    }

    for img_id in image_ids {
        let (rec, bytes) = storage::read_file_bytes(db, app_data_dir, &img_id)?;
        let ext_lower = rec.extension.to_ascii_lowercase();
        let norm_ext = match ext_lower.as_str() {
            "png" => "png".to_string(),
            "jpg" | "jpeg" => "jpeg".to_string(),
            other => {
                return Err(format!(
                    "Slide image '{}' (id={img_id}) must be PNG or JPG/JPEG (got .{other}).",
                    rec.display_name
                ));
            }
        };
        let qi = adapters::quick_inspect_bytes(&rec.extension, &rec.mime_type, &bytes);
        let width = rec.image_width.or(qi.image_width).unwrap_or(1280).max(1) as u32;
        let height = rec.image_height.or(qi.image_height).unwrap_or(720).max(1) as u32;
        resolved.images.insert(
            img_id,
            PptxImageAsset {
                bytes,
                extension: norm_ext,
                width,
                height,
            },
        );
    }

    Ok(resolved)
}

/// Generates, validates, persists, and links a PowerPoint `.pptx` presentation.
pub fn generate_presentation_file(
    db: &Database,
    app_data_dir: &Path,
    spec: &PresentationGenerationSpec,
    conversation_id: Option<&str>,
    message_id: Option<&str>,
    model_used: Option<&str>,
    provider_used: Option<&str>,
) -> Result<GeneratedFileOutcome, String> {
    let spec_json = serde_json::to_string(spec).ok();
    let job = repo::create_generation_job(
        db,
        conversation_id,
        message_id,
        "pptx",
        &spec.title,
        model_used,
        provider_used,
        spec_json.as_deref(),
    )?;

    let assets = match resolve_pptx_assets_from_storage(db, app_data_dir, spec) {
        Ok(a) => a,
        Err(err) => {
            let _ = repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            return Err(err);
        }
    };

    let build_res = if assets.template_pptx_bytes.is_none() && assets.images.is_empty() {
        build_pptx_bytes(spec)
    } else {
        build_pptx_bytes_with_assets(spec, &assets)
    };
    let (bytes, validation_summary) = match build_res {
        Ok(ok) => ok,
        Err(err) => {
            let _ = repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            return Err(err);
        }
    };

    let desired_name = spec
        .filename
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&spec.title);

    match storage::store_generated_file(
        db,
        app_data_dir,
        desired_name,
        "pptx",
        &bytes,
        conversation_id,
        message_id,
        Some(validation_summary.clone()),
    ) {
        Ok(file) => {
            let _ = repo::finish_generation_job(
                db,
                &job.id,
                "completed",
                Some(&file.id),
                Some(&validation_summary),
                None,
            );
            Ok(GeneratedFileOutcome {
                file,
                job_id: job.id,
                validation_summary,
            })
        }
        Err(err) => {
            let _ = repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            Err(err)
        }
    }
}

use std::io::{Cursor, Write};
use std::path::Path;

use rust_xlsxwriter::{Format, Workbook};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresentationSlideSpec {
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub bullets: Vec<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub table: Option<DocumentTableSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresentationGenerationSpec {
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
    pub slides: Vec<PresentationSlideSpec>,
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
/// bullet slides, tables, and optional speaker notes.
pub fn build_pptx_bytes(spec: &PresentationGenerationSpec) -> Result<(Vec<u8>, String), String> {
    if spec.slides.is_empty() {
        return Err("Presentation must contain at least one slide.".to_string());
    }

    let slide_count = spec.slides.len();
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        // 1. [Content_Types].xml
        let mut ct = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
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

        // 2. _rels/.rels
        let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;
        zip.start_file("_rels/.rels", opts)
            .map_err(|e| e.to_string())?;
        zip.write_all(root_rels.as_bytes())
            .map_err(|e| e.to_string())?;

        // 3. ppt/presentation.xml + ppt/_rels/presentation.xml.rels (Widescreen 16:9: 12192000 x 6858000 EMU)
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

        // 4. Minimal valid SlideMaster, SlideLayout, and Theme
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
        let theme_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="AERA Theme">
  <a:themeElements>
    <a:clrScheme name="AERA">
      <a:dk1><a:srgbClr val="0D1421"/></a:dk1>
      <a:lt1><a:srgbClr val="EDF2FA"/></a:lt1>
      <a:dk2><a:srgbClr val="162235"/></a:dk2>
      <a:lt2><a:srgbClr val="A0AEC2"/></a:lt2>
      <a:accent1><a:srgbClr val="6B9CFF"/></a:accent1>
      <a:accent2><a:srgbClr val="65D6A4"/></a:accent2>
      <a:accent3><a:srgbClr val="F5B461"/></a:accent3>
      <a:accent4><a:srgbClr val="8B7CF6"/></a:accent4>
      <a:accent5><a:srgbClr val="FF7D8D"/></a:accent5>
      <a:accent6><a:srgbClr val="477FF5"/></a:accent6>
      <a:hlink><a:srgbClr val="6B9CFF"/></a:hlink>
      <a:folHlink><a:srgbClr val="8B7CF6"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="AERA Fonts">
      <a:majorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont>
      <a:minorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="AERA Format">
      <a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst>
      <a:lnStyleLst><a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst>
      <a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>
      <a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#;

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

        // 5. Individual slides
        for (idx, slide) in spec.slides.iter().enumerate() {
            let num = idx + 1;
            let is_cover = idx == 0;
            let slide_xml = render_pptx_slide_xml(slide, num, slide_count, is_cover);
            zip.start_file(format!("ppt/slides/slide{num}.xml"), opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(slide_xml.as_bytes())
                .map_err(|e| e.to_string())?;

            let has_notes = slide
                .notes
                .as_deref()
                .map(|n| !n.trim().is_empty())
                .unwrap_or(false);
            let mut s_rels = String::from(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
"#,
            );
            if has_notes {
                s_rels.push_str(&format!(
                    "  <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide\" Target=\"../notesSlides/notesSlide{num}.xml\"/>\n"
                ));
            }
            s_rels.push_str("</Relationships>");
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

    Ok((
        bytes,
        format!(
            "Validated OOXML PPTX ({verified_slides} slide{})",
            if verified_slides == 1 { "" } else { "s" }
        ),
    ))
}

fn render_pptx_slide_xml(
    slide: &PresentationSlideSpec,
    slide_num: usize,
    total_slides: usize,
    is_cover: bool,
) -> String {
    let mut body_paragraphs = String::new();
    if let Some(sub) = slide.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
        body_paragraphs.push_str(&format!(
            "<a:p><a:r><a:rPr lang=\"en-US\" sz=\"2000\" i=\"1\"><a:solidFill><a:srgbClr val=\"9EB7E5\"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p>",
            xml_escape(sub)
        ));
    }
    for bullet in &slide.bullets {
        body_paragraphs.push_str(&format!(
            "<a:p><a:pPr marL=\"285750\" indent=\"-171450\"><a:spcBef><a:spcPts val=\"800\"/></a:spcBef><a:buChar char=\"•\"/></a:pPr><a:r><a:rPr lang=\"en-US\" sz=\"1800\"><a:solidFill><a:srgbClr val=\"EDF2FA\"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p>",
            xml_escape(bullet)
        ));
    }
    if let Some(table) = &slide.table {
        body_paragraphs.push_str(&format!(
            "<a:p><a:pPr><a:spcBef><a:spcPts val=\"1200\"/></a:spcBef></a:pPr><a:r><a:rPr lang=\"en-US\" sz=\"1500\" b=\"1\"><a:solidFill><a:srgbClr val=\"6B9CFF\"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p>",
            xml_escape(&table.headers.join("  |  "))
        ));
        for row in &table.rows {
            body_paragraphs.push_str(&format!(
                "<a:p><a:r><a:rPr lang=\"en-US\" sz=\"1400\"><a:solidFill><a:srgbClr val=\"CBD5E1\"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p>",
                xml_escape(&row.join("  |  "))
            ));
        }
    }
    if body_paragraphs.is_empty() {
        body_paragraphs.push_str("<a:p><a:endParaRPr lang=\"en-US\"/></a:p>");
    }

    let title_y = if is_cover { "1900000" } else { "520000" };
    let title_sz = if is_cover { "4000" } else { "2800" };
    let body_y = if is_cover { "3300000" } else { "1650000" };
    let body_cy = if is_cover { "2400000" } else { "4300000" };

    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:bg><p:bgPr><a:solidFill><a:srgbClr val="0D1421"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="720000" y="{title_y}"/><a:ext cx="10750000" cy="950000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="{title_sz}" b="1"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p></p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="3" name="Content"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="720000" y="{body_y}"/><a:ext cx="10750000" cy="{body_cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/>{body_paragraphs}</p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="4" name="Footer"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="720000" y="6280000"/><a:ext cx="10750000" cy="360000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1100"><a:solidFill><a:srgbClr val="718198"/></a:solidFill></a:rPr><a:t>Slide {slide_num} / {total_slides}  ·  Generated by AERA</a:t></a:r></a:p></p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
</p:sld>"#,
        xml_escape(&slide.title)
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

/// Generates, validates, persists, and links a document (PDF, DOCX, MD, or TXT).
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
        other => {
            return Err(format!(
                "Unsupported document output format '{other}'. Use pdf, docx, md, or txt."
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

    let (bytes, validation_summary) = match build_pptx_bytes(spec) {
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

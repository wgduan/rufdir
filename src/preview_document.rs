//! Text extraction for PDF and office documents shown in the Quick Look preview.

use crate::prelude::*;
use crate::*;
use quick_xml::escape::unescape;
use quick_xml::events::{BytesText, Event};
use quick_xml::Reader;
use quick_xml::XmlVersion;
use std::io::Read;
use zip::ZipArchive;

const MAX_DOCUMENT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DocumentKind {
    Pdf,
    Word,
    Excel,
    PowerPoint,
}

#[derive(Clone, Debug)]
pub(crate) struct DocumentSection {
    pub(crate) title: String,
    pub(crate) text: String,
}

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

pub(crate) fn is_pdf_file(path: &Path) -> bool {
    extension(path) == "pdf"
}

pub(crate) fn is_office_file(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "doc"
            | "docx"
            | "docm"
            | "xls"
            | "xlsx"
            | "xlsm"
            | "ppt"
            | "pptx"
            | "pptm"
            | "odt"
            | "ods"
            | "odp"
    )
}

fn truncate_at(text: &mut String, limit: usize) -> bool {
    if text.len() <= limit {
        return false;
    }
    let mut end = limit;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    true
}

fn finish(sections: Vec<DocumentSection>) -> PreviewData {
    let mut sections = sections;
    let mut budget = MAX_DOCUMENT_BYTES;
    let mut truncated = false;
    for section in &mut sections {
        if truncated {
            section.text.clear();
            continue;
        }
        if truncate_at(&mut section.text, budget) {
            truncated = true;
        }
        budget = budget.saturating_sub(section.text.len());
    }
    PreviewData::Document {
        kind: DocumentKind::Pdf,
        sections,
        truncated,
    }
}

fn finish_as(kind: DocumentKind, sections: Vec<DocumentSection>) -> PreviewData {
    let mut data = finish(sections);
    if let PreviewData::Document { kind: slot, .. } = &mut data {
        *slot = kind;
    }
    data
}

fn decoded_text(event: &BytesText<'_>) -> Option<String> {
    let value = event.decode().ok()?;
    unescape(&value).ok().map(|text| text.into_owned())
}

/// Collect text from elements with the given local name. A block-end local name flushes the
/// current line, which preserves paragraphs in Word/PowerPoint XML.
pub(crate) fn xml_text_lines(xml: &str, text_name: &[u8], block_end: &[u8]) -> Vec<String> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut in_text = false;
    let mut line = String::new();
    let mut lines = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(event)) => {
                let local = event.local_name();
                let name = local.as_ref();
                if name == text_name {
                    in_text = true;
                } else if name == b"tab" {
                    line.push('\t');
                } else if name == b"br" {
                    line.push('\n');
                }
            }
            Ok(Event::Text(event)) if in_text => {
                if let Some(value) = decoded_text(&event) {
                    line.push_str(&value);
                }
            }
            Ok(Event::End(event)) => {
                let local = event.local_name();
                let name = local.as_ref();
                if name == text_name {
                    in_text = false;
                } else if name == block_end {
                    let value = line.trim().to_string();
                    if !value.is_empty() {
                        lines.push(value);
                    }
                    line.clear();
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    let value = line.trim().to_string();
    if !value.is_empty() {
        lines.push(value);
    }
    lines
}

fn archive_entry(archive: &mut ZipArchive<std::fs::File>, name: &str) -> Option<String> {
    let mut entry = archive.by_name(name).ok()?;
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).ok()?;
    String::from_utf8(bytes).ok()
}

fn sorted_entries(archive: &ZipArchive<std::fs::File>, prefix: &str, ext: &str) -> Vec<String> {
    let mut names: Vec<String> = archive
        .file_names()
        .filter(|name| name.starts_with(prefix) && name.ends_with(ext))
        .map(str::to_string)
        .collect();
    names.sort_by_key(|name| {
        name[prefix.len()..name.len() - ext.len()]
            .parse::<usize>()
            .unwrap_or(usize::MAX)
    });
    names
}

pub(crate) fn load_pdf(path: &Path) -> Option<PreviewData> {
    let text = pdf_extract::extract_text(path).ok()?;
    if text.trim().is_empty() {
        return None;
    }
    Some(finish_as(
        DocumentKind::Pdf,
        vec![DocumentSection {
            title: String::new(),
            text,
        }],
    ))
}

pub(crate) fn load_office(path: &Path) -> Option<PreviewData> {
    match extension(path).as_str() {
        "docx" | "docm" => load_docx(path),
        "xlsx" | "xlsm" => load_xlsx(path),
        "pptx" | "pptm" => load_pptx(path),
        "odt" => load_odf(path, DocumentKind::Word),
        "ods" => load_odf(path, DocumentKind::Excel),
        "odp" => load_odf(path, DocumentKind::PowerPoint),
        // Legacy binary Office files have no small XML representation. Only accept a real
        // thumbnail (first page/sheet/slide) when the format is registered; a small fallback
        // icon is not a preview, so return None and let the caller show file details instead.
        _ => windows_thumbnail::thumbnail_only_rgba(path, 1600)
            .map(|(rgba, width, height)| PreviewData::Image { rgba, width, height }),
    }
}

fn load_docx(path: &Path) -> Option<PreviewData> {
    let file = std::fs::File::open(path).ok()?;
    let mut archive = ZipArchive::new(file).ok()?;
    let xml = archive_entry(&mut archive, "word/document.xml")?;
    let lines = xml_text_lines(&xml, b"t", b"p");
    if lines.is_empty() {
        return None;
    }
    Some(finish_as(
        DocumentKind::Word,
        vec![DocumentSection {
            title: String::new(),
            text: lines.join("\n"),
        }],
    ))
}

pub(crate) fn shared_strings(xml: &str) -> Vec<String> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut in_item = false;
    let mut in_text = false;
    let mut current = String::new();
    let mut items = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(event)) => match event.local_name().as_ref() {
                b"si" => in_item = true,
                b"t" if in_item => in_text = true,
                _ => {}
            },
            Ok(Event::Text(event)) if in_text => {
                if let Some(value) = decoded_text(&event) {
                    current.push_str(&value);
                }
            }
            Ok(Event::End(event)) => match event.local_name().as_ref() {
                b"t" => in_text = false,
                b"si" => {
                    items.push(current.trim().to_string());
                    current.clear();
                    in_item = false;
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    items
}

pub(crate) fn sheet_names(xml: &str) -> Vec<String> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut names = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Empty(event)) | Ok(Event::Start(event))
                if event.local_name().as_ref() == b"sheet" =>
            {
                if let Ok(Some(attribute)) = event.try_get_attribute("name") {
                    if let Ok(name) = attribute.normalized_value(XmlVersion::Implicit1_0) {
                        names.push(name.into_owned());
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    names
}

/// Render a worksheet as tab-separated rows, resolving shared-string indices.
pub(crate) fn sheet_rows(xml: &str, shared: &[String]) -> String {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut rows = Vec::new();
    let mut cells: Vec<String> = Vec::new();
    let mut cell_type = String::new();
    let mut current = String::new();
    let mut in_value = false;
    let mut in_inline = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(event)) => match event.local_name().as_ref() {
                b"c" => {
                    cell_type.clear();
                    current.clear();
                    in_inline = false;
                    if let Ok(Some(attribute)) = event.try_get_attribute("t") {
                        if let Ok(value) = attribute.normalized_value(XmlVersion::Implicit1_0) {
                            cell_type = value.into_owned();
                        }
                    }
                }
                b"is" => in_inline = true,
                b"v" => in_value = true,
                b"t" if in_inline => in_value = true,
                _ => {}
            },
            Ok(Event::Text(event)) if in_value => {
                if let Some(value) = decoded_text(&event) {
                    current.push_str(&value);
                }
            }
            Ok(Event::End(event)) => match event.local_name().as_ref() {
                b"v" | b"t" => in_value = false,
                b"c" => {
                    let displayed = if cell_type == "s" {
                        current
                            .parse::<usize>()
                            .ok()
                            .and_then(|index| shared.get(index))
                            .cloned()
                            .unwrap_or_default()
                    } else {
                        current.trim().to_string()
                    };
                    cells.push(displayed);
                    current.clear();
                }
                b"row" => {
                    let line = cells.join("\t").trim_end().to_string();
                    if !line.is_empty() {
                        rows.push(line);
                    }
                    cells.clear();
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    rows.join("\n")
}

fn load_xlsx(path: &Path) -> Option<PreviewData> {
    let file = std::fs::File::open(path).ok()?;
    let mut archive = ZipArchive::new(file).ok()?;
    let shared = archive_entry(&mut archive, "xl/sharedStrings.xml")
        .map(|xml| shared_strings(&xml))
        .unwrap_or_default();
    let titles = archive_entry(&mut archive, "xl/workbook.xml")
        .map(|xml| sheet_names(&xml))
        .unwrap_or_default();
    let sheets = sorted_entries(&mut archive, "xl/worksheets/sheet", ".xml");
    let mut sections = Vec::new();
    for (index, name) in sheets.iter().enumerate() {
        let Some(xml) = archive_entry(&mut archive, name) else {
            continue;
        };
        let text = sheet_rows(&xml, &shared);
        if text.is_empty() {
            continue;
        }
        sections.push(DocumentSection {
            title: titles.get(index).cloned().unwrap_or_default(),
            text,
        });
    }
    if sections.is_empty() {
        return None;
    }
    Some(finish_as(DocumentKind::Excel, sections))
}

fn load_pptx(path: &Path) -> Option<PreviewData> {
    let file = std::fs::File::open(path).ok()?;
    let mut archive = ZipArchive::new(file).ok()?;
    let slides = sorted_entries(&mut archive, "ppt/slides/slide", ".xml");
    let mut sections = Vec::new();
    for name in slides {
        let Some(xml) = archive_entry(&mut archive, &name) else {
            continue;
        };
        let lines = xml_text_lines(&xml, b"t", b"p");
        if lines.is_empty() {
            continue;
        }
        sections.push(DocumentSection {
            title: String::new(),
            text: lines.join("\n"),
        });
    }
    if sections.is_empty() {
        return None;
    }
    Some(finish_as(DocumentKind::PowerPoint, sections))
}

fn load_odf(path: &Path, kind: DocumentKind) -> Option<PreviewData> {
    let file = std::fs::File::open(path).ok()?;
    let mut archive = ZipArchive::new(file).ok()?;
    let xml = archive_entry(&mut archive, "content.xml")?;
    let mut reader = Reader::from_str(&xml);
    let mut buf = Vec::new();
    let mut in_text = false;
    let mut line = String::new();
    let mut lines = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(event)) if matches!(event.local_name().as_ref(), b"p" | b"h") => {
                in_text = true
            }
            Ok(Event::Text(event)) if in_text => {
                if let Some(value) = decoded_text(&event) {
                    line.push_str(&value);
                }
            }
            Ok(Event::End(event)) if matches!(event.local_name().as_ref(), b"p" | b"h") => {
                let value = line.trim().to_string();
                if !value.is_empty() {
                    lines.push(value);
                }
                line.clear();
                in_text = false;
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    if lines.is_empty() {
        return None;
    }
    Some(finish_as(
        kind,
        vec![DocumentSection {
            title: String::new(),
            text: lines.join("\n"),
        }],
    ))
}

#[cfg(test)]
mod tests {
    use super::{sheet_names, sheet_rows, shared_strings, xml_text_lines};

    #[test]
    fn docx_paragraphs_preserve_text() {
        let xml = r#"<w:document><w:body><w:p><w:r><w:t>Hello</w:t></w:r></w:p><w:p><w:r><w:t>World</w:t></w:r></w:p></w:body></w:document>"#;
        assert_eq!(xml_text_lines(xml, b"t", b"p"), vec!["Hello", "World"]);
    }

    #[test]
    fn xlsx_shared_strings_and_rows_are_resolved() {
        let shared = shared_strings(
            r#"<sst><si><t>Name</t></si><si><t>Ada</t></si></sst>"#,
        );
        assert_eq!(shared, vec!["Name", "Ada"]);
        let sheet = r#"<worksheet><sheetData><row><c t="s"><v>0</v></c><c t="s"><v>1</v></c></row><row><c><v>42</v></c></row></sheetData></worksheet>"#;
        assert_eq!(sheet_rows(sheet, &shared), "Name\tAda\n42");
    }

    #[test]
    fn workbook_sheet_names_are_read() {
        let xml = r#"<workbook><sheets><sheet name="First" sheetId="1"/><sheet name="Data" sheetId="2"/></sheets></workbook>"#;
        assert_eq!(sheet_names(xml), vec!["First", "Data"]);
    }
}

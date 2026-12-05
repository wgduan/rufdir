//! Text extraction for PDF and office documents shown in the Quick Look preview. Preserves
//! headings, emphasis, indentation and tables so the preview resembles the source layout.

use crate::prelude::*;
use crate::*;
use quick_xml::escape::unescape;
use quick_xml::events::{BytesStart, BytesText, Event};
use quick_xml::Reader;
use std::io::Read;
use zip::ZipArchive;

mod legacy;
mod office;

const MAX_DOCUMENT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DocumentKind {
    Pdf,
    Word,
    Excel,
    PowerPoint,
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
        "doc" | "docx" | "docm" | "xls" | "xlsx" | "xlsm" | "ppt" | "pptx" | "pptm" | "odt"
            | "ods" | "odp"
    )
}

fn finish(mut sections: Vec<DocumentSection>) -> PreviewData {
    let mut budget = MAX_DOCUMENT_BYTES;
    let mut truncated = false;
    for section in &mut sections {
        for block in &mut section.blocks {
            if truncated {
                block.clear();
                continue;
            }
            let len = block.truncate_at(budget);
            if len >= budget {
                truncated = true;
            }
            budget = budget.saturating_sub(len);
        }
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

/// Read an attribute by local name, ignoring any namespace prefix (e.g. `w:val`).
fn attribute(event: &BytesStart<'_>, name: &str) -> Option<String> {
    for attr in event.attributes() {
        let attr = attr.ok()?;
        if attr.key.local_name().as_ref() == name.as_bytes() {
            return std::str::from_utf8(&attr.value)
                .ok()
                .map(|value| value.trim().to_string());
        }
    }
    None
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

/// PDF text has no style metadata via pdf-extract; infer paragraphs from blank lines and short
/// standalone lines as headings, which reads much closer to the original than one flat block.
pub(crate) fn load_pdf(path: &Path) -> Option<PreviewData> {
    let text = pdf_extract::extract_text(path).ok()?;
    let mut section = DocumentSection::new(String::new());
    let mut paragraph = String::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            if !paragraph.is_empty() {
                section.push_paragraph(std::mem::take(&mut paragraph));
            }
            continue;
        }
        let chars = line.chars().count();
        if chars <= 60 && !paragraph.is_empty() && line.ends_with(':') {
            section.push_paragraph(std::mem::take(&mut paragraph));
            section.blocks.push(DocBlock::Heading {
                text: line.to_string(),
                level: 2,
            });
        } else {
            if !paragraph.is_empty() {
                paragraph.push(' ');
            }
            paragraph.push_str(line);
        }
    }
    if !paragraph.is_empty() {
        section.push_paragraph(paragraph);
    }
    if section.is_empty() {
        return None;
    }
    Some(finish_as(DocumentKind::Pdf, vec![section]))
}

pub(crate) fn load_office(path: &Path) -> Option<PreviewData> {
    match extension(path).as_str() {
        "doc" => legacy::load_doc(path),
        "docx" | "docm" => load_docx(path),
        "xls" => legacy::load_xls(path),
        "ppt" => legacy::load_ppt(path),
        "xlsx" | "xlsm" => office::load_xlsx(path),
        "pptx" | "pptm" => office::load_pptx(path),
        "odt" => office::load_odf(path, DocumentKind::Word),
        "ods" => office::load_odf(path, DocumentKind::Excel),
        "odp" => office::load_odf(path, DocumentKind::PowerPoint),
        _ => windows_thumbnail::thumbnail_only_rgba(path, 1600)
            .map(|(rgba, width, height)| PreviewData::Image { rgba, width, height }),
    }
}

fn load_docx(path: &Path) -> Option<PreviewData> {
    let file = std::fs::File::open(path).ok()?;
    let mut archive = ZipArchive::new(file).ok()?;
    let xml = archive_entry(&mut archive, "word/document.xml")?;
    let section = parse_docx(&xml);
    if section.is_empty() {
        return None;
    }
    Some(finish_as(DocumentKind::Word, vec![section]))
}

/// Parse WordprocessingML paragraphs: `w:pStyle` gives heading level, `w:b`/`w:i` mark runs,
/// `w:numPr` marks a list item (one indentation level).
fn parse_docx(xml: &str) -> DocumentSection {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut section = DocumentSection::new(String::new());
    let mut depth = 0usize;
    let mut heading: Option<u8> = None;
    let mut runs: Vec<TextRun> = Vec::new();
    let mut bold = false;
    let mut italic = false;
    let mut list = false;
    let mut in_text = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(event)) => match event.local_name().as_ref() {
                b"p" => {
                    depth = depth.saturating_add(1);
                    heading = None;
                    runs.clear();
                    bold = false;
                    italic = false;
                    list = false;
                }
                b"pPr" if depth > 0 => {
                    // Style info is collected while inside the paragraph properties.
                }
                b"pStyle" => {
                    if let Some(style) = attribute(&event, "val") {
                        heading = match style.as_str() {
                            "Heading1" | "Title" => Some(1),
                            "Heading2" => Some(2),
                            "Heading3" => Some(3),
                            "Heading4" => Some(4),
                            _ => None,
                        };
                    }
                }
                b"numPr" => list = true,
                b"b" => bold = true,
                b"i" => italic = true,
                b"t" => in_text = true,
                b"tab" => runs.push(TextRun::plain("\t".to_string())),
                b"br" => runs.push(TextRun::plain("\n".to_string())),
                _ => {}
            },
            Ok(Event::Empty(event)) => match event.local_name().as_ref() {
                b"pStyle" => {
                    if let Some(style) = attribute(&event, "val") {
                        heading = heading_level(&style);
                    }
                }
                b"numPr" => list = true,
                b"b" => bold = true,
                b"i" => italic = true,
                _ => {}
            },
            Ok(Event::Text(event)) if in_text => {
                if let Some(value) = decoded_text(&event) {
                    runs.push(TextRun {
                        text: value,
                        bold,
                        italic,
                    });
                }
            }
            Ok(Event::End(event)) => match event.local_name().as_ref() {
                b"t" => in_text = false,
                // Self-closing <w:b/> has no End event; reset emphasis when the run ends.
                b"r" => {
                    bold = false;
                    italic = false;
                }
                b"p" => {
                    let text: String = runs.iter().map(|run| run.text.as_str()).collect();
                    if !text.trim().is_empty() {
                        if let Some(level) = heading {
                            section.blocks.push(DocBlock::Heading {
                                text: text.trim().to_string(),
                                level,
                            });
                        } else {
                            section.blocks.push(DocBlock::Paragraph {
                                runs,
                                indent: if list { 1 } else { 0 },
                            });
                        }
                    }
                    depth = depth.saturating_sub(1);
                    runs = Vec::new();
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    section
}

fn heading_level(style: &str) -> Option<u8> {
    match style {
        "Heading1" | "Title" => Some(1),
        "Heading2" => Some(2),
        "Heading3" => Some(3),
        "Heading4" => Some(4),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docx_paragraphs_keep_headings_and_emphasis() {
        let xml = concat!(
            r#"<w:document><w:body>"#,
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Title</w:t></w:r></w:p>"#,
            r#"<w:p><w:r><w:b/><w:t>Bold</w:t></w:r><w:r><w:t> tail</w:t></w:r></w:p>"#,
            r#"</w:body></w:document>"#,
        );
        let section = parse_docx(xml);
        assert_eq!(section.blocks.len(), 2);
        match &section.blocks[0] {
            DocBlock::Heading { text, level } => {
                assert_eq!(text, "Title");
                assert_eq!(*level, 1);
            }
            other => panic!("expected heading, got {:?}", other),
        }
        match &section.blocks[1] {
            DocBlock::Paragraph { runs, .. } => {
                assert_eq!(runs.len(), 2);
                assert!(runs[0].bold);
                assert!(!runs[1].bold);
            }
            other => panic!("expected paragraph, got {:?}", other),
        }
    }

    #[test]
    fn docx_list_item_gets_indent() {
        let xml = concat!(
            r#"<w:document><w:body>"#,
            r#"<w:p><w:pPr><w:numPr/></w:pPr><w:r><w:t>Item</w:t></w:r></w:p>"#,
            r#"</w:body></w:document>"#,
        );
        let section = parse_docx(xml);
        match &section.blocks[0] {
            DocBlock::Paragraph { indent, .. } => assert_eq!(*indent, 1),
            other => panic!("expected paragraph, got {:?}", other),
        }
    }
}

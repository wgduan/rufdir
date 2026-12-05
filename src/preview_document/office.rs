//! Spreadsheet, presentation and OpenDocument parsing into rich-text document blocks.

use super::*;

pub(super) fn load_xlsx(path: &Path) -> Option<PreviewData> {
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
        let rows = sheet_rows(&xml, &shared);
        if rows.is_empty() {
            continue;
        }
        let mut section = DocumentSection::new(titles.get(index).cloned().unwrap_or_default());
        section.blocks.push(DocBlock::Table { rows });
        sections.push(section);
    }
    if sections.is_empty() {
        return None;
    }
    Some(finish_as(DocumentKind::Excel, sections))
}

pub(super) fn load_pptx(path: &Path) -> Option<PreviewData> {
    let file = std::fs::File::open(path).ok()?;
    let mut archive = ZipArchive::new(file).ok()?;
    let slides = sorted_entries(&mut archive, "ppt/slides/slide", ".xml");
    let mut sections = Vec::new();
    for name in slides {
        let Some(xml) = archive_entry(&mut archive, &name) else {
            continue;
        };
        let section = parse_presentation(&xml);
        if section.is_empty() {
            continue;
        }
        sections.push(section);
    }
    if sections.is_empty() {
        return None;
    }
    Some(finish_as(DocumentKind::PowerPoint, sections))
}

/// Presentation XML: the first text body becomes the slide title, remaining shapes become
/// paragraphs with a one-level indent for bullet content.
fn parse_presentation(xml: &str) -> DocumentSection {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut section = DocumentSection::new(String::new());
    let mut in_text = false;
    let mut line = String::new();
    let mut first = true;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(event)) if event.local_name().as_ref() == b"t" => in_text = true,
            Ok(Event::Text(event)) if in_text => {
                if let Some(value) = decoded_text(&event) {
                    line.push_str(&value);
                }
            }
            Ok(Event::End(event)) if event.local_name().as_ref() == b"t" => in_text = false,
            Ok(Event::End(event)) if event.local_name().as_ref() == b"p" => {
                let value = line.trim().to_string();
                if !value.is_empty() {
                    if first {
                        section.blocks.push(DocBlock::Heading {
                            text: value,
                            level: 2,
                        });
                        first = false;
                    } else {
                        section.blocks.push(DocBlock::Paragraph {
                            runs: vec![TextRun::plain(value)],
                            indent: 1,
                        });
                    }
                }
                line.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    section
}

pub(super) fn load_odf(path: &Path, kind: DocumentKind) -> Option<PreviewData> {
    let file = std::fs::File::open(path).ok()?;
    let mut archive = ZipArchive::new(file).ok()?;
    let xml = archive_entry(&mut archive, "content.xml")?;
    let section = parse_odf(&xml);
    if section.is_empty() {
        return None;
    }
    Some(finish_as(kind, vec![section]))
}

fn parse_odf(xml: &str) -> DocumentSection {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut section = DocumentSection::new(String::new());
    let mut in_text = false;
    let mut is_heading = false;
    let mut line = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(event)) if matches!(event.local_name().as_ref(), b"p" | b"h") => {
                in_text = true;
                is_heading = event.local_name().as_ref() == b"h";
            }
            Ok(Event::Text(event)) if in_text => {
                if let Some(value) = decoded_text(&event) {
                    line.push_str(&value);
                }
            }
            Ok(Event::End(event)) if matches!(event.local_name().as_ref(), b"p" | b"h") => {
                let value = line.trim().to_string();
                if !value.is_empty() {
                    if is_heading {
                        section.blocks.push(DocBlock::Heading {
                            text: value,
                            level: 2,
                        });
                    } else {
                        section.push_paragraph(value);
                    }
                }
                line.clear();
                in_text = false;
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    section
}

pub(super) fn shared_strings(xml: &str) -> Vec<String> {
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

pub(super) fn sheet_names(xml: &str) -> Vec<String> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut names = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Empty(event)) | Ok(Event::Start(event))
                if event.local_name().as_ref() == b"sheet" =>
            {
                if let Some(name) = attribute(&event, "name") {
                    names.push(name);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    names
}

/// Render a worksheet as table rows, resolving shared-string indices.
pub(super) fn sheet_rows(xml: &str, shared: &[String]) -> Vec<Vec<String>> {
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
                    cell_type = attribute(&event, "t").unwrap_or_default();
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
                    if cells.iter().any(|cell| !cell.is_empty()) {
                        rows.push(std::mem::take(&mut cells));
                    } else {
                        cells.clear();
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_strings_are_resolved() {
        let shared = shared_strings(r#"<sst><si><t>Name</t></si><si><t>Ada</t></si></sst>"#);
        assert_eq!(shared, vec!["Name", "Ada"]);
    }

    #[test]
    fn sheet_rows_become_cells() {
        let shared = shared_strings(r#"<sst><si><t>Name</t></si><si><t>Ada</t></si></sst>"#);
        let sheet = r#"<worksheet><sheetData><row><c t="s"><v>0</v></c><c t="s"><v>1</v></c></row><row><c><v>42</v></c></row></sheetData></worksheet>"#;
        assert_eq!(sheet_rows(sheet, &shared), vec![vec!["Name", "Ada"], vec!["42"]]);
    }

    #[test]
    fn workbook_sheet_names_are_read() {
        let xml = r#"<workbook><sheets><sheet name="First" sheetId="1"/><sheet name="Data" sheetId="2"/></sheets></workbook>"#;
        assert_eq!(sheet_names(xml), vec!["First", "Data"]);
    }
}

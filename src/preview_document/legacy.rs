//! Legacy binary Office formats (Word 97-2003, Excel BIFF8 and PowerPoint 97-2003).
//! Text is mapped into the same rich document model used by the OOXML parsers.

use super::*;
use crate::compound_file::CompoundFile;
use crate::platform::windows_api::decode_code_page;

fn u16_at(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn f64_at(bytes: &[u8], offset: usize) -> Option<f64> {
    let slice = bytes.get(offset..offset + 8)?;
    Some(f64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

fn utf16(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

fn looks_like_utf16(bytes: &[u8]) -> bool {
    if bytes.len() < 2 || bytes.len() % 2 != 0 {
        return false;
    }
    let zeros = bytes.iter().skip(1).step_by(2).filter(|byte| **byte == 0).count();
    zeros * 2 > bytes.len() / 2
}

fn decode_ambiguous(bytes: &[u8]) -> String {
    if looks_like_utf16(bytes) {
        utf16(bytes)
    } else {
        decode_code_page(0, bytes)
    }
}

fn clean_line(raw: &str) -> String {
    raw.chars()
        .filter(|ch| !matches!(*ch, '\u{13}' | '\u{14}' | '\u{15}' | '\u{0C}' | '\u{0}'))
        .map(|ch| if ch == '\u{07}' { '\t' } else { ch })
        .collect::<String>()
        .trim()
        .to_string()
}

fn split_lines(text: &str) -> Vec<String> {
    text.split(['\r', '\n', '\u{0B}'])
        .map(clean_line)
        .filter(|line| !line.is_empty())
        .collect()
}

/// Word 97-2003: use the piece table from Clx to map character positions to text in WordDocument.
fn word_text(word: &[u8], table: &[u8]) -> Option<String> {
    if u16_at(word, 0)? != 0xA5EC {
        return None;
    }
    let csw = u16_at(word, 32)? as usize;
    let cslw = u16_at(word, 34 + csw * 2)? as usize;
    let long_start = 36 + csw * 2;
    let ccp_text = u32_at(word, long_start + 12)? as usize;
    let fc_base = long_start + cslw * 4 + 2;
    let fc_clx = u32_at(word, fc_base + 33 * 8)? as usize;
    let lcb_clx = u32_at(word, fc_base + 33 * 8 + 4)? as usize;
    if lcb_clx == 0 {
        let start = u32_at(word, 0x18)? as usize;
        let end = (u32_at(word, 0x1C)? as usize).min(word.len());
        let bytes = word.get(start..end)?;
        return Some(decode_ambiguous(bytes));
    }

    let clx = table.get(fc_clx..fc_clx + lcb_clx)?;
    let mut pos = 0usize;
    while pos < clx.len() && clx[pos] == 0x01 {
        pos += 3 + u16_at(clx, pos + 1)? as usize;
    }
    if clx.get(pos) != Some(&0x02) {
        return None;
    }
    let plc_len = u32_at(clx, pos + 1)? as usize;
    let plc = clx.get(pos + 5..pos + 5 + plc_len)?;
    if plc.len() < 4 {
        return None;
    }
    let count = (plc.len() - 4) / 12;
    let pcd_start = 4 * (count + 1);
    let mut output = String::new();
    for index in 0..count {
        let cp_start = u32_at(plc, index * 4)? as usize;
        let cp_end = (u32_at(plc, (index + 1) * 4)? as usize).min(ccp_text);
        if cp_start >= cp_end {
            continue;
        }
        let pcd = plc.get(pcd_start + index * 8..pcd_start + index * 8 + 8)?;
        let raw = u32_at(pcd, 2)?;
        let compressed = raw & 0x4000_0000 != 0;
        let offset = (raw & 0x3FFF_FFFF) as usize;
        let chars = cp_end - cp_start;
        let piece = if compressed {
            let bytes = word.get(offset / 2..offset / 2 + chars)?;
            decode_code_page(0, bytes)
        } else {
            let units: Vec<u16> = (0..chars)
                .map(|index| u16_at(word, offset + index * 2))
                .collect::<Option<Vec<_>>>()?;
            String::from_utf16_lossy(&units)
        };
        output.push_str(&piece);
    }
    Some(output)
}

pub(super) fn load_doc(path: &Path) -> Option<PreviewData> {
    let file = CompoundFile::open(path)?;
    let word = file.stream("WordDocument")?;
    let table = file
        .stream("1Table")
        .or_else(|| file.stream("0Table"))?;
    let lines = split_lines(&word_text(&word, &table)?);
    if lines.is_empty() {
        return None;
    }
    let mut section = DocumentSection::new(String::new());
    for line in lines {
        section.push_paragraph(line);
    }
    Some(finish_as(DocumentKind::Word, vec![section]))
}

fn parse_excel_string(bytes: &[u8], mut pos: usize) -> Option<(String, usize)> {
    let chars = u16_at(bytes, pos)? as usize;
    pos += 2;
    let flags = *bytes.get(pos)?;
    pos += 1;
    let wide = flags & 0x01 != 0;
    let byte_len = if wide { chars * 2 } else { chars };
    let value = bytes.get(pos..pos + byte_len)?;
    let text = if wide { utf16(value) } else { decode_code_page(0, value) };
    pos += byte_len;
    if flags & 0x04 != 0 {
        let runs = u16_at(bytes, pos)? as usize;
        pos += 2 + runs * 4;
    }
    if flags & 0x02 != 0 {
        let extra = u32_at(bytes, pos)? as usize;
        pos += 4 + extra;
    }
    Some((text, pos))
}

fn records(data: &[u8]) -> Vec<(u16, &[u8])> {
    let mut result = Vec::new();
    let mut pos = 0usize;
    while pos + 4 <= data.len() {
        let Some(id) = u16_at(data, pos) else { break };
        let Some(len) = u16_at(data, pos + 2) else { break };
        let len = len as usize;
        let Some(payload) = data.get(pos + 4..pos + 4 + len) else { break };
        result.push((id, payload));
        pos += 4 + len;
    }
    result
}

fn shared_strings(records: &[(u16, &[u8])]) -> Vec<String> {
    let mut items = Vec::new();
    let mut index = 0usize;
    while index < records.len() {
        if records[index].0 != 0x00FC {
            index += 1;
            continue;
        }
        let mut bytes = records[index].1.to_vec();
        index += 1;
        while index < records.len() && records[index].0 == 0x003C {
            bytes.extend_from_slice(records[index].1);
            index += 1;
        }
        let total = u32_at(&bytes, 0).unwrap_or(0) as usize;
        let mut pos = 4usize;
        for _ in 0..total.min(50_000) {
            let Some((text, next)) = parse_excel_string(&bytes, pos) else { break };
            items.push(text);
            pos = next;
        }
    }
    items
}

fn sheet_names(records: &[(u16, &[u8])]) -> Vec<String> {
    records
        .iter()
        .filter(|(id, _)| *id == 0x0085)
        .filter_map(|(_, payload)| {
            let chars = *payload.get(6)? as usize;
            let wide = payload.get(7)? & 0x01 != 0;
            let len = if wide { chars * 2 } else { chars };
            let bytes = payload.get(8..8 + len)?;
            Some(if wide { utf16(bytes) } else { decode_code_page(0, bytes) })
        })
        .collect()
}

fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return "#NUM!".to_string();
    }
    if value.fract().abs() < 1e-9 {
        return format!("{}", value as i64);
    }
    let text = format!("{:.4}", value);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn rk_value(rk: u32) -> f64 {
    let scaled = rk & 0x01 != 0;
    let integer = rk & 0x02 != 0;
    let value = if integer {
        ((rk as i32) >> 2) as f64
    } else {
        f64::from_bits(((rk & 0xFFFF_FFFC) as u64) << 32)
    };
    if scaled { value / 100.0 } else { value }
}

fn put_cell(rows: &mut Vec<Vec<String>>, row: usize, col: usize, value: String) {
    if row >= 4096 || col >= 96 || value.is_empty() {
        return;
    }
    if rows.len() <= row {
        rows.resize(row + 1, Vec::new());
    }
    if rows[row].len() <= col {
        rows[row].resize(col + 1, String::new());
    }
    rows[row][col] = value;
}

fn trim_rows(rows: &mut Vec<Vec<String>>) {
    for row in rows.iter_mut() {
        while row.last().map_or(false, |cell| cell.is_empty()) {
            row.pop();
        }
    }
    while rows.last().map_or(false, |row| row.is_empty()) {
        rows.pop();
    }
}

pub(super) fn load_xls(path: &Path) -> Option<PreviewData> {
    let file = CompoundFile::open(path)?;
    let bytes = file
        .stream("Workbook")
        .or_else(|| file.stream("Book"))?;
    let items = records(&bytes);
    let is_biff8 = items.iter().any(|(id, payload)| {
        *id == 0x0809 && payload.len() >= 4 && u16_at(payload, 0) == Some(0x0600)
    });
    if !is_biff8 {
        return None;
    }
    let titles = sheet_names(&items);
    let shared = shared_strings(&items);
    let mut sheets: Vec<Vec<Vec<String>>> = Vec::new();
    let mut current: Option<Vec<Vec<String>>> = None;
    let mut formula_cell: Option<(usize, usize)> = None;
    for (id, payload) in items {
        match id {
            0x0809 if payload.len() >= 4 && u16_at(payload, 2) == Some(0x0010) => {
                if let Some(rows) = current.take() {
                    sheets.push(rows);
                }
                current = Some(Vec::new());
            }
            0x000A => {
                if let Some(rows) = current.take() {
                    sheets.push(rows);
                }
            }
            0x00FD => {
                let (row, col) = (u16_at(payload, 0)? as usize, u16_at(payload, 2)? as usize);
                let index = u32_at(payload, 6)? as usize;
                if let Some(value) = shared.get(index) {
                    if let Some(rows) = current.as_mut() {
                        put_cell(rows, row, col, value.clone());
                    }
                }
            }
            0x0204 => {
                let (row, col) = (u16_at(payload, 0)? as usize, u16_at(payload, 2)? as usize);
                if let (Some((value, _)), Some(rows)) = (parse_excel_string(payload, 6), current.as_mut()) {
                    put_cell(rows, row, col, value);
                }
            }
            0x0203 => {
                let (row, col) = (u16_at(payload, 0)? as usize, u16_at(payload, 2)? as usize);
                if let (Some(value), Some(rows)) = (f64_at(payload, 6), current.as_mut()) {
                    put_cell(rows, row, col, format_number(value));
                }
            }
            0x027E => {
                let (row, col) = (u16_at(payload, 0)? as usize, u16_at(payload, 2)? as usize);
                if let (Some(rk), Some(rows)) = (u32_at(payload, 6), current.as_mut()) {
                    put_cell(rows, row, col, format_number(rk_value(rk)));
                }
            }
            0x00BD => {
                let (row, first) = (u16_at(payload, 0)? as usize, u16_at(payload, 2)? as usize);
                let last = u16_at(payload, payload.len() - 2)? as usize;
                for col in first..=last.min(95) {
                    let offset = 4 + (col - first) * 6;
                    if let (Some(rk), Some(rows)) = (u32_at(payload, offset + 2), current.as_mut()) {
                        put_cell(rows, row, col, format_number(rk_value(rk)));
                    }
                }
            }
            0x0006 => {
                let (row, col) = (u16_at(payload, 0)? as usize, u16_at(payload, 2)? as usize);
                if let Some(rows) = current.as_mut() {
                    put_cell(rows, row, col, String::new());
                }
                formula_cell = Some((row, col));
            }
            0x0207 => {
                if let (Some((row, col)), Some(rows)) = (formula_cell.take(), current.as_mut()) {
                    if let Some((value, _)) = parse_excel_string(payload, 0) {
                        put_cell(rows, row, col, value);
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(rows) = current {
        sheets.push(rows);
    }
    let mut sections = Vec::new();
    for (index, mut rows) in sheets.into_iter().enumerate() {
        trim_rows(&mut rows);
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

const PPT_TEXT_HEADER: u16 = 0x0F9F;
const PPT_TEXT_CHARS: u16 = 0x0FA0;
const PPT_TEXT_BYTES: u16 = 0x0FA8;

fn append_ppt_text(
    section: &mut DocumentSection,
    text: &str,
    title: &mut bool,
    seen: &mut HashSet<String>,
) {
    for line in split_lines(text) {
        // Binary presentations store outline text in both the slide list and the slide itself.
        if !seen.insert(line.clone()) {
            continue;
        }
        if *title {
            section.blocks.push(DocBlock::Heading { text: line, level: 2 });
            *title = false;
        } else {
            section.blocks.push(DocBlock::Paragraph {
                runs: vec![TextRun::plain(line)],
                indent: 1,
            });
        }
    }
}

fn collect_ppt_records(
    data: &[u8],
    section: &mut DocumentSection,
    title: &mut bool,
    seen: &mut HashSet<String>,
    depth: usize,
) {
    if depth > 12 {
        return;
    }
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let Some(header) = u16_at(data, pos) else { break };
        let Some(kind) = u16_at(data, pos + 2) else { break };
        let Some(len) = u32_at(data, pos + 4) else { break };
        let len = len as usize;
        let Some(payload) = data.get(pos + 8..pos + 8 + len) else { break };
        if header & 0x000F == 1 {
            collect_ppt_records(payload, section, title, seen, depth + 1);
        } else if kind == PPT_TEXT_HEADER {
            *title = payload.len() >= 4 && u32_at(payload, 0) == Some(0);
        } else if kind == PPT_TEXT_CHARS {
            append_ppt_text(section, &utf16(payload), title, seen);
        } else if kind == PPT_TEXT_BYTES {
            append_ppt_text(section, &decode_code_page(0, payload), title, seen);
        }
        pos += 8 + len;
    }
}

pub(super) fn load_ppt(path: &Path) -> Option<PreviewData> {
    let file = CompoundFile::open(path)?;
    let bytes = file.stream("PowerPoint Document")?;
    let mut section = DocumentSection::new(String::new());
    let mut title = false;
    let mut seen = HashSet::new();
    collect_ppt_records(&bytes, &mut section, &mut title, &mut seen, 0);
    if section.is_empty() {
        return None;
    }
    Some(finish_as(DocumentKind::PowerPoint, vec![section]))
}

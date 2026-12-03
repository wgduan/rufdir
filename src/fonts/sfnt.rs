use crate::prelude::*;

/// Decode raw bytes from the name table into text. Windows / Unicode platforms use UTF-16BE,
/// old Mac names are MacRoman, approximated here as Latin-1 (English names are unaffected).
pub(crate) fn decode_font_name(platform: u16, raw: &[u8]) -> Option<String> {
    let text = match platform {
        0 | 3 => {
            let units: Vec<u16> = raw
                .chunks_exact(2)
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                .collect();
            String::from_utf16(&units).ok()?
        }
        1 => raw.iter().map(|&byte| char::from(byte)).collect(),
        _ => return None,
    };
    let text = text
        .trim_matches(|ch: char| ch.is_control() || ch == '\0')
        .trim()
        .to_string();
    if text.is_empty() || text.len() > 128 || !text.chars().any(char::is_alphanumeric) {
        return None;
    }
    Some(text)
}

/// Parse an sfnt `name` table and return (Family, Subfamily).
/// The same name often has multi-language records: prefer en-US, then Unicode platform, other English,
/// other Windows languages, then Mac platform; Family takes 16 (Typographic) -> 1 -> 4 (Full),
/// Subfamily takes 17 (Typographic) -> 2. This keeps English full names like `Microsoft YaHei`
/// even on Chinese systems, instead of `msyh` or a localized translation.
pub(crate) fn parse_font_name_table(table: &[u8]) -> Option<(String, String)> {
    if table.len() < 6 {
        return None;
    }
    let count = u16::from_be_bytes([table[2], table[3]]) as usize;
    let string_offset = u16::from_be_bytes([table[4], table[5]]) as usize;
    if count == 0 || count > 1024 || 6 + count * 12 > table.len() {
        return None;
    }
    let mut family: Option<((u8, u8), String)> = None;
    let mut subfamily: Option<((u8, u8), String)> = None;
    let better = |slot: &Option<((u8, u8), String)>, key: (u8, u8)| match slot {
        Some((best, _)) => key < *best,
        None => true,
    };
    for index in 0..count {
        let record = &table[6 + index * 12..6 + (index + 1) * 12];
        let be16 = |at: usize| u16::from_be_bytes([record[at], record[at + 1]]);
        let platform = be16(0);
        let language = be16(4);
        let name_id = be16(6);
        let length = be16(8) as usize;
        let offset = be16(10) as usize;
        let Some(start) = string_offset.checked_add(offset) else {
            continue;
        };
        let Some(end) = start.checked_add(length) else {
            continue;
        };
        if end > table.len() {
            continue;
        }
        let Some(text) = decode_font_name(platform, &table[start..end]) else {
            continue;
        };
        let language_rank: u8 = match (platform, language) {
            (3, 0x0409) => 0,
            (0, _) => 1,
            (3, 0x0809 | 0x0c09 | 0x1009 | 0x1409) => 2,
            (3, _) => 3,
            _ => 4,
        };
        let family_priority = match name_id {
            16 => Some(0),
            1 => Some(1),
            4 => Some(2),
            _ => None,
        };
        if let Some(priority) = family_priority {
            let key = (priority, language_rank);
            if better(&family, key) {
                family = Some((key, text.clone()));
            }
        }
        let subfamily_priority = match name_id {
            17 => Some(0),
            2 => Some(1),
            _ => None,
        };
        if let Some(priority) = subfamily_priority {
            let key = (priority, language_rank);
            if better(&subfamily, key) {
                subfamily = Some((key, text));
            }
        }
    }
    Some((
        family?.1,
        subfamily.map(|(_, text)| text).unwrap_or_default(),
    ))
}

/// Read only the sfnt directory and name table; never load the whole font file into memory (system fonts are often tens of MB).
/// For TTC / OTC take the first face; if parsing fails return None and the caller falls back to the file name.
pub(crate) fn read_font_names(path: &Path) -> Option<(String, String)> {
    let mut file = fs::File::open(path).ok()?;
    let mut header = [0u8; 12];
    file.read_exact(&mut header).ok()?;
    // `ttcf` header: tag(4) + version(4) + numFonts(4) + offsetTable[numFonts],
    // so the u32 immediately after the 12 bytes already read is the sfnt directory offset of the first font.
    let directory = if &header[0..4] == b"ttcf" {
        let mut offset = [0u8; 4];
        file.read_exact(&mut offset).ok()?;
        u64::from(u32::from_be_bytes(offset))
    } else {
        0
    };
    file.seek(SeekFrom::Start(directory)).ok()?;
    let mut sfnt = [0u8; 12];
    file.read_exact(&mut sfnt).ok()?;
    let count = u16::from_be_bytes([sfnt[4], sfnt[5]]) as usize;
    if count == 0 || count > 512 {
        return None;
    }
    let mut records = vec![0u8; count * 16];
    file.read_exact(&mut records).ok()?;
    let mut name_table: Option<(u32, u32)> = None;
    for record in records.chunks_exact(16) {
        if &record[0..4] == b"name" {
            let offset = u32::from_be_bytes([record[8], record[9], record[10], record[11]]);
            let length = u32::from_be_bytes([record[12], record[13], record[14], record[15]]);
            name_table = Some((offset, length));
            break;
        }
    }
    let (offset, length) = name_table?;
    if length < 6 || length > 1 << 20 {
        return None;
    }
    file.seek(SeekFrom::Start(u64::from(offset))).ok()?;
    let mut table = vec![0u8; length as usize];
    file.read_exact(&mut table).ok()?;
    parse_font_name_table(&table)
}

/// Family + Subfamily -> display name. Do not append names like `Regular`; do append weight / slant,
/// so `arial.ttf` and `arialbd.ttf` do not both display as `Arial`.
pub(crate) fn font_label(family: &str, subfamily: &str) -> String {
    let style = subfamily.trim().to_ascii_lowercase();
    let plain = style.is_empty() || matches!(style.as_str(), "regular" | "book" | "normal" | "roman");
    if plain || family.to_ascii_lowercase().contains(&style) {
        family.to_string()
    } else {
        format!("{family} {subfamily}")
    }
}

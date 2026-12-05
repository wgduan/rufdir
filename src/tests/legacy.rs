//! Synthetic legacy Office fixtures: they exercise the binary parsers without shipping
//! copyrighted sample documents.

use super::*;
use std::io::Write;

const END: u32 = 0xFFFF_FFFE;
const FREE: u32 = 0xFFFF_FFFF;

fn put_u16(bytes: &mut Vec<u8>, offset: usize, value: u16) {
    if bytes.len() < offset + 2 {
        bytes.resize(offset + 2, 0);
    }
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(bytes: &mut Vec<u8>, offset: usize, value: u32) {
    if bytes.len() < offset + 4 {
        bytes.resize(offset + 4, 0);
    }
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_f64(bytes: &mut Vec<u8>, offset: usize, value: f64) {
    if bytes.len() < offset + 8 {
        bytes.resize(offset + 8, 0);
    }
    bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn directory_entry(name: &str, kind: u8, start: u32, size: usize, child: u32) -> [u8; 128] {
    let mut entry = vec![0u8; 128];
    let units: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    for (index, unit) in units.iter().enumerate() {
        put_u16(&mut entry, index * 2, *unit);
    }
    put_u16(&mut entry, 64, (units.len() * 2) as u16);
    entry[66] = kind;
    entry[67] = 1;
    put_u32(&mut entry, 68, FREE);
    put_u32(&mut entry, 72, FREE);
    put_u32(&mut entry, 76, child);
    put_u32(&mut entry, 116, start);
    put_u32(&mut entry, 120, size as u32);
    let mut result = [0u8; 128];
    result.copy_from_slice(&entry);
    result
}

fn compound_file(streams: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut bytes = vec![0u8; 512];
    bytes[..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    put_u16(&mut bytes, 0x1E, 9);
    put_u16(&mut bytes, 0x20, 6);
    put_u32(&mut bytes, 0x2C, 1);
    put_u32(&mut bytes, 0x30, 1);
    // Keep synthetic streams in normal sectors; real files use the 4096-byte mini-stream cutoff.
    put_u32(&mut bytes, 0x38, 0);
    put_u32(&mut bytes, 0x3C, END);
    put_u32(&mut bytes, 0x44, END);
    put_u32(&mut bytes, 0x4C, 0);

    let mut starts = Vec::new();
    let mut next_sector = 2u32;
    for (_, payload) in streams {
        starts.push(next_sector);
        next_sector += ((payload.len() + 511) / 512).max(1) as u32;
    }

    let mut fat = vec![0xFFu8; 512];
    put_u32(&mut fat, 0, 0xFFFF_FFFD);
    put_u32(&mut fat, 4, END);
    for (start, (_, payload)) in starts.iter().zip(streams.iter()) {
        let sectors = ((payload.len() + 511) / 512).max(1);
        for sector in 0..sectors {
            let index = (*start as usize - 2 + sector) * 4 + 8;
            let next = if sector + 1 < sectors {
                *start + sector as u32 + 1
            } else {
                END
            };
            put_u32(&mut fat, index, next);
        }
    }
    bytes.extend_from_slice(&fat);

    let mut directory = vec![0u8; 512];
    directory[..128].copy_from_slice(&directory_entry("Root Entry", 5, END, 0, 1));
    for (index, ((name, payload), start)) in streams.iter().zip(starts.iter()).enumerate() {
        let entry = directory_entry(name, 2, *start, payload.len(), FREE);
        directory[128 + index * 128..256 + index * 128].copy_from_slice(&entry);
    }
    bytes.extend_from_slice(&directory);
    for (_, payload) in streams {
        let sectors = ((payload.len() + 511) / 512).max(1);
        let mut chain = vec![0u8; sectors * 512];
        chain[..payload.len()].copy_from_slice(payload);
        bytes.extend_from_slice(&chain);
    }
    bytes
}

fn compound_file_with_mini_stream(payload: &[u8]) -> Vec<u8> {
    let mut file = vec![0u8; 512];
    file[..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    put_u16(&mut file, 0x1E, 9);
    put_u16(&mut file, 0x20, 6);
    put_u32(&mut file, 0x2C, 1);
    put_u32(&mut file, 0x30, 1);
    put_u32(&mut file, 0x38, 4096);
    put_u32(&mut file, 0x3C, 3);
    put_u32(&mut file, 0x40, 1);
    put_u32(&mut file, 0x4C, 0);

    let mut fat = vec![0xFFu8; 512];
    put_u32(&mut fat, 0, 0xFFFF_FFFD);
    put_u32(&mut fat, 4, END);
    put_u32(&mut fat, 8, END);
    put_u32(&mut fat, 12, END);
    file.extend_from_slice(&fat);

    let mut directory = vec![0u8; 512];
    directory[..128].copy_from_slice(&directory_entry("Root Entry", 5, 2, 64, 1));
    directory[128..256].copy_from_slice(&directory_entry("Data", 2, 0, payload.len(), FREE));
    file.extend_from_slice(&directory);

    let mut mini = vec![0u8; 512];
    mini[..payload.len()].copy_from_slice(payload);
    file.extend_from_slice(&mini);

    let mut mini_fat = vec![0xFFu8; 512];
    put_u32(&mut mini_fat, 0, END);
    file.extend_from_slice(&mini_fat);
    file
}

fn temp_path(name: &str, extension: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "rufdir-legacy-{}-{}.{}",
        name,
        std::process::id(),
        extension
    ))
}

fn document_text(data: &PreviewData) -> Vec<String> {
    let PreviewData::Document { sections, .. } = data else {
        return Vec::new();
    };
    sections
        .iter()
        .flat_map(|section| section.blocks.iter())
        .filter_map(|block| match block {
            DocBlock::Heading { text, .. } => Some(text.clone()),
            DocBlock::Paragraph { runs, .. } => {
                Some(runs.iter().map(|run| run.text.as_str()).collect::<String>())
            }
            DocBlock::Table { .. } => None,
        })
        .collect()
}

fn document_tables(data: &PreviewData) -> Vec<Vec<Vec<String>>> {
    let PreviewData::Document { sections, .. } = data else {
        return Vec::new();
    };
    sections
        .iter()
        .flat_map(|section| section.blocks.iter())
        .filter_map(|block| match block {
            DocBlock::Table { rows } => Some(rows.clone()),
            _ => None,
        })
        .collect()
}

fn doc_fixture() -> Vec<u8> {
    let mut word = vec![0u8; 0x600];
    put_u16(&mut word, 0, 0xA5EC);
    put_u16(&mut word, 32, 0x000E);
    put_u16(&mut word, 62, 0x0016);
    put_u32(&mut word, 76, 12);
    put_u16(&mut word, 152, 0x005D);
    put_u32(&mut word, 418, 0);
    put_u32(&mut word, 422, 33);
    let hello: Vec<u16> = "Hello".encode_utf16().collect();
    for (index, unit) in hello.iter().enumerate() {
        put_u16(&mut word, 0x400 + index * 2, *unit);
    }
    word[0x500..0x507].copy_from_slice(b" World\r");

    let mut table = vec![0x02];
    put_u32(&mut table, 1, 28);
    for (index, cp) in [0u32, 5, 12].iter().enumerate() {
        put_u32(&mut table, 5 + index * 4, *cp);
    }
    put_u16(&mut table, 17, 0);
    put_u32(&mut table, 19, 0x400);
    put_u16(&mut table, 23, 0);
    put_u16(&mut table, 25, 0);
    put_u32(&mut table, 27, 0x4000_0A00);
    put_u16(&mut table, 31, 0);

    compound_file(&[("WordDocument", word), ("1Table", table)])
}

fn record(id: u16, payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&id.to_le_bytes());
    bytes.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

fn xls_fixture() -> Vec<u8> {
    let mut bytes = Vec::new();
    let bof = [0x00, 0x06, 0x05, 0x00];
    bytes.extend_from_slice(&record(0x0809, &bof));

    let mut sst = Vec::new();
    put_u32(&mut sst, 0, 2);
    for text in ["Name", "Ada"] {
        let offset = sst.len();
        put_u16(&mut sst, offset, text.len() as u16);
        sst.push(0);
        sst.extend_from_slice(text.as_bytes());
    }
    bytes.extend_from_slice(&record(0x00FC, &sst));

    let mut boundsheet = vec![0u8; 8];
    boundsheet[6] = 5;
    boundsheet.extend_from_slice(b"Sheet");
    bytes.extend_from_slice(&record(0x0085, &boundsheet));
    bytes.extend_from_slice(&record(0x000A, &[]));

    let sheet = [0x00, 0x06, 0x10, 0x00];
    bytes.extend_from_slice(&record(0x0809, &sheet));
    for (row, col, index) in [(0u16, 0u16, 0u32), (0, 1, 1)] {
        let mut payload = vec![0u8; 10];
        put_u16(&mut payload, 0, row);
        put_u16(&mut payload, 2, col);
        put_u32(&mut payload, 6, index);
        bytes.extend_from_slice(&record(0x00FD, &payload));
    }
    let mut number = vec![0u8; 14];
    put_u16(&mut number, 0, 1);
    put_f64(&mut number, 6, 42.0);
    bytes.extend_from_slice(&record(0x0203, &number));
    let mut rk = vec![0u8; 10];
    put_u16(&mut rk, 0, 1);
    put_u16(&mut rk, 2, 1);
    put_u32(&mut rk, 6, (7 << 2) | 2);
    bytes.extend_from_slice(&record(0x027E, &rk));
    bytes.extend_from_slice(&record(0x000A, &[]));
    compound_file(&[("Workbook", bytes)])
}

fn ppt_record(header: u16, kind: u16, payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&header.to_le_bytes());
    bytes.extend_from_slice(&kind.to_le_bytes());
    bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

fn ppt_fixture() -> Vec<u8> {
    let mut inner = Vec::new();
    inner.extend_from_slice(&ppt_record(0, 0x0F9F, &0u32.to_le_bytes()));
    let title: Vec<u16> = "Title".encode_utf16().collect();
    let mut chars = Vec::new();
    for unit in title {
        chars.extend_from_slice(&unit.to_le_bytes());
    }
    inner.extend_from_slice(&ppt_record(0, 0x0FA0, &chars));
    inner.extend_from_slice(&ppt_record(0, 0x0F9F, &1u32.to_le_bytes()));
    inner.extend_from_slice(&ppt_record(0, 0x0FA8, b"Body text\r"));
    let document = ppt_record(1, 0x0FF0, &inner);
    compound_file(&[("PowerPoint Document", document)])
}

fn preview_from_file(path: &Path) -> PreviewData {
    preview_document::load_office(path).expect("preview should be extracted")
}

#[test]
fn compound_file_reads_mini_streams() {
    let path = temp_path("mini", "bin");
    fs::write(&path, compound_file_with_mini_stream(b"mini payload")).unwrap();
    let file = crate::compound_file::CompoundFile::open(&path).expect("CFB should open");
    assert_eq!(file.stream("Data").expect("stream should read"), b"mini payload");
    let _ = fs::remove_file(path);
}

#[test]
fn legacy_doc_piece_table_extracts_text() {
    let path = temp_path("doc", "doc");
    fs::write(&path, doc_fixture()).unwrap();
    let data = preview_from_file(&path);
    assert_eq!(document_text(&data), vec!["Hello World".to_string()]);
    let _ = fs::remove_file(path);
}

#[test]
fn legacy_xls_reads_shared_strings_and_numbers() {
    let path = temp_path("xls", "xls");
    fs::write(&path, xls_fixture()).unwrap();
    let data = preview_from_file(&path);
    assert_eq!(
        document_tables(&data),
        vec![vec![
            vec!["Name".to_string(), "Ada".to_string()],
            vec!["42".to_string(), "7".to_string()],
        ]]
    );
    let _ = fs::remove_file(path);
}

#[test]
fn legacy_ppt_reads_title_and_body_atoms() {
    let path = temp_path("ppt", "ppt");
    fs::write(&path, ppt_fixture()).unwrap();
    let data = preview_from_file(&path);
    assert_eq!(
        document_text(&data),
        vec!["Title".to_string(), "Body text".to_string()]
    );
    let _ = fs::remove_file(path);
}

#[test]
fn pptx_slides_are_extracted_as_document_sections() {
    let path = temp_path("pptx", "pptx");
    let file = fs::File::create(&path).unwrap();
    let mut archive = zip::ZipWriter::new(file);
    archive
        .start_file("ppt/slides/slide1.xml", zip::write::SimpleFileOptions::default())
        .unwrap();
    archive
        .write_all(
            b"<p:sld><a:p><a:t>Slide title</a:t></a:p><a:p><a:t>Slide body</a:t></a:p></p:sld>",
        )
        .unwrap();
    archive.finish().unwrap();
    let data = preview_from_file(&path);
    assert_eq!(
        document_text(&data),
        vec!["Slide title".to_string(), "Slide body".to_string()]
    );
    let _ = fs::remove_file(path);
}

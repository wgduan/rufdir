//! Minimal OLE Compound File Binary reader for legacy Office documents.
//!
//! Only the parts needed by preview extraction are implemented: sector chains (including
//! DIFAT and mini streams), the directory stream and named stream reads. No external crate.

use crate::prelude::*;

const MAX_FILE_BYTES: usize = 96 * 1024 * 1024;
const MAX_SECTOR: u32 = 0xFFFF_FFFA;
const END_OF_CHAIN: u32 = 0xFFFF_FFFE;
const MINI_SECTOR_SIZE: usize = 64;

#[derive(Clone, Copy)]
struct StreamEntry {
    start: u32,
    size: usize,
    mini: bool,
}

pub(crate) struct CompoundFile {
    data: Vec<u8>,
    sector_size: usize,
    fat: Vec<u32>,
    mini_fat: Vec<u32>,
    mini_stream: Vec<u8>,
    streams: HashMap<String, StreamEntry>,
}

fn u16_at(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn valid_sector(id: u32) -> bool {
    id < MAX_SECTOR
}

fn sector_offset(id: u32, sector_size: usize, data_len: usize) -> Option<usize> {
    let id = id as usize;
    let offset = if sector_size == 4096 {
        (id + 1).checked_mul(sector_size)?
    } else {
        512usize.checked_add(id.checked_mul(512)?)?
    };
    if offset.checked_add(sector_size)? <= data_len {
        Some(offset)
    } else {
        None
    }
}

fn sector_bytes<'a>(data: &'a [u8], id: u32, sector_size: usize) -> Option<&'a [u8]> {
    let offset = sector_offset(id, sector_size, data.len())?;
    data.get(offset..offset + sector_size)
}

fn chain(start: u32, table: &[u32], max: usize) -> Option<Vec<u32>> {
    let mut ids = Vec::new();
    let mut current = start;
    let mut seen = HashSet::new();
    while valid_sector(current) {
        if !seen.insert(current) || ids.len() >= max {
            return None;
        }
        ids.push(current);
        current = *table.get(current as usize)?;
    }
    if current == END_OF_CHAIN {
        Some(ids)
    } else {
        None
    }
}

fn read_chain(data: &[u8], table: &[u32], start: u32, sector_size: usize) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    for id in chain(start, table, data.len() / sector_size + 1)? {
        bytes.extend_from_slice(sector_bytes(data, id, sector_size)?);
    }
    Some(bytes)
}

fn decode_name(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

impl CompoundFile {
    /// Open a legacy Office file and index its streams. Returns None for non-OLE or damaged files.
    pub(crate) fn open(path: &Path) -> Option<Self> {
        let data = fs::read(path).ok()?;
        if data.len() < 512 || data.len() > MAX_FILE_BYTES {
            return None;
        }
        const SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        if data.get(..8)? != SIGNATURE {
            return None;
        }
        let sector_shift = u16_at(&data, 0x1E)?;
        if sector_shift != 9 && sector_shift != 12 {
            return None;
        }
        let sector_size = 1usize << sector_shift;
        if u16_at(&data, 0x20)? != 6 {
            return None;
        }
        let cutoff = u32_at(&data, 0x38)? as usize;
        let fat_count = u32_at(&data, 0x2C)? as usize;
        let first_dir = u32_at(&data, 0x30)?;
        let first_mini = u32_at(&data, 0x3C)?;
        let mini_count = u32_at(&data, 0x40)? as usize;
        let difat_count = u32_at(&data, 0x48)? as usize;
        let first_difat = u32_at(&data, 0x44)?;

        let mut fat_sectors = Vec::new();
        for index in 0..fat_count.min(109) {
            let id = u32_at(&data, 0x4C + index * 4)?;
            if valid_sector(id) {
                fat_sectors.push(id);
            }
        }
        let difat_ids = sector_size / 4 - 1;
        let mut next_difat = first_difat;
        for _ in 0..difat_count.min(MAX_SECTOR as usize) {
            if !valid_sector(next_difat) || fat_sectors.len() >= fat_count {
                break;
            }
            let offset = sector_offset(next_difat, sector_size, data.len())?;
            for index in 0..difat_ids {
                let id = u32_at(&data, offset + index * 4)?;
                if valid_sector(id) && fat_sectors.len() < fat_count {
                    fat_sectors.push(id);
                }
            }
            next_difat = u32_at(&data, offset + difat_ids * 4)?;
        }
        if fat_sectors.len() != fat_count || fat_count > data.len() / 4 {
            return None;
        }

        let mut fat = Vec::with_capacity(fat_count * (sector_size / 4));
        for id in fat_sectors {
            fat.extend_from_slice(&u32_slice(sector_bytes(&data, id, sector_size)?));
        }

        let directory = read_chain(&data, &fat, first_dir, sector_size)?;
        let mut streams = HashMap::new();
        let mut root = StreamEntry {
            start: END_OF_CHAIN,
            size: 0,
            mini: false,
        };
        for entry in directory.chunks_exact(128) {
            if entry[66] != 2 && entry[66] != 5 {
                continue;
            }
            let name_len = u16_at(entry, 64)? as usize;
            if name_len == 0 || name_len > 64 || name_len % 2 != 0 {
                continue;
            }
            let name = decode_name(&entry[..name_len - 2]);
            let stream = StreamEntry {
                start: u32_at(entry, 116)?,
                size: u32_at(entry, 120)? as usize,
                mini: false,
            };
            if entry[66] == 5 {
                root = stream;
            } else if !name.is_empty() {
                streams.insert(name, StreamEntry { mini: stream.size < cutoff, ..stream });
            }
        }

        let mini_fat = if mini_count > 0 {
            let bytes = read_chain(&data, &fat, first_mini, sector_size).unwrap_or_default();
            u32_slice(&bytes)
        } else {
            Vec::new()
        };
        let mini_stream = if root.size > 0 {
            read_chain(&data, &fat, root.start, sector_size).unwrap_or_default()
        } else {
            Vec::new()
        };

        Some(Self {
            data,
            sector_size,
            fat,
            mini_fat,
            mini_stream,
            streams,
        })
    }

    /// Read a named stream, following either the normal FAT or the root mini stream.
    pub(crate) fn stream(&self, name: &str) -> Option<Vec<u8>> {
        let entry = *self.streams.get(name)?;
        if entry.size == 0 {
            return Some(Vec::new());
        }
        let bytes = if entry.mini {
            let mut output = Vec::new();
            let mut current = entry.start;
            let mut seen = HashSet::new();
            while valid_sector(current) {
                if !seen.insert(current) {
                    return None;
                }
                let offset = (current as usize).checked_mul(MINI_SECTOR_SIZE)?;
                output.extend_from_slice(self.mini_stream.get(offset..offset + MINI_SECTOR_SIZE)?);
                current = *self.mini_fat.get(current as usize)?;
            }
            if current != END_OF_CHAIN {
                return None;
            }
            output
        } else {
            read_chain(&self.data, &self.fat, entry.start, self.sector_size)?
        };
        if bytes.len() < entry.size {
            return None;
        }
        Some(bytes[..entry.size].to_vec())
    }
}

fn u32_slice(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(4)
        .map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compound_file_rejects_non_ole_bytes() {
        assert!(CompoundFile::open(Path::new("Cargo.toml")).is_none());
    }

    #[test]
    fn end_of_chain_is_not_a_valid_sector_id() {
        assert!(!valid_sector(END_OF_CHAIN));
        assert!(!valid_sector(0xFFFF_FFFF));
    }

    #[test]
    fn sector_offsets_account_for_the_512_byte_header() {
        assert_eq!(sector_offset(0, 512, 1024), Some(512));
        assert_eq!(sector_offset(3, 4096, 20_480), Some(16_384));
        assert_eq!(sector_offset(4, 512, 1024), None);
    }
}

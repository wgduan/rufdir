/// User folders resolved through the Windows Known Folders API, so redirected locations
/// (OneDrive, a different drive, a renamed local folder) are honored just like Explorer does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KnownFolder {
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Music,
    Videos,
}

#[cfg(windows)]
mod imp {
    use super::KnownFolder;
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLogicalDrives() -> u32;
        fn GetDriveTypeW(root_path: *const u16) -> u32;
        fn GetDiskFreeSpaceExW(
            root_path: *const u16,
            free_bytes_available: *mut u64,
            total_number_of_bytes: *mut u64,
            total_number_of_free_bytes: *mut u64,
        ) -> i32;
        fn WideCharToMultiByte(
            code_page: u32,
            flags: u32,
            wide_char_str: *const u16,
            wide_char_str_len: i32,
            multi_byte_str: *mut u8,
            multi_byte_str_len: i32,
            default_char: *const u8,
            used_default_char: *mut i32,
        ) -> i32;
        fn MultiByteToWideChar(
            code_page: u32,
            flags: u32,
            multi_byte_str: *const u8,
            multi_byte_str_len: i32,
            wide_char_str: *mut u16,
            wide_char_str_len: i32,
        ) -> i32;
        fn LCMapStringEx(
            locale_name: *const u16,
            map_flags: u32,
            src_str: *const u16,
            src_len: i32,
            dest_str: *mut c_void,
            dest_len: i32,
            version_info: *mut c_void,
            reserved: *mut c_void,
            sort_handle: isize,
        ) -> i32;
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(virtual_key: i32) -> i16;
        fn GetKeyState(virtual_key: i32) -> i16;
        fn GetCursorPos(point: *mut Point) -> i32;
        fn WindowFromPoint(point: Point) -> *mut c_void;
        fn GetWindowThreadProcessId(window: *mut c_void, process_id: *mut u32) -> u32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcessId() -> u32;
        fn GetCurrentProcess() -> *mut c_void;
    }

    #[link(name = "psapi")]
    extern "system" {
        fn EmptyWorkingSet(process: *mut c_void) -> i32;
    }

    /// Release pages that are not currently needed back to the OS. Windows keeps them in the
    /// process working set until memory pressure; a file manager sits idle most of the time, so
    /// trimming after a few seconds of no input drops Task Manager's memory figure from ~120 MB
    /// to ~20 MB without touching committed private bytes or user-visible state.
    pub fn trim_working_set() {
        unsafe {
            EmptyWorkingSet(GetCurrentProcess());
        }
    }

    /// Physical cursor position in screen pixels, used to locate an Explorer drop.
    pub fn cursor_position() -> Option<(f32, f32)> {
        let mut point = Point { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut point) } == 0 {
            return None;
        }
        Some((point.x as f32, point.y as f32))
    }

    /// Whether the window under the physical cursor belongs to another process (Explorer, the
    /// desktop, etc.). This catches drags onto windows overlapping Rufdir, where the cursor is
    /// still inside our rectangle but the mouse events already go to that other window.
    pub fn cursor_over_foreign_window() -> bool {
        let mut point = Point { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut point) } == 0 {
            return false;
        }
        let window = unsafe { WindowFromPoint(point) };
        if window.is_null() {
            return false;
        }
        let mut process_id = 0u32;
        unsafe {
            GetWindowThreadProcessId(window, &mut process_id);
        }
        process_id != unsafe { GetCurrentProcessId() }
    }

    /// Read a physical key's down state directly. egui Key events on Windows do not always carry correct
    /// modifier state (and Ctrl+C/Ctrl+V are intercepted by egui and turned into internal events),
    /// so Shift/Ctrl state is queried directly here.
    pub fn key_down(virtual_key: i32) -> bool {
        unsafe {
            let async_state = GetAsyncKeyState(virtual_key) as u16 & 0x8000 != 0;
            let sync_state = GetKeyState(virtual_key) as u16 & 0x8000 != 0;
            async_state || sync_state
        }
    }

    /// Physical state of the left mouse button (VK_LBUTTON), used to hand an in-app drag over to
    /// a native OLE drag while the button is still held.
    pub fn mouse_left_down() -> bool {
        unsafe { GetAsyncKeyState(0x01) as u16 & 0x8000 != 0 }
    }

    fn to_wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn logical_drives() -> Vec<String> {
        let mask = unsafe { GetLogicalDrives() };
        (0..26)
            .filter(|index| mask & (1u32 << index) != 0)
            .map(|index| format!("{}:\\", (b'A' + index as u8) as char))
            .collect()
    }

    pub fn drive_type(path: &str) -> u32 {
        unsafe { GetDriveTypeW(to_wide(path).as_ptr()) }
    }

    pub fn disk_usage(path: &str) -> Option<(u64, u64)> {
        let mut free_available = 0u64;
        let mut total = 0u64;
        let mut free_total = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                to_wide(path).as_ptr(),
                &mut free_available,
                &mut total,
                &mut free_total,
            )
        };
        if ok != 0 && total > 0 {
            Some((free_available, total))
        } else {
            None
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct KnownFolderId {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    // GUIDs of the six user folders Rufdir adds by default. All are resolved through
    // SHGetKnownFolderPath so redirected locations are honored exactly like in Explorer.
    fn folder_id(kind: KnownFolder) -> KnownFolderId {
        match kind {
            KnownFolder::Desktop => KnownFolderId {
                data1: 0xB4BF_CC3A,
                data2: 0xDB2C,
                data3: 0x424C,
                data4: [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41],
            },
            KnownFolder::Documents => KnownFolderId {
                data1: 0xFDD3_9AD0,
                data2: 0x238F,
                data3: 0x46AF,
                data4: [0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7],
            },
            KnownFolder::Downloads => KnownFolderId {
                data1: 0x374D_E290,
                data2: 0x123F,
                data3: 0x4565,
                data4: [0x91, 0x64, 0x39, 0xC4, 0x92, 0x5E, 0x46, 0x7B],
            },
            KnownFolder::Pictures => KnownFolderId {
                data1: 0x33E2_8130,
                data2: 0x4E1E,
                data3: 0x4676,
                data4: [0x83, 0x5A, 0x98, 0xD5, 0xCD, 0xE7, 0x20, 0x95],
            },
            KnownFolder::Music => KnownFolderId {
                data1: 0x4BD8_D571,
                data2: 0x6D19,
                data3: 0x48D3,
                data4: [0xBE, 0x97, 0x42, 0x22, 0x20, 0x08, 0x0E, 0x43],
            },
            KnownFolder::Videos => KnownFolderId {
                data1: 0x1898_9B1D,
                data2: 0x99B5,
                data3: 0x455B,
                data4: [0x84, 0x1C, 0xAB, 0x7C, 0x74, 0xE4, 0xDD, 0xFC],
            },
        }
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(
            folder_id: *const KnownFolderId,
            flags: u32,
            token: *mut c_void,
            path: *mut *mut u16,
        ) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(ptr: *mut c_void);
    }

    /// Get the system-registered path of a user folder (including redirection / OneDrive);
    /// return None when the folder is unavailable.
    pub fn known_folder(kind: KnownFolder) -> Option<PathBuf> {
        let id = folder_id(kind);
        let mut wide: *mut u16 = std::ptr::null_mut();
        let hr = unsafe { SHGetKnownFolderPath(&id, 0, std::ptr::null_mut(), &mut wide) };
        if hr != 0 || wide.is_null() {
            return None;
        }
        let mut len = 0usize;
        while unsafe { *wide.add(len) } != 0 {
            len += 1;
        }
        let slice = unsafe { std::slice::from_raw_parts(wide, len) };
        let path = PathBuf::from(OsString::from_wide(slice));
        unsafe { CoTaskMemFree(wide as *mut c_void) };
        Some(path)
    }

    /// Chinese character -> pinyin initial (A-Z). Use Win32 to convert the character to GBK (CP936), then look it up by
    /// the GB2312 level-1 "pinyin ordered" quwei code ranges, avoiding a pinyin library or a mapping table of
    /// thousands of characters. Non-Chinese characters, level-2 entries (radical ordered) and unconvertible characters return None.
    /// Boundaries are the first character of each A..Z group (no pinyin starts with I / U / V), with a sentinel after "Zuo".
    pub fn pinyin_initial(ch: char) -> Option<u8> {
        const BOUNDS: [i32; 24] = [
            1601, 1637, 1833, 2078, 2274, 2302, 2433, 2594, 2787, 3106, 3212, 3472,
            3635, 3722, 3730, 3858, 4027, 4086, 4390, 4558, 4684, 4925, 5249, 5600,
        ];
        const LETTERS: &[u8; 23] = b"ABCDEFGHJKLMNOPQRSTWXYZ";
        let codepoint = ch as u32;
        if codepoint < 0x80 || codepoint > 0xFFFF {
            return None;
        }
        let wide = [codepoint as u16];
        let mut bytes = [0u8; 2];
        let written = unsafe {
            WideCharToMultiByte(
                936,
                0,
                wide.as_ptr(),
                1,
                bytes.as_mut_ptr(),
                2,
                std::ptr::null(),
                std::ptr::null_mut(),
            )
        };
        if written != 2 || bytes[0] < 0xB0 || bytes[0] > 0xD7 || bytes[1] < 0xA1 {
            return None;
        }
        // quwei code = (high byte - 0xA0) * 100 + (low byte - 0xA0)
        let area = (bytes[0] as i32 - 0xA0) * 100 + (bytes[1] as i32 - 0xA0);
        for i in 0..LETTERS.len() {
            if area >= BOUNDS[i] && area < BOUNDS[i + 1] {
                return Some(LETTERS[i]);
            }
        }
        None
    }

    /// Decode an ANSI byte string with a Windows code page. Code page 0 means the system ANSI
    /// code page, which is what legacy Office files use for compressed 8-bit text.
    pub fn decode_code_page(code_page: u32, bytes: &[u8]) -> String {
        if bytes.is_empty() {
            return String::new();
        }
        let len = unsafe {
            MultiByteToWideChar(
                code_page,
                0,
                bytes.as_ptr(),
                bytes.len() as i32,
                std::ptr::null_mut(),
                0,
            )
        };
        if len <= 0 {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        let mut wide = vec![0u16; len as usize];
        let written = unsafe {
            MultiByteToWideChar(
                code_page,
                0,
                bytes.as_ptr(),
                bytes.len() as i32,
                wide.as_mut_ptr(),
                len,
            )
        };
        if written <= 0 || written as usize > wide.len() {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        wide.truncate(written as usize);
        String::from_utf16_lossy(&wide)
    }

    /// Binary collation key for file/folder names. Windows' zh-CN collation sorts Han characters by pinyin,
    /// including multi-syllable words and case-insensitive Latin text, so the file list matches Explorer's
    /// natural order instead of raw Unicode code-point order. Computed once per sort, not per comparison.
    pub fn name_sort_key(name: &str) -> Vec<u8> {
        const LCMAP_SORTKEY: u32 = 0x00000400;
        const LCMAP_LINGUISTIC_CASING: u32 = 0x10000000;
        let fallback = || name.to_lowercase().into_bytes();
        let locale: Vec<u16> = "zh-CN".encode_utf16().chain(Some(0)).collect();
        let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        let flags = LCMAP_SORTKEY | LCMAP_LINGUISTIC_CASING;
        let len = unsafe {
            LCMapStringEx(
                locale.as_ptr(),
                flags,
                wide.as_ptr(),
                -1,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        };
        if len <= 0 {
            return fallback();
        }
        let mut key = vec![0u8; len as usize];
        let written = unsafe {
            LCMapStringEx(
                locale.as_ptr(),
                flags,
                wide.as_ptr(),
                -1,
                key.as_mut_ptr() as *mut c_void,
                len,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        };
        if written <= 0 || written as usize > key.len() {
            return fallback();
        }
        key.truncate(written as usize);
        key
    }
}

#[cfg(not(windows))]
mod imp {
    use super::KnownFolder;
    use std::path::PathBuf;

    pub fn known_folder(_kind: KnownFolder) -> Option<PathBuf> {
        None
    }

    pub fn key_down(_virtual_key: i32) -> bool {
        false
    }

    pub fn mouse_left_down() -> bool {
        false
    }

    pub fn cursor_position() -> Option<(f32, f32)> {
        None
    }

    pub fn cursor_over_foreign_window() -> bool {
        false
    }

    pub fn pinyin_initial(_ch: char) -> Option<u8> {
        None
    }

    pub fn name_sort_key(name: &str) -> Vec<u8> {
        name.to_lowercase().into_bytes()
    }

    pub fn decode_code_page(_code_page: u32, bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    pub fn trim_working_set() {}
}

pub(crate) use imp::*;

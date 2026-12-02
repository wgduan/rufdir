#[cfg(windows)]
mod imp {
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
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(virtual_key: i32) -> i16;
        fn GetKeyState(virtual_key: i32) -> i16;
    }

    /// 直接读取物理按键是否按下。egui 的 Key 事件在 Windows 上不一定带对
    /// 修饰键状态（且 Ctrl+C/Ctrl+V 会被 egui 拦截转成内部事件），
    /// 因此 Shift/Ctrl 状态在这里直接查询。
    pub fn key_down(virtual_key: i32) -> bool {
        unsafe {
            let async_state = GetAsyncKeyState(virtual_key) as u16 & 0x8000 != 0;
            let sync_state = GetKeyState(virtual_key) as u16 & 0x8000 != 0;
            async_state || sync_state
        }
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

    /// FOLDERID_Desktop：桌面可能被重定向到 OneDrive 或其它盘，
    /// 不能简单用 USERPROFILE\Desktop。
    const FOLDERID_DESKTOP: KnownFolderId = KnownFolderId {
        data1: 0xB4BF_CC3A,
        data2: 0xDB2C,
        data3: 0x424C,
        data4: [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41],
    };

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

    /// 取系统登记的桌面路径（含重定向 / OneDrive），失败时返回 None。
    pub fn desktop_folder() -> Option<PathBuf> {
        let mut wide: *mut u16 = std::ptr::null_mut();
        let hr = unsafe {
            SHGetKnownFolderPath(
                &FOLDERID_DESKTOP,
                0,
                std::ptr::null_mut(),
                &mut wide,
            )
        };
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

    /// 汉字 → 拼音首字母（A-Z）。用 Win32 把字符转成 GBK(CP936)，再按
    /// GB2312 一级字库「按拼音排序」的区位码区间查表，避免引入拼音库或维护
    /// 几千字的映射表。非汉字、二级字库（按部首排序）、无法转换的字符返回 None。
    /// 边界为 A..Z 各组首字（无 I / U / V 开头的拼音），末位是「座」之后的哨兵。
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
        // 区位码 = (高位字节 - 0xA0) * 100 + (低位字节 - 0xA0)
        let area = (bytes[0] as i32 - 0xA0) * 100 + (bytes[1] as i32 - 0xA0);
        for i in 0..LETTERS.len() {
            if area >= BOUNDS[i] && area < BOUNDS[i + 1] {
                return Some(LETTERS[i]);
            }
        }
        None
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn key_down(_virtual_key: i32) -> bool {
        false
    }

    pub fn pinyin_initial(_ch: char) -> Option<u8> {
        None
    }
}

pub(crate) use imp::*;

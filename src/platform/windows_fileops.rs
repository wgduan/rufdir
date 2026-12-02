/// Windows 文件操作：回收站删除 / 彻底删除 / 剪贴板复制粘贴（CF_HDROP）。
/// 剪贴板使用标准 HDROP 格式，可以与系统资源管理器互相复制粘贴。
#[cfg(windows)]
mod imp {
    use std::ffi::{c_void, OsString};
    use std::mem::size_of;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::PathBuf;

    const FO_DELETE: u32 = 3;
    const FOF_ALLOWUNDO: u16 = 0x0040;
    const FOF_NOCONFIRMATION: u16 = 0x0010;
    const CF_HDROP: u32 = 15;
    const GMEM_MOVEABLE: u32 = 0x0002;
    const DROPEFFECT_COPY: u32 = 1;
    const DROPEFFECT_MOVE: u32 = 2;

    #[repr(C)]
    struct ShFileOpStructW {
        hwnd: *mut c_void,
        w_func: u32,
        from: *const u16,
        to: *const u16,
        flags: u16,
        any_operations_aborted: i32,
        name_mappings: *mut c_void,
        progress_title: *const u16,
    }

    #[repr(C)]
    struct DropFiles {
        file_offset: u32,
        point: [i32; 2],
        non_client: i32,
        wide: i32,
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHFileOperationW(operation: *mut ShFileOpStructW) -> i32;
        fn DragQueryFileW(handle: *mut c_void, index: u32, dest: *mut u16, chars: u32) -> u32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
        fn GetClipboardData(format: u32) -> *mut c_void;
        fn RegisterClipboardFormatW(name: *const u16) -> u32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalLock(mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(mem: *mut c_void) -> i32;
    }

    fn paths_to_wide(paths: &[PathBuf]) -> Vec<u16> {
        let mut wide = Vec::new();
        for path in paths {
            wide.extend(path.as_os_str().encode_wide());
            wide.push(0);
        }
        wide.push(0);
        wide
    }

    /// 删除文件。to_recycle_bin = true 时移入回收站；false 时彻底删除。
    /// 两种情况都不弹系统对话框，确认交互由程序自己的确认框负责。
    pub fn delete(paths: &[PathBuf], to_recycle_bin: bool) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        let from = paths_to_wide(paths);
        let mut operation = ShFileOpStructW {
            hwnd: std::ptr::null_mut(),
            w_func: FO_DELETE,
            from: from.as_ptr(),
            to: std::ptr::null(),
            flags: if to_recycle_bin {
                FOF_ALLOWUNDO | FOF_NOCONFIRMATION
            } else {
                FOF_NOCONFIRMATION
            },
            any_operations_aborted: 0,
            name_mappings: std::ptr::null_mut(),
            progress_title: std::ptr::null(),
        };
        let code = unsafe { SHFileOperationW(&mut operation) };
        if code != 0 {
            return Err(crate::tf!("Error code {}", "错误码 {}", code));
        }
        if operation.any_operations_aborted != 0 {
            return Err(crate::tr("The operation was canceled", "操作已被取消").to_string());
        }
        Ok(())
    }

    /// 把一组文件写入剪贴板（CF_HDROP + Preferred DropEffect）。
    /// cut=true 标记为移动（Ctrl+X），false 为复制（Ctrl+C）；资源管理器
    /// 会读取该标记决定粘贴时执行移动还是复制。
    pub fn copy_to_clipboard(paths: &[PathBuf], cut: bool) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        if unsafe { OpenClipboard(std::ptr::null_mut()) } == 0 {
            return Err(crate::tr("Could not open the clipboard", "无法打开剪贴板").to_string());
        }
        let result = unsafe {
            if EmptyClipboard() == 0 {
                Err(crate::tr("Could not clear the clipboard", "清空剪贴板失败").to_string())
            } else {
                let data = paths_to_wide(paths);
                let header_size = size_of::<DropFiles>();
                let data_bytes = data.len() * 2;
                let handle = GlobalAlloc(GMEM_MOVEABLE, header_size + data_bytes);
                if handle.is_null() {
                    Err(crate::tr("Memory allocation failed", "内存分配失败").to_string())
                } else {
                    let ptr = GlobalLock(handle) as *mut u8;
                    if ptr.is_null() {
                        Err(crate::tr("Memory lock failed", "内存锁定失败").to_string())
                    } else {
                        let header = DropFiles {
                            file_offset: header_size as u32,
                            point: [0, 0],
                            non_client: 0,
                            wide: 1,
                        };
                        std::ptr::copy_nonoverlapping(
                            &header as *const DropFiles as *const u8,
                            ptr,
                            header_size,
                        );
                        let data_ptr = data.as_ptr() as *const u8;
                        std::ptr::copy_nonoverlapping(
                            data_ptr,
                            ptr.add(header_size),
                            data_bytes,
                        );
                        GlobalUnlock(handle);
                        // 成功后剪贴板接管内存，无需也不能再释放。
                        if SetClipboardData(CF_HDROP, handle).is_null() {
                            Err(crate::tr("Could not write to the clipboard", "写入剪贴板失败").to_string())
                        } else {
                            // 标记操作类型，让资源管理器粘贴时决定复制还是移动。
                            let format_name: Vec<u16> =
                                "Preferred DropEffect\0".encode_utf16().collect();
                            let format = RegisterClipboardFormatW(format_name.as_ptr());
                            if format != 0 {
                                let effect = GlobalAlloc(GMEM_MOVEABLE, 4);
                                if !effect.is_null() {
                                    let effect_ptr = GlobalLock(effect) as *mut u32;
                                    if !effect_ptr.is_null() {
                                        *effect_ptr = if cut {
                                            DROPEFFECT_MOVE
                                        } else {
                                            DROPEFFECT_COPY
                                        };
                                        GlobalUnlock(effect);
                                        SetClipboardData(format, effect);
                                    }
                                }
                            }
                            Ok(())
                        }
                    }
                }
            }
        };
        unsafe {
            CloseClipboard();
        }
        result
    }

    /// 读取剪贴板中的文件列表（与资源管理器互通）。
    pub fn clipboard_files() -> Vec<PathBuf> {
        let mut files = Vec::new();
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return files;
            }
            let handle = GetClipboardData(CF_HDROP);
            if !handle.is_null() {
                let count = DragQueryFileW(handle, 0xFFFF_FFFF, std::ptr::null_mut(), 0);
                for index in 0..count {
                    let chars = DragQueryFileW(handle, index, std::ptr::null_mut(), 0);
                    if chars == 0 {
                        continue;
                    }
                    let mut buffer = vec![0u16; chars as usize + 1];
                    DragQueryFileW(handle, index, buffer.as_mut_ptr(), buffer.len() as u32);
                    let name = OsString::from_wide(&buffer[..chars as usize]);
                    files.push(PathBuf::from(name));
                }
            }
            CloseClipboard();
        }
        files
    }

    /// 剪贴板是否声明为"剪切/移动"。其它程序写入的普通 CF_HDROP
    /// 若没有 Preferred DropEffect 格式，按复制处理。
    pub fn clipboard_is_move() -> bool {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return false;
            }
            let format_name: Vec<u16> =
                "Preferred DropEffect\0".encode_utf16().collect();
            let format = RegisterClipboardFormatW(format_name.as_ptr());
            let mut is_move = false;
            if format != 0 {
                let handle = GetClipboardData(format);
                if !handle.is_null() {
                    let ptr = GlobalLock(handle) as *const u32;
                    if !ptr.is_null() {
                        is_move = (*ptr & DROPEFFECT_MOVE) != 0;
                        GlobalUnlock(handle);
                    }
                }
            }
            CloseClipboard();
            is_move
        }
    }

    /// 清空剪贴板。移动粘贴完成后调用：与 Windows 一致，一次剪切只能粘贴一次。
    pub fn clear_clipboard() {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                EmptyClipboard();
                CloseClipboard();
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::PathBuf;

    pub fn delete(_paths: &[PathBuf], _to_recycle_bin: bool) -> Result<(), String> {
        Err(crate::tr("Windows only", "仅 Windows 支持").to_string())
    }

    pub fn copy_to_clipboard(_paths: &[PathBuf], _cut: bool) -> Result<(), String> {
        Err(crate::tr("Windows only", "仅 Windows 支持").to_string())
    }

    pub fn clipboard_files() -> Vec<PathBuf> {
        Vec::new()
    }

    pub fn clipboard_is_move() -> bool {
        false
    }

    pub fn clear_clipboard() {}
}

pub(crate) use imp::*;

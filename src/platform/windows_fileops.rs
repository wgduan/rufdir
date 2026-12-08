/// Windows file operations: Recycle Bin delete / permanent delete / clipboard copy-paste (CF_HDROP).
/// The clipboard uses the standard HDROP format, interoperable with Explorer copy/paste.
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

    /// Delete files. When to_recycle_bin = true move to the Recycle Bin; when false delete permanently.
    /// Neither case shows a system dialog; confirmation is handled by our own dialogs.
    pub fn delete(paths: &[PathBuf], to_recycle_bin: bool) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        crate::debug_log!(
            "delete: {} path(s), recycle_bin={}",
            paths.len(),
            to_recycle_bin
        );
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
            crate::error_log!(
                "shell delete failed with code {}: first path {}",
                code,
                paths[0].display()
            );
            return Err(crate::tf!("Error code {}", code));
        }
        if operation.any_operations_aborted != 0 {
            crate::error_log!("shell delete was canceled");
            return Err(crate::tr("The operation was canceled").to_string());
        }
        crate::debug_log!("delete ok: {} path(s)", paths.len());
        Ok(())
    }

    /// Write a batch of files to the clipboard (CF_HDROP + Preferred DropEffect).
    /// cut=true marks a move (Ctrl+X), false a copy (Ctrl+C); Explorer
    /// reads this flag to decide whether pasting performs a move or a copy.
    pub fn copy_to_clipboard(paths: &[PathBuf], cut: bool) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        if unsafe { OpenClipboard(std::ptr::null_mut()) } == 0 {
            return Err(crate::tr("Could not open the clipboard").to_string());
        }
        let result = unsafe {
            if EmptyClipboard() == 0 {
                Err(crate::tr("Could not clear the clipboard").to_string())
            } else {
                let data = paths_to_wide(paths);
                let header_size = size_of::<DropFiles>();
                let data_bytes = data.len() * 2;
                let handle = GlobalAlloc(GMEM_MOVEABLE, header_size + data_bytes);
                if handle.is_null() {
                    Err(crate::tr("Memory allocation failed").to_string())
                } else {
                    let ptr = GlobalLock(handle) as *mut u8;
                    if ptr.is_null() {
                        Err(crate::tr("Memory lock failed").to_string())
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
                        // On success the clipboard takes ownership of the memory; we must not free it.
                        if SetClipboardData(CF_HDROP, handle).is_null() {
                            Err(crate::tr("Could not write to the clipboard").to_string())
                        } else {
                            // Mark the operation type so Explorer decides copy versus move on paste.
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

    /// Read the file list from the clipboard (interoperable with Explorer).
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

    /// Whether the clipboard declares "cut / move". A plain CF_HDROP written by another app
    /// without Preferred DropEffect is treated as a copy.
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

    /// Clear the clipboard. Called after a move-paste: as on Windows, one cut can be pasted only once.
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
        Err(crate::tr("Windows only").to_string())
    }

    pub fn copy_to_clipboard(_paths: &[PathBuf], _cut: bool) -> Result<(), String> {
        Err(crate::tr("Windows only").to_string())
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

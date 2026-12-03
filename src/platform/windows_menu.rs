/// Result of a native context menu: a Shell command ran, the user asked to rename, or nothing happened.
pub(crate) enum MenuResult {
    Executed,
    Rename(std::path::PathBuf),
    Dismissed,
}

#[cfg(windows)]
mod imp {
    use super::MenuResult;
    use std::ffi::{c_char, c_void};
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};

    const BHID_SFUIOBJECT: Guid = Guid {
        data1: 0x3981_e225,
        data2: 0xf559,
        data3: 0x11d3,
        data4: [0x8e, 0x3a, 0x00, 0xc0, 0x4f, 0x68, 0x37, 0xd5],
    };
    const IID_ISHELLITEM: Guid = Guid {
        data1: 0x4382_6d1e,
        data2: 0xe718,
        data3: 0x42ee,
        data4: [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe],
    };
    const IID_ICONTEXTMENU: Guid = Guid {
        data1: 0x0002_14e4,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_ICONTEXTMENU2: Guid = Guid {
        data1: 0x0002_14f4,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_ICONTEXTMENU3: Guid = Guid {
        data1: 0xbcfc_e0a0,
        data2: 0xec17,
        data3: 0x11d0,
        data4: [0x8d, 0x10, 0x00, 0xa0, 0xc9, 0x0f, 0x27, 0x19],
    };

    const WM_INITMENUPOPUP: u32 = 0x0117;
    const WM_MENUCHAR: u32 = 0x0120;
    const WM_DRAWITEM: u32 = 0x002b;
    const WM_MEASUREITEM: u32 = 0x002c;
    const TPM_RETURNCMD: u32 = 0x0100;
    const TPM_RIGHTBUTTON: u32 = 0x0002;
    const GCS_VERBW: u32 = 0x0004;
    const CMIC_MASK_UNICODE: u32 = 0x00004000;
    const MF_STRING: u32 = 0x00000000;
    const MF_SEPARATOR: u32 = 0x00000800;
    /// Command id for our own "Rename" item, safely above the range Shell fills (first_cmd + 0x7fff).
    const CUSTOM_RENAME_ID: usize = 0x8000;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct CminvokeCommandInfo {
        cb_size: u32,
        f_mask: u32,
        hwnd: *mut c_void,
        lp_verb: *const c_char,
        lp_parameters: *const c_char,
        lp_directory: *const c_char,
        n_show: i32,
    }

    #[repr(C)]
    struct CminvokeCommandInfoEx {
        cb_size: u32,
        f_mask: u32,
        hwnd: *mut c_void,
        lp_verb: *const c_char,
        lp_parameters: *const c_char,
        lp_directory: *const c_char,
        n_show: i32,
        lp_verb_w: *const u16,
        lp_parameters_w: *const u16,
        lp_directory_w: *const u16,
        lp_title: *const c_char,
        lp_title_w: *const u16,
        pt_invoke_x: i32,
        pt_invoke_y: i32,
    }

    #[repr(C)]
    struct IShellItemVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        bind_to_handler: unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            *const Guid,
            *mut *mut c_void,
        ) -> i32,
        unused: [unsafe extern "system" fn(); 4],
    }

    #[repr(C)]
    struct IShellItemArrayVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        bind_to_handler: unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            *const Guid,
            *mut *mut c_void,
        ) -> i32,
        unused: [unsafe extern "system" fn(); 6],
    }

    #[repr(C)]
    struct IContextMenuVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        query_context_menu:
            unsafe extern "system" fn(*mut c_void, isize, u32, u32, u32, u32) -> i32,
        invoke_command: unsafe extern "system" fn(*mut c_void, *const CminvokeCommandInfo) -> i32,
        get_command_string:
            unsafe extern "system" fn(*mut c_void, u32, u32, *mut u32, *mut u8, u32) -> i32,
    }

    #[repr(C)]
    struct IContextMenu2Vtbl {
        base: IContextMenuVtbl,
        handle_menu_msg: unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> i32,
    }

    #[repr(C)]
    struct IContextMenu3Vtbl {
        base: IContextMenuVtbl,
        handle_menu_msg: unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> i32,
        handle_menu_msg2:
            unsafe extern "system" fn(*mut c_void, u32, usize, isize, *mut isize) -> i32,
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHCreateItemFromParsingName(
            path: *const u16,
            bind_ctx: *mut c_void,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
        fn SHParseDisplayName(
            name: *const u16,
            bind_ctx: *mut c_void,
            pidl: *mut *mut c_void,
            attributes_in: u32,
            attributes_out: *mut u32,
        ) -> i32;
        fn SHCreateShellItemArrayFromIDLists(
            count: u32,
            pidls: *const *const c_void,
            array: *mut *mut c_void,
        ) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, co_init: u32) -> i32;
        fn CoUninitialize();
        fn CoTaskMemFree(ptr: *mut c_void);
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetActiveWindow() -> *mut c_void;
        fn GetForegroundWindow() -> *mut c_void;
        fn IsWindow(hwnd: *mut c_void) -> i32;
        fn CreatePopupMenu() -> isize;
        fn DestroyMenu(menu: isize) -> i32;
        fn AppendMenuW(menu: isize, flags: u32, id: usize, text: *const u16) -> i32;
        fn TrackPopupMenuEx(
            menu: isize,
            flags: u32,
            x: i32,
            y: i32,
            hwnd: *mut c_void,
            params: *const c_void,
        ) -> i32;
        fn GetClientRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn ClientToScreen(hwnd: *mut c_void, point: *mut Point) -> i32;
    }

    type SubclassProc = unsafe extern "system" fn(
        *mut c_void,
        u32,
        usize,
        isize,
        usize,
        usize,
    ) -> isize;

    #[link(name = "comctl32")]
    extern "system" {
        fn SetWindowSubclass(
            hwnd: *mut c_void,
            proc: SubclassProc,
            id: usize,
            data: usize,
        ) -> i32;
        fn RemoveWindowSubclass(hwnd: *mut c_void, proc: SubclassProc, id: usize) -> i32;
        fn DefSubclassProc(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
    }

    struct MenuContext {
        cm2: *mut c_void,
        cm3: *mut c_void,
    }

    unsafe extern "system" fn subclass_proc(
        hwnd: *mut c_void,
        msg: u32,
        wparam: usize,
        lparam: isize,
        _id: usize,
        data: usize,
    ) -> isize {
        let ctx = &*(data as *const MenuContext);
        if matches!(
            msg,
            WM_INITMENUPOPUP | WM_MENUCHAR | WM_DRAWITEM | WM_MEASUREITEM
        ) {
            if !ctx.cm3.is_null() {
                let vtbl = &**(ctx.cm3 as *const *const IContextMenu3Vtbl);
                let mut result: isize = 0;
                let hr = (vtbl.handle_menu_msg2)(ctx.cm3, msg, wparam, lparam, &mut result);
                if hr >= 0 {
                    return result;
                }
            } else if !ctx.cm2.is_null() {
                let vtbl = &**(ctx.cm2 as *const *const IContextMenu2Vtbl);
                let hr = (vtbl.handle_menu_msg)(ctx.cm2, msg, wparam, lparam);
                if hr >= 0 {
                    return 0;
                }
            }
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    fn hresult_message(hr: i32) -> String {
        format!("HRESULT 0x{:08X}", hr as u32)
    }

    /// Show the native Windows context menu for a set of files/folders.
    /// A single path is equivalent to a single-item menu; for multiple paths an IShellItemArray is built so
    /// commands such as Cut / Copy / Delete act on the whole selection at once (like Explorer).
    pub fn show_multi(
        ctx: &egui::Context,
        paths: &[PathBuf],
        pos: egui::Pos2,
    ) -> Result<MenuResult, String> {
        if paths.is_empty() {
            return Ok(MenuResult::Dismissed);
        }
        let active = unsafe { GetActiveWindow() };
        let foreground = unsafe { GetForegroundWindow() };
        let hwnd = if !foreground.is_null() && unsafe { IsWindow(foreground) } != 0 {
            foreground
        } else {
            active
        };
        if hwnd.is_null() {
            return Err(crate::tr("Could not get the window handle", "无法获取窗口句柄").to_string());
        }

        let com_hr = unsafe { CoInitializeEx(null_mut(), 0x02 | 0x04) };
        if com_hr < 0 {
            return Err(hresult_message(com_hr));
        }

        // Rename applies to one item only; drives have no name to change.
        let rename_target = if paths.len() == 1 && paths[0].parent().is_some() {
            Some(paths[0].clone())
        } else {
            None
        };
        let result = if paths.len() == 1 {
            show_one(ctx, &paths[0], pos, hwnd, rename_target.as_deref())
        } else {
            show_array(ctx, paths, pos, hwnd)
        };
        unsafe { CoUninitialize() };
        result
    }

    /// Multi-item menu: convert each path to an absolute PIDL, build an IShellItemArray and then get IContextMenu.
    fn show_array(
        ctx: &egui::Context,
        paths: &[PathBuf],
        pos: egui::Pos2,
        hwnd: *mut c_void,
    ) -> Result<MenuResult, String> {
        let mut pidls: Vec<*mut c_void> = Vec::with_capacity(paths.len());
        for path in paths {
            let wide: Vec<u16> = path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let mut pidl: *mut c_void = null_mut();
            let mut attributes: u32 = 0;
            let hr = unsafe {
                SHParseDisplayName(wide.as_ptr(), null_mut(), &mut pidl, 0, &mut attributes)
            };
            if hr < 0 || pidl.is_null() {
                free_pidls(&pidls);
                return Err(hresult_message(hr));
            }
            pidls.push(pidl);
        }

        let mut array: *mut c_void = null_mut();
        let hr = unsafe {
            SHCreateShellItemArrayFromIDLists(
                pidls.len() as u32,
                pidls.as_ptr() as *const *const c_void,
                &mut array,
            )
        };
        // The array has copied the PIDLs, so they can be released immediately.
        free_pidls(&pidls);
        if hr < 0 || array.is_null() {
            return Err(hresult_message(hr));
        }

        let array_vtbl = unsafe { &**(array as *const *const IShellItemArrayVtbl) };
        let mut cm: *mut c_void = null_mut();
        let hr = unsafe {
            (array_vtbl.bind_to_handler)(
                array,
                null_mut(),
                &BHID_SFUIOBJECT,
                &IID_ICONTEXTMENU,
                &mut cm,
            )
        };
        if hr < 0 || cm.is_null() {
            unsafe { (array_vtbl.release)(array) };
            return Err(hresult_message(hr));
        }
        let result = run_popup_menu(ctx, cm, pos, hwnd, None);
        unsafe { (array_vtbl.release)(array) };
        result
    }

    fn free_pidls(pidls: &[*mut c_void]) {
        for pidl in pidls {
            unsafe { CoTaskMemFree(*pidl) };
        }
    }

    unsafe fn release_com(ptr: *mut c_void) {
        if !ptr.is_null() {
            let vtbl = &**(ptr as *const *const IContextMenuVtbl);
            (vtbl.release)(ptr);
        }
    }

    fn show_one(
        ctx: &egui::Context,
        path: &Path,
        pos: egui::Pos2,
        hwnd: *mut c_void,
        rename_target: Option<&Path>,
    ) -> Result<MenuResult, String> {
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut shell_item: *mut c_void = null_mut();
        let hr = unsafe {
            SHCreateItemFromParsingName(
                wide.as_ptr(),
                null_mut(),
                &IID_ISHELLITEM,
                &mut shell_item,
            )
        };
        if hr < 0 || shell_item.is_null() {
            return Err(hresult_message(hr));
        }

        let shell_vtbl = unsafe { &**(shell_item as *const *const IShellItemVtbl) };
        // Get IContextMenu via IShellItem::BindToHandler(BHID_SFUIObject).
        // This is the standard way for single-item context menus; the resulting IContextMenu executes InvokeCommand correctly.
        let mut cm: *mut c_void = null_mut();
        let hr = unsafe {
            (shell_vtbl.bind_to_handler)(
                shell_item,
                null_mut(),
                &BHID_SFUIOBJECT,
                &IID_ICONTEXTMENU,
                &mut cm,
            )
        };
        if hr < 0 || cm.is_null() {
            unsafe { (shell_vtbl.release)(shell_item) };
            return Err(hresult_message(hr));
        }

        let result = run_popup_menu(ctx, cm, pos, hwnd, rename_target);
        unsafe { (shell_vtbl.release)(shell_item) };
        result
    }

    /// Show the popup menu and execute the chosen command. Ownership of cm is transferred here and released here.
    fn run_popup_menu(
        ctx: &egui::Context,
        cm: *mut c_void,
        pos: egui::Pos2,
        hwnd: *mut c_void,
        rename_target: Option<&Path>,
    ) -> Result<MenuResult, String> {
        let cm_vtbl = unsafe { &**(cm as *const *const IContextMenuVtbl) };
        let mut cm2: *mut c_void = null_mut();
        let mut cm3: *mut c_void = null_mut();
        unsafe {
            (cm_vtbl.query_interface)(cm, &IID_ICONTEXTMENU2, &mut cm2);
            (cm_vtbl.query_interface)(cm, &IID_ICONTEXTMENU3, &mut cm3);
        }

        let menu = unsafe { CreatePopupMenu() };
        if menu == 0 {
            unsafe {
                release_com(cm3);
                release_com(cm2);
                release_com(cm);
            }
            return Err(crate::tr("Could not create the menu", "创建菜单失败").to_string());
        }

        let first_cmd = 1u32;
        let hr = unsafe {
            (cm_vtbl.query_context_menu)(cm, menu, 0, first_cmd, 0x7fff, 0)
        };
        if hr < 0 {
            unsafe {
                DestroyMenu(menu);
                release_com(cm3);
                release_com(cm2);
                release_com(cm);
            }
            return Err(hresult_message(hr));
        }

        // Shell's IContextMenu obtained from a shell item does not expose a working Rename verb:
        // the verb needs a shell view site to start its in-place edit. Append our own item instead,
        // and handle it in-app (see `MenuResult::Rename`). Only for a single file/folder, never drives.
        if rename_target.is_some() {
            let label = crate::tr("Rename", "重命名");
            let wide: Vec<u16> = label.encode_utf16().chain(std::iter::once(0)).collect();
            unsafe {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                AppendMenuW(menu, MF_STRING, CUSTOM_RENAME_ID, wide.as_ptr());
            }
        }

        let mut origin = Point { x: 0, y: 0 };
        let mut rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            GetClientRect(hwnd, &mut rect);
            ClientToScreen(hwnd, &mut origin);
        }
        let scale = ctx.pixels_per_point();
        let screen_x = origin.x + (pos.x * scale) as i32;
        let screen_y = origin.y + (pos.y * scale) as i32;

        let menu_ctx = MenuContext { cm2, cm3 };
        let subclassed = unsafe {
            SetWindowSubclass(
                hwnd,
                subclass_proc,
                1,
                &menu_ctx as *const MenuContext as usize,
            )
        };
        let command = unsafe {
            TrackPopupMenuEx(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                screen_x,
                screen_y,
                hwnd,
                null(),
            )
        };
        let mut invoked = false;
        let mut invoke_error: Option<String> = None;
        // Our own item reports its id directly; let the caller open the rename dialog instead of
        // asking Shell to invoke a verb it cannot run without a shell view site.
        let mut rename_request: Option<PathBuf> = None;
        if command as usize == CUSTOM_RENAME_ID {
            rename_request = rename_target.map(Path::to_path_buf);
        } else if command > 0 {
            let cmd = (command as u32) - first_cmd;
            // Get the Unicode verb for the chosen menu item (e.g. open / delete / rename / properties).
            // This Shell implementation does not accept integer or ANSI verbs; CMINVOKECOMMANDINFOEX with a Unicode verb is required.
            let mut verb_buf_w = [0u16; 128];
            let mut reserved: u32 = 0;
            let gcs_w_hr = unsafe {
                (cm_vtbl.get_command_string)(
                    cm,
                    cmd,
                    GCS_VERBW,
                    &mut reserved,
                    verb_buf_w.as_mut_ptr() as *mut u8,
                    verb_buf_w.len() as u32,
                )
            };
            let verb_len = verb_buf_w
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(verb_buf_w.len());

            let mut hr = -1i32;
            if gcs_w_hr >= 0 && verb_len > 0 {
                let info_ex = CminvokeCommandInfoEx {
                    cb_size: size_of::<CminvokeCommandInfoEx>() as u32,
                    f_mask: CMIC_MASK_UNICODE,
                    hwnd,
                    lp_verb: cmd as usize as *const c_char,
                    lp_parameters: null(),
                    lp_directory: null(),
                    n_show: 1,
                    lp_verb_w: verb_buf_w.as_ptr(),
                    lp_parameters_w: null(),
                    lp_directory_w: null(),
                    lp_title: null(),
                    lp_title_w: null(),
                    pt_invoke_x: 0,
                    pt_invoke_y: 0,
                };
                hr = unsafe {
                    (cm_vtbl.invoke_command)(
                        cm,
                        &info_ex as *const CminvokeCommandInfoEx as *const CminvokeCommandInfo,
                    )
                };
            }
            if hr < 0 {
                invoke_error = Some(hresult_message(hr));
            } else {
                invoked = true;
            }
        }

        if subclassed != 0 {
            unsafe { RemoveWindowSubclass(hwnd, subclass_proc, 1) };
        }
        unsafe { DestroyMenu(menu) };

        unsafe {
            release_com(menu_ctx.cm3);
            release_com(menu_ctx.cm2);
            release_com(cm);
        }
        match (rename_request, invoke_error) {
            (_, Some(error)) => Err(error),
            (Some(path), None) => Ok(MenuResult::Rename(path)),
            (None, None) => Ok(if invoked {
                MenuResult::Executed
            } else {
                MenuResult::Dismissed
            }),
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::PathBuf;

    pub fn show_multi(
        _ctx: &egui::Context,
        _paths: &[PathBuf],
        _pos: egui::Pos2,
    ) -> Result<crate::MenuResult, String> {
        Ok(crate::MenuResult::Dismissed)
    }
}

pub(crate) use imp::*;

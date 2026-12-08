use std::ffi::{c_char, c_void};

    pub(super) const BHID_SFUIOBJECT: Guid = Guid {
        data1: 0x3981_e225,
        data2: 0xf559,
        data3: 0x11d3,
        data4: [0x8e, 0x3a, 0x00, 0xc0, 0x4f, 0x68, 0x37, 0xd5],
    };
    pub(super) const IID_ISHELLITEM: Guid = Guid {
        data1: 0x4382_6d1e,
        data2: 0xe718,
        data3: 0x42ee,
        data4: [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe],
    };
    pub(super) const IID_ISHELLFOLDER: Guid = Guid {
        data1: 0x0002_14e6,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    pub(super) const IID_ISHELLEXTINIT: Guid = Guid {
        data1: 0x0002_14e8,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    pub(super) const IID_ICONTEXTMENU: Guid = Guid {
        data1: 0x0002_14e4,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    pub(super) const IID_ICONTEXTMENU2: Guid = Guid {
        data1: 0x0002_14f4,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    pub(super) const IID_ICONTEXTMENU3: Guid = Guid {
        data1: 0xbcfc_e0a0,
        data2: 0xec17,
        data3: 0x11d0,
        data4: [0x8d, 0x10, 0x00, 0xa0, 0xc9, 0x0f, 0x27, 0x19],
    };

    /// Shell's "New" submenu extension (HKCR\\Directory\\Background\\shellex\\ContextMenuHandlers\\New).
    pub(super) const CLSID_NEW_MENU: Guid = Guid {
        data1: 0xd969_a300,
        data2: 0xe7ff,
        data3: 0x11d0,
        data4: [0xa9, 0x3b, 0x00, 0xa0, 0xc9, 0x0f, 0x27, 0x19],
    };
    pub(super) const CLSCTX_INPROC_SERVER: u32 = 0x01;

    pub(super) const WM_INITMENUPOPUP: u32 = 0x0117;
    pub(super) const WM_MENUCHAR: u32 = 0x0120;
    pub(super) const WM_DRAWITEM: u32 = 0x002b;
    pub(super) const WM_MEASUREITEM: u32 = 0x002c;
    pub(super) const TPM_RETURNCMD: u32 = 0x0100;
    pub(super) const TPM_RIGHTBUTTON: u32 = 0x0002;
    pub(super) const GCS_VERBW: u32 = 0x0004;
    pub(super) const CMIC_MASK_UNICODE: u32 = 0x00004000;
    pub(super) const MF_STRING: u32 = 0x00000000;
    pub(super) const MF_SEPARATOR: u32 = 0x00000800;
    pub(super) const MF_BYPOSITION: u32 = 0x00000400;
    /// Command id for our own "Rename" item, safely above the range Shell fills (first_cmd + 0x7fff).
    pub(super) const CUSTOM_RENAME_ID: usize = 0x8000;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) struct Guid {
        pub(super) data1: u32,
        pub(super) data2: u16,
        pub(super) data3: u16,
        pub(super) data4: [u8; 8],
    }

    #[repr(C)]
    pub(super) struct Point {
        pub(super) x: i32,
        pub(super) y: i32,
    }

    #[repr(C)]
    pub(super) struct Rect {
        pub(super) left: i32,
        pub(super) top: i32,
        pub(super) right: i32,
        pub(super) bottom: i32,
    }

    #[repr(C)]
    pub(super) struct CminvokeCommandInfo {
        pub(super) cb_size: u32,
        pub(super) f_mask: u32,
        pub(super) hwnd: *mut c_void,
        pub(super) lp_verb: *const c_char,
        pub(super) lp_parameters: *const c_char,
        pub(super) lp_directory: *const c_char,
        pub(super) n_show: i32,
    }

    #[repr(C)]
    pub(super) struct CminvokeCommandInfoEx {
        pub(super) cb_size: u32,
        pub(super) f_mask: u32,
        pub(super) hwnd: *mut c_void,
        pub(super) lp_verb: *const c_char,
        pub(super) lp_parameters: *const c_char,
        pub(super) lp_directory: *const c_char,
        pub(super) n_show: i32,
        pub(super) lp_verb_w: *const u16,
        pub(super) lp_parameters_w: *const u16,
        pub(super) lp_directory_w: *const u16,
        pub(super) lp_title: *const c_char,
        pub(super) lp_title_w: *const u16,
        pub(super) pt_invoke_x: i32,
        pub(super) pt_invoke_y: i32,
    }

    #[repr(C)]
    pub(super) struct IShellExtInitVtbl {
        pub(super) query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        pub(super) add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(super) release: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(super) initialize: unsafe extern "system" fn(
            *mut c_void,
            *const c_void,
            *mut c_void,
            isize,
        ) -> i32,
    }

    #[repr(C)]
    pub(super) struct IShellItemVtbl {
        pub(super) query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        pub(super) add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(super) release: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(super) bind_to_handler: unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            *const Guid,
            *mut *mut c_void,
        ) -> i32,
        pub(super) unused: [unsafe extern "system" fn(); 4],
    }

    /// IShellFolder vtable up to GetUIObjectOf. `cidl = 0` gives the folder-background menu
    /// (View / Sort by / New / Paste / Refresh / Properties) instead of the folder item's menu.
    #[repr(C)]
    pub(super) struct IShellFolderVtbl {
        pub(super) query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        pub(super) add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(super) release: unsafe extern "system" fn(*mut c_void) -> u32,
        unused_parse_display_name: unsafe extern "system" fn(),
        unused_enum_objects: unsafe extern "system" fn(),
        pub(super) bind_to_object: unsafe extern "system" fn(
            *mut c_void,
            *const c_void,
            *mut c_void,
            *const Guid,
            *mut *mut c_void,
        ) -> i32,
        unused: [unsafe extern "system" fn(); 4],
        pub(super) get_ui_object_of: unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            u32,
            *const *mut c_void,
            *const Guid,
            *mut u32,
            *mut *mut c_void,
        ) -> i32,
    }

    #[repr(C)]
    pub(super) struct IShellItemArrayVtbl {
        pub(super) query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        pub(super) add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(super) release: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(super) bind_to_handler: unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            *const Guid,
            *mut *mut c_void,
        ) -> i32,
        pub(super) unused: [unsafe extern "system" fn(); 6],
    }

    #[repr(C)]
    pub(super) struct IContextMenuVtbl {
        pub(super) query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        pub(super) add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(super) release: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(super) query_context_menu:
            unsafe extern "system" fn(*mut c_void, isize, u32, u32, u32, u32) -> i32,
        pub(super) invoke_command: unsafe extern "system" fn(*mut c_void, *const CminvokeCommandInfo) -> i32,
        pub(super) get_command_string:
            unsafe extern "system" fn(*mut c_void, u32, u32, *mut u32, *mut u8, u32) -> i32,
    }

    #[repr(C)]
    pub(super) struct IContextMenu2Vtbl {
        pub(super) base: IContextMenuVtbl,
        pub(super) handle_menu_msg: unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> i32,
    }

    #[repr(C)]
    pub(super) struct IContextMenu3Vtbl {
        pub(super) base: IContextMenuVtbl,
        pub(super) handle_menu_msg: unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> i32,
        pub(super) handle_menu_msg2:
            unsafe extern "system" fn(*mut c_void, u32, usize, isize, *mut isize) -> i32,
    }

    #[link(name = "shell32")]
    extern "system" {
        pub(super) fn SHGetDesktopFolder(desktop: *mut *mut c_void) -> i32;
        pub(super) fn SHCreateItemFromParsingName(
            path: *const u16,
            bind_ctx: *mut c_void,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
        pub(super) fn SHParseDisplayName(
            name: *const u16,
            bind_ctx: *mut c_void,
            pidl: *mut *mut c_void,
            attributes_in: u32,
            attributes_out: *mut u32,
        ) -> i32;
        pub(super) fn SHCreateShellItemArrayFromIDLists(
            count: u32,
            pidls: *const *const c_void,
            array: *mut *mut c_void,
        ) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        pub(super) fn CoInitializeEx(reserved: *mut c_void, co_init: u32) -> i32;
        pub(super) fn CoUninitialize();
        pub(super) fn CoTaskMemFree(ptr: *mut c_void);
        pub(super) fn CoCreateInstance(
            class_id: *const Guid,
            outer: *mut c_void,
            context: u32,
            interface_id: *const Guid,
            object: *mut *mut c_void,
        ) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        pub(super) fn GetActiveWindow() -> *mut c_void;
        pub(super) fn GetForegroundWindow() -> *mut c_void;
        pub(super) fn IsWindow(hwnd: *mut c_void) -> i32;
        pub(super) fn CreatePopupMenu() -> isize;
        pub(super) fn DestroyMenu(menu: isize) -> i32;
        pub(super) fn GetMenuItemCount(menu: isize) -> i32;
        pub(super) fn GetMenuStringW(menu: isize, item: u32, text: *mut u16, max: i32, flags: u32) -> i32;
        pub(super) fn GetSubMenu(menu: isize, pos: i32) -> isize;
        pub(super) fn RemoveMenu(menu: isize, item: u32, flags: u32) -> i32;
        pub(super) fn AppendMenuW(menu: isize, flags: u32, id: usize, text: *const u16) -> i32;
        pub(super) fn TrackPopupMenuEx(
            menu: isize,
            flags: u32,
            x: i32,
            y: i32,
            hwnd: *mut c_void,
            params: *const c_void,
        ) -> i32;
        pub(super) fn GetClientRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        pub(super) fn ClientToScreen(hwnd: *mut c_void, point: *mut Point) -> i32;
    }

    pub(super) type SubclassProc = unsafe extern "system" fn(
        *mut c_void,
        u32,
        usize,
        isize,
        usize,
        usize,
    ) -> isize;

    #[link(name = "comctl32")]
    extern "system" {
        pub(super) fn SetWindowSubclass(
            hwnd: *mut c_void,
            proc: SubclassProc,
            id: usize,
            data: usize,
        ) -> i32;
        pub(super) fn RemoveWindowSubclass(hwnd: *mut c_void, proc: SubclassProc, id: usize) -> i32;
        pub(super) fn DefSubclassProc(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
    }
    pub(super) struct MenuContext {
        pub(super) cm2: *mut c_void,
        pub(super) cm3: *mut c_void,
        pub(super) new_cm2: *mut c_void,
        pub(super) new_cm3: *mut c_void,
        pub(super) new_popup: isize,
    }

    unsafe fn dispatch_menu_message(
        cm2: *mut c_void,
        cm3: *mut c_void,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> Option<isize> {
        if !cm3.is_null() {
            let vtbl = &**(cm3 as *const *const IContextMenu3Vtbl);
            let mut result: isize = 0;
            if (vtbl.handle_menu_msg2)(cm3, msg, wparam, lparam, &mut result) >= 0 {
                return Some(result);
            }
        } else if !cm2.is_null() {
            let vtbl = &**(cm2 as *const *const IContextMenu2Vtbl);
            if (vtbl.handle_menu_msg)(cm2, msg, wparam, lparam) >= 0 {
                return Some(0);
            }
        }
        None
    }

    pub(super) unsafe extern "system" fn subclass_proc(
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
            let new_popup = ctx.new_popup as usize;
            let is_new_popup = match msg {
                WM_INITMENUPOPUP => new_popup != 0 && wparam == new_popup,
                WM_MENUCHAR => new_popup != 0 && lparam as u32 as usize == new_popup,
                _ => false,
            };
            if msg == WM_INITMENUPOPUP {
                // The New submenu is expanded before tracking. All other submenus belong to the
                // main Shell menu object; forwarding them to New would leave them unpopulated.
                if is_new_popup {
                    return 0;
                }
                if let Some(result) =
                    dispatch_menu_message(ctx.cm2, ctx.cm3, msg, wparam, lparam)
                {
                    return result;
                }
            } else if is_new_popup {
                if let Some(result) =
                    dispatch_menu_message(ctx.new_cm2, ctx.new_cm3, msg, wparam, lparam)
                {
                    return result;
                }
                if let Some(result) =
                    dispatch_menu_message(ctx.cm2, ctx.cm3, msg, wparam, lparam)
                {
                    return result;
                }
            } else {
                if let Some(result) =
                    dispatch_menu_message(ctx.cm2, ctx.cm3, msg, wparam, lparam)
                {
                    return result;
                }
                if let Some(result) =
                    dispatch_menu_message(ctx.new_cm2, ctx.new_cm3, msg, wparam, lparam)
                {
                    return result;
                }
            }
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    pub(super) fn hresult_message(hr: i32) -> String {
        format!("HRESULT 0x{:08X}", hr as u32)
    }
    pub(super) fn free_pidls(pidls: &[*mut c_void]) {
        for pidl in pidls {
            unsafe { CoTaskMemFree(*pidl) };
        }
    }

    pub(super) unsafe fn release_com(ptr: *mut c_void) {
        if !ptr.is_null() {
            let vtbl = &**(ptr as *const *const IContextMenuVtbl);
            (vtbl.release)(ptr);
        }
    }

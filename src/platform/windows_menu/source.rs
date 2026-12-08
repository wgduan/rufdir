use super::abi::*;
use super::popup::run_popup_menu;
use super::MenuResult;
use crate::prelude::*;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use std::ffi::c_void;

    /// Show the native Windows context menu for a set of files/folders.
    /// A single path is equivalent to a single-item menu; for multiple paths an IShellItemArray is built so
    /// commands such as Cut / Copy / Delete act on the whole selection at once (like Explorer).
    pub fn show_multi(
        ctx: &egui::Context,
        paths: &[PathBuf],
        pos: egui::Pos2,
    ) -> Result<MenuResult, String> {
        show_multi_impl(ctx, paths, pos, false)
    }

    /// Folder-background fallback uses the folder item's menu, but keeps the Shell New submenu.
    pub fn show_multi_with_new(
        ctx: &egui::Context,
        paths: &[PathBuf],
        pos: egui::Pos2,
    ) -> Result<MenuResult, String> {
        show_multi_impl(ctx, paths, pos, true)
    }

    fn show_multi_impl(
        ctx: &egui::Context,
        paths: &[PathBuf],
        pos: egui::Pos2,
        include_new_menu: bool,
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
            return Err(crate::tr("Could not get the window handle").to_string());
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
        let add_new_menu = include_new_menu && paths.len() == 1 && paths[0].is_dir();
        let new_menu_folder = if add_new_menu {
            Some(paths[0].as_path())
        } else {
            None
        };
        let result = if paths.len() == 1 {
            show_one(
                ctx,
                &paths[0],
                pos,
                hwnd,
                rename_target.as_deref(),
                add_new_menu,
                new_menu_folder,
            )
        } else {
            show_array(ctx, paths, pos, hwnd, add_new_menu, new_menu_folder)
        };
        unsafe { CoUninitialize() };
        result
    }
    /// Folder-background menu for empty list space: View / Sort by / New / Paste / Refresh /
    /// Properties, obtained from the folder's IShellFolder with zero child items.
    pub fn show_folder_background(
        ctx: &egui::Context,
        path: &Path,
        pos: egui::Pos2,
    ) -> Result<MenuResult, String> {
        let active = unsafe { GetActiveWindow() };
        let foreground = unsafe { GetForegroundWindow() };
        let hwnd = if !foreground.is_null() && unsafe { IsWindow(foreground) } != 0 {
            foreground
        } else {
            active
        };
        if hwnd.is_null() {
            return Err(crate::tr("Could not get the window handle").to_string());
        }
        let com_hr = unsafe { CoInitializeEx(null_mut(), 0x02 | 0x04) };
        if com_hr < 0 {
            return Err(hresult_message(com_hr));
        }
        let result = show_folder_background_menu(ctx, path, pos, hwnd);
        unsafe { CoUninitialize() };
        result
    }

    fn show_folder_background_menu(
        ctx: &egui::Context,
        path: &Path,
        pos: egui::Pos2,
        hwnd: *mut c_void,
    ) -> Result<MenuResult, String> {
        let mut desktop: *mut c_void = null_mut();
        let hr = unsafe { SHGetDesktopFolder(&mut desktop) };
        if hr < 0 || desktop.is_null() {
            return Err(hresult_message(hr));
        }
        let desktop_vtbl = unsafe { &**(desktop as *const *const IShellFolderVtbl) };
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut pidl: *mut c_void = null_mut();
        let hr = unsafe { SHParseDisplayName(wide.as_ptr(), null_mut(), &mut pidl, 0, null_mut()) };
        if hr < 0 || pidl.is_null() {
            unsafe { (desktop_vtbl.release)(desktop) };
            return Err(hresult_message(hr));
        }
        let mut folder: *mut c_void = null_mut();
        let hr = unsafe {
            (desktop_vtbl.bind_to_object)(
                desktop,
                pidl,
                null_mut(),
                &IID_ISHELLFOLDER,
                &mut folder,
            )
        };
        unsafe { CoTaskMemFree(pidl) };
        if hr < 0 || folder.is_null() {
            unsafe { (desktop_vtbl.release)(desktop) };
            return Err(hresult_message(hr));
        }
        let folder_vtbl = unsafe { &**(folder as *const *const IShellFolderVtbl) };
        let mut cm: *mut c_void = null_mut();
        let mut reserved = 0u32;
        let hr = unsafe {
            (folder_vtbl.get_ui_object_of)(
                folder,
                hwnd,
                0,
                null(),
                &IID_ICONTEXTMENU,
                &mut reserved,
                &mut cm,
            )
        };
        if hr < 0 || cm.is_null() {
            unsafe {
                (folder_vtbl.release)(folder);
                (desktop_vtbl.release)(desktop);
            }
            return Err(hresult_message(hr));
        }
        let result = run_popup_menu(ctx, cm, pos, hwnd, None, true, Some(path));
        unsafe {
            (folder_vtbl.release)(folder);
            (desktop_vtbl.release)(desktop);
        }
        result
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn shell_new_menu_extension_is_available() {
            unsafe {
                assert!(CoInitializeEx(null_mut(), 0x02 | 0x04) >= 0);
                let mut cm: *mut c_void = null_mut();
                let hr = CoCreateInstance(
                    &CLSID_NEW_MENU,
                    null_mut(),
                    CLSCTX_INPROC_SERVER,
                    &IID_ICONTEXTMENU,
                    &mut cm,
                );
                assert!(hr >= 0, "New menu CLSID failed: {:x}", hr as u32);
                assert!(!cm.is_null());
                release_com(cm);
                CoUninitialize();
            }
        }

        #[test]
        fn shell_new_menu_expands_into_direct_items() {
            unsafe {
                assert!(CoInitializeEx(null_mut(), 0x02 | 0x04) >= 0);
                let mut cm: *mut c_void = null_mut();
                assert!(
                    CoCreateInstance(
                        &CLSID_NEW_MENU,
                        null_mut(),
                        CLSCTX_INPROC_SERVER,
                        &IID_ICONTEXTMENU,
                        &mut cm,
                    ) >= 0
                );
                let vtbl = &**(cm as *const *const IContextMenuVtbl);
                let mut ext: *mut c_void = null_mut();
                assert!((vtbl.query_interface)(cm, &IID_ISHELLEXTINIT, &mut ext) >= 0);
                let folder = std::env::temp_dir();
                let wide: Vec<u16> = folder
                    .as_os_str()
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let mut pidl: *mut c_void = null_mut();
                assert!(
                    SHParseDisplayName(wide.as_ptr(), null_mut(), &mut pidl, 0, null_mut()) >= 0
                );
                let ext_vtbl = &**(ext as *const *const IShellExtInitVtbl);
                assert!((ext_vtbl.initialize)(ext, pidl, null_mut(), 0) >= 0);
                CoTaskMemFree(pidl);
                release_com(ext);
                let menu = CreatePopupMenu();
                assert!(
                    (vtbl.query_context_menu)(cm, menu, 0, 0x4000, 0x7ffe, 0) >= 0
                );
                let submenu = GetSubMenu(menu, 0);
                assert_ne!(submenu, 0);
                let (cm2, cm3) = super::super::popup::init_new_menu(cm, submenu);
                release_com(cm3);
                release_com(cm2);
                let count = GetMenuItemCount(submenu);
                assert!(count >= 3, "expected template items, got {}", count);
                for index in 0..count {
                    assert_eq!(
                        GetSubMenu(submenu, index),
                        0,
                        "nested item at {}",
                        index
                    );
                }
                DestroyMenu(menu);
                release_com(cm);
                CoUninitialize();
            }
        }

        #[test]
        fn shell_new_menu_provides_items_after_initialization() {
            unsafe {
                assert!(CoInitializeEx(null_mut(), 0x02 | 0x04) >= 0);
                let mut cm: *mut c_void = null_mut();
                assert!(
                    CoCreateInstance(
                        &CLSID_NEW_MENU,
                        null_mut(),
                        CLSCTX_INPROC_SERVER,
                        &IID_ICONTEXTMENU,
                        &mut cm,
                    ) >= 0
                );
                let cm_vtbl = &**(cm as *const *const IContextMenuVtbl);
                let mut ext: *mut c_void = null_mut();
                assert!((cm_vtbl.query_interface)(cm, &IID_ISHELLEXTINIT, &mut ext) >= 0);
                let folder = std::env::temp_dir();
                let wide: Vec<u16> = folder
                    .as_os_str()
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let mut pidl: *mut c_void = null_mut();
                assert!(
                    SHParseDisplayName(wide.as_ptr(), null_mut(), &mut pidl, 0, null_mut()) >= 0
                );
                let ext_vtbl = &**(ext as *const *const IShellExtInitVtbl);
                assert!((ext_vtbl.initialize)(ext, pidl, null_mut(), 0) >= 0);
                CoTaskMemFree(pidl);
                release_com(ext);
                let menu = CreatePopupMenu();
                let hr = (cm_vtbl.query_context_menu)(cm, menu, 0, 1, 0x7fff, 0);
                assert!(
                    (hr as u32 & 0xffff) > 0,
                    "New menu has no items: {:x}",
                    hr as u32
                );
                DestroyMenu(menu);
                release_com(cm);
                CoUninitialize();
            }
        }
    }

    /// Multi-item menu: convert each path to an absolute PIDL, build an IShellItemArray and then get IContextMenu.
    fn show_array(
        ctx: &egui::Context,
        paths: &[PathBuf],
        pos: egui::Pos2,
        hwnd: *mut c_void,
        add_new_menu: bool,
        new_menu_folder: Option<&Path>,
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
        let result = run_popup_menu(ctx, cm, pos, hwnd, None, add_new_menu, new_menu_folder);
        unsafe { (array_vtbl.release)(array) };
        result
    }
    fn show_one(
        ctx: &egui::Context,
        path: &Path,
        pos: egui::Pos2,
        hwnd: *mut c_void,
        rename_target: Option<&Path>,
        add_new_menu: bool,
        new_menu_folder: Option<&Path>,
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

        let result = run_popup_menu(
            ctx,
            cm,
            pos,
            hwnd,
            rename_target,
            add_new_menu,
            new_menu_folder,
        );
        unsafe { (shell_vtbl.release)(shell_item) };
        result
    }

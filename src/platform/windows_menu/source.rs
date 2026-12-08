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
        let result = if paths.len() == 1 {
            show_one(ctx, &paths[0], pos, hwnd, rename_target.as_deref())
        } else {
            show_array(ctx, paths, pos, hwnd)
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
        let result = run_popup_menu(ctx, cm, pos, hwnd, None);
        unsafe {
            (folder_vtbl.release)(folder);
            (desktop_vtbl.release)(desktop);
        }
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

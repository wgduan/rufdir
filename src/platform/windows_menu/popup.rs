use super::abi::*;
use super::MenuResult;
use crate::prelude::*;
use std::ffi::c_char;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::null;

use std::ffi::c_void;
use std::ptr::null_mut;

    unsafe fn menu_label(menu: isize, position: i32) -> String {
        let mut text = [0u16; 256];
        let len = GetMenuStringW(
            menu,
            position as u32,
            text.as_mut_ptr(),
            text.len() as i32,
            MF_BYPOSITION,
        );
        let label: String = String::from_utf16_lossy(&text[..len.max(0) as usize])
            .chars()
            .filter(|c| *c != '&')
            .collect();
        label.trim().to_string()
    }

    unsafe fn remove_duplicate_new_submenu(menu: isize, keep: isize) {
        let total = GetMenuItemCount(menu);
        let label = (0..total)
            .find(|&index| GetSubMenu(menu, index) == keep)
            .map(|index| menu_label(menu, index));
        let Some(label) = label else {
            return;
        };
        if label.is_empty() {
            return;
        }
        let mut index = 0;
        while index < GetMenuItemCount(menu) {
            let submenu = GetSubMenu(menu, index);
            let duplicate = menu_label(menu, index).eq_ignore_ascii_case(&label);
            if submenu != 0 && submenu != keep && duplicate {
                RemoveMenu(menu, index as u32, MF_BYPOSITION);
            } else {
                index += 1;
            }
        }
    }

    pub(super) unsafe fn init_new_menu(
        cm_new: *mut c_void,
        popup: isize,
    ) -> (*mut c_void, *mut c_void) {
        let vtbl = &**(cm_new as *const *const IContextMenuVtbl);
        let mut cm2: *mut c_void = null_mut();
        let mut cm3: *mut c_void = null_mut();
        if (vtbl.query_interface)(cm_new, &IID_ICONTEXTMENU2, &mut cm2) < 0 {
            cm2 = null_mut();
        }
        if (vtbl.query_interface)(cm_new, &IID_ICONTEXTMENU3, &mut cm3) < 0 {
            cm3 = null_mut();
        }
        if !cm3.is_null() {
            let vtbl3 = &**(cm3 as *const *const IContextMenu3Vtbl);
            let mut result: isize = 0;
            (vtbl3.handle_menu_msg2)(cm3, WM_INITMENUPOPUP, popup as usize, 0, &mut result);
        } else if !cm2.is_null() {
            let vtbl2 = &**(cm2 as *const *const IContextMenu2Vtbl);
            (vtbl2.handle_menu_msg)(cm2, WM_INITMENUPOPUP, popup as usize, 0);
        }
        (cm2, cm3)
    }

    /// Show the popup menu and execute the chosen command. Ownership of cm is transferred here and released here.
    pub(super) fn run_popup_menu(
        ctx: &egui::Context,
        cm: *mut c_void,
        pos: egui::Pos2,
        hwnd: *mut c_void,
        rename_target: Option<&Path>,
        add_new_menu: bool,
        new_menu_folder: Option<&Path>,
    ) -> Result<MenuResult, String> {
        const MAIN_FIRST: u32 = 1;
        const MAIN_LAST: u32 = 0x3fff;
        const NEW_FIRST: u32 = 0x4000;
        const NEW_LAST: u32 = 0x7ffe;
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
            return Err(crate::tr("Could not create the menu").to_string());
        }

        let hr = unsafe {
            (cm_vtbl.query_context_menu)(cm, menu, 0, MAIN_FIRST, MAIN_LAST, 0)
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

        let position = unsafe { GetMenuItemCount(menu) }.max(0) as u32;
        // Append the Shell's own "New" submenu (New folder and file templates) for folder
        // background menus only. It is initialized here so its child items are the real Shell
        // entries instead of a second nested "New" placeholder.
        let mut cm_new: *mut c_void = null_mut();
        let mut new_cm2: *mut c_void = null_mut();
        let mut new_cm3: *mut c_void = null_mut();
        let mut new_popup: isize = 0;
        let mut new_first = 0u32;
        let mut new_count = 0u32;
        if add_new_menu {
            let hr = unsafe {
                CoCreateInstance(
                    &CLSID_NEW_MENU,
                    null_mut(),
                    CLSCTX_INPROC_SERVER,
                    &IID_ICONTEXTMENU,
                    &mut cm_new,
                )
            };
            if hr >= 0 && !cm_new.is_null() {
                let new_vtbl = unsafe { &**(cm_new as *const *const IContextMenuVtbl) };
                // The Shell extension needs the target folder via IShellExtInit, otherwise the
                // items it creates would land in the wrong directory.
                if let Some(folder) = new_menu_folder {
                    let mut ext: *mut c_void = null_mut();
                    let qi = unsafe {
                        (new_vtbl.query_interface)(cm_new, &IID_ISHELLEXTINIT, &mut ext)
                    };
                    if qi >= 0 && !ext.is_null() {
                        let wide: Vec<u16> = folder
                            .as_os_str()
                            .encode_wide()
                            .chain(std::iter::once(0))
                            .collect();
                        let mut pidl: *mut c_void = null_mut();
                        let hr = unsafe {
                            SHParseDisplayName(
                                wide.as_ptr(),
                                null_mut(),
                                &mut pidl,
                                0,
                                null_mut(),
                            )
                        };
                        if hr >= 0 && !pidl.is_null() {
                            let ext_vtbl =
                                unsafe { &**(ext as *const *const IShellExtInitVtbl) };
                            unsafe {
                                (ext_vtbl.initialize)(ext, pidl, null_mut(), 0);
                                CoTaskMemFree(pidl);
                            }
                        }
                        unsafe { release_com(ext) };
                    }
                }
                let hr = unsafe {
                    (new_vtbl.query_context_menu)(cm_new, menu, position, NEW_FIRST, NEW_LAST, 0)
                };
                if hr >= 0 {
                    new_first = NEW_FIRST;
                    new_count = (hr as u32) & 0xffff;
                    new_popup = unsafe { GetSubMenu(menu, position as i32) };
                    if new_popup != 0 {
                        unsafe {
                            remove_duplicate_new_submenu(menu, new_popup);
                            let (cm2, cm3) = init_new_menu(cm_new, new_popup);
                            new_cm2 = cm2;
                            new_cm3 = cm3;
                        }
                    }
                } else {
                    unsafe { release_com(cm_new) };
                    cm_new = null_mut();
                }
            } else if !cm_new.is_null() {
                unsafe { release_com(cm_new) };
                cm_new = null_mut();
            }
        }

        // Shell's IContextMenu obtained from a shell item does not expose a working Rename verb:
        // the verb needs a shell view site to start its in-place edit. Append our own item instead,
        // and handle it in-app (see `MenuResult::Rename`). Only for a single file/folder, never drives.
        if rename_target.is_some() {
            let label = crate::tr("Rename");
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

        let menu_ctx = MenuContext {
            cm2,
            cm3,
            new_cm2,
            new_cm3,
            new_popup,
        };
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
            let command = command as u32;
            let (active_cm, active_vtbl, cmd) =
                if new_first != 0 && command >= new_first && command < new_first + new_count {
                    let vtbl = unsafe { &**(cm_new as *const *const IContextMenuVtbl) };
                    (cm_new, vtbl, command - new_first)
                } else {
                    (cm, cm_vtbl, command - MAIN_FIRST)
                };
            // Get the Unicode verb for the chosen menu item (e.g. open / delete / rename / properties).
            // This Shell implementation does not accept integer or ANSI verbs; CMINVOKECOMMANDINFOEX with a Unicode verb is required.
            let mut verb_buf_w = [0u16; 128];
            let mut reserved: u32 = 0;
            let gcs_w_hr = unsafe {
                (active_vtbl.get_command_string)(
                    active_cm,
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
                    (active_vtbl.invoke_command)(
                        active_cm,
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
            release_com(menu_ctx.new_cm3);
            release_com(menu_ctx.new_cm2);
            release_com(cm);
            if !cm_new.is_null() {
                release_com(cm_new);
            }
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

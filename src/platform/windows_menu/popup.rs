use super::abi::*;
use super::MenuResult;
use crate::prelude::*;
use std::ffi::c_char;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::ptr::null;

use std::ffi::c_void;
use std::ptr::null_mut;

    /// Show the popup menu and execute the chosen command. Ownership of cm is transferred here and released here.
    pub(super) fn run_popup_menu(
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
            return Err(crate::tr("Could not create the menu").to_string());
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

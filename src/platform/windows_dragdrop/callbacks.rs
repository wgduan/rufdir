use super::abi::*;
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

    unsafe extern "system" fn data_query_interface(
        this: *mut c_void,
        iid: *const Guid,
        out: *mut *mut c_void,
    ) -> i32 {
        if iid.is_null() || out.is_null() {
            return E_INVALIDARG;
        }
        *out = std::ptr::null_mut();
        let iid = &*iid;
        if *iid == IID_IUNKNOWN || *iid == IID_IDATA_OBJECT {
            *out = this;
            S_OK
        } else {
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn source_query_interface(
        this: *mut c_void,
        iid: *const Guid,
        out: *mut *mut c_void,
    ) -> i32 {
        if iid.is_null() || out.is_null() {
            return E_INVALIDARG;
        }
        *out = std::ptr::null_mut();
        let iid = &*iid;
        if *iid == IID_IUNKNOWN || *iid == IID_IDROP_SOURCE {
            *out = this;
            S_OK
        } else if *iid == IID_IDROP_SOURCE_NOTIFY {
            let source = &*(this as *const DropSource);
            *out = source.notifier as *mut c_void;
            S_OK
        } else {
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn notify_query_interface(
        this: *mut c_void,
        iid: *const Guid,
        out: *mut *mut c_void,
    ) -> i32 {
        if iid.is_null() || out.is_null() {
            return E_INVALIDARG;
        }
        *out = std::ptr::null_mut();
        let iid = &*iid;
        if *iid == IID_IUNKNOWN || *iid == IID_IDROP_SOURCE_NOTIFY {
            *out = this;
            S_OK
        } else {
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn notify_drag_enter(_this: *mut c_void, _hwnd: *mut c_void) -> i32 {
        S_OK
    }

    unsafe extern "system" fn notify_drag_leave(_this: *mut c_void, _hwnd: *mut c_void) -> i32 {
        S_OK
    }

    unsafe extern "system" fn enum_query_interface(
        this: *mut c_void,
        iid: *const Guid,
        out: *mut *mut c_void,
    ) -> i32 {
        if iid.is_null() || out.is_null() {
            return E_INVALIDARG;
        }
        *out = std::ptr::null_mut();
        let iid = &*iid;
        if *iid == IID_IUNKNOWN || *iid == IID_IENUM_FORMATETC {
            *out = this;
            S_OK
        } else {
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn unknown_add_ref(_this: *mut c_void) -> u32 {
        1
    }

    unsafe extern "system" fn unknown_release(_this: *mut c_void) -> u32 {
        1
    }

    fn fill_hglobal(medium: *mut StgMedium, handle: *mut c_void) -> i32 {
        unsafe {
            (*medium).tymed = TYMED_HGLOBAL;
            (*medium).h_global = handle;
            (*medium).p_unk_for_release = std::ptr::null_mut();
        }
        S_OK
    }

    /// Build a `DROPFILES` HGLOBAL: header + UTF-16 paths, each NUL terminated, plus a final NUL.
    fn build_hdrop(paths: &[PathBuf]) -> Option<*mut c_void> {
        let mut wide: Vec<u16> = Vec::new();
        for path in paths {
            wide.extend(path.as_os_str().encode_wide());
            wide.push(0);
        }
        wide.push(0);
        let header = std::mem::size_of::<DropFiles>();
        let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, header + wide.len() * 2) };
        if handle.is_null() {
            return None;
        }
        unsafe {
            let bytes = GlobalLock(handle) as *mut u8;
            if bytes.is_null() {
                return None;
            }
            let drop_files = bytes as *mut DropFiles;
            *drop_files = DropFiles {
                p_files: header as u32,
                x: 0,
                y: 0,
                f_nc: 0,
                f_wide: 1,
            };
            std::ptr::copy_nonoverlapping(
                wide.as_ptr(),
                bytes.add(header) as *mut u16,
                wide.len(),
            );
            GlobalUnlock(handle);
        }
        Some(handle)
    }

    unsafe extern "system" fn data_get_data(
        this: *mut c_void,
        format: *const FormatEtc,
        medium: *mut StgMedium,
    ) -> i32 {
        let format = &*format;
        let object = &*(this as *const DataObject);
        if format.cf_format == CF_HDROP && format.tymed & TYMED_HGLOBAL != 0 {
            return match build_hdrop(&object.paths) {
                Some(handle) => fill_hglobal(medium, handle),
                None => E_OUTOFMEMORY,
            };
        }
        if format.cf_format == preferred_effect_format() && format.tymed & TYMED_HGLOBAL != 0 {
            let handle = GlobalAlloc(GMEM_MOVEABLE, 4);
            if handle.is_null() {
                return E_OUTOFMEMORY;
            }
            unsafe {
                let value = GlobalLock(handle) as *mut u32;
                *value = object.preferred_effect.load(Ordering::Relaxed);
                GlobalUnlock(handle);
            }
            return fill_hglobal(medium, handle);
        }
        DV_E_FORMATETC
    }

    unsafe extern "system" fn data_get_data_here(
        _this: *mut c_void,
        _format: *const FormatEtc,
        _medium: *mut StgMedium,
    ) -> i32 {
        E_NOTIMPL
    }

    unsafe extern "system" fn data_query_get_data(this: *mut c_void, format: *const FormatEtc) -> i32 {
        let format = &*format;
        let object = &*(this as *const DataObject);
        if format.tymed & TYMED_HGLOBAL != 0
            && (format.cf_format == CF_HDROP
                || (format.cf_format == preferred_effect_format()
                    && object.preferred_effect.load(Ordering::Relaxed) != DROPEFFECT_NONE))
        {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    unsafe extern "system" fn data_get_canonical(
        _this: *mut c_void,
        _format: *const FormatEtc,
        canonical: *mut FormatEtc,
    ) -> i32 {
        if !canonical.is_null() {
            (*canonical).ptd = std::ptr::null_mut();
        }
        E_NOTIMPL
    }

    unsafe extern "system" fn data_set_data(
        this: *mut c_void,
        format: *const FormatEtc,
        medium: *mut StgMedium,
        release: i32,
    ) -> i32 {
        let format = &*format;
        if format.cf_format == preferred_effect_format() && format.tymed & TYMED_HGLOBAL != 0 {
            let object = &*(this as *const DataObject);
            let value = GlobalLock((*medium).h_global) as *const u32;
            object.preferred_effect.store(*value, Ordering::Relaxed);
            GlobalUnlock((*medium).h_global);
            if release != 0 {
                // Explorer owns the medium after SetData; nothing else to free here.
            }
            return S_OK;
        }
        E_NOTIMPL
    }

    unsafe extern "system" fn enum_next(
        this: *mut c_void,
        count: u32,
        formats: *mut FormatEtc,
        fetched: *mut u32,
    ) -> i32 {
        let enumerator = &mut *(this as *mut EnumFormatEtc);
        let available = [CF_HDROP, preferred_effect_format()];
        let mut written = 0u32;
        while written < count && enumerator.index < available.len() as u32 {
            let entry = &mut *formats.add(written as usize);
            entry.cf_format = available[enumerator.index as usize];
            entry.ptd = std::ptr::null_mut();
            entry.dw_aspect = DVASPECT_CONTENT;
            entry.lindex = -1;
            entry.tymed = TYMED_HGLOBAL;
            enumerator.index += 1;
            written += 1;
        }
        if !fetched.is_null() {
            *fetched = written;
        }
        if written == count { S_OK } else { S_FALSE }
    }

    unsafe extern "system" fn enum_skip(this: *mut c_void, count: u32) -> i32 {
        let enumerator = &mut *(this as *mut EnumFormatEtc);
        enumerator.index = enumerator.index.saturating_add(count).min(2);
        S_OK
    }

    unsafe extern "system" fn enum_reset(this: *mut c_void) -> i32 {
        let enumerator = &mut *(this as *mut EnumFormatEtc);
        enumerator.index = 0;
        S_OK
    }

    unsafe extern "system" fn enum_clone(_this: *mut c_void, out: *mut *mut c_void) -> i32 {
        if out.is_null() {
            return E_INVALIDARG;
        }
        *out = std::ptr::null_mut();
        E_NOTIMPL
    }

    unsafe extern "system" fn data_enum_format_etc(
        _this: *mut c_void,
        direction: u32,
        out: *mut *mut c_void,
    ) -> i32 {
        if out.is_null() || direction != 1 {
            return E_INVALIDARG;
        }
        let enumerator = Box::new(EnumFormatEtc {
            vtbl: &ENUM_VTBL,
            index: 0,
        });
        *out = Box::into_raw(enumerator) as *mut c_void;
        S_OK
    }

    unsafe extern "system" fn source_query_continue_drag(
        _this: *mut c_void,
        escape_pressed: i32,
        key_state: u32,
    ) -> i32 {
        // GET_KEY_STATE is thread-local in some cases; OLE pumps messages itself so key_state
        // normally reflects the mouse. Fall back to the global async state for reliability.
        let button_down = key_state & MK_LBUTTON != 0 || crate::windows_api::mouse_left_down();
        if escape_pressed != 0 {
            DRAGDROP_S_CANCEL
        } else if !button_down {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    unsafe extern "system" fn source_give_feedback(_this: *mut c_void, _effect: u32) -> i32 {
        DRAGDROP_S_USEDEFAULTCURSORS
    }

    pub(crate) static DATA_VTBL: IDataObjectVtbl = IDataObjectVtbl {
        query_interface: data_query_interface,
        add_ref: unknown_add_ref,
        release: unknown_release,
        get_data: data_get_data,
        get_data_here: data_get_data_here,
        query_get_data: data_query_get_data,
        get_canonical: data_get_canonical,
        set_data: data_set_data,
        enum_format_etc: data_enum_format_etc,
        d_advise: unsupported_advise,
        d_unadvise: unsupported_unadvise,
        enum_d_advise: unsupported_enum_advise,
    };

    pub(crate) static SOURCE_VTBL: IDropSourceVtbl = IDropSourceVtbl {
        query_interface: source_query_interface,
        add_ref: unknown_add_ref,
        release: unknown_release,
        query_continue_drag: source_query_continue_drag,
        give_feedback: source_give_feedback,
    };

    pub(crate) static NOTIFY_VTBL: IDropSourceNotifyVtbl = IDropSourceNotifyVtbl {
        query_interface: notify_query_interface,
        add_ref: unknown_add_ref,
        release: unknown_release,
        drag_enter: notify_drag_enter,
        drag_leave: notify_drag_leave,
    };

    pub(crate) static ENUM_VTBL: IEnumFormatEtcVtbl = IEnumFormatEtcVtbl {
        query_interface: enum_query_interface,
        add_ref: unknown_add_ref,
        release: unknown_release,
        next: enum_next,
        skip: enum_skip,
        reset: enum_reset,
        clone: enum_clone,
    };

    unsafe extern "system" fn unsupported_advise(
        _this: *mut c_void,
        _format: *const FormatEtc,
        _advise: u32,
        _sink: *mut c_void,
        _connection: *mut u32,
    ) -> i32 {
        E_NOTIMPL
    }

    unsafe extern "system" fn unsupported_unadvise(_this: *mut c_void, _connection: u32) -> i32 {
        E_NOTIMPL
    }

    unsafe extern "system" fn unsupported_enum_advise(_this: *mut c_void, _out: *mut *mut c_void) -> i32 {
        E_NOTIMPL
    }

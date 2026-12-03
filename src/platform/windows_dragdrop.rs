//! Native Windows OLE drag-and-drop: drag files out of Rufdir into Explorer / the desktop.
//!
//! egui's pointer drag only works inside the app window. To hand a drag over to the system we
//! implement the smallest possible OLE drag source (an `IDataObject` with `CF_HDROP` plus an
//! `IDropSource`) and run `DoDragDrop` on its own STA worker thread, so the UI keeps repainting.
//! The source paths are deleted only when the drop reports `DROPEFFECT_MOVE`.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc::{self, Receiver};

    const S_OK: i32 = 0;
    const S_FALSE: i32 = 1;
    const E_NOINTERFACE: i32 = 0x8000_4002u32 as i32;
    const E_NOTIMPL: i32 = 0x8000_4001u32 as i32;
    const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
    const E_OUTOFMEMORY: i32 = 0x8007_000Eu32 as i32;
    const DV_E_FORMATETC: i32 = 0x8004_0064u32 as i32;

    const CF_HDROP: u16 = 15;
    const DVASPECT_CONTENT: u32 = 1;
    const TYMED_HGLOBAL: u32 = 1;
    const GMEM_MOVEABLE: u32 = 0x0002;

    pub(crate) const DROPEFFECT_NONE: u32 = 0;
    const DROPEFFECT_COPY: u32 = 1;
    pub(crate) const DROPEFFECT_MOVE: u32 = 2;

    const DRAGDROP_S_DROP: i32 = 0x0004_0100;
    const DRAGDROP_S_CANCEL: i32 = 0x0004_0101;
    const DRAGDROP_S_USEDEFAULTCURSORS: i32 = 0x0004_0102;

    const MK_LBUTTON: u32 = 0x0001;

    #[repr(C)]
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const fn guid(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Guid {
        Guid {
            data1,
            data2,
            data3,
            data4,
        }
    }

    const IID_IUNKNOWN: Guid = guid(0, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    const IID_IDATA_OBJECT: Guid = guid(0x0000_0150, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    const IID_IDROP_SOURCE: Guid = guid(0x0000_0121, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    const IID_IDROP_SOURCE_NOTIFY: Guid = guid(0x0000_012B, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    const IID_IENUM_FORMATETC: Guid = guid(0x0000_0103, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);

    #[repr(C)]
    struct FormatEtc {
        cf_format: u16,
        ptd: *mut c_void,
        dw_aspect: u32,
        lindex: i32,
        tymed: u32,
    }

    #[repr(C)]
    struct StgMedium {
        tymed: u32,
        _padding: u32,
        h_global: *mut c_void,
        p_unk_for_release: *mut c_void,
    }

    #[repr(C)]
    struct DropFiles {
        p_files: u32,
        x: i32,
        y: i32,
        f_nc: i32,
        f_wide: i32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalLock(handle: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(handle: *mut c_void) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClipboardFormatW(name: *const u16) -> u32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn OleInitialize(reserved: *mut c_void) -> i32;
        fn OleUninitialize();
        fn OleSetClipboard(data: *mut c_void) -> i32;
        fn OleGetClipboard(out: *mut *mut c_void) -> i32;
        fn OleFlushClipboard() -> i32;
        fn DoDragDrop(
            data_object: *mut c_void,
            drop_source: *mut c_void,
            allowed_effects: u32,
            effect: *mut u32,
        ) -> i32;
    }

    static PREFERRED_EFFECT_FORMAT: std::sync::OnceLock<u16> = std::sync::OnceLock::new();

    fn preferred_effect_format() -> u16 {
        *PREFERRED_EFFECT_FORMAT.get_or_init(|| {
            let name: Vec<u16> = "Preferred DropEffect".encode_utf16().chain(Some(0)).collect();
            unsafe { RegisterClipboardFormatW(name.as_ptr()) as u16 }
        })
    }

    /// Outcome of one native drag, sent back to the UI thread.
    pub(crate) struct NativeDragOutcome {
        pub(crate) paths: Vec<PathBuf>,
        pub(crate) effect: u32,
        pub(crate) error: Option<String>,
    }

    #[repr(C)]
    struct DataObject {
        vtbl: *const IDataObjectVtbl,
        paths: Vec<PathBuf>,
        preferred_effect: AtomicU32,
    }

    #[repr(C)]
    struct DropSource {
        vtbl: *const IDropSourceVtbl,
        notifier: *mut DropSourceNotify,
    }

    #[repr(C)]
    struct DropSourceNotify {
        vtbl: *const IDropSourceNotifyVtbl,
    }

    #[repr(C)]
    struct EnumFormatEtc {
        vtbl: *const IEnumFormatEtcVtbl,
        index: u32,
    }

    #[repr(C)]
    struct IDataObjectVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut StgMedium) -> i32,
        get_data_here: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut StgMedium) -> i32,
        query_get_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc) -> i32,
        get_canonical: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut FormatEtc) -> i32,
        set_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut StgMedium, i32) -> i32,
        enum_format_etc: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32,
        d_advise: unsafe extern "system" fn(*mut c_void, *const FormatEtc, u32, *mut c_void, *mut u32) -> i32,
        d_unadvise: unsafe extern "system" fn(*mut c_void, u32) -> i32,
        enum_d_advise: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32,
    }

    #[repr(C)]
    struct IDropSourceVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        query_continue_drag: unsafe extern "system" fn(*mut c_void, i32, u32) -> i32,
        give_feedback: unsafe extern "system" fn(*mut c_void, u32) -> i32,
    }

    #[repr(C)]
    struct IDropSourceNotifyVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        drag_enter: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32,
        drag_leave: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32,
    }

    #[repr(C)]
    struct IEnumFormatEtcVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        next: unsafe extern "system" fn(*mut c_void, u32, *mut FormatEtc, *mut u32) -> i32,
        skip: unsafe extern "system" fn(*mut c_void, u32) -> i32,
        reset: unsafe extern "system" fn(*mut c_void) -> i32,
        clone: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32,
    }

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

    static DATA_VTBL: IDataObjectVtbl = IDataObjectVtbl {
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

    static SOURCE_VTBL: IDropSourceVtbl = IDropSourceVtbl {
        query_interface: source_query_interface,
        add_ref: unknown_add_ref,
        release: unknown_release,
        query_continue_drag: source_query_continue_drag,
        give_feedback: source_give_feedback,
    };

    static NOTIFY_VTBL: IDropSourceNotifyVtbl = IDropSourceNotifyVtbl {
        query_interface: notify_query_interface,
        add_ref: unknown_add_ref,
        release: unknown_release,
        drag_enter: notify_drag_enter,
        drag_leave: notify_drag_leave,
    };

    static ENUM_VTBL: IEnumFormatEtcVtbl = IEnumFormatEtcVtbl {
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

    unsafe fn run_drag(paths: &[PathBuf]) -> NativeDragOutcome {
        let initialized = OleInitialize(std::ptr::null_mut());
        if initialized < 0 {
            return NativeDragOutcome {
                paths: paths.to_vec(),
                effect: DROPEFFECT_NONE,
                error: Some(format!("OleInitialize failed (0x{:08X})", initialized as u32)),
            };
        }
        let mut data = DataObject {
            vtbl: &DATA_VTBL,
            paths: paths.to_vec(),
            preferred_effect: AtomicU32::new(DROPEFFECT_COPY),
        };
        // A stack-allocated COM object cannot be marshaled to Explorer's process. Publish it
        // through the OLE clipboard: OLE wraps it in a system-provided, marshalable IDataObject
        // that we take back for DoDragDrop. This is the standard trick for hand-written sources.
        let data_for_drag: *mut c_void = if OleSetClipboard(&mut data as *mut DataObject as *mut c_void) >= 0 {
            let mut wrapped: *mut c_void = std::ptr::null_mut();
            if OleGetClipboard(&mut wrapped) >= 0 && !wrapped.is_null() {
                wrapped
            } else {
                &mut data as *mut DataObject as *mut c_void
            }
        } else {
            &mut data as *mut DataObject as *mut c_void
        };
        let mut notifier = DropSourceNotify {
            vtbl: &NOTIFY_VTBL,
        };
        let mut source = DropSource {
            vtbl: &SOURCE_VTBL,
            notifier: &mut notifier as *mut DropSourceNotify,
        };
        let mut effect = DROPEFFECT_NONE;
        let result = DoDragDrop(
            data_for_drag,
            &mut source as *mut DropSource as *mut c_void,
            DROPEFFECT_COPY | DROPEFFECT_MOVE,
            &mut effect,
        );
        // Hand clipboard ownership to the system so the wrapper stays valid until the drop target
        // has consumed it, and the clipboard still holds the file list after a Copy drag.
        OleFlushClipboard();
        OleUninitialize();
        NativeDragOutcome {
            paths: paths.to_vec(),
            effect: if result == DRAGDROP_S_DROP || result == S_OK {
                effect
            } else {
                DROPEFFECT_NONE
            },
            error: if result < 0 {
                Some(format!("DoDragDrop failed (0x{:08X})", result as u32))
            } else {
                None
            },
        }
    }

    /// Start a native drag on the UI thread. `DoDragDrop` pumps messages and needs the mouse input
    /// queue of the thread that owns the window; running it on a worker thread makes
    /// `QueryContinueDrag` see an empty key state so the drag ends before Explorer can accept it.
    /// The returned channel receives exactly one result (available on the next UI frame).
    pub(crate) fn start_native_drag(paths: Vec<PathBuf>) -> Receiver<NativeDragOutcome> {
        let (tx, rx) = mpsc::channel();
        if !crate::windows_api::mouse_left_down() {
            let _ = tx.send(NativeDragOutcome {
                paths,
                effect: DROPEFFECT_NONE,
                error: None,
            });
            return rx;
        }
        let outcome = unsafe { run_drag(&paths) };
        let _ = tx.send(outcome);
        rx
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::PathBuf;
    use std::sync::mpsc::{self, Receiver};

    pub(crate) const DROPEFFECT_NONE: u32 = 0;
    pub(crate) const DROPEFFECT_MOVE: u32 = 2;

    pub(crate) struct NativeDragOutcome {
        pub(crate) paths: Vec<PathBuf>,
        pub(crate) effect: u32,
        pub(crate) error: Option<String>,
    }

    pub(crate) fn start_native_drag(paths: Vec<PathBuf>) -> Receiver<NativeDragOutcome> {
        let (tx, rx) = mpsc::channel();
        let _ = tx.send(NativeDragOutcome {
            paths,
            effect: 0,
            error: Some("Native drag-and-drop is Windows only".to_string()),
        });
        rx
    }
}

pub(crate) use imp::*;

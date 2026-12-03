use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::AtomicU32;

    pub(crate) const S_OK: i32 = 0;
    pub(crate) const S_FALSE: i32 = 1;
    pub(crate) const E_NOINTERFACE: i32 = 0x8000_4002u32 as i32;
    pub(crate) const E_NOTIMPL: i32 = 0x8000_4001u32 as i32;
    pub(crate) const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
    pub(crate) const E_OUTOFMEMORY: i32 = 0x8007_000Eu32 as i32;
    pub(crate) const DV_E_FORMATETC: i32 = 0x8004_0064u32 as i32;

    pub(crate) const CF_HDROP: u16 = 15;
    pub(crate) const DVASPECT_CONTENT: u32 = 1;
    pub(crate) const TYMED_HGLOBAL: u32 = 1;
    pub(crate) const GMEM_MOVEABLE: u32 = 0x0002;

    pub(crate) const DROPEFFECT_NONE: u32 = 0;
    pub(crate) const DROPEFFECT_COPY: u32 = 1;
    pub(crate) const DROPEFFECT_MOVE: u32 = 2;

    pub(crate) const DRAGDROP_S_DROP: i32 = 0x0004_0100;
    pub(crate) const DRAGDROP_S_CANCEL: i32 = 0x0004_0101;
    pub(crate) const DRAGDROP_S_USEDEFAULTCURSORS: i32 = 0x0004_0102;

    pub(crate) const MK_LBUTTON: u32 = 0x0001;

    #[repr(C)]
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(crate) struct Guid {
        pub(crate) data1: u32,
        pub(crate) data2: u16,
        pub(crate) data3: u16,
        pub(crate) data4: [u8; 8],
    }

    pub(crate) const fn guid(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Guid {
        Guid {
            data1,
            data2,
            data3,
            data4,
        }
    }

    pub(crate) const IID_IUNKNOWN: Guid = guid(0, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    pub(crate) const IID_IDATA_OBJECT: Guid = guid(0x0000_0150, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    pub(crate) const IID_IDROP_SOURCE: Guid = guid(0x0000_0121, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    pub(crate) const IID_IDROP_SOURCE_NOTIFY: Guid = guid(0x0000_012B, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    pub(crate) const IID_IENUM_FORMATETC: Guid = guid(0x0000_0103, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);

    #[repr(C)]
    pub(crate) struct FormatEtc {
        pub(crate) cf_format: u16,
        pub(crate) ptd: *mut c_void,
        pub(crate) dw_aspect: u32,
        pub(crate) lindex: i32,
        pub(crate) tymed: u32,
    }

    #[repr(C)]
    pub(crate) struct StgMedium {
        pub(crate) tymed: u32,
        pub(crate) _padding: u32,
        pub(crate) h_global: *mut c_void,
        pub(crate) p_unk_for_release: *mut c_void,
    }

    #[repr(C)]
    pub(crate) struct DropFiles {
        pub(crate) p_files: u32,
        pub(crate) x: i32,
        pub(crate) y: i32,
        pub(crate) f_nc: i32,
        pub(crate) f_wide: i32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        pub(crate) fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        pub(crate) fn GlobalLock(handle: *mut c_void) -> *mut c_void;
        pub(crate) fn GlobalUnlock(handle: *mut c_void) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        pub(crate) fn RegisterClipboardFormatW(name: *const u16) -> u32;
    }

    #[link(name = "ole32")]
    extern "system" {
        pub(crate) fn OleInitialize(reserved: *mut c_void) -> i32;
        pub(crate) fn OleUninitialize();
        pub(crate) fn OleSetClipboard(data: *mut c_void) -> i32;
        pub(crate) fn OleGetClipboard(out: *mut *mut c_void) -> i32;
        pub(crate) fn OleFlushClipboard() -> i32;
        pub(crate) fn DoDragDrop(
            data_object: *mut c_void,
            drop_source: *mut c_void,
            allowed_effects: u32,
            effect: *mut u32,
        ) -> i32;
    }

    pub(crate) static PREFERRED_EFFECT_FORMAT: std::sync::OnceLock<u16> = std::sync::OnceLock::new();

    pub(crate) fn preferred_effect_format() -> u16 {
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
    pub(crate) struct DataObject {
        pub(crate) vtbl: *const IDataObjectVtbl,
        pub(crate) paths: Vec<PathBuf>,
        pub(crate) preferred_effect: AtomicU32,
    }

    #[repr(C)]
    pub(crate) struct DropSource {
        pub(crate) vtbl: *const IDropSourceVtbl,
        pub(crate) notifier: *mut DropSourceNotify,
    }

    #[repr(C)]
    pub(crate) struct DropSourceNotify {
        pub(crate) vtbl: *const IDropSourceNotifyVtbl,
    }

    #[repr(C)]
    pub(crate) struct EnumFormatEtc {
        pub(crate) vtbl: *const IEnumFormatEtcVtbl,
        pub(crate) index: u32,
    }

    #[repr(C)]
    pub(crate) struct IDataObjectVtbl {
        pub(crate) query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        pub(crate) add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(crate) release: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(crate) get_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut StgMedium) -> i32,
        pub(crate) get_data_here: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut StgMedium) -> i32,
        pub(crate) query_get_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc) -> i32,
        pub(crate) get_canonical: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut FormatEtc) -> i32,
        pub(crate) set_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut StgMedium, i32) -> i32,
        pub(crate) enum_format_etc: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32,
        pub(crate) d_advise: unsafe extern "system" fn(*mut c_void, *const FormatEtc, u32, *mut c_void, *mut u32) -> i32,
        pub(crate) d_unadvise: unsafe extern "system" fn(*mut c_void, u32) -> i32,
        pub(crate) enum_d_advise: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32,
    }

    #[repr(C)]
    pub(crate) struct IDropSourceVtbl {
        pub(crate) query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        pub(crate) add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(crate) release: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(crate) query_continue_drag: unsafe extern "system" fn(*mut c_void, i32, u32) -> i32,
        pub(crate) give_feedback: unsafe extern "system" fn(*mut c_void, u32) -> i32,
    }

    #[repr(C)]
    pub(crate) struct IDropSourceNotifyVtbl {
        pub(crate) query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        pub(crate) add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(crate) release: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(crate) drag_enter: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32,
        pub(crate) drag_leave: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32,
    }

    #[repr(C)]
    pub(crate) struct IEnumFormatEtcVtbl {
        pub(crate) query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        pub(crate) add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(crate) release: unsafe extern "system" fn(*mut c_void) -> u32,
        pub(crate) next: unsafe extern "system" fn(*mut c_void, u32, *mut FormatEtc, *mut u32) -> i32,
        pub(crate) skip: unsafe extern "system" fn(*mut c_void, u32) -> i32,
        pub(crate) reset: unsafe extern "system" fn(*mut c_void) -> i32,
        pub(crate) clone: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32,
    }

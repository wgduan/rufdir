//! COM event callback required by Media Foundation's media engine.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::core::{ComInterface, GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};
use windows::Win32::Media::MediaFoundation::IMFMediaEngineNotify;

// The Media Engine requires an event callback even in legacy HWND rendering mode.
#[repr(C)]
struct MediaEngineNotify {
    vtable: *const MediaEngineNotifyVtbl,
    refs: AtomicU32,
}

#[repr(C)]
struct MediaEngineNotifyVtbl {
    base: IUnknown_Vtbl,
    event_notify: unsafe extern "system" fn(
        this: *mut c_void,
        event: u32,
        param1: usize,
        param2: u32,
    ) -> HRESULT,
}

unsafe extern "system" fn notify_query_interface(
    this: *mut c_void,
    iid: *const GUID,
    interface: *mut *mut c_void,
) -> HRESULT {
    if iid.is_null() || interface.is_null() {
        return HRESULT(-2147467261); // E_POINTER
    }
    let iid = *iid;
    if iid == IUnknown::IID || iid == IMFMediaEngineNotify::IID {
        notify_add_ref(this);
        *interface = this;
        HRESULT(0)
    } else {
        *interface = std::ptr::null_mut();
        HRESULT(-2147467262) // E_NOINTERFACE
    }
}

unsafe extern "system" fn notify_add_ref(this: *mut c_void) -> u32 {
    let notify = &*(this as *const MediaEngineNotify);
    notify.refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn notify_release(this: *mut c_void) -> u32 {
    let notify = &*(this as *const MediaEngineNotify);
    let remaining = notify.refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if remaining == 0 {
        drop(Box::from_raw(this as *mut MediaEngineNotify));
    }
    remaining
}

unsafe extern "system" fn notify_event(
    _this: *mut c_void,
    _event: u32,
    _param1: usize,
    _param2: u32,
) -> HRESULT {
    HRESULT(0)
}

static NOTIFY_VTBL: MediaEngineNotifyVtbl = MediaEngineNotifyVtbl {
    base: IUnknown_Vtbl {
        QueryInterface: notify_query_interface,
        AddRef: notify_add_ref,
        Release: notify_release,
    },
    event_notify: notify_event,
};

pub(super) fn create_media_engine_notify() -> IMFMediaEngineNotify {
    let notify = Box::new(MediaEngineNotify {
        vtable: &NOTIFY_VTBL,
        refs: AtomicU32::new(1),
    });
    let raw = Box::into_raw(notify) as *mut c_void;
    unsafe { IMFMediaEngineNotify::from_raw(raw) }
}

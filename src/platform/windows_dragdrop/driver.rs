use super::abi::*;
use super::callbacks::{DATA_VTBL, NOTIFY_VTBL, SOURCE_VTBL};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::AtomicU32;
use std::sync::mpsc::{self, Receiver};

    /// Dragging out of Rufdir must never remove the originals, so only Copy is offered to targets.
    pub(crate) fn native_drag_allowed_effects() -> u32 {
        DROPEFFECT_COPY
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
            native_drag_allowed_effects(),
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

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn native_drag_out_only_offers_copy() {
            let effects = native_drag_allowed_effects();
            assert_ne!(effects & DROPEFFECT_COPY, 0);
            assert_eq!(effects & DROPEFFECT_MOVE, 0);
        }
    }

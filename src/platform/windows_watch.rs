//! Background directory-change notifications.
//!
//! Explorer and other applications can add, remove or rename files without going through Rufdir.
//! A small worker per visible directory waits on `FindFirstChangeNotificationW` and asks egui to
//! repaint when something changes. The UI then reloads only the affected tab.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::Sender;
    use std::sync::Arc;

    const FILE_NOTIFY_CHANGE_FILE_NAME: u32 = 0x0001;
    const FILE_NOTIFY_CHANGE_DIR_NAME: u32 = 0x0002;
    const FILE_NOTIFY_CHANGE_ATTRIBUTES: u32 = 0x0004;
    const FILE_NOTIFY_CHANGE_SIZE: u32 = 0x0008;
    const FILE_NOTIFY_CHANGE_LAST_WRITE: u32 = 0x0010;
    const WATCH_FILTER: u32 = FILE_NOTIFY_CHANGE_FILE_NAME
        | FILE_NOTIFY_CHANGE_DIR_NAME
        | FILE_NOTIFY_CHANGE_ATTRIBUTES
        | FILE_NOTIFY_CHANGE_SIZE
        | FILE_NOTIFY_CHANGE_LAST_WRITE;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_FAILED: u32 = 0xFFFF_FFFF;
    const INFINITE: u32 = 0xFFFF_FFFF;

    #[link(name = "kernel32")]
    extern "system" {
        fn FindFirstChangeNotificationW(path: *const u16, watch_subtree: i32, filter: u32)
            -> isize;
        fn FindNextChangeNotification(handle: isize) -> i32;
        fn FindCloseChangeNotification(handle: isize) -> i32;
        fn CreateEventW(
            attributes: *mut c_void,
            manual_reset: i32,
            initial_state: i32,
            name: *const u16,
        ) -> isize;
        fn SetEvent(handle: isize) -> i32;
        fn CloseHandle(handle: isize) -> i32;
        fn WaitForMultipleObjects(
            count: u32,
            handles: *const isize,
            wait_all: i32,
            timeout: u32,
        ) -> u32;
    }

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    struct StopEvent(isize);

    // The handle is only used from the worker thread and the controller's drop impl.
    unsafe impl Send for StopEvent {}
    unsafe impl Sync for StopEvent {}

    impl Drop for StopEvent {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    /// Dropping the controller wakes the worker; the worker owns the other `Arc`, so the event
    /// handle stays valid until it actually exits.
    pub(crate) struct DirectoryWatch {
        stop: Arc<StopEvent>,
    }

    impl Drop for DirectoryWatch {
        fn drop(&mut self) {
            unsafe {
                let _ = SetEvent(self.stop.0);
            }
        }
    }

    pub(crate) fn watch_directory(
        path: PathBuf,
        tx: Sender<PathBuf>,
        ctx: egui::Context,
    ) -> Option<DirectoryWatch> {
        let stop = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        if stop == 0 || stop == -1 {
            return None;
        }
        let stop = Arc::new(StopEvent(stop));
        let worker_stop = stop.clone();
        let wide_path = wide(&path);
        std::thread::spawn(move || {
            let stop_handles = [worker_stop.0];
            // A directory can be deleted and recreated while open. Retry instead of dropping the
            // watcher, so the list keeps updating after it comes back.
            loop {
                let change =
                    unsafe { FindFirstChangeNotificationW(wide_path.as_ptr(), 0, WATCH_FILTER) };
                if change != 0 && change != -1 {
                    loop {
                        let handles = [change, worker_stop.0];
                        let result =
                            unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
                        if result != WAIT_OBJECT_0 {
                            // Stop event, failure, or an unexpected wait result: close and exit.
                            break;
                        }
                        let _ = tx.send(path.clone());
                        ctx.request_repaint();
                        if unsafe { FindNextChangeNotification(change) } == 0 {
                            break;
                        }
                    }
                    unsafe {
                        let _ = FindCloseChangeNotification(change);
                    }
                    if unsafe { WaitForMultipleObjects(1, stop_handles.as_ptr(), 0, 0) }
                        == WAIT_OBJECT_0
                    {
                        break;
                    }
                }
                // Wait before retrying so a permanently missing directory does not spin the CPU.
                let retry = unsafe { WaitForMultipleObjects(1, stop_handles.as_ptr(), 0, 500) };
                if retry == WAIT_OBJECT_0 || retry == WAIT_FAILED {
                    break;
                }
            }
        });
        Some(DirectoryWatch { stop })
    }
}

#[cfg(not(windows))]
mod stub {
    use std::path::PathBuf;
    use std::sync::mpsc::Sender;

    #[allow(dead_code)]
    pub(crate) struct DirectoryWatch;

    #[allow(dead_code)]
    pub(crate) fn watch_directory(
        _path: PathBuf,
        _tx: Sender<PathBuf>,
        _ctx: egui::Context,
    ) -> Option<DirectoryWatch> {
        None
    }
}

#[cfg(windows)]
pub(crate) use imp::{watch_directory, DirectoryWatch};
#[cfg(not(windows))]
pub(crate) use stub::{watch_directory, DirectoryWatch};

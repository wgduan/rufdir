#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Once;
    use std::sync::OnceLock;
    use std::thread::sleep;
    use std::time::Duration;

    use windows::core::{ComInterface, Error, GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, PCWSTR};
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::Media::MediaFoundation::{
        MFCreateAttributes, MFStartup, IMFAttributes, IMFMediaEngine, IMFMediaEngineClassFactory,
        IMFMediaEngineNotify, MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_PLAYBACK_HWND,
        MFSTARTUP_LITE, MF_VERSION,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, IsWindow, RegisterClassW, SetWindowPos, ShowWindow,
        HMENU, WNDCLASSW, SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SWP_SHOWWINDOW, WS_CLIPSIBLINGS,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::BSTR;

    // CLSID_MFMediaEngineClassFactory (registered as "MF Media Engine Class Factory").
    const MEDIA_ENGINE_FACTORY: GUID = GUID::from_u128(0xb44392da_499b_446b_a4cb_005fead0e6d5);

    static MF_INIT: Once = Once::new();
    static WINDOW_CLASS: Once = Once::new();
    static VIDEO_WINDOW: OnceLock<isize> = OnceLock::new();

    // Format the numeric HRESULT only. Displaying `windows::core::Error` can call `FormatMessageW`
    // and hit a null-buffer bug in windows-core 0.52 for some DirectShow/Media Foundation errors.
    fn error_code(error: &Error) -> String {
        format!("HRESULT 0x{:08X}", error.code().0 as u32)
    }

    unsafe extern "system" fn video_wnd_proc(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        DefWindowProcW(window, message, wparam, lparam)
    }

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

    fn create_media_engine_notify() -> IMFMediaEngineNotify {
        let notify = Box::new(MediaEngineNotify {
            vtable: &NOTIFY_VTBL,
            refs: AtomicU32::new(1),
        });
        let raw = Box::into_raw(notify) as *mut c_void;
        unsafe { IMFMediaEngineNotify::from_raw(raw) }
    }

    /// Call once on the UI thread before creating any media engine.
    pub(crate) fn init_com() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        MF_INIT.call_once(|| unsafe {
            let _ = MFStartup(MF_VERSION, MFSTARTUP_LITE);
        });
    }

    fn module_handle() -> HINSTANCE {
        unsafe { HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0) }
    }

    fn ensure_window_class() -> Vec<u16> {
        let class_name: Vec<u16> = std::ffi::OsStr::new("RufdirMediaEngineVideo")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        WINDOW_CLASS.call_once(|| {
            let mut class: WNDCLASSW = unsafe { std::mem::zeroed() };
            class.lpfnWndProc = Some(video_wnd_proc);
            class.hInstance = module_handle();
            class.lpszClassName = PCWSTR::from_raw(class_name.as_ptr());
            unsafe {
                let _ = RegisterClassW(&class);
            }
        });
        class_name
    }

    fn create_video_window(owner: isize) -> Result<HWND, String> {
        if owner == 0 {
            return Err("host window handle is missing".to_string());
        }
        let class_name = ensure_window_class();
        unsafe {
            let window = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                PCWSTR::from_raw(class_name.as_ptr()),
                PCWSTR::null(),
                WS_POPUP | WS_CLIPSIBLINGS,
                0,
                0,
                1,
                1,
                HWND(owner),
                HMENU(0),
                module_handle(),
                None,
            );
            if window.0 == 0 {
                return Err("create video window failed".to_string());
            }
            let _ = ShowWindow(window, SW_HIDE);
            Ok(window)
        }
    }

    /// Reuse one owned popup for every video: repeatedly destroying and recreating the HWND makes
    /// Media Foundation lose its swap chain after the first preview, leaving audio without video.
    fn video_window(owner: isize) -> Result<HWND, String> {
        if let Some(handle) = VIDEO_WINDOW.get() {
            let window = HWND(*handle);
            if unsafe { IsWindow(window) }.as_bool() {
                return Ok(window);
            }
        }
        let window = create_video_window(owner)?;
        let _ = VIDEO_WINDOW.set(window.0 as isize);
        Ok(window)
    }

    /// A Media Foundation playback window rendering into an owned popup HWND above the main window.
    pub(crate) struct VideoPlayer {
        _engine: IMFMediaEngine,
        window: HWND,
        duration: f64,
        aspect: f32,
        started: bool,
        playing: bool,
    }

    impl VideoPlayer {
        pub(crate) fn open(path: &Path, owner: isize) -> Result<Self, String> {
            let window = video_window(owner)?;
            // Media Foundation initializes its video presenter while the engine is created.
            // The HWND must already be visible at that point, otherwise frames never appear.
            unsafe {
                let _ = ShowWindow(window, SW_SHOW);
            }
            let player = Self::open_on_window(path, window);
            if player.is_err() {
                unsafe {
                    let _ = ShowWindow(window, SW_HIDE);
                }
            }
            player
        }

        fn open_on_window(path: &Path, window: HWND) -> Result<Self, String> {
            let source = BSTR::from(path.to_string_lossy().as_ref());
            unsafe {
                let mut attributes: Option<IMFAttributes> = None;
                MFCreateAttributes(&mut attributes, 3)
                    .map_err(|error| format!("create attributes: {}", error_code(&error)))?;
                let attributes = attributes
                    .ok_or_else(|| "media attributes are missing".to_string())?;
                let notify = create_media_engine_notify();
                attributes
                    .SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)
                    .map_err(|error| format!("set event callback: {}", error_code(&error)))?;
                attributes
                    .SetUINT64(&MF_MEDIA_ENGINE_PLAYBACK_HWND, window.0 as u64)
                    .map_err(|error| format!("set playback window: {}", error_code(&error)))?;
                let factory: IMFMediaEngineClassFactory = CoCreateInstance(
                    &MEDIA_ENGINE_FACTORY,
                    None,
                    CLSCTX_INPROC_SERVER,
                )
                .map_err(|error| format!("create media engine factory: {}", error_code(&error)))?;
                let engine = factory
                    .CreateInstance(0, &attributes)
                    .map_err(|error| format!("create media engine: {}", error_code(&error)))?;
                engine
                    .SetSource(&source)
                    .map_err(|error| format!("set source: {}", error_code(&error)))?;
                engine
                    .Load()
                    .map_err(|error| format!("load source: {}", error_code(&error)))?;
                for _ in 0..40 {
                    if engine.GetReadyState() >= 2 {
                        break;
                    }
                    sleep(Duration::from_millis(10));
                }
                if let Ok(media_error) = engine.GetError() {
                    let code = media_error.GetErrorCode();
                    if code != 0 {
                        return Err(format!("media engine error: {code}"));
                    }
                }
                let mut width = 0u32;
                let mut height = 0u32;
                let _ = engine.GetNativeVideoSize(Some(&mut width), Some(&mut height));
                let aspect = if width > 0 && height > 0 {
                    width as f32 / height as f32
                } else {
                    16.0 / 9.0
                };
                let duration = engine.GetDuration().max(0.0);
                let _ = engine.SetAutoPlay(false);
                Ok(Self {
                    _engine: engine,
                    window,
                    duration,
                    aspect,
                    started: false,
                    playing: false,
                })
            }
        }

        pub(crate) fn is_playing(&self) -> bool {
            self.playing
        }

        pub(crate) fn duration_secs(&self) -> f64 {
            self.duration
        }

        pub(crate) fn aspect_ratio(&self) -> f32 {
            self.aspect
        }

        pub(crate) fn position_secs(&self) -> f64 {
            unsafe { self._engine.GetCurrentTime().max(0.0) }
        }

        pub(crate) fn poll(&mut self) {
            if !self.started {
                return;
            }
            unsafe {
                self.playing = !self._engine.IsPaused().as_bool()
                    && !self._engine.IsEnded().as_bool();
            }
        }

        pub(crate) fn play(&mut self) -> bool {
            let ok = unsafe { self._engine.Play().is_ok() };
            if ok {
                self.started = true;
                self.playing = true;
            }
            ok
        }

        pub(crate) fn pause(&mut self) -> bool {
            let ok = unsafe { self._engine.Pause().is_ok() };
            if ok {
                self.playing = false;
            }
            ok
        }

        pub(crate) fn seek_secs(&mut self, seconds: f64) -> bool {
            if !seconds.is_finite() {
                return false;
            }
            unsafe {
                self._engine
                    .SetCurrentTime(seconds.max(0.0).min(self.duration.max(0.0)))
                    .is_ok()
            }
        }

        /// Move the native playback window onto the egui placeholder. The player is an owned
        /// popup instead of a child window: an egui/OpenGL repaint can otherwise overwrite a
        /// child HWND, leaving audio and controls working with no visible picture. A popup stays
        /// above its owner, so egui cannot cover the video frames.
        pub(crate) fn place(
            &mut self,
            rect: egui::Rect,
            scale: f32,
            owner: isize,
        ) -> Result<(), String> {
            if owner == 0 || self.window.0 == 0 {
                return Err("host window handle is missing".to_string());
            }
            if rect.width() <= 0.0 || rect.height() <= 0.0 {
                return Err(format!(
                    "empty preview rect: {}x{}",
                    rect.width(),
                    rect.height()
                ));
            }
            let scale = if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            };
            let mut origin = POINT {
                x: (rect.left() * scale).round() as i32,
                y: (rect.top() * scale).round() as i32,
            };
            let width = (rect.width() * scale).round().max(1.0) as i32;
            let height = (rect.height() * scale).round().max(1.0) as i32;
            unsafe {
                if ClientToScreen(HWND(owner), &mut origin).0 == 0 {
                    return Err("map video position to screen failed".to_string());
                }
                SetWindowPos(
                    self.window,
                    HWND::default(),
                    origin.x,
                    origin.y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )
                .map_err(|error| format!("set video geometry: {}", error_code(&error)))?;
            }
            Ok(())
        }

        pub(crate) fn hide(&mut self) {
            unsafe {
                let _ = ShowWindow(self.window, SW_HIDE);
            }
        }
    }

    impl Drop for VideoPlayer {
        fn drop(&mut self) {
            unsafe {
                let _ = self._engine.Pause();
                let _ = self._engine.Shutdown();
                let _ = ShowWindow(self.window, SW_HIDE);
            }
        }
    }

    #[cfg(test)]
    mod diagnostic_tests {
        use super::VideoPlayer;
        use std::path::Path;
        use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;

        #[test]
        fn open_and_place_video_from_env() {
            let Ok(path) = std::env::var("RUFDIR_TEST_VIDEO") else {
                return;
            };
            super::init_com();
            let owner = unsafe { GetDesktopWindow() }.0 as isize;
            let mut player = match VideoPlayer::open(Path::new(&path), owner) {
                Ok(player) => player,
                Err(error) => panic!("open failed: {error}"),
            };
            let rect = egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::Vec2::new(640.0, 360.0),
            );
            if let Err(error) = player.place(rect, 1.0, owner) {
                panic!("place failed: {error}");
            }
            assert!(player.play(), "play failed");
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(player);
            let mut player = VideoPlayer::open(Path::new(&path), owner).expect("reopen failed");
            player.place(rect, 1.0, owner).expect("replace failed");
            assert!(player.play(), "replay failed");
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::Path;

    pub(crate) fn init_com() {}

    pub(crate) struct VideoPlayer;

    impl VideoPlayer {
        pub(crate) fn open(_path: &Path, _owner: isize) -> Result<Self, String> {
            Err("video playback is Windows only".to_string())
        }
        pub(crate) fn is_playing(&self) -> bool {
            false
        }
        pub(crate) fn duration_secs(&self) -> f64 {
            0.0
        }
        pub(crate) fn aspect_ratio(&self) -> f32 {
            16.0 / 9.0
        }
        pub(crate) fn position_secs(&self) -> f64 {
            0.0
        }
        pub(crate) fn poll(&mut self) {}
        pub(crate) fn play(&mut self) -> bool {
            false
        }
        pub(crate) fn pause(&mut self) -> bool {
            false
        }
        pub(crate) fn seek_secs(&mut self, _seconds: f64) -> bool {
            false
        }
        pub(crate) fn place(
            &mut self,
            _rect: egui::Rect,
            _scale: f32,
            _owner: isize,
        ) -> Result<(), String> {
            Err("video playback is Windows only".to_string())
        }
        pub(crate) fn hide(&mut self) {}
    }
}

pub(crate) use imp::*;

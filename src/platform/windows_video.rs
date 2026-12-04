#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::sync::Once;
    use std::sync::OnceLock;
    use windows::core::{Error, GUID, PCWSTR};
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::Media::MediaFoundation::{
        MFCreateAttributes, MFStartup, IMFAttributes, IMFMediaEngine, IMFMediaEngineClassFactory,
        MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_PLAYBACK_HWND, MFSTARTUP_LITE, MF_VERSION,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, GetForegroundWindow, GetWindow, IsWindow, RegisterClassW,
        SetWindowPos, ShowWindow, HMENU, WNDCLASSW, SW_HIDE, SWP_NOACTIVATE,
        SWP_SHOWWINDOW, WS_CLIPSIBLINGS, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, GW_OWNER,
        MA_NOACTIVATE, WM_MOUSEACTIVATE, WM_SETFOCUS,
    };
    use windows::core::BSTR;

    // windows-core 0.52 does not bind SetFocus(HWND); Media Foundation can move keyboard focus to
    // the playback window, so send it straight back to the owner to keep app shortcuts working.
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetFocus(hwnd: HWND) -> HWND;
    }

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
        if message == WM_MOUSEACTIVATE {
            return LRESULT(MA_NOACTIVATE as isize);
        }
        if message == WM_SETFOCUS {
            let owner = GetWindow(window, GW_OWNER);
            if owner.0 != 0 {
                SetFocus(owner);
            }
            return LRESULT(0);
        }
        DefWindowProcW(window, message, wparam, lparam)
    }

    /// True when the foreground window belongs to our main window (including its owned video
    /// popup). Used as a focus fallback while Media Foundation briefly owns the keyboard focus.
    pub(crate) fn owns_foreground(owner: isize) -> bool {
        if owner == 0 {
            return false;
        }
        unsafe {
            let mut window = GetForegroundWindow();
            for _ in 0..8 {
                if window.0 == 0 {
                    return false;
                }
                if window.0 as isize == owner {
                    return true;
                }
                window = GetWindow(window, GW_OWNER);
            }
        }
        false
    }

    mod directshow;
    mod lav;
    mod notify;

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

    /// Position and show the popup before the engine is created. Media Foundation binds its
    /// presenter to the HWND at creation time; a 1x1 initial window leaves a single blinking
    /// pixel until the engine is recreated on a second preview.
    fn place_window(
        window: HWND,
        rect: egui::Rect,
        scale: f32,
        owner: isize,
    ) -> Result<(), String> {
        if owner == 0 || window.0 == 0 {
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
                window,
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

    /// A Media Foundation playback window rendering into an owned popup HWND above the main window.
    pub(crate) struct MfPlayer {
        _engine: IMFMediaEngine,
        window: HWND,
        duration: f64,
        aspect: f32,
        started: bool,
        playing: bool,
        wants_play: bool,
        failure: Option<u32>,
    }

    impl MfPlayer {
        pub(crate) fn open(
            path: &Path,
            owner: isize,
            rect: egui::Rect,
            scale: f32,
        ) -> Result<Self, String> {
            let window = video_window(owner)?;
            // Media Foundation initializes its video presenter while the engine is created.
            // The HWND must already be visible and sized at that point, otherwise frames never
            // appear (or only the initial 1x1 window flickers on the first preview).
            place_window(window, rect, scale, owner)?;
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
                let notify = notify::create_media_engine_notify();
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
                if let Ok(media_error) = engine.GetError() {
                    let code = media_error.GetErrorCode();
                    if code != 0 {
                        return Err(format!("media engine error: {code}"));
                    }
                }
                let _ = engine.SetAutoPlay(false);
                // Large files can need seconds to reach HAVE_CURRENT_DATA. Never block the UI
                // thread waiting for it: poll the ready state and retry Play() from poll().
                let mut player = Self {
                    _engine: engine,
                    window,
                    duration: 0.0,
                    aspect: 16.0 / 9.0,
                    started: false,
                    playing: false,
                    wants_play: false,
                    failure: None,
                };
                player.refresh_media_info();
                Ok(player)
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

        fn refresh_media_info(&mut self) {
            unsafe {
                if self._engine.GetReadyState() >= 1 {
                    let duration = self._engine.GetDuration();
                    if duration > 0.0 {
                        self.duration = duration;
                    }
                }
                let mut width = 0u32;
                let mut height = 0u32;
                let _ = self._engine.GetNativeVideoSize(Some(&mut width), Some(&mut height));
                if width > 0 && height > 0 {
                    self.aspect = width as f32 / height as f32;
                }
            }
        }

        pub(crate) fn failure(&self) -> Option<u32> {
            self.failure
        }

        pub(crate) fn poll(&mut self) {
            unsafe {
                if let Ok(media_error) = self._engine.GetError() {
                    let code = media_error.GetErrorCode();
                    if code != 0 {
                        self.failure = Some(code as u32);
                    }
                }
                if self.wants_play && !self.started && self._engine.GetReadyState() >= 2 {
                    if self._engine.Play().is_ok() {
                        self.started = true;
                        self.playing = true;
                    }
                }
                if self.started {
                    self.playing = !self._engine.IsPaused().as_bool()
                        && !self._engine.IsEnded().as_bool();
                }
            }
            self.refresh_media_info();
        }

        pub(crate) fn play(&mut self) -> bool {
            self.wants_play = true;
            self.poll();
            true
        }

        pub(crate) fn pause(&mut self) -> bool {
            self.wants_play = false;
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
            place_window(self.window, rect, scale, owner)
        }

        pub(crate) fn hide(&mut self) {
            unsafe {
                let _ = ShowWindow(self.window, SW_HIDE);
            }
        }
    }

    impl Drop for MfPlayer {
        fn drop(&mut self) {
            unsafe {
                let _ = self._engine.Pause();
                let _ = self._engine.Shutdown();
                let _ = ShowWindow(self.window, SW_HIDE);
            }
        }
    }

    mod video_player;
    pub(crate) use video_player::VideoPlayer;

    #[cfg(test)]
    mod tests;
}

#[cfg(not(windows))]
mod imp {
    use std::path::Path;

    pub(crate) fn init_com() {}

    pub(crate) fn owns_foreground(_owner: isize) -> bool {
        false
    }

    pub(crate) struct VideoPlayer;

    impl VideoPlayer {
        pub(crate) fn open(
            _path: &Path,
            _owner: isize,
            _rect: egui::Rect,
            _scale: f32,
        ) -> Result<Self, String> {
            Err("video playback is Windows only".to_string())
        }
        pub(crate) fn fallback_to_lav(
            &mut self,
            _path: &Path,
            _owner: isize,
            _rect: egui::Rect,
            _scale: f32,
        ) -> Result<(), String> {
            Err("video playback is Windows only".to_string())
        }
        pub(crate) fn can_fallback_to_lav(&self) -> bool {
            false
        }
        pub(crate) fn failure(&self) -> Option<u32> {
            None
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

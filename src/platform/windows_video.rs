#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Once;
    use std::sync::OnceLock;
    use windows::core::{Error, PCWSTR};
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::{ClientToScreen, CreateRectRgn, DeleteObject, SetWindowRgn};
    use windows::Win32::Media::MediaFoundation::{MFStartup, MFSTARTUP_LITE, MF_VERSION};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, GetForegroundWindow, GetWindow, IsWindow, RegisterClassW,
        SetWindowPos, ShowWindow, HMENU, WNDCLASSW, SW_HIDE, SWP_NOACTIVATE,
        SWP_SHOWWINDOW, WS_CLIPSIBLINGS, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, GW_OWNER,
        MA_NOACTIVATE, WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_PARENTNOTIFY, WM_SETFOCUS,
    };

    // windows-core 0.52 does not bind SetFocus(HWND); Media Foundation can move keyboard focus to
    // the playback window, so send it straight back to the owner to keep app shortcuts working.
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetFocus(hwnd: HWND) -> HWND;
    }

    static MF_INIT: Once = Once::new();
    static WINDOW_CLASS: Once = Once::new();
    static VIDEO_WINDOW: OnceLock<isize> = OnceLock::new();
    // Clicks on the native video popup never reach egui. Count them here so the UI thread can
    // drain them each frame and toggle play/pause, keeping the button icon in sync.
    static VIDEO_CLICK_COUNT: AtomicU32 = AtomicU32::new(0);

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
        if message == WM_LBUTTONDOWN {
            VIDEO_CLICK_COUNT.fetch_add(1, Ordering::Relaxed);
            return LRESULT(0);
        }
        // DirectShow's renderer is a WS_CHILD window: its clicks go to the child, not this popup.
        // Windows forwards them here as WM_PARENTNOTIFY (low word = the child's message).
        if message == WM_PARENTNOTIFY && (wparam.0 as u32 & 0xFFFF) == WM_LBUTTONDOWN {
            VIDEO_CLICK_COUNT.fetch_add(1, Ordering::Relaxed);
            return LRESULT(0);
        }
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

    /// Drain the clicks received on the native video popup since the last call. Each click is
    /// paired with one play/pause toggle on the UI thread so the button icon stays in sync.
    pub(crate) fn take_video_clicks() -> u32 {
        VIDEO_CLICK_COUNT.swap(0, Ordering::Relaxed)
    }

    #[cfg(test)]
    mod click_tests {
        use super::*;

        #[test]
        fn video_clicks_count_direct_and_child_messages() {
            let _ = take_video_clicks();
            unsafe {
                video_wnd_proc(HWND(0), WM_LBUTTONDOWN, WPARAM(0), LPARAM(0));
                // WM_PARENTNOTIFY carries the child's message in the low word of wParam.
                let wp = WPARAM(WM_LBUTTONDOWN as usize);
                video_wnd_proc(HWND(0), WM_PARENTNOTIFY, wp, LPARAM(0));
            }
            assert_eq!(take_video_clicks(), 2);
            assert_eq!(take_video_clicks(), 0);
        }
    }

    mod directshow;
    mod lav;
    mod notify;
    mod volume;

    pub(crate) use volume::system_volume;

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
        clip: egui::Rect,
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
        let left = ((clip.left() - rect.left()) * scale).round().max(0.0) as i32;
        let top = ((clip.top() - rect.top()) * scale).round().max(0.0) as i32;
        let right = ((clip.right() - rect.left()) * scale).round().max(0.0) as i32;
        let bottom = ((clip.bottom() - rect.top()) * scale).round().max(0.0) as i32;
        let left = left.min(width.saturating_sub(1));
        let top = top.min(height.saturating_sub(1));
        let right = right.clamp(left + 1, width);
        let bottom = bottom.clamp(top + 1, height);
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
            // The oversized surface keeps the source aspect ratio; this region crops it to the
            // egui preview placeholder so overflow cannot cover the progress bar or other panes.
            let region = CreateRectRgn(left, top, right, bottom);
            if region.0 == 0 {
                return Err("create video clip region failed".to_string());
            }
            if SetWindowRgn(window, region, true) == 0 {
                let _ = DeleteObject(region);
                return Err("clip video preview failed".to_string());
            }
        }
        Ok(())
    }

    mod mf;
    pub(crate) use mf::MfPlayer;

    mod video_player;
    pub(crate) use video_player::VideoPlayer;

    #[cfg(test)]
    mod tests;
}

#[cfg(not(windows))]
mod imp {
    use std::path::Path;

    pub(crate) fn init_com() {}

    pub(crate) fn system_volume() -> f32 {
        1.0
    }

    pub(crate) fn owns_foreground(_owner: isize) -> bool {
        false
    }

    pub(crate) fn take_video_clicks() -> u32 {
        0
    }

    pub(crate) struct VideoPlayer;

    impl VideoPlayer {
        pub(crate) fn open(
            _path: &Path,
            _owner: isize,
            _rect: egui::Rect,
            _clip: egui::Rect,
            _scale: f32,
        ) -> Result<Self, String> {
            Err("video playback is Windows only".to_string())
        }
        pub(crate) fn fallback_to_lav(
            &mut self,
            _path: &Path,
            _owner: isize,
            _rect: egui::Rect,
            _clip: egui::Rect,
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
        pub(crate) fn set_volume(&mut self, _volume: f32) -> bool {
            false
        }
        pub(crate) fn place(
            &mut self,
            _rect: egui::Rect,
            _clip: egui::Rect,
            _scale: f32,
            _owner: isize,
        ) -> Result<(), String> {
            Err("video playback is Windows only".to_string())
        }
        pub(crate) fn hide(&mut self) {}
    }
}

pub(crate) use imp::*;

#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::core::{ComInterface, GUID, PCWSTR};
    use windows::Win32::Media::DirectShow::{
        AM_SEEKING_AbsolutePositioning, FilgraphManager, IBasicVideo, IGraphBuilder, IMediaControl,
        IMediaSeeking, IVideoWindow,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::WindowsAndMessaging::{WS_CHILD, WS_CLIPSIBLINGS};

    const TIME_FORMAT_MEDIA_TIME: GUID = GUID::from_u128(0x7b785574_8c82_11cf_bc0c_00aa00ac74f6);
    const UNITS_PER_SECOND: f64 = 10_000_000.0;

    /// Call once on the UI thread before any DirectShow object is created.
    pub(crate) fn init_com() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
    }

    /// A DirectShow graph rendering one video into a child window of the main window.
    pub(crate) struct VideoPlayer {
        _graph: IGraphBuilder,
        control: IMediaControl,
        seeking: IMediaSeeking,
        window: IVideoWindow,
        duration_units: i64,
        position_units: i64,
        aspect: f32,
        playing: bool,
    }

    impl VideoPlayer {
        pub(crate) fn open(path: &Path, owner: isize) -> Option<Self> {
            if owner == 0 {
                return None;
            }
            let wide: Vec<u16> = path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            unsafe {
                let graph: IGraphBuilder =
                    CoCreateInstance(&FilgraphManager, None, CLSCTX_INPROC_SERVER).ok()?;
                graph
                    .RenderFile(PCWSTR::from_raw(wide.as_ptr()), PCWSTR::null())
                    .ok()?;
                let control: IMediaControl = graph.cast().ok()?;
                let seeking: IMediaSeeking = graph.cast().ok()?;
                let window: IVideoWindow = graph.cast().ok()?;
                let aspect = graph
                    .cast::<IBasicVideo>()
                    .ok()
                    .and_then(|basic| basic.VideoWidth().ok().zip(basic.VideoHeight().ok()))
                    .filter(|(width, height)| *width > 0 && *height > 0)
                    .map(|(width, height)| width as f32 / height as f32)
                    .unwrap_or(16.0 / 9.0);
                window.SetOwner(owner).ok()?;
                window
                    .SetWindowStyle((WS_CHILD.0 | WS_CLIPSIBLINGS.0) as i32)
                    .ok()?;
                let _ = seeking.SetTimeFormat(&TIME_FORMAT_MEDIA_TIME);
                let duration_units = seeking.GetDuration().unwrap_or(0).max(0);
                let _ = window.SetVisible(0);
                let _ = control.Run();
                Some(Self {
                    _graph: graph,
                    control,
                    seeking,
                    window,
                    duration_units,
                    position_units: 0,
                    aspect,
                    playing: true,
                })
            }
        }

        pub(crate) fn is_playing(&self) -> bool {
            self.playing
        }

        pub(crate) fn duration_secs(&self) -> f64 {
            self.duration_units as f64 / UNITS_PER_SECOND
        }

        pub(crate) fn aspect_ratio(&self) -> f32 {
            self.aspect
        }

        pub(crate) fn position_secs(&self) -> f64 {
            self.position_units as f64 / UNITS_PER_SECOND
        }

        pub(crate) fn poll(&mut self) {
            unsafe {
                if let Ok(position) = self.seeking.GetCurrentPosition() {
                    self.position_units = position.max(0);
                }
            }
            if self.duration_units > 0 && self.position_units >= self.duration_units {
                self.playing = false;
            }
        }

        pub(crate) fn play(&mut self) -> bool {
            let ok = unsafe { self.control.Run().is_ok() };
            if ok {
                self.playing = true;
            }
            ok
        }

        pub(crate) fn pause(&mut self) -> bool {
            let ok = unsafe { self.control.Pause().is_ok() };
            if ok {
                self.playing = false;
            }
            ok
        }

        pub(crate) fn seek_secs(&mut self, seconds: f64) -> bool {
            if self.duration_units <= 0 || !seconds.is_finite() {
                return false;
            }
            let target = (seconds.max(0.0) * UNITS_PER_SECOND) as i64;
            let mut position = target.min(self.duration_units);
            let flags = AM_SEEKING_AbsolutePositioning.0 as u32;
            let ok = unsafe {
                self.seeking
                    .SetPositions(Some(&mut position), flags, None, 0)
                    .is_ok()
            };
            if ok {
                self.position_units = position;
            }
            ok
        }

        /// Move the native video window onto the egui placeholder.
        ///
        /// DirectShow positions the video window relative to the owner window's client area, and
        /// egui points are relative to the same client area. Convert logical points to physical
        /// pixels and pass them through unchanged; subtracting the window's screen origin here
        /// would shift the video away from the preview pane.
        pub(crate) fn place(&mut self, rect: egui::Rect, scale: f32, owner: isize) -> bool {
            if owner == 0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
                return false;
            }
            let scale = if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            };
            let left = (rect.left() * scale).round() as i32;
            let top = (rect.top() * scale).round() as i32;
            let width = (rect.width() * scale).round().max(1.0) as i32;
            let height = (rect.height() * scale).round().max(1.0) as i32;
            unsafe {
                // Make the window visible first, then apply the final geometry: some renderers
                // reset their window rectangle while transitioning to the visible state.
                let visible = self.window.SetVisible(1).is_ok();
                let positioned = self
                    .window
                    .SetWindowPosition(left, top, width, height)
                    .is_ok();
                visible && positioned
            }
        }

        pub(crate) fn hide(&mut self) {
            unsafe {
                let _ = self.window.SetVisible(0);
            }
        }
    }

    impl Drop for VideoPlayer {
        fn drop(&mut self) {
            unsafe {
                let _ = self.control.Stop();
                let _ = self.window.SetVisible(0);
                let _ = self.window.SetOwner(0);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::Path;

    pub(crate) fn init_com() {}

    pub(crate) struct VideoPlayer;

    impl VideoPlayer {
        pub(crate) fn open(_path: &Path, _owner: isize) -> Option<Self> {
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
        pub(crate) fn place(&mut self, _rect: egui::Rect, _scale: f32, _owner: isize) -> bool {
            false
        }
        pub(crate) fn hide(&mut self) {}
    }
}

pub(crate) use imp::*;

//! Media Foundation MediaEngine backend for video preview.

use std::path::Path;

use windows::core::{BSTR, GUID};
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::MediaFoundation::{
    MFCreateAttributes, IMFAttributes, IMFMediaEngine, IMFMediaEngineClassFactory,
    MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_PLAYBACK_HWND,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};

use super::{error_code, notify, place_window, video_window};

// CLSID_MFMediaEngineClassFactory (registered as "MF Media Engine Class Factory").
const MEDIA_ENGINE_FACTORY: GUID = GUID::from_u128(0xb44392da_499b_446b_a4cb_005fead0e6d5);

/// A Media Foundation playback window rendering into an owned popup HWND above the main window.
pub(crate) struct MfPlayer {
    pub(super) _engine: IMFMediaEngine,
    pub(super) window: HWND,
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
        _rect: egui::Rect,
        clip: egui::Rect,
        scale: f32,
    ) -> Result<Self, String> {
        let window = video_window(owner)?;
        // Media Foundation initializes its video presenter while the engine is created. The HWND
        // must already be visible and sized at that point, otherwise frames never appear (or only
        // the initial 1x1 window flickers on the first preview).
        //
        // Use the whole preview placeholder as the playback surface. Media Foundation letterboxes
        // the frame inside this HWND at its native aspect ratio, so the video's longer side fills
        // the matching direction. Sizing the HWND to an aspect-derived sub-rect instead leaves the
        // renderer's own letterbox area on one side and can shorten the filled dimension.
        place_window(window, clip, clip, scale, owner)?;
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
            let attributes =
                attributes.ok_or_else(|| "media attributes are missing".to_string())?;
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
                self.playing = !self._engine.IsPaused().as_bool() && !self._engine.IsEnded().as_bool();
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

    /// Media Engine uses a 0.0..=1.0 scalar. This only changes this engine, never the system mix.
    pub(crate) fn set_volume(&mut self, volume: f32) -> bool {
        unsafe {
            self._engine
                .SetVolume(volume.clamp(0.0, 1.0) as f64)
                .is_ok()
        }
    }

    /// Move the native playback window onto the egui placeholder. The player is an owned
    /// popup instead of a child window: an egui/OpenGL repaint can otherwise overwrite a
    /// child HWND, leaving audio and controls working with no visible picture. A popup stays
    /// above its owner, so egui cannot cover the video frames.
    pub(crate) fn place(
        &mut self,
        _rect: egui::Rect,
        clip: egui::Rect,
        scale: f32,
        owner: isize,
    ) -> Result<(), String> {
        place_window(self.window, clip, clip, scale, owner)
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

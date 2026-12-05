//! DirectShow playback through the bundled LAV filters.
//!
//! Windows Media Foundation cannot open Matroska containers. LAV Splitter Source parses them and
//! LAV Video/Audio decode the streams. The renderer draws into the same owned popup HWND used by
//! Media Foundation so egui repaints cannot cover the picture.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::{ComInterface, GUID, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::DirectShow::{
    IBaseFilter, IBasicAudio, IBasicVideo, IEnumPins, IFileSourceFilter, IGraphBuilder,
    IMediaControl, IMediaSeeking, IPin, IVideoWindow, PINDIR_INPUT, PINDIR_OUTPUT, State_Running,
};
use windows::Win32::Media::MediaFoundation::CLSID_FilterGraph;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::WindowsAndMessaging::{
    ShowWindow, WS_CHILD, WS_CLIPSIBLINGS, SW_HIDE,
};

const LAV_SOURCE: GUID = GUID::from_u128(0xb98d13e7_55db_4385_a33d_09fd1ba26338);
const LAV_VIDEO: GUID = GUID::from_u128(0xee30215d_164f_4a92_a4eb_9d4c13390f9f);
const LAV_AUDIO: GUID = GUID::from_u128(0xe8e73b6b_4cb3_44a4_be99_4f7bcb96e491);
const AMSEEK_ABSOLUTE: u32 = 1;
const UNITS_PER_SECOND: f64 = 10_000_000.0;

/// Pixel size used for both the owned popup and the DirectShow renderer child window.
fn window_size(rect: egui::Rect, scale: f32) -> (i32, i32) {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    (
        (rect.width() * scale).round().max(1.0) as i32,
        (rect.height() * scale).round().max(1.0) as i32,
    )
}

fn hresult(error: &windows::core::Error) -> String {
    super::error_code(error)
}

fn create_filter(clsid: &GUID, label: &str) -> Result<IBaseFilter, String> {
    unsafe { CoCreateInstance(clsid, None, CLSCTX_INPROC_SERVER) }
        .map_err(|error| format!("create {label}: {}", hresult(&error)))
}

fn pin_ids(filter: &IBaseFilter) -> Result<Vec<IPin>, String> {
    let list: IEnumPins = unsafe { filter.EnumPins() }
        .map_err(|error| format!("enumerate pins: {}", hresult(&error)))?;
    let mut slot = [None];
    let mut result = Vec::new();
    loop {
        let mut fetched = 0u32;
        if unsafe { list.Next(&mut slot, Some(&mut fetched)) }.is_err() || fetched == 0 {
            break;
        }
        let Some(pin) = slot[0].take() else {
            break;
        };
        result.push(pin);
    }
    Ok(result)
}

fn pin_name(pin: &IPin) -> Result<String, String> {
    let id = unsafe { pin.QueryId() }.map_err(|error| hresult(&error))?;
    let name = unsafe { PCWSTR::from_raw(id.0).to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(id.0.cast())) };
    Ok(name)
}

fn direction(pin: &IPin) -> Result<windows::Win32::Media::DirectShow::PIN_DIRECTION, String> {
    unsafe { pin.QueryDirection() }.map_err(|error| hresult(&error))
}

fn connect_decoder(
    graph: &IGraphBuilder,
    source: &IPin,
    decoder: &IBaseFilter,
) -> Result<(), String> {
    let input = pin_ids(decoder)?
        .into_iter()
        .find(|pin| matches!(direction(pin), Ok(value) if value == PINDIR_INPUT))
        .ok_or_else(|| "LAV decoder has no input pin".to_string())?;
    unsafe { graph.Connect(source, &input) }
        .map_err(|error| format!("connect LAV decoder: {}", hresult(&error)))
}

fn render_outputs(graph: &IGraphBuilder, filter: &IBaseFilter) -> Result<(), String> {
    let mut rendered = false;
    for pin in pin_ids(filter)? {
        if matches!(direction(&pin), Ok(value) if value == PINDIR_OUTPUT) {
            unsafe { graph.Render(&pin) }
                .map_err(|error| format!("render LAV output: {}", hresult(&error)))?;
            rendered = true;
        }
    }
    if rendered {
        Ok(())
    } else {
        Err("LAV decoder has no output pin".to_string())
    }
}

fn configure_video_window(
    graph: &IGraphBuilder,
    window: HWND,
    rect: egui::Rect,
    scale: f32,
) -> Result<IVideoWindow, String> {
    let video: IVideoWindow = graph
        .cast()
        .map_err(|error| format!("query video window: {}", hresult(&error)))?;
    let (width, height) = window_size(rect, scale);
    unsafe {
        video
            .SetOwner(window.0 as isize)
            .map_err(|error| format!("set video owner: {}", hresult(&error)))?;
        video
            .SetWindowStyle((WS_CHILD.0 | WS_CLIPSIBLINGS.0) as i32)
            .map_err(|error| format!("set video style: {}", hresult(&error)))?;
        video
            .SetAutoShow(0)
            .map_err(|error| format!("set auto show: {}", hresult(&error)))?;
        video
            .SetWindowPosition(0, 0, width, height)
            .map_err(|error| format!("set renderer geometry: {}", hresult(&error)))?;
        let _ = video.SetWindowForeground(0);
    }
    Ok(video)
}

/// A DirectShow graph with LAV source and decoders. Kept behind the same interface as the Media
/// Foundation player so the preview UI does not need to know which engine produced the frames.
pub(crate) struct DshowPlayer {
    _graph: IGraphBuilder,
    control: IMediaControl,
    seek: IMediaSeeking,
    basic: Option<IBasicVideo>,
    audio: Option<IBasicAudio>,
    video_window: Option<IVideoWindow>,
    window: HWND,
    duration: f64,
    aspect: f32,
    playing: bool,
    wants_play: bool,
}

/// Map the UI's 0..1 volume to DirectShow's 1/100 dB scale. `IBasicAudio` is logarithmic, so a
/// naive linear 0.5 maps to -50 dB (inaudible). `20*log10` keeps the perceived level in step with
/// the slider and with Media Foundation: 50% becomes roughly -6 dB instead of near silence.
pub(crate) fn volume_to_directshow(volume: f32) -> i32 {
    let level = volume.clamp(0.0, 1.0);
    if level <= 0.0 {
        return -10_000;
    }
    let db = 20.0 * level.log10();
    (db * 100.0).round().clamp(-10_000.0, 0.0) as i32
}

impl DshowPlayer {
    pub(crate) fn open(
        path: &Path,
        owner: isize,
        rect: egui::Rect,
        clip: egui::Rect,
        scale: f32,
    ) -> Result<Self, String> {
        super::lav::ensure_registered()?;
        let window = super::video_window(owner)?;
        // Position the popup before the renderer creates its child HWND, matching the Media
        // Foundation path that otherwise leaves a 1x1 video surface on the first preview.
        if let Err(error) = super::place_window(window, rect, clip, scale, owner) {
            unsafe { ShowWindow(window, SW_HIDE) };
            return Err(error);
        }
        let player = Self::build(path, window, rect, scale);
        if player.is_err() {
            unsafe { ShowWindow(window, SW_HIDE) };
        }
        player
    }

    fn build(path: &Path, window: HWND, rect: egui::Rect, scale: f32) -> Result<Self, String> {
        let graph: IGraphBuilder = unsafe {
            CoCreateInstance(&CLSID_FilterGraph, None, CLSCTX_INPROC_SERVER)
        }
        .map_err(|error| format!("create filter graph: {}", hresult(&error)))?;
        let source = create_filter(&LAV_SOURCE, "LAV Splitter Source")?;
        let video = create_filter(&LAV_VIDEO, "LAV Video Decoder")?;
        let audio = create_filter(&LAV_AUDIO, "LAV Audio Decoder")?;
        for filter in [&source, &video, &audio] {
            unsafe { graph.AddFilter(filter, PCWSTR::null()) }
                .map_err(|error| format!("add LAV filter: {}", hresult(&error)))?;
        }
        let file: IFileSourceFilter = source
            .cast()
            .map_err(|error| format!("query file source: {}", hresult(&error)))?;
        let wide = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<u16>>();
        unsafe { file.Load(PCWSTR::from_raw(wide.as_ptr()), None) }
            .map_err(|error| format!("load media file: {}", hresult(&error)))?;

        let mut video_connected = false;
        let mut audio_connected = false;
        for pin in pin_ids(&source)? {
            let name = pin_name(&pin)?;
            if name.eq_ignore_ascii_case("video") {
                connect_decoder(&graph, &pin, &video)?;
                render_outputs(&graph, &video)?;
                video_connected = true;
            } else if name.eq_ignore_ascii_case("audio") {
                // A missing or unsupported audio track must not prevent video preview.
                if connect_decoder(&graph, &pin, &audio).is_ok()
                    && render_outputs(&graph, &audio).is_ok()
                {
                    audio_connected = true;
                }
            }
        }
        // Audio-only files have no video stream to render; keep their graph alive so the shared
        // play/pause/seek/volume controls work with the same LAV filters.
        if !video_connected && !audio_connected {
            return Err("LAV source has no audio or video stream".to_string());
        }

        let video_window = if video_connected {
            Some(configure_video_window(&graph, window, rect, scale)?)
        } else {
            None
        };
        let control: IMediaControl = graph
            .cast()
            .map_err(|error| format!("query media control: {}", hresult(&error)))?;
        let seek: IMediaSeeking = graph
            .cast()
            .map_err(|error| format!("query media seeking: {}", hresult(&error)))?;
        let basic: Option<IBasicVideo> = if video_connected { graph.cast().ok() } else { None };
        // A silent file still has a graph; IBasicAudio simply has no renderer to control then.
        let audio: Option<IBasicAudio> = graph.cast().ok();
        let mut player = Self {
            _graph: graph,
            control,
            seek,
            basic,
            audio,
            video_window,
            window,
            duration: 0.0,
            aspect: 16.0 / 9.0,
            playing: false,
            wants_play: false,
        };
        player.refresh_info();
        if !video_connected {
            unsafe { ShowWindow(window, SW_HIDE) };
        }
        Ok(player)
    }

    fn refresh_info(&mut self) {
        unsafe {
            if let Ok(duration) = self.seek.GetDuration() {
                if duration > 0 {
                    self.duration = duration as f64 / UNITS_PER_SECOND;
                }
            }
            if let Some(basic) = &self.basic {
                if let (Ok(width), Ok(height)) = (basic.VideoWidth(), basic.VideoHeight()) {
                    if width > 0 && height > 0 {
                        self.aspect = width as f32 / height as f32;
                    }
                }
            }
        }
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.playing
    }

    /// True for audio-only graphs: no video renderer window should ever be placed or shown.
    pub(crate) fn is_audio_only(&self) -> bool {
        self.video_window.is_none()
    }

    pub(crate) fn duration_secs(&self) -> f64 {
        self.duration
    }

    pub(crate) fn aspect_ratio(&self) -> f32 {
        self.aspect
    }

    pub(crate) fn position_secs(&self) -> f64 {
        unsafe {
            self.seek
                .GetCurrentPosition()
                .unwrap_or_default()
                .max(0) as f64
                / UNITS_PER_SECOND
        }
    }

    pub(crate) fn poll(&mut self) {
        unsafe {
            if self.wants_play && !self.playing {
                self.playing = self.control.Run().is_ok();
            }
            if let Ok(state) = self.control.GetState(0) {
                self.playing = state == State_Running.0;
            }
        }
        self.refresh_info();
    }

    pub(crate) fn play(&mut self) -> bool {
        self.wants_play = true;
        let ok = unsafe { self.control.Run().is_ok() || self.control.GetState(0).is_ok() };
        if ok {
            if let Some(video) = &self.video_window {
                unsafe { let _ = video.SetVisible(1); }
            }
        }
        self.playing = ok;
        ok
    }

    pub(crate) fn pause(&mut self) -> bool {
        self.wants_play = false;
        let ok = unsafe { self.control.Pause().is_ok() };
        if ok {
            self.playing = false;
        }
        ok
    }

    pub(crate) fn seek_secs(&mut self, seconds: f64) -> bool {
        if !seconds.is_finite() {
            return false;
        }
        let max = (self.duration * UNITS_PER_SECOND).max(0.0) as i64;
        let mut position = (seconds * UNITS_PER_SECOND).max(0.0) as i64;
        if position > max {
            position = max;
        }
        unsafe {
            self.seek
                .SetPositions(Some(&mut position), AMSEEK_ABSOLUTE, None, 0)
                .is_ok()
        }
    }

    /// DirectShow expresses volume as -10000 (silence) .. 0 (full) in 1/100 dB, i.e. a
    /// logarithmic scale. Set only this graph's renderer, leaving the system mix untouched.
    pub(crate) fn set_volume(&mut self, volume: f32) -> bool {
        let value = volume_to_directshow(volume);
        self.audio.as_ref().map_or(false, |audio| unsafe {
            audio.SetVolume(value).is_ok()
        })
    }

    pub(crate) fn place(
        &mut self,
        rect: egui::Rect,
        clip: egui::Rect,
        scale: f32,
        owner: isize,
    ) -> Result<(), String> {
        let Some(video) = &self.video_window else {
            // An audio-only graph has no renderer to place; keep the shared popup hidden.
            unsafe { ShowWindow(self.window, SW_HIDE) };
            return Ok(());
        };
        super::place_window(self.window, rect, clip, scale, owner)?;
        let (width, height) = window_size(rect, scale);
        unsafe {
            video
                .SetWindowPosition(0, 0, width, height)
                .map_err(|error| format!("place video renderer: {}", hresult(&error)))
        }
    }

    pub(crate) fn hide(&mut self) {
        if let Some(video) = &self.video_window {
            unsafe { let _ = video.SetVisible(0); }
        }
        unsafe { ShowWindow(self.window, SW_HIDE) };
    }
}

impl Drop for DshowPlayer {
    fn drop(&mut self) {
        unsafe {
            let _ = self.control.Stop();
            if let Some(video) = &self.video_window {
                let _ = video.SetVisible(0);
            }
            ShowWindow(self.window, SW_HIDE);
        }
    }
}

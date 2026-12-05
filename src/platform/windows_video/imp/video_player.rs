//! Backend selection for video preview.

use std::path::Path;

/// Bundled LAV Filters handle every video format first; Windows Media Foundation is only a
/// fallback for sources LAV cannot render.
pub(crate) enum VideoPlayer {
    MediaFoundation(super::MfPlayer),
    DirectShow(super::directshow::DshowPlayer),
}

impl VideoPlayer {
    pub(crate) fn open(
        path: &Path,
        owner: isize,
        rect: egui::Rect,
        clip: egui::Rect,
        scale: f32,
    ) -> Result<Self, String> {
        match super::directshow::DshowPlayer::open(path, owner, rect, clip, scale) {
            Ok(player) => Ok(Self::DirectShow(player)),
            Err(lav_error) => match super::MfPlayer::open(path, owner, rect, clip, scale) {
                Ok(player) => Ok(Self::MediaFoundation(player)),
                Err(error) => Err(format!("lav: {lav_error}; media foundation: {error}")),
            },
        }
    }

    /// Media Foundation can report SRC_NOT_SUPPORTED asynchronously. Replace that player with
    /// LAV/DirectShow so the preview recovers instead of leaving only a cached thumbnail.
    pub(crate) fn fallback_to_lav(
        &mut self,
        path: &Path,
        owner: isize,
        rect: egui::Rect,
        clip: egui::Rect,
        scale: f32,
    ) -> Result<(), String> {
        if matches!(self, Self::DirectShow(_)) {
            return Ok(());
        }
        let mut player = super::directshow::DshowPlayer::open(path, owner, rect, clip, scale)?;
        // The preview loop will not report this replacement as a fresh open, so start playback
        // here before handing the player back to the UI.
        let _ = player.play();
        *self = Self::DirectShow(player);
        Ok(())
    }

    pub(crate) fn can_fallback_to_lav(&self) -> bool {
        matches!(
            self,
            Self::MediaFoundation(player) if player.failure().is_some()
        )
    }

    pub(crate) fn failure(&self) -> Option<u32> {
        match self {
            Self::MediaFoundation(player) => player.failure(),
            Self::DirectShow(_) => None,
        }
    }

    /// Audio-only LAV graphs have no renderer window to place over the preview icon.
    pub(crate) fn is_audio_only(&self) -> bool {
        match self {
            Self::MediaFoundation(_) => false,
            Self::DirectShow(player) => player.is_audio_only(),
        }
    }

    pub(crate) fn is_playing(&self) -> bool {
        match self {
            Self::MediaFoundation(player) => player.is_playing(),
            Self::DirectShow(player) => player.is_playing(),
        }
    }

    pub(crate) fn duration_secs(&self) -> f64 {
        match self {
            Self::MediaFoundation(player) => player.duration_secs(),
            Self::DirectShow(player) => player.duration_secs(),
        }
    }

    pub(crate) fn aspect_ratio(&self) -> f32 {
        match self {
            Self::MediaFoundation(player) => player.aspect_ratio(),
            Self::DirectShow(player) => player.aspect_ratio(),
        }
    }

    pub(crate) fn position_secs(&self) -> f64 {
        match self {
            Self::MediaFoundation(player) => player.position_secs(),
            Self::DirectShow(player) => player.position_secs(),
        }
    }

    pub(crate) fn poll(&mut self) {
        match self {
            Self::MediaFoundation(player) => player.poll(),
            Self::DirectShow(player) => player.poll(),
        }
    }

    pub(crate) fn play(&mut self) -> bool {
        match self {
            Self::MediaFoundation(player) => player.play(),
            Self::DirectShow(player) => player.play(),
        }
    }

    pub(crate) fn pause(&mut self) -> bool {
        match self {
            Self::MediaFoundation(player) => player.pause(),
            Self::DirectShow(player) => player.pause(),
        }
    }

    pub(crate) fn seek_secs(&mut self, seconds: f64) -> bool {
        match self {
            Self::MediaFoundation(player) => player.seek_secs(seconds),
            Self::DirectShow(player) => player.seek_secs(seconds),
        }
    }

    pub(crate) fn set_volume(&mut self, volume: f32) -> bool {
        match self {
            Self::MediaFoundation(player) => player.set_volume(volume),
            Self::DirectShow(player) => player.set_volume(volume),
        }
    }

    pub(crate) fn place(
        &mut self,
        rect: egui::Rect,
        clip: egui::Rect,
        scale: f32,
        owner: isize,
    ) -> Result<(), String> {
        match self {
            Self::MediaFoundation(player) => player.place(rect, clip, scale, owner),
            Self::DirectShow(player) => player.place(rect, clip, scale, owner),
        }
    }

    pub(crate) fn hide(&mut self) {
        match self {
            Self::MediaFoundation(player) => player.hide(),
            Self::DirectShow(player) => player.hide(),
        }
    }
}

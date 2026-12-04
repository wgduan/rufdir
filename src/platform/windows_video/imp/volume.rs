//! Read the default render endpoint volume so a new video preview starts at the system level.

use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

/// Scalar master volume of the default multimedia render endpoint, clamped to `0.0..=1.0`.
/// Falls back to full volume when no endpoint is available (for example on a headless machine).
pub(crate) fn system_volume() -> f32 {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            match CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) {
                Ok(value) => value,
                Err(_) => return 1.0,
            };
        let device = match enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
            Ok(value) => value,
            Err(_) => return 1.0,
        };
        let endpoint: IAudioEndpointVolume = match device.Activate(CLSCTX_ALL, None) {
            Ok(value) => value,
            Err(_) => return 1.0,
        };
        endpoint
            .GetMasterVolumeLevelScalar()
            .unwrap_or(1.0)
            .clamp(0.0, 1.0)
    }
}

//! QuickLook-style preview content loading.
//!
//! Text and source files are read directly (with a hard size cap); PDF and office documents are
//! reduced to text; images and videos use the Windows Shell thumbnail provider for the still frame.

use crate::prelude::*;
use crate::*;

const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
const MAX_IMAGE_EDGE: u32 = 1600;

pub(crate) enum PreviewData {
    Loading,
    Text {
        text: String,
        truncated: bool,
    },
    Image {
        rgba: Vec<u8>,
        width: usize,
        height: usize,
    },
    Video {
        rgba: Vec<u8>,
        width: usize,
        height: usize,
    },
    /// Audio files use the same playback engine and controls as video, but show an icon instead
    /// of a video surface.
    Audio,
    Document {
        kind: DocumentKind,
        sections: Vec<DocumentSection>,
        truncated: bool,
    },
    /// No inline preview: show a large icon with the file / folder details instead.
    Unsupported {
        name: String,
        is_dir: bool,
        kind: String,
        size: u64,
        modified: u64,
    },
}

impl PreviewData {
    /// Build the fallback shown for folders and file types with no inline preview.
    /// Runs on the background worker, so reading metadata here never blocks the UI thread.
    pub(crate) fn unsupported_for(path: &Path) -> Self {
        let metadata = fs::metadata(path).ok();
        let is_dir = metadata.as_ref().map_or(false, |meta| meta.is_dir());
        let size = metadata.as_ref().map_or(0, |meta| meta.len());
        let modified = metadata
            .as_ref()
            .and_then(|meta| meta.modified().ok())
            .map_or(0, |time| system_time_secs(Some(time)));
        let kind = if is_dir {
            crate::tr("Folder").to_string()
        } else {
            let ext = extension(path);
            if ext.is_empty() {
                crate::tr("File").to_string()
            } else {
                format!("{} {}", ext.to_uppercase(), crate::tr("File"))
            }
        };
        Self::Unsupported {
            name: title_of(path),
            is_dir,
            kind,
            size,
            modified,
        }
    }

    pub(crate) fn image_bytes(&self) -> Option<(&[u8], usize, usize)> {
        match self {
            Self::Image {
                rgba,
                width,
                height,
            }
            | Self::Video {
                rgba,
                width,
                height,
            } => Some((rgba.as_slice(), *width, *height)),
            _ => None,
        }
    }

    /// Resource key shown in the preview pane's status strip.
    pub(crate) fn status_key(&self) -> &'static str {
        match self {
            Self::Loading => "Loading preview...",
            Self::Text { .. } => "Text preview",
            Self::Image { .. } => "Image preview",
            Self::Video { .. } => "Video preview",
            Self::Audio => "Audio preview",
            Self::Document { kind, .. } => match kind {
                DocumentKind::Pdf => "PDF preview",
                _ => "Document preview",
            },
            Self::Unsupported { .. } => "No preview available for this file type",
        }
    }
}

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

/// Code/source/markup files that can be shown as plain text.
pub(crate) fn is_text_file(path: &Path) -> bool {
    let ext = extension(path);
    matches!(
        ext.as_str(),
        "txt"
            | "md"
            | "markdown"
            | "log"
            | "ini"
            | "cfg"
            | "conf"
            | "toml"
            | "yaml"
            | "yml"
            | "json"
            | "xml"
            | "html"
            | "htm"
            | "css"
            | "scss"
            | "js"
            | "jsx"
            | "ts"
            | "tsx"
            | "rs"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "cs"
            | "java"
            | "go"
            | "py"
            | "rb"
            | "php"
            | "swift"
            | "kt"
            | "lua"
            | "sh"
            | "bat"
            | "cmd"
            | "ps1"
            | "sql"
            | "csv"
            | "tsv"
            | "vue"
            | "svelte"
            | "dart"
            | "scala"
            | "groovy"
            | "pl"
            | "r"
            | "m"
            | "mm"
            | "f90"
            | "vb"
            | "asm"
            | "sol"
            | "graphql"
            | "gradle"
            | "cmake"
            | "properties"
            | "env"
            | "svg"
            | "lic"
            | "diff"
            | "patch"
    )
}

pub(crate) fn is_image_file(path: &Path) -> bool {
    let ext = extension(path);
    matches!(
        ext.as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "jpe"
            | "gif"
            | "bmp"
            | "webp"
            | "tif"
            | "tiff"
            | "ico"
            | "dds"
            | "tga"
            | "pnm"
            | "ppm"
            | "pgm"
            | "qoi"
    )
}

pub(crate) fn is_video_file(path: &Path) -> bool {
    let ext = extension(path);
    matches!(
        ext.as_str(),
        "mp4"
            | "m4v"
            | "mkv"
            | "mov"
            | "avi"
            | "wmv"
            | "flv"
            | "webm"
            | "mpg"
            | "mpeg"
            | "m2ts"
            | "mts"
            | "ts"
            | "3gp"
            | "ogv"
    )
}

/// Common audio formats handled by the bundled LAV filters (with Media Foundation as fallback).
pub(crate) fn is_audio_file(path: &Path) -> bool {
    let ext = extension(path);
    matches!(
        ext.as_str(),
        "mp3"
            | "mp2"
            | "mp1"
            | "wav"
            | "wave"
            | "flac"
            | "aac"
            | "m4a"
            | "wma"
            | "ogg"
            | "oga"
            | "opus"
            | "aiff"
            | "aif"
            | "aifc"
            | "ape"
            | "mid"
            | "midi"
            | "amr"
            | "au"
            | "caf"
            | "wv"
            | "dsf"
            | "dff"
    )
}

fn load_text(path: &Path) -> Option<PreviewData> {
    let bytes = fs::read(path).ok()?;
    // A NUL byte in the first sample means a binary payload (DLL/EXE/...); decoding it as text
    // would only produce replacement-character garbage.
    if bytes[..bytes.len().min(4096)].contains(&0) {
        return None;
    }
    let truncated = bytes.len() > MAX_TEXT_BYTES;
    let slice = if truncated {
        &bytes[..MAX_TEXT_BYTES]
    } else {
        &bytes
    };
    Some(PreviewData::Text {
        text: String::from_utf8_lossy(slice).into_owned(),
        truncated,
    })
}

fn load_thumbnail(path: &Path, video: bool) -> Option<PreviewData> {
    let (rgba, width, height) = windows_thumbnail::thumbnail_rgba(path, MAX_IMAGE_EDGE)?;
    Some(if video {
        PreviewData::Video {
            rgba,
            width,
            height,
        }
    } else {
        PreviewData::Image {
            rgba,
            width,
            height,
        }
    })
}

/// Runs on a background worker: never call from the UI thread (Shell thumbnail calls can block).
pub(crate) fn load(path: &Path) -> PreviewData {
    if is_text_file(path) {
        return load_text(path)
            .unwrap_or_else(|| PreviewData::unsupported_for(path));
    }
    if is_image_file(path) {
        return load_thumbnail(path, false)
            .unwrap_or_else(|| PreviewData::unsupported_for(path));
    }
    if is_pdf_file(path) {
        return preview_document::load_pdf(path).unwrap_or_else(|| {
            windows_thumbnail::thumbnail_only_rgba(path, MAX_IMAGE_EDGE)
                .map(|(rgba, width, height)| PreviewData::Image {
                    rgba,
                    width,
                    height,
                })
                .unwrap_or_else(|| PreviewData::unsupported_for(path))
        });
    }
    if is_office_file(path) {
        return preview_document::load_office(path)
            .unwrap_or_else(|| PreviewData::unsupported_for(path));
    }
    if is_video_file(path) {
        // Always keep recognized videos in the video branch so the playback controls and
        // progress bar are rendered even when the Shell cannot produce a first-frame thumbnail.
        return load_thumbnail(path, true).unwrap_or(PreviewData::Video {
            rgba: Vec::new(),
            width: 0,
            height: 0,
        });
    }
    if is_audio_file(path) {
        // Audio has no still frame to show; the preview pane draws the shell icon and lets the
        // shared playback controls drive the same engine used by video.
        return PreviewData::Audio;
    }
    // Unknown extension: only a real shell thumbnail counts as a preview. The shell's small
    // fallback icon (DLLs, executables, ...) is not content -- show the icon + file details
    // instead. Binary payloads must not be decoded into text garbage either.
    if let Some((rgba, width, height)) =
        windows_thumbnail::thumbnail_only_rgba(path, MAX_IMAGE_EDGE)
    {
        return PreviewData::Image {
            rgba,
            width,
            height,
        };
    }
    load_text(path).unwrap_or_else(|| PreviewData::unsupported_for(path))
}

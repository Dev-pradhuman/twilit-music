//! Pure-Rust audio metadata and cover-art extraction via `lofty`.

use crate::LibraryError;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::PictureType;
use lofty::tag::{Accessor, ItemKey};
use std::fs;
use std::path::Path;
use twilit_core::AudioFormat;

const SUPPORTED_EXTENSIONS: &[&str] = &["mp3", "flac", "wav", "m4a", "ogg", "opus", "aac"];

/// Parsed audio tags, stream properties, and optional cover-art image bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedMetadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: Option<String>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub duration_ms: u64,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub format: AudioFormat,
    pub cover_art_bytes: Option<Vec<u8>>,
}

/// Returns `true` when `path` has a supported v0.1 audio extension (case-insensitive).
#[must_use]
pub fn is_supported_audio_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    SUPPORTED_EXTENSIONS.contains(&lower.as_str())
}

/// Maps a file's extension into a canonical `AudioFormat`.
#[must_use]
pub fn audio_format_from_path(path: &Path) -> AudioFormat {
    path.extension()
        .and_then(|e| e.to_str())
        .and_then(|ext| ext.parse::<AudioFormat>().ok())
        .unwrap_or(AudioFormat::Unknown)
}

/// Extracts tags, audio stream properties, and optional cover artwork using `lofty`.
///
/// Missing tags fall back cleanly to the filename stem (`title`), `"Unknown Artist"`, and
/// `"Unknown Album"`. Never modifies user audio files.
pub fn extract_metadata(path: &Path) -> Result<ExtractedMetadata, LibraryError> {
    let _meta = fs::metadata(path)?;
    let fallback_title = fallback_title_from_path(path);
    let format = audio_format_from_path(path);

    let tagged = match lofty::read_from_path(path) {
        Ok(file) => file,
        Err(err) => {
            tracing::debug!(
                path = %path.display(),
                error = %err,
                "lofty tag read failed; falling back to filename metadata"
            );
            return Ok(fallback_metadata(fallback_title, format, 0, None, None));
        }
    };

    let props = tagged.properties();
    let duration_ms = u64::try_from(props.duration().as_millis()).unwrap_or(u64::MAX);
    let bitrate_kbps = props.audio_bitrate();
    let sample_rate_hz = props.sample_rate();

    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let Some(tag) = tag else {
        return Ok(fallback_metadata(
            fallback_title,
            format,
            duration_ms,
            bitrate_kbps,
            sample_rate_hz,
        ));
    };

    let title = clean_non_empty(tag.title().as_deref()).unwrap_or(fallback_title);
    let artist =
        clean_non_empty(tag.artist().as_deref()).unwrap_or_else(|| "Unknown Artist".to_owned());
    let album =
        clean_non_empty(tag.album().as_deref()).unwrap_or_else(|| "Unknown Album".to_owned());
    let album_artist = clean_non_empty(tag.get_string(ItemKey::AlbumArtist));
    let track_number = tag.track();
    let disc_number = tag.disk();
    let genre = clean_non_empty(tag.genre().as_deref());
    let year = tag
        .date()
        .map(|ts| u32::from(ts.year))
        .filter(|&y| y > 0)
        .or_else(|| parse_year_fallback(tag.get_string(ItemKey::Year)))
        .or_else(|| parse_year_fallback(tag.get_string(ItemKey::RecordingDate)));

    let pictures = tag.pictures();
    let cover_art_bytes = pictures
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| pictures.first())
        .map(|p| p.data().to_vec());

    Ok(ExtractedMetadata {
        title,
        artist,
        album,
        album_artist,
        track_number,
        disc_number,
        genre,
        year,
        duration_ms,
        bitrate_kbps,
        sample_rate_hz,
        format,
        cover_art_bytes,
    })
}

fn fallback_title_from_path(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown Track")
        .to_owned()
}

fn clean_non_empty(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn parse_year_fallback(raw: Option<&str>) -> Option<u32> {
    let clean = raw?.trim();
    let digits = clean.get(..4).unwrap_or(clean);
    digits.parse::<u32>().ok().filter(|&y| y > 0)
}

fn fallback_metadata(
    title: String,
    format: AudioFormat,
    duration_ms: u64,
    bitrate_kbps: Option<u32>,
    sample_rate_hz: Option<u32>,
) -> ExtractedMetadata {
    ExtractedMetadata {
        title,
        artist: "Unknown Artist".to_owned(),
        album: "Unknown Album".to_owned(),
        album_artist: None,
        track_number: None,
        disc_number: None,
        genre: None,
        year: None,
        duration_ms,
        bitrate_kbps,
        sample_rate_hz,
        format,
        cover_art_bytes: None,
    }
}

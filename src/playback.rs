//! Media file classification, MPRIS identity, and timestamp formatting.

use std::{path::Path, time::Duration};

use meridian_toolkit::video::MprisIdentity;

const SUBTITLE_EXTENSIONS: &[&str] = &["srt", "vtt", "ass", "ssa"];

/// Builds the MPRIS2 identity advertised on the session bus for Reel.
pub fn mpris_identity(desktop_entry: &str) -> MprisIdentity {
    MprisIdentity::new("Reel", desktop_entry)
}

/// Formats a media duration as `m:ss` (or `h:mm:ss` when one hour or longer).
pub fn format_duration(duration: Duration) -> String {
    let total_secs = duration.as_secs();
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Reports whether `path` has a supported subtitle file extension.
pub fn is_subtitle_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            SUBTITLE_EXTENSIONS
                .iter()
                .any(|cand| ext.eq_ignore_ascii_case(cand))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_formatting_handles_minutes_and_hours() {
        assert_eq!(format_duration(Duration::ZERO), "0:00");
        assert_eq!(format_duration(Duration::from_secs(9)), "0:09");
        assert_eq!(format_duration(Duration::from_secs(75)), "1:15");
        assert_eq!(format_duration(Duration::from_secs(3661)), "1:01:01");
    }

    #[test]
    fn subtitle_extension_check_matches_supported_formats() {
        assert!(is_subtitle_path(Path::new("/clips/movie.srt")));
        assert!(is_subtitle_path(Path::new("/clips/movie.VTT")));
        assert!(is_subtitle_path(Path::new("/clips/movie.ass")));
        assert!(is_subtitle_path(Path::new("/clips/movie.ssa")));
        assert!(!is_subtitle_path(Path::new("/clips/movie.mkv")));
    }
}

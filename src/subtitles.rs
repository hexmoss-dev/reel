//! Sidecar subtitle discovery, ASS-to-plain-text conversion, and embedded
//! Matroska/MP4 text track extraction.

mod mkv;
mod mp4;

use std::{
    borrow::Cow,
    fmt::Write as _,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::Duration,
};

use rustix::fs::{Mode, OFlags};

use crate::{playback::is_subtitle_path, tr};

const MAX_SUBTITLE_FILE_BYTES: u64 = 8 << 20;
const ISOBMFF_TOP_BOXES: &[[u8; 4]] = &[
    *b"ftyp", *b"moov", *b"mdat", *b"free", *b"skip", *b"wide", *b"pnot", *b"styp", *b"pdin",
    *b"uuid", *b"meta", *b"moof",
];

/// Subtitle track ready to be registered with `VideoPlayer::add_subtitles`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedSubtitle {
    pub label: String,
    pub language: Option<String>,
    pub content: String,
}

/// Sidecar subtitle file discovered beside a local video file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredSubtitle {
    pub path: PathBuf,
    pub label: String,
    pub language: Option<String>,
}

/// A timed plain-text subtitle cue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlainCue {
    pub start: Duration,
    pub end: Duration,
    pub text: String,
}

/// Discovers sidecar subtitle files (`.srt`, `.vtt`, `.ass`, `.ssa`) beside `video_path`.
pub fn discover_sidecar_subtitles(video_path: &Path) -> Vec<DiscoveredSubtitle> {
    let Some(parent) = video_path.parent() else {
        return Vec::new();
    };
    let Some(stem) = video_path.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return Vec::new();
    };

    let mut exact = Vec::new();
    let mut suffixed = Vec::new();
    let prefix = format!("{stem}.");

    for entry in entries.flatten() {
        let path = entry.path();
        if !is_subtitle_path(&path) {
            continue;
        }
        let is_regular = entry
            .file_type()
            .is_ok_and(|kind| kind.is_file() || (kind.is_symlink() && path.is_file()));
        if !is_regular {
            continue;
        }
        let Some(cand_stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if cand_stem == stem {
            let label = filename_label(&path, None);
            exact.push(DiscoveredSubtitle {
                path,
                label,
                language: None,
            });
        } else if let Some(rest) = cand_stem.strip_prefix(&prefix) {
            let language = extract_language_tag(rest);
            let label = filename_label(&path, Some(rest));
            suffixed.push(DiscoveredSubtitle {
                path,
                label,
                language,
            });
        }
    }

    exact.sort_by(|a, b| a.path.cmp(&b.path));
    suffixed.sort_by(|a, b| a.path.cmp(&b.path));
    exact.extend(suffixed);
    exact
}

fn open_regular_nonblock(path: &Path) -> io::Result<(fs::File, fs::Metadata)> {
    let fd = rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(io::Error::from)?;
    let file = fs::File::from(fd);
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", path.display()),
        ));
    }
    Ok((file, meta))
}

/// Reads and normalizes an external subtitle file from disk.
///
/// # Errors
/// Returns an [`io::Error`] if the file cannot be opened, is not a regular file,
/// exceeds [`MAX_SUBTITLE_FILE_BYTES`], or cannot be read.
pub fn load_subtitle_file(path: &Path, label_override: Option<&str>) -> io::Result<LoadedSubtitle> {
    let (file, meta) = open_regular_nonblock(path)?;
    if meta.len() > MAX_SUBTITLE_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "subtitle file exceeds {MAX_SUBTITLE_FILE_BYTES} bytes: {}",
                path.display()
            ),
        ));
    }
    let cap = usize::try_from(meta.len().min(MAX_SUBTITLE_FILE_BYTES)).unwrap_or(0);
    let mut bytes = Vec::with_capacity(cap);
    file.take(MAX_SUBTITLE_FILE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SUBTITLE_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "subtitle file exceeds {MAX_SUBTITLE_FILE_BYTES} bytes: {}",
                path.display()
            ),
        ));
    }
    let raw = String::from_utf8_lossy(&bytes);
    let content = normalize_subtitle_text(Some(path), &raw);
    let label = label_override
        .filter(|s| !s.trim().is_empty())
        .map_or_else(|| filename_label(path, None), str::to_owned);
    let language = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|stem| stem.rsplit_once('.').map(|(_, tag)| tag))
        .and_then(extract_language_tag);
    Ok(LoadedSubtitle {
        label,
        language,
        content,
    })
}

/// Loads sidecar subtitle files discovered beside `video_path`.
pub fn load_sidecar_subtitles(video_path: &Path) -> Vec<LoadedSubtitle> {
    let mut tracks = Vec::new();
    for sidecar in discover_sidecar_subtitles(video_path) {
        match load_subtitle_file(&sidecar.path, Some(&sidecar.label)) {
            Ok(mut loaded) => {
                if loaded.language.is_none() {
                    loaded.language = sidecar.language;
                }
                tracks.push(loaded);
            }
            Err(error) => {
                tracing::debug!(
                    "cannot read sidecar subtitle {}: {error}",
                    sidecar.path.display()
                );
            }
        }
    }
    tracks
}

/// Extracts embedded text subtitle tracks from a local MKV or MP4 container.
pub fn extract_embedded_subtitles(video_path: &Path) -> Vec<LoadedSubtitle> {
    let Ok((mut file, _)) = open_regular_nonblock(video_path) else {
        return Vec::new();
    };
    let mut header = [0_u8; 8];
    if file.read_exact(&mut header).is_err() {
        return Vec::new();
    }
    let mut reader = std::io::BufReader::with_capacity(64 * 1024, file);
    if header[..4] == [0x1A, 0x45, 0xDF, 0xA3] {
        mkv::extract_from_reader(&mut reader).unwrap_or_default()
    } else if ISOBMFF_TOP_BOXES.iter().any(|kind| header[4..8] == *kind) {
        mp4::extract_from_reader(&mut reader).unwrap_or_default()
    } else {
        Vec::new()
    }
}

fn normalize_line_endings(raw: &str) -> Cow<'_, str> {
    let bytes = raw.as_bytes();
    let has_bare_cr = bytes
        .iter()
        .enumerate()
        .any(|(idx, &byte)| byte == b'\r' && bytes.get(idx + 1) != Some(&b'\n'));
    if has_bare_cr {
        Cow::Owned(raw.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(raw)
    }
}

/// Converts ASS/SSA or SRT/VTT subtitle text into clean `WebVTT`/`SubRip` text
/// with ASS styling tags stripped to plain text.
pub fn normalize_subtitle_text(path: Option<&Path>, raw: &str) -> String {
    let stripped = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let is_ass_ext = path
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ass") || ext.eq_ignore_ascii_case("ssa"));
    if is_ass_ext || stripped.trim_start().starts_with("[Script Info]") {
        return parse_ass_to_vtt(stripped);
    }
    let normalized = normalize_line_endings(stripped);
    let mut out = String::with_capacity(normalized.len());
    for line in normalized.lines() {
        let trimmed = line.trim();
        if trimmed.contains("-->") || trimmed.starts_with("WEBVTT") || trimmed.is_empty() {
            out.push_str(line);
        } else if !line.contains(['{', '\\']) {
            out.push_str(trimmed);
        } else {
            append_stripped_ass_tags(line, &mut out);
        }
        out.push('\n');
    }
    out
}

/// Strips ASS/SSA override blocks (`{...}`), drawing commands (`\p1`..`\p0`),
/// and converts ASS line-break/space escapes (`\N`, `\n`, `\h`) to plain text.
pub fn strip_ass_tags(raw: &str) -> String {
    if !raw.contains(['{', '\\']) {
        if !raw.contains('\n') {
            return raw.trim().to_owned();
        }
        let mut out = String::with_capacity(raw.len());
        append_trimmed_non_empty_lines(raw, &mut out);
        return out;
    }
    let mut out = String::with_capacity(raw.len());
    append_stripped_ass_tags(raw, &mut out);
    out
}

fn append_stripped_ass_tags(raw: &str, out: &mut String) {
    let mut scratch = String::with_capacity(raw.len());
    let mut rest = raw;
    let mut drawing = false;

    while !rest.is_empty() {
        if let Some(after_brace) = rest.strip_prefix('{') {
            if let Some(end) = after_brace.find('}') {
                let tag_body = &after_brace[..end];
                update_drawing_mode(tag_body, &mut drawing);
                rest = &after_brace[end + 1..];
                continue;
            }
            break;
        }
        let next_brace = rest.find('{').unwrap_or(rest.len());
        let chunk = &rest[..next_brace];
        if !drawing {
            append_ass_escapes(chunk, &mut scratch);
        }
        rest = &rest[next_brace..];
    }

    append_trimmed_non_empty_lines(&scratch, out);
}

fn append_trimmed_non_empty_lines(src: &str, out: &mut String) {
    let mut first = true;
    for line in src.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if !first {
            out.push('\n');
        }
        out.push_str(line);
        first = false;
    }
}

fn update_drawing_mode(tag_body: &str, drawing: &mut bool) {
    let mut tail = tag_body;
    while let Some(pos) = tail.find("\\p") {
        let after = &tail[pos + 2..];
        let first = after.as_bytes().first().copied();
        if first == Some(b'0') {
            *drawing = false;
        } else if first.is_some_and(|b| b.is_ascii_digit()) {
            *drawing = true;
        }
        tail = after;
    }
}

fn append_ass_escapes(chunk: &str, out: &mut String) {
    let mut chars = chunk.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.peek().copied() {
                Some('N' | 'n') => {
                    let _ = chars.next();
                    out.push('\n');
                }
                Some('h') => {
                    let _ = chars.next();
                    out.push(' ');
                }
                _ => out.push(ch),
            }
        } else {
            out.push(ch);
        }
    }
}

/// Parses an ASS/SSA script into plain-text `WebVTT`.
pub fn parse_ass_to_vtt(raw: &str) -> String {
    let normalized = normalize_line_endings(raw);
    let mut in_events = false;
    let mut start_col: Option<usize> = None;
    let mut end_col: Option<usize> = None;
    let mut text_col: Option<usize> = None;
    let mut cues = Vec::new();

    for line in normalized.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_events = trimmed.eq_ignore_ascii_case("[Events]");
            continue;
        }
        if !in_events {
            continue;
        }
        if let Some(format_spec) = trimmed.strip_prefix("Format:") {
            let cols: Vec<&str> = format_spec.split(',').map(str::trim).collect();
            start_col = cols.iter().position(|c| c.eq_ignore_ascii_case("Start"));
            end_col = cols.iter().position(|c| c.eq_ignore_ascii_case("End"));
            text_col = cols.iter().position(|c| c.eq_ignore_ascii_case("Text"));
            continue;
        }
        if let Some(dialogue) = trimmed.strip_prefix("Dialogue:")
            && let Some(cue) = parse_ass_dialogue(
                dialogue,
                start_col.unwrap_or(1),
                end_col.unwrap_or(2),
                text_col.unwrap_or(9),
            )
        {
            cues.push(cue);
        }
    }
    cues_to_vtt(&cues)
}

fn parse_ass_dialogue(
    dialogue: &str,
    start_col: usize,
    end_col: usize,
    text_col: usize,
) -> Option<PlainCue> {
    let mut start_field = None;
    let mut end_field = None;
    let mut text_field = None;
    for (idx, field) in dialogue.splitn(text_col + 1, ',').enumerate() {
        if idx == start_col {
            start_field = Some(field);
        }
        if idx == end_col {
            end_field = Some(field);
        }
        if idx == text_col {
            text_field = Some(field);
        }
    }
    let start = parse_ass_time(start_field?.trim())?;
    let end = parse_ass_time(end_field?.trim())?;
    let plain = strip_ass_tags(text_field?);
    if end <= start || plain.is_empty() {
        return None;
    }
    Some(PlainCue {
        start,
        end,
        text: plain,
    })
}

/// Parses an ASS timestamp (`H:MM:SS.cc`).
fn parse_ass_time(raw: &str) -> Option<Duration> {
    let (clock, frac) = raw.split_once('.')?;
    let mut parts = clock.split(':');
    let hours: u64 = parts.next()?.parse().ok()?;
    let minutes: u64 = parts.next()?.parse().ok()?;
    let seconds: u64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || minutes > 59 || seconds > 59 {
        return None;
    }
    let millis: u64 = match frac.len() {
        1 => frac.parse::<u64>().ok()? * 100,
        2 => frac.parse::<u64>().ok()? * 10,
        3 => frac.parse::<u64>().ok()?,
        _ => return None,
    };
    let total_secs = hours
        .checked_mul(3600)?
        .checked_add(minutes * 60 + seconds)?;
    Some(Duration::from_secs(total_secs) + Duration::from_millis(millis))
}

/// Converts a slice of [`PlainCue`] items into `WebVTT` text.
pub(crate) fn cues_to_vtt(cues: &[PlainCue]) -> String {
    let mut vtt = String::with_capacity(8 + cues.len().saturating_mul(64));
    vtt.push_str("WEBVTT\n\n");
    for cue in cues {
        let trimmed = cue.text.trim();
        if cue.end <= cue.start || trimmed.is_empty() {
            continue;
        }
        write_vtt_timestamp(&mut vtt, cue.start);
        vtt.push_str(" --> ");
        write_vtt_timestamp(&mut vtt, cue.end);
        vtt.push('\n');
        vtt.push_str(trimmed);
        vtt.push_str("\n\n");
    }
    vtt
}

/// Formats a [`Duration`] as `HH:MM:SS.mmm` for `WebVTT`.
fn write_vtt_timestamp(out: &mut String, duration: Duration) {
    let total_millis = duration.as_millis();
    let millis = total_millis % 1000;
    let total_secs = total_millis / 1000;
    let seconds = total_secs % 60;
    let minutes = (total_secs / 60) % 60;
    let hours = total_secs / 3600;
    let _ = write!(out, "{hours:02}:{minutes:02}:{seconds:02}.{millis:03}");
}

fn extract_language_tag(suffix: &str) -> Option<String> {
    let candidate = suffix.split('.').rev().find(|part| {
        let len = part.len();
        (2..=3).contains(&len) && part.bytes().all(|b| b.is_ascii_alphabetic())
    })?;
    Some(candidate.to_ascii_lowercase())
}

fn filename_label(path: &Path, suffix: Option<&str>) -> String {
    if let Some(suffix) = suffix
        && !suffix.trim().is_empty()
    {
        return suffix.to_owned();
    }
    path.file_name()
        .and_then(|name| name.to_str())
        .map_or_else(|| tr!("fallback-subtitles-label"), str::to_owned)
}

pub(crate) fn format_track_label(
    name: Option<&str>,
    language: Option<&str>,
    index: usize,
) -> String {
    match (
        name.filter(|s| !s.trim().is_empty()),
        language.filter(|s| !s.trim().is_empty() && *s != "und"),
    ) {
        (Some(name), Some(lang)) if !name.eq_ignore_ascii_case(lang) => {
            format!("{name} ({lang})")
        }
        (Some(name), _) => name.to_owned(),
        (None, Some(lang)) => lang.to_owned(),
        (None, None) => tr!("fallback-track-label", index = index + 1),
    }
}

#[cfg(test)]
mod tests;

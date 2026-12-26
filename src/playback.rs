//! Media file classification, folder scanning, MPRIS identity, and timestamp formatting.

use std::{
    cmp::Ordering,
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use meridian_toolkit::video::MprisIdentity;

const MAX_FOLDER_DEPTH: usize = 8;
const SUBTITLE_EXTENSIONS: &[&str] = &["srt", "vtt", "ass", "ssa"];
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "mov", "avi", "ts", "m2ts", "mts", "flv", "ogv", "3gp", "wmv",
    "mpg", "mpeg", "m3u8", "m3u",
];

/// File chooser filter patterns covering `video/*`, HLS playlist MIME types,
/// and explicit globs for every extension in [`VIDEO_EXTENSIONS`].
pub fn video_chooser_patterns() -> Vec<String> {
    let mut patterns = Vec::with_capacity(VIDEO_EXTENSIONS.len() + 3);
    patterns.push("video/*".to_owned());
    patterns.push("application/vnd.apple.mpegurl".to_owned());
    patterns.push("application/x-mpegurl".to_owned());
    patterns.extend(VIDEO_EXTENSIONS.iter().map(|ext| format!("*.{ext}")));
    patterns
}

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
    has_extension(path, SUBTITLE_EXTENSIONS)
}

/// Reports whether `path` has a supported video file extension.
pub fn is_video_path(path: &Path) -> bool {
    has_extension(path, VIDEO_EXTENSIONS)
}

/// Returns the first playable video file found in `folder` in deterministic
/// natural filename order, recursing into subdirectories with symlink-cycle protection.
pub fn first_video_in_folder(folder: &Path) -> Option<PathBuf> {
    let mut visited = HashSet::new();
    find_first_video(folder, 0, &mut visited)
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| extensions.iter().any(|cand| ext.eq_ignore_ascii_case(cand)))
}

#[cfg(unix)]
type DirKey = (u64, u64);
#[cfg(not(unix))]
type DirKey = PathBuf;

#[cfg(unix)]
fn dir_identity(path: &Path) -> Option<DirKey> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::metadata(path).ok()?;
    Some((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn dir_identity(path: &Path) -> Option<DirKey> {
    fs::canonicalize(path).ok()
}

const MAX_SCANNED_DIRS: usize = 1024;
const MAX_SCANNED_ENTRIES: usize = 50_000;

struct ScanBudget {
    dirs_left: usize,
    entries_left: usize,
}

fn find_first_video(dir: &Path, depth: usize, visited: &mut HashSet<DirKey>) -> Option<PathBuf> {
    let mut budget = ScanBudget {
        dirs_left: MAX_SCANNED_DIRS,
        entries_left: MAX_SCANNED_ENTRIES,
    };
    find_first_video_bounded(dir, depth, visited, &mut budget)
}

fn find_first_video_bounded(
    dir: &Path,
    depth: usize,
    visited: &mut HashSet<DirKey>,
    budget: &mut ScanBudget,
) -> Option<PathBuf> {
    if depth > MAX_FOLDER_DEPTH || budget.dirs_left == 0 || budget.entries_left == 0 {
        return None;
    }
    if let Some(key) = dir_identity(dir)
        && !visited.insert(key)
    {
        return None;
    }
    budget.dirs_left -= 1;
    let entries = fs::read_dir(dir).ok()?;
    let mut videos = Vec::new();
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        if budget.entries_left == 0 {
            break;
        }
        budget.entries_left -= 1;
        if entry.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            subdirs.push(path);
        } else if kind.is_file() {
            if is_video_path(&path) {
                videos.push(path);
            }
        } else if kind.is_symlink() {
            if path.is_dir() {
                subdirs.push(path);
            } else if is_video_path(&path) && path.is_file() {
                videos.push(path);
            }
        }
    }
    if let Some(first) = videos.into_iter().min_by(|a, b| natural_path_cmp(a, b)) {
        return Some(first);
    }
    subdirs.sort_by(|a, b| natural_path_cmp(a, b));
    subdirs
        .into_iter()
        .find_map(|subdir| find_first_video_bounded(&subdir, depth + 1, visited, budget))
}

fn natural_path_cmp(left: &Path, right: &Path) -> Ordering {
    let left_name = file_name_lossy(left);
    let right_name = file_name_lossy(right);
    natural_str_cmp(&left_name, &right_name).then_with(|| left.cmp(right))
}

fn file_name_lossy(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn natural_str_cmp(left: &str, right: &str) -> Ordering {
    let mut a = left.as_bytes();
    let mut b = right.as_bytes();
    while !a.is_empty() && !b.is_empty() {
        if a[0].is_ascii_digit() && b[0].is_ascii_digit() {
            let (num_a, rest_a) = split_digits(a);
            let (num_b, rest_b) = split_digits(b);
            let cmp = cmp_digit_runs(num_a, num_b);
            if cmp != Ordering::Equal {
                return cmp;
            }
            a = rest_a;
            b = rest_b;
        } else {
            let cmp = a[0].to_ascii_lowercase().cmp(&b[0].to_ascii_lowercase());
            if cmp != Ordering::Equal {
                return cmp;
            }
            a = &a[1..];
            b = &b[1..];
        }
    }
    a.len().cmp(&b.len())
}

fn split_digits(bytes: &[u8]) -> (&[u8], &[u8]) {
    let len = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    bytes.split_at(len)
}

fn trim_leading_zeros(run: &[u8]) -> &[u8] {
    let zeros = run.iter().take_while(|&&byte| byte == b'0').count();
    &run[zeros..]
}

fn cmp_digit_runs(left: &[u8], right: &[u8]) -> Ordering {
    let a = trim_leading_zeros(left);
    let b = trim_leading_zeros(right);
    a.len()
        .cmp(&b.len())
        .then_with(|| a.cmp(b))
        .then_with(|| left.len().cmp(&right.len()))
}

#[cfg(test)]
mod tests;

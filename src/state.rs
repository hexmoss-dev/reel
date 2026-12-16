//! Recent files and URLs, saved resume timestamps, and JSON state persistence
//! under `$XDG_STATE_HOME/io.github.meridian_de.reel/state.json`.

use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

static SAVE_LOCK: Mutex<()> = Mutex::new(());
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

use meridian_desktop::Target as OpenTarget;
use serde::{Deserialize, Serialize};

use crate::tr;

const STATE_VERSION: u32 = 1;
const MAX_RECENTS: usize = 24;
/// Positions earlier than this are treated as the beginning of the video.
pub const MIN_RESUME_SECS: u64 = 3;
/// Remaining time threshold below which playback is treated as finished.
const NEAR_END_MARGIN_SECS: u64 = 5;
/// Fraction of total duration beyond which playback is treated as finished.
const NEAR_END_FRACTION: f64 = 0.95;

/// A local file or remote URL that Reel can open and remember.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MediaSource {
    File { path: PathBuf },
    Url { url: String },
}

impl MediaSource {
    /// Converts a desktop [`OpenTarget`] into a [`MediaSource`].
    pub fn from_open_target(target: &OpenTarget) -> Option<Self> {
        match target {
            OpenTarget::Path(path) => Some(Self::File { path: path.clone() }),
            OpenTarget::Uri(uri) => Self::parse_text(uri),
        }
    }

    /// Parses user-supplied text (URL, `file://` URI, or local path).
    pub fn parse_text(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(path) = meridian_desktop::exec::path_of_uri(trimmed) {
            return Some(Self::File { path });
        }
        if is_http_url(trimmed) {
            return Some(Self::Url {
                url: trimmed.to_owned(),
            });
        }
        if trimmed.starts_with('/') {
            return Some(Self::File {
                path: PathBuf::from(trimmed),
            });
        }
        None
    }

    /// Best-effort display title derived from the filename or URL path.
    pub fn fallback_title(&self) -> String {
        match self {
            Self::File { path } => path
                .file_stem()
                .or_else(|| path.file_name())
                .and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .map_or_else(|| tr!("fallback-video-title"), str::to_owned),
            Self::Url { url } => title_from_url(url),
        }
    }

    /// Secondary location label shown under the title in the start page list.
    pub fn location_label(&self) -> String {
        match self {
            Self::File { path } => path
                .parent()
                .map(|dir| dir.display().to_string())
                .unwrap_or_default(),
            Self::Url { url } => url_host(url).unwrap_or_else(|| url.clone()),
        }
    }

    /// Reports whether this source is a remote URL.
    pub fn is_url(&self) -> bool {
        matches!(self, Self::Url { .. })
    }

    /// Returns the local filesystem path if this source is a file.
    pub fn as_path(&self) -> Option<&Path> {
        match self {
            Self::File { path } => Some(path.as_path()),
            Self::Url { .. } => None,
        }
    }
}

/// One entry in the persisted start-page recent list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentItem {
    pub source: MediaSource,
    pub title: String,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub last_opened_unix: u64,
}

impl RecentItem {
    /// Saved resume timestamp if non-zero.
    pub fn resume_position(&self) -> Option<Duration> {
        (self.position_ms > 0).then(|| Duration::from_millis(self.position_ms))
    }
}

/// Persisted application state stored in `state.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReelState {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub recents: Vec<RecentItem>,
}

const fn default_version() -> u32 {
    STATE_VERSION
}

const fn default_volume() -> f32 {
    1.0
}

impl Default for ReelState {
    fn default() -> Self {
        Self {
            version: STATE_VERSION,
            volume: 1.0,
            muted: false,
            recents: Vec::new(),
        }
    }
}

impl ReelState {
    /// Loads persisted state from `path`, returning defaults if absent or invalid.
    pub fn load(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        match serde_json::from_str::<Self>(&raw) {
            Ok(mut state) => {
                state.volume = if state.volume.is_finite() {
                    state.volume.clamp(0.0, 1.0)
                } else {
                    1.0
                };
                state.recents.truncate(MAX_RECENTS);
                state
            }
            Err(error) => {
                tracing::warn!("ignoring unreadable state at {}: {error}", path.display());
                Self::default()
            }
        }
    }

    /// Writes state atomically and durably to `path`, creating parent folders as needed.
    pub fn save(&self, path: &Path) {
        let _guard = SAVE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(parent) = path.parent() else {
            return;
        };
        if let Err(error) = fs::create_dir_all(parent) {
            tracing::warn!("cannot create state folder {}: {error}", parent.display());
            return;
        }
        let Ok(json) = serde_json::to_vec_pretty(self) else {
            return;
        };
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!("state.{}.{seq}.tmp", std::process::id()));
        if let Err(error) = write_and_sync(&tmp, &json) {
            let _ = fs::remove_file(&tmp);
            tracing::warn!("cannot write state file {}: {error}", tmp.display());
            return;
        }
        if let Err(error) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            tracing::warn!("cannot replace state file {}: {error}", path.display());
        }
    }

    /// Looks up the saved resume position for `source`.
    pub fn resume_position(&self, source: &MediaSource) -> Duration {
        self.recents
            .iter()
            .find(|item| &item.source == source)
            .map_or(Duration::ZERO, |item| {
                Duration::from_millis(item.position_ms)
            })
    }

    /// Inserts or promotes `source` at the top of the recent list, keeping any
    /// saved resume timestamp until playback records a different position.
    pub fn record_open(&mut self, source: &MediaSource, title: &str) {
        let now = unix_now();
        let display_title = if title.trim().is_empty() {
            source.fallback_title()
        } else {
            title.trim().to_owned()
        };
        if let Some(idx) = self.recents.iter().position(|item| &item.source == source) {
            let mut existing = self.recents.remove(idx);
            existing.title = display_title;
            existing.last_opened_unix = now;
            self.recents.insert(0, existing);
        } else {
            self.recents.insert(
                0,
                RecentItem {
                    source: source.clone(),
                    title: display_title,
                    position_ms: 0,
                    duration_ms: 0,
                    last_opened_unix: now,
                },
            );
            self.recents.truncate(MAX_RECENTS);
        }
    }

    /// Updates saved resume progress for `source`, resetting to zero when
    /// playback finishes near the end or barely started.
    pub fn record_progress(
        &mut self,
        source: &MediaSource,
        title: &str,
        position: Duration,
        duration: Duration,
        ended: bool,
    ) {
        let saved_ms = effective_resume_ms(position, duration, ended);
        let duration_ms = u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
        if let Some(item) = self.recents.iter_mut().find(|item| &item.source == source) {
            if !title.trim().is_empty() {
                title.trim().clone_into(&mut item.title);
            }
            item.position_ms = saved_ms;
            if duration_ms > 0 {
                item.duration_ms = duration_ms;
            }
            item.last_opened_unix = unix_now();
        } else {
            self.recents.insert(
                0,
                RecentItem {
                    source: source.clone(),
                    title: if title.trim().is_empty() {
                        source.fallback_title()
                    } else {
                        title.trim().to_owned()
                    },
                    position_ms: saved_ms,
                    duration_ms,
                    last_opened_unix: unix_now(),
                },
            );
            self.recents.truncate(MAX_RECENTS);
        }
    }

    /// Removes a single recent item by source.
    pub fn remove_recent(&mut self, source: &MediaSource) -> bool {
        let before = self.recents.len();
        self.recents.retain(|item| &item.source != source);
        self.recents.len() != before
    }

    /// Clears all recent items while preserving volume and mute settings.
    pub fn clear_recents(&mut self) {
        self.recents.clear();
    }
}

/// Computes the resume timestamp in milliseconds, resetting to `0` near the
/// start or end of the video.
pub fn effective_resume_ms(position: Duration, duration: Duration, ended: bool) -> u64 {
    if ended {
        return 0;
    }
    if position < Duration::from_secs(MIN_RESUME_SECS) {
        return 0;
    }
    if !duration.is_zero() {
        let remaining = duration.saturating_sub(position);
        let fraction = position.as_secs_f64() / duration.as_secs_f64();
        if remaining <= Duration::from_secs(NEAR_END_MARGIN_SECS) || fraction >= NEAR_END_FRACTION {
            return 0;
        }
    }
    u64::try_from(position.as_millis()).unwrap_or(u64::MAX)
}

fn write_and_sync(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

struct SaverQueue {
    pending: Option<ReelState>,
    writing: bool,
    closed: bool,
}

struct SaverShared {
    queue: Mutex<SaverQueue>,
    cv: Condvar,
}

/// Ordered background writer for `state.json` that coalesces rapid updates and
/// guarantees newer snapshots never race behind older ones.
pub struct StateSaver {
    path: PathBuf,
    shared: Option<Arc<SaverShared>>,
    worker: Option<JoinHandle<()>>,
}

impl StateSaver {
    /// Spawns a single background writer thread targeting `path`. Falls back to
    /// inline writes if thread creation fails.
    pub fn background(path: PathBuf) -> Self {
        let shared = Arc::new(SaverShared {
            queue: Mutex::new(SaverQueue {
                pending: None,
                writing: false,
                closed: false,
            }),
            cv: Condvar::new(),
        });
        let worker_shared = Arc::clone(&shared);
        let worker_path = path.clone();
        match thread::Builder::new()
            .name("reel-state-saver".to_owned())
            .spawn(move || run_saver_loop(&worker_shared, &worker_path))
        {
            Ok(handle) => Self {
                path,
                shared: Some(shared),
                worker: Some(handle),
            },
            Err(error) => {
                tracing::warn!("cannot spawn state saver thread: {error}");
                Self {
                    path,
                    shared: None,
                    worker: None,
                }
            }
        }
    }

    /// Writes snapshots synchronously on the caller's thread (used in tests).
    #[cfg(test)]
    pub fn inline(path: PathBuf) -> Self {
        Self {
            path,
            shared: None,
            worker: None,
        }
    }

    /// Enqueues `snapshot`, replacing any not-yet-started older snapshot.
    pub fn save_async(&self, snapshot: ReelState) {
        let Some(shared) = &self.shared else {
            snapshot.save(&self.path);
            return;
        };
        let mut guard = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
        guard.pending = Some(snapshot);
        shared.cv.notify_all();
    }

    /// Enqueues `snapshot` and waits until the writer finishes persisting it.
    pub fn save_sync(&self, snapshot: ReelState) {
        let Some(shared) = &self.shared else {
            snapshot.save(&self.path);
            return;
        };
        let mut guard = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
        guard.pending = Some(snapshot);
        shared.cv.notify_all();
        while guard.pending.is_some() || guard.writing {
            guard = shared
                .cv
                .wait(guard)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for StateSaver {
    fn drop(&mut self) {
        if let Some(shared) = &self.shared {
            let mut guard = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
            guard.closed = true;
            shared.cv.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn run_saver_loop(shared: &SaverShared, path: &Path) {
    loop {
        let next = {
            let mut guard = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
            while guard.pending.is_none() && !guard.closed {
                guard = shared
                    .cv
                    .wait(guard)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            if let Some(snapshot) = guard.pending.take() {
                guard.writing = true;
                snapshot
            } else {
                break;
            }
        };
        next.save(path);
        let mut guard = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
        guard.writing = false;
        shared.cv.notify_all();
    }
}

fn is_http_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn url_host(url: &str) -> Option<String> {
    let after_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.split_once("://").map(|(_, rest)| rest))?;
    let host = after_scheme.split(['/', '?', '#']).next()?;
    (!host.is_empty()).then(|| host.to_owned())
}

fn title_from_url(url: &str) -> String {
    let clean = url.split(['?', '#']).next().unwrap_or(url);
    if let Some(after_scheme) = clean.split_once("://").map(|(_, rest)| rest)
        && let Some((_, path)) = after_scheme.split_once('/')
        && let Some(segment) = path.rsplit('/').find(|part| !part.is_empty())
    {
        return segment.to_owned();
    }
    url_host(url).unwrap_or_else(|| url.to_owned())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_resume_resets_near_start_near_end_and_on_eof() {
        let ten_min = Duration::from_mins(10);
        assert_eq!(
            effective_resume_ms(Duration::from_secs(2), ten_min, false),
            0
        );
        assert_eq!(
            effective_resume_ms(Duration::from_mins(2), ten_min, false),
            120_000
        );
        assert_eq!(
            effective_resume_ms(Duration::from_secs(575), ten_min, false),
            0
        );
        assert_eq!(
            effective_resume_ms(Duration::from_secs(596), ten_min, false),
            0
        );
        assert_eq!(
            effective_resume_ms(Duration::from_mins(2), ten_min, true),
            0
        );
    }

    #[test]
    fn state_persists_recents_resume_and_handles_remove_and_clear() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("io.github.meridian_de.reel/state.json");

        let file_src = MediaSource::File {
            path: PathBuf::from("/videos/sample.mkv"),
        };
        let url_src = MediaSource::Url {
            url: "https://example.org/watch/clip.mp4".to_owned(),
        };

        let mut state = ReelState {
            volume: 0.75,
            muted: true,
            ..ReelState::default()
        };
        state.record_open(&file_src, "Sample Movie");
        state.record_progress(
            &file_src,
            "Sample Movie",
            Duration::from_secs(95),
            Duration::from_mins(10),
            false,
        );
        state.record_open(&url_src, "Clip");
        state.save(&path);

        let loaded = ReelState::load(&path);
        assert!((loaded.volume - 0.75).abs() < 1e-6);
        assert!(loaded.muted);
        assert_eq!(loaded.recents.len(), 2);
        assert_eq!(loaded.recents[0].source, url_src);
        assert_eq!(loaded.recents[1].source, file_src);
        assert_eq!(loaded.resume_position(&file_src), Duration::from_secs(95));

        let mut updated = loaded;
        updated.record_progress(
            &file_src,
            "Sample Movie",
            Duration::from_secs(598),
            Duration::from_mins(10),
            false,
        );
        assert_eq!(updated.resume_position(&file_src), Duration::ZERO);

        assert!(updated.remove_recent(&url_src));
        assert_eq!(updated.recents.len(), 1);
        updated.clear_recents();
        assert_eq!(updated.recents, Vec::new());
    }

    #[test]
    fn parse_text_recognizes_paths_file_uris_and_http_urls() {
        assert_eq!(
            MediaSource::parse_text("  https://media.example.org/live.m3u8  "),
            Some(MediaSource::Url {
                url: "https://media.example.org/live.m3u8".to_owned()
            })
        );
        assert_eq!(
            MediaSource::parse_text("file:///tmp/my%20clip.mp4"),
            Some(MediaSource::File {
                path: PathBuf::from("/tmp/my clip.mp4")
            })
        );
        assert_eq!(
            MediaSource::parse_text("/tmp/demo.mkv"),
            Some(MediaSource::File {
                path: PathBuf::from("/tmp/demo.mkv")
            })
        );
        assert_eq!(MediaSource::parse_text("not a url"), None);
    }

    #[test]
    fn load_recovers_from_corrupt_state_json() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        fs::write(&path, "{not json").unwrap();
        let state = ReelState::load(&path);
        assert_eq!(state, ReelState::default());
    }

    #[test]
    fn state_saver_persists_latest_snapshot_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let saver = StateSaver::background(path.clone());
        let src = MediaSource::File {
            path: PathBuf::from("/videos/ordered.mkv"),
        };

        for step in 1..=20_u64 {
            let mut snapshot = ReelState::default();
            snapshot.record_open(&src, "Ordered");
            snapshot.record_progress(
                &src,
                "Ordered",
                Duration::from_secs(step * 10),
                Duration::from_mins(20),
                false,
            );
            saver.save_async(snapshot);
        }

        let mut final_state = ReelState::default();
        final_state.record_open(&src, "Ordered");
        final_state.record_progress(
            &src,
            "Ordered",
            Duration::from_mins(7),
            Duration::from_mins(20),
            false,
        );
        saver.save_sync(final_state);

        let loaded = ReelState::load(&path);
        assert_eq!(loaded.resume_position(&src), Duration::from_mins(7));
    }
}

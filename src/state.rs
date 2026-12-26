//! Recent files and URLs, saved resume timestamps, and JSON state persistence
//! under `$XDG_STATE_HOME/org.hexmoss.Reel/state.json`.

use std::{
    fs::{self, File, OpenOptions},
    io::{Read as _, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[cfg(target_os = "linux")]
use std::os::unix::fs::OpenOptionsExt as _;

static SAVE_LOCK: Mutex<()> = Mutex::new(());
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

use meridian_desktop::Target as OpenTarget;
use serde::{Deserialize, Serialize};

use crate::tr;

const STATE_VERSION: u32 = 1;
const MAX_RECENTS: usize = 24;
/// Bounds temporary filename retries when replacing `state.json`.
const MAX_TMP_ATTEMPTS: usize = 64;
/// Caps persisted state reads so a corrupted or adversarial file cannot
/// exhaust memory at startup.
pub const MAX_STATE_BYTES: u64 = 1024 * 1024;
/// Linux `O_NONBLOCK` flag so opening a FIFO returns immediately before `fstat` rejects it.
#[cfg(target_os = "linux")]
const O_NONBLOCK: i32 = {
    #[cfg(any(target_arch = "mips", target_arch = "mips64"))]
    {
        0x0080
    }
    #[cfg(any(target_arch = "sparc", target_arch = "sparc64"))]
    {
        0x4000
    }
    #[cfg(not(any(
        target_arch = "mips",
        target_arch = "mips64",
        target_arch = "sparc",
        target_arch = "sparc64"
    )))]
    {
        0o4000
    }
};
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
    /// Loads persisted state from `path`, returning defaults if absent,
    /// non-regular, larger than [`MAX_STATE_BYTES`], or invalid.
    pub fn load(path: &Path) -> Self {
        Self::load_bounded(path, MAX_STATE_BYTES)
    }

    fn load_bounded(path: &Path, max_bytes: u64) -> Self {
        let mut open = OpenOptions::new();
        open.read(true);
        #[cfg(target_os = "linux")]
        open.custom_flags(O_NONBLOCK);
        let Ok(file) = open.open(path) else {
            return Self::default();
        };
        let Ok(meta) = file.metadata() else {
            return Self::default();
        };
        if !meta.is_file() {
            tracing::warn!("ignoring non-regular state file at {}", path.display());
            return Self::default();
        }
        if meta.len() > max_bytes {
            tracing::warn!(
                "ignoring oversized state file at {} ({} bytes > {max_bytes})",
                path.display(),
                meta.len()
            );
            return Self::default();
        }
        let initial_cap = usize::try_from(meta.len().min(max_bytes)).unwrap_or(0);
        let mut bytes = Vec::with_capacity(initial_cap);
        if let Err(error) = file
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut bytes)
        {
            tracing::warn!("ignoring unreadable state at {}: {error}", path.display());
            return Self::default();
        }
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > max_bytes {
            tracing::warn!(
                "ignoring oversized state file at {} (> {max_bytes} bytes)",
                path.display()
            );
            return Self::default();
        }
        match serde_json::from_slice::<Self>(&bytes) {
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
        let tmp = match write_temp_exclusive(parent, &json) {
            Ok(tmp) => tmp,
            Err(error) => {
                tracing::warn!("cannot write state file in {}: {error}", parent.display());
                return;
            }
        };
        if let Err(error) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            tracing::warn!("cannot replace state file {}: {error}", path.display());
            return;
        }
        if let Ok(dir) = File::open(parent) {
            let _ = dir.sync_all();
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

fn write_temp_exclusive(parent: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let pid = std::process::id();
    for _ in 0..MAX_TMP_ATTEMPTS {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!("state.{pid}.{seq}.tmp"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(target_os = "linux")]
        options.mode(0o600);
        match options.open(&tmp) {
            Ok(mut file) => {
                let result = file.write_all(bytes).and_then(|()| file.sync_all());
                if let Err(error) = result {
                    let _ = fs::remove_file(&tmp);
                    return Err(error);
                }
                return Ok(tmp);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "exhausted temporary state file names",
    ))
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
mod tests;

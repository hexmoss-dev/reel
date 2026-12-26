//! URL classification and asynchronous `yt-dlp` stream resolution.

mod formats;

use std::{
    io::{self, Read},
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::process::CommandExt,
    },
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use meridian_toolkit::video::{QualityOption, StreamHeaders, StreamOptions};
use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use rustix::process::{Pid, PidfdFlags, Signal, kill_process_group, pidfd_open};

use crate::{playback::VIDEO_EXTENSIONS, tr};

pub use formats::parse_yt_dlp_json;
#[cfg(test)]
use formats::{MAX_CUSTOM_HEADERS, headers_from_map, is_managed_header};

/// Timeout applied to external `yt-dlp` resolution subprocesses.
pub const YT_DLP_TIMEOUT: Duration = Duration::from_secs(25);
const YT_DLP_FORMAT_SELECTOR: &str = "bestvideo[protocol^=http][protocol!=http_dash_segments]+bestaudio[protocol^=http][protocol!=http_dash_segments]/best[ext=mp4]/best[protocol*=m3u8]/best";

/// Cooperative cancellation handle backed by an `AtomicBool` and a Linux
/// `eventfd` so kernel `poll` wakes immediately when cancellation is requested.
pub struct ResolveCancel {
    canceled: AtomicBool,
    wake_fd: Option<OwnedFd>,
}

impl Default for ResolveCancel {
    fn default() -> Self {
        Self::new()
    }
}

impl ResolveCancel {
    pub fn new() -> Self {
        let wake_fd = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK).ok();
        Self {
            canceled: AtomicBool::new(false),
            wake_fd,
        }
    }

    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::Release);
        if let Some(fd) = &self.wake_fd {
            let _ = rustix::io::write(fd, &1_u64.to_ne_bytes());
        }
    }

    pub fn is_canceled(&self) -> bool {
        self.canceled.load(Ordering::Acquire)
    }

    fn wake_fd(&self) -> Option<BorrowedFd<'_>> {
        self.wake_fd.as_ref().map(AsFd::as_fd)
    }
}

/// How an HTTP(S) URL should be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlKind {
    DirectMedia,
    WebPage,
}

/// Errors returned when validating or resolving a media URL.
#[derive(Debug, Clone, thiserror::Error)]
pub enum UrlError {
    #[error("unsupported URL: expected http:// or https://")]
    UnsupportedScheme,
    #[error("URL is missing a host name")]
    MissingHost,
    #[error("yt-dlp is not installed; install yt-dlp to open web video links")]
    YtDlpNotInstalled,
    #[error("yt-dlp timed out after {} seconds", .0.as_secs())]
    YtDlpTimeout(Duration),
    #[error("URL resolution canceled")]
    Canceled,
    #[error("yt-dlp failed: {0}")]
    YtDlpFailed(String),
    #[error("could not parse yt-dlp output: {0}")]
    InvalidJson(String),
    #[error("no playable stream found for this URL")]
    NoPlayableStream,
}

impl UrlError {
    /// Localized message suitable for display on the error page.
    pub fn localized(&self) -> String {
        match self {
            Self::UnsupportedScheme => tr!("error-url-unsupported-scheme"),
            Self::MissingHost => tr!("error-url-missing-host"),
            Self::YtDlpNotInstalled => tr!("error-yt-dlp-not-installed"),
            Self::YtDlpTimeout(duration) => {
                tr!("error-yt-dlp-timeout", seconds = duration.as_secs())
            }
            Self::Canceled => tr!("error-url-canceled"),
            Self::YtDlpFailed(error) => tr!("error-yt-dlp-failed", error = error.clone()),
            Self::InvalidJson(error) => tr!("error-yt-dlp-invalid-json", error = error.clone()),
            Self::NoPlayableStream => tr!("error-url-no-playable-stream"),
        }
    }
}

/// Remote subtitle track discovered through `yt-dlp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteSubtitle {
    pub url: String,
    pub label: String,
    pub language: Option<String>,
}

/// Playable stream metadata extracted from `yt-dlp --dump-single-json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedStream {
    pub title: String,
    pub stream_url: String,
    pub audio_url: Option<String>,
    pub headers: StreamHeaders,
    pub qualities: Vec<QualityOption>,
    pub initial_quality: usize,
    pub subtitles: Vec<RemoteSubtitle>,
}

impl ResolvedStream {
    /// Builds [`StreamOptions`] carrying headers, title, companion audio URL,
    /// qualities, and resume offset.
    pub fn to_stream_options(&self, resume_at: Duration) -> StreamOptions {
        let mut options = StreamOptions::new()
            .title(self.title.clone())
            .start_at(resume_at);
        options.headers = self.headers.clone();
        if let Some(audio_url) = &self.audio_url {
            options = options.audio_url(audio_url.clone());
        }
        if self.qualities.len() > 1 {
            options = options.qualities(self.qualities.clone(), self.initial_quality);
        }
        options
    }
}

/// Validates an HTTP(S) URL and classifies direct media streams versus web pages.
///
/// # Errors
/// Returns [`UrlError::UnsupportedScheme`] or [`UrlError::MissingHost`] on invalid input.
pub fn classify_url(raw: &str) -> Result<UrlKind, UrlError> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = if lower.starts_with("https://") {
        &trimmed["https://".len()..]
    } else if lower.starts_with("http://") {
        &trimmed["http://".len()..]
    } else {
        return Err(UrlError::UnsupportedScheme);
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if host.is_empty() || host.starts_with(':') {
        return Err(UrlError::MissingHost);
    }
    let path = rest
        .split(['?', '#'])
        .next()
        .and_then(|before_query| before_query.split_once('/'))
        .map_or("", |(_, path)| path);
    let has_direct_ext = path
        .rsplit('/')
        .next()
        .and_then(|segment| segment.rsplit_once('.'))
        .is_some_and(|(_, ext)| {
            VIDEO_EXTENSIONS
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        });
    if has_direct_ext {
        Ok(UrlKind::DirectMedia)
    } else {
        Ok(UrlKind::WebPage)
    }
}

/// Resolves a web video URL via `yt-dlp` off the main thread with a hard timeout
/// and cooperative cancellation.
///
/// # Errors
/// Returns a [`UrlError`] if `yt-dlp` is missing, canceled, times out, exits
/// non-zero, or yields no playable stream.
pub fn resolve_with_yt_dlp(
    url: &str,
    timeout: Duration,
    cancel: &ResolveCancel,
) -> Result<ResolvedStream, UrlError> {
    if cancel.is_canceled() {
        return Err(UrlError::Canceled);
    }
    let _ = classify_url(url)?;
    let mut command = Command::new("yt-dlp");
    command.args([
        "--no-playlist",
        "--dump-single-json",
        "--no-warnings",
        "-f",
        YT_DLP_FORMAT_SELECTOR,
        "--",
        url,
    ]);
    let (status, stdout, stderr) = run_command_with_timeout(&mut command, timeout, cancel)?;

    if !status.success() {
        let message = first_error_line(&stderr)
            .unwrap_or_else(|| format!("exit status {}", status.code().unwrap_or(-1)));
        return Err(UrlError::YtDlpFailed(message));
    }
    let text = String::from_utf8_lossy(&stdout);
    parse_yt_dlp_json(&text)
}

fn run_command_with_timeout(
    command: &mut Command,
    timeout: Duration,
    cancel: &ResolveCancel,
) -> Result<(std::process::ExitStatus, Vec<u8>, Vec<u8>), UrlError> {
    let mut child = command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| map_spawn_error(&error))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_thread = thread::spawn(move || read_pipe_bounded(stdout_pipe, 16 << 20));
    let stderr_thread = thread::spawn(move || read_pipe_bounded(stderr_pipe, 256 << 10));

    let wait_result = wait_with_timeout(&mut child, timeout, cancel);
    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();
    let status = wait_result?;

    Ok((status, stdout, stderr))
}

fn map_spawn_error(error: &io::Error) -> UrlError {
    if error.kind() == io::ErrorKind::NotFound {
        UrlError::YtDlpNotInstalled
    } else {
        UrlError::YtDlpFailed(error.to_string())
    }
}

fn abort_child(
    child: &mut std::process::Child,
    error: UrlError,
) -> Result<std::process::ExitStatus, UrlError> {
    let _ = kill_process_group(Pid::from_child(child), Signal::KILL);
    let _ = child.kill();
    let _ = child.wait();
    Err(error)
}

fn wait_with_timeout(
    child: &mut std::process::Child,
    timeout: Duration,
    cancel: &ResolveCancel,
) -> Result<std::process::ExitStatus, UrlError> {
    let deadline = Instant::now() + timeout;
    if cancel.is_canceled() {
        return abort_child(child, UrlError::Canceled);
    }
    match child.try_wait() {
        Ok(Some(status)) => return Ok(status),
        Ok(None) => {}
        Err(error) => return abort_child(child, UrlError::YtDlpFailed(error.to_string())),
    }
    let pidfd = match pidfd_open(Pid::from_child(child), PidfdFlags::NONBLOCK) {
        Ok(fd) => fd,
        Err(error) => {
            if let Ok(Some(status)) = child.try_wait() {
                return Ok(status);
            }
            return abort_child(
                child,
                UrlError::YtDlpFailed(io::Error::from(error).to_string()),
            );
        }
    };

    loop {
        if cancel.is_canceled() {
            return abort_child(child, UrlError::Canceled);
        }
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(error) => return abort_child(child, UrlError::YtDlpFailed(error.to_string())),
        }
        let Some(remaining) = deadline
            .checked_duration_since(Instant::now())
            .filter(|dur| !dur.is_zero())
        else {
            return abort_child(child, UrlError::YtDlpTimeout(timeout));
        };
        let ts = Timespec::try_from(remaining).unwrap_or(Timespec {
            tv_sec: i64::MAX,
            tv_nsec: 0,
        });
        let poll_res = if let Some(wake_fd) = cancel.wake_fd() {
            let mut fds = [
                PollFd::new(&pidfd, PollFlags::IN),
                PollFd::new(&wake_fd, PollFlags::IN),
            ];
            poll(&mut fds, Some(&ts))
        } else {
            let mut fds = [PollFd::new(&pidfd, PollFlags::IN)];
            poll(&mut fds, Some(&ts))
        };
        match poll_res {
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(error) => {
                return abort_child(
                    child,
                    UrlError::YtDlpFailed(io::Error::from(error).to_string()),
                );
            }
        }
    }
}

fn read_pipe_bounded<R: Read>(pipe: Option<R>, limit: u64) -> Vec<u8> {
    let Some(pipe) = pipe else {
        return Vec::new();
    };
    let mut buf = Vec::new();
    if let Err(error) = pipe.take(limit).read_to_end(&mut buf) {
        tracing::debug!("yt-dlp pipe read interrupted: {error}");
    }
    buf
}

fn first_error_line(stderr: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(stderr);
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| {
            line.strip_prefix("ERROR:")
                .map_or(line, str::trim)
                .to_owned()
        })
}

#[cfg(test)]
mod tests;

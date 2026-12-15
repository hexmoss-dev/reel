//! URL classification and asynchronous `yt-dlp` stream resolution.

use std::{
    collections::BTreeSet,
    io::{self, Read},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use meridian_toolkit::video::{QualityOption, StreamHeaders, StreamOptions};
use serde::Deserialize;

use crate::tr;

/// Timeout applied to external `yt-dlp` resolution subprocesses.
pub const YT_DLP_TIMEOUT: Duration = Duration::from_secs(25);
const MAX_REMOTE_SUBTITLES: usize = 12;
const DIRECT_EXTENSIONS: &[&str] = &["mp4", "m4v", "mkv", "webm", "mov", "m3u8", "m3u", "ts"];

/// How an HTTP(S) URL should be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlKind {
    DirectMedia,
    WebPage,
}

/// Errors returned when validating or resolving a media URL.
#[derive(Debug, thiserror::Error)]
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
    pub headers: StreamHeaders,
    pub qualities: Vec<QualityOption>,
    pub initial_quality: usize,
    pub subtitles: Vec<RemoteSubtitle>,
}

impl ResolvedStream {
    /// Builds [`StreamOptions`] carrying headers, title, qualities, and resume offset.
    pub fn to_stream_options(&self, resume_at: Duration) -> StreamOptions {
        let mut options = StreamOptions::new()
            .title(self.title.clone())
            .start_at(resume_at);
        options.headers = self.headers.clone();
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
            DIRECT_EXTENSIONS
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
    cancel: &AtomicBool,
) -> Result<ResolvedStream, UrlError> {
    if cancel.load(Ordering::Acquire) {
        return Err(UrlError::Canceled);
    }
    let _ = classify_url(url)?;
    let mut child = Command::new("yt-dlp")
        .args([
            "--no-playlist",
            "--dump-single-json",
            "--no-warnings",
            "-f",
            "best[ext=mp4]/best[protocol*=m3u8]/best",
            "--",
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| map_spawn_error(&error))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_thread = thread::spawn(move || read_pipe_bounded(stdout_pipe, 16 << 20));
    let stderr_thread = thread::spawn(move || read_pipe_bounded(stderr_pipe, 256 << 10));

    let status = wait_with_timeout(&mut child, timeout, cancel)?;
    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();

    if !status.success() {
        let message = first_error_line(&stderr)
            .unwrap_or_else(|| format!("exit status {}", status.code().unwrap_or(-1)));
        return Err(UrlError::YtDlpFailed(message));
    }
    let text = String::from_utf8_lossy(&stdout);
    parse_yt_dlp_json(&text)
}

fn map_spawn_error(error: &io::Error) -> UrlError {
    if error.kind() == io::ErrorKind::NotFound {
        UrlError::YtDlpNotInstalled
    } else {
        UrlError::YtDlpFailed(error.to_string())
    }
}

fn wait_with_timeout(
    child: &mut std::process::Child,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<std::process::ExitStatus, UrlError> {
    let deadline = Instant::now() + timeout;
    loop {
        if cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(UrlError::Canceled);
        }
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(UrlError::YtDlpTimeout(timeout));
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(error) => return Err(UrlError::YtDlpFailed(error.to_string())),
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

/// Parses `yt-dlp -j` / `--dump-single-json` output into a [`ResolvedStream`].
///
/// # Errors
/// Returns [`UrlError::InvalidJson`] or [`UrlError::NoPlayableStream`] when
/// the payload is malformed or contains no supported muxed or HLS stream.
pub fn parse_yt_dlp_json(raw: &str) -> Result<ResolvedStream, UrlError> {
    let doc: YtDlpDoc =
        serde_json::from_str(raw).map_err(|err| UrlError::InvalidJson(err.to_string()))?;
    let qualities = collect_compatible_qualities(&doc.formats);
    let (stream_url, headers, qualities, initial_quality) =
        select_stream(&doc, qualities).ok_or(UrlError::NoPlayableStream)?;
    let subtitles = collect_remote_subtitles(&doc.subtitles);
    let title = doc
        .title
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| tr!("fallback-stream-title"));

    Ok(ResolvedStream {
        title,
        stream_url,
        headers,
        qualities,
        initial_quality,
        subtitles,
    })
}

fn select_stream(
    doc: &YtDlpDoc,
    qualities: Vec<QualityOption>,
) -> Option<(String, StreamHeaders, Vec<QualityOption>, usize)> {
    if let Some(url) = doc.url.as_deref().filter(|u| is_http(u)) {
        if let Some(initial) = qualities.iter().position(|opt| opt.url == url) {
            return Some((
                url.to_owned(),
                headers_from_map(doc.http_headers.as_ref()),
                qualities,
                initial,
            ));
        }
        return Some((
            url.to_owned(),
            headers_from_map(doc.http_headers.as_ref()),
            Vec::new(),
            0,
        ));
    }
    let best_idx = qualities.len().checked_sub(1)?;
    let best_url = qualities.get(best_idx)?.url.clone();
    let headers = doc
        .formats
        .iter()
        .find(|fmt| fmt.url.as_deref() == Some(best_url.as_str()))
        .and_then(|fmt| fmt.http_headers.as_ref())
        .or(doc.http_headers.as_ref());
    Some((best_url, headers_from_map(headers), qualities, best_idx))
}

fn collect_compatible_qualities(formats: &[YtDlpFormat]) -> Vec<QualityOption> {
    let mut candidates: Vec<(u32, u64, QualityOption)> = formats
        .iter()
        .filter(|fmt| is_compatible_format(fmt))
        .filter_map(|fmt| {
            let url = fmt.url.as_deref().filter(|u| is_http(u))?;
            let height = fmt.height.unwrap_or(0);
            let width = fmt.width.unwrap_or(0);
            let bitrate = fmt
                .tbr
                .filter(|v| v.is_finite() && *v > 0.0)
                .map_or(0, |kbps| (kbps * 1000.0) as u64);
            let label = format_quality_label(fmt, height);
            let mut option = QualityOption::new(label, url);
            if width > 0 && height > 0 {
                option = option.resolution(width, height);
            }
            if bitrate > 0 {
                option = option.bandwidth(bitrate);
            }
            Some((height, bitrate, option))
        })
        .collect();
    candidates.sort_by_key(|(height, bitrate, _)| (*height, *bitrate));

    let mut seen_labels = BTreeSet::new();
    let mut deduped = Vec::new();
    for (_, _, option) in candidates.into_iter().rev() {
        if seen_labels.insert(option.label.clone()) {
            deduped.push(option);
        }
    }
    deduped.reverse();
    deduped
}

fn is_compatible_format(fmt: &YtDlpFormat) -> bool {
    let Some(url) = fmt.url.as_deref() else {
        return false;
    };
    if !is_http(url) {
        return false;
    }
    let protocol = fmt.protocol.as_deref().unwrap_or("");
    let ext = fmt.ext.as_deref().unwrap_or("");
    let is_hls = protocol.contains("m3u8") || ext.eq_ignore_ascii_case("m3u8");
    let has_video = fmt.vcodec.as_deref().is_some_and(|v| v != "none");
    let has_audio = fmt.acodec.as_deref().is_some_and(|a| a != "none");
    if is_hls {
        return has_video || fmt.vcodec.is_none();
    }
    let supported_ext = matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp4" | "m4v" | "mkv" | "webm" | "mov"
    );
    supported_ext && has_video && has_audio
}

fn format_quality_label(fmt: &YtDlpFormat, height: u32) -> String {
    if height > 0 {
        return format!("{height}p");
    }
    if let Some(note) = fmt.format_note.as_deref().filter(|s| !s.is_empty()) {
        return note.to_owned();
    }
    fmt.format_id
        .clone()
        .unwrap_or_else(|| tr!("fallback-stream-title"))
}

fn headers_from_map(raw: Option<&std::collections::BTreeMap<String, String>>) -> StreamHeaders {
    let mut headers = StreamHeaders::default();
    let Some(raw) = raw else {
        return headers;
    };
    for (name, value) in raw {
        if name.eq_ignore_ascii_case("user-agent") {
            headers.user_agent = Some(value.clone());
        } else if name.eq_ignore_ascii_case("referer") {
            headers.referer = Some(value.clone());
        } else {
            headers.custom.push((name.clone(), value.clone()));
        }
    }
    headers
}

fn collect_remote_subtitles(
    map: &std::collections::BTreeMap<String, Vec<YtDlpSubtitle>>,
) -> Vec<RemoteSubtitle> {
    let mut out = Vec::new();
    for (lang, variants) in map {
        if out.len() >= MAX_REMOTE_SUBTITLES {
            break;
        }
        let picked = variants
            .iter()
            .find(|sub| {
                sub.ext
                    .as_deref()
                    .is_some_and(|e| e.eq_ignore_ascii_case("vtt"))
            })
            .or_else(|| {
                variants.iter().find(|sub| {
                    sub.ext
                        .as_deref()
                        .is_some_and(|e| e.eq_ignore_ascii_case("srt"))
                })
            });
        if let Some(sub) = picked
            && let Some(url) = sub.url.as_deref().filter(|u| is_http(u))
        {
            let label = sub
                .name
                .as_deref()
                .filter(|name| !name.is_empty())
                .map_or_else(|| lang.clone(), str::to_owned);
            out.push(RemoteSubtitle {
                url: url.to_owned(),
                label,
                language: Some(lang.clone()),
            });
        }
    }
    out
}

fn is_http(url: &str) -> bool {
    url.get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://"))
        || url
            .get(..8)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
}

#[derive(Deserialize)]
struct YtDlpDoc {
    title: Option<String>,
    url: Option<String>,
    http_headers: Option<std::collections::BTreeMap<String, String>>,
    #[serde(default)]
    formats: Vec<YtDlpFormat>,
    #[serde(default)]
    subtitles: std::collections::BTreeMap<String, Vec<YtDlpSubtitle>>,
}

#[derive(Deserialize)]
struct YtDlpFormat {
    format_id: Option<String>,
    format_note: Option<String>,
    url: Option<String>,
    ext: Option<String>,
    protocol: Option<String>,
    vcodec: Option<String>,
    acodec: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    tbr: Option<f64>,
    http_headers: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Deserialize)]
struct YtDlpSubtitle {
    url: Option<String>,
    ext: Option<String>,
    name: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_url_distinguishes_direct_media_pages_and_invalid_urls() {
        assert_eq!(
            classify_url("https://cdn.example.org/clips/movie.mp4?token=1").unwrap(),
            UrlKind::DirectMedia
        );
        assert_eq!(
            classify_url("https://stream.example.org/live/master.m3u8").unwrap(),
            UrlKind::DirectMedia
        );
        assert_eq!(
            classify_url("https://video.example.org/watch?v=abc123").unwrap(),
            UrlKind::WebPage
        );
        assert_eq!(
            classify_url("HTTPS://cdn.example.org/clips/movie.mp4").unwrap(),
            UrlKind::DirectMedia
        );
        assert!(matches!(
            classify_url("ftp://example.org/video.mp4"),
            Err(UrlError::UnsupportedScheme)
        ));
        assert!(matches!(
            classify_url("https:///no-host"),
            Err(UrlError::MissingHost)
        ));
    }

    #[test]
    fn parse_yt_dlp_json_extracts_title_headers_qualities_and_subtitles() {
        let json = r#"{
            "title": "Mountain Dawn",
            "thumbnail": "https://img.example.org/thumb.jpg",
            "http_headers": {
                "User-Agent": "ReelTest/1.0",
                "Referer": "https://video.example.org/",
                "X-Token": "abc"
            },
            "formats": [
                {
                    "format_id": "137",
                    "url": "https://cdn.example.org/video-only.mp4",
                    "ext": "mp4",
                    "vcodec": "avc1",
                    "acodec": "none",
                    "width": 1920,
                    "height": 1080,
                    "tbr": 4000.0
                },
                {
                    "format_id": "18",
                    "url": "https://cdn.example.org/360p.mp4",
                    "ext": "mp4",
                    "vcodec": "avc1",
                    "acodec": "mp4a",
                    "width": 640,
                    "height": 360,
                    "tbr": 700.0
                },
                {
                    "format_id": "22",
                    "url": "https://cdn.example.org/720p.mp4",
                    "ext": "mp4",
                    "vcodec": "avc1",
                    "acodec": "mp4a",
                    "width": 1280,
                    "height": 720,
                    "tbr": 2200.0
                }
            ],
            "subtitles": {
                "en": [
                    {"ext": "json3", "url": "https://cdn.example.org/en.json3"},
                    {"ext": "vtt", "url": "https://cdn.example.org/en.vtt", "name": "English"}
                ],
                "uk": [
                    {"ext": "srt", "url": "https://cdn.example.org/uk.srt", "name": "Ukrainian"}
                ]
            }
        }"#;

        let resolved = parse_yt_dlp_json(json).expect("parses yt-dlp json");
        assert_eq!(resolved.title, "Mountain Dawn");
        assert_eq!(resolved.stream_url, "https://cdn.example.org/720p.mp4");
        assert_eq!(resolved.qualities.len(), 2);
        assert_eq!(resolved.qualities[0].label, "360p");
        assert_eq!(resolved.qualities[1].label, "720p");
        assert_eq!(resolved.initial_quality, 1);
        assert_eq!(resolved.headers.user_agent.as_deref(), Some("ReelTest/1.0"));
        assert_eq!(
            resolved.headers.referer.as_deref(),
            Some("https://video.example.org/")
        );
        assert_eq!(
            resolved.headers.custom,
            vec![("X-Token".to_owned(), "abc".to_owned())]
        );
        assert_eq!(resolved.subtitles.len(), 2);
        assert_eq!(resolved.subtitles[0].label, "English");
        assert_eq!(resolved.subtitles[0].url, "https://cdn.example.org/en.vtt");
        assert_eq!(resolved.subtitles[1].label, "Ukrainian");
    }

    #[test]
    fn parse_yt_dlp_json_rejects_empty_and_malformed_payloads() {
        assert!(matches!(
            parse_yt_dlp_json("{bad"),
            Err(UrlError::InvalidJson(_))
        ));
        assert!(matches!(
            parse_yt_dlp_json(r#"{"title": "Empty", "formats": []}"#),
            Err(UrlError::NoPlayableStream)
        ));
    }

    #[test]
    fn parse_yt_dlp_json_supports_hls_formats_and_direct_top_level_url() {
        let hls = r#"{
            "title": "Live Feed",
            "formats": [
                {
                    "format_id": "hls-720",
                    "url": "https://cdn.example.org/live/720p.m3u8",
                    "protocol": "m3u8_native",
                    "ext": "mp4",
                    "vcodec": "avc1",
                    "height": 720
                }
            ]
        }"#;
        let resolved = parse_yt_dlp_json(hls).expect("parses hls");
        assert_eq!(resolved.title, "Live Feed");
        assert_eq!(
            resolved.stream_url,
            "https://cdn.example.org/live/720p.m3u8"
        );
        assert_eq!(resolved.qualities.len(), 1);

        let top_level = r#"{
            "title": "Direct Clip",
            "url": "https://cdn.example.org/direct.mp4"
        }"#;
        let resolved = parse_yt_dlp_json(top_level).expect("parses top-level url");
        assert_eq!(resolved.stream_url, "https://cdn.example.org/direct.mp4");
    }

    #[test]
    fn parse_yt_dlp_json_accepts_uppercase_schemes_and_omits_mismatched_qualities() {
        let json = r#"{
            "title": "Uppercase Direct",
            "url": "HTTPS://cdn.example.org/master.mp4",
            "formats": [
                {
                    "format_id": "18",
                    "url": "HTTP://cdn.example.org/360p.mp4",
                    "ext": "mp4",
                    "vcodec": "avc1",
                    "acodec": "mp4a",
                    "height": 360
                },
                {
                    "format_id": "22",
                    "url": "HTTPS://cdn.example.org/720p.mp4",
                    "ext": "mp4",
                    "vcodec": "avc1",
                    "acodec": "mp4a",
                    "height": 720
                }
            ],
            "subtitles": {
                "en": [
                    {"ext": "vtt", "url": "HTTPS://cdn.example.org/en.vtt", "name": "English"}
                ]
            }
        }"#;
        let resolved = parse_yt_dlp_json(json).expect("accepts uppercase HTTP(S) schemes");
        assert_eq!(resolved.stream_url, "HTTPS://cdn.example.org/master.mp4");
        assert!(
            resolved.qualities.is_empty(),
            "qualities must be cleared when top-level url is absent from formats"
        );
        assert_eq!(resolved.subtitles.len(), 1);
        assert_eq!(resolved.subtitles[0].url, "HTTPS://cdn.example.org/en.vtt");
    }

    #[test]
    fn wait_with_timeout_kills_child_when_canceled() {
        let mut child = Command::new("sleep")
            .arg("10")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn sleep");
        let cancel = AtomicBool::new(true);
        let started = Instant::now();
        let result = wait_with_timeout(&mut child, Duration::from_secs(10), &cancel);
        assert!(matches!(result, Err(UrlError::Canceled)));
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "cancel must terminate subprocess immediately"
        );
    }
}

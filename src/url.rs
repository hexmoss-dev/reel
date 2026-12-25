//! URL classification and asynchronous `yt-dlp` stream resolution.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use meridian_toolkit::video::{QualityOption, StreamHeaders, StreamOptions};
use serde::Deserialize;

use crate::{playback::VIDEO_EXTENSIONS, tr};

/// Timeout applied to external `yt-dlp` resolution subprocesses.
pub const YT_DLP_TIMEOUT: Duration = Duration::from_secs(25);
const MAX_REMOTE_SUBTITLES: usize = 12;
const MAX_CUSTOM_HEADERS: usize = 32;
const HIGH_QUALITY_AUDIO_BPS: u64 = 96_000;
const YT_DLP_FORMAT_SELECTOR: &str = "bestvideo[protocol^=http][protocol!=http_dash_segments]+bestaudio[protocol^=http][protocol!=http_dash_segments]/best[ext=mp4]/best[protocol*=m3u8]/best";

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
            YT_DLP_FORMAT_SELECTOR,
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
/// the payload is malformed or contains no supported muxed, HLS, or paired
/// split stream.
pub fn parse_yt_dlp_json(raw: &str) -> Result<ResolvedStream, UrlError> {
    let doc: YtDlpDoc =
        serde_json::from_str(raw).map_err(|err| UrlError::InvalidJson(err.to_string()))?;
    let qualities = collect_compatible_qualities(&doc.formats);
    let selected = select_stream(&doc, qualities).ok_or(UrlError::NoPlayableStream)?;
    let subtitles = collect_remote_subtitles(&doc.subtitles);
    let title = doc
        .title
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| tr!("fallback-stream-title"));

    Ok(ResolvedStream {
        title,
        stream_url: selected.stream_url,
        audio_url: selected.audio_url,
        headers: selected.headers,
        qualities: selected.qualities,
        initial_quality: selected.initial_quality,
        subtitles,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum StreamKind {
    Split = 0,
    Hls = 1,
    Muxed = 2,
}

struct QualityCandidate {
    height: u32,
    bitrate: u64,
    kind: StreamKind,
    codec_rank: u8,
    fps_milli: u32,
    option: QualityOption,
}

struct SelectedStream {
    stream_url: String,
    audio_url: Option<String>,
    headers: StreamHeaders,
    qualities: Vec<QualityOption>,
    initial_quality: usize,
}

fn select_stream(doc: &YtDlpDoc, qualities: Vec<QualityOption>) -> Option<SelectedStream> {
    if let Some(url) = doc
        .url
        .as_deref()
        .filter(|u| is_http(u) && is_playable_top_level_url(doc, u))
    {
        return Some(select_direct_url(doc, url, qualities));
    }
    let requested_pair = extract_requested_pair(doc);
    if !qualities.is_empty() {
        return Some(select_from_qualities(doc, qualities, requested_pair));
    }
    let (req_video, req_audio) = requested_pair?;
    let stream_url = req_video.url.clone()?;
    let audio_url = req_audio.url.clone()?;
    let headers = req_video
        .http_headers
        .as_ref()
        .or(req_audio.http_headers.as_ref())
        .or(doc.http_headers.as_ref());
    Some(SelectedStream {
        stream_url,
        audio_url: Some(audio_url),
        headers: headers_from_map(headers),
        qualities: Vec::new(),
        initial_quality: 0,
    })
}

fn is_playable_top_level_url(doc: &YtDlpDoc, url: &str) -> bool {
    let top_proto_ok = match doc.protocol.as_deref() {
        None | Some("") => true,
        Some(proto) => {
            is_direct_http_protocol(Some(proto)) || proto.to_ascii_lowercase().contains("m3u8")
        }
    };
    if !top_proto_ok || is_codec_none(doc.vcodec.as_deref()) || is_codec_none(doc.acodec.as_deref())
    {
        return false;
    }
    if let Some(fmt) = doc.formats.iter().find(|f| f.url.as_deref() == Some(url)) {
        return is_muxed_http_format(fmt) || is_hls_video_format(fmt);
    }
    true
}

fn select_direct_url(doc: &YtDlpDoc, url: &str, qualities: Vec<QualityOption>) -> SelectedStream {
    if let Some(initial) = qualities.iter().position(|opt| opt.url == url) {
        let audio_url = qualities[initial].audio_url.clone();
        let headers = doc
            .http_headers
            .as_ref()
            .or_else(|| find_format_headers(&doc.formats, url));
        return SelectedStream {
            stream_url: url.to_owned(),
            audio_url,
            headers: headers_from_map(headers),
            qualities,
            initial_quality: initial,
        };
    }
    if let Some(fmt) = doc.formats.iter().find(|f| f.url.as_deref() == Some(url)) {
        let label = format_quality_label(fmt, fmt.height.unwrap_or(0));
        if let Some(initial) = qualities.iter().position(|opt| opt.label == label) {
            let chosen = &qualities[initial];
            let headers =
                find_format_headers(&doc.formats, &chosen.url).or(doc.http_headers.as_ref());
            return SelectedStream {
                stream_url: chosen.url.clone(),
                audio_url: chosen.audio_url.clone(),
                headers: headers_from_map(headers),
                qualities,
                initial_quality: initial,
            };
        }
    }
    SelectedStream {
        stream_url: url.to_owned(),
        audio_url: None,
        headers: headers_from_map(doc.http_headers.as_ref()),
        qualities: Vec::new(),
        initial_quality: 0,
    }
}

fn select_from_qualities(
    doc: &YtDlpDoc,
    qualities: Vec<QualityOption>,
    requested_pair: Option<(&YtDlpFormat, &YtDlpFormat)>,
) -> SelectedStream {
    let initial_idx = pick_initial_quality(&qualities, requested_pair);
    let chosen = &qualities[initial_idx];
    let headers = find_format_headers(&doc.formats, &chosen.url)
        .or_else(|| {
            chosen
                .audio_url
                .as_deref()
                .and_then(|audio| find_format_headers(&doc.formats, audio))
        })
        .or_else(|| {
            requested_pair.and_then(|(v, a)| v.http_headers.as_ref().or(a.http_headers.as_ref()))
        })
        .or(doc.http_headers.as_ref());
    SelectedStream {
        stream_url: chosen.url.clone(),
        audio_url: chosen.audio_url.clone(),
        headers: headers_from_map(headers),
        qualities,
        initial_quality: initial_idx,
    }
}

fn pick_initial_quality(
    qualities: &[QualityOption],
    requested_pair: Option<(&YtDlpFormat, &YtDlpFormat)>,
) -> usize {
    let best_idx = qualities.len() - 1;
    let Some((req_video, _)) = requested_pair else {
        return best_idx;
    };
    let best_height = qualities[best_idx].resolution.map_or(0, |(_, h)| h);
    let req_height = req_video.height.unwrap_or(0);
    if best_height > req_height {
        return best_idx;
    }
    if let Some(url) = req_video.url.as_deref()
        && let Some(idx) = qualities.iter().position(|opt| opt.url == url)
    {
        return idx;
    }
    let req_label = format_quality_label(req_video, req_height);
    qualities
        .iter()
        .position(|opt| opt.label == req_label)
        .unwrap_or(best_idx)
}

fn extract_requested_pair(doc: &YtDlpDoc) -> Option<(&YtDlpFormat, &YtDlpFormat)> {
    let [first, second] = doc.requested_formats.as_slice() else {
        return None;
    };
    if is_video_only_http_format(first) && is_audio_only_http_format(second) {
        Some((first, second))
    } else if is_video_only_http_format(second) && is_audio_only_http_format(first) {
        Some((second, first))
    } else {
        None
    }
}

fn find_format_headers<'a>(
    formats: &'a [YtDlpFormat],
    url: &str,
) -> Option<&'a BTreeMap<String, String>> {
    formats
        .iter()
        .find(|fmt| fmt.url.as_deref() == Some(url))
        .and_then(|fmt| fmt.http_headers.as_ref())
}

fn collect_compatible_qualities(formats: &[YtDlpFormat]) -> Vec<QualityOption> {
    let audio_formats: Vec<&YtDlpFormat> = formats
        .iter()
        .filter(|fmt| is_audio_only_http_format(fmt))
        .collect();
    let mut candidates: Vec<QualityCandidate> = formats
        .iter()
        .filter_map(|fmt| build_quality_candidate(fmt, &audio_formats))
        .collect();
    candidates.sort_by_key(|cand| (cand.kind, cand.codec_rank, cand.fps_milli, cand.bitrate));

    let mut seen_labels = BTreeSet::new();
    let mut best_per_label: Vec<(u32, u64, QualityOption)> = Vec::new();
    for cand in candidates.into_iter().rev() {
        if seen_labels.insert(cand.option.label.clone()) {
            best_per_label.push((cand.height, cand.bitrate, cand.option));
        }
    }
    best_per_label.sort_by_key(|(height, bitrate, _)| (*height, *bitrate));
    best_per_label
        .into_iter()
        .map(|(_, _, option)| option)
        .collect()
}

fn build_quality_candidate(
    fmt: &YtDlpFormat,
    audio_formats: &[&YtDlpFormat],
) -> Option<QualityCandidate> {
    let url = fmt.url.as_deref().filter(|u| is_http(u))?;
    let (kind, audio_url, bitrate) = classify_candidate_stream(fmt, audio_formats)?;
    let height = fmt.height.unwrap_or(0);
    let width = fmt.width.unwrap_or(0);
    let mut option = QualityOption::new(format_quality_label(fmt, height), url);
    if let Some(audio) = audio_url {
        option = option.audio_url(audio);
    }
    if width > 0 && height > 0 {
        option = option.resolution(width, height);
    }
    if bitrate > 0 {
        option = option.bandwidth(bitrate);
    }
    let codec_rank = fmt
        .vcodec
        .as_deref()
        .and_then(video_codec_rank)
        .unwrap_or(0);
    let fps_milli = fmt
        .fps
        .filter(|fps| fps.is_finite() && *fps > 0.0)
        .map_or(0, |fps| (fps * 1000.0) as u32);
    Some(QualityCandidate {
        height,
        bitrate,
        kind,
        codec_rank,
        fps_milli,
        option,
    })
}

fn classify_candidate_stream(
    fmt: &YtDlpFormat,
    audio_formats: &[&YtDlpFormat],
) -> Option<(StreamKind, Option<String>, u64)> {
    if is_muxed_http_format(fmt) {
        return Some((
            StreamKind::Muxed,
            None,
            positive_kbps_to_bps(fmt.tbr, fmt.vbr),
        ));
    }
    if is_hls_video_format(fmt) {
        return Some((
            StreamKind::Hls,
            None,
            positive_kbps_to_bps(fmt.tbr, fmt.vbr),
        ));
    }
    if is_video_only_http_format(fmt) {
        let audio = best_audio_for_video(fmt, audio_formats)?;
        let audio_url = audio.url.as_deref()?.to_owned();
        let total_bps = positive_kbps_to_bps(fmt.vbr, fmt.tbr)
            .saturating_add(positive_kbps_to_bps(audio.abr, audio.tbr));
        return Some((StreamKind::Split, Some(audio_url), total_bps));
    }
    None
}

fn best_audio_for_video<'a>(
    video: &YtDlpFormat,
    audio_formats: &[&'a YtDlpFormat],
) -> Option<&'a YtDlpFormat> {
    let video_mp4_family = is_mp4_family_ext(video.ext.as_deref());
    audio_formats
        .iter()
        .copied()
        .max_by_key(|audio| audio_rank(audio, video_mp4_family))
}

fn audio_rank(audio: &YtDlpFormat, video_mp4_family: bool) -> (i32, u8, u8, bool, bool, bool, u64) {
    let lang_pref = audio.language_preference.unwrap_or(0);
    let native_container = u8::from(is_native_audio_ext(audio.ext.as_deref()));
    let codec_tier = audio
        .acodec
        .as_deref()
        .and_then(audio_codec_tier)
        .unwrap_or(0);
    let bitrate = positive_kbps_to_bps(audio.abr, audio.tbr);
    let high_quality = bitrate >= HIGH_QUALITY_AUDIO_BPS;
    let non_drc = !is_drc_format(audio);
    let same_family = is_mp4_family_ext(audio.ext.as_deref()) == video_mp4_family;
    (
        lang_pref,
        native_container,
        codec_tier,
        high_quality,
        non_drc,
        same_family,
        bitrate,
    )
}

fn has_codec(codec: Option<&str>) -> bool {
    codec.is_some_and(|c| !c.is_empty() && !c.eq_ignore_ascii_case("none"))
}

fn is_codec_none(codec: Option<&str>) -> bool {
    codec.is_some_and(|c| c.eq_ignore_ascii_case("none"))
}

fn is_hls_format(fmt: &YtDlpFormat) -> bool {
    let protocol = fmt.protocol.as_deref().unwrap_or("");
    let ext = fmt.ext.as_deref().unwrap_or("");
    protocol.to_ascii_lowercase().contains("m3u8")
        || ext.eq_ignore_ascii_case("m3u8")
        || ext.eq_ignore_ascii_case("m3u")
}

fn is_direct_http_protocol(protocol: Option<&str>) -> bool {
    match protocol {
        None | Some("") => true,
        Some(proto) => proto.eq_ignore_ascii_case("http") || proto.eq_ignore_ascii_case("https"),
    }
}

fn matches_ext(ext: &str, allowed: &[&str]) -> bool {
    allowed.iter().any(|cand| ext.eq_ignore_ascii_case(cand))
}

fn is_direct_container_ext(ext: &str) -> bool {
    !ext.eq_ignore_ascii_case("m3u8")
        && !ext.eq_ignore_ascii_case("m3u")
        && matches_ext(ext, VIDEO_EXTENSIONS)
}

fn is_split_video_ext(ext: &str) -> bool {
    matches_ext(ext, &["mp4", "m4v", "mkv", "webm", "mov"])
}

fn is_split_audio_ext(ext: &str) -> bool {
    matches_ext(ext, &["m4a", "mp4", "webm", "mkv", "opus", "ogg", "aac"])
}

fn is_audio_only_ext(ext: &str) -> bool {
    matches_ext(ext, &["m4a", "opus", "ogg", "aac"])
}

fn is_native_audio_ext(ext: Option<&str>) -> bool {
    ext.is_some_and(|e| matches_ext(e, &["m4a", "mp4", "webm", "mkv"]))
}

fn is_mp4_family_ext(ext: Option<&str>) -> bool {
    ext.is_some_and(|e| matches_ext(e, &["mp4", "m4v", "m4a", "mov"]))
}

fn is_drc_format(fmt: &YtDlpFormat) -> bool {
    fmt.format_id
        .as_deref()
        .is_some_and(|id| id.to_ascii_lowercase().contains("drc"))
}

fn video_codec_rank(vcodec: &str) -> Option<u8> {
    let lower = vcodec.to_ascii_lowercase();
    let head = lower.split('.').next().unwrap_or("");
    match head {
        "avc1" | "avc3" | "avc" | "h264" | "x264" => Some(4),
        "hvc1" | "hev1" | "hevc" | "h265" | "x265" => Some(3),
        "av01" | "av1" => Some(2),
        "vp09" | "vp9" => Some(1),
        "vp08" | "vp8" => Some(0),
        _ => None,
    }
}

fn audio_codec_tier(acodec: &str) -> Option<u8> {
    let lower = acodec.to_ascii_lowercase();
    if lower == "mp4a.6b" {
        return Some(1);
    }
    let head = lower.split('.').next().unwrap_or("");
    match head {
        "opus" | "mp4a" | "aac" => Some(2),
        "flac" | "vorbis" | "mp3" | "ac-3" | "ec-3" | "ac3" | "eac3" => Some(1),
        _ => None,
    }
}

fn is_direct_http_format(fmt: &YtDlpFormat) -> bool {
    fmt.url.as_deref().is_some_and(is_http)
        && !is_hls_format(fmt)
        && is_direct_http_protocol(fmt.protocol.as_deref())
}

fn is_hls_video_format(fmt: &YtDlpFormat) -> bool {
    if !fmt.url.as_deref().is_some_and(is_http) || !is_hls_format(fmt) {
        return false;
    }
    if is_codec_none(fmt.acodec.as_deref()) {
        return false;
    }
    if has_codec(fmt.vcodec.as_deref()) {
        return true;
    }
    if fmt.vcodec.is_some() {
        return false;
    }
    let audio_only_hint = (has_codec(fmt.acodec.as_deref())
        || fmt.ext.as_deref().is_some_and(is_audio_only_ext))
        && fmt.height.is_none()
        && fmt.width.is_none();
    !audio_only_hint
}

fn is_muxed_http_format(fmt: &YtDlpFormat) -> bool {
    if !is_direct_http_format(fmt) {
        return false;
    }
    let ext = fmt.ext.as_deref().unwrap_or("");
    is_direct_container_ext(ext)
        && has_codec(fmt.vcodec.as_deref())
        && has_codec(fmt.acodec.as_deref())
}

fn is_video_only_http_format(fmt: &YtDlpFormat) -> bool {
    if !is_direct_http_format(fmt) {
        return false;
    }
    let ext = fmt.ext.as_deref().unwrap_or("");
    is_split_video_ext(ext)
        && is_codec_none(fmt.acodec.as_deref())
        && fmt.vcodec.as_deref().and_then(video_codec_rank).is_some()
}

fn is_audio_only_http_format(fmt: &YtDlpFormat) -> bool {
    if !is_direct_http_format(fmt) {
        return false;
    }
    let ext = fmt.ext.as_deref().unwrap_or("");
    let no_video =
        is_codec_none(fmt.vcodec.as_deref()) || (fmt.vcodec.is_none() && is_audio_only_ext(ext));
    is_split_audio_ext(ext)
        && no_video
        && fmt.acodec.as_deref().and_then(audio_codec_tier).is_some()
}

fn positive_kbps_to_bps(primary: Option<f64>, fallback: Option<f64>) -> u64 {
    [primary, fallback]
        .into_iter()
        .flatten()
        .find(|v| v.is_finite() && *v > 0.0)
        .map_or(0, |kbps| (kbps * 1000.0) as u64)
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

fn is_managed_header(name: &str) -> bool {
    name.eq_ignore_ascii_case("accept-encoding")
        || name.eq_ignore_ascii_case("range")
        || name.eq_ignore_ascii_case("host")
        || name.eq_ignore_ascii_case("connection")
        || name.eq_ignore_ascii_case("content-length")
        || name.eq_ignore_ascii_case("transfer-encoding")
}

fn headers_from_map(raw: Option<&BTreeMap<String, String>>) -> StreamHeaders {
    let mut headers = StreamHeaders::default();
    let Some(raw) = raw else {
        return headers;
    };
    for (name, value) in raw {
        if name.eq_ignore_ascii_case("user-agent") {
            headers.user_agent = Some(value.clone());
        } else if name.eq_ignore_ascii_case("referer") {
            headers.referer = Some(value.clone());
        } else if !is_managed_header(name) && headers.custom.len() < MAX_CUSTOM_HEADERS {
            headers.custom.push((name.clone(), value.clone()));
        }
    }
    headers
}

fn collect_remote_subtitles(map: &BTreeMap<String, Vec<YtDlpSubtitle>>) -> Vec<RemoteSubtitle> {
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
    protocol: Option<String>,
    vcodec: Option<String>,
    acodec: Option<String>,
    http_headers: Option<BTreeMap<String, String>>,
    #[serde(default)]
    formats: Vec<YtDlpFormat>,
    #[serde(default)]
    requested_formats: Vec<YtDlpFormat>,
    #[serde(default)]
    subtitles: BTreeMap<String, Vec<YtDlpSubtitle>>,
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
    fps: Option<f64>,
    tbr: Option<f64>,
    vbr: Option<f64>,
    abr: Option<f64>,
    language_preference: Option<i32>,
    http_headers: Option<BTreeMap<String, String>>,
}

#[derive(Deserialize)]
struct YtDlpSubtitle {
    url: Option<String>,
    ext: Option<String>,
    name: Option<String>,
}

#[cfg(test)]
mod tests;

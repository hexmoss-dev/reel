//! Reel: video player of the Meridian desktop with hardware-accelerated decode,
//! HTTP/HLS and `yt-dlp` streaming, sidecar and embedded subtitles, resume
//! history, MPRIS2 controls, and playback sleep inhibition.

mod i18n;
mod playback;
mod state;
mod subtitles;
mod ui;
mod url;

use std::{
    cell::Cell,
    path::PathBuf,
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use meridian_toolkit::{
    TOOLBAR, files,
    prelude::*,
    toolbar_height,
    video::{StreamOptions, StreamSource, VideoEvent, VideoMetadata, VideoPlayer, VideoState},
};

use crate::{
    playback::{first_video_in_folder, is_subtitle_path, mpris_identity, video_chooser_patterns},
    state::{MIN_RESUME_SECS, MediaSource, ReelState, StateSaver},
    subtitles::LoadedSubtitle,
    url::{RemoteSubtitle, ResolvedStream, UrlKind, YT_DLP_TIMEOUT},
};

const ID: &str = "org.hexmoss.Reel";
const PROGRESS_SAVE_INTERVAL: Duration = Duration::from_secs(5);
const SEEK_TICK_MIN_DELTA_MS: u64 = 250;
const JUMP_SEEK_STEP: Duration = Duration::from_secs(10);
const PLAYBACK_RATES: &[f32] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
const DEFAULT_WIDTH: f32 = 960.0;
const DEFAULT_HEIGHT: f32 = 600.0;

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::builder()
                .with_default_directive(tracing_subscriber::filter::LevelFilter::WARN.into())
                .from_env_lossy(),
        )
        .with_writer(std::io::stderr)
        .init();

    let translators = tr!("translator-credits");
    let translators = if translators == "translator-credits" {
        String::new()
    } else {
        translators
    };
    let about = About::default()
        .icon(ID)
        .version(env!("CARGO_PKG_VERSION"))
        .website("https://github.com/hexmoss-dev/reel")
        .issues("https://github.com/hexmoss-dev/reel/issues")
        .license("GPL-3.0-or-later")
        .copyright("© sachesi")
        .comments(tr!("about-summary"))
        .translators(translators);

    Program::new(ID)
        .name(tr!("app-title"))
        .size(960, 600)
        .min_size(400, 320)
        .about(about)
        .on_open(targets_to_messages)
        .run(|sender| Reel::new(sender, default_state_file(), true))
}

/// Maps CLI arguments and second-instance `Program::on_open` targets into messages.
pub(crate) fn targets_to_messages(targets: &[OpenTarget]) -> Vec<Message> {
    let sources: Vec<MediaSource> = targets
        .iter()
        .filter_map(MediaSource::from_open_target)
        .collect();
    if sources.is_empty() {
        Vec::new()
    } else {
        vec![Message::HandleDroppedSources(sources)]
    }
}

#[derive(Clone)]
pub enum Message {
    OpenSource(MediaSource),
    HandleDroppedSources(Vec<MediaSource>),
    DroppedSourcesResolved {
        generation: u64,
        video: Option<MediaSource>,
        subtitles: Vec<PathBuf>,
        had_empty_folder: bool,
    },
    DropHover(bool),
    StagePointer(Option<(f32, f32)>),
    ChooseFile,
    FileChosen(Result<Vec<PathBuf>, String>),
    ChooseSubtitleFile,
    SubtitleFileChosen(Result<Vec<PathBuf>, String>),
    ShowUrlDialog,
    CloseUrlDialog,
    UrlInputChanged(String),
    SubmitUrlDialog,
    Paste,
    ClipboardFilesRead(Option<ClipboardFiles>),
    ClipboardTextRead(Option<String>),
    UrlResolved {
        generation: u64,
        source: MediaSource,
        fallback_error: Option<String>,
        result: Result<Arc<ResolvedStream>, String>,
    },
    PlayerOpened {
        open: Box<OpenRequest>,
        result: Result<VideoPlayer, String>,
    },
    LocalSubtitlesReady {
        generation: u64,
        tracks: Vec<LoadedSubtitle>,
    },
    ExternalSubtitlesReady {
        generation: u64,
        task_id: u64,
        results: Vec<Result<LoadedSubtitle, String>>,
    },
    Video(VideoEvent),
    SeekRelative(i64),
    StepRate(isize),
    PlayerState(VideoState),
    ToggleFullscreen,
    ExitFullscreen,
    BackToStart,
    RemoveRecent(MediaSource),
    ClearRecents,
    CancelClearRecents,
    ConfirmClearRecents,
    WindowChanged(WindowGeometry),
    Raise,
    CloseRequested,
}

#[derive(Clone)]
pub struct OpenRequest {
    pub generation: u64,
    pub source: MediaSource,
    pub title: String,
    pub resume_at: Duration,
    pub remote_subtitles: Vec<RemoteSubtitle>,
    pub tried_yt_dlp: bool,
}

pub struct ActivePlayback {
    pub generation: u64,
    pub source: MediaSource,
    pub title: String,
    pub player: VideoPlayer,
    pub state: VideoState,
    pub controls_visible: bool,
    pub pending_resume: Option<Duration>,
    pub last_rendered_pos_ms: u64,
    pub last_saved_at: Instant,
}

pub enum Session {
    Start,
    Loading {
        generation: u64,
        source: MediaSource,
        title: String,
        resolving_url: bool,
    },
    Error {
        source: MediaSource,
        title: String,
        message: String,
    },
    Playing(Box<ActivePlayback>),
}

pub struct StageChrome {
    pub fullscreen: bool,
    pub window_width: f32,
    pub window_height: f32,
    pub toolbar_height: Cell<f32>,
    pub drop_hover: bool,
    pub pointer_in_toolbar: bool,
}

impl Default for StageChrome {
    fn default() -> Self {
        Self {
            fullscreen: false,
            window_width: DEFAULT_WIDTH,
            window_height: DEFAULT_HEIGHT,
            toolbar_height: Cell::new(TOOLBAR),
            drop_hover: false,
            pointer_in_toolbar: false,
        }
    }
}

pub struct Reel {
    sender: Sender<Message>,
    state_saver: StateSaver,
    mpris_enabled: bool,
    pub(crate) state: ReelState,
    pub(crate) session: Session,
    pub(crate) chrome: StageChrome,
    pub(crate) url_dialog_open: bool,
    pub(crate) url_input: String,
    pub(crate) confirm_clear_recents: bool,
    generation: u64,
    drop_generation: u64,
    next_subtitle_task_id: u64,
    active_task: Option<Task>,
    drop_resolve_task: Option<Task>,
    yt_dlp_cancel: Option<Arc<AtomicBool>>,
    sidecar_subtitle_task: Option<Task>,
    embedded_subtitle_task: Option<Task>,
    external_subtitle_tasks: Vec<(u64, Task)>,
    pending_subtitles: Vec<PathBuf>,
    chooser_task: Option<Task>,
}

impl Reel {
    pub(crate) fn new(sender: Sender<Message>, state_file: PathBuf, mpris_enabled: bool) -> Self {
        let state = ReelState::load(&state_file);
        #[cfg(test)]
        let state_saver = StateSaver::inline(state_file);
        #[cfg(not(test))]
        let state_saver = StateSaver::background(state_file);
        Self {
            sender,
            state_saver,
            mpris_enabled,
            state,
            session: Session::Start,
            chrome: StageChrome::default(),
            url_dialog_open: false,
            url_input: String::new(),
            confirm_clear_recents: false,
            generation: 0,
            drop_generation: 0,
            next_subtitle_task_id: 0,
            active_task: None,
            drop_resolve_task: None,
            yt_dlp_cancel: None,
            sidecar_subtitle_task: None,
            embedded_subtitle_task: None,
            external_subtitle_tasks: Vec::new(),
            pending_subtitles: Vec::new(),
            chooser_task: None,
        }
    }

    pub(crate) fn layout(&self) -> ui::LayoutClass {
        ui::LayoutClass::from_size(self.chrome.window_width, self.chrome.window_height)
    }

    pub(crate) fn controls_held(&self) -> bool {
        self.chrome.pointer_in_toolbar || self.url_dialog_open || self.confirm_clear_recents
    }

    fn sync_controls_hold(&mut self) {
        let held = self.controls_held();
        if let Session::Playing(active) = &mut self.session {
            active.player.hold_controls(held);
            active.controls_visible = active.player.controls_visible();
        }
    }

    fn set_pointer_in_toolbar(&mut self, in_toolbar: bool) -> bool {
        if self.chrome.pointer_in_toolbar == in_toolbar {
            return false;
        }
        let was_held = self.controls_held();
        self.chrome.pointer_in_toolbar = in_toolbar;
        if self.controls_held() != was_held {
            self.sync_controls_hold();
        }
        true
    }

    fn set_url_dialog_open(&mut self, open: bool) {
        let was_held = self.controls_held();
        self.url_dialog_open = open;
        if open {
            self.confirm_clear_recents = false;
        }
        if self.controls_held() != was_held {
            self.sync_controls_hold();
        }
    }

    fn apply(&mut self, message: Message) -> bool {
        match message {
            Message::DropHover(hover) => {
                let changed = self.chrome.drop_hover != hover;
                self.chrome.drop_hover = hover;
                return changed;
            }
            Message::StagePointer(at) => {
                let in_toolbar = at.is_some_and(|(_, y)| y <= self.chrome.toolbar_height.get());
                return self.set_pointer_in_toolbar(in_toolbar);
            }
            Message::OpenSource(source) => {
                self.chrome.drop_hover = false;
                self.open_source(source);
            }
            Message::HandleDroppedSources(sources) => {
                let had_hover = self.chrome.drop_hover;
                self.chrome.drop_hover = false;
                return self.handle_sources(sources) || had_hover;
            }
            Message::ChooseFile => {
                self.open_video_chooser();
                return false;
            }
            Message::FileChosen(result) => return self.on_file_chosen(result),
            Message::ChooseSubtitleFile => {
                self.open_subtitle_chooser();
                return false;
            }
            Message::SubtitleFileChosen(result) => return self.on_subtitle_chosen(result),
            Message::ShowUrlDialog => {
                self.set_url_dialog_open(true);
                self.url_input.clear();
                self.sender.focus("url-entry");
            }
            Message::CloseUrlDialog => {
                self.set_url_dialog_open(false);
            }
            Message::UrlInputChanged(text) => {
                self.url_input = text;
            }
            Message::SubmitUrlDialog => self.submit_url_dialog(),
            Message::Paste => {
                self.request_paste();
                return false;
            }
            Message::ClipboardFilesRead(files) => return self.on_clipboard_files(files),
            Message::ClipboardTextRead(text) => return self.on_clipboard_text(text.as_deref()),
            other => return self.apply_playback(other),
        }
        true
    }

    fn apply_playback(&mut self, message: Message) -> bool {
        match message {
            Message::DroppedSourcesResolved {
                generation,
                video,
                subtitles,
                had_empty_folder,
            } => self.on_dropped_sources_resolved(generation, video, subtitles, had_empty_folder),
            Message::UrlResolved {
                generation,
                source,
                fallback_error,
                result,
            } => self.on_url_resolved(generation, source, fallback_error, result),
            Message::PlayerOpened { open, result } => self.on_player_opened(*open, result),
            Message::LocalSubtitlesReady { generation, tracks } => {
                self.attach_local_subtitles(generation, tracks)
            }
            Message::ExternalSubtitlesReady {
                generation,
                task_id,
                results,
            } => self.attach_external_subtitles(generation, task_id, results),
            Message::Video(event) => self.apply_video_event(event),
            Message::SeekRelative(delta_secs) => self.seek_relative(delta_secs),
            Message::StepRate(delta) => self.step_rate(delta),
            Message::PlayerState(state) => self.on_player_state(state),
            other => self.apply_window(other),
        }
    }

    fn apply_window(&mut self, message: Message) -> bool {
        match message {
            Message::ToggleFullscreen => self.set_fullscreen(!self.chrome.fullscreen),
            Message::ExitFullscreen => {
                if !self.chrome.fullscreen {
                    return false;
                }
                self.set_fullscreen(false);
            }
            Message::BackToStart => self.return_to_start(),
            Message::RemoveRecent(source) => {
                if !self.state.remove_recent(&source) {
                    return false;
                }
                if self.state.recents.is_empty() {
                    self.confirm_clear_recents = false;
                }
                self.save_state_async();
            }
            Message::ClearRecents => {
                if self.state.recents.is_empty() || self.confirm_clear_recents {
                    return false;
                }
                self.set_url_dialog_open(false);
                self.confirm_clear_recents = true;
                self.sync_controls_hold();
            }
            Message::CancelClearRecents => {
                if !self.confirm_clear_recents {
                    return false;
                }
                self.confirm_clear_recents = false;
                self.sync_controls_hold();
            }
            Message::ConfirmClearRecents => {
                self.confirm_clear_recents = false;
                self.sync_controls_hold();
                if self.state.recents.is_empty() {
                    return true;
                }
                self.state.clear_recents();
                self.save_state_async();
                self.sender.toast(tr!("toast-recents-cleared"));
            }
            Message::WindowChanged(geometry) => {
                let prev_layout = self.layout();
                let prev_fullscreen = self.chrome.fullscreen;
                self.chrome.fullscreen = geometry.state.fullscreen;
                if geometry.width.is_finite() && geometry.width > 0.0 {
                    self.chrome.window_width = geometry.width;
                }
                if geometry.height.is_finite() && geometry.height > 0.0 {
                    self.chrome.window_height = geometry.height;
                }
                return self.chrome.fullscreen != prev_fullscreen || self.layout() != prev_layout;
            }
            Message::Raise => {
                self.sender.raise();
                return false;
            }
            Message::CloseRequested => {
                self.save_active_progress_sync();
                self.sender.close();
                return false;
            }
            _ => return false,
        }
        true
    }

    fn handle_sources(&mut self, sources: Vec<MediaSource>) -> bool {
        let mut candidates = Vec::new();
        let mut subtitle_paths = Vec::new();
        for source in sources {
            if let Some(path) = source.as_path()
                && is_subtitle_path(path)
            {
                subtitle_paths.push(path.to_path_buf());
            } else {
                candidates.push(source);
            }
        }
        if candidates.is_empty() {
            if !subtitle_paths.is_empty() {
                self.load_or_queue_subtitles(subtitle_paths);
            }
            return false;
        }
        if !candidates.iter().any(|source| source.as_path().is_some()) {
            if let Some(source) = candidates.into_iter().next() {
                self.open_source(source);
                self.pending_subtitles = subtitle_paths;
                return true;
            }
            return false;
        }
        self.drop_generation = self.drop_generation.wrapping_add(1);
        let generation = self.drop_generation;
        self.drop_resolve_task = Some(self.sender.spawn(async move {
            let (video, had_empty_folder) =
                meridian_loop::off_thread(move || resolve_dropped_sources(candidates))
                    .await
                    .unwrap_or((None, false));
            Message::DroppedSourcesResolved {
                generation,
                video,
                subtitles: subtitle_paths,
                had_empty_folder,
            }
        }));
        false
    }

    fn on_dropped_sources_resolved(
        &mut self,
        generation: u64,
        video: Option<MediaSource>,
        subtitles: Vec<PathBuf>,
        had_empty_folder: bool,
    ) -> bool {
        if generation != self.drop_generation {
            return false;
        }
        self.drop_resolve_task = None;
        if let Some(source) = video {
            self.open_source(source);
            self.pending_subtitles = subtitles;
            return true;
        }
        if !subtitles.is_empty() {
            self.load_or_queue_subtitles(subtitles);
        }
        if had_empty_folder {
            self.sender.toast(tr!("toast-folder-no-videos"));
        }
        false
    }

    fn load_or_queue_subtitles(&mut self, paths: Vec<PathBuf>) {
        match &self.session {
            Session::Playing(_) => self.load_external_subtitle_paths(paths),
            Session::Loading { .. } => self.pending_subtitles.extend(paths),
            Session::Start | Session::Error { .. } => {
                self.sender.toast(tr!("toast-drop-subtitle-no-video"));
            }
        }
    }

    fn open_source(&mut self, source: MediaSource) {
        self.confirm_clear_recents = false;
        self.save_active_progress();
        self.stop_active_player();

        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let title = source.fallback_title();
        let resume_at = self.state.resume_position(&source);

        match &source {
            MediaSource::File { path } => {
                let path = path.clone();
                self.session = Session::Loading {
                    generation,
                    source: source.clone(),
                    title: title.clone(),
                    resolving_url: false,
                };
                let sink = self.sender.frame_sink();
                self.active_task = Some(self.sender.spawn(async move {
                    let result = VideoPlayer::open_async(&path, sink)
                        .await
                        .map_err(|err| err.to_string());
                    Message::PlayerOpened {
                        open: Box::new(OpenRequest {
                            generation,
                            source,
                            title,
                            resume_at,
                            remote_subtitles: Vec::new(),
                            tried_yt_dlp: true,
                        }),
                        result,
                    }
                }));
            }
            MediaSource::Url { url } => {
                self.open_url_source(generation, source.clone(), url, title);
            }
        }
    }

    fn open_url_source(&mut self, generation: u64, source: MediaSource, url: &str, title: String) {
        match url::classify_url(url) {
            Ok(UrlKind::DirectMedia) => {
                let resume_at = self.state.resume_position(&source);
                self.session = Session::Loading {
                    generation,
                    source: source.clone(),
                    title: title.clone(),
                    resolving_url: false,
                };
                let url_owned = url.to_owned();
                let options = StreamOptions::new()
                    .title(title.clone())
                    .start_at(resume_at);
                let sink = self.sender.frame_sink();
                self.active_task = Some(self.sender.spawn(async move {
                    let result = VideoPlayer::open_url(url_owned, options, sink)
                        .await
                        .map_err(|err| err.to_string());
                    Message::PlayerOpened {
                        open: Box::new(OpenRequest {
                            generation,
                            source,
                            title,
                            resume_at,
                            remote_subtitles: Vec::new(),
                            tried_yt_dlp: false,
                        }),
                        result,
                    }
                }));
            }
            Ok(UrlKind::WebPage) => {
                self.start_yt_dlp_resolution(generation, source, url.to_owned(), title, None);
            }
            Err(error) => {
                self.session = Session::Error {
                    source,
                    title,
                    message: error.localized(),
                };
            }
        }
    }

    fn start_yt_dlp_resolution(
        &mut self,
        generation: u64,
        source: MediaSource,
        url: String,
        title: String,
        fallback_error: Option<String>,
    ) {
        self.session = Session::Loading {
            generation,
            source: source.clone(),
            title,
            resolving_url: true,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.yt_dlp_cancel = Some(Arc::clone(&cancel));
        self.active_task = Some(self.sender.spawn(async move {
            let result = meridian_loop::off_thread(move || {
                url::resolve_with_yt_dlp(&url, YT_DLP_TIMEOUT, &cancel)
                    .map(Arc::new)
                    .map_err(|err| err.localized())
            })
            .await
            .unwrap_or_else(|_| Err(tr!("error-url-worker-stopped")));
            Message::UrlResolved {
                generation,
                source,
                fallback_error,
                result,
            }
        }));
    }

    fn on_url_resolved(
        &mut self,
        generation: u64,
        source: MediaSource,
        fallback_error: Option<String>,
        result: Result<Arc<ResolvedStream>, String>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.yt_dlp_cancel = None;
        let resolved = match result {
            Ok(resolved) => resolved,
            Err(message) => {
                let display = fallback_error
                    .map_or(message.clone(), |direct| format!("{direct} ({message})"));
                self.session = Session::Error {
                    title: source.fallback_title(),
                    source,
                    message: display,
                };
                return true;
            }
        };
        let title = resolved.title.clone();
        let resume_at = self.state.resume_position(&source);

        self.session = Session::Loading {
            generation,
            source: source.clone(),
            title: title.clone(),
            resolving_url: false,
        };
        let stream_url = resolved.stream_url.clone();
        let options = resolved.to_stream_options(resume_at);
        let remote_subtitles = resolved.subtitles.clone();
        let sink = self.sender.frame_sink();
        self.active_task = Some(self.sender.spawn(async move {
            let result = VideoPlayer::open_url(stream_url, options, sink)
                .await
                .map_err(|err| err.to_string());
            Message::PlayerOpened {
                open: Box::new(OpenRequest {
                    generation,
                    source,
                    title,
                    resume_at,
                    remote_subtitles,
                    tried_yt_dlp: true,
                }),
                result,
            }
        }));
        true
    }

    fn on_player_opened(&mut self, open: OpenRequest, result: Result<VideoPlayer, String>) -> bool {
        if open.generation != self.generation {
            return false;
        }
        let player = match result {
            Ok(player) => player,
            Err(message) => {
                self.on_player_open_failed(open, message);
                return true;
            }
        };
        self.state.record_open(&open.source, &open.title);
        self.save_state_async();
        self.configure_opened_player(&player, &open);
        self.spawn_subtitles_for_source(
            open.generation,
            &open.source,
            &player,
            open.remote_subtitles,
        );

        let state = player.state();
        let controls_visible = player.controls_visible();
        let pending_resume =
            (open.resume_at >= Duration::from_secs(MIN_RESUME_SECS)).then_some(open.resume_at);
        let last_rendered_pos_ms = duration_ms(state.position);
        self.session = Session::Playing(Box::new(ActivePlayback {
            generation: open.generation,
            source: open.source,
            title: open.title,
            player,
            state,
            controls_visible,
            pending_resume,
            last_rendered_pos_ms,
            last_saved_at: Instant::now(),
        }));
        let pending_subtitles = std::mem::take(&mut self.pending_subtitles);
        if !pending_subtitles.is_empty() {
            self.load_external_subtitle_paths(pending_subtitles);
        }
        true
    }

    fn on_player_open_failed(&mut self, open: OpenRequest, message: String) {
        if !open.tried_yt_dlp
            && let MediaSource::Url { url } = &open.source
        {
            let url_owned = url.clone();
            self.start_yt_dlp_resolution(
                open.generation,
                open.source,
                url_owned,
                open.title,
                Some(message),
            );
            return;
        }
        self.session = Session::Error {
            source: open.source,
            title: open.title,
            message,
        };
    }

    fn configure_opened_player(&mut self, player: &VideoPlayer, open: &OpenRequest) {
        player.set_volume(self.state.volume);
        player.set_muted(self.state.muted);
        if open.source.as_path().is_some() && open.resume_at > Duration::ZERO {
            player.seek(open.resume_at);
        }
        if self.mpris_enabled {
            player.enable_mpris(mpris_identity(ID));
            let raise_sender = self.sender.map(|()| Message::Raise).remote();
            player.set_mpris_raise(move || {
                let _ = raise_sender.send(());
            });
            player.set_metadata(VideoMetadata::new().title(open.title.clone()));
        }
        self.chrome.pointer_in_toolbar = false;
        if self.controls_held() {
            player.hold_controls(true);
        }
        player.play();
    }

    fn spawn_subtitles_for_source(
        &mut self,
        generation: u64,
        source: &MediaSource,
        player: &VideoPlayer,
        remote_subtitles: Vec<RemoteSubtitle>,
    ) {
        if let Some(path) = source.as_path() {
            let sidecar_path = path.to_path_buf();
            self.sidecar_subtitle_task = Some(self.sender.spawn(async move {
                let tracks = meridian_loop::off_thread(move || {
                    subtitles::load_sidecar_subtitles(&sidecar_path)
                })
                .await
                .unwrap_or_default();
                Message::LocalSubtitlesReady { generation, tracks }
            }));
            let embedded_path = path.to_path_buf();
            self.embedded_subtitle_task = Some(self.sender.spawn(async move {
                let tracks = meridian_loop::off_thread(move || {
                    subtitles::extract_embedded_subtitles(&embedded_path)
                })
                .await
                .unwrap_or_default();
                Message::LocalSubtitlesReady { generation, tracks }
            }));
        } else if !remote_subtitles.is_empty() {
            let sub_player = player.clone();
            self.embedded_subtitle_task = Some(self.sender.spawn(async move {
                for remote in remote_subtitles {
                    if let Err(error) = sub_player
                        .add_subtitle_url(
                            StreamSource::new(remote.url),
                            remote.label,
                            remote.language,
                        )
                        .await
                    {
                        tracing::debug!("skipping remote subtitle: {error}");
                    }
                }
                Message::PlayerState(sub_player.state())
            }));
        }
    }

    fn attach_local_subtitles(&mut self, generation: u64, tracks: Vec<LoadedSubtitle>) -> bool {
        let Session::Playing(active) = &mut self.session else {
            return false;
        };
        if active.generation != generation || tracks.is_empty() {
            return false;
        }
        for track in tracks {
            if let Err(error) =
                active
                    .player
                    .add_subtitles(&track.content, track.label, track.language)
            {
                tracing::debug!("skipping malformed subtitle track: {error}");
            }
        }
        active.state = active.player.state();
        true
    }

    fn attach_external_subtitles(
        &mut self,
        generation: u64,
        task_id: u64,
        results: Vec<Result<LoadedSubtitle, String>>,
    ) -> bool {
        self.external_subtitle_tasks
            .retain(|(id, _)| *id != task_id);
        let Session::Playing(active) = &mut self.session else {
            return false;
        };
        if active.generation != generation {
            return false;
        }
        let mut last_loaded: Option<(usize, String)> = None;
        for result in results {
            match result {
                Ok(track) => match active.player.add_subtitles(
                    &track.content,
                    track.label.clone(),
                    track.language,
                ) {
                    Ok(idx) => {
                        last_loaded = Some((idx, track.label));
                    }
                    Err(error) => {
                        self.sender
                            .toast(tr!("toast-subtitle-failed", error = error.to_string()));
                    }
                },
                Err(error) => {
                    self.sender
                        .toast(tr!("toast-subtitle-failed", error = error));
                }
            }
        }
        if let Some((idx, label)) = last_loaded {
            active.player.select_subtitle_track(Some(idx));
            active.state = active.player.state();
            self.sender
                .toast(tr!("toast-subtitle-loaded", label = label));
        }
        true
    }

    fn apply_video_event(&mut self, event: VideoEvent) -> bool {
        let Session::Playing(active) = &mut self.session else {
            return false;
        };
        if matches!(event, VideoEvent::Seek(_)) {
            active.pending_resume = None;
        }
        active.player.apply(event);
        active.state = active.player.state();
        active.controls_visible = active.player.controls_visible();
        active.last_rendered_pos_ms = duration_ms(active.state.position);
        match event {
            VideoEvent::SetVolume(vol) => {
                self.state.volume = vol.clamp(0.0, 1.0);
                self.save_state_async();
            }
            VideoEvent::ToggleMute => {
                self.state.muted = active.state.muted;
                self.save_state_async();
            }
            VideoEvent::TogglePlay | VideoEvent::Seek(_) => {
                self.save_active_progress();
            }
            _ => {}
        }
        true
    }

    fn seek_relative(&mut self, delta_secs: i64) -> bool {
        let Session::Playing(active) = &mut self.session else {
            return false;
        };
        let pos = active.state.position;
        let target = if delta_secs < 0 {
            pos.saturating_sub(Duration::from_secs(delta_secs.unsigned_abs()))
        } else {
            let advanced = pos.saturating_add(Duration::from_secs(delta_secs.cast_unsigned()));
            if active.state.duration.is_zero() {
                advanced
            } else {
                advanced.min(active.state.duration)
            }
        };
        self.apply_video_event(VideoEvent::Seek(target))
    }

    fn step_rate(&mut self, delta: isize) -> bool {
        let Session::Playing(active) = &mut self.session else {
            return false;
        };
        let current = active.player.rate();
        let idx = PLAYBACK_RATES
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| (*a - current).abs().total_cmp(&(*b - current).abs()))
            .map_or(2, |(i, _)| i);
        let next_idx = idx
            .saturating_add_signed(delta)
            .min(PLAYBACK_RATES.len() - 1);
        let next_rate = PLAYBACK_RATES[next_idx];
        if (next_rate - current).abs() < 0.01 {
            let was_visible = active.controls_visible;
            active.player.note_controls_activity();
            active.controls_visible = active.player.controls_visible();
            return active.controls_visible != was_visible;
        }
        self.apply_video_event(VideoEvent::SetRate(next_rate))
    }

    fn on_player_state(&mut self, next: VideoState) -> bool {
        let Session::Playing(active) = &mut self.session else {
            return false;
        };
        let was_playing = active.state.playing;
        let was_ended = active.state.ended;
        let controls_visible = active.player.controls_visible();
        let discrete_changed = discrete_video_changed(&active.state, &next)
            || controls_visible != active.controls_visible;
        let next_ms = duration_ms(next.position);
        let pos_visible_changed = controls_visible
            && (next.position.as_secs() != active.last_rendered_pos_ms / 1000
                || next_ms.abs_diff(active.last_rendered_pos_ms) >= SEEK_TICK_MIN_DELTA_MS);
        let changed = discrete_changed || pos_visible_changed;

        if next.position >= Duration::from_secs(MIN_RESUME_SECS) || next.ended {
            active.pending_resume = None;
        }
        active.state = next;
        active.controls_visible = controls_visible;
        if changed {
            active.last_rendered_pos_ms = next_ms;
        }
        self.state.volume = active.state.volume.clamp(0.0, 1.0);
        self.state.muted = active.state.muted;

        let should_save = (was_playing && !active.state.playing)
            || (!was_ended && active.state.ended)
            || active.last_saved_at.elapsed() >= PROGRESS_SAVE_INTERVAL;
        if should_save {
            self.save_active_progress();
        }
        changed
    }

    fn save_state_async(&self) {
        self.state_saver.save_async(self.state.clone());
    }

    fn record_active_progress(&mut self) -> bool {
        let Session::Playing(active) = &mut self.session else {
            return false;
        };
        let current = active.player.state();
        self.state.volume = current.volume.clamp(0.0, 1.0);
        self.state.muted = current.muted;
        let resume_still_pending = active.pending_resume.is_some()
            && current.position < Duration::from_secs(MIN_RESUME_SECS)
            && !current.ended;
        if !resume_still_pending {
            active.pending_resume = None;
            self.state.record_progress(
                &active.source,
                &active.title,
                current.position,
                current.duration,
                current.ended,
            );
        }
        active.last_saved_at = Instant::now();
        true
    }

    fn save_active_progress(&mut self) {
        if self.record_active_progress() {
            self.save_state_async();
        }
    }

    fn save_active_progress_sync(&mut self) {
        self.record_active_progress();
        self.state_saver.save_sync(self.state.clone());
    }

    fn stop_active_player(&mut self) {
        if let Some(cancel) = self.yt_dlp_cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        self.drop_generation = self.drop_generation.wrapping_add(1);
        self.drop_resolve_task = None;
        self.active_task = None;
        self.sidecar_subtitle_task = None;
        self.embedded_subtitle_task = None;
        self.external_subtitle_tasks.clear();
        self.pending_subtitles.clear();
        if let Session::Playing(active) = &self.session {
            active.player.stop();
        }
    }

    fn return_to_start(&mut self) {
        self.save_active_progress();
        self.stop_active_player();
        self.chrome.pointer_in_toolbar = false;
        self.generation = self.generation.wrapping_add(1);
        self.session = Session::Start;
        if self.chrome.fullscreen {
            self.set_fullscreen(false);
        }
    }

    fn set_fullscreen(&mut self, fullscreen: bool) {
        self.chrome.fullscreen = fullscreen;
        self.sender.fullscreen(fullscreen);
    }

    fn open_video_chooser(&mut self) {
        let asked = files::Asked::new(tr!("dialog-open-file-title"))
            .filter(tr!("filter-video"), video_chooser_patterns());
        self.chooser_task = Some(self.sender.spawn(async move {
            let result = files::open(asked).await.map_err(|err| err.to_string());
            Message::FileChosen(result)
        }));
    }

    fn open_subtitle_chooser(&mut self) {
        let asked = files::Asked::new(tr!("dialog-open-subtitle-title")).filter(
            tr!("filter-subtitles"),
            ["*.srt", "*.vtt", "*.ass", "*.ssa"],
        );
        self.chooser_task = Some(self.sender.spawn(async move {
            let result = files::open(asked).await.map_err(|err| err.to_string());
            Message::SubtitleFileChosen(result)
        }));
    }

    fn on_file_chosen(&mut self, result: Result<Vec<PathBuf>, String>) -> bool {
        self.chooser_task = None;
        match result {
            Ok(paths) => {
                if let Some(first) = paths.into_iter().next() {
                    self.open_source(MediaSource::File { path: first });
                    return true;
                }
                false
            }
            Err(error) => {
                self.sender.toast(tr!("toast-cannot-choose", error = error));
                false
            }
        }
    }

    fn on_subtitle_chosen(&mut self, result: Result<Vec<PathBuf>, String>) -> bool {
        self.chooser_task = None;
        match result {
            Ok(paths) => {
                if !paths.is_empty() {
                    self.load_or_queue_subtitles(paths);
                }
                false
            }
            Err(error) => {
                self.sender.toast(tr!("toast-cannot-choose", error = error));
                false
            }
        }
    }

    fn load_external_subtitle_paths(&mut self, paths: Vec<PathBuf>) {
        let Session::Playing(active) = &self.session else {
            return;
        };
        let generation = active.generation;
        self.next_subtitle_task_id = self.next_subtitle_task_id.wrapping_add(1);
        let task_id = self.next_subtitle_task_id;
        let task = self.sender.spawn(async move {
            let results = meridian_loop::off_thread(move || {
                paths
                    .into_iter()
                    .map(|path| {
                        subtitles::load_subtitle_file(&path, None).map_err(|err| err.to_string())
                    })
                    .collect()
            })
            .await
            .unwrap_or_else(|_| vec![Err(tr!("error-subtitle-worker-stopped"))]);
            Message::ExternalSubtitlesReady {
                generation,
                task_id,
                results,
            }
        });
        self.external_subtitle_tasks.push((task_id, task));
    }

    fn submit_url_dialog(&mut self) {
        let trimmed = self.url_input.trim().to_owned();
        if trimmed.is_empty() || url::classify_url(&trimmed).is_err() {
            return;
        }
        self.url_dialog_open = false;
        self.url_input.clear();
        self.open_source(MediaSource::Url { url: trimmed });
    }

    fn request_paste(&self) {
        self.sender
            .read_clipboard_files(Message::ClipboardFilesRead);
    }

    fn on_clipboard_files(&mut self, files: Option<ClipboardFiles>) -> bool {
        if let Some(files) = files {
            let sources: Vec<MediaSource> = files
                .uris
                .iter()
                .filter_map(|uri| MediaSource::parse_text(uri))
                .collect();
            if !sources.is_empty() {
                return self.handle_sources(sources);
            }
        }
        self.sender.read_clipboard_text(Message::ClipboardTextRead);
        false
    }

    fn on_clipboard_text(&mut self, text: Option<&str>) -> bool {
        let Some(source) = text.and_then(MediaSource::parse_text) else {
            self.sender.toast(tr!("toast-clipboard-empty"));
            return false;
        };
        self.handle_sources(vec![source])
    }

    fn menu(&self) -> Vec<Vec<MenuItem<Message>>> {
        let mut open_section = vec![
            MenuItem::new(tr!("action-open-file"), Message::ChooseFile),
            MenuItem::new(tr!("action-open-url"), Message::ShowUrlDialog),
            MenuItem::new(tr!("action-paste"), Message::Paste),
        ];
        if matches!(self.session, Session::Playing(_)) {
            open_section.push(MenuItem::new(
                tr!("action-load-subtitles"),
                Message::ChooseSubtitleFile,
            ));
        }
        let mut sections = vec![open_section];
        if matches!(self.session, Session::Playing(_)) {
            sections.push(vec![MenuItem::new(
                tr!("action-back-to-start"),
                Message::BackToStart,
            )]);
        } else if !self.state.recents.is_empty() {
            sections.push(vec![
                MenuItem::new(tr!("action-clear-recents"), Message::ClearRecents).destructive(),
            ]);
        }
        sections
    }

    fn shortcuts() -> Vec<ShortcutSection> {
        let pair = |label: String, keys: &[&str]| {
            (
                label,
                keys.iter().map(|key| (*key).to_owned()).collect::<Vec<_>>(),
            )
        };
        vec![
            ShortcutSection {
                title: tr!("shortcut-section-playback"),
                shortcuts: vec![
                    pair(tr!("shortcut-play-pause"), &["space", "k"]),
                    pair(tr!("shortcut-seek-forward"), &["Right"]),
                    pair(tr!("shortcut-seek-backward"), &["Left"]),
                    pair(tr!("shortcut-jump-forward"), &["l"]),
                    pair(tr!("shortcut-jump-backward"), &["j"]),
                    pair(tr!("shortcut-volume-up"), &["Up"]),
                    pair(tr!("shortcut-volume-down"), &["Down"]),
                    pair(tr!("shortcut-mute"), &["m"]),
                    pair(tr!("shortcut-speed-up"), &["bracketright"]),
                    pair(tr!("shortcut-speed-down"), &["bracketleft"]),
                ],
            },
            ShortcutSection {
                title: tr!("shortcut-section-window"),
                shortcuts: vec![
                    pair(tr!("shortcut-fullscreen"), &["f", "F11"]),
                    pair(tr!("shortcut-exit-fullscreen"), &["Escape"]),
                    pair(tr!("action-back-to-start"), &["<Alt>Left"]),
                    pair(tr!("action-open-file"), &["<Control>o"]),
                    pair(tr!("action-open-url"), &["<Control>l"]),
                    pair(tr!("action-paste"), &["<Control>v"]),
                    pair(tr!("action-load-subtitles"), &["<Control><Shift>s"]),
                ],
            },
        ]
    }
}

impl App for Reel {
    type Message = Message;

    fn update(&mut self, message: Message) {
        let _ = self.apply(message);
    }

    fn update_changed(&mut self, message: Message) -> bool {
        self.apply(message)
    }

    fn subscriptions(&self, _cx: &Context) -> Vec<Subscription<Message>> {
        match &self.session {
            Session::Playing(active) => vec![active.player.updates().map(Message::PlayerState)],
            _ => Vec::new(),
        }
    }

    fn body(&self, cx: &Context) -> Body<Message> {
        self.chrome
            .toolbar_height
            .set(toolbar_height(cx.style().corner_scale));
        let window_title = match &self.session {
            Session::Start => tr!("app-title"),
            Session::Loading { title, .. } | Session::Error { title, .. } => {
                tr!("window-title", title = title.clone())
            }
            Session::Playing(active) => tr!("window-title", title = active.title.clone()),
        };

        let mut body = Body::page(ui::build_page(self, cx))
            .window_title(window_title)
            .menu(self.menu())
            .shortcuts(Self::shortcuts())
            .on_window_change(Message::WindowChanged)
            .on_close(Message::CloseRequested);

        if self.url_dialog_open {
            body = body.over([ui::open_url_dialog(&self.url_input)]);
        } else if self.confirm_clear_recents && !self.state.recents.is_empty() {
            body = body.over([ui::clear_recents_alert(self.state.recents.len())]);
        } else {
            body = body
                .shortcut("<Control>o", Message::ChooseFile)
                .shortcut("<Control>l", Message::ShowUrlDialog)
                .shortcut("<Control>v", Message::Paste)
                .shortcut("F11", Message::ToggleFullscreen);
            if matches!(self.session, Session::Playing(_)) {
                body = body
                    .shortcut("f", Message::ToggleFullscreen)
                    .shortcut("<Alt>Left", Message::BackToStart)
                    .shortcut("<Control><Shift>s", Message::ChooseSubtitleFile)
                    .shortcut("k", Message::Video(VideoEvent::TogglePlay))
                    .shortcut(
                        "j",
                        Message::SeekRelative(-JUMP_SEEK_STEP.as_secs().cast_signed()),
                    )
                    .shortcut(
                        "l",
                        Message::SeekRelative(JUMP_SEEK_STEP.as_secs().cast_signed()),
                    )
                    .shortcut("bracketleft", Message::StepRate(-1))
                    .shortcut("bracketright", Message::StepRate(1));
            }
            if self.chrome.fullscreen {
                body = body.shortcut("Escape", Message::ExitFullscreen);
            }
        }
        body
    }
}

fn resolve_dropped_sources(candidates: Vec<MediaSource>) -> (Option<MediaSource>, bool) {
    let mut had_empty_folder = false;
    for source in candidates {
        match source {
            MediaSource::File { path } if path.is_dir() => {
                if let Some(video_path) = first_video_in_folder(&path) {
                    return (Some(MediaSource::File { path: video_path }), false);
                }
                had_empty_folder = true;
            }
            other => {
                return (Some(other), false);
            }
        }
    }
    (None, had_empty_folder)
}

fn duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn discrete_video_changed(prev: &VideoState, next: &VideoState) -> bool {
    prev.playing != next.playing
        || prev.ended != next.ended
        || prev.buffering != next.buffering
        || prev.error != next.error
        || prev.muted != next.muted
        || (prev.rate - next.rate).abs() > f32::EPSILON
        || (prev.volume - next.volume).abs() > f32::EPSILON
        || prev.duration != next.duration
        || prev.coded_size != next.coded_size
        || prev.has_audio != next.has_audio
        || prev.audio_tracks != next.audio_tracks
        || prev.active_audio_track != next.active_audio_track
        || prev.subtitle_tracks != next.subtitle_tracks
        || prev.active_subtitle_track != next.active_subtitle_track
        || prev.subtitle_lines != next.subtitle_lines
        || prev.qualities != next.qualities
        || prev.active_quality != next.active_quality
}

fn default_state_file() -> PathBuf {
    meridian_dirs::state_home().join(ID).join("state.json")
}

#[cfg(test)]
mod tests;

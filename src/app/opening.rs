use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

use meridian_toolkit::{
    files,
    prelude::*,
    video::{StreamOptions, StreamSource, VideoMetadata, VideoPlayer},
};

use crate::{
    ID,
    playback::{first_video_in_folder, is_subtitle_path, mpris_identity, video_chooser_patterns},
    state::{MIN_RESUME_SECS, MediaSource},
    subtitles::{self, LoadedSubtitle},
    tr,
    url::{self, RemoteSubtitle, ResolvedStream, UrlKind, YT_DLP_TIMEOUT},
};

use super::{
    ActivePlayback, FileChooserError, Message, OpenRequest, PlayerOpenError, Reel, Session,
    SubtitleLoadError, UrlResolveError, duration_ms,
};

impl Reel {
    pub(super) fn handle_sources(&mut self, sources: Vec<MediaSource>) -> bool {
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

    pub(super) fn on_dropped_sources_resolved(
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

    pub(super) fn open_source(&mut self, source: MediaSource) {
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
                    title: title.clone(),
                    resolving_url: false,
                };
                let sink = self.sender.frame_sink();
                self.active_task = Some(self.sender.spawn(async move {
                    let result = VideoPlayer::open_async(&path, sink)
                        .await
                        .map_err(|err| PlayerOpenError::Failed(err.to_string()));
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
                        .map_err(|err| PlayerOpenError::Failed(err.to_string()));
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
            title,
            resolving_url: true,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.yt_dlp_cancel = Some(Arc::clone(&cancel));
        self.active_task = Some(self.sender.spawn(async move {
            let result = meridian_loop::off_thread(move || {
                url::resolve_with_yt_dlp(&url, YT_DLP_TIMEOUT, &cancel)
                    .map(Arc::new)
                    .map_err(UrlResolveError::from)
            })
            .await
            .unwrap_or(Err(UrlResolveError::WorkerStopped));
            Message::UrlResolved {
                generation,
                source,
                fallback_error,
                result,
            }
        }));
    }

    pub(super) fn on_url_resolved(
        &mut self,
        generation: u64,
        source: MediaSource,
        fallback_error: Option<String>,
        result: Result<Arc<ResolvedStream>, UrlResolveError>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.yt_dlp_cancel = None;
        let resolved = match result {
            Ok(resolved) => resolved,
            Err(error) => {
                let message = error.localized();
                let display = match fallback_error {
                    Some(direct) => format!("{direct} ({message})"),
                    None => message,
                };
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
                .map_err(|err| PlayerOpenError::Failed(err.to_string()));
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

    pub(super) fn on_player_opened(
        &mut self,
        open: OpenRequest,
        result: Result<VideoPlayer, PlayerOpenError>,
    ) -> bool {
        if open.generation != self.generation {
            return false;
        }
        let player = match result {
            Ok(player) => player,
            Err(error) => {
                self.on_player_open_failed(open, error.to_string());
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

    pub(super) fn attach_local_subtitles(
        &mut self,
        generation: u64,
        tracks: Vec<LoadedSubtitle>,
    ) -> bool {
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

    pub(super) fn attach_external_subtitles(
        &mut self,
        generation: u64,
        task_id: u64,
        results: Vec<Result<LoadedSubtitle, SubtitleLoadError>>,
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
                        .toast(tr!("toast-subtitle-failed", error = error.localized()));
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

    pub(super) fn open_video_chooser(&mut self) {
        let asked = files::Asked::new(tr!("dialog-open-file-title"))
            .filter(tr!("filter-video"), video_chooser_patterns());
        self.chooser_task = Some(self.sender.spawn(async move {
            let result = files::open(asked)
                .await
                .map_err(|err| FileChooserError::Portal(err.to_string()));
            Message::FileChosen(result)
        }));
    }

    pub(super) fn open_subtitle_chooser(&mut self) {
        let asked = files::Asked::new(tr!("dialog-open-subtitle-title")).filter(
            tr!("filter-subtitles"),
            ["*.srt", "*.vtt", "*.ass", "*.ssa"],
        );
        self.chooser_task = Some(self.sender.spawn(async move {
            let result = files::open(asked)
                .await
                .map_err(|err| FileChooserError::Portal(err.to_string()));
            Message::SubtitleFileChosen(result)
        }));
    }

    pub(super) fn on_file_chosen(
        &mut self,
        result: Result<Vec<PathBuf>, FileChooserError>,
    ) -> bool {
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
                self.sender
                    .toast(tr!("toast-cannot-choose", error = error.to_string()));
                false
            }
        }
    }

    pub(super) fn on_subtitle_chosen(
        &mut self,
        result: Result<Vec<PathBuf>, FileChooserError>,
    ) -> bool {
        self.chooser_task = None;
        match result {
            Ok(paths) => {
                if !paths.is_empty() {
                    self.load_or_queue_subtitles(paths);
                }
                false
            }
            Err(error) => {
                self.sender
                    .toast(tr!("toast-cannot-choose", error = error.to_string()));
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
                        subtitles::load_subtitle_file(&path, None)
                            .map_err(|err| SubtitleLoadError::Read(err.to_string()))
                    })
                    .collect()
            })
            .await
            .unwrap_or_else(|_| vec![Err(SubtitleLoadError::WorkerStopped)]);
            Message::ExternalSubtitlesReady {
                generation,
                task_id,
                results,
            }
        });
        self.external_subtitle_tasks.push((task_id, task));
    }

    pub(super) fn submit_url_dialog(&mut self) {
        let trimmed = self.url_input.trim().to_owned();
        if trimmed.is_empty() || url::classify_url(&trimmed).is_err() {
            return;
        }
        self.url_dialog_open = false;
        self.url_input.clear();
        self.open_source(MediaSource::Url { url: trimmed });
    }

    pub(super) fn request_paste(&self) {
        self.sender
            .read_clipboard_files(Message::ClipboardFilesRead);
    }

    pub(super) fn on_clipboard_files(&mut self, files: Option<ClipboardFiles>) -> bool {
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

    pub(super) fn on_clipboard_text(&mut self, text: Option<&str>) -> bool {
        let Some(source) = text.and_then(MediaSource::parse_text) else {
            self.sender.toast(tr!("toast-clipboard-empty"));
            return false;
        };
        self.handle_sources(vec![source])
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

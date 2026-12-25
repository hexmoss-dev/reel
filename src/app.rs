mod chrome;
mod opening;
#[cfg(test)]
mod tests;

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use meridian_toolkit::{
    prelude::*,
    video::{VideoEvent, VideoPlayer, VideoState},
};
use thiserror::Error;

use crate::{
    state::{MIN_RESUME_SECS, MediaSource, ReelState, StateSaver},
    subtitles::LoadedSubtitle,
    tr,
    url::{RemoteSubtitle, ResolvedStream, UrlError},
};

use chrome::StageChrome;

const PROGRESS_SAVE_INTERVAL: Duration = Duration::from_secs(5);
const SEEK_TICK_MIN_DELTA_MS: u64 = 250;
const PLAYBACK_RATES: &[f32] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

#[derive(Debug, Clone, Error)]
pub enum FileChooserError {
    #[error("{0}")]
    Portal(String),
}

#[derive(Debug, Clone, Error)]
pub enum UrlResolveError {
    #[error("{0}")]
    Resolve(#[from] UrlError),
    #[error("URL resolution worker stopped")]
    WorkerStopped,
}

impl UrlResolveError {
    pub fn localized(&self) -> String {
        match self {
            Self::Resolve(error) => error.localized(),
            Self::WorkerStopped => tr!("error-url-worker-stopped"),
        }
    }
}

#[derive(Debug, Clone, Error)]
pub enum PlayerOpenError {
    #[error("{0}")]
    Failed(String),
}

#[derive(Debug, Clone, Error)]
pub enum SubtitleLoadError {
    #[error("{0}")]
    Read(String),
    #[error("subtitle loader worker stopped")]
    WorkerStopped,
}

impl SubtitleLoadError {
    pub fn localized(&self) -> String {
        match self {
            Self::Read(error) => error.clone(),
            Self::WorkerStopped => tr!("error-subtitle-worker-stopped"),
        }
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
    ToolbarHover(bool),
    ChooseFile,
    FileChosen(Result<Vec<PathBuf>, FileChooserError>),
    ChooseSubtitleFile,
    SubtitleFileChosen(Result<Vec<PathBuf>, FileChooserError>),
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
        result: Result<Arc<ResolvedStream>, UrlResolveError>,
    },
    PlayerOpened {
        open: Box<OpenRequest>,
        result: Result<VideoPlayer, PlayerOpenError>,
    },
    LocalSubtitlesReady {
        generation: u64,
        tracks: Vec<LoadedSubtitle>,
    },
    ExternalSubtitlesReady {
        generation: u64,
        task_id: u64,
        results: Vec<Result<LoadedSubtitle, SubtitleLoadError>>,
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

    pub(crate) fn sender(&self) -> Sender<Message> {
        self.sender.clone()
    }

    fn apply(&mut self, message: Message) -> bool {
        match message {
            Message::DropHover(hover) => {
                let changed = self.chrome.drop_hover != hover;
                self.chrome.drop_hover = hover;
                return changed;
            }
            Message::ToolbarHover(in_toolbar) => {
                #[cfg(test)]
                {
                    self.chrome.pointer_messages += 1;
                }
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
        let prev = PlaybackStatus {
            playing: active.state.playing,
            ended: active.state.ended,
        };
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

        let current = PlaybackStatus {
            playing: active.state.playing,
            ended: active.state.ended,
        };
        if should_save_progress(prev, current, active.last_saved_at.elapsed()) {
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
        self.chrome.toolbar_hover_sent.set(false);
        self.generation = self.generation.wrapping_add(1);
        self.session = Session::Start;
        if self.chrome.fullscreen {
            self.set_fullscreen(false);
        }
    }
}

#[derive(Clone, Copy)]
struct PlaybackStatus {
    playing: bool,
    ended: bool,
}

fn should_save_progress(prev: PlaybackStatus, next: PlaybackStatus, elapsed: Duration) -> bool {
    (prev.playing && !next.playing)
        || (!prev.ended && next.ended)
        || (next.playing && !next.ended && elapsed >= PROGRESS_SAVE_INTERVAL)
}

pub(crate) fn duration_ms(duration: Duration) -> u64 {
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

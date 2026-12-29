//! Global menu bar definition for Reel windows, published over
//! `meridian-app-menu-v1` and folded into the in-window menu when no panel
//! host is active.

use meridian_toolkit::{MenuItem, TopMenu, video::VideoEvent};

use crate::tr;

use super::{ActivePlayback, Message, PLAYBACK_RATES, Reel, Session};

const SEEK_STEP_SECS: i64 = 5;
const JUMP_STEP_SECS: i64 = 10;
const VOLUME_STEP: f32 = 0.05;

pub(super) fn quick_menu(reel: &Reel) -> Vec<Vec<MenuItem<Message>>> {
    if matches!(reel.session, Session::Start) {
        vec![vec![MenuItem::new(tr!("action-paste"), Message::Paste)]]
    } else {
        vec![vec![
            MenuItem::new(tr!("action-open-file"), Message::ChooseFile),
            MenuItem::new(tr!("action-open-url"), Message::ShowUrlDialog),
        ]]
    }
}

pub(super) fn build(reel: &Reel) -> Vec<TopMenu<Message>> {
    let active = match &reel.session {
        Session::Playing(active) => Some(active.as_ref()),
        _ => None,
    };
    vec![
        file_menu(reel),
        playback_menu(active),
        audio_menu(reel, active),
        subtitles_menu(active),
        view_menu(reel, active),
    ]
}

fn file_menu(reel: &Reel) -> TopMenu<Message> {
    TopMenu::new(
        tr!("menu-file"),
        [
            vec![
                MenuItem::new(tr!("action-open-file"), Message::ChooseFile).shortcut("<Control>o"),
                MenuItem::new(tr!("action-open-url"), Message::ShowUrlDialog)
                    .shortcut("<Control>l"),
                MenuItem::new(tr!("action-paste"), Message::Paste).shortcut("<Control>v"),
            ],
            vec![
                MenuItem::new(tr!("action-back-to-start"), Message::BackToStart)
                    .shortcut("<Alt>Left")
                    .enabled(!matches!(reel.session, Session::Start)),
            ],
            vec![
                MenuItem::new(tr!("action-clear-recents"), Message::ClearRecents)
                    .enabled(!reel.state.recents.is_empty())
                    .destructive(),
            ],
        ],
    )
    .mnemonic('f')
}

fn playback_menu(active: Option<&ActivePlayback>) -> TopMenu<Message> {
    let playing_session = active.is_some();
    let is_playing = active.is_some_and(|playback| playback.state.playing);
    let rate = active.map_or(1.0, |playback| playback.state.rate);
    let play_label = if is_playing {
        tr!("action-pause")
    } else {
        tr!("action-play")
    };
    TopMenu::new(
        tr!("shortcut-section-playback"),
        [
            vec![
                MenuItem::new(play_label, Message::Video(VideoEvent::TogglePlay))
                    .shortcut("space")
                    .enabled(playing_session),
            ],
            seek_items(playing_session),
            vec![
                MenuItem::submenu(
                    tr!("menu-playback-speed"),
                    speed_sections(playing_session, rate),
                )
                .enabled(playing_session),
            ],
        ],
    )
    .mnemonic('p')
}

fn seek_items(playing_session: bool) -> Vec<MenuItem<Message>> {
    vec![
        MenuItem::new(
            tr!("shortcut-seek-forward"),
            Message::SeekRelative(SEEK_STEP_SECS),
        )
        .shortcut("Right")
        .enabled(playing_session),
        MenuItem::new(
            tr!("shortcut-seek-backward"),
            Message::SeekRelative(-SEEK_STEP_SECS),
        )
        .shortcut("Left")
        .enabled(playing_session),
        MenuItem::new(
            tr!("shortcut-jump-forward"),
            Message::SeekRelative(JUMP_STEP_SECS),
        )
        .shortcut("l")
        .enabled(playing_session),
        MenuItem::new(
            tr!("shortcut-jump-backward"),
            Message::SeekRelative(-JUMP_STEP_SECS),
        )
        .shortcut("j")
        .enabled(playing_session),
    ]
}

fn speed_sections(playing_session: bool, current_rate: f32) -> Vec<Vec<MenuItem<Message>>> {
    let rates: Vec<MenuItem<Message>> = PLAYBACK_RATES
        .iter()
        .map(|&speed| {
            MenuItem::new(
                format!("{speed}×"),
                Message::Video(VideoEvent::SetRate(speed)),
            )
            .radio((current_rate - speed).abs() < 0.01)
            .enabled(playing_session)
        })
        .collect();
    let max_rate = PLAYBACK_RATES.last().copied().unwrap_or(2.0);
    let min_rate = PLAYBACK_RATES.first().copied().unwrap_or(0.5);
    let steps = vec![
        MenuItem::new(tr!("shortcut-speed-up"), Message::StepRate(1))
            .shortcut("bracketright")
            .enabled(playing_session && current_rate < max_rate - 0.01),
        MenuItem::new(tr!("shortcut-speed-down"), Message::StepRate(-1))
            .shortcut("bracketleft")
            .enabled(playing_session && current_rate > min_rate + 0.01),
    ];
    vec![rates, steps]
}

fn audio_menu(reel: &Reel, active: Option<&ActivePlayback>) -> TopMenu<Message> {
    let has_audio = active.is_some_and(|playback| {
        playback.state.has_audio || !playback.state.audio_tracks.is_empty()
    });
    let volume = active.map_or(reel.state.volume, |playback| playback.state.volume);
    let muted = active.map_or(reel.state.muted, |playback| playback.state.muted);
    let mut sections = vec![vec![
        MenuItem::new(
            tr!("shortcut-volume-up"),
            Message::Video(VideoEvent::SetVolume((volume + VOLUME_STEP).min(1.0))),
        )
        .shortcut("Up")
        .enabled(has_audio && volume < 1.0 - 1e-4),
        MenuItem::new(
            tr!("shortcut-volume-down"),
            Message::Video(VideoEvent::SetVolume((volume - VOLUME_STEP).max(0.0))),
        )
        .shortcut("Down")
        .enabled(has_audio && volume > 1e-4),
        MenuItem::new(tr!("action-mute"), Message::Video(VideoEvent::ToggleMute))
            .checked(muted)
            .shortcut("m")
            .enabled(has_audio),
    ]];
    if let Some(playback) = active
        && !playback.state.audio_tracks.is_empty()
    {
        let mut tracks = Vec::with_capacity(playback.state.audio_tracks.len() + 1);
        tracks.push(MenuItem::heading(tr!("menu-audio-track")));
        for track in &playback.state.audio_tracks {
            tracks.push(
                MenuItem::new(
                    track.label.clone(),
                    Message::Video(VideoEvent::SelectAudioTrack(track.index)),
                )
                .radio(playback.state.active_audio_track == Some(track.index)),
            );
        }
        sections.push(tracks);
    }
    TopMenu::new(tr!("menu-audio"), sections).mnemonic('a')
}

fn subtitles_menu(active: Option<&ActivePlayback>) -> TopMenu<Message> {
    let playing_session = active.is_some();
    let mut sections = vec![vec![
        MenuItem::new(tr!("action-load-subtitles"), Message::ChooseSubtitleFile)
            .shortcut("<Control><Shift>s")
            .enabled(playing_session),
    ]];
    if let Some(playback) = active
        && !playback.state.subtitle_tracks.is_empty()
    {
        let mut tracks = Vec::with_capacity(playback.state.subtitle_tracks.len() + 1);
        tracks.push(
            MenuItem::new(
                tr!("action-subtitles-off"),
                Message::Video(VideoEvent::SelectSubtitleTrack(None)),
            )
            .radio(playback.state.active_subtitle_track.is_none()),
        );
        for track in &playback.state.subtitle_tracks {
            tracks.push(
                MenuItem::new(
                    track.label.clone(),
                    Message::Video(VideoEvent::SelectSubtitleTrack(Some(track.index))),
                )
                .radio(playback.state.active_subtitle_track == Some(track.index)),
            );
        }
        sections.push(tracks);
    }
    TopMenu::new(tr!("menu-subtitles"), sections).mnemonic('s')
}

fn view_menu(reel: &Reel, active: Option<&ActivePlayback>) -> TopMenu<Message> {
    let mut sections = vec![vec![
        MenuItem::new(tr!("action-enter-fullscreen"), Message::ToggleFullscreen)
            .checked(reel.chrome.fullscreen)
            .shortcut("F11"),
    ]];
    if let Some(playback) = active
        && !playback.state.qualities.is_empty()
    {
        let mut qualities = Vec::with_capacity(playback.state.qualities.len() + 1);
        qualities.push(MenuItem::heading(tr!("menu-quality")));
        for quality in &playback.state.qualities {
            qualities.push(
                MenuItem::new(
                    quality.label.clone(),
                    Message::Video(VideoEvent::SelectQuality(quality.index)),
                )
                .radio(playback.state.active_quality == Some(quality.index)),
            );
        }
        sections.push(qualities);
    }
    TopMenu::new(tr!("menu-view"), sections).mnemonic('v')
}

#[cfg(test)]
mod tests;

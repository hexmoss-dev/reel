use super::*;

#[test]
fn typed_app_errors_format_and_localize_cleanly() {
    let chooser = FileChooserError::Portal("portal closed".to_owned());
    assert_eq!(chooser.to_string(), "portal closed");

    let url_err = UrlResolveError::from(UrlError::MissingHost);
    assert_eq!(url_err.localized(), tr!("error-url-missing-host"));
    assert_eq!(
        UrlResolveError::WorkerStopped.localized(),
        tr!("error-url-worker-stopped")
    );

    let open_err = PlayerOpenError::Failed("decoder unavailable".to_owned());
    assert_eq!(open_err.to_string(), "decoder unavailable");

    let sub_read = SubtitleLoadError::Read("permission denied".to_owned());
    assert_eq!(sub_read.localized(), "permission denied");
    assert_eq!(
        SubtitleLoadError::WorkerStopped.localized(),
        tr!("error-subtitle-worker-stopped")
    );
}

#[test]
fn paused_and_ended_updates_do_not_trigger_periodic_progress_saves() {
    let playing = PlaybackStatus {
        playing: true,
        ended: false,
    };
    let paused = PlaybackStatus {
        playing: false,
        ended: false,
    };
    let ended = PlaybackStatus {
        playing: false,
        ended: true,
    };
    let past_interval = PROGRESS_SAVE_INTERVAL + Duration::from_secs(1);

    assert!(
        !should_save_progress(paused, paused, past_interval),
        "paused state updates must not rewrite progress every 5 s"
    );
    assert!(
        !should_save_progress(ended, ended, past_interval),
        "ended state updates must not rewrite progress every 5 s"
    );
    assert!(
        should_save_progress(playing, paused, Duration::ZERO),
        "transition to paused must save progress immediately"
    );
    assert!(
        should_save_progress(playing, ended, Duration::ZERO),
        "transition to ended must save progress immediately"
    );
    assert!(
        should_save_progress(paused, ended, Duration::ZERO),
        "paused-to-ended transition must save progress immediately"
    );
    assert!(
        !should_save_progress(
            playing,
            playing,
            PROGRESS_SAVE_INTERVAL.saturating_sub(Duration::from_millis(1)),
        ),
        "playing updates before the save interval wait"
    );
    assert!(
        should_save_progress(playing, playing, PROGRESS_SAVE_INTERVAL),
        "playing updates at or past the save interval persist progress"
    );
}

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

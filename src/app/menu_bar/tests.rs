use std::{fs, path::Path};

use meridian_toolkit::testing::AppDriver;

use crate::{
    app::{Message, Reel, Session},
    app_about,
    state::MediaSource,
    tests::write_test_mp4,
    tr,
};

struct ItemInfo {
    id: u32,
    enabled: bool,
    destructive: bool,
    toggle: String,
    accelerator: Option<String>,
}

fn menu_driver(dir: &Path) -> AppDriver<Reel> {
    let state_file = dir.join("state.json");
    AppDriver::with_about(app_about(), 960.0, 600.0, move |sender| {
        Reel::new(sender, state_file, false)
    })
}

fn playing_driver(dir: &Path) -> AppDriver<Reel> {
    let video = write_test_mp4(dir, "movie.mp4");
    fs::write(
        dir.join("movie.uk.srt"),
        "1\n00:00:00,000 --> 00:00:02,000\nLine\n",
    )
    .unwrap();
    let mut driver = menu_driver(dir);
    driver.send(Message::OpenSource(MediaSource::File { path: video }));
    driver.run_until("video opened with audio and subtitle tracks", |d| {
        d.with(|reel| match &reel.session {
            Session::Playing(active) => {
                active.state.audio_tracks.len() == 2 && active.state.subtitle_tracks.len() == 2
            }
            _ => false,
        })
    });
    driver
}

fn find_item(driver: &AppDriver<Reel>, menu_label: &str, item_label: &str) -> ItemInfo {
    let snapshot = driver.app_menu_snapshot().expect("global menu snapshot");
    let menu = snapshot
        .menus
        .iter()
        .find(|m| m.label == menu_label)
        .unwrap_or_else(|| panic!("menu {menu_label:?} missing"));
    let item = menu
        .items
        .iter()
        .find(|i| i.label == item_label)
        .unwrap_or_else(|| panic!("item {item_label:?} missing in {menu_label:?}"));
    ItemInfo {
        id: item.id,
        enabled: item.enabled,
        destructive: item.destructive,
        toggle: format!("{:?}", item.toggle),
        accelerator: item.accelerator.clone(),
    }
}

fn find_submenu_item(
    driver: &AppDriver<Reel>,
    menu_label: &str,
    submenu_label: &str,
    item_label: &str,
) -> ItemInfo {
    let snapshot = driver.app_menu_snapshot().expect("global menu snapshot");
    let menu = snapshot
        .menus
        .iter()
        .find(|m| m.label == menu_label)
        .unwrap_or_else(|| panic!("menu {menu_label:?} missing"));
    let submenu = menu
        .items
        .iter()
        .find(|i| i.label == submenu_label)
        .unwrap_or_else(|| panic!("submenu {submenu_label:?} missing in {menu_label:?}"));
    parse_debug_item(&format!("{:?}", submenu.kind), submenu_label, item_label)
}

fn parse_debug_item(debug: &str, submenu_label: &str, item_label: &str) -> ItemInfo {
    let needle = format!(", label: {item_label:?},");
    let pos = debug
        .find(&needle)
        .unwrap_or_else(|| panic!("item {item_label:?} missing in {submenu_label:?}: {debug}"));
    let before = &debug[..pos];
    let id_start = before.rfind("id: ").map_or_else(
        || panic!("missing id before {item_label:?} in {debug}"),
        |idx| idx + 4,
    );
    let id: u32 = before[id_start..]
        .parse()
        .unwrap_or_else(|err| panic!("invalid id in {debug}: {err}"));
    let after = &debug[pos..];
    let entry = after.split_once('}').map_or(after, |(item, _)| item);
    let toggle = entry
        .split_once("toggle: ")
        .and_then(|(_, rest)| rest.split_once(", icon:"))
        .map_or_else(
            || panic!("missing toggle for {item_label:?} in {debug}"),
            |(value, _)| value.to_owned(),
        );
    ItemInfo {
        id,
        enabled: entry.contains("enabled: true"),
        destructive: entry.contains("destructive: true"),
        toggle,
        accelerator: None,
    }
}

fn assert_menu_delta(before: &[String], after: &[String], labels: &[String], expected: usize) {
    for text in labels {
        let added = after.iter().filter(|t| *t == text).count()
            - before.iter().filter(|t| *t == text).count();
        assert_eq!(added, expected, "unexpected delta for {text:?} in menu");
    }
}

#[test]
fn snapshot_publishes_app_menu_and_five_top_menus_with_start_state() {
    let dir = tempfile::tempdir().unwrap();
    let driver = menu_driver(dir.path());
    let snapshot = driver.app_menu_snapshot().expect("global menu snapshot");

    let headers: Vec<(&str, Option<char>)> = snapshot
        .menus
        .iter()
        .map(|menu| (menu.label.as_str(), menu.mnemonic))
        .collect();
    let expected = [
        (tr!("app-title"), None),
        (tr!("menu-file"), Some('f')),
        (tr!("shortcut-section-playback"), Some('p')),
        (tr!("menu-audio"), Some('a')),
        (tr!("menu-subtitles"), Some('s')),
        (tr!("menu-view"), Some('v')),
    ];
    let expected_refs: Vec<(&str, Option<char>)> = expected
        .iter()
        .map(|(label, mnemonic)| (label.as_str(), *mnemonic))
        .collect();
    assert_eq!(headers, expected_refs);

    let open = find_item(&driver, &tr!("menu-file"), &tr!("action-open-file"));
    assert!(open.enabled && open.accelerator.as_deref() == Some("Ctrl+O"));
    assert!(!find_item(&driver, &tr!("menu-file"), &tr!("action-back-to-start")).enabled);
    let clear = find_item(&driver, &tr!("menu-file"), &tr!("action-clear-recents"));
    assert!(!clear.enabled && clear.destructive);

    let playback = tr!("shortcut-section-playback");
    assert!(!find_item(&driver, &playback, &tr!("action-play")).enabled);
    assert!(!find_item(&driver, &playback, &tr!("menu-playback-speed")).enabled);
    assert!(!find_item(&driver, &tr!("menu-audio"), &tr!("action-mute")).enabled);
    assert!(
        !find_item(
            &driver,
            &tr!("menu-subtitles"),
            &tr!("action-load-subtitles")
        )
        .enabled
    );

    let fullscreen = find_item(&driver, &tr!("menu-view"), &tr!("action-enter-fullscreen"));
    assert!(fullscreen.enabled && fullscreen.toggle == "Checkbox(false)");
    assert_eq!(fullscreen.accelerator.as_deref(), Some("F11"));
}

#[test]
fn playback_and_audio_menus_switch_speed_mute_and_audio_tracks() {
    let dir = tempfile::tempdir().unwrap();
    let mut driver = playing_driver(dir.path());
    let playback = tr!("shortcut-section-playback");
    let speed_menu = tr!("menu-playback-speed");

    assert!(find_item(&driver, &playback, &speed_menu).enabled);
    assert_eq!(
        find_submenu_item(&driver, &playback, &speed_menu, "1×").toggle,
        "Radio(true)"
    );
    let fast = find_submenu_item(&driver, &playback, &speed_menu, "1.5×");
    assert!(fast.enabled && driver.activate_global_menu_item(fast.id));
    assert_eq!(
        find_submenu_item(&driver, &playback, &speed_menu, "1.5×").toggle,
        "Radio(true)"
    );

    let audio = tr!("menu-audio");
    let mute = find_item(&driver, &audio, &tr!("action-mute"));
    assert!(mute.enabled && mute.toggle == "Checkbox(false)");
    assert!(driver.activate_global_menu_item(mute.id));
    driver.run_until("muted state applied", |d| d.with(|reel| reel.state.muted));
    assert_eq!(
        find_item(&driver, &audio, &tr!("action-mute")).toggle,
        "Checkbox(true)"
    );

    let track_label = driver.with(|reel| match &reel.session {
        Session::Playing(active) => active.state.audio_tracks[1].label.clone(),
        _ => panic!("expected playing"),
    });
    let track = find_item(&driver, &audio, &track_label);
    assert!(track.toggle == "Radio(false)" && driver.activate_global_menu_item(track.id));
    if has_pipewire_socket() {
        driver.run_until("second audio track active", |d| {
            d.with(|reel| match &reel.session {
                Session::Playing(active) => active.state.active_audio_track == Some(1),
                _ => false,
            })
        });
        assert_eq!(
            find_item(&driver, &audio, &track_label).toggle,
            "Radio(true)"
        );
    }
}

fn has_pipewire_socket() -> bool {
    let name = std::env::var_os("PIPEWIRE_REMOTE")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "pipewire-0".into());
    let dir = std::env::var_os("PIPEWIRE_RUNTIME_DIR")
        .filter(|value| !value.is_empty())
        .or_else(|| std::env::var_os("XDG_RUNTIME_DIR").filter(|value| !value.is_empty()));
    dir.is_some_and(|dir| Path::new(&dir).join(name).exists())
}

#[test]
fn subtitles_view_and_file_menus_dispatch_tracks_fullscreen_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut driver = playing_driver(dir.path());
    let subtitles = tr!("menu-subtitles");

    assert!(find_item(&driver, &subtitles, &tr!("action-load-subtitles")).enabled);
    let off = find_item(&driver, &subtitles, &tr!("action-subtitles-off"));
    assert!(driver.activate_global_menu_item(off.id));
    assert_eq!(
        find_item(&driver, &subtitles, &tr!("action-subtitles-off")).toggle,
        "Radio(true)"
    );

    let first_sub_label = driver.with(|reel| match &reel.session {
        Session::Playing(active) => active.state.subtitle_tracks[0].label.clone(),
        _ => panic!("expected playing"),
    });
    let first_sub = find_item(&driver, &subtitles, &first_sub_label);
    assert!(driver.activate_global_menu_item(first_sub.id));
    assert_eq!(
        find_item(&driver, &subtitles, &first_sub_label).toggle,
        "Radio(true)"
    );

    let view = tr!("menu-view");
    let fs_item = find_item(&driver, &view, &tr!("action-enter-fullscreen"));
    assert!(driver.activate_global_menu_item(fs_item.id));
    assert_eq!(driver.fullscreen_asked(), Some(true));
    assert_eq!(
        find_item(&driver, &view, &tr!("action-enter-fullscreen")).toggle,
        "Checkbox(true)"
    );

    let file = tr!("menu-file");
    let back = find_item(&driver, &file, &tr!("action-back-to-start"));
    assert!(back.enabled && driver.activate_global_menu_item(back.id));
    assert!(driver.with(|reel| matches!(reel.session, Session::Start)));
    assert!(find_item(&driver, &file, &tr!("action-clear-recents")).enabled);
}

#[test]
fn modal_dialog_suppresses_global_menu_and_fallback_menu_folds_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let mut driver = menu_driver(dir.path());
    let top_menus = [
        tr!("menu-file"),
        tr!("shortcut-section-playback"),
        tr!("menu-audio"),
        tr!("menu-subtitles"),
        tr!("menu-view"),
    ];

    let open_url = find_item(&driver, &tr!("menu-file"), &tr!("action-open-url"));
    assert!(driver.activate_global_menu_item(open_url.id));
    assert!(driver.with(|reel| reel.url_dialog_open));
    let fs_id = find_item(&driver, &tr!("menu-view"), &tr!("action-enter-fullscreen")).id;
    assert!(!driver.activate_global_menu_item(fs_id));
    driver.send(Message::CloseUrlDialog);

    let before = driver.texts();
    driver.press("Window Menu");
    let after = driver.texts();
    assert_menu_delta(&before, &after, &[tr!("action-paste")], 1);
    assert_menu_delta(&before, &after, &top_menus, 1);
    driver.shortcut("Escape");

    driver.set_global_menu_active(true);
    let before_active = driver.texts();
    driver.press("Window Menu");
    let after_active = driver.texts();
    assert_menu_delta(&before_active, &after_active, &top_menus, 0);
    assert_menu_delta(&before_active, &after_active, &[tr!("action-paste")], 1);
}

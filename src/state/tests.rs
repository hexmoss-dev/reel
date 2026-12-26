use super::*;

#[test]
fn effective_resume_resets_near_start_near_end_and_on_eof() {
    let ten_min = Duration::from_mins(10);
    assert_eq!(
        effective_resume_ms(Duration::from_secs(2), ten_min, false),
        0
    );
    assert_eq!(
        effective_resume_ms(Duration::from_mins(2), ten_min, false),
        120_000
    );
    assert_eq!(
        effective_resume_ms(Duration::from_secs(575), ten_min, false),
        0
    );
    assert_eq!(
        effective_resume_ms(Duration::from_secs(596), ten_min, false),
        0
    );
    assert_eq!(
        effective_resume_ms(Duration::from_mins(2), ten_min, true),
        0
    );
}

#[test]
fn state_persists_recents_resume_and_handles_remove_and_clear() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("org.hexmoss.Reel/state.json");

    let file_src = MediaSource::File {
        path: PathBuf::from("/videos/sample.mkv"),
    };
    let url_src = MediaSource::Url {
        url: "https://example.org/watch/clip.mp4".to_owned(),
    };

    let mut state = ReelState {
        volume: 0.75,
        muted: true,
        ..ReelState::default()
    };
    state.record_open(&file_src, "Sample Movie");
    state.record_progress(
        &file_src,
        "Sample Movie",
        Duration::from_secs(95),
        Duration::from_mins(10),
        false,
    );
    state.record_open(&url_src, "Clip");
    state.save(&path);

    let loaded = ReelState::load(&path);
    assert!((loaded.volume - 0.75).abs() < 1e-6);
    assert!(loaded.muted);
    assert_eq!(loaded.recents.len(), 2);
    assert_eq!(loaded.recents[0].source, url_src);
    assert_eq!(loaded.recents[1].source, file_src);
    assert_eq!(loaded.resume_position(&file_src), Duration::from_secs(95));

    let mut updated = loaded;
    updated.record_progress(
        &file_src,
        "Sample Movie",
        Duration::from_secs(598),
        Duration::from_mins(10),
        false,
    );
    assert_eq!(updated.resume_position(&file_src), Duration::ZERO);

    assert!(updated.remove_recent(&url_src));
    assert_eq!(updated.recents.len(), 1);
    updated.clear_recents();
    assert_eq!(updated.recents, Vec::new());
}

#[test]
fn parse_text_recognizes_paths_file_uris_and_http_urls() {
    assert_eq!(
        MediaSource::parse_text("  https://media.example.org/live.m3u8  "),
        Some(MediaSource::Url {
            url: "https://media.example.org/live.m3u8".to_owned()
        })
    );
    assert_eq!(
        MediaSource::parse_text("file:///tmp/my%20clip.mp4"),
        Some(MediaSource::File {
            path: PathBuf::from("/tmp/my clip.mp4")
        })
    );
    assert_eq!(
        MediaSource::parse_text("/tmp/demo.mkv"),
        Some(MediaSource::File {
            path: PathBuf::from("/tmp/demo.mkv")
        })
    );
    assert_eq!(MediaSource::parse_text("not a url"), None);
}

#[test]
fn load_recovers_from_corrupt_state_json() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    fs::write(&path, "{not json").unwrap();
    let state = ReelState::load(&path);
    assert_eq!(state, ReelState::default());
}

#[test]
fn state_saver_persists_latest_snapshot_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let saver = StateSaver::background(path.clone());
    let src = MediaSource::File {
        path: PathBuf::from("/videos/ordered.mkv"),
    };

    for step in 1..=20_u64 {
        let mut snapshot = ReelState::default();
        snapshot.record_open(&src, "Ordered");
        snapshot.record_progress(
            &src,
            "Ordered",
            Duration::from_secs(step * 10),
            Duration::from_mins(20),
            false,
        );
        saver.save_async(snapshot);
    }

    let mut final_state = ReelState::default();
    final_state.record_open(&src, "Ordered");
    final_state.record_progress(
        &src,
        "Ordered",
        Duration::from_mins(7),
        Duration::from_mins(20),
        false,
    );
    saver.save_sync(final_state);

    let loaded = ReelState::load(&path);
    assert_eq!(loaded.resume_position(&src), Duration::from_mins(7));
}

#[test]
fn load_rejects_fifo_and_non_regular_files_without_blocking() {
    use std::{fs::OpenOptions, process::Command, sync::mpsc};

    let dir = tempfile::tempdir().unwrap();
    assert_eq!(ReelState::load(dir.path()), ReelState::default());
    assert_eq!(
        ReelState::load(Path::new("/dev/null")),
        ReelState::default()
    );

    let fifo_path = dir.path().join("state.fifo");
    let status = Command::new("mkfifo").arg(&fifo_path).status().unwrap();
    assert!(status.success(), "mkfifo failed");

    let (tx, rx) = mpsc::channel();
    let fifo_for_thread = fifo_path.clone();
    let handle = thread::spawn(move || {
        let state = ReelState::load(&fifo_for_thread);
        let _ = tx.send(state);
    });

    if let Ok(state) = rx.recv_timeout(Duration::from_millis(500)) {
        handle.join().unwrap();
        assert_eq!(state, ReelState::default());
    } else {
        drop(OpenOptions::new().write(true).open(&fifo_path));
        let _ = handle.join();
        panic!("loading a FIFO blocked instead of rejecting immediately");
    }
}

#[test]
fn load_rejects_oversized_state_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("oversized.json");
    let max_bytes = usize::try_from(MAX_STATE_BYTES).unwrap();
    let prefix = r#"{"version":1,"volume":0.25,"muted":true,"recents":[]}"#;
    let mut raw = String::with_capacity(max_bytes + 16);
    raw.push_str(prefix);
    raw.extend(std::iter::repeat_n(' ', max_bytes + 1 - prefix.len()));
    fs::write(&path, raw).unwrap();

    let loaded = ReelState::load(&path);
    assert_eq!(
        loaded,
        ReelState::default(),
        "state file exceeding MAX_STATE_BYTES must be rejected and return defaults"
    );
}

#[test]
fn save_does_not_follow_predictable_tmp_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let victim = dir.path().join("victim.txt");
    fs::write(&victim, "untouched").unwrap();

    let next_seq = TMP_SEQ.load(Ordering::Relaxed);
    let predicted = dir
        .path()
        .join(format!("state.{}.{next_seq}.tmp", std::process::id()));
    std::os::unix::fs::symlink(&victim, &predicted).unwrap();

    let state = ReelState {
        volume: 0.5,
        muted: true,
        ..ReelState::default()
    };
    state.save(&path);

    assert_eq!(
        fs::read_to_string(&victim).unwrap(),
        "untouched",
        "ReelState::save must not follow a pre-existing symlink at a predictable temp name"
    );
    let loaded = ReelState::load(&path);
    assert!((loaded.volume - 0.5).abs() < 1e-6);
    assert!(loaded.muted);
}

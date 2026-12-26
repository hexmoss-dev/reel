use super::*;

#[test]
fn duration_formatting_handles_minutes_and_hours() {
    assert_eq!(format_duration(Duration::ZERO), "0:00");
    assert_eq!(format_duration(Duration::from_secs(9)), "0:09");
    assert_eq!(format_duration(Duration::from_secs(75)), "1:15");
    assert_eq!(format_duration(Duration::from_secs(3661)), "1:01:01");
}

#[test]
fn subtitle_extension_check_matches_supported_formats() {
    assert!(is_subtitle_path(Path::new("/clips/movie.srt")));
    assert!(is_subtitle_path(Path::new("/clips/movie.VTT")));
    assert!(is_subtitle_path(Path::new("/clips/movie.ass")));
    assert!(is_subtitle_path(Path::new("/clips/movie.ssa")));
    assert!(!is_subtitle_path(Path::new("/clips/movie.mkv")));
}

#[test]
fn video_extension_check_matches_supported_formats() {
    for ext in VIDEO_EXTENSIONS {
        let path = PathBuf::from(format!("/clips/sample.{ext}"));
        assert!(is_video_path(&path), "expected .{ext} to be recognized");
        let upper = PathBuf::from(format!("/clips/sample.{}", ext.to_ascii_uppercase()));
        assert!(is_video_path(&upper), "expected uppercase .{ext} to match");
    }
    assert!(!is_video_path(Path::new("/clips/movie.srt")));
    assert!(!is_video_path(Path::new("/clips/notes.txt")));
}

#[test]
fn video_chooser_patterns_include_mime_and_every_advertised_extension() {
    let patterns = video_chooser_patterns();
    assert!(patterns.iter().any(|p| p == "video/*"));
    assert!(
        patterns
            .iter()
            .any(|p| p == "application/vnd.apple.mpegurl")
    );
    assert!(patterns.iter().any(|p| p == "application/x-mpegurl"));
    for ext in VIDEO_EXTENSIONS {
        let glob = format!("*.{ext}");
        assert!(
            patterns.iter().any(|p| p == &glob),
            "file chooser filter is missing {glob}"
        );
    }
}

#[test]
fn first_video_in_folder_uses_natural_order_and_skips_dotfiles() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(".hidden.mp4"), b"").unwrap();
    fs::write(dir.path().join("notes.txt"), b"").unwrap();
    fs::create_dir(dir.path().join("00_fake.mp4")).unwrap();
    fs::write(dir.path().join("clip10.mp4"), b"").unwrap();
    fs::write(dir.path().join("clip2.MKV"), b"").unwrap();

    assert_eq!(
        first_video_in_folder(dir.path()),
        Some(dir.path().join("clip2.MKV"))
    );
}

#[test]
fn first_video_in_folder_recurses_and_avoids_symlink_cycles() {
    let dir = tempfile::tempdir().unwrap();
    let hidden_dir = dir.path().join(".hidden_sub");
    fs::create_dir(&hidden_dir).unwrap();
    fs::write(hidden_dir.join("00.mp4"), b"").unwrap();

    let sub = dir.path().join("season1");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("ep1.webm"), b"").unwrap();

    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.path(), sub.join("loop")).unwrap();

    assert_eq!(
        first_video_in_folder(dir.path()),
        Some(sub.join("ep1.webm"))
    );
}

#[test]
fn first_video_in_folder_returns_none_when_empty() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("readme.md"), b"").unwrap();
    assert_eq!(first_video_in_folder(dir.path()), None);
}

#[test]
fn find_first_video_bounded_stops_at_directory_budget() {
    let dir = tempfile::tempdir().unwrap();
    for idx in 0..5 {
        fs::create_dir(dir.path().join(format!("dir-{idx:02}"))).unwrap();
    }
    fs::write(dir.path().join("dir-04/movie.mkv"), b"").unwrap();

    let mut visited = HashSet::new();
    let mut small_budget = ScanBudget {
        dirs_left: 3,
        entries_left: 100,
    };
    assert_eq!(
        find_first_video_bounded(dir.path(), 0, &mut visited, &mut small_budget),
        None
    );

    let mut visited = HashSet::new();
    let mut full_budget = ScanBudget {
        dirs_left: 10,
        entries_left: 100,
    };
    assert_eq!(
        find_first_video_bounded(dir.path(), 0, &mut visited, &mut full_budget),
        Some(dir.path().join("dir-04/movie.mkv"))
    );
}

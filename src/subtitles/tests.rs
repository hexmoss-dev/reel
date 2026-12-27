use meridian_media::subtitles::Subtitles;

use super::*;

#[test]
fn strip_ass_tags_removes_overrides_drawings_and_converts_breaks() {
    let raw =
        r"{\an8\pos(320,40)\c&H00FFFF&}First line\N{\i1}Second\hword{\i0}{\p1}m 0 0 l 10 10{\p0}";
    assert_eq!(strip_ass_tags(raw), "First line\nSecond word");
}

#[test]
fn parse_ass_to_vtt_produces_valid_webvtt_with_plain_text() {
    let ass = "\
[Script Info]
Title: Test

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:01.50,0:00:04.25,Default,,0,0,0,,{\\b1}Hello, world!{\\b0}\\NSecond line
Dialogue: 0,0:00:05.00,0:00:07.00,Default,,0,0,0,,{\\p1}m 0 0 l 5 5{\\p0}
";
    let vtt = parse_ass_to_vtt(ass);
    let parsed = Subtitles::parse(&vtt).expect("valid webvtt");
    assert_eq!(parsed.cues().len(), 1);
    assert_eq!(parsed.cues()[0].start, Duration::from_millis(1500));
    assert_eq!(parsed.cues()[0].end, Duration::from_millis(4250));
    assert_eq!(parsed.cues()[0].lines, vec!["Hello, world!", "Second line"]);
}

#[test]
fn discover_sidecar_subtitles_finds_matching_srt_vtt_and_ass_files() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("episode01.mkv");
    fs::write(&video, b"").unwrap();
    fs::write(dir.path().join("episode01.srt"), b"").unwrap();
    fs::write(dir.path().join("episode01.en.vtt"), b"").unwrap();
    fs::write(dir.path().join("episode01.forced.uk.ass"), b"").unwrap();
    fs::write(dir.path().join("episode02.srt"), b"").unwrap();
    fs::write(dir.path().join("episode01.txt"), b"").unwrap();

    let found = discover_sidecar_subtitles(&video);
    let names: Vec<&str> = found
        .iter()
        .filter_map(|sub| sub.path.file_name().and_then(|n| n.to_str()))
        .collect();
    assert_eq!(
        names,
        vec![
            "episode01.srt",
            "episode01.en.vtt",
            "episode01.forced.uk.ass"
        ]
    );
    assert_eq!(found[0].language, None);
    assert_eq!(found[1].language.as_deref(), Some("en"));
    assert_eq!(found[2].language.as_deref(), Some("uk"));
}

#[test]
fn extract_embedded_subtitles_ignores_non_mkv_mp4_containers() {
    let dir = tempfile::tempdir().unwrap();
    for (name, bytes) in [
        ("clip.avi", b"RIFF\x24\x00\x00\x00AVI LIST".as_slice()),
        (
            "stream.ts",
            &[0x47, 0x40, 0x00, 0x10, 0x00, 0x00, 0xB0, 0x0D],
        ),
        ("video.flv", b"FLV\x01\x05\x00\x00\x00\x09"),
        (
            "movie.mpg",
            &[0x00, 0x00, 0x01, 0xBA, 0x44, 0x00, 0x04, 0x00],
        ),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        assert!(
            extract_embedded_subtitles(&path).is_empty(),
            "unexpected embedded subtitles extracted from {name}"
        );
    }
}

#[test]
fn load_subtitle_file_rejects_oversized_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("oversized.srt");
    let prefix = "1\n00:00:01,000 --> 00:00:02,000\nHello\n\n";
    let max_bytes = usize::try_from(MAX_SUBTITLE_FILE_BYTES).unwrap();
    let mut raw = String::with_capacity(max_bytes + 16);
    raw.push_str(prefix);
    raw.extend(std::iter::repeat_n(' ', max_bytes + 1 - prefix.len()));
    fs::write(&path, raw).unwrap();

    let err = load_subtitle_file(&path, None)
        .expect_err("subtitle file exceeding MAX_SUBTITLE_FILE_BYTES must fail");
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn load_subtitle_file_and_embedded_reject_fifo_without_blocking() {
    use std::{fs::OpenOptions, process::Command, sync::mpsc, thread};

    let dir = tempfile::tempdir().unwrap();
    let fifo_path = dir.path().join("sub.srt");
    let status = Command::new("mkfifo").arg(&fifo_path).status().unwrap();
    assert!(status.success(), "mkfifo failed");

    let (tx, rx) = mpsc::channel();
    let sub_fifo = fifo_path.clone();
    let handle = thread::spawn(move || {
        let res = load_subtitle_file(&sub_fifo, None);
        let _ = tx.send(res);
    });
    if let Ok(res) = rx.recv_timeout(Duration::from_millis(500)) {
        handle.join().unwrap();
        assert!(res.is_err(), "load_subtitle_file must reject FIFO");
    } else {
        drop(OpenOptions::new().write(true).open(&fifo_path));
        let _ = handle.join();
        panic!("load_subtitle_file blocked on FIFO");
    }

    let (tx, rx) = mpsc::channel();
    let video_fifo = fifo_path.clone();
    let handle = thread::spawn(move || {
        let tracks = extract_embedded_subtitles(&video_fifo);
        let _ = tx.send(tracks);
    });
    if let Ok(tracks) = rx.recv_timeout(Duration::from_millis(500)) {
        handle.join().unwrap();
        assert!(
            tracks.is_empty(),
            "extract_embedded_subtitles must reject FIFO"
        );
    } else {
        drop(OpenOptions::new().write(true).open(&fifo_path));
        let _ = handle.join();
        panic!("extract_embedded_subtitles blocked on FIFO");
    }
}

#[test]
fn discover_sidecar_subtitles_follows_file_symlinks_and_skips_dirs_and_broken_links() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("movie.mkv");
    fs::write(&video, b"").unwrap();

    let target = dir.path().join("shared.srt");
    fs::write(&target, b"").unwrap();
    std::os::unix::fs::symlink(&target, dir.path().join("movie.en.srt")).unwrap();
    std::os::unix::fs::symlink(
        dir.path().join("missing.srt"),
        dir.path().join("movie.fr.srt"),
    )
    .unwrap();
    fs::create_dir(dir.path().join("movie.de.srt")).unwrap();

    let found = discover_sidecar_subtitles(&video);
    let names: Vec<&str> = found
        .iter()
        .filter_map(|sub| sub.path.file_name().and_then(|n| n.to_str()))
        .collect();
    assert_eq!(names, vec!["movie.en.srt"]);
}

#[test]
fn normalize_subtitle_text_handles_lf_crlf_bare_cr_and_vtt_timestamps() {
    let lf = "WEBVTT\n\n00:00:01.000 --> 00:00:03.500\n  Plain line  \n{\\i1}Styled\\NLine two\n";
    let crlf = lf.replace('\n', "\r\n");
    let bare_cr = lf.replace('\n', "\r");

    let expected = "WEBVTT\n\n00:00:01.000 --> 00:00:03.500\nPlain line\nStyled\nLine two\n";
    assert_eq!(normalize_subtitle_text(None, lf), expected);
    assert_eq!(normalize_subtitle_text(None, &crlf), expected);
    assert_eq!(normalize_subtitle_text(None, &bare_cr), expected);

    let vtt = cues_to_vtt(&[PlainCue {
        start: Duration::from_millis(3_661_042),
        end: Duration::from_millis(3_665_500),
        text: "  Hour cue  ".to_owned(),
    }]);
    assert_eq!(vtt, "WEBVTT\n\n01:01:01.042 --> 01:01:05.500\nHour cue\n\n");
}

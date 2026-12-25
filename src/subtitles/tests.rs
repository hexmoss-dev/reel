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

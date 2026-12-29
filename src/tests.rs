use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use meridian_toolkit::{
    OpenTarget, WindowGeometry, WindowState,
    testing::AppDriver,
    video::{LiveEncoderConfig, LiveVideoEncoder, VideoCodec, VideoEvent},
};

use crate::{
    app::{ActivePlayback, Message, Reel, Session},
    state::{MediaSource, ReelState},
    targets_to_messages,
};

fn new_driver(dir: &Path) -> AppDriver<Reel> {
    let state_file = dir.join("state.json");
    AppDriver::new(move |sender| Reel::new(sender, state_file, false))
}

fn mp4_box(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
    let size = (8 + body.len()) as u32;
    [&size.to_be_bytes()[..], &kind, body].concat()
}

fn full_box(kind: [u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut full = Vec::with_capacity(4 + body.len());
    full.push(version);
    full.extend_from_slice(&flags.to_be_bytes()[1..]);
    full.extend_from_slice(body);
    mp4_box(kind, &full)
}

fn split_annex_b(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if i + 4 <= data.len() && data[i..i + 4] == [0, 0, 0, 1] {
            starts.push((i, 4));
            i += 4;
        } else if data[i..i + 3] == [0, 0, 1] {
            starts.push((i, 3));
            i += 3;
        } else {
            i += 1;
        }
    }
    starts
        .iter()
        .enumerate()
        .filter_map(|(idx, &(pos, len))| {
            let end = starts.get(idx + 1).map_or(data.len(), |&(next, _)| next);
            let unit = &data[pos + len..end];
            (!unit.is_empty()).then_some(unit)
        })
        .collect()
}

fn tkhd(track_id: u32, width: u32, height: u32) -> Vec<u8> {
    let identity = [0x0001_0000_i32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];
    let mut body = vec![0_u8; 8];
    body.extend_from_slice(&track_id.to_be_bytes());
    body.extend_from_slice(&0_u32.to_be_bytes());
    body.extend_from_slice(&0_u32.to_be_bytes());
    body.extend_from_slice(&[0_u8; 16]);
    for entry in identity {
        body.extend_from_slice(&entry.to_be_bytes());
    }
    body.extend_from_slice(&(width << 16).to_be_bytes());
    body.extend_from_slice(&(height << 16).to_be_bytes());
    full_box(*b"tkhd", 0, 3, &body)
}

fn pack_iso639(lang: [u8; 3]) -> u16 {
    (u16::from(lang[0].saturating_sub(0x60)) << 10)
        | (u16::from(lang[1].saturating_sub(0x60)) << 5)
        | u16::from(lang[2].saturating_sub(0x60))
}

fn sample_tables(
    sample_desc: Vec<u8>,
    sample_count: u32,
    sample_delta: u32,
    sizes: &[u32],
    chunk_offset: u32,
    keyframes: bool,
) -> Vec<u8> {
    let stts = full_box(
        *b"stts",
        0,
        0,
        &[
            1_u32.to_be_bytes(),
            sample_count.to_be_bytes(),
            sample_delta.to_be_bytes(),
        ]
        .concat(),
    );
    let chunk_map = full_box(
        *b"stsc",
        0,
        0,
        &[
            1_u32.to_be_bytes(),
            1_u32.to_be_bytes(),
            sample_count.to_be_bytes(),
            1_u32.to_be_bytes(),
        ]
        .concat(),
    );
    let mut sz_body = Vec::with_capacity(8 + sizes.len() * 4);
    sz_body.extend_from_slice(&0_u32.to_be_bytes());
    sz_body.extend_from_slice(&sample_count.to_be_bytes());
    for &sz in sizes {
        sz_body.extend_from_slice(&sz.to_be_bytes());
    }
    let size_box = full_box(*b"stsz", 0, 0, &sz_body);
    let offset_box = full_box(
        *b"stco",
        0,
        0,
        &[1_u32.to_be_bytes(), chunk_offset.to_be_bytes()].concat(),
    );
    let mut children = vec![sample_desc, stts];
    if keyframes {
        let mut sync = Vec::with_capacity(4 + (sample_count as usize) * 4);
        sync.extend_from_slice(&sample_count.to_be_bytes());
        for idx in 1..=sample_count {
            sync.extend_from_slice(&idx.to_be_bytes());
        }
        children.push(full_box(*b"stss", 0, 0, &sync));
    }
    children.extend([chunk_map, size_box, offset_box]);
    mp4_box(*b"stbl", &children.concat())
}

fn build_video_trak(
    width: u32,
    height: u32,
    sps: &[u8],
    pps: &[u8],
    sizes: &[u32],
    offset: u32,
) -> Vec<u8> {
    let mut avc_cfg = vec![1, 0x42, 0xc0, 0x1e, 0xff, 0xe1];
    avc_cfg.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    avc_cfg.extend_from_slice(sps);
    avc_cfg.push(1);
    avc_cfg.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    avc_cfg.extend_from_slice(pps);

    let mut visual = vec![0_u8; 24];
    visual.extend_from_slice(&(width as u16).to_be_bytes());
    visual.extend_from_slice(&(height as u16).to_be_bytes());
    visual.extend_from_slice(&[0_u8; 50]);
    visual.extend_from_slice(&mp4_box(*b"avcC", &avc_cfg));

    let stsd = full_box(
        *b"stsd",
        0,
        0,
        &[1_u32.to_be_bytes().as_slice(), &mp4_box(*b"avc1", &visual)].concat(),
    );
    let count = sizes.len() as u32;
    let stbl = sample_tables(stsd, count, 90_000, sizes, offset, true);
    let mut mdhd = vec![0_u8; 8];
    mdhd.extend_from_slice(&90_000_u32.to_be_bytes());
    mdhd.extend_from_slice(&(count * 90_000).to_be_bytes());
    mdhd.extend_from_slice(&[0_u8; 4]);
    let hdlr = full_box(
        *b"hdlr",
        0,
        0,
        &[&[0_u8; 4][..], b"vide", &[0_u8; 12]].concat(),
    );
    let mdia = mp4_box(
        *b"mdia",
        &[
            full_box(*b"mdhd", 0, 0, &mdhd),
            hdlr,
            mp4_box(*b"minf", &stbl),
        ]
        .concat(),
    );
    mp4_box(*b"trak", &[tkhd(1, width, height), mdia].concat())
}

fn build_opus_trak(track_id: u32, lang: [u8; 3], size: u32, offset: u32) -> Vec<u8> {
    let mut dops = vec![0_u8, 2];
    dops.extend_from_slice(&312_u16.to_be_bytes());
    dops.extend_from_slice(&48_000_u32.to_be_bytes());
    dops.extend_from_slice(&0_i16.to_be_bytes());
    dops.push(0);

    let mut entry = vec![0_u8; 16];
    entry.extend_from_slice(&2_u16.to_be_bytes());
    entry.extend_from_slice(&16_u16.to_be_bytes());
    entry.extend_from_slice(&0_u32.to_be_bytes());
    entry.extend_from_slice(&(48_000_u32 << 16).to_be_bytes());
    entry.extend_from_slice(&mp4_box(*b"dOps", &dops));

    let stsd = full_box(
        *b"stsd",
        0,
        0,
        &[1_u32.to_be_bytes().as_slice(), &mp4_box(*b"Opus", &entry)].concat(),
    );
    let stbl = sample_tables(stsd, 1, 960, &[size], offset, false);
    let mut mdhd = vec![0_u8; 8];
    mdhd.extend_from_slice(&48_000_u32.to_be_bytes());
    mdhd.extend_from_slice(&960_u32.to_be_bytes());
    mdhd.extend_from_slice(&pack_iso639(lang).to_be_bytes());
    mdhd.extend_from_slice(&0_u16.to_be_bytes());
    let hdlr = full_box(
        *b"hdlr",
        0,
        0,
        &[&[0_u8; 4][..], b"soun", &[0_u8; 12]].concat(),
    );
    let mdia = mp4_box(
        *b"mdia",
        &[
            full_box(*b"mdhd", 0, 0, &mdhd),
            hdlr,
            mp4_box(*b"minf", &stbl),
        ]
        .concat(),
    );
    mp4_box(*b"trak", &[tkhd(track_id, 0, 0), mdia].concat())
}

fn build_tx3g_trak(track_id: u32, lang: [u8; 3], size: u32, offset: u32) -> Vec<u8> {
    let stsd = full_box(
        *b"stsd",
        0,
        0,
        &[&1_u32.to_be_bytes()[..], &mp4_box(*b"tx3g", &[0_u8; 8])].concat(),
    );
    let stbl = sample_tables(stsd, 1, 3_000, &[size], offset, false);
    let mut mdhd = vec![0_u8; 8];
    mdhd.extend_from_slice(&1_000_u32.to_be_bytes());
    mdhd.extend_from_slice(&3_000_u32.to_be_bytes());
    mdhd.extend_from_slice(&pack_iso639(lang).to_be_bytes());
    mdhd.extend_from_slice(&0_u16.to_be_bytes());
    let hdlr = full_box(
        *b"hdlr",
        0,
        0,
        &[&[0_u8; 4][..], b"sbtl", &[0_u8; 12], b"Embedded\0"].concat(),
    );
    let mdia = mp4_box(
        *b"mdia",
        &[
            full_box(*b"mdhd", 0, 0, &mdhd),
            hdlr,
            mp4_box(*b"minf", &stbl),
        ]
        .concat(),
    );
    mp4_box(*b"trak", &[tkhd(track_id, 0, 0), mdia].concat())
}

fn encode_test_h264(width: u32, height: u32, frames: u64) -> (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u32>) {
    let mut encoder = LiveVideoEncoder::open(LiveEncoderConfig {
        codec: VideoCodec::H264,
        width,
        height,
        fps: 1,
        bitrate_bps: 200_000,
    })
    .expect("H.264 encoder opens");
    let rgba = vec![80_u8; (width * height * 4) as usize];

    let mut sps = Vec::new();
    let mut pps = Vec::new();
    let mut video_payload = Vec::new();
    let mut video_sizes = Vec::new();

    for idx in 0..frames {
        encoder.request_keyframe();
        let frame = encoder
            .encode_rgba(&rgba, (width * 4) as usize, Duration::from_secs(idx))
            .expect("encodes frame");
        let start_len = video_payload.len();
        for unit in split_annex_b(&frame.data) {
            let nal_type = unit[0] & 0x1F;
            match nal_type {
                7 => sps = unit.to_vec(),
                8 => pps = unit.to_vec(),
                _ => {
                    video_payload.extend_from_slice(&(unit.len() as u32).to_be_bytes());
                    video_payload.extend_from_slice(unit);
                }
            }
        }
        video_sizes.push((video_payload.len() - start_len) as u32);
    }
    (sps, pps, video_payload, video_sizes)
}

fn build_mvhd(next_track_id: u32, duration_ms: u32) -> Vec<u8> {
    let mut mvhd = vec![0_u8; 8];
    mvhd.extend_from_slice(&1_000_u32.to_be_bytes());
    mvhd.extend_from_slice(&duration_ms.to_be_bytes());
    mvhd.extend_from_slice(&0x0001_0000_u32.to_be_bytes());
    mvhd.extend_from_slice(&0x0100_u16.to_be_bytes());
    mvhd.extend_from_slice(&[0_u8; 10]);
    for entry in [0x0001_0000_i32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
        mvhd.extend_from_slice(&entry.to_be_bytes());
    }
    mvhd.extend_from_slice(&[0_u8; 24]);
    mvhd.extend_from_slice(&next_track_id.to_be_bytes());
    full_box(*b"mvhd", 0, 0, &mvhd)
}

fn build_test_mp4_bytes(
    video: Option<(u32, u32)>,
    audio_langs: &[[u8; 3]],
    include_sub: bool,
) -> Vec<u8> {
    build_test_mp4_bytes_with_secs(video, 3, audio_langs, include_sub)
}

fn build_test_mp4_bytes_with_secs(
    video: Option<(u32, u32)>,
    secs: u64,
    audio_langs: &[[u8; 3]],
    include_sub: bool,
) -> Vec<u8> {
    let opus_silence = [0xF8_u8, 0xFF, 0xFE];
    let ftyp = mp4_box(*b"ftyp", b"isom\0\0\0\x01isomavc1");
    let base_offset = (ftyp.len() + 8) as u32;
    let mut mdat_body = Vec::new();
    let mut traks = Vec::new();
    let mut next_track_id = 1_u32;

    if let Some((width, height)) = video {
        let (sps, pps, video_payload, video_sizes) = encode_test_h264(width, height, secs);
        let offset = base_offset + mdat_body.len() as u32;
        mdat_body.extend_from_slice(&video_payload);
        traks.push(build_video_trak(
            width,
            height,
            &sps,
            &pps,
            &video_sizes,
            offset,
        ));
        next_track_id += 1;
    }
    for &lang in audio_langs {
        let offset = base_offset + mdat_body.len() as u32;
        mdat_body.extend_from_slice(&opus_silence);
        traks.push(build_opus_trak(
            next_track_id,
            lang,
            opus_silence.len() as u32,
            offset,
        ));
        next_track_id += 1;
    }
    if include_sub {
        let sub_text = b"Embedded caption";
        let sub_sample = [&(sub_text.len() as u16).to_be_bytes()[..], sub_text].concat();
        let offset = base_offset + mdat_body.len() as u32;
        mdat_body.extend_from_slice(&sub_sample);
        traks.push(build_tx3g_trak(
            next_track_id,
            *b"eng",
            sub_sample.len() as u32,
            offset,
        ));
        next_track_id += 1;
    }

    let mdat = mp4_box(*b"mdat", &mdat_body);
    let mut moov_children = vec![build_mvhd(next_track_id, (secs * 1_000) as u32)];
    moov_children.extend(traks);
    [ftyp, mdat, mp4_box(*b"moov", &moov_children.concat())].concat()
}

pub(crate) fn write_test_mp4(dir: &Path, name: &str) -> PathBuf {
    let bytes = build_test_mp4_bytes(Some((64, 64)), &[*b"eng", *b"ukr"], true);
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

fn write_long_test_mp4(dir: &Path, name: &str, secs: u64) -> PathBuf {
    let bytes = build_test_mp4_bytes_with_secs(Some((64, 64)), secs, &[], false);
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn start_page_shows_empty_actions_when_no_recents() {
    let dir = tempfile::tempdir().unwrap();
    let driver = new_driver(dir.path());
    assert!(driver.shows("Watch a Video"), "{:?}", driver.texts());
    assert!(driver.shows("Open File…"));
    assert!(driver.shows("Open URL…"));
}

fn hits_open_url(driver: &mut AppDriver<Reel>, x: f32, y: f32) -> bool {
    driver.click_at(x, y);
    if driver.with(|reel| reel.url_dialog_open) {
        driver.send(Message::CloseUrlDialog);
        true
    } else {
        false
    }
}

fn bisect_open_url_edge(
    driver: &mut AppDriver<Reel>,
    y: f32,
    mut inside: i32,
    mut outside: i32,
) -> f32 {
    if hits_open_url(driver, outside as f32, y) {
        return outside as f32;
    }
    while inside.abs_diff(outside) > 1 {
        let mid = i32::midpoint(inside, outside);
        if hits_open_url(driver, mid as f32, y) {
            inside = mid;
        } else {
            outside = mid;
        }
    }
    inside as f32
}

fn empty_start_open_url_x_span(
    driver: &mut AppDriver<Reel>,
    width: f32,
    height: f32,
) -> (f32, f32) {
    let mid_x = (width / 2.0) as i32;
    let y = (60..height as i32)
        .step_by(12)
        .rev()
        .find(|&y| hits_open_url(driver, mid_x as f32, y as f32))
        .unwrap_or_else(|| {
            panic!("Open URL button should span horizontal center of {width}x{height} window")
        }) as f32;

    let left = bisect_open_url_edge(driver, y, mid_x, 0);
    let right = bisect_open_url_edge(driver, y, mid_x, width as i32);
    (left, right)
}

#[test]
fn narrow_empty_start_centers_stacked_actions() {
    let dir = tempfile::tempdir().unwrap();
    let state_file = dir.path().join("state.json");
    let mut driver = AppDriver::with_size(420.0, 480.0, move |sender| {
        Reel::new(sender, state_file, false)
    });
    assert_eq!(
        driver.with(Reel::layout).tier,
        crate::ui::LayoutTier::Compact
    );

    let (left, right) = empty_start_open_url_x_span(&mut driver, 420.0, 480.0);
    let center = f32::midpoint(left, right);
    assert!(
        (center - 210.0).abs() <= 8.0,
        "expected stacked empty-state actions centered near x=210, got [{left}, {right}] (center={center})"
    );
}

#[test]
fn compact_empty_start_actions_fill_clamped_width_and_fit_narrow_viewports() {
    use crate::ui::{LayoutClass, LayoutTier};

    let dir = tempfile::tempdir().expect("tempdir");

    for (width, height, short, expected_width) in [
        (420.0, 480.0, false, 260.0),
        (480.0, 360.0, true, 260.0),
        (530.0, 500.0, false, 260.0),
        (280.0, 360.0, true, 240.0),
    ] {
        let state_file = dir.path().join(format!("state-{width}x{height}.json"));
        let mut driver = AppDriver::with_size(width, height, move |sender| {
            Reel::new(sender, state_file, false)
        });
        assert_eq!(
            driver.with(Reel::layout),
            LayoutClass {
                tier: LayoutTier::Compact,
                short,
            }
        );

        let (left, right) = empty_start_open_url_x_span(&mut driver, width, height);
        let span = right - left;
        let center = f32::midpoint(left, right);
        assert!(
            left >= 18.0 && right <= width - 18.0,
            "at {width}x{height} button must stay inside viewport margins, got [{left}, {right}]"
        );
        assert!(
            (span - expected_width).abs() <= 4.0,
            "at {width}x{height} expected stacked action width ~{expected_width} px, got {span} ([{left}, {right}])"
        );
        assert!(
            (center - width / 2.0).abs() <= 4.0,
            "at {width}x{height} expected centered stacked actions near x={}, got [{left}, {right}] (center={center})",
            width / 2.0
        );
    }
}

#[test]
fn start_page_renders_recents_with_resume_and_supports_remove_and_clear() {
    let dir = tempfile::tempdir().unwrap();
    let state_file = dir.path().join("state.json");
    let mut persisted = ReelState::default();
    let file_src = MediaSource::File {
        path: PathBuf::from("/videos/autumn.mkv"),
    };
    let url_src = MediaSource::Url {
        url: "https://media.example.org/watch/trailer.mp4".to_owned(),
    };
    persisted.record_open(&file_src, "Autumn Trip");
    persisted.record_progress(
        &file_src,
        "Autumn Trip",
        Duration::from_secs(125),
        Duration::from_mins(10),
        false,
    );
    persisted.record_open(&url_src, "Trailer");
    persisted.save(&state_file);

    let mut driver = new_driver(dir.path());
    assert!(driver.shows("Recent"), "{:?}", driver.texts());
    assert!(driver.shows("2 items"), "{:?}", driver.texts());
    assert!(driver.shows("Autumn Trip"), "{:?}", driver.texts());
    assert!(
        driver
            .texts()
            .iter()
            .any(|text| text.contains("Resume at 2:05")),
        "{:?}",
        driver.texts()
    );
    assert!(driver.shows("Trailer"));

    driver.send(Message::RemoveRecent(url_src));
    assert!(driver.shows("1 item"), "{:?}", driver.texts());
    assert!(!driver.shows("Trailer"));

    driver.press("Clear Recent");
    assert!(driver.shows("Clear Recent History?"));
    driver.press("Clear History");
    assert!(driver.with(|reel| reel.state.recents.is_empty()));
    assert!(driver.shows("Watch a Video"), "{:?}", driver.texts());
}

#[test]
fn open_url_dialog_opens_validates_and_cancels_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let mut driver = new_driver(dir.path());

    driver.shortcut("<Control>l");
    assert!(driver.with(|reel| reel.url_dialog_open));
    assert!(driver.shows("Open URL"), "{:?}", driver.texts());

    driver.type_into("Video or stream URL", "not-a-url");
    assert!(driver.shows("Enter a valid http:// or https:// URL"));
    // Open button is disabled on invalid URL, and Enter/SubmitUrlDialog keeps the dialog open.
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| driver.press("Open"))).is_err(),
        "Open button must be disabled for invalid URL"
    );
    driver.send(Message::SubmitUrlDialog);
    assert!(driver.with(|reel| reel.url_dialog_open));

    driver.press("Cancel");
    assert!(!driver.with(|reel| reel.url_dialog_open));
}

#[test]
fn playback_loads_tracks_speed_and_fullscreen_toggles() {
    let dir = tempfile::tempdir().unwrap();
    let video = write_test_mp4(dir.path(), "clip.mp4");
    fs::write(
        dir.path().join("clip.uk.srt"),
        "1\n00:00:00,000 --> 00:00:02,000\nSidecar line\n",
    )
    .unwrap();

    let mut driver = new_driver(dir.path());
    driver.send(Message::OpenSource(MediaSource::File { path: video }));
    driver.run_until("video player opened and subtitles loaded", |d| {
        d.with(|reel| match &reel.session {
            Session::Playing(active) => {
                active.state.audio_tracks.len() == 2 && active.state.subtitle_tracks.len() == 2
            }
            _ => false,
        })
    });

    assert!(driver.shows("1x"), "{:?}", driver.texts());
    assert!(
        !driver.shows("1.0x"),
        "duplicate top-toolbar speed button must not be rendered"
    );
    driver.send(Message::Video(VideoEvent::SetRate(1.75)));
    assert!(
        driver.with(|reel| match &reel.session {
            Session::Playing(active) => (active.player.rate() - 1.75).abs() < 0.01,
            _ => false,
        }),
        "speed should update to 1.75x"
    );
    assert!(driver.shows("1.75x"), "{:?}", driver.texts());

    driver.send(Message::Video(VideoEvent::SelectAudioTrack(1)));
    driver.send(Message::Video(VideoEvent::SelectSubtitleTrack(None)));
    assert!(driver.with(|reel| match &reel.session {
        Session::Playing(active) => active.player.state().active_subtitle_track.is_none(),
        _ => false,
    }));

    // Fullscreen toggle via shortcut, F11, and Escape exit.
    driver.shortcut("f");
    assert_eq!(driver.fullscreen_asked(), Some(true));
    assert!(driver.with(|reel| reel.chrome.fullscreen));

    driver.shortcut("Escape");
    assert_eq!(driver.fullscreen_asked(), Some(false));
    assert!(!driver.with(|reel| reel.chrome.fullscreen));

    driver.shortcut("F11");
    assert_eq!(driver.fullscreen_asked(), Some(true));
    let mut state = WindowState::default();
    state.fullscreen = false;
    driver.send(Message::WindowChanged(
        WindowGeometry::new(960.0, 600.0).state(state),
    ));
    assert!(!driver.with(|reel| reel.chrome.fullscreen));

    driver.send(Message::BackToStart);
    assert!(driver.with(|reel| matches!(reel.session, Session::Start)));
    assert!(driver.shows("clip"), "{:?}", driver.texts());
}

#[test]
fn program_on_open_maps_paths_file_uris_and_urls() {
    let targets = vec![
        OpenTarget::Path(PathBuf::from("/videos/movie.mkv")),
        OpenTarget::Uri("file:///videos/movie.en.srt".to_owned()),
        OpenTarget::Uri("https://media.example.org/stream.m3u8".to_owned()),
    ];
    let messages = targets_to_messages(&targets);
    assert_eq!(messages.len(), 1);
    let Message::HandleDroppedSources(sources) = &messages[0] else {
        panic!("expected HandleDroppedSources");
    };
    assert_eq!(
        sources,
        &vec![
            MediaSource::File {
                path: PathBuf::from("/videos/movie.mkv")
            },
            MediaSource::File {
                path: PathBuf::from("/videos/movie.en.srt")
            },
            MediaSource::Url {
                url: "https://media.example.org/stream.m3u8".to_owned()
            },
        ]
    );
}

#[test]
fn paste_shortcut_and_external_subtitle_drop_work_in_app_driver() {
    let dir = tempfile::tempdir().unwrap();
    let video = write_test_mp4(dir.path(), "pasted.mp4");
    let extra_sub = dir.path().join("external.ass");
    fs::write(
        &extra_sub,
        "[Script Info]\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.00,0:00:02.00,Default,,0,0,0,,{\\b1}Pasted sub{\\b0}\n",
    )
    .unwrap();

    let mut driver = new_driver(dir.path());
    driver.set_clipboard_text(Some(video.display().to_string()));
    driver.shortcut("<Control>v");
    driver.run_until("pasted video opens", |d| {
        d.with(|reel| matches!(reel.session, Session::Playing(_)))
    });

    driver.send(Message::HandleDroppedSources(vec![MediaSource::File {
        path: extra_sub,
    }]));
    driver.run_until("external ASS subtitle attached", |d| {
        d.with(|reel| match &reel.session {
            Session::Playing(active) => active
                .state
                .subtitle_tracks
                .iter()
                .any(|track| track.label == "external.ass"),
            _ => false,
        })
    });
}

#[test]
fn failed_open_does_not_record_recent_and_player_state_triggers_redraw() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("does-not-exist.mp4");
    let mut driver = new_driver(dir.path());

    driver.send(Message::ClearRecents);
    assert!(!driver.shows("Recent history cleared"));

    driver.send(Message::OpenSource(MediaSource::File { path: missing }));
    driver.run_until("error shown", |d| {
        d.with(|reel| matches!(reel.session, Session::Error { .. }))
    });
    assert!(driver.shows("Could Not Open Video"));
    assert!(
        driver.with(|reel| reel.state.recents.is_empty()),
        "failed opens must not pollute recent history"
    );

    let video = write_test_mp4(dir.path(), "ok.mp4");
    driver.send(Message::OpenSource(MediaSource::File { path: video }));
    driver.run_until("playing", |d| {
        d.with(|reel| matches!(reel.session, Session::Playing(_)))
    });
    assert_eq!(driver.with(|reel| reel.state.recents.len()), 1);

    let (generation, source, title, player, current_state) =
        driver.with(|reel| match &reel.session {
            Session::Playing(active) => (
                active.generation,
                active.source.clone(),
                active.title.clone(),
                active.player.clone(),
                active.state.clone(),
            ),
            _ => panic!("expected playing"),
        });

    let mut app = Reel::new(driver.sender(), dir.path().join("state2.json"), false);
    let controls_visible = player.controls_visible();
    let last_rendered_pos_ms = crate::app::duration_ms(current_state.position);
    app.session = Session::Playing(Box::new(ActivePlayback {
        generation,
        source,
        title,
        player,
        state: current_state.clone(),
        controls_visible,
        pending_resume: None,
        last_rendered_pos_ms,
        last_saved_at: std::time::Instant::now(),
    }));

    assert!(
        !meridian_toolkit::App::update_changed(
            &mut app,
            Message::PlayerState(current_state.clone())
        ),
        "identical PlayerState must not trigger a redraw"
    );

    let mut pos_next = current_state.clone();
    pos_next.position = current_state.position + Duration::from_millis(500);
    assert!(
        meridian_toolkit::App::update_changed(&mut app, Message::PlayerState(pos_next.clone())),
        "position updates while controls are visible must trigger a redraw"
    );

    let mut small_tick = pos_next.clone();
    small_tick.position = pos_next.position + Duration::from_millis(30);
    assert!(
        !meridian_toolkit::App::update_changed(&mut app, Message::PlayerState(small_tick)),
        "sub-250ms position ticks within the same second should skip redraws"
    );

    let mut sub_next = pos_next.clone();
    sub_next.subtitle_lines = vec!["Hello world".to_owned()];
    assert!(
        meridian_toolkit::App::update_changed(&mut app, Message::PlayerState(sub_next.clone())),
        "subtitle cue updates must trigger a redraw"
    );

    assert!(
        !meridian_toolkit::App::update_changed(&mut app, Message::PlayerState(sub_next)),
        "repeating the same PlayerState must not trigger a redraw"
    );
}

#[test]
fn responsive_layout_and_toolbar_sync_follow_window_size_and_controls() {
    use crate::ui::{LayoutClass, LayoutTier};

    let dir = tempfile::tempdir().unwrap();
    let state_file = dir.path().join("state.json");
    let mut persisted = ReelState::default();
    let file_src = MediaSource::File {
        path: PathBuf::from("/videos/movie.mkv"),
    };
    persisted.record_open(&file_src, "Movie Night");
    persisted.record_progress(
        &file_src,
        "Movie Night",
        Duration::from_secs(90),
        Duration::from_mins(10),
        false,
    );
    persisted.save(&state_file);

    let mut driver = new_driver(dir.path());
    assert_eq!(
        driver.with(Reel::layout),
        LayoutClass {
            tier: LayoutTier::Medium,
            short: false,
        }
    );
    assert!(driver.shows("Continue Watching"), "{:?}", driver.texts());
    assert!(driver.shows("Resume"), "{:?}", driver.texts());

    // Resize to wide window: layout tier changes to Wide.
    driver.send(Message::WindowChanged(WindowGeometry::new(1100.0, 680.0)));
    assert_eq!(
        driver.with(Reel::layout),
        LayoutClass {
            tier: LayoutTier::Wide,
            short: false,
        }
    );
    assert!(driver.shows("Continue Watching"), "{:?}", driver.texts());

    // Resize to compact narrow window: layout tier changes to Compact.
    driver.send(Message::WindowChanged(WindowGeometry::new(420.0, 360.0)));
    assert_eq!(
        driver.with(Reel::layout),
        LayoutClass {
            tier: LayoutTier::Compact,
            short: true,
        }
    );
    assert!(driver.shows("Continue Watching"), "{:?}", driver.texts());

    // Resizing within the same tier must not trigger redundant rebuilds.
    let mut unit = Reel::new(driver.sender(), dir.path().join("unit.json"), false);
    assert!(!meridian_toolkit::App::update_changed(
        &mut unit,
        Message::WindowChanged(WindowGeometry::new(980.0, 620.0)),
    ));
    assert!(meridian_toolkit::App::update_changed(
        &mut unit,
        Message::WindowChanged(WindowGeometry::new(480.0, 620.0)),
    ));

    // Toolbar hides alongside controls in windowed playback and stays visible when pointer hovers toolbar.
    let video = write_test_mp4(dir.path(), "hide.mp4");
    driver.send(Message::WindowChanged(WindowGeometry::new(960.0, 600.0)));
    driver.send(Message::OpenSource(MediaSource::File { path: video }));
    driver.run_until("playing", |d| {
        d.with(|reel| matches!(reel.session, Session::Playing(_)))
    });
    assert!(driver.shows("hide"), "toolbar visible initially");
    assert!(
        driver.shows("64 × 64"),
        "wide stage toolbar shows video resolution subtitle"
    );
    driver.send(Message::WindowChanged(WindowGeometry::new(440.0, 400.0)));
    assert!(
        !driver.shows("64 × 64"),
        "compact stage hides resolution subtitle to keep title roomy"
    );

    // Pointer in toolbar toggles pointer_in_toolbar without per-pixel messages.
    driver.pointer_move(120.0, 20.0);
    assert!(driver.with(|reel| reel.chrome.pointer_in_toolbar));
    driver.pointer_move(120.0, 240.0);
    assert!(!driver.with(|reel| reel.chrome.pointer_in_toolbar));

    // Playback error state shows inline retry overlay.
    let mut err_state = driver.with(|reel| match &reel.session {
        Session::Playing(active) => active.state.clone(),
        _ => panic!("expected playing"),
    });
    err_state.error = Some("Stream interrupted".to_owned());
    driver.send(Message::PlayerState(err_state));
    assert!(driver.shows("Playback Error"), "{:?}", driver.texts());
    assert!(driver.shows("Stream interrupted"));
    assert!(driver.shows("Try Again"));
}

#[test]
fn dropping_video_with_multiple_subtitles_attaches_all_and_pasting_subtitle_loads_it() {
    let dir = tempfile::tempdir().unwrap();
    let video = write_test_mp4(dir.path(), "bundle.mp4");
    let sub1 = dir.path().join("first.srt");
    let sub2 = dir.path().join("second.vtt");
    let sub3 = dir.path().join("pasted.srt");
    fs::write(&sub1, "1\n00:00:00,000 --> 00:00:02,000\nFirst line\n").unwrap();
    fs::write(
        &sub2,
        "WEBVTT\n\n00:00:00.000 --> 00:00:02.000\nSecond line\n",
    )
    .unwrap();
    fs::write(&sub3, "1\n00:00:00,000 --> 00:00:02,000\nPasted line\n").unwrap();

    let mut driver = new_driver(dir.path());
    driver.send(Message::HandleDroppedSources(vec![
        MediaSource::File { path: video },
        MediaSource::File { path: sub1 },
        MediaSource::File { path: sub2 },
    ]));
    driver.run_until("video opened with both dropped subtitles", |d| {
        d.with(|reel| match &reel.session {
            Session::Playing(active) => {
                let labels: Vec<&str> = active
                    .state
                    .subtitle_tracks
                    .iter()
                    .map(|t| t.label.as_str())
                    .collect();
                labels.contains(&"first.srt") && labels.contains(&"second.vtt")
            }
            _ => false,
        })
    });

    // Pasting a subtitle path as plain text attaches it instead of opening as a video.
    driver.send(Message::ClipboardTextRead(Some(sub3.display().to_string())));
    driver.run_until("pasted subtitle attached", |d| {
        d.with(|reel| match &reel.session {
            Session::Playing(active) => active
                .state
                .subtitle_tracks
                .iter()
                .any(|t| t.label == "pasted.srt"),
            _ => false,
        })
    });
}

#[test]
fn seek_relative_forward_advances_when_duration_is_zero() {
    let dir = tempfile::tempdir().unwrap();
    let video = write_test_mp4(dir.path(), "live.mp4");
    let mut driver = new_driver(dir.path());
    driver.send(Message::OpenSource(MediaSource::File { path: video }));
    driver.run_until("playing", |d| {
        d.with(|reel| matches!(reel.session, Session::Playing(_)))
    });

    let (generation, source, title, player, mut current_state) =
        driver.with(|reel| match &reel.session {
            Session::Playing(active) => (
                active.generation,
                active.source.clone(),
                active.title.clone(),
                active.player.clone(),
                active.state.clone(),
            ),
            _ => panic!("expected playing"),
        });

    current_state.position = Duration::from_secs(2);
    current_state.duration = Duration::ZERO;
    let mut app = Reel::new(driver.sender(), dir.path().join("seek.json"), false);
    app.session = Session::Playing(Box::new(ActivePlayback {
        generation,
        source,
        title,
        player,
        state: current_state,
        controls_visible: true,
        pending_resume: None,
        last_rendered_pos_ms: 2_000,
        last_saved_at: std::time::Instant::now(),
    }));

    assert!(meridian_toolkit::App::update_changed(
        &mut app,
        Message::SeekRelative(10)
    ));
    let Session::Playing(active) = &app.session else {
        panic!("expected playing");
    };
    assert!(
        active.state.position >= Duration::from_secs(2),
        "forward seek with zero duration must not rewind to 0:00, got {:?}",
        active.state.position
    );
}

#[test]
fn back_to_start_before_resume_seek_settles_preserves_resume_position() {
    let dir = tempfile::tempdir().unwrap();
    let video = write_test_mp4(dir.path(), "resume.mp4");
    let mut driver = new_driver(dir.path());
    driver.send(Message::OpenSource(MediaSource::File { path: video }));
    driver.run_until("playing", |d| {
        d.with(|reel| matches!(reel.session, Session::Playing(_)))
    });

    let (generation, title, player, current_state) = driver.with(|reel| match &reel.session {
        Session::Playing(active) => (
            active.generation,
            active.title.clone(),
            active.player.clone(),
            active.state.clone(),
        ),
        _ => panic!("expected playing"),
    });
    // Reset player position to 0 to represent an unsettled initial resume seek
    // (for example a remote stream opened with `start_at` before first frame).
    player.pause();
    player.seek(Duration::ZERO);
    let url_source = MediaSource::Url {
        url: "https://media.example.org/watch/movie.mp4".to_owned(),
    };
    let mut app = Reel::new(driver.sender(), dir.path().join("resume_state.json"), false);
    app.state.record_open(&url_source, "Movie");
    app.state.record_progress(
        &url_source,
        "Movie",
        Duration::from_secs(125),
        Duration::from_mins(10),
        false,
    );
    app.session = Session::Playing(Box::new(ActivePlayback {
        generation,
        source: url_source.clone(),
        title,
        player: player.clone(),
        state: current_state.clone(),
        controls_visible: true,
        pending_resume: Some(Duration::from_secs(125)),
        last_rendered_pos_ms: 0,
        last_saved_at: std::time::Instant::now(),
    }));

    // Backing out while reported position is still 0 preserves the saved timestamp.
    meridian_toolkit::App::update(&mut app, Message::BackToStart);
    assert_eq!(
        app.state.resume_position(&url_source),
        Duration::from_secs(125),
        "backing out before initial resume seek settles must preserve saved resume timestamp"
    );

    // Explicitly seeking to 0:00 clears pending_resume and resets saved progress.
    app.session = Session::Playing(Box::new(ActivePlayback {
        generation: generation + 1,
        source: url_source.clone(),
        title: "Movie".to_owned(),
        player,
        state: current_state,
        controls_visible: true,
        pending_resume: Some(Duration::from_secs(125)),
        last_rendered_pos_ms: 0,
        last_saved_at: std::time::Instant::now(),
    }));
    meridian_toolkit::App::update(&mut app, Message::Video(VideoEvent::Seek(Duration::ZERO)));
    assert_eq!(app.state.resume_position(&url_source), Duration::ZERO);
}

#[test]
fn f_shortcut_only_toggles_fullscreen_during_playback() {
    let dir = tempfile::tempdir().unwrap();
    let mut driver = new_driver(dir.path());
    driver.shortcut("f");
    assert!(
        !driver.with(|reel| reel.chrome.fullscreen),
        "f must not toggle fullscreen on the Start page"
    );
    assert_eq!(driver.fullscreen_asked(), None);
}

#[test]
fn stage_pointer_uses_dynamic_toolbar_height_and_start_page_subtitle_drop_warns() {
    let dir = tempfile::tempdir().unwrap();
    let video = write_test_mp4(dir.path(), "toolbar-band.mp4");
    let mut driver = new_driver(dir.path());
    driver.send(Message::OpenSource(MediaSource::File { path: video }));
    driver.run_until("playing", |d| {
        d.with(|reel| matches!(reel.session, Session::Playing(_)))
    });

    let toolbar_h = driver.with(|reel| reel.chrome.toolbar_height.get());
    driver.pointer_move(120.0, toolbar_h - 4.0);
    assert!(
        driver.with(|reel| reel.chrome.pointer_in_toolbar),
        "pointer inside dynamic toolbar_height ({toolbar_h}) must stay in toolbar"
    );
    driver.pointer_move(120.0, toolbar_h + 4.0);
    assert!(!driver.with(|reel| reel.chrome.pointer_in_toolbar));
    driver.send(Message::BackToStart);

    let sub = dir.path().join("orphan.srt");
    fs::write(&sub, "1\n00:00:00,000 --> 00:00:01,000\nHi\n").unwrap();
    driver.send(Message::HandleDroppedSources(vec![MediaSource::File {
        path: sub,
    }]));
    assert!(
        driver.shows("Open a video before loading subtitles"),
        "{:?}",
        driver.texts()
    );
}

#[test]
fn windowed_escape_keeps_playing_while_alt_left_returns_to_start() {
    let dir = tempfile::tempdir().unwrap();
    let video = write_test_mp4(dir.path(), "escape.mp4");
    let mut driver = new_driver(dir.path());
    driver.send(Message::OpenSource(MediaSource::File { path: video }));
    driver.run_until("playing", |d| {
        d.with(|reel| matches!(reel.session, Session::Playing(_)))
    });

    driver.shortcut("Escape");
    assert!(
        driver.with(|reel| matches!(reel.session, Session::Playing(_))),
        "windowed Escape must not stop playback and return to Start"
    );

    driver.shortcut("<Alt>Left");
    assert!(
        driver.with(|reel| matches!(reel.session, Session::Start)),
        "Alt+Left must return to Start"
    );
}

#[test]
fn single_resume_recent_omits_orphaned_recent_heading_and_counts_remaining_rows() {
    let dir = tempfile::tempdir().unwrap();
    let state_file = dir.path().join("state.json");

    let hero = MediaSource::File {
        path: PathBuf::from("/videos/hero.mkv"),
    };
    let mut persisted = ReelState::default();
    persisted.record_open(&hero, "Hero Film");
    persisted.record_progress(
        &hero,
        "Hero Film",
        Duration::from_secs(90),
        Duration::from_mins(10),
        false,
    );
    persisted.save(&state_file);

    let driver = new_driver(dir.path());
    assert!(driver.shows("Continue Watching"), "{:?}", driver.texts());
    assert!(
        !driver.shows("Recent"),
        "single spotlight item must not render an orphaned Recent heading: {:?}",
        driver.texts()
    );
    assert!(driver.shows("1 item"), "{:?}", driver.texts());
    assert!(driver.shows("Clear Recent"), "{:?}", driver.texts());

    // With spotlight + 2 additional recents, Recent heading shows 2 items matching the 2 rows.
    let second = MediaSource::File {
        path: PathBuf::from("/videos/second.mkv"),
    };
    let third = MediaSource::File {
        path: PathBuf::from("/videos/third.mkv"),
    };
    let mut three = ReelState::default();
    three.record_open(&second, "Second");
    three.record_open(&third, "Third");
    three.record_open(&hero, "Hero Film");
    three.record_progress(
        &hero,
        "Hero Film",
        Duration::from_secs(90),
        Duration::from_mins(10),
        false,
    );
    three.save(&state_file);

    let driver_three = new_driver(dir.path());
    assert!(driver_three.shows("Recent"), "{:?}", driver_three.texts());
    assert!(
        driver_three.shows("2 items"),
        "Recent count must match rows beneath the heading: {:?}",
        driver_three.texts()
    );
}

#[test]
fn open_url_dialog_shows_inline_error_on_invalid_url() {
    let dir = tempfile::tempdir().unwrap();
    let mut driver = new_driver(dir.path());

    driver.shortcut("<Control>l");
    driver.type_into("Video or stream URL", "not-a-url");
    assert!(
        driver.shows("Enter a valid http:// or https:// URL"),
        "invalid URL must show inline validation text immediately: {:?}",
        driver.texts()
    );

    driver.type_into("Video or stream URL", "https://example.org/clip.mp4");
    assert!(
        !driver.shows("Enter a valid http:// or https:// URL"),
        "valid URL must clear inline validation text: {:?}",
        driver.texts()
    );
    driver.press("Open");
    assert!(
        !driver.with(|reel| reel.url_dialog_open),
        "Open button must be enabled and submit a valid URL"
    );
}

#[test]
fn dropping_folder_plays_first_video_in_natural_order() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("episodes");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("readme.txt"), b"notes").unwrap();
    fs::write(folder.join(".hidden.mp4"), b"ignored").unwrap();
    let _ep10 = write_test_mp4(&folder, "episode10.mp4");
    let ep2 = write_test_mp4(&folder, "episode2.mp4");

    let mut driver = new_driver(dir.path());
    driver.send(Message::HandleDroppedSources(vec![MediaSource::File {
        path: folder,
    }]));
    driver.run_until("first video from dropped folder opens", |d| {
        d.with(|reel| match &reel.session {
            Session::Playing(active) => active.source == MediaSource::File { path: ep2.clone() },
            _ => false,
        })
    });
}

#[test]
fn dropping_folder_with_external_subtitle_attaches_subtitle() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("movie_dir");
    fs::create_dir(&folder).unwrap();
    let video = write_test_mp4(&folder, "feature.mp4");
    let external_sub = dir.path().join("dropped.srt");
    fs::write(
        &external_sub,
        "1\n00:00:00,000 --> 00:00:02,000\nDropped subtitle\n",
    )
    .unwrap();

    let mut driver = new_driver(dir.path());
    driver.send(Message::HandleDroppedSources(vec![
        MediaSource::File { path: folder },
        MediaSource::File { path: external_sub },
    ]));
    driver.run_until("folder video opens with external subtitle attached", |d| {
        d.with(|reel| match &reel.session {
            Session::Playing(active) => {
                active.source
                    == MediaSource::File {
                        path: video.clone(),
                    }
                    && active
                        .state
                        .subtitle_tracks
                        .iter()
                        .any(|track| track.label == "dropped.srt")
            }
            _ => false,
        })
    });
}

#[test]
fn dropping_empty_or_non_video_folder_shows_toast_and_preserves_state() {
    let dir = tempfile::tempdir().unwrap();
    let empty_folder = dir.path().join("empty");
    fs::create_dir(&empty_folder).unwrap();

    let non_video_folder = dir.path().join("docs");
    fs::create_dir(&non_video_folder).unwrap();
    fs::write(non_video_folder.join("notes.txt"), b"hello").unwrap();
    fs::write(non_video_folder.join(".secret.mp4"), b"hidden").unwrap();

    let mut driver = new_driver(dir.path());
    driver.send(Message::HandleDroppedSources(vec![MediaSource::File {
        path: empty_folder,
    }]));
    driver.run_until("empty folder toast shown", |d| {
        d.shows("No video files found in folder")
    });
    assert!(driver.with(|reel| matches!(reel.session, Session::Start)));
    assert!(driver.with(|reel| reel.state.recents.is_empty()));

    let video = write_test_mp4(dir.path(), "current.mp4");
    driver.send(Message::OpenSource(MediaSource::File {
        path: video.clone(),
    }));
    driver.run_until("current video playing", |d| {
        d.with(|reel| matches!(reel.session, Session::Playing(_)))
    });
    assert_eq!(driver.with(|reel| reel.state.recents.len()), 1);

    driver.send(Message::HandleDroppedSources(vec![MediaSource::File {
        path: non_video_folder,
    }]));
    driver.run_until("non-video folder toast shown", |d| {
        d.shows("No video files found in folder")
    });
    assert!(driver.with(|reel| match &reel.session {
        Session::Playing(active) =>
            active.source
                == MediaSource::File {
                    path: video.clone()
                },
        _ => false,
    }));
    assert_eq!(driver.with(|reel| reel.state.recents.len()), 1);
}

struct RangeServer {
    base_url: String,
    addr: std::net::SocketAddr,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl RangeServer {
    fn start(files: Vec<(String, Vec<u8>)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let shared = Arc::new(files);
        let handle = thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if stop_flag.load(Ordering::Acquire) {
                    break;
                }
                let shared = Arc::clone(&shared);
                thread::spawn(move || serve_http_range(stream, &shared));
            }
        });
        Self {
            base_url: format!("http://{addr}"),
            addr,
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for RangeServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn parse_range_start(reader: &mut BufReader<&TcpStream>) -> Option<u64> {
    let mut range_start = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
            return range_start;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("range")
            && let Some(spec) = value.trim().strip_prefix("bytes=")
            && let Some((start, _)) = spec.split_once('-')
        {
            range_start = start.trim().parse().ok();
        }
    }
}

fn serve_http_range(mut stream: TcpStream, files: &[(String, Vec<u8>)]) {
    let mut reader = BufReader::new(&stream);
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).is_err() {
        return;
    }
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/");
    let range_start = parse_range_start(&mut reader);
    let Some((_, body)) = files.iter().find(|(p, _)| p == path) else {
        let _ = stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    };
    let total = body.len() as u64;
    let send_body = !method.eq_ignore_ascii_case("HEAD");
    if let Some(start) = range_start {
        if start >= total {
            let hdr = format!(
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(hdr.as_bytes());
            return;
        }
        let slice = &body[start as usize..];
        let hdr = format!(
            "HTTP/1.1 206 Partial Content\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            total - 1,
            slice.len()
        );
        let _ = stream.write_all(hdr.as_bytes());
        if send_body {
            let _ = stream.write_all(slice);
        }
        return;
    }
    let hdr = format!(
        "HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
    );
    let _ = stream.write_all(hdr.as_bytes());
    if send_body {
        let _ = stream.write_all(body);
    }
}

fn write_ffmpeg_fixture(path: &Path, extra_args: &[&str]) -> bool {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-loglevel", "error"])
        .args(extra_args)
        .arg(path);
    match cmd.status() {
        Ok(status) => {
            assert!(
                status.success(),
                "ffmpeg failed creating {}",
                path.display()
            );
            true
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => false,
        Err(err) => panic!("failed spawning ffmpeg: {err}"),
    }
}

fn split_stream_test_json(base: &str) -> String {
    format!(
        r#"{{
            "title": "Split Quality Test",
            "formats": [
                {{
                    "format_id": "18",
                    "url": "{base}/360p.mp4",
                    "ext": "mp4",
                    "protocol": "https",
                    "vcodec": "avc1",
                    "acodec": "opus",
                    "width": 640,
                    "height": 360,
                    "tbr": 700.0
                }},
                {{
                    "format_id": "137",
                    "url": "{base}/1080p.mp4",
                    "ext": "mp4",
                    "protocol": "https",
                    "vcodec": "avc1",
                    "acodec": "none",
                    "width": 1920,
                    "height": 1080,
                    "vbr": 4000.0
                }},
                {{
                    "format_id": "140",
                    "url": "{base}/audio.m4a",
                    "ext": "m4a",
                    "protocol": "https",
                    "vcodec": "none",
                    "acodec": "opus",
                    "abr": 128.0
                }}
            ]
        }}"#
    )
}

fn wait_for_quality(
    driver: &mut AppDriver<Reel>,
    label: &str,
    quality: usize,
    size: (u32, u32),
    audio_tracks: usize,
) {
    driver.run_until(label, |d| {
        d.with(|reel| match &reel.session {
            Session::Playing(active) => {
                active.state.active_quality == Some(quality)
                    && active.state.coded_size == size
                    && active.state.audio_tracks.len() == audio_tracks
            }
            _ => false,
        })
    });
}

#[test]
fn resolved_split_stream_plays_and_switches_across_mixed_qualities() {
    let server = RangeServer::start(vec![
        (
            "/360p.mp4".to_owned(),
            build_test_mp4_bytes(Some((64, 64)), &[*b"eng"], false),
        ),
        (
            "/1080p.mp4".to_owned(),
            build_test_mp4_bytes(Some((96, 64)), &[], false),
        ),
        (
            "/audio.m4a".to_owned(),
            build_test_mp4_bytes(None, &[*b"eng"], false),
        ),
    ]);
    let resolved = crate::url::parse_yt_dlp_json(&split_stream_test_json(&server.base_url))
        .expect("parses loopback split json");
    assert_eq!(resolved.qualities.len(), 2);
    assert_eq!(resolved.initial_quality, 1);

    let dir = tempfile::tempdir().unwrap();
    let mut driver = new_driver(dir.path());
    driver.send(Message::UrlResolved {
        generation: 0,
        source: MediaSource::Url {
            url: "https://video.example.org/watch?v=split".to_owned(),
        },
        fallback_error: None,
        result: Ok(Arc::new(resolved)),
    });
    wait_for_quality(&mut driver, "split stream opened", 1, (96, 64), 1);
    assert_eq!(
        driver.with(|reel| match &reel.session {
            Session::Playing(active) => active.state.qualities.len(),
            _ => 0,
        }),
        2
    );

    driver.send(Message::Video(VideoEvent::SelectQuality(0)));
    wait_for_quality(&mut driver, "switched to muxed quality", 0, (64, 64), 1);

    driver.send(Message::Video(VideoEvent::SelectQuality(1)));
    wait_for_quality(
        &mut driver,
        "switched back to split quality",
        1,
        (96, 64),
        1,
    );
    driver.send(Message::BackToStart);
}

#[test]
fn non_mp4_isobmff_local_files_open_through_reel() {
    let dir = tempfile::tempdir().unwrap();
    let mov_folder = dir.path().join("mov_clips");
    fs::create_dir(&mov_folder).unwrap();
    let mov_path = write_test_mp4(&mov_folder, "camera.mov");
    fs::write(
        mov_folder.join("camera.en.srt"),
        "1\n00:00:00,000 --> 00:00:02,000\nMOV caption\n",
    )
    .unwrap();
    let three_gp = write_test_mp4(dir.path(), "mobile.3gp");

    let mut driver = new_driver(dir.path());
    driver.send(Message::HandleDroppedSources(vec![MediaSource::File {
        path: mov_folder,
    }]));
    driver.run_until("dropped folder opens .mov with sidecar subtitle", |d| {
        d.with(|reel| match &reel.session {
            Session::Playing(active) => {
                active.source
                    == MediaSource::File {
                        path: mov_path.clone(),
                    }
                    && active.state.subtitle_tracks.iter().any(|t| t.label == "en")
            }
            _ => false,
        })
    });

    driver.send(Message::OpenSource(MediaSource::File {
        path: three_gp.clone(),
    }));
    driver.run_until("direct .3gp file opens", |d| {
        d.with(|reel| match &reel.session {
            Session::Playing(active) => {
                active.source
                    == MediaSource::File {
                        path: three_gp.clone(),
                    }
            }
            _ => false,
        })
    });
    driver.send(Message::BackToStart);
}

fn create_fallback_avi_and_ts(dir: &Path) -> Option<(PathBuf, PathBuf, PathBuf)> {
    let avi_folder = dir.join("avi_clips");
    fs::create_dir(&avi_folder).unwrap();
    let avi_path = avi_folder.join("clip.avi");
    let ts_path = dir.join("stream.ts");
    let avi_args = [
        "-f",
        "lavfi",
        "-i",
        "color=c=green:s=80x48:d=0.6:r=25",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=0.6",
        "-c:v",
        "mpeg4",
        "-c:a",
        "mp2",
    ];
    if !write_ffmpeg_fixture(&avi_path, &avi_args) {
        return None;
    }
    let ts_args = [
        "-f",
        "lavfi",
        "-i",
        "color=c=blue:s=64x48:d=0.6:r=25",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=0.6",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-f",
        "mpegts",
    ];
    assert!(write_ffmpeg_fixture(&ts_path, &ts_args));
    Some((avi_folder, avi_path, ts_path))
}

#[test]
fn fallback_avi_and_ts_local_files_open_through_reel() {
    if !meridian_media::avformat::available() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let Some((avi_folder, avi_path, ts_path)) = create_fallback_avi_and_ts(dir.path()) else {
        return;
    };

    let mut driver = new_driver(dir.path());
    driver.send(Message::HandleDroppedSources(vec![MediaSource::File {
        path: avi_folder,
    }]));
    driver.run_until("dropped folder opens .avi via fallback", |d| {
        d.with(|reel| match &reel.session {
            Session::Playing(active) => {
                active.source
                    == MediaSource::File {
                        path: avi_path.clone(),
                    }
                    && active.state.coded_size == (80, 48)
                    && active.state.audio_tracks.len() == 1
            }
            _ => false,
        })
    });

    driver.send(Message::OpenSource(MediaSource::File {
        path: ts_path.clone(),
    }));
    driver.run_until("direct .ts file opens via fallback", |d| {
        d.with(|reel| match &reel.session {
            Session::Playing(active) => {
                active.source
                    == MediaSource::File {
                        path: ts_path.clone(),
                    }
                    && active.state.coded_size == (64, 48)
                    && active.state.audio_tracks.len() == 1
            }
            _ => false,
        })
    });
    driver.send(Message::BackToStart);
}

#[test]
fn mpris_raise_message_requests_window_activation() {
    let dir = tempfile::tempdir().unwrap();
    let mut driver = new_driver(dir.path());
    assert_eq!(driver.raised_count(), 0);

    driver.send(Message::Raise);
    assert_eq!(driver.raised_count(), 1);

    let remote = driver.sender().map(|()| Message::Raise).remote();
    assert!(remote.send(()));
    driver.run_until("remote Raise raises window", |d| d.raised_count() == 2);

    let mut app = Reel::new(driver.sender(), dir.path().join("raise-state.json"), false);
    assert!(!meridian_toolkit::App::update_changed(
        &mut app,
        Message::Raise,
    ));
    driver.settle();
    assert_eq!(driver.raised_count(), 3);
}

fn wait_controls_hidden(driver: &mut AppDriver<Reel>, label: &str) {
    driver.run_until(label, |d| {
        d.with(|reel| {
            matches!(
                &reel.session,
                Session::Playing(active)
                    if !active.controls_visible && !active.player.controls_visible()
            )
        })
    });
}

fn playing_controls_visible(driver: &AppDriver<Reel>) -> bool {
    driver.with(|reel| {
        matches!(
            &reel.session,
            Session::Playing(active)
                if active.controls_visible && active.player.controls_visible()
        )
    })
}

#[test]
fn toolbar_hover_and_url_dialog_hold_and_reveal_transport_controls() {
    let dir = tempfile::tempdir().unwrap();
    let video = write_long_test_mp4(dir.path(), "hold.mp4", 10);
    let mut driver = new_driver(dir.path());

    driver.send(Message::OpenSource(MediaSource::File { path: video }));
    driver.run_until("video playing", |d| {
        d.with(|reel| matches!(&reel.session, Session::Playing(active) if active.state.playing))
    });
    wait_controls_hidden(&mut driver, "controls auto-hide during playback");

    driver.pointer_move(120.0, 20.0);
    assert!(driver.with(Reel::controls_held));
    assert!(playing_controls_visible(&driver));
    assert!(driver.shows("Pause"), "{:?}", driver.texts());

    driver.send(Message::ShowUrlDialog);
    driver.pointer_move(120.0, 240.0);
    assert!(driver.with(|reel| reel.controls_held() && !reel.chrome.pointer_in_toolbar));
    assert!(playing_controls_visible(&driver));

    driver.send(Message::CloseUrlDialog);
    assert!(!driver.with(Reel::controls_held));
    driver.send(Message::BackToStart);
}

#[test]
fn url_dialog_reveals_hidden_controls_during_playback() {
    let dir = tempfile::tempdir().unwrap();
    let video = write_long_test_mp4(dir.path(), "dialog-hold.mp4", 10);
    let mut driver = new_driver(dir.path());

    driver.send(Message::OpenSource(MediaSource::File { path: video }));
    wait_controls_hidden(&mut driver, "controls auto-hide during playback");

    driver.send(Message::ShowUrlDialog);
    assert!(driver.with(Reel::controls_held));
    assert!(playing_controls_visible(&driver));
    driver.send(Message::CloseUrlDialog);
    driver.send(Message::BackToStart);
}

#[test]
fn clamped_rate_shortcut_reveals_hidden_controls() {
    let dir = tempfile::tempdir().unwrap();
    let video = write_long_test_mp4(dir.path(), "rate-activity.mp4", 10);
    let mut driver = new_driver(dir.path());

    driver.send(Message::OpenSource(MediaSource::File { path: video }));
    driver.run_until("video playing", |d| {
        d.with(|reel| matches!(&reel.session, Session::Playing(active) if active.state.playing))
    });
    driver.send(Message::Video(VideoEvent::SetRate(2.0)));
    wait_controls_hidden(&mut driver, "controls auto-hide at max rate");

    driver.shortcut("bracketright");
    assert!(playing_controls_visible(&driver));
    assert!(driver.with(|reel| {
        matches!(
            &reel.session,
            Session::Playing(active) if (active.player.rate() - 2.0).abs() < 0.01
        )
    }));
    assert!(driver.shows("2x"), "{:?}", driver.texts());
    driver.send(Message::BackToStart);
}

fn recent_positions(driver: &AppDriver<Reel>) -> Vec<u64> {
    driver.with(|reel| {
        reel.state
            .recents
            .iter()
            .map(|item| item.position_ms)
            .collect()
    })
}

#[test]
fn clear_recents_requires_confirmation_and_preserves_state_on_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let state_file = dir.path().join("state.json");
    let mut persisted = ReelState::default();
    let entries = [
        (
            MediaSource::File {
                path: PathBuf::from("/videos/autumn.mkv"),
            },
            "Autumn Trip",
            Duration::from_secs(125),
            Duration::from_mins(10),
        ),
        (
            MediaSource::File {
                path: PathBuf::from("/videos/winter.mkv"),
            },
            "Winter Walk",
            Duration::from_secs(45),
            Duration::from_mins(5),
        ),
        (
            MediaSource::Url {
                url: "https://media.example.org/watch/trailer.mp4".to_owned(),
            },
            "Trailer",
            Duration::from_mins(5),
            Duration::from_mins(20),
        ),
    ];
    for (source, title, pos, dur) in &entries {
        persisted.record_open(source, title);
        persisted.record_progress(source, title, *pos, *dur, false);
    }
    persisted.save(&state_file);

    let mut driver = new_driver(dir.path());
    let expected_positions = recent_positions(&driver);
    assert_eq!(expected_positions.len(), 3);

    driver.press("Clear Recent");
    assert!(
        driver.shows("Clear Recent History?"),
        "clearing recents must open confirmation dialog: {:?}",
        driver.texts()
    );
    assert!(
        driver.shows("Remove 3 recent items and their saved playback positions?"),
        "{:?}",
        driver.texts()
    );
    assert_eq!(recent_positions(&driver), expected_positions);

    driver.shortcut("Escape");
    assert!(!driver.shows("Clear Recent History?"));
    assert_eq!(recent_positions(&driver), expected_positions);
    assert_eq!(ReelState::load(&state_file).recents.len(), 3);

    driver.send(Message::ClearRecents);
    assert!(driver.shows("Clear Recent History?"));
    driver.press("Cancel");
    assert!(!driver.shows("Clear Recent History?"));
    assert_eq!(recent_positions(&driver), expected_positions);

    driver.press("Clear Recent");
    assert!(driver.shows("Clear Recent History?"));
    driver.press("Clear History");
    assert!(!driver.shows("Clear Recent History?"));
    assert!(driver.with(|reel| reel.state.recents.is_empty()));
    assert_eq!(ReelState::load(&state_file).recents, Vec::new());
    assert!(driver.shows("Recent history cleared"));
}

#[test]
fn clear_recents_dialog_uses_singular_copy_for_one_recent_item() {
    let dir = tempfile::tempdir().unwrap();
    let state_file = dir.path().join("state.json");
    let source = MediaSource::File {
        path: PathBuf::from("/videos/autumn.mkv"),
    };
    let mut persisted = ReelState::default();
    persisted.record_open(&source, "Autumn Trip");
    persisted.record_progress(
        &source,
        "Autumn Trip",
        Duration::from_secs(75),
        Duration::from_mins(10),
        false,
    );
    persisted.save(&state_file);

    let mut driver = new_driver(dir.path());
    driver.press("Clear Recent");
    assert!(
        driver.shows("Remove 1 recent item and its saved playback position?"),
        "{:?}",
        driver.texts()
    );
    driver.press("Clear History");
    assert!(driver.with(|reel| reel.state.recents.is_empty()));
}

#[test]
fn playing_stage_pointer_motion_avoids_per_pixel_messages_and_holds_toolbar() {
    let dir = tempfile::tempdir().unwrap();
    let video = write_long_test_mp4(dir.path(), "direct-pointer.mp4", 10);
    let mut driver = new_driver(dir.path());
    driver.send(Message::WindowChanged(WindowGeometry::new(960.0, 600.0)));
    driver.send(Message::OpenSource(MediaSource::File { path: video }));
    driver.run_until("playing", |d| {
        d.with(|reel| matches!(&reel.session, Session::Playing(active) if active.state.playing))
    });

    let before_video_motion = driver.with(|reel| reel.chrome.pointer_messages);
    for step in 0..10 {
        driver.pointer_move(100.0 + step as f32 * 10.0, 240.0);
    }
    let after_video_motion = driver.with(|reel| reel.chrome.pointer_messages);
    assert_eq!(
        after_video_motion - before_video_motion,
        0,
        "moving pointer over playing video must not emit per-pixel app messages"
    );

    let toolbar_y = (driver.with(|reel| reel.chrome.toolbar_height.get()) * 0.5).max(8.0);
    let before_toolbar = driver.with(|reel| reel.chrome.pointer_messages);
    driver.pointer_move(120.0, toolbar_y);
    assert!(
        driver.with(|reel| reel.chrome.pointer_in_toolbar && reel.controls_held()),
        "entering toolbar band must set pointer_in_toolbar and hold controls"
    );
    for step in 1..=5 {
        driver.pointer_move(120.0 + step as f32 * 15.0, toolbar_y);
        assert!(
            driver.with(|reel| reel.chrome.pointer_in_toolbar),
            "moving inside visible toolbar band must stay held"
        );
    }
    let after_toolbar = driver.with(|reel| reel.chrome.pointer_messages);
    assert_eq!(
        after_toolbar - before_toolbar,
        1,
        "toolbar hover must emit only one enter transition, not per-pixel motion messages"
    );

    driver.pointer_move(120.0, 240.0);
    assert!(!driver.with(|reel| reel.chrome.pointer_in_toolbar));
    assert_eq!(
        driver.with(|reel| reel.chrome.pointer_messages) - after_toolbar,
        1,
        "leaving toolbar band must emit one leave transition"
    );

    // Toolbar buttons stay clickable under the direct hover sensor.
    driver.pointer_move(120.0, toolbar_y);
    driver.press("Fullscreen");
    assert!(driver.with(|reel| reel.chrome.fullscreen));

    driver.send(Message::BackToStart);
}

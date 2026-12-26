use std::collections::BTreeMap;

use super::*;

#[test]
fn classify_url_distinguishes_direct_media_pages_and_invalid_urls() {
    assert_eq!(
        classify_url("https://cdn.example.org/clips/movie.mp4?token=1").unwrap(),
        UrlKind::DirectMedia
    );
    assert_eq!(
        classify_url("https://stream.example.org/live/master.m3u8").unwrap(),
        UrlKind::DirectMedia
    );
    assert_eq!(
        classify_url("https://video.example.org/watch?v=abc123").unwrap(),
        UrlKind::WebPage
    );
    assert_eq!(
        classify_url("HTTPS://cdn.example.org/clips/movie.mp4").unwrap(),
        UrlKind::DirectMedia
    );
    assert!(matches!(
        classify_url("ftp://example.org/video.mp4"),
        Err(UrlError::UnsupportedScheme)
    ));
    assert!(matches!(
        classify_url("https:///no-host"),
        Err(UrlError::MissingHost)
    ));
}

#[test]
fn classify_url_recognizes_all_advertised_video_extensions() {
    for ext in [
        "mp4", "m4v", "mkv", "webm", "mov", "avi", "ts", "m2ts", "mts", "flv", "ogv", "3gp", "wmv",
        "mpg", "mpeg", "m3u8", "m3u",
    ] {
        let url = format!("https://cdn.example.org/media/sample.{ext}?dl=1");
        assert_eq!(
            classify_url(&url).unwrap(),
            UrlKind::DirectMedia,
            "expected .{ext} URL to classify as DirectMedia"
        );
    }
}

#[test]
fn parse_yt_dlp_json_extracts_title_headers_qualities_and_subtitles() {
    let json = r#"{
        "title": "Mountain Dawn",
        "thumbnail": "https://img.example.org/thumb.jpg",
        "http_headers": {
            "User-Agent": "ReelTest/1.0",
            "Referer": "https://video.example.org/",
            "X-Token": "abc"
        },
        "formats": [
            {
                "format_id": "137",
                "url": "https://cdn.example.org/video-only.mp4",
                "ext": "mp4",
                "vcodec": "avc1",
                "acodec": "none",
                "width": 1920,
                "height": 1080,
                "tbr": 4000.0
            },
            {
                "format_id": "18",
                "url": "https://cdn.example.org/360p.mp4",
                "ext": "mp4",
                "vcodec": "avc1",
                "acodec": "mp4a",
                "width": 640,
                "height": 360,
                "tbr": 700.0
            },
            {
                "format_id": "22",
                "url": "https://cdn.example.org/720p.mp4",
                "ext": "mp4",
                "vcodec": "avc1",
                "acodec": "mp4a",
                "width": 1280,
                "height": 720,
                "tbr": 2200.0
            }
        ],
        "subtitles": {
            "en": [
                {"ext": "json3", "url": "https://cdn.example.org/en.json3"},
                {"ext": "vtt", "url": "https://cdn.example.org/en.vtt", "name": "English"}
            ],
            "uk": [
                {"ext": "srt", "url": "https://cdn.example.org/uk.srt", "name": "Ukrainian"}
            ]
        }
    }"#;

    let resolved = parse_yt_dlp_json(json).expect("parses yt-dlp json");
    assert_eq!(resolved.title, "Mountain Dawn");
    assert_eq!(resolved.stream_url, "https://cdn.example.org/720p.mp4");
    assert_eq!(resolved.qualities.len(), 2);
    assert_eq!(resolved.qualities[0].label, "360p");
    assert_eq!(resolved.qualities[1].label, "720p");
    assert_eq!(resolved.initial_quality, 1);
    assert_eq!(resolved.headers.user_agent.as_deref(), Some("ReelTest/1.0"));
    assert_eq!(
        resolved.headers.referer.as_deref(),
        Some("https://video.example.org/")
    );
    assert_eq!(
        resolved.headers.custom,
        vec![("X-Token".to_owned(), "abc".to_owned())]
    );
    assert_eq!(resolved.subtitles.len(), 2);
    assert_eq!(resolved.subtitles[0].label, "English");
    assert_eq!(resolved.subtitles[0].url, "https://cdn.example.org/en.vtt");
    assert_eq!(resolved.subtitles[1].label, "Ukrainian");
}

#[test]
fn parse_yt_dlp_json_rejects_empty_and_malformed_payloads() {
    assert!(matches!(
        parse_yt_dlp_json("{bad"),
        Err(UrlError::InvalidJson(_))
    ));
    assert!(matches!(
        parse_yt_dlp_json(r#"{"title": "Empty", "formats": []}"#),
        Err(UrlError::NoPlayableStream)
    ));
}

#[test]
fn parse_yt_dlp_json_supports_hls_formats_and_direct_top_level_url() {
    let hls = r#"{
        "title": "Live Feed",
        "formats": [
            {
                "format_id": "hls-720",
                "url": "https://cdn.example.org/live/720p.m3u8",
                "protocol": "m3u8_native",
                "ext": "mp4",
                "vcodec": "avc1",
                "height": 720
            }
        ]
    }"#;
    let resolved = parse_yt_dlp_json(hls).expect("parses hls");
    assert_eq!(resolved.title, "Live Feed");
    assert_eq!(
        resolved.stream_url,
        "https://cdn.example.org/live/720p.m3u8"
    );
    assert_eq!(resolved.qualities.len(), 1);

    let top_level = r#"{
        "title": "Direct Clip",
        "url": "https://cdn.example.org/direct.mp4"
    }"#;
    let resolved = parse_yt_dlp_json(top_level).expect("parses top-level url");
    assert_eq!(resolved.stream_url, "https://cdn.example.org/direct.mp4");
}

#[test]
fn parse_yt_dlp_json_accepts_uppercase_schemes_and_omits_mismatched_qualities() {
    let json = r#"{
        "title": "Uppercase Direct",
        "url": "HTTPS://cdn.example.org/master.mp4",
        "formats": [
            {
                "format_id": "18",
                "url": "HTTP://cdn.example.org/360p.mp4",
                "ext": "mp4",
                "vcodec": "avc1",
                "acodec": "mp4a",
                "height": 360
            },
            {
                "format_id": "22",
                "url": "HTTPS://cdn.example.org/720p.mp4",
                "ext": "mp4",
                "vcodec": "avc1",
                "acodec": "mp4a",
                "height": 720
            }
        ],
        "subtitles": {
            "en": [
                {"ext": "vtt", "url": "HTTPS://cdn.example.org/en.vtt", "name": "English"}
            ]
        }
    }"#;
    let resolved = parse_yt_dlp_json(json).expect("accepts uppercase HTTP(S) schemes");
    assert_eq!(resolved.stream_url, "HTTPS://cdn.example.org/master.mp4");
    assert!(
        resolved.qualities.is_empty(),
        "qualities must be cleared when top-level url is absent from formats"
    );
    assert_eq!(resolved.subtitles.len(), 1);
    assert_eq!(resolved.subtitles[0].url, "HTTPS://cdn.example.org/en.vtt");
}

const MIXED_SPLIT_JSON: &str = r#"{
    "title": "High Res Split",
    "http_headers": {
        "User-Agent": "ReelTest/2.0",
        "Referer": "https://video.example.org/watch?v=4k"
    },
    "formats": [
        {
            "format_id": "sb0",
            "url": "https://cdn.example.org/storyboard.mhtml",
            "ext": "mhtml",
            "protocol": "mhtml",
            "vcodec": "none",
            "acodec": "none"
        },
        {
            "format_id": "18",
            "url": "https://cdn.example.org/360p-muxed.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1.42001E",
            "acodec": "mp4a.40.2",
            "width": 640,
            "height": 360,
            "tbr": 700.0
        },
        {
            "format_id": "134",
            "url": "https://cdn.example.org/360p-video.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1.4d401e",
            "acodec": "none",
            "width": 640,
            "height": 360,
            "vbr": 450.0
        },
        {
            "format_id": "136",
            "url": "https://cdn.example.org/720p-avc1.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1.4d401f",
            "acodec": "none",
            "width": 1280,
            "height": 720,
            "vbr": 1800.0
        },
        {
            "format_id": "270",
            "url": "https://cdn.example.org/1080p-silent.m3u8",
            "ext": "mp4",
            "protocol": "m3u8_native",
            "vcodec": "avc1.640028",
            "acodec": "none",
            "width": 1920,
            "height": 1080,
            "tbr": 4500.0
        },
        {
            "format_id": "248",
            "url": "https://cdn.example.org/1080p-vp9.webm",
            "ext": "webm",
            "protocol": "https",
            "vcodec": "vp9",
            "acodec": "none",
            "width": 1920,
            "height": 1080,
            "fps": 30.0,
            "vbr": 2400.0
        },
        {
            "format_id": "137",
            "url": "https://cdn.example.org/1080p-avc1.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1.640028",
            "acodec": "none",
            "width": 1920,
            "height": 1080,
            "fps": 30.0,
            "vbr": 3800.0
        },
        {
            "format_id": "271",
            "url": "https://cdn.example.org/1440p-vp9.webm",
            "ext": "webm",
            "protocol": "https",
            "vcodec": "vp09.00.50.08",
            "acodec": "none",
            "width": 2560,
            "height": 1440,
            "vbr": 8000.0
        },
        {
            "format_id": "313",
            "url": "https://cdn.example.org/2160p-vp9.webm",
            "ext": "webm",
            "protocol": "https",
            "vcodec": "vp9",
            "acodec": "none",
            "width": 3840,
            "height": 2160,
            "vbr": 16000.0
        },
        {
            "format_id": "401",
            "url": "https://cdn.example.org/2160p-av01.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "av01.0.12M.08",
            "acodec": "none",
            "width": 3840,
            "height": 2160,
            "vbr": 12000.0
        },
        {
            "format_id": "dash-4k",
            "url": "https://cdn.example.org/2160p.mpd",
            "ext": "mp4",
            "protocol": "http_dash_segments",
            "vcodec": "avc1.640033",
            "acodec": "none",
            "width": 3840,
            "height": 2160,
            "vbr": 25000.0
        },
        {
            "format_id": "139",
            "url": "https://cdn.example.org/audio-low.m4a",
            "ext": "m4a",
            "protocol": "https",
            "vcodec": "none",
            "acodec": "mp4a.40.5",
            "abr": 48.0,
            "language_preference": 10
        },
        {
            "format_id": "140-drc",
            "url": "https://cdn.example.org/audio-drc.m4a",
            "ext": "m4a",
            "protocol": "https",
            "vcodec": "none",
            "acodec": "mp4a.40.2",
            "abr": 128.0,
            "language_preference": 10
        },
        {
            "format_id": "140-dub",
            "url": "https://cdn.example.org/audio-dub.m4a",
            "ext": "m4a",
            "protocol": "https",
            "vcodec": "none",
            "acodec": "mp4a.40.2",
            "abr": 128.0,
            "language_preference": -1
        },
        {
            "format_id": "140",
            "url": "https://cdn.example.org/audio-aac.m4a",
            "ext": "m4a",
            "protocol": "https",
            "vcodec": "none",
            "acodec": "mp4a.40.2",
            "abr": 128.0,
            "language_preference": 10
        },
        {
            "format_id": "251",
            "url": "https://cdn.example.org/audio-opus.webm",
            "ext": "webm",
            "protocol": "https",
            "vcodec": "none",
            "acodec": "opus",
            "abr": 130.0,
            "language_preference": 10
        }
    ]
}"#;

const PRECEDENCE_AND_CROSS_CONTAINER_JSON: &str = r#"{
    "title": "Mixed Streams",
    "formats": [
        {
            "format_id": "mux-720",
            "url": "https://cdn.example.org/720p-muxed.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1",
            "acodec": "mp4a",
            "width": 1280,
            "height": 720,
            "tbr": 2000.0
        },
        {
            "format_id": "split-720",
            "url": "https://cdn.example.org/720p-split.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1",
            "acodec": "none",
            "width": 1280,
            "height": 720,
            "vbr": 3000.0
        },
        {
            "format_id": "hls-1080",
            "url": "https://cdn.example.org/1080p.m3u8",
            "ext": "mp4",
            "protocol": "m3u8_native",
            "vcodec": "avc1",
            "acodec": "mp4a",
            "width": 1920,
            "height": 1080,
            "tbr": 4000.0
        },
        {
            "format_id": "split-1080",
            "url": "https://cdn.example.org/1080p-split.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1",
            "acodec": "none",
            "width": 1920,
            "height": 1080,
            "vbr": 4500.0
        },
        {
            "format_id": "split-1440-hevc",
            "url": "https://cdn.example.org/1440p-hevc.mkv",
            "ext": "mkv",
            "protocol": "https",
            "vcodec": "hev1.1.6.L120.90",
            "acodec": "none",
            "width": 2560,
            "height": 1440,
            "vbr": 7000.0
        },
        {
            "format_id": "low-m4a",
            "url": "https://cdn.example.org/audio-48k.m4a",
            "ext": "m4a",
            "protocol": "https",
            "vcodec": "none",
            "acodec": "mp4a.40.5",
            "abr": 48.0
        },
        {
            "format_id": "high-opus",
            "url": "https://cdn.example.org/audio-160k.webm",
            "ext": "webm",
            "protocol": "https",
            "vcodec": "none",
            "acodec": "opus",
            "abr": 160.0
        }
    ]
}"#;

const REQUESTED_WITH_FORMATS_JSON: &str = r#"{
    "title": "Requested Pair",
    "requested_formats": [
        {
            "format_id": "248",
            "url": "https://cdn.example.org/1080p-vp9.webm",
            "ext": "webm",
            "protocol": "https",
            "vcodec": "vp9",
            "acodec": "none",
            "width": 1920,
            "height": 1080,
            "http_headers": { "User-Agent": "ReqAgent/1.0" }
        },
        {
            "format_id": "251",
            "url": "https://cdn.example.org/audio.webm",
            "ext": "webm",
            "protocol": "https",
            "vcodec": "none",
            "acodec": "opus"
        }
    ],
    "formats": [
        {
            "format_id": "18",
            "url": "https://cdn.example.org/360p.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1",
            "acodec": "mp4a",
            "width": 640,
            "height": 360
        },
        {
            "format_id": "137",
            "url": "https://cdn.example.org/1080p-avc1.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1",
            "acodec": "none",
            "width": 1920,
            "height": 1080,
            "http_headers": { "User-Agent": "FmtAgent/1.0" }
        },
        {
            "format_id": "248",
            "url": "https://cdn.example.org/1080p-vp9.webm",
            "ext": "webm",
            "protocol": "https",
            "vcodec": "vp9",
            "acodec": "none",
            "width": 1920,
            "height": 1080
        },
        {
            "format_id": "251",
            "url": "https://cdn.example.org/audio.webm",
            "ext": "webm",
            "protocol": "https",
            "vcodec": "none",
            "acodec": "opus",
            "abr": 128.0
        }
    ]
}"#;

const REQUESTED_ONLY_JSON: &str = r#"{
    "title": "Requested Only",
    "requested_formats": [
        {
            "format_id": "137",
            "url": "https://cdn.example.org/1080p.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1",
            "acodec": "none",
            "width": 1920,
            "height": 1080,
            "http_headers": { "Referer": "https://video.example.org/" }
        },
        {
            "format_id": "140",
            "url": "https://cdn.example.org/audio.m4a",
            "ext": "m4a",
            "protocol": "https",
            "vcodec": "none",
            "acodec": "mp4a.40.2"
        }
    ]
}"#;

const HIGHER_MUXED_OVER_SPLIT_JSON: &str = r#"{
    "title": "Higher Muxed Beats Lower Split",
    "requested_formats": [
        {
            "format_id": "136",
            "url": "https://cdn.example.org/720p-video.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1",
            "acodec": "none",
            "width": 1280,
            "height": 720
        },
        {
            "format_id": "140",
            "url": "https://cdn.example.org/audio.m4a",
            "ext": "m4a",
            "protocol": "https",
            "vcodec": "none",
            "acodec": "mp4a.40.2"
        }
    ],
    "formats": [
        {
            "format_id": "136",
            "url": "https://cdn.example.org/720p-video.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1",
            "acodec": "none",
            "width": 1280,
            "height": 720
        },
        {
            "format_id": "140",
            "url": "https://cdn.example.org/audio.m4a",
            "ext": "m4a",
            "protocol": "https",
            "vcodec": "none",
            "acodec": "mp4a.40.2"
        },
        {
            "format_id": "mux-1080",
            "url": "https://cdn.example.org/1080p-muxed.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1",
            "acodec": "mp4a.40.2",
            "width": 1920,
            "height": 1080
        }
    ]
}"#;

const SEGMENTED_ONLY_JSON: &str = r#"{
    "title": "Segmented Only",
    "formats": [
        {
            "format_id": "dash-v",
            "url": "https://cdn.example.org/video.mpd",
            "ext": "mp4",
            "protocol": "http_dash_segments",
            "vcodec": "avc1",
            "acodec": "none",
            "height": 1080
        },
        {
            "format_id": "dash-a",
            "url": "https://cdn.example.org/audio.mpd",
            "ext": "m4a",
            "protocol": "http_dash_segments",
            "vcodec": "none",
            "acodec": "mp4a.40.2"
        }
    ]
}"#;

#[test]
fn parse_yt_dlp_json_pairs_split_video_and_audio_across_mixed_qualities() {
    let resolved =
        parse_yt_dlp_json(MIXED_SPLIT_JSON).expect("parses mixed muxed + split yt-dlp json");
    let labels: Vec<&str> = resolved
        .qualities
        .iter()
        .map(|q| q.label.as_str())
        .collect();
    assert_eq!(labels, vec!["360p", "720p", "1080p", "1440p", "2160p"]);

    let expected = [
        ("https://cdn.example.org/360p-muxed.mp4", None),
        (
            "https://cdn.example.org/720p-avc1.mp4",
            Some("https://cdn.example.org/audio-aac.m4a"),
        ),
        (
            "https://cdn.example.org/1080p-avc1.mp4",
            Some("https://cdn.example.org/audio-aac.m4a"),
        ),
        (
            "https://cdn.example.org/1440p-vp9.webm",
            Some("https://cdn.example.org/audio-opus.webm"),
        ),
        (
            "https://cdn.example.org/2160p-av01.mp4",
            Some("https://cdn.example.org/audio-aac.m4a"),
        ),
    ];
    for (option, (url, audio_url)) in resolved.qualities.iter().zip(expected) {
        assert_eq!(option.url, url);
        assert_eq!(option.audio_url.as_deref(), audio_url);
    }
    assert_eq!(resolved.initial_quality, 4);
    assert_eq!(
        resolved.stream_url,
        "https://cdn.example.org/2160p-av01.mp4"
    );
    assert_eq!(
        resolved.audio_url.as_deref(),
        Some("https://cdn.example.org/audio-aac.m4a")
    );

    let options = resolved.to_stream_options(Duration::from_secs(42));
    assert_eq!(
        options.audio_url.as_deref(),
        Some("https://cdn.example.org/audio-aac.m4a")
    );
    assert_eq!(options.start_at, Duration::from_secs(42));
    assert_eq!(options.qualities.len(), 5);
    assert_eq!(options.initial_quality, 4);
    assert_eq!(options.headers.user_agent.as_deref(), Some("ReelTest/2.0"));
}

#[test]
fn parse_yt_dlp_json_prefers_muxed_and_hls_at_same_height_and_pairs_cross_container() {
    let resolved = parse_yt_dlp_json(PRECEDENCE_AND_CROSS_CONTAINER_JSON)
        .expect("parses mixed muxed/hls/split");
    let labels: Vec<&str> = resolved
        .qualities
        .iter()
        .map(|q| q.label.as_str())
        .collect();
    assert_eq!(labels, vec!["720p", "1080p", "1440p"]);
    assert_eq!(
        resolved.qualities[0].url,
        "https://cdn.example.org/720p-muxed.mp4"
    );
    assert_eq!(resolved.qualities[0].audio_url, None);
    assert_eq!(
        resolved.qualities[1].url,
        "https://cdn.example.org/1080p.m3u8"
    );
    assert_eq!(resolved.qualities[1].audio_url, None);
    assert_eq!(
        resolved.qualities[2].url,
        "https://cdn.example.org/1440p-hevc.mkv"
    );
    assert_eq!(
        resolved.qualities[2].audio_url.as_deref(),
        Some("https://cdn.example.org/audio-160k.webm")
    );
}

#[test]
fn parse_yt_dlp_json_handles_requested_formats_and_prefers_higher_muxed() {
    let resolved =
        parse_yt_dlp_json(REQUESTED_WITH_FORMATS_JSON).expect("parses requested_formats");
    assert_eq!(resolved.qualities.len(), 2);
    assert_eq!(resolved.initial_quality, 1);
    assert_eq!(
        resolved.stream_url,
        "https://cdn.example.org/1080p-avc1.mp4"
    );
    assert_eq!(resolved.headers.user_agent.as_deref(), Some("FmtAgent/1.0"));

    let resolved = parse_yt_dlp_json(REQUESTED_ONLY_JSON).expect("parses requested_formats alone");
    assert_eq!(resolved.stream_url, "https://cdn.example.org/1080p.mp4");
    assert_eq!(
        resolved.audio_url.as_deref(),
        Some("https://cdn.example.org/audio.m4a")
    );
    assert_eq!(
        resolved
            .to_stream_options(Duration::ZERO)
            .audio_url
            .as_deref(),
        Some("https://cdn.example.org/audio.m4a")
    );
    assert_eq!(
        resolved.headers.referer.as_deref(),
        Some("https://video.example.org/")
    );

    let resolved =
        parse_yt_dlp_json(HIGHER_MUXED_OVER_SPLIT_JSON).expect("parses higher muxed over split");
    assert_eq!(resolved.initial_quality, 1);
    assert_eq!(
        resolved.stream_url,
        "https://cdn.example.org/1080p-muxed.mp4"
    );
    assert_eq!(resolved.audio_url, None);
}

#[test]
fn parse_yt_dlp_json_rejects_segmented_dash_only() {
    assert!(matches!(
        parse_yt_dlp_json(SEGMENTED_ONLY_JSON),
        Err(UrlError::NoPlayableStream)
    ));
}

#[test]
fn wait_with_timeout_kills_child_when_canceled() {
    let mut child = Command::new("sleep")
        .arg("10")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn sleep");
    let cancel = ResolveCancel::new();
    cancel.cancel();
    let started = Instant::now();
    let result = wait_with_timeout(&mut child, Duration::from_secs(10), &cancel);
    assert!(matches!(result, Err(UrlError::Canceled)));
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "cancel must terminate subprocess immediately"
    );
}

#[test]
fn wait_with_timeout_wakes_promptly_on_async_cancel_and_handles_exit_and_timeout() {
    use std::sync::{Arc, mpsc};

    let mut fast = Command::new("true")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn true");
    let no_cancel = ResolveCancel::new();
    let status = wait_with_timeout(&mut fast, Duration::from_secs(2), &no_cancel)
        .expect("fast child exits cleanly");
    assert!(status.success());

    let mut slow = Command::new("sleep")
        .arg("10")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn sleep");
    let timed_out = wait_with_timeout(&mut slow, Duration::from_millis(60), &no_cancel);
    assert!(matches!(timed_out, Err(UrlError::YtDlpTimeout(_))));

    let mut canceled_child = Command::new("sleep")
        .arg("10")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn sleep");
    let cancel = Arc::new(ResolveCancel::new());
    let cancel_worker = Arc::clone(&cancel);
    let (tx, rx) = mpsc::channel();
    let trigger = thread::spawn(move || {
        thread::sleep(Duration::from_millis(2));
        let fired = Instant::now();
        cancel_worker.cancel();
        let _ = tx.send(fired);
    });
    let res = wait_with_timeout(&mut canceled_child, Duration::from_secs(5), &cancel);
    let finished = Instant::now();
    trigger.join().unwrap();
    let fired = rx.recv().unwrap();
    assert!(matches!(res, Err(UrlError::Canceled)));
    let wake_latency = finished.saturating_duration_since(fired);
    assert!(
        wake_latency < Duration::from_millis(12),
        "wait_with_timeout must wake via kernel readiness instead of 25 ms sleep polling (latency: {wake_latency:?})"
    );
}

const DASH_TOP_LEVEL_JSON: &str = r#"{
    "title": "Dash Top Level",
    "url": "https://cdn.example.org/manifest.mpd",
    "protocol": "http_dash_segments",
    "formats": [
        {
            "format_id": "137",
            "url": "https://cdn.example.org/1080p.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1",
            "acodec": "none",
            "width": 1920,
            "height": 1080
        },
        {
            "format_id": "140",
            "url": "https://cdn.example.org/audio.m4a",
            "ext": "m4a",
            "protocol": "https",
            "vcodec": "none",
            "acodec": "mp4a.40.2"
        }
    ]
}"#;

const DEDUPED_TOP_LEVEL_JSON: &str = r#"{
    "title": "Deduped Top",
    "url": "https://cdn.example.org/720p-low.mp4",
    "formats": [
        {
            "format_id": "18",
            "url": "https://cdn.example.org/360p.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1",
            "acodec": "mp4a",
            "height": 360,
            "tbr": 700.0
        },
        {
            "format_id": "22-low",
            "url": "https://cdn.example.org/720p-low.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1",
            "acodec": "mp4a",
            "height": 720,
            "tbr": 1200.0
        },
        {
            "format_id": "22-hi",
            "url": "https://cdn.example.org/720p-hi.mp4",
            "ext": "mp4",
            "protocol": "https",
            "vcodec": "avc1",
            "acodec": "mp4a",
            "height": 720,
            "tbr": 2400.0
        }
    ]
}"#;

#[test]
fn parse_yt_dlp_json_skips_unplayable_top_level_url_and_preserves_deduped_qualities() {
    let resolved = parse_yt_dlp_json(DASH_TOP_LEVEL_JSON).expect("falls back to paired");
    assert_eq!(resolved.stream_url, "https://cdn.example.org/1080p.mp4");
    assert_eq!(
        resolved.audio_url.as_deref(),
        Some("https://cdn.example.org/audio.m4a")
    );

    let resolved = parse_yt_dlp_json(DEDUPED_TOP_LEVEL_JSON).expect("preserves deduped qualities");
    assert_eq!(resolved.qualities.len(), 2);
    assert_eq!(resolved.initial_quality, 1);
    assert_eq!(resolved.stream_url, "https://cdn.example.org/720p-hi.mp4");
}

#[test]
fn headers_from_map_strips_managed_headers_and_caps_custom_count() {
    let mut raw = BTreeMap::new();
    raw.insert("User-Agent".to_owned(), "Agent/1".to_owned());
    raw.insert("Referer".to_owned(), "https://example.org/".to_owned());
    raw.insert("Accept-Encoding".to_owned(), "gzip, deflate, br".to_owned());
    raw.insert("Range".to_owned(), "bytes=0-10".to_owned());
    raw.insert("Host".to_owned(), "cdn.example.org".to_owned());
    raw.insert("Connection".to_owned(), "keep-alive".to_owned());
    raw.insert("Content-Length".to_owned(), "42".to_owned());
    raw.insert("Transfer-Encoding".to_owned(), "chunked".to_owned());
    for i in 0..40 {
        raw.insert(format!("X-Custom-{i:02}"), format!("v{i}"));
    }
    let parsed = headers_from_map(Some(&raw));
    assert_eq!(parsed.user_agent.as_deref(), Some("Agent/1"));
    assert_eq!(parsed.referer.as_deref(), Some("https://example.org/"));
    assert_eq!(parsed.custom.len(), MAX_CUSTOM_HEADERS);
    assert!(parsed.custom.iter().all(|(k, _)| !is_managed_header(k)));
}

#[test]
fn parse_yt_dlp_json_rejects_audio_only_hls_renditions_without_vcodec() {
    let json = r#"{
        "title": "Audio Only HLS",
        "formats": [
            {
                "format_id": "hls-audio",
                "url": "https://cdn.example.org/audio.m3u8",
                "protocol": "m3u8_native",
                "ext": "mp4",
                "acodec": "mp4a.40.2"
            }
        ]
    }"#;
    assert!(matches!(
        parse_yt_dlp_json(json),
        Err(UrlError::NoPlayableStream)
    ));
}

struct GrandchildGuard(Option<Pid>);

impl Drop for GrandchildGuard {
    fn drop(&mut self) {
        if let Some(pid) = self.0 {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
        }
    }
}

fn wait_for_pid_file(path: &std::path::Path, limit: Duration) -> Pid {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if let Ok(text) = std::fs::read_to_string(path)
            && let Ok(raw) = text.trim().parse::<i32>()
            && let Some(pid) = Pid::from_raw(raw)
        {
            return pid;
        }
        thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "grandchild pid file {} was not populated in time",
        path.display()
    );
}

fn process_is_dead(pid: Pid) -> bool {
    if matches!(
        rustix::process::test_kill_process(pid),
        Err(rustix::io::Errno::SRCH)
    ) {
        return true;
    }
    let stat_path = format!("/proc/{}/stat", pid.as_raw_nonzero());
    let Ok(stat) = std::fs::read_to_string(stat_path) else {
        return true;
    };
    let Some((_, after_comm)) = stat.rsplit_once(')') else {
        return false;
    };
    matches!(
        after_comm.trim_start().as_bytes().first(),
        Some(b'Z' | b'X')
    )
}

fn wait_until_dead(pid: Pid, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if process_is_dead(pid) {
            return true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    process_is_dead(pid)
}

#[test]
fn run_command_with_timeout_kills_process_group_on_cancel() {
    use std::sync::{Arc, mpsc};

    let dir = tempfile::tempdir().expect("tempdir");
    let pid_file = dir.path().join("grandchild.pid");
    let pid_file_watcher = pid_file.clone();

    let cancel = Arc::new(ResolveCancel::new());
    let cancel_worker = Arc::clone(&cancel);
    let (tx, rx) = mpsc::channel();
    let watcher = thread::spawn(move || {
        let pid = wait_for_pid_file(&pid_file_watcher, Duration::from_secs(2));
        let _ = tx.send(pid);
        cancel_worker.cancel();
    });

    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg(r#"sleep 30 & echo $! > "$1.tmp" && mv "$1.tmp" "$1"; wait"#)
        .arg("_")
        .arg(&pid_file);

    let started = Instant::now();
    let result = run_command_with_timeout(&mut command, Duration::from_secs(5), &cancel);
    let elapsed = started.elapsed();

    watcher.join().expect("watcher thread");
    let grandchild_pid = rx.recv().expect("grandchild pid");
    let _guard = GrandchildGuard(Some(grandchild_pid));

    assert!(matches!(result, Err(UrlError::Canceled)));
    assert!(
        elapsed < Duration::from_secs(1),
        "canceled command took too long to abort and join pipes: {elapsed:?}"
    );
    assert!(
        wait_until_dead(grandchild_pid, Duration::from_millis(250)),
        "grandchild process {grandchild_pid:?} survived cancel"
    );
}

#[test]
fn run_command_with_timeout_kills_process_group_on_timeout() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pid_file = dir.path().join("grandchild.pid");
    let cancel = ResolveCancel::new();

    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg(r#"sleep 30 & echo $! > "$1.tmp" && mv "$1.tmp" "$1"; wait"#)
        .arg("_")
        .arg(&pid_file);

    let started = Instant::now();
    let result = run_command_with_timeout(&mut command, Duration::from_millis(250), &cancel);
    let elapsed = started.elapsed();

    let grandchild_pid = wait_for_pid_file(&pid_file, Duration::from_millis(200));
    let _guard = GrandchildGuard(Some(grandchild_pid));

    assert!(matches!(result, Err(UrlError::YtDlpTimeout(_))));
    assert!(
        elapsed < Duration::from_secs(1),
        "timed-out command took too long to abort and join pipes: {elapsed:?}"
    );
    assert!(
        wait_until_dead(grandchild_pid, Duration::from_millis(250)),
        "grandchild process {grandchild_pid:?} survived timeout"
    );
}

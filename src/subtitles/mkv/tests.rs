use std::io::Cursor;

use meridian_media::subtitles::Subtitles;

use super::*;

fn ebml_elem(id: &[u8], body: &[u8]) -> Vec<u8> {
    let len = body.len();
    assert!(len < 127);
    let mut out = Vec::with_capacity(id.len() + 1 + len);
    out.extend_from_slice(id);
    out.push(0x80 | (len as u8));
    out.extend_from_slice(body);
    out
}

#[test]
fn extracts_embedded_ass_and_utf8_subtitles_from_mkv() {
    let ebml = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &[]);
    let track_entry = ebml_elem(
        &[0xAE],
        &[
            ebml_elem(&[0xD7], &[3]),
            ebml_elem(&[0x83], &[0x11]),
            ebml_elem(&[0x86], b"S_TEXT/ASS"),
            ebml_elem(&[0x22, 0xB5, 0x9C], b"eng"),
            ebml_elem(&[0x53, 0x6E], b"English"),
        ]
        .concat(),
    );
    let tracks = ebml_elem(&[0x16, 0x54, 0xAE, 0x6B], &track_entry);

    let mut block = vec![0x83, 0x00, 0x64, 0x00]; // track 3, rel_ts=100ms, flags=0
    block.extend_from_slice(b"1,0,Default,,0,0,0,,{\\i1}Hello MKV{\\i0}\\NLine two");
    let block_group = ebml_elem(
        &[0xA0],
        &[
            ebml_elem(&[0xA1], &block),
            ebml_elem(&[0x9B], &[0x07, 0xD0]), // 2000 ms
        ]
        .concat(),
    );
    let cluster = ebml_elem(
        &[0x1F, 0x43, 0xB6, 0x75],
        &[ebml_elem(&[0xE7], &[0x03, 0xE8]), block_group].concat(), // 1000 ms
    );
    let segment = ebml_elem(&[0x18, 0x53, 0x80, 0x67], &[tracks, cluster].concat());
    let data = [ebml, segment].concat();

    let extracted = extract_from_reader(&mut Cursor::new(data)).expect("parses mkv");
    assert_eq!(extracted.len(), 1);
    assert_eq!(extracted[0].label, "English (eng)");
    assert_eq!(extracted[0].language.as_deref(), Some("eng"));

    let parsed = Subtitles::parse(&extracted[0].content).expect("valid vtt");
    assert_eq!(parsed.cues().len(), 1);
    assert_eq!(parsed.cues()[0].start, Duration::from_millis(1100));
    assert_eq!(parsed.cues()[0].end, Duration::from_millis(3100));
    assert_eq!(parsed.cues()[0].lines, vec!["Hello MKV", "Line two"]);
}

fn ebml_elem_u32_size(id: &[u8], body: &[u8]) -> Vec<u8> {
    let len = body.len() as u32;
    let mut out = Vec::with_capacity(id.len() + 4 + body.len());
    out.extend_from_slice(id);
    out.extend_from_slice(&(0x1000_0000_u32 | len).to_be_bytes());
    out.extend_from_slice(body);
    out
}

#[test]
fn skips_oversized_non_subtitle_blocks_and_extracts_unknown_size_clusters() {
    let ebml = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &[]);
    let track_entry = ebml_elem(
        &[0xAE],
        &[
            ebml_elem(&[0xD7], &[3]),
            ebml_elem(&[0x83], &[0x11]),
            ebml_elem(&[0x86], b"S_TEXT/UTF8"),
            ebml_elem(&[0x22, 0xB5, 0x9C], b"eng"),
        ]
        .concat(),
    );
    let tracks = ebml_elem(&[0x16, 0x54, 0xAE, 0x6B], &track_entry);

    // Track 1 (video) SimpleBlock > MAX_ELEMENT_BYTES (4 MiB + 16 bytes).
    let mut big_video = vec![0x81, 0x00, 0x00, 0x00];
    big_video.resize(MAX_ELEMENT_BYTES + 16, 0xAB);
    let big_block = ebml_elem_u32_size(&[0xA3], &big_video);

    let mut sub1 = vec![0x83, 0x00, 0x00, 0x00];
    sub1.extend_from_slice(b"Cluster one");
    let sub1_block = ebml_elem(&[0xA3], &sub1);

    let mut sub2 = vec![0x83, 0x00, 0x00, 0x00];
    sub2.extend_from_slice(b"Cluster two");
    let sub2_block = ebml_elem(&[0xA3], &sub2);

    // Both clusters use unknown EBML size (0xFF).
    let mut cluster1 = vec![0x1F, 0x43, 0xB6, 0x75, 0xFF];
    cluster1.extend_from_slice(&ebml_elem(&[0xE7], &[0x03, 0xE8]));
    cluster1.extend_from_slice(&big_block);
    cluster1.extend_from_slice(&sub1_block);

    let mut cluster2 = vec![0x1F, 0x43, 0xB6, 0x75, 0xFF];
    cluster2.extend_from_slice(&ebml_elem(&[0xE7], &[0x0B, 0xB8]));
    cluster2.extend_from_slice(&sub2_block);

    let mut segment = vec![0x18, 0x53, 0x80, 0x67, 0xFF];
    segment.extend_from_slice(&tracks);
    segment.extend_from_slice(&cluster1);
    segment.extend_from_slice(&cluster2);

    let data = [ebml, segment].concat();
    let extracted = extract_from_reader(&mut Cursor::new(data)).expect("parses mkv");
    assert_eq!(extracted.len(), 1);
    let parsed = Subtitles::parse(&extracted[0].content).expect("valid vtt");
    assert_eq!(parsed.cues().len(), 2);
    assert_eq!(parsed.cues()[0].lines, vec!["Cluster one"]);
    assert_eq!(parsed.cues()[1].lines, vec!["Cluster two"]);
}

#[test]
fn skips_compressed_subtitle_tracks() {
    let ebml = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &[]);
    let encoding = ebml_elem(&[0x62, 0x40], &ebml_elem(&[0x50, 0x34], &[]));
    let encodings = ebml_elem(&[0x6D, 0x80], &encoding);
    let track_entry = ebml_elem(
        &[0xAE],
        &[
            ebml_elem(&[0xD7], &[3]),
            ebml_elem(&[0x83], &[0x11]),
            ebml_elem(&[0x86], b"S_TEXT/UTF8"),
            encodings,
        ]
        .concat(),
    );
    let tracks = ebml_elem(&[0x16, 0x54, 0xAE, 0x6B], &track_entry);
    let mut sub = vec![0x83, 0x00, 0x00, 0x00, 0x78, 0x9C, 0x03, 0x00];
    sub.push(0x01);
    let cluster = ebml_elem(
        &[0x1F, 0x43, 0xB6, 0x75],
        &[ebml_elem(&[0xE7], &[0x03, 0xE8]), ebml_elem(&[0xA3], &sub)].concat(),
    );
    let segment = ebml_elem(&[0x18, 0x53, 0x80, 0x67], &[tracks, cluster].concat());
    let extracted =
        extract_from_reader(&mut Cursor::new([ebml, segment].concat())).expect("parses mkv");
    assert!(extracted.is_empty(), "compressed track must be skipped");
}

#[test]
fn extract_from_reader_preserves_earlier_cues_on_truncated_trailing_cluster() {
    let ebml = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &[]);
    let track_entry = ebml_elem(
        &[0xAE],
        &[
            ebml_elem(&[0xD7], &[3]),
            ebml_elem(&[0x83], &[0x11]),
            ebml_elem(&[0x86], b"S_TEXT/UTF8"),
        ]
        .concat(),
    );
    let tracks = ebml_elem(&[0x16, 0x54, 0xAE, 0x6B], &track_entry);

    let mut sub = vec![0x83, 0x00, 0x00, 0x00];
    sub.extend_from_slice(b"Before truncation");
    let cluster1 = ebml_elem(
        &[0x1F, 0x43, 0xB6, 0x75],
        &[ebml_elem(&[0xE7], &[0x03, 0xE8]), ebml_elem(&[0xA3], &sub)].concat(),
    );
    // Second cluster with truncated ID_TIMESTAMP (claims 4 bytes, only 1 present).
    let truncated_cluster2 = vec![0x1F, 0x43, 0xB6, 0x75, 0xFF, 0xE7, 0x84, 0x01];

    let mut segment = vec![0x18, 0x53, 0x80, 0x67, 0xFF];
    segment.extend_from_slice(&tracks);
    segment.extend_from_slice(&cluster1);
    segment.extend_from_slice(&truncated_cluster2);

    let extracted = extract_from_reader(&mut Cursor::new([ebml, segment].concat()))
        .expect("truncated trailing cluster must not discard earlier cues");
    assert_eq!(extracted.len(), 1);
    let parsed = Subtitles::parse(&extracted[0].content).expect("valid vtt");
    assert_eq!(parsed.cues().len(), 1);
    assert_eq!(parsed.cues()[0].lines, vec!["Before truncation"]);
}

struct CountingReader {
    inner: Cursor<Vec<u8>>,
    seek_calls: usize,
    pos_calls: usize,
    start_seeks: usize,
}

impl CountingReader {
    fn new(data: Vec<u8>) -> Self {
        Self {
            inner: Cursor::new(data),
            seek_calls: 0,
            pos_calls: 0,
            start_seeks: 0,
        }
    }
}

impl Read for CountingReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.inner.read(buf)
    }
}

impl Seek for CountingReader {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.seek_calls += 1;
        match pos {
            SeekFrom::Current(0) => self.pos_calls += 1,
            SeekFrom::Start(_) => self.start_seeks += 1,
            _ => {}
        }
        self.inner.seek(pos)
    }
}

#[test]
fn buffered_cluster_scan_avoids_stream_position_and_start_seeks() {
    let ebml = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &[]);
    let track_entry = ebml_elem(
        &[0xAE],
        &[
            ebml_elem(&[0xD7], &[3]),
            ebml_elem(&[0x83], &[0x11]),
            ebml_elem(&[0x86], b"S_TEXT/UTF8"),
            ebml_elem(&[0x22, 0xB5, 0x9C], b"eng"),
        ]
        .concat(),
    );
    let tracks = ebml_elem(&[0x16, 0x54, 0xAE, 0x6B], &track_entry);

    let mut cluster_body = ebml_elem(&[0xE7], &[0x03, 0xE8]);
    let mut video_frame = vec![0x81, 0x00, 0x00, 0x00];
    video_frame.resize(48, 0x5A);
    let video_block = ebml_elem(&[0xA3], &video_frame);
    for idx in 0..500_u16 {
        cluster_body.extend_from_slice(&video_block);
        if idx % 100 == 0 {
            let mut sub = vec![0x83];
            sub.extend_from_slice(&(idx * 10).to_be_bytes());
            sub.push(0x00);
            sub.extend_from_slice(format!("Cue {idx}").as_bytes());
            cluster_body.extend_from_slice(&ebml_elem(&[0xA3], &sub));
        }
    }
    let cluster = ebml_elem_u32_size(&[0x1F, 0x43, 0xB6, 0x75], &cluster_body);
    let segment = ebml_elem_u32_size(&[0x18, 0x53, 0x80, 0x67], &[tracks, cluster].concat());
    let data = [ebml, segment].concat();

    let mut buffered =
        std::io::BufReader::with_capacity(64 * 1024, CountingReader::new(data.clone()));
    let extracted = extract_from_reader(&mut buffered).expect("parses mkv");
    let counts = buffered.into_inner();
    assert_eq!(counts.pos_calls, 0);
    assert_eq!(counts.start_seeks, 1);
    assert!(
        counts.seek_calls <= 3,
        "expected relative BufReader skips without syscalls, saw {} seeks",
        counts.seek_calls
    );
    assert_eq!(extracted.len(), 1);
    let parsed = Subtitles::parse(&extracted[0].content).expect("valid vtt");
    assert_eq!(parsed.cues().len(), 5);
    assert_eq!(parsed.cues()[0].lines, vec!["Cue 0"]);
    assert_eq!(parsed.cues()[4].lines, vec!["Cue 400"]);

    let truncated = &data[..data.len() - 10];
    let _ = extract_from_reader(&mut Cursor::new(truncated));
}

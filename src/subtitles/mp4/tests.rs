use std::io::Cursor;

use meridian_media::subtitles::Subtitles;

use super::*;

fn mp4_box(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
    let size = (8 + body.len()) as u32;
    [&size.to_be_bytes()[..], &kind, body].concat()
}

fn full_box(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
    mp4_box(kind, &[&[0_u8; 4][..], body].concat())
}

fn build_tx3g_trak(name: &[u8], lang: [u8; 3], sample_len: u32, sample_offset: u32) -> Vec<u8> {
    let sample_desc = full_box(
        *b"stsd",
        &[&1_u32.to_be_bytes()[..], &mp4_box(*b"tx3g", &[0_u8; 8])].concat(),
    );
    let time_box = full_box(
        *b"stts",
        &[
            1_u32.to_be_bytes(),
            1_u32.to_be_bytes(),
            2_000_u32.to_be_bytes(),
        ]
        .concat(),
    );
    let chunk_map = full_box(
        *b"stsc",
        &[
            1_u32.to_be_bytes(),
            1_u32.to_be_bytes(),
            1_u32.to_be_bytes(),
            1_u32.to_be_bytes(),
        ]
        .concat(),
    );
    let size_box = full_box(
        *b"stsz",
        &[
            0_u32.to_be_bytes(),
            1_u32.to_be_bytes(),
            sample_len.to_be_bytes(),
        ]
        .concat(),
    );
    let offset_box = full_box(
        *b"stco",
        &[1_u32.to_be_bytes(), sample_offset.to_be_bytes()].concat(),
    );
    let stbl = mp4_box(
        *b"stbl",
        &[sample_desc, time_box, chunk_map, size_box, offset_box].concat(),
    );
    let minf = mp4_box(*b"minf", &stbl);

    let packed_lang = ((u16::from(lang[0] - 0x60)) << 10)
        | ((u16::from(lang[1] - 0x60)) << 5)
        | u16::from(lang[2] - 0x60);
    let mut mdhd_body = vec![0_u8; 8];
    mdhd_body.extend_from_slice(&1_000_u32.to_be_bytes());
    mdhd_body.extend_from_slice(&2_000_u32.to_be_bytes());
    mdhd_body.extend_from_slice(&packed_lang.to_be_bytes());
    mdhd_body.extend_from_slice(&0_u16.to_be_bytes());
    let mdhd = full_box(*b"mdhd", &mdhd_body);

    let hdlr = full_box(
        *b"hdlr",
        &[&[0_u8; 4][..], b"sbtl", &[0_u8; 12], name].concat(),
    );
    let mdia = mp4_box(*b"mdia", &[mdhd, hdlr, minf].concat());
    mp4_box(*b"trak", &mdia)
}

#[test]
fn extracts_embedded_tx3g_subtitles_from_mp4() {
    let text = b"{\\an8}Hello MP4";
    let mut sample = Vec::new();
    sample.extend_from_slice(&(text.len() as u16).to_be_bytes());
    sample.extend_from_slice(text);

    let ftyp = mp4_box(*b"ftyp", b"isom\0\0\0\0isom");
    let mdat = mp4_box(*b"mdat", &sample);
    let sample_offset = (ftyp.len() + 8) as u32;

    let trak = build_tx3g_trak(b"Ukrainian\0", *b"ukr", sample.len() as u32, sample_offset);
    let moov = mp4_box(*b"moov", &trak);
    let file_bytes = [ftyp, mdat, moov].concat();

    let extracted = extract_from_reader(&mut Cursor::new(file_bytes)).expect("parses mp4");
    assert_eq!(extracted.len(), 1);
    assert_eq!(extracted[0].label, "Ukrainian (ukr)");
    assert_eq!(extracted[0].language.as_deref(), Some("ukr"));

    let parsed = Subtitles::parse(&extracted[0].content).expect("valid vtt");
    assert_eq!(parsed.cues().len(), 1);
    assert_eq!(parsed.cues()[0].start, Duration::ZERO);
    assert_eq!(parsed.cues()[0].end, Duration::from_secs(2));
    assert_eq!(parsed.cues()[0].lines, vec!["Hello MP4"]);
}

#[test]
fn extract_from_reader_caps_subtitle_tracks_at_limit() {
    let text = b"Cue";
    let mut sample = Vec::new();
    sample.extend_from_slice(&(text.len() as u16).to_be_bytes());
    sample.extend_from_slice(text);

    let ftyp = mp4_box(*b"ftyp", b"isom\0\0\0\0isom");
    let mdat = mp4_box(*b"mdat", &sample);
    let sample_offset = (ftyp.len() + 8) as u32;

    let mut traks = Vec::new();
    for idx in 0..(MAX_SUBTITLE_TRACKS + 5) {
        let name = format!("Track {idx}\0");
        traks.extend_from_slice(&build_tx3g_trak(
            name.as_bytes(),
            *b"eng",
            sample.len() as u32,
            sample_offset,
        ));
    }
    let moov = mp4_box(*b"moov", &traks);
    let file_bytes = [ftyp, mdat, moov].concat();

    let extracted = extract_from_reader(&mut Cursor::new(file_bytes)).expect("parses mp4");
    assert_eq!(extracted.len(), MAX_SUBTITLE_TRACKS);
}

#[test]
fn extract_wvtt_payload_bounds_nesting_and_collects_multiple_cues() {
    let two_cues = [
        mp4_box(*b"vttc", &mp4_box(*b"payl", b"First")),
        mp4_box(*b"vttc", &mp4_box(*b"payl", b"Second")),
    ]
    .concat();
    assert_eq!(
        extract_wvtt_payload(&two_cues).as_deref(),
        Some("First\nSecond")
    );

    let mut nested = mp4_box(*b"payl", b"Deep");
    for _ in 0..16 {
        nested = mp4_box(*b"vttc", &nested);
    }
    assert_eq!(extract_wvtt_payload(&nested), None);
}

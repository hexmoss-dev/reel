//! Pure-Rust Matroska/WebM embedded text subtitle extractor (`S_TEXT/UTF8`,
//! `S_TEXT/ASS`, `S_TEXT/SSA`, `S_TEXT/WEBVTT`).

use std::{
    collections::HashMap,
    io::{Read, Seek, SeekFrom},
    time::Duration,
};

use super::{LoadedSubtitle, PlainCue, cues_to_vtt, format_track_label, strip_ass_tags};

const ID_EBML: u32 = 0x1A45_DFA3;
const ID_SEGMENT: u32 = 0x1853_8067;
const ID_INFO: u32 = 0x1549_A966;
const ID_TIMESTAMP_SCALE: u32 = 0x002A_D7B1;
const ID_TRACKS: u32 = 0x1654_AE6B;
const ID_TRACK_ENTRY: u32 = 0xAE;
const ID_TRACK_NUMBER: u32 = 0xD7;
const ID_TRACK_TYPE: u32 = 0x83;
const ID_CODEC_ID: u32 = 0x86;
const ID_LANGUAGE: u32 = 0x0022_B59C;
const ID_LANGUAGE_BCP47: u32 = 0x0022_B59D;
const ID_NAME: u32 = 0x536E;
const ID_CONTENT_ENCODINGS: u32 = 0x6D80;
const ID_SEEK_HEAD: u32 = 0x114D_9B74;
const ID_CUES: u32 = 0x1C53_BB6B;
const ID_ATTACHMENTS: u32 = 0x1941_A469;
const ID_CHAPTERS: u32 = 0x1043_A770;
const ID_TAGS: u32 = 0x1254_C367;
const ID_CLUSTER: u32 = 0x1F43_B675;
const ID_TIMESTAMP: u32 = 0xE7;
const ID_SIMPLE_BLOCK: u32 = 0xA3;
const ID_BLOCK_GROUP: u32 = 0xA0;
const ID_BLOCK: u32 = 0xA1;
const ID_BLOCK_DURATION: u32 = 0x9B;

const TRACK_TYPE_SUBTITLE: u64 = 0x11;
const DEFAULT_TIMESTAMP_SCALE_NS: u64 = 1_000_000;
const DEFAULT_CUE_DURATION: Duration = Duration::from_secs(3);
const MAX_ELEMENT_BYTES: usize = 4 << 20;
const MAX_SUBTITLE_TRACKS: usize = 32;
const MAX_CUES_PER_TRACK: usize = 50_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TextCodec {
    Plain,
    Ass,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EbmlSize {
    Known(u64),
    Unknown,
}

impl EbmlSize {
    const fn known(self) -> Option<u64> {
        match self {
            Self::Known(val) => Some(val),
            Self::Unknown => None,
        }
    }
}

enum TrackEntry {
    Subtitle(SubTrack),
    Other,
}

struct SubTrack {
    number: u64,
    codec: TextCodec,
    name: Option<String>,
    language: Option<String>,
    cues: Vec<PlainCue>,
}

pub(super) fn extract_from_reader<R: Read + Seek>(reader: &mut R) -> Option<Vec<LoadedSubtitle>> {
    let file_len = reader.seek(SeekFrom::End(0)).ok()?;
    reader.seek(SeekFrom::Start(0)).ok()?;

    let (ebml_id, ebml_size) = read_element_header(reader, file_len)?;
    if ebml_id != ID_EBML {
        return None;
    }
    skip_element(reader, ebml_size, file_len)?;

    let (seg_id, seg_size) = read_element_header(reader, file_len)?;
    if seg_id != ID_SEGMENT {
        return None;
    }
    let seg_end = seg_size
        .known()
        .and_then(|size| reader.stream_position().ok()?.checked_add(size))
        .map_or(file_len, |end| end.min(file_len));

    let mut scale_ns = DEFAULT_TIMESTAMP_SCALE_NS;
    let mut tracks: Vec<SubTrack> = Vec::new();
    let mut track_index: HashMap<u64, usize> = HashMap::new();

    while reader.stream_position().ok()? < seg_end {
        let Some((id, size)) = read_element_header(reader, seg_end) else {
            break;
        };
        let end = element_end(reader, size, seg_end)?;
        match id {
            ID_INFO => parse_info(reader, end, &mut scale_ns)?,
            ID_TRACKS => {
                parse_tracks(reader, end, &mut tracks, &mut track_index)?;
                if tracks.is_empty() {
                    return Some(Vec::new());
                }
            }
            ID_CLUSTER if !tracks.is_empty() => {
                parse_cluster(
                    reader,
                    end,
                    size == EbmlSize::Unknown,
                    scale_ns,
                    &mut tracks,
                    &track_index,
                )?;
            }
            _ => {
                reader.seek(SeekFrom::Start(end)).ok()?;
            }
        }
    }

    let loaded = tracks
        .into_iter()
        .enumerate()
        .filter(|(_, track)| !track.cues.is_empty())
        .map(|(idx, mut track)| {
            track.cues.sort_by_key(|cue| cue.start);
            LoadedSubtitle {
                label: format_track_label(track.name.as_deref(), track.language.as_deref(), idx),
                language: track.language,
                content: cues_to_vtt(&track.cues),
            }
        })
        .collect();
    Some(loaded)
}

fn parse_info<R: Read + Seek>(reader: &mut R, end: u64, scale_ns: &mut u64) -> Option<()> {
    while reader.stream_position().ok()? < end {
        let (id, size) = read_element_header(reader, end)?;
        let child_end = element_end(reader, size, end)?;
        if id == ID_TIMESTAMP_SCALE
            && let Some(val) = read_uint(reader, size.known()?)
            && val > 0
        {
            *scale_ns = val;
        } else {
            reader.seek(SeekFrom::Start(child_end)).ok()?;
        }
    }
    Some(())
}

fn parse_tracks<R: Read + Seek>(
    reader: &mut R,
    end: u64,
    tracks: &mut Vec<SubTrack>,
    track_index: &mut HashMap<u64, usize>,
) -> Option<()> {
    while reader.stream_position().ok()? < end {
        let (id, size) = read_element_header(reader, end)?;
        let child_end = element_end(reader, size, end)?;
        if id == ID_TRACK_ENTRY && tracks.len() < MAX_SUBTITLE_TRACKS {
            if let TrackEntry::Subtitle(track) = parse_track_entry(reader, child_end)? {
                track_index.insert(track.number, tracks.len());
                tracks.push(track);
            }
        } else {
            reader.seek(SeekFrom::Start(child_end)).ok()?;
        }
    }
    Some(())
}

fn parse_track_entry<R: Read + Seek>(reader: &mut R, end: u64) -> Option<TrackEntry> {
    let mut number = 0_u64;
    let mut track_type = 0_u64;
    let mut codec_id = String::new();
    let mut language: Option<String> = None;
    let mut language_bcp47: Option<String> = None;
    let mut name: Option<String> = None;
    let mut has_content_encoding = false;

    while reader.stream_position().ok()? < end {
        let (id, size) = read_element_header(reader, end)?;
        let child_end = element_end(reader, size, end)?;
        match id {
            ID_TRACK_NUMBER => number = read_uint(reader, size.known()?)?,
            ID_TRACK_TYPE => track_type = read_uint(reader, size.known()?)?,
            ID_CODEC_ID => codec_id = read_string(reader, size.known()?)?,
            ID_LANGUAGE => language = Some(read_string(reader, size.known()?)?),
            ID_LANGUAGE_BCP47 => language_bcp47 = Some(read_string(reader, size.known()?)?),
            ID_NAME => name = Some(read_string(reader, size.known()?)?),
            ID_CONTENT_ENCODINGS => {
                has_content_encoding = true;
                reader.seek(SeekFrom::Start(child_end)).ok()?;
            }
            _ => {
                reader.seek(SeekFrom::Start(child_end)).ok()?;
            }
        }
    }

    if track_type != TRACK_TYPE_SUBTITLE || number == 0 || has_content_encoding {
        return Some(TrackEntry::Other);
    }
    let codec = match codec_id.as_str() {
        "S_TEXT/UTF8" | "S_TEXT/WEBVTT" => TextCodec::Plain,
        "S_TEXT/ASS" | "S_TEXT/SSA" => TextCodec::Ass,
        _ => return Some(TrackEntry::Other),
    };
    let chosen_lang = language_bcp47
        .filter(|s| !s.is_empty())
        .or_else(|| language.filter(|s| !s.is_empty()));
    Some(TrackEntry::Subtitle(SubTrack {
        number,
        codec,
        name,
        language: chosen_lang,
        cues: Vec::new(),
    }))
}

fn is_segment_child(id: u32) -> bool {
    matches!(
        id,
        ID_CLUSTER
            | ID_INFO
            | ID_TRACKS
            | ID_CUES
            | ID_SEEK_HEAD
            | ID_ATTACHMENTS
            | ID_CHAPTERS
            | ID_TAGS
    )
}

fn parse_cluster<R: Read + Seek>(
    reader: &mut R,
    end: u64,
    unknown_size: bool,
    scale_ns: u64,
    tracks: &mut [SubTrack],
    track_index: &HashMap<u64, usize>,
) -> Option<()> {
    let mut cluster_ts = 0_u64;
    while reader.stream_position().ok()? < end {
        let elem_start = reader.stream_position().ok()?;
        let Some((id, size)) = read_element_header(reader, end) else {
            break;
        };
        if unknown_size && is_segment_child(id) {
            reader.seek(SeekFrom::Start(elem_start)).ok()?;
            break;
        }
        let child_end = element_end(reader, size, end)?;
        match id {
            ID_TIMESTAMP => cluster_ts = read_uint(reader, size.known()?)?,
            ID_SIMPLE_BLOCK => {
                if let BlockMatch::Matched(track_num, payload) =
                    read_matching_block(reader, child_end, track_index)?
                {
                    record_block_body(
                        track_num,
                        &payload,
                        cluster_ts,
                        None,
                        scale_ns,
                        tracks,
                        track_index,
                    );
                }
            }
            ID_BLOCK_GROUP => {
                parse_block_group(reader, child_end, cluster_ts, scale_ns, tracks, track_index)?;
            }
            _ => {
                reader.seek(SeekFrom::Start(child_end)).ok()?;
            }
        }
    }
    Some(())
}

fn parse_block_group<R: Read + Seek>(
    reader: &mut R,
    end: u64,
    cluster_ts: u64,
    scale_ns: u64,
    tracks: &mut [SubTrack],
    track_index: &HashMap<u64, usize>,
) -> Option<()> {
    let mut matched_block: Option<(u64, Vec<u8>)> = None;
    let mut duration_ticks: Option<u64> = None;

    while reader.stream_position().ok()? < end {
        let (id, size) = read_element_header(reader, end)?;
        let child_end = element_end(reader, size, end)?;
        match id {
            ID_BLOCK => {
                if let BlockMatch::Matched(track_num, body) =
                    read_matching_block(reader, child_end, track_index)?
                {
                    matched_block = Some((track_num, body));
                }
            }
            ID_BLOCK_DURATION => duration_ticks = read_uint(reader, size.known()?),
            _ => {
                reader.seek(SeekFrom::Start(child_end)).ok()?;
            }
        }
    }
    if let Some((track_num, body)) = matched_block {
        record_block_body(
            track_num,
            &body,
            cluster_ts,
            duration_ticks,
            scale_ns,
            tracks,
            track_index,
        );
    }
    Some(())
}

enum BlockMatch {
    Matched(u64, Vec<u8>),
    Skipped,
}

/// Peeks the block's leading track-number VINT and seeks past non-subtitle
/// blocks without reading or allocating video/audio frame payloads.
fn read_matching_block<R: Read + Seek>(
    reader: &mut R,
    block_end: u64,
    track_index: &HashMap<u64, usize>,
) -> Option<BlockMatch> {
    let Some(track_num) = read_vint(reader, block_end) else {
        reader.seek(SeekFrom::Start(block_end)).ok()?;
        return Some(BlockMatch::Skipped);
    };
    if !track_index.contains_key(&track_num) {
        reader.seek(SeekFrom::Start(block_end)).ok()?;
        return Some(BlockMatch::Skipped);
    }
    let pos = reader.stream_position().ok()?;
    let remaining = block_end.saturating_sub(pos);
    let Some(body) = read_bytes_bounded(reader, remaining) else {
        reader.seek(SeekFrom::Start(block_end)).ok()?;
        return Some(BlockMatch::Skipped);
    };
    Some(BlockMatch::Matched(track_num, body))
}

fn record_block_body(
    track_num: u64,
    body: &[u8],
    cluster_ts: u64,
    duration_ticks: Option<u64>,
    scale_ns: u64,
    tracks: &mut [SubTrack],
    track_index: &HashMap<u64, usize>,
) {
    let Some(&idx) = track_index.get(&track_num) else {
        return;
    };
    if body.len() < 3 {
        return;
    }
    let flags = body[2];
    // Laced blocks carry multiple packed frames; skip rather than emitting raw lacing headers.
    if flags & 0x06 != 0 {
        return;
    }
    let rel_ts = i16::from_be_bytes([body[0], body[1]]);
    let payload = &body[3..];
    let track = &mut tracks[idx];
    if track.cues.len() >= MAX_CUES_PER_TRACK {
        return;
    }

    let start_ticks = cluster_ts.saturating_add_signed(i64::from(rel_ts));
    let start = ticks_to_duration(start_ticks, scale_ns);
    let dur = duration_ticks
        .map(|ticks| ticks_to_duration(ticks, scale_ns))
        .filter(|d| !d.is_zero())
        .unwrap_or(DEFAULT_CUE_DURATION);

    let raw = String::from_utf8_lossy(payload);
    let text = match track.codec {
        TextCodec::Plain => strip_ass_tags(&raw),
        TextCodec::Ass => {
            let body_text = raw.splitn(9, ',').nth(8).unwrap_or(raw.as_ref());
            strip_ass_tags(body_text)
        }
    };
    if !text.is_empty() {
        track.cues.push(PlainCue {
            start,
            end: start.saturating_add(dur),
            text,
        });
    }
}

fn ticks_to_duration(ticks: u64, scale_ns: u64) -> Duration {
    let nanos = u128::from(ticks).saturating_mul(u128::from(scale_ns));
    let millis = u64::try_from(nanos / 1_000_000).unwrap_or(u64::MAX);
    Duration::from_millis(millis)
}

fn element_end<R: Seek>(reader: &mut R, size: EbmlSize, limit: u64) -> Option<u64> {
    let pos = reader.stream_position().ok()?;
    Some(
        size.known()
            .and_then(|s| pos.checked_add(s))
            .map_or(limit, |end| end.min(limit)),
    )
}

fn skip_element<R: Seek>(reader: &mut R, size: EbmlSize, limit: u64) -> Option<()> {
    let end = element_end(reader, size, limit)?;
    reader.seek(SeekFrom::Start(end)).ok()?;
    Some(())
}

fn read_element_header<R: Read + Seek>(reader: &mut R, limit: u64) -> Option<(u32, EbmlSize)> {
    if reader.stream_position().ok()? >= limit {
        return None;
    }
    let id = read_ebml_id(reader)?;
    let size = read_ebml_size(reader)?;
    Some((id, size))
}

fn read_ebml_id<R: Read>(reader: &mut R) -> Option<u32> {
    let mut first = [0_u8; 1];
    reader.read_exact(&mut first).ok()?;
    let leading = first[0].leading_zeros();
    if leading >= 4 {
        return None;
    }
    let mut id = u32::from(first[0]);
    for _ in 0..leading {
        let mut next = [0_u8; 1];
        reader.read_exact(&mut next).ok()?;
        id = (id << 8) | u32::from(next[0]);
    }
    Some(id)
}

fn read_ebml_size<R: Read>(reader: &mut R) -> Option<EbmlSize> {
    let mut first = [0_u8; 1];
    reader.read_exact(&mut first).ok()?;
    let leading = first[0].leading_zeros();
    if leading >= 8 {
        return None;
    }
    let mask = 0xFF_u8 >> (leading + 1);
    let mut value = u64::from(first[0] & mask);
    let mut all_ones = (first[0] & mask) == mask;
    for _ in 0..leading {
        let mut next = [0_u8; 1];
        reader.read_exact(&mut next).ok()?;
        all_ones &= next[0] == 0xFF;
        value = (value << 8) | u64::from(next[0]);
    }
    Some(if all_ones {
        EbmlSize::Unknown
    } else {
        EbmlSize::Known(value)
    })
}

fn read_vint<R: Read + Seek>(reader: &mut R, limit: u64) -> Option<u64> {
    let pos = reader.stream_position().ok()?;
    if pos >= limit {
        return None;
    }
    let mut first = [0_u8; 1];
    reader.read_exact(&mut first).ok()?;
    let leading = first[0].leading_zeros() as usize;
    if leading >= 8 || pos + (leading as u64) + 1 > limit {
        return None;
    }
    let mask = 0xFF_u8 >> (leading + 1);
    let mut value = u64::from(first[0] & mask);
    for _ in 0..leading {
        let mut next = [0_u8; 1];
        reader.read_exact(&mut next).ok()?;
        value = (value << 8) | u64::from(next[0]);
    }
    Some(value)
}

fn read_uint<R: Read>(reader: &mut R, size: u64) -> Option<u64> {
    if size > 8 {
        return None;
    }
    let mut buf = [0_u8; 8];
    let len = size as usize;
    reader.read_exact(&mut buf[8 - len..]).ok()?;
    Some(u64::from_be_bytes(buf))
}

fn read_string<R: Read>(reader: &mut R, size: u64) -> Option<String> {
    let bytes = read_bytes_bounded(reader, size)?;
    let trimmed = bytes.split(|&b| b == 0).next().unwrap_or(&bytes);
    Some(String::from_utf8_lossy(trimmed).into_owned())
}

fn read_bytes_bounded<R: Read>(reader: &mut R, size: u64) -> Option<Vec<u8>> {
    let len = usize::try_from(size).ok()?;
    if len > MAX_ELEMENT_BYTES {
        return None;
    }
    let mut buf = vec![0_u8; len];
    reader.read_exact(&mut buf).ok()?;
    Some(buf)
}

#[cfg(test)]
mod tests {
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
}

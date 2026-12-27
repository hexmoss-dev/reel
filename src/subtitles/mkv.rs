//! Pure-Rust Matroska/WebM embedded text subtitle extractor (`S_TEXT/UTF8`,
//! `S_TEXT/ASS`, `S_TEXT/SSA`, `S_TEXT/WEBVTT`).

use std::{
    collections::HashMap,
    io::{self, Read, Seek, SeekFrom},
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
/// Caps extracted subtitle text per track to bound memory on large containers.
const MAX_TRACK_TEXT_BYTES: usize = 4 << 20;
/// Caps cumulative extracted subtitle text across all tracks in one container.
const MAX_TOTAL_SUBTITLE_BYTES: usize = 16 << 20;
/// Forward skips up to this size drain through `Read` so `BufReader` keeps its
/// buffered bytes instead of discarding the buffer on `Seek::seek`.
const MAX_SKIP_READ_BYTES: u64 = 16 * 1024;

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
    text_bytes: usize,
}

struct CueCollector<'a> {
    scale_ns: u64,
    tracks: &'a mut [SubTrack],
    track_index: &'a HashMap<u64, usize>,
    total_text_bytes: &'a mut usize,
}

struct TrackedReader<'a, R> {
    inner: &'a mut R,
    pos: Option<u64>,
}

impl<'a, R: Read + Seek> TrackedReader<'a, R> {
    fn new(inner: &'a mut R, initial_pos: u64) -> Self {
        Self {
            inner,
            pos: Some(initial_pos),
        }
    }

    fn pos(&mut self) -> Option<u64> {
        if let Some(pos) = self.pos {
            return Some(pos);
        }
        let pos = self.inner.stream_position().ok()?;
        self.pos = Some(pos);
        Some(pos)
    }

    fn read_exact(&mut self, buf: &mut [u8]) -> io::Result<()> {
        match self.inner.read_exact(buf) {
            Ok(()) => {
                if let Some(pos) = &mut self.pos {
                    *pos = pos.saturating_add(buf.len() as u64);
                }
                Ok(())
            }
            Err(err) => {
                self.pos = None;
                Err(err)
            }
        }
    }

    fn seek_to(&mut self, target: u64) -> Option<()> {
        if self.pos == Some(target) {
            return Some(());
        }
        if let Some(cur) = self.pos
            && target > cur
            && target - cur <= MAX_SKIP_READ_BYTES
        {
            let mut remaining = (target - cur) as usize;
            let mut scratch = [0_u8; 4096];
            while remaining > 0 {
                let chunk = remaining.min(scratch.len());
                self.read_exact(&mut scratch[..chunk]).ok()?;
                remaining -= chunk;
            }
            return Some(());
        }
        if self.inner.seek(SeekFrom::Start(target)).is_ok() {
            self.pos = Some(target);
            Some(())
        } else {
            self.pos = None;
            None
        }
    }
}

pub(super) fn extract_from_reader<R: Read + Seek>(reader: &mut R) -> Option<Vec<LoadedSubtitle>> {
    let file_len = reader.seek(SeekFrom::End(0)).ok()?;
    reader.seek(SeekFrom::Start(0)).ok()?;
    let mut reader = TrackedReader::new(reader, 0);

    let (ebml_id, ebml_size) = read_element_header(&mut reader, file_len)?;
    if ebml_id != ID_EBML {
        return None;
    }
    skip_element(&mut reader, ebml_size, file_len)?;

    let (seg_id, seg_size) = read_element_header(&mut reader, file_len)?;
    if seg_id != ID_SEGMENT {
        return None;
    }
    let seg_end = seg_size
        .known()
        .and_then(|size| reader.pos()?.checked_add(size))
        .map_or(file_len, |end| end.min(file_len));

    let mut scale_ns = DEFAULT_TIMESTAMP_SCALE_NS;
    let mut tracks: Vec<SubTrack> = Vec::new();
    let mut track_index: HashMap<u64, usize> = HashMap::new();
    let mut total_text_bytes = 0_usize;

    while reader.pos().is_some_and(|pos| pos < seg_end) {
        let Some((id, size)) = read_element_header(&mut reader, seg_end) else {
            break;
        };
        let Some(end) = element_end(&mut reader, size, seg_end) else {
            break;
        };
        match id {
            ID_INFO => parse_info(&mut reader, end, &mut scale_ns)?,
            ID_TRACKS => {
                parse_tracks(&mut reader, end, &mut tracks, &mut track_index)?;
                if tracks.is_empty() {
                    return Some(Vec::new());
                }
            }
            ID_CLUSTER if !tracks.is_empty() => {
                if total_text_bytes >= MAX_TOTAL_SUBTITLE_BYTES {
                    break;
                }
                let mut collector = CueCollector {
                    scale_ns,
                    tracks: &mut tracks,
                    track_index: &track_index,
                    total_text_bytes: &mut total_text_bytes,
                };
                parse_cluster(&mut reader, end, size == EbmlSize::Unknown, &mut collector);
            }
            _ => {
                if reader.seek_to(end).is_none() {
                    break;
                }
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

fn parse_info<R: Read + Seek>(
    reader: &mut TrackedReader<'_, R>,
    end: u64,
    scale_ns: &mut u64,
) -> Option<()> {
    while reader.pos()? < end {
        let (id, size) = read_element_header(reader, end)?;
        let child_end = element_end(reader, size, end)?;
        if id == ID_TIMESTAMP_SCALE
            && let Some(val) = read_uint(reader, size.known()?)
            && val > 0
        {
            *scale_ns = val;
        } else {
            reader.seek_to(child_end)?;
        }
    }
    Some(())
}

fn parse_tracks<R: Read + Seek>(
    reader: &mut TrackedReader<'_, R>,
    end: u64,
    tracks: &mut Vec<SubTrack>,
    track_index: &mut HashMap<u64, usize>,
) -> Option<()> {
    while reader.pos()? < end {
        let (id, size) = read_element_header(reader, end)?;
        let child_end = element_end(reader, size, end)?;
        if id == ID_TRACK_ENTRY && tracks.len() < MAX_SUBTITLE_TRACKS {
            if let TrackEntry::Subtitle(track) = parse_track_entry(reader, child_end)? {
                track_index.insert(track.number, tracks.len());
                tracks.push(track);
            }
        } else {
            reader.seek_to(child_end)?;
        }
    }
    Some(())
}

fn parse_track_entry<R: Read + Seek>(
    reader: &mut TrackedReader<'_, R>,
    end: u64,
) -> Option<TrackEntry> {
    let mut number = 0_u64;
    let mut track_type = 0_u64;
    let mut codec_id = String::new();
    let mut language: Option<String> = None;
    let mut language_bcp47: Option<String> = None;
    let mut name: Option<String> = None;
    let mut has_content_encoding = false;

    while reader.pos()? < end {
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
                reader.seek_to(child_end)?;
            }
            _ => {
                reader.seek_to(child_end)?;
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
        text_bytes: 0,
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
    reader: &mut TrackedReader<'_, R>,
    end: u64,
    unknown_size: bool,
    collector: &mut CueCollector<'_>,
) {
    let mut cluster_ts = 0_u64;
    while reader.pos().is_some_and(|pos| pos < end) {
        let Some(elem_start) = reader.pos() else {
            break;
        };
        let Some((id, size)) = read_element_header(reader, end) else {
            break;
        };
        if unknown_size && is_segment_child(id) {
            let _ = reader.seek_to(elem_start);
            break;
        }
        let Some(child_end) = element_end(reader, size, end) else {
            break;
        };
        match id {
            ID_TIMESTAMP => {
                let Some(ts) = size.known().and_then(|s| read_uint(reader, s)) else {
                    break;
                };
                cluster_ts = ts;
            }
            ID_SIMPLE_BLOCK => {
                let Some(matched) = read_matching_block(reader, child_end, collector.track_index)
                else {
                    break;
                };
                if let BlockMatch::Matched(track_num, payload) = matched {
                    record_block_body(track_num, &payload, cluster_ts, None, collector);
                }
            }
            ID_BLOCK_GROUP => {
                parse_block_group(reader, child_end, cluster_ts, collector);
            }
            _ => {
                if reader.seek_to(child_end).is_none() {
                    break;
                }
            }
        }
    }
}

fn parse_block_group<R: Read + Seek>(
    reader: &mut TrackedReader<'_, R>,
    end: u64,
    cluster_ts: u64,
    collector: &mut CueCollector<'_>,
) {
    let mut matched_block: Option<(u64, Vec<u8>)> = None;
    let mut duration_ticks: Option<u64> = None;

    while reader.pos().is_some_and(|pos| pos < end) {
        let Some((id, size)) = read_element_header(reader, end) else {
            break;
        };
        let Some(child_end) = element_end(reader, size, end) else {
            break;
        };
        match id {
            ID_BLOCK => {
                let Some(matched) = read_matching_block(reader, child_end, collector.track_index)
                else {
                    break;
                };
                if let BlockMatch::Matched(track_num, body) = matched {
                    matched_block = Some((track_num, body));
                }
            }
            ID_BLOCK_DURATION => {
                duration_ticks = size.known().and_then(|s| read_uint(reader, s));
            }
            _ => {
                if reader.seek_to(child_end).is_none() {
                    break;
                }
            }
        }
    }
    if let Some((track_num, body)) = matched_block {
        record_block_body(track_num, &body, cluster_ts, duration_ticks, collector);
    }
}

enum BlockMatch {
    Matched(u64, Vec<u8>),
    Skipped,
}

/// Peeks the block's leading track-number VINT and seeks past non-subtitle
/// blocks without reading or allocating video/audio frame payloads.
fn read_matching_block<R: Read + Seek>(
    reader: &mut TrackedReader<'_, R>,
    block_end: u64,
    track_index: &HashMap<u64, usize>,
) -> Option<BlockMatch> {
    let Some(track_num) = read_vint(reader, block_end) else {
        reader.seek_to(block_end)?;
        return Some(BlockMatch::Skipped);
    };
    if !track_index.contains_key(&track_num) {
        reader.seek_to(block_end)?;
        return Some(BlockMatch::Skipped);
    }
    let pos = reader.pos()?;
    let remaining = block_end.saturating_sub(pos);
    let Some(body) = read_bytes_bounded(reader, remaining) else {
        reader.seek_to(block_end)?;
        return Some(BlockMatch::Skipped);
    };
    Some(BlockMatch::Matched(track_num, body))
}

fn record_block_body(
    track_num: u64,
    body: &[u8],
    cluster_ts: u64,
    duration_ticks: Option<u64>,
    collector: &mut CueCollector<'_>,
) {
    let Some(&idx) = collector.track_index.get(&track_num) else {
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
    let track = &mut collector.tracks[idx];
    if track.cues.len() >= MAX_CUES_PER_TRACK
        || track.text_bytes >= MAX_TRACK_TEXT_BYTES
        || *collector.total_text_bytes >= MAX_TOTAL_SUBTITLE_BYTES
    {
        return;
    }

    let start_ticks = cluster_ts.saturating_add_signed(i64::from(rel_ts));
    let start = ticks_to_duration(start_ticks, collector.scale_ns);
    let dur = duration_ticks
        .map(|ticks| ticks_to_duration(ticks, collector.scale_ns))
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
    if !text.is_empty()
        && track.text_bytes.saturating_add(text.len()) <= MAX_TRACK_TEXT_BYTES
        && collector.total_text_bytes.saturating_add(text.len()) <= MAX_TOTAL_SUBTITLE_BYTES
    {
        track.text_bytes += text.len();
        *collector.total_text_bytes += text.len();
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

fn element_end<R: Read + Seek>(
    reader: &mut TrackedReader<'_, R>,
    size: EbmlSize,
    limit: u64,
) -> Option<u64> {
    let pos = reader.pos()?;
    Some(
        size.known()
            .and_then(|s| pos.checked_add(s))
            .map_or(limit, |end| end.min(limit)),
    )
}

fn skip_element<R: Read + Seek>(
    reader: &mut TrackedReader<'_, R>,
    size: EbmlSize,
    limit: u64,
) -> Option<()> {
    let end = element_end(reader, size, limit)?;
    reader.seek_to(end)
}

fn read_element_header<R: Read + Seek>(
    reader: &mut TrackedReader<'_, R>,
    limit: u64,
) -> Option<(u32, EbmlSize)> {
    if reader.pos()? >= limit {
        return None;
    }
    let id = read_ebml_id(reader)?;
    let size = read_ebml_size(reader)?;
    Some((id, size))
}

fn read_ebml_id<R: Read + Seek>(reader: &mut TrackedReader<'_, R>) -> Option<u32> {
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

fn read_ebml_size<R: Read + Seek>(reader: &mut TrackedReader<'_, R>) -> Option<EbmlSize> {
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

fn read_vint<R: Read + Seek>(reader: &mut TrackedReader<'_, R>, limit: u64) -> Option<u64> {
    let pos = reader.pos()?;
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

fn read_uint<R: Read + Seek>(reader: &mut TrackedReader<'_, R>, size: u64) -> Option<u64> {
    if size > 8 {
        return None;
    }
    let mut buf = [0_u8; 8];
    let len = size as usize;
    reader.read_exact(&mut buf[8 - len..]).ok()?;
    Some(u64::from_be_bytes(buf))
}

fn read_string<R: Read + Seek>(reader: &mut TrackedReader<'_, R>, size: u64) -> Option<String> {
    let bytes = read_bytes_bounded(reader, size)?;
    let trimmed = bytes.split(|&b| b == 0).next().unwrap_or(&bytes);
    Some(String::from_utf8_lossy(trimmed).into_owned())
}

fn read_bytes_bounded<R: Read + Seek>(
    reader: &mut TrackedReader<'_, R>,
    size: u64,
) -> Option<Vec<u8>> {
    let len = usize::try_from(size).ok()?;
    if len > MAX_ELEMENT_BYTES {
        return None;
    }
    let mut buf = vec![0_u8; len];
    reader.read_exact(&mut buf).ok()?;
    Some(buf)
}

#[cfg(test)]
mod tests;

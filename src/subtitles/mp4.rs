//! Pure-Rust ISO BMFF / MP4 embedded text subtitle extractor (`tx3g`, `text`, `wvtt`).

use std::{
    io::{Read, Seek, SeekFrom},
    time::Duration,
};

use super::{LoadedSubtitle, PlainCue, cues_to_vtt, format_track_label, strip_ass_tags};

const MAX_BOX_BYTES: usize = 8 << 20;
const MAX_SAMPLE_BYTES: usize = 1 << 20;
const MAX_CUES: usize = 50_000;
/// Valid ISO BMFF `WebVTT` samples nest `payl` directly inside `vttc`; depth 4
/// leaves room for wrappers while preventing stack overflow on crafted input.
const MAX_WVTT_DEPTH: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mp4SubFormat {
    Tx3g,
    Wvtt,
}

#[derive(Default)]
struct SampleTable {
    format: Option<Mp4SubFormat>,
    stts: Vec<(u32, u32)>,
    stsc: Vec<(u32, u32)>,
    sizes: Vec<u32>,
    offsets: Vec<u64>,
}

pub(super) fn extract_from_reader<R: Read + Seek>(reader: &mut R) -> Option<Vec<LoadedSubtitle>> {
    let file_len = reader.seek(SeekFrom::End(0)).ok()?;
    reader.seek(SeekFrom::Start(0)).ok()?;

    let (moov_start, moov_end) = find_box(reader, 0, file_len, *b"moov")?;
    let mut tracks = Vec::new();
    let mut pos = moov_start;

    while pos + 8 <= moov_end {
        let Some((kind, body_start, box_end)) = read_box_header(reader, pos, moov_end) else {
            break;
        };
        if kind == *b"trak"
            && let Some(loaded) = parse_subtitle_trak(reader, body_start, box_end, tracks.len())
        {
            tracks.push(loaded);
        }
        pos = box_end;
    }
    Some(tracks)
}

fn parse_subtitle_trak<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
    index: usize,
) -> Option<LoadedSubtitle> {
    let (mdia_start, mdia_end) = find_box(reader, start, end, *b"mdia")?;
    let (hdlr_start, hdlr_end) = find_box(reader, mdia_start, mdia_end, *b"hdlr")?;
    let (handler, name) = parse_hdlr(reader, hdlr_start, hdlr_end)?;
    if handler != *b"sbtl" && handler != *b"text" {
        return None;
    }
    let (mdhd_start, mdhd_end) = find_box(reader, mdia_start, mdia_end, *b"mdhd")?;
    let (timescale, language) = parse_mdhd(reader, mdhd_start, mdhd_end)?;
    if timescale == 0 {
        return None;
    }

    let (minf_start, minf_end) = find_box(reader, mdia_start, mdia_end, *b"minf")?;
    let (stbl_start, stbl_end) = find_box(reader, minf_start, minf_end, *b"stbl")?;
    let table = parse_stbl(reader, stbl_start, stbl_end);
    let format = table.format?;
    let cues = read_subtitle_samples(reader, &table, timescale, format);
    if cues.is_empty() {
        return None;
    }
    Some(LoadedSubtitle {
        label: format_track_label(name.as_deref(), language.as_deref(), index),
        language,
        content: cues_to_vtt(&cues),
    })
}

fn parse_hdlr<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
) -> Option<([u8; 4], Option<String>)> {
    let data = read_range(reader, start, end)?;
    if data.len() < 24 {
        return None;
    }
    let handler: [u8; 4] = data[8..12].try_into().ok()?;
    let raw_name = data[24..].split(|&b| b == 0).next().unwrap_or(&[]);
    let name = String::from_utf8_lossy(raw_name).trim().to_owned();
    let clean_name =
        (!name.is_empty() && !name.eq_ignore_ascii_case("SubtitleHandler")).then_some(name);
    Some((handler, clean_name))
}

fn parse_mdhd<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
) -> Option<(u32, Option<String>)> {
    let data = read_range(reader, start, end)?;
    let version = *data.first()?;
    let (ts_offset, lang_offset) = if version == 1 { (20, 32) } else { (12, 20) };
    if data.len() < lang_offset + 2 {
        return None;
    }
    let timescale = u32::from_be_bytes(data[ts_offset..ts_offset + 4].try_into().ok()?);
    let packed = u16::from_be_bytes(data[lang_offset..lang_offset + 2].try_into().ok()?);
    let lang = unpack_iso639(packed);
    Some((timescale, lang))
}

fn unpack_iso639(packed: u16) -> Option<String> {
    let chars = [
        ((packed >> 10) & 0x1F) as u8,
        ((packed >> 5) & 0x1F) as u8,
        (packed & 0x1F) as u8,
    ];
    if chars.iter().any(|&c| c == 0 || c > 26) {
        return None;
    }
    let tag: String = chars.iter().map(|&c| (c + 0x60) as char).collect();
    (tag != "und").then_some(tag)
}

fn parse_stbl<R: Read + Seek>(reader: &mut R, start: u64, end: u64) -> SampleTable {
    let mut table = SampleTable::default();
    let mut pos = start;
    while pos + 8 <= end {
        let Some((kind, body_start, box_end)) = read_box_header(reader, pos, end) else {
            break;
        };
        match &kind {
            b"stsd" => table.format = parse_stsd_format(reader, body_start, box_end),
            b"stts" => table.stts = parse_stts(reader, body_start, box_end).unwrap_or_default(),
            b"stsc" => table.stsc = parse_stsc(reader, body_start, box_end).unwrap_or_default(),
            b"stsz" => table.sizes = parse_stsz(reader, body_start, box_end).unwrap_or_default(),
            b"stco" => table.offsets = parse_stco(reader, body_start, box_end).unwrap_or_default(),
            b"co64" => table.offsets = parse_co64(reader, body_start, box_end).unwrap_or_default(),
            _ => {}
        }
        pos = box_end;
    }
    table
}

fn parse_stsd_format<R: Read + Seek>(reader: &mut R, start: u64, end: u64) -> Option<Mp4SubFormat> {
    let data = read_range(reader, start, end)?;
    if data.len() < 16 {
        return None;
    }
    match &data[12..16] {
        b"tx3g" | b"text" => Some(Mp4SubFormat::Tx3g),
        b"wvtt" => Some(Mp4SubFormat::Wvtt),
        _ => None,
    }
}

fn parse_stts<R: Read + Seek>(reader: &mut R, start: u64, end: u64) -> Option<Vec<(u32, u32)>> {
    let data = read_range(reader, start, end)?;
    if data.len() < 8 {
        return None;
    }
    let count = u32::from_be_bytes(data[4..8].try_into().ok()?) as usize;
    let mut out = Vec::with_capacity(count.min(MAX_CUES));
    for idx in 0..count {
        let at = 8 + idx * 8;
        if at + 8 > data.len() {
            break;
        }
        let samples = u32::from_be_bytes(data[at..at + 4].try_into().ok()?);
        let delta = u32::from_be_bytes(data[at + 4..at + 8].try_into().ok()?);
        out.push((samples, delta));
    }
    Some(out)
}

fn parse_stsc<R: Read + Seek>(reader: &mut R, start: u64, end: u64) -> Option<Vec<(u32, u32)>> {
    let data = read_range(reader, start, end)?;
    if data.len() < 8 {
        return None;
    }
    let count = u32::from_be_bytes(data[4..8].try_into().ok()?) as usize;
    let mut out = Vec::with_capacity(count.min(MAX_CUES));
    for idx in 0..count {
        let at = 8 + idx * 12;
        if at + 12 > data.len() {
            break;
        }
        let first_chunk = u32::from_be_bytes(data[at..at + 4].try_into().ok()?);
        let per_chunk = u32::from_be_bytes(data[at + 4..at + 8].try_into().ok()?);
        out.push((first_chunk, per_chunk));
    }
    Some(out)
}

fn parse_stsz<R: Read + Seek>(reader: &mut R, start: u64, end: u64) -> Option<Vec<u32>> {
    let data = read_range(reader, start, end)?;
    if data.len() < 12 {
        return None;
    }
    let uniform = u32::from_be_bytes(data[4..8].try_into().ok()?);
    let count = (u32::from_be_bytes(data[8..12].try_into().ok()?) as usize).min(MAX_CUES);
    if uniform > 0 {
        return Some(vec![uniform; count]);
    }
    let mut out = Vec::with_capacity(count);
    for idx in 0..count {
        let at = 12 + idx * 4;
        if at + 4 > data.len() {
            break;
        }
        out.push(u32::from_be_bytes(data[at..at + 4].try_into().ok()?));
    }
    Some(out)
}

fn parse_stco<R: Read + Seek>(reader: &mut R, start: u64, end: u64) -> Option<Vec<u64>> {
    let data = read_range(reader, start, end)?;
    if data.len() < 8 {
        return None;
    }
    let count = u32::from_be_bytes(data[4..8].try_into().ok()?) as usize;
    let mut out = Vec::with_capacity(count.min(MAX_CUES));
    for idx in 0..count {
        let at = 8 + idx * 4;
        if at + 4 > data.len() {
            break;
        }
        out.push(u64::from(u32::from_be_bytes(
            data[at..at + 4].try_into().ok()?,
        )));
    }
    Some(out)
}

fn parse_co64<R: Read + Seek>(reader: &mut R, start: u64, end: u64) -> Option<Vec<u64>> {
    let data = read_range(reader, start, end)?;
    if data.len() < 8 {
        return None;
    }
    let count = u32::from_be_bytes(data[4..8].try_into().ok()?) as usize;
    let mut out = Vec::with_capacity(count.min(MAX_CUES));
    for idx in 0..count {
        let at = 8 + idx * 8;
        if at + 8 > data.len() {
            break;
        }
        out.push(u64::from_be_bytes(data[at..at + 8].try_into().ok()?));
    }
    Some(out)
}

fn read_subtitle_samples<R: Read + Seek>(
    reader: &mut R,
    table: &SampleTable,
    timescale: u32,
    format: Mp4SubFormat,
) -> Vec<PlainCue> {
    let locations = resolve_sample_offsets(table);
    let timings = expand_timings(&table.stts, locations.len());
    let mut cues = Vec::new();

    for ((offset, size), (start_ticks, dur_ticks)) in locations.into_iter().zip(timings) {
        if cues.len() >= MAX_CUES || size == 0 || (size as usize) > MAX_SAMPLE_BYTES {
            continue;
        }
        let Ok(_) = reader.seek(SeekFrom::Start(offset)) else {
            break;
        };
        let mut payload = vec![0_u8; size as usize];
        if reader.read_exact(&mut payload).is_err() {
            break;
        }
        let text = decode_sample_text(&payload, format);
        if text.is_empty() || dur_ticks == 0 {
            continue;
        }
        let start_ms = u64::try_from(u128::from(start_ticks) * 1000 / u128::from(timescale))
            .unwrap_or(u64::MAX);
        let end_ms = u64::try_from(
            u128::from(start_ticks.saturating_add(dur_ticks)) * 1000 / u128::from(timescale),
        )
        .unwrap_or(u64::MAX);
        cues.push(PlainCue {
            start: Duration::from_millis(start_ms),
            end: Duration::from_millis(end_ms),
            text,
        });
    }
    cues
}

fn resolve_sample_offsets(table: &SampleTable) -> Vec<(u64, u32)> {
    let mut out = Vec::with_capacity(table.sizes.len());
    let mut sample_idx = 0;
    let mut stsc_idx = 0;
    for (chunk_zero, &chunk_offset) in table.offsets.iter().enumerate() {
        let chunk_num = u32::try_from(chunk_zero + 1).unwrap_or(u32::MAX);
        while stsc_idx + 1 < table.stsc.len() && table.stsc[stsc_idx + 1].0 <= chunk_num {
            stsc_idx += 1;
        }
        let per_chunk = table
            .stsc
            .get(stsc_idx)
            .filter(|(first, _)| *first <= chunk_num)
            .map_or(1, |(_, count)| *count) as usize;
        let mut offset = chunk_offset;
        for _ in 0..per_chunk {
            let Some(&size) = table.sizes.get(sample_idx) else {
                return out;
            };
            out.push((offset, size));
            offset = offset.saturating_add(u64::from(size));
            sample_idx += 1;
        }
    }
    out
}

fn expand_timings(stts: &[(u32, u32)], limit: usize) -> Vec<(u64, u64)> {
    let mut out = Vec::with_capacity(limit);
    let mut cursor = 0_u64;
    for &(count, delta) in stts {
        for _ in 0..count {
            if out.len() >= limit {
                return out;
            }
            out.push((cursor, u64::from(delta)));
            cursor = cursor.saturating_add(u64::from(delta));
        }
    }
    out
}

fn decode_sample_text(payload: &[u8], format: Mp4SubFormat) -> String {
    match format {
        Mp4SubFormat::Tx3g => {
            if payload.len() < 2 {
                return String::new();
            }
            let len = u16::from_be_bytes([payload[0], payload[1]]) as usize;
            let text_bytes = payload.get(2..2 + len).unwrap_or_default();
            strip_ass_tags(&String::from_utf8_lossy(text_bytes))
        }
        Mp4SubFormat::Wvtt => extract_wvtt_payload(payload)
            .map(|text| strip_ass_tags(&text))
            .unwrap_or_default(),
    }
}

fn extract_wvtt_payload(payload: &[u8]) -> Option<String> {
    let mut parts = Vec::new();
    collect_wvtt_payloads(payload, 0, &mut parts);
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

fn collect_wvtt_payloads(payload: &[u8], depth: usize, out: &mut Vec<String>) {
    if depth >= MAX_WVTT_DEPTH {
        return;
    }
    let mut pos = 0;
    while pos + 8 <= payload.len() {
        let Ok(size_bytes) = payload[pos..pos + 4].try_into() else {
            break;
        };
        let size = u32::from_be_bytes(size_bytes) as usize;
        if size < 8 || pos + size > payload.len() {
            break;
        }
        let kind = &payload[pos + 4..pos + 8];
        if kind == b"vttc" {
            collect_wvtt_payloads(&payload[pos + 8..pos + size], depth + 1, out);
        } else if kind == b"payl" {
            let text = String::from_utf8_lossy(&payload[pos + 8..pos + size]);
            if !text.is_empty() {
                out.push(text.into_owned());
            }
        }
        pos += size;
    }
}

fn find_box<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
    wanted: [u8; 4],
) -> Option<(u64, u64)> {
    let mut pos = start;
    while pos + 8 <= end {
        let (kind, body_start, box_end) = read_box_header(reader, pos, end)?;
        if kind == wanted {
            return Some((body_start, box_end));
        }
        pos = box_end;
    }
    None
}

fn read_box_header<R: Read + Seek>(
    reader: &mut R,
    pos: u64,
    limit: u64,
) -> Option<([u8; 4], u64, u64)> {
    if pos + 8 > limit {
        return None;
    }
    reader.seek(SeekFrom::Start(pos)).ok()?;
    let mut header = [0_u8; 8];
    reader.read_exact(&mut header).ok()?;
    let size32 = u32::from_be_bytes(header[0..4].try_into().ok()?);
    let kind: [u8; 4] = header[4..8].try_into().ok()?;
    let (body_start, box_end) = if size32 == 1 {
        let mut ext = [0_u8; 8];
        reader.read_exact(&mut ext).ok()?;
        let size64 = u64::from_be_bytes(ext);
        if size64 < 16 {
            return None;
        }
        (pos + 16, pos.checked_add(size64)?.min(limit))
    } else if size32 == 0 {
        (pos + 8, limit)
    } else if size32 >= 8 {
        (pos + 8, pos.checked_add(u64::from(size32))?.min(limit))
    } else {
        return None;
    };
    Some((kind, body_start, box_end))
}

fn read_range<R: Read + Seek>(reader: &mut R, start: u64, end: u64) -> Option<Vec<u8>> {
    let len = usize::try_from(end.checked_sub(start)?).ok()?;
    if len > MAX_BOX_BYTES {
        return None;
    }
    reader.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = vec![0_u8; len];
    reader.read_exact(&mut buf).ok()?;
    Some(buf)
}

#[cfg(test)]
mod tests {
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

    #[test]
    fn extracts_embedded_tx3g_subtitles_from_mp4() {
        let text = b"{\\an8}Hello MP4";
        let mut sample = Vec::new();
        sample.extend_from_slice(&(text.len() as u16).to_be_bytes());
        sample.extend_from_slice(text);

        let ftyp = mp4_box(*b"ftyp", b"isom\0\0\0\0isom");
        let mdat = mp4_box(*b"mdat", &sample);
        let sample_offset = (ftyp.len() + 8) as u32;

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
                (sample.len() as u32).to_be_bytes(),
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

        let packed_uk = ((u16::from(b'u' - 0x60)) << 10)
            | ((u16::from(b'k' - 0x60)) << 5)
            | u16::from(b'r' - 0x60);
        let mut mdhd_body = vec![0_u8; 8];
        mdhd_body.extend_from_slice(&1_000_u32.to_be_bytes());
        mdhd_body.extend_from_slice(&2_000_u32.to_be_bytes());
        mdhd_body.extend_from_slice(&packed_uk.to_be_bytes());
        mdhd_body.extend_from_slice(&0_u16.to_be_bytes());
        let mdhd = full_box(*b"mdhd", &mdhd_body);

        let hdlr = full_box(
            *b"hdlr",
            &[&[0_u8; 4][..], b"sbtl", &[0_u8; 12], b"Ukrainian\0"].concat(),
        );
        let mdia = mp4_box(*b"mdia", &[mdhd, hdlr, minf].concat());
        let trak = mp4_box(*b"trak", &mdia);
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
}

//! How much a source may make the decoder read and keep. Every media here is
//! built in the test, byte by byte, around a few kilobytes of a fixture's audio.

use std::io::{Cursor, Read};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use symphonia::core::common::Limit;

use super::*;

const KIB: usize = 1024;
/// The most that is read without a sample coming out, in these tests.
const LIMIT: usize = 256 * KIB;
/// What Symphonia reads ahead of what it was asked for, at the most
/// (`MediaSourceStream`: a buffer of 64 KiB).
const AHEAD: usize = 64 * KIB;

/// Media in memory that counts what is taken of it: a file on a server that
/// honours ranges, or a stream with no length and no way back.
struct Counted {
    bytes: Cursor<Vec<u8>>,
    seekable: bool,
    taken: Arc<AtomicU64>,
}

impl Read for Counted {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = Read::read(&mut self.bytes, buf)?;
        self.taken.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

impl Media for Counted {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        if !self.seekable {
            return Err(io::ErrorKind::Unsupported.into());
        }
        io::Seek::seek(&mut self.bytes, pos)
    }
    fn is_seekable(&self) -> bool {
        self.seekable
    }
    fn byte_len(&self) -> Option<u64> {
        self.seekable.then(|| self.bytes.get_ref().len() as u64)
    }
}

fn counted(bytes: &[u8], seekable: bool) -> (Box<dyn Media>, Arc<AtomicU64>) {
    let taken = Arc::new(AtomicU64::new(0));
    let media = Counted {
        bytes: Cursor::new(bytes.to_vec()),
        seekable,
        taken: Arc::clone(&taken),
    };
    (Box::new(media), taken)
}

fn open(bytes: &[u8], seekable: bool) -> (Result<Decoder, DecodeError>, Arc<AtomicU64>) {
    let (media, taken) = counted(bytes, seekable);
    let opened = Decoder::open_within(media, &Hint::default(), LIMIT as u64);
    (opened, taken)
}

/// Reads to the end or to an error: the frames that came out, and the error.
fn play(decoder: &mut Decoder) -> (usize, Option<String>) {
    let (mut frames, mut pcm) = (0, Vec::new());
    loop {
        pcm.clear();
        match decoder.read(&mut pcm) {
            Ok(0) => return (frames, None),
            Ok(n) => frames += n,
            Err(e) => return (frames, Some(e.to_string())),
        }
    }
}

// --- the media ------------------------------------------------------------------------

fn fixture(name: &str) -> Vec<u8> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/decode/");
    std::fs::read(format!("{path}{name}")).expect("the fixture")
}

fn join(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn be(n: usize) -> [u8; 4] {
    u32::try_from(n)
        .expect("a length fits 32 bits")
        .to_be_bytes()
}

fn le(n: usize) -> [u8; 4] {
    u32::try_from(n)
        .expect("a length fits 32 bits")
        .to_le_bytes()
}

/// An ID3v2.4 length: 7 bits a byte.
fn syncsafe(n: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| (n >> shift) as u8 & 0x7f)
}

fn id3_frame(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    join(&[name, &syncsafe(body.len()), &[0, 0], body])
}

fn mp3_with(frames: &[u8]) -> Vec<u8> {
    let len = syncsafe(frames.len());
    join(&[b"ID3\x04\0\0", &len, frames, &fixture("mp3-gap44-b.mp3")])
}

/// The fixture's marker and STREAMINFO block (a 4-byte header, 34 bytes), then
/// `blocks` (a type and a body each), then the rest of the fixture.
fn flac_with(blocks: &[(u8, &[u8])]) -> Vec<u8> {
    let flac = fixture("flac-tone44-s16.flac");
    let mut out = flac[..42].to_vec();
    out[4] &= 0x7f;
    for (kind, body) in blocks {
        out.push(*kind);
        out.extend_from_slice(&be(body.len())[1..]);
        out.extend_from_slice(body);
    }
    out.extend_from_slice(&flac[42..]);
    out
}

/// A FLAC picture block's body: a front cover, its type, nothing known of its size.
fn flac_picture(picture: &[u8]) -> Vec<u8> {
    let kind = b"image/jpeg";
    let len = be(picture.len());
    join(&[&be(3), &be(kind.len()), kind, &[0; 20], &len, picture])
}

/// A Vorbis comment list (FLAC, Vorbis and Opus carry the same one).
fn comments(list: &[Vec<u8>]) -> Vec<u8> {
    let mut out = join(&[&le(0), &le(list.len())]);
    for comment in list {
        out.extend_from_slice(&le(comment.len()));
        out.extend_from_slice(comment);
    }
    out
}

/// One second of silence, 16-bit mono at 48 kHz, behind `chunks`.
fn wav_with(chunks: &[u8]) -> Vec<u8> {
    let (rate, len) = (le(48_000), le(96_000));
    let format = join(&[b"\x01\0\x01\0", &rate, &len, b"\x02\0\x10\0"]);
    let head = join(&[b"WAVEfmt ", &le(format.len()), &format, chunks]);
    let body = join(&[&head, b"data", &len, &[0; 96_000]]);
    join(&[b"RIFF", &le(body.len()), &body])
}

/// RFC 3533 section 6's page checksum, as `tests/reference_decodes.rs` has it.
fn ogg_crc(page: &[u8]) -> u32 {
    page.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ (u32::from(*byte) << 24), |crc, _| {
            (crc << 1) ^ if crc >> 31 == 1 { 0x04c1_1db7 } else { 0 }
        })
    })
}

/// An Ogg stream written page by page.
struct Ogg {
    bytes: Vec<u8>,
    serial: u32,
    pages: u32,
}

impl Ogg {
    fn page(&mut self, flags: u8, granule: u64, lacing: &[u8], body: &[u8]) {
        let mut page = b"OggS\0".to_vec();
        page.push(flags);
        page.extend_from_slice(&granule.to_le_bytes());
        page.extend_from_slice(&self.serial.to_le_bytes());
        page.extend_from_slice(&self.pages.to_le_bytes());
        page.extend_from_slice(&[0; 4]);
        page.push(u8::try_from(lacing.len()).expect("255 segments at most"));
        page.extend_from_slice(lacing);
        page.extend_from_slice(body);
        let crc = ogg_crc(&page);
        page[22..26].copy_from_slice(&crc.to_le_bytes());
        self.bytes.extend_from_slice(&page);
        self.pages += 1;
    }

    /// One packet, over as many pages as it needs.
    fn packet(&mut self, granule: u64, packet: &[u8]) {
        let mut lacing = vec![255; packet.len() / 255];
        lacing.push((packet.len() % 255) as u8);
        let (mut at, last) = (0, lacing.len().div_ceil(255) - 1);
        for (i, lacing) in lacing.chunks(255).enumerate() {
            let len: usize = lacing.iter().map(|l| usize::from(*l)).sum();
            // A page on which no packet ends has no granule position.
            let granule = if i == last { granule } else { u64::MAX };
            self.page(u8::from(i > 0), granule, lacing, &packet[at..at + len]);
            at += len;
        }
    }
}

/// The pages of an Ogg fixture: granule position, lacing, body.
fn ogg_pages(file: &[u8]) -> Vec<(u64, Vec<u8>, Vec<u8>)> {
    let (mut pages, mut at) = (Vec::new(), 0);
    while at < file.len() {
        let page = &file[at..];
        let granule = u64::from_le_bytes(page[6..14].try_into().expect("8 bytes"));
        let body = 27 + usize::from(page[26]);
        let lacing = page[27..body].to_vec();
        let len: usize = lacing.iter().map(|l| usize::from(*l)).sum();
        pages.push((granule, lacing, page[body..body + len].to_vec()));
        at += body + len;
    }
    pages
}

/// An Ogg fixture of three pages (the head; the comments, and for Vorbis the
/// setup; the audio) with another comment packet.
fn ogg_with(name: &str, comment_packet: &[u8]) -> Vec<u8> {
    let pages = ogg_pages(&fixture(name));
    let [(_, head_lacing, head), (_, lacing, second), (granule, audio_lacing, audio)] = &pages[..]
    else {
        panic!("{name} has {} pages", pages.len());
    };
    let mut ogg = Ogg {
        bytes: Vec::new(),
        serial: 7,
        pages: 0,
    };
    ogg.page(2, 0, head_lacing, head);
    ogg.packet(0, comment_packet);
    let segments = lacing.iter().take_while(|l| **l == 255).count() + 1;
    let own: usize = lacing[..segments].iter().map(|l| usize::from(*l)).sum();
    if own < second.len() {
        ogg.packet(0, &second[own..]);
    }
    ogg.page(4, *granule, audio_lacing, audio);
    ogg.bytes
}

fn mp4_box(name: &[u8], body: &[u8]) -> Vec<u8> {
    join(&[&be(8 + body.len()), name, body])
}

/// An `ilst` item: the name, and a `data` box with its type (1 text, 13 a JPEG).
fn mp4_item(name: &[u8; 4], kind: usize, value: &[u8]) -> Vec<u8> {
    let data = join(&[&be(kind), &be(0), value]);
    mp4_box(name, &mp4_box(b"data", &data))
}

/// The fixture whose index is last (a longer index moves no audio) with these
/// items for its tags.
fn mp4_with(items: &[u8]) -> Vec<u8> {
    let boxes = |bytes: &[u8]| -> Vec<Vec<u8>> {
        let (mut out, mut at) = (Vec::new(), 0);
        while at < bytes.len() {
            let len = u32::from_be_bytes(bytes[at..at + 4].try_into().expect("4 bytes")) as usize;
            out.push(bytes[at..at + len].to_vec());
            at += len;
        }
        out
    };
    let handler = mp4_box(b"hdlr", &join(&[&[0; 8], b"mdirappl", &[0; 9]]));
    let list = join(&[&[0; 4], &handler, &mp4_box(b"ilst", items)]);
    let tags = mp4_box(b"udta", &mp4_box(b"meta", &list));
    let mut out = Vec::new();
    for top in boxes(&fixture("alac-sweep48-s24-moov-last.m4a")) {
        if &top[4..8] == b"moov" {
            let mut index = boxes(&top[8..]);
            index.retain(|b| &b[4..8] != b"udta");
            index.push(tags.clone());
            out.extend_from_slice(&mp4_box(b"moov", &index.concat()));
        } else {
            out.extend_from_slice(&top);
        }
    }
    out
}

/// A file or stream of every container with `n` small tags in front of its audio.
fn with_small_tags(n: usize) -> Vec<(&'static str, Vec<u8>)> {
    let comment = comments(&vec![b"A=a".to_vec(); n]);
    let vorbis = join(&[b"\x03vorbis", &comment, &[1]]);
    let opus = join(&[b"OpusTags", &comment]);
    let info = join(&[b"INFO", &join(&[b"IART", &le(2), b"a\0"]).repeat(n)]);
    let list = join(&[b"LIST", &le(info.len()), &info]);
    vec![
        ("mp3", mp3_with(&id3_frame(b"TPE1", b"\x03a").repeat(n))),
        ("flac", flac_with(&[(4, &comment)])),
        ("wav", wav_with(&list)),
        ("opus", ogg_with("opus-tone44.opus", &opus)),
        ("vorbis", ogg_with("vorbis-tone44.ogg", &vorbis)),
        ("mp4", mp4_with(&mp4_item(b"\xa9ART", 1, b"a").repeat(n))),
    ]
}

/// The same with a title, a picture of `len` bytes and an artist, in this order.
fn with_a_picture(len: usize) -> Vec<(&'static str, Vec<u8>)> {
    let picture = vec![0x55; len];
    let in_id3 = join(&[b"\x03image/jpeg\0\x03\0", &picture]);
    let id3 = [
        id3_frame(b"TIT2", b"\x03before"),
        id3_frame(b"APIC", &in_id3),
        id3_frame(b"TPE1", b"\x03after"),
    ]
    .concat();
    let in_mp4 = [
        mp4_item(b"\xa9nam", 1, b"before"),
        mp4_item(b"covr", 13, &picture),
        mp4_item(b"\xa9ART", 1, b"after"),
    ]
    .concat();
    // A picture in a comment list is base64 of the FLAC block; this one is not
    // a picture anybody could see, only as long as one.
    let in_comments = comments(&[
        b"TITLE=before".to_vec(),
        join(&[b"METADATA_BLOCK_PICTURE=", &picture]),
        b"ARTIST=after".to_vec(),
    ]);
    let opus = join(&[b"OpusTags", &in_comments]);
    vec![
        ("mp3", mp3_with(&id3)),
        ("flac", flac_with(&[(6, &flac_picture(&picture))])),
        ("opus", ogg_with("opus-tone44.opus", &opus)),
        ("mp4", mp4_with(&in_mp4)),
    ]
}

// --- what is read ----------------------------------------------------------------------

/// An Ogg Opus stream of runs of whole and of damaged packets: `true` is the
/// fixture's 16 packets of 20 ms, `false` 16 KiB that libopus refuses
/// (RFC 6716 section 3.2.3: two equal frames in an odd number of bytes).
fn opus_runs(runs: &[bool]) -> Vec<u8> {
    let pages = ogg_pages(&fixture("opus-tone44.opus"));
    let (_, lacing, audio) = &pages[2];
    let mut damaged = vec![0; 16 * KIB];
    damaged[0] = 0xf9;
    let mut ogg = Ogg {
        bytes: Vec::new(),
        serial: 7,
        pages: 0,
    };
    ogg.page(2, 0, &pages[0].1, &pages[0].2);
    ogg.packet(0, &join(&[b"OpusTags", &comments(&[])]));
    let mut granule = 0;
    for whole in runs {
        granule += if *whole { 16 * 960 } else { 2 * 960 };
        if *whole {
            ogg.page(0, granule, lacing, audio);
        } else {
            ogg.packet(granule, &damaged);
        }
    }
    ogg.bytes
}

/// Frames of one run of whole packets.
const RUN: usize = 16 * 960;
const PRE_SKIP: usize = 312;

#[test]
fn packets_that_give_no_sample_count_together() {
    let runs = [&[true][..], &[false; 40], &[true]].concat();
    let bytes = opus_runs(&runs);
    let first_run = opus_runs(&[true]).len();
    for seekable in [true, false] {
        let (opened, taken) = open(&bytes, seekable);
        let mut decoder = opened.expect("opens");
        let opening = taken.load(Ordering::Relaxed) as usize;
        let (frames, why) = play(&mut decoder);
        assert_eq!(
            why.as_deref(),
            Some("malformed: no audio in 64 MiB of the file"),
            "seekable {seekable}: {frames} frames"
        );
        assert_eq!(frames, RUN - PRE_SKIP, "seekable {seekable}");
        let taken = taken.load(Ordering::Relaxed) as usize;
        assert!(
            taken <= opening + first_run + AHEAD + LIMIT,
            "seekable {seekable}: {taken} bytes were read, {opening} of them to open"
        );
    }
}

#[test]
fn a_sample_starts_the_count_again() {
    // Four gaps of 128 KiB, together twice the limit, each within it.
    let gap = [&[false; 8][..], &[true]].concat();
    let runs = [&[true][..], &gap.repeat(4)].concat();
    let (opened, _) = open(&opus_runs(&runs), false);
    let played = play(&mut opened.expect("opens"));
    assert_eq!(played, (5 * RUN - PRE_SKIP, None));
}

// --- what is kept ----------------------------------------------------------------------

/// What the reader of `bytes` keeps of its tags under `limits`: how many tags,
/// how many bytes of pictures, and what was read to open it.
fn kept(bytes: &[u8], seekable: bool, limits: MetadataOptions) -> Result<[usize; 3], String> {
    let (media, taken) = counted(bytes, seekable);
    let source = Source::new(media, Vec::new(), Allowance::new(u64::MAX));
    let stream = MediaSourceStream::new(Box::new(source), MediaSourceStreamOptions::default());
    let mut reader = symphonia::default::get_probe()
        .probe(&SymHint::new(), stream, FormatOptions::default(), limits)
        .map_err(|e| e.to_string())?;
    let read = taken.load(Ordering::Relaxed) as usize;
    let (mut tags, mut pictures) = (0, 0);
    let mut log = reader.metadata();
    loop {
        if let Some(revision) = log.current() {
            let tracks = revision.per_track.iter().map(|t| &t.metadata);
            for held in std::iter::once(&revision.media).chain(tracks) {
                tags += held.tags.len();
                pictures += held.visuals.iter().map(|v| v.data.len()).sum::<usize>();
            }
        }
        if log.is_latest() || log.pop().is_none() {
            return Ok([tags, pictures, read]);
        }
    }
}

#[test]
fn what_the_limits_leave() {
    let limits = |tag, visual| {
        MetadataOptions::default()
            .limit_tag_bytes(tag)
            .limit_visual_bytes(visual)
    };
    let none = limits(Limit::Maximum(0), Limit::Maximum(0));
    let some = limits(Limit::Maximum(4096), Limit::Maximum(4096));
    let mut table = String::from("container media: tags, bytes of pictures, bytes read\n");
    let small = with_small_tags(5000).into_iter().map(|m| ("small tags", m));
    let large = with_a_picture(300 * KIB)
        .into_iter()
        .map(|m| ("a picture", m));
    for (what, (name, bytes)) in small.chain(large) {
        for seekable in [true, false] {
            let row = [MetadataOptions::default(), some, none]
                .map(|limits| kept(&bytes, seekable, limits));
            table += &format!(
                "{name}, {what}, {} bytes, seekable {seekable}: default {:?}, 4096 {:?}, 0 {:?}\n",
                bytes.len(),
                row[0],
                row[1],
                row[2]
            );
        }
    }
    panic!("{table}");
}

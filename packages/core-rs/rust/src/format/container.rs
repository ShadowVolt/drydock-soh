// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The .SoH file around a design (format/container.ts; AuDesign::LoadFromDataStream, OpenShoresMain@063e763
//! src/lib/data/designs/audesign.cpp:537-591): a file type byte, a file version byte, then a QByteArray encrypted with
//! AuCrypt, which holds a QByteArray of the packed design. Version 2 (SOH_FILE_VER) compresses that with qCompress (a
//! u32 big-endian length, then a zlib stream); version 1 (SOH_FILE_VER_UNCOMPRESSED) does not.
//!
//! **Compressed in chunks.** The payload is cut in places the caller gives (design.rs cuts between parts, by a rule
//! that looks at one part at a time), each chunk is deflated on its own, and the chunks are joined into one zlib
//! stream with one checksum, as pigz does. Any inflater reads it. A chunk's bytes depend on the chunk alone, so an edit
//! leaves the others as they were, and they can be made side by side.
//!
//! **No length in a file is believed before its bytes are there.** What a payload takes in memory grows with what has
//! been inflated (`inflate`), so a file with a wrong length, or a small one that inflates to a gigabyte, is refused in
//! words and leaves the instance as it was, or nearly.
//!
//! DEFLATE is zlib-rs's, at level 6 as qCompress has it. Its bytes are neither the
//! game's (zlib 1.3.2) nor fflate's; the payload inside is the same.

use crate::boundary;
use crate::format::binary::{Reader, Writer};
use crate::format::errors::{room, too_large, SohError};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hasher};
use std::sync::Arc;
use zlib_rs::adler32::{adler32 as adler32_from, adler32_combine};
use zlib_rs::{Deflate, DeflateFlush, Inflate, InflateFlush, Status};

/// SOH_FILE_TYPE (OpenShoresMain@063e763 src/lib/util/aufilever.h:70).
pub const SOH_FILE_TYPE: u8 = 0x24;

/// The file version: 1 stores the packed design as it is, 2 compresses it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileVersion {
    Plain = 1,
    Compressed = 2,
}

const LEVEL: i32 = 6;
const WINDOW_BITS: u8 = 15;
/// The most a byte of deflate can give: 258 bytes for two bits.
const MOST_A_BYTE: usize = 1032;
/// The most room a payload gets on its stated length alone. Nearly every design fits in it. (Less in cargo's tests, whose
/// build is slow; the module's own are packages/core-rs/test/hostile.test.ts.)
const FIRST: usize = if cfg!(test) { 1 << 20 } else { 32 << 20 };
/// A stream that has given more than this many bytes for each of its own is looked through before it gets more room.
/// The full-size designs give 15 to 21, community designs 4 to 6.
const STRANGE: usize = 32;

/// AuCrypt::Crypt (OpenShoresMain@063e763 src/lib/util/aucrypt.cpp:20-33) with the key (fileType << 8) | fileVersion:
/// each byte is XORed with a running byte that starts at bits 8-11 of the key and grows by its low 4 bits (wrapping at
/// 256) for each byte. It is its own inverse. The running byte comes round every 256 bytes, so those are made once.
pub fn crypt(data: &mut [u8], version: FileVersion) {
    let key = (u16::from(SOH_FILE_TYPE) << 8) | version as u16;
    let (seed, step) = ((key >> 8) as u8 & 0x0f, key as u8 & 0x0f);
    let mask: [u8; 256] = std::array::from_fn(|i| seed.wrapping_add((i as u8).wrapping_mul(step)));
    for run in data.chunks_mut(256) {
        run.iter_mut().zip(&mask).for_each(|(b, m)| *b ^= m);
    }
}

/// zlib Adler-32 of data.
pub fn adler32(data: &[u8]) -> u32 {
    adler32_from(1, data)
}

/// A file's payload and version. A refusal says what is wrong, in the TypeScript core's words.
pub fn unpack_file(blob: &[u8]) -> Result<(Vec<u8>, FileVersion), SohError> {
    unpack_file_with(blob, &|_| Ok(()))
}

/// Says why a payload that starts with these bytes can't be read, whatever follows them.
pub type StartCheck<'a> = &'a dyn Fn(&[u8]) -> Result<(), SohError>;

/// unpack_file, with a check for the start of a payload that is large for its file: a refusal of it ends the reading
/// before the rest takes any memory.
pub fn unpack_file_with(blob: &[u8], start: StartCheck) -> Result<(Vec<u8>, FileVersion), SohError> {
    if blob.len() < 6 {
        return Err(SohError::new("file too short"));
    }
    if blob[0] != SOH_FILE_TYPE {
        return Err(SohError::new(format!("not a .SoH blueprint (file type 0x{:02x})", blob[0])));
    }
    let version = match blob[1] {
        1 => FileVersion::Plain,
        2 => FileVersion::Compressed,
        v => return Err(SohError::new(format!("unsupported file version {v}"))),
    };
    let mut outer = Reader { data: blob, pos: 2 };
    let inner = outer.held_byte_array()?;
    room(inner.len(), 0)?;
    let mut inner = inner.to_vec();
    crypt(&mut inner, version);
    let stored = Reader::new(&inner).held_byte_array()?;
    match version {
        FileVersion::Plain => {
            room(stored.len(), 0)?;
            Ok((stored.to_vec(), version))
        }
        FileVersion::Compressed => Ok((uncompress(stored, start)?, version)),
    }
}

/// How long a file's payload says it is, for reserving memory before it is read: no more than its bytes could give,
/// whatever a damaged file states. 0 for what is no such file, and for one that says more than FIRST, which gets its room
/// as it is inflated.
pub fn expected_len(blob: &[u8]) -> usize {
    // The two byte arrays' lengths, then qCompress's.
    let Some(mut b) = blob.get(2..).and_then(|b| b.first_chunk::<12>()).copied() else { return 0 };
    match blob[1] {
        1 => blob.len(),
        2 => {
            crypt(&mut b[4..], FileVersion::Compressed);
            let n = (u32::from_be_bytes([b[8], b[9], b[10], b[11]]) as usize).min(blob.len().saturating_mul(MOST_A_BYTE));
            if n > FIRST { 0 } else { n }
        }
        _ => 0,
    }
}

/// The greatest stated length the client's qUncompress takes (Qt 5.15.19, asked of its Qt5Core.dll on 2026-12-21).
const MOST_STATED: u32 = 0x7fff_ffe6;

/// A qCompress'd byte array's content: a u32 length, then a zlib stream. As the game reads one (AuUncompress,
/// OpenShoresMain@063e763 src/lib/util/hashpack.h:13-26, which is Qt's qUncompress): the stated length is a hint, and one
/// that is wrong changes nothing up to MOST_STATED; bytes after the stream's checksum are left; a wrong checksum, or none,
/// is refused. (The TypeScript core refuses a wrong length and any bytes after the stream, though the game opens both.)
/// Beyond the game's rule, content that doesn't fit in this module's memory is refused.
fn uncompress(bytes: &[u8], start: StartCheck) -> Result<Vec<u8>, SohError> {
    let mut r = Reader::new(bytes);
    let expected = r.u32()?;
    let stream = r.bytes(bytes.len() - 4)?;
    if stream.len() < 6 {
        return Err(SohError::new("corrupt compressed data: stream too short"));
    }
    // The zlib header: deflate, a window of 32 KB at most, no dictionary, and its check bits.
    let head = u16::from_be_bytes([stream[0], stream[1]]);
    if stream[0] & 15 != 8 || stream[0] >> 4 > 7 || !head.is_multiple_of(31) || stream[1] & 0x20 != 0 {
        return Err(corrupt());
    }
    if expected > MOST_STATED {
        return Err(SohError::new(format!("corrupt compressed data: the stated length {expected} is more than the game takes")));
    }
    let body = &stream[2..];
    let (payload, used) = inflate(body, expected as usize, start)?;
    check_sum(&body[used..], adler32(&payload))?;
    Ok(payload)
}

#[cold]
fn corrupt() -> SohError {
    SohError::new("corrupt compressed data")
}

/// Refuses a stream whose checksum, the four bytes after its deflated ones, is cut off or not the content's.
fn check_sum(after: &[u8], actual: u32) -> Result<(), SohError> {
    let stored = after.first_chunk::<4>().map(|b| u32::from_be_bytes(*b)).ok_or_else(corrupt)?;
    if stored != actual {
        return Err(SohError::new(format!("corrupt compressed data: Adler-32 checksum mismatch (stored 0x{stored:x}, computed 0x{actual:x})")));
    }
    Ok(())
}

/// Inflates on into `out` from `to` on. Gives where the content ends now, and whether that is its end; a stream that is
/// broken, or that ends before its content does, is refused.
fn inflate_into(z: &mut Inflate, body: &[u8], out: &mut [u8], mut to: usize) -> Result<(usize, bool), SohError> {
    while to < out.len() {
        let (read, made) = (z.total_in(), z.total_out());
        let status = z.decompress(&body[read as usize..], &mut out[to..], InflateFlush::NoFlush).map_err(|_| corrupt())?;
        to += (z.total_out() - made) as usize;
        if status == Status::StreamEnd {
            return Ok((to, true));
        }
        if z.total_in() == read && z.total_out() == made {
            return Err(corrupt());
        }
    }
    Ok((to, false))
}

/// A raw deflate stream's content and how many bytes of `body` it took.
///
/// `expected` is a hint of the length, which a file may have wrong, so it is followed no further than FIRST at the start
/// and four times what is there after that. A stream that by then gives far more than designs do (STRANGE) may be a small
/// file made to fill the memory. It is first inflated to its end with nothing kept, so one that is broken or too long
/// is refused before it takes more, and before each step its content so far must be a design's (`start`).
fn inflate(body: &[u8], expected: usize, start: StartCheck) -> Result<(Vec<u8>, usize), SohError> {
    let expected = expected.min(body.len().saturating_mul(MOST_A_BYTE));
    let mut z = Inflate::new(false, WINDOW_BITS);
    let mut out = Vec::new();
    let mut to = 0;
    let mut size = expected.clamp(1, FIRST);
    let mut whole = None;
    loop {
        // The rest of a design takes about as much as its payload, so a payload may have half of what is left.
        if size - to > boundary::room_left() / 2 || out.try_reserve_exact(size - to).is_err() {
            return Err(too_large());
        }
        out.resize(size, 0);
        let (made, end) = inflate_into(&mut z, body, &mut out, to)?;
        if end {
            out.truncate(made);
            return Ok((out, z.total_in() as usize));
        }
        to = made;
        if to >= FIRST && to as u64 / STRANGE as u64 > z.total_in() {
            if whole.is_none() {
                whole = Some(measure(body, to + boundary::room_left() / 2)?);
            }
            start(&out)?;
        }
        let hint = whole.unwrap_or(expected);
        // Past a hint that was too small, twice as much each time.
        size = if hint > to { hint.min(to.saturating_mul(4)) } else { to.saturating_mul(2).max(64 << 10) };
        if to >= FIRST && whole.is_none() {
            // The rest of the payload and the design read from it, in one growth of the memory.
            boundary::reserve(size - to + size);
        }
    }
}

/// The whole of a raw deflate stream (companion/block.rs). `expected` is a hint, as `inflate` takes it.
pub(crate) fn inflate_whole(body: &[u8], expected: usize) -> Result<Vec<u8>, SohError> {
    inflate(body, expected, &|_| Ok(())).map(|(out, _)| out)
}

/// How long a stream's content is, with its checksum checked and nothing of it kept; refused from `most` bytes on.
fn measure(body: &[u8], most: usize) -> Result<usize, SohError> {
    let mut z = Inflate::new(false, WINDOW_BITS);
    let mut scratch = vec![0; 256 << 10];
    let mut sum = 1;
    loop {
        let (made, end) = inflate_into(&mut z, body, &mut scratch, 0)?;
        sum = adler32_from(sum, &scratch[..made]);
        let whole = usize::try_from(z.total_out()).unwrap_or(usize::MAX);
        if whole >= most {
            return Err(too_large());
        }
        if end {
            check_sum(&body[z.total_in() as usize..], sum)?;
            return Ok(whole);
        }
    }
}

/// One chunk of a payload, deflated on its own.
pub struct Chunk {
    pub bytes: Vec<u8>,
    /// The Adler-32 of its content, and the content's length.
    pub adler: u32,
    pub len: usize,
}

/// Deflates a chunk. All but the last end in an empty stored block, on a byte boundary, so the next can follow.
pub fn deflate_chunk(data: &[u8], last: bool) -> Chunk {
    deflate_with(&mut Deflate::new(LEVEL, false, WINDOW_BITS), &mut vec![0; 64 << 10], data, last)
}

fn deflate_with(z: &mut Deflate, scratch: &mut [u8], data: &[u8], last: bool) -> Chunk {
    z.reset();
    let mut bytes = Vec::with_capacity(data.len() / 2 + 64);
    let flush = if last { DeflateFlush::Finish } else { DeflateFlush::SyncFlush };
    loop {
        let (from, to) = (z.total_in() as usize, z.total_out());
        // A fresh stream with room to write into can't fail: an error here is a bug.
        let status = z.compress(&data[from..], scratch, flush);
        assert!(status.is_ok(), "deflate failed: {status:?}");
        let made = (z.total_out() - to) as usize;
        bytes.extend_from_slice(&scratch[..made]);
        // With room left over, everything is out.
        if made < scratch.len() {
            return Chunk { bytes, adler: adler32(data), len: data.len() };
        }
    }
}

/// Chunks as one zlib stream: its header (level 6, a window of 32 KB), the chunks, and the checksum of it all.
pub fn join_chunks<'a>(chunks: impl IntoIterator<Item = &'a Chunk>, out: &mut Vec<u8>) {
    out.extend_from_slice(&[0x78, 0x9c]);
    let mut adler = 1;
    for c in chunks {
        out.extend_from_slice(&c.bytes);
        adler = adler32_combine(adler, c.adler, c.len as u64);
    }
    out.extend_from_slice(&adler.to_be_bytes());
}

/// The chunks of the last file made of a design, for the next: an edit leaves most of them as they were, and to compress
/// is nearly all a save's work. A chunk is known by its content's length, checksum and a 64-bit hash. That hash is what
/// tells two contents apart: the file's own checksum is made of the chunks' and would not show a mix-up.
///
/// The chunks a file lacks could be made side by side, by threads: they are found before any is compressed
/// (`pack_file_kept`), and none depends on another.
#[derive(Default)]
pub struct KeptChunks(HashMap<ChunkKey, Arc<Chunk>>);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ChunkKey {
    len: usize,
    adler: u32,
    hash: u64,
    /// The last chunk ends the stream.
    last: bool,
}

/// The most compressed bytes kept.
const MOST_KEPT: usize = 48 << 20;

impl ChunkKey {
    fn of(data: &[u8], last: bool) -> ChunkKey {
        let mut h = DefaultHasher::new();
        h.write(data);
        ChunkKey { len: data.len(), adler: adler32(data), hash: h.finish(), last }
    }
}

impl KeptChunks {
    pub fn clear(&mut self) {
        self.0 = HashMap::new();
    }

    /// Keeps these in the place of those there were, as many from the first on as fit.
    fn keep(&mut self, chunks: impl Iterator<Item = (ChunkKey, Arc<Chunk>)>) {
        let mut bytes = 0;
        self.0 = chunks
            .take_while(|(_, c)| {
                bytes += c.bytes.len();
                bytes <= MOST_KEPT
            })
            .collect();
    }
}

/// `pack_file_cut`, with the chunks that `kept` has taken from there, and this file's left in it.
pub fn pack_file_kept(payload: &[u8], cuts: &[usize], version: FileVersion, kept: &mut KeptChunks) -> Vec<u8> {
    if version != FileVersion::Compressed {
        return pack_file_cut(payload, cuts, version);
    }
    let keyed: Vec<(ChunkKey, &[u8])> = pieces(payload, cuts).map(|(data, last)| (ChunkKey::of(data, last), data)).collect();
    let mut z = None;
    let mut chunks: Vec<(ChunkKey, Arc<Chunk>)> = Vec::with_capacity(keyed.len());
    for (key, data) in keyed {
        let chunk = kept.0.get(&key).cloned().unwrap_or_else(|| {
            let (z, scratch) = z.get_or_insert_with(|| (Deflate::new(LEVEL, false, WINDOW_BITS), vec![0; 64 << 10]));
            Arc::new(deflate_with(z, scratch, data, key.last))
        });
        chunks.push((key, chunk));
    }
    let file = file_of(payload, &chunks.iter().map(|(_, c)| &**c).collect::<Vec<_>>(), version);
    kept.keep(chunks.into_iter());
    file
}

/// A payload cut at `cuts`, each piece with whether it is the last.
fn pieces<'a>(payload: &'a [u8], cuts: &'a [usize]) -> impl Iterator<Item = (&'a [u8], bool)> {
    let mut from = 0;
    cuts.iter().copied().chain([payload.len()]).filter_map(move |to| {
        let piece = (to > from).then(|| (&payload[from..to], to == payload.len()))?;
        from = to;
        Some(piece)
    })
}

/// A file of a payload, compressed in one piece.
pub fn pack_file(payload: &[u8], version: FileVersion) -> Vec<u8> {
    pack_file_cut(payload, &[], version)
}

/// A file of a payload, compressed in chunks that end at `cuts` (ascending offsets inside the payload).
pub fn pack_file_cut(payload: &[u8], cuts: &[usize], version: FileVersion) -> Vec<u8> {
    let mut chunks = Vec::new();
    if version == FileVersion::Compressed && !payload.is_empty() {
        let mut z = Deflate::new(LEVEL, false, WINDOW_BITS);
        let mut scratch = vec![0; 64 << 10];
        chunks.extend(pieces(payload, cuts).map(|(data, last)| deflate_with(&mut z, &mut scratch, data, last)));
    }
    file_of(payload, &chunks.iter().collect::<Vec<_>>(), version)
}

/// The file of a payload and its chunks (none for a file that isn't compressed).
fn file_of(payload: &[u8], chunks: &[&Chunk], version: FileVersion) -> Vec<u8> {
    // The packed design: as it is, or its length and the stream. qCompress gives the four bytes of the length alone for
    // no content.
    let inner = match version {
        FileVersion::Plain => payload.len(),
        FileVersion::Compressed if payload.is_empty() => 4,
        FileVersion::Compressed => 4 + 6 + chunks.iter().map(|c| c.bytes.len()).sum::<usize>(),
    };
    let mut w = Writer::with_capacity(10 + inner);
    w.u8(SOH_FILE_TYPE);
    w.u8(version as u8);
    w.u32(inner as u32 + 4);
    w.u32(inner as u32);
    match version {
        FileVersion::Plain => w.raw(payload),
        FileVersion::Compressed => {
            w.u32(payload.len() as u32);
            if !payload.is_empty() {
                join_chunks(chunks.iter().copied(), &mut w.buf);
            }
        }
    }
    debug_assert_eq!(w.len(), 10 + inner);
    crypt(&mut w.buf[6..], version);
    w.buf
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(n: usize) -> Vec<u8> {
        (0..n).map(|i| ((i * i / 7) % 61) as u8 ^ (i / 900) as u8).collect()
    }
    fn said<T>(r: Result<T, SohError>) -> String {
        r.err().map_or("it read".to_owned(), |e| e.message)
    }
    /// A version 2 file holding these bytes where qCompress's go.
    fn around(compressed: &[u8]) -> Vec<u8> {
        let mut w = Writer::new();
        w.raw(&[SOH_FILE_TYPE, 2]);
        w.u32(compressed.len() as u32 + 4);
        w.u32(compressed.len() as u32);
        w.raw(compressed);
        crypt(&mut w.buf[6..], FileVersion::Compressed);
        w.buf
    }
    /// What `around` was given.
    fn within(file: &[u8]) -> Vec<u8> {
        let mut b = file[6..].to_vec();
        crypt(&mut b, FileVersion::Compressed);
        b[4..].to_vec()
    }

    #[test]
    fn the_running_byte_starts_at_4_and_grows_by_the_version() {
        for (v, step) in [(FileVersion::Plain, 1u8), (FileVersion::Compressed, 2)] {
            let mut b = vec![0u8; 700];
            crypt(&mut b, v);
            assert!(b.iter().enumerate().all(|(i, &x)| x == 4u8.wrapping_add((i as u8).wrapping_mul(step))));
            crypt(&mut b, v);
            assert!(b.iter().all(|&x| x == 0));
        }
    }

    #[test]
    fn a_file_reads_back_in_both_versions_however_it_was_cut() {
        for n in [1, 2, 1000, 300_000] {
            let p = text(n);
            for v in [FileVersion::Plain, FileVersion::Compressed] {
                assert_eq!(unpack_file(&pack_file(&p, v)), Ok((p.clone(), v)));
            }
            for cuts in [vec![0], vec![n / 2], vec![1, 1, n / 3, n / 2, n], (0..n).step_by(n / 5 + 1).collect()] {
                assert_eq!(unpack_file(&pack_file_cut(&p, &cuts, FileVersion::Compressed)), Ok((p.clone(), FileVersion::Compressed)), "{n} cut at {cuts:?}");
            }
        }
        assert_eq!(unpack_file(&pack_file(&[], FileVersion::Plain)), Ok((vec![], FileVersion::Plain)));
    }

    #[test]
    fn a_file_says_how_long_its_payload_is_and_a_damaged_one_no_more_than_it_can_be() {
        let mut f = pack_file(&text(5000), FileVersion::Compressed);
        assert_eq!(expected_len(&f), 5000);
        f[10] ^= 0xff;
        assert_eq!(expected_len(&f), 0);
        let mut f = pack_file(&text(50), FileVersion::Compressed);
        f[10] ^= 0xff;
        assert_eq!(expected_len(&f), f.len() * MOST_A_BYTE);
        assert_eq!(expected_len(&pack_file(&text(50), FileVersion::Plain)), 60);
        assert_eq!((expected_len(&[]), expected_len(&[0x24, 2, 0, 0]), expected_len(&[0x24, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])), (0, 0, 0));
    }

    #[test]
    fn no_content_is_the_four_bytes_of_its_length() {
        let f = pack_file(&[], FileVersion::Compressed);
        assert_eq!(within(&f), [0; 4]);
        assert_eq!(said(unpack_file(&f)), "corrupt compressed data: stream too short");
    }

    #[test]
    fn a_change_in_one_chunk_leaves_the_others_bytes() {
        let (p, cuts) = (text(400_000), [100_000, 200_000, 300_000]);
        let mut q = p.clone();
        q[150_000] ^= 0x55;
        let bytes = |p: &[u8]| -> Vec<Vec<u8>> { [0..100_000, 100_000..200_000, 200_000..300_000, 300_000..400_000].map(|r| deflate_chunk(&p[r.clone()], r.end == p.len()).bytes).into() };
        let (a, b) = (bytes(&p), bytes(&q));
        assert_eq!((0..4).map(|i| a[i] == b[i]).collect::<Vec<_>>(), [true, false, true, true]);
        // And the file is those chunks, joined.
        let z = within(&pack_file_cut(&p, &cuts, FileVersion::Compressed));
        assert_eq!(z[4..6], [0x78, 0x9c]);
        assert_eq!(z[6..z.len() - 4], a.concat());
        assert_eq!(z[z.len() - 4..], adler32(&p).to_be_bytes());
    }

    #[test]
    fn a_file_that_is_none_of_ours_is_refused_in_words() {
        let good = pack_file(&text(1000), FileVersion::Compressed);
        assert_eq!(said(unpack_file(&good[..5])), "file too short");
        assert_eq!(said(unpack_file(&[5, 2, 0, 0, 0, 0])), "not a .SoH blueprint (file type 0x05)");
        assert_eq!(said(unpack_file(&[0x24, 3, 0, 0, 0, 0])), "unsupported file version 3");
        assert_eq!(said(unpack_file(&good[..good.len() - 1])), "the data ends early, at offset 6");
        assert_eq!(said(unpack_file(&around(&[1, 2]))), "the data ends early, at offset 0");
        assert_eq!(said(unpack_file(&around(&[0, 0, 0, 1, 0x78, 0x9c, 3, 0, 0]))), "corrupt compressed data: stream too short");
    }

    #[test]
    fn broken_compressed_data_is_refused() {
        let p = text(5000);
        let z = within(&pack_file(&p, FileVersion::Compressed));
        let with = |at: usize, x: u8| {
            let mut b = z.clone();
            b[at] ^= x;
            said(unpack_file(&around(&b)))
        };
        // The header: its method, its window, its check bits, a dictionary.
        for (at, x) in [(4, 1), (4, 0x80), (5, 1)] {
            assert_eq!(with(at, x), "corrupt compressed data");
        }
        let mut dict = z.clone();
        dict[5] = (0..=255u8).find(|x| x & 0x20 != 0 && (0x7800 + u16::from(*x)).is_multiple_of(31)).unwrap();
        assert_eq!(said(unpack_file(&around(&dict))), "corrupt compressed data");
        let end = z.len();
        let sum = adler32(&p);
        assert_eq!(with(end - 1, 1), format!("corrupt compressed data: Adler-32 checksum mismatch (stored 0x{:x}, computed 0x{sum:x})", sum ^ 1));
        assert_eq!(with(0, 0xff), format!("corrupt compressed data: the stated length {} is more than the game takes", 0xff00_1388u32));
        assert_eq!(said(unpack_file(&around(&z[..end / 2]))), "corrupt compressed data");
    }

    /// What the client's own qUncompress does with each of these (unit 1A's probe of its Qt5Core.dll).
    #[test]
    fn a_wrong_length_or_bytes_after_the_stream_open_as_in_the_game() {
        let p = text(5000);
        let z = within(&pack_file(&p, FileVersion::Compressed));
        let read = |length: u32, rest: &[u8], after: &[u8]| unpack_file(&around(&[&length.to_be_bytes()[..], rest, after].concat())).map(|(b, _)| b == p).map_err(|e| e.message);
        for length in [0, 1, 4993, 5000, 5100, 0x4000_0000, 0x7fff_ffe6] {
            assert_eq!(read(length, &z[4..], &[]), Ok(true), "{length:x}");
        }
        for length in [0x7fff_ffe7, 0x8000_0000, u32::MAX] {
            assert_eq!(read(length, &z[4..], &[]), Err(format!("corrupt compressed data: the stated length {length} is more than the game takes")));
        }
        assert_eq!(read(5000, &z[4..], b"junk1234"), Ok(true));
        assert_eq!(read(1, &z[4..], &[0]), Ok(true));
        // The checksum cut off, in part or whole.
        for n in 1..=4 {
            assert_eq!(read(5000, &z[4..z.len() - n], &[]), Err("corrupt compressed data".to_owned()), "{n} bytes short");
        }
    }

    #[test]
    fn a_payload_past_the_first_room_is_whole_whatever_its_stated_length() {
        // One that gives about as much a byte as designs do, over three of the steps.
        let mut s = 1u32;
        let p: Vec<u8> = (0..FIRST * 5 / 2).map(|i| if i % 16 == 0 { s = s.wrapping_mul(0x915f_77f5).wrapping_add(1); (s >> 24) as u8 } else { 7 }).collect();
        let z = within(&pack_file(&p, FileVersion::Compressed));
        assert!(p.len() / z.len() < STRANGE);
        for length in [p.len() as u32, 1, FIRST as u32, FIRST as u32 + 1, MOST_STATED] {
            let f = around(&[&length.to_be_bytes()[..], &z[4..]].concat());
            let (got, _) = unpack_file_with(&f, &|_| panic!("it is no strange stream")).unwrap();
            assert!(got == p, "{length}");
        }
    }

    #[test]
    fn a_small_stream_that_gives_a_great_deal_is_looked_through_before_it_takes_more() {
        use std::cell::Cell;
        let mut p = vec![0; FIRST * 5];
        p[FIRST * 5 - 1] = 9;
        let z = within(&pack_file(&p, FileVersion::Compressed));
        let asked = Cell::new(vec![]);
        let read = |length: u32, z: &[u8], ok: bool| {
            asked.set(vec![]);
            let r = unpack_file_with(&around(&[&length.to_be_bytes()[..], &z[4..]].concat()), &|start| {
                let mut a = asked.take();
                a.push(start.len() / FIRST);
                asked.set(a);
                if ok { Ok(()) } else { Err(SohError::new("no design")) }
            });
            (r.map(|(b, _)| b == p).map_err(|e| e.message), asked.take())
        };
        // Whole, it opens as in the game, its start looked at before each step.
        for length in [p.len() as u32, MOST_STATED, FIRST as u32] {
            assert_eq!(read(length, &z, true), (Ok(true), vec![1, 4]), "{length}");
        }
        // One whose start is no design's is refused at the first step.
        assert_eq!(read(p.len() as u32, &z, false), (Err("no design".to_owned()), vec![1]));
        // One that is broken at its end, before its start is looked at.
        let mut bad = z.clone();
        let end = bad.len();
        bad[end - 1] ^= 1;
        let (r, asked) = read(p.len() as u32, &bad, true);
        assert!(r.is_err_and(|e| e.contains("checksum mismatch")) && asked.is_empty());
        let (r, asked) = read(p.len() as u32, &z[..end - 9], true);
        assert_eq!((r, asked), (Err("corrupt compressed data".to_owned()), vec![]));
        // One longer than may be: refused once it is known to be.
        assert_eq!(measure(&z[6..], p.len()).map_err(|e| e.message), Err("this file needs more memory than Drydock can give it".to_owned()));
        assert_eq!(measure(&z[6..], p.len() + 1), Ok(p.len()));
    }

    #[test]
    fn adler_is_zlibs() {
        assert_eq!(adler32(b""), 1);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
        // Past the block where the sums must be brought down.
        assert_eq!(adler32(&[0xff; 100_000]), {
            let (mut a, mut b) = (1u64, 0u64);
            for _ in 0..100_000 {
                a = (a + 255) % 65521;
                b = (b + a) % 65521;
            }
            (b << 16 | a) as u32
        });
    }
}

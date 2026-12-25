// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
//! The blueprint v2 face list (format/face-list-v2.ts; AuScFaceListV2, OpenShoresMain@063e763
//! src/lib/math/auscfacelistv2.cpp): a face list written as deduplicated tables (positions, normals, texture coordinates
//! and corner trailers), a corner table of varint indices into them, and columns (each face's kind, its attribute
//! block, its corner indices, a polygon's edges and triangle count). The game writes it in place of the old face list
//! while it packs a design for the v2 size check (AuScFaceList::operator>>, OpenShoresMain@063e763
//! src/lib/math/auscface.cpp:4241-4255): a u32 length, then the block (AuScFaceListV2::Write, OpenShoresMain@063e763
//! src/lib/math/auscfacelistv2.cpp:523-535). Here the faces come as the old list's bytes.
//!
//! The game feeds Encode each face as it writes it itself, so a has-what bit it doesn't know, or a field that holds the
//! default, is gone by then, and its Encode never meets a corner it refuses. Here such a corner is refused, as in the
//! TypeScript core. No attribute block or trailer of 542 real designs (5.4 million corners) is one the game would write
//! otherwise. Unit 3A, which ports the size check, decides whether to write them as the game does first.

use crate::format::binary::u32_at;
use crate::format::errors::{SohError, FACE_LIST_V2_ERROR};
use crate::format::geometry::{ATTR_LEN, EDGE_SIZE, POINT_SIZE, TRAILER_LEN};

/// A face list the game's Encode refuses. The game then writes an empty block and remembers the error, and its size
/// check counts the old figure for v2 (OpenShoresMain@063e763 src/lib/math/auscfacelistv2.cpp:523-535,
/// OpenShoresMain@063e763 src/lib/data/designs/aubpv2.cpp:429-436). `whose` goes before it: "part 5: ".
pub fn refused(whose: &str) -> SohError {
    SohError { kind: FACE_LIST_V2_ERROR, message: format!("{whose}a face list the game can't write as blueprint v2 (a face or corner its encoder refuses)"), suggest: None, edit: None, no_room: None }
}

/// BaseLen (OpenShoresMain@063e763 src/lib/math/auscfacelistv2.cpp:27-50): the length of a face's attribute block at
/// `p`, or None when it runs past the end.
fn base_len(b: &[u8], p: usize) -> Option<usize> {
    let n = ATTR_LEN[*b.get(p)? as usize] as usize;
    (n <= b.len() - p).then_some(n)
}

/// TailLen (OpenShoresMain@063e763 src/lib/math/auscfacelistv2.cpp:52-67): a corner trailer's length, or None past the
/// end or for a has-what bit the game doesn't write.
#[inline(always)]
fn tail_len(b: &[u8], p: usize) -> Option<usize> {
    let has = *b.get(p)?;
    if has & !(0x02 | 0x04 | 0x10) != 0 {
        return None;
    }
    let n = TRAILER_LEN[has as usize] as usize;
    (n <= b.len() - p).then_some(n)
}

/// Appends a varint: PutV (OpenShoresMain@063e763 src/lib/math/auscfacelistv2.cpp:17-25).
#[inline(always)]
fn put_v(out: &mut Vec<u8>, mut n: u32) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

/// A hash of bytes, eight at a time. Which slot an entry lands in reaches no output.
#[inline(always)]
fn hash_bytes(b: &[u8]) -> u32 {
    let (words, rest) = b.as_chunks::<8>();
    let mut last = [0; 8];
    last[..rest.len()].copy_from_slice(rest);
    let mut h = 0;
    // A loop, as `chain` and `fold` are calls across codegen units.
    for w in words {
        h = hash_word(h, u64::from_le_bytes(*w));
    }
    (hash_word(h, u64::from_le_bytes(last)) >> 32) as u32
}

#[inline(always)]
fn hash_word(h: u64, w: u64) -> u64 {
    (h.rotate_left(23) ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

/// Open-addressed slots (entry number + 1, 0 for empty), kept between face lists: a list uses the first `size` of them,
/// cleared when it starts, so encoding many small lists allocates nothing new.
#[derive(Default)]
struct Slots {
    arr: Vec<u32>,
    size: usize,
}

impl Slots {
    /// Clears the slots for a list of about `n` entries.
    fn reset(&mut self, n: usize) {
        self.clear((n.min(4096) * 2).next_power_of_two().max(64));
    }

    fn clear(&mut self, size: usize) {
        self.size = size;
        self.arr.clear();
        self.arr.resize(size, 0);
    }

    /// Whether `count` entries fill more than half of them.
    fn full(&self, count: usize) -> bool {
        count * 2 > self.size
    }

    /// The entry `same` says yes to among those `hash` leads to, or the empty slot at their end.
    #[inline(always)]
    fn find(&self, hash: u32, same: impl Fn(usize) -> bool) -> Result<u32, usize> {
        let slots = &self.arr[..self.size];
        let mask = self.size - 1;
        let mut i = hash as usize & mask;
        loop {
            match slots[i] {
                0 => return Err(i),
                s if same(s as usize - 1) => return Ok(s - 1),
                _ => i = (i + 1) & mask,
            }
        }
    }
}

/// Table (OpenShoresMain@063e763 src/lib/math/auscfacelistv2.cpp:82-98): each distinct byte string once, numbered in the
/// order first seen, as QHash<QByteArray, quint32> tells them apart: byte for byte. The entries are kept as offsets into
/// the source.
#[derive(Default)]
struct Table {
    /// Each entry's offset and length.
    at: Vec<(u32, u32)>,
    bytes: usize,
    slots: Slots,
}

impl Table {
    fn reset(&mut self, most: usize) {
        self.at.clear();
        self.bytes = 0;
        self.slots.reset(most);
    }

    #[inline(always)]
    fn add(&mut self, src: &[u8], p: usize, n: usize) -> u32 {
        let entry = &src[p..p + n];
        let at = &self.at;
        let slot = match self.slots.find(hash_bytes(entry), |id| at[id].1 as usize == n && src[at[id].0 as usize..][..n] == *entry) {
            Ok(id) => return id,
            Err(slot) => slot,
        };
        self.at.push((p as u32, n as u32));
        self.bytes += n;
        self.slots.arr[slot] = self.at.len() as u32;
        if self.slots.full(self.at.len()) {
            self.spread(src);
        }
        self.at.len() as u32 - 1
    }

    /// Twice the slots, and every entry put in again.
    #[cold]
    fn spread(&mut self, src: &[u8]) {
        self.slots.clear(self.slots.size * 2);
        for (id, &(p, n)) in self.at.iter().enumerate() {
            if let Err(slot) = self.slots.find(hash_bytes(&src[p as usize..][..n as usize]), |_| false) {
                self.slots.arr[slot] = id as u32 + 1;
            }
        }
    }

    /// The entries' bytes, in order.
    fn write(&self, src: &[u8], out: &mut Vec<u8>) {
        for &(p, n) in &self.at {
            out.extend_from_slice(&src[p as usize..][..n as usize]);
        }
    }
}

/// The corner table's index (Encoder::m_VertIndex, OpenShoresMain@063e763
/// src/lib/math/auscfacelistv2.cpp:100-128): a corner's four table numbers to its number.
#[derive(Default)]
struct VertIndex {
    keys: Vec<[u32; 4]>,
    slots: Slots,
}

fn hash_key(k: &[u32; 4]) -> u32 {
    (hash_word(hash_word(0, u64::from(k[0]) << 32 | u64::from(k[1])), u64::from(k[2]) << 32 | u64::from(k[3])) >> 32) as u32
}

impl VertIndex {
    fn reset(&mut self, most: usize) {
        self.keys.clear();
        self.slots.reset(most);
    }

    /// The corner's number, and whether it is new.
    #[inline(always)]
    fn find(&mut self, k: [u32; 4]) -> (u32, bool) {
        let keys = &self.keys;
        let slot = match self.slots.find(hash_key(&k), |id| keys[id] == k) {
            Ok(id) => return (id, false),
            Err(slot) => slot,
        };
        self.keys.push(k);
        self.slots.arr[slot] = self.keys.len() as u32;
        if self.slots.full(self.keys.len()) {
            self.slots.clear(self.slots.size * 2);
            for (id, k) in self.keys.iter().enumerate() {
                if let Err(slot) = self.slots.find(hash_key(k), |_| false) {
                    self.slots.arr[slot] = id as u32 + 1;
                }
            }
        }
        (self.keys.len() as u32 - 1, true)
    }
}

/// Encoder (OpenShoresMain@063e763 src/lib/math/auscfacelistv2.cpp:100-147): the four tables, the corner table and the
/// columns. One goes from list to list, so its buffers are used again.
#[derive(Default)]
pub struct Encoder {
    pos: Table,
    nrm: Table,
    uv: Table,
    tail: Table,
    vert_index: VertIndex,
    verts: Vec<u8>,
    kinds: Vec<u8>,
    bases: Vec<u8>,
    idx: Vec<u8>,
    poly: Vec<u8>,
}

impl Encoder {
    fn reset(&mut self, corners: usize) {
        for t in [&mut self.pos, &mut self.nrm, &mut self.uv, &mut self.tail] {
            t.reset(corners);
        }
        self.vert_index.reset(corners);
        for b in [&mut self.verts, &mut self.kinds, &mut self.bases, &mut self.idx, &mut self.poly] {
            b.clear();
        }
    }

    /// Points (OpenShoresMain@063e763 src/lib/math/auscfacelistv2.cpp:132-146): `count` corners from `p`, each given its
    /// number in the corner table (Vertex, :114-130). The position after them, or None when one doesn't parse.
    fn points(&mut self, src: &[u8], mut p: usize, count: u64) -> Option<usize> {
        for _ in 0..count {
            let tail = tail_len(src, p.checked_add(POINT_SIZE)?)?;
            let k = [self.pos.add(src, p, 24), self.uv.add(src, p + 24, 8), self.nrm.add(src, p + 32, 24), self.tail.add(src, p + POINT_SIZE, tail)];
            let (n, new) = self.vert_index.find(k);
            if new {
                k.iter().for_each(|&x| put_v(&mut self.verts, x));
            }
            put_v(&mut self.idx, n);
            p += POINT_SIZE + tail;
        }
        Some(p)
    }

    /// Writes the old face list that starts at `start` in `src` to `out` as the game's v2 face list does: a u32 length
    /// and the block (AuScFaceListV2::Encode, OpenShoresMain@063e763 src/lib/math/auscfacelistv2.cpp:235-340). Returns
    /// where the old list ends, or None where Encode fails (`out` is then as it was).
    pub fn face_list(&mut self, src: &[u8], start: usize, out: &mut Vec<u8>) -> Option<usize> {
        let count = u32_at(src, start)?;
        let mut p = start + 4;
        self.reset((src.len() - p) / (POINT_SIZE + 1) + 1);
        for _ in 0..count {
            // The type byte: AuScFaceTri 1, AuScFaceQuad 2, AuScFacePolygon 3, as the kinds (241-254).
            let kind = *src.get(p)?;
            p += 1;
            let base = base_len(src, p)?;
            self.bases.extend_from_slice(&src[p..p + base]);
            p += base;
            match kind {
                1 | 2 => p = self.points(src, p, u64::from(kind) * 3)?,
                3 => {
                    // 276-306: the edge count, the edges as they are, the triangle count and the triangles' corners.
                    let edges = u32_at(src, p)?;
                    p += 4;
                    if edges as usize > (src.len() - p) / EDGE_SIZE {
                        return None;
                    }
                    let bytes = edges as usize * EDGE_SIZE;
                    put_v(&mut self.poly, edges);
                    self.poly.extend_from_slice(&src[p..p + bytes]);
                    p += bytes;
                    let tris = u32_at(src, p)?;
                    p += 4;
                    if tris as usize > (src.len() - p) / (3 * (POINT_SIZE + 1)) {
                        return None;
                    }
                    put_v(&mut self.poly, tris);
                    p = self.points(src, p, u64::from(tris) * 3)?;
                }
                _ => return None,
            }
            self.kinds.push(kind);
        }
        // 318-338: the block, field by field, after a u32 length filled in at the end (523-535).
        let at = out.len();
        out.extend_from_slice(&[0; 4]);
        put_v(out, self.kinds.len() as u32);
        for t in [&self.pos, &self.nrm, &self.uv] {
            put_v(out, t.at.len() as u32);
            t.write(src, out);
        }
        put_v(out, self.tail.at.len() as u32);
        put_v(out, self.tail.bytes as u32);
        self.tail.write(src, out);
        put_v(out, self.vert_index.keys.len() as u32);
        put_v(out, self.verts.len() as u32);
        out.extend_from_slice(&self.verts);
        out.extend_from_slice(&self.kinds);
        for b in [&self.bases, &self.idx, &self.poly] {
            put_v(out, b.len() as u32);
            out.extend_from_slice(b);
        }
        let len = (out.len() - at - 4) as u32;
        out[at..at + 4].copy_from_slice(&len.to_be_bytes());
        Some(p)
    }
}

/// The v2 block for a face list given as write_face_list's old bytes (a u32 count, then each face's type byte and
/// bytes), without its u32 length. None when Encode would fail: a face type other than a triangle, quad or polygon,
/// attributes or a corner that don't parse (a corner trailer with a has-what bit the game never writes), a polygon's
/// edges or triangles cut short, or bytes left over.
pub fn face_list_v2(old: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(old.len() / 2 + 16);
    let end = Encoder::default().face_list(old, 0, &mut out)?;
    (end == old.len()).then(|| out.split_off(4))
}

/// Cursor (OpenShoresMain@063e763 src/lib/math/auscfacelistv2.cpp:149-194): reads varints and byte runs, and remembers a
/// read past the end.
struct Cursor<'a> {
    b: &'a [u8],
    ok: bool,
}

impl<'a> Cursor<'a> {
    fn new(b: &'a [u8]) -> Cursor<'a> {
        Cursor { b, ok: true }
    }

    /// A varint of ten bytes at most, 0 when it runs past the end or on too long. One past 64 bits stays the greatest
    /// number: every count and index is held against a length far below it.
    fn v(&mut self) -> u64 {
        let mut v = 0u128;
        for shift in (0..64).step_by(7) {
            let Some((&byte, rest)) = self.b.split_first() else { break };
            self.b = rest;
            v += u128::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return u64::try_from(v).unwrap_or(u64::MAX);
            }
        }
        self.ok = false;
        0
    }

    /// The next `n` bytes; none, and not ok, when there are fewer (or an earlier read failed).
    fn take(&mut self, n: u64) -> &'a [u8] {
        match usize::try_from(n).ok().and_then(|n| self.b.split_at_checked(n)) {
            Some((a, rest)) if self.ok => {
                self.b = rest;
                a
            }
            _ => {
                self.ok = false;
                &[]
            }
        }
    }

    /// `n` items of `size` bytes: none when they are not all there, without marking the cursor.
    fn items(&mut self, n: u64, size: usize) -> Option<&'a [u8]> {
        if self.ok && n <= (self.b.len() / size) as u64 {
            Some(self.take(n * size as u64))
        } else {
            None
        }
    }
}

/// Decode's inverse of face_list_v2, for round trips: the old face list's bytes again (a u32 count, then each face's
/// type byte and bytes). AuScFaceListV2::Decode (OpenShoresMain@063e763 src/lib/math/auscfacelistv2.cpp:342-521), which
/// then reads each face's bytes as a face; here they are written out instead. A bad block is refused with the column the
/// game's error names.
pub fn face_list_from_v2(block: &[u8]) -> Result<Vec<u8>, SohError> {
    let bad = |what: &str| SohError::new(format!("the v2 face list doesn't decode: {what}"));
    let check = |ok: bool, what: &str| if ok { Ok(()) } else { Err(bad(what)) };
    let mut c = Cursor::new(block);
    let faces = c.v();
    check(c.ok && faces <= c.b.len() as u64, "face count")?;
    let mut table = |size: usize| {
        let n = c.v();
        (n, c.items(n, size))
    };
    let tables = [table(24), table(24), table(8)];
    check(c.ok && tables.iter().all(|(n, b)| *n == 0 || b.is_some()), "vertex tables")?;
    let [(n_pos, pos), (n_nrm, nrm), (n_uv, uv)] = tables.map(|(n, b)| (n, b.unwrap_or(&[])));
    let (n_tail, tail_bytes) = (c.v(), c.v());
    let tail = c.take(tail_bytes);
    check(c.ok && n_tail <= tail_bytes, "corner extras table")?;
    let mut tail_at = vec![0];
    let mut p = 0;
    for _ in 0..n_tail {
        p += tail_len(tail, p).ok_or_else(|| bad("corner extras entry"))?;
        tail_at.push(p);
    }
    check(p == tail.len(), "corner extras length")?;
    let (n_vert, vert_bytes) = (c.v(), c.v());
    let verts = c.take(vert_bytes);
    check(c.ok && n_vert <= vert_bytes / 4, "corner table")?;
    let mut vc = Cursor::new(verts);
    let mut corners: Vec<[usize; 4]> = Vec::with_capacity(n_vert as usize);
    for _ in 0..n_vert {
        let k = [vc.v(), vc.v(), vc.v(), vc.v()];
        check(vc.ok && k[0] < n_pos && k[1] < n_uv && k[2] < n_nrm && k[3] < n_tail, "corner table entry")?;
        corners.push(k.map(|x| x as usize));
    }
    check(vc.b.is_empty(), "corner table length")?;
    let kinds = c.take(faces);
    let mut column = || {
        let n = c.v();
        Cursor::new(c.take(n))
    };
    let (mut bases, mut idx, mut poly) = (column(), column(), column());
    check(c.ok && c.b.is_empty(), "columns")?;

    let mut out = Vec::with_capacity(block.len() * 2 + 16);
    out.extend_from_slice(&(faces as u32).to_be_bytes());
    for &kind in kinds {
        check((1..=3).contains(&kind), "face kind")?;
        out.push(kind);
        let base = base_len(bases.b, 0).ok_or_else(|| bad("face attributes"))?;
        out.extend_from_slice(bases.take(base as u64));
        let mut n = u64::from(kind) * 3;
        if kind == 3 {
            let edges = poly.v();
            let seg = poly.items(edges, EDGE_SIZE);
            let tris = poly.v();
            check(poly.ok && (edges == 0 || seg.is_some()) && tris <= (idx.b.len() / 3) as u64, "polygon")?;
            out.extend_from_slice(&(edges as u32).to_be_bytes());
            out.extend_from_slice(seg.unwrap_or(&[]));
            out.extend_from_slice(&(tris as u32).to_be_bytes());
            n = tris * 3;
        }
        for _ in 0..n {
            let i = idx.v();
            check(idx.ok && i < n_vert, "corner index")?;
            let [p, u, n, t] = corners[i as usize];
            out.extend_from_slice(&pos[p * 24..][..24]);
            out.extend_from_slice(&uv[u * 8..][..8]);
            out.extend_from_slice(&nrm[n * 24..][..24]);
            out.extend_from_slice(&tail[tail_at[t]..tail_at[t + 1]]);
        }
    }
    check([&bases, &idx, &poly].iter().all(|c| c.ok && c.b.is_empty()), "columns not fully used")?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::geometry::tests::every_type;

    #[test]
    fn a_list_comes_back_from_its_block_byte_for_byte() {
        let old = every_type();
        let block = face_list_v2(&old).unwrap();
        assert_eq!(face_list_from_v2(&block), Ok(old));
        let none = face_list_v2(&[0; 4]).unwrap();
        assert_eq!(none, [0; 11]);
        assert_eq!(face_list_from_v2(&none), Ok(vec![0; 4]));
    }

    #[test]
    fn equal_corners_are_stored_once_and_numbered_as_first_seen() {
        // Two triangles over three points, then one more whose first corner differs in its trailer alone.
        let corner = |x: u8, trailer: &[u8]| [&[x; 56][..], trailer].concat();
        let mut old = vec![0, 0, 0, 3];
        for t in [[1, 2, 3], [3, 2, 1], [4, 2, 1]] {
            old.extend([1, 0]);
            t.iter().for_each(|&x| old.extend(if x == 4 { corner(1, &[4, 9, 9, 9, 9]) } else { corner(x, &[0]) }));
        }
        let b = face_list_v2(&old).unwrap();
        // Three faces; three positions, normals and UVs; two trailers of six bytes; four corners.
        assert_eq!((b[0], b[1], b[74], b[147], b[172], b[173]), (3, 3, 3, 3, 2, 6));
        assert_eq!(b[180..], [4, 16, 0, 0, 0, 0, 1, 1, 1, 0, 2, 2, 2, 0, 0, 0, 0, 1, 1, 1, 1, 3, 0, 0, 0, 9, 0, 1, 2, 2, 1, 0, 3, 1, 0, 0]);
        assert_eq!(face_list_from_v2(&b), Ok(old));
    }

    #[test]
    fn many_distinct_entries_keep_their_numbers_past_every_doubling() {
        let mut old = Vec::from(4000u32.to_be_bytes());
        for i in 0..12_000u32 {
            if i % 3 == 0 {
                old.extend([1, 0]);
            }
            let n = (i % 7000).to_be_bytes();
            old.extend(n.iter().cycle().take(56));
            old.push(0);
        }
        let block = face_list_v2(&old).unwrap();
        // 7,000 entries of each table: a varint of two bytes.
        let n = [0x80 | (7000 % 128) as u8, (7000 / 128) as u8];
        assert_eq!(block[2..4], n);
        // And of corners, after the three tables and the lone trailer's count, bytes and byte.
        let corners = 2 + 3 * 2 + 7000 * (24 + 24 + 8) + 3;
        assert_eq!(block[corners..corners + 2], n);
        assert_eq!(face_list_from_v2(&block), Ok(old));
    }

    #[test]
    fn what_the_games_encoder_refuses_gives_nothing() {
        let old = every_type();
        for n in 0..old.len() {
            assert_eq!(face_list_v2(&old[..n]), None, "cut at {n}");
        }
        assert_eq!(face_list_v2(&[&old[..], &[0]].concat()), None);
        for (at, x) in [(4, 4), (4, 0), (6 + 56, 0x01), (6 + 56, 0x20), (0, 0xff)] {
            let mut b = old.clone();
            b[at] = x;
            assert_eq!(face_list_v2(&b), None, "{x} at {at}");
        }
    }

    #[test]
    fn a_broken_block_is_refused_by_the_column_that_breaks() {
        let old = every_type();
        let block = face_list_v2(&old).unwrap();
        for n in 0..block.len() {
            assert!(face_list_from_v2(&block[..n]).is_err(), "cut at {n}");
        }
        let said = |b: &[u8]| face_list_from_v2(b).err().map(|e| e.message.replace("the v2 face list doesn't decode: ", ""));
        assert_eq!(said(&[]).as_deref(), Some("face count"));
        assert_eq!(said(&[0x80; 12]).as_deref(), Some("face count"));
        assert_eq!(said(&[0, 9, 0, 0]).as_deref(), Some("vertex tables"));
        // A count of ten bytes, past 64 bits: refused, not wrapped to a small one.
        assert_eq!(said(&[0, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 2, 0, 0, 0]).as_deref(), Some("vertex tables"));
        assert_eq!(said(&[0, 0, 0, 0, 1, 0]).as_deref(), Some("corner extras table"));
        assert_eq!(said(&[0, 0, 0, 0, 1, 1, 1]).as_deref(), Some("corner extras entry"));
        assert_eq!(said(&[0, 0, 0, 0, 1, 2, 0, 0]).as_deref(), Some("corner extras length"));
        assert_eq!(said(&[0, 0, 0, 0, 0, 0, 1, 3, 0, 0, 0]).as_deref(), Some("corner table"));
        assert_eq!(said(&[0, 0, 0, 0, 0, 0, 1, 4, 0, 0, 0, 0]).as_deref(), Some("corner table entry"));
        assert_eq!(said(&[0, 0, 0, 0, 0, 0, 0, 1, 0]).as_deref(), Some("corner table length"));
        assert_eq!(said(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5]).as_deref(), Some("columns"));
        assert_eq!(said(&[1, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0]).as_deref(), Some("face kind"));
        assert_eq!(said(&[1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]).as_deref(), Some("face attributes"));
        assert_eq!(said(&[1, 0, 0, 0, 0, 0, 0, 0, 3, 1, 0, 0, 2, 0, 1]).as_deref(), Some("polygon"));
        assert_eq!(said(&[1, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 1, 0, 0]).as_deref(), Some("corner index"));
        assert_eq!(said(&[0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]).as_deref(), Some("columns not fully used"));
    }
}

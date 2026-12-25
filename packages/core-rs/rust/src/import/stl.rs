// SPDX-License-Identifier: MIT
//! STL, ASCII and binary, read by hand. Not a port: the game's reader (AuScFaceList::STLReadASCII and STLReadBinary,
//! OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:6844-7034) was read for what it does, and three of its faults are avoided
//! on purpose:
//! - an ASCII file with any line it doesn't know (a `color` line, say) aborts the ASCII read (:6966-6970) and is then re-read
//!   as binary (OpenShoresMain@5972fc2 src/lib/designer/commands/spacecraft/import-export/ddscimportstl.cpp:51-53): here
//!   unknown lines are passed over;
//! - the binary reader takes each facet's 16-bit attribute word as a count of bytes to skip (:7013-7015), so files that keep
//!   a color there lose their place: here every facet record is 50 bytes, as the format has it;
//! - a binary file cut short: the reader stops at the end of the data (:6991), and a facet record cut part-way is still read
//!   (:6978-7029), so it adds one partly zero-filled facet. Here such a file is refused, saying how much is missing.
//!
//! The facet normal is read past, never used (the game writes it to every corner and never checks it against the winding,
//! :6948-6953, 7009-7027): the importer works normals out from the winding. Corners are taken in the file's order,
//! counter-clockwise about the facet's outward normal by the right-hand rule, as the game's reader assumes too (:6946, 7021).

use crate::format::errors::SohError;
use crate::import::raw::{admit, hard_limit, hold, import_error, parse_number, text_of, triangulate_polygon, CornerData, MeshWants, RawBuilder, RawMesh, TextLines, Tokens, TriangleLimit};
use crate::js::jsnum::to_locale_en_us;
use crate::planned::Makers;
use crate::vec3::Vec3;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

const WHAT: &str = "STL";
/// The 80-byte header and the u32 facet count (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:6988-6990).
const HEADER: usize = 84;
/// Normal, 3 corners (12 float32) and the u16 attribute word.
const RECORD: usize = 50;

fn no<T>(why: &str) -> Result<T, SohError> {
    Err(import_error(WHAT, why))
}

/// Whether the bytes read as an ASCII STL: they start (after blanks) with `solid`, and the first kilobyte holds no control
/// bytes. A binary file whose header starts with "solid" (some exporters write one) has zero or other control bytes there;
/// one whose size is exactly a binary STL's for its count is read as binary before this is asked.
fn looks_ascii(data: &[u8]) -> bool {
    let i = data.iter().position(|b| !matches!(b, 0x20 | 0x09 | 0x0a | 0x0d)).unwrap_or(data.len());
    data[i..].get(..5).is_some_and(|w| w.eq_ignore_ascii_case(b"solid")) && !data.iter().take(1024).any(|c| *c < 0x09 || (*c > 0x0d && *c < 0x20))
}

/// The facets a binary file's header promises; None when it is too short to have one.
fn facets(data: &[u8]) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(80..HEADER)?.try_into().ok()?) as usize)
}

/// The bytes a binary file of so many facets takes.
fn size_of(facets: usize) -> u64 {
    HEADER as u64 + RECORD as u64 * facets as u64
}

/// The triangles of an STL file, ASCII or binary. A file whose size is exactly 84 + 50 x its facet count is binary whatever
/// its header says; otherwise one that starts with `solid` and reads as text is ASCII; otherwise it is binary. STL carries no
/// UVs. A file whose triangles (the binary header's count, or the ASCII facets' corners) pass `limit` is refused before any
/// is built. (`limit` is `hard_limit` when left out.)
pub fn parse_stl(data: &[u8], limit: Option<&TriangleLimit<'_>>) -> Result<RawMesh, SohError> {
    if data.is_empty() {
        return no("the file is empty");
    }
    let hard = hard_limit(WHAT);
    let limit = limit.unwrap_or(&hard);
    let exact = facets(data).is_some_and(|n| size_of(n) == data.len() as u64);
    if !exact && looks_ascii(data) { parse_ascii(data, limit) } else { parse_binary(data, limit) }
}

fn parse_binary(data: &[u8], limit: &TriangleLimit<'_>) -> Result<RawMesh, SohError> {
    let Some(n) = facets(data) else { return no(&format!("it is truncated: {} bytes, shorter than a binary STL's 84-byte header and triangle count", data.len())) };
    let need = size_of(n);
    if (data.len() as u64) < need {
        let grouped = |x: f64| to_locale_en_us(x, 0, 3);
        let have = (data.len() - HEADER) / RECORD;
        return no(&format!(
            "it is truncated: its header says {} triangles, which take {} bytes, but the file has {} ({} whole triangles)",
            grouped(n as f64),
            grouped(need as f64),
            grouped(data.len() as f64),
            grouped(have as f64)
        ));
    }
    admit(limit, n as f64)?;
    // Bytes past the last facet (padding some exporters add) are passed over.
    let mut b = RawBuilder::new(WHAT, limit, MeshWants::default(), n, false);
    for (i, record) in data[HEADER..].as_chunks::<RECORD>().0.iter().take(n).enumerate() {
        let corner = |k: usize| -> Vec3 {
            std::array::from_fn(|a| {
                let at = 12 + 12 * k + 4 * a;
                f64::from(f32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]]))
            })
        };
        b.tri([corner(0), corner(1), corner(2)], &CornerData::default(), &|| format!("triangle {}", i + 1))?;
    }
    b.finish()
}

fn parse_ascii(data: &[u8], limit: &TriangleLimit<'_>) -> Result<RawMesh, SohError> {
    let src = text_of(data);
    let count = count_ascii(&src);
    admit(limit, count as f64)?;
    let mut b = RawBuilder::new(WHAT, limit, MeshWants::default(), count, false);
    // The line the open facet started on, or None outside one, and its corners.
    let mut facet: Option<u32> = None;
    let mut corners: Vec<Vec3> = vec![];
    let mut r = TextLines::new(&src);
    // A vertex line's key and x, y and z; any more are passed over.
    let mut t = Tokens::new(4);
    while r.next_line() {
        let line = r.line;
        t.clear();
        t.read(r.text, None);
        // STL's keywords are matched without regard to case. solid, outer loop, endloop, endsolid and any other line (a
        // color, a comment) are passed over.
        match key_of(&t) {
            Key::Facet => {
                if let Some(at) = facet {
                    return no(&format!("line {line}: a facet starts inside the facet of line {at}"));
                }
                facet = Some(line);
                corners.clear();
            }
            Key::Vertex => {
                if facet.is_none() {
                    return no(&format!("line {line}: a vertex outside any facet"));
                }
                let [_, x, y, z] = t.list[..] else { return no(&format!("line {line}: a vertex needs x, y and z")) };
                // The backstop: the facet's c corners give c - 2 triangles, refused before the corner is stored.
                hold(limit, (b.count() + corners.len()) as f64 + 1.0 - 2.0)?;
                let num = |tok: &str| parse_number(tok, WHAT, &|| format!("line {line}"), "vertex coordinate");
                corners.push([num(x)?, num(y)?, num(z)?]);
            }
            Key::EndFacet => {
                let Some(at) = facet.take() else { return no(&format!("line {line}: endfacet outside any facet")) };
                if corners.len() < 3 {
                    return no(&format!("the facet of line {at} has {} corner{}, not 3", corners.len(), if corners.len() == 1 { "" } else { "s" }));
                }
                let place = || format!("the facet of line {at}");
                if let [x, y, z] = corners[..] {
                    b.tri([x, y, z], &CornerData::default(), &place)?;
                    continue;
                }
                // A loop of more than three corners isn't standard STL, but some writers emit one; it is cut as a polygon.
                for t in triangulate_polygon(&corners, WHAT, &place)? {
                    b.tri(t.map(|k| corners[k as usize]), &CornerData::default(), &place)?;
                }
            }
            Key::Other => {}
        }
    }
    if let Some(at) = facet {
        return no(&format!("it is truncated: the file ends inside the facet of line {at}"));
    }
    b.finish()
}

enum Key {
    Facet,
    Vertex,
    EndFacet,
    Other,
}

/// A line's key: its first token.
fn key_of(t: &Tokens<'_>) -> Key {
    let is = |w: &str| t.first.eq_ignore_ascii_case(w);
    if is("vertex") {
        Key::Vertex
    } else if is("facet") {
        Key::Facet
    } else if is("endfacet") {
        Key::EndFacet
    } else {
        Key::Other
    }
}

/// The triangles an ASCII file's facets will give: c - 2 for a facet of c vertex lines, as the parse cuts it, a facet the
/// file ends inside included. Read through the same TextLines, Tokens and `key_of` as the parse.
fn count_ascii(src: &str) -> usize {
    let mut r = TextLines::new(src);
    let mut t = Tokens::new(0);
    let (mut tris, mut corners) = (0, 0usize);
    while r.next_line() {
        t.clear();
        t.read(r.text, None);
        match key_of(&t) {
            Key::Vertex => corners += 1,
            Key::EndFacet => {
                tris += corners.saturating_sub(2);
                corners = 0;
            }
            _ => {}
        }
    }
    tris + corners.saturating_sub(2)
}

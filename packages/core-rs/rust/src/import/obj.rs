// SPDX-License-Identifier: MIT
//! Wavefront OBJ, read by hand: the v, vt, f and usemtl statements (polygons cut into triangles that stay one face), and vn when the importer
//! asks for normals; everything else (groups, objects, material libraries, smoothing groups, lines, curves) passed over. The
//! game has no OBJ reader, so nothing here is ported; the format is the common one: counter-clockwise faces, 1-based
//! indices, negative ones counting back from the latest vertex.

use crate::format::errors::SohError;
use crate::import::raw::{admit, cut_polygon, hard_limit, hold, import_error, parse_number, text_of, CornerData, CutTri, MeshWants, RawBuilder, RawMesh, TextLines, Tokens, TriangleLimit};
use crate::js::jsnum::{parse_js_number, to_js_string};
use crate::planned::Makers;
use crate::vec3::{Vec2, Vec3};
use std::collections::HashMap;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

const WHAT: &str = "OBJ";

fn at_line(line: u32, why: &str) -> SohError {
    import_error(WHAT, &format!("line {line}: {why}"))
}

/// A face corner's place that is none, and one past what a u32 holds (its number is in `Corners::huge`).
const NONE: u32 = u32::MAX;
const HUGE: u32 = u32::MAX - 1;

/// Every face's corners, end to end: a position index, and texture-coordinate and normal indices (or NONE), 0-based.
#[derive(Default)]
struct Corners {
    at: Vec<[u32; 3]>,
    /// By corner and field: an index no file has the entries for, kept for its refusal.
    huge: HashMap<(usize, usize), f64>,
}

struct Face {
    /// Its first corner; it ends where the next one starts.
    start: u32,
    line: u32,
    /// Its material's place among the names, NONE for none.
    material: u32,
}

/// The names of a corner's three numbers in a refusal: as an index, and as what the face names.
const FIELDS: [&str; 3] = ["vertex", "texture coordinate", "normal"];

/// A corner's index as written, 0-based; None when there is none. `have`: how many came before it.
fn index(corner: &str, t: Option<&str>, have: usize, field: usize, line: u32) -> Result<Option<f64>, SohError> {
    let Some(t) = t.filter(|t| !t.is_empty()) else { return Ok(None) };
    let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
    let whole = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    let k = if whole { parse_js_number(t) } else { 0.0 };
    let (what, have) = (FIELDS[field], have as f64);
    if k == 0.0 {
        return Err(at_line(line, &format!("'{corner}' is not a corner (a {what} index is a whole number other than 0)")));
    }
    // A negative index counts back from the latest one; a positive one is checked once the file is read.
    if k < 0.0 && have + k < 0.0 {
        return Err(at_line(line, &format!("'{corner}' counts back {} from the latest {what}, but only {} come before it", to_js_string(-k), to_js_string(have))));
    }
    Ok(Some(if k < 0.0 { have + k } else { k - 1.0 }))
}

/// The triangles of an OBJ file's faces, in the file's winding, with their vt where every corner of the face that gives one
/// has it (a corner without one gets 0, 0). OBJ's v already points up the image, as the game's does, so UVs are kept as
/// written. Each face takes the material the latest `usemtl` named (none before the first, or after one naming none).
/// Normals (vn) are read only when asked for: a corner's is the one its v/vt/vn names. The triangles are counted first,
/// reading the statements as the parse does, and a file whose count passes `limit` is refused before anything else is read;
/// the limit is kept again as each face is stored. (`limit` is `hard_limit` when left out.)
pub fn parse_obj(data: &[u8], limit: Option<&TriangleLimit<'_>>, wants: MeshWants) -> Result<RawMesh, SohError> {
    if data.is_empty() {
        return Err(import_error(WHAT, "the file is empty"));
    }
    let hard = hard_limit(WHAT);
    let limit = limit.unwrap_or(&hard);
    let src = text_of(data);
    let (tris, face_count) = count_triangles(&src);
    admit(limit, tris)?;
    let mut pos: Vec<Vec3> = vec![];
    let mut uv: Vec<Vec2> = vec![];
    let mut nrm: Vec<Vec3> = vec![];
    let mut corners = Corners { at: Vec::with_capacity(tris as usize + 2 * face_count), huge: HashMap::new() };
    let mut faces: Vec<Face> = Vec::with_capacity(face_count);
    let mut names: Vec<String> = vec![];
    let mut material = NONE;
    // The triangles the faces stored so far will give.
    let mut stored = 0.0;
    let mut r = TextLines::new(&src);
    // Every token of a face the limit lets through; a vertex needs 4.
    let mut t = Tokens::new(if limit.max > 1.0 { limit.max as usize + 3 } else { 4 });
    while let Some(line) = next_statement(&mut r, &mut t) {
        let place = || format!("line {line}");
        let num = |tok: &str, name: &str| parse_number(tok, WHAT, &place, name);
        match t.first {
            "v" => {
                let [_, x, y, z, ..] = t.list[..] else { return Err(at_line(line, "a vertex needs x, y and z")) };
                const NAME: &str = "vertex coordinate";
                pos.push([num(x, NAME)?, num(y, NAME)?, num(z, NAME)?]);
            }
            "vt" => {
                const NAME: &str = "texture coordinate";
                let Some(u) = t.list.get(1) else { return Err(at_line(line, "a texture coordinate needs at least u")) };
                uv.push([num(u, NAME)?, t.list.get(2).map_or(Ok(0.0), |v| num(v, NAME))?]);
            }
            "vn" if wants.normals => {
                let [_, x, y, z, ..] = t.list[..] else { return Err(at_line(line, "a normal needs x, y and z")) };
                nrm.push([num(x, "normal")?, num(y, "normal")?, num(z, "normal")?]);
            }
            // The name is the rest of the statement (its tokens joined by one space); none names no material.
            "usemtl" => {
                material = if t.count > 1 {
                    names.push(t.list[1..].join(" "));
                    names.len() as u32 - 1
                } else {
                    NONE
                };
            }
            "f" => {
                if t.count < 4 {
                    return Err(at_line(line, "a face needs at least 3 corners"));
                }
                // The backstop: a face of c corners gives c - 2 triangles, refused before it is stored.
                stored += t.count as f64 - 3.0;
                hold(limit, stored)?;
                faces.push(Face { start: corners.at.len() as u32, line, material });
                for corner in &t.list[1..] {
                    // v, v/vt, v//vn or v/vt/vn.
                    let mut parts = corner.splitn(3, '/');
                    let v = index(corner, parts.next(), pos.len(), 0, line)?;
                    if v.is_none() {
                        return Err(at_line(line, &format!("'{corner}' names no vertex")));
                    }
                    let vt = index(corner, parts.next(), uv.len(), 1, line)?;
                    let vn = index(corner, parts.next().filter(|_| wants.normals), nrm.len(), 2, line)?;
                    let mut at = [NONE; 3];
                    for (field, k) in [v, vt, vn].into_iter().enumerate() {
                        let Some(k) = k else { continue };
                        at[field] = if k < f64::from(HUGE) { k as u32 } else { HUGE };
                        if at[field] == HUGE {
                            corners.huge.insert((corners.at.len(), field), k);
                        }
                    }
                    corners.at.push(at);
                }
            }
            _ => {}
        }
    }
    let have = [pos.len(), uv.len(), nrm.len()];
    let mut b = RawBuilder::new(WHAT, limit, MeshWants { colors: false, ..wants }, tris as usize, !uv.is_empty());
    let mut ps: Vec<Vec3> = vec![];
    let mut cut: Vec<CutTri> = vec![];
    for (i, f) in faces.iter().enumerate() {
        let (start, end) = (f.start as usize, faces.get(i + 1).map_or(corners.at.len(), |n| n.start as usize));
        let face = &corners.at[start..end];
        for (c, at) in face.iter().enumerate() {
            for (field, k) in at.iter().enumerate() {
                if *k != NONE && *k as usize >= have[field] {
                    let named = corners.huge.get(&(start + c, field)).copied().unwrap_or(f64::from(*k)) + 1.0;
                    return Err(at_line(f.line, &format!("the face names {} {}, but the file has {}", FIELDS[field], to_js_string(named), have[field])));
                }
            }
        }
        ps.clear();
        ps.extend(face.iter().map(|at| pos[at[0] as usize]));
        let material = if f.material == NONE { -1 } else { b.material_id(&names[f.material as usize]) };
        let place = || format!("line {}", f.line);
        cut.clear();
        if cut_polygon(&ps, wants.flat, WHAT, &place, &mut cut)? {
            b.bent();
        }
        for (t, goes_on) in &cut {
            let at = t.map(|k| face[k as usize]);
            let more = CornerData { uvs: at.map(|a| uv.get(a[1] as usize).copied()), normals: at.map(|a| nrm.get(a[2] as usize).copied()), material, goes_on: *goes_on, ..CornerData::default() };
            b.tri(t.map(|k| ps[k as usize]), &more, &place)?;
        }
    }
    if b.count() == 0 {
        return Err(import_error(WHAT, "it has no faces to import"));
    }
    b.finish()
}

/// Reads the next OBJ statement's tokens into `t`, and gives the line it starts on (None past the end). A statement is a
/// line, joined with the ones after it while it ends in a backslash (the backslash dropped, the pieces kept apart), up to
/// its first `#`. The count and the parse both read through this.
fn next_statement<'a>(r: &mut TextLines<'a>, t: &mut Tokens<'a>) -> Option<u32> {
    if !r.next_line() {
        return None;
    }
    let line = r.line;
    t.clear();
    let mut comment = false;
    loop {
        let continued = r.text.strip_suffix('\\');
        if !comment {
            comment = t.read(continued.unwrap_or(r.text), Some(b'#'));
        }
        // A backslash on the file's last line continues onto nothing.
        if continued.is_none() || !r.broken {
            return Some(line);
        }
        r.next_line();
    }
}

/// The triangles the file's faces will give (each `f` statement of c corners gives c - 2 at the most, as the parse cuts it), and those
/// faces.
fn count_triangles(src: &str) -> (f64, usize) {
    let mut r = TextLines::new(src);
    let mut t = Tokens::new(0);
    let (mut tris, mut faces) = (0.0, 0);
    while next_statement(&mut r, &mut t).is_some() {
        if t.first == "f" && t.count >= 4 {
            tris += t.count as f64 - 3.0;
            faces += 1;
        }
    }
    (tris, faces)
}

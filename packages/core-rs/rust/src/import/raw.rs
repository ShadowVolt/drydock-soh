// SPDX-License-Identifier: MIT
//! What the mesh parsers (obj.rs, stl.rs, gltf.rs) hand the importer (index.rs): a triangle soup in the file's own units and
//! axes, each triangle's corners in the file's winding (counter-clockwise seen from the front, the convention of all three
//! formats), with UVs where the file has them, each triangle's material, and the corners' own normals and colors when asked
//! for. A parser counts the triangles first, refuses past the limit, and reserves for just as many. A file's polygons are cut
//! here (`cut_polygon`), and the mesh says which triangles were one of them.

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::cdt::{middle, orient, triangulate, MAX_CDT_POINTS};
use crate::build::hull::fold::fitted_plane;
use crate::build::hull::kernel::plane_axes;
use crate::format::errors::SohError;
use crate::js::jsmath::{atan2, hypot3};
use crate::js::jsnum::{is_js_whitespace, to_js_string, to_locale_en_us};
use crate::planned::Makers;
use crate::vec3::{cross, dot, each, newell, sub, Vec2, Vec3};
use std::collections::HashMap;
use std::f64::consts::PI;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most triangles any file may give, whatever the design: a hard cap, Drydock's safety limit for one import
/// (checks/triangle_budget.rs SAFETY_MEMORY_BYTES, ten times the game's memory limit, the owner's ruling of 2026-12-14) at
/// the fewest bytes a triangle face takes (171). The importer refuses as soon as the triangles can't fit in what the design
/// has left under that limit, before it builds any face; this cap holds for the parsers on their own. The game's readers
/// have no cap.
pub const MAX_TRIANGLES: f64 = 7_017_543.0;

/// How many triangles a parse may give, and the refusal past it. A parser counts the triangles a file will give cheaply,
/// before it builds any, and refuses the file at once when the count passes `max`.
pub struct TriangleLimit<'a> {
    pub max: f64,
    /// The refusal for a file of so many triangles; with true when the file was stopped part-way, as it was being stored (the
    /// backstop), so the count is only how far it got.
    pub refuse: Box<dyn Fn(f64, bool) -> SohError + 'a>,
}

/// What a parse is to keep beyond positions, UVs and materials: the corners' normals, and their colors; and how it cuts.
#[derive(Clone, Copy, Default)]
pub struct MeshWants {
    pub normals: bool,
    pub colors: bool,
    /// How far off its plane a corner of a polygon of five or more may be, in the file's units, before the polygon is split
    /// where it bends. None: it is cut as it lies.
    pub flat: Option<f64>,
}

/// A parsed mesh, an entry a triangle in each list.
#[derive(Clone)]
pub struct RawMesh {
    /// Corner positions, file units and axes.
    pub pos: Vec<[Vec3; 3]>,
    /// Corner UVs in the game's convention (v = 0 at the image's bottom); 0 where the file has none. None when it has none
    /// at all.
    pub uv: Option<Vec<[Vec2; 3]>>,
    /// Each triangle's material, an index into `materials`, or -1 for none.
    pub material: Vec<i32>,
    /// The material names, in the order the file first gives each to a triangle.
    pub materials: Vec<String>,
    /// When asked for: each corner's own normal in the file's axes, unit length; zeros where the file gives the corner none
    /// (or one of no length).
    pub normal: Option<Vec<[Vec3; 3]>>,
    /// When asked for: each corner's color 0 (r, g, b); 0 where it has none.
    pub color: Option<Vec<[Vec3; 3]>>,
    /// Whether each triangle is of one face with the one before it; empty when none is.
    pub goes_on: Vec<bool>,
    /// The polygons split because they bend.
    pub bent: u32,
}

impl RawMesh {
    pub fn count(&self) -> usize {
        self.pos.len()
    }

    /// The bytes its lists hold.
    pub fn bytes(&self) -> usize {
        size_of_val(&self.pos[..]) + size_of_val(&self.material[..]) + self.goes_on.len() + self.uv.as_ref().map_or(0, |l| size_of_val(&l[..]))
            + [&self.normal, &self.color].into_iter().flatten().map(|l| size_of_val(&l[..])).sum::<usize>()
    }
}

/// What a triangle has besides its corners' places: each None where a corner has none, and the material -1 for none.
#[derive(Clone, Copy)]
pub struct CornerData {
    pub uvs: [Option<Vec2>; 3],
    pub normals: [Option<Vec3>; 3],
    pub colors: [Option<Vec3>; 3],
    pub material: i32,
    /// Whether it is of one face with the triangle added before it.
    pub goes_on: bool,
}

impl Default for CornerData {
    fn default() -> CornerData {
        CornerData { uvs: [None; 3], normals: [None; 3], colors: [None; 3], material: -1, goes_on: false }
    }
}

/// Collects triangles as a parser finds them (raw.ts MeshBuilder).
pub struct RawBuilder<'a> {
    what: &'a str,
    /// Bounds the triangles held too, should a parser's count come out below what the file gives.
    limit: &'a TriangleLimit<'a>,
    mesh: RawMesh,
    material_ids: HashMap<String, i32>,
}

impl<'a> RawBuilder<'a> {
    /// `tris`, the count the limit let through; `uvs`, whether the file has any.
    pub fn new(what: &'a str, limit: &'a TriangleLimit<'a>, wants: MeshWants, tris: usize, uvs: bool) -> RawBuilder<'a> {
        // A count too large for the memory is not refused here: the file may be refused for what it holds first.
        fn room<T>(tris: usize) -> Vec<T> {
            let mut v = vec![];
            v.try_reserve_exact(tris).unwrap_or_default();
            v
        }
        let mesh = RawMesh { pos: room(tris), uv: uvs.then(|| room(tris)), material: room(tris), materials: vec![], normal: wants.normals.then(|| room(tris)), color: wants.colors.then(|| room(tris)), goes_on: vec![], bent: 0 };
        RawBuilder { what, limit, mesh, material_ids: HashMap::new() }
    }

    /// The index of a material, numbered in the order they are first asked for.
    pub fn material_id(&mut self, name: &str) -> i32 {
        if let Some(id) = self.material_ids.get(name) {
            return *id;
        }
        let id = self.mesh.materials.len() as i32;
        self.material_ids.insert(name.to_owned(), id);
        self.mesh.materials.push(name.to_owned());
        id
    }

    /// Adds a triangle, its corners in the file's winding; `place` names it in a refusal.
    pub fn tri(&mut self, corners: [Vec3; 3], more: &CornerData, place: &dyn Fn() -> String) -> Result<(), SohError> {
        hold(self.limit, (self.count() + 1) as f64)?;
        let no = |why: &str| Err(import_error(self.what, &format!("{} has {why}", place())));
        if let Some(bad) = corners.iter().flatten().find(|x| !x.is_finite()) {
            return no(&format!("a coordinate that is not a finite number ({})", to_js_string(*bad)));
        }
        let uvs = each(more.uvs, Option::unwrap_or_default);
        // A UV that isn't finite would be written as such; it is the file's fault, so it is refused like a position.
        if !uvs.iter().flatten().all(|x| x.is_finite()) {
            return no("a texture coordinate that is not a finite number");
        }
        let mut normals = each(more.normals, Option::unwrap_or_default);
        if self.mesh.normal.is_some() {
            for n in &mut normals {
                if !n.iter().all(|x| x.is_finite()) {
                    return no("a normal that is not a finite number");
                }
                let l = hypot3(n[0], n[1], n[2]);
                // A normal of no length (or none) is left as 0, 0, 0: the importer smooths that corner.
                *n = if l > 0.0 && l.is_finite() { each(*n, |x| x / l + 0.0) } else { [0.0; 3] };
            }
        }
        let colors = each(more.colors, Option::unwrap_or_default);
        if self.mesh.color.is_some() && !colors.iter().flatten().all(|x| x.is_finite()) {
            return no("a vertex color that is not a finite number");
        }
        let m = &mut self.mesh;
        m.pos.push(corners);
        m.material.push(more.material);
        if let Some(l) = &mut m.uv {
            l.push(uvs);
        }
        if let Some(l) = &mut m.normal {
            l.push(normals);
        }
        if let Some(l) = &mut m.color {
            l.push(colors);
        }
        if more.goes_on || !m.goes_on.is_empty() {
            // Written down from the first one on; a byte a triangle.
            if m.goes_on.is_empty() {
                m.goes_on.try_reserve_exact(m.pos.capacity()).unwrap_or_default();
            }
            m.goes_on.resize(m.pos.len() - 1, false);
            m.goes_on.push(more.goes_on);
        }
        Ok(())
    }

    /// Notes a polygon split because it bends.
    pub fn bent(&mut self) {
        self.mesh.bent += 1;
    }

    pub fn count(&self) -> usize {
        self.mesh.pos.len()
    }

    /// The mesh; refused when it has no triangles.
    pub fn finish(self) -> Result<RawMesh, SohError> {
        if self.count() == 0 {
            return Err(import_error(self.what, "it has no triangles to import (no faces, or only points and lines)"));
        }
        Ok(self.mesh)
    }
}

/// Whether a character is white space as JavaScript's `\s` takes it: the blanks the text formats' tokens are split on, by
/// the triangle counts and the parsers alike.
pub fn is_blank(c: char) -> bool {
    is_js_whitespace(c)
}

/// The text of a file as TextDecoder reads it: no byte order mark, and U+FFFD for what isn't UTF-8.
pub fn text_of(data: &[u8]) -> std::borrow::Cow<'_, str> {
    String::from_utf8_lossy(data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data))
}

/// A decoded text file read a line at a time, with no copy of a line: the lines `split(/\r\n|\n|\r/)` gives, in order, so a
/// file that ends in a line break ends with an empty line. The triangle counts and their parsers all read through this and
/// Tokens, so a count can't see other lines or tokens than its parse.
pub struct TextLines<'a> {
    rest: Option<&'a str>,
    /// The current line.
    pub text: &'a str,
    /// Its number, from 1.
    pub line: u32,
    /// A line break ends it, so another line follows.
    pub broken: bool,
}

impl<'a> TextLines<'a> {
    pub fn new(src: &'a str) -> TextLines<'a> {
        TextLines { rest: Some(src), text: "", line: 0, broken: false }
    }

    /// Goes on to the next line; false past the last.
    pub fn next_line(&mut self) -> bool {
        let Some(s) = self.rest else { return false };
        self.line += 1;
        let end = s.bytes().position(|b| b == b'\n' || b == b'\r');
        self.broken = end.is_some();
        let end = end.unwrap_or(s.len());
        self.text = &s[..end];
        self.rest = self.broken.then(|| {
            let after = &s[end..];
            after.strip_prefix("\r\n").unwrap_or(&after[1..])
        });
        true
    }
}

/// A statement's tokens: the runs of characters that aren't blanks. `count` and `first` are always kept; the tokens
/// themselves go in `list`, up to `keep` of them, so a hostile line of millions of tokens costs no memory past what a parser
/// needs (it refuses on `count`).
pub struct Tokens<'a> {
    keep: usize,
    pub count: usize,
    pub first: &'a str,
    pub list: Vec<&'a str>,
}

impl<'a> Tokens<'a> {
    pub fn new(keep: usize) -> Tokens<'a> {
        Tokens { keep, count: 0, first: "", list: vec![] }
    }

    pub fn clear(&mut self) {
        self.count = 0;
        self.first = "";
        self.list.clear();
    }

    fn add(&mut self, token: &'a str) {
        if self.count == 0 {
            self.first = token;
        }
        if self.count < self.keep {
            self.list.push(token);
        }
        self.count += 1;
    }

    /// Reads the tokens of a line, up to the first `stop` byte (an ASCII one) if given; whether it was met.
    pub fn read(&mut self, text: &'a str, stop: Option<u8>) -> bool {
        let b = text.as_bytes();
        let (mut i, mut start) = (0, None);
        while i < b.len() {
            let c = b[i];
            // The common ASCII is decided by its byte; any other character is read whole.
            let (blank, width) = if c < 0x80 {
                (c == b' ' || (0x09..=0x0d).contains(&c), 1)
            } else {
                let c = text[i..].chars().next().unwrap_or(' ');
                (is_blank(c), c.len_utf8())
            };
            let stopped = Some(c) == stop;
            if !(blank || stopped) {
                start = start.or(Some(i));
            } else if let Some(s) = start.take() {
                self.add(&text[s..i]);
            }
            if stopped {
                return true;
            }
            i += width;
        }
        if let Some(s) = start {
            self.add(&text[s..]);
        }
        false
    }
}

/// The parsers' default: MAX_TRIANGLES.
pub fn hard_limit(what: &str) -> TriangleLimit<'_> {
    TriangleLimit {
        max: MAX_TRIANGLES,
        refuse: Box::new(move |count, at_least| {
            let (at_least, count, most) = (if at_least { "at least " } else { "" }, to_locale_en_us(count, 0, 3), to_locale_en_us(MAX_TRIANGLES, 0, 3));
            import_error(what, &format!("it holds {at_least}{count} triangles, past the {most} this importer reads; reduce it first"))
        }),
    }
}

/// Refuses, through `limit`, a file whose count passes it.
pub fn admit(limit: &TriangleLimit<'_>, count: f64) -> Result<(), SohError> {
    if count > limit.max { Err((limit.refuse)(count, false)) } else { Ok(()) }
}

/// The backstop, kept as a parser stores what it reads (OBJ faces, STL facet corners, triangles here): refuses, through
/// `limit`, as soon as `stored` (the triangles those will give) passes it, so no file builds past the limit whatever its
/// early count said.
pub fn hold(limit: &TriangleLimit<'_>, stored: f64) -> Result<(), SohError> {
    if stored > limit.max { Err((limit.refuse)(stored, true)) } else { Ok(()) }
}

/// The refusal for a file that can't be imported: "can't import the OBJ file: line 3: ...".
pub fn import_error(what: &str, problem: &str) -> SohError {
    SohError::new(format!("can't import the {what} file: {problem}"))
}

/// A decimal number, optionally with an exponent: `/^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$/`.
fn is_decimal(tok: &str) -> bool {
    let b = tok.as_bytes();
    let digits = |mut i: usize| {
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        i
    };
    let from = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let whole = digits(from);
    let mut i = whole;
    let mut any = whole > from;
    if b.get(i) == Some(&b'.') {
        let end = digits(i + 1);
        any |= end > i + 1;
        i = end;
    }
    if any && matches!(b.get(i), Some(b'e' | b'E')) {
        let from = i + 1 + usize::from(matches!(b.get(i + 1), Some(b'+' | b'-')));
        let end = digits(from);
        any = end > from;
        i = end;
    }
    any && i == b.len()
}

/// A number written in a text format (OBJ, ASCII STL). Refuses, `place` first, text that isn't one ('nan', 'inf' and
/// overflowing ones are "not a finite number").
pub fn parse_number(tok: &str, what: &str, place: &dyn Fn() -> String, name: &str) -> Result<f64, SohError> {
    let no = |why: &str| Err(import_error(what, &format!("{}: {name} '{tok}' is not a {why}", place())));
    if !is_decimal(tok) {
        let word = tok.strip_prefix(['+', '-']).unwrap_or(tok);
        return if ["nan", "inf", "infinity"].iter().any(|w| word.eq_ignore_ascii_case(w)) { no("finite number") } else { no("number") };
    }
    match tok.parse::<f64>() {
        Ok(x) if x.is_finite() => Ok(x),
        _ => no("finite number"),
    }
}

/// One triangle of a cut polygon: its corners' places in the polygon, in the polygon's own winding; and whether it is of one
/// face with the triangle before it.
pub type CutTri = ([u32; 3], bool);

/// Cuts a polygon into triangles between its own corners, and says whether it was split because it bends. In this order:
/// - three or four corners are one face, however they bend (FACES.md: four corners bend and never fold). A concave quad is
///   cut inside itself, any other from its first corner, as most tools do;
/// - more, of any number and shape, are cut by the core's own cutter (`cut_flat`), concave outlines inside themselves. One
///   that comes back to a corner, as a hole joined to the outline by a double edge does, is cut like any other;
/// - `flat`, when given, is how far off its plane a corner may be. A polygon that bends by more is split where it bends, each
///   flat side a face of its own (`flat_side`); where no flat side of four corners is found, it is loose triangles;
/// - one that has no clear plane, or whose outline crosses itself, is a fan from its first corner, in loose triangles, as most
///   importers do.
///
/// Past MAX_CDT_POINTS corners a convex polygon is the fan from its first corner, and any other is refused, `place` first: a
/// fan would put triangles outside its outline.
pub fn cut_polygon(ps: &[Vec3], flat: Option<f64>, what: &str, place: &dyn Fn() -> String, out: &mut Vec<CutTri>) -> Result<bool, SohError> {
    let n = ps.len();
    let fan = |one: bool| (0..n as u32 - 2).map(move |k| ([0, k + 1, k + 2], one && k > 0));
    if n < 4 {
        out.extend(fan(false));
        return Ok(false);
    }
    if n == 4 {
        out.extend(cut_quad(ps).into_iter().zip([false, true]));
        return Ok(false);
    }
    let Some(plane) = fitted_plane(ps).filter(|p| p.n.iter().all(|x| x.is_finite())) else {
        out.extend(fan(false));
        return Ok(false);
    };
    let bends = flat.is_some_and(|f| !(plane.off <= f));
    if n > MAX_CDT_POINTS {
        if is_convex(&in_plane(ps, &plane.n)) {
            out.extend(fan(!bends));
            return Ok(bends);
        }
        return Err(import_error(
            what,
            &format!(
                "{}: a concave polygon of {} corners; one of more than {} corners is cut only when it is convex. Cut it into smaller faces in the modeler first.",
                place(),
                to_locale_en_us(n as f64, 0, 3),
                to_locale_en_us(MAX_CDT_POINTS as f64, 0, 3)
            ),
        ));
    }
    let whole: Vec<u32> = (0..n as u32).collect();
    match flat.filter(|_| bends) {
        Some(flat) => split_bent(ps, whole, flat, out),
        None => match cut_flat(ps, &whole, &plane.n) {
            Some(tris) => out.extend(one_face(tris)),
            None => out.extend(fan(false)),
        },
    }
    Ok(bends)
}

fn one_face(tris: Vec<[u32; 3]>) -> impl Iterator<Item = CutTri> {
    tris.into_iter().enumerate().map(|(k, t)| (t, k > 0))
}

/// A quad's two triangles: from its first corner, unless only the other diagonal lies inside it.
fn cut_quad(ps: &[Vec3]) -> [[u32; 3]; 2] {
    let first = [[0, 1, 2], [0, 2, 3]];
    let n = newell(ps);
    let faces_away = |[a, b, c]: [u32; 3]| {
        let [a, b, c] = [a, b, c].map(|i| &ps[i as usize]);
        !(dot(&cross(&sub(b, a), &sub(c, a)), &n) > 0.0)
    };
    let other = [[1, 2, 3], [0, 1, 3]];
    if first.into_iter().any(faces_away) && !other.into_iter().any(faces_away) { other } else { first }
}

/// Places in the plane square to `n`, seen from the side `n` points to, from the first of them, so far from the origin they
/// keep their digits.
fn in_plane(ps: &[Vec3], n: &Vec3) -> Vec<Vec2> {
    let axes = plane_axes(n);
    ps.iter().map(|p| { let d = sub(p, &ps[0]); axes.each_ref().map(|e| dot(&d, e)) }).collect()
}

/// Whether no corner turns clockwise and the outline goes round once (a star's goes round twice or more).
fn is_convex(xy: &[Vec2]) -> bool {
    let n = xy.len();
    let mut turn = 0.0;
    for i in 0..n {
        let (a, b, c) = (&xy[(i + n - 1) % n], &xy[i], &xy[(i + 1) % n]);
        let cr = orient(a, b, c);
        if cr < 0.0 {
            return false;
        }
        turn += atan2(cr, (b[0] - a[0]) * (c[0] - b[0]) + (b[1] - a[1]) * (c[1] - b[1]));
    }
    (turn - 2.0 * PI).abs() < 1e-6
}

/// How far counterclockwise the way from `p` to `b` is from the way from `p` to `a`: above 0, and a whole turn when they are one.
fn turn_from(p: &Vec2, a: &Vec2, b: &Vec2) -> f64 {
    let (u, v) = ([a[0] - p[0], a[1] - p[1]], [b[0] - p[0], b[1] - p[1]]);
    let t = atan2(u[0] * v[1] - u[1] * v[0], u[0] * v[0] + u[1] * v[1]);
    if t > 0.0 { t } else { t + 2.0 * PI }
}

/// The triangles of a flat polygon whose corners are `ring`, places in `ps`, counterclockwise about `n`. None when its outline
/// crosses itself, runs the same way twice along a side, or has no area. The corners' places decide between equal cuts, not
/// where the polygon begins.
fn cut_flat(ps: &[Vec3], ring: &[u32], n: &Vec3) -> Option<Vec<[u32; 3]>> {
    let len = ring.len();
    let next = |c: usize| (c + 1) % len;
    // Each place once: an outline may come back to one.
    let at = |c: usize| ps[ring[c] as usize].map(|x| x + 0.0);
    let mut order: Vec<usize> = (0..len).collect();
    order.sort_by(|a, b| {
        let (p, q) = (at(*a), at(*b));
        p[0].total_cmp(&q[0]).then(p[1].total_cmp(&q[1])).then(p[2].total_cmp(&q[2])).then(a.cmp(b))
    });
    let (mut point_of, mut places) = (vec![0u32; len], Vec::<Vec3>::with_capacity(len));
    for c in order {
        let p = at(c);
        if places.last() != Some(&p) {
            places.push(p);
        }
        point_of[c] = places.len() as u32 - 1;
    }
    if places.len() < 3 {
        return None;
    }
    let xy = in_plane(&places, n);
    let mut sides: Vec<[u32; 2]> = (0..len).map(|c| [point_of[c], point_of[next(c)]]).filter(|[a, b]| a != b).collect();
    sides.sort_unstable();
    if sides.windows(2).any(|w| w[0] == w[1]) {
        return None;
    }
    let is_side = |a: u32, b: u32| sides.binary_search(&[a, b]).is_ok();
    let cut = triangulate(&xy, &sides, "").ok()?.tris;
    // Inside is what lies left of a side, and what is reached from there without crossing one.
    let mut by_edge: Vec<([u32; 2], u32)> = cut.iter().enumerate().flat_map(|(i, t)| (0..3).map(move |k| ([t[k], t[(k + 1) % 3]], i as u32))).collect();
    by_edge.sort_unstable();
    let left_of = |a: u32, b: u32| by_edge.binary_search_by_key(&[a, b], |e| e.0).ok().map(|k| by_edge[k].1 as usize);
    let mut inside: Vec<Option<bool>> = vec![None; cut.len()];
    let mut todo = vec![];
    // Whether that is no other answer than before.
    let mark = |inside: &mut [Option<bool>], todo: &mut Vec<usize>, i: usize, yes: bool| {
        let was = inside[i].replace(yes);
        if was.is_none() {
            todo.push(i);
        }
        was.is_none_or(|w| w == yes)
    };
    for &[a, b] in &sides {
        // A side the triangles don't have was crossed by another, or runs through a corner.
        let left = left_of(a, b)?;
        if !mark(&mut inside, &mut todo, left, true) || !left_of(b, a).is_none_or(|i| mark(&mut inside, &mut todo, i, is_side(b, a))) {
            return None;
        }
    }
    // What is outside is walked too, so that an outline that crosses itself shows.
    while let Some(i) = todo.pop() {
        let (t, yes) = (cut[i], inside[i] == Some(true));
        for (a, b) in (0..3).map(|k| (t[k], t[(k + 1) % 3])).filter(|(a, b)| !is_side(*a, *b) && !is_side(*b, *a)) {
            if !left_of(b, a).is_none_or(|j| mark(&mut inside, &mut todo, j, yes)) {
                return None;
            }
        }
    }
    let kept: Vec<usize> = (0..cut.len()).filter(|i| inside[*i] == Some(true)).collect();
    if kept.is_empty() {
        return None;
    }
    // Each point's corners: more than one where the outline comes back to it, and then the one the triangle lies between
    // the two sides of.
    let mut corners: Vec<(u32, usize)> = point_of.iter().enumerate().map(|(c, p)| (*p, c)).collect();
    corners.sort_unstable();
    let corner = |p: u32, toward: &Vec2| {
        let mine = &corners[corners.partition_point(|c| c.0 < p)..corners.partition_point(|c| c.0 <= p)];
        let beside = |c: usize, step: usize| {
            let mut k = (c + step) % len;
            while point_of[k] == p {
                k = (k + step) % len;
            }
            &xy[point_of[k] as usize]
        };
        let has = |c: usize| {
            let (here, after) = (&xy[p as usize], beside(c, 1));
            turn_from(here, after, toward) < turn_from(here, after, beside(c, len - 1))
        };
        let c = if mine.len() == 1 { mine[0].1 } else { mine.iter().map(|m| m.1).find(|c| has(*c)).unwrap_or(mine[0].1) };
        ring[c]
    };
    Some(kept.into_iter().map(|i| cut[i].map(|p| corner(p, &middle(&cut[i], &xy)))).collect())
}

/// A polygon that bends by more than `flat`, split into its flat sides. The largest goes first; what it leaves beside it are
/// polygons too, each over a line between two of its corners, and are split the same way.
fn split_bent(ps: &[Vec3], whole: Vec<u32>, flat: f64, out: &mut Vec<CutTri>) {
    let mut todo = vec![whole];
    while let Some(ring) = todo.pop() {
        let at: Vec<Vec3> = ring.iter().map(|c| ps[*c as usize]).collect();
        if ring.len() < 5 {
            let quad = if ring.len() == 4 { cut_quad(&at).to_vec() } else { vec![[0, 1, 2]] };
            out.extend(one_face(quad.into_iter().map(|t| t.map(|k| ring[k as usize])).collect()));
            continue;
        }
        let plane = fitted_plane(&at);
        if let Some(p) = &plane {
            if p.off <= flat {
                if let Some(tris) = cut_flat(ps, &ring, &p.n) {
                    out.extend(one_face(tris));
                    continue;
                }
            } else if let Some(side) = flat_side(&at, &p.n, flat) {
                for (k, &a) in side.iter().enumerate() {
                    let b = side[(k + 1) % side.len()];
                    let far = (b + ring.len() - a) % ring.len();
                    if far > 1 {
                        todo.push((0..=far).map(|j| ring[(a + j) % ring.len()]).collect());
                    }
                }
                todo.push(side.into_iter().map(|k| ring[k]).collect());
                continue;
            }
        }
        let loose = plane.and_then(|p| cut_flat(ps, &ring, &p.n)).unwrap_or_else(|| (0..ring.len() - 2).map(|k| [ring[0], ring[k + 1], ring[k + 2]]).collect());
        out.extend(loose.into_iter().map(|t| (t, false)));
    }
}

/// At most how many corners the planes tried in `flat_side` begin at. A choice, for the time of a large outline.
const PLANES_FROM: usize = 128;

/// The most corners of a bent outline that lie in one plane within `flat` and can be cut off along lines inside it: their
/// places, ascending. None when no four do. The planes tried go through three corners, near each other and far apart, each
/// then fitted to all the corners it holds.
fn flat_side(at: &[Vec3], n: &Vec3, flat: f64) -> Option<Vec<usize>> {
    let len = at.len();
    let xy = in_plane(at, n);
    let mut best: Vec<usize> = vec![];
    let steps = || std::iter::successors(Some(1), |s| Some(s * 2)).take_while(|s| 2 * s < len).chain([len / 3]);
    for (i, s) in (0..len).step_by(len.div_ceil(PLANES_FROM)).flat_map(|i| steps().map(move |s| (i, s))) {
        let mut held = vec![i, (i + s) % len, (i + 2 * s) % len];
        let mut plane = None;
        for _ in 0..3 {
            plane = fitted_plane(&held.iter().map(|k| at[*k]).collect::<Vec<_>>());
            let Some(p) = &plane else { break };
            held = (0..len).filter(|k| p.above(&at[*k]).abs() <= flat).collect();
        }
        // The plane of what is held in the end, which has to hold it, and face the way the outline does.
        if plane.is_none() || held.len() < 4 || held.len() <= best.len() || held.len() == len {
            continue;
        }
        let holds = fitted_plane(&held.iter().map(|k| at[*k]).collect::<Vec<_>>()).is_some_and(|p| p.off <= flat && dot(&p.n, n) > 0.0);
        if holds && held.iter().enumerate().all(|(k, a)| line_inside(&xy, *a, held[(k + 1) % held.len()])) {
            best = held;
        }
    }
    Some(best).filter(|b| !b.is_empty())
}

/// Whether the line between corners `a` and `b` of an outline is one of its sides, or lies inside it and crosses none.
fn line_inside(xy: &[Vec2], a: usize, b: usize) -> bool {
    let len = xy.len();
    if (a + 1) % len == b {
        return true;
    }
    let (p, q) = (&xy[a], &xy[b]);
    let after = &xy[(a + 1) % len];
    if !(turn_from(p, after, q) < turn_from(p, after, &xy[(a + len - 1) % len])) {
        return false;
    }
    !(0..len).any(|k| {
        let l = (k + 1) % len;
        let (c, d) = (&xy[k], &xy[l]);
        ![k, l].iter().any(|x| *x == a || *x == b) && orient(p, q, c) * orient(p, q, d) < 0.0 && orient(c, d, p) * orient(c, d, q) < 0.0
    })
}

/// A polygon's triangles alone, as places in `ps` in the polygon's own winding (`cut_polygon`).
pub fn triangulate_polygon(ps: &[Vec3], what: &str, place: &dyn Fn() -> String) -> Result<Vec<[u32; 3]>, SohError> {
    let mut out = vec![];
    cut_polygon(ps, None, what, place, &mut out)?;
    Ok(out.into_iter().map(|t| t.0).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(ps: &[Vec3], flat: f64) -> (Vec<CutTri>, bool) {
        let mut out = vec![];
        let bent = cut_polygon(ps, Some(flat), "OBJ", &|| "line 1".to_owned(), &mut out).unwrap_or_else(|e| panic!("{}", e.message));
        (out, bent)
    }

    /// Each triangle's area along z: all above 0 when none is outside or turned over.
    fn areas(ps: &[Vec3], tris: &[CutTri]) -> Vec<f64> {
        tris.iter().map(|(t, _)| { let [a, b, c] = t.map(|k| [ps[k as usize][0], ps[k as usize][1]]); orient(&a, &b, &c) / 2.0 }).collect()
    }

    #[test]
    fn a_concave_polygon_of_any_size_is_cut_inside_itself_as_one_face() {
        // A comb of 40 teeth, half as wide as their gaps are apart, 65 units out.
        let mut ps: Vec<Vec3> = vec![[65.0, 64.0, 65.0], [145.0, 64.0, 65.0]];
        for k in (0..40).rev() {
            let x = 65.0 + 2.0 * f64::from(k);
            ps.extend([[x + 2.0, 65.0, 65.0], [x + 1.0, 65.0, 65.0], [x + 1.0, 75.0, 65.0], [x, 75.0, 65.0]]);
        }
        let (tris, bent) = cut(&ps, 1e-3);
        let a = areas(&ps, &tris);
        assert!(!bent && tris.len() == ps.len() - 2 && a.iter().all(|x| *x > -1e-9), "{a:?}");
        assert!((a.iter().sum::<f64>() - (80.0 + 400.0)).abs() < 1e-6);
        assert!(tris.iter().enumerate().all(|(k, t)| t.1 == (k > 0)));
    }

    #[test]
    fn a_polygon_is_split_where_it_bends() {
        // A sheet of six corners folded between its second and fifth; then with two corners across from each other lifted.
        let fold = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [4.0, 0.0, 1.0], [4.0, 3.0, 1.0], [2.0, 3.0, 0.0], [0.0, 3.0, 0.0]];
        let (tris, bent) = cut(&fold, 1e-3);
        assert!(bent && tris.len() == 4 && tris.iter().filter(|t| !t.1).count() == 2);
        assert!(tris.iter().all(|(t, _)| t.iter().all(|k| [1, 2, 3, 4].contains(k)) || t.iter().all(|k| [0, 1, 4, 5].contains(k))));
        let lifted = [[1.0, 0.0, 0.0], [3.0, 0.0, 0.0], [4.0, 1.0, 1.0], [4.0, 3.0, 0.0], [3.0, 4.0, 0.0], [1.0, 4.0, 0.0], [0.0, 3.0, 1.0], [0.0, 1.0, 0.0]];
        let (tris, _) = cut(&lifted, 1e-3);
        // The flat middle of six corners, and a triangle for each lifted one.
        assert!(tris.len() == 6 && tris.iter().filter(|t| !t.1).count() == 3);
    }

    #[test]
    fn a_hole_joined_by_a_double_edge_is_left_open_and_its_corners_told_apart() {
        let square = |lo: f64, hi: f64| [[lo, lo, 0.0], [hi, lo, 0.0], [hi, hi, 0.0], [lo, hi, 0.0]];
        let (o, i) = (square(0.0, 4.0), square(1.0, 3.0));
        // Round the outside, in to the hole, round it the other way, and back.
        let ps = [o[0], o[1], o[2], o[3], o[0], i[0], i[3], i[2], i[1], i[0]];
        let (tris, _) = cut(&ps, 1e-3);
        let a = areas(&ps, &tris);
        assert!(tris.len() == 8 && a.iter().all(|x| *x > 0.0) && (a.iter().sum::<f64>() - 12.0).abs() < 1e-9);
        // Every corner is used, and those of the double edge each on their own side of it.
        assert!((0..10).all(|k| tris.iter().any(|(t, _)| t.contains(&k))));
    }
}

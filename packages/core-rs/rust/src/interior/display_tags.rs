// SPDX-License-Identifier: MIT
//! The parts of a ship that ask for a mod's display, by a tag in their group name. The rules and their words are the mod API's own
//! (github.com/ShadowVolt/drydock-mods, api/manifest.md, Tags), and the hook in the game goes by the same: whatever is changed here is changed there. The
//! examples are the API's `cases/tags.json`, copied to display_tags.json beside this file; a test of the app holds the copy to the original where that is there.
//!
//! A ship can have thousands of parts and 60 MB: only the group names are looked at (`may_have_tag`, which copies nothing), and the faces of a part with a tag alone.

use crate::build::rooms::group_units;
use crate::checks::data::sys;
use crate::checks::report::live;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::part_types::MESH;
use crate::format::parts::{Part, PartId};
use crate::geometry::rasterise::part_faces;
use crate::js::jsmath::cos;
use crate::model::mat4::Mat4;
use crate::vec3::{add, add_scaled, cross, cross2, dot, length, scale, sub, Vec2, Vec3};
use std::collections::BTreeMap;

/// How far a corner may lie from the plane they are all nearest to, in feet, and how much of its rectangle the part must fill.
pub const FLAT_FT: f64 = 0.01;
pub const FILLS: f64 = 0.99;
/// How far from level the face of a hologram, or of a display that rises, may be, in degrees.
pub const LEVEL_DEGREES: f64 = 2.0;

/// The kinds that the mods here have, and whether each is a hologram.
pub type Kinds = BTreeMap<String, bool>;

named! {
    /// Why a part with a tag shows nothing.
    pub enum Refused {
        Version = "version",
        Form = "form",
        Pack = "pack",
        Kind = "kind",
        /// Not a Mesh: no plain piece of hull.
        Other = "other",
        Unpainted = "unpainted",
        Bent = "bent",
        Outline = "outline",
        Tilted = "tilted",
        /// The ship has as many displays as can be live already. Whoever knows where the viewer is says it (the page's preview/mod-displays.ts), as the nearest go first: never here.
        Many = "many",
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Tag {
    pub version: u32,
    /// Of a tag of a pack's own.
    pub pack: Option<String>,
    pub kind: String,
    /// 0 for none.
    pub look: u32,
    pub high: bool,
    pub scale100: u32,
    /// Raise height above the face in tenths of a foot (`-f<2-3 digits>`, 0 for none; API 1.2).
    pub raise_10: u32,
    /// Force hologram presentation (`-holo`; API 1.2).
    pub holo: bool,
    /// It rises out of its plate, so its face has to be level, whatever its kind.
    pub up: bool,
}

/// What a group name comes to. `Refused` has the tag as far as it could be read, for the words that name its kind or pack.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Asks {
    Nothing,
    For(Tag),
    Refused(Refused, Option<Tag>),
}

/// A display's face. `to_ship`: from the face's frame, in feet: its middle is 0, x goes to the right for one who looks at it, y up by the direction of its texture, z out
/// of it. The display's own frame, which its scene is drawn in, is this one; or for a hologram and for one that rises (`level`) the place of it with the axes of the ship.
#[derive(Clone, PartialEq, Debug)]
pub struct Face {
    pub to_ship: Mat4,
    /// Its sides along x and y of its frame.
    pub width_ft: f64,
    pub height_ft: f64,
    pub level: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Tagged {
    pub part: PartId,
    pub asks: Asks,
    /// None where it is refused.
    pub face: Option<Face>,
}

/// Display pack IDs reserved for API 1.1+ effect and custom tag namespaces.
pub const RESERVED_DISPLAY_PACKS: [&str; 5] = ["anim", "light", "model", "x", "sys"];

/// Canonical `#osm1-x-sys-<key>` marker tag prefix.
pub const SYSTEM_MARKER_TAG_PREFIX: &str = "#osm1-x-sys-";

/// All 9 canonical system marker keys mapped to `checks::data::sys::*`.
pub const CANONICAL_SYSTEM_MARKERS: [(&str, u8); 9] = [
    ("power", sys::POWER_PLANT),
    ("shields", sys::SHIELD),
    ("capacitor", sys::CAPACITOR),
    ("maneuver", sys::MANEUVER_DRIVE),
    ("sensors", sys::SENSOR),
    ("life_support", sys::LIFE_SUPPORT),
    ("fuel", sys::FUEL),
    ("hold", sys::HOLD),
    ("ftl", sys::FTL_DRIVE),
];

/// Maps a canonical system marker key (e.g. `"power"`, `"life_support"`) to its `sys::*` id.
pub fn system_id_for_marker_key(key: &str) -> Option<u8> {
    CANONICAL_SYSTEM_MARKERS.iter().find(|(k, _)| *k == key).map(|(_, id)| *id)
}

/// Extracts a canonical system marker key from a part's group string if it contains `#osm1-x-sys-<key>`.
pub fn system_marker_key_of_group(group: &str) -> Option<&'static str> {
    for raw in group.split_whitespace() {
        let tok = raw.trim_end_matches(|c| matches!(c, ',' | ';' | ')'));
        if let Some(key) = tok.strip_prefix(SYSTEM_MARKER_TAG_PREFIX) {
            if let Some((canonical, _)) = CANONICAL_SYSTEM_MARKERS.iter().find(|(k, _)| *k == key) {
                return Some(*canonical);
            }
        }
    }
    None
}

/// True if `tok` begins with `#osd` or `#osm` (ASCII case-insensitive).
fn is_mod_tag_prefix(tok: &str) -> bool {
    let b = tok.as_bytes();
    b.len() >= 4
        && b[0] == b'#'
        && (b[1] | 0x20) == b'o'
        && (b[2] | 0x20) == b's'
        && matches!(b[3] | 0x20, b'd' | b'm')
}

/// Splits a part's `header.group` into `(room_prefix, trailing_mod_tags)`, peeling off trailing
/// whitespace-separated tokens starting with `#osd` or `#osm` (case-insensitive). Both returned
/// slices borrow directly from `group` without allocating.
pub fn split_room_and_mod_tags(group: &str) -> (&str, &str) {
    let mut end = group.trim_end().len();
    let mut tag_start = end;
    while end > 0 {
        let mut start = end;
        while start > 0 {
            let ch = group[..start].chars().next_back().unwrap();
            if ch.is_whitespace() {
                break;
            }
            start -= ch.len_utf8();
        }
        let tok = &group[start..end];
        if is_mod_tag_prefix(tok) {
            tag_start = start;
            end = group[..start].trim_end().len();
        } else {
            break;
        }
    }
    let suffix = group[tag_start..].trim_end();
    let prefix = if suffix.is_empty() { group.trim_end() } else { group[..tag_start].trim_end() };
    (prefix, suffix)
}

/// Rejoins a room prefix and trailing mod tag suffix with a single space when both are non-empty.
pub fn join_room_and_mod_tags(room: &str, mod_tags: &str) -> String {
    if room.is_empty() {
        mod_tags.to_owned()
    } else if mod_tags.is_empty() {
        room.to_owned()
    } else {
        format!("{room} {mod_tags}")
    }
}

/// Valid display/model pack ID: `^[a-z][a-z0-9]{1,39}$` (no hyphens).
fn valid_display_pack_id(id: &str) -> bool {
    let b = id.as_bytes();
    (2..=40).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// Valid display-pack kind: `^[a-z][a-z0-9_]{0,31}$` (no hyphens).
fn valid_display_pack_kind(kind: &str) -> bool {
    let b = kind.as_bytes();
    (1..=32).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

/// Whether `kinds` registers a display pack tag `(pack, kind)` and whether it is a hologram.
fn lookup_pack_kind(kinds: &Kinds, pack: &str, kind: &str) -> Option<bool> {
    kinds
        .get(&format!("{pack}:{kind}"))
        .or_else(|| kinds.get(&format!("{pack}-{kind}")))
        .copied()
}

/// Whether the name could hold a tag at all: `#osd` or `#osm` in it, in any case.
pub fn may_have_tag(group: &[u16]) -> bool {
    let Some(first) = starts(group) else { return false };
    // Fast check: if the only matches are reserved API 1.1+ effect/custom tokens, return false.
    let s = String::from_utf16_lossy(&group[first..]);
    let mut rest = s.as_str();
    while let Some(at) = starts_str(rest) {
        let found = &rest[at..];
        let (start, after) = found.split_at(4);
        let is_osm = start == "#osm";
        let tok_end = after
            .find(|c: char| !(c.is_alphanumeric() || c == '-' || (is_osm && c == '_')))
            .unwrap_or(after.len());
        let tok_rest = &after[..tok_end];
        if is_osm && is_effect_token(tok_rest) {
            rest = &after[tok_end..];
            continue;
        }
        return true;
    }
    false
}

fn is_effect_token(rest: &str) -> bool {
    rest.starts_with("1-anim-")
        || rest.starts_with("1-light-")
        || rest.starts_with("1-model-")
        || rest.starts_with("1-x-")
        || matches!(rest, "1-anim" | "1-light" | "1-model" | "1-x")
}

/// Where the first `#osd` or `#osm` is, in any case.
fn starts(group: &[u16]) -> Option<usize> {
    // A capital and its small letter differ in this bit alone.
    let is = |u: u16, c: u8| u | 0x20 == u16::from(c);
    group.windows(4).position(|w| w[0] == u16::from(b'#') && is(w[1], b'o') && is(w[2], b's') && (is(w[3], b'd') || is(w[3], b'm')))
}

fn starts_str(group: &str) -> Option<usize> {
    let b = group.as_bytes();
    let is = |c: u8, t: u8| c | 0x20 == t;
    b.windows(4).position(|w| w[0] == b'#' && is(w[1], b'o') && is(w[2], b's') && (is(w[3], b'd') || is(w[3], b'm')))
}

/// What a group name asks for, but for its face.
pub fn tag_of(group: &str, kinds: &Kinds) -> Asks {
    let mut scan = group;
    let (start, rest) = loop {
        let Some(at) = starts_str(scan) else { return Asks::Nothing };
        let found = &scan[at..];
        // The four characters are ASCII, and what belongs to a tag goes on to the first that is no letter, digit, hyphen (or underscore for `#osm` pack/custom tokens).
        let (start, after) = found.split_at(4);
        let is_osm = start == "#osm";
        let tok_end = after
            .find(|c: char| !(c.is_alphanumeric() || c == '-' || (is_osm && c == '_')))
            .unwrap_or(after.len());
        let rest = &after[..tok_end];
        if is_osm && is_effect_token(rest) {
            scan = &after[tok_end..];
            continue;
        }
        break (start, rest);
    };
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (version, rest) = rest.split_at(digits);
    if version.is_empty() {
        return Asks::Refused(Refused::Form, None);
    }
    let version = version.parse().unwrap_or(u32::MAX);
    let packs = match start {
        "#osd" => false,
        "#osm" => true,
        _ => return Asks::Refused(Refused::Form, None),
    };
    let valid_version = if packs { version == 1 } else { version == 1 || version == 2 };
    if !valid_version {
        return Asks::Refused(Refused::Version, Some(Tag { version, pack: None, kind: String::new(), look: 0, high: false, scale100: 100, raise_10: 0, holo: false, up: false }));
    }
    let Some(tag) = rest.strip_prefix('-').and_then(|rest| read(rest, packs, version)) else { return Asks::Refused(Refused::Form, None) };
    if let Some(pack) = &tag.pack {
        if RESERVED_DISPLAY_PACKS.contains(&pack.as_str()) {
            return Asks::Refused(Refused::Pack, Some(tag));
        }
        return if lookup_pack_kind(kinds, pack, &tag.kind).is_some() {
            Asks::For(tag)
        } else {
            Asks::Refused(Refused::Pack, Some(tag))
        };
    }
    if kinds.contains_key(&tag.kind) { Asks::For(tag) } else { Asks::Refused(Refused::Kind, Some(tag)) }
}

/// What stands behind the version, all of it:
/// - `#osd1-`: `<kind>[-<look>[h]][-z<size>][-up]` (frozen API 1.0/1.1)
/// - `#osd2-`: `<kind>[-<look>[h]][-z<size>][-f<raise>][-holo][-up]` (API 1.2)
/// - `#osm1-`: `<pack>-<kind>[-<look>[h]][-z<size>][-f<raise>][-holo][-up]` (API 1.2)
/// None for what isn't in that form.
fn read(rest: &str, packs: bool, version: u32) -> Option<Tag> {
    let all = |s: &str, ok: fn(&u8) -> bool| !s.is_empty() && s.bytes().all(|b| ok(&b));
    let number = |s: &str, long: std::ops::RangeInclusive<usize>| (long.contains(&s.len()) && all(s, u8::is_ascii_digit)).then(|| s.parse::<u32>().ok()).flatten();
    let mut words = rest.split('-').peekable();
    let pack = if packs { Some(words.next().filter(|w| valid_display_pack_id(w))?.to_owned()) } else { None };
    let kind = words
        .next()
        .filter(|w| if packs { valid_display_pack_kind(w) } else { all(w, u8::is_ascii_lowercase) })?
        .to_owned();
    let mut tag = Tag { version, pack, kind, look: 0, high: false, scale100: 100, raise_10: 0, holo: false, up: false };
    if let Some((look, high)) = words.peek().and_then(|w| Some((number(w.strip_suffix('h').unwrap_or(w), 1..=2)?, w.ends_with('h')))) {
        (tag.look, tag.high) = (look, high);
        words.next();
    }
    if let Some(size) = words.peek().and_then(|w| number(w.strip_prefix('z')?, 2..=3)) {
        if size < 10 {
            return None;
        }
        tag.scale100 = size;
        words.next();
    }
    if packs || version >= 2 {
        if let Some(raise) = words.peek().and_then(|w| number(w.strip_prefix('f')?, 2..=3)) {
            if raise < 1 {
                return None;
            }
            tag.raise_10 = raise;
            words.next();
        }
        tag.holo = words.next_if_eq(&"holo").is_some();
    }
    tag.up = words.next_if_eq(&"up").is_some();
    words.next().is_none().then_some(tag)
}

/// A triangle that can be seen, its corners as they are stored: clockwise seen from its front.
struct Tri {
    at: [Vec3; 3],
    uv: [Vec2; 3],
    /// Out of its front, twice its area long.
    front: Vec3,
}

/// The face of a tagged part, or why it can't be a display. `level`: it has to be, as a hologram or one that rises.
pub fn face_of(p: &Part, level: bool) -> Result<Result<Face, Refused>, SohError> {
    let Some(mesh) = part_faces(p).filter(|_| p.ty == MESH) else { return Ok(Err(Refused::Other)) };
    let pos = mesh.shape.pos.view();
    let mut tris: Vec<Tri> = vec![];
    for f in 0..mesh.faces() {
        // A face that is clear all through is there to be walked on or to be nothing.
        if decode_face_attr(mesh.attr(f))?.opacity.is_some_and(|o| !(o > 0.0)) {
            continue;
        }
        for t in mesh.tris(f) {
            let at = pos.tri(t).map(|p| *p);
            let front = cross(&sub(&at[2], &at[0]), &sub(&at[1], &at[0]));
            // One without an area shows nothing. A place that is no number gives none either.
            if length(&front) > 0.0 && length(&front).is_finite() {
                tris.push(Tri { at, uv: [0, 1, 2].map(|k| mesh.uv.at(3 * t + k)), front });
            }
        }
    }
    Ok(face_round(&tris, level))
}

/// The rectangle that the triangles fill, all in one plane.
fn face_round(tris: &[Tri], level: bool) -> Result<Face, Refused> {
    let twice: f64 = tris.iter().map(|t| length(&t.front)).sum();
    if tris.is_empty() || !(twice > 0.0) {
        return Err(Refused::Unpainted);
    }
    // Triangles that face other ways take from the sum: of a box nothing is left.
    let sum = tris.iter().fold([0.0; 3], |sum, t| add(&sum, &t.front));
    if length(&sum) < twice / 2.0 {
        return Err(Refused::Bent);
    }
    let front = scale(&sum, 1.0 / length(&sum));
    let corners = || tris.iter().flat_map(|t| t.at.iter());
    let from = tris[0].at[0];
    let (low, high) = span(corners(), &from, &front);
    if (high - low) / 2.0 > FLAT_FT || tris.iter().any(|t| dot(&t.front, &front) < 0.0) {
        return Err(Refused::Bent);
    }

    // The smallest rectangle round them has a side along one of their outline's.
    let (a, b) = axes_in(&front);
    let outline = outline_of(corners().map(|p| sub(p, &from)).map(|p| [dot(&p, &a), dot(&p, &b)]).collect());
    let mut best: Option<(f64, Vec3)> = None;
    for (i, p) in outline.iter().enumerate() {
        let q = &outline[(i + 1) % outline.len()];
        let along = add(&scale(&a, q[0] - p[0]), &scale(&b, q[1] - p[1]));
        if !(length(&along) > 1e-6) {
            continue;
        }
        let along = scale(&along, 1.0 / length(&along));
        let ([x0, x1], [y0, y1]) = (span_in(&outline, &a, &b, &along), span_in(&outline, &a, &b, &cross(&along, &front)));
        let area = (x1 - x0) * (y1 - y0);
        if best.is_none_or(|(least, _)| area < least * (1.0 - 1e-9)) {
            best = Some((area, along));
        }
    }
    let Some((area, along)) = best else { return Err(Refused::Outline) };
    if twice / 2.0 < FILLS * area {
        return Err(Refused::Outline);
    }
    let level_z = cos(LEVEL_DEGREES * std::f64::consts::PI / 180.0);
    if level && front[2] < level_z {
        return Err(Refused::Tilted);
    }

    // Which of its four sides is up: by the texture, else the ship's up, or the bow on a floor and a ceiling.
    let wish = texture_up(tris).map(|up| add_scaled(&up, &front, -dot(&up, &front))).filter(|up| length(up) > 1e-9);
    let wish = wish.map_or(if front[2].abs() >= level_z { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] }, |up| scale(&up, 1.0 / length(&up)));
    let across = cross(&along, &front);
    let up = [scale(&along, -1.0), across, scale(&across, -1.0)].into_iter().fold(along, |up, x| if dot(&x, &wish) > dot(&up, &wish) + 1e-9 { x } else { up });
    let right = cross(&up, &front);
    let ((x0, x1), (y0, y1)) = (span(corners(), &from, &right), span(corners(), &from, &up));
    let middle = [(&right, (x0 + x1) / 2.0), (&up, (y0 + y1) / 2.0), (&front, (low + high) / 2.0)].into_iter().fold(from, |at, (way, by)| add_scaled(&at, way, by));
    let row = |k: usize| [right[k], up[k], front[k], middle[k]].map(|x| x + 0.0); // no -0
    let ([a, b, c, d], [e, f, g, h], [i, j, k, l]) = (row(0), row(1), row(2));
    Ok(Face { to_ship: [a, b, c, d, e, f, g, h, i, j, k, l, 0.0, 0.0, 0.0, 1.0], width_ft: x1 - x0, height_ft: y1 - y0, level })
}

/// The least and most of places along a way, from a place.
fn span<'a>(points: impl Iterator<Item = &'a Vec3>, from: &Vec3, way: &Vec3) -> (f64, f64) {
    points.map(|p| dot(&sub(p, from), way)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)))
}

fn span_in(outline: &[Vec2], a: &Vec3, b: &Vec3, way: &Vec3) -> [f64; 2] {
    let (x, y) = (dot(a, way), dot(b, way));
    outline.iter().map(|p| p[0] * x + p[1] * y).fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], v| [lo.min(v), hi.max(v)])
}

/// Two ways across a direction and across each other.
fn axes_in(n: &Vec3) -> (Vec3, Vec3) {
    let least = (0..3).fold(0, |k, i| if n[i].abs() < n[k].abs() { i } else { k });
    let mut e = [0.0; 3];
    e[least] = 1.0;
    let a = cross(&e, n);
    let a = scale(&a, 1.0 / length(&a));
    (a, cross(n, &a))
}

/// The corners of the smallest outline without a dent round some points, in order.
fn outline_of(mut points: Vec<Vec2>) -> Vec<Vec2> {
    points.sort_by(|p, q| p[0].total_cmp(&q[0]).then(p[1].total_cmp(&q[1])));
    points.dedup();
    let half = |points: &mut dyn Iterator<Item = &Vec2>| {
        let mut out: Vec<Vec2> = vec![];
        for p in points {
            while let [.., a, b] = out[..] {
                if cross2(&[b[0] - a[0], b[1] - a[1]], &[p[0] - a[0], p[1] - a[1]]) > 0.0 {
                    break;
                }
                out.pop();
            }
            out.push(*p);
        }
        out.pop(); // the other half begins with it
        out
    };
    let mut out = half(&mut points.iter());
    out.extend(half(&mut points.iter().rev()));
    out
}

/// The way in which only the texture's v grows, which is up in its picture: of the largest triangle that has one.
fn texture_up(tris: &[Tri]) -> Option<Vec3> {
    let mut best: Option<(f64, Vec3)> = None;
    for t in tris {
        let (a, b) = (sub(&t.at[1], &t.at[0]), sub(&t.at[2], &t.at[0]));
        let ([au, av], [bu, bv]) = ([0, 1].map(|k| t.uv[1][k] - t.uv[0][k]), [0, 1].map(|k| t.uv[2][k] - t.uv[0][k]));
        let det = au * bv - bu * av;
        let most = [au, av, bu, bv].into_iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        let area = length(&t.front);
        if best.is_some_and(|(largest, _)| area <= largest) || !det.is_finite() || most <= 1e-9 || det.abs() <= 1e-6 * most * most {
            continue;
        }
        let up = scale(&add_scaled(&scale(&b, au), &a, -bu), 1.0 / det);
        if length(&up) > 0.0 {
            best = Some((area, up));
        }
    }
    best.map(|x| x.1)
}

/// By part id. Parts without a tag aren't in it, nor those that the ship is built without.
pub fn tagged(d: &Design, kinds: &Kinds) -> Result<Vec<Tagged>, SohError> {
    let mut out = vec![];
    for p in live(d).filter(|p| may_have_tag(group_units(p))) {
        let (asks, face) = match tag_of(&String::from_utf16_lossy(group_units(p)), kinds) {
            Asks::For(tag) => {
                let is_holo = match &tag.pack {
                    Some(pack) => lookup_pack_kind(kinds, pack, &tag.kind).unwrap_or(false),
                    None => kinds.get(&tag.kind).is_some_and(|hologram| *hologram),
                };
                match face_of(p, tag.up || is_holo)? {
                    Ok(face) => (Asks::For(tag), Some(face)),
                    Err(why) => (Asks::Refused(why, Some(tag)), None),
                }
            }
            asks => (asks, None),
        };
        out.push(Tagged { part: p.id, asks, face });
    }
    out.sort_by_key(|t| t.part);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::rooms::in_group;
    use crate::format::binary::{Reader, Writer};
    use crate::format::build::box_faces;
    use crate::format::geometry::{encode_face_attr, FaceAttr};
    use crate::format::parts::{read_part, write_part, PartBody};
    use crate::format::part_types::HULL;
    use crate::js::json::{parse, Map};
    use crate::mesh::MeshBuilder;
    use crate::model::mat4::apply_point;
    use crate::model::testing::{design, plain};
    use crate::vec3::distance;
    use crate::wire::Value;
    use std::sync::Arc;

    fn map(v: &Value) -> &Map {
        let Value::Obj(m) = v else { panic!("no object: {v:?}") };
        m
    }
    fn word(m: &Map, key: &str) -> Option<String> {
        match m.get(key) {
            Some(Value::Str(s)) => Some(s.to_string()),
            _ => None,
        }
    }

    #[test]
    fn names_are_read_as_in_the_shared_cases() {
        let all = parse(include_str!("display_tags.json")).unwrap();
        let all = map(&all);
        let mut kinds: Kinds = map(all.get("kinds").unwrap()).iter().map(|(k, v)| (k.to_string(), matches!(v, Value::Str(s) if *s == *"hologram"))).collect();
        assert_eq!(kinds.len(), 7);
        // `cases/tags.json` tests `#osm1-dd-navmap-...` as an accepted display-pack tag.
        kinds.insert("dd:navmap".to_owned(), true);
        let Some(Value::List(cases)) = all.get("cases") else { panic!("no cases") };
        for case in cases.iter().map(map) {
            let group = word(case, "group").unwrap();
            let units: Vec<u16> = group.encode_utf16().collect();
            let asks = tag_of(&group, &kinds);
            assert_eq!(may_have_tag(&units), asks != Asks::Nothing, "{group}");
            if let Some(why) = word(case, "refused") {
                let Asks::Refused(is, tag) = asks else { panic!("{group}: {asks:?}") };
                assert_eq!(is.name(), why, "{group}");
                for (key, has) in [("pack", tag.as_ref().and_then(|t| t.pack.clone())), ("kind", tag.map(|t| t.kind))] {
                    assert!(word(case, key).is_none_or(|x| Some(x) == has), "{group}: {key}");
                }
                continue;
            }
            let Some(Value::Obj(t)) = case.get("tag") else {
                assert_eq!(asks, Asks::Nothing, "{group}");
                continue;
            };
            let opt_n = |key: &str| match t.get(key) {
                Some(Value::Num(x)) => *x as u32,
                None => 0,
                other => panic!("{group}: bad {key}: {other:?}"),
            };
            let (n, on) = (|key: &str| if let Some(Value::Num(x)) = t.get(key) { *x as u32 } else { panic!("{group}: no {key}") }, |key: &str| matches!(t.get(key), Some(Value::Bool(true))));
            let tag = Tag { version: n("version"), pack: word(t, "pack"), kind: word(t, "kind").unwrap(), look: n("look"), high: on("high"), scale100: n("scale_100"), raise_10: opt_n("raise_10"), holo: on("holo"), up: on("up") };
            assert_eq!(asks, Asks::For(tag), "{group}");
        }
    }

    #[test]
    fn what_the_cases_have_not() {
        let kinds: Kinds = [("status".to_owned(), false)].into();
        let why = |group: &str| if let Asks::Refused(why, _) = tag_of(group, &kinds) { Some(why.name()) } else { None };
        for (group, is) in [("#osd1-status-z05", "form"), ("#osd1-status-", "form"), ("#osd1-status-h", "form"), ("#osd-status", "form"), ("#osd99999999999-status", "version"), ("#osd1-status\u{e9}", "form"), ("#osm1-aurora", "form"), ("#osd9-status #osd1-status", "version"), ("#osm2-aurora-status", "version"), ("#osm1-sys-status", "pack"), ("#osd2-status-f00", "form"), ("#osd2-status-up-holo", "form")] {
            assert_eq!(why(group), Some(is), "{group}");
        }
        for group in ["#osd1-status_x", "#osd1-status.", "\u{1f680} #osd1-status\u{2014}lit"] {
            assert_eq!(why(group), None, "{group}");
        }
    }

    /// A Mesh part of quads, each by its corners counterclockwise seen from its front, the first at the lower left of its texture, and its opacity.
    fn plate(quads: &[([Vec3; 4], f32)]) -> Part {
        let mut b = MeshBuilder::new(2 * quads.len(), quads.len());
        for (c, opacity) in quads {
            let n = cross(&sub(&c[1], &c[0]), &sub(&c[2], &c[0]));
            let n = scale(&n, 1.0 / length(&n));
            for i in [0, 3, 2, 2, 1, 0] {
                b.corner(c[i], n, [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]][i], &[0]);
            }
            b.face(2, &encode_face_attr(&FaceAttr { opacity: Some(*opacity), ..FaceAttr::default() }), &[], None);
        }
        plain(7, MESH, 0x11, PartBody::List { mesh: b.finish(None), suffix: [].into() })
    }
    /// The same part from its bytes, as the hook in the game has it.
    fn packed(p: &Part) -> Part {
        let mut w = Writer::new();
        write_part(&mut w, p).unwrap();
        read_part(&mut Reader::new(&w.buf), p.id, p.ty).unwrap()
    }
    fn face(p: &Part, level: bool) -> Result<Face, Refused> {
        face_of(&packed(p), level).unwrap()
    }

    #[test]
    fn a_wall_and_a_pad_have_their_size_and_matrix() {
        // On the bow wall, seen from aft: starboard is right.
        let wall = plate(&[([[-3.0, 90.0, 4.0], [5.0, 90.0, 4.0], [5.0, 90.0, 8.0], [-3.0, 90.0, 8.0]], 1.0)]);
        let f = face(&wall, false).unwrap();
        assert!((f.width_ft - 8.0).abs() < 1e-9 && (f.height_ft - 4.0).abs() < 1e-9 && !f.level, "{f:?}");
        assert!(distance(&apply_point(&f.to_ship, &[4.0, 2.0, 0.5]), &[5.0, 89.5, 8.0]) < 1e-9, "{f:?}");
        assert_eq!(face(&wall, true), Err(Refused::Tilted));
        // On the floor, its texture's up to port.
        let pad = plate(&[([[2.0, 57.0, 1.0], [2.0, 63.0, 1.0], [-1.0, 63.0, 1.0], [-1.0, 57.0, 1.0]], 1.0)]);
        let f = face(&pad, true).unwrap();
        assert!((f.width_ft - 6.0).abs() < 1e-9 && (f.height_ft - 3.0).abs() < 1e-9 && f.level, "{f:?}");
        assert!(distance(&apply_point(&f.to_ship, &[3.0, 1.5, 0.0]), &[-1.0, 63.0, 1.0]) < 1e-9, "{f:?}");
    }

    #[test]
    fn a_plate_of_a_box_counts_when_the_rest_of_it_is_clear() {
        let top = ([[0.0, 0.0, 1.0], [2.0, 0.0, 1.0], [2.0, 2.0, 1.0], [0.0, 2.0, 1.0]], 1.0);
        let side = |opacity| ([[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 0.0, 1.0], [0.0, 0.0, 1.0]], opacity);
        assert!(face(&plate(&[top, side(0.0)]), true).is_ok());
        assert_eq!(face(&plate(&[top, side(0.5)]), true), Err(Refused::Bent));
    }

    #[test]
    fn a_face_that_is_no_display_says_why() {
        let quad = |c: [Vec3; 4]| plate(&[(c, 1.0)]);
        // Three degrees off level, one degree, and upside down.
        let slope = |z: f64| quad([[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, z], [0.0, 2.0, z]]);
        assert_eq!(face(&slope(2.0 * 0.0524), true), Err(Refused::Tilted));
        assert!(face(&slope(2.0 * 0.0175), true).is_ok() && face(&slope(2.0 * 0.0524), false).is_ok());
        assert_eq!(face(&quad([[0.0, 0.0, 0.0], [0.0, 2.0, 0.0], [2.0, 2.0, 0.0], [2.0, 0.0, 0.0]]), true), Err(Refused::Tilted));
        // One corner up, by more than may be and by less.
        let lifted = |by: f64| quad([[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, by], [0.0, 2.0, 0.0]]);
        assert_eq!(face(&lifted(0.1), false), Err(Refused::Bent));
        assert!(face(&lifted(0.01), false).is_ok());
        // An L, and a rectangle without a hundred and fiftieth of itself.
        let flat = |x: [f64; 2], y: [f64; 2]| ([[x[0], y[0], 0.0], [x[1], y[0], 0.0], [x[1], y[1], 0.0], [x[0], y[1], 0.0]], 1.0);
        assert_eq!(face(&plate(&[flat([0.0, 4.0], [0.0, 1.0]), flat([0.0, 1.0], [1.0, 4.0])]), false), Err(Refused::Outline));
        assert!(face(&plate(&[flat([0.0, 3.0], [0.0, 0.98]), flat([0.0, 2.0], [0.98, 1.0])]), false).is_ok());
        assert_eq!(face(&plate(&[(flat([0.0, 1.0], [0.0, 1.0]).0, 0.0)]), false), Err(Refused::Unpainted));
        assert_eq!(face_of(&plain(7, HULL, 0x11, PartBody::List { mesh: box_faces(&[0.0; 3], &[1.0; 3]), suffix: [].into() }), false).unwrap(), Err(Refused::Other));
    }

    #[test]
    fn a_design_gives_its_tagged_parts_alone_by_id() {
        let kinds: Kinds = [("status".to_owned(), false), ("sensmap".to_owned(), true)].into();
        let wall = plate(&[([[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 0.0, 1.0], [0.0, 0.0, 1.0]], 1.0)]);
        let as_id = |id: u16, group: &str| {
            let p = in_group(&wall, group);
            Arc::new(Part { id: PartId(id), ..p.with_header(p.header.clone()) })
        };
        let d = design(vec![as_id(9, "Bridge #osd1-status"), as_id(3, "Bridge"), as_id(4, "#osd1-sensmap"), as_id(6, "#osd1-weather")]);
        let l = tagged(&d, &kinds).unwrap();
        assert_eq!(l.iter().map(|t| (t.part.0, t.face.is_some())).collect::<Vec<_>>(), [(4, false), (6, false), (9, true)]);
        assert!(matches!(l[0].asks, Asks::Refused(Refused::Tilted, Some(_))) && matches!(l[1].asks, Asks::Refused(Refused::Kind, Some(_))));
        // Without kinds, as the page asks first, it still says which parts have a tag.
        assert_eq!(tagged(&d, &Kinds::new()).unwrap().len(), 3);
    }

    #[test]
    fn split_room_and_mod_tags_peels_trailing_tags_only() {
        assert_eq!(
            split_room_and_mod_tags("Bridge #osd1-tactical #osm1-x-myfx-steam"),
            ("Bridge", "#osd1-tactical #osm1-x-myfx-steam")
        );
        assert_eq!(
            split_room_and_mod_tags("Br\u{00fc}cke   #osm1-anim-spin-z-s60 #osm1-light-ffaa22-r40-bon"),
            ("Br\u{00fc}cke", "#osm1-anim-spin-z-s60 #osm1-light-ffaa22-r40-bon")
        );
        assert_eq!(split_room_and_mod_tags("#osd1-status"), ("", "#osd1-status"));
        assert_eq!(split_room_and_mod_tags("Bridge"), ("Bridge", ""));
        assert_eq!(split_room_and_mod_tags(""), ("", ""));
        assert_eq!(split_room_and_mod_tags("Bridge #osd1-status, lit"), ("Bridge #osd1-status, lit", ""));
        assert_eq!(
            join_room_and_mod_tags("Main Bridge", "#osd1-tactical #osm1-x-myfx-steam"),
            "Main Bridge #osd1-tactical #osm1-x-myfx-steam"
        );
        assert_eq!(join_room_and_mod_tags("", "#osd1-status"), "#osd1-status");
        assert_eq!(join_room_and_mod_tags("Main Bridge", ""), "Main Bridge");
    }

    #[test]
    fn custom_x_namespace_skipped_and_display_packs_parsed() {
        let mut kinds: Kinds = [("status".to_owned(), false)].into();
        kinds.insert("aurora:warp_core".to_owned(), true);

        for group in ["#osm1-x-myfx-steam", "#osm1-x-sys-power", "#osm1-x-sys-life_support", "Bridge #osm1-x-myfx-steam"] {
            let units: Vec<u16> = group.encode_utf16().collect();
            assert!(!may_have_tag(&units), "{group}");
            assert_eq!(tag_of(group, &kinds), Asks::Nothing, "{group}");
        }
        assert_eq!(
            tag_of("Bridge #osm1-x-myfx-steam #osd1-status", &kinds),
            Asks::For(Tag { version: 1, pack: None, kind: "status".to_owned(), look: 0, high: false, scale100: 100, raise_10: 0, holo: false, up: false })
        );
        assert_eq!(
            tag_of("#osm1-aurora-warp_core-2h-z120-up", &kinds),
            Asks::For(Tag { version: 1, pack: Some("aurora".to_owned()), kind: "warp_core".to_owned(), look: 2, high: true, scale100: 120, raise_10: 0, holo: false, up: true })
        );
        assert_eq!(
            tag_of("#osm1-aurora-warp_core-f01", &kinds),
            Asks::For(Tag { version: 1, pack: Some("aurora".to_owned()), kind: "warp_core".to_owned(), look: 0, high: false, scale100: 100, raise_10: 1, holo: false, up: false })
        );
        assert_eq!(
            tag_of("#osm1-aurora-warp_core-f999-holo", &kinds),
            Asks::For(Tag { version: 1, pack: Some("aurora".to_owned()), kind: "warp_core".to_owned(), look: 0, high: false, scale100: 100, raise_10: 999, holo: true, up: false })
        );
        // Unregistered display pack with valid syntax refuses as Pack (not Form).
        assert!(matches!(tag_of("#osm1-otherpack-panel_a", &kinds), Asks::Refused(Refused::Pack, Some(_))));
        // Single-char pack ID violates ^[a-z][a-z0-9]{1,39}$.
        assert!(matches!(tag_of("#osm1-a-panel", &kinds), Asks::Refused(Refused::Form, None)));
    }
}

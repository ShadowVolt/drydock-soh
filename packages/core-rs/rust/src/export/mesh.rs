// SPDX-License-Identifier: MIT
//! Mesh export: parts written as a Wavefront OBJ or a glTF 2.0 binary (GLB) file, the reverse of import/index.rs, so a file
//! written here and read back with the same unit and up axis gives the same shape. In order:
//! - corners in feet become the file's unit; with `upAxis: 'y'` the game's z up is turned to y up, (x, y, z) to (x, z, -y);
//! - OBJ gets whole faces, as the user has them (`outlines`), and GLB triangles, as glTF has nothing else;
//! - each face is wound back to counter-clockwise, the formats' front, by going round it the other way: the game stores
//!   its fronts clockwise (OpenShoresMain@ae5f268 src/lib/math/auscface.h:827-841);
//! - every corner's stored normal is written, turned with the axes and made unit length; a stored normal of zero length is
//!   written as its triangle's facing. A corner of a whole face has one: where the face's triangles differ there, one of theirs;
//! - UVs are written as stored. OBJ's v runs up the image as the game's does; glTF's runs down, so GLB gets 1 - v;
//! - faces are grouped by the palette slot they show, one material per slot used, named "slot <n>", so an import's
//!   `materials` can send each back to its slot. OBJ names them with usemtl and writes no material library; GLB gives each a
//!   material with its name and no metal.

use crate::boundary::room_left;
use crate::build::hull::faces::{faces_of as faces_in, Face, FaceKind, Faces};
use crate::build::hull::kernel::MeshTri;
use crate::build::hull::recut::{cut_again, NewOutline, OldFace, HIDDEN_UV};
use crate::build::hull::regions::field_weights;
use crate::build::hull::thin::LEAST_FT;
use crate::build::hull::welded_view::{welded_view, WeldedView};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::header::shown_slot;
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::PartId;
use crate::js::jsnum::{js_max, js_min, to_js_string, to_precision};
use crate::js::map::JsSet;
use crate::mesh::{Columns, Mesh};
use crate::model::bodies::in_ship;
use crate::model::commands::{faces_of, find_part, held_parts};
use crate::planned::Makers;
use crate::vec3::{cross, each, length_hypot, sub, unit_div_over, Vec2, Vec3};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How exportMesh writes the file.
#[derive(Clone)]
pub struct ExportOptions {
    /// 'obj' (Wavefront OBJ text) or 'glb' (glTF 2.0 binary).
    pub format: ExportOptionsFormat,
    /// Feet per file unit: 3.28083989501312 (FEET_PER_METER) for meters, 1 for feet; the same number File › Import takes.
    pub units_to_feet: f64,
    /// The file's up axis: 'y' turns the game's z up to y up (glTF's axis, and Blender's OBJ default); 'z' keeps it.
    pub up_axis: ExportOptionsUpAxis,
}

named! {
    /// How exportMesh writes the file.
    pub enum ExportOptionsFormat {
        Obj = "obj",
        Glb = "glb",
    }
}

named! {
    /// How exportMesh writes the file.
    pub enum ExportOptionsUpAxis {
        Y = "y",
        Z = "z",
    }
}

/// One part's triangles, grouped by the slot they show, ascending, in file order.
struct PartMesh {
    id: PartId,
    mesh: Arc<Mesh>,
    slots: BTreeMap<u8, Vec<u32>>,
    /// The slot each of the mesh's attribute blocks shows.
    shown: Vec<u8>,
}

fn meshes_of(d: &Arc<Design>, ids: Option<&[PartId]>) -> Result<Vec<PartMesh>, SohError> {
    let parts: Vec<(PartId, Arc<Mesh>)> = match ids {
        None => held_parts(d).filter(|p| p.ty == HULL || p.ty == MESH).filter_map(|p| Some((p.id, p.meshes().next()?.clone()))).collect(),
        Some(ids) => {
            let mut once = JsSet::new();
            ids.iter().for_each(|id| {
                once.add(*id);
            });
            once.iter().map(|id| Ok((*id, in_ship(find_part(d, *id)?, &faces_of(d, *id, None)?)))).collect::<Result<_, SohError>>()?
        }
    };
    let mut out = vec![];
    for (id, mesh) in parts {
        // Each block is read once, whatever number of faces has it.
        let shown = (0..mesh.attrs.blocks()).map(|b| Ok(shown_slot(decode_face_attr(mesh.attrs.block(b))?.tex_index))).collect::<Result<Vec<_>, SohError>>()?;
        let mut slots: BTreeMap<u8, Vec<u32>> = BTreeMap::new();
        for f in 0..mesh.faces() {
            slots.entry(shown[mesh.attrs.block_of(f)]).or_default().extend(mesh.tris(f));
        }
        if !slots.is_empty() {
            out.push(PartMesh { id, mesh, slots, shown });
        }
    }
    Ok(out)
}

/// `n` at unit length, or None for one of no length.
fn unit(n: &Vec3) -> Option<Vec3> {
    let l = length_hypot(n);
    if l.is_finite() { unit_div_over(n, l, 0.0) } else { None }
}

/// The front of the game's triangle a, b, c (clockwise from the front), at unit length; +z for a collapsed one.
fn facing([a, b, c]: [&Vec3; 3]) -> Vec3 {
    unit(&cross(&sub(c, a), &sub(b, a))).unwrap_or([0.0, 0.0, 1.0])
}

/// One written corner: its place in the file's unit and axes, its normal and its UV.
struct Corner {
    pos: Vec3,
    normal: Vec3,
    uv: Vec2,
}

impl Corner {
    /// This corner, as the design has it, in the file's unit and axes.
    fn turned(self, o: &ExportOptions) -> Corner {
        let turned = |v: Vec3| if o.up_axis == ExportOptionsUpAxis::Y { [v[0], v[2], -v[1]] } else { v };
        Corner { pos: each(turned(self.pos), |x| x / o.units_to_feet), normal: turned(self.normal), uv: self.uv }
    }
}

/// Triangle `t`'s corners in the order they are written in, counter-clockwise (a, c, b), as the design has them.
fn wound(m: &Mesh, t: u32) -> [Corner; 3] {
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    each([t * 3, t * 3 + 2, t * 3 + 1], |c| Corner { pos: *pos.at(c), normal: unit(nrm.at(c)).unwrap_or_else(|| facing(pos.tri(t))), uv: m.uv.at(c) })
}

// ------------------------------------------------------------------ whole faces

/// How the faces of an export went into an OBJ file, which has no holes and one UV for each corner of a face.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct ExportedFaces {
    /// The faces, as the user has them.
    pub faces: u32,
    /// Those that went out in several polygons each, and how many polygons that made. Each is one face again after a join.
    pub cut: u32,
    pub pieces: u32,
    /// How many of those have a hole. The others were cut where their picture doesn't go on evenly, or because they bend.
    pub holes: u32,
    /// Parts too large to look for faces in: they went out as triangles, and aren't in the other counts.
    pub triangles_only: u32,
}

/// What finding the faces of a mesh takes of the module's memory, in bytes a triangle. Reasoned from the sizes of what is
/// built, not measured.
const FACES_BYTES: usize = 1500;

/// A part's faces as polygons without holes, by the slot they show, ascending; each one's corners in the order they are written
/// in. A face goes out whole when it can. One with holes is cut between corners it has into a few polygons, and so is one whose
/// picture is uneven, along the lines where it is. One that bends goes out as its triangles, but for a face of four corners,
/// which begins at an end of the diagonal it is cut along: readers that cut a quad from its first corner, ours too, then cut
/// it the same way.
fn outlines(p: &PartMesh, told: &mut ExportedFaces) -> BTreeMap<u8, Vec<Vec<Corner>>> {
    if p.mesh.corners_len() / 3 > room_left() / FACES_BYTES {
        told.triangles_only += 1;
        return p.slots.iter().map(|(slot, tris)| (*slot, tris.iter().map(|t| wound(&p.mesh, *t).into()).collect())).collect();
    }
    // A mesh of its own over the same columns, so that what is worked out here isn't kept for every part of a design.
    let mesh = Columns::of(&p.mesh).finish(None);
    let v = welded_view(&mesh);
    let faces = faces_in(v);
    let mut out: BTreeMap<u8, Vec<Vec<Corner>>> = BTreeMap::new();
    for (k, face) in faces.all.iter().enumerate() {
        let polygons = polygons_of(v, faces, k as u32);
        told.faces += 1;
        if polygons.len() > 1 {
            told.cut += 1;
            told.pieces += polygons.len() as u32;
            told.holes += u32::from(face.loops.iter().skip(1).any(|l| l.len() > 2));
        }
        out.entry(p.shown[mesh.attrs.block_of(face.number)]).or_default().extend(polygons);
    }
    out
}

/// One face's polygons.
fn polygons_of(v: &WeldedView, faces: &Faces, k: u32) -> Vec<Vec<Corner>> {
    let face = &faces.all[k as usize];
    let own: Vec<&MeshTri> = face.tris.iter().map(|i| &v.m.tris[*i as usize]).collect();
    if face.kind == FaceKind::Bent && !face.four_cornered() {
        return own.iter().map(|t| [0, 2, 1].map(|c| corner_of(t, c)).into()).collect();
    }
    // Points inside the face that only its cut uses go: it is cut again without them.
    let has_inside = own.iter().any(|t| t.v.iter().any(|g| faces.inside[*g as usize] == k));
    let again = if has_inside { without_inside(v, face, &own) } else { None };
    match &again {
        Some(tris) => merged(v, &tris.iter().collect::<Vec<_>>()),
        None => merged(v, &own),
    }
}

/// The face cut again between the corners of its outline, and the ends of the lines where its picture isn't even. None where
/// that can't be without a new point on a side, which the faces beside it wouldn't have.
fn without_inside(v: &WeldedView, face: &Face, own: &[&MeshTri]) -> Option<Vec<MeshTri>> {
    let sides = Sides::of(own);
    let mut lines = vec![];
    for (i, t) in own.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t.v[k], t.v[(k + 1) % 3]);
            if let Some((j, _)) = sides.across(a, b).filter(|_| a < b) {
                if !even(v, own[i], own[j], [a, b]) {
                    lines.push([a, b]);
                }
            }
        }
    }
    let new = NewOutline { loops: &face.loops, lines: &lines, pos: &v.m.pos };
    cut_again(&OldFace { m: &v.m, tris: &face.tris }, &new, "").ok().filter(|c| c.border.is_empty()).map(|c| c.tris)
}

/// The triangle that has each directed side, among those of one face, and which of its sides that is.
struct Sides(HashMap<(u32, u32), (usize, usize)>);

impl Sides {
    fn of(tris: &[&MeshTri]) -> Sides {
        // One with two corners in one point has no sides.
        let live = tris.iter().enumerate().filter(|(_, t)| three_points(t));
        Sides(live.flat_map(|(i, t)| (0..3).map(move |k| ((t.v[k], t.v[(k + 1) % 3]), (i, k)))).collect())
    }

    /// What lies across the side from a to b.
    fn across(&self, a: u32, b: u32) -> Option<(usize, usize)> {
        self.0.get(&(b, a)).copied()
    }
}

fn three_points(t: &MeshTri) -> bool {
    let [a, b, c] = t.v;
    a != b && b != c && c != a
}

/// A triangle's corner, its normal at unit length.
fn corner_of(t: &MeshTri, k: usize) -> Corner {
    let c = &t.c[k];
    Corner { pos: c.pos, normal: unit(&c.normal).unwrap_or_else(|| facing(t.c.each_ref().map(|c| &c.pos))), uv: c.uv }
}

fn same_uv(a: &Vec2, b: &Vec2) -> bool {
    (0..2).all(|k| (a[k] - b[k]).abs() <= HIDDEN_UV)
}

/// Whether two triangles' UVs agree at both ends of the edge they share.
fn meet(a: &MeshTri, b: &MeshTri, edge: [u32; 2]) -> bool {
    let uv = |t: &MeshTri, g: u32| t.v.iter().position(|x| *x == g).map(|k| t.c[k].uv);
    edge.iter().all(|g| uv(a, *g).zip(uv(b, *g)).is_some_and(|(x, y)| same_uv(&x, &y)))
}

/// Whether the picture goes on evenly from one triangle over the edge to the other, as far as anyone sees: a polygon with the
/// corners of both shows it the same however it is cut. What else corners carry isn't asked: normals are written as they are,
/// and OBJ has nothing for the rest.
fn even(v: &WeldedView, a: &MeshTri, b: &MeshTri, edge: [u32; 2]) -> bool {
    if !meet(a, b, edge) {
        return false;
    }
    let at = |t: &MeshTri| t.v.map(|g| v.m.pos[g as usize]);
    let twice = |t: &MeshTri| { let [a, b, c] = at(t); length_hypot(&cross(&sub(&b, &a), &sub(&c, &a))) };
    // Read from the larger one, whose numbers say more about it.
    let (a, b) = if twice(b) > twice(a) { (b, a) } else { (a, b) };
    let long = length_hypot(&sub(&v.m.pos[edge[1] as usize], &v.m.pos[edge[0] as usize]));
    let Some(far) = (0..3).find(|k| !edge.contains(&b.v[*k])).filter(|_| twice(a) >= LEAST_FT * long) else { return true };
    let [x, y] = field_weights(&at(a), &v.m.pos[b.v[far] as usize]);
    let w = [x, y, 1.0 - x - y];
    same_uv(&[0, 1].map(|k| (0..3).map(|c| w[c] * a.c[c].uv[k]).sum()), &b.c[far].uv)
}

/// One place round a polygon being put together: its corner, as a triangle and which of its corners, and the triangle's side
/// that leaves it.
#[derive(Clone, Copy)]
struct Turn {
    tri: usize,
    corner: usize,
    side: (usize, usize),
}

/// One face's triangles put together into as few polygons as going from triangle to triangle gives. A triangle joins a polygon
/// over an edge when that brings it a new corner, so no polygon closes round a hole or comes to a point twice; all of a face
/// without holes is one. Not over an edge the picture isn't even across, nor over one that a third triangle stands on, which
/// has to stay an edge.
fn merged(v: &WeldedView, tris: &[&MeshTri]) -> Vec<Vec<Corner>> {
    let sides = Sides::of(tris);
    let quad = tris.len() == 2;
    let shared = |a: u32, b: u32| {
        let users = v.uses.get(&(a.min(b), a.max(b)));
        users.is_some_and(|l| l.iter().filter(|i| three_points(&v.m.tris[**i as usize])).count() > 2)
    };
    let mut taken: Vec<bool> = tris.iter().map(|t| !three_points(t)).collect();
    let mut out = vec![];
    for first in 0..tris.len() {
        if std::mem::replace(&mut taken[first], true) {
            continue;
        }
        let mut ring: Vec<Turn> = (0..3).map(|k| Turn { tri: first, corner: k, side: (first, k) }).collect();
        let mut has: HashSet<u32> = tris[first].v.into();
        // Where the last triangle came in: for a quad, an end of its diagonal.
        let mut last = 0;
        let mut at = 0;
        while at < ring.len() {
            let (i, k) = ring[at].side;
            let (a, b) = (tris[i].v[k], tris[i].v[(k + 1) % 3]);
            let next = sides.across(a, b).filter(|(j, l)| {
                let (s, t) = (tris[i], tris[*j]);
                // A quad's picture bends along its diagonal, in every program, and is kept by where it begins.
                let goes_on = if quad { meet(s, t, [a, b]) } else { even(v, s, t, [a, b]) };
                !taken[*j] && !has.contains(&t.v[(l + 2) % 3]) && s.attr == t.attr && goes_on && !shared(a, b)
            });
            let Some((j, l)) = next else {
                at += 1;
                continue;
            };
            // Its side l runs from b to a, the next from a to the new corner, the last from there to b.
            taken[j] = true;
            has.insert(tris[j].v[(l + 2) % 3]);
            ring[at].side = (j, (l + 1) % 3);
            ring.insert(at + 1, Turn { tri: j, corner: (l + 2) % 3, side: (j, (l + 2) % 3) });
            last = at;
        }
        ring.rotate_left(last);
        // The other way round, from the same corner.
        ring[1..].reverse();
        out.push(ring.into_iter().map(|t| corner_of(tris[t.tri], t.corner)).collect());
    }
    out
}

/// The entries of one kind an OBJ file has so far, by their written numbers.
struct Seen<const N: usize> {
    kind: &'static str,
    at: HashMap<[u64; N], usize>,
}

impl<const N: usize> Seen<N> {
    fn new(kind: &'static str) -> Self {
        Seen { kind, at: HashMap::new() }
    }

    /// The number of this entry, written when it is new: each of its numbers with ten significant digits (well inside FUZZ at
    /// any size the game takes), no -0.
    fn index(&mut self, v: &[f64; N], out: &mut String) -> usize {
        let v = v.map(|x| to_precision(x, 10).parse::<f64>().unwrap_or(x) + 0.0);
        let next = self.at.len() + 1;
        *self.at.entry(v.map(f64::to_bits)).or_insert_with(|| {
            out.push_str(self.kind);
            for x in v {
                out.push(' ');
                out.push_str(&to_js_string(x));
            }
            out.push('\n');
            next
        })
    }
}

fn write_obj(meshes: &[PartMesh], o: &ExportOptions) -> Vec<u8> {
    let mut out = "# Drydock mesh export\n".to_owned();
    let (mut vs, mut vts, mut vns) = (Seen::new("v"), Seen::new("vt"), Seen::new("vn"));
    for m in meshes {
        // Writing to a String can't fail.
        let _ = writeln!(out, "o part_{}", m.id);
        for (slot, polygons) in outlines(m, &mut ExportedFaces::default()) {
            let _ = writeln!(out, "usemtl slot {slot}");
            for p in polygons {
                let mut line = "f".to_owned();
                for c in p {
                    let c = c.turned(o);
                    let (v, vt) = (vs.index(&c.pos, &mut out), vts.index(&c.uv, &mut out));
                    let _ = write!(line, " {v}/{vt}/{}", vns.index(&c.normal, &mut out));
                }
                out.push_str(&line);
                out.push('\n');
            }
        }
    }
    out.into_bytes()
}

// glTF 2.0's numbers: component type FLOAT, the GLB magic and chunk types.
const FLOAT: u32 = 5126;
const GLB_MAGIC: u32 = 0x46546c67;
const CHUNK_JSON: u32 = 0x4e4f534a;
const CHUNK_BIN: u32 = 0x004e4942;
const ARRAY_BUFFER: u32 = 34962;

/// What a GLB file's accessors read, each in a buffer view of its own.
#[derive(Default)]
struct Data {
    bin: Vec<u8>,
    accessors: Vec<String>,
    views: Vec<String>,
}

impl Data {
    /// A float accessor over `data`; its index. `bounds` gives its least and greatest too.
    fn add<const N: usize>(&mut self, data: &[[f32; N]], bounds: bool) -> usize {
        self.views.push(format!(r#"{{"buffer":0,"byteOffset":{},"byteLength":{},"target":{ARRAY_BUFFER}}}"#, self.bin.len(), data.len() * N * 4));
        let at = self.bin.len();
        self.bin.resize(at + data.len() * N * 4, 0);
        for (to, x) in self.bin[at..].as_chunks_mut::<4>().0.iter_mut().zip(data.as_flattened()) {
            *to = x.to_le_bytes();
        }
        let mut a = format!(r#"{{"bufferView":{},"componentType":{FLOAT},"count":{},"type":"VEC{N}""#, self.views.len() - 1, data.len());
        if bounds {
            let ends = |from: f64, f: fn(f64, f64) -> f64| {
                let end = data.iter().fold([from; N], |m, v| std::array::from_fn(|k| f(m[k], f64::from(v[k]))));
                // JSON has no Infinity: no corners give null.
                end.map(|x| if x.is_finite() { to_js_string(x) } else { "null".to_owned() }).join(",")
            };
            let _ = write!(a, r#","min":[{}],"max":[{}]"#, ends(f64::INFINITY, js_min), ends(f64::NEG_INFINITY, js_max));
        }
        a.push('}');
        self.accessors.push(a);
        self.accessors.len() - 1
    }
}

fn write_glb(meshes: &[PartMesh], o: &ExportOptions) -> Vec<u8> {
    let used: Vec<u8> = meshes.iter().flat_map(|m| m.slots.keys().copied()).collect::<BTreeSet<_>>().into_iter().collect();
    let mut d = Data::default();
    let mut gltf_meshes = vec![];
    for m in meshes {
        let mut primitives = vec![];
        for (slot, tris) in &m.slots {
            let n = tris.len() * 3;
            let (mut pos, mut nrm, mut tex) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
            for c in tris.iter().flat_map(|t| wound(&m.mesh, *t)).map(|c| c.turned(o)) {
                pos.push(each(c.pos, |x| x as f32));
                nrm.push(each(c.normal, |x| x as f32));
                tex.push([c.uv[0] as f32, (1.0 - c.uv[1]) as f32]);
            }
            let (p, n, t) = (d.add(&pos, true), d.add(&nrm, false), d.add(&tex, false));
            let material = used.partition_point(|s| s < slot);
            primitives.push(format!(r#"{{"attributes":{{"POSITION":{p},"NORMAL":{n},"TEXCOORD_0":{t}}},"material":{material},"mode":4}}"#));
        }
        gltf_meshes.push(format!(r#"{{"name":"part {}","primitives":[{}]}}"#, m.id, primitives.join(",")));
    }
    let each = |f: &dyn Fn(usize, &PartMesh) -> String| meshes.iter().enumerate().map(|(i, m)| f(i, m)).collect::<Vec<_>>().join(",");
    // metallicFactor 0: glTF's default is 1, which would open every part as dark metal.
    let materials: Vec<String> = used.iter().map(|s| format!(r#"{{"name":"slot {s}","pbrMetallicRoughness":{{"metallicFactor":0}}}}"#)).collect();
    let mut json = format!(
        r#"{{"asset":{{"version":"2.0","generator":"Drydock"}},"scene":0,"scenes":[{{"nodes":[{}]}}],"nodes":[{}],"meshes":[{}],"materials":[{}],"accessors":[{}],"bufferViews":[{}],"buffers":[{{"byteLength":{}}}]}}"#,
        each(&|i, _| i.to_string()),
        each(&|i, m| format!(r#"{{"name":"part {}","mesh":{i}}}"#, m.id)),
        gltf_meshes.join(","),
        materials.join(","),
        d.accessors.join(","),
        d.views.join(","),
        d.bin.len()
    )
    .into_bytes();
    // The JSON chunk is padded with spaces (glTF 2.0 §4.4.3.1), the other with zeros.
    json.resize(json.len().next_multiple_of(4), b' ');
    d.bin.resize(d.bin.len().next_multiple_of(4), 0);
    let length = 12 + 8 + json.len() + 8 + d.bin.len();
    let mut out = Vec::with_capacity(length);
    let words = |out: &mut Vec<u8>, l: &[u32]| l.iter().for_each(|x| out.extend(x.to_le_bytes()));
    words(&mut out, &[GLB_MAGIC, 2, length as u32, json.len() as u32, CHUNK_JSON]);
    out.extend(&json);
    words(&mut out, &[d.bin.len() as u32, CHUNK_BIN]);
    out.extend(&d.bin);
    out
}

/// How the faces of the parts `ids` (as `export_mesh` takes them) go into an OBJ file, for what an export says of them.
pub fn exported_faces(d: &Arc<Design>, ids: Option<&[PartId]>) -> Result<ExportedFaces, SohError> {
    let mut told = ExportedFaces::default();
    meshes_of(d, ids)?.iter().for_each(|m| {
        outlines(m, &mut told);
    });
    Ok(told)
}

/// The parts `ids` (None: every held Hull and Mesh part) as an OBJ or GLB file's bytes, in `opts`'s unit and up axis, wound
/// counter-clockwise, with their stored normals and UVs and one material per palette slot used ("slot 3"). A door's, gear's,
/// lift's or turret's faces are those of its current state. Refuses an id the design doesn't hold, and parts with no faces to
/// write. Changes nothing.
pub fn export_mesh(d: &Arc<Design>, ids: Option<&[PartId]>, opts: &ExportOptions) -> Result<Vec<u8>, SohError> {
    let meshes = meshes_of(d, ids)?;
    if meshes.is_empty() {
        return Err(SohError::new(if ids.is_none() { "the design has no Hull or Mesh part with faces to export" } else { "the parts have no faces to export" }));
    }
    Ok(match opts.format {
        ExportOptionsFormat::Obj => write_obj(&meshes, opts),
        ExportOptionsFormat::Glb => write_glb(&meshes, opts),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{Groups, MeshBuilder};

    /// A part of flat triangles facing up, those of a group one face, with UVs by `uv` of a place and the triangle's number.
    fn part(tris: &[[[f64; 2]; 3]], of: &[u32], uv: impl Fn([f64; 2], usize) -> [f64; 2]) -> PartMesh {
        let mut b = MeshBuilder::new(tris.len(), tris.len());
        for (i, t) in tris.iter().enumerate() {
            t.iter().for_each(|p| b.corner([p[0], p[1], 0.0], [0.0, 0.0, 1.0], uv(*p, i), &[0]));
            b.face(1, &[0], &[], None);
        }
        let mesh = Columns { groups: Some(Arc::new(Groups { of: of.into() })), ..b.columns() }.finish(None);
        PartMesh { id: PartId(1), slots: BTreeMap::from([(0, (0..tris.len() as u32).collect())]), shown: vec![0], mesh }
    }

    /// A square round 0, `r` to each side: clockwise, as the game stores what faces up.
    fn square(r: f64) -> [[f64; 2]; 4] {
        [[-r, -r], [-r, r], [r, r], [r, -r]]
    }

    fn counts(p: &PartMesh) -> (Vec<usize>, ExportedFaces) {
        let mut told = ExportedFaces::default();
        let l = outlines(p, &mut told).remove(&0).unwrap();
        // Each polygon counterclockwise.
        assert!(l.iter().all(|q| q.iter().enumerate().map(|(i, a)| { let b = &q[(i + 1) % q.len()]; a.pos[0] * b.pos[1] - a.pos[1] * b.pos[0] }).sum::<f64>() > 0.0));
        (l.iter().map(Vec::len).collect(), told)
    }

    #[test]
    fn a_face_goes_out_whole_without_the_point_in_its_middle_and_one_with_a_hole_in_two() {
        let (o, i) = (square(4.0), square(2.0));
        let fan: Vec<_> = (0..4).map(|k| [o[k], o[(k + 1) % 4], [0.0, 0.0]]).collect();
        let flat = |p: [f64; 2], _: usize| p;
        assert_eq!(counts(&part(&fan, &[0; 4], flat)), (vec![4], ExportedFaces { faces: 1, ..Default::default() }));
        // A picture of its own on one of the four: that one apart.
        assert_eq!(counts(&part(&fan, &[0; 4], |p, t| if t == 0 { [p[0] + 9.0, p[1]] } else { p })).1.cut, 1);
        let window: Vec<_> = (0..4).flat_map(|k| { let n = (k + 1) % 4; [[o[k], o[n], i[k]], [i[k], o[n], i[n]]] }).collect();
        let (corners, told) = counts(&part(&window, &[0; 8], flat));
        assert_eq!((corners.len(), told), (2, ExportedFaces { faces: 1, cut: 1, pieces: 2, holes: 1, triangles_only: 0 }));
        // Together they have a corner for each of the eight triangles and two more each.
        assert_eq!(corners.iter().sum::<usize>(), 12);
    }

    #[test]
    fn a_quad_begins_at_an_end_of_its_diagonal() {
        let o = square(1.0);
        // Its picture is uneven, as on any quad that isn't a parallelogram; cut from o[1] to o[3].
        let p = part(&[[o[0], o[1], o[3]], [o[1], o[2], o[3]]], &[0; 2], |p, _| if p == [1.0, 1.0] { [5.0, 5.0] } else { p });
        let l = outlines(&p, &mut ExportedFaces::default()).remove(&0).unwrap();
        assert_eq!(l.len(), 1);
        assert!([o[1], o[3]].contains(&[l[0][0].pos[0], l[0][0].pos[1]]) && l[0].len() == 4);
    }
}

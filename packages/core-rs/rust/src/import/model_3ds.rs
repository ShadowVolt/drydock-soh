// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The game's reader of its own 3D models, chunk by chunk (Au3dsGLSLModel::Load and what it calls, OpenShoresMain@063e763
//! src/lib/data/designs/au3dsglsl.cpp:30-1192, 1339-1865, 3827-4198): .3dsX files as Symmetrica exported them, in inches with
//! texture coordinates by face corner and normals smoothed on loading; .3dsN and .3dsNT files as the game's changed Blender
//! exporter wrote them, a face with its own normals (and tangents) beside its corners.
//!
//! A chunk that says it is longer than what is left of its parent is taken as the rest of the parent, and the reading goes on
//! from where it is, as in the game; a mesh's own chunks aren't held to that there (:511-655), nor here. Past the file's end
//! every number reads as 0 (QDataStream). Drydock's own: a file whose reading would never end in the game is refused, as is a
//! face with a corner the object doesn't have; and where the game skips fewer than no bytes, nothing is skipped.
//!
//! The pieces of a body (`pieces`) are read the same way, with their vertex groups; what those mean, bones and scale points, is crate::figure::skin3's.
//!
//! Left out, as no design model has them: wheels and the lit version of a material that glows (the game
//! draws tables, chairs and consoles unlit: `lightOn` false, OpenShoresMain@063e763
//! src/lib/atom/entities/vehicles/davessel.cpp:18792, OpenShoresMain@063e763 src/lib/atom/parts/dpconsole.cpp:66, 91, 111).

use crate::js::jsnum::fround;
use crate::model::mat4::{apply_point, identity, invert_affine, Mat4};
use crate::planned::Makers;
use crate::vec3::{add, cross, scale as times, sub, unit_div_or_x, Vec3};
use crate::wire::SohError;
use std::collections::BTreeMap;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// MODEL_TYPE, which the game takes from the file's name (:3838-3845).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModelType {
    Plain,
    Normals,
    Tangents,
    Symmetrica,
}

impl ModelType {
    pub fn of(file: &str) -> ModelType {
        if file.contains(".3dsX") {
            ModelType::Symmetrica
        } else if file.contains(".3dsNT") {
            ModelType::Tangents
        } else if file.contains(".3dsN") {
            ModelType::Normals
        } else {
            ModelType::Plain
        }
    }
    fn has_normals(self) -> bool {
        matches!(self, ModelType::Normals | ModelType::Tangents)
    }
}

/// A place in a model for a person (Au3dsGLSLStation): an object named '@', its number, then its poses as two hex digits.
#[derive(Clone, PartialEq, Debug)]
pub struct Seat {
    pub name: String,
    pub id: u8,
    /// Au3dsGLSLStation::POSE bits: 0x10 is seated.
    pub pose: u8,
    pub at: Vec3,
    /// Where one gets off.
    pub off: Vec3,
}

/// A display of a console: lower left, upper left, upper right, lower right.
pub type ScreenQuad = [Vec3; 4];

/// A model as the game draws it, in feet. Three corners a triangle, clockwise seen from its front, opaque pieces first.
#[derive(Clone, Debug)]
pub struct GameModel {
    pub tris: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    /// v up, 0 at the picture's bottom.
    pub uvs: Vec<[f32; 2]>,
    pub min: Vec3,
    pub max: Vec3,
    /// The picture its first material with one names.
    pub texture: Option<String>,
    pub seats: Vec<Seat>,
    /// A console's large display, then its small one.
    pub screens: Vec<ScreenQuad>,
}

type Res<T> = Result<T, SohError>;

fn bad(why: &str) -> SohError {
    SohError::new(format!("this 3DS model can't be read: {why}"))
}

/// The file as QDataStream gives it.
struct In<'a> {
    b: &'a [u8],
    pos: usize,
}

impl In<'_> {
    fn u8(&mut self) -> u8 {
        let x = self.b.get(self.pos).copied().unwrap_or(0);
        self.pos = (self.pos + 1).min(self.b.len());
        x
    }
    fn u16(&mut self) -> u16 {
        u16::from_le_bytes([self.u8(), self.u8()])
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes([self.u8(), self.u8(), self.u8(), self.u8()])
    }
    fn f32(&mut self) -> f32 {
        f32::from_bits(self.u32())
    }
    fn point(&mut self) -> Vec3 {
        [self.f32(), self.f32(), self.f32()].map(f64::from)
    }
    /// LoadString: one byte a character.
    fn string(&mut self) -> String {
        std::iter::from_fn(|| Some(self.u8()).filter(|c| *c != 0).map(char::from)).collect()
    }
    fn skip(&mut self, n: i32) {
        self.pos = (self.pos + usize::try_from(n).unwrap_or(0)).min(self.b.len());
    }
    fn at_end(&self) -> bool {
        self.pos >= self.b.len()
    }
}

/// The bytes of a chunk's name and size.
const HEADER: i32 = 6;

/// The chunks of a parent with `left` bytes in it: one at least, as the game's loops are do-while. `each` is given a chunk's
/// name and the size of what is in it.
fn chunks(r: &mut In<'_>, mut left: i32, each: &mut dyn FnMut(&mut In<'_>, u16, i32) -> Res<()>) -> Res<()> {
    loop {
        let (name, size) = (r.u16(), r.u32());
        if size == 0 && r.at_end() {
            return Err(bad("it ends in the middle"));
        }
        // Compared unsigned, so a parent already overrun holds nothing back.
        let size = if size > left as u32 { left } else { size as i32 };
        left = left.wrapping_sub(size);
        each(r, name, size.wrapping_sub(HEADER))?;
        if left <= 0 {
            return Ok(());
        }
    }
}

pub(crate) struct Material {
    pub(crate) name: String,
    texture: String,
    transparency: f32,
    pub(crate) shininess: f32,
}

/// LoadAmountChunk (:194-233).
fn amount(r: &mut In<'_>, size: i32, ty: ModelType) -> Res<f32> {
    let mut out = 0.0;
    chunks(r, size, &mut |r, name, body| {
        match name {
            0x0030 if ty == ModelType::Symmetrica || body == 2 => out = f32::from(r.u16()),
            0x0030 => out = r.f32(),
            _ => r.skip(body),
        }
        Ok(())
    })?;
    Ok(out)
}

/// Au3dsGLSLMaterial::LoadChunk (:30-192): of a material only what the drawing goes by. None for one with no name.
fn material(r: &mut In<'_>, size: i32, ty: ModelType) -> Res<Option<Material>> {
    let mut m = Material { name: String::new(), texture: String::new(), transparency: 1.0, shininess: 0.0 };
    if size == 0 {
        return Ok(None);
    }
    chunks(r, size, &mut |r, name, body| {
        match name {
            0xa000 => m.name = r.string(),
            0xa040 => m.shininess = amount(r, body, ty)?,
            0xa050 => m.transparency = amount(r, body, ty)?,
            0xa200 => chunks(r, body, &mut |r, name, body| {
                match name {
                    0xa300 => m.texture = r.string(),
                    _ => r.skip(body),
                }
                Ok(())
            })?,
            _ => r.skip(body),
        }
        Ok(())
    })?;
    // "Force transparency based on material name" (:177-189).
    if let Some((_, share)) = m.name.split_once("Ta:") {
        m.transparency = share.trim().parse().unwrap_or(0.0);
    }
    Ok(Some(m).filter(|m| !m.name.is_empty()))
}

/// A vertex group: its name, the one place it stands for, and its points with their weights, in the file's order, with the one place left out.
#[derive(Default)]
pub(crate) struct Group {
    pub(crate) name: String,
    place: Option<Vec3>,
    pub(crate) points: Vec<(Vec3, f32)>,
}

impl Group {
    /// The groups that hold one place (LoadVertexGroupChunk, :825-882; HasScalePt, OpenShoresMain@063e763
    /// src/lib/data/designs/au3dsglsl.h:928-935). By name, as LoadChunk types them (:683-820).
    fn is_place(&self) -> bool {
        matches!(&self.name[..], "SeatLoc" | "OffLoad" | "Offload")
    }

    fn read(r: &mut In<'_>, size: i32) -> Res<Group> {
        let mut g = Group::default();
        chunks(r, size, &mut |r, name, body| {
            match name {
                0x4113 => g.name = r.string(),
                0x4114 => {
                    let n = r.u16();
                    for _ in 0..n {
                        let (at, weight) = (r.point(), r.f32());
                        if n == 1 && g.is_place() {
                            g.place = Some(at);
                        } else {
                            g.points.push((at, weight));
                        }
                    }
                    r.skip(body - 2 - 16 * i32::from(n));
                }
                // The game reads on here without skipping what it doesn't know (:679-818).
                _ => {}
            }
            Ok(())
        })?;
        Ok(g)
    }

    /// Its points in the order of the game's map: by x, then y, then z, each once.
    fn sorted(&self) -> Vec<Vec3> {
        let mut out: Vec<Vec3> = self.points.iter().map(|p| p.0).collect();
        out.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])).then(a[2].total_cmp(&b[2])));
        out.dedup();
        out
    }
}

pub(crate) struct Face {
    pub(crate) at: [u16; 3],
    pub(crate) normals: [Vec3; 3],
}

pub(crate) struct Object {
    pub(crate) name: String,
    matrix: Mat4,
    pub(crate) vertices: Vec<Vec3>,
    /// SetMappingCoords' copy, by vertex.
    pub(crate) vertex_uv: Vec<[f32; 2]>,
    mapping: Vec<[f32; 2]>,
    pub(crate) faces: Vec<Face>,
    smoothing: Vec<u32>,
    /// By name in the order of the game's map: which faces each is on.
    pub(crate) materials: BTreeMap<String, Vec<u16>>,
    pub(crate) groups: Vec<Group>,
    /// Two vertices running at one place: faces are then smoothed by place rather than number.
    doubled: bool,
}

fn floats(p: Vec3) -> Vec3 {
    p.map(fround)
}

fn mid2(a: &Vec3, b: &Vec3) -> Vec3 {
    times(&add(a, b), 0.5)
}

impl Object {
    fn read(r: &mut In<'_>, size: i32, ty: ModelType) -> Res<(Object, Option<[Vec3; 2]>)> {
        let name = r.string();
        let left = size.wrapping_sub(name.chars().count() as i32 + 1);
        let mut o = Object {
            name,
            matrix: identity(),
            vertices: vec![],
            vertex_uv: vec![],
            mapping: vec![],
            faces: vec![],
            smoothing: vec![],
            materials: BTreeMap::new(),
            groups: vec![],
            doubled: false,
        };
        let mut extents = None;
        chunks(r, left, &mut |r, name, body| {
            match name {
                0x4100 => extents = o.mesh(r, body, ty)?.or(extents),
                _ => r.skip(body),
            }
            Ok(())
        })?;
        Ok((o, extents))
    }

    /// LoadMeshChunk (:511-655), and the box round what it holds. A chunk of no size ends it.
    fn mesh(&mut self, r: &mut In<'_>, mut left: i32, ty: ModelType) -> Res<Option<[Vec3; 2]>> {
        loop {
            let (name, size) = (r.u16(), r.u32());
            if size == 0 {
                return Ok(None);
            }
            left = left.wrapping_sub(size as i32);
            let body = (size as i32).wrapping_sub(HEADER);
            match name {
                0x4110 => self.vertex_list(r, body)?,
                0x4112 => self.groups.push(Group::read(r, body)?),
                0x4120 => self.face_list(r, body, ty)?,
                0x4140 => {
                    let n = r.u16();
                    self.mapping.extend((0..n).map(|_| [r.f32(), r.f32()]));
                    r.skip(body - 2 - 8 * i32::from(n));
                    if ty != ModelType::Symmetrica {
                        self.map_vertices();
                    }
                }
                0x4160 => self.read_matrix(r, body, ty)?,
                _ => r.skip(body),
            }
            if left <= 0 {
                break;
            }
        }
        let mut at = self.vertices.iter().map(|v| apply_point(&self.matrix, v));
        let first = at.next();
        Ok(first.map(|p| at.fold([p, p], |[lo, hi], p| [grow(&lo, &p, f64::min), grow(&hi, &p, f64::max)])))
    }

    /// Takes the vertices back through the matrix: they are put through it again where they are drawn (:1175-1180).
    fn unproject(&mut self) -> Res<()> {
        if self.matrix != identity() {
            let back = invert_affine(&self.matrix)?;
            self.vertices.iter_mut().for_each(|v| *v = floats(apply_point(&back, v)));
        }
        Ok(())
    }

    fn vertex_list(&mut self, r: &mut In<'_>, body: i32) -> Res<()> {
        let n = r.u16();
        for _ in 0..n {
            self.vertices.push(r.point());
            self.vertex_uv.push([0.0; 2]);
        }
        self.unproject()?;
        r.skip(body - 2 - 12 * i32::from(n));
        Ok(())
    }

    /// LoadFaceListChunk (:927-1052).
    fn face_list(&mut self, r: &mut In<'_>, body: i32, ty: ModelType) -> Res<()> {
        let n = r.u16();
        let mut left = body - 2;
        for _ in 0..n {
            let at = [r.u16(), r.u16(), r.u16()];
            r.u16(); // which edges show
            left -= 8;
            let mut normals = [[0.0; 3]; 3];
            if ty.has_normals() {
                normals = [r.point(), r.point(), r.point()];
                left -= 36;
                if ty == ModelType::Tangents {
                    r.skip(40);
                    left -= 40;
                }
            }
            self.faces.push(Face { at, normals });
        }
        // "Seat position objects" have neither materials nor smoothing, and older .3dsN files a wrong size here (:985-1005).
        let marker = ty.has_normals() && self.name.contains(['@', '!']);
        if left == 0 || marker {
            return Ok(());
        }
        chunks(r, left, &mut |r, name, body| {
            match name {
                0x4130 => {
                    let name = r.string();
                    let faces: Vec<u16> = (0..r.u16()).map(|_| r.u16()).collect();
                    r.skip(body - (name.chars().count() as i32 + 1) - 2 - 2 * faces.len() as i32);
                    if !faces.is_empty() {
                        self.materials.insert(name, faces);
                    }
                }
                0x4150 => {
                    self.smoothing.extend((0..n).map(|_| r.u32()));
                    r.skip(body - 4 * i32::from(n));
                }
                _ => r.skip(body),
            }
            Ok(())
        })
    }

    /// SetMappingCoords (:2444-2464): none when there isn't one a vertex.
    fn map_vertices(&mut self) {
        if self.mapping.len() == self.vertices.len() {
            self.doubled |= self.vertices.windows(2).any(|v| v[0] == v[1]) || self.vertices.first() == Some(&[0.0; 3]);
            self.vertex_uv.clone_from(&self.mapping);
        }
    }

    /// LoadMatrixChunk (:1137-1193). Symmetrica's files are in inches.
    fn read_matrix(&mut self, r: &mut In<'_>, body: i32, ty: ModelType) -> Res<()> {
        let unit = if ty == ModelType::Symmetrica { 1.0 / 12.0 } else { 1.0 };
        if ty == ModelType::Symmetrica {
            self.scale_vertices(unit);
        }
        let [x, y, z, t] = [r.point(), r.point(), r.point(), r.point()];
        let row = |k: usize| [x[k], y[k], z[k], t[k] * unit];
        let ([a, b, c, d], [e, f, g, h], [i, j, k, l]) = (row(0), row(1), row(2));
        self.matrix = [a, b, c, d, e, f, g, h, i, j, k, l, 0.0, 0.0, 0.0, 1.0];
        self.unproject()?;
        r.skip(body - 48);
        Ok(())
    }

    fn scale_vertices(&mut self, by: f64) {
        self.vertices.iter_mut().for_each(|v| *v = floats(times(v, by)));
    }

    /// ScaleBy (:2479-2506).
    fn scale(&mut self, by: f64) {
        [3, 7, 11].iter().for_each(|k| self.matrix[*k] *= by);
        self.scale_vertices(by);
    }

    fn is_valid(&self, ty: ModelType) -> bool {
        let needs_none = ty.has_normals() && (self.name.starts_with(['@', '!']) || self.name == "DataOnly" || self.name == "UpVector");
        (!self.faces.is_empty() || needs_none) && !self.vertices.is_empty()
    }

    /// TestForStation (:3389-3441).
    fn seat(&self, ty: ModelType) -> Option<Seat> {
        let c: Vec<char> = self.name.chars().collect();
        if self.vertices.is_empty() || c.len() < 4 || c[0] != '@' {
            return None;
        }
        let pose = u8::from_str_radix(&c[2..4].iter().collect::<String>(), 16).ok().filter(|p| *p != 0)?;
        let (at, off) = if ty.has_normals() {
            let place = |names: &[&str]| self.groups.iter().rev().filter(|g| names.contains(&&g.name[..])).find_map(|g| g.place).unwrap_or([0.0; 3]);
            (place(&["SeatLoc"]), place(&["OffLoad", "Offload"]))
        } else {
            let v = |k: usize| self.vertices.get(k).copied().unwrap_or([0.0; 3]);
            (v(0), mid2(&v(1), &v(2)))
        };
        Some(Seat { name: self.name.clone(), id: c[1].to_digit(10).unwrap_or(0) as u8, pose, at, off })
    }

    /// TestForWeapon (:3328-3380): a place a weapon fires from.
    fn is_muzzle(&self) -> bool {
        !self.vertices.is_empty() && self.name.len() >= 2 && self.name.starts_with('!')
    }

    /// TestForScreens (:3443-3479): both displays, from the first four points of each one's group in the map's order.
    fn screens(&self) -> Option<[ScreenQuad; 2]> {
        let mut out = [None, None];
        for g in &self.groups {
            let at = match &g.name[..] {
                "Screen1" => 0,
                "Screen2" => 1,
                _ => continue,
            };
            let [a, b, c, d] = *g.sorted().first_chunk::<4>()?;
            // SetData (OpenShoresMain@063e763 src/lib/data/designs/au3dsglsl.h:1200-1219): which corner each is.
            out[at] = Some(if at == 0 { [b, d, c, a] } else { [c, d, b, a] });
        }
        Some([out[0]?, out[1]?])
    }

    /// Transparency (:1201-1238): of the first face with a material the file has.
    fn opacity(&self, materials: &[Material], ty: ModelType) -> f32 {
        let of = |f: u16| self.materials.iter().filter(|(_, on)| on.contains(&f)).find_map(|(name, _)| materials.iter().find(|m| m.name == *name));
        let found = (0..self.faces.len()).find_map(|f| of(f as u16)).map(|m| m.transparency);
        match ty {
            ModelType::Symmetrica => 1.0 - found.unwrap_or(0.0) / 100.0,
            _ => found.unwrap_or(1.0),
        }
    }

    /// The corner of face `f` at vertex `v`, if it has one (UsesVertex, OpenShoresMain@063e763
    /// src/lib/data/designs/au3dsglsl.h:778-808).
    fn corner_at(&self, f: usize, v: u16) -> Option<usize> {
        let same = |k: &u16| *k == v || (self.doubled && self.vertices[usize::from(*k)] == self.vertices[usize::from(v)]);
        self.faces[f].at.iter().position(same)
    }

    /// The normals of a file that stores none (:1349-1384, 1452-1549): each face's own, and in a smoothing group the sum of
    /// those that meet at the corner. The game keeps the sums unmade between faces, so a face without a group is added to but
    /// draws with its own.
    fn smooth(&self) -> Vec<[Vec3; 3]> {
        let point = |f: &Face, k: usize| self.vertices[usize::from(f.at[k])];
        let flat = |f: &Face| {
            let edge = |k: usize, or: Vec3| {
                let e = sub(&point(f, k), &point(f, 0));
                if e == [0.0; 3] { or } else { unit_div_or_x(&e) }
            };
            let n = cross(&edge(1, [1.0, 0.0, 0.0]), &edge(2, [0.0, 1.0, 0.0]));
            let m = &self.matrix;
            unit_div_or_x(&[0, 4, 8].map(|r| m[r] * n[0] + m[r + 1] * n[1] + m[r + 2] * n[2]))
        };
        let own: Vec<Vec3> = self.faces.iter().map(flat).collect();
        let group = |f: usize| self.smoothing.get(f).copied().unwrap_or(0);
        let mut sums = vec![[[0.0; 3]; 3]; own.len()];
        let mut out = Vec::with_capacity(own.len());
        for f in 0..own.len() {
            (0..3).for_each(|k| sums[f][k] = add(&sums[f][k], &own[f]));
            if group(f) == 0 {
                out.push([own[f]; 3]);
                continue;
            }
            for i in f + 1..own.len() {
                if group(f) & group(i) == 0 {
                    continue;
                }
                for k in 0..3 {
                    if let Some(at) = self.corner_at(i, self.faces[f].at[k]) {
                        sums[f][k] = add(&sums[f][k], &own[i]);
                        sums[i][at] = add(&sums[i][at], &own[f]);
                    }
                }
            }
            out.push(sums[f]);
        }
        out
    }

    fn check_corners(&self) -> Res<()> {
        if self.faces.iter().flat_map(|f| f.at).any(|v| usize::from(v) >= self.vertices.len()) {
            return Err(bad("a face names a corner that isn't there"));
        }
        Ok(())
    }

    /// LoadModel (:1339-1865): the corners 0, 2, 1 of every face.
    fn draw(&self, out: &mut GameModel, ty: ModelType) -> Res<()> {
        self.check_corners()?;
        let made = if ty.has_normals() { vec![] } else { self.smooth() };
        for (n, f) in self.faces.iter().enumerate() {
            let normals = made.get(n).unwrap_or(&f.normals);
            // A .3dsX file has a face's three texture places in the order its corners are drawn, first, third, second, and not in the order the face names them (:1755-1825).
            for (j, k) in [0, 2, 1].into_iter().enumerate() {
                let v = usize::from(f.at[k]);
                out.tris.push(floats(apply_point(&self.matrix, &self.vertices[v])));
                out.normals.push(floats(normals[k]));
                out.uvs.push(match ty {
                    ModelType::Symmetrica => self.mapping.get(3 * n + j).copied().unwrap_or([0.0; 2]),
                    _ => self.vertex_uv[v],
                });
            }
        }
        Ok(())
    }
}

fn grow(a: &Vec3, b: &Vec3, pick: fn(f64, f64) -> f64) -> Vec3 {
    std::array::from_fn(|k| pick(a[k], b[k]))
}

/// What a file holds: its materials, its objects, and the box round those that are drawn.
type Held = (Vec<Material>, Vec<Object>, Option<[Vec3; 2]>);

fn read_file(bytes: &[u8], ty: ModelType) -> Res<Held> {
    let mut r = In { b: bytes, pos: 0 };
    if r.u16() != 0x4d4d {
        return Err(bad("it doesn't begin as a 3DS file does"));
    }
    let size = r.u32();
    if size == 0 {
        return Ok((vec![], vec![], None));
    }
    let (mut materials, mut objects, mut extents): (Vec<Material>, Vec<Object>, Option<[Vec3; 2]>) = (vec![], vec![], None);
    // LoadMainChunk (:4068-4110): up to the editor's chunk, whatever the sizes say.
    let mut left = (size as i32).wrapping_sub(HEADER);
    loop {
        let (name, size) = (r.u16(), r.u32());
        let size = if size > left as u32 { left } else { size as i32 };
        left = left.wrapping_sub(size);
        if name == 0x3d3d {
            // LoadEditorChunk (:4113-4198)
            chunks(&mut r, size.wrapping_sub(HEADER), &mut |r, name, body| {
                match name {
                    0xafff => materials.extend(material(r, body, ty)?),
                    0x4000 => {
                        let (o, its) = Object::read(r, body, ty)?;
                        if o.is_valid(ty) {
                            // TestForExtents (:3516-3538)
                            if !o.name.starts_with('-') && o.seat(ty).is_none() && !o.is_muzzle() {
                                let [lo, hi] = its.unwrap_or([[0.0; 3]; 2]);
                                extents = Some(extents.map_or([lo, hi], |[a, b]| [grow(&a, &lo, f64::min), grow(&b, &hi, f64::max)]));
                            }
                            objects.push(o);
                        }
                    }
                    _ => r.skip(body),
                }
                Ok(())
            })?;
            break;
        }
        r.skip(size.wrapping_sub(HEADER));
        if r.at_end() {
            return Err(bad("it has no model in it"));
        }
    }
    Ok((materials, objects, extents))
}

/// The objects of a body's piece (a .3dsN file) as they are stored, before anything is made of their groups. None of the game's has a matrix, and one that had is refused.
pub(crate) fn pieces(bytes: &[u8]) -> Result<(Vec<Material>, Vec<Object>), SohError> {
    let (materials, objects, _) = read_file(bytes, ModelType::Normals)?;
    for o in &objects {
        o.check_corners()?;
        if o.matrix != identity() {
            return Err(bad("a body's piece with a matrix"));
        }
    }
    Ok((materials, objects))
}

/// The model in `bytes`, a file named as `ty` says, made `scale` times as large (Au3dsGLSLModel::Load, :3827-4064).
pub fn read_3ds(bytes: &[u8], ty: ModelType, scale: f64) -> Result<GameModel, SohError> {
    let mut out = GameModel { tris: vec![], normals: vec![], uvs: vec![], min: [0.0; 3], max: [0.0; 3], texture: None, seats: vec![], screens: vec![] };
    let (materials, objects, extents) = read_file(bytes, ty)?;
    let grows = scale != 1.0 && scale > 0.0;
    let mut drawn = vec![];
    for mut o in objects {
        if grows {
            o.scale(scale);
        }
        if let Some(seat) = o.seat(ty) {
            let at = out.seats.iter().position(|s| s.id > seat.id).unwrap_or(out.seats.len());
            out.seats.insert(at, seat);
        } else if !o.is_muzzle() {
            if let Some(two) = o.screens() {
                out.screens.extend(two);
            } else if o.name.contains("UpVector") {
                continue;
            }
            drawn.push(o);
        }
    }
    // LoadModels (:3697-3761): what can't be seen through first.
    let solid = |o: &Object| o.opacity(&materials, ty) == 1.0;
    for whole in [true, false] {
        for o in drawn.iter().filter(|o| solid(o) == whole) {
            o.draw(&mut out, ty)?;
        }
    }
    if let Some([lo, hi]) = extents {
        let k = if grows { scale } else { 1.0 };
        (out.min, out.max) = (times(&lo, k), times(&hi, k));
    }
    out.texture = materials.into_iter().map(|m| m.texture).find(|t| !t.is_empty());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundled(name: &str) -> GameModel {
        let at = format!("{}/../assets/models/{name}", env!("CARGO_MANIFEST_DIR"));
        read_3ds(&std::fs::read(at).unwrap(), ModelType::of(name), 1.0).unwrap()
    }

    /// The figures come from the files' own bytes, read by hand after the loader's lines named above: the vertex list (0x4110)
    /// for the box, in feet as they stand (LoadMatrixChunk's twelfths for .3dsX), and the face list's count (0x4120).
    #[test]
    fn each_bundled_model_has_the_loaders_figures() {
        let cases = [
            ("mGameTable.3dsN", 478, [-3.6033363342285156, -3.6085317134857178, 0.6291633248329163], [3.6047091484069824, 3.599513530731201, 2.854978322982788], Some("mGameTableTex.png"), 0),
            ("mGameChair.3dsN", 160, [-1.0942081212997437, -1.1482905149459839, 0.021957427263259888], [1.2137540578842163, 1.1296141147613525, 3.4212608337402344], Some("mGameTableTex.png"), 0),
            ("mConsoleSeat.3dsN", 336, [-4.425655841827393, -1.0814731121063232, 1.3862073421478271], [-1.2132261991500854, 1.6544228792190552, 6.008936405181885], None, 0),
            ("mConsoleScreen.3dsN", 274, [-0.5953789353370667, -1.8836557865142822, 4.509949207305908], [0.5682507753372192, 1.5091651678085327, 6.474427223205566], None, 2),
            ("BoltCube.3dsX", 12, [-0.5; 3], [0.5; 3], Some("metal008.bmp"), 0),
        ];
        for (name, faces, min, max, texture, screens) in cases {
            let m = bundled(name);
            assert_eq!((m.tris.len(), m.normals.len(), m.uvs.len()), (3 * faces, 3 * faces, 3 * faces), "{name}");
            assert_eq!((m.min, m.max, m.texture.as_deref(), m.screens.len()), (min, max, texture, screens), "{name}");
        }
    }

    fn chunk(name: u16, body: &[u8], says: Option<u32>) -> Vec<u8> {
        let mut out = name.to_le_bytes().to_vec();
        out.extend(says.unwrap_or(body.len() as u32 + 6).to_le_bytes());
        out.extend(body);
        out
    }

    /// A file of one triangle, its object said to be `past` bytes longer than its parent, a chunk nobody knows before it.
    fn one_triangle(past: u32) -> Vec<u8> {
        let points: Vec<u8> = [0f32, 0., 0., 1., 0., 0., 0., 1., 0.].iter().flat_map(|x| x.to_le_bytes()).collect();
        let mut mesh = chunk(0x4110, &[&[3, 0], &points[..]].concat(), None);
        mesh.extend(chunk(0x4120, &[&[1u8, 0, 0, 0, 1, 0, 2, 0, 0, 0][..], &[0; 36]].concat(), None));
        let object = [b"one\0".to_vec(), chunk(0x4100, &mesh, None)].concat();
        let says = object.len() as u32 + 6 + past;
        let editor = [chunk(0x1234, &[7; 5], None), chunk(0x4000, &object, Some(says))].concat();
        chunk(0x4d4d, &chunk(0x3d3d, &editor, None), None)
    }

    #[test]
    fn a_chunk_past_its_parent_is_the_rest_of_it() {
        let [well, past] = [0, 500].map(|n| read_3ds(&one_triangle(n), ModelType::Normals, 1.0).unwrap());
        assert_eq!(well.tris, [[0.0; 3], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]]);
        assert_eq!(past.tris, well.tris);
        let cut = one_triangle(0);
        assert!(read_3ds(&cut[..30], ModelType::Normals, 1.0).is_err());
    }
}

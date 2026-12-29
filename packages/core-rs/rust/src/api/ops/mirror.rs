// SPDX-License-Identifier: MIT
//! The other copies of the state (the page's, the check worker's): loading one, and following a change by its patch.
//!
//! **The patch's bytes** (version 1). Little-endian. `pad` is zero bytes up to the next multiple of 8 from the start.
//! ```text
//! patch   u32 PATCH_MAGIC, u32 flags (1: head, 2: parts), [head], [parts]
//! str     u32 count of UTF-16 units, or 0xffff_ffff for null; the units
//! bytes   u32 length, pad, the bytes
//! head    u8 what is the base's very own and isn't here (1 pre, 2 tail, 4 header), u8 designType, u8 typeVersion, u32 id,
//!         u32 archId, str name, str archName, [bytes pre], [bytes tail], [header]
//! header  u8 verState, u8 1 and i64 or u8 0 (extra64), 15 slots, image thumbnail, str description, bytes positions
//! slot    u16 texLibId, image, str imageName
//! image   u8: 0 none; 1 i32 marker, bytes png; 2 i32 marker, u8 place: the PNG the base has there (0 to 14 its slots, 15 its
//!         thumbnail); 3 the same of a place given before this one
//! parts   u32 count of records, then each record
//! record  u8: 0 a run of the base's parts, u32 first, u32 count; 1 a whole part; 2 u32 place in the base, then a part that
//!         leaves out what of its meshes is that one's; 3 u32 number: a part given before, by a record 1 or 2, counted from 0
//! part    u16 id, u8 type, u8 has (1: storedType, 2: readVersion), u8 storedType, u8 readVersion, partHeader, body
//! partHeader  u8 bits, u8 version, u8 longBits, u32 archId, i64 steamId, str archName, str group
//! body    u8: 0 list and 1 quad: mesh, bytes suffix; 2 state: u8 current, u8 count, count of (u8 state, mesh), bytes rest;
//!         3 path: bytes
//! mesh    u8 which columns follow, a bit each in this order, 0 for the base's very mesh; a whole part has all eight.
//!         Then for each: u8 0 and the column; or u8 1, u32 number: one given before in this patch, counted from 0 over all
//!         eight kinds; or u8 2, u32 place, u8 mesh: that column of that mesh of the base's part there; or u8 3: none (trail,
//!         edges, groups)
//!   1 pos    u32 corners, pad, f64 x 3 a corner
//!   2 topo   u32 faces, pad, u8 a face (its kind), pad, u32 x (faces + 1) (where each starts, in triangles)
//!   4 nrm    as pos
//!   8 uv     u8 4 or 8 (bytes a number), u32 corners, pad, 2 numbers a corner
//!  16 attrs  u32 blocks, u32 faces (0 with fewer than two blocks), pad, u32 x (blocks + 1), pad, u32 a face, bytes
//!  32 trail  u32 corners, pad, u32 x (corners + 1), bytes
//!  64 edges  u32 faces, pad, u32 x (faces + 1), u32 segments, pad, 48 bytes a segment
//! 128 groups u32 faces, pad, u32 a face: the lowest stored face of its group (mesh/groups.rs)
//! ```
//! So what two parts share crosses once, and the copy shares it too: a hundred copies of a part cost their positions.
//! Hints, memos and `Rev`s are never in it.
//!
//! A whole copy is made of the file's bytes, which have no groups, so those cross beside it as the section `faces`
//! (`mirror.faces`): the columns themselves, as the bytes are of this very state and nothing has to be found again.
//! The reader checks every count against the bytes left, every table for rising
//! order, and the ends against each other, and refuses what doesn't fit as "the patch is for another design: ...";
//! the copy is then lost, and its owner asks for a `mirror.load`.

use super::doc::{Section, Sent, StateOut};
use super::{ops, On};
use crate::api::plain_companion::Js;
use crate::api::plain_out::plain;
use crate::boundary::{col_bytes, u32_bytes, within_stop, Bound, Fill};
use crate::companion::faces::{FACES_KEY, FACES_VERSION};
use crate::companion::rec::Rec;
use crate::companion::{empty_companion, Companion, CompanionKey, Raster, SurfaceEntry};
use crate::format::binary::{Bytes, QStr};
use crate::format::design::{load_soh, Design, DesignHead, DesignType};
use crate::format::errors::room;
use crate::format::header::{empty_slots, Header, Png, Stored, PALETTE_SIZE};
use crate::format::view::object;
use crate::format::parts::{Part, PartBody, PartHeader, PartId, StateBody, StateId, StateMesh};
use crate::mesh::{Attrs, Col, Columns, Edges, Groups, Mesh, Topo, Trail, Uvs, V3};
use crate::model::edit::State;
use crate::model::patch::{diff_design, patch_design, patch_part, DesignPatch, PatchBody, PatchColumns, PatchFields, PatchHead, PatchMesh, PatchPart};
use crate::ops::Ops;
use crate::rev::Rev;
use crate::texture::paint::raster::{apply_pixels, pixel_delta, tiles_of, PixelDelta, Pixels};
use crate::wire::{SohError, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};

/// "DDP1".
pub const PATCH_MAGIC: u32 = 0x3150_4444;

pub fn register(ops: &mut Ops) {
    ops!(ops, "mirror.load" => load, "mirror.faces" => faces, "mirror.patch" => patch, "mirror.diff" => diff);
}

/// A copy from a file's bytes and, for one that has the companion too, its sections, its whole paint and its unsaved images.
pub struct LoadAsk {
    pub file: Bytes,
    pub sections: Vec<Section>,
    pub pixels: Rec<Arc<Raster>>,
    pub images: Rec<String>,
}
pub struct PatchAsk {
    pub on: On,
    pub sent: Sent,
}
/// Whose joined faces a whole copy of the state needs.
pub struct FacesAsk {
    pub on: On,
}
/// Two states of this instance.
pub struct DiffAsk {
    pub before: On,
    pub after: On,
}
plain! {
    LoadAsk { file, sections, pixels, images }
    PatchAsk { on, sent }
    FacesAsk { on }
    DiffAsk { before, after }
}

pub fn load(a: LoadAsk) -> Result<StateOut, SohError> {
    let _stop = Bound::stop();
    whole_rasters(&a.pixels)?;
    let (joined, sections): (Vec<Section>, Vec<Section>) = a.sections.into_iter().partition(|s| s.key == FACES_KEY);
    let mut design = load_soh(&a.file)?;
    for s in &joined {
        design = with_columns(&design, &s.value)?;
    }
    let images = a.images.iter().map(|(f, png)| (f.clone(), Some(png.as_str().into()))).collect();
    let companion = built(&empty_companion(), &sections, (!a.pixels.is_empty()).then_some(a.pixels), &images)?;
    within_stop()?;
    Ok(StateOut::of(&State::new(design, companion)))
}

/// The section `faces` of a state: `{ version, meshes: [[a part's place, a mesh's place in it, Uint32Array], ...] }`, each
/// array the groups' column (mesh/groups.rs). None for a design without a joined face.
pub fn faces(a: FacesAsk) -> Result<Option<Section>, SohError> {
    let num = |n: usize| Value::Num(n as f64);
    let mut meshes = vec![];
    for (i, p) in a.on.0.design().parts.iter().enumerate() {
        let joined = p.meshes().enumerate().filter_map(|(k, m)| Some((k, m.groups.as_ref()?)));
        meshes.extend(joined.map(|(k, g)| Value::List(vec![num(i), num(k), Value::U32s(g.of[..].into())])));
    }
    let some = !meshes.is_empty();
    Ok(some.then(|| Section { key: FACES_KEY.to_owned(), value: object([("version", num(FACES_VERSION as usize)), ("meshes", Value::List(meshes))]) }))
}

/// A design just read from its file, with the columns `faces` gave of the state those bytes are of.
fn with_columns(d: &Arc<Design>, v: &Value) -> Result<Arc<Design>, SohError> {
    let unfit = || SohError::new("the joined faces are of another design than the file");
    let Value::Obj(m) = v else { return Err(unfit()) };
    let (Some(Value::Num(version)), Some(Value::List(l))) = (m.get("version"), m.get("meshes")) else { return Err(unfit()) };
    if *version != f64::from(FACES_VERSION) {
        return Err(unfit());
    }
    let mut parts: BTreeMap<u32, Arc<Part>> = BTreeMap::new();
    for x in l {
        let Value::List(x) = x else { return Err(unfit()) };
        let [Value::Num(place), Value::Num(which), Value::U32s(of)] = &x[..] else { return Err(unfit()) };
        let (place, which) = (*place as u32, *which as usize);
        let part = parts.get(&place).or_else(|| d.parts.get(place as usize)).cloned().ok_or_else(unfit)?;
        let fits = part.meshes().nth(which).is_some_and(|m| m.faces() as usize == of.len());
        if !fits || of.iter().enumerate().any(|(f, g)| *g as usize > f) {
            return Err(unfit());
        }
        let put = |i: usize, m: &Arc<Mesh>| {
            if i != which {
                return m.clone();
            }
            let mut c = Columns::of(m);
            c.groups = Some(Arc::new(Groups { of: of[..].into() }));
            c.finish(Some(m))
        };
        let body = match &part.body {
            PartBody::List { mesh, suffix } => PartBody::List { mesh: put(0, mesh), suffix: suffix.clone() },
            PartBody::Quad { mesh, suffix } => PartBody::Quad { mesh: put(0, mesh), suffix: suffix.clone() },
            PartBody::State(s) => {
                let meshes = s.meshes.iter().enumerate().map(|(i, m)| StateMesh { state: m.state, mesh: put(i, &m.mesh) }).collect();
                PartBody::State(Arc::new(StateBody { current: s.current, meshes, rest: s.rest.clone(), memo: OnceLock::new() }))
            }
            PartBody::Path(b) => PartBody::Path(b.clone()),
        };
        parts.insert(place, Arc::new(part.with_body(body)));
    }
    let parts: Vec<(u32, Arc<Part>)> = parts.into_iter().collect();
    Ok(if parts.is_empty() { d.clone() } else { d.with_parts(d.parts.with_replaced(&parts)) })
}

/// The state after a change. The state before stays what it was: the caller drops it when nothing reads it.
pub fn patch(a: PatchAsk) -> Result<StateOut, SohError> {
    let _stop = Bound::stop();
    let after = after(&a.on.0, &a.sent)?;
    within_stop()?;
    Ok(StateOut::of(&after))
}

/// What `mirror.patch` needs to make `after` of `before`.
pub fn diff(a: DiffAsk) -> Result<Sent, SohError> {
    sent(&a.before.0, &a.after.0)
}

/// The state `sent` leads to from `before`, on any copy of `before`.
pub fn after(before: &State, sent: &Sent) -> Result<State, SohError> {
    let design = match &sent.patch {
        None => before.design().clone(),
        Some(b) => patch_design(before.design(), &read_patch(before.design(), b)?)?,
    };
    Ok(State::new(design, with_sections(before.companion(), sent)?))
}

pub fn sent(before: &State, after: &State) -> Result<Sent, SohError> {
    Ok(Sent { patch: patch_bytes(before.design(), after.design())?, ..companion_sent(before.companion(), after.companion())? })
}

/// The companion's half of `sent`, with no patch.
pub(super) fn companion_sent(before: &Companion, after: &Companion) -> Result<Sent, SohError> {
    let (a, b) = (before.surface.as_deref(), after.surface.as_deref());
    let unsaved = |s: Option<&SurfaceEntry>| s.and_then(|s| s.unsaved.clone());
    let (old, new) = (unsaved(a), unsaved(b));
    let mut images = Rec::new();
    if !same_opt(&old, &new) {
        for (f, png) in new.iter().flat_map(|u| u.iter()) {
            if old.as_ref().and_then(|u| u.get(f)).is_none_or(|was| !Arc::ptr_eq(was, png) && was != png) {
                images.insert(f.clone(), Some(png.clone()));
            }
        }
        for (f, _) in old.iter().flat_map(|u| u.iter()) {
            if new.as_ref().is_none_or(|u| u.get(f).is_none()) {
                images.insert(f.clone(), None);
            }
        }
    }
    fn pixels(s: Option<&SurfaceEntry>) -> Option<&Pixels> {
        s.and_then(|s| s.pixels.as_deref())
    }
    Ok(Sent {
        patch: None,
        sections: sections(Some(before), after)?,
        pixels: pixel_delta(pixels(a), pixels(b)),
        images,
    })
}

// ------------------------------------------------------------------ writing a patch

/// The eight columns of a mesh, by their bit. A mesh's byte has no room for another.
const POS: u8 = 1;
const TOPO: u8 = 2;
const NRM: u8 = 4;
const UV: u8 = 8;
const ATTRS: u8 = 16;
const TRAIL: u8 = 32;
const EDGES: u8 = 64;
const GROUPS: u8 = 128;
const ALL: u8 = 255;

const NULL: u32 = u32::MAX;
/// Where a header's thumbnail stands among its images: after its slots.
const THUMB: usize = PALETTE_SIZE;

fn images(h: &Header) -> impl Iterator<Item = &Option<Stored>> {
    h.slots.iter().map(|s| &s.image).chain([&h.thumb])
}

/// Where a column is in memory. Both designs hold their columns while a patch is written, so an address is one column's.
trait Address {
    fn address(&self) -> usize;
}
impl Address for Col<V3> {
    fn address(&self) -> usize {
        self.span().0
    }
}
impl Address for Uvs {
    fn address(&self) -> usize {
        match self {
            Uvs::F32(c) => c.span().0,
            Uvs::F64(c) => c.span().0,
        }
    }
}
impl<T> Address for Arc<T> {
    fn address(&self) -> usize {
        Arc::as_ptr(self) as usize
    }
}

/// A mesh's columns by kind and address.
fn columns_at(m: &Mesh) -> impl Iterator<Item = (u8, usize)> {
    let all = [
        (POS, Some(m.shape.pos.address())),
        (TOPO, Some(m.shape.topo.address())),
        (NRM, Some(m.nrm.address())),
        (UV, Some(m.uv.address())),
        (ATTRS, Some(m.attrs.address())),
        (TRAIL, m.trail.as_ref().map(Address::address)),
        (EDGES, m.edges.as_ref().map(Address::address)),
        (GROUPS, m.groups.as_ref().map(Address::address)),
    ];
    all.into_iter().filter_map(|(k, at)| Some((k, at?)))
}

/// Every column of a mesh, for a part that is sent whole.
fn all_columns(m: &Mesh) -> PatchMesh {
    PatchMesh::Columns(Box::new(PatchColumns {
        pos: Some(m.shape.pos.clone()),
        topo: Some(m.shape.topo.clone()),
        nrm: Some(m.nrm.clone()),
        uv: Some(m.uv.clone()),
        attrs: Some(m.attrs.clone()),
        trail: Some(m.trail.clone()),
        edges: Some(m.edges.clone()),
        groups: Some(m.groups.clone()),
    }))
}

/// What a patch is written into. It is written twice: once to count its bytes, then into a block of just that size.
struct Out<'a> {
    before: &'a Design,
    to: Option<Fill<u8>>,
    n: usize,
    /// The columns given so far, by kind and address, with their numbers.
    given: HashMap<(u8, usize), u32>,
    /// The base's columns: the place of a part that has each, and which of its meshes. Made for the first whole part, as an
    /// edit in place has none.
    base: &'a OnceLock<HashMap<(u8, usize), (u32, u8)>>,
}

impl Out<'_> {
    fn raw(&mut self, b: &[u8]) {
        self.n += b.len();
        if let Some(f) = &mut self.to {
            f.extend_from_slice(b);
        }
    }
    fn u8(&mut self, x: u8) {
        self.raw(&[x]);
    }
    fn u16(&mut self, x: u16) {
        self.raw(&x.to_le_bytes());
    }
    fn u32(&mut self, x: u32) {
        self.raw(&x.to_le_bytes());
    }
    fn count(&mut self, n: usize) {
        self.u32(n as u32);
    }
    fn pad(&mut self) {
        let n = self.n.next_multiple_of(8) - self.n;
        self.raw(&[0; 8][..n]);
    }
    fn str(&mut self, s: &Option<QStr>) {
        let Some(s) = s else { return self.u32(NULL) };
        self.count(s.len());
        s.iter().for_each(|u| self.u16(*u));
    }
    fn bytes(&mut self, b: &[u8]) {
        self.count(b.len());
        self.pad();
        self.raw(b);
    }

    fn head(&mut self, h: &DesignHead) {
        let was = &self.before.head;
        let own = [Arc::ptr_eq(&h.pre, &was.pre), Arc::ptr_eq(&h.tail, &was.tail), Arc::ptr_eq(&h.header, &was.header)];
        self.u8(own.iter().enumerate().fold(0, |n, (i, own)| n | u8::from(*own) << i));
        self.u8(h.design_type as u8);
        self.u8(h.type_version);
        self.u32(h.id);
        self.u32(h.arch_id);
        self.str(&h.name);
        self.str(&h.arch_name);
        if !own[0] {
            self.bytes(&h.pre);
        }
        if !own[1] {
            self.bytes(&h.tail);
        }
        if !own[2] {
            self.header(&h.header);
        }
    }

    fn header(&mut self, h: &Header) {
        self.u8(h.ver_state);
        self.u8(u8::from(h.extra64.is_some()));
        if let Some(x) = h.extra64 {
            self.raw(&x.to_le_bytes());
        }
        for (i, s) in h.slots.iter().enumerate() {
            self.u16(s.tex_lib_id);
            self.image(h, i, &s.image);
            self.str(&s.name);
        }
        self.image(h, THUMB, &h.thumb);
        self.str(&h.description);
        self.bytes(&h.positions);
    }

    fn image(&mut self, h: &Header, place: usize, i: &Option<Stored>) {
        let Some(i) = i else { return self.u8(0) };
        let same = |x: &Option<Stored>| x.as_ref().is_some_and(|x| x.png.rev == i.png.rev);
        let old = images(&self.before.head.header).position(same).map(|at| (2, at));
        let known = old.or_else(|| images(h).take(place).position(same).map(|at| (3, at)));
        self.u8(known.map_or(1, |(how, _)| how));
        self.raw(&i.marker.to_le_bytes());
        match known {
            Some((_, at)) => self.u8(at as u8),
            None => self.bytes(&i.png.bytes),
        }
    }

    /// The parts of the list after, where `p` says which are the base's.
    fn parts(&mut self, after: &Design, p: &[PatchPart]) {
        // A run of the base's parts is one record.
        let follows = |i: usize| matches!((&p[i - 1], &p[i]), (PatchPart::Kept(a), PatchPart::Kept(b)) if a + 1 == *b);
        let starts: Vec<usize> = (0..p.len()).filter(|&i| i == 0 || !follows(i)).collect();
        self.count(starts.len());
        let mut given: HashMap<Rev, u32> = HashMap::new();
        for (k, &i) in starts.iter().enumerate() {
            if let PatchPart::Kept(first) = &p[i] {
                self.u8(0);
                self.u32(*first);
                self.count(starts.get(k + 1).copied().unwrap_or(p.len()) - i);
                continue;
            }
            // The list the patch was made from has the part itself, whose number tells one that is there twice.
            let number = given.len() as u32;
            if let Some(n) = after.parts.get(i).and_then(|x| given.insert(x.rev, number)) {
                after.parts.get(i).map(|x| given.insert(x.rev, n));
                self.u8(3);
                self.u32(n);
                continue;
            }
            match &p[i] {
                PatchPart::Kept(_) => {}
                PatchPart::Whole(x) => {
                    self.u8(1);
                    let body = match &x.body {
                        PartBody::List { mesh, suffix } => PatchBody::List { mesh: all_columns(mesh), suffix: suffix.clone() },
                        PartBody::Quad { mesh, suffix } => PatchBody::Quad { mesh: all_columns(mesh), suffix: suffix.clone() },
                        PartBody::State(s) => PatchBody::State { current: s.current, meshes: s.meshes.iter().map(|m| (m.state, all_columns(&m.mesh))).collect(), rest: s.rest.clone() },
                        PartBody::Path(b) => PatchBody::Path(b.clone()),
                    };
                    self.part(&PatchFields { id: x.id, ty: x.ty, stored_ty: x.stored_ty, read_version: x.read_version, header: x.header.clone(), body }, true);
                }
                PatchPart::Changed { base, part } => {
                    self.u8(2);
                    self.u32(*base);
                    self.part(part, false);
                }
            }
        }
    }

    fn part(&mut self, p: &PatchFields, whole: bool) {
        self.u16(p.id.0);
        self.u8(p.ty);
        self.u8(u8::from(p.stored_ty.is_some()) | u8::from(p.read_version.is_some()) << 1);
        self.u8(p.stored_ty.unwrap_or(0));
        self.u8(p.read_version.unwrap_or(0));
        let h = &p.header;
        self.raw(&[h.bits, h.version, u8::from(h.long_bits)]);
        self.u32(h.arch_id);
        self.raw(&h.steam_id.to_le_bytes());
        self.str(&h.arch_name);
        self.str(&h.group);
        match &p.body {
            PatchBody::List { mesh, suffix } => {
                self.u8(0);
                self.mesh(mesh, whole);
                self.bytes(suffix);
            }
            PatchBody::Quad { mesh, suffix } => {
                self.u8(1);
                self.mesh(mesh, whole);
                self.bytes(suffix);
            }
            PatchBody::State { current, meshes, rest } => {
                // The file has the count in a byte too, so no design has more.
                self.raw(&[2, current.0, meshes.len() as u8]);
                for (state, m) in meshes {
                    self.u8(state.0);
                    self.mesh(m, whole);
                }
                self.bytes(rest);
            }
            PatchBody::Path(b) => {
                self.u8(3);
                self.bytes(b);
            }
        }
    }

    fn mesh(&mut self, m: &PatchMesh, whole: bool) {
        let PatchMesh::Columns(c) = m else { return self.u8(0) };
        let there = [c.pos.is_some(), c.topo.is_some(), c.nrm.is_some(), c.uv.is_some(), c.attrs.is_some(), c.trail.is_some(), c.edges.is_some(), c.groups.is_some()];
        self.u8(there.iter().enumerate().fold(0, |n, (i, there)| n | u8::from(*there) << i));
        if let Some(x) = &c.pos {
            self.column(POS, x.address(), whole, |o| o.vectors(x));
        }
        if let Some(x) = &c.topo {
            self.column(TOPO, x.address(), whole, |o| {
                o.count(x.kind.len());
                o.pad();
                o.raw(&x.kind);
                o.table(&x.start);
            });
        }
        if let Some(x) = &c.nrm {
            self.column(NRM, x.address(), whole, |o| o.vectors(x));
        }
        if let Some(x) = &c.uv {
            self.column(UV, x.address(), whole, |o| {
                let (size, b) = match x {
                    Uvs::F32(c) => (4, col_bytes(c)),
                    Uvs::F64(c) => (8, col_bytes(c)),
                };
                o.u8(size);
                o.count(x.len());
                o.pad();
                o.raw(b);
            });
        }
        if let Some(x) = &c.attrs {
            self.column(ATTRS, x.address(), whole, |o| {
                o.count(x.blocks());
                o.count(x.of.len());
                o.table(&x.at);
                o.table(&x.of);
                o.raw(&x.bytes);
            });
        }
        match &c.trail {
            None => {}
            Some(None) => self.u8(3),
            Some(Some(x)) => self.column(TRAIL, x.address(), whole, |o| {
                o.count(x.at.len() - 1);
                o.table(&x.at);
                o.raw(&x.bytes);
            }),
        }
        match &c.edges {
            None => {}
            Some(None) => self.u8(3),
            Some(Some(x)) => self.column(EDGES, x.address(), whole, |o| {
                o.count(x.start.len() - 1);
                o.table(&x.start);
                o.count(x.seg.len());
                o.pad();
                o.raw(x.seg.as_flattened());
            }),
        }
        match &c.groups {
            None => {}
            Some(None) => self.u8(3),
            Some(Some(x)) => self.column(GROUPS, x.address(), whole, |o| {
                o.count(x.of.len());
                o.table(&x.of);
            }),
        }
    }

    fn vectors(&mut self, c: &Col<V3>) {
        self.count(c.len());
        self.pad();
        self.raw(col_bytes(c));
    }
    fn table(&mut self, a: &[u32]) {
        self.pad();
        self.raw(u32_bytes(a));
    }

    /// A column by its number when it was given before, by its place when a whole part takes it from the base, else itself.
    fn column(&mut self, kind: u8, at: usize, whole: bool, write: impl FnOnce(&mut Self)) {
        let key = (kind, at);
        if let Some(n) = self.given.get(&key).copied() {
            self.u8(1);
            return self.u32(n);
        }
        if whole {
            let base = self.base.get_or_init(|| base_columns(self.before));
            if let Some(&(place, mesh)) = base.get(&key) {
                self.u8(2);
                self.u32(place);
                return self.u8(mesh);
            }
        }
        self.given.insert(key, self.given.len() as u32);
        self.u8(0);
        write(self);
    }
}

fn base_columns(d: &Design) -> HashMap<(u8, usize), (u32, u8)> {
    let mut out = HashMap::new();
    for (i, p) in d.parts.iter().enumerate() {
        for (k, m) in p.meshes().enumerate().take(256) {
            for key in columns_at(m) {
                out.entry(key).or_insert((i as u32, k as u8));
            }
        }
    }
    out
}

/// What leads from one design to the other as bytes; None when they are the same.
pub fn patch_bytes(before: &Design, after: &Design) -> Result<Option<Bytes>, SohError> {
    let p = diff_design(before, after);
    if p.head.is_none() && p.parts.is_none() {
        return Ok(None);
    }
    let base = OnceLock::new();
    let write = |to: Option<Fill<u8>>| {
        let mut o = Out { before, to, n: 0, given: HashMap::new(), base: &base };
        o.u32(PATCH_MAGIC);
        o.u32(u32::from(p.head.is_some()) | u32::from(p.parts.is_some()) << 1);
        if let Some(h) = &p.head {
            o.head(&h.head);
        }
        if let Some(l) = &p.parts {
            o.parts(after, l);
        }
        o
    };
    let n = write(None).n;
    // It, and its copy on the way out.
    room(n, n)?;
    Ok(write(Some(Fill::new(n))).to.map(Fill::done))
}

// ------------------------------------------------------------------ reading a patch

#[cold]
fn unfit(why: impl std::fmt::Display) -> SohError {
    SohError::new(format!("the patch is for another design: {why}"))
}

enum Given {
    Vectors(u8, Col<V3>),
    Topo(Arc<Topo>),
    Uv(Uvs),
    Attrs(Arc<Attrs>),
    Trail(Arc<Trail>),
    Edges(Arc<Edges>),
    Groups(Arc<Groups>),
}

/// How a column is given.
enum Source {
    Here,
    Before(usize),
    Base(Arc<Mesh>),
    None,
}

struct In<'a> {
    before: &'a Arc<Design>,
    b: &'a [u8],
    at: usize,
    given: Vec<Given>,
}

impl<'a> In<'a> {
    fn raw(&mut self, n: usize) -> Result<&'a [u8], SohError> {
        let b = self.b.get(self.at..).and_then(|rest| rest.get(..n)).ok_or_else(|| unfit(format!("it ends early, at byte {}", self.b.len())))?;
        self.at += n;
        Ok(b)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], SohError> {
        let mut out = [0; N];
        out.copy_from_slice(self.raw(N)?);
        Ok(out)
    }
    fn u8(&mut self) -> Result<u8, SohError> {
        self.array::<1>().map(|[x]| x)
    }
    fn u16(&mut self) -> Result<u16, SohError> {
        self.array().map(u16::from_le_bytes)
    }
    fn u32(&mut self) -> Result<u32, SohError> {
        self.array().map(u32::from_le_bytes)
    }
    fn i64(&mut self) -> Result<i64, SohError> {
        self.array().map(i64::from_le_bytes)
    }
    fn count(&mut self) -> Result<usize, SohError> {
        self.u32().map(|n| n as usize)
    }
    fn pad(&mut self) -> Result<(), SohError> {
        self.raw(self.at.next_multiple_of(8) - self.at).map(drop)
    }
    /// `n` things of `size` bytes, after the padding.
    fn many(&mut self, n: usize, size: usize) -> Result<&'a [u8], SohError> {
        self.pad()?;
        self.raw(n.checked_mul(size).ok_or_else(|| unfit("a count is too large"))?)
    }
    fn str(&mut self) -> Result<Option<QStr>, SohError> {
        let n = self.u32()?;
        if n == NULL {
            return Ok(None);
        }
        let b = self.raw((n as usize).checked_mul(2).ok_or_else(|| unfit("a count is too large"))?)?;
        Ok(Some(b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect()))
    }
    fn bytes(&mut self) -> Result<&'a [u8], SohError> {
        let n = self.count()?;
        self.many(n, 1)
    }
    fn u32s(&mut self, n: usize) -> Result<Box<[u32]>, SohError> {
        Ok(self.many(n, 4)?.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect())
    }
    /// A table of `n` starts and an end: from 0 on, never falling.
    fn table(&mut self, n: usize) -> Result<Box<[u32]>, SohError> {
        let t = self.u32s(n + 1)?;
        if t[0] != 0 || !t.is_sorted() {
            return Err(unfit("a table is out of order"));
        }
        Ok(t)
    }

    fn head(&mut self) -> Result<PatchHead, SohError> {
        let was = &self.before.head;
        let own = self.u8()?;
        let design_type = match self.u8()? {
            1 => DesignType::Spacecraft,
            2 => DesignType::Building,
            t => return Err(unfit(format!("it has the design type {t}"))),
        };
        let (type_version, id, arch_id) = (self.u8()?, self.u32()?, self.u32()?);
        let (name, arch_name) = (self.str()?, self.str()?);
        let pre = if own & 1 != 0 { was.pre.clone() } else { self.bytes()?.into() };
        let tail = if own & 2 != 0 { was.tail.clone() } else { self.bytes()?.into() };
        let header = if own & 4 != 0 { was.header.clone() } else { Arc::new(self.header(&was.header)?) };
        Ok(PatchHead { head: Arc::new(DesignHead { design_type, type_version, id, arch_id, name, arch_name, header, pre, tail }), kept: 0 })
    }

    fn header(&mut self, was: &Header) -> Result<Header, SohError> {
        let ver_state = self.u8()?;
        let extra64 = if self.u8()? != 0 { Some(self.i64()?) } else { None };
        let mut h = Header { ver_state, extra64, slots: empty_slots([0; PALETTE_SIZE]), thumb: None, description: None, positions: [].into(), memo: OnceLock::new() };
        for i in 0..PALETTE_SIZE {
            h.slots[i].tex_lib_id = self.u16()?;
            h.slots[i].image = self.image(was, &h, i)?;
            h.slots[i].name = self.str()?;
        }
        h.thumb = self.image(was, &h, THUMB)?;
        h.description = self.str()?;
        h.positions = self.bytes()?.into();
        Ok(h)
    }

    fn image(&mut self, was: &Header, so_far: &Header, place: usize) -> Result<Option<Stored>, SohError> {
        let how = self.u8()?;
        if how == 0 {
            return Ok(None);
        }
        let marker = self.array().map(i32::from_le_bytes)?;
        let png = match how {
            1 => Arc::new(Png { rev: Rev::mint(), bytes: self.bytes()?.into(), memo: OnceLock::new() }),
            _ => {
                let at = usize::from(self.u8()?);
                let from = if how == 2 { images(was).nth(at) } else { images(so_far).take(place).nth(at) };
                from.and_then(|i| i.as_ref()).map(|i| i.png.clone()).ok_or_else(|| unfit(format!("it names an image {at} that isn't there")))?
            }
        };
        Ok(Some(Stored { marker, png }))
    }

    fn base(&self, i: u32) -> Result<&'a Arc<Part>, SohError> {
        let parts = &self.before.parts;
        parts.get(i as usize).ok_or_else(|| unfit(format!("it names part index {i} of {}", parts.len())))
    }

    fn parts(&mut self) -> Result<Box<[PatchPart]>, SohError> {
        let (mut out, mut given) = (vec![], vec![]);
        for _ in 0..self.u32()? {
            let part = match self.u8()? {
                0 => {
                    let (first, n) = (self.u32()?, self.u32()?);
                    let end = first.checked_add(n).filter(|end| *end as usize <= self.before.parts.len());
                    let end = end.ok_or_else(|| unfit(format!("it names part index {} of {}", u64::from(first) + u64::from(n).saturating_sub(1), self.before.parts.len())))?;
                    out.extend((first..end).map(PatchPart::Kept));
                    continue;
                }
                1 => Arc::new(self.whole()?),
                2 => {
                    let i = self.u32()?;
                    let base = self.base(i)?;
                    let fields = self.fields(Some(base))?;
                    Arc::new(patch_part(base, &fields).ok_or_else(|| unfit(format!("part index {i} has another kind of body")))?)
                }
                3 => {
                    let n = self.count()?;
                    out.push(PatchPart::Whole(given.get(n).cloned().ok_or_else(|| unfit(format!("it names a part {n} it hasn't given")))?));
                    continue;
                }
                n => return Err(unfit(format!("it has a record of the unknown kind {n}"))),
            };
            given.push(part.clone());
            out.push(PatchPart::Whole(part));
        }
        Ok(out.into())
    }

    /// A part's fields; `base`: the part whose meshes it may leave columns to.
    fn fields(&mut self, base: Option<&Part>) -> Result<PatchFields, SohError> {
        let (id, ty, has) = (PartId(self.u16()?), self.u8()?, self.u8()?);
        let (stored, read) = (self.u8()?, self.u8()?);
        let [bits, version, long_bits] = self.array()?;
        let header = PartHeader { bits, version, long_bits: long_bits != 0, arch_id: self.u32()?, steam_id: self.i64()?, arch_name: self.str()?, group: self.str()? };
        let of = |k: usize| base.and_then(|p| p.meshes().nth(k));
        let body = match self.u8()? {
            0 => PatchBody::List { mesh: self.mesh(of(0))?, suffix: self.bytes()?.into() },
            1 => PatchBody::Quad { mesh: self.mesh(of(0))?, suffix: self.bytes()?.into() },
            2 => {
                let (current, n) = (StateId(self.u8()?), self.u8()?);
                let meshes = (0..usize::from(n)).map(|k| Ok((StateId(self.u8()?), self.mesh(of(k))?))).collect::<Result<_, SohError>>()?;
                PatchBody::State { current, meshes, rest: self.bytes()?.into() }
            }
            3 => PatchBody::Path(self.bytes()?.into()),
            n => return Err(unfit(format!("part {id} has a body of the unknown kind {n}"))),
        };
        Ok(PatchFields { id, ty, stored_ty: (has & 1 != 0).then_some(stored), read_version: (has & 2 != 0).then_some(read), header, body })
    }

    fn whole(&mut self) -> Result<Part, SohError> {
        let p = self.fields(None)?;
        let body = match p.body {
            PatchBody::List { mesh, suffix } => PartBody::List { mesh: self.made(mesh)?, suffix },
            PatchBody::Quad { mesh, suffix } => PartBody::Quad { mesh: self.made(mesh)?, suffix },
            PatchBody::State { current, meshes, rest } => {
                let meshes = meshes.into_vec().into_iter().map(|(state, m)| Ok(StateMesh { state, mesh: self.made(m)? })).collect::<Result<_, SohError>>()?;
                PartBody::State(Arc::new(StateBody { current, meshes, rest, memo: OnceLock::new() }))
            }
            PatchBody::Path(b) => PartBody::Path(b),
        };
        Ok(Part { rev: Rev::mint(), id: p.id, ty: p.ty, stored_ty: p.stored_ty, read_version: p.read_version, header: p.header, body, memo: OnceLock::new() })
    }

    /// The mesh of a whole part's columns, which `mesh` has looked at.
    fn made(&self, m: PatchMesh) -> Result<Arc<Mesh>, SohError> {
        let missing = || unfit("a whole part lacks a column");
        let PatchMesh::Columns(c) = m else { return Err(missing()) };
        let c = *c;
        let columns = Columns {
            pos: c.pos.ok_or_else(missing)?,
            topo: c.topo.ok_or_else(missing)?,
            nrm: c.nrm.ok_or_else(missing)?,
            uv: c.uv.ok_or_else(missing)?,
            attrs: c.attrs.ok_or_else(missing)?,
            trail: c.trail.ok_or_else(missing)?,
            edges: c.edges.ok_or_else(missing)?,
            hints: None,
            groups: c.groups.ok_or_else(missing)?,
        };
        Ok(columns.finish(None))
    }

    fn mesh(&mut self, base: Option<&Arc<Mesh>>) -> Result<PatchMesh, SohError> {
        let bits = self.u8()?;
        if bits == 0 && base.is_some() {
            return Ok(PatchMesh::Same);
        }
        if base.is_none() && bits != ALL {
            return Err(unfit("a mesh lacks its columns"));
        }
        let mut c = PatchColumns::default();
        if bits & POS != 0 {
            c.pos = Some(self.vectors(POS, |m| &m.shape.pos)?);
        }
        if bits & TOPO != 0 {
            c.topo = Some(self.topo()?);
        }
        if bits & NRM != 0 {
            c.nrm = Some(self.vectors(NRM, |m| &m.nrm)?);
        }
        if bits & UV != 0 {
            c.uv = Some(self.uvs()?);
        }
        if bits & ATTRS != 0 {
            c.attrs = Some(self.attrs()?);
        }
        if bits & TRAIL != 0 {
            c.trail = Some(self.trail()?);
        }
        if bits & EDGES != 0 {
            c.edges = Some(self.edges()?);
        }
        if bits & GROUPS != 0 {
            c.groups = Some(self.groups()?);
        }
        check_ends(&c, base.map(|m| &**m))?;
        Ok(PatchMesh::Columns(Box::new(c)))
    }

    fn source(&mut self) -> Result<Source, SohError> {
        Ok(match self.u8()? {
            0 => Source::Here,
            1 => Source::Before(self.count()?),
            2 => {
                let (place, k) = (self.u32()?, usize::from(self.u8()?));
                let m = self.base(place)?.meshes().nth(k);
                Source::Base(m.cloned().ok_or_else(|| unfit(format!("it names mesh {k} of part index {place}")))?)
            }
            3 => Source::None,
            n => return Err(unfit(format!("it has a column given in the unknown way {n}"))),
        })
    }

    fn vectors(&mut self, kind: u8, of: fn(&Mesh) -> &Col<V3>) -> Result<Col<V3>, SohError> {
        match self.source()? {
            Source::Base(m) => Ok(of(&m).clone()),
            Source::Before(n) => match self.given.get(n) {
                Some(Given::Vectors(k, c)) if *k == kind => Ok(c.clone()),
                _ => Err(no_column(n)),
            },
            Source::Here => {
                let n = self.count()?;
                let c = Col::read(self.many(n, 24)?).ok_or_else(|| no_column(n))?;
                self.given.push(Given::Vectors(kind, c.clone()));
                Ok(c)
            }
            Source::None => Err(unfit("a mesh lacks its columns")),
        }
    }

    fn topo(&mut self) -> Result<Arc<Topo>, SohError> {
        match self.source()? {
            Source::Base(m) => Ok(m.shape.topo.clone()),
            Source::Before(n) => match self.given.get(n) {
                Some(Given::Topo(t)) => Ok(t.clone()),
                _ => Err(no_column(n)),
            },
            Source::Here => {
                let n = self.count()?;
                let (kind, start) = (self.many(n, 1)?, self.table(n)?);
                let right = |(k, s): (&u8, &[u32])| match k {
                    1 | 2 => s[1] - s[0] == u32::from(*k),
                    k => *k == 3,
                };
                if !kind.iter().zip(start.windows(2)).all(right) {
                    return Err(unfit("a face has another number of triangles than its kind"));
                }
                let t = Arc::new(Topo { kind: kind.into(), start });
                self.given.push(Given::Topo(t.clone()));
                Ok(t)
            }
            Source::None => Err(unfit("a mesh lacks its columns")),
        }
    }

    fn uvs(&mut self) -> Result<Uvs, SohError> {
        match self.source()? {
            Source::Base(m) => Ok(m.uv.clone()),
            Source::Before(n) => match self.given.get(n) {
                Some(Given::Uv(c)) => Ok(c.clone()),
                _ => Err(no_column(n)),
            },
            Source::Here => {
                let (size, n) = (self.u8()?, self.count()?);
                let c = match size {
                    4 => Col::read(self.many(n, 8)?).map(Uvs::F32),
                    8 => Col::read(self.many(n, 16)?).map(Uvs::F64),
                    _ => None,
                };
                let c = c.ok_or_else(|| unfit(format!("it has texture coordinates of {size} bytes")))?;
                self.given.push(Given::Uv(c.clone()));
                Ok(c)
            }
            Source::None => Err(unfit("a mesh lacks its columns")),
        }
    }

    fn attrs(&mut self) -> Result<Arc<Attrs>, SohError> {
        match self.source()? {
            Source::Base(m) => Ok(m.attrs.clone()),
            Source::Before(n) => match self.given.get(n) {
                Some(Given::Attrs(a)) => Ok(a.clone()),
                _ => Err(no_column(n)),
            },
            Source::Here => {
                let (blocks, faces) = (self.count()?, self.count()?);
                let (at, of) = (self.table(blocks)?, self.u32s(faces)?);
                if of.iter().any(|b| *b as usize >= blocks) {
                    return Err(unfit("a face names an attribute block that isn't there"));
                }
                let a = Arc::new(Attrs { bytes: self.raw(at[blocks] as usize)?.into(), at, of });
                self.given.push(Given::Attrs(a.clone()));
                Ok(a)
            }
            Source::None => Err(unfit("a mesh lacks its columns")),
        }
    }

    fn trail(&mut self) -> Result<Option<Arc<Trail>>, SohError> {
        match self.source()? {
            Source::Base(m) => Ok(m.trail.clone()),
            Source::Before(n) => match self.given.get(n) {
                Some(Given::Trail(t)) => Ok(Some(t.clone())),
                _ => Err(no_column(n)),
            },
            Source::Here => {
                let n = self.count()?;
                let at = self.table(n)?;
                let t = Arc::new(Trail { bytes: self.raw(at[n] as usize)?.into(), at });
                self.given.push(Given::Trail(t.clone()));
                Ok(Some(t))
            }
            Source::None => Ok(None),
        }
    }

    fn edges(&mut self) -> Result<Option<Arc<Edges>>, SohError> {
        match self.source()? {
            Source::Base(m) => Ok(m.edges.clone()),
            Source::Before(n) => match self.given.get(n) {
                Some(Given::Edges(e)) => Ok(Some(e.clone())),
                _ => Err(no_column(n)),
            },
            Source::Here => {
                let n = self.count()?;
                let (start, segments) = (self.table(n)?, self.count()?);
                if start[n] as usize != segments {
                    return Err(unfit("a mesh has another number of edges than its faces"));
                }
                let e = Arc::new(Edges { start, seg: self.many(segments, 48)?.as_chunks::<48>().0.into() });
                self.given.push(Given::Edges(e.clone()));
                Ok(Some(e))
            }
            Source::None => Ok(None),
        }
    }

    fn groups(&mut self) -> Result<Option<Arc<Groups>>, SohError> {
        match self.source()? {
            Source::Base(m) => Ok(m.groups.clone()),
            Source::Before(n) => match self.given.get(n) {
                Some(Given::Groups(g)) => Ok(Some(g.clone())),
                _ => Err(no_column(n)),
            },
            Source::Here => {
                let n = self.count()?;
                let of = self.u32s(n)?;
                if of.iter().enumerate().any(|(f, g)| *g as usize > f || of[*g as usize] != *g) {
                    return Err(unfit("a group of faces isn't named by its lowest face"));
                }
                let g = Arc::new(Groups { of });
                self.given.push(Given::Groups(g.clone()));
                Ok(Some(g))
            }
            Source::None => Ok(None),
        }
    }
}

#[cold]
fn no_column(n: usize) -> SohError {
    unfit(format!("it names a column {n} it hasn't given"))
}

/// Checks a mesh's columns against each other, those a changed part leaves out being the base's.
fn check_ends(c: &PatchColumns, base: Option<&Mesh>) -> Result<(), SohError> {
    let corners = c.pos.as_ref().or(base.map(|m| &m.shape.pos)).map_or(0, Col::len);
    let normals = c.nrm.as_ref().or(base.map(|m| &m.nrm)).map_or(0, Col::len);
    let uvs = c.uv.as_ref().or(base.map(|m| &m.uv)).map_or(0, Uvs::len);
    let topo = c.topo.as_ref().or(base.map(|m| &m.shape.topo));
    let faces = topo.map_or(0, |t| t.kind.len());
    let ends = topo.map_or(0, |t| t.start[faces] as usize * 3);
    let attrs = c.attrs.as_ref().or(base.map(|m| &m.attrs));
    let attrs_fit = attrs.is_some_and(|a| if a.of.is_empty() { faces == 0 || a.blocks() > 0 } else { a.of.len() == faces });
    let trail = c.trail.as_ref().map_or(base.and_then(|m| m.trail.as_ref()), Option::as_ref);
    let edges = c.edges.as_ref().map_or(base.and_then(|m| m.edges.as_ref()), Option::as_ref);
    let groups = c.groups.as_ref().map_or(base.and_then(|m| m.groups.as_ref()), Option::as_ref);
    let fit = groups.is_none_or(|g| g.of.len() == faces) && ends == corners && normals == corners && uvs == corners && attrs_fit && trail.is_none_or(|t| t.at.len() == corners + 1) && edges.is_none_or(|e| e.start.len() == faces + 1);
    if fit { Ok(()) } else { Err(unfit("the columns of a mesh have different lengths")) }
}

/// A patch's bytes as a patch of `before`, with every part whole.
pub fn read_patch(before: &Arc<Design>, b: &[u8]) -> Result<DesignPatch, SohError> {
    // What is made of it is about its size.
    room(b.len(), 0)?;
    let mut r = In { before, b, at: 0, given: vec![] };
    if r.u32()? != PATCH_MAGIC {
        return Err(unfit("it isn't a patch this version reads"));
    }
    let flags = r.u32()?;
    let head = if flags & 1 != 0 { Some(r.head()?) } else { None };
    let parts = if flags & 2 != 0 { Some(r.parts()?) } else { None };
    if r.at != b.len() {
        return Err(unfit(format!("it goes on after its end, at byte {}", r.at)));
    }
    Ok(DesignPatch { head, parts })
}

// ------------------------------------------------------------------ the companion by section

fn same_opt<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// Whether two texture lists are the same but for their pixels and unsaved images. A copy that isn't told of a change edits the state
/// before it, and takes the change back: so the list is taken apart by name, and a new field doesn't compile until it is asked for here.
fn same_but_paint(a: &Option<Arc<SurfaceEntry>>, b: &Option<Arc<SurfaceEntry>>) -> bool {
    let (Some(a), Some(b)) = (a, b) else { return a.is_none() && b.is_none() };
    if Arc::ptr_eq(a, b) {
        return true;
    }
    let SurfaceEntry { textures, pins, repeat_size, seams, uv_pins, detail, own_texels, overlays, unsaved: _, stacks, colors, pixels: _, baked_light, marks, lines, screen_styles, shown } = &**a;
    Arc::ptr_eq(textures, &b.textures)
        && Arc::ptr_eq(pins, &b.pins)
        && *repeat_size == b.repeat_size
        && same_opt(seams, &b.seams)
        && same_opt(uv_pins, &b.uv_pins)
        && same_opt(detail, &b.detail)
        && same_opt(own_texels, &b.own_texels)
        && same_opt(overlays, &b.overlays)
        && same_opt(stacks, &b.stacks)
        && same_opt(colors, &b.colors)
        && same_opt(baked_light, &b.baked_light)
        && same_opt(marks, &b.marks)
        && same_opt(lines, &b.lines)
        && same_opt(screen_styles, &b.screen_styles)
        && *shown == b.shown
}

fn or_gone<T: Js>(x: &Option<T>) -> Value {
    x.as_ref().map_or(Value::Undef, Js::js)
}

/// A section as it is, the surface without its pixels and unsaved images.
fn value_of(c: &Companion, k: CompanionKey) -> Value {
    use CompanionKey::*;
    match k {
        StationSets => c.station_sets.js(),
        Probes => c.probes.js(),
        References => c.references.js(),
        Symmetry => c.symmetry.js(),
        Links => c.links.js(),
        Sketches => c.sketches.js(),
        Names => c.names.js(),
        HiddenFaces => c.hidden_faces.js(),
        Doors => c.doors.js(),
        Library => or_gone(&c.library),
        Props => or_gone(&c.props),
        Surface => or_gone(&c.surface.as_deref().map(|s| SurfaceEntry { pixels: None, unsaved: None, ..s.clone() })),
        Systems => or_gone(&c.systems),
        NewPartType => or_gone(&c.new_part_type),
        Rooms => or_gone(&c.rooms),
        Groups => or_gone(&c.groups),
        Folding => or_gone(&c.folding),
        Drawings => or_gone(&c.drawings),
        Guide => or_gone(&c.guide),
        Ignored => or_gone(&c.ignored),
        Frames => c.frames.js(),
        FiringPoints => if c.firing_points.is_empty() { Value::Undef } else { c.firing_points.js() },
        SystemMarkers => or_gone(&c.system_markers),
        ModPacks => or_gone(&c.mod_packs),
    }
}

/// The sections that differ, as they are in `after`, with `cursor`, `other` and `unused` where those do; from None, every one
/// that is there. The surface's leaves out its pixels and unsaved images, so one where only those differ isn't in it.
pub fn sections(before: Option<&Companion>, after: &Companion) -> Result<Vec<Section>, SohError> {
    // A new field of the companion is a `CompanionKey` or has a `put` of its own below; it doesn't compile until it is named here.
    let Companion {
        station_sets: _, probes: _, references: _, symmetry: _, links: _, sketches: _, names: _, hidden_faces: _, doors: _, library: _, props: _, surface: _, systems: _,
        new_part_type: _, rooms: _, groups: _, folding: _, drawings: _, guide: _, ignored: _, frames: _, firing_points: _, system_markers: _, mod_packs: _, cursor, other, unused,
    } = after;
    let same = |b: &Companion, k: CompanionKey| b.same(after, k) || k == CompanionKey::Surface && same_but_paint(&b.surface, &after.surface);
    let mut out: Vec<Section> =
        CompanionKey::ALL.into_iter().filter(|k| before.is_none_or(|b| !same(b, *k))).map(|k| Section { key: k.name().to_owned(), value: value_of(after, k) }).collect();
    let mut put = |key: &str, same: bool, value: &dyn Fn() -> Value| {
        if !same {
            out.push(Section { key: key.to_owned(), value: value() });
        }
    };
    put("cursor", before.is_some_and(|b| b.cursor == *cursor), &|| or_gone(cursor));
    put("other", before.is_some_and(|b| Arc::ptr_eq(&b.other, other)), &|| other.js());
    put("unused", before.is_some_and(|b| same_opt(&b.unused, unused)), &|| or_gone(unused));
    if before.is_none() {
        out.retain(|s| s.value != Value::Undef);
    }
    Ok(out)
}

/// `c` with these sections, paint and images in it. The same `Arc` when there are none.
pub fn with_sections(c: &Arc<Companion>, sent: &Sent) -> Result<Arc<Companion>, SohError> {
    let pixels = if sent.pixels.is_empty() {
        None
    } else {
        sent.pixels.iter().try_for_each(fits)?;
        Some(apply_pixels(c.surface.as_ref().and_then(|s| s.pixels.as_deref()), &sent.pixels))
    };
    built(c, &sent.sections, pixels, &sent.images)
}

/// `c` with these sections, all its pixels when some are given, and these images made or dropped.
fn built(c: &Arc<Companion>, sections: &[Section], pixels: Option<Pixels>, images: &Rec<Option<Arc<str>>>) -> Result<Arc<Companion>, SohError> {
    if sections.is_empty() && pixels.is_none() && images.is_empty() {
        return Ok(c.clone());
    }
    let mut out = (**c).clone();
    for s in sections {
        set(&mut out, s)?;
    }
    if let Some(now) = &mut out.surface {
        // A section of it has no paint: that is the one there was, and what is given beside it.
        let mut s = (**now).clone();
        let was = c.surface.as_deref();
        s.pixels = pixels.map(Arc::new).or_else(|| was.and_then(|w| w.pixels.clone())).filter(|p| !p.is_empty());
        s.unsaved = was.and_then(|w| w.unsaved.clone());
        if !images.is_empty() {
            let mut all = s.unsaved.as_deref().cloned().unwrap_or_default();
            for (f, png) in images.iter() {
                match png {
                    Some(png) => all.insert(f.clone(), png.clone()),
                    None => drop(all.remove(f)),
                }
            }
            s.unsaved = (!all.is_empty()).then(|| Arc::new(all));
        }
        *now = Arc::new(s);
    }
    Ok(Arc::new(out))
}

/// Puts a section in a companion; one with no value is gone, or empty where a companion always has it.
fn set(c: &mut Companion, s: &Section) -> Result<(), SohError> {
    fn always<T: Js + Default>(v: &Value) -> Result<T, SohError> {
        if *v == Value::Undef { Ok(T::default()) } else { T::of(v) }
    }
    fn maybe<T: Js>(v: &Value) -> Result<Option<T>, SohError> {
        if *v == Value::Undef { Ok(None) } else { T::of(v).map(Some) }
    }
    use CompanionKey::*;
    let v = &s.value;
    match CompanionKey::ALL.into_iter().find(|k| k.name() == s.key) {
        Some(StationSets) => c.station_sets = always(v)?,
        Some(Probes) => c.probes = always(v)?,
        Some(References) => c.references = always(v)?,
        Some(Symmetry) => c.symmetry = always(v)?,
        Some(Links) => c.links = always(v)?,
        Some(Sketches) => c.sketches = always(v)?,
        Some(Names) => c.names = always(v)?,
        Some(HiddenFaces) => c.hidden_faces = always(v)?,
        Some(Doors) => c.doors = always(v)?,
        Some(Library) => c.library = maybe(v)?,
        Some(Props) => c.props = maybe(v)?,
        Some(Surface) => c.surface = maybe(v)?,
        Some(Systems) => c.systems = maybe(v)?,
        Some(NewPartType) => c.new_part_type = maybe(v)?,
        Some(Rooms) => c.rooms = maybe(v)?,
        Some(Groups) => c.groups = maybe(v)?,
        Some(Folding) => c.folding = maybe(v)?,
        Some(Drawings) => c.drawings = maybe(v)?,
        Some(Guide) => c.guide = maybe(v)?,
        Some(Ignored) => c.ignored = maybe(v)?,
        Some(Frames) => c.frames = always(v)?,
        Some(FiringPoints) => c.firing_points = always(v)?,
        Some(SystemMarkers) => c.system_markers = maybe(v)?,
        Some(ModPacks) => c.mod_packs = maybe(v)?,
        None => match &s.key[..] {
            "cursor" => c.cursor = maybe(v)?,
            "other" => c.other = always(v)?,
            "unused" => c.unused = maybe(v)?,
            k => return Err(SohError::arg(format!("a companion has no section {k}"))),
        },
    }
    Ok(())
}

/// The largest side a layer has (PaintStack's size is a u16).
const MOST_SIDE: u32 = 0xffff;

fn tiles_in(w: u32, h: u32) -> Option<usize> {
    let [across, down] = (1..=MOST_SIDE).contains(&w).then(|| tiles_of(w, h)).filter(|_| (1..=MOST_SIDE).contains(&h))?;
    Some(across as usize * down as usize)
}

fn fits(d: &PixelDelta) -> Result<(), SohError> {
    let gone = d.w == 0 && d.h == 0;
    if gone || tiles_in(d.w, d.h).is_some_and(|n| d.tiles.iter().all(|(i, _)| (*i as usize) < n)) { Ok(()) } else { Err(SohError::arg(format!("the pixels of {} don't fit its size", d.file))) }
}

/// Refuses pixels a caller gave whole with another number of tiles than their size has.
pub(super) fn whole_rasters(all: &Rec<Arc<Raster>>) -> Result<(), SohError> {
    match all.iter().find(|(_, r)| tiles_in(r.w, r.h) != Some(r.tiles.len())) {
        Some((f, _)) => Err(SohError::arg(format!("the pixels of {f} don't fit its size"))),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::surface_sheets::{Lines, Marks};

    #[test]
    fn a_step_that_changes_only_marks_lines_or_screen_styles_is_sent() {
        let of = |e: SurfaceEntry| Companion { surface: Some(Arc::new(e)), ..Companion::default() };
        let e = SurfaceEntry { marks: Some(Arc::new(Marks::default())), lines: Some(Arc::new(Lines::default())), screen_styles: Some(Arc::default()), ..SurfaceEntry::default() };
        let before = of(e.clone());
        let sent = |e: SurfaceEntry| sections(Some(&before), &Companion { surface: Some(Arc::new(e)), ..before.clone() }).unwrap().iter().map(|s| s.key.clone()).collect::<Vec<_>>();
        assert!(sent(SurfaceEntry { pixels: Some(Arc::default()), unsaved: Some(Arc::default()), ..e.clone() }).is_empty());
        assert_eq!(sent(SurfaceEntry { marks: Some(Arc::new(Marks::default())), ..e.clone() }), ["surface"]);
        assert_eq!(sent(SurfaceEntry { lines: None, ..e.clone() }), ["surface"]);
        assert_eq!(sent(SurfaceEntry { screen_styles: Some(Arc::default()), ..e.clone() }), ["surface"]);
    }
}

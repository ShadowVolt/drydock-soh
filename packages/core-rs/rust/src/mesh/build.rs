// SPDX-License-Identifier: MIT
//! Making meshes: `MeshBuilder`, a corner at a time and then a face over the corners since the last one; and `Columns`,
//! for a mesh whose corners stay in place and some of whose columns change. Both end in `finish`, which puts the
//! columns in their one form (mod.rs), checks their lengths against each other, and hands back the source mesh's own
//! columns wherever they are equal bit for bit: its `Shape` when positions and faces both are, and the source `Mesh`
//! itself when everything is.

use super::col::ColBuild;
use super::groups::GroupBuild;
use super::*;
use crate::vec3::same_bytes;
use std::collections::{HashMap, HashSet};

/// The columns of a mesh to be. `Columns::of` shares a mesh's; replace the ones that change, then `finish`.
pub struct Columns {
    pub pos: Col<V3>,
    pub topo: Arc<Topo>,
    pub nrm: Col<V3>,
    pub uv: Uvs,
    pub attrs: Arc<Attrs>,
    pub trail: Option<Arc<Trail>>,
    pub edges: Option<Arc<Edges>>,
    /// Set these by the hint rule every time (data-layout.md, section 5, rule 9), with `set_hints`: a moved face has none.
    pub hints: Option<Arc<Hints>>,
    /// These stay when corners move, unlike hints. Whoever sets `topo` sets them too.
    pub groups: Option<Arc<Groups>>,
}

fn same_arc<T: PartialEq>(a: &Arc<T>, b: &Arc<T>) -> bool {
    Arc::ptr_eq(a, b) || a == b
}

fn same_opt<T: PartialEq>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => same_arc(a, b),
        _ => false,
    }
}

impl Columns {
    pub fn of(m: &Mesh) -> Columns {
        Columns {
            pos: m.shape.pos.clone(),
            topo: m.shape.topo.clone(),
            nrm: m.nrm.clone(),
            uv: m.uv.clone(),
            attrs: m.attrs.clone(),
            trail: m.trail.clone(),
            edges: m.edges.clone(),
            hints: m.hints.clone(),
            groups: m.groups.clone(),
        }
    }

    /// Checks the lengths against each other, and puts UVs, hints and groups in their one form.
    fn check(mut self) -> Self {
        const OUT: &str = "columns out of step";
        let (n, faces) = (self.pos.len(), self.topo.kind.len());
        assert!(n.is_multiple_of(3) && self.nrm.len() == n && self.uv.len() == n, "{OUT}");
        assert!(self.topo.start.len() == faces + 1 && self.topo.start[faces] as usize * 3 == n, "{OUT}");
        assert!(self.attrs.of.is_empty() || self.attrs.of.len() == faces, "{OUT}");
        assert!(self.trail.as_ref().is_none_or(|t| t.at.len() == n + 1), "{OUT}");
        assert!(self.edges.as_ref().is_none_or(|e| e.start.len() == faces + 1), "{OUT}");
        assert!(self.hints.as_ref().is_none_or(|h| h.of.len() == faces), "{OUT}");
        assert!(self.groups.as_ref().is_none_or(|g| g.of.len() == faces), "{OUT}");
        self.uv = self.uv.narrow();
        self.hints = self.hints.take().and_then(Hints::one_form);
        self.groups = self.groups.take().and_then(Groups::one_form);
        self
    }

    /// The mesh of these columns, sharing the source's equal ones.
    pub fn finish(self, source: Option<&Arc<Mesh>>) -> Arc<Mesh> {
        let c = self.check();
        let Some(s) = source else { return Arc::new(c.fresh(None)) };
        let (pos, topo) = (c.pos.same_bits(&s.shape.pos), same_arc(&c.topo, &s.shape.topo));
        let (nrm, uv, attrs) = (c.nrm.same_bits(&s.nrm), c.uv.same_bits(&s.uv), same_arc(&c.attrs, &s.attrs));
        let (trail, edges, hints) = (same_opt(&c.trail, &s.trail), same_opt(&c.edges, &s.edges), same_opt(&c.hints, &s.hints));
        let groups = same_opt(&c.groups, &s.groups);
        if pos && topo && nrm && uv && attrs && trail && edges && hints && groups {
            return s.clone();
        }
        let c = Columns {
            pos: if pos { s.shape.pos.clone() } else { c.pos },
            topo: if topo { s.shape.topo.clone() } else { c.topo },
            nrm: if nrm { s.nrm.clone() } else { c.nrm },
            uv: if uv { s.uv.clone() } else { c.uv },
            attrs: if attrs { s.attrs.clone() } else { c.attrs },
            trail: if trail { s.trail.clone() } else { c.trail },
            edges: if edges { s.edges.clone() } else { c.edges },
            hints: if hints { s.hints.clone() } else { c.hints },
            groups: if groups { s.groups.clone() } else { c.groups },
        };
        Arc::new(c.fresh((pos && topo).then(|| s.shape.clone())))
    }

    /// The mesh of columns another instance sent beside a base's own: no content is compared, as the sender left out what
    /// is the same. The base's `Shape` when positions and faces both are its own.
    pub(crate) fn finish_sent(self, base: &Mesh) -> Arc<Mesh> {
        let shape = self.pos.same(&base.shape.pos) && Arc::ptr_eq(&self.topo, &base.shape.topo);
        Arc::new(self.check().fresh(shape.then(|| base.shape.clone())))
    }

    fn fresh(self, shape: Option<Arc<Shape>>) -> Mesh {
        let shape = shape.unwrap_or_else(|| Arc::new(Shape { rev: Rev::mint(), pos: self.pos, topo: self.topo, memo: OnceLock::new() }));
        Mesh {
            rev: Rev::mint(),
            shape,
            nrm: self.nrm,
            uv: self.uv,
            attrs: self.attrs,
            trail: self.trail,
            edges: self.edges,
            hints: self.hints,
            groups: self.groups,
            memo: OnceLock::new(),
        }
    }

    /// New trailers for some corners, by ascending corner.
    pub fn set_trailers<'t>(&mut self, new: impl IntoIterator<Item = (u32, &'t [u8])>) {
        let (old, n) = (self.trail.take(), self.pos.len() as u32);
        let old = |c: u32| old.as_ref().map_or(&[0][..], |t| t.of(c));
        let mut b = TrailBuild::default();
        let mut c = 0;
        for (k, t) in new {
            assert!(k >= c && k < n, "corners out of order");
            (c..k).for_each(|i| b.push(old(i)));
            b.push(t);
            c = k + 1;
        }
        (c..n).for_each(|i| b.push(old(i)));
        self.trail = b.done();
    }

    /// New attribute blocks for some faces, by ascending face.
    pub fn set_attrs<'t>(&mut self, new: impl IntoIterator<Item = (u32, &'t [u8])>) {
        let (old, n) = (self.attrs.clone(), self.topo.kind.len() as u32);
        let mut b = AttrBuild::new(n as usize);
        let mut f = 0;
        for (k, a) in new {
            assert!(k >= f && k < n, "faces out of order");
            (f..k).for_each(|i| b.push(old.of(i)));
            b.push(a);
            f = k + 1;
        }
        (f..n).for_each(|i| b.push(old.of(i)));
        self.attrs = b.done();
    }

    /// New hints for some faces, by ascending face; None takes a face's away.
    pub fn set_hints(&mut self, new: impl IntoIterator<Item = (u32, Option<Hint>)>) {
        let (old, n) = (self.hints.take(), self.topo.kind.len() as u32);
        let old = |f: u32| old.as_ref().and_then(|h| h.of(f));
        let mut b = HintBuild::default();
        let mut f = 0;
        for (k, h) in new {
            assert!(k >= f && k < n, "faces out of order");
            (f..k).for_each(|i| b.push(i as usize, old(i)));
            b.push(k as usize, h);
            f = k + 1;
        }
        (f..n).for_each(|i| b.push(i as usize, old(i)));
        self.hints = b.done();
    }

    /// New groups for some stored faces, in any order: each face and the name of its group. Faces of one name are one face,
    /// and a face not given keeps the name it has, the lowest face of its group. So to take a group apart, or a face out of
    /// one, name all of its faces, a face that is to stand alone by its own number.
    pub fn set_groups(&mut self, of: impl IntoIterator<Item = (u32, u32)>) {
        let n = self.topo.kind.len() as u32;
        let mut names: Vec<u32> = self.groups.as_ref().map_or_else(|| (0..n).collect(), |g| g.of.to_vec());
        for (f, name) in of {
            assert!(f < n && name < n, "a group of faces that aren't there");
            names[f as usize] = name;
        }
        self.groups = Groups::by_name(names.into_iter().map(Some));
    }
}

/// Which columns of two meshes are equal bit for bit. Groups aren't among them: an undo step holds them whole.
#[derive(Clone, Copy)]
pub(crate) struct SameColumns {
    pos: bool,
    topo: bool,
    nrm: bool,
    uv: bool,
    attrs: bool,
    trail: bool,
    edges: bool,
    hints: bool,
}

impl SameColumns {
    pub(crate) fn of(a: &Mesh, b: &Mesh) -> SameColumns {
        SameColumns {
            pos: a.shape.pos.same_bits(&b.shape.pos),
            topo: same_arc(&a.shape.topo, &b.shape.topo),
            nrm: a.nrm.same_bits(&b.nrm),
            uv: a.uv.same_bits(&b.uv),
            attrs: same_arc(&a.attrs, &b.attrs),
            trail: same_opt(&a.trail, &b.trail),
            edges: same_opt(&a.edges, &b.edges),
            hints: same_opt(&a.hints, &b.hints),
        }
    }

    /// The mesh a packed undo step makes again (model/packed.rs) of these runs of faces: with the numbers it had, and the
    /// columns that equal the shown mesh's its own. Only the others are made, one after another. The shown mesh's shape when
    /// that is the one the mesh had. `groups` is the mesh's own column, as a group's name shifts with the faces before it.
    pub(crate) fn splice(self, runs: &[(&Mesh, Range<u32>)], shown: &Mesh, groups: Option<Arc<Groups>>, rev: Rev, shape: Rev) -> Arc<Mesh> {
        let faces: usize = runs.iter().map(|(_, r)| r.len()).sum();
        let corners = |m: &Mesh, r: &Range<u32>| {
            let start = &m.shape.topo.start;
            start[r.start as usize] * 3..start[r.end as usize] * 3
        };
        let count: usize = runs.iter().map(|(m, r)| corners(m, r).len()).sum();
        let vectors = |of: fn(&Mesh) -> &Col<V3>| {
            let mut b = ColBuild::new(count);
            runs.iter().for_each(|(m, r)| b.extend(of(m), corners(m, r)));
            b.done()
        };
        // Each face with its number in the mesh made.
        let each = || runs.iter().flat_map(|(m, r)| r.clone().map(move |f| (*m, f))).enumerate();
        let shape = if shape == shown.shape.rev {
            shown.shape.clone()
        } else {
            let topo = || {
                let mut kind = Vec::with_capacity(faces);
                let mut start = Vec::with_capacity(faces + 1);
                start.push(0);
                for (m, r) in runs {
                    let (t, a, b) = (&m.shape.topo, r.start as usize, r.end as usize);
                    let (from, to) = (t.start[a], start[kind.len()]);
                    kind.extend_from_slice(&t.kind[a..b]);
                    start.extend(t.start[a + 1..=b].iter().map(|t| t - from + to));
                }
                Arc::new(Topo { kind: kind.into(), start: start.into() })
            };
            Arc::new(Shape {
                rev: shape,
                pos: if self.pos { shown.shape.pos.clone() } else { vectors(|m| &m.shape.pos) },
                topo: if self.topo { shown.shape.topo.clone() } else { topo() },
                memo: OnceLock::new(),
            })
        };
        let uv = || {
            let mut b = UvBuild::new(count);
            runs.iter().for_each(|(m, r)| b.extend(&m.uv, corners(m, r)));
            b.done()
        };
        let attrs = || {
            let mut b = AttrBuild::new(faces);
            runs.iter().for_each(|(m, r)| b.extend(&m.attrs, r.clone()));
            b.done()
        };
        let trail = || {
            let mut b = TrailBuild::default();
            runs.iter().for_each(|(m, r)| b.extend(m, corners(m, r)));
            b.done()
        };
        let edges = || {
            let mut b = EdgeBuild::default();
            each().for_each(|(n, (m, f))| b.push(n, m.face_edges(f)));
            b.done()
        };
        let hints = || {
            let mut b = HintBuild::default();
            each().for_each(|(n, (m, f))| b.push(n, m.hint(f)));
            b.done()
        };
        let c = Columns {
            pos: shape.pos.clone(),
            topo: shape.topo.clone(),
            nrm: if self.nrm { shown.nrm.clone() } else { vectors(|m| &m.nrm) },
            uv: if self.uv { shown.uv.clone() } else { uv() },
            attrs: if self.attrs { shown.attrs.clone() } else { attrs() },
            trail: if self.trail { shown.trail.clone() } else { trail() },
            edges: if self.edges { shown.edges.clone() } else { edges() },
            hints: if self.hints { shown.hints.clone() } else { hints() },
            groups,
        };
        Arc::new(Mesh { rev, ..c.check().fresh(Some(shape)) })
    }
}

impl Hints {
    /// The one form: each distinct hint once, in the order the faces first use them, or None when no face has one.
    fn one_form(self: Arc<Self>) -> Option<Arc<Hints>> {
        let mut used = 0;
        let in_order = self.of.iter().all(|&k| {
            used += u32::from(k == used + 1);
            k <= used
        });
        let mut seen = HashSet::new();
        if used > 0 && in_order && used as usize == self.table.len() && self.table.iter().all(|h| seen.insert(h.key())) {
            return Some(self);
        }
        let mut b = HintBuild::default();
        (0..self.of.len()).for_each(|f| b.push(f, self.of(f as u32)));
        b.done()
    }
}

impl Uvs {
    /// The one form: F32 when every value is an exact f32.
    fn narrow(self) -> Uvs {
        match &self {
            Uvs::F64(c) if c.view().iter().all(|uv| exact_f32(*uv)) => {
                let mut b = ColBuild::new(c.len());
                c.view().iter().for_each(|uv| b.push(uv.map(|x| x as f32)));
                Uvs::F32(b.done())
            }
            _ => self,
        }
    }

    fn wide(&self) -> Col<[f64; 2]> {
        match self {
            Uvs::F64(c) => c.clone(),
            Uvs::F32(c) => {
                let mut b = ColBuild::new(c.len());
                c.view().iter().for_each(|uv| b.push(uv.map(f64::from)));
                b.done()
            }
        }
    }

    /// Every UV through a function of the UV alone, in whichever variant the results need.
    pub fn map(&self, f: impl Fn([f64; 2]) -> [f64; 2]) -> Uvs {
        let mut b = UvBuild::new(self.len());
        for c in 0..self.len() as u32 {
            b.push(f(self.at(c)));
        }
        b.done()
    }

    /// New UVs for some corners, by ascending corner, in whichever variant the results need.
    pub fn set(&self, new: impl IntoIterator<Item = (u32, [f64; 2])>) -> Uvs {
        let new: Vec<_> = new.into_iter().collect();
        match self {
            _ if new.is_empty() => self.clone(),
            Uvs::F32(c) if new.iter().all(|(_, uv)| exact_f32(*uv)) => Uvs::F32(c.set(new.into_iter().map(|(at, uv)| (at, uv.map(|x| x as f32))))),
            _ => Uvs::F64(self.wide().set(new)).narrow(),
        }
    }
}

/// UVs being made: F32 until a value isn't an exact one.
enum UvBuild {
    F32(ColBuild<[f32; 2]>, usize),
    F64(ColBuild<[f64; 2]>),
}

impl UvBuild {
    fn new(count: usize) -> Self {
        UvBuild::F32(ColBuild::new(count), count)
    }

    fn push(&mut self, uv: [f64; 2]) {
        match self {
            UvBuild::F64(c) => c.push(uv),
            UvBuild::F32(c, _) if exact_f32(uv) => c.push(uv.map(|x| x as f32)),
            UvBuild::F32(c, count) => {
                let mut wide = ColBuild::new((*count).max(c.len() + 1));
                let so_far = std::mem::replace(c, ColBuild::new(0)).done();
                so_far.view().iter().for_each(|v| wide.push(v.map(f64::from)));
                wide.push(uv);
                *self = UvBuild::F64(wide);
            }
        }
    }

    /// A file's UV, its bits as they are: through f64 a signaling NaN would come back quiet.
    #[inline(always)]
    fn push_read(&mut self, uv: [f32; 2]) {
        match self {
            UvBuild::F32(c, _) => c.push(uv),
            UvBuild::F64(c) => c.push(uv.map(f64::from)),
        }
    }

    fn extend(&mut self, uv: &Uvs, corners: Range<u32>) {
        match (&mut *self, uv) {
            (UvBuild::F32(c, _), Uvs::F32(v)) => c.extend(v, corners),
            _ => corners.for_each(|c| self.push(uv.at(c))),
        }
    }

    fn done(self) -> Uvs {
        match self {
            UvBuild::F32(c, _) => Uvs::F32(c.done()),
            UvBuild::F64(c) => Uvs::F64(c.done()),
        }
    }
}

/// Trailers being made; none are written down until one isn't the lone byte 0.
#[derive(Default)]
struct TrailBuild {
    bytes: Vec<u8>,
    at: Vec<u32>,
    corners: u32,
}

impl TrailBuild {
    /// Starts writing them down, with the lone 0 of every corner so far; room for `more` corners after them.
    #[cold]
    fn start(&mut self, more: usize) {
        self.bytes = vec![0; self.corners as usize];
        self.at = Vec::with_capacity(self.corners as usize + 1 + more);
        self.at.extend(0..=self.corners);
    }

    #[inline(always)]
    fn push(&mut self, t: &[u8]) {
        if self.at.is_empty() && t != [0] {
            self.start(1);
        }
        if !self.at.is_empty() {
            self.bytes.extend_from_slice(t);
            self.at.push(self.bytes.len() as u32);
        }
        self.corners += 1;
    }

    /// These corners' trailers of `m`, in one go while they are being written down or while neither has any.
    fn extend(&mut self, m: &Mesh, mut corners: Range<u32>) {
        let Some(t) = &m.trail else {
            if !self.at.is_empty() {
                let n = self.bytes.len();
                self.bytes.resize(n + corners.len(), 0);
                self.at.extend((1..=corners.len() as u32).map(|k| n as u32 + k));
            }
            self.corners += corners.len() as u32;
            return;
        };
        while self.at.is_empty() {
            let Some(c) = corners.next() else { return };
            self.push(t.of(c));
        }
        let ends = &t.at[corners.start as usize..=corners.end as usize];
        let (from, n) = (ends[0], self.bytes.len() as u32);
        self.bytes.extend_from_slice(&t.bytes[from as usize..ends[ends.len() - 1] as usize]);
        self.at.extend(ends[1..].iter().map(|a| a - from + n));
        self.corners += corners.len() as u32;
    }

    fn done(self) -> Option<Arc<Trail>> {
        (!self.at.is_empty()).then(|| Arc::new(Trail { bytes: self.bytes.into(), at: self.at.into() }))
    }
}

/// Attribute blocks being made: each distinct one once, by first use.
struct AttrBuild {
    bytes: Vec<u8>,
    at: Vec<u32>,
    of: Vec<u32>,
    /// The blocks by content, made when there are more than a few (`FEW`): until then each is looked at in turn.
    seen: HashMap<Box<[u8]>, u32>,
}

const FEW: usize = 8;

impl AttrBuild {
    fn new(faces: usize) -> Self {
        AttrBuild { bytes: Vec::new(), at: vec![0], of: Vec::with_capacity(faces), seen: HashMap::new() }
    }

    fn block(&self, n: usize) -> &[u8] {
        &self.bytes[self.at[n] as usize..self.at[n + 1] as usize]
    }

    /// Most faces have the block of the face before, and most blocks are the one byte 0.
    #[inline(always)]
    fn push(&mut self, a: &[u8]) {
        let b = match self.of.last() {
            Some(&b) if same_bytes(self.block(b as usize), a) => b,
            _ => self.look_up(a),
        };
        self.of.push(b);
    }

    #[inline(never)]
    fn look_up(&mut self, a: &[u8]) -> u32 {
        let blocks = self.at.len() - 1;
        let same = if blocks <= FEW { (0..blocks).find(|&b| self.block(b) == a).map(|b| b as u32) } else { self.seen.get(a).copied() };
        same.unwrap_or_else(|| self.add(a))
    }

    fn add(&mut self, a: &[u8]) -> u32 {
        self.bytes.extend_from_slice(a);
        self.at.push(self.bytes.len() as u32);
        let blocks = self.at.len() - 1;
        if blocks > FEW {
            let from = if blocks == FEW + 1 { 0 } else { blocks - 1 };
            for b in from..blocks {
                self.seen.insert(self.block(b).into(), b as u32);
            }
        }
        blocks as u32 - 1
    }

    /// These faces' blocks of `a`, each block of it looked up once.
    fn extend(&mut self, a: &Attrs, faces: Range<u32>) {
        if faces.len() < a.blocks() {
            return faces.for_each(|f| self.push(a.of(f)));
        }
        let mut to = vec![u32::MAX; a.blocks()];
        for f in faces {
            let b = a.block_of(f);
            if to[b] == u32::MAX {
                self.push(a.block(b));
                to[b] = self.of[self.of.len() - 1];
            } else {
                self.of.push(to[b]);
            }
        }
    }

    fn done(self) -> Arc<Attrs> {
        let of = if self.at.len() <= 2 { Box::default() } else { self.of.into() };
        Arc::new(Attrs { bytes: self.bytes.into(), at: self.at.into(), of })
    }
}

/// Polygon edges being made; nothing is written down until a face has one.
#[derive(Default)]
struct EdgeBuild {
    start: Vec<u32>,
    seg: Vec<[u8; 48]>,
}

impl EdgeBuild {
    /// A face's edges, after `faces` others.
    #[inline(always)]
    fn push(&mut self, faces: usize, edges: &[[u8; 48]]) {
        if !(self.start.is_empty() && edges.is_empty()) {
            self.write(faces, edges);
        }
    }

    fn write(&mut self, faces: usize, edges: &[[u8; 48]]) {
        if self.start.is_empty() {
            self.start = vec![0; faces + 1];
        }
        self.seg.extend_from_slice(edges);
        self.start.push(self.seg.len() as u32);
    }

    fn done(self) -> Option<Arc<Edges>> {
        (!self.seg.is_empty()).then(|| Arc::new(Edges { start: self.start.into(), seg: self.seg.into() }))
    }
}

/// Hints being made: each distinct one once, by first use; nothing is written down until a face has one.
#[derive(Default)]
struct HintBuild {
    seen: HashMap<[u64; 7], u32>,
    table: Vec<Hint>,
    of: Vec<u32>,
}

impl HintBuild {
    /// A face's hint, after `faces` others.
    #[inline(always)]
    fn push(&mut self, faces: usize, hint: Option<Hint>) {
        if hint.is_some() || !self.of.is_empty() {
            self.write(faces, hint);
        }
    }

    fn write(&mut self, faces: usize, hint: Option<Hint>) {
        let Some(h) = hint else { return self.of.push(0) };
        if self.of.is_empty() {
            self.of = vec![0; faces];
        }
        let table = &mut self.table;
        let k = *self.seen.entry(h.key()).or_insert_with(|| {
            table.push(h);
            table.len() as u32
        });
        self.of.push(k);
    }

    fn done(self) -> Option<Arc<Hints>> {
        (!self.table.is_empty()).then(|| Arc::new(Hints { table: self.table.into(), of: self.of.into() }))
    }
}

/// Makes a mesh: corners, then `face` over the corners since the last one; or whole faces of another mesh.
pub struct MeshBuilder {
    pos: ColBuild<V3>,
    nrm: ColBuild<V3>,
    uv: UvBuild,
    trail: TrailBuild,
    kind: Vec<u8>,
    start: Vec<u32>,
    attrs: AttrBuild,
    edges: EdgeBuild,
    hints: HintBuild,
    groups: GroupBuild,
}

impl MeshBuilder {
    /// `tris` and `faces` are the final counts wherever they are known: then each value is written once, where it stays.
    /// With a guess the columns grow and are copied once more.
    pub fn new(tris: usize, faces: usize) -> Self {
        let mut start = Vec::with_capacity(faces + 1);
        start.push(0);
        MeshBuilder {
            pos: ColBuild::new(tris * 3),
            nrm: ColBuild::new(tris * 3),
            uv: UvBuild::new(tris * 3),
            trail: TrailBuild::default(),
            kind: Vec::with_capacity(faces),
            start,
            attrs: AttrBuild::new(faces),
            edges: EdgeBuild::default(),
            hints: HintBuild::default(),
            groups: GroupBuild::default(),
        }
    }

    pub fn corner(&mut self, pos: V3, nrm: V3, uv: [f64; 2], trailer: &[u8]) {
        self.pos.push(pos);
        self.nrm.push(nrm);
        self.uv.push(uv);
        self.trail.push(trailer);
    }

    /// The file reader's corner: the UV's two f32s as read.
    #[inline(always)]
    pub fn corner_read(&mut self, pos: V3, nrm: V3, uv: [f32; 2], trailer: &[u8]) {
        self.pos.push(pos);
        self.nrm.push(nrm);
        self.uv.push_read(uv);
        self.trail.push(trailer);
    }

    /// A face over the corners since the last one; gives its number. A triangle has one triangle and a quad two: a
    /// caller that has others refuses them, or drops them, first (data-layout.md, section 6).
    #[inline]
    pub fn face(&mut self, kind: u8, attr: &[u8], edges: &[[u8; 48]], hint: Option<Hint>) -> u32 {
        let (corners, n) = (self.pos.len(), self.kind.len());
        assert!(corners.is_multiple_of(3), "a face ends inside a triangle");
        let (from, to) = (self.start[n], (corners / 3) as u32);
        assert!(match kind { 1 | 2 => to - from == u32::from(kind), k => k == 3 }, "a face of kind {kind} with {} triangles", to - from);
        self.edges.push(n, edges);
        self.hints.push(n, hint);
        self.attrs.push(attr);
        self.kind.push(kind);
        self.start.push(to);
        n as u32
    }

    /// "That very face" of a mesh: every value by its bits, its edges and its hint. It stands in the
    /// group it stood in, if all of that comes along (`as_in`). Gives its number here.
    pub fn copy_face(&mut self, m: &Mesh, face: u32) -> u32 {
        self.copy_faces(m, face..face + 1)
    }

    /// A run of them, each column in one copy. Gives the first one's number here.
    pub fn copy_faces(&mut self, m: &Mesh, faces: Range<u32>) -> u32 {
        assert!(self.pos.len().is_multiple_of(3), "a face ends inside a triangle");
        let (first, topo) = (self.kind.len(), &m.shape.topo);
        let (a, b) = (faces.start as usize, faces.end as usize);
        let (from, tris) = (topo.start[a], (self.pos.len() / 3) as u32);
        let corners = from * 3..topo.start[b] * 3;
        self.pos.extend(&m.shape.pos, corners.clone());
        self.nrm.extend(&m.nrm, corners.clone());
        self.uv.extend(&m.uv, corners.clone());
        self.trail.extend(m, corners);
        for (n, f) in faces.clone().enumerate() {
            self.edges.push(first + n, m.face_edges(f));
            self.hints.push(first + n, m.hint(f));
        }
        self.kind.extend_from_slice(&topo.kind[a..b]);
        self.start.extend(topo.start[a + 1..=b].iter().map(|t| t - from + tris));
        self.attrs.extend(&m.attrs, faces.clone());
        for (n, f) in faces.enumerate() {
            self.groups.put(first + n..first + n + 1, m, f);
        }
        first as u32
    }

    /// How many faces there are so far.
    pub fn faces(&self) -> u32 {
        self.kind.len() as u32
    }

    /// These faces, each made here, are one face, whatever they were before.
    pub fn one_face(&mut self, faces: impl IntoIterator<Item = u32>) {
        let n = self.kind.len();
        self.groups.name(faces.into_iter().map(|f| {
            assert!((f as usize) < n, "a group of faces that aren't made yet");
            f as usize
        }));
    }

    /// The face just made stands in the group that m's face stood in, as if copied. A group comes along whole or not at all:
    /// when not every stored face of it was named here (or copied), those that were stand alone. A face named a second time
    /// starts the group's second copy, so an array's copies are faces of their own.
    pub fn as_in(&mut self, m: &Mesh, face: u32) {
        let n = self.kind.len();
        self.groups.put(n - 1..n, m, face);
    }

    /// These faces, just made, are the pieces m's face was cut into: together they stand where it stood, and they are one face
    /// when it stood alone. An empty range: nothing is left of it, and its group doesn't come apart for that, as when a
    /// triangle with no area goes or a hole swallows it. Pieces apart from each other are told apart by the runner
    /// (model/faces_kept.rs).
    pub fn pieces_in(&mut self, faces: Range<u32>, m: &Mesh, face: u32) {
        assert!(faces.end as usize <= self.kind.len(), "a group of faces that aren't made yet");
        self.groups.put(faces.start as usize..faces.end as usize, m, face);
    }

    pub fn finish(self, source: Option<&Arc<Mesh>>) -> Arc<Mesh> {
        self.columns().finish(source)
    }

    pub fn columns(self) -> Columns {
        let groups = self.groups.done(self.kind.len());
        Columns {
            pos: self.pos.done(),
            topo: Arc::new(Topo { kind: self.kind.into(), start: self.start.into() }),
            nrm: self.nrm.done(),
            uv: self.uv.done(),
            attrs: self.attrs.done(),
            trail: self.trail.done(),
            edges: self.edges.done(),
            hints: self.hints.done(),
            groups,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(i: usize) -> V3 {
        [i as f64, i as f64 * 0.1, -0.0]
    }

    /// Faces of every kind, with trailers, edges, hints and several blocks.
    fn mixed() -> Arc<Mesh> {
        let mut b = MeshBuilder::new(0, 0);
        let axis = Hint::Around { kind: Around::Cone, axis: [0.0, 0.0, 1.0], center: [1.0, 2.0, -0.0] };
        type Given<'a> = (u8, usize, &'a [u8], usize, Option<Hint>);
        let faces: [Given; 6] =
            [(1, 1, &[0], 0, None), (2, 2, &[1, 5], 0, Some(axis)), (3, 3, &[0], 2, None), (3, 0, &[], 1, Some(Hint::Planar)), (1, 1, &[1, 5], 0, Some(axis)), (1, 1, &[2, 3], 0, None)];
        let mut c = 0;
        for (kind, tris, attr, edges, hint) in faces {
            for _ in 0..tris * 3 {
                b.corner(at(c), at(c + 100), [c as f64, 0.25], if c == 7 { &[0x04, 1, 2, 3, 4] } else { &[0] });
                c += 1;
            }
            b.face(kind, attr, &vec![[edges as u8; 48]; edges], hint);
        }
        b.finish(None)
    }

    fn same(a: &Mesh, b: &Mesh) -> bool {
        a.shape.pos.same_bits(&b.shape.pos) && a.nrm.same_bits(&b.nrm) && a.uv.same_bits(&b.uv) && a.shape.topo == b.shape.topo && a.attrs == b.attrs && a.trail == b.trail && a.edges == b.edges && a.hints == b.hints && a.groups == b.groups
    }

    #[test]
    fn a_mesh_gives_back_what_it_was_made_of() {
        let m = mixed();
        assert_eq!((m.faces(), m.corners_len()), (6, 24));
        assert_eq!((0..6).map(|f| m.kind(f)).collect::<Vec<_>>(), [1, 2, 3, 3, 1, 1]);
        assert_eq!(m.corners(2), 9..18);
        assert_eq!((m.attr(0), m.attr(1), m.attr(3), m.attr(4), m.attr(5)), (&[0][..], &[1, 5][..], &[][..], &[1, 5][..], &[2, 3][..]));
        // Each block once, by first use.
        assert_eq!((m.attrs.blocks(), &m.attrs.of[..]), (4, &[0, 1, 0, 2, 1, 3][..]));
        assert_eq!((m.trailer(6), m.trailer(7), m.trailer(8)), (&[0][..], &[4, 1, 2, 3, 4][..], &[0][..]));
        assert_eq!((m.face_edges(1).len(), m.face_edges(2), m.face_edges(3).len()), (0, &[[2; 48]; 2][..], 1));
        assert!(m.hint(0).is_none() && m.hint(1) == m.hint(4) && m.hint(3) == Some(Hint::Planar) && m.hint(1) != Some(Hint::Planar));
        assert_eq!(m.hints.as_ref().map(|h| h.table.len()), Some(2));
    }

    #[test]
    fn many_blocks_are_each_kept_once_by_first_use() {
        let mut b = MeshBuilder::new(60, 60);
        for f in 0..60u8 {
            (0..3).for_each(|_| b.corner([0.0; 3], [0.0; 3], [0.0; 2], &[0]));
            b.face(1, &[1, (f % 20) ^ 7], &[], None);
        }
        let m = b.finish(None);
        assert_eq!(m.attrs.blocks(), 20);
        assert!((0..60).all(|f| m.attrs.of[f] == f as u32 % 20 && m.attr(f as u32) == [1, (f as u8 % 20) ^ 7]));
    }

    #[test]
    fn copied_faces_are_the_same_bit_for_bit_one_by_one_or_in_runs() {
        let m = mixed();
        for cuts in [vec![0, 6], vec![0, 1, 2, 3, 4, 5, 6], vec![0, 3, 6], vec![0, 1, 6]] {
            let mut b = MeshBuilder::new(8, 6);
            for w in cuts.windows(2) {
                assert_eq!(b.copy_faces(&m, w[0]..w[1]), w[0]);
            }
            let made = b.finish(None);
            assert!(same(&made, &m), "{cuts:?}");
            assert_ne!(made.rev, m.rev);
        }
        // Beside other faces: a plain one before and after, and the run in the middle.
        let mut b = MeshBuilder::new(1, 1);
        b.copy_face(&m, 5);
        b.copy_faces(&m, 1..3);
        b.copy_face(&m, 0);
        let n = b.finish(None);
        assert_eq!((n.trailer(3 + 7 - 3), n.trailer(3), n.trailer(18)), (&[4, 1, 2, 3, 4][..], &[0][..], &[0][..]));
        assert_eq!((n.attr(1), n.face_edges(2).len(), n.hint(1)), (&[1, 5][..], 2, m.hint(1)));
        assert_eq!(n.tris(3), 6..7);
        assert!(n.shape.pos.view().at(3).same_bits(&at(3)));
    }

    #[test]
    fn finish_hands_back_the_source_columns_that_are_equal() {
        let m = mixed();
        let mut b = MeshBuilder::new(8, 6);
        b.copy_faces(&m, 0..6);
        assert!(Arc::ptr_eq(&b.finish(Some(&m)), &m));
        // One normal changed: the shape and every other column are the source's own.
        let mut c = Columns::of(&m);
        c.nrm = c.nrm.set([(4, [1.0, 0.0, 0.0])]);
        let n = c.finish(Some(&m));
        assert!(Arc::ptr_eq(&n.shape, &m.shape) && n.uv.same(&m.uv) && Arc::ptr_eq(&n.attrs, &m.attrs) && !n.nrm.same_bits(&m.nrm) && n.rev != m.rev);
        // One position changed: another shape, over the same faces.
        let mut c = Columns::of(&m);
        c.pos = c.pos.set([(4, [1.0, 0.0, 0.0])]);
        let n = c.finish(Some(&m));
        assert!(n.shape.rev != m.shape.rev && Arc::ptr_eq(&n.shape.topo, &m.shape.topo) && n.nrm.same(&m.nrm));
        // -0 is not 0.
        let mut c = Columns::of(&m);
        c.pos = c.pos.map(|p| [p[0], p[1], 0.0]);
        assert!(!Arc::ptr_eq(&c.finish(Some(&m)), &m));
    }

    /// Triangles, a hint each, all their corners alike.
    fn hinted(hints: &[Option<Hint>]) -> Arc<Mesh> {
        let mut b = MeshBuilder::new(hints.len(), hints.len());
        for h in hints {
            (0..3).for_each(|_| b.corner([0.0; 3], [0.0; 3], [0.0; 2], &[0]));
            b.face(1, &[0], &[], *h);
        }
        b.finish(None)
    }
    fn around(kind: Around, x: f64) -> Option<Hint> {
        Some(Hint::Around { kind, axis: [x, 0.0, 1.0], center: [0.0; 3] })
    }

    #[test]
    fn other_faces_over_equal_positions_are_another_shape() {
        // Two triangles, then a quad of the same corners.
        let m = hinted(&[None, None]);
        let mut b = MeshBuilder::new(2, 1);
        (0..6).for_each(|_| b.corner([0.0; 3], [0.0; 3], [0.0; 2], &[0]));
        b.face(2, &[0], &[], None);
        let n = b.finish(Some(&m));
        assert!(n.shape.pos.same(&m.shape.pos) && !Arc::ptr_eq(&n.shape, &m.shape));
        assert_eq!((n.faces(), n.kind(0), n.tris(0)), (1, 2, 0..2));
    }

    #[test]
    fn an_edit_of_the_hints_alone_is_kept() {
        let m = hinted(&[None, around(Around::Cone, 0.0)]);
        let mut c = Columns::of(&m);
        c.set_hints([(0, Some(Hint::Planar))]);
        let n = c.finish(Some(&m));
        assert!(!Arc::ptr_eq(&n, &m) && Arc::ptr_eq(&n.shape, &m.shape));
        assert_eq!((n.hint(0), n.hint(1)), (Some(Hint::Planar), m.hint(1)));
        // Taken back, it is the source again; and with every hint away it is None.
        let mut c = Columns::of(&n);
        c.set_hints([(0, None)]);
        assert!(Arc::ptr_eq(&c.finish(Some(&m)), &m));
        let mut c = Columns::of(&n);
        c.set_hints([(0, None), (1, None)]);
        assert!(c.finish(None).hints.is_none());
    }

    #[test]
    fn a_hint_is_its_kind_and_every_number() {
        let kinds = [Around::Cylinder, Around::Cone, Around::Sphere].map(|k| around(k, 0.0));
        let all = [Some(Hint::Planar), kinds[0], kinds[1], kinds[2], around(Around::Cone, -0.0), around(Around::Cone, f64::NAN), kinds[1], around(Around::Cone, f64::NAN)];
        let m = hinted(&all);
        assert_eq!(m.hints.as_ref().map(|h| &h.of[..]), Some(&[1, 2, 3, 4, 5, 6, 3, 6][..]));
        assert!((0..8).all(|f| m.hint(f) == all[f as usize]) && kinds[0] != kinds[1] && kinds[1] != kinds[2]);
    }

    #[test]
    fn finish_puts_hints_set_by_hand_in_their_one_form() {
        let (cone, ball) = (around(Around::Cone, 0.0), around(Around::Sphere, 0.0));
        let by_hand = |source: &Arc<Mesh>, table: &[Option<Hint>], of: &[u32]| {
            let mut c = Columns::of(source);
            c.hints = Some(Arc::new(Hints { table: table.iter().map(|h| h.unwrap()).collect(), of: of.into() }));
            c.finish(Some(source))
        };
        // A table no face uses is no hints.
        let none = hinted(&[None, None, None]);
        assert!(Arc::ptr_eq(&by_hand(&none, &[cone], &[0, 0, 0]), &none) && Arc::ptr_eq(&by_hand(&none, &[], &[0, 0, 0]), &none));
        // An entry no face uses, before and after; another order; one hint twice.
        let m = hinted(&[ball, None, cone]);
        for (table, of) in [(vec![cone, ball, cone], [2, 0, 1]), (vec![ball, cone, cone], [1, 0, 2]), (vec![ball, cone, Some(Hint::Planar)], [1, 0, 2])] {
            assert!(Arc::ptr_eq(&by_hand(&m, &table, &of), &m), "{of:?}");
        }
        let twice = hinted(&[ball, None, ball]);
        assert!(Arc::ptr_eq(&by_hand(&twice, &[ball, ball], &[1, 0, 2]), &twice));
        // Out of order at the first face alone.
        let m = hinted(&[ball, cone, ball]);
        assert!(Arc::ptr_eq(&by_hand(&m, &[cone, ball], &[2, 1, 2]), &m));
        // In its one form already, it stays the very one given.
        let given = Columns::of(&m).hints.unwrap();
        assert!(Arc::ptr_eq(&given.clone().one_form().unwrap(), &given));
    }

    #[test]
    fn faces_without_trailers_copied_after_one_with_them_have_the_lone_0() {
        let mut b = MeshBuilder::new(1, 1);
        (0..3).for_each(|k| b.corner([0.0; 3], [0.0; 3], [0.0; 2], if k == 1 { &[0x04, 1, 2, 3, 4] } else { &[0] }));
        b.face(1, &[0], &[], None);
        let with = b.finish(None);
        let mut b = MeshBuilder::new(4, 4);
        b.copy_face(&with, 0);
        b.copy_faces(&hinted(&[None, None]), 0..2);
        b.copy_face(&with, 0);
        let m = b.finish(None);
        assert_eq!((0..12).map(|c| m.trailer(c).len()).collect::<Vec<_>>(), [1, 5, 1, 1, 1, 1, 1, 1, 1, 1, 5, 1]);
        assert!((0..12).filter(|c| c % 9 != 1).all(|c| m.trailer(c) == [0]));
    }

    #[test]
    fn uvs_are_f32_exactly_when_every_value_is_one_by_its_bits() {
        let mesh = |uvs: [[f64; 2]; 3]| {
            let mut b = MeshBuilder::new(1, 1);
            uvs.iter().for_each(|uv| b.corner([0.0; 3], [0.0; 3], *uv, &[0]));
            b.face(1, &[0], &[], None);
            b.finish(None)
        };
        let quiet = f64::from_bits(0x7ff8_0000_2000_0000);
        for uv in [0.5, -0.0, f64::NAN, quiet, f64::INFINITY, f64::from(f32::MAX), f64::from(f32::from_bits(1))] {
            let m = mesh([[0.0; 2], [uv, 1.0], [0.0; 2]]);
            assert!(matches!(m.uv, Uvs::F32(_)), "{uv}");
            assert_eq!(m.uv.at(1)[0].to_bits(), uv.to_bits());
        }
        for uv in [0.1, 1e-300, f64::from_bits(0x7ff8_0000_0000_0001), 1e300] {
            let m = mesh([[0.5, -0.0], [0.0, uv], [0.0; 2]]);
            assert!(matches!(m.uv, Uvs::F64(_)), "{uv}");
            assert_eq!(m.uv.at(1)[1].to_bits(), uv.to_bits());
            assert_eq!(m.uv.at(0).map(f64::to_bits), [0.5f64, -0.0].map(f64::to_bits));
            // Taking the one inexact value out gives F32 again, and putting one in F64.
            let narrow = m.uv.set([(1, [0.0, 0.0])]);
            assert!(matches!(narrow, Uvs::F32(_)) && matches!(narrow.set([(2, [0.1, 0.0])]), Uvs::F64(_)));
            assert!(matches!(m.uv.map(|_| [2.0, 2.0]), Uvs::F32(_)) && m.uv.set([]).same(&m.uv));
        }
    }

    #[test]
    fn a_file_uv_keeps_its_bits_signaling_nans_too() {
        for bits in [0x3f00_0000u32, 0x8000_0000, 0x7fc0_0001, 0x7f80_0001, 0xff80_0123] {
            let mut b = MeshBuilder::new(1, 1);
            (0..3).for_each(|_| b.corner_read([0.0; 3], [0.0; 3], [f32::from_bits(bits), 0.0], &[0]));
            b.face(1, &[0], &[], None);
            let m = b.finish(None);
            let Uvs::F32(c) = &m.uv else { panic!("not F32") };
            assert_eq!(c.view().at(2)[0].to_bits(), bits);
        }
    }

    #[test]
    fn new_trailers_and_blocks_keep_the_one_form() {
        let m = mixed();
        let mut c = Columns::of(&m);
        c.set_trailers([(7, &[0][..])]);
        assert!(c.trail.is_none());
        c.set_trailers([(2, &[][..]), (23, &[2, 1, 1, 1, 1, 1, 1, 1, 1][..])]);
        c.set_attrs([(1, &[0][..]), (3, &[0][..]), (4, &[0][..]), (5, &[0][..])]);
        assert!(c.attrs.of.is_empty() && c.attrs.blocks() == 1);
        let n = c.finish(Some(&m));
        assert_eq!((n.trailer(2).len(), n.trailer(3), n.trailer(23).len(), n.attr(5)), (0, &[0][..], 9, &[0][..]));
        assert!(Arc::ptr_eq(&n.shape, &m.shape));
    }

    #[test]
    #[should_panic(expected = "columns out of step")]
    fn a_column_left_behind_traps() {
        let m = mixed();
        let mut b = MeshBuilder::new(1, 1);
        b.copy_face(&m, 0);
        let mut c = b.columns();
        c.nrm = m.nrm.clone();
        c.finish(None);
    }

    #[test]
    #[should_panic(expected = "a face of kind 2 with 1 triangles")]
    fn a_quad_has_two_triangles() {
        let mut b = MeshBuilder::new(1, 1);
        (0..3).for_each(|_| b.corner([0.0; 3], [0.0; 3], [0.0; 2], &[0]));
        b.face(2, &[0], &[], None);
    }
}

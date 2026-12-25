// SPDX-License-Identifier: MIT
//! What an undo step holds of the design: both sides' parts whole (`Full`), or only what the side that isn't shown has of its
//! own (`Packed`): the columns that differ, by the bits that do, or the faces that do (data-layout.md, section 4). history.rs
//! alone uses this, and decides when a step is packed.
//!
//! A packed step holds no memos: its whole parts and meshes are copies with the same numbers and columns.

use crate::format::binary::Bytes;
use crate::format::design::{Design, DesignHead};
use crate::format::parts::{Part, PartBody, PartHeader, PartId, PartList, StateBody, StateId, StateMesh};
use crate::mesh::{Attrs, Col, Edges, Groups, Hints, Mesh, MeshBuilder, SameColumns, Shape, Topo, Trail, Uvs, Xor, V3};
use crate::model::index::{runs, QuickMap};
use crate::rev::Rev;
use std::collections::HashSet;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

/// The two sides of a step.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    Before = 0,
    After = 1,
}

pub(super) struct DesignStep {
    pub design: [Rev; 2],
    pub list: [Rev; 2],
    pub head: Option<[Arc<DesignHead>; 2]>,
    pub parts: PartsStep,
}

pub(super) enum PartsStep {
    /// The very same part list.
    Same,
    Full(Box<[Run]>),
    Packed(Box<[PackedRun]>),
}

/// The parts `removed` from the list before, starting at place `at` of it, and the parts `added` in their place.
pub(super) struct Run {
    at: u32,
    removed: Box<[Arc<Part>]>,
    added: Box<[Arc<Part>]>,
}

/// The same with only the side that isn't shown: `slots` pairs a part of each side, `tail` is the rest of the absent side, and
/// `shown_tail` how many more the shown side has.
pub(super) struct PackedRun {
    at: u32,
    slots: Box<[PackedSlot]>,
    tail: Box<[Arc<Part>]>,
    shown_tail: u32,
}

enum PackedSlot {
    Whole(Arc<Part>),
    /// A step a mesh, in order.
    Columns { absent: Box<Shell>, meshes: Box<[MeshStep]> },
}

/// The absent side's mesh in one place. Same: the shown one.
enum MeshStep {
    Same,
    Moved(Box<Moved>),
    Spliced(Box<Splice>),
    Whole(Arc<Mesh>),
}

/// The absent mesh as steps of its positions and normals, with its other columns.
struct Moved {
    rev: Rev,
    shape: Rev,
    pos: ColStep,
    nrm: ColStep,
    rest: Rest,
}

/// The columns `Moved` holds as they are.
struct Rest {
    topo: Arc<Topo>,
    uv: Uvs,
    attrs: Arc<Attrs>,
    trail: Option<Arc<Trail>>,
    edges: Option<Arc<Edges>>,
    hints: Option<Arc<Hints>>,
    groups: Option<Arc<Groups>>,
}

/// Held: the absent side's column.
enum ColStep {
    Same,
    Xor(Xor),
    Held(Col<V3>),
}

/// The absent mesh as faces of the shown one and faces of its own. `put`: those outside `keep`, in order. `same`: the columns
/// equal on both sides, whichever is shown. `groups`: the absent mesh's own column, whole, as a group's name shifts with the
/// faces before it; so `put` has none.
struct Splice {
    rev: Rev,
    shape: Rev,
    same: SameColumns,
    groups: Option<Arc<Groups>>,
    keep: Box<[Keep]>,
    put: Arc<Mesh>,
}

/// A run of faces equal on both sides: its first face on each. The runs rise on both sides.
#[derive(Clone, Copy)]
struct Keep {
    absent: u32,
    shown: u32,
    faces: u32,
}

/// A part without its meshes and memos.
struct Shell {
    rev: Rev,
    id: PartId,
    ty: u8,
    stored_ty: Option<u8>,
    read_version: Option<u8>,
    header: PartHeader,
    body: ShellBody,
}

enum ShellBody {
    List(Bytes),
    Quad(Bytes),
    State { states: Box<[StateId]>, current: StateId, rest: Bytes },
    Path(Bytes),
}

// ------------------------------------------------------------------ one column's step

impl ColStep {
    /// The bits that differ when they take under three quarters of the column's bytes, else the column.
    fn of(absent: &Col<V3>, shown: &Col<V3>) -> ColStep {
        if absent.same_bits(shown) {
            return ColStep::Same;
        }
        let x = Xor::of(absent, shown);
        if x.bytes() * 4 < absent.span().1 * 3 { ColStep::Xor(x) } else { ColStep::Held(absent.clone()) }
    }

    fn absent(&self, shown: &Col<V3>) -> Col<V3> {
        match self {
            ColStep::Same => shown.clone(),
            ColStep::Xor(x) => x.on(shown),
            ColStep::Held(a) => a.clone(),
        }
    }

    fn turn(&mut self, left: &Col<V3>) {
        if let ColStep::Held(a) = self {
            *a = left.clone();
        }
    }
}

// ------------------------------------------------------------------ which faces two meshes share

/// How many faces from `fa` and `fb` on are the same in both, of `n`: a block at a time, and one by one in a block that
/// differs.
fn agree(a: &Mesh, fa: u32, b: &Mesh, fb: u32, n: u32) -> u32 {
    let mut k = 0;
    while k < n {
        let m = 64.min(n - k);
        if same_faces(a, fa + k, b, fb + k, m) {
            k += m;
            continue;
        }
        return k + (0..m).take_while(|j| same_faces(a, fa + k + j, b, fb + k + j, 1)).count() as u32;
    }
    k
}

/// Whether two lists of places rise alike.
fn rise_alike(v: &[u32], w: &[u32]) -> bool {
    v.iter().zip(w).all(|(p, q)| p.wrapping_sub(v[0]) == q.wrapping_sub(w[0]))
}

/// Whether these faces are the same bit for bit: kind, corners, trailers, attributes, edges and hint. Their groups aren't
/// asked: a step holds that column whole.
fn same_faces(a: &Mesh, fa: u32, b: &Mesh, fb: u32, n: u32) -> bool {
    let (s, t) = (&a.shape.topo, &b.shape.topo);
    let places = |f: u32| f as usize..(f + n) as usize;
    let (x, y) = (places(fa), places(fb));
    if s.kind[x.clone()] != t.kind[y.clone()] || !rise_alike(&s.start[x.start..=x.end], &t.start[y.start..=y.end]) {
        return false;
    }
    let corners = |t: &Topo, r: &Range<usize>| t.start[r.start] * 3..t.start[r.end] * 3;
    let (c, d) = (corners(s, &x), corners(t, &y));
    let uv = match (&a.uv, &b.uv) {
        (Uvs::F32(u), Uvs::F32(v)) => u.same_run(c.clone(), v, d.start),
        (Uvs::F64(u), Uvs::F64(v)) => u.same_run(c.clone(), v, d.start),
        // Across widths by the widened bits, and never a NaN: it doesn't narrow exactly.
        _ => c.clone().zip(d.clone()).all(|(i, j)| a.uv.at(i).iter().zip(&b.uv.at(j)).all(|(u, v)| !u.is_nan() && u.to_bits() == v.to_bits())),
    };
    if !uv || !a.shape.pos.same_run(c.clone(), &b.shape.pos, d.start) || !a.nrm.same_run(c.clone(), &b.nrm, d.start) {
        return false;
    }
    let trail = match (&a.trail, &b.trail) {
        (None, None) => true,
        (Some(u), Some(v)) => {
            let (p, q) = (&u.at[c.start as usize..=c.end as usize], &v.at[d.start as usize..=d.end as usize]);
            rise_alike(p, q) && u.bytes[p[0] as usize..p[p.len() - 1] as usize] == v.bytes[q[0] as usize..q[q.len() - 1] as usize]
        }
        _ => c.zip(d).all(|(i, j)| a.trailer(i) == b.trailer(j)),
    };
    let faces = || (fa..fa + n).zip(fb..fb + n);
    let one_table = Arc::ptr_eq(&a.attrs, &b.attrs) && !a.attrs.of.is_empty();
    trail
        && if one_table { a.attrs.of[x] == b.attrs.of[y] } else { faces().all(|(i, j)| a.attr(i) == b.attr(j)) }
        && (a.edges.is_none() && b.edges.is_none() || faces().all(|(i, j)| a.face_edges(i) == b.face_edges(j)))
        && (a.hints.is_none() && b.hints.is_none() || faces().all(|(i, j)| a.hint(i) == b.hint(j)))
}

/// Each face's kind, triangle count and first triangle (for a polygon without one, its first edge) as 64 bits: enough to find
/// where a face went, never proof that it is the same.
fn keys(m: &Mesh) -> Vec<u64> {
    let pos = m.shape.pos.view();
    let key = |f: u32| {
        let tris = m.tris(f);
        let mut h = u64::from(m.kind(f)) | (tris.len() as u64) << 8;
        let mut mix = |x: u64| h = (h.rotate_left(23) ^ x).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        if tris.is_empty() {
            m.face_edges(f).iter().take(1).flatten().for_each(|b| mix(u64::from(*b)));
        } else {
            pos.tri(tris.start).into_iter().flatten().for_each(|x| mix(x.to_bits()));
        }
        h ^ h >> 32
    };
    (0..m.faces()).map(key).collect()
}

/// The runs of faces both meshes have, rising on both sides. The keys only suggest a run; the bits decide.
fn kept(absent: &Mesh, shown: &Mesh) -> Vec<Keep> {
    let mut keep: Vec<Keep> = vec![];
    let mut between = |a: usize, b: usize, n: usize| {
        let (a, b, n) = (a as u32, b as u32, n as u32);
        let mut k = 0;
        while k < n {
            let faces = agree(absent, a + k, shown, b + k, n - k);
            if faces > 0 {
                keep.push(Keep { absent: a + k, shown: b + k, faces });
            }
            k += faces + 1;
        }
    };
    // With one position column no face has changed its place.
    if absent.shape.pos.same(&shown.shape.pos) && absent.shape.topo == shown.shape.topo {
        between(0, 0, absent.faces() as usize);
        return keep;
    }
    let (a, b) = (keys(absent), keys(shown));
    let (mut i, mut j) = (0, 0);
    for (x, y) in runs(&a, &b) {
        between(i, j, x.start - i);
        (i, j) = (x.end, y.end);
    }
    between(i, j, a.len() - i);
    keep
}

fn tris_in(m: &Mesh, faces: Range<u32>) -> usize {
    let start = &m.shape.topo.start;
    (start[faces.end as usize] - start[faces.start as usize]) as usize
}

/// The absent mesh's faces outside the kept runs, as a mesh of their own.
fn pieces(m: &Mesh, keep: &[Keep]) -> Arc<Mesh> {
    let (mut gaps, mut f) = (vec![], 0);
    for k in keep {
        if k.absent > f {
            gaps.push(f..k.absent);
        }
        f = k.absent + k.faces;
    }
    if f < m.faces() {
        gaps.push(f..m.faces());
    }
    let mut b = MeshBuilder::new(gaps.iter().map(|g| tris_in(m, g.clone())).sum(), gaps.iter().map(|g| g.len()).sum());
    for g in gaps {
        b.copy_faces(m, g);
    }
    let mut c = b.columns();
    c.groups = None;
    c.finish(None)
}

// ------------------------------------------------------------------ one mesh's step

impl Rest {
    fn of(m: &Mesh) -> Rest {
        Rest { topo: m.shape.topo.clone(), uv: m.uv.clone(), attrs: m.attrs.clone(), trail: m.trail.clone(), edges: m.edges.clone(), hints: m.hints.clone(), groups: m.groups.clone() }
    }
}

impl Moved {
    fn of(a: &Mesh, s: &Mesh) -> Moved {
        Moved { rev: a.rev, shape: a.shape.rev, pos: ColStep::of(&a.shape.pos, &s.shape.pos), nrm: ColStep::of(&a.nrm, &s.nrm), rest: Rest::of(a) }
    }

    fn mesh(&self, shown: &Mesh) -> Arc<Mesh> {
        let r = &self.rest;
        let shape = if self.shape == shown.shape.rev {
            shown.shape.clone()
        } else {
            Arc::new(Shape { rev: self.shape, pos: self.pos.absent(&shown.shape.pos), topo: r.topo.clone(), memo: OnceLock::new() })
        };
        Arc::new(Mesh {
            rev: self.rev,
            shape,
            nrm: self.nrm.absent(&shown.nrm),
            uv: r.uv.clone(),
            attrs: r.attrs.clone(),
            trail: r.trail.clone(),
            edges: r.edges.clone(),
            hints: r.hints.clone(),
            groups: r.groups.clone(),
            memo: OnceLock::new(),
        })
    }
}

impl Splice {
    /// The absent mesh again: the columns equal to the shown one's are its own, and only the others are made.
    fn mesh(&self, shown: &Mesh) -> Arc<Mesh> {
        let mut runs: Vec<(&Mesh, Range<u32>)> = Vec::with_capacity(self.keep.len() * 2 + 1);
        let (mut f, mut p) = (0, 0);
        for k in &self.keep {
            let own = k.absent - f;
            if own > 0 {
                runs.push((&self.put, p..p + own));
                p += own;
            }
            runs.push((shown, k.shown..k.shown + k.faces));
            f = k.absent + k.faces;
        }
        if p < self.put.faces() {
            runs.push((&self.put, p..self.put.faces()));
        }
        self.same.splice(&runs, shown, self.groups.clone(), self.rev, self.shape)
    }
}

impl MeshStep {
    /// The form that holds the fewest bytes the shown mesh doesn't.
    fn of(absent: &Arc<Mesh>, shown: &Arc<Mesh>) -> MeshStep {
        let (a, s) = (absent, shown);
        if a.rev == s.rev {
            return MeshStep::Same;
        }
        let even = a.corners_len() == s.corners_len();
        // What `Moved` holds of the columns it doesn't step.
        let (mut own, mut others) = (vec![], 0);
        rest_blocks(&Rest::of(s), &mut |(at, _)| own.push(at));
        rest_blocks(&Rest::of(a), &mut |(at, n)| if !own.contains(&at) { others += n });
        if even && others == 0 {
            return MeshStep::Moved(Box::new(Moved::of(a, s)));
        }
        let mut whole = 0;
        mesh_blocks(a, &mut |(_, n)| whole += n);
        let keep = kept(a, s);
        let corners = a.corners_len();
        let stays: usize = keep.iter().map(|k| tris_in(a, k.absent..k.absent + k.faces) * 3).sum();
        let mut best = whole;
        let mut spliced = None;
        if (corners - stays) * 4 < corners * 3 || corners == 0 {
            let x = Splice { rev: a.rev, shape: a.shape.rev, same: SameColumns::of(a, s), groups: a.groups.clone(), put: pieces(a, &keep), keep: keep.into() };
            let mut n = 0;
            splice_blocks(&x, &mut |(_, b)| n += b);
            if n * 4 < whole * 3 {
                best = n;
                spliced = Some(x);
            }
        }
        if even && (others < best || spliced.is_none()) {
            let m = Moved::of(a, s);
            let mut n = others;
            [&m.pos, &m.nrm].into_iter().for_each(|c| col_blocks(c, &mut |(_, b)| n += b));
            if n < best || spliced.is_none() {
                return MeshStep::Moved(Box::new(m));
            }
        }
        spliced.map_or_else(|| MeshStep::Whole(bare_mesh(a)), |x| MeshStep::Spliced(Box::new(x)))
    }

    fn mesh(&self, shown: &Arc<Mesh>) -> Arc<Mesh> {
        match self {
            MeshStep::Same => shown.clone(),
            MeshStep::Moved(m) => m.mesh(shown),
            MeshStep::Spliced(x) => x.mesh(shown),
            MeshStep::Whole(m) => m.clone(),
        }
    }

    /// After crossing: the step holds the mesh just left. No search runs again.
    fn turn(&mut self, left: &Arc<Mesh>) {
        let m = left;
        match self {
            MeshStep::Same => {}
            MeshStep::Whole(w) => *w = bare_mesh(m),
            MeshStep::Moved(x) => {
                x.pos.turn(&m.shape.pos);
                x.nrm.turn(&m.nrm);
                (x.rev, x.shape, x.rest) = (m.rev, m.shape.rev, Rest::of(m));
            }
            MeshStep::Spliced(x) => {
                let keep: Box<[Keep]> = x.keep.iter().map(|k| Keep { absent: k.shown, shown: k.absent, faces: k.faces }).collect();
                **x = Splice { rev: m.rev, shape: m.shape.rev, same: x.same, groups: m.groups.clone(), put: pieces(m, &keep), keep };
            }
        }
    }
}

// ------------------------------------------------------------------ one part's step

impl Shell {
    fn of(p: &Part) -> Shell {
        let body = match &p.body {
            PartBody::List { suffix, .. } => ShellBody::List(suffix.clone()),
            PartBody::Quad { suffix, .. } => ShellBody::Quad(suffix.clone()),
            PartBody::State(b) => ShellBody::State { states: b.meshes.iter().map(|m| m.state).collect(), current: b.current, rest: b.rest.clone() },
            PartBody::Path(b) => ShellBody::Path(b.clone()),
        };
        Shell { rev: p.rev, id: p.id, ty: p.ty, stored_ty: p.stored_ty, read_version: p.read_version, header: p.header.clone(), body }
    }

    fn part(&self, steps: &[MeshStep], shown: &Part) -> Arc<Part> {
        let mut meshes = steps.iter().zip(shown.meshes()).map(|(s, m)| s.mesh(m));
        let mut mesh = || meshes.next().expect("a step a mesh");
        let body = match &self.body {
            ShellBody::List(suffix) => PartBody::List { mesh: mesh(), suffix: suffix.clone() },
            ShellBody::Quad(suffix) => PartBody::Quad { mesh: mesh(), suffix: suffix.clone() },
            ShellBody::State { states, current, rest } => {
                let meshes = states.iter().map(|state| StateMesh { state: *state, mesh: mesh() }).collect();
                PartBody::State(Arc::new(StateBody { current: *current, meshes, rest: rest.clone(), memo: OnceLock::new() }))
            }
            ShellBody::Path(b) => PartBody::Path(b.clone()),
        };
        Arc::new(Part { rev: self.rev, id: self.id, ty: self.ty, stored_ty: self.stored_ty, read_version: self.read_version, header: self.header.clone(), body, memo: OnceLock::new() })
    }
}

/// A mesh with the same numbers and columns and no memos.
fn bare_mesh(m: &Mesh) -> Arc<Mesh> {
    let shape = Shape { rev: m.shape.rev, pos: m.shape.pos.clone(), topo: m.shape.topo.clone(), memo: OnceLock::new() };
    let r = Rest::of(m);
    Arc::new(Mesh { rev: m.rev, shape: Arc::new(shape), nrm: m.nrm.clone(), uv: r.uv, attrs: r.attrs, trail: r.trail, edges: r.edges, hints: r.hints, groups: r.groups, memo: OnceLock::new() })
}

/// A part the same way.
fn bare(p: &Arc<Part>) -> Arc<Part> {
    let steps: Vec<MeshStep> = p.meshes().map(|m| MeshStep::Whole(bare_mesh(m))).collect();
    Shell::of(p).part(&steps, p)
}

fn slot(absent: &Arc<Part>, shown: &Arc<Part>) -> PackedSlot {
    if absent.kind() != shown.kind() || absent.meshes().count() != shown.meshes().count() {
        return PackedSlot::Whole(bare(absent));
    }
    PackedSlot::Columns { absent: Box::new(Shell::of(absent)), meshes: absent.meshes().zip(shown.meshes()).map(|(a, s)| MeshStep::of(a, s)).collect() }
}

// ------------------------------------------------------------------ making, packing, crossing and turning a step

/// Two designs as the runs of parts between them. Parts are the same when their numbers are, and the kept ones are a
/// longest rising sequence, so a list in another order needs no form of its own.
pub(super) fn diff(before: &Design, after: &Design) -> DesignStep {
    let (a, b) = (&before.parts, &after.parts);
    let head = (!Arc::ptr_eq(&before.head, &after.head)).then(|| [before.head.clone(), after.head.clone()]);
    let parts = if a.rev() == b.rev() {
        PartsStep::Same
    } else {
        let revs = |l: &PartList| l.iter().map(|p| p.rev).collect::<Vec<_>>();
        PartsStep::Full(runs(&revs(a), &revs(b)).into_iter().map(|(x, y)| Run { at: x.start as u32, removed: a.items()[x].into(), added: b.items()[y].into() }).collect())
    };
    DesignStep { design: [before.rev, after.rev], list: [a.rev(), b.rev()], head, parts }
}

/// A full step of the undo side, packed: the side before is the absent one.
pub(super) fn pack(s: &mut DesignStep) {
    let PartsStep::Full(runs) = &s.parts else { return };
    let one = |r: &Run| {
        let n = r.removed.len().min(r.added.len());
        PackedRun {
            at: r.at,
            slots: r.removed.iter().zip(&r.added).map(|(a, s)| slot(a, s)).collect(),
            tail: r.removed[n..].iter().map(bare).collect(),
            shown_tail: (r.added.len() - n) as u32,
        }
    };
    s.parts = PartsStep::Packed(runs.iter().map(one).collect());
}

/// The design on side `to` of a step, from the one on its other side: with the numbers it had, and the parts the step left
/// alone the very same.
pub(super) fn over_step(s: &DesignStep, shown: &Design, to: Side) -> Arc<Design> {
    assert!(shown.rev == s.design[1 - to as usize], "a step crossed from a state that isn't its own");
    let head = s.head.as_ref().map_or_else(|| shown.head.clone(), |h| h[to as usize].clone());
    let old = shown.parts.items();
    let mut out: Vec<Arc<Part>> = Vec::with_capacity(old.len());
    // How far the shown list is taken, and its place less the place in the list before.
    let (mut at, mut shift) = (0, 0isize);
    // Up to a run's place: where that is in the shown list.
    let mut upto = |out: &mut Vec<Arc<Part>>, run: u32, gone: usize, put: usize| {
        let from = (run as isize + shift) as usize;
        out.extend_from_slice(&old[at..from]);
        at = from + gone;
        if to == Side::Before {
            shift += gone as isize - put as isize;
        }
        from
    };
    match &s.parts {
        PartsStep::Same => {}
        PartsStep::Full(runs) => {
            for r in runs {
                let (put, gone) = if to == Side::Before { (&r.removed, &r.added) } else { (&r.added, &r.removed) };
                upto(&mut out, r.at, gone.len(), put.len());
                out.extend_from_slice(put);
            }
        }
        PartsStep::Packed(runs) => {
            for r in runs {
                let n = r.slots.len();
                let from = upto(&mut out, r.at, n + r.shown_tail as usize, n + r.tail.len());
                out.extend(r.slots.iter().zip(&old[from..]).map(|(x, shown)| match x {
                    PackedSlot::Whole(p) => p.clone(),
                    PackedSlot::Columns { absent, meshes } => absent.part(meshes, shown),
                }));
                out.extend_from_slice(&r.tail);
            }
        }
    }
    let parts = if matches!(s.parts, PartsStep::Same) {
        shown.parts.clone()
    } else {
        out.extend_from_slice(&old[at..]);
        shown.parts.with_rev(s.list[to as usize], out.into())
    };
    Arc::new(Design { rev: s.design[to as usize], head, parts, memo: OnceLock::new() })
}

/// After crossing from `left` to side `to`: a packed step holds the side just left. A full one holds both and stays.
pub(super) fn turn(s: &mut DesignStep, left: &Design, to: Side) {
    let PartsStep::Packed(runs) = &mut s.parts else { return };
    let items = left.parts.items();
    let mut shift = 0isize;
    for r in runs {
        let from = (r.at as isize + shift) as usize;
        for (x, p) in r.slots.iter_mut().zip(&items[from..]) {
            match x {
                PackedSlot::Whole(q) => *q = bare(p),
                PackedSlot::Columns { absent, meshes } => {
                    **absent = Shell::of(p);
                    meshes.iter_mut().zip(p.meshes()).for_each(|(m, now)| m.turn(now));
                }
            }
        }
        let n = from + r.slots.len();
        let tail: Box<[Arc<Part>]> = items[n..n + r.shown_tail as usize].iter().map(bare).collect();
        if to == Side::Before {
            shift += tail.len() as isize - r.tail.len() as isize;
        }
        r.shown_tail = r.tail.len() as u32;
        r.tail = tail;
    }
}

// ------------------------------------------------------------------ what the steps hold

/// An allocation: its own address and its bytes.
pub(super) type Block = (usize, u64);

/// An `Arc`'s allocation: its two counts and what it holds, `n` bytes at `at` aligned to `T`. Its own address, not its
/// content's: an empty slice's content starts where the allocation ends.
fn shared<T>(at: usize, n: u64) -> Block {
    let align = align_of::<T>().max(align_of::<usize>());
    let counts = (2 * size_of::<usize>()).next_multiple_of(align);
    (at - counts, (counts as u64 + n).next_multiple_of(align as u64))
}
fn arc<T>(a: &Arc<T>) -> Block {
    shared::<T>(Arc::as_ptr(a) as usize, size_of::<T>() as u64)
}
fn slice<T>(a: &Arc<[T]>) -> Block {
    shared::<T>(a.as_ptr() as usize, size_of_val(&a[..]) as u64)
}
fn boxed<T>(b: &[T], f: &mut impl FnMut(Block)) {
    if !b.is_empty() {
        f((b.as_ptr() as usize, size_of_val(b) as u64));
    }
}
fn column(c: &Col<V3>) -> Block {
    let (at, n) = c.span();
    shared::<V3>(at, n)
}

fn rest_blocks(r: &Rest, f: &mut impl FnMut(Block)) {
    f(arc(&r.topo));
    boxed(&r.topo.kind, f);
    boxed(&r.topo.start, f);
    f(match &r.uv {
        Uvs::F32(c) => shared::<[f32; 2]>(c.span().0, c.span().1),
        Uvs::F64(c) => shared::<[f64; 2]>(c.span().0, c.span().1),
    });
    f(arc(&r.attrs));
    boxed(&r.attrs.bytes, f);
    boxed(&r.attrs.at, f);
    boxed(&r.attrs.of, f);
    if let Some(t) = &r.trail {
        f(arc(t));
        boxed(&t.bytes, f);
        boxed(&t.at, f);
    }
    if let Some(e) = &r.edges {
        f(arc(e));
        boxed(&e.start, f);
        boxed(&e.seg, f);
    }
    if let Some(h) = &r.hints {
        f(arc(h));
        boxed(&h.table, f);
        boxed(&h.of, f);
    }
    groups_blocks(&r.groups, f);
}

fn groups_blocks(g: &Option<Arc<Groups>>, f: &mut impl FnMut(Block)) {
    if let Some(g) = g {
        f(arc(g));
        boxed(&g.of, f);
    }
}

fn mesh_blocks(m: &Arc<Mesh>, f: &mut impl FnMut(Block)) {
    f(arc(m));
    f(arc(&m.shape));
    f(column(&m.shape.pos));
    f(column(&m.nrm));
    rest_blocks(&Rest::of(m), f);
}

fn header_blocks(h: &PartHeader, f: &mut impl FnMut(Block)) {
    [&h.arch_name, &h.group].into_iter().flatten().for_each(|s| f(slice(s)));
}

fn part_blocks(p: &Arc<Part>, f: &mut impl FnMut(Block)) {
    f(arc(p));
    header_blocks(&p.header, f);
    match &p.body {
        PartBody::List { mesh, suffix } | PartBody::Quad { mesh, suffix } => {
            mesh_blocks(mesh, f);
            f(slice(suffix));
        }
        PartBody::State(s) => {
            f(arc(s));
            boxed(&s.meshes, f);
            f(slice(&s.rest));
            s.meshes.iter().for_each(|m| mesh_blocks(&m.mesh, f));
        }
        PartBody::Path(b) => f(slice(b)),
    }
}

fn col_blocks(c: &ColStep, f: &mut impl FnMut(Block)) {
    match c {
        ColStep::Same => {}
        ColStep::Xor(x) => x.spans().into_iter().filter(|b| b.1 > 0).for_each(f),
        ColStep::Held(a) => f(column(a)),
    }
}

fn splice_blocks(x: &Splice, f: &mut impl FnMut(Block)) {
    boxed(std::slice::from_ref(x), f);
    boxed(&x.keep, f);
    groups_blocks(&x.groups, f);
    mesh_blocks(&x.put, f);
}

fn slot_blocks(s: &PackedSlot, f: &mut impl FnMut(Block)) {
    let (absent, meshes) = match s {
        PackedSlot::Whole(p) => return part_blocks(p, f),
        PackedSlot::Columns { absent, meshes } => (absent, meshes),
    };
    boxed(std::slice::from_ref(&**absent), f);
    header_blocks(&absent.header, f);
    boxed(meshes, f);
    match &absent.body {
        ShellBody::List(b) | ShellBody::Quad(b) | ShellBody::Path(b) => f(slice(b)),
        ShellBody::State { states, rest, .. } => {
            boxed(states, f);
            f(slice(rest));
        }
    }
    for m in meshes {
        match m {
            MeshStep::Same => {}
            MeshStep::Whole(m) => mesh_blocks(m, f),
            MeshStep::Spliced(x) => splice_blocks(x, f),
            MeshStep::Moved(x) => {
                boxed(std::slice::from_ref(&**x), f);
                col_blocks(&x.pos, f);
                col_blocks(&x.nrm, f);
                rest_blocks(&x.rest, f);
            }
        }
    }
}

pub(super) fn step_blocks(s: &DesignStep, f: &mut impl FnMut(Block)) {
    match &s.parts {
        PartsStep::Same => {}
        PartsStep::Full(runs) => {
            boxed(runs, f);
            for r in runs {
                boxed(&r.removed, f);
                boxed(&r.added, f);
                r.removed.iter().chain(&r.added).for_each(|p| part_blocks(p, f));
            }
        }
        PartsStep::Packed(runs) => {
            boxed(runs, f);
            for r in runs {
                boxed(&r.slots, f);
                boxed(&r.tail, f);
                r.slots.iter().for_each(|x| slot_blocks(x, f));
                r.tail.iter().for_each(|p| part_blocks(p, f));
            }
        }
    }
}

/// What the undo steps hold: each allocation's bytes and how many times the steps hold it, and the sum of the bytes. A step
/// leaves the table before it goes, so an address in it is always alive.
#[derive(Default)]
pub(super) struct Table {
    at: QuickMap<usize, (u64, u32)>,
    pub bytes: u64,
}

impl Table {
    /// Gives the bytes nothing else in the table held.
    pub(super) fn put(&mut self, s: &DesignStep) -> u64 {
        let was = self.bytes;
        step_blocks(s, &mut |(a, n)| {
            let e = self.at.entry(a).or_insert((n, 0));
            debug_assert!(e.0 == n);
            if e.1 == 0 {
                self.bytes += n;
            }
            e.1 += 1;
        });
        self.bytes - was
    }

    pub(super) fn take(&mut self, s: &DesignStep) {
        step_blocks(s, &mut |(a, _)| {
            let Some(e) = self.at.get_mut(&a) else { return debug_assert!(false, "a block that was never counted") };
            e.1 -= 1;
            if e.1 == 0 {
                self.bytes -= e.0;
                self.at.remove(&a);
            }
        });
    }
}

/// The bytes state `a` holds that state `b` doesn't.
pub(super) fn beyond(a: &Design, b: &Design) -> u64 {
    let PartsStep::Full(runs) = diff(a, b).parts else { return 0 };
    let (mut seen, mut n) = (HashSet::new(), 0);
    runs.iter().flat_map(|r| &r.added).for_each(|p| part_blocks(p, &mut |(at, _)| {
        seen.insert(at);
    }));
    runs.iter().flat_map(|r| &r.removed).for_each(|p| {
        part_blocks(p, &mut |(at, bytes)| {
            if seen.insert(at) {
                n += bytes;
            }
        })
    });
    n
}

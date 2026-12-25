// SPDX-License-Identifier: MIT
//! A design's change as a patch (model/patch.ts): what differs between two designs, small enough to send to another
//! instance, and the function that applies it there (data-layout.md, section 7). Parts are compared by their numbers,
//! never by id, since ids can repeat. A patch carries no number: the receiver gives its own.

use crate::format::binary::Bytes;
use crate::format::design::{Design, DesignHead};
use crate::format::errors::SohError;
use crate::format::header::{Header, Stored, PALETTE_SIZE};
use crate::format::parts::{Part, PartBody, PartHeader, PartId, StateBody, StateId, StateMesh};
use crate::mesh::{Attrs, Col, Columns, Edges, Groups, Mesh, Topo, Trail, Uvs, V3};
use crate::model::index::QuickMap;
use crate::rev::Rev;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// `kept`: the images left out because they are the base's, bits 0 to 14 the slots and 15 the thumbnail.
pub struct PatchHead {
    pub head: Arc<DesignHead>,
    pub kept: u16,
}

/// What changed between two designs. Empty when they are the same.
#[derive(Default)]
pub struct DesignPatch {
    pub head: Option<PatchHead>,
    /// The part list after the change, in order; None when both hold the same parts in the same order.
    pub parts: Option<Box<[PatchPart]>>,
}

pub enum PatchPart {
    /// A part of the base, by its place there.
    Kept(u32),
    Whole(Arc<Part>),
    /// A part like the base's at a place, but for what is given.
    Changed { base: u32, part: Box<PatchFields> },
}

pub struct PatchFields {
    pub id: PartId,
    pub ty: u8,
    pub stored_ty: Option<u8>,
    pub read_version: Option<u8>,
    pub header: PartHeader,
    pub body: PatchBody,
}

pub enum PatchBody {
    List { mesh: PatchMesh, suffix: Bytes },
    Quad { mesh: PatchMesh, suffix: Bytes },
    State { current: StateId, meshes: Box<[(StateId, PatchMesh)]>, rest: Bytes },
    Path(Bytes),
}

pub enum PatchMesh {
    /// The base part's mesh in this place.
    Same,
    Columns(Box<PatchColumns>),
}

/// The columns that aren't the base's; None for one that is.
#[derive(Default)]
pub struct PatchColumns {
    pub pos: Option<Col<V3>>,
    pub topo: Option<Arc<Topo>>,
    pub nrm: Option<Col<V3>>,
    pub uv: Option<Uvs>,
    pub attrs: Option<Arc<Attrs>>,
    pub trail: Option<Option<Arc<Trail>>>,
    pub edges: Option<Option<Arc<Edges>>>,
    pub groups: Option<Option<Arc<Groups>>>,
}

/// The images of a header in the order of a patch's bits.
fn images(h: &Header) -> impl Iterator<Item = &Option<Stored>> {
    h.slots.iter().map(|s| &s.image).chain([&h.thumb])
}

fn diff_head(before: &DesignHead, after: &Arc<DesignHead>) -> PatchHead {
    let same = |(a, b): (&Option<Stored>, &Option<Stored>)| matches!((a, b), (Some(a), Some(b)) if a.png.rev == b.png.rev && a.marker == b.marker);
    let kept = images(&before.header).zip(images(&after.header)).enumerate().fold(0, |bits, (i, pair)| bits | u16::from(same(pair)) << i);
    PatchHead { head: after.clone(), kept }
}

fn diff_mesh(a: &Arc<Mesh>, b: &Arc<Mesh>) -> PatchMesh {
    if a.rev == b.rev {
        return PatchMesh::Same;
    }
    fn other<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> Option<Option<Arc<T>>> {
        match (a, b) {
            (None, None) => None,
            (Some(a), Some(b)) if Arc::ptr_eq(a, b) => None,
            _ => Some(b.clone()),
        }
    }
    let shape = a.shape.rev == b.shape.rev;
    PatchMesh::Columns(Box::new(PatchColumns {
        pos: (!shape && !a.shape.pos.same(&b.shape.pos)).then(|| b.shape.pos.clone()),
        topo: (!shape && !Arc::ptr_eq(&a.shape.topo, &b.shape.topo)).then(|| b.shape.topo.clone()),
        nrm: (!a.nrm.same(&b.nrm)).then(|| b.nrm.clone()),
        uv: (!a.uv.same(&b.uv)).then(|| b.uv.clone()),
        attrs: (!Arc::ptr_eq(&a.attrs, &b.attrs)).then(|| b.attrs.clone()),
        trail: other(&a.trail, &b.trail),
        edges: other(&a.edges, &b.edges),
        groups: other(&a.groups, &b.groups),
    }))
}

/// A part as what differs from another of the same body kind and number of meshes.
fn diff_part(a: &Part, b: &Part) -> Option<PatchFields> {
    let body = match (&a.body, &b.body) {
        (PartBody::List { mesh: m, .. }, PartBody::List { mesh, suffix }) => PatchBody::List { mesh: diff_mesh(m, mesh), suffix: suffix.clone() },
        (PartBody::Quad { mesh: m, .. }, PartBody::Quad { mesh, suffix }) => PatchBody::Quad { mesh: diff_mesh(m, mesh), suffix: suffix.clone() },
        (PartBody::State(s), PartBody::State(t)) => PatchBody::State {
            current: t.current,
            meshes: s.meshes.iter().zip(&t.meshes).map(|(m, n)| (n.state, diff_mesh(&m.mesh, &n.mesh))).collect(),
            rest: t.rest.clone(),
        },
        (PartBody::Path(_), PartBody::Path(b)) => PatchBody::Path(b.clone()),
        _ => return None,
    };
    Some(PatchFields { id: b.id, ty: b.ty, stored_ty: b.stored_ty, read_version: b.read_version, header: b.header.clone(), body })
}

/// What changed from `before` to `after`, where both are alive.
pub fn diff_design(before: &Design, after: &Design) -> DesignPatch {
    if before.rev == after.rev {
        return DesignPatch::default();
    }
    let head = (!Arc::ptr_eq(&before.head, &after.head)).then(|| diff_head(&before.head, &after.head));
    let same = before.parts.rev() == after.parts.rev() || before.parts.iter().map(|p| p.rev).eq(after.parts.iter().map(|p| p.rev));
    if same {
        return DesignPatch { head, parts: None };
    }
    // The first place of each part, and the first part of each id, body kind and number of meshes.
    let mut places: QuickMap<Rev, u32> = QuickMap::default();
    let mut alike: HashMap<(PartId, crate::format::parts::PartKind, usize), u32> = HashMap::new();
    let like = |p: &Part| (p.id, p.kind(), p.meshes().count());
    for (i, p) in before.parts.iter().enumerate() {
        places.entry(p.rev).or_insert(i as u32);
        alike.entry(like(p)).or_insert(i as u32);
    }
    let parts = after
        .parts
        .iter()
        .map(|p| match places.get(&p.rev) {
            Some(i) => PatchPart::Kept(*i),
            None => {
                let base = alike.get(&like(p)).and_then(|&i| Some((i, diff_part(before.parts.get(i as usize)?, p)?)));
                base.map_or_else(|| PatchPart::Whole(p.clone()), |(base, part)| PatchPart::Changed { base, part: Box::new(part) })
            }
        })
        .collect();
    DesignPatch { head, parts: Some(parts) }
}

fn patch_mesh(base: &Arc<Mesh>, p: &PatchMesh) -> Arc<Mesh> {
    let PatchMesh::Columns(p) = p else { return base.clone() };
    let of = Columns::of(base);
    let columns = Columns {
        pos: p.pos.clone().unwrap_or(of.pos),
        topo: p.topo.clone().unwrap_or(of.topo),
        nrm: p.nrm.clone().unwrap_or(of.nrm),
        uv: p.uv.clone().unwrap_or(of.uv),
        attrs: p.attrs.clone().unwrap_or(of.attrs),
        trail: p.trail.clone().unwrap_or(of.trail),
        edges: p.edges.clone().unwrap_or(of.edges),
        hints: None,
        groups: p.groups.clone().unwrap_or(of.groups),
    };
    columns.finish_sent(base)
}

/// The part a patch's fields make of the base's; None when the two have other kinds of body.
pub(crate) fn patch_part(base: &Part, p: &PatchFields) -> Option<Part> {
    let body = match (&base.body, &p.body) {
        (PartBody::List { mesh, .. }, PatchBody::List { mesh: m, suffix }) => PartBody::List { mesh: patch_mesh(mesh, m), suffix: suffix.clone() },
        (PartBody::Quad { mesh, .. }, PatchBody::Quad { mesh: m, suffix }) => PartBody::Quad { mesh: patch_mesh(mesh, m), suffix: suffix.clone() },
        (PartBody::State(s), PatchBody::State { current, meshes, rest }) if s.meshes.len() == meshes.len() => {
            let meshes = s.meshes.iter().zip(meshes).map(|(b, (state, m))| StateMesh { state: *state, mesh: patch_mesh(&b.mesh, m) }).collect();
            PartBody::State(Arc::new(StateBody { current: *current, meshes, rest: rest.clone(), memo: OnceLock::new() }))
        }
        (PartBody::Path(_), PatchBody::Path(b)) => PartBody::Path(b.clone()),
        _ => return None,
    };
    Some(Part { rev: Rev::mint(), id: p.id, ty: p.ty, stored_ty: p.stored_ty, read_version: p.read_version, header: p.header.clone(), body, memo: OnceLock::new() })
}

fn patch_head(base: &DesignHead, p: &PatchHead) -> Arc<DesignHead> {
    // A header that is the base's own stays that very one.
    if p.kept == 0 || Arc::ptr_eq(&p.head.header, &base.header) {
        return p.head.clone();
    }
    let mut header = (*p.head.header).clone();
    for i in (0..=PALETTE_SIZE).filter(|i| p.kept >> i & 1 == 1) {
        match header.slots.get_mut(i) {
            Some(s) => s.image = base.header.slots[i].image.clone(),
            None => header.thumb = base.header.thumb.clone(),
        }
    }
    Arc::new(DesignHead { header: Arc::new(header), ..(*p.head).clone() })
}

/// The design a patch makes of `before`: that design itself for an empty patch; the parts it keeps are the very same.
/// Refused when the patch names a part `before` lacks: it is for another design.
pub fn patch_design(before: &Arc<Design>, patch: &DesignPatch) -> Result<Arc<Design>, SohError> {
    if patch.head.is_none() && patch.parts.is_none() {
        return Ok(before.clone());
    }
    let base = |i: u32| {
        let missing = || SohError::new(format!("the patch is for another design: it names part index {i} of {}", before.parts.len()));
        before.parts.get(i as usize).ok_or_else(missing)
    };
    let parts = match &patch.parts {
        None => before.parts.clone(),
        Some(parts) => {
            let made = parts.iter().map(|p| match p {
                PatchPart::Kept(i) => base(*i).cloned(),
                PatchPart::Whole(p) => Ok(p.clone()),
                PatchPart::Changed { base: i, part } => {
                    let b = base(*i)?;
                    let p = patch_part(b, part).ok_or_else(|| SohError::new(format!("the patch is for another design: part index {i} has another kind of body")))?;
                    Ok(Arc::new(p))
                }
            });
            before.parts.after(made.collect::<Result<Vec<_>, SohError>>()?.into())
        }
    };
    let head = patch.head.as_ref().map_or_else(|| before.head.clone(), |h| patch_head(&before.head, h));
    Ok(Arc::new(Design { rev: Rev::mint(), head, parts, memo: OnceLock::new() }))
}

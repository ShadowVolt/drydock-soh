// SPDX-License-Identifier: MIT
//! Smoothing and flattening the stored corner normals of existing parts: the game designer's Smooth and Flatten, applied to
//! whole parts. Only normals change: positions, UVs, attributes and vertex trailers stay, so no silhouette goes stale and
//! nothing is cleaned.
//!
//! What the game does, and what is kept from it:
//! - Smooth and Flatten work part by part (AuScParts::SmoothVertices and FlattenVertices, OpenShoresMain@5972fc2
//!   src/lib/data/designs/auscparts.cpp:2697, 2675-2695), so here too faces of different parts never share a normal.
//! - A door's, landing gear's, lift's or turret's are its current state's faces (AuScStatePart::SmoothVertices and
//!   FlattenVertices, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:10741-10755, 10473-10486); here `state` can
//!   name another of its states.
//! - A screen, icon, station, console or post (a single quad) is flattened by Smooth: "A single flat quad cannot be
//!   smoothed." (AuScScreen::SmoothVertices, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:14374-14384). Kept.
//! - Voids and barriers can be flattened but not smoothed: they override FlattenVertices only (OpenShoresMain@5972fc2
//!   src/lib/data/designs/auscparts.h:11608-11610, 12475-12477), and AuScPart's SmoothVertices does nothing
//!   (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:3159-3166). Here smoothParts refuses them, saying so.
//! - The game skips locked and hidden parts (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:2687-2688). Here the
//!   parts are named by id, so they are all changed (a choice).
//!
//! Drydock's own: on a body the straight lines become hard or soft with it, as its light comes from those. Smoothing is `smooth_normals` (crease-angle fans), not the game's SmoothVertices.

use crate::build::body::ways::{lines_by_light, with_lines_lit};
use crate::format::errors::SohError;
use crate::format::parts::{part_family, Family, Part, PartBody, PartId, PartKind, StateId};
use crate::geometry::normals::{flat_normals, smooth_normals, SmoothNormalsOpts, SMOOTH_CREASE_DEG};
use crate::js::json::Map;
use crate::js::map::JsSet;
use crate::mesh::{Columns, Mesh};
use crate::model::args::js_text;
use crate::model::body_common::describe_part;
use crate::model::commands::{motions_by_place, write_mesh_faces, MeshFaces};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::state_parts::decode_state_meshes;
use crate::planned::Makers;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("smoothParts", |a, _| Ok(Arc::new(ShadeParts { how: How::Smooth, ids: a.ids(0)?, opts: a.object(1)? })));
    makers.add("flattenParts", |a, _| Ok(Arc::new(ShadeParts { how: How::Flatten, ids: a.ids(0)?, opts: a.object(1)? })));
}

named! {
    pub enum How {
        Smooth = "smooth",
        Flatten = "flatten",
    }
}

/// Smooths or flattens the normals of parts `ids`: every face of each part, or of a door's, landing gear's, lift's or
/// turret's state `opts.state` (its current state by default). Smoothing is at `opts.creaseDeg`, SMOOTH_CREASE_DEG by
/// default, with `opts.keepFlat` flat fields
/// keeping their own light; a single-quad part is flattened. Flattening gives every triangle's corners that triangle's own normal. Refuses,
/// changing nothing, an id the design doesn't have, a part with no faces, a void or barrier to be smoothed, and a state for
/// a part without states. Parts whose normals come out the same are left as they are.
#[derive(Clone)]
pub struct ShadeParts {
    pub how: How,
    pub ids: Vec<PartId>,
    /// As the caller gave them: a refusal quotes what is wrong.
    pub opts: Map,
}

/// The faces whose normals change, and which mesh they are: part `p`'s own, or one of its states'.
fn mesh_of(p: &Part, how: How, state: Option<StateId>) -> Result<(&Arc<Mesh>, Option<StateId>), SohError> {
    let no = |why: String| Err(SohError::new(format!("can't {} {}: {why}", how.name(), describe_part(p))));
    match &p.body {
        PartBody::Path(_) => no("it has no faces".to_owned()),
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => {
            if state.is_some() {
                return no("it has no states (only doors, landing gear, lifts and turrets do)".to_owned());
            }
            let skipped = match part_family(p.ty) {
                Some(Family::Void) => Some("void"),
                Some(Family::Barrier) => Some("barrier"),
                _ => None,
            };
            if let (How::Smooth, PartKind::List, Some(family)) = (how, p.kind(), skipped) {
                return no(format!("the game smooths no {family}s (its Smooth leaves them as they are); flattenParts can flatten one"));
            }
            if mesh.faces() == 0 { no("it has no faces".to_owned()) } else { Ok((mesh, None)) }
        }
        PartBody::State(_) => {
            let body = match decode_state_meshes(p) {
                Err(e) => return no(e.message),
                Ok(None) => return no("Drydock keeps its body as it is, so its faces can't be edited".to_owned()),
                Ok(Some(body)) => body,
            };
            let s = state.unwrap_or(body.current);
            let Some(m) = body.meshes.iter().find(|m| m.state == s) else {
                let all: Vec<String> = body.meshes.iter().map(|m| m.state.to_string()).collect();
                return no(format!("it has no state {s}; its states are {}", if all.is_empty() { "none".to_owned() } else { all.join(", ") }));
            };
            if m.mesh.faces() == 0 {
                return no(format!("it has no faces in state {s}{}", if state.is_none() { ", its current state; name the state whose faces change" } else { "" }));
            }
            Ok((&m.mesh, Some(s)))
        }
    }
}

impl ShadeParts {
    /// The crease angle, whether flat fields stay flat, and the state asked for. Null counts as left out, as JSON gives it.
    fn read(&self) -> Result<(f64, bool, Option<StateId>), SohError> {
        let given = |k: &str| self.opts.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef));
        let crease = match given("creaseDeg") {
            None => SMOOTH_CREASE_DEG,
            Some(Value::Num(x)) if self.how == How::Flatten || (0.0..=180.0).contains(x) => *x,
            Some(_) if self.how == How::Flatten => SMOOTH_CREASE_DEG,
            v => return Err(SohError::new(format!("can't smooth parts: the crease angle must be 0 to 180 degrees, got {}", js_text(v)))),
        };
        let keep_flat = match given("keepFlat") {
            None => false,
            Some(Value::Bool(x)) => *x,
            Some(_) if self.how == How::Flatten => false,
            v => return Err(SohError::new(format!("can't smooth parts: keepFlat is true or false, got {}", js_text(v)))),
        };
        let state = match given("state") {
            None => None,
            Some(Value::Num(x)) if x.trunc() == *x && (0.0..=255.0).contains(x) => Some(StateId(*x as u8)),
            v => return Err(SohError::new(format!("can't {} parts: a state is a whole number from 0 to 255, got {}", self.how.name(), js_text(v)))),
        };
        Ok((crease, keep_flat, state))
    }
}

impl Op for ShadeParts {
    fn label(&self) -> String {
        let verb = if self.how == How::Smooth { "Smooth" } else { "Flatten" };
        match self.ids[..] {
            [id] => format!("{verb} part {id}"),
            _ => format!("{verb} {} parts", self.ids.len()),
        }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let how = self.how.name();
        let (crease, keep_flat, state) = self.read()?;
        let mut ids = JsSet::new();
        self.ids.iter().for_each(|id| {
            ids.add(*id);
        });
        let mut writes = vec![];
        for id in ids.iter() {
            let Some(p) = d.parts.held(*id) else { return Err(SohError::new(format!("can't {how} part {id}: this design has no part {id}"))) };
            let (mesh, state) = mesh_of(p, self.how, state)?;
            // A single quad is flattened by Smooth, as the game does.
            let out = if self.how == How::Smooth && p.kind() != PartKind::Quad {
                // A corner that isn't a finite position: say which part.
                smooth_normals(mesh, &SmoothNormalsOpts { crease_deg: Some(crease), keep_flat: Some(keep_flat), ..SmoothNormalsOpts::default() }).map_err(|e| SohError::new(format!("can't {how} {}: {}", describe_part(p), e.message)))?
            } else {
                flat_normals(mesh)
            };
            if out.nrm.same_bits(&mesh.nrm) {
                continue;
            }
            let faces = Columns { hints: mesh.hints.clone(), ..Columns::of(&out) }.finish(Some(mesh));
            writes.push(MeshFaces { part: *id, state, faces });
        }
        let r = write_mesh_faces(d, &writes)?;
        let motions = motions_by_place(d, &r.design, false);
        // A body has its light from its lines at every edit: they say the same from now on.
        let lines = writes.iter().filter(|w| w.state.is_none()).map(|w| Ok((w.part, lines_by_light(before, w.part, &w.faces, self.how == How::Flatten)?))).collect::<Result<Vec<_>, SohError>>()?;
        Ok(Made::new(r.design, r.change).moving(motions).recording(move |c, _| lines.iter().filter(|x| !x.1.is_empty()).try_fold(c, |c, (part, hard)| with_lines_lit(c, *part, hard))))
    }
}

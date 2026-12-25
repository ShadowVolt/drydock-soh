// SPDX-License-Identifier: MIT
//! Moving one piece of a turret (build/turret-pieces.ts): its base, its gun, the gunner screen or the gunner's place, the
//! last two with the parts of the turret's set that go with them.

use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::map::JsMap;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::Mat4;
use crate::model::transform::TurretPiece;
use crate::planned::Makers;
use crate::build::station_sets::turret_set_sides;
use crate::format::part_types::TURRET;
use crate::format::parts::{part_type_name, Part, PartBody, StateMesh};
use crate::js::jsnum::{js_max, js_min};
use crate::model::args::{in_front, FromValue};
use crate::model::commands::check_matrix;
use crate::model::hull_motion::HullMotion;
use crate::model::change::ChangeEvent;
use crate::model::mat4::determinant3;
use crate::model::state_parts::decode_turret;
use crate::model::symmetry_follow::follow_parts;
use crate::model::transform::{transform_part, transform_turret_piece, turret_piece_of_state};
use crate::vec3::Vec3;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("moveTurretPiece", |a, _| {
        let id = a.id(0)?;
        let piece = a.value(1)?.and_then(|v| TurretPiece::from_value(&v, "piece").ok());
        let Some(piece) = piece else {
            return Err(SohError::new(format!("can't move a piece of part {id}: the piece is 'base', 'gun', 'screen' (the gunner screen) or 'gunner' (the gunner's place). {NOTHING}")));
        };
        Ok(Arc::new(MoveTurretPiece { id, piece, m: a.matrix(2)? }))
    });
}

const NOTHING: &str = "Nothing was changed.";

fn piece_words(piece: TurretPiece) -> &'static str {
    match piece {
        TurretPiece::Base => "base",
        TurretPiece::Gun => "gun",
        TurretPiece::Screen => "gunner screen",
        TurretPiece::Gunner => "gunner's place",
    }
}

/// Edit moveTurretPiece(id, piece, m): piece `piece` of turret `id` ('base', 'gun', 'screen' for the gunner screen, 'gunner' for the gunner's place) moved by `m`, in one undo step, and every other field of the turret as it was (see ...
#[derive(Clone)]
pub struct MoveTurretPiece {
    pub id: PartId,
    pub piece: TurretPiece,
    pub m: Mat4,
}

impl Op for MoveTurretPiece {
    fn label(&self) -> String {
        format!("Move the {} of turret {}", piece_words(self.piece), self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, id, piece, m) = (before.design(), self.id, self.piece, &self.m);
        let what = format!("can't move the {} of part {id}", piece_words(piece));
        let no = |text: String| SohError::new(format!("{what}: {text}. {NOTHING}"));
        let said = |e: SohError| if e.kind == "SohError" { no(e.message) } else { in_front(&what, e) };
        check_matrix(m).map_err(said)?;
        let p = d.parts.held(id).ok_or_else(|| no(format!("the design has no part {id}")))?;
        if p.ty != TURRET || !matches!(p.body, PartBody::State(_)) {
            return Err(no(format!("it is a {}, not a turret", part_type_name(p.ty))));
        }
        if decode_turret(p).is_err() {
            return Err(no("its data can't be read".into()));
        }
        if piece == TurretPiece::Screen && !meshes(p).iter().any(|x| turret_piece_of_state(x.state) == piece) {
            return Err(no("it has no gunner screen".into()));
        }
        if m.iter().enumerate().all(|(i, x)| *x == if i % 5 == 0 { 1.0 } else { 0.0 }) {
            return Ok(Made::unchanged(before));
        }
        let members = match piece {
            TurretPiece::Screen => turret_set_sides(d, id, Some(before.companion()))?.map(|s| s.screen),
            TurretPiece::Gunner => turret_set_sides(d, id, Some(before.companion()))?.map(|s| s.gunner),
            _ => None,
        }
        .unwrap_or_default();
        let next = Arc::new(transform_turret_piece(p, piece, m).map_err(said)?);
        let mut new: Vec<(u32, Arc<Part>)> = d.parts.place_of(id).map(|i| (i, next.clone())).into_iter().collect();
        for x in &members {
            if let (Some(i), Some(q)) = (d.parts.place_of(*x), d.parts.held(*x)) {
                new.push((i, Arc::new(transform_part(q, m).map_err(said)?)));
            }
        }
        new.sort_by_key(|x| x.0);
        let mut motions = vec![HullMotion::Moved { part: id, points: piece_corners(p, &next, piece, determinant3(m) < 0.0) }];
        motions.extend(members.iter().map(|part| HullMotion::Rigid { part: *part, m: *m }));
        let changed = [&[id][..], &members].concat();
        let made = Made::new(d.with_parts(d.parts.with_replaced(&new)), ChangeEvent::parts(vec![], vec![], changed)).moving(motions);
        if members.is_empty() {
            return Ok(made);
        }
        Ok(made.recording(move |c, _| follow_parts(&c, &members, m)))
    }
}

/// The point each piece of turret `id` turns and scales about by default, in the design's frame: the base about its base pivot, the gun about its gun pivot (the game aims and fires from it), the gunner screen about the center of its ...
pub fn turret_piece_pivots(d: &Arc<Design>, id: PartId) -> Option<JsMap<TurretPiece, Option<Vec3>>> {
    let p = d.parts.held(id).filter(|p| p.ty == TURRET)?;
    let b = decode_turret(p).ok()?;
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for m in meshes(p).iter().filter(|m| turret_piece_of_state(m.state) == TurretPiece::Screen) {
        for v in m.mesh.shape.pos.view().iter() {
            for k in 0..3 {
                lo[k] = js_min(lo[k], v[k]);
                hi[k] = js_max(hi[k], v[k]);
            }
        }
    }
    let screen = (lo[0] <= hi[0]).then(|| crate::vec3::mid(&lo, &hi));
    Some([(TurretPiece::Base, Some(b.base_pivot)), (TurretPiece::Gun, Some(b.gun_pivot)), (TurretPiece::Screen, screen), (TurretPiece::Gunner, Some(b.gunner_location))].into_iter().collect())
}

fn meshes(p: &Part) -> &[StateMesh] {
    if let PartBody::State(b) = &p.body { &b.meshes } else { &[] }
}

/// Where each corner of a piece was and is; a mirror turned its triangles round.
fn piece_corners(before: &Part, after: &Part, piece: TurretPiece, mirror: bool) -> Vec<[Vec3; 2]> {
    let mut out = vec![];
    for was in meshes(before).iter().filter(|x| turret_piece_of_state(x.state) == piece) {
        let Some(now) = meshes(after).iter().find(|x| x.state == was.state) else { continue };
        for (a, b) in was.mesh.shape.pos.view().tris().zip(now.mesh.shape.pos.view().tris()) {
            out.extend((0..3).map(|k| [*a[k], *b[if mirror { 2 - k } else { k }]]));
        }
    }
    out
}

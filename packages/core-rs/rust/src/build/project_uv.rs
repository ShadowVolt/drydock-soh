// SPDX-License-Identifier: MIT
//! The game's texture projections on whole parts (build/project-uv.ts): each part's faces, or one state's, with new UVs.

use crate::model::body_common::describe_part as describe;
use crate::format::parts::{Part, PartBody};
use crate::js::json::Map;
use crate::js::map::JsSet;
use crate::mesh::{Columns, Mesh};
use crate::model::args::{in_front, js_text, FromValue};
use crate::model::commands::{write_mesh_faces, MeshFaces};
use crate::model::state_parts::decode_state_meshes;
use crate::wire::Value;
use crate::format::errors::SohError;
use crate::format::parts::{PartId, StateId};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::Mat4;
use crate::planned::Makers;
use crate::texture::game_projections::{check_options, inverse_of, project_uv, ProjectMode, ProjectOptions};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("projectPartUV", |a, _| Ok(Arc::new(ProjectPartUV { ids: a.ids(0)?, mode: a.typed(1, "can't project UVs")?, grid: a.matrix(2)?, opts: a.typed_or_default(3, "can't project UVs")? })));
}

#[derive(Clone, Default)]
pub struct ProjectPartUVOpts {
    /// Feet per texture tile: along grid X and Y (planar), along the axis (cylindrical).
    pub size: Option<f64>,
    /// Tiles round the full turn (cylindrical, spherical) and pole to pole (spherical). 10 by default.
    pub reps: Option<f64>,
    pub state: Option<StateId>,
}

/// Projects UVs onto every face of parts `ids` with projectUV (`mode`, `grid`, `opts.size`, `opts.reps`), or for a door, landing gear, lift or turret onto state `opts.state` (its current state by default).
#[derive(Clone)]
pub struct ProjectPartUV {
    pub ids: Vec<PartId>,
    pub mode: ProjectMode,
    pub grid: Mat4,
    pub opts: ProjectPartUVOpts,
}

impl Op for ProjectPartUV {
    fn label(&self) -> String {
        match self.ids[..] {
            [id] => format!("Project UVs onto part {id}"),
            _ => format!("Project UVs onto {} parts", self.ids.len()),
        }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let o = ProjectOptions { size: self.opts.size, reps: self.opts.reps };
        check_options(self.mode, &o).map_err(|e| in_front("can't project UVs", e))?;
        inverse_of(&self.grid, false).map_err(|e| in_front("can't project UVs", e))?;
        let mut writes = vec![];
        for id in self.ids.iter().copied().collect::<JsSet<PartId>>().iter() {
            let Some(p) = d.parts.held(*id) else { return Err(SohError::new(format!("can't project UVs onto part {id}: this design has no part {id}"))) };
            let (mesh, state) = mesh_of(p, self.opts.state)?;
            let out = project_uv(mesh, self.mode, &self.grid, &o).map_err(|e| in_front(&format!("can't project UVs onto {}", describe(p)), e))?;
            if !out.uv.same_bits(&mesh.uv) {
                writes.push(MeshFaces { part: *id, state, faces: Columns { hints: mesh.hints.clone(), ..Columns::of(&out) }.finish(Some(mesh)) });
            }
        }
        let r = write_mesh_faces(d, &writes)?;
        Ok(Made::new(r.design, r.change))
    }
}

impl FromValue for ProjectPartUVOpts {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let empty = Map::new();
        let o = match v {
            Value::Obj(o) => o,
            _ => &empty,
        };
        let given = |k: &str| o.get(k).filter(|v| **v != Value::Undef);
        let number = |k: &str| given(k).map(|v| if let Value::Num(x) = v { *x } else { f64::NAN });
        let state = match given("state").filter(|v| **v != Value::Null) {
            None => None,
            Some(Value::Num(x)) if x.fract() == 0.0 && (0.0..=255.0).contains(x) => Some(StateId(*x as u8)),
            v => return Err(SohError::new(format!("{place}: a state is a whole number from 0 to 255, got {}", js_text(v)))),
        };
        Ok(ProjectPartUVOpts { size: number("size"), reps: number("reps"), state })
    }
}

/// The faces to project onto, and which state's they are.
fn mesh_of(p: &Arc<Part>, state: Option<StateId>) -> Result<(&Arc<Mesh>, Option<StateId>), SohError> {
    let what = format!("can't project UVs onto {}", describe(p));
    let no = |text: String| Err(SohError::new(format!("{what}: {text}")));
    match &p.body {
        PartBody::Path(_) => no("it has no faces".into()),
        PartBody::Quad { .. } => no("the game's projections leave screens, stations, consoles, icons and posts as they are".into()),
        PartBody::List { .. } if state.is_some() => no("it has no states (only doors, landing gear, lifts and turrets do)".into()),
        PartBody::List { mesh, .. } if mesh.faces() == 0 => no("it has no faces".into()),
        PartBody::List { mesh, .. } => Ok((mesh, None)),
        PartBody::State(_) => {
            let Some(b) = decode_state_meshes(p).map_err(|e| in_front(&what, e))? else { return no("Drydock keeps its body as it is, so its faces can't be edited".into()) };
            let s = state.unwrap_or(b.current);
            let Some(m) = b.meshes.iter().find(|x| x.state == s) else {
                let all: Vec<String> = b.meshes.iter().map(|x| x.state.to_string()).collect();
                return no(format!("it has no state {s}; its states are {}", if all.is_empty() { "none".to_owned() } else { all.join(", ") }));
            };
            if m.mesh.faces() == 0 {
                let current = if state.is_none() { ", its current state; name the state whose faces change" } else { "" };
                return no(format!("it has no faces in state {s}{current}"));
            }
            Ok((&m.mesh, Some(s)))
        }
    }
}

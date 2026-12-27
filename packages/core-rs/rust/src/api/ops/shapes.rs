// SPDX-License-Identifier: MIT
//! What the tools ask of parts against each other and against reference pictures: how they join, a section, a distance, volumes, and the drawings of these. Each is put together in the module
//! it names; here is only what crosses. TypeScript's side: src/api/ops.ts, asked by packages/tools/src/questions.ts.

use super::{ops, On};
use crate::api::plain_out::{plain, plain_names};
use crate::build::hull::loft::SectionLoftSpec;
use crate::checks::joins::{joins_told, JoinAlso, JoinTold, JoinsTold};
use crate::checks::part_volume::{part_volumes, PartVolume, PartVolumes, SharedVolume};
use crate::fit::lay::{Lay, LaidPicture};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::joins::drawn::hiders_of;
use crate::geometry::joins::faults::{JoinFault, JoinFaultKind};
use crate::geometry::joins::place::{join_place, JoinPlace};
use crate::geometry::joins::solid::{solids_named, solids_of, Solids};
use crate::geometry::section::apart::{apart, Apart};
use crate::geometry::section::relate::{Relation, RelationKind};
use crate::geometry::section::slice::{section, Section, SectionLoop, SectionPart, SectionPlane};
use crate::model::args::FromValue;
use crate::ops::Ops;
use crate::render::beside::place::{mark_place, MarkedPicture};
use crate::render::beside::tiles::{side_by_side, Tile};
use crate::render::section::draw::{draw_section, SectionDrawing};
use crate::render::section::profiles::draw_profiles;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops,
        "shapes.joins" => joins,
        "shapes.joinPlace" => place,
        "shapes.section" => slice,
        "shapes.sectionPicture" => section_picture,
        "shapes.apart" => distances,
        "shapes.volumes" => volumes,
        "shapes.profiles" => profiles,
        "shapes.sideBySide" => beside,
        "shapes.markPlace" => mark,
        "shapes.camera" => camera,
    );
}

pub struct JoinsAsk {
    pub on: On,
    /// The ship before an edit: only what the edit made wrong is told then.
    pub before: Option<On>,
    /// These two parts alone.
    pub only: Option<[PartId; 2]>,
}
pub struct PlaceAsk {
    pub on: On,
    pub a: PartId,
    pub b: PartId,
    pub near: Option<Vec3>,
}
/// A plane by a point on it and the way it faces.
pub struct PlaneAsk {
    pub at: Vec3,
    pub normal: Vec3,
}
pub struct SectionAsk {
    pub on: On,
    pub plane: PlaneAsk,
    /// None: every Hull and Mesh part.
    pub parts: Option<Vec<PartId>>,
}
pub struct SectionPictureAsk {
    pub on: On,
    pub plane: PlaneAsk,
    pub parts: Option<Vec<PartId>>,
    pub names: Vec<NameOf>,
    pub reference: Option<LaidPicture>,
    pub size: u32,
}
/// What a drawing's key calls a part; one that isn't named is its number.
pub struct NameOf {
    pub part: PartId,
    pub name: String,
}
pub struct SectionPictureOut {
    pub png: Arc<[u8]>,
    pub section: Section,
    /// The name of each part's color in the picture, in the section's order.
    pub colors: Vec<String>,
}
pub struct ApartAsk {
    pub on: On,
    pub a: PartId,
    pub b: PartId,
    pub points: Vec<Vec3>,
}
pub struct VolumesAsk {
    pub on: On,
    pub parts: Option<Vec<PartId>>,
}
pub struct ProfilesAsk {
    /// A SectionLoftSpec as addSectionLoft takes it.
    pub spec: Value,
    pub size: u32,
}
pub struct ProfilesOut {
    pub png: Arc<[u8]>,
    pub lines: Vec<String>,
}
pub struct BesideAsk {
    pub pictures: Vec<Tile>,
}
pub struct MarkAsk {
    pub picture: LaidPicture,
    pub at: Vec3,
    pub max_side: u32,
}
pub struct CameraAsk {
    pub picture: LaidPicture,
}
/// The camera that sees the ship as a reference shows it: without perspective, its square picture `ortho_height` feet a side.
pub struct CameraOut {
    pub eye: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub ortho_height: f64,
}
plain_names!(JoinFaultKind, RelationKind);
plain! {
    JoinsAsk { on, before, only }
    JoinFault { kind, part, of, at, size_ft, box_, count }
    JoinAlso { part, of, at }
    JoinTold { fault, also }
    JoinsTold { added, resolved, known, left, skipped }
    PlaceAsk { on, a, b, near }
    JoinPlace { at, show_ft, from, box_, gap_ft, marks }
    PlaneAsk { at, normal }
    SectionAsk { on, plane, parts }
    SectionPlane { at, u, v, normal }
    SectionLoop { points, closed, hole }
    SectionPart { part, loops, area_ft2 }
    Relation { kind, a, b, ft, from, to, loops, area_ft2, stands_out, out_ft, other_out_ft }
    Section { plane, parts, relations, left }
    NameOf { part, name }
    LaidPicture { png, origin, u, v, width_ft, name }
    SectionPictureAsk { on, plane, parts, names, reference, size }
    SectionPictureOut { png, section, colors }
    ApartAsk { on, a, b, points }
    Apart { at, on_a, on_b, ft, stands_out, out_ft, out_at, inside }
    VolumesAsk { on, parts }
    PartVolume { part, m3 }
    SharedVolume { a, b, m3 }
    PartVolumes { parts, shared, together_m3, twice_m3 }
    ProfilesAsk { spec, size }
    ProfilesOut { png, lines }
    Tile { png, title }
    BesideAsk { pictures }
    MarkAsk { picture, at, max_side }
    MarkedPicture { png, px, on_picture }
    CameraAsk { picture }
    CameraOut { eye, target, up, ortho_height }
}

fn joins(a: JoinsAsk) -> Result<JoinsTold, SohError> {
    joins_told(&a.on.0, a.before.as_ref().map(|b| &b.0), a.only)
}

fn place(a: PlaceAsk) -> Result<JoinPlace, SohError> {
    let two = solids_named(&a.on.0, &[a.a, a.b])?;
    let [first, second] = &two[..] else { return Err(SohError::new("a join is of two parts")) };
    join_place(first, second, a.near.as_ref(), &hiders_of(&a.on.0))
}

fn slice(a: SectionAsk) -> Result<Section, SohError> {
    section(&a.on.0, &SectionPlane::new(a.plane.at, a.plane.normal)?, a.parts.as_deref())
}

fn section_picture(a: SectionPictureAsk) -> Result<SectionPictureOut, SohError> {
    let section = section(&a.on.0, &SectionPlane::new(a.plane.at, a.plane.normal)?, a.parts.as_deref())?;
    let name = |id: PartId| a.names.iter().find(|n| n.part == id).map_or_else(|| id.to_string(), |n| format!("{id} {}", n.name));
    let names: Vec<String> = section.parts.iter().map(|p| name(p.part)).collect();
    let png = draw_section(&SectionDrawing { section: &section, names: &names, reference: a.reference.as_ref(), size: a.size })?.into();
    let colors = (0..section.parts.len()).map(|i| crate::render::part_colors::part_color(i).name.to_owned()).collect();
    Ok(SectionPictureOut { png, section, colors })
}

fn distances(a: ApartAsk) -> Result<Vec<Apart>, SohError> {
    let two = solids_named(&a.on.0, &[a.a, a.b])?;
    let [first, second] = &two[..] else { return Err(SohError::new("a distance is between two parts")) };
    apart(first, second, &a.points)
}

fn volumes(a: VolumesAsk) -> Result<PartVolumes, SohError> {
    // Hull parts alone hold the ship's volume, so they are what is asked for when none are named.
    part_volumes(&match &a.parts {
        Some(ids) => solids_named(&a.on.0, ids)?,
        None => solids_of(&a.on.0, Solids::Hulls)?,
    })
}

fn profiles(a: ProfilesAsk) -> Result<ProfilesOut, SohError> {
    let drawn = draw_profiles(&SectionLoftSpec::from_value(&a.spec, "spec")?, a.size)?;
    Ok(ProfilesOut { png: drawn.png.into(), lines: drawn.lines })
}

fn beside(a: BesideAsk) -> Result<Arc<[u8]>, SohError> {
    side_by_side(&a.pictures).map(Into::into)
}

fn mark(a: MarkAsk) -> Result<MarkedPicture, SohError> {
    mark_place(&a.picture, &a.at, a.max_side)
}

fn camera(a: CameraAsk) -> Result<CameraOut, SohError> {
    let c = Lay::of(&a.picture)?.camera();
    Ok(CameraOut { eye: c.eye, target: c.target, up: a.picture.v, ortho_height: c.ortho_height.unwrap_or(a.picture.width_ft) })
}

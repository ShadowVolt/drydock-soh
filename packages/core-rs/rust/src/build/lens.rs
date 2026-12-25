// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Parts made into Light, Nav, Beacon or Strobe lenses (job 3), as the game's designer makes them: AuScParts::MakeNavLightLens,
//! MakeLightLens, MakeRotatingBeaconLens and MakeStrobeLens (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:3226, 3382, 3575,
//! 3616). A lens takes the part's faces as they are and its group; the part goes, and the lens has a number of its own.
//!
//! **One color for all of a kind.** A finished ship draws all its Light lenses as one piece, and so all its Beacon and all its Strobe
//! lenses, in the color of the one its loop came to last (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:3379-3423,
//! 3614-3685, and RenderLensVAOs at 14034). The loop runs over AuScParts, a QHash (auscparts.h:358), whose order is no order of numbers: so
//! which lens gives the color can't be told beforehand, and only giving them all one color settles it. Nav lenses keep their own (:3384).

use crate::format::binary::{QColor, Writer};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HEADLIGHT_LENS, LIGHT_LENS, NAV_LIGHT_LENS, ROTATING_BEACON_LENS, STROBE_LENS};
use crate::format::parts::{Part, PartBody, PartHeader, PartId};
use crate::given::{plural, TypeOrName};
use crate::build::mark_fit::unit;
use crate::build::mark_mesh::paint_of;
use crate::build::marks::{refused, said};
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::companion::surface_sheets::{only, rgb};
use crate::model::args::{field, FromValue};
use crate::model::body_common::describe_part;
use crate::model::change::{merge_changes, ChangeEvent};
use crate::model::commands::{add_part, copied, delete_part, find_part, replace_parts};
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::collections::BTreeSet;
use std::sync::Arc;

const LENS: &str = "can't make the lens";

pub fn register(makers: &mut Makers) {
    makers.own("makeLens", |a, _| {
        let no = |why: &str| refused(LENS, why);
        let parts = a.ids(0)?;
        let kind = LensKind::from_name(&a.typed::<String>(1, "kind")?).ok_or_else(|| no("the kind is 'light', 'nav', 'beacon' or 'strobe'"))?;
        let color = rgb(a.value(2)?.as_ref()).ok_or_else(|| no("the color is [r, g, b], whole numbers from 0 to 255"))?;
        let v = a.value(3)?.filter(|v| !matches!(v, Value::Null | Value::Undef));
        let m = v.as_ref().map(|v| only(v, &["axis", "matchOthers"], "the options are { axis?, matchOthers? }")).transpose().map_err(|why| no(&why))?;
        let given = |k: &str| m.and_then(|m| field(m, k)).filter(|v| **v != Value::Null);
        let axis = given("axis").map(|v| <[f64; 3]>::from_value(v, "axis")).transpose()?;
        if axis.is_some() && kind != LensKind::Beacon {
            return Err(no("only a beacon turns, so only a beacon takes an axis"));
        }
        let axis = axis.map(|a| unit(&a).ok_or_else(|| no("the axis points nowhere"))).transpose()?.unwrap_or([0.0, 0.0, 1.0]);
        let match_others = given("matchOthers").map(|v| bool::from_value(v, "matchOthers")).transpose()?.unwrap_or(false);
        if parts.is_empty() {
            return Err(no("no part was selected"));
        }
        Ok(Arc::new(MakeLens { parts, kind, color, axis, match_others }))
    });
}

named! {
    pub enum LensKind { Light = "light", Nav = "nav", Beacon = "beacon", Strobe = "strobe" }
}

impl LensKind {
    fn ty(self) -> u8 {
        match self {
            LensKind::Light => LIGHT_LENS,
            LensKind::Nav => NAV_LIGHT_LENS,
            LensKind::Beacon => ROTATING_BEACON_LENS,
            LensKind::Strobe => STROBE_LENS,
        }
    }

    fn title(self) -> &'static str {
        match self {
            LensKind::Light => "Light",
            LensKind::Nav => "Nav",
            LensKind::Beacon => "Beacon",
            LensKind::Strobe => "Strobe",
        }
    }
}

/// makeLens(parts, kind, color, { axis?, matchOthers? })
#[derive(Clone)]
pub struct MakeLens {
    pub parts: Vec<PartId>,
    pub kind: LensKind,
    pub color: [u8; 3],
    /// What a beacon turns about.
    pub axis: Vec3,
    /// The ship's other lenses of the kind take the color too.
    pub match_others: bool,
}

/// A QColor's bytes in a part.
const COLOR_BYTES: usize = 11;

/// The color a lens is stored with; None for one of a version before lenses had their own.
fn color_of(p: &Part) -> Option<QColor> {
    if matches!(p.ty, ROTATING_BEACON_LENS | STROBE_LENS) && p.header.version < 0x0e {
        return None;
    }
    let PartBody::List { suffix, .. } = &p.body else { return None };
    crate::format::binary::Reader::new(suffix).qcolor().ok()
}

fn with_color(p: &Arc<Part>, c: &QColor) -> Option<Arc<Part>> {
    let PartBody::List { mesh, suffix } = &p.body else { return None };
    let rest = suffix.get(COLOR_BYTES..)?;
    let mut w = Writer::new();
    w.qcolor(c);
    w.raw(rest);
    Some(Arc::new(p.with_body(PartBody::List { mesh: mesh.clone(), suffix: w.buf.into() })))
}

/// The same color but for how it is stored.
fn same(a: &QColor, b: &QColor) -> bool {
    [a.r >> 8, a.g >> 8, a.b >> 8] == [b.r >> 8, b.g >> 8, b.b >> 8]
}

impl Op for MakeLens {
    fn label(&self) -> String {
        format!("Make {} lens", self.kind.title())
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        self.made(before.design()).map_err(|e| said(LENS, e))
    }
}

impl MakeLens {
    fn made<'a>(&self, d: &Arc<Design>) -> Result<Made<'a>, SohError> {
        let color = paint_of(self.color);
        let mut suffix = Writer::new();
        suffix.qcolor(&color);
        if self.kind == LensKind::Beacon {
            suffix.point(&self.axis);
        }
        let suffix: Arc<[u8]> = suffix.buf.into();
        let mut out = d.clone();
        let (mut told, mut from) = (ChangeEvent::nothing(), vec![]);
        let mut ours = BTreeSet::new();
        let mut seen = BTreeSet::new();
        for id in self.parts.iter().filter(|id| seen.insert(**id)) {
            let p = find_part(d, *id)?;
            // CanMakeIntoOtherPart: AuScMeshBase, AuScVoid and AuScBarrier (auscparts.h:3510, 11563, 12513).
            let PartBody::List { mesh, .. } = &p.body else {
                return Err(SohError::new(format!("{} can't be made into another part: only mesh, hull, void and barrier parts can", describe_part(p))));
            };
            if mesh.faces() == 0 {
                return Err(SohError::new(format!("{} has no faces", describe_part(p))));
            }
            let lens = new_part(&out, &TypeOrName::Type(f64::from(self.kind.ty())), &PartGeometry::Faces { faces: mesh.clone() }, None, &NewPartOptions::default())?;
            let lens = lens.with_header(PartHeader { group: p.header.group.clone(), ..lens.header.clone() });
            let lens = Arc::new(lens.with_body(PartBody::List { mesh: mesh.clone(), suffix: suffix.clone() }));
            let (without, gone) = delete_part(&out, *id)?;
            let (with, new) = add_part(&without, &lens)?;
            from.extend(copied(&new, *id, None));
            ours.insert(lens.id);
            told = merge_changes(&told, &merge_changes(&gone, &new));
            out = with;
        }
        // ---- the others that glow with them
        let mut notes = vec![];
        if self.kind != LensKind::Nav {
            let title = self.kind.title();
            let others: Vec<&Arc<Part>> = out.parts.iter().filter(|p| p.ty == self.kind.ty() && !ours.contains(&p.id)).filter(|p| color_of(p).is_none_or(|c| !same(&c, &color))).collect();
            let old = self.kind == LensKind::Light && out.parts.iter().any(|p| p.ty == HEADLIGHT_LENS);
            let (able, unable): (Vec<_>, Vec<_>) = others.iter().map(|p| color_of(p).and_then(|_| with_color(p, &color))).partition(Option::is_some);
            if !others.is_empty() && !self.match_others {
                let n = others.len() as f64;
                notes.push(format!(
                    "The ship has {} in another color, and the game shows all {title} lenses in the color of one of them, which can't be told beforehand. Make lens again with matchOthers gives them all this color.",
                    plural(n, &format!("other {title} lens"), &format!("other {title} lenses"))
                ));
            } else if !able.is_empty() {
                let able: Vec<Arc<Part>> = able.into_iter().flatten().collect();
                let ids: Vec<PartId> = able.iter().map(|p| p.id).collect();
                out = replace_parts(&out, &able);
                notes.push(format!("{} took the color too, as the game shows all {title} lenses in one.", plural(ids.len() as f64, &format!("other {title} lens"), &format!("other {title} lenses"))));
                told = merge_changes(&told, &ChangeEvent::parts(vec![], vec![], ids));
            }
            if old || self.match_others && !unable.is_empty() {
                notes.push(format!("The ship has {title} lenses from an old version of the game, which hold no color of their own. The game may show all {title} lenses in theirs; make those parts into lenses again to give them this one."));
            }
        }
        Ok(Made::new(out, told.with_notes(notes)).made_from(from))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;
    use crate::format::part_types::MESH;
    use crate::model::testing::{design, plain};

    fn boxed(id: u16) -> Arc<Part> {
        let at = f64::from(id) * 10.0;
        Arc::new(plain(id, MESH, 0x11, PartBody::List { mesh: box_faces(&[at, 0.0, 0.0], &[at + 1.0, 1.0, 1.0]), suffix: Arc::default() }))
    }
    fn lens(d: &Arc<Design>, id: u16, color: [u8; 3], match_others: bool) -> (Arc<Design>, ChangeEvent) {
        let op = MakeLens { parts: vec![PartId(id)], kind: LensKind::Beacon, color, axis: [0.0, 1.0, 0.0], match_others };
        let (d, told, ..) = op.made(d).unwrap().of_the_parts();
        (d, told)
    }

    #[test]
    fn beacons_share_a_color_only_when_asked_and_keep_their_axes() {
        let (d, _) = lens(&design(vec![boxed(1), boxed(2)]), 1, [255, 0, 0], false);
        let (apart, told) = lens(&d, 2, [0, 0, 255], false);
        assert!(told.notes.iter().any(|n| n.contains("matchOthers")));
        let colors = |d: &Design| d.parts.iter().map(|p| color_of(p).unwrap().b >> 8).collect::<BTreeSet<_>>();
        assert_eq!(colors(&apart), BTreeSet::from([0, 255]));
        let (one, _) = lens(&d, 2, [0, 0, 255], true);
        assert_eq!(colors(&one), BTreeSet::from([255]));
        // Preview lights them by what was made.
        let lit = crate::render::scene::beacons_of(&one);
        assert!(lit.len() == 2 && lit.iter().all(|b| b.axis == [0.0, 1.0, 0.0] && b.color[2] > 0.99 && b.color[0] == 0.0));
        assert!(one.parts.iter().all(|p| matches!(&p.body, PartBody::List { suffix, .. } if suffix.len() == COLOR_BYTES + 24)));
    }
}

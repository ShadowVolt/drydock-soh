// SPDX-License-Identifier: MIT
//! Cuts that stay open: a cut made with a part that has a net keeps that net in its step (companion/body.rs `BodyStep::cutter`), so the well in a hull can be moved and
//! reshaped later. build/hull/steps.rs keeps the steps and plays them again; what is a body's alone is here.
//!
//! - **A cutter's frame** leads to the frame of the body that was cut, so moving that body whole needs nothing done here. What comes from the page or goes to it is in the
//!   ship (`shape_of`, `setCutter`).
//! - **A cut that no longer meets the body** stays in the list, is named in the note, and comes back when it meets it again. What its walls wore is kept in the step until
//!   then (`looks`), as there is no wall to read it from.
//! - **A cutter without a net,** or one that was cut itself, is kept as faces, as a form's is, and isn't open.
//! - **The walls of a cut** wear what the user sees on them, area for area, whatever became of the cutter (`Cuts`). In a cut that was done on both sides of the body's
//!   middle both walls are of the same area.

use super::from_mesh::net_of;
use super::lies::{middle_of, uv_at, Lies, On, SAME_FT};
use super::looks::{dressed, Look, Worn};
use super::make::{areas_within, body_here, mean2, reach_in, remade_telling, settled_whole, state_of};
use super::net::{placed, unplaced, way_by, Net};
use super::skin::{skin, Skin, Surface};
use super::went::{numbers_of, Changed, CutWent, Ways, Went};
use crate::build::hull::forms::{like, change_form_step, remove_form_step, steps_made, FormState};
use crate::build::hull::steps::{cutter_in_ship, in_paint_of, mirror_of_step, not_made, united_solid, unwrapped, unwrapped_op, walls_on_slots, PlayedOn, CUT};
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::build::tiles_kept::tiled_faces;
use crate::companion::body::{BodyDrawing, BodyStep};
use crate::companion::drawings::{drawing_of, with_drawing, Drawing, FormDrawing, FormStep};
use crate::companion::types::Extra;
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::header::masked_tex_index;
use crate::format::parts::PartId;
use crate::format::view::{nums, object};
use crate::geometry::rasterise::part_faces;
use crate::given::TypeOrName;
use crate::js::json::Map;
use crate::js::jsnum::fround;
use crate::mesh::{Columns, Mesh};
use crate::model::args::{cutter_faces, FromValue};
use crate::model::edit::{Budget, Cx, Made, Op, State};
use crate::model::mat4::{apply_point, invert_affine, multiply, Mat4};
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{distance, scale, Vec2, Vec3};
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("setCutter", |a, _| {
        let part = a.id(0)?;
        let what = format!("can't change a cut in part {part}");
        let step = a.typed(1, &what)?;
        let shape = match a.value(2)? {
            None | Some(Value::Null | Value::Undef) => None,
            Some(v) => Some(BodyDrawing::from_value(&v, &format!("{what}: shape"))?),
        };
        Ok(Arc::new(SetCutter { part, step, shape }))
    });
}

/// Changes a body that part `part` was cut with, or takes the cut out, and makes the part again.
#[derive(Clone)]
pub struct SetCutter {
    pub part: PartId,
    /// The step's id.
    pub step: u32,
    /// The cutter in the ship, as `shape_of` gives it; None takes the cut out.
    pub shape: Option<BodyDrawing>,
}

impl Op for SetCutter {
    fn label(&self) -> String {
        if self.shape.is_some() { "Change Cut" } else { "Take Cut Out" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let part = self.part;
        let what = |e: SohError| SohError { message: format!("can't change a cut in part {part}: {}", e.message), ..e };
        if let Some(Drawing::Form(old)) = drawing_of(before.companion(), part).map(|x| x.here()) {
            let given_back = (self.step as usize).checked_sub(1).and_then(|k| old.steps.get(k)).map(|s| (s.op.clone(), s.args.clone())).filter(|_| self.shape.is_none());
            let frame = old.frame;
            return match &self.shape {
                Some(x) => change_form_step(before, part, old, self.step, &skin(x)?.faces),
                None => remove_form_step(before, part, old, self.step),
            }
            .and_then(|made| united_back(before, part, made, given_back.as_ref().map(|(op, args)| (&op[..], &args[..])), &frame))
            .map_err(what);
        }
        let Some(b) = body_here(before, part) else {
            return Err(what(SohError::new("it keeps no cuts that can be changed: it has no points and edges of its own, or was changed elsewhere since")));
        };
        let shape = match &self.shape {
            // Its own frame again, to the bit, where it is the one that `shape_of` gave.
            Some(x) => {
                let own = cutter_of(&b, self.step).map(|c| c.frame).filter(|f| multiply(&b.frame, f) == x.frame);
                let frame = own.map_or_else(|| Ok(multiply(&invert_affine(&b.frame)?, &x.frame)), Ok).map_err(what)?;
                Some(BodyDrawing { frame, steps: vec![], ..x.clone() })
            }
            None => None,
        };
        let taken_out = b.steps.iter().find(|s| s.id == self.step && s.cutter.is_none()).filter(|_| self.shape.is_none()).map(|s| (&s.op[..], &s.args[..]));
        let made = remade_telling(before, part, &b, cutter_set(&b, self.step, shape).map_err(what)?, self.step).map_err(what)?;
        united_back(before, part, made, taken_out, &b.frame).map_err(what)
    }
}

/// What taking a cut out made, with the part that was united by it as a part of its own again: its shape is in the step, and its paint on the faces of it that are seen.
fn united_back<'a>(before: &State, part: PartId, made: Made<'a>, step: Option<(&str, &[Value])>, frame: &Mat4) -> Result<Made<'a>, SohError> {
    let Some((op, args)) = step else { return Ok(made) };
    let Some((p, was)) = before.design().parts.held(part).and_then(|p| Some((p, part_faces(p)?))) else { return Ok(made) };
    let Some(solid) = united_solid(op, args, frame)? else { return Ok(made) };
    let faces = in_paint_of(&like(before.design(), was, &solid), was)?;
    let new = new_part(before.design(), &TypeOrName::Type(f64::from(p.ty)), &PartGeometry::Faces { faces }, None, &NewPartOptions { group: None, operator: None })?;
    made.adding(&new, |id| format!("part {id} is what was united with part {part} there, a part of its own again in its shape and paint. Its name, and the sections and cuts it had, aren't kept; undo has them."))
}

/// The net a step was cut with; None for a step without one, or that isn't there.
pub fn cutter_of(b: &BodyDrawing, step: u32) -> Option<&Arc<BodyDrawing>> {
    b.steps.iter().find(|s| s.id == step)?.cutter.as_ref()
}

/// The same for part `part` as this part has it, in the ship: what the page opens, draws and gives back to setCutter.
pub fn shape_of(c: &Companion, part: PartId, step: u32) -> Option<BodyDrawing> {
    let own = drawing_of(c, part);
    // A form keeps the faces of its cutters: their body is read from those.
    if let Some(f) = own.as_ref().and_then(|x| x.form()) {
        let step = f.steps.get((step as usize).checked_sub(1)?)?;
        return net_of(&cutter_in_ship(step, &f.frame).ok()??).ok();
    }
    let b = own.and_then(|x| x.body()).or_else(|| room_net(c, part))?;
    let cutter = cutter_of(&b, step)?;
    Some(BodyDrawing { frame: crate::model::mat4::multiply(&b.frame, &cutter.frame), ..(**cutter).clone() })
}

/// The net of the room whose walls part `part` shows, in the ship.
fn room_net(c: &Companion, part: PartId) -> Option<BodyDrawing> {
    let (_, r) = crate::interior::body_room::room_of_net(c, part)?;
    if let crate::companion::Space::Body(b) = &r.seen { Some(crate::interior::body_room::body_in_ship(r, b)) } else { None }
}

/// An area of a cutter.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OfCut {
    pub step: u32,
    pub area: u32,
}

/// A cutter in the ship, with its faces to ask.
struct Placed {
    step: u32,
    body: BodyDrawing,
    skin: Skin,
    lies: Lies,
    /// The mirror to its other side, in the ship, for a cut that was done on both.
    across: Option<Mat4>,
    /// How far off its faces the walls may lie: further than SAME_FT where other rules made them.
    reach: f64,
}

/// The cutter of a step of `b`, placed; None for a step without one.
fn placed_cutter(b: &BodyDrawing, s: &BodyStep, reach: f64) -> Result<Option<Placed>, SohError> {
    let Some(c) = &s.cutter else { return Ok(None) };
    let body = placed(&BodyDrawing { frame: multiply(&b.frame, &c.frame), ..(**c).clone() })?;
    let skin = skin(&body)?;
    let across = match mirror_of_step(s)? {
        Some(m) => Some(multiply(&b.frame, &multiply(&m, &invert_affine(&b.frame)?))),
        None => None,
    };
    Ok(Some(Placed { step: s.id, lies: Lies::on(&skin.faces), body, skin, across, reach }))
}

impl Placed {
    /// The place of a wall on this cutter: on its faces, and whether it was found by the mirror. A cut's walls look the other way than the cutter's faces, those of an
    /// intersection the same.
    fn on(&self, p: &Vec3, n: Option<&Vec3>) -> Option<(On, bool)> {
        let near = |p: &Vec3, n: Option<Vec3>| match n {
            None => self.lies.near(p, None, self.reach),
            Some(n) => self.lies.near_either(p, &scale(&n, -1.0), self.reach),
        };
        if let Some(on) = near(p, n.copied()) {
            return Some((on, false));
        }
        let m = self.across.as_ref()?;
        near(&apply_point(m, p), n.map(|n| way_by(m, n))).map(|on| (on, true))
    }

    /// The same for a stored face, by its middle.
    fn under(&self, m: &Mesh, f: u32) -> Option<(On, bool)> {
        let (p, n) = middle_of(m, f)?;
        self.on(&p, Some(&n))
    }

    /// The numbers of a place on one of its areas, by the face of it that is nearest.
    fn numbers(&self, area: u32, p: &Vec3, mirrored: bool) -> Option<Vec2> {
        let p = match &self.across {
            Some(m) if mirrored => apply_point(m, p),
            _ => *p,
        };
        let near = self.lies.all_near(&p, 2.0 * self.reach);
        let on = near.iter().filter(|on| self.skin.of[on.face as usize].area == area).min_by(|a, b| a.off.total_cmp(&b.off))?;
        Some(uv_at(&self.skin, on).1)
    }
}

/// For each stored face, the area of a cutter that it lies on, within 0.005 ft. `b`: the body as the part has it, `faces`: the part's.
pub fn on_cutter(b: &BodyDrawing, faces: &Mesh) -> Result<Vec<Option<OfCut>>, SohError> {
    on_cutter_within(b, faces, SAME_FT)
}

fn on_cutter_within(b: &BodyDrawing, faces: &Mesh, reach: f64) -> Result<Vec<Option<OfCut>>, SohError> {
    let mut all = vec![];
    for s in &b.steps {
        all.extend(placed_cutter(b, s, reach)?);
    }
    let one = |f: u32| all.iter().rev().find_map(|c| c.under(faces, f).map(|(on, _)| OfCut { step: c.step, area: c.skin.of[on.face as usize].area }));
    Ok((0..faces.faces()).map(one).collect())
}

/// For each stored face of a part with a net, what it lies on: its own area, or a cutter's (packages/core-rs/src/api/bodies.ts `BodyFaces`). 0 for neither.
pub struct BodyFaces {
    pub area: Arc<[u32]>,
    /// The step whose cutter it lies on.
    pub cut: Arc<[u32]>,
    pub cut_area: Arc<[u32]>,
}

/// None for a part without a net. The page asks once after each step, for what a click meets.
pub fn body_faces(d: &Arc<Design>, c: &Arc<Companion>, part: PartId) -> Result<Option<BodyFaces>, SohError> {
    let Some(b) = crate::interior::body_room::net_shown(&State::new(d.clone(), c.clone()), part)? else { return Ok(None) };
    let Some(m) = d.parts.held(part).and_then(|p| part_faces(p)) else { return Ok(None) };
    let here = placed(&b)?;
    let under = |reach: f64| -> Result<Vec<(Option<u32>, Option<OfCut>)>, SohError> {
        let own = areas_within(&here, m, reach)?;
        let cut = if b.steps.iter().any(|s| s.cutter.is_some()) { on_cutter_within(&b, m, reach)? } else { vec![None; own.len()] };
        // The body's own skin goes first: a cutter may end level with it.
        Ok(own.iter().zip(cut).map(|(own, c)| (*own, c.filter(|_| own.is_none()))).collect())
    };
    let mut all = under(SAME_FT)?;
    let reach = reach_in(d, c, part, &b);
    if reach > SAME_FT {
        all = all.into_iter().zip(under(reach)?).map(|(x, far)| if x == (None, None) { far } else { x }).collect();
    }
    let (own, cut) = (|| all.iter().map(|x| x.0), || all.iter().map(|x| x.1));
    Ok(Some(BodyFaces { area: own().map(|a| a.unwrap_or(0)).collect(), cut: cut().map(|c| c.map_or(0, |c| c.step)).collect(), cut_area: cut().map(|c| c.map_or(0, |c| c.area)).collect() }))
}

/// A cut, a slice or plates that a body keeps, for the list under its card.
#[derive(Clone, PartialEq, Debug)]
pub struct CutRow {
    pub step: u32,
    /// 'cutPart', 'slicePart' or 'addPlates'.
    pub op: String,
    /// A cut's or a slice's.
    pub mode: Option<String>,
    /// Whether it has a cutter that can be opened.
    pub open: bool,
    /// Whether it fits the body or form as it is now. One that doesn't isn't made, and is as soon as it does.
    pub fits: bool,
}

/// What was done to a body or form, in order. None of it for a part without a drawing.
pub fn cuts_of(d: &Arc<Design>, c: &Arc<Companion>, part: PartId) -> Result<Vec<CutRow>, SohError> {
    if let Some(Drawing::Form(f)) = drawing_of(c, part).map(|x| x.here()) {
        if f.steps.is_empty() {
            return Ok(vec![]);
        }
        let made = steps_made(d, c, part, &f);
        let row = |(i, s): (usize, &crate::companion::drawings::FormStep)| {
            let (op, args) = unwrapped_op(&s.op, &s.args);
            let mode = args.get(2).and_then(|o| if let Value::Obj(m) = o { m.get("mode") } else { None });
            let mode = if let Some(Value::Str(m)) = mode { Some(m.clone()) } else { None };
            CutRow { step: (i + 1) as u32, op: op.to_owned(), mode, open: op == CUT, fits: made.get(i) != Some(&false) }
        };
        return Ok(f.steps.iter().enumerate().map(row).collect());
    }
    let own = drawing_of(c, part).and_then(|x| x.body());
    let of_room = own.is_none();
    let Some(b) = own.or_else(|| room_net(c, part)).filter(|b| !b.steps.is_empty()) else { return Ok(vec![]) };
    let fits: Arc<[bool]> = if of_room {
        super::in_room::skin_in_room(&b)?.fits.into()
    } else {
        let Some(fits) = state_of(d, c, part, &b).filter(|x| x.state == FormState::Drawn).map(|x| x.fits) else { return Ok(vec![]) };
        fits
    };
    let row = |(s, fits): (&BodyStep, &bool)| {
        let (op, args) = unwrapped(s);
        let mode = args.get(2).and_then(|o| if let Value::Obj(m) = o { m.get("mode") } else { None });
        let mode = if let Some(Value::Str(m)) = mode { Some(m.clone()) } else { None };
        CutRow { step: s.id, op: op.to_owned(), mode, open: s.cutter.is_some(), fits: *fits }
    };
    Ok(b.steps.iter().zip(fits.iter()).map(row).collect())
}

/// A body with one of its cutters changed or taken out, for `make::remade`. `shape` is in the frame of `b`.
pub fn cutter_set(b: &BodyDrawing, step: u32, shape: Option<BodyDrawing>) -> Result<Changed, SohError> {
    let Some(k) = b.steps.iter().position(|s| s.id == step) else { return Err(SohError::new(format!("it keeps no cut with the number {step}"))) };
    let mut to = b.clone();
    let Some(shape) = shape else {
        to.steps.remove(k);
        return Ok(Changed::plain(to, vec!["the cut is taken out".to_owned()]));
    };
    if b.steps[k].cutter.is_none() {
        return Err(SohError::new("that cut was made with plain faces, which can't be opened; take it out and cut with a body that keeps its edges"));
    }
    let here = placed(&shape)?;
    let shape = BodyDrawing { steps: vec![], ..unplaced(settled_whole(here)?.to, &shape)? };
    to.steps[k].cutter = Some(Arc::new(shape));
    Ok(Changed::plain(to, vec![]))
}

// ------------------------------------------------------------------ the walls after a change

/// Under this key a step that doesn't fit now keeps what the walls of its cut wore, by the cutter's areas: `{ area, attr: [byte, ...], uv: [[u, v] at three corners] }`.
const LOOKS: &str = "looks";

/// A step before a change and after it.
struct Pair {
    step: u32,
    was: Option<Placed>,
    now: Option<Placed>,
    /// The faces of a cutter without a net, where they were.
    solid: Option<Arc<Mesh>>,
    /// The way that it went as a whole.
    way: Mat4,
    fits: bool,
    /// What its walls wore when it last fitted.
    looks: HashMap<u32, Wore>,
}

/// What a wall on an area of a cutter wore: its attributes, and the texture at the area's corners (0, 0), (1, 0) and (0, 1).
#[derive(Clone, PartialEq, Debug)]
struct Wore {
    attr: Vec<u8>,
    uv: [Vec2; 3],
}

/// The cuts of a body through a change: where their walls went, and what these wear.
pub(super) struct Cuts {
    pairs: Vec<Pair>,
}

impl Cuts {
    /// `old`: the body before it, whose walls lie within `reach` of its cutters; `to`: after it, whose steps `played` has done.
    pub fn between(old: &BodyDrawing, to: &BodyDrawing, played: &PlayedOn, reach: f64) -> Result<Cuts, SohError> {
        let mut pairs = vec![];
        for (k, s) in played.steps.iter().enumerate() {
            let before = old.steps.iter().find(|x| x.id == s.id);
            let was = before.map(|x| placed_cutter(old, x, reach)).transpose()?.flatten();
            pairs.push(Pair {
                step: s.id,
                solid: if s.cutter.is_none() { before.map(|x| solid_of(x, &old.frame)).transpose()?.flatten() } else { None },
                was,
                now: placed_cutter(&BodyDrawing { frame: to.frame, ..BodyDrawing::empty() }, s, SAME_FT)?,
                way: played.ways[k],
                fits: played.fits[k],
                looks: looks_in(s),
            });
        }
        Ok(Cuts { pairs })
    }

    /// Asks with where the walls of the old cuts are and went, for what lies on them.
    pub fn with_went<T>(&self, ask: impl FnOnce(Vec<CutWent<'_>>) -> T) -> Result<T, SohError> {
        let same = Went::default();
        let mut nets = vec![];
        for p in &self.pairs {
            nets.push(p.was.as_ref().zip(p.now.as_ref()).map(|(a, b)| Ok::<_, SohError>((Net::of(&a.body)?, Net::of(&b.body)?))).transpose()?);
        }
        let ways: Vec<Option<Ways<'_>>> = nets.iter().map(|n| n.as_ref().map(|(a, b)| Ways::new(a, b, &same))).collect();
        let mut out: Vec<CutWent<'_>> = vec![];
        for (p, ways) in self.pairs.iter().zip(&ways) {
            if let Some(m) = &p.solid {
                out.push(CutWent { was: Lies::on(m), place: Box::new(move |_, q| Some(apply_point(&p.way, q))) });
            }
            let (Some(was), Some(now), Some(ways)) = (&p.was, &p.now, ways) else { continue };
            let sides = std::iter::once(None).chain(was.across.zip(now.across).map(Some));
            for side in sides {
                let place = move |_: &On, q: &Vec3| {
                    // On the side where the cutter is, and back.
                    let here = side.map_or(*q, |(m, _)| apply_point(&m, q));
                    let (area, uv) = uv_at(&was.skin, &was.lies.near(&here, None, 2.0 * was.reach)?);
                    // One that a ring parted has new areas on the very same places.
                    let to = ways.place(area, uv).or_else(|| now.lies.near(&here, None, SAME_FT).map(|_| here))?;
                    // Off the rounding: where the cutter only went as a whole, so did its wall.
                    let whole = apply_point(&p.way, &here);
                    let to = if distance(&to, &whole) < 1e-6 { whole } else { to };
                    Some(side.map_or(to, |(_, m)| apply_point(&m, &to)))
                };
                let faces = match side {
                    None => Lies::on(&was.skin.faces),
                    Some((here, _)) => match transform_faces(&was.skin.faces, &here) {
                        Ok(m) => Lies::on(&m),
                        Err(_) => continue,
                    },
                };
                out.push(CutWent { was: faces, place: Box::new(place) });
            }
        }
        Ok(ask(out))
    }

    /// `cut`, the faces of part `part` with its cuts just made again, with the walls in what they wore in `whole`, before the change.
    pub fn dressed(&self, cut: &Arc<Mesh>, whole: &Mesh, d: &Design, c: &Companion, part: PartId) -> Result<Arc<Mesh>, SohError> {
        let mut out = cut.clone();
        for p in self.pairs.iter().filter(|p| p.fits) {
            let Some(now) = &p.now else { continue };
            // A cut that wasn't there has the body's look, which cutPart gave it.
            let was = p.was.as_ref().unwrap_or(now);
            let tiled: HashSet<u32> = tiled_faces(d, c, &[part], false).into_iter().flat_map(|x| x.1).collect();
            // What a wall of a cut has that nobody painted: the body's own look.
            let new = like(d, whole, &was.skin.faces);
            let worn = Worn::of(whole, &was.skin, &was.lies, was.reach, tiled.clone(), (new.faces() > 0).then(|| new.attr(0)));
            // The walls on the other side of the middle by themselves: the texture there may be laid otherwise.
            let far = match &was.across {
                Some(m) => {
                    let faces = transform_faces(&was.skin.faces, m)?;
                    Some(Worn::of(whole, &was.skin, &Lies::on(&faces), was.reach, tiled, None))
                }
                None => None,
            };
            let (a, b, same) = (Net::of(&was.body)?, Net::of(&now.body)?, Went::default());
            let ways = Ways::new(&a, &b, &same);
            let m = out.clone();
            let look = |f: u32, mirrored: bool, area: u32| -> Option<Look> {
                let worn = if mirrored { far.as_ref()? } else { &worn };
                let corners: Vec<Vec3> = m.shape.pos.view().iter_of(m.corners(f)).copied().collect();
                let old = |p: &Vec3, of: Option<u32>| {
                    let (old, uv) = ways.back(area, now.numbers(area, p, mirrored)?, of)?;
                    let at = ways.old_place(old, uv)?;
                    Some((old, if let Some(m) = was.across.filter(|_| mirrored) { apply_point(&m, &at) } else { at }))
                };
                let Some((from, middle)) = old(&middle_of(&m, f)?.0, None) else {
                    // An area that wasn't there, as a ring in the cutter makes: what the wall wore at this very place.
                    let (p, n) = middle_of(&m, f)?;
                    let (on, _) = was.on(&p, Some(&n))?;
                    return Some(Look::Worn { tri: worn.nearest(was.skin.of[on.face as usize].area, &p)?, was: corners });
                };
                let tri = worn.nearest(from, &middle)?;
                Some(Look::Worn { tri, was: corners.iter().map(|p| old(p, Some(from)).map(|x| x.1)).collect::<Option<_>>()? })
            };
            let mut looks = vec![Look::Own; m.faces() as usize];
            let mut kept: Vec<(u32, u32, bool)> = vec![];
            for f in 0..m.faces() {
                let Some((on, mirrored)) = now.under(&m, f) else { continue };
                let area = now.skin.of[on.face as usize].area;
                match look(f, mirrored, area) {
                    Some(l) => looks[f as usize] = l,
                    None if p.looks.contains_key(&area) => kept.push((f, area, mirrored)),
                    None => {}
                }
            }
            if looks.iter().any(|l| !matches!(l, Look::Own)) {
                out = dressed(&m, &worn, &looks, &|_| false);
            }
            if !kept.is_empty() {
                out = with_kept(&out, now, &p.looks, &kept);
            }
        }
        Ok(out)
    }

    /// The steps as the body keeps them, each that no longer fits with what its walls wore in `whole`.
    pub fn kept_looks(&self, steps: Vec<BodyStep>, fits: &[bool], whole: &Mesh) -> Result<Vec<BodyStep>, SohError> {
        let mut out = steps;
        for (s, fits) in out.iter_mut().zip(fits) {
            let Some(p) = self.pairs.iter().find(|p| p.step == s.id) else { continue };
            if *fits {
                if !p.looks.is_empty() {
                    s.extra = without(&s.extra, LOOKS);
                }
                continue;
            }
            let Some(was) = p.was.as_ref().filter(|_| p.looks.is_empty()) else { continue };
            let looks = looks_on(was, whole);
            if !looks.is_empty() {
                let mut m = s.extra.as_ref().map_or_else(Map::new, |m| (**m).clone());
                m.insert(LOOKS.to_owned(), looks_value(&looks));
                s.extra = Some(Arc::new(m));
            }
        }
        Ok(out)
    }
}

/// The faces of a cutter without a net, in the ship.
fn solid_of(s: &BodyStep, frame: &Mat4) -> Result<Option<Arc<Mesh>>, SohError> {
    let (op, args) = unwrapped(s);
    if op != "cutPart" {
        return Ok(None);
    }
    let Some(faces) = args.get(1).map(|v| cutter_faces(v, &mut Budget::default())).transpose()?.flatten() else { return Ok(None) };
    transform_faces(&faces, frame).map(Some)
}

fn looks_on(was: &Placed, whole: &Mesh) -> Vec<(u32, Wore)> {
    let worn = Worn::of(whole, &was.skin, &was.lies, was.reach, HashSet::new(), None);
    let Ok(net) = Net::of(&was.body) else { return vec![] };
    let one = |area: u32| -> Option<(u32, Wore)> {
        let own = Surface::of(&net, area).ok()?;
        let middle = mean2(numbers_of(&net, area).iter().map(|x| x.1));
        let (attr, lie) = worn.reading(worn.nearest(area, &own.spot(middle).at)?)?;
        let corners = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].map(|uv| Some(lie(&own.spot(uv).at)).filter(|uv| uv.iter().all(|x| x.is_finite())));
        Some((area, Wore { attr, uv: [corners[0]?, corners[1]?, corners[2]?] }))
    };
    was.body.areas.iter().filter_map(|a| one(a.id)).collect()
}

fn looks_value(looks: &[(u32, Wore)]) -> Value {
    let one = |(area, w): &(u32, Wore)| {
        let attr = Value::List(w.attr.iter().map(|b| Value::Num(f64::from(*b))).collect());
        object([("area", Value::Num(f64::from(*area))), ("attr", attr), ("uv", Value::List(w.uv.iter().map(|p| nums(p)).collect()))])
    };
    Value::List(looks.iter().map(one).collect())
}

/// The looks that a step keeps. What isn't as this version writes it is passed over: the wall is then as a new cut's.
fn looks_in(s: &BodyStep) -> HashMap<u32, Wore> {
    let list = |v: Option<&Value>| if let Some(Value::List(l)) = v { l.clone() } else { vec![] };
    let num = |v: &Value| if let Value::Num(x) = v { Some(*x) } else { None };
    let one = |v: &Value| -> Option<(u32, Wore)> {
        let Value::Obj(m) = v else { return None };
        let attr: Vec<u8> = list(m.get("attr")).iter().map(|v| num(v).filter(|x| (0.0..256.0).contains(x)).map(|x| x as u8)).collect::<Option<_>>()?;
        let uv: Vec<Vec2> = list(m.get("uv")).iter().map(|p| if let Value::List(l) = p { l.iter().map(num).collect::<Option<Vec<f64>>>()?.try_into().ok() } else { None }).collect::<Option<_>>()?;
        decode_face_attr(&attr).ok()?;
        Some((num(m.get("area")?)? as u32, Wore { attr, uv: uv.try_into().ok()? }))
    };
    s.extra.as_ref().map_or_else(HashMap::new, |m| list(m.get(LOOKS)).iter().filter_map(one).collect())
}

/// The companion with the looks that bodies and forms keep for cuts that don't fit now on the slots that their pictures went to; None for a picture that is on no slot of its
/// own any more, whose walls come back as a new cut's. Whoever moves pictures between slots asks it (texture/slots.rs).
pub(crate) fn looks_on_slots(c: &Arc<Companion>, to: impl Fn(u8) -> Option<u8>) -> Result<Arc<Companion>, SohError> {
    let Some(all) = &c.drawings else { return Ok(c.clone()) };
    let mut out = c.clone();
    for (id, x) in all.parts.iter() {
        let b = match &**x {
            Drawing::Body(b) => b,
            Drawing::Form(f) => {
                if f.steps.iter().any(|s| not_made(&s.extra).is_some()) {
                    let steps = f.steps.iter().map(|s| FormStep { extra: walls_on_slots(&s.extra, &to), ..s.clone() }).collect();
                    out = with_drawing(&out, *id, Some(Drawing::Form(FormDrawing { steps, ..f.clone() })))?;
                }
                continue;
            }
        };
        if !b.steps.iter().any(|s| not_made(&s.extra).is_some() || s.extra.as_ref().is_some_and(|m| m.get(LOOKS).is_some())) {
            continue;
        }
        let mut b = b.clone();
        for s in &mut b.steps {
            s.extra = walls_on_slots(&s.extra, &to);
            let was = looks_in(s);
            if was.is_empty() {
                continue;
            }
            let on = |w: Wore| -> Option<Wore> {
                let a = decode_face_attr(&w.attr).ok()?;
                let slot = masked_tex_index(a.tex_index);
                let there = to(slot)?;
                Some(if there == slot { w } else { Wore { attr: encode_face_attr(&FaceAttr { tex_index: Some(there), ..a }), ..w } })
            };
            let mut now: Vec<(u32, Wore)> = was.into_iter().filter_map(|(area, w)| Some((area, on(w)?))).collect();
            now.sort_by_key(|x| x.0);
            s.extra = without(&s.extra, LOOKS);
            if !now.is_empty() {
                let mut m = s.extra.as_ref().map_or_else(Map::new, |m| (**m).clone());
                m.insert(LOOKS.to_owned(), looks_value(&now));
                s.extra = Some(Arc::new(m));
            }
        }
        out = with_drawing(&out, *id, Some(Drawing::Body(b)))?;
    }
    Ok(out)
}

pub(crate) fn without(extra: &Extra, key: &str) -> Extra {
    let mut out = Map::new();
    extra.iter().flat_map(|m| m.iter()).filter(|(k, _)| *k != key).for_each(|(k, v)| drop(out.insert_key(k.clone(), v.clone())));
    (!out.is_empty()).then(|| Arc::new(out))
}

/// `m` with some walls of a cut in the looks that its step kept: each its face, its area, and whether it is on the other side of the middle.
fn with_kept(m: &Arc<Mesh>, now: &Placed, looks: &HashMap<u32, Wore>, walls: &[(u32, u32, bool)]) -> Arc<Mesh> {
    let mut uvs: Vec<(u32, Vec2)> = vec![];
    let mut attrs: Vec<(u32, &[u8])> = vec![];
    for (f, area, mirrored) in walls {
        let Some(w) = looks.get(area) else { continue };
        let at = m.corners(*f).map(|c| now.numbers(*area, m.shape.pos.view().at(c), *mirrored).map(|[u, v]| {
            let [o, a, b] = w.uv;
            (c, std::array::from_fn(|k| fround(o[k] + u * (a[k] - o[k]) + v * (b[k] - o[k]))))
        }));
        if let Some(l) = at.collect::<Option<Vec<_>>>() {
            uvs.extend(l);
            attrs.push((*f, &w.attr));
        }
    }
    let mut c = Columns::of(m);
    c.uv = m.uv.set(uvs);
    c.set_attrs(attrs);
    c.finish(Some(m))
}

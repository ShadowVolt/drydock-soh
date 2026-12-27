// SPDX-License-Identifier: MIT
//! Forms changed in place: what lies on them goes along, paint stays with its faces, a window is cut again, the other side of the ship follows, and what
//! counts as shaped by hand (build/hull/forms.rs, form_ways.rs, both_sides.rs).

use super::super::forms::{end_link_for_hole, form_faces, form_state, FormState};
use super::super::kernel::{check_closed_solid, closest_on_tri, signed_volume};
use super::rings::{drawn, Section};
use crate::api::hand_edits::hand_edits;
use crate::build::fresh_look::{is_plain, HULL_SLOT};
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::build::paste::{clip_of, PasteParts};
use crate::build::shapes::faces_from_polygons;
use crate::companion::drawings::{drawing_of, write_drawing, Drawing, FormDrawing, FormEnds, FormSection};
use crate::companion::game_textures::GameImages;
use crate::companion::{Axis, Text};
use crate::format::build::box_faces;
use crate::format::container::FileVersion;
use crate::format::design::{load_soh, save_soh};
use crate::format::errors::SohError;
use crate::format::geometry::{decode_face_attr, FaceAttr};
use crate::format::parts::PartId;
use crate::format::view::{object, text};
use crate::geometry::rasterise::{part_faces, tri_normal};
use crate::given::TypeOrName;
use crate::interior::proof::{after, edits_of, empty_ship};
use crate::interior::work::Work;
use crate::mesh::Mesh;
use crate::model::change::Who;
use crate::model::commands::add_part;
use crate::model::document::DesignDocument;
use crate::model::edit::{read_list, run_list, Budget, Command, Cx, Done, Edit, State};
use crate::model::mat4::identity;
use crate::vec3::{distance, Vec3};
use crate::wire::Value;
use std::sync::Arc;

pub(super) fn call(op: &str, args: Vec<Value>) -> Value {
    object([("op", text(op)), ("args", Value::List(args))])
}
pub(super) fn n(x: impl Into<f64>) -> Value {
    Value::Num(x.into())
}
pub(super) fn shape(f: &FormDrawing) -> Value {
    write_drawing(&Drawing::Form(f.clone()))
}

/// The state after some edits as the page sends them: linked copies and live symmetry followed.
pub(super) fn sent(s: &State, edits: Vec<Value>) -> Result<Done, SohError> {
    let c = s.companion();
    let edits = hand_edits(edits, &c.symmetry, &c.links)?;
    run_list(&read_list(edits, &mut Budget::default())?, s, &mut Cx::default())
}
#[track_caller]
pub(super) fn then(s: &State, op: &str, args: Vec<Value>) -> State {
    sent(s, vec![call(op, args)]).unwrap_or_else(|e| panic!("{op}: {}", e.message)).state
}

/// An empty ship with one form, and its number.
#[track_caller]
pub(super) fn ship(f: &FormDrawing) -> (State, PartId) {
    let s = then(&empty_ship().unwrap(), "addForm", vec![shape(f)]);
    let id = s.design().parts.iter().last().unwrap().id;
    (s, id)
}

pub(super) fn mesh(s: &State, id: PartId) -> Arc<Mesh> {
    part_faces(s.design().parts.held(id).unwrap_or_else(|| panic!("no part {id}"))).unwrap().clone()
}
pub(super) fn state(s: &State, id: PartId) -> Option<FormState> {
    form_state(s.design(), s.companion(), id).unwrap()
}
pub(super) fn form(s: &State, id: PartId) -> FormDrawing {
    drawing_of(s.companion(), id).unwrap().form().unwrap()
}

/// The ship with a Mesh part of flat faces more.
pub(super) fn with_faces(s: &State, faces: &[Vec<Vec3>]) -> (State, PartId) {
    let faces = faces_from_polygons(faces, None).unwrap();
    let part = new_part(s.design(), &TypeOrName::Name("Mesh".into()), &PartGeometry::Faces { faces }, None, &NewPartOptions::default()).unwrap();
    let (design, told) = add_part(s.design(), &part).unwrap();
    (State::new(design, s.companion().clone()), told.ids.unwrap().added[0])
}

const LOW: [[f64; 3]; 2] = [[8.0, 0.0, 0.0], [8.0, 10.0, 0.0]];
/// A hull 16 ft wide and 10 high, with sections at 0, 20 and 40.
pub(super) fn body() -> FormDrawing {
    drawn(Axis::Y, true, &[(0.0, &LOW), (20.0, &LOW), (40.0, &LOW)])
}

/// A half drawn whole, the other half's corners with the ids their images had, as the page does it.
pub(super) fn whole_of_half(f: &FormDrawing) -> FormDrawing {
    let mut f = FormDrawing { half: false, ..f.clone() };
    f.corners.extend(f.corners.clone().iter().rev().map(|id| Text::from(format!("-{id}"))));
    for s in &mut f.sections {
        s.places.extend(s.places.clone().iter().rev().map(|p| [-p[0], p[1], p[2]]));
        s.radii.extend(s.radii.clone().iter().rev());
    }
    f
}

/// The same with the corner at the roof's edge changed in every section.
fn with_roof(f: &FormDrawing, change: impl Fn(&mut Vec3, &mut f64)) -> FormDrawing {
    let mut f = f.clone();
    f.sections.iter_mut().for_each(|s| change(&mut s.places[1], &mut s.radii[1]));
    f
}

/// Three meters.
const RISE: f64 = 9.84;

#[test]
fn a_roof_raised_by_three_meters_takes_its_panel_lines_along() {
    let (s, id) = ship(&body());
    // A strip a hair over the roof across the second section, and one beside it on the starboard side.
    let (s, roof) = with_faces(&s, &[vec![[1.0, 15.0, 10.02], [3.0, 15.0, 10.02], [3.0, 25.0, 10.02], [1.0, 25.0, 10.02]]]);
    let (s, side) = with_faces(&s, &[vec![[8.02, 5.0, 5.0], [8.02, 9.0, 5.0], [8.02, 9.0, 6.0], [8.02, 5.0, 6.0]]]);
    let raised = with_roof(&form(&s, id), |p, _| p[2] += RISE);
    let now = then(&s, "setForm", vec![n(id.0), shape(&raised)]);
    let went = |id: PartId| -> Vec<Vec3> { mesh(&now, id).shape.pos.view().iter().copied().collect() };
    assert!(went(roof).iter().all(|p| (p[2] - 10.02 - RISE).abs() < 1e-6), "{:?}", went(roof));
    // On the side it keeps its share of the height.
    let taller = (10.0 + RISE) / 10.0;
    assert!(went(side).iter().all(|p| (p[0] - 8.02).abs() < 1e-6 && ((p[2] - 5.0 * taller).abs() < 1e-6 || (p[2] - 6.0 * taller).abs() < 1e-6)), "{:?}", went(side));
    // The print is of the new faces.
    let bare = |f: FormDrawing| FormDrawing { print: Default::default(), ..f };
    assert_eq!((state(&now, id), bare(form(&now, id))), (Some(FormState::Drawn), bare(raised)));
    check_closed_solid("the hull", &mesh(&now, id), "it").unwrap();
    // The same drawing again changes nothing.
    let same = then(&now, "setForm", vec![n(id.0), shape(&form(&now, id))]);
    assert!(Arc::ptr_eq(same.design(), now.design()) && Arc::ptr_eq(same.companion(), now.companion()));
}

/// The faces of a part that have a glow, each by its middle and the way it looks.
pub(super) fn lit(s: &State, id: PartId) -> Vec<(Vec3, Vec3)> {
    let m = mesh(s, id);
    let glows = |f: &u32| decode_face_attr(m.attr(*f)).unwrap().self_illumination.is_some();
    (0..m.faces()).filter(glows).map(|f| (middle(&m, f), tri_normal(&m.shape.pos.view().tri(m.tris(f).start).map(|p| *p)))).collect()
}
fn middle(m: &Mesh, f: u32) -> Vec3 {
    let l: Vec<Vec3> = m.shape.pos.view().iter_of(m.corners(f)).copied().collect();
    std::array::from_fn(|k| (l.iter().map(|p| p[k]).fold(f64::MAX, f64::min) + l.iter().map(|p| p[k]).fold(f64::MIN, f64::max)) / 2.0)
}
/// The face whose middle is nearest to a place.
fn face_at(m: &Mesh, at: Vec3) -> u32 {
    (0..m.faces()).min_by(|a, b| distance(&middle(m, *a), &at).total_cmp(&distance(&middle(m, *b), &at))).unwrap()
}
fn glow(s: &State, id: PartId, at: Vec3) -> State {
    then(s, "setFaceAttributes", vec![n(id.0), Value::List(vec![n(face_at(&mesh(s, id), at))]), object([("selfIllumination", n(0.5))])])
}

#[test]
fn paint_stays_through_a_radius_a_section_more_and_one_less() {
    let (s, id) = ship(&body());
    // The roof between the first two sections glows.
    let s = glow(&s, id, [0.0, 10.0, 10.0]);
    assert_eq!(lit(&s, id).len(), 1);
    // Rounded, the roof keeps its glow, and the rounding has what the side below it has.
    let round = then(&s, "setForm", vec![n(id.0), shape(&with_roof(&form(&s, id), |_, r| *r = 2.0))]);
    assert_eq!(lit(&round, id), [([0.0, 10.0, 10.0], [0.0, 0.0, 1.0])]);
    // The other way: the side glows, and with it the rounding over it, on that half alone.
    let side = glow(&ship(&body()).0, id, [8.0, 10.0, 5.0]);
    let round_side = then(&side, "setForm", vec![n(id.0), shape(&with_roof(&form(&side, id), |_, r| *r = 2.0))]);
    let l = lit(&round_side, id);
    assert!(l.len() == 5 && l.iter().all(|(at, _)| at[0] > 5.0 && at[1] == 10.0), "{l:?}");
    // And back: sharp again, as it was.
    let back = then(&round, "setForm", vec![n(id.0), shape(&body())]);
    assert_eq!(lit(&back, id), lit(&s, id));

    // A section more parts the face, and both halves keep the glow and the texture where it was.
    let mut more = form(&s, id);
    let between = FormSection { id: Text::from("s9"), at: 5.0, places: more.sections[0].places.iter().map(|p| [p[0], 5.0, p[2]]).collect(), ..more.sections[0].clone() };
    more.sections.insert(1, between);
    let parted = then(&s, "setForm", vec![n(id.0), shape(&more)]);
    assert_eq!(lit(&parted, id).iter().map(|x| x.0).collect::<Vec<_>>(), [[0.0, 2.5, 10.0], [0.0, 12.5, 10.0]]);
    let uv = |s: &State, face: Vec3, at: Vec3| {
        let m = mesh(s, id);
        let c = m.corners(face_at(&m, face)).find(|c| distance(m.shape.pos.view().at(*c), &at) < 1e-9).unwrap();
        m.uv.at(c)
    };
    let (a, b, c) = (uv(&s, [0.0, 10.0, 10.0], [8.0, 0.0, 10.0]), uv(&s, [0.0, 10.0, 10.0], [8.0, 20.0, 10.0]), uv(&parted, [0.0, 2.5, 10.0], [8.0, 5.0, 10.0]));
    assert!((0..2).all(|k| (c[k] - (a[k] + (b[k] - a[k]) / 4.0)).abs() < 1e-5), "{a:?} {b:?} {c:?}");
    let other = uv(&parted, [0.0, 12.5, 10.0], [8.0, 5.0, 10.0]);
    assert!((0..2).all(|k| (other[k] - c[k]).abs() < 1e-5), "{other:?} {c:?}");

    // One less: the larger of the two neighbors has the whole.
    let less = |at: f64| {
        let mut f = form(&parted, id);
        f.sections.retain(|s| s.at != at);
        lit(&then(&parted, "setForm", vec![n(id.0), shape(&f)]), id).iter().map(|x| x.0).collect::<Vec<_>>()
    };
    assert_eq!(less(5.0), [[0.0, 10.0, 10.0]]);
    // 15 ft that glow and 20 that don't.
    assert_eq!(less(20.0), [[0.0, 2.5, 10.0]]);
}

/// How many faces of a part are Plain, how many are on the hull material, and how many there are.
fn plain_of(s: &State, id: PartId) -> [usize; 3] {
    let m = mesh(s, id);
    let count = |is: &dyn Fn(&FaceAttr) -> bool| (0..m.faces()).filter(|f| is(&decode_face_attr(m.attr(*f)).unwrap())).count();
    [count(&is_plain), count(&|a| a.tex_index == Some(HULL_SLOT)), m.faces() as usize]
}
#[track_caller]
fn all_are_plain(s: &State, what: &str) {
    for p in s.design().parts.iter() {
        let [plain, _, all] = plain_of(s, p.id);
        assert_eq!(plain, all, "{what}: part {}", p.id);
    }
}
/// An empty ship with one form that is Plain, and its number.
fn plain_ship(f: &FormDrawing, more: &[(&'static str, Value)]) -> (State, PartId) {
    let opts = [("flatColor", Value::Bool(true))].into_iter().chain(more.iter().cloned());
    let s = then(&empty_ship().unwrap(), "addForm", vec![shape(f), object(opts)]);
    let id = s.design().parts.iter().next().unwrap().id;
    (s, id)
}

#[test]
fn a_form_begun_plain_stays_so_and_one_that_was_not_is_on_the_hull_material() {
    // Default Hull form starts plain (flat color) so it consumes no hull material slot unless opted in.
    let (s, id) = ship(&body());
    let [plain, hull, all] = plain_of(&s, id);
    assert_eq!((plain, hull), (all, 0));

    // Explicit flatColor: false opts into the hull material slot.
    let s_hull = then(&empty_ship().unwrap(), "addForm", vec![shape(&body()), object([("flatColor", Value::Bool(false))])]);
    let id_hull = s_hull.design().parts.iter().next().unwrap().id;
    let [plain, hull, all] = plain_of(&s_hull, id_hull);
    assert_eq!((plain, hull), (0, all));

    let (s, id) = plain_ship(&body(), &[]);
    all_are_plain(&s, "new");
    let set = |s: &State, what: &str, change: &dyn Fn(&mut FormDrawing)| {
        let mut f = form(s, id);
        change(&mut f);
        let now = then(s, "setForm", vec![n(id.0), shape(&f)]);
        assert!(!Arc::ptr_eq(now.design(), s.design()), "{what} changed nothing");
        all_are_plain(&now, what);
        now
    };
    let more = set(&s, "a section more", &|f| {
        let between = FormSection { id: Text::from("s9"), at: 5.0, places: f.sections[0].places.iter().map(|p| [p[0] + 2.0, 5.0, p[2]]).collect(), ..f.sections[0].clone() };
        f.sections.insert(1, between);
    });
    set(&more, "a section less", &|f| drop(f.sections.remove(2)));
    set(&more, "a section moved", &|f| {
        f.sections[1].at = 9.0;
        f.sections[1].places.iter_mut().for_each(|p| p[1] = 9.0);
    });
    let smooth = set(&more, "smooth", &|f| f.smooth = true);
    let corner = set(&smooth, "a corner more", &|f| {
        f.corners.insert(1, Text::from("c9"));
        for x in &mut f.sections {
            x.places.insert(1, [x.places[0][0] + 3.0, x.at, 5.0]);
            x.radii.insert(1, 0.0);
        }
    });
    let round = set(&corner, "a radius", &|f| f.sections.iter_mut().for_each(|x| x.radii[1] = 1.0));
    set(&round, "a corner less", &|f| {
        f.corners.remove(1);
        for x in &mut f.sections {
            x.places.remove(1);
            x.radii.remove(1);
        }
    });
    let open = set(&round, "open", &|f| f.ends = FormEnds::None);
    set(&open, "closed again", &|f| f.ends = FormEnds::Both);

    // On the other side of the ship, asked for later or at once.
    let both = on_both(&plain_ship(&nacelle(), &[]).0, id, true);
    let at_once = plain_ship(&nacelle(), &[("bothSides", Value::Bool(true))]).0;
    for s in [both, at_once] {
        assert_eq!(s.design().parts.iter().count(), 2);
        all_are_plain(&s, "both sides");
        set(&s, "one of two changed", &|f| f.sections[1].places[2][2] = 5.0);
    }
}

#[test]
fn a_texture_put_on_a_plain_form_stays_on_its_face_and_what_comes_new_is_plain() {
    let (s, id) = plain_ship(&FormDrawing { ends: FormEnds::Start, ..body() }, &[]);
    let roof = [0.0, 10.0, 10.0];
    let s = then(&s, "setFaceAttributes", vec![n(id.0), Value::List(vec![n(face_at(&mesh(&s, id), roof))]), object([("texIndex", n(7))])]);
    let now = then(&s, "setForm", vec![n(id.0), shape(&FormDrawing { ends: FormEnds::Both, ..with_roof(&form(&s, id), |p, _| p[2] = 12.0) })]);
    let m = mesh(&now, id);
    let on = |at: Vec3| decode_face_attr(m.attr(face_at(&m, at))).unwrap();
    let textured = on([0.0, 10.0, 12.0]);
    assert_eq!((textured.tex_index, textured.paint.is_none()), (Some(7), true));
    // The end that is closed now has no face to take its look from.
    assert!(is_plain(&on([0.0, 40.0, 6.0])));
    let [plain, _, all] = plain_of(&now, id);
    assert_eq!(plain, all - 1);
}

#[test]
fn a_half_drawn_whole_and_back_keeps_each_side_its_paint() {
    let (s, id) = ship(&body());
    let s = glow(&s, id, [-8.0, 10.0, 5.0]);
    let port = lit(&s, id);
    assert!(port.len() == 1 && port[0].0[0] == -8.0, "{port:?}");
    // One half is moved alone, and the paint is where it was; then it is a half again.
    let mut f = whole_of_half(&form(&s, id));
    let whole = then(&s, "setForm", vec![n(id.0), shape(&f)]);
    assert_eq!((lit(&whole, id), state(&whole, id)), (port.clone(), Some(FormState::Drawn)));
    f.sections.iter_mut().for_each(|s| s.places[1][0] = 6.0);
    assert_eq!(lit(&then(&whole, "setForm", vec![n(id.0), shape(&f)]), id), port);
    let half = then(&whole, "setForm", vec![n(id.0), shape(&body())]);
    assert_eq!((lit(&half, id), form(&half, id).half), (port.clone(), true));
    // Kept symmetric about the ship's middle with the port side kept, it is a half with the same ids, and the paint stays on its side.
    let plane = object([("axis", text("x")), ("at", n(0.0)), ("keep", text("negative"))]);
    let kept = then(&whole, "setLiveSymmetry", vec![n(id.0), plane]);
    f.sections.iter_mut().for_each(|s| s.places[2][0] = -7.0);
    let now = then(&kept, "setForm", vec![n(id.0), shape(&f)]);
    let is = form(&now, id);
    assert_eq!((is.half, is.corners.iter().map(Text::to_string).collect::<Vec<_>>()), (true, vec!["c1".to_owned(), "c2".to_owned()]));
    assert!(is_mirror_of(&mesh(&now, id), &mesh(&now, id)) && mesh(&now, id).shape.pos.view().iter().any(|p| *p == [7.0, 0.0, 10.0]));
    let l = lit(&now, id);
    assert!(l.len() == 1 && l[0].0[0] < 0.0, "{l:?}");
}

#[test]
fn a_window_is_cut_again_where_its_room_has_it() {
    let hull = |top: f64| drawn(Axis::Y, true, &[(-20.0, &[[10.0, -6.0, 0.0], [10.0, top, 0.0]]), (20.0, &[[10.0, -6.0, 0.0], [10.0, top, 0.0]])]);
    let (s, id) = ship(&hull(20.0));
    let room = r#"[{"op":"makeRoom","args":[{"seen":{"kind":"pieces","pieces":[{"id":"p1","outline":[{"at":[-9.5,-8]},{"at":[6,-8]},{"at":[6,8]},{"at":[-9.5,8]}],"floor":{"z":0,"x":0,"y":0},"ceiling":{"z":10,"x":0,"y":0}}]},"frame":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]},{"name":"Cabin"}]}]"#;
    let s = after(&s, edits_of(room)).unwrap_or_else(|e| panic!("{}", e.message));
    let key = s.companion().rooms.as_ref().unwrap().rooms.iter().next().unwrap().0.to_string();
    let window = format!(
        r#"[{{"op":"addRoomLink","args":[{{"kind":"window","from":"{key}","to":"outside","at":[0,0,1,-9.75,1,0,0,0,0,1,0,3,0,0,0,1],"outline":[{{"at":[-1.5,0]}},{{"at":[1.5,0]}},{{"at":[1.5,3]}},{{"at":[-1.5,3]}}]}}]}}]"#
    );
    let s = after(&s, edits_of(&window)).unwrap_or_else(|e| panic!("{}", e.message));
    let holes = |s: &State| crate::geometry::voids::open_edges(&mesh(s, id)).len();
    assert!(holes(&s) > 0 && state(&s, id) == Some(FormState::Drawn));
    // Taller by three meters, and wider by a little: the window stays where the room is, in the new skin.
    let mut taller = hull(20.0 + RISE);
    taller.sections.iter_mut().flat_map(|s| &mut s.places).for_each(|p| p[0] = 10.2);
    let done = sent(&s, vec![call("setForm", vec![n(id.0), shape(&taller)])]).unwrap_or_else(|e| panic!("{}", e.message));
    let now = done.state;
    assert!(now.companion().rooms.as_ref().unwrap().links.values().all(|l| l.gap.is_none()), "{:?}", done.told.notes);
    assert_eq!((holes(&now), state(&now, id)), (holes(&s), Some(FormState::Drawn)));
    let m = mesh(&now, id);
    assert!(m.shape.pos.view().iter().any(|p| (p[0] + 10.2).abs() < 1e-6 && (p[2] - 3.0).abs() < 1e-3 && p[1].abs() < 2.0), "no hole at the window");
    // Closed, it is what its sections make: the volume of the whole.
    let whole = crate::interior::cuts::whole_of(&now, id).unwrap().unwrap();
    assert!((signed_volume(&whole) - 20.4 * (26.0 + RISE) * 40.0).abs() < 1e-3);
    // A linked copy would have the hole and no window.
    let e = sent(&s, vec![call("setForm", vec![n(id.0), shape(&form(&s, id)), object([("bothSides", Value::Bool(true))])])]).err().unwrap();
    assert!(e.message.contains("a door or a window"), "{}", e.message);
}

/// A pylon off to starboard.
pub(super) fn nacelle() -> FormDrawing {
    let ring: [[f64; 3]; 4] = [[12.0, 0.0, 0.0], [16.0, 0.0, 0.0], [16.0, 3.0, 0.0], [12.0, 3.0, 0.0]];
    let at: Section = (0.0, &ring);
    drawn(Axis::Y, false, &[at, (20.0, &ring)])
}
pub(super) fn is_mirror_of(a: &Mesh, b: &Mesh) -> bool {
    let has = |m: &Mesh, p: &Vec3| m.shape.pos.view().iter().any(|q| distance(&[-p[0], p[1], p[2]], q) < 1e-6);
    a.corners_len() == b.corners_len() && a.shape.pos.view().iter().all(|p| has(b, p)) && b.shape.pos.view().iter().all(|p| has(a, p))
}
fn on_both(s: &State, id: PartId, on: bool) -> State {
    then(s, "setForm", vec![n(id.0), shape(&form(s, id)), object([("bothSides", Value::Bool(on))])])
}

#[test]
fn both_sides_of_the_ship_change_together() {
    let (s, id) = ship(&nacelle());
    let s = on_both(&s, id, true);
    let port = s.design().parts.iter().map(|p| p.id).find(|x| *x != id).unwrap();
    assert!(is_mirror_of(&mesh(&s, id), &mesh(&s, port)));
    assert_eq!(s.companion().drawings.as_ref().unwrap().parts.len(), 1);
    // Whichever is changed, given as that one has it.
    for one in [id, port] {
        let mut f = form(&s, one);
        f.sections[1].places[2][2] = 5.0;
        let now = then(&s, "setForm", vec![n(one.0), shape(&f)]);
        assert!(is_mirror_of(&mesh(&now, id), &mesh(&now, port)) && mesh(&now, id).shape.pos.view().iter().any(|p| p[2] == 5.0));
        assert_eq!((state(&now, id), state(&now, port)), (Some(FormState::Drawn), Some(FormState::Drawn)));
        assert_eq!(now.companion().drawings.as_ref().unwrap().parts.len(), 1);
        for part in [id, port] {
            check_closed_solid("the pylon", &mesh(&now, part), "it").unwrap();
        }
    }
    // Again is nothing, and taken off there is one.
    assert!(Arc::ptr_eq(on_both(&s, id, true).design(), s.design()));
    let off = on_both(&s, id, false);
    assert!(off.design().parts.held(port).is_none() && off.companion().links.is_empty() && state(&off, id) == Some(FormState::Drawn));
}

/// The ship after a step of a document, with all that a document does after one.
pub(super) fn stepped(s: &State, step: Vec<Edit>) -> (State, Vec<String>) {
    let mut doc = DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap();
    let told = doc.apply(&Command::list(step, "A step").unwrap(), Who::USER, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).event;
    let now = State::new(doc.design().clone(), doc.companion().clone());
    // One undo takes all of it back.
    doc.undo();
    assert!(doc.design().rev == s.design().rev && Arc::ptr_eq(doc.companion(), s.companion()));
    (now, told.notes.clone())
}
/// A part of flat faces as an edit brings it, given by their corners.
fn flat_part(ty: &str, corners: &[Vec3]) -> Edit {
    let point = |p: &Vec3| Value::List(p.map(n).to_vec());
    let poly = Value::List(vec![Value::List((0..corners.len() as u32).map(n).collect())]);
    let mesh = object([("shape", text("mesh")), ("args", Value::List(vec![Value::List(corners.iter().map(point).collect()), poly]))]);
    let faces = object([("faces", object([("shapes", Value::List(vec![mesh]))]))]);
    read_list(vec![call("addPartOfType", vec![text(ty), faces])], &mut Budget::default()).unwrap().remove(0)
}
/// A paste of blocks on the roof of the nacelle, each by the x it reaches from and to, one part each.
fn paste_of(blocks: &[[f64; 2]]) -> Edit {
    let s = blocks.iter().fold(empty_ship().unwrap(), |s, [x0, x1]| {
        let part = new_part(s.design(), &TypeOrName::Name("Hull".into()), &PartGeometry::Faces { faces: box_faces(&[*x0, 9.0, 3.0], &[*x1, 11.0, 4.0]) }, None, &NewPartOptions::default()).unwrap();
        State::new(add_part(s.design(), &part).unwrap().0, s.companion().clone())
    });
    let ids: Vec<PartId> = s.design().parts.iter().map(|p| p.id).collect();
    Edit::internal(Arc::new(PasteParts { clip: clip_of(s.design(), &ids).unwrap(), matrix: identity(), game: GameImages::default(), sheets: None }))
}
fn added(before: &State, after: &State) -> Vec<PartId> {
    after.design().parts.iter().map(|p| p.id).filter(|id| before.design().parts.held(*id).is_none()).collect()
}
fn sided() -> State {
    let (s, id) = ship(&nacelle());
    on_both(&s, id, true)
}

#[test]
fn a_panel_line_that_comes_later_is_on_both_sides() {
    let s = sided();
    let line = [[13.0, 5.0, 3.02], [15.0, 5.0, 3.02], [15.0, 9.0, 3.02], [13.0, 9.0, 3.02]];
    let (now, notes) = stepped(&s, vec![flat_part("Mesh", &line)]);
    let [one, other] = added(&s, &now)[..] else { panic!("{:?}", added(&s, &now)) };
    assert!(is_mirror_of(&mesh(&now, one), &mesh(&now, other)));
    assert!(notes.iter().any(|x| x.contains("on both sides of the ship") && x.contains(&other.to_string())), "{notes:?}");
    // A part of its own: the form alone is linked.
    assert_eq!(now.companion().links.len(), 1);
    // Off the form it is on one side, and a form on one side has none to put it on.
    let beside = line.map(|[x, y, z]| [x + 20.0, y, z]);
    assert_eq!(added(&s, &stepped(&s, vec![flat_part("Mesh", &beside)]).0).len(), 1);
    let alone = ship(&nacelle()).0;
    assert_eq!(added(&alone, &stepped(&alone, vec![flat_part("Mesh", &line)]).0).len(), 1);
}

#[test]
fn lettering_that_comes_later_reads_right_on_the_other_side() {
    let s = sided();
    let (now, _) = stepped(&s, vec![flat_part("Decal", &[[13.0, 5.0, 3.02], [15.0, 5.0, 3.02], [15.0, 9.0, 3.02], [13.0, 9.0, 3.02]])]);
    let [one, other] = added(&s, &now)[..] else { panic!("{:?}", added(&s, &now)) };
    let (a, b) = (mesh(&now, one), mesh(&now, other));
    assert!(is_mirror_of(&a, &b));
    // A mirrored copy would have the U each corner has here; read the right way it runs the other way.
    for c in 0..a.corners_len() as u32 {
        let p = a.shape.pos.view().at(c);
        let there = (0..b.corners_len() as u32).find(|k| distance(b.shape.pos.view().at(*k), &[-p[0], p[1], p[2]]) < 1e-6).unwrap();
        let (is, was) = (b.uv.at(there), a.uv.at(c));
        assert!((is[0] + was[0]).abs() < 1e-5 && (is[1] - was[1]).abs() < 1e-5, "{was:?} {is:?}");
    }
}

#[test]
fn a_pasted_block_goes_across_but_for_one_that_is_there_or_lies_across_the_middle() {
    let s = sided();
    let (now, _) = stepped(&s, vec![paste_of(&[[13.0, 15.0]])]);
    let [one, other] = added(&s, &now)[..] else { panic!("{:?}", added(&s, &now)) };
    assert!(is_mirror_of(&mesh(&now, one), &mesh(&now, other)));
    assert_eq!(now.companion().links.len(), 2);
    // Both in one paste are both, whichever comes first.
    for both in [[[13.0, 15.0], [-15.0, -13.0]], [[-15.0, -13.0], [13.0, 15.0]]] {
        assert_eq!(added(&s, &stepped(&s, vec![paste_of(&both)]).0).len(), 2);
    }
    // A bridge from one form to the other.
    assert_eq!(added(&s, &stepped(&s, vec![paste_of(&[[-13.0, 13.0]])]).0).len(), 1);
    // A linked copy that the step itself made is what the user asked for, and no more.
    let along = Value::List([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 5.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0].map(n).to_vec());
    let linked = read_list(vec![call("duplicateLinked", vec![n(one.0), along])], &mut Budget::default()).unwrap();
    assert_eq!(added(&now, &stepped(&now, linked).0).len(), 1);
}

#[test]
fn the_event_names_the_parts_made_for_the_other_side() {
    let s = sided();
    let mut doc = DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap();
    let paste = |blocks: &[[f64; 2]]| Command::list(vec![paste_of(blocks)], "Paste").unwrap();
    let made = doc.apply(&paste(&[[13.0, 15.0]]), Who::USER, &mut Cx::default()).unwrap();
    let ids = made.event.ids.clone().unwrap().added;
    assert_eq!((ids.len(), &made.event.across[..], &made.record().across[..]), (2, &ids[1..], &ids[1..]));
    // The step adjusted: both parts are changed ones now, and it is told of the same one.
    let again = doc.amend_last(&paste(&[[13.0, 14.0]]), Who::USER, &mut Cx::default()).unwrap().unwrap();
    assert_eq!((again.event.ids.clone().unwrap().changed, &again.event.across[..]), (ids.clone(), &ids[1..]));
    // Nothing was made for the other side where the step brought both.
    let both = doc.amend_last(&paste(&[[13.0, 15.0], [-15.0, -13.0]]), Who::USER, &mut Cx::default()).unwrap().unwrap();
    assert!(both.event.across.is_empty());
}

#[test]
fn an_opening_ends_the_link_and_each_keeps_its_sections() {
    let (s, id) = ship(&nacelle());
    let s = on_both(&s, id, true);
    let port = s.design().parts.iter().map(|p| p.id).find(|x| *x != id).unwrap();
    for one in [id, port] {
        let mut w = Work::begin(&s).unwrap();
        end_link_for_hole(&mut w, one).unwrap();
        let now = w.state();
        assert!(now.companion().links.is_empty());
        assert_eq!(now.companion().drawings.as_ref().unwrap().parts.keys().copied().collect::<Vec<_>>(), [id, port]);
        assert!(form(&now, id) == form(&s, id) && form(&now, port) == form(&s, port));
    }
}

#[test]
fn a_symmetric_part_is_drawn_as_a_half() {
    let ring = |x: f64| [[8.0, 0.0, 0.0], [x, 10.0, 0.0], [-8.0, 10.0, 0.0], [-8.0, 0.0, 0.0]];
    let f = |a: f64, b: f64| drawn(Axis::Y, false, &[(0.0, &ring(a)), (30.0, &ring(b))]);
    let (s, id) = ship(&f(8.0, 8.0));
    let plane = object([("axis", text("x")), ("at", n(0.0)), ("keep", text("positive"))]);
    let s = then(&s, "setLiveSymmetry", vec![n(id.0), plane]);
    // Changed on the side that is kept, the other one follows.
    let now = then(&s, "setForm", vec![n(id.0), shape(&f(6.0, 8.0))]);
    let is = form(&now, id);
    assert_eq!((is.half, is.corners.iter().map(Text::to_string).collect::<Vec<_>>()), (true, vec!["c1".to_owned(), "c2".to_owned()]));
    assert!(is_mirror_of(&mesh(&now, id), &mesh(&now, id)) && state(&now, id) == Some(FormState::Drawn));
    assert!(mesh(&now, id).shape.pos.view().iter().any(|p| *p == [-6.0, 0.0, 10.0]));
    // Over the plane it can't be done.
    let e = sent(&s, vec![call("setForm", vec![n(id.0), shape(&f(-1.0, 8.0))])]).err().unwrap();
    assert!(e.message.contains("kept symmetric") && e.message.ends_with("Nothing was changed."), "{}", e.message);
}

#[test]
fn edit_mode_shapes_by_hand_and_redraw_goes_back() {
    let (s, id) = ship(&body());
    let up = Value::List([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0].map(n).to_vec());
    let corner = object([("points", Value::List(vec![Value::List([8.0, 20.0, 10.0].map(n).to_vec())]))]);
    let by_hand = then(&s, "moveElements", vec![n(id.0), corner, up]);
    assert_eq!((state(&s, id), state(&by_hand, id)), (Some(FormState::Drawn), Some(FormState::ByHand)));
    // Its paint isn't its shape, and neither is what lies on it.
    let glows = glow(&s, id, [0.0, 10.0, 10.0]);
    let (plated, _) = with_faces(&glows, &[vec![[1.0, 5.0, 10.02], [3.0, 5.0, 10.02], [3.0, 9.0, 10.02], [1.0, 9.0, 10.02]]]);
    assert_eq!(state(&plated, id), Some(FormState::Drawn));
    let done = sent(&by_hand, vec![call("redraw", vec![n(id.0)])]).unwrap();
    assert!(done.told.notes.iter().any(|x| x.contains("shaped by hand")), "{:?}", done.told.notes);
    assert_eq!(state(&done.state, id), Some(FormState::Drawn));
    assert_eq!(mesh(&done.state, id).corners_len(), form_faces(&body()).unwrap().corners_len());
    // Of one that is as it was drawn it does nothing.
    assert!(Arc::ptr_eq(then(&s, "redraw", vec![n(id.0)]).design(), s.design()));
    let (none, plain) = with_faces(&s, &[vec![[0.0, 0.0, 30.0], [1.0, 0.0, 30.0], [1.0, 1.0, 30.0]]]);
    assert_eq!(state(&none, plain), None);
    assert!(sent(&none, vec![call("redraw", vec![n(plain.0)])]).is_err());
}

#[test]
fn a_loft_across_an_axis_keeps_its_sections_and_replace_goes_the_same_way() {
    let loft = |w: f64, l: f64, replace: Option<PartId>| {
        let section = |at: f64| object([("at", n(at)), ("profile", object([("ellipse", object([("width", n(w)), ("height", n(4.0)), ("segments", n(12.0))]))]))]);
        let spec = object([("axis", text("y")), ("sections", Value::List(vec![section(0.0), section(l)]))]);
        call("addSectionLoft", vec![spec, object([("replace", replace.map_or(Value::Undef, |id| n(id.0)))])])
    };
    let s = sent(&empty_ship().unwrap(), vec![loft(6.0, 20.0, None)]).unwrap_or_else(|e| panic!("{}", e.message)).state;
    let id = s.design().parts.iter().last().unwrap().id;
    let f = form(&s, id);
    assert_eq!((f.corners.len(), f.sections.len(), state(&s, id)), (12, 2, Some(FormState::Drawn)));
    // In place, with a linked copy that follows.
    let linked = on_both(&then(&s, "transformParts", vec![Value::List(vec![n(id.0)]), Value::List([1.0, 0.0, 0.0, 12.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0].map(n).to_vec())]), id, true);
    let port = linked.design().parts.iter().map(|p| p.id).find(|x| *x != id).unwrap();
    let now = sent(&linked, vec![loft(8.0, 30.0, Some(id))]).unwrap_or_else(|e| panic!("{}", e.message)).state;
    assert!(is_mirror_of(&mesh(&now, id), &mesh(&now, port)) && state(&now, port) == Some(FormState::Drawn));
    assert_eq!(form(&now, id).sections.iter().map(|s| (s.id.to_string(), s.at)).collect::<Vec<_>>(), [("s1".to_owned(), 0.0), ("s2".to_owned(), 30.0)]);
    // A part that wasn't drawn keeps them from then on.
    let (none, plain) = with_faces(&s, &[vec![[0.0, 0.0, 30.0], [1.0, 0.0, 30.0], [1.0, 1.0, 30.0]]]);
    let replaced = sent(&none, vec![loft(8.0, 30.0, Some(plain))]).unwrap_or_else(|e| panic!("{}", e.message)).state;
    assert_eq!(state(&replaced, plain), Some(FormState::Drawn));
}

/// Edits as a caller with JSON has them, the form's number in place of ID.
#[track_caller]
fn json(s: &State, id: PartId, edits: &str) -> State {
    sent(s, edits_of(&format!("[{}]", edits.replace("ID", &id.to_string())))).unwrap_or_else(|e| panic!("{edits}: {}", e.message)).state
}

#[test]
fn a_pocket_does_not_lock_a_form() {
    // How a cut parts the roof hangs on what the roof wears, how it is lit and which way its sides are parted; and a cutter is kept without its texture and normals. So the
    // form played again may have other triangles than the part, on the same surface.
    let round = with_roof(&body(), |_, r| *r = 2.0);
    let bent = with_roof(&body(), |p, _| p[2] += if p[1] == 20.0 { 3.0 } else { 0.0 });
    let looks = [
        "",
        r#"{"op":"smoothParts","args":[[ID],{"creaseDeg":60}]}"#,
        r#"{"op":"transformUV","args":[[{"part":ID}],{"scale":[1.7,0.6]}]}"#,
        r#"{"op":"setFaceAttributes","args":[ID,[0,1],{"selfIllumination":0.5}]}"#,
    ];
    // Across the section at 20, where the roof's two faces meet, and beside it.
    let cuts = [
        r#"{"op":"cutPart","args":[ID,{"shapes":[{"shape":"box","args":[[1,14,7],[4,26,16]]}]},{"mode":"pocket"}]}"#,
        r#"{"op":"cutPart","args":[ID,{"shapes":[{"shape":"box","args":[[1,4,7],[4,9,16]]}]},{"mode":"pocket"}]}"#,
        r#"{"op":"cutPart","args":[ID,{"shapes":[{"shape":"cylinder","args":[[0,20,7],2.5,9,24]}]},{"mode":"pocket","mergeFlat":true}]}"#,
    ];
    for (name, f) in [("plain", body()), ("round", round), ("bent", bent)] {
        for (look, cut) in looks.iter().flat_map(|l| cuts.iter().map(move |c| (l, c))) {
            let (s, id) = ship(&f);
            let s = if look.is_empty() { s } else { json(&s, id, look) };
            let s = json(&s, id, cut);
            assert_eq!(state(&s, id), Some(FormState::Drawn), "{name}: {look} {cut}");
            // Its sections still change, and the cut goes along.
            let now = then(&s, "setForm", vec![n(id.0), shape(&with_roof(&form(&s, id), |p, _| p[2] += 1.0))]);
            assert_eq!(state(&now, id), Some(FormState::Drawn), "raised, {name}: {look} {cut}");
            assert!(form(&now, id).steps.len() == 1 && check_closed_solid("the hull", &mesh(&now, id), "it").is_ok());
        }
    }
    // Cut with a part that has a texture of its own.
    let (s, id) = ship(&body());
    let (s, cutter) = {
        let next = after(&s, edits_of(r#"[{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"cylinder","args":[[2,20,7],2,9,20]}]}}]}]"#)).unwrap();
        let cutter = added(&s, &next)[0];
        (next, cutter)
    };
    let s = json(&s, id, &format!(r#"{{"op":"transformUV","args":[[{{"part":{cutter}}}],{{"scale":[3,3]}}]}},{{"op":"cutPart","args":[ID,{{"part":{cutter}}},{{"mode":"pocket","keepCutter":false}}]}}"#));
    assert_eq!(state(&s, id), Some(FormState::Drawn));
}

#[test]
fn a_form_is_shaped_by_hand_when_its_surface_is() {
    let (s, id) = ship(&body());
    let s = json(&s, id, r#"{"op":"cutPart","args":[ID,{"shapes":[{"shape":"box","args":[[1,4,7],[4,9,16]]}]},{"mode":"pocket"}]}"#);
    // A corner of the hull a tenth of a foot off, a face gone, and the pocket's floor pushed.
    let floor = face_at(&mesh(&s, id), [2.5, 6.5, 7.0]);
    for edit in [
        r#"{"op":"moveElements","args":[ID,{"points":[[8,20,10]]},[1,0,0,0,0,1,0,0,0,0,1,0.1,0,0,0,1]]}"#.to_owned(),
        format!(r#"{{"op":"deleteElements","args":[ID,{{"faces":[{floor}]}}]}}"#),
        format!(r#"{{"op":"pushPull","args":[ID,{{"faces":[{floor}]}},{{"distance":-0.5}}]}}"#),
    ] {
        assert_eq!(state(&json(&s, id, &edit), id), Some(FormState::ByHand), "{edit}");
    }
}

/// The ship's file written and read again, with the companion as it was: the joined faces, which the companion's text has, aren't put back.
fn loaded(s: &State) -> State {
    let file = save_soh(s.design(), FileVersion::Compressed).unwrap();
    State::new(load_soh(&file).unwrap(), s.companion().clone())
}

#[test]
fn a_form_read_without_its_joined_faces_is_not_shaped_by_hand() {
    // Halves with corners on the middle, so that each end has more than four.
    let pointed: [[f64; 3]; 4] = [[0.0, 0.0, 0.0], [8.0, 0.0, 0.0], [8.0, 6.0, 0.0], [0.0, 10.0, 0.0]];
    let flat: [[f64; 3]; 4] = [[0.0, 0.0, 0.0], [8.0, 0.0, 0.0], [8.0, 10.0, 0.0], [0.0, 10.0, 0.0]];
    for (name, line, smooth) in [("pointed", pointed, false), ("pointed", pointed, true), ("flat", flat, false), ("flat", flat, true)] {
        let what = format!("{name}, smooth: {smooth}");
        let less = line.map(|p| p.map(|x| 0.8 * x));
        let (s, id) = ship(&FormDrawing { smooth, ..drawn(Axis::Y, true, &[(0.0, &line), (20.0, &line), (40.0, &less)]) });
        let back = loaded(&s);
        assert!(mesh(&s, id).groups.is_some() && mesh(&back, id).groups.is_none(), "{what}");
        assert_eq!([state(&s, id), state(&back, id)], [Some(FormState::Drawn); 2], "{what}");
        let cut = json(&s, id, r#"{"op":"cutPart","args":[ID,{"shapes":[{"shape":"box","args":[[1,-3,3],[5,4,6]]}]},{"mode":"pocket"}]}"#);
        assert_eq!([state(&cut, id), state(&loaded(&cut), id)], [Some(FormState::Drawn); 2], "{what}, with a cut");
        // A loop round it, a line over its end, and one down the middle of the end, where the end's own triangles meet.
        let [ring, over, down] = [
            r#"{"op":"loopCut","args":[ID,{"near":[8,7,0]}]}"#,
            r#"{"op":"knifeCut","args":[ID,{"lines":[{"points":[[-8,0,3],[8,0,3]],"along":[0,1,0]}]}]}"#,
            r#"{"op":"knifeCut","args":[ID,{"lines":[{"points":[[0,0,0],[0,0,10]],"along":[0,1,0]}]}]}"#,
        ];
        for edit in [ring, over] {
            let by_hand = json(&s, id, edit);
            assert_eq!([state(&by_hand, id), state(&loaded(&by_hand), id), state(&json(&back, id, edit), id)], [Some(FormState::ByHand); 3], "{what}: {edit}");
        }
        assert_eq!(state(&json(&s, id, down), id), Some(FormState::ByHand), "{what}: {down}");
    }
}

/// A loft along y, 10 by 16 ft and from `at` on 6 by 10, `long` in all, or straight on with its end rounded by a radius.
fn with_ends(at: Option<f64>, round: Option<f64>, long: f64) -> String {
    let section = |at: f64, z: f64, x: f64| format!(r#"{{"at":{at},"profile":[[0,-{x}],[{z},-{x}],[{z},{x}],[0,{x}]]}}"#);
    let mut l = vec![section(0.0, 10.0, 8.0)];
    match at {
        Some(at) => l.extend([section(at, 10.0, 8.0), section(at, 6.0, 5.0), section(long, 6.0, 5.0)]),
        None => l.push(section(long, 10.0, 8.0)),
    }
    let round = round.map_or(String::new(), |r| format!(r#","round":{{"end":{r}}}"#));
    format!(r#"{{"axis":"y","sections":[{}]{round}}}"#, l.join(","))
}

#[test]
fn a_loft_with_a_step_or_a_rounded_end_keeps_its_cuts_through_replace() {
    let (plain, step, further) = (with_ends(None, None, 40.0), with_ends(Some(20.0), None, 40.0), with_ends(Some(24.0), None, 44.0));
    let (round, rounder) = (with_ends(None, Some(1.5), 40.0), with_ends(None, Some(2.5), 42.0));
    for (first, second, sections) in [(&step, &further, 4), (&round, &rounder, 6), (&plain, &step, 4), (&step, &plain, 2), (&plain, &round, 6), (&round, &step, 4)] {
        let what = format!("{first} then {second}");
        let s = sent(&empty_ship().unwrap(), edits_of(&format!(r#"[{{"op":"addSectionLoft","args":[{first}]}}]"#))).unwrap_or_else(|e| panic!("{}", e.message)).state;
        let id = s.design().parts.iter().last().unwrap().id;
        let s = json(&s, id, r#"{"op":"cutPart","args":[ID,{"shapes":[{"shape":"box","args":[[1,4,7],[4,9,16]]}]},{"mode":"pocket"}]}"#);
        assert_eq!([state(&s, id), state(&loaded(&s), id)], [Some(FormState::Drawn); 2], "{what}");
        let now = json(&s, id, &format!(r#"{{"op":"addSectionLoft","args":[{second},{{"replace":ID}}]}}"#));
        let f = form(&now, id);
        assert_eq!((f.steps.len(), f.sections.len()), (1, sections), "{what}");
        assert_eq!([state(&now, id), state(&loaded(&now), id)], [Some(FormState::Drawn); 2], "{what}");
        check_closed_solid("the loft", &mesh(&now, id), "it").unwrap_or_else(|e| panic!("{what}: {}", e.message));
        // The pocket is still there, 3 by 5 ft and 3 deep.
        let without = json(&now, id, &format!(r#"{{"op":"addSectionLoft","args":[{second},{{"replace":ID,"clearCuts":true}}]}}"#));
        let gone = signed_volume(&mesh(&without, id)) - signed_volume(&mesh(&now, id));
        assert!((gone - 45.0).abs() < 1e-3, "{what}: {gone}");
    }
}

/// A loft narrower at the top, its sides bent. They are parted by which corner comes first, as those of forms in ships saved before 2026-12-24 are.
fn bent_loft() -> (State, PartId) {
    let section = |at: f64, x: f64, lean: f64, top: f64| {
        // Up and across, as a profile on the y axis is given.
        let points = [[-4.0, -x], [top, lean - x], [top, x - lean], [-4.0, x]].map(|p| Value::List(p.map(n).to_vec())).to_vec();
        object([("at", n(at)), ("profile", Value::List(points))])
    };
    let sections = vec![section(-46.0, 16.0, 2.0, 15.0), section(-11.0, 16.0, 3.0, 19.0), section(46.0, 11.0, 2.0, 4.0)];
    let spec = object([("axis", text("y")), ("sections", Value::List(sections))]);
    let s = sent(&empty_ship().unwrap(), vec![call("addSectionLoft", vec![spec])]).unwrap_or_else(|e| panic!("{}", e.message)).state;
    let id = s.design().parts.iter().last().unwrap().id;
    (s, id)
}

#[test]
fn a_cut_in_a_side_parted_the_old_way_is_not_shaped_by_hand() {
    let (s, id) = bent_loft();
    assert_eq!(state(&s, id), Some(FormState::Drawn));
    for side in ["[[8,10,1],[20,24,7]]", "[[-20,10,1],[-8,24,7]]"] {
        let cut = json(&s, id, &format!(r#"{{"op":"cutPart","args":[ID,{{"shapes":[{{"shape":"box","args":{side}}}]}},{{"mode":"pocket"}}]}}"#));
        assert_eq!(state(&cut, id), Some(FormState::Drawn), "{side}");
        // Made again it is parted as forms are now.
        let mut f = form(&cut, id);
        f.sections[2].places.iter_mut().for_each(|p| p[2] += 1.0);
        let done = sent(&cut, vec![call("setForm", vec![n(id.0), shape(&f)])]).unwrap_or_else(|e| panic!("{}", e.message));
        assert!(!done.told.notes.iter().any(|x| x.contains("by hand")), "{:?}", done.told.notes);
        assert_eq!((state(&done.state, id), form(&done.state, id).steps.len()), (Some(FormState::Drawn), 1), "{side}");
    }
}

#[test]
fn what_stands_on_a_side_goes_along_when_that_is_parted_another_way() {
    let (mut s, id) = bent_loft();
    // On each side a block, between the first two sections, whose corners stay.
    let mut on = vec![];
    for x in [-1.0_f64, 1.0] {
        let [lo, hi] = [14.5 * x, 15.5 * x];
        let next = after(&s, edits_of(&format!(r#"[{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"box","args":[[{},-29,6],[{},-28,7]]}}]}}}}]}}]"#, lo.min(hi), lo.max(hi)))).unwrap();
        on.push(added(&s, &next)[0]);
        s = next;
    }
    // Of each block's corners the one that is furthest out, by its number, and how far that is over the hull.
    let far: Vec<(PartId, usize)> = on
        .iter()
        .map(|part| {
            let m = mesh(&s, *part);
            let out = m.shape.pos.view().iter().enumerate().max_by(|a, b| a.1[0].abs().total_cmp(&b.1[0].abs())).unwrap();
            (*part, out.0)
        })
        .collect();
    let corner = |s: &State, (part, k): (PartId, usize)| *mesh(s, part).shape.pos.view().iter().nth(k).unwrap();
    let over = |hull: &State, p: Vec3| mesh(hull, id).shape.pos.view().tris().map(|t| distance(&p, &closest_on_tri(&p, &t.map(|p| *p)))).fold(f64::MAX, f64::min);
    let mut f = form(&s, id);
    f.sections[2].places.iter_mut().for_each(|p| p[2] += 1.0);
    let now = then(&s, "setForm", vec![n(id.0), shape(&f)]);
    let was: Vec<f64> = far.iter().map(|x| over(&s, corner(&s, *x))).collect();
    let is: Vec<f64> = far.iter().map(|x| over(&now, corner(&now, *x))).collect();
    // One of the two sides is parted the other way: a block that stayed there would be off by a fifth of a foot.
    let stayed: Vec<f64> = far.iter().map(|x| over(&now, corner(&s, *x))).collect();
    assert!(stayed.iter().zip(&was).any(|(a, b)| (a - b).abs() > 0.1), "{stayed:?} {was:?}");
    assert!(is.iter().zip(&was).all(|(a, b)| (a - b).abs() < 0.07), "{is:?} {was:?}");
}

#[test]
fn painting_adjacent_loose_triangles_keeps_a_form_drawn() {
    use super::super::kernel::NO_GROUP;
    use super::super::welded_view::welded_view;
    // Two adjacent pinched loft sides become loose triangles that quad_pairs pairs when unpainted.
    let s0 = [[-10.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0], [-10.0, 10.0, 0.0]];
    let s1 = [[-10.0, 0.0, 0.0], [10.0, 0.0, 0.0], [12.0, 5.0, 0.0], [12.0, 5.0, 0.0], [-10.0, 10.0, 0.0]];
    let (s, id) = ship(&drawn(Axis::Y, false, &[(0.0, &s0), (20.0, &s1)]));
    let m = mesh(&s, id);
    let v = welded_view(&m);
    let (a, b) = v
        .pairs
        .iter()
        .find_map(|(&i, &j)| {
            let (ta, tb) = (&v.m.tris[i as usize], &v.m.tris[j as usize]);
            (ta.group == NO_GROUP && tb.group == NO_GROUP && ta.quad_of.is_none() && tb.quad_of.is_none() && ta.face < tb.face).then_some((ta.face, tb.face))
        })
        .expect("expected two opportunistically paired loose triangles");
    assert_eq!((m.kind(a), m.kind(b), state(&s, id)), (1, 1, Some(FormState::Drawn)));

    // Painting one loose triangle a different material breaks opportunistic quad_pairs on the part, but the real loft edge is known.
    let painted = then(&s, "setFaceAttributes", vec![n(id.0), Value::List(vec![n(a)]), object([("texIndex", n(3))])]);
    assert_eq!(state(&painted, id), Some(FormState::Drawn));
    // Redraw is a no-op when Drawn; after a hand vertex move, Redraw preserves the paint and returns to Drawn.
    assert!(Arc::ptr_eq(then(&painted, "redraw", vec![n(id.0)]).design(), painted.design()));
    let moved = json(&painted, id, r#"{"op":"moveElements","args":[ID,{"points":[[-10,20,10]]},[1,0,0,0,0,1,0,0,0,0,1,0.5,0,0,0,1]]}"#);
    assert_eq!(state(&moved, id), Some(FormState::ByHand));
    let restored = then(&moved, "redraw", vec![n(id.0)]);
    assert_eq!(state(&restored, id), Some(FormState::Drawn));
    assert_eq!(decode_face_attr(mesh(&restored, id).attr(a)).unwrap().tex_index, Some(3));

    // A manual knife cut across a stored quad (bottom face) still marks the form ByHand.
    let cut_quad = json(&s, id, r#"{"op":"knifeCut","args":[ID,{"lines":[{"points":[[0,0,0],[0,20,0]],"along":[0,0,1]}]}]}"#);
    assert_eq!(state(&cut_quad, id), Some(FormState::ByHand));
}

#[test]
fn a_window_on_an_end_cap_diagonal_keeps_a_form_drawn() {
    use crate::companion::Companion;
    use crate::interior::cuts::whole_of;
    use crate::interior::keep::{made_of, with_made};
    let s1 = [[-10.0, 0.0, 0.0], [10.0, 0.0, 0.0], [12.0, 5.0, 0.0], [3.0, 16.0, 0.0], [1.0, 16.0, 0.0], [-12.0, 5.0, 0.0]];
    let s2 = [[-10.0, 0.0, 0.0], [10.0, 0.0, 0.0], [12.0, 5.0, 0.0], [3.0, 16.6, 0.0], [1.9, 16.6, 0.0], [-12.0, 5.0, 0.0]];
    let s3 = [[-10.0, 0.0, 0.0], [10.0, 0.0, 0.0], [12.0, 5.0, 0.0], [3.28, 17.0, 0.0], [3.28, 17.0, 0.0], [-12.0, 5.0, 0.0]];
    let s4 = [[-10.0, 0.0, 0.0], [10.0, 0.0, 0.0], [12.0, 5.0, 0.0], [2.0, 14.9, 0.0], [2.0, 14.9, 0.0], [-12.0, 5.0, 0.0]];
    let (s, id) = ship(&drawn(Axis::Y, false, &[(-13.42, &s1), (16.31, &s2), (35.47, &s3), (98.43, &s4)]));
    assert_eq!(state(&s, id), Some(FormState::Drawn));

    // Add a room touching the y = 98.43 n-gon end cap and cut a window whose edge lies on a cap triangulation diagonal.
    let room = r#"[{"op":"makeRoom","args":[{"starter":"box","size":[12,20,10],"frame":[1,0,0,0,0,1,0,88.43,0,0,1,0,0,0,0,1]},{"name":"Room 3"}]}]"#;
    let s = after(&s, edits_of(room)).unwrap_or_else(|e| panic!("{}", e.message));
    let rkey = s.companion().rooms.as_ref().unwrap().rooms.iter().next().unwrap().0.to_string();
    let window = format!(
        r#"[{{"op":"addRoomLink","args":[{{"kind":"window","from":"{rkey}","to":"outside","at":[1,0,0,1,0,0,-1,98.43,0,1,0,5,0,0,0,1],"outline":[{{"at":[-2,0]}},{{"at":[2,0]}},{{"at":[2,3]}},{{"at":[-2,3]}}]}}]}}]"#
    );
    let s = after(&s, edits_of(&window)).unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(state(&s, id), Some(FormState::Drawn));

    // Verify interior group sides were recorded in Whole.joined, AND that legacy Whole records (joined == None) also restore the same groups.
    let (lkey, link) = s.companion().rooms.as_ref().unwrap().links.iter().next().unwrap();
    let mut made = made_of(link);
    assert!(made.cuts[0].whole.iter().any(|w| w.joined.as_ref().is_some_and(|j| !j.is_empty())));
    let fresh_whole = whole_of(&s, id).unwrap().unwrap();
    made.cuts[0].whole.iter_mut().for_each(|w| w.joined = None);
    let mut legacy_rooms = (**s.companion().rooms.as_ref().unwrap()).clone();
    legacy_rooms.links.insert(lkey.clone(), Arc::new(with_made((**link).clone(), &made)));
    let legacy_c = Arc::new(Companion { rooms: Some(Arc::new(legacy_rooms)), ..(**s.companion()).clone() });
    let legacy_whole = whole_of(&State::new(s.design().clone(), legacy_c), id).unwrap().unwrap();
    assert!(fresh_whole.groups.is_some() && legacy_whole.groups == fresh_whole.groups);

    // Scaling the window lining in 3D keeps the form Drawn.
    let lining = link.parts.iter().find(|p| p.job == crate::companion::OwnedJob::Lining).and_then(|p| p.part).unwrap();
    let scaled = after(&s, edits_of(&format!(r#"[{{"op":"transformParts","args":[[{lining}],[1.5,0,0,-0.5,0,1,0,0,0,0,1.2,-1.3,0,0,0,1]]}}]"#))).unwrap();
    assert_eq!(state(&scaled, id), Some(FormState::Drawn));

    // Duplicating the form heals the window and keeps the duplicate Drawn.
    let duped = after(&scaled, edits_of(&format!(r#"[{{"op":"duplicatePart","args":[{id},[1,0,0,30,0,1,0,0,0,0,1,0,0,0,0,1]]}}]"#))).unwrap();
    let copy_id = added(&scaled, &duped)[0];
    assert_eq!(state(&duped, copy_id), Some(FormState::Drawn));

    // A manual knife cut across the n-gon end cap still triggers ByHand (never merged across exterior/knife edges).
    let knifed = json(&scaled, id, r#"{"op":"knifeCut","args":[ID,{"lines":[{"points":[[-10,98.43,0],[2,98.43,14.9]],"along":[0,-1,0]}]}]}"#);
    assert_eq!(state(&knifed, id), Some(FormState::ByHand));

    // Moving a vertex by hand marks ByHand, and Redraw restores Drawn.
    let moved = json(&scaled, id, r#"{"op":"moveElements","args":[ID,{"points":[[-10,98.43,0]]},[1,0,0,0,0,1,0,0,0,0,1,-0.5,0,0,0,1]]}"#);
    assert_eq!(state(&moved, id), Some(FormState::ByHand));
    let redrawn = then(&moved, "redraw", vec![n(id.0)]);
    assert_eq!(state(&redrawn, id), Some(FormState::Drawn));
}

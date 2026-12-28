// SPDX-License-Identifier: MIT
//! Down that turns within a room: the walked space cut into patches, each one walked part with a down of
//! its own. In the room's frame; a curved floor's patches are kept while the record is (kept.rs).
//!
//! The rules (look-ups §1.7): two neighbors turn by the area's `turn_deg` at most (15 when it has none), are cut
//! midway between their downs, and overlap by costs.rs PATCH_OVERLAP_FT. The game takes the first void a body's middle is in
//! (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:6219-6232) and each has one stored up (:23773-23802), so no two patches may share
//! more than their seams, and a walker's middle must always be in one.

use super::cells::{cells_of, Cells, Core, Grid, Over};
use super::contents::owners;
use super::fit::{fit_in_hull, fit_model, fit_of, model_faces, raise_cell, sample_cell, CellFit, FitResult, FitTrouble, Model};
use super::extent::meets;
use super::kept::{Print, RoomKept};
use super::light::{cut_to_areas, cut_to_lights};
use super::runs::{run_borders, run_part, run_up, run_up_turn};
use super::shape::{long, walked_from, Shell};
use super::solid::Solid;
use super::split::bodies;
use crate::build::hull::slice::Plane;
use crate::checks::geometry_checks::operator_loc;
use crate::companion::rooms::turn_deg_of;
use crate::companion::{Companion, GravityArea, GravityDown, OwnedJob, RoomRecord, Run, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, ROOM_VOID};
use crate::format::parts::{station_layout, PartBody, PartId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::paths::{closest_path_node_in_graph, path_graph};
use crate::geometry::rasterise::{mesh_tris, tri_normal};
use crate::geometry::state::flight_state;
use crate::geometry::volume::hull_volume;
use crate::js::jsmath::acos;
use crate::js::jsnum::js_round;
use crate::model::index::Box3;
use crate::model::mat4::{apply_point, invert_affine, Mat4};
use crate::vec3::{add, add_scaled, box_of, clamp, cross, dot, length, scale, sub, unit_recip_or_zero, Bounds, Vec3};
use std::collections::HashSet;
use std::sync::Arc;

/// Patches that run to a center are cut off this far over the floor, above any jump.
pub const MIDDLE_FROM_FT: f64 = 3.2 * FEET_PER_METER;
/// How far a weightless middle stays from every Hull part, and how much larger than it another room's space is cut out.
pub const CLEAR_OF_HULL_FT: f64 = 0.1;

/// One part of a walked space with a down of its own.
#[derive(Clone)]
pub struct Patch {
    /// Within its room: "a1.w3" is area 1's fourth wedge.
    pub key: String,
    /// Its up; None for a weightless one.
    pub up: Option<Vec3>,
    /// The planes it lies between, normals outward, the overlap included.
    pub sides: Vec<Plane>,
    /// Its place in the room's `gravity`.
    pub area: usize,
    /// A place on the middle it is about: heights along its up are told from there.
    pub(super) middle: Vec3,
    /// How the places of its floor are found from the middle.
    pub(super) grid: Option<Grid>,
    /// Which of its sides, two on each axis of the grid, are where the space itself ends.
    pub(super) open: [[bool; 2]; 2],
    /// Its whole shape, where planes can't say it: a stretch of a run, the core of a bent tube.
    pub(super) made: Option<Arc<Solid>>,
}

/// Two places that must lie in one patch: a seat and its last path joint, a transporter and its pads. In the room's frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Together {
    pub at: Vec3,
    pub with: Vec3,
    /// The seat or transporter, for the sentence about it.
    pub part: Option<PartId>,
}

#[derive(Clone, Default)]
pub struct Patches {
    /// Empty when one down serves the whole space.
    pub patches: Vec<Patch>,
    pub notes: Vec<String>,
}

/// The patches of a room: wedges round a line, cube faces divided evenly by angle round a point, both ways round toward a
/// closed curve, one a turn of the path toward an open one, and for a floor of any other shape grown until half a turn from
/// their mean. Borders give way to `together`; where that would turn a patch too far the border stays, with a note naming it.
pub fn gravity_patches(r: &Arc<RoomRecord>, shells: &[Shell], together: &[Together]) -> Result<Patches, SohError> {
    let solids: Vec<Solid> = shells.iter().map(|s| Solid::of_mesh(&s.faces)).collect();
    if let ([g], true) = (&r.gravity[..], r.gravity.iter().all(|g| !g.on || matches!(g.down, GravityDown::Flat { .. }))) {
        let _ = g;
        return Ok(Patches::default());
    }
    let mut out = Patches::default();
    for (area, g) in r.gravity.iter().enumerate() {
        let some = patches_of_area(area, g, turn_deg_of(g).to_radians(), &solids, run_of(r).as_ref(), together)?;
        out.patches.extend(some.patches);
        out.notes.extend(some.notes);
    }
    Ok(out)
}

/// The run a room's walked space is, and how far that is set in from its walls.
fn run_of(r: &RoomRecord) -> Option<(Run, f64)> {
    match walked_from(r)? {
        (Space::Run(run), o) => Some((run.clone(), o.set_in_ft.unwrap_or(super::shape::SET_IN_FT))),
        _ => None,
    }
}

fn whole(area: usize, up: Option<Vec3>) -> Patch {
    Patch { key: format!("a{}", area + 1), up, sides: vec![], area, middle: [0.0; 3], grid: None, open: [[true; 2]; 2], made: None }
}

fn patches_of_area(area: usize, g: &GravityArea, turn: f64, solids: &[Solid], run: Option<&(Run, f64)>, together: &[Together]) -> Result<Patches, SohError> {
    match &g.down {
        _ if !g.on => Ok(Patches { patches: vec![whole(area, None)], notes: vec![] }),
        GravityDown::Flat { dir } => Ok(Patches { patches: vec![whole(area, Some(unit_recip_or_zero(&scale(dir, -1.0))))], notes: vec![] }),
        GravityDown::Floor => match run {
            Some((run, set_in)) => slices(area, run, *set_in, turn),
            None => grown(area, solids, turn, together),
        },
        down => {
            let tris = tris_of(solids);
            let holds = |p: &Vec3| solids.iter().any(|s| s.holds(p));
            let found = cells_of(down, turn, &Over { tris: &tris, holds: &holds }, together, area)?;
            round_the_middle(found, g, area, solids, &tris, together)
        }
    }
}

fn tris_of(solids: &[Solid]) -> Vec<[Vec3; 3]> {
    let fan = |s: &Solid, ring: &[u32]| -> Vec<[Vec3; 3]> { (1..ring.len() - 1).map(|k| [ring[0], ring[k], ring[k + 1]].map(|i| s.at[i as usize])).collect() };
    solids.iter().flat_map(|s| s.faces.iter().flat_map(|f| fan(s, &f.ring)).collect::<Vec<_>>()).collect()
}

/// Cuts solids by one patch after another. Neighbors share their first planes, so what those leave is kept.
struct Cutter<'a> {
    solids: &'a [Solid],
    done: Vec<(Plane, Vec<Solid>)>,
}

fn same_plane(a: &Plane, b: &Plane) -> bool {
    a.point == b.point && a.normal == b.normal
}

impl<'a> Cutter<'a> {
    fn new(solids: &'a [Solid]) -> Cutter<'a> {
        Cutter { solids, done: vec![] }
    }

    fn cut(&mut self, sides: &[Plane]) -> Result<Vec<Solid>, SohError> {
        let same = self.done.iter().zip(sides).take_while(|(d, s)| same_plane(&d.0, s)).count();
        self.done.truncate(same);
        for s in &sides[same..] {
            let from = self.done.last().map_or(self.solids, |x| &x.1);
            let d = dot(&s.point, &s.normal);
            let mut next = vec![];
            for x in from {
                let c = x.clip(&s.normal, d)?;
                if !c.is_empty() {
                    next.push(c);
                }
            }
            self.done.push((s.clone(), next));
        }
        Ok(self.done.last().map_or_else(|| self.solids.to_vec(), |x| x.1.clone()))
    }
}

/// The height of a solid's highest floor along an up, from a place. None when nothing in it faces up.
fn floor_height(solids: &[Solid], up: &Vec3, from: &Vec3) -> Option<f64> {
    let floors = solids.iter().flat_map(|s| s.faces.iter().filter(|f| dot(&f.n, up) < -0.7).flat_map(|f| f.ring.iter().map(|i| s.at[*i as usize])));
    floors.map(|p| dot(&sub(&p, from), up)).reduce(f64::max)
}

/// How far from the middle the patches of one area stop: MIDDLE_FROM_FT over the highest of their floors. The second is false when that
/// leaves no room between them.
fn stop_at(floors: impl Iterator<Item = f64>) -> Option<(f64, bool)> {
    let nearest = floors.map(|h| -h).reduce(f64::min)?;
    let d = nearest - MIDDLE_FROM_FT;
    Some(if d >= 1.0 { (d, true) } else { (clamp(nearest / 4.0, 0.25, 1.0), false) })
}

const NO_ROOM: &str = "There is no room here for both floors all round and a middle: the patches meet closer than a person can jump. One down for the whole space, or none, would be steadier.";

/// How high along a cell's up its part has to reach so that nothing is left between it and the middle.
fn top_under(core: &Solid, cell: &Patch, up: &Vec3, overlap: f64) -> Result<Option<f64>, SohError> {
    let here = Cutter::new(std::slice::from_ref(core)).cut(&cell.sides)?;
    let own = |n: &Vec3| cell.sides.iter().any(|s| dot(&s.normal, n) > 1.0 - 1e-9);
    let faces = here.iter().flat_map(|s| s.faces.iter().filter(|f| !own(&f.n) && dot(&f.n, up) < -0.3).flat_map(|f| f.ring.iter().map(|i| s.at[*i as usize])));
    Ok(faces.map(|p| dot(&sub(&p, &cell.middle), up)).reduce(f64::max).map(|h| h + overlap))
}

/// Cells cut from shells, stopped short of the middle where they would all meet there, and the middle when it is weightless.
fn round_the_middle(found: Cells, g: &GravityArea, area: usize, solids: &[Solid], tris: &[[Vec3; 3]], together: &[Together]) -> Result<Patches, SohError> {
    let Cells { cells, round_middle, core, mut notes } = found;
    let mut cutter = Cutter::new(solids);
    let mut kept: Vec<(Patch, Option<f64>)> = vec![];
    for c in cells {
        let here = cutter.cut(&c.sides)?;
        if here.is_empty() {
            continue;
        }
        let high = c.up.and_then(|up| floor_height(&here, &up, &c.middle));
        kept.push((c, high));
    }
    if let (true, Some((d, room))) = (round_middle, stop_at(kept.iter().filter_map(|k| k.1))) {
        let at = kept.first().map_or([0.0; 3], |k| k.0.middle);
        let far = tris.iter().flatten().map(|p| length(&sub(p, &at))).fold(1.0, f64::max);
        if !room {
            notes.push(NO_ROOM.to_owned());
        }
        let (solid, _) = core.solid(d, far)?;
        for (c, _) in &mut kept {
            let Some(up) = c.up else { continue };
            let top = top_under(&solid, c, &up, 0.0)?.unwrap_or(-d);
            c.sides.push(Plane { point: add_scaled(&c.middle, &up, top), normal: up });
        }
        if g.weightless && room {
            kept.push((middle_patch(&core, area, d, far)?, None));
        }
    }
    let patches: Vec<Patch> = kept.into_iter().map(|k| k.0).collect();
    notes.extend(apart(&patches, together));
    Ok(Patches { patches, notes })
}

/// The weightless middle, a patch's overlap larger than where the patches stop.
fn middle_patch(core: &Core, area: usize, d: f64, far: f64) -> Result<Patch, SohError> {
    let (solid, sides) = core.solid(d + super::costs::PATCH_OVERLAP_FT, far)?;
    let made = if sides.is_empty() { Some(Arc::new(solid)) } else { None };
    Ok(Patch { key: format!("a{}.middle", area + 1), sides, made, ..whole(area, None) })
}

/// Whether a place is between a patch's sides.
fn between(p: &Patch, at: &Vec3) -> bool {
    p.made.as_ref().map_or_else(|| p.sides.iter().all(|s| dot(&sub(at, &s.point), &s.normal) <= 1e-6), |m| m.holds(at))
}

fn place_text(p: &Vec3) -> String {
    use crate::build::rooms::f2;
    format!("({}, {}, {})", f2(p[0]), f2(p[1]), f2(p[2]))
}

/// The places that should share a patch and don't, in words.
fn apart(patches: &[Patch], together: &[Together]) -> Vec<String> {
    if patches.len() < 2 {
        return vec![];
    }
    let apart = together.iter().filter(|t| {
        let here: Vec<&Patch> = patches.iter().filter(|p| p.up.is_some() && between(p, &t.at)).collect();
        !here.is_empty() && !here.iter().any(|p| between(p, &t.with))
    });
    apart
        .map(|t| {
            let what = t.part.map_or_else(|| format!("The place at {}", place_text(&t.at)), |p| format!("Part {p}, at {},", place_text(&t.at)));
            format!("{what} and the place crew come from at {} lie in two parts of the room with different downs, and moving the border that far would turn one of them too much. Crew may wait two minutes there; move one of the two.", place_text(&t.with))
        })
        .collect()
}

/// A corridor's slices, cut square to its path wherever its up has turned enough.
fn slices(area: usize, run: &Run, set_in: f64, turn: f64) -> Result<Patches, SohError> {
    let ups = run_up_turn(run)?;
    let whole_turn = ups.last().map_or(0.0, |u| u.turned);
    let n = (whole_turn / turn - 1e-6).ceil().max(1.0) as usize;
    let at = |t: f64| -> (f64, Vec3) {
        let k = ups.partition_point(|u| u.turned < t).clamp(1, ups.len().max(2) - 1);
        let (a, b) = (&ups[k - 1], &ups[k.min(ups.len() - 1)]);
        let share = if b.turned > a.turned { clamp((t - a.turned) / (b.turned - a.turned), 0.0, 1.0) } else { 0.0 };
        (a.along + (b.along - a.along) * share, unit_recip_or_zero(&add(&scale(&a.up, 1.0 - share), &scale(&b.up, share))))
    };
    if ups.len() < 2 || n == 1 {
        let up = if whole_turn > 1e-9 { at(whole_turn / 2.0).1 } else { ups.first().map_or([0.0, 0.0, 1.0], |u| u.up) };
        return Ok(Patches { patches: vec![whole(area, Some(up))], notes: vec![] });
    }
    let out = super::cells::overlap_ft(turn) / 2.0;
    let end = ups.last().map_or(0.0, |u| u.along);
    let step = whole_turn / n as f64;
    let wanted: Vec<f64> = (0..=n).map(|i| if i == 0 { 0.0 } else if i == n { end } else { at(step * i as f64).0 }).collect();
    let borders = run_borders(run, &wanted)?;
    let mut patches = vec![];
    for (i, w) in borders.windows(2).enumerate() {
        let past = [i > 0 || run.closed, i + 2 < borders.len() || run.closed].map(|on| if on { out } else { 0.0 });
        let made = Some(Arc::new(run_part(run, set_in, [w[0], w[1]], past)?));
        // Halfway between the ups at its two ends, just inside them: at a corner of a rolled corridor the up jumps.
        let up = unit_recip_or_zero(&add(&run_up(run, w[0] + 0.01)?, &run_up(run, w[1] - 0.01)?));
        patches.push(Patch { key: format!("a{}.r{}", area + 1, i + 1), made, ..whole(area, Some(up)) });
    }
    Ok(Patches { patches, notes: vec![] })
}

/// A piece of floor, for growing patches: its middle, its up, and its area.
#[derive(Clone, Copy)]
struct Bit {
    at: Vec3,
    up: Vec3,
    size: f64,
}

/// Patches of a floor of any shape: halved, each time across the way its up turns most, until every bit of floor is within half a turn of
/// its patch's mean.
fn grown(area: usize, solids: &[Solid], turn: f64, together: &[Together]) -> Result<Patches, SohError> {
    let mut bits = vec![];
    for t in tris_of(solids) {
        let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
        let l = length(&n);
        // A floor looks down out of its solid.
        if l > 1e-9 && n[2] < -0.5 * l {
            // Large triangles count at more places than their middles, so a cut finds which side they are on.
            for w in [[1.0 / 3.0; 3], [0.7, 0.15, 0.15], [0.15, 0.7, 0.15], [0.15, 0.15, 0.7]] {
                let at = std::array::from_fn(|k| w[0] * t[0][k] + w[1] * t[1][k] + w[2] * t[2][k]);
                bits.push(Bit { at, up: scale(&n, -1.0 / l), size: l / 8.0 });
            }
        }
    }
    let mut out = vec![];
    let mut rough = false;
    let mut work = vec![(String::new(), bits, Vec::<Plane>::new())];
    let overlap = super::cells::overlap_ft(turn) / 2.0;
    while let Some((path, bits, sides)) = work.pop() {
        let mean = unit_recip_or_zero(&bits.iter().fold([0.0; 3], |s, b| add_scaled(&s, &b.up, b.size)));
        let up = if length(&mean) > 0.0 { mean } else { [0.0, 0.0, 1.0] };
        let off = |b: &Bit| acos(clamp(dot(&b.up, &up), -1.0, 1.0));
        let worst = bits.iter().map(off).fold(0.0, f64::max);
        let cut = if worst <= turn / 2.0 + 1e-6 || path.len() >= 10 { None } else { split(&bits, &up, together) };
        rough = rough || (cut.is_none() && worst > turn / 2.0 + 1e-6);
        match cut {
            None => out.push(Patch { key: if path.is_empty() { format!("a{}", area + 1) } else { format!("a{}.f{path}", area + 1) }, sides, ..whole(area, Some(up)) }),
            Some(p) => {
                let (hi, lo): (Vec<Bit>, Vec<Bit>) = bits.iter().partition(|b| dot(&sub(&b.at, &p.point), &p.normal) > 0.0);
                for (name, some, normal) in [('1', hi, scale(&p.normal, -1.0)), ('0', lo, p.normal)] {
                    let mut s = sides.clone();
                    s.push(Plane { point: add_scaled(&p.point, &normal, overlap), normal });
                    work.push((format!("{path}{name}"), some, s));
                }
            }
        }
    }
    let mut notes = apart(&out, together);
    if rough {
        notes.push("Some of this floor turns too sharply to be cut into even patches, so people there stand up to a few degrees more off it.".to_owned());
    }
    Ok(Patches { patches: out, notes })
}

/// The plane across the way the up turns most, where it has turned halfway. None when the floor doesn't turn from one side to the other.
fn split(bits: &[Bit], mean: &Vec3, together: &[Together]) -> Option<Plane> {
    let far = bits.iter().max_by(|a, b| dot(&b.up, mean).total_cmp(&dot(&a.up, mean)))?;
    let e = unit_recip_or_zero(&sub(&far.up, &scale(mean, dot(&far.up, mean))));
    let turned = |b: &Bit| dot(&b.up, &e);
    let (lo, hi) = bits.iter().map(turned).fold((f64::INFINITY, f64::NEG_INFINITY), |r, x| (r.0.min(x), r.1.max(x)));
    let half = (lo + hi) / 2.0;
    // The way from the bits that have turned less to those that have more, across the mean up.
    let middle = |more: bool| {
        let (s, w) = bits.iter().filter(|b| (turned(b) > half) == more).fold(([0.0; 3], 0.0), |(s, w), b| (add_scaled(&s, &b.at, b.size), w + b.size));
        (w > 0.0).then(|| scale(&s, 1.0 / w))
    };
    let (a, b) = (middle(false)?, middle(true)?);
    let way = sub(&b, &a);
    let way = sub(&way, &scale(mean, dot(&way, mean)));
    if length(&way) < 1.0 {
        return None;
    }
    let n = unit_recip_or_zero(&way);
    // Between the last bit that has turned less and the first that has turned more.
    let along = |b: &Bit| dot(&b.at, &n);
    let less = bits.iter().filter(|b| turned(b) <= half).map(along).fold(f64::NEG_INFINITY, f64::max);
    let more = bits.iter().filter(|b| turned(b) > half).map(along).fold(f64::INFINITY, f64::min);
    let mut d = (less + more) / 2.0;
    for t in together {
        let (p, q) = (dot(&t.at, &n), dot(&t.with, &n));
        let (p, q) = (p.min(q), p.max(q));
        if p < d && d < q {
            let to = if d - p < q - d { p - 1.0 } else { q + 1.0 };
            if (to - d).abs() <= 4.0 {
                d = to;
            }
        }
    }
    Some(Plane { point: scale(&n, d), normal: n })
}

/// Each patch's share of some shells, closed and flat. A patch with no share gives nothing.
pub fn cut_to_patches(shells: &[Shell], patches: &[Patch]) -> Result<Vec<(Patch, Shell)>, SohError> {
    let solids: Vec<Solid> = shells.iter().map(|s| Solid::of_mesh(&s.faces)).collect();
    let mut cutter = Cutter::new(&solids);
    let mut out = vec![];
    for p in patches {
        let some = match &p.made {
            Some(m) => vec![(**m).clone()],
            None => cutter.cut(&p.sides)?,
        };
        // One closed space a part, with the hollows in it: what stands free in the room.
        let parts: Vec<Solid> = some.iter().flat_map(bodies).collect();
        for (i, s) in parts.iter().enumerate() {
            let key = if i == 0 { p.key.clone() } else { format!("{}.{}", p.key, i + 1) };
            out.push((p.clone(), Shell { key, faces: s.mesh("the walkable space")? }));
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ all of a room's walked parts

/// One walked part of a room, in the room's frame.
#[derive(Clone)]
pub struct WalkedPart {
    pub key: String,
    /// None: weightless.
    pub up: Option<Vec3>,
    /// Its places in the room's `light` and `gravity`.
    pub light: usize,
    pub area: usize,
    /// The weightless middle of a turned space: every room that reaches into it is cut out of it (inside.rs).
    pub middle: bool,
    pub shell: Shell,
}

#[derive(Clone, Default)]
pub struct WalkedParts {
    pub parts: Vec<WalkedPart>,
    pub notes: Vec<String>,
}

type PartsKept = Arc<WalkedParts>;
/// What each record's shells were cut into, by the shells, the places that share a patch and the area's turn.
static KEPT: RoomKept<PartsKept> = RoomKept::new(512);

/// The answers kept for a record hold for `to` too: it differs in its frame alone.
pub fn carry_patches(from: &Arc<RoomRecord>, to: &Arc<RoomRecord>) {
    KEPT.carry(from, to);
}

/// Every walked part of a room: its shells cut to its light areas, its gravity areas and the patches of a turned down. A space fitted
/// to a model under a turned down is fitted here, patch by patch, each along its own down: `shells` then says nothing.
pub fn walked_parts(d: &Arc<Design>, c: &Arc<Companion>, key: &Text, shells: &[Shell]) -> Result<WalkedParts, SohError> {
    let none = || SohError::new(format!("there is no room {key} in this ship. Nothing was changed."));
    let e = c.rooms.as_ref().ok_or_else(none)?;
    let r = e.rooms.get(key).ok_or_else(none)?;
    let turned = r.gravity.iter().any(|g| g.on && !matches!(g.down, GravityDown::Flat { .. }));
    let one = r.light.len() <= 1 && r.gravity.len() <= 1;
    let together = if one && !turned { vec![] } else { places_together(d, c, key)? };
    let fitted = match (walked_from(r), &r.gravity[..]) {
        (Some((Space::Fit { of, options, .. }, _)), [g]) if g.on && !matches!(g.down, GravityDown::Flat { .. } | GravityDown::Floor) => Some((of, options, g)),
        // Under a down that turns people stand on the hull itself, as in a model of the user's.
        (Some((Space::Filled { of, .. }, _)), [g]) if !super::make::down_is_straight(r) => Some((of, &super::fit::FIT_DEFAULTS, g)),
        _ => None,
    };
    let round_body = match (walked_from(r), &r.gravity[..]) {
        (Some((Space::Body(b), o)), [g]) if !super::make::down_is_straight(r) => Some((b, super::body_room::fit_options(r, &o), g)),
        _ => None,
    };
    let mut all = match fitted {
        // A body under a down that turns, as a model under one. Its record says all that it is made of.
        None if round_body.is_some() => {
            let Some((b, options, g)) = round_body else { return Err(none()) };
            let turn = turn_deg_of(g).to_radians();
            let made = || {
                let faces = super::fit::faces_as_model(&*super::body_room::faces_to_fit(b)?);
                let up = |p: &Vec3| down_at(&g.down, &[0.0, 0.0, 1.0], p).map(|x| scale(&x, -1.0));
                fit_turned(&fit_model(&faces, !down_is_inward(&g.down), &up), &options, g, turn, &together).map(Arc::new)
            };
            (*KEPT.get_or(r, asked_of(&[], &together, turn), made)?).clone()
        }
        Some((of, options, g)) => {
            let faces = model_faces(d, of, &r.frame)?;
            let turn = turn_deg_of(g).to_radians();
            // Kept under the model's own faces as well, since the record doesn't say when those change.
            let asked = asked_of(&[], &together, turn) ^ faces.print;
            let made = || {
                let up = |p: &Vec3| down_at(&g.down, &[0.0, 0.0, 1.0], p).map(|x| scale(&x, -1.0));
                let in_hull = matches!(walked_from(r), Some((Space::Filled { .. }, _))) && !down_is_inward(&g.down);
                let model = if in_hull { fit_in_hull(&faces, &places_within(shells), &up) } else { fit_model(&faces, !down_is_inward(&g.down), &up) };
                fit_turned(&model, options, g, turn, &together).map(Arc::new)
            };
            (*KEPT.get_or(r, asked, made)?).clone()
        }
        None => {
            // A flat fit's shells are the caller's; what it has to say is told here.
            let notes = match walked_from(r) {
                Some((Space::Fit { of, options, .. }, _)) => fit_notes(&*fit_of(d, of, &r.frame, options, &mut |_, _| true)?),
                _ => vec![],
            };
            (*KEPT.get_or(r, asked_of(shells, &together, 0.0), || cut_all(r, shells, &together).map(|x| Arc::new(WalkedParts { notes: [&notes[..], &x.notes[..]].concat(), ..x })))?).clone()
        }
    };
    if all.parts.iter().any(|p| p.middle) {
        clear_of_hull(d, &r.frame, &mut all)?;
    }
    Ok(all)
}

/// Some places within a space: a little under the middles of its faces, which are seen from outside.
fn places_within(shells: &[Shell]) -> Vec<Vec3> {
    const UNDER_FT: f64 = 0.1;
    const MOST: usize = 9;
    let all: Vec<Vec3> = shells.iter().flat_map(|s| mesh_tris(&s.faces).collect::<Vec<_>>()).map(|t| {
        let mid: Vec3 = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        add_scaled(&mid, &tri_normal(&t), -UNDER_FT)
    }).collect();
    let step = all.len().div_ceil(MOST).max(1);
    all.into_iter().step_by(step).collect()
}

/// What a fit has to say: how far off its floor is, and why drawing the space by hand may be better.
pub(super) fn fit_notes(f: &FitResult) -> Vec<String> {
    let mut out = vec![];
    let has = |t: FitTrouble| f.poor.contains(&t);
    if has(FitTrouble::NoFloor) {
        return vec!["The model has no floor that people could stand on, so nobody can walk here. Draw where they can instead.".to_owned()];
    }
    if has(FitTrouble::RoughFloor) {
        out.push(format!("The model's floor is rough: the walked floor is up to {} off it. Draw it instead where that shows.", long(f.floor_error_ft)));
    }
    if has(FitTrouble::LittleFloor) {
        out.push(format!("Only {}% of the floor could be kept. Draw where people can walk instead if more is needed.", js_round(f.kept_share * 100.0)));
    }
    if has(FitTrouble::SplitFloors) {
        out.push("The floor is in parts that no step joins. People get from one to another only by a ladder, a lift or stairs.".to_owned());
    }
    if has(FitTrouble::Leaky) {
        out.push("The model has holes, so the walkable space was filled in across them. Look at its edges, or draw it instead.".to_owned());
    }
    out
}

fn down_is_inward(g: &GravityDown) -> bool {
    matches!(g, GravityDown::Point { inward: true, .. } | GravityDown::Line { inward: true, .. } | GravityDown::Curve { inward: true, .. })
}

/// Everything an answer depends on besides the record, as one number. Places are in the room's frame, and the same after a move but for rounding.
fn asked_of(shells: &[Shell], together: &[Together], turn: f64) -> u64 {
    let mut h = Print::new();
    h.put(turn);
    for t in together {
        [&t.at, &t.with].iter().for_each(|p| h.near(p));
        h.put(t.part.map_or(-1.0, |p| f64::from(p.0)));
    }
    for s in shells {
        h.put(f64::from(s.faces.faces()));
        s.faces.shape.pos.view().iter().for_each(|p| h.near(p));
    }
    h.0
}

fn cut_all(r: &Arc<RoomRecord>, shells: &[Shell], together: &[Together]) -> Result<WalkedParts, SohError> {
    let mut out = WalkedParts::default();
    let run = run_of(r);
    for (light, shells) in cut_to_lights(r, shells, together)? {
        let areas = if r.gravity.len() > 1 { cut_to_areas(r, &shells, together)? } else { vec![(0, shells)] };
        for (area, shells) in areas {
            let mut put = |key: String, up: Option<Vec3>, middle: bool, shell: Shell| {
                let key = if light > 0 { format!("n{}.{key}", light + 1) } else { key };
                let shell = Shell { key: key.clone(), ..shell };
                out.parts.push(WalkedPart { key, up, light, area, middle, shell });
            };
            let g = r.gravity.get(area);
            let one = match g {
                None => Some(Some([0.0, 0.0, 1.0])),
                Some(g) if !g.on => Some(None),
                Some(GravityArea { down: GravityDown::Flat { dir }, .. }) => Some(Some(unit_recip_or_zero(&scale(dir, -1.0)))),
                Some(_) => None,
            };
            match (one, g) {
                (Some(up), _) => shells.into_iter().for_each(|s| {
                    let key = if area > 0 { format!("a{}.{}", area + 1, s.key) } else { s.key.clone() };
                    put(key, up, false, s);
                }),
                (None, Some(g)) => {
                    let solids: Vec<Solid> = shells.iter().map(|s| Solid::of_mesh(&s.faces)).collect();
                    let p = patches_of_area(area, g, turn_deg_of(g).to_radians(), &solids, run.as_ref(), together)?;
                    for (p, s) in cut_to_patches(&shells, &p.patches)? {
                        // A shape of its own wasn't cut from the light area's shells, so its share of that area is taken now.
                        let shares = if p.made.is_some() && r.light.len() > 1 { cut_to_lights(r, std::slice::from_ref(&s), together)?.into_iter().filter(|x| x.0 == light).flat_map(|x| x.1).collect() } else { vec![s] };
                        for s in shares {
                            put(s.key.clone(), p.up, p.up.is_none(), s);
                        }
                    }
                    out.notes.extend(p.notes);
                }
                (None, None) => {}
            }
        }
    }
    Ok(out)
}

/// A model's floors under a turned down, one part for each patch.
fn fit_turned(model: &Model, o: &crate::companion::FitOptions, g: &GravityArea, turn: f64, together: &[Together]) -> Result<WalkedParts, SohError> {
    let inward = down_is_inward(&g.down);
    let floors: Vec<[Vec3; 3]> = model.floors(|p| down_at(&g.down, &[0.0, 0.0, 1.0], p).map(|d| scale(&d, -1.0)), o.max_slope_deg);
    if floors.is_empty() {
        return Ok(WalkedParts { parts: vec![], notes: vec!["The model has no floor that people could stand on under this down, so nobody can walk here. Draw where they can instead.".to_owned()] });
    }
    let found = cells_of(&g.down, turn, &Over { tris: &floors, holds: &|_| false }, together, 0)?;
    let Cells { cells, round_middle, core, mut notes } = found;
    let mut kept: Vec<(Patch, CellFit)> = vec![];
    for c in cells {
        if let Some(f) = sample_cell(model, &c, o, inward)? {
            kept.push((c, f));
        }
    }
    let stop = if round_middle { stop_at(kept.iter().map(|k| k.1.high)) } else { None };
    let mut solid = None;
    if let Some((d, room)) = stop {
        let at = kept.first().map_or([0.0; 3], |k| k.0.middle);
        let far = floors.iter().flatten().map(|p| length(&sub(p, &at))).fold(1.0, f64::max);
        if !room {
            notes.push(NO_ROOM.to_owned());
        }
        if g.weightless && room {
            solid = Some((core.solid(d, far)?.0, d, far));
        }
    }
    let mut out = WalkedParts::default();
    let mut worst = 0.0_f64;
    let mut patches = vec![];
    for (mut c, f) in kept {
        let Some(up) = c.up else { continue };
        let mut top = f.high + MIDDLE_FROM_FT;
        if let Some((d, _)) = stop {
            // Never past the middle, where every patch would meet.
            top = top.min(-d.min(1.0));
        }
        if let Some((s, ..)) = &solid {
            top = top_under(s, &c, &up, 0.0)?.unwrap_or(top);
        }
        worst = worst.max(f.error_ft);
        let parts: Vec<Solid> = raise_cell(&f, &c, top)?.iter().flat_map(Solid::separate).filter(|s| s.volume() > 0.01).collect();
        for (i, s) in parts.iter().enumerate() {
            let key = if i == 0 { c.key.clone() } else { format!("{}.{}", c.key, i + 1) };
            let shell = Shell { key: key.clone(), faces: s.mesh("the walkable space")? };
            out.parts.push(WalkedPart { key, up: Some(up), light: 0, area: 0, middle: false, shell });
        }
        c.sides.push(Plane { point: add_scaled(&c.middle, &up, top), normal: up });
        patches.push(c);
    }
    if let Some((_, d, far)) = solid {
        let (s, _) = core.solid(d + super::costs::PATCH_OVERLAP_FT, far)?;
        let key = "a1.middle".to_owned();
        out.parts.push(WalkedPart { shell: Shell { key: key.clone(), faces: s.mesh("the weightless middle")? }, key, up: None, light: 0, area: 0, middle: true });
    }
    if worst > o.floor_ft * 1.5 {
        notes.push(format!("The walked floor is up to {} off the model's.", long(worst)));
    }
    notes.extend(apart(&patches, together));
    out.notes = notes;
    Ok(out)
}

/// Draws the weightless middle back from every Hull part it would touch: a walked part with a corner inside a hull's shape is folded into
/// that hull's volume, and a middle that touched an end cap would count the whole hollow.
fn clear_of_hull(d: &Arc<Design>, frame: &Mat4, all: &mut WalkedParts) -> Result<(), SohError> {
    let to_room = invert_affine(frame)?;
    let index = d.parts.index();
    for p in all.parts.iter_mut().filter(|p| p.middle) {
        let mut s = Solid::of_mesh(&p.shell.faces);
        let before = s.volume();
        let Some(b) = box_of(&s.corners().map(|q| apply_point(frame, q)).collect::<Vec<_>>()) else { continue };
        let b = Bounds { min: b.min.map(|x| x - 1.0), max: b.max.map(|x| x + 1.0) };
        let mut near = vec![];
        index.parts(&d.parts).meeting(&Box3::around(&b), &mut near);
        near.sort_unstable();
        let mut tris: Vec<([Vec3; 3], f64)> = vec![];
        // Nothing far off is cut away for, and a hull has far more triangles than stand near a middle.
        let Some(round) = box_of(s.corners()) else { continue };
        let round = super::extent::grown(&round, 1.0);
        for i in near {
            let Some(q) = d.parts.get(i as usize).filter(|q| q.ty == HULL) else { continue };
            let PartBody::List { mesh, .. } = &q.body else { continue };
            for t in mesh.shape.pos.view().tris() {
                let t = t.map(|x| apply_point(&to_room, x));
                if !box_of(&t).is_some_and(|b| meets(&b, &round)) {
                    continue;
                }
                tris.push((t, length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])))));
            }
        }
        // The largest first, since one cut along an end cap clears all of it.
        tris.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut touching = false;
        for (t, size) in &tris {
            if *size < 1e-9 || !reaches(&s, t) {
                continue;
            }
            let mut n = unit_recip_or_zero(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])));
            let c = middle_of(&s);
            if dot(&sub(&c, &t[0]), &n) > 0.0 {
                n = scale(&n, -1.0);
            }
            let cut = s.clip(&n, dot(&t[0], &n) - CLEAR_OF_HULL_FT)?;
            if cut.volume() < 0.5 * before {
                touching = true;
                continue;
            }
            s = cut;
        }
        if touching {
            all.notes.push("Hull parts stand in the weightless middle. The game may then count its hollow as hull volume; keep hull parts out of the middle.".to_owned());
        }
        p.shell.faces = s.mesh("the weightless middle")?;
    }
    Ok(())
}

fn middle_of(s: &Solid) -> Vec3 {
    let (sum, n) = s.corners().fold(([0.0; 3], 0.0), |(a, n), p| (add(&a, p), n + 1.0));
    scale(&sum, 1.0 / f64::max(n, 1.0))
}

/// Whether a triangle comes within CLEAR_OF_HULL_FT of a solid that bulges, or nearly so: what of it is behind all the solid's faces.
fn reaches(s: &Solid, t: &[Vec3; 3]) -> bool {
    let mut ring = t.to_vec();
    for f in &s.faces {
        let d = dot(&s.at[f.ring[0] as usize], &f.n) + CLEAR_OF_HULL_FT;
        let off: Vec<f64> = ring.iter().map(|p| dot(p, &f.n) - d).collect();
        let mut next = vec![];
        for i in 0..ring.len() {
            let j = (i + 1) % ring.len();
            if off[i] < 0.0 {
                next.push(ring[i]);
            }
            if off[i] * off[j] < 0.0 {
                next.push(crate::vec3::lerp(&ring[i], &ring[j], off[i] / (off[i] - off[j])));
            }
        }
        ring = next;
        if ring.is_empty() {
            return false;
        }
    }
    true
}

// ------------------------------------------------------------------ the rule at a place

/// The down at a place, by an area's rule alone: what every patch is compared with. None where nobody is (a point's own center).
pub fn down_at(g: &GravityDown, floor_normal: &Vec3, at: &Vec3) -> Option<Vec3> {
    let toward = |to: &Vec3, inward: bool| {
        let d = sub(to, at);
        (length(&d) > 1e-6).then(|| scale(&unit_recip_or_zero(&d), if inward { 1.0 } else { -1.0 }))
    };
    match g {
        GravityDown::Flat { dir } => Some(unit_recip_or_zero(dir)),
        GravityDown::Point { at: c, inward } => toward(c, *inward),
        GravityDown::Line { at: c, along, inward } => {
            let z = unit_recip_or_zero(along);
            toward(&add_scaled(c, &z, dot(&sub(at, c), &z)), *inward)
        }
        GravityDown::Floor => Some(scale(&unit_recip_or_zero(floor_normal), -1.0)),
        GravityDown::Curve { frame, path, closed, inward } => toward(&nearest_on_curve(frame, path, *closed, at)?, *inward),
    }
}

/// The place on a curve nearest a point.
fn nearest_on_curve(frame: &Mat4, path: &[crate::companion::Corner], closed: bool, at: &Vec3) -> Option<Vec3> {
    use crate::build::path_frames::{col, nearest_on_path, path_at, path_steps};
    let steps = path_steps(path, closed, None);
    let d = sub(at, &col(frame, 3));
    let q = [dot(&d, &col(frame, 0)), dot(&d, &col(frame, 1))];
    let (p, _) = path_at(&steps, nearest_on_path(&steps, &q).ok()?, false).ok()?;
    Some(apply_point(frame, &[p[0], p[1], 0.0]))
}

/// Whether a room starts with crew off: where its down goes round a curve, or in more patches than costs.rs PLAYER_SPACE_PATCHES. Asked only where the
/// user hasn't set crew on it.
pub fn is_player_space(r: &RoomRecord, patches: usize) -> bool {
    r.gravity.iter().any(|g| g.on && matches!(g.down, GravityDown::Curve { .. })) || patches as f64 > super::costs::PLAYER_SPACE_PATCHES
}

/// The places in a room that must share a patch, from its seats, stations, transporters and paths, in its frame.
pub fn places_together(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<Together>, SohError> {
    let Some(r) = c.rooms.as_ref().and_then(|e| e.rooms.get(key)) else { return Ok(vec![]) };
    let to_room = invert_affine(&r.frame)?;
    let owners = owners(d, c)?;
    let s = flight_state();
    let mut graph = None;
    let mut out = vec![];
    for (id, _) in owners.iter().filter(|(_, (k, _))| k == key) {
        let Some(p) = d.parts.held(*id) else { continue };
        let Some(at) = operator_loc(p)? else { continue };
        let here = apply_point(&to_room, &at);
        let mut put = |with: &Vec3| out.push(Together { at: here, with: apply_point(&to_room, with), part: Some(*id) });
        // A transporter's pads.
        if let PartBody::Quad { suffix, .. } | PartBody::List { suffix, .. } = &p.body {
            for o in station_layout(p.ty, p.header.version, suffix).map(|l| l.pads).unwrap_or_default() {
                if let Some(b) = suffix.get(o..o + 24) {
                    let x = |k: usize| b[8 * k..8 * k + 8].try_into().map_or(f64::NAN, f64::from_be_bytes);
                    let pad = [x(0), x(1), x(2)];
                    if pad.iter().all(|x| x.is_finite()) {
                        put(&pad);
                    }
                }
            }
        }
        // The joint crew come to it from.
        if r.crew {
            if graph.is_none() {
                graph = Some(path_graph(d, s)?);
            }
            if let Some(g) = &graph {
                if let Some(n) = closest_path_node_in_graph(d, g, &at, s)? {
                    put(&g.nodes[n as usize].at);
                }
            }
        }
    }
    Ok(out)
}

/// How many walked parts a room has.
fn walked_count(d: &Design, c: &Companion, key: &Text) -> usize {
    let r = c.rooms.as_ref().and_then(|e| e.rooms.get(key));
    r.map_or(0, |r| r.parts.iter().filter(|p| p.job == OwnedJob::Walked && p.part.is_some_and(|i| d.parts.held(i).is_some_and(|q| q.ty == ROOM_VOID))).count())
}

/// The sentences a change of gravity gives: walked parts before and after, floors that stay dark, turns over 15 degrees, the hull volume before and after when it moved by more than 1%.
pub fn gravity_notes(before: &Arc<Design>, after: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<String>, SohError> {
    let Some(r) = c.rooms.as_ref().and_then(|e| e.rooms.get(key)) else { return Ok(vec![]) };
    let mut out = vec![];
    let name = &r.name;
    let now = walked_count(after, c, key);
    // Only the record after is at hand, so what the room had before is told by its groups.
    let groups: Vec<String> = r.light.iter().map(|l| l.group.to_string()).collect();
    let others: HashSet<PartId> = c.rooms.iter().flat_map(|e| e.rooms.iter()).filter(|(k, _)| *k != key).flat_map(|(_, o)| o.parts.iter().filter_map(|p| p.part)).collect();
    let was = before.parts.iter().filter(|p| p.ty == ROOM_VOID && !others.contains(&p.id) && groups.contains(&crate::build::rooms::group_text(p))).count();
    if now != was && now > 1 {
        out.push(format!("{name} is now {now} walkable parts, before {was}. The game looks through all of a ship's parts for everyone aboard each time they move, so more of them cost more."));
    }
    let turned: Vec<&GravityArea> = r.gravity.iter().filter(|g| g.on && !matches!(g.down, GravityDown::Flat { .. })).collect();
    if !turned.is_empty() {
        out.push("The game lights floors from the ship's own up, so floors that face another way stay dark until light is baked into them. Bake Room Light does that.".to_owned());
        let deg = turned.iter().map(|g| turn_deg_of(g)).fold(0.0, f64::max);
        if deg > 15.0 {
            out.push(format!("Each step from one patch to the next turns down by up to {}°. Larger turns cost the game less and may feel like walking over facets.", js_round(deg * 10.0) / 10.0));
        }
    }
    if let (Some(a), Some(b)) = (hull_volume(before)?, hull_volume(after)?) {
        if (b - a).abs() > 0.01 * a.max(1.0) {
            let n = crate::checks::problem::format_game_number;
            out.push(format!("The ship's hull volume went from {} to {} m³ with this.", n(js_round(a)), n(js_round(b))));
        }
    }
    Ok(out)
}

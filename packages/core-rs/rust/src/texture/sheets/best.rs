// SPDX-License-Identifier: MIT
//! Many faces at once, each run of them on the strip or piece that fits it best. SHEETS.md has the rules.

use super::bands::{selections, Trim, TrimKind, Trims};
use super::map_strip::{by_number, check_lay, cut_rows, flat_place, lay, meets, pieces_of, put, read_map_options, sheet_for, straight, tall_refusal, Gathered, Lay, MapStripOptions, OnSheet, Owner, Picked, PutLaid, Tall, Target, Told, FLAT, UPRIGHT};
use super::steps::Steps;
use super::trim::short;
use crate::build::fresh_look::{is_plain, CEILING, FLOOR, HULL_SLOT};
use crate::companion::{Companion, SurfaceEntry, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::header::masked_tex_index;
use crate::given::plural;
use crate::js::json::Map;
use crate::js::jsnum::{js_max, js_min};
use crate::mesh::Mesh;
use crate::model::args::{field, FromValue};
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::render::lighting::Look;
use crate::render::own_textures::is_own_textured;
use crate::texture::finish::THEME_COUNT;
use crate::texture::pack_islands::option_flag;
use crate::texture::strip_uv::{across_of, carried, first_along, Meet, StripFace};
use crate::texture::surface_state::{has_image, meshes_of, option_sources, SurfaceSources, WriteFacesChange};
use crate::texture::uv::{given_selection, resolve_selection, MeshSelection, UvSelection};
use crate::texture::uv_edits::pinned_note;
use crate::vec3::{cross, dot, length_hypot, scale, sub, Vec3};
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub fn register(makers: &mut Makers) {
    makers.own("mapToBest", |a, _| {
        let (faces, texture) = (given_selection(a.value(0)?), a.typed(1, "texture")?);
        let opts = a.value(2)?.unwrap_or_else(|| Value::Obj(Map::new()));
        let sources = if let Value::Obj(m) = &opts { option_sources(m, "opts")? } else { None };
        Ok(Arc::new(MapToBest { faces, texture, opts: BestOptions::from_value(&opts, "opts")?, sources }))
    });
}

const BEST: &str = "can't map to the best strips";

#[derive(Clone)]
pub struct BestOptions {
    /// Its flip, way of laying and cut; `turn` and `along` are the runs' own.
    pub map: MapStripOptions,
    /// The strips and pieces allowed, by id; None: all.
    pub strips: Option<Vec<Text>>,
    /// Which choice among those that fit equally well: 0 the first, and each next number another.
    pub attempt: u32,
    /// The most a strip may be stretched, either way.
    pub within: f64,
    /// A face by itself may take a strip that runs up.
    pub allow_turn: bool,
    /// Faces that show another texture stay.
    pub leave_textured: bool,
}

impl Default for BestOptions {
    fn default() -> Self {
        BestOptions { map: MapStripOptions { lay: Lay::Proportions, ..MapStripOptions::default() }, strips: None, attempt: 0, within: 1.5, allow_turn: true, leave_textured: true }
    }
}

/// `faces` of these on strip `strip`.
#[derive(Clone, PartialEq, Debug)]
pub struct StripUse {
    pub strip: Text,
    pub faces: usize,
}

#[derive(Clone)]
pub struct BestStrips {
    /// The faces it lays, as the user counts them, and on which strips.
    pub faces: usize,
    pub strips: Vec<StripUse>,
    /// The faces that nothing fits.
    pub none: Vec<UvSelection>,
    /// The faces left for their texture, and those of islands with a pinned corner.
    pub textured: usize,
    pub pinned: usize,
    /// Whether another attempt gives another choice.
    pub others: bool,
}

// ------------------------------------------------------------------ the runs

/// Faces that a strip runs over as one, the first of them first.
pub(super) struct Run {
    pub faces: Vec<usize>,
    /// The way along of the first; None for a frame, which has its own.
    pub way: Option<Vec3>,
    /// Each face's way, as carried from the first.
    ways: HashMap<usize, Vec3>,
    /// For a flat place in pieces, which is laid as one: how high it is.
    place: Option<f64>,
}

/// How much of both faces' heights the edge between them has to be, for a strip to run on over it.
const AS_HIGH_AS: f64 = 0.75;
/// An edge stands across the strip up to this cosine between it and the way along.
const ACROSS: f64 = 0.5;

fn height(f: &StripFace, a: &Vec3) -> f64 {
    let [lo, hi] = across_of(f, a).1;
    hi - lo
}

fn upright(f: &StripFace) -> bool {
    f.item.g.normal[2].abs() < UPRIGHT
}

/// The run from face `s` along `way`: on over every edge that stands across the strip, as long as the next face is about as high there. Walls
/// go on round corners; other faces while they bend by less than 60 degrees.
fn grown(all: &[StripFace], nb: &[Vec<Meet>], s: usize, way: &Vec3, free: &dyn Fn(usize) -> bool) -> Run {
    let mut ways = HashMap::from([(s, straight(&all[s], way))]);
    let mut faces = vec![s];
    let mut framed = false;
    let mut k = 0;
    while k < faces.len() {
        let i = faces[k];
        k += 1;
        let a = ways[&i];
        for m in &nb[i] {
            if !free(m.j) || ways.contains_key(&m.j) {
                continue;
            }
            let e = sub(&m.b, &m.a);
            let l = length_hypot(&e);
            let Some((next, turned)) = carried(all, i, &a, m, true).filter(|_| l > 1e-9) else { continue };
            if !turned && dot(&e, &a).abs() > ACROSS * l {
                continue;
            }
            let (f, g) = (&all[i], &all[m.j]);
            // Along its own sides, or a hull that widens would lean out of its run.
            let next = if turned { next } else { straight(g, &next) };
            let bends = dot(&f.item.g.normal, &g.item.g.normal) >= 0.5 || upright(f) && upright(g);
            let edge = dot(&e, &across_of(f, &a).0).abs();
            let [low, high] = [height(f, &a), height(g, &next)];
            // In one plane a lower face beside a higher one is a piece of the same wall, over or under an opening.
            let of = if dot(&f.item.g.normal, &g.item.g.normal) > FLAT { js_min(low, high) } else { js_max(low, high) };
            if bends && edge >= AS_HIGH_AS * of {
                framed |= turned;
                ways.insert(m.j, next);
                faces.push(m.j);
            }
        }
    }
    Run { faces, way: (!framed).then_some(*way), ways, place: None }
}

/// The run face `s` begins. A piece of a frame runs along its longest side and a wall level; one that would be alone so, and is longer the
/// other way, runs that way if it isn't alone there. Every other face runs its long way.
fn run_from(all: &[StripFace], nb: &[Vec<Meet>], s: usize, free: &dyn Fn(usize) -> bool) -> Run {
    let f = &all[s];
    let n = &f.item.g.normal;
    let long = first_along(all, s, &[s], None);
    let framed = nb[s].iter().any(|m| free(m.j) && carried(all, s, &long, m, true).is_some_and(|x| x.1));
    let first = if !framed && upright(f) {
        let a = cross(&[0.0, 0.0, 1.0], n);
        scale(&a, 1.0 / length_hypot(&a))
    } else {
        long
    };
    let run = grown(all, nb, s, &first, free);
    let other = cross(n, &first);
    if run.faces.len() == 1 && height(f, &first) > height(f, &other) {
        let more = grown(all, nb, s, &other, free);
        if more.faces.len() > 1 {
            return more;
        }
    }
    run
}

/// The flat places in pieces among the faces, each a run of its own where a strip `fits` its height.
fn places_of(all: &[StripFace], nb: &[Vec<Meet>], fits: &dyn Fn(f64) -> bool, taken: &mut [bool]) -> Vec<Run> {
    let mut seen = vec![false; all.len()];
    let mut out = vec![];
    for s in 0..all.len() {
        if std::mem::replace(&mut seen[s], true) {
            continue;
        }
        let mut faces = vec![s];
        let mut k = 0;
        while k < faces.len() {
            for m in &nb[faces[k]] {
                if !seen[m.j] && dot(&all[s].item.g.normal, &all[m.j].item.g.normal) > FLAT {
                    seen[m.j] = true;
                    faces.push(m.j);
                }
            }
            k += 1;
        }
        let Some(way) = flat_place(all, &faces) else { continue };
        let across = across_of(&all[s], &way).0;
        let [lo, hi] = faces.iter().flat_map(|i| all[*i].corners()).map(|p| dot(p, &across)).fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], y| [js_min(lo, y), js_max(hi, y)]);
        if fits(hi - lo) {
            faces.iter().for_each(|i| taken[*i] = true);
            out.push(Run { ways: faces.iter().map(|i| (*i, way)).collect(), way: Some(way), place: Some(hi - lo), faces });
        }
    }
    out
}

/// The faces in runs, each face in one: first the flat places in pieces that `fits` takes, by their height. Of the rest the largest face not in
/// a run yet begins the next, so that a bevel goes with its wall.
pub(super) fn runs_of(all: &[StripFace], nb: &[Vec<Meet>], fits: &dyn Fn(f64) -> bool) -> Vec<Run> {
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by(|a, b| all[*b].item.g.area.total_cmp(&all[*a].item.g.area).then(a.cmp(b)));
    let mut taken = vec![false; all.len()];
    let mut out = places_of(all, nb, fits, &mut taken);
    for s in order {
        if taken[s] {
            continue;
        }
        let run = run_from(all, nb, s, &|j| !taken[j]);
        run.faces.iter().for_each(|i| taken[*i] = true);
        out.push(run);
    }
    out
}

type Bounds = [Vec3; 2];

fn bounds<'a>(points: impl Iterator<Item = &'a Vec3>) -> Bounds {
    points.fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[lo, hi], p| [std::array::from_fn(|k| js_min(lo[k], p[k])), std::array::from_fn(|k| js_max(hi[k], p[k]))])
}

/// `faces` with the rest of the run each is in, across parts. The faces of parts without states go together, and those of a state by
/// themselves.
pub fn strip_run(d: &Arc<Design>, _: &Arc<Companion>, faces: &[UvSelection]) -> Result<Vec<UvSelection>, SohError> {
    let sel = resolve_selection(d, faces, "stripRun")?;
    let mut out: Vec<(Owner, Vec<u32>)> = vec![];
    // Every mesh of the ship that a run could go on over, with its box.
    let mut ship: Vec<(Owner, Arc<Mesh>, Bounds)> = vec![];
    let held = d.parts.iter().enumerate().filter(|(i, p)| d.parts.place_of(p.id) == Some(*i as u32)).map(|x| x.1);
    for p in held {
        ship.extend(meshes_of(p).into_iter().flatten().map(|(state, m)| ((p.id, state), m.clone(), bounds(m.shape.pos.view().iter()))));
    }
    let mut groups: Vec<(Option<Owner>, Vec<&MeshSelection>)> = vec![];
    for m in sel.iter().filter(|m| !m.picked.is_empty()) {
        let of = m.state.map(|_| (m.part, m.state));
        match groups.iter_mut().find(|g| g.0 == of) {
            Some(g) => g.1.push(m),
            None => groups.push((of, vec![m])),
        }
    }
    for (of, picked) in groups {
        let mut loaded: Vec<Owner> = picked.iter().map(|m| (m.part, m.state)).collect();
        let named: HashSet<(Owner, u32)> = picked.iter().flat_map(|m| m.picked.iter().map(|f| ((m.part, m.state), *f))).collect();
        loop {
            let (mut whose, mut all) = (vec![], vec![]);
            for (o, m, _) in ship.iter().filter(|x| loaded.contains(&x.0)) {
                let every: Vec<u32> = (0..m.faces()).filter(|f| crate::texture::charts::degenerate((m, *f), &crate::texture::charts::face_geom((m, *f))).is_none()).collect();
                for stored in by_number(m, &every) {
                    whose.push(*o);
                    all.push(StripFace::new(m, stored));
                }
            }
            let nb = meets(&all);
            let mut taken = vec![false; all.len()];
            let mut seeds: Vec<usize> = (0..all.len()).filter(|i| all[*i].stored.iter().any(|f| named.contains(&(whose[*i], *f)))).collect();
            seeds.sort_by(|a, b| all[*b].item.g.area.total_cmp(&all[*a].item.g.area).then(a.cmp(b)));
            let mut run: Vec<usize> = vec![];
            for s in seeds {
                if !taken[s] {
                    let r = run_from(&all, &nb, s, &|j| !taken[j]);
                    r.faces.iter().for_each(|i| taken[*i] = true);
                    run.extend(r.faces);
                }
            }
            let [lo, hi] = bounds(run.iter().flat_map(|i| all[*i].corners()));
            let near = |b: &Bounds, by: f64| (0..3).all(|k| b[1][k] >= lo[k] - by && b[0][k] <= hi[k] + by);
            let ours = |x: &&(Owner, Arc<Mesh>, Bounds)| of.map_or(x.0 .1.is_none(), |o| o == x.0) && !loaded.contains(&x.0);
            if run.is_empty() || !ship.iter().filter(ours).any(|x| near(&x.2, 0.01)) {
                out.extend(run.into_iter().map(|i| (whose[i], all[i].stored.clone())));
                break;
            }
            // Those round it at once, so that a long run takes few rounds.
            let more: Vec<Owner> = ship.iter().filter(ours).filter(|x| near(&x.2, js_max(10.0, length_hypot(&sub(&hi, &lo)) / 2.0))).map(|x| x.0).collect();
            loaded.extend(more);
        }
    }
    Ok(selections(out))
}

// ------------------------------------------------------------------ the strip for each

/// Whether a face of a part of type `ty` shows nothing the user chose: this sheet already, a default texture without paint, or Drydock's Plain.
/// A station's screen shows the game's picture there, and stays.
fn is_free(d: &Design, sheet: &Trims, ty: u8, attr: &[u8]) -> bool {
    let Ok(a) = decode_face_attr(attr) else { return false };
    let slot = masked_tex_index(a.tex_index);
    if sheet.t.place.is_some_and(|p| p.slot == u16::from(slot)) || is_plain(&a) {
        return true;
    }
    let slots = &d.head.header.slots;
    let default = if slot <= HULL_SLOT { !has_image(&slots[usize::from(slot)]) } else { [&FLOOR, &CEILING].iter().any(|p| p.shows_on(d, slot)) };
    default && !is_own_textured(ty, &Look::Flight) && a.paint.is_none() && a.color_theme.is_none_or(|t| t >= THEME_COUNT)
}

/// A run and the strip it goes on.
struct Laid {
    of: Option<Owner>,
    picked: Vec<Picked>,
    at: usize,
    way: Option<Vec3>,
}

struct Plan {
    entry: Arc<SurfaceEntry>,
    sheet: Trims,
    runs: Vec<Laid>,
    none: Vec<Picked>,
    /// The largest height among those.
    tallest: f64,
    all: Gathered,
    textured: usize,
    others: bool,
    left: Option<String>,
}

/// Strips that need this much more stretching than the best one fit as well as it.
const AS_WELL: f64 = 1.1;
/// A flat place in pieces may take a strip stretched this much more than the rest: in one size it looks better than in as many as it has pieces.
const MORE_FOR_PLACE: f64 = 1.5;
/// Runs whose heights differ by less than this, on walls, on floors or on ceilings, are laid alike.
const ALIKE: f64 = 1.05;

/// Whether a face is a floor, a ceiling or a wall: 1, -1, 0.
fn facing(f: &StripFace) -> i8 {
    if upright(f) { 0 } else if f.item.g.normal[2] > 0.0 { 1 } else { -1 }
}

/// A number for a run that stays the same for the same faces, by which the choice among equals differs from run to run.
fn chance(x: &Picked) -> u64 {
    let of = [u64::from(x.of.0 .0), x.of.1.map_or(0, |s| u64::from(s.0) + 1), u64::from(x.face.stored[0])];
    let mixed = of.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, v| (h ^ v).wrapping_mul(0x0000_0100_0000_01b3));
    (mixed ^ (mixed >> 29)).wrapping_mul(0xbf58_476d_1ce4_e5b9) >> 33
}

/// How far a strip has to be stretched to go on something, as the logarithm of the factor, either way.
fn stretch(ft: f64, strip_ft: f64) -> f64 {
    (ft / strip_ft).ln().abs()
}

fn plan(d: &Arc<Design>, c: &Arc<Companion>, faces: &[UvSelection], texture: &Text, o: &BestOptions) -> Result<Plan, SohError> {
    let refuse = |why: String| SohError::new(format!("{BEST}: {why}. Nothing was changed."));
    let (entry, sheet) = sheet_for(d, c, texture, BEST)?;
    if let Some(why) = sheet.trouble() {
        return Err(refuse(why));
    }
    if sheet.px_per_ft.is_none() {
        return Err(refuse(format!("Drydock doesn't know how many px of {} make a foot, so it can't tell which strip fits. Set it with the strips first", sheet.t.name)));
    }
    if let Some(id) = o.strips.iter().flatten().find(|id| sheet.find(id).is_none()) {
        return Err(refuse(format!("{} has no strip {id}", sheet.t.name)));
    }
    let may: Vec<usize> = (0..sheet.all.len()).filter(|i| sheet.all[*i].kind != TrimKind::Pictures && o.strips.as_ref().is_none_or(|l| l.contains(&sheet.all[*i].id))).collect();
    if may.is_empty() {
        return Err(refuse(format!("none of the strips allowed of {} takes faces", sheet.t.name)));
    }
    let mut sel = resolve_selection(d, faces, BEST)?;
    let mut textured = 0;
    if o.leave_textured {
        for m in &mut sel {
            let was = by_number(&m.faces, &m.picked);
            let ty = d.parts.held(m.part).map_or(0, |p| p.ty);
            let (free, not): (Vec<_>, Vec<_>) = was.into_iter().partition(|l| l.iter().all(|f| is_free(d, &sheet, ty, m.faces.attr(*f))));
            textured += not.len();
            m.picked = free.into_iter().flatten().collect();
        }
    }
    let left = super::map_strip::skipped_note(&sel);
    let all = Gathered::of(d, &sel, c)?;
    let on = OnSheet::of(d, &sheet, &all.stored())?;
    let mut out = Plan { entry, runs: vec![], none: vec![], tallest: 0.0, textured, others: false, left, all: Gathered { groups: vec![], kept: all.kept }, sheet };
    let most = o.within.ln() + 1e-9;
    let heights: Vec<f64> = may.iter().map(|at| &out.sheet.all[*at]).filter(|s| s.kind == TrimKind::Strip).map(|s| s.height).collect();
    let for_place = |h: f64| heights.iter().any(|s| stretch(h, *s) <= most + MORE_FOR_PLACE.ln());
    // What runs took, by what they face and their height, before any other attempt.
    let mut took: Vec<(i8, f64, usize)> = vec![];
    for (of, picked) in &all.groups {
        let faces: Vec<StripFace> = picked.iter().map(|x| x.face.clone()).collect();
        let nb = meets(&faces);
        for run in runs_of(&faces, &nb, &for_place) {
            let first = run.faces[0];
            let area = |i: &usize| faces[*i].item.g.area;
            // A strip in proportion is as large as the highest face makes it; stretched, each face has its own.
            let high = |ways: &HashMap<usize, Vec3>| {
                let h = |i: &usize| height(&faces[*i], &ways[i]);
                if o.map.lay == Lay::Fit { run.faces.iter().map(|i| area(i) * h(i)).sum::<f64>() / run.faces.iter().map(area).sum::<f64>() } else { run.faces.iter().map(h).fold(0.0, js_max) }
            };
            let n = faces[first].item.g.normal;
            let flat = run.way.filter(|_| run.faces.iter().all(|i| dot(&faces[*i].item.g.normal, &n) > 0.9998));
            // On one flat place both sides are known, and by itself it may be turned.
            let wide = |a: &Vec3| {
                let [lo, hi] = run.faces.iter().flat_map(|i| faces[*i].corners()).map(|p| dot(p, a)).fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], x| [js_min(lo, x), js_max(hi, x)]);
                hi - lo
            };
            let most = most + if run.place.is_some() { MORE_FOR_PLACE.ln() } else { 0.0 };
            let mut ways: Vec<(Option<Vec3>, f64, Option<f64>, f64)> = vec![(run.way, run.place.unwrap_or_else(|| high(&run.ways)), flat.map(|a| wide(&a)), 0.0)];
            if let (Some(a), 1, true) = (run.way, run.faces.len(), o.allow_turn) {
                let b = cross(&n, &a);
                // As it is before turned, where both fit.
                ways.push((Some(b), wide(&a), Some(wide(&b)), 0.02));
            }
            let fit = |s: &Trim, (_, h, w, more): &(Option<Vec3>, f64, Option<f64>, f64)| {
                let up = stretch(*h, s.height);
                match (s.kind, w) {
                    (TrimKind::Strip, _) => up + more,
                    (_, Some(w)) => js_max(up, stretch(*w, s.rect[2] / out.sheet.size[0] * s.repeat)) + more,
                    _ => f64::INFINITY,
                }
            };
            // A strip isn't made larger at true size, so one lower than the run doesn't go on it uncut.
            let low = |s: &Trim, h: f64| o.map.lay == Lay::True && (!o.map.cut || s.kind == TrimKind::Piece) && h > s.height * 1.01;
            let mut fits: Vec<(f64, usize, usize)> = vec![];
            for at in &may {
                let s = &out.sheet.all[*at];
                let best = (0..ways.len()).filter(|k| !low(s, ways[*k].1)).map(|k| (fit(s, &ways[k]), k)).filter(|x| x.0 <= most + ways[x.1].3).min_by(|a, b| a.0.total_cmp(&b.0));
                fits.extend(best.map(|(x, k)| (x, *at, k)));
            }
            let its = || run.faces.iter().map(|i| picked[*i].clone());
            let Some(least) = fits.iter().map(|x| x.0).min_by(f64::total_cmp) else {
                out.tallest = js_max(out.tallest, ways[0].1);
                out.none.extend(its());
                continue;
            };
            fits.retain(|x| x.0 <= least + AS_WELL.ln());
            out.others |= fits.len() > 1;
            // The one a neighbor has comes first, then the one that runs like it have, else one by chance; each next attempt takes the next.
            let next_to = || {
                let near = on.near(*of, &run.faces.iter().map(|i| &faces[*i]).collect::<Vec<_>>());
                let both: Vec<StripFace> = run.faces.iter().map(|i| faces[*i].clone()).chain(near.iter().map(|x| x.0.clone())).collect();
                let n = run.faces.len();
                let met = if near.is_empty() { vec![] } else { meets(&both) };
                let beside = met.iter().take(n).enumerate().flat_map(|(k, l)| l.iter().filter(|m| m.j >= n).map(move |m| (k, *m)));
                let mut across = beside.filter(|(k, m)| {
                    let e = sub(&m.b, &m.a);
                    dot(&e, &run.ways[&run.faces[*k]]).abs() <= ACROSS * length_hypot(&e)
                });
                across.find_map(|(_, m)| fits.iter().position(|x| x.1 == near[m.j - n].1))
            };
            let (face, h) = (facing(&faces[first]), ways[0].1);
            let alike = || took.iter().find(|t| t.0 == face && (t.1 / h).ln().abs() < ALIKE.ln()).and_then(|t| fits.iter().position(|x| x.1 == t.2));
            let start = if fits.len() == 1 { 0 } else { next_to().or_else(alike).unwrap_or_else(|| (chance(&picked[first]) % fits.len() as u64) as usize) };
            took.push((face, h, fits[start].1));
            let (_, at, k) = fits[(start + o.attempt as usize) % fits.len()];
            out.runs.push(Laid { of: *of, picked: its().collect(), at, way: ways[k].0 });
        }
    }
    out.all = all;
    Ok(out)
}

/// What mapToBest with the same arguments does.
pub fn best_strips(d: &Arc<Design>, c: &Arc<Companion>, faces: &[UvSelection], texture: &Text, o: &BestOptions) -> Result<BestStrips, SohError> {
    let p = plan(d, c, faces, texture, o)?;
    Ok(BestStrips {
        faces: p.runs.iter().map(|r| r.picked.len()).sum(),
        strips: p.uses(),
        none: selections(p.none.iter().map(|x| (x.of, x.face.stored.clone()))),
        textured: p.textured,
        pinned: p.all.kept,
        others: p.others,
    })
}

impl Plan {
    fn uses(&self) -> Vec<StripUse> {
        let mut n = vec![0; self.sheet.all.len()];
        self.runs.iter().for_each(|r| n[r.at] += r.picked.len());
        self.sheet.all.iter().zip(n).filter(|x| x.1 > 0).map(|(s, faces)| StripUse { strip: s.id.clone(), faces }).collect()
    }

    fn lay(&self, on: &OnSheet, o: &BestOptions, told: &mut Told) -> Vec<(usize, Vec<Tall>, Vec<WriteFacesChange>)> {
        let one = |(i, r): (usize, &Laid)| {
            let laid = lay(&Target { sheet: &self.sheet, at: r.at }, on, r.of, &r.picked, r.way.as_ref(), &o.map, told);
            (i, std::mem::take(&mut told.tall), laid)
        };
        self.runs.iter().enumerate().map(one).collect()
    }

    fn notes(&self, o: &BestOptions) -> Vec<String> {
        let (uses, faces) = (self.uses(), self.runs.iter().map(|r| r.picked.len()).sum::<usize>());
        let mut out = vec![format!("{} laid on {} of {}.", plural(faces as f64, "face", "faces"), plural(uses.len() as f64, "strip", "strips"), self.sheet.t.name)];
        if !self.none.is_empty() {
            let one = self.none.len() == 1;
            out.push(format!(
                "{} no strip and stayed as {}, as each would have to be more than {} times as large or as small. {} a texture that repeats, up to {} ft high as {}.",
                plural(self.none.len() as f64, "face fits", "faces fit"), if one { "it was" } else { "they were" }, short(o.within), if one { "It wants" } else { "They want" }, short(self.tallest), if one { "it is" } else { "they are" }
            ));
        }
        if self.textured > 0 {
            out.push(format!("{} another texture and stayed. leaveTextured: false lays them too.", plural(self.textured as f64, "face has", "faces have")));
        }
        out.extend((self.all.kept > 0).then(|| pinned_note(self.all.kept)));
        out.extend(self.left.clone());
        out
    }
}

/// mapToBest(faces, texture, opts?): each run of faces laid on the strip or piece of `texture` that fits it best, as one step.
pub struct MapToBest {
    pub faces: Vec<UvSelection>,
    pub texture: Text,
    pub opts: BestOptions,
    /// PNGs by texture id, for a picture that is on no slot yet.
    pub sources: Option<SurfaceSources>,
}

impl Op for MapToBest {
    fn label(&self) -> String {
        "Map to best strips".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c, o) = (before.design(), before.companion(), &self.opts);
        let mut p = plan(d, c, &self.faces, &self.texture, o)?;
        if p.runs.is_empty() {
            let why = p.notes(o).into_iter().skip(1).collect::<Vec<_>>().join(" ");
            return Err(SohError::new(format!("{BEST}: there is no face to lay. {why}{}Nothing was changed.", if why.is_empty() { "" } else { " " })));
        }
        for r in &p.runs {
            check_lay(&Target { sheet: &p.sheet, at: r.at }, &o.map, BEST)?;
        }
        let said = p.notes(o);
        let mut told = Told::default();
        let laid = p.lay(&OnSheet::of(d, &p.sheet, &p.all.stored())?, o, &mut told);
        let high: Vec<(&Tall, f64)> = laid.iter().flat_map(|(i, tall, _)| tall.iter().map(|x| (x, p.sheet.all[p.runs[*i].at].height))).collect();
        if high.is_empty() {
            let laid = laid.into_iter().flat_map(|x| x.2).collect();
            return put(d, c, &p.entry, &p.sheet.t, laid, said, self.sources.as_ref());
        }
        if !o.map.cut {
            let (i, tall, _) = laid.iter().find(|x| !x.1.is_empty()).ok_or_else(|| SohError::arg("no face is too tall"))?;
            return Err(tall_refusal(&Target { sheet: &p.sheet, at: p.runs[*i].at }, &o.map, tall, BEST));
        }
        let mut steps = Steps::begin(before);
        cut_rows(&mut steps, &high, BEST)?;
        let now = steps.state().design().clone();
        for r in &mut p.runs {
            r.picked = pieces_of(&now, &r.picked, &told.ways)?;
        }
        let skip = p.runs.iter().flat_map(|r| &r.picked).flat_map(|x| x.face.stored.iter().map(|f| (x.of, *f))).collect();
        let laid = p.lay(&OnSheet::of(&now, &p.sheet, &skip)?, o, &mut Told::default());
        steps.run(Arc::new(PutLaid { texture: self.texture.clone(), laid: laid.into_iter().flat_map(|x| x.2).collect(), said, sources: self.sources.clone() }))?;
        Ok(steps.finish())
    }
}

impl FromValue for BestOptions {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let bad = |why: &str| SohError::new(format!("{BEST}: {why}. Nothing was changed."));
        let Value::Obj(m) = v else { return Err(bad("the options are { strips?, attempt?, within?, allowTurn?, leaveTextured?, flip?, lay?, from?, cut? }")) };
        let m: &Map = m;
        let mut map = read_map_options(m, BEST)?;
        if field(m, "lay").is_none() {
            map.lay = Lay::Proportions;
        }
        if map.scale.is_some() {
            return Err(bad("lay is 'proportions', 'fit' or 'true' here, as each run has its own size"));
        }
        if field(m, "turn").is_some() || field(m, "along").is_some() {
            return Err(bad("each run has its own way along, so along and turn aren't for this. Give allowTurn: false to keep every strip level"));
        }
        let number = |k: &str, lo: f64, hi: f64| field(m, k).map(|v| if let Value::Num(x) = v { Some(*x).filter(|x| (lo..=hi).contains(x)) } else { None });
        let whole = BestOptions::default();
        Ok(BestOptions {
            map,
            strips: field(m, "strips").map(|v| if let Value::List(l) = v { l.iter().map(|v| Text::from_value(v, "strips")).collect::<Result<Vec<_>, _>>() } else { Err(bad("strips is a list of the ids of strips and pieces")) }).transpose()?,
            attempt: number("attempt", 0.0, 4e9).map(|x| x.filter(|x| x.fract() == 0.0).ok_or_else(|| bad("attempt is a whole number from 0"))).transpose()?.unwrap_or(0.0) as u32,
            within: number("within", 1.0, 100.0).map(|x| x.ok_or_else(|| bad("within is the most a strip may be stretched, from 1"))).transpose()?.unwrap_or(whole.within),
            allow_turn: option_flag(m, "allowTurn", BEST)?.unwrap_or(whole.allow_turn),
            leave_textured: option_flag(m, "leaveTextured", BEST)?.unwrap_or(whole.leave_textured),
        })
    }
}

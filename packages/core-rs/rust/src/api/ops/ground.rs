// SPDX-License-Identifier: MIT
//! The world and its ground as the page draws them (preview/world.rs, preview/ground.rs; PLANET.md there). `preview.tiles` needs no run: the ground has a thread and a core of its own, which makes the run's world anew of the two numbers that
//! world was made of (`World::made`), so that no tick waits for a tile. `preview.ground` (preview.rs) is the old way, asked of the run, while `world::PLANET` is off.

use super::ops;
use crate::api::plain_out::{plain, Plain};
use crate::format::errors::SohError;
use crate::format::view::{num, object, text};
use crate::ops::Ops;
use crate::preview::ground::cuts;
use crate::preview::land_look::{ground_look, peak, GroundLook};
use crate::preview::outside::Setting;
use crate::preview::world::{Globe, World, PLANET};
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops, "preview.tiles" => tiles_of);
}

/// `World::ground_for` in the world made of `setting` and `lowest` (`PreviewWorld.made`). The rest as in `GroundAsk`.
pub struct TilesAsk {
    pub setting: Setting,
    pub lowest: f64,
    pub eye: Vec3,
    pub have: Arc<[u32]>,
    pub most: u32,
}
/// `ground::Drawn`. `show`: key and cut of each tile. `made`: the new ones' keys, whose patches follow in that order, laid flat. `wet`: those of them, by their place in `made`, that have a `sea`. `lies` or `corners` is empty, by the land. `cuts`: `ground::cuts` for a page that has nothing yet. `points`: how many each of `made` has. `parts`: four numbers for each part of the tiles that have faces of their own, `made`'s place, sides, cut and length, in the order of `faces`.
pub struct GroundOut {
    pub show: Arc<[u32]>,
    pub made: Arc<[u32]>,
    pub at: Arc<[f64]>,
    pub ground: Arc<[f32]>,
    pub normal: Arc<[f32]>,
    pub uv: Arc<[f32]>,
    pub lies: Arc<[f32]>,
    pub corners: Arc<[f32]>,
    pub wet: Arc<[u32]>,
    pub sea: Arc<[f32]>,
    pub points: Arc<[u32]>,
    pub parts: Arc<[u32]>,
    pub faces: Arc<[u16]>,
    pub cuts: Arc<[u16]>,
    pub more: bool,
}
plain! {
    TilesAsk { setting, lowest, eye, have, most }
    GroundOut { show, made, at, ground, normal, uv, lies, corners, wet, sea, points, parts, faces, cuts, more }
}

/// Making the world costs next to nothing after the first time: its lands are kept (`Terrain::of`).
fn tiles_of(a: TilesAsk) -> Result<GroundOut, SohError> {
    if !a.lowest.is_finite() || !a.eye.iter().all(|x| x.is_finite()) {
        return Err(SohError::arg("preview.tiles takes the numbers a world was made of and an eye in its frame"));
    }
    Ok(tiles(&World::of(a.setting, a.lowest), &a.eye, &a.have, a.most))
}

pub(super) fn tiles(world: &World, eye: &Vec3, have: &[u32], most: u32) -> GroundOut {
    let d = world.ground_for(eye, have, most as usize);
    let patches = || d.made.iter().map(|m| &m.1);
    let wet: Vec<u32> = (0u32..).zip(patches()).filter(|(_, p)| !p.sea.is_empty()).map(|(k, _)| k).collect();
    GroundOut {
        show: d.show.iter().flat_map(|(t, cut)| [t.key(), u32::from(*cut)]).collect(),
        made: d.made.iter().map(|m| m.0.key()).collect(),
        at: patches().flat_map(|p| p.at).collect(),
        ground: patches().flat_map(|p| p.ground.concat()).collect(),
        normal: patches().flat_map(|p| p.normal.concat()).collect(),
        uv: patches().flat_map(|p| p.uv.concat()).collect(),
        lies: patches().flat_map(|p| p.lies.iter().copied()).collect(),
        corners: patches().flat_map(|p| p.corners.concat()).collect(),
        wet: wet.into(),
        sea: patches().flat_map(|p| p.sea.concat()).collect(),
        points: patches().map(|p| p.ground.len() as u32).collect(),
        parts: (0u32..).zip(patches()).flat_map(|(k, p)| p.parts.iter().flat_map(move |q| [k, u32::from(q.sides), u32::from(q.cut), q.long])).collect(),
        faces: patches().flat_map(|p| p.faces.iter().copied()).collect(),
        cuts: if have.is_empty() { cuts().into() } else { Arc::new([]) },
        more: d.more,
    }
}

/// The page's own, for both planets, until it is on (flying.ts AIR).
fn color(g: &Globe) -> [u8; 3] {
    g.terrain.map_or([195, 225, 255], |t| t.of.air_color)
}

/// `PreviewGroundLook` of ops.ts.
fn look(l: &GroundLook, peak: f32) -> Value {
    let numbers = |x: &[f32]| Value::List(x.iter().map(|x| num(f64::from(*x))).collect());
    let colors = |c: &[[f32; 3]; 5]| Value::List(c.iter().map(|c| numbers(c)).collect());
    let sea = l.sea.map_or(Value::Null, |s| object([("tint", numbers(&s.tint)), ("shallow", numbers(&s.shallow)), ("deep", numbers(&s.deep)), ("overFt", num(f64::from(s.over_ft)))]));
    object([
        ("pictures", Value::List(l.pictures.map(text).into())),
        ("mean", colors(&l.mean)),
        ("palette", colors(&l.palette)),
        ("strength", num(f64::from(l.strength))),
        ("dry", num(f64::from(l.dry))),
        ("bands", numbers(&[l.bands.coast, l.bands.lowland, l.bands.midland])),
        ("peak", num(f64::from(peak))),
        ("sea", sea),
    ])
}

/// `PreviewWorld` of ops.ts.
pub(super) fn world(w: &World) -> Value {
    let numbers = |x: &[f64]| Value::List(x.iter().map(|x| num(*x)).collect());
    let stars = w.stars.iter().map(|s| object([("name", text(s.name)), ("middle", numbers(&s.middle)), ("radius", num(s.radius)), ("color", numbers(&s.color.map(f64::from)))]));
    let globes = w.globes.iter().map(|g| {
        let round = g.round.map(|k| num(k as f64)).unwrap_or(Value::Null);
        object([("name", text(g.name)), ("star", num(g.star as f64)), ("round", round), ("middle", numbers(&g.middle)), ("own", numbers(&g.own)), ("radius", num(g.radius)), ("air", num(g.air)), ("sea", g.sea.out()), ("pictures", Value::List(g.pictures().map(text).into())), ("airColor", numbers(&color(g).map(f64::from))), ("water", num(f64::from(g.terrain.map_or(0, |t| t.of.water)))), ("look", g.terrain.map_or(Value::Null, |t| look(&ground_look(t.of), peak(t))))])
    });
    object([("stars", Value::List(stars.collect())), ("globes", Value::List(globes.collect())), ("start", numbers(&w.start)), ("planet", PLANET.out()), ("made", object([("setting", w.made.0.out()), ("lowest", num(w.made.1))]))])
}

// SPDX-License-Identifier: MIT
//! Draws a mask worked out from the ship's shape (companion/shape_mask.rs has the recipe): a byte a texel, 255 where the
//! layer shows. Each texel is taken to its place on the ship, as a gradient's is, and every rule is asked there, in feet.
//! No light and no occlusion comes into it: a rule by corners knows how far a corner is, not how dark it would be.
//!
//! A texel that several faces show (a mirrored half, a repeating picture) has one place: that of the first face in part
//! order, the same one a gradient goes by. The edit that sets such a mask says so.
//!
//! The work goes in slices (`step`), so that a host with a user waiting can stop between two. What is drawn for a 2048 x 2048
//! sheet on a ship of 45,000 triangles is expected (reckoned, never measured) to take 0.5 s for the ship's edges, 0.7 s for
//! the faces' texels, as for any mask of faces, and 1 to 2 s for the texels. The edges are kept while the ship's shape
//! stays, and the texels are drawn again only when something the mask can reach has moved.

use super::creases::{creases, Crease};
use super::flatten::{named_faces, nearest, owners_of, texels_of_faces, SheetTri, Tris};
use super::sha256::hex;
use crate::build::hull::kernel::TriGrid;
use crate::build::rooms::num_setting;
use crate::checks::geometry_checks::room_void_gravity_up;
use crate::companion::shape_mask::{write_shape_mask, MaskBy, MaskHow, MaskOver, MaskToward, ShapeMask};
use crate::companion::{IdMap, MeshRef, OverlayMode, SurfaceEntry, SurfaceTexture};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::ROOM_VOID;
use crate::geometry::obstruction::live_of;
use crate::geometry::rasterise::tri_normal;
use crate::geometry::voids::is_inside_stored_faces;
use crate::js::json::stringify;
use crate::js::jsmath::acos;
use crate::mesh::Mesh;
use crate::model::state_parts::G_ARTIFICIAL;
use crate::texture::noise::{Noise, OCTAVES};
use crate::vec3::{add_scaled, box_of, distance, distance2_to_segment, dot, length, scale, sub, unit_recip_or_zero, Bounds, Vec2, Vec3};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

/// Adds the edits this file brings: none.
pub fn register(_: &mut crate::planned::Makers) {}

/// A block's side in texels: what lies near is looked up once for each block and face.
const BLOCK: usize = 16;
/// How many texels a slice draws, about.
const SLICE_TEXELS: usize = 1 << 17;
/// How far a texel past a face's border may be from the face, in texels: the gutter, and a little.
const PAST_PX: f64 = 9.0;
/// The side of the small picture that `coverage` and `shares_texels` look at.
const SMALL_PX: f64 = 256.0;
/// How far a face looks for the room it is in, in feet.
const ROOM_FT: f64 = 3.0;

/// The edges one rule goes by.
struct Edges {
    all: Vec<Crease>,
    grid: TriGrid,
    reach: f64,
    fade: f64,
}

/// Everything a mask's texels are drawn from.
pub(super) struct Plan {
    size: [u32; 2],
    tris: Tris,
    mask: ShapeMask,
    /// Whether the mask names each triangle's face, for a rule by faces.
    named: Option<Vec<bool>>,
    /// By rule; None for one that isn't by edges.
    edges: Vec<Option<Edges>>,
    /// The way up and the floor's height that way, in the room of each triangle; for a rule over the floor.
    floors: Option<Vec<Option<(Vec3, f64)>>>,
    /// What the texels' owners are known by.
    owners: String,
    /// A hash of all that a texel can come out by.
    pub key: String,
    /// Borders are softened over a texel, so that a hard one has no steps.
    smooth: bool,
}

// ------------------------------------------------------------------ what there is near the sheet

/// Whether an edge counts on a face of mesh `on`: a door's faces in one state don't take the edges of another.
fn counts_on(c: &Crease, on: &MeshRef) -> bool {
    c.on == *on || (c.main && c.on.part != on.part)
}

/// The least and the most of some numbers beside one another.
fn grown(lo: Vec3, hi: Vec3, by: f64) -> (Vec3, Vec3) {
    (lo.map(|x| x - by), hi.map(|x| x + by))
}

fn grid_of(l: &[Crease]) -> TriGrid {
    TriGrid::new(&l.iter().map(|c| [c.a, c.b, c.b]).collect::<Vec<_>>())
}

/// The rooms' walked spaces, each with its way up and its floor's height that way.
struct Rooms(Vec<(Arc<Mesh>, Bounds, Vec3, f64)>);

impl Rooms {
    fn of(d: &Arc<Design>) -> Result<Rooms, SohError> {
        let mut out = vec![];
        for p in live_of(d, &[ROOM_VOID]) {
            let Some(m) = p.meshes().next() else { continue };
            let Some(b) = box_of(m.shape.pos.view().iter()) else { continue };
            let up = if num_setting(p, "gravity") == Some(f64::from(G_ARTIFICIAL)) { unit_recip_or_zero(&room_void_gravity_up(d, p.id)?) } else { [0.0, 0.0, 1.0] };
            let floor = m.shape.pos.view().iter().map(|v| dot(&up, v)).fold(f64::INFINITY, f64::min);
            out.push((m.clone(), b, up, floor));
        }
        Ok(Rooms(out))
    }

    /// The room a face is in: the one before it, or, for a wall that stands off its room's space, the nearest it looks to.
    fn at(&self, p: &Vec3, n: &Vec3) -> Option<(Vec3, f64)> {
        let ahead = |off: f64| add_scaled(p, n, off);
        let holds = |q: &Vec3| self.0.iter().find(|x| (0..3).all(|k| q[k] >= x.1.min[k] && q[k] <= x.1.max[k]) && is_inside_stored_faces(&x.0, q));
        if let Some(x) = [0.1, 0.5, 1.0, 2.0].into_iter().find_map(|off| holds(&ahead(off))) {
            return Some((x.2, x.3));
        }
        let far = |q: &Vec3, b: &Bounds| length(&std::array::from_fn(|k| (b.min[k] - q[k]).max(q[k] - b.max[k]).max(0.0)));
        let near = self.0.iter().map(|x| (far(p, &x.1), x)).filter(|(l, x)| *l <= ROOM_FT && far(&ahead(0.1), &x.1) <= *l);
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, x)| (x.2, x.3))
    }
}

fn centroid(t: &[Vec3; 3]) -> Vec3 {
    [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0)
}

// ------------------------------------------------------------------ the plan

/// A plan kept, and what it was made for.
struct Kept {
    of: Weak<Design>,
    tris: Tris,
    overlays: Option<Arc<IdMap<OverlayMode>>>,
    mask: ShapeMask,
    plan: Arc<Plan>,
}

/// The plans of the last design asked about: a mask drawn in slices, or asked about twice, plans once.
static KEPT: Mutex<Vec<Kept>> = Mutex::new(vec![]);
const PLANS: usize = 8;

/// Mask `mask` over the triangles `tris` of a texture, on a picture of `size`.
pub(super) fn plan(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, size: [u32; 2], tris: &Tris, mask: &ShapeMask) -> Result<Arc<Plan>, SohError> {
    let of = Arc::downgrade(d);
    let same_marks = |a: &Option<Arc<IdMap<OverlayMode>>>| match (a, &entry.overlays) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    };
    let lock = || KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(k) = lock().iter().find(|k| k.of.ptr_eq(&of) && Arc::ptr_eq(&k.tris, tris) && same_marks(&k.overlays) && k.mask == *mask) {
        return Ok(k.plan.clone());
    }
    let plan = Arc::new(plan_now(d, entry, size, tris, mask, true)?);
    let mut all = lock();
    all.retain(|k| k.of.ptr_eq(&of));
    if all.len() >= PLANS {
        all.remove(0);
    }
    all.push(Kept { of, tris: tris.clone(), overlays: entry.overlays.clone(), mask: mask.clone(), plan: plan.clone() });
    Ok(plan)
}

fn plan_now(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, size: [u32; 2], tris: &Tris, mask: &ShapeMask, smooth: bool) -> Result<Plan, SohError> {
    let named = mask.faces.as_ref().map(|f| tris.named(f));
    let reach = mask.rules.iter().fold(0.0, |r: f64, x| if let MaskBy::Edge { within, .. } = x.by { r.max(within) } else { r });
    let around = box_of(tris.iter().flat_map(|t| &t.at)).filter(|_| reach > 0.0);
    let found = match &around {
        None => Arc::default(),
        Some(b) => {
            // In steps of twice as far, so that a slider that is dragged doesn't find the edges anew each time.
            let mut far = 1.0;
            while far < reach {
                far *= 2.0;
            }
            let (min, max) = grown(b.min, b.max, far);
            creases(d, entry, &Bounds { min, max })?
        }
    };
    let faces = around.map(|_| TriGrid::new(&tris.iter().map(|t| t.at).collect::<Vec<_>>()));
    let edges = mask.rules.iter().map(|r| {
        let (MaskBy::Edge { outer, within, fade, sharper }, Some(faces)) = (r.by, &faces) else { return None };
        let reaches = |c: &Crease| {
            let (lo, hi) = grown([0, 1, 2].map(|k| c.a[k].min(c.b[k])), [0, 1, 2].map(|k| c.a[k].max(c.b[k])), within);
            faces.near(&lo, &hi).into_iter().any(|t| counts_on(c, &tris[t as usize].on))
        };
        let all: Vec<Crease> = found.iter().filter(|c| c.outer == outer && c.turn > sharper && reaches(c)).cloned().collect();
        Some(Edges { grid: grid_of(&all), all, reach: within, fade })
    });
    let edges: Vec<Option<Edges>> = edges.collect();
    let floors = if mask.rules.iter().any(|r| matches!(r.by, MaskBy::Height { over: MaskOver::Floor, .. })) {
        let rooms = Rooms::of(d)?;
        Some(tris.iter().map(|t| rooms.at(&centroid(&t.at), &tri_normal(&t.at))).collect::<Vec<_>>())
    } else {
        None
    };

    // Everything a texel can come out by, so that the same hash means the same texels.
    let bits: String = named.iter().flatten().map(|on| if *on { '1' } else { '0' }).collect();
    let owners = {
        let mut h = tris.mask_head(size);
        h.add_text(&bits);
        hex(&h.digest())
    };
    let mut h = tris.gradient_head(size);
    let mut put = |l: &[f64]| l.iter().for_each(|x| h.add(&x.to_bits().to_le_bytes()));
    for e in edges.iter().flatten() {
        put(&[e.all.len() as f64]);
        for c in &e.all {
            [&c.a, &c.b, &c.wings[0].along, &c.wings[0].n, &c.wings[1].along, &c.wings[1].n].into_iter().for_each(|v| put(v));
            // Which faces it counts on.
            put(&[f64::from(c.on.part.0), c.on.state.map_or(-1.0, |s| f64::from(s.0)), f64::from(u8::from(c.main))]);
        }
    }
    for f in floors.iter().flatten() {
        match f {
            Some((up, at)) => put(&[up[0], up[1], up[2], *at]),
            None => put(&[f64::INFINITY]),
        }
    }
    if mask.rules.iter().any(|r| matches!(r.by, MaskBy::Facing { .. })) {
        tris.iter().flat_map(|t| &t.n).for_each(|n| put(n));
    }
    if edges.iter().any(Option::is_some) {
        tris.iter().for_each(|t| put(&[f64::from(t.on.part.0), t.on.state.map_or(-1.0, |s| f64::from(s.0))]));
    }
    h.add_text(&stringify(&write_shape_mask(&ShapeMask { faces: None, ..mask.clone() }), None));
    h.add_text(&bits);
    Ok(Plan { size, tris: tris.clone(), mask: mask.clone(), named, edges, floors, owners, key: hex(&h.digest()), smooth })
}

// ------------------------------------------------------------------ whose each texel is

/// Which triangle each texel belongs to (its place plus 1, 0 for none), and the repeat of the picture it was found on.
struct Owners {
    own: Vec<i32>,
    /// Two a texel; left out when no face goes past the picture's edge.
    over: Option<Vec<i32>>,
}

impl Owners {
    fn bytes(&self) -> usize {
        4 * (self.own.len() + self.over.as_ref().map_or(0, Vec::len))
    }
}

/// The owners last worked out, the longest unused first: the masks of one stack mostly share them, and two textures asked about in turn
/// each find theirs. OWNERS_BYTES at most are kept, and the last ones always.
static OWNERS: Mutex<Vec<(String, Arc<Owners>)>> = Mutex::new(vec![]);
const OWNERS_BYTES: usize = 64 * 1024 * 1024;

fn owners(p: &Plan) -> Arc<Owners> {
    let lock = || OWNERS.lock().unwrap_or_else(PoisonError::into_inner);
    let keep = |o: &Arc<Owners>| {
        let mut all = lock();
        all.retain(|(k, _)| *k != p.owners);
        all.push((p.owners.clone(), o.clone()));
        let mut bytes: usize = all.iter().map(|(_, o)| o.bytes()).sum();
        while bytes > OWNERS_BYTES && all.len() > 1 {
            bytes -= all.remove(0).1.bytes();
        }
    };
    let held = lock().iter().find(|(k, _)| *k == p.owners).map(|(_, o)| o.clone());
    if let Some(o) = held {
        keep(&o);
        return o;
    }
    let [w, h] = p.size;
    let mut over = vec![0; w as usize * h as usize * 2];
    // A named face has a shared texel before any other, as it has in a mask of faces alone.
    let own = p.owned(false, &mut over);
    let o = Arc::new(Owners { own, over: over.iter().any(|x| *x != 0).then_some(over) });
    keep(&o);
    o
}

// ------------------------------------------------------------------ the texels

/// One face as one block of texels sees it.
struct Run {
    tri: usize,
    over: [i32; 2],
    n: Vec3,
    /// How large a texel is on the face, in feet.
    texel: f64,
    /// By rule: the edges that may reach the block, by how far from its middle, the nearest first.
    near: Vec<Vec<(f64, u32)>>,
    /// How far the block's texels lie from its middle, in feet.
    round: f64,
}

/// How much of a rule there is `inside` feet (or degrees) within its border, when it is whole after `fade`.
fn risen(inside: f64, fade: f64) -> f64 {
    if inside < 0.0 {
        return 0.0;
    }
    let t = if fade > 0.0 { (inside / fade).min(1.0) } else { 1.0 };
    t * t * (3.0 - 2.0 * t)
}

/// Noise as a share from 0 to 1, each about as common as the next. Three octaves of gradient noise lie round 0 much like a
/// bell with a width of 0.17; the soft step from -0.375 to 0.375 is near that bell's running sum.
fn even(n: f64) -> f64 {
    let t = (0.5 + n / 0.75).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Plan {
    /// owners_of on the mask's own picture. A named face has a shared texel before any other, as in a mask of faces alone.
    fn owned(&self, bare: bool, over: &mut [i32]) -> Vec<i32> {
        let named = named_faces(self.mask.faces.as_deref().unwrap_or(&[]));
        owners_of(&self.tris, self.size[0], self.size[1], &|t| named.contains(&*t.face), bare, Some(over))
    }

    fn run_of(&self, tri: usize, over: [i32; 2], middle: Vec2) -> Run {
        let t = &self.tris[tri];
        let [p0, p1, p2] = t.px;
        let (u, v) = ([p1[0] - p0[0], p1[1] - p0[1]], [p2[0] - p0[0], p2[1] - p0[1]]);
        let (du, dv) = (sub(&t.at[1], &t.at[0]), sub(&t.at[2], &t.at[0]));
        let det = u[0] * v[1] - v[0] * u[1];
        // What a step of one texel across and down is on the face.
        let steps = (det.abs() > 1e-12).then(|| {
            let across: Vec3 = [0, 1, 2].map(|k| (du[k] * v[1] - dv[k] * u[1]) / det);
            let down: Vec3 = [0, 1, 2].map(|k| (dv[k] * u[0] - du[k] * v[0]) / det);
            (across, down)
        });
        let mid = centroid(&t.at);
        let mut spot = (mid, t.at.iter().map(|p| distance(p, &mid)).fold(0.0, f64::max));
        let mut texel = 0.0;
        if let Some((across, down)) = steps {
            let (a, d) = (length(&across), length(&down));
            texel = a.max(d);
            let round = (a + d) * (BLOCK as f64 / 2.0 + PAST_PX);
            if round < spot.1 {
                spot = (add_scaled(&add_scaled(&t.at[0], &across, middle[0] - p0[0]), &down, middle[1] - p0[1]), round);
            }
        }
        let n = tri_normal(&t.at);
        let near = self.edges.iter().map(|e| {
            let Some(e) = e else { return vec![] };
            let far = e.reach + spot.1;
            let (lo, hi) = grown(spot.0, spot.0, far);
            let on_way = |c: &Crease| c.wings.iter().any(|w| dot(&w.n, &n) >= 0.5);
            let mut l: Vec<(f64, u32)> = e.grid.near(&lo, &hi).into_iter().filter_map(|i| {
                let c = &e.all[i as usize];
                let off = distance2_to_segment(&spot.0, &c.a, &c.b).sqrt();
                (off <= far && on_way(c) && counts_on(c, &t.on)).then_some((off, i))
            }).collect();
            l.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            l
        });
        Run { tri, over, n, texel, near: near.collect(), round: spot.1 }
    }

    /// How far `p`, on a face with the normal `n`, is from the nearest edge its surface runs to; None past the rule's reach.
    fn to_edge(e: &Edges, r: &Run, near: &[(f64, u32)], p: &Vec3) -> Option<f64> {
        let mut best = e.reach;
        let mut any = false;
        for (off, i) in near {
            if off - r.round > best {
                break;
            }
            let c = &e.all[*i as usize];
            let ab = sub(&c.b, &c.a);
            let k = (dot(&sub(p, &c.a), &ab) / dot(&ab, &ab)).clamp(0.0, 1.0);
            let v = sub(p, &add_scaled(&c.a, &ab, k));
            let l = length(&v);
            if l > best {
                continue;
            }
            // On the side its face runs to, and about in its plane: a surface that only passes near isn't this edge's.
            let on = |w: &super::creases::Wing| dot(&w.n, &r.n) >= 0.5 && dot(&v, &w.along) >= -0.003 - 0.02 * l && dot(&v, &w.n).abs() <= 0.03 + 0.5 * l;
            if c.wings.iter().any(on) {
                best = l;
                any = true;
            }
        }
        any.then_some(best)
    }

    fn value(&self, r: &Run, b: &[f64; 3], p: &Vec3) -> f64 {
        let noise = self.mask.noise.filter(|n| n.amount > 0.0);
        let held: OnceLock<f64> = OnceLock::new();
        let speckle = || noise.map_or(0.0, |n| *held.get_or_init(|| even(Noise { seed: n.seed, octaves: OCTAVES, per: [0; 3] }.at(scale(p, 1.0 / n.size)))));
        // What the noise takes of a border, of `whole` at most.
        let eaten = |whole: f64| noise.map_or(0.0, |n| n.amount * speckle() * whole);
        let soft = |fade: f64, texel: f64| if self.smooth { fade.max(texel) } else { fade };
        let mut sum = 0.0;
        for (i, rule) in self.mask.rules.iter().enumerate() {
            let x = match rule.by {
                MaskBy::Edge { .. } => match &self.edges[i] {
                    Some(e) => Self::to_edge(e, r, &r.near[i], p).map_or(0.0, |l| risen(e.reach - l - eaten(e.reach), soft(e.fade, r.texel))),
                    None => 0.0,
                },
                MaskBy::Height { from, to, over, fade } => {
                    let at = match over {
                        MaskOver::Ship => Some(p[2]),
                        MaskOver::Floor => self.floors.as_ref().and_then(|f| f[r.tri]).map(|(up, floor)| dot(&up, p) - floor),
                    };
                    let fade = soft(fade, r.texel);
                    let whole = match (from, to) {
                        (Some(a), Some(b)) => (b - a) / 2.0,
                        _ => noise.map_or(0.0, |n| n.size.max(fade)),
                    };
                    at.map_or(0.0, |z| {
                        let inside = from.map_or(f64::INFINITY, |a| z - a).min(to.map_or(f64::INFINITY, |b| b - z));
                        risen(inside - eaten(whole), fade)
                    })
                }
                MaskBy::Facing { toward, within, fade } => {
                    let way = match toward {
                        MaskToward::Up => [0.0, 0.0, 1.0],
                        MaskToward::Down => [0.0, 0.0, -1.0],
                        MaskToward::Way(w) => scale(&w, 1.0 / length(&w)),
                    };
                    // By the stored normals, which are round where the surface is meant to be; by the face where they are off.
                    let n = &self.tris[r.tri].n;
                    let s = unit_recip_or_zero(&[0, 1, 2].map(|k| b[0] * n[0][k] + b[1] * n[1][k] + b[2] * n[2][k]));
                    let s = if dot(&s, &r.n) >= 0.5 { s } else { r.n };
                    let off = acos(dot(&s, &way).clamp(-1.0, 1.0)).to_degrees();
                    // All ways is all ways: there is no border at the far end.
                    if within >= 180.0 && noise.is_none() { 1.0 } else { risen(within - off - eaten(within), soft(fade, 1.0)) }
                }
                MaskBy::Faces => f64::from(u8::from(self.named.as_ref().is_some_and(|on| on[r.tri]))),
            };
            sum = match (rule.how, i) {
                (MaskHow::Not, 0) => 1.0 - x,
                (_, 0) => x,
                (MaskHow::Both, _) => x.min(sum),
                (MaskHow::Either, _) => x.max(sum),
                (MaskHow::Not, _) => (1.0 - x).min(sum),
            };
        }
        // Faces have no border to eat into: the noise takes patches out of them, about its share of them.
        if let Some(n) = noise.filter(|_| self.mask.rules.iter().all(|r| r.by == MaskBy::Faces)) {
            sum = sum.min(((speckle() - n.amount) / 0.1 + 0.5).clamp(0.0, 1.0));
        }
        sum
    }

    /// Draws rows `from` to `to` (whole blocks, but at the bottom) into `out`, the whole picture's.
    fn draw(&self, o: &Owners, from: usize, to: usize, out: &mut [u8]) {
        let w = self.size[0] as usize;
        let (wf, hf) = (f64::from(self.size[0]), f64::from(self.size[1]));
        let mut runs: Vec<Run> = vec![];
        for y0 in (from..to).step_by(BLOCK) {
            for x0 in (0..w).step_by(BLOCK) {
                runs.clear();
                let mut last = 0;
                for y in y0..to.min(y0 + BLOCK) {
                    for x in x0..w.min(x0 + BLOCK) {
                        let i = y * w + x;
                        if o.own[i] == 0 {
                            continue;
                        }
                        let tri = o.own[i] as usize - 1;
                        let over = o.over.as_ref().map_or([0, 0], |l| [l[i * 2], l[i * 2 + 1]]);
                        let shift = [f64::from(over[0]) * wf, f64::from(over[1]) * hf];
                        if runs.get(last).is_none_or(|r| r.tri != tri || r.over != over) {
                            last = runs.iter().position(|r| r.tri == tri && r.over == over).unwrap_or_else(|| {
                                let half = BLOCK as f64 / 2.0;
                                runs.push(self.run_of(tri, over, [x0 as f64 + half + shift[0], y0 as f64 + half + shift[1]]));
                                runs.len() - 1
                            });
                        }
                        let t = &self.tris[tri];
                        let b = nearest(&t.px, shift[0] + x as f64 + 0.5, shift[1] + y as f64 + 0.5);
                        let p: Vec3 = [0, 1, 2].map(|k| b[0] * t.at[0][k] + b[1] * t.at[1][k] + b[2] * t.at[2][k]);
                        out[i] = (self.value(&runs[last], &b, &p) * 255.0 + 0.5) as u8;
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ in slices

/// A mask begun: its rows so far.
struct Begun {
    key: String,
    rows: usize,
    out: Vec<u8>,
}

/// The masks begun and not done, the oldest first. A mask nobody asks to go on with is dropped for a later one.
static BEGUN: Mutex<Vec<Begun>> = Mutex::new(vec![]);
const MOST_BEGUN: usize = 4;

/// Draws one slice more of a mask, and gives it when that was the last. What was drawn before isn't drawn again. Each call draws some
/// rows, also the one that first has to work out whose each texel is: masks asked for in turn, which may push each other's owners out,
/// all come to an end.
pub(super) fn step(p: &Plan) -> Option<Vec<u8>> {
    let [w, h] = p.size.map(|x| x as usize);
    let lock = || BEGUN.lock().unwrap_or_else(PoisonError::into_inner);
    let begun = {
        let mut all = lock();
        all.iter().position(|b| b.key == p.key).map(|i| all.remove(i))
    };
    let mut b = begun.unwrap_or_else(|| Begun { key: p.key.clone(), rows: 0, out: vec![0; w * h] });
    let to = h.min(b.rows + (SLICE_TEXELS / w).next_multiple_of(BLOCK).max(BLOCK));
    p.draw(&owners(p), b.rows, to, &mut b.out);
    b.rows = to;
    if b.rows == h {
        return Some(b.out);
    }
    let mut all = lock();
    if all.len() >= MOST_BEGUN {
        all.remove(0);
    }
    all.push(b);
    None
}

/// How much of a mask is drawn so far, 0 to 1.
pub(super) fn share_done(p: &Plan) -> f64 {
    let all = BEGUN.lock().unwrap_or_else(PoisonError::into_inner);
    all.iter().find(|b| b.key == p.key).map_or(0.0, |b| b.rows as f64 / f64::from(p.size[1]))
}

/// The whole mask, going on from what was begun of it.
pub(super) fn whole(p: &Plan) -> Vec<u8> {
    loop {
        if let Some(out) = step(p) {
            return out;
        }
    }
}

// ------------------------------------------------------------------ what an edit says of a mask

/// The size of a picture of the same shape, SMALL_PX on its longer side at most.
fn small(size: [u32; 2]) -> [u32; 2] {
    let k = (SMALL_PX / f64::from(size[0].max(size[1]))).min(1.0);
    size.map(|x| ((f64::from(x) * k).round() as u32).max(1))
}

/// What a caller who can't see the sheet is told of a mask.
pub struct MaskSeen {
    /// How much of the faces' texels it covers, 0 to 1; None when no face shows the texture.
    pub covers: Option<f64>,
    /// Some texels are shown by several faces, or by one face more than once.
    pub shared: bool,
}

/// Looks at `mask` on texture `t` as a small picture shows it.
pub fn mask_seen(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, size: [u32; 2], mask: &ShapeMask) -> Result<MaskSeen, SohError> {
    let [w, h] = small(size);
    let tris = texels_of_faces(d, t, [w, h])?;
    if tris.is_empty() {
        return Ok(MaskSeen { covers: None, shared: false });
    }
    let p = plan_now(d, entry, [w, h], &tris, mask, false)?;
    let (n, texels) = (w as usize * h as usize, [f64::from(w), f64::from(h)]);
    let mut over = vec![0; n * 2];
    let own = p.owned(true, &mut over);
    let o = Owners { own, over: Some(over) };
    let mut out = vec![0; n];
    p.draw(&o, 0, h as usize, &mut out);
    let (mut held, mut sum) = (0.0, 0.0);
    for (x, _) in out.iter().zip(&o.own).filter(|(_, o)| **o != 0) {
        held += 1.0;
        sum += f64::from(*x) / 255.0;
    }
    // Shared texels go to another face when the faces are asked in the other order. Their borders, which neighbors share, don't count.
    let mut inner: Vec<SheetTri> = p.tris.iter().map(SheetTri::inner).collect();
    let ahead = owners_of(&inner, w, h, &|_| false, true, None);
    inner.reverse();
    let other = owners_of(&inner, w, h, &|_| false, true, None);
    let count = inner.len() as i32;
    let several = ahead.iter().zip(&other).any(|(a, b)| *a != 0 && *b != 0 && *a != count + 1 - *b);
    let repeats = p.tris.iter().any(|t| (0..2).any(|k| {
        let (lo, hi) = t.px.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q[k]), hi.max(q[k])));
        hi - lo > texels[k] * 1.01
    }));
    Ok(MaskSeen { covers: (held > 0.0).then(|| sum / held), shared: several || repeats })
}

/// The notes on a mask by shape that was just set on layer `layer` of texture `texture`.
pub fn shape_mask_notes(seen: &MaskSeen, texture: &str, layer: &str) -> Vec<String> {
    let mut out = vec![];
    match seen.covers {
        None => out.push(format!("No face shows {texture} yet, so the mask of {layer} covers nothing until one does.")),
        Some(x) if x < 0.0005 => out.push(format!("The mask of {layer} covers next to nothing of the faces that show {texture}: no place on them meets its rules, or only a very narrow one does.")),
        Some(x) => out.push(format!("The mask of {layer} covers about {}% of the faces that show {texture}.", if x < 0.01 { "1".to_owned() } else { format!("{:.0}", x * 100.0) })),
    }
    if seen.shared {
        out.push(format!("Some texels of {texture} are shown in more than one place on the ship (mirrored, stacked or repeating faces). The mask goes by the first of those places, in part order, and the others show the same."));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::flatten::SheetTris;
    use super::*;
    use crate::build::shapes::box_;
    use crate::companion::shape_mask::{MaskNoise, MaskRule};
    use crate::format::part_types::MESH;
    use crate::format::parts::{Part, PartBody, PartId};
    use crate::model::testing::{design, plain};

    fn boxed(id: u16, min: Vec3, max: Vec3) -> Arc<Part> {
        Arc::new(plain(id, MESH, 0x11, PartBody::List { mesh: box_(&min, &max).unwrap(), suffix: [].into() }))
    }

    /// A slab 10 x 10 with its top at 0, seen from above at 10 texels a foot, and what else there is.
    fn slab(more: Vec<Arc<Part>>) -> (Arc<Design>, Tris) {
        let d = design([vec![boxed(1, [0.0, 0.0, -1.0], [10.0, 10.0, 0.0])], more].concat());
        let on = MeshRef { part: PartId(1), state: None };
        let tri = |at: [Vec3; 3]| SheetTri { px: at.map(|p| [p[0] * 10.0, p[1] * 10.0]), at, face: "top".into(), on, n: [[0.0, 0.0, 1.0]; 3] };
        // Clockwise seen from above, as the game has them.
        let [a, b, c, e] = [[0.0, 0.0, 0.0], [0.0, 10.0, 0.0], [10.0, 10.0, 0.0], [10.0, 0.0, 0.0]];
        (d, Arc::new(SheetTris::new(vec![tri([a, b, c]), tri([a, c, e])])))
    }

    fn drawn(d: &Arc<Design>, tris: &Tris, by: MaskBy, noise: Option<MaskNoise>) -> impl Fn(f64, f64) -> u8 {
        let mask = ShapeMask { rules: vec![MaskRule { how: MaskHow::Both, by }], noise, faces: None };
        let out = whole(&plan(d, &Arc::default(), [100, 100], tris, &mask).unwrap());
        move |x, y| out[(y * 10.0) as usize * 100 + (x * 10.0) as usize]
    }

    const OUTER: MaskBy = MaskBy::Edge { outer: true, within: 1.0, fade: 0.0, sharper: 30.0 };
    const INNER: MaskBy = MaskBy::Edge { outer: false, within: 1.0, fade: 0.0, sharper: 30.0 };

    #[test]
    fn the_rim_of_a_slab_is_an_outer_edge_and_its_diagonal_none() {
        let (d, tris) = slab(vec![]);
        let at = drawn(&d, &tris, OUTER, None);
        assert_eq!((at(0.55, 5.0), at(5.0, 9.55), at(5.0, 5.0), at(1.55, 5.0)), (255, 255, 0, 0));
        let at = drawn(&d, &tris, INNER, None);
        assert_eq!((at(0.55, 5.0), at(5.0, 5.0)), (0, 0));
    }

    #[test]
    fn a_box_on_a_slab_makes_a_corner_at_its_foot_and_no_edge() {
        let (d, tris) = slab(vec![boxed(2, [4.0, 4.0, 0.0], [6.0, 6.0, 2.0])]);
        assert_eq!(drawn(&d, &tris, INNER, None)(3.55, 5.0), 255);
        assert_eq!(drawn(&d, &tris, OUTER, None)(3.55, 5.0), 0);
        // One that hangs over it touches nothing.
        let (d, tris) = slab(vec![boxed(2, [4.0, 4.0, 0.1], [6.0, 6.0, 2.0])]);
        assert_eq!((drawn(&d, &tris, INNER, None)(3.55, 5.0), drawn(&d, &tris, OUTER, None)(3.55, 5.0)), (0, 0));
    }

    #[test]
    fn two_level_slabs_side_by_side_have_no_edge_between_them() {
        let (d, tris) = slab(vec![boxed(2, [10.0, 0.0, -1.0], [20.0, 10.0, 0.0])]);
        let at = drawn(&d, &tris, OUTER, None);
        assert_eq!((at(9.55, 5.0), at(0.55, 5.0)), (0, 255));
    }

    #[test]
    fn facing_and_height_go_by_the_place_on_the_ship() {
        let (d, tris) = slab(vec![]);
        let facing = |toward| MaskBy::Facing { toward, within: 30.0, fade: 0.0 };
        assert_eq!(drawn(&d, &tris, facing(MaskToward::Up), None)(5.0, 5.0), 255);
        assert_eq!(drawn(&d, &tris, facing(MaskToward::Way([1.0, 0.0, 0.0])), None)(5.0, 5.0), 0);
        let under = |to| MaskBy::Height { from: None, to: Some(to), over: MaskOver::Ship, fade: 0.0 };
        assert_eq!((drawn(&d, &tris, under(1.0), None)(5.0, 5.0), drawn(&d, &tris, under(-1.0), None)(5.0, 5.0)), (255, 0));
        // No room, no floor to be over.
        let over = MaskBy::Height { from: None, to: Some(1.0), over: MaskOver::Floor, fade: 0.0 };
        assert_eq!(drawn(&d, &tris, over, None)(5.0, 5.0), 0);
    }

    /// Masks of four textures asked about in turn: each call gets its own on, so all are done.
    #[test]
    fn masks_worked_out_in_turn_are_all_done() {
        // 600 x 600 texels are three slices; each size has owners of its own, and triangles, as they are kept with a size.
        let one = |k: u32| {
            let (d, tris) = slab(vec![]);
            let mask = ShapeMask { rules: vec![MaskRule { how: MaskHow::Both, by: OUTER }], noise: None, faces: None };
            plan_now(&d, &Arc::default(), [600 + k, 600], &tris, &mask, true).unwrap()
        };
        let plans: Vec<Plan> = (0..4).map(one).collect();
        let mut done = vec![false; plans.len()];
        // More rounds than it takes: other tests begin masks of their own beside this one.
        for _ in 0..30 {
            for (p, done) in plans.iter().zip(&mut done).filter(|(_, d)| !**d) {
                *done = step(p).is_some();
            }
        }
        assert!(done.iter().all(|x| *x), "{done:?}");
    }

    #[test]
    fn noise_only_takes_away() {
        let (d, tris) = slab(vec![]);
        let (bare, eaten) = (drawn(&d, &tris, OUTER, None), drawn(&d, &tris, OUTER, Some(MaskNoise { size: 0.5, amount: 1.0, seed: 3 })));
        let all: Vec<(u8, u8)> = (0..100).flat_map(|y| (0..100).map(move |x| (f64::from(x) / 10.0 + 0.05, f64::from(y) / 10.0 + 0.05))).map(|(x, y)| (bare(x, y), eaten(x, y))).collect();
        assert!(all.iter().all(|(a, b)| b <= a) && all.iter().any(|(a, b)| b < a) && all.iter().any(|(_, b)| *b > 0));
    }
}

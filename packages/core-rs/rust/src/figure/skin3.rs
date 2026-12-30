// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Job 4: the skin, put together of the game's pieces (CreateSkin of DpBody and its parts, OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:1036-1319, :1908, :11079, :11445, :12757,
//! :13761, :16627). A line number alone is that file's; `au3` stands for src/lib/data/designs/au3dsglsl.cpp of the same commit.
//!
//! A piece is a file of assets/bodies. Its vertex groups say what each vertex is: which bones it hangs on, which part of a limb it stretches with, whether it is of the belly's skin, and
//! whether it lies on the edge where the next piece joins. Each piece is stretched to the body's sizes and set at its joint, in the rest frame of `bones::Rest`; the segments of a back, and
//! a skull with its eyes, ears, nose, mouth, horns and crest, are then joined into one, their edges brought together within a small distance and given one normal. Arms, hands, legs, feet, neck,
//! tail and wings stay pieces that reach into one another, as in the game.
//!
//! Vertices are looked up in their groups by place, exactly. So a group read before a piece was stretched doesn't find the vertices after it, and the game relies on that: a joined head has
//! no belly's skin. What is odd in the game is kept: see `weigh`, `join` and `Model::shine_of`.
//!
//! Left out: the drone's and the seraph's bodies, which no player has.

use super::bones::{Limb, Skeleton};
use super::{skin_family_of, Figure, Outfit, OutfitKind, Skin, SkinLook};
use crate::format::errors::SohError;
use crate::import::model_3ds::{self, Material};
use crate::preview::character::{Character, Dna};
use crate::preview::figure::{length, thickness, torso_thickness, Sizes};
use crate::render::library::{bundled_file, Bundled};
use crate::vec3::{add, distance, scale, sub, Vec3};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The first bone of each (DhDNA::BONES, OpenShoresMain@063e763 src/lib/data/biology/dhdna.h:290-309).
const HEADS: [usize; 2] = [7, 12];
const NECK: usize = 8;
const OTHER_NECK: usize = 13;
const TAIL: usize = 17;

/// The figure of a character in what they wear. Refuses when a piece's file can't be read. Front faces are counterclockwise, as in all that goes to the page; the game has them clockwise.
pub fn figure_of(who: &Character, wears: Outfit) -> Result<Figure, SohError> {
    build_figure(Builder::of(who, wears))
}

/// API 1.3 multi-outfit figure builder:
/// - Organic outfits (`Civilian`, `Uniform`, `Workwear`): DNA3 bundled `.3dsN` with `clothes_offset_wear.x = skin_family * 0.25`.
/// - Armored outfits (`Vacsuit`, `Armor`): `PA*.3dsN` + `PA<skinType>Skull.3dsN` with full `[0, 1] x [0, 1]` UVs.
pub fn figure_of_kind(who: &Character, outfit: OutfitKind) -> Result<Figure, SohError> {
    build_figure(Builder::of_kind(who, outfit))
}

fn build_figure(b: Builder<'_>) -> Result<Figure, SohError> {
    let (torso, tail) = (b.torso()?, b.tail()?);
    let (heads, neck) = b.heads()?;
    let (limbs, wings) = b.limbs()?;

    let (head_tag, neck_tag, body_tag) = if b.suit {
        ("pa_helmet", "pa_neck", "pa_body")
    } else {
        ("head", "neck", "body")
    };
    // RenderSkin's order (:2262-2436).
    let mut skins = vec![
        b.drawn(&heads, b.head_look(), head_tag),
        b.drawn(neck.as_slice(), b.neck_look(), neck_tag),
        b.drawn(tail.as_slice(), b.bare_look(), "tail"),
        b.drawn(&wings, b.wing_look(), "wing"),
    ];
    skins.push(b.drawn(&[torso.into_iter().collect(), limbs].concat(), b.body_look(), body_tag));
    skins.retain(|s| !s.faces.is_empty());
    Ok(Figure { skins })
}

// ------------------------------------------------------------------ a piece

/// A vertex' place as the game's maps compare it: exactly, and 0 is -0.
type Place = [u32; 3];
fn place(p: &[f32; 3]) -> Place {
    p.map(|x| (x + 0.0).to_bits())
}
fn wide(p: &[f32; 3]) -> Vec3 {
    p.map(f64::from)
}
fn narrow(p: &Vec3) -> [f32; 3] {
    p.map(|x| x as f32)
}

/// What a vertex group is for (Au3dsGLSLVGroup::LoadChunk, au3:683-820). Those that hold one place alone are fields of `Object`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// It says nothing by itself, but a vertex in it is in a group.
    ScalePoint,
    /// The middle of a limb: elbow or knee.
    Middle,
    Upper,
    Lower,
    Belly,
    /// The edge that joins the piece before, and the one the next joins.
    JoinsUp,
    JoinsDown,
    Bone(Of),
}

/// Of which part the bone is that a group is named after; the limbs' long bones are `Long`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Of {
    Torso,
    Hand,
    Foot,
    Neck,
    Tail,
    Head,
    Long,
}

#[derive(Clone)]
struct Group {
    kind: Kind,
    name: String,
    points: HashMap<Place, f32>,
    /// The place it is stretched about.
    about: Vec3,
}

#[derive(Clone, Copy, Default)]
struct Vertex {
    at: [f32; 3],
    uv: [f32; 2],
    bone: [u8; 4],
    weight: [f32; 4],
}

/// How a piece is stretched, where it is set and on what it hangs (Au3dsGLSLModelDefinition).
#[derive(Clone, Copy)]
struct Fit {
    overall: f64,
    /// Along the body and across it, of the upper half of a limb and of the lower. Torsos go by the upper, heads, necks, tails, hands and feet by the lower.
    upper: [f64; 2],
    lower: [f64; 2],
    /// Along, of the hand in a wing.
    wing_hand: f64,
    at: Vec3,
    /// The bone before, its own, and the next.
    bones: [usize; 3],
    shine: f32,
}

#[derive(Clone)]
struct Object {
    two_sided: bool,
    vertices: Vec<Vertex>,
    faces: Vec<([usize; 3], [Vec3; 3])>,
    /// Which faces a material is on, by name in the order of the game's map.
    materials: BTreeMap<String, HashSet<u16>>,
    groups: Vec<Group>,
    /// Where it is set on the piece before.
    connect: Vec3,
    middle: Vec3,
    wing_hand: Vec3,
    fit: Fit,
    /// Its vertices have been stretched already.
    stretched: bool,
}

/// A name and a shininess of a material.
type Shine = (String, f32);

#[derive(Clone)]
struct Model {
    materials: Vec<Shine>,
    objects: Vec<Object>,
}

/// The file `name` of assets/bodies, on its bones. None for a piece the game names and hasn't got: it draws nothing there.
fn piece(name: &str, fit: &Fit) -> Result<Option<Model>, SohError> {
    let Some(file) = bundled_file(Bundled::Bodies, &format!("{name}.3dsN")) else {
        let missing = ["ModelMissing", "NoLimbToArm", "NoLimbClosedToArmClosed", "PALegClosedToLeg"];
        return if missing.iter().any(|m| name.ends_with(m)) { Ok(None) } else { Err(SohError::new(format!("A piece of the game's bodies can't be read: {name}.3dsN"))) };
    };
    let (materials, objects) = model_3ds::pieces(&file.bytes)?;
    let shines = materials.iter().map(|m: &Material| (m.name.clone(), m.shininess)).collect();
    let objects: Vec<Object> = objects.into_iter().map(|o| Object::of(o, fit)).collect();
    Ok((!objects.is_empty()).then_some(Model { materials: shines, objects }))
}

impl Object {
    fn of(o: model_3ds::Object, fit: &Fit) -> Object {
        let mut out = Object {
            two_sided: o.name.contains("TwoSided"),
            vertices: o.vertices.iter().zip(&o.vertex_uv).map(|(at, uv)| Vertex { at: narrow(at), uv: *uv, ..Vertex::default() }).collect(),
            faces: o.faces.iter().map(|f| (f.at.map(usize::from), f.normals)).collect(),
            materials: o.materials.into_iter().map(|(name, on)| (name, on.into_iter().collect())).collect(),
            groups: vec![],
            connect: [0.0; 3],
            middle: [0.0; 3],
            wing_hand: [0.0; 3],
            // It is kept in floats (au3dsglsl.h:2028).
            fit: Fit { at: wide(&narrow(&fit.at)), ..*fit },
            stretched: false,
        };
        for g in o.groups {
            // Its last point is no vertex of it but the place it is stretched about, in every group but an edge, the belly and the long bones; of a group of one point nothing else is kept.
            let last = g.points.last().map_or([0.0; 3], |p| p.0);
            // LoadMeshChunk (au3:541-574).
            match &g.name[..] {
                n if n.contains("ScalePt") => {}
                n if n.contains("ConnectPt") => {
                    out.connect = last;
                    continue;
                }
                "HandWingPt" => {
                    out.wing_hand = last;
                    continue;
                }
                "EyePosition" => continue,
                _ => {}
            }
            let kind = kind_of(&g.name);
            let has_place = !matches!(kind, Kind::Belly | Kind::JoinsUp | Kind::JoinsDown | Kind::Bone(Of::Long));
            let (points, about) = match g.points.len() {
                0 | 1 => (&[][..], [0.0; 3]),
                n if has_place => (&g.points[..n - 1], last),
                _ => (&g.points[..], [0.0; 3]),
            };
            if kind == Kind::Middle {
                out.middle = about;
            }
            out.groups.push(Group { kind, points: points.iter().map(|(p, w)| (place(&narrow(p)), *w)).collect(), about, name: g.name });
        }
        out.weigh();
        out
    }

    /// The first group of a kind that is a set of vertices.
    fn first(&self, kind: Kind) -> Option<&Group> {
        self.groups.iter().find(|g| g.kind == kind)
    }

    /// Which bones a vertex hangs on, and how much (AverageWeights, au3:2979-3168). The game's shares don't always come to 1: where a neck's or tail's groups aren't in the order of its bones it
    /// changes two of them round and then counts the first one twice. Four tails and a neck of its files are bent by that, `6Tail32`, `6Tail52`, `7Tail32`, `7Tail52` and `0Neck31`; so are
    /// they here. A vertex on no bone gets shares that are no numbers, and the faces at it aren't drawn (`Builder::drawn`).
    fn weigh(&mut self) {
        let [before, own, next] = self.fit.bones;
        let bones: Vec<&Group> = self.groups.iter().filter(|g| matches!(g.kind, Kind::Bone(_))).collect();
        if bones.is_empty() {
            return;
        }
        let on = |kind: Kind, p: &Place| self.groups.iter().any(|g| g.kind == kind && g.points.contains_key(p));
        let mut out = Vec::with_capacity(self.vertices.len());
        for v in &self.vertices {
            let p = place(&v.at);
            let (up, down) = (on(Kind::JoinsUp, &p), on(Kind::JoinsDown, &p));
            let (mut weight, mut bone) = ([0f32; 4], [0usize; 4]);
            let (mut all, mut count) = (0f64, 0);
            for g in &bones {
                if count > 3 {
                    break;
                }
                let Some(&w) = g.points.get(&p) else { continue };
                if let Kind::Bone(of @ (Of::Tail | Of::Neck)) = g.kind {
                    (weight[count], bone[count]) = (w, if of == Of::Tail { tail_bone(&g.name) } else { neck_bone(&g.name) });
                    if (count == 1 || count == 2) && bone[count] < bone[count - 1] {
                        weight.swap(count, count - 1);
                        bone.swap(count, count - 1);
                    }
                    all += f64::from(weight[count]);
                    count += 1;
                    continue;
                }
                let at = match g.kind {
                    Kind::Bone(Of::Torso) => is_bone(&g.name, own).then_some(1),
                    _ => [before, own, next].iter().position(|b| is_bone(&g.name, *b)),
                };
                let Some(at) = at else { continue };
                if up || down {
                    // The edge between two pieces bends half with each.
                    let two = if up { [before, before, own] } else { [own, own, next] };
                    for k in 0..3 {
                        (weight[k], bone[k]) = (w, two[k]);
                        all += f64::from(w);
                    }
                } else {
                    (weight[at], bone[at]) = (w, self.fit.bones[at]);
                    all += f64::from(w);
                    count += 1;
                }
            }
            out.push((weight.map(|w| (f64::from(w) / all) as f32), bone.map(|b| b as u8)));
        }
        for (v, (weight, bone)) in self.vertices.iter_mut().zip(out) {
            (v.weight, v.bone) = (weight, bone);
        }
    }

    /// Where a vertex comes to lie on the body (ApplyScaleFactor, au3:2586-2977). The places groups are stretched about are the file's own, not made as large as the body first; along the body
    /// that comes out the same, as `connect` is stretched with it, and across it limbs are a little aside for it, as in the game.
    fn stretch(&self, at: &[f32; 3]) -> Vec3 {
        let f = &self.fit;
        let ([long, thick], [low_long, low_thick]) = (f.upper, f.lower);
        let key = place(at);
        let (mut found, mut wing, mut wing_hand, mut middle) = (false, false, false, false);
        let (mut upper, mut lower, mut end) = (None, None, None);
        for g in self.groups.iter().filter(|g| g.points.contains_key(&key)) {
            found = true;
            wing |= g.name.contains("Wing");
            match g.kind {
                Kind::Middle => middle = true,
                Kind::Upper => upper = Some(g.about),
                Kind::Lower => lower = Some(g.about),
                Kind::Bone(of) if of != Of::Long => {
                    wing_hand |= of == Of::Hand && g.name.contains("Wing");
                    // In the order the game asks them in; a vertex is in one of them alone in all its files.
                    end = Some((of, g.about));
                }
                _ => {}
            }
        }
        let mut p = scale(&wide(at), f.overall);
        let mut connect = scale(&self.connect, f.overall);
        if !found {
            return add(&p, &sub(&f.at, &connect));
        }
        let mut mid = scale(&self.middle, f.overall);
        let (upper_at, lower_at) = (upper.unwrap_or_default(), lower.unwrap_or_default());
        let along = |k: f64| [1.0, k, 1.0];
        let across = |k: f64| [k, 1.0, k];
        let both = (thick + low_thick) / 2.0;

        if let Some((of, about)) = end {
            let mut by = |p: &mut Vec3, k: [f64; 3]| {
                *p = grown(p, &about, k);
                connect = grown(&connect, &about, k);
            };
            match of {
                Of::Tail | Of::Neck => {
                    by(&mut p, across(low_thick));
                    by(&mut p, along(low_long));
                }
                Of::Head => by(&mut p, [low_thick; 3]),
                Of::Torso => {
                    by(&mut p, across(thick));
                    by(&mut p, along(long));
                }
                Of::Hand if wing_hand => {
                    let moved = grown(&mid, &upper_at, along(long));
                    p = add(&p, &sub(&moved, &mid));
                    mid = moved;
                    by(&mut p, across(low_thick));
                    p = grown(&p, &lower_at, along(low_long));
                    p = add(&p, &sub(&mid, &grown(&mid, &lower_at, along(low_long))));
                    let hand = scale(&self.wing_hand, f.overall);
                    p = grown(&p, &about, along(f.wing_hand));
                    p = add(&p, &sub(&hand, &grown(&hand, &about, along(f.wing_hand))));
                }
                _ => {
                    by(&mut p, [low_thick; 3]);
                    by(&mut p, along(low_long));
                }
            }
        } else if upper.is_some() {
            // The thinner of two halves is brought half way to the thicker.
            p = if middle { grown(&p, &mid, across(both)) } else { grown(&p, &upper_at, across(if low_thick > thick && !wing { both } else { thick })) };
            p = grown(&p, &upper_at, along(long));
        } else if lower.is_some() {
            if !wing {
                let moved = grown(&mid, &upper_at, along(long));
                p = add(&p, &sub(&moved, &mid));
                mid = moved;
            }
            p = if middle { grown(&p, &mid, across(both)) } else { grown(&p, &lower_at, across(if thick > low_thick && !wing { both } else { low_thick })) };
            p = grown(&p, &lower_at, along(low_long));
            p = add(&p, &sub(&mid, &grown(&mid, &lower_at, along(low_long))));
        }
        if (end.is_none() && !wing) || (wing && upper.is_some()) {
            connect = grown(&connect, &upper_at, along(long));
        }
        add(&p, &sub(&f.at, &connect))
    }

    /// Stretches the vertices for good, and the groups of `kinds` with them, one after another: a later one is stretched by what the earlier have become, as in the game.
    fn settle(&mut self, kinds: &[Kind]) {
        if self.stretched {
            return;
        }
        for i in 0..self.vertices.len() {
            self.vertices[i].at = narrow(&self.stretch(&self.vertices[i].at));
        }
        self.settle_groups(kinds);
        self.stretched = true;
    }
    fn settle_groups(&mut self, kinds: &[Kind]) {
        for i in 0..self.groups.len() {
            if kinds.contains(&self.groups[i].kind) {
                self.groups[i].points = self.groups[i].points.iter().map(|(p, w)| (place(&narrow(&self.stretch(&p.map(f32::from_bits)))), *w)).collect();
            }
        }
    }
}

/// `p` stretched about a place.
fn grown(p: &Vec3, about: &Vec3, k: [f64; 3]) -> Vec3 {
    std::array::from_fn(|i| if k[i] == 1.0 { p[i] } else { (p[i] - about[i]) * k[i] + about[i] })
}

fn kind_of(name: &str) -> Kind {
    let has = |s: &str| name.contains(s);
    match name {
        _ if has("ScalePt") => Kind::ScalePoint,
        _ if has("MidPt") => Kind::Middle,
        "Top" => Kind::Upper,
        "Bottom" => Kind::Lower,
        _ if has("BottomSkin") => Kind::Belly,
        "TopConnect" => Kind::JoinsUp,
        "BottomConnect" => Kind::JoinsDown,
        _ if has("Torso") => Kind::Bone(Of::Torso),
        _ if has("Hand") => Kind::Bone(Of::Hand),
        _ if has("Foot") => Kind::Bone(Of::Foot),
        _ if has("Neck") => Kind::Bone(Of::Neck),
        _ if has("Tail") => Kind::Bone(Of::Tail),
        _ if has("Head") => Kind::Bone(Of::Head),
        _ => Kind::Bone(Of::Long),
    }
}

/// IsBone (au3:3170-3272): whether a group's name is that of a bone. Limbs' bones come by threes, the end first, left then right, pair by pair.
fn is_bone(name: &str, bone: usize) -> bool {
    let has = |s: &str| name.contains(s);
    let limb = |first: usize| (0..3).any(|pair| bone == first + 6 * pair + if has("Left") { 0 } else { 3 });
    match () {
        _ if has("Torso") => bone < 7,
        _ if has("Head") => HEADS.contains(&bone),
        _ if has("Tail") => (TAIL..TAIL + 6).contains(&bone),
        _ if has("Hand") => limb(23),
        _ if has("ForeArm") => limb(24),
        _ if has("UpperArm") => limb(25),
        _ if has("Foot") => limb(41),
        _ if has("Calf") => limb(42),
        _ if has("Thigh") => limb(43),
        _ => false,
    }
}

/// FindTailBone and FindNeckBone (au3:3274-3312), with what they answer for a name they don't know.
fn tail_bone(name: &str) -> usize {
    TAIL + (0..6).find(|k| name == format!("Tail{k}")).unwrap_or(0)
}
fn neck_bone(name: &str) -> usize {
    (0..4).find_map(|k| if name == format!("Neck0{k}") { Some(NECK + k) } else { (name == format!("Neck1{k}")).then_some(OTHER_NECK + k) }).unwrap_or(0)
}

// ------------------------------------------------------------------ pieces joined

/// What of a joined piece has one normal with what it joins: its vertices, and by which vertex' place each finds that normal.
#[derive(Default)]
struct Edge {
    seen: HashSet<usize>,
    stands_for: HashMap<usize, usize>,
}

/// A vertex as the game's hash maps know it: by its place, but found only under a hash that the picture's coordinates go into too (Au3dsGLSLVertex_Hash, au3dsglsl.h:675-690).
fn hashed(v: &Vertex) -> (Place, u32) {
    (place(&v.at), (v.uv[0] + v.uv[1]) as i64 as u32)
}

impl Edge {
    fn add(&mut self, vertex: usize, stands_for: usize) {
        self.seen.insert(vertex);
        self.stands_for.entry(vertex).or_insert(stands_for);
    }

    /// The faces of the joined piece, by the vertices they have now; then every face at the edge takes the normal the joined piece has there, the first that came.
    fn close(&self, to: &mut Object, faces: &[([usize; 3], [Vec3; 3])], now: &[usize]) {
        let mut normals: HashMap<(Place, u32), Vec3> = HashMap::new();
        for (at, own) in faces {
            let at = at.map(|v| now[v]);
            for k in 0..3 {
                if let Some(v) = self.stands_for.get(&at[k]).filter(|_| self.seen.contains(&at[k])) {
                    normals.entry(hashed(&to.vertices[*v])).or_insert(own[k]);
                }
            }
            to.faces.push((at, *own));
        }
        let Object { vertices, faces, .. } = to;
        for (at, n) in faces {
            for k in 0..3 {
                if let Some(joint) = self.seen.contains(&at[k]).then(|| normals.get(&hashed(&vertices[at[k]]))).flatten() {
                    n[k] = *joint;
                }
            }
        }
    }
}

impl Model {
    /// The next segment of a back, under those before (MergeTorsoWithInstance, au3:4389-4731). `fuzz`: how far apart two vertices of an edge may be to become one place.
    fn join_segment(&mut self, mut next: Model, fuzz: f64) {
        const MOVE: [Kind; 2] = [Kind::JoinsDown, Kind::Belly];
        let (to, from) = (&mut self.objects[0], &mut next.objects[0]);
        // The edge it was last joined at. In the first join it is known from the start, later only once a vertex has met it.
        let mut known = !to.stretched;
        to.settle(&MOVE);
        let up = from.first(Kind::JoinsUp).cloned();
        let mut edge = Edge::default();
        let mut now = Vec::with_capacity(from.vertices.len());
        for i in 0..from.vertices.len() {
            let mut v = from.vertices[i];
            let joins = up.as_ref().is_some_and(|g| g.points.contains_key(&place(&v.at)));
            v.at = narrow(&from.stretch(&v.at));
            let (mut meets, mut stands_for) = (false, 0);
            if joins {
                if let Some(n) = to.vertices.iter().position(|o| distance(&wide(&o.at), &wide(&v.at)) < fuzz) {
                    v.at = to.vertices[n].at;
                    let down = to.first(Kind::JoinsDown);
                    known |= down.is_some();
                    if down.is_some_and(|g| g.points.contains_key(&place(&v.at))) {
                        edge.seen.insert(n);
                        (meets, stands_for) = (true, n);
                    }
                }
            } else {
                meets = known && to.first(Kind::JoinsDown).is_some_and(|g| g.points.contains_key(&place(&v.at)));
            }
            let n = to.vertices.len();
            to.vertices.push(v);
            if joins || meets {
                edge.add(n, stands_for);
            }
            now.push(n);
        }
        edge.close(to, &from.faces, &now);

        // The groups: the new edge in place of the old, and the belly's skin of both.
        from.settle_groups(&MOVE);
        for g in &mut to.groups {
            for other in from.groups.iter().filter(|o| o.kind == g.kind) {
                match g.kind {
                    Kind::JoinsDown => g.points.clone_from(&other.points),
                    Kind::Belly => g.points.extend(&other.points),
                    _ => {}
                }
            }
        }
    }

    /// A segment's crest, which stays an object of its own.
    fn put_on(&mut self, crest: Model) {
        let connect = self.objects[0].connect;
        self.objects.extend(crest.objects.into_iter().map(|o| Object { connect, ..o }));
    }

    /// A piece of a face, on the skull (MergeHeadWithInstance, au3:4733-5031). Vertices nearer than `fuzz` with one place on the picture become one.
    fn join_face(&mut self, mut next: Model, fuzz: f64) {
        let (to, from) = (&mut self.objects[0], &mut next.objects[0]);
        to.settle(&[Kind::JoinsDown]);
        from.connect = to.connect;
        let up = from.first(Kind::JoinsUp).cloned();
        let has_edge = to.first(Kind::JoinsDown).is_some();
        let mut edge = Edge::default();
        let mut now = Vec::with_capacity(from.vertices.len());
        for i in 0..from.vertices.len() {
            let mut v = from.vertices[i];
            let joins = up.as_ref().is_some_and(|g| g.points.contains_key(&place(&v.at)));
            v.at = narrow(&from.stretch(&v.at));
            let n = to.vertices.len();
            if joins {
                let mut stands_for = n;
                for (o, other) in to.vertices.iter().enumerate() {
                    if (0..3).all(|k| (f64::from(other.at[k]) - f64::from(v.at[k])).abs() <= fuzz) {
                        v.at = other.at;
                        if has_edge {
                            edge.seen.insert(o);
                            stands_for = o;
                            break;
                        }
                    }
                }
                to.vertices.push(v);
                edge.add(n, stands_for);
                now.push(n);
                continue;
            }
            // AddIfUnique (au3:5446-5476).
            match to.vertices.iter().position(|o| distance(&wide(&v.at), &wide(&o.at)) < fuzz) {
                Some(o) if to.vertices[o].uv == v.uv => {
                    now.push(o);
                    continue;
                }
                Some(o) => v.at = to.vertices[o].at,
                None => {}
            }
            to.vertices.push(v);
            now.push(n);
        }
        // The game counts a joined face one too far when it notes its material (au3:4925).
        let first = to.faces.len();
        for (name, on) in &from.materials {
            let moved = on.iter().filter(|f| usize::from(**f) < from.faces.len()).map(|f| (first + usize::from(*f) + 1) as u16);
            to.materials.entry(name.clone()).or_default().extend(moved);
        }
        edge.close(to, &from.faces, &now);
        self.materials.extend(next.materials);
    }

    /// How a face shines: by the last of its materials, of the first of that name; by the body's skin where that says 0 (LoadModel, au3:2076-2121, :2160).
    fn shine_of(&self, o: &Object, face: usize) -> f32 {
        let on = o.materials.iter().rev().filter(|(_, on)| u16::try_from(face).is_ok_and(|f| on.contains(&f)));
        let own = on.filter_map(|(name, _)| self.materials.iter().find(|m| m.0 == *name)).map(|m| m.1).next().unwrap_or(0.0);
        if own == 0.0 { o.fit.shine } else { own }
    }
}

// ------------------------------------------------------------------ a body

struct Builder<'a> {
    d: &'a Dna,
    suit: bool,
    outfit_kind: Option<OutfitKind>,
    skeleton: Skeleton,
    s: Sizes<'a>,
}

impl Builder<'_> {
    fn of(who: &Character, wears: Outfit) -> Builder<'_> {
        let suit = wears == Outfit::Suit;
        Builder { d: &who.dna, suit, outfit_kind: None, skeleton: Skeleton::of(who, wears), s: Sizes::of(&who.dna, suit) }
    }

    fn of_kind(who: &Character, outfit: OutfitKind) -> Builder<'_> {
        let suit = outfit.is_suit_mesh();
        Builder { d: &who.dna, suit, outfit_kind: Some(outfit), skeleton: Skeleton::of_kind(who, outfit), s: Sizes::of(&who.dna, suit) }
    }

    /// What the pieces' names begin with (GetBodyModelPrefix, GetHelmetModelPrefix :1291-1309). The suit's body and helmet are worn together here.
    fn prefix(&self) -> String {
        if self.suit { "PA".to_owned() } else { self.d.skin_type.to_string() }
    }

    /// SetupSkinMaterial :1198-1241, by SkinType. In the suit nothing shines, and what shows of a tail and wings doesn't either: the game works their shine out for bare bodies alone.
    fn shine(&self) -> f32 {
        if self.suit { 0.0 } else { [0.0, 1.0, 300.0, 4.0, 5.0, 200.0, 40.0, 20.0][usize::from(self.d.skin_type & 7)] }
    }

    fn fit(&self) -> Fit {
        Fit { overall: f64::from(self.s.scale), upper: [1.0; 2], lower: [1.0; 2], wing_hand: 1.0, at: [0.0; 3], bones: [0; 3], shine: self.shine() }
    }

    /// How much longer and thicker than the files the torso is; head, neck and tail go by it too.
    fn torso_fit(&self) -> [f64; 2] {
        let l = length(self.d.torso_segment_length);
        [f64::from(l / 1.5), f64::from(torso_thickness(self.d, l) / 0.875)]
    }

    /// DpTorso::CreateSkin :11079-11259.
    fn torso(&self) -> Result<Option<Model>, SohError> {
        let d = self.d;
        let rest = self.skeleton.rest();
        let segment = f64::from(self.s.segment);
        let grown = self.torso_fit();
        let fuzz = 0.05 * grown[1] * f64::from(self.s.scale);
        let mut all: Option<Model> = None;
        for k in 0..rest.back {
            let at = [0.0, segment * (rest.waist as f64 - 1.0 - k as f64), 0.0];
            let fit = Fit { upper: grown, at, bones: [k.saturating_sub(1), k, if k + 1 == rest.back { k } else { k + 1 }], ..self.fit() };
            if let Some(next) = piece(&format!("{}{}", self.prefix(), segment_name(d, k as u32)), &fit)? {
                match &mut all {
                    None => all = Some(next),
                    Some(m) => m.join_segment(next, fuzz),
                }
            }
            if !self.suit && d.looks.torso_crest_size > 0 {
                if let Some(crest) = piece(&format!("{}TorsoCrest{}{}", d.skin_type, d.looks.crest, d.looks.torso_crest_size), &fit)? {
                    match &mut all {
                        None => all = Some(crest),
                        Some(m) => m.put_on(crest),
                    }
                }
            }
        }
        Ok(all)
    }

    /// DpTail::CreateSkin :11445-11480. It comes out through the suit.
    fn tail(&self) -> Result<Option<Model>, SohError> {
        let d = self.d;
        let Some((at, _)) = self.skeleton.rest().tail else { return Ok(None) };
        let name = if d.tail_vertebrae > 0 { format!("{}Tail{}{}", d.skin_type, d.tail_vertebrae * 2 - 1, d.tail_type) } else { format!("{}Tip{}", d.skin_type, d.tail_type) };
        piece(&name, &Fit { lower: self.torso_fit(), at, bones: [TAIL; 3], ..self.fit() })
    }

    /// DpHeadAndNeck::CreateSkin :12757-12988: the heads, and the necks of both in one piece.
    fn heads(&self) -> Result<(Vec<Model>, Option<Model>), SohError> {
        let (d, l) = (self.d, &self.d.looks);
        let rest = self.skeleton.rest();
        let lower = self.torso_fit();
        let fuzz = 0.001 * lower[1] * f64::from(self.s.scale);
        let mut heads = vec![];
        for own in &HEADS[..rest.heads] {
            let fit = Fit { lower, at: rest.head, bones: [*own; 3], ..self.fit() };
            if self.suit {
                heads.extend(piece(&format!("PA{}Skull", d.skin_type), &fit)?);
                continue;
            }
            let Some(mut head) = piece(&format!("{}Skull", d.skin_type), &fit)? else { continue };
            // A crab without eyes, ears, nose or mouth has no piece for that (EYE_, EAR_, NOSE_ and MOUTH_NotApparent, OpenShoresMain@063e763 src/lib/data/biology/dhdna.h:41-124).
            let crab = d.skin_type == 5;
            let face = [("Eye", l.eye, l.eye_size + 1, crab && l.eye == 4), ("Ear", l.ear, l.ear_size + 1, crab && l.ear == 4), ("Nose", l.nose, l.nose_size + 1, crab && l.nose == 3)];
            let more = [("Mouth", l.mouth, l.mouth_size + 1, crab && l.mouth == 5), ("Horn", l.horn, l.horn_size, l.horn_size == 0), ("HeadCrest", l.crest, l.head_crest_size, l.head_crest_size == 0)];
            for (what, kind, size, none) in face.into_iter().chain(more) {
                if none {
                    continue;
                }
                if let Some(p) = piece(&format!("{}{what}{kind}{size}", d.skin_type), &fit)? {
                    head.join_face(p, fuzz);
                }
            }
            heads.push(head);
        }
        if rest.neck == 0 {
            return Ok((heads, None));
        }
        // SetThisBone is called twice there, for its own and for the next, so the next stays the head. The groups of a neck name their bones themselves.
        let (before, own) = match rest.neck {
            2 | 3 => (NECK, NECK + rest.neck - 1),
            _ => (NECK, NECK),
        };
        let at = sub(&rest.head, &[0.0, f64::from(self.s.segment) / 2.5 * rest.neck as f64, 0.0]);
        let fit = Fit { lower, at, bones: [before, own, HEADS[rest.heads - 1]], ..self.fit() };
        Ok((heads, piece(&format!("{}Neck{}{}", self.prefix(), rest.neck, rest.heads), &fit)?))
    }

    /// DpArmAndHand::CreateSkin :13761-13870 and DpLegAndFoot::CreateSkin :16627-16705: the limbs, and the wings. Those who have several pairs of arms have one of wings at most, the last.
    fn limbs(&self) -> Result<(Vec<Model>, Vec<Model>), SohError> {
        let d = self.d;
        let rest = self.skeleton.rest();
        let prefix = self.prefix();
        let side = |l: &Limb| if l.left { "Left" } else { "Right" };
        // By the DNA's numbers, not the feet: how much longer and thicker than the files. The game works in doubles here.
        let half = |long: u8, thick: u8| {
            let long = f64::from(length(long)) / 1.5;
            [long, f64::from(thickness(thick)) / 0.5 * long]
        };
        let end = |n: u8| f64::from(length(n) / 4.0 / 0.5);
        let (mut limbs, mut wings) = (vec![], vec![]);
        for l in &rest.arms {
            let fit = Fit { upper: half(d.upper_arm_length, d.upper_arm_thickness), lower: half(d.fore_arm_length, d.fore_arm_thickness), at: l.joints[0], bones: l.bones, ..self.fit() };
            if l.wing {
                wings.extend(piece(&format!("Wing{}{}", side(l), d.arm_type), &Fit { wing_hand: end(d.hand_length), ..fit })?);
                continue;
            }
            // An arm of one whose last pair are wings is a plain one (Init :1628-1640).
            let (arm, hand) = if self.suit { (String::new(), String::new()) } else { (if d.arm_type > 1 { 0 } else { d.arm_type }.to_string(), d.hand_type.to_string()) };
            limbs.extend(piece(&format!("{prefix}Arm{}{arm}", side(l)), &fit)?);
            limbs.extend(piece(&format!("{prefix}Hand{}{hand}", side(l)), &Fit { lower: [end(d.hand_length), fit.lower[1]], at: l.joints[2], ..fit })?);
        }
        for l in &rest.legs {
            let fit = Fit { upper: half(d.thigh_length, d.thigh_thickness), lower: half(d.calf_length, d.calf_thickness), at: l.joints[0], bones: l.bones, ..self.fit() };
            let (leg, foot) = if self.suit { (String::new(), u8::from(d.bends_at_ankle())) } else { (d.looks.leg.to_string(), d.foot_type) };
            limbs.extend(piece(&format!("{prefix}Leg{}{leg}", side(l)), &fit)?);
            limbs.extend(piece(&format!("{prefix}Foot{}{foot}", side(l)), &Fit { lower: [end(d.foot_length), fit.lower[1]], at: l.joints[2], ..fit })?);
        }
        Ok((limbs, wings))
    }

    // ---------------------------------------------------------------- looks (SelectTextures :1036-1115, SetupSkinMaterial :1246-1288, RenderSkin :2262-2436)

    /// The first word of the skin's pictures.
    fn skin_name(&self) -> &'static str {
        match self.d.skin_type {
            2 | 7 => "Skin",
            0 | 5 => "Exo",
            1 | 6 => "Scales",
            _ => "FurFeathers",
        }
    }

    /// Bare skin. A picture has four skins side by side in two rows, the first row at its top.
    fn bare_look(&self) -> SkinLook {
        let cell = |n: u8| [f32::from(n & 3) / 4.0, if n & 4 != 0 { 0.75 } else { 0.0 }];
        let ([u, v], [bu, bv]) = (cell(self.d.looks.top_skin), cell(self.d.looks.bottom_skin));
        // Its glow (of a body that attacks with radiation) never reaches the shader, and no piece can be seen through: see `SkinLook`.
        SkinLook { skin: Some(format!("{}.png", self.skin_name())), skin_offset: [u, v, bu, bv], ..SkinLook::default() }
    }
    /// The suit's cloth, or its helmet's, in place of the skin.
    fn armor_look(&self, picture: String) -> SkinLook {
        SkinLook { skin: None, clothes: Some(picture), clothes_offset_wear: [0.0, 0.0, 1.0], ..self.bare_look() }
    }
    fn head_look(&self) -> SkinLook {
        // PA<skinType>Skull.3dsN has its own dedicated helmet UV layout, even for API 1.3 Vacsuit/Armor outfits.
        if self.suit { self.armor_look(format!("Vac{}Helmet.png", self.d.skin_type)) } else { self.bare_look() }
    }
    fn neck_look(&self) -> SkinLook {
        match self.outfit_kind {
            Some(kind) if kind.is_suit_mesh() => self.armor_look(kind.overlay_file().to_owned()),
            _ if self.suit => self.armor_look("VacSuit.png".to_owned()),
            _ => self.bare_look(),
        }
    }
    /// All uniforms are one picture (:2384-2416); API 1.3 outfits use 4-column organic sheets or full `[0,1]` PA sheets.
    fn body_look(&self) -> SkinLook {
        if let Some(kind) = self.outfit_kind {
            if kind.is_suit_mesh() {
                return self.armor_look(kind.overlay_file().to_owned());
            }
            let u_shift = f32::from(skin_family_of(self.d.skin_type)) * 0.25;
            return SkinLook {
                clothes: Some(kind.overlay_file().to_owned()),
                clothes_offset_wear: [u_shift, 0.0, 2.0],
                ..self.bare_look()
            };
        }
        if self.suit {
            return self.armor_look("VacSuit.png".to_owned());
        }
        SkinLook { clothes: Some(format!("{}Clothes.png", self.skin_name())), clothes_offset_wear: [0.0, 1.0, 2.0], ..self.bare_look() }
    }
    fn wing_look(&self) -> SkinLook {
        let down = f32::from(self.d.looks.wing) / 8.0;
        let v = if down > 0.0 { 1.0 - down } else { 0.0 };
        SkinLook { skin: Some("Wings.png".to_owned()), skin_offset: [0.0, v, 0.0, v], ..SkinLook::default() }
    }

    /// Models of one look as they are drawn (LoadModel, au3:1892-2442). Corners that are alike are one. A face at a vertex that hangs on no bone is left out: the game has no number for where
    /// it is, so it isn't seen there either.
    fn drawn(&self, models: &[Model], look: SkinLook, material_tag: &str) -> Skin {
        let mut out = Skin { look, material_tag: material_tag.to_owned(), ..Skin::default() };
        let mut known: HashMap<[u32; 18], u32> = HashMap::new();
        for m in models {
            for o in &m.objects {
                let belly: Vec<&Group> = o.groups.iter().filter(|g| g.kind == Kind::Belly).collect();
                let at: Vec<[f32; 3]> = o.vertices.iter().map(|v| if o.stretched { v.at } else { narrow(&o.stretch(&v.at)) }).collect();
                let hangs = |v: &usize| o.vertices[*v].weight.iter().sum::<f32>() > 0.0;
                for (n, (corners, normals)) in o.faces.iter().enumerate().filter(|(_, f)| f.0.iter().all(hangs)) {
                    let shine = m.shine_of(o, n);
                    let mut corner = |k: usize, side: f64| {
                        let v = &o.vertices[corners[k]];
                        let (at, normal) = (at[corners[k]], narrow(&scale(&normals[k], side)));
                        let top = if belly.iter().any(|g| g.points.contains_key(&place(&v.at))) { 0.0 } else { 1.0 };
                        let mut key = [0u32; 18];
                        let all = at.iter().chain(&normal).chain(&v.uv).chain([&shine, &top]).chain(&v.weight).map(|x| x.to_bits()).chain(v.bone.iter().map(|b| u32::from(*b)));
                        key.iter_mut().zip(all).for_each(|(k, x)| *k = x);
                        *known.entry(key).or_insert_with(|| {
                            out.pos.push(at);
                            out.normal.push(normal);
                            out.uv.push(v.uv);
                            out.shine.push(shine);
                            out.top.push(top);
                            out.bone.push(v.bone);
                            out.weight.push(v.weight);
                            out.pos.len() as u32 - 1
                        })
                    };
                    // The game draws 0, 1, 2 as the back and 0, 2, 1 as the front, clockwise both; here they are turned.
                    let back = o.two_sided.then(|| [0, 2, 1].map(|k| corner(k, -1.0)));
                    let front = [0, 1, 2].map(|k| corner(k, 1.0));
                    out.faces.extend(back.into_iter().chain([front]));
                }
            }
        }
        out
    }
}

/// What a segment of the back is at its upper end or its lower: which limbs grow there, and whether the body ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum End {
    Plain,
    Arms,
    Legs,
}

/// Which piece a segment of the back is, from the neck down (TorsoSegment :9943-10158, and its names :11144-11203, which don't tell a tail from none).
fn segment_name(d: &Dna, k: u32) -> &'static str {
    let back = u32::from(d.torso_vertebrae);
    let waist = d.waist();
    let mut arms = d.arm_vertices();
    let legs = if d.leg_pairs > 0 { (back + 1 - arms).max(1).min(u32::from(d.leg_pairs)) } else { 0 };
    if d.has_wings() && arms > 0 {
        // Wings don't grow at a vertex of the back.
        arms -= 1;
    }
    let between = |n: u32| legs == 3 && n == (back - waist) / 2 + waist;
    let (first, last) = (k == 0, k + 1 == back);
    let upper = if k < arms {
        End::Arms
    } else if k >= waist && legs > 0 && (first || k == waist || between(k)) {
        End::Legs
    } else {
        End::Plain
    };
    let n = k + 1;
    let lower = if n < arms {
        End::Arms
    } else if n >= waist && legs > 0 && (n == waist || if last { legs > 1 } else { between(n) }) {
        End::Legs
    } else {
        End::Plain
    };
    match (first, upper, lower, last) {
        // From the neck.
        (true, End::Plain, End::Plain, true) if d.tail_vertebrae > 0 => "TopLimbToButt",
        (true, End::Plain, End::Plain | End::Legs, true) => "NoLimbClosedToButt",
        (true, End::Plain, End::Arms, true) => if d.tail_vertebrae > 0 { "TopLimbToButt" } else { "NoLimbClosedToArmClosed" },
        (true, End::Plain, End::Arms, false) => "NoLimbToArm",
        (true, End::Plain, End::Plain, false) => "NoLimbClosedToNoLimb",
        (true, End::Plain, End::Legs, false) => "TopLimbToLeg",
        // From the shoulders under it.
        (true, End::Arms, End::Plain | End::Legs, true) => "TopLimbToButt",
        (true, End::Arms, End::Arms, true) => "TopToTop",
        (true, End::Arms, End::Arms, false) => "TopLimbToArm",
        (true, End::Arms, End::Plain, false) => "TopLimbToNoLimb",
        (true, End::Arms, End::Legs, false) => "TopLimbToLeg",
        // From the hips under it.
        (true, End::Legs, End::Plain, true) => "LegToButt",
        (true, End::Legs, End::Legs, true) => if d.tail_vertebrae > 0 { "LegClosedToButt" } else { "NoLimbClosedToButt" },
        (true, End::Legs, End::Legs, false) => "LegClosedToLeg",
        (true, End::Legs, End::Plain, false) => "LegClosedToNoLimb",
        // From another segment.
        (false, End::Arms, End::Plain | End::Legs, true) => "ArmToButt",
        (false, End::Arms, End::Arms, true) => "ArmToArmClosed",
        (false, End::Arms, End::Arms, false) => "ArmToArm",
        (false, End::Arms, End::Plain, false) => "ArmToNoLimb",
        (false, End::Arms, End::Legs, false) => "ArmToLeg",
        (false, End::Plain, End::Plain | End::Legs, true) => "NoLimbToButt",
        (false, End::Plain, End::Arms, false) => "NoLimbToArm",
        (false, End::Plain, End::Plain, false) => "NoLimbToNoLimb",
        (false, End::Plain, End::Legs, false) => "NoLimbToLeg",
        (false, End::Legs, End::Plain | End::Legs, true) => "LegToButt",
        (false, End::Legs, End::Plain, false) => "LegToNoLimb",
        (false, End::Legs, End::Legs, false) => "LegToLeg",
        // Arms under hips, or a last vertex with arms after a plain one: the game has no piece for them.
        _ => "ModelMissing",
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::preview::character::Looks;
    use crate::render::library::give_file;
    use std::sync::Once;

    /// Nobody gives a native test the files of the pieces: from the package, once.
    pub(crate) fn bodies() {
        static GIVEN: Once = Once::new();
        GIVEN.call_once(|| {
            for f in std::fs::read_dir(format!("{}/../../../assets/bodies", env!("CARGO_MANIFEST_DIR"))).unwrap() {
                let f = f.unwrap();
                let name = f.file_name().into_string().unwrap();
                if name.ends_with(".3dsN") {
                    give_file(Bundled::Bodies, &name, Some(std::fs::read(f.path()).unwrap()));
                }
            }
        });
    }

    /// Lists as long as one another, corners that are there, bones that are, and shares that come to 1 (but for the five files `weigh` names).
    fn hold_together(f: &Figure) {
        for s in &f.skins {
            let n = s.pos.len();
            assert!([s.normal.len(), s.uv.len(), s.shine.len(), s.top.len(), s.bone.len(), s.weight.len()].iter().all(|l| *l == n) && s.faces.iter().flatten().all(|v| (*v as usize) < n));
            assert!(s.pos.iter().flatten().all(|x| x.is_finite()) && s.bone.iter().flatten().all(|b| usize::from(*b) < crate::figure::BONES));
        }
    }

    /// The feet end where preview/figure.rs measures them, by the same files read by hand; and each outfit has its pictures.
    #[test]
    fn the_default_human_is_dressed_and_as_long_as_measured() {
        bodies();
        let who = Character::DEFAULT_HUMAN;
        for (wears, pictures) in [(Outfit::Suit, vec!["Vac2Helmet.png", "VacSuit.png", "VacSuit.png"]), (Outfit::Uniform, vec!["Skin.png", "Skin.png", "SkinClothes.png"])] {
            let f = figure_of(&who, wears).unwrap();
            hold_together(&f);
            assert_eq!(f.skins.iter().map(|s| s.look.clothes.as_deref().or(s.look.skin.as_deref()).unwrap()).collect::<Vec<_>>(), pictures);
            assert!(f.skins.iter().flat_map(|s| &s.weight).all(|w| (w.iter().sum::<f32>() - 1.0).abs() < 1e-4));
            let suit = wears == Outfit::Suit;
            let ankle = Skeleton::of(&who, wears).rest().legs[0].joints[2][1] as f32;
            // Of the foot alone: arms lie along +y too, beyond them.
            let body = &f.skins[2];
            let foot = |v: &usize| body.bone[*v][body.weight[*v].iter().position(|w| *w > 0.5).unwrap_or(0)] == 41;
            let toe = (0..body.pos.len()).filter(foot).map(|v| body.pos[v][1]).fold(f32::MIN, f32::max);
            assert!((toe - ankle - Sizes::of(&who.dna, suit).foot(suit)[0]).abs() < 1e-3, "{toe} {ankle}");
        }
    }

    /// Every kind of skin, with limbs, heads, tails and wings of all sorts, finds its pieces.
    #[test]
    fn any_body_has_its_pieces() {
        bodies();
        for k in 0..96u8 {
            let l = Looks { eye: k % 8, eye_size: k % 4, ear: k / 3 % 8, nose: k / 5 % 8, mouth: k / 7 % 8, horn: k % 4, horn_size: k / 4 % 4, torso_crest_size: k / 8 % 4, crest: k / 2 % 4, leg: k % 4, ..Dna::DEFAULT_HUMAN.looks };
            let dna = Dna {
                skin_type: k % 8,
                arm_pairs: k / 8 % 4,
                leg_pairs: k / 2 % 4,
                arm_type: k / 9 % 8,
                heads: k / 11 % 2,
                neck_vertebrae: k / 3 % 4,
                torso_vertebrae: k / 5 % 8,
                tail_type: k / 13 % 4,
                tail_vertebrae: k / 6 % 4,
                hand_type: k / 10 % 8,
                foot_type: k / 12 % 8,
                looks: l,
                ..Dna::DEFAULT_HUMAN
            };
            hold_together(&figure_of(&Character { dna, ..Character::DEFAULT_HUMAN }, if k % 3 == 0 { Outfit::Suit } else { Outfit::Uniform }).unwrap());
        }
    }
}

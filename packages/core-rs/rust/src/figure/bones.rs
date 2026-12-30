// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Job 3: how the bones stand in a pose (AnimatePose, OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:4881-6765), and the change from one pose to the next.
//! A line number alone is that file's.
//!
//! **The rest frame**: x right, y ahead, z up, the origin at the waist. The body lies face down with its neck along +y and its tail along -y; every arm and leg points straight ahead, along
//! +y, from its own joint (InitBoneMatrices :1670). A bone takes a point of that to where the pose has it. Joints turn one after another, each about where the last turn has left it, in the
//! game's order: the turns don't commute.
//!
//! Angles are f32 and matrices f64, as in the game. It takes the arc cosine of a leg that is just too short for its seat and gets no number, so that nothing is drawn; here the leg is straight.
//!
//! Left out: attacks, gestures, death, flight, hands that carry something.

use super::{Bone, Outfit, OutfitKind, BONES};
use crate::js::jsmath::{acos, asin, atan, atan2, cos, sin};
use crate::model::mat4::Mat4;
use crate::preview::body::Pose;
use crate::preview::character::{Character, Dna};
use crate::preview::figure::{thickness, Sizes};
use crate::vec3::{add, sub, Vec3};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

const DEG: f32 = PI / 180.0;
/// The first bone of each (DhDNA::BONES, OpenShoresMain@063e763 src/lib/data/biology/dhdna.h:290-309).
pub(crate) const HEADS: [usize; 2] = [7, 12];
const TAIL: usize = 17;
const ARMS: usize = 23;
const LEGS: usize = 41;
/// Angle between two necks (:5770).
const NECKS_APART: f32 = 40.0 * DEG;
/// ARM_*, OpenShoresMain@063e763 src/lib/data/biology/dhdna.h:29-36.
const WING_BUTTERFLY: u8 = 2;
const WING_DRAGONFLY: u8 = 3;
const WING_FAIRY: u8 = 4;
const WING_FEATHERED: u8 = 5;
const WING_LEATHERY: u8 = 6;

/// How a body is held at one moment.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Posed {
    pub pose: Pose,
    /// The clock of the body's rhythm (DhDNA::Rhythm): the run's, so everybody of one body steps in time, as in the game.
    pub seconds: f64,
    /// Measures::speed_mod, the poses' `encSpeed`.
    pub burden: f32,
    /// CurrentHeadTilt, radians, up is positive.
    pub head: f32,
    /// m_RenderedHeadTurn: how far one is turned to the left in a seat that doesn't turn (`turned_in_seat`). The body stays straight in it, and the head alone goes along.
    pub turn: f32,
}

/// How far a body is turned from its station, for one whose seat doesn't turn (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:2585-2593). Both in the ship's frame.
pub fn turned_in_seat(body: &Mat4, station: &Mat4) -> f32 {
    let along = |k: usize| (0..3).map(|r| body[r * 4] * station[r * 4 + k]).sum::<f64>();
    atan2(along(1), along(0)) as f32
}

/// An arm, a leg or a wing at rest.
#[derive(Clone, Debug)]
pub struct Limb {
    /// Upper arm, forearm and hand, or thigh, calf and foot: places in `Skeleton::bones`' list.
    pub bones: [usize; 3],
    /// Where each of the three begins: shoulder, elbow and wrist, or hip, knee and ankle.
    pub joints: [Vec3; 3],
    pub left: bool,
    /// From 0.
    pub pair: usize,
    pub wing: bool,
}

/// Where a body's joints are at rest (the parts' OneTimeCalcs). The skin's pieces are set at the same places.
#[derive(Clone, Debug)]
pub struct Rest {
    /// Segments of the back; the first `waist` of them are over the waist.
    pub back: usize,
    pub waist: usize,
    pub heads: usize,
    /// Joints of a neck beside the head's own.
    pub neck: usize,
    pub foot_of_neck: Vec3,
    /// The middle of a head.
    pub head: Vec3,
    /// Where a tail begins and how many bones it has.
    pub tail: Option<(Vec3, usize)>,
    /// Left before right, pair by pair.
    pub arms: Vec<Limb>,
    pub legs: Vec<Limb>,
}

/// What of a body no pose changes. The sizes are `preview::figure::Sizes`, so that the eyes are where the camera has them.
#[derive(Clone, Debug)]
pub struct Skeleton {
    pub who: Character,
    pub wears: Outfit,
}

impl Skeleton {
    pub fn of(who: &Character, wears: Outfit) -> Skeleton {
        Skeleton { who: *who, wears }
    }

    /// Construct a skeleton for any API 1.3 `OutfitKind` (`Vacsuit`/`Armor` use PA suit sizing).
    pub fn of_kind(who: &Character, outfit: OutfitKind) -> Skeleton {
        Skeleton {
            who: *who,
            wears: if outfit.is_suit_mesh() { Outfit::Suit } else { Outfit::Uniform },
        }
    }

    pub(crate) fn sizes(&self) -> Sizes<'_> {
        Sizes::of(&self.who.dna, self.wears == Outfit::Suit)
    }

    pub fn rest(&self) -> Rest {
        rest(&self.sizes())
    }

    /// Standing-pose joint pivot positions in the frame of `rest_bones` (already shifted by `hip_height` when floor-origin).
    pub(crate) fn joint_pivots(&self, rest_bones: &[Bone], hip_height: f32) -> Vec<[f32; 3]> {
        let s = self.sizes();
        let rest_data = rest(&s);
        let segment = f64::from(s.segment);
        let mut pivots = vec![[0.0f32, 0.0f32, hip_height]; BONES];
        let xform = |bone: usize, p: &Vec3| -> [f32; 3] {
            let b = wide(&rest_bones[bone]);
            let v = at(&b, p);
            [v[0] as f32, v[1] as f32, v[2] as f32]
        };
        for k in 0..rest_data.back.min(7) {
            let pt = [0.0, segment * (rest_data.waist as f64 - 1.0 - k as f64), 0.0];
            pivots[k] = xform(k, &pt);
        }
        let neck_step = segment / 2.0;
        for &first in HEADS.iter().take(rest_data.heads) {
            pivots[first] = xform(first, &rest_data.head);
            for n in 0..rest_data.neck {
                let bone = first + rest_data.neck - n;
                if bone < BONES {
                    let pt = add(&rest_data.foot_of_neck, &[0.0, n as f64 * neck_step, 0.0]);
                    pivots[bone] = xform(bone, &pt);
                }
            }
        }
        if let Some((root, count)) = rest_data.tail {
            let step = segment * 2.0 / 3.0;
            for k in 0..count.min(6) {
                let bone = TAIL + k;
                if bone < BONES {
                    let pt = tail_joint(&root, step, k);
                    pivots[bone] = xform(bone, &pt);
                }
            }
        }
        for l in rest_data.arms.iter().chain(&rest_data.legs) {
            for n in 0..3 {
                if l.bones[n] < BONES {
                    pivots[l.bones[n]] = xform(l.bones[n], &l.joints[n]);
                }
            }
        }
        pivots
    }

    /// All `BONES` of them, the origin at the body's (`Body::at`).
    pub fn bones(&self, p: &Posed) -> Vec<Bone> {
        let s = self.sizes();
        let mut now = Posing { d: &self.who.dna, left_handed: self.who.left_handed, rest: rest(&s), hip: s.middle(p.pose, false), p, s, bones: vec![AT_REST; BONES] };
        now.legs();
        now.tail();
        let back = now.back();
        now.heads();
        now.arms();
        now.wings(back);
        // CGOffset: lying down, the origin is the head one looks out of.
        let origin = if p.pose.origin_at_head() { now.head_at(usize::from(now.rest.heads > 1 && !self.who.left_handed)) } else { [0.0; 3] };
        now.bones.iter().map(|b| placed(b, &origin, p.turn)).collect()
    }
}

fn rest(s: &Sizes<'_>) -> Rest {
    let d = s.d;
    let segment = f64::from(s.segment);
    let (back, waist) = (usize::from(d.torso_vertebrae), d.waist() as usize);
    let wide = f64::from(s.torso_wide);
    let below = (back - waist.min(back)) as f64;
    // Without a back the limbs sit close together.
    let across = |x: f64| if back == 0 { x / 3.0 } else { x };
    let (arm_vertices, _) = vertices(d);

    // :13901-13971.
    let arm = |pair: usize, left: bool| {
        // Of several pairs with wings the last alone are wings (Init :1628-1640).
        let wing = d.has_wings() && pair + 1 == usize::from(d.arm_pairs);
        let side = if left { -1.0 } else { 1.0 };
        let (root, longer) = if wing {
            let y = segment * waist as f64 - if back == 0 { 0.0 } else { segment / 2.0 };
            ([side * across(wide / 4.0), y, across(f64::from(s.torso_thick) / 2.0)], 1.5)
        } else {
            let thick = f64::from(thickness(d.upper_arm_thickness) * (s.upper_arm * 0.5));
            let down = pair % arm_vertices.max(1);
            ([side * across(wide / 2.0 * 1.25 + thick / 3.0), segment * (waist as f64 - down as f64), 0.0], 1.0)
        };
        limb(ARMS, pair, left, wing, root, f64::from(s.upper_arm) * longer, f64::from(s.fore_arm) * longer)
    };
    // :17724-17767. The first pair is at the waist, the second at the end of the back, the third between them.
    let leg = |pair: usize, left: bool| {
        let y = match pair {
            0 => 0.0,
            1 => -segment * below,
            _ => -segment * (below / 2.0).floor(),
        };
        let thick = f64::from(thickness(d.thigh_thickness) * (s.thigh * 0.5)) / 2.0;
        let mut hip = wide / 2.0;
        if hip > thick {
            hip -= thick / 2.0;
        }
        let hip = across(hip.max(thick));
        limb(LEGS, pair, left, false, [if left { -hip } else { hip }, y, 0.0], f64::from(s.thigh), f64::from(s.calf))
    };
    let pairs = |n: u8| (0..usize::from(n)).flat_map(|k| [(k, true), (k, false)]);

    let neck = d.neck_count();
    let foot_of_neck = [0.0, segment * waist as f64, 0.0];
    let short = segment / 2.5;
    Rest {
        back,
        waist,
        heads: usize::from(d.heads) + 1,
        neck,
        foot_of_neck,
        head: add(&foot_of_neck, &[0.0, if neck == 0 { 0.0 } else { short * neck as f64 - short / 4.0 }, 0.0]),
        tail: (d.tail_type != 0).then(|| ([0.0, -segment * below, 0.0], (usize::from(d.tail_vertebrae) * 2).max(1))),
        arms: pairs(d.arm_pairs).map(|(k, left)| arm(k, left)).collect(),
        legs: pairs(d.leg_pairs).map(|(k, left)| leg(k, left)).collect(),
    }
}

fn limb(first: usize, pair: usize, left: bool, wing: bool, root: Vec3, upper: f64, lower: f64) -> Limb {
    let end = first + pair * 6 + if left { 0 } else { 3 };
    let middle = add(&root, &[0.0, upper, 0.0]);
    Limb { bones: [end + 2, end + 1, end], joints: [root, middle, add(&middle, &[0.0, lower, 0.0])], left, pair, wing }
}

/// ArmVertices and LegVertices: at how many places of the back arms and legs grow (OpenShoresMain@063e763 src/lib/data/biology/dhdna.cpp:441-496).
fn vertices(d: &Dna) -> (usize, usize) {
    let (arms, legs, all) = (usize::from(d.arm_pairs), usize::from(d.leg_pairs), usize::from(d.torso_vertebrae) + 1);
    if all == 1 {
        return (arms.min(1), legs.min(1));
    }
    let for_arms = if legs > 0 { (all * arms / (arms + legs)).clamp(1, all - 1) } else { all };
    let for_arms = for_arms.min(arms);
    (for_arms, (all - for_arms).max(1).min(legs))
}

/// A bone while it is worked out: `Bone` in f64.
type At = [f64; 12];
const AT_REST: At = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];

#[derive(Clone, Copy)]
enum Axis {
    X,
    Y,
    Z,
}

fn at(m: &At, p: &Vec3) -> Vec3 {
    [0, 4, 8].map(|r| m[r] * p[0] + m[r + 1] * p[1] + m[r + 2] * p[2] + m[r + 3])
}
fn moved(m: &mut At, by: &Vec3) {
    (0..3).for_each(|r| m[r * 4 + 3] += by[r]);
}
/// Turned about a point, right-handed (RotateX, RotateY, RotateZ: OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:1278-1487).
fn turn(m: &mut At, about: &Vec3, axis: Axis, a: f32) {
    if a == 0.0 {
        return;
    }
    let (i, j) = match axis {
        Axis::X => (1, 2),
        Axis::Y => (2, 0),
        Axis::Z => (0, 1),
    };
    let (c, s) = (cos(f64::from(a)), sin(f64::from(a)));
    m[i * 4 + 3] -= about[i];
    m[j * 4 + 3] -= about[j];
    for k in 0..4 {
        let (x, y) = (m[i * 4 + k], m[j * 4 + k]);
        m[i * 4 + k] = x * c - y * s;
        m[j * 4 + k] = x * s + y * c;
    }
    m[i * 4 + 3] += about[i];
    m[j * 4 + 3] += about[j];
}

/// From the frame of the waist to the body's own.
fn placed(b: &At, origin: &Vec3, turned: f32) -> Bone {
    let mut b = *b;
    moved(&mut b, &origin.map(|x| -x));
    turn(&mut b, &[0.0; 3], Axis::Z, -turned);
    b.map(|x| x as f32)
}

fn sinf(x: f32) -> f32 {
    sin(f64::from(x)) as f32
}
/// Of what is no triangle: the nearest that is one.
fn acosf(x: f32) -> f32 {
    if x.is_nan() { 0.0 } else { acos(f64::from(x.clamp(-1.0, 1.0))) as f32 }
}
fn asinf(x: f32) -> f32 {
    if x.is_nan() { 0.0 } else { asin(f64::from(x.clamp(-1.0, 1.0))) as f32 }
}
/// The Law of Cosines: the angle between `a` and `b` in a triangle whose third side is `c`.
fn between(a: f32, b: f32, c: f32) -> f32 {
    acosf((c * c - a * a - b * b) / (-2.0 * a * b))
}
/// From knee to toe, and the angle of that line to the calf.
fn to_toe(calf: f32, foot: f32) -> (f32, f32) {
    let a = atan(f64::from(foot / calf)) as f32;
    (calf / cos(f64::from(a)) as f32, a)
}

/// AuPose::Rhythm: beats for each of the body's own (OpenShoresMain@063e763 src/lib/global/core/aupose.cpp:25-218). 0: it keeps still.
pub(crate) fn beats(p: Pose) -> f32 {
    match p {
        Pose::StandWalk | Pose::LadderClimb | Pose::Jump => 1.0,
        Pose::StandRun => 2.0,
        Pose::CrouchCreep | Pose::TreadWater => 0.5,
        Pose::SitOnGroundCreep => 0.3,
        Pose::ProneCreep => 0.35,
        Pose::Swim => 0.75,
        Pose::SwimFast => 0.85,
        Pose::Fly | Pose::Hover => FLY,
        Pose::FlyFast => FLY_FAST,
        Pose::Glide => 0.0,
        _ => 0.0,
    }
}
/// AuPose::Lash, AuPose::Fly, and AuPose::FlyFast.
const LASH: f32 = 1.0;
const FLY: f32 = 2.5;
const FLY_FAST: f32 = 3.0;

/// FUZZ, OpenShoresMain@063e763 src/lib/math/aumath.h.
const FUZZ: f64 = 0.00001;

/// Later pairs step out of time with the first.
fn pair_late(pairs: u8, pair: usize) -> f32 {
    match (pairs, pair) {
        (2, 1) => PI,
        (3, k) => PI * 2.0 / 3.0 * k as f32,
        _ => 0.0,
    }
}

/// Angles at the three joints of a limb: at hip, knee and ankle, or shoulder, elbow and wrist.
type Angles = [f32; 3];

#[derive(Clone, Copy, PartialEq)]
enum Which {
    All,
    /// The first pair.
    Front,
    Rear,
}

struct Posing<'a> {
    d: &'a Dna,
    left_handed: bool,
    s: Sizes<'a>,
    rest: Rest,
    p: &'a Posed,
    /// The waist over the ground, or the ankle in place of it where there is one (CGHeight(false)).
    hip: f32,
    bones: Vec<At>,
}

impl Posing<'_> {
    /// DhDNA::Rhythm (OpenShoresMain@063e763 src/lib/data/biology/dhdna.cpp:1290-1302), -1 to 1.
    fn rhythm(&self, beats: f32, late: f32, slowed: bool) -> f32 {
        let seconds = self.p.seconds * if slowed { f64::from(self.p.burden) } else { 1.0 };
        let cycles = seconds * f64::from(beats) / f64::from(self.d.cycle_s());
        if beats == 0.0 { 0.0 } else { sinf((cycles.fract() * std::f64::consts::TAU) as f32 + late) }
    }

    /// Turns a limb at one of its joints, with all that hangs on it.
    fn bend(&mut self, l: &Limb, joint: usize, axis: Axis, a: f32) {
        let about = at(&self.bones[l.bones[joint]], &l.joints[joint]);
        for k in &l.bones[joint..] {
            turn(&mut self.bones[*k], &about, axis, a);
        }
    }

    // --- Legs

    /// PositionLegs :5800-6230.
    fn legs(&mut self) {
        let p = self.p.pose;
        match p {
            Pose::StationSit | Pose::TurretSit => self.legs_so(Which::All, 20.0, p),
            Pose::LadderClimb => {
                self.legs_so(Which::Rear, 5.0, Pose::StandWalk);
                self.legs_so(Which::Front, 15.0, p);
            }
            _ => {
                let apart = match p {
                    Pose::StandWalk | Pose::CrouchCreep => 5.0,
                    Pose::StandRun => 1.0,
                    Pose::Jump | Pose::TreadWater => 10.0,
                    Pose::Prone => -1.0,
                    Pose::ProneCreep => -5.0,
                    Pose::Swim | Pose::SwimFast => 3.0,
                    _ => 20.0,
                };
                self.legs_so(Which::Rear, apart, p);
                self.legs_so(Which::Front, apart, p);
            }
        }
    }

    fn legs_so(&mut self, which: Which, apart: f32, how: Pose) {
        let legs = self.rest.legs.clone();
        let meant = |l: &Limb| match which {
            Which::All => true,
            Which::Front => l.pair == 0,
            Which::Rear => l.pair != 0,
        };
        for l in legs.iter().filter(|l| meant(l)) {
            // SpreadLegs :8038-8105: those at one hip fan out, the last pair least.
            let at_hip = |x: &&Limb| x.joints[0] == l.joints[0];
            let each = if self.under_hip(self.s.standing(false)) { apart * DEG } else { PI / (legs.iter().filter(at_hip).count() + 1) as f32 };
            let splay = legs.iter().filter(at_hip).filter(|x| meant(x) && x.pair >= l.pair).fold(0.0, |sum, _| sum + each);
            self.leg(l, how, splay);
        }
    }

    /// DoesTouchGroundBelowJoint :17690-17722: whether a foot can stand right under its hip.
    fn under_hip(&self, hip: f32) -> bool {
        let (d, thigh, calf, foot) = (self.d, self.s.thigh, self.s.calf, self.foot());
        // Those with a shell always splay their legs, and those with several at one place.
        if self.shelled() || usize::from(d.leg_pairs) > vertices(d).1 || (d.bends_at_ankle() && hip < foot) {
            return false;
        }
        let shin = if d.bends_at_ankle() { to_toe(calf, foot).0 } else { calf + foot };
        !(thigh + shin <= hip || hip + shin <= thigh || hip + thigh <= shin)
    }

    /// IsExoskeletal.
    fn shelled(&self) -> bool {
        matches!(self.d.skin_type, 0 | 5)
    }
    fn foot(&self) -> f32 {
        self.s.foot(self.s.suit)[0]
    }

    /// CalcStandAngles :16707-16855.
    fn leg_stands(&self) -> Angles {
        let (hip, thigh, calf, foot) = (self.hip, self.s.thigh, self.s.calf, self.foot());
        let ankle = self.d.bends_at_ankle();
        let bend = if ankle { FRAC_PI_2 } else { 0.0 };
        if self.under_hip(hip) {
            let (shin, a) = match ankle {
                // A short foot stands on its heel, a long one on its toes.
                true if foot < thigh && foot < calf => (calf, 0.0),
                true => to_toe(calf, foot),
                false => (calf + foot, 0.0),
            };
            return [between(thigh, hip, shin) - FRAC_PI_2, between(thigh, shin, hip) - a - PI, bend];
        }
        let (shin, a) = if ankle { to_toe(calf, foot) } else { (calf + foot, 0.0) };
        let mut raised = FRAC_PI_4;
        let mut knee = 0.0;
        let knee_high = hip + sinf(raised) * thigh;
        if knee_high <= shin {
            knee = acosf(knee_high / shin) + (FRAC_PI_2 - raised) - a;
        } else if thigh + shin > hip {
            raised = asinf((shin - hip) / thigh);
            knee = FRAC_PI_2 - raised - a;
        }
        [raised, knee - PI, bend]
    }

    fn leg(&mut self, l: &Limb, how: Pose, splay: f32) {
        let d = self.d;
        let late = pair_late(d.leg_pairs, l.pair);
        let left = if l.left { PI } else { 0.0 };
        // Running and creeping, two pairs of legs go left and right together, and so does one with hands that walk.
        let together = d.leg_pairs == 2 || (d.leg_pairs == 1 && d.walks_on_hands());
        let stands = self.leg_stands();
        let [mut hip, mut knee, mut ankle] = stands;
        let mut out = splay;
        // Legs that stick out to the side swing there, and not ahead.
        let aside = sinf(splay.abs()) * 0.8;
        let sweep = |share: f32| (if splay > FRAC_PI_2 { PI - splay } else { splay }) * aside / share;
        let lies = if d.leg_pairs == 1 && splay < FRAC_PI_4 { -(PI - 5.0 * DEG) } else { -5.0 * DEG };
        match how {
            // Walk :17364.
            Pose::StandWalk | Pose::CrouchCreep => {
                let k = self.rhythm(beats(Pose::StandWalk), late + left, true);
                hip += (-3.0 - 10.0 * k) * DEG;
                let swing = knee / 2.0 * (1.0 - aside);
                knee -= swing - swing * k;
                out += k * sweep(3.0);
            }
            // Run :17212.
            Pose::StandRun => {
                let k = self.rhythm(beats(how), late + if together { 0.0 } else { left }, true);
                hip += (-3.0 - 40.0 * k) * DEG;
                let swing = (PI + knee) / 6.0 * (1.0 - aside);
                knee -= swing - swing * k;
                out += k * sweep(2.0);
            }
            // Climb :16915, the first pair alone.
            Pose::LadderClimb => {
                let k = self.rhythm(beats(how), PI - left, true);
                hip += (20.0 + 20.0 * k) * DEG;
                knee -= (20.0 + 20.0 * k) * DEG;
                let swing = -knee / 3.0;
                knee += swing - swing * k;
                out = splay / 3.0;
            }
            // Jump :16960: all at once, from stretched out to standing.
            Pose::Jump => {
                let k = self.rhythm(beats(how), 0.0, true);
                let stretched = [-135.0 * DEG, -15.0 * DEG, if d.bends_at_ankle() { 20.0 * DEG } else { -2.0 * DEG }];
                [hip, knee, ankle] = part_way(&stretched, &stands, k);
            }
            // Prone :17155, ProneCreep :17173.
            Pose::Prone => [hip, knee, ankle] = [lies, -10.0 * DEG, FRAC_PI_2 - 50.0 * DEG],
            Pose::ProneCreep => {
                let k = self.rhythm(beats(how), late + if together { 0.0 } else { left }, true);
                [hip, knee, ankle] = [lies, -10.0 * DEG - (10.0 * DEG - 10.0 * DEG * k), FRAC_PI_2 - 50.0 * DEG];
                out = splay * (1.0 - k);
            }
            // Swim :17299.
            Pose::Swim | Pose::SwimFast => {
                let k = self.rhythm(beats(how), late + left, false);
                [hip, knee, ankle] = [-(PI - 5.0 * DEG) + k * 5.0 * DEG, -10.0 * DEG + k * 10.0 * DEG, FRAC_PI_2 - 50.0 * DEG];
                out = 0.0;
            }
            // TreadWater :17327.
            Pose::TreadWater => {
                let k = self.rhythm(beats(how), late + left, false);
                hip -= (hip + FRAC_PI_2) / 2.0;
                hip += 10.0 * k * DEG;
                knee -= knee / 2.0 + knee / 2.0 * k;
                ankle -= 50.0 * DEG;
            }
            // FoldLegs :16870.
            Pose::Fly | Pose::FlyFast | Pose::Glide | Pose::Hover => {
                [hip, knee, ankle] = [-20.0 * DEG, -145.0 * DEG, FRAC_PI_2];
            }
            // Stand :16857, sitting too: the height of the hip makes the difference.
            _ => {}
        }
        self.bend(l, 0, Axis::X, hip);
        self.bend(l, 1, Axis::X, knee);
        if d.bends_at_ankle() || how == Pose::Jump {
            self.bend(l, 2, Axis::X, ankle);
        }
        // SplayHip: positive moves the knee away from the body.
        self.bend(l, 0, Axis::Z, if l.left { out } else { -out });
    }

    // --- Tail

    /// PositionTail :6232-6463.
    fn tail(&mut self) {
        if self.rest.tail.is_none() {
            return;
        }
        let (d, p, hip) = (self.d, self.p.pose, self.hip);
        let many = f32::from(d.tail_vertebrae) * 2.0;
        let (aside, upright) = (tail_bends_aside(d), tail_bends_up(d));
        // Up and down only where it can't bend to the side.
        let either = |a: f32| if aside { (0.0, a) } else { (a, 0.0) };
        let by = |degrees: f32, k: f32| if many == 0.0 { 0.0 } else { degrees * DEG / many * k };
        match p {
            Pose::SitOnGround | Pose::SitOnGroundCreep => self.fold_tail(aside),
            Pose::Swim | Pose::SwimFast | Pose::TreadWater => {
                let (x, z) = either(by(20.0, self.rhythm(beats(p), PI, false)));
                self.bend_tail(x, z, None);
            }
            // Slither :12513: the legless crawl on it.
            _ if d.leg_pairs == 0 => {
                let still = p != Pose::Jump && p.stationary() == p;
                let a = if still { 35.0 * DEG } else { 30.0 * DEG * self.rhythm(beats(p), PI, true) };
                if many > 0.0 && aside {
                    self.slither(a);
                }
            }
            // Lash :12433, Wave :12678.
            Pose::StandRun => {
                let (x, z) = either(by(30.0, self.rhythm(LASH, PI, true)));
                self.bend_tail(x, z, Some(hip));
            }
            Pose::StandWalk | Pose::CrouchCreep | Pose::LadderClimb | Pose::Jump | Pose::ProneCreep | Pose::Fly | Pose::FlyFast | Pose::Glide | Pose::Hover => {
                let (x, z) = either(by(12.0, self.rhythm(beats(p), PI, true)));
                self.bend_tail(x, z, Some(hip));
            }
            // Relax :12496: it hangs, or lies in a curve.
            _ if upright && hip > 0.0 => self.bend_tail(15.0 * DEG, 0.0, Some(hip)),
            _ if aside => self.slither(10.0 * DEG),
            _ => {}
        }
    }

    /// Turns each joint of the tail by `angles` of its place, from the tip to the root, with what hangs on it.
    fn ripple(&mut self, angles: impl Fn(usize) -> (f32, f32)) {
        let Some((root, count)) = self.rest.tail else { return };
        let step = f64::from(self.s.segment * 2.0 / 3.0);
        for k in (0..count).rev() {
            let about = at(&self.bones[TAIL + k], &tail_joint(&root, step, k));
            let (x, z) = angles(k);
            for b in &mut self.bones[TAIL + k..TAIL + count] {
                turn(b, &about, Axis::Z, z);
                turn(b, &about, Axis::X, x);
            }
        }
    }

    /// Bend :12220-12303. Over the ground a joint that would be under it bends the whole tail up again.
    fn bend_tail(&mut self, x: f32, z: f32, hip: Option<f32>) {
        if x == 0.0 && z == 0.0 {
            return;
        }
        self.ripple(|_| (x, z));
        let (Some(hip), Some((root, count))) = (hip, self.rest.tail) else { return };
        let step = f64::from(self.s.segment * 2.0 / 3.0);
        // The game goes on until none is; a whole turn is enough to know that it won't end.
        for _ in 0..240 {
            if !(1..count).any(|k| at(&self.bones[TAIL + k], &tail_joint(&root, step, k))[2] < -f64::from(hip)) {
                break;
            }
            self.ripple(|_| (-1.5 * DEG, 0.0));
        }
    }

    /// Slither :12551: an S to the side.
    fn slither(&mut self, a: f32) {
        let Some((_, count)) = self.rest.tail else { return };
        let middle = (count - 1) / 2;
        self.ripple(|k| {
            let a = if k <= middle && middle > 0 { -a } else { a };
            (0.0, if k == 0 { a / 2.0 } else { a })
        });
    }

    /// Fold :12367: out of the way of one who sits on the ground.
    fn fold_tail(&mut self, aside: bool) {
        if self.d.tail_vertebrae == 0 {
            return;
        }
        let each = 45.0 * DEG / (f32::from(self.d.tail_vertebrae) * 2.0);
        let hand = if self.left_handed { -1.0 } else { 1.0 };
        self.ripple(|k| {
            let a = if k == 0 { FRAC_PI_2 } else { each };
            if aside { (0.0, a * hand) } else { (-a, 0.0) }
        });
    }

    // --- Back and heads

    /// PositionTorso :6465-6763, RotateWaist :7049: what is over the waist turns about it; the arms are taken along unturned. How far it turned.
    fn back(&mut self) -> f32 {
        let p = self.p.pose;
        let (up, sway) = self.s.back_up(p);
        let slowed = !p.is_swimming() && !p.is_flying();
        let a = up + sway * self.rhythm(beats(p), 0.0, slowed);
        if self.rest.waist == 0 || a == 0.0 {
            return 0.0;
        }
        for b in &mut self.bones[..self.rest.waist] {
            turn(b, &[0.0; 3], Axis::X, a);
        }
        let mut t = AT_REST;
        turn(&mut t, &[0.0; 3], Axis::X, a);
        for l in &self.rest.arms {
            let by = sub(&at(&t, &l.joints[0]), &l.joints[0]);
            l.bones.iter().for_each(|k| moved(&mut self.bones[*k], &by));
        }
        a
    }

    /// PositionHeads :5391-5798, TiltHeadTo :13253: the neck goes on from the back, and each of its joints takes an even share of what the head is asked to look up or down.
    fn heads(&mut self) {
        let tilt = self.p.head.clamp(-FRAC_PI_2, FRAC_PI_2);
        let facing = self.p.turn.clamp(-FRAC_PI_2, FRAC_PI_2);
        let foot = self.rest.foot_of_neck;
        let back = self.bones[0];
        // Bone 0 is over the waist, or there is no waist and it lies.
        let foot_now = at(&back, &foot);
        let along = atan2(back[9], back[5]) as f32;
        let joints = self.rest.neck + 1;
        let step = f64::from(self.s.segment) / 2.0;
        for (n, first) in HEADS.into_iter().take(self.rest.heads).enumerate() {
            for b in &mut self.bones[first..first + joints] {
                *b = AT_REST;
                moved(b, &sub(&foot_now, &foot));
                turn(b, &foot_now, Axis::X, along);
            }
            let share = (tilt - along + FRAC_PI_2) / joints as f32;
            for k in 0..joints {
                let bone = first + self.rest.neck - k;
                let about = at(&self.bones[bone], &add(&foot, &[0.0, k as f64 * step, 0.0]));
                self.bones[first..=bone].iter_mut().for_each(|b| turn(b, &about, Axis::X, share));
            }
            let now = self.head_at(n);
            let mut head = AT_REST;
            moved(&mut head, &self.rest.head.map(|x| -x));
            turn(&mut head, &[0.0; 3], Axis::Z, facing);
            turn(&mut head, &[0.0; 3], Axis::X, tilt);
            moved(&mut head, &now);
            self.bones[first] = head;
            if self.rest.heads > 1 {
                let lean = if n == 0 { -NECKS_APART / 2.0 } else { NECKS_APART / 2.0 };
                self.bones[first..first + joints].iter_mut().for_each(|b| turn(b, &foot_now, Axis::Y, lean));
            }
        }
    }

    /// CurrentHeadLoc: the first head is the left one.
    fn head_at(&self, n: usize) -> Vec3 {
        at(&self.bones[HEADS[n]], &self.rest.head)
    }

    // --- Arms

    /// PositionArms :4926-5389, and the arms' own poses.
    fn arms(&mut self) {
        let d = self.d;
        let p = self.p.pose;
        // Hands that walk stay close to the body.
        let close = |walks: f32, own: f32| if d.walks_on_hands() { walks } else { own };
        // How far apart several at one shoulder are, to the side and up (SpreadArms :7988-8036).
        let (splay, lift) = match p {
            Pose::StandWalk | Pose::CrouchCreep => (10.0, close(2.0, 10.0)),
            Pose::StandRun => (5.0, close(1.0, 10.0)),
            Pose::LadderClimb => (5.0, 10.0),
            Pose::Ladder => (-5.0, 10.0),
            Pose::Jump => (-2.0, 5.0),
            Pose::Prone | Pose::ProneCreep => (10.0, 80.0),
            Pose::Swim | Pose::SwimFast => (-15.0, 85.0),
            Pose::TreadWater => (-20.0, 80.0),
            Pose::Fly | Pose::FlyFast | Pose::Glide | Pose::Hover => (10.0, 10.0),
            _ => (20.0, close(1.0, 12.0)),
        };
        let arms: Vec<Limb> = self.rest.arms.iter().filter(|l| !l.wing).cloned().collect();
        for l in &arms {
            let nth = arms.iter().filter(|x| x.joints[0] == l.joints[0] && x.pair <= l.pair).count() as f32;
            // A turret takes both hands of the first pair.
            let holds = l.pair == 0 && matches!(p, Pose::TurretSit | Pose::TurretStand);
            let [shoulder, elbow, wrist] = self.arm_angles(l, holds);
            self.bend(l, 0, Axis::X, shoulder);
            self.bend(l, 2, Axis::X, wrist);
            self.bend(l, 1, Axis::X, elbow);
            let out = nth * splay * DEG;
            let up = (0.75 + nth / 4.0) * lift * DEG;
            // SplayShoulder and LiftShoulder: positive is away from the body.
            let out = (Axis::Z, if l.left { -out } else { out });
            let up = (Axis::Y, if l.left { up } else { -up });
            let turns = if p.is_swimming() { [up, out] } else { [out, up] };
            turns.into_iter().for_each(|(axis, a)| self.bend(l, 0, axis, a));
        }
    }

    fn arm_angles(&self, l: &Limb, holds: bool) -> Angles {
        let (d, p) = (self.d, self.p.pose);
        let late = pair_late(d.arm_pairs, l.pair);
        let side = late + if l.left { 0.0 } else { PI };
        let stands = self.arm_stands(l);
        let [mut shoulder, mut elbow, mut wrist] = stands;
        match p {
            // Walk :15162, Run :14888.
            Pose::StandWalk | Pose::CrouchCreep => {
                let k = self.rhythm(beats(Pose::StandWalk), side, true);
                shoulder += (5.0 - 10.0 * k) * DEG;
                elbow -= (elbow + elbow * k) / 2.0;
            }
            Pose::StandRun => {
                let k = self.rhythm(beats(p), side, true);
                shoulder += (10.0 - 20.0 * k) * DEG;
                elbow -= elbow + elbow * k;
                if !d.walks_on_hands() {
                    elbow += (PI - elbow) / 3.0;
                }
            }
            // Climb :15888, Ladder :15926.
            Pose::LadderClimb => {
                shoulder = -(45.0 + 30.0 * self.rhythm(beats(p), side, true)) * DEG;
                [elbow, wrist] = [75.0 * DEG - shoulder, -2.0 * DEG];
            }
            Pose::Ladder => [shoulder, elbow, wrist] = [-75.0 * DEG, 130.0 * DEG, -2.0 * DEG],
            // Jump :14248.
            Pose::Jump => {
                let stretched = [-5.0 * DEG, 10.0 * DEG, if d.bends_at_wrist() { 10.0 * DEG } else { -2.0 * DEG }];
                [shoulder, elbow, wrist] = part_way(&stretched, &stands, self.rhythm(beats(p), 0.0, true));
            }
            // Fold :16233, ProneCreep :15124.
            Pose::Prone | Pose::Fly | Pose::FlyFast | Pose::Glide | Pose::Hover => [shoulder, elbow, wrist] = [15.0 * DEG - PI, 165.0 * DEG, 0.0],
            Pose::ProneCreep => [shoulder, elbow, wrist] = [15.0 * DEG - PI + (5.0 - 10.0 * self.rhythm(beats(p), side, true)) * DEG, 165.0 * DEG, 0.0],
            // Swim :15052, TreadWater :15088: left and right together.
            Pose::Swim | Pose::SwimFast | Pose::TreadWater => {
                let k = self.rhythm(beats(p), late, false);
                [shoulder, elbow, wrist] = [(-60.0 - 10.0 * k) * DEG, (55.0 - 45.0 * k) * DEG, 0.0];
            }
            // Relax :15980.
            _ => {}
        }
        if holds { [shoulder, -shoulder + self.p.head, -2.0 * DEG] } else { [shoulder, elbow, wrist] }
    }

    /// CalcStandAngles :14055-14155: hanging a little bent, or standing on the hands where they reach the ground.
    fn arm_stands(&self, l: &Limb) -> Angles {
        let (d, upper) = (self.d, self.s.upper_arm);
        let shin = self.s.fore_arm + if d.bends_at_wrist() { 0.0 } else { self.s.hand(self.s.suit) };
        let over_ground = self.bones[l.bones[0]][11] as f32 + self.hip;
        let mut high = (upper + shin) * 0.95;
        // One who leans on their hands does so to a rounding, so the game's FUZZ matters.
        let reaches = f64::from(high) - f64::from(over_ground) >= -FUZZ;
        if reaches {
            high = over_ground;
        }
        let mut shoulder = between(upper, high, shin);
        let mut elbow = between(upper, shin, high);
        // DoesTouchGroundBelowJoint :13874.
        if reaches && (self.shelled() || upper + shin <= high || high + shin <= upper || high + upper <= shin) {
            let mut raised = FRAC_PI_4;
            let elbow_high = high + sinf(raised) * upper;
            if elbow_high > shin {
                raised = asinf((shin - high) / upper);
                elbow = FRAC_PI_2 - raised;
            } else {
                elbow = acosf(elbow_high / shin) + (FRAC_PI_2 - raised);
            }
            shoulder = FRAC_PI_2 + raised;
        }
        let wrist = if reaches && d.bends_at_wrist() { elbow + shoulder - FRAC_PI_2 } else { 2.0 * DEG };
        [-FRAC_PI_2 - shoulder, PI - elbow, wrist]
    }

    // --- Wings

    /// PositionWings :6765-6958. `back` is how far the back turned. Folded but in the water, where they glide and beat.
    fn wings(&mut self, back: f32) {
        let beat = match self.p.pose {
            Pose::Swim | Pose::Glide => Some(0.0),
            Pose::SwimFast | Pose::Fly => Some(self.rhythm(FLY, 0.0, false)),
            Pose::FlyFast | Pose::Hover => Some(self.rhythm(FLY_FAST, 0.0, false)),
            _ => None,
        };
        let wings: Vec<Limb> = self.rest.arms.iter().filter(|l| l.wing).cloned().collect();
        for l in &wings {
            let side = if l.left { -1.0 } else { 1.0 };
            let with_back = back - FRAC_PI_2;
            if matches!(self.d.arm_type, WING_FEATHERED | WING_LEATHERY) {
                let [shoulder, elbow, wrist, bow, spread] = boned_wing(self.d.arm_type, beat);
                self.bend(l, 0, Axis::X, shoulder);
                self.bend(l, 1, Axis::X, elbow);
                self.bend(l, 2, Axis::X, wrist);
                // BowWing, FlapWing.
                self.bend(l, 1, Axis::Z, side * bow);
                self.bend(l, 2, Axis::Z, side * bow);
                self.bend(l, 0, Axis::Z, side * spread);
                self.bend(l, 0, Axis::X, with_back);
            } else {
                // Two lobes, each about the shoulder; the hand's bone keeps still.
                let about = at(&self.bones[l.bones[0]], &l.joints[0]);
                for (k, [x, y, z]) in lobes(self.d.arm_type, beat, l.left).into_iter().enumerate() {
                    let b = &mut self.bones[l.bones[k]];
                    turn(b, &about, Axis::X, x * DEG);
                    turn(b, &about, Axis::Y, side * y * DEG);
                    turn(b, &about, Axis::Z, side * z * DEG);
                    turn(b, &about, Axis::X, with_back);
                }
            }
        }
    }
}

fn tail_joint(root: &Vec3, step: f64, k: usize) -> Vec3 {
    [root[0], root[1] - step * k as f64, root[2]]
}
/// CanBendLaterally :12305 and CanBendVertically :12337, by SkinType and TailType.
fn tail_bends_aside(d: &Dna) -> bool {
    match d.skin_type {
        0 | 5 => d.tail_type == 2,
        1 => d.tail_type == 1,
        3 | 7 => d.tail_type == 3,
        _ => d.tail_type != 2,
    }
}
fn tail_bends_up(d: &Dna) -> bool {
    match d.skin_type {
        0 | 5 => d.tail_type != 2,
        6 => d.tail_type != 1,
        7 => d.tail_type != 3,
        _ => true,
    }
}

/// From `a` to `b` and back, as `k` goes from -1 to 1.
fn part_way(a: &Angles, b: &Angles, k: f32) -> Angles {
    std::array::from_fn(|i| {
        let sweep = b[i] - a[i];
        a[i] + (sweep + sweep * k) / 2.0
    })
}

/// A wing with bones: shoulder, elbow, wrist, bow and spread (StandWing :14929-14969, FlyWing :16085-16143). `beat`: None folded, 0 gliding.
fn boned_wing(kind: u8, beat: Option<f32>) -> [f32; 5] {
    let feathers = kind == WING_FEATHERED;
    let spread = if feathers { -90.0 } else { 40.0 - 180.0 };
    let degrees = match (beat, feathers) {
        (None, true) => [80.0, -125.0, -30.0, 20.0, spread],
        (None, false) => [80.0, -115.0, -45.0, 10.0, spread],
        (Some(k), true) => [10.0, -25.0, -10.0, 35.0 + 15.0 * k, spread + 40.0 * k],
        (Some(k), false) => [10.0, -15.0, -15.0, 25.0 + 15.0 * k, spread + 40.0 * k],
    };
    degrees.map(|a| a * DEG)
}

/// A wing of two lobes, the upper first: degrees about x, y and z (StandWing :14970-15050, FlyWing :16144-16231).
fn lobes(kind: u8, beat: Option<f32>, left: bool) -> [[f32; 3]; 2] {
    let Some(k) = beat else {
        // The left moth's wing lies closer, so that the two don't run into one another.
        let lifted = if left { 0.5 } else { 1.0 };
        return match kind {
            WING_BUTTERFLY => [[45.0, 0.0, -176.0], [-30.0, 0.0, -173.0]],
            WING_DRAGONFLY => [[0.0, 0.0, -97.0], [-10.0, 0.0, -94.0]],
            WING_FAIRY => [[60.0, 0.0, -137.0], [5.0, 0.0, -134.0]],
            _ => [[-75.0, -3.0 * lifted, -90.0], [-80.0, -lifted, -90.0]],
        };
    };
    let (x, z, far) = match kind {
        WING_BUTTERFLY => ([45.0, -30.0], [-146.0, -143.0], 30.0),
        WING_DRAGONFLY => ([0.0, -10.0], [-107.0, -104.0], 10.0),
        WING_FAIRY => ([60.0, 5.0], [-137.0, -134.0], 40.0),
        _ => ([0.0, -10.0], [-127.0, -124.0], 30.0),
    };
    [0, 1].map(|n| [x[n], 0.0, z[n] + k * far])
}

/// A change of pose takes this long, seconds, and what wasn't seen for the second of the two doesn't change slowly.
const CHANGES_S: f64 = 0.15;
const UNSEEN_S: f64 = 0.25;

/// What was shown last, so that a new pose is come to within 0.15 s from wherever the bones were, in the middle of another change too (BeginPoseBlend, dpbody.cpp:18805-18890).
///
/// Its bones are in the frame of the waist, as the game blends them: where the origin goes from the waist to the head, the body's place jumps by as much in the same tick.
#[derive(Clone, Default, Debug)]
pub struct Shown {
    pub pose: Option<Pose>,
    pub bones: Vec<Bone>,
    pub from: Vec<Bone>,
    /// When the change began.
    pub since: Option<f64>,
    pub last: f64,
}

impl Shown {
    /// The bones to show for `to`, those of `p`. After more than 0.25 s unseen, or put elsewhere (`jumped`), they are `to` at once.
    pub fn next(&mut self, p: &Posed, to: Vec<Bone>, jumped: bool) -> Vec<Bone> {
        let now = p.seconds;
        let fresh = jumped || self.pose.is_none() || self.bones.len() != to.len() || !(0.0..=UNSEEN_S).contains(&(now - self.last));
        self.last = now;
        // The first bone of the back turns about the waist, so its place is the waist's.
        let waist = to.first().map_or([0.0; 3], |b| at(&wide(&to_waist(b, &[0.0; 3], p.turn)), &[0.0; 3]));
        let there: Vec<Bone> = to.iter().map(|b| to_waist(b, &waist, p.turn)).collect();
        if fresh {
            self.since = None;
        } else if self.pose != Some(p.pose) {
            self.from = std::mem::take(&mut self.bones);
            self.since = Some(now);
        }
        self.pose = Some(p.pose);
        let share = self.since.map(|since| (now - since) / CHANGES_S).filter(|k| (0.0..1.0).contains(k));
        let Some(k) = share else {
            self.since = None;
            self.bones = there;
            return to;
        };
        let k = k * k * (3.0 - 2.0 * k);
        self.bones = self.from.iter().zip(&there).map(|(a, b)| if a == b { *b } else { mixed(a, b, k) }).collect();
        self.bones.iter().map(|b| placed(&wide(b), &waist.map(|x| -x), p.turn)).collect()
    }
}

fn wide(b: &Bone) -> At {
    b.map(f64::from)
}
/// `placed` undone, `waist` being where the waist is in the body's frame turned straight.
fn to_waist(b: &Bone, waist: &Vec3, turned: f32) -> Bone {
    let mut b = wide(b);
    turn(&mut b, &[0.0; 3], Axis::Z, turned);
    moved(&mut b, &waist.map(|x| -x));
    b.map(|x| x as f32)
}

/// Between two bones: the turn the short way round, the place in a straight line (PoseBlendMix). Bones only turn and move, so nothing is stretched.
fn mixed(a: &Bone, b: &Bone, k: f64) -> Bone {
    let (qa, mut qb) = (quaternion(&wide(a)), quaternion(&wide(b)));
    let mut dot: f64 = qa.iter().zip(&qb).map(|(x, y)| x * y).sum();
    if dot < 0.0 {
        dot = -dot;
        qb = qb.map(|x| -x);
    }
    let (mut ka, mut kb) = (1.0 - k, k);
    if dot < 0.9995 {
        let angle = acos(dot);
        ka = sin((1.0 - k) * angle) / sin(angle);
        kb = sin(k * angle) / sin(angle);
    }
    let q: [f64; 4] = std::array::from_fn(|i| qa[i] * ka + qb[i] * kb);
    let long = q.iter().map(|x| x * x).sum::<f64>().sqrt();
    let [w, x, y, z] = q.map(|v| v / long);
    let place = |r: usize| f64::from(a[r]) + (f64::from(b[r]) - f64::from(a[r])) * k;
    [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y - z * w),
        2.0 * (x * z + y * w),
        place(3),
        2.0 * (x * y + z * w),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z - x * w),
        place(7),
        2.0 * (x * z - y * w),
        2.0 * (y * z + x * w),
        1.0 - 2.0 * (x * x + y * y),
        place(11),
    ]
    .map(|v| v as f32)
}

/// PoseBlendQuat, w first.
fn quaternion(m: &At) -> [f64; 4] {
    let [m00, m01, m02, _, m10, m11, m12, _, m20, m21, m22, _] = *m;
    if m00 + m11 + m22 > 0.0 {
        let s = (m00 + m11 + m22 + 1.0).sqrt() * 2.0;
        [0.25 * s, (m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s]
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        [(m21 - m12) / s, 0.25 * s, (m01 + m10) / s, (m02 + m20) / s]
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        [(m02 - m20) / s, (m01 + m10) / s, 0.25 * s, (m12 + m21) / s]
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        [(m10 - m01) / s, (m02 + m20) / s, (m12 + m21) / s, 0.25 * s]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::figure::measures;

    const LYING: Posed = Posed { pose: Pose::Prone, seconds: 1.3, burden: 0.9, head: 0.2, turn: 0.0 };

    /// The head of the figure is where the camera's measures have it, in every pose without a sway, and the feet of one who stands are on the ground.
    #[test]
    fn the_figure_stands_where_the_camera_says() {
        let who = Character::DEFAULT_HUMAN;
        let (body, of) = (Skeleton::of(&who, Outfit::Suit), measures(&who, true));
        let rest = body.rest();
        for (pose, m) in Pose::ALL.iter().zip(&of.poses).filter(|(p, m)| m.sway == 0.0 && !p.origin_at_head()) {
            let bones = body.bones(&Posed { pose: *pose, head: 0.0, ..LYING });
            let head = at(&wide(&bones[HEADS[0]]), &rest.head);
            assert!((0..3).all(|k| (head[k] - m.head[k]).abs() < 1e-4), "{pose:?}: {head:?}, {:?}", m.head);
        }
        let bones = body.bones(&Posed { pose: Pose::Stand, ..LYING });
        let hip = f64::from(body.sizes().middle(Pose::Stand, false));
        for l in &rest.legs {
            let ankle = at(&wide(&bones[l.bones[2]]), &l.joints[2]);
            assert!((ankle[2] + hip).abs() < 0.02, "{ankle:?}, {hip}");
        }
    }

    /// Bodies with more limbs, wings and tails: each bone is a number and only turns and moves, and a limb hangs together at its joints.
    #[test]
    fn odd_bodies_hold_together() {
        for k in 0..256u32 {
            let bit = |n: u32| (k >> n & 1) as u8;
            let dna = Dna {
                leg_pairs: (k % 4) as u8,
                arm_pairs: (k / 4 % 4) as u8,
                arm_type: (k / 3 % 8) as u8,
                heads: bit(4),
                tail_type: (k / 5 % 4) as u8,
                tail_vertebrae: (k / 7 % 4) as u8,
                torso_vertebrae: (k / 11 % 8) as u8,
                skin_type: (k % 8) as u8,
                hand_type: (k / 2 % 8) as u8,
                foot_type: (k / 9 % 8) as u8,
                body_carriage: (k / 6 % 4) as u8,
                calf_length: bit(5) * 31,
                foot_length: bit(6) * 31,
                ..Dna::DEFAULT_HUMAN
            };
            let body = Skeleton::of(&Character { dna, ..Character::DEFAULT_HUMAN }, Outfit::Uniform);
            let rest = body.rest();
            for pose in Pose::ALL {
                let bones: Vec<At> = body.bones(&Posed { pose: *pose, ..LYING }).iter().map(wide).collect();
                assert_eq!(bones.len(), BONES);
                for b in &bones {
                    let row = |r: usize| b[r * 4] * b[r * 4] + b[r * 4 + 1] * b[r * 4 + 1] + b[r * 4 + 2] * b[r * 4 + 2];
                    assert!((0..3).all(|r| (row(r) - 1.0).abs() < 1e-4 && b[r * 4 + 3].is_finite()), "{pose:?} {dna:?}");
                }
                for l in rest.arms.iter().chain(&rest.legs).filter(|l| !l.wing) {
                    for n in 1..3 {
                        let ends = [n - 1, n].map(|k| at(&bones[l.bones[k]], &l.joints[n]));
                        assert!((0..3).all(|k| (ends[0][k] - ends[1][k]).abs() < 1e-3), "{pose:?} {dna:?}");
                    }
                }
            }
        }
    }

    /// Lying down moves the origin to the head; the bones start from where they were seen, and are the new pose's after 0.15 s.
    #[test]
    fn a_change_of_pose_starts_from_what_was_shown() {
        let body = Skeleton::of(&Character::DEFAULT_HUMAN, Outfit::Suit);
        let mut shown = Shown::default();
        let mut see = |pose: Pose, seconds: f64| {
            let p = Posed { pose, seconds, ..LYING };
            let to = body.bones(&p);
            (shown.next(&p, to.clone(), false), to, shown.bones.clone())
        };
        let (first, stood, was) = see(Pose::Stand, 1.0);
        assert_eq!(first, stood);
        let (_, _, starts) = see(Pose::Prone, 1.033);
        assert!(starts.iter().flatten().zip(was.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-4));
        let (halfway, lies, _) = see(Pose::Prone, 1.1);
        assert_ne!(halfway, lies);
        let (last, lies, _) = see(Pose::Prone, 1.2);
        assert_eq!(last, lies);
    }

    #[test]
    fn wings_flap_in_fly_fly_fast_and_hover_and_spread_flat_in_glide() {
        let dna = Dna { lives_in_air: true, arm_pairs: 2, arm_type: WING_LEATHERY, ..Dna::DEFAULT_HUMAN };
        let skel = Skeleton::of(&Character { dna, ..Character::DEFAULT_HUMAN }, Outfit::Suit);
        let wing_bone = skel.rest().arms.iter().find(|l| l.wing).expect("wing limb").bones[0];
        let g0 = skel.bones(&Posed { pose: Pose::Glide, seconds: 0.0, ..LYING })[wing_bone];
        let g1 = skel.bones(&Posed { pose: Pose::Glide, seconds: 0.1, ..LYING })[wing_bone];
        assert_eq!(g0, g1, "gliding wings stay spread flat");
        for p in [Pose::Fly, Pose::FlyFast, Pose::Hover] {
            let b0 = skel.bones(&Posed { pose: p, seconds: 0.0, ..LYING })[wing_bone];
            let b1 = skel.bones(&Posed { pose: p, seconds: 0.1, ..LYING })[wing_bone];
            assert_ne!(b0, b1, "{p:?} wings must flap over time");
        }
        let stand = skel.bones(&Posed { pose: Pose::Stand, seconds: 0.0, ..LYING })[wing_bone];
        assert_ne!(g0, stand, "gliding wings must unfold from standing fold");
    }
}

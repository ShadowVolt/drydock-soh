// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What a character's body measures and can do, worked out of its DNA as the game does it: DpBody (OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp), f32 where it has float.
//! A line number alone is that file's.
//!
//! The bones lie in one plane, so the chain is short: the back turns at the waist, which is the body's middle; the neck stands on its upper end and is bent at each joint until
//! the head is as level as it is asked to be; the eye is a point of the head. The game's own character screen checks it: the default human there has its eyes at 1.68 m, its head at 1.56 m, its
//! middle at 0.90 m, and 50 hit points.
//!
//! Left out: flying and digging, riding, growing up, wounds, and the arms and legs themselves, which are crate::figure's: this file is the body as it walks, that one the body as it is seen.

use super::body::{Measures, Pose, PoseMeasures, Worn, WornLight};
use super::character::{Character, Dna};
use super::given::DEG2RAD;
use super::turning::turned_about_x;
use crate::checks::operators::SEAT_HEIGHT_FT;
use crate::figure::Outfit;
use crate::js::jsmath::asin;
use crate::vec3::{add, sub, Vec3};
use std::f32::consts::{FRAC_PI_2, PI};

const DEG: f32 = DEG2RAD as f32;
/// DensityOfWater, lb a cubic foot (OpenShoresMain@063e763 src/lib/util/audef.h:1109-1112).
pub(super) const WATER_LB: f64 = 998.2071 * 0.0283168466 * 2.20462262;
const LB_PER_KG: f64 = 2.20462262;

/// A foot's piece: how far it reaches ahead of where the calf joins it, and how far down.
type Foot = [f32; 2];

/// What one kind of skin's pieces measure, ft: their extents from the point where they join the body. A foot or a hand by its type; the eye ahead of and over the middle of the head.
struct Pieces {
    feet: [Foot; 8],
    hands: [f32; 8],
    eye: [f32; 2],
}

/// By SkinType. Read once out of the game's piece files, OpenShoresMain@063e763 resources/bodies/shards/<0k>/data: <k>FootRight<type>.3dsN and <k>HandRight<type>.3dsN, the largest y less the
/// ConnectPt group's, and for a foot that group's z less the smallest; <k>Skull.3dsN, the EyePosition group's point less the ConnectPt's.
const PIECES: [Pieces; 8] = [
    Pieces {
        feet: [[0.474281, 0.367023], [1.211567, 0.161667], [0.616705, 0.527003], [0.855472, 0.238309], [0.644448, 0.067007], [0.563476, 0.34165], [0.647308, 0.085787], [0.560364, 0.359519]],
        hands: [0.997775, 0.854197, 0.616705, 0.856199, 0.644448, 0.563476, 1.486838, 0.762337],
        eye: [0.377791, 0.537436],
    },
    Pieces {
        feet: [[1.063297, 0.317048], [1.211567, 0.161667], [0.598883, 0.351331], [0.805777, 0.235141], [0.426294, 0.197499], [0.563476, 0.34165], [0.554587, 0.177902], [0.560364, 0.359519]],
        hands: [0.997775, 0.854197, 0.871532, 0.850254, 0.426294, 0.563476, 1.486838, 0.762337],
        eye: [1.377009, 0.537245],
    },
    Pieces {
        feet: [[1.063297, 0.317048], [1.268212, 0.300191], [0.598883, 0.351331], [0.805777, 0.235141], [0.426294, 0.197499], [0.563476, 0.34165], [0.554587, 0.177902], [0.560364, 0.359519]],
        hands: [0.997775, 1.297521, 0.871532, 0.850254, 0.426294, 0.563476, 1.486838, 0.762337],
        eye: [0.521225, 0.434302],
    },
    Pieces {
        feet: [[0.598883, 0.351331], [1.211567, 0.161667], [1.063297, 0.317048], [0.805777, 0.235141], [0.426294, 0.197499], [0.563476, 0.34165], [0.554587, 0.177902], [0.826349, 0.317048]],
        hands: [0.997775, 0.854197, 0.871532, 0.850254, 0.426294, 0.563476, 1.486838, 0.887275],
        eye: [1.039698, 0.518881],
    },
    Pieces {
        feet: [[0.563476, 0.34165], [1.211567, 0.161667], [0.765303, 0.471905], [0.805777, 0.235141], [0.426294, 0.197499], [0.598883, 0.351331], [0.554587, 0.177902], [0.826349, 0.317048]],
        hands: [0.563476, 0.854197, 0.871532, 0.850254, 0.426294, 0.926298, 1.486838, 0.887605],
        eye: [0.828347, 0.419512],
    },
    Pieces {
        feet: [[0.679645, 0.579704], [1.211567, 0.161667], [0.661427, 0.511845], [0.855472, 0.238309], [0.806177, 0.083823], [0.563476, 0.34165], [0.647308, 0.085787], [0.560364, 0.359519]],
        hands: [0.997775, 0.854197, 0.616705, 1.486838, 0.426294, 0.563476, 0.893633, 0.856199],
        eye: [0.979993, 0.572382],
    },
    Pieces {
        feet: [[1.09687, 0.176355], [1.268212, 0.300191], [1.063297, 0.317048], [0.805777, 0.235141], [0.64728, 0.181498], [0.670647, 0.424496], [0.554587, 0.177902], [0.826349, 0.317048]],
        hands: [0.997775, 1.297521, 0.854197, 0.850254, 0.426294, 0.887605, 1.486838, 0.762337],
        eye: [0.657104, 0.725875],
    },
    Pieces {
        feet: [[1.063297, 0.317048], [1.268212, 0.300191], [1.211567, 0.161667], [0.805777, 0.235141], [0.644448, 0.067007], [0.670647, 0.424496], [0.554587, 0.177902], [0.826349, 0.317048]],
        hands: [0.997775, 1.297521, 0.854197, 0.850254, 0.644448, 0.887605, 1.486838, 0.762337],
        eye: [0.929212, 0.588996],
    },
];
/// The environment suit's feet, for a foot that doesn't bend at the ankle and one that does, and its hand: resources/bodies/power-armor/data, PAFootRight0.3dsN, PAFootRight1.3dsN and PAHandRight.3dsN
/// (GetBodyModelPrefix :1291-1299, FootHeight :1409-1410). Its helmet leaves the eyes where the bare skull has them (:12789-12799).
const SUIT_FEET: [Foot; 2] = [[0.644448, 0.134015], [0.741703, 0.477273]];
const SUIT_HAND: f32 = 0.474857;

/// SizeFactor :10200-10293, by OverallSize.
const SIZES: [f32; 32] = [
    0.312228, 0.362515, 0.41136, 0.459014, 0.505703, 0.55164, 0.597023, 0.642042, 0.68688, 0.731718, 0.776737, 0.82212, 0.868057, 0.914746, 0.9624, 1.01124, 1.06153, 1.11354, 1.16757, 1.22399, 1.28319, 1.34564, 1.41189,
    1.4826, 1.55853, 1.64065, 1.7301, 1.82833, 1.93716, 2.05891, 2.19663, 2.35435,
];
/// How much smaller a head is for each joint of its neck: HeadThickness and HeadWidth, and HeadLength (:1546-1601).
const HEAD_SMALLER: [f32; 5] = [1.0, 0.9, 0.8, 0.7, 0.6];
const HEAD_SHORTER: [f32; 5] = [1.0, 0.8, 0.7, 0.6, 0.5];
/// Half the angle between two necks (PositionHeads :5770-5772).
const NECKS_APART: f32 = 20.0 * DEG;

/// "EV Suit" and "EV Helmet", lb (deploy/server/postgres/schema/initstatic.sql:242, :234).
const SUIT_LB: f32 = 25.0;
const HELMET_LB: f32 = 1.0;
/// The suit's light, 15 (initstatic.sql:242), boosted by quality, rounded, x 5 (OpenShoresMain@063e763 src/lib/data/economy/auitem.h:1329-1333). At quality 87 the boost is 1.
const SUIT_LIGHT_FT: f32 = 15.0 * 5.0;
/// "Halogen Lamp", OpenShoresMain@063e763 src/lib/graphics/augllight.cpp:36.
const HALOGEN: [u8; 3] = [255, 248, 224];

/// Length and Thickness, OpenShoresMain@063e763 src/lib/data/biology/dhdna.h:470-473, :690-693.
pub(crate) fn length(n: u8) -> f32 {
    f32::from(n) / 16.0 + 0.5
}
pub(crate) fn thickness(n: u8) -> f32 {
    (f32::from(n) / 16.0 + 1.0) * 0.25
}
/// TorsoThicknessCalc, :701-704.
pub(crate) fn torso_thickness(d: &Dna, segment: f32) -> f32 {
    segment / 3.0 + f32::from(d.torso_thickness) / 16.0 * 0.25 * segment
}

/// The body's sizes, which no pose changes, ft (OneTimeCalcs :1779-1906). The bones of one who is drawn (crate::figure::bones) go by the same, so that the eyes of the figure are where the camera has them.
pub(crate) struct Sizes<'a> {
    pub(crate) d: &'a Dna,
    pub(crate) suit: bool,
    pub(crate) thigh: f32,
    pub(crate) calf: f32,
    pub(crate) upper_arm: f32,
    pub(crate) fore_arm: f32,
    /// A segment of the back.
    pub(crate) segment: f32,
    /// The back over the waist.
    pub(crate) back: f32,
    pub(crate) torso_thick: f32,
    pub(crate) torso_wide: f32,
    /// How much larger than the piece files the pieces are: OverallScale :10193-10198.
    pub(crate) scale: f32,
}

impl Sizes<'_> {
    pub(crate) fn of(d: &Dna, suit: bool) -> Sizes<'_> {
        let size = SIZES[usize::from(d.overall_size & 31)];
        let segment = length(d.torso_segment_length) * size;
        let around = torso_thickness(d, segment);
        Sizes {
            d,
            suit,
            thigh: (f64::from(length(d.thigh_length) * size) * 1.3) as f32,
            calf: (f64::from(length(d.calf_length) * size) * 1.3) as f32,
            upper_arm: length(d.upper_arm_length) * size,
            fore_arm: length(d.fore_arm_length) * size,
            segment,
            back: d.waist() as f32 * segment,
            // Those of the land with a pair of legs at most are flatter, those of the water narrower.
            torso_thick: if d.lives_on_land && d.leg_pairs < 2 { around * 0.75 } else { around },
            torso_wide: if d.lives_in_water { around * 0.75 } else { around },
            scale: size / 0.84,
        }
    }

    fn pieces(&self) -> &'static Pieces {
        &PIECES[usize::from(self.d.skin_type & 7)]
    }

    /// FootLength and FootHeight :1321-1467: the piece, as thick as the calf and as long as the foot. The scales keep a point of the piece in place, which falls out of the difference.
    pub(crate) fn foot(&self, suit: bool) -> Foot {
        let [ahead, down] = if suit { SUIT_FEET[usize::from(self.d.bends_at_ankle())] } else { self.pieces().feet[usize::from(self.d.foot_type & 7)] };
        let thick = self.scale * (thickness(self.d.calf_thickness) / 0.5 * (length(self.d.calf_length) / 1.5));
        [ahead * thick * (length(self.d.foot_length) / 4.0 / 0.5), down * thick]
    }

    /// HandLength :1469-1544.
    pub(crate) fn hand(&self, suit: bool) -> f32 {
        let ahead = if suit { SUIT_HAND } else { self.pieces().hands[usize::from(self.d.hand_type & 7)] };
        let thick = self.scale * (thickness(self.d.fore_arm_thickness) / 0.5 * (length(self.d.fore_arm_length) / 1.5));
        ahead * thick * (length(self.d.hand_length) / 4.0 / 0.5)
    }

    /// The eye from the middle of the head, ahead and up: the skull's own point, scaled with the torso (OpenShoresMain@063e763 src/lib/data/designs/au3dsglsl.h:1988-2006, called at :12777-12810).
    pub(crate) fn eye(&self) -> [f64; 2] {
        let l = length(self.d.torso_segment_length);
        let k = f64::from(self.scale * (torso_thickness(self.d, l) / 0.875));
        self.pieces().eye.map(|x| f64::from(x) * k)
    }

    /// CGHeightStanding :962-1034, to the sole or to the ankle.
    pub(crate) fn standing(&self, to_sole: bool) -> f32 {
        let d = self.d;
        let mut least = self.torso_thick / 2.0;
        if d.leg_pairs == 0 {
            return least;
        }
        let [foot, sole] = self.foot(self.suit);
        let leg = self.thigh + self.calf;
        let high = if d.bends_at_ankle() {
            let sole = if to_sole { sole } else { 0.0 };
            least -= sole;
            sole + match d.body_carriage {
                0 => leg * 0.1 + foot,
                1 => leg * 0.4 + foot,
                2 => leg * 0.6,
                _ => leg * 0.99,
            }
        } else {
            (leg + foot) * [0.1, 0.4, 0.6, 0.9][usize::from(d.body_carriage & 3)]
        };
        high.max(least)
    }

    /// CGHeight :754-959: the middle over the ground. Those who walk low stand up from it in a crouch.
    pub(crate) fn middle(&self, pose: Pose, to_sole: bool) -> f32 {
        let high = match pose {
            Pose::Crouch | Pose::CrouchCreep => self.standing(to_sole) * if self.d.body_carriage < 2 { 3.0 / 2.0 } else { 2.0 / 3.0 },
            Pose::Prone | Pose::ProneCreep | Pose::SitOnGround | Pose::SitOnGroundCreep | Pose::Swim | Pose::SwimFast | Pose::Fly | Pose::FlyFast | Pose::Glide | Pose::Hover => 0.0,
            Pose::Stand | Pose::StandWalk | Pose::StandRun | Pose::Ladder | Pose::LadderClimb | Pose::TreadWater => self.standing(to_sole),
            Pose::StationStand | Pose::TurretStand => self.standing(to_sole),
            Pose::StationSit | Pose::TurretSit => SEAT_HEIGHT_FT as f32,
            Pose::Jump => self.standing(to_sole) / 2.0,
        };
        high.max(self.torso_thick / 2.0)
    }

    /// StandingArmWaistRotation :6961-7033: how the back leans for the hands to reach the ground, for those who walk on them too.
    pub(crate) fn lean_on_hands(&self, middle: f32) -> f32 {
        let d = self.d;
        if !d.walks_on_hands() {
            return 0.0;
        }
        if d.torso_vertebrae == 0 || d.waist() == 0 {
            return FRAC_PI_2;
        }
        let mut shoulder = self.upper_arm + self.fore_arm;
        if !d.bends_at_wrist() {
            shoulder += self.hand(self.suit);
        }
        shoulder *= 0.95;
        let up = shoulder - middle;
        if middle - self.back > shoulder || up.abs() >= self.back { 0.0 } else { asin(f64::from(up / self.back)) as f32 }
    }

    /// PositionTorso :6465-6763: how far the back is up from lying ahead, and how far it sways to either side of that.
    pub(crate) fn back_up(&self, pose: Pose) -> (f32, f32) {
        // RotateWaist turns nothing over a waist at the neck.
        if self.d.waist() == 0 {
            return (0.0, 0.0);
        }
        let on_hands = self.lean_on_hands(self.middle(pose, false));
        let or_upright = |less: f32| if on_hands != 0.0 { on_hands } else { FRAC_PI_2 - less * DEG };
        let (up, sway) = match pose {
            Pose::Prone | Pose::ProneCreep => (0.0, 0.0),
            Pose::SitOnGround | Pose::SitOnGroundCreep | Pose::StationSit | Pose::TurretSit => (FRAC_PI_2 - 3.0 * DEG, 0.0),
            Pose::Stand | Pose::Crouch | Pose::StationStand | Pose::TurretStand => (or_upright(5.0), 0.0),
            Pose::StandWalk | Pose::CrouchCreep => (or_upright(5.0), 1.5),
            Pose::StandRun => (or_upright(15.0), 2.5),
            Pose::Jump => (if on_hands != 0.0 { on_hands / 2.0 } else { FRAC_PI_2 - 45.0 * DEG }, 3.0),
            Pose::Ladder | Pose::LadderClimb => (FRAC_PI_2, 0.0),
            Pose::Swim => (0.0, 1.5),
            Pose::SwimFast => (0.0, 2.5),
            Pose::TreadWater => (if on_hands != 0.0 { 0.0 } else { FRAC_PI_2 - 3.0 * DEG }, 0.5),
            Pose::Fly => (if on_hands != 0.0 { 15.0 * DEG } else { 8.0 * DEG }, 2.5),
            Pose::FlyFast => (if on_hands != 0.0 { 5.0 * DEG } else { 1.0 * DEG }, 3.5),
            Pose::Glide | Pose::Hover => (if on_hands != 0.0 { 25.0 * DEG } else { 15.0 * DEG }, 1.5),
        };
        (up, sway * DEG)
    }

    /// The body in a pose, its head level.
    fn posed(&self, pose: Pose) -> PoseMeasures {
        let (up, sway) = self.back_up(pose);
        // Lying along y first, the middle at the origin (DpHeadAndNeck::OneTimeCalcs :12991-13010). The joints bend further apart than the neck is long (:13139).
        let joints = self.d.neck_count();
        let along = |y: f64| turned_about_x(&[0.0, y, 0.0], f64::from(up));
        let foot_of_neck = f64::from(self.back);
        let bone = f64::from(self.segment) / 2.5;
        let mut head = along(foot_of_neck + if joints == 0 { 0.0 } else { bone * joints as f64 - bone / 4.0 });
        let mut neck: Vec<Vec3> = (0..=joints).map(|k| along(foot_of_neck + k as f64 * f64::from(self.segment) / 2.0)).collect();
        // TiltHeadTo :13253-13300 and BendNeck :13117-13155: each joint takes an even share of what is missing.
        let share = f64::from(FRAC_PI_2 - up) / neck.len() as f64;
        for k in 0..neck.len() {
            let joint = neck[k];
            let bent = |p: &Vec3| add(&joint, &turned_about_x(&sub(p, &joint), share));
            head = bent(&head);
            for j in &mut neck[k + 1..] {
                *j = bent(j);
            }
        }
        let [ahead, over] = self.eye();
        let middle = self.middle(pose, true);
        PoseMeasures {
            // DaCreature::CGHeight, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.h:1215-1222.
            middle_over_feet: if pose.origin_at_head() { middle + head[2] as f32 } else { middle },
            follows_head: if pose.origin_at_head() { 1.0 } else { 0.0 },
            eye: if pose.origin_at_head() { [0.0, ahead, over] } else { add(&head, &[0.0, ahead, over]) },
            head,
            // DaCreature::CrossSectionalArea, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:5247-5257: one for everybody.
            cross_section: [2.0, 1.0, 2.0],
            neck,
            sway,
        }
    }

    /// The smaller of the torso's two sizes for those of the land alone, `own` for the others.
    fn head_across(&self, own: f32) -> f32 {
        let d = self.d;
        let across = if !d.lives_in_water && !d.lives_in_air && !d.lives_under_ground { self.torso_thick.min(self.torso_wide) } else { own };
        across * HEAD_SMALLER[d.neck_count()]
    }

    /// Volume :9724-9737, cubic feet: its parts' own, at :11426, :12199, :13724, :16522 and :18101. By the bare hands and feet, as they ask for them.
    fn volume(&self) -> f32 {
        let d = self.d;
        let (thick, wide) = (self.torso_thick, self.torso_wide);
        let torso = wide * thick * self.segment * f32::from(d.torso_vertebrae) * 3.0;
        let tail = if d.tail_type == 0 { 0.0 } else { thick / 2.0 * (wide / 2.0) * (self.segment * 2.0 / 3.0) * f32::from(d.tail_vertebrae) * 1.5 };
        let long = thick.max(wide) * HEAD_SHORTER[d.neck_count()] * 1.25;
        let neck = wide / 2.0 * (thick / 2.0) * (self.segment / 2.5) * d.neck_count() as f32;
        let head = (long * self.head_across(thick) * self.head_across(wide) + neck) * 1.25;

        let round = |across: f32| (across / 2.0) * (across / 2.0) * PI;
        // Two bones and what is at their end, which is a little thicker than the second at most.
        let limb = |upper: f32, upper_n: u8, lower: f32, lower_n: u8, end: f32| {
            let (a, b) = (thickness(upper_n) * (upper * 0.5), thickness(lower_n) * (lower * 0.5));
            let c = if end / 2.0 > b { b * 1.1 } else { end / 2.0 };
            round(a) * upper + round(b) * lower + round(c) * end
        };
        let arm = limb(self.upper_arm, d.upper_arm_thickness, self.fore_arm, d.fore_arm_thickness, self.hand(false));
        let leg = limb(self.thigh, d.thigh_thickness, self.calf, d.calf_thickness, self.foot(false)[0]);
        torso + tail + head * (1.0 + f32::from(d.heads)) + arm * 2.0 * f32::from(d.arm_pairs) + leg * 2.0 * f32::from(d.leg_pairs)
    }
}

/// MaxHitPoints :9838-9860.
fn hit_points(d: &Dna, volume: f32) -> i32 {
    let all = ((volume.sqrt() * 29.565_878) as i32).min(0x7fff);
    let own = if d.can_fly() {
        all / 2
    } else if d.leaps() {
        all * 2 / 3
    } else {
        all
    };
    own.max(1)
}

/// The character bare, or in the game's environment suit of quality 87 with its helmet closed and nothing else on. The visor stays closed aboard as well.
pub fn measures(who: &Character, suit: bool) -> Measures {
    measured(who, suit, suit)
}

/// One of the crew. The server moves them, and there no body is told what it wears: SetClothesType is called only where one is drawn (DpBody::CreateDeviceObjects :1111-1132). So they stand, sit and
/// walk on bare feet in a suit too, whose weight they carry all the same. How they look in it (crate::figure::bones) is by the suit's own feet.
///
/// Their eye, by which they steer, is the middle of the head, as the skull's piece that has it is loaded only for drawing (DaCreature::CameraOffset, OpenShoresMain@063e763
/// src/lib/atom/entities/actors/dacreature.cpp:8259; seen in a recording of the game's own crew).
pub fn crew_measures(who: &Character, wears: Outfit) -> Measures {
    let mut m = measured(who, wears == Outfit::Suit, false);
    for (p, pose) in m.poses.iter_mut().zip(Pose::ALL) {
        p.eye = if pose.origin_at_head() { [0.0; 3] } else { p.head };
    }
    m
}

/// `shod`: the feet and hands are the suit's.
fn measured(who: &Character, suit: bool, shod: bool) -> Measures {
    let d = &who.dna;
    let s = Sizes::of(d, shod);
    let volume = s.volume();
    // BurdenMax, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:9870-9887, and BurdenSpeedMod, dacreature.h:1599-1605.
    let carries = ((i32::from(d.strength) + hit_points(d, volume) / 10 + 1) * 25) as f32;
    let carried = if suit { SUIT_LB + HELMET_LB } else { 0.0 };
    // Speed + 1 is feet a second.
    let speed = f32::from(d.speed) + 1.0;
    let stamina = i32::from(d.endurance) * 16 + 15;
    Measures {
        name: if *who == Character::DEFAULT_HUMAN { "Default human" } else { "My character" }.into(),
        poses: Pose::ALL.iter().map(|p| s.posed(*p)).collect(),
        walk_ft_s: speed,
        turn_rad_s: speed / 6.0 * std::f32::consts::PI,
        jump_force: d.jump_force(),
        // MaxSpeedToJump, StaminaToJump, Stamina: OpenShoresMain@063e763 src/lib/data/biology/dpbody.h.
        jump_under_ft_s: 3.0 * speed,
        jump_stamina: (if d.leaps() { stamina / 15 } else { stamina / 3 }) as f32,
        stamina,
        // DaCreature::Mass, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.h:1407-1410, in pounds.
        mass: f64::from((f64::from(volume) * WATER_LB) as f32) / LB_PER_KG,
        head_thickness: f64::from(s.head_across(s.torso_thick)),
        // TiltHeadsTo :7035-7046.
        head_tilt: [-FRAC_PI_2, FRAC_PI_2],
        speed_mod: ((carries - carried) / carries).max(0.0),
        cycle_s: d.cycle_s(),
        neck_leans: match (d.heads, who.left_handed) {
            (0, _) => 0.0,
            (_, false) => NECKS_APART,
            (_, true) => -NECKS_APART,
        },
        lives_in_water: d.lives_in_water,
        can_fly: d.can_fly(),
        can_hover: d.can_hover(),
        worn: if suit { Worn { suit: true, helmet: true, light: Some(WornLight { reach_ft: SUIT_LIGHT_FT, color: HALOGEN }) } } else { Worn::default() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::units::FEET_PER_METER;

    /// The game's character screen, for the character its maker starts with: eyes, head and middle over the ground in meters, two places, and the hit points.
    #[test]
    fn the_default_human_measures_what_the_games_screen_says() {
        let m = measures(&Character::DEFAULT_HUMAN, false);
        let stand = &m.poses[Pose::Stand as usize];
        let meters = |over_middle: f64| ((f64::from(stand.middle_over_feet) + over_middle) / FEET_PER_METER * 100.0).round();
        assert_eq!([meters(stand.eye[2]), meters(stand.head[2]), meters(0.0)], [168.0, 156.0, 90.0]);
        let d = Dna::DEFAULT_HUMAN;
        assert_eq!(hit_points(&d, Sizes::of(&d, false).volume()), 50);
        assert_eq!((m.walk_ft_s, m.jump_force, m.jump_stamina, m.stamina, m.jump_under_ft_s), (5.0, 15.0, 37.0, 111, 15.0));
    }

    /// Holds `checks::diagnostics_headroom::DEFAULT_WALKER_EYES_FT` to the exact bits `measures` gives.
    #[test]
    fn diagnostics_headroom_walker_eyes_match_measures() {
        let m = measures(&Character::DEFAULT_HUMAN, true);
        let walks = &m.poses[Pose::StandWalk as usize];
        let eyes = f64::from(walks.middle_over_feet) + walks.eye[2];
        assert_eq!(
            eyes.to_bits(),
            crate::checks::diagnostics_headroom::DEFAULT_WALKER_EYES_FT.to_bits(),
            "eyes = {eyes} (0x{:016x})",
            eyes.to_bits()
        );
    }

    /// Every body there can be has a height and an eye that are numbers, in every pose: a leg, a neck and an arm less, or a back that doesn't bend.
    #[test]
    fn odd_bodies_have_measures_too() {
        for k in 0..64u8 {
            let bit = |n: u8| k >> n & 1;
            let dna = Dna {
                leg_pairs: bit(0) * 2,
                neck_vertebrae: bit(1) * 3,
                heads: bit(2),
                arm_pairs: bit(3) * 3,
                torso_vertebrae: bit(4) * 5,
                hand_type: bit(5) * 4,
                body_carriage: k % 4,
                ..Dna::DEFAULT_HUMAN
            };
            let m = measures(&Character { dna, ..Character::DEFAULT_HUMAN }, k % 3 == 0);
            assert!(m.poses.iter().all(|p| p.middle_over_feet > 0.0 && p.eye.iter().chain(&p.head).all(|x| x.is_finite())) && m.mass > 0.0, "{dna:?}");
        }
    }
}

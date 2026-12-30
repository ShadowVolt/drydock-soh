// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! A body: where it is, how it moves, how it is posed. Its measures are data that comes in with it, worked out by figure.rs of a character (character.rs):
//! the game's default human, or the player's own from a .chr file. No other file of Preview has a figure of a body in it.
//!
//! The crew are the same `Body` with another mind (`DaCreature` and up are shared; player.rs is the player's alone).

use super::around::Around;
use super::camera::nodded;
use super::given::{Ms, DEG2RAD};
use super::turning::{moved_within, turned_about_x};
use crate::format::parts::PartId;
use crate::js::jsmath::sin;
use crate::model::mat4::Mat4;
use crate::vec3::Vec3;

named! {
    /// AuPose's general poses that can be met aboard (OpenShoresMain@063e763 src/lib/global/core/aupose.h).
    ///
    /// The game has some seventy for stations, one for each kind and posture. The body takes the same four shapes in all of them (every switch of OpenShoresMain@063e763
    /// src/lib/data/biology/dpbody.cpp:754-6765): it sits or stands, and has one hand or both on the controls. What else they tell apart, the kind of station and whether its seat turns, is
    /// the station's (`crew::places::Station`).
    pub enum Pose {
        Stand = "stand",
        StandWalk = "standWalk",
        StandRun = "standRun",
        Crouch = "crouch",
        CrouchCreep = "crouchCreep",
        Prone = "prone",
        ProneCreep = "proneCreep",
        SitOnGround = "sitOnGround",
        SitOnGroundCreep = "sitOnGroundCreep",
        Jump = "jump",
        Ladder = "ladder",
        LadderClimb = "ladderClimb",
        Swim = "swim",
        SwimFast = "swimFast",
        TreadWater = "treadWater",
        Fly = "fly",
        FlyFast = "flyFast",
        Glide = "glide",
        Hover = "hover",
        /// At a station, a console or a post.
        StationSit = "stationSit",
        StationStand = "stationStand",
        /// At a turret: both hands on it.
        TurretSit = "turretSit",
        TurretStand = "turretStand",
    }
}

impl Pose {
    /// Met in water alone. A recording may leave these out: the first ones were made before Preview had them.
    pub const IN_WATER: [Pose; 3] = [Pose::Swim, Pose::SwimFast, Pose::TreadWater];

    /// Met in flight alone. A recording may leave these out: the first ones were made before Preview had flying.
    pub const IN_FLIGHT: [Pose; 4] = [Pose::Fly, Pose::FlyFast, Pose::Glide, Pose::Hover];

    /// Met at a station alone. A recording may leave these out too: those of stage 1 have nobody at one.
    pub const AT_STATION: [Pose; 4] = [Pose::StationSit, Pose::StationStand, Pose::TurretSit, Pose::TurretStand];

    /// IsSwimming, OpenShoresMain@063e763 src/lib/global/core/aupose.h:1327-1333.
    pub fn is_swimming(self) -> bool {
        matches!(self, Pose::Swim | Pose::SwimFast | Pose::TreadWater)
    }
    /// IsFlying, OpenShoresMain@063e763 src/lib/global/core/aupose.h:689-696.
    pub fn is_flying(self) -> bool {
        Pose::IN_FLIGHT.contains(&self)
    }
    /// The body's origin is its head and not its middle (DaCreature::CGOffset, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:8568-8573):
    /// lying on the ground, and not swimming, though that counts as prone.
    pub fn origin_at_head(self) -> bool {
        matches!(self, Pose::Prone | Pose::ProneCreep)
    }
    /// IsLadder, OpenShoresMain@063e763 src/lib/global/core/aupose.h:962-966.
    pub fn is_ladder(self) -> bool {
        matches!(self, Pose::Ladder | Pose::LadderClimb)
    }
    /// IsProne, OpenShoresMain@063e763 src/lib/global/core/aupose.h:1268-1290.
    pub fn is_prone(self) -> bool {
        matches!(self, Pose::Prone | Pose::ProneCreep | Pose::Swim | Pose::SwimFast)
    }
    /// IsLocked (OpenShoresMain@063e763 src/lib/global/core/aupose.cpp:990): at a station, a berth or a game table.
    pub fn is_locked(self) -> bool {
        Pose::AT_STATION.contains(&self)
    }
    /// What one is in who stops moving (AuPose::Stationary, OpenShoresMain@063e763 src/lib/global/core/aupose.cpp).
    pub fn stationary(self) -> Pose {
        match self {
            Pose::StandWalk | Pose::StandRun => Pose::Stand,
            Pose::CrouchCreep => Pose::Crouch,
            Pose::ProneCreep => Pose::Prone,
            Pose::SitOnGroundCreep => Pose::SitOnGround,
            Pose::LadderClimb => Pose::Ladder,
            Pose::Swim | Pose::SwimFast => Pose::TreadWater,
            Pose::Fly | Pose::FlyFast => Pose::Glide,
            other => other,
        }
    }
    /// IsCrouched, OpenShoresMain@063e763 src/lib/global/core/aupose.h:640-645.
    pub fn is_crouched(self) -> bool {
        matches!(self, Pose::Crouch | Pose::CrouchCreep)
    }
    /// IsSittingOnGround, OpenShoresMain@063e763 src/lib/global/core/aupose.h:1311-1316.
    pub fn is_sitting_on_ground(self) -> bool {
        matches!(self, Pose::SitOnGround | Pose::SitOnGroundCreep)
    }
    /// IsFastMoving, OpenShoresMain@063e763 src/lib/global/core/aupose.h:673-678.
    pub fn is_running(self) -> bool {
        matches!(self, Pose::StandRun | Pose::SwimFast | Pose::FlyFast)
    }
    /// Share of the walking speed: DpBody::MovementSpeed, OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:10659-10854.
    pub fn speed_share(self) -> f32 {
        match self {
            Pose::Stand | Pose::Crouch | Pose::Prone | Pose::SitOnGround | Pose::Ladder | Pose::TreadWater | Pose::Hover => 0.0,
            Pose::StationSit | Pose::StationStand | Pose::TurretSit | Pose::TurretStand => 0.0,
            Pose::StandWalk | Pose::Jump => 1.0,
            Pose::StandRun | Pose::Fly => 2.5,
            Pose::CrouchCreep => 0.5,
            Pose::ProneCreep => 1.0 / 3.0,
            Pose::SitOnGroundCreep => 0.3,
            Pose::LadderClimb | Pose::Swim => 0.75,
            Pose::SwimFast => 0.85,
            Pose::Glide => 2.0,
            Pose::FlyFast => 3.0,
        }
    }
    /// Stamina a second, for more or less (DpBody::StaminaTrend, OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:10856-11047): running -4, walking +4.
    pub fn stamina_trend(self) -> i32 {
        match self {
            Pose::StandRun | Pose::SwimFast | Pose::FlyFast => -4,
            Pose::ProneCreep => -1,
            Pose::CrouchCreep | Pose::Jump | Pose::SitOnGroundCreep | Pose::Fly => 0,
            Pose::LadderClimb | Pose::Swim | Pose::Hover => 3,
            Pose::StandWalk | Pose::Glide => 4,
            Pose::TreadWater => 6,
            Pose::Crouch | Pose::Ladder => 7,
            Pose::Stand | Pose::StationStand | Pose::TurretStand => 8,
            Pose::SitOnGround | Pose::StationSit | Pose::TurretSit => 9,
            Pose::Prone => 10,
        }
    }
    /// The way and strength of a jump begun in this pose (AuPose::JumpVector, OpenShoresMain@063e763 src/lib/global/core/aupose.cpp:804-988), in the body's frame.
    pub fn jump(self, force: f32) -> Vec3 {
        let (up, degrees) = match self {
            Pose::Stand => (force as f64, 0.0),
            Pose::StandWalk => (force as f64, -45.0),
            Pose::StandRun => (force as f64 * 1.2, -45.0),
            Pose::Crouch => (force as f64 * 1.1, 0.0),
            Pose::CrouchCreep => (force as f64 * 1.1, -45.0),
            // Backward and weakly, off the ladder.
            Pose::Ladder | Pose::LadderClimb => ((force * 0.8f32) as f64, 30.0),
            // From these nobody jumps; one who does goes nowhere.
            Pose::Prone | Pose::ProneCreep | Pose::SitOnGround | Pose::SitOnGroundCreep | Pose::Jump | Pose::Swim | Pose::SwimFast | Pose::TreadWater => return [0.0; 3],
            Pose::Fly | Pose::FlyFast | Pose::Glide | Pose::Hover => return [0.0; 3],
            Pose::StationSit | Pose::StationStand | Pose::TurretSit | Pose::TurretStand => return [0.0; 3],
        };
        if degrees == 0.0 {
            return [0.0, 0.0, up];
        }
        turned_about_x(&[0.0, 0.0, up], degrees * DEG2RAD)
    }
}

impl Pose {
    /// AuPose::Rhythm's beats for each of the body's own (OpenShoresMain@063e763 src/lib/global/core/aupose.cpp:25-218), and whether a burden slows them (PositionTorso's encSpeed,
    /// OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:6465-6763). For the poses the back sways in (`PoseMeasures::sway`).
    fn beat(self) -> (f64, bool) {
        match self {
            Pose::StandWalk | Pose::Jump => (1.0, true),
            Pose::StandRun => (2.0, true),
            Pose::CrouchCreep => (0.5, true),
            Pose::Swim => (0.75, false),
            Pose::SwimFast => (f64::from(0.85f32), false),
            Pose::TreadWater => (0.5, false),
            Pose::Fly | Pose::Hover => (2.5, false),
            Pose::FlyFast => (3.0, false),
            Pose::Glide => (0.0, false),
            _ => (0.0, false),
        }
    }
}

/// How a body measures in one pose, from its origin, which is its middle or, prone, its head (DaCreature::CGOffset, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:8674-8740).
#[derive(Clone, PartialEq, Debug)]
pub struct PoseMeasures {
    /// GroundHeightAboveCG: the origin over the feet (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:2207-2233, :9790-9797), with the head level (`Body::middle_over_feet`).
    pub middle_over_feet: f32,
    /// How much of the head's rise and fall, as it tilts, goes into `middle_over_feet`: 1 where the origin is the head.
    pub follows_head: f32,
    /// CameraOffset with the head level (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:8257-8330).
    pub eye: Vec3,
    /// HeadOffset (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:8240-8254).
    pub head: Vec3,
    /// CrossSectionalArea, ft², by axis, out of water: only the drag asks for it (forces.rs).
    pub cross_section: Vec3,
    /// The neck's joints, lowest first, posed with the head level, in the frame of `head`. The tilt of the head is
    /// shared out evenly over them (DpHeadAndNeck::TiltHeadTo, OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:13253-13300), so the eye moves as one looks up or down (camera.rs `eye`).
    /// Empty: the head turns about `head`.
    pub neck: Vec<Vec3>,
    /// How far the back sways about the waist to either side in the body's rhythm, radians; the head stays as level as it is.
    pub sway: f32,
}

/// A light that is worn, as `light::suit_light` needs it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct WornLight {
    /// AuItem::LightRadius, ft.
    pub reach_ft: f32,
    pub color: [u8; 3],
}

/// What the body wears, as much of it as moves or lights the one in it. Its weight is in `Measures::speed_mod`.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Worn {
    /// An environment suit as body armor (AuItem::IsEnvironmentSuit): thrusters and brake in space, and the density of water.
    pub suit: bool,
    /// Its helmet, with the visor closed (DaCreature::Helmet).
    pub helmet: bool,
    pub light: Option<WornLight>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Measures {
    /// "Default human" or "My character".
    pub name: String,
    /// By `Pose::ALL`'s place.
    pub poses: Vec<PoseMeasures>,
    /// Walking, ft/s.
    pub walk_ft_s: f32,
    /// TurnRate, radians a second (OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:9710-9721): how fast one of the crew turns. The user turns by the mouse.
    pub turn_rad_s: f32,
    /// JumpForce.
    pub jump_force: f32,
    /// MaxSpeedToJump, ft/s along the body.
    pub jump_under_ft_s: f32,
    /// StaminaToJump and Stamina.
    pub jump_stamina: f32,
    pub stamina: i32,
    /// kg: a bounce off a barrier asks for it.
    pub mass: f64,
    /// HeadThickness: how far the camera stands before the eyes.
    pub head_thickness: f64,
    /// The least and the most tilt of the head, radians, up is positive (TiltHeadsTo).
    pub head_tilt: [f32; 2],
    /// The burden's part of the speed (MovementSpeedMod, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.h:1599-1644). 1 carries nothing.
    pub speed_mod: f32,
    /// CycleSpeed: seconds a beat of the body's rhythm takes; 0 for a body with none.
    pub cycle_s: f32,
    /// Of two heads the one looked out of leans to the right by this, radians, and to the left if negative. The measures are those of the neck upright.
    pub neck_leans: f32,
    /// One who lives in water weighs what it weighs, and breathes there.
    pub lives_in_water: bool,
    /// DNA can fly with wings (DhDNA::CanFly).
    pub can_fly: bool,
    /// DNA has dragonfly or fairy wings that can hover (DaCreature::CanHover).
    pub can_hover: bool,
    pub worn: Worn,
}

/// Which frame a body is in, which is the game's Parent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum In {
    Ship,
    /// Outside the ship. Its places are given in the ship's frame all the same: when the ship moves, they are carried back by as much (frames.rs `carry`).
    World,
}

#[derive(Clone, Debug)]
pub struct Body {
    pub of: std::sync::Arc<Measures>,
    pub parent: In,
    /// Transform: the origin's place and the body's turn, x right, y ahead, z up. Row-major as model/mat4.rs, where the game's AuMatrix4x4 is column-major.
    pub at: Mat4,
    /// m_OrientRotation: the Euler angles the body is being turned to (turning.rs).
    pub toward: Vec3,
    /// Vector: ft/s in the body's own frame.
    pub velocity: Vec3,
    pub pose: Pose,
    /// When the pose last changed (m_tmPoseChange).
    pub posed: Ms,
    /// CurrentHeadTilt, radians, up is positive.
    pub head: f32,
    /// How far the back is swayed now, radians (`Body::sway`).
    pub swayed: f32,
    pub stamina: i32,
    /// m_AtRest: it isn't ticked until something sets it in motion.
    pub at_rest: bool,
    /// One of the crew with a turn to finish, and so not turned upright meanwhile (DaSentient::OkToOrient, OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:25033-25038).
    pub turning: bool,
    /// m_PosChange: when its place last changed.
    pub moved: Ms,
    /// MoveResultBlocked: its last move hit something, which counts as standing on the ground.
    pub blocked: bool,
    /// What is round it (m_Environ), and whether that is out of date (m_EnvironStale).
    pub around: Around,
    pub stale: bool,
    pub light_on: bool,
}

impl Body {
    /// Standing still at `at`, level, with nothing asked yet. It isn't at rest: its first ticks set its feet on the floor.
    pub fn standing(of: std::sync::Arc<Measures>, at: Mat4, now: Ms) -> Body {
        let stamina = of.stamina;
        Body {
            of,
            parent: In::Ship,
            toward: super::turning::rotation(&at),
            at,
            velocity: [0.0; 3],
            pose: Pose::Stand,
            posed: now,
            head: 0.0,
            swayed: 0.0,
            stamina,
            at_rest: false,
            turning: false,
            moved: now,
            blocked: false,
            around: Around::default(),
            stale: true,
            light_on: false,
        }
    }

    /// The same person in another body, its feet where they were.
    pub fn becomes(&mut self, of: std::sync::Arc<Measures>) {
        let was = self.middle_over_feet();
        self.stamina = self.stamina.min(of.stamina);
        self.of = of;
        self.at = moved_within(&self.at, &[0.0, 0.0, (self.middle_over_feet() - was) as f64]);
        self.stale = true;
    }

    pub fn measures(&self) -> &PoseMeasures {
        &self.of.poses[self.pose as usize]
    }

    /// GroundHeightAboveCG as the body is now. Prone the origin is the head's place, and that goes up and down as the head tilts.
    pub fn middle_over_feet(&self) -> f32 {
        let m = self.measures();
        if m.follows_head == 0.0 {
            return m.middle_over_feet;
        }
        (f64::from(m.middle_over_feet) + f64::from(m.follows_head) * (nodded(self, &m.head)[2] - m.head[2])) as f32
    }

    /// The back swayed as it is at `now` (DhDNA::Rhythm, OpenShoresMain@063e763 src/lib/data/biology/dhdna.cpp:1290-1302): it carries the head a little to and fro as one walks. The game
    /// poses the player anew for each picture (DaPerson::AnimateDeviceObjects, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:10114-10118), by the wall clock; here it is the run's.
    pub fn sway(&mut self, now: Ms) {
        let most = self.measures().sway;
        self.swayed = if most == 0.0 || self.of.cycle_s == 0.0 {
            0.0
        } else {
            let (beats, slowed) = self.pose.beat();
            let seconds = now as f64 / 1000.0 * if slowed { f64::from(self.of.speed_mod) } else { 1.0 };
            most * sin((seconds * beats / f64::from(self.of.cycle_s)).fract() * std::f64::consts::TAU) as f32
        };
    }

    /// ShipRoomId.
    pub fn room(&self) -> Option<PartId> {
        self.around.room_id()
    }

    /// Within 3 in of the ground, or its last move was blocked (IsOnGround, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.h:3309-3316).
    pub fn on_ground(&self) -> bool {
        self.blocked || self.around.on_ground
    }

    /// Within half an inch of it, or blocked (IsTouchingGround, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.h:3391-3400).
    pub fn touching_ground(&self) -> bool {
        self.blocked || (self.on_ground() && self.around.fall < 0.083 / 2.0)
    }

    /// DaCreature::CanFly (dacreature.cpp:3991-4019): winged flyer in air density >= 0.15.
    pub fn can_fly(&self) -> bool {
        self.of.can_fly && self.around.air_density >= 0.15
    }

    /// DaCreature::CanHover (dacreature.cpp:4021-4034): dragonfly/fairy wings in flyable air.
    pub fn can_hover(&self) -> bool {
        self.of.can_hover && self.can_fly()
    }

    /// CanControlMovement, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.h:1155-1168: on the ground, in water, in a gravity well, on a ladder or in reach of one,
    /// able to fly, and weightless in the designer (`Around::steady`).
    pub fn in_control(&self) -> bool {
        self.on_ground() || self.around.in_water || self.around.gravity_well || self.pose.is_ladder() || self.around.ladder_in_reach || self.can_fly() || self.around.steady
    }
}

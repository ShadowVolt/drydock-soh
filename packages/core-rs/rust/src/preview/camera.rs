// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Where the eyes are, and where the picture is taken from (DaCreature::SetupCamera, OpenShoresMain@063e763
//! src/lib/atom/entities/actors/dacreature.cpp:3341-3605). Worked out for a body at the end of a tick; the page draws between two of them.
//!
//! Left out: remote cameras, turrets, vehicles, berths and the dying.

use super::body::Body;
use super::turning::{moved_within, turned_about_x};
use crate::js::jsmath::{cos, sin};
use crate::model::mat4::{multiply, translation, Mat4};
use crate::vec3::{add, distance, scale, sub, Vec3};
use std::f64::consts::PI;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Camera {
    /// From the camera's frame to the ship's: x right, y up, looking along -z, as OpenGL and three have it.
    pub at: Mat4,
    /// What is nearer than this isn't drawn: 1.5 ft, 0.5 ft prone. It is half the figure the game sets (3 and 1, :3388-3395), as its matrix is made
    /// for a depth of 0 to 1 and drawn with one of -1 to 1 (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:774-802), which halves it; and the camera
    /// stands back by that half less the head's thickness (:3567-3573). So the plane lies at the face, a head's thickness before the eyes.
    pub near: f64,
}

named! {
    pub enum View {
        First = "first",
        Third = "third",
        /// Top Down View: over the body and along with it, looking straight down with the way they face up in the picture, and tilted as the head is (DaPerson::SetupCamera, OpenShoresMain@063e763
        /// src/lib/atom/entities/actors/daperson.cpp:4051-4104). It is of the body's frame, so aboard it banks with the ship.
        Above = "above",
    }
}

/// How far off each view is, as the user's keys have left it (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:10214-10313): the app keeps it, and gives it with the choices. The keys' steps are the app's too: by .5 ft
/// and by a degree, from above halved and doubled, going round at the ends.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Views {
    /// ft behind the eye, 0 to 10, and degrees up from there, 0 to 45.
    pub first: [f32; 2],
    /// 1 to 20, and 0 to 60.
    pub third: [f32; 2],
    /// ft over the body's origin: 75, 150, 300 and so on to 2,400.
    pub above: f32,
}

impl Default for Views {
    /// OpenShoresMain@063e763 src/lib/atom/core/auatomrenderinfo.cpp:35-39, which is the survey's S7.
    fn default() -> Views {
        Views { first: [0.0, 0.0], third: [10.0, 20.0], above: 300.0 }
    }
}

impl Views {
    /// Held to their ends, whatever came from outside.
    pub fn held(self) -> Views {
        let to = |x: f32, lo: f32, hi: f32| if x.is_finite() { x.clamp(lo, hi) } else { lo };
        Views { first: [to(self.first[0], 0.0, 10.0), to(self.first[1], 0.0, 45.0)], third: [to(self.third[0], 1.0, 20.0), to(self.third[1], 0.0, 60.0)], above: to(self.above, 75.0, 2_400.0) }
    }
}

/// So far behind and so far up.
fn back_and_up([far, degrees]: [f32; 2]) -> [f64; 2] {
    let up = degrees * (std::f32::consts::PI / 180.0);
    [(cos(up as f64) as f32 * far) as f64, (sin(up as f64) as f32 * far) as f64]
}

/// The eye's spring in third person, 0.12 s (EyeSpring, :3317-3339). In first person there is none.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Spring {
    /// In the body's frame, so it softens a change of pose and a nod, and not the walk.
    pub eye: Vec3,
    pub velocity: Vec3,
    /// False before the first picture and after a jump of over 6 ft: the eye is then where it is.
    pub set: bool,
}

impl Spring {
    fn follow(&mut self, eye: Vec3, third: bool, dt: f64) -> Vec3 {
        if !third || !self.set || dt > 0.25 || distance(&eye, &self.eye) > 6.0 {
            *self = Spring { eye, velocity: [0.0; 3], set: third };
            return eye;
        }
        let omega = 2.0 / 0.12;
        let x = omega * dt;
        let k = 1.0 / (1.0 + x + 0.48 * x * x + 0.235 * x * x * x);
        let change = sub(&self.eye, &eye);
        let temp = scale(&add(&self.velocity, &scale(&change, omega)), dt);
        self.velocity = scale(&sub(&self.velocity, &scale(&temp, omega)), k);
        self.eye = add(&eye, &scale(&add(&change, &temp), k));
        self.eye
    }
}

/// CameraOffset, :8257-8330: the eye in the body's frame, with the head tilted as it is. Each joint of the neck takes an even share of the tilt
/// (OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:13253-13300); all of them turn about the body's x, so turning the level pose, last joint first, is the same.
pub fn eye(b: &Body) -> Vec3 {
    let m = b.measures();
    if b.pose.origin_at_head() {
        // The origin is the head's place, wherever the tilt has taken it.
        return sub(&nodded(b, &add(&m.eye, &m.head)), &nodded(b, &m.head));
    }
    nodded(b, &m.eye)
}

/// A point of the head, turned with it about the neck. Where the back sways, the neck takes that back out again, so that the head is tilted as it is asked to be; one of two necks leans last
/// (PositionTorso, PositionHeads: OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:6755-6763, :5738-5785).
pub(super) fn nodded(b: &Body, p: &Vec3) -> Vec3 {
    let m = b.measures();
    let about = |p: &Vec3, joint: &Vec3, a: f32| add(joint, &turned_about_x(&sub(p, joint), a as f64));
    let bend = b.head - b.swayed;
    let mut at = *p;
    if bend != 0.0 {
        if m.neck.is_empty() {
            at = about(&at, &m.head, bend);
        } else {
            let each = bend / m.neck.len() as f32;
            at = m.neck.iter().rev().fold(at, |p, joint| about(&p, joint, each));
        }
    }
    if b.swayed != 0.0 {
        at = turned_about_x(&at, b.swayed as f64);
    }
    let lean = b.of.neck_leans as f64;
    if let Some(foot) = m.neck.first().filter(|_| lean != 0.0) {
        let foot = turned_about_x(foot, b.swayed as f64);
        let [x, y, z] = sub(&at, &foot);
        at = add(&foot, &[x * cos(lean) + z * sin(lean), y, z * cos(lean) - x * sin(lean)]);
    }
    at
}

/// Which way the eyes look, in the body's frame (SightTargetInSight, :3911).
pub fn look(b: &Body) -> Vec3 {
    turned_about_x(&[0.0, 1.0, 0.0], b.head as f64)
}

/// RotateX, on the right (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:1278-1330).
pub(super) fn turned_x(m: &Mat4, a: f64) -> Mat4 {
    let (c, s) = (cos(a), sin(a));
    let mut out = *m;
    for r in 0..4 {
        let (y, z) = (m[r * 4 + 1], m[r * 4 + 2]);
        out[r * 4 + 1] = y * c + z * s;
        out[r * 4 + 2] = y * -s + z * c;
    }
    out
}

/// RotateZ, on the right (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:1424-1487).
pub(super) fn turned_z(m: &Mat4, a: f64) -> Mat4 {
    let (c, s) = (cos(a), sin(a));
    let mut out = *m;
    for r in 0..4 {
        let (x, y) = (m[r * 4], m[r * 4 + 1]);
        out[r * 4] = x * c + y * s;
        out[r * 4 + 1] = x * -s + y * c;
    }
    out
}

/// The ship doesn't hold the camera back: in third person it can stand in a wall (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:3174). `seconds` since the last one is the tick's.
pub fn camera(b: &Body, view: View, views: &Views, spring: &mut Spring, seconds: f64) -> Camera {
    let near: f64 = if b.pose.is_prone() { 1.0 } else { 3.0 };
    let mut at = spring.follow(eye(b), view == View::Third, seconds);
    if view == View::Above {
        let of_body = turned_x(&translation(&[0.0, 0.0, views.above as f64]), b.head as f64);
        return Camera { at: multiply(&b.at, &of_body), near: near / 2.0 };
    }
    if view == View::Third {
        let [behind, above] = back_and_up(views.third);
        at = add(&at, &[0.0, -behind, above]);
    }
    let of_body = turned_x(&translation(&at), PI / 2.0 + b.head as f64);
    let mut of_body = moved_within(&of_body, &[0.0, 0.0, near / 2.0 - b.of.head_thickness]);
    if view == View::First && views.first[0] > 0.0 {
        // Back along the look and up across it (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:3584-3590).
        let [behind, above] = back_and_up(views.first);
        of_body = moved_within(&of_body, &[0.0, above, behind]);
    }
    Camera { at: multiply(&b.at, &of_body), near: near / 2.0 }
}

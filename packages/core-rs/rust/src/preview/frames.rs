// SPDX-License-Identifier: MIT
//! The change between the ship's frame and the world's (world.rs), and how what is outside is carried along when the ship moves.
//!
//! **Everything of Preview is in the ship's frame, in feet, those outside included.** So the ship's own places never change, whatever it does, and to those outside it is they who move: each time the ship goes
//! on, they go back by as much (`carry`). The world stands in its own frame, and the ship's place and turn in it (`Lies`) are the one link between the two.
//!
//! **Precision.** All of it is in doubles. People aboard have places under 3,000 ft and never feel the ship's motion: a place aboard is as exact at light speed as at rest. The ship's place is exact to 4e-12 ft
//! by the planet, to 1e-10 by the moon, and to 3e-7 a billion feet out, which is 34 s of the fastest warp; a hundredth of a foot would take 10^14 ft, a month and a half of it. So nothing is ever moved to a nearer
//! origin. One outside goes back by the ship's own step, not by the difference of two large places, so near the ship they keep a small body's exactness wherever the two are. Turns are multiplied up
//! and made square again when they drift (`Lies::go`).

use super::body::{Body, In};
use super::turning::rotation;
use super::works::Motion;
use crate::model::mat4::{identity, multiply, Mat4};
use crate::vec3::{add, cross, dot, length, sub, unit_div, Vec3};

/// Where the ship lies in the world.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Lies {
    /// From the ship's frame to the world's, a turn alone.
    pub attitude: Mat4,
    /// Its origin in the world's frame, ft.
    pub place: Vec3,
}

impl Lies {
    pub fn at(place: Vec3) -> Lies {
        Lies { attitude: identity(), place }
    }
    pub fn way_out(&self, v: &Vec3) -> Vec3 {
        turned(&self.attitude, v)
    }
    pub fn way_in(&self, v: &Vec3) -> Vec3 {
        turned_back(&self.attitude, v)
    }
    pub fn place_out(&self, p: &Vec3) -> Vec3 {
        add(&self.place, &self.way_out(p))
    }
    pub fn place_in(&self, p: &Vec3) -> Vec3 {
        self.way_in(&sub(p, &self.place))
    }
    /// A body's or a camera's matrix, from the ship's frame to the world's and back.
    pub fn matrix_out(&self, m: &Mat4) -> Mat4 {
        multiply(&self.matrix(), m)
    }
    pub fn matrix_in(&self, m: &Mat4) -> Mat4 {
        let at = self.place_in(&[m[3], m[7], m[11]]);
        let mut out = *m;
        for k in 0..3 {
            let axis = self.way_in(&[m[k], m[4 + k], m[8 + k]]);
            (out[k], out[4 + k], out[8 + k], out[k * 4 + 3]) = (axis[0], axis[1], axis[2], at[k]);
        }
        out
    }
    /// Both as one matrix, from the ship's frame to the world's: as it goes to the page.
    pub fn matrix(&self) -> Mat4 {
        let mut m = self.attitude;
        for k in 0..3 {
            m[k * 4 + 3] = self.place[k];
        }
        m
    }
    /// The ship goes on by a step.
    pub fn go(&mut self, step: &Step) {
        self.place = self.place_out(&step.by);
        if let Some(turn) = &step.turn {
            self.attitude = squared(multiply(&self.attitude, turn));
        }
    }
}

impl Motion {
    pub fn lies(&self) -> Lies {
        Lies { attitude: self.attitude, place: self.place }
    }
    pub fn go(&mut self, step: &Step) {
        let mut l = self.lies();
        l.go(step);
        (self.attitude, self.place) = (l.attitude, l.place);
    }
}

/// What the ship did in a tick, in the frame it had before: it went by `by`, and then turned about its origin.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Step {
    pub by: Vec3,
    /// From its frame after to its frame before; None when it didn't turn, and then nobody's matrix is multiplied.
    pub turn: Option<Mat4>,
}

impl Step {
    pub fn is_none(&self) -> bool {
        self.by == [0.0; 3] && self.turn.is_none()
    }
    pub fn moved(by: Vec3) -> Step {
        Step { by, turn: None }
    }
    pub fn turned(turn: Mat4) -> Step {
        Step { by: [0.0; 3], turn: Some(turn) }
    }
    /// This and then another, which is in the frame after this one.
    pub fn then(&self, next: &Step) -> Step {
        let by = self.turn.as_ref().map_or(next.by, |t| turned(t, &next.by));
        let turn = match (&self.turn, &next.turn) {
            (Some(a), Some(b)) => Some(multiply(a, b)),
            (a, b) => a.or(*b),
        };
        Step { by: add(&self.by, &by), turn }
    }
    /// A place that stands still in the world: where the ship has it after the step.
    pub fn place(&self, p: &Vec3) -> Vec3 {
        self.way(&sub(p, &self.by))
    }
    /// A way that stands still in the world.
    pub fn way(&self, v: &Vec3) -> Vec3 {
        self.turn.as_ref().map_or(*v, |t| turned_back(t, v))
    }
    /// The same of a body's or a camera's matrix.
    pub fn matrix(&self, m: &Mat4) -> Mat4 {
        let mut out = *m;
        let at = self.place(&[m[3], m[7], m[11]]);
        for k in 0..3 {
            if self.turn.is_some() {
                let axis = self.way(&[m[k], m[4 + k], m[8 + k]]);
                (out[k], out[4 + k], out[8 + k]) = (axis[0], axis[1], axis[2]);
            }
            out[k * 4 + 3] = at[k];
        }
        out
    }
}

/// One who is outside, after the ship went on. Their velocity is in their own frame and against the world, so it stays; one aboard isn't touched. Whether their surroundings are asked anew is
/// the caller's to say (run.rs `ship_went`).
pub fn carry(b: &mut Body, step: &Step) {
    if b.parent != In::World || step.is_none() {
        return;
    }
    b.at = step.matrix(&b.at);
    if step.turn.is_some() {
        // The angles they turn upright to are of the ship's frame too.
        b.toward = rotation(&b.at);
    }
}

/// Farther from the ship than this, what is outside is carried by its place in the world and no longer by the ship's step: a turn off by a billionth moves it more than a rule can bear.
const NEAR_FT: f64 = 10_000.0;

/// The ship's step with how it lay before it and after.
#[derive(Clone, Copy, Debug)]
pub struct Gone<'a> {
    pub step: &'a Step,
    pub was: Lies,
    pub is: Lies,
}

impl Gone<'_> {
    pub fn place(&self, p: &Vec3) -> Vec3 {
        if length(p) < NEAR_FT { self.step.place(p) } else { self.is.place_in(&self.was.place_out(p)) }
    }
    pub fn matrix(&self, m: &Mat4) -> Mat4 {
        if length(&[m[3], m[7], m[11]]) < NEAR_FT { self.step.matrix(m) } else { self.is.matrix_in(&self.was.matrix_out(m)) }
    }
}

/// Where in the world those outside stand who stay where they are. While one doesn't move by themselves, their place in the ship's frame is worked out from that each time and not from the one before: a ship may fly
/// for an hour, to the other star and back, and finds them on the very spot, their feet on the ground.
#[derive(Default)]
pub struct Stayed(Vec<Option<(Mat4, Mat4)>>);

impl Stayed {
    /// `carry` for a ship that flies. `who`: any number, the same one for the same body.
    pub fn carry(&mut self, who: usize, b: &mut Body, gone: &Gone) {
        if b.parent != In::World || gone.step.is_none() {
            return;
        }
        if self.0.len() <= who {
            self.0.resize(who + 1, None);
        }
        let stands = self.0[who].filter(|(at, _)| *at == b.at).map(|(_, world)| world);
        let (at, world) = match stands {
            Some(world) => (gone.is.matrix_in(&world), world),
            None => (gone.matrix(&b.at), gone.was.matrix_out(&b.at)),
        };
        b.at = at;
        self.0[who] = Some((at, world));
        if gone.step.turn.is_some() {
            b.toward = rotation(&b.at);
        }
    }
}

/// The turn alone of a matrix, on a way.
fn turned(m: &Mat4, v: &Vec3) -> Vec3 {
    [0, 4, 8].map(|r| m[r] * v[0] + m[r + 1] * v[1] + m[r + 2] * v[2])
}
fn turned_back(m: &Mat4, v: &Vec3) -> Vec3 {
    [0, 1, 2].map(|c| m[c] * v[0] + m[4 + c] * v[1] + m[8 + c] * v[2])
}

/// A turn made square again once it is off by a billionth. Before that it is let be, so that a short flight has the game's own bits.
fn squared(m: Mat4) -> Mat4 {
    let col = |k: usize| [m[k], m[4 + k], m[8 + k]];
    let (x, y, z) = (col(0), col(1), col(2));
    let off = [dot(&x, &x) - 1.0, dot(&y, &y) - 1.0, dot(&z, &z) - 1.0, dot(&x, &y), dot(&y, &z), dot(&z, &x)];
    if off.iter().all(|e| e.abs() < 1e-9) {
        return m;
    }
    let y = unit_div(&y);
    let x = unit_div(&cross(&y, &z));
    let z = cross(&x, &y);
    [x[0], y[0], z[0], 0.0, x[1], y[1], z[1], 0.0, x[2], y[2], z[2], 0.0, 0.0, 0.0, 0.0, 1.0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::mat4::rotation as turn;

    fn near(a: &Vec3, b: &Vec3, within: f64) {
        assert!(sub(a, b).iter().all(|e| e.abs() < within), "{a:?} {b:?}");
    }

    #[test]
    fn what_stands_in_the_world_stands_there_however_the_ship_goes() {
        let mut l = Lies { attitude: turn(&[1.0, 2.0, 3.0], 40.0).unwrap(), place: [5e8, -2e4, 300.0] };
        // One 90 ft off, known in the ship's frame alone, and carried through a thousand ticks of turning at 200 m/s.
        let mut p = [30.0, 80.0, -10.0];
        let stands = l.place_out(&p);
        let step = Step { by: [0.02, 6.56, -0.4], turn: Some(turn(&[0.2, -0.1, 1.0], 0.3).unwrap()) };
        for _ in 0..1000 {
            p = step.place(&p);
            l.go(&step);
        }
        near(&l.place_out(&p), &stands, 1e-3);
        near(&l.place_in(&stands), &p, 1e-3);
    }

    #[test]
    fn one_who_stays_is_found_on_the_very_spot_after_a_flight_to_the_other_star() {
        let mut was = Lies::at([10.0, -40.0, 7.3]);
        let middle = Lies { attitude: turn(&[0.0, 0.0, 1.0], 33.0).unwrap(), place: [80.0, 25.0, 3.0] }.matrix();
        let mut b = Body { parent: In::World, at: was.matrix_in(&middle), ..crate::preview::body::Body::standing(crate::preview::figure::measures(&crate::preview::character::Character::DEFAULT_HUMAN, true).into(), identity(), 0) };
        let mut stayed = Stayed::default();
        // A second of warp at a time, turning all the while; then straight home.
        for k in 0..4_000 {
            let mut step = Step { by: [0.0, 1.7e5, 40.0], turn: Some(turn(&[0.3, 0.1, 1.0], 0.2).unwrap()) };
            if k == 3_999 {
                step.by = was.place_in(&[12.0, -30.0, 9.0]);
            }
            let mut is = was;
            is.go(&step);
            stayed.carry(3, &mut b, &Gone { step: &step, was, is });
            was = is;
        }
        near(&was.place_out(&[b.at[3], b.at[7], b.at[11]]), &[80.0, 25.0, 3.0], 1e-6);
        near(&was.way_out(&[b.at[2], b.at[6], b.at[10]]), &[0.0, 0.0, 1.0], 1e-7);
    }

    #[test]
    fn two_steps_are_as_one_and_no_turn_leaves_every_other_number_alone() {
        let (a, b) = (Step { by: [1.0, 2.0, 3.0], turn: Some(turn(&[0.0, 0.0, 1.0], 30.0).unwrap()) }, Step { by: [0.0, 5.0, 0.0], turn: Some(turn(&[1.0, 0.0, 0.0], 10.0).unwrap()) });
        let p = [7.0, -4.0, 2.0];
        near(&a.then(&b).place(&p), &b.place(&a.place(&p)), 1e-12);
        let m = turn(&[1.0, 1.0, 0.0], 25.0).unwrap();
        let mut up = m;
        up[11] -= 0.1;
        assert_eq!(Step::moved([0.0, 0.0, 0.1]).matrix(&m), up);
    }
}

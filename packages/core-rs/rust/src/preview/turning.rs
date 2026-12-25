// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Turning a body upright, by the game's own Euler angles: one angle at a time, each by its own limit, so a body crossing from
//! one gravity to another swings round in the way the game's does and no shorter one. Ported line for line; the order of the
//! turns and the fuzzy zeros matter.
//!
//! A `Mat4` is row-major here as everywhere in the crate. The game's AuMatrix4x4 is column-major, and its arithmetic is written
//! below on its own order (`Columns`), turned round at the edges, so that each line can be held against its source. A body's
//! matrix is a turn and a place, so the bottom row is 0 0 0 1 and the game's division by w never happens; it is left out.

use super::body::{Body, In};
use crate::geometry::rasterise::{fuzzy_eq, fuzzy_zero};
use crate::js::jsmath::{atan2, cos, sin};
use crate::model::mat4::Mat4;
use crate::vec3::{cross, dot, same_point, scale, sub, unit_div_or_x, Vec3};
use std::f64::consts::PI;

/// DaCreature::OrientationSpeed, radians a second (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:5070-5073). The base class's 90
/// degrees a second (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.h:2948) is never a person's.
pub const UPRIGHT_RAD_S: f64 = std::f64::consts::PI;

const ZERO: Vec3 = [0.0; 3];
const UP: Vec3 = [0.0, 0.0, 1.0];

// ------------------------------------------------------------------ the game's matrix arithmetic

/// AuMatrix4x4::C: column by column, the place at 12, 13 and 14 (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:27-33).
type Columns = [f64; 16];

/// A `Mat4` as the game has it, and the other way round.
fn flipped(m: &[f64; 16]) -> [f64; 16] {
    std::array::from_fn(|i| m[(i % 4) * 4 + i / 4])
}

/// The three columns times v; a coordinate of 0 isn't multiplied (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:878-924 and :1056-1103).
fn turn(c: &Columns, v: &Vec3) -> Vec3 {
    let part = |k: usize, r: usize| if v[k] == 0.0 { 0.0 } else { c[k * 4 + r] * v[k] };
    std::array::from_fn(|r| part(0, r) + part(1, r) + part(2, r))
}

/// Project, OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:857-939.
fn project(c: &Columns, p: &Vec3) -> Vec3 {
    if same_point(p, &ZERO) {
        return [c[12], c[13], c[14]];
    }
    let t = turn(c, p);
    std::array::from_fn(|r| t[r] + c[12 + r])
}

/// inv, OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:1607-1676: Gauss and Jordan in place, the largest pivot first. A matrix with no inverse comes back half done, as there.
fn inverse(c: &Columns) -> Columns {
    let mut a = *c;
    let mut swap = [0usize; 4];
    for l in 0..4 {
        let row = l * 4;
        let mut p = a[row + l].abs();
        let mut j = 0;
        for i in l + 1..4 {
            let q = a[i * 4 + l].abs();
            if q > p {
                p = q;
                j = i;
            }
        }
        if p == 0.0 {
            return a;
        }
        if j != 0 {
            swap[l] = j;
            for k in 0..4 {
                a.swap(row + k, j * 4 + k);
            }
        }
        let p = 1.0 / a[row + l];
        for k in 0..4 {
            if k == l {
                a[row + k] = p;
            } else {
                a[row + k] *= p;
            }
        }
        for i in 0..4 {
            let q = a[i * 4 + l];
            if i == l || q == 0.0 {
                continue;
            }
            for k in 0..4 {
                let b = a[row + k];
                if k == l {
                    a[i * 4 + k] = -q * p;
                } else if b != 0.0 {
                    a[i * 4 + k] -= b * q;
                }
            }
        }
    }
    for l in (0..3).rev() {
        let j = swap[l];
        if j != 0 {
            for i in 0..4 {
                a.swap(i * 4 + l, i * 4 + j);
            }
        }
    }
    a
}

/// UnProjectVector, OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:1133-1136: the difference of two places, with the rounding that brings.
fn unproject_vector(inverse: &Columns, v: &Vec3) -> Vec3 {
    sub(&project(inverse, v), &project(inverse, &ZERO))
}

/// ProjectVector and UnProjectVector: a direction out of the body's frame and into it.
pub fn out_of(m: &Mat4, v: &Vec3) -> Vec3 {
    turn(&flipped(m), v)
}
pub fn into(m: &Mat4, v: &Vec3) -> Vec3 {
    unproject_vector(&inverse(&flipped(m)), v)
}

/// Project and UnProject: a place out of the body's frame and into it.
pub fn place_out_of(m: &Mat4, p: &Vec3) -> Vec3 {
    project(&flipped(m), p)
}
pub fn place_into(m: &Mat4, p: &Vec3) -> Vec3 {
    project(&inverse(&flipped(m)), p)
}

/// Location(): where a body's origin is.
pub fn place(m: &Mat4) -> Vec3 {
    [m[3], m[7], m[11]]
}

/// Translate(at), then Rotate(angles): about x, then y, then z, each on the right (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:1253-1487, :1572-1580).
pub fn placed(at: &Vec3, angles: &Vec3) -> Mat4 {
    let mut c: Columns = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    translate(&mut c, at);
    // RotateX
    let (co, s) = (cos(angles[0]), sin(angles[0]));
    for r in 0..4 {
        let (y, z) = (c[4 + r], c[8 + r]);
        c[4 + r] = y * co + z * s;
        c[8 + r] = y * -s + z * co;
    }
    // RotateY
    let (co, s) = (cos(angles[1]), sin(angles[1]));
    for r in 0..4 {
        let (x, z) = (c[r], c[8 + r]);
        c[r] = x * co + z * -s;
        c[8 + r] = x * s + z * co;
    }
    // RotateZ
    let (co, s) = (cos(angles[2]), sin(angles[2]));
    for r in 0..4 {
        let (x, y) = (c[r], c[4 + r]);
        c[r] = x * co + y * s;
        c[4 + r] = x * -s + y * co;
    }
    flipped(&c)
}

/// Translate, OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:1572-1580.
fn translate(c: &mut Columns, v: &Vec3) {
    for r in 0..4 {
        c[12 + r] += c[r] * v[0] + c[4 + r] * v[1] + c[8 + r] * v[2];
    }
}

/// Translate on a body's own matrix: `by` in its own frame (AuAtomPos::Translate).
pub fn moved_within(m: &Mat4, by: &Vec3) -> Mat4 {
    let mut c = flipped(m);
    translate(&mut c, by);
    flipped(&c)
}

/// A matrix that is only a translation, times the body's: `by` in the ship's frame (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:8401-8403).
pub fn moved_by(m: &Mat4, by: &Vec3) -> Mat4 {
    crate::model::mat4::multiply(&crate::model::mat4::translation(by), m)
}

/// RotateAxis on the identity, then Project: `v` turned by `a` about a unit `axis` (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:1147-1239).
pub fn turned_about(v: &Vec3, a: f64, axis: &Vec3) -> Vec3 {
    let (c, s) = (cos(-a), sin(-a));
    let [x, y, z] = *axis;
    let m: Columns = [
        (x * x) * (1.0 - c) + c, (x * y) * (1.0 - c) - (z * s), (x * z) * (1.0 - c) + (y * s), 0.0,
        (y * x) * (1.0 - c) + (z * s), (y * y) * (1.0 - c) + c, (y * z) * (1.0 - c) - (x * s), 0.0,
        (z * x) * (1.0 - c) - (y * s), (z * y) * (1.0 - c) + (x * s), (z * z) * (1.0 - c) + c, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    project(&m, v)
}

/// AuPoint::RotateX, OpenShoresMain@063e763 src/lib/math/aupoint.h:1523-1532.
pub fn turned_about_x(v: &Vec3, a: f64) -> Vec3 {
    let (c, s) = (cos(a), sin(a));
    [v[0], c * v[1] + -s * v[2], s * v[1] + c * v[2]]
}

/// AuPoint::Unit(len), src/lib/math/aupoint.h: made `len` long; a vector of no length gets it as its x.
pub fn made_long(v: &Vec3, len: f64) -> Vec3 {
    let l = crate::vec3::length(v);
    if l == 0.0 {
        return [len, v[1], v[2]];
    }
    let k = if l != 1.0 { len / l } else { len };
    if k != 1.0 { scale(v, k) } else { *v }
}

// ------------------------------------------------------------------ the Euler angles

/// The Euler angles of a plane given by its x and y (AuPoint::CalculateRotation, OpenShoresMain@063e763 src/lib/math/aupoint.cpp:599-647, with AuMatrix3x3's own division).
pub fn rotation_of_plane(x: &Vec3, y: &Vec3) -> Vec3 {
    // Unit gives x = 1 to a vector of no length, which is what the game's first branch writes too.
    let fx = unit_div_or_x(x);
    let fy = if !same_point(y, &ZERO) {
        *y
    } else if same_point(&fx, &[0.0, 1.0, 0.0]) {
        [-1.0, 0.0, 0.0]
    } else if same_point(&fx, &[0.0, -1.0, 0.0]) {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let fy = unit_div_or_x(&fy);
    let mut rot = ZERO;
    let fz = cross(&fx, &fy);
    if fz[1] != 0.0 {
        rot[0] = -atan2(fz[1], fz[2]);
        if fz[0] != 0.0 {
            rot[1] = atan2(fz[0], (fz[2] * fz[2] + fz[1] * fz[1]).sqrt());
        }
    } else if fz[0] != 0.0 {
        rot[1] = atan2(fz[0], fz[2]);
    } else if fz[2] < 0.0 {
        rot[1] = PI;
    }

    // AuMatrix3x3(rot) (OpenShoresMain@063e763 src/lib/math/aumatrix3x3.h:19-61), and a point over it (OpenShoresMain@063e763 src/lib/math/aupoint.cpp:63-69).
    let turn = |a: f64| {
        let c = cos(a);
        if c.abs() == 1.0 {
            return (c, 0.0);
        }
        let s = sin(a);
        (if s.abs() == 1.0 { 0.0 } else { c }, s)
    };
    let ((cx, sx), (cy, sy), (cz, sz)) = (turn(rot[0]), turn(rot[1]), turn(rot[2]));
    let sysz = sy * sz;
    let sycz = sy * cz;
    let v = [
        [cy * cz, -cy * sz, sy],
        [cx * sz + sx * sycz, cx * cz - sx * sysz, -sx * cy],
        [sx * sz - cx * sycz, sx * cz + cx * sysz, cx * cy],
    ];
    let tem: [f64; 2] = std::array::from_fn(|k| v[0][k] * fx[0] + v[1][k] * fx[1] + v[2][k] * fx[2]);
    rot[2] = atan2(tem[1], tem[0]);

    rot.map(|a| if fuzzy_zero(a) { 0.0 } else { a })
}

/// Rotation(): the same of a matrix (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:500-510). The axes are found as places less the origin, so they are coarser the farther the body is from the ship's origin.
pub fn rotation(m: &Mat4) -> Vec3 {
    let c = flipped(m);
    let origin = [c[12], c[13], c[14]];
    let vx = sub(&project(&c, &[1.0, 0.0, 0.0]), &origin);
    let vy = sub(&project(&c, &[0.0, 1.0, 0.0]), &origin);
    rotation_of_plane(&vx, &vy)
}

// ------------------------------------------------------------------ upright

/// DaCreature::OkToOrient, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:5075-5102, over DaAtom::OkToOrient, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3498-3507: not on a ladder, nor in the air out of
/// control, nor where there is no up, nor one of the crew who still turns (`Body::turning`).
/// `around` must be fresh.
pub fn may_turn_upright(b: &Body) -> bool {
    if b.turning || b.pose.is_locked() || b.pose.is_ladder() {
        return false;
    }
    if same_point(&b.around.floor_normal, &ZERO) || same_point(&b.around.up, &ZERO) {
        return false;
    }
    // Prone or not, being on the ground is being in control. In an atmosphere those near enough the floor to jump turn too.
    b.in_control() || (b.around.in_atmosphere && super::player::may_jump(b))
}

/// Sets what the body is to be turned to, along gravity or, prone, along the floor; at rest it is turned there at once
/// (DaCreature::Orient, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:5104-5178, over DaAtom::Orient, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3509-3565). Whether it was turned here and now, and then it is
/// at `at` as well. `at` is where a move is taking it, `floor` the floor's normal in the ship's frame. `around` must be fresh.
pub fn orient(b: &mut Body, at: &Vec3, floor: &Vec3) -> bool {
    if !may_turn_upright(b) {
        b.toward = rotation(&b.at);
        return false;
    }
    // Out of control the velocity keeps its way in the ship.
    let kept = (!b.in_control()).then(|| out_of(&b.at, &b.velocity));
    let floor_normal = out_of(&b.at, &b.around.floor_normal);
    let up = out_of(&b.at, &b.around.up);
    let oriented = if b.pose.is_prone() && b.on_ground() {
        orient_to(b, at, floor)
    } else if kept.is_none() || b.parent == In::Ship || b.around.in_atmosphere {
        orient_to(b, at, &up)
    } else {
        false
    };
    if !oriented {
        return false;
    }
    let inverse = inverse(&flipped(&b.at));
    if let Some(v) = kept {
        b.velocity = unproject_vector(&inverse, &v);
    }
    b.around.up = unproject_vector(&inverse, &up);
    b.around.floor_normal = unproject_vector(&inverse, &floor_normal);
    true
}

/// DaAtom::Orient, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3517-3565.
fn orient_to(b: &mut Body, at: &Vec3, n: &Vec3) -> bool {
    if fuzzy_eq(&b.around.floor_normal, &UP) {
        b.toward = rotation(&b.at);
        return false;
    }
    let ahead = unit_div_or_x(&out_of(&b.at, &[0.0, 1.0, 0.0]));
    let vx = if dot(&ahead, n).abs() > 0.9 {
        // Looking along the way up: by the body's x.
        unit_div_or_x(&out_of(&b.at, &[1.0, 0.0, 0.0]))
    } else {
        unit_div_or_x(&cross(&ahead, n))
    };
    let vy = unit_div_or_x(&cross(n, &vx));
    let to = rotation_of_plane(&vx, &vy);
    b.toward = to;
    if fuzzy_eq(&to, &rotation(&b.at)) || !b.at_rest {
        return false;
    }
    b.at = placed(at, &to);
    true
}

/// The first step of a tick: `toward` by at most `UPRIGHT_RAD_S` on each angle, the velocity keeping its way in the ship (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:512-577).
/// Whether it turned: that counts as a change of place.
pub fn turn_upright(b: &mut Body, seconds: f64) -> bool {
    if !may_turn_upright(b) {
        return false;
    }
    let rot = rotation(&b.at);
    if fuzzy_eq(&rot, &b.toward) {
        return false;
    }
    let most = seconds * UPRIGHT_RAD_S;
    let to: Vec3 = std::array::from_fn(|k| {
        let mut by = b.toward[k] - rot[k];
        if by > PI {
            by -= PI * 2.0;
        } else if by < -PI {
            by += PI * 2.0;
        }
        if by > most {
            by = most;
        } else if by < -most {
            by = -most;
        }
        rot[k] + by
    });
    let velocity = out_of(&b.at, &b.velocity);
    let up = out_of(&b.at, &b.around.up);
    let floor_normal = out_of(&b.at, &b.around.floor_normal);
    b.at = placed(&place(&b.at), &to);
    let inverse = inverse(&flipped(&b.at));
    b.velocity = unproject_vector(&inverse, &velocity);
    b.around.up = unproject_vector(&inverse, &up);
    b.around.floor_normal = unproject_vector(&inverse, &floor_normal);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matrix_built_of_angles_gives_them_back() {
        for a in [[0.0, 0.0, 0.3], [0.4, 0.0, 0.0], [0.2, -0.5, 1.1], [-1.2, 0.7, -2.5]] {
            let m = placed(&[10.0, -20.0, 5.0], &a);
            let r = rotation(&m);
            assert!((0..3).all(|k| (r[k] - a[k]).abs() < 1e-12), "{a:?} {r:?}");
        }
    }

    #[test]
    fn into_undoes_out_of() {
        let m = placed(&[10.0, -20.0, 5.0], &[0.2, -0.5, 1.1]);
        let v = [1.0, 2.0, 3.0];
        let back = into(&m, &out_of(&m, &v));
        assert!((0..3).all(|k| (back[k] - v[k]).abs() < 1e-12), "{back:?}");
        let p = place_into(&m, &place_out_of(&m, &v));
        assert!((0..3).all(|k| (p[k] - v[k]).abs() < 1e-12), "{p:?}");
        // The ship's x, seen by a body turned a quarter to the left, is behind it: -y.
        let left = placed(&[0.0; 3], &[0.0, 0.0, PI / 2.0]);
        let x = into(&left, &[1.0, 0.0, 0.0]);
        assert!((x[1] + 1.0).abs() < 1e-12, "{x:?}");
    }
}

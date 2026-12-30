// SPDX-License-Identifier: MIT
//! Binary `.osma` v1 keyframed animation clip loader, sampler, crossfader, additive head aim,
//! and safe non-humanoid skeleton retargeting (`api/osma.md`, OSM API 1.3).

use super::{Bone, BONES};
use crate::figure::bones::Rest;
use crate::format::errors::SohError;
use crate::js::jsmath::{acos, cos, sin};
use crate::preview::character::Dna;
use std::f32::consts::FRAC_PI_2;

#[inline]
fn cosf(x: f32) -> f32 {
    cos(f64::from(x)) as f32
}

#[inline]
fn sinf(x: f32) -> f32 {
    sin(f64::from(x)) as f32
}

#[inline]
fn acosf(x: f32) -> f32 {
    acos(f64::from(x.clamp(-1.0, 1.0))) as f32
}

/// Fixed 24-byte header size in `api/osma.md`.
pub const OSMA_HEADER_BYTES: usize = 24;
/// Per-clip byte cap (`4 MiB`).
pub const MAX_OSMA_BYTES: usize = 4 * 1024 * 1024;
/// Maximum animated joints per clip (`1..=64`).
pub const MAX_OSMA_JOINTS: usize = 64;
/// Minimum non-zero bone axis length enforced when sanitizing/retargeting matrices.
pub const MIN_BONE_SCALE: f32 = 1e-4;

/// Identity row-major `3x4` affine bone transform.
pub const IDENTITY_BONE: Bone = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];

/// Canonical joint addressing mode stored at header offset `15`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JointMode {
    /// Canonical `DpBody` bone slots (`0..60`).
    Canonical = 0,
    /// Fixed 32-byte UTF-8 NUL-padded joint names for `.osmm` v2 rigs.
    Named = 1,
}

/// Parsed `.osma` v1 keyframed animation clip.
#[derive(Clone, PartialEq, Debug)]
pub struct OsmaClip {
    pub version: u16,
    pub flags: u16,
    pub fps: f32,
    pub frames: usize,
    pub looping: bool,
    pub joint_mode: JointMode,
    pub stride_ft: f32,
    pub joint_indices: Vec<u8>,
    pub joint_names: Vec<String>,
    /// Frame-major then joint-major (`frames * joint_count` matrices).
    pub poses: Vec<Bone>,
}

fn read_u16(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

fn read_f32(bytes: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

impl OsmaClip {
    /// Parses and validates a binary `.osma` v1 clip byte-for-byte against `api/osma.md`.
    pub fn parse(bytes: &[u8]) -> Result<Self, SohError> {
        if bytes.len() < OSMA_HEADER_BYTES {
            return Err(SohError::new("OSMA clip is shorter than its 24-byte header."));
        }
        if bytes.len() > MAX_OSMA_BYTES {
            return Err(SohError::new("OSMA clip exceeds the 4 MiB size limit."));
        }
        if &bytes[0..4] != b"OSMA" {
            return Err(SohError::new("Invalid OSMA magic bytes."));
        }
        let version = read_u16(bytes, 4);
        if version != 1 {
            return Err(SohError::new(format!("Unsupported OSMA version {version}; expected 1.")));
        }
        let flags = read_u16(bytes, 6);
        if flags != 0 {
            return Err(SohError::new(format!("Unsupported OSMA flags {flags}; expected 0 for version 1.")));
        }
        let fps = read_f32(bytes, 8);
        if !fps.is_finite() || fps <= 0.0 {
            return Err(SohError::new("OSMA fps must be finite and greater than 0."));
        }
        let frames = usize::from(read_u16(bytes, 12));
        if frames == 0 {
            return Err(SohError::new("OSMA clip must contain at least 1 frame."));
        }
        let loop_byte = bytes[14];
        if loop_byte > 1 {
            return Err(SohError::new("OSMA loop flag must be 0 or 1."));
        }
        let joint_mode = match bytes[15] {
            0 => JointMode::Canonical,
            1 => JointMode::Named,
            other => return Err(SohError::new(format!("Unsupported OSMA joint_mode {other}; expected 0 or 1."))),
        };
        let stride_ft = read_f32(bytes, 16);
        if !stride_ft.is_finite() || stride_ft < 0.0 {
            return Err(SohError::new("OSMA stride_ft must be finite and non-negative."));
        }
        let joint_count = usize::from(read_u16(bytes, 20));
        if joint_count == 0 || joint_count > MAX_OSMA_JOINTS {
            return Err(SohError::new(format!("OSMA joint_count {joint_count} must be in 1..={MAX_OSMA_JOINTS}.")));
        }
        let reserved = read_u16(bytes, 22);
        if reserved != 0 {
            return Err(SohError::new("OSMA reserved field must be 0."));
        }

        let table_bytes = match joint_mode {
            JointMode::Canonical => joint_count,
            JointMode::Named => joint_count.checked_mul(32).ok_or_else(|| SohError::new("OSMA joint table overflows."))?,
        };
        let pose_count = frames.checked_mul(joint_count).ok_or_else(|| SohError::new("OSMA pose count overflows."))?;
        let pose_bytes = pose_count.checked_mul(48).ok_or_else(|| SohError::new("OSMA pose stream overflows."))?;
        let expected = OSMA_HEADER_BYTES
            .checked_add(table_bytes)
            .and_then(|n| n.checked_add(pose_bytes))
            .ok_or_else(|| SohError::new("OSMA file size overflows."))?;
        if bytes.len() != expected {
            return Err(SohError::new(format!("OSMA size mismatch: expected {expected} bytes, got {}.", bytes.len())));
        }

        let mut joint_indices = Vec::new();
        let mut joint_names = Vec::new();
        match joint_mode {
            JointMode::Canonical => {
                joint_indices.reserve(joint_count);
                for &idx in &bytes[OSMA_HEADER_BYTES..OSMA_HEADER_BYTES + joint_count] {
                    if usize::from(idx) >= BONES {
                        return Err(SohError::new(format!("OSMA canonical bone index {idx} out of range 0..{BONES}.")));
                    }
                    joint_indices.push(idx);
                }
            }
            JointMode::Named => {
                joint_names.reserve(joint_count);
                for j in 0..joint_count {
                    let start = OSMA_HEADER_BYTES + j * 32;
                    let slot = &bytes[start..start + 32];
                    let end = slot.iter().position(|&b| b == 0).unwrap_or(32);
                    let name = std::str::from_utf8(&slot[..end])
                        .map_err(|_| SohError::new(format!("OSMA named joint {j} is not valid UTF-8.")))?;
                    if name.is_empty() {
                        return Err(SohError::new(format!("OSMA named joint {j} is empty.")));
                    }
                    joint_names.push(name.to_owned());
                }
            }
        }

        let data_start = OSMA_HEADER_BYTES + table_bytes;
        let mut poses = Vec::with_capacity(pose_count);
        for p in 0..pose_count {
            let off = data_start + p * 48;
            let mut m = [0.0f32; 12];
            for (k, out) in m.iter_mut().enumerate() {
                let v = read_f32(bytes, off + k * 4);
                if !v.is_finite() {
                    return Err(SohError::new(format!("OSMA pose {p} contains non-finite matrix value.")));
                }
                *out = v;
            }
            poses.push(m);
        }

        Ok(Self {
            version,
            flags,
            fps,
            frames,
            looping: loop_byte == 1,
            joint_mode,
            stride_ft,
            joint_indices,
            joint_names,
            poses,
        })
    }

    pub fn joint_count(&self) -> usize {
        match self.joint_mode {
            JointMode::Canonical => self.joint_indices.len(),
            JointMode::Named => self.joint_names.len(),
        }
    }

    fn frame_blend(&self, phase: f32) -> (usize, usize, f32) {
        if self.frames <= 1 {
            return (0, 0, 0.0);
        }
        let p = if !phase.is_finite() { 0.0 } else { phase };
        if self.looping {
            let wrapped = p.rem_euclid(1.0);
            let f = wrapped * self.frames as f32;
            let f0 = (f.floor() as usize) % self.frames;
            let f1 = (f0 + 1) % self.frames;
            (f0, f1, f - f.floor())
        } else {
            let clamped = p.clamp(0.0, 1.0);
            let max_i = self.frames - 1;
            let f = clamped * max_i as f32;
            let f0 = (f.floor() as usize).min(max_i);
            let f1 = (f0 + 1).min(max_i);
            (f0, f1, (f - f0 as f32).clamp(0.0, 1.0))
        }
    }

    fn joint_at(&self, f0: usize, f1: usize, t: f32, j: usize) -> Bone {
        let jc = self.joint_count();
        let a = self.poses[f0 * jc + j];
        let b = self.poses[f1 * jc + j];
        if f0 == f1 || t <= 0.0 {
            sanitize_bone(&a, IDENTITY_BONE)
        } else if t >= 1.0 {
            sanitize_bone(&b, IDENTITY_BONE)
        } else {
            interpolate_bone(&a, &b, t)
        }
    }

    /// Samples canonical `DpBody` slots at normalized `phase` (`0..=1`), leaving unanimated slots from `base`.
    pub fn sample_frame(&self, phase: f32, base: &[Bone; BONES]) -> [Bone; BONES] {
        let mut out = *base;
        if self.joint_mode != JointMode::Canonical {
            return out;
        }
        let (f0, f1, t) = self.frame_blend(phase);
        for (j, &slot) in self.joint_indices.iter().enumerate() {
            let idx = usize::from(slot);
            if idx < BONES {
                out[idx] = self.joint_at(f0, f1, t, j);
            }
        }
        out
    }

    /// Samples named joints for `.osmm` v2 rigs at normalized `phase` (`0..=1`).
    pub fn sample_named(&self, phase: f32) -> Vec<(&str, Bone)> {
        if self.joint_mode != JointMode::Named {
            return Vec::new();
        }
        let (f0, f1, t) = self.frame_blend(phase);
        self.joint_names
            .iter()
            .enumerate()
            .map(|(j, name)| (name.as_str(), self.joint_at(f0, f1, t, j)))
            .collect()
    }

    /// Maps each target joint name to its index in `self.joint_names`, when present.
    pub fn bind_named_joints(&self, target_names: &[&str]) -> Vec<Option<usize>> {
        if self.joint_mode != JointMode::Named {
            return vec![None; target_names.len()];
        }
        target_names
            .iter()
            .map(|want| self.joint_names.iter().position(|have| have == want))
            .collect()
    }
}

/// Sample and crossfade `clip_a` (at `phase_a`) and `clip_b` (at `phase_b`) by `blend` (`0..=1`) over `base`.
pub fn blend_clips(
    base: &[Bone; BONES],
    clip_a: &OsmaClip,
    phase_a: f32,
    clip_b: &OsmaClip,
    phase_b: f32,
    blend: f32,
) -> [Bone; BONES] {
    let w = if blend.is_finite() { blend.clamp(0.0, 1.0) } else { 0.0 };
    let a = clip_a.sample_frame(phase_a, base);
    let b = clip_b.sample_frame(phase_b, base);
    std::array::from_fn(|i| interpolate_bone(&a[i], &b[i], w))
}

/// Apply additive head yaw/pitch around the posed head/neck joint pivots outside seats
/// (`seated == true` leaves bones untouched).
pub fn apply_head_aim(bones: &mut [Bone; BONES], head_yaw: f32, head_pitch: f32, seated: bool, rest: &Rest) {
    apply_head_aim_about(bones, head_yaw, head_pitch, seated, rest.head, (rest.neck > 0).then_some(rest.foot_of_neck));
}

/// Apply additive head yaw/pitch around explicit rest-frame head and optional neck pivots
/// (`seated == true` leaves bones untouched).
pub fn apply_head_aim_about(
    bones: &mut [Bone; BONES],
    head_yaw: f32,
    head_pitch: f32,
    seated: bool,
    head_pivot_rest: [f64; 3],
    neck_pivot_rest: Option<[f64; 3]>,
) {
    if seated {
        return;
    }
    let yaw = if head_yaw.is_finite() { head_yaw.clamp(-FRAC_PI_2, FRAC_PI_2) } else { 0.0 };
    let pitch = if head_pitch.is_finite() { head_pitch.clamp(-FRAC_PI_2, FRAC_PI_2) } else { 0.0 };
    if yaw == 0.0 && pitch == 0.0 {
        return;
    }
    let head_pitch_share = if let Some(neck_rest) = neck_pivot_rest {
        if pitch != 0.0 {
            let neck_share = rot_x_3x3(pitch * 0.25);
            let neck_pivot = transform_point(&bones[8], &neck_rest);
            bones[8] = rotate_about_pivot(&neck_share, &neck_pivot, &sanitize_bone(&bones[8], IDENTITY_BONE));
            bones[7] = rotate_about_pivot(&neck_share, &neck_pivot, &sanitize_bone(&bones[7], IDENTITY_BONE));
            pitch * 0.75
        } else {
            0.0
        }
    } else {
        pitch
    };
    let aim = mul_rot(&rot_z_3x3(yaw), &rot_x_3x3(head_pitch_share));
    let head_pivot = transform_point(&bones[7], &head_pivot_rest);
    bones[7] = rotate_about_pivot(&aim, &head_pivot, &sanitize_bone(&bones[7], IDENTITY_BONE));
}

fn transform_point(b: &Bone, p: &[f64; 3]) -> [f32; 3] {
    let [px, py, pz] = [p[0] as f32, p[1] as f32, p[2] as f32];
    [
        b[0] * px + b[1] * py + b[2] * pz + b[3],
        b[4] * px + b[5] * py + b[6] * pz + b[7],
        b[8] * px + b[9] * py + b[10] * pz + b[11],
    ]
}

fn rotate_about_pivot(l: &[f32; 9], pivot: &[f32; 3], b: &Bone) -> Bone {
    let mut out = apply_linear_left(l, b);
    let dx = b[3] - pivot[0];
    let dy = b[7] - pivot[1];
    let dz = b[11] - pivot[2];
    out[3] = pivot[0] + l[0] * dx + l[1] * dy + l[2] * dz;
    out[7] = pivot[1] + l[3] * dx + l[4] * dy + l[5] * dz;
    out[11] = pivot[2] + l[6] * dx + l[7] * dy + l[8] * dz;
    sanitize_bone(&out, *b)
}

/// Retarget sampled canonical bones cleanly onto any `DpBody` skeleton without NaN or zero scales.
pub fn retarget_to_skeleton(
    base: &[Bone; BONES],
    source: &[Bone; BONES],
    rest: &Rest,
    dna: &Dna,
) -> [Bone; BONES] {
    let mut out: [Bone; BONES] = std::array::from_fn(|i| sanitize_bone(&base[i], IDENTITY_BONE));

    let valid_source = |idx: usize| -> Option<Bone> {
        let b = source[idx];
        is_usable_bone(&b).then(|| sanitize_bone(&b, IDENTITY_BONE))
    };

    // Torso segments
    for (k, slot) in out.iter_mut().enumerate().take(rest.back.min(7)) {
        if let Some(b) = valid_source(k) {
            *slot = b;
        }
    }
    // Primary head & neck
    if let Some(b) = valid_source(7) {
        out[7] = b;
    }
    for k in 0..rest.neck.min(4) {
        if let Some(b) = valid_source(8 + k) {
            out[8 + k] = b;
        }
    }
    // Secondary head & neck (inherit head 0 gently if clip omits head 1)
    if rest.heads > 1 {
        let h1 = valid_source(12).filter(|b| *b != IDENTITY_BONE).or_else(|| valid_source(7));
        if let Some(b) = h1 {
            out[12] = b;
        }
        for k in 0..rest.neck.min(4) {
            let n1 = valid_source(13 + k).filter(|b| *b != IDENTITY_BONE).or_else(|| valid_source(8 + k));
            if let Some(b) = n1 {
                out[13 + k] = b;
            }
        }
    }
    // Tail (sanitize and keep rest bone when clip entry is degenerate/NaN/zero)
    if let Some((_, count)) = rest.tail {
        for k in 0..count.min(6) {
            if let Some(b) = valid_source(17 + k) {
                out[17 + k] = b;
            }
        }
    }
    // Arms (primary pair copied directly; secondary pairs inherit from primary when omitted)
    for limb in &rest.arms {
        for (slot_i, &bone_idx) in limb.bones.iter().enumerate() {
            let direct = valid_source(bone_idx).filter(|b| *b != IDENTITY_BONE);
            let src = direct.or_else(|| {
                if limb.pair > 0 {
                    let mirror_offset = if limb.left { 0 } else { 3 };
                    let primary = 23 + mirror_offset + (2 - slot_i);
                    valid_source(primary).filter(|b| *b != IDENTITY_BONE)
                } else {
                    None
                }
            });
            if let Some(b) = src {
                out[bone_idx] = if direct.is_none() && limb.pair > 0 {
                    apply_source_rotation_on_base(&out[bone_idx], &b)
                } else {
                    b
                };
            }
        }
    }
    // Legs (quadruped/hexapod rear pairs inherit alternating primary leg rotations when omitted)
    for limb in &rest.legs {
        for (slot_i, &bone_idx) in limb.bones.iter().enumerate() {
            let direct = valid_source(bone_idx).filter(|b| *b != IDENTITY_BONE);
            let src = direct.or_else(|| {
                if limb.pair > 0 {
                    let same_side = if limb.pair % 2 == 1 { !limb.left } else { limb.left };
                    let primary = 41 + if same_side { 0 } else { 3 } + (2 - slot_i);
                    valid_source(primary)
                        .filter(|b| *b != IDENTITY_BONE)
                        .or_else(|| valid_source(41 + if limb.left { 0 } else { 3 } + (2 - slot_i)))
                } else {
                    None
                }
            });
            if let Some(b) = src {
                out[bone_idx] = if direct.is_none() && limb.pair > 0 {
                    apply_source_rotation_on_base(&out[bone_idx], &b)
                } else {
                    b
                };
            }
        }
    }

    // Final guarantee for every bone including jaws and unused slots across all DNA shapes.
    let _ = dna;
    for b in &mut out {
        *b = sanitize_bone(b, IDENTITY_BONE);
    }
    out
}

fn is_usable_bone(b: &Bone) -> bool {
    if !b.iter().all(|x| x.is_finite()) {
        return false;
    }
    let cols = [
        (b[0] * b[0] + b[4] * b[4] + b[8] * b[8]).sqrt(),
        (b[1] * b[1] + b[5] * b[5] + b[9] * b[9]).sqrt(),
        (b[2] * b[2] + b[6] * b[6] + b[10] * b[10]).sqrt(),
    ];
    cols.iter().all(|s| s.is_finite() && *s >= MIN_BONE_SCALE)
}

fn sanitize_bone(b: &Bone, fallback: Bone) -> Bone {
    if !b.iter().all(|x| x.is_finite()) {
        return if is_usable_bone(&fallback) { fallback } else { IDENTITY_BONE };
    }
    let mut out = *b;
    let fallback_axes = [[1.0f32, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for c in 0..3 {
        let len = (out[c] * out[c] + out[4 + c] * out[4 + c] + out[8 + c] * out[8 + c]).sqrt();
        if !len.is_finite() || len < MIN_BONE_SCALE {
            out[c] = fallback_axes[c][0];
            out[4 + c] = fallback_axes[c][1];
            out[8 + c] = fallback_axes[c][2];
        }
    }
    out
}

fn decompose_bone(b: &Bone) -> ([f32; 4], [f32; 3], [f32; 3]) {
    let s = sanitize_bone(b, IDENTITY_BONE);
    let mut scales = [1.0f32; 3];
    let mut rot = [0.0f32; 9];
    for c in 0..3 {
        let len = (s[c] * s[c] + s[4 + c] * s[4 + c] + s[8 + c] * s[8 + c]).sqrt().max(MIN_BONE_SCALE);
        scales[c] = len;
        rot[c] = s[c] / len;
        rot[3 + c] = s[4 + c] / len;
        rot[6 + c] = s[8 + c] / len;
    }
    (quat_from_rot(&rot), scales, [s[3], s[7], s[11]])
}

fn recompose_bone(q: &[f32; 4], scales: &[f32; 3], trans: &[f32; 3]) -> Bone {
    let [w, x, y, z] = *q;
    let r = [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y - z * w),
        2.0 * (x * z + y * w),
        2.0 * (x * y + z * w),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z - x * w),
        2.0 * (x * z - y * w),
        2.0 * (y * z + x * w),
        1.0 - 2.0 * (x * x + y * y),
    ];
    [
        r[0] * scales[0],
        r[1] * scales[1],
        r[2] * scales[2],
        trans[0],
        r[3] * scales[0],
        r[4] * scales[1],
        r[5] * scales[2],
        trans[1],
        r[6] * scales[0],
        r[7] * scales[1],
        r[8] * scales[2],
        trans[2],
    ]
}

fn interpolate_bone(a: &Bone, b: &Bone, t: f32) -> Bone {
    let (qa, sa, ta) = decompose_bone(a);
    let (mut qb, sb, tb) = decompose_bone(b);
    let mut dot: f32 = qa.iter().zip(&qb).map(|(x, y)| x * y).sum();
    if dot < 0.0 {
        dot = -dot;
        qb = qb.map(|v| -v);
    }
    let (ka, kb) = if dot < 0.9995 {
        let theta = acosf(dot);
        let sin_t = sinf(theta);
        if sin_t.abs() > 1e-6 {
            (sinf((1.0 - t) * theta) / sin_t, sinf(t * theta) / sin_t)
        } else {
            (1.0 - t, t)
        }
    } else {
        (1.0 - t, t)
    };
    let mut q: [f32; 4] = std::array::from_fn(|i| qa[i] * ka + qb[i] * kb);
    let qlen = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if qlen.is_finite() && qlen > 1e-6 {
        q = q.map(|v| v / qlen);
    } else {
        q = [1.0, 0.0, 0.0, 0.0];
    }
    let scales: [f32; 3] = std::array::from_fn(|i| (sa[i] + (sb[i] - sa[i]) * t).max(MIN_BONE_SCALE));
    let trans: [f32; 3] = std::array::from_fn(|i| ta[i] + (tb[i] - ta[i]) * t);
    sanitize_bone(&recompose_bone(&q, &scales, &trans), IDENTITY_BONE)
}

fn apply_source_rotation_on_base(base: &Bone, source: &Bone) -> Bone {
    let (qb, sb, tb) = decompose_bone(base);
    let (qs, _, _) = decompose_bone(source);
    let q = mul_quat(&qs, &qb);
    sanitize_bone(&recompose_bone(&q, &sb, &tb), *base)
}

fn mul_quat(a: &[f32; 4], b: &[f32; 4]) -> [f32; 4] {
    let [aw, ax, ay, az] = *a;
    let [bw, bx, by, bz] = *b;
    let q = [
        aw * bw - ax * bx - ay * by - az * bz,
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
    ];
    let len = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if len.is_finite() && len > 1e-6 { q.map(|v| v / len) } else { [1.0, 0.0, 0.0, 0.0] }
}

fn quat_from_rot(r: &[f32; 9]) -> [f32; 4] {
    let [m00, m01, m02, m10, m11, m12, m20, m21, m22] = *r;
    let trace = m00 + m11 + m22;
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [0.25 * s, (m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s]
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).max(1e-8).sqrt() * 2.0;
        [(m21 - m12) / s, 0.25 * s, (m01 + m10) / s, (m02 + m20) / s]
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).max(1e-8).sqrt() * 2.0;
        [(m02 - m20) / s, (m01 + m10) / s, 0.25 * s, (m12 + m21) / s]
    } else {
        let s = (1.0 + m22 - m00 - m11).max(1e-8).sqrt() * 2.0;
        [(m10 - m01) / s, (m02 + m20) / s, (m12 + m21) / s, 0.25 * s]
    };
    let len = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if len.is_finite() && len > 1e-6 { q.map(|v| v / len) } else { [1.0, 0.0, 0.0, 0.0] }
}

fn rot_z_3x3(a: f32) -> [f32; 9] {
    let (c, s) = (cosf(a), sinf(a));
    [c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0]
}

fn rot_x_3x3(a: f32) -> [f32; 9] {
    let (c, s) = (cosf(a), sinf(a));
    [1.0, 0.0, 0.0, 0.0, c, -s, 0.0, s, c]
}

fn mul_rot(a: &[f32; 9], b: &[f32; 9]) -> [f32; 9] {
    std::array::from_fn(|i| {
        let r = i / 3;
        let c = i % 3;
        a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c]
    })
}

fn apply_linear_left(l: &[f32; 9], b: &Bone) -> Bone {
    let mut out = *b;
    for c in 0..3 {
        let (x, y, z) = (b[c], b[4 + c], b[8 + c]);
        out[c] = l[0] * x + l[1] * y + l[2] * z;
        out[4 + c] = l[3] * x + l[4] * y + l[5] * z;
        out[8 + c] = l[6] * x + l[7] * y + l[8] * z;
    }
    sanitize_bone(&out, *b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figure::bones::{Posed, Skeleton};
    use crate::figure::Outfit;
    use crate::preview::body::Pose;
    use crate::preview::character::{Character, Dna};
    use std::f32::consts::FRAC_PI_4;

    fn rot_z(angle: f32, tx: f32, ty: f32, tz: f32) -> Bone {
        let (c, s) = (cosf(angle), sinf(angle));
        [c, -s, 0.0, tx, s, c, 0.0, ty, 0.0, 0.0, 1.0, tz]
    }

    fn rot_x(angle: f32, tx: f32, ty: f32, tz: f32) -> Bone {
        let (c, s) = (cosf(angle), sinf(angle));
        [1.0, 0.0, 0.0, tx, 0.0, c, -s, ty, 0.0, s, c, tz]
    }

    #[allow(clippy::too_many_arguments)]
    fn encode_osma(
        magic: &[u8; 4],
        version: u16,
        flags: u16,
        fps: f32,
        frames: u16,
        looping: u8,
        joint_mode: u8,
        stride_ft: f32,
        joints: &[u8],
        names: &[&str],
        poses: &[Bone],
    ) -> Vec<u8> {
        let jc = if joint_mode == 0 { joints.len() } else { names.len() } as u16;
        let mut out = Vec::new();
        out.extend_from_slice(magic);
        out.extend_from_slice(&version.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&fps.to_le_bytes());
        out.extend_from_slice(&frames.to_le_bytes());
        out.push(looping);
        out.push(joint_mode);
        out.extend_from_slice(&stride_ft.to_le_bytes());
        out.extend_from_slice(&jc.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        if joint_mode == 0 {
            out.extend_from_slice(joints);
        } else {
            for name in names {
                let mut slot = [0u8; 32];
                let b = name.as_bytes();
                let n = b.len().min(32);
                slot[..n].copy_from_slice(&b[..n]);
                out.extend_from_slice(&slot);
            }
        }
        for pose in poses {
            for v in pose {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out
    }

    fn bone_scales(b: &Bone) -> [f32; 3] {
        [
            (b[0] * b[0] + b[4] * b[4] + b[8] * b[8]).sqrt(),
            (b[1] * b[1] + b[5] * b[5] + b[9] * b[9]).sqrt(),
            (b[2] * b[2] + b[6] * b[6] + b[10] * b[10]).sqrt(),
        ]
    }

    #[test]
    fn parses_valid_canonical_and_named_osma() {
        let bytes = encode_osma(
            b"OSMA",
            1,
            0,
            24.0,
            2,
            1,
            0,
            3.5,
            &[0, 7],
            &[],
            &[IDENTITY_BONE, rot_z(0.2, 0.0, 1.0, 2.0), rot_x(0.3, 0.0, 0.0, 0.5), rot_z(0.6, 0.0, 1.5, 2.0)],
        );
        let clip = OsmaClip::parse(&bytes).unwrap();
        assert_eq!(clip.version, 1);
        assert_eq!(clip.fps, 24.0);
        assert_eq!(clip.frames, 2);
        assert!(clip.looping);
        assert_eq!(clip.joint_mode, JointMode::Canonical);
        assert_eq!(clip.stride_ft, 3.5);
        assert_eq!(clip.joint_indices, vec![0, 7]);
        assert_eq!(clip.poses.len(), 4);

        let named_bytes = encode_osma(
            b"OSMA",
            1,
            0,
            12.0,
            1,
            0,
            1,
            0.0,
            &[],
            &["root", "head_turret"],
            &[IDENTITY_BONE, rot_z(FRAC_PI_4, 0.0, 0.0, 1.0)],
        );
        let named = OsmaClip::parse(&named_bytes).unwrap();
        assert_eq!(named.joint_mode, JointMode::Named);
        assert_eq!(named.joint_names, vec!["root", "head_turret"]);
        assert_eq!(named.bind_named_joints(&["head_turret", "root", "missing"]), vec![Some(1), Some(0), None]);
        let sampled = named.sample_named(0.5);
        assert_eq!(sampled.len(), 2);
        assert_eq!(sampled[0].0, "root");
        assert_eq!(sampled[1].0, "head_turret");
    }

    #[test]
    fn rejects_bad_magic_zero_fps_truncated_and_nan_matrix() {
        let bad_magic = encode_osma(b"OSMB", 1, 0, 24.0, 1, 1, 0, 0.0, &[0], &[], &[IDENTITY_BONE]);
        assert!(OsmaClip::parse(&bad_magic).is_err());

        let zero_fps = encode_osma(b"OSMA", 1, 0, 0.0, 1, 1, 0, 0.0, &[0], &[], &[IDENTITY_BONE]);
        assert!(OsmaClip::parse(&zero_fps).is_err());

        let mut truncated = encode_osma(b"OSMA", 1, 0, 24.0, 1, 1, 0, 0.0, &[0], &[], &[IDENTITY_BONE]);
        truncated.pop();
        assert!(OsmaClip::parse(&truncated).is_err());

        let mut nan_bone = IDENTITY_BONE;
        nan_bone[3] = f32::NAN;
        let nan_clip = encode_osma(b"OSMA", 1, 0, 24.0, 1, 1, 0, 0.0, &[0], &[], &[nan_bone]);
        assert!(OsmaClip::parse(&nan_clip).is_err());

        let zero_frames = encode_osma(b"OSMA", 1, 0, 24.0, 0, 1, 0, 0.0, &[0], &[], &[]);
        assert!(OsmaClip::parse(&zero_frames).is_err());

        let bad_version = encode_osma(b"OSMA", 2, 0, 24.0, 1, 1, 0, 0.0, &[0], &[], &[IDENTITY_BONE]);
        assert!(OsmaClip::parse(&bad_version).is_err());

        let bad_slot = encode_osma(b"OSMA", 1, 0, 24.0, 1, 1, 0, 0.0, &[61], &[], &[IDENTITY_BONE]);
        assert!(OsmaClip::parse(&bad_slot).is_err());

        let oversized = vec![0u8; MAX_OSMA_BYTES + 1];
        assert!(OsmaClip::parse(&oversized).is_err());
        assert_eq!(MAX_OSMA_BYTES, 4 * 1024 * 1024);
    }

    #[test]
    fn crossfades_clips_and_applies_head_aim_outside_seats_only() {
        let clip_a = OsmaClip::parse(&encode_osma(
            b"OSMA",
            1,
            0,
            24.0,
            1,
            1,
            0,
            0.0,
            &[7],
            &[],
            &[rot_z(0.0, 0.0, 0.0, 0.0)],
        ))
        .unwrap();
        let clip_b = OsmaClip::parse(&encode_osma(
            b"OSMA",
            1,
            0,
            24.0,
            1,
            1,
            0,
            0.0,
            &[7],
            &[],
            &[rot_z(FRAC_PI_4, 2.0, 0.0, 0.0)],
        ))
        .unwrap();
        let base = [IDENTITY_BONE; BONES];
        let mid = blend_clips(&base, &clip_a, 0.0, &clip_b, 0.0, 0.5);
        assert!((mid[7][3] - 1.0).abs() < 1e-4, "expected mid tx=1.0, got {}", mid[7][3]);
        let expected_c = cosf(FRAC_PI_4 * 0.5);
        assert!((mid[7][0] - expected_c).abs() < 1e-4, "expected cos half angle {expected_c}, got {}", mid[7][0]);

        let skel = Skeleton::of(&Character::DEFAULT_HUMAN, Outfit::Uniform);
        let rest = skel.rest();
        let pose: [Bone; BONES] = skel
            .bones(&Posed { pose: Pose::Stand, seconds: 0.0, burden: 1.0, head: 0.0, turn: 0.0 })
            .try_into()
            .unwrap();

        let head_before = transform_point(&pose[7], &rest.head);
        let neck_before = transform_point(&pose[8], &rest.foot_of_neck);

        let mut standing_yaw = pose;
        apply_head_aim(&mut standing_yaw, 0.4, 0.0, false, &rest);
        assert_ne!(standing_yaw[7], pose[7]);
        let head_after_yaw = transform_point(&standing_yaw[7], &rest.head);
        assert!(
            (0..3).all(|k| (head_after_yaw[k] - head_before[k]).abs() < 1e-4),
            "pure yaw must keep head pivot fixed: before={head_before:?}, after={head_after_yaw:?}"
        );

        let mut standing = pose;
        apply_head_aim(&mut standing, 0.4, 0.2, false, &rest);
        assert_ne!(standing[7], pose[7]);
        assert_ne!(standing[8], pose[8]);
        assert!(standing.iter().flatten().all(|x| x.is_finite()));
        let neck_after = transform_point(&standing[8], &rest.foot_of_neck);
        assert!(
            (0..3).all(|k| (neck_after[k] - neck_before[k]).abs() < 1e-4),
            "head aim must keep neck pivot fixed: before={neck_before:?}, after={neck_after:?}"
        );
        let head_after = transform_point(&standing[7], &rest.head);
        let dx = head_after[0] - head_before[0];
        let dy = head_after[1] - head_before[1];
        let dz = head_after[2] - head_before[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        // Head stays anchored near neck (~0.03 ft shift from quarter-pitch neck bend, not a 3 ft waist swing).
        assert!(dist < 0.25, "head swung too far from neck pivot: {dist} ft");

        let mut seated = pose;
        apply_head_aim(&mut seated, 0.4, 0.2, true, &rest);
        assert_eq!(seated[7], pose[7], "seated actors must not receive additive head aim");
        assert_eq!(seated[8], pose[8], "seated actors must not tilt neck");

        // Exact 0.25 / 0.75 pitch split (1.0 * pitch total on head, never 1.25 * pitch).
        let mut split = [IDENTITY_BONE; BONES];
        let p = 0.4_f32;
        apply_head_aim_about(&mut split, 0.0, p, false, rest.head, Some(rest.foot_of_neck));
        assert!((split[8][5] - cosf(p * 0.25)).abs() < 1e-5);
        assert!((split[8][6] + sinf(p * 0.25)).abs() < 1e-5);
        assert!((split[7][5] - cosf(p)).abs() < 1e-5);
        assert!((split[7][6] + sinf(p)).abs() < 1e-5);

        let mut no_neck = [IDENTITY_BONE; BONES];
        apply_head_aim_about(&mut no_neck, 0.0, p, false, rest.head, None);
        assert_eq!(no_neck[8], IDENTITY_BONE);
        assert!((no_neck[7][5] - cosf(p)).abs() < 1e-5);
        assert!((no_neck[7][6] + sinf(p)).abs() < 1e-5);
    }

    #[test]
    fn retargets_onto_non_humanoid_rigs_without_nan_or_zero_scales() {
        let mut source = [IDENTITY_BONE; BONES];
        // Primary arm/leg motion + deliberately degenerate bone to test sanitization.
        source[25] = rot_x(0.4, 0.0, 0.0, 0.0);
        source[43] = rot_x(-0.5, 0.0, 0.0, 0.0);
        source[17] = [0.0; 12];
        source[18][0] = f32::NAN;

        let rigs = [
            // Quadruped (2 leg pairs, 0 arms, tailed)
            Dna { leg_pairs: 2, arm_pairs: 0, tail_type: 1, tail_vertebrae: 2, ..Dna::DEFAULT_HUMAN },
            // Hexapod (3 leg pairs, 0 arms)
            Dna { leg_pairs: 3, arm_pairs: 0, skin_type: 5, ..Dna::DEFAULT_HUMAN },
            // Winged 2-headed tailed creature
            Dna { leg_pairs: 1, arm_pairs: 2, arm_type: 5, heads: 1, tail_type: 2, tail_vertebrae: 3, ..Dna::DEFAULT_HUMAN },
        ];
        for dna in rigs {
            let skel = Skeleton::of(&Character { dna, ..Character::DEFAULT_HUMAN }, Outfit::Uniform);
            let rest = skel.rest();
            let pose_vec = skel.bones(&Posed { pose: Pose::Stand, seconds: 0.0, burden: 1.0, head: 0.0, turn: 0.0 });
            let rest_pose: [Bone; BONES] = pose_vec.try_into().unwrap();
            let out = retarget_to_skeleton(&rest_pose, &source, &rest, &dna);
            for (idx, b) in out.iter().enumerate() {
                assert!(b.iter().all(|x| x.is_finite()), "bone {idx} has non-finite value: {b:?}");
                let scales = bone_scales(b);
                assert!(scales.iter().all(|s| *s >= MIN_BONE_SCALE), "bone {idx} has zero/tiny scale: {scales:?}");
            }
            if dna.leg_pairs >= 2 {
                // Rear leg pair receives non-identity retargeted motion derived from front leg pair.
                assert_ne!(out[49], rest_pose[49]);
            }
        }
    }
}

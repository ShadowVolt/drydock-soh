// SPDX-License-Identifier: MIT AND Apache-2.0 WITH LLVM-exception
//! `Math.asin` and `Math.acos`, correctly rounded.
//!
//! Ported from LLVM libc (Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions; see
//! https://llvm.org/LICENSE.txt and LICENSE.LLVM.txt beside this file), at llvm-project fe26c128:
//! src/__support/math/asin.h, acos.h and asin_utils.h, the paths for a target without a fused multiply-add. A fast
//! pass in double-double with Ziv's rounding test, and a 128-bit pass when it fails. |x| >= 0.5 is reduced with
//! asin(x) = pi/2 - 2 asin(sqrt((1 - x) / 2)).

use super::fp::*;

const BIAS: i32 = 1023;
const PI: DD = dd(h!("0x1.1a62633145c07p-53"), h!("0x1.921fb54442d18p1"));
const PI_OVER_TWO: DD = dd(h!("0x1.1a62633145c07p-54"), h!("0x1.921fb54442d18p0"));
const PI_OVER_TWO_F128: F128 = F128::c(false, -127, 0xc90fdaa2_2168c234_c4c6628b_80dc1cd1);
const PI_F128: F128 = F128::c(false, -126, 0xc90fdaa2_2168c234_c4c6628b_80dc1cd1);

/// The lower part of P(u) ~ asin(sqrt(u)) / sqrt(u), by u mod 1/32; sets idx and widens err.
fn asin_eval(u: DD, idx: &mut usize, err: &mut f64) -> DD {
    let k = nearest_integer(u.hi * h!("0x1.0p5"));
    *idx = k as usize;
    let c = &ASIN_COEFFS[*idx];
    let y_hi = submul(u.hi, k, h!("0x1.0p-5"));
    let y = exact_add(y_hi, u.lo);
    let y2 = y.hi * y.hi;
    *err = madd(*err, y2, h!("0x1.0p-102"));
    let c0 = quick_mult(y, dd(c[3], c[2]));
    let c1 = madd(y.hi, c[5], c[4]);
    let c2 = madd(y.hi, c[7], c[6]);
    let c3 = madd(y.hi, c[9], c[8]);
    let c4 = madd(y.hi, c[11], c[10]);
    let y4 = y2 * y2;
    let d0 = madd(y2, c2, c1);
    let d1 = madd(y2, c4, c3);
    let mut r = exact_add(c[0], c0.hi);
    let e1 = madd(y4, d1, d0);
    r.lo = madd(y2, e1, c[1] + c0.lo + r.lo);
    r
}

/// P(u) in 128 bits, by u mod 1/64.
fn asin_eval_f128(u: &F128, idx: usize) -> F128 {
    f_poly(u, &ASIN_COEFFS_F128[idx])
}

/// `Math.asin(x)`, correctly rounded.
pub fn asin(x: f64) -> f64 {
    let xu = x.to_bits();
    let x_exp = ((xu >> 52) & 0x7ff) as i32;
    let neg = xu >> 63 != 0;
    if x_exp < BIAS - 1 {
        // |x| < 2^-26: asin(x) rounds to x.
        if x_exp < BIAS - 26 {
            return x;
        }
        let mut idx = 0;
        let x_sq = exact_mult(x, x);
        let mut err = x.abs() * h!("0x1.0p-51");
        let p = asin_eval(x_sq, &mut idx, &mut err);
        let r0 = exact_mult(x, p.hi);
        let r_lo = madd(x, p.lo, r0.lo);
        let r_upper = r0.hi + (r_lo + err);
        let r_lower = r0.hi + (r_lo - err);
        if r_upper == r_lower {
            return r_upper;
        }
        let idx = nearest_integer(x_sq.hi * h!("0x1.0p6")) as usize;
        let x_f128 = F128::from_f64(x);
        let x_sq_f128 = f_mul(&x_f128, &x_f128);
        let u = f_add(x_sq_f128, F128::from_f64(idx as f64 * h!("-0x1.0p-6")));
        let p_f128 = asin_eval_f128(&u, idx);
        let r = f_mul(&x_f128, &p_f128);
        return r.to_f64();
    }
    let x_abs = x.abs();
    let x_sign = if neg { -1.0 } else { 1.0 };
    if x_exp >= BIAS {
        if x_abs == 1.0 {
            return madd(x_sign, PI_OVER_TWO.hi, x_sign * PI_OVER_TWO.lo);
        }
        // |x| > 1 or NaN.
        return f64::NAN;
    }
    let u = submul(0.5, x_abs, 0.5);
    let v_hi = u.sqrt();
    let v_hi_sq = exact_mult(v_hi, v_hi);
    let h = (u - v_hi_sq.hi) - v_hi_sq.lo;
    let vh = v_hi * 2.0;
    let vl = h / v_hi;
    let mut idx = 0;
    let mut err = vh * h!("0x1.0p-51");
    let p = asin_eval(dd(0.0, u), &mut idx, &mut err);
    let r0 = quick_mult(dd(vl, vh), p);
    let mut r = exact_add(PI_OVER_TWO.hi, -r0.hi);
    let mut r_lo = PI_OVER_TWO.lo - r0.lo + r.lo;
    r_lo *= x_sign;
    r.hi *= x_sign;
    let r_upper = r.hi + (r_lo + err);
    let r_lower = r.hi + (r_lo - err);
    if r_upper == r_lower {
        return r_upper;
    }
    let idx = nearest_integer(u * h!("0x1.0p6")) as usize;
    let vh_vl = exact_mult(v_hi, vl);
    let vl_lo = ((h - vh_vl.hi) - vh_vl.lo) / v_hi;
    let t = h * (-0.25) / u;
    let vll = madd(vl, t, vl_lo);
    let mut m_v = f_add(F128::from_f64(vh), f_add(F128::from_f64(vl), F128::from_f64(vll)));
    m_v.neg = true;
    let y_f128 = F128::from_f64(submul(u, idx as f64, h!("0x1.0p-6")));
    let p_f128 = asin_eval_f128(&y_f128, idx);
    let r0_f128 = f_mul(&m_v, &p_f128);
    let mut r_f128 = f_add(PI_OVER_TWO_F128, r0_f128);
    if neg {
        r_f128.neg = true;
    }
    r_f128.to_f64()
}

/// `Math.acos(x)`, correctly rounded.
pub fn acos(x: f64) -> f64 {
    let xu = x.to_bits();
    let x_exp = ((xu >> 52) & 0x7ff) as i32;
    let neg = xu >> 63 != 0;
    if x_exp < BIAS - 1 {
        // |x| < 2^-55: acos(x) rounds to pi/2.
        if x_exp < BIAS - 55 {
            return (x.abs() + h!("0x1.0p-160")) + PI_OVER_TWO.hi;
        }
        let mut idx = 0;
        let x_sq = exact_mult(x, x);
        let mut err = x.abs() * h!("0x1.0p-51");
        let p = asin_eval(x_sq, &mut idx, &mut err);
        let r0 = exact_mult(x, p.hi);
        let r_hi = submul(PI_OVER_TWO.hi, x, p.hi);
        let mut r_lo = ((PI_OVER_TWO.hi - r_hi) - r0.hi) - r0.lo;
        r_lo = submul(r_lo + PI_OVER_TWO.lo, x, p.lo);
        let r_upper = r_hi + (r_lo + err);
        let r_lower = r_hi + (r_lo - err);
        if r_upper == r_lower {
            return r_upper;
        }
        let idx = nearest_integer(x_sq.hi * h!("0x1.0p6")) as usize;
        let mut x_f128 = F128::from_f64(x);
        let x_sq_f128 = f_mul(&x_f128, &x_f128);
        let u = f_add(x_sq_f128, F128::from_f64(idx as f64 * h!("-0x1.0p-6")));
        let p_f128 = asin_eval_f128(&u, idx);
        x_f128.neg = !x_f128.neg;
        let r = f_add(PI_OVER_TWO_F128, f_mul(&x_f128, &p_f128));
        return r.to_f64();
    }
    let x_abs = x.abs();
    let x_sign = if neg { -1.0 } else { 1.0 };
    if x_exp >= BIAS {
        if x_abs == 1.0 {
            return if x == 1.0 { 0.0 } else { submul(PI.lo, x_sign, PI.hi) };
        }
        return f64::NAN;
    }
    let u = submul(0.5, x_abs, 0.5);
    let v_hi = u.sqrt();
    let v_hi_sq = exact_mult(v_hi, v_hi);
    let h = (u - v_hi_sq.hi) - v_hi_sq.lo;
    let vh = v_hi * 2.0;
    let vl = h / v_hi;
    let mut idx = 0;
    let mut err = vh * h!("0x1.0p-51");
    let p = asin_eval(dd(0.0, u), &mut idx, &mut err);
    let r0 = quick_mult(dd(vl, vh), p);
    let (r_hi, r_lo) = if !neg {
        (r0.hi, r0.lo)
    } else {
        let r = exact_add(PI.hi, -r0.hi);
        (r.hi, (PI.lo - r0.lo) + r.lo)
    };
    let r_upper = r_hi + (r_lo + err);
    let r_lower = r_hi + (r_lo - err);
    if r_upper == r_lower {
        return r_upper;
    }
    let idx = nearest_integer(u * h!("0x1.0p6")) as usize;
    let vh_vl = exact_mult(v_hi, vl);
    let vl_lo = ((h - vh_vl.hi) - vh_vl.lo) / v_hi;
    let t = h * (-0.25) / u;
    let vll = madd(vl, t, vl_lo);
    let mut m_v = f_add(F128::from_f64(vh), f_add(F128::from_f64(vl), F128::from_f64(vll)));
    m_v.neg = neg;
    let y_f128 = F128::from_f64(submul(u, idx as f64, h!("0x1.0p-6")));
    let p_f128 = asin_eval_f128(&y_f128, idx);
    let mut r_f128 = f_mul(&m_v, &p_f128);
    if neg {
        r_f128 = f_add(PI_F128, r_f128);
    }
    r_f128.to_f64()
}

// The tables, as LLVM prints them.
static ASIN_COEFFS: [[f64; 12]; 9] = [
    [
        1.0, 0.0, h!("0x1.5555555555555p-3"), h!("0x1.5555555555555p-57"), h!("0x1.3333333333333p-4"),
        h!("0x1.6db6db6db6db7p-5"), h!("0x1.f1c71c71c71c7p-6"), h!("0x1.6e8ba2e8ba2e9p-6"),
        h!("0x1.1c4ec4ec4ec4fp-6"), h!("0x1.c99999999999ap-7"), h!("0x1.7a87878787878p-7"),
        h!("0x1.3fde50d79435ep-7"),
    ],
    [
        h!("0x1.015a397cf0f1cp0"), h!("-0x1.eebd6ccfe3ee3p-55"), h!("0x1.5f3581be7b08bp-3"),
        h!("-0x1.5df80d0e7237dp-57"), h!("0x1.4519ddf1ae53p-4"), h!("0x1.8eb4b6eeb1696p-5"),
        h!("0x1.17bc85420fec8p-5"), h!("0x1.a8e39b5dcad81p-6"), h!("0x1.53f8df127539bp-6"),
        h!("0x1.1a485a0b0130ap-6"), h!("0x1.e20e6e493002p-7"), h!("0x1.a466a7030f4c9p-7"),
    ],
    [
        h!("0x1.02be9ce0b87cdp0"), h!("0x1.e5d09da2e0f04p-56"), h!("0x1.69ab5325bc359p-3"),
        h!("-0x1.92f480cfede2dp-57"), h!("0x1.58a4c3097aab1p-4"), h!("0x1.b3db36068dd8p-5"),
        h!("0x1.3b9482184625p-5"), h!("0x1.eedc823765d21p-6"), h!("0x1.98e35d756be6bp-6"), h!("0x1.5ea4f1b32731ap-6"),
        h!("0x1.355115764148ep-6"), h!("0x1.16a5853847c91p-6"),
    ],
    [
        h!("0x1.042dc6a65ffbfp0"), h!("-0x1.c7ea28dce95d1p-55"), h!("0x1.74c4bd7412f9dp-3"),
        h!("0x1.447024c0a3c87p-58"), h!("0x1.6e09c6d2b72b9p-4"), h!("0x1.ddd9dcdae5315p-5"),
        h!("0x1.656f1f64058b8p-5"), h!("0x1.21a42e4437101p-5"), h!("0x1.eed0350b7edb2p-6"),
        h!("0x1.b6bc877e58c52p-6"), h!("0x1.903a0872eb2a4p-6"), h!("0x1.74da839ddd6d8p-6"),
    ],
    [
        h!("0x1.05a8621feb16bp0"), h!("-0x1.e5b33b1407c5fp-56"), h!("0x1.809186c2e57ddp-3"),
        h!("-0x1.3dcb4d6069407p-60"), h!("0x1.8587d99442dc5p-4"), h!("0x1.06c23d1e75be3p-4"),
        h!("0x1.969024051c67dp-5"), h!("0x1.54e4f934aacfdp-5"), h!("0x1.2d60a732dbc9cp-5"),
        h!("0x1.149f0c046eac7p-5"), h!("0x1.053a56dba1fbap-5"), h!("0x1.f7face3343992p-6"),
    ],
    [
        h!("0x1.072f2b6f1e601p0"), h!("-0x1.2dcbb0541997p-54"), h!("0x1.8d2397127aebap-3"),
        h!("0x1.ead0c497955fbp-57"), h!("0x1.9f68df88da518p-4"), h!("0x1.21ee26a5900d7p-4"),
        h!("0x1.d08e7081b53a9p-5"), h!("0x1.938dd661713f7p-5"), h!("0x1.71b9f299b72e6p-5"),
        h!("0x1.5fbc7d2450527p-5"), h!("0x1.58573247ec325p-5"), h!("0x1.585a174a6a4cep-5"),
    ],
    [
        h!("0x1.08c2f1d638e4cp0"), h!("0x1.b47c159534a3dp-56"), h!("0x1.9a8f592078624p-3"),
        h!("-0x1.ea339145b65cdp-57"), h!("0x1.bc04165b57aabp-4"), h!("0x1.410df5f58441dp-4"),
        h!("0x1.0ab6bdf5f8f7p-4"), h!("0x1.e0b92eea1fce1p-5"), h!("0x1.c9094e443a971p-5"), h!("0x1.c34651d64bc74p-5"),
        h!("0x1.caa008d1af08p-5"), h!("0x1.dc165bc0c4fc5p-5"),
    ],
    [
        h!("0x1.0a649a73e61f2p0"), h!("0x1.74ac0d817e9c7p-55"), h!("0x1.a8ec30dc9389p-3"),
        h!("-0x1.8ab1c0eef300cp-59"), h!("0x1.dbc11ea95061bp-4"), h!("0x1.64e371d661328p-4"),
        h!("0x1.33e0023b3d895p-4"), h!("0x1.2042269c243cep-4"), h!("0x1.1cce74bda223p-4"), h!("0x1.244d425572ce9p-4"),
        h!("0x1.34d475c7f1e3ep-4"), h!("0x1.4d4e653082ad3p-4"),
    ],
    [
        h!("0x1.0c152382d7366p0"), h!("-0x1.ee6913347c2a6p-54"), h!("0x1.b8550d62bfb6dp-3"),
        h!("-0x1.d10aec3f116d5p-57"), h!("0x1.ff1bde0fa3cap-4"), h!("0x1.8e5f3ab69f6a4p-4"),
        h!("0x1.656be8b6527cep-4"), h!("0x1.5c39755dc041ap-4"), h!("0x1.661e6ebd40599p-4"),
        h!("0x1.7ea3dddee2a4fp-4"), h!("0x1.a4f439abb4869p-4"), h!("0x1.d9181c0fda658p-4"),
    ],
];
static ASIN_COEFFS_F128: [[F128; 16]; 17] = [
    [
        F128::c(false, -127, 0x80000000_00000000_00000000_00000000),
        F128::c(false, -130, 0xaaaaaaaa_aaaaaaaa_aaaaaaaa_aaaaaaab),
        F128::c(false, -131, 0x99999999_99999999_99999999_9999999a),
        F128::c(false, -132, 0xb6db6db6_db6db6db_6db6db6d_b6db6db7),
        F128::c(false, -133, 0xf8e38e38_e38e38e3_8e38e38e_38e38e39),
        F128::c(false, -133, 0xb745d174_5d1745d1_745d1745_d1745d17),
        F128::c(false, -133, 0x8e276276_27627627_62762762_76276276),
        F128::c(false, -134, 0xe4cccccc_cccccccc_cccccccc_cccccccd),
        F128::c(false, -134, 0xbd43c3c3_c3c3c3c3_c3c3c3c3_c3c3c3c4),
        F128::c(false, -134, 0x9fef286b_ca1af286_bca1af28_6bca1af3),
        F128::c(false, -134, 0x89779e79_e79e79e7_9e79e79e_79e79e7a),
        F128::c(false, -135, 0xef9de9bd_37a6f4de_9bd37a6f_4de9bd38),
        F128::c(false, -135, 0xd3431eb8_51eb851e_b851eb85_1eb851ec),
        F128::c(false, -135, 0xbc16ed09_7b425ed0_97b425ed_097b425f),
        F128::c(false, -135, 0xa8dd1846_9ee58469_ee58469e_e58469ee),
        F128::c(false, -135, 0x98b41def_7bdef7bd_ef7bdef7_bdef7bdf),
    ],
    [
        F128::c(false, -127, 0x8055f060_94f0f05f_3ac3b927_50a701d9),
        F128::c(false, -130, 0xad19c2ea_e3dd2429_8d04f71d_b965ee1b),
        F128::c(false, -131, 0x9dfa882b_7b31af17_f9f19d33_0c45d24b),
        F128::c(false, -132, 0xbedd3b58_c9e605ef_1404e1f0_4ba57940),
        F128::c(false, -132, 0x83df2581_cb4fea82_b406f201_2fde6d5c),
        F128::c(false, -133, 0xc534fe61_9b82dd16_ed5d8a43_f7710526),
        F128::c(false, -133, 0x9b56fa62_88295ddf_ce8425fe_a04d733e),
        F128::c(false, -134, 0xfdeddb19_4a030da7_27158080_d24caf46),
        F128::c(false, -134, 0xd55827db_ff416ea8_042c4d8c_07cddeeb),
        F128::c(false, -134, 0xb71d73a9_f2ba0688_5eaeeae9_413a0f5f),
        F128::c(false, -134, 0x9fde87e2_ace91274_38f82666_d619c1ba),
        F128::c(false, -134, 0x8d876557_5e4626a1_1b621336_93587847),
        F128::c(false, -135, 0xfd801840_c8710595_6880fe13_a9657f8f),
        F128::c(false, -135, 0xe54245a9_4c8c2ebb_30488494_64b0e34d),
        F128::c(false, -135, 0xd11eb46f_4095a661_8890d123_15c96482),
        F128::c(false, -135, 0xc01a4201_467fbc0b_960618d5_ec2adaa8),
    ],
    [
        F128::c(false, -127, 0x80ad1cbe_7878de11_4293301c_11ce9d49),
        F128::c(false, -130, 0xaf9ac0df_3d845544_0fe5e31b_9051d03e),
        F128::c(false, -131, 0xa28ceef8_d7297e05_f94773ad_f4a695c6),
        F128::c(false, -132, 0xc75a5b77_58b4b11d_396c68ad_6733022b),
        F128::c(false, -132, 0x8bde42a1_084a6674_50c5bceb_005d4b62),
        F128::c(false, -133, 0xd471cdae_e2f35a96_bd4bc513_e0ccdf2c),
        F128::c(false, -133, 0xa9fc6fd5_d204a4e3_e609940c_6b991b67),
        F128::c(false, -133, 0x8d242d97_ba12b492_e25c7e7c_0c3fcf60),
        F128::c(false, -134, 0xf0f1ba74_b149afc3_2f0bbab5_a20c6199),
        F128::c(false, -134, 0xd21b42fb_d8e9098d_19612692_9a043332),
        F128::c(false, -134, 0xba5e5492_7896a3e7_193a74d5_78631587),
        F128::c(false, -134, 0xa7a17ae7_fc707f45_910e7a5d_c95251f4),
        F128::c(false, -134, 0x98889a6a_b0370464_50c950d3_61d79ed7),
        F128::c(false, -134, 0x8c29330e_4318fd29_25c5b528_84e39e7c),
        F128::c(false, -134, 0x81e7bf48_b25bc7c0_b9204a4f_d4f5fa8b),
        F128::c(false, -135, 0xf2801b09_11bf0768_773996dd_5224d852),
    ],
    [
        F128::c(false, -127, 0x81058e3e_f82ba622_ab81cd63_e1a91d57),
        F128::c(false, -130, 0xb22e7055_c80dd354_8a2f2e8e_860d3f33),
        F128::c(false, -131, 0xa753ce1a_7e3d1f57_247b37e6_03f93624),
        F128::c(false, -132, 0xd05c5604_8eca8d18_dcdd76b7_f4b1f185),
        F128::c(false, -132, 0x947cdd5e_f1d64df0_84f78df1_e2ecb854),
        F128::c(false, -133, 0xe5218370_2ebbf6e8_3727a755_57843b93),
        F128::c(false, -133, 0xba482553_383b92eb_186f78f1_8c35d6af),
        F128::c(false, -133, 0x9d2b034a_7266c6a1_54b78a98_1a547429),
        F128::c(false, -133, 0x8852f723_feea6046_e125f5a9_64e168e6),
        F128::c(false, -134, 0xf19c9891_6c896c99_732052fe_5c54e992),
        F128::c(false, -134, 0xd9cc81a5_c5ddf0f0_d651011e_a8ecd936),
        F128::c(false, -134, 0xc7173169_dcb6095f_a6160847_b595aaff),
        F128::c(false, -134, 0xb81cd3f6_4a422ebe_07aeb734_e4dcf3a1),
        F128::c(false, -134, 0xabf01b1c_d15932aa_698d4382_512318a9),
        F128::c(false, -134, 0xa1f1cf1b_d889a1ac_7120ca2f_bbbc1745),
        F128::c(false, -134, 0x99a1b838_e38fbf11_429a4350_76b7d191),
    ],
    [
        F128::c(false, -127, 0x815f4e70_5c3e68f2_e84ed170_78211dfd),
        F128::c(false, -130, 0xb4d5a992_de1ac4da_16fe6024_3a6cc371),
        F128::c(false, -131, 0xac526184_bd558c65_66642dce_edc4b04a),
        F128::c(false, -132, 0xd9ed9b03_46ec0bab_429ea221_4774bbc1),
        F128::c(false, -132, 0x9dca410c_1efaeb74_87956685_dd5fe848),
        F128::c(false, -133, 0xf76e411b_a926fc02_7f942265_9c39a882),
        F128::c(false, -133, 0xcc71b004_eeb60c0f_1d387f76_44b46bf8),
        F128::c(false, -133, 0xaf527a40_6f1084fb_5019904e_d12d384d),
        F128::c(false, -133, 0x9a9304b0_d8a9de19_e1803691_269be22c),
        F128::c(false, -133, 0x8b3d37c0_dbde09ef_342ddf4f_e80dd3fb),
        F128::c(false, -134, 0xff2e9111_3a961c78_92297bab_cc257804),
        F128::c(false, -134, 0xed1fb643_f2ca31c1_b0a1553a_e077285a),
        F128::c(false, -134, 0xdeeb0f5e_81ad5e30_78d79ae3_83be1c18),
        F128::c(false, -134, 0xd3a13ba6_8ce9abfc_a66eb1fd_c0c760fd),
        F128::c(false, -134, 0xcaa8c381_d44bb44f_0ab25126_9a5fae10),
        F128::c(false, -134, 0xc36fb2c4_244401cf_10dd8a39_78ccbf7f),
    ],
    [
        F128::c(false, -127, 0x81ba6750_6064f4dd_08015b7c_713688f0),
        F128::c(false, -130, 0xb791524b_d975fdd1_584037b7_103b42ca),
        F128::c(false, -131, 0xb18c26c5_3ced9856_db5bc672_cc95a64f),
        F128::c(false, -132, 0xe4199ce5_d25be89b_4a0ad208_da77022d),
        F128::c(false, -132, 0xa7d77999_0f80e3e9_7e97e9d1_0e337550),
        F128::c(false, -132, 0x85c3e039_8959c95b_e6e1e87f_7e6636b1),
        F128::c(false, -133, 0xe0b90ecd_95f7e6eb_a675bae0_628bd214),
        F128::c(false, -133, 0xc3edb6b4_ed0a684c_c7a3ee4d_f1dcd3f9),
        F128::c(false, -133, 0xafa274d2_e66e1f61_9e8ab3c7_7221214e),
        F128::c(false, -133, 0xa0dd903d_e110b71a_8a1fc9df_cc080308),
        F128::c(false, -133, 0x95e2f38c_60441961_72b90625_e3a37573),
        F128::c(false, -133, 0x8d9fe38f_2c705139_029f857c_9f628b2b),
        F128::c(false, -133, 0x8762410a_4967a974_6b609e83_7c025a39),
        F128::c(false, -133, 0x82b220be_d9ec0e5a_9ce9af7c_c65c94b9),
        F128::c(false, -134, 0xfe866073_2312c056_4265d82a_3afea10c),
        F128::c(false, -134, 0xf99b667c_5f8ef6a6_11fafa4d_5c76ebb3),
    ],
    [
        F128::c(false, -127, 0x8216e353_2ffdf638_15d72316_a2f327f2),
        F128::c(false, -130, 0xba625eba_097ce944_7024c0a3_c873729b),
        F128::c(false, -131, 0xb704e369_5b95ce44_cde30106_90e92cc3),
        F128::c(false, -132, 0xeeecee6d_7298b8a3_075da5d7_456bdcde),
        F128::c(false, -132, 0xb2b78fb1_fcfdc273_1d1ac11c_e29c16f1),
        F128::c(false, -132, 0x90d21722_148fdaf5_0d566a01_0bb8784b),
        F128::c(false, -133, 0xf7681c54_9771ebb6_17686858_eb5e1caf),
        F128::c(false, -133, 0xdb5e45c0_52ec0c1c_ff28765e_d4c44bfb),
        F128::c(false, -133, 0xc7ff0dd7_a34ee29b_7cb689af_fe887bf5),
        F128::c(false, -133, 0xba4e6f37_a98a3e3f_f1175427_20f45c82),
        F128::c(false, -133, 0xb08f6e11_688e4174_b3d48abe_c0a6d5cd),
        F128::c(false, -133, 0xa9af6a33_14aabe45_26da1218_05bbb52e),
        F128::c(false, -133, 0xa4fd22fa_1b4f0d7f_1456af96_cbd0cde6),
        F128::c(false, -133, 0xa20229b4_7e9c2e39_22c49987_66a05c5a),
        F128::c(false, -133, 0xa0775ca8_4409c735_351d01f1_34467927),
        F128::c(false, -133, 0xa010d2d9_08428a53_53603f20_66c8b8ba),
    ],
    [
        F128::c(false, -127, 0x8274cd6a_f25e642d_0b1a02fb_03f53f3e),
        F128::c(false, -130, 0xbd49d2c8_b9005b2a_ee795b17_92181a48),
        F128::c(false, -131, 0xbcc0ac23_98e00fd7_c40811f5_486aca6a),
        F128::c(false, -132, 0xfa756493_b381b917_6cdea268_e44dd2fd),
        F128::c(false, -132, 0xbe7fce1e_462b43c6_0537d6f7_138c87ac),
        F128::c(false, -132, 0x9d00958b_edc83095_b4cc907c_a92c30f1),
        F128::c(false, -132, 0x886a2440_ed93d825_333c19c2_6de36d73),
        F128::c(false, -133, 0xf616ebc0_4f576462_d9312544_e8fbe0fd),
        F128::c(false, -133, 0xe43f4c9d_ebb5d685_00903a00_7bd6ad39),
        F128::c(false, -133, 0xd8516eab_32337672_569b4e19_a44e795c),
        F128::c(false, -133, 0xd091fa04_954666ee_cc4da283_82e977c0),
        F128::c(false, -133, 0xcbf13442_c4c0f859_0449c2c4_2fc046fe),
        F128::c(false, -133, 0xc9c1d1b4_dea4c76c_d101e562_dc3af77f),
        F128::c(false, -133, 0xc9924d2a_b8ec37d9_80af1780_0fb63e4e),
        F128::c(false, -133, 0xcb24b252_1ff37e4a_41f35260_2b9ace95),
        F128::c(false, -133, 0xce2d87ac_194a6304_1658ed0e_4cdb8161),
    ],
    [
        F128::c(false, -127, 0x82d4310f_f58b570d_266275fc_1d085c87),
        F128::c(false, -130, 0xc048c361_72bee7b0_8d2ca7e5_afe4f335),
        F128::c(false, -131, 0xc2c3ecca_216e290e_b99c5c53_5d48595a),
        F128::c(false, -131, 0x83611e8f_3adf2217_be3c342a_dfb1c562),
        F128::c(false, -132, 0xcb481202_8b0ba9aa_e586f73d_faea68e4),
        F128::c(false, -132, 0xaa727c9a_4caba65d_c8dc13ef_8bed52e4),
        F128::c(false, -132, 0x96b05462_efac126e_db6871d0_0be1eff9),
        F128::c(false, -132, 0x8a4f8752_9b3c9232_63eb1596_a2c83eb4),
        F128::c(false, -132, 0x828be6f4_1b14e6e6_8efc1012_2afe425a),
        F128::c(false, -133, 0xfbd2f055_9d699ea9_b572008e_1fb08088),
        F128::c(false, -133, 0xf71b3c70_dc4610e6_bc1e581c_817b88bd),
        F128::c(false, -133, 0xf5e8ebf6_3b0aef3f_97ba4c8f_e49b6f0a),
        F128::c(false, -133, 0xf7986238_1eb8bd7a_73577ed0_c05e4abf),
        F128::c(false, -133, 0xfbc3832a_a903cd65_a46ee523_f342c621),
        F128::c(false, -132, 0x811ea5f3_7409245e_1777fdd1_59b29f80),
        F128::c(false, -132, 0x85619588_b83c90ef_67740d6a_d2f372a8),
    ],
    [
        F128::c(false, -127, 0x83351a49_8764656f_e1774024_a5e751a6),
        F128::c(false, -130, 0xc36057da_23d39c2b_336474e0_3a893914),
        F128::c(false, -131, 0xc913714c_a46cc0bf_3bdd68ba_53a309d4),
        F128::c(false, -131, 0x89f2254d_f1469d60_e1324bac_95db6742),
        F128::c(false, -132, 0xd92b27f6_38df6911_5842365c_c120cc63),
        F128::c(false, -132, 0xb94ff079_7848d391_486efffa_a6fbc37f),
        F128::c(false, -132, 0xa6c03919_862e8437_70f86a73_43da3a6e),
        F128::c(false, -132, 0x9bcb70c9_a378e97f_a59f25f3_ba202e33),
        F128::c(false, -132, 0x95b103b0_62aa9f64_ee2d6146_76020bc5),
        F128::c(false, -132, 0x92fa4a1c_7d7fd161_8f25aa4e_f65ca52f),
        F128::c(false, -132, 0x92d387a2_c5dd771d_4015ca29_e3eda1d9),
        F128::c(false, -132, 0x94c13c5c_997615c3_8a2f63c8_c314226f),
        F128::c(false, -132, 0x987b8c8f_5e9e7a5f_e8497909_d60d1194),
        F128::c(false, -132, 0x9ddb0978_da99e6ad_83d5eca2_9d079ef7),
        F128::c(false, -132, 0xa4d9aeee_4b512ed4_5ec95cd1_37ce3f22),
        F128::c(false, -132, 0xad602af3_1e14d681_8a267da2_57c030de),
    ],
    [
        F128::c(false, -127, 0x839795b7_8f3005a4_689f57cc_d201f7dc),
        F128::c(false, -130, 0xc691cb89_3d75d3d5_a1892f2a_bf54ec45),
        F128::c(false, -131, 0xcfb46fc4_6d28c32c_9ae5ad3d_a7749dc8),
        F128::c(false, -131, 0x90f71352_c806c830_20edb8b2_7594386b),
        F128::c(false, -132, 0xe8473840_d511dc77_d63def5d_7f4de9c0),
        F128::c(false, -132, 0xc9c6eb30_aaf2b63d_ec20f671_8689534a),
        F128::c(false, -132, 0xb8dcfa84_eb6cab93_3023ddcc_b8f68a2f),
        F128::c(false, -132, 0xafde4094_c1a14390_9609a3ea_847225a9),
        F128::c(false, -132, 0xac1254e7_5852a836_b2aca5e5_0cfc484f),
        F128::c(false, -132, 0xac0d3ffa_d6171016_b1a12557_858663c1),
        F128::c(false, -132, 0xaf0877f9_0ca5c52f_fc54b5af_b5cbc350),
        F128::c(false, -132, 0xb498574f_af349a2b_f391ff83_b3570919),
        F128::c(false, -132, 0xbc87c7bb_34182440_280647cd_976affb0),
        F128::c(false, -132, 0xc6c5688f_58a42593_4569de36_0855c393),
        F128::c(false, -132, 0xd368b088_5bb9496a_dd7c92df_8798aaf7),
        F128::c(false, -132, 0xe272168a_c8dbe668_381542bf_fc24c266),
    ],
    [
        F128::c(false, -127, 0x83fbb09c_fbb0ebf4_208c9037_70373f79),
        F128::c(false, -130, 0xc9de6f84_8e652b0b_3b2a2bb9_f7ce3de8),
        F128::c(false, -131, 0xd6ac93c7_6e215233_f184fdcc_e5872970),
        F128::c(false, -131, 0x987a35b9_87c02522_1927dee9_70fc6b18),
        F128::c(false, -132, 0xf8be450d_266409a9_2e534ffd_905f4424),
        F128::c(false, -132, 0xdc0c36d7_34415e3b_c5121c4d_4e28c17d),
        F128::c(false, -132, 0xcd551b98_81d982a8_1399d9ba_ddf55821),
        F128::c(false, -132, 0xc6f91e3f_428d6be3_646f3147_20445145),
        F128::c(false, -132, 0xc64f100c_85e1e8f1_6f501d1e_2155f872),
        F128::c(false, -132, 0xc9fe25ae_295f1f24_5924cf9a_036a31f2),
        F128::c(false, -132, 0xd157410e_fcc10fbb_fceb318a_b4990bd7),
        F128::c(false, -132, 0xdc0aeb56_ca679f92_3b3c44d8_99b1add7),
        F128::c(false, -132, 0xea05b383_bc339550_e5c5c34b_bfa416a1),
        F128::c(false, -132, 0xfb5e3897_5a5c8f62_280a90dc_9ebe9107),
        F128::c(false, -131, 0x88301d81_b38f225d_2226ab7e_df342d90),
        F128::c(false, -131, 0x949e3465_e4a8aef7_46311182_5fc3fde8),
    ],
    [
        F128::c(false, -127, 0x846178eb_1c7260da_3e0aca9a_51e68d84),
        F128::c(false, -130, 0xcd47ac90_3c311c2b_98dd7493_4656d210),
        F128::c(false, -131, 0xde020b2d_abd5628c_b88634e5_73f312fc),
        F128::c(false, -131, 0xa086fafa_c220fb73_9939cae3_2d69683f),
        F128::c(false, -131, 0x855b5efa_f6963d73_e4664cb1_d43f03a9),
        F128::c(false, -132, 0xf05c9774_fe0de25c_ccf1c1df_d2ed9941),
        F128::c(false, -132, 0xe484a941_19639229_f06ae955_f8edc7d1),
        F128::c(false, -132, 0xe1a32bb2_52ca122c_bf2f0904_cfc476cb),
        F128::c(false, -132, 0xe528e091_7bb8a01a_9218ce3e_1e85af60),
        F128::c(false, -132, 0xeddd556a_faa2d46f_e91c61fa_adf12aec),
        F128::c(false, -132, 0xfb390fa3_15e9d55f_5683c0c4_c7719f81),
        F128::c(false, -131, 0x868e5fa4_15597c8f_7c42a262_8f2d6332),
        F128::c(false, -131, 0x91d79767_a3d037f9_cd84ead5_c0714310),
        F128::c(false, -131, 0x9fa6a035_915bc052_377a8abb_faf4e3c6),
        F128::c(false, -131, 0xb04edefd_6ac2a93e_ec33e6f6_3d53e7c2),
        F128::c(false, -131, 0xc416980d_dc5c186b_7bdcded6_97ea5844),
    ],
    [
        F128::c(false, -127, 0x84c8fd4d_ffdf9fc6_bdd7ebca_88183d7b),
        F128::c(false, -130, 0xd0cf0544_11dbf845_cb6eeae5_bc980e2f),
        F128::c(false, -131, 0xe5bb9480_7ce0eaca_74300a46_8398e944),
        F128::c(false, -131, 0xa92a18f8_d611860b_5f2ef8c6_8e8ca002),
        F128::c(false, -131, 0x8f2e1684_17eb4e6c_1ec44b9b_e4b1c3e5),
        F128::c(false, -131, 0x837f1764_0ee8f416_8694b4a1_c647af0c),
        F128::c(false, -132, 0xfed7e2a9_05a5190e_b7d70a61_a24ad801),
        F128::c(false, -131, 0x803f29ff_dc6fd2bc_3c3c4b50_a9dc860c),
        F128::c(false, -131, 0x84c61e09_b8aa35e4_96239f9c_b1d00b3c),
        F128::c(false, -131, 0x8c7ed311_f77980d6_842ddf90_6a68a0bc),
        F128::c(false, -131, 0x9746077b_d397c2d1_038a4744_a76f5fb5),
        F128::c(false, -131, 0xa5341277_c4185ace_54f26328_322158e8),
        F128::c(false, -131, 0xb68d78f5_0972f6de_9189aa23_d3ecefc2),
        F128::c(false, -131, 0xcbbcefc2_15bade4e_f1d36947_c8b6e460),
        F128::c(false, -131, 0xe564a459_c851390d_d45a4748_f29f182b),
        F128::c(false, -130, 0x820ea28b_c89662c3_2a64ccdc_efb2b259),
    ],
    [
        F128::c(false, -127, 0x85324d39_f30f9174_ac0d817e_9c744b0b),
        F128::c(false, -130, 0xd476186e_49c47f3a_a71f8886_7f9f21c4),
        F128::c(false, -131, 0xede08f54_a830e87b_07881700_65e57b6c),
        F128::c(false, -131, 0xb271b8eb_309963ee_89187c73_0b92f7d5),
        F128::c(false, -131, 0x99f0011d_95d3a6dd_282bd00a_db808151),
        F128::c(false, -131, 0x9021134e_02b479e7_3aabf9bb_b7ab6cf3),
        F128::c(false, -131, 0x8e673bf2_f11db54a_909c4c72_6389499f),
        F128::c(false, -131, 0x9226a371_88dd55f7_bfe21777_4a42a7ae),
        F128::c(false, -131, 0x9a4d78fc_9df79d9a_44609c02_a625808a),
        F128::c(false, -131, 0xa68335fb_41d2d91c_e7bbd2a3_31a1d17b),
        F128::c(false, -131, 0xb6d89c39_28d0cb26_809d4df6_e55cba1a),
        F128::c(false, -131, 0xcba71468_9177fc2d_7f23df2f_37226488),
        F128::c(false, -131, 0xe5846de8_44833ae9_34416c87_0315eb9e),
        F128::c(false, -130, 0x82a07032_64e6226b_200d94a1_66fc7951),
        F128::c(false, -130, 0x9602695c_b6fa8886_68ca0cba_b59ea683),
        F128::c(false, -130, 0xad7d185a_ab3d14dd_d908a7b1_c57352bb),
    ],
    [
        F128::c(false, -127, 0x859d78fa_4405d8fa_287dbc69_95d0975e),
        F128::c(false, -130, 0xd83ea3bc_131d6baa_67c51d88_4c4dae01),
        F128::c(false, -131, 0xf6790edb_df07342b_aad85870_167af128),
        F128::c(false, -131, 0xbc6daa33_12be0f85_bc7fa753_52b10a83),
        F128::c(false, -131, 0xa5bd41bc_9c986b13_1af2542e_92aacb59),
        F128::c(false, -131, 0x9e4358bc_24e04364_b4539b76_e444b790),
        F128::c(false, -131, 0x9f7fc21b_dca1f2b5_f3f6d44b_c5a37626),
        F128::c(false, -131, 0xa6fd793c_0b9c44c1_30a518cc_66b5e511),
        F128::c(false, -131, 0xb3dccfac_cd1592b3_bcd6b7c0_9749993d),
        F128::c(false, -131, 0xc6056c3a_4a5f329a_48f1429d_27f930fc),
        F128::c(false, -131, 0xddd9e529_858a4502_6e7f3d1c_1e7dcb89),
        F128::c(false, -131, 0xfc1bccee_dc8d2567_1721c468_6f7f53ec),
        F128::c(false, -130, 0x90f2bb21_5cdbe7e2_f9ef8e12_059cc66a),
        F128::c(false, -130, 0xa857d5df_5b4da940_15ce4e95_7201fc79),
        F128::c(false, -130, 0xc54119c0_10c02bf4_d87ece17_1ef85c5f),
        F128::c(false, -130, 0xe8c50ebc_880356de_2c1f4c42_9ee9748f),
    ],
    [
        F128::c(false, -127, 0x860a91c1_6b9b2c23_2dd99707_ab3d688b),
        F128::c(false, -130, 0xdc2a86b1_5fdb645d_ea2781dd_25555f49),
        F128::c(false, -131, 0xff8def07_d1e514d7_b2e8ebb6_5c3afe5e),
        F128::c(false, -131, 0xc72f9d5b_4fb559e3_20db92e3_a5ae3f73),
        F128::c(false, -131, 0xb2b5f45b_1d26f4dd_0b210309_fb68914f),
        F128::c(false, -131, 0xae1cbaae_c7b55465_4da858f5_47e62a37),
        F128::c(false, -131, 0xb30f3998_10202a0d_a52ec085_a7d63289),
        F128::c(false, -131, 0xbf51f27f_b7aff89d_dc24e2aa_208d2054),
        F128::c(false, -131, 0xd250735e_87d0b527_6f99bcc9_bd6fc717),
        F128::c(false, -131, 0xec543ec2_bddb2efb_36d9ce81_a7c84336),
        F128::c(false, -130, 0x871f73e3_298ef45c_eed83998_2bc731b9),
        F128::c(false, -130, 0x9cbb5447_af8574f1_21fa4cda_93d82b7e),
        F128::c(false, -130, 0xb7f5a6c0_430a347f_11b22cde_91de0885),
        F128::c(false, -130, 0xda153cc4_14abdb96_840df7c2_3299fec0),
        F128::c(false, -129, 0x826c129b_3e4a2612_b2cd11f1_4d2ba60c),
        F128::c(false, -129, 0x9d19c289_fc0e8aa4_f351418b_b760ce90),
    ],
];

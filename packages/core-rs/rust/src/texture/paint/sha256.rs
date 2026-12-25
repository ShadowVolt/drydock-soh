// SPDX-License-Identifier: MIT
//! SHA-256 (FIPS 180-4) over bytes (texture/paint/sha256.ts), for the marks a paint stack keeps (stamp.rs): they are saved in
//! the companion and compared years later, by other builds, so they use a published hash.

use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The round constants: the first 32 bits of the fractional parts of the cube roots of the first 64 primes (§4.2.2).
#[rustfmt::skip]
const K: [u32; 64] = [
    0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4, 0xab1c_5ed5,
    0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe, 0x9bdc_06a7, 0xc19b_f174,
    0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f, 0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da,
    0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7, 0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967,
    0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc, 0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85,
    0xa2bf_e8a1, 0xa81a_664b, 0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070,
    0x19a4_c116, 0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
    0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7, 0xc671_78f2,
];

/// A SHA-256 under way: a copy of it goes on from what it has taken, so a long beginning that many messages share is hashed
/// once.
#[derive(Clone)]
pub struct Sha256 {
    h: [u32; 8],
    /// The bytes past the last whole block: `len % 64` of them.
    rest: [u8; 64],
    len: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Sha256 { h: [0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a, 0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19], rest: [0; 64], len: 0 }
    }
}

impl Sha256 {
    pub fn add(&mut self, mut bytes: &[u8]) {
        let had = (self.len % 64) as usize;
        self.len += bytes.len() as u64;
        if had > 0 {
            let (now, later) = bytes.split_at(bytes.len().min(64 - had));
            self.rest[had..had + now.len()].copy_from_slice(now);
            if had + now.len() < 64 {
                return;
            }
            block(&mut self.h, &self.rest);
            bytes = later;
        }
        let (blocks, rest) = bytes.as_chunks::<64>();
        blocks.iter().for_each(|b| block(&mut self.h, b));
        self.rest[..rest.len()].copy_from_slice(rest);
    }

    /// Text, its UTF-16 units as two bytes each, high byte first.
    pub fn add_text(&mut self, s: &str) {
        let (mut buf, mut n) = ([0u8; 256], 0);
        for u in s.encode_utf16() {
            buf[n..n + 2].copy_from_slice(&u.to_be_bytes());
            n += 2;
            if n == buf.len() {
                self.add(&buf);
                n = 0;
            }
        }
        self.add(&buf[..n]);
    }

    pub fn digest(mut self) -> [u8; 32] {
        // The message's end: what is left past its last whole block, a 1 bit, zeros, and its length in bits (§5.1.1).
        let had = (self.len % 64) as usize;
        let mut tail = [0u8; 128];
        tail[..had].copy_from_slice(&self.rest[..had]);
        tail[had] = 0x80;
        let end = if had < 56 { 64 } else { 128 };
        tail[end - 8..end].copy_from_slice(&(self.len * 8).to_be_bytes());
        tail[..end].as_chunks::<64>().0.iter().for_each(|b| block(&mut self.h, b));
        let mut out = [0; 32];
        out.as_chunks_mut::<4>().0.iter_mut().zip(self.h).for_each(|(o, x)| *o = x.to_be_bytes());
        out
    }
}

/// The SHA-256 of `bytes`.
pub fn digest(bytes: &[u8]) -> [u8; 32] {
    let mut s = Sha256::default();
    s.add(bytes);
    s.digest()
}

fn block(h: &mut [u32; 8], b: &[u8; 64]) {
    let mut w = [0u32; 64];
    w.iter_mut().zip(b.as_chunks::<4>().0).for_each(|(w, b)| *w = u32::from_be_bytes(*b));
    for i in 16..64 {
        let (x, y) = (w[i - 15], w[i - 2]);
        let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
        let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
        w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut k] = *h;
    for (r, w) in K.iter().zip(w) {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let t1 = k.wrapping_add(s1).wrapping_add((e & f) ^ (!e & g)).wrapping_add(*r).wrapping_add(w);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let t2 = s0.wrapping_add((a & b) ^ (a & c) ^ (b & c));
        (k, g, f, e) = (g, f, e, d.wrapping_add(t1));
        (d, c, b, a) = (c, b, a, t1.wrapping_add(t2));
    }
    for (h, x) in h.iter_mut().zip([a, b, c, d, e, f, g, k]) {
        *h = h.wrapping_add(x);
    }
}

/// A digest as 64 lower-case hexadecimal digits.
pub fn hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The SHA-256 of `bytes`, as 64 lower-case hexadecimal digits.
pub fn sha256(bytes: &[u8]) -> String {
    hex(&digest(bytes))
}

/// The SHA-256 of text, its UTF-16 units as two bytes each, high byte first.
pub fn sha256_text(s: &str) -> String {
    let mut h = Sha256::default();
    h.add_text(s);
    hex(&h.digest())
}

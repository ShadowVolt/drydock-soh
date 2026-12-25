// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The small pieces every body reader shares (model/body-common.ts): the version a part's body is laid out at, a stored
//! matrix decoded, and a part with some of its fields changed.

use crate::format::binary::{Bytes, Reader};
use crate::format::errors::SohError;
use crate::format::parts::{part_type_name, Part, PartBody, PartHeader};
use crate::rev::Rev;
use std::sync::OnceLock;

/// The version the part's body was laid out at: the one it was read at, else (a new part) its header's.
pub fn body_version(p: &Part) -> u8 {
    p.read_version.unwrap_or(p.header.version)
}

/// A part as a refusal names it: "part 12 (Hull, type 4)".
pub fn describe_part(p: &Part) -> String {
    format!("part {} ({}, type {})", p.id, part_type_name(p.ty), p.ty)
}

impl Part {
    /// This part with another body: a new part, with a number of its own.
    pub fn with_body(&self, body: PartBody) -> Part {
        self.with(self.header.clone(), body)
    }

    /// This part with another header.
    pub fn with_header(&self, header: PartHeader) -> Part {
        self.with(header, self.body.clone())
    }

    /// This part with another header and body.
    pub fn with(&self, header: PartHeader, body: PartBody) -> Part {
        Part { rev: Rev::mint(), id: self.id, ty: self.ty, stored_ty: self.stored_ty, read_version: self.read_version, header, body, memo: OnceLock::new() }
    }
}

/// `new` as bytes to keep: the old ones when they are the same.
pub fn kept_bytes(old: &Bytes, new: Vec<u8>) -> Bytes {
    if old[..] == new[..] { old.clone() } else { new.into() }
}

/// AuMatrix4x4::operator<< (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.cpp:126-170) from Reader::matrix's bytes:
/// column-major. An absent element is 0, C[15] included; Project then skips the divide by w = 0.
pub fn decode_matrix(b: &[u8]) -> Result<[f64; 16], SohError> {
    let mut r = Reader::new(b);
    let has = r.u8()?;
    if has == 0 {
        return Ok(crate::model::mat4::identity());
    }
    // The has-what bit that gates each element; 0: always there.
    const BIT: [u8; 16] = [0, 0, 0, 0x01, 0, 0, 0, 0x02, 0, 0, 0, 0x04, 0x08, 0x10, 0x20, 0x40];
    let mut m = [0.0; 16];
    for (x, bit) in m.iter_mut().zip(BIT) {
        if bit == 0 || has & bit != 0 {
            *x = r.f64()?;
        }
    }
    Ok(m)
}

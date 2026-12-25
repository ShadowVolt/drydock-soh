// SPDX-License-Identifier: MIT
//! `harness.fill({ w, h, pts, ends, kinds, each, times })`: shapes painted by geometry/fill.rs, for
//! packages/core-rs/test/fill.test.ts. `pts` has the shapes' points one after another, x and y, `ends` where each
//! shape's end, and `kinds` what is done with it: 0 the odd-even fill, 1 the winding fill, 2 the pen. It gives one byte
//! a pixel: of the picture with every shape on it, or with `each` of a picture for each shape, one after another. All is
//! painted `times` times over, to be timed (0: nothing is).

use crate::geometry::fill::{fill_polygon, stroke_cosmetic, stroke_cosmetic_path, Bits, FillRule};
use crate::ops::Ops;
use crate::wire::{SohError, Value};

pub fn register(ops: &mut Ops) {
    ops.add("harness.fill", fill);
}

fn fill(args: Value) -> Result<Value, SohError> {
    let bad = || SohError::arg("harness.fill takes { w, h, pts, ends, kinds, each, times }");
    let Value::Obj(m) = &args else { return Err(bad()) };
    let (Some(Value::Num(w)), Some(Value::Num(h)), Some(Value::Num(times))) = (m.get("w"), m.get("h"), m.get("times")) else { return Err(bad()) };
    let (Some(Value::F64s(pts)), Some(Value::U32s(ends)), Some(Value::Bytes(kinds)), Some(Value::Bool(each))) = (m.get("pts"), m.get("ends"), m.get("kinds"), m.get("each")) else {
        return Err(bad());
    };
    let pts = pts.as_chunks::<2>().0;
    let mut shapes = Vec::with_capacity(ends.len());
    let mut from = 0;
    for (&end, &kind) in ends.iter().zip(kinds.iter()) {
        shapes.push((kind, pts.get(from..end as usize).ok_or_else(bad)?));
        from = end as usize;
    }
    let (w, h) = (*w as u32, *h as u32);
    let mut bytes = Vec::with_capacity(w as usize * h as usize * if *each { shapes.len() } else { 1 });
    let mut out = Bits::new(w, h);
    let mut give = |out: &Bits| bytes.extend((0..h).flat_map(|y| (0..w).map(move |x| u8::from(out.get(x, y)))));
    if *each {
        for (kind, pts) in &shapes {
            out.words.fill(0);
            paint(*kind, pts, &mut out)?;
            give(&out);
        }
    } else {
        for _ in 0..*times as usize {
            out.words.fill(0);
            for (kind, pts) in &shapes {
                paint(*kind, pts, &mut out)?;
            }
        }
        give(&out);
    }
    Ok(Value::Bytes(bytes.into()))
}

fn paint(kind: u8, pts: &[[f64; 2]], out: &mut Bits) -> Result<(), SohError> {
    match (kind, pts) {
        (0, _) => fill_polygon(pts, FillRule::OddEven, out),
        (1, _) => fill_polygon(pts, FillRule::Winding, out),
        (2, [a, b]) => stroke_cosmetic(*a, *b, out),
        (2, [a, b, c]) => stroke_cosmetic_path(&[*a, *b, *c], out),
        _ => return Err(SohError::arg("harness.fill strokes two points or three")),
    }
    Ok(())
}

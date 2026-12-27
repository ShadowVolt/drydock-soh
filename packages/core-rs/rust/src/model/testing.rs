// SPDX-License-Identifier: MIT
//! What the model's tests are made of: small parts of every kind of body, designs of them, and edits given as closures.

use crate::companion::Companion;
use crate::format::binary::Reader;
use crate::format::design::{decode_design, tests::payload, Design};
use crate::format::errors::SohError;
use crate::format::binary::Writer;
use crate::format::build::box_faces;
use crate::format::parts::{read_part, tests::part, write_part, Part, PartBody, PartHeader, PartId, PartList, StateBody, StateId, StateMesh};
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::change::ChangeEvent;
use crate::model::edit::{Command, Cx, Edit, Made, Op, State};
use crate::rev::Rev;
use crate::vec3::Vec3;
use std::sync::{Arc, OnceLock};

/// The numbers in a message: what a test may ask of its words.
pub fn numbers(text: &str) -> Vec<f64> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).filter_map(|x| x.trim_end_matches('.').parse().ok()).collect()
}

/// Whether a message has all of these numbers.
pub fn tells(text: &str, all: &[f64]) -> bool {
    let said = numbers(text);
    all.iter().all(|x| said.contains(x))
}

/// A part of this type with the geometry of parts.rs's tests and these bytes after it.
pub fn made(id: u16, ty: u8, fields: &[u8]) -> Arc<Part> {
    Arc::new(read_part(&mut Reader::new(&part(ty, 0x11, fields)), PartId(id), ty).unwrap_or_else(|e| panic!("{}", e.message)))
}

/// A mesh part of `faces` triangles, no two corners of which are alike.
pub fn sheet(id: u16, faces: usize, seed: f64) -> Arc<Part> {
    let p = made(id, 1, &[]);
    let mut b = MeshBuilder::new(faces, faces);
    for f in 0..faces {
        for k in 0..3 {
            let x = (f * 3 + k) as f64;
            b.corner([x + seed, x * 0.5, -x], [0.0, 0.0, 1.0], [x, 0.25], &[0]);
        }
        b.face(1, &[0], &[], None);
    }
    Arc::new(p.with_body(PartBody::List { mesh: b.finish(None), suffix: [].into() }))
}

pub fn mesh_of(p: &Part) -> &Arc<Mesh> {
    p.meshes().next().unwrap_or_else(|| panic!("a part without a mesh"))
}

pub fn design(parts: Vec<Arc<Part>>) -> Arc<Design> {
    let d = decode_design(&payload(1, 6, false)).unwrap_or_else(|e| panic!("{}", e.message));
    Design::made((*d.head).clone(), PartList::new(parts.into()))
}

/// A part with its first corner somewhere else.
pub fn nudged(p: &Part, x: f64) -> Arc<Part> {
    let PartBody::List { mesh, suffix } = &p.body else { panic!("not a mesh part") };
    let mut c = Columns::of(mesh);
    c.pos = c.pos.set([(0, [x, 0.0, 0.0])]);
    Arc::new(p.with_body(PartBody::List { mesh: c.finish(Some(mesh)), suffix: suffix.clone() }))
}

type Run = dyn Fn(&State) -> Result<(State, ChangeEvent), SohError> + Send + Sync;

struct Closure {
    label: String,
    f: Box<Run>,
}

impl Op for Closure {
    fn label(&self) -> String {
        self.label.clone()
    }
    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (after, told) = (self.f)(before)?;
        let was = before.companion().clone();
        // A closure that leaves the companion alone leaves what the runner did to it.
        Ok(Made::new(after.design().clone(), told).recording(move |c, _| Ok(if Arc::ptr_eq(&was, after.companion()) { c } else { after.companion().clone() })))
    }
}

pub fn edit(label: &str, f: impl Fn(&State) -> Result<(State, ChangeEvent), SohError> + Send + Sync + 'static) -> Edit {
    Edit::internal(Arc::new(Closure { label: label.to_owned(), f: Box::new(f) }))
}

/// An edit of the design alone.
pub fn on_design(label: &str, f: impl Fn(&Arc<Design>) -> Arc<Design> + Send + Sync + 'static) -> Command {
    Command::one(edit(label, move |s| {
        let d = f(s.design());
        let told = ChangeEvent::design(crate::model::change::parts_between(s.design(), &d));
        Ok((State::new(d, s.companion().clone()), told))
    }))
}

/// An edit of the companion alone.
pub fn on_companion(label: &str, f: impl Fn(&Companion) -> Companion + Send + Sync + 'static) -> Command {
    Command::one(edit(label, move |s| Ok((State::new(s.design().clone(), Arc::new(f(s.companion()))), ChangeEvent::companion(vec![])))))
}

/// One part of a design made another.
pub fn on_part(place: u32, f: impl Fn(&Part) -> Arc<Part> + Send + Sync + 'static) -> Command {
    on_design(&format!("part at {place}"), move |d| {
        let p = d.parts.get(place as usize).unwrap_or_else(|| panic!("no part at {place}"));
        d.with_parts(d.parts.with_replaced(&[(place, f(p))]))
    })
}

/// A part of this body at a part version, with a plain header.
pub fn plain(id: u16, ty: u8, v: u8, body: PartBody) -> Part {
    let header = PartHeader { bits: 0, version: v, long_bits: true, arch_id: 0, steam_id: 0, arch_name: None, group: None };
    Part { rev: Rev::mint(), id: PartId(id), ty, stored_ty: None, read_version: Some(v), header, body, memo: OnceLock::new() }
}

/// Bytes written by `f`.
pub fn wrote(f: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut w = Writer::new();
    f(&mut w);
    w.buf
}

/// A box a state, from the state's number on, so no two are alike.
pub fn state_boxes(states: &[u8]) -> Box<[StateMesh]> {
    states.iter().map(|&s| StateMesh { state: StateId(s), mesh: box_faces(&[f64::from(s), 0.0, 0.0], &[f64::from(s) + 1.0, 2.0, 3.0]) }).collect()
}

/// A state part: its state, a box for each of `states`, and the bytes after them.
pub fn state_part(ty: u8, v: u8, current: u8, states: &[u8], rest: &[u8]) -> Part {
    plain(9, ty, v, PartBody::State(Arc::new(StateBody { current: StateId(current), meshes: state_boxes(states), rest: rest.into(), memo: OnceLock::new() })))
}

pub fn listed(ty: u8, v: u8, suffix: &[u8]) -> Part {
    plain(8, ty, v, PartBody::List { mesh: box_faces(&[0.0; 3], &[1.0; 3]), suffix: suffix.into() })
}

/// The bytes after a part's geometry.
pub fn fields(p: &Part) -> &[u8] {
    match &p.body {
        PartBody::List { suffix, .. } | PartBody::Quad { suffix, .. } => suffix,
        PartBody::State(s) => &s.rest,
        PartBody::Path(b) => b,
    }
}

/// A part written and read back: the format's reader must take it whole.
pub fn reread(p: &Part) -> Part {
    let mut w = Writer::new();
    write_part(&mut w, p).unwrap_or_else(|e| panic!("{}", e.message));
    let mut r = Reader::new(&w.buf);
    let out = read_part(&mut r, p.id, p.ty).unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(r.pos, w.buf.len(), "bytes left of part {}", p.id.0);
    out
}

pub fn part_bytes(p: &Part) -> Vec<u8> {
    wrote(|w| write_part(w, p).unwrap_or_else(|e| panic!("{}", e.message)))
}

/// The point stored at a place.
pub fn stored(b: &[u8], at: usize) -> Vec3 {
    crate::model::transform::point_of(b, at)
}

/// Equal within 1e-12 ft.
pub fn near(a: &Vec3, b: &Vec3) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-12)
}

pub fn said<T>(r: Result<T, SohError>) -> String {
    r.err().map_or("taken".to_owned(), |e| e.message)
}

/// Triangles of many sizes in one place: a few huge slanted ones, some large ones, and small ones by the thousand.
pub fn mixed_tris() -> Vec<[Vec3; 3]> {
    let mut seed = 7u64;
    let mut unit = move || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5
    };
    [(4, 900.0), (30, 60.0), (3000, 1.0)]
        .into_iter()
        .flat_map(|(n, size)| std::iter::repeat_n(size, n))
        .map(|size| {
            let at: Vec3 = std::array::from_fn(|_| unit() * 100.0);
            std::array::from_fn(|_| std::array::from_fn(|k| at[k] + unit() * size))
        })
        .collect()
}

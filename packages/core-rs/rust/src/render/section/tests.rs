// SPDX-License-Identifier: MIT
//! Sections put together by hand, so that only the drawing is held here.

use crate::build::hull::loft::{section_loft, LoftForm, SectionLoftSpec};
use crate::build::hull::loft_round::LoftRound;
use crate::build::hull::profiles::ProfileSpec;
use crate::fit::lay::LaidPicture;
use crate::format::parts::PartId;
use crate::format::view::object;
use crate::geometry::picture::{read, Picture};
use crate::geometry::section::relate::{Relation, RelationKind};
use crate::geometry::section::slice::{Section, SectionLoop, SectionPart, SectionPlane};
use crate::model::args::FromValue;
use crate::render::section::draw::{color, draw_section, SectionDrawing};
use crate::render::section::profiles::{draw_profiles, ProfilesDrawn};
use crate::texture::image::{Image, PngOptions, Rgba};
use crate::wire::Value;

fn ring(points: &[[f64; 2]], closed: bool, hole: bool) -> SectionLoop {
    SectionLoop { points: points.concat().into(), closed, hole }
}

/// A rectangle's outline: counter-clockwise, or clockwise as a hole is.
fn rect(x0: f64, y0: f64, x1: f64, y1: f64, hole: bool) -> SectionLoop {
    let mut p = vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    if hole {
        p.reverse();
    }
    ring(&p, true, hole)
}

/// A section across x, so that right is y and up is z.
fn section(parts: Vec<Vec<SectionLoop>>, relations: Vec<Relation>) -> Section {
    let plane = SectionPlane::new([0.0; 3], [1.0, 0.0, 0.0]).unwrap();
    let parts = parts.into_iter().enumerate().map(|(i, loops)| SectionPart { part: PartId(i as u16 + 1), loops, area_ft2: 0.0 }).collect();
    Section { plane, parts, relations, left: 0 }
}

fn gap() -> Relation {
    Relation { kind: RelationKind::Gap, a: PartId(1), b: PartId(2), ft: 0.01, from: [0.0; 3], to: [0.0; 3], loops: vec![], area_ft2: 0.0, stands_out: None, out_ft: 0.0, other_out_ft: 0.0 }
}

fn drawn(s: &Section) -> Picture {
    let names: Vec<String> = s.parts.iter().map(|p| p.part.0.to_string()).collect();
    read(&draw_section(&SectionDrawing { section: s, names: &names, reference: None, size: 512 }).unwrap()).unwrap()
}

/// The pixels of a color below the key, which has its swatches of the same colors.
fn count(p: &Picture, c: [u8; 3]) -> usize {
    let below = p.pixels.chunks(4 * p.width as usize).skip(60);
    below.flat_map(|row| row.chunks(4)).filter(|q| q[..3] == c).count()
}

#[test]
fn two_boxes_have_their_colors_and_no_hatching() {
    let p = drawn(&section(vec![vec![rect(0.0, 0.0, 10.0, 10.0, false)], vec![rect(12.0, 0.0, 22.0, 10.0, false)]], vec![]));
    let (a, b) = (count(&p, color(0)), count(&p, color(1)));
    assert!(a > 1000 && a.abs_diff(b) < a / 10, "{a} {b}");
}

#[test]
fn boxes_into_each_other_are_hatched_where_both_are() {
    let apart = drawn(&section(vec![vec![rect(0.0, 0.0, 10.0, 10.0, false)], vec![rect(10.0, 0.0, 20.0, 10.0, false)]], vec![]));
    let into = drawn(&section(vec![vec![rect(0.0, 0.0, 10.0, 10.0, false)], vec![rect(5.0, 0.0, 15.0, 10.0, false)]], vec![]));
    // The dark line of the hatching is in the second alone.
    assert_eq!(count(&apart, [12, 12, 16]), 0);
    assert!(count(&into, [12, 12, 16]) > 100);
}

#[test]
fn a_hole_is_ground_and_a_thin_gap_stays_open() {
    let shell = drawn(&section(vec![vec![rect(0.0, 0.0, 10.0, 10.0, false), rect(2.0, 2.0, 8.0, 8.0, true)]], vec![]));
    let full = drawn(&section(vec![vec![rect(0.0, 0.0, 10.0, 10.0, false)]], vec![]));
    assert!(count(&shell, color(0)) * 2 < count(&full, color(0)) * 3 / 2);

    // A hundredth of a foot is a third of a pixel: the ground still runs from the one side to the other.
    let s = section(vec![vec![rect(0.0, 0.0, 5.0, 10.0, false)], vec![rect(5.01, 0.0, 10.0, 10.0, false)]], vec![gap()]);
    let p = drawn(&s);
    let row = &p.pixels[4 * p.width as usize * 300..][..4 * p.width as usize];
    let row: Vec<&[u8]> = row.chunks(4).map(|q| &q[..3]).collect();
    let first = row.iter().position(|q| *q == color(0)).unwrap();
    let last = row.iter().rposition(|q| *q == color(1)).unwrap();
    assert!(row[first..last].iter().any(|q| *q == [24, 26, 32]));
}

#[test]
fn an_empty_section_and_open_lines_are_drawn() {
    drawn(&section(vec![], vec![]));
    let p = drawn(&section(vec![vec![ring(&[[0.0, 0.0], [10.0, 10.0]], false, false)]], vec![]));
    assert!(count(&p, color(0)) > 50);
}

/// A white picture with a black box in its middle: 10 ft wide, the box from y and z -2.5 to 2.5.
fn reference(u: [f64; 3], v: [f64; 3]) -> LaidPicture {
    let mut img = Image::new(200.0, 200.0, None).unwrap();
    img.fill(&Rgba { rgb: [255.0; 3], a: None }).rect(50.0, 50.0, 100.0, 100.0, &Rgba { rgb: [0.0; 3], a: None });
    LaidPicture { png: img.to_png(&PngOptions::default()).unwrap().into(), origin: [0.0; 3], u, v, width_ft: 10.0, name: "ref-1".to_owned() }
}

#[test]
fn a_reference_lies_on_the_box_it_is_of_and_one_from_another_side_is_refused() {
    let s = section(vec![vec![rect(-2.5, -2.5, 2.5, 2.5, false)]], vec![]);
    let names = ["1".to_owned()];
    let draw = |r: &LaidPicture| draw_section(&SectionDrawing { section: &s, names: &names, reference: Some(r), size: 1024 });
    let p = read(&draw(&reference([0.0, 1.0, 0.0], [0.0, 0.0, 1.0])).unwrap()).unwrap();
    let w = p.width as usize;
    let row: Vec<&[u8]> = p.pixels[4 * w * 600..][..4 * w].chunks(4).map(|q| &q[..3]).collect();
    let red = row.iter().position(|q| *q == [255, 70, 60]).unwrap();
    let fill = row.iter().position(|q| *q == color(0)).unwrap();
    assert!(fill.abs_diff(red) <= 4, "{red} {fill}");

    let above = draw(&reference([1.0, 0.0, 0.0], [0.0, 1.0, 0.0])).unwrap_err().message;
    assert_eq!(above, "ref-1 is seen from above, and this section from starboard");
}

fn loft(squares: &[(f64, f64)]) -> SectionLoftSpec {
    let n = Value::Num;
    let sections = squares
        .iter()
        .map(|&(at, half)| {
            let profile = [[-half, -half], [half, -half], [half, half], [-half, half]].map(|p| Value::List(p.map(n).to_vec()));
            object([("profile", Value::List(profile.to_vec())), ("at", n(at))])
        })
        .collect();
    let spec = object([("axis", Value::Str("y".into())), ("sections", Value::List(sections))]);
    SectionLoftSpec::from_value(&spec, "spec").unwrap()
}

#[test]
fn a_loft_tells_its_sections_and_the_largest_move() {
    let two = draw_profiles(&loft(&[(0.0, 2.0), (10.0, 4.0)]), 512).unwrap();
    assert_eq!(two.lines[0], "section 0, at 0.0: 4 points, 4.0 x 4.0 ft");
    assert_eq!(two.lines[2], "Largest sideways move between neighbors: 2.8 ft, point 0 from section 0 to section 1.");
    let alike = draw_profiles(&loft(&[(0.0, 2.0), (1.0, 2.0), (2.0, 2.0), (3.0, 2.0)]), 512).unwrap();
    assert_eq!(alike.lines, ["sections 0 to 3, at 0.0 to 3.0: 4 points, 4.0 x 4.0 ft", "No point moves between neighbors."]);
}

#[test]
fn a_profile_the_loft_refuses_is_refused_in_its_words() {
    let flat = loft(&[(0.0, 0.0), (10.0, 4.0)]);
    let told = draw_profiles(&flat, 512).map(drop).unwrap_err().message;
    assert_eq!(told, crate::build::hull::loft::section_loft(&flat).map(drop).unwrap_err().message);
}

#[test]
fn sections_that_differ_in_points_are_refused_as_the_loft_refuses_them() {
    let mut spec = loft(&[(0.0, 2.0), (10.0, 4.0)]);
    let LoftForm::Axis { sections, .. } = &mut spec.form else { panic!() };
    sections[1].profile = ProfileSpec::Vec2s(vec![[-4.0, -4.0], [4.0, -4.0], [0.0, 4.0]]);
    let told = draw_profiles(&spec, 512).map(drop).unwrap_err().message;
    assert_eq!(told, section_loft(&spec).map(drop).unwrap_err().message);
}

#[test]
fn a_rounded_end_is_told_and_drawn() {
    let mut spec = loft(&[(0.0, 4.0), (20.0, 4.0)]);
    let plain = draw_profiles(&spec, 512).unwrap();
    spec.common.round = Some(LoftRound { start: None, end: Some(2.0) });
    let round = draw_profiles(&spec, 512).unwrap();
    assert!(round.lines.iter().any(|l| l.contains("2.0 ft") && l.contains("end")) && !plain.lines.iter().any(|l| l.contains("ounded")));
    // The cap, 2 ft in from the outline on each side.
    let light = |p: &ProfilesDrawn| read(&p.png).unwrap().pixels.chunks(4 * 512).skip(60).flatten().filter(|c| **c > 60 && **c < 255).count();
    assert!(light(&round) > light(&plain) + 200);
}

#[test]
fn outlines_on_one_another_all_show() {
    // The third is the first again, and the second shares two sides with them.
    let mut spec = loft(&[(0.0, 4.0), (10.0, 4.0), (20.0, 4.0)]);
    let LoftForm::Axis { sections, .. } = &mut spec.form else { panic!() };
    sections[1].profile = ProfileSpec::Vec2s(vec![[-4.0, -4.0], [4.0, -4.0], [6.0, 4.0], [-4.0, 4.0]]);
    let d = draw_profiles(&spec, 512).unwrap();
    assert!(d.lines[0].starts_with("sections 0 and 2,"), "{:?}", d.lines);
    let p = read(&d.png).unwrap();
    // On the shared left side both colors come up, one after the other.
    let side = |c: [u8; 3]| (0..512).map(|x| (100..400).filter(|y| p.pixels[4 * (y * 512 + x)..][..3] == c).count()).take(256).max().unwrap();
    assert!(side(color(0)) > 60 && side(color(1)) > 60, "{} {}", side(color(0)), side(color(1)));
}

#[test]
fn many_parts_have_their_numbers_in_the_drawing() {
    let boxes: Vec<_> = (0..20).map(|i| vec![rect(f64::from(i % 5) * 12.0, f64::from(i / 5) * 12.0, f64::from(i % 5) * 12.0 + 10.0, f64::from(i / 5) * 12.0 + 10.0, false)]).collect();
    let few = section(boxes[..2].to_vec(), vec![]);
    let p = drawn(&section(boxes, vec![]));
    // Letters in the parts, dark or light, and no swatches in the key.
    let count_in = |p: &Picture, c: [u8; 3]| p.pixels.chunks(4 * p.width as usize).skip(60).take(400).flat_map(|r| r.chunks(4).skip(60)).filter(|q| q[..3] == c).count();
    assert!(count_in(&p, [12, 12, 16]) > 100);
    assert_eq!(count_in(&drawn(&few), [12, 12, 16]), 0);
    let top = |c: [u8; 3]| p.pixels[..4 * p.width as usize * 12].chunks(4).filter(|q| q[..3] == c).count();
    assert!((0..8).all(|i| top(color(i)) == 0));
}

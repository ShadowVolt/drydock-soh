// SPDX-License-Identifier: MIT
//! Where the rounded edge of a form lies. A round corner is a true arc inside its corner (companion/outline.rs `arc`), so a form is narrower there than its
//! corners say, and a radius that is longer than its sides have room for is made smaller.
//!
//! - **`rounding_notes`** says so when a form is made or changed: for each round corner, at its worst section, how far inside the corner the edge lies, and
//!   the radius that had room where the one given had none.
//! - **`corners_for_edge`** is for a form that is given by its edge (`placesOn: 'edge'`): its places are where the rounded edge is to pass, and the corners
//!   are moved out until it does, to 0.001 ft. It is refused, with the section and the corner, where that doesn't settle.
//! - **Only what the caller gave is moved,** once: the corners that come out are what the part keeps, and the file knows nothing of the choice.

use super::rings::{section_rings, Layout};
use crate::build::shapes::MAX_LOFT_POINTS;
use crate::companion::drawings::{drawing_problem, section_axes, Drawing, FormDrawing};
use crate::format::errors::SohError;
use crate::interior::given::by_name;
use crate::js::jsnum::{to_fixed, to_js_string};
use crate::model::mat4::{invert_affine, PointMap};
use crate::vec3::{cross, distance, length, sub, Vec3};

/// The edge passes through its place when it is nearer to it than this.
const SETTLED_FT: f64 = 1e-3;
/// Of 2,000 random outlines the slowest took 46 rounds.
const ROUNDS: usize = 100;
/// Less than this is not worth telling: how far an edge lies inside, and how much of a radius had no room.
const TOLD_FT: [f64; 2] = [0.005, 0.05];

named! {
    /// What the places of a form's sections are: its corners, or where its rounded edge passes.
    pub enum PlacesOn {
        Corners = "corners",
        Edge = "edge",
    }
}

by_name!(PlacesOn);

/// Whether there is anything to work out: a drawing that can be stored, with a round corner, of no more points than a form can have.
fn rounded(f: &FormDrawing) -> Option<Layout> {
    if drawing_problem(&Drawing::Form(f.clone())).is_some() {
        return None;
    }
    let layout = Layout::of(f);
    (layout.round.contains(&true) && (layout.n * f.sections.len()) as f64 <= MAX_LOFT_POINTS).then_some(layout)
}

/// `f` with its corners moved out so that its rounded edges pass through the places it has. The refusal is a whole sentence, as nothing is put round it.
/// Each corner is moved by what its edge is short of its place, and again, as that changes its sides and its neighbors'. A hole's corners are left as they are.
pub(super) fn corners_for_edge(f: &FormDrawing) -> Result<FormDrawing, SohError> {
    // What nothing can be made of is refused where the form is made.
    let Some(layout) = rounded(f) else { return Ok(f.clone()) };
    let across = section_axes(f.axis)[0];
    let back = invert_affine(&f.frame)?;
    let (ship, own) = (PointMap::new(&f.frame), PointMap::new(&back));
    let mut want = f.clone();
    if f.half {
        want.sections.iter_mut().flat_map(|s| &mut s.places).for_each(|p| p[across] = p[across].max(0.0));
    }
    let mut to = want.clone();
    let mut worst = (0, 0);
    for _ in 0..ROUNDS {
        let rings = section_rings(&to, &layout);
        let mut most = 0.0;
        for (s, (section, ring)) in to.sections.iter_mut().zip(&rings).enumerate() {
            for (i, (place, wanted)) in section.places.iter_mut().zip(&want.sections[s].places).enumerate() {
                let (at, edge) = (ship.at(wanted), ring.places[layout.stops[i].mid]);
                let off = distance(&at, &edge);
                // A number that is none never settles.
                if off.is_nan() || off > most {
                    (most, worst) = (off, (s, i));
                }
                let step = sub(&own.at(&at), &own.at(&edge));
                *place = std::array::from_fn(|k| place[k] + step[k]);
                if f.half {
                    place[across] = place[across].max(0.0);
                }
            }
        }
        // The last step is taken too: it only brings the edge nearer.
        if most < SETTLED_FT {
            return Ok(to);
        }
    }
    let (s, i) = worst;
    let [x, y, z] = ship.at(&want.sections[s].places[i]).map(|x| to_fixed(x, 1));
    Err(SohError::new(format!(
        "can't make this form: the rounded edge of corner '{}' can't be made to pass through its place ({x}, {y}, {z}) in section {}, with a radius of {}. Give that corner a smaller radius there, or leave placesOn out and give the corners themselves. Nothing was changed.",
        f.corners[i],
        s + 1,
        to_js_string(f.sections[s].radii[i]),
    )))
}

/// The radius of the arc through the points of a round corner; None where they are in one place or on one line.
fn radius_of(points: &[Vec3]) -> Option<f64> {
    let mut l: Vec<Vec3> = points.to_vec();
    l.dedup_by(|a, b| distance(a, b) < 1e-9);
    let (a, b, c) = (*l.first()?, *l.get(l.len() / 2)?, *l.last()?);
    let twice = length(&cross(&sub(&b, &a), &sub(&c, &a)));
    (twice > 1e-12).then(|| distance(&a, &b) * distance(&b, &c) * distance(&c, &a) / (2.0 * twice))
}

/// What the notes say of a form's round corners, one line a corner at its worst section; none for a form without any.
pub(super) fn rounding_notes(f: &FormDrawing) -> Vec<String> {
    let Some(layout) = rounded(f) else { return vec![] };
    let Ok(back) = invert_affine(&f.frame) else { return vec![] };
    let own = PointMap::new(&back);
    let rings = section_rings(f, &layout);
    let mut notes = vec![];
    for (i, id) in f.corners.iter().enumerate().filter(|(i, _)| layout.round[*i]) {
        let mid = layout.stops[i].mid;
        // How far inside, and where; the radius given, the one there was room for, and where.
        let mut inside = (0.0, 0);
        let mut short: Option<(f64, f64, usize)> = None;
        for (s, (section, ring)) in f.sections.iter().zip(&rings).enumerate() {
            let given = section.radii[i];
            if given <= 0.0 {
                continue;
            }
            let deep = distance(&ring.places[mid], &ring.sharp[mid]);
            if deep > inside.0 + 1e-9 {
                inside = (deep, s);
            }
            // The five points of the corner, about its middle one. A radius is in the form's own frame.
            let arc: Vec<Vec3> = ring.places.iter().skip(mid.saturating_sub(2)).take(5).map(|p| own.at(p)).collect();
            let Some(made) = radius_of(&arc) else { continue };
            if given - made >= TOLD_FT[1] && short.is_none_or(|(g, m, _)| given - made > g - m + 1e-9) {
                short = Some((given, made, s));
            }
        }
        let mut said = vec![];
        if inside.0 >= TOLD_FT[0] {
            said.push(format!("the rounded edge lies up to {} ft inside the corner (section {})", to_fixed(inside.0, 2), inside.1 + 1));
        }
        if let Some((given, made, s)) = short {
            said.push(format!("radius {} has room for {} ft in section {}", to_js_string(given), to_fixed(made, 1), s + 1));
        }
        if !said.is_empty() {
            notes.push(format!("corner '{id}': {}", said.join("; ")));
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::drawings::{FormEnds, FormPrint, FormSection};
    use crate::companion::{Axis, Text};
    use crate::model::mat4::identity;

    /// Half a diamond along y, the same in two sections: its corner 'side' stands 20 ft out, with a radius.
    fn diamond(radius: f64) -> FormDrawing {
        let section = |id: &str, at: f64| FormSection {
            id: Text::from(id),
            at,
            places: vec![[0.0, at, -10.0], [20.0, at, 0.0], [0.0, at, 10.0]],
            radii: vec![0.0, radius, 0.0],
            extra: None,
        };
        FormDrawing {
            axis: Axis::Y,
            frame: identity(),
            corners: ["keel", "side", "top"].map(Text::from).to_vec(),
            half: true,
            sections: vec![section("s1", 0.0), section("s2", 30.0)],
            smooth: false,
            ends: FormEnds::Both,
            holes: vec![],
            steps: vec![],
            print: FormPrint::None,
            extra: None,
        }
    }

    /// Half a hull of five corners, its corner 'side' 20 ft out.
    fn hull(radius: f64) -> FormDrawing {
        let mut f = diamond(0.0);
        f.corners = ["top", "shoulder", "side", "foot", "keel"].map(Text::from).to_vec();
        for s in &mut f.sections {
            s.places = [[0.0, 10.0], [12.0, 9.0], [20.0, 0.0], [16.0, -6.0], [0.0, -8.0]].map(|[x, z]| [x, s.at, z]).to_vec();
            s.radii = vec![0.0, 0.0, radius, 0.0, 0.0];
        }
        f
    }

    fn widest(f: &FormDrawing) -> f64 {
        section_rings(f, &Layout::of(f)).iter().flat_map(|r| &r.places).fold(0.0, |most, p| f64::max(most, p[0]))
    }

    #[test]
    fn a_rounded_corner_says_how_far_inside_it_lies() {
        // Its sides stand at half angles of atan(1/2) to the way out: 3 / sin - 3 = 3.71 ft.
        assert_eq!(rounding_notes(&diamond(3.0)), ["corner 'side': the rounded edge lies up to 3.71 ft inside the corner (section 1)"]);
        assert!((widest(&diamond(3.0)) - (20.0 - 3.0 * (5.0_f64.sqrt() - 1.0))).abs() < 1e-9);
        // Each side is 22.36 ft, all of which the rounding takes at a radius of half that.
        let notes = rounding_notes(&diamond(40.0));
        assert!(notes.len() == 1 && notes[0].ends_with("radius 40 has room for 11.2 ft in section 1"), "{notes:?}");
        assert!(rounding_notes(&diamond(0.0)).is_empty());
        // Of its five points the middle one is widest. It lies 6 / sin - 6 ft in from the corner, on the line between the two sides' ways (-8, 9) and (-4, -6).
        let [a, b] = [[-8.0, 9.0, 0.0], [-4.0, -6.0, 0.0]].map(|x: Vec3| x.map(|k| k / length(&x)));
        let between: Vec3 = std::array::from_fn(|k| a[k] + b[k]);
        let half = distance(&a, &b) / 2.0;
        let wide = 20.0 + between[0] / length(&between) * (6.0 / half - 6.0);
        assert!((widest(&hull(6.0)) - wide).abs() < 1e-9, "{} and not {wide}", widest(&hull(6.0)));
        assert!(rounding_notes(&hull(6.0))[0].starts_with("corner 'side': the rounded edge lies up to "));
    }

    #[test]
    fn a_form_given_by_its_edge_is_as_wide_as_given() {
        for radius in [3.0, 6.0] {
            let given = diamond(radius);
            let made = corners_for_edge(&given).expect("it settles");
            assert!((widest(&made) - 20.0).abs() < SETTLED_FT, "radius {radius}: {}", widest(&made));
            assert!(made.sections[0].places[1][0] > 20.0);
            // The corners on the middle are sharp, and stay.
            for i in [0, 2] {
                assert!(distance(&made.sections[1].places[i], &given.sections[1].places[i]) < 1e-9);
            }
        }
        assert!(corners_for_edge(&diamond(0.0)).expect("nothing to move") == diamond(0.0));
    }

    #[test]
    fn one_that_does_not_settle_is_refused() {
        // With 10 ft from the middle to the top, no corner however far out brings a 12 ft radius to 20 ft.
        let said = corners_for_edge(&diamond(12.0)).expect_err("never settles").message;
        assert!(said.contains("corner 'side'") && said.contains("in section 1") && said.ends_with("Nothing was changed."), "{said}");
    }
}

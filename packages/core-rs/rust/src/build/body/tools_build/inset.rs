// SPDX-License-Identifier: MIT
//! Inset on a net: a border of even width inside the pick, or inside each picked area, measured on the skin (rim.rs).
//!
//! - **Nothing leaves the skin.** The new lines lie on it, and the areas on both sides of them keep its shape by inner points of their own where they need them.
//! - **Round a pick of several areas** the border crosses the lines between them, which are cut there and stay where they are. Where the rim turns a corner and the line there
//!   doesn't halve it, the corner of the border comes to lie beside the line and the line ends at it: on a smooth skin that moves nothing. Across a hard edge the corner stays on the
//!   edge, halfway between what the two sides ask for.
//! - **A corner of the new rim** of more than 40 degrees is marked as one. So a recess pushed in from it keeps its corners when its lines turn hard.

use super::rim::{not_too_sharp, stands, widest, Corners, End};
use super::sheet::{angle, cut_corner, part, through, turn_of, way, Sheet};
use super::work::{after, before, count, said, sharp, Region, Stop, Work};
use super::super::net::{Net, Pick};
use super::super::went::Changed;
use crate::build::hull::frames::point_text;
use crate::build::hull::inset::{mm_text, width_is, with_a, InsetOptions, InsetOptionsMode};
use crate::build::hull::kernel::{snap_text, SNAP_FT};
use crate::build::hull::push_pull::metres;
use crate::companion::body::BodyDrawing;
use crate::format::errors::SohError;
use crate::vec3::{cross, dot, Vec2, Vec3};
use std::rc::Rc;

/// The new corner stays on a line that leaves the rim while the two sides of the line ask for places no further apart than this, as a share of the width.
const HALVED: f64 = 0.03;
/// Areas that meet at less than this lean are one smooth skin to a border: 10 degrees.
const SMOOTH: f64 = 0.174_532_925_199_432_95;

pub(super) fn inset(b: &BodyDrawing, pick: &Pick, o: &InsetOptions) -> Result<Changed, SohError> {
    if !(o.width.is_finite() && o.width > 0.0) {
        return said("width must be a number of feet above 0".to_owned());
    }
    let net = Net::of(b)?;
    let (areas, each) = (pick.all().areas, o.mode == Some(InsetOptionsMode::Each));
    let regions = if each && !areas.is_empty() {
        areas.iter().map(|a| Region::of(&net, &[*a], "a border")).collect::<Result<Vec<_>, _>>()?
    } else {
        vec![Region::of(&net, &areas, "a border")?]
    };
    let this = with_a(&metres(o.width, None));
    if o.width < SNAP_FT {
        return said(format!("{this} inset is too narrow: its border would be under {} across", snap_text()));
    }
    let build = |w: f64| -> Result<(Work, usize), Stop> {
        let mut work = Work::of(b, &net);
        let mut made = 0;
        for r in &regions {
            made += bordered(&mut work, r, w)?;
        }
        Ok((work, made))
    };
    match build(o.width) {
        Ok((work, made)) => {
            let how = if each && areas.len() > 1 { ", each on its own" } else { "" };
            let was = if areas.len() == 1 { "was" } else { "were" };
            work.done(vec![format!("{} {was} inset by {}{how}, with {} round {}", count(areas.len(), "area"), metres(o.width, None), count(made, "new face"), if areas.len() == 1 { "it" } else { "them" })])
        }
        Err(Stop::Said(e)) => Err(e),
        Err(Stop::Wide(p)) => {
            let base = format!("{this} inset is wider than there is room for at {}", point_text(&p));
            Err(match widest(o.width, &|w| build(w).is_ok(), &|w| build(w).is_ok_and(|x| stands(x.0.done(vec![])))) {
                Some(mm) => SohError::with_suggest(format!("{base}; the widest that fits is about {}", mm_text(mm)), width_is(mm)),
                None => SohError::new(format!("{base}; inset fewer faces")),
            })
        }
    }
}

/// A border inside a region. Gives how many areas it is made of.
fn bordered(work: &mut Work, region: &Region, w: f64) -> Result<usize, Stop> {
    let net = work.net;
    let mut corners = Corners::default();
    let on_rim = |l: u32| region.rim.iter().any(|r| r.line == l);
    // The points in the middle of a side, which need none across from them.
    let mut spare = vec![];
    for r in &region.rim {
        let p = r.ends[0];
        let fan = region.fan(net, p);
        if fan.lines.is_empty() {
            if !work.sheet(r.area)?.is_flat() && !net.corners(r.area).contains(&p) {
                spare.push(p);
                continue;
            }
            let new = corners.turn(work, r.area, p, w)?;
            let sheet = work.sheet(r.area)?;
            let across = on_sheet(&sheet, &net.at(p), &corners.at[&new].0);
            work.line(p, new, across);
            continue;
        }
        between(work, &mut corners, region, p, &fan.areas, &fan.lines, w)?;
    }
    corners.retie(work)?;
    let mut made = 0;
    for a in &region.areas {
        let ring = net.area(*a).map_or(&[][..], |a| &a.ring);
        if !ring.iter().any(|p| region.at.contains_key(p)) {
            continue;
        }
        for s in corners.cut_back(work, *a, &on_rim, &|p| !spare.contains(&p), w)? {
            let mut round = s.points.clone();
            round.extend([s.to, s.from]);
            // A point that one line couldn't pass after all has one across from it now.
            for (p, new) in [(s.points[0], s.from), (s.points[s.points.len() - 1], s.to)] {
                if spare.contains(&p) {
                    let sheet = work.sheet(*a)?;
                    let across = on_sheet(&sheet, &net.at(p), &corners.at[&new].0);
                    work.line(p, new, across);
                }
            }
            work.piece(&round, *a);
            made += 1;
        }
    }
    Ok(made)
}

/// The straightest way over an area between two places on it.
fn on_sheet(sheet: &Sheet, a: &Vec3, b: &Vec3) -> super::sheet::Cubic {
    let (p, q) = (sheet.place(a, None), sheet.place(b, None));
    let on: Vec<Vec3> = [0.2, 0.4, 0.6, 0.8].iter().map(|t| sheet.spot(&[p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t])).collect();
    through(a, b, &on).0
}

/// The new corner at a point of the rim from which lines go into the region: one for all of the areas there.
fn between(work: &mut Work, corners: &mut Corners, region: &Region, p: u32, areas: &[u32], lines: &[u32], w: f64) -> Result<(), Stop> {
    let net = work.net;
    let [out, arrives] = region.at[&p].map(|i| region.rim[i]);
    let sheets: Vec<Rc<Sheet>> = areas.iter().map(|a| work.sheet(*a)).collect::<Result<_, _>>()?;
    let last = areas.len() - 1;
    let (a, b) = ((&*sheets[last], arrives.line), (&*sheets[0], out.line));
    let turn = turn_of(a, b);
    // Which way each area faces at the point, and the two ways its rim goes there.
    let at = |k: usize| -> Option<(Vec2, Vec3, Vec3, Vec3)> {
        let (l, m) = (after(net, areas[k], p)?, before(net, areas[k], p)?);
        let uv = sheets[k].rim(l, 0.0);
        Some((uv, sheets[k].normal(&uv), way(sheets[k].line(l), 0.0), crate::vec3::scale(&way(sheets[k].line(m), 1.0), -1.0)))
    };
    let Some(here) = (0..areas.len()).map(at).collect::<Option<Vec<_>>>() else { return Err(Stop::Wide(net.at(p))) };
    let smooth = here.windows(2).all(|x| angle(&x[0].1, &x[1].1) < SMOOTH);

    if let [line] = *lines {
        let (x, y) = (sheets[0].crossing(out.line, line, false, w), sheets[1].crossing(arrives.line, line, true, w));
        let length = crate::vec3::distance(&net.at(p), &other_end(net, line, p));
        let on = match (x, y) {
            (Some(x), Some(y)) if (x - y).abs() * length <= if sheets.iter().all(|s| s.is_flat()) { 1e-6 } else { HALVED * w } => Some((x + y) / 2.0),
            (Some(x), Some(y)) if !smooth => Some((x + y) / 2.0),
            _ => None,
        };
        if let Some(s) = on {
            let c = work.all.curve(line, p);
            let place = super::sheet::at(&c, s);
            let n = sheets[1].normal(&sheets[1].rim(line, s));
            let new = corners.point(work, place, n);
            corners.end(net, line, p, End::On(new, s));
            work.line_like(p, new, part(&c, 0.0, s), line);
            areas.iter().for_each(|a| {
                corners.for_point.insert((*a, p), vec![new]);
            });
            if turn.turn > sharp() {
                work.corner(new);
            }
            return Ok(());
        }
        if !smooth {
            return Err(Stop::Wide(net.at(p)));
        }
    }
    if !smooth {
        return said(format!("the faces round the corner at {} lean too much to share one border; inset them each on its own", point_text(&net.at(p))));
    }
    not_too_sharp(net, p, &turn)?;
    // The area that the way into the corner leads over.
    let over = |k: &usize| {
        let (_, n, l, m) = &here[*k];
        let (first, second) = (dot(&cross(l, &turn.way), n), dot(&cross(&turn.way, m), n));
        if dot(&cross(l, m), n) > 0.0 { first >= -1e-9 && second >= -1e-9 } else { first >= -1e-9 || second >= -1e-9 }
    };
    let k = (0..areas.len()).find(over).unwrap_or(0);
    let uv = cut_corner(&sheets[k], &here[k].0, a, b, &turn, w);
    if !uv.iter().all(|x| x.is_finite()) || !sheets[k].holds(&uv) {
        return Err(Stop::Wide(net.at(p)));
    }
    let new = corners.point(work, sheets[k].spot(&uv), sheets[k].normal(&uv));
    let across = on_sheet(&sheets[k], &net.at(p), &corners.at[&new].0);
    work.line(p, new, across);
    if turn.turn > sharp() {
        work.corner(new);
    }
    for l in lines {
        corners.end(net, *l, p, End::Off(new));
    }
    work.one_skin(areas);
    for a in areas {
        corners.for_point.insert((*a, p), vec![new]);
    }
    Ok(())
}

fn other_end(net: &Net, line: u32, p: u32) -> Vec3 {
    net.line_by(line).map_or([f64::NAN; 3], |l| net.at(if l.ends[0] == p { l.ends[1] } else { l.ends[0] }))
}

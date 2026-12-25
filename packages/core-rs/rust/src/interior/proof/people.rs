// SPDX-License-Identifier: MIT
//! People's own cases (OUTLINE.md, lane 5): what no proof room tells. The pass mark is on ships laid by hand, read and measured
//! from a folder of samples (`DRYDOCK_SAMPLES`), never a pattern; a missing one fails, and it is ignored unless asked for, so that neither passes with nothing compared.

use crate::build::paths::room_walk_paths;
use crate::build::rooms::group_text;
use crate::companion::Companion;
use crate::format::design::{decode_design, Design};
use crate::format::part_types::{PATH_WALK, ROOM_VOID};
use crate::format::parts::PartId;
use crate::geometry::obstruction::live_of;
use crate::geometry::paths::path_segment_ends;
use crate::geometry::state::flight_state;
use crate::geometry::voids::is_inside_void;
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::given::TypeOrName;
use crate::format::errors::SohError;
use crate::interior::path_plan::{plan, Ask, Ground, Plan, Sees};
use crate::interior::solids::{solid_pieces, MOST_PIECES, OUTWARD_FT};
use crate::interior::paths::{leg_faults, path_score, plan_walks, tie_of_leg, PathScore, Walks};
use crate::model::commands::{add_part, delete_part};
use crate::model::mat4::identity;
use crate::vec3::{lerp, Vec3};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

fn sample(name: &str) -> Arc<Design> {
    let folder = std::env::var("DRYDOCK_SAMPLES").expect("DRYDOCK_SAMPLES names the folder of sample ships; without it nothing was compared");
    let file = std::path::Path::new(&folder).join(name);
    let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("no {}, so nothing was compared: {e}", file.display()));
    decode_design(&crate::format::container::unpack_file(&bytes).unwrap().0).unwrap()
}

/// The ship's score as it is, and with every room's own hand-laid paths laid by Drydock instead.
pub(super) fn laid_again(d: &Arc<Design>) -> (PathScore, PathScore) {
    let c = Arc::new(Companion::default());
    let mut rooms: BTreeMap<String, Vec<PartId>> = BTreeMap::new();
    for v in live_of(d, &[ROOM_VOID]) {
        rooms.entry(Some(group_text(v)).filter(|g| !g.is_empty()).unwrap_or_else(|| v.id.to_string())).or_default().push(v.id);
    }
    let held = |ids: &[PartId], p: &Vec3| ids.iter().any(|id| is_inside_void(d, d.parts.held(*id).unwrap(), p, flight_state()).unwrap());
    // A path from one room into another through an open side is a joint's, and stays.
    let old: HashSet<PartId> = room_walk_paths(d)
        .unwrap()
        .into_iter()
        .filter(|p| path_segment_ends(p).unwrap().is_some_and(|[a, b]| rooms.values().any(|r| held(r, &a) && held(r, &b))))
        .map(|p| p.id)
        .collect();
    let mut next = d.clone();
    for id in &old {
        next = delete_part(&next, *id).unwrap().0;
    }
    let (mut laid, bare) = (0, next.clone());
    for (name, voids) in &rooms {
        let t = std::time::Instant::now();
        let w = Walks::of(&bare, voids, &identity(), vec![], &HashSet::new()).unwrap();
        let (plan, ask) = plan_walks(&bare, &w).unwrap();
        eprintln!("{name}: {} fixed, {} spots, {} tried; {} joints, {} legs, {} unserved, {} apart, {:?}", ask.fixed.len(), ask.spots.len(), ask.candidates.len(), plan.joints.len(), plan.legs.len(), plan.unserved.len(), plan.apart.len(), t.elapsed());
        for id in &old {
            let [a, b] = path_segment_ends(d.parts.held(*id).unwrap()).unwrap().unwrap();
            if held(voids, &a) && held(voids, &b) {
                let (blocked, off) = leg_faults(&bare, &w, &a, &b);
                if blocked || off {
                    eprintln!("  by hand {id}: blocked {blocked}, off the floor {off}, {a:.1?} to {b:.1?}");
                }
            }
        }
        for [a, b] in plan.legs {
            let geom = PartGeometry::FromTo { from: plan.joints[a as usize], to: plan.joints[b as usize], facing: None };
            let tie = tie_of_leg(&bare, &plan.joints[a as usize], &plan.joints[b as usize]).unwrap();
            next = add_part(&next, &new_part(&next, &TypeOrName::Type(f64::from(PATH_WALK)), &geom, Some(&tie), &NewPartOptions::default()).unwrap()).unwrap().0;
            laid += 1;
        }
    }
    let scores = (path_score(d, &c, None).unwrap(), path_score(&next, &c, None).unwrap());
    eprintln!("{} legs by hand, {laid} laid\n by hand {:?}\n laid    {:?}", old.len(), scores.0, scores.1);
    scores
}

/// The bar: no worse than the hand-laid paths in the same file, by the same measure.
fn no_worse(name: &str) {
    let (hand, laid) = laid_again(&sample(name));
    assert!(laid.unreached <= hand.unreached && laid.mean_joints <= hand.mean_joints + 1e-9, "{name}: {laid:?} against {hand:?}");
}

#[test]
#[ignore = "needs DRYDOCK_SAMPLES"]
fn normandys_paths_are_no_worse_than_by_hand() {
    no_worse("Normandy.SoH");
}

/// A floor seen from above, as boxes people walk in: a leg does when every step of it lies in one.
struct Boxes {
    boxes: Vec<[f64; 4]>,
    spots: Vec<Vec3>,
}

impl Boxes {
    fn clear(&self, a: &Vec3, b: &Vec3) -> bool {
        (0..=200).map(|i| lerp(a, b, f64::from(i) / 200.0)).all(|p| self.boxes.iter().any(|[x0, y0, x1, y1]| p[0] >= *x0 && p[0] <= *x1 && p[1] >= *y0 && p[1] <= *y1))
    }
}

impl Ground for Boxes {
    fn leg(&mut self, a: &Vec3, b: &Vec3) -> Result<bool, SohError> {
        Ok(self.clear(a, b))
    }
    fn serves(&mut self, joint: &Vec3, spot: usize) -> Result<bool, SohError> {
        Ok(self.clear(joint, &self.spots[spot]))
    }
    fn sees(&mut self, floor: &Vec3, joint: &Vec3) -> Result<Sees, SohError> {
        Ok(if self.clear(floor, joint) { Sees::Walks } else { Sees::No })
    }
}

/// Plans it with a joint tried every 2 ft and every place of the floor looked from every 4.
fn planned(boxes: &[[f64; 4]], fixed: &[[f64; 2]], spots: &[[f64; 2]]) -> Plan {
    let up = |p: &[f64; 2]| [p[0], p[1], 0.0];
    let grid = |step: usize| {
        let all = (0..40).step_by(step).flat_map(|x| (0..40).step_by(step).map(move |y| [x as f64 + 1.0, y as f64 + 1.0, 0.0]));
        all.filter(|p| boxes.iter().any(|b| p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3])).collect::<Vec<Vec3>>()
    };
    let mut g = Boxes { boxes: boxes.to_vec(), spots: spots.iter().map(up).collect() };
    let ask = Ask { fixed: fixed.iter().map(up).collect(), spots: g.spots.clone(), floor: grid(4), candidates: grid(2), ..Ask::default() };
    plan(&mut g, &ask).unwrap()
}

#[test]
fn doors_in_line_get_one_leg_and_no_joint() {
    let p = planned(&[[0.0, 0.0, 20.0, 10.0]], &[[1.0, 5.0], [19.0, 5.0]], &[[10.0, 9.0]]);
    assert_eq!((p.joints.len(), p.legs.len(), p.unserved.len(), p.apart.len()), (2, 1, 0, 0), "{p:?}");
}

#[test]
fn an_l_shaped_room_gets_one_joint_where_its_arms_cross() {
    let p = planned(&[[0.0, 0.0, 30.0, 8.0], [0.0, 0.0, 8.0, 30.0]], &[[29.0, 5.0], [5.0, 29.0]], &[]);
    assert_eq!((p.joints.len(), p.legs.len(), p.apart.len()), (3, 2, 0), "{p:?}");
    assert!(p.joints[2][0] <= 8.0 && p.joints[2][1] <= 8.0, "{p:?}");
}

#[test]
fn six_side_doors_are_joined_and_a_nook_is_said_to_be_apart() {
    let doors = [[5.0, 1.0], [15.0, 1.0], [25.0, 1.0], [5.0, 7.0], [15.0, 7.0], [25.0, 7.0]];
    let p = planned(&[[0.0, 0.0, 30.0, 8.0]], &doors, &[]);
    assert_eq!((p.joints.len(), p.apart.len()), (6, 0), "{p:?}");
    assert!(p.legs.len() >= 5 && p.legs.len() <= 12, "{p:?}");
    let p = planned(&[[0.0, 0.0, 10.0, 10.0], [20.0, 0.0, 30.0, 10.0]], &[[1.0, 5.0], [29.0, 5.0]], &[[25.0, 9.0]]);
    assert_eq!((p.apart.len(), p.unserved.len()), (1, 0), "{p:?}");
}

fn boxed(min: Vec3, max: Vec3) -> Arc<crate::mesh::Mesh> {
    crate::build::shapes::box_(&min, &max).unwrap()
}

fn joined(all: &[Arc<crate::mesh::Mesh>]) -> Arc<crate::mesh::Mesh> {
    let mut b = crate::mesh::MeshBuilder::new(0, 0);
    for m in all {
        b.copy_faces(m, 0..m.faces());
    }
    b.finish(None)
}

/// Which of some places are inside a solid's pieces.
fn stops(m: &Arc<crate::mesh::Mesh>, at: &[Vec3]) -> Vec<bool> {
    let pieces = solid_pieces(m, crate::interior::costs::SOLID_FACES).unwrap();
    assert!(pieces.len() <= MOST_PIECES && pieces.iter().map(|p| p.faces()).sum::<u32>() <= 24, "{} pieces", pieces.len());
    at.iter().map(|p| pieces.iter().any(|m| crate::geometry::voids::is_inside_faces(m, p))).collect()
}

#[test]
fn an_arch_lets_people_under_it_and_a_ring_table_keeps_its_middle_open() {
    let arch = joined(&[boxed([0.0, 0.0, 0.0], [1.0, 1.0, 8.0]), boxed([9.0, 0.0, 0.0], [10.0, 1.0, 8.0]), boxed([0.0, 0.0, 8.0], [10.0, 1.0, 9.0])]);
    assert_eq!(stops(&arch, &[[5.0, 0.5, 3.0], [0.5, 0.5, 3.0], [9.5, 0.5, 3.0], [5.0, 0.5, 8.5]]), [false, true, true, true]);
    let ring = joined(&[
        boxed([-5.0, -5.0, 2.0], [-3.0, 5.0, 3.0]),
        boxed([3.0, -5.0, 2.0], [5.0, 5.0, 3.0]),
        boxed([-3.0, 3.0, 2.0], [3.0, 5.0, 3.0]),
        boxed([-3.0, -5.0, 2.0], [3.0, -3.0, 3.0]),
    ]);
    assert_eq!(stops(&ring, &[[0.0, 0.0, 2.5], [-4.0, 0.0, 2.5], [4.0, 0.0, 2.5], [0.0, 4.0, 2.5], [0.0, -4.0, 2.5]]), [false, true, true, true, true]);
}

#[test]
fn a_round_column_stays_within_ten_centimeters() {
    let m = crate::build::shapes::cylinder(&[0.0, 0.0, 5.0], 2.0, 10.0, Some(48.0), &crate::build::shapes::ShadingOpts::default()).unwrap();
    let round = |r: f64| (0..36).map(|i| f64::from(i) * 0.1745).map(|a| [r * a.cos(), r * a.sin(), 5.0]).collect::<Vec<Vec3>>();
    assert!(stops(&m, &round(1.98)).iter().all(|x| *x));
    assert!(!stops(&m, &round(2.0 + OUTWARD_FT)).iter().any(|x| *x));
}

#[test]
fn a_saved_route_keeps_its_single_doors_and_lifts() {
    use crate::companion::index::{read_companion, write_companion, ReadCompanionO};
    let text = r#"{"drydock":1,"probes":[{"name":"a","from":{"at":[0,0,0]},"to":{"at":[1,0,0]},"state":{"doors":"open","gear":"retracted","canUnlockDoors":true,"doorIs":{"12":"locked"},"liftAt":{"9":"Deck 1"}}}]}"#;
    let c = read_companion(text, &ReadCompanionO::default()).companion;
    let apart = c.probes[0].state.apart.unwrap();
    assert_eq!((apart.doors.get(&PartId(12)), apart.lifts.get(&PartId(9)).map(ToString::to_string)), (Some(&crate::companion::DoorIs::Locked), Some("Deck 1".to_owned())));
    let again = write_companion(&c, None);
    assert!(again.contains("doorIs") && again.contains("liftAt"), "{again}");
}

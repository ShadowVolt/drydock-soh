// SPDX-License-Identifier: MIT
//! Preview: the ship being designed, run by the game's own rules, a person walking through it, and its crew. OUTLINE.md beside this
//! file has the shared decisions of stage 1 (the one who walks), CREW.md those of stage 2 (the crew, and people drawn), STATIONS.md
//! those of stage 3 (the stations work), FLIGHT.md how the ship flies and the world it flies in, FIGHT.md
//! the fight with a target, VESSEL.md the target that has a crew and fights back, and PLANET.md the game's own land, coloring, air and
//! clouds.
//!
//! Nothing here changes a design: `finalized.rs` makes a copy, and everything after it only reads that.

pub mod given;

pub mod around;
pub mod asks;
pub mod attack;
pub mod body;
pub mod camera;
pub mod character;
pub mod cloud_noise;
pub mod crew;
pub mod doors;
pub mod duty;
pub mod fight;
pub mod figure;
pub mod finalized;
pub mod flight;
pub mod forces;
pub mod frames;
pub mod globe_map;
pub mod ground;
pub mod gunners;
pub mod helm;
pub mod instruments;
pub mod ladders;
pub mod land;
pub mod land_look;
pub mod lifts;
pub mod light;
pub mod mod_part_mesh;
pub mod mod_ship;
pub mod mod_tags;
pub mod mod_walk;
pub mod motion;
pub mod orders;
pub mod outside;
pub mod panels;
pub mod pilot;
pub mod player;
pub mod prompts;
pub mod recording;
pub mod run;
#[cfg(test)]
mod said;
pub mod seconds;
pub mod sees;
pub mod settle;
pub mod ship;
pub mod states;
pub mod stations;
pub mod tune;
pub mod turning;
pub mod vessel;
pub mod weather;
pub mod wish;
pub mod works;
pub mod world;

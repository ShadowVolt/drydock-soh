// SPDX-License-Identifier: MIT
//! The interior: rooms, links, lifts, crew paths. A record in the companion says what each is meant to be
//! (companion/types.rs, companion/rooms.rs); this makes the game's parts from it, keeps them right as rooms move, and leaves alone
//! what a person changed (build/room_owned.rs). OUTLINE.md beside this file has the shared decisions and who writes what.

#[macro_use]
pub mod given;

pub mod aboard;
pub mod arrange;
pub mod barrier_floor;
pub mod bays;
pub mod body_room;
pub mod canopy;
pub mod canopy_follow;
mod cells;
pub mod checks;
pub mod checks_curves;
pub mod checks_furnished;
pub mod checks_light;
pub mod checks_people;
pub mod checks_places;
pub mod checks_shape;
pub mod checks_links;
pub mod checks_ways;
mod columns;
pub mod contact;
pub mod contents;
pub mod copies;
mod copies_follow;
pub mod corridors;
pub mod costs;
pub(crate) mod cuts;
pub mod dim_fixes;
pub mod edges;
pub mod entrances;
pub mod extent;
mod filled;
pub mod fit;
pub mod floors;
pub mod follow;
pub mod gravity;
pub mod hands;
pub mod inside;
pub(crate) mod keep;
pub mod kept;
mod leaf;
pub mod lent;
pub mod lifts;
pub mod light;
pub mod links;
pub(crate) mod looks;
pub mod load;
pub mod make;
pub(crate) mod mirrored;
pub mod moves;
mod open_ends;
pub mod openings;
pub mod outer;
pub mod path_plan;
mod passage;
pub mod part_places;
pub mod paths;
pub mod place;
pub mod plan;
mod raise;
pub mod rename;
pub mod read;
mod route;
pub mod room_light;
pub mod routes;
pub mod room_cost;
pub(crate) mod room_hull;
pub mod runs;
pub mod saved_rooms;
pub mod save_room;
pub mod shape;
pub mod shared_walls;
mod sides;
pub mod players;
mod solid;
pub mod slabs;
pub mod solids;
mod split;
pub mod steps;
pub mod surfaces;
mod theirs;
pub mod twins;
pub mod uses;
pub mod void_rules;
pub mod walker;
pub(crate) mod winding;
pub mod work;
pub mod wrap_hull;
mod working_place;

#[cfg(test)]
pub(crate) mod proof;

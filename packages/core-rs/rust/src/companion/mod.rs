// SPDX-License-Identifier: MIT
//! What Drydock keeps next to a design that the .SoH file has no place for (companion/index.ts): the types here, and what
//! the document itself needs of them (drop.rs). The readers, the writers and the edits come with Units 1C-1 and 1C-2.

pub mod drop;
pub mod rec;
pub mod text;
pub mod types;

pub use rec::{IdMap, Rec, Text};
pub use types::*;
pub mod baked_light;
pub mod block;
pub mod body;
pub mod cursor;
pub mod doors;
pub mod drawings;
mod edits;
pub(crate) mod face_marks;
pub mod faces;
pub mod folding;
mod given;
pub mod game_textures;
pub mod groups;
pub mod guide;
pub mod hidden_faces;
pub mod ignored;
pub mod index;
pub mod inside;
pub mod layer_copy;
pub mod links;
pub mod new_part_type;
pub mod outline;
pub mod part_names;
pub mod placed_props;
pub mod prop_library;
pub mod references;
pub mod room_look;
pub mod rooms;
pub(crate) mod rooms_write;
pub mod shape_mask;
pub(crate) mod shown;
pub mod sketches;
pub mod surface;
pub mod surface_paint;
pub mod surface_sheets;
pub mod surface_trim;
pub mod surface_uv;
pub mod surface_uv_follow;
pub mod systems;

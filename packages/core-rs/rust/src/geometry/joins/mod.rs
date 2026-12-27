// SPDX-License-Identifier: MIT
//! How the solid parts of a ship meet: the lines where two of them cross, and what is wrong there. A part as a solid, with
//! what is inside and outside of it, is in solid.rs, and this is its one home: a section, a distance and a volume by part ask
//! there too. What a join check tells after an edit, and what it keeps, is checks/joins.rs.

pub mod cross;
pub mod drawn;
pub mod faults;
pub mod place;
pub mod solid;
#[cfg(test)]
mod tests;

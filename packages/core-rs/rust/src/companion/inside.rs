// SPDX-License-Identifier: MIT
//! Between an open design and the companion's text in its file (block.rs has the file's side). One place makes that text,
//! one reads it on opening, and one gives it back to a ship that lost it, each with the design at hand: what an open design
//! holds in its own columns and the file has no place for goes in at `text_of` and comes out at `take_in`.

use super::block::{block_of, design_end, read_block};
use super::cursor::with_cursor;
use super::drawings::forget_strangers;
use super::drop::drop_removed_parts;
use super::faces::{put_on, record_of, FacesFound};
use super::index::{ReadCompanionO, WriteCompanionOptions};
use super::{shown, text, Companion, MeshRef};
use crate::build::companion_rules::companion_stale_entries;
use crate::format::container::FileVersion;
use crate::format::design::{load_soh, save_soh, Design};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::view::object;
use crate::model::edit::{Budget, Command, Cx, Edit, State};
use crate::model::mat4::translation;
use crate::model::op_table::Side;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;

/// The companion's text for a design's file: of a save, of a recovery copy, and of the page's own copy when its worker is
/// lost. The copy on the PC is the save's. `d` is the design the text is written beside: its joined faces go in it.
pub fn text_of(d: &Arc<Design>, c: &Arc<Companion>, cursor: &Vec3, o: Option<&mut WriteCompanionOptions>) -> String {
    text::write_beside(&shown::recorded(d, &with_cursor(c, cursor)), record_of(d).as_ref(), o)
}

/// The companion's text for a design's final copy, which was moved by `by` feet: kept on the PC, since what goes to the game has none in it. The
/// texture list, the pictures, sketches and prop library stay the design's own, as the files they name would be two ships' then.
pub fn final_text(d: &Arc<Design>, c: &Arc<Companion>, by: &Vec3) -> Result<String, SohError> {
    let own = Companion { surface: None, library: None, props: None, references: Arc::default(), sketches: Arc::default(), unused: None, cursor: None, ..(**c).clone() };
    let mut s = State::new(d.clone(), Arc::new(own));
    if by.iter().any(|x| *x != 0.0) {
        let m = Value::List(translation(by).iter().map(|x| Value::Num(*x)).collect());
        let ask = object([("op", Value::Str("transformDesign".into())), ("args", Value::List(vec![m]))]);
        s = Command::one(Edit::read(ask, Side::Design, &mut Budget::default())?).run(&s, &mut Cx::default())?.state;
    }
    Ok(text_of(s.design(), s.companion(), &[0.0; 3], None))
}

/// A design with what its companion's text holds.
pub struct TakenIn {
    /// The design given, or one that differs from it in nothing its file would show.
    pub design: Arc<Design>,
    /// With the 3D cursor in it, as the text has it.
    pub companion: Arc<Companion>,
    /// False when the text couldn't be read: the companion is the empty one then.
    pub readable: bool,
    pub warnings: Vec<String>,
    /// The joined faces that another program's changes left none of: by mesh, how many.
    pub apart: Vec<(MeshRef, u32)>,
}

/// Reads a companion's text for a design just read from its file.
pub fn take_in(d: &Arc<Design>, whole: &str, o: &ReadCompanionO) -> TakenIn {
    let r = text::read(whole, o);
    let (design, found) = r.faces.map_or_else(|| (d.clone(), FacesFound::default()), |f| put_on(d, &f));
    TakenIn { companion: forget_strangers(&shown::compared(&design, &r.companion), &design), design, readable: r.readable, warnings: r.warnings, apart: found.apart }
}

// ------------------------------------------------------------------ a design that travels alone

/// A design's file with its joined faces behind it, for one that goes from place to place without its companion: a clip of
/// parts, a prop's part as a design last read it. The bytes of `save_soh` where it has none.
pub fn bytes_with_faces(d: &Arc<Design>, version: FileVersion) -> Result<Vec<u8>, SohError> {
    let mut out = save_soh(d, version)?;
    if let Some(r) = record_of(d) {
        out.extend(block_of(&text::write_beside(&Companion::default(), Some(&r), None), false)?);
    }
    Ok(out)
}

/// The design of such bytes, or of any design's file: with the joined faces its block has, whatever else is in it.
pub fn design_with_faces(file: &[u8]) -> Result<Arc<Design>, SohError> {
    with_faces_of(&load_soh(file)?, file)
}

/// `d`, just read from `file`, with the joined faces the file's block has.
pub fn with_faces_of(d: &Arc<Design>, file: &[u8]) -> Result<Arc<Design>, SohError> {
    let tail = design_end(file).and_then(|end| file.get(end as usize..));
    let text = tail.map(read_block).transpose()?.and_then(|b| b.1);
    let faces = text.and_then(|t| text::read(&t, &ReadCompanionO::default()).faces);
    Ok(faces.map_or_else(|| d.clone(), |f| put_on(d, &f).0))
}

/// What "Put them back" makes of a design.
pub struct PutBack {
    pub design: Arc<Design>,
    pub companion: Arc<Companion>,
    /// What the user is told: what was left out.
    pub notes: Vec<String>,
}

/// The companion of an earlier save given back to the design as it is now, in the place of the one it has. What belongs to
/// parts that are gone is left out, and counted. The document keeps its 3D cursor itself, so the text's is left too.
pub fn put_back(d: &Arc<Design>, whole: &str) -> Result<PutBack, SohError> {
    let r = take_in(d, whole, &ReadCompanionO::default());
    if !r.readable {
        return Err(SohError::new(r.warnings.into_iter().next().unwrap_or_default()));
    }
    let own = if r.companion.cursor.is_some() { Arc::new(Companion { cursor: None, ..(*r.companion).clone() }) } else { r.companion };
    let stale: Vec<_> = companion_stale_entries(&r.design, &own)?.into_iter().filter(|e| !e.missing.is_empty()).collect();
    let mut gone: Vec<PartId> = stale.iter().flat_map(|e| e.missing.iter().copied()).filter(|id| r.design.parts.held(*id).is_none()).collect();
    gone.sort_unstable();
    gone.dedup();
    let companion = super::ignored::drop_ignored_missing(&drop_removed_parts(&own, &gone, &[])?, &r.design);
    let mut notes = r.warnings;
    if !gone.is_empty() {
        notes.push(left_out(stale.len()));
    }
    Ok(PutBack { design: r.design, companion, notes })
}

/// A draft for the owner's text pass.
fn left_out(n: usize) -> String {
    if n == 1 { "1 entry was left out, because its part is no longer in the ship.".to_owned() } else { format!("{n} entries were left out, because their parts are no longer in the ship.") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::Text;
    use crate::format::build::box_faces;
    use crate::format::parts::PartBody;
    use crate::model::change::Who;
    use crate::model::document::DesignDocument;
    use crate::model::testing::{design, plain};

    /// The final copy's text keeps what is ignored and named, and moves with the copy; what belongs to files stays the design's.
    #[test]
    fn a_final_copys_text_goes_along_with_its_offset() {
        let mesh = Arc::new(plain(1, crate::format::part_types::MESH, 0x11, PartBody::List { mesh: box_faces(&[0.0; 3], &[1.0; 3]), suffix: [].into() }));
        let d = design(vec![mesh]);
        let ignored = r#"{ "drydock": 1, "names": { "1": "Bow" }, "hiddenFaces": { "1": [[[0, 0, 0], [1, 0, 0], [1, 1, 0]]] }, "ignored": [{ "check": "rooms-overlap", "weight": "shows" }] }"#;
        let c = text::read(ignored, &ReadCompanionO::default()).companion;
        let after = text::read(&final_text(&d, &c, &[0.5, 0.0, 0.0]).unwrap(), &ReadCompanionO::default()).companion;
        assert_eq!(after.ignored, c.ignored);
        assert!(after.names.contains_key(&PartId(1)));
        assert_eq!(after.hidden_faces[&PartId(1)][0][0], [0.5, 0.0, 0.0]);
    }

    #[test]
    fn put_back_is_one_step_and_leaves_out_the_notes_of_parts_that_are_gone() {
        let mesh = |id: u16| Arc::new(plain(id, crate::format::part_types::MESH, 0x11, PartBody::List { mesh: box_faces(&[0.0; 3], &[1.0; 3]), suffix: [].into() }));
        let d = design(vec![mesh(1), mesh(2)]);
        let name = |id: u16, s: &str| (PartId(id), Text::from(s));
        let had = Arc::new(Companion { names: Arc::new([name(1, "Bow"), name(9, "Fin")].into_iter().collect()), ..Companion::default() });
        let whole = text_of(&d, &had, &[1.0, 2.0, 3.0], None);
        let mut doc = DesignDocument::new(d.clone(), None).unwrap();
        let ask = crate::format::view::object([("op", Value::Str("putBackNotes".into())), ("args", Value::List(vec![Value::Str(whole)]))]);
        let edit = Edit::read(ask, Side::Companion, &mut Budget::default()).unwrap();
        let moved = doc.apply(&Command::one(edit), Who::default(), &mut Cx::default()).unwrap();
        assert_eq!(doc.companion().names.keys().copied().collect::<Vec<_>>(), [PartId(1)]);
        assert_eq!((doc.design().rev == d.rev, doc.cursor()), (true, [0.0; 3]));
        assert_eq!(moved.event.notes, [left_out(1)]);
        doc.undo().unwrap();
        assert!(doc.companion().names.is_empty());
        assert!(put_back(&d, "{\"drydock\": 2}").is_err());
    }
}

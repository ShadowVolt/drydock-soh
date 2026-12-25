// SPDX-License-Identifier: MIT
//! The companion inside the .SoH, for the hosts that read and write the files: the block behind a design's data
//! (companion/block.rs), and its text as the page makes it for itself. A host joins the two: the file is the design's bytes
//! as a save gives them, then the block.

use super::doc::FacesApart;
use super::save::file_version;
use super::{ops, On};
use crate::api::composed::load_design;
use crate::api::plain_out::{plain, plain_names};
use crate::companion::block::{block_of, design_end, read_block, with_places, without_places, BlockIs};
use crate::companion::index::{ReadCompanionO, WriteCompanionOptions};
use crate::boundary::{within_stop, Bound};
use crate::companion::inside::{bytes_with_faces, take_in, text_of, with_faces_of};
use crate::companion::Companion;
use crate::format::binary::Bytes;
use crate::format::design::Design;
use crate::ops::Ops;
use crate::vec3::Vec3;
use crate::wire::SohError;
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops, "inside.end" => end, "inside.read" => read, "inside.block" => block, "inside.withPlaces" => places, "inside.text" => text, "inside.beside" => beside, "inside.takeIn" => taken, "inside.bytes" => alone, "inside.design" => from_alone);
}

plain_names!(BlockIs);

/// A file's first bytes: ten are enough.
pub struct EndAsk {
    pub head: Bytes,
}
/// The bytes of a file from its design's end on.
pub struct ReadAsk {
    pub tail: Bytes,
}
pub struct ReadOut {
    pub is: BlockIs,
    /// The text as the file has it, with no place of a library outside the ship's folder; None for a block that isn't `read`.
    pub text: Option<String>,
}
pub struct BlockAsk {
    pub text: String,
    /// For a recovery copy: the text whole, with the libraries' places, and not compressed. A save's names no folder of the PC.
    pub recovery: bool,
}
/// The file's text, and the PC's copy of it.
pub struct PlacesAsk {
    pub text: String,
    pub copy: String,
}
/// The text a page makes when its worker is lost: a recovery copy's, of the design as the page has it.
pub struct TextAsk {
    pub on: On,
    pub cursor: Vec3,
    /// The layer files whose pixels no file on disk has.
    pub layers: Vec<String>,
}
pub struct TextOut {
    pub text: String,
    pub left_out: Vec<String>,
}
/// The text a save writes for a host that has the two halves and no document: the 3D cursor is the companion's own.
pub struct BesideAsk {
    pub design: Arc<Design>,
    pub companion: Arc<Companion>,
}
/// A design read from its file, and its companion's text: for what is read beside the open document, a prop library say.
pub struct TakeInAsk {
    pub design: Arc<Design>,
    pub text: String,
}
pub struct TakeInOut {
    pub design: Arc<Design>,
    pub companion: Arc<Companion>,
    pub readable: bool,
    pub warnings: Vec<String>,
    pub faces_apart: Vec<FacesApart>,
}
/// A design that goes somewhere as bytes without its companion: a clip, or the ship as a worker is asked of it.
pub struct BytesAsk {
    pub design: Arc<Design>,
    /// A file version: 1 plain, 2 compressed.
    pub version: u8,
}
pub struct DesignAsk {
    pub bytes: Bytes,
}
plain! {
    BesideAsk { design, companion }
    TakeInAsk { design, text }
    TakeInOut { design, companion, readable, warnings, faces_apart }
    BytesAsk { design, version }
    DesignAsk { bytes }
    EndAsk { head }
    ReadAsk { tail }
    ReadOut { is, text }
    BlockAsk { text, recovery }
    PlacesAsk { text, copy }
    TextAsk { on, cursor, layers }
    TextOut { text, left_out }
}

/// Where a file's design ends; None for what is no design's file.
pub fn end(a: EndAsk) -> Result<Option<u32>, SohError> {
    Ok(design_end(&a.head))
}

pub fn read(a: ReadAsk) -> Result<ReadOut, SohError> {
    let (is, text) = read_block(&a.tail)?;
    Ok(ReadOut { is, text })
}

pub fn block(a: BlockAsk) -> Result<Bytes, SohError> {
    let text = if a.recovery { a.text } else { without_places(&a.text)? };
    Ok(block_of(&text, a.recovery)?.into())
}

pub fn places(a: PlacesAsk) -> Result<String, SohError> {
    with_places(&a.text, &a.copy)
}

pub fn text(a: TextAsk) -> Result<TextOut, SohError> {
    let mut o = recovery_options(a.layers);
    let text = text_of(a.on.0.design(), a.on.0.companion(), &a.cursor, Some(&mut o));
    Ok(TextOut { text, left_out: left_out(o) })
}

pub fn beside(a: BesideAsk) -> Result<String, SohError> {
    Ok(text_of(&a.design, &a.companion, &a.companion.cursor.unwrap_or_default(), None))
}

pub fn taken(a: TakeInAsk) -> Result<TakeInOut, SohError> {
    let t = take_in(&a.design, &a.text, &ReadCompanionO::default());
    Ok(TakeInOut { design: t.design, companion: t.companion, readable: t.readable, warnings: t.warnings, faces_apart: FacesApart::of(&t.apart) })
}

/// A design's file with its joined faces behind it; the file as it is where it has none.
pub fn alone(a: BytesAsk) -> Result<Bytes, SohError> {
    Ok(bytes_with_faces(&a.design, file_version(a.version)?)?.into())
}

/// The design of such bytes, or of any design's file; refused in `loadDesign`'s words.
pub fn from_alone(a: DesignAsk) -> Result<Arc<Design>, SohError> {
    let _stop = Bound::stop();
    let d = with_faces_of(&load_design(&a.bytes)?, &a.bytes)?;
    within_stop()?;
    Ok(d)
}

/// How a recovery copy's text is written: with the unsaved images and the paint of `layers` in it.
pub(super) fn recovery_options(layers: Vec<String>) -> WriteCompanionOptions {
    WriteCompanionOptions { unsaved: true, recovery: true, layers: Some(layers), warnings: None, left_out: Some(vec![]) }
}
pub(super) fn left_out(o: WriteCompanionOptions) -> Vec<String> {
    o.left_out.unwrap_or_default().iter().map(|l| l.name().to_owned()).collect()
}

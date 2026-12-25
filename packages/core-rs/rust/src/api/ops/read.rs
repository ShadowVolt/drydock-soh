// SPDX-License-Identifier: MIT
//! What stands behind the TypeScript objects of a design and a companion (core-rs/src/api/design.ts, companion.ts): their
//! fields, asked for when they are read, and the handles themselves.

use super::doc::{Sent, StateOut};
use super::mirror::companion_sent;
use super::{ops, Kept, On};
use crate::api::edits_in::{read_edit, read_edits};
use crate::api::option_bags::{check_bag, TEXTURE_OPTION_FIELDS};
use crate::api::plain::{self, must_be};
use crate::api::plain_companion::Js;
use crate::api::plain_in::{field, int, map, opt, raw};
use crate::api::plain_out::{by_handle, plain, Plain};
use crate::build::finalize::{finalize_pass, FinalizeOptions, FinalizeStepKind};
use crate::companion::surface_paint::stack_at;
use crate::companion::{changed_keys, empty_companion, Companion, Raster, Rec, SurfaceEntry, Text, TextureSource};
use crate::format::binary::Bytes;
use crate::format::design::Design;
use crate::format::header::{head_rest, Slot};
use crate::format::parts::{Part, PartBody, PartId, PartKind};
use crate::format::view::{self, num, object, text};
use crate::handles;
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::edit::{share_budget, Budget, Command};
use crate::model::op_table::Side;
use crate::ops::Ops;
use crate::texture::paint::flatten::{stack_tile_drawer, stack_trouble, LaidLayer, StackTileDrawerO, TileDrawer};
use crate::wire::{SohError, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub fn register(ops: &mut Ops) {
    ops!(ops,
        "read.state" => state,
        "read.head" => head,
        "read.parts" => parts,
        "read.part" => part,
        "read.faces" => faces,
        "read.companion" => companion,
        "read.headRest" => head_bytes,
        "read.image" => image,
        "read.empty" => empty,
        "read.command" => command,
        "read.budget" => budget,
        "read.give" => give,
        "read.stack" => stack,
        "read.stackTile" => stack_tile,
        "read.stackDrop" => stack_drop,
        "read.finalize" => finalize,
        "read.textureOptions" => texture_options,
        "handles.drop" => drop_all,
        "handles.count" => count,
    );
}

pub struct OnlyOn {
    pub on: On,
}
pub struct DesignAsk {
    pub design: Arc<Design>,
}
pub struct PartAsk {
    pub design: Arc<Design>,
    /// Its place in the list, not its id.
    pub index: u32,
}
/// What the objects of the parts are made from, a column each, in file order.
pub struct PartsOut {
    pub id: Arc<[u16]>,
    pub ty: Arc<[u8]>,
    /// 0 list, 1 quad, 2 state, 3 path.
    pub kind: Arc<[u8]>,
    /// The part's `Rev`: the same number, the same object.
    pub rev: Arc<[f64]>,
    /// The `Rev` of its faces' mesh, 0 for a part with no faces of its own: the same number, the same `faces`.
    pub mesh: Arc<[f64]>,
    /// Which of the fields that may be missing it has: 1 storedType, 2 readVersion.
    pub has: Arc<[u8]>,
}
pub struct ImageAsk {
    pub design: Arc<Design>,
    pub slot: u32,
}
pub struct CompanionAsk {
    pub companion: Arc<Companion>,
    /// Companions whose sections the caller has: only what differs from the nearest is given.
    pub have: Vec<Arc<Companion>>,
}
pub struct CompanionOut {
    /// The one of `have` with the most sections in common, the first of several; None when there is none: then what is
    /// given is what differs from the empty companion.
    pub base: Option<u32>,
    /// `mirror.diff`'s of the two, with no patch.
    pub sent: Sent,
    /// The layer files and the unsaved images, each in the order the companion has them: what differs doesn't say it.
    pub files: Vec<Text>,
    pub images: Vec<Text>,
}
pub struct CommandAsk {
    pub edits: Vec<Value>,
    pub companion: Option<Value>,
    pub label: Option<String>,
    /// One design edit alone, refused in its own words.
    pub one: bool,
}
pub struct CommandOut {
    pub label: String,
}
pub struct BudgetAsk {
    pub shared: bool,
    /// Triangles that count as built already: for a test, which could not build millions.
    pub spent: Option<f64>,
}
pub struct StackAsk {
    pub design: Arc<Design>,
    pub companion: Arc<Companion>,
    pub texture: Text,
    /// By layer id `{ mask?, fill? }`, worked out elsewhere (laidLayers): the bytes, or the number they were given under.
    pub laid: Option<Value>,
    /// The layer files' pixels in place of the companion's, by the number they were given under.
    pub pixels: Option<Value>,
}
pub struct GiveAsk {
    /// `[number, pixels]`: a layer file's (`Raster`), or a laid-out mask's or gradient's bytes.
    pub give: Vec<Value>,
    /// The numbers whose pixels no ask will name again.
    pub back: Vec<u32>,
}
pub struct TileAsk {
    pub drawer: u32,
    pub tile: u32,
}
pub struct DrawerAsk {
    pub drawer: u32,
}
pub struct FinalizeAsk {
    pub design: Arc<Design>,
    pub accept: Vec<String>,
    /// 'start' or 'search'.
    pub until: String,
}
pub struct TextureAsk {
    pub kind: Value,
    pub opts: Value,
}
pub struct DropAsk {
    pub handles: Vec<Kept>,
}
plain! {
    OnlyOn { on }
    DesignAsk { design }
    PartAsk { design, index }
    PartsOut { id, ty, kind, rev, mesh, has }
    ImageAsk { design, slot }
    CompanionOut { base, sent, files, images }
    CommandAsk { edits, companion, label, one }
    CommandOut { label }
    BudgetAsk { shared, spent[?] }
    StackAsk { design, companion, texture, laid, pixels }
    GiveAsk { give, back }
    TileAsk { drawer, tile }
    DrawerAsk { drawer }
    FinalizeAsk { design, accept, until }
    TextureAsk { kind, opts }
    CompanionAsk { companion, have }
    DropAsk { handles }
}

pub fn state(a: OnlyOn) -> Result<StateOut, SohError> {
    Ok(StateOut::of(&a.on.0))
}

/// The design's own fields, but for its header's bytes and its images, which are asked for on their own: an image is its
/// `Png`'s number here (0 for none), and the parts are their list's.
pub fn head(a: DesignAsk) -> Result<Value, SohError> {
    let h = &a.design.head;
    let slot = |s: &Slot| {
        let image = s.image.as_ref().map_or(0.0, |i| i.png.rev.as_number());
        object([("texLibId", num(s.tex_lib_id)), ("image", num(image)), ("imageName", view::qstr(&s.name))])
    };
    Ok(object([
        ("designType", num(h.design_type as u8)),
        ("id", num(h.id)),
        ("name", view::qstr(&h.name)),
        ("archId", num(h.arch_id)),
        ("archName", view::qstr(&h.arch_name)),
        ("verState", num(h.header.ver_state)),
        ("typeVersion", num(h.type_version)),
        ("pre", h.pre.out()),
        ("tail", h.tail.out()),
        ("slots", Value::List(h.header.slots.iter().map(slot).collect())),
        ("parts", num(a.design.parts.rev().as_number())),
    ]))
}

/// The api's `Design.headRest`.
pub fn head_bytes(a: DesignAsk) -> Result<Bytes, SohError> {
    Ok(head_rest(&a.design.head.header).into())
}

/// A palette slot's image as stored; None for a slot with none.
pub fn image(a: ImageAsk) -> Result<Option<Bytes>, SohError> {
    let slot = a.design.head.header.slots.get(a.slot as usize).ok_or_else(|| SohError::arg(format!("there is no palette slot {}", a.slot)))?;
    Ok(slot.image.as_ref().map(|i| i.png.bytes[..].into()))
}

/// The companion of a design that has none, the one object of this instance.
pub fn empty(_: ()) -> Result<Arc<Companion>, SohError> {
    Ok(empty_companion())
}

/// The mesh of a part's own faces. A state part's are in its body, by state, and a path has none.
fn own_mesh(p: &Part) -> Option<&Arc<Mesh>> {
    match &p.body {
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => Some(mesh),
        PartBody::State(_) | PartBody::Path(_) => None,
    }
}

fn part_at(a: &PartAsk) -> Result<&Arc<Part>, SohError> {
    let parts = &a.design.parts;
    parts.get(a.index as usize).ok_or_else(|| SohError::arg(format!("there is no part at place {} of {}", a.index, parts.len())))
}

pub fn parts(a: DesignAsk) -> Result<PartsOut, SohError> {
    let all = &a.design.parts;
    let kind = |p: &Arc<Part>| match p.kind() {
        PartKind::List => 0,
        PartKind::Quad => 1,
        PartKind::State => 2,
        PartKind::Path => 3,
    };
    Ok(PartsOut {
        id: all.iter().map(|p| p.id.0).collect(),
        ty: all.iter().map(|p| p.ty).collect(),
        kind: all.iter().map(kind).collect(),
        rev: all.iter().map(|p| p.rev.as_number()).collect(),
        mesh: all.iter().map(|p| own_mesh(p).map_or(0.0, |m| m.rev.as_number())).collect(),
        has: all.iter().map(|p| u8::from(p.stored_ty.is_some()) | u8::from(p.read_version.is_some()) << 1).collect(),
    })
}

/// A part's fields but `faces`, as the api's `Part` has them.
pub fn part(a: PartAsk) -> Result<Value, SohError> {
    let p = part_at(&a)?;
    // The faces are asked for on their own, so none are made here.
    let none = || MeshBuilder::new(0, 0).finish(None);
    let body = match &p.body {
        PartBody::List { suffix, .. } => PartBody::List { mesh: none(), suffix: suffix.clone() },
        PartBody::Quad { suffix, .. } => PartBody::Quad { mesh: none(), suffix: suffix.clone() },
        body => body.clone(),
    };
    let bare = Part { rev: p.rev, id: p.id, ty: p.ty, stored_ty: p.stored_ty, read_version: p.read_version, header: p.header.clone(), body, memo: OnceLock::new() };
    let mut out = view::part(&bare)?;
    if let Value::Obj(m) = &mut out {
        m.insert("faces".to_owned(), Value::Undef);
    }
    Ok(out)
}

/// The part's faces, as the api's `Face[]`.
pub fn faces(a: PartAsk) -> Result<Value, SohError> {
    Ok(own_mesh(part_at(&a)?).map_or_else(|| Value::List(vec![]), |m| by_handle(|| view::faces(m))))
}

/// The companion as what differs from the nearest one the caller has, so that what they share, a layer's tiles too, stays
/// the same object there.
pub fn companion(a: CompanionAsk) -> Result<CompanionOut, SohError> {
    let near = a.have.iter().enumerate().min_by_key(|(_, h)| changed_keys(h, &a.companion).len());
    let sent = companion_sent(near.map_or(&empty_companion(), |(_, h)| h), &a.companion)?;
    let s = a.companion.surface.as_ref();
    let files = s.and_then(|s| s.pixels.as_ref()).iter().flat_map(|p| p.iter()).map(|(f, _)| f.clone()).collect();
    let images = s.and_then(|s| s.unsaved.as_ref()).iter().flat_map(|u| u.iter()).map(|(f, _)| f.clone()).collect();
    Ok(CompanionOut { base: near.map(|(i, _)| i as u32), sent, files, images })
}

// ------------------------------------------------------------------ edits read and not run

/// Checks edits as `doc.edit` reads them and gives the name of their step. It spends no shared budget: the edit that runs
/// after it does.
pub fn command(a: CommandAsk) -> Result<CommandOut, SohError> {
    let own = || Budget::default();
    let then = a.companion.map(|e| read_edit(&e, Side::Companion, &mut own())).transpose()?;
    let cmd = match (&a.edits[..], then) {
        ([e], _) if a.one => Command::one(read_edit(e, Side::Design, &mut own())?),
        ([], Some(e)) => Command::one(e),
        (edits, _) => Command::list(read_edits(edits, &mut own())?, a.label.clone().unwrap_or_default())?,
    };
    let given = a.label.filter(|l| !l.is_empty());
    Ok(CommandOut { label: given.unwrap_or_else(|| cmd.label()) })
}

pub fn budget(a: BudgetAsk) -> Result<(), SohError> {
    share_budget(a.shared, a.spent.unwrap_or(0.0));
    Ok(())
}

// ------------------------------------------------------------------ a paint stack, a tile at a time

thread_local! {
    /// The drawers kept, by number, and the last number given.
    static DRAWERS: RefCell<(u32, HashMap<u32, TileDrawer<'static>>)> = RefCell::default();
    /// Pixels the caller has shown here that are in no companion of this instance, by the number it gave each.
    static GIVEN: RefCell<HashMap<u32, Given>> = RefCell::default();
}

#[derive(Clone)]
enum Given {
    Layer(Arc<Raster>),
    Laid(Arc<Vec<u8>>),
}

/// Keeps pixels for the drawers to come: a moving slider asks for one at every move, of the same layers, which then cross
/// once and are held once.
pub fn give(a: GiveAsk) -> Result<(), SohError> {
    let one = |x: &Value| {
        let Value::List(x) = x else { return Err(SohError::arg("give is a list of [number, pixels]")) };
        let [n, v] = &x[..] else { return Err(SohError::arg("give is a list of [number, pixels]")) };
        let v = if let Value::Bytes(b) = v { Given::Laid(Arc::new(b.to_vec())) } else { Given::Layer(Arc::new(Raster::of(v)?)) };
        Ok((int::<u32>(n)?, v))
    };
    let new = a.give.iter().map(one).collect::<Result<Vec<_>, SohError>>()?;
    let gone: Vec<Given> = GIVEN.with_borrow_mut(|all| {
        let gone = a.back.iter().filter_map(|n| all.remove(n)).collect();
        all.extend(new);
        gone
    });
    drop(gone);
    Ok(())
}

fn given(v: &Value) -> Result<Given, SohError> {
    let n = int::<u32>(v)?;
    GIVEN.with_borrow(|all| all.get(&n).cloned()).ok_or_else(|| SohError::arg(format!("no pixels were given under the number {n}")))
}

/// `c`'s texture list with these pixels in place of its own.
fn with_given(c: &Companion, pixels: &Value) -> Result<Option<Arc<SurfaceEntry>>, SohError> {
    let Some(e) = &c.surface else { return Ok(None) };
    let mut all = Rec::new();
    for (file, n) in map(pixels)?.iter() {
        let Given::Layer(r) = given(n)? else { return Err(SohError::arg(format!("the pixels given for {file} are no layer's"))) };
        all.insert(file.clone(), r);
    }
    Ok(Some(Arc::new(SurfaceEntry { pixels: Some(Arc::new(all)), ..(**e).clone() })))
}

/// A drawer of a texture's layers, kept until `read.stackDrop`; or why they can't be drawn, as the end of a sentence.
pub fn stack(a: StackAsk) -> Result<Value, SohError> {
    let no = |why: String| Ok(object([("why", text(why))]));
    let entry = a.pixels.as_ref().map_or_else(|| Ok(a.companion.surface.clone()), |p| with_given(&a.companion, p))?;
    let Some((entry, t)) = entry.as_ref().and_then(|e| Some((e, e.textures.iter().find(|t| t.id == a.texture)?))) else { return no("the texture isn't in the list".to_owned()) };
    let TextureSource::Stack(id) = &t.source else { return no("it isn't painted in layers".to_owned()) };
    let id = id.to_string();
    if let Some(why) = stack_trouble(entry, &id) {
        return no(why);
    }
    let texels = stack_at(entry, &id.as_str().into()).map_or(0, |s| usize::from(s.size[0]) * usize::from(s.size[1]));
    let laid = a.laid.as_ref().map(|v| laid_in(v, texels)).transpose()?;
    let Some(d) = stack_tile_drawer(entry, &id, &StackTileDrawerO { design: Some(a.design), laid })? else { return no("its layers can't be drawn".to_owned()) };
    let size = [("w", num(d.w)), ("h", num(d.h)), ("count", num(d.count))];
    let n = DRAWERS.with_borrow_mut(|(last, all)| {
        *last += 1;
        all.insert(*last, d);
        *last
    });
    Ok(object([("why", Value::Null), ("drawer", num(n))].into_iter().chain(size)))
}

fn laid_in(v: &Value, texels: usize) -> Result<JsMap<String, LaidLayer>, SohError> {
    let mut out = JsMap::new();
    for (id, l) in map(v)?.iter() {
        let l = map(l)?;
        let bytes = |v: &Value| match v {
            Value::Num(_) => match given(v)? {
                Given::Laid(b) => Ok(b),
                Given::Layer(_) => Err(SohError::arg(format!("what was given for the layer {id} is a layer's pixels"))),
            },
            v => raw(v).map(|b| Arc::new(b.to_vec())),
        };
        let part = |k: &str, size: usize| match opt(field(l, k), bytes)? {
            Some(b) if b.len() != texels * size => Err(SohError::arg(format!("the {k} of the layer {id} isn't of its texture's size"))),
            b => Ok(b),
        };
        out.set(id.to_string(), LaidLayer { mask: part("mask", 1)?, fill: part("fill", 4)? });
    }
    Ok(out)
}

pub fn stack_tile(a: TileAsk) -> Result<Bytes, SohError> {
    DRAWERS.with_borrow(|(_, all)| match all.get(&a.drawer) {
        Some(d) if f64::from(a.tile) < d.count => Ok((d.draw)(a.tile).into()),
        Some(d) => Err(SohError::arg(format!("there is no tile {} of {}", a.tile, d.count))),
        None => Err(SohError::arg(format!("no drawer has the number {}", a.drawer))),
    })
}

/// One that isn't there is no fault.
pub fn stack_drop(a: DrawerAsk) -> Result<(), SohError> {
    let gone = DRAWERS.with_borrow_mut(|(_, all)| all.remove(&a.drawer));
    drop(gone);
    Ok(())
}

// ------------------------------------------------------------------ finalize and generateTexture, in part

/// Runs the finalize pass up to its first step, or to its framework step, and stops there: what it found so far (the first
/// check, the volume search) is kept with the design, so the whole pass after it doesn't do that again. False when the pass
/// came to its end before, refused.
pub fn finalize(a: FinalizeAsk) -> Result<bool, SohError> {
    let past_search = match &a.until[..] {
        "start" => false,
        "search" => true,
        u => return Err(SohError::arg(format!("read.finalize goes until 'start' or 'search', not {u}"))),
    };
    let o = FinalizeOptions { accept: a.accept, notes: vec![], check: None };
    match finalize_pass(&a.design, &o, &mut |s| past_search && s.kind != FinalizeStepKind::Framework) {
        Ok(_) => Ok(false),
        Err(e) if e.kind == "Stopped" => Ok(true),
        Err(e) => Err(e),
    }
}

/// generateTexture's checks of its arguments, in its words, and nothing drawn.
pub fn texture_options(a: TextureAsk) -> Result<(), SohError> {
    const F: &str = "generateTexture";
    let kind = if let Value::Str(k) = &a.kind { TEXTURE_OPTION_FIELDS.iter().find(|(n, _)| n == k) } else { None };
    let Some((kind, fields)) = kind else {
        return Err(must_be(&format!("{F}: kind"), &format!("one of {}", TEXTURE_OPTION_FIELDS.iter().map(|k| k.0).collect::<Vec<_>>().join(", "))));
    };
    let none = Map::new();
    let opts = if matches!(a.opts, Value::Undef | Value::Null) { &none } else { plain::object(&a.opts, &format!("{F}: opts"))? };
    check_bag(F, kind, fields, opts)
}

/// Lets things go, whatever their kind. One that is closed already is an ArgError, and the others go all the same.
pub fn drop_all(a: DropAsk) -> Result<(), SohError> {
    let mut wrong = Ok(());
    for h in &a.handles {
        wrong = wrong.and(handles::close(&h.0));
    }
    wrong
}

/// How many designs, states, documents and companions are kept.
pub fn count(_: ()) -> Result<[u32; 4], SohError> {
    Ok(handles::count())
}

/// The place in the list of the part an id names.
pub fn index_of(d: &Design, id: PartId) -> Option<u32> {
    d.parts.place_of(id)
}

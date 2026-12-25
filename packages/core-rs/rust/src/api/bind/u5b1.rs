// SPDX-License-Identifier: MIT
//! Unit 5B-1's bindings (see harness.rs), and two ops beside them: `harness.giveFile`, by which the harness gives the bundled
//! files as a host does, and `harness.scene`, a whole scene.

use super::Bindings;
use super::format::{at, each, field, flag, int, list, map, opt, raw, word, wrong, Res};
use crate::api::plain_out::{arg, plain, plain_names, Plain};
use super::{num as number, vec3};
use crate::companion::DesignState;
use crate::format::binary::QColor;
use crate::format::parts::{Part, PartId, StateId};
use crate::format::view::{bytes, faces, num, nums, object, or_null, or_undef, text};
use crate::js::json::Map;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::args::FromValue;
use crate::ops::Ops;
use crate::render::effect_clock::{self as clock, EffectClock, EffectDesign, EffectState};
use crate::render::icon_parts::{self as icons, IconParts};
use crate::render::library::{self, Bundled, TextureLibrary};
use crate::render::lighting::{self as light, Fragment, Lights, Look, PointLight, Sun};
use crate::render::own_image::{self, IconPartsOption, OwnPicture, OwnTextureImageOpts};
use crate::render::own_textures::{self as own, MissingWhat, OwnTexture, ShownEmpire, SketchTextureResult};
use crate::render::sampler::{self, SlotLibrary, SlotSource, Texture};
use crate::render::scene::{self, layers, DoorsShown, DrawGroup, LightSet, Scene, SceneOptions, SketchMissWhyWhy, Sprite};
use crate::render::theme::{self, ThemeColors, DEFAULT_THEME, THEME_NAMES};
use crate::render::{commodity_icons, library_files, picture_files, single_user, textures};
use crate::texture::font::{give_font, FontChoice};
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;

plain_names!(Look, EffectState, IconParts, MissingWhat, SketchMissWhyWhy);
plain! {
    EffectClock { step, rand }
}

// ------------------------------------------------------------------ textures

fn flag_or_undef(b: bool) -> Value {
    if b { Value::Bool(true) } else { Value::Undef }
}
fn texture(t: &Texture) -> Value {
    object([
        ("w", num(t.w)),
        ("h", num(t.h)),
        ("px", bytes(&t.px)),
        ("avg", nums(&t.avg)),
        ("cut", Value::Bool(t.cut)),
        ("clampU", flag_or_undef(t.clamp_u)),
        ("clampV", flag_or_undef(t.clamp_v)),
        ("noMips", flag_or_undef(t.no_mips)),
    ])
}
fn texture_or_null(t: Option<Arc<Texture>>) -> Value {
    or_null(t, |t| texture(&t))
}
fn texture_at(a: &[Value], i: usize) -> Res<Texture> {
    let m = map(at(a, i))?;
    let on = |k: &str| -> Res<bool> { Ok(opt(field(m, k), flag)?.unwrap_or(false)) };
    let mut t = sampler::from_rgba(int(field(m, "w"))?, int(field(m, "h"))?, raw(field(m, "px"))?.to_vec());
    (t.clamp_u, t.clamp_v, t.no_mips) = (on("clampU")?, on("clampV")?, on("noMips")?);
    Ok(t)
}
/// What a texel goes into: the array given, as the kind it is.
fn write(to: &mut Value, doubles: &[f64], floats: &[f32]) -> Res<Value> {
    *to = match to {
        Value::F32s(_) => Value::F32s(floats.into()),
        _ => nums(doubles),
    };
    Ok(Value::Undef)
}
fn sample(a: &mut [Value]) -> Res<Value> {
    let q = sampler::sample(&texture_at(a, 0)?, number(a, 1)?, number(a, 2)?);
    write(&mut a[3], &q, &q.map(|x| x as f32))
}
fn sample_filtered(a: &mut [Value]) -> Res<Value> {
    let (t, u, v, lod) = (texture_at(a, 0)?, number(a, 1)?, number(a, 2)?, number(a, 3)?);
    write(&mut a[4], &sampler::sample_filtered(&t, u, v, lod), &sampler::sample_filtered_f32(&t, u, v, lod))
}
fn library_value(l: &SlotLibrary) -> Value {
    object([("kind", text("library")), ("id", num(l.id)), ("plate", Value::Bool(l.plate))])
}
fn sources(all: &[SlotSource]) -> Value {
    let one = |s: &SlotSource| match s {
        SlotSource::Image { slot, fallback } => object([("kind", text("image")), ("slot", num(*slot)), ("fallback", library_value(fallback))]),
        SlotSource::Library(l) => library_value(l),
        SlotSource::None => object([("kind", text("none"))]),
    };
    Value::List(all.iter().map(one).collect())
}
fn slot_textures(a: &mut [Value]) -> Res<Value> {
    let t = sampler::slot_textures(&arg(a, 0)?, arg(a, 1)?);
    Ok(object([
        ("slots", Value::List(t.slots.iter().map(|t| texture(t)).collect())),
        ("atlas", t.atlas.out()),
        ("libraryMissing", Value::Bool(t.library_missing)),
        ("undecoded", t.undecoded.out()),
        ("overTotal", t.over_total.out()),
        ("sources", sources(&t.sources)),
    ]))
}
pub fn library_texture_image(a: &mut [Value]) -> Res<Value> {
    let t = sampler::library_texture_image(int(at(a, 0))?, raw(at(a, 1))?, arg(a, 2)?)?;
    Ok(object([
        ("id", num(t.id)),
        ("shownId", num(t.shown_id)),
        ("w", num(t.w)),
        ("h", num(t.h)),
        ("px", bytes(&t.px)),
        ("level", num(t.level as f64)),
        ("wrapV", text(t.wrap_v.name())),
    ]))
}
fn mip_levels(a: &mut [Value]) -> Res<Value> {
    let t = texture_at(a, 0)?;
    let level = |l: &sampler::Level| object([("w", num(l.w)), ("h", num(l.h)), ("px", bytes(&l.px))]);
    Ok(Value::List(sampler::mip_levels(&t).iter().map(level).collect()))
}
pub fn library_texture_rule(a: &mut [Value]) -> Res<Value> {
    let r = library::library_texture_rule(int(at(a, 0))?);
    Ok(object([("shownId", num(r.shown_id)), ("wrapV", text(r.wrap_v.name())), ("mipmaps", Value::Bool(r.mipmaps)), ("clearAtOrBelow", or_null(r.clear_at_or_below, num))]))
}
fn effect_design(v: &Value) -> Res<EffectDesign> {
    Ok(EffectDesign { aerial_platform: opt(v, |v| opt(field(map(v)?, "aerialPlatform"), flag))?.flatten() })
}

// ------------------------------------------------------------------ lights and colors

pub fn color(c: &Vec3) -> Value {
    nums(c)
}
pub fn sun(s: &Sun) -> Value {
    object([("pos", nums(&s.pos)), ("colour", color(&s.color)), ("attenuation", num(s.attenuation)), ("radius", num(s.radius))])
}
fn lamp(p: &PointLight) -> Value {
    object([
        ("pos", nums(&p.pos)),
        ("colour", color(&p.color)),
        ("kL", num(p.k_l)),
        ("kQ", num(p.k_q)),
        ("cosOuter", num(p.cos_outer)),
        ("cosInner", num(p.cos_inner)),
        ("dir", nums(&p.dir)),
    ])
}
fn lights(l: &Lights) -> Value {
    object([
        ("suns", Value::List(l.suns.iter().map(sun).collect())),
        ("points", Value::List(l.points.iter().map(lamp).collect())),
        ("ambient", color(&l.ambient)),
        ("up", nums(&l.up)),
        ("upIsEye", or_undef(l.up_is_eye, Value::Bool)),
    ])
}
fn read<T: Plain>(m: &Map, k: &str) -> Res<T> {
    T::read(field(m, k))
}
fn lights_at(a: &[Value], i: usize) -> Res<Lights> {
    let m = map(at(a, i))?;
    let sun = |v: &Value| {
        let m = map(v)?;
        Ok(Sun { pos: read(m, "pos")?, color: read(m, "colour")?, attenuation: read(m, "attenuation")?, radius: read(m, "radius")? })
    };
    let lamp = |v: &Value| {
        let m = map(v)?;
        Ok(PointLight { pos: read(m, "pos")?, color: read(m, "colour")?, k_l: read(m, "kL")?, k_q: read(m, "kQ")?, cos_outer: read(m, "cosOuter")?, cos_inner: read(m, "cosInner")?, dir: read(m, "dir")? })
    };
    Ok(Lights { suns: each(field(m, "suns"), sun)?, points: each(field(m, "points"), lamp)?, ambient: read(m, "ambient")?, up: read(m, "up")?, up_is_eye: read(m, "upIsEye")? })
}
fn compute_lighting(a: &mut [Value]) -> Res<Value> {
    let p = |i: usize| -> Res<Vec3> { Ok([number(a, i)?, number(a, i + 1)?, number(a, i + 2)?]) };
    let q = light::compute_lighting(&lights_at(a, 0)?, number(a, 1)?, number(a, 2)?, &p(3)?, &p(6)?, &p(9)?);
    write(&mut a[12], &q, &q.map(|x| x as f32))
}
fn singles<const N: usize>(v: &Value) -> Res<[f32; N]> {
    match v {
        Value::F32s(l) => <[f32; N]>::try_from(&l[..]).or_else(|_| wrong("as many floats")),
        _ => wrong("a Float32Array"),
    }
}
fn shade_fragment(a: &mut [Value]) -> Res<Value> {
    let m = map(at(a, 0))?;
    let f = Fragment {
        texel: singles(field(m, "texel"))?,
        paint: read(m, "paint")?,
        color: singles(field(m, "colour"))?,
        opacity: read(m, "opacity")?,
        glow: read(m, "glow")?,
        effect: opt(field(m, "effect"), singles)?,
        intensity: read(m, "intensity")?,
    };
    let mut out = singles::<4>(at(a, 1))?;
    let shown = light::shade_fragment(&f, &mut out);
    a[1] = Value::F32s(out[..].into());
    Ok(Value::Bool(shown))
}
fn named_numbers(all: &[(&str, f64)]) -> Value {
    let mut m = Map::new();
    for (k, v) in all {
        m.insert((*k).to_owned(), num(*v));
    }
    Value::Obj(m)
}
fn names(all: &[&str]) -> Value {
    Value::List(all.iter().map(|s| text(*s)).collect())
}
fn default_theme() -> Value {
    let mut m = Map::new();
    for (k, c) in THEME_NAMES.iter().zip(&DEFAULT_THEME) {
        m.insert((*k).to_owned(), color(c));
    }
    Value::Obj(m)
}
pub fn theme_at(v: &Value) -> Res<Option<ThemeColors>> {
    if *v == Value::Undef { Ok(None) } else { ThemeColors::from_value(v, "themeColors").map(Some) }
}
fn qcolor_of(v: &Value) -> Res<QColor> {
    let m = map(v)?;
    let x = |k: &str| int::<u16>(field(m, k));
    Ok(QColor { spec: int(field(m, "spec"))?, a: x("a")?, r: x("r")?, g: x("g")?, b: x("b")?, pad: x("pad")? })
}
fn face_paint(a: &mut [Value]) -> Res<Value> {
    let paint = opt(at(a, 1), qcolor_of)?;
    Ok(nums(&theme::face_paint(arg(a, 0)?, paint.as_ref(), &arg::<Vec<Vec3>>(a, 2)?)))
}
fn units_of(v: &Value) -> Res<Vec<u16>> {
    match v {
        Value::Wtf16(u) => Ok(u.to_vec()),
        _ => word(v).map(|s| s.encode_utf16().collect()),
    }
}

// ------------------------------------------------------------------ pictures of parts

fn picture_file(f: Option<&str>) -> Value {
    or_null(f, text)
}
fn empire(v: &Value) -> Res<ShownEmpire> {
    let m = map(v)?;
    Ok(ShownEmpire { name: read(m, "name")?, flag: opt(field(m, "flag"), |v| raw(v).map(Arc::from))?, contrail: read(m, "contrail")?, single_user: read(m, "singleUser")? })
}
fn own_texture(a: &mut [Value]) -> Res<Value> {
    let (name, part) = (arg::<Option<String>>(a, 2)?, arg::<Option<Arc<Part>>>(a, 4)?);
    let t = own::own_texture(int(at(a, 0))?, arg(a, 1)?, name.as_deref(), &empire(at(a, 3))?, part.as_ref(), arg(a, 5)?)?;
    let of = |t: OwnTexture| object([("tex", texture(&t.tex)), ("bright", Value::Bool(t.bright)), ("placeholder", flag_or_undef(t.placeholder)), ("note", or_undef(t.note, text))]);
    Ok(or_null(t, of))
}
fn sketch(t: SketchTextureResult) -> Value {
    match t {
        SketchTextureResult::Texture(t) => texture(&t),
        SketchTextureResult::Text(why) => text(why),
    }
}
/// One face, as a mesh of it alone.
fn face_at(a: &[Value], i: usize) -> Res<Arc<Mesh>> {
    Arc::read(&Value::List(vec![at(a, i).clone()]))
}
fn scaled_flag(a: &mut [Value]) -> Res<Value> {
    let Value::List(mut l) = faces(&own::scaled_flag(&face_at(a, 0)?, number(a, 1)?, number(a, 2)?)) else { return wrong("faces") };
    Ok(l.pop().unwrap_or(Value::Null))
}
fn icons_option(v: &Value) -> Res<Option<IconParts>> {
    Ok(opt(v, |v| read::<Option<IconParts>>(map(v)?, "iconParts"))?.flatten())
}
fn own_picture(a: &mut [Value]) -> Res<Value> {
    let p = own_image::own_picture(&arg(a, 0)?, arg(a, 1)?, &IconPartsOption { icon_parts: icons_option(at(a, 2))? })?;
    Ok(or_null(p, |p: OwnPicture| object([("key", text(p.key)), ("bright", Value::Bool(p.bright))])))
}
fn own_texture_image(a: &mut [Value]) -> Res<Value> {
    let sketch = opt(at(a, 2), |v| opt(field(map(v)?, "sketch"), |v| raw(v).map(<[u8]>::to_vec)))?.flatten();
    let t = own_image::own_texture_image(&arg(a, 0)?, arg(a, 1)?, &OwnTextureImageOpts { sketch, icon_parts: icons_option(at(a, 2))? })?;
    Ok(or_null(t, |t| {
        object([
            ("key", text(t.key)),
            ("w", num(t.w)),
            ("h", num(t.h)),
            ("px", bytes(&t.px)),
            ("wrapU", text(t.wrap_u.name())),
            ("wrapV", text(t.wrap_v.name())),
            ("mipmaps", Value::Bool(t.mipmaps)),
            ("note", or_undef(t.note, text)),
        ])
    }))
}
fn single_user() -> Res<Value> {
    let e = single_user::single_user_empire()?;
    let mut colors = Map::new();
    let c = &e.theme;
    let all = [c.exterior_primary, c.exterior_secondary, c.exterior_tertiary, c.interior_primary, c.interior_secondary, c.interior_tertiary];
    for (k, c) in THEME_NAMES.iter().zip(all) {
        colors.insert((*k).to_owned(), or_undef(c, |c| color(&c)));
    }
    Ok(object([("name", or_undef(e.name, text)), ("theme", Value::Obj(colors)), ("flag", or_undef(e.flag, |f| bytes(&f)))]))
}

// ------------------------------------------------------------------ the scene

fn state_at(a: &[Value], i: usize) -> Res<DesignState> {
    arg(a, i)
}
/// A record of doors as the oracle takes it where nothing checks it: by part id, whatever the design holds.
fn doors_of(v: &Value) -> Res<DoorsShown> {
    let one = |(k, v): (&crate::js::json::Key, &Value)| -> Res<(PartId, scene::DoorShown)> {
        let Some(Ok(id)) = k.as_str().map(str::parse) else { return wrong("a part's id") };
        Ok((PartId(id), match v {
            Value::Str(s) if s == "open" => scene::DoorShown::Open,
            Value::Str(s) if s == "closed" => scene::DoorShown::Closed,
            v => scene::DoorShown::State(StateId(int(v)?)),
        }))
    };
    map(v)?.iter().map(one).collect()
}
fn check_doors(a: &mut [Value]) -> Res<Value> {
    let d = arg(a, 0)?;
    let doors = scene::read_doors(&d, at(a, 1))?;
    scene::check_doors(&d, &doors)?;
    Ok(Value::Undef)
}
fn faces_or_null(m: Option<Arc<Mesh>>) -> Value {
    or_null(m, |m| faces(&m))
}
fn solid_faces(a: &mut [Value]) -> Res<Value> {
    scene::solid_faces(&arg(a, 0)?, &state_at(a, 1)?, arg(a, 2)?, &doors_of(at(a, 3))?).map(faces_or_null)
}
fn draw_groups(a: &mut [Value]) -> Res<Value> {
    let group = |g: &DrawGroup| {
        let all = faces(&g.faces);
        let lit = if let Value::List(l) = &all { g.lit.iter().map(|f| l[*f as usize].clone()).collect() } else { vec![] };
        object([("faces", all), ("own", Value::Bool(g.own)), ("lit", Value::Set(lit))])
    };
    let groups = scene::draw_groups(&arg(a, 0)?, &arg(a, 1)?, arg(a, 2)?)?;
    Ok(Value::List(groups.iter().map(group).collect()))
}
/// A face given beside its group is the group's own, and so are the lit ones: found by what they hold, as no two are alike.
fn face_look(a: &mut [Value]) -> Res<Value> {
    let m = map(at(a, 1))?;
    let all = list(field(m, "faces"))?;
    let Value::Set(lit_faces) = field(m, "lit") else { return wrong("a set of faces") };
    let place = |f: &Value| all.iter().position(|g| g == f).map_or_else(|| wrong("a face of the group"), |i| Ok(i as u32));
    let mut lit = JsSet::new();
    for f in lit_faces {
        lit.add(place(f)?);
    }
    let g = DrawGroup { faces: read(m, "faces")?, own: read(m, "own")?, lit };
    let look = scene::face_look((&g.faces, place(at(a, 0))?), &g, arg(a, 2)?, arg(a, 3)?, arg(a, 4)?, &arg::<Vec<Vec3>>(a, 5)?)?;
    Ok(or_null(look, |l| {
        object([
            ("slot", num(l.slot)),
            ("own", Value::Bool(l.own)),
            ("paint", nums(&l.paint)),
            ("opacity", num(l.opacity)),
            ("emit", num(l.emit)),
            ("bright", Value::Bool(l.bright)),
            ("effect", num(l.effect)),
            ("themed", Value::Bool(l.themed)),
            ("shine", num(l.shine)),
            ("reflectivity", num(l.reflectivity)),
        ])
    }))
}
fn finite_tri(a: &mut [Value]) -> Res<Value> {
    let p = each(at(a, 0), |v| read::<Vec3>(map(v)?, "pos"))?;
    let [a, b, c] = &p[..] else { return wrong("three corners") };
    Ok(Value::Bool(scene::finite_tri([a, b, c])))
}
fn state_faces(a: &mut [Value]) -> Res<Value> {
    // The original asks for state -1 where it wants the stored one: no part has a mesh for it.
    let st = Some(int::<i32>(at(a, 1))?).filter(|n| *n >= 0).map(|n| StateId(n as u8));
    let p: Arc<Part> = arg(a, 0)?;
    Ok(faces_or_null(scene::state_faces(&p, st).cloned()))
}
fn design_state(s: &DesignState) -> Value {
    s.out()
}
/// A Map by part id.
fn by_id<T>(v: &Value, of: impl Fn(&Value) -> Res<T>) -> Res<Option<JsMap<u32, T>>> {
    opt(v, |v| {
        let Value::Map(l) = v else { return wrong("a Map") };
        let mut m = JsMap::new();
        for (k, v) in l {
            m.set(int(k)?, of(v)?);
        }
        Ok(m)
    })
}
fn scene_options(v: &Value) -> Res<SceneOptions> {
    let m = map(v)?;
    Ok(SceneOptions {
        look: read(m, "look")?,
        room_light: read(m, "roomLight")?,
        inside: read(m, "inside")?,
        aboard: read(m, "aboard")?,
        theme: theme_at(field(m, "theme"))?,
        empire: opt(field(m, "empire"), empire)?,
        doors: opt(field(m, "doors"), doors_of)?,
        sketch_images: by_id(field(m, "sketchImages"), |v| raw(v).map(Arc::from))?,
        sketch_misses: by_id(field(m, "sketchMisses"), String::read)?,
        icon_parts: read(m, "iconParts")?,
        // The original has neither.
        models: false,
        screens: None,
    })
}
fn scene_value(s: &Scene) -> Value {
    let (f32s, f64s, u8s, i32s) = (|l: &[f32]| Value::F32s(l.into()), |l: &[f64]| Value::F64s(l.into()), |l: &[u8]| bytes(l), |l: &[i32]| Value::I32s(l.into()));
    let set = |l: &LightSet| object([("lights", lights(&l.lights)), ("behind", lights(&l.behind)), ("glow", color(&l.glow))]);
    let sprite = |p: &Sprite| object([("pos", nums(&p.pos)), ("size", num(p.size)), ("colour", color(&p.color)), ("file", text(p.file.clone()))]);
    let own_index: Vec<i32> = s.own_index.iter().map(|i| i32::from(*i)).collect();
    object([
        ("n", num(s.n)),
        ("pos", f64s(&s.pos)),
        ("fit", f64s(&s.fit)),
        ("normal", f32s(&s.normal)),
        ("col", f32s(&s.col)),
        ("opacity", f32s(&s.opacity)),
        ("emit", f32s(&s.emit)),
        ("bright", u8s(&s.bright)),
        ("shine", f32s(&s.shine)),
        ("reflect", f32s(&s.reflect)),
        ("part", i32s(&s.part)),
        ("room", u8s(&s.room)),
        ("inside", u8s(&s.inside)),
        ("slot", u8s(&s.slot)),
        ("uv", f32s(&s.uv)),
        ("euv", f32s(&s.euv)),
        ("eint", f32s(&s.eint)),
        ("glow", f32s(&s.glow)),
        ("paint", f32s(&s.paint)),
        ("effect", u8s(&s.effect)),
        ("layer", u8s(&s.layer)),
        ("light", Value::U16s(s.light[..].into())),
        ("lights", Value::List(s.lights.iter().map(set).collect())),
        ("own", Value::List(s.own.iter().map(|t| texture(t)).collect())),
        ("order", i32s(&s.order)),
        ("sprites", Value::List(s.sprites.iter().map(sprite).collect())),
        ("notes", s.notes.out()),
        ("ownIndex", i32s(&own_index)),
    ])
}
fn whole_scene(a: &mut [Value]) -> Res<Value> {
    Ok(scene_value(&*scene::build_scene(&arg(a, 0)?, &state_at(a, 1)?, &scene_options(at(a, 2))?)?))
}

/// `[folder, name, bytes]`: a bundled file; or `['source', root, { path: text }]`: the source tree the host found.
fn give_file(a: &mut [Value]) -> Res<Value> {
    let (folder, name) = (word(at(a, 0))?, word(at(a, 1))?);
    match (folder, name) {
        ("source", root) => {
            let files = map(at(a, 2))?.iter().map(|(k, v)| Ok((k.as_str().unwrap_or("").to_owned(), String::read(v)?))).collect::<Res<_>>()?;
            library::give_texture_library(Some(TextureLibrary { root: root.to_owned(), files }));
        }
        ("fonts", "Antonio.ttf") => give_font(&FontChoice::Lcars, raw(at(a, 2))?.into()),
        ("fonts", "Inter.ttf") => give_font(&FontChoice::Sans, raw(at(a, 2))?.into()),
        (folder, name) => match Bundled::from_name(folder) {
            Some(of) => library::give_file(of, name, Some(raw(at(a, 2))?.to_vec())),
            None => return wrong("a bundled folder"),
        },
    }
    Ok(Value::Undef)
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:effect-clock.EFFECT_FRAMES_PER_SEC" => |_| Ok(num(clock::EFFECT_FRAMES_PER_SEC)),
        "h:effect-clock.EFFECT_CLOCK_START" => |_| Ok(clock::EFFECT_CLOCK_START.out()),
        "h:icon-parts.ICON_PART_TYPES" => |_| Ok(icons::ICON_PART_TYPES.out()),
        "h:textures.LIBRARY_COLOURS" => |_| Ok(Value::List(textures::LIBRARY_COLORS.iter().map(color).collect())),
        "h:theme.THEMED_FACES_NOTE" => |_| Ok(text(theme::THEMED_FACES_NOTE)),
        "h:scene.PREVIEW_STATE" => |_| Ok(design_state(scene::preview_state())),
        "h:library.libraryTextureRule" => library_texture_rule,
        "h:sampler.libraryTextureImage" => library_texture_image,
        "h:sampler.slotSources" => |a| Ok(sources(&sampler::slot_sources(&arg(a, 0)?, arg(a, 1)?))),
        "h:effect-clock.effectImage" => |a| Ok(or_null(clock::effect_image(number(a, 0)?, arg(a, 1)?, &arg(a, 2)?, number(a, 3)?, &effect_design(at(a, 4))?), text)),
        "h:own-image.ownPicture" => own_picture,
        "h:own-image.sketchPath" => |a| Ok(or_null(own_image::sketch_path(&arg(a, 0)?, arg(a, 1)?), text)),
        "h:own-image.drawnInDesigner" => |a| Ok(Value::Bool(own_image::drawn_in_designer(&arg(a, 0)?, arg(a, 1)?))),
        "h:own-image.ownTextureImage" => own_texture_image,
        "h:scene.solidFaces" => solid_faces,
        "h:scene.cornerGlow" => |a| scene::corner_glow(raw(at(a, 0))?).map(|c| color(&c)),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:theme.facePaint" => face_paint,
        "h:scene.sketchMissWhy" => |a| Ok(text(scene::sketch_miss_why(arg(a, 0)?))),
        "harness.giveFile" => give_file,
        "harness.scene" => whole_scene,
        // Constants.
        "h:commodity-icons.COMMODITY_ICONS" => |_| Ok(Value::Map(commodity_icons::commodity_icons().iter().map(|(id, f)| (num(*id), text(*f))).collect())),
        "h:effect-clock.BD_AERIAL_PLATFORM" => |_| Ok(num(clock::BD_AERIAL_PLATFORM)),
        "h:icon-parts.ICON_BADGE" => |_| Ok(named_numbers(icons::icon_badge::ALL)),
        "h:library-files.LIBRARY_FILES" => |_| Ok(names(library_files::LIBRARY_FILES)),
        "h:picture-files.PICTURE_FILES" => |_| Ok(names(picture_files::PICTURE_FILES)),
        "h:textures.DECALS_ID" => |_| Ok(num(textures::DECALS_ID)),
        "h:textures.DECALS_THUMB_SIZE" => |_| Ok(num(textures::DECALS_THUMB_SIZE)),
        "h:textures.DECALS_THUMB" => |_| Ok(text(textures::DECALS_THUMB)),
        "h:lighting.CARBON_ARC" => |_| Ok(color(&light::CARBON_ARC)),
        "h:lighting.HEADLIGHT_REACH" => |_| Ok(num(light::HEADLIGHT_REACH)),
        "h:lighting.SHIP_LIGHT" => |_| Ok(lamp(&light::ship_light())),
        "h:lighting.DESIGNER_SUNS" => |_| Ok(Value::List(light::designer_suns().iter().map(sun).collect())),
        "h:lighting.EDIT_AMBIENT" => |_| Ok(num(light::EDIT_AMBIENT)),
        "h:lighting.PREVIEW_AMBIENT" => |_| Ok(num(light::PREVIEW_AMBIENT)),
        "h:lighting.INSPECTION_FLOOR" => |_| Ok(num(light::INSPECTION_FLOOR)),
        "h:lighting.DISCARD_ALPHA" => |_| Ok(num(light::DISCARD_ALPHA)),
        "h:lighting.INTERIOR_LIGHT" => |_| Ok(named_numbers(light::interior_light::ALL)),
        "h:theme.THEME_NAMES" => |_| Ok(names(THEME_NAMES)),
        "h:theme.DEFAULT_THEME" => |_| Ok(default_theme()),
        "h:theme.DEFAULT_CONTRAIL" => |_| Ok(color(&theme::DEFAULT_CONTRAIL)),
        "h:sampler.PALETTE_TEXTURE_LIMIT_BYTES" => |_| Ok(num(sampler::PALETTE_TEXTURE_LIMIT_BYTES)),
        "h:scene.DESIGNER_STATE" => |_| Ok(design_state(scene::designer_state())),
        "h:scene.LIFT" => |_| Ok(num(scene::LIFT)),
        "h:scene.LAYERS" => |_| Ok(named_numbers(layers::ALL)),
        "h:scene.NOT_DRAWN" => |_| Ok(num(scene::NOT_DRAWN)),
        // The bundled files.
        "h:library.bundledIconsSource" => |_| Ok(text(library::bundled_icons_source())),
        "h:library.bundledTexturesSource" => |_| Ok(text(library::bundled_textures_source())),
        "h:library.bundledPicturesSource" => |_| Ok(text(library::bundled_pictures_source())),
        "h:library.bundledTexturesReadable" => |_| Ok(Value::Bool(library::bundled_textures_readable())),
        "h:library.bundledLibraryTexture" => |a| Ok(or_null(library::bundled_library_texture(int(at(a, 0))?), |f| bytes(&f.bytes))),
        "h:library.bundledPicture" => |a| Ok(or_null(library::bundled_picture(&arg::<String>(a, 0)?), |f| bytes(&f.bytes))),
        "h:library.bundledIcon" => |a| Ok(or_null(library::bundled_icon(&arg::<String>(a, 0)?), |f| bytes(&f.bytes))),
        "h:single-user.singleUserEmpire" => |_| single_user(),
        // Textures.
        "h:sampler.fromRgba" => |a| Ok(texture(&sampler::from_rgba(int(at(a, 0))?, int(at(a, 1))?, raw(at(a, 2))?.to_vec()))),
        "h:sampler.solidTexture" => |a| Ok(texture(&sampler::solid_texture(&vec3(a, 0)?))),
        "h:sampler.decodeTexture" => |a| sampler::decode_texture(raw(at(a, 0))?).map(|t| texture(&t)),
        "h:sampler.sample" => sample,
        "h:sampler.mipLevels" => mip_levels,
        "h:sampler.lodOf" => |a| Ok(num(sampler::lod_of(&texture_at(a, 0)?, number(a, 1)?, number(a, 2)?, number(a, 3)?, number(a, 4)?))),
        "h:sampler.sampleFiltered" => sample_filtered,
        "h:sampler.libraryImage" => |a| sampler::library_image(int(at(a, 0))?, raw(at(a, 1))?).map(|t| texture(&t)),
        "h:sampler.libraryTexture" => |a| {
            let (t, from_library) = sampler::library_texture(int(at(a, 0))?);
            Ok(object([("tex", texture(&t)), ("fromLibrary", Value::Bool(from_library))]))
        },
        "h:sampler.effectShows" => |a| Ok(Value::Bool(sampler::effect_shows(number(a, 0)?))),
        "h:sampler.effectTexture" => |a| Ok(texture_or_null(sampler::effect_texture(number(a, 0)?, arg(a, 1)?, arg::<Option<EffectClock>>(a, 2)?.as_ref(), arg(a, 3)?, &effect_design(at(a, 4))?))),
        "h:sampler.smoothEnlarge" => |a| sampler::smooth_enlarge(&texture_at(a, 0)?, int(at(a, 1))?, int(at(a, 2))?).map(|t| texture(&t)),
        "h:sampler.designerModeFlag" => |a| Ok(or_null(sampler::designer_mode_flag(raw(at(a, 0))?), |t| texture(&t))),
        "h:sampler.gameImage" => |a| Ok(texture_or_null(sampler::game_image(&arg::<String>(a, 0)?))),
        "h:sampler.decodeBmp" => |a| sampler::decode_bmp(raw(at(a, 0))?).map(|t| texture(&t)),
        "h:sampler.hullPlateId" => |a| Ok(num(sampler::hull_plate_id(&*arg::<Arc<crate::format::design::Design>>(a, 0)?))),
        "h:sampler.slotTextures" => slot_textures,
        // The light.
        "h:lighting.lightsOf" => |a| Ok(lights(&light::lights_of(arg(a, 0)?))),
        "h:lighting.lightsForEye" => |a| Ok(lights(&light::lights_for_eye(&lights_at(a, 0)?, &vec3(a, 1)?))),
        "h:lighting.inspectionLight" => |a| Ok(num(light::inspection_light(number(a, 0)?))),
        "h:lighting.computeLighting" => compute_lighting,
        "h:lighting.litChannel" => |a| Ok(num(light::lit_channel(number(a, 0)?, number(a, 1)?, number(a, 2)?))),
        "h:lighting.shadeFragment" => shade_fragment,
        "h:lighting.interiorAmbient" => |a| Ok(color(&light::interior_ambient(number(a, 0)?, arg(a, 1)?, &vec3(a, 2)?))),
        "h:lighting.windowGlow" => |a| Ok(color(&light::window_glow(number(a, 0)?))),
        "h:lighting.facadeLight" => |a| Ok(num(light::facade_light(&units_of(at(a, 0))?))),
        "h:theme.themeRgb" => |a| Ok(theme::theme_rgb(theme_at(at(a, 0))?.as_ref())?.out()),
        "h:theme.qcolorRgb" => |a| Ok(or_null(theme::qcolor_rgb(&qcolor_of(at(a, 0))?), |c| color(&c))),
        "h:effect-clock.effectStep" => |a| Ok(num(clock::effect_step(number(a, 0)?))),
        "h:effect-clock.oddSecond" => |a| Ok(Value::Bool(clock::odd_second(number(a, 0)?))),
        "h:effect-clock.isAerialPlatform" => |a| Ok(Value::Bool(clock::is_aerial_platform(&arg(a, 0)?))),
        // Parts' own pictures.
        "h:icon-parts.usesDrydockIcon" => |a| Ok(Value::Bool(icons::uses_drydock_icon(int(at(a, 0))?))),
        "h:icon-parts.checkIconParts" => |a| icons::check_icon_parts(at(a, 0), &arg::<String>(a, 1)?).map(|i| text(i.name())),
        "h:icon-parts.spotCommodity" => |a| Ok(num(icons::spot_commodity(arg::<Option<Arc<Part>>>(a, 0)?.as_ref()))),
        "h:icon-parts.spotCommodityIcon" => |a| Ok(picture_file(icons::spot_commodity_icon(arg::<Option<Arc<Part>>>(a, 0)?.as_ref()))),
        "h:icon-parts.drydockIconKey" => |a| Ok(text(icons::drydock_icon_key(&arg(a, 0)?))),
        "h:icon-parts.drydockIcon" => |a| Ok(texture_or_null(icons::drydock_icon(&arg(a, 0)?))),
        "h:icon-parts.composeBadge" => |a| icons::compose_badge(&texture_at(a, 0)?, &texture_at(a, 1)?).map(|t| texture(&t)),
        "h:own-textures.ownPictureFile" => |a| Ok(picture_file(own::own_picture_file(int(at(a, 0))?, arg(a, 1)?, arg::<Option<Arc<Part>>>(a, 2)?.as_ref()))),
        "h:own-textures.drawnByDesigner" => |a| Ok(Value::Bool(own::drawn_by_designer(&arg(a, 0)?))),
        "h:own-textures.isBrightOwn" => |a| Ok(Value::Bool(own::is_bright_own(int(at(a, 0))?))),
        "h:own-textures.sketchFilePath" => |a| {
            let p: Arc<Part> = arg(a, 0)?;
            Ok(or_null(own::sketch_file_path(&p), text))
        },
        "h:own-textures.sketchTexture" => |a| own::sketch_texture(raw(at(a, 0))?).map(sketch),
        "h:own-textures.sketchNote" => |a| Ok(text(own::sketch_note(arg(a, 0)?, arg::<Option<String>>(a, 1)?.as_deref(), &arg::<String>(a, 2)?))),
        "h:own-textures.isOwnTextured" => |a| Ok(Value::Bool(own::is_own_textured(int(at(a, 0))?, &arg(a, 1)?))),
        "h:own-textures.isStation" => |a| Ok(Value::Bool(own::is_station(int(at(a, 0))?))),
        "h:own-textures.nameTexture" => |a| Ok(texture_or_null(own::name_texture(&arg::<String>(a, 0)?))),
        "h:own-textures.nameText" => |a| {
            let name = opt(field(map(at(a, 3))?, "name"), String::read)?;
            Ok(or_null(own::name_text(int(at(a, 0))?, arg(a, 1)?, arg::<Option<String>>(a, 2)?.as_deref(), name.as_deref()), text))
        },
        "h:own-textures.missing" => |a| Ok(text(own::missing(&empire(at(a, 0))?, arg(a, 1)?, &arg::<String>(a, 2)?))),
        "h:own-textures.ownTexture" => own_texture,
        "h:own-textures.quadCorners" => |a| Ok(own::quad_corners((&*face_at(a, 0)?, 0)).out()),
        "h:own-textures.flagScale" => |a| Ok(nums(&own::flag_scale(int(at(a, 0))?, int(at(a, 1))?))),
        "h:own-textures.scaledFlag" => scaled_flag,
        // Which faces are drawn, and how.
        "h:scene.stateFaces" => state_faces,
        "h:scene.shownDoorState" => |a| Ok(scene::shown_door_state(&arg::<Vec<StateId>>(a, 0)?, arg(a, 1)?).out()),
        "h:scene.shownGearState" => |a| Ok(scene::shown_gear_state(&arg::<Vec<StateId>>(a, 0)?, arg(a, 1)?).out()),
        "h:scene.lockedDoorState" => |a| Ok(scene::locked_door_state(arg(a, 0)?, arg(a, 1)?).out()),
        "h:scene.checkDoors" => check_doors,
        "h:scene.drawGroups" => draw_groups,
        "h:scene.sketchShown" => |a| {
            let given = opt(at(a, 1), raw)?;
            scene::sketch_shown(&arg(a, 0)?, given, arg::<Option<String>>(a, 2)?.as_deref()).map(sketch)
        },
        "h:scene.faceLook" => face_look,
        "h:scene.finite" => |a| Ok(Value::Bool(scene::finite(&vec3(a, 0)?))),
        "h:scene.finiteTri" => finite_tri,
        "h:scene.shipLight" => |a| Ok(lamp(&scene::ship_light(&*arg::<Arc<crate::format::design::Design>>(a, 0)?))),
        "h:scene.inRoom" => |a| Ok(Value::Bool(scene::in_room(&arg(a, 0)?, &vec3(a, 1)?))),
        "h:scene.effectWorks" => |a| Ok(Value::Bool(scene::effect_works(number(a, 0)?, arg(a, 1)?, arg(a, 2)?))),
    );
}

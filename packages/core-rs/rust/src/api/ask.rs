// SPDX-License-Identifier: MIT
//! What the api asks of an argument before the core has it, in the words of core/src/api: the checks a row of the api's table
//! (ops/call.rs) names, one by one.

use super::bind::core;
use super::plain::{self, must_be, refuse_building};
use super::plain_companion::companion as companion_at;
use super::plain_in::{check_parts, field, opt, word, Res};
use crate::companion::index::reference_plane_problem;
use crate::companion::sketches::sketch_problem;
use crate::fit::reference::FIT_VIEWS;
use crate::format::design::DesignType;
use crate::format::view;
use crate::handles;
use crate::js::json::Map;
use crate::companion::UvLayer;
use crate::render::cameras::VIEW_NAMES;
use crate::wire::{SohError, Value};

/// What the api asks of one argument before the core has it. A text is the argument's name in a refusal.
#[derive(Clone, Copy)]
pub enum Ask {
    /// A design, and no building.
    D,
    /// One that is written, or made into a design that can be: each part of it as a file holds it (`plain_in::check_part`).
    /// What only looks at a design takes a part made by hand that no file could hold.
    ToKeep,
    /// A companion.
    C,
    /// A state; the one in flight when it is left out.
    S,
    /// Faces.
    F,
    /// A library as read: `{ design, companion, path }`.
    Library,
    Point(&'static str),
    /// The same for the one function that says it otherwise.
    Offset(&'static str),
    /// A direction; up when it is left out.
    Up(&'static str),
    Matrix(&'static str),
    Id(&'static str),
    Ids(&'static str),
    Whole(&'static str),
    Number(&'static str),
    /// A distance, none below 0.
    Feet(&'static str),
    Text(&'static str),
    TypeName(&'static str),
    Object(&'static str),
    Part(&'static str),
    /// A part of which only the id and the faces are read.
    OfPart,
    Kinds(&'static str),
    /// A mirror plane with the side it keeps.
    Plane(&'static str),
    /// A mirror plane whose side may be left out.
    Mirror,
    Axis,
    /// A view a reference picture can be on.
    View,
    Reference,
    /// What checkDesign gives as its problems.
    Problems(&'static str),
    Volumes,
    /// Old names to new ones, said in these words.
    Renamed(&'static str),
    /// The companion of a design, by its shorter name: the functions of the texture list say it so.
    Paired,
    /// Bytes, which are this.
    Bytes(&'static str, &'static str),
    /// An options object, empty when it is left out.
    Options(&'static str),
    /// Names of views to draw.
    Views,
    /// Which picture a part shows: `{ sketch?, iconParts? }`.
    Picture,
    Face(&'static str),
    SketchOf,
    /// The companion's reference pictures.
    References,
    /// A reference picture that a point is on.
    PictureOf,
    /// A point on a reference picture.
    Pair,
    /// A layer of UVs; what can't be done without one.
    Layer(&'static str),
    Any,
    /// One that may be left out, or null.
    Maybe(&'static Ask),
}
use Ask::*;

/// What a function of the companion's rules says is wrong with a value, or none.
pub fn problem(op: &str, v: &Value) -> Res<Option<String>> {
    opt(&core(op, vec![v.clone()])?, |s| word(s).map(str::to_owned))
}
fn quoted_list(l: &[&str]) -> String {
    l.join(", ")
}
pub fn given(v: &Value) -> bool {
    !matches!(v, Value::Undef | Value::Null)
}
/// A whole number of any size.
pub fn whole(v: &Value) -> Option<f64> {
    if let Value::Num(x) = v { Some(*x).filter(|x| x.is_finite() && x.fract() == 0.0) } else { None }
}

/// The layer of UVs a caller names.
pub fn layer_at(v: &Value, cant: &str) -> Res<UvLayer> {
    match v {
        Value::Str(s) if s == "base" => Ok(UvLayer::Base),
        Value::Str(s) if s == "effect" => Ok(UvLayer::Effect),
        _ => Err(SohError::new(format!("{cant}: the layer is 'base' or 'effect'"))),
    }
}

impl Ask {
    pub fn check(self, f: &str, v: &mut Value) -> Res<()> {
        let place = |k: &str| format!("{f}: {k}");
        match self {
            D if matches!(v, Value::Handle(_)) => refuse_building(handles::design(v)?.head.design_type, f),
            D => {
                plain::check_design(v, &place("the design"))?;
                let building = matches!(v, Value::Obj(m) if matches!(field(m, "designType"), Value::Num(t) if *t == 2.0));
                refuse_building(if building { DesignType::Building } else { DesignType::Spacecraft }, f)
            }
            ToKeep => {
                D.check(f, v)?;
                check_parts(v)
            }
            C => companion_at(std::slice::from_ref(v), 0).map(drop).map_err(|_| must_be(&place("the companion"), "a companion as readCompanion gives it")),
            S if !given(v) => {
                *v = core("h:state.FLIGHT_STATE", vec![])?;
                Ok(())
            }
            S => plain::check_state(v, &place("state")),
            F => plain::faces(v, &place("faces")).map(drop),
            Library => {
                let m = plain::object(v, &place("the library"))?;
                D.check(f, &mut field(m, "design").clone())?;
                C.check(f, &mut field(m, "companion").clone())?;
                if plain::is_text(field(m, "path")) { Ok(()) } else { Err(must_be(&place("the library's path"), "its path from this design's folder, like Props.SoH")) }
            }
            Up(k) if !given(v) => {
                let _ = k;
                *v = view::nums(&[0.0, 0.0, 1.0]);
                Ok(())
            }
            Point(k) | Up(k) => plain::point(v, &place(k)).map(drop),
            Offset(k) => plain::point(v, &place(k)).map(drop).map_err(|_| must_be(&place(k), "three finite numbers [x, y, z] in feet")),
            Matrix(k) => plain::matrix(v, &place(k)).map(drop),
            Id(k) => plain::id(v, &place(k)).map(drop),
            Ids(k) => plain::ids(v, &place(k)).map(drop),
            Whole(k) => plain::whole_number(v, &place(k)).map(drop),
            Number(k) => plain::number(v, &place(k)).map(drop),
            Feet(k) => if matches!(v, Value::Num(x) if x.is_finite() && *x >= 0.0) { Ok(()) } else { Err(must_be(&place(k), "feet from 0")) },
            Text(k) => plain::check_text(v, &place(k)),
            TypeName(k) => plain::check_type_name(v, &place(k)),
            Object(k) => plain::object(v, &place(k)).map(drop),
            Part(k) => {
                // A Steam id may be a number or its digits: from here on it is the bigint a part has.
                let id = plain::part(v, &place(k))?.header.steam_id;
                if let Value::Obj(p) = v {
                    if let Value::Obj(h) = field(p, "header") {
                        let mut h = h.clone();
                        h.insert("steamId".to_owned(), Value::Big(id));
                        p.insert("header".to_owned(), Value::Obj(h));
                    }
                }
                Ok(())
            }
            OfPart => match v {
                Value::Obj(m) if matches!(field(m, "faces"), Value::List(_)) => plain::id(field(m, "id"), &place("part.id")).map(drop),
                _ => Err(must_be(&place("part"), "a part, as getPart gives it")),
            },
            Kinds(k) => plain::check_void_kinds(v, &place(k)),
            Plane(k) => problem("h:index.liveSymmetryProblem", v)?.map_or(Ok(()), |why| Err(must_be(&place(k), &why))),
            Mirror => {
                let Value::Obj(m) = v else { return Err(must_be(&place("plane"), "{ axis, at }: axis 'x', 'y' or 'z', at a number of feet")) };
                Axis.check(f, &mut field(m, "axis").clone())?;
                plain::number(field(m, "at"), &place("plane.at"))?;
                match field(m, "keep") {
                    Value::Undef => Ok(()),
                    Value::Str(s) if s == "positive" || s == "negative" => Ok(()),
                    _ => Err(must_be(&place("plane.keep"), "'positive' or 'negative'")),
                }
            }
            Axis => if matches!(v, Value::Str(s) if matches!(&s[..], "x" | "y" | "z")) { Ok(()) } else { Err(must_be(&place("axis"), "'x', 'y' or 'z'")) },
            View => if matches!(v, Value::Str(s) if FIT_VIEWS.contains(&&s[..])) { Ok(()) } else { Err(must_be(&place("view"), &format!("one of {}", quoted_list(FIT_VIEWS)))) },
            Reference => match problem("h:index.referencePlaneProblem", v)? {
                None => Ok(()),
                Some(why) => Err(must_be(&place("plane"), &format!("a reference picture whose {}", why.strip_prefix("its ").unwrap_or(&why)))),
            },
            Problems(k) => if matches!(v, Value::List(_)) { Ok(()) } else { Err(must_be(&place(k), "a list of problems (checkDesign(...).problems)")) },
            Volumes => {
                let one = |x: &Value| matches!(x, Value::Obj(m) if plain::is_text(field(m, "key")) && whole(field(m, "m3")).is_some());
                if matches!(v, Value::List(l) if l.iter().all(one)) { Ok(()) } else { Err(must_be(&place("allocations"), "a list of { key, m3 }, as allocations(design) gives it")) }
            }
            Renamed(what) => if matches!(v, Value::Obj(m) if m.iter().all(|(_, x)| plain::is_text(x))) { Ok(()) } else { Err(must_be(&place("renamed"), what)) },
            Paired => companion_at(std::slice::from_ref(v), 0).map(drop).map_err(|_| must_be(&place("companion"), "a companion as readCompanion gives it")),
            Bytes(k, what) => if matches!(v, Value::Bytes(_)) { Ok(()) } else { Err(must_be(&place(k), what)) },
            Options(k) => {
                if !given(v) {
                    *v = Value::Obj(Map::new());
                }
                if let Value::Obj(m) = v {
                    for k in ["size", "state"] {
                        if *field(m, k) == Value::Null {
                            m.insert(k.to_owned(), Value::Undef);
                        }
                    }
                }
                plain::object(v, &place(k)).map(drop)
            }
            Views => if matches!(v, Value::List(_)) { Ok(()) } else { Err(must_be(&place("views"), &format!("a list of view names: {}", VIEW_NAMES.join(", ")))) },
            Picture => {
                let Value::Obj(m) = v else { return Ok(()) };
                if !matches!(field(m, "sketch"), Value::Undef | Value::Bytes(_)) {
                    return Err(must_be(&place("opts.sketch"), "an image file's bytes (a Uint8Array)"));
                }
                match field(m, "iconParts") {
                    Value::Undef => Ok(()),
                    Value::Str(s) if s == "drydock" || s == "game" => Ok(()),
                    _ => Err(must_be(&place("opts.iconParts"), "'drydock' or 'game'")),
                }
            }
            Face(k) => plain::face(v, &place(k)).map(drop),
            SketchOf => match sketch_problem(v) {
                None => Ok(()),
                Some(why) => Err(must_be(&place("sketch"), &format!("a sketch whose {}", why.strip_prefix("its ").or_else(|| why.strip_prefix("a sketch is ")).unwrap_or(&why)))),
            },
            References => if matches!(v, Value::List(l) if l.iter().all(|r| reference_plane_problem(r).is_none())) { Ok(()) } else { Err(must_be(&place("references"), "the companion's reference pictures")) },
            PictureOf => if reference_plane_problem(v).is_none() { Ok(()) } else { Err(must_be(&place("plane"), "a reference picture")) },
            Pair => {
                let two = matches!(v, Value::List(l) if l.len() == 2 && l.iter().all(|x| matches!(x, Value::Num(x) if x.is_finite())));
                if two { Ok(()) } else { Err(must_be(&place("point"), "[right, up] in feet from the picture's center")) }
            }
            Layer(cant) => layer_at(v, cant).map(drop),
            Any => Ok(()),
            Maybe(_) if !given(v) => {
                *v = Value::Undef;
                Ok(())
            }
            Maybe(ask) => ask.check(f, v),
        }
    }
}

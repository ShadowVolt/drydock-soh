// SPDX-License-Identifier: MIT
//! Faces given as shapes, `{ shapes: [{ shape, args }, ...] }`, for a caller with only JSON: each builder's arguments read
//! from plain data and the faces built (api/index.ts editFaces). Each argument is refused in the builder's own words, and
//! in the order the builder looks at them.

use crate::api::plain::{CornerInput, FaceInput};
use crate::build::fresh_look::laid_shape;
use crate::build::hull::loft::{section_loft, SectionLoftSpec};
use crate::build::hull::twisted::{twisted, Twisted};
use crate::build::shapes::*;
use crate::checks::triangle_budget::{max_shape_triangles, triangles};
use crate::format::errors::SohError;
use crate::given::OrAuto;
use crate::js::json::Map;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::{js_text, quoted, FromValue};
use crate::model::edit::Budget;
use crate::model::names::check_names;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;

/// The shapes an edit's faces can be given as, with what each takes (api/edit-docs.ts SHAPE_SIGNATURES).
pub const SHAPE_SIGNATURES: [(&str, &str); 13] = [
    ("box", "box(min, max)"),
    ("wedge", "wedge(min, max, slope): slope 'x+', 'x-', 'y+' or 'y-', the side at full height"),
    ("cylinder", "cylinder(c, r, h, segments?, opts?): about +z, its base centered on c"),
    ("cone", "cone(c, r, h, segments?, opts?)"),
    ("sphere", "sphere(c, r, segments?, rings?, opts?)"),
    ("capsule", "capsule(c, r, h, segments?, opts?): its bottom pole at c"),
    ("torus", "torus(c, R, r, segments?, sides?, opts?)"),
    ("extrude", "extrude(profile, from, to, axis?): profile [[u, v], ...] swept from 'from' to 'to' along axis ('z' by default)"),
    ("loft", "loft(sections, axis?, opts?): sections [{ profile, at }, ...]"),
    ("revolve", "revolve(profile, axis, segments?, sweepDeg?, opts?)"),
    ("mesh", "mesh(vertices, polys): vertices [[x, y, z], ...], polys lists of vertex indices, counter-clockwise from outside"),
    ("sectionLoft", "sectionLoft(spec): spec { axis, sections: [{ profile, at }] }, { frames: [{ origin, u, v, profile }] } or { path, profile }, as addSectionLoft's spec"),
    ("twisted", "twisted(a, b, depth, steps?): the twisted face between edge a [p, q] and edge b [r, s], p joined to r, as a solid depth feet deep behind it"),
];

/// Three numbers of any size.
pub(super) fn three(v: &Value) -> Option<Vec3> {
    match v {
        Value::List(l) => match l[..] {
            [Value::Num(x), Value::Num(y), Value::Num(z)] => Some([x, y, z]),
            _ => None,
        },
        _ => None,
    }
}

/// A number of any size, for a check of the builder's to refuse.
fn number(v: &Value) -> Option<f64> {
    if let Value::Num(x) = v { Some(*x) } else { None }
}

/// The value, or its default when it was left out (undefined; null is a value).
fn or_default(v: &Value, default: f64) -> Value {
    if *v == Value::Undef { Value::Num(default) } else { v.clone() }
}

/// The shading an options argument asks for: smooth unless it says 'flat'.
fn shading_of(what: &str, opts: &Value, names: &[&str]) -> Result<Shading, SohError> {
    let m = match opts {
        Value::Undef | Value::Null => return Ok(Shading::Smooth),
        Value::Obj(m) => m,
        Value::List(l) if l.is_empty() => return Ok(Shading::Smooth),
        // Its first name is 0.
        Value::List(_) => {
            let mut m = Map::new();
            m.insert("0".to_owned(), Value::Null);
            return check_names(&m, names, "the options", what, &[], None).map(|()| Shading::Smooth);
        }
        _ => return refused(what, "the options must be an object, such as { shading: 'flat' }"),
    };
    check_names(m, names, "the options", what, &[], None)?;
    match m.get("shading") {
        None | Some(Value::Undef) => Ok(Shading::Smooth),
        Some(v) => match v {
            Value::Str(s) => Shading::from_name(s),
            _ => None,
        }
        .map_or_else(|| refused(what, &format!("shading must be 'smooth' or 'flat', got {}", js_text(Some(v)))), Ok),
    }
}

/// One builder's arguments, by place.
struct ShapeArgs<'a> {
    what: &'static str,
    args: &'a [Value],
}

impl<'a> ShapeArgs<'a> {
    fn at(&self, i: usize) -> &'a Value {
        self.args.get(i).unwrap_or(&Value::Undef)
    }

    fn point(&self, i: usize, name: &str) -> Result<Vec3, SohError> {
        check_vec3(self.what, name, three(self.at(i)).as_ref())
    }

    fn positive(&self, i: usize, name: &str) -> Result<f64, SohError> {
        check_positive(self.what, name, self.at(i))
    }

    fn count(&self, i: usize, name: &str, default: f64, min: f64, max: f64) -> Result<Option<f64>, SohError> {
        check_count(self.what, name, &or_default(self.at(i), default), min, Some(max)).map(Some)
    }

    fn segments(&self, i: usize) -> Result<Option<f64>, SohError> {
        self.count(i, "segments", DEFAULT_SEGMENTS, MIN_SEGMENTS, MAX_SEGMENTS)
    }

    fn shading(&self, i: usize) -> Result<ShadingOpts, SohError> {
        Ok(ShadingOpts { shading: Some(shading_of(self.what, self.at(i), &["shading"])?) })
    }

    /// An axis that is 'z' when it was left out.
    fn axis(&self, i: usize) -> GivenAxis<'a> {
        match self.at(i) {
            Value::Undef => GivenAxis::Is(crate::companion::Axis::Z),
            v => GivenAxis::Given(v),
        }
    }
}

fn loft_given(a: &ShapeArgs<'_>) -> Result<Arc<Mesh>, SohError> {
    let what = a.what;
    let opts = a.at(2);
    let strips = match opts {
        Value::Undef | Value::List(_) => None,
        Value::Obj(m) => match m.get("lengthwiseStrips") {
            None | Some(Value::Undef) => None,
            Some(Value::Str(s)) if s == "auto" => Some(OrAuto::Auto),
            Some(Value::Num(n)) => Some(OrAuto::Is(*n)),
            Some(_) => return strips_refused(what),
        },
        _ => return strips_refused(what),
    };
    check_strips(what, strips)?;
    let shading = shading_of(what, opts, &["lengthwiseStrips", "shading"])?;
    fn field<'a>(s: &'a Value, k: &str) -> Option<&'a Value> {
        if let Value::Obj(m) = s { m.get(k) } else { None }
    }
    let sections: Option<Vec<SectionIn<'_>>> = match a.at(0) {
        Value::List(l) => Some(l.iter().map(|s| (Points::Given(field(s, "profile")), field(s, "at").and_then(number))).collect()),
        _ => None,
    };
    loft_of(what, sections.as_deref(), a.axis(1), strips, shading)
}

fn mesh_given(a: &ShapeArgs<'_>) -> Result<Arc<Mesh>, SohError> {
    let (Value::List(vertices), Value::List(polys)) = (a.at(0), a.at(1)) else { return refused(a.what, "vertices and polygons must be arrays") };
    let list = |i: usize| if let Value::List(l) = &polys[i] { Some(l) } else { None };
    let index = |i: usize, k: usize| {
        let v = list(i).and_then(|l| l.get(k));
        match v {
            Some(Value::Num(x)) if x.trunc() == *x && *x >= 0.0 && *x < f64::from(u32::MAX) => Ok(*x as u32),
            _ => Err(js_text(v)),
        }
    };
    mesh_of(vertices.len(), &|i| three(&vertices[i]), polys.len(), &|i| list(i).map(Vec::len), &index)
}

fn twisted_given(a: &ShapeArgs<'_>) -> Result<Arc<Mesh>, SohError> {
    let edge = |i: usize, name: &str| match a.at(i) {
        Value::List(l) if l.len() == 2 => Ok([check_vec3(a.what, &format!("the first end of {name}"), three(&l[0]).as_ref())?, check_vec3(a.what, &format!("the second end of {name}"), three(&l[1]).as_ref())?]),
        _ => refused(a.what, &format!("{name} must be its two ends, [[x, y, z], [x, y, z]]")),
    };
    let Some(depth) = number(a.at(2)) else { return refused(a.what, &format!("the depth must be a number of feet, got {}", js_text(Some(a.at(2))))) };
    let steps = if *a.at(3) == Value::Undef { None } else { a.count(3, "steps", 1.0, 1.0, 64.0)? };
    twisted(&Twisted { a: edge(0, "edge a")?, b: edge(1, "edge b")?, depth, steps })
}

/// One shape's faces, from its builder's arguments in order.
fn build(shape: &str, args: &[Value]) -> Result<Arc<Mesh>, SohError> {
    let of = |what| ShapeArgs { what, args };
    match shape {
        "box" => {
            let a = of("can't make a box");
            box_(&a.point(0, "min")?, &a.point(1, "max")?)
        }
        "wedge" => {
            let a = of("can't make a wedge");
            let (min, max) = (a.point(0, "min")?, a.point(1, "max")?);
            check_box(a.what, &min, &max)?;
            let slope = if let Value::Str(s) = a.at(2) { WedgeSlope::from_name(s) } else { None };
            let Some(slope) = slope else { return refused(a.what, &format!("the slope must be 'x+', 'x-', 'y+' or 'y-', got {}", js_text(Some(a.at(2))))) };
            wedge(&min, &max, slope)
        }
        "cylinder" | "cone" => {
            let a = of(if shape == "cone" { "can't make a cone" } else { "can't make a cylinder" });
            let (c, r, h, segments) = (a.point(0, "the center")?, a.positive(1, "the radius")?, a.positive(2, "the height")?, a.segments(3)?);
            let make = if shape == "cone" { cone } else { cylinder };
            make(&c, r, h, segments, &a.shading(4)?)
        }
        "sphere" => {
            let a = of("can't make a sphere");
            let (c, r, segments) = (a.point(0, "the center")?, a.positive(1, "the radius")?, a.segments(2)?);
            let rings = a.count(3, "rings", DEFAULT_RINGS, MIN_RINGS, MAX_RINGS)?;
            sphere(&c, r, segments, rings, &a.shading(4)?)
        }
        "capsule" => {
            let a = of("can't make a capsule");
            let (c, r, h, segments) = (a.point(0, "the center")?, a.positive(1, "the radius")?, a.positive(2, "the height")?, a.segments(3)?);
            check_capsule(a.what, h, r)?;
            capsule(&c, r, h, segments, &a.shading(4)?)
        }
        "torus" => {
            let a = of("can't make a torus");
            let (c, big_r, r, segments) = (a.point(0, "the center")?, a.positive(1, "the ring radius")?, a.positive(2, "the tube radius")?, a.segments(3)?);
            let sides = a.count(4, "sides", DEFAULT_SEGMENTS, MIN_SEGMENTS, MAX_SIDES)?;
            check_tube(a.what, r, big_r)?;
            torus(&c, big_r, r, segments, sides, &a.shading(5)?)
        }
        "extrude" => {
            let a = of("can't extrude");
            prism(a.what, Points::Given(Some(a.at(0))), number(a.at(1)), number(a.at(2)), a.axis(3))
        }
        "loft" => loft_given(&of("can't loft")),
        "revolve" => {
            let a = of("can't revolve");
            let (segments, sweep) = (or_default(a.at(2), DEFAULT_SEGMENTS), or_default(a.at(3), 360.0));
            revolve_of(Points::Given(Some(a.at(0))), GivenAxis::Given(a.at(1)), &segments, &sweep, &|what| shading_of(what, a.at(4), &["shading"]))
        }
        "mesh" => mesh_given(&of("can't make a mesh")),
        "twisted" => twisted_given(&of("can't make a twisted face")),
        _ => section_loft(&SectionLoftSpec::from_value(args.first().unwrap_or(&Value::Undef), "spec")?),
    }
}

/// One builder's faces, from its arguments as given: null is a value here, and a refusal has no place or name added.
pub fn builder_faces(shape: &str, args: &[Value]) -> Result<Arc<Mesh>, SohError> {
    build(shape, args)
}

/// One shape's faces, by the same builders and checks as an edit's `{ shapes }`, for the app's Add menu. A refusal names
/// the shape: "shapeFaces (capsule): ...".
pub fn shape_faces(shape: &Value, args: &Value) -> Result<Arc<Mesh>, SohError> {
    let mut one = Map::new();
    one.insert("shape".to_owned(), shape.clone());
    one.insert("args".to_owned(), args.clone());
    let mut given = Map::new();
    given.insert("shapes".to_owned(), Value::List(vec![Value::Obj(one)]));
    Budget::default().shapes_at(&given, "shapeFaces", &|_| "shapeFaces".to_owned())
}

impl Budget {
    /// Counts `n` triangles built from shapes against the call, and refuses, naming `place`, once the call has built more
    /// than one may. For counts known when an edit is made: its shapes, and the faces a hull edit builds as it is made.
    pub fn spend(&mut self, place: &str, n: f64) -> Result<(), SohError> {
        self.triangles += n;
        if self.triangles <= max_shape_triangles() {
            return Ok(());
        }
        Err(SohError::new(format!(
            "{place}: the edits in this call have built {} from shapes so far, and one call may build at most {}, Drydock's safety limit (ten times what the game can hold). Split the work over several calls, or use fewer shapes or fewer segments",
            triangles(self.triangles),
            triangles(max_shape_triangles())
        )))
    }

    /// The mesh of faces given as shapes, `{ shapes: [{ shape, args }, ...] }`: theirs one after another. Refuses, naming
    /// `place`, a shape that isn't one, and a list that builds more than one call may, alone or with the rest of the call.
    /// Each shape is built only while the count is under the budget, so the most built past it is one capped shape.
    pub fn shape_mesh(&mut self, given: &Map, place: &str) -> Result<Arc<Mesh>, SohError> {
        self.shapes_at(given, place, &|i| format!("{place}.shapes[{i}]"))
    }

    fn shapes_at(&mut self, given: &Map, place: &str, at_of: &dyn Fn(usize) -> String) -> Result<Arc<Mesh>, SohError> {
        let fail = |why: String| Err(SohError::new(why));
        if let Some((k, _)) = given.iter().find(|(k, _)| **k != "shapes") {
            return fail(format!("{place} has no field \"{k}\"; faces as shapes are {{ shapes: [{{ shape, args }}, ...] }}"));
        }
        let shapes = match given.get("shapes") {
            Some(Value::List(l)) if !l.is_empty() => l,
            _ => return fail(format!("{place}.shapes must list at least one shape, as {{ shape, args }}")),
        };
        let mut made: Vec<Arc<Mesh>> = Vec::with_capacity(shapes.len());
        let mut total = 0.0;
        for (i, x) in shapes.iter().enumerate() {
            let at = at_of(i);
            let Value::Obj(x) = x else { return fail(format!("{at} must be a shape: {{ shape, args }}")) };
            if let Some((k, _)) = x.iter().find(|(k, _)| **k != "shape" && **k != "args") {
                return fail(format!("{at} has no field \"{k}\"; a shape is {{ shape, args }}"));
            }
            let named = match x.get("shape") {
                Some(Value::Str(s)) => SHAPE_SIGNATURES.iter().find(|(n, _)| n == s),
                _ => None,
            };
            let Some((shape, signature)) = named else {
                return fail(format!("{at}.shape is {}; the shapes are {}", quoted(x.get("shape")), SHAPE_SIGNATURES.map(|s| s.0).join(", ")));
            };
            let Some(Value::List(args)) = x.get("args") else { return fail(format!("{at}.args must be {shape}'s arguments in order: {signature}")) };
            // The builders are the api's: null is an argument left out, and a refusal has the builder's name in front.
            let args: Vec<Value> = args.iter().map(|v| if *v == Value::Null { Value::Undef } else { v.clone() }).collect();
            let m = build(shape, &args).map_err(|e| {
                let name = if e.message.starts_with(shape) { String::new() } else { format!("{shape}: ") };
                SohError::new(format!("{at} ({shape}): {name}{}", e.message))
            })?;
            // A loft lays its own.
            let m = if *shape == "sectionLoft" { m } else { laid_shape(&m) };
            let n = (m.corners_len() / 3) as f64;
            total += n;
            if total > max_shape_triangles() {
                return fail(format!(
                    "{at} ({shape}): the shapes up to here make {}, and one list of shapes may build at most {}, Drydock's safety limit (ten times what the game can hold). Use fewer shapes or fewer segments",
                    triangles(total),
                    triangles(max_shape_triangles())
                ));
            }
            self.spend(&format!("{at} ({shape})"), n)?;
            made.push(m);
        }
        if let [one] = &made[..] {
            return Ok(one.clone());
        }
        let mut b = MeshBuilder::new(total as usize, made.iter().map(|m| m.faces() as usize).sum());
        for m in &made {
            b.copy_faces(m, 0..m.faces());
        }
        Ok(b.finish(None))
    }

    /// The same as faces a caller gave. An op that wants a mesh takes `shape_mesh`.
    pub fn shapes(&mut self, given: &Map, place: &str) -> Result<Vec<FaceInput>, SohError> {
        Ok(face_inputs(&*self.shape_mesh(given, place)?))
    }
}

/// A mesh's faces as a caller gives them.
pub fn face_inputs(m: &Mesh) -> Vec<FaceInput> {
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    let corner = |c: u32| CornerInput { pos: *pos.at(c), uv: m.uv.at(c), nrm: *nrm.at(c), trailer: m.trailer(c).to_vec() };
    (0..m.faces())
        .map(|f| FaceInput {
            kind: m.kind(f),
            attr: m.attr(f).to_vec(),
            tris: m.tris(f).map(|t| [corner(t * 3), corner(t * 3 + 1), corner(t * 3 + 2)]).collect(),
            edges: m.face_edges(f).iter().map(|e| e.to_vec()).collect(),
            hint: m.hint(f),
            // A face that stands alone has a number of its own then, which says the same.
            group: m.groups.as_ref().map(|g| g.of[f as usize]),
        })
        .collect()
}

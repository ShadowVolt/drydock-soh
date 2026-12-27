// SPDX-License-Identifier: MIT
//! The rooms record as the file has it (companion/rooms.ts writeRooms and writeRoomsWith).

use super::given::{id_list, num_list, record, str_value, text_list, text_value, word, Out};
use super::rooms::{FIX_KINDS, GAPS, JOBS, LIGHTS, LINK_KINDS, MIDDLES, MODES, SURFACE, TO, WHOSE};
use crate::companion::*;
use crate::format::parts::PartId;
use crate::js::json::Map;
use crate::wire::Value;

fn n(x: f64) -> Value {
    Value::Num(x)
}

fn part(id: Option<PartId>) -> Value {
    id.map_or(Value::Null, |id| n(f64::from(id.0)))
}

fn or_null<T>(v: Option<&T>, f: impl Fn(&T) -> Value) -> Value {
    v.map_or(Value::Null, f)
}

fn all<T>(l: &[T], f: impl Fn(&T) -> Value) -> Value {
    Value::List(l.iter().map(f).collect())
}

fn kind(k: &str) -> Out {
    Out::new().put("kind", str_value(k))
}

/// Corners as the file has them, for a field of its own beside a record's (interior/outer.rs).
pub(crate) fn corners_value(l: &[Corner]) -> Value {
    corners(l)
}

fn corners(l: &[Corner]) -> Value {
    all(l, |c| Out::new().put("at", num_list(&c.at)).maybe("bulge", c.bulge.map(n)).done())
}

fn slope(s: &Slope) -> Value {
    Out::new().put("z", n(s.z)).put("x", n(s.x)).put("y", n(s.y)).done()
}

fn piece(p: &Piece) -> Value {
    let ceiling = match &p.ceiling {
        Ceiling::Slope(s) => slope(s),
        Ceiling::Dome { z, rise } => Out::new().put("z", n(*z)).put("rise", n(*rise)).done(),
    };
    Out::new().put("id", text_value(&p.id)).put("outline", corners(&p.outline)).put("floor", slope(&p.floor)).put("ceiling", ceiling).done()
}

fn down(d: &GravityDown) -> Value {
    match d {
        GravityDown::Flat { dir } => kind("flat").put("dir", num_list(dir)),
        GravityDown::Point { at, inward } => kind("point").put("at", num_list(at)).put("to", word(*inward, TO)),
        GravityDown::Line { at, along, inward } => kind("line").put("at", num_list(at)).put("along", num_list(along)).put("to", word(*inward, TO)),
        GravityDown::Floor => kind("floor"),
        GravityDown::Curve { frame, path, closed, inward } => kind("curve").put("frame", num_list(frame)).put("path", corners(path)).put("closed", Value::Bool(*closed)).put("to", word(*inward, TO)),
    }
    .done()
}

fn run_shape(s: &RunShape) -> Value {
    let section = |x: &RunSection| Out::new().put("id", text_value(&x.id)).put("at", n(x.at)).put("places", all(&x.places, |p| num_list(p))).put("radii", num_list(&x.radii)).done();
    Out::new().put("corners", all(&s.corners, text_value)).put("half", Value::Bool(s.half)).put("smooth", Value::Bool(s.smooth)).put("sections", all(&s.sections, section)).done()
}

fn run(r: &Run) -> Value {
    let leg = |l: &Leg| Out::new().put("id", text_value(&l.id)).put("to", num_list(&l.to)).maybe("bulge", l.bulge.map(n)).maybe("jog", l.jog.then_some(Value::Bool(true))).maybe("facing", l.facing.as_ref().map(|d| num_list(d))).maybe("roll", l.roll.map(n)).done();
    let out = Out::new().put("start", num_list(&r.start)).put("legs", all(&r.legs, leg)).put("closed", Value::Bool(r.closed));
    out.put("width", n(r.width)).put("height", n(r.height)).maybe("down", r.down.as_ref().map(down)).maybe("shape", r.shape.as_ref().map(|s| run_shape(s))).done()
}

fn space(s: &Space) -> Value {
    let pieces = |l: &[Piece]| all(l, piece);
    match s {
        Space::Pieces(l) => kind("pieces").put("pieces", pieces(l)),
        Space::Run(r) => kind("run").put("run", run(r)),
        Space::Parts(ids) => kind("parts").put("ids", id_list(ids)),
        Space::Hull { ids, at } => kind("hull").put("ids", id_list(ids)).put("at", num_list(at)),
        Space::Filled { of, inset_ft } => kind("filled").put("of", id_list(of)).put("insetFt", n(*inset_ft)),
        Space::Body(b) => kind("body").put("body", super::body::write_body(b)),
        Space::Fit { of, options: o, pieces: l } => {
            let options = Out::new().put("headroomFt", n(o.headroom_ft)).put("maxSlopeDeg", n(o.max_slope_deg)).put("insetFt", n(o.inset_ft)).put("floorFt", n(o.floor_ft)).put("sideFt", n(o.side_ft)).put("maxFaces", n(o.max_faces));
            kind("fit").put("of", id_list(of)).put("options", options.done()).put("pieces", pieces(l))
        }
    }
    .done()
}

fn written(w: &Written) -> Value {
    all(w, |a| all(a, |l| num_list(l)))
}

/// A part Drydock made or found for a room or a link, as the file has it.
fn owned(p: &OwnedPart) -> Value {
    let mark = |m: &SurfaceMark| Out::new().put("key", text_value(&m.key)).put("whose", word(m.users, WHOSE)).put("written", written(&m.written)).put("looks", text_value(&m.looks)).done();
    let out = Out::new().put("part", part(p.part)).put("job", word(p.job, JOBS)).put("key", text_value(&p.key)).put("whose", word(p.users, WHOSE));
    out.put("written", or_null(p.written.as_ref(), |w| written(w))).put("settings", text_value(&p.settings)).maybe("surfaces", p.surfaces.as_ref().map(|l| all(l, mark))).done()
}

fn light_fix(f: &LightFix) -> Value {
    let boxed = |b: &FixBox| Out::new().put("at", num_list(&b.at)).put("size", num_list(&b.size)).done();
    let regrouped = |r: &Regrouped| Out::new().put("part", part(Some(r.part))).put("group", or_null(r.group.as_ref(), text_value)).done();
    let glass = |g: &FixGlass| Out::new().put("part", part(Some(g.part))).put("faces", num_list(&g.faces.iter().map(|x| f64::from(*x)).collect::<Vec<_>>())).done();
    let out = Out::new().put("kind", word(f.kind, FIX_KINDS)).put("of", id_list(&f.of)).put("boxes", all(&f.boxes, boxed));
    out.put("regrouped", all(&f.regrouped, regrouped)).maybe("glass", f.glass.as_ref().map(glass)).done()
}

pub(super) fn room(r: &RoomRecord) -> Value {
    let walked = match &r.walked {
        Walked::Seen => str_value("seen"),
        Walked::Nowhere => Value::Null,
        Walked::Space(s) => space(s),
    };
    let named = |p: &Option<Vec<Text>>| or_null(p.as_ref(), |l| text_list(l));
    let light = |l: &LightArea| Out::new().put("group", text_value(&l.group)).put("light", word(l.light, LIGHTS)).put("sunlit", Value::Bool(l.sunlit)).put("pieces", named(&l.pieces)).maybe("fix", l.fix.as_ref().map(light_fix)).done();
    let gravity = |g: &GravityArea| Out::new().put("mode", word(g.on, MODES)).put("down", down(&g.down)).put("middle", word(g.weightless, MIDDLES)).put("pieces", named(&g.pieces)).maybe("turnDeg", g.turn_deg.map(n)).done();
    let used = |u: &RoomUse| Out::new().put("part", part(Some(u.part))).put("to", part(Some(u.to))).put("at", num_list(&u.at)).done();
    let s = &r.surfaces;
    Out::over(&r.extra)
        .put("name", text_value(&r.name))
        .put("frame", num_list(&r.frame))
        .put("seen", space(&r.seen))
        .put("walked", walked)
        .put("surfaces", Out::new().put("floor", word(s.floor, SURFACE)).put("walls", word(s.walls, SURFACE)).put("ceiling", word(s.ceiling, SURFACE)).done())
        .put("light", all(&r.light, light))
        .put("gravity", all(&r.gravity, gravity))
        .put("crew", Value::Bool(r.crew))
        .put("access", n(f64::from(r.access)))
        .put("sight", Value::Bool(r.sight))
        .put("corridor", Value::Bool(r.corridor))
        .put("inside", text_list(&r.inside))
        .put("belongs", Out::new().put("add", id_list(&r.belongs.add)).put("remove", id_list(&r.belongs.remove)).done())
        .put("openEdges", text_list(&r.open_edges))
        .maybe("note", r.note.as_ref().map(|x| Out::new().put("text", text_value(&x.text)).put("pictures", text_list(&x.pictures)).done()))
        .put("uses", all(&r.uses, used))
        .put("parts", all(&r.parts, owned))
        .put("crawl", Value::Bool(r.crawl))
        .done()
}

pub(super) fn link(l: &RoomLink) -> Value {
    let on = |o: &LinkOn| Out::new().maybe("piece", o.piece.as_ref().map(text_value)).maybe("edge", o.edge.map(n)).maybe("leg", o.leg.as_ref().map(text_value)).maybe("t", o.t.map(n)).done();
    let end = |e: &LinkEnd| match e {
        LinkEnd::Outside { at } => Out::new().put("outside", Value::Bool(true)).put("at", num_list(at)).done(),
        LinkEnd::Room { room, at, on: o } => Out::new().put("room", text_value(room)).put("at", num_list(at)).maybe("on", o.as_ref().map(on)).done(),
    };
    Out::over(&l.extra)
        .put("kind", word(l.kind, LINK_KINDS))
        .put("ends", all(&l.ends, end))
        .put("outline", corners(&l.outline))
        .put("part", part(l.part))
        .put("planned", Value::Bool(l.planned))
        .put("gap", or_null(l.gap.as_ref(), |g| Out::new().put("why", word(g.why, GAPS)).put("at", num_list(&g.at)).done()))
        .put("crew", Value::Bool(l.crew))
        .put("parts", all(&l.parts, owned))
        .done()
}

/// The entry as the file holds it: unknown keys as read, then the entry's own over the records kept aside.
pub(super) fn write_rooms(e: &RoomsEntry, unused: Option<&RoomsUnused>) -> Map {
    let aside = |f: fn(&RoomsUnused) -> &Extra| unused.and_then(|u| f(u).as_deref());
    let mut rooms = aside(|u| &u.rooms).cloned().unwrap_or_default();
    e.rooms.iter().for_each(|(k, r)| drop(rooms.insert_key(k.clone(), room(r))));
    let out = Out::over(&e.extra).put("v", n(1.0)).put("next", n(e.next));
    let out = match &e.players {
        None => out,
        Some(p) => {
            let sizes = Out::new().put("eyeFt", n(p.eye_ft));
            out.put("players", match p.largest_eye_ft {
                None => sizes,
                Some(x) => sizes.put("largestEyeFt", n(x)),
            }.done())
        }
    };
    out
        .put("rooms", Value::Obj(rooms))
        .put("links", Value::Obj(record(aside(|u| &u.links), &e.links, |l| link(l))))
        .0
}

// SPDX-License-Identifier: MIT
//! glTF 2.0, as JSON with its buffers embedded (data: URIs) or as GLB (the binary container), read by hand from the Khronos
//! glTF 2.0 specification: the default scene's node tree with each node's matrix or translation, rotation and scale, and
//! every triangle primitive's POSITION, TEXCOORD_0, indices and material name, with its NORMAL and COLOR_0 when the importer
//! asks for them. Skins, morph targets and animation are passed over. The game has no glTF reader, so nothing here is
//! ported. An accessor's numbers are read from the file's own bytes as they are asked for, with no copy.

use crate::format::errors::SohError;
use crate::import::raw::{admit, hard_limit, import_error, text_of, CornerData, MeshWants, RawBuilder, RawMesh, TriangleLimit, MAX_TRIANGLES};
use crate::js::json::{parse, Map};
use crate::js::jsnum::{is_js_whitespace, js_max, to_js_string, to_locale_en_us};
use crate::model::args::{js_text, quoted, units_of};
use crate::planned::Makers;
use crate::vec3::{each, Vec3};
use crate::wire::Value;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Column-major, as glTF writes a node's matrix.
type M4 = [f64; 16];

const GLB_MAGIC: u32 = 0x46546c67; // "glTF"
const CHUNK_JSON: u32 = 0x4e4f534a; // "JSON"
const CHUNK_BIN: u32 = 0x004e4942; // "BIN\0"
/// Extensions that change how geometry is stored, which this reader doesn't decode.
const UNREAD_GEOMETRY: [&str; 2] = ["KHR_draco_mesh_compression", "EXT_meshopt_compression"];
/// The most numbers all the accessors a file's meshes use may hold between them: 16 a triangle at MAX_TRIANGLES. A model at
/// MAX_TRIANGLES, unindexed, with UVs, needs 15 a triangle. A bound on the work, as an accessor with no buffer view stands
/// for zeros that take no bytes of the file. A choice.
const MAX_ACCESSOR_VALUES: f64 = 16.0 * MAX_TRIANGLES;
/// The deepest a node tree may go. glTF sets no limit; 1,024 levels is far past any exported scene graph. A choice.
pub const MAX_NODE_DEPTH: u32 = 1024;

fn grouped(x: f64) -> String {
    to_locale_en_us(x, 0, 3)
}

/// The numbers a type has.
fn components(ty: &str) -> usize {
    match ty {
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" | "MAT2" => 4,
        "MAT3" => 9,
        "MAT4" => 16,
        _ => 1,
    }
}

/// A componentType: its size in bytes, the divisor of a normalized value (f = max(c / divisor, -1)), and its name.
fn component_type(ct: f64) -> Option<(usize, f64, &'static str)> {
    Some(match ct {
        5120.0 => (1, 127.0, "signed bytes"),
        5121.0 => (1, 255.0, "unsigned bytes"),
        5122.0 => (2, 32767.0, "signed shorts"),
        5123.0 => (2, 65535.0, "unsigned shorts"),
        5125.0 => (4, 0.0, "unsigned 32-bit integers"),
        5126.0 => (4, 0.0, "floats"),
        _ => return None,
    })
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// The triangles of a glTF file: GLB when it starts with GLB's magic, else glTF JSON. (`limit` is `hard_limit` when left out.)
pub fn parse_gltf(data: &[u8], limit: Option<&TriangleLimit<'_>>, wants: MeshWants) -> Result<RawMesh, SohError> {
    if data.is_empty() {
        return Err(import_error("glTF", "the file is empty"));
    }
    let hard = hard_limit("glTF");
    let limit = limit.unwrap_or(&hard);
    if data.len() >= 4 && u32_at(data, 0) == GLB_MAGIC {
        return parse_glb(data, Some(limit), wants);
    }
    from_document(&parse_json(data, "glTF")?, None, "glTF", limit, wants)
}

/// The triangles of a GLB file: its JSON chunk and, when it has one, its BIN chunk (buffer 0's data). Refuses an empty file,
/// one that isn't GLB version 2, or one cut short. (`limit` is `hard_limit` when left out.)
pub fn parse_glb(data: &[u8], limit: Option<&TriangleLimit<'_>>, wants: MeshWants) -> Result<RawMesh, SohError> {
    let what = "GLB";
    let no = |why: &str| Err(import_error(what, why));
    let hard = hard_limit(what);
    let limit = limit.unwrap_or(&hard);
    if data.is_empty() {
        return no("the file is empty");
    }
    if data.len() < 12 {
        return no(&format!("it is truncated: {} bytes, shorter than GLB's 12-byte header", data.len()));
    }
    if u32_at(data, 0) != GLB_MAGIC {
        // A .gltf given as GLB: read it as what it is.
        if matches!(data[0], 0x7b | 0xef | 0x20 | 0x0a | 0x0d | 0x09) {
            return from_document(&parse_json(data, "glTF")?, None, "glTF", limit, wants);
        }
        return no("it doesn't start with GLB's magic 'glTF'");
    }
    let version = u32_at(data, 4);
    if version != 2 {
        return no(&format!("it is GLB version {version}; only version 2 (glTF 2.0) is read"));
    }
    let length = u32_at(data, 8) as usize;
    if length > data.len() {
        return no(&format!("it is truncated: its header says {} bytes, but the file has {}", grouped(length as f64), grouped(data.len() as f64)));
    }
    let mut at = 12;
    let (mut json, mut bin): (Option<Map>, Option<&[u8]>) = (None, None);
    while at + 8 <= length {
        let (size, ty, start) = (u32_at(data, at) as usize, u32_at(data, at + 4), at + 8);
        let Some(end) = start.checked_add(size).filter(|e| *e <= length) else {
            return no(&format!("it is truncated: a chunk at byte {at} says {} bytes, past the end of the file", grouped(size as f64)));
        };
        let body = &data[start..end];
        if json.is_none() {
            if ty != CHUNK_JSON {
                return no("its first chunk isn't the JSON chunk");
            }
            json = Some(parse_json(body, what)?);
        } else if ty == CHUNK_BIN && bin.is_none() {
            bin = Some(body);
        }
        at = end;
    }
    let Some(json) = json else { return no("it is truncated: it has no JSON chunk") };
    from_document(&json, bin, what, limit, wants)
}

fn parse_json(bytes: &[u8], what: &str) -> Result<Map, SohError> {
    let text = text_of(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    match parse(text) {
        Err(e) => Err(import_error(what, &format!("its JSON doesn't parse ({})", e.message))),
        Ok(Value::Obj(m)) => Ok(m),
        Ok(_) => Err(import_error(what, "its JSON is not a glTF document (an object)")),
    }
}

/// Base64 (RFC 4648), blanks ignored. None when the text isn't base64.
fn base64(s: &str) -> Option<Vec<u8>> {
    let clean = || s.chars().filter(|c| !is_js_whitespace(*c));
    let (mut body, mut pads) = (0usize, 0);
    for c in clean() {
        match c {
            '=' => pads += 1,
            'A'..='Z' | 'a'..='z' | '0'..='9' | '+' | '/' if pads == 0 => body += 1,
            _ => return None,
        }
    }
    if pads > 2 || (body + pads) % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(body * 3 / 4);
    let (mut bits, mut held) = (0u32, 0);
    for c in clean().take(body) {
        let v = match c {
            'A'..='Z' => c as u32 - 65,
            'a'..='z' => c as u32 - 71,
            '0'..='9' => c as u32 + 4,
            '+' => 62,
            _ => 63,
        };
        bits = bits << 6 | v;
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
        }
    }
    Some(out)
}

/// decodeURIComponent, as UTF-8; None for what it refuses.
fn percent_decoded(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    let hex = |i: usize| b.get(i).and_then(|c| (*c as char).to_digit(16));
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'%' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        // The escapes side by side make whole characters.
        let from = out.len();
        while b.get(i) == Some(&b'%') {
            out.push((hex(i + 1)? * 16 + hex(i + 2)?) as u8);
            i += 3;
        }
        std::str::from_utf8(&out[from..]).ok()?;
    }
    Some(out)
}

fn list<'a>(m: &'a Map, key: &str) -> &'a [Value] {
    if let Some(Value::List(l)) = m.get(key) { l } else { &[] }
}

fn whole(v: Option<&Value>) -> Option<f64> {
    if let Some(Value::Num(x)) = v { (x.is_finite() && x.trunc() == *x && *x >= 0.0).then_some(*x) } else { None }
}

/// The object at a place a file names; None when there is none.
fn object_at<'a>(l: &'a [Value], i: Option<&Value>) -> Option<(usize, &'a Map)> {
    let i = whole(i).filter(|i| *i < l.len() as f64)? as usize;
    if let Value::Obj(m) = &l[i] { Some((i, m)) } else { None }
}

/// The attributes of a primitive that makes faces, with its mode; None for points (0) and lines (1-3), and for one with no
/// positions: nothing to draw (glTF 2.0 §3.7.2.1).
fn drawn(prim: &Map) -> Option<(u8, &Map, &Value)> {
    let mode = match prim.get("mode") {
        None => 4,
        Some(Value::Num(m)) if (4.0..=6.0).contains(m) && m.trunc() == *m => *m as u8,
        Some(_) => return None,
    };
    let Some(Value::Obj(attrs)) = prim.get("attributes") else { return None };
    Some((mode, attrs, attrs.get("POSITION")?))
}

/// A file's text, which may hold half a surrogate pair.
fn text(v: &Value) -> Option<Cow<'_, str>> {
    if let Value::Str(s) = v { Some(Cow::Borrowed(s)) } else { units_of(v).map(|u| Cow::Owned(String::from_utf16_lossy(&u))) }
}

/// An accessor, checked: its numbers are read from the buffer when asked for.
struct Accessor<'d> {
    /// None for one with no buffer view: all zeros (glTF 2.0 §3.6.2.4).
    buffer: Option<Rc<Cow<'d, [u8]>>>,
    from: usize,
    stride: usize,
    ct: u32,
    size: usize,
    /// The divisor of a normalized value, 0 for the value as it is.
    norm: f64,
    count: usize,
}

impl Accessor<'_> {
    /// Component `c` of element `e`.
    fn at(&self, e: usize, c: usize) -> f64 {
        let Some(b) = &self.buffer else { return 0.0 };
        let b = &b[self.from + e * self.stride + c * self.size..];
        let x = match self.ct {
            5120 => f64::from(b[0] as i8),
            5121 => f64::from(b[0]),
            5122 => f64::from(i16::from_le_bytes([b[0], b[1]])),
            5123 => f64::from(u16::from_le_bytes([b[0], b[1]])),
            5125 => f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            _ => f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        };
        if self.norm != 0.0 { js_max(x / self.norm, -1.0) } else { x }
    }

    fn three(&self, e: usize) -> Vec3 {
        [self.at(e, 0), self.at(e, 1), self.at(e, 2)]
    }
}

/// A parsed document, and what has been read of it.
struct Document<'d> {
    what: &'d str,
    /// GLB's BIN chunk, buffer 0 when that has no uri.
    bin: Option<&'d [u8]>,
    buffers: &'d [Value],
    views: &'d [Value],
    accessors: &'d [Value],
    meshes: &'d [Value],
    materials: &'d [Value],
    buffers_read: HashMap<usize, Rc<Cow<'d, [u8]>>>,
    /// Each is checked once, however many primitives and nodes use it.
    accessors_read: HashMap<usize, Rc<Accessor<'d>>>,
    held: f64,
}

impl<'d> Document<'d> {
    fn no<T>(&self, why: &str) -> Result<T, SohError> {
        Err(import_error(self.what, why))
    }

    fn buffer(&mut self, i: f64) -> Result<Rc<Cow<'d, [u8]>>, SohError> {
        let n = self.buffers.len();
        let Some((at, b)) = object_at(self.buffers, Some(&Value::Num(i))) else {
            return self.no(&format!("buffer {} is missing (the file lists {n} buffer{})", to_js_string(i), if n == 1 { "" } else { "s" }));
        };
        if let Some(hit) = self.buffers_read.get(&at) {
            return Ok(hit.clone());
        }
        let bytes = match b.get("uri") {
            None => match self.bin {
                Some(bin) if at == 0 => Cow::Borrowed(bin),
                _ => return self.no(&format!("buffer {at} is missing: it has no uri, and only a GLB's first buffer may leave it out")),
            },
            Some(Value::Str(uri)) if uri.starts_with("data:") => {
                let (head, body) = uri["data:".len()..].split_once(',').unwrap_or((&uri["data:".len()..], ""));
                let decoded = if head.ends_with(";base64") { base64(body) } else { percent_decoded(body) };
                let Some(decoded) = decoded else { return self.no(&format!("buffer {at}'s data: URI doesn't decode")) };
                Cow::Owned(decoded)
            }
            uri => return self.no(&format!("buffer {at} is in an outside file, {}: only buffers inside the file are read (export as .glb, or as glTF Embedded)", quoted(uri))),
        };
        let Some(n) = whole(b.get("byteLength")) else { return self.no(&format!("buffer {at} has no byteLength")) };
        if (bytes.len() as f64) < n {
            return self.no(&format!("buffer {at} is truncated: it says {} bytes but holds {}", grouped(n), grouped(bytes.len() as f64)));
        }
        let bytes = Rc::new(bytes);
        self.buffers_read.insert(at, bytes.clone());
        Ok(bytes)
    }

    /// Accessor `i`, checked against its type; `role` names it in a refusal.
    fn accessor(&mut self, i: &Value, types: &[&str], role: &str) -> Result<Rc<Accessor<'d>>, SohError> {
        let Some((i, a)) = object_at(self.accessors, Some(i)) else { return self.no(&format!("{role}'s accessor {} is missing", js_text(Some(i)))) };
        let place = format!("accessor {i} ({role})");
        let ty = match a.get("type") {
            Some(Value::Str(t)) if types.contains(&t.as_str()) => t,
            t => return self.no(&format!("{place} is {}, not {}", js_text(t), types.join(" or "))),
        };
        if let Some(hit) = self.accessors_read.get(&i) {
            return Ok(hit.clone());
        }
        let read = Rc::new(self.read_accessor(a, ty, &place)?);
        self.accessors_read.insert(i, read.clone());
        Ok(read)
    }

    fn read_accessor(&mut self, a: &'d Map, ty: &str, place: &str) -> Result<Accessor<'d>, SohError> {
        let ct = if let Some(Value::Num(ct)) = a.get("componentType") { *ct } else { 0.0 };
        let Some((size, norm, _)) = component_type(ct) else { return self.no(&format!("{place} has an unknown componentType {}", js_text(a.get("componentType")))) };
        let Some(count) = whole(a.get("count")) else { return self.no(&format!("{place} has no count")) };
        if a.get("sparse").is_some() {
            return self.no(&format!("{place} is sparse, which this importer doesn't read"));
        }
        let n = components(ty);
        let values = count * n as f64;
        if self.held + values > MAX_ACCESSOR_VALUES {
            return self.no(&format!("{place} has {} elements, which with the accessors read before it pass the {} numbers this importer holds", grouped(count), grouped(MAX_ACCESSOR_VALUES)));
        }
        self.held += values;
        let norm = if a.get("normalized") == Some(&Value::Bool(true)) { norm } else { 0.0 };
        let mut out = Accessor { buffer: None, from: 0, stride: 0, ct: ct as u32, size, norm, count: count as usize };
        let Some(view_at) = a.get("bufferView") else { return Ok(out) };
        let shown = js_text(Some(view_at));
        let Some((_, view)) = object_at(self.views, Some(view_at)) else { return self.no(&format!("{place}'s buffer view {shown} is missing")) };
        let Some(in_buffer) = whole(view.get("buffer")) else { return self.no(&format!("buffer view {shown} names no buffer")) };
        let bytes = self.buffer(in_buffer)?;
        let or_0 = |v: Option<&Value>| if v.is_none() { Some(0.0) } else { whole(v) };
        let (Some(v_off), Some(v_len)) = (or_0(view.get("byteOffset")), whole(view.get("byteLength"))) else {
            return self.no(&format!("buffer view {shown} has no byteLength or a bad byteOffset"));
        };
        if v_off + v_len > bytes.len() as f64 {
            return self.no(&format!("buffer view {shown} runs past the end of buffer {}", to_js_string(in_buffer)));
        }
        let Some(a_off) = or_0(a.get("byteOffset")) else { return self.no(&format!("{place} has a bad byteOffset")) };
        let elem = (n * size) as f64;
        let stride = if let Some(s) = view.get("byteStride") { whole(Some(s)).filter(|s| *s >= elem) } else { Some(elem) };
        let Some(stride) = stride else { return self.no(&format!("buffer view {shown} has a byteStride smaller than its elements")) };
        if count > 0.0 && a_off + (count - 1.0) * stride + elem > v_len {
            return self.no(&format!("{place} runs past the end of its buffer view: {} elements don't fit in {} bytes", grouped(count), grouped(v_len)));
        }
        if count > 0.0 {
            out.buffer = Some(bytes);
            out.from = (v_off + a_off) as usize;
            out.stride = stride as usize;
        }
        Ok(out)
    }

    /// A primitive's material as the importer names it: the material's name, or for one with none 'material <i>', or
    /// 'material <i> (unnamed)' (then '(unnamed 2)' and so on) when a named material already has that name. Two materials
    /// with one name share it, and so one slot. Choices: glTF doesn't require names, and Blender always writes them.
    fn material_name(&self, mi: &Value, role: &str) -> Result<String, SohError> {
        let n = self.materials.len();
        let Some((i, m)) = object_at(self.materials, Some(mi)) else {
            return self.no(&format!("{role} names material {}, which is missing (the file lists {n} material{})", quoted(Some(mi)), if n == 1 { "" } else { "s" }));
        };
        if let Some(name) = m.get("name").and_then(text) {
            return Ok(name.into_owned());
        }
        let real: HashSet<Cow<'_, str>> = self.materials.iter().filter_map(|m| if let Value::Obj(m) = m { m.get("name").and_then(text) } else { None }).collect();
        let mut name = format!("material {i}");
        let mut k = 1;
        while real.contains(name.as_str()) {
            name = if k == 1 { format!("material {i} (unnamed)") } else { format!("material {i} (unnamed {k})") };
            k += 1;
        }
        Ok(name)
    }

    fn add_mesh(&mut self, b: &mut RawBuilder<'_>, inst: &Instance, wants: MeshWants) -> Result<(), SohError> {
        let world = &inst.world;
        let Some((mi, mesh)) = object_at(self.meshes, Some(&inst.mesh)) else { return self.no(&format!("{} names mesh {}, which is missing", inst.place, js_text(Some(&inst.mesh)))) };
        let flip = det3(world) < 0.0;
        // Normals go through the node's matrix by its inverse transpose.
        let nm = wants.normals.then(|| normal_matrix(world));
        for (pi, prim) in list(mesh, "primitives").iter().enumerate() {
            let Value::Obj(prim) = prim else { continue };
            let Some((mode, attrs, position)) = drawn(prim) else { continue };
            let role = format!("mesh {mi} primitive {pi}");
            let pos = self.accessor(position, &["VEC3"], &format!("{role} POSITION"))?;
            let fewer = |d: &Self, a: &Accessor<'_>, name: &str| if a.count < pos.count { d.no(&format!("{role}'s {name} has {} elements, fewer than its {} positions", a.count, pos.count)) } else { Ok(()) };
            let uv = attrs.get("TEXCOORD_0").map(|a| self.accessor(a, &["VEC2"], &format!("{role} TEXCOORD_0"))).transpose()?;
            uv.as_ref().map_or(Ok(()), |a| fewer(self, a, "TEXCOORD_0"))?;
            let nrm = attrs.get("NORMAL").filter(|_| wants.normals).map(|a| self.accessor(a, &["VEC3"], &format!("{role} NORMAL"))).transpose()?;
            nrm.as_ref().map_or(Ok(()), |a| fewer(self, a, "NORMAL"))?;
            let color = attrs.get("COLOR_0").filter(|_| wants.colors);
            if let Some((_, ca)) = object_at(self.accessors, color) {
                // glTF 2.0 allows COLOR_n as float, or as normalized unsigned byte or short, VEC3 or VEC4; anything else is
                // refused before it is read.
                let ct = if let Some(Value::Num(ct)) = ca.get("componentType") { *ct } else { 0.0 };
                let normalized = ca.get("normalized") == Some(&Value::Bool(true));
                if !(if ct == 5126.0 { !normalized } else { (ct == 5121.0 || ct == 5123.0) && normalized }) {
                    let kind = component_type(ct).map_or_else(|| format!("componentType {}", js_text(ca.get("componentType"))), |c| c.2.to_owned());
                    let normalized = if normalized { "normalized " } else { "" };
                    return self.no(&format!("{role}'s COLOR_0 is {normalized}{kind}; glTF's vertex colors are floats, or normalized unsigned bytes or shorts"));
                }
            }
            let col = color.map(|a| self.accessor(a, &["VEC3", "VEC4"], &format!("{role} COLOR_0"))).transpose()?;
            col.as_ref().map_or(Ok(()), |a| fewer(self, a, "COLOR_0"))?;
            let material = match prim.get("material") {
                None => -1,
                Some(m) => b.material_id(&self.material_name(m, &role)?),
            };
            let indices = prim.get("indices").map(|i| self.accessor(i, &["SCALAR"], &format!("{role} indices"))).transpose()?;
            if let Some(ia) = &indices {
                if !matches!(ia.ct, 5121 | 5123 | 5125) {
                    return self.no(&format!("{role}'s indices are not unsigned whole numbers"));
                }
                if let Some(k) = (0..ia.count).find(|k| ia.at(*k, 0) >= pos.count as f64) {
                    return self.no(&format!("{role} index {k} is {}, but there are {} positions", to_js_string(ia.at(k, 0)), pos.count));
                }
            }
            let vertex = |k: usize| indices.as_ref().map_or(k, |ia| ia.at(k, 0) as usize);
            // Corners in world space.
            let corner = |v: usize| -> Vec3 {
                let [x, y, z] = pos.three(v);
                std::array::from_fn(|r| world[r] * x + world[4 + r] * y + world[8 + r] * z + world[12 + r])
            };
            // The game's UV convention: glTF's v runs down from the image's top-left (glTF 2.0 §3.7.2.1), the game's runs up.
            let tex = |v: usize| uv.as_ref().map(|a| [a.at(v, 0), 1.0 - a.at(v, 1)]);
            let normal = |v: usize| -> Option<Vec3> {
                let (a, nm) = (nrm.as_ref()?, nm.as_ref()?);
                let [x, y, z] = a.three(v);
                Some(std::array::from_fn(|r| nm[r] * x + nm[3 + r] * y + nm[6 + r] * z))
            };
            // Linear, as glTF 2.0 defines COLOR_0; the importer encodes it to sRGB. A VEC4 color's alpha is passed over: the
            // game's glow ignores it (OpenShoresMain@5972fc2 src/lib/math/auscface.h:404, "Alpha ignored";
            // OpenShoresMain@5972fc2 src/lib/graphics/auglsl.cpp:311-313).
            let shown = |v: usize| col.as_ref().map(|a| a.three(v));
            let n = indices.as_ref().map_or(pos.count, |ia| ia.count);
            let tris = if mode == 4 { n / 3 } else { n.saturating_sub(2) };
            for t in 0..tris {
                let [i, j, k] = match mode {
                    4 => [3 * t, 3 * t + 1, 3 * t + 2],
                    // Strip: triangle t is (t, t + 1 + t % 2, t + 2 - t % 2) (glTF 2.0 §3.7.2.1).
                    5 => [t, t + 1 + t % 2, t + 2 - t % 2],
                    // Fan: triangle t is (t + 1, t + 2, 0).
                    _ => [t + 1, t + 2, 0],
                };
                // A node whose transform mirrors (a negative determinant) turns the winding round (glTF 2.0 §3.7.4).
                let at = each(if flip { [i, k, j] } else { [i, j, k] }, vertex);
                let more = CornerData { uvs: each(at, tex), normals: each(at, normal), colors: each(at, shown), material, ..CornerData::default() };
                b.tri(each(at, corner), &more, &|| format!("{role} triangle {}", t + 1))?;
            }
        }
        Ok(())
    }
}

/// A mesh placed by a node, or by the file itself.
struct Instance {
    mesh: Value,
    world: M4,
    place: String,
}

/// The mesh in a parsed document. The node trees are walked first, with no recursion; then the triangles every mesh instance
/// will give are counted from its accessors' counts, and the file is refused past `limit` before any accessor is read.
fn from_document(doc: &Map, bin: Option<&[u8]>, what: &str, limit: &TriangleLimit<'_>, wants: MeshWants) -> Result<RawMesh, SohError> {
    let no = |why: &str| Err(import_error(what, why));
    let version = if let Some(Value::Obj(asset)) = doc.get("asset") { asset.get("version").and_then(text) } else { None };
    if !version.as_ref().is_some_and(|v| v.starts_with("2.")) {
        return no(&format!("it is glTF {}; only glTF 2.0 is read", version.map_or_else(|| "without an asset version".to_owned(), |v| format!("version {v}"))));
    }
    if let Some(ext) = list(doc, "extensionsRequired").iter().find_map(|e| if let Value::Str(e) = e { UNREAD_GEOMETRY.contains(&e.as_str()).then_some(e) } else { None }) {
        return no(&format!("it needs the extension {ext}, whose compressed geometry this importer doesn't read (export without compression)"));
    }
    let [buffers, views, accessors, meshes, nodes, materials] = ["buffers", "bufferViews", "accessors", "meshes", "nodes", "materials"].map(|k| list(doc, k));
    let mut d = Document { what, bin, buffers, views, accessors, meshes, materials, buffers_read: HashMap::new(), accessors_read: HashMap::new(), held: 0.0 };
    // The default scene's node trees; without scenes, every node no other names as a child; without nodes, every mesh.
    let scenes = list(doc, "scenes");
    let instances = if !scenes.is_empty() {
        let zero = Value::Num(0.0);
        let at = doc.get("scene").unwrap_or(&zero);
        let Some((_, scene)) = object_at(scenes, Some(at)) else { return no(&format!("its default scene {} is missing", js_text(Some(at)))) };
        walk_nodes(nodes, list(scene, "nodes"), what)?
    } else if !nodes.is_empty() {
        let children: HashSet<usize> = nodes.iter().filter_map(|n| if let Value::Obj(n) = n { Some(list(n, "children")) } else { None }).flatten().filter_map(|c| whole(Some(c))).map(|c| c as usize).collect();
        let roots: Vec<Value> = (0..nodes.len()).filter(|i| !children.contains(i)).map(|i| Value::Num(i as f64)).collect();
        walk_nodes(nodes, &roots, what)?
    } else {
        (0..meshes.len()).map(|mi| Instance { mesh: Value::Num(mi as f64), world: IDENTITY, place: "the file".to_owned() }).collect()
    };
    // The triangles each instance's primitives will give, from the accessors' counts, before any accessor is read.
    let mut total = 0.0;
    let mut uvs = false;
    for inst in &instances {
        // A mesh that isn't there is named when it is added.
        let Some((_, mesh)) = object_at(meshes, Some(&inst.mesh)) else { continue };
        for prim in list(mesh, "primitives") {
            let Value::Obj(prim) = prim else { continue };
            let Some((mode, attrs, position)) = drawn(prim) else { continue };
            uvs |= attrs.get("TEXCOORD_0").is_some();
            let k = object_at(accessors, Some(prim.get("indices").unwrap_or(position))).and_then(|(_, a)| whole(a.get("count"))).unwrap_or(0.0);
            total += if mode == 4 { (k / 3.0).floor() } else { js_max(0.0, k - 2.0) };
        }
    }
    admit(limit, total)?;
    let mut b = RawBuilder::new(what, limit, wants, total as usize, uvs);
    for inst in &instances {
        d.add_mesh(&mut b, inst, wants)?;
    }
    b.finish()
}

/// Walks the node trees from `roots`, depth first and in the file's order, with an explicit stack, and gives each node's mesh
/// with its world matrix. Refuses a node that is missing, one reached a second time (a node with two parents, or named twice)
/// or that is its own ancestor, since the glTF 2.0 specification ("Nodes and Hierarchy") has the nodes form disjoint strict
/// trees, and a tree deeper than MAX_NODE_DEPTH.
fn walk_nodes(nodes: &[Value], roots: &[Value], what: &str) -> Result<Vec<Instance>, SohError> {
    enum Step<'a> {
        Visit { ni: &'a Value, parent: usize, world: Rc<M4>, depth: u32 },
        Leave(usize),
    }
    let no = |why: String| Err(import_error(what, &why));
    let root = nodes.len();
    let name = |p: usize| if p == root { "the scene".to_owned() } else { format!("node {p}") };
    // The parent each was reached from (`root` for a scene root), and whether its subtree is being walked.
    let mut parent_of: Vec<Option<usize>> = vec![None; nodes.len()];
    let mut open = vec![false; nodes.len()];
    let mut out = vec![];
    let top = Rc::new(IDENTITY);
    let mut stack: Vec<Step<'_>> = roots.iter().rev().map(|ni| Step::Visit { ni, parent: root, world: top.clone(), depth: 1 }).collect();
    while let Some(step) = stack.pop() {
        let (ni, parent, world, depth) = match step {
            Step::Leave(n) => {
                open[n] = false;
                continue;
            }
            Step::Visit { ni, parent, world, depth } => (ni, parent, world, depth),
        };
        let Some((ni, node)) = object_at(nodes, Some(ni)) else {
            return no(format!("node {} is missing{}", js_text(Some(ni)), if parent == root { String::new() } else { format!(" (a child of node {parent})") }));
        };
        if open[ni] {
            return no(format!("node {ni} is its own ancestor, so the node tree never ends"));
        }
        if let Some(before) = parent_of[ni] {
            return no(if before == parent {
                format!("node {ni} is named twice by {}; glTF's nodes form disjoint trees, so each is named once", name(parent))
            } else {
                format!("node {ni} has two parents, {} and {}; glTF's nodes form disjoint trees, so each has one", name(before), name(parent))
            });
        }
        if depth > MAX_NODE_DEPTH {
            return no(format!("node {ni} is {} levels deep, past the {} this importer reads", grouped(f64::from(depth)), grouped(f64::from(MAX_NODE_DEPTH))));
        }
        parent_of[ni] = Some(parent);
        let world = Rc::new(mul(&world, &local_matrix(node, ni, what)?));
        if let Some(mesh) = node.get("mesh") {
            out.push(Instance { mesh: mesh.clone(), world: *world, place: format!("node {ni}") });
        }
        open[ni] = true;
        stack.push(Step::Leave(ni));
        stack.extend(list(node, "children").iter().rev().map(|c| Step::Visit { ni: c, parent: ni, world: world.clone(), depth: depth + 1 }));
    }
    Ok(out)
}

const IDENTITY: M4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// a x b, column-major.
fn mul(a: &M4, b: &M4) -> M4 {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            let mut s = 0.0;
            for k in 0..4 {
                s += a[k * 4 + r] * b[c * 4 + k];
            }
            o[c * 4 + r] = s;
        }
    }
    o
}

fn det3(m: &M4) -> f64 {
    m[0] * (m[5] * m[10] - m[9] * m[6]) - m[4] * (m[1] * m[10] - m[9] * m[2]) + m[8] * (m[1] * m[6] - m[5] * m[2])
}

/// The matrix that takes a normal through `m`'s 3 x 3 part, column-major: its cofactor matrix (the inverse transpose times
/// the determinant), negated when the determinant is negative (a mirror), so a normal keeps its side. Its scale doesn't
/// matter, as the builder makes each normal unit length; a singular matrix gives no normal.
fn normal_matrix(m: &M4) -> [f64; 9] {
    let a = |r: usize, c: usize| m[c * 4 + r];
    let s = if det3(m) < 0.0 { -1.0 } else { 1.0 };
    let mut out = [0.0; 9];
    for r in 0..3 {
        for c in 0..3 {
            // With the rows and columns taken cyclically, the 2 x 2 minor carries the cofactor's sign itself.
            let (r1, r2, c1, c2) = ((r + 1) % 3, (r + 2) % 3, (c + 1) % 3, (c + 2) % 3);
            out[c * 3 + r] = s * (a(r1, c1) * a(r2, c2) - a(r1, c2) * a(r2, c1));
        }
    }
    out
}

/// A node's local matrix: its `matrix`, or T x R x S from translation, rotation (a unit quaternion x, y, z, w) and scale.
fn local_matrix(node: &Map, ni: usize, what: &str) -> Result<M4, SohError> {
    fn finite<const N: usize>(v: &Value) -> Option<[f64; N]> {
        let Value::List(l) = v else { return None };
        let l: Vec<f64> = l.iter().map(|x| if let Value::Num(x) = x { *x } else { f64::NAN }).collect();
        l.try_into().ok().filter(|l: &[f64; N]| l.iter().all(|x| x.is_finite()))
    }
    let no = |k: &str, n: usize| import_error(what, &format!("node {ni}'s {k} is not {n} finite numbers"));
    if let Some(m) = node.get("matrix") {
        return finite(m).ok_or_else(|| no("matrix", 16));
    }
    let given = |k: &str| node.get(k).filter(|v| **v != Value::Null);
    let t: Vec3 = given("translation").map_or(Some([0.0; 3]), finite).ok_or_else(|| no("translation", 3))?;
    let [x, y, z, w] = given("rotation").map_or(Some([0.0, 0.0, 0.0, 1.0]), finite).ok_or_else(|| no("rotation", 4))?;
    let s: Vec3 = given("scale").map_or(Some([1.0; 3]), finite).ok_or_else(|| no("scale", 3))?;
    // The rotation's columns, each scaled by its axis' scale.
    Ok([
        (1.0 - 2.0 * (y * y + z * z)) * s[0],
        2.0 * (x * y + z * w) * s[0],
        2.0 * (x * z - y * w) * s[0],
        0.0,
        2.0 * (x * y - z * w) * s[1],
        (1.0 - 2.0 * (x * x + z * z)) * s[1],
        2.0 * (y * z + x * w) * s[1],
        0.0,
        2.0 * (x * z + y * w) * s[2],
        2.0 * (y * z - x * w) * s[2],
        (1.0 - 2.0 * (x * x + y * y)) * s[2],
        0.0,
        t[0],
        t[1],
        t[2],
        1.0,
    ])
}

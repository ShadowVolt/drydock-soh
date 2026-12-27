// SPDX-License-Identifier: MIT
// One module for the crate's small vectors and boxes: rust/src/vec3.rs. The TypeScript core has the same few helpers in
// many files (fifty functions called `unit`, in 26 forms), which is how their variants came apart unseen. So this test
// fails, with the file and line, when another Rust file defines a vector, box, byte-compare or clamp helper of its own.
// It is told by its name (unit, dot, cross, sub, add, scale, len, box_of, same_bytes and their like) or, whatever it is
// called, by its signature: vectors in, a vector or a number out; two byte slices in, a bool out. A function of a type
// (one that takes self) is no helper. vec3.rs says how to add one there, and how to name a variant.
//
// The functions that were elsewhere on 2026-12-22 are held by file and name in HELD, a list that may only get shorter: a new
// one fails, and so does a listed one that is gone, so that the list shrinks with the code. The copies among them are taken
// out when the crate is split. About 19 of the 97 do what a function of vec3.rs does (10 written out again, 9 a call of one
// with fixed arguments); the others are something else that the name or the signature catches.
import { describe, expect, it } from 'vitest';
import { codeOnly, rustSources } from './rust-source';

const SHARED = 'vec3.rs';

/** Helpers that may stay where they are, as `file: name`, each with its reason. */
const EXCEPTIONS: Readonly<Record<string, string>> = {
  'format/old_plan.rs: extents': 'the least and greatest grid square of an old ship\'s rooms: whole numbers in the plane, read by the flat volume alone',
  'build/hull/bevel/common.rs: turned': 'the bevel\'s own rule for a normal turned from one edge to the next',
  'geometry/walls.rs: point_tri_distance': 'the distance to a triangle and not between two points',
  'texture/game_projections.rs: polar_incline': 'an angle the game\'s round projections use, no helper of vectors',
  'render/preview_bridge.rs: rotation_of_plane': 'the game\'s Euler angles of a plane, three angles and no vector',
  'fit/mismatch.rs: length': 'how long one side of an outline is in feet, from its count of lines: no vector',
  'interior/looks.rs: cross_in': 'the way into a flat shape across one of its sides, by its front',
  'interior/runs.rs: carried': 'a corridor\'s up carried from one place of its path to the next, five vectors in',
  'texture/uv_map.rs: unevenness': 'how much a UV map stretches, told of the map\'s own rows',
  'texture/uv_map.rs: frame_of': 'takes a UV map to its frame, both three numbers but no vectors',
  'texture/uv_map.rs: map_of_frame': 'takes a frame back to its UV map, the other way round',
};

/** The ones still elsewhere, by file. Take a name out when its function goes; never add one. */
const HELD: Readonly<Record<string, string>> = {
  'api/bind/common.rs': 'bounds bounds_of',
  'api/bind/u4a1.rs': 'unit',
  'api/bind/u4c5.rs': 'bounds',
  'api/bind/u5b2.rs': 'extents_of',
  'api/ops/ask_surface.rs': 'unit',
  'build/cdt.rs': 'len',
  'build/path_frames.rs': 'square_to unit',
  'build/hull/arc.rs': 'turn_of unit',
  'build/hull/bevel/cut.rs': 'fatness',
  'build/hull/bridge.rs': 'clean',
  'build/hull/contacts.rs': 'tan_of to_seg',
  'build/hull/decimate.rs': 'box_of cell_count off_segment',
  'build/hull/deform.rs': 'box_of z0',
  'build/hull/edits.rs': 'scale to_segment',
  'build/hull/fillet.rs': 'border_normal',
  'build/hull/frames.rs': 'clean0 reflect turn',
  'build/hull/kernel.rs': 'thinness vol',
  'build/hull/live_plane.rs': 'area2',
  'build/hull/loft.rs': 'clean_unit',
  'build/hull/overlay_follow.rs': 'box_of',
  'build/hull/plate_patch.rs': 'dist2 lerp3',
  'build/hull/quads.rs': 'angle',
  'build/hull/regions.rs': 'dist',
  'build/hull/select.rs': 'to_segment',
  'build/hull/shell.rs': 'negated plus',
  'build/hull/surface_walk.rs': 'on_segment',
  'build/hull_suggestions.rs': 'corners_in',
  'build/new_part.rs': 'direction reject unit_or_none',
  'build/offset_search.rs': 'least',
  'build/paths.rs': 'gap2',
  'build/ramp.rs': 'add dist',
  'build/rooms.rs': 'point_tri_gap',
  'build/shapes.rs': 'dist2',
  'build/windows.rs': 'degrees lerp_vec min3 unit',
  'checks/diagnostics_door_motion.rs': 'bounds_of',
  'checks/diagnostics_pathing.rs': 'distance_2',
  'checks/diagnostics_shape.rs': 'centroid',
  'checks/memory.rs': 'recalc_normal',
  'checks/operators.rs': 'degrees level',
  'checks/ship_systems.rs': 'extents',
  'companion/doors.rs': 'sideways',
  'companion/references.rs': 'z0',
  'companion/text.rs': 'unit',
  'export/mesh.rs': 'unit',
  'fit/outline.rs': 'bounds',
  'geometry/leaf_frame.rs': 'folded',
  'geometry/movement.rs': 'mid',
  'geometry/ray_index.rs': 'mid unit_or_axis',
  'geometry/relight.rs': 'add',
  'geometry/silhouette.rs': 'point_on_segment',
  'import/raw.rs': 'cross',
  'model/index.rs': 'mid',
  'render/cameras.rs': 'unit',
  'render/own_textures.rs': 'unit',
  'render/sight.rs': 'unit',
  'texture/atlas.rs': 'min3 unit',
  'texture/atlas_sheet.rs': 'bounds_of',
  'texture/decal.rs': 'unit',
  'texture/game_projections.rs': 'angle_to arbitrary_axis calculate_rotation seam_fixed',
  'texture/generators.rs': 'dist',
  'texture/image.rs': 'add',
  'texture/mesh2d.rs': 'add',
  'texture/paint/flatten.rs': 'unit',
  'texture/planner.rs': 'box_of unit',
  'texture/project.rs': 'unit',
  'texture/strip_uv.rs': 'in_plane unit',
  'texture/unwrap.rs': 'unit',
  'texture/uv.rs': 'points_somewhere',
  'texture/uv_map.rs': 'maps_apart mid',
};

const NAME = /^(?:(?:vec3?_|v3_)?(?:unit|normali[sz]e|dot|cross|sub|add|scale|len|length|len2|norm|dist|distance|dist2|lerp|mid|midpoint|neg|negate|centroid|min3|max3)(?:3|_?v3|_?vec3?)?|unit_(?:div|recip|or)_\w+|(?:box|aabb|bbox|bounds|extents)(?:_?3)?(?:_of)?|(?:union|grow|merge)_box(?:es)?|same_bytes|bytes_equal|equal_bytes|bytes_eq|eq_bytes|clamp|clamped|clamp01|clamp_(?:to|f64|i32|u8|unit|range))$/;
const VECTOR = String.raw`(?:&(?:'\w+ )?(?:mut )?)?(?:\w+::)*(?:Vec3|V3|\[f64; ?3\])`;
const VECTORS_IN = new RegExp(`^${VECTOR}$`);
const VECTOR_OUT = new RegExp(`^(?:f64|${VECTOR}|Option<${VECTOR}>)$`);
const BYTES = /^&(?:'\w+ )?\[u8\]$/;

/** The top-level parts of a list in Rust source: `a: [f64; 3], b: Vec<(u8, u8)>` has two. */
function split(list: string): string[] {
  const out: string[] = [];
  let depth = 0, from = 0;
  for (let i = 0; i <= list.length; i++) {
    const c = list[i];
    if (c === '(' || c === '[' || c === '<') depth++;
    else if (c === ')' || c === ']' || (c === '>' && list[i - 1] !== '-')) depth--;
    else if (c === undefined || (c === ',' && depth === 0)) { const s = list.slice(from, i).trim(); if (s) out.push(s); from = i + 1; }
  }
  return out;
}

/** The helpers of the shared kind that these files define, as `file:line name`. */
export function copiedHelpers(files: readonly { path: string; text: string }[], exceptions: Readonly<Record<string, string>> = {}): string[] {
  const found: string[] = [];
  for (const f of files) {
    if (f.path === SHARED) continue;
    const code = codeOnly(f.text);
    const say = (at: number, name: string): void => {
      if (!(`${f.path}: ${name}` in exceptions)) found.push(`${f.path}:${code.slice(0, at).split('\n').length} ${name}`);
    };
    for (const m of code.matchAll(/\bfn\s+(\w+)\s*(?:<[^(]*>)?\s*\(/g)) {
      // Its parameters, to the bracket that closes them, and what it gives.
      let end = m.index + m[0].length;
      for (let depth = 1; depth > 0 && end < code.length; end++) depth += code[end] === '(' ? 1 : code[end] === ')' ? -1 : 0;
      const params = split(code.slice(m.index + m[0].length, end - 1));
      if (/^(?:&(?:'\w+ )?)?(?:mut )?self\b/.test(params[0] ?? '')) continue;
      const gives = /^\s*->\s*([^{]+?)\s*(?:where\b[^{]*)?\{/.exec(code.slice(end))?.[1] ?? '';
      const types = params.map((p) => p.slice(p.indexOf(':') + 1).trim().replace(/\s+/g, ' '));
      const vectors = types.length > 0 && types.every((t) => VECTORS_IN.test(t)) && VECTOR_OUT.test(gives);
      const bytes = types.length === 2 && types.every((t) => BYTES.test(t)) && gives === 'bool';
      // A name counts for a function of some arguments: `Table::len(&self)` and `fn len() -> usize` are none.
      if (vectors || bytes || (types.length > 0 && NAME.test(m[1]!))) say(m.index, m[1]!);
    }
    // The same as a closure.
    for (const m of code.matchAll(/\blet\s+(\w+)\s*(?::[^=;]+)?=\s*(?:move\s*)?\|[^|]+\|/g)) if (NAME.test(m[1]!)) say(m.index, m[1]!);
  }
  return found;
}

/** What was found (`file:line name`) and isn't held, and what is held and wasn't found (`file: name`). A held name counts for one function. */
export function against(found: readonly string[], held: Readonly<Record<string, string>>): { fresh: string[]; gone: string[] } {
  const left = Object.entries(held).flatMap(([file, names]) => names.split(' ').map((n) => `${file}: ${n}`));
  const fresh = found.filter((x) => {
    const at = left.indexOf(x.replace(/:\d+ /, ': '));
    if (at >= 0) left.splice(at, 1);
    return at < 0;
  });
  return { fresh, gone: left };
}

describe('one vector module', () => {
  it(`no Rust file but ${SHARED} defines a vector, box, byte-compare or clamp helper`, () => {
    const files = rustSources();
    expect(files.some((f) => f.path === SHARED)).toBe(true);
    // When this fails: use the one in rust/src/vec3.rs, or add yours there under a name that says what it does.
    const { fresh, gone } = against(copiedHelpers(files, EXCEPTIONS), HELD);
    expect(fresh, 'the shared helpers live in packages/core-rs/rust/src/vec3.rs: use or add them there').toEqual([]);
    expect(gone, 'no longer there: take them out of HELD').toEqual([]);
    // Every exception is a function that is there, and says why.
    const all = copiedHelpers(files).map((x) => x.replace(/:\d+ /, ': '));
    for (const [k, why] of Object.entries(EXCEPTIONS)) {
      expect(all, k).toContain(k);
      expect(why.split(/\s+/).length, k).toBeGreaterThan(4);
    }
  });

  it('a planted copy is named by its file and line, by its name or by its signature', () => {
    const scan = (text: string, path = 'geometry/x.rs'): string[] => copiedHelpers([{ path, text }]);
    expect(scan('use crate::vec3::dot;\n\nfn unit(v: Vec3) -> Vec3 { v }')).toEqual(['geometry/x.rs:3 unit']);
    for (const name of ['dot', 'cross', 'sub', 'add', 'scale', 'len', 'box_of', 'same_bytes', 'clamp', 'normalize', 'vec_len', 'dot3', 'bounds_of', 'distance', 'unit_or_zero']) {
      expect(scan(`pub(crate) fn ${name}<T>(a: T, b: T) -> T { a }`), name).toEqual([`geometry/x.rs:1 ${name}`]);
    }
    // Under another name, by what it takes and gives.
    expect(scan('fn way(a: &[f64; 3], b: &V3) -> [f64; 3] { *a }')).toEqual(['geometry/x.rs:1 way']);
    expect(scan('fn how_far(\n    a: crate::vec3::Vec3,\n    b: Vec3,\n) -> f64 {\n    0.0\n}')).toEqual(['geometry/x.rs:1 how_far']);
    expect(scan('fn alike(a: &[u8], b: &[u8]) -> bool { a == b }')).toEqual(['geometry/x.rs:1 alike']);
    expect(scan('fn f() { let dot = |a: &V3, b: &V3| a[0] * b[0]; }')).toEqual(['geometry/x.rs:1 dot']);
    // In a test module too: a copy there tests the copy.
    expect(scan('#[cfg(test)]\nmod tests {\n    fn cross(a: Vec3, b: Vec3) -> Vec3 { a }\n}')).toEqual(['geometry/x.rs:3 cross']);
  });

  it('the held list only gets shorter: a new helper is named, a second one of a held name too, and a held one that is gone', () => {
    const held = { 'a.rs': 'dot unit', 'b.rs': 'len' };
    expect(against(['a.rs:1 dot', 'a.rs:9 unit', 'b.rs:3 len'], held)).toEqual({ fresh: [], gone: [] });
    expect(against(['a.rs:1 dot', 'a.rs:5 dot', 'a.rs:9 unit', 'b.rs:3 len', 'c.rs:2 len'], held)).toEqual({ fresh: ['a.rs:5 dot', 'c.rs:2 len'], gone: [] });
    expect(against(['a.rs:1 dot', 'b.rs:3 len'], held)).toEqual({ fresh: [], gone: ['a.rs: unit'] });
  });

  it('what is no copy is not named', () => {
    const scan = (text: string, path = 'geometry/x.rs'): string[] => copiedHelpers([{ path, text }]);
    expect(scan('impl X { pub fn len(&self) -> usize { 0 } fn add(&mut self, a: &[u8]) -> u32 { 0 } fn scale(self, k: f64) -> X { self } }')).toEqual([]);
    expect(scan('fn apply_point(m: &Mat4, p: &Vec3) -> Vec3 { *p }\nfn rotation(axis: &Vec3, degrees: f64) -> Result<Mat4, SohError> { todo!() }')).toEqual([]);
    expect(scan('fn box_faces(min: &Vec3, max: &Vec3) -> Arc<Mesh> { todo!() }')).toEqual([]);
    expect(scan('// fn dot(a: Vec3, b: Vec3) -> f64\nlet s = "fn dot(a: V3) -> f64 {";')).toEqual([]);
    expect(scan('fn clamp_note(id: u16) -> String { todo!() }\nfn clamps_in_v(id: u16) -> bool { true }')).toEqual([]);
    expect(scan('pub fn dot(a: &Vec3, b: &Vec3) -> f64 { 0.0 }', SHARED)).toEqual([]);
    expect(copiedHelpers([{ path: 'a.rs', text: 'fn dot(a: V3) -> f64 { 0.0 }' }], { 'a.rs: dot': 'x' })).toEqual([]);
  });
});

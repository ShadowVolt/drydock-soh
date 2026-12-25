// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// Writes a door's or a landing gear leg's body with a mesh for every state given, which no edit does: the edits replace
// a state the part has. Only for the parts this builder makes, which are at the part version the core writes (0x11).
import { doorInfo, PART_TYPES, readSettings, storedStates, type Design, type Face, type Part } from '@drydock-soh/core/api';

const WRITTEN_VERSION = 0x11;

/** Bytes as the game's stream writes them: big-endian. */
class Bytes {
  private readonly parts: Buffer[] = [];
  private put(size: number, f: (b: Buffer) => void): this {
    const b = Buffer.alloc(size);
    f(b);
    this.parts.push(b);
    return this;
  }
  u8(...v: readonly number[]): this { return this.raw(Uint8Array.from(v)); }
  u32(v: number): this { return this.put(4, (b) => b.writeUInt32BE(v)); }
  f32(v: number): this { return this.put(4, (b) => b.writeFloatBE(v)); }
  f64(...v: readonly number[]): this { return this.put(8 * v.length, (b) => v.forEach((x, i) => b.writeDoubleBE(x, 8 * i))); }
  raw(v: Uint8Array): this { this.parts.push(Buffer.from(v)); return this; }
  done(): Uint8Array { return new Uint8Array(Buffer.concat(this.parts)); }
}

const orNone = (b: Uint8Array): Uint8Array => (b.length ? b : Uint8Array.of(0));

/** A face list: a count, then each face's type, attributes and triangles (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:1157-1203, 3805-3821). */
function faceList(w: Bytes, faces: readonly Face[]): void {
  w.u32(faces.length);
  for (const f of faces) {
    w.u8(f.type).raw(orNone(f.attr));
    if (f.type === 3) {
      w.u32(f.edges.length);
      for (const e of f.edges) w.raw(e);
      w.u32(f.tris.length);
    }
    for (const t of f.tris) for (const v of t) w.f64(...v.pos).f32(v.uv[0]).f32(v.uv[1]).f64(...v.normal).raw(orNone(v.extra));
  }
}

/** A silhouette with no pictures, which the game works out again at Finalize: a margin, then three planes' scale and image. */
function noSilhouette(w: Bytes): void {
  w.f32(0);
  for (let plane = 0; plane < 3; plane++) w.f64(0, 0).u32(0);
}

/** `d` with door or gear leg `id` showing `frames[n]` in state n; its other settings stay. */
export function withFrames(d: Design, id: number, frames: readonly (readonly Face[])[]): Design {
  const p = d.parts.find((x) => x.id === id), stored = storedStates(d, id);
  if (!p || !stored || p.header.version !== WRITTEN_VERSION) throw new Error(`part ${id} is no door or landing gear made here`);
  const w = new Bytes().u8(stored.current, frames.length);
  frames.forEach((faces, state) => faceList(w.u8(state), faces));
  if (p.type === PART_TYPES.LandingGear) {
    // OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12197-12207: a silhouette for each state it was made with.
    w.u8(stored.states.length);
    for (const { state } of stored.states) noSilhouette(w.u8(state));
  } else {
    // OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11263-11372.
    const { access, switches: [a, b] } = doorInfo(d, id)!, set = readSettings(p), stop = String(set.door_stop ?? '');
    const bits = (set.door_locked ? 1 : 0) | (set.door_remote_ship ? 2 : 0) | (set.door_remote_vehicle ? 4 : 0);
    noSilhouette(w);
    w.u8((bits ? 0x01 : 0) | (stop ? 0x02 : 0) | (a ? 0x04 : 0) | (b ? 0x08 : 0) | (access ? 0x10 : 0));
    if (bits) w.u8(bits);
    if (stop) w.u32(2 * stop.length).raw(Buffer.from(stop, 'utf16le').swap16());
    if (a) w.f64(...a);
    if (b) w.f64(...b);
    if (access) w.u8(access);
  }
  const body = w.done();
  return { ...d, parts: d.parts.map((x): Part => (x === p ? { ...x, body } : x)) };
}

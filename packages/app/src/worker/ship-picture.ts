// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// Makes the drawing of another ship (shared/ship-picture.ts) from its design: in Preview's own thread, where the design is open anyway to be made the target (rust: preview/fight/foe.rs), so that the page never waits for it.
//
// **One that moves** (`moving`: a target with a crew) has its turrets and gear apart, so that the page can turn and lower them, and its lamps and engines.
//
// It stands as the target does: doors shut, gear up, and what a ship in flight shows (questions.lookShip): no helpers of the designer's, screens and names as on a ship. The game's furniture and the lamps' glow are left out.
//
// **One mesh for each look and light, not for each part.** A large ship has thousands of parts and some tens of looks, and it is the count of the meshes that a picture waits for. The numbers are packed: 48 bytes a corner in place of 80.
import * as api from '@drydock-soh/core/api';
import { questions, type DrawArrays } from '@drydock-soh/core-rs';
import type { PictureLight, PictureLook, PictureMesh, PictureMoves, PictureOwn, PictureSlot, ShipPicture } from '../shared/ship-picture';

/** The states it stands in (AuScDoor and AuScLandingGear, OpenShoresMain@063e763 src/lib/data/designs/auscparts.h): a door Closed; gear Retracted. */
const SHUT = 0;
const GEAR_UP = 10;

/** Numbers that come a part at a time. */
class Rows<A extends Float32Array | Int16Array | Uint8Array> {
  private at = 0;
  constructor(private a: A, private readonly make: (n: number) => A) {}
  /** Room for `n` more, and where they begin. */
  more(n: number): { readonly a: A; readonly from: number } {
    const from = this.at;
    this.at += n;
    if (this.at > this.a.length) {
      const wider = this.make(Math.max(this.at, this.a.length * 2));
      wider.set(this.a as never);
      this.a = wider;
    }
    return { a: this.a, from };
  }
  /** What there is, in a buffer of its own. */
  whole(): A {
    return this.a.slice(0, this.at) as A;
  }
}
const floats = (): Rows<Float32Array> => new Rows(new Float32Array(1_024), (n) => new Float32Array(n));
const shorts = (): Rows<Int16Array> => new Rows(new Int16Array(1_024), (n) => new Int16Array(n));
const bytes = (): Rows<Uint8Array> => new Rows(new Uint8Array(1_024), (n) => new Uint8Array(n));

const byte = (x: number): number => Math.round(Math.min(1, Math.max(0, x)) * 255);

/** One mesh as it grows. */
class Growing {
  corners = 0;
  private readonly position = floats();
  private readonly normal = shorts();
  private readonly uv = floats();
  private readonly paint = bytes();
  private readonly glow = bytes();
  private readonly shine = floats();
  private readonly effectUv = floats();
  private readonly effectInt = floats();
  private readonly min = [Infinity, Infinity, Infinity];
  private readonly max = [-Infinity, -Infinity, -Infinity];

  private readonly faces: number[] = [];

  constructor(private readonly look: number, private readonly light: number, private readonly inner: boolean, private readonly effect: boolean, private readonly part: { readonly id: number; readonly state: number | null } | null = null) {}

  add(a: DrawArrays, start: number, count: number): void {
    this.corners += count;
    // Only a turret is posed by its stored faces.
    if (this.part && this.part.state === null) for (let t = start / 3; t < (start + count) / 3; t++) this.faces.push(a.drawnToFace[t]!);
    const copy = (to: Rows<Float32Array>, from: Float32Array, each: number): void => {
      const r = to.more(count * each);
      r.a.set(from.subarray(start * each, (start + count) * each), r.from);
    };
    copy(this.position, a.position, 3);
    copy(this.uv, a.uv, 2);
    copy(this.shine, a.shine, 2);
    if (this.effect) {
      copy(this.effectUv, a.effectUv, 2);
      copy(this.effectInt, a.effectInt, 1);
    }
    const n = this.normal.more(count * 4);
    const p = this.paint.more(count * 4);
    const g = this.glow.more(count * 4);
    for (let i = 0; i < count; i++) {
      const from = start + i;
      const [x, y, z] = [a.normal[from * 3]!, a.normal[from * 3 + 1]!, a.normal[from * 3 + 2]!];
      const long = Math.hypot(x, y, z) || 1;
      n.a[n.from + i * 4] = Math.round((x / long) * 32_767);
      n.a[n.from + i * 4 + 1] = Math.round((y / long) * 32_767);
      n.a[n.from + i * 4 + 2] = Math.round((z / long) * 32_767);
      for (let k = 0; k < 4; k++) p.a[p.from + i * 4 + k] = byte(a.paint[from * 4 + k]!);
      for (let k = 0; k < 3; k++) {
        g.a[g.from + i * 4 + k] = byte(a.glow[from * 3 + k]!);
        const at = a.position[from * 3 + k]!;
        if (at < this.min[k]!) this.min[k] = at;
        if (at > this.max[k]!) this.max[k] = at;
      }
    }
  }

  widen(min: number[], max: number[]): void {
    for (let k = 0; k < 3; k++) {
      min[k] = Math.min(min[k]!, this.min[k]!);
      max[k] = Math.max(max[k]!, this.max[k]!);
    }
  }

  done(): PictureMesh {
    const [a, b] = [this.min, this.max];
    return {
      look: this.look,
      light: this.light,
      inner: this.inner,
      corners: this.corners,
      ball: [(a[0]! + b[0]!) / 2, (a[1]! + b[1]!) / 2, (a[2]! + b[2]!) / 2, Math.hypot(b[0]! - a[0]!, b[1]! - a[1]!, b[2]! - a[2]!) / 2],
      position: this.position.whole(),
      normal: this.normal.whole(),
      uv: this.uv.whole(),
      paint: this.paint.whole(),
      glow: this.glow.whole(),
      shine: this.shine.whole(),
      effectUv: this.effect ? this.effectUv.whole() : null,
      effectInt: this.effect ? this.effectInt.whole() : null,
      ...(this.part ? { part: { ...this.part, faces: this.part.state === null ? Int32Array.from(this.faces) : null } } : {}),
    };
  }
}

/** A list whose things are told apart by a key. */
class Kept<T> {
  readonly all: T[] = [];
  private readonly places = new Map<string, number>();
  place(key: string, make: () => T): number {
    let at = this.places.get(key);
    if (at === undefined) this.places.set(key, (at = this.all.push(make()) - 1));
    return at;
  }
}

/** `transfer`: the buffers to hand over with it. */
export function shipPicture(design: api.Design, moving = false): { readonly picture: ShipPicture; readonly transfer: ArrayBuffer[] } {
  const on = { design, companion: api.EMPTY_COMPANION };
  const look = questions.lookShip(on);
  const other = new Set(look.other);
  const keys = new Map(look.pictures.map((p) => [p.part, p.key]));
  const looks = new Kept<PictureLook>();
  const lights = new Kept<PictureLight>();
  const own = new Kept<PictureOwn>();
  /** By a picture's key its place in `own`; null for one that can't be had here, whose faces are left out: a name in the wrong letters, or gray, is worse than none. */
  const pictures = new Map<string, number | null>();
  const pictureOf = (part: number): number | null => {
    const key = keys.get(part);
    if (key === undefined) return null;
    let at = pictures.get(key);
    if (at === undefined) {
      let p: ReturnType<typeof questions.lookPicture> = null;
      try {
        p = questions.lookPicture(on, part);
      } catch (e) {
        if (!(e instanceof Error && e.name === 'SohError')) throw e;
      }
      at = p && own.place(key, () => ({ w: p.w, h: p.h, px: p.px.slice(), clampU: p.wrapU === 'clamp', clampV: p.wrapV === 'clamp', mipmaps: p.mipmaps }));
      pictures.set(key, at);
    }
    return at;
  };

  // The first light is the outside's, which all that is in no room has. What the sun reaches and has the same ambient (a window, a lens) goes with it too.
  const outside = look.lights[0]?.ambient;
  const lightOf = (i: number): { readonly at: number; readonly inner: boolean } => {
    const l = look.lights[i];
    if (!l) return { at: lights.place('outside', () => ({ ambient: null, sunsBlocked: false, glow: [0, 0, 0] })), inner: false };
    const out = l.suns && outside !== undefined && l.ambient.every((x, k) => x === outside[k]);
    const at = lights.place(out ? `outside ${l.glow.join()}` : `${l.ambient.join()} ${l.suns} ${l.glow.join()}`, () => ({ ambient: out ? null : l.ambient, sunsBlocked: !l.suns, glow: l.glow }));
    return { at, inner: !l.suns };
  };

  const growing = new Map<string, Growing>();
  const gear: { part: number; drawn: number[] }[] = [];
  /** A part's faces, into the meshes of their looks. `apart`: into meshes of its own. */
  const take = (i: number, part: number, arrays: DrawArrays | null, apart: { readonly id: number; readonly state: number | null } | null): void => {
    if (!arrays?.groups.length) return;
    const light = lightOf(look.outside[i]!);
    const decal = arrays.groups.some((g) => g.own) && api.partTypeName(api.getPart(design, part)!.type) !== 'Turret';
    const laid = api.partTypeName(api.getPart(design, part)!.type) === 'Decal';
    for (const g of arrays.groups) {
      const picture = g.own ? pictureOf(part) : null;
      if (g.own && picture === null) continue;
      const of: PictureLook = { slot: g.slot, opacity: g.opacity, glow: g.glow, effect: g.effect, own: picture, decal: laid || (decal && g.own) };
      const at = looks.place(`${of.slot}|${of.opacity}|${of.glow}|${of.effect}|${of.own}|${of.decal}`, () => of);
      const key = `${at}|${light.at}|${light.inner}${apart ? `|${apart.id}|${apart.state}` : ''}`;
      let mesh = growing.get(key);
      if (!mesh) growing.set(key, (mesh = new Growing(at, light.at, light.inner, of.effect !== 0, apart)));
      mesh.add(arrays, g.start, g.count);
    }
  };
  look.parts.forEach((part, i) => {
    if (!moving) return take(i, part, standing(on, part, other.has(part)), null);
    const info = api.storedStates(design, part);
    if (info?.kind === 'gear') {
      const drawn = info.states.filter((s) => !s.empty).map((s) => s.state);
      gear.push({ part, drawn });
      for (const state of drawn) take(i, part, state === info.current && other.has(part) ? questions.lookPart(on, part) : questions.drawPart(on, part, state), { id: part, state });
    } else if (api.partTypeName(api.getPart(design, part)!.type) === 'Turret') {
      // By drawPart, whose faces turretPose counts.
      take(i, part, questions.drawPart(on, part), { id: part, state: null });
    } else take(i, part, standing(on, part, other.has(part)), null);
  });

  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];
  const meshes = [...growing.values()].sort((a, b) => b.corners - a.corners).map((m) => {
    m.widen(min, max);
    return m.done();
  });
  const moves: PictureMoves | null = moving ? { gear, ...shown(on) } : null;
  const picture: ShipPicture = { moves, looks: looks.all, lights: lights.all, meshes, slots: slotsOf(design, new Set(looks.all.filter((l) => l.own === null).map((l) => l.slot))), own: own.all, across: meshes.length ? Math.hypot(max[0]! - min[0]!, max[1]! - min[1]!, max[2]! - min[2]!) : 0 };
  return { picture, transfer: buffersOf(picture) };
}

/** The lamps and engines of one that moves. Without them it flies all the same. */
function shown(on: { readonly design: api.Design; readonly companion: api.Companion }): Pick<PictureMoves, 'lamps' | 'trail'> {
  try {
    const s = questions.gameStreaks(on, 'flight', [0, 1, 0]);
    return { lamps: questions.lookLamps(on).sprites, trail: s?.glow.length ? { glow: s.glow, color: s.color, picture: s.picture, glowPicture: s.glowPicture } : null };
  } catch (e) {
    if (!(e instanceof Error && e.name === 'SohError')) throw e;
    return { lamps: [], trail: null };
  }
}

/** A part as it stands: a door or gear in the state above, any other as it is stored. */
function standing(on: { readonly design: api.Design; readonly companion: api.Companion }, part: number, other: boolean): DrawArrays | null {
  const info = api.storedStates(on.design, part);
  if (info) {
    const state = info.kind === 'door' ? SHUT : GEAR_UP;
    // One that has no such state shows nothing: so it is with gear that is up, and a door that is only ever open is a hole.
    if (!info.states.some((s) => s.state === state && !s.empty)) return null;
    if (state !== info.current) return questions.drawPart(on, part, state);
  }
  return other ? questions.lookPart(on, part) : questions.drawPart(on, part);
}

/** What the slots that show hold; the rest are empty. */
function slotsOf(design: api.Design, shown: ReadonlySet<number>): PictureSlot[] {
  return api.slotSources(design).map((s, slot) => {
    if (!shown.has(slot) || s.kind === 'none') return { image: null, library: null };
    if (s.kind === 'library') return { image: null, library: s.id };
    const image = design.palette[slot]?.image;
    return { image: image?.length ? image.slice() : null, library: s.fallback.id };
  });
}

/** Each is a copy of its own (`whole`, `slice`), so that nothing of the core's memory goes along. */
function buffersOf(p: ShipPicture): ArrayBuffer[] {
  const all: (ArrayBufferView | null)[] = p.meshes.flatMap((m) => [m.position, m.normal, m.uv, m.paint, m.glow, m.shine, m.effectUv, m.effectInt, m.part?.faces ?? null]);
  all.push(...p.slots.map((s) => s.image), ...p.own.map((o) => o.px));
  return all.filter((a) => a !== null).map((a) => a.buffer as ArrayBuffer);
}

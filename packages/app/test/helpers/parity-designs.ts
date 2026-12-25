// SPDX-License-Identifier: MIT
// Designs built to cover what the parity check compares (face-parity.test.ts, the smoke's parity cases): every library
// id, every hull plate, an id past the end, paint at none, half and full, probe UVs outside 0 to 1 both ways, a custom
// image tagged gAMA 1.0 and a custom image that doesn't decode. Built in code for the check, never templates.
import { crc32 } from 'node:zlib';
import * as api from '@drydock-soh/core/api';
import { withSlots } from '../../../../tools/test/designs';
import { modulesOf } from '../../../../tools/test/parts';
import { encodePng } from '../../../../tools/test/png';

/** The hull modules a spacecraft may hold, one per plate (sampler.ts PLATE_BY_MODULE): Metal, Magmium, Vulcium, Wood, Lumber, Stone, Adamantine. */
const HULL_MODULES = [237, 280, 281, 635, 636, 637, 638] as const;
/** The slots a library id goes in: all but slot 1, which shows the hull plate. */
const LIBRARY_SLOTS = [0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14] as const;
/** An id past the end of the library: the game shows ConstructionZone (id 0). */
export const PAST_THE_END = 200;
/** A PNG chunk: length, type, body and CRC. */
function chunk(type: string, body: Buffer): Buffer {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(body.length, 0);
  head.write(type, 4, 'latin1');
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), body])), 0);
  return Buffer.concat([head, body, crc]);
}

/**
 * A palette image that doesn't decode, as a file can hold one: a PNG laid out chunk by chunk (a design's reader takes
 * it), a 4 x 4 RGB header, and image data that isn't a zlib stream, so no image reader can decode it.
 */
export const BROKEN_IMAGE: Uint8Array = (() => {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(4, 0);
  ihdr.writeUInt32BE(4, 4);
  ihdr.set([8, 2, 0, 0, 0], 8);
  const signature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return new Uint8Array(Buffer.concat([signature, chunk('IHDR', ihdr), chunk('IDAT', Buffer.from('not a zlib stream', 'latin1')), chunk('IEND', Buffer.alloc(0))]));
})();

type Corner = { pos: number[]; uv: number[]; normal: number[]; extra: Uint8Array };
const corner = (x: number, y: number, z: number, u: number, v: number): Corner => ({ pos: [x, y, z], uv: [u, v], normal: [0, 0, 1], extra: new Uint8Array([0]) });

/**
 * One face at (x, y) on plane z, seen from +z: first a small probe triangle whose UV centroid is `probe` (outside 0 to
 * 1, so wrap and clamp are what is sampled), then a 2 x 2 ft quad whose UVs run u -0.5 to 1.5 and v -0.25 to 1.25.
 * Every triangle is clockwise seen from +z, the side the game draws.
 */
function coverFace(x: number, y: number, z: number, probe: readonly [number, number]): api.Face {
  const [pu, pv] = probe;
  const probeTri = [corner(x + 0.5, y + 0.5, z, pu - 0.05, pv - 0.05), corner(x + 0.5, y + 1, z, pu - 0.05, pv + 0.1), corner(x + 1, y + 0.5, z, pu + 0.1, pv - 0.05)];
  const a = corner(x, y, z, -0.5, -0.25), b = corner(x, y + 2, z, -0.5, 1.25), c = corner(x + 2, y + 2, z, 1.5, 1.25), d = corner(x + 2, y, z, 1.5, -0.25);
  return { type: 2, attr: new Uint8Array([0]), tris: [probeTri, [a, b, c], [a, c, d]], edges: [] } as unknown as api.Face;
}

/** Face k's probe UV: even faces above the texture (v 1.25, u 1.5), odd ones below it (v -0.25, u -0.5). */
const probeOf = (k: number): [number, number] => (k % 2 === 0 ? [1.5, 1.25] : [-0.5, -0.25]);

/** A 16-bit paint for face k: a color of its own at `amount` (0 to 65535). */
type Paint = NonNullable<Parameters<typeof api.setFaceAttributes>[2]['paint']>;
const paintFor = (k: number, amount: number): Paint =>
  ({ spec: 1, a: amount, r: (k * 9973 + 4000) & 0xffff, g: (k * 22447 + 30000) & 0xffff, b: (k * 40503 + 50000) & 0xffff, pad: 0 }) as Paint;

/**
 * Three Mesh parts of one face per slot in `slots` (face k on slots[k]): part 1 painted at half alpha, part 2 bare,
 * part 3 painted at full alpha.
 */
function coverParts(slots: readonly number[]): api.Edit[] {
  const edits: api.Edit[] = [];
  const amounts = [32768, 0, 65535];
  amounts.forEach((amount, p) => {
    const id = p + 1;
    const z = 4 * p;
    edits.push(api.addPartOfType('Mesh', { faces: slots.map((_, k) => coverFace(3 * k, 0, z, probeOf(k))) }));
    slots.forEach((slot, k) => edits.push(api.setFaceAttributes(id, [k], amount > 0 ? { texIndex: slot, paint: paintFor(k, amount) } : { texIndex: slot })));
  });
  return edits;
}

/** `d` with its hull module `hull` (which picks slot 1's plate). */
function withHull(d: api.Design, hull: number): api.Design {
  return api.applyEdit(d, api.setDesignProperties({ props: { modules: { ...modulesOf(d), hull } } } as never)).design;
}

/**
 * Every library id, 14 to a design over the slots other than 1 (lib-0 holds ids 0 to 13, lib-9 ids 126 to 128 and
 * PAST_THE_END), each design on another hull module so slot 1 shows every plate, and lib-9's slot 1 holding an image
 * that doesn't decode (it shows its plate, as the game's does).
 */
export function libraryCoverDesigns(): { name: string; design: api.Design }[] {
  const out: { name: string; design: api.Design }[] = [];
  const ids = Array.from({ length: api.TEXTURE_LIBRARY.length }, (_, i) => i);
  for (let n = 0; n * LIBRARY_SLOTS.length < ids.length; n++) {
    const mine: number[] = ids.slice(n * LIBRARY_SLOTS.length, (n + 1) * LIBRARY_SLOTS.length);
    const last = (n + 1) * LIBRARY_SLOTS.length >= ids.length;
    if (last) mine.push(PAST_THE_END);
    const slots = [1, ...LIBRARY_SLOTS.slice(0, mine.length)];
    let d = withHull(api.newDesign('spacecraft', `lib-${n}`), HULL_MODULES[n % HULL_MODULES.length]!);
    d = api.applyEdits(d, coverParts(slots)).design;
    d = withSlots(d, (s, i) => {
      const k = LIBRARY_SLOTS.indexOf(i as (typeof LIBRARY_SLOTS)[number]);
      if (k >= 0 && k < mine.length) return { texLibId: mine[k]!, image: null, imageName: null };
      if (i === 1 && last) return { ...s, image: BROKEN_IMAGE, imageName: 'broken' };
      return s;
    });
    out.push({ name: `lib-${n}`, design: d });
  }
  return out;
}

/** `png` with a gAMA chunk of 1.0 after its IHDR: a browser that applied it would brighten the image. */
function withGamma1(png: Uint8Array): Uint8Array {
  const body = Buffer.alloc(4);
  body.writeUInt32BE(100000, 0);
  const ihdrEnd = 8 + 8 + 13 + 4;
  return new Uint8Array(Buffer.concat([Buffer.from(png.subarray(0, ihdrEnd)), chunk('gAMA', body), Buffer.from(png.subarray(ihdrEnd))]));
}

/** A 4 x 2 image of mid-tones, each texel its own color, tagged gAMA 1.0. */
export function gammaImage(): Uint8Array {
  const rgb = Uint8Array.from({ length: 4 * 2 * 3 }, (_, i) => 40 + ((i * 37) % 170));
  return withGamma1(encodePng(4, 2, rgb));
}

/**
 * One design for the smoke: library ids 0, ChainLink, Decals, 122, 123 and PAST_THE_END in slots 0, 2, 3, 5, 7 and 8,
 * slot 1 the Metal plate, slot 4 a 4 x 2 image tagged gAMA 1.0, slot 6 an image that doesn't decode; the faces bare,
 * at half and at full paint (coverParts); a Captain's berth, one face themed exterior primary, and effectCoverDesign's
 * maneuver strip (a surface effect at intensity 0.25).
 */
export function smokeCoverDesign(): { name: string; bytes: Uint8Array } {
  const id = (name: string): number => api.TEXTURE_LIBRARY.find((t) => t.name === name)!.id;
  const library: Record<number, number> = { 0: 0, 2: id('ChainLink'), 3: id('Decals'), 5: 122, 7: 123, 8: PAST_THE_END };
  let d = api.applyEdits(api.newDesign('spacecraft', 'parity-smoke'), coverParts([0, 1, 2, 3, 4, 5, 6, 7, 8])).design;
  // A Captain's berth (an icon part, drawn with its own picture) and one face themed exterior primary.
  d = api.applyEdit(d, api.addPartOfType('BerthCapt', { at: [0, 0, 30], facing: [1, 0, 0] } as never)).design;
  d = api.applyEdit(d, api.setFaceAttributes(d.parts[0]!.id, [0], { colorTheme: 0, paint: { spec: 1, a: 65535, r: 0, g: 0, b: 0, pad: 0 } } as never)).design;
  d = withSlots(d, (s, i) => {
    if (library[i] !== undefined) return { texLibId: library[i]!, image: null, imageName: null };
    if (i === 4) return { ...s, image: gammaImage(), imageName: 'gamma' };
    if (i === 6) return { ...s, image: BROKEN_IMAGE, imageName: 'broken' };
    return s;
  });
  // effectCoverDesign's maneuver strip (Surface A Task 6): the effect over the frame at intensity 0.25, on slot 2.
  d = api.applyEdit(d, api.addPartOfType('Mesh', { faces: stripFaces(-10) })).design;
  const strip = d.parts.at(-1)!.id;
  d = api.applyEdits(d, [api.setFaceAttributes(strip, 'all', { texIndex: 2 }), api.tieToSystem([{ part: strip, faces: 'all', include: 'all' }], 'maneuver', { layout: 'frame', intensity: 0.25 })]).design;
  // litCoverDesign's faces, on slot 9 with its dark image, beside the rest.
  d = withLitParts(d, 9);
  return { name: 'parity-smoke', bytes: api.saveDesign(d) };
}

/** A corner's extra bytes holding glow color (r, g, b) 0-255 as the game stores it: has-what 0x10, then a QColor of 16-bit channels (spec, a, r, g, b, pad). */
export function glowExtra(r: number, g: number, b: number): Uint8Array {
  const x = new Uint8Array(12);
  const v = new DataView(x.buffer);
  x[0] = 0x10;
  v.setInt8(1, 1);
  v.setUint16(2, 65535);
  v.setUint16(4, r * 257);
  v.setUint16(6, g * 257);
  v.setUint16(8, b * 257);
  return x;
}

/** A 2 x 2 ft face at (x, y) on plane z, seen from +z, its UVs inside the image, every corner glowing `glow` (0-255). */
function litFace(x: number, y: number, z: number, glow: readonly [number, number, number]): api.Face {
  const c = (px: number, py: number, u: number, v: number): Corner => ({ pos: [px, py, z], uv: [u, v], normal: [0, 0, 1], extra: glowExtra(...glow) });
  const a = c(x, y, 0.1, 0.1), b = c(x, y + 2, 0.1, 0.9), cc = c(x + 2, y + 2, 0.9, 0.9), d = c(x + 2, y, 0.9, 0.1);
  return { type: 2, attr: new Uint8Array([0]), tris: [[a, b, cc], [a, cc, d]], edges: [] } as unknown as api.Face;
}

/** A 4 x 4 image of one dark color, (24, 30, 40). */
const darkImage = (): Uint8Array => encodePng(4, 4, new Uint8Array(4 * 4 * 3).fill(0).map((_, i) => [24, 30, 40][i % 3]!));

/**
 * What litCoverDesign covers, as faces of one Mesh part on palette slot `slot` (given a dark image): self-illumination
 * 0, 0.5 and 1; vertex glow 0, 0.3 and 0.9 (past white once lit); paint at half alpha over the dark texel; a bare face;
 * and a face at opacity 0.5 with glow.
 */
function withLitParts(d: api.Design, slot: number): api.Design {
  const looks: { si: number; glow: number; paint: boolean; opacity?: number }[] = [
    { si: 0, glow: 0, paint: true },
    { si: 0.5, glow: 77, paint: true },
    { si: 1, glow: 0, paint: true },
    { si: 0, glow: 230, paint: true },
    { si: 0, glow: 0, paint: false },
    { si: 0.5, glow: 0, paint: false },
    { si: 0, glow: 77, paint: true, opacity: 0.5 },
  ];
  const z = 40;
  d = api.applyEdit(d, api.addPartOfType('Mesh', { faces: looks.map((l, k) => litFace(3 * k, 0, z, [l.glow, l.glow, Math.round(l.glow / 2)])) })).design;
  const id = d.parts.at(-1)!.id;
  d = api.applyEdit(d, api.setPaletteSlot(slot, { texLibId: 0, image: darkImage(), imageName: 'dark' })).design;
  looks.forEach((l, k) => {
    const attrs = { texIndex: slot, selfIllumination: l.si, ...(l.paint ? { paint: { spec: 1, a: 32768, r: 200 * 257, g: 120 * 257, b: 60 * 257, pad: 0 } } : {}), ...(l.opacity !== undefined ? { opacity: l.opacity } : {}) };
    d = api.applyEdit(d, api.setFaceAttributes(id, [k], attrs as never)).design;
  });
  return d;
}

/**
 * Faces covering the game's light combination (Task 7): self-illumination 0, 0.5 and 1; vertex glow 0, 0.3 and 0.9 (past
 * white with light); paint at half alpha over a dark texel; opacity 0.5 with glow. One Mesh part on slot 2.
 */
export function litCoverDesign(): { name: string; design: api.Design } {
  return { name: 'lit-cover', design: withLitParts(api.newDesign('spacecraft', 'lit-cover'), 2) };
}

/** A QColor of 16-bit channels from 8-bit ones, at alpha `a` (0-65535), as a face's paint holds it. */
const paintOf = (r: number, g: number, b: number, a = 65535) => ({ spec: 1, a, r: r * 257, g: g * 257, b: b * 257, pad: 0 });

/**
 * One design holding every kind of own-textured part the view draws as the game's designer does: a station, another
 * moved to slot 2, a Ship Name, an Empire Flag, an alert screen, the world map, a panel, a Captain's berth, a troop
 * post, an item spot set to Hammer, a vehicle spot with none, a light bulb, a landing system, a turret, and an old-style
 * console (left out by the designer); each painted, the berth at half opacity, and one hull face themed exterior
 * primary. `ids` names each part by its type.
 */
export function ownCoverDesign(): { name: string; design: api.Design; ids: Record<string, number> } {
  let d = api.newDesign('spacecraft', 'own-cover');
  d = api.applyEdit(d, api.addPartOfType('Hull', { faces: api.box([-40, -12, -12], [40, 12, 0]) })).design;
  const ids: Record<string, number> = { Hull: d.parts.at(-1)!.id };
  const types = ['StationHelm', 'ShipName', 'EmpireFlag', 'StatusAlert', 'StatusWorldMap', 'PanelShield', 'BerthCapt', 'TroopPost', 'ItemSpot', 'VehicleSpot', 'LightBulb', 'SpaceVehicleLandingSystem', 'ConsoleHelm'];
  types.forEach((type, i) => {
    const at = [-36 + 6 * i, 0, 0.02];
    const opts = /Station|Name|Flag|Status|Panel/.test(type) ? { at, facing: [0, 0, 1], size: [4, 3], up: [0, 1, 0] } : { at, facing: [1, 0, 0] };
    d = api.applyEdit(d, api.addPartOfType(type as never, opts as never)).design;
    ids[type] = d.parts.at(-1)!.id;
  });
  d = api.applyEdit(d, api.addPartOfType('Turret', { faces: api.box([42, -1, 0], [44, 1, 2]) })).design;
  ids.Turret = d.parts.at(-1)!.id;
  d = api.applyEdit(d, api.setPartSettings(ids.ItemSpot!, { commodity: 4 } as never)).design;
  for (const [type, id] of Object.entries(ids)) {
    if (type === 'Hull') continue;
    const k = Object.keys(ids).indexOf(type);
    d = api.applyEdit(d, api.setFaceAttributes(id, 'all', { paint: paintOf((40 * k) % 255, 120, 200 - 10 * k, k % 2 ? 65535 : 32768), ...(type === 'BerthCapt' ? { opacity: 0.5 } : {}) } as never)).design;
  }
  // A second station, on slot 2: a station's picture shows on slot 0 only. (A station is one face in every file.)
  d = api.applyEdit(d, api.addPartOfType('StationHelm' as never, { at: [-36, 6, 0.02], facing: [0, 0, 1], size: [4, 3], up: [0, 1, 0] } as never)).design;
  ids.StationOnSlot2 = d.parts.at(-1)!.id;
  d = api.applyEdit(d, api.setFaceAttributes(ids.StationOnSlot2, [0], { texIndex: 2 } as never)).design;
  // One hull face themed exterior primary at full paint.
  d = api.applyEdit(d, api.setFaceAttributes(ids.Hull!, [0], { colorTheme: 0, paint: paintOf(0, 0, 0) } as never)).design;
  return { name: 'own-cover', design: d, ids };
}

/** The nine systems a face can be tied to (core's SystemName), in tieToSystem's order. */
export const SYSTEMS = ['ftl', 'lifeSupport', 'maneuver', 'powerPlant', 'sensor', 'shield', 'transporter', 'weapon', 'capacitor'] as const;

/** A strip of two 1 x 2 ft quads at x, along +x on plane z = 0, seen from +z (clockwise seen from there, the side drawn). */
function stripFaces(y: number): api.Face[] {
  const quad = (x: number): api.Face => {
    const a = corner(x, y, 0, 0, 0), b = corner(x, y + 1, 0, 0, 1), c = corner(x + 2, y + 1, 0, 1, 1), d = corner(x + 2, y, 0, 1, 0);
    return { type: 2, attr: new Uint8Array([0]), tris: [[a, b, c], [a, c, d]], edges: [] } as unknown as api.Face;
  };
  return [quad(0), quad(2)];
}

/**
 * Surface effects on every system (Surface A Task 6): one Mesh part a strip, part k + 1 tied to SYSTEMS[k] (the
 * numbered ones at index 1), on slot 2; even strips with the effect frame over each face, odd ones flat; the maneuver
 * strip (part 3) at intensity 0.25, and the capacitor strip (part 9) faded from 1 to 0.25 along it. Built in code for
 * the check, never a template.
 */
export function effectCoverDesign(): { name: string; design: api.Design } {
  let d = api.newDesign('spacecraft', 'effect-cover');
  SYSTEMS.forEach((system, k) => {
    d = api.applyEdit(d, api.addPartOfType('Mesh', { faces: stripFaces(3 * k) })).design;
    const id = d.parts.at(-1)!.id;
    const numbered = system === 'ftl' || system === 'transporter' || system === 'weapon';
    const sel = [{ part: id, faces: 'all' as const, include: 'all' as const }];
    d = api.applyEdits(d, [
      api.setFaceAttributes(id, 'all', { texIndex: 2 }),
      api.tieToSystem(sel, system, { layout: k % 2 === 0 ? 'frame' : 'flat', ...(numbered ? { index: 1 } : {}), ...(system === 'maneuver' ? { intensity: 0.25 } : {}) }),
    ]).design;
    if (system === 'capacitor') d = api.applyEdit(d, api.setEffectIntensity(sel, { from: [0, 3 * k, 0], to: [4, 3 * k, 0], values: [1, 0.25] })).design;
  });
  return { name: 'effect-cover', design: d };
}

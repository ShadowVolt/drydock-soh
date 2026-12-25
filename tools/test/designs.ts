// SPDX-License-Identifier: MIT
// Small designs for the tests of textures and paint: boxes and flat quads with UVs of their own, palettes set by hand,
// pictures of a few colors, and a texture painted in layers.
import * as api from '../../packages/core-rs/src/api/index';
import { Image, rng } from './image';
import { inner } from './inner';

export type SlotSet = Readonly<Record<number, Uint8Array | number | 'empty'>>;

/** `d` with palette slots set as a file may hold them, which setPaletteSlot may refuse: `make` gives a slot's new content, or the old one. */
export function withSlots(d: api.Design, make: (old: api.PaletteSlot, slot: number) => api.PaletteSlot): api.Design {
  const h = inner<{ palette: readonly api.PaletteSlot[] }>('header.decodeHeader', d.headRest);
  return inner('header.withHeader', d, { ...h, palette: h.palette.map(make) });
}
/** `d` with palette slots set: a PNG, a library id, or 'empty' (no image and an id past the library). */
export const withPalette = (d: api.Design, set: SlotSet): api.Design => withSlots(d, (s, i) => {
  const v = set[i];
  if (v === undefined) return s;
  return typeof v === 'object' ? { texLibId: 0, image: v, imageName: `image ${i}` } : { texLibId: v === 'empty' ? 65535 : v, image: null, imageName: null };
});

/** An empty building, which the api refuses to make, to write and to check: the core below it does. */
export const building = (name: string): api.Design => inner('new-design.newDesign', 'building', name);
export const buildingFile = (name: string): Uint8Array => inner('design.saveSoh', building(name), 2);
export const checkedBuilding = (name: string): api.CheckResult => inner('index.checkDesign', building(name));

// ------------------------------------------------------------------ shapes

/** A new spacecraft. */
export const blank = (): api.Design => api.newDesign('spacecraft', 'UV test');

export const QUAD_UV: [number, number][] = [[0, 0], [1, 0], [1, 1], [0, 0], [1, 1], [0, 1]];

/** A new spacecraft with `n` boxes (Mesh parts 1..n), every face's UVs filling 0-1, every face on slot 0. */
export function boxes(n: number): api.Design {
  let d = api.newDesign('spacecraft', 'Surface test');
  for (let k = 0; k < n; k++) d = api.applyEdit(d, api.addPartOfType('Mesh', { faces: api.box([k * 10, 0, 0], [k * 10 + 8, 8, 8]) })).design;
  return api.applyEdits(d, d.parts.flatMap((p) => p.faces.map((f, face) => api.setUVs({ part: p.id, face }, QUAD_UV.slice(0, f.tris.length * 3))))).design;
}

/** Flat quads in z = 0 that face +z, each from its least x and y to its greatest. */
export const flats = (...at: readonly (readonly [x0: number, y0: number, x1: number, y1: number])[]): api.Face[] =>
  at.map(([x0, y0, x1, y1]) => (api.box([x0, y0, -1], [x1, y1, 0]) as api.Face[]).find((f) => f.tris[0]![0]!.normal[2] === 1)!);
/** Two 1 ft quads sharing the edge x = 1: x 0 to 1 and 1 to 2, y 0 to 1. */
export const strip2 = (): api.Face[] => flats([0, 0, 1, 1], [1, 0, 2, 1]);

/** `faces` with each corner's UV from its position. */
export const withUVsFrom = (faces: readonly api.Face[], uv: (p: api.Vec3, face: number) => readonly [number, number]): api.Face[] =>
  faces.map((f, fi) => ({ ...f, tris: f.tris.map((t) => t.map((v) => ({ ...v, uv: uv(v.pos, fi).map(Math.fround) as [number, number] }))) }));

/** `d` with a Mesh part of `faces` added; gives the design and the part's id. */
export function addMesh(d: api.Design, faces: readonly api.Face[]): { d: api.Design; id: number } {
  const r = api.applyEdit(d, api.addPartOfType('Mesh', { faces: faces as api.Face[] }));
  return { d: r.design, id: r.change.added![0]! };
}

/** `d` with faces of part `part`, all of them unless named, on slot `slot`. */
export const onSlot = (d: api.Design, part: number, slot: number, faces: number[] | 'all' = 'all'): api.Design => api.applyEdit(d, api.setFaceAttributes(part, faces, { texIndex: slot })).design;

/** The palette slot a face shows, out of its attribute bytes: a byte of what it holds, then the color theme and the slot, where it holds them. */
export const slotOfFace = (f: api.Face): number => (f.attr[0]! & 2 ? f.attr[f.attr[0]! & 1 ? 2 : 1]! & 0x0f : 0);

// ------------------------------------------------------------------ pictures

/** A smooth two-way gradient: far more than 256 colors, every step under 7. */
export function gradientDisplay(w = 64, h = 64): Image {
  const im = new Image(w, h);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) im.data.set([40 + x * 2, 40 + y * 2, 120 + ((x + y) >> 1), 255], (y * w + x) * 4);
  return im;
}

/** A picture of `n` seeded colors in blocks of `cell` px, some of it clear or see-through when `alpha` is set. */
export function blocks(seed: number, w: number, h: number, n = 12, cell = 5, alpha = false): Image {
  const img = new Image(w, h), r = rng(seed);
  const colors = Array.from({ length: n }, (_, i) => [...Array.from({ length: 3 }, () => Math.floor(r() * 256)), alpha ? [255, 128, 0, 40][i % 4]! : 255]);
  const pick = Array.from({ length: Math.ceil(w / cell) * Math.ceil(h / cell) }, () => Math.floor(r() * n));
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) img.data.set(colors[pick[Math.floor(y / cell) * Math.ceil(w / cell) + Math.floor(x / cell)]!]!, (y * w + x) * 4);
  return img;
}

export const pngOn = (d: api.Design, slot: number): Uint8Array | null => d.palette[slot]!.image;
export const imageOn = (d: api.Design, slot: number): Image => Image.fromPng(pngOn(d, slot)!);

// ------------------------------------------------------------------ textures and layers

/** `d` with `img` on slot 2, and a companion that lists it as texture tex-3 (Panel), a picture placed whole or as `rect`. */
export function pictured(d: api.Design, img: Image, rect?: readonly [number, number, number, number], depth: 'auto' | 1 | 8 | 32 = 'auto'): { d: api.Design; c: api.Companion } {
  const surface: api.SurfaceEntry = {
    textures: [{ id: 'tex-3', name: 'Panel', source: { slot: 2 }, depth, dither: false, repeats: false, place: { slot: 2, ...(rect ? { rect } : {}) } }],
    pins: [0, 1], repeatSize: null,
  };
  return { d: withPalette(d, { 2: img.toPng({ depth }) }), c: { ...api.EMPTY_COMPANION, surface } };
}

/** Two 1 ft quads side by side, their UVs over the left and right halves of the picture with a margin, on slot 2, which holds `img` as texture tex-3. */
export function panel(img: Image, depth: 'auto' | 1 | 8 | 32 = 'auto'): { d: api.Design; c: api.Companion; id: number } {
  const { d, id } = addMesh(blank(), withUVsFrom(flats([0, 0, 1, 1], [2, 0, 3, 1]), (p, f) => [(f ? 0.55 : 0.05) + (p[0] - f * 2) * 0.4, 0.1 + p[1] * 0.8]));
  return { ...pictured(onSlot(d, id, 2), img, undefined, depth), id };
}

export const entryOf = (c: api.Companion): api.SurfaceEntry => c.surface!;
export const stackIn = (c: api.Companion, id = 'tex-3'): api.PaintStack => entryOf(c).stacks![(entryOf(c).textures.find((t) => t.id === id)!.source as { stack: string }).stack]!;
export const layerIn = (c: api.Companion, name: string): api.PaintLayer => stackIn(c).layers.find((l) => l.name === name)!;

/** The picture that texture `texture`'s layers make together, in full color. */
export function stackImage(d: api.Design, c: api.Companion, texture = 'tex-3'): Image {
  const r = api.stackDrawer(d, c, texture);
  if (!r.ok) throw new Error(r.why);
  const { w, h, count, draw } = r.drawer, out = new Image(w, h), TILE = 64, across = Math.ceil(w / TILE);
  for (let i = 0; i < count; i++) {
    const tile = draw(i), x0 = (i % across) * TILE, y0 = Math.floor(i / across) * TILE, cols = Math.min(TILE, w - x0);
    for (let y = 0; y < Math.min(TILE, h - y0); y++) out.data.set(tile.subarray(y * TILE * 4, (y * TILE + cols) * 4), ((y0 + y) * w + x0) * 4);
  }
  return out;
}

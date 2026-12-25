// SPDX-License-Identifier: MIT
// The synthetic designs that blueprint-v2.test.ts checks against the game's own packer (a recorder of the game code (not in this repository)): each builder
// makes the same design every time, so the test builds it again and compares with what the oracle wrote for the copy that
// a recorder of the game code (not in this repository) saved. Values are chosen away from the game's defaults (a corner intensity of 1, no
// glow, an opacity of 1), which the game leaves out when it writes, so every field survives the game's load and save.
import * as api from '../../src/api/index';
import { Image, rng } from '../../../../tools/test/image';
import { inner } from '../../../../tools/test/inner';

const f32 = Math.fround;

/** A new ship with the streamlining the pins were taken with: new ships start Atmospheric now, and the file holds it. */
const unstreamlined = (name?: string): api.Design => api.applyEdit(api.newDesign('spacecraft', name), api.setDesignProperties({ streamlining: 'Unstreamlined' })).design;

/** Bytes as the game's files have them: the high byte first. */
export class Bytes {
  private readonly out: number[] = [];
  private put(n: number, set: (v: DataView) => void): this {
    const b = new Uint8Array(n);
    set(new DataView(b.buffer));
    return this.raw(b);
  }
  raw(b: Uint8Array): this {
    for (const x of b) this.out.push(x);
    return this;
  }
  u8(x: number): this { return this.put(1, (v) => v.setUint8(0, x)); }
  u16(x: number): this { return this.put(2, (v) => v.setUint16(0, x)); }
  u32(x: number): this { return this.put(4, (v) => v.setUint32(0, x)); }
  f32(x: number): this { return this.put(4, (v) => v.setFloat32(0, x)); }
  f64(...xs: readonly number[]): this { return this.put(8 * xs.length, (v) => xs.forEach((x, i) => v.setFloat64(8 * i, x))); }
  done(): Uint8Array { return Uint8Array.from(this.out); }
}

/** A corner trailer: effect coordinates (0x02), effect intensity (0x04) and glow (0x10), each when given. */
function trailer(t: { eff?: [number, number]; int?: number; glow?: [number, number, number] }): Uint8Array {
  const b = new Bytes().u8((t.eff ? 0x02 : 0) | (t.int !== undefined ? 0x04 : 0) | (t.glow ? 0x10 : 0));
  if (t.eff) b.f32(t.eff[0]).f32(t.eff[1]);
  if (t.int !== undefined) b.f32(t.int);
  // A QColor: its kind (1, RGB), then alpha, red, green, blue and a pad of 16 bits each.
  if (t.glow) b.u8(1).u16(0xffff).u16(t.glow[0] * 257).u16(t.glow[1] * 257).u16(t.glow[2] * 257).u16(0);
  return b.done();
}

type Vertex = api.Face['tris'][number][number];
const vtx = (x: number, y: number, z: number, extra: Uint8Array = Uint8Array.of(0)): Vertex => ({ pos: [x, y, z], uv: [f32(x / 4), f32(y / 4)], normal: [0, 0, 1], extra });
const attrOf = (a: Readonly<Record<string, number>>): Uint8Array => inner('geometry.encodeFaceAttr', a);

/** A design with one Mesh part holding a triangle, a quad and a polygon, its corners carrying each trailer kind. */
export function facesDesign(): api.Design {
  const d = unstreamlined('Faces');
  const glow = trailer({ glow: [200, 120, 40] }), eff = trailer({ eff: [0.25, 0.75] }), int = trailer({ int: 0.5 });
  const all = trailer({ eff: [0.5, 0.125], int: 0.75, glow: [10, 20, 30] });
  const attr = attrOf({ texIndex: 3, opacity: f32(0.5), selfIllumination: f32(0.25), surfaceEffect: 2 });
  const tri: api.Face = { type: 1, attr, tris: [[vtx(0, 0, 0, glow), vtx(1, 0, 0, eff), vtx(0, 1, 0, int)]], edges: [] };
  // The quad's two triangles share two corners, which the v2 tables store once.
  const q = [vtx(2, 0, 0, all), vtx(3, 0, 0), vtx(3, 1, 0, glow), vtx(2, 1, 0)];
  const quad: api.Face = { type: 2, attr: attrOf({ shine: f32(0.5), reflectivity: f32(0.125) }), tris: [[q[0]!, q[1]!, q[2]!], [q[2]!, q[3]!, q[0]!]], edges: [] };
  const p = [vtx(5, 0, 0), vtx(6, 0, 0, eff), vtx(6.5, 1, 0), vtx(5.5, 1.5, 0, all), vtx(4.5, 1, 0, int)];
  const poly: api.Face = {
    type: 3, attr: attrOf({ colorTheme: 1 }), tris: [[p[0]!, p[1]!, p[2]!], [p[0]!, p[2]!, p[3]!], [p[0]!, p[3]!, p[4]!]],
    edges: p.map((a, i) => new Bytes().f64(...a.pos, ...p[(i + 1) % p.length]!.pos).done()),
  };
  return { ...d, parts: [...d.parts, { ...inner<api.Part>('fresh-part.freshPart', 1, 1), faces: [tri, quad, poly] }] };
}

/** A design with one door made from a box leaf by makeDoor: 11 motion states. */
export function doorDesign(): api.Design {
  const leaf = api.applyEdit(unstreamlined('Door'), api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [3, 0.3, 6.5]) })).design;
  const doc = new api.DesignDocument(leaf as never);
  doc.apply(api.commandOfEdits([api.makeDoor([leaf.parts.at(-1)!.id])], 'Make Door'));
  return doc.design;
}

const withImages = (name: string, images: readonly { slot: number; png: Uint8Array; name: string }[]): api.Design =>
  api.applyEdits(unstreamlined(name), images.map((i) => api.setPaletteSlot(i.slot, { texLibId: 0, image: i.png, imageName: i.name }))).design;

/** A 1-bit 256 px image, an indexed 512 px one and an RGBA 64 px one, in slots 2, 3 and 4. */
export function paletteDesign(): api.Design {
  const mono = new Image(256, 256);
  for (let y = 0; y < 256; y++) for (let x = 0; x < 256; x++) mono.data.set(((x >> 4) + (y >> 4)) % 2 === 0 ? [255, 255, 255, 255] : [0, 0, 0, 255], (y * 256 + x) * 4);
  const indexed = new Image(512, 512);
  for (let y = 0; y < 512; y++) for (let x = 0; x < 512; x++) {
    const c = ((x >> 5) * 16 + (y >> 5)) & 0xff;
    indexed.data.set([c, 255 - c, (c * 7) & 0xff, 255], (y * 512 + x) * 4);
  }
  const rgba = new Image(64, 64), r = rng(3);
  for (let i = 0; i < rgba.data.length; i++) rgba.data[i] = Math.floor(r() * 256);
  return withImages('Palette', [
    { slot: 2, png: mono.toPng({ depth: 1 }), name: 'Mono' },
    { slot: 3, png: indexed.toPng({ depth: 8 }), name: 'Indexed' },
    { slot: 4, png: rgba.toPng(), name: 'Color' },
  ]);
}

/** A 2048 px RGBA image of seeded noise, opaque: incompressible, so its design's v2 bound passes the limit. */
export function noisePng(seed: number): Uint8Array {
  const img = new Image(2048, 2048), r = rng(seed);
  for (let i = 0; i < img.data.length; i++) img.data[i] = (i & 3) === 3 ? 255 : Math.floor(r() * 256);
  return img.toPng();
}
/** One noise image: the v2 bound passes the limit, so the game's level-19 path runs. */
export const noisyDesign = (): api.Design => withImages('Noisy', [{ slot: 2, png: noisePng(7), name: 'Noise' }]);
/** Two noise images: the old figure passes the ceiling, so only it counts. */
export const overDesign = (): api.Design => withImages('Over', [{ slot: 2, png: noisePng(7), name: 'Noise' }, { slot: 3, png: noisePng(8), name: 'Noise 2' }]);

/** Every synthetic fixture by its file name (without .SoH). */
export const BPV2_FIXTURES: Readonly<Record<string, () => api.Design>> = {
  empty: () => unstreamlined(),
  faces: facesDesign,
  door: doorDesign,
  palette: paletteDesign,
  noisy: noisyDesign,
  over: overDesign,
};

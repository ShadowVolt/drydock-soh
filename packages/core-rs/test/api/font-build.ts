// SPDX-License-Identifier: MIT
// Builds small TrueType and CFF OpenType fonts from scratch for the font tests: glyph 0 is .notdef and U+0041 on are
// glyphs 1, 2, … (or a cmap table given whole). Checksums are left 0; the reader ignores them.
import { readFileSync } from 'node:fs';

export const antonio = (): Uint8Array => new Uint8Array(readFileSync(new URL('../../assets/fonts/Antonio.ttf', import.meta.url)));
export const w16 = (x: number): number[] => [(x >> 8) & 255, x & 255];
export const w32 = (x: number): number[] => [(x >>> 24) & 255, (x >>> 16) & 255, (x >>> 8) & 255, x & 255];
type Bytes = Uint8Array | readonly number[];

export interface FontMetrics {
  upm?: number;
  asc?: number;
  desc?: number;
  adv?: number;
  cap?: number;
  /** OS/2's typographic ascender and descender, and its win ascent and descent (default 0). */
  typo?: readonly [number, number];
  win?: readonly [number, number];
  /** Code points mapped, from U+0041 (default 26). */
  cps?: number;
  /** A whole cmap table instead. */
  cmap?: readonly number[];
}

export function sfnt(sig: number, tabs: Record<string, Bytes>): Uint8Array {
  const names = Object.keys(tabs).sort(), pos: number[] = [];
  let off = 12 + 16 * names.length;
  for (const n of names) {
    pos.push(off);
    off += (tabs[n]!.length + 3) & ~3;
  }
  const b = new Uint8Array(off), v = new DataView(b.buffer);
  v.setUint32(0, sig);
  v.setUint16(4, names.length);
  names.forEach((n, i) => {
    const e = 12 + 16 * i;
    for (let k = 0; k < 4; k++) b[e + k] = n.charCodeAt(k);
    v.setUint32(e + 8, pos[i]!);
    v.setUint32(e + 12, tabs[n]!.length);
    b.set(tabs[n]!, pos[i]!);
  });
  return b;
}

/** A cmap table of one subtable (its platform 3, encoding 10). */
export const cmapOf = (sub: readonly number[]): number[] => [0, 0, ...w16(1), ...w16(3), ...w16(10), ...w32(12), ...sub];
/** A format 12 subtable of one group: `cps` code points from U+0041 to glyphs 1 on. */
export const format12 = (cps: number): number[] => [...w16(12), 0, 0, ...w32(28), ...w32(0), ...w32(1), ...w32(0x41), ...w32(0x41 + cps - 1), ...w32(1)];

function base(o: FontMetrics, n: number): Record<string, number[]> {
  const head = new Array<number>(54).fill(0);
  head.splice(18, 2, ...w16(o.upm ?? 1000));
  head.splice(50, 2, ...w16(1)); // long loca
  const hhea = new Array<number>(36).fill(0);
  hhea.splice(4, 2, ...w16((o.asc ?? 800) & 0xffff));
  hhea.splice(6, 2, ...w16((o.desc ?? -200) & 0xffff));
  hhea.splice(34, 2, ...w16(1));
  const maxp = [0, 1, 0, 0, ...w16(n), ...new Array<number>(26).fill(0)];
  const os2 = new Array<number>(96).fill(0);
  os2.splice(0, 2, ...w16(4));
  os2.splice(68, 4, ...w16((o.typo?.[0] ?? 0) & 0xffff), ...w16((o.typo?.[1] ?? 0) & 0xffff));
  os2.splice(74, 4, ...w16(o.win?.[0] ?? 0), ...w16(o.win?.[1] ?? 0));
  os2.splice(88, 2, ...w16((o.cap ?? 700) & 0xffff));
  return { head, hhea, maxp, 'OS/2': os2, cmap: [...(o.cmap ?? cmapOf(format12(o.cps ?? 26)))], hmtx: [...w16(o.adv ?? 500), 0, 0] };
}

/**
 * A TrueType font of `glyphs`, then `copies` pairs of an empty glyph and one sharing the last glyph's data (loca goes
 * back to its start and on to its end, over and over).
 */
export function ttf(glyphs: readonly Uint8Array[], o: FontMetrics = {}, copies = 0): Uint8Array {
  const off = [0];
  for (const g of glyphs) off.push(off[off.length - 1]! + ((g.length + 3) & ~3));
  const end = off[off.length - 1]!, start = off[off.length - 2] ?? 0;
  const glyf = new Uint8Array(end || 4);
  glyphs.forEach((g, i) => glyf.set(g, off[i]));
  for (let i = 0; i < copies; i++) off.push(start, end);
  return sfnt(0x00010000, { ...base(o, off.length - 1), glyf, loca: off.flatMap(w32) });
}

/** A TrueType simple glyph: its contours' end points, then its flags and coordinates. */
export function simple(ends: readonly number[], body: readonly number[]): Uint8Array {
  const r = [...w16(ends.length), 0, 0, 0, 0, 0, 0, 0, 0];
  for (const e of ends) r.push(...w16(e));
  r.push(0, 0);
  for (const b of body) r.push(b);
  return new Uint8Array(r);
}

/** A box `w` × `h`. */
export const boxGlyph = (w = 500, h = 700): Uint8Array => simple([3], [1, 1, 1, 1, ...w16(0), ...w16(w), ...w16(0), ...w16(-w), ...w16(0), ...w16(0), ...w16(h), ...w16(0)]);
/** A box from (x, y), `w` × `h`. */
export const boxAt = (x: number, y: number, w: number, h: number): Uint8Array => simple([3], [1, 1, 1, 1, ...w16(x), ...w16(w), ...w16(0), ...w16(-w), ...w16(y), ...w16(0), ...w16(h), ...w16(0)]);
/** One contour of `n` points, up and down by `h` a step, right one unit every hundred. */
export function zigzag(n: number, h: number): Uint8Array {
  const body: number[] = [];
  for (let i = 0; i < n; i++) body.push(1 | 2 | 16);
  for (let i = 0; i < n; i++) body.push(i % 100 ? 0 : 1);
  for (let i = 0; i < n; i++) body.push(...w16(i % 2 ? -h : h));
  return simple([n - 1], body);
}
/** A 65536-point glyph in about half a kilobyte (repeated flags, every point at the origin). */
export function hugeGlyph(): Uint8Array {
  const body: number[] = [];
  for (let k = 0; k < 256; k++) body.push(0x31 | 8, 255);
  return simple([65535], body);
}

/** A CFF INDEX. */
export function index(items: readonly Bytes[], os = 4): number[] {
  if (!items.length) return [0, 0];
  const out = [...w16(items.length), os], e = (x: number): number[] => w32(x).slice(4 - os);
  let o = 1;
  out.push(...e(o));
  for (const it of items) out.push(...e((o += it.length)));
  for (const it of items) for (const b of it) out.push(b);
  return out;
}
const n5 = (x: number): number[] => [29, ...w32(x)];
/** A charstring (or dict) number. */
export const num = (x: number): number[] => [28, ...w16(x)];

/** A CFF OpenType font of charstrings `chars`, global subroutines `g` and local ones `l` (or a CID font's FDArray and FDSelect). */
export function cff(
  chars: readonly (readonly number[])[], g: readonly (readonly number[])[], l: readonly (readonly number[])[], o: FontMetrics = {},
  cid?: { fdarray: Uint8Array; fdselect: readonly number[] },
): Uint8Array {
  const head = [1, 0, 4, 4], names = index([[65]]), strs = index([]), gs = index(g), cs = index(chars);
  const topsLen = 3 + 8 + (cid ? 20 : 17);
  const csO = head.length + names.length + topsLen + strs.length + gs.length, p = csO + cs.length;
  const priv = [...n5(6), 19];
  const top = cid ? [...n5(csO), 17, ...n5(p), 12, 36, ...n5(p + cid.fdarray.length), 12, 37] : [...n5(csO), 17, ...n5(priv.length), ...n5(p), 18];
  const tail: Bytes[] = cid ? [cid.fdarray, cid.fdselect] : [priv, index(l)];
  const parts: Bytes[] = [head, names, index([top]), strs, gs, cs, ...tail];
  const c = new Uint8Array(parts.reduce((s, x) => s + x.length, 0));
  let q = 0;
  for (const x of parts) {
    c.set(x, q);
    q += x.length;
  }
  return sfnt(0x4f54544f, { ...base(o, chars.length), 'CFF ': c });
}

/** A charstring drawing a 500×700 box, and one drawing nothing. */
export const boxChars = (): number[] => [...num(0), ...num(0), 21, ...num(500), ...num(700), ...num(-500), 6, 14];
export const ENDCHAR = [14];

/** `b` with `f` run on table `tag` (a DataView of the file, and the table's offset). */
export function patchTable(b: Uint8Array, tag: string, f: (v: DataView, off: number) => void): Uint8Array {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  for (let i = 0; i < v.getUint16(4); i++) {
    const e = 12 + 16 * i;
    if (String.fromCharCode(...b.slice(e, e + 4)) === tag) f(v, v.getUint32(e + 8));
  }
  return b;
}

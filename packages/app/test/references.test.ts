// SPDX-License-Identifier: MIT
// Reference pictures on disk (main/references.ts): stored in the design's references/ folder, read under Claude's own
// rule, copied by Save As; and the page's rules for what a picked file becomes (references-panel.ts, without the DOM).
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { deflateSync } from 'node:zlib';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { copyReferences, MAX_REFERENCE_BYTES, readReference, referenceFolderOf, storeReference, storeReferenceHandler } from '../src/main/references';
import { addPictures, exifOrientation, imageKind, imageSize, pictureToAdd, pngName, type Decode } from '../src/renderer/model/references-panel';
import { TEXT } from '../src/shared/text';

/** When set, the next write of a temporary picture writes half its bytes and then fails, as a full disk does. */
const failWrites = vi.hoisted(() => ({ on: false }));
/** When set, another file appears under the picture's name just before it is put in place (the rename or link). */
const race = vi.hoisted(() => ({ bytes: null as Uint8Array | null }));
/** When set, link fails with this code, as a drive with no hard links does. */
const noLink = vi.hoisted(() => ({ code: null as string | null }));
vi.mock('node:fs/promises', async (importOriginal) => {
  const real = await importOriginal<typeof import('node:fs/promises')>();
  return {
    ...real,
    writeFile: async (...args: Parameters<typeof real.writeFile>) => {
      const [path, data] = args;
      if (failWrites.on && typeof path === 'string' && path.endsWith('.part') && data instanceof Uint8Array) {
        await real.writeFile(path, data.subarray(0, data.length >> 1));
        throw Object.assign(new Error('ENOSPC: no space left on device'), { code: 'ENOSPC' });
      }
      return real.writeFile(...args);
    },
    rename: async (from: string, to: string) => {
      if (race.bytes !== null) await real.writeFile(to, race.bytes);
      race.bytes = null;
      return real.rename(from, to);
    },
    link: async (from: string, to: string) => {
      if (noLink.code !== null) throw Object.assign(new Error(`${noLink.code}: link failed`), { code: noLink.code });
      if (race.bytes !== null) await real.writeFile(to, race.bytes);
      race.bytes = null;
      return real.link(from, to);
    },
  };
});

let dir: string;
let elsewhere: string;
let to: string | null = null;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'drydock-refs-'));
  elsewhere = mkdtempSync(join(tmpdir(), 'drydock-refs-other-'));
});
afterEach(() => {
  for (const d of [dir, elsewhere, to]) if (d) rmSync(d, { recursive: true, force: true });
  to = null;
  failWrites.on = false;
  race.bytes = null;
});

const A = Uint8Array.from([137, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3]);
const B = Uint8Array.from([137, 80, 78, 71, 13, 10, 26, 10, 4, 5, 6]);

/** A PNG of `w` by `h` one-bit grey pixels, all black: small to keep, big when decoded. */
function greyPng(w: number, h: number): Uint8Array {
  const chunk = (type: string, body: Buffer): Buffer => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(body.length);
    return Buffer.concat([len, Buffer.from(type, 'latin1'), body, Buffer.alloc(4)]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 1; // bit depth
  ihdr[9] = 0; // grey
  const raw = Buffer.alloc((Math.ceil(w / 8) + 1) * h);
  return new Uint8Array(Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]));
}

describe('reference pictures on disk', () => {
  it('a second picture of the same name with other bytes gets a number; the same bytes reuse the file', async () => {
    expect(await storeReference(dir, 'side.png', A)).toBe('references/side.png');
    expect(await storeReference(dir, 'side.png', A)).toBe('references/side.png');
    expect(await storeReference(dir, 'side.png', B)).toBe('references/side 2.png');
    expect(await storeReference(dir, 'side.png', B)).toBe('references/side 2.png');
    expect(readFileSync(join(dir, 'references', 'side.png'))).toEqual(Buffer.from(A));
    expect(readFileSync(join(dir, 'references', 'side 2.png'))).toEqual(Buffer.from(B));
  });

  it('a picture is written under a temporary name and renamed into place: no temporary file is left behind', async () => {
    await storeReference(dir, 'side.png', A);
    await storeReference(dir, 'side.png', B);
    expect(readdirSync(join(dir, 'references')).sort()).toEqual(['side 2.png', 'side.png']);
    // A folder in the picture's place: the next number, and still no temporary file.
    const blocked = join(elsewhere, 'references', 'top.png', 'inside');
    mkdirSync(blocked, { recursive: true });
    expect(await storeReference(elsewhere, 'top.png', A)).toBe('references/top 2.png');
    expect(readdirSync(join(elsewhere, 'references')).sort()).toEqual(['top 2.png', 'top.png']);
  });

  it('a write that fails part way (a full disk) leaves no temporary file and no picture', async () => {
    failWrites.on = true;
    await expect(storeReference(dir, 'side.png', A)).rejects.toThrow(/ENOSPC/);
    expect(readdirSync(join(dir, 'references'))).toEqual([]);
  });

  it('a file that appears under the name while the picture is placed is never written over: the next number is used', async () => {
    race.bytes = B;
    expect(await storeReference(dir, 'side.png', A)).toBe('references/side 2.png');
    expect(readFileSync(join(dir, 'references', 'side.png'))).toEqual(Buffer.from(B));
    expect(readFileSync(join(dir, 'references', 'side 2.png'))).toEqual(Buffer.from(A));
    expect(readdirSync(join(dir, 'references')).sort()).toEqual(['side 2.png', 'side.png']);
  });

  it('a drive that refuses hard links with EISDIR still gets the picture, by rename', async () => {
    noLink.code = 'EISDIR';
    try {
      expect(await storeReference(dir, 'side.png', A)).toBe('references/side.png');
      expect(readFileSync(join(dir, 'references', 'side.png'))).toEqual(Buffer.from(A));
      expect(readdirSync(join(dir, 'references'))).toEqual(['side.png']);
    } finally {
      noLink.code = null;
    }
  });

  it('stale temporary files left in references/ by a crash are removed when the folder is opened', async () => {
    mkdirSync(join(dir, 'references'));
    const old = new Date(Date.now() - 60 * 60 * 1000);
    writeFileSync(join(dir, 'references', '.side.png.123-456.part'), A);
    utimesSync(join(dir, 'references', '.side.png.123-456.part'), old, old);
    writeFileSync(join(dir, 'references', '.top.png.124-457.part'), A); // fresh: another write may still be making it
    writeFileSync(join(dir, 'references', 'keep.part'), A); // no leading dot: not one of ours
    utimesSync(join(dir, 'references', 'keep.part'), old, old);
    await storeReference(dir, 'top.png', A);
    expect(readdirSync(join(dir, 'references')).sort()).toEqual(['.top.png.124-457.part', 'keep.part', 'top.png']);
  });

  it('a name with a folder or odd characters in it is kept to a plain file name in references/', async () => {
    expect(await storeReference(dir, '../up/side.png', A)).toBe('references/side.png');
    expect(await storeReference(dir, 'a:b?.png', B)).toBe('references/a_b_.png');
  });

  it('a path that leaves the folder, a link, a file too big and a missing file are refused by name', async () => {
    mkdirSync(join(dir, 'references'));
    writeFileSync(join(dir, 'outside.png'), A);
    writeFileSync(join(dir, 'references', 'side.png'), A);
    expect(await readReference(dir, 'references/side.png')).toEqual(A);
    await expect(readReference(dir, '../x.png')).rejects.toThrow(/x\.png/);
    await expect(readReference(dir, 'references/../outside.png')).rejects.toThrow(/outside\.png/);
    await expect(readReference(dir, 'notes/x.png')).rejects.toThrow(/x\.png/); // not in references/
    await expect(readReference(dir, 'references/sub/x.png')).rejects.toThrow(/x\.png/); // not directly in it
    await expect(readReference(dir, 'references/gone.png')).rejects.toThrow(/gone\.png/);
    if (process.platform !== 'win32') {
      symlinkSync(join(dir, 'outside.png'), join(dir, 'references', 'link.png'));
      await expect(readReference(dir, 'references/link.png')).rejects.toThrow(/link\.png/);
    }
    writeFileSync(join(dir, 'references', 'huge.png'), Buffer.alloc(64 * 1024 * 1024 + 1));
    // Said as a short string either way, so a read that wrongly succeeds fails on the assertion, not by printing 64 MB.
    const huge = await readReference(dir, 'references/huge.png').then((b) => `read ${b.length} bytes`, (e: Error) => e.message);
    expect(huge).toBe(TEXT.reference.tooBig('references/huge.png'));
  });

  it('a references folder that is a link is refused', async () => {
    if (process.platform === 'win32') return; // making links needs rights Windows test runs don't have
    mkdirSync(join(elsewhere, 'pics'));
    writeFileSync(join(elsewhere, 'pics', 'side.png'), A);
    symlinkSync(join(elsewhere, 'pics'), join(dir, 'references'));
    await expect(readReference(dir, 'references/side.png')).rejects.toThrow(/side\.png/);
    await expect(storeReference(dir, 'side.png', A)).rejects.toThrow(/references/);
  });

  it('Save As copies the pictures the new folder lacks, and reuses one with the same bytes', async () => {
    await storeReference(dir, 'side.png', A);
    await storeReference(dir, 'top.png', B);
    to = mkdtempSync(join(tmpdir(), 'drydock-refs-to-'));
    mkdirSync(join(to, 'references'));
    writeFileSync(join(to, 'references', 'top.png'), B); // already there with the same bytes: reused
    expect(await copyReferences(dir, to, ['references/side.png', 'references/top.png'])).toEqual({ notes: [], renamed: {} });
    expect(readFileSync(join(to, 'references/side.png'))).toEqual(Buffer.from(A));
    expect(readFileSync(join(to, 'references/top.png'))).toEqual(Buffer.from(B));
    // a picture gone from the old folder is named in a note; the same folder copies nothing
    const { notes } = await copyReferences(dir, to, ['references/gone.png']);
    expect(notes).toHaveLength(1);
    expect(notes[0]).toMatch(/gone\.png/);
    expect(await copyReferences(dir, dir, ['references/side.png'])).toEqual({ notes: [], renamed: {} });
    expect(existsSync(join(to, 'references', 'gone.png'))).toBe(false);
  });

  it("Save As into a folder whose picture of that name is another one stores this one as 'side 2.png' and says so", async () => {
    await storeReference(dir, 'side.png', A);
    to = mkdtempSync(join(tmpdir(), 'drydock-refs-to-'));
    mkdirSync(join(to, 'references'));
    writeFileSync(join(to, 'references', 'side.png'), B); // another design's picture: left as it is
    writeFileSync(join(to, 'references', 'side 2.png'), B);
    expect(await copyReferences(dir, to, ['references/side.png'])).toEqual({ notes: [], renamed: { 'references/side.png': 'references/side 3.png' } });
    expect(readFileSync(join(to, 'references/side.png'))).toEqual(Buffer.from(B));
    expect(readFileSync(join(to, 'references/side 3.png'))).toEqual(Buffer.from(A));
  });

  it('an unsaved design with no project folder has nowhere to put a picture; one with a project folder uses it', () => {
    expect(referenceFolderOf({ designPath: null, projectRoot: null })).toBeNull();
    expect(referenceFolderOf({ designPath: null, projectRoot: dir })).toBe(dir);
    expect(referenceFolderOf({ designPath: join(elsewhere, 'Ship.SoH'), projectRoot: dir })).toBe(elsewhere);
  });

  it('the store handler refuses with the words the panel shows when there is no folder', async () => {
    expect(await storeReferenceHandler({ designPath: null, projectRoot: null }, 'side.png', A)).toEqual({ ok: false, reason: TEXT.reference.needsFolder });
    expect(await storeReferenceHandler({ designPath: null, projectRoot: dir }, 'side.png', A)).toEqual({ ok: true, file: 'references/side.png', at: join(dir, 'references', 'side.png') });
    expect(await storeReferenceHandler({ designPath: null, projectRoot: dir }, 7, A)).toMatchObject({ ok: false });
  });

  it("main checks what the page asks it to keep: a .png name, a PNG's first bytes, and 64 MB at most", async () => {
    const w = { designPath: null, projectRoot: dir };
    expect(await storeReferenceHandler(w, 'side.jpg', A)).toEqual({ ok: false, reason: TEXT.reference.notPng('side.jpg') });
    expect(await storeReferenceHandler(w, 'side', A)).toEqual({ ok: false, reason: TEXT.reference.notPng('side') });
    const text = new TextEncoder().encode('not a picture');
    expect(await storeReferenceHandler(w, 'side.png', text)).toEqual({ ok: false, reason: TEXT.reference.notPng('side.png') });
    const big = new Uint8Array(MAX_REFERENCE_BYTES + 1);
    big.set(A.subarray(0, 8));
    expect(await storeReferenceHandler(w, 'side.png', big)).toEqual({ ok: false, reason: TEXT.reference.tooBigToKeep('side.png') });
    expect(existsSync(join(dir, 'references'))).toBe(false);
    // A capital .PNG is still a PNG name.
    expect(await storeReferenceHandler(w, 'Side.PNG', A)).toEqual({ ok: true, file: 'references/Side.PNG', at: join(dir, 'references', 'Side.PNG') });
    for (const s of [TEXT.reference.notPng('side.jpg'), TEXT.reference.tooBigToKeep('side.png')]) expect(s).toMatch(/^side\.(jpg|png)\b/); // each names the file
  });
});

/**
 * A JPEG header (no pixels) of `w` by `h` with an APP1 Exif block in byte order `order` whose IFD0 has a Make tag, then
 * Orientation `orientation`. `tiff` lets a test break the block.
 */
function exifJpeg(w: number, h: number, orientation: number, order: 'II' | 'MM', tiff?: (t: number[]) => number[]): Uint8Array {
  const le = order === 'II';
  const u16 = (v: number): number[] => (le ? [v & 0xff, v >> 8] : [v >> 8, v & 0xff]);
  const u32 = (v: number): number[] => (le ? [v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff, v >>> 24] : [v >>> 24, (v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff]);
  // TIFF header, IFD0 at 8: two entries (Make, an ASCII offset; Orientation, one SHORT), then no next IFD
  let t = [...[...order].map((c) => c.charCodeAt(0)), ...u16(42), ...u32(8), ...u16(2)];
  t.push(...u16(0x010f), ...u16(2), ...u32(4), ...u32(38));
  t.push(...u16(0x0112), ...u16(3), ...u32(1), ...u16(orientation), 0, 0);
  t.push(...u32(0), 0x41, 0x43, 0x45, 0);
  if (tiff) t = tiff(t);
  const body = [0x45, 0x78, 0x69, 0x66, 0, 0, ...t]; // "Exif\0\0"
  const len = body.length + 2;
  return Uint8Array.from([0xff, 0xd8, 0xff, 0xe1, len >> 8, len & 0xff, ...body, 0xff, 0xc0, 0, 17, 8, h >> 8, h & 0xff, w >> 8, w & 0xff, 3]);
}

describe("the page's rules for a picked picture", () => {
  it('a JPEG or WebP name is stored as .png; anything else is refused by name', () => {
    expect(pngName('side.jpg')).toBe('side.png');
    expect(pngName('side.JPEG')).toBe('side.png');
    expect(pngName('side.webp')).toBe('side.png');
    expect(pngName('side.png')).toBe('side.png');
    expect(pngName('side')).toBe('side.png');
    expect(imageKind(A)).toBe('png');
    expect(imageKind(Uint8Array.from([0xff, 0xd8, 0xff, 0xe0, 0, 0]))).toBe('jpeg');
    expect(imageKind(new TextEncoder().encode('RIFF\0\0\0\0WEBPVP8 '))).toBe('webp');
    const textBytes = new TextEncoder().encode('just some notes, not a picture');
    expect(imageKind(textBytes)).toBeNull();
    expect(TEXT.reference.notImage('notes.png')).toContain('notes.png');
  });

  it("a picture's size is read from its header: PNG, JPEG (its frame), WebP (each of its three kinds)", () => {
    // 20000 × 10000: only the signature and IHDR, no pixels
    expect(imageSize(greyPng(20000, 10000).subarray(0, 33))).toEqual([20000, 10000]);
    const jpeg = Uint8Array.from([
      0xff, 0xd8, 0xff, 0xe0, 0, 16, 0x4a, 0x46, 0x49, 0x46, 0, 1, 1, 0, 0, 1, 0, 1, 0, 0, // SOI, APP0
      0xff, 0xc2, 0, 17, 8, 0x27, 0x10, 0x4e, 0x20, 3, // a progressive frame: 20000 wide, 10000 high
    ]);
    expect(imageSize(jpeg)).toEqual([20000, 10000]);
    const riff = (chunk: string, body: number[]): Uint8Array => Uint8Array.from([...'RIFF'].map((c) => c.charCodeAt(0)).concat([0, 0, 0, 0], [...'WEBP'].map((c) => c.charCodeAt(0)), [...chunk].map((c) => c.charCodeAt(0)), [0, 0, 0, 0], body));
    // VP8X: the canvas size less one, 24 bits each
    expect(imageSize(riff('VP8X', [0, 0, 0, 0, 0x1f, 0x4e, 0, 0x0f, 0x27, 0]))).toEqual([20000, 10000]);
    // VP8 (lossy): a frame tag, the start code, then 14 bits each
    expect(imageSize(riff('VP8 ', [0, 0, 0, 0x9d, 0x01, 0x2a, 0x90, 0x01, 0xc8, 0x00]))).toEqual([400, 200]);
    // VP8L (lossless): 0x2f, then the width and height less one, 14 bits each
    const w = 399, h = 199, bits = w | (h << 14);
    expect(imageSize(riff('VP8L', [0x2f, bits & 0xff, (bits >> 8) & 0xff, (bits >> 16) & 0xff, (bits >> 24) & 0xff]))).toEqual([400, 200]);
    expect(imageSize(new TextEncoder().encode('not a picture'))).toBeNull();
  });

  it("a JPEG's EXIF orientation is read in either byte order; 5 to 8 turn it, so its width and height swap", () => {
    for (const order of ['II', 'MM'] as const) {
      for (let o = 1; o <= 8; o++) {
        const jpeg = exifJpeg(8000, 6000, o, order);
        expect(exifOrientation(jpeg), `${order} ${o}`).toBe(o);
        expect(imageSize(jpeg), `${order} ${o}`).toEqual(o >= 5 ? [6000, 8000] : [8000, 6000]);
      }
    }
    // no Exif block: no turn
    expect(exifOrientation(Uint8Array.from([0xff, 0xd8, 0xff, 0xc0, 0, 17, 8, 0, 200, 1, 0x90, 3]))).toBe(1);
    expect(exifOrientation(greyPng(400, 200))).toBe(1);
  });

  it('an over-4096 portrait photo turned by EXIF is shrunk the right way round, so its plane is portrait', async () => {
    const asked: ([number, number] | null)[] = [];
    const decode: Decode = async (_bytes, _type, to) => {
      asked.push(to);
      return { png: Uint8Array.from([1]), from: to ?? [0, 0], to: to ?? [0, 0] };
    };
    // a phone photo: stored 8000 × 6000 (landscape), orientation 6 (turn 90° clockwise), so it shows 6000 × 8000
    const r = await pictureToAdd(exifJpeg(8000, 6000, 6, 'MM'), 'plan.jpg', decode);
    expect(asked).toEqual([[3072, 4096]]);
    expect(r.from).toEqual([6000, 8000]);
    expect(r.to).toEqual([3072, 4096]);
    // the panel's plane aspect, height over width
    expect(r.to[1] / r.to[0]).toBeCloseTo(8000 / 6000, 3);
  });

  it('a broken Exif block is ignored: no turn, no throw, nothing read past the bytes', () => {
    const header = (b: Uint8Array): [number, number] | null => imageSize(b);
    const cases: [string, Uint8Array][] = [
      ['an unknown byte order', exifJpeg(8000, 6000, 6, 'II', (t) => [0x58, 0x58, ...t.slice(2)])],
      ['not 42', exifJpeg(8000, 6000, 6, 'II', (t) => [t[0]!, t[1]!, 43, 0, ...t.slice(4)])],
      ['IFD0 far past the end', exifJpeg(8000, 6000, 6, 'MM', (t) => [...t.slice(0, 4), 0xff, 0xff, 0xff, 0xff, ...t.slice(8)])],
      ['IFD0 inside the header', exifJpeg(8000, 6000, 6, 'II', (t) => [...t.slice(0, 4), 2, 0, 0, 0, ...t.slice(8)])],
      ['65535 entries claimed, two there, neither Orientation', exifJpeg(8000, 6000, 6, 'II', (t) => [...t.slice(0, 8), 0xff, 0xff, ...t.slice(10, 22), 0x13, 0x01, ...t.slice(24)])],
      ['orientation as a LONG', exifJpeg(8000, 6000, 6, 'II', (t) => [...t.slice(0, 24), 4, 0, ...t.slice(26)])],
      ['orientation 9', exifJpeg(8000, 6000, 9, 'II')],
      ['orientation 0', exifJpeg(8000, 6000, 0, 'MM')],
      ['cut off inside IFD0', exifJpeg(8000, 6000, 6, 'II', (t) => t.slice(0, 20))],
    ];
    for (const [what, jpeg] of cases) {
      expect(() => exifOrientation(jpeg), what).not.toThrow();
      expect(exifOrientation(jpeg), what).toBe(1);
      expect(header(jpeg), what).toEqual([8000, 6000]);
    }
    // 65535 entries claimed and the Orientation among the two there: read, and the walk stops at the segment's end
    expect(exifOrientation(exifJpeg(8000, 6000, 6, 'II', (t) => [...t.slice(0, 8), 0xff, 0xff, ...t.slice(10)]))).toBe(6);
    // the APP1 segment says it runs 65535 bytes, the file ends after 30: read up to the end and no further
    const cut = exifJpeg(8000, 6000, 6, 'II').slice(0, 30);
    cut[4] = 0xff;
    cut[5] = 0xff;
    expect(exifOrientation(cut)).toBe(1);
    expect(header(cut)).toBeNull();
    // a segment length under 2, and the bytes cut in every place, never throw
    const zero = exifJpeg(8000, 6000, 6, 'II');
    zero[4] = 0;
    zero[5] = 0;
    expect(exifOrientation(zero)).toBe(1);
    const whole = exifJpeg(8000, 6000, 6, 'MM');
    for (let n = 0; n <= whole.length; n++) expect(() => imageSize(whole.subarray(0, n))).not.toThrow();
    for (let i = 0; i < whole.length; i++) {
      const b = whole.slice();
      b[i] = 0xff;
      expect(() => imageSize(b)).not.toThrow();
      const c = whole.slice();
      c[i] = 0;
      expect(() => imageSize(c)).not.toThrow();
    }
  });

  it('a picture over 8192 px on a side is shrunk while it is decoded, to 4096 px, not refused', async () => {
    const asked: { type: string; to: [number, number] | null }[] = [];
    const decode: Decode = async (_bytes, type, to) => {
      asked.push({ type, to });
      return { png: Uint8Array.from([1, 2, 3]), from: [20000, 10000], to: to ?? [20000, 10000] };
    };
    // a header that says 20000 × 10000: the decoder is asked for 4096 × 2048 at once
    const big = greyPng(20000, 10000).subarray(0, 33);
    expect(await pictureToAdd(big, 'plan.png', decode)).toEqual({ png: Uint8Array.from([1, 2, 3]), from: [20000, 10000], to: [4096, 2048] });
    expect(asked).toEqual([{ type: 'image/png', to: [4096, 2048] }]);
    // a PNG within the cap is kept as it is, with no decode
    asked.length = 0;
    const small = greyPng(400, 200);
    expect(await pictureToAdd(small, 'side.png', decode)).toEqual({ png: small, from: [400, 200], to: [400, 200] });
    expect(asked).toEqual([]);
    // a JPEG within the cap is decoded at its own size, with no size asked for: a photo turned by its EXIF data keeps
    // the decoder's own width and height, which the header's may have the wrong way round
    const jpeg = Uint8Array.from([0xff, 0xd8, 0xff, 0xc0, 0, 17, 8, 0, 200, 1, 0x90, 3]);
    expect(await pictureToAdd(jpeg, 'side.jpg', decode)).toMatchObject({ from: [20000, 10000], to: [20000, 10000] });
    expect(asked).toEqual([{ type: 'image/jpeg', to: null }]);
    // anything else is refused by name; a decode that fails names the size
    await expect(pictureToAdd(new TextEncoder().encode('notes'), 'notes.png', decode)).rejects.toThrow(TEXT.reference.notImage('notes.png'));
    const failing: Decode = async () => {
      throw new Error('out of memory');
    };
    await expect(pictureToAdd(big, 'plan.png', failing)).rejects.toThrow(TEXT.reference.cantReadSized('plan.png', [20000, 10000]));
  });

  it('a picture over 4096 px is brought down and the panel says so', () => {
    const r = api.resizeToLimit(greyPng(8000, 3000), 4096);
    expect(r.from).toEqual([8000, 3000]);
    expect(r.to).toEqual([4096, 1536]);
    expect(api.pngSize(r.png)).toEqual([4096, 1536]);
    for (const part of ['side.png', '8000', '3000', '4096', '1536']) expect(TEXT.reference.downscaled('side.png', [8000, 3000], [4096, 1536])).toContain(part);
  });
});

describe('addPictures: downloaded pictures become planes in one step (1b-2b Task 16)', () => {
  const design = api.applyEdits(api.newDesign('spacecraft', 'S'), [api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) })]).design;
  const JPEG = Uint8Array.from([0xff, 0xd8, 0xff, 0xe0, 0, 2]);
  /** A document the edits go into, and the pictures stored, by file. */
  function world(): { doc: api.DesignDocument; host: Parameters<typeof addPictures>[2]['host']; stored: Map<string, Uint8Array>; store: Parameters<typeof addPictures>[2]['store']; edits: api.CompanionEdit[] } {
    const doc = new api.DesignDocument(design as never);
    const edits: api.CompanionEdit[] = [];
    const host = {
      get design() { return doc.design; },
      get companion() { return doc.companion; },
      companionEdit: async (e: api.CompanionEdit) => {
        edits.push(e);
        return doc.apply(api.commandOfCompanionEdit(e));
      },
    };
    const stored = new Map<string, Uint8Array>();
    const store = async (name: string, png: Uint8Array): Promise<{ ok: true; file: string }> => {
      stored.set(`references/${name}`, png);
      return { ok: true, file: `references/${name}` };
    };
    return { doc, host, stored, store, edits };
  }
  const decoded: string[] = [];
  const decode: Decode = async (_b, type) => {
    decoded.push(type);
    return { png: A, from: [400, 200], to: [400, 200] };
  };

  it('a JPEG link goes through the decoder and comes out a stored PNG with one plane', async () => {
    const w = world();
    const r = await addPictures([{ url: 'https://a.test/side.jpg', ok: true, bytes: JPEG, name: 'side.jpg' }], 'left', { host: w.host, store: w.store, decode });
    expect(decoded.at(-1)).toBe('image/jpeg');
    expect([...w.stored.keys()]).toEqual(['references/side.png']);
    expect(w.stored.get('references/side.png')).toEqual(A);
    expect(w.doc.companion.references.map((p) => [p.file, p.view])).toEqual([['references/side.png', 'left']]);
    expect(r.lines).toEqual([TEXT.reference.added('https://a.test/side.jpg', 'references/side.png')]);
    expect(r.added).toBe(1);
  });

  it('a batch of two adds both planes in one setReferences, one undo step; a refused link keeps its line', async () => {
    const w = world();
    const r = await addPictures(
      [
        { url: 'https://a.test/side.png', ok: true, bytes: A, name: 'side.png' },
        { url: 'http://b.test/x.png', ok: false, why: TEXT.reference.notHttps('http://b.test/x.png') },
        { url: 'https://a.test/top.png', ok: true, bytes: B, name: 'top.png' },
      ],
      'top',
      { host: w.host, store: w.store, decode },
    );
    expect(w.edits.map((e) => e.op)).toEqual(['setReferences']);
    expect(w.doc.companion.references.map((p) => p.file)).toEqual(['references/side.png', 'references/top.png']);
    expect(new Set(w.doc.companion.references.map((p) => p.id)).size).toBe(2);
    expect(r.lines[1]).toBe(TEXT.reference.notHttps('http://b.test/x.png'));
    expect(r.added).toBe(2);
    w.doc.undo();
    expect(w.doc.companion.references).toEqual([]);
  });

  it('a picture the page can\'t read is refused on its line, and nothing is added for it', async () => {
    const w = world();
    const failing: Decode = async () => {
      throw new Error('no');
    };
    const r = await addPictures([{ url: 'https://a.test/x.webp', ok: true, bytes: new TextEncoder().encode('RIFF\0\0\0\0WEBPVP8 '), name: 'x.webp' }], 'left', { host: w.host, store: w.store, decode: failing });
    expect(r.added).toBe(0);
    expect(w.edits).toEqual([]);
    expect(r.lines[0]).toBe(`https://a.test/x.webp: ${TEXT.reference.cantRead('x.webp')}`);
  });
  it('pictures that arrive after another design was opened are dropped: nothing stored, no edit, one line each (final review m3)', async () => {
    const w = world();
    const r = await addPictures(
      [{ url: 'https://a.test/side.png', ok: true, bytes: A, name: 'side.png' }, { url: 'https://a.test/top.png', ok: true, bytes: B, name: 'top.png' }],
      'left',
      { host: w.host, store: w.store, decode, current: () => false },
    );
    expect(r.added).toBe(0);
    expect(w.stored.size).toBe(0);
    expect(w.edits).toEqual([]);
    expect(r.lines).toEqual([TEXT.reference.otherDesign('https://a.test/side.png'), TEXT.reference.otherDesign('https://a.test/top.png')]);
    expect(r.problems).toEqual([TEXT.reference.designChanged]);
  });

  it('a design opened while the pictures are being stored: the edit is not made', async () => {
    const w = world();
    let open = true;
    const store: typeof w.store = async (name, png) => {
      open = false; // another design opens while main keeps the file
      return w.store(name, png);
    };
    const r = await addPictures([{ url: 'https://a.test/side.png', ok: true, bytes: A, name: 'side.png' }], 'left', { host: w.host, store, decode, current: () => open });
    expect(r.added).toBe(0);
    expect(w.edits).toEqual([]);
    expect(r.problems).toEqual([TEXT.reference.designChanged]);
  });
});

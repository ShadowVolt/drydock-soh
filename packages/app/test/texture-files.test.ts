// SPDX-License-Identifier: MIT
// The texture list's source images on disk (main/texture-files.ts, Surface A Task 2): kept unchanged in the textures
// folder beside the design, a JPEG with a lossless PNG of its pixels, refused with nowhere to go, copied by Save As.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { TEXT } from '../src/shared/text';
import { copyTexturesForSaveAs, placeTexture, placeTextureHandler, PlacedTextures, rgbaPng, textureFilesOf, textureSourcesHandler, unsavedImageProblem, unsavedNameProblem, UNSAVED_MAX_BYTES, writeUnsavedSources } from '../src/main/texture-files';
import { companionData } from '../src/main/companion-files';
import { decodePng, pixelRgba } from '../../../tools/test/png';
import { companionText } from '@drydock-soh/core/api';

let base: string;
beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-textures-'));
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

/** A 3 x 2 picture, every pixel its own color, one of them half clear. */
const PIXELS = { w: 3, h: 2, px: Uint8Array.from([255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 10, 20, 30, 128, 200, 200, 200, 255, 1, 2, 3, 255]) };
const PNG = rgbaPng(PIXELS.w, PIXELS.h, PIXELS.px);
/** The first bytes of a JPEG file (no decoder reads it here: the page sends its pixels along). */
const JPEG = Uint8Array.of(0xff, 0xd8, 0xff, 0xe0, 0, 16, 74, 70, 73, 70, 0, 1, 0xff, 0xd9);

describe('texture files', () => {
  it('copies the file into the textures folder unchanged', async () => {
    const design = join(base, 'Ship.SoH');
    const r = await placeTexture(design, null, 'plates.png', PNG);
    expect(r).toEqual({ file: 'textures/plates.png', created: ['textures/plates.png'] });
    expect(new Uint8Array(readFileSync(join(base, 'textures', 'plates.png')))).toEqual(PNG);
    // The same bytes again reuse the file; other bytes under that name get the next number.
    expect(await placeTexture(design, null, 'plates.png', PNG)).toEqual({ file: 'textures/plates.png', created: [] });
    expect(await placeTexture(design, null, 'plates.png', rgbaPng(1, 1, Uint8Array.of(9, 9, 9, 255)))).toEqual({ file: 'textures/plates 2.png', created: ['textures/plates 2.png'] });
  });

  it('a JPEG gets a lossless PNG copy beside it', async () => {
    const r = await placeTexture(join(base, 'Ship.SoH'), null, 'photo.jpg', JPEG, PIXELS);
    expect(r.file).toBe('textures/photo.png');
    expect(r.original).toBe('textures/photo.jpg');
    expect(new Uint8Array(readFileSync(join(base, 'textures', 'photo.jpg')))).toEqual(JPEG);
    const d = decodePng(new Uint8Array(readFileSync(join(base, 'textures', 'photo.png'))));
    expect([d.width, d.height]).toEqual([3, 2]);
    const got: number[] = [];
    for (let y = 0; y < 2; y++) for (let x = 0; x < 3; x++) {
      got.push(...pixelRgba(d, x, y).map((v) => Math.round(v * 255)));
    }
    expect(got).toEqual([...PIXELS.px]);
    // Without its pixels a JPEG is refused, and nothing is written.
    await expect(placeTexture(join(base, 'Ship.SoH'), null, 'other.jpg', JPEG)).rejects.toThrow(TEXT.surface.notPng('other.jpg'));
    expect(existsSync(join(base, 'textures', 'other.jpg'))).toBe(false);
  });

  it('an untitled design without a project folder is refused', async () => {
    await expect(placeTexture(null, null, 'plates.png', PNG)).rejects.toThrow(TEXT.surface.needsFolder);
    expect(await placeTextureHandler({ designPath: null, projectRoot: null }, 'plates.png', PNG, undefined)).toEqual({ ok: false, reason: TEXT.surface.needsFolder });
    // An untitled design with a project folder keeps it there.
    expect(await placeTexture(null, base, 'plates.png', PNG)).toEqual({ file: 'textures/plates.png', created: ['textures/plates.png'] });
    expect(existsSync(join(base, 'textures', 'plates.png'))).toBe(true);
    // The handler refuses what isn't a call: a name that isn't text, pixels of the wrong size.
    expect(await placeTextureHandler({ designPath: null, projectRoot: base }, 7, PNG, undefined)).toEqual({ ok: false, reason: TEXT.surface.badCall });
    expect(await placeTextureHandler({ designPath: null, projectRoot: base }, 'a.jpg', JPEG, { w: 2, h: 2, px: new Uint8Array(4) })).toEqual({ ok: false, reason: TEXT.surface.badCall });
  });

  it('Save As copies the textures folder', async () => {
    const from = join(base, 'old');
    const to = join(base, 'new');
    mkdirSync(join(from, 'textures'), { recursive: true });
    mkdirSync(join(to, 'textures'), { recursive: true });
    writeFileSync(join(from, 'textures', 'plates.png'), PNG);
    writeFileSync(join(from, 'textures', 'sign.png'), PNG);
    // A file of that name with other bytes is already in the new folder: this one is kept under the next number.
    const other = rgbaPng(1, 1, Uint8Array.of(1, 1, 1, 255));
    writeFileSync(join(to, 'textures', 'sign.png'), other);
    const companion = `${JSON.stringify({
      drydock: 1,
      surface: { textures: [
        { id: 'tex-1', name: 'Plates', source: { file: 'textures/plates.png' }, depth: 8, dither: false, repeats: true, place: null },
        { id: 'tex-2', name: 'Sign', source: { file: 'textures/sign.png' }, depth: 1, dither: false, repeats: false, place: null },
        { id: 'tex-3', name: 'Gone', source: { file: 'textures/gone.png' }, depth: 8, dither: false, repeats: true, place: null },
        { id: 'tex-4', name: 'Floor', source: { library: 44 }, depth: 'auto', dither: false, repeats: true, place: null },
      ], pins: [0, 1], repeatSize: null },
    }, null, 2)}\n`;
    const files = textureFilesOf(companion);
    expect(files).toEqual(['textures/plates.png', 'textures/sign.png', 'textures/gone.png']);
    const r = await copyTexturesForSaveAs(from, to, files);
    expect(new Uint8Array(readFileSync(join(to, 'textures', 'plates.png')))).toEqual(PNG);
    expect(new Uint8Array(readFileSync(join(to, 'textures', 'sign 2.png')))).toEqual(PNG);
    expect(new Uint8Array(readFileSync(join(to, 'textures', 'sign.png')))).toEqual(other); // never written over
    expect(r.renamed).toEqual({ 'textures/sign.png': 'textures/sign 2.png' });
    expect(r.notes).toHaveLength(2); // the renamed one and the one that's gone
    expect(r.notes.some((n) => n.includes('textures/gone.png'))).toBe(true);
  });

  it.skipIf(process.platform !== 'win32')('Save As to the same folder spelled in another case copies nothing (fix round 1, M3)', async () => {
    mkdirSync(join(base, 'textures'));
    writeFileSync(join(base, 'textures', 'a.png'), PNG);
    const r = await copyTexturesForSaveAs(base, base.toUpperCase(), ['textures/a.png', 'textures/gone.png']);
    expect(r).toEqual({ notes: [], renamed: {} });
  });

  it("reads the texture list's sources from the textures folder in one call, and nothing outside it", async () => {
    // Surface A pre-flight F3: the app hands core the source PNGs, read here by placeTexture's path rules.
    const design = join(base, 'Ship.SoH');
    mkdirSync(join(base, 'textures'));
    writeFileSync(join(base, 'textures', 'plates.png'), PNG);
    writeFileSync(join(base, 'secret.png'), PNG);
    const w = { designPath: design, projectRoot: null };
    const r = await textureSourcesHandler(w, ['textures/plates.png', 'textures/gone.png', '../secret.png', 'textures/../secret.png', 'secret.png', 7]);
    expect(Object.keys(r)).toEqual(['textures/plates.png']);
    expect(r['textures/plates.png']).toEqual(PNG);
    // Not a list: nothing is read.
    expect(await textureSourcesHandler(w, 'textures/plates.png')).toEqual({});
    // An unsaved design reads the project folder's textures; with neither folder, none.
    expect(Object.keys(await textureSourcesHandler({ designPath: null, projectRoot: base }, ['textures/plates.png']))).toEqual(['textures/plates.png']);
    expect(await textureSourcesHandler({ designPath: null, projectRoot: null }, ['textures/plates.png'])).toEqual({});
  });

  it("a refused edit's new file is taken back; a reused file, or one this window didn't write, stays", async () => {
    const design = join(base, 'Ship.SoH');
    const w = { designPath: design, projectRoot: null };
    const placed = new PlacedTextures();
    const first = await placeTexture(design, null, 'plates.png', PNG);
    expect(first.created).toEqual(['textures/plates.png']);
    placed.placed('A', w, first);
    // The same bytes again reuse the file: nothing new to take back.
    expect((await placeTexture(design, null, 'plates.png', PNG)).created).toEqual([]);
    const jpg = await placeTexture(design, null, 'sign.jpg', JPEG, PIXELS);
    expect(jpg.created).toEqual(['textures/sign.jpg', 'textures/sign.png']);
    placed.placed('A', w, jpg);
    // Tab A's plates edit went through: the file is the list's now, never removed.
    placed.kept('A', w, first.created);
    expect(await placed.remove('A', w, [...jpg.created, 'textures/plates.png', '../Ship.SoH'])).toEqual(jpg.created);
    expect(existsSync(join(base, 'textures', 'sign.jpg'))).toBe(false);
    expect(existsSync(join(base, 'textures', 'sign.png'))).toBe(false);
    expect(existsSync(join(base, 'textures', 'plates.png'))).toBe(true);
    // Taken back once: a second ask removes nothing.
    expect(await placed.remove('A', w, jpg.created)).toEqual([]);
  });

  it("a file another tab reuses, a tab closed or a design moved to another folder is never taken back", async () => {
    const design = join(base, 'Ship.SoH');
    const w = { designPath: design, projectRoot: null };
    const placed = new PlacedTextures();
    // Tab A writes a.png new; tab B, in the same folder, places the same bytes and reuses it: it is B's too now.
    const a = await placeTexture(design, null, 'a.png', PNG);
    placed.placed('A', w, a);
    const b = await placeTexture(join(base, 'Other.SoH'), null, 'a.png', PNG);
    expect(b.created).toEqual([]);
    placed.placed('B', { designPath: join(base, 'Other.SoH'), projectRoot: null }, b);
    expect(await placed.remove('A', w, a.created)).toEqual([]);
    expect(existsSync(join(base, 'textures', 'a.png'))).toBe(true);
    // A design saved into another folder: what it placed before is forgotten.
    const c = await placeTexture(design, null, 'c.png', rgbaPng(1, 1, Uint8Array.of(1, 2, 3, 255)));
    placed.placed('A', w, c);
    const moved = { designPath: join(base, 'sub', 'Ship.SoH'), projectRoot: null };
    expect(await placed.remove('A', moved, c.created)).toEqual([]);
    expect(await placed.remove('A', w, c.created)).toEqual([]);
    // A closed tab's list goes with it.
    const e = await placeTexture(design, null, 'e.png', rgbaPng(1, 1, Uint8Array.of(4, 5, 6, 255)));
    placed.placed('A', w, e);
    placed.forget('A');
    expect(await placed.remove('A', w, e.created)).toEqual([]);
    expect(existsSync(join(base, 'textures', 'e.png'))).toBe(true);
  });

  // Surface B Task 4 (R11, R16): a save writes the unsaved images core holds (a keep-look edit's new sources) into the
  // textures folder, before the companion, never over a file; the page drops them from its history once main answers.
  it('saving writes unsaved images into the textures folder and drops them', async () => {
    const design = join(base, 'Ship.SoH');
    const b64 = (b: Uint8Array): string => Buffer.from(b).toString('base64');
    const other = rgbaPng(1, 1, Uint8Array.of(9, 9, 9, 255));
    const unsaved = { 'textures/hull-relaid-1.png': b64(PNG), 'textures/gone-relaid-1.png': b64(PNG), 'textures/bad-relaid-1.png': 'AAAA' };
    // The page's save sends them with the companion; main reads them back as they came.
    expect(companionData({ text: null, overExisting: '{}', unreadable: false, unsaved })!.unsaved).toEqual(unsaved);
    expect(companionData({ text: null, overExisting: '{}', unreadable: false, unsaved: { '../x.png': 'AAAA' } })!.unsaved).toEqual({});
    // Only the ones the texture list names are written; one that isn't a PNG stays unsaved, with a note.
    const r = await writeUnsavedSources(design, unsaved, ['textures/hull-relaid-1.png', 'textures/bad-relaid-1.png']);
    expect(r.written).toEqual(['textures/hull-relaid-1.png']);
    expect(r.renamed).toEqual({});
    expect(r.notes).toHaveLength(1);
    expect(r.notes[0]).toContain('textures/bad-relaid-1.png');
    expect(new Uint8Array(readFileSync(join(base, 'textures', 'hull-relaid-1.png')))).toEqual(PNG);
    expect(existsSync(join(base, 'textures', 'gone-relaid-1.png'))).toBe(false);
    // A file left there by an earlier save with other bytes is never written over: the image goes in under the next
    // number, and the companion is renamed to it (R11). The same bytes again reuse the file.
    writeFileSync(join(base, 'textures', 'sign-relaid-1.png'), other);
    const again = await writeUnsavedSources(design, { 'textures/sign-relaid-1.png': b64(PNG), 'textures/hull-relaid-1.png': b64(PNG) }, ['textures/sign-relaid-1.png', 'textures/hull-relaid-1.png']);
    expect(again.written).toEqual(['textures/hull-relaid-1.png', 'textures/sign-relaid-1.png']);
    expect(again.renamed).toEqual({ 'textures/sign-relaid-1.png': 'textures/sign-relaid-1 2.png' });
    expect(new Uint8Array(readFileSync(join(base, 'textures', 'sign-relaid-1.png')))).toEqual(other);
    expect(new Uint8Array(readFileSync(join(base, 'textures', 'sign-relaid-1 2.png')))).toEqual(PNG);
  });

  it('Save As writes unsaved images into the new folder', async () => {
    mkdirSync(join(base, 'old'));
    mkdirSync(join(base, 'new'));
    const unsaved = { 'textures/hull-relaid-1.png': Buffer.from(PNG).toString('base64') };
    const companion = `${JSON.stringify({ drydock: 1, surface: { textures: [{ id: 'tex-1', name: 'Hull', source: { file: 'textures/hull-relaid-1.png' }, depth: 32, dither: false, repeats: false, place: { slot: 2 } }], pins: [0, 1], repeatSize: null } })}\n`;
    // Save As copies what is on disk; an unsaved image isn't, so it is never copied (nor named as lost): it is written.
    const copied = await copyTexturesForSaveAs(join(base, 'old'), join(base, 'new'), textureFilesOf(companion).filter((f) => !Object.hasOwn(unsaved, f)));
    expect(copied).toEqual({ notes: [], renamed: {} });
    const r = await writeUnsavedSources(join(base, 'new', 'Ship.SoH'), unsaved, textureFilesOf(companion));
    expect(r.written).toEqual(['textures/hull-relaid-1.png']);
    expect(new Uint8Array(readFileSync(join(base, 'new', 'textures', 'hull-relaid-1.png')))).toEqual(PNG);
    expect(existsSync(join(base, 'old', 'textures'))).toBe(false);
  });

  // Review I6: received companion content can't plant files on a save. Unsaved images come only with a recovery copy,
  // and main checks each name, size and image before it writes one.
  it("main refuses an unsaved image's bad name, size or picture, each one alone", async () => {
    // Names: core's rule, mirrored.
    for (const bad of ['x.png', 'textures/a/b.png', 'textures/x.jpg', 'textures/.x.png', 'textures/x..png', 'textures/x .png', 'textures/CON.png', 'textures/nul.png', 'textures/Com3.png', 'textures/lpt9.x.png', 'textures/a<b.png', 'textures/a:b.png', 'textures/a\\b.png',
      // Round 2: COM0 and LPT0, the superscript devices, and a device name with spaces before a dot.
      'textures/COM0.png', 'textures/lpt0.png', 'textures/COM\u00b9.png', 'textures/lpt\u00b3.png', 'textures/NUL .x.png', 'textures/con  .png',
      // Round 3: the console and clock devices.
      'textures/CONIN$.png', 'textures/conout$.png', 'textures/Clock$.png']) {
      expect(unsavedNameProblem(bad), bad).not.toBeNull();
    }
    expect(unsavedNameProblem('textures/hull-relaid-1.png')).toBeNull();
    expect(unsavedNameProblem('textures/console.png')).toBeNull();
    // The page's save drops a badly named one at once.
    const b64 = Buffer.from(PNG).toString('base64');
    expect(companionData({ text: null, overExisting: '{}', unreadable: false, unsaved: { 'textures/NUL.png': b64, 'textures/ok.png': b64 } })!.unsaved).toEqual({ 'textures/ok.png': b64 });
    // Pictures: not a PNG, past 2048 px a side, past 24 MB.
    expect(unsavedImageProblem(Buffer.from('not a png').toString('base64'))).toMatch(/not a PNG/);
    const wide = Buffer.from(PNG);
    wide.writeUInt32BE(4096, 16);
    expect(unsavedImageProblem(wide.toString('base64'))).toMatch(/4096 x 2/);
    expect(unsavedImageProblem('A'.repeat(Math.ceil(UNSAVED_MAX_BYTES / 3) * 4 + 4))).toMatch(/24 MB/);
    expect(unsavedImageProblem(b64)).toBeNull();
    // The signature then any bytes isn't a PNG: the first chunk must be IHDR.
    const noIhdr = Buffer.from(PNG);
    noIhdr.write('IDAT', 12, 'latin1');
    expect(unsavedImageProblem(noIhdr.toString('base64'))).toMatch(/not a PNG/);
    // writeUnsavedSources refuses each with a note and writes the rest; past the total a save writes, the rest stay unsaved.
    const design = join(base, 'Ship.SoH');
    const all = { 'textures/CON.png': b64, 'textures/wide.png': wide.toString('base64'), 'textures/a.png': b64, 'textures/b.png': b64 };
    const r = await writeUnsavedSources(design, all, Object.keys(all), { maxTotal: PNG.length + 1 });
    expect(r.written).toEqual(['textures/a.png']);
    expect(r.notes).toHaveLength(3);
    expect(r.notes.join(' ')).toMatch(/CON\.png/);
    expect(r.notes.join(' ')).toMatch(/wide\.png/);
    expect(r.notes.join(' ')).toMatch(/b\.png.*MB/);
    expect(existsSync(join(base, 'textures', 'CON.png'))).toBe(false);
    expect(existsSync(join(base, 'textures', 'b.png'))).toBe(false);
  });

  it('a name that climbs out is made plain', async () => {
    const r = await placeTexture(join(base, 'Ship.SoH'), null, '../x.png', PNG);
    expect(r).toEqual({ file: 'textures/x.png', created: ['textures/x.png'] });
    expect(existsSync(join(base, 'textures', 'x.png'))).toBe(true);
    expect(existsSync(join(base, 'x.png'))).toBe(false);
  });
});

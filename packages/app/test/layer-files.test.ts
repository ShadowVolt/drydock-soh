// SPDX-License-Identifier: MIT
// Main's part of saving paint layers (Surface C Task 5): what it takes from the page, what it copies or asks for, and the
// rule for replacing a file as main applies it. The rule's own cases are in the tools' layer-files.test.ts.
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { companionData } from '../src/main/companion-files';
import { layerFilesOf, layersListed, layersToWrite, writeLayerFiles } from '../src/main/layer-files';
import { placeTextureHandler } from '../src/main/texture-files';
import { TEXT } from '../src/shared/text';
import { picture } from './helpers/paint';

const sha = (b: Uint8Array): string => createHash('sha256').update(b).digest('hex');
const A = 'textures/a-layer-1.png', B = 'textures/b-layer-1.png';
const t = TEXT.surface.paint;
let base: string;
let dir: string;
let ship: string;
const at = (f: string): string => join(dir, f);
const read = (f: string): Uint8Array => new Uint8Array(readFileSync(at(f)));

beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-layer-files-'));
  dir = join(base, 'ship');
  ship = join(dir, 'Ship.SoH');
  mkdirSync(join(dir, 'textures'), { recursive: true });
  writeFileSync(at(A), picture(1));
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

describe('writing layers from main', () => {
  it('our file is replaced in place', async () => {
    const r = await writeLayerFiles(ship, [{ file: A, png: picture(2), sha256: sha(picture(1)) }], [A], new Set([A]));
    expect(r).toMatchObject({ written: { [A]: { file: A, sha256: sha(picture(2)) } }, notes: [], failed: [] });
    await r.done();
    expect(read(A)).toEqual(picture(2));
    expect(readdirSync(join(dir, 'textures'))).toEqual(['a-layer-1.png']);
  });

  it('a file edited elsewhere stays and the layer gets a new name', async () => {
    writeFileSync(at(A), picture(9));
    const r = await writeLayerFiles(ship, [{ file: A, png: picture(2), sha256: sha(picture(1)) }], [A], new Set([A]));
    expect(r.written).toEqual({ [A]: { file: 'textures/a-layer-1 2.png', sha256: sha(picture(2)) } });
    expect(r.notes).toEqual([t.layerKept.changed(A, 'textures/a-layer-1 2.png')]);
    expect(read(A)).toEqual(picture(9));
  });

  it("a hash from a received companion never overwrites a file this window didn't load as a layer", async () => {
    const r = await writeLayerFiles(ship, [{ file: A, png: picture(2), sha256: sha(picture(1)) }], [A], new Set());
    expect(r.notes).toEqual([t.layerKept.notOurs(A, 'textures/a-layer-1 2.png')]);
    expect(read(A)).toEqual(picture(1));
  });

  it('a link, a reserved name, a path out of the folder, a 2049 px image and a name the design does not give a layer are refused', async () => {
    const wide = picture(2).slice();
    new DataView(wide.buffer).setUint32(20, 2049);
    for (const [file, png] of [['textures/con.png', picture(2)], ['textures/../a.png', picture(2)], ['../a.png', picture(2)], [B, wide], [B, new Uint8Array(30)]] as const) {
      const r = await writeLayerFiles(ship, [{ file, png, sha256: null }], [file], new Set([file]));
      expect([r.written, r.failed], file).toEqual([{}, [file]]);
      expect(r.notes[0]).toContain(file);
    }
    expect((await writeLayerFiles(ship, [{ file: B, png: picture(2), sha256: null }], [A], new Set())).failed).toEqual([B]);
    expect(readdirSync(join(dir, 'textures'))).toEqual(['a-layer-1.png']);
    expect(readdirSync(dir)).toEqual(['textures']);
    const out = join(base, 'out');
    mkdirSync(out);
    writeFileSync(join(out, 'a-layer-1.png'), picture(1));
    rmSync(join(dir, 'textures'), { recursive: true });
    symlinkSync(out, join(dir, 'textures'), 'junction');
    expect((await writeLayerFiles(ship, [{ file: A, png: picture(2), sha256: sha(picture(1)) }], [A], new Set([A]))).failed).toEqual([A]);
    expect(new Uint8Array(readFileSync(join(out, 'a-layer-1.png')))).toEqual(picture(1));
  });

  it('a folder that refuses the write leaves the layer unsaved and says so', async () => {
    rmSync(join(dir, 'textures'), { recursive: true });
    writeFileSync(at('textures'), 'a file where the folder should be');
    const r = await writeLayerFiles(ship, [{ file: A, png: picture(2), sha256: null }], [A], new Set());
    expect([r.written, r.failed]).toEqual([{}, [A]]);
    expect(r.notes[0]).toContain(A);
  });

  it('past the total of one save, the layers left are unsaved and named; taken back, the folder is as it was', async () => {
    const r = await writeLayerFiles(ship, [{ file: A, png: picture(2), sha256: sha(picture(1)) }, { file: B, png: picture(3), sha256: null }], [A, B], new Set([A]), { maxTotal: picture(2).length });
    expect(r.failed).toEqual([B]);
    await r.undo();
    expect(read(A)).toEqual(picture(1));
    expect(readdirSync(join(dir, 'textures'))).toEqual(['a-layer-1.png']);
  });
});

describe('what a save has to write', () => {
  it('in the same folder: those with a picture, and a layer whose file is gone is asked for', async () => {
    const r = await layersToWrite(dir, dir, true, [{ file: A, sha256: sha(picture(1)) }, { file: B, sha256: sha(picture(2)) }, { file: 'textures/c.png', sha256: 'a'.repeat(64), png: picture(3) }]);
    expect(r).toEqual({ writes: [{ file: 'textures/c.png', png: picture(3), sha256: 'a'.repeat(64) }], need: [B] });
  });

  it('in another folder: every layer, its file copied only while it holds what the design recorded, and no hash to replace a file by', async () => {
    const to = join(base, 'other');
    const ok = { file: A, sha256: sha(picture(1)) };
    expect(await layersToWrite(dir, to, false, [ok])).toEqual({ writes: [{ file: A, png: picture(1), sha256: null }], need: [] });
    for (const [from, l] of [[dir, { file: A, sha256: sha(picture(5)) }], [dir, { file: A, sha256: null }], [dir, { file: B, sha256: sha(picture(1)) }], [null, ok]] as const) {
      expect(await layersToWrite(from, to, false, [l])).toEqual({ writes: [], need: [l.file] });
    }
  });
});

describe('a replaced layer kept until the save is done', () => {
  it("another tab that stores a picture meanwhile doesn't take it for a file left behind, however old the layer was", async () => {
    const old = new Date(Date.now() - 24 * 3600 * 1000);
    utimesSync(at(A), old, old);
    const r = await writeLayerFiles(ship, [{ file: A, png: picture(2), sha256: sha(picture(1)) }], [A], new Set([A]));
    await placeTextureHandler({ designPath: ship, projectRoot: null }, 'new.png', picture(5), undefined);
    await r.undo();
    expect(read(A)).toEqual(picture(1));
    // One left by a Drydock that stopped long ago goes.
    const left = `textures/.a-layer-1.png.1-${old.getTime()}7.part`;
    writeFileSync(at(left), 'x');
    utimesSync(at(left), old, old);
    await placeTextureHandler({ designPath: ship, projectRoot: null }, 'newer.png', picture(6), undefined);
    expect(existsSync(at(left))).toBe(false);
  });
});

describe("what main takes from the page and the companion's text", () => {
  it('a malformed list is none, a bad entry is dropped, and a long list is taken whole', () => {
    const many = Array.from({ length: 12_000 }, (_, i) => `textures/a-layer-${i + 1}.png`);
    expect(layersListed(many.map((file) => ({ file, sha256: null }))).map((l) => l.file)).toEqual(many);
    expect(companionData({ text: '{}', overExisting: '{}', unreadable: false, layerNames: many })!.layerNames).toEqual(many);
    for (const v of [undefined, null, 'x', {}]) expect(layersListed(v)).toEqual([]);
    const good = { file: A, sha256: null, png: picture(1) };
    expect(layersListed([null, 5, {}, { file: '../a.png', sha256: null }, { file: 'textures/nul.png', sha256: null }, { file: A, sha256: 'nope' }, { file: A, sha256: null, png: 'x' }, good])).toEqual([good]);
  });

  it('names layers at any depth of the stacks and nowhere else, and only names a file may have', () => {
    const text = JSON.stringify({ surface: { textures: [{ source: { file: 'textures/source.png' } }], stacks: { s: { layers: [{ file: A, mask: { file: B } }, { deep: [{ file: 'textures/d.png' }] }, { file: '../x.png' }, { file: 'textures/con.png' }, { file: 7 }] } } } });
    expect(layerFilesOf(text)).toEqual([A, B, 'textures/d.png']);
    for (const bad of [null, 'not json', '[]', 'null', '{"surface":{"stacks":5}}']) expect(layerFilesOf(bad)).toEqual([]);
  });

  it("an imported picture never takes a layer's name, in any case, not even with the same bytes", async () => {
    const w = { designPath: ship, projectRoot: null };
    expect(await placeTextureHandler(w, 'a-layer-1.png', picture(1), undefined)).toMatchObject({ ok: true, file: A, created: [] });
    expect(await placeTextureHandler(w, 'a-layer-1.png', picture(1), undefined, ['textures/A-layer-1.PNG'])).toMatchObject({ ok: true, file: 'textures/a-layer-1 2.png' });
    expect(await placeTextureHandler(w, 'new.png', picture(1), undefined, ['textures/new.png', 5])).toMatchObject({ ok: true, file: 'textures/new 2.png' });
  });
});

// SPDX-License-Identifier: MIT
// The one place Drydock replaces a file in a textures folder (Surface C Task 5): what it may replace, what it never does,
// and putting it all back. A received design names the files and gives their hashes, so each condition is tried alone.
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { layerPng } from '@drydock-soh/core/api';
import { rootedFiles } from '../src/files';
import { layerProblem, storeLayers, type LayerWrite, type StoreLayersOptions } from '../src/layer-files';

/** Every temporary file written, by path. */
const writes = vi.hoisted(() => ({ list: [] as string[] }));
vi.mock('node:fs/promises', async (orig) => {
  const real = await orig<typeof import('node:fs/promises')>();
  const writeFile = (...a: Parameters<typeof real.writeFile>): Promise<void> => (writes.list.push(String(a[0])), real.writeFile(...a));
  return { ...real, default: real, writeFile };
});

const hash = (b: Uint8Array): string => createHash('sha256').update(b).digest('hex');
/** A 64 x 64 layer of one gray. */
const gray = (v: number): Uint8Array => layerPng({ w: 64, h: 64, tiles: [new Uint8Array(64 * 64 * 4).fill(v)] });
const FILE = 'textures/Hull-layer-1.png';
const [old, next] = [gray(10), gray(20)];

let base: string;
let dir: string;
const at = (f: string): string => join(dir, f);
const on = (f: string): string => hash(readFileSync(at(f)));
const ls = (): string[] => readdirSync(join(dir, 'textures')).sort();
const opts = (o: Partial<StoreLayersOptions> = {}): StoreLayersOptions => ({ ours: new Set([FILE.toLowerCase()]), own: [at('Ship.drydock.json')], ...o });
const layer = (o: Partial<LayerWrite> = {}): LayerWrite => ({ file: FILE, png: next, sha256: hash(old), ...o });

beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-layers-'));
  dir = join(base, 'ship');
  mkdirSync(join(dir, 'textures'), { recursive: true });
  writeFileSync(at(FILE), old);
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

/** The old file is as it was and the layer went to '<name> 2.png'. */
const keptBeside = async (l: LayerWrite, o: Partial<StoreLayersOptions>, kept: string): Promise<void> => {
  const before = on(FILE);
  const r = await storeLayers(dir, [l], opts(o));
  expect(r.layers).toEqual([{ file: FILE, to: 'textures/Hull-layer-1 2.png', sha256: hash(next), kept, ...(kept === 'refused' ? { reason: expect.any(String) } : {}) }]);
  expect(on(FILE)).toBe(before);
  expect(on('textures/Hull-layer-1 2.png')).toBe(hash(next));
};

describe('storing layers', () => {
  it('our file is replaced in place, and nothing else is left in the folder', async () => {
    const r = await storeLayers(dir, [layer()], opts());
    expect(r.layers).toEqual([{ file: FILE, to: FILE, sha256: hash(next) }]);
    await r.done();
    expect(on(FILE)).toBe(hash(next));
    expect(ls()).toEqual(['Hull-layer-1.png']);
  });

  it('a file edited elsewhere stays and the layer gets a new name', async () => {
    writeFileSync(at(FILE), gray(99));
    await keptBeside(layer(), {}, 'changed');
  });

  it("a hash from a received companion never overwrites a file this session didn't load as a layer", async () => {
    await keptBeside(layer(), { ours: new Set() }, 'notOurs');
  });

  it('a layer with no recorded hash never replaces a file, and no reason is given', async () => {
    const r = await storeLayers(dir, [layer({ sha256: null })], opts());
    expect(r.layers).toEqual([{ file: FILE, to: 'textures/Hull-layer-1 2.png', sha256: hash(next) }]);
    expect(on(FILE)).toBe(hash(old));
  });

  it("a file the design also names as another picture's isn't replaced", async () => {
    await keptBeside(layer(), { taken: new Set([FILE.toLowerCase()]) }, 'shared');
  });

  it("a file another design in the folder names isn't replaced; the design's own companions don't count", async () => {
    writeFileSync(at('Ship.drydock.json'), JSON.stringify({ file: FILE }));
    writeFileSync(at('Ship.recovery.drydock.json'), JSON.stringify({ file: FILE }));
    writeFileSync(at('Ship 2.drydock.json'), JSON.stringify({ surface: { stacks: { 'stack-1': { layers: [{ file: FILE.toUpperCase() }] } } } }));
    const own = [at('Ship.drydock.json'), at('Ship.recovery.drydock.json')];
    await keptBeside(layer(), { own }, 'shared');
    rmSync(at('Ship 2.drydock.json'));
    const r = await storeLayers(dir, [layer()], opts({ own }));
    expect(r.layers[0]).toMatchObject({ to: FILE });
  });

  it('a link is never written through, nor a textures folder that is one', async (ctx) => {
    const outside = join(base, 'outside.png');
    writeFileSync(outside, old);
    rmSync(at(FILE));
    let linked = true;
    try {
      symlinkSync(outside, at(FILE), 'file');
    } catch {
      linked = false; // Windows without Developer Mode refuses file links; the folder's junction below needs no rights
    }
    if (linked) {
      const r = await storeLayers(dir, [layer()], opts());
      expect(r.layers[0]).toMatchObject({ to: 'textures/Hull-layer-1 2.png', kept: 'link' });
      expect(hash(readFileSync(outside))).toBe(hash(old));
    }
    // A junction under the layer's own name, which needs no rights: left alone too.
    const under = join(base, 'under');
    mkdirSync(under);
    rmSync(at(FILE), { force: true });
    rmSync(at('textures/Hull-layer-1 2.png'), { force: true });
    symlinkSync(under, at(FILE), 'junction');
    expect((await storeLayers(dir, [layer()], opts())).layers[0]).toMatchObject({ to: 'textures/Hull-layer-1 2.png', kept: 'link' });
    expect(readdirSync(under)).toEqual([]);
    const elsewhere = join(base, 'elsewhere');
    mkdirSync(elsewhere);
    writeFileSync(join(elsewhere, 'Hull-layer-1.png'), old);
    rmSync(join(dir, 'textures'), { recursive: true, force: true });
    symlinkSync(elsewhere, join(dir, 'textures'), 'junction');
    const r = await storeLayers(dir, [layer()], opts());
    expect(r.layers).toEqual([{ file: FILE, failed: 'the textures folder is a link' }]);
    expect(readdirSync(elsewhere)).toEqual(['Hull-layer-1.png']);
    expect(hash(readFileSync(join(elsewhere, 'Hull-layer-1.png')))).toBe(hash(old));
    if (!linked) ctx.annotate('this system refuses file links, so only the folder case ran');
  });

  it('a reserved name, a path out of the folder, a 2049 px image and one that is no PNG are refused', async () => {
    for (const file of ['textures/con.png', 'textures/NUL.1.png', 'textures/../x.png', '../x.png', 'textures/sub/x.png', 'C:/x.png', 'textures/a:b.png', 'textures/.x.png', 'textures/x .png', 'textures/x.txt', 'references/x.png', 'textures\\x.png']) {
      const r = await storeLayers(dir, [layer({ file })], opts({ ours: new Set([file.toLowerCase()]) }));
      expect(r.layers, file).toEqual([{ file, failed: "its name isn't a plain PNG name in the textures folder" }]);
    }
    const wide = gray(1).slice();
    new DataView(wide.buffer).setUint32(16, 2049);
    for (const png of [wide, new Uint8Array(50), new Uint8Array(24 * 1024 * 1024 + 1)]) expect('failed' in (await storeLayers(dir, [layer({ png })], opts())).layers[0]!).toBe(true);
    expect(ls()).toEqual(['Hull-layer-1.png']);
    expect(on(FILE)).toBe(hash(old));
    expect(layerProblem(layer())).toBeNull();
  });

  it('past the most one save writes, the layers left are said and the rest are stored', async () => {
    const b = 'textures/Hull-layer-2.png';
    const r = await storeLayers(dir, [layer(), { file: b, png: gray(5), sha256: null }], opts({ maxTotal: next.length + 1 }));
    expect(r.layers[0]).toMatchObject({ to: FILE });
    expect(r.layers[1]).toMatchObject({ file: b, failed: expect.stringContaining('save again for the rest') });
    expect(existsSync(at(b))).toBe(false);
  });

  it('taken back, every file is as it was: replaced ones, and new ones gone', async () => {
    const b = 'textures/Hull-layer-2.png';
    const r = await storeLayers(dir, [layer(), { file: b, png: gray(5), sha256: null }], opts());
    expect(r.layers.every((l) => 'to' in l)).toBe(true);
    expect(await r.undo()).toEqual([]);
    expect(on(FILE)).toBe(hash(old));
    expect(ls()).toEqual(['Hull-layer-1.png']);
  });

  it('a file changed between the check and the rename stays, and so does one that will not be replaced', async () => {
    const racing = opts({
      replace: async (path, bytes, rename) => {
        writeFileSync(path, gray(77)); // another program saves just now
        writeFileSync(path + '.t', bytes);
        await rename(path + '.t', path).finally(() => rmSync(path + '.t', { force: true }));
      },
    });
    let r = await storeLayers(dir, [layer()], racing);
    expect(r.layers[0]).toMatchObject({ to: 'textures/Hull-layer-1 2.png', kept: 'changed' });
    expect(on(FILE)).toBe(hash(gray(77)));
    writeFileSync(at(FILE), old);
    rmSync(at('textures/Hull-layer-1 2.png'));
    r = await storeLayers(dir, [layer()], opts({ replace: () => Promise.reject(Object.assign(new Error('busy'), { code: 'EBUSY' })) }));
    expect(r.layers[0]).toMatchObject({ to: 'textures/Hull-layer-1 2.png', kept: 'refused', reason: 'EBUSY' });
    expect(on(FILE)).toBe(hash(old));
    expect(ls()).toEqual(['Hull-layer-1 2.png', 'Hull-layer-1.png']);
  });

  it('a new name passes over the names the design and its other layers have, and a missing file is made again under its own', async () => {
    const r = await storeLayers(dir, [layer({ sha256: null }), { file: 'textures/Hull-layer-1 2.png', png: gray(5), sha256: null }], opts({ taken: new Set(['textures/hull-layer-1 3.png']) }));
    expect(r.layers.map((l) => ('to' in l ? l.to : l.failed))).toEqual(['textures/Hull-layer-1 2.png', 'textures/Hull-layer-1 4.png']);
    rmSync(at(FILE));
    expect((await storeLayers(dir, [layer()], opts())).layers).toEqual([{ file: FILE, to: FILE, sha256: hash(next) }]);
  });

  it("a name that isn't one Drydock gives layers is never replaced, though the session loaded the file and the hash is right", async () => {
    const mine = 'textures/mine.png';
    writeFileSync(at(mine), old);
    const o = opts({ ours: new Set([mine]) });
    let r = await storeLayers(dir, [layer({ file: mine })], o);
    expect(r.layers).toEqual([{ file: mine, to: 'textures/mine-layer-1.png', sha256: hash(next), kept: 'notOurs' }]);
    expect(on(mine)).toBe(hash(old));
    // From then on the layer has a file of Drydock's form, which is replaced in place.
    r = await storeLayers(dir, [layer({ file: 'textures/mine-layer-1.png', png: gray(30), sha256: hash(next) })], opts({ ours: new Set(['textures/mine-layer-1.png']) }));
    expect(r.layers[0]).toMatchObject({ to: 'textures/mine-layer-1.png' });
    await r.done();
    expect(ls()).toEqual(['Hull-layer-1.png', 'mine-layer-1.png', 'mine.png']);
  });

  it('a numbered name is numbered on, and never grows', async () => {
    for (const n of [2, 3, 4]) {
      const r = await storeLayers(dir, [layer({ file: n === 2 ? FILE : `textures/Hull-layer-1 ${n - 1}.png` })], opts({ ours: new Set() }));
      expect(r.layers[0]).toMatchObject({ to: `textures/Hull-layer-1 ${n}.png`, kept: 'notOurs' });
    }
  });

  it('a taken name costs no write: every number but the last is passed over first', async () => {
    for (let n = 2; n < 999; n++) writeFileSync(at(`textures/Hull-layer-1 ${n}.png`), '');
    writes.list.length = 0;
    const r = await storeLayers(dir, [layer({ sha256: null })], opts());
    expect(r.layers[0]).toMatchObject({ to: 'textures/Hull-layer-1 999.png' });
    expect(writes.list).toHaveLength(1);
  });

  it("another design's companion counts however it spells the name, and as a picture's source too; its other text doesn't", async () => {
    const other = (text: string): void => writeFileSync(at('Other.drydock.json'), text);
    for (const text of [
      JSON.stringify({ surface: { stacks: { s: { layers: [{ file: FILE }] } } } }).replace('Hull', '\\u0048ull'),
      JSON.stringify({ surface: { textures: [{ source: { file: FILE } }] } }),
      JSON.stringify({ surface: { unsavedLayers: { [FILE]: {} } } }),
      `{"surface": {"stacks": "cut off here, ${FILE}`,
      `{"surface": {"file": "textures\\u002fx`,
    ]) {
      other(text);
      await keptBeside(layer(), {}, 'shared');
      rmSync(at('textures/Hull-layer-1 2.png'));
    }
    other(JSON.stringify({ description: FILE, surface: { stacks: { s: { layers: [{ name: FILE, file: 'textures/x.png' }] } } } }));
    expect((await storeLayers(dir, [layer()], opts())).layers[0]).toMatchObject({ to: FILE });
  });

  it('companions are read one at a time up to a total; past it each counts as naming the file, as does one that is a link', async () => {
    const size = 100_000;
    for (let i = 0; i < 4; i++) writeFileSync(at(`O${i}.drydock.json`), '{}'.padEnd(size));
    expect((await storeLayers(dir, [layer()], opts({ maxCompanions: size * 4 }))).layers[0]).toMatchObject({ to: FILE });
    writeFileSync(at(FILE), old);
    await keptBeside(layer(), { maxCompanions: size * 4 - 1 }, 'shared');
    for (let i = 0; i < 4; i++) rmSync(at(`O${i}.drydock.json`));
    rmSync(at('textures/Hull-layer-1 2.png'));
    mkdirSync(join(base, 'away'));
    symlinkSync(join(base, 'away'), at('Linked.drydock.json'), 'junction');
    await keptBeside(layer(), {}, 'shared');
  });

  it('a companion is parsed only when its text holds a wanted name or an escape, and a large one that does counts as naming it', async () => {
    const other = (text: string): void => writeFileSync(at('Other.drydock.json'), text);
    const parse = vi.spyOn(JSON, 'parse');
    const parsed = (): number => parse.mock.calls.filter(([x]) => String(x).length > 10).length;
    try {
      const big = '{},'.repeat(3 * 1024 * 1024); // 9 MB, slow to parse
      other(`{"surface":[${big}0]}`);
      expect((await storeLayers(dir, [layer()], opts())).layers[0]).toMatchObject({ to: FILE });
      writeFileSync(at(FILE), old);
      other('{"surface":{"textures":[]},"note":"C:/plates"}');
      expect((await storeLayers(dir, [layer()], opts())).layers[0]).toMatchObject({ to: FILE });
      expect(parsed()).toBe(0);
      writeFileSync(at(FILE), old);
      // The name across two of the pieces the text is read in, and an escape that may spell one.
      const at1 = 1024 * 1024 - 10;
      for (const text of [`{"surface":["${'x'.repeat(at1 - 13)}","${FILE.toUpperCase()}",${big}0]}`, `{"surface":[${big}"textures\\/Hull-layer-1.png"]}`, `{"surface":[${big}"\\u0048"]}`]) {
        other(text);
        await keptBeside(layer(), {}, 'shared');
        rmSync(at('textures/Hull-layer-1 2.png'));
      }
      expect(parsed()).toBe(0);
      // A small one with the name spelled with an escaped slash is parsed, and found.
      other('{"surface":{"file":"textures\\/Hull-layer-1.png"}}');
      await keptBeside(layer(), {}, 'shared');
      expect(parsed()).toBe(1);
    } finally {
      parse.mockRestore();
    }
  });

  it('past its time the look through the other companions stops, and each left counts as naming the file', async () => {
    writeFileSync(at('Other.drydock.json'), '{}');
    expect((await storeLayers(dir, [layer()], opts())).layers[0]).toMatchObject({ to: FILE });
    writeFileSync(at(FILE), old);
    await keptBeside(layer(), { checkMs: 0 }, 'shared');
  });

  it('a file this session made is replaced though another companion may name anything, and not when one does name it', async () => {
    writeFileSync(at('Odd.drydock.json'), '{"name":"\\u00e9", broken');
    const made = new Set([FILE.toLowerCase()]);
    for (const o of [{ made }, { made, checkMs: 0 }]) {
      expect((await storeLayers(dir, [layer()], opts(o))).layers[0]).toMatchObject({ to: FILE });
      writeFileSync(at(FILE), old);
    }
    writeFileSync(at('Two.drydock.json'), JSON.stringify({ surface: { file: FILE } }));
    await keptBeside(layer(), { made }, 'shared');
    rmSync(at('Two.drydock.json'));
    writeFileSync(at('Odd.drydock.json'), `{"name":"\\u00e9", broken ${FILE}`);
    rmSync(at('textures/Hull-layer-1 2.png'));
    await keptBeside(layer(), { made }, 'shared');
    // Which files a save made: the new ones, not those replaced.
    rmSync(at('Odd.drydock.json'));
    const r = await storeLayers(dir, [layer(), { file: 'textures/Hull-layer-7.png', png: gray(5), sha256: null }], opts());
    expect(r.created).toEqual(['textures/Hull-layer-7.png']);
  });

  it('only a name exactly as Drydock writes it is replaced', async () => {
    const tried = async (stem: string): Promise<boolean> => {
      const file = `textures/${stem}.png`;
      writeFileSync(at(file), old);
      const r = await storeLayers(dir, [layer({ file })], opts({ ours: new Set([file.toLowerCase()]) }));
      return (r.layers[0] as { to: string }).to === file;
    };
    for (const s of ['mine-layer-1', 'mine-layer-10', 'mine-LAYER-layer-3', 'mine-layer-3 2', 'mine-layer-3 12', '_con-layer-1', `${'\u{1f600}'.repeat(40)}-layer-1`]) expect(await tried(s), s).toBe(true);
    for (const s of ['mine', 'mine-layer-01', 'mine-LAYER-3', 'mine-layer-0', 'mine-layer-3 1', 'mine-layer-3 02', 'mine-layer-3  2', 'mine-layer-3 1000', 'mine-layer-1a', 'mine-layer-\u0661', '-layer-1', `${'m'.repeat(90)}-layer-1`]) expect(await tried(s), s).toBe(false);
  });

  it('a name the folder holds under other letters is not the file it looks like (a short 8.3 name, say)', async () => {
    // The system finds the file by this name and the folder's own list doesn't have it, as with PLATE-~1.PNG.
    const real = FILE;
    const alias = 'textures/Hull\u03c2-layer-1.png', listed = 'textures/Hull\u03c3-layer-1.png';
    writeFileSync(at(listed), old);
    const found = existsSync(at(alias));
    const r = await storeLayers(dir, [layer({ file: alias })], opts({ ours: new Set([alias.toLowerCase()]) }));
    if (found) expect(r.layers[0]).toMatchObject({ to: 'textures/Hull\u03c2-layer-1 2.png', kept: 'notOurs' });
    expect(on(listed)).toBe(hash(old));
    expect(on(real)).toBe(hash(old));
  });

  it('FileAccess writes layers only where it may write', async () => {
    const files = rootedFiles(dir);
    expect((await files.storeLayers(dir, [layer()], opts())).layers[0]).toMatchObject({ to: FILE });
    const out = join(base, 'out');
    mkdirSync(join(out, 'textures'), { recursive: true });
    const r = await files.storeLayers(out, [layer()], opts());
    expect(r.layers[0]).toMatchObject({ failed: expect.stringContaining('outside the project folder') });
    expect(readdirSync(join(out, 'textures'))).toEqual([]);
    await files.write(at('Ship.SoH'), old, { whole: true });
    await files.write(at('Ship.SoH'), next, { whole: true });
    expect(on('Ship.SoH')).toBe(hash(next));
    expect(readdirSync(dir).sort()).toEqual(['Ship.SoH', 'textures']);
  });
});

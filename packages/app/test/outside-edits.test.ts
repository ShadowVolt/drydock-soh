// SPDX-License-Identifier: MIT
// Texture files other programs save while a design is open (Surface C Task 18A), from the files on disk through main's
// watch and the page's session to the document worker and back: each way programs write a file, what loads and what is
// asked, and that nothing of the user's is replaced without a yes. The "other program" is this test, writing real files in
// a temporary folder under the system's own folder watch, unless a case says it is heard by hand.
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { open, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { outsideWords } from '../src/renderer/outside-edits';
import { OutsideFiles } from '../src/main/outside-files';
import { rgbaPng } from '../src/main/texture-files';
import { TEXT } from '../src/shared/text';
import { settle } from './helpers/loop-host';
import { entryOf, layersOf, paint, paintedOf, picture, pixelsOf, plated, rgba, sheetOf, startLayers } from './helpers/paint';
import { realMain, type RealMain, type Tab } from './helpers/real-main';
import { putInside, textInside } from './helpers/inside';

// The files main opens are counted, and those open at once; its renames can be slow.
const reads = vi.hoisted(() => ({ now: 0, most: 0, all: 0, renameWait: 0 }));
vi.mock('node:fs/promises', async (orig) => {
  const real = await orig<typeof import('node:fs/promises')>();
  const counted = async (...a: Parameters<typeof real.open>): ReturnType<typeof real.open> => {
    const h = await real.open(...a);
    if (a[1] !== 'r') return h;
    reads.all++;
    reads.most = Math.max(reads.most, ++reads.now);
    const close = h.close.bind(h);
    h.close = () => (reads.now--, close());
    return h;
  };
  // A save held up right after a rename, as a slow drive does.
  const slow = async (...a: Parameters<typeof real.rename>): Promise<void> => {
    await real.rename(...a);
    if (reads.renameWait) await new Promise((r) => setTimeout(r, reads.renameWait));
  };
  return { ...real, default: real, open: counted, rename: slow };
});

const t = TEXT.surface.paint.outside;
const [A, B] = ['textures/Plate-layer-1.png', 'textures/Plate-layer-2.png'];
const B2 = 'textures/Plate-layer-2 2.png';
/** What is said of an opaque picture loaded into the clear paint layer. */
const LOADED = `Loaded ${B} into Paint of Plate. Paint has no transparency now, so it covers the layers under it.`;
/** The painted layer and its texture, as the questions name them. */
const painting = (): string => t.layer(layersOf(tab.s.host)[1]!.name, 'Plate');
const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));
/** Waits for `ok`, failing with what `say` gives when it never comes. */
const until = async (ok: () => boolean, say: () => unknown = () => ok.toString()): Promise<void> => {
  for (let i = 0; i < 600; i++) {
    if (ok()) return settle();
    await sleep(20);
  }
  throw new Error(`never: ${JSON.stringify(say())}`);
};

let base: string;
let dir: string;
let main: RealMain;
let tab: Tab;
const open1: { m: RealMain; t: Tab }[] = [];
const at = (f: string): string => join(dir, f);
const ship = (): string => at('Ship.SoH');
const read = (f: string): Uint8Array => new Uint8Array(readFileSync(at(f)));
const steps = (x = tab): number => (x.doc.server.raw as unknown as { host: { document: { historyStates(): { states: unknown[] } } } }).host.document.historyStates().states.length - 1;
const files = (): string[] => readdirSync(at('textures')).filter((f) => !f.startsWith('.')).sort();

/** A painted design, saved, opened by a Drydock started anew: its layers are the files on record. */
const start = async (o: Parameters<typeof realMain>[2] = { realWatch: true }, file = ship()): Promise<void> => {
  main = realMain(dir, join(base, 'settings'), o);
  tab = await main.tab(file);
  open1.push({ m: main, t: tab });
  await settle();
  expect(tab.said).toEqual([]);
};
const painted = async (w = 64, h = w): Promise<void> => {
  const p = plated(w, h);
  mkdirSync(at('textures'), { recursive: true });
  writeFileSync(ship(), p.bytes);
  writeFileSync(at('Ship.drydock.json'), p.text);
  writeFileSync(at('textures/plate.png'), p.source);
  const m = realMain(dir, join(base, 'settings-first'));
  const x = await m.tab(ship());
  await startLayers(x.s.host);
  expect(await x.s.save()).toBe(true);
  m.h.removeTab(x.id);
};
/** The system's watch reports what happened just before it began as well: a moment for it to start. */
const ready = (): Promise<void> => sleep(400);

beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-outside-'));
  dir = join(base, 'project');
  mkdirSync(dir, { recursive: true });
});
afterEach(async () => {
  reads.renameWait = 0;
  for (const { m, t: x } of open1.splice(0)) m.h.removeTab(x.id);
  await sleep(20);
  rmSync(base, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
});

/** The ways programs save over a file. */
const WAYS: Record<string, (path: string, png: Uint8Array) => Promise<void>> = {
  'written over in place': async (path, png) => writeFileSync(path, png),
  'through a temporary file and a rename': async (path, png) => {
    writeFileSync(`${path}~`, png);
    renameSync(`${path}~`, path);
  },
  'the old file moved aside, the new one moved in, the old one deleted': async (path, png) => {
    writeFileSync(`${path}.tmp`, png);
    renameSync(path, `${path}.bak`);
    await sleep(60);
    renameSync(`${path}.tmp`, path);
    rmSync(`${path}.bak`);
  },
  'in three goes': async (path, png) => {
    const h = await open(path, 'w');
    for (const k of [0, 1, 2]) {
      await h.write(png.subarray(Math.floor((png.length * k) / 3), Math.floor((png.length * (k + 1)) / 3)));
      await sleep(600);
    }
    await h.close();
  },
  'deleted, then written again': async (path, png) => {
    rmSync(path);
    await sleep(500);
    writeFileSync(path, png);
  },
  'under the same name in another case': async (path, png) => {
    if (process.platform === 'linux') return writeFileSync(path, png);
    rmSync(path);
    writeFileSync(path.replace('Plate-layer', 'PLATE-LAYER'), png);
  },
};

describe('a layer file saved by another program', () => {
  it.each(Object.keys(WAYS))('%s: loads once, as one step, and undo brings the old pixels back', async (way) => {
    await painted();
    await start();
    await ready();
    const before = [pixelsOf(tab.s.host), sheetOf(tab.s.host)];
    let asked = 0;
    tab.s.onOutsideEdits(() => asked++);
    await WAYS[way]!(at(B), picture(5));
    await until(() => tab.said.length > 0);
    await sleep(700);
    expect(tab.said).toEqual([LOADED]);
    expect(pixelsOf(tab.s.host)).toEqual(picture(5));
    expect(sheetOf(tab.s.host)).not.toEqual(before[1]);
    expect(asked).toBe(0); // never mistaken for gone or broken on the way
    expect([steps(), tab.s.host.undoLabel, tab.s.dirty, tab.s.outsideEdits()]).toEqual([1, t.step('Plate-layer-2.png'), true, []]);
    await tab.s.host.undo();
    expect([pixelsOf(tab.s.host), sheetOf(tab.s.host)]).toEqual(before);
    // The file holds something else than this state: it isn't what is on disk.
    expect(tab.s.dirty).toBe(true);
  });

  it('a file another program holds for a moment loads once it lets go', async ({ skip }) => {
    if (process.platform !== 'win32') skip();
    await painted();
    await start();
    await ready();
    writeFileSync(join(base, 'new.png'), picture(6));
    const script = `$b=[IO.File]::ReadAllBytes('${join(base, 'new.png')}');$f=[IO.File]::Open('${at(B)}','Create','ReadWrite','None');$f.Write($b,0,$b.Length);$f.Flush();Start-Sleep -Milliseconds 1200;$f.Close()`;
    await new Promise<void>((done, fail) => spawn('powershell.exe', ['-NoProfile', '-Command', script], { stdio: 'ignore' }).on('error', fail).on('exit', () => done()));
    await until(() => tab.said.length > 0);
    expect(pixelsOf(tab.s.host)).toEqual(picture(6));
    expect(tab.said).toHaveLength(1);
  });

  it('a program that saves many times a second is read one file at a time, and ends at its last picture as one step', async () => {
    await painted();
    await start();
    await ready();
    Object.assign(reads, { most: 0, all: 0 });
    for (let i = 0; i < 60; i++) {
      writeFileSync(at(B), picture(20 + i));
      await sleep(25);
    }
    await until(() => Buffer.from(pixelsOf(tab.s.host)!).equals(picture(79)));
    expect(reads.most).toBe(1);
    expect(reads.all).toBeLessThan(40);
    expect(steps()).toBe(1);
  });

  it('both layers saved at once both come in', async () => {
    await painted();
    await start();
    await ready();
    writeFileSync(at(A), picture(8));
    writeFileSync(at(B), rgba(64, 64, new Uint8Array(64 * 64 * 4).map((_, i) => (i % 4 === 3 ? 90 : 40))));
    await until(() => tab.said.length === 2, () => tab.said);
    expect(pixelsOf(tab.s.host, 0)).toEqual(picture(8));
    expect(steps()).toBe(2);
  });

  it('asks when the layer was painted on here too; Use the file loads it as one step, and undo brings the paint back', async () => {
    await painted();
    await start();
    await ready();
    await paint(tab.s.host, picture(2));
    let told = 0;
    tab.s.onOutsideEdits(() => told++);
    writeFileSync(at(B), picture(5));
    await until(() => tab.s.outsideEdits().length > 0);
    expect(tab.s.outsideEdits()).toEqual([{ texture: paintedOf(tab.s.host).id, layer: layersOf(tab.s.host)[1]!.id, file: B, why: 'conflict' }]);
    expect(told).toBe(1);
    expect(pixelsOf(tab.s.host)).toEqual(picture(2));
    expect(outsideWords(tab.s.outsideEdits()[0]!, tab.s.host.companion)).toEqual({ text: t.conflict(B, painting()), answers: [{ id: 'use', label: t.use }, { id: 'keep', label: t.keep }] });
    // The state saved before is no longer what the files hold either.
    expect(await tab.s.answerOutsideEdit(tab.s.outsideEdits()[0]!, 'use')).toBeNull();
    expect(pixelsOf(tab.s.host)).toEqual(picture(5));
    expect([tab.s.outsideEdits(), steps()]).toEqual([[], 2]);
    await tab.s.host.undo();
    expect(pixelsOf(tab.s.host)).toEqual(picture(2));
  });

  it('Keep mine: the next save writes the layer to a new file, says so, and leaves the other program’s file', async () => {
    await painted();
    await start();
    await ready();
    await paint(tab.s.host, picture(2));
    writeFileSync(at(B), picture(5));
    await until(() => tab.s.outsideEdits().length > 0);
    const e = tab.s.outsideEdits()[0]!;
    expect(await tab.s.answerOutsideEdit(e, 'keep')).toBeNull();
    expect(await tab.s.answerOutsideEdit(e, 'use')).toBe(t.settled);
    expect(await tab.s.save()).toBe(true);
    const to = 'textures/Plate-layer-2 2.png';
    expect(tab.said).toEqual([TEXT.surface.paint.layerKept.outside(B, to)]);
    expect([read(B), read(to)]).toEqual([picture(5), picture(2)]);
    await sleep(900);
    expect([tab.s.outsideEdits(), tab.s.dirty]).toEqual([[], false]);
    // Saved there once more by the other program: the layer is in its own file now, so it is asked about.
    writeFileSync(at(B), picture(7));
    await until(() => tab.s.outsideEdits().length > 0);
    expect(tab.s.outsideEdits()[0]).toMatchObject({ file: B, why: 'conflict', because: 'moved' });
    expect(outsideWords(tab.s.outsideEdits()[0]!, tab.s.host.companion).text).toBe(t.moved(B, painting(), to));
    expect(await tab.s.answerOutsideEdit(tab.s.outsideEdits()[0]!, 'use')).toBeNull();
    expect(layersOf(tab.s.host)[1]!.file).toBe(B);
    expect(await tab.s.save()).toBe(true);
    expect([read(B), read(to)]).toEqual([picture(7), picture(2)]);
  });

  it('after a touch-up in Drydock, Use the file puts the layer back in that file: later saves load by themselves, also after a reopen', async () => {
    await painted();
    await start();
    await ready();
    writeFileSync(at(B), picture(5));
    await until(() => tab.said.length > 0);
    await paint(tab.s.host, picture(2));
    expect(await tab.s.save()).toBe(true);
    expect(layersOf(tab.s.host)[1]!.file).toBe(B2);
    writeFileSync(at(B), picture(6));
    await until(() => tab.s.outsideEdits().length > 0);
    expect(tab.s.outsideEdits()[0]).toMatchObject({ file: B, because: 'moved' });
    expect(await tab.s.answerOutsideEdit(tab.s.outsideEdits()[0]!, 'use')).toBeNull();
    await tab.s.host.undo();
    expect([layersOf(tab.s.host)[1]!.file, pixelsOf(tab.s.host)]).toEqual([B2, picture(2)]);
    await tab.s.host.redo();
    writeFileSync(at(B), picture(7));
    await until(() => Buffer.from(pixelsOf(tab.s.host)!).equals(picture(7)), () => tab.s.outsideEdits());
    expect(tab.s.outsideEdits()).toEqual([]);
    expect(await tab.s.save()).toBe(true);
    expect([read(B), read(B2), tab.s.dirty]).toEqual([picture(7), picture(2), false]);
    await start();
    await ready();
    writeFileSync(at(B), picture(8));
    await until(() => tab.said.length > 0, () => tab.s.outsideEdits());
    expect([pixelsOf(tab.s.host), tab.s.outsideEdits()]).toEqual([picture(8), []]);
  });

  it('a layer added, saved and undone away while another program saves its file does not count as saved when it comes back', async () => {
    await painted();
    await start();
    await ready();
    await tab.s.host.edit('Add', [api.addLayer(paintedOf(tab.s.host).id, { kind: 'image', png: picture(3) } as never)]);
    expect(await tab.s.save()).toBe(true);
    const file = layersOf(tab.s.host)[2]!.file!;
    await tab.s.host.undo();
    await sleep(300);
    writeFileSync(at(file), picture(9));
    await sleep(900);
    expect([tab.said.splice(0), tab.s.outsideEdits()]).toEqual([[], []]);
    await tab.s.host.redo();
    await until(() => tab.said.length > 0, () => [tab.s.dirty, tab.s.outsideEdits()]);
    expect([pixelsOf(tab.s.host, 2), tab.s.dirty]).toEqual([picture(9), true]);
  });

  it('after undoing a load it says that, and that using the file drops the steps still to redo; redone, the file loads by itself', async () => {
    await painted();
    await start();
    await ready();
    writeFileSync(at(B), picture(5));
    await until(() => tab.said.length > 0);
    await tab.s.host.undo();
    writeFileSync(at(B), picture(6));
    await until(() => tab.s.outsideEdits().length > 0);
    const words = (): string => outsideWords(tab.s.outsideEdits()[0]!, tab.s.host.companion).text;
    expect(tab.s.outsideEdits()[0]).toMatchObject({ why: 'conflict', because: 'undone', dropsRedo: true });
    expect(words()).toBe(t.undone(B, painting()) + t.dropsRedo);
    // The version turned down by Keep mine was never loaded, so what is said next speaks of an earlier one.
    expect(await tab.s.answerOutsideEdit(tab.s.outsideEdits()[0]!, 'keep')).toBeNull();
    writeFileSync(at(B), picture(8));
    await until(() => tab.s.outsideEdits().length > 0);
    expect(words()).toContain(t.undone(B, painting()));
    writeFileSync(at(B), picture(6));
    await until(() => tab.s.outsideEdits().length === 0 || read(B).length > 0);
    await sleep(600);
    await tab.s.host.redo();
    await until(() => tab.s.outsideEdits().length === 0, () => tab.s.outsideEdits());
    expect(pixelsOf(tab.s.host)).toEqual(picture(6));
    // Any question says so while there are steps to redo, and stops saying it once there are none.
    await paint(tab.s.host, picture(2));
    writeFileSync(at(B), picture(7));
    await until(() => tab.s.outsideEdits().length > 0);
    expect(words()).toBe(t.conflict(B, painting()));
    const id = paintedOf(tab.s.host).id, l = layersOf(tab.s.host)[0]!.id;
    await tab.s.host.edit('Fade', [api.setLayer(id, l, { opacity: 0.5 })]);
    await tab.s.host.undo();
    expect(words()).toBe(t.conflict(B, painting()) + t.dropsRedo);
    await tab.s.host.redo();
    expect(words()).toBe(t.conflict(B, painting()));
  });

  it('a layer file changed while the design was closed, and once more since: it loads, as nothing was changed in Drydock', async () => {
    await painted();
    writeFileSync(at(B), picture(5));
    main = realMain(dir, join(base, 'settings'), {});
    tab = await main.tab(ship());
    open1.push({ m: main, t: tab });
    await sleep(200);
    expect(pixelsOf(tab.s.host)).toEqual(picture(5));
    tab.said.length = 0;
    writeFileSync(at(B), picture(6));
    main.heard();
    await until(() => tab.said.length > 0 || tab.s.outsideEdits().length > 0);
    expect([tab.s.outsideEdits(), pixelsOf(tab.s.host), steps()]).toEqual([[], picture(6), 1]);
    await tab.s.host.undo();
    expect(pixelsOf(tab.s.host)).toEqual(picture(5));
    writeFileSync(at(B), picture(7));
    main.heard();
    await until(() => tab.s.outsideEdits().length > 0);
    expect(tab.s.outsideEdits()[0]).toMatchObject({ why: 'conflict', because: 'undone' });
    // The other program's file stays as it left it.
    expect(await tab.s.save()).toBe(true);
    expect([read(B), read(B2)]).toEqual([picture(7), picture(5)]);
  });

  it('a question follows the paint it was asked about: undone, redone, and dropped by another step', async () => {
    await painted();
    await start({});
    const why = (): unknown[] => tab.s.outsideEdits().map((e) => e.because ?? (e.mine ? `${e.why} mine` : e.why));
    await paint(tab.s.host, picture(2));
    await paint(tab.s.host, picture(3));
    writeFileSync(at(B), picture(5));
    main.heard();
    await until(() => why().length > 0);
    // Two steps of one name: the first undo leaves paint, the second none.
    await tab.s.host.undo();
    await sleep(150);
    expect(why()).toEqual(['conflict']);
    await tab.s.host.undo();
    await until(() => why()[0] === 'redo', why);
    expect(outsideWords(tab.s.outsideEdits()[0]!, tab.s.host.companion).text).toBe(t.redo(B, painting()));
    await tab.s.host.redo();
    await until(() => why()[0] === 'conflict', why);
    await tab.s.host.undo();
    await until(() => why()[0] === 'redo', why);
    // Another step drops the paint: nothing is in the way any more.
    await tab.s.host.edit('Fade', [api.setLayer(paintedOf(tab.s.host).id, layersOf(tab.s.host)[1]!.id, { opacity: 0.5 })]);
    await until(() => !why().length, why);
    expect(pixelsOf(tab.s.host)).toEqual(picture(5));
    // A size question says whether the layer changed here, as that stands.
    writeFileSync(at(B), picture(6, 20, 20));
    main.heard();
    await until(() => why()[0] === 'size', why);
    await paint(tab.s.host, picture(4));
    await until(() => why()[0] === 'size mine', why);
    await tab.s.host.undo();
    await until(() => why()[0] === 'size', why);
  });

  it('a stroke after the question reads the file no more', async () => {
    await painted();
    await start({});
    await paint(tab.s.host, picture(2));
    writeFileSync(at(B), picture(5));
    main.heard();
    await until(() => tab.s.outsideEdits().length > 0);
    const read0 = reads.all;
    for (const n of [3, 4, 5]) await paint(tab.s.host, picture(n));
    await sleep(200);
    expect([reads.all - read0, tab.s.outsideEdits().map((e) => e.why)]).toEqual([0, ['conflict']]);
  });

  it('Try again asks what any file asks: paint and steps to redo are never dropped by it', async () => {
    await painted();
    await start();
    await ready();
    await paint(tab.s.host, picture(2));
    writeFileSync(at(B), 'no picture');
    await until(() => tab.s.outsideEdits()[0]?.why === 'unreadable');
    const e = tab.s.outsideEdits()[0]!;
    tab.bridge.quiet = true; // the news of the next save is late
    writeFileSync(at(B), picture(6));
    expect(await tab.s.answerOutsideEdit(e, 'use')).toBe(t.conflict(B, painting()));
    expect(pixelsOf(tab.s.host)).toEqual(picture(2));
  });

  it('nothing waits for the answer: work and saves go on, and the file can still be used after', async () => {
    await painted();
    await start();
    await ready();
    await paint(tab.s.host, picture(2));
    writeFileSync(at(B), picture(5));
    await until(() => tab.s.outsideEdits().length > 0);
    await paint(tab.s.host, picture(3));
    expect(await tab.s.save()).toBe(true);
    expect([read(B), read('textures/Plate-layer-2 2.png'), tab.s.dirty]).toEqual([picture(5), picture(3), false]);
    expect(tab.s.outsideEdits()).toEqual([expect.objectContaining({ file: B, why: 'conflict', because: 'moved' })]);
    expect(await tab.s.answerOutsideEdit(tab.s.outsideEdits()[0]!, 'use')).toBeNull();
    expect(pixelsOf(tab.s.host)).toEqual(picture(5));
    await tab.s.save();
    expect(files()).toEqual(['Plate-layer-1.png', 'Plate-layer-2 2.png', 'Plate-layer-2.png', 'plate.png']);
  });

  it('a file taken in is not Drydock’s to replace: painted on and saved, the layer goes to a new file once', async () => {
    await painted();
    await start();
    await ready();
    writeFileSync(at(B), picture(5));
    await until(() => tab.said.length > 0);
    tab.said.length = 0;
    expect(await tab.s.save()).toBe(true);
    expect(read(B)).toEqual(picture(5));
    expect(files()).toHaveLength(3);
    await paint(tab.s.host, picture(2));
    expect(await tab.s.save()).toBe(true);
    expect(tab.said).toEqual([TEXT.surface.paint.layerKept.outside(B, 'textures/Plate-layer-2 2.png')]);
    expect(read(B)).toEqual(picture(5));
    tab.said.length = 0;
    await paint(tab.s.host, picture(3));
    expect(await tab.s.save()).toBe(true);
    expect([tab.said, files().length]).toEqual([[], 4]);
  });

  it('undone and then saved, the file stays as the other program left it and the layer gets another', async () => {
    await painted();
    await start();
    await ready();
    const mine = pixelsOf(tab.s.host);
    writeFileSync(at(B), picture(5));
    await until(() => tab.said.length > 0);
    await tab.s.host.undo();
    expect(await tab.s.save()).toBe(true);
    expect(read(B)).toEqual(picture(5));
    expect(read('textures/Plate-layer-2 2.png')).toEqual(mine);
    await sleep(700);
    expect(tab.s.outsideEdits()).toEqual([]);
  });

  it('waits with its step while there are others to redo, and loads by itself once there are none', async () => {
    await painted();
    await start();
    await ready();
    const id = paintedOf(tab.s.host).id, l = layersOf(tab.s.host)[0]!.id;
    await tab.s.host.edit('Fade', [api.setLayer(id, l, { opacity: 0.5 })]);
    await tab.s.host.undo();
    writeFileSync(at(B), picture(5));
    await until(() => tab.s.outsideEdits().length > 0);
    expect(tab.s.outsideEdits()[0]).toMatchObject({ why: 'conflict', because: 'redo' });
    expect(tab.s.host.redoLabel).toBe('Fade');
    await tab.s.host.redo();
    await until(() => tab.s.outsideEdits().length === 0);
    expect(pixelsOf(tab.s.host)).toEqual(picture(5));
    expect(steps()).toBe(2);
  });

  it('another size asks, and the stack keeps its size; resampled, the layer gets a file of its own', async () => {
    await painted(96, 64);
    await start();
    await ready();
    writeFileSync(at(B), picture(5, 30, 70));
    await until(() => tab.s.outsideEdits().length > 0);
    const e = tab.s.outsideEdits()[0]!;
    expect(e).toMatchObject({ why: 'size', size: [30, 70] });
    expect(outsideWords(e, tab.s.host.companion).text).toBe(t.size(B, t.px(30, 70), painting(), t.px(96, 64), false, true));
    // Neither side is lost by a close now: the design counts as unsaved, as its layer is in no file.
    expect([steps(), tab.s.dirty]).toEqual([0, true]);
    expect(await tab.s.answerOutsideEdit(e, 'use')).toBe(outsideWords(e, tab.s.host.companion).text);
    expect(await tab.s.answerOutsideEdit(e, 'resample')).toBeNull();
    expect(entryOf(tab.s.host).pixels![B]).toMatchObject({ w: 96, h: 64 });
    expect(await tab.s.save()).toBe(true);
    expect([read(B), existsSync(at(B2))]).toEqual([picture(5, 30, 70), true]);
    // The layer is in a file of its own now: nothing is said of a new one, as the next save writes none.
    writeFileSync(at(B), picture(6, 30, 70));
    await until(() => tab.s.outsideEdits().length > 0);
    expect(outsideWords(tab.s.outsideEdits()[0]!, tab.s.host.companion).text).toBe(t.size(B, t.px(30, 70), painting(), t.px(96, 64), false, false));
    expect(await tab.s.answerOutsideEdit(tab.s.outsideEdits()[0]!, 'resample')).toBeNull();
    expect(await tab.s.save()).toBe(true);
    expect(files()).toEqual(['Plate-layer-1.png', 'Plate-layer-2 2.png', 'Plate-layer-2.png', 'plate.png']);
  });

  it('a half-written, a truncated, a linked and a 2,049 px file load nothing and say so; a later good one loads', async () => {
    await painted();
    await start();
    await ready();
    const mine = pixelsOf(tab.s.host), good = picture(5);
    const what = painting();
    const says = async (reason: string): Promise<void> => {
      await until(() => tab.s.outsideEdits()[0]?.reason === reason, () => tab.s.outsideEdits());
      expect(outsideWords(tab.s.outsideEdits()[0]!, tab.s.host.companion).text).toBe(t.unreadable(B, reason, what));
    };
    writeFileSync(at(B), good.slice(0, good.length >> 1));
    await says(t.why.notWhole);
    expect(await tab.s.answerOutsideEdit(tab.s.outsideEdits()[0]!, 'keep')).toBeNull();
    writeFileSync(at(B), new TextEncoder().encode('not a picture'));
    await says(t.why.notWhole);
    writeFileSync(at(B), rgbaPng(2049, 2, new Uint8Array(2049 * 2 * 4).fill(255)));
    await until(() => tab.s.outsideEdits()[0]?.why === 'size');
    expect(tab.s.outsideEdits()[0]!.size).toEqual([2049, 2]);
    let linked = true;
    rmSync(at(B));
    writeFileSync(join(base, 'else.png'), picture(9));
    try {
      symlinkSync(join(base, 'else.png'), at(B), 'file');
    } catch {
      linked = false; // Windows needs a right for file links.
    }
    if (linked) {
      await says(t.why.link);
      rmSync(at(B));
    }
    expect([pixelsOf(tab.s.host), steps()]).toEqual([mine, 0]);
    writeFileSync(at(B), good);
    await until(() => tab.s.outsideEdits().length === 0, () => tab.s.outsideEdits());
    expect(pixelsOf(tab.s.host)).toEqual(good);
  }, 40_000);

  it('a file that goes away is said, comes back without a word, and is written again by the next save', async () => {
    await painted();
    await start();
    await ready();
    const mine = read(B);
    rmSync(at(B));
    await until(() => tab.s.outsideEdits().length > 0);
    expect(outsideWords(tab.s.outsideEdits()[0]!, tab.s.host.companion).text).toBe(t.goneLayer(B, painting()));
    expect(tab.s.dirty).toBe(true);
    writeFileSync(at(B), mine);
    await until(() => tab.s.outsideEdits().length === 0);
    expect([steps(), tab.said]).toEqual([0, []]);
    rmSync(at(B));
    await until(() => tab.s.outsideEdits().length > 0);
    expect(await tab.s.save()).toBe(true);
    expect([read(B), tab.s.outsideEdits(), tab.s.dirty]).toEqual([mine, [], false]);
  });

  it('the bytes it had before load like any others, and the file stays the other program’s: painted on and saved, the layer goes to a new one', async () => {
    await painted();
    await start();
    await ready();
    const mine = read(B);
    writeFileSync(at(B), picture(5));
    await until(() => tab.said.length === 1);
    writeFileSync(at(B), mine);
    await until(() => tab.said.length === 2);
    expect(pixelsOf(tab.s.host)).toEqual(mine);
    await paint(tab.s.host, picture(2));
    tab.said.length = 0;
    expect(await tab.s.save()).toBe(true);
    expect(tab.said).toEqual([TEXT.surface.paint.layerKept.outside(B, B2)]);
    expect([read(B), read(B2)]).toEqual([mine, picture(2)]);
  });

  it('a drag is not cut into: the file comes in when it ends', async () => {
    await painted();
    await start();
    await ready();
    tab.s.host.tell({ type: 'busy', on: true });
    writeFileSync(at(B), picture(5));
    await sleep(900);
    expect(steps()).toBe(0);
    tab.s.host.tell({ type: 'busy', on: false });
    await until(() => tab.said.length > 0);
    expect(steps()).toBe(1);
  });

  it('a worker lost while a file is on its way gets it once it has the design', async () => {
    await painted();
    await start();
    await ready();
    tab.doc.holdPage();
    writeFileSync(at(B), picture(5));
    await sleep(900);
    tab.doc.loseWorker('it stopped');
    await until(() => tab.said.some((x) => x.startsWith('Loaded')), () => tab.said);
    expect(pixelsOf(tab.s.host)).toEqual(picture(5));
  });
});

describe("Drydock's own files", () => {
  it('its own saves never come back as outside edits', async () => {
    await painted();
    await start();
    await ready();
    for (const seed of [2, 3, 4]) {
      await paint(tab.s.host, picture(seed));
      expect(await tab.s.save()).toBe(true);
    }
    await sleep(900);
    expect([tab.s.outsideEdits(), tab.said, steps(), tab.s.dirty]).toEqual([[], [], 3, false]);
    expect(files()).toHaveLength(3);
  });

  it('nor while a save is still under way, however long its files take', async () => {
    await painted();
    await start();
    await ready();
    await paint(tab.s.host, picture(2));
    await paint(tab.s.host, picture(3), 0);
    let asked = 0;
    tab.s.onOutsideEdits(() => asked++);
    reads.renameWait = 700;
    expect(await tab.s.save()).toBe(true);
    reads.renameWait = 0;
    await sleep(700);
    expect([asked, tab.said, steps(), tab.s.dirty]).toEqual([0, [], 2, false]);
  });

  it('nor does another window’s save of a file two designs share, which the first then leaves alone', async () => {
    await painted();
    // A second design on the same layer files, whose file isn't there while the other one saves: the one way a
    // file two designs use is replaced.
    cpSync(ship(), at('Twin.SoH'));
    await start({ realWatch: true }, at('Twin.SoH'));
    const other = await main.tab(ship());
    open1.push({ m: main, t: other });
    await ready();
    renameSync(at('Twin.SoH'), join(base, 'Twin.SoH'));
    const mine = pixelsOf(tab.s.host);
    await paint(other.s.host, picture(2));
    expect(await other.s.save()).toBe(true);
    renameSync(join(base, 'Twin.SoH'), at('Twin.SoH'));
    expect(read(B)).toEqual(picture(2));
    await sleep(1000);
    expect([tab.s.outsideEdits(), tab.said, steps()]).toEqual([[], [], 0]);
    // Its own layer isn't in that file any more: a save writes it to another, and says so.
    expect(await tab.s.save()).toBe(true);
    expect(read(B)).toEqual(picture(2));
    expect(read('textures/Plate-layer-2 2.png')).toEqual(mine);
  });

  it('two designs open in tabs each watch their own files, and closing one stops its watch', async () => {
    await painted();
    const there = join(dir, 'b');
    cpSync(at('textures'), join(there, 'textures'), { recursive: true });
    cpSync(ship(), join(there, 'Ship.SoH'));
    await start({});
    const two = await main.tab(join(there, 'Ship.SoH'));
    open1.push({ m: main, t: two });
    await settle();
    await until(() => main.watched().length === 2, () => main.watched());
    expect(main.watched().sort()).toEqual([join(dir, 'textures'), join(there, 'textures')].sort());
    writeFileSync(join(there, B), picture(5));
    main.heard('Plate-layer-2.png');
    await until(() => two.said.length > 0);
    expect(tab.said).toEqual([]);
    main.h.removeTab(two.id);
    expect(main.watched()).toEqual([join(dir, 'textures')]);
    writeFileSync(at(B), picture(6));
    main.heard();
    await until(() => tab.said.length > 0);
    expect(pixelsOf(tab.s.host)).toEqual(picture(6));
  });

  it('a design with no layers and no source files is watched for nothing, and New stops the watch', async () => {
    mkdirSync(at('textures'), { recursive: true });
    writeFileSync(ship(), api.saveDesign(api.newDesign('spacecraft', 'Plain')));
    await start({});
    expect([main.watched(), tab.bridge.watched]).toEqual([[], []]);
    expect(await tab.s.save()).toBe(true);
    expect(tab.bridge.watched).toEqual([]);
    await painted();
    expect(await tab.s.openPath(ship())).toBe(true);
    await until(() => main.watched().length === 1);
    expect(await tab.s.newDesign()).toBe(true);
    await settle();
    expect(main.watched()).toEqual([]);
  });

  it('a textures folder that is a link, or turns into one, is dropped with a note, and nothing is read through it', async () => {
    await painted();
    await start({});
    await until(() => main.watched().length === 1);
    const kept = at('kept');
    // Once nothing reads in it: Windows moves no folder with an open file.
    await until(() => {
      try {
        renameSync(at('textures'), kept);
        return true;
      } catch {
        return false;
      }
    });
    symlinkSync(kept, at('textures'), 'junction');
    writeFileSync(join(kept, 'Plate-layer-2.png'), picture(5));
    main.heard();
    await until(() => tab.said.length > 0);
    expect(tab.said).toEqual([t.linkedFolder]);
    expect([main.watched(), steps()]).toEqual([[], 0]);
  });
});

describe("the design's folder", () => {
  it('can be renamed while the design is open, and back', async () => {
    await painted();
    await start();
    await ready();
    renameSync(dir, `${dir} 2`);
    renameSync(`${dir} 2`, dir);
    writeFileSync(at(B), picture(5));
    await until(() => tab.said.length > 0);
    expect(pixelsOf(tab.s.host)).toEqual(picture(5));
  });

  it.each(['deleted and made again', 'moved away, another moved in'])('a textures folder %s: the files in it are looked at, and later saves are heard', async (how) => {
    await painted();
    await start();
    await ready();
    cpSync(at('textures'), join(base, 'new'), { recursive: true });
    writeFileSync(join(base, 'new', 'Plate-layer-1.png'), picture(8));
    if (how.startsWith('deleted')) rmSync(at('textures'), { recursive: true });
    else renameSync(at('textures'), join(base, 'old'));
    renameSync(join(base, 'new'), at('textures'));
    await until(() => tab.said.length > 0, () => tab.s.outsideEdits());
    expect(pixelsOf(tab.s.host, 0)).toEqual(picture(8));
    writeFileSync(at(B), picture(7));
    await until(() => tab.said.length > 1, () => tab.s.outsideEdits());
    expect([pixelsOf(tab.s.host), tab.s.outsideEdits()]).toEqual([picture(7), []]);
  });

  it('swapped for another copy of it, the files there are watched from then on', async () => {
    await painted();
    await start();
    await ready();
    cpSync(dir, join(base, 'copy'), { recursive: true });
    renameSync(dir, join(base, 'old'));
    renameSync(join(base, 'copy'), dir);
    await sleep(200);
    writeFileSync(at(B), picture(5));
    await until(() => tab.said.length > 0);
    expect([pixelsOf(tab.s.host), tab.s.outsideEdits()]).toEqual([picture(5), []]);
  });
});

describe('a save with files missing or cut short', () => {
  it('waits for none that is gone, and for those cut short together', async () => {
    await painted();
    await start({});
    for (let i = 0; i < 4; i++) await tab.s.host.edit('Add', [api.addLayer(paintedOf(tab.s.host).id, { kind: 'image', png: picture(30 + i) } as never)]);
    expect(await tab.s.save()).toBe(true);
    const all = layersOf(tab.s.host).map((l) => l.file!);
    expect(all).toHaveLength(6);
    for (const f of all) rmSync(at(f));
    let from = performance.now();
    expect(await tab.s.save()).toBe(true);
    expect(performance.now() - from).toBeLessThan(1400);
    expect(files().filter((f) => f.includes('layer'))).toHaveLength(6);
    for (const f of all) writeFileSync(at(f), read(f).slice(0, 40));
    from = performance.now();
    expect(await tab.s.save()).toBe(true);
    const took = performance.now() - from;
    expect(took).toBeGreaterThan(1400); // they may still be on their way
    expect(took).toBeLessThan(3500);
  });
});

describe('a change nobody heard of', () => {
  it('is found at the save: an untouched layer takes the file in first, a painted one asks and keeps both', async () => {
    await painted();
    await start({});
    writeFileSync(at(B), picture(5));
    expect(await tab.s.save()).toBe(true);
    expect([pixelsOf(tab.s.host), tab.said, files().length, tab.s.dirty]).toEqual([picture(5), [LOADED], 3, false]);
    tab.said.length = 0;
    writeFileSync(at(B), picture(6));
    await paint(tab.s.host, picture(2));
    expect(await tab.s.save()).toBe(true);
    expect([read(B), read('textures/Plate-layer-2 2.png')]).toEqual([picture(6), picture(2)]);
    expect(tab.s.outsideEdits()).toEqual([expect.objectContaining({ file: B, why: 'conflict', because: 'moved' })]);
  });

  it('a file being written at the save loses neither side: the layer gets another file, and the edit is asked about once it is whole', async () => {
    await painted();
    await start({});
    const png = picture(6), mine = pixelsOf(tab.s.host);
    writeFileSync(at(B), png.slice(0, 40));
    expect(await tab.s.save()).toBe(true);
    expect(read('textures/Plate-layer-2 2.png')).toEqual(mine);
    await writeFile(at(B), png);
    main.heard();
    await until(() => tab.s.outsideEdits()[0]?.because === 'moved', () => tab.s.outsideEdits());
    expect(await tab.s.answerOutsideEdit(tab.s.outsideEdits()[0]!, 'use')).toBeNull();
    expect(pixelsOf(tab.s.host)).toEqual(png);
  });

  it('a layer whose file another size replaced is written to a file of its own by a save, though nothing was painted', async () => {
    await painted();
    await start({});
    const mine = pixelsOf(tab.s.host);
    writeFileSync(at(B), picture(5, 20, 20));
    expect(await tab.s.save()).toBe(true);
    expect([read(B), read('textures/Plate-layer-2 2.png')]).toEqual([picture(5, 20, 20), mine]);
    expect(tab.s.outsideEdits()[0]).toMatchObject({ why: 'size', size: [20, 20] });
  });

  it('Save As to another folder says that what another program saved stays behind', async () => {
    await painted();
    await start({});
    await paint(tab.s.host, picture(2));
    writeFileSync(at(B), picture(5));
    main.heard();
    await until(() => tab.s.outsideEdits().length > 0);
    mkdirSync(at('b'));
    main.saveAs.push(join(dir, 'b', 'Copy.SoH'));
    expect(await tab.s.saveAs()).toBe(true);
    expect(tab.said).toContain(t.leftBehind(B));
    expect([tab.s.outsideEdits(), read(B)]).toEqual([[], picture(5)]);
    await until(() => main.watched()[0] === join(dir, 'b', 'textures'), () => main.watched());
    tab.said.length = 0;
    await sleep(300);
    writeFileSync(join(dir, 'b', B), picture(7));
    main.heard();
    await until(() => tab.said.length > 0);
    expect(pixelsOf(tab.s.host)).toEqual(picture(7));
  });
});

describe("a texture's source file saved by another program", () => {
  const sourced = async (o: { realWatch?: boolean } = { realWatch: true }): Promise<void> => {
    const p = plated();
    mkdirSync(at('textures'), { recursive: true });
    writeFileSync(ship(), p.bytes);
    writeFileSync(at('Ship.drydock.json'), p.text);
    writeFileSync(at('textures/plate.png'), p.source);
    await start(o);
    await ready();
  };
  const FILE = 'textures/plate.png';

  it('is on the ship at once, at any size, as one step each, and undo brings the old picture back', async () => {
    await sourced();
    const before = sheetOf(tab.s.host);
    writeFileSync(at(FILE), picture(5, 100, 30));
    await until(() => tab.said.length > 0);
    expect(tab.said[0]).toMatch(new RegExp(`^Loaded ${FILE} into Plate\\.`));
    expect(api.paletteReport(tab.s.host.design, tab.s.host.companion).slots[paintedOf(tab.s.host).place!.slot]!.size).toEqual([100, 30]);
    expect(steps()).toBe(1);
    await tab.s.host.undo();
    expect(sheetOf(tab.s.host)).toEqual(before);
  });

  it('gone or unreadable, the stored picture stays, and it says so', async () => {
    await sourced();
    const before = sheetOf(tab.s.host);
    rmSync(at(FILE));
    await until(() => tab.s.outsideEdits().length > 0);
    expect(tab.s.outsideEdits()).toEqual([{ texture: paintedOf(tab.s.host).id, layer: null, file: FILE, why: 'gone' }]);
    expect(outsideWords(tab.s.outsideEdits()[0]!, tab.s.host.companion).text).toBe(t.goneSource(FILE, 'Plate'));
    writeFileSync(at(FILE), 'no picture');
    await until(() => tab.s.outsideEdits()[0]?.why === 'unreadable');
    expect([sheetOf(tab.s.host), tab.s.dirty]).toEqual([before, false]);
    expect(await tab.s.answerOutsideEdit(tab.s.outsideEdits()[0]!, 'keep')).toBeNull();
    expect(tab.s.outsideEdits()).toEqual([]);
  });
});

describe('a source file changed while the design was closed', () => {
  const FILE = 'textures/plate.png';
  const write = (w = 64, h = w): void => {
    const p = plated(w, h);
    mkdirSync(at('textures'), { recursive: true });
    writeFileSync(ship(), p.bytes);
    writeFileSync(at('Ship.drydock.json'), p.text);
    writeFileSync(at(FILE), p.source);
  };
  const record = (): unknown => (JSON.parse(textInside(ship())!) as { surface: { textures: { name: string; sourceHash?: unknown }[] } }).surface.textures.find((x) => x.name === 'Plate')!.sourceHash;
  const hash = (png: Uint8Array): string => createHash('sha256').update(png).digest('hex');
  const close = (): void => main.h.removeTab(tab.id);
  /** The files a list has no hash for have been compared with their slots. */
  const compared = (): Promise<void> => until(() => !(tab.s as unknown as { outside: { unsettled(): string[] } }).outside.unsettled().length);
  /** Saved once by this version, so the list has the file's hash, and closed. */
  const recorded = async (): Promise<void> => {
    write();
    await start({});
    await compared();
    expect(await tab.s.save()).toBe(true);
    expect(record()).toEqual({ file: FILE, sha256: hash(read(FILE)) });
    close();
  };

  it('is loaded when the design opens, as one step with a note, and the next save knows it', async () => {
    await recorded();
    writeFileSync(at(FILE), picture(5, 100, 30));
    await start({});
    await until(() => tab.said.length > 0);
    expect(tab.said[0]).toMatch(new RegExp(`^Loaded ${FILE} into Plate\\.`));
    expect([steps(), tab.s.dirty, tab.s.outsideEdits()]).toEqual([1, true, []]);
    expect(await tab.s.save()).toBe(true);
    expect(record()).toEqual({ file: FILE, sha256: hash(read(FILE)) });
    close();
    await start({});
    await sleep(600);
    expect([steps(), tab.s.dirty, tab.said]).toEqual([0, false, []]);
  });

  it('undone and saved, the old picture stays: the file is known and nothing loads at the next open', async () => {
    await recorded();
    const before = read(FILE);
    writeFileSync(at(FILE), picture(5));
    await start({});
    await until(() => tab.said.length > 0);
    await tab.s.host.undo();
    expect(tab.s.dirty).toBe(true);
    expect(await tab.s.save()).toBe(true);
    close();
    await start({});
    await sleep(600);
    expect([steps(), tab.said, sheetOf(tab.s.host).length > 0, Buffer.from(before).equals(read(FILE))]).toEqual([0, [], true, false]);
  });

  it('asks nothing when the design only opened: a file that is gone says nothing, one that is no picture is a note', async () => {
    await recorded();
    rmSync(at(FILE));
    await start({});
    await sleep(2600);
    expect([tab.said, tab.s.outsideEdits(), tab.s.dirty]).toEqual([[], [], false]);
    close();
    writeFileSync(at(FILE), 'no picture');
    await start({});
    await until(() => tab.said.length > 0);
    expect([tab.said, tab.s.outsideEdits(), tab.s.dirty]).toEqual([[t.unreadable(FILE, t.why.notWhole, 'Plate')], [], false]);
  });

  /** Opens with the files' times as if the design had been saved, and the source file made, `hours` ago, and the source saved since. */
  const startLater = (hours = 2): Promise<void> => start({ fileTimes: (path, x) => (path.endsWith('.SoH') ? { made: x.made - hours * 3_600_000, written: x.written - hours * 3_600_000, changed: x.changed - hours * 3_600_000 } : { ...x, made: x.made - (hours + 1) * 3_600_000 }) });
  /** Another tool puts `png` in the slot and leaves the source file and the companion alone. */
  const otherPicture = (png: Uint8Array): void => {
    const inside = textInside(ship()), text = inside ?? readFileSync(at('Ship.drydock.json'), 'utf8');
    const doc = new api.DesignDocument(api.loadDesign(read('Ship.SoH')) as never, { companion: api.readCompanion(text).companion as never });
    const id = doc.companion.surface!.textures.find((x) => x.name === 'Plate')!.id;
    doc.apply(api.commandOf(api.replaceTextureImage(id, png, { file: 'textures/other.png' } as never)));
    writeFileSync(ship(), doc.save());
    if (inside !== null) putInside(ship(), inside);
  };
  const shown = (): Uint8Array => sheetOf(tab.s.host);

  it('a list without hashes: loaded where the slot shows another picture and the file was saved after the design, and silent where it is the same', async () => {
    write();
    await startLater();
    await sleep(600);
    expect([tab.said, tab.s.dirty, steps()]).toEqual([[], false, 0]);
    close();
    writeFileSync(at(FILE), picture(5));
    await startLater();
    await until(() => tab.said.length > 0);
    expect(tab.said[0]).toMatch(new RegExp(`^Loaded ${FILE} into Plate\\.`));
    expect(steps()).toBe(1);
    close();
    writeFileSync(at(FILE), picture(5, 100, 30)); // the size alone settles nothing
    await startLater();
    await sleep(900);
    expect([tab.said, steps(), tab.s.outsideEdits()]).toEqual([[], 0, []]);
  });

  it("a list without hashes: a picture another tool put in the ship stays, with a note, and a save settles it", async () => {
    write();
    otherPicture(picture(77));
    await start({});
    await compared();
    const newer = shown();
    expect([tab.said, tab.s.dirty, steps(), tab.s.outsideEdits()]).toEqual([[t.differs(FILE, 'Plate')], false, 0, []]);
    expect(await tab.s.save()).toBe(true);
    expect(record()).toEqual({ file: FILE, sha256: hash(read(FILE)) });
    expect(shown()).toEqual(newer);
    close();
    await start({});
    await sleep(600);
    expect([tab.said, tab.s.dirty, steps()]).toEqual([[], false, 0]);
    // From here on the file is known, so a save of it loads.
    writeFileSync(at(FILE), picture(6));
    main.heard();
    await until(() => tab.said.length > 0);
    expect(tab.said[0]).toMatch(new RegExp(`^Loaded ${FILE} into Plate\\.`));
  });

  it('a list without hashes: files just copied, whatever their times, load nothing', async () => {
    write();
    otherPicture(picture(77));
    // The design first, and the source made after it with its own old time, as Explorer copies, or with none kept.
    for (const keep of [true, false]) {
      const to = join(base, `copy ${keep}`);
      cpSync(dir, to, { recursive: true, preserveTimestamps: keep });
      await start({ fileTimes: (path, x) => (path.endsWith('.SoH') ? { made: x.made - 3_600_000, written: x.written - 3_600_000, changed: x.changed - 3_600_000 } : x) }, join(to, 'Ship.SoH'));
      await compared();
      expect([tab.said, steps(), tab.s.dirty]).toEqual([[t.differs(FILE, 'Plate')], 0, false]);
      close();
    }
  });

  it('a list without hashes: one saved while the files are still being compared is a change like any other', async () => {
    write();
    await start({});
    await compared();
    expect(tab.said).toEqual([]);
    const o = (tab.s as unknown as { outside: { checks: string[]; checkNext(): Promise<void> } }).outside;
    writeFileSync(at(FILE), picture(8)); // nobody heard of it yet
    o.checks = [FILE];
    await o.checkNext();
    expect(tab.said[0]).toMatch(new RegExp(`^Loaded ${FILE} into Plate\\.`));
  });

  it('one changed unheard while the design is open is found at the save, and goes into that save', async () => {
    write();
    await start({});
    await sleep(400);
    writeFileSync(at(FILE), picture(5));
    expect(await tab.s.save()).toBe(true);
    expect(tab.said[0]).toMatch(new RegExp(`^Loaded ${FILE} into Plate\\.`));
    expect([tab.s.dirty, record()]).toEqual([false, { file: FILE, sha256: hash(read(FILE)) }]);
  });

  it('a question not answered before a save is no answer: the list keeps the hash it had', async () => {
    await recorded();
    const was = record();
    await start({});
    await sleep(400);
    await tab.s.host.edit('Kind', [api.setTextureKind(paintedOf(tab.s.host).id, !paintedOf(tab.s.host).repeats)]);
    await tab.s.host.undo();
    writeFileSync(at(FILE), picture(5));
    main.heard();
    await until(() => tab.s.outsideEdits().length > 0);
    expect(await tab.s.save()).toBe(true);
    expect(record()).toEqual(was);
    expect(await tab.s.answerOutsideEdit(tab.s.outsideEdits()[0]!, 'keep')).toBeNull();
    expect(tab.s.dirty).toBe(true); // the answer is in no file yet
    expect(await tab.s.save()).toBe(true);
    expect(record()).toEqual({ file: FILE, sha256: hash(read(FILE)) });
  });

  it('Save As to another folder takes the hash along, under the name the file has there', async () => {
    await recorded();
    await start({});
    await sleep(300);
    const there = join(dir, 'b');
    mkdirSync(join(there, 'textures'), { recursive: true });
    writeFileSync(join(there, FILE), picture(9)); // someone else's
    main.saveAs.push(join(there, 'Ship.SoH'));
    expect(await tab.s.saveAs()).toBe(true);
    const text = textInside(join(there, 'Ship.SoH'))!;
    const of = (JSON.parse(text) as { surface: { textures: { name: string; sourceHash: unknown }[] } }).surface.textures.find((x) => x.name === 'Plate')!;
    expect(of.sourceHash).toEqual({ file: 'textures/plate 2.png', sha256: hash(read(FILE)) });
    expect(entryOf(tab.s.host).textures.find((x) => x.name === 'Plate')!.sourceHash).toEqual(of.sourceHash);
  });

  /** The files' times as if the design and its companion had been saved `minutes` ago, the design written by another tool now with `other`. */
  const startSaved = (other: boolean, minutes = 2): Promise<void> => start({ fileTimes: (path, x) => (path.endsWith('.drydock.json') || (path.endsWith('.SoH') && !other) ? { ...x, written: x.written - minutes * 60_000 } : x) });

  it('with its hash on record: a picture another tool put in the ship stays, with a note, and a save with nothing answered leaves the record as it was', async () => {
    await recorded();
    const was = record();
    writeFileSync(at(FILE), picture(5));
    otherPicture(picture(77));
    await startSaved(true);
    await until(() => tab.said.length > 0);
    await sleep(300);
    const newer = shown();
    expect([tab.said, tab.s.dirty, steps(), tab.s.outsideEdits()]).toEqual([[t.unsure(FILE, 'Plate')], false, 0, []]);
    // What comes at the next change and the next open: the case "told of two pictures at the open" below.
    expect(await tab.s.save()).toBe(true);
    expect([record(), shown()]).toEqual([was, newer]);
  });

  it('with its hash on record: where the pictures settle nothing it says so too, and where the ship shows the file it says nothing', async () => {
    await recorded();
    writeFileSync(at(FILE), picture(5, 100, 30)); // another size than the slot's, which the game may have scaled
    otherPicture(picture(77)); // without it only the file changed, and it loads: the save wrote down what the slot held
    await startSaved(true);
    await until(() => tab.said.length > 0);
    await sleep(300);
    expect([tab.said, tab.s.dirty, steps()]).toEqual([[t.unsure(FILE, 'Plate')], false, 0]);
    close();
    writeFileSync(at(FILE), picture(5));
    otherPicture(picture(5));
    await startSaved(true);
    await sleep(900);
    expect([tab.said, tab.s.dirty, steps()]).toEqual([[], false, 0]);
    close();
    writeFileSync(at(FILE), 'no picture');
    await startSaved(true);
    await until(() => tab.said.length > 0);
    expect([tab.said, steps()]).toEqual([[t.unreadable(FILE, t.why.notWhole, 'Plate')], 0]);
  });

  it('with its hash on record: only the file changed, however long after the save, so it loads', async () => {
    await recorded();
    writeFileSync(at(FILE), picture(5));
    await startSaved(false, 600);
    await until(() => tab.said.length > 0);
    expect([tab.said[0]!.startsWith(`Loaded ${FILE} into Plate.`), steps()]).toEqual([true, 1]);
  });

  it('with its hash on record: told of two pictures at the open and saved with nothing answered, the ship keeps its picture and is asked about at the next change', async () => {
    await recorded();
    writeFileSync(at(FILE), picture(5));
    otherPicture(picture(77));
    await start({});
    await until(() => tab.said.length > 0);
    const newer = shown();
    expect(await tab.s.save()).toBe(true);
    writeFileSync(at(FILE), picture(6));
    main.heard();
    await until(() => tab.s.outsideEdits().length > 0);
    expect([tab.s.outsideEdits()[0]!.because, shown()]).toEqual(['ship', newer]);
    close();
    await start({});
    await until(() => tab.said.length > 0);
    expect([tab.said, steps(), shown()]).toEqual([[t.unsure(FILE, 'Plate')], 0, newer]);
  });

  it('with its hash on record: a picture another tool put in the ship stays though no time tells of it, and a file that comes late is asked about', async () => {
    await recorded();
    writeFileSync(at(FILE), picture(5));
    otherPicture(picture(77));
    await start({}); // all within the same minute
    await until(() => tab.said.length > 0);
    const newer = shown();
    expect([tab.said, tab.s.dirty, steps(), tab.s.outsideEdits()]).toEqual([[t.unsure(FILE, 'Plate')], false, 0, []]);
    // Another one arrives while the design is open.
    writeFileSync(at(FILE), picture(6));
    main.heard();
    await until(() => tab.s.outsideEdits().length > 0);
    const asked = tab.s.outsideEdits()[0]!;
    expect([asked.because, steps(), outsideWords(asked, tab.s.host.companion).text]).toEqual(['ship', 0, t.ship(FILE, 'Plate')]);
    // Saved and opened again with nothing answered, the ship's picture still stays.
    expect(await tab.s.save()).toBe(true);
    close();
    await start({});
    await until(() => tab.said.length > 0);
    expect([tab.said, steps(), shown()]).toEqual([[t.unsure(FILE, 'Plate')], 0, newer]);
    writeFileSync(at(FILE), picture(7));
    main.heard();
    await until(() => tab.s.outsideEdits().length > 0);
    expect(await tab.s.answerOutsideEdit(tab.s.outsideEdits()[0]!, 'use')).toBeNull();
    expect([steps(), tab.s.outsideEdits()]).toEqual([1, []]);
    // The ship has the file's picture now, so the next change of it loads.
    writeFileSync(at(FILE), picture(8));
    main.heard();
    await until(() => tab.said.length > 2, () => tab.said);
    expect(tab.said.at(-1)).toMatch(new RegExp(`^Loaded ${FILE} into Plate\\.`));
  });

  it('with its hash on record: a worker lost on the way still loads nothing over the picture', async () => {
    await recorded();
    writeFileSync(at(FILE), picture(5));
    otherPicture(picture(77));
    const real = OutsideFiles.prototype.take;
    const take = vi.spyOn(OutsideFiles.prototype, 'take').mockImplementationOnce(async function (this: OutsideFiles, ...a: Parameters<typeof real>) {
      const r = await real.apply(this, a);
      vi.spyOn(tab.s.host, 'takeOutside').mockImplementationOnce(() => {
        tab.doc.loseWorker('it stopped');
        return Promise.reject(new Error('it stopped'));
      });
      return r;
    });
    await startSaved(true);
    await until(() => tab.said.includes(t.unsure(FILE, 'Plate')), () => tab.said);
    expect([take.mock.calls.length, steps()]).toEqual([2, 0]);
    take.mockRestore();
  });
});

describe('a question is looked at again only when something changed', () => {
  const FILE = 'textures/plate.png';
  /** How often the page asked for a file; past 30 it gets no answer, so one that asks without end stands still. */
  const asks = (): { n: number } => {
    const b = tab.bridge, real = b.outsideFile.bind(b), count = { n: 0 };
    b.outsideFile = (f) => (++count.n > 30 ? new Promise(() => undefined) : real(f));
    return count;
  };
  // Tells a save that never ends from one that ends; the wait is long, as a busy PC takes several times the usual second.
  const ended = <T>(p: Promise<T>): Promise<T | 'no end'> => Promise.race([p, sleep(20_000).then(() => 'no end' as const)]);
  const bars = (): unknown[] => tab.s.outsideEdits().map((e) => [e.file, e.why, e.because]);
  const kind = (): Promise<unknown> => tab.s.host.edit('Kind', [api.setTextureKind(plate().id, !plate().repeats)]);
  const plate = (): ReturnType<typeof paintedOf> => entryOf(tab.s.host).textures.find((x) => x.name === 'Plate')!;

  /** The plate's source file waits for the steps to redo; with `unused`, its picture is on no face. A second box has a slot of its own. */
  const waiting = async (unused: boolean): Promise<void> => {
    const p = plated();
    mkdirSync(at('textures'), { recursive: true });
    writeFileSync(ship(), p.bytes);
    writeFileSync(at('Ship.drydock.json'), p.text);
    writeFileSync(at(FILE), p.source);
    await start({});
    const h = tab.s.host, box = h.design.parts.at(-1)!.id;
    await h.edit('Add', [api.addPartOfType('Mesh', { faces: api.box([9, 0, 0], [13, 4, 4]) })]);
    await h.edit('Apply', [api.applyTexture([{ part: h.design.parts.at(-1)!.id }] as never, { png: picture(40), file: 'textures/new.png', name: 'New' } as never)]);
    if (unused) await h.edit('Delete', [api.deletePart(box)]);
    expect(await tab.s.save()).toBe(true);
    await kind();
    await h.undo();
    writeFileSync(at(FILE), picture(5));
    main.heard();
    await until(() => tab.s.outsideEdits().length > 0);
    expect(bars()).toEqual([[FILE, 'conflict', 'redo']]);
  };

  it.each([
    ['Free slot', true, () => api.freeSlot(plate().place!.slot)],
    ['Merge into another slot with that picture', false, () => api.mergeSlots(plate().place!.slot, entryOf(tab.s.host).textures.find((x) => x.name === 'New')!.place!.slot, { usePicture: true })],
    ['Replace image', false, () => api.replaceTextureImage(plate().id, picture(60), { file: 'textures/other.png' } as never)],
  ] as const)('%s while a source file waits for the redo steps: the save ends, the question goes, and comes back with the picture', async (what, unused, make) => {
    await waiting(unused);
    const count = asks();
    await tab.s.host.edit(what, [make() as never]);
    expect(await ended(tab.s.save())).toBe(true);
    await settle();
    expect([bars(), tab.s.dirty]).toEqual([[], false]);
    expect(count.n).toBeLessThanOrEqual(2);
    // Back on its slot, the file is another than what it shows: it waits again, and loads once nothing is left to redo.
    await tab.s.host.undo();
    await until(() => bars().length > 0);
    expect(bars()).toEqual([[FILE, 'conflict', 'redo']]);
    tab.said.length = 0;
    await kind();
    await until(() => tab.said.length > 0);
    expect(tab.said[0]).toMatch(new RegExp(`^Loaded ${FILE} into Plate\\.`));
    expect(bars()).toEqual([]);
    expect(count.n).toBeLessThanOrEqual(6);
    expect(await ended(tab.s.save())).toBe(true);
  });

  it('a load that fails each time is tried once for each step, and no save waits for it', async () => {
    await waiting(false);
    const count = asks();
    const take = vi.spyOn(tab.s.host, 'takeOutside').mockRejectedValue(new Error('an internal fault'));
    await kind();
    expect(await ended(tab.s.save())).toBe(true);
    await settle();
    expect(count.n).toBeLessThanOrEqual(3);
    take.mockRestore();
    await kind();
    await until(() => bars().length === 0);
    expect(tab.said.some((x) => x.startsWith(`Loaded ${FILE} into Plate.`))).toBe(true);
  });

  it('a worker stopped for good: two files saved after that are each asked for once or twice, not without end', async () => {
    await painted();
    await start({});
    const count = asks();
    tab.doc.loseWorker(TEXT.document.workerKeepsStopping);
    await sleep(100);
    for (const f of [A, B]) {
      writeFileSync(at(f), picture(5));
      main.heard();
      await sleep(600);
    }
    expect(count.n).toBeGreaterThan(0);
    expect(count.n).toBeLessThanOrEqual(4);
    // A save asks whether to write the ship without its notes; not answered with yes, nothing is written.
    expect(await ended(tab.s.save())).toBe(false);
  });
});

describe('a worker lost while a save is taken in', () => {
  it('the names a save gave a source file taken in the new folder reach the next worker, once', async () => {
    const p = plated();
    mkdirSync(at('textures'), { recursive: true });
    writeFileSync(ship(), p.bytes);
    writeFileSync(at('Ship.drydock.json'), p.text);
    writeFileSync(at('textures/plate.png'), p.source);
    await start({});
    const there = join(dir, 'b');
    mkdirSync(join(there, 'textures'), { recursive: true });
    writeFileSync(join(there, 'textures', 'plate.png'), picture(9)); // someone else's
    main.saveAs.push(join(there, 'Ship.SoH'));
    const lose = vi.spyOn(tab.s.host, 'saveDone').mockImplementationOnce(() => {
      tab.doc.loseWorker('it stopped');
      return Promise.reject(new Error('it stopped'));
    });
    await tab.s.saveAs();
    expect(lose).toHaveBeenCalledOnce();
    await until(() => tab.said.some((x) => x === TEXT.document.workerRestarted('it stopped')), () => tab.said);
    const source = (): unknown => entryOf(tab.s.host).textures.find((x) => x.name === 'Plate')!.source;
    expect(source()).toEqual({ file: 'textures/plate 2.png' });
    expect(await tab.s.save()).toBe(true);
    expect(source()).toEqual({ file: 'textures/plate 2.png' });
    expect(textInside(join(there, 'Ship.SoH'))).toContain('textures/plate 2.png');
    expect(new Uint8Array(readFileSync(join(there, 'textures', 'plate 2.png')))).toEqual(p.source);
  });
});

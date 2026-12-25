// SPDX-License-Identifier: MIT
// A save as one thing, broken off on purpose: the page begins it, main writes the files and asks the document worker for
// the companion's text, which goes inside the design's file, and the page says what was written. Whatever fails in between, each file on disk is the old one
// or the new one whole, what isn't saved counts as unsaved, and no save is left under way in the worker.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TEXT } from '../src/shared/text';
import { settle } from './helpers/loop-host';
import { entryOf, layersOf, paint, paintedOf, picture, pixelsOf, plated, startLayers } from './helpers/paint';
import { realMain, type RealMain, type Tab } from './helpers/real-main';
import { textInside } from './helpers/inside';

const disk = vi.hoisted(() => ({ refuse: null as ((op: string, to: string) => string | null) | null }));
vi.mock('node:fs/promises', async (orig) => {
  const real = await orig<typeof import('node:fs/promises')>();
  const heard = (op: 'rename' | 'link' | 'open' | 'writeFile' | 'mkdir') => async (...a: unknown[]): Promise<unknown> => {
    const code = disk.refuse?.(op, String(op === 'rename' || op === 'link' ? a[1] : a[0])) ?? null;
    if (code !== null) throw Object.assign(new Error(`${code}: refused`), { code });
    return (real[op] as (...x: unknown[]) => Promise<unknown>)(...a);
  };
  return { ...real, default: real, rename: heard('rename'), link: heard('link'), open: heard('open'), writeFile: heard('writeFile'), mkdir: heard('mkdir') };
});

let base: string, dir: string, main: RealMain, t: Tab;
const at = (f: string): string => join(dir, f);
const ship = (): string => at('Ship.SoH');
const comp = (): string => at('Ship.drydock.json');
const B = 'textures/Plate-layer-2.png';
/** The contents of a design file, whatever packed it. */
const raw = (b: Uint8Array): string => Buffer.from(api.saveDesign(api.loadDesign(b), 1)).toString('base64');
const shown = (x: Tab): string => Buffer.from(api.saveDesign(x.s.host.design, 1)).toString('base64');
/** The design as another Drydock opens it: the file saved, not the recovery copy it may offer. */
const fresh = async (file = ship()): Promise<Tab> => {
  const x = await realMain(dir, join(base, 'settings-fresh')).tab(file, [1]);
  await settle();
  return x;
};
/** The saves the worker still holds. */
const underWay = (x: Tab): number => (x.doc.server.raw as unknown as { saves: Map<number, unknown> }).saves.size;
/** Runs `then` in the middle of main's next write, when it asks the worker for the companion's text. */
const atText = (x: Tab, then: () => void | Promise<void>): void => {
  const { server } = x.doc, ask = server.saveText.bind(server);
  server.saveText = async (w) => {
    await then();
    return ask(w);
  };
};

const begin = async (): Promise<void> => {
  base = mkdtempSync(join(tmpdir(), 'drydock-save-one-'));
  dir = join(base, 'project');
  main = realMain(dir, join(base, 'settings-own'));
  const p = plated();
  mkdirSync(at('textures'));
  writeFileSync(ship(), p.bytes);
  writeFileSync(comp(), p.text);
  writeFileSync(at('textures/plate.png'), p.source);
  t = await main.tab(ship());
  await startLayers(t.s.host);
  expect(await t.s.save()).toBe(true);
  t.said.length = 0;
};
const end = (): void => {
  disk.refuse = null;
  t.s.dispose();
  rmSync(base, { recursive: true, force: true });
};
beforeEach(begin);
afterEach(end);

/** Paint, a new layer, a new source image that is in no file yet, and a part's name. */
const change = async (): Promise<void> => {
  const h = t.s.host, part = h.design.parts.at(-1)!.id;
  await paint(h, picture(2));
  await h.edit('Add', [api.addLayer(paintedOf(h).id, { kind: 'image', png: picture(5) })]);
  await h.edit('Mesh', [api.addPartOfType('Mesh', { faces: api.box([9, 0, 0], [12, 4, 4]) })]);
  const other = h.design.parts.at(-1)!.id;
  await h.edit('Texture', [api.applyTexture([{ part: other }] as never, { png: picture(3), file: 'textures/plain.png', name: 'Plain' } as never)]);
  await h.edit('Unwrap', [api.unwrap([{ part: other }])]);
  await h.companionEdit(api.setPartName(part, 'Nose'));
  expect(Object.keys(entryOf(h).unsaved ?? {})).toHaveLength(1);
};

describe('a write that is refused', () => {
  it.each(['once', 'the disk is full from there on'])('at any point (%s) leaves whole files, says so, and the next save writes all of it', async (how) => {
    let refusals = 0;
    for (let n = 0; ; n++) {
      if (n) await begin();
      await change();
      const was = raw(new Uint8Array(readFileSync(ship()))), text = textInside(ship());
      const want = [0, 1, 2].map((i) => pixelsOf(t.s.host, i));
      let seen = 0;
      disk.refuse = (op, to) => {
        // A full disk still renames.
        if (how !== 'once' && op === 'rename') return null;
        if (!to.startsWith(dir) || /recovery/.test(to)) return null; // the recovery copy is another file's story
        const now = seen++;
        return (how === 'once' ? now === n : now >= n) ? 'ENOSPC' : null;
      };
      const ok = await t.s.save();
      disk.refuse = null;
      if (seen <= n) {
        expect(ok).toBe(true);
        end();
        break;
      }
      refusals++;
      const where = `refused at write ${n}`;
      expect(underWay(t), where).toBe(0);
      const now = shown(t);
      expect([was, now], where).toContain(raw(new Uint8Array(readFileSync(ship()))));
      expect(t.s.dirty, where).toBe(!ok);
      if (!ok) expect(t.said.join(' '), where).not.toBe('');
      expect([0, 1, 2].map((i) => pixelsOf(t.s.host, i)), where).toEqual(want);
      // No part of a file is left beside them.
      expect([...readdirSync(dir), ...readdirSync(at('textures'))].filter((f) => f.endsWith('.part')), where).toEqual([]);
      const there = textInside(ship());
      if (there !== text) {
        const x = await fresh();
        // The new companion: every file it names is there, but for one the save said it couldn't write.
        for (const m of x.said) for (const f of m.match(/textures\/[^"]+?\.png/g) ?? [m]) expect(t.said.join(' '), where).toContain(f);
        if (ok) expect(x.said, where).toEqual([]);
        x.s.dispose();
      }
      expect(await t.s.save(), where).toBe(true);
      expect(t.s.dirty, where).toBe(false);
      const x = await fresh();
      expect(x.said, where).toEqual([]);
      expect([0, 1, 2].map((i) => pixelsOf(x.s.host, i)), where).toEqual(want);
      expect(shown(x), where).toBe(shown(t));
      expect(api.writeCompanion(x.s.host.companion), where).toBe(api.writeCompanion(t.s.host.companion));
      x.s.dispose();
      end();
    }
    expect(refusals).toBeGreaterThan(5);
    await begin(); // for afterEach
  }, 120_000);
});

describe('the core or its worker lost in the middle of a write', () => {
  it('nothing on disk changes, the page keeps everything, and the next save writes it', async () => {
    await change();
    const want = [0, 1, 2].map((i) => pixelsOf(t.s.host, i)), was = readFileSync(ship());
    atText(t, () => t.doc.loseWorker(TEXT.document.coreFailed));
    expect(await t.s.save()).toBe(false);
    expect(readFileSync(ship()).equals(was)).toBe(true);
    await settle();
    await t.s.keepMine();
    // The names and notes can't be had: the page asks whether to save without them, and Cancel writes nothing.
    expect(t.bridge.questions.at(-1)!.buttons).toEqual([TEXT.companion.saveWithout, TEXT.buttons.cancel]);
    expect(t.said).toContain(TEXT.document.workerRestarted(TEXT.document.coreFailed));
    expect(t.s.dirty).toBe(true);
    expect([0, 1, 2].map((i) => pixelsOf(t.s.host, i))).toEqual(want);
    expect(t.s.host.undoLabel).toBeNull();
    expect(await t.s.save()).toBe(true);
    const x = await fresh();
    expect(x.said).toEqual([]);
    expect([0, 1, 2].map((i) => pixelsOf(x.s.host, i))).toEqual(want);
    expect(x.s.host.companion.names).toEqual(t.s.host.companion.names);
  });
});

describe('while a save is under way', () => {
  it("closing the tab with Don't save waits for the write, and the file is the new one", async () => {
    await change();
    let go = (): void => undefined;
    const held = new Promise<void>((r) => (go = r));
    let writing = (): void => undefined;
    const reached = new Promise<void>((r) => (writing = r));
    atText(t, () => (writing(), held));
    const saving = t.s.save();
    await reached;
    expect(main.h.mayCloseWindowNow(1 as never)).toBe(false);
    main.answers.push(1);
    let closed = false;
    const closing = main.h.closeTabAttempt(t.id).then((r) => ((closed = true), r));
    await settle();
    expect(closed).toBe(false);
    go();
    expect(await closing).toBe('close');
    expect(raw(new Uint8Array(readFileSync(ship())))).toBe(shown(t));
    await saving;
    const x = await fresh();
    expect(x.said).toEqual([]);
    expect(pixelsOf(x.s.host, 2)).toEqual(picture(5));
  });

  it('a new design waits for it; one opened by a page that was loaded again takes nothing from the write', async () => {
    await change();
    const saving = t.s.save();
    const opening = t.s.newDesign();
    expect(await saving).toBe(true);
    expect(await opening).toBe(true);
    expect(raw(new Uint8Array(readFileSync(ship())))).not.toBe(shown(t));
    const x = await fresh();
    expect(x.said).toEqual([]);
    expect(pixelsOf(x.s.host, 2)).toEqual(picture(5));
    // The page is gone after the design was written, and its new one opens a design in the same worker.
    await paint(x.s.host, picture(7));
    atText(x, () => x.doc.server.send({ id: 999, type: 'open', bytes: plated(32).bytes, companionText: null }));
    await x.s.save();
    const y = await fresh();
    expect(y.said).toEqual([]);
    expect(pixelsOf(y.s.host)).toEqual(picture(7));
  });

  it('an edit made in the middle is unsaved, and undo after the save gives the states from before it', async () => {
    const before = shown(t), text = api.writeCompanion(t.s.host.companion);
    await paint(t.s.host, picture(2));
    let edited: Promise<unknown> | null = null;
    atText(t, () => void (edited = t.s.host.edit('Part', [api.addPartOfType('Mesh', { faces: api.box([9, 0, 0], [12, 4, 4]) })])));
    expect(await t.s.save()).toBe(true);
    await edited;
    expect(t.s.dirty).toBe(true);
    const x = await fresh();
    expect(pixelsOf(x.s.host)).toEqual(picture(2));
    expect(x.s.host.design.parts.length).toBe(t.s.host.design.parts.length - 1);
    await t.s.host.undo();
    expect(t.s.dirty).toBe(false);
    await t.s.host.undo();
    expect(shown(t)).toBe(before);
    // Only what is in the layer's file is another: the picture is the one from before.
    const plain = (s: string): string => s.replace(/"sha256": "[0-9a-f]{64}"/g, '""');
    expect(plain(api.writeCompanion(t.s.host.companion))).toBe(plain(text));
  });
});

/** The companion in a ship's file less what only a save writes down: which picture each slot held (companion/shown.rs). */
const lessShown = (text: string): string => {
  expect(text).toMatch(/\n {4}"shown": \{/);
  return text.replace(/\n {4}"shown": \{[^}]*\},/, '');
};

describe('files another program changes between the start of a save and its writes', () => {
  /** `spoil` runs once the page has begun the save, before main writes. */
  const before = (spoil: () => void): void => {
    const write = t.bridge.write.bind(t.bridge);
    t.bridge.write = (...a: Parameters<typeof write>) => (spoil(), write(...a));
  };

  it('a layer stays theirs and ours goes beside it; a picture stays; the companion is ours', async () => {
    await change();
    before(() => {
      writeFileSync(at(B), picture(80));
      writeFileSync(at('textures/plate.png'), picture(81));
      writeFileSync(comp(), '{"theirs": 1}');
    });
    expect(await t.s.save()).toBe(true);
    expect(new Uint8Array(readFileSync(at(B)))).toEqual(picture(80));
    expect(new Uint8Array(readFileSync(at('textures/plate.png')))).toEqual(picture(81));
    expect(layersOf(t.s.host)[1]!.file).toBe('textures/Plate-layer-2 2.png');
    expect(lessShown(textInside(ship())!)).toBe(api.writeCompanion(t.s.host.companion));
    expect(pixelsOf((await fresh()).s.host)).toEqual(picture(2));
  });

  it('the design itself: nothing is written, and the save is over in the worker', async () => {
    await change();
    const theirs = plated(32).bytes, layer = readFileSync(at(B));
    before(() => writeFileSync(ship(), theirs));
    t.bridge.answers.push(2);
    expect(await t.s.save()).toBe(false);
    expect(new Uint8Array(readFileSync(ship()))).toEqual(theirs);
    expect(readFileSync(at(B))).toEqual(layer);
    expect([t.s.dirty, underWay(t)]).toEqual([true, 0]);
  });
});

it("a companion that couldn't be read stays as it is through a save, and none goes along to another folder", async () => {
  const bad = '{ not json';
  writeFileSync(at('Odd.SoH'), plated().bytes);
  writeFileSync(at('Odd.drydock.json'), bad);
  const x = await main.tab(at('Odd.SoH'));
  await x.s.host.edit('Part', [api.addPartOfType('Mesh', { faces: api.box([9, 0, 0], [12, 4, 4]) })]);
  // Fixed by hand meanwhile: still not ours to write.
  writeFileSync(at('Odd.drydock.json'), '{"drydock": 1}');
  expect(await x.s.save()).toBe(true);
  expect(readFileSync(at('Odd.drydock.json'), 'utf8')).toBe('{"drydock": 1}');
  expect(raw(new Uint8Array(readFileSync(at('Odd.SoH'))))).toBe(shown(x));
  mkdirSync(at('b'));
  main.saveAs.push(at('b/Odd.SoH'));
  expect(await x.s.saveAs()).toBe(true);
  expect(existsSync(at('b/Odd.drydock.json'))).toBe(false);
  expect(underWay(x)).toBe(0);
});

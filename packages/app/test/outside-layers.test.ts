// SPDX-License-Identifier: MIT
// A layer's file saved by another program, from the disk to the Layers list and back (Surface C Task 18): main's own
// handlers and folder watch, the page's session and its document worker, and the Surface tab's side of layers over them.
// The other program is this test, writing real files.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { outsideBanner } from '../src/renderer/outside-banner';
import { PaintScreen } from '../src/renderer/surface/paint/paint-screen';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { settle } from './helpers/loop-host';
import { layersOf, paint, paintedOf, picture, pixelsOf, plated, sheetOf, startLayers } from './helpers/paint';
import { realMain, type RealMain, type Tab } from './helpers/real-main';

vi.mock('../src/renderer/icons', () => ({
  icon: (name: string) => Object.assign(new FakeEl('svg'), { dataset: { icon: name } }),
}));

const t = TEXT.surface.paint.outside;
const [A, B] = ['textures/Plate-layer-1.png', 'textures/Plate-layer-2.png'];

let dom: ReturnType<typeof installFakeDom>;
let base: string, dir: string;
let main: RealMain, tab: Tab;
let screen: PaintScreen | null = null;
const at = (f: string): string => join(dir, f);
const until = async (ok: () => boolean, say: () => unknown): Promise<void> => {
  await vi.waitFor(() => expect(ok(), JSON.stringify(say())).toBe(true), { timeout: 12_000, interval: 20 });
  await settle();
};
/** Saves as image programs do, through a temporary file and a rename. */
const save = (file: string, png: Uint8Array): void => {
  writeFileSync(at(`${file}.tmp`), png);
  renameSync(at(`${file}.tmp`), at(file));
};

beforeEach(async () => {
  dom = installFakeDom();
  // An open menu listens on the window for a click elsewhere.
  Object.assign(globalThis.window, { addEventListener: () => undefined, removeEventListener: () => undefined });
  base = mkdtempSync(join(tmpdir(), 'drydock-outside-layers-'));
  dir = join(base, 'project');
  mkdirSync(at('textures'), { recursive: true });
  const p = plated();
  writeFileSync(at('Ship.SoH'), p.bytes);
  writeFileSync(at('Ship.drydock.json'), p.text);
  writeFileSync(at('textures/plate.png'), p.source);
  const first = realMain(dir, join(base, 'settings-first'));
  const x = await first.tab(at('Ship.SoH'));
  await startLayers(x.s.host);
  expect(await x.s.save()).toBe(true);
  first.h.removeTab(x.id);
  main = realMain(dir, join(base, 'settings'), { realWatch: true });
  tab = await main.tab(at('Ship.SoH'));
  await settle();
  // The system's watch takes a moment to start, as in outside-edits.test.ts.
  await new Promise((r) => setTimeout(r, 400));
});
afterEach(async () => {
  screen?.dispose();
  screen = null;
  main.h.removeTab(tab.id);
  await new Promise((r) => setTimeout(r, 20));
  rmSync(base, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
  dom.restore();
});

/** The Surface tab's layers and the window's bar, over the tab's session. */
function shown() {
  const said: string[] = [];
  const body = new FakeEl('div');
  const id = paintedOf(tab.s.host).id;
  const s = (screen = new PaintScreen({
    host: () => tab.s.host, session: tab.s, body: body as never,
    status: (text) => void (text && said.push(text)),
    chosen: () => id, choose: () => undefined, onChosen: () => () => undefined, sources: async () => ({}),
    redraw: () => undefined, afterDraw: (run) => run(), shown: () => true, onShown: () => () => undefined, refreshHeader: () => undefined, rowsChanged: () => undefined,
    ask: async () => 0, pick: async () => ({ ok: false, reason: 'cancelled' }), save: async (name) => ({ ok: true, name }),
  }));
  tab.s.host.onChange(() => s.hostChanged());
  const bar = { bar: new FakeEl('div'), text: new FakeEl('span'), buttons: new FakeEl('span') };
  outsideBanner(bar as never, tab.s, (text) => void said.push(text));
  /** The mark on layer `name`'s row, or null. */
  const mark = (name: string): FakeEl | null => {
    const row = body.querySelectorAll('.ly-row').find((r) => r.querySelector('.ly-name')!.textContent === name)!;
    const w = row.querySelector('.ly-warn')!;
    return w.hidden ? null : w;
  };
  /** Clicks the mark and picks `a` in its menu. */
  const answer = (name: string, a: string): void => {
    (mark(name) as unknown as { onclick(e: unknown): void }).onclick({ stopPropagation: () => undefined, clientX: 0, clientY: 0 });
    body.querySelector('.floating-menu')!.querySelector(`[data-id="${a}"]`)!.click();
  };
  return { s, id, said, bar, mark, answer };
}

describe('a layer file another program saves, in the Layers list', () => {
  it("changed here too: the row says so, Use the file on the row loads it, and undo brings the user's picture back", async () => {
    const x = shown();
    const host = tab.s.host;
    await paint(host, picture(2));
    const mine = [pixelsOf(host), sheetOf(host)];
    expect(x.mark('Paint')).toBeNull();
    save(B, picture(5));
    await until(() => x.mark('Paint') !== null, () => tab.s.outsideEdits());
    // The row in a few words; the bar, the row's tooltip and the texture's row with the question whole; nothing loaded.
    expect(x.mark('Paint')!.textContent).toBe(TEXT.surface.layers.outside.conflict);
    expect([x.mark('Paint')!.title, x.bar.text.textContent, x.s.rowNote(x.id)!.text]).toEqual(Array(3).fill(t.conflict(B, t.layer('Paint', 'Plate'))));
    expect(x.mark('Plate')).toBeNull();
    expect([pixelsOf(host), sheetOf(host)]).toEqual(mine);
    x.answer('Paint', 'use');
    await until(() => tab.s.outsideEdits().length === 0, () => [tab.s.outsideEdits(), x.said]);
    expect(pixelsOf(host)).toEqual(picture(5));
    // Answered on the row, it is gone from the bar, the row and the texture's row.
    expect([x.bar.bar.hidden, x.mark('Paint'), x.s.rowNote(x.id), x.said]).toEqual([true, null, null, []]);
    await host.undo();
    expect([pixelsOf(host), sheetOf(host)]).toEqual(mine);
  });

  it('two files wait: each row has its own mark, and the second is answered on its row while the bar still shows the first', async () => {
    const x = shown();
    const host = tab.s.host;
    await paint(host, picture(2));
    await paint(host, picture(3), 0);
    save(A, picture(6));
    await until(() => x.mark('Plate') !== null, () => tab.s.outsideEdits());
    save(B, picture(5));
    await until(() => x.mark('Paint') !== null, () => tab.s.outsideEdits());
    expect(x.bar.text.textContent).toBe(`${t.conflict(A, t.layer('Plate', 'Plate'))} (${t.more(1)})`);
    x.answer('Paint', 'keep');
    await until(() => tab.s.outsideEdits().length === 1, () => tab.s.outsideEdits());
    expect([x.mark('Paint'), x.mark('Plate')?.textContent, x.bar.text.textContent]).toEqual([null, TEXT.surface.layers.outside.conflict, t.conflict(A, t.layer('Plate', 'Plate'))]);
    expect(pixelsOf(host)).toEqual(picture(2));
    // Keep mine: the save leaves the other program's file and gives the layer one of its own.
    expect(await tab.s.save()).toBe(true);
    expect(new Uint8Array(readFileSync(at(B)))).toEqual(picture(5));
    const own = layersOf(host)[1]!.file!;
    expect([own === B, existsSync(at(own))]).toEqual([false, true]);
  });

  it('untouched here: it comes in by itself with no mark, and a copy of the layer stays as it was', async () => {
    const x = shown();
    const host = tab.s.host;
    const before = pixelsOf(host);
    // A copy shares the pixels, not the file.
    await x.s.panel.run('duplicate');
    expect(layersOf(host).map((l) => l.name)).toEqual(['Plate', 'Paint', 'Paint copy']);
    save(B, picture(7));
    await until(() => Buffer.from(pixelsOf(host)!).equals(picture(7)), () => [tab.s.outsideEdits(), tab.said]);
    expect(pixelsOf(host, 2)).toEqual(before);
    expect([x.mark('Paint'), x.mark('Paint copy'), x.bar.bar.hidden]).toEqual([null, null, true]);
  });
});

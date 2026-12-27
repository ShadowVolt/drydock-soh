// SPDX-License-Identifier: MIT
// The built app end to end: open a design from the command line, move a part, undo it, save, notice an outside
// change, follow a move off the canvas, let Claude Code's launcher read the selection and the camera, share one undo
// history between Claude and the user, and keep unsaved work through a crashed page. Needs dist/ built first (`npm run build`, or dist:linux on the box).
import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, statSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { crc32, deflateSync } from 'node:zlib';
import type { WebContents } from 'electron';
import { _electron as electron, type ElectronApplication, type Page } from 'playwright';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { FEET_PER_METER } from '../../src/renderer/core-root';
import { CHANNELS } from '../../src/shared/ipc';
import { ownBox } from '../../src/renderer/view/part-rows';
import { forgetPartNames, partWords } from '../../src/renderer/view/part-names';
import { TEXT } from '../../src/shared/text';
import type { Question } from '../../src/shared/question';
import { effectiveKeymap, KEYMAP, withKeys, type KeyOverride } from '../../src/shared/keys';
import { sampleBytes } from '../helpers/sample';
import { hideWindows } from './hidden';
import { killTree, settledElectrons } from './leftover';
import { readPng } from '../helpers/png';
import { textInside } from '../helpers/inside';
import { splitSoh } from '../../../tools/src/companion-inside';
// Test-only deep import: a coloured PNG for a palette slot (setPaletteSlot checks it).
import { encodePng, encodePngRgba } from '../../../../tools/test/png';
// Test-only deep imports: a turret with every piece, as the game's designer stores one (the api builds its Base alone).
import { boxFaces, decodeTurret, encodeTurret, type TurretBody } from '../../../../tools/test/parts';
import { budgetOf, budgetText, grouped } from '../../src/renderer/status-budget';
import * as THREE from 'three';
import { applyOrbit, frame, namedView, type Orbit } from '../../src/renderer/view/camera-math';
import { gizmoSize, horizonTextPx } from '../../src/renderer/view/axis-gizmo';
import { HIT_PX, handleAt, layoutHandles, toSegment } from '../../src/renderer/view/handles';
import { plateAt } from '../../src/renderer/model/hull-tools';
import { storedOptions } from '../../src/renderer/model/stored-state';
import { startRightWidth } from '../../src/renderer/model/model-workspace';
import { formatLength } from '../../src/renderer/units';
import { shownFolder } from '../../src/main/recent-files';
import { drawnParts } from '../../src/renderer/view/ship-scene';
import { compareFaceColours, designerOnlyProblems, fromWire, gpuEligible, gpuFloor, runGpuProbes, stateFloor, type ViewFaceColour } from '../../src/shared/face-parity';
// window.drydockTest's type (DRYDOCK_TEST_HOOKS=1): page code in the parity cases reaches it.
import type {} from '../../src/renderer/test-hooks';
import { smokeCoverDesign } from '../helpers/parity-designs';
import { FakeHook } from '../helpers/fake-hook';
import { STATUS_EVERY_MS } from '../../src/main/library/status';
// Test-only deep import: the refusal render_view gives while the tab's view is cut.
import { TAB_CUT_REFUSAL } from '../../../tools/src/tools/see';

declare global {
  /**
   * In app.evaluate (main), put there by launch: the design pages' webContents, oldest first. Each tab's design page is
   * a view under its window's tab strip, so a window's own webContents is the strip's page, not the design's.
   */
  var designPages: () => WebContents[];
}

/** The app exits on its own when this test process is gone (src/main/test-watch.ts). */
const WATCH = String(process.pid);
const appDir = fileURLToPath(new URL('../..', import.meta.url));
const LAUNCHER = join(appDir, 'dist', 'launcher', 'drydock-mcp-app.cjs');

/** The text of a tool call's answer. */
const textOf = (r: unknown): string =>
  ((r as { content?: { type: string; text?: string }[] }).content ?? []).map((c) => (c.type === 'text' ? c.text ?? '' : '')).join('\n');

/** Every corner's x of the design's Hull parts, in file order. */
function hullXs(bytes: Uint8Array): number[] {
  const d = api.loadDesign(bytes);
  const xs: number[] = [];
  for (const p of d.parts) {
    if (api.partTypeName(p.type) !== 'Hull') continue;
    for (const f of api.shownFaces(d, p.id)?.faces ?? []) for (const t of f.tris) for (const c of t) xs.push(c.pos[0]);
  }
  return xs;
}

/** Every corner's coordinate `axis` of the design's Hull parts, in file order. */
function hullCoords(bytes: Uint8Array, axis: 0 | 1 | 2): number[] {
  const d = api.loadDesign(bytes);
  const out: number[] = [];
  for (const p of d.parts) {
    if (api.partTypeName(p.type) !== 'Hull') continue;
    for (const f of api.shownFaces(d, p.id)?.faces ?? []) for (const t of f.tris) for (const c of t) out.push(c.pos[axis]);
  }
  return out;
}

/**
 * The Undo item's label as the menu would show it for the app's first design page (or design page `n`, oldest first):
 * "Undo" alone when there is nothing to take back. Read from the last document state the page sent main (recorded by
 * launch), not from the application menu: main rebuilds the menu only for the focused window, and a desktop in use
 * while the tests run takes the focus away.
 */
const undoLabelOf = (app: ElectronApplication, n = 0): Promise<string | null> =>
  app.evaluate((_e, t) => {
    const w = designPages()[t.n];
    const labels = (globalThis as { undoLabels?: Record<number, string | null> }).undoLabels ?? {};
    if (!w || !(w.id in labels)) return 'no document state from the page yet';
    const label = labels[w.id];
    return label == null ? t.undo : `${t.undoPrefix}${label}`;
  }, { undo: TEXT.menu.undo, undoPrefix: TEXT.menu.undoThis(''), n });

/**
 * Proves no edit is still on its way: a keyed move and its undo go through the same port after anything posted
 * before, so once the Undo item reads plain "Undo" again (or `after`, the step left under it), an earlier edit would
 * have shown as a second step. `n` is the tab's page, as undoLabelOf counts them.
 */
async function noStepLeft(win: Page, app: ElectronApplication, n = 0, after: string = TEXT.menu.undo): Promise<void> {
  for (const k of ['g', 'x', '1', 'Enter']) await win.keyboard.press(k);
  await expect.poll(() => undoLabelOf(app, n), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
  await win.keyboard.press('Control+Z');
  await expect.poll(() => undoLabelOf(app, n), { timeout: 10_000 }).toBe(after);
}

/** The point 0.7 of the way along the X arrow, in page pixels, and the arrow's way on screen; null with no handles. */
async function onXArrow(win: Page): Promise<{ at: [number, number]; way: [number, number] } | null> {
  const raw = await win.evaluate(() => document.getElementById('view')?.dataset.handles);
  const box = await win.locator('#view canvas').boundingBox();
  if (!raw || !box) return null;
  const l = JSON.parse(raw) as { pivot: [number, number]; ends: [number, number][] };
  const [px, py] = l.pivot;
  const [ex, ey] = l.ends[0]!;
  const len = Math.hypot(ex - px, ey - py);
  expect(len, 'the X arrow faces the camera in the opening view').toBeGreaterThan(30);
  const way: [number, number] = [(ex - px) / len, (ey - py) / len];
  return { at: [box.x + px + way[0] * len * 0.7, box.y + py + way[1] * len * 0.7], way };
}

// ------------------------------------------------------------------ edit mode helpers

/** A 16-point round section of radius `r`, its points half a step off the axes, so none sits exactly on the silhouette of the side view. */
const roundSection = (r: number): [number, number][] =>
  Array.from({ length: 16 }, (_, i) => [r * Math.cos((2 * Math.PI * (i + 0.5)) / 16), r * Math.sin((2 * Math.PI * (i + 0.5)) / 16)]);
/** A tube along y from 0 to 20 ft, 5 ft round, open at both ends: 16 four-sided faces, 32 points. Its point (u, v) is at z = u, x = v. */
const TUBE: api.SectionLoftSpec = {
  frames: [
    { origin: [0, 0, 0], u: [0, 0, 1], v: [1, 0, 0], profile: roundSection(5) },
    { origin: [0, 20, 0], u: [0, 0, 1], v: [1, 0, 0], profile: roundSection(5) },
  ],
  caps: 'none',
};
/**
 * The same tube with six stations, 4 ft apart: 96 points. Seen from +x, each station's top two points share a place
 * on screen in an orthographic view (the profile's flat top and bottom), and so do its near and far points at both
 * open ends, where the far ones sit right on the outline.
 */
const TUBE6: api.SectionLoftSpec = {
  frames: Array.from({ length: 6 }, (_, k) => ({ origin: [0, 4 * k, 0] as api.Vec3, u: [0, 0, 1] as api.Vec3, v: [1, 0, 0] as api.Vec3, profile: roundSection(5) })),
  caps: 'none',
};

/**
 * Turns the view with `view`'s key, fits it (Home) and waits for the camera to ease to its place: until `point` projects
 * to the same pixel on two reads. `canvas` is the view's box; the pointer waits at its corner so no click lands.
 */
async function settleView(win: Page, canvas: { x: number; y: number }, view: string, point: readonly [number, number, number]): Promise<void> {
  await win.mouse.move(canvas.x + 10, canvas.y + 10);
  await win.keyboard.press(view);
  await win.keyboard.press('Home');
  let last = '';
  await expect.poll(async () => {
    const now = JSON.stringify(await win.evaluate((p) => window.drydockTest!.project(p), point as [number, number, number]));
    const still = now === last;
    last = now;
    return still;
  }, { timeout: 10_000, interval: 100 }).toBe(true);
}


/**
 * Where world points fall on the page in the right-hand view after Home, worked out as the view does (camera-math's
 * frame and namedView, applied to a three.js camera): the design's parts frame the view, then Numpad 3 turns it (or
 * Numpad 7, for `view` 'top').
 */
async function rightViewProjector(win: Page, faces: readonly api.Face[], view: 'right' | 'top' | 'left' = 'right'): Promise<(p: readonly number[]) => [number, number]> {
  const box = await win.locator('#view canvas').boundingBox();
  if (!box) throw new Error('the view has no canvas');
  const lo = [Infinity, Infinity, Infinity];
  const hi = [-Infinity, -Infinity, -Infinity];
  for (const f of faces) for (const t of f.tris) for (const c of t) for (let k = 0; k < 3; k++) {
    // The drawn buffer holds 32-bit floats, so the box the view frames on is made of those.
    const x = Math.fround(c.pos[k]!);
    lo[k] = Math.min(lo[k]!, x);
    hi[k] = Math.max(hi[k]!, x);
  }
  const aspect = box.width / box.height;
  const start: Orbit = { target: [0, 0, 0], distance: 60, yaw: 0.6, pitch: 0.35, ortho: false };
  const o = namedView(frame(start, { min: lo as unknown as api.Vec3, max: hi as unknown as api.Vec3 }, aspect), view);
  const cam = new THREE.PerspectiveCamera();
  applyOrbit(cam, o, aspect);
  return (p) => {
    const v = new THREE.Vector3(p[0], p[1], p[2]).project(cam);
    return [box.x + ((v.x + 1) / 2) * box.width, box.y + ((1 - v.y) / 2) * box.height];
  };
}

/** What a design's file holds, whoever packed it: the worker's core and a test's own have a compressor each, so their files differ in bytes alone. */
const contents = (file: Uint8Array): Buffer => Buffer.from(api.saveDesign(api.loadDesign(new Uint8Array(file)), 1));

/** Saves with Ctrl+S and gives the file's bytes once they have changed. */
async function savedBytes(win: Page, path: string): Promise<Uint8Array> {
  const before = readFileSync(path);
  await win.keyboard.press('Control+S');
  await expect.poll(() => !readFileSync(path).equals(before), { timeout: 10_000 }).toBe(true);
  return readFileSync(path);
}

/** Waits for the page's next frame: a pointer move reaches the page with it, while a key press arrives at once. */
const nextFrame = (win: Page): Promise<void> => win.evaluate(() => new Promise<void>((r) => requestAnimationFrame(() => requestAnimationFrame(() => r()))));

/** The view's edit-mode state as the page shows it (#view's data-edit), or null in object mode. */
const editState = (win: Page): Promise<{ part: number; mode: string; picked: number; drawn: { points: number; edges: number; faces: number } } | null> =>
  win.evaluate(() => {
    const raw = document.getElementById('view')?.dataset.edit;
    return raw ? JSON.parse(raw) : null;
  });

/** Folder removal that waits out files an exiting app still holds for a moment (Windows). */
const RM = { recursive: true, force: true, maxRetries: 10, retryDelay: 200 } as const;

/**
 * A test's `finally`: runs each clean-up step in turn, and logs a step that fails (a folder an exiting app still holds
 * on Windows, say) instead of throwing. An error thrown from a `finally` would replace the test body's own, so a failed
 * body and a clean one would look the same; this way the body's result stands. The afterEach still finds an app left
 * running.
 */
async function cleanUp(...steps: (() => unknown)[]): Promise<void> {
  for (const step of steps) {
    try {
      await step();
    } catch (e) {
      console.warn(`a clean-up step failed; the test's own result stands: ${e instanceof Error ? e.message : String(e)}`);
    }
  }
}

/** A noisy RGB PNG `px` pixels square: it hardly compresses, so a design holding it is large. */
function noisePng(px: number): Uint8Array {
  const chunk = (type: string, body: Buffer): Buffer => {
    const head = Buffer.alloc(8);
    head.writeUInt32BE(body.length, 0);
    head.write(type, 4, 'latin1');
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), body])), 0);
    return Buffer.concat([head, body, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(px, 0);
  ihdr.writeUInt32BE(px, 4);
  ihdr.set([8, 2, 0, 0, 0], 8); // 8-bit RGB
  const raw = Buffer.alloc((px * 3 + 1) * px); // filter byte 0 on each row
  let s = 0x2545f491;
  for (let i = 0; i < raw.length; i++) {
    if (i % (px * 3 + 1) === 0) continue;
    s ^= s << 13;
    s ^= s >>> 17;
    s ^= s << 5;
    raw[i] = s & 0xff;
  }
  const png = Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
  return new Uint8Array(png);
}

/** A one-colour RGB PNG `w` × `h` pixels: it compresses to almost nothing, however big it is. */
function flatPng(w: number, h: number, grey = 90): Uint8Array {
  const chunk = (type: string, body: Buffer): Buffer => {
    const head = Buffer.alloc(8);
    head.writeUInt32BE(body.length, 0);
    head.write(type, 4, 'latin1');
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), body])), 0);
    return Buffer.concat([head, body, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr.set([8, 2, 0, 0, 0], 8); // 8-bit RGB
  const raw = Buffer.alloc((w * 3 + 1) * h, grey); // grey 90 by default; each row's first byte is its filter, set to 0 below
  for (let y = 0; y < h; y++) raw[y * (w * 3 + 1)] = 0;
  const png = Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
  return new Uint8Array(png);
}

/**
 * How a test answers main's questions (Task 12): it sets answerQuestion in main, which gets each question as the app's
 * dialog asks it (Electron's defaults filled in: shared/question.ts) and the id of the window it is over (null for
 * none), and gives the index of the button to press. launch() presses that button in the app's own dialog, and gives
 * the same answer from the native box when that asks instead. With none set, a question stays up, as a real one would.
 */
type Answering = { answerQuestion?: (opts: Question, win: number | null) => number };

/** Turns the Surface tab on show to `half`, with the UV editor shut as Materials starts: each test opens it by the UVs button. */
async function surfaceHalf(win: Page, half: 'materials' | 'detailing'): Promise<void> {
  await win.locator(`#model-header [data-job="${half}"]`).click();
  const uvs = win.locator('#surface-header [data-action="uvs"]');
  if ((await uvs.getAttribute('aria-pressed')) === 'true') await uvs.click();
}

/** The line the document worker writes, with DRYDOCK_CHECK_BUFFERS=1, for an event holding views into larger buffers. */
const GUARD_LINE = 'holds views into larger buffers';
/** Everything the running test's apps wrote to stdout and stderr: main's own output and the worker threads'. */
let appOutput = '';
/** Each app's process, asked for while it runs: Playwright's process() throws once it has lost the app. */
const processOf = new WeakMap<ElectronApplication, ChildProcess>();

/**
 * electron.launch with the buffer guard on, keeping the app's output for the check after each test. An app started with
 * no file opens an empty window (no tab, the empty pane); launch makes its first tab with the pane's New Design, as the
 * older cases expect one, unless `opts.empty` asks for the empty window.
 */
async function launch(o: NonNullable<Parameters<typeof electron.launch>[0]>, opts: { empty?: boolean } = {}): Promise<ElectronApplication> {
  startedWith = o.args?.find((x) => x.endsWith('.SoH')) ?? null;
  const a = await electron.launch({ ...o, env: { ...o.env, DRYDOCK_CHECK_BUFFERS: '1' } });
  await hideWindows(a);
  // Each document state the page sends main, kept per window for undoLabelOf; main's own handler still gets it.
  await a.evaluate(({ ipcMain, webContents }, channel) => {
    globalThis.designPages = () =>
      webContents
        .getAllWebContents()
        .filter((w) => w.getURL().endsWith('index.html'))
        .sort((x, y) => x.id - y.id);
    const g = globalThis as { undoLabels?: Record<number, string | null> };
    g.undoLabels = {};
    ipcMain.on(channel, (e, st: unknown) => {
      if (st !== null && typeof st === 'object') g.undoLabels![e.sender.id] = (st as { undoLabel?: string | null }).undoLabel ?? null;
    });
  }, CHANNELS.setDocumentState);
  // Main's questions, answered by the test's answerQuestion (Answering): the button it names is clicked in the app's
  // dialog (question.html, its page polled until it shows the question), or the native box gives its index.
  await a.evaluate(({ app: electronApp, BrowserWindow, dialog }, ok) => {
    const g = globalThis as Answering;
    const native = dialog.showMessageBox.bind(dialog);
    dialog.showMessageBox = (async (...args: unknown[]) => {
      if (!g.answerQuestion) return (native as (...x: unknown[]) => Promise<Electron.MessageBoxReturnValue>)(...args);
      const opts = (args.length > 1 ? args[1] : args[0]) as Electron.MessageBoxOptions;
      const win = args.length > 1 ? ((args[0] as { id?: number } | null)?.id ?? null) : null;
      const buttons = opts.buttons?.length ? opts.buttons : [ok];
      const cancelId = opts.cancelId ?? 0;
      return { response: g.answerQuestion({ type: opts.type ?? 'none', message: opts.message, buttons, defaultId: opts.defaultId ?? 0, cancelId, ...(opts.detail === undefined ? {} : { detail: opts.detail }) }, win), checkboxChecked: false };
    }) as unknown as typeof dialog.showMessageBox;
    electronApp.on('web-contents-created', (_e, wc) => {
      wc.once('did-finish-load', () => {
        if (!wc.getURL().endsWith('question.html')) return;
        // One question a page, so one answer: on a busy PC a look can still be on its way as the next one goes.
        let answered = false;
        const poll = setInterval(() => {
          if (wc.isDestroyed()) return clearInterval(poll);
          if (!g.answerQuestion) return;
          void wc
            .executeJavaScript('window.drydockQuestion.asked()')
            .then((q: Question | null) => {
              if (q === null || answered || wc.isDestroyed() || !g.answerQuestion) return;
              answered = true;
              clearInterval(poll);
              const over = BrowserWindow.getAllWindows().find((w) => w.contentView.children.some((v) => (v as { webContents?: { id: number } }).webContents?.id === wc.id));
              const n = g.answerQuestion(q, over?.id ?? null);
              return wc.executeJavaScript(`document.querySelector('#buttons button[data-index="${n}"]').click()`);
            })
            .catch(() => undefined);
        }, 50);
      });
    });
  }, TEXT.buttons.ok);
  const keep = (b: Buffer): void => void (appOutput += b.toString('utf8'));
  a.process().stdout?.on('data', keep);
  a.process().stderr?.on('data', keep);
  // How an app went that nobody ended: a crash has a code or a signal and no quit before it; a quit says who asked, by its events' order.
  const began = Date.now();
  const note = (what: string): void => void (appOutput += `\n(${((Date.now() - began) / 1000).toFixed(1)} s: ${what})\n`);
  const p = a.process();
  processOf.set(a, p);
  p.once('exit', (code, signal) => note(`the app's process ended: code ${code}, signal ${signal}`));
  a.once('close', () => note(`Playwright lost the app; its process: code ${p.exitCode}, signal ${p.signalCode}`));
  await a.evaluate(({ app: electronApp }) => {
    const say = (what: string) => (): void => console.log(`(main: ${what})`);
    for (const e of ['before-quit', 'will-quit', 'quit', 'window-all-closed']) electronApp.on(e as 'quit', say(e));
    electronApp.on('web-contents-created', (_e, wc) => {
      const id = wc.id;
      wc.once('destroyed', say(`page ${id} destroyed`));
    });
    electronApp.on('render-process-gone', (_e, wc, d) => console.log(`(main: page ${wc.id} gone: ${d.reason}, ${d.exitCode})`));
    electronApp.on('child-process-gone', (_e, d) => console.log(`(main: ${d.type} process gone: ${d.reason}, ${d.exitCode})`));
    process.on('exit', (c) => console.log(`(main: exit ${c})`));
  });
  if (!opts.empty) await firstTab(a);
  return a;
}

/** Waits for the first window to show a tab or its empty pane; on the pane, presses New Design and waits for the tab. */
async function firstTab(a: ElectronApplication): Promise<void> {
  let shows: string | null = null;
  await expect
    .poll(
      async () =>
        (shows = await a.evaluate(({ BrowserWindow }) => {
          const w = BrowserWindow.getAllWindows()[0];
          if (!w) return null;
          if (w.contentView.children.length > 0) return 'tab';
          if (w.webContents.isLoading()) return null;
          return w.webContents.executeJavaScript(`document.getElementById('empty')?.hidden === false ? 'empty' : null`).catch(() => null) as Promise<string | null>;
        })),
      { timeout: 30_000 },
    )
    .not.toBeNull();
  if (shows !== 'empty') return;
  await a.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.webContents.executeJavaScript('window.drydockShell.newDesign()'));
  await expect.poll(() => a.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.contentView.children.length), { timeout: 30_000 }).toBe(1);
}

/**
 * Tab `n`'s design page (0 the first made), once it has loaded. Playwright lists each tab's view as a page; main marks
 * the one it means (by its webContents id, through designPages), so the right one is found whatever order they are
 * listed in. A page reloaded since loses the mark: ask again.
 */
async function designPage(a: ElectronApplication, n = 0): Promise<Page> {
  let found: Page | undefined;
  await expect
    .poll(
      async () => {
        const id = await a.evaluate((_e, i) => {
          const wc = designPages()[i];
          if (!wc || wc.isLoading()) return null;
          return wc.executeJavaScript(`window.smokeTab = ${wc.id}`).catch(() => null);
        }, n);
        if (id === null) return false;
        for (const p of a.windows()) {
          if (!p.url().endsWith('index.html')) continue;
          if ((await p.evaluate(() => (window as { smokeTab?: number }).smokeTab).catch(() => undefined)) === id) found = p;
        }
        return found !== undefined;
      },
      { timeout: 30_000 },
    )
    .toBe(true);
  return found!;
}

/** `s` with its RegExp characters escaped, to match TEXT's words as they are. */
const esc = (s: string): string => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/**
 * Part `id`'s name as the parts list has it now: what it is and where ("Hull, center"), with no part number, which shows only
 * with Show Game Parts on (renderer/view/part-names.ts; outliner-rows.test.ts holds the words).
 */
async function named(win: Page, id: number): Promise<string> {
  const row = win.locator(`#outliner .ol-row[data-part="${id}"] .ol-name`);
  await row.waitFor({ state: 'attached', timeout: 10_000 });
  return (await row.textContent())!;
}

/** The design file the app was started with last, for namedIn. */
let startedWith: string | null = null;
/** Part `id`'s name worked out from the file the app was started with: for a list too long to have the part's row drawn. */
function namedIn(id: number): string {
  const bytes = readFileSync(startedWith!), beside = startedWith!.replace(/\.SoH$/, '.drydock.json');
  const text = textInside(startedWith!) ?? (existsSync(beside) ? readFileSync(beside, 'utf8') : null);
  forgetPartNames();
  return partWords(api.loadDesign(bytes), text === null ? api.EMPTY_COMPANION : (api.readCompanion(text).companion as api.Companion), id)!;
}
/** Scrolls the parts list until part `id`'s row is drawn: a search by a name finds its namesakes too, more than a screen of them on a big ship. */
async function rowInSight(win: Page, id: number): Promise<void> {
  await expect
    .poll(
      () =>
        win.evaluate((n) => {
          if (document.querySelector(`#outliner .ol-row[data-part="${n}"]`)) return true;
          const list = document.querySelector<HTMLElement>('#outliner .ol-list')!;
          const was = list.scrollTop;
          list.scrollTop += list.clientHeight;
          if (list.scrollTop === was) list.scrollTop = 0;
          return false;
        }, id),
      { timeout: 30_000 },
    )
    .toBe(true);
}
/** What to type in the parts list's search for part `id`: its name's words. */
const searchFor = (id: number): string => namedIn(id).replace(/[,()]/g, ' ').replace(/ +/g, ' ').trim();

/** The status bar's words for several selected parts, whatever the count and the last part. */
const MANY_SELECTED = new RegExp(`^${esc(TEXT.status.selected(2, '@')).replace('2', '\\d+').replace('@', '.+')}$`);

const near = (a: readonly number[], b: readonly number[]): boolean =>
  a.length === b.length && a.every((v, i) => Math.abs(v - b[i]!) < 1e-6);

/**
 * Prints which path the view took: "render path: WebGL" or "render path: no WebGL". The box has no GPU, so there it
 * only reports (the page still works without WebGL); on Windows a missing WebGL fails the test.
 */
async function reportRenderPath(win: Page): Promise<void> {
  const path = await win.evaluate(() => document.querySelector<HTMLCanvasElement>('#view canvas')?.dataset.render ?? 'unknown');
  console.log(`render path: ${path === 'webgl' ? 'WebGL' : path === 'none' ? 'no WebGL' : 'unknown'}`);
  if (process.platform === 'win32') expect(path, 'WebGL did not start on Windows').toBe('webgl');
}

/** The GPU half runs only when asked (DRYDOCK_PARITY_GPU=1): the plan's closing pass and release checks turn it on. */
const PARITY_GPU = process.env.DRYDOCK_PARITY_GPU === '1';
/** How many faces a design's GPU half draws: a fixed set covering its looks (pickDesignProbes). */
const GPU_PROBES = 48;
/** The lit GPU pass: how many faces, and the fixed light factor they are drawn under in place of the view's lights. */
const GPU_LIT_PROBES = 300;
const GPU_LIGHT = 0.25;
/** A face's middle, its up component (z of its first triangle's normal) and its area measure, as a click in the view aims at it. */
function faceAims(d: api.Design, part: number): { i: number; mid: [number, number, number]; up: number; area: number }[] {
  return api.facesOf(d, part).map((f, i) => {
    const pts = f.tris.flat();
    const mid = [0, 1, 2].map((k) => pts.reduce((a, v) => a + v.pos[k]!, 0) / pts.length) as [number, number, number];
    const [a, b, c] = f.tris[0]!.map((v) => v.pos);
    const u = [b![0] - a![0], b![1] - a![1], b![2] - a![2]], w = [c![0] - a![0], c![1] - a![1], c![2] - a![2]];
    const n = [u[1]! * w[2]! - u[2]! * w[1]!, u[2]! * w[0]! - u[0]! * w[2]!, u[0]! * w[1]! - u[1]! * w[0]!];
    const len = Math.hypot(n[0]!, n[1]!, n[2]!);
    return { i, mid, up: len > 0 ? n[2]! / len : 0, area: len };
  });
}

/**
 * The far corner of everything the design holds: the largest x, y and z of every part's vertices. Test parts placed past
 * it in x and y sit where no part of the design can hide them from any view along an axis.
 */
function farCorner(d: api.Design): [number, number, number] {
  const max: [number, number, number] = [-Infinity, -Infinity, -Infinity];
  for (const p of d.parts) for (const f of api.facesOf(d, p.id)) for (const t of f.tris) for (const v of t) for (let k = 0; k < 3; k++) max[k] = Math.max(max[k]!, v.pos[k]!);
  return max;
}

/**
 * A Hull part of a shell-built ship that other parts cover, and one of its faces to click: a face square to an axis
 * (its normal within about 18 degrees of it) whose middle, seen along that axis from the side the face looks to, lies
 * behind another Hull part (`cover`, the nearest part in front of it: the shell) and in front of the rest of its own part. The face's
 * largest triangle's middle is the point to click (a quad's middle can miss a bent face). Null when the design has none.
 * Parts are tried biggest first, then their faces biggest first.
 */
function coveredHullFace(d: api.Design): { part: number; face: number; at: [number, number, number]; axis: 0 | 1 | 2; sign: 1 | -1; cover: number } | null {
  type Tri = { part: number; a: number[]; b: number[]; c: number[]; lo: number[]; hi: number[] };
  const tris: Tri[] = [];
  for (const p of d.parts) {
    for (const f of api.shownFaces(d, p.id)?.faces ?? []) {
      for (const t of f.tris) {
        const [a, b, c] = t.map((v) => [...v.pos]);
        tris.push({ part: p.id, a: a!, b: b!, c: c!, lo: [0, 1, 2].map((k) => Math.min(a![k]!, b![k]!, c![k]!)), hi: [0, 1, 2].map((k) => Math.max(a![k]!, b![k]!, c![k]!)) });
      }
    }
  }
  // Where the line along `axis` through `q` meets triangle `t`: its coordinate on that axis, or null when it misses.
  const meet = (t: Tri, q: readonly number[], axis: number): number | null => {
    const [u, v] = [0, 1, 2].filter((k) => k !== axis) as [number, number];
    if (q[u]! < t.lo[u]! || q[u]! > t.hi[u]! || q[v]! < t.lo[v]! || q[v]! > t.hi[v]!) return null;
    const d0 = (t.b[u]! - t.a[u]!) * (t.c[v]! - t.a[v]!) - (t.c[u]! - t.a[u]!) * (t.b[v]! - t.a[v]!);
    if (Math.abs(d0) < 1e-9) return null;
    const s1 = ((q[u]! - t.a[u]!) * (t.c[v]! - t.a[v]!) - (t.c[u]! - t.a[u]!) * (q[v]! - t.a[v]!)) / d0;
    const s2 = ((t.b[u]! - t.a[u]!) * (q[v]! - t.a[v]!) - (q[u]! - t.a[u]!) * (t.b[v]! - t.a[v]!)) / d0;
    if (s1 < 0 || s2 < 0 || s1 + s2 > 1) return null;
    return t.a[axis]! + s1 * (t.b[axis]! - t.a[axis]!) + s2 * (t.c[axis]! - t.a[axis]!);
  };
  const area = (f: Pick<api.Face, 'tris'>): number => f.tris.reduce((n, t) => {
    const [a, b, c] = t.map((v) => v.pos);
    const u = [b![0] - a![0], b![1] - a![1], b![2] - a![2]], w = [c![0] - a![0], c![1] - a![1], c![2] - a![2]];
    return n + Math.hypot(u[1]! * w[2]! - u[2]! * w[1]!, u[2]! * w[0]! - u[0]! * w[2]!, u[0]! * w[1]! - u[1]! * w[0]!) / 2;
  }, 0);
  const hulls = d.parts.filter((p) => api.partTypeName(p.type) === 'Hull').map((p) => ({ id: p.id, faces: api.facesOf(d, p.id) }));
  hulls.sort((x, y) => y.faces.reduce((n, f) => n + area(f), 0) - x.faces.reduce((n, f) => n + area(f), 0));
  for (const h of hulls) {
    const order = h.faces.map((f, i) => ({ f, i, a: area(f) })).filter((x) => x.a > 1).sort((x, y) => y.a - x.a);
    for (const { f, i } of order) {
      const big = [...f.tris].sort((x, y) => area({ tris: [y] }) - area({ tris: [x] }))[0]!;
      const [a, b, c] = big.map((v) => v.pos);
      const u = [b![0] - a![0], b![1] - a![1], b![2] - a![2]], w = [c![0] - a![0], c![1] - a![1], c![2] - a![2]];
      const n = [u[1]! * w[2]! - u[2]! * w[1]!, u[2]! * w[0]! - u[0]! * w[2]!, u[0]! * w[1]! - u[1]! * w[0]!];
      const len = Math.hypot(n[0]!, n[1]!, n[2]!);
      const axis = [0, 1, 2].sort((p, q) => Math.abs(n[q]!) - Math.abs(n[p]!))[0]! as 0 | 1 | 2;
      if (len === 0 || Math.abs(n[axis]!) / len < 0.95) continue;
      const sign = n[axis]! > 0 ? 1 : -1;
      const at = [0, 1, 2].map((k) => (a![k]! + b![k]! + c![k]!) / 3) as [number, number, number];
      let cover: { part: number; z: number } | null = null;
      let ownInFront = false;
      for (const t of tris) {
        const z = meet(t, at, axis);
        if (z === null || (z - at[axis]) * sign <= 0.01) continue;
        if (t.part === h.id) ownInFront = true;
        else if (cover === null || (z - cover.z) * sign > 0) cover = { part: t.part, z };
      }
      // The shell's case: the nearest part in front is another Hull part.
      if (cover && !ownInFront && api.partTypeName(api.getPart(d, cover.part)!.type) === 'Hull') return { part: h.id, face: i, at, axis, sign, cover: cover.part };
    }
  }
  return null;
}

/** Faces each design may skip for a probe UV that isn't finite: today's counts, as ceilings. */
const UV_CEILING: Readonly<Record<string, number>> = { 'parity-smoke': 0, Normandy: 12 };

/**
 * The parity check on the design `bytes` open in `win`. The state half, always: core's faceColours for every part the
 * view draws (drawnParts), read in this process, against the page's own state for each face once every texture has
 * landed; with floors (stateFloor: something compared, nothing reduced on Windows, UV skips within UV_CEILING), every
 * part the designer draws and the view leaves out named (designerOnlyProblems), and, where WebGL started, the live draw's programs checked against their materials. The GPU
 * half, only with DRYDOCK_PARITY_GPU=1 and WebGL: a fixed set of GPU_PROBES faces over the design, one per look first
 * (pickDesignProbes), each drawn alone and read back; a degenerate face's probe goes to another face of its look
 * (runGpuProbes); gpuFloor fails a run that read fewer colours than it sent, less the degenerate probes. Prints the counts and times; returns
 * the failure lines.
 */
async function parityOf(win: Page, name: string, bytes: Uint8Array, iconParts: 'drydock' | 'game' = 'drydock'): Promise<string[]> {
  const d = api.loadDesign(bytes);
  // The view has drawn the design (ShipScene.load draws every part at once, asking for every texture it needs), and every one of them has landed.
  await expect.poll(() => win.evaluate(() => window.drydockTest!.drawnParts().length > 0), { timeout: 60_000 }).toBe(true);
  await expect.poll(() => win.evaluate(() => window.drydockTest!.texturesPending()), { timeout: 60_000 }).toBe(0);
  const t0 = Date.now();
  const parts = drawnParts(d).map((p) => p.id);
  const core = new Map(parts.map((id) => [id, api.faceColours(d, id, { iconParts })] as const));
  const lines: string[] = [];
  for (const [id, c] of core) if (!c) lines.push(`${name} part ${id}: drawn viewport true, core false`);
  const jobs = parts.filter((id) => core.get(id)).map((id) => ({ part: id, uvs: core.get(id)!.map((c) => (c ? ([c.uv[0], c.uv[1]] as [number, number]) : null)) }));
  // Both ways as one string: Playwright passes tens of thousands of small objects about a hundred times slower. The
  // answer keeps non-finite numbers (toWire), which plain JSON would turn into null and a comparison into 0.
  const views = fromWire(await win.evaluate((text) => window.drydockTest!.viewFaceColoursWire(text), JSON.stringify(jobs))) as (ViewFaceColour | null)[][];
  let compared = 0;
  const skipped = { uv: 0, reduced: 0 };
  jobs.forEach((j, k) => {
    const r = compareFaceColours(name, j.part, core.get(j.part)!, views[k]!);
    compared += r.compared;
    skipped.uv += r.skipped.uv;
    skipped.reduced += r.skipped.reduced;
    lines.push(...r.mismatches);
  });
  lines.push(...stateFloor(name, { compared, skipped }, { windows: process.platform === 'win32', uvCeiling: UV_CEILING[name] ?? 0 }));
  const only = designerOnlyProblems(name, d, new Set(parts));
  lines.push(...only.lines);
  const live = await win.evaluate(() => window.drydockTest!.liveProgram());
  if (live) {
    lines.push(...live.problems.map((x) => `${name}: ${x}`));
    if (live.checked === 0) lines.push(`${name}: the live draw checked no material`);
  }
  console.log(
    `parity ${name}: state half ${parts.length} parts, compared ${compared}, skipped uv ${skipped.uv}, reduced ${skipped.reduced}; ` +
      `live programs ${live ? `${live.checked} checked, ${live.undrawn} not drawn` : 'not checked (no WebGL)'}; ` +
      `${lines.length} failures; ${Date.now() - t0} ms`,
  );
  const render = await win.evaluate(() => document.querySelector<HTMLCanvasElement>('#view canvas')?.dataset.render);
  if (!PARITY_GPU || render !== 'webgl') {
    console.log(`parity gpu: ${PARITY_GPU ? 'no WebGL' : 'off (DRYDOCK_PARITY_GPU=1 turns it on)'}, skipped`);
    return lines;
  }
  const t1 = Date.now();
  // Faces the view holds at a reduced level are left out: their level-0 texel isn't what the GPU holds.
  const reduced = new Set(jobs.flatMap((j, k) => views[k]!.flatMap((v, f) => (v?.texture && v.texture.level > 0 ? [`${j.part}:${f}`] : []))));
  const pool = jobs.map((j) => ({ part: j.part, core: core.get(j.part)!.map((c) => (c && reduced.has(`${j.part}:${c.face}`) ? null : c)) }));
  // A probe that comes back degenerate goes to another face of the same look, a few rounds at most (runGpuProbes).
  const run = await runGpuProbes(name, pool, GPU_PROBES, (js) => win.evaluate((x) => x.map((j) => window.drydockTest!.gpuFaceColours(j.part, j.probes)), js));
  lines.push(...run.mismatches, ...gpuFloor(name, run));
  console.log(`parity ${name}: gpu half compared ${run.compared} faces, read ${run.read} of ${run.sent} probes, ${run.replaced} degenerate replaced, ${run.thin} degenerate with no other face of their look; ${Date.now() - t1} ms`);
  // Again under a fixed light factor in place of the view's lights, against core's litFaceColour: the light combined
  // with self-illumination and glow as the game combines them (painted-material.ts).
  const t2 = Date.now();
  const lit = await runGpuProbes(name, pool, GPU_LIT_PROBES, (js) => win.evaluate(([x, light]) => x.map((j) => window.drydockTest!.gpuFaceColours(j.part, j.probes, light)), [js, GPU_LIGHT] as const), 4, GPU_LIGHT);
  const eligible = pool.reduce((n, p) => n + p.core.filter(gpuEligible).length, 0);
  lines.push(...lit.mismatches, ...gpuFloor(`${name} (lit)`, lit));
  if (lit.compared < Math.min(50, eligible)) lines.push(`${name}: the lit GPU pass compared ${lit.compared} faces, fewer than ${Math.min(50, eligible)}`);
  console.log(`parity ${name}: gpu lit compared ${lit.compared} faces at light ${GPU_LIGHT}, read ${lit.read} of ${lit.sent} probes, ${eligible} eligible; ${Date.now() - t2} ms`);
  return lines;
}

describe('the app', () => {
  let dir: string;
  let tmpSettings: string;
  let samplePath: string;
  let app: ElectronApplication | null = null;
  // The MCP client of the Claude test, here so the hooks can close it (and its launcher child) however the test ends.
  let client: Client | null = null;
  const sample = sampleBytes();
  // The sample as the app's Ctrl+S writes it, with the measured hull volume in its stored figure (Systems S1 3553dc32).
  const clean = contents(api.saveDesign(api.storeHullVolume(api.loadDesign(sample))));
  const otherBytes = api.saveDesign(api.newDesign('spacecraft', 'Other'));

  beforeAll(() => {
    if (!existsSync(join(appDir, 'dist', 'main', 'main.js'))) throw new Error('Build the app first: npm run build -w @drydock-soh/app');
    dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-'));
    tmpSettings = mkdtempSync(join(tmpdir(), 'drydock-smoke-settings-'));
    samplePath = join(dir, 'Sample.SoH');
    writeFileSync(samplePath, sample);
  });

  // Whatever a test did (a failure, a timeout, a design left with unsaved changes that would hold the window on its
  // save question), no app is left running: the process is killed, not asked to close.
  const killApp = async (): Promise<void> => {
    const c = client;
    client = null;
    await c?.close().catch(() => undefined); // ends the launcher child
    const a = app;
    app = null;
    if (!a) return;
    // A failed electron.launch leaves app null: Playwright cleans up its own failed launch.
    const p = processOf.get(a) ?? a.process();
    if (p.exitCode !== null || p.signalCode !== null) appOutput += `\n(the app was gone before the test ended it: code ${p.exitCode}, signal ${p.signalCode})\n`;
    await killTree(p);
    await a.close().catch(() => undefined); // already dead: Playwright tolerates it
  };
  // After each test: the app's output holds no buffer-guard line, and no Electron from this checkout is left. A test
  // that closed its own app is checked before the kill, so a process it left is named as its own.
  afterEach(async ({ task }) => {
    const closedItself = app === null;
    const leftBefore = closedItself ? await settledElectrons() : [];
    await killApp();
    const leftAfter = closedItself ? [] : await settledElectrons();
    const output = appOutput;
    appOutput = '';
    // What the app said last, and how it ended, beside a red: an app gone in the middle can be told from one the test ended.
    if (task.result?.state === 'fail') console.error(`"${task.name}", the app's output, its end:\n${output.slice(-3000)}`);
    const guard = output.split(/\r?\n/).filter((l) => l.includes(GUARD_LINE));
    expect(guard, `"${task.name}": the app logged events holding views into larger buffers`).toEqual([]);
    expect(leftBefore, `"${task.name}" closed its app but left Electron running`).toEqual([]);
    expect(leftAfter, `"${task.name}": Electron still ran after its app was killed`).toEqual([]);
  });

  afterAll(async () => {
    await killApp();
    if (dir) rmSync(dir, RM);
    if (tmpSettings) rmSync(tmpSettings, RM);
  });

  it('shell: one tab view under the strip', async () => {
    writeFileSync(samplePath, sample);
    app = await launch({
      args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      // The window's own page is the strip; its one design page is the view under it.
      expect(await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().map((w) => w.webContents.getURL().split('/').pop()))).toEqual(['shell.html']);
      expect(await app.evaluate(() => designPages().map((w) => w.getURL().split('/').pop()))).toEqual(['index.html']);
      const strip = app.windows().find((p) => p.url().endsWith('shell.html'))!;
      const sizes = async (): Promise<{ page: [number, number]; content: [number, number] }> => {
        const content = await app!.evaluate(({ BrowserWindow }) => {
          const b = BrowserWindow.getAllWindows()[0]!.getContentBounds();
          return [b.width, b.height] as [number, number];
        });
        return { page: await win.evaluate(() => [innerWidth, innerHeight] as [number, number]), content };
      };
      const under = (z: { page: [number, number]; content: [number, number] }): boolean => z.page[0] === z.content[0] && z.page[1] === z.content[1] - 30;
      await expect.poll(async () => under(await sizes()), { timeout: 10_000 }).toBe(true);
      // A resize lays the view out again.
      await app.evaluate(({ BrowserWindow }) => {
        const w = BrowserWindow.getAllWindows()[0]!;
        if (w.isMaximized()) w.unmaximize();
        w.setContentSize(900, 600);
      });
      await expect.poll(async () => (await sizes()).content, { timeout: 10_000 }).toEqual([900, 600]);
      await expect.poll(async () => under(await sizes()), { timeout: 10_000 }).toBe(true);
      // The title is the design's: the strip page's <title> never shows.
      await expect.poll(() => strip.evaluate(() => document.readyState), { timeout: 10_000 }).toBe('complete');
      const title = (): Promise<string> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getTitle());
      await expect.poll(title, { timeout: 10_000 }).toContain('Sample');
      // The design page has the bridge and no Node; the strip page has neither.
      expect(await win.evaluate(() => [typeof window.drydock, typeof (globalThis as { require?: unknown }).require])).toEqual(['object', 'undefined']);
      expect(await strip.evaluate(() => [typeof (window as { drydock?: unknown }).drydock, typeof (globalThis as { require?: unknown }).require])).toEqual(['undefined', 'undefined']);

      // A part selected, so G starts a move.
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      /** Sends a key to the webContents with the focus, as the keyboard would; null when none has it. */
      const typeKey = (keyCode: string, modifiers: string[] = []): Promise<string | null> =>
        app!.evaluate(({ webContents }, [k, m]) => {
          const wc = webContents.getFocusedWebContents();
          if (!wc) return null;
          wc.sendInputEvent({ type: 'keyDown', keyCode: k as string, modifiers: m as never });
          wc.sendInputEvent({ type: 'keyUp', keyCode: k as string, modifiers: m as never });
          return wc.getURL().split('/').pop() ?? '';
        }, [keyCode, modifiers] as const);
      const focusedPage = (): Promise<string | null> => app!.evaluate(({ webContents }) => webContents.getFocusedWebContents()?.getURL().split('/').pop() ?? null);
      const state = (): Promise<string | undefined> => win.evaluate(() => document.body.dataset.state);
      const focusStrip = (): Promise<void> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.webContents.focus());

      // The strip had the focus, then the window lost it and got it back: the keys go to the design page.
      await focusStrip();
      await app.evaluate(({ BrowserWindow }) => {
        const w = BrowserWindow.getAllWindows()[0]!;
        w.blur();
        w.focus();
        // The only window keeps the foreground through blur() (Windows: no blur or focus event, the strip keeps the
        // keys), so its focus event is also sent here, as the system sends it on Alt+Tab back.
        w.emit('focus');
      });
      await expect.poll(() => typeKey('G'), { timeout: 10_000 }).toBe('index.html');
      await expect.poll(state, { timeout: 10_000 }).toBe('transforming');
      await typeKey('Escape');
      await expect.poll(state, { timeout: 10_000 }).toBe('ready');

      // A dialog main showed (Ctrl+W on unsaved work, from the strip, answered Cancel by a stub): the keys go back to the design page.
      for (const k of ['g', 'x', '1', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      await app.evaluate(() => {
        const g = globalThis as { asked?: number };
        g.asked = 0;
        (globalThis as Answering).answerQuestion = (opts: { cancelId?: number }) => {
          g.asked! += 1;
          return opts.cancelId ?? 0;
        };
      });
      // The strip taking the focus gives it straight back to the design page, so Ctrl+W comes from there.
      await focusStrip();
      await expect.poll(focusedPage, { timeout: 10_000 }).toBe('index.html');
      expect(await typeKey('W', ['control'])).toBe('index.html');
      await expect.poll(() => app!.evaluate(() => (globalThis as { asked?: number }).asked), { timeout: 10_000 }).toBe(1);
      await expect.poll(() => typeKey('G'), { timeout: 10_000 }).toBe('index.html');
      await expect.poll(state, { timeout: 10_000 }).toBe('transforming');
      await typeKey('Escape');
      await expect.poll(state, { timeout: 10_000 }).toBe('ready');

      // The strip page stops: it is loaded again, and the design page goes on.
      await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.webContents.forcefullyCrashRenderer());
      await expect
        .poll(() => app!.evaluate(({ BrowserWindow }) => {
          const wc = BrowserWindow.getAllWindows()[0]!.webContents;
          return !wc.isCrashed() && !wc.isLoading() && wc.getURL().endsWith('shell.html');
        }), { timeout: 30_000 })
        .toBe(true);
      expect(await state()).toBe('ready');
      expect(await win.evaluate(() => (window as { smokeTab?: number }).smokeTab)).toBeDefined(); // the same page, not reloaded
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      await app.close();
      app = null;
    } finally {
      await cleanUp(killApp);
    }
  });

  /**
   * The design view's height before the tab strip: a window that isn't maximized (the Linux machine's Xvfb has no window
   * manager) is 30 px taller, so a case that needs the pixels it had before the strip gets them. A maximized window
   * has its screen's height already and is left alone.
   */
  const giveViewItsOldHeight = async (a: ElectronApplication, page: Page): Promise<void> => {
    const before = await page.evaluate(() => innerHeight);
    const grew = await a.evaluate(({ BrowserWindow }) => {
      const w = BrowserWindow.getAllWindows()[0]!;
      if (w.isMaximized() || w.isFullScreen()) return false;
      const [cw, ch] = w.getContentSize();
      w.setContentSize(cw!, ch! + 30);
      return true;
    });
    if (grew) await expect.poll(() => page.evaluate(() => innerHeight), { timeout: 10_000 }).toBe(before + 30);
  };

  /** The window's strip as its page draws it: each tab's id, name, and whether it is the shown one and unsaved. */
  const stripOf = async (a: ElectronApplication): Promise<{ id: number; name: string; on: boolean; dirty: boolean }[]> => {
    const raw = await a.evaluate(({ BrowserWindow }) =>
      BrowserWindow.getAllWindows()[0]!.webContents.executeJavaScript(
        `[...document.querySelectorAll('#strip .tab')].map((t) => ({ id: Number(t.dataset.id), name: t.querySelector('.name').textContent, on: t.classList.contains('on'), dirty: t.classList.contains('dirty') }))`,
      ),
    );
    return raw as { id: number; name: string; on: boolean; dirty: boolean }[];
  };
  /** The strip's page, as Playwright lists it: the newest (found again each time: a crashed page stays listed after its reload). */
  const stripPage = (a: ElectronApplication): Page => {
    const p = a.windows().filter((w) => w.url().endsWith('shell.html')).at(-1);
    if (!p) throw new Error('no tab strip page');
    return p;
  };
  /** Sends a key to the webContents with the focus, as the keyboard would (main sees it first); answers whose page that was. */
  const pressIn = (a: ElectronApplication, keyCode: string, modifiers: string[] = []): Promise<string | null> =>
    a.evaluate(({ webContents }, [k, m]) => {
      const wc = webContents.getFocusedWebContents();
      if (!wc) return null;
      wc.sendInputEvent({ type: 'keyDown', keyCode: k as string, modifiers: m as never });
      wc.sendInputEvent({ type: 'keyUp', keyCode: k as string, modifiers: m as never });
      return wc.getURL().split('/').pop() ?? '';
    }, [keyCode, modifiers] as const);
  /** The design pages' webContents ids, oldest first. */
  const pageIds = (a: ElectronApplication): Promise<number[]> => a.evaluate(() => designPages().map((w) => w.id));
  /**
   * A second launch of Drydock with no file, as the running app gets it (its second-instance event, with a command line
   * and the folder it started in); answers once the new window shows its empty pane.
   */
  const emptyWindowFromLaunch = async (a: ElectronApplication): Promise<void> => {
    const count = () => a.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().filter((w) => w.webContents.getURL().endsWith('shell.html')).length);
    const before = await count();
    await a.evaluate(({ app: electronApp }) => void electronApp.emit('second-instance', { preventDefault: () => undefined }, [process.execPath, '.'], process.cwd()));
    await expect.poll(count, { timeout: 10_000 }).toBe(before + 1);
    await expect
      .poll(
        () =>
          a.evaluate(({ BrowserWindow }) => {
            const w = BrowserWindow.getAllWindows().filter((x) => x.webContents.getURL().endsWith('shell.html')).sort((x, y) => y.id - x.id)[0]!;
            if (w.webContents.isLoading()) return false;
            return w.webContents.executeJavaScript(`document.getElementById('empty')?.hidden === false`).catch(() => false) as Promise<boolean>;
          }),
        { timeout: 30_000 },
      )
      .toBe(true);
  };
  /** A window from a second launch, then New Design in its empty pane: a new window holding a new design; answers its page once ready. */
  const newDesignWindow = async (a: ElectronApplication): Promise<Page> => {
    const pages = (await pageIds(a)).length;
    await emptyWindowFromLaunch(a);
    await a.evaluate(({ BrowserWindow }) =>
      BrowserWindow.getAllWindows()
        .filter((x) => x.webContents.getURL().endsWith('shell.html'))
        .sort((x, y) => y.id - x.id)[0]!
        .webContents.executeJavaScript('window.drydockShell.newDesign()'),
    );
    await expect.poll(async () => (await pageIds(a)).length, { timeout: 30_000 }).toBe(pages + 1);
    const p = await designPage(a, pages);
    await expect.poll(() => p.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
    return p;
  };
  /**
   * Adds a box in design page `n` (Model tab, Shift+A › Box), one undo step, so the tab holds an edited design.
   */
  const editTab = async (a: ElectronApplication, n: number): Promise<Page> => {
    const p = await designPage(a, n);
    await expect.poll(() => p.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
    await p.locator('#tabs button[data-id="model"]').click();
    const box = (await p.locator('#view canvas').boundingBox())!;
    await p.mouse.move(Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2));
    await p.keyboard.press('Shift+A');
    await p.locator('.floating-menu button[data-id="add.box"]').click();
    await expect.poll(() => undoLabelOf(a, n), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.add.label(TEXT.add.box)));
    return p;
  };

  it('tabs: switch and keys', async () => {
    writeFileSync(samplePath, sample);
    // Its own settings folder: unsaved tabs left by a failure keep recovery copies there, which the next app would offer.
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-tabs-'));
    app = await launch({
      args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const first = await designPage(app);
      await expect.poll(() => first.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      // The window and the first tab view start on the app's background, not white.
      expect(await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getBackgroundColor().toLowerCase())).toBe('#222428');
      await expect.poll(() => stripOf(app!), { timeout: 10_000 }).toMatchObject([{ name: 'Sample', on: true, dirty: false }]);
      const title = (): Promise<string> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getTitle());

      // File › New (Ctrl+N) twice: three tabs, the last shown. The second tab gets an edit, so the strip shows it unsaved.
      await first.locator('#view canvas').click(); // the keys are in the first tab's page
      expect(await pressIn(app, 'N', ['control'])).toBe('index.html');
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(2);
      await editTab(app, 1);
      expect(await pressIn(app, 'N', ['control'])).toBe('index.html');
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(3);
      const third = await editTab(app, 2);
      const [id1, id2, id3] = await pageIds(app);
      await expect.poll(() => stripOf(app!), { timeout: 10_000 }).toMatchObject([
        { id: id1, on: false },
        { id: id2, on: false, dirty: true },
        { id: id3, on: true, dirty: true },
      ]);
      // The title names the shown tab's design.
      await expect.poll(title, { timeout: 10_000 }).toContain(TEXT.document.untitled);
      // A hidden tab knows it is hidden (a hidden view still draws, so the page stops itself).
      // Each page hears its own send, so a page is asked until it has.
      const shownOf = (page: Page): Promise<string | undefined> => page.evaluate(() => document.body.dataset.shown);
      await expect.poll(() => shownOf(first), { timeout: 10_000 }).toBe('false');
      await expect.poll(() => shownOf(third), { timeout: 10_000 }).toBe('true');

      // Ctrl+Tab from inside the page shows the first tab (it wraps), Ctrl+Shift+Tab goes back.
      expect(await pressIn(app, 'Tab', ['control'])).toBe('index.html');
      await expect.poll(async () => (await stripOf(app!)).map((t) => t.on), { timeout: 10_000 }).toEqual([true, false, false]);
      await expect.poll(title, { timeout: 10_000 }).toContain('Sample');
      await expect.poll(() => first.evaluate(() => document.body.dataset.shown), { timeout: 10_000 }).toBe('true');
      await expect.poll(() => shownOf(third), { timeout: 10_000 }).toBe('false');
      expect(await pressIn(app, 'Tab', ['control', 'shift'])).toBe('index.html');
      await expect.poll(async () => (await stripOf(app!)).map((t) => t.on), { timeout: 10_000 }).toEqual([false, false, true]);
      // Ctrl+Page Down and Ctrl+Page Up do the same, from the last tab: next wraps to the first, previous goes back.
      expect(await pressIn(app, 'PageDown', ['control'])).toBe('index.html');
      await expect.poll(async () => (await stripOf(app!)).map((t) => t.on), { timeout: 10_000 }).toEqual([true, false, false]);
      expect(await pressIn(app, 'PageUp', ['control'])).toBe('index.html');
      await expect.poll(async () => (await stripOf(app!)).map((t) => t.on), { timeout: 10_000 }).toEqual([false, false, true]);

      // A click on the second tab in the strip shows it, and G moves its part: the keys went to its page, not the strip.
      await stripPage(app).locator('#strip .tab').nth(1).click();
      await expect.poll(async () => (await stripOf(app!)).map((t) => t.on), { timeout: 10_000 }).toEqual([false, true, false]);
      const focusedId = (): Promise<number | null> => app!.evaluate(({ webContents }) => webContents.getFocusedWebContents()?.id ?? null);
      await expect.poll(focusedId, { timeout: 10_000 }).toBe(id2);
      for (const k of ['G', 'X', '1', 'Return']) expect(await pressIn(app, k)).toBe('index.html');
      await expect.poll(() => undoLabelOf(app!, 1), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      // The hidden tabs' pages got none of those keys.
      expect(await undoLabelOf(app, 0)).toBe(TEXT.menu.undo);
      expect(await undoLabelOf(app, 2)).toBe(TEXT.menu.undoThis(TEXT.add.label(TEXT.add.box)));

      // A middle click on a clean tab (the first) closes it with no question.
      await app.evaluate(() => {
        const g = globalThis as { asked?: number; answer?: 'cancel' | 'dontSave'; answers?: ('cancel' | 'dontSave')[] };
        g.asked = 0;
        g.answer = 'cancel';
        g.answers = [];
        (globalThis as Answering).answerQuestion = (opts: { cancelId?: number }) => {
          g.asked! += 1;
          const answer = g.answers!.shift() ?? g.answer;
          return answer === 'dontSave' ? 1 : (opts.cancelId ?? 0);
        };
      });
      const asked = (): Promise<number | undefined> => app!.evaluate(() => (globalThis as { asked?: number }).asked);
      await stripPage(app).locator('#strip .tab').nth(0).click({ button: 'middle' });
      await expect.poll(async () => (await stripOf(app!)).map((t) => t.id), { timeout: 10_000 }).toEqual([id2, id3]);
      expect(await asked()).toBe(0);

      // Dragging the first tab past the last moves it to the end.
      const tabsEls = stripPage(app).locator('#strip .tab');
      const last = (await tabsEls.nth(1).boundingBox())!;
      await tabsEls.nth(0).dragTo(tabsEls.nth(1), { targetPosition: { x: last.width - 4, y: last.height / 2 } });
      await expect.poll(async () => (await stripOf(app!)).map((t) => t.id), { timeout: 10_000 }).toEqual([id3, id2]);

      // Ctrl+W on the shown unsaved tab asks (Cancel, stubbed) and keeps it; the keys come back to its page after.
      await expect.poll(focusedId, { timeout: 10_000 }).toBe(id2);
      expect(await pressIn(app, 'W', ['control'])).toBe('index.html');
      await expect.poll(asked, { timeout: 10_000 }).toBe(1);
      expect((await stripOf(app)).map((t) => t.id)).toEqual([id3, id2]);
      await expect.poll(focusedId, { timeout: 10_000 }).toBe(id2);

      // "+" runs File › New: a new design in a new tab at the end, shown with the keys; no open dialog and no
      // unsaved-changes question. Ctrl+W closes it again (clean: no question) and the keys come back to the tab.
      await app.evaluate(({ dialog }) => {
        const g = globalThis as { opens?: number };
        g.opens = 0;
        dialog.showOpenDialog = (async () => {
          g.opens! += 1;
          return { canceled: true, filePaths: [] };
        }) as unknown as typeof dialog.showOpenDialog;
      });
      await stripPage(app).locator('#strip #new-tab').click();
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(3);
      const idNew = (await pageIds(app)).at(-1)!;
      await expect.poll(async () => (await stripOf(app!)).map((t) => [t.id, t.on]), { timeout: 10_000 }).toEqual([[id3, false], [id2, false], [idNew, true]]);
      await expect.poll(focusedId, { timeout: 10_000 }).toBe(idNew);
      expect(await app.evaluate(() => (globalThis as { opens?: number }).opens)).toBe(0);
      expect(await asked()).toBe(1);
      const added = await designPage(app, 2);
      await expect.poll(() => added.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      expect(await pressIn(app, 'W', ['control'])).toBe('index.html');
      await expect.poll(async () => (await stripOf(app!)).map((t) => t.id), { timeout: 10_000 }).toEqual([id3, id2]);
      expect(await asked()).toBe(1);
      await expect.poll(focusedId, { timeout: 10_000 }).toBe(id2);

      // A click on the empty strip past "+" makes no strip call; the keys still go back to the shown tab, so G moves
      // its part rather than going to the strip page.
      const strip = stripPage(app);
      const band = (await strip.locator('#strip').boundingBox())!;
      const plus = (await strip.locator('#strip #new-tab').boundingBox())!;
      expect(band.x + band.width - (plus.x + plus.width)).toBeGreaterThan(40);
      // A real press gives the strip page the focus; Playwright's synthetic click doesn't, so main gives it first.
      await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.webContents.focus());
      await strip.mouse.click(Math.round(plus.x + plus.width + 30), Math.round(band.y + band.height / 2));
      await expect.poll(focusedId, { timeout: 10_000 }).toBe(id2);
      const second = await designPage(app, (await pageIds(app)).indexOf(id2!));
      await expect.poll(() => pressIn(app!, 'G'), { timeout: 10_000 }).toBe('index.html');
      await expect.poll(() => second.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('transforming');
      expect(await pressIn(app, 'Escape')).toBe('index.html');
      await expect.poll(() => second.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('ready');

      // The strip page stops: it is loaded again and shows the tabs again.
      await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.webContents.forcefullyCrashRenderer());
      await expect
        .poll(() => app!.evaluate(({ BrowserWindow }) => {
          const wc = BrowserWindow.getAllWindows()[0]!.webContents;
          return !wc.isCrashed() && !wc.isLoading();
        }), { timeout: 30_000 })
        .toBe(true);
      await expect.poll(async () => (await stripOf(app!)).map((t) => [t.id, t.on]), { timeout: 10_000 }).toEqual([[id3, false], [id2, true]]);

      // The window's close button with two unsaved tabs: one question for both (Task 7), whose Cancel keeps the window
      // and both tabs.
      const answers = (list: ('cancel' | 'dontSave')[]): Promise<void> =>
        app!.evaluate((_e, l) => void ((globalThis as { answers?: string[] }).answers = l), list);
      const closeWindow = (): Promise<void> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.close());
      await answers(['cancel']);
      await closeWindow();
      await expect.poll(asked, { timeout: 10_000 }).toBe(2);
      await new Promise((r) => setTimeout(r, 300)); // a window that went ahead would be closing by now
      expect((await stripOf(app)).map((t) => [t.id, t.dirty])).toEqual([[id3, true], [id2, true]]);
      // A tab still asks when it closes alone (Cancel keeps it).
      await answers(['cancel']);
      // (A middle click sent in the strip page: Playwright keeps the page that crashed above as crashed.)
      await app.evaluate(({ BrowserWindow }) =>
        BrowserWindow.getAllWindows()[0]!.webContents.executeJavaScript(`document.querySelectorAll('#strip .tab')[0].dispatchEvent(new MouseEvent('auxclick', { button: 1, bubbles: true }))`),
      );
      await expect.poll(asked, { timeout: 10_000 }).toBe(3);
      expect((await stripOf(app)).map((t) => t.id)).toEqual([id3, id2]);
      // Don't save in the window's question: the window and the app close.
      const gone = app.waitForEvent('close');
      await answers(['dontSave']);
      await closeWindow();
      await gone;
      app = null;
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM));
    }
  });

  it('tabs: the memory note shows in the seventh tab, not the sixth', async () => {
    writeFileSync(samplePath, sample);
    // Its own settings folder: unsaved tabs left by a failure keep recovery copies there, which the next app would offer.
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-many-tabs-'));
    app = await launch({
      args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const first = await designPage(app);
      await expect.poll(() => first.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await first.locator('#view canvas').click();
      const statusOf = (p: Page): Promise<{ text: string; kind: string | undefined }> =>
        p.evaluate(() => ({ text: document.getElementById('status-message')?.innerText ?? '', kind: document.getElementById('status-message')?.dataset.kind }));
      // Tabs 2 to 6, each with an edit before the next Ctrl+N.
      for (let n = 1; n <= 5; n++) {
        expect(await pressIn(app, 'N', ['control'])).toBe('index.html');
        await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(n + 1);
        await editTab(app, n);
      }
      expect(await pressIn(app, 'N', ['control'])).toBe('index.html');
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(7);
      const seventh = await designPage(app, 6);
      await expect.poll(() => seventh.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await expect.poll(() => statusOf(seventh), { timeout: 10_000 }).toEqual({ text: TEXT.tabs.many(7), kind: 'note' });
      // The sixth tab, loaded long before, never got one.
      const sixth = await designPage(app, 5);
      expect((await statusOf(sixth)).text).not.toContain(TEXT.tabs.many(6));
      expect(await sixth.evaluate((t) => document.body.innerText.includes(t), TEXT.tabs.many(6))).toBe(false);
      expect((await stripOf(app)).length).toBe(7);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM));
    }
  });

  it('tabs: opening', async () => {
    // Two project folders: P holds A, B and C and a planted copy of a design never saved; Q holds D.
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-opening-'));
    const P = join(root, 'P');
    const Q = join(root, 'Q');
    const settingsDir = join(root, 'settings');
    for (const d of [P, Q, settingsDir]) mkdirSync(d);
    for (const n of ['A', 'B', 'C']) writeFileSync(join(P, `${n}.SoH`), sample);
    writeFileSync(join(Q, 'D.SoH'), sample);
    const copyName = 'Skiff (unsaved).recovery.SoH';
    writeFileSync(join(P, copyName), sample);
    writeFileSync(join(settingsDir, 'settings.json'), JSON.stringify({ units: 'm', recentProjects: [P], lastProject: P }));
    app = await launch({
      args: ['.', ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      // Each document state and start word the pages send, in order, by page: the start order is checked below.
      await app.evaluate(({ ipcMain }, ch) => {
        const g = globalThis as { heard?: [string, number, unknown][] };
        g.heard = [];
        for (const c of ch) ipcMain.on(c, (e, v: unknown) => void g.heard!.push([c, e.sender.id, v]));
      }, [CHANNELS.setDocumentState, CHANNELS.pageReady]);
      const winIds = (): Promise<number[]> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().map((w) => w.id).sort((x, y) => x - y));
      /** Window `win`'s strip: its tabs' names and which is shown. */
      const strip = (win: number): Promise<{ id: number; name: string; on: boolean }[]> =>
        app!.evaluate(({ BrowserWindow }, w) =>
          BrowserWindow.fromId(w)!.webContents.executeJavaScript(
            `[...document.querySelectorAll('#strip .tab')].map((t) => ({ id: Number(t.dataset.id), name: t.querySelector('.name').textContent, on: t.classList.contains('on') }))`,
          ), win) as Promise<{ id: number; name: string; on: boolean }[]>;
      const shown = async (win: number): Promise<string[]> => (await strip(win)).map((t) => `${t.name}${t.on ? '*' : ''}`);
      const row = (p: Page, name: string) => p.locator(`#project-list li[data-path$="${name}"]`);
      const ready = async (n: number): Promise<Page> => {
        const p = await designPage(app!, n);
        await expect.poll(() => p.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
        return p;
      };

      const first = await ready(0);
      const [win1] = await winIds();
      const untitled = TEXT.document.untitled;
      // A click in the project list opens A in a second tab, even from the untouched untitled first tab, which stays.
      await row(first, 'A.SoH').click();
      await expect.poll(() => shown(win1!), { timeout: 10_000 }).toEqual([untitled, 'A*']);
      expect((await app.evaluate(() => designPages().length))).toBe(2);
      const aPage = await ready(1);
      // Another design from A's tab: B opens in a third tab.
      await row(aPage, 'B.SoH').click();
      await expect.poll(() => shown(win1!), { timeout: 10_000 }).toEqual([untitled, 'A', 'B*']);
      const second = await ready(2);
      const [, idA, idB] = await app.evaluate(() => designPages().map((w) => w.id));
      // B's page told main its first state before it said it had started, and what it opened.
      const heard = (await app.evaluate(() => (globalThis as { heard?: [string, number, unknown][] }).heard ?? [])).filter(([, id]) => id === idB);
      const firstState = heard.findIndex(([c]) => c === CHANNELS.setDocumentState);
      const started = heard.findIndex(([c]) => c === CHANNELS.pageReady);
      expect(firstState).toBeGreaterThanOrEqual(0);
      expect(started).toBeGreaterThan(firstState);
      expect(heard[started]![2]).toMatchObject({ path: expect.stringMatching(/B\.SoH$/), said: [] });
      // A click on A from B's tab switches back to A's tab; nothing new opens.
      await row(second, 'A.SoH').click();
      await expect.poll(() => shown(win1!), { timeout: 10_000 }).toEqual([untitled, 'A*', 'B']);
      expect((await app.evaluate(() => designPages().length))).toBe(3);

      // Ctrl+click opens C in a new window.
      await row(aPage, 'C.SoH').click({ modifiers: ['Control'] });
      await expect.poll(async () => (await winIds()).length, { timeout: 10_000 }).toBe(2);
      const win2 = (await winIds()).find((w) => w !== win1)!;
      await expect.poll(() => shown(win2), { timeout: 10_000 }).toEqual(['C*']);
      const third = await ready(3);
      // Window 1 shows B, so A's tab is hidden; a click on A in window 2 shows that tab and gives its page the keys.
      await app.evaluate(({ BrowserWindow }, w) =>
        BrowserWindow.fromId(w)!.webContents.executeJavaScript(`document.querySelectorAll('#strip .tab')[2].click()`), win1!);
      await expect.poll(() => shown(win1!), { timeout: 10_000 }).toEqual([untitled, 'A', 'B*']);
      await row(third, 'A.SoH').click();
      await expect.poll(() => shown(win1!), { timeout: 10_000 }).toEqual([untitled, 'A*', 'B']);
      await expect.poll(() => app!.evaluate(({ webContents }) => webContents.getFocusedWebContents()?.id ?? null), { timeout: 10_000 }).toBe(idA);
      expect(await shown(win2)).toEqual(['C*']);
      expect((await app.evaluate(() => designPages().length))).toBe(4);

      // Open Folder in A's tab: Q's list shows there, and in B's tab once it is shown; window 2 keeps P.
      await app.evaluate(({ dialog }, q) => {
        dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [q] })) as unknown as typeof dialog.showOpenDialog;
      }, Q);
      await app.evaluate((_e, ch) => designPages()[1]!.send(ch, 'file.openFolder'), CHANNELS.command);
      await expect.poll(() => row(aPage, 'D.SoH').count(), { timeout: 10_000 }).toBe(1);
      await app.evaluate(({ BrowserWindow }, w) =>
        BrowserWindow.fromId(w)!.webContents.executeJavaScript(`document.querySelectorAll('#strip .tab')[2].click()`), win1!);
      await expect.poll(() => shown(win1!), { timeout: 10_000 }).toEqual([untitled, 'A', 'B*']);
      await expect.poll(() => row(second, 'D.SoH').count(), { timeout: 10_000 }).toBe(1);
      expect(await row(second, 'A.SoH').count()).toBe(0);
      expect(await row(third, 'D.SoH').count()).toBe(0);
      expect(await row(third, 'A.SoH').count()).toBe(1);

      // The recovered list's Open in window 2 (its tab holds C): the copy opens in a new tab named after its source,
      // and the list drops it.
      const recovered = third.locator(`#project-list li[data-recovered="${copyName}"]`);
      expect(await recovered.count()).toBe(1);
      await recovered.locator('button[data-act="open"]').click();
      await expect.poll(() => shown(win2), { timeout: 10_000 }).toEqual(['C', 'Skiff*']);
      await expect.poll(() => recovered.count(), { timeout: 10_000 }).toBe(0);
      expect((await app.evaluate(() => designPages().length))).toBe(5);
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  });

  it('tabs: New and Open add a tab', async () => {
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-new-open-'));
    const settingsDir = join(root, 'settings');
    mkdirSync(settingsDir);
    const A = join(root, 'A.SoH');
    writeFileSync(A, sample);
    // No file: launch() makes the first tab, an untitled design nobody has touched.
    app = await launch({
      args: ['.', ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const untitled = TEXT.document.untitled;
      const first = await designPage(app);
      await expect.poll(() => first.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await expect.poll(async () => (await stripOf(app!)).map((t) => [t.name, t.on]), { timeout: 10_000 }).toEqual([[untitled, true]]);
      // Ctrl+N on that untouched tab: a second tab, shown.
      await first.locator('#view canvas').click();
      expect(await pressIn(app, 'N', ['control'])).toBe('index.html');
      await expect.poll(async () => (await stripOf(app!)).map((t) => [t.name, t.on]), { timeout: 10_000 }).toEqual([[untitled, false], [untitled, true]]);
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(2);
      // Back on the first untitled tab, File › Open (the dialog answers A): A opens in a third tab; both untitled tabs stay.
      await stripPage(app).locator('#strip .tab').nth(0).click();
      await expect.poll(async () => (await stripOf(app!)).map((t) => t.on), { timeout: 10_000 }).toEqual([true, false]);
      await app.evaluate(({ dialog, Menu }, [path, file, item]) => {
        dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [path] })) as unknown as typeof dialog.showOpenDialog;
        const it = Menu.getApplicationMenu()?.items.find((i) => i.label === file)?.submenu?.items.find((i) => i.label === item);
        (it!.click as () => void)();
      }, [A, TEXT.menu.file, TEXT.menu.open] as const);
      await expect.poll(async () => (await stripOf(app!)).map((t) => [t.name, t.on]), { timeout: 10_000 }).toEqual([
        [untitled, false],
        [untitled, false],
        ['A', true],
      ]);
      const opened = await designPage(app, 2);
      await expect.poll(() => opened.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      expect(await undoLabelOf(app, 0)).toBe(TEXT.menu.undo);
      // The strip's + makes a fourth tab, untitled and shown.
      await stripPage(app).locator('#strip #new-tab').click();
      await expect.poll(async () => (await stripOf(app!)).map((t) => [t.name, t.on]), { timeout: 10_000 }).toEqual([
        [untitled, false],
        [untitled, false],
        ['A', false],
        [untitled, true],
      ]);
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(4);
      expect(await stripPage(app).locator('#strip #new-tab').getAttribute('title')).toBe(withKeys(TEXT.tabs.add, KEYMAP));
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  });

  /**
   * Answers main's questions: each answers the next of `answers` ('save' the first button, 'dontSave' the second,
   * 'cancel' the question's cancelId; the list empty, cancel), and each question's window id and message are kept
   * (askedBoxes).
   */
  const stubBoxes = (a: ElectronApplication): Promise<void> =>
    a.evaluate(() => {
      const g = globalThis as { boxes?: { win: number | null; message: string }[]; boxAnswers?: string[] };
      g.boxes = [];
      g.boxAnswers = [];
      (globalThis as Answering).answerQuestion = (opts, win) => {
        g.boxes!.push({ win, message: opts.message });
        const answer = g.boxAnswers!.shift() ?? 'cancel';
        return answer === 'save' ? 0 : answer === 'dontSave' ? 1 : opts.cancelId;
      };
    });
  const boxAnswers = (a: ElectronApplication, list: ('save' | 'dontSave' | 'cancel')[]): Promise<void> =>
    a.evaluate((_e, l) => void ((globalThis as { boxAnswers?: string[] }).boxAnswers = l), list);
  const askedBoxes = (a: ElectronApplication): Promise<{ win: number | null; message: string }[]> =>
    a.evaluate(() => (globalThis as { boxes?: { win: number | null; message: string }[] }).boxes ?? []);

  it('tabs: closing with unsaved tabs', async () => {
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-closing-'));
    const settingsDir = join(root, 'settings');
    mkdirSync(settingsDir);
    const A = join(root, 'A.SoH');
    writeFileSync(A, sample);
    app = await launch({
      args: ['.', A, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      // Tab 1 holds A, edited; tab 2 a new design, edited; tab 3 a new design, untouched (the shown one).
      const first = await editTab(app, 0);
      await first.locator('#view canvas').click();
      expect(await pressIn(app, 'N', ['control'])).toBe('index.html');
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(2);
      await editTab(app, 1);
      expect(await pressIn(app, 'N', ['control'])).toBe('index.html');
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(3);
      await expect.poll(async () => (await stripOf(app!)).map((t) => [t.dirty, t.on]), { timeout: 10_000 }).toEqual([
        [true, false],
        [true, false],
        [false, true],
      ]);
      await stubBoxes(app);
      // Save As (the new design's) is cancelled.
      await app.evaluate(({ dialog }) => {
        const g = globalThis as { saveDialogs?: number };
        g.saveDialogs = 0;
        dialog.showSaveDialog = (async () => {
          g.saveDialogs! += 1;
          return { canceled: true, filePath: '' };
        }) as unknown as typeof dialog.showSaveDialog;
      });
      const closeWindow = (): Promise<void> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.close());
      const windows = (): Promise<number> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().length);

      // Cancel: one question for both unsaved tabs, and everything stays.
      await boxAnswers(app, ['cancel']);
      await closeWindow();
      await expect.poll(async () => (await askedBoxes(app!)).map((b) => b.message), { timeout: 10_000 }).toEqual([TEXT.tabs.closeWindowAsk]);
      await new Promise((r) => setTimeout(r, 300)); // a window that went ahead would be closing by now
      expect(await windows()).toBe(1);
      expect((await stripOf(app)).map((t) => t.dirty)).toEqual([true, true, false]);
      expect(readFileSync(A)).toEqual(Buffer.from(sample));

      // Save All: A is saved, the new design's Save As is cancelled, so the window stays with that tab unsaved.
      await boxAnswers(app, ['save']);
      await closeWindow();
      await expect.poll(() => app!.evaluate(() => (globalThis as { saveDialogs?: number }).saveDialogs), { timeout: 10_000 }).toBe(1);
      await expect.poll(async () => (await stripOf(app!)).map((t) => t.dirty), { timeout: 10_000 }).toEqual([false, true, false]);
      expect(readFileSync(A).equals(Buffer.from(sample))).toBe(false);
      // The tab being saved was shown while its save ran: the new design's, whose Save As was the last.
      expect((await stripOf(app)).map((t) => t.on)).toEqual([false, true, false]);
      await new Promise((r) => setTimeout(r, 300));
      expect(await windows()).toBe(1);
      expect((await askedBoxes(app)).map((b) => b.message)).toEqual([TEXT.tabs.closeWindowAsk, TEXT.tabs.closeWindowAsk]);

      // Don't save, with one unsaved tab left: its own question, and the window (the app's last) closes.
      const gone = app.waitForEvent('close');
      await boxAnswers(app, ['dontSave']);
      await closeWindow();
      await gone;
      app = null;
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  });

  it("question: closing a changed tab asks in the app's own dialog, which blocks its window, and Esc keeps the tab", async () => {
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-question-'));
    const settingsDir = join(root, 'settings');
    mkdirSync(settingsDir);
    app = await launch({
      args: ['.', ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await editTab(app, 0);
      const focusedPage = (): Promise<string | null> => app!.evaluate(({ webContents }) => webContents.getFocusedWebContents()?.getURL().split('/').pop() ?? null);
      // The question page over the window, once it shows its question.
      const questionPage = async (): Promise<Page> => {
        let found: Page | undefined;
        await expect
          .poll(
            async () => {
              found = undefined;
              for (const p of app!.windows()) {
                if (p.isClosed() || !p.url().endsWith('question.html')) continue;
                if ((await p.evaluate(() => document.body.dataset.state).catch(() => undefined)) === 'asking') found = p;
              }
              return found !== undefined;
            },
            { timeout: 15_000 },
          )
          .toBe(true);
        return found!;
      };
      const questionUp = (): Promise<boolean> =>
        app!.evaluate(({ webContents }) => webContents.getAllWebContents().some((w) => !w.isDestroyed() && w.getURL().endsWith('question.html')));
      // The keys are on the Model tab's button before the question.
      await win.locator('#tabs button[data-id="model"]').focus();
      await expect.poll(focusedPage, { timeout: 10_000 }).toBe('index.html');

      // Ctrl+W: the question shows in the app's dialog over the whole window, with the keys, its default button focused.
      expect(await pressIn(app, 'W', ['control'])).toBe('index.html');
      const q = await questionPage();
      expect(await q.locator('#message').innerText()).toBe(TEXT.closeAsk(TEXT.document.untitled));
      expect(await q.locator('#buttons button').allInnerTexts()).toEqual([TEXT.buttons.save, TEXT.buttons.dontSave, TEXT.buttons.cancel]);
      const dialog = q.locator('#question');
      expect(await dialog.getAttribute('role')).toBe('alertdialog');
      expect(await dialog.getAttribute('aria-labelledby')).toBe('message');
      expect(await dialog.getAttribute('aria-modal')).toBe('true');
      expect(await q.evaluate(() => (document.activeElement as HTMLElement | null)?.dataset.index)).toBe('0');
      await expect.poll(focusedPage, { timeout: 10_000 }).toBe('question.html');
      // In the app's colors (index.html's tokens): the panel's gray, the strong text, the amber default button, the
      // window dimmed behind it; not the system's light box.
      const look = await q.evaluate(() => ({
        panel: getComputedStyle(document.getElementById('question')!).backgroundColor,
        text: getComputedStyle(document.getElementById('message')!).color,
        button: getComputedStyle(document.querySelector('#buttons button.default')!).backgroundColor,
        backdrop: getComputedStyle(document.body).backgroundColor,
      }));
      expect(look).toEqual({ panel: 'rgb(44, 47, 51)', text: 'rgb(244, 245, 247)', button: 'rgb(240, 160, 48)', backdrop: 'rgba(29, 31, 34, 0.6)' });
      // Over the whole window, on top of the strip and the tab.
      const cover = await app.evaluate(({ BrowserWindow }) => {
        const w = BrowserWindow.getAllWindows()[0]!;
        const top = w.contentView.children.at(-1) as Electron.WebContentsView;
        const b = top.getBounds();
        const c = w.getContentBounds();
        return [top.webContents.getURL().split('/').pop(), b.x, b.y, b.width - c.width, b.height - c.height];
      });
      expect(cover).toEqual(['question.html', 0, 0, 0, 0]);

      // It blocks its window, as the native box did: the window's close does nothing, and its menu's items do nothing.
      // Main handles both before they return, so one call tries them and reads the result: the close event, heard after
      // main's own listener, says whether the close was stopped; File › New would have added its tab view at once.
      const blocked = await app.evaluate(async ({ BrowserWindow, Menu }, [top, label]) => {
        const w = BrowserWindow.getAllWindows()[0]!;
        const views = w.contentView.children.length;
        const stopped = new Promise<boolean>((done) => w.once('close', (e) => done(e.defaultPrevented)));
        w.close();
        const closeStopped = await stopped;
        const item = Menu.getApplicationMenu()?.items.find((i) => i.label === top)?.submenu?.items.find((i) => i.label === label);
        (item?.click as (() => void) | undefined)?.();
        return { item: item !== undefined, closeStopped, windows: BrowserWindow.getAllWindows().length, viewsAdded: w.contentView.children.length - views };
      }, [TEXT.menu.file, TEXT.actions['file.new']] as const);
      expect(blocked).toEqual({ item: true, closeStopped: true, windows: 1, viewsAdded: 0 });
      expect(await pageIds(app)).toHaveLength(1);
      expect(q.isClosed()).toBe(false);
      // File › Quit and Close are grayed while it asks (menu.ts questionUp), and on again once it is answered (below).
      const quitAndClose = (): Promise<(boolean | undefined)[]> =>
        app!.evaluate(({ Menu }, [top, labels]) => {
          const items = Menu.getApplicationMenu()?.items.find((i) => i.label === top)?.submenu?.items ?? [];
          return labels.map((l) => items.find((i) => i.label === l)?.enabled);
        }, [TEXT.menu.file, [TEXT.menu.quit, TEXT.menu.close]] as const);
      expect(await quitAndClose()).toEqual([false, false]);

      // Tab and Shift+Tab move round the buttons, never off them.
      const focusedButton = (): Promise<string | undefined> => q.evaluate(() => (document.activeElement as HTMLElement | null)?.dataset.index);
      await q.keyboard.press('Tab');
      expect(await focusedButton()).toBe('1');
      await q.keyboard.press('Tab');
      await q.keyboard.press('Tab');
      expect(await focusedButton()).toBe('0');
      await q.keyboard.press('Shift+Tab');
      expect(await focusedButton()).toBe('2');

      // Esc is Cancel: the tab stays, unsaved, and the keys go back to the Model tab's button in the design page.
      // The page answers on the key's down and main closes it straight after, so the key's up can find it gone (on
      // Linux it does; on Windows the up gets there first). Either key may fail, and only because its page closed: by
      // the page's own state, or by an error that says so.
      const unlessClosed = (e: unknown): void => {
        if (q.isClosed() || (e instanceof Error && /closed/i.test(e.message))) return;
        throw e;
      };
      await q.keyboard.down('Escape').catch(unlessClosed);
      await q.keyboard.up('Escape').catch(unlessClosed);
      await expect.poll(questionUp, { timeout: 10_000 }).toBe(false);
      await expect.poll(quitAndClose, { timeout: 10_000 }).toEqual([true, true]);
      expect((await stripOf(app)).map((t) => t.dirty)).toEqual([true]);
      await expect.poll(focusedPage, { timeout: 10_000 }).toBe('index.html');
      expect(await win.evaluate(() => document.activeElement?.matches('#tabs button[data-id="model"]'))).toBe(true);

      // Closed again, Don't save (clicked): the tab closes and the window stays on its empty pane.
      expect(await pressIn(app, 'W', ['control'])).toBe('index.html');
      const again = await questionPage();
      await again.locator('#buttons button', { hasText: TEXT.buttons.dontSave }).click();
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(0);
      await expect.poll(questionUp, { timeout: 10_000 }).toBe(false);
      expect(await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().length)).toBe(1);

      // A changed design's window asking its question is killed by the harness's clean-up at once, never held by it.
      await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.webContents.executeJavaScript('window.drydockShell.newDesign()'));
      await editTab(app, 0);
      await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.close());
      await questionPage();
      const t0 = Date.now();
      await cleanUp(killApp);
      expect(app).toBeNull();
      expect(Date.now() - t0).toBeLessThan(15_000);
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  });

  it('tabs: quit asks window by window', async () => {
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-quit-'));
    const settingsDir = join(root, 'settings');
    mkdirSync(settingsDir);
    const A = join(root, 'A.SoH');
    writeFileSync(A, sample);
    app = await launch({
      args: ['.', A, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      // Window 1 holds A, edited; a second launch makes window 2, where New Design starts a design, edited too.
      await editTab(app, 0);
      await newDesignWindow(app);
      expect(await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().length)).toBe(2);
      await editTab(app, 1);
      const [w1, w2] = await app.evaluate(({ BrowserWindow }) => {
        const [p1, p2] = designPages();
        return [BrowserWindow.getAllWindows().find((w) => w.contentView.children.some((v) => (v as { webContents?: WebContents }).webContents === p1))!.id,
          BrowserWindow.getAllWindows().find((w) => w.contentView.children.some((v) => (v as { webContents?: WebContents }).webContents === p2))!.id];
      });
      expect(w1).not.toBe(w2);
      await stubBoxes(app);
      // Don't save for the first question, Cancel for the second. Window 2 is the one used last: its page takes the
      // focus (as a click there would), then the app is asked to quit.
      await boxAnswers(app, ['dontSave', 'cancel']);
      const closed = app.evaluate(({ BrowserWindow }, w) => new Promise<void>((r) => BrowserWindow.fromId(w)!.once('closed', () => r())), w2);
      await app.evaluate(({ app: electronApp }) => {
        designPages()[1]!.emit('focus');
        electronApp.quit();
      });
      await closed;
      await expect.poll(async () => (await askedBoxes(app!)).length, { timeout: 10_000 }).toBe(2);
      await new Promise((r) => setTimeout(r, 500)); // a quit that went on would be closing window 1 by now
      const boxes = await askedBoxes(app);
      expect(boxes.map((b) => b.win)).toEqual([w2, w1]);
      expect(boxes.map((b) => b.message)).toEqual([TEXT.closeAsk(TEXT.document.untitled), TEXT.closeAsk('A')]);
      // The app still runs, window 1 open with its tab unsaved.
      expect(await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().map((w) => w.id))).toEqual([w1]);
      expect((await stripOf(app)).map((t) => t.dirty)).toEqual([true]);
      expect(readFileSync(A)).toEqual(Buffer.from(sample));
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  });

  it('tabs: one tab crashes', async () => {
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-crash-'));
    const settingsDir = join(root, 'settings');
    mkdirSync(settingsDir);
    const A = join(root, 'A.SoH');
    const copy = join(root, 'A.recovery.SoH');
    writeFileSync(A, sample);
    app = await launch({
      args: ['.', A, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      // Tab 1 holds A, edited, then hidden behind tab 2, a new design with one step of its own.
      const first = await editTab(app, 0);
      await first.locator('#view canvas').click();
      expect(await pressIn(app, 'N', ['control'])).toBe('index.html');
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(2);
      const second = await editTab(app, 1);
      await expect.poll(async () => (await stripOf(app!)).map((t) => [t.dirty, t.on]), { timeout: 10_000 }).toEqual([
        [true, false],
        [true, true],
      ]);
      // The reloaded tab is offered its copy: Restore (the first button).
      await stubBoxes(app);
      await boxAnswers(app, ['save']);
      const [pid1, pid2] = await app.evaluate(() => designPages().map((w) => w.getOSProcessId()));
      const read = (js: string): Promise<unknown> => app!.evaluate((_e, code) => designPages()[0]!.executeJavaScript(code).catch(() => null), js);
      await read('window.beforeCrash = true');
      await app.evaluate(() => designPages()[0]!.forcefullyCrashRenderer());
      await expect.poll(() => existsSync(copy), { timeout: 15_000 }).toBe(true);
      if (pid1 !== pid2) {
        // The shown tab goes on: it answers and keeps its own step.
        expect(await second.evaluate(() => document.body.dataset.state)).toBe('ready');
        expect(await undoLabelOf(app, 1)).toBe(TEXT.menu.undoThis(TEXT.add.label(TEXT.add.box)));
      } else {
        console.log('tabs shared a renderer: the other-tab check skipped');
      }
      expect((await stripOf(app)).map((t) => t.on)).toEqual([false, true]);
      // Switching to the crashed tab finds its page loaded again on A, offering the copy, restored and unsaved.
      await stripPage(app).locator('#strip .tab').nth(0).click();
      await expect.poll(async () => (await stripOf(app!)).map((t) => t.on), { timeout: 10_000 }).toEqual([true, false]);
      await expect.poll(() => read("window.beforeCrash ? 'old page' : document.body.dataset.state"), { timeout: 30_000 }).toBe('ready');
      const askPrefix = TEXT.recovery.ask('A', '\u0000').split('\u0000')[0]!;
      await expect.poll(async () => (await askedBoxes(app!)).filter((b) => b.message.startsWith(askPrefix)).length, { timeout: 10_000 }).toBe(1);
      await expect.poll(async () => (await stripOf(app!)).map((t) => [t.name, t.dirty]), { timeout: 10_000 }).toEqual([
        ['A', true],
        [TEXT.document.untitled, true],
      ]);
      expect(readFileSync(A)).toEqual(Buffer.from(sample));
      expect(existsSync(copy)).toBe(true);
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  });

  /** Whether the first window's shell shows the empty pane. */
  const paneShown = (a: ElectronApplication): Promise<boolean> =>
    a.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.webContents.executeJavaScript(`document.getElementById('empty')?.hidden === false`)) as Promise<boolean>;
  /** The first window's File menu item `label`'s enabled, as the app menu has it now. */
  const fileItemOn = (a: ElectronApplication, label: string): Promise<boolean | undefined> =>
    a.evaluate(({ Menu }, [file, l]) => Menu.getApplicationMenu()?.items.find((i) => i.label === file)?.submenu?.items.find((i) => i.label === l)?.enabled, [TEXT.menu.file, label] as const);

  it('tabs: closing the last tab leaves an empty window', async () => {
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-empty-'));
    const settingsDir = join(root, 'settings');
    mkdirSync(settingsDir);
    const A = join(root, 'A.SoH');
    writeFileSync(A, sample);
    app = await launch({
      args: ['.', A, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const first = await designPage(app);
      await expect.poll(() => first.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      expect(await paneShown(app)).toBe(false);
      await first.locator('#view canvas').click();
      // Ctrl+W on the only tab: the window stays, on its empty pane, with no design page and the app's name as its title.
      expect(await pressIn(app, 'W', ['control'])).toBe('index.html');
      await expect.poll(() => paneShown(app!), { timeout: 10_000 }).toBe(true);
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(0);
      expect(await stripOf(app)).toEqual([]);
      const windows = (): Promise<number> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().length);
      expect(await windows()).toBe(1);
      await expect.poll(() => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getTitle()), { timeout: 10_000 }).toBe(TEXT.app.name);
      // The menu grays what needs a design; New stays on.
      await expect.poll(() => fileItemOn(app!, TEXT.menu.save), { timeout: 10_000 }).toBe(false);
      expect(await fileItemOn(app, TEXT.menu.new)).toBe(true);
      // The shell page holds the keys now; Ctrl+W again changes nothing.
      await expect.poll(() => app!.evaluate(({ webContents }) => webContents.getFocusedWebContents()?.getURL().split('/').pop() ?? null), { timeout: 10_000 }).toBe('shell.html');
      expect(await pressIn(app, 'W', ['control'])).toBe('shell.html');
      await new Promise((r) => setTimeout(r, 300)); // a close that went ahead would be under way by now
      expect(await windows()).toBe(1);
      expect(await paneShown(app)).toBe(true);
      expect(await pageIds(app)).toEqual([]);
      // New Design in the pane: a tab with an untitled design, and the pane hidden.
      await stripPage(app).locator('#empty-new').click();
      await expect.poll(async () => (await stripOf(app!)).map((t) => t.name), { timeout: 10_000 }).toEqual([TEXT.document.untitled]);
      await expect.poll(() => paneShown(app!), { timeout: 10_000 }).toBe(false);
      const fresh = await designPage(app);
      await expect.poll(() => fresh.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await expect.poll(() => fileItemOn(app!, TEXT.menu.save), { timeout: 10_000 }).toBe(true);
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  });

  it('tabs: the empty pane lists recent files', async () => {
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-recent-'));
    const settingsDir = join(root, 'settings');
    mkdirSync(settingsDir);
    writeFileSync(join(settingsDir, 'welcome-shown'), ''); // not the first run, whose settings stand where the recent files do
    const A = join(root, 'Alpha.SoH');
    writeFileSync(A, sample);
    app = await launch({
      args: ['.', A, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const first = await designPage(app);
      await expect.poll(() => first.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await first.locator('#view canvas').click();
      expect(await pressIn(app, 'W', ['control'])).toBe('index.html');
      await expect.poll(() => paneShown(app!), { timeout: 10_000 }).toBe(true);
      const pane = stripPage(app);
      // The opened file is listed (its name and folder, its path as its tooltip), the home folder as ~ in both.
      const home = await app.evaluate(({ app: a }) => a.getPath('home'));
      const shownA = shownFolder(A, home, process.platform);
      await expect.poll(() => pane.locator('#empty-recent .recent').count(), { timeout: 10_000 }).toBe(1);
      expect(await pane.locator('#empty-recent h2').textContent()).toBe(TEXT.empty.recentTitle);
      expect(await pane.locator('#empty-recent .recent-name').textContent()).toBe('Alpha');
      expect(await pane.locator('#empty-recent .recent').getAttribute('title')).toBe(shownA);
      await pane.locator('#empty-recent .recent').click();
      await expect.poll(async () => (await stripOf(app!)).map((t) => t.name), { timeout: 10_000 }).toEqual(['Alpha']);
      await expect.poll(() => paneShown(app!), { timeout: 10_000 }).toBe(false);
      const again = await designPage(app);
      await expect.poll(() => again.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      // The tab's tooltip shows the path the same way.
      await expect.poll(() => pane.locator('#strip .tab').first().getAttribute('title'), { timeout: 10_000 }).toBe(TEXT.tabs.tabTip(shownA, null));
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  });

  it('tabs: a window starts empty, and its keys', async () => {
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-starts-empty-'));
    const settingsDir = join(root, 'settings');
    // A copy of a design never saved, left in the settings folder: the pane says so, in its own words.
    mkdirSync(join(settingsDir, 'recovery'), { recursive: true });
    writeFileSync(join(settingsDir, 'recovery', 'Loose (unsaved).recovery.SoH'), sample);
    app = await launch(
      {
        args: ['.', ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      },
      { empty: true },
    );
    try {
      await expect.poll(() => paneShown(app!), { timeout: 30_000 }).toBe(true);
      expect(await pageIds(app)).toEqual([]);
      // The pane is drawn before Playwright has heard of its page.
      await expect.poll(() => app!.windows().some((w) => w.url().endsWith('shell.html')), { timeout: 10_000 }).toBe(true);
      const pane = stripPage(app);
      await expect.poll(() => pane.locator('#empty-kept h2').textContent().catch(() => null), { timeout: 10_000 }).toBe(TEXT.empty.keptTitle);
      expect(await pane.locator('#empty-new').getAttribute('title')).toBe(withKeys(TEXT.empty.newTip, KEYMAP));
      expect(await pane.locator('#empty-open').getAttribute('title')).toBe(withKeys(TEXT.empty.openTip, KEYMAP));
      expect(await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getTitle())).toBe(TEXT.app.name);
      await app.evaluate(({ dialog }) => {
        const g = globalThis as { opens?: number };
        g.opens = 0;
        dialog.showOpenDialog = (async () => {
          g.opens! += 1;
          return { canceled: true, filePaths: [] };
        }) as unknown as typeof dialog.showOpenDialog;
      });
      // Keys after a click on the pane: Ctrl+O shows the open dialog (cancelled), Ctrl+N makes a tab.
      await pane.locator('#empty h1').click();
      await expect.poll(() => app!.evaluate(({ webContents }) => webContents.getFocusedWebContents()?.getURL().split('/').pop() ?? null), { timeout: 10_000 }).toBe('shell.html');
      expect(await pressIn(app, 'O', ['control'])).toBe('shell.html');
      await expect.poll(() => app!.evaluate(() => (globalThis as { opens?: number }).opens), { timeout: 10_000 }).toBe(1);
      expect(await pageIds(app)).toEqual([]);
      await expect.poll(() => app!.evaluate(({ webContents }) => webContents.getFocusedWebContents()?.getURL().split('/').pop() ?? null), { timeout: 10_000 }).toBe('shell.html');
      expect(await pressIn(app, 'N', ['control'])).toBe('shell.html');
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(1);
      await expect.poll(() => paneShown(app!), { timeout: 10_000 }).toBe(false);
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  });

  it('tabs: quit with an empty window and an unsaved tab asks only about the tab', async () => {
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-quit-empty-'));
    const settingsDir = join(root, 'settings');
    mkdirSync(settingsDir);
    const A = join(root, 'A.SoH');
    writeFileSync(A, sample);
    app = await launch({
      args: ['.', A, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      // Window 1 holds A, edited; a second launch with no file makes window 2, empty.
      await editTab(app, 0);
      await emptyWindowFromLaunch(app);
      expect((await pageIds(app)).length).toBe(1);
      expect(await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().length)).toBe(2);
      const [w1, w2] = await app.evaluate(({ BrowserWindow }) => {
        const all = BrowserWindow.getAllWindows();
        return [all.find((w) => w.contentView.children.length > 0)!.id, all.find((w) => w.contentView.children.length === 0)!.id];
      });
      // The empty window is the one used last, so the quit comes to it first: it closes with no question, then A's tab
      // is asked about (Cancel stops the quit there).
      await stubBoxes(app);
      await boxAnswers(app, ['cancel']);
      const closed = app.evaluate(({ BrowserWindow }, w) => new Promise<void>((r) => BrowserWindow.fromId(w)!.once('closed', () => r())), w2);
      await app.evaluate(({ BrowserWindow, app: electronApp }, w) => {
        BrowserWindow.fromId(w)!.webContents.emit('focus');
        electronApp.quit();
      }, w2);
      await closed;
      await expect.poll(() => askedBoxes(app!), { timeout: 10_000 }).toEqual([{ win: w1, message: TEXT.closeAsk('A') }]);
      await new Promise((r) => setTimeout(r, 300)); // a quit that went on would be closing window 1 by now
      expect(await askedBoxes(app)).toEqual([{ win: w1, message: TEXT.closeAsk('A') }]);
      expect(await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().map((w) => w.id))).toEqual([w1]);
      // Quit again, Don't Save: the app quits, and A is as it was.
      await boxAnswers(app, ['dontSave']);
      const gone = app.waitForEvent('close');
      await app.evaluate(({ app: electronApp }) => electronApp.quit());
      await gone;
      app = null;
      expect(readFileSync(A)).toEqual(Buffer.from(sample));
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  });

  it('windows: a second launch opens an empty window', async () => {
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-second-'));
    const settingsDir = join(root, 'settings');
    mkdirSync(settingsDir);
    const A = join(root, 'A.SoH');
    writeFileSync(A, sample);
    const env = { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH };
    const linux = process.platform === 'linux' ? ['--no-sandbox'] : [];
    app = await launch({ args: ['.', A, ...linux], cwd: appDir, env });
    let late: ChildProcess | null = null;
    try {
      const exe = await app.evaluate(() => process.execPath);
      const shells = () =>
        // Every window is a shell here (no Preferences); a shell still loading has no URL yet.
        app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().map((w) => w.id).sort((x, y) => x - y));
      /** A second Electron on the same app and settings folder: it hands its command line to the running app and exits. */
      const secondLaunch = async (args: string[]): Promise<number | null> => {
        const p = spawn(exe, ['.', ...args, ...linux], { cwd: appDir, env, stdio: 'ignore' });
        late = p;
        const code = await new Promise<number | null>((done, fail) => {
          const t = setTimeout(() => fail(new Error('the second launch did not exit')), 30_000);
          p.once('exit', (c) => {
            clearTimeout(t);
            done(c);
          });
          p.once('error', fail);
        });
        late = null;
        return code;
      };
      const w1 = (await shells())[0]!;
      // No file: the second process exits, and the running app opens a new window with its empty pane, in front.
      expect(await secondLaunch([])).toBe(0);
      await expect.poll(async () => (await shells()).length, { timeout: 10_000 }).toBe(2);
      const w2 = (await shells()).find((w) => w !== w1)!;
      await expect
        .poll(
          () =>
            app!.evaluate(({ BrowserWindow }, w) => {
              const b = BrowserWindow.fromId(w)!;
              if (b.webContents.isLoading()) return false;
              return b.webContents.executeJavaScript(`document.getElementById('empty')?.hidden === false`).catch(() => false) as Promise<boolean>;
            }, w2),
          { timeout: 30_000 },
        )
        .toBe(true);
      expect(await app.evaluate(({ BrowserWindow }, w) => BrowserWindow.fromId(w)!.isVisible(), w2)).toBe(true);
      await expect
        .poll(() => app!.evaluate(({ BrowserWindow, webContents }, w) => webContents.getFocusedWebContents() === BrowserWindow.fromId(w)!.webContents, w2), { timeout: 10_000 })
        .toBe(true);
      expect(await pageIds(app)).toHaveLength(1);
      // Again with A, open in window 1: A's tab is shown there (its page has the focus), and no third window opens.
      // The running app handles the command line before the second process exits, so a window it opened is counted by now.
      expect(await secondLaunch([A])).toBe(0);
      expect(await shells()).toEqual([w1, w2].sort((x, y) => x - y));
      await expect.poll(() => app!.evaluate(({ webContents }) => webContents.getFocusedWebContents() === designPages()[0]), { timeout: 10_000 }).toBe(true);
      expect(await pageIds(app)).toHaveLength(1);
    } finally {
      await cleanUp(
        () => (late === null ? undefined : killTree(late)),
        killApp,
        () => rmSync(root, RM),
      );
    }
  });

  it('about: Help › About Drydock shows the version, licenses and notices', async () => {
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-about-'));
    const settingsDir = join(root, 'settings');
    mkdirSync(settingsDir);
    // An empty window: About works there too.
    app = await launch({ args: ['.', ...(process.platform === 'linux' ? ['--no-sandbox'] : [])], cwd: appDir, env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH } }, { empty: true });
    try {
      await expect.poll(() => paneShown(app!), { timeout: 30_000 }).toBe(true);
      const helpAbout = (): Promise<string> =>
        app!.evaluate(({ Menu }, [top, label]) => {
          const item = Menu.getApplicationMenu()?.items.find((i) => i.label === top)?.submenu?.items.find((i) => i.label === label);
          if (!item) return 'none';
          if (!item.enabled) return 'grayed';
          (item.click as () => void)();
          return 'clicked';
        }, [TEXT.menu.help, TEXT.menu.about] as const);
      const aboutIds = () => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().filter((w) => w.webContents.getURL().endsWith('about.html')).map((w) => w.id));
      expect(await helpAbout()).toBe('clicked');
      await expect.poll(() => app!.windows().some((p) => p.url().endsWith('about.html')), { timeout: 10_000 }).toBe(true);
      const about = app.windows().find((p) => p.url().endsWith('about.html'))!;
      await expect.poll(() => about.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const version = await app.evaluate(({ app: a }) => a.getVersion());
      expect(await about.locator('#version').innerText()).toContain(version);
      expect(await about.locator('#name').innerText()).toBe(TEXT.app.name);
      // The logo loaded (the master icon, from the page's own files)
      expect(await about.locator('#logo').evaluate((i) => (i as HTMLImageElement).naturalWidth)).toBeGreaterThan(0);
      // A short heading a section, in the owner's order, and the fan-made line at the foot
      expect(await about.locator('#sections h2').allInnerTexts()).toEqual([TEXT.about.licenseTitle, TEXT.about.gameTitle, TEXT.about.openShoresTitle, TEXT.about.otherTitle]);
      expect(await about.locator('#unofficial').innerText()).toBe(TEXT.about.unofficial);
      expect(await about.locator('#license-text pre').textContent()).toContain('MIT License');
      expect(await about.locator('#notice-text pre').textContent()).toContain('Shores of Hazeron License');
      expect(await about.locator('#third-party-text pre').textContent()).toContain('three');
      // The long texts start collapsed
      for (const id of ['#license-text', '#notice-text', '#third-party-text']) expect(await about.locator(id).evaluate((d) => (d as HTMLDetailsElement).open)).toBe(false);
      // The page can't navigate itself or open a window
      await about.evaluate(() => {
        window.open('https://example.invalid/');
        location.assign('file:///');
      }).catch(() => undefined);
      await about.evaluate(() => location.assign('https://example.invalid/')).catch(() => undefined);
      // about:blank too (Electron commits it without will-navigate, so the app-wide guard loads the page again after
      // it, navigation-guard.ts). The check waits
      // for the move to about:blank and for the page's return after it, so it can't pass before the move happened.
      await app.evaluate(({ BrowserWindow }) => {
        const w = BrowserWindow.getAllWindows().find((x) => x.webContents.getURL().endsWith('about.html'))!;
        const g = globalThis as { aboutMoves?: string[] };
        g.aboutMoves = [];
        w.webContents.on('did-navigate', (_e, url) => void g.aboutMoves!.push(url === 'about:blank' ? 'blank' : url.endsWith('about.html') ? 'about' : 'other'));
      });
      await about.evaluate(() => location.assign('about:blank')).catch(() => undefined);
      await expect.poll(() => app!.evaluate(() => (globalThis as { aboutMoves?: string[] }).aboutMoves), { timeout: 10_000 }).toEqual(['blank', 'about']);
      await expect.poll(() => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().find((w) => w.webContents.getURL().endsWith('about.html'))?.webContents.isLoading() ?? true), { timeout: 10_000 }).toBe(false);
      expect(await aboutIds()).toHaveLength(1);
      expect(about.url()).toMatch(/about\.html$/);
      if (process.env.DRYDOCK_SHOTS) await about.screenshot({ path: join(process.env.DRYDOCK_SHOTS, 'about.png') });

      // A second Help › About Drydock focuses the same window
      await app.evaluate(({ BrowserWindow }) => {
        const w = BrowserWindow.getAllWindows().find((x) => x.webContents.getURL().endsWith('about.html'))!;
        const g = globalThis as { aboutFocus?: number };
        g.aboutFocus = 0;
        const focus = w.focus.bind(w);
        w.focus = () => {
          g.aboutFocus! += 1;
          focus();
        };
      });
      expect(await helpAbout()).toBe('clicked');
      await expect.poll(() => app!.evaluate(() => (globalThis as { aboutFocus?: number }).aboutFocus), { timeout: 10_000 }).toBe(1);
      expect(await aboutIds()).toHaveLength(1);
      // Esc closes it
      // (the window closes on the key's down, before the press's up reaches it)
      await about.keyboard.press('Escape').catch(() => undefined);
      await expect.poll(aboutIds, { timeout: 10_000 }).toEqual([]);
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  });

  it('opens a design, moves a part, undoes it and saves', async () => {
    app = await launch({
      args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    const win = await designPage(app);
    await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
    await reportRenderPath(win);
    // A new window opens maximized on its screen. Not checked when DRYDOCK_SMOKE_NO_WM=1: the Linux machine sets it, as it
    // runs the app under Xvfb with no window manager, so maximize there has nothing to act on and isMaximized() stays
    // false. A Linux desktop has a window manager and is checked.
    if (process.env.DRYDOCK_SMOKE_NO_WM !== '1') {
      await expect.poll(() => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().map((w) => w.isMaximized())), { timeout: 10_000 }).toEqual([true]);
    }

    await win.keyboard.press('Control+S'); // a clean save
    await expect.poll(() => contents(readFileSync(samplePath)).equals(clean), { timeout: 10_000 }).toBe(true);

    const box = await win.locator('#view canvas').boundingBox();
    if (!box) throw new Error('the view has no canvas');
    const [cx, cy] = [box.x + box.width / 2, box.y + box.height / 2];
    await win.mouse.click(cx, cy); // the centre of the view: the hull after Home
    await expect.poll(() => win.locator('#status').textContent(), { timeout: 10_000 }).toContain(await named(win, 1));
    for (const k of ['g', 'x', '2', 'Enter']) await win.keyboard.press(k);
    await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('ready');
    await win.keyboard.press('Control+S');
    const moved = hullXs(sample).map((x) => x + 2 * FEET_PER_METER);
    await expect.poll(() => near(hullXs(readFileSync(samplePath)), moved), { timeout: 10_000 }).toBe(true);

    await win.keyboard.press('Control+Z');
    await win.keyboard.press('Control+S');
    await expect.poll(() => contents(readFileSync(samplePath)).equals(clean), { timeout: 10_000 }).toBe(true);

    writeFileSync(samplePath, otherBytes); // an outside change
    // Locator.waitFor: `expect(locator).toBeVisible()` is Playwright Test's, not vitest's.
    await win.locator('#disk-banner').waitFor({ state: 'visible', timeout: 10_000 });
    await app.close();
    app = null;
  });
  it('a move follows the pointer off the canvas, and a click there confirms it', async () => {
    // Needs the real window: the listeners are on window, so only a real pointer outside the canvas reaches them.
    writeFileSync(samplePath, sample);
    app = await launch({
      args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    const win = await designPage(app);
    await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
    const box = await win.locator('#view canvas').boundingBox();
    const side = await win.locator('#model-right').boundingBox();
    if (!box || !side) throw new Error('the view or the right column is missing');
    const [cx, cy] = [box.x + box.width / 2, box.y + box.height / 2];
    await win.mouse.click(cx, cy);
    await expect.poll(() => win.locator('#status').textContent(), { timeout: 10_000 }).toContain(await named(win, 1));
    await win.keyboard.press('g');
    await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('transforming');
    await win.mouse.move(cx + 60, cy);
    const onCanvas = await win.locator('#status').textContent();
    // Over the right column, beside the canvas: the status shows a different move, so the pointer is still followed.
    const [sx, sy] = [side.x + side.width / 2, side.y + side.height / 2];
    await win.mouse.move(sx, sy);
    await expect.poll(() => win.locator('#status').textContent(), { timeout: 10_000 }).not.toBe(onCanvas);
    await win.mouse.click(sx, sy);
    await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('ready');
    await win.keyboard.press('Control+S');
    // The sample as written is neither `clean` (a save stores the hull volume) nor what this save writes.
    await expect.poll(() => { const b = contents(readFileSync(samplePath)); return b.equals(clean) || b.equals(contents(sample)); }, { timeout: 10_000 }).toBe(false);
    await app.close();
    app = null;
  });
  it('Claude sees the selection and the camera, and waits while a move is held', async () => {
    // The endpoint on through the settings file; the launcher is spawned as Claude Code would and driven by the SDK's Client.
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-claude-'));
    writeFileSync(join(claudeDir, 'settings.json'), JSON.stringify({ units: 'm', recentProjects: [], lastProject: null, claudeEndpoint: true }));
    writeFileSync(samplePath, sample);
    try {
      app = await launch({
        args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: claudeDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const env = Object.fromEntries(Object.entries(process.env).filter((e): e is [string, string] => e[1] !== undefined));
      // The launcher starts whether the app is up or not, so wait for the app's endpoint before the first call.
      await expect.poll(() => existsSync(join(claudeDir, 'mcp-endpoint.json')), { timeout: 30_000 }).toBe(true);
      for (let attempt = 0; client === null; attempt++) {
        const c = new Client({ name: 'drydock-smoke', version: '0' });
        try {
          await c.connect(new StdioClientTransport({ command: process.execPath, args: [LAUNCHER], env: { ...env, DRYDOCK_USER_DATA: claudeDir } }));
          client = c;
        } catch (err) {
          await c.close().catch(() => undefined);
          if (attempt >= 20) throw err;
          await new Promise((r) => setTimeout(r, 500));
        }
      }
      const call = (name: string, args: Record<string, unknown> = {}) => client!.callTool({ name, arguments: args }, undefined, { timeout: 30_000 });
      const status = (): Promise<string> => win.locator('#status-message').innerText();
      const marks = (): Promise<string | undefined> => win.evaluate(() => document.querySelector<HTMLElement>('#view')?.dataset.claudeMarks);
      const undoLabel = (): Promise<string | null> => undoLabelOf(app!);
      const lift = (label?: string) => ({ ...(label ? { label } : {}), edits: [{ op: 'transformParts', args: [[2], api.translation([0, 0, 3])] }] });

      // click the fin: sweep the canvas until the status names it
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');
      let found = false;
      const gz = await win.locator('#view .axis-gizmo').boundingBox();
      const sh = await win.locator('#model-shelf').boundingBox();
      for (let y = 20; y < box.height - 10 && !found; y += 14) {
        for (let x = 20; x < box.width - 10 && !found; x += 14) {
          // The axis gizmo in the corner takes its own clicks (it turns the view), so the sweep goes round it.
          if (gz && box.x + x >= gz.x && box.x + x <= gz.x + gz.width && box.y + y >= gz.y && box.y + y <= gz.y + gz.height) continue;
          // The tool shelf lies over the view's left edge.
          if (sh && box.x + x <= sh.x + sh.width && box.y + y <= sh.y + sh.height) continue;
          await win.mouse.click(box.x + x, box.y + y);
          found = (await win.locator('#status-selection').innerText()).includes('Mesh');
        }
      }
      expect(found, 'no click in the view picked the fin').toBe(true);
      expect(textOf(await call('get_selection'))).toContain('part 2 (Mesh, group "Fin")');
      expect(textOf(await call('get_design_summary'))).not.toBe('');

      // G: a move starts; Claude's call waits and applies nothing
      await win.keyboard.press('g');
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('transforming');
      let answered = false;
      const first = call('apply_edits', lift()).then((r) => ((answered = true), r));
      first.catch(() => undefined); // a failure before it is awaited is not an unhandled rejection that hides the real one
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.claude.waiting('apply_edits'));
      expect(answered).toBe(false);
      expect(await undoLabel()).not.toBe(TEXT.menu.undoThis('edits'));
      await win.keyboard.press('Escape');
      const r1 = await first;
      expect(textOf(r1)).not.toBe('');
      expect((r1 as { isError?: boolean }).isError ?? false).toBe(false);
      await expect.poll(status, { timeout: 10_000 }).toContain('apply_edits');
      await expect.poll(marks, { timeout: 10_000 }).toBe('2');

      // G again; Claude's call waits; the user's own move, confirmed, lands first
      await win.keyboard.press('g');
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('transforming');
      const second = call('apply_edits', lift('Lift again'));
      second.catch(() => undefined);
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.claude.waiting('apply_edits'));
      for (const k of ['x', '1', 'Enter']) await win.keyboard.press(k);
      await second;
      await expect.poll(undoLabel, { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Lift again'));
      await expect.poll(marks, { timeout: 10_000 }).toBe('2');

      // a click in the view (shift, on empty space, so the selection is not changed) clears the marks
      await win.keyboard.down('Shift');
      await win.mouse.click(box.x + 4, box.y + 4);
      await win.keyboard.up('Shift');
      await expect.poll(marks, { timeout: 10_000 }).toBe('');
      expect(textOf(await call('get_selection'))).toContain('part 2 (Mesh, group "Fin")');
      await win.keyboard.press('Control+Z');
      await expect.poll(undoLabel, { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Move'));
      // back to the saved state, so a normal close asks nothing; the hooks' kill is only the safety net
      for (let i = 0; i < 2; i++) await win.keyboard.press('Control+Z');
      await expect.poll(undoLabel, { timeout: 10_000 }).toBe(TEXT.menu.undo);
      await client?.close();
      client = null;
      await app.close();
      app = null;
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM)); // a failed or timed-out run: nothing is left running
    }
  });
  it('the item panel shows the selected part and a typed move is one undo step', async () => {
    writeFileSync(samplePath, sample);
    app = await launch({
      args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      // The title is read from main, where the OS title bar gets it: Playwright's page.title() never returns in this Electron setup.
      const windowTitle = (): Promise<string> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getTitle());
      const field = (name: string) => win.locator(`#item [data-field="${name}"]`);
      await expect.poll(() => win.locator('#item .note').first().innerText(), { timeout: 10_000 }).toBe(TEXT.item.nothing);
      const canvasBefore = await win.evaluate(() => {
        const c = document.querySelector('#view canvas') as HTMLElement & { __same?: boolean };
        c.__same = true;
        return true;
      });
      expect(canvasBefore).toBe(true);

      // click the fin in View: sweep the canvas until the status names it
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');
      let found = false;
      const gz = await win.locator('#view .axis-gizmo').boundingBox();
      const sh = await win.locator('#model-shelf').boundingBox();
      for (let y = 20; y < box.height - 10 && !found; y += 14) {
        for (let x = 20; x < box.width - 10 && !found; x += 14) {
          // The axis gizmo in the corner takes its own clicks (it turns the view), so the sweep goes round it.
          if (gz && box.x + x >= gz.x && box.x + x <= gz.x + gz.width && box.y + y >= gz.y && box.y + y <= gz.y + gz.height) continue;
          // The tool shelf lies over the view's left edge.
          if (sh && box.x + x <= sh.x + sh.width && box.y + y <= sh.y + sh.height) continue;
          await win.mouse.click(box.x + x, box.y + y);
          found = (await win.locator('#status-selection').innerText()).includes('Mesh');
        }
      }
      expect(found, 'no click in the view picked the fin').toBe(true);
      // the fin's centre is (13, 0, 0) ft, shown in metres
      await expect.poll(() => field('location-x').inputValue(), { timeout: 10_000 }).toBe((13 / FEET_PER_METER).toFixed(3));
      expect(await field('location-z').inputValue()).toBe('0.000');

      // 1 m into Move by Z, Enter: the title shows unsaved changes and Ctrl+Z puts it back
      const cleanTitle = await windowTitle();
      expect(cleanTitle).not.toContain('•');
      await field('moveBy-z').fill('1');
      await field('moveBy-z').press('Enter');
      await expect.poll(() => windowTitle(), { timeout: 10_000 }).toContain('•');
      await expect.poll(() => field('location-z').inputValue(), { timeout: 10_000 }).toBe('1.000');

      // Ctrl+Z inside a field takes back the typing, not the design: the move stays
      await field('moveBy-y').click();
      await field('moveBy-y').pressSequentially('5');
      expect(await field('moveBy-y').inputValue()).toBe('5');
      await win.keyboard.press('Control+Z');
      await expect.poll(() => field('moveBy-y').inputValue(), { timeout: 10_000 }).toBe('');
      expect(await windowTitle()).toContain('•');
      expect(await field('location-z').inputValue()).toBe('1.000');
      await win.keyboard.press('Escape'); // leaves the field; now Ctrl+Z is the design's
      await win.keyboard.press('Control+Z');
      await expect.poll(() => windowTitle(), { timeout: 10_000 }).toBe(cleanTitle);
      await expect.poll(() => field('location-z').inputValue(), { timeout: 10_000 }).toBe('0.000');

      // junk edits nothing and marks the field
      await field('moveBy-x').fill('twelve');
      await field('moveBy-x').press('Enter');
      await expect.poll(() => field('moveBy-x').getAttribute('aria-invalid'), { timeout: 10_000 }).toBe('true');
      expect(await windowTitle()).toBe(cleanTitle);

      // the view is one canvas, kept
      expect(await win.evaluate(() => (document.querySelector('#view canvas') as unknown as { __same?: boolean }).__same)).toBe(true);
      expect(await win.locator('#view canvas').count()).toBe(1);

      // open the Checks tab → the same canvas element is in it and the fin is still selected
      await win.locator('#tabs button[data-id="launch"]').click();
      await win.locator('#checks').waitFor({ state: 'visible', timeout: 10_000 });
      expect(await win.evaluate(() => !!document.querySelector('#launchspace #view canvas'))).toBe(true);
      expect(await win.evaluate(() => (document.querySelector('#view canvas') as unknown as { __same?: boolean }).__same)).toBe(true);
      expect(await win.locator('#view canvas').count()).toBe(1);
      expect(await win.locator('#status-selection').innerText()).toContain('Mesh');
      await app.close();
      app = null;
    } finally {
      await cleanUp(killApp);
    }
  });
  it('the Launch tab counts the problems, marks the new one, jumps to it, and follows an undo', async () => {
    writeFileSync(samplePath, sample);
    app = await launch({
      args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const windowTitle = (): Promise<string> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getTitle());
      const cleanTitle = await windowTitle();
      const tab = win.locator('#tabs button[data-id="launch"]');
      // The sample's first result is in: the tab carries a count.
      await expect.poll(() => tab.innerText(), { timeout: 10_000 }).toMatch(/^Launch \(\d+\)$/);
      const cleanCount = await tab.innerText();

      // open Sample, move the fin into the hull by hand. The fin is picked through its line in Launch (the sample's fin
      // starts outside the hull), then moved in View with G, X and 2 ft (0.6096 m) toward the hull.
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');
      await tab.click();
      const before = win.locator('#checks-list .line[data-problem-key*="mesh-outside-hull"]');
      await expect.poll(() => before.count(), { timeout: 10_000 }).toBe(1);
      expect(await before.locator('.badge.new').count()).toBe(0); // nothing is new right after opening
      await before.click();
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain('Mesh');
      await win.locator('#tabs button[data-id="model"]').click();
      for (const k of ['g', 'x', '-', '0', '.', '6', '0', '9', '6', 'Enter']) await win.keyboard.press(k === '-' ? 'Minus' : k === '.' ? 'Period' : k);
      await expect.poll(() => windowTitle(), { timeout: 10_000 }).toContain('•');

      // → the tab reads "Launch (n)" with n above 0
      await expect.poll(async () => Number(/^Launch \((\d+)\)$/.exec(await tab.innerText())?.[1] ?? 0), { timeout: 10_000 }).toBeGreaterThan(0);

      // open it → the shared canvas is in it, and the new problem's row has the "new" badge
      await tab.click();
      await win.locator('#checks').waitFor({ state: 'visible', timeout: 10_000 });
      expect(await win.evaluate(() => !!document.querySelector('#launchspace #view canvas'))).toBe(true);
      expect(await win.locator('#view canvas').count()).toBe(1);
      // The cause opened above is still open, and its line has the badge.
      const line = win.locator('#checks-list .cause:has(.badge.new) .line');
      await expect.poll(() => line.count(), { timeout: 10_000 }).toBe(1);
      const key = await line.getAttribute('data-problem-key');
      expect(key).toBe('cause mesh-outside-hull');
      expect(await line.getAttribute('aria-expanded')).toBe('true');
      // what nobody would notice, and what couldn't be checked, are behind the button
      expect(await win.locator('#checks-list .cause.detail').count()).toBe(0);
      await win.locator('#checks-details').click();
      expect(await win.locator('#checks-list .cause.detail').count()).toBeGreaterThan(0);
      expect(await win.locator('#checks-list [data-not-checked]').count()).toBeGreaterThan(0);
      await win.locator('#checks-details').click();
      expect(await win.locator('#checks-list .cause.detail').count()).toBe(0);

      // open the line → the fin is selected and #view shows a marker
      await line.click(); // it was open: closed first
      expect(await line.getAttribute('aria-expanded')).toBe('false');
      await win.locator('#tabs button[data-id="model"]').click(); // leave and come back: the list is rebuilt from the same result
      await tab.click();
      await win.mouse.click(box.x + 2, box.y + 2); // a click on empty space clears the selection first
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toBe(TEXT.status.nothingSelected);
      await line.click();
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain('Mesh');
      await expect.poll(() => win.evaluate(() => document.getElementById('view')?.dataset.markers), { timeout: 10_000 }).toBe('1');
      // the open line says what to do
      expect(await win.locator('#checks-list .cause.open .fix').count()).toBe(1);

      // Ctrl+Z → the fin is back at its old place, outside the hull as before: the count is the first one, and the open line's marker stands at the place it has now
      await win.keyboard.press('Control+Z');
      await expect.poll(() => win.evaluate(() => document.getElementById('view')?.dataset.markers), { timeout: 10_000 }).toBe('1');
      await expect.poll(() => tab.innerText(), { timeout: 10_000 }).toBe(cleanCount);
      await expect.poll(() => windowTitle(), { timeout: 10_000 }).toBe(cleanTitle);
      await app.close();
      app = null;
    } finally {
      await cleanUp(killApp);
    }
  });
  it('a handle drag moves along its axis as one undo step; a press in place and Esc change nothing', async () => {
    writeFileSync(samplePath, sample);
    app = await launch({
      args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      const state = (): Promise<string | undefined> => win.evaluate(() => document.body.dataset.state);
      await expect.poll(state, { timeout: 30_000 }).toBe('ready');
      const windowTitle = (): Promise<string> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getTitle());
      const handles = (): Promise<string | undefined> => win.evaluate(() => document.getElementById('view')?.dataset.handles);
      // the toolbar starts on Move
      expect(await win.evaluate(() => document.getElementById('view')?.dataset.tool)).toBe('move');
      expect(await win.locator('#tools button.on').getAttribute('data-tool')).toBe('move');
      // Select, Move, Rotate, Scale, then Measure, Annotate and the Eraser
      expect(await win.locator('#tools button').evaluateAll((bs) => bs.map((b) => (b as HTMLElement).dataset.tool))).toEqual(['select', 'move', 'rotate', 'scale', 'measure', 'annotate', 'eraser']);
      const render = await win.evaluate(() => document.querySelector<HTMLCanvasElement>('#view canvas')?.dataset.render);
      if (render !== 'webgl') {
        // No WebGL (the box): the handles are never drawn, so none can be pressed. Nothing more to try here.
        console.log('handles: no WebGL, drag steps skipped');
        expect(await handles()).toBeUndefined();
        await app.close();
        app = null;
        return;
      }
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');
      // nothing selected → no handles
      expect(await handles()).toBeUndefined();
      // click the hull → the Move arrows are drawn at its pivot
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      await expect.poll(handles, { timeout: 10_000 }).toBeDefined();
      const l = JSON.parse((await handles())!) as { pivot: [number, number]; ends: [number, number][] };
      const [px, py] = l.pivot;
      const [ex, ey] = l.ends[0]!;
      const len = Math.hypot(ex - px, ey - py);
      expect(len, 'the X arrow faces the camera in the opening view').toBeGreaterThan(30);
      const [ux, uy] = [(ex - px) / len, (ey - py) / len]; // the X arrow's way on screen
      const onX: [number, number] = [box.x + px + ux * len * 0.7, box.y + py + uy * len * 0.7];
      const cleanTitle = await windowTitle();
      expect(cleanTitle).not.toContain('•');

      // press and release on the X arrow without moving → no edit, the hull stays selected
      await win.mouse.move(onX[0], onX[1]);
      await win.mouse.down();
      await expect.poll(state, { timeout: 10_000 }).toBe('transforming');
      await win.mouse.up();
      await expect.poll(state, { timeout: 10_000 }).toBe('ready');
      await expect.poll(() => windowTitle(), { timeout: 10_000 }).toBe(cleanTitle);
      await noStepLeft(win, app);
      await expect.poll(() => windowTitle(), { timeout: 10_000 }).toBe(cleanTitle);
      expect(await win.locator('#status-selection').innerText()).toContain(await named(win, 1));

      // drag the X arrow on a slant → the status says Move along X; release → one edit that moves X only
      await win.mouse.move(onX[0], onX[1]);
      await win.mouse.down();
      for (let i = 1; i <= 6; i++) await win.mouse.move(onX[0] + ux * 12 * i - uy * 5 * i, onX[1] + uy * 12 * i + ux * 5 * i);
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 10_000 }).toMatch(new RegExp(`^${esc(TEXT.transform.alongAxis(TEXT.transform.move, TEXT.ship.axisName(0), ''))}`));
      await win.mouse.up();
      await expect.poll(state, { timeout: 10_000 }).toBe('ready');
      await expect.poll(() => windowTitle(), { timeout: 10_000 }).toContain('•');
      await win.keyboard.press('Control+S');
      // Until the save lands: the file holds the sample as written, which is no longer `clean` (the save stores the hull volume).
      await expect.poll(() => near(hullCoords(readFileSync(samplePath), 0), hullCoords(sample, 0)), { timeout: 10_000 }).toBe(false);
      const saved = readFileSync(samplePath);
      expect(near(hullCoords(saved, 1), hullCoords(sample, 1))).toBe(true);
      expect(near(hullCoords(saved, 2), hullCoords(sample, 2))).toBe(true);
      expect(near(hullCoords(saved, 0), hullCoords(sample, 0))).toBe(false);
      // Ctrl+Z → one step takes the whole drag back
      await win.keyboard.press('Control+Z');
      await win.keyboard.press('Control+S');
      await expect.poll(() => contents(readFileSync(samplePath)).equals(clean), { timeout: 10_000 }).toBe(true);
      // The file is written before the page hears the save went through and marks the design saved, so the title
      // follows a moment after the file.
      await expect.poll(() => windowTitle(), { timeout: 10_000 }).not.toContain('•');
      const savedTitle = await windowTitle();

      // drag, then Esc before the release → nothing changes, and the release that follows picks nothing
      await expect.poll(handles, { timeout: 10_000 }).toBeDefined();
      await win.mouse.move(onX[0], onX[1]);
      await win.mouse.down();
      await win.mouse.move(onX[0] + ux * 60, onX[1] + uy * 60);
      await expect.poll(state, { timeout: 10_000 }).toBe('transforming');
      await win.keyboard.press('Escape');
      await expect.poll(state, { timeout: 10_000 }).toBe('ready');
      await win.mouse.up();
      await expect.poll(() => windowTitle(), { timeout: 10_000 }).toBe(savedTitle);
      await noStepLeft(win, app);
      await expect.poll(() => windowTitle(), { timeout: 10_000 }).toBe(savedTitle);
      expect(await win.locator('#status-selection').innerText()).toContain(await named(win, 1));

      // the Scale tool's white circle, dragged outward → one edit that resizes all three axes evenly
      await win.locator('#tools button[data-tool="scale"]').click();
      await expect.poll(handles, { timeout: 10_000 }).toBeDefined();
      const sl = JSON.parse((await handles())!) as { pivot: [number, number]; ends: [number, number][]; even: number };
      const span = (bytes: Uint8Array, axis: 0 | 1 | 2): number => {
        const c = hullCoords(bytes, axis);
        return Math.max(...c) - Math.min(...c);
      };
      // away from the arrows: opposite their average way on screen
      let [ax, ay] = [0, 0];
      for (const [x, y] of sl.ends) {
        const n = Math.hypot(x - sl.pivot[0], y - sl.pivot[1]) || 1;
        ax -= (x - sl.pivot[0]) / n;
        ay -= (y - sl.pivot[1]) / n;
      }
      const an = Math.hypot(ax, ay);
      const away = (r: number): [number, number] => [box.x + sl.pivot[0] + (ax / an) * r, box.y + sl.pivot[1] + (ay / an) * r];
      await win.mouse.move(...away(sl.even));
      await win.mouse.down();
      for (let i = 1; i <= 6; i++) await win.mouse.move(...away(sl.even + 6 * i));
      await win.mouse.up();
      await expect.poll(state, { timeout: 10_000 }).toBe('ready');
      await win.keyboard.press('Control+S');
      await expect.poll(() => contents(readFileSync(samplePath)).equals(clean), { timeout: 10_000 }).toBe(false);
      const evenly = readFileSync(samplePath);
      const k = [0, 1, 2].map((a) => span(evenly, a as 0 | 1 | 2) / span(sample, a as 0 | 1 | 2));
      expect(k[0]).toBeGreaterThan(1.1);
      expect(k[1]).toBeCloseTo(k[0]!, 6);
      expect(k[2]).toBeCloseTo(k[0]!, 6);
      await win.keyboard.press('Control+Z');
      await win.keyboard.press('Control+S');
      await expect.poll(() => contents(readFileSync(samplePath)).equals(clean), { timeout: 10_000 }).toBe(true);
      // Shift held on the X box → the other two axes resize, X stays
      const xBox: [number, number] = [box.x + sl.ends[0]![0], box.y + sl.ends[0]![1]];
      await win.keyboard.down('Shift');
      await win.mouse.move(...xBox);
      await win.mouse.down();
      for (let i = 1; i <= 6; i++) await win.mouse.move(xBox[0] + ux * 8 * i, xBox[1] + uy * 8 * i);
      await win.mouse.up();
      await win.keyboard.up('Shift');
      await expect.poll(state, { timeout: 10_000 }).toBe('ready');
      await win.keyboard.press('Control+S');
      await expect.poll(() => near(hullCoords(readFileSync(samplePath), 1), hullCoords(sample, 1)), { timeout: 10_000 }).toBe(false);
      const other = readFileSync(samplePath);
      expect(span(other, 0)).toBeCloseTo(span(sample, 0), 6);
      expect(span(other, 1) / span(sample, 1)).toBeGreaterThan(1.05);
      expect(span(other, 2) / span(sample, 2)).toBeCloseTo(span(other, 1) / span(sample, 1), 6);
      await win.keyboard.press('Control+Z');
      await win.keyboard.press('Control+S');
      await expect.poll(() => contents(readFileSync(samplePath)).equals(clean), { timeout: 10_000 }).toBe(true);

      // the Rotate and Scale tools show their handles; Select shows none
      await win.locator('#tools button[data-tool="rotate"]').click();
      expect(await win.evaluate(() => document.getElementById('view')?.dataset.tool)).toBe('rotate');
      await expect.poll(handles, { timeout: 10_000 }).toBeDefined();
      await win.locator('#tools button[data-tool="scale"]').click();
      expect(await win.locator('#tools button.on').getAttribute('data-tool')).toBe('scale');
      await win.locator('#tools button[data-tool="select"]').click();
      await expect.poll(handles, { timeout: 10_000 }).toBeUndefined();
      expect(await windowTitle()).toBe(savedTitle);
      await app.close();
      app = null;
    } finally {
      await cleanUp(killApp);
    }
  });
  it('a tab switch keeps the view the same size and drops no frame: every frame around it shows the drawn view', async () => {
    writeFileSync(samplePath, sample);
    app = await launch({
      args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const render = await win.evaluate(() => document.querySelector<HTMLCanvasElement>('#view canvas')?.dataset.render);
      if (render !== 'webgl') {
        console.log('tab switch frames: no WebGL, nothing drawn to check');
        return;
      }
      /**
       * Clicks tab `id` and grabs every frame the window shows for half a second around it (the page's screencast, one
       * frame per paint). A frame shows the drawn view when the canvas holds the view's gradient: lighter at its top
       * than at its bottom. A canvas cleared and not drawn again before it was shown is the page's flat background
       * there instead. Also gives the view's size before and after.
       */
      const cdp = await win.context().newCDPSession(win);
      const around = async (id: string): Promise<{ frames: number; blank: number; before: number[]; after: number[] }> => {
        const before = (await win.locator('#view canvas').boundingBox())!;
        const shots: Buffer[] = [];
        const take = (f: { data: string; sessionId: number }): void => {
          shots.push(Buffer.from(f.data, 'base64'));
          void cdp.send('Page.screencastFrameAck', { sessionId: f.sessionId }).catch(() => undefined);
        };
        cdp.on('Page.screencastFrame', take);
        await cdp.send('Page.startScreencast', { format: 'png', everyNthFrame: 1 });
        await win.waitForTimeout(150);
        await win.locator(`#tabs button[data-id="${id}"]`).click();
        await win.waitForTimeout(350);
        await cdp.send('Page.stopScreencast');
        cdp.off('Page.screencastFrame', take);
        const after = (await win.locator('#view canvas').boundingBox())!;
        const vw = await win.evaluate(() => window.innerWidth);
        // Inside the view in both layouts: just in from its top right corner and its bottom left, clear of the
        // tool shelf (top left) and the axis gizmo (bottom right).
        const top = Math.max(before.y, after.y) + 3;
        const bottom = Math.min(before.y + before.height, after.y + after.height) - 3;
        const left = Math.max(before.x, after.x) + 48;
        const right = Math.min(before.x + before.width, after.x + after.width) - 4;
        let blank = 0;
        for (const shot of shots) {
          const px = readPng(shot);
          const k = px.width / vw;
          const lum = (x: number, y: number): number => px.at(Math.round(x * k), Math.round(y * k)).reduce((a, c) => a + c, 0);
          if (lum(right, top) - lum(left, bottom) < 12) blank++;
        }
        return { frames: shots.length, blank, before: [before.width, before.height], after: [after.width, after.height] };
      };
      // let the first frames settle, then go round the three tabs twice
      await win.waitForTimeout(500);
      let was = 'model';
      for (const id of ['model', 'launch', 'systems', 'launch', 'model', 'systems']) {
        const r = await around(id);
        expect(r.frames, `frames grabbed around the switch to ${id}`).toBeGreaterThan(0);
        expect(r.blank, `blank frames around the switch to ${id} (of ${r.frames})`).toBe(0);
        // Systems has a column of its own width, wide enough for its sliders; between the other tabs the view keeps its size.
        if (id !== 'systems' && was !== 'systems') expect(r.after, `the view's size on the switch to ${id}`).toEqual(r.before);
        else expect(r.after[1], `the view's height on the switch to ${id}`).toBe(r.before[1]);
        was = id;
      }
    } finally {
      await cleanUp(killApp);
    }
  });
  it('the Model tab holds the shared view with its header, shelf and right panel; the status bar shows the budget', async () => {
    writeFileSync(samplePath, sample);
    app = await launch({
      args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      const state = (): Promise<string | undefined> => win.evaluate(() => document.body.dataset.state);
      await expect.poll(state, { timeout: 30_000 }).toBe('ready');
      const tool = (): Promise<string | undefined> => win.evaluate(() => document.getElementById('view')?.dataset.tool);
      const budget = win.locator('#status-budget');
      const sampleBudget = budgetOf({ result: api.allChecks(api.loadDesign(sample)), newKeys: new Set(), updating: false, failed: null });
      expect(sampleBudget).not.toBeNull();
      const expected = budgetText(sampleBudget);
      // The sample's budget line: its triangle count, and its share of the memory limit
      expect(expected).toContain(grouped(sampleBudget!.triangles));
      expect(expected).toContain(String(Math.round((sampleBudget!.bytes / sampleBudget!.limit) * 100)));

      // open Sample → the Model tab is there, between View and Interior, which comes before Surface (Systems comes after it since Systems S1); the status bar's right end reads the sample's budget
      expect(await win.locator('#tabs button[data-id]').evaluateAll((bs) => bs.map((b) => (b as HTMLElement).dataset.id))).toEqual(['model', 'surface', 'interior', 'systems', 'launch']);
      expect(await win.locator('#tabs button[data-id="model"]').innerText()).toBe(TEXT.page.modelTab);
      // The budget first; the palette line follows it on every tab since Surface A Task 6.
      await expect.poll(async () => (await budget.innerText()).split('; ')[0], { timeout: 30_000 }).toBe(expected);
      await expect.poll(async () => (await budget.innerText()).split('; ')[1] ?? '', { timeout: 30_000 }).toMatch(/ of 15 slots, /);
      expect(await budget.evaluate((el) => el.dataset.level)).toBe('ok');
      // the body's font is Inter, and the bundled file loaded
      expect(await win.evaluate(() => getComputedStyle(document.body).fontFamily)).toMatch(/^"?Inter"?,/);
      const inter = await win.evaluate(async () => {
        await document.fonts.load('12px Inter');
        return [...document.fonts].filter((f) => f.family.replace(/["']/g, '') === 'Inter').map((f) => f.status);
      });
      expect(inter).toContain('loaded');

      // open the Model tab → the shared canvas is in it, with the header, the shelf and the right panel
      await win.evaluate(() => void (document.querySelector<HTMLCanvasElement>('#view canvas')!.dataset.smoke = 'same'));
      await win.locator('#tabs button[data-id="model"]').click();
      for (const id of ['#model-header', '#model-shelf', '#model-right']) expect(await win.locator(id).count(), id).toBe(1);
      expect(await win.evaluate(() => document.querySelector<HTMLCanvasElement>('#model-stage #view canvas')?.dataset.smoke)).toBe('same');
      expect(await win.locator('#model-right #item').count()).toBe(1);
      // the shelf holds #tools with its four handle buttons, Measure, Annotate and the Eraser, and they work as in the View
      expect(await win.locator('#model-shelf #tools button').count()).toBe(7);
      expect(await win.locator('#view #tools').count()).toBe(0);
      await win.locator('#model-shelf #tools button[data-tool="rotate"]').click();
      expect(await tool()).toBe('rotate');
      await win.locator('#model-shelf #tools button[data-tool="move"]').click();
      expect(await tool()).toBe('move');
      // Shift+Space at the pointer → the tool menu with each tool's letter; M picks Measure, then G Move
      const canvasBox = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.move(canvasBox.x + canvasBox.width / 3, canvasBox.y + canvasBox.height / 3);
      await nextFrame(win); // pointer moves reach the page with the next frame, keys at once
      await win.keyboard.press('Shift+Space');
      const toolMenu = win.locator('#view .floating-menu');
      await expect.poll(() => toolMenu.count(), { timeout: 10_000 }).toBe(1);
      expect(await toolMenu.locator('.fm-title').innerText()).toBe(TEXT.tools.menu);
      expect(await toolMenu.locator('.fm-key').allInnerTexts()).toEqual(['W', 'G', 'R', 'S', 'M', 'L']);
      expect(await toolMenu.locator('button[data-id="loft"]').isDisabled()).toBe(false);
      const menuBox = (await toolMenu.boundingBox())!;
      expect(Math.abs(menuBox.x - (canvasBox.x + canvasBox.width / 3))).toBeLessThan(2);
      await win.keyboard.press('m');
      expect(await toolMenu.count()).toBe(0);
      expect(await tool()).toBe('measure');
      await win.keyboard.press('Shift+Space');
      await win.keyboard.press('g');
      expect(await tool()).toBe('move');
      const shelf = await win.locator('#model-shelf').boundingBox();
      expect(shelf?.width).toBe(36);
      // its 28 px buttons fit inside it: 4 px padding each side, and the edge line takes no room from them
      expect((await win.locator('#model-shelf #tools').boundingBox())?.width).toBe(28);
      // The right panel starts at its share of the window's width (Task 9s item 20, 67a1b423): 480 px at 2560.
      const startWidth = startRightWidth(await win.evaluate(() => window.innerWidth));
      expect(Math.abs((await win.locator('#model-right').boundingBox())!.width - startWidth), `the right panel starts at ${startWidth} px`).toBeLessThan(1);
      expect((await win.locator('#model-header').boundingBox())?.height).toBe(26);
      // the active tool's name shows beside its icon, only that tool's, and floats: the view's and the shelf's size stay
      const visibleLabels = (): Promise<string[]> =>
        win.evaluate(() => [...document.querySelectorAll<HTMLElement>('#model-shelf button .label')].filter((l) => l.getBoundingClientRect().width > 0).map((l) => l.textContent ?? ''));
      const viewBox = await win.locator('#view').boundingBox();
      expect(await visibleLabels()).toEqual([TEXT.tools.move]);
      await win.locator('#model-shelf #tools button[data-tool="rotate"]').click();
      expect(await visibleLabels()).toEqual([TEXT.tools.rotate]);
      await win.locator('#model-shelf #tools button[data-tool="measure"]').click();
      expect(await visibleLabels()).toEqual([TEXT.measure.tool]);
      expect(await win.locator('#view').boundingBox()).toEqual(viewBox);
      expect((await win.locator('#model-shelf').boundingBox())?.width).toBe(36);
      await win.locator('#model-shelf #tools button[data-tool="move"]').click();
      expect(await visibleLabels()).toEqual([TEXT.tools.move]);
      // the right panel's splitter: 4 px wide, all 4 px of it live to the pointer, and it stays put when the panel scrolls
      const splitterHits = (): Promise<{ box: [number, number, number, number]; hits: boolean[] }> =>
        win.evaluate(() => {
          const s = document.querySelector<HTMLElement>('#modelspace .splitter')!;
          const r = s.getBoundingClientRect();
          const y = r.top + r.height / 2;
          const hits = [0, 1, 2, 3].map((i) => document.elementFromPoint(r.left + i + 0.5, y) === s);
          return { box: [r.left, r.top, r.width, r.height] as [number, number, number, number], hits };
        });
      const before = await splitterHits();
      expect(before.box[2]).toBe(4);
      expect(before.hits).toEqual([true, true, true, true]);
      const panelLeft = (await win.locator('#model-right').boundingBox())!.x;
      expect(before.box[0]).toBeLessThanOrEqual(panelLeft);
      expect(before.box[0] + 4).toBeGreaterThan(panelLeft);
      await win.evaluate(() => {
        const tall = document.createElement('div');
        tall.id = 'smoke-tall';
        tall.style.height = '3000px';
        document.querySelector('#model-right [data-group="tool"] .gb')!.append(tall);
        const right = document.getElementById('model-right')!;
        right.scrollTop = right.scrollHeight;
      });
      expect(await win.evaluate(() => document.getElementById('model-right')!.scrollTop)).toBeGreaterThan(0);
      expect(await splitterHits()).toEqual(before);
      await win.evaluate(() => {
        document.getElementById('smoke-tall')!.remove();
        document.getElementById('model-right')!.scrollTop = 0;
      });

      // move the hull by hand in the Model tab → one edit, and the budget reads the same (a move adds no triangles)
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      for (const k of ['g', 'x', '2', 'Enter']) await win.keyboard.press(k);
      await expect.poll(state, { timeout: 10_000 }).toBe('ready');
      await win.keyboard.press('Control+S');
      const moved = hullXs(sample).map((x) => x + 2 * FEET_PER_METER);
      await expect.poll(() => near(hullXs(readFileSync(samplePath)), moved), { timeout: 10_000 }).toBe(true);
      await expect.poll(() => budget.evaluate((el) => el.classList.contains('updating')), { timeout: 30_000 }).toBe(false);
      expect((await budget.innerText()).split('; ')[0]).toBe(expected);

      // on Systems → the header and the shelf stay where they were, without the shape tools, and the tools still work
      await win.locator('#tabs button[data-id="systems"]').click();
      expect(await win.locator('#model-header').count()).toBe(1);
      expect(await win.evaluate(() => document.getElementById('tools')?.parentElement?.id)).toBe('model-shelf');
      expect(await win.locator('#model-shelf #shelf-shape').isHidden()).toBe(true);
      expect(await win.locator('#model-shelf .shelf-divider').isHidden()).toBe(true);
      expect(await win.locator('#model-right').count()).toBe(0);
      await win.locator('#tools button[data-tool="scale"]').click();
      expect(await tool()).toBe('scale');
      expect(await win.locator('#tools button.on').getAttribute('data-tool')).toBe('scale');
      // the tool menu works here too, with Loft on offer as on every tab
      await win.keyboard.press('Shift+Space');
      expect(await win.locator('#view .floating-menu button[data-id="loft"]').isDisabled()).toBe(false);
      await win.keyboard.press('Escape');
      expect(await win.locator('#view .floating-menu').count()).toBe(0);
      await app.close();
      app = null;
    } finally {
      await cleanUp(killApp);
    }
  });
  it('a right press cancels a handle drag with no edit; Claude waits during the drag and goes on after', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-claude-'));
    writeFileSync(join(claudeDir, 'settings.json'), JSON.stringify({ units: 'm', recentProjects: [], lastProject: null, claudeEndpoint: true }));
    writeFileSync(samplePath, sample);
    try {
      app = await launch({
        args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: claudeDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      const state = (): Promise<string | undefined> => win.evaluate(() => document.body.dataset.state);
      await expect.poll(state, { timeout: 30_000 }).toBe('ready');
      const render = await win.evaluate(() => document.querySelector<HTMLCanvasElement>('#view canvas')?.dataset.render);
      if (render !== 'webgl') {
        console.log('handles: no WebGL, right-press steps skipped');
        await app.close();
        app = null;
        return;
      }
      const env = Object.fromEntries(Object.entries(process.env).filter((e): e is [string, string] => e[1] !== undefined));
      // The launcher starts whether the app is up or not, so wait for the app's endpoint before the first call.
      await expect.poll(() => existsSync(join(claudeDir, 'mcp-endpoint.json')), { timeout: 30_000 }).toBe(true);
      for (let attempt = 0; client === null; attempt++) {
        const c = new Client({ name: 'drydock-smoke', version: '0' });
        try {
          await c.connect(new StdioClientTransport({ command: process.execPath, args: [LAUNCHER], env: { ...env, DRYDOCK_USER_DATA: claudeDir } }));
          client = c;
        } catch (err) {
          await c.close().catch(() => undefined);
          if (attempt >= 20) throw err;
          await new Promise((r) => setTimeout(r, 500));
        }
      }
      const status = (): Promise<string> => win.locator('#status-message').innerText();
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');

      // click the hull → its Move handles show
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      await expect.poll(() => win.evaluate(() => document.getElementById('view')?.dataset.handles), { timeout: 10_000 }).toBeDefined();
      const x = await onXArrow(win);
      if (!x) throw new Error('no handles drawn');

      // drag the X arrow → transforming; Claude's edit waits and applies nothing
      await win.mouse.move(x.at[0], x.at[1]);
      await win.mouse.down();
      await win.mouse.move(x.at[0] + x.way[0] * 60, x.at[1] + x.way[1] * 60);
      await expect.poll(status, { timeout: 10_000 }).toMatch(new RegExp(`^${esc(TEXT.transform.alongAxis(TEXT.transform.move, TEXT.ship.axisName(0), ''))}`));
      expect(await state()).toBe('transforming');
      let answered = false;
      const lift = { edits: [{ op: 'transformParts', args: [[2], api.translation([0, 0, 3])] }] };
      const call = client!.callTool({ name: 'apply_edits', arguments: lift }, undefined, { timeout: 30_000 }).then((r) => ((answered = true), r));
      call.catch(() => undefined);
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.claude.waiting('apply_edits'));
      expect(answered).toBe(false);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);

      // a right press while the left is held → the drag is cancelled and Claude's call goes on
      await win.mouse.down({ button: 'right' });
      await expect.poll(state, { timeout: 10_000 }).toBe('ready');
      await win.mouse.up({ button: 'right' });
      await win.mouse.up();
      const r = await call;
      expect((r as { isError?: boolean }).isError ?? false).toBe(false);
      // only Claude's step is in the history: one Ctrl+Z empties it, so the drag made none
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('edits'));
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      expect(await win.locator('#status-selection').innerText()).toContain(await named(win, 1));
      await client?.close();
      client = null;
      await app.close();
      app = null;
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM));
    }
  });
  it('Claude and the user edit one design with one undo history', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-claude-'));
    writeFileSync(join(claudeDir, 'settings.json'), JSON.stringify({ claudeEndpoint: true }));
    writeFileSync(samplePath, sample);
    try {
      app = await launch({
        args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: claudeDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const env = Object.fromEntries(Object.entries(process.env).filter((e): e is [string, string] => e[1] !== undefined));
      // The launcher starts whether the app is up or not, so wait for the app's endpoint before the first call.
      await expect.poll(() => existsSync(join(claudeDir, 'mcp-endpoint.json')), { timeout: 30_000 }).toBe(true);
      for (let attempt = 0; client === null; attempt++) {
        const c = new Client({ name: 'drydock-smoke', version: '0' });
        try {
          await c.connect(new StdioClientTransport({ command: process.execPath, args: [LAUNCHER], env: { ...env, DRYDOCK_USER_DATA: claudeDir } }));
          client = c;
        } catch (err) {
          await c.close().catch(() => undefined);
          if (attempt >= 20) throw err;
          await new Promise((r) => setTimeout(r, 500));
        }
      }
      const call = (name: string, args: Record<string, unknown> = {}) => client!.callTool({ name, arguments: args }, undefined, { timeout: 30_000 });
      const isError = (r: unknown): boolean => (r as { isError?: boolean }).isError ?? false;

      // click the hull → Claude sees it selected
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      expect(textOf(await call('get_selection'))).toContain('part 1 (Hull)');

      // G X 2 Enter by hand, then Claude lifts the fin: Claude's answer names the design and the hand move
      for (const k of ['g', 'x', '2', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      const lifted = await call('apply_edits', { edits: [{ op: 'transformParts', args: [[2], api.translation([0, 0, 2])] }], label: 'Lift the fin' });
      expect(isError(lifted)).toBe(false);
      expect(textOf(lifted).startsWith('Design: Sample')).toBe(true);
      expect(textOf(lifted)).toContain('moved part 1');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Lift the fin'));

      // Ctrl+Z twice takes back Claude's step and the hand move; Ctrl+S → the file is the sample again. The file is
      // dated long ago first, so only a save that happens makes it new.
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      utimesSync(samplePath, 1000, 1000);
      await win.keyboard.press('Control+S');
      await expect.poll(() => statSync(samplePath).mtimeMs, { timeout: 10_000 }).toBeGreaterThan(1000 * 1000);
      expect(contents(readFileSync(samplePath)).equals(clean)).toBe(true);
      expect(await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getTitle())).not.toContain('•');

      // the script sandbox's wasm is found in the built app, and so are the core's fonts
      const one = await call('run_script', { code: 'return 1;', description: 'Return one' });
      expect(isError(one), textOf(one)).toBe(false);
      const lettering = await call('run_script', { code: "return api.generateTexture('lettering', { text: 'A', font: 'sans' }).size;", description: 'Letter A' });
      expect(isError(lettering), textOf(lettering)).toBe(false);

      // the window's view, as one image
      const view = await call('render_view', { view: 'window' });
      expect(isError(view), textOf(view)).toBe(false);
      expect(((view as { content?: { type: string }[] }).content ?? []).filter((c) => c.type === 'image')).toHaveLength(1);

      // the Checks tab has a line for every cause of what the checks find in the design as it is now
      const now = api.loadDesign(readFileSync(samplePath));
      const expected = api.problemCauses(now, api.EMPTY_COMPANION, api.allChecks(now).problems).causes.length;
      expect(expected).toBeGreaterThan(0);
      await win.locator('#tabs button[data-id="launch"]').click();
      await win.locator('#checks').waitFor({ state: 'visible', timeout: 10_000 });
      await win.locator('#checks-details').click();
      const rows = win.locator('#checks-list .cause');
      await expect.poll(() => rows.count(), { timeout: 10_000 }).toBe(expected);
      await client?.close();
      client = null;
      await app.close();
      app = null;
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM));
    }
  });
  it('unsaved work is kept when the page crashes', async () => {
    writeFileSync(samplePath, sample);
    const copy = join(dir, 'Sample.recovery.SoH');
    rmSync(copy, { force: true });
    app = await launch({
      args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      // No test hook in the app: main's questions are answered Restore (the first button), in its dialog or the native box.
      await app.evaluate(() => {
        const asked: string[] = [];
        (globalThis as { asked?: string[] }).asked = asked;
        (globalThis as Answering).answerQuestion = (opts: { message?: string }) => {
          asked.push(opts.message ?? '');
          return 0;
        };
      });
      const asked = (): Promise<string[]> => app!.evaluate(() => (globalThis as { asked?: string[] }).asked ?? []);
      const windowTitle = (): Promise<string> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getTitle());
      // Read through main: the page is replaced when it reloads. A page marked before the crash is not the reloaded one.
      const pageState = (): Promise<unknown> =>
        app!.evaluate(() => designPages()[0]!.executeJavaScript("window.beforeCrash ? 'old page' : document.body.dataset.state").catch(() => null));
      await win.evaluate(() => void ((window as unknown as { beforeCrash: boolean }).beforeCrash = true));

      // move the hull by hand: unsaved
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      for (const k of ['g', 'x', '2', 'Enter']) await win.keyboard.press(k);
      await expect.poll(windowTitle, { timeout: 10_000 }).toContain('•');
      expect(existsSync(copy)).toBe(false);

      // the page crashes → the copy appears beside the design, with the hull 2 m along X; the design is untouched
      await app.evaluate(() => designPages()[0]!.forcefullyCrashRenderer());
      await expect.poll(() => existsSync(copy), { timeout: 15_000 }).toBe(true);
      const moved = hullXs(sample).map((x) => x + 2 * FEET_PER_METER);
      expect(near(hullXs(readFileSync(copy)), moved)).toBe(true);
      expect(readFileSync(samplePath)).toEqual(Buffer.from(sample));

      // the window reloads on Sample.SoH, is offered the copy, and with Restore shows it unsaved
      await expect.poll(pageState, { timeout: 30_000 }).toBe('ready');
      const askPrefix = TEXT.recovery.ask('Sample', '\u0000').split('\u0000')[0]!;
      expect((await asked()).filter((m) => m.startsWith(askPrefix))).toHaveLength(1);
      await expect.poll(windowTitle, { timeout: 10_000 }).toContain('•');
      expect(await windowTitle()).toContain('Sample');
      expect(readFileSync(samplePath)).toEqual(Buffer.from(sample));
      expect(existsSync(copy)).toBe(true); // kept until a save

      // Ctrl+S (sent through main to the reloaded page) → the file holds the restored move, and the copy is gone
      await app.evaluate(() => {
        const wc = designPages()[0]!;
        wc.sendInputEvent({ type: 'keyDown', keyCode: 'S', modifiers: ['control'] });
        wc.sendInputEvent({ type: 'keyUp', keyCode: 'S', modifiers: ['control'] });
      });
      await expect.poll(() => near(hullXs(readFileSync(samplePath)), moved), { timeout: 10_000 }).toBe(true);
      await expect.poll(() => existsSync(copy), { timeout: 10_000 }).toBe(false);
      await expect.poll(windowTitle, { timeout: 10_000 }).not.toContain('•');
      await app.close();
      app = null;
    } finally {
      await cleanUp(killApp, () => rmSync(copy, { force: true }));
    }
  });
  it('a design tab whose page moves itself to about:blank comes back as the app page on its file, its unsaved work offered', async () => {
    writeFileSync(samplePath, sample);
    // The ship as no Drydock has saved it: with the copy of an earlier test's notes on this PC, opening it asks about them.
    rmSync(join(tmpSettings, 'companions'), RM);
    const copy = join(dir, 'Sample.recovery.SoH');
    rmSync(copy, { force: true });
    app = await launch({
      args: ['.', samplePath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await app.evaluate(() => {
        const asked: string[] = [];
        (globalThis as { asked?: string[] }).asked = asked;
        (globalThis as Answering).answerQuestion = (opts: { message?: string }) => {
          asked.push(opts.message ?? '');
          return 0;
        };
      });
      const asked = (): Promise<string[]> => app!.evaluate(() => (globalThis as { asked?: string[] }).asked ?? []);
      const windowTitle = (): Promise<string> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getTitle());
      // Read through main: the tab's page, its URL's last part and its state, or 'old page' for the one marked before.
      const pageNow = (): Promise<unknown> =>
        app!.evaluate(async () => {
          const wc = designPages()[0];
          if (!wc) return null;
          const state = await wc.executeJavaScript("window.beforeMove ? 'old page' : document.body?.dataset.state ?? null").catch(() => null);
          return [wc.getURL().split('/').pop(), state];
        });
      await win.evaluate(() => void ((window as unknown as { beforeMove: boolean }).beforeMove = true));

      // An unsaved move of the hull.
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      for (const k of ['g', 'x', '2', 'Enter']) await win.keyboard.press(k);
      await expect.poll(windowTitle, { timeout: 10_000 }).toContain('•');

      // The page moves itself to about:blank: Electron commits it, and main takes the tab back to the app page, not a
      // reload of the blank entry, after writing the copy; the page reopens Sample.SoH and offers the copy.
      await app.evaluate(() => void designPages()[0]!.executeJavaScript("location.assign('about:blank')").catch(() => undefined));
      await expect.poll(() => existsSync(copy), { timeout: 15_000 }).toBe(true);
      await expect.poll(pageNow, { timeout: 30_000 }).toEqual(['index.html', 'ready']);
      const askPrefix = TEXT.recovery.ask('Sample', '\u0000').split('\u0000')[0]!;
      await expect.poll(async () => (await asked()).filter((m) => m.startsWith(askPrefix)).length, { timeout: 10_000 }).toBe(1);
      await expect.poll(windowTitle, { timeout: 10_000 }).toContain('•');
      expect(await windowTitle()).toContain('Sample');
      expect(readFileSync(samplePath)).toEqual(Buffer.from(sample));
    } finally {
      await cleanUp(killApp, () => rmSync(copy, { force: true }));
    }
  });
  it('after a crash, a design never saved reloads with a notice saying where its copy is', async () => {
    // A recovery copy given on the command line opens as an unsaved design named after its source.
    const copy = join(dir, 'Sample.recovery.SoH');
    writeFileSync(samplePath, sample);
    writeFileSync(copy, sample);
    app = await launch({
      args: ['.', copy, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const windowTitle = (): Promise<string> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getTitle());
      await expect.poll(windowTitle, { timeout: 10_000 }).toContain('•');
      expect(await windowTitle()).toContain('Sample');
      await win.evaluate(() => void ((window as unknown as { beforeCrash: boolean }).beforeCrash = true));
      const read = (js: string): Promise<unknown> =>
        app!.evaluate((_e, code) => designPages()[0]!.executeJavaScript(code).catch(() => null), js);
      await app.evaluate(() => designPages()[0]!.forcefullyCrashRenderer());
      await expect.poll(() => read("window.beforeCrash ? 'old page' : document.body.dataset.state"), { timeout: 30_000 }).toBe('ready');
      // the reloaded window is a new, clean design, and its notice bar names the copy and how to open it
      await expect.poll(() => read("document.getElementById('notice').hidden ? '' : document.getElementById('notice-text').textContent"), { timeout: 10_000 }).toBe(
        TEXT.recovery.afterCrashFile(copy),
      );
      expect(contents(readFileSync(copy)).equals(contents(sample))).toBe(true);
      expect(readFileSync(samplePath)).toEqual(Buffer.from(sample));
      await app.close();
      app = null;
      expect(existsSync(copy)).toBe(true); // nobody answered for it: it stays
    } finally {
      await cleanUp(killApp, () => rmSync(copy, { force: true }));
    }
  });
  it('an undo after moving the hull of a design several MB large leaves the page answering', async () => {
    // Loaded parts once held views into the whole decoded file, and the page copied that file once per view when an
    // undo brought them back: the page froze. A hull of thousands of faces and a large image make the file big enough.
    const { design } = api.applyEdits(api.newDesign('spacecraft', 'Big'), [
      api.addPartOfType('Hull', { faces: api.sphere([0, 0, 0], 30, 128, 64) }),
      api.setPaletteSlot(3, { texLibId: 0, image: noisePng(1024), imageName: 'noise' }),
    ]);
    const big = api.saveDesign(design);
    expect(big.length).toBeGreaterThan(3_000_000);
    expect(api.facesOf(api.loadDesign(big), 1)?.length).toBeGreaterThan(8000);
    const bigPath = join(dir, 'Big.SoH');
    writeFileSync(bigPath, big);
    app = await launch({
      args: ['.', bigPath, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    const win = await designPage(app);
    await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
    const box = await win.locator('#view canvas').boundingBox();
    if (!box) throw new Error('the view has no canvas');
    await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
    await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
    // Read through main, so a frozen page can't hang it. The page sends the title's unsaved mark; the menu's Undo label
    // would also do, but it follows the focused window, which a busy desktop can take away.
    const windowTitle = (): Promise<string> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getTitle());
    expect(await windowTitle()).not.toContain('•');
    for (const k of ['g', 'x', '1', 'Enter']) await win.keyboard.press(k);
    await expect.poll(windowTitle, { timeout: 10_000 }).toContain('•');

    await win.keyboard.press('Control+Z');
    // The page itself must answer each probe within 5 s, not only the worker, until the undo has reached it (the mark
    // goes) and once more after. A frozen page never runs the probe.
    const probe = async (): Promise<string | undefined> => {
      let timer: ReturnType<typeof setTimeout> | undefined;
      const answer = await Promise.race([
        win.evaluate(() => document.body.dataset.state),
        new Promise<string>((r) => (timer = setTimeout(() => r('no answer within 5 s'), 5_000))),
      ]);
      clearTimeout(timer);
      return answer;
    };
    const until = Date.now() + 15_000;
    while ((await windowTitle()).includes('•')) {
      expect(await probe(), 'the page stopped answering after the undo').toBe('ready');
      expect(Date.now(), 'the undo never reached the page').toBeLessThan(until);
      await new Promise((r) => setTimeout(r, 200));
    }
    expect(await probe(), 'the page stopped answering after the undo').toBe('ready');

    await app.close();
    app = null;
    rmSync(bigPath, { force: true });
  });

  /** Launches the app on `path` with Claude Code's endpoint on, and connects an MCP client through the launcher. */
  async function launchWithClaude(path: string | null, claudeDir: string, project: string | null = null): Promise<{ win: Page; call: (name: string, args?: Record<string, unknown>) => Promise<string> }> {
    writeFileSync(join(claudeDir, 'settings.json'), JSON.stringify({ units: 'm', recentProjects: project ? [project] : [], lastProject: project, claudeEndpoint: true }));
    app = await launch({
      args: ['.', ...(path === null ? [] : [path]), ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: claudeDir, DRYDOCK_WATCH_PID: WATCH },
    });
    const win = await designPage(app);
    await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
    const env = Object.fromEntries(Object.entries(process.env).filter((e): e is [string, string] => e[1] !== undefined));
    await expect.poll(() => existsSync(join(claudeDir, 'mcp-endpoint.json')), { timeout: 30_000 }).toBe(true);
    for (let attempt = 0; client === null; attempt++) {
      const c = new Client({ name: 'drydock-smoke-edit', version: '0' });
      try {
        await c.connect(new StdioClientTransport({ command: process.execPath, args: [LAUNCHER], env: { ...env, DRYDOCK_USER_DATA: claudeDir } }));
        client = c;
      } catch (err) {
        await c.close().catch(() => undefined);
        if (attempt >= 20) throw err;
        await new Promise((r) => setTimeout(r, 500));
      }
    }
    const call = async (name: string, args: Record<string, unknown> = {}): Promise<string> => {
      const r = await client!.callTool({ name, arguments: args }, undefined, { timeout: 30_000 });
      const text = textOf(r);
      if ((r as { isError?: boolean }).isError) throw new Error(`${name} was refused: ${text}`);
      return text;
    };
    return { win, call };
  }

  it("Claude's save: back over the design's own files with no question, a copy leaves the design where it is, and a file of another ship is asked about in Claude's name", async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-save-'));
    const root = join(claudeDir, 'ships');
    mkdirSync(join(root, 'run'), { recursive: true });
    const [file, two, copy, other] = ['Ship.SoH', 'Ship 2.SoH', 'Stop 1.SoH', 'Other.SoH'].map((f) => join(root, 'run', f)) as [string, string, string, string];
    writeFileSync(file, api.saveDesign(api.newDesign('spacecraft', 'Ship')));
    writeFileSync(other, 'another ship');
    const T = TEXT.claude;
    try {
      const { call } = await launchWithClaude(file, claudeDir, root);
      await call('add_part_of_type', { type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[-5, -5, -5], [5, 5, 5]] }] } } });
      expect(await call('save_design', { path: two })).toContain(T.saved(two));
      expect(await call('save_design', { path: file })).toContain(T.saved(file));
      expect(await call('save_design', { path: copy, copy: true })).toContain(T.copied(copy, file));
      // A relative path to open counts from the project folder, not from beside the open design, and the answer gives it in full.
      expect(await call('open_design', { path: 'None.SoH' })).toContain(join(root, 'None.SoH'));

      const saving = call('save_design', { path: other });
      let page: Page | undefined;
      await expect.poll(async () => {
        for (const p of app!.windows()) if (!p.isClosed() && p.url().endsWith('question.html') && (await p.evaluate(() => document.body.dataset.state).catch(() => '')) === 'asking') page = p;
        return page !== undefined;
      }, { timeout: 15_000 }).toBe(true);
      expect(await page!.locator('#title').textContent()).toBe(T.asks);
      expect(await page!.locator('#message').textContent()).toBe(T.wantsReplace('Other.SoH'));
      expect(await page!.locator('#detail').textContent()).toBe(T.replaceOther('Ship'));
      expect(await page!.locator('#buttons button').allTextContents()).toEqual([T.replace, T.dontReplace]);
      if (process.env.DRYDOCK_SHOTS) await page!.screenshot({ path: join(process.env.DRYDOCK_SHOTS, 'claude-replace.png') });
      // Nobody answers: Claude hears what waits, and the question stays.
      expect(await saving).toContain(T.saveWaiting(T.waitsQuestion(T.wantsReplace('Other.SoH'), [T.replace, T.dontReplace])));
      expect(page!.isClosed()).toBe(false);
      await page!.locator('#buttons button').nth(1).click();
      expect(await call('save_design', { path: other })).toContain(T.notReplaced(other));
      expect(readFileSync(other, 'utf8')).toBe('another ship');
    } finally {
      await client?.close().catch(() => undefined);
      client = null;
      await killApp();
    }
  });

  it('paint layers: saved beside the design, there when it is opened again, and kept when the document worker is killed', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-paint-'));
    const root = join(claudeDir, 'ships');
    mkdirSync(join(root, 'textures'), { recursive: true });
    const file = join(root, 'Painted.SoH');
    const px = new Uint8Array(300 * 200 * 3).map((_v, i) => (i % 3) * 60 + (Math.floor(i / 3 / 4000) % 4) * 30);
    const png = encodePng(300, 200, px);
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Painted') as never);
    doc.apply(api.commandOf(api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [8, 8, 8]) })));
    doc.apply(api.commandOf(api.applyTexture([{ part: doc.design.parts.at(-1)!.id }] as never, { png, file: 'textures/plate.png', name: 'Plate' } as never)));
    writeFileSync(file, doc.save());
    writeFileSync(join(root, 'Painted.drydock.json'), api.writeCompanion(doc.companion as never));
    writeFileSync(join(root, 'textures', 'plate.png'), png);
    const texture = doc.companion.surface!.textures.at(-1)!.id;
    const copy = join(root, 'Painted.recovery.SoH');
    const sheet = (f: string): Uint8Array => api.loadDesign(readFileSync(f)).palette.find((s) => s.image?.length)!.image!;
    const stackOf = (f: string): { layers: { name: string; file?: string; sha256?: string }[] } =>
      Object.values((JSON.parse(textInside(f)!) as { surface: { stacks: Record<string, never> } }).surface.stacks)[0]!;
    const restart = async (): Promise<(name: string, args?: Record<string, unknown>) => Promise<string>> => {
      await client?.close();
      client = null;
      await app?.close();
      app = null;
      return (await launchWithClaude(file, claudeDir, root)).call;
    };
    try {
      let call = (await launchWithClaude(file, claudeDir, root)).call;
      await call('start_texture_layers', { texture });
      await call('add_layer', { texture, layer: { kind: 'fill', name: 'Wash', fill: { rgba: [200, 30, 30, 120] } } });
      const before = sheet(file);
      await call('save_design');
      // The layers are beside the design, named with their hashes, and the sheet shows the wash.
      const saved = stackOf(file);
      expect(saved.layers.map((l) => l.name)).toEqual(['Plate', 'Paint', 'Wash']);
      for (const l of saved.layers.slice(0, 2)) expect(createHash('sha256').update(readFileSync(join(root, l.file!))).digest('hex')).toBe(l.sha256);
      expect(sheet(file)).not.toEqual(before);

      // Closed and opened again: the layers load with no note, and another layer goes on.
      call = await restart();
      const win = await designPage(app!);
      expect(await win.locator('#status-message').innerText()).not.toContain('layer');
      await call('add_layer', { texture, layer: { kind: 'paint', name: 'Streaks' } });
      const unsaved = readFileSync(file);

      // The document worker is killed: the design comes back with its layers, and a copy of it is on disk.
      await app!.evaluate(() => {
        const { Worker } = process.getBuiltinModule('node:worker_threads');
        const post = Worker.prototype.postMessage;
        Worker.prototype.postMessage = function (this: InstanceType<typeof Worker>, ...a: Parameters<typeof post>) {
          if ((a[0] as { type?: string } | null)?.type !== 'tool') return post.apply(this, a);
          Worker.prototype.postMessage = post;
          void this.terminate();
        } as typeof post;
      });
      await call('history').catch(() => '');
      await expect.poll(() => existsSync(copy), { timeout: 15_000 }).toBe(true);
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 15_000 }).not.toBe('');
      expect(readFileSync(file)).toEqual(unsaved);
      expect(stackOf(copy).layers.map((l) => l.name)).toEqual(['Plate', 'Paint', 'Wash', 'Streaks']);
      // Only the layer no file holds is in the copy; the rest are their files'.
      const inCopy = (JSON.parse(textInside(copy)!) as { surface: { unsavedLayers?: object } }).surface.unsavedLayers ?? {};
      expect(Object.keys(inCopy)).toHaveLength(1);
      await call('save_design');
      const after = stackOf(file);
      expect(after.layers).toHaveLength(4);
      for (const l of after.layers) if (l.file) expect(createHash('sha256').update(readFileSync(join(root, l.file))).digest('hex')).toBe(l.sha256);
      // The files loaded at the start were known after the loss: none got a second name.
      expect(after.layers.slice(0, 2)).toEqual(saved.layers.slice(0, 2));
      await expect.poll(() => existsSync(copy), { timeout: 10_000 }).toBe(false);
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM));
    }
  }, 300_000);

  it('surface paint: an outside edit to a layer comes in', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-outside-'));
    const root = join(claudeDir, 'ships');
    mkdirSync(join(root, 'textures'), { recursive: true });
    const file = join(root, 'Plated.SoH');
    const flat = (r: number, g: number, b: number): Uint8Array => encodePng(256, 256, new Uint8Array(256 * 256 * 3).map((_v, i) => [r, g, b][i % 3]!));
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Plated') as never);
    doc.apply(api.commandOf(api.addPartOfType('Mesh', { faces: api.box([-8, -8, -8], [8, 8, 8]) })));
    const gray = flat(120, 120, 120);
    doc.apply(api.commandOf(api.applyTexture([{ part: doc.design.parts.at(-1)!.id }] as never, { png: gray, file: 'textures/plate.png', name: 'Plate' } as never)));
    writeFileSync(file, doc.save());
    writeFileSync(join(root, 'Plated.drydock.json'), api.writeCompanion(doc.companion as never));
    writeFileSync(join(root, 'textures', 'plate.png'), gray);
    const texture = doc.companion.surface!.textures.at(-1)!.id;
    try {
      const { win, call } = await launchWithClaude(file, claudeDir, root);
      const shot = async (name: string): Promise<void> => {
        if (process.env.DRYDOCK_SHOTS) await win.screenshot({ path: join(process.env.DRYDOCK_SHOTS, `${name}.png`) });
      };
      /** Which of red, green and blue the middle of the ship shows most; '' while it is gray. */
      const shows = async (): Promise<string> => {
        const img = readPng(await win.locator('#view canvas').screenshot());
        const c = img.at(Math.floor(img.width / 2), Math.floor(img.height / 2)), top = Math.max(...c);
        return top - Math.min(...c) < 60 ? '' : ['red', 'green', 'blue'][c.indexOf(top)]!;
      };
      await call('start_texture_layers', { texture });
      await call('save_design');
      const layers = (Object.values((JSON.parse(textInside(file)!) as { surface: { stacks: Record<string, never> } }).surface.stacks)[0] as unknown as { layers: { id: string; file: string }[] }).layers;
      const paint = layers[1]!;
      await win.locator('#tabs button[data-id="surface"]').click();
      await surfaceHalf(win, 'detailing');
      await win.locator('#view canvas').hover();
      await win.keyboard.press('Home');
      await expect.poll(shows, { timeout: 15_000 }).toBe('');
      await shot('1-before');

      // Saved as image programs do, through a temporary file and a rename: on the ship, with a note and no question.
      const save = (png: Uint8Array): void => {
        writeFileSync(join(root, `${paint.file}.tmp`), png);
        renameSync(join(root, `${paint.file}.tmp`), join(root, paint.file));
      };
      save(flat(220, 20, 20));
      await expect.poll(shows, { timeout: 15_000 }).toBe('red');
      expect(await win.locator('#outside-banner').isVisible()).toBe(false);
      expect(await win.locator('#status-message').innerText()).toContain(`Loaded ${paint.file} into Paint of Plate.`);
      await shot('2-after');

      // Changed here too: nothing loads until the answer, and the bar names the layer and the file.
      writeFileSync(join(root, 'blue.png'), flat(20, 20, 220));
      await call('set_layer_image', { texture, layer: paint.id, image: 'blue.png' });
      await call('commit_texture', { texture });
      await expect.poll(shows, { timeout: 15_000 }).toBe('blue');
      save(flat(20, 200, 20));
      await expect.poll(() => win.locator('#outside-banner').isVisible(), { timeout: 15_000 }).toBe(true);
      expect(await win.locator('#outside-text').innerText()).toBe(TEXT.surface.paint.outside.conflict(paint.file, 'Paint on Plate'));
      expect(await shows()).toBe('blue');
      await shot('3-notice');

      // The same question as a menu on the layer's row, in a 220 px column scrolled down: it opens at the click.
      const size = (await app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getContentSize())) as [number, number];
      await app!.evaluate(({ BrowserWindow }) => {
        const bw = BrowserWindow.getAllWindows()[0]!;
        if (bw.isMaximized()) bw.unmaximize();
        bw.setContentSize(1280, 500);
      });
      await win.locator('#tabs button[data-id="surface"]').click();
      await surfaceHalf(win, 'detailing');
      await win.evaluate(() => document.documentElement.style.setProperty('--right-width', '220px'));
      await win.locator(`#palette .tex-row[data-texture="${texture}"]`).click({ timeout: 30_000 });
      const mark = win.locator('#layers .ly-warn:visible');
      await expect.poll(() => mark.count(), { timeout: 15_000 }).toBe(1);
      const column = win.locator('#surface-right');
      await column.evaluate((e) => void (e.scrollTop = e.scrollHeight));
      await mark.scrollIntoViewIfNeeded();
      expect(await column.evaluate((e) => e.scrollTop), 'the column is scrolled').toBeGreaterThan(0);
      const markBox = (await mark.boundingBox())!;
      const at = [markBox.x + markBox.width / 2, markBox.y + 6] as const;
      await win.mouse.click(at[0], at[1]);
      const menu = win.locator('#layers .floating-menu');
      const box = (await menu.boundingBox())!;
      await shot('3b-question-220');
      expect(await menu.locator('.fm-title').innerText()).toBe(TEXT.surface.paint.outside.conflict(paint.file, 'Paint on Plate'));
      // How far the click is from the menu: none inside it. Near the list's bottom or right edge the menu is moved back over the click.
      const away = [Math.max(box.x - at[0], at[0] - box.x - box.width, 0), Math.max(box.y - at[1], at[1] - box.y - box.height, 0)];
      console.log(`surface paint outside: the menu is ${box.width} x ${box.height} px at ${box.x}, ${box.y} for a click at ${at.join(', ')}`);
      expect(Math.max(...away), 'the menu opens within a few px of the click').toBeLessThanOrEqual(4);
      await win.keyboard.press('Escape');
      expect(await menu.count()).toBe(0);
      await win.evaluate(() => document.documentElement.style.removeProperty('--right-width'));
      await app!.evaluate(({ BrowserWindow }, s) => BrowserWindow.getAllWindows()[0]!.setContentSize(s[0], s[1]), size);
      await win.locator('#tabs button[data-id="surface"]').click();
      await surfaceHalf(win, 'detailing');

      await win.locator('#outside-buttons button[data-answer="use"]').click();
      await expect.poll(shows, { timeout: 15_000 }).toBe('green');
      expect(await win.locator('#outside-banner').isVisible()).toBe(false);
      await shot('4-used');
      await call('undo');
      await expect.poll(shows, { timeout: 15_000 }).toBe('blue');
      // Saved now, the other program's file stays and the layer is in one of its own.
      const theirs = readFileSync(join(root, paint.file));
      await call('save_design');
      expect(readFileSync(join(root, paint.file))).toEqual(theirs);
      expect(existsSync(join(root, paint.file.replace('.png', ' 2.png')))).toBe(true);
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM));
    }
  }, 180_000);

  it('edit mode: Tab, select modes, a loop, a box, and Claude sees it', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-edit-'));
    const path = join(dir, 'Tube.SoH');
    const bytes = api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Tube'), api.addSectionLoft(TUBE)).design);
    writeFileSync(path, bytes);
    // The positions as the app reads them back from the file.
    const faces = api.facesOf(api.loadDesign(bytes), 1) as api.Face[];
    const t = api.meshTopology(faces);
    try {
      const { win, call } = await launchWithClaude(path, claudeDir);
      const status = (): Promise<string> => win.locator('#status-message').innerText();

      // open a design with a lofted Hull; click it; Tab → #model-header's Edit is on, points are drawn
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      await win.keyboard.press('Tab');
      await expect.poll(() => win.locator('#model-header button[data-mode="edit"]').getAttribute('class'), { timeout: 10_000 }).toContain('on');
      expect(await win.locator('#model-header button[data-mode="object"]').getAttribute('class')).not.toContain('on');
      expect((await editState(win))?.drawn.points).toBe(32);
      // nothing is picked yet, and the status bar says what to do here
      expect((await editState(win))?.picked).toBe(0);
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.model.editHint);

      // press 3; Alt+click a side edge → 'Hull #1: 16 faces selected'; get_selection says so
      await win.keyboard.press('3');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
      expect(await win.locator('#model-header button[data-select="faces"]').getAttribute('class')).toContain('on');
      await win.keyboard.press('Numpad3');
      const at = await rightViewProjector(win, faces);
      // The side edge facing the camera: the one along y through the profile's point nearest +x.
      const k = t.points.reduce((b, p, i) => (p[1] === 0 && p[0] > t.points[b]![0] ? i : b), t.points.findIndex((p) => p[1] === 0));
      const near = t.points[k]!;
      const mid = at([near[0], 10, near[2]]);
      await win.keyboard.down('Alt');
      await win.mouse.click(mid[0], mid[1]);
      await win.keyboard.up('Alt');
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.model.picked(await named(win, 1), 16, 'faces'));
      expect(await call('get_selection')).toContain('In edit mode on part 1 (Hull): 16 faces selected');

      // press 1; Alt+A, B, drag a box over the top half in the side view → only points facing the camera are picked
      await win.keyboard.press('1');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('points');
      const [x0, y0] = at([0, -2, 7]);
      const [x1, y1] = at([0, 22, 1.8]);
      const inside = (q: [number, number]): boolean => q[0] >= Math.min(x0, x1) && q[0] <= Math.max(x0, x1) && q[1] >= Math.min(y0, y1) && q[1] <= Math.max(y0, y1);
      // Seen from +x, the points on the near half (x > 0) face the camera; the far half's are behind the tube.
      const facing = t.points.filter((p) => p[0] > 0 && inside(at(p)));
      const behind = t.points.filter((p) => p[0] < 0 && inside(at(p)));
      expect(facing.length).toBe(6);
      expect(behind.length).toBeGreaterThan(0); // the box does reach points it must leave out
      // B's box adds to the pick, as Blender's, so the loop's points are cleared first
      await win.keyboard.press('Alt+A');
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.model.picked(await named(win, 1), 0, 'points'));
      await win.keyboard.press('b');
      await win.mouse.move(x0, y0);
      await win.mouse.down();
      await win.mouse.move((x0 + x1) / 2, (y0 + y1) / 2, { steps: 4 });
      await win.mouse.move(x1, y1, { steps: 4 });
      await win.mouse.up();
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.model.picked(await named(win, 1), facing.length, 'points'));
      const picked = await call('get_selection');
      for (const p of facing) expect(picked).toContain(JSON.stringify(p.map((x) => x)).slice(1, -1));

      // Claude: move_elements on part 1 (one corner, not picked) → still in edit mode; the picked points are still picked
      const far = t.points.find((p) => p[0] < 0 && p[1] === 0)!;
      await call('move_elements', { id: 1, elements: { points: [far] }, matrix: api.translation([-1, 0, 0]) });
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(facing.length);
      expect((await editState(win))?.mode).toBe('points');
      expect(await status()).not.toBe(TEXT.model.partGone);

      // Ctrl+Z → still in edit mode, the pick as it was
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      expect((await editState(win))?.picked).toBe(facing.length);

      // The item panel shows the pick's rows in edit mode, the part's rows hidden: Median, as several points are picked
      expect(await win.locator('#item [data-group="location"]').isHidden()).toBe(true);
      expect(await win.locator('#item [data-group="turn"]').isHidden()).toBe(true);
      expect(await win.locator('#item [data-group="median"]').isVisible()).toBe(true);
      expect(await win.locator('#item [data-group="median"] .name').first().innerText()).toBe(TEXT.item.median);
      expect(await win.locator('#item [data-field="median-x"]').isDisabled()).toBe(false);
      expect(await win.locator('#item button[data-apply="all"]').isDisabled()).toBe(false);

      // Tab → object mode, part 1 still selected; get_selection has no edit-mode line
      await win.keyboard.press('Tab');
      await expect.poll(() => win.evaluate(() => document.getElementById('view')?.dataset.mode), { timeout: 10_000 }).toBe('object');
      await expect.poll(() => win.locator('#item [data-group="location"]').isVisible(), { timeout: 10_000 }).toBe(true);
      expect(await win.locator('#item [data-group="median"]').isHidden()).toBe(true);
      expect(await win.locator('#item [data-field="location-x"]').isDisabled()).toBe(false);
      expect(await win.locator('#status-selection').innerText()).toContain(await named(win, 1));
      await expect.poll(() => call('get_selection'), { timeout: 10_000 }).not.toContain('In edit mode');
      expect(await call('get_selection')).toContain('part 1 (Hull)');

      // Claude: delete_part 1 while in edit mode → object mode, the status bar reads TEXT.model.partGone
      await win.keyboard.press('Tab');
      await expect.poll(() => win.evaluate(() => document.getElementById('view')?.dataset.mode), { timeout: 10_000 }).toBe('edit');
      await call('delete_part', { id: 1 });
      await expect.poll(() => win.evaluate(() => document.getElementById('view')?.dataset.mode), { timeout: 10_000 }).toBe('object');
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.model.partGone);
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM));
    }
  });

  /** Opens `path`, selects the Hull in the middle of the view and opens edit mode on it, in points mode. */
  async function openInEditMode(path: string): Promise<{ win: Page; box: { x: number; y: number; width: number; height: number } }> {
    app = await launch({
      args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    const win = await designPage(app);
    await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
    await win.locator('#tabs button[data-id="model"]').click();
    await win.keyboard.press('Home');
    const box = await win.locator('#view canvas').boundingBox();
    if (!box) throw new Error('the view has no canvas');
    await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
    await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
    await win.keyboard.press('Tab');
    await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('points');
    return { win, box };
  }

  /** A left drag from `a` to `b` in page pixels, in steps, so the view sees it move. */
  async function dragBox(win: Page, a: readonly [number, number], b: readonly [number, number], button: 'left' | 'middle' = 'left'): Promise<void> {
    await win.mouse.move(a[0], a[1]);
    await win.mouse.down({ button });
    await win.mouse.move((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, { steps: 4 });
    await win.mouse.move(b[0], b[1], { steps: 4 });
    await win.mouse.up({ button });
  }

  it('a box in an orthographic side view takes only the points in sight, as in perspective', async () => {
    const path = join(dir, 'Tube6.SoH');
    const bytes = api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Tube'), api.addSectionLoft(TUBE6)).design);
    writeFileSync(path, bytes);
    const t = api.meshTopology(api.facesOf(api.loadDesign(bytes), 1) as api.Face[]);
    expect(t.points.length).toBe(96);
    // Seen from +x, the near half's points face the camera; the far half's are behind the tube or on its outline.
    const facing = t.points.filter((p) => p[0] > 0).length;
    expect(facing).toBe(48);
    try {
      const { win, box } = await openInEditMode(path);
      const status = (): Promise<string> => win.locator('#status-message').innerText();
      const boxAll = async (): Promise<void> => {
        await win.keyboard.press('Alt+A');
        await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(0);
        await dragBox(win, [box.x + 4, box.y + 4], [box.x + box.width - 4, box.y + box.height - 4]);
      };
      // Numpad 3 (perspective): a drag box over the whole view takes the 48 points facing the camera
      await win.keyboard.press('Numpad3');
      await boxAll();
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.model.picked(await named(win, 1), facing, 'points'));
      // Numpad 5 (orthographic): the same box takes the same 48; the far points that share a place on screen with a
      // near one, or sit on the outline at the open ends, are left out
      await win.keyboard.press('Numpad5');
      await boxAll();
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.model.picked(await named(win, 1), facing, 'points'));
    } finally {
      await cleanUp(killApp);
    }
  });

  it('edit-mode hide: H hides two picked faces in one undo step, A leaves them out, Alt+H shows and picks them, the companion keeps them, object mode draws every face', async () => {
    const path = join(dir, 'HideTube.SoH');
    // Written with the hull volume settled, as the app's Ctrl+S writes it (Systems S1): the save below changes no byte.
    const bytes = api.saveDesign(api.storeHullVolume(api.applyEdit(api.newDesign('spacecraft', 'Tube'), api.addSectionLoft(TUBE)).design));
    writeFileSync(path, bytes);
    const faces = api.facesOf(api.loadDesign(bytes), 1) as api.Face[];
    const t = api.meshTopology(faces);
    // The two side faces nearest +x: next to each other, facing the camera from the right. The upper one is clicked
    // first, so the Shift+click on the other doesn't land on the move handles drawn at the pick, which point up.
    const centre = (f: number): number[] => [0, 1, 2].map((k) => t.faces[f]!.reduce((n, i) => n + t.points[i]![k]!, 0) / t.faces[f]!.length);
    const two = t.faces.map((_, f) => f).sort((a, b) => centre(b)[0]! - centre(a)[0]!).slice(0, 2).sort((a, b) => centre(b)[2]! - centre(a)[2]!);
    try {
      let { win, box: box0 } = await openInEditMode(path);
      const status = (): Promise<string> => win.locator('#status-message').innerText();
      const full = (await editState(win))!.drawn;
      expect(full).toMatchObject({ points: 32, edges: 48 });
      await win.keyboard.press('3');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
      await win.keyboard.press('Numpad3');
      const at = await rightViewProjector(win, faces);
      const pickTwo = async (): Promise<void> => {
        for (const [i, f] of two.entries()) {
          const q = at(centre(f));
          if (i) await win.keyboard.down('Shift');
          await win.mouse.click(q[0], q[1]);
          if (i) await win.keyboard.up('Shift');
        }
        await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.model.picked(await named(win, 1), 2, 'faces'));
      };
      await pickTwo();
      // H: they leave the overlay (their shared side and their four ends) and the pick, as one step.
      await win.keyboard.press('h');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Hide'));
      await expect.poll(async () => (await editState(win))?.drawn.edges, { timeout: 10_000 }).toBe(full.edges - 5);
      expect((await editState(win))?.picked).toBe(0);
      // A click where one was picks nothing: it isn't drawn, and the tube's far side shows its back there.
      const gone = at(centre(two[0]!));
      await win.mouse.click(box0.x + 4, box0.y + 4);
      await win.mouse.click(gone[0], gone[1]);
      await nextFrame(win);
      expect((await editState(win))?.picked).toBe(0);
      // A picks every face but those two.
      await win.keyboard.press('a');
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(t.faces.length - 2);
      // Alt+H shows them again and picks them, as Blender's Reveal: every face is picked.
      await win.keyboard.press('Alt+H');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Show'));
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(t.faces.length);
      expect((await editState(win))?.drawn.edges).toBe(full.edges);
      // Hidden again and saved: the companion inside the file keeps them; the part the game reads has no flag for them.
      // (Alt+A first: the move handles drawn at the whole pick's middle would take the clicks.)
      await win.keyboard.press('Alt+A');
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(0);
      await pickTwo();
      await win.keyboard.press('h');
      await expect.poll(async () => (await editState(win))?.drawn.edges, { timeout: 10_000 }).toBe(full.edges - 5);
      await win.keyboard.press('Control+S');
      await expect.poll(() => Object.keys((JSON.parse(textInside(path) ?? '{}') as { hiddenFaces?: Record<string, object> }).hiddenFaces?.['1'] ?? {}).length, { timeout: 10_000 }).toBe(2);
      expect(readFileSync(path).subarray(0, bytes.length).equals(Buffer.from(bytes))).toBe(true);
      // Object mode draws every face: a click where a hidden face is meets it and selects the hull.
      await win.keyboard.press('Tab');
      await expect.poll(() => win.evaluate(() => document.getElementById('view')?.dataset.mode), { timeout: 10_000 }).toBe('object');
      expect(await editState(win)).toBeNull();
      await win.mouse.click(box0.x + 4, box0.y + 4);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).not.toContain(await named(win, 1));
      await win.mouse.click(gone[0], gone[1]);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      // Opened again, they are still hidden in edit mode.
      await app!.close();
      ({ win } = await openInEditMode(path));
      await expect.poll(async () => (await editState(win))?.drawn, { timeout: 10_000 }).toMatchObject({ points: full.points - 2, edges: full.edges - 5 });
      // A step that moves a corner of a hidden face shows that face again, and says so once. G Y 1 on the upper face's
      // corner at an end of the tube, which the face above shares, so it can be picked.
      const said = (): Promise<string> => win.locator('#status-message').innerText();
      await win.keyboard.press('Numpad3');
      const at2 = await rightViewProjector(win, faces);
      const [upper, lower] = [t.faces[two[0]!]!, t.faces[two[1]!]!];
      const corner = t.points[upper.find((i) => !lower.includes(i))!]!;
      await win.mouse.click(...at2(corner));
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(1);
      for (const k of ['g', 'y', '1', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      await expect.poll(said, { timeout: 10_000 }).toBe(TEXT.edit.hiddenShown(1));
      // Only the lower face is hidden now: its two open ends leave the overlay, its other sides are the shown faces'.
      expect((await editState(win))?.drawn).toMatchObject({ points: full.points, edges: full.edges - 2 });
      // A second move changes no hidden face: the line isn't said again.
      for (const k of ['g', 'y', '1', 'Enter']) await win.keyboard.press(k);
      await expect.poll(said, { timeout: 10_000 }).toBe(TEXT.model.picked(await named(win, 1), 1, 'points'));
      await nextFrame(win);
      expect(await said()).not.toBe(TEXT.edit.hiddenShown(1));
      expect((await editState(win))?.drawn).toMatchObject({ edges: full.edges - 2 });
    } finally {
      await cleanUp(killApp);
    }
  });

  it("B adds, Shift+B and a middle drag take away, a drag off the pick draws a box, and a blur cancels it", async () => {
    const path = join(dir, 'Tube6.SoH');
    const bytes = api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Tube'), api.addSectionLoft(TUBE6)).design);
    writeFileSync(path, bytes);
    const faces = api.facesOf(api.loadDesign(bytes), 1) as api.Face[];
    const t = api.meshTopology(faces);
    try {
      const { win } = await openInEditMode(path);
      const picked = async (): Promise<number | undefined> => (await editState(win))?.picked;
      await win.keyboard.press('Numpad3');
      const at = await rightViewProjector(win, faces);
      const front = t.points.filter((p) => p[0] > 0);
      /** Inside the box from a to b, grown on every side by `m` pixels (shrunk for a negative m). */
      const within = (a: readonly [number, number], b: readonly [number, number], m = 0) => (q: readonly [number, number]): boolean =>
        q[0] >= Math.min(a[0], b[0]) - m && q[0] <= Math.max(a[0], b[0]) + m && q[1] >= Math.min(a[1], b[1]) - m && q[1] <= Math.max(a[1], b[1]) + m;
      // The stations at y 0, 4 and 8 on the left, 12, 16 and 20 on the right, each box over the whole height.
      const left = [at([0, -2, 7]), at([0, 9, -7])] as const;
      const right = [at([0, 11, 7]), at([0, 22, -7])] as const;
      expect(front.filter((p) => within(...left)(at(p))).length).toBe(24);
      expect(front.filter((p) => within(...right)(at(p))).length).toBe(24);
      // The near point at the left end, picked by a click.
      const end = front.filter((p) => p[1] === 0).reduce((b, p) => (p[0] > b[0] ? p : b));
      const onEnd = at(end);

      // a click without a drag picks one point
      await win.mouse.click(onEnd[0], onEnd[1]);
      await expect.poll(picked, { timeout: 10_000 }).toBe(1);
      // B, then a left drag over the right half: added to the pick
      await win.keyboard.press('b');
      await dragBox(win, ...right);
      await expect.poll(picked, { timeout: 10_000 }).toBe(25);
      // Shift+B, then a left drag over the right half: taken away again
      await win.keyboard.press('Shift+B');
      await dragBox(win, ...right);
      await expect.poll(picked, { timeout: 10_000 }).toBe(1);
      // B, then a middle drag over the left half: taken away, and the view doesn't turn
      await win.keyboard.press('b');
      await dragBox(win, ...left, 'middle');
      await expect.poll(picked, { timeout: 10_000 }).toBe(0);
      expect(at(end)).toEqual(onEnd);

      // faces mode: a left drag that starts on the hull (on a face, between the stations at 8 and 12) draws a box and
      // replaces the pick with the faces whose centre is inside and whose corners are all in sight
      await win.keyboard.press('3');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
      const start = at([4.9, 9, 0.5]);
      const stop = at([0, 22, -7]);
      const centre = (f: number): [number, number] => {
        const c = t.faces[f]!;
        return at([0, 1, 2].map((k) => c.reduce((sum, q) => sum + t.points[q]![k]!, 0) / c.length));
      };
      const inDrag = new Set<number>();
      t.faces.forEach((c, f) => {
        if (!within(start, stop)(centre(f)) || !c.every((q) => t.points[q]![0] > 0)) return;
        inDrag.add(f);
        const pair = t.pairs[f];
        if (pair !== null && pair !== undefined) inDrag.add(pair);
      });
      // No face centre lies within a pixel of the box's sides, so the count doesn't hang on rounding.
      t.faces.forEach((_, f) => expect(within(start, stop, 1)(centre(f))).toBe(within(start, stop, -1)(centre(f))));
      expect(inDrag.size).toBeGreaterThan(1);
      await dragBox(win, start, stop);
      await expect.poll(picked, { timeout: 10_000 }).toBe(inDrag.size);

      // a blur in the middle of a drag from empty space (past the tube's end; a press on the pick would move it) takes
      // the box away and leaves the pick; the next click starts clean
      await win.mouse.move(...stop);
      await win.mouse.down();
      await win.mouse.move(start[0], start[1], { steps: 4 });
      expect(await win.locator('#view .select-box').count()).toBe(1);
      await win.evaluate(() => window.dispatchEvent(new Event('blur')));
      expect(await win.locator('#view .select-box').count()).toBe(0);
      await win.mouse.up();
      expect(await picked()).toBe(inDrag.size);
      await win.mouse.click(...start);
      await expect.poll(picked, { timeout: 10_000 }).toBe(1);
    } finally {
      await cleanUp(killApp);
    }
  });

  it('mouse as data: right and middle drags orbit, Shift pans, the wheel zooms; Alt+left in edit mode loops (Shift adds), boxes and tweaks; Shift+Space G; G X', async () => {
    const path = join(dir, 'Tube6.SoH');
    const bytes = api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Tube'), api.addSectionLoft(TUBE6)).design);
    writeFileSync(path, bytes);
    const faces = api.facesOf(api.loadDesign(bytes), 1) as api.Face[];
    const t = api.meshTopology(faces);
    try {
      const { win, box } = await openInEditMode(path);
      const picked = async (): Promise<number | undefined> => (await editState(win))?.picked;
      const menuTitle = (): Promise<string | null> => win.evaluate(() => document.querySelector<HTMLElement>('.floating-menu .fm-title')?.innerText ?? null);
      const shot = async (): Promise<Buffer> => {
        await nextFrame(win);
        return win.locator('#view canvas').screenshot();
      };
      // Home and the right view: the camera every gesture below starts from.
      const reset = async (): Promise<void> => {
        await win.keyboard.press('Home');
        await win.keyboard.press('Numpad3');
      };
      const a: [number, number] = [box.x + box.width / 2 - 60, box.y + box.height / 2 - 40];
      const gesture = async (button: 'left' | 'middle' | 'right', held: readonly ('Shift' | 'Alt')[] = [], from = a, by: [number, number] = [70, 30]): Promise<void> => {
        await win.mouse.move(...from);
        for (const k of held) await win.keyboard.down(k);
        await win.mouse.down({ button });
        await win.mouse.move(from[0] + by[0] / 2, from[1] + by[1] / 2, { steps: 4 });
        await win.mouse.move(from[0] + by[0], from[1] + by[1], { steps: 4 });
        await win.mouse.up({ button });
        for (const k of [...held].reverse()) await win.keyboard.up(k);
      };
      // A right drag and a middle drag turn the view, Shift+middle slides it, and the wheel zooms; no menu opens
      for (const [button, held] of [['right', []], ['middle', []], ['middle', ['Shift']], ['wheel', []]] as const) {
        await reset();
        const before = await shot();
        if (button === 'wheel') {
          await win.mouse.move(...a);
          await win.mouse.wheel(0, -100);
        } else await gesture(button, held);
        expect((await shot()).equals(before), `${held.join('+')} ${button}`).toBe(false);
        expect(await menuTitle()).toBeNull();
      }
      await reset();

      // A right click in edit mode opens the Mesh menu at the pointer; Esc closes it
      await win.mouse.click(...a, { button: 'right' });
      await expect.poll(menuTitle, { timeout: 10_000 }).toBe(TEXT.menu.mesh);
      await win.keyboard.press('Escape');
      await expect.poll(menuTitle, { timeout: 10_000 }).toBeNull();

      // Emulate 3 Button Mouse off: Alt+click on a side edge picks its loop of faces
      const at = await rightViewProjector(win, faces);
      await win.keyboard.press('3');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
      const k = t.points.reduce((b, p, i) => (p[1] === 0 && p[0] > t.points[b]![0] ? i : b), t.points.findIndex((p) => p[1] === 0));
      const near = t.points[k]!;
      const edge = at([near[0], 10, near[2]]);
      await win.keyboard.down('Alt');
      await win.mouse.click(...edge);
      await win.keyboard.up('Alt');
      await expect.poll(picked, { timeout: 10_000 }).toBeGreaterThan(1);
      // Shift+Alt+click adds another loop to the pick (select.loopAdd): an edge on the near side, at another angle and
      // between other cross-sections, so it is a different loop whichever way the loop runs
      const one = (await picked())!;
      const other = t.points.filter((p) => p[1] === 0 && p[0] > 0 && p !== near).reduce((b, p) => (p[0] > b[0] ? p : b));
      await win.keyboard.down('Shift');
      await win.keyboard.down('Alt');
      await win.mouse.click(...at([other[0], 14, other[2]]));
      await win.keyboard.up('Alt');
      await win.keyboard.up('Shift');
      await expect.poll(picked, { timeout: 10_000 }).toBeGreaterThan(one);

      // Alt+left drag from empty space draws a box, and the view doesn't turn: in points mode the box takes the 48 points
      // facing the camera, as it does with no Alt
      await win.keyboard.press('1');
      await win.keyboard.press('Alt+A');
      await expect.poll(picked, { timeout: 10_000 }).toBe(0);
      await gesture('left', ['Alt'], [box.x + 4, box.y + 4], [box.width - 8, box.height - 8]);
      await expect.poll(picked, { timeout: 10_000 }).toBe(t.points.filter((p) => p[0] > 0).length);

      // Alt+left drag on a picked face moves it (the Tweak drag), one undo step; with the Select tool, so no handle
      // sits under the press
      const tool = (): Promise<string | undefined> => win.evaluate(() => document.getElementById('view')?.dataset.tool);
      await win.locator('#model-shelf #tools button[data-tool="select"]').click();
      expect(await tool()).toBe('select');
      await win.keyboard.press('3');
      await win.keyboard.press('Alt+A');
      const f = t.faces.findIndex((c) => c.every((q) => t.points[q]![0] > 0 && t.points[q]![1] >= 8 && t.points[q]![1] <= 12));
      expect(f).toBeGreaterThanOrEqual(0);
      const centre = at([0, 1, 2].map((n) => t.faces[f]!.reduce((sum, q) => sum + t.points[q]![n]!, 0) / t.faces[f]!.length));
      await win.mouse.click(...centre);
      await expect.poll(picked, { timeout: 10_000 }).toBeGreaterThan(0);
      await gesture('left', ['Alt'], centre, [0, -40]);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);

      // Object mode: a right click opens the Object menu; Shift+Space then G picks Move; G then X keeps the move to x
      await win.keyboard.press('Tab');
      await expect.poll(() => editState(win), { timeout: 10_000 }).toBeNull();
      await win.mouse.click(...centre, { button: 'right' });
      await expect.poll(menuTitle, { timeout: 10_000 }).toBe(TEXT.menu.object);
      await win.keyboard.press('Escape');
      await expect.poll(menuTitle, { timeout: 10_000 }).toBeNull();
      expect(await tool()).toBe('select');
      await win.mouse.move(...a);
      await nextFrame(win);
      await win.keyboard.press('Shift+Space');
      await win.keyboard.press('g');
      expect(await tool()).toBe('move');
      expect(await win.locator('#status-selection').innerText()).toContain(await named(win, 1));
      await win.keyboard.press('g');
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('transforming');
      await win.keyboard.press('x');
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 10_000 }).toContain(TEXT.transform.alongAxis(TEXT.transform.move, TEXT.ship.axisName(0), ''));
      await win.keyboard.press('Escape');
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('ready');
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);
    } finally {
      await cleanUp(killApp);
    }
  });

  it('select by paint and material: Shift+G in edit mode, Shift+L in object mode, and Claude sees the short form', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-similar-'));
    const path = join(dir, 'Painted.SoH');
    const base = api.applyEdit(api.newDesign('spacecraft', 'Painted'), api.addSectionLoft(TUBE)).design;
    const tube = api.facesOf(base, 1) as api.Face[];
    // The two faces nearest +x, painted red: the side the right-hand view looks at.
    const centreX = (f: api.Face): number => f.tris.flat().reduce((sum, c) => sum + c.pos[0]!, 0) / (f.tris.length * 3);
    const byX = tube.map((f, i) => [i, centreX(f)] as const).sort((a, b) => b[1] - a[1]);
    const [red, red2] = [byX[0]![0], byX[1]![0]];
    const RED = { spec: 1, a: 65535, r: 65535, g: 0, b: 0, pad: 0 };
    const d = api.applyEdits(base, [
      api.setFaceAttributes(1, 'all', { texIndex: 2 }),
      api.setFaceAttributes(1, [red, red2], { paint: RED }),
      api.addPartOfType('Mesh', { faces: api.box([30, 0, 0], [32, 2, 2]) }),
      api.setFaceAttributes(2, 'all', { texIndex: 2 }),
      api.addPartOfType('Mesh', { faces: api.box([40, 0, 0], [42, 2, 2]) }),
      api.setFaceAttributes(3, 'all', { texIndex: 2 }),
      api.addPartOfType('Mesh', { faces: api.box([50, 0, 0], [52, 2, 2]) }),
      api.setFaceAttributes(4, 'all', { texIndex: 9 }),
    ]).design;
    writeFileSync(path, api.saveDesign(d));
    try {
      const { win, call } = await launchWithClaude(path, claudeDir);
      const status = (): Promise<string> => win.locator('#status-message').innerText();

      // select part 1; Tab; press 3; click a red face; Shift+G → the menu; Paint → 'Hull #1: 2 faces selected'
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      await win.keyboard.press('Numpad3');
      const at = await rightViewProjector(win, d.parts.flatMap((p) => (api.facesOf(d, p.id) ?? []) as api.Face[]));
      const faceCentre = (f: api.Face): [number, number, number] => {
        const cs = f.tris.flat();
        return [0, 1, 2].map((k) => cs.reduce((sum, c) => sum + c.pos[k]!, 0) / cs.length) as [number, number, number];
      };
      const onRed = at(faceCentre(tube[red]!));
      await win.mouse.click(onRed[0], onRed[1]);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      await win.keyboard.press('Tab');
      await win.keyboard.press('3');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
      await win.mouse.click(onRed[0], onRed[1]);
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.model.picked(await named(win, 1), 1, 'faces'));
      const undoBefore = await undoLabelOf(app!);
      await win.keyboard.press('Shift+G');
      await win.locator('.floating-menu button[data-id="paint"]').click();
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.model.picked(await named(win, 1), 2, 'faces'));
      expect(await call('get_selection')).toContain(`{"like":[${red}],"by":"paint"}`);
      expect(await undoLabelOf(app!)).toBe(undoBefore);

      // press 1; Shift+G → the entries are greyed and their tooltip says why
      await win.keyboard.press('1');
      await win.keyboard.press('Shift+G');
      const entries = win.locator('.floating-menu button');
      expect(await entries.count()).toBe(3);
      for (let i = 0; i < 3; i++) {
        expect(await entries.nth(i).isDisabled()).toBe(true);
        expect(await entries.nth(i).getAttribute('title')).toBe(withKeys(TEXT.edit.similarNeedsFaces, KEYMAP));
      }
      await win.keyboard.press('Escape');
      expect(await win.locator('.floating-menu').count()).toBe(0);

      // Tab; Shift+L → the menu; Material → parts 1, 2 and 3 selected, part 1 active; list_parts { like_part: 1 } agrees
      await win.keyboard.press('Tab');
      await expect.poll(() => win.evaluate(() => document.getElementById('view')?.dataset.mode), { timeout: 10_000 }).toBe('object');
      await win.keyboard.press('Shift+L');
      await win.locator('.floating-menu button[data-id="material"]').click();
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toBe(TEXT.status.selected(3, await named(win, 1)));
      expect(await status()).toBe(TEXT.model.linkedByMaterial(3));
      const sel = await call('get_selection');
      expect(sel).toContain('the last one picked is 1');
      for (const id of [1, 2, 3]) expect(sel).toContain(`${id} (`);
      expect(sel).not.toContain('4 (');
      const listed = await call('list_parts', { like_part: 1 });
      // One row a part, each its id and then its type ("2 Mesh, 6 faces, ..."); the head line counts them in words.
      expect(listed.split('\n').flatMap((row) => /^(\d+) [A-Z]/.exec(row)?.[1] ?? []).map(Number)).toEqual([1, 2, 3]);
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM));
    }
  });

  // From a checkout start_drydock starts Electron with the app folder and nothing more, which on Linux needs a sandbox
  // the box doesn't have (the other tests pass --no-sandbox), so this runs on Windows.
  it.runIf(process.platform === 'win32')('Claude starts Drydock: start_drydock runs the app from where it recorded itself, and Claude starts a design in its window', async () => {
    const startDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-start-'));
    writeFileSync(join(startDir, 'settings.json'), JSON.stringify({ units: 'm', recentProjects: [], lastProject: null, claudeEndpoint: true }));
    const env = Object.fromEntries(Object.entries(process.env).filter((e): e is [string, string] => e[1] !== undefined));
    let started: number | null = null;
    try {
      // Started once by hand, it records where it is, then closes.
      app = await launch({ args: ['.'], cwd: appDir, env: { ...process.env, DRYDOCK_USER_DATA: startDir, DRYDOCK_WATCH_PID: WATCH } });
      await designPage(app);
      await expect.poll(() => existsSync(join(startDir, 'app-location.json')), { timeout: 30_000 }).toBe(true);
      await app.close();
      app = null;
      expect(existsSync(join(startDir, 'mcp-endpoint.json'))).toBe(false);

      // Claude Code's launcher, with Drydock closed.
      client = new Client({ name: 'drydock-smoke-start', version: '0' });
      await client.connect(new StdioClientTransport({ command: process.execPath, args: [LAUNCHER], env: { ...env, DRYDOCK_USER_DATA: startDir, DRYDOCK_WATCH_PID: WATCH }, stderr: 'pipe' }));
      expect((await client.listTools()).tools.map((t) => t.name)).toContain('start_drydock');
      const answer = await client.callTool({ name: 'start_drydock', arguments: {} }, undefined, { timeout: 60_000 });
      if (existsSync(join(startDir, 'mcp-endpoint.json'))) started = (JSON.parse(readFileSync(join(startDir, 'mcp-endpoint.json'), 'utf8')) as { pid: number }).pid;
      // Started with no file, the app opens an empty window: no design to name.
      expect(textOf(answer)).toBe(TEXT.claude.start.started);
      expect(started).not.toBeNull();
      // The next call reaches the app it started, which has no design open to work on yet; new_design starts one in
      // its window, and the calls after it work there.
      expect(textOf(await client.callTool({ name: 'get_design_summary', arguments: {} }, undefined, { timeout: 30_000 }))).toBe(TEXT.claude.noDesign);
      const made = await client.callTool({ name: 'new_design', arguments: { name: 'Skiff' } }, undefined, { timeout: 60_000 });
      expect((made as { isError?: boolean }).isError ?? false).toBe(false);
      expect(textOf(made)).toMatch(/^Design: Skiff\n/);
      expect(textOf(await client.callTool({ name: 'get_design_summary', arguments: {} }, undefined, { timeout: 30_000 }))).toMatch(/^Design: Skiff\n/);
    } finally {
      const c = client;
      client = null;
      await c?.close().catch(() => undefined);
      if (started !== null) spawnSync('taskkill', ['/PID', String(started), '/T', '/F'], { stdio: 'ignore' });
      await settledElectrons();
      await cleanUp(() => rmSync(startDir, RM));
    }
  });
  /** Saves with Ctrl+S and gives the design as the file now holds it, once the file has changed from what it held. */
  async function savedDesign(win: Page, path: string): Promise<api.Design> {
    const before = readFileSync(path);
    await win.keyboard.press('Control+S');
    await expect.poll(() => !readFileSync(path).equals(before), { timeout: 10_000 }).toBe(true);
    return api.loadDesign(readFileSync(path));
  }
  /** Part 1's welded points as a file's design holds them. */
  const pointsOfPart = (d: api.Design): api.Vec3[] => api.meshTopology(api.getPart(d, 1)!.faces).points.map((p) => [p[0], p[1], p[2]] as api.Vec3);
  const hasPoint = (ps: readonly api.Vec3[], q: readonly number[]): boolean => ps.some((p) => p.every((x, k) => Math.abs(x - q[k]!) < 1e-4));

  it('G, R and S on points and faces, Merge (M) and Dissolve (X) by hand, each one undo step', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-grs-'));
    const path = join(dir, 'Tube6.SoH');
    const bytes = api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Tube'), api.addSectionLoft(TUBE6)).design);
    writeFileSync(path, bytes);
    const faces = api.facesOf(api.loadDesign(bytes), 1) as api.Face[];
    const t = api.meshTopology(faces);
    const facesBefore = faces.length;
    // The near side seen from +x: profile points 3 and 4 (x = 4.9, z = ±0.975).
    const nearAt = (y: number, up: boolean): api.Vec3 => t.points.find((p) => p[1] === y && p[0] > 4.8 && (up ? p[2] > 0 : p[2] < 0))! as api.Vec3;
    try {
      const { win, call } = await launchWithClaude(path, claudeDir);
      const status = (): Promise<string> => win.locator('#status-message').innerText();
      const picked = async (): Promise<number | undefined> => (await editState(win))?.picked;
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('points');
      await win.keyboard.press('Numpad3');
      const at = await rightViewProjector(win, faces);

      // Claude: loop_cut round the tube between the stations at y 0 and 4 → 16 more faces
      const a = nearAt(0, true);
      await call('loop_cut', { id: 1, edge: { a, b: [a[0], 4, a[2]] } });
      await expect.poll(async () => (await editState(win))?.drawn.points, { timeout: 10_000 }).toBe(t.points.length + 16);

      // press 1, click a corner; G Z 1 Enter (metres) → the corner is 1 m higher; Ctrl+Z puts it back
      const corner = nearAt(8, true);
      await win.mouse.click(...at(corner));
      await expect.poll(picked, { timeout: 10_000 }).toBe(1);
      for (const k of ['g', 'z', '1', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      // The quads round the corner bent, which core warns of: short in the bar, core's whole sentence as its tooltip.
      await expect.poll(status, { timeout: 10_000 }).toMatch(/^\d+ quads? split into triangles(, |$)/);
      expect(await win.locator('#status-message').getAttribute('data-kind')).toBe('warning');
      expect(await win.locator('#status-message').getAttribute('title')).toMatch(new RegExp(`^moved 1 point of ${esc(await named(win, 1))}; \\d+ quads? bent out of flat`));
      let d = await savedDesign(win, path);
      expect(hasPoint(pointsOfPart(d), [corner[0], corner[1], corner[2] + FEET_PER_METER])).toBe(true);
      expect(hasPoint(pointsOfPart(d), corner)).toBe(false);
      expect(api.staleNormalCorners(api.getPart(d, 1)!.faces)).toBe(0);
      // The pick followed the point: G again moves the same corner.
      expect(await picked()).toBe(1);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).not.toBe(TEXT.menu.undoThis(TEXT.transform.move));
      d = await savedDesign(win, path);
      expect(hasPoint(pointsOfPart(d), corner)).toBe(true);
      expect(await picked()).toBe(1); // and came back with the undo

      // press 2, Alt+click the loop Claude cut, X → Delete → Dissolve edges → the face count is back to the count before the cut
      await win.keyboard.press('2');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('edges');
      await win.keyboard.down('Alt');
      await win.mouse.click(...at([4.9, 2, 0]));
      await win.keyboard.up('Alt');
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.model.picked(await named(win, 1), 16, 'edges'));
      await win.keyboard.press('x');
      await expect.poll(() => win.locator('.floating-menu .fm-title').innerText(), { timeout: 10_000 }).toBe(TEXT.edit.deleteTitle);
      expect(await win.locator('.floating-menu button').allInnerTexts()).toEqual([TEXT.edit.deletePoints, TEXT.edit.deleteEdges, TEXT.edit.deleteFaces, TEXT.edit.dissolvePoints, TEXT.edit.dissolveEdges, TEXT.edit.dissolveFaces, TEXT.edit.collapse]);
      await win.locator('.floating-menu button[data-id="dissolveEdges"]').click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.edit.dissolveEdges));
      d = await savedDesign(win, path);
      expect(api.getPart(d, 1)!.faces.length).toBe(facesBefore);
      expect(pointsOfPart(d)).toHaveLength(t.points.length);

      // press 3, pick a face; S 0.5 Enter → the face is half size
      await win.keyboard.press('3');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
      await win.mouse.click(...at([4.9, 14, 0]));
      await expect.poll(picked, { timeout: 10_000 }).toBe(1);
      for (const k of ['s', '0', '.', '5', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.scale));
      d = await savedDesign(win, path);
      const c: api.Vec3 = [nearAt(12, true)[0], 14, 0];
      for (const q of [nearAt(12, true), nearAt(12, false), nearAt(16, true), nearAt(16, false)]) {
        expect(hasPoint(pointsOfPart(d), [c[0] + (q[0] - c[0]) / 2, c[1] + (q[1] - c[1]) / 2, c[2] + (q[2] - c[2]) / 2])).toBe(true);
      }
      expect(api.staleNormalCorners(api.getPart(d, 1)!.faces)).toBe(0);

      // X in faces mode → Delete: Points, Edges, Faces, a line, Dissolve points, edges, faces, Collapse; Faces → the
      // picked face goes in one step, Undo Delete faces; Ctrl+Z → it is back, and picked again
      const facesNow = api.getPart(d, 1)!.faces.length;
      expect(await picked()).toBe(1);
      await win.keyboard.press('x');
      await expect.poll(() => win.locator('.floating-menu .fm-title').innerText(), { timeout: 10_000 }).toBe(TEXT.edit.deleteTitle);
      expect(await win.locator('.floating-menu button').allInnerTexts()).toEqual([TEXT.edit.deletePoints, TEXT.edit.deleteEdges, TEXT.edit.deleteFaces, TEXT.edit.dissolvePoints, TEXT.edit.dissolveEdges, TEXT.edit.dissolveFaces, TEXT.edit.collapse]);
      expect(await win.locator('.floating-menu .fm-sep').count()).toBe(1);
      await win.locator('.floating-menu button[data-id="faces"]').click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.edit.deleteStep.faces));
      d = await savedDesign(win, path);
      expect(api.getPart(d, 1)!.faces.length).toBe(facesNow - 1);
      expect(api.staleNormalCorners(api.getPart(d, 1)!.faces)).toBe(0);
      await expect.poll(picked, { timeout: 10_000 }).toBe(0);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.scale));
      await expect.poll(picked, { timeout: 10_000 }).toBe(1);
      d = await savedDesign(win, path);
      expect(api.getPart(d, 1)!.faces.length).toBe(facesNow);

      // M with two points picked → the menu; At centre → one point fewer
      await win.keyboard.press('1');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('points');
      await win.mouse.click(...at(nearAt(20, true)));
      await win.keyboard.down('Shift');
      await win.mouse.click(...at(nearAt(20, false)));
      await win.keyboard.up('Shift');
      await expect.poll(picked, { timeout: 10_000 }).toBe(2);

      // The item panel says Median, with the two points' middle; x typed in metres, Apply → both move, one step Move,
      // and the pick is kept
      const [p20, q20] = [nearAt(20, true), nearAt(20, false)];
      const shown = (v: number): string => (v / FEET_PER_METER).toFixed(3);
      expect(await win.locator('#item [data-group="median"] .name').first().innerText()).toBe(TEXT.item.median);
      for (const [k, axis] of ['x', 'y', 'z'].entries()) {
        await expect.poll(() => win.locator(`#item [data-field="median-${axis}"]`).inputValue(), { timeout: 10_000 }).toBe(shown((p20[k]! + q20[k]!) / 2));
      }
      await win.locator('#item [data-field="median-x"]').fill('2');
      await win.locator('#item button[data-apply="all"]').click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      d = await savedDesign(win, path);
      const dx = 2 * FEET_PER_METER - p20[0];
      expect(hasPoint(pointsOfPart(d), [p20[0] + dx, p20[1], p20[2]])).toBe(true);
      expect(hasPoint(pointsOfPart(d), [q20[0] + dx, q20[1], q20[2]])).toBe(true);
      expect(hasPoint(pointsOfPart(d), p20)).toBe(false);
      expect(await picked()).toBe(2);
      await expect.poll(() => win.locator('#item [data-field="median-x"]').inputValue(), { timeout: 10_000 }).toBe('2.000');
      // One point picked: the row says Point
      await win.keyboard.down('Shift');
      await win.mouse.click(...at([q20[0] + dx, q20[1], q20[2]]));
      await win.keyboard.up('Shift');
      await expect.poll(picked, { timeout: 10_000 }).toBe(1);
      await expect.poll(() => win.locator('#item [data-group="median"] .name').first().innerText(), { timeout: 10_000 }).toBe(TEXT.item.point);
      await win.keyboard.down('Shift');
      await win.mouse.click(...at([q20[0] + dx, q20[1], q20[2]]));
      await win.keyboard.up('Shift');
      await expect.poll(picked, { timeout: 10_000 }).toBe(2);
      const drawn = (await editState(win))!.drawn.points;
      await win.mouse.move(box.x + 40, box.y + 40);
      await win.keyboard.press('m');
      await expect.poll(() => win.locator('.floating-menu .fm-title').innerText(), { timeout: 10_000 }).toBe(TEXT.edit.mergeTitle);
      expect(await win.locator('.floating-menu button').allInnerTexts()).toEqual([TEXT.edit.atCentre, TEXT.edit.atFirst, TEXT.edit.atLast, TEXT.edit.collapse, TEXT.edit.byDistance]);
      expect(await win.locator('.floating-menu button[data-id="first"]').isDisabled()).toBe(false); // picked one by one
      expect(await win.locator('.floating-menu input[data-id="distance"]').inputValue()).toBe('0.0001 m');
      await win.locator('.floating-menu button[data-id="centre"]').click();
      await expect.poll(async () => (await editState(win))?.drawn.points, { timeout: 10_000 }).toBe(drawn - 1);
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undoThis(TEXT.edit.atCentre));
      // the merged point stays picked, as in Blender; Ctrl+Z → both points picked again; Ctrl+Shift+Z → the merge again
      await expect.poll(picked, { timeout: 10_000 }).toBe(1);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      await expect.poll(async () => (await editState(win))?.drawn.points, { timeout: 10_000 }).toBe(drawn);
      await expect.poll(picked, { timeout: 10_000 }).toBe(2);
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.model.picked(await named(win, 1), 2, 'points'));
      await win.keyboard.press('Control+Shift+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.edit.atCentre));
      await expect.poll(picked, { timeout: 10_000 }).toBe(1);

      // A, M, At centre: core refuses, and the status bar shows it as a problem with its glyph
      await win.keyboard.press('a');
      await win.keyboard.press('m');
      await expect.poll(() => win.locator('.floating-menu').count(), { timeout: 10_000 }).toBe(1);
      expect(await win.locator('.floating-menu button[data-id="first"]').isDisabled()).toBe(true); // A gives no order
      await win.locator('.floating-menu button[data-id="centre"]').click();
      await expect.poll(() => win.evaluate(() => document.getElementById('status-message')?.dataset.kind), { timeout: 10_000 }).toBe('problem');
      expect(await win.locator('#status-message .glyph.problem').count()).toBe(1);
      expect(await status()).toContain(`can't merge points of ${await named(win, 1)}`);
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undoThis(TEXT.edit.atCentre));
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM));
    }
  });

  it('menus without keys: Object › Delete from the app menu and a right click, a right drag still orbits, and the Mesh menu leads to Merge and Delete', async () => {
    const path = join(dir, 'MenuTube.SoH');
    const bytes = api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Tube'), api.addSectionLoft(TUBE6)).design);
    writeFileSync(path, bytes);
    const faces = api.facesOf(api.loadDesign(bytes), 1) as api.Face[];
    const t = api.meshTopology(faces);
    const nearAt = (y: number, up: boolean): api.Vec3 => t.points.find((p) => p[1] === y && p[0] > 4.8 && (up ? p[2] > 0 : p[2] < 0))! as api.Vec3;
    /** Clicks the app menu's `top` › `label` as a person would: 'clicked', or 'grayed' or 'none' and nothing done. */
    const menuClick = (top: string, label: string): Promise<string> =>
      app!.evaluate(({ Menu }, [top, label]) => {
        const item = Menu.getApplicationMenu()?.items.find((i) => i.label === top)?.submenu?.items.find((i) => i.label === label);
        if (!item) return 'none';
        if (!item.enabled) return 'grayed';
        (item.click as () => void)();
        return 'clicked';
      }, [top, label] as const);
    const menuTitle = (): Promise<string | null> => win.evaluate(() => document.querySelector<HTMLElement>('.floating-menu .fm-title')?.innerText ?? null);
    const menuAt = async (): Promise<[number, number]> => {
      const b = (await win.locator('.floating-menu').boundingBox())!;
      return [Math.round(b.x), Math.round(b.y)];
    };
    // A floating menu opens with its top left at `at`, unless it would run past the bottom of the pane it sits in (a
    // smaller window, as the box's xvfb one): then it moves up to fit (floating-menu.ts menuPlace), its bottom inside the
    // pane and the window.
    const expectMenuAt = async (at: readonly [number, number]): Promise<void> => {
      const m = await win.evaluate(() => {
        const el = document.querySelector<HTMLElement>('.floating-menu')!;
        const b = el.getBoundingClientRect();
        return { x: b.x, y: b.y, bottom: b.bottom, room: el.parentElement!.getBoundingClientRect().bottom, window: window.innerHeight };
      });
      expect(Math.round(m.x)).toBe(at[0]);
      if (at[1] + (m.bottom - m.y) <= m.room) expect(Math.round(m.y)).toBe(at[1]);
      else {
        expect(m.y).toBeLessThan(at[1]);
        expect(m.bottom).toBeLessThanOrEqual(m.room + 1);
      }
      expect(m.bottom).toBeLessThanOrEqual(m.window + 1);
    };
    const selected = (): Promise<string> => win.locator('#status-selection').innerText();
    /** Object › Prop's entries, in the menu's order, each with the reason its action gives on a plain part of a plain design. */
    const PROP_ENTRIES = [
      ['prop.makeLocal', TEXT.props.needsPlaced],
      ['prop.revert', TEXT.props.needsPlaced],
      ['prop.make', TEXT.props.notLibrary],
      ['prop.update', TEXT.props.notLibrary],
      ['prop.dissolve', TEXT.props.notLibrary],
    ] as const;
    app = await launch({
      args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    const win = await designPage(app);
    await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
    await win.locator('#tabs button[data-id="model"]').click();
    await win.keyboard.press('Home');
    const box = await win.locator('#view canvas').boundingBox();
    if (!box) throw new Error('the view has no canvas');
    const mid: [number, number] = [Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2)];

    // Object mode, the hull selected: Object › Delete in the app menu → the part goes, one step "Undo Delete"; Ctrl+Z
    await win.mouse.click(...mid);
    await expect.poll(selected, { timeout: 10_000 }).toContain(await named(win, 1));
    await expect.poll(() => menuClick(TEXT.menu.object, TEXT.menu.objectDelete), { timeout: 10_000 }).toBe('clicked');
    await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.menu.deleteStep));
    let d = await savedDesign(win, path);
    expect(api.getPart(d, 1) ?? null).toBeNull();
    // Nothing selected now: the app menu's Delete is grayed, and the Mesh menu isn't there in object mode
    await expect.poll(() => menuClick(TEXT.menu.object, TEXT.menu.objectDelete), { timeout: 10_000 }).toBe('grayed');
    expect(await menuClick(TEXT.menu.mesh, TEXT.menu.meshDelete)).toBe('none');
    await win.keyboard.press('Control+Z');
    await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
    d = await savedDesign(win, path);
    expect(api.getPart(d, 1)).not.toBeNull();

    // A right click on the view → the Object menu at the pointer; Delete → the same, one step; Ctrl+Z
    await win.mouse.click(...mid);
    await expect.poll(selected, { timeout: 10_000 }).toContain(await named(win, 1));
    await win.mouse.click(...mid, { button: 'right' });
    await expect.poll(menuTitle, { timeout: 10_000 }).toBe(TEXT.menu.object);
    await expectMenuAt(mid);
    const entries = await win.locator('.floating-menu button').allInnerTexts();
    // Entries of all its groups, Show/Hide's, Snap's and Prop's in place among them, in the menu's order.
    const first: string[] = [TEXT.menu.objectDuplicate, TEXT.menu.objectJoin, TEXT.menu.hideSelected, TEXT.menu.showHidden, TEXT.cursor.toSelected, ...PROP_ENTRIES.map(([a]) => TEXT.actions[a]), TEXT.menu.objectDelete, TEXT.menu.unwrap, TEXT.menu.toolsAtPointer];
    expect(entries.filter((e) => first.includes(e))).toEqual(first);
    // Each grayed with its action's reason: no placed prop for the first two, not a prop library for the other three.
    for (const [a, why] of PROP_ENTRIES) {
      const b = win.locator(`.floating-menu button[data-id="${a}"]`);
      expect(await b.isDisabled(), a).toBe(true);
      expect(await b.getAttribute('title'), a).toBe(why);
    }
    await win.locator('.floating-menu button[data-id="object.delete"]').click();
    await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.menu.deleteStep));
    d = await savedDesign(win, path);
    expect(api.getPart(d, 1) ?? null).toBeNull();
    await win.keyboard.press('Control+Z');
    await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);

    // A right drag → the view turns, and no menu opens
    await win.mouse.click(...mid);
    await expect.poll(selected, { timeout: 10_000 }).toContain(await named(win, 1));
    await nextFrame(win);
    const before = await win.locator('#view canvas').screenshot();
    await win.mouse.move(...mid);
    await win.mouse.down({ button: 'right' });
    await win.mouse.move(mid[0] + 30, mid[1] + 10, { steps: 4 });
    await win.mouse.move(mid[0] + 60, mid[1] + 20, { steps: 4 });
    await win.mouse.up({ button: 'right' });
    await nextFrame(win);
    expect(await win.locator('.floating-menu').count()).toBe(0);
    expect((await win.locator('#view canvas').screenshot()).equals(before)).toBe(false);

    // Edit mode, the right side view, two points picked; a right click → the Mesh menu; Merge… → the Merge menu at the
    // same place; At center → merged, one step
    await win.keyboard.press('Home');
    await win.keyboard.press('Tab');
    await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('points');
    await win.keyboard.press('Numpad3');
    const at = await rightViewProjector(win, faces);
    await win.mouse.click(...at(nearAt(20, true)));
    await win.keyboard.down('Shift');
    await win.mouse.click(...at(nearAt(20, false)));
    await win.keyboard.up('Shift');
    await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(2);
    const drawn = (await editState(win))!.drawn.points;
    const spot: [number, number] = [Math.round(box.x + box.width * 0.3), Math.round(box.y + box.height * 0.3)];
    await win.mouse.click(...spot, { button: 'right' });
    await expect.poll(menuTitle, { timeout: 10_000 }).toBe(TEXT.menu.mesh);
    // The mesh actions, with Show/Hide's, the shading's and Snap's in place, and the tools of edit mode, in the menu's order.
    const meshEntries = await win.locator('.floating-menu button').allInnerTexts();
    const wanted: string[] = [TEXT.menu.meshDelete, TEXT.menu.meshMerge, TEXT.menu.meshDissolve, TEXT.menu.meshExtrude, TEXT.menu.hideSelected, TEXT.menu.showHidden, TEXT.actions['mesh.shadeSmooth'], TEXT.cursor.toSelected, TEXT.menu.unwrap, TEXT.menu.toolsAtPointer];
    expect(meshEntries.filter((e) => wanted.includes(e))).toEqual(wanted);
    await expectMenuAt(spot);
    await win.locator('.floating-menu button[data-id="mesh.merge"]').click();
    await expect.poll(menuTitle, { timeout: 10_000 }).toBe(TEXT.edit.mergeTitle);
    await expectMenuAt(spot);
    await win.locator('.floating-menu button[data-id="centre"]').click();
    await expect.poll(async () => (await editState(win))?.drawn.points, { timeout: 10_000 }).toBe(drawn - 1);
    expect(await undoLabelOf(app!)).toBe(TEXT.menu.undoThis(TEXT.edit.atCentre));
    await win.keyboard.press('Control+Z');
    await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
    await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(2);

    // Mesh › Delete… in the app menu → the Delete menu in the view, at the pointer's last place
    await expect.poll(() => menuClick(TEXT.menu.mesh, TEXT.menu.meshDelete), { timeout: 10_000 }).toBe('clicked');
    await expect.poll(menuTitle, { timeout: 10_000 }).toBe(TEXT.edit.deleteTitle);
    expect(await menuAt()).toEqual(spot);
    expect(await menuClick(TEXT.menu.object, TEXT.menu.objectDelete)).toBe('none');
    await win.keyboard.press('Escape');
    await expect.poll(() => win.locator('.floating-menu').count(), { timeout: 10_000 }).toBe(0);
    // Nothing picked: Mesh › Delete… is grayed, and the right-click menu grays its entries and says why
    await win.keyboard.press('Alt+A');
    await expect.poll(() => menuClick(TEXT.menu.mesh, TEXT.menu.meshDelete), { timeout: 10_000 }).toBe('grayed');
    await win.mouse.click(...spot, { button: 'right' });
    await expect.poll(menuTitle, { timeout: 10_000 }).toBe(TEXT.menu.mesh);
    expect(await win.locator('.floating-menu button[data-id="mesh.delete"]').isDisabled()).toBe(true);
    expect(await win.locator('.floating-menu button[data-id="mesh.delete"]').getAttribute('title')).toBe(TEXT.edit.nothingPicked);
  });

  it('linked duplicates: Object › Duplicate Linked, the copy moved and put down, E on a face changes both, a right click › Unlink', async () => {
    const path = join(dir, 'Linked.SoH');
    // Hull #1, an 8 x 8 x 4 ft box about the origin
    const start = api.applyEdit(api.newDesign('spacecraft', 'Linked'), api.addPartOfType('Hull', { faces: api.box([-4, -4, -2], [4, 4, 2]) })).design;
    writeFileSync(path, api.saveDesign(start));
    const faces = api.facesOf(start, 1) as api.Face[];
    const menuClick = (top: string, label: string): Promise<string> =>
      app!.evaluate(({ Menu }, [top, label]) => {
        const item = Menu.getApplicationMenu()?.items.find((i) => i.label === top)?.submenu?.items.find((i) => i.label === label);
        if (!item) return 'none';
        if (!item.enabled) return 'grayed';
        (item.click as () => void)();
        return 'clicked';
      }, [top, label] as const);
    const topZ = (d: api.Design, id: number): number => Math.max(...(api.facesOf(d, id) as api.Face[]).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[2]))));
    const centreOf = (d: api.Design, id: number): api.Vec3 => {
      const ps = (api.facesOf(d, id) as api.Face[]).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos)));
      return [0, 1, 2].map((k) => (Math.min(...ps.map((p) => p[k]!)) + Math.max(...ps.map((p) => p[k]!))) / 2) as unknown as api.Vec3;
    };
    const links = (): unknown => (JSON.parse(textInside(path) ?? '{}') as { links?: unknown }).links ?? null;
    app = await launch({
      args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      await win.keyboard.press('Numpad7');
      const at = await rightViewProjector(win, faces, 'top');
      const selected = (): Promise<string> => win.locator('#status-selection').innerText();

      // Nothing linked yet: Object › Unlink is grayed. The box selected: Object › Duplicate Linked → the copy follows
      // the pointer, nothing made until the click puts it down; then one step, the copy selected
      const onBox = at([0, 0, 2]);
      await win.mouse.click(...onBox);
      await expect.poll(selected, { timeout: 10_000 }).toBe(await named(win, 1));
      await expect.poll(() => menuClick(TEXT.menu.object, TEXT.menu.objectUnlink), { timeout: 10_000 }).toBe('grayed');
      await expect.poll(() => menuClick(TEXT.menu.object, TEXT.menu.objectDuplicateLinked), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('transforming');
      const put = at([16, 0, 2]);
      await win.mouse.move(onBox[0] + (put[0] - onBox[0]) / 2, onBox[1], { steps: 4 });
      await win.mouse.move(put[0], onBox[1], { steps: 4 });
      await nextFrame(win);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      await win.mouse.click(put[0], onBox[1]);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.menu.duplicateLinkedStep));
      await expect.poll(selected, { timeout: 10_000 }).toBe(await named(win, 2));
      await win.keyboard.press('Control+S');
      await expect.poll(links, { timeout: 10_000 }).not.toBeNull();
      const placed = api.loadDesign(readFileSync(path));
      const copyAt = centreOf(placed, 2);
      expect(copyAt[0]).toBeGreaterThan(8); // moved clear of the box, to the right
      expect(Object.values(links() as Record<string, { parts: { id: number }[] }>).map((g) => g.parts.map((p) => p.id))).toEqual([[1, 2]]);

      // The box in edit mode, its top face picked, E: the copy gets the new segment too
      await win.mouse.click(...onBox);
      await expect.poll(selected, { timeout: 10_000 }).toBe(await named(win, 1));
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.part, { timeout: 10_000 }).toBe(1);
      await win.keyboard.press('3');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
      await win.mouse.click(...onBox);
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(1);
      for (const k of ['e', '1', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 20_000 }).toBe(TEXT.menu.undoThis(TEXT.extrude.step));
      const before = readFileSync(path);
      await win.keyboard.press('Control+S');
      await expect.poll(() => !readFileSync(path).equals(before), { timeout: 10_000 }).toBe(true);
      const pulled = api.loadDesign(readFileSync(path));
      expect(topZ(pulled, 1)).not.toBe(2);
      expect(Math.abs(topZ(pulled, 2) - topZ(pulled, 1))).toBeLessThan(1e-4);
      expect(api.staleNormalCorners(api.getPart(pulled, 2)!.faces)).toBe(0);

      // Object mode, both parts framed, the copy selected: a right click › Unlink → one step, the link gone from the companion
      await win.keyboard.press('Tab');
      await expect.poll(() => editState(win), { timeout: 10_000 }).toBeNull();
      await win.keyboard.press('Home');
      await win.keyboard.press('Numpad7');
      const both = await rightViewProjector(win, [1, 2].flatMap((id) => api.facesOf(pulled, id) as api.Face[]), 'top');
      const onCopy = both([copyAt[0], copyAt[1], topZ(pulled, 2)]);
      await win.mouse.click(...onCopy);
      await expect.poll(selected, { timeout: 10_000 }).toBe(await named(win, 2));
      await win.mouse.click(...onCopy, { button: 'right' });
      await expect.poll(() => win.locator('.floating-menu button[data-id="object.unlink"]').isDisabled(), { timeout: 10_000 }).toBe(false);
      await win.locator('.floating-menu button[data-id="object.unlink"]').click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Unlink'));
      await win.keyboard.press('Control+S');
      await expect.poll(links, { timeout: 10_000 }).toBeNull();
    } finally {
      await cleanUp(killApp);
    }
  });

  it('Correct UVs in the header: a move slides the point over the texture; off, the texture stretches', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-uvs-'));
    const path = join(dir, 'Grid.SoH');
    // A flat 8 ft grid of 2 ft quads on z = 0, u = x / 8, v = y / 8, lit smooth.
    const vs: api.Vec3[] = [];
    for (let i = 0; i <= 4; i++) for (let j = 0; j <= 4; j++) vs.push([2 * j, 2 * i, 0]);
    const polys: number[][] = [];
    for (let i = 0; i < 4; i++) for (let j = 0; j < 4; j++) polys.push([i * 5 + j, i * 5 + j + 1, i * 5 + j + 6, i * 5 + j + 5]);
    const grid = (api.mesh(vs, polys) as api.Face[]).map((f) => ({ ...f, tris: f.tris.map((tri) => tri.map((v) => ({ ...v, uv: [v.pos[0] / 8, v.pos[1] / 8] }))) })) as api.Face[];
    const base = api.applyEdit(api.newDesign('spacecraft', 'Grid'), api.addPartOfType('Hull', { faces: grid })).design;
    writeFileSync(path, api.saveDesign(api.applyEdit(base, api.smoothParts([1])).design));
    const faces = api.facesOf(api.loadDesign(readFileSync(path)), 1) as api.Face[];
    const uvsAt = (d: api.Design, p: readonly number[]): number[][] => {
      const out: number[][] = [];
      for (const f of api.getPart(d, 1)!.faces) for (const tri of f.tris) for (const v of tri) {
        if (v.pos.every((x, k) => Math.abs(x - p[k]!) < 1e-4) && !out.some((u) => Math.abs(u[0]! - v.uv[0]) < 1e-6 && Math.abs(u[1]! - v.uv[1]) < 1e-6)) out.push([v.uv[0], v.uv[1]]);
      }
      return out;
    };
    try {
      const { win, call } = await launchWithClaude(path, claudeDir);
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');
      await win.mouse.click(box.x + box.width / 2 + 10, box.y + box.height / 2 + 10);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      // Correct UVs is shown only in edit mode, and starts off
      const options = win.locator('#model-header button[data-choice="edit-options"]');
      const toggle = win.locator('#view .floating-menu button[data-id="mesh.correctUvs"]');
      expect(await options.isVisible()).toBe(false);
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('points');
      expect(await options.isVisible()).toBe(true);
      await win.keyboard.press('Numpad7');
      const at = await rightViewProjector(win, faces, 'top');

      // press 1, click an inner corner; turn Correct UVs on; G X 0.2 Enter → one step, Move; the corner moved, and its
      // UV is the texture's UV at its new place
      const inner = [4, 4, 0];
      await win.mouse.click(...at(inner));
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(1);
      await options.click();
      expect(await toggle.getAttribute('aria-current')).toBeNull();
      await toggle.click();
      expect(await toggle.getAttribute('aria-current')).toBe('step');
      await win.keyboard.press('Escape');
      for (const k of ['g', 'x', '0', '.', '2', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      const x1 = 4 + 0.2 * FEET_PER_METER;
      expect(await call('get_part', { id: 1 })).toContain('Hull');
      let d = await savedDesign(win, path);
      expect(uvsAt(d, [x1, 4, 0])).toHaveLength(1);
      expect(uvsAt(d, [x1, 4, 0])[0]![0]).toBeCloseTo(x1 / 8, 5);
      expect(uvsAt(d, [x1, 4, 0])[0]![1]).toBeCloseTo(0.5, 5);
      expect(api.staleNormalCorners(api.getPart(d, 1)!.faces)).toBe(0);

      // turn it off, G X 0.2 Enter → the UV is as it was before this move
      await options.click();
      await toggle.click();
      expect(await toggle.getAttribute('aria-current')).toBeNull();
      await win.keyboard.press('Escape');
      for (const k of ['g', 'x', '0', '.', '2', 'Enter']) await win.keyboard.press(k);
      const x2 = 4 + 0.4 * FEET_PER_METER;
      // The step has no new label to wait on, so save until the file holds the moved point.
      await expect.poll(async () => {
        await win.keyboard.press('Control+S');
        return uvsAt(api.loadDesign(readFileSync(path)), [x2, 4, 0]).length;
      }, { timeout: 10_000 }).toBe(1);
      d = api.loadDesign(readFileSync(path));
      expect(uvsAt(d, [x2, 4, 0])[0]![0]).toBeCloseTo(x1 / 8, 5);
      // Tab out and back: the toggle keeps its state for the window
      await options.click();
      await toggle.click();
      await win.keyboard.press('Escape');
      await win.keyboard.press('Tab');
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('points');
      await options.click();
      expect(await toggle.getAttribute('aria-current')).toBe('step');
      await win.keyboard.press('Escape');

      // press 3, click the corner face (0 to 2 on x and y), G X 0.5 Enter: the part as drawn and saved is what core's
      // moveElements with uv: 'correct' makes of the design before the move; after Ctrl+Z it is that design again, and
      // after Ctrl+Shift+Z the moved one. During the drag the texture moves with the face; the corrected UVs come at
      // confirm.
      // The file holds the design as it is: the last move was saved above, and the toggle and Tab change nothing in it.
      const before = api.loadDesign(readFileSync(path));
      const cornerFace: api.Vec3[] = [[0, 0, 0], [2, 0, 0], [2, 2, 0], [0, 2, 0]];
      const fi = api.getPart(before, 1)!.faces.findIndex((f) => {
        const ps = f.tris.flat().map((v) => v.pos);
        return cornerFace.every((q) => ps.some((p) => p.every((x, k) => Math.abs(x - q[k]!) < 1e-4))) && ps.every((p) => cornerFace.some((q) => p.every((x, k) => Math.abs(x - q[k]!) < 1e-4)));
      });
      expect(fi).toBeGreaterThanOrEqual(0);
      await win.keyboard.press('3');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
      await win.mouse.click(...at([1, 1, 0]));
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(1);
      for (const k of ['g', 'x', '0', '.', '5', 'Enter']) await win.keyboard.press(k);
      const want = api.applyEdit(before, api.moveElements(1, { faces: [fi] }, api.translation([0.5 * FEET_PER_METER, 0, 0]), { uv: 'correct' })).design;
      /** Every corner of part 1 as position and UV, rounded as the file stores them, sorted. */
      const cornersOfPart = (x: api.Design): string[] =>
        api.getPart(x, 1)!.faces.flatMap((f) => f.tris.flat().map((v) => `${v.pos.map((c) => Math.fround(c).toFixed(4)).join(',')}: ${v.uv.map((c) => Math.fround(c).toFixed(6)).join(',')}`)).sort();
      expect(cornersOfPart(want)).not.toEqual(cornersOfPart(before));
      await expect.poll(async () => cornersOfPart(await savedDesign(win, path)), { timeout: 10_000 }).toEqual(cornersOfPart(want));
      expect(api.staleNormalCorners(api.getPart(api.loadDesign(readFileSync(path)), 1)!.faces)).toBe(0);
      await win.keyboard.press('Control+Z');
      await expect.poll(async () => cornersOfPart(await savedDesign(win, path)), { timeout: 10_000 }).toEqual(cornersOfPart(before));
      await win.keyboard.press('Control+Shift+Z');
      await expect.poll(async () => cornersOfPart(await savedDesign(win, path)), { timeout: 10_000 }).toEqual(cornersOfPart(want));
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM));
    }
  });

  it('the ship directions show, and the live symmetry switch mirrors picks, keeps seams and asks before reshaping', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-sym-'));
    const path = join(dir, 'SymTube.SoH');
    // A lofted hull, symmetric about x = 0: 16 points round, two of them on the seam (top and bottom), three stations.
    const onAxes = (r: number): [number, number][] => Array.from({ length: 16 }, (_, i) => [r * Math.cos((2 * Math.PI * i) / 16), r * Math.sin((2 * Math.PI * i) / 16)]);
    const spec: api.SectionLoftSpec = { frames: [0, 10, 20].map((y) => ({ origin: [0, y, 0] as api.Vec3, u: [0, 0, 1] as api.Vec3, v: [1, 0, 0] as api.Vec3, profile: onAxes(5) })), caps: 'none' };
    const bytes = api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'SymTube'), api.addSectionLoft(spec)).design);
    writeFileSync(path, bytes);
    const faces = api.facesOf(api.loadDesign(bytes), 1) as api.Face[];
    const t = api.meshTopology(faces);
    const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
    expect(api.isMirrored(faces, sym)).toBe(true);
    // Profile point 14 on the middle station (x -3.54, z 3.54) and its mirror, point 2; the top seam point.
    const left = t.points.find((p) => p[1] === 10 && p[0] < -3 && p[2] > 3)! as api.Vec3;
    const right = t.points.find((p) => p[1] === 10 && p[0] > 3 && p[2] > 3)! as api.Vec3;
    const seam = t.points.find((p) => p[1] === 10 && p[2] > 4.9)! as api.Vec3;
    const up = (p: api.Vec3): api.Vec3 => [p[0], p[1], p[2] + FEET_PER_METER];
    try {
      const { win, call } = await launchWithClaude(path, claudeDir);
      // Main's questions are answered: each is kept, and answered from the queue (Cancel when it is empty).
      await app!.evaluate(() => {
        const g = globalThis as { asked?: string[]; answers?: number[] };
        g.asked = [];
        g.answers = [];
        (globalThis as Answering).answerQuestion = (opts: { message?: string; buttons?: string[] }) => {
          g.asked!.push(opts.message ?? '');
          return g.answers!.shift() ?? (opts.buttons?.length ?? 1) - 1;
        };
      });
      const asked = (): Promise<string[]> => app!.evaluate(() => (globalThis as { asked?: string[] }).asked ?? []);
      const answer = (n: number): Promise<void> => app!.evaluate((_e, k) => void (globalThis as { answers?: number[] }).answers!.push(k), n);
      const symState = async (): Promise<{ part: number | null; on: unknown }> => JSON.parse((await win.locator('#model-header .sym').getAttribute('data-state'))!);
      const planes = (): Promise<string | undefined> => win.evaluate(() => document.getElementById('view')?.dataset.planes);
      const switchButton = win.locator('#model-header button[data-toggle="symmetry"]');

      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');

      // select the hull
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));

      // the gizmo, bottom right, is an arrowed triad: X, Y and Z past the plus ends' arrowheads in the lighter tints, no circle but the center dot; a click on +Y turns the view to look at the bow
      const gizmo = win.locator('#view .axis-gizmo');
      expect((await gizmo.locator('text').allTextContents()).sort()).toEqual(['X', 'Y', 'Z']);
      expect(await gizmo.locator('circle').count()).toBe(1);
      expect(await gizmo.locator('polygon').count()).toBe(3);
      expect(await gizmo.locator('text').evaluateAll((ts) => ts.map((t) => t.getAttribute('fill')).sort())).toEqual(['#9ec1f2', '#b9dc95', '#f2a1a5']);
      expect(await gizmo.locator('polygon').evaluateAll((ps) => ps.map((p) => p.getAttribute('fill')).sort())).toEqual(['#4f8fe8', '#7fbf3f', '#e8545c']);
      const viewBox = (await win.locator('#view').boundingBox())!;
      const gzBox = (await gizmo.boundingBox())!;
      expect(gzBox.x + gzBox.width).toBeGreaterThan(viewBox.x + viewBox.width - 20);
      expect(gzBox.y + gzBox.height).toBeGreaterThan(viewBox.y + viewBox.height - 20);
      expect(gzBox.y + gzBox.height).toBeLessThanOrEqual(viewBox.y + viewBox.height);
      // its size follows the view's height, 80 px at least
      expect(gzBox.width).toBe(gizmoSize(box.height).size);
      expect(gzBox.width).toBeGreaterThanOrEqual(80);
      const ends = async (): Promise<Record<string, [number, number]>> => JSON.parse((await gizmo.getAttribute('data-ends'))!);
      const g = (await gizmo.boundingBox())!;
      // one-off capture for the owner's look check, at the default three-quarter view (set GIZMO_SHOT to a .png path)
      if (process.env.GIZMO_SHOT) await win.screenshot({ path: process.env.GIZMO_SHOT, clip: { x: g.x - 10, y: g.y - 10, width: g.width + 20, height: g.height + 20 } });
      // a click on the +Y arrowhead itself (not where the old bubble sat) turns the view to the front
      const fore = (JSON.parse((await gizmo.getAttribute('data-heads'))!) as Record<string, [number, number]>).fore!;
      await win.mouse.click(g.x + g.width / 2 + fore[0], g.y + g.height / 2 + fore[1]);
      // Front view: the fore end points at the viewer (the centre), starboard to the left.
      await expect.poll(async () => (await ends()).fore, { timeout: 10_000 }).toEqual([0, 0]);
      expect((await ends()).starboard![0]).toBeLessThan(0);
      // hovering the X end names its side of the ship
      const sb = (JSON.parse((await gizmo.getAttribute('data-heads'))!) as Record<string, [number, number]>).starboard!;
      await win.mouse.move(g.x + g.width / 2 + sb[0], g.y + g.height / 2 + sb[1]);
      await expect.poll(() => gizmo.getAttribute('title'), { timeout: 10_000 }).toBe(TEXT.ship.endTip.starboard);
      // the horizon names the way the camera looks: aft, from the front
      const horizon = win.locator('#view .horizon-marks');
      await expect.poll(() => horizon.getAttribute('data-shown'), { timeout: 10_000 }).toBe('aft');
      expect(await horizon.innerText()).toBe(TEXT.ship.horizon.aft);
      // the words are --text at full strength, their size following the view, 11 px at least
      const word = await horizon.locator('span').evaluate((e) => ({ size: getComputedStyle(e).fontSize, opacity: getComputedStyle(e).opacity }));
      expect(word).toEqual({ size: `${horizonTextPx(box.height)}px`, opacity: '1' });
      // the bow marker shows on the green line
      expect(await win.locator('#view .bow-marker').isVisible()).toBe(true);
      expect(await win.locator('#view .bow-marker').innerText()).toBe(TEXT.ship.bow);
      // a drag that starts on the gizmo turns the view, as Blender's does, and picks no end
      const before = await ends();
      await win.mouse.move(g.x + g.width / 2 + 3, g.y + g.height / 2 + 3);
      await win.mouse.down();
      await win.mouse.move(g.x + g.width / 2 - 40, g.y + g.height / 2 - 20, { steps: 8 });
      await win.mouse.up();
      await expect.poll(async () => (await ends()).fore, { timeout: 10_000 }).not.toEqual(before.fore);

      // Symmetry on → no question asked, the plane is drawn
      expect(await planes()).toBe('0');
      // off: the chosen axis reads as chosen (a radio), not as on; the others as nothing
      const axisBtn = (a: string) => win.locator(`#model-header .sym .seg button[data-axis="${a}"]`);
      const look = async (a: string) => ({ on: await axisBtn(a).evaluate((e) => e.classList.contains('on')), chosen: await axisBtn(a).evaluate((e) => e.classList.contains('chosen')), checked: await axisBtn(a).getAttribute('aria-checked') });
      expect(await switchButton.getAttribute('aria-pressed')).toBe('false');
      expect(await look('x')).toEqual({ on: false, chosen: true, checked: 'true' });
      expect(await look('y')).toEqual({ on: false, chosen: false, checked: 'false' });
      await switchButton.click();
      await expect.poll(async () => (await symState()).on, { timeout: 10_000 }).toEqual(sym);
      expect(await switchButton.getAttribute('aria-pressed')).toBe('true');
      expect(await look('x')).toEqual({ on: true, chosen: false, checked: 'true' });
      expect(await asked()).toEqual([]);
      await expect.poll(planes, { timeout: 10_000 }).toBe('1');
      const switchedOn = await undoLabelOf(app!);
      expect(switchedOn).toMatch(/^Undo /);
      // the item panel's location fields say which way is which on the ship
      expect(await win.locator('#item [data-group="location"] label[title]').first().getAttribute('title')).toBe(TEXT.ship.axisTip(0));

      // edit mode; pick a corner on the -x side → the +x corner shows picked
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('points');
      await win.keyboard.press('Numpad7');
      // looking straight down there is no horizon to name
      await expect.poll(() => horizon.getAttribute('data-shown'), { timeout: 10_000 }).toBe('');
      const at = await rightViewProjector(win, faces, 'top');
      await win.mouse.click(...at(left));
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(1);
      const sel = await call('get_selection');
      const shown = JSON.parse(/1 point selected: (\{.*\})/.exec(sel)![1]!) as { points: number[][] };
      expect(shown.points[0]![0]).toBeCloseTo(right[0], 4);

      // G Z 1 Enter → both corners are 1 m higher; a seam point G X 1 Enter → it stays on x = 0
      for (const k of ['g', 'z', '1', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      await win.mouse.click(...at(seam));
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(1);
      for (const k of ['g', 'x', '1', 'Enter']) await win.keyboard.press(k);
      let d = await savedDesign(win, path);
      expect(hasPoint(pointsOfPart(d), up(left))).toBe(true);
      expect(hasPoint(pointsOfPart(d), up(right))).toBe(true);
      expect(hasPoint(pointsOfPart(d), seam)).toBe(true);
      expect(pointsOfPart(d).some((p) => p[1] === 10 && Math.abs(p[2] - 5) < 1e-3 && Math.abs(p[0]) > 1e-4)).toBe(false);
      expect(api.isMirrored(api.getPart(d, 1)!.faces, sym)).toBe(true);

      // Ctrl+Z → both back (the seam move's step, then the corner move's)
      await win.keyboard.press('Control+Z');
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(switchedOn);
      d = await savedDesign(win, path);
      expect(hasPoint(pointsOfPart(d), left)).toBe(true);
      expect(hasPoint(pointsOfPart(d), right)).toBe(true);

      // Symmetry off; move a -x corner alone, Symmetry on → the halves-differ question; Cancel → still off
      await switchButton.click();
      await expect.poll(async () => (await symState()).on, { timeout: 10_000 }).toBe(null);
      await expect.poll(planes, { timeout: 10_000 }).toBe('0');
      await win.mouse.click(...at(left));
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(1);
      for (const k of ['g', 'z', '1', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      d = await savedDesign(win, path);
      expect(hasPoint(pointsOfPart(d), up(left))).toBe(true);
      expect(hasPoint(pointsOfPart(d), right)).toBe(true);
      const lopsided = d;
      await answer(2);
      await switchButton.click();
      await expect.poll(async () => (await asked()).length, { timeout: 10_000 }).toBe(1);
      expect((await asked())[0]!.startsWith(TEXT.symmetry.halvesDiffer(await named(win, 1), '\u0000', '\u0000').split('\u0000')[0]!)).toBe(true);
      expect((await symState()).on).toBe(null);

      // Symmetry on again, Make symmetric now → symmetric and on, one step named Make symmetric
      await answer(0);
      await switchButton.click();
      await expect.poll(async () => (await asked()).length, { timeout: 10_000 }).toBe(2);
      await expect.poll(async () => (await symState()).on, { timeout: 10_000 }).not.toBe(null);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.symmetry.makeSymmetricStep));
      d = await savedDesign(win, path);
      expect(api.isMirrored(api.getPart(d, 1)!.faces, (await symState()).on as api.LiveSymmetry)).toBe(true);

      // Claude: get_part 1 → the answer starts with the hand-edit note, which says the live symmetry changed
      const part = await call('get_part', { id: 1 });
      expect(part.replace(/^Design: SymTube\n/, '')).toMatch(/^Since your last call the user changed the design by hand: [^\n]*the live symmetry changed/);

      // one Ctrl+Z → the -x corner moved again and symmetry off
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      await expect.poll(async () => (await symState()).on, { timeout: 10_000 }).toBe(null);
      d = await savedDesign(win, path);
      expect(api.saveDesign(d)).toEqual(api.saveDesign(lopsided));
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM));
    }
  });

  /** The view's data attribute `name` (#view's dataset), or undefined. */
  const viewData = (win: Page, name: string): Promise<string | undefined> => win.evaluate((n) => document.getElementById('view')?.dataset[n], name);
  /** A plane's width, centre and line from list_references's answer. */
  const planeFacts = (text: string, id: string): { line: string; width: number; centre: number[] } => {
    const line = text.split('\n').find((l) => l.startsWith(`${id}: `)) ?? '';
    const width = Number(/, ([-\d.]+) ft wide/.exec(line)?.[1]);
    const centre = (/center \(([^)]*)\) ft/.exec(line)?.[1] ?? '').split(', ').map(Number);
    return { line, width, centre };
  };

  it('reference pictures: add one, scale it, lock it, Claude adds one, undo, and a missing file leaves its frame', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-refs-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-refs-project-'));
    const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    try {
      const { win, call } = await launchWithClaude(null, claudeDir, project);
      // A 400 × 200 JPEG, made by the page's own encoder, outside the project folder.
      const jpg = await win.evaluate(async () => {
        const c = new OffscreenCanvas(400, 200);
        const g = c.getContext('2d')!;
        g.fillStyle = 'rgb(200, 60, 60)';
        g.fillRect(0, 0, 200, 200);
        g.fillStyle = 'rgb(60, 60, 200)';
        g.fillRect(200, 0, 200, 200);
        return Array.from(new Uint8Array(await (await c.convertToBlob({ type: 'image/jpeg', quality: 0.9 })).arrayBuffer()));
      });
      const jpgPath = join(claudeDir, 'side.jpg');
      writeFileSync(jpgPath, Uint8Array.from(jpg));
      await app!.evaluate(({ dialog }, p) => {
        dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [p] })) as unknown as typeof dialog.showOpenDialog;
      }, jpgPath);
      await win.locator('#tabs button[data-id="model"]').click();
      const refs = win.locator('#references');
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');

      // References › Add picture… on Left (the default) → a plane is drawn and the file is a PNG in references/
      expect(await refs.locator('select[data-group="add-view"]').inputValue()).toBe('left');
      // choosing a view in the dropdown gives the focus back, so G, R, S, Delete and Ctrl+Z reach the view again
      const addView = refs.locator('select[data-group="add-view"]');
      for (const v of ['top', 'left']) {
        await addView.focus();
        await addView.selectOption(v);
        expect(await win.evaluate(() => document.activeElement?.tagName), v).not.toBe('SELECT');
      }
      expect(await addView.inputValue()).toBe('left');
      await refs.locator('button[data-action="add-picture"]').click();
      await expect.poll(() => refs.getAttribute('data-count'), { timeout: 10_000 }).toBe('1');
      await expect.poll(() => viewData(win, 'references'), { timeout: 10_000 }).toBe('1');
      const stored = join(project, 'references', 'side.png');
      expect(existsSync(stored)).toBe(true);
      expect([...readFileSync(stored).subarray(0, 8)]).toEqual(PNG_SIGNATURE);
      expect(api.pngSize(new Uint8Array(readFileSync(stored)))).toEqual([400, 200]);
      const first = planeFacts(await call('list_references'), 'ref-1');
      // An answer to Claude names a file by its full path.
      expect(first.line).toContain(`ref-1: ${stored}, left side, `);
      const w0 = first.width;
      expect(w0).toBeCloseTo(10 * FEET_PER_METER, 1); // an empty design's 10 m

      // Set scale…, two clicks 100 px apart on it from the left, 10 m, Enter → the picked points are 10 m apart
      await win.keyboard.press('Control+Numpad3');
      const [cx, cy] = [box.x + box.width / 2, box.y + box.height / 2];
      await refs.locator('[data-ref="ref-1"] button[data-action="set-scale"]').click();
      await expect.poll(() => viewData(win, 'scalePick'), { timeout: 10_000 }).toBe('0');
      await win.mouse.click(cx - 50, cy);
      await expect.poll(() => viewData(win, 'scalePick'), { timeout: 10_000 }).toBe('1');
      await win.mouse.click(cx + 50, cy);
      await expect.poll(() => viewData(win, 'scalePicked'), { timeout: 10_000 }).not.toBeUndefined();
      const pair = JSON.parse((await viewData(win, 'scalePicked'))!) as [[number, number], [number, number]];
      const pickedFt = Math.hypot(pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]);
      await expect.poll(() => win.evaluate(() => (document.activeElement as HTMLElement | null)?.dataset.field), { timeout: 10_000 }).toBe('scale-length');
      await win.keyboard.type('10 m');
      await win.keyboard.press('Enter');
      await expect.poll(async () => planeFacts(await call('list_references'), 'ref-1').width, { timeout: 10_000 }).not.toBe(w0);
      const w1 = planeFacts(await call('list_references'), 'ref-1').width;
      const want = (w0 * 10 * FEET_PER_METER) / pickedFt;
      expect(Math.abs(w1 - want) / want).toBeLessThan(0.002);

      // click it → it is selected; lock it, click it → nothing selected, its width field disabled
      await win.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
      await win.keyboard.press('Home');
      await win.mouse.click(cx, cy);
      await expect.poll(() => viewData(win, 'referenceSelected'), { timeout: 10_000 }).toBe('ref-1');
      expect(await win.locator('#status-selection').innerText()).toBe(TEXT.reference.pickedPlane('references/side.png'));
      await refs.locator('[data-ref="ref-1"] button[data-action="locked"]').click();
      await expect.poll(async () => planeFacts(await call('list_references'), 'ref-1').line, { timeout: 10_000 }).toMatch(/, locked, /);
      await win.mouse.click(cx, cy);
      await expect.poll(() => viewData(win, 'referenceSelected'), { timeout: 10_000 }).toBe('');
      expect(await win.locator('#status-selection').innerText()).toBe(TEXT.status.nothingSelected);
      expect(await refs.locator('[data-ref="ref-1"] input[data-field="width"]').isDisabled()).toBe(true);

      // Claude: a locked plane can't be resized; a second plane from the same file goes on top
      await expect(call('add_or_change_reference', { id: 'ref-1', width_ft: 50 })).rejects.toThrow(/locked/);
      await call('add_or_change_reference', { file: 'references/side.png', view: 'top' });
      await expect.poll(() => refs.getAttribute('data-count'), { timeout: 10_000 }).toBe('2');

      // Ctrl+Z three times (Claude's plane, the lock, the scale) → one plane, not locked, at its first width
      for (let i = 0; i < 3; i++) await win.keyboard.press('Control+Z');
      await expect.poll(() => refs.getAttribute('data-count'), { timeout: 10_000 }).toBe('1');
      const back = planeFacts(await call('list_references'), 'ref-1');
      expect(back.line).toMatch(/, not locked, /);
      expect(back.width).toBe(w0);

      // save, delete the picture, open the design again → the frame is drawn and the status bar says so, once
      const path = join(project, 'Refs.SoH');
      await app!.evaluate(({ dialog }, p) => {
        dialog.showSaveDialog = (async () => ({ canceled: false, filePath: p })) as unknown as typeof dialog.showSaveDialog;
        dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [p] })) as unknown as typeof dialog.showOpenDialog;
      }, path);
      await win.keyboard.press('Control+S');
      await expect.poll(() => existsSync(path) && textInside(path) !== null, { timeout: 10_000 }).toBe(true);
      rmSync(stored);
      const missing = TEXT.reference.missing('references/side.png');
      await win.evaluate((text) => {
        const g = globalThis as { saidMissing?: number };
        g.saidMissing = 0;
        const el = document.getElementById('status-message')!;
        new MutationObserver(() => {
          if (el.textContent === text) g.saidMissing!++;
        }).observe(el, { childList: true, subtree: true, characterData: true });
      }, missing);
      const pageSaid: string[] = [];
      win.on('pageerror', (e) => pageSaid.push(String(e.stack ?? e)));
      win.on('console', (m) => pageSaid.push(m.text()));
      await win.keyboard.press('Control+O');
      await expect.poll(() => viewData(win, 'referencesMissing'), { timeout: 10_000 }).toBe('references/side.png').catch(async (e: unknown) => {
        const seen = await win.evaluate(() => ({ said: document.getElementById('status-message')?.innerText, state: document.body.dataset.state, view: { ...document.getElementById('view')!.dataset } }));
        throw new Error(`${(e as Error).message}\n${JSON.stringify(seen)}\n${pageSaid.join('\n')}\nfolder: ${readdirSync(join(project, 'references')).join(', ')}`);
      });
      expect(await viewData(win, 'references')).toBe('1');
      await expect.poll(() => win.evaluate(() => (globalThis as { saidMissing?: number }).saidMissing), { timeout: 10_000 }).toBe(1);
      await win.mouse.move(cx, cy); // the view redraws; nothing is said again
      await new Promise((r) => setTimeout(r, 500));
      expect(await win.evaluate(() => (globalThis as { saidMissing?: number }).saidMissing)).toBe(1);

      // Add picture… with a 12000 × 400 PNG (one colour, so the file is small) → kept at 4096 × 137, and the panel says so
      const widePath = join(claudeDir, 'wide.png');
      writeFileSync(widePath, flatPng(12000, 400));
      await app!.evaluate(({ dialog }, p) => {
        dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [p] })) as unknown as typeof dialog.showOpenDialog;
      }, widePath);
      await refs.locator('button[data-action="add-picture"]').click();
      await expect.poll(() => refs.getAttribute('data-count'), { timeout: 20_000 }).toBe('2');
      expect(api.pngSize(new Uint8Array(readFileSync(join(project, 'references', 'wide.png'))))).toEqual([4096, 137]);
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 10_000 }).toBe(TEXT.reference.downscaled('wide.png', [12000, 400], [4096, 137]));
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM), () => rmSync(project, RM));
    }
  });

  it('pictures from links: one approval lists the sites and sizes, a WebP and a PNG come in as one step, Claude asks the same way', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-links-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-links-project-'));
    // A 1 × 1 lossless WebP, and a small PNG: the page decodes the WebP as it does a picked file.
    const webp = [...Buffer.from('UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA==', 'base64')];
    const png = [...flatPng(8, 4)];
    try {
      const { win, call } = await launchWithClaude(null, claudeDir, project);
      // net.request stubbed: no test reaches a real server. Each request is logged as 'METHOD url'.
      await app!.evaluate(({ net }, files) => {
        const g = globalThis as { linkLog?: string[] };
        g.linkLog = [];
        (net as unknown as { request: unknown }).request = (o: { url: string; method: string; redirect: string }) => {
          const listeners: Record<string, ((...a: unknown[]) => void)[]> = {};
          const req = {
            on(ev: string, fn: (...a: unknown[]) => void) {
              (listeners[ev] ??= []).push(fn);
              return req;
            },
            abort() {},
            end() {
              g.linkLog!.push(`${o.method} ${o.url} ${o.redirect}`);
              const body = files[o.url];
              // huge.png says it is 70 MB, over the 64 MB a picture: refused on its size alone.
              const huge = o.url.endsWith('/huge.png');
              setTimeout(() => {
                const bytes = Uint8Array.from(body ?? []);
                const res = {
                  statusCode: body || huge ? 200 : 404,
                  headers: { 'content-length': String(huge ? 70 * 1024 * 1024 : bytes.length) },
                  on: () => res,
                  async *[Symbol.asyncIterator]() {
                    if (o.method === 'GET') yield bytes;
                  },
                };
                for (const fn of listeners['response'] ?? []) fn(res);
              }, 0);
            },
          };
          return req;
        };
        // Every name has one public address: Claude's links are checked by lookup, and pics.test has none of its own.
        (net as unknown as { resolveHost: unknown }).resolveHost = async () => ({ endpoints: [{ address: '93.184.216.34', family: 'ipv4' }] });
      }, { 'https://pics.test/hull.webp': webp, 'https://pics.test/top.png': png } as Record<string, number[]>);
      await win.locator('#tabs button[data-id="model"]').click();
      const refs = win.locator('#references');
      const approval = win.locator('dialog.link-approval');

      // References › Add from link…, two links and an http one → the list shows the two https links with their sizes
      await refs.locator('button[data-action="add-from-link"]').click();
      await refs.locator('textarea[data-field="links"]').fill('https://pics.test/hull.webp\nhttp://pics.test/old.png\nhttps://pics.test/top.png');
      await refs.locator('button[data-action="get-links"]').click();
      await expect.poll(() => approval.isVisible(), { timeout: 10_000 }).toBe(true);
      expect(await approval.locator('.site').allInnerTexts()).toEqual(['pics.test', 'pics.test']);
      expect(await approval.locator('.size').allInnerTexts()).toEqual([TEXT.reference.size(webp.length), TEXT.reference.size(png.length)]);
      // nothing downloaded yet: only the sizes were asked, and the http link not even that
      expect(await app!.evaluate(() => (globalThis as { linkLog?: string[] }).linkLog)).toEqual([
        'HEAD https://pics.test/hull.webp manual', 'HEAD https://pics.test/top.png manual']);
      // the user's own list doesn't say Claude asked
      expect(await approval.locator('.asked-by').count()).toBe(0);
      // Claude asks while the user's list is open: its list waits, so the two never stack
      const declined = call('add_reference_from_url', { urls: ['https://pics.test/top.png'] });
      await new Promise((r) => setTimeout(r, 1000));
      expect(await approval.count()).toBe(1);
      expect(await approval.locator('.asked-by').count()).toBe(0);
      await approval.locator('button[data-action="approve-links"]').click();
      await expect.poll(() => refs.getAttribute('data-count'), { timeout: 20_000 }).toBe('2');
      for (const f of ['hull.png', 'top.png']) expect(api.pngSize(new Uint8Array(readFileSync(join(project, 'references', f))))).toBeTruthy();
      expect(api.pngSize(new Uint8Array(readFileSync(join(project, 'references', 'hull.png'))))).toEqual([1, 1]);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Add references'));
      expect(await win.locator('#status-message').innerText()).toContain(TEXT.reference.notHttps('http://pics.test/old.png'));

      // then Claude's list shows, saying Claude asked; keys don't reach the design behind it (Ctrl+Z undoes nothing),
      // and Esc is a no, which downloads nothing
      await expect.poll(() => approval.locator('.asked-by').count(), { timeout: 10_000 }).toBe(1);
      expect(await approval.locator('.asked-by').innerText()).toBe(TEXT.reference.claudeAsked);
      await win.keyboard.press('Control+Z');
      await new Promise((r) => setTimeout(r, 500));
      expect(await refs.getAttribute('data-count')).toBe('2');
      await win.keyboard.press('Escape');
      expect(await declined).toContain(TEXT.reference.notApproved('https://pics.test/top.png'));
      await expect.poll(() => approval.count(), { timeout: 10_000 }).toBe(0);
      expect(await refs.getAttribute('data-count')).toBe('2');

      // a link of Claude's refused after its size was asked: the user still sees it and why, with one OK; Claude is
      // told only that it was refused before download; a local-network link is blocked before any request, and shown
      const linksBefore = (await app!.evaluate(() => (globalThis as { linkLog?: string[] }).linkLog))!.length;
      const refused = call('add_reference_from_url', { urls: ['https://pics.test/huge.png', 'https://127.0.0.1/x.png'] });
      await expect.poll(() => approval.isVisible(), { timeout: 10_000 }).toBe(true);
      expect(await approval.locator('h2').innerText()).toBe(TEXT.reference.refusedTitle);
      expect(await approval.locator('.refused').allInnerTexts()).toEqual([
        TEXT.reference.linkTooBig('https://pics.test/huge.png'), TEXT.reference.localBlocked('https://127.0.0.1/x.png')]);
      expect(await approval.locator('.refused.blocked').count()).toBe(1);
      await approval.locator('button[data-action="ok-refused-links"]').click();
      const refusedText = await refused;
      expect(refusedText).toContain(TEXT.reference.refusedBeforeDownload('https://pics.test/huge.png'));
      expect(refusedText).toContain(TEXT.reference.localAddress('https://127.0.0.1/x.png'));
      expect(refusedText).not.toContain('64 MB');
      expect((await app!.evaluate(() => (globalThis as { linkLog?: string[] }).linkLog))!.slice(linksBefore)).toEqual(['HEAD https://pics.test/huge.png manual']);
      // a yes adds it on the top view, as one more step; the same bytes reuse the file already there
      const added = call('add_reference_from_url', { urls: ['https://pics.test/top.png'], view: 'top' });
      await expect.poll(() => approval.isVisible(), { timeout: 10_000 }).toBe(true);
      await approval.locator('button[data-action="approve-links"]').click();
      expect(await added).toContain(TEXT.reference.added('https://pics.test/top.png', join(project, 'references', 'top.png')));
      await expect.poll(() => refs.getAttribute('data-count'), { timeout: 10_000 }).toBe('3');
      expect(await call('list_references')).toContain(`ref-3: ${join(project, 'references', 'top.png')}, top side`);

      // Ctrl+Z twice: Claude's picture, then the whole batch
      await win.keyboard.press('Control+Z');
      await expect.poll(() => refs.getAttribute('data-count'), { timeout: 10_000 }).toBe('2');
      await win.keyboard.press('Control+Z');
      await expect.poll(() => refs.getAttribute('data-count'), { timeout: 10_000 }).toBe('0');
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM), () => rmSync(project, RM));
    }
  });

  it('tabs: Claude follows the active tab', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-claude-tabs-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-claude-tabs-project-'));
    const [A, B, C] = ['A', 'B', 'C'].map((n) => join(project, `${n}.SoH`)) as [string, string, string];
    for (const f of [A, B, C]) writeFileSync(f, sample);
    try {
      const { win: first, call } = await launchWithClaude(A, claudeDir, project);
      // net.request stubbed (each link answers its size, no test reaches a server), and every name has one public address.
      await app!.evaluate(({ net }) => {
        (net as unknown as { request: unknown }).request = () => {
          const listeners: Record<string, ((...a: unknown[]) => void)[]> = {};
          const req = {
            on(ev: string, fn: (...a: unknown[]) => void) {
              (listeners[ev] ??= []).push(fn);
              return req;
            },
            abort() {},
            end() {
              setTimeout(() => {
                const res = { statusCode: 200, headers: { 'content-length': '100' }, on: () => res, async *[Symbol.asyncIterator]() {} };
                for (const fn of listeners['response'] ?? []) fn(res);
              }, 0);
            },
          };
          return req;
        };
        (net as unknown as { resolveHost: unknown }).resolveHost = async () => ({ endpoints: [{ address: '93.184.216.34', family: 'ipv4' }] });
      });
      const winIds = (): Promise<number[]> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().map((w) => w.id).sort((x, y) => x - y));
      /** Window `win`'s strip: each tab's name, `*` on the shown one, `!` on one with Claude's waiting dot. */
      const strip = (win: number): Promise<string[]> =>
        app!.evaluate(({ BrowserWindow }, w) =>
          BrowserWindow.fromId(w)!.webContents.executeJavaScript(
            `[...document.querySelectorAll('#strip .tab')].map((t) => t.querySelector('.name').textContent + (t.classList.contains('on') ? '*' : '') + (t.querySelector('.wait') ? '!' : ''))`,
          ), win) as Promise<string[]>;
      const clickTab = (win: number, n: number): Promise<void> =>
        app!.evaluate(({ BrowserWindow }, [w, i]) =>
          void BrowserWindow.fromId(w!)!.webContents.executeJavaScript(`document.querySelectorAll('#strip .tab')[${i}].click()`), [win, n]);
      const designOf = async (): Promise<string> => (await call('list_parts')).split('\n')[0]!;
      const [win1] = await winIds();
      expect(await designOf()).toBe('Design: A');

      // Ctrl+N: a second tab, shown, and Claude's next call answers for it; Ctrl+Tab back, and the next for A.
      await first.locator('#view canvas').click();
      expect(await pressIn(app!, 'N', ['control'])).toBe('index.html');
      await expect.poll(() => strip(win1!), { timeout: 10_000 }).toEqual(['A', `${TEXT.document.untitled}*`]);
      const untitled = await designPage(app!, 1);
      await expect.poll(() => untitled.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      expect(await designOf()).toBe(`Design: ${TEXT.document.untitled}`);
      expect(await pressIn(app!, 'Tab', ['control'])).toBe('index.html');
      await expect.poll(() => strip(win1!), { timeout: 10_000 }).toEqual(['A*', TEXT.document.untitled]);
      expect(await designOf()).toBe('Design: A');

      // open_design from A's tab: B opens in one new tab, the answer is about
      // B, and the next call goes there.
      const opened = await call('open_design', { path: B });
      expect(opened.startsWith('Design: B\n')).toBe(true);
      expect(opened).toContain('Opened ');
      expect(opened).not.toContain(TEXT.claude.keptDesign);
      await expect.poll(() => strip(win1!), { timeout: 10_000 }).toEqual(['A', TEXT.document.untitled, 'B*']);
      expect(await app!.evaluate(() => designPages().length)).toBe(3);
      expect(await designOf()).toBe('Design: B');
      // open_design of A's file switches back to its tab.
      const back = await call('open_design', { path: A });
      expect(back.startsWith('Design: A\n')).toBe(true);
      expect(back).toContain(TEXT.claude.switchedTo(A));
      await expect.poll(() => strip(win1!), { timeout: 10_000 }).toEqual(['A*', TEXT.document.untitled, 'B']);
      expect(await app!.evaluate(() => designPages().length)).toBe(3);

      // Claude's link approval in A's tab, left open as the user switches away: A's tab shows the waiting dot, and
      // isn't switched to.
      const approvalIn = (p: Page) => p.locator('dialog.link-approval');
      // A failure before its answer leaves no unhandled rejection: the answer, or the refusal's words.
      const asked = call('add_reference_from_url', { urls: ['https://pics.test/top.png'] }).catch((e: unknown) => String(e));
      await expect.poll(() => approvalIn(first).isVisible(), { timeout: 10_000 }).toBe(true);
      await clickTab(win1!, 1);
      await expect.poll(() => strip(win1!), { timeout: 10_000 }).toEqual(['A!', `${TEXT.document.untitled}*`, 'B']);
      // The user's own Add from link approval, left the same way, lights nothing.
      await untitled.locator('#tabs button[data-id="model"]').click();
      const refs = untitled.locator('#references');
      await refs.locator('button[data-action="add-from-link"]').click();
      await refs.locator('textarea[data-field="links"]').fill('https://pics.test/side.png');
      await refs.locator('button[data-action="get-links"]').click();
      await expect.poll(() => approvalIn(untitled).isVisible(), { timeout: 10_000 }).toBe(true);
      await clickTab(win1!, 2);
      await expect.poll(() => strip(win1!), { timeout: 10_000 }).toEqual(['A!', TEXT.document.untitled, 'B*']);
      // Back in A, Esc answers Claude's approval: the dot goes, and Claude hears no.
      await clickTab(win1!, 0);
      await expect.poll(() => strip(win1!), { timeout: 10_000 }).toEqual(['A*!', TEXT.document.untitled, 'B']);
      await first.keyboard.press('Escape');
      expect(await asked).toContain(TEXT.reference.notApproved('https://pics.test/top.png'));
      await expect.poll(() => strip(win1!), { timeout: 10_000 }).toEqual(['A*', TEXT.document.untitled, 'B']);

      // A second window (Ctrl+click in the project list) with C: once it is the one used last, Claude's calls go there.
      // open_design of A from it switches to A's tab in window 1, which becomes the one used last.
      await first.locator(`#project-list li[data-path$="C.SoH"]`).click({ modifiers: ['Control'] });
      await expect.poll(async () => (await winIds()).length, { timeout: 10_000 }).toBe(2);
      const win2 = (await winIds()).find((w) => w !== win1)!;
      await expect.poll(() => strip(win2), { timeout: 10_000 }).toEqual(['C*']);
      const fourth = await designPage(app!, 3);
      await expect.poll(() => fourth.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      // Window 2 is the one used last: its shell took the focus as it showed (or a click in its page gives it).
      await fourth.locator('#view canvas').click();
      await expect.poll(designOf, { timeout: 10_000 }).toBe('Design: C');
      const switched = await call('open_design', { path: A });
      expect(switched.startsWith('Design: A\n')).toBe(true);
      expect(switched).toContain(TEXT.claude.switchedTo(A));
      expect(await designOf()).toBe('Design: A');
      expect(await strip(win2)).toEqual(['C*']);
      expect(await strip(win1!)).toEqual(['A*', TEXT.document.untitled, 'B']);
      expect(await app!.evaluate(() => designPages().length)).toBe(4);
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM), () => rmSync(project, RM));
    }
  });

  it('tabs: Claude in an empty window', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-claude-empty-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-claude-empty-project-'));
    const [A, B] = ['A', 'B'].map((n) => join(project, `${n}.SoH`)) as [string, string];
    for (const f of [A, B]) writeFileSync(f, sample);
    try {
      const { win: first, call } = await launchWithClaude(A, claudeDir, project);
      const winIds = (): Promise<number[]> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().map((w) => w.id).sort((x, y) => x - y));
      /** Window `win`'s strip: each tab's name, `*` on the shown one. */
      const strip = (win: number): Promise<string[]> =>
        app!.evaluate(({ BrowserWindow }, w) =>
          BrowserWindow.fromId(w)!.webContents.executeJavaScript(
            `[...document.querySelectorAll('#strip .tab')].map((t) => t.querySelector('.name').textContent + (t.classList.contains('on') ? '*' : ''))`,
          ), win) as Promise<string[]>;
      /** A call's answer, refused or not. */
      const said = async (name: string, args: Record<string, unknown> = {}): Promise<string> => textOf(await client!.callTool({ name, arguments: args }, undefined, { timeout: 30_000 }));
      const [win1] = await winIds();

      // A second window with B (Open in New Window from A's page), which becomes the one used last.
      await first.evaluate((p) => window.drydock.openInNewWindow(p), B);
      await expect.poll(async () => (await winIds()).length, { timeout: 10_000 }).toBe(2);
      const win2 = (await winIds()).find((w) => w !== win1)!;
      await expect.poll(() => strip(win2), { timeout: 10_000 }).toEqual(['B*']);
      const second = await designPage(app!, 1);
      await expect.poll(() => second.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await second.locator('#view canvas').click();
      await expect.poll(async () => (await call('list_parts')).split('\n')[0], { timeout: 10_000 }).toBe('Design: B');

      // Back in window 1 (brought forward, as the user's click on it would), its only tab closed: it is the window used
      // last, and empty.
      await app!.evaluate(({ BrowserWindow }, w) => BrowserWindow.fromId(w)!.focus(), win1!);
      await first.locator('#view canvas').click();
      await expect.poll(async () => (await call('list_parts')).split('\n')[0], { timeout: 10_000 }).toBe('Design: A');
      expect(await pressIn(app!, 'W', ['control'])).toBe('index.html');
      await expect.poll(() => strip(win1!), { timeout: 10_000 }).toEqual([]);
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(1);

      // Claude's calls don't reach window 2's tab: no design is open where the user is.
      expect(await said('get_design_summary')).toBe(TEXT.claude.noDesign);
      expect(await said('save_design')).toBe(TEXT.claude.noDesign);
      // new_design starts a design in window 1, and the calls after it work there.
      const made = await call('new_design', { name: 'Skiff' });
      expect(made.startsWith('Design: Skiff\n')).toBe(true);
      await expect.poll(() => strip(win1!), { timeout: 10_000 }).toEqual(['Skiff*']);
      expect((await call('get_design_summary')).split('\n')[0]).toBe('Design: Skiff');
      expect(await strip(win2)).toEqual(['B*']);
      expect(await pageIds(app!)).toHaveLength(2);

      // Window 2 used last again; window 1's tab closed from its strip while window 1 stays in the background (a
      // click its page gets without the window coming forward). Window 1 going empty doesn't make it the window used
      // last: Claude's calls stay with B.
      await app!.evaluate(({ BrowserWindow }, w) => BrowserWindow.fromId(w)!.focus(), win2);
      await second.locator('#view canvas').click();
      await expect.poll(async () => (await call('list_parts')).split('\n')[0], { timeout: 10_000 }).toBe('Design: B');
      await app!.evaluate(({ BrowserWindow }, w) => void BrowserWindow.fromId(w)!.webContents.executeJavaScript(`document.querySelector('#strip .tab .close').click()`), win1!);
      await expect.poll(() => strip(win1!), { timeout: 10_000 }).toEqual([]);
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(1);
      // Past the empty pane's own focus handling (a focus event, if one came, would have arrived by now).
      await new Promise((r) => setTimeout(r, 500));
      expect((await call('list_parts')).split('\n')[0]).toBe('Design: B');
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM), () => rmSync(project, RM));
    }
  });

  it('a picture placed with the handles and the item panel, and the measure tool on a loft', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-place-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-place-project-'));
    const path = join(project, 'Placed.SoH');
    const bytes = api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Placed'), api.addSectionLoft(TUBE)).design);
    writeFileSync(path, bytes);
    // One left plane, not locked, above the tube (z 6 to 12), so no part stands in front of it from the left.
    const plane = { id: 'ref-1', file: 'references/side.png', view: 'left', origin: [0, 10, 9], u: [0, -1, 0], v: [0, 0, 1], widthFt: 24, heightFt: 6, opacity: 0.5, locked: false, shown: true } as const;
    writeFileSync(api.companionPathOf(path), api.writeCompanion({ ...api.EMPTY_COMPANION, references: [plane] }));
    const { mkdirSync } = await import('node:fs');
    mkdirSync(join(project, 'references'));
    writeFileSync(join(project, 'references', 'side.png'), noisePng(64));
    const faces = api.facesOf(api.loadDesign(bytes), 1) as api.Face[];
    const t = api.meshTopology(faces);
    // corners on the port side (x about -4.9) of the open ends
    const corner = (y: number, up: boolean): api.Vec3 => t.points.find((p) => p[1] === y && p[0] < -4.8 && (up ? p[2] > 0 : p[2] < 0))! as api.Vec3;
    try {
      const { win, call } = await launchWithClaude(path, claudeDir, project);
      const item = win.locator('#item');
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => viewData(win, 'references'), { timeout: 10_000 }).toBe('1');
      await win.keyboard.press('Home');
      await win.keyboard.press('Control+Numpad3');
      const at = await rightViewProjector(win, faces, 'left');

      // click the plane where no part is in front → the item panel shows its rows, and no heading row
      await win.mouse.click(...at(plane.origin));
      await expect.poll(() => viewData(win, 'referenceSelected'), { timeout: 10_000 }).toBe('ref-1');
      expect(await item.getAttribute('data-target')).toBe('plane');
      for (const g of ['location', 'moveBy', 'turn', 'width']) expect(await item.locator(`[data-group="${g}"]`).isVisible(), g).toBe(true);
      expect(await item.locator('[data-group="heading"]').isVisible()).toBe(false);

      // drag the move handle's y arrow → one undo step, Change reference
      await expect.poll(() => viewData(win, 'handles'), { timeout: 10_000 }).not.toBeUndefined();
      const box = (await win.locator('#view canvas').boundingBox())!;
      const l = JSON.parse((await viewData(win, 'handles'))!) as { pivot: [number, number]; ends: [number, number][] };
      const [px, py] = l.pivot;
      const [ex, ey] = l.ends[1]!;
      const len = Math.hypot(ex - px, ey - py);
      const way = [(ex - px) / len, (ey - py) / len];
      const from: [number, number] = [box.x + px + way[0]! * len * 0.7, box.y + py + way[1]! * len * 0.7];
      await win.mouse.move(...from);
      await win.mouse.down();
      await win.mouse.move(from[0] + way[0]! * 40, from[1] + way[1]! * 40, { steps: 8 });
      await win.mouse.up();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Change reference'));

      // Claude: list_references → the hand-edit note says the pictures changed, and gives the new centre
      const listed = await call('list_references');
      expect(listed.replace(/^Design: Placed\n/, '')).toMatch(/^Since your last call the user changed the design by hand: [^\n]*the reference pictures changed/);
      const moved = planeFacts(listed, 'ref-1');
      expect(moved.centre[1]).toBeGreaterThan(10);
      expect(moved.centre[2]).toBe(9);

      // type 2 in Location z, Apply → z is 2 m; Turn 30, Apply → a chosen plane
      await item.locator('[data-field="location-z"]').fill('2');
      await item.locator('button[data-apply="all"]').click();
      await expect.poll(async () => planeFacts(await call('list_references'), 'ref-1').centre[2], { timeout: 10_000 }).toBe(Number((2 * FEET_PER_METER).toFixed(2)));
      await item.locator('[data-field="turn"]').fill('30');
      await item.locator('button[data-apply="all"]').click();
      await expect.poll(async () => planeFacts(await call('list_references'), 'ref-1').line, { timeout: 10_000 }).toContain(`ref-1: ${join(project, 'references', 'side.png')}, chosen plane, `);

      // lock it → no handles, its rows disabled
      await win.locator('#references [data-ref="ref-1"] button[data-action="locked"]').click();
      await expect.poll(() => viewData(win, 'handles'), { timeout: 10_000 }).toBeUndefined();
      expect(await item.locator('[data-field="location-x"]').isDisabled()).toBe(true);
      expect(await item.locator('button[data-apply="all"]').isDisabled()).toBe(true);

      // pick the loft → the part rows again
      await win.mouse.click(...at([-5, 10, 0]));
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      expect(await item.getAttribute('data-target')).toBe('parts');
      expect(await item.locator('[data-group="width"]').isVisible()).toBe(false);
      expect(await viewData(win, 'referenceSelected')).toBe('');

      // Measure; Ctrl+click two corners of the loft → the readout is what Claude's measure gives, in metres
      const steps = await undoLabelOf(app!);
      await win.locator('#tools button[data-tool="measure"]').click();
      const measured = async (): Promise<{ points: number[][]; distance: string | null; angle: string | null } | null> => {
        const raw = await viewData(win, 'measure');
        return raw ? JSON.parse(raw) : null;
      };
      // A few pixels off the corner away from the tube's middle, so the press is on empty space just outside the
      // silhouette and Ctrl snaps it to the corner, as Blender's and SketchUp's snaps do.
      const ctrlClick = async (p: api.Vec3): Promise<void> => {
        const [x, y] = at(p);
        const [mx, my] = at([p[0], 10, p[2]]);
        const d = Math.hypot(mx - x, my - y);
        await win.keyboard.down('Control');
        await win.mouse.click(x - (4 * (mx - x)) / d, y - (4 * (my - y)) / d);
        await win.keyboard.up('Control');
      };
      const a = corner(0, true);
      const b = corner(20, true);
      await ctrlClick(a);
      await expect.poll(async () => (await measured())?.points.length, { timeout: 10_000 }).toBe(1);
      await ctrlClick(b);
      await expect.poll(async () => (await measured())?.points.length, { timeout: 10_000 }).toBe(2);
      const m = (await measured())!;
      m.points[0]!.forEach((v, k) => expect(v).toBeCloseTo(a[k]!, 4));
      m.points[1]!.forEach((v, k) => expect(v).toBeCloseTo(b[k]!, 4));
      const said = await call('measure', { from: m.points[0], to: m.points[1] });
      const ft = Number(/Distance ([\d.]+) ft/.exec(said)![1]);
      expect(m.distance).toMatch(new RegExp(`^${(ft / FEET_PER_METER).toFixed(2)} m \\(x `));
      expect(await win.locator('#view .measure-labels [data-label="distance"]').isVisible()).toBe(true);

      // a third point → the angle at the second
      await ctrlClick(corner(20, false));
      await expect.poll(async () => (await measured())?.angle ?? null, { timeout: 10_000 }).toMatch(/°$/);
      expect(await win.locator('#view .measure-labels [data-label="angle"]').isVisible()).toBe(true);

      // Esc → the line is gone and no undo step was made
      await win.keyboard.press('Escape');
      await expect.poll(measured, { timeout: 10_000 }).toBeNull();
      expect(await win.locator('#view .measure-labels [data-label="distance"]').isVisible()).toBe(false);

      // a drag on empty space below the tube → measured from the press to the release, on the plane through the
      // target (x = 0, the tube's middle), drawn live before the release
      await win.mouse.move(...at([0, 4, -9]));
      await win.mouse.down();
      await win.mouse.move(...at([0, 10, -9]), { steps: 4 });
      await expect.poll(async () => (await measured())?.points.length, { timeout: 10_000 }).toBe(2);
      expect(await win.locator('#view .measure-labels [data-label="distance"]').isVisible()).toBe(true);
      await win.mouse.move(...at([0, 16, -9]), { steps: 4 });
      await win.mouse.up();
      const dragged = (await measured())!;
      dragged.points.forEach((p, i) => {
        expect(p[0]).toBeCloseTo(0, 1);
        expect(p[1]).toBeCloseTo(i === 0 ? 4 : 16, 1);
        expect(p[2]).toBeCloseTo(-9, 1);
      });
      // from the top, a Ctrl drag on the ground away from the tube snaps both ends to the 1 m grid's crossings
      await win.keyboard.press('Escape');
      await win.keyboard.press('Numpad7');
      const top = await rightViewProjector(win, faces, 'top');
      // (at x = -4 m: in a small window the tool shelf, over the view's left edge, covers -5 m)
      const M = FEET_PER_METER;
      const ends = [top([-4 * M + 0.1, 1 * M - 0.1, 0]), top([-4 * M - 0.1, 4 * M + 0.1, 0])] as const;
      for (const p of ends) expect(await win.evaluate(([x, y]) => document.elementFromPoint(x!, y!)?.tagName, p), 'the drag is on the view, not the shelf').toBe('CANVAS');
      await win.keyboard.down('Control');
      await win.mouse.move(...ends[0]);
      await win.mouse.down();
      await win.mouse.move(...ends[1], { steps: 4 });
      await win.mouse.up();
      await win.keyboard.up('Control');
      const snapped = (await measured())!;
      expect(snapped.points).toEqual([[-4 * M, 1 * M, 0], [-4 * M, 4 * M, 0]]);
      expect(snapped.distance).toMatch(/^3\.00 m /);
      await win.keyboard.press('Escape');
      expect(await undoLabelOf(app!)).toBe(steps);
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM), () => rmSync(project, RM));
    }
  });

  it('a portrait photo over 4096 px, turned by its EXIF orientation, is kept portrait at 4096 px', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-exif-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-exif-project-'));
    try {
      const { win } = await launchWithClaude(null, claudeDir, project);
      // A 5000 × 2500 JPEG, red on its left half and blue on its right, made by the page's own encoder; then an EXIF
      // block saying "turn 90° clockwise to show" (orientation 6) goes in after its JFIF header. Shown, it is 2500 × 5000,
      // red on top. Nothing of it is checked in.
      const raw = Uint8Array.from(
        await win.evaluate(async () => {
          const c = new OffscreenCanvas(5000, 2500);
          const g = c.getContext('2d')!;
          g.fillStyle = 'rgb(220, 40, 40)';
          g.fillRect(0, 0, 2500, 2500);
          g.fillStyle = 'rgb(40, 40, 220)';
          g.fillRect(2500, 0, 2500, 2500);
          return Array.from(new Uint8Array(await (await c.convertToBlob({ type: 'image/jpeg', quality: 0.9 })).arrayBuffer()));
        }),
      );
      const exif = Uint8Array.from([
        0xff, 0xe1, 0x00, 0x22, // APP1, 34 bytes with the length
        0x45, 0x78, 0x69, 0x66, 0x00, 0x00, // "Exif\0\0"
        0x4d, 0x4d, 0x00, 0x2a, 0x00, 0x00, 0x00, 0x08, // big-endian TIFF, IFD0 at 8
        0x00, 0x01, // one entry
        0x01, 0x12, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x06, 0x00, 0x00, // Orientation, SHORT, 1, value 6
        0x00, 0x00, 0x00, 0x00, // no next IFD
      ]);
      // After SOI and, when there is one, the JFIF APP0 block.
      const at = raw[2] === 0xff && raw[3] === 0xe0 ? 4 + ((raw[4]! << 8) | raw[5]!) : 2;
      const jpg = new Uint8Array(raw.length + exif.length);
      jpg.set(raw.subarray(0, at), 0);
      jpg.set(exif, at);
      jpg.set(raw.subarray(at), at + exif.length);
      const jpgPath = join(claudeDir, 'portrait.jpg');
      writeFileSync(jpgPath, jpg);
      await app!.evaluate(({ dialog }, p) => {
        dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [p] })) as unknown as typeof dialog.showOpenDialog;
      }, jpgPath);
      await win.locator('#tabs button[data-id="model"]').click();
      const refs = win.locator('#references');

      // Add picture… → kept as references/portrait.png, 2048 × 4096, red on top; the panel says it was brought down
      await refs.locator('button[data-action="add-picture"]').click();
      await expect.poll(() => refs.getAttribute('data-count'), { timeout: 30_000 }).toBe('1');
      const stored = join(project, 'references', 'portrait.png');
      expect(existsSync(stored)).toBe(true);
      const png = new Uint8Array(readFileSync(stored));
      expect(api.pngSize(png)).toEqual([2048, 4096]);
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 10_000 }).toBe(TEXT.reference.downscaled('portrait.png', [2500, 5000], [2048, 4096]));
      const colours = await win.evaluate(async (bytes) => {
        const bitmap = await createImageBitmap(new Blob([Uint8Array.from(bytes)], { type: 'image/png' }));
        const c = new OffscreenCanvas(bitmap.width, bitmap.height);
        const g = c.getContext('2d')!;
        g.drawImage(bitmap, 0, 0);
        const px = (x: number, y: number): number[] => Array.from(g.getImageData(x, y, 1, 1).data.subarray(0, 3));
        return { top: px(1024, 1000), bottom: px(1024, 3000) };
      }, Array.from(png));
      expect(colours.top[0]!).toBeGreaterThan(150);
      expect(colours.top[2]!).toBeLessThan(100);
      expect(colours.bottom[2]!).toBeGreaterThan(150);
      expect(colours.bottom[0]!).toBeLessThan(100);
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM), () => rmSync(project, RM));
    }
  });

  it('a form by hand over a side picture: begun with Loft, three sections, shaped in edit mode, fitted by Claude, undone and saved', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-loft-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-loft-project-'));
    const path = join(project, 'Loft.SoH');
    try {
      const { win, call } = await launchWithClaude(null, claudeDir, project);
      // A side drawing: a dark hull shape on white, 800 × 200, made by the page's own encoder, outside the project folder.
      const drawing = await win.evaluate(async () => {
        const c = new OffscreenCanvas(800, 200);
        const g = c.getContext('2d')!;
        g.fillStyle = 'rgb(255, 255, 255)';
        g.fillRect(0, 0, 800, 200);
        g.fillStyle = 'rgb(20, 20, 20)';
        g.beginPath();
        g.ellipse(400, 100, 360, 60, 0, 0, 2 * Math.PI);
        g.fill();
        return Array.from(new Uint8Array(await (await c.convertToBlob({ type: 'image/png' })).arrayBuffer()));
      });
      const drawingPath = join(claudeDir, 'side.png');
      writeFileSync(drawingPath, Uint8Array.from(drawing));
      await app!.evaluate(({ dialog }, files) => {
        const g = globalThis as { asked?: string[] };
        g.asked = [];
        dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [files.drawing] })) as unknown as typeof dialog.showOpenDialog;
        dialog.showSaveDialog = (async () => ({ canceled: false, filePath: files.save })) as unknown as typeof dialog.showSaveDialog;
        // A question (the symmetry switch's, if the halves differ) is kept and answered "Turn on anyway".
        (globalThis as Answering).answerQuestion = (opts: { message?: string; buttons?: string[] }) => {
          g.asked!.push(opts.message ?? '');
          return Math.max(0, (opts.buttons ?? []).indexOf(files.anyway));
        };
      }, { drawing: drawingPath, save: path, anyway: TEXT.symmetry.turnOnAnyway });
      await giveViewItsOldHeight(app!, win);
      await win.locator('#tabs button[data-id="model"]').click();
      const refs = win.locator('#references');
      const pane = win.locator('.form-pane');
      const card = win.locator('.form-card');
      const status = (): Promise<string> => win.locator('#status-message').innerText();
      const box = await win.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');
      const [cx, cy] = [box.x + box.width / 2, box.y + box.height / 2];

      // References › Add picture… › Left (the default) → a plane on the left view
      expect(await refs.locator('select[data-group="add-view"]').inputValue()).toBe('left');
      await refs.locator('button[data-action="add-picture"]').click();
      await expect.poll(() => refs.getAttribute('data-count'), { timeout: 10_000 }).toBe('1');
      const w0 = planeFacts(await call('list_references'), 'ref-1').width;

      // set its scale: from the left, two clicks 100 px apart on it, 12 m, Enter → its width changes
      await win.keyboard.press('Control+Numpad3');
      await refs.locator('[data-ref="ref-1"] button[data-action="set-scale"]').click();
      await expect.poll(() => viewData(win, 'scalePick'), { timeout: 10_000 }).toBe('0');
      await win.mouse.click(cx - 50, cy);
      await expect.poll(() => viewData(win, 'scalePick'), { timeout: 10_000 }).toBe('1');
      await win.mouse.click(cx + 50, cy);
      await expect.poll(() => win.evaluate(() => (document.activeElement as HTMLElement | null)?.dataset.field), { timeout: 10_000 }).toBe('scale-length');
      await win.keyboard.type('12 m');
      await win.keyboard.press('Enter');
      await expect.poll(async () => planeFacts(await call('list_references'), 'ref-1').width, { timeout: 10_000 }).not.toBe(w0);
      // The first save names the ship after its file, a step of its own.
      await win.keyboard.press('Control+S');
      await expect.poll(() => existsSync(path), { timeout: 10_000 }).toBe(true);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.shipPage.label.nameFromFile));
      const before0 = await undoLabelOf(app!);

      // The project's list folded away: open, it lies over the left end of the view.
      await win.locator(`button[title="${TEXT.frame.foldLeft}"]`).click();

      // Loft on the shelf → a block of two sections is there as one step, picked, with its pane beside the view and the view's clicks for its sections
      const t = TEXT.model.form;
      const begun = TEXT.menu.undoThis(t.label.add);
      const sections = (): Promise<number> => card.locator('.form-rows .form-row').count();
      const number = async (row: number, field: string): Promise<number> => Number(await card.locator('.form-rows .form-row').nth(row).locator(`input[data-field="${field}"]`).inputValue());
      const type = async (row: number, field: string, text: string): Promise<void> => {
        const input = card.locator('.form-rows .form-row').nth(row).locator(`input[data-field="${field}"]`);
        await input.fill(text);
        await input.press('Enter');
      };
      await win.locator('#model-shelf button[data-tool="loft"]').click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(begun);
      await expect.poll(() => pane.isVisible(), { timeout: 10_000 }).toBe(true);
      await expect.poll(sections, { timeout: 10_000 }).toBe(2);
      await expect.poll(() => viewData(win, 'stationPick'), { timeout: 10_000 }).toBe('1');
      expect(await win.locator('#model-shelf button[data-tool="loft"]').getAttribute('aria-pressed')).toBe('true');
      // Esc in the view gives its clicks back and keeps the form; Ctrl+Z takes it away
      const canvas = await win.locator('#view canvas').boundingBox();
      if (!canvas) throw new Error('the view has no canvas');
      const [vx, vy] = [canvas.x + canvas.width / 2, canvas.y + canvas.height / 2];
      await win.mouse.move(vx, vy);
      await win.keyboard.press('Escape');
      await expect.poll(() => viewData(win, 'stationPick'), { timeout: 10_000 }).toBeUndefined();
      expect(await sections()).toBe(2);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(before0);
      await expect.poll(() => card.isVisible(), { timeout: 10_000 }).toBe(false);

      // Loft again, begun as an ellipse in the same step: one more click, and sixteen points round
      await win.locator('#model-shelf button[data-tool="loft"]').click();
      await expect.poll(() => viewData(win, 'stationPick'), { timeout: 10_000 }).toBe('1');
      await pane.locator('.form-begun button[data-value="ellipse"]').click();
      await expect.poll(() => pane.locator('.draw-figures').innerText(), { timeout: 10_000 }).toContain(t.pane.figures('3.00 m', '3.00 m', 16));
      expect(await undoLabelOf(app!)).toBe(begun);

      // a click along it in the view adds a section there
      await win.keyboard.press('Control+Numpad3');
      await win.keyboard.press('Home');
      await nextFrame(win);
      type Dots = { centre: [number, number]; side: [number, number][]; top: [number, number][] }[];
      const dots = async (): Promise<Dots> => JSON.parse((await viewData(win, 'loftHandles'))!) as Dots;
      const onPage = (p: readonly number[]): [number, number] => [canvas.x + p[0]!, canvas.y + p[1]!];
      const ends = await dots();
      expect(ends).toHaveLength(2);
      const midway = [(ends[0]!.centre[0] + ends[1]!.centre[0]) / 2, (ends[0]!.centre[1] + ends[1]!.centre[1]) / 2];
      await win.mouse.click(...onPage(midway));
      await expect.poll(sections, { timeout: 10_000 }).toBe(3);
      // the table shows the section at once, the menu once the step is in
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(t.label.addSection));
      await expect.poll(() => number(1, 'along'), { timeout: 10_000 }).toBeCloseTo(0, 1);
      expect(await number(1, 'width')).toBeCloseTo(3, 2);

      // typed in the table: widths of 3, 4 and 2.5 m, each a step; a width of 0 is refused under its field
      for (const [i, w] of ['3', '4', '2.5'].entries()) {
        await type(i, 'width', w);
        await expect.poll(() => number(i, 'width'), { timeout: 10_000 }).toBeCloseTo(Number(w), 2);
      }
      const row = card.locator('.form-rows .form-row').nth(1);
      await type(1, 'height', '0');
      await expect.poll(() => row.locator('.refused:not([hidden])').count(), { timeout: 10_000 }).toBe(1);
      expect(await row.locator('input[data-field="height"]').getAttribute('aria-invalid')).toBe('true');
      await type(1, 'height', '2');
      await expect.poll(() => number(1, 'height'), { timeout: 10_000 }).toBeCloseTo(2, 2);

      // the dots and rings in the view, from the left: the third section's top dot dragged up → its height grows, in the table during the drag too
      let d0 = await dots();
      const h0 = await number(2, 'height');
      await win.mouse.move(...onPage(d0[2]!.top[0]!));
      await win.mouse.down();
      await win.mouse.move(...onPage([d0[2]!.top[0]![0], d0[2]!.top[0]![1] - 30]), { steps: 6 });
      await expect.poll(() => number(2, 'height'), { timeout: 10_000 }).toBeGreaterThan(h0);
      expect(Number(await viewData(win, 'loftPreview'))).toBeGreaterThan(0);
      expect(await status()).toMatch(new RegExp(`^Section 3: ${t.card.height} `));
      await win.mouse.up();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(t.label.size));
      await expect.poll(() => viewData(win, 'loftPreview'), { timeout: 10_000 }).toBeUndefined();
      // with Ctrl the middle dot puts the center height on the 1 m grid
      d0 = await dots();
      await win.keyboard.down('Control');
      await win.mouse.move(...onPage(d0[0]!.centre));
      await win.mouse.down();
      await win.mouse.move(...onPage([d0[0]!.centre[0], d0[0]!.centre[1] - 45]), { steps: 6 });
      await win.mouse.up();
      await win.keyboard.up('Control');
      await expect.poll(async () => Math.abs((await number(0, 'center')) - Math.round(await number(0, 'center'))), { timeout: 10_000 }).toBeLessThan(1e-3);
      // a ring dragged along the form moves its section; Esc in the middle of it puts it back
      const ringAt = async (i: number): Promise<[number, number]> => {
        const d = (await dots())[i]!;
        return [d.centre[0], (d.centre[1] * 3 + d.top[0]![1]) / 4];
      };
      const at1 = await number(1, 'along');
      let ring = await ringAt(1);
      await win.mouse.move(...onPage(ring));
      await win.mouse.down();
      await win.mouse.move(...onPage([ring[0] + 25, ring[1]]), { steps: 6 });
      await win.mouse.up();
      await expect.poll(() => number(1, 'along'), { timeout: 10_000 }).not.toBeCloseTo(at1, 2);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(t.label.section));
      const kept = await number(1, 'along');
      await nextFrame(win);
      ring = await ringAt(1);
      await win.mouse.move(...onPage(ring));
      await win.mouse.down();
      await win.mouse.move(...onPage([ring[0] + 25, ring[1]]), { steps: 6 });
      await win.keyboard.press('Escape');
      await win.mouse.up();
      await expect.poll(() => number(1, 'along'), { timeout: 10_000 }).toBeCloseTo(kept, 3);
      expect(await viewData(win, 'stationPick')).toBe('1');
      // X over the middle ring takes it out, and Ctrl+Z brings it back; away from every ring X takes nothing out, the form least of all
      await win.mouse.move(...onPage(await ringAt(1)));
      await nextFrame(win);
      await win.keyboard.press('x');
      await expect.poll(sections, { timeout: 10_000 }).toBe(2);
      await win.keyboard.press('Control+Z');
      await expect.poll(sections, { timeout: 10_000 }).toBe(3);
      const undoWas = await undoLabelOf(app!);
      await win.mouse.move(canvas.x + canvas.width / 2, canvas.y + 12);
      await nextFrame(win);
      await win.keyboard.press('x');
      await nextFrame(win);
      expect(await sections()).toBe(3);
      expect(await undoLabelOf(app!)).toBe(undoWas);

      // in the pane: a drag of the first section along the ship is one step, and ends the view's part in it
      const strip = await pane.locator('.form-side canvas').boundingBox();
      if (!strip) throw new Error('the pane has no side view');
      await pane.locator('.seg button', { hasText: '‹' }).click();
      const along0 = await number(0, 'along');
      // The first section is the stern's: the first line from the left that the pointer says can be dragged.
      const rowY = strip.y + strip.height / 2;
      let lineX = strip.x + 4;
      const cursor = (): Promise<string> => pane.locator('.form-side canvas').evaluate((e) => getComputedStyle(e).cursor);
      await win.mouse.move(lineX, rowY);
      const idle = await cursor();
      while ((await cursor()) === idle && lineX < strip.x + strip.width / 2) await win.mouse.move((lineX += 4), rowY);
      await win.mouse.down();
      await win.mouse.move(lineX + 20, rowY, { steps: 5 });
      await win.mouse.up();
      await expect.poll(() => number(0, 'along'), { timeout: 10_000 }).toBeGreaterThan(along0);
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undoThis(t.label.section));
      expect(await viewData(win, 'stationPick')).toBeUndefined();
      const made0 = await undoLabelOf(app!);

      // saved, the file has the drawing: what it makes is the part
      const early = statSync(path).mtimeMs;
      await win.keyboard.press('Control+S');
      await expect.poll(() => statSync(path).mtimeMs, { timeout: 10_000 }).not.toBe(early);
      await expect.poll(() => win.evaluate(() => document.title), { timeout: 10_000 }).not.toContain('•');
      const drawn = api.drawingOf(api.readCompanion(textInside(path)!).companion, 1)?.drawing;
      if (drawn?.kind !== 'form') throw new Error('the part has no drawing');
      const made = api.formFaces(drawn) as api.Face[];
      const stations = drawn.sections;
      expect(await call('list_parts')).toMatch(/^1 part\.\r?\n1 ("[^"]*" )?Hull, /m);
      // the clicks pick again, and the pane closes and opens by its buttons
      await pane.locator('button', { hasText: t.pane.close }).click();
      await expect.poll(() => pane.count(), { timeout: 10_000 }).toBe(0);
      await card.locator('button', { hasText: t.card.open }).click();
      await expect.poll(() => pane.count(), { timeout: 10_000 }).toBe(1);
      await pane.locator('button', { hasText: t.pane.close }).click();
      await expect.poll(() => pane.count(), { timeout: 10_000 }).toBe(0);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));

      // Tab; Symmetry on → its plane is drawn
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('points');
      await win.locator('#model-header button[data-toggle="symmetry"]').click();
      await expect.poll(async () => JSON.parse((await win.locator('#model-header .sym').getAttribute('data-state'))!).on, { timeout: 10_000 }).not.toBeNull();
      await expect.poll(() => viewData(win, 'planes'), { timeout: 10_000 }).toBe('1');
      expect(await app!.evaluate(() => (globalThis as { asked?: string[] }).asked)).toEqual([]);

      // Alt+click the middle station's ring, S 1.2 Enter → its points, one step
      await win.keyboard.press('Home');
      await win.keyboard.press('Control+Numpad3');
      const at = await rightViewProjector(win, made, 'left');
      const mesh = api.meshTopology(made);
      // On the port side, which faces the camera: the point at the section's widest and the one above it.
      const ringPoint = (y: number, up: boolean): api.Vec3 => {
        const ring = mesh.points.filter((p) => p[1] === y && p[0] < 0).sort((a, b) => a[0] - b[0]);
        const widest = ring[0]!;
        return (up ? ring.filter((p) => p[2] > widest[2]).sort((a, b) => a[0] - b[0])[0]! : widest) as api.Vec3;
      };
      const mid = (a: api.Vec3, b: api.Vec3): [number, number] => {
        const [p, q] = [at(a), at(b)];
        return [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2];
      };
      const y1 = stations[1]!.at;
      await win.keyboard.down('Alt');
      await win.mouse.click(...mid(ringPoint(y1, false), ringPoint(y1, true)));
      await win.keyboard.up('Alt');
      // With symmetry on the far half's picks show on the kept half: 7 points a side and the 2 on the seam.
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.model.picked(await named(win, 1), 9, 'points'));
      for (const k of ['s', '1', '.', '2', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.scale));

      // Alt+click the first station's ring, at the capped end, G Z 0.5 Enter → the whole ring round the cap, one step
      const y0 = stations[0]!.at;
      await win.keyboard.down('Alt');
      await win.mouse.click(...mid(ringPoint(y0, false), ringPoint(y0, true)));
      await win.keyboard.up('Alt');
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.model.picked(await named(win, 1), 9, 'points'));
      for (const k of ['g', 'z', '0', '.', '5', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));

      // Tab; save; once the Checks have caught up, the status bar's count is the saved design's own
      await win.keyboard.press('Tab');
      await expect.poll(async () => editState(win), { timeout: 10_000 }).toBeNull();
      const drafted = statSync(path).mtimeMs;
      await win.keyboard.press('Control+S');
      await expect.poll(() => statSync(path).mtimeMs, { timeout: 10_000 }).not.toBe(drafted);
      await expect.poll(() => win.evaluate(() => document.title), { timeout: 10_000 }).not.toContain('•');
      const shaped = api.loadDesign(new Uint8Array(readFileSync(path)));
      const expected = budgetText(budgetOf({ result: api.allChecks(shaped), newKeys: new Set(), updating: false, failed: null }));
      const budget = win.locator('#status-budget');
      await expect.poll(() => budget.evaluate((el) => el.classList.contains('updating')), { timeout: 30_000 }).toBe(false);
      await expect.poll(async () => (await budget.innerText()).split('; ')[0], { timeout: 30_000 }).toBe(expected);
      expect(Number(/^([^a-z]+) triangles/.exec(expected)![1]!.replace(/\D/g, ''))).toBe(api.allChecks(shaped).report!.triangleCount);

      // Claude: fit_to_reference { from_planes: true } → a score for the left view
      expect(await call('compare_with_reference', { from_planes: true })).toMatch(/left: silhouette score [01]\.\d{3}/);

      // Ctrl+Z three times (the move, the scale, the symmetry switch) → the form as made
      for (let i = 0; i < 3; i++) await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(made0);

      // Ctrl+S → the .SoH holds the form as made and no reference data in the open; the companion inside it has the plane
      const before = statSync(path).mtimeMs;
      await win.keyboard.press('Control+S');
      await expect.poll(() => statSync(path).mtimeMs, { timeout: 10_000 }).not.toBe(before);
      await expect.poll(() => win.evaluate(() => document.title), { timeout: 10_000 }).not.toContain('•');
      const bytes = readFileSync(path);
      expect(bytes.includes('references')).toBe(false);
      const sorted = (faces: readonly api.Face[], k: 0 | 1 | 2): number[] => faces.flatMap((f) => f.tris.flatMap((tri) => tri.map((c) => c.pos[k]))).sort((a, b) => a - b);
      const saved = api.loadDesign(new Uint8Array(bytes));
      expect(saved.parts.length).toBe(1);
      for (const k of [0, 1, 2] as const) {
        const got = sorted(api.facesOf(saved, saved.parts[0]!.id) as api.Face[], k);
        const want = sorted(made, k);
        expect(got.length).toBe(want.length);
        expect(got.every((v, i) => Math.abs(v - want[i]!) < 1e-3), `axis ${k}`).toBe(true);
      }
      const companion = api.readCompanion(textInside(path)!).companion;
      expect(companion.references.map((p) => [p.id, p.file, p.view])).toEqual([['ref-1', 'references/side.png', 'left']]);
      expect(Object.keys(companion.symmetry)).toEqual([]);
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM), () => rmSync(project, RM));
    }
  });
  it('object mode drags: the Tweak drag, box select in sight, Shift for fine steps, and pictures', async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-drags-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-drags-project-'));
    const path = join(project, 'Drags.SoH');
    // Seen from the right (from +x): A left of the middle and E right of it; B in the middle near the camera, and C
    // straight behind B and smaller, so no pixel of C is in sight.
    const corners: [api.Vec3, api.Vec3][] = [
      [[-2, -14, -2], [2, -10, 2]],
      [[8, -2, -2], [12, 2, 2]],
      [[-12, -1, -1], [-8, 1, 1]],
      [[-2, 10, -2], [2, 14, 2]],
    ];
    const { design } = api.applyEdits(api.newDesign('spacecraft', 'Drags'), corners.map(([lo, hi]) => api.addPartOfType('Mesh', { faces: api.box(lo, hi) })));
    const [idA, idB] = design.parts.map((p) => p.id) as [number, number];
    writeFileSync(path, api.saveDesign(design));
    // Two pictures facing the camera, above and below the parts: one free, one locked.
    const free = { id: 'ref-1', file: 'references/side.png', view: null, origin: [-20, 0, 9], u: [0, 1, 0], v: [0, 0, 1], widthFt: 8, heightFt: 4, opacity: 0.5, locked: false, shown: true } as const;
    const fixed = { ...free, id: 'ref-2', origin: [-20, 0, -9], locked: true } as const;
    writeFileSync(api.companionPathOf(path), api.writeCompanion({ ...api.EMPTY_COMPANION, references: [free, fixed] }));
    const { mkdirSync } = await import('node:fs');
    mkdirSync(join(project, 'references'));
    writeFileSync(join(project, 'references', 'side.png'), noisePng(64));
    writeFileSync(join(settingsDir, 'settings.json'), JSON.stringify({ units: 'm' }));
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      const state = (): Promise<string | undefined> => win.evaluate(() => document.body.dataset.state);
      await expect.poll(state, { timeout: 30_000 }).toBe('ready');
      await giveViewItsOldHeight(app, win);
      const render = await win.evaluate(() => document.querySelector<HTMLCanvasElement>('#view canvas')?.dataset.render);
      if (render !== 'webgl') {
        // No WebGL (the box): no id render for the box, and nothing drawn to drag. Nothing more to try here.
        console.log('object mode drags: no WebGL, skipped');
        return;
      }
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => viewData(win, 'references'), { timeout: 10_000 }).toBe('2');
      await win.keyboard.press('Home');
      await win.keyboard.press('Numpad3');
      const faces = design.parts.flatMap((p) => api.facesOf(design, p.id) as api.Face[]);
      const at = await rightViewProjector(win, faces, 'right');
      const selection = (): Promise<string> => win.locator('#status-selection').innerText();
      const message = (): Promise<string> => win.locator('#status-message').innerText();
      const label = (id: number): Promise<string> => named(win, id);
      const span = (d: api.Design, id: number): { lo: number[]; hi: number[] } => {
        const lo = [Infinity, Infinity, Infinity];
        const hi = [-Infinity, -Infinity, -Infinity];
        for (const f of api.facesOf(d, id) as api.Face[]) for (const t of f.tris) for (const c of t) for (let k = 0; k < 3; k++) {
          lo[k] = Math.min(lo[k]!, c.pos[k]!);
          hi[k] = Math.max(hi[k]!, c.pos[k]!);
        }
        return { lo, hi };
      };
      const before = span(design, idA);
      /** Part A's move along each axis in the saved design, from where it began. */
      const movedA = async (): Promise<number[]> => {
        const s = span(await savedDesign(win, path), idA);
        return [0, 1, 2].map((k) => s.lo[k]! - before.lo[k]!);
      };
      const undoTo = async (want: string): Promise<void> => {
        await win.keyboard.press('Control+Z');
        await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(want);
      };
      // A's face toward the camera, at its middle, and a point 25 px below it (clear of the handles)
      const a0 = at([2, -12, 0]);
      const onA: [number, number] = [a0[0], a0[1] + 25];
      const drag = async (from: readonly [number, number], path: (readonly [number, number])[], mid?: () => Promise<void>): Promise<void> => {
        await win.mouse.move(from[0], from[1]);
        await win.mouse.down();
        for (const [i, p] of path.entries()) {
          await win.mouse.move(from[0] + p[0], from[1] + p[1], { steps: 4 });
          if (i === 0 && mid) await mid();
        }
        await win.mouse.up();
        await expect.poll(state, { timeout: 10_000 }).toBe('ready');
      };

      // the Select tool: the status bar says what a drag does
      await win.locator('#tools button[data-tool="select"]').click();
      await expect.poll(message, { timeout: 10_000 }).toBe(TEXT.tools.drag.select);
      // press and release in place on a part → a click that selects it, and no step
      await win.mouse.click(...onA);
      await expect.poll(selection, { timeout: 10_000 }).toContain(await label(idA));
      await noStepLeft(win, app);
      await win.keyboard.press('Alt+A');
      await expect.poll(selection, { timeout: 10_000 }).not.toContain(await label(idA));

      // drag on A, not selected → it is selected and moves in the screen plane (y), one step
      await win.mouse.move(...onA);
      await win.mouse.down();
      await win.mouse.move(onA[0] + 30, onA[1], { steps: 4 });
      await expect.poll(state, { timeout: 10_000 }).toBe('transforming');
      await expect.poll(message, { timeout: 10_000 }).toMatch(/^Move: /);
      await win.mouse.move(onA[0] + 60, onA[1], { steps: 4 });
      await win.mouse.up();
      await expect.poll(state, { timeout: 10_000 }).toBe('ready');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      expect(await selection()).toContain(await label(idA));
      const plain = await movedA();
      expect(Math.abs(plain[0]!)).toBeLessThan(1e-3);
      expect(Math.abs(plain[2]!)).toBeLessThan(0.05);
      expect(Math.abs(plain[1]!)).toBeGreaterThan(0.5);
      await undoTo(TEXT.menu.undo);

      // X mid-drag → only x changes (X faces the camera here: the vertical travel drives it)
      await drag(onA, [[0, -20], [0, -60]], () => win.keyboard.press('x'));
      const alongX = await movedA();
      expect(Math.abs(alongX[0]!)).toBeGreaterThan(0.5);
      expect(Math.abs(alongX[1]!)).toBeLessThan(1e-3);
      expect(Math.abs(alongX[2]!)).toBeLessThan(1e-3);
      await undoTo(TEXT.menu.undo);

      // Ctrl mid-drag → whole half-metre steps
      await drag(onA, [[20, 0], [73, 0]], () => win.keyboard.down('Control'));
      await win.keyboard.up('Control');
      const snapped = await movedA();
      const step = 0.5 * FEET_PER_METER;
      expect(Math.abs(snapped[1]!)).toBeGreaterThan(step / 2);
      for (const v of snapped) expect(Math.abs(v / step - Math.round(v / step)), String(snapped)).toBeLessThan(1e-3);
      await undoTo(TEXT.menu.undo);

      // Shift mid-drag → the travel after Shift counts a tenth: 50 px, then 100 px with Shift, moves as 60 px did
      await drag(onA, [[50, 0], [150, 0]], () => win.keyboard.down('Shift'));
      await win.keyboard.up('Shift');
      const fine = await movedA();
      expect(Math.abs(fine[1]! - plain[1]!)).toBeLessThan(Math.abs(plain[1]!) * 0.1);
      await undoTo(TEXT.menu.undo);

      // a drag from empty ground draws a box: B is taken, and C, wholly behind B, is not
      const screenOf = (lo: api.Vec3, hi: api.Vec3): [[number, number], [number, number]] => {
        const ps = [lo, hi, [lo[0], hi[1], lo[2]], [lo[0], lo[1], hi[2]], [hi[0], lo[1], hi[2]], [hi[0], hi[1], lo[2]], [lo[0], hi[1], hi[2]], [hi[0], lo[1], lo[2]]].map((p) => at(p));
        const xs = ps.map((p) => p[0]);
        const ys = ps.map((p) => p[1]);
        return [[Math.min(...xs) - 15, Math.min(...ys) - 15], [Math.max(...xs) + 15, Math.max(...ys) + 15]];
      };
      const [b0, b1] = screenOf(...corners[1]!);
      await dragBox(win, b0, b1);
      await expect.poll(selection, { timeout: 10_000 }).toContain(await label(idB));
      expect(await selection()).not.toMatch(MANY_SELECTED);
      // Shift+drag adds A; Ctrl+drag over B takes B away
      const [p0, p1] = screenOf(...corners[0]!);
      await win.keyboard.down('Shift');
      await dragBox(win, p0, p1);
      await win.keyboard.up('Shift');
      await expect.poll(selection, { timeout: 10_000 }).toContain(TEXT.status.selected(2, await label(idA)));
      await win.keyboard.down('Control');
      await dragBox(win, b0, b1);
      await win.keyboard.up('Control');
      await expect.poll(selection, { timeout: 10_000 }).not.toMatch(MANY_SELECTED);
      expect(await selection()).toContain(await label(idA));
      expect(await state()).toBe('ready');

      // the Rotate tool: a drag on the selection turns it about its pivot, an eighth of a turn
      await win.locator('#tools button[data-tool="rotate"]').click();
      await expect.poll(message, { timeout: 10_000 }).toBe(TEXT.tools.drag.rotate);
      // from 25 px off the pivot on the part, clear of every ring, an eighth of a turn round the pivot. Which ring a
      // spot is clear of depends on the window: the Y ring (in the plane square to the view's sideways axis) opens into
      // an ellipse wider than MIN_AXIS_PX the farther part A sits off the view's middle, as it does in a narrow window.
      // So the press is found with the view's own layout and hit test, starting on the slant below and to the right.
      const pivotA: api.Vec3 = [0, -12, 0];
      const pivotPx = at(pivotA);
      const shown = JSON.parse((await viewData(win, 'handles'))!) as { pivot: [number, number] };
      const canvasAt = (await win.locator('#view canvas').boundingBox())!;
      expect(Math.hypot(shown.pivot[0] + canvasAt.x - pivotPx[0], shown.pivot[1] + canvasAt.y - pivotPx[1]), 'the handles sit where the test projects the pivot').toBeLessThan(1.5);
      const sideways = at([pivotA[0], pivotA[1] + 0.01, pivotA[2]]);
      const rings = layoutHandles(pivotA, (p) => at(p), 0.01 / Math.hypot(sideways[0] - pivotPx[0], sideways[1] - pivotPx[1]));
      const cornersA = [0, 1, 2, 3, 4, 5, 6, 7].map((i) => at([i & 1 ? 2 : -2, i & 2 ? -10 : -14, i & 4 ? 2 : -2]));
      const onPart = (p: readonly [number, number]): boolean =>
        p[0] > Math.min(...cornersA.map((c) => c[0])) + 6 && p[0] < Math.max(...cornersA.map((c) => c[0])) - 6 && p[1] > Math.min(...cornersA.map((c) => c[1])) + 6 && p[1] < Math.max(...cornersA.map((c) => c[1])) - 6;
      // clear by HIT_PX and 4 px more, against the rounding between this projection and the page's
      const clear = (p: readonly [number, number]): boolean =>
        [[0, 0], [4, 0], [-4, 0], [0, 4], [0, -4]].every(([dx, dy]) => handleAt('rotate', [p[0] + dx!, p[1] + dy!], rings) === null);
      const round = (t: number): [number, number] => [pivotPx[0] + 25 * Math.cos(t), pivotPx[1] + 25 * Math.sin(t)];
      const from = Array.from({ length: 24 }, (_, i) => (Math.PI / 4) * (1 + i / 3)).find((t) => onPart(round(t)) && clear(round(t)));
      expect(from, 'a spot on part A 25 px from the pivot and clear of the rings').toBeDefined();
      const press = round(from!);
      await drag(press, [round(from! + Math.PI / 8), round(from! + Math.PI / 4)].map((p) => [p[0] - press[0], p[1] - press[1]] as const));
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.rotate));
      const turned = span(await savedDesign(win, path), idA);
      for (const k of [0, 1, 2]) expect(Math.abs((turned.lo[k]! + turned.hi[k]!) / 2 - (before.lo[k]! + before.hi[k]!) / 2)).toBeLessThan(1e-3);
      expect(turned.hi[1]! - turned.lo[1]!, JSON.stringify(turned)).toBeGreaterThan(4.5);
      await undoTo(TEXT.menu.undo);

      // the Scale tool: a drag on the selection resizes it evenly (near the pivot it counts from TWEAK_SCALE_FLOOR's radius)
      await win.locator('#tools button[data-tool="scale"]').click();
      await drag(onA, [[0, 20], [0, 60]]);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.scale));
      const grown = span(await savedDesign(win, path), idA);
      const ratio = [0, 1, 2].map((k) => (grown.hi[k]! - grown.lo[k]!) / (before.hi[k]! - before.lo[k]!));
      expect(ratio[0]!).toBeGreaterThan(1.3);
      expect(ratio[1]!).toBeCloseTo(ratio[0]!, 4);
      expect(ratio[2]!).toBeCloseTo(ratio[0]!, 4);
      await undoTo(TEXT.menu.undo);

      // the Select tool on the unlocked picture: it is selected and moves, one step
      await win.locator('#tools button[data-tool="select"]').click();
      const pic = at(free.origin);
      await drag(pic, [[20, 0], [40, 0]]);
      await expect.poll(() => viewData(win, 'referenceSelected'), { timeout: 10_000 }).toBe('ref-1');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Change reference'));
      await undoTo(TEXT.menu.undo);
      // the Scale tool on the picked picture: it grows evenly, keeping its aspect
      await win.locator('#tools button[data-tool="scale"]').click();
      await drag([pic[0], pic[1] + 15], [[0, 30], [0, 60]]);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Change reference'));
      await win.keyboard.press('Control+S');
      const savedPlane = (): api.ReferencePlane | undefined => api.readCompanion(textInside(path)!).companion.references.find((r) => r.id === 'ref-1');
      await expect.poll(() => savedPlane()?.widthFt, { timeout: 10_000 }).not.toBe(free.widthFt);
      const saved = savedPlane()!;
      expect(saved.widthFt).toBeGreaterThan(free.widthFt * 1.3);
      expect(saved.widthFt / saved.heightFt).toBeCloseTo(free.widthFt / free.heightFt, 6);
      // on the locked picture the Scale tool draws a box: nothing moves, and the box picks nothing
      await drag(at(fixed.origin), [[20, 0], [40, 10]]);
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undoThis('Change reference'));
      await expect.poll(() => viewData(win, 'referenceSelected'), { timeout: 10_000 }).toBe('');
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM), () => rmSync(project, RM));
    }
  });

  it('sketching: Annotate draws a stroke on a picture, the picture moved takes it along, the Eraser takes it out, undo brings each back', async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-sketch-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-sketch-project-'));
    const path = join(project, 'Sketch.SoH');
    // A long, low part well below the picture, so nothing of it stands between the camera and the picture.
    const { design } = api.applyEdits(api.newDesign('spacecraft', 'Sketch'), [api.addPartOfType('Mesh', { faces: api.box([-2, -14, -14], [2, 14, -10]) })]);
    writeFileSync(path, api.saveDesign(design));
    // A picture facing the camera of the right view, above the part.
    const pic = { id: 'ref-1', file: 'references/side.png', view: null, origin: [-20, 0, 9], u: [0, 1, 0], v: [0, 0, 1], widthFt: 12, heightFt: 6, opacity: 0.5, locked: false, shown: true } as const;
    writeFileSync(api.companionPathOf(path), api.writeCompanion({ ...api.EMPTY_COMPANION, references: [pic] }));
    const { mkdirSync } = await import('node:fs');
    mkdirSync(join(project, 'references'));
    writeFileSync(join(project, 'references', 'side.png'), noisePng(64));
    writeFileSync(join(settingsDir, 'settings.json'), JSON.stringify({ units: 'm' }));
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      const state = (): Promise<string | undefined> => win.evaluate(() => document.body.dataset.state);
      await expect.poll(state, { timeout: 30_000 }).toBe('ready');
      const render = await win.evaluate(() => document.querySelector<HTMLCanvasElement>('#view canvas')?.dataset.render);
      if (render !== 'webgl') {
        console.log('sketching: no WebGL, skipped');
        return;
      }
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => viewData(win, 'references'), { timeout: 10_000 }).toBe('1');
      await win.keyboard.press('Home');
      await win.keyboard.press('Numpad3');
      const at = await rightViewProjector(win, api.facesOf(design, design.parts[0]!.id) as api.Face[], 'right');
      const drag = async (from: readonly [number, number], to: readonly [number, number]): Promise<void> => {
        await win.mouse.move(from[0], from[1]);
        await win.mouse.down();
        await win.mouse.move((from[0] + to[0]) / 2, (from[1] + to[1]) / 2 + 6, { steps: 6 });
        await win.mouse.move(to[0], to[1], { steps: 6 });
        await win.mouse.up();
        await expect.poll(state, { timeout: 10_000 }).toBe('ready');
      };
      const strokes = (): Promise<string | undefined> => viewData(win, 'sketchStrokes');
      const sketchRows = (): Promise<string | null> => win.locator('#sketches').getAttribute('data-count');
      const saved = (): api.Companion => api.readCompanion(textInside(path)!).companion;
      const save = async (): Promise<api.Companion> => {
        const before = textInside(path);
        await win.keyboard.press('Control+S');
        await expect.poll(() => textInside(path) !== before, { timeout: 10_000 }).toBe(true);
        return saved();
      };

      // Annotate on the shelf, then a drag across the picture: one stroke on it, one step, listed in Sketches
      await win.locator('#tools button[data-tool="annotate"]').click();
      expect(await win.locator('#status-message').innerText()).toBe(TEXT.sketch.start);
      await drag(at([-20, -3, 9]), at([-20, 3, 10]));
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Draw sketch'));
      await expect.poll(strokes, { timeout: 10_000 }).toBe('1');
      await expect.poll(sketchRows, { timeout: 10_000 }).toBe('1');
      const drawn = await save();
      expect(drawn.sketches).toHaveLength(1);
      expect(drawn.sketches[0]!.on).toEqual({ reference: 'ref-1' });
      const worldBefore = api.sketchStrokesWorld(drawn.sketches[0]!, drawn.references)[0]!;
      expect(worldBefore.length).toBeGreaterThanOrEqual(2);
      // the stroke lies on the picture's plane, from near its left to near its right
      for (const p of worldBefore) expect(Math.abs(p[0] + 20)).toBeLessThan(1e-6);
      expect(worldBefore[0]![1]).toBeLessThan(-2);
      expect(worldBefore.at(-1)![1]).toBeGreaterThan(2);

      // the picture moved with the Select tool: the stroke goes with it, as far as its center went
      await win.locator('#tools button[data-tool="select"]').click();
      await drag(at([-20, 4, 7.5]), [at([-20, 4, 7.5])[0] + 60, at([-20, 4, 7.5])[1]]);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Change reference'));
      const moved = await save();
      const plane = moved.references[0]!;
      const shift = [0, 1, 2].map((k) => plane.origin[k]! - pic.origin[k]!);
      expect(Math.hypot(...shift)).toBeGreaterThan(1);
      const worldAfter = api.sketchStrokesWorld(moved.sketches[0]!, moved.references)[0]!;
      worldAfter.forEach((p, i) => [0, 1, 2].forEach((k) => expect(p[k]! - worldBefore[i]![k]!).toBeCloseTo(shift[k]!, 6)));

      // the Eraser across the stroke where it is now: it goes, one step
      await win.locator('#tools button[data-tool="eraser"]').click();
      const mid = worldAfter[Math.floor(worldAfter.length / 2)]!;
      await drag(at([mid[0], mid[1], mid[2] + 1.5]), at([mid[0], mid[1], mid[2] - 1.5]));
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Erase sketch'));
      await expect.poll(strokes, { timeout: 10_000 }).toBe('0');

      // undo brings the stroke back, then the picture back with the stroke on it, then no sketch at all
      await win.keyboard.press('Control+Z');
      await expect.poll(strokes, { timeout: 10_000 }).toBe('1');
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Draw sketch'));
      await win.keyboard.press('Control+Z');
      await expect.poll(strokes, { timeout: 10_000 }).toBe('0');
      await expect.poll(sketchRows, { timeout: 10_000 }).toBe('0');
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM), () => rmSync(project, RM));
    }
  });

  it('edit mode drags: handles at the pick, both halves move with live symmetry, Ctrl steps, the Tweak drag, the box, Esc', async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-edit-drags-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-edit-drags-project-'));
    const path = join(project, 'EditDrags.SoH');
    // A loft symmetric about x = 0, live symmetry on (the +x half kept): 16 points round, stations at y 0, 10 and 20.
    const onAxes = (r: number): [number, number][] => Array.from({ length: 16 }, (_, i) => [r * Math.cos((2 * Math.PI * i) / 16), r * Math.sin((2 * Math.PI * i) / 16)]);
    const spec: api.SectionLoftSpec = { frames: [0, 10, 20].map((y) => ({ origin: [0, y, 0] as api.Vec3, u: [0, 0, 1] as api.Vec3, v: [1, 0, 0] as api.Vec3, profile: onAxes(5) })), caps: 'none' };
    const design = api.applyEdit(api.newDesign('spacecraft', 'EditDrags'), api.addSectionLoft(spec)).design;
    writeFileSync(path, api.saveDesign(design));
    const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
    writeFileSync(api.companionPathOf(path), api.writeCompanion({ ...api.EMPTY_COMPANION, symmetry: { '1': sym } }));
    writeFileSync(join(settingsDir, 'settings.json'), JSON.stringify({ units: 'm' }));
    const faces = api.facesOf(design, 1) as api.Face[];
    const t = api.meshTopology(faces);
    expect(api.isMirrored(faces, sym)).toBe(true);
    const centre = (f: number): api.Vec3 => [0, 1, 2].map((k) => t.faces[f]!.reduce((sum, q) => sum + t.points[q]![k]!, 0) / t.faces[f]!.length) as unknown as api.Vec3;
    // Two faces on top of the +x half, clear of the seam: the highest such face in each bay.
    const topFace = (y0: number): number => t.faces
      .map((c, f) => ({ c, f }))
      .filter(({ c }) => c.every((q) => t.points[q]![0] > 0.5 && t.points[q]![2] > 0 && t.points[q]![1] >= y0 && t.points[q]![1] <= y0 + 10))
      .sort((a, b) => centre(b.f)[2] - centre(a.f)[2])[0]!.f;
    const [first, second] = [topFace(0), topFace(10)];
    const cornersOf = (f: number): api.Vec3[] => t.faces[f]!.map((q) => t.points[q]! as api.Vec3);
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      const state = (): Promise<string | undefined> => win.evaluate(() => document.body.dataset.state);
      await expect.poll(state, { timeout: 30_000 }).toBe('ready');
      const render = await win.evaluate(() => document.querySelector<HTMLCanvasElement>('#view canvas')?.dataset.render);
      if (render !== 'webgl') {
        // No WebGL (the box): no handles are drawn and no faces are hit. Nothing more to try here.
        console.log('edit mode drags: no WebGL, skipped');
        return;
      }
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      const box = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('points');
      await win.keyboard.press('3');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
      await win.keyboard.press('Numpad7');
      const at = await rightViewProjector(win, faces, 'top');
      const picked = async (): Promise<number | undefined> => (await editState(win))?.picked;
      const handles = (): Promise<string | undefined> => viewData(win, 'handles');
      const undoTo = async (want: string): Promise<void> => {
        await win.keyboard.press('Control+Z');
        await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(want);
      };
      /** Where corner p of the loft is in the saved design, or that it is gone. */
      const has = (d: api.Design, p: readonly number[]): boolean => hasPoint(pointsOfPart(d), p);
      const mirrorX = (p: readonly number[]): api.Vec3 => [-p[0]!, p[1]!, p[2]!];

      // the Move tool, nothing picked → no handles; click the first face → the arrows sit at its median
      expect(await viewData(win, 'tool')).toBe('move');
      expect(await handles()).toBeUndefined();
      await win.mouse.click(...at(centre(first)));
      await expect.poll(picked, { timeout: 10_000 }).toBe(1);
      await expect.poll(handles, { timeout: 10_000 }).toBeDefined();
      const pivotPx = (JSON.parse((await handles())!) as { pivot: [number, number] }).pivot;
      const c1 = at(centre(first));
      expect(Math.hypot(box.x + pivotPx[0] - c1[0], box.y + pivotPx[1] - c1[1])).toBeLessThan(2);

      // drag the X arrow: both halves move during the drag and on release; one step
      const arrow = (await onXArrow(win))!;
      await win.mouse.move(...arrow.at);
      await win.mouse.down();
      await win.mouse.move(arrow.at[0] + arrow.way[0] * 30, arrow.at[1] + arrow.way[1] * 30, { steps: 4 });
      await expect.poll(state, { timeout: 10_000 }).toBe('transforming');
      await expect.poll(async () => JSON.parse((await viewData(win, 'previewMoved')) ?? '{}'), { timeout: 10_000 }).toEqual({ plusX: 4, minusX: 4 });
      await win.mouse.move(arrow.at[0] + arrow.way[0] * 60, arrow.at[1] + arrow.way[1] * 60, { steps: 4 });
      await win.mouse.up();
      await expect.poll(state, { timeout: 10_000 }).toBe('ready');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      await expect.poll(() => viewData(win, 'previewMoved'), { timeout: 10_000 }).toBeUndefined();
      let d = await savedDesign(win, path);
      const movedBy = (d: api.Design, f: number): number => {
        const p = cornersOf(f)[0]!;
        const q = pointsOfPart(d).find((r) => Math.abs(r[1] - p[1]) < 1e-4 && Math.abs(r[2] - p[2]) < 1e-4 && r[0] > 0 && Math.abs(r[0] - p[0]) > 1e-4);
        return q ? q[0] - p[0] : 0;
      };
      const dx = movedBy(d, first);
      expect(dx).toBeGreaterThan(0.5);
      for (const p of cornersOf(first)) {
        expect(has(d, [p[0] + dx, p[1], p[2]]), `corner ${p}`).toBe(true);
        expect(has(d, mirrorX([p[0] + dx, p[1], p[2]])), `mirror of ${p}`).toBe(true);
        expect(has(d, p)).toBe(false);
      }
      expect(api.isMirrored(api.getPart(d, 1)!.faces, sym)).toBe(true);
      expect(api.staleNormalCorners(api.getPart(d, 1)!.faces)).toBe(0);
      await undoTo(TEXT.menu.undo);

      // Ctrl mid-drag → whole half-meter steps
      await win.mouse.move(...arrow.at);
      await win.mouse.down();
      await win.mouse.move(arrow.at[0] + arrow.way[0] * 20, arrow.at[1] + arrow.way[1] * 20, { steps: 4 });
      await win.keyboard.down('Control');
      await win.mouse.move(arrow.at[0] + arrow.way[0] * 73, arrow.at[1] + arrow.way[1] * 73, { steps: 4 });
      await win.mouse.up();
      await win.keyboard.up('Control');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      d = await savedDesign(win, path);
      const step = 0.5 * FEET_PER_METER;
      const snapped = movedBy(d, first);
      expect(snapped).toBeGreaterThan(step / 2);
      expect(Math.abs(snapped / step - Math.round(snapped / step)), String(snapped)).toBeLessThan(1e-3);
      await undoTo(TEXT.menu.undo);

      // the Select tool: a drag on the second face, not picked → it is picked and moves in the screen plane, one step
      await win.locator('#tools button[data-tool="select"]').click();
      await expect.poll(handles, { timeout: 10_000 }).toBeUndefined();
      const c2 = at(centre(second));
      await win.mouse.move(...c2);
      await win.mouse.down();
      await win.mouse.move(c2[0] + 30, c2[1], { steps: 4 });
      await expect.poll(state, { timeout: 10_000 }).toBe('transforming');
      await win.mouse.move(c2[0] + 60, c2[1], { steps: 4 });
      await win.mouse.up();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      expect(await picked()).toBe(1);
      d = await savedDesign(win, path);
      expect(movedBy(d, second)).toBeGreaterThan(0.5);
      // the corners the two faces don't share stay
      for (const p of cornersOf(first).filter((q) => q[1] < 5)) expect(has(d, p), `first face's corner ${p} stays`).toBe(true);
      expect(api.isMirrored(api.getPart(d, 1)!.faces, sym)).toBe(true);
      await undoTo(TEXT.menu.undo);

      // the Select tool on the second face's mirror, on the -x half: the face under the cursor follows the pointer
      // 80 px left, and the +x face mirrors it (fix I-1); 80, not 60, so the saved file differs from the last step's
      const key = (p: readonly number[]): string => p.map((x) => x.toFixed(4)).join(',');
      const mirrorKeys = new Set(cornersOf(second).map((p) => key(mirrorX(p))));
      const farFace = t.faces.findIndex((c) => c.length === mirrorKeys.size && c.every((q) => mirrorKeys.has(key(t.points[q]!))));
      expect(farFace).toBeGreaterThanOrEqual(0);
      const c3 = at(centre(farFace));
      await win.mouse.move(...c3);
      await win.mouse.down();
      await win.mouse.move(c3[0] - 30, c3[1], { steps: 4 });
      await expect.poll(state, { timeout: 10_000 }).toBe('transforming');
      await expect.poll(async () => JSON.parse((await viewData(win, 'previewMoved')) ?? '{}'), { timeout: 10_000 }).toEqual({ plusX: 4, minusX: 4 });
      await win.mouse.move(c3[0] - 80, c3[1], { steps: 4 });
      await win.mouse.up();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      d = await savedDesign(win, path);
      const p3 = cornersOf(farFace)[0]!;
      const q3 = pointsOfPart(d).find((r) => Math.abs(r[1] - p3[1]) < 1e-4 && Math.abs(r[2] - p3[2]) < 1e-4 && r[0] < 0 && Math.abs(r[0] - p3[0]) > 1e-4);
      const farDx = q3 ? q3[0] - p3[0] : 0;
      expect(farDx, 'the -x face moved left, with the pointer').toBeLessThan(-0.5);
      for (const p of cornersOf(farFace)) {
        expect(has(d, [p[0] + farDx, p[1], p[2]]), `corner ${p}`).toBe(true);
        expect(has(d, mirrorX([p[0] + farDx, p[1], p[2]])), `mirror of ${p}`).toBe(true);
        expect(has(d, p)).toBe(false);
      }
      // where the face's middle went on screen: under the pointer at the release
      const c3After = at([centre(farFace)[0] + farDx, centre(farFace)[1], centre(farFace)[2]]);
      expect(Math.hypot(c3After[0] - (c3[0] - 80), c3After[1] - c3[1])).toBeLessThan(2);
      expect(api.isMirrored(api.getPart(d, 1)!.faces, sym)).toBe(true);
      expect(api.staleNormalCorners(api.getPart(d, 1)!.faces)).toBe(0);
      await undoTo(TEXT.menu.undo);

      // a drag from empty space draws a box as before: the faces in sight inside it, and no step
      await win.mouse.move(box.x + 4, box.y + 4);
      await win.mouse.down();
      await win.mouse.move(box.x + box.width / 2, box.y + box.height / 2, { steps: 4 });
      expect(await win.locator('#view .select-box').count()).toBe(1);
      await win.mouse.move(box.x + box.width - 4, box.y + box.height - 4, { steps: 4 });
      await win.mouse.up();
      await expect.poll(picked, { timeout: 10_000 }).toBeGreaterThan(1);
      expect(await win.locator('#view .select-box').count()).toBe(0);
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);

      // the Scale tool's white circle, on the first face alone → it grows evenly about its median
      await win.mouse.click(...at(centre(first)));
      await expect.poll(picked, { timeout: 10_000 }).toBe(1);
      await win.locator('#tools button[data-tool="scale"]').click();
      await expect.poll(handles, { timeout: 10_000 }).toBeDefined();
      const l = JSON.parse((await handles())!) as { pivot: [number, number]; even: number };
      const diag = Math.SQRT1_2;
      const onCircle: [number, number] = [box.x + l.pivot[0] + l.even * diag, box.y + l.pivot[1] + l.even * diag];
      await win.mouse.move(...onCircle);
      await win.mouse.down();
      await win.mouse.move(onCircle[0] + 20, onCircle[1] + 20, { steps: 4 });
      await win.mouse.move(onCircle[0] + 40, onCircle[1] + 40, { steps: 4 });
      await win.mouse.up();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.scale));
      d = await savedDesign(win, path);
      const c = centre(first);
      const [p0, ...rest] = cornersOf(first);
      const out = [p0![0] - c[0], p0![1] - c[1], p0![2] - c[2]];
      const f = pointsOfPart(d)
        .map((q) => [q[0] - c[0], q[1] - c[1], q[2] - c[2]])
        .map((v) => v.reduce((s, x, k) => s + x * out[k]!, 0) / out.reduce((s, x) => s + x * x, 0))
        .find((k) => k > 1.05 && has(d, out.map((x, i) => c[i]! + k * x)))!;
      expect(f, 'the first corner went out from the median').toBeGreaterThan(1.05);
      for (const p of rest) expect(has(d, p.map((x, i) => c[i]! + f * (x - c[i]!))), `corner ${p} scaled by ${f}`).toBe(true);
      expect(api.isMirrored(api.getPart(d, 1)!.faces, sym)).toBe(true);
      expect(api.staleNormalCorners(api.getPart(d, 1)!.faces)).toBe(0);
      await undoTo(TEXT.menu.undo);

      // Esc mid-drag → nothing moved and no step
      await win.mouse.move(...onCircle);
      await win.mouse.down();
      await win.mouse.move(onCircle[0] + 30, onCircle[1] + 30, { steps: 4 });
      await expect.poll(state, { timeout: 10_000 }).toBe('transforming');
      await win.keyboard.press('Escape');
      await expect.poll(state, { timeout: 10_000 }).toBe('ready');
      await win.mouse.up();
      expect(await viewData(win, 'previewMoved')).toBeUndefined();
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);
      await noStepLeft(win, app);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM), () => rmSync(project, RM));
    }
  });

  it('subdivide by hand: the options from the schema, a preview, a field limit, a refusal with its value, Apply, Cancel and the menus', async () => {
    const path = join(dir, 'SubdivideBox.SoH');
    const start = api.applyEdit(api.newDesign('spacecraft', 'Box'), api.addPartOfType('Hull', { faces: api.box([-5, -5, -5], [5, 5, 5]) })).design;
    const id = start.parts[0]!.id;
    writeFileSync(path, api.saveDesign(start));
    // What core gives: the triangles after one level, and the maxTriangles a refusal at 10 names
    const before = api.designTriangleCount(start);
    const after = api.designTriangleCount(api.applyEdit(start, api.subdivideParts([id])).design);
    expect(after).toBe(4 * before);
    let named: number | null = null;
    try {
      api.applyEdit(start, api.subdivideParts([id], { maxTriangles: 10 }));
    } catch (e) {
      const s = (e as { suggest?: api.Suggestion }).suggest;
      expect(s?.path).toEqual(['opts', 'maxTriangles']);
      named = s?.value as number;
    }
    expect(named).toBe(after);
    const footText = TEXT.toolPanel.preview(grouped(after), `+${grouped(after - before)}`);
    /** How many pixels of two same-sized screenshots differ by more than a shade (8 in a channel). */
    const apart = (a: Uint8Array, b: Uint8Array): number => {
      const [p, q] = [readPng(a), readPng(b)];
      expect([q.width, q.height]).toEqual([p.width, p.height]);
      let n = 0;
      for (let y = 0; y < p.height; y++) for (let x = 0; x < p.width; x++) if (p.at(x, y).some((v, k) => Math.abs(v - q.at(x, y)[k]!) > 8)) n++;
      return n;
    };
    /** Clicks the app menu's item down `labels` as a person would: 'clicked', or 'grayed' or 'none' and nothing done. */
    const menuClick = (labels: string[]): Promise<string> =>
      app!.evaluate(({ Menu }, labels) => {
        let items = Menu.getApplicationMenu()?.items;
        let item: Electron.MenuItem | undefined;
        for (const l of labels) {
          item = items?.find((i) => i.label === l);
          items = item?.submenu?.items;
        }
        if (!item) return 'none';
        if (!item.enabled) return 'grayed';
        (item.click as () => void)();
        return 'clicked';
      }, labels);
    app = await launch({
      args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      const box = (await win.locator('#view canvas').boundingBox())!;
      const mid: [number, number] = [Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2)];
      await win.mouse.click(...mid);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain('Hull');
      await expect.poll(() => win.locator('#status-budget').evaluate((el) => el.classList.contains('updating')), { timeout: 30_000 }).toBe(false);

      // Subdivide on the shelf's Hull tools → the panel, its parts picked from the selection, and the preview's count
      const panel = win.locator('#tool-panel');
      const subdivide = win.locator('#model-shelf #shelf-hull button[data-tool="subdivideParts"]');
      expect(await subdivide.getAttribute('title')).toBe(TEXT.tools.inGroup(TEXT.tools.tip(TEXT.hullTools.subdivideParts, TEXT.toolPanel.tips.subdivideParts), TEXT.tools.shapeGroup));
      await subdivide.click();
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(1);
      expect(await subdivide.getAttribute('aria-pressed')).toBe('true');
      expect(await panel.locator('.tool-title').innerText()).toBe(TEXT.hullTools.subdivideParts);
      expect(await panel.locator('.prop[data-path="ids"] .words').innerText()).toContain('Hull');
      const state = panel.locator('[data-role="state"]');
      const apply = panel.locator('button[data-action="apply"]');
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toBe(footText);
      expect(await apply.isDisabled()).toBe(false);
      // the options wait closed in More options, each label's tooltip the schema's words
      const more = panel.locator('details.more');
      expect(await more.getAttribute('open')).toBeNull();
      await more.locator('summary').click();
      const levelsRow = panel.locator('.prop[data-path="opts.levels"]');
      expect(await levelsRow.locator('.name').getAttribute('title')).toMatch(/^levels, each splitting every face again/);

      // Levels 5 → the field's own limit in words, the border marked, no preview and Apply waiting
      const levels = panel.locator('input[data-path="opts.levels"]');
      await levels.fill('5');
      await levels.press('Enter');
      await expect.poll(() => panel.locator('.msg.problem').first().innerText(), { timeout: 10_000 }).toBe(TEXT.toolPanel.atMost('4'));
      expect(await panel.locator('input[data-path="opts.levels"]').getAttribute('aria-invalid')).toBe('true');
      expect(await state.innerText()).toBe(TEXT.toolPanel.noPreview);
      expect(await apply.isDisabled()).toBe(true);
      await panel.locator('input[data-path="opts.levels"]').fill('');
      await panel.locator('input[data-path="opts.levels"]').press('Enter');
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toBe(footText);

      // maxTriangles 10 → core's refusal under that field, with a button naming the count that fits; a click previews again
      const max = panel.locator('input[data-path="opts.maxTriangles"]');
      await max.fill('10');
      await max.press('Enter');
      const refusal = panel.locator('.prop[data-path="opts.maxTriangles"] + [data-role="refusal"]');
      await expect.poll(() => refusal.count(), { timeout: 20_000 }).toBe(1);
      expect(await refusal.innerText()).toMatch(/maxTriangles/);
      expect(await panel.locator('input[data-path="opts.maxTriangles"]').getAttribute('aria-invalid')).toBe('true');
      expect(await state.innerText()).toBe(TEXT.toolPanel.noPreview);
      const use = refusal.locator('button[data-action="use"]');
      expect(await use.innerText()).toBe(TEXT.toolPanel.use(String(named)));
      await use.click();
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toBe(footText);
      expect(await panel.locator('input[data-path="opts.maxTriangles"]').inputValue()).toBe(String(named));
      expect(await panel.locator('[data-role="refusal"]').count()).toBe(0);

      // Apply → one step, Undo Subdivide, and the panel closes
      await apply.click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 20_000 }).toBe(TEXT.menu.undoThis(TEXT.hullTools.subdivideParts));
      // The step can show a moment before the panel closes
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      expect(await subdivide.getAttribute('aria-pressed')).toBe('false');
      let d = await savedDesign(win, path);
      expect(api.designTriangleCount(d)).toBe(after);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);

      // Typed text, then Apply with no Enter or Tab: Apply commits the text and previews it first. maxTriangles 10 →
      // core's refusal under the field, no step, the panel open; Levels 2 → the step makes two levels.
      await subdivide.click();
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toBe(footText);
      await panel.locator('details.more summary').click();
      await panel.locator('input[data-path="opts.maxTriangles"]').fill('10');
      await apply.click();
      await expect.poll(() => refusal.count(), { timeout: 20_000 }).toBe(1);
      expect(await panel.count()).toBe(1);
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);
      await panel.locator('input[data-path="opts.maxTriangles"]').fill('');
      await panel.locator('input[data-path="opts.maxTriangles"]').press('Enter');
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toBe(footText);
      await panel.locator('input[data-path="opts.levels"]').fill('2');
      await apply.click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 20_000 }).toBe(TEXT.menu.undoThis(TEXT.hullTools.subdivideParts));
      // The step can show a moment before the panel closes
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      d = await savedDesign(win, path);
      expect(api.designTriangleCount(d)).toBe(api.designTriangleCount(api.applyEdit(start, api.subdivideParts([id], { levels: 2 })).design));
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);

      // Enter, then Apply at once (inside the debounce): the click flushes the preview, and the step makes three levels
      await subdivide.click();
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toBe(footText);
      await panel.locator('details.more summary').click();
      await panel.locator('input[data-path="opts.levels"]').fill('3');
      await panel.locator('input[data-path="opts.levels"]').press('Enter');
      await apply.click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 20_000 }).toBe(TEXT.menu.undoThis(TEXT.hullTools.subdivideParts));
      // The step can show a moment before the panel closes
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      d = await savedDesign(win, path);
      expect(api.designTriangleCount(d)).toBe(api.designTriangleCount(api.applyEdit(start, api.subdivideParts([id], { levels: 3 })).design));
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);

      // Shift+Space lists Subdivide after Loft; Esc closes the menu
      await win.mouse.move(...mid);
      await nextFrame(win);
      await win.keyboard.press('Shift+Space');
      await expect.poll(() => win.locator('#view .floating-menu button[data-id="hull.subdivideParts"]').count(), { timeout: 10_000 }).toBe(1);
      await win.keyboard.press('Escape');
      // A right click → the Object menu's Hull tools… → the list at the same place → Subdivide opens the panel; Esc closes it
      await win.mouse.click(...mid, { button: 'right' });
      await win.locator('.floating-menu button[data-id="tool.hull"]').click();
      await expect.poll(() => win.locator('.floating-menu .fm-title').innerText(), { timeout: 10_000 }).toBe(TEXT.menu.tools);
      await win.locator('.floating-menu button[data-id="hull.subdivideParts"]').click();
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(1);
      await win.mouse.move(...mid);
      await win.keyboard.press('Escape');
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);

      // Object › Hull tools › Subdivide in the app menu opens the same panel; Cancel → no step, the part drawn as before
      await win.locator('#model-right').hover();
      await nextFrame(win);
      const drawn = await win.locator('#view canvas').screenshot();
      await expect.poll(() => menuClick([TEXT.menu.tools, TEXT.hullTools.subdivideParts]), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(1);
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toBe(footText);
      // the preview is drawn in the view: the new edges show
      await nextFrame(win);
      expect(apart(drawn, await win.locator('#view canvas').screenshot())).toBeGreaterThan(0);
      await panel.locator('button[data-action="cancel"]').click();
      expect(await panel.count()).toBe(0);
      await nextFrame(win);
      // the same picture, but for a few pixels of the grid's antialiasing a shade apart
      expect(apart(drawn, await win.locator('#view canvas').screenshot()), 'pixels more than a shade apart after Cancel').toBe(0);
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);
      d = await savedDesign(win, path).catch(() => api.loadDesign(readFileSync(path)));
      expect(api.designTriangleCount(d)).toBe(before);
    } finally {
      await cleanUp(killApp);
    }
  });

  it('a picked row follows the selection while Pick in view is on, says why it is empty, and stops on a second click', async () => {
    const path = join(dir, 'PickRows.SoH');
    const two = api.applyEdits(api.newDesign('spacecraft', 'Two boxes'), [
      api.addPartOfType('Hull', { faces: api.box([-12, -4, -4], [-4, 4, 4]) }),
      api.addPartOfType('Hull', { faces: api.box([4, -4, -4], [12, 4, 4]) }),
    ]).design;
    writeFileSync(path, api.saveDesign(two));
    app = await launch({
      args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      const view = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.move(Math.round(view.x + view.width / 2), Math.round(view.y + view.height / 2));
      await win.keyboard.press('a');
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain('2 parts');

      // Subdivide opens with both parts; Pick in view starts unpressed
      await win.locator('#model-shelf #shelf-hull button[data-tool="subdivideParts"]').click();
      const panel = win.locator('#tool-panel');
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(1);
      const words = panel.locator('.prop[data-path="ids"] .words');
      const pick = panel.locator('.prop[data-path="ids"] button[data-action="pick"]');
      expect(await words.innerText()).toBe(TEXT.toolPanel.parts(2));
      expect(await pick.getAttribute('aria-pressed')).toBe('false');

      // On: clearing the selection empties the row and says why under it; selecting again fills it
      await pick.click();
      expect(await pick.getAttribute('aria-pressed')).toBe('true');
      await win.mouse.move(Math.round(view.x + view.width / 2), Math.round(view.y + view.height / 2));
      await win.keyboard.press('Alt+a');
      await expect.poll(() => words.innerText(), { timeout: 10_000 }).toBe(TEXT.toolPanel.nothingPicked);
      expect(await panel.locator('[data-role="pick"]').innerText()).toBe(TEXT.toolPanel.pickRefused.noPart);
      await win.keyboard.press('a');
      await expect.poll(() => words.innerText(), { timeout: 10_000 }).toBe(TEXT.toolPanel.parts(2));
      expect(await panel.locator('[data-role="pick"]').count()).toBe(0);
      await expect.poll(() => panel.locator('[data-role="state"]').innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);

      // Off: the row keeps what it holds whatever the selection does
      await pick.click();
      expect(await panel.locator('.prop[data-path="ids"] button[data-action="pick"]').getAttribute('aria-pressed')).toBe('false');
      await win.keyboard.press('Alt+a');
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toBe(TEXT.status.nothingSelected);
      expect(await words.innerText()).toBe(TEXT.toolPanel.parts(2));
    } finally {
      await cleanUp(killApp);
    }
  });
  it('slice, cut and plates by hand: a line drawn across the part, the gizmo dragged and put back, a part as the cutter, two plates clicked on', async () => {
    const path = join(dir, 'SliceCutPlates.SoH');
    // Hull #1 a 10 ft box; Hull #2 a bar through it near its +x side, standing out above and below
    const start = api.applyEdits(api.newDesign('spacecraft', 'Box and bar'), [
      api.addPartOfType('Hull', { faces: api.box([-5, -5, -5], [5, 5, 5]) }),
      api.addPartOfType('Hull', { faces: api.box([2, -1, -10], [4, 1, 10]) }),
    ]).design;
    writeFileSync(path, api.saveDesign(start));
    const allFaces = start.parts.flatMap((p) => p.faces as api.Face[]);
    const xsOf = (d: api.Design, id: number): number[] => api.getPart(d, id)!.faces.flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[0])));
    app = await launch({
      args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await reportRenderPath(win);
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      await win.keyboard.press('Numpad7');
      const at = await rightViewProjector(win, allFaces, 'top');
      const status = (): Promise<string> => win.locator('#status-message').innerText();
      const panel = win.locator('#tool-panel');
      const state = panel.locator('[data-role="state"]');
      const apply = panel.locator('button[data-action="apply"]');
      const shelf = (op: string) => win.locator(`#model-shelf #shelf-hull button[data-tool="${op}"]`);
      const drag = async (from: readonly number[], to: readonly number[], during?: () => Promise<void>): Promise<void> => {
        await win.mouse.move(from[0]!, from[1]!);
        await win.mouse.down();
        await win.mouse.move((from[0]! + to[0]!) / 2, (from[1]! + to[1]!) / 2, { steps: 4 });
        await win.mouse.move(to[0]!, to[1]!, { steps: 4 });
        await nextFrame(win);
        await during?.();
        await win.mouse.up();
      };
      // Hull #1 picked by a click on its top, away from the bar
      await win.mouse.click(...at([-3, -3, 5]));
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toBe(await named(win, 1));
      await expect.poll(() => win.locator('#status-budget').evaluate((el) => el.classList.contains('updating')), { timeout: 30_000 }).toBe(false);

      // ---- Slice: it opens waiting for a line, the status bar says what to do, the gizmo on the box's middle
      for (const op of ['slicePart', 'cutPart', 'addPlates']) expect(await shelf(op).isVisible()).toBe(true);
      await shelf('slicePart').click();
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(1);
      expect(await status()).toBe(TEXT.toolPanel.hints.slicePart);
      const place = panel.locator('input[data-path="plane.place"]');
      const line = panel.locator('button[data-action="line"]');
      const stands = panel.locator('.seg[data-path="plane#way"] button[aria-pressed="true"]');
      expect(await line.getAttribute('aria-pressed')).toBe('true');
      expect(await place.inputValue()).toBe('0.00');
      expect(await stands.innerText()).toBe(TEXT.toolPanel.handles.across);
      // One set of handles: Move's are off while the panel is open
      expect(await viewData(win, 'handles')).toBeUndefined();
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);

      // The preview's extent (data-preview-box): the trim keeps the box's -y half, so it ends at y = 0
      const extent = async (): Promise<number[][] | null> => JSON.parse((await viewData(win, 'previewBox')) ?? 'null');
      await expect.poll(extent, { timeout: 20_000 }).toEqual([[-5, -5, -5], [5, 0, 5]]);
      const kept = await viewData(win, 'previewBox');
      const endsAtY = async (): Promise<number | undefined> => (await extent())?.[1]?.[1];

      // The gizmo's arrow (+y, the plane's normal) dragged 2 ft: the preview follows mid-drag; Esc puts the plane back,
      // and the preview with it, with no undo step
      await drag(at([0, 4, 0]), at([0, 6, 0]), async () => {
        expect(await place.inputValue()).toMatch(/^0\.6\d$/);
        expect(await win.locator('#view .drag-number').innerText()).toBe(`${await place.inputValue()} m`);
        await expect.poll(endsAtY, { timeout: 20_000 }).toBeGreaterThan(1.5);
        expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);
        await win.keyboard.press('Escape');
        await nextFrame(win);
        expect(await place.inputValue()).toBe('0.00');
        await expect.poll(() => viewData(win, 'previewBox'), { timeout: 20_000 }).toBe(kept);
      });
      expect(await panel.count()).toBe(1);
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);
      expect(await viewData(win, 'previewBox')).toBe(kept);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      // Dragged again and let go: the row and the preview follow, no undo step
      await drag(at([0, 4, 0]), at([0, 6, 0]));
      await expect.poll(() => place.inputValue(), { timeout: 10_000 }).toMatch(/^0\.6\d$/);
      await expect.poll(endsAtY, { timeout: 20_000 }).toBeGreaterThan(1.5);
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);

      // A line drawn across the box at x = 1 sets the plane along it; the drag selects nothing and starts no move
      const a = at([1, -9, 5]);
      const b = at([1, 9, 5]);
      await drag(a, b);
      await expect.poll(() => place.inputValue(), { timeout: 10_000 }).toMatch(/^-?0\.30$/);
      expect(await stands.innerText()).toBe(TEXT.toolPanel.handles.along);
      expect(await line.getAttribute('aria-pressed')).toBe('false');
      expect(await win.locator('#status-selection').innerText()).toBe(await named(win, 1));
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);
      // The normal points left of the line as drawn on screen, and a trim takes that side away
      const left = [b[1] - a[1], -(b[0] - a[0])];
      const xOnScreen = [at([5, 0, 5])[0] - at([0, 0, 5])[0], at([5, 0, 5])[1] - at([0, 0, 5])[1]];
      const removesPlusX = left[0]! * xOnScreen[0]! + left[1]! * xOnScreen[1]! > 0;
      await apply.click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 20_000 }).toBe(TEXT.menu.undoThis(TEXT.hullTools.slicePart));
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      let d = await savedDesign(win, path);
      const xs = xsOf(d, 1);
      if (removesPlusX) expect([Math.min(...xs), Math.max(...xs)].map((x) => Number(x.toFixed(1)))).toEqual([-5, 1]);
      else expect([Math.min(...xs), Math.max(...xs)].map((x) => Number(x.toFixed(1)))).toEqual([1, 5]);
      expect(api.getPart(d, 1)!.faces.length).toBe(6);
      expect(api.staleNormalCorners(api.getPart(d, 1)!.faces)).toBe(0);
      // One step: a single undo takes it back
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);

      // ---- Cut, opened on the box alone: the cutter starts as a shape. Then as the hint says, with the panel open, the
      // bar picked and the box Shift+clicked: the rows follow, the box is the part cut and the bar the cutter; a hole
      await win.mouse.click(...at([-3, -3, 5]));
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toBe(await named(win, 1));
      await shelf('cutPart').click();
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(1);
      expect(await status()).toBe(TEXT.toolPanel.hints.cutPart);
      const cutForm = (): Promise<string | null> => panel.locator('.seg[data-path="cutter#form"] button[aria-pressed="true"]').getAttribute('data-value');
      const cutWords = (row: 'id' | 'cutter'): Promise<string> => panel.locator(`.prop[data-path="${row}"] .words`).innerText();
      expect(await cutForm()).toBe('1');
      expect(await cutWords('id')).toBe(await named(win, 1));
      // Each row of the shape says what it is: the cutter's shape, and its center, on the box's top
      const nameOf = (key: string): Promise<string> => panel.locator(`.prop[data-path="${key}"] > .name`).innerText();
      expect(await nameOf('cutter.profile#shape')).toBe(TEXT.toolPanel.section.cutter);
      expect(await nameOf('cutter.frame')).toBe('Center');
      expect(await panel.locator('.prop[data-path="cutter.frame"] .words').innerText()).toBe('0, 0, 1.52 m');
      // The bar's top clicked: the arrows of Move, which ran toward it, are off while the panel is open.
      const onBar = at([3, -0.8, 10]);
      expect(await viewData(win, 'handles')).toBeUndefined();
      await win.mouse.click(...onBar);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toBe(await named(win, 2));
      // The bar is now the part cut, so the shape's gizmo sits on its top (center 3, 0, 10), its rings 0.4 of the gizmo's
      // size (0.75 of the bar's diagonal) round it. Seen from above they are two lines across its middle, one of which runs over the box, and the box is Shift+clicked on
      // that itself: a Shift press on the gizmo that stays in place selects what is under it (the gizmo ignored).
      const ringX = 3 - 0.4 * 0.75 * Math.hypot(2, 2, 20);
      await win.keyboard.down('Shift');
      await win.mouse.click(...at([ringX, 0, 10]));
      await win.keyboard.up('Shift');
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toBe(TEXT.status.selected(2, await named(win, 1)));
      await expect.poll(cutForm, { timeout: 10_000 }).toBe('0');
      expect(await cutWords('id')).toBe(await named(win, 1));
      expect(await cutWords('cutter')).toBe(await named(win, 2));
      await panel.locator('select[data-path="opts.mode"]').selectOption('1');
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);
      await apply.click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 20_000 }).toBe(TEXT.menu.undoThis(TEXT.hullTools.cutPart));
      d = await savedDesign(win, path);
      const holed = api.applyEdit(start, api.cutPart(1, { part: 2 }, { mode: 'hole' })).design;
      expect(api.getPart(d, 1)!.faces.length).toBe(api.getPart(holed, 1)!.faces.length);
      expect(api.getPart(d, 1)!.faces.length).toBeGreaterThan(6);
      expect(api.staleNormalCorners(api.getPart(d, 1)!.faces)).toBe(0);
      expect(api.getPart(d, 2)).not.toBeNull(); // a hole keeps its cutter
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);

      // ---- Plates: on the box alone; nothing to make until a click, then one plate per click on its top
      await win.mouse.click(...at([-3, -3, 5]));
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toBe(await named(win, 1));
      await shelf('addPlates').click();
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(1);
      expect(await status()).toBe(TEXT.toolPanel.hints.addPlates);
      // The hint shows as a note, not a refusal, and Apply stays off until a plate is placed
      expect(await panel.locator('.msg.note[data-role="idle"]').innerText()).toBe(TEXT.toolPanel.hints.addPlates);
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toBe(TEXT.toolPanel.noPreview);
      expect(await panel.locator('.msg.problem').count()).toBe(0);
      expect(await apply.isDisabled()).toBe(true);
      await win.mouse.click(...at([-3, -3, 5]));
      await expect.poll(() => panel.locator('.plate').count(), { timeout: 10_000 }).toBe(1);
      expect(await panel.locator('[data-role="idle"]').count()).toBe(0);
      expect(await nameOf('plates.0.outline#shape')).toBe(TEXT.toolPanel.section.plate);
      expect(await nameOf('plates.0.frame')).toBe('Center');
      expect(await panel.locator('.prop[data-path="plates.0.frame"] .words').innerText()).toBe('-0.91, -0.91, 1.52 m');
      await win.mouse.click(...at([-2, 3, 5]));
      await expect.poll(() => panel.locator('.plate').count(), { timeout: 10_000 }).toBe(2);
      expect(await panel.locator('.plate[data-plate="1"] .caption span').innerText()).toBe(TEXT.toolPanel.plate(2));
      // A click on the first plate picks its row (highlighted and focused) and stacks no third plate on it
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);
      await win.mouse.click(...at([-3, -3, 5]));
      await expect.poll(() => panel.locator('.plate[data-plate="0"]').getAttribute('aria-current'), { timeout: 10_000 }).toBe('true');
      expect(await panel.locator('.plate').count()).toBe(2);
      expect(await panel.locator('.plate.current').count()).toBe(1);
      expect(await win.evaluate(() => (document.activeElement as HTMLElement | null)?.dataset.plate)).toBe('0');
      // The clicks added plates; they selected nothing else
      expect(await win.locator('#status-selection').innerText()).toBe(await named(win, 1));
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);
      await apply.click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 20_000 }).toBe(TEXT.menu.undoThis(TEXT.hullTools.addPlates));
      d = await savedDesign(win, path);
      const added = d.parts.filter((p) => p.id !== 1 && p.id !== 2);
      expect(added.length).toBe(1);
      const plates = api.getPart(d, added[0]!.id)!.faces;
      // Two closed shells, as core makes the plates these clicks make, standing on the top
      const top = api.getPart(start, 1)!.faces.find((f) => f.tris.every((t) => t.every((c) => c.pos[2] === 5)))!;
      const made = ([[-3, -3, 5], [-2, 3, 5]] as api.Vec3[]).map((q) => plateAt(top, q, { min: [-5, -5, -5], max: [5, 5, 5] }));
      const madeFaces = api.applyEdit(start, api.addPlates(1, made)).design.parts.find((p) => p.id > 2)!.faces.length;
      expect(plates.length).toBe(madeFaces);
      expect(api.staleNormalCorners(plates)).toBe(0);
      expect(api.getPart(d, 1)!.faces.length).toBe(6);
      const zs = plates.flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[2])));
      expect(Math.max(...zs)).toBeGreaterThan(5);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);

      // Shift+Space lists the three; edit mode keeps Slice alone on the shelf
      const box = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
      await nextFrame(win);
      await win.keyboard.press('Shift+Space');
      for (const op of ['slicePart', 'cutPart', 'addPlates']) {
        await expect.poll(() => win.locator(`#view .floating-menu button[data-id="hull.${op}"]`).count(), { timeout: 10_000 }).toBe(1);
      }
      await win.keyboard.press('Escape');
      await win.keyboard.press('Tab');
      await expect.poll(() => shelf('cutPart').isVisible(), { timeout: 10_000 }).toBe(false);
      expect(await shelf('slicePart').isVisible()).toBe(true);
      await win.keyboard.press('Tab');
    } finally {
      await cleanUp(killApp);
    }
  });
  it('loop cut, push-pull, bevel and inset by hand: Ctrl+R hovers and clicks a loop, Push-pull drags the faces out, Ctrl+B too wide and its Use, Mesh › Hull tools › Inset', async () => {
    const path = join(dir, 'MeshTools.SoH');
    // Hull #1 the open tube (16 faces round, y 0 to 20, 5 ft round); Hull #2 a 4 ft box beside it
    const start = api.applyEdits(api.newDesign('spacecraft', 'Tube and box'), [
      api.addSectionLoft(TUBE),
      api.addPartOfType('Hull', { faces: api.box([8, 8, -2], [12, 12, 2]) }),
    ]).design;
    writeFileSync(path, api.saveDesign(start));
    const allFaces = start.parts.flatMap((p) => p.faces as api.Face[]);
    app = await launch({
      args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await reportRenderPath(win);
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      await win.keyboard.press('Numpad7');
      const at = await rightViewProjector(win, allFaces, 'top');
      const canvas = (await win.locator('#view canvas').boundingBox())!;
      const panel = win.locator('#tool-panel');
      const state = panel.locator('[data-role="state"]');
      const apply = panel.locator('button[data-action="apply"]');
      const status = (): Promise<string> => win.locator('#status-message').innerText();
      const picked = async (): Promise<number | undefined> => (await editState(win))?.picked;
      const data = (name: string): Promise<string | undefined> => win.evaluate((n) => document.getElementById('view')?.dataset[n], name);
      const applied = async (op: keyof typeof TEXT.hullTools): Promise<void> => {
        await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);
        await apply.click();
        await expect.poll(() => undoLabelOf(app!), { timeout: 20_000 }).toBe(TEXT.menu.undoThis(TEXT.hullTools[op]));
        await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      };
      const menuClick = (labels: string[]): Promise<string> =>
        app!.evaluate(({ Menu }, labels) => {
          let items = Menu.getApplicationMenu()?.items;
          let item: Electron.MenuItem | undefined;
          for (const l of labels) {
            item = items?.find((i) => i.label === l);
            items = item?.submenu?.items;
          }
          if (!item) return 'none';
          if (!item.enabled) return 'grayed';
          (item.click as () => void)();
          return 'clicked';
        }, labels);

      // The tube in edit mode
      await win.mouse.click(...at([0, 10, 4.9]));
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toBe(await named(win, 1));
      await expect.poll(() => win.locator('#status-budget').evaluate((el) => el.classList.contains('updating')), { timeout: 30_000 }).toBe(false);
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.part, { timeout: 10_000 }).toBe(1);

      // ---- Ctrl+R: Loop cut opens waiting for an edge, saying what to do, with nothing to apply
      await win.keyboard.press('Control+R');
      await expect.poll(() => panel.getAttribute('data-tool'), { timeout: 10_000 }).toBe('loopCut');
      expect(await status()).toBe(TEXT.toolPanel.hints.loopCut);
      expect(await panel.locator('[data-role="idle"]').innerText()).toBe(TEXT.toolPanel.hints.loopCut);
      await expect.poll(() => apply.isDisabled(), { timeout: 10_000 }).toBe(true);
      // Hovering the top face beside its long edge at x = 0.975: the loop round the tube is drawn, 16 lines
      const onRail = at([0.85, 5, 4.9]);
      await win.mouse.move(onRail[0] - 20, onRail[1]);
      await win.mouse.move(...onRail, { steps: 3 });
      await expect.poll(() => data('loopCut'), { timeout: 10_000 }).toBe('16');
      // The wheel over it: two loops, then back to one; the count shows in the panel (the view doesn't zoom, so the
      // click below still lands on the edge)
      await win.mouse.wheel(0, -100);
      await expect.poll(() => data('loopCut'), { timeout: 10_000 }).toBe('32');
      await expect.poll(() => panel.locator('input[data-path="opts.count"]').inputValue(), { timeout: 10_000 }).toBe('2');
      await win.mouse.wheel(0, 100);
      await expect.poll(() => data('loopCut'), { timeout: 10_000 }).toBe('16');
      expect(await panel.locator('input[data-path="opts.count"]').inputValue()).toBe('1');
      // A click takes the edge: the preview, then Apply is one step
      await win.mouse.click(...onRail);
      await expect.poll(() => panel.locator('.prop[data-path="edge"] .words').innerText(), { timeout: 10_000 }).toBe(TEXT.toolPanel.picked(1, 'edge'));
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      await applied('loopCut');
      await win.keyboard.press('Control+S');
      await expect.poll(() => api.getPart(api.loadDesign(readFileSync(path)), 1)?.faces.length, { timeout: 10_000 }).toBe(32);

      // ---- Push-pull on two faces of the top, one each side of the new loop: a drag sets the distance live, one preview at the release
      await win.mouse.move(canvas.x + 20, canvas.y + 20);
      await win.keyboard.press('3');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
      await win.mouse.click(...at([0, 5, 4.9]));
      await win.keyboard.down('Shift');
      await win.mouse.click(...at([0, 15, 4.9]));
      await win.keyboard.up('Shift');
      await expect.poll(picked, { timeout: 10_000 }).toBe(2);
      await expect.poll(() => menuClick([TEXT.menu.tools, TEXT.hullTools.pushPull]), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => panel.getAttribute('data-tool'), { timeout: 10_000 }).toBe('pushPull');
      expect(await panel.locator('.prop[data-path="region"] .words').innerText()).toBe(TEXT.toolPanel.picked(2, 'face'));
      // A click picks one face while the panel is open: the Faces row and the arrow follow. Chosen again it leaves the distance as it is
      const kept = await panel.locator('input[data-path="opts.distance"]').inputValue();
      await win.mouse.click(...at([0, 5, 4.9]));
      await expect.poll(picked, { timeout: 10_000 }).toBe(1);
      await expect.poll(() => panel.locator('.prop[data-path="region"] .words').innerText(), { timeout: 10_000 }).toBe(TEXT.toolPanel.picked(1, 'face'));
      await expect.poll(() => menuClick([TEXT.menu.tools, TEXT.hullTools.pushPull]), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => panel.locator('.prop[data-path="region"] .words').innerText(), { timeout: 10_000 }).toBe(TEXT.toolPanel.picked(1, 'face'));
      expect(await panel.locator('input[data-path="opts.distance"]').inputValue()).toBe(kept);
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);
      await expect.poll(() => data('previewBox'), { timeout: 20_000 }).toBeDefined();
      const before = await data('previewBox');
      const distance = panel.locator('input[data-path="opts.distance"]');
      const typed = await distance.inputValue();
      // Seen from above the faces face the viewer, so the drag goes up the screen
      const from: [number, number] = [canvas.x + 60, canvas.y + canvas.height - 60];
      await win.mouse.move(...from);
      await win.mouse.down();
      await win.mouse.move(from[0], from[1] - 40, { steps: 4 });
      await win.mouse.move(from[0], from[1] - 80, { steps: 4 });
      await nextFrame(win);
      await expect.poll(() => distance.inputValue(), { timeout: 10_000 }).not.toBe(typed);
      const live = await distance.inputValue();
      expect(Number(live)).toBeGreaterThan(Number(typed));
      // The number stands at the pointer, no dashed guide beside the arrow, and the part shows the pull before it is let go
      expect(await win.locator('#view .drag-number').innerText()).toBe(`${live} m`);
      expect(await win.locator('#view .draw-line').count()).toBe(0);
      await expect.poll(() => data('previewBox'), { timeout: 20_000 }).not.toBe(before);
      await expect.poll(async () => (JSON.parse((await data('previewBox')) ?? before!) as number[][])[1]![2]!, { timeout: 20_000 }).toBeGreaterThan((JSON.parse(before!) as number[][])[1]![2]!);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undoThis(TEXT.hullTools.loopCut));
      // Let go, it is the step, and the panel stays open and changes that step
      await win.mouse.up();
      await expect.poll(() => undoLabelOf(app!), { timeout: 20_000 }).toBe(TEXT.menu.undoThis(TEXT.hullTools.pushPull));
      await expect.poll(() => panel.locator('[data-role="made"]').count(), { timeout: 10_000 }).toBe(1);
      expect(await distance.inputValue()).toBe(live);
      expect(await win.locator('#view .drag-number').isVisible()).toBe(false);
      await expect.poll(picked, { timeout: 10_000 }).toBe(1); // the pulled face
      await distance.fill('0.5');
      await distance.press('Enter');
      const topOf = (): number => Math.max(...(api.getPart(api.loadDesign(readFileSync(path)), 1)?.faces ?? []).flatMap((f) => (f as api.Face).tris.flatMap((t) => t.map((c) => c.pos[2]))));
      const flatTop = Math.max(...(api.getPart(start, 1)!.faces as api.Face[]).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[2]))));
      await expect.poll(async () => {
        await win.keyboard.press('Control+S');
        return Math.abs(topOf() - flatTop - 0.5 / 0.3048) < 1e-3;
      }, { timeout: 20_000 }).toBe(true);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undoThis(TEXT.hullTools.pushPull));
      await win.mouse.move(canvas.x + 20, canvas.y + 20);
      await win.keyboard.press('Escape');
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);

      // ---- Ctrl+B on one top edge of the box, far too wide: core's refusal under Width with the width that fits
      await win.mouse.move(canvas.x + 20, canvas.y + 20);
      await win.keyboard.press('Tab');
      await win.mouse.click(...at([10, 10, 2]));
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toBe(await named(win, 2));
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.part, { timeout: 10_000 }).toBe(2);
      await win.keyboard.press('2');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('edges');
      await win.mouse.click(...at([10, 12, 2]));
      await expect.poll(picked, { timeout: 10_000 }).toBe(1);
      await win.keyboard.press('Control+B');
      await expect.poll(() => panel.getAttribute('data-tool'), { timeout: 10_000 }).toBe('bevelEdges');
      expect(await panel.locator('.prop[data-path="edges.edges"] .words').innerText()).toBe(TEXT.toolPanel.picked(1, 'edge'));
      const width = panel.locator('input[data-path="opts.width"]');
      await width.fill('100 m');
      await width.press('Enter');
      const refusal = panel.locator('.prop[data-path="opts.width"] + [data-role="refusal"]');
      await expect.poll(() => refusal.count(), { timeout: 20_000 }).toBe(1);
      const use = refusal.locator('button[data-action="use"]');
      expect(await use.innerText()).toMatch(/^Use [\d.]+ m$/);
      await use.click();
      await expect.poll(() => refusal.count(), { timeout: 20_000 }).toBe(0);
      await applied('bevelEdges');

      // ---- Mesh › Hull tools › Inset on the box's top face: the panel opens with the face filled in
      await win.keyboard.press('3');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
      await win.mouse.click(...at([10, 10, 2]));
      await expect.poll(picked, { timeout: 10_000 }).toBe(1);
      await expect.poll(() => menuClick([TEXT.menu.tools, TEXT.hullTools.inset]), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => panel.getAttribute('data-tool'), { timeout: 10_000 }).toBe('inset');
      expect(await panel.locator('.prop[data-path="region"] .words').innerText()).toBe(TEXT.toolPanel.picked(1, 'face'));
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);
      await win.mouse.move(canvas.x + 20, canvas.y + 20);
      await win.keyboard.press('Escape');
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undoThis(TEXT.hullTools.bevelEdges));
    } finally {
      await cleanUp(killApp);
    }
  });

  it('deform, fillet and array by hand: a taper on a loft with its end mark dragged, the fillet rows from the selection, six copies of a box round the ship', async () => {
    const path = join(dir, 'DeformArray.SoH');
    // Hull #1 the open tube (y 0 to 20, 5 ft round); Hull #2 a 4 ft box beside it
    const start = api.applyEdits(api.newDesign('spacecraft', 'Tube and box'), [
      api.addSectionLoft(TUBE),
      api.addPartOfType('Hull', { faces: api.box([8, 8, -2], [12, 12, 2]) }),
    ]).design;
    writeFileSync(path, api.saveDesign(start));
    const allFaces = start.parts.flatMap((p) => p.faces as api.Face[]);
    app = await launch({
      args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await reportRenderPath(win);
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      await win.keyboard.press('Numpad7');
      const at = await rightViewProjector(win, allFaces, 'top');
      const panel = win.locator('#tool-panel');
      const state = panel.locator('[data-role="state"]');
      const apply = panel.locator('button[data-action="apply"]');
      const data = (name: string): Promise<string | undefined> => win.evaluate((n) => document.getElementById('view')?.dataset[n], name);
      const applied = async (op: keyof typeof TEXT.hullTools): Promise<void> => {
        await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);
        await apply.click();
        await expect.poll(() => undoLabelOf(app!), { timeout: 20_000 }).toBe(TEXT.menu.undoThis(TEXT.hullTools[op]));
        await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      };
      /** Saved, once the file on disk shows `done`. */
      const saved = async (done: (d: api.Design) => boolean): Promise<api.Design> => {
        await win.keyboard.press('Control+S');
        const read = (): api.Design | null => {
          try {
            return api.loadDesign(readFileSync(path));
          } catch {
            return null;
          }
        };
        await expect.poll(() => { const d = read(); return d !== null && done(d); }, { timeout: 10_000 }).toBe(true);
        return read()!;
      };
      const xAt = (faces: readonly api.Face[], y: number): number =>
        Math.max(...faces.flatMap((f) => f.tris.flatMap((t) => t.filter((c) => Math.abs(c.pos[1] - y) < 1e-3).map((c) => Math.abs(c.pos[0])))));

      // ---- Deform on the tube: it opens tapering to half along y, through the tube's middle, from end to end
      await win.mouse.click(...at([0, 10, 4.9]));
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toBe(await named(win, 1));
      await win.locator('#model-shelf #shelf-hull button[data-tool="deformPart"]').click();
      await expect.poll(() => panel.getAttribute('data-tool'), { timeout: 10_000 }).toBe('deformPart');
      expect(await panel.locator('.prop[data-path="range.axis"] .words').innerText()).toMatch(/^Through 0, /);
      expect(await panel.locator('.prop[data-path="range.axis"] button[aria-pressed="true"]').innerText()).toBe('Y');
      expect(await panel.locator('.prop[data-path="range.through"]').count()).toBe(0); // folded into the axis row
      const from = panel.locator('input[data-path="range.from"]');
      const to = panel.locator('input[data-path="range.to"]');
      const units = (await panel.locator('.prop[data-path="range.to"] .unit').innerText()).trim();
      const ft = (shown: string): number => Number(shown) * (units === 'm' ? 1 / 0.3048 : 1);
      expect(ft(await from.inputValue())).toBeCloseTo(-10, 1);
      expect(ft(await to.inputValue())).toBeCloseTo(10, 1);
      expect(await panel.locator('input[data-path="deform.taper.scale"]').inputValue()).toBe('0.5');
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);
      await expect.poll(() => data('previewBox'), { timeout: 20_000 }).toBeDefined();
      // The to mark, at the tube's far end on the axis, dragged 5 ft back toward the middle: To follows as it moves
      const mark = at([0, 20, 0]);
      const back = at([0, 15, 0]);
      await win.mouse.move(...mark);
      await win.mouse.down();
      await win.mouse.move(mark[0], (mark[1] + back[1]) / 2, { steps: 4 });
      await win.mouse.move(...back, { steps: 4 });
      await nextFrame(win);
      await expect.poll(async () => ft(await to.inputValue()), { timeout: 10_000 }).toBeCloseTo(5, 0);
      await win.mouse.up();
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo); // a drag sets the row; it makes no step
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);
      await applied('deformPart');
      const round = xAt(start.parts[0]!.faces as api.Face[], 0);
      const tapered = api.getPart(await saved((d) => xAt(api.getPart(d, 1)!.faces as api.Face[], 20) < 0.75 * round), 1)!.faces as api.Face[];
      expect(xAt(tapered, 0)).toBeCloseTo(round, 3);
      // Full from 5 ft past the middle on: half as wide at y = 15 and at the far end
      expect(xAt(tapered, 20)).toBeCloseTo(round / 2, 1);
      expect(api.staleNormalCorners(tapered)).toBe(0);

      // ---- Fillet's rows follow the selection: opened on the box, it is first and the second row is empty; the tube
      // clicked alone is first, and the second row says why it is empty; the box Shift+clicked then makes the box first
      // (it keeps the result) and the tube second
      await win.mouse.click(...at([10, 10, 2]));
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toBe(await named(win, 2));
      await win.locator('#model-shelf #shelf-hull button[data-tool="filletParts"]').click();
      await expect.poll(() => panel.getAttribute('data-tool'), { timeout: 10_000 }).toBe('filletParts');
      const first = panel.locator('.prop[data-path="a"] .words');
      const second = panel.locator('.prop[data-path="b"] .words');
      expect(await first.innerText()).toBe(await named(win, 2));
      expect(await second.innerText()).toBe(TEXT.toolPanel.nothingPicked);
      await win.mouse.click(...at([0, 10, 4.9]));
      await expect.poll(() => first.innerText(), { timeout: 10_000 }).toBe(await named(win, 1));
      expect(await panel.locator('.prop[data-path="b"] + [data-role="pick"]').innerText()).toBe(TEXT.toolPanel.pickRefused.noSecond);
      await win.keyboard.down('Shift');
      await win.mouse.click(...at([10, 10, 2]));
      await win.keyboard.up('Shift');
      await expect.poll(() => second.innerText(), { timeout: 10_000 }).toBe(await named(win, 1));
      expect(await first.innerText()).toBe(await named(win, 2));
      await panel.locator('button[data-action="cancel"]').click();
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);

      // ---- Array on the box: Radial, six round y through the origin, into new parts
      await win.mouse.click(...at([10, 10, 2]));
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toBe(await named(win, 2));
      await win.locator('#model-shelf #shelf-hull button[data-tool="arrayPart"]').click();
      await expect.poll(() => panel.getAttribute('data-tool'), { timeout: 10_000 }).toBe('arrayPart');
      // Line first, its step shown by the gizmo's arrow; then Radial
      expect(await panel.locator('input[data-path="spec.line.step.1"]').inputValue()).not.toBe('0');
      await panel.locator('.prop[data-path="spec"] button[data-value="1"]').click();
      expect(await panel.locator('.prop[data-path="spec.radial.axis"] .words').innerText()).toMatch(/^Through 0, 0, 0 /);
      expect(await panel.locator('.prop[data-path="spec.radial.axis"] button[aria-pressed="true"]').innerText()).toBe('Y');
      const count = panel.locator('input[data-path="spec.radial.count"]');
      await count.fill('6');
      await count.press('Enter');
      await panel.locator('.prop[data-path="opts.into"] button[data-value="0"]').click();
      await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);
      expect(await panel.locator('.prop[data-path="opts.into"] button[aria-pressed="true"]').innerText()).toBe('Parts');
      await applied('arrayPart');
      const arrayed = await saved((d) => d.parts.length > 2);
      expect(arrayed.parts.length).toBe(7);
      // Six boxes in all, the first the box itself, each a sixth of a turn round y from the one before
      const boxes = arrayed.parts.filter((p) => p.id !== 1);
      expect(boxes.length).toBe(6);
      const angles = boxes.map((p) => {
        const c = (p.faces as api.Face[]).flatMap((f) => f.tris.flatMap((t) => t.map((x) => x.pos)));
        const mx = c.reduce((s, q) => s + q[0], 0) / c.length;
        const mz = c.reduce((s, q) => s + q[2], 0) / c.length;
        return Math.round((((Math.atan2(mz, mx) * 180) / Math.PI + 360) % 360) * 10) / 10;
      });
      expect(new Set(angles).size).toBe(6);
    } finally {
      await cleanUp(killApp);
    }
  });

  it('bridge, decimate, symmetrize and shell by hand, each one undo step; F1 gives the menu way before the key', async () => {
    const path = join(dir, 'LastTools.SoH');
    const tube = (y0: number, y1: number): api.SectionLoftSpec => ({
      frames: [y0, y1].map((y) => ({ origin: [0, y, 0] as api.Vec3, u: [0, 0, 1] as api.Vec3, v: [1, 0, 0] as api.Vec3, profile: roundSection(5) })),
      caps: 'none',
    });
    // Hull #1 and #2 two open tubes on one line, a gap between (y 0 to 8 and 12 to 20); Hull #3 a box in flat
    // four-sided faces beside them; Hull #4 a box mostly on the starboard side, ahead of the tubes
    const start = api.applyEdits(api.newDesign('spacecraft', 'Last tools'), [
      api.addSectionLoft(tube(0, 8)),
      api.addSectionLoft(tube(12, 20)),
      api.addPartOfType('Hull', { faces: api.box([12, 0, -2], [20, 8, 2]) }),
      api.subdivideParts([3], { levels: 2, mode: 'flat' }),
      api.addPartOfType('Hull', { faces: api.box([-2, -16, -2], [6, -8, 2]) }),
    ]).design;
    writeFileSync(path, api.saveDesign(start));
    const allFaces = start.parts.flatMap((p) => p.faces as api.Face[]);
    const trianglesOf = (d: api.Design, id: number): number => (api.getPart(d, id)?.faces ?? []).reduce((n, f) => n + f.tris.length, 0);
    const xs = (d: api.Design, id: number): number[] => (api.getPart(d, id)!.faces as api.Face[]).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[0])));
    app = await launch({
      args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    try {
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await reportRenderPath(win);
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      await win.keyboard.press('Numpad7');
      const at = await rightViewProjector(win, allFaces, 'top');
      const panel = win.locator('#tool-panel');
      const state = panel.locator('[data-role="state"]');
      const selection = (): Promise<string> => win.locator('#status-selection').innerText();
      const applied = async (op: keyof typeof TEXT.hullTools): Promise<void> => {
        await expect.poll(() => state.innerText(), { timeout: 20_000 }).toMatch(/^Preview: /);
        await panel.locator('button[data-action="apply"]').click();
        await expect.poll(() => undoLabelOf(app!), { timeout: 20_000 }).toBe(TEXT.menu.undoThis(TEXT.hullTools[op]));
        await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      };
      const open = async (op: keyof typeof TEXT.hullTools): Promise<void> => {
        await win.locator(`#model-shelf #shelf-hull button[data-tool="${op}"]`).click();
        await expect.poll(() => panel.getAttribute('data-tool'), { timeout: 10_000 }).toBe(op);
      };
      const saved = async (done: (d: api.Design) => boolean): Promise<api.Design> => {
        await win.keyboard.press('Control+S');
        const read = (): api.Design | null => {
          try {
            return api.loadDesign(readFileSync(path));
          } catch {
            return null;
          }
        };
        await expect.poll(() => { const d = read(); return d !== null && done(d); }, { timeout: 10_000 }).toBe(true);
        return read()!;
      };
      // The top rim edge of a tube's open end at y: between its two highest points, half a step off the middle
      const rim = (y: number): [number, number] => at([0, y, 5 * Math.cos(Math.PI / 16)]);

      // ---- Bridge: End A the open edge of Hull #1's far end, End B Hull #2's near end, picked in edit mode on each
      await win.mouse.click(...at([0, 4, 4.9]));
      await expect.poll(selection, { timeout: 10_000 }).toBe(await named(win, 1));
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.part, { timeout: 10_000 }).toBe(1);
      await win.keyboard.press('2');
      await win.mouse.click(...rim(8));
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(1);
      await open('bridge');
      await panel.locator('.prop[data-path="endA"] button[data-action="set"]').click();
      await expect.poll(() => panel.locator('.prop[data-path="endA"] .words').innerText(), { timeout: 10_000 }).toBe(TEXT.toolPanel.picked(1, 'open edge'));
      // To object mode and Hull #2, with the panel kept open
      await win.keyboard.press('Tab');
      await expect.poll(() => editState(win), { timeout: 10_000 }).toBeNull();
      await win.mouse.click(...at([0, 16, 4.9]));
      await expect.poll(selection, { timeout: 10_000 }).toBe(await named(win, 2));
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.part, { timeout: 10_000 }).toBe(2);
      await win.keyboard.press('2');
      await win.mouse.click(...rim(12));
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(1);
      expect(await panel.getAttribute('data-tool')).toBe('bridge');
      await panel.locator('.prop[data-path="endB"] button[data-action="set"]').click();
      await expect.poll(() => panel.locator('.prop[data-path="endB"] .words').innerText(), { timeout: 10_000 })
        .toBe(TEXT.toolPanel.pickedOn(TEXT.toolPanel.picked(1, 'open edge'), await named(win, 2)));
      await applied('bridge');
      const bridged = await saved((d) => !api.getPart(d, 2));
      // One tube now, from y 0 to 20, its gap closed: Hull #2 joined Hull #1
      expect(bridged.parts.map((p) => p.id)).toEqual([1, 3, 4]);
      expect(trianglesOf(bridged, 1)).toBeGreaterThan(trianglesOf(start, 1) + trianglesOf(start, 2));
      expect(api.staleNormalCorners(api.getPart(bridged, 1)!.faces as api.Face[])).toBe(0);
      if (await editState(win)) await win.keyboard.press('Tab');
      await expect.poll(() => editState(win), { timeout: 10_000 }).toBeNull();

      // ---- Decimate on the box of flat faces: half its triangles to start, within 1 cm
      await win.mouse.click(...at([16, 4, 2]));
      await expect.poll(selection, { timeout: 10_000 }).toBe(await named(win, 3));
      await open('decimateParts');
      await applied('decimateParts');
      const decimated = await saved((d) => trianglesOf(d, 3) < trianglesOf(start, 3));
      expect(trianglesOf(decimated, 3)).toBeLessThanOrEqual(Math.floor(trianglesOf(start, 3) / 2));

      // ---- Symmetrize the box ahead: x = 0 and the starboard side kept, as it opens
      await win.mouse.click(...at([2, -12, 2]));
      await expect.poll(selection, { timeout: 10_000 }).toBe(await named(win, 4));
      await open('symmetrizePart');
      await applied('symmetrizePart');
      const mirrored = await saved((d) => Math.min(...xs(d, 4)) < -5);
      expect(Math.min(...xs(mirrored, 4))).toBeCloseTo(-6, 3);
      expect(Math.max(...xs(mirrored, 4))).toBeCloseTo(6, 3);

      // ---- Shell the bridged tube: its open surface gets a wall, the thickness as the panel starts it
      await win.mouse.click(...at([0, 4, 4.9]));
      await expect.poll(selection, { timeout: 10_000 }).toBe(await named(win, 1));
      await open('shellPart');
      expect(Number(await panel.locator('input[data-path="opts.thickness"]').inputValue())).toBeGreaterThan(0);
      await applied('shellPart');
      const shelled = await saved((d) => trianglesOf(d, 1) > trianglesOf(bridged, 1));
      expect(trianglesOf(shelled, 1)).toBeGreaterThan(2 * trianglesOf(bridged, 1));

      // ---- One undo takes the shell back, and nothing else
      await win.mouse.move(...at([30, 30, 0]));
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 20_000 }).toBe(TEXT.menu.undoThis(TEXT.hullTools.symmetrizePart));

      // ---- F1: the new actions name their menu or shelf way first, then the key
      await win.keyboard.press('F1');
      const keys = win.locator('#keys');
      await expect.poll(() => keys.isVisible(), { timeout: 10_000 }).toBe(true);
      const listed = await keys.locator('kbd').allInnerTexts();
      // The group headings come from TEXT.keyGroups, in the keymap's order
      expect(await keys.locator('h3').allInnerTexts()).toEqual([...new Set(KEYMAP.map((b) => b.group))].map((g) => TEXT.keyGroups[g]));
      for (const shown of [
        `${TEXT.keymap['object.delete'].way}${TEXT.keys.orWay}X${TEXT.keys.or}Delete${TEXT.keys.context.object}`,
        `${TEXT.keymap['object.duplicateLinked'].way}${TEXT.keys.orWay}Alt+D${TEXT.keys.context.object}`,
        `${TEXT.keymap['mesh.delete'].way}${TEXT.keys.orWay}X${TEXT.keys.or}Delete${TEXT.keys.context.edit}`,
        `${TEXT.keymap['mesh.extrude'].way}${TEXT.keys.orWay}E${TEXT.keys.context.edit}`,
      ]) expect(listed).toContain(shown);
      await win.keyboard.press('F1');
      await expect.poll(() => keys.isVisible(), { timeout: 10_000 }).toBe(false);
    } finally {
      await cleanUp(killApp);
    }
  });

  it('one entry point: Ctrl+S and File › Save save once each, A selects all in both modes, the right click deletes, Shift+A on every tab', async () => {
    const path = join(dir, 'OneEntry.SoH');
    const cube = api.box([30, 0, 0], [32, 2, 2]);
    writeFileSync(path, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'One'), [api.addSectionLoft(TUBE), api.addPartOfType('Hull', { faces: cube })]).design));
    app = await launch({
      args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: tmpSettings, DRYDOCK_WATCH_PID: WATCH },
    });
    const win = await designPage(app);
    await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
    // Each write of the design main is asked for is counted: its handler is wrapped where ipcMain keeps it. Electron
    // has no public way to observe an invoke, so this reads its internal `_invokeHandlers` map (Electron 45.3.4); a
    // file watch can't tell one write from two close together.
    await app.evaluate(({ ipcMain }, channel) => {
      const handlers = (ipcMain as unknown as { _invokeHandlers?: Map<string, (...a: unknown[]) => unknown> })._invokeHandlers;
      const h = handlers?.get(channel);
      if (!handlers || !h) throw new Error(`the smoke's write counter needs Electron's internal ipcMain._invokeHandlers with a "${channel}" handler, and this Electron has none: count writes another way`);
      const g = globalThis as unknown as { writes: number };
      g.writes = 0;
      handlers.set(channel, (...a: unknown[]) => {
        g.writes++;
        return h(...a);
      });
    }, 'drydock:write');
    const writes = (): Promise<number> => app!.evaluate(() => (globalThis as unknown as { writes: number }).writes);
    const settle = async (): Promise<void> => {
      await nextFrame(win);
      await new Promise((r) => setTimeout(r, 500));
    };

    // Ctrl+S: one write. File › Save: one more.
    await win.keyboard.press('Control+S');
    await expect.poll(writes, { timeout: 10_000 }).toBe(1);
    await settle();
    expect(await writes()).toBe(1);
    const clicked = await app.evaluate(({ Menu }, [top, label]) => {
      const item = Menu.getApplicationMenu()?.items.find((i) => i.label === top)?.submenu?.items.find((i) => i.label === label);
      if (!item?.enabled) return false;
      (item.click as () => void)();
      return true;
    }, [TEXT.menu.file, TEXT.menu.save] as const);
    expect(clicked).toBe(true);
    await expect.poll(writes, { timeout: 10_000 }).toBe(2);
    await settle();
    expect(await writes()).toBe(2);

    // A in object mode selects both parts; Tab, 3, Alt+A, A in edit mode picks every face of the active part.
    await win.locator('#tabs button[data-id="model"]').click();
    await win.keyboard.press('Home');
    const selected = (): Promise<string> => win.locator('#status-selection').innerText();
    await win.keyboard.press('a');
    await expect.poll(selected, { timeout: 10_000 }).toBe(TEXT.status.selected(2, await named(win, 2)));
    await win.keyboard.press('Tab');
    await expect.poll(async () => (await editState(win))?.part, { timeout: 10_000 }).toBe(2);
    await win.keyboard.press('3');
    await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
    await win.keyboard.press('Alt+A');
    await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(0);
    await win.keyboard.press('a');
    const faces = api.meshTopology(cube as api.Face[]).faces.length;
    expect(faces).toBeGreaterThan(0);
    await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(faces);

    // Keys typed into a field are the field's: with Loop cut's count field focused, Ctrl+I, Ctrl+B and Ctrl+R leave the
    // pick, the open tool and the undo history alone; Ctrl+S from the field still saves.
    const panel = win.locator('#tool-panel');
    await win.keyboard.press('Control+R');
    await expect.poll(() => panel.getAttribute('data-tool'), { timeout: 10_000 }).toBe('loopCut');
    const count = panel.locator('input[data-path="opts.count"]');
    await count.focus();
    for (const k of ['Control+I', 'Control+B', 'Control+R']) await win.keyboard.press(k);
    await settle();
    expect(await panel.getAttribute('data-tool')).toBe('loopCut');
    expect((await editState(win))?.picked).toBe(faces);
    expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);
    expect(await win.evaluate(() => document.activeElement?.getAttribute('data-path'))).toBe('opts.count');
    await win.keyboard.press('Control+S');
    await expect.poll(writes, { timeout: 10_000 }).toBe(3);
    await win.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    await win.keyboard.press('Escape'); // closes Loop cut
    await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
    await win.keyboard.press('Tab');
    await expect.poll(async () => (await editState(win))?.mode ?? 'object', { timeout: 10_000 }).toBe('object');

    // The right-click menu's Delete runs object.delete: both selected parts go in one step.
    const box = (await win.locator('#view canvas').boundingBox())!;
    await win.mouse.click(Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2), { button: 'right' });
    await win.locator('.floating-menu button[data-id="object.delete"]').click();
    await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.menu.deleteStep));
    const d = await savedDesign(win, path);
    expect([api.getPart(d, 1) ?? null, api.getPart(d, 2) ?? null]).toEqual([null, null]);
    await win.keyboard.press('Control+Z');
    await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);

    // Shift+A opens the Add menu in the Model tab, and on Launch too: Model's commands answer on every tab.
    const menuTitle = (): Promise<string | null> => win.evaluate(() => document.querySelector<HTMLElement>('.floating-menu .fm-title')?.innerText ?? null);
    await win.mouse.move(Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2));
    await win.keyboard.press('Shift+A');
    await expect.poll(menuTitle, { timeout: 10_000 }).toBe(TEXT.menu.add);
    await win.keyboard.press('Escape');
    await expect.poll(menuTitle, { timeout: 10_000 }).toBeNull();
    await win.locator('#tabs button[data-id="launch"]').click();
    await win.keyboard.press('Shift+A');
    await expect.poll(menuTitle, { timeout: 10_000 }).toBe(TEXT.menu.add);
    await win.keyboard.press('Escape');
    await expect.poll(menuTitle, { timeout: 10_000 }).toBeNull();

    // Main's own actions run from the page by id (a rebinding, F3): New opens a second tab.
    await win.evaluate(() => window.drydock.mainAction('file.new'));
    await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(2);
    await killApp(); // the undo left a change unsaved: no save question
  });

  it("a rebinding applies at once in every window: tooltips built once, F1, the app menu, the tab strip and main's New key", async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-rebind-'));
    // A settings file from before the keymap: it reads with the new fields at their defaults.
    writeFileSync(join(settingsDir, 'settings.json'), JSON.stringify({ units: 'm', recentProjects: [], lastProject: null, claudeEndpoint: false }));
    try {
      app = await launch({
        args: ['.', ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBeDefined();
      await win.locator('#tabs button[data-id="model"]').click();
      const tips = (w: Page) =>
        w.evaluate(() => ({
          scale: document.querySelector<HTMLElement>('#tools button[data-tool="scale"]')?.title ?? null,
          measure: document.querySelector<HTMLElement>('#tools button[data-tool="measure"]')?.title ?? null,
          object: document.querySelector<HTMLElement>('#model-header button[data-mode="object"]')?.title ?? null,
          points: document.querySelector<HTMLElement>('#model-header button[data-select="points"]')?.title ?? null,
          loft: document.querySelector<HTMLElement>('#shelf-add button')?.title ?? null,
          f1: document.getElementById('keys')?.textContent ?? '',
        }));
      const expected = (km: readonly KeyOverride[]) => {
        const map = effectiveKeymap(km);
        return {
          scale: expect.stringContaining(withKeys('{key:transform.scale} resizes evenly too', map)),
          measure: expect.stringContaining(withKeys('{key:tool.cancel}', map)),
          object: withKeys(TEXT.model.objectModeTip, map),
          points: withKeys(TEXT.model.pointsTip, map),
          loft: TEXT.tools.inGroup(withKeys(TEXT.loft.tip, map), TEXT.tools.shapeGroup),
          f1: expect.stringContaining(withKeys(TEXT.page.keysClose, map)),
        };
      };
      await expect.poll(() => tips(win), { timeout: 10_000 }).toEqual(expected([]));
      const newKey = (): Promise<string | null> =>
        app!.evaluate(({ Menu }, [file, label]) => {
          const item = Menu.getApplicationMenu()?.items.find((i) => i.label === file)?.submenu?.items.find((i) => i.label === label);
          return (item?.accelerator as string | undefined) ?? null;
        }, [TEXT.menu.file, TEXT.menu.new] as const);
      expect(await newKey()).toBe('CmdOrCtrl+N');

      // One window changes the keymap: the scale, mode, select-points, tool-cancel, Add menu and F1 keys, and New.
      const first: KeyOverride[] = [
        { action: 'transform.scale', context: 'window', chords: [{ code: 'KeyK' }] },
        { action: 'mode.toggle', context: 'window', chords: [{ code: 'KeyQ' }] },
        { action: 'select.points', context: 'edit', chords: [{ code: 'Digit4' }] },
        { action: 'tool.cancel', context: 'window', chords: [{ code: 'Backquote' }] },
        { action: 'add.menu', context: 'object', chords: [{ code: 'KeyA', ctrl: true, shift: true }] },
        { action: 'help.keys', context: 'window', chords: [{ code: 'F2' }] },
        { action: 'file.new', context: 'window', chords: [{ code: 'F7' }] },
        { action: 'file.close', context: 'window', chords: [{ code: 'F9' }] },
      ];
      const saved = await win.evaluate((km) => window.drydock.updateSettings({ keymap: km }), first);
      expect(saved).toMatchObject({ keymap: first, emulate3Button: false, recentCount: 10 });
      await expect.poll(() => tips(win), { timeout: 10_000 }).toEqual(expected(first));
      expect(JSON.parse(readFileSync(join(settingsDir, 'settings.json'), 'utf8')).keymap).toEqual(first);
      await expect.poll(newKey, { timeout: 10_000 }).toBe('F7');
      // The shown tab's close button in the strip names Close Tab's key as the keymap has it now.
      const stripCloseTips = (): Promise<unknown> =>
        app!.evaluate(({ BrowserWindow }) =>
          Promise.all(
            BrowserWindow.getAllWindows()
              .filter((w) => w.webContents.getURL().endsWith('shell.html'))
              .map((w) => w.webContents.executeJavaScript(`document.querySelector('#strip .tab.on .close')?.title ?? null`)),
          ),
        );
      await expect.poll(stripCloseTips, { timeout: 10_000 }).toEqual([withKeys(TEXT.tabs.close, effectiveKeymap(first))]);
      expect(withKeys(TEXT.tabs.close, effectiveKeymap(first))).toContain('F9');

      // Main takes New by the user's key: the old Ctrl+N opens nothing, F7 opens a second tab.
      const send = (keyCode: string, modifiers: string[] = []) =>
        app!.evaluate((_e, [k, m]) => {
          const wc = designPages()[0]!;
          wc.sendInputEvent({ type: 'keyDown', keyCode: k, modifiers: m as never });
          wc.sendInputEvent({ type: 'keyUp', keyCode: k, modifiers: m as never });
        }, [keyCode, modifiers] as const);
      const tabCount = async () => (await pageIds(app!)).length;
      // Main handles the inputs in order, so once F7's tab is there, Ctrl+N (sent first) has had its turn.
      await send('N', ['control']);
      await send('F7');
      await expect.poll(tabCount, { timeout: 10_000 }).toBe(2);
      await new Promise((r) => setTimeout(r, 200)); // a tab Ctrl+N opened would be counted by now
      expect(await tabCount()).toBe(2);
      const newTab = await designPage(app, 1);
      await expect.poll(() => newTab.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBeDefined();
      await newTab.locator('#tabs button[data-id="model"]').click();
      // The new tab starts with the user's keymap, and so does a new window (a second launch, then New Design).
      await expect.poll(() => tips(newTab), { timeout: 10_000 }).toEqual(expected(first));
      const second = await newDesignWindow(app);
      await second.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => tips(second), { timeout: 10_000 }).toEqual(expected(first));

      // A change from the second window reaches the first at once.
      const next: KeyOverride[] = [{ action: 'transform.scale', context: 'window', chords: [{ code: 'KeyJ' }] }];
      await second.evaluate((km) => window.drydock.updateSettings({ keymap: km }), next);
      await expect.poll(() => tips(win), { timeout: 10_000 }).toEqual(expected(next));
      await expect.poll(() => tips(second), { timeout: 10_000 }).toEqual(expected(next));
      await expect.poll(newKey, { timeout: 10_000 }).toBe('CmdOrCtrl+N');
      // Both windows' strips follow, back to Ctrl+W.
      await expect.poll(stripCloseTips, { timeout: 10_000 }).toEqual([withKeys(TEXT.tabs.close, KEYMAP), withKeys(TEXT.tabs.close, KEYMAP)]);
      // A change of the wrong shape is refused and changes nothing.
      const refused = await win.evaluate(() => window.drydock.updateSettings({ lastProject: '/x' } as never).then(() => 'saved', () => 'refused'));
      expect(refused).toBe('refused');
      expect(JSON.parse(readFileSync(join(settingsDir, 'settings.json'), 'utf8')).keymap).toEqual(next);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM));
    }
  });
  // Skipped on macOS: its menu bar is the app's at the top of the screen, not a window's, so isMenuBarVisible proves
  // nothing there.
  it.skipIf(process.platform === 'darwin')('the Preferences and About windows show no menu bar, also after a design window takes the focus back', async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-nomenu-'));
    const path = join(settingsDir, 'NoMenu.SoH');
    writeFileSync(path, sample);
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.keyboard.press('Control+Comma');
      await expect.poll(() => app!.windows().some((p) => p.url().endsWith('prefs.html')), { timeout: 10_000 }).toBe(true);
      await app.evaluate(({ Menu }, [top, label]) => {
        (Menu.getApplicationMenu()?.items.find((i) => i.label === top)?.submenu?.items.find((i) => i.label === label)?.click as () => void)();
      }, [TEXT.menu.help, TEXT.menu.about] as const);
      await expect.poll(() => app!.windows().some((p) => p.url().endsWith('about.html')), { timeout: 10_000 }).toBe(true);
      /** Per window: whether it has a menu bar showing (a window without a menu has none; the shell is the design window). */
      const bars = () =>
        app!.evaluate(({ BrowserWindow }) =>
          Object.fromEntries(
            BrowserWindow.getAllWindows().map((w) => [w.webContents.getURL().split('/').pop() ?? '', w.isMenuBarVisible()]),
          ),
        );
      expect(await bars()).toMatchObject({ 'prefs.html': false, 'about.html': false });
      // A design window takes the focus: the app menu is rebuilt and set again (a new Menu object).
      await app.evaluate(({ BrowserWindow, Menu }) => {
        (globalThis as { menuBefore?: unknown }).menuBefore = Menu.getApplicationMenu();
        BrowserWindow.getAllWindows().find((w) => w.webContents.getURL().endsWith('shell.html'))!.focus();
      });
      await expect.poll(() => app!.evaluate(({ Menu }) => Menu.getApplicationMenu() !== (globalThis as { menuBefore?: unknown }).menuBefore), { timeout: 10_000 }).toBe(true);
      expect(await bars()).toMatchObject({ 'prefs.html': false, 'about.html': false });
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM));
    }
  });
  it('preferences: Ctrl+Comma opens one window; a key captured there applies at once; Close on F4; emulate; a side button orbits; units; Esc', async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-prefs-'));
    const path = join(settingsDir, 'Prefs.SoH');
    writeFileSync(path, sample);
    const settingsFile = () => JSON.parse(readFileSync(join(settingsDir, 'settings.json'), 'utf8')) as { keymap: KeyOverride[]; emulate3Button: boolean; units: string };
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const prefsOf = (): Page | undefined => app!.windows().find((p) => p.url().endsWith('prefs.html'));
      /** The windows' ids: the design windows' (their own page is the tab strip) or the Preferences window's. */
      const windowIds = (page: 'shell.html' | 'prefs.html') =>
        app!.evaluate(({ BrowserWindow }, end) => BrowserWindow.getAllWindows().filter((w) => w.webContents.getURL().endsWith(end)).map((w) => w.id).sort((a, b) => a - b), page);
      const accel = (label: string): Promise<string | null> =>
        app!.evaluate(({ Menu }, [file, l]) => {
          const item = Menu.getApplicationMenu()?.items.find((i) => i.label === file)?.submenu?.items.find((i) => i.label === l);
          return (item?.accelerator as string | undefined) ?? null;
        }, [TEXT.menu.file, label] as const);

      // Ctrl+Comma opens Preferences; a second press brings the same window forward
      await win.keyboard.press('Control+Comma');
      await expect.poll(() => prefsOf() !== undefined, { timeout: 10_000 }).toBe(true);
      const prefs = prefsOf()!;
      await expect.poll(() => prefs.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await app.evaluate(({ BrowserWindow }) => {
        const w = BrowserWindow.getAllWindows().find((x) => x.webContents.getURL().endsWith('prefs.html'))!;
        const g = globalThis as { prefsFocus?: number };
        g.prefsFocus = 0;
        const focus = w.focus.bind(w);
        w.focus = () => {
          g.prefsFocus! += 1;
          focus();
        };
      });
      await win.keyboard.press('Control+Comma');
      await expect.poll(() => app!.evaluate(() => (globalThis as { prefsFocus?: number }).prefsFocus), { timeout: 10_000 }).toBe(1);
      expect(await windowIds('prefs.html')).toHaveLength(1);
      expect(await windowIds('shell.html')).toHaveLength(1);

      // Input: filter "save", capture F2 on Save; the File menu shows F2 at once and F2 saves
      await prefs.locator('#filter').fill('save');
      const saveRow = prefs.locator('.krow[data-action="file.save"]');
      // The filter leaves what has the word in it, and the rest goes.
      for (const a of ['file.save', 'file.saveAs']) await expect.poll(() => prefs.locator(`.krow[data-action="${a}"]`).count(), { timeout: 10_000 }).toBe(1);
      expect(await prefs.locator('.krow[data-action="edit.undo"]').count()).toBe(0);
      // The window at its narrowest: the capturing button fits its row, and the panel never scrolls sideways.
      const sizeTo = (w: number): Promise<void> =>
        app!.evaluate(({ BrowserWindow }, width) => {
          const pw = BrowserWindow.getAllWindows().find((x) => x.webContents.getURL().endsWith('prefs.html'))!;
          pw.setContentSize(width, pw.getContentSize()[1]!);
        }, w);
      await sizeTo(560);
      await expect.poll(() => prefs.evaluate(() => window.innerWidth), { timeout: 10_000 }).toBe(560);
      await saveRow.locator('.chord > button').first().click();
      await expect.poll(() => saveRow.locator('button.capturing').count(), { timeout: 10_000 }).toBe(1);
      expect(await prefs.locator('#panel').evaluate((el) => el.scrollWidth - el.clientWidth), 'no sideways scroll while capturing').toBeLessThanOrEqual(0);
      await sizeTo(760);
      await prefs.keyboard.press('F2');
      await expect.poll(() => accel(TEXT.menu.save), { timeout: 10_000 }).toBe('F2');
      expect(settingsFile().keymap).toEqual([{ action: 'file.save', context: 'window', chords: [{ code: 'F2' }] }]);
      utimesSync(path, new Date(2000, 0, 1), new Date(2000, 0, 1));
      await win.keyboard.press('F2');
      await expect.poll(() => statSync(path).mtime.getFullYear(), { timeout: 10_000 }).toBeGreaterThan(2000);
      expect(contents(readFileSync(path)).equals(clean)).toBe(true);
      // Reset puts Ctrl+S back
      await saveRow.locator('button.reset').click();
      await expect.poll(() => accel(TEXT.menu.save), { timeout: 10_000 }).toBe('CmdOrCtrl+S');
      expect(settingsFile().keymap).toEqual([]);

      // Close on F4: F4 closes a design window (main's key), Ctrl+W does nothing there
      await prefs.locator('#filter').fill('close');
      const closeRow = prefs.locator('.krow[data-action="file.close"]');
      await closeRow.locator('.chord > button').first().click();
      await expect.poll(() => closeRow.locator('button.capturing').count(), { timeout: 10_000 }).toBe(1);
      await prefs.keyboard.press('F4');
      await expect.poll(() => accel(TEXT.menu.close), { timeout: 10_000 }).toBe('F4');
      const send = (id: number, keyCode: string, modifiers: string[] = []) =>
        app!.evaluate(({ BrowserWindow, WebContentsView }, [i, k, m]) => {
          // Window i's design page: the view under its strip.
          const wc = (BrowserWindow.fromId(i as number)!.contentView.children.find((v) => v instanceof WebContentsView) as Electron.WebContentsView).webContents;
          wc.sendInputEvent({ type: 'keyDown', keyCode: k as string, modifiers: m as never });
          wc.sendInputEvent({ type: 'keyUp', keyCode: k as string, modifiers: m as never });
        }, [id, keyCode, modifiers] as const);
      const [first] = await windowIds('shell.html');
      // A second window with a new design (a second launch, then New Design in its empty pane).
      await newDesignWindow(app);
      await expect.poll(() => windowIds('shell.html'), { timeout: 10_000 }).toHaveLength(2);
      const second = (await windowIds('shell.html')).find((i) => i !== first)!;
      // F4 closes the second window's only tab (the window stays, with its empty pane); Ctrl+W closes nothing.
      await send(first!, 'W', ['control']);
      await send(second, 'F4');
      await expect.poll(async () => (await pageIds(app!)).length, { timeout: 10_000 }).toBe(1);
      await new Promise((r) => setTimeout(r, 200)); // a close Ctrl+W started would have shown by now
      expect(await pageIds(app)).toHaveLength(1);
      expect(await windowIds('shell.html')).toEqual([first, second]);
      // The empty window closes without a question.
      await app.evaluate(({ BrowserWindow }, i) => BrowserWindow.fromId(i)!.close(), second);
      await expect.poll(() => windowIds('shell.html'), { timeout: 10_000 }).toEqual([first]);
      await prefs.locator('#filter').fill('');

      // Emulate 3-button mouse: on, Alt+left drag from empty space orbits; off again, it draws a box
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      await win.keyboard.press('Alt+A');
      const box = (await win.locator('#view canvas').boundingBox())!;
      const shot = async (): Promise<Buffer> => {
        await nextFrame(win);
        return win.locator('#view canvas').screenshot();
      };
      const altDrag = async (): Promise<void> => {
        await win.mouse.move(box.x + 4, box.y + 4);
        await win.keyboard.down('Alt');
        await win.mouse.down();
        await win.mouse.move(box.x + box.width / 2, box.y + box.height / 2, { steps: 4 });
        await win.mouse.move(box.x + box.width - 4, box.y + box.height - 4, { steps: 4 });
        await win.mouse.up();
        await win.keyboard.up('Alt');
      };
      await prefs.locator('#emulate').check();
      await expect.poll(() => settingsFile().emulate3Button, { timeout: 10_000 }).toBe(true);
      let before = await shot();
      await altDrag();
      expect((await shot()).equals(before), 'Alt+left drag orbits with emulate on').toBe(false);
      expect(await win.locator('#status-selection').innerText()).toBe(TEXT.status.nothingSelected);
      await prefs.locator('#emulate').uncheck();
      await expect.poll(() => settingsFile().emulate3Button, { timeout: 10_000 }).toBe(false);
      await win.keyboard.press('Home');
      await altDrag();
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toMatch(MANY_SELECTED);

      // Orbit captured on side button 4 (a drag over the capture field): a button 4 drag in the view orbits
      await prefs.locator('#filter').fill('orbit');
      const orbitRow = prefs.locator('.krow[data-action="nav.orbit"]');
      await orbitRow.locator('.chord > button').first().click();
      const field = (await orbitRow.locator('button.capturing').boundingBox())!;
      const sideDrag = async (page: Page, x: number, y: number): Promise<void> => {
        const cdp = await page.context().newCDPSession(page);
        await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
        await cdp.send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'back', buttons: 8, clickCount: 1 });
        for (let i = 1; i <= 4; i++) await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: x + 15 * i, y: y + 5 * i, button: 'back', buttons: 8 });
        await cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: x + 60, y: y + 20, button: 'back', buttons: 0, clickCount: 1 });
        await cdp.detach();
      };
      await sideDrag(prefs, field.x + 20, field.y + field.height / 2);
      await expect.poll(() => settingsFile().keymap.find((o) => o.action === 'nav.orbit')?.chords[0], { timeout: 10_000 }).toEqual({ code: 'Mouse3', gesture: 'drag' });
      await win.keyboard.press('Home');
      before = await shot();
      await sideDrag(win, box.x + 40, box.y + 40);
      expect((await shot()).equals(before), 'a button 4 drag orbits').toBe(false);

      // Units: Feet shows in the design window's status bar at once
      const moveText = async (): Promise<string> => {
        await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
        await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
        for (const k of ['g', 'x', '2']) await win.keyboard.press(k);
        await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 10_000 }).toMatch(/: 2/);
        const t = await win.locator('#status-message').innerText();
        await win.keyboard.press('Escape');
        return t;
      };
      await win.keyboard.press('Home');
      expect(await moveText()).toMatch(/ m$/);
      await prefs.locator('#tab-units').click();
      await prefs.locator('#units-ft').check();
      await expect.poll(() => settingsFile().units, { timeout: 10_000 }).toBe('ft');
      expect(await moveText()).toMatch(/ ft$/);

      // Esc closes Preferences (at its key down, so the key up has no page to go to)
      await prefs.keyboard.down('Escape').catch(() => undefined);
      await expect.poll(() => windowIds('prefs.html'), { timeout: 10_000 }).toEqual([]);
      expect(await windowIds('shell.html')).toEqual([first]);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM));
    }
  });

  it('grid and snap: a snap step set in Preferences steps G, Ctrl on the ground lands on the grid size, the drawn grid follows', async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-grid-'));
    const path = join(settingsDir, 'Grid.SoH');
    writeFileSync(path, sample);
    const settingsFile = () => JSON.parse(readFileSync(join(settingsDir, 'settings.json'), 'utf8')) as { grid: { sizeFt: number | null; snapFt: number | null } };
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      const M = FEET_PER_METER;
      const spacing = (): Promise<number> => win.evaluate(() => Number(document.querySelector<HTMLElement>('#view canvas')!.dataset.gridSpacing));
      expect(await spacing()).toBeCloseTo(M, 6);

      await win.keyboard.press('Control+Comma');
      await expect.poll(() => app!.windows().some((p) => p.url().endsWith('prefs.html')), { timeout: 10_000 }).toBe(true);
      const prefs = app.windows().find((p) => p.url().endsWith('prefs.html'))!;
      await expect.poll(() => prefs.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await prefs.locator('#tab-grid').click();
      // A value outside the limits is refused in place, with the range; nothing is saved
      await prefs.locator('#grid-snapFt').fill('0.0001');
      await prefs.locator('#grid-snapFt').press('Tab');
      await expect.poll(() => prefs.locator('#grid-line-snapFt').innerText(), { timeout: 10_000 }).toBe(TEXT.prefs.gridRange(TEXT.prefs.snapStep, '0.001 m', '100 m'));
      // The settings file may be there already (opening Grid.SoH put it on the recent files list), but holds no snap step.
      const savedSnap = (): number | null =>
        existsSync(join(settingsDir, 'settings.json')) ? ((settingsFile() as { grid?: { snapFt?: number | null } }).grid?.snapFt ?? null) : null;
      expect(savedSnap(), 'no snap step was saved').toBeNull();
      await prefs.locator('#grid-snapFt').fill('0.25');
      await prefs.locator('#grid-snapFt').press('Tab');
      await expect.poll(() => settingsFile().grid.snapFt, { timeout: 10_000 }).toBeCloseTo(0.25 * M, 6);

      // G, X, Ctrl: the move is in 0.25 m steps; without Ctrl it is not
      const box = (await win.locator('#view canvas').boundingBox())!;
      const [cx, cy] = [box.x + box.width / 2, box.y + box.height / 2];
      await win.keyboard.press('Home');
      await win.mouse.click(cx, cy);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      await win.keyboard.press('g');
      await win.keyboard.press('x');
      const shown = async (): Promise<number> => Number(/: (-?[\d.]+) m$/.exec(await win.locator('#status-message').innerText())?.[1]);
      await win.mouse.move(cx + 37, cy);
      // A free move off the steps: the pointer goes on a pixel while the shown distance (two decimals) happens to land
      // on one, which depends on the view's size.
      const onStep = (v: number): boolean => Math.abs(Math.round(v * 100) / 25 - Math.round(Math.round(v * 100) / 25)) < 1e-6;
      let dx = 61;
      await win.mouse.move(cx + dx, cy);
      await nextFrame(win);
      let free = await shown();
      while (onStep(free) && dx < 75) {
        dx += 1;
        await win.mouse.move(cx + dx, cy);
        await nextFrame(win);
        free = await shown();
      }
      expect(onStep(free), 'a free move is not on the steps').toBe(false);
      await win.keyboard.down('Control');
      await win.mouse.move(cx + dx + 1, cy);
      await expect.poll(async () => (await shown()) !== free, { timeout: 10_000 }).toBe(true);
      const stepped = await shown();
      expect(Math.abs(stepped / 0.25 - Math.round(stepped / 0.25))).toBeLessThan(0.02); // the status shows two decimals
      await win.keyboard.up('Control');
      await win.keyboard.press('Escape');

      // The measure tool with Ctrl over the ground lands on the grid size (1 m), not the snap step
      await win.locator('#tools button[data-tool="measure"]').click();
      await win.keyboard.press('Numpad7');
      const measured = async (): Promise<number[][]> => JSON.parse((await win.evaluate(() => document.getElementById('view')?.dataset.measure)) ?? '{"points":[]}').points;
      const ground = async (): Promise<number[][]> => {
        await win.keyboard.down('Control');
        await win.mouse.move(box.x + box.width - 140, box.y + box.height - 90);
        await win.mouse.down();
        await win.mouse.move(box.x + box.width - 90, box.y + box.height - 130, { steps: 4 });
        await win.mouse.up();
        await win.keyboard.up('Control');
        await expect.poll(async () => (await measured()).length, { timeout: 10_000 }).toBe(2);
        return measured();
      };
      const onGrid = (points: number[][], size: number): void => {
        for (const v of points.flatMap((p) => [p[0]!, p[1]!])) expect(Math.abs(v / size - Math.round(v / size))).toBeLessThan(1e-6);
      };
      onGrid(await ground(), M);
      await win.keyboard.press('Escape');

      // Grid 2 m: the drawn lines are 2 m apart and a Ctrl point lands on 2 m crossings
      await prefs.locator('#grid-sizeFt').fill('2');
      await prefs.locator('#grid-sizeFt').press('Tab');
      await expect.poll(spacing, { timeout: 10_000 }).toBeCloseTo(2 * M, 4);
      onGrid(await ground(), 2 * M);
      await win.keyboard.press('Escape');
      // Use the default: back to 1 m
      await prefs.locator('#grid-default-sizeFt').click();
      await expect.poll(spacing, { timeout: 10_000 }).toBeCloseTo(M, 4);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM));
    }
  });

  it('F1: no sideways scroll at narrow and wide windows; F3 and the keymap editor too', async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-f1width-'));
    const path = join(settingsDir, 'F1Width.SoH');
    writeFileSync(path, sample);
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const resizeTo = (end: 'shell.html' | 'prefs.html', w: number, h: number): Promise<void> =>
        app!.evaluate(({ BrowserWindow }, [e, cw, ch]) => {
          const win = BrowserWindow.getAllWindows().find((x) => x.webContents.getURL().endsWith(e as string))!;
          if (win.isMaximized()) win.unmaximize(); // a maximized window ignores a new size
          win.setContentSize(cw as number, ch as number);
        }, [end, w, h] as const);
      const shots = process.env.F1_SHOTS;

      const keys = win.locator('#keys');
      const f1Metrics = (): Promise<{ scroll: number; client: number; stacked: boolean }> =>
        win.evaluate(() => {
          const k = document.getElementById('keys')!;
          const entry = k.querySelector('.entry')!;
          const way = entry.querySelector('.way')!.getBoundingClientRect();
          const what = entry.querySelector('.what')!.getBoundingClientRect();
          return { scroll: k.scrollWidth, client: k.clientWidth, stacked: Math.abs(way.left - what.left) < 1 };
        });
      // Every row inside its width: no entry, key column or description scrolls sideways.
      const rowsTooWide = (): Promise<number> =>
        win.evaluate(() => [...document.querySelectorAll<HTMLElement>('#keys .entry, #keys .way, #keys .what')].filter((r) => r.scrollWidth > r.clientWidth).length);
      await win.keyboard.press('F1');
      await expect.poll(() => keys.isVisible(), { timeout: 10_000 }).toBe(true);
      // 600 px: the panel at its narrowest, 280 px (40vw is under 280 below a 700 px window, and nothing stops a window
      // that narrow).
      for (const [w, h, stacked, name] of [[600, 500, true, 'f1-narrowest'], [800, 600, true, 'f1-narrow'], [2560, 1440, false, 'f1-wide']] as const) {
        await resizeTo('shell.html', w, h);
        await expect.poll(async () => (await f1Metrics()).stacked, { timeout: 10_000 }).toBe(stacked);
        if (w === 600) await expect.poll(() => keys.evaluate((k) => Math.round(k.getBoundingClientRect().width)), { timeout: 10_000 }).toBe(280);
        const m = await f1Metrics();
        expect(m.scroll).toBeLessThanOrEqual(m.client);
        expect(await rowsTooWide(), name).toBe(0);
        if (shots) await win.screenshot({ path: join(shots, `${name}.png`) });
      }
      await win.keyboard.press('F1');
      await expect.poll(() => keys.isVisible(), { timeout: 10_000 }).toBe(false);

      // F3 at the narrow size: its list does not scroll sideways
      await resizeTo('shell.html', 800, 600);
      await win.keyboard.press('F3');
      const search = win.locator('#view .search-box');
      await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(1);
      await win.keyboard.type('loop');
      const list = search.locator('.sb-list');
      expect(await list.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
      await win.keyboard.press('Escape');

      // The keymap editor at Preferences' smallest size
      await win.keyboard.press('Control+Comma');
      const prefsOf = (): Page | undefined => app!.windows().find((p) => p.url().endsWith('prefs.html'));
      await expect.poll(() => prefsOf() !== undefined, { timeout: 10_000 }).toBe(true);
      const prefs = prefsOf()!;
      await expect.poll(() => prefs.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await resizeTo('prefs.html', 560, 360);
      await expect
        .poll(() => prefs.evaluate(() => document.documentElement.clientWidth <= 560), { timeout: 10_000 })
        .toBe(true);
      const sideways = await prefs.evaluate(() => {
        const wide: string[] = [];
        if (document.documentElement.scrollWidth > document.documentElement.clientWidth) wide.push('document');
        for (const el of document.querySelectorAll<HTMLElement>('*')) {
          const o = getComputedStyle(el).overflowX;
          if ((o === 'auto' || o === 'scroll') && el.scrollWidth > el.clientWidth) wide.push(el.id || el.className || el.tagName);
        }
        return wide;
      });
      expect(sideways).toEqual([]);
    } finally {
      await cleanUp(killApp);
    }
  });

  it('F3: "frame all" and Enter frames everything; Edit › Search… opens it too; Delete grayed with nothing selected; Esc; a rebinding shows', async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-search-'));
    const path = join(settingsDir, 'Search.SoH');
    writeFileSync(path, sample);
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      const box = (await win.locator('#view canvas').boundingBox())!;
      const at: [number, number] = [Math.round(box.x + box.width / 3), Math.round(box.y + box.height / 3)];
      await win.mouse.move(...at);
      const search = win.locator('#view .search-box');
      const lit = (): Promise<string | null> => win.evaluate(() => document.querySelector<HTMLElement>('#view .search-box .sb-list button.lit')?.dataset.id ?? null);
      const shot = async (): Promise<Buffer> => {
        await nextFrame(win);
        return win.locator('#view canvas').screenshot();
      };

      // Home is the framed view; the wheel moves away from it
      await win.keyboard.press('Home');
      const framed = await shot();
      await win.mouse.wheel(0, -300);
      await expect.poll(async () => (await shot()).equals(framed), { timeout: 10_000 }).toBe(false);

      // F3 opens the box at the pointer with the field focused; "frame all" lights Frame All, and Enter frames everything.
      // The pointer is put there again just before: a real mouse resting over the window (Windows runs the
      // smoke on a desktop in use) sends its own moves while the view eases to the framed camera, and the app rightly
      // takes the last pointer it saw.
      await win.mouse.move(...at);
      await win.keyboard.press('F3');
      await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(1);
      const placed = (await search.boundingBox())!;
      const where = `the box at ${JSON.stringify(placed)}, the pointer at ${at}, the canvas at ${JSON.stringify(box)}`;
      expect(Math.abs(placed.x - at[0]), where).toBeLessThanOrEqual(1);
      expect(Math.abs(placed.y - at[1]), where).toBeLessThanOrEqual(1);
      expect(await win.evaluate(() => document.activeElement?.classList.contains('sb-field'))).toBe(true);
      expect(await search.locator('.sb-list button').count()).toBeGreaterThan(30);
      await win.keyboard.type('frame all');
      await expect.poll(lit, { timeout: 10_000 }).toBe('view.frameAll');
      expect(await search.locator('.sb-list button[data-id="view.frameAll"] .fm-key').innerText()).toBe('Home');
      await win.keyboard.press('Enter');
      await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(0);
      await expect.poll(async () => (await shot()).equals(framed), { timeout: 10_000 }).toBe(true);

      // Edit › Search… opens the same box without a key; Esc closes it
      const clicked = await app.evaluate(({ Menu }, [top, label]) => {
        const item = Menu.getApplicationMenu()?.items.find((i) => i.label === top)?.submenu?.items.find((i) => i.label === label);
        if (!item?.enabled) return false;
        (item.click as () => void)();
        return true;
      }, [TEXT.menu.edit, TEXT.menu.search] as const);
      expect(clicked).toBe(true);
      await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(1);
      await win.keyboard.press('Escape');
      await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(0);

      // With nothing selected, "delete" lights Delete grayed with the reason; Enter does nothing and the box stays
      expect(await win.locator('#status-selection').innerText()).toBe(TEXT.status.nothingSelected);
      await win.keyboard.press('F3');
      await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(1);
      await win.keyboard.type('delete');
      await expect.poll(lit, { timeout: 10_000 }).toBe('object.delete');
      const del = search.locator('.sb-list button[data-id="object.delete"]');
      expect(await del.getAttribute('class')).toMatch(/\boff\b/);
      expect(await del.getAttribute('title')).toBe(TEXT.menu.needsParts);
      await win.keyboard.press('Enter');
      await nextFrame(win);
      expect(await search.count()).toBe(1);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      // A click outside closes it
      await win.mouse.click(Math.round(box.x + box.width - 40), Math.round(box.y + box.height - 40));
      await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(0);

      // Duplicate rebound to Shift+K in Preferences: F3's "duplicate" row shows Shift+K
      const dupKey = (): Promise<string | null> => win.evaluate(() => document.querySelector<HTMLElement>('#view .search-box button[data-id="object.duplicate"] .fm-key')?.innerText ?? null);
      await win.keyboard.press('F3');
      await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(1);
      await win.keyboard.type('duplicate');
      await expect.poll(dupKey, { timeout: 10_000 }).toBe('Shift+D');
      await win.keyboard.press('Escape');
      await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(0);
      await win.keyboard.press('Control+Comma');
      await expect.poll(() => app!.windows().some((p) => p.url().endsWith('prefs.html')), { timeout: 10_000 }).toBe(true);
      const prefs = app.windows().find((p) => p.url().endsWith('prefs.html'))!;
      await expect.poll(() => prefs.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await prefs.locator('#filter').fill('duplicate');
      const row = prefs.locator('.krow[data-action="object.duplicate"]');
      await row.locator('.chord > button').first().click();
      await expect.poll(() => row.locator('button.capturing').count(), { timeout: 10_000 }).toBe(1);
      await prefs.keyboard.press('Shift+K');
      const shiftK = [{ action: 'object.duplicate', context: 'object', chords: [{ code: 'KeyK', shift: true }] }];
      await expect.poll(() => JSON.parse(readFileSync(join(settingsDir, 'settings.json'), 'utf8')).keymap, { timeout: 10_000 }).toEqual(shiftK);
      await win.mouse.move(...at);
      await win.keyboard.press('F3');
      await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(1);
      await win.keyboard.type('duplicate');
      await expect.poll(dupKey, { timeout: 10_000 }).toBe('Shift+K');
      // A keymap change while the box is open shows in it at once
      await win.evaluate(() => window.drydock.updateSettings({ keymap: [{ action: 'object.duplicate', context: 'object', chords: [{ code: 'KeyJ', shift: true }] }] }));
      await expect.poll(dupKey, { timeout: 10_000 }).toBe('Shift+J');
      expect(await win.evaluate(() => document.activeElement?.classList.contains('sb-field'))).toBe(true);
      await win.keyboard.press('Escape');
      await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(0);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM));
    }
  });

  it('hide and lock: H, A, Home, Alt+H, Shift+H, Lock Selected, the saved flag, Claude in edit mode and over Inset, undo, local view, the measure snap', async () => {
    // Hull #1 in the middle, Mesh #2 beside it, Mesh #3 under the hull off its center, so from the top only the hull shows over it.
    const path = join(dir, 'Flags.SoH');
    const hullBox = api.box([-10, -20, -5], [10, 20, 5]);
    const underBox = api.box([-6, -6, -12], [-2, -2, -8]);
    writeFileSync(path, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Flags'), [
      api.addPartOfType('Hull', { faces: hullBox }),
      api.addPartOfType('Mesh', { faces: api.box([12, -2, -2], [14, 2, 2]) }),
      api.addPartOfType('Mesh', { faces: underBox }),
    ]).design));
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-claude-'));
    writeFileSync(join(claudeDir, 'settings.json'), JSON.stringify({ claudeEndpoint: true }));
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: claudeDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const env = Object.fromEntries(Object.entries(process.env).filter((e): e is [string, string] => e[1] !== undefined));
      await expect.poll(() => existsSync(join(claudeDir, 'mcp-endpoint.json')), { timeout: 30_000 }).toBe(true);
      for (let attempt = 0; client === null; attempt++) {
        const c = new Client({ name: 'drydock-smoke', version: '0' });
        try {
          await c.connect(new StdioClientTransport({ command: process.execPath, args: [LAUNCHER], env: { ...env, DRYDOCK_USER_DATA: claudeDir } }));
          client = c;
        } catch (err) {
          await c.close().catch(() => undefined);
          if (attempt >= 20) throw err;
          await new Promise((r) => setTimeout(r, 500));
        }
      }
      const call = (name: string, args: Record<string, unknown> = {}) => client!.callTool({ name, arguments: args }, undefined, { timeout: 30_000 });
      /** The selected part ids, as Claude's get_selection names them. */
      const picked = async (): Promise<number[]> => [...textOf(await call('get_selection')).matchAll(/(\d+) \((?:Hull|Mesh)/g)].map((m) => Number(m[1]));
      const selected = (): Promise<string> => win.locator('#status-selection').innerText();
      const status = (): Promise<string> => win.locator('#status-message').innerText();
      const localNote = win.locator('#model-header [data-note="local-view"]');
      /** Clicks the app menu's item at `path` as a person would: 'clicked', or 'grayed' or 'none' and nothing done. */
      const menuClick = (path: readonly string[]): Promise<string> =>
        app!.evaluate(({ Menu }, path) => {
          let items = Menu.getApplicationMenu()?.items ?? [];
          let item: Electron.MenuItem | undefined;
          for (const label of path) {
            item = items.find((i) => i.label === label);
            items = item?.submenu?.items ?? [];
          }
          if (!item) return 'none';
          if (!item.enabled) return 'grayed';
          (item.click as () => void)();
          return 'clicked';
        }, path);
      const measured = async (): Promise<number[][]> => JSON.parse((await win.evaluate(() => document.getElementById('view')?.dataset.measure)) ?? '{"points":[]}').points;
      await win.locator('#tabs button[data-id="model"]').click();
      const box = (await win.locator('#view canvas').boundingBox())!;
      const top = async (faces: readonly api.Face[]) => {
        await win.keyboard.press('Home');
        await win.keyboard.press('Numpad7');
        await nextFrame(win);
        return rightViewProjector(win, faces, 'top');
      };
      let at = await top(hullBox);
      const clickAt = async (p: readonly number[], shift = false): Promise<void> => {
        if (shift) await win.keyboard.down('Shift');
        await win.mouse.click(...at(p));
        if (shift) await win.keyboard.up('Shift');
      };

      // Local view first, on a clean history: Numpad / shows the fin alone and says so; again, all is back; no step.
      await clickAt([13, 0, 2]);
      await expect.poll(selected, { timeout: 10_000 }).toContain(await named(win, 2));
      await win.keyboard.press('NumpadDivide');
      await expect.poll(() => localNote.isVisible(), { timeout: 10_000 }).toBe(true);
      expect(textOf(await call('render_view', { view: 'window', size: 96, as_user: true }))).toMatch(/2 parts outside the user's local view were left out/);
      await win.keyboard.press('NumpadDivide');
      await expect.poll(() => localNote.isVisible(), { timeout: 10_000 }).toBe(false);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      await noStepLeft(win, app);

      // Hull and fin selected, H: both gone from the view and the selection, one step.
      await clickAt([0, 0, 5]);
      await expect.poll(selected, { timeout: 10_000 }).toContain(await named(win, 1));
      await clickAt([13, 0, 2], true);
      await expect.poll(picked, { timeout: 10_000 }).toEqual([1, 2]);
      await win.keyboard.press('h');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.menu.hideStep));
      await expect.poll(picked, { timeout: 10_000 }).toEqual([]);
      // A selects only the shown part; Home frames it alone, so the view's middle is on it.
      await win.keyboard.press('a');
      await expect.poll(picked, { timeout: 10_000 }).toEqual([3]);
      await win.keyboard.press('Alt+a');
      at = await top(underBox);
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(selected, { timeout: 10_000 }).toContain(await named(win, 3));
      // Alt+H shows them and adds them to the (cleared) selection; Shift+H hides the rest; Alt+H again adds what it shows.
      await win.keyboard.press('Alt+a');
      await expect.poll(picked, { timeout: 10_000 }).toEqual([]);
      await win.keyboard.press('Alt+h');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.menu.showStep));
      await expect.poll(picked, { timeout: 10_000 }).toEqual([1, 2]);
      await win.keyboard.press('Shift+h');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.menu.hideStep));
      expect(api.isHidden(api.getPart(api.loadDesign(await savedBytes(win, path)), 3)!)).toBe(true);
      await win.keyboard.press('Alt+h');
      await expect.poll(picked, { timeout: 10_000 }).toEqual([1, 2, 3]);

      // Lock Selected on the hull: it still draws (its name shows on hover), a click on it takes the part behind,
      // a click where nothing is behind takes nothing, and a box over it leaves it out.
      at = await top(hullBox);
      await clickAt([0, 0, 5]);
      await expect.poll(selected, { timeout: 10_000 }).toContain(await named(win, 1));
      await expect.poll(() => menuClick([TEXT.menu.object, TEXT.menu.showHide, TEXT.menu.lockSelected]), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.menu.lockStep));
      await expect.poll(picked, { timeout: 10_000 }).toEqual([]);
      await win.mouse.move(...at([5, 10, 5]));
      await expect.poll(() => win.locator('#tooltip').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      await clickAt([-4, -4, 5]);
      await expect.poll(selected, { timeout: 10_000 }).toContain(await named(win, 3));
      await clickAt([5, 10, 5]);
      await expect.poll(picked, { timeout: 10_000 }).toEqual([]);
      await win.mouse.move(...at([-10.5, -21, 5]));
      await win.mouse.down();
      await win.mouse.move(...at([10.5, 21, 5]), { steps: 6 });
      await win.mouse.up();
      await expect.poll(picked, { timeout: 10_000 }).toEqual([3]);
      await expect.poll(() => menuClick([TEXT.menu.object, TEXT.menu.showHide, TEXT.menu.unlockAll]), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.menu.unlockStep));

      // The measure tool's Ctrl snaps to the fin's corner; with the fin hidden it doesn't, and the saved file keeps the flag.
      const ctrlMeasure = async (): Promise<number[]> => {
        await win.keyboard.press('Escape');
        await win.keyboard.down('Control');
        await win.mouse.click(at([14, 2, 2])[0] + 4, at([14, 2, 2])[1] + 4);
        await win.keyboard.up('Control');
        await expect.poll(async () => (await measured()).length, { timeout: 10_000 }).toBe(1);
        return (await measured())[0]!;
      };
      const isCorner = (p: number[]): boolean => [14, 2, 2].every((v, k) => Math.abs(p[k]! - v) < 1e-3);
      await win.locator('#tools button[data-tool="measure"]').click();
      expect(isCorner(await ctrlMeasure())).toBe(true);
      await win.keyboard.press('Escape');
      await win.locator('#tools button[data-tool="measure"]').click();
      await clickAt([13, 0, 2]);
      await expect.poll(selected, { timeout: 10_000 }).toContain(await named(win, 2));
      await win.keyboard.press('h');
      await expect.poll(picked, { timeout: 10_000 }).toEqual([]);
      await win.locator('#tools button[data-tool="measure"]').click();
      expect(isCorner(await ctrlMeasure())).toBe(false);
      await win.keyboard.press('Escape');
      await win.locator('#tools button[data-tool="measure"]').click();
      const saved = api.loadDesign(await savedBytes(win, path));
      expect([1, 2, 3].map((id) => api.isHidden(api.getPart(saved, id)!))).toEqual([false, true, false]);

      // In edit mode on the hull, Claude hides it: back in object mode with the status line; its undo brings the hull
      // back drawn and unselected.
      await clickAt([0, 0, 5]);
      await expect.poll(selected, { timeout: 10_000 }).toContain(await named(win, 1));
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.part, { timeout: 10_000 }).toBe(1);
      expect(textOf(await call('hide_or_lock_parts', { ids: [1], flags: { hidden: true } }))).not.toMatch(/refused|error/i);
      await expect.poll(() => editState(win), { timeout: 10_000 }).toBeNull();
      await expect.poll(status, { timeout: 10_000 }).toContain(TEXT.model.leftHidden);
      await win.keyboard.press('Control+Z');
      await expect.poll(picked, { timeout: 10_000 }).toEqual([]);
      await clickAt([0, 0, 5]);
      await expect.poll(selected, { timeout: 10_000 }).toContain(await named(win, 1));

      // Inset open on the hull's faces, then Claude hides the hull: the tool closes with one status line and no step of its own.
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.part, { timeout: 10_000 }).toBe(1);
      await win.keyboard.press('3');
      await win.keyboard.press('a');
      await expect.poll(async () => (await editState(win))?.picked ?? 0, { timeout: 10_000 }).toBeGreaterThan(0);
      await win.keyboard.press('i');
      const panel = win.locator('#tool-panel');
      await expect.poll(() => panel.getAttribute('data-tool'), { timeout: 10_000 }).toBe('inset');
      const before = await undoLabelOf(app);
      await call('hide_or_lock_parts', { ids: [1], flags: { hidden: true } });
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      await expect.poll(() => editState(win), { timeout: 10_000 }).toBeNull();
      await expect.poll(status, { timeout: 10_000 }).toContain(TEXT.model.leftHidden);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(before);
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM));
    }
  });
  it('outliner: the Parts group lists the parts; click, Ctrl+click, the eye, a rename by double-click and its undo, the filter then H, edit mode, a part gone mid-rename, and 5,000 parts', async () => {
    const path = join(dir, 'Outliner.SoH');
    const hullBox = api.box([-10, -20, -5], [10, 20, 5]);
    writeFileSync(path, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Outliner'), [
      api.addPartOfType('Hull', { faces: hullBox }),
      api.addPartOfType('Mesh', { faces: api.box([12, -2, -2], [14, 2, 2]) }),
      api.addPartOfType('Mesh', { faces: api.box([-6, -6, -12], [-2, -2, -8]) }),
      api.addPartOfType('Turret', { faces: api.box([20, -2, -2], [22, 2, 2]) }),
    ]).design));
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-claude-'));
    writeFileSync(join(claudeDir, 'settings.json'), JSON.stringify({ claudeEndpoint: true }));
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: claudeDir, DRYDOCK_WATCH_PID: WATCH },
      });
      let win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const env = Object.fromEntries(Object.entries(process.env).filter((e): e is [string, string] => e[1] !== undefined));
      await expect.poll(() => existsSync(join(claudeDir, 'mcp-endpoint.json')), { timeout: 30_000 }).toBe(true);
      for (let attempt = 0; client === null; attempt++) {
        const c = new Client({ name: 'drydock-smoke', version: '0' });
        try {
          await c.connect(new StdioClientTransport({ command: process.execPath, args: [LAUNCHER], env: { ...env, DRYDOCK_USER_DATA: claudeDir } }));
          client = c;
        } catch (err) {
          await c.close().catch(() => undefined);
          if (attempt >= 20) throw err;
          await new Promise((r) => setTimeout(r, 500));
        }
      }
      const call = (name: string, args: Record<string, unknown> = {}) => client!.callTool({ name, arguments: args }, undefined, { timeout: 30_000 });
      const picked = async (): Promise<number[]> => [...textOf(await call('get_selection')).matchAll(/(\d+) \((?:Hull|Mesh)/g)].map((m) => Number(m[1]));
      await win.locator('#tabs button[data-id="model"]').click();
      const outliner = win.locator('#outliner');
      const row = (id: number) => outliner.locator(`.ol-row[data-part="${id}"]`);
      const label = (id: number): Promise<string> => row(id).locator('.ol-name').innerText();

      // Every part listed, in id order, under Parts at the top of the right panel.
      await expect.poll(() => outliner.getAttribute('data-count'), { timeout: 10_000 }).toBe('4');
      // (The running tool's options stand over it, seen only while a tool is open.)
      expect(await win.locator('#model-right .grp:visible').first().getAttribute('data-group')).toBe('parts');
      expect(await label(1)).toBe(await named(win, 1));

      // A click selects, Ctrl+click adds; no undo step.
      await row(1).locator('.ol-name').click();
      await expect.poll(picked, { timeout: 10_000 }).toEqual([1]);
      await row(2).locator('.ol-name').click({ modifiers: ['Control'] });
      await expect.poll(picked, { timeout: 10_000 }).toEqual([1, 2]);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      await expect.poll(() => row(2).getAttribute('class'), { timeout: 10_000 }).toMatch(/\bactive\b/);

      // The eye hides part 3 as H does, one step; its row shows the closed eye, and a click on it selects nothing.
      await row(3).locator('button[data-action="shown"]').click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.menu.hideStep));
      await expect.poll(() => row(3).locator('button[data-action="shown"]').getAttribute('aria-pressed'), { timeout: 10_000 }).toBe('false');
      await row(3).locator('.ol-name').click();
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 10_000 }).toContain(TEXT.outliner.cantSelectHidden);
      expect(await picked()).toEqual([1, 2]);

      // Double-click, type a name, Enter: the row, the hover name and Claude's list_parts say it; one step.
      await row(1).locator('.ol-name').dblclick();
      await win.keyboard.type('Bridge');
      await win.keyboard.press('Enter');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Rename Part'));
      await expect.poll(() => label(1), { timeout: 10_000 }).toBe('Bridge');
      expect(textOf(await call('list_parts'))).toMatch(/^1 "Bridge" Hull/m);
      await win.keyboard.press('Home');
      await win.keyboard.press('Numpad7');
      await nextFrame(win);
      const at = await rightViewProjector(win, hullBox, 'top');
      await win.mouse.move(...at([0, 10, 5]));
      await expect.poll(() => win.locator('#tooltip').innerText(), { timeout: 10_000 }).toContain('Bridge');

      // The filter keeps the rows whose label holds its words. A row click takes the keys back from it: H hides the
      // part, and the filter's text stays.
      const filter = outliner.locator('.ol-filter input');
      await filter.fill('bri');
      await expect.poll(() => outliner.getAttribute('data-count'), { timeout: 10_000 }).toBe('1');
      await row(1).locator('.ol-name').click();
      await expect.poll(picked, { timeout: 10_000 }).toEqual([1]);
      await win.keyboard.press('h');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.menu.hideStep));
      expect(await filter.inputValue()).toBe('bri');
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Rename Part'));
      await filter.fill('');
      await expect.poll(() => outliner.getAttribute('data-count'), { timeout: 10_000 }).toBe('4');

      // Undo takes the name away (a row click first, so the keys leave the filter).
      await row(1).locator('.ol-name').click();
      await expect.poll(picked, { timeout: 10_000 }).toEqual([1]);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => label(1), { timeout: 10_000 }).toBe(await named(win, 1));
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.menu.hideStep));

      // In edit mode on the hull: its own row changes nothing; the fin's row moves edit mode to the fin with an empty
      // pick; the turret's row, a part edit mode can't open on, leaves edit mode and selects it. No step.
      await win.mouse.move(...at([0, 10, 5]));
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.part, { timeout: 10_000 }).toBe(1);
      await win.keyboard.press('a');
      await expect.poll(async () => (await editState(win))?.picked ?? 0, { timeout: 10_000 }).toBeGreaterThan(0);
      await row(1).locator('.ol-name').click();
      await nextFrame(win);
      expect((await editState(win))?.part).toBe(1);
      expect((await editState(win))?.picked ?? 0).toBeGreaterThan(0);
      await row(2).locator('.ol-name').click();
      await expect.poll(async () => (await editState(win))?.part, { timeout: 10_000 }).toBe(2);
      expect((await editState(win))?.picked).toBe(0);
      await row(4).locator('.ol-name').click();
      await expect.poll(() => editState(win), { timeout: 10_000 }).toBeNull();
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 4));
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undoThis(TEXT.menu.hideStep));

      // Claude deletes part 2 while its rename field is open: Enter says the part is gone, and adds no step.
      await row(2).locator('.ol-name').dblclick();
      await win.keyboard.type('Fin');
      await call('delete_part', { id: 2 });
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).not.toBe(TEXT.menu.undoThis(TEXT.menu.hideStep));
      const before = await undoLabelOf(app);
      expect(await outliner.locator('.ol-rename').inputValue()).toBe('Fin');
      await win.keyboard.press('Enter');
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 10_000 }).toContain(TEXT.outliner.partGone);
      await expect.poll(() => outliner.getAttribute('data-count'), { timeout: 10_000 }).toBe('3');
      // The double-click's first click selected part 2, which went with it: part 1 for the keyed move that proves no step.
      await row(1).locator('.ol-name').click();
      await expect.poll(picked, { timeout: 10_000 }).toEqual([1]);
      // A keyed move and its undo go through the same port after anything posted before: back on Claude's delete, so
      // the refused rename sent no step.
      await win.mouse.move(...at([0, 10, 5])); // G moves from the pointer in the view
      for (const k of ['g', 'x', '1', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(before);
      await killApp();

      // 5,000 parts: the list draws a screenful of rows, and scrolled to the end it shows the last part.
      const big = join(dir, 'Outliner5000.SoH');
      const adds = Array.from({ length: 5000 }, (_, i) => api.addPartOfType('Mesh', { faces: api.box([(i % 50) * 2, Math.floor(i / 50) * 2, 0], [(i % 50) * 2 + 1, Math.floor(i / 50) * 2 + 1, 1]) }));
      writeFileSync(big, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Outliner5000'), adds).design));
      app = await launch({
        args: ['.', big, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: claudeDir, DRYDOCK_WATCH_PID: WATCH },
      });
      win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      const list = win.locator('#outliner'); // the new window's
      const box5000 = (await win.locator('#view canvas').boundingBox())!;
      await expect.poll(() => list.getAttribute('data-count'), { timeout: 30_000 }).toBe('5000');
      expect(await list.locator('.ol-row').count()).toBeLessThan(60);
      await list.locator('.ol-list').evaluate((el) => {
        el.scrollTop = el.scrollHeight;
      });
      await expect.poll(() => list.locator('.ol-row[data-part="5000"]').isVisible(), { timeout: 10_000 }).toBe(true);
      expect(await list.locator('.ol-row').count()).toBeLessThan(60);
      const statusSel = (): Promise<string> => win.locator('#status-selection').innerText();
      const bigRow = (id: number) => list.locator(`.ol-row[data-part="${id}"] .ol-name`);
      const lastName = (await bigRow(5000).textContent())!;
      // A selection made in the view scrolls the active row into sight: back at the top, A makes part 5000 active.
      await list.locator('.ol-list').evaluate((el) => {
        el.scrollTop = 0;
      });
      await expect.poll(() => list.locator('.ol-row[data-part="5000"]').count(), { timeout: 10_000 }).toBe(0);
      await win.mouse.move(box5000.x + box5000.width / 2, box5000.y + box5000.height / 2);
      await win.keyboard.press('a');
      await expect.poll(statusSel, { timeout: 10_000 }).toBe(TEXT.status.selected(5000, lastName));
      await expect.poll(() => list.locator('.ol-row[data-part="5000"]').isVisible(), { timeout: 10_000 }).toBe(true);
      // Shift+click takes the range from the active row.
      await win.keyboard.press('Alt+a');
      await list.locator('.ol-list').evaluate((el) => {
        el.scrollTop = 0;
      });
      await bigRow(1).click();
      await bigRow(5).click({ modifiers: ['Shift'] });
      await expect.poll(statusSel, { timeout: 10_000 }).toBe(TEXT.status.selected(5, await named(win, 5)));
      // In local view on parts 1 and 3, a row outside it selects nothing and says why; a range leaves those rows out.
      await bigRow(1).click();
      await bigRow(3).click({ modifiers: ['Control'] });
      await win.keyboard.press('NumpadDivide');
      await expect.poll(() => win.locator('#model-header [data-note="local-view"]').isVisible(), { timeout: 10_000 }).toBe(true);
      await bigRow(2).click();
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 10_000 }).toContain(withKeys(TEXT.outliner.cantSelectOutside, KEYMAP));
      await bigRow(1).click();
      await bigRow(3).click({ modifiers: ['Shift'] });
      await expect.poll(statusSel, { timeout: 10_000 }).toBe(TEXT.status.selected(2, await named(win, 3)));
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM));
    }
  });

  it('display modes: Alt+Z boxes through the hull, Shift+Z picks by a click on the outline, face orientation shows a part built inside out red, the overlay and a preview in each mode, a toggle mid-move, Preferences › View for new windows, no undo step', async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-display-'));
    const path = join(settingsDir, 'Display.SoH');
    // Hull #1 in the middle, Mesh #2 beside it, Mesh #3 under the hull, so from the top only the hull shows over it,
    // and Mesh #4 built inside out (each triangle's corners the other way round), on the hull's port side.
    const hullBox = api.box([-10, -20, -5], [10, 20, 5]);
    const insideOut = (api.box([-22, -4, -3], [-14, 4, 3]) as api.Face[]).map((f) => ({ ...f, tris: f.tris.map((t) => [t[0], t[2], t[1]]) })) as unknown as api.Face[];
    writeFileSync(path, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Display'), [
      api.addPartOfType('Hull', { faces: hullBox }),
      api.addPartOfType('Mesh', { faces: api.box([12, -2, -2], [14, 2, 2]) }),
      api.addPartOfType('Mesh', { faces: api.box([-6, -6, -12], [-2, -2, -8]) }),
      api.addPartOfType('Mesh', { faces: insideOut }),
    ]).design));
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      /** The selected parts, as the Outliner marks them. */
      const picked = async (): Promise<number[]> =>
        (await win.locator('#outliner .ol-row.selected').evaluateAll((els) => els.map((e) => Number((e as HTMLElement).dataset.part)))).sort((a, b) => a - b);
      const toggle = (page: Page, name: string) => page.locator(`#model-header button[data-display="${name}"]`);
      const pressed = (page: Page, name: string): Promise<string | null> => toggle(page, name).getAttribute('aria-pressed');
      await win.keyboard.press('Home');
      await win.keyboard.press('Numpad7');
      await nextFrame(win);
      const at = await rightViewProjector(win, hullBox, 'top');
      /** A drag from nothing picked: a box, never a move. */
      const boxOver = async (from: readonly number[], to: readonly number[]): Promise<void> => {
        await win.keyboard.press('Alt+a');
        await win.mouse.move(...at(from));
        await win.mouse.down();
        await win.mouse.move(...at(to), { steps: 6 });
        await win.mouse.up();
      };
      const clean = await undoLabelOf(app);

      // Solid: a box over the hull where Mesh #3 lies under it takes the hull alone. Alt+Z: the same box takes both.
      await boxOver([-8, -8, 5], [0, 0, 5]);
      await expect.poll(picked, { timeout: 10_000 }).toEqual([1]);
      await win.keyboard.press('Alt+z');
      await expect.poll(() => pressed(win, 'xray'), { timeout: 10_000 }).toBe('true');
      await boxOver([-8, -8, 5], [0, 0, 5]);
      await expect.poll(picked, { timeout: 10_000 }).toEqual([1, 3]);
      await win.keyboard.press('Alt+z');
      await expect.poll(() => pressed(win, 'xray'), { timeout: 10_000 }).toBe('false');

      // Shift+Z: wireframe. A click just inside the fin's outline takes it; a click there again takes nothing behind it.
      await win.keyboard.press('Shift+z');
      await expect.poll(() => pressed(win, 'wireframe'), { timeout: 10_000 }).toBe('true');
      await win.keyboard.press('Alt+a');
      await win.mouse.click(...at([13.8, 1.8, 2]));
      await expect.poll(picked, { timeout: 10_000 }).toEqual([2]);
      await win.keyboard.press('Shift+z');
      await expect.poll(() => pressed(win, 'wireframe'), { timeout: 10_000 }).toBe('false');

      // The header's Face Orientation: the part built inside out shows red, where solid shows none.
      const reds = async (): Promise<number> => {
        await nextFrame(win);
        const img = readPng(await win.locator('#view canvas').screenshot());
        let n = 0;
        for (let y = 0; y < img.height; y++) for (let x = 0; x < img.width; x++) {
          const [r, g, b] = img.at(x, y);
          if (r! > 200 && g! < 130 && b! < 130) n++;
        }
        return n;
      };
      await win.keyboard.press('Alt+a');
      const solidReds = await reds();
      await toggle(win, 'face-orientation').click();
      await expect.poll(() => pressed(win, 'face-orientation'), { timeout: 10_000 }).toBe('true');
      await expect.poll(reds, { timeout: 10_000 }).toBeGreaterThan(solidReds + 500);
      await toggle(win, 'face-orientation').click();
      await expect.poll(() => pressed(win, 'face-orientation'), { timeout: 10_000 }).toBe('false');
      // No toggle is an undo step.
      expect(await undoLabelOf(app)).toBe(clean);

      // In each mode, Tab shows the edit overlay's points and edges, and Inset opens with its preview drawn.
      const panel = win.locator('#tool-panel');
      for (const keys of [[], ['Shift+z'], ['Shift+z', 'Alt+z'], ['Alt+z']]) {
        for (const k of keys) await win.keyboard.press(k);
        await win.keyboard.press('Alt+a');
        await win.mouse.click(...at([0, 10, 5]));
        await expect.poll(picked, { timeout: 10_000 }).toEqual([1]);
        await win.keyboard.press('Tab');
        await expect.poll(async () => (await editState(win))?.drawn.edges ?? 0, { timeout: 10_000 }).toBeGreaterThan(0);
        // The hull's top face, then Inset.
        await win.keyboard.press('3');
        await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
        await win.mouse.click(...at([0, 10, 5]));
        await expect.poll(async () => (await editState(win))?.picked ?? 0, { timeout: 10_000 }).toBeGreaterThan(0);
        await win.keyboard.press('i');
        await expect.poll(() => panel.getAttribute('data-tool'), { timeout: 10_000 }).toBe('inset');
        await expect.poll(() => win.evaluate(() => document.getElementById('view')?.dataset.previewBox ?? null), { timeout: 20_000 }).not.toBeNull();
        await win.keyboard.press('Escape');
        await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
        await win.keyboard.press('Tab');
        await expect.poll(() => editState(win), { timeout: 10_000 }).toBeNull();
        for (const k of [...keys].reverse()) await win.keyboard.press(k);
      }
      expect(await undoLabelOf(app)).toBe(clean);

      // The header's X-Ray clicked during a G move changes the drawing; the move goes on and Enter puts it down, one step.
      await win.keyboard.press('Alt+a');
      await win.mouse.click(...at([13, 0, 2]));
      await expect.poll(picked, { timeout: 10_000 }).toEqual([2]);
      await win.mouse.move(...at([13, 0, 2]));
      await win.keyboard.press('g');
      await win.mouse.move(...at([13, 6, 2]), { steps: 4 });
      await toggle(win, 'xray').click();
      await expect.poll(() => pressed(win, 'xray'), { timeout: 10_000 }).toBe('true');
      // The move wasn't put down (no step yet); it goes on following the pointer back over the view.
      expect(await undoLabelOf(app)).toBe(clean);
      await win.mouse.move(...at([13, 8, 2]), { steps: 4 });
      await win.keyboard.press('Enter');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).not.toBe(clean);
      const moved = api.getPart(api.loadDesign(await savedBytes(win, path)), 2)!;
      expect(Math.min(...moved.faces.flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[1]!))))).toBeGreaterThan(2);

      // Preferences › View: wireframe for new windows. A new window starts in wireframe; this one keeps its own.
      await win.keyboard.press('Control+Comma');
      await expect.poll(() => app!.windows().some((p) => p.url().endsWith('prefs.html')), { timeout: 10_000 }).toBe(true);
      const prefs = app.windows().find((p) => p.url().endsWith('prefs.html'))!;
      await expect.poll(() => prefs.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await prefs.locator('#tab-view').click();
      await prefs.locator('#view-wireframe').check();
      await expect.poll(() => JSON.parse(readFileSync(join(settingsDir, 'settings.json'), 'utf8')).view, { timeout: 10_000 }).toEqual({ shading: 'wireframe', xray: false, faceOrientation: false });
      await prefs.close();
      expect(await pressed(win, 'wireframe')).toBe('false');
      // A new window: a second launch, then New Design in its empty pane.
      const second = await newDesignWindow(app);
      await second.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => pressed(second, 'wireframe'), { timeout: 10_000 }).toBe('true');
      expect([await pressed(win, 'wireframe'), await pressed(win, 'xray')]).toEqual(['false', 'true']);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM));
    }
  });

  it('the E1 pass: a key rebound in Preferences works in a second window; F3 shows and runs it; hidden, renamed and saved, the part reopens hidden and named; display modes stay with their window', async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-e1-'));
    const first = join(settingsDir, 'First.SoH');
    const second = join(settingsDir, 'Second.SoH');
    const design = (name: string): Uint8Array => api.saveDesign(api.applyEdits(api.newDesign('spacecraft', name), [
      api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
      api.addPartOfType('Mesh', { faces: api.box([12, -2, -2], [14, 2, 2]) }),
      api.addPartOfType('Mesh', { faces: api.box([-14, -2, -2], [-12, 2, 2]) }),
    ]).design);
    writeFileSync(first, design('First'));
    writeFileSync(second, design('Second'));
    const settingsFile = () => JSON.parse(readFileSync(join(settingsDir, 'settings.json'), 'utf8')) as { keymap: KeyOverride[] };
    const start = async (path: string): Promise<Page> => {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      return win;
    };
    const row = (page: Page, id: number) => page.locator(`#outliner .ol-row[data-part="${id}"]`);
    const shown = (page: Page, id: number): Promise<string | null> => row(page, id).locator('button[data-action="shown"]').getAttribute('aria-pressed');
    const selected = async (page: Page): Promise<number[]> =>
      (await page.locator('#outliner .ol-row.selected').evaluateAll((els) => els.map((e) => Number((e as HTMLElement).dataset.part)))).sort((a, b) => a - b);
    const pressed = (page: Page, name: string): Promise<string | null> => page.locator(`#model-header button[data-display="${name}"]`).getAttribute('aria-pressed');
    try {
      const win = await start(first);

      // Preferences: Hide Selected captured on J in object mode, written to the settings file.
      await win.keyboard.press('Control+Comma');
      await expect.poll(() => app!.windows().some((p) => p.url().endsWith('prefs.html')), { timeout: 10_000 }).toBe(true);
      const prefs = app!.windows().find((p) => p.url().endsWith('prefs.html'))!;
      await expect.poll(() => prefs.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await prefs.locator('#filter').fill(TEXT.actions['object.hide']);
      const hideRow = prefs.locator('.krow[data-action="object.hide"]');
      await hideRow.locator('.chord > button').first().click();
      await expect.poll(() => hideRow.locator('button.capturing').count(), { timeout: 10_000 }).toBe(1);
      await prefs.keyboard.press('j');
      const rebound: KeyOverride[] = [{ action: 'object.hide', context: 'object', chords: [{ code: 'KeyJ' }] }];
      await expect.poll(() => settingsFile().keymap, { timeout: 10_000 }).toEqual(rebound);
      await prefs.close();

      // A second window from File › Open in New Window opens the second design (the Open dialog stubbed).
      await app!.evaluate(({ dialog, Menu }, [path, file, item]) => {
        dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [path] })) as unknown as typeof dialog.showOpenDialog;
        const it = Menu.getApplicationMenu()?.items.find((i) => i.label === file)?.submenu?.items.find((i) => i.label === item);
        (it!.click as () => void)();
      }, [second, TEXT.menu.file, TEXT.menu.openInNewWindow] as const);
      await expect.poll(() => app!.windows().filter((p) => p.url().endsWith('index.html')).length, { timeout: 10_000 }).toBe(2);
      const other = app!.windows().find((p) => p !== win && p.url().endsWith('index.html'))!;
      await expect.poll(() => other.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await other.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => other.locator('#outliner').getAttribute('data-count'), { timeout: 30_000 }).toBe('3');

      // There, H no longer hides; J does, as one step.
      await row(other, 2).locator('.ol-name').click();
      await expect.poll(() => selected(other), { timeout: 10_000 }).toEqual([2]);
      // H, then a move by keys and its undo: the keys reach the page in order, so once the undo leaves plain "Undo",
      // H made no step before the move (a hide would also have left nothing selected to move).
      /** The undo label of the newest design window (the second), from the document states the page sends main. */
      const otherUndo = (): Promise<string | null> =>
        app!.evaluate((_e, t) => {
          const ids = designPages().map((w) => w.id);
          const labels = (globalThis as { undoLabels?: Record<number, string | null> }).undoLabels ?? {};
          const label = labels[Math.max(...ids)];
          return label == null ? t.undo : `${t.undoPrefix}${label}`;
        }, { undo: TEXT.menu.undo, undoPrefix: TEXT.menu.undoThis('') });
      await other.keyboard.press('h');
      for (const k of ['g', 'x', '1', 'Enter']) await other.keyboard.press(k);
      await expect.poll(otherUndo, { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      await other.keyboard.press('Control+Z');
      await expect.poll(otherUndo, { timeout: 10_000 }).toBe(TEXT.menu.undo);
      expect(await shown(other, 2)).toBe('true');
      expect(await selected(other)).toEqual([2]);
      await other.keyboard.press('j');
      await expect.poll(() => shown(other, 2), { timeout: 10_000 }).toBe('false');
      expect(await selected(other)).toEqual([]);

      // F3 there lists Hide Selected with J, and runs Show Hidden by name: the part comes back, selected.
      const box = (await other.locator('#view canvas').boundingBox())!;
      await other.mouse.move(Math.round(box.x + box.width / 3), Math.round(box.y + box.height / 3));
      const search = other.locator('#view .search-box');
      const lit = (): Promise<string | null> => other.evaluate(() => document.querySelector<HTMLElement>('#view .search-box .sb-list button.lit')?.dataset.id ?? null);
      await other.keyboard.press('F3');
      await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(1);
      await other.keyboard.type(TEXT.actions['object.hide'].toLowerCase());
      await expect.poll(lit, { timeout: 10_000 }).toBe('object.hide');
      expect(await search.locator('.sb-list button[data-id="object.hide"] .fm-key').innerText()).toBe('J');
      await other.keyboard.press('Escape');
      await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(0);
      await other.keyboard.press('F3');
      await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(1);
      await other.keyboard.type(TEXT.actions['object.showHidden'].toLowerCase());
      await expect.poll(lit, { timeout: 10_000 }).toBe('object.showHidden');
      await other.keyboard.press('Enter');
      await expect.poll(() => shown(other, 2), { timeout: 10_000 }).toBe('true');
      expect(await selected(other)).toEqual([2]);
      await other.keyboard.press('j');
      await expect.poll(() => shown(other, 2), { timeout: 10_000 }).toBe('false');

      // The Outliner renames part 1 by a double-click.
      await row(other, 1).locator('.ol-name').dblclick();
      await other.keyboard.type('Keel');
      await other.keyboard.press('Enter');
      await expect.poll(() => row(other, 1).locator('.ol-name').innerText(), { timeout: 10_000 }).toContain('Keel');

      // Shift+Z turns wireframe on in this window only; the first window keeps solid.
      expect(await pressed(other, 'wireframe')).toBe('false');
      await other.keyboard.press('Shift+Z');
      await expect.poll(() => pressed(other, 'wireframe'), { timeout: 10_000 }).toBe('true');
      expect(await pressed(win, 'wireframe')).toBe('false');

      // Saved: the file keeps the game's hide flag on part 2 alone.
      const before = readFileSync(second);
      await other.keyboard.press('Control+S');
      await expect.poll(() => !readFileSync(second).equals(before), { timeout: 10_000 }).toBe(true);
      const saved = api.loadDesign(readFileSync(second));
      expect([1, 2, 3].map((id) => api.isHidden(api.getPart(saved, id)!))).toEqual([false, true, false]);
      await killApp();

      // Reopened: part 2 is hidden and part 1 named, the display is solid again (view state), and J still hides.
      const again = await start(second);
      await expect.poll(() => again.locator('#outliner').getAttribute('data-count'), { timeout: 30_000 }).toBe('3');
      expect(await shown(again, 2)).toBe('false');
      expect(await row(again, 1).locator('.ol-name').innerText()).toContain('Keel');
      expect(await pressed(again, 'wireframe')).toBe('false');
      await row(again, 3).locator('.ol-name').click();
      await expect.poll(() => selected(again), { timeout: 10_000 }).toEqual([3]);
      await again.keyboard.press('j');
      await expect.poll(() => shown(again, 3), { timeout: 10_000 }).toBe('false');
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM));
    }
  });

  it('3D cursor: Shift+right-click on a hull places it with no step, Shift+right-drag pans, it reopens saved, each window keeps its own, Shift+S › Selection to Cursor, Shift+C, Ctrl+Z leaves it', async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-cursor-'));
    const first = join(settingsDir, 'First.SoH');
    const second = join(settingsDir, 'Second.SoH');
    const design = (name: string): Uint8Array => api.saveDesign(api.applyEdits(api.newDesign('spacecraft', name), [
      api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
      api.addPartOfType('Mesh', { faces: api.box([12, -2, -2], [14, 2, 2]) }),
    ]).design);
    writeFileSync(first, design('First'));
    writeFileSync(second, design('Second'));
    const start = async (path: string): Promise<Page> => {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner').getAttribute('data-count'), { timeout: 30_000 }).toBe('2');
      return win;
    };
    /** The window's 3D cursor, as the view shows it (view.dataset.cursor). */
    const cursorOf = async (page: Page): Promise<number[]> => ((await page.evaluate(() => document.getElementById('view')?.dataset.cursor)) ?? '').split(',').map(Number);
    const windowTitle = (): Promise<string> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getTitle());
    const shiftRight = async (page: Page, at: readonly [number, number], by: readonly [number, number] = [0, 0]): Promise<void> => {
      await page.mouse.move(at[0], at[1]);
      await page.keyboard.down('Shift');
      await page.mouse.down({ button: 'right' });
      if (by[0] || by[1]) await page.mouse.move(at[0] + by[0], at[1] + by[1], { steps: 6 });
      await page.mouse.up({ button: 'right' });
      await page.keyboard.up('Shift');
    };
    const centreOf = async (page: Page): Promise<[number, number]> => {
      const box = await page.locator('#view canvas').boundingBox();
      if (!box) throw new Error('the view has no canvas');
      return [box.x + box.width / 2, box.y + box.height / 2];
    };
    try {
      let win = await start(first);
      await win.keyboard.press('Home');
      expect(await cursorOf(win)).toEqual([0, 0, 0]);
      const mid = await centreOf(win);

      // Shift+right-click on the hull: the cursor lands on its surface, with no step and no unsaved mark.
      await shiftRight(win, mid);
      await expect.poll(async () => (await cursorOf(win)).join(','), { timeout: 10_000 }).not.toBe('0,0,0');
      const placed = await cursorOf(win);
      const inside = (p: number[]): boolean => Math.abs(p[0]!) <= 10 + 1e-6 && Math.abs(p[1]!) <= 20 + 1e-6 && Math.abs(p[2]!) <= 5 + 1e-6;
      expect(inside(placed), placed.join(',')).toBe(true);
      expect(Math.abs(placed[0]!) > 10 - 1e-6 || Math.abs(placed[1]!) > 20 - 1e-6 || Math.abs(placed[2]!) > 5 - 1e-6, `${placed.join(',')} lies on the hull's surface`).toBe(true);
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);
      expect(await windowTitle()).not.toContain('•');
      expect(await win.evaluate(() => document.querySelector('.floating-menu'))).toBeNull(); // no menu opened

      // Shift+right-drag pans the view and leaves the cursor.
      await nextFrame(win);
      const before = await win.locator('#view canvas').screenshot();
      await shiftRight(win, mid, [80, 40]);
      await nextFrame(win);
      expect((await win.locator('#view canvas').screenshot()).equals(before)).toBe(false);
      expect(await cursorOf(win)).toEqual(placed);

      // Saved, closed and reopened: the cursor is back where it was.
      await win.keyboard.press('Control+S');
      await expect.poll(() => textInside(first)?.includes('"cursor"') ?? false, { timeout: 10_000 }).toBe(true);
      await killApp();
      win = await start(first);
      await expect.poll(() => cursorOf(win), { timeout: 10_000 }).toEqual(placed);

      // A second window on another design (File › Open in New Window, the Open dialog stubbed) keeps its own cursor.
      await app!.evaluate(({ dialog, Menu }, [path, file, item]) => {
        dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [path] })) as unknown as typeof dialog.showOpenDialog;
        const it = Menu.getApplicationMenu()?.items.find((i) => i.label === file)?.submenu?.items.find((i) => i.label === item);
        (it!.click as () => void)();
      }, [second, TEXT.menu.file, TEXT.menu.openInNewWindow] as const);
      await expect.poll(() => app!.windows().filter((p) => p.url().endsWith('index.html')).length, { timeout: 10_000 }).toBe(2);
      const other = app!.windows().find((p) => p !== win && p.url().endsWith('index.html'))!;
      await expect.poll(() => other.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await other.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => other.locator('#outliner').getAttribute('data-count'), { timeout: 30_000 }).toBe('2');
      await other.keyboard.press('Home');
      expect(await cursorOf(other)).toEqual([0, 0, 0]);
      const otherMid = await centreOf(other);
      await shiftRight(other, [otherMid[0] - 30, otherMid[1] + 20]);
      await expect.poll(async () => (await cursorOf(other)).join(','), { timeout: 10_000 }).not.toBe('0,0,0');
      expect(await cursorOf(win)).toEqual(placed);
      await other.close();
      await expect.poll(() => app!.windows().filter((p) => p.url().endsWith('index.html')).length, { timeout: 10_000 }).toBe(1);

      // Shift+S › Selection to Cursor: the selected part's center goes onto the cursor, as one step.
      await win.locator('#outliner .ol-row[data-part="2"] .ol-name').click();
      await expect.poll(() => win.locator('#outliner .ol-row.selected').count(), { timeout: 10_000 }).toBe(1);
      await win.mouse.move(...mid);
      await win.keyboard.press('Shift+S');
      await expect.poll(() => win.evaluate(() => document.querySelector<HTMLElement>('.floating-menu .fm-title')?.innerText ?? null), { timeout: 10_000 }).toBe(TEXT.cursor.snap);
      await win.locator('.floating-menu button[data-id="selection.toCursor"]').click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.cursor.selectionToCursor));
      await win.keyboard.press('Control+S');
      await expect.poll(() => {
        const d = api.loadDesign(readFileSync(first));
        const ps = (api.shownFaces(d, 2)?.faces ?? []).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos)));
        const centre = [0, 1, 2].map((i) => (Math.min(...ps.map((p) => p[i]!)) + Math.max(...ps.map((p) => p[i]!))) / 2);
        return near(centre, placed);
      }, { timeout: 10_000 }).toBe(true);

      // Shift+C puts the cursor at the origin; Ctrl+Z takes back the move and leaves the cursor there.
      await win.keyboard.press('Shift+C');
      await expect.poll(() => cursorOf(win), { timeout: 10_000 }).toEqual([0, 0, 0]);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      expect(await cursorOf(win)).toEqual([0, 0, 0]);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM));
    }
  });

  it('pivot: Individual Origins resizes each part about its own center, 3D Cursor turns about the cursor, and in edit mode each group of faces shrinks about its own center', async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-pivot-'));
    const file = join(settingsDir, 'Pivot.SoH');
    // Two boxes apart, and a Mesh part of two quads apart (two islands of faces), all facing up.
    const quads = api.mesh([[20, 0, 0], [22, 0, 0], [22, 2, 0], [20, 2, 0], [30, 0, 0], [32, 0, 0], [32, 2, 0], [30, 2, 0]], [[0, 1, 2, 3], [4, 5, 6, 7]]);
    writeFileSync(file, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Pivot'), [
      api.addPartOfType('Hull', { faces: api.box([-10, -2, -2], [-6, 2, 2]) }),
      api.addPartOfType('Mesh', { faces: api.box([6, -2, -2], [10, 2, 2]) }),
      api.addPartOfType('Mesh', { faces: quads }),
    ]).design));
    /** Part `id`'s box in the saved file, as [min, max]. */
    const boxIn = (id: number): number[][] => {
      const ps = (api.shownFaces(api.loadDesign(readFileSync(file)), id)?.faces ?? []).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos)));
      return [[0, 1, 2].map((i) => Math.min(...ps.map((p) => p[i]!))), [0, 1, 2].map((i) => Math.max(...ps.map((p) => p[i]!)))];
    };
    const choose = async (page: Page, id: string): Promise<void> => {
      await page.locator('#model-header button[data-choice="pivot"]').click();
      await page.locator(`.floating-menu button[data-id="${id}"]`).click();
    };
    const keys = async (page: Page, ...ks: string[]): Promise<void> => {
      for (const k of ks) await page.keyboard.press(k);
    };
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner').getAttribute('data-count'), { timeout: 30_000 }).toBe('3');
      await win.keyboard.press('Home');
      const box = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.move(box.x + box.width * 0.7, box.y + box.height * 0.3);
      expect(await win.locator('#model-header button[data-choice="pivot"]').innerText()).toBe(TEXT.pivot.button(TEXT.pivot.median));

      // Individual Origins, the two boxes selected, S 2 Enter: each stays where it was and doubles, as one step.
      await win.locator('#outliner .ol-row[data-part="1"] .ol-name').click();
      await win.locator('#outliner .ol-row[data-part="2"] .ol-name').click({ modifiers: ['Control'] });
      await expect.poll(() => win.locator('#outliner .ol-row.selected').count(), { timeout: 10_000 }).toBe(2);
      await choose(win, 'pivot.individual');
      expect(await win.locator('#model-header button[data-choice="pivot"]').innerText()).toBe(TEXT.pivot.button(TEXT.pivot.individual));
      await win.mouse.move(box.x + box.width * 0.7, box.y + box.height * 0.3);
      await keys(win, 's', '2', 'Enter');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.scale));
      await win.keyboard.press('Control+S');
      await expect.poll(() => JSON.stringify([boxIn(1), boxIn(2)]), { timeout: 10_000 }).toBe(JSON.stringify([[[-12, -4, -4], [-4, 4, 4]], [[4, -4, -4], [12, 4, 4]]]));

      // 3D Cursor (at the origin), the second box alone, R Z 90 Enter: its center turns about the cursor to [0, 8, 0].
      await win.locator('#outliner .ol-row[data-part="2"] .ol-name').click();
      await expect.poll(() => win.locator('#outliner .ol-row.selected').count(), { timeout: 10_000 }).toBe(1);
      expect(await win.evaluate(() => document.getElementById('view')?.dataset.cursor)).toBe('0,0,0');
      await choose(win, 'pivot.cursor');
      await win.mouse.move(box.x + box.width * 0.7, box.y + box.height * 0.3);
      await keys(win, 'r', 'z', '9', '0', 'Enter');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.rotate));
      await win.keyboard.press('Control+S');
      await expect.poll(() => {
        const [lo, hi] = boxIn(2);
        return near([0, 1, 2].map((i) => (lo![i]! + hi![i]!) / 2), [0, 8, 0]);
      }, { timeout: 10_000 }).toBe(true);

      // Edit mode on the two quads, faces mode, all picked, Individual Origins, S 0.5 Enter: each quad shrinks about its own center.
      await win.locator('#outliner .ol-row[data-part="3"] .ol-name').click();
      await win.mouse.move(box.x + box.width * 0.7, box.y + box.height * 0.3);
      await keys(win, 'Tab', '3', 'a');
      await choose(win, 'pivot.individual');
      await win.mouse.move(box.x + box.width * 0.7, box.y + box.height * 0.3);
      await keys(win, 's', '0', 'Period', '5', 'Enter');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.scale));
      await win.keyboard.press('Control+S');
      await expect.poll(() => {
        const ps = (api.shownFaces(api.loadDesign(readFileSync(file)), 3)?.faces ?? []).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[0])));
        return [...new Set(ps)].sort((a, b) => a - b).join(',');
      }, { timeout: 10_000 }).toBe('20.5,21.5,30.5,31.5');
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM));
    }
  });

  it('axis lock: the locked axis draws through the pivot', async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-axislock-'));
    const file = join(settingsDir, 'AxisLock.SoH');
    writeFileSync(file, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'AxisLock'), [
      api.addPartOfType('Hull', { faces: api.box([-4, -4, -4], [4, 4, 4]) }),
    ]).design));
    // The owner's screenshots of the lines go here when DRYDOCK_SHOTS names a folder.
    const shots = process.env.DRYDOCK_SHOTS;
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner').getAttribute('data-count'), { timeout: 30_000 }).toBe('1');
      await win.keyboard.press('Home');
      const box = (await win.locator('#view canvas').boundingBox())!;
      const pointer = (): Promise<void> => win.mouse.move(box.x + box.width * 0.7, box.y + box.height * 0.3);
      const lines = (): Promise<string | undefined> => viewData(win, 'lockLines');
      const shot = async (name: string): Promise<void> => {
        if (shots) await win.screenshot({ path: join(shots, name) });
      };
      await win.locator('#outliner .ol-row[data-part="1"] .ol-name').click();
      await pointer();
      expect(await lines() ?? '').toBe('');

      // Object mode: G X draws the red line, Shift+Z the red and green, Esc takes them away
      await win.keyboard.press('g');
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('transforming');
      await win.keyboard.press('x');
      await expect.poll(lines, { timeout: 10_000 }).toBe('0');
      await nextFrame(win);
      await shot('task-11-object-x-lock.png');
      await win.keyboard.press('Shift+z');
      await expect.poll(lines, { timeout: 10_000 }).toBe('0,1');
      await nextFrame(win);
      await shot('task-11-object-shift-z-lock.png');
      await win.keyboard.press('Escape');
      await expect.poll(lines, { timeout: 10_000 }).toBe('');
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);

      // A drag on the move handle's y arrow shows the green line while the button is held
      await expect.poll(() => viewData(win, 'handles'), { timeout: 10_000 }).not.toBeUndefined();
      const l = JSON.parse((await viewData(win, 'handles'))!) as { pivot: [number, number]; ends: [number, number][] };
      const [px, py] = l.pivot;
      const [ex, ey] = l.ends[1]!;
      const len = Math.hypot(ex - px, ey - py);
      const way = [(ex - px) / len, (ey - py) / len];
      const from: [number, number] = [box.x + px + way[0]! * len * 0.7, box.y + py + way[1]! * len * 0.7];
      await win.mouse.move(...from);
      await win.mouse.down();
      await win.mouse.move(from[0] + way[0]! * 30, from[1] + way[1]! * 30, { steps: 6 });
      await expect.poll(lines, { timeout: 10_000 }).toBe('1');
      await win.mouse.up();
      await expect.poll(lines, { timeout: 10_000 }).toBe('');
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);

      // Edit mode, a face picked: G Z draws the blue line
      await pointer();
      for (const k of ['Tab', '3', 'a']) await win.keyboard.press(k);
      await expect.poll(() => viewData(win, 'handles'), { timeout: 10_000 }).not.toBeUndefined();
      await win.keyboard.press('g');
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('transforming');
      await win.keyboard.press('z');
      await expect.poll(lines, { timeout: 10_000 }).toBe('2');
      await nextFrame(win);
      await shot('task-11-edit-z-lock.png');
      await win.keyboard.press('Escape');
      await expect.poll(lines, { timeout: 10_000 }).toBe('');
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM));
    }
  });

  it('orientation: G Z Z on a sloped face moves it along its normal as one step, Normal turns the handles, and Local on a part that is no linked copy says it works as Global', async () => {
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-orientation-'));
    const file = join(settingsDir, 'Orientation.SoH');
    // Part 1: a Hull part of one sloped face, its front facing -y and up (normal (0, -1, 1) / sqrt 2), centered at
    // [2, 2, 2]. Part 2: a box beside it, no linked copy.
    const slope = api.mesh([[0, 0, 0], [4, 0, 0], [4, 4, 4], [0, 4, 4]], [[0, 1, 2, 3]]);
    writeFileSync(file, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Orientation'), [
      api.addPartOfType('Hull', { faces: slope }),
      api.addPartOfType('Hull', { faces: api.box([10, -2, -2], [14, 2, 2]) }),
    ]).design));
    /** Part 1's corners' mean in the saved file. */
    const centerOf1 = (): number[] => {
      const ps = (api.shownFaces(api.loadDesign(readFileSync(file)), 1)?.faces ?? []).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos.join(','))));
      const us = [...new Set(ps)].map((k) => k.split(',').map(Number));
      return [0, 1, 2].map((i) => us.reduce((a, p) => a + p[i]!, 0) / us.length);
    };
    const choose = async (page: Page, id: string): Promise<void> => {
      await page.locator('#model-header button[data-choice="orientation"]').click();
      await page.locator(`.floating-menu button[data-id="${id}"]`).click();
    };
    const handles = (page: Page): Promise<string | undefined> => page.evaluate(() => document.getElementById('view')?.dataset.handles);
    // The file keeps positions in single precision.
    const about = (a: readonly number[], b: readonly number[]): boolean => a.every((v, i) => Math.abs(v - b[i]!) < 1e-4);
    const endsOf = (raw: string | undefined): string => JSON.stringify((JSON.parse(raw ?? '{}') as { ends?: unknown }).ends ?? null);
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner').getAttribute('data-count'), { timeout: 30_000 }).toBe('2');
      await win.keyboard.press('Home');
      const box = (await win.locator('#view canvas').boundingBox())!;
      const pointer = (): Promise<void> => win.mouse.move(box.x + box.width * 0.7, box.y + box.height * 0.3);
      await pointer();
      expect(await win.locator('#model-header button[data-choice="orientation"]').innerText()).toBe(TEXT.orientation.button(TEXT.orientation.global));
      expect(about(centerOf1(), [2, 2, 2])).toBe(true);

      // Edit mode on the slope, faces mode, the face picked; G, Z, Z, 1, Enter: one meter along its normal, one step.
      await win.locator('#outliner .ol-row[data-part="1"] .ol-name').click();
      await pointer();
      for (const k of ['Tab', '3', 'a']) await win.keyboard.press(k);
      await expect.poll(() => handles(win), { timeout: 10_000 }).not.toBeUndefined();
      const globalEnds = endsOf(await handles(win));
      for (const k of ['g', 'z', 'z', '1', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      await win.keyboard.press('Control+S');
      const c = FEET_PER_METER * Math.SQRT1_2;
      await expect.poll(() => about(centerOf1(), [2, 2 - c, 2 + c]), { timeout: 10_000 }).toBe(true);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);

      // Orientation › Normal: the handles turn to the face (their ends move on screen), and back on Global.
      await choose(win, 'orientation.normal');
      expect(await win.locator('#model-header button[data-choice="orientation"]').innerText()).toBe(TEXT.orientation.button(TEXT.orientation.normal));
      await expect.poll(async () => endsOf(await handles(win)), { timeout: 10_000 }).not.toBe(globalEnds);
      await choose(win, 'orientation.global');
      await expect.poll(async () => endsOf(await handles(win)), { timeout: 10_000 }).toBe(globalEnds);

      // Object mode, the box selected, Orientation › Local: the tooltip says Local works as Global for it.
      await pointer();
      await win.keyboard.press('Tab');
      await win.locator('#outliner .ol-row[data-part="2"] .ol-name').click();
      await expect.poll(() => win.locator('#outliner .ol-row.selected').count(), { timeout: 10_000 }).toBe(1);
      await choose(win, 'orientation.local');
      const tip = TEXT.orientation.tipWith(withKeys(TEXT.orientation.tip, KEYMAP), TEXT.orientation.asGlobal(TEXT.orientation.local));
      await expect.poll(() => win.locator('#model-header button[data-choice="orientation"]').getAttribute('title'), { timeout: 10_000 }).toBe(tip);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM));
    }
  });

  it('add menu: Shift+A › Cylinder at the 3D cursor, its panel amends the one step, Claude closes it, Add › Box from the menu bar, Add › Kit Piece places a piece at the cursor', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-add-'));
    writeFileSync(join(claudeDir, 'settings.json'), JSON.stringify({ claudeEndpoint: true }));
    const file = join(claudeDir, 'Add.SoH');
    writeFileSync(file, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Add'), [api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) })]).design));
    // The 3D cursor as the design's companion file keeps it, read when the design opens.
    const cursor: api.Vec3 = [30, 4, 5];
    writeFileSync(api.companionPathOf(file), api.writeCompanion(api.withCursor(api.EMPTY_COMPANION, cursor)));
    // A kit library: a Mesh part in group "chair", its box bottom center at [11, 12, 3].
    const kit = join(claudeDir, 'Kit.SoH');
    writeFileSync(kit, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Kit'), [
      api.addPartOfType('Mesh', { faces: api.box([10, 11, 3], [12, 13, 4]) }, undefined, { group: 'chair' }),
    ]).design));
    /** The saved design's parts, after Ctrl+S. */
    const saved = (): api.Design => api.loadDesign(readFileSync(file));
    const boxOf = (d: api.Design, id: number): { min: number[]; max: number[] } => {
      const ps = (api.getPart(d, id)?.faces ?? []).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos)));
      return { min: [0, 1, 2].map((i) => Math.min(...ps.map((p) => p[i]!))), max: [0, 1, 2].map((i) => Math.max(...ps.map((p) => p[i]!))) };
    };
    const centerOf = (d: api.Design, id: number): number[] => {
      const b = boxOf(d, id);
      return [0, 1, 2].map((i) => (b.min[i]! + b.max[i]!) / 2);
    };
    const near = (a: readonly number[], b: readonly number[]): boolean => a.length === b.length && a.every((x, i) => Math.abs(x - b[i]!) < 1e-6);
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: claudeDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const env = Object.fromEntries(Object.entries(process.env).filter((e): e is [string, string] => e[1] !== undefined));
      await expect.poll(() => existsSync(join(claudeDir, 'mcp-endpoint.json')), { timeout: 30_000 }).toBe(true);
      for (let attempt = 0; client === null; attempt++) {
        const c = new Client({ name: 'drydock-smoke', version: '0' });
        try {
          await c.connect(new StdioClientTransport({ command: process.execPath, args: [LAUNCHER], env: { ...env, DRYDOCK_USER_DATA: claudeDir } }));
          client = c;
        } catch (err) {
          await c.close().catch(() => undefined);
          if (attempt >= 20) throw err;
          await new Promise((r) => setTimeout(r, 500));
        }
      }
      const call = (name: string, args: Record<string, unknown> = {}) => client!.callTool({ name, arguments: args }, undefined, { timeout: 30_000 });
      /** Clicks the app menu's item at `path` as a person would: 'clicked', or 'grayed' or 'none' and nothing done. */
      const menuClick = (path: readonly string[]): Promise<string> =>
        app!.evaluate(({ Menu }, path) => {
          let items = Menu.getApplicationMenu()?.items ?? [];
          let item: Electron.MenuItem | undefined;
          for (const label of path) {
            item = items.find((i) => i.label === label);
            items = item?.submenu?.items ?? [];
          }
          if (!item) return 'none';
          if (!item.enabled) return 'grayed';
          (item.click as () => void)();
          return 'clicked';
        }, path);
      const panel = win.locator('#model-right [data-panel="add"]');
      const panelTitle = (): Promise<string | null> => win.evaluate(() => document.querySelector<HTMLElement>('#model-right [data-panel="add"] .tool-title')?.innerText ?? null);
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner').getAttribute('data-count'), { timeout: 30_000 }).toBe('1');
      expect(await win.evaluate(() => document.getElementById('view')?.dataset.cursor)).toBe(cursor.join(','));
      const box = (await win.locator('#view canvas').boundingBox())!;

      // Shift+A › Cylinder: one part centered on the cursor, one step, selected, and its panel open.
      await win.mouse.move(Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2));
      await win.keyboard.press('Shift+A');
      await expect.poll(() => win.evaluate(() => document.querySelector<HTMLElement>('.floating-menu .fm-title')?.innerText ?? null), { timeout: 10_000 }).toBe(TEXT.menu.add);
      await win.locator('.floating-menu button[data-id="add.cylinder"]').click();
      const addCylinder = TEXT.menu.undoThis(TEXT.add.label(TEXT.add.cylinder));
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(addCylinder);
      await expect.poll(panelTitle, { timeout: 10_000 }).toBe(TEXT.add.cylinder);
      await expect.poll(() => win.locator('#outliner .ol-row.selected').getAttribute('data-part'), { timeout: 10_000 }).toBe('2');
      await win.keyboard.press('Control+S');
      await expect.poll(() => near(centerOf(saved(), 2), cursor), { timeout: 10_000 }).toBe(true);
      expect(saved().parts).toHaveLength(2);

      // Height 4 m: the same step, the part is that tall.
      const field = panel.locator('input[data-path="heightFt"]');
      await field.fill('4 m');
      await field.press('Enter');
      await win.keyboard.press('Control+S');
      const tall = (): number => {
        const zs = (api.getPart(saved(), 2)?.faces ?? []).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[2])));
        return Math.max(...zs) - Math.min(...zs);
      };
      await expect.poll(tall, { timeout: 10_000 }).toBeCloseTo(4 * FEET_PER_METER, 4);
      expect(await undoLabelOf(app!)).toBe(addCylinder);
      expect(saved().parts).toHaveLength(2);

      // Part type Mesh: the same step, now a Mesh part.
      await panel.locator('.seg[data-path="type"] button', { hasText: TEXT.add.mesh }).click();
      await win.keyboard.press('Control+S');
      await expect.poll(() => api.partTypeName(api.getPart(saved(), 2)?.type ?? 0), { timeout: 10_000 }).toBe('Mesh');
      expect(await undoLabelOf(app!)).toBe(addCylinder);
      expect(await panel.count()).toBe(1);

      // Claude's step closes the panel; undoing it and then the add takes the cylinder away in one undo.
      await call('add_part_of_type', { type: 'Mesh', geom: { faces: { shapes: [{ shape: 'box', args: [[-40, 0, 0], [-38, 2, 2]] }] } } });
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(addCylinder);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      await expect.poll(() => win.locator('#outliner').getAttribute('data-count'), { timeout: 10_000 }).toBe('1');

      // Add › Box from the menu bar: a box at the cursor, its panel open.
      await expect.poll(() => menuClick([TEXT.menu.add, TEXT.actions['add.box']]), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.add.label(TEXT.add.box)));
      await expect.poll(panelTitle, { timeout: 10_000 }).toBe(TEXT.add.box);

      // Add › Kit Piece: the picked library's "chair" with its box's bottom center on the cursor, in group "chair".
      await app.evaluate(({ dialog }, p) => {
        dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [p] })) as unknown as typeof dialog.showOpenDialog;
      }, kit);
      await expect.poll(() => menuClick([TEXT.menu.add, TEXT.actions['add.kitPiece']]), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.add.label(TEXT.add.kitPiece)));
      await expect.poll(panelTitle, { timeout: 10_000 }).toBe(TEXT.add.kitPiece);
      await win.keyboard.press('Control+S');
      await expect.poll(() => saved().parts.length, { timeout: 10_000 }).toBe(3);
      const piece = saved().parts.find((p) => p.header.group === 'chair');
      expect(piece).toBeDefined();
      const b = boxOf(saved(), piece!.id);
      expect(near([(b.min[0]! + b.max[0]!) / 2, (b.min[1]! + b.max[1]!) / 2, b.min[2]!], cursor)).toBe(true);
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM));
    }
  });

  it('import: File › Import… previews an OBJ cube at the 3D cursor, Unit cm shrinks it, Apply is one step on the cursor, Cancel adds none', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-import-'));
    const file = join(dir, 'Import.SoH');
    writeFileSync(file, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Import'), [api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) })]).design));
    const cursor: api.Vec3 = [30, 4, 5];
    writeFileSync(api.companionPathOf(file), api.writeCompanion(api.withCursor(api.EMPTY_COMPANION, cursor)));
    // A 1 m cube from 0 to 1 on each axis, Y up as OBJ files are: in the game's axes it runs 0..1, -1..0, 0..1 m.
    const cube = join(dir, 'Cube.obj');
    writeFileSync(cube, ['v 0 0 0', 'v 1 0 0', 'v 1 1 0', 'v 0 1 0', 'v 0 0 1', 'v 1 0 1', 'v 1 1 1', 'v 0 1 1', 'f 1 4 3 2', 'f 5 6 7 8', 'f 1 2 6 5', 'f 2 3 7 6', 'f 3 4 8 7', 'f 4 1 5 8'].join('\n'));
    const own = [0.5, -0.5, 0.5].map((x) => x * FEET_PER_METER);
    const saved = (): api.Design => api.loadDesign(readFileSync(file));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner').getAttribute('data-count'), { timeout: 30_000 }).toBe('1');
      expect(await win.evaluate(() => document.getElementById('view')?.dataset.cursor)).toBe(cursor.join(','));
      // Main's open dialog answers with the cube, as a person picking it would.
      await app.evaluate(({ dialog }, p) => {
        dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [p] })) as unknown as typeof dialog.showOpenDialog;
      }, cube);
      const fileMenu = (): Promise<void> => app!.evaluate(({ Menu }, [file, label]) => {
        const item = Menu.getApplicationMenu()?.items.find((i) => i.label === file)?.submenu?.items.find((i) => i.label === label);
        (item!.click as () => void)();
      }, [TEXT.menu.file, TEXT.menu.import] as const);
      const panel = win.locator('#model-right [data-panel="import"]');
      const said = (role: string) => (): Promise<string | null> => panel.locator(`[data-role="${role}"]`).first().textContent().catch(() => null);

      await fileMenu();
      await expect.poll(() => panel.locator('.tool-title').textContent(), { timeout: 10_000 }).toBe('Cube.obj');
      await expect.poll(said('report'), { timeout: 10_000 }).toBe(TEXT.importer.report(12, 1, 0));
      await expect.poll(said('size'), { timeout: 10_000 }).toBe(TEXT.importer.size('1', '1', '1', 'm'));
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      await panel.locator('select[data-path="unit"]').selectOption('cm');
      await expect.poll(said('size'), { timeout: 10_000 }).toBe(TEXT.importer.size('1', '1', '1', 'cm'));
      await panel.locator('select[data-path="unit"]').selectOption('m');
      await expect.poll(said('size'), { timeout: 10_000 }).toBe(TEXT.importer.size('1', '1', '1', 'm'));
      await expect.poll(() => panel.locator('button[data-action="apply"]').isEnabled(), { timeout: 10_000 }).toBe(true);
      await panel.locator('button[data-action="apply"]').click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.importer.step.hull));
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      await win.keyboard.press('Control+S');
      await expect.poll(() => saved().parts.length, { timeout: 10_000 }).toBe(2);
      const made = saved().parts.at(-1)!;
      const ps = made.faces.flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos)));
      const center = [0, 1, 2].map((i) => (Math.min(...ps.map((q) => q[i]!)) + Math.max(...ps.map((q) => q[i]!))) / 2);
      center.forEach((x, i) => expect(x).toBeCloseTo(cursor[i]! + own[i]!, 4));
      expect(api.staleNormalCorners(made.faces)).toBe(0);

      // A second import, cancelled: no step, and the panel goes.
      await fileMenu();
      await expect.poll(said('report'), { timeout: 10_000 }).toBe(TEXT.importer.report(12, 1, 0));
      await panel.locator('button[data-action="cancel"]').click();
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undoThis(TEXT.importer.step.hull));
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('face paint: a face painted at full alpha over a textured slot draws the paint, and the bare face beside it the texture', async () => {
    // The game mixes paint over the texel, mix(texel, paint, paint.a) (OpenShoresMain@ae5f268
    // src/lib/graphics/resources/shaders/Sc.f.glsl:79-81), so full-alpha paint hides the texture's colour.
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-paint-'));
    const file = join(dir, 'Paint.SoH');
    // Hull #1 and Mesh #2 on palette slot 4, a flat orange (200, 120, 40); the hull's top face painted full blue.
    const orange = encodePng(4, 4, Uint8Array.from({ length: 48 }, (_, i) => [200, 120, 40][i % 3]!));
    const hullBox = api.box([-10, -20, -5], [10, 20, 5]);
    const top = hullBox.flatMap((f, i) => (f.tris.every((t) => t.every((c) => c.pos[2] === 5)) ? [i] : []));
    expect(top.length).toBeGreaterThan(0);
    writeFileSync(file, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Paint'), [
      api.setPaletteSlot(4, { texLibId: 0, image: orange, imageName: 'orange' }),
      api.addPartOfType('Hull', { faces: hullBox }),
      api.addPartOfType('Mesh', { faces: api.box([12, -2, -2], [14, 2, 2]) }),
      api.setFaceAttributes(1, 'all', { texIndex: 4 }),
      api.setFaceAttributes(2, 'all', { texIndex: 4 }),
      api.setFaceAttributes(1, top, { paint: { spec: 1, a: 65535, r: 0, g: 0, b: 65535, pad: 0 } }),
    ]).design));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner').getAttribute('data-count'), { timeout: 30_000 }).toBe('2');
      await win.keyboard.press('Home');
      await win.keyboard.press('Numpad7');
      const at = await rightViewProjector(win, hullBox, 'top');
      const canvas = (await win.locator('#view canvas').boundingBox())!;
      /** The drawn colour at world point `p`, from a screenshot of the view. */
      const colourAt = async (p: readonly number[]): Promise<number[]> => {
        await nextFrame(win);
        const shot = await win.locator('#view canvas').screenshot();
        if (process.env.PAINT_SHOT) writeFileSync(process.env.PAINT_SHOT, shot);
        const img = readPng(shot);
        const k = img.width / canvas.width;
        const [x, y] = at(p);
        return [...img.at(Math.round((x - canvas.x) * k), Math.round((y - canvas.y) * k))].slice(0, 3);
      };
      // The bare mesh shows the orange texture (polled: the image decodes after the load); the painted top is blue, with
      // nothing of the orange in it.
      const painted = [4, 10, 5];
      const bare = [13, 0, 2];
      await expect
        .poll(async () => {
          const [r, g, b] = await colourAt(bare);
          return r! > 80 && r! > 2 * b! && g! > b!;
        }, { timeout: 20_000 })
        .toBe(true);
      const [r, g, b] = await colourAt(painted);
      expect({ r, g, b, blue: b! > 80 && r! < 0.2 * b! && g! < 0.2 * b! }).toMatchObject({ blue: true });
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('parity: a design built to cover the library draws every face the color core gives (paint, library ids, plate, clamp, a gamma-tagged image; GPU half with DRYDOCK_PARITY_GPU=1)', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-parity-'));
    const { name, bytes } = smokeCoverDesign();
    const file = join(dir, `${name}.SoH`);
    writeFileSync(file, bytes);
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await reportRenderPath(win);
      const lines = await parityOf(win, name, bytes);
      expect(lines.length, lines.slice(0, 20).join('\n')).toBe(0);
      // The design holds a themed face: the status line said so once it opened.
      await expect.poll(() => win.evaluate(() => document.getElementById('status-message')?.textContent ?? ''), { timeout: 10_000 }).toContain(TEXT.view.themedFaces);
      // Preferences › View: the icon parts switch, off; turned on, the view draws the game designer's pictures, and
      // the check passes against core's 'game' set.
      await win.keyboard.press('Control+Comma');
      await expect.poll(() => app!.windows().some((p) => p.url().endsWith('prefs.html')), { timeout: 10_000 }).toBe(true);
      const prefs = app.windows().find((p) => p.url().endsWith('prefs.html'))!;
      await expect.poll(() => prefs.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await prefs.locator('#tab-view').click();
      const toggle = prefs.locator('#icon-parts-game');
      await expect.poll(() => prefs.locator('label', { has: toggle }).textContent()).toContain(TEXT.prefs.iconPartsGame);
      expect(await toggle.isChecked()).toBe(false);
      await toggle.check();
      await prefs.close();
      // The setting reaches the page through main: checked again until it has.
      let again: string[] = [];
      await expect.poll(async () => (again = await parityOf(win, name, bytes, 'game')).length, { timeout: 20_000, interval: 500 }).toBe(0);
      expect(again).toEqual([]);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it("parity: the view lights a design with the designer's fixed suns and eye ambient, as core's edit light does, so a face's shade holds as the camera orbits", async () => {
    // Two 8 ft boxes, every face painted one gray at full amount (so the texel plays no part), the second polished.
    // Each face's centre pixel, drawn by the view with its own scene lights, against core's litFaceColour under
    // editLight for that face (OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesignbase.cpp:72-95,
    // OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesigner.cpp:4550-4557,
    // OpenShoresMain@1c4a45c src/lib/graphics/resources/shaders/H_SunLight.glsl:218-249, 301-381).
    const grey = { spec: 1, a: 65535, r: 160 * 257, g: 160 * 257, b: 160 * 257, pad: 0 } as NonNullable<Parameters<typeof api.setFaceAttributes>[2]['paint']>;
    let d = api.newDesign('spacecraft', 'Light');
    d = api.applyEdits(d, [
      api.addPartOfType('Mesh', { faces: api.box([24, -4, 6], [32, 4, 14]) }),
      api.addPartOfType('Mesh', { faces: api.box([24, 12, 6], [32, 20, 14]) }),
    ]).design;
    const [matte, shiny] = d.parts.slice(-2).map((p) => p.id) as [number, number];
    d = api.applyEdits(d, [api.setFaceAttributes(matte, 'all', { paint: grey }), api.setFaceAttributes(shiny, 'all', { paint: grey, shine: 12, reflectivity: 0.6 })]).design;
    const polish = new Map([[matte, { shine: 0, reflectivity: 0 }], [shiny, { shine: 12, reflectivity: 0.6 }]]);
    const faces = [matte, shiny].flatMap((part) => {
      const fc = api.faceColours(d, part)!;
      return api.designerFaces(d, part)!.faces.map((f, i) => {
        const corners = f.tris.flat();
        const centre = [0, 1, 2].map((k) => corners.reduce((a, c) => a + c.pos[k]!, 0) / corners.length) as [number, number, number];
        return { part, i, centre, normal: corners[0]!.normal as api.Vec3, colour: fc[i]! };
      });
    });
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-light-'));
    const file = join(dir, 'Light.SoH');
    writeFileSync(file, api.saveDesign(d));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await reportRenderPath(win);
      if ((await win.evaluate(() => document.querySelector<HTMLCanvasElement>('#view canvas')?.dataset.render)) !== 'webgl') {
        console.log('parity light: no WebGL, skipped');
        return;
      }
      await expect.poll(() => win.evaluate(() => window.drydockTest!.drawnParts().length), { timeout: 60_000 }).toBe(2);
      await expect.poll(() => win.evaluate(() => window.drydockTest!.texturesPending()), { timeout: 60_000 }).toBe(0);
      const target: api.Vec3 = [28, 8, 10];
      const A: Orbit = { target, distance: 70, yaw: 0.8, pitch: 0.4, ortho: true };
      // A mirrored across the X axis: the +X faces are seen at the same angle, so they must shade the same.
      const B: Orbit = { ...A, yaw: Math.PI - 0.8 };
      const P: Orbit = { target, distance: 70, yaw: 2.6, pitch: 0.7, ortho: false };
      const lines: string[] = [];
      const shot = async (o: Orbit) => (await win.evaluate(([orbit, pts]) => window.drydockTest!.litPixels(orbit, pts), [o, faces.map((f) => f.centre)] as const))!;
      const byOrbit = new Map<Orbit, Awaited<ReturnType<typeof shot>>>();
      let compared = 0;
      for (const o of [A, B, P]) {
        const got = await shot(o);
        byOrbit.set(o, got);
        faces.forEach((f, k) => {
          const facing = f.normal[0] * got.back[0] + f.normal[1] * got.back[1] + f.normal[2] * got.back[2];
          // Polished faces only in the orthographic views, where the eye's way is the same over the face.
          if (facing < 0.3 || (!o.ortho && f.part === shiny) || !got.rgb[k]) return;
          const to = o.ortho ? got.back : (() => {
            const v = [0, 1, 2].map((a) => got.eye[a]! - f.centre[a]!), l = Math.hypot(...v);
            return v.map((x) => x / l) as [number, number, number];
          })();
          const light = api.editLight({ point: f.centre, normal: f.normal, toEye: to, eyeBack: got.back, ...polish.get(f.part)! })[0];
          const want = api.litFaceColour(f.colour, light);
          compared++;
          if (got.rgb[k]!.some((c, a) => Math.abs(c - want[a]!) > 2)) lines.push(`yaw ${o.yaw.toFixed(2)} part ${f.part} face ${f.i}: view ${got.rgb[k]!.join(',')}, core ${want.join(',')} (light ${light.toFixed(3)})`);
        });
      }
      expect(lines, lines.join('\n')).toEqual([]);
      expect(compared).toBeGreaterThanOrEqual(8);
      // The +X and +Z faces of the matte box, seen at the same angle from A and B: the same shade.
      for (const i of faces.flatMap((f, k) => (f.part === matte && (f.normal[0] > 0.9 || f.normal[2] > 0.9) ? [k] : []))) {
        const a = byOrbit.get(A)!.rgb[i]!, b = byOrbit.get(B)!.rgb[i]!;
        expect(a.map((c, k) => Math.abs(c - b[k]!) <= 1), `face ${faces[i]!.i}: ${a.join(',')} from A, ${b.join(',')} from B`).toEqual([true, true, true]);
      }
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('parity: a sample ship draws every face the color core gives (GPU half with DRYDOCK_PARITY_GPU=1)', async () => {
    const samples = process.env.SOH_SAMPLES ?? join(appDir, '..', '..', 'resources');
    const names = ['Normandy.SoH'].filter((sample) => {
      const there = existsSync(join(samples, sample));
      if (!there) console.log(`parity: ${sample} not found in ${samples}, skipped`);
      return there;
    });
    expect(names.length, `none of the samples was found in ${samples}`).toBeGreaterThan(0);
    // Copies in one project folder, opened one tab each from the project list in a single launch; the samples are only read.
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-parity-'));
    const project = join(root, 'samples');
    const settingsDir = join(root, 'settings');
    for (const dir of [project, settingsDir]) mkdirSync(dir);
    for (const sample of names) copyFileSync(join(samples, sample), join(project, sample));
    writeFileSync(join(settingsDir, 'settings.json'), JSON.stringify({ recentProjects: [project], lastProject: project }));
    const lines: string[] = [];
    try {
      app = await launch({
        args: ['.', ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      let from = await designPage(app, 0);
      for (const [n, sample] of names.entries()) {
        await from.locator(`#project-list li[data-path$="${sample}"]`).click({ timeout: 30_000 });
        const win = await designPage(app, n + 1);
        await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
        await reportRenderPath(win);
        lines.push(...(await parityOf(win, sample.replace(/\.SoH$/, ''), readFileSync(join(project, sample)))));
        // The see-through hull is out of sight, so the check above leaves its material out. In sight (View > Show Game
        // Parts), its program is the material's again.
        const seen = await win.evaluate(() => window.drydockTest!.drawnParts().length);
        await win.evaluate(() => window.drydock.updateSettings({ gameParts: true }).then(() => undefined));
        await expect.poll(() => win.evaluate(() => window.drydockTest!.drawnParts().length), { timeout: 10_000 }).toBeGreaterThan(seen);
        const live = await win.evaluate(() => window.drydockTest!.liveProgram());
        console.log(`parity ${sample} with the game parts: ${live?.checked} checked, ${live?.undrawn} not drawn, ${live?.problems.length} problems`);
        lines.push(...(live?.problems ?? []).map((x) => `${sample} with the game parts: ${x}`));
        await win.evaluate(() => window.drydock.updateSettings({ gameParts: false }).then(() => undefined));
        from = win;
      }
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
    expect(lines.length, lines.slice(0, 20).join('\n')).toBe(0);
  }, 600_000);

  /** The Surface tab's palette as the page shows it: its texture rows' ids and the slots-used line. */
  const paletteShown = (win: Page): Promise<{ rows: string[]; used: string }> =>
    win.evaluate(() => ({
      rows: [...document.querySelectorAll<HTMLElement>('#palette .tex-row')].map((r) => r.dataset.texture ?? ''),
      used: document.querySelector('#palette-costs .used')?.textContent ?? '',
    }));

  /**
   * Picks part `id` with a click on its Outliner row (Model tab), then goes to the Surface tab. The row is found through
   * the Outliner's filter: the list draws only the rows in sight, and a long design has the part's row
   * far down it.
   */
  async function pickOnSurface(win: Page, id: number): Promise<void> {
    await win.locator('#tabs button[data-id="model"]').click();
    const filter = win.locator('#outliner .ol-filter input');
    await filter.fill(searchFor(id));
    await rowInSight(win, id);
    await win.locator(`#outliner .ol-row[data-part="${id}"]`).click({ timeout: 30_000 });
    await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(namedIn(id));
    await filter.fill('');
    // Out of the Outliner, so the keys that follow go to the view.
    await win.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    await win.locator('#tabs button[data-id="surface"]').click();
  }

  /**
   * The UV editor follows the palette's picked texture row (Surface B final wave, T1): clicks the row of the texture
   * holding face `face` of `part` in design `d` (with its companion `c`), then clears the 3D pick it made (Alt+A over the view).
   */
  async function pickRowOf(win: Page, d: api.Design, c: api.Companion, part: number, face: number): Promise<void> {
    const tex = api.surfaceOf(d, c).textures.find((t) => api.facesWhere(d, c, { texture: t.id }).some((s) => s.part === part && (s.faces as number[]).includes(face)));
    expect(tex, `a texture row holds face ${face} of part ${part}`).toBeDefined();
    await win.locator(`[data-texture="${tex!.id}"]`).click({ timeout: 30_000 });
    const canvas = (await win.locator('#view canvas').boundingBox())!;
    await win.mouse.move(canvas.x + canvas.width / 2, canvas.y + canvas.height / 2);
    await win.keyboard.press('Alt+A');
  }

  it('surface faces: a click at a face middle takes that face', async () => {
    // Surface B final review D4: a plain click at the middle of each face of a box, at Faces level, picks that face and
    // no other, from whichever of the six views sees it. The UV editor (its texture row picked) reads the pick back.
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-face-click-'));
    const file = join(root, 'Box.SoH');
    const box = api.box([0, 0, 0], [20, 14, 8]);
    const made = api.applyEdit(api.newDesign('spacecraft', 'Box'), api.addPartOfType('Mesh', { faces: box })).design;
    const boxId = made.parts.at(-1)!.id;
    writeFileSync(file, api.saveDesign(made));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
      await expect.poll(() => win.evaluate(() => window.drydockTest!.drawnParts().length > 0), { timeout: 60_000 }).toBe(true);
      await pickOnSurface(win, boxId);
      await win.locator('#surface-header [data-level="faces"]').click();
      await expect.poll(() => win.locator('#surface-header [data-level="faces"]').getAttribute('aria-pressed'), { timeout: 10_000 }).toBe('true');
      await win.locator('#surface-header [data-action="uvs"]').click();
      await expect.poll(() => win.evaluate(() => window.drydockTest!.uvEditor() !== null), { timeout: 10_000 }).toBe(true);
      await pickRowOf(win, made, api.EMPTY_COMPANION, boxId, 0);
      const canvas = (await win.locator('#view canvas').boundingBox())!;
      const shown = async (): Promise<number[]> => ((await win.evaluate(() => window.drydockTest!.uvEditor()?.sel ?? [])) as { part: number; faces: number[] }[]).filter((x) => x.part === boxId).flatMap((x) => x.faces).sort((a, b) => a - b);
      const mid = (f: number): [number, number, number] => {
        const pts = box[f]!.tris.flat().map((v) => v.pos);
        return [0, 1, 2].map((k) => pts.reduce((a, p) => a + p[k]!, 0) / pts.length) as [number, number, number];
      };
      const taken = new Set<number>();
      for (const view of ['Numpad7', 'Control+Numpad7', 'Numpad1', 'Control+Numpad1', 'Numpad3', 'Control+Numpad3']) {
        await settleView(win, canvas, view, mid(0));
        for (let f = 0; f < box.length; f++) {
          if (taken.has(f)) continue;
          const [x, y] = await win.evaluate((p) => window.drydockTest!.project(p), mid(f));
          if (!(x > 8 && y > 8 && x < canvas.width - 8 && y < canvas.height - 8)) continue;
          // The Surface tab has no handle to take the press, so a click at a picked face's middle picks like any other.
          await win.mouse.click(canvas.x + x, canvas.y + y);
          await nextFrame(win);
          await expect.poll(async () => (await shown()).length, { timeout: 5_000 }).toBeGreaterThan(0);
          // A face in front of the one aimed at takes the click; the aimed face counts only when it is the one taken.
          if ((await shown()).join() === String(f)) taken.add(f);
        }
      }
      expect([...taken].sort(), 'every face is taken by a click at its middle from some view').toEqual(box.map((_, i) => i));
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  }, 300_000);

  it('surface faces: a click at a picked face\'s middle keeps the pick working on Surface, and Model keeps its handles', async () => {
    // Tasks 1 and 2 of the UI follow-up: the Surface tab has no Move handle (it hides Move, Rotate and Scale), so a click at
    // a picked face's middle picks the face under it; the Model tab keeps its handles, and a press on one changes no pick.
    // The pick is read from the view (#view's data-edit) and from the UV editor.
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-handle-click-'));
    const file = join(root, 'Box.SoH');
    const box = api.box([0, 0, 0], [20, 14, 8]);
    const made = api.applyEdit(api.newDesign('spacecraft', 'Box'), api.addPartOfType('Mesh', { faces: box })).design;
    const boxId = made.parts.at(-1)!.id;
    writeFileSync(file, api.saveDesign(made));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
      await expect.poll(() => win.evaluate(() => window.drydockTest!.drawnParts().length > 0), { timeout: 60_000 }).toBe(true);
      await pickOnSurface(win, boxId);
      await win.locator('#surface-header [data-level="faces"]').click();
      await expect.poll(() => win.locator('#surface-header [data-level="faces"]').getAttribute('aria-pressed'), { timeout: 10_000 }).toBe('true');
      await win.locator('#surface-header [data-action="uvs"]').click();
      await expect.poll(() => win.evaluate(() => window.drydockTest!.uvEditor() !== null), { timeout: 10_000 }).toBe(true);
      await pickRowOf(win, made, api.EMPTY_COMPANION, boxId, 0);
      const canvas = (await win.locator('#view canvas').boundingBox())!;
      const inUv = async (): Promise<number[]> => ((await win.evaluate(() => window.drydockTest!.uvEditor()?.sel ?? [])) as { part: number; faces: number[] }[]).filter((x) => x.part === boxId).flatMap((x) => x.faces).sort((a, b) => a - b);
      const inView = async (): Promise<number> => (await editState(win))?.picked ?? -1;
      const mid = (f: number): [number, number, number] => {
        const pts = box[f]!.tris.flat().map((v) => v.pos);
        return [0, 1, 2].map((k) => pts.reduce((a, p) => a + p[k]!, 0) / pts.length) as [number, number, number];
      };
      // The view the Move handle's middle and a face's middle share: Numpad3 and Control+Numpad3 look at opposite faces
      // (0 and 1), whose middles are one point on screen. On Model, face 0 picked, the handle sits there; from the far side
      // a click there is the handle's. On Surface there is none.
      const settle = (view: string): Promise<void> => settleView(win, canvas, view, mid(0));
      await settle('Numpad3');
      const [x, y] = await win.evaluate((p) => window.drydockTest!.project(p), mid(0));
      // One point on screen, to a millionth of a pixel: the two projections round in their last bit apart at some view widths.
      const [x1, y1] = await win.evaluate((p) => window.drydockTest!.project(p), mid(1));
      expect(Math.hypot(x1 - x, y1 - y), `faces 0 and 1 share a middle on screen: ${[x, y]} and ${[x1, y1]}`).toBeLessThan(1e-6);
      const at = (dx = 0): [number, number] => [canvas.x + x + dx, canvas.y + y];
      await win.mouse.move(canvas.x + 10, canvas.y + 10);
      await win.keyboard.press('Alt+A');
      await win.mouse.click(...at());
      await expect.poll(async () => (await inUv()).join(), { timeout: 5_000 }).toBe('0');
      // Face 0 picked and no handle on its middle: Move, Rotate and Scale and their handles are hidden on this tab.
      expect(await win.evaluate(() => document.getElementById('view')?.dataset.handles), 'no handle on the Surface tab').toBeUndefined();
      for (const t of ['move', 'rotate', 'scale']) expect(await win.locator(`#model-shelf #tools button[data-tool="${t}"]`).isHidden(), t).toBe(true);
      // The same click from face 0's side picks face 0 again; it stays the pick.
      await win.mouse.click(...at());
      await nextFrame(win);
      expect(await inUv()).toEqual([0]);
      await settle('Control+Numpad3');
      await nextFrame(win);
      // From the far side the click is on face 1, with nothing to take it: it picks face 1 and keeps it on every click in place.
      for (let k = 0; k < 3; k++) {
        await win.mouse.click(...at());
        await nextFrame(win);
        await expect.poll(async () => (await inUv()).join(), { timeout: 5_000, message: `face 1 is the pick after click ${k + 1}` }).toBe('1');
        expect(await inView(), `the view holds one pick after click ${k + 1}`).toBe(1);
        expect(await win.evaluate(() => document.body.dataset.state)).toBe('ready');
      }
      // Off the middle, a click picks the face under it.
      await win.mouse.click(...at(120));
      await expect.poll(async () => (await inUv()).join(), { timeout: 5_000 }).toBe('1');
      expect(await inView()).toBe(1);
      // The Model tab keeps its handles: seen from face 0's side, presses on picked face 1's handle keep face 1, and a
      // click off the handle picks face 0. Which face is picked is read from the side (Numpad1), where the handles sit at
      // that face's middle. The view is wider on Model, so the middles are read again there.
      await win.locator('#tabs button[data-id="model"]').click();
      await nextFrame(win);
      const wide = (await win.locator('#view canvas').boundingBox())!;
      const onModel = async (dx: number, clicks: number, face: number): Promise<void> => {
        await settle('Numpad3');
        const [mx, my] = await win.evaluate((p) => window.drydockTest!.project(p), mid(1));
        for (let k = 0; k < clicks; k++) {
          await win.mouse.click(wide.x + mx + dx, wide.y + my);
          await nextFrame(win);
          expect(await inView(), `the Model tab holds one picked face after click ${k + 1}, ${dx} px off the middle`).toBe(1);
        }
        await settle('Numpad1');
        const want = await win.evaluate((p) => window.drydockTest!.project(p), mid(face));
        await expect.poll(async () => {
          const raw = await win.evaluate(() => document.getElementById('view')?.dataset.handles);
          const pivot = raw ? (JSON.parse(raw) as { pivot: [number, number] }).pivot : null;
          return pivot !== null && Math.hypot(pivot[0] - want[0], pivot[1] - want[1]) < 2;
        }, { timeout: 5_000, message: `the Model tab's handles sit at face ${face}` }).toBe(true);
      };
      // On the middle itself stands the arrow of Push-pull; clicks on one of Move's own handles (50 px along) keep the pick.
      await onModel(50, 2, 1);
      await onModel(120, 1, 0);
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  }, 300_000);

  // Open: seen end-on on Model after Surface, the first click on the arrow out of the picked face does nothing and only the second opens Push-pull.
  it.todo('the arrow out of a picked face opens Push-pull at the first click, seen from its end after a change of tab');

  it('surface palette: import an image and pack', async () => {
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-surface-pack-'));
    // Three boxes; a 1-bit sign and two small indexed pictures, one on each.
    let d = api.newDesign('spacecraft', 'Pack');
    for (const x of [0, 20, 40]) d = api.applyEdit(d, api.addPartOfType('Mesh', { faces: api.box([x, 0, 0], [x + 8, 2, 4]) })).design;
    const file = join(root, 'Pack.SoH');
    writeFileSync(file, api.saveDesign(d));
    const rgb = (w: number, h: number, at: (x: number, y: number) => [number, number, number]): Uint8Array => {
      const px = new Uint8Array(w * h * 3);
      for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) px.set(at(x, y), (y * w + x) * 3);
      return encodePng(w, h, px);
    };
    const pics = {
      'sign.png': rgb(128, 32, (x, y) => ((x >> 3) + (y >> 3)) % 2 ? [255, 255, 255] : [20, 20, 20]),
      'red.png': rgb(48, 32, (x) => (x < 24 ? [200, 40, 40] : [240, 200, 60])),
      'blue.png': rgb(48, 32, (_x, y) => (y < 16 ? [40, 60, 200] : [90, 200, 220])),
    };
    for (const [name, png] of Object.entries(pics)) writeFileSync(join(root, name), png);
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
      const usedNow = async (): Promise<number> => Number((await paletteShown(win)).used.match(/\d+/)?.[0] ?? NaN);
      const ids = (await win.evaluate(() => window.drydockTest!.drawnParts())).slice(0, 3);
      expect(ids).toHaveLength(3);
      for (const [i, name] of Object.keys(pics).entries()) {
        await pickOnSurface(win, ids[i]!);
        await expect.poll(async () => (await paletteShown(win)).rows.length, { timeout: 60_000 }).toBeGreaterThan(0);
        const rows = (await paletteShown(win)).rows.length;
        // Add › From file…: the open dialog answers with the picture, then the import preview's Add.
        await app.evaluate(({ dialog }, path) => {
          dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [path] })) as unknown as typeof dialog.showOpenDialog;
        }, join(root, name));
        await win.locator('#palette .pal-tools button').first().click();
        await win.locator('#palette .floating-menu button[data-id="file"]').click();
        const add = win.locator('dialog.import-preview button.primary');
        await expect.poll(() => add.isEnabled(), { timeout: 60_000 }).toBe(true);
        await add.click();
        await expect.poll(async () => (await paletteShown(win)).rows.length, { timeout: 60_000 }).toBe(rows + 1);
      }
      // Each picture kept in the textures folder beside the design.
      for (const name of Object.keys(pics)) expect(existsSync(join(root, 'textures', name)), name).toBe(true);
      const usedBefore = await usedNow();
      // Pack: its preview, then Pack; the pictures share a sheet and the slots used drop.
      await surfaceHalf(win, 'detailing');
      await win.locator('#surface-right .gh-acts [data-action="pack"]').click();
      const pack = win.locator('dialog.pack-preview button.primary');
      await pack.click({ timeout: 60_000 });
      await surfaceHalf(win, 'materials');
      await expect.poll(usedNow, { timeout: 60_000 }).toBeLessThan(usedBefore);
      // The view draws what core gives for the packed design (the parity check's state half).
      const bytes = await savedBytes(win, file);
      const lines = await parityOf(win, 'surface-pack', bytes);
      expect(lines.length, lines.slice(0, 20).join('\n')).toBe(0);
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  }, 300_000);

  it('surface finish: tie a strip and preview', async () => {
    // A 20 x 4 ft strip on slot 2 (effectCoverDesign's maneuver strip, untied here): the finish panel ties it to the
    // maneuver drive, the header previews Off, Low and High (the view's state, never saved), and Play runs the game's
    // clock only while it is on (Surface A Task 6).
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-surface-finish-'));
    const faces = api.box([0, 0, 0], [20, 4, 1]);
    const d = api.applyEdits(api.newDesign('spacecraft', 'Strip'), [api.addPartOfType('Mesh', { faces }), api.setFaceAttributes(1, 'all', { texIndex: 2 })]).design;
    const file = join(root, 'Strip.SoH');
    writeFileSync(file, api.saveDesign(d));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
      await expect.poll(() => win.evaluate(() => window.drydockTest!.drawnParts().length), { timeout: 60_000 }).toBe(1);
      await pickOnSurface(win, 1);
      // The finish panel shows the part's faces; Play starts paused (the setting's default).
      await expect.poll(() => win.locator('#finish .fin-head').innerText(), { timeout: 30_000 }).toBe(TEXT.surface.finish.picked(faces.length));
      const play = win.locator('#surface-header [data-action="play"]');
      expect(await play.getAttribute('aria-pressed')).toBe('false');
      // System › Maneuver drive: one step.
      await win.locator('#finish select[data-field="system"]').selectOption('maneuver');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.surface.finish.steps.tie(TEXT.surface.systems.maneuver)));
      // The top face, as the view holds it: its effect frame (the state half, everywhere).
      const top = faces.findIndex((f) => f.tris.every((t) => t.every((c) => c.pos[2] === 1)));
      const coreTop = (): api.FaceColour => api.faceColours(api.loadDesign(readFileSync(file)), 1)![top]!;
      const effectNow = (): Promise<string | null> =>
        win.evaluate(([n, k]) => window.drydockTest!.viewFaceColours(1, Array.from({ length: n }, () => null))[k]?.effect?.file ?? null, [faces.length, top] as const);
      await expect.poll(effectNow, { timeout: 30_000 }).toBe('EffManeuver1.png'); // Live, paused: the first High frame
      const webgl = (await win.evaluate(() => document.querySelector<HTMLCanvasElement>('#view canvas')?.dataset.render)) === 'webgl';
      // The GPU half, where WebGL runs: the strip's pixel from above.
      await win.keyboard.press('Home');
      await win.keyboard.press('Numpad7');
      const at = await rightViewProjector(win, faces, 'top');
      const canvas = (await win.locator('#view canvas').boundingBox())!;
      const pixel = async (): Promise<number[]> => {
        await nextFrame(win);
        const shot = await win.locator('#view canvas').screenshot();
        if (process.env.FINISH_SHOT) writeFileSync(`${process.env.FINISH_SHOT}-${Date.now()}.png`, shot);
        const img = readPng(shot);
        const k = img.width / canvas.width;
        // Off the middle, where the move handles sit.
        const [x, y] = at([4, 1.2, 1]);
        return [...img.at(Math.round((x - canvas.x) * k), Math.round((y - canvas.y) * k))].slice(0, 3);
      };
      const seen: Record<string, { file: string | null; px: number[] | null }> = {};
      for (const st of ['off', 'low', 'high'] as const) {
        await win.locator(`#surface-header [data-state="${st}"]`).click();
        const want = st === 'off' ? null : st === 'low' ? 'EffManeuverLow1.png' : 'EffManeuver1.png';
        await expect.poll(effectNow, { timeout: 10_000 }).toBe(want);
        seen[st] = { file: want, px: webgl ? await pixel() : null };
      }
      if (webgl) {
        expect(seen.off!.px).not.toEqual(seen.low!.px);
        expect(seen.low!.px).not.toEqual(seen.high!.px);
        expect(seen.off!.px).not.toEqual(seen.high!.px);
      }
      // The preview never touched the design: the step is still the tie, and core reads the saved face's effect as before.
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undoThis(TEXT.surface.finish.steps.tie(TEXT.surface.systems.maneuver)));
      await win.keyboard.press('Control+S');
      await expect.poll(() => coreTop().effect?.file ?? null, { timeout: 10_000 }).toBe('EffManeuver1.png');
      const draws = (): Promise<number> => win.evaluate(() => Number(document.querySelector<HTMLCanvasElement>('#view canvas')?.dataset.draws ?? 0));
      // Play on: the setting goes through main and comes back; the view draws a step apart, and the frame moves on.
      await play.click();
      await expect.poll(() => play.getAttribute('aria-pressed'), { timeout: 10_000 }).toBe('true');
      if (webgl) {
        const d0 = await draws();
        await expect.poll(draws, { timeout: 5_000 }).toBeGreaterThan(d0 + 2);
        const f0 = await effectNow();
        // The maneuver drive's random frame never repeats from one step to the next (the game's rule).
        await expect.poll(async () => (await effectNow()) !== f0, { timeout: 5_000 }).toBe(true);
      }
      // Play off: the view rests. One second of idle with no draw (the check is the second itself, timed in the page).
      await play.click();
      await expect.poll(() => play.getAttribute('aria-pressed'), { timeout: 10_000 }).toBe('false');
      await expect.poll(effectNow, { timeout: 10_000 }).toBe('EffManeuver1.png');
      if (webgl) {
        await nextFrame(win);
        const idle = await win.evaluate(async () => {
          const c = document.querySelector<HTMLCanvasElement>('#view canvas')!;
          const before = c.dataset.draws;
          await new Promise((r) => setTimeout(r, 1000));
          return { before, after: c.dataset.draws };
        });
        expect(idle.after).toBe(idle.before);
      }
      // View › Animate Effects shows the same setting.
      const checked = (): Promise<boolean | undefined> =>
        app!.evaluate(({ Menu }, [view, label]) => Menu.getApplicationMenu()?.items.find((i) => i.label === view)?.submenu?.items.find((i) => i.label === label)?.checked, [TEXT.menu.view, TEXT.menu.animateEffects] as const);
      expect(await checked()).toBe(false);
      await play.click();
      await expect.poll(checked, { timeout: 10_000 }).toBe(true);
      await play.click();
      await expect.poll(checked, { timeout: 10_000 }).toBe(false);
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  }, 300_000);

  it('surface panels: finish layout, a texture at full size, and the UV editor beside a view that keeps its header', async () => {
    // UI follow-up Task 3: the Finish panel in its headings and rows with mixed inside the controls at the narrowest and
    // the default width, a texture opened at full size by a double click on its row (1, Home and Esc), and the UV editor
    // open at 1000, 1280 and 1920 px leaving the view the width its header's widest group needs.
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-surface-panels-'));
    const quad = (x: number): api.Face => {
      const c = (px: number, py: number) => ({ pos: [px, py, 0], uv: [px / 2, py / 2], normal: [0, 0, 1], extra: new Uint8Array([0]) });
      const a = c(x, 0), b = c(x, 1), cc = c(x + 1, 1), d = c(x + 1, 0);
      return { type: 2, attr: new Uint8Array([0]), tris: [[a, b, cc], [a, cc, d]], edges: [] } as unknown as api.Face;
    };
    const png = (r: number) => encodePng(16, 16, Uint8Array.from({ length: 16 * 16 * 3 }, (_, i) => (i % 3 === 0 ? r : 80)));
    const doc = new api.DesignDocument(api.applyEdits(api.newDesign('spacecraft', 'Panels'), [api.addPartOfType('Mesh', { faces: [quad(0), quad(1)] })]).design as never);
    const run = (e: api.Edit): void => void doc.apply(api.commandOf(e));
    run(api.applyTexture([{ part: 1, faces: [0] }], { png: png(200), name: 'Plates', repeats: true }));
    run(api.applyTexture([{ part: 1, faces: [1] }], { png: png(40), name: 'Sign', repeats: true }));
    run(api.setFinish([{ part: 1, faces: [0] }], { opacity: 0.5, shine: 0.2 }));
    const file = join(root, 'Panels.SoH');
    writeFileSync(file, api.saveDesign(doc.design as never));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
      // A real window size: the page's inner width is read back, as a maximized window can keep the size from being set.
      const resize = async (w: number): Promise<void> => {
        await expect
          .poll(async () => {
            await app!.evaluate(({ BrowserWindow }, width) => {
              const win = BrowserWindow.getAllWindows()[0]!;
              if (win.isMaximized()) win.unmaximize();
              win.setContentSize(width, 800);
            }, w);
            await new Promise((r) => setTimeout(r, 400));
            return win.evaluate(() => window.innerWidth);
          }, { timeout: 30_000 })
          .toBe(w);
      };
      await resize(1280);
      await pickOnSurface(win, 1);
      await expect.poll(() => win.locator('#finish .fin-head').innerText(), { timeout: 30_000 }).toBe(TEXT.surface.finish.picked(2));
      // The headings and rows read in order, one label and one control to a row, and mixed only inside a control.
      const t = TEXT.surface.finish;
      expect(await win.locator('#finish .fin-heading').allInnerTexts()).toEqual([t.headings.texture, t.headings.paint, t.headings.surface, t.headings.glow, t.headings.system, t.headings.look].map((x) => x.toUpperCase()));
      expect(await win.locator('#finish .fin-row').evaluateAll((rows) => rows.every((r) => r.children.length === 2 && (r.children[0] as HTMLElement).tagName === 'LABEL'))).toBe(true);
      const loose = await win.evaluate((mixed) => [...document.querySelectorAll<HTMLElement>('#finish *')].filter((e) => e.children.length === 0 && e.textContent === mixed && !e.closest('select') && !e.classList.contains('fin-value')).length, TEXT.surface.mixed);
      expect(loose).toBe(0);
      expect(await win.locator('#finish [data-value="opacity"]').innerText()).toBe(TEXT.surface.mixed);
      expect(await win.locator('#finish [data-row="station"]').isHidden()).toBe(true);
      // At the narrowest width (the panel's own CSS variable, as the splitter sets it) no control leaves the panel.
      for (const px of [220, 280]) {
        await win.evaluate((w) => document.documentElement.style.setProperty('--right-width', `${w}px`), px);
        const outside = await win.evaluate(() => {
          const box = document.querySelector('#finish')!.getBoundingClientRect();
          return [...document.querySelectorAll<HTMLElement>('#finish .fin-row:not([hidden]) .fin-label, #finish .fin-row:not([hidden]) .fin-control > *')].filter((e) => {
            const r = e.getBoundingClientRect();
            return r.right > box.right + 0.5 || r.left < box.left - 0.5 || (e.classList.contains('fin-label') && e.scrollWidth > e.clientWidth + 1);
          }).map((e) => e.className || e.tagName);
        });
        expect(outside, `at ${px} px`).toEqual([]);
      }
      // A texture at full size: a double click on the row's picture opens the view, 1 and Home zoom, Esc closes.
      const row = win.locator('#palette .tex-row', { hasText: 'Plates' });
      await row.locator('.thumb').dblclick();
      const view = win.locator('dialog.image-view[open]');
      await expect.poll(() => view.count(), { timeout: 10_000 }).toBe(1);
      expect(await view.locator('h2').innerText()).toContain('Plates');
      await win.keyboard.press('1');
      expect(Number(await view.locator('.iv-viewport').getAttribute('data-zoom'))).toBe(1 / (await win.evaluate(() => window.devicePixelRatio)));
      await win.keyboard.press('Home');
      expect(await view.locator('.iv-viewport').getAttribute('data-fitted')).toBe('true');
      await win.keyboard.press('Escape');
      await expect.poll(() => win.locator('dialog.image-view').count(), { timeout: 10_000 }).toBe(0);
      // View image heads the row's menu.
      await row.click({ button: 'right' });
      expect(await win.locator('.floating-menu button, .floating-menu [role="menuitem"]').first().innerText()).toBe(TEXT.surface.rowMenu.view);
      await win.keyboard.press('Escape');
      // The UV editor beside the view: the view keeps its header's width at 1000, 1280 and 1920 px.
      await win.locator('#surface-header [data-action="uvs"]').click();
      for (const w of [1000, 1280, 1920]) {
        await resize(w);
        const m = await win.evaluate(() => {
          const view = document.querySelector('#frame-middle > :last-child')!.getBoundingClientRect().width;
          const head = document.querySelector('#surface-header') as HTMLElement;
          const widest = Math.max(...[...head.children].map((c) => (c as HTMLElement).scrollWidth));
          return { view, widest, cut: head.scrollWidth > head.clientWidth + 1 };
        });
        expect(m.cut, `header at ${w} px`).toBe(false);
        expect(m.view, `view at ${w} px`).toBeGreaterThanOrEqual(m.widest);
      }
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  }, 300_000);

  /** `d` with `edits` run as a document runs them (their companion steps too), from `c`. */
  const withCompanion = (d: api.Design, c: api.Companion, edits: readonly api.Edit[]): { d: api.Design; c: api.Companion } => {
    const doc = new api.DesignDocument(d as never, { companion: c as never });
    for (const e of edits) doc.apply(api.commandOf(e));
    return { d: doc.design as api.Design, c: doc.companion as api.Companion };
  };

  it('surface uvs: atlas four textures', async () => {
    // Surface B Task 5: four small pictures on four Mesh boxes, each on a slot of its own; the four boxes picked, a
    // texture row's menu › Atlas into One Sheet, the preview's Apply: one step, three slots fewer used, and the view's
    // parity check's state half passes on the design as saved.
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-surface-atlas-'));
    const file = join(root, 'Atlas.SoH');
    let made = { d: api.newDesign('spacecraft', 'Atlas'), c: api.EMPTY_COMPANION as api.Companion };
    const boxes: number[] = [];
    for (let i = 0; i < 4; i++) {
      made = withCompanion(made.d, made.c, [api.addPartOfType('Mesh', { faces: api.box([8 * i, 0, 0], [8 * i + 6, 6, 6]) })]);
      const id = made.d.parts.at(-1)!.id;
      boxes.push(id);
      made = withCompanion(made.d, made.c, [api.applyTexture([{ part: id }], { png: flatPng(16, 16, 60 + 40 * i), name: `Sign ${i + 1}`, repeats: false }, { projection: 'fit' })]);
    }
    const textures = api.surfaceOf(made.d, made.c).textures.filter((t) => /^Sign \d$/.test(t.name));
    expect(textures.filter((t) => t.place && !t.repeats)).toHaveLength(4);
    const slotsBefore = api.slotsUsed(made.d)!;
    writeFileSync(file, api.saveDesign(made.d));
    writeFileSync(api.companionPathOf(file), api.writeCompanion(made.c));
    const before = readFileSync(file);
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
      // The four boxes picked in the outliner (Ctrl+click adds), then the Surface tab.
      await win.locator('#tabs button[data-id="model"]').click();
      await win.locator(`#outliner .ol-row[data-part="${boxes[0]}"]`).click({ timeout: 30_000 });
      for (const id of boxes.slice(1)) await win.locator(`#outliner .ol-row[data-part="${id}"]`).click({ modifiers: ['Control'] });
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain('4');
      await win.locator('#tabs button[data-id="surface"]').click();
      await surfaceHalf(win, 'materials');
      // A texture row's menu › Atlas into One Sheet; the preview names the four textures; Apply.
      const row = win.locator(`#palette .tex-row[data-texture="${textures[0]!.id}"]`);
      await row.click({ button: 'right', timeout: 30_000 });
      await win.locator('#palette .floating-menu [data-id="atlas"]').click({ timeout: 10_000 });
      const dialog = win.locator('dialog.atlas-preview');
      await expect.poll(() => dialog.isVisible(), { timeout: 30_000 }).toBe(true);
      expect(await dialog.innerText()).toContain(TEXT.surface.uv.atlas.textures(4));
      await dialog.locator('[data-action="apply"]').click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 30_000 }).toBe(TEXT.menu.undoThis(TEXT.surface.uv.atlas.step));
      await win.keyboard.press('Control+S');
      await expect.poll(() => !readFileSync(file).equals(before), { timeout: 20_000 }).toBe(true);
      const saved = readFileSync(file);
      expect(api.slotsUsed(api.loadDesign(saved))).toBe(slotsBefore - 3);
      // The view draws the atlased design as core says it looks: the parity check's state half.
      const lines = await parityOf(win, 'atlas', new Uint8Array(saved));
      expect(lines.length, lines.slice(0, 20).join('\n')).toBe(0);
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  }, 300_000);

  // Shell-built ships (the final review's item (a)): most smaller ships are bulked with Hull parts round the real hull, so
  // every hull part a person wants to texture lies under another Hull part. Isolated with Hide Unselected (Shift+H) or
  // with Local View (Numpad /), a click on its face in Surface's Faces level picks that part's face, never the shell's.
  // Run on copies of the Aether Starfinder (Bulked).SoH; each skips by name when missing.
  for (const sample of ['Aether Starfinder (Bulked).SoH']) {
    it(`surface uvs: on ${sample}, a covered hull part isolated with Hide Unselected and with Local View has its own faces picked, not the shell's`, async () => {
      const samples = process.env.SOH_SAMPLES ?? join(appDir, '..', '..', 'resources');
      if (!existsSync(join(samples, sample))) {
        console.log(`surface uvs shell: ${sample} not found in ${samples}, skipped`);
        return;
      }
      const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-shell-'));
      const file = join(root, sample);
      copyFileSync(join(samples, sample), file);
      const d0 = api.loadDesign(readFileSync(file));
      const aim = coveredHullFace(d0);
      expect(aim, `${sample} has a Hull part under another Hull part`).not.toBeNull();
      const { part, face, at, axis, sign, cover } = aim!;
      console.log(`surface uvs shell: ${sample}, part ${part} face ${face} under part ${cover}, seen along ${'xyz'[axis]}${sign > 0 ? '+' : '-'}`);
      try {
        app = await launch({
          args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
          cwd: appDir,
          env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
        });
        const win = await designPage(app);
        await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
        await expect.poll(() => win.evaluate(() => window.drydockTest!.drawnParts().length > 0), { timeout: 60_000 }).toBe(true);
        const view = ['Numpad3', 'Numpad1', 'Numpad7'][axis]!;
        /** The picked faces, by part: those on the picked texture row and those on others. */
        const pickedParts = async (): Promise<Map<number, number>> => {
          const st = (await win.evaluate(() => window.drydockTest!.uvEditor())) as { sel: api.UvSelection[]; hidden: api.UvSelection[] } | null;
          const by = new Map<number, number>();
          for (const x of [...(st?.sel ?? []), ...(st?.hidden ?? [])]) by.set(x.part, (by.get(x.part) ?? 0) + (Array.isArray(x.faces) ? x.faces.length : 0));
          return by;
        };
        /** Part `part` picked alone (Outliner filter), the view turned to look at the face and framed on the part. */
        const aimAt = async (): Promise<void> => {
          await pickOnSurface(win, part);
          const canvas = (await win.locator('#view canvas').boundingBox())!;
          await win.mouse.move(canvas.x + 10, canvas.y + 10);
          await win.keyboard.press(sign > 0 ? view : `Control+${view}`);
          await win.keyboard.press('NumpadDecimal');
        };
        let shot = 0;
        /**
         * Faces level and the UV editor on (the view narrows beside it), the editor following the face's texture row;
         * then a click at the face's point once the view holds still (`some`: it must pick a face at least).
         */
        const clickFace = async (some = true): Promise<Map<number, number>> => {
          await win.locator('#surface-header [data-level="faces"]').click();
          await expect.poll(() => win.locator('#surface-header [data-level="faces"]').getAttribute('aria-pressed'), { timeout: 10_000 }).toBe('true');
          if ((await win.evaluate(() => window.drydockTest!.uvEditor())) === null) await win.locator('#surface-header [data-action="uvs"]').click();
          await expect.poll(() => win.evaluate(() => window.drydockTest!.uvEditor() !== null), { timeout: 10_000 }).toBe(true);
          await pickRowOf(win, d0, api.EMPTY_COMPANION, part, face);
          let last = '';
          await expect.poll(async () => {
            const now = JSON.stringify([await win.evaluate((p) => window.drydockTest!.project(p), at), await win.locator('#view canvas').boundingBox()]);
            const still = now === last;
            last = now;
            return still;
          }, { timeout: 10_000, interval: 100 }).toBe(true);
          const [[x, y], canvas] = JSON.parse(last) as [[number, number], { x: number; y: number; width: number; height: number }];
          expect(x > 0 && x < canvas.width && y > 0 && y < canvas.height, `the face's point is on the canvas: ${x}, ${y}`).toBe(true);
          await win.mouse.click(canvas.x + x, canvas.y + y);
          await nextFrame(win);
          const shots = process.env.DRYDOCK_SHOTS;
          if (shots) await win.screenshot({ path: join(shots, `surface-uvs-shell-${sample.replace(/\W+/g, '-')}-${++shot}.png`) });
          if (some) await expect.poll(async () => (await pickedParts()).size, { timeout: 10_000 }).toBeGreaterThan(0);
          else await new Promise((r) => setTimeout(r, 1_000));
          return pickedParts();
        };
        /** Out of Faces level and edit mode, back on the Model tab in object mode. */
        const leaveFaces = async (): Promise<void> => {
          await win.locator('#surface-header [data-level="parts"]').click();
          await win.locator('#tabs button[data-id="model"]').click();
          if ((await editState(win)) !== null) {
            const canvas = (await win.locator('#view canvas').boundingBox())!;
            await win.mouse.move(canvas.x + canvas.width / 2, canvas.y + canvas.height / 2);
            await win.keyboard.press('Tab');
          }
          await expect.poll(() => editState(win), { timeout: 10_000 }).toBeNull();
        };

        // The Starfinder's maker locked most of its parts: a person unlocks them first (Unlock All, one step).
        if (d0.parts.some((p) => api.isLocked(p))) {
          await win.locator('#tabs button[data-id="model"]').click();
          const clicked = await app.evaluate(({ Menu }, label) => {
            const find = (items: Electron.MenuItem[]): Electron.MenuItem | undefined => {
              for (const i of items) {
                if (i.label === label) return i;
                const sub = i.submenu ? find(i.submenu.items) : undefined;
                if (sub) return sub;
              }
              return undefined;
            };
            const item = find(Menu.getApplicationMenu()?.items ?? []);
            if (!item?.enabled) return false;
            (item.click as () => void)();
            return true;
          }, TEXT.menu.unlockAll);
          expect(clicked, 'Unlock All in the menu').toBe(true);
          await expect.poll(() => undoLabelOf(app!), { timeout: 30_000 }).toBe(TEXT.menu.undoThis(TEXT.menu.unlockStep));
        }

        // Everything shown: the click at the face's point doesn't reach the part (the shell is over it), which is why a
        // person isolates the part.
        await aimAt();
        const open = await clickFace(false);
        console.log(`surface uvs shell: ${sample}, with every part shown the click picked ${JSON.stringify([...open])}`);
        expect([...open.keys()], `with every part shown the click is not on the part (${cover} is over it)`).not.toContain(part);
        await leaveFaces();

        // Hide Unselected: the other parts go (one step), the camera stays, and the same click takes the part's own face.
        await pickOnSurface(win, part);
        await win.locator('#tabs button[data-id="model"]').click();
        const canvas = (await win.locator('#view canvas').boundingBox())!;
        await win.mouse.move(canvas.x + 10, canvas.y + 10);
        await win.keyboard.press('Shift+KeyH');
        await expect.poll(() => undoLabelOf(app!), { timeout: 30_000 }).toBe(TEXT.menu.undoThis(TEXT.menu.hideStep));
        await win.locator('#tabs button[data-id="surface"]').click();
        await surfaceHalf(win, 'materials');
        const hidden = await clickFace();
        expect([...hidden.keys()], 'Hide Unselected: only the isolated part\'s faces are picked').toEqual([part]);
        await leaveFaces();
        await win.keyboard.press('Control+Z');
        await expect.poll(() => undoLabelOf(app!), { timeout: 30_000 }).not.toBe(TEXT.menu.undoThis(TEXT.menu.hideStep));

        // Local View: the part alone in the view, no step; framed on it again, the click takes its own face.
        await pickOnSurface(win, part);
        await win.locator('#tabs button[data-id="model"]').click();
        await win.mouse.move(canvas.x + 10, canvas.y + 10);
        const undoBefore = await undoLabelOf(app);
        await win.keyboard.press('NumpadDivide');
        await expect.poll(() => win.locator('#model-header [data-note="local-view"]').isVisible(), { timeout: 30_000 }).toBe(true);
        expect(await undoLabelOf(app), 'Local View is no step').toBe(undoBefore);
        await aimAt();
        const local = await clickFace();
        expect([...local.keys()], 'Local View: only the isolated part\'s faces are picked').toEqual([part]);
      } finally {
        await cleanUp(killApp, () => rmSync(root, RM));
      }
    }, 300_000);
  }

  /** The UV editor's photo helpers for the Repeat checks: the editor open on a texture row, Repeat read, the view zoomed or panned by the real mouse, a photo of the editor. */
  function repeatPhotos(win: Page) {
    const shots = process.env.DRYDOCK_SHOTS;
    const toggle = win.locator('#uv-editor [data-toggle="repeat"]');
    const covers = async (): Promise<void> => {
      await expect.poll(async () => {
        const c = (await win.evaluate(() => window.drydockTest!.uvCanvas()))!;
        return c.repeat && c.view.every((x, i) => Math.abs(x - c.quad[i]!) < 1e-4 * Math.max(1, Math.abs(x)));
      }, { timeout: 10_000 }).toBe(true);
    };
    const canvasBox = async () => (await win.locator('#uv-editor canvas').boundingBox())!;
    return {
      toggle,
      covers,
      shot: async (name: string): Promise<void> => {
        await win.waitForTimeout(300);
        if (shots) await win.locator('#uv-editor').screenshot({ path: join(shots, `task-7-${name}.png`) });
      },
      row: async (id: string): Promise<void> => {
        await win.locator(`#palette .tex-row[data-texture="${id}"]`).click({ timeout: 30_000 });
        await win.waitForTimeout(500);
      },
      out: async (ticks = 6): Promise<void> => {
        const b = await canvasBox();
        await win.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
        for (let k = 0; k < ticks; k++) await win.mouse.wheel(0, 400);
        await win.waitForTimeout(200);
      },
      /** A middle-button drag by (dx, dy) CSS px from the middle of the canvas. */
      drag: async (dx: number, dy: number): Promise<void> => {
        const b = await canvasBox();
        const [x, y] = [b.x + b.width / 2, b.y + b.height / 2];
        await win.mouse.move(x, y);
        await win.mouse.down({ button: 'middle' });
        await win.mouse.move(x + dx, y + dy, { steps: 4 });
        await win.mouse.up({ button: 'middle' });
        await win.waitForTimeout(200);
      },
      /** CSS px an image height / width takes in the editor now. */
      size: async (): Promise<[number, number]> => {
        const [a, b, c] = (await win.evaluate(() => [window.drydockTest!.uvToPx([0, 0]), window.drydockTest!.uvToPx([1, 0]), window.drydockTest!.uvToPx([0, 1])]))! as [number, number][];
        return [b![0] - a![0], a![1] - c![1]];
      },
    };
  }

  it('surface uvs: Repeat photographed on a piece of a shared sheet, a library texture that clamps up and down, and the Effects layer', async () => {
    // UI follow-up Task 7, step 4. Built here: four patterned Pictures on four boxes, put on one shared sheet by
    // packPalette (Pack); a box on library texture 123 (clamped up and down); a box tied to the shield.
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-repeat-photos-'));
    const file = join(root, 'RepeatPhotos.SoH');
    const pattern = (k: number): Uint8Array => {
      const px = new Uint8Array(32 * 32 * 3);
      for (let y = 0; y < 32; y++) for (let x = 0; x < 32; x++) px.set(((x >> 2) + (y >> 2)) % 2 ? [60 + 50 * k, 200 - 40 * k, 90] : [20, 30 + 40 * k, 220 - 30 * k], (y * 32 + x) * 3);
      return encodePng(32, 32, px);
    };
    let made = { d: api.newDesign('spacecraft', 'RepeatPhotos'), c: api.EMPTY_COMPANION as api.Companion };
    for (let i = 0; i < 6; i++) made = withCompanion(made.d, made.c, [api.addPartOfType('Mesh', { faces: api.box([8 * i, 0, 0], [8 * i + 6, 6, 6]) })]);
    const ids = made.d.parts.slice(-6).map((p) => p.id);
    for (let i = 0; i < 4; i++) made = withCompanion(made.d, made.c, [api.applyTexture([{ part: ids[i]! }], { png: pattern(i), name: `Sign ${i + 1}`, repeats: false }, { projection: 'fit' })]);
    made = withCompanion(made.d, made.c, [api.packPalette()]);
    // The library texture: slot 14 holds id 123, which the game clamps up and down.
    made = withCompanion(made.d, made.c, [api.setPaletteSlot(14, { texLibId: 123, image: null, imageName: '' } as never), api.setFaceAttributes(ids[4]!, 'all', { texIndex: 14 })]);
    made = withCompanion(made.d, made.c, [api.tieToSystem([{ part: ids[5]!, faces: [0, 1] }], 'shield')]);
    const surf = api.surfaceOf(made.d, made.c).textures;
    const sheet = surf.find((t) => t.name === 'Sign 2')!;
    expect(sheet.place?.rect, 'Sign 2 is a piece of a shared sheet').toBeDefined();
    const lib = surf.find((t) => t.place?.slot === 14)!;
    expect(lib, 'a row for library texture 123').toBeDefined();
    writeFileSync(file, api.saveDesign(made.d));
    writeFileSync(api.companionPathOf(file), api.writeCompanion(made.c));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
      const pick = async (part: number): Promise<void> => {
        await win.locator('#tabs button[data-id="model"]').click();
        await win.locator(`#outliner .ol-row[data-part="${part}"]`).click({ timeout: 30_000 });
        await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, part));
        await win.locator('#tabs button[data-id="surface"]').click();
        await surfaceHalf(win, 'materials');
      };
      await pick(ids[1]!);
      await win.locator('#surface-header [data-action="uvs"]').click();
      const r = repeatPhotos(win);
      await r.row(sheet.id);
      await expect.poll(() => r.toggle.getAttribute('aria-pressed'), { timeout: 10_000 }).toBe('false');
      // With faces of it selected the switch stands in the Options menu.
      await win.locator('#uv-editor [data-action="options"]').click();
      await win.locator('#uv-editor .floating-menu [data-id="repeat"]').click();
      await r.covers();
      await r.shot('sheet-piece-framed');
      await r.out(4);
      await r.covers();
      await r.shot('sheet-piece-zoomed-out');
      // The library texture, clamped up and down: dragged down by one and a half image heights, the view lies above its top.
      await pick(ids[4]!);
      await win.locator('#surface-header [data-action="uvs"]').click(); // pick shut the editor
      await r.row(lib.id);
      await r.covers();
      const [, high] = await r.size();
      await r.drag(0, 1.5 * high);
      await r.covers();
      await r.shot('library-123-past-top');
      await r.out(3);
      await r.shot('library-123-past-top-out');
      // The Effects layer: the tied box's faces, the effect's frame.
      await pick(ids[5]!);
      await win.locator('#surface-header [data-action="uvs"]').click();
      const tiedRow = surf.find((t) => api.facesWhere(made.d, made.c, { texture: t.id }).some((x) => x.part === ids[5] && (x.faces as number[]).includes(0)))!;
      await r.row(tiedRow.id);
      await win.locator('#uv-editor [data-action="options"]').click();
      await win.locator('#uv-editor .floating-menu [data-id="effect"]').click();
      await win.waitForTimeout(800);
      await r.shot('effects-layer');
      await r.out(4);
      await r.shot('effects-layer-out');
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  }, 600_000);

  it('surface sizes: library and long thin images show whole', async () => {
    // Surface C Task 13. Built here: a 2 x 16 ft panel showing all of a 256 x 2048 picture (its texels square), the same
    // picture squashed onto a 6 ft square, a panel on library texture 123 (256 x 8192), and an 8 x 1 ft panel on a
    // 1024 x 64 sign. The picker's thumbnails, the UV editor, the Checker and the projection's frame each show the
    // image's own shape. Photos go to DRYDOCK_SHOTS.
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-sizes-'));
    const file = join(root, 'Sizes.SoH');
    /** A picture w x h: bands of color up it, a light line every 64 px both ways, a red top row and a green bottom row. */
    const banded = (w: number, h: number): Uint8Array => {
      const px = new Uint8Array(w * h * 3);
      for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
        const line = x % 64 < 3 || y % 64 < 3;
        px.set(y < 12 ? [230, 40, 40] : y >= h - 12 ? [40, 200, 60] : line ? [235, 235, 235] : [40 + Math.floor((y * 180) / h), 60, 200 - Math.floor((y * 150) / h)], (y * w + x) * 3);
      }
      return encodePng(w, h, px);
    };
    const flat = (x: number, y: number, w: number, h: number) => api.mesh([[x, y, 0], [x + w, y, 0], [x + w, y + h, 0], [x, y + h, 0]], [[0, 1, 2, 3]]);
    const sizes: [number, number, number, number][] = [[0, 0, 2, 16], [4, 5, 6, 6], [12, 0, 8, 8], [4, 14, 8, 1]];
    let made = { d: api.newDesign('spacecraft', 'Sizes'), c: api.EMPTY_COMPANION as api.Companion };
    for (const [x, y, w, h] of sizes) made = withCompanion(made.d, made.c, [api.addPartOfType('Mesh', { faces: flat(x, y, w, h) })]);
    const ids = made.d.parts.slice(-4).map((p) => p.id) as [number, number, number, number];
    const whole = (k: number): api.Edit => {
      const [x, y, w, h] = sizes[k]!;
      return api.setUVs({ part: ids[k]!, face: 0 }, api.facesOf(made.d, ids[k]!)[0]!.tris.flat().map((v): [number, number] => [(v.pos[0] - x) / w, (v.pos[1] - y) / h]));
    };
    made = withCompanion(made.d, made.c, [whole(0), whole(1), whole(3)]);
    made = withCompanion(made.d, made.c, [api.applyTexture([{ part: ids[0] }, { part: ids[1] }], { png: banded(256, 2048), name: 'Strip', repeats: false }, { projection: 'keep' })]);
    made = withCompanion(made.d, made.c, [api.applyTexture([{ part: ids[3] }], { png: banded(1024, 64), name: 'Long sign', repeats: false }, { projection: 'keep' })]);
    made = withCompanion(made.d, made.c, [api.applyTexture([{ part: ids[2], include: 'all' }], { library: 123 }, { projection: 'repeat', size: 8 })]);
    const list = api.surfaceOf(made.d, made.c).textures;
    const rowOf = (name: RegExp) => list.find((t) => name.test(t.name))!;
    const lib = list.find((t) => 'library' in t.source && t.source.library === 123)!;
    writeFileSync(file, api.saveDesign(made.d));
    writeFileSync(api.companionPathOf(file), api.writeCompanion(made.c));
    const shots = process.env.DRYDOCK_SHOTS;
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
      await win.keyboard.press('Numpad7');
      const pick = async (part: number): Promise<void> => {
        await win.locator('#tabs button[data-id="model"]').click();
        await win.locator(`#outliner .ol-row[data-part="${part}"]`).click({ timeout: 30_000 });
        await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, part));
        await win.locator('#tabs button[data-id="surface"]').click();
        await surfaceHalf(win, 'materials');
      };
      const shot = async (name: string, what: { screenshot(o: { path: string }): Promise<unknown> } = win): Promise<void> => {
        await win.waitForTimeout(500);
        if (shots) await what.screenshot({ path: join(shots, `task-13-${name}.png`) });
      };
      await pick(ids[2]);
      await expect.poll(() => win.evaluate(() => window.drydockTest!.texturesPending()), { timeout: 60_000 }).toBe(0);
      // ---- the picker's thumbnails: 114, 120, 121 and 123, each filling a good part of its square both ways.
      await win.locator('#palette .pal-tools button').first().click();
      await win.locator('#palette .floating-menu button[data-id="library"]').click();
      const picker = win.locator('dialog.library-picker');
      const shape = async (id: number): Promise<number> => {
        const tex = picker.locator(`button.tex[data-tex="${id}"]`);
        await tex.scrollIntoViewIfNeeded();
        await expect.poll(() => tex.locator('img').evaluate((i) => (i as HTMLImageElement).naturalWidth), { timeout: 30_000 }).toBeGreaterThan(0);
        return tex.locator('img').evaluate((i) => (i as HTMLImageElement).naturalWidth / (i as HTMLImageElement).naturalHeight);
      };
      expect(await shape(114)).toBe(1);
      expect(await shape(121)).toBe(2);
      expect(await shape(120)).toBeCloseTo(173 / 206, 1);
      const sheet = await shape(123);
      expect(sheet).toBeGreaterThan(0.5);
      expect(sheet).toBeLessThan(2);
      expect(await picker.locator('button.tex[data-tex="123"]').getAttribute('title')).toContain('256 x 8192');
      await picker.locator('button.tex[data-tex="123"]').scrollIntoViewIfNeeded();
      await shot('thumbnails', picker);
      for (const id of [114, 120, 121, 123]) await shot(`thumbnail-${id}`, picker.locator(`button.tex[data-tex="${id}"]`));
      await win.keyboard.press('Escape');
      // ---- library texture 123 in the UV editor: the whole 256 x 8192, its own shape.
      await win.locator('#surface-header [data-action="uvs"]').click();
      await win.locator(`#palette .tex-row[data-texture="${lib.id}"]`).click({ timeout: 30_000 });
      const ratio = async (): Promise<number> => {
        const [a, b, c] = (await win.evaluate(() => [window.drydockTest!.uvToPx([0, 0]), window.drydockTest!.uvToPx([1, 0]), window.drydockTest!.uvToPx([0, 1])]))! as [number, number][];
        return (a![1] - c![1]) / (b![0] - a![0]);
      };
      await expect.poll(async () => Math.abs((await ratio()) - 32) < 0.01, { timeout: 30_000 }).toBe(true);
      await shot('library-123-in-the-uv-editor', win.locator('#uv-editor'));
      await win.locator(`#palette .tex-row[data-texture="${rowOf(/^Strip/).id}"]`).click({ timeout: 30_000 });
      await expect.poll(async () => Math.abs((await ratio()) - 8) < 0.01, { timeout: 30_000 }).toBe(true);
      await shot('strip-256x2048-in-the-uv-editor', win.locator('#uv-editor'));
      await win.locator('#surface-header [data-action="uvs"]').click();
      // ---- the Checker on the 256 x 2048 picture: square where its texels are, drawn out where they are squashed.
      await surfaceHalf(win, 'detailing');
      for (const [name, part] of [['checker-square-texels', ids[0]], ['checker-squashed', ids[1]]] as const) {
        await pick(part);
        await surfaceHalf(win, 'detailing');
        const button = win.locator('#surface-header [data-display="checker"]');
        if ((await button.getAttribute('aria-pressed')) !== 'true') await button.click();
        await expect.poll(() => win.evaluate(() => window.drydockTest!.uvDisplays()), { timeout: 30_000 }).toMatchObject({ busy: false, drawn: { faces: 1 }, on: ['checker'] });
        await shot(name, win.locator('#view canvas'));
      }
      await win.locator('#surface-header [data-display="checker"]').click();
      // ---- Plane on the 1024 x 64 sign's panel: the frame is the sign's shape, 16 x 1 ft, where a square was drawn.
      await pick(ids[3]);
      const spot = (await win.evaluate(() => window.drydockTest!.project([8, 14.5, 0])))! as [number, number];
      const canvas = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.move(canvas.x + spot[0], canvas.y + spot[1]);
      await win.keyboard.press('KeyU');
      await win.locator('#view .floating-menu [data-id="plane"]').click({ timeout: 10_000 });
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 30_000 }).toContain(TEXT.surface.uv.projection.kinds.plane);
      await shot('plane-frame-on-a-1024x64-sign', win.locator('#view canvas'));
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  }, 600_000);

  /**
   * Surface C Task 18B's design for the layers and outline cases: one Mesh part of two flat 6 ft quads, a picture of
   * `size` px on it as the texture "Hull plates" (each quad's UVs over its own half of the picture), saved with its
   * companion. Answers the file and the ids.
   */
  const layeredDesign = (root: string, size = 512): { file: string; part: number; texture: string } => {
    const banded = (w: number, h: number): Uint8Array => {
      const px = new Uint8Array(w * h * 3);
      for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
        const line = x % 64 < 3 || y % 64 < 3;
        px.set(line ? [235, 235, 235] : [50 + Math.floor((y * 150) / h), 90, 190 - Math.floor((x * 120) / w)], (y * w + x) * 3);
      }
      return encodePng(w, h, px);
    };
    const pts: [number, number, number][] = [[0, 0, 0], [6, 0, 0], [6, 6, 0], [0, 6, 0], [8, 0, 0], [14, 0, 0], [14, 6, 0], [8, 6, 0]];
    let made = withCompanion(api.newDesign('spacecraft', 'Layers'), api.EMPTY_COMPANION, [api.addPartOfType('Mesh', { faces: api.mesh(pts, [[0, 1, 2, 3], [4, 5, 6, 7]]) })]);
    const part = made.d.parts.at(-1)!.id;
    const faces = api.facesOf(made.d, part);
    const uv = (f: number) => faces[f]!.tris.flat().map((v): [number, number] => [(f ? 0.55 : 0.05) + (v.pos[0] - (f ? 8 : 0)) / 6 * 0.4, 0.1 + (v.pos[1] / 6) * 0.8]);
    made = withCompanion(made.d, made.c, [api.setUVs({ part, face: 0 }, uv(0)), api.setUVs({ part, face: 1 }, uv(1))]);
    made = withCompanion(made.d, made.c, [api.applyTexture([{ part }], { png: banded(size, size), name: 'Hull plates', repeats: false }, { projection: 'keep' })]);
    const file = join(root, 'Layers.SoH');
    writeFileSync(file, api.saveDesign(made.d));
    writeFileSync(api.companionPathOf(file), api.writeCompanion(made.c));
    return { file, part, texture: api.surfaceOf(made.d, made.c).textures.find((t) => /^Hull plates/.test(t.name))!.id };
  };

  /** Sets the window's content width (its height 800) and waits for the page to say so. */
  const widthOf = async (a: ElectronApplication, win: Page, w: number): Promise<void> => {
    await expect
      .poll(async () => {
        await a.evaluate(({ BrowserWindow }, width) => {
          const bw = BrowserWindow.getAllWindows()[0]!;
          if (bw.isMaximized()) bw.unmaximize();
          bw.setContentSize(width, 800);
        }, w);
        await new Promise((r) => setTimeout(r, 400));
        return win.evaluate(() => window.innerWidth);
      }, { timeout: 30_000 })
      .toBe(w);
  };

  /**
   * How many pixels of two photos differ by more than 40 in a channel. `within` limits it to a box given in CSS px of a photo
   * of the whole window, `page` being the window's inner width in CSS px (the photo is that many times wider at a pixel ratio over 1).
   */
  const differing = (a: Buffer, b: Buffer, within?: { box: { x: number; y: number; width: number; height: number }; page: number }): { n: number; of: number } => {
    const [A, B] = [readPng(a), readPng(b)];
    const k = within ? A.width / within.page : 1;
    const [x0, y0, x1, y1] = within
      ? [Math.round(within.box.x * k), Math.round(within.box.y * k), Math.min(A.width, Math.round((within.box.x + within.box.width) * k)), Math.min(A.height, Math.round((within.box.y + within.box.height) * k))]
      : [0, 0, A.width, A.height];
    let n = 0;
    for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) {
      const [p, q] = [A.at(x, y), B.at(x, y)];
      if (Math.max(Math.abs(p[0] - q[0]), Math.abs(p[1] - q[1]), Math.abs(p[2] - q[2])) > 40) n++;
    }
    return { n, of: (x1 - x0) * (y1 - y0) };
  };

  it('surface paint: the layers list, Source against Game, Commit now, and an image as a layer', async () => {
    // Surface C Task 18B. Start Layers on a picture, a paint layer, a picture dropped on the panel as a layer, the
    // opacity of one dragged and let go, the view switched between Source and Game, Commit now, and undo. The panel and the
    // header are looked at in a 1280 px window with the right column at its narrowest, and at 1920 px: nothing is cut off,
    // wrapped or left over its box. Photos go to DRYDOCK_SHOTS.
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-layers-'));
    const { file, texture } = layeredDesign(root);
    const shots = process.env.DRYDOCK_SHOTS;
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
      const shot = async (name: string, what: { screenshot(o: { path: string }): Promise<unknown> } = win): Promise<void> => {
        await win.waitForTimeout(500);
        if (shots) await what.screenshot({ path: join(shots, `task-18b-${name}.png`) });
      };
      // Every task the page runs longer than 50 ms is counted: the page is never held for long.
      await win.evaluate(() => {
        const w = window as unknown as { __long: number[] };
        w.__long = [];
        new PerformanceObserver((l) => l.getEntries().forEach((e) => w.__long.push(Math.round(e.duration)))).observe({ entryTypes: ['longtask'] });
      });
      const rows = win.locator('#layers .ly-row');
      // The tasks longer than 50 ms since the last look, said with what was being done.
      const longs: string[] = [];
      const phase = async (what: string): Promise<void> => {
        const l = (await win.evaluate(() => (window as unknown as { __long: number[] }).__long.splice(0))) as number[];
        if (l.length) longs.push(`${what}: ${l.join(', ')} ms`);
        longs.push('');
      };
      const view = async (): Promise<Buffer> => {
        await win.waitForTimeout(400);
        return win.locator('#view canvas').screenshot();
      };
      // Nothing in the layers list or the header is cut off, wraps off its box or runs past its column.
      const fits = async (what: string): Promise<void> => {
        const bad = await win.evaluate(() => {
          const out: string[] = [];
          const col = document.querySelector('#surface-right')!.getBoundingClientRect();
          for (const e of document.querySelectorAll<HTMLElement>('#layers *, #surface-header *')) {
            if (e.closest('[hidden]') || e.getClientRects().length === 0) continue;
            const r = e.getBoundingClientRect();
            const inLayers = e.closest('#layers') !== null;
            if (inLayers && (r.right > col.right + 0.5 || r.left < col.left - 0.5)) out.push(`${e.className || e.tagName} runs past the column (${Math.round(r.left)} to ${Math.round(r.right)}, column ${Math.round(col.left)} to ${Math.round(col.right)})`);
            if (e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).overflow !== 'visible' && !e.matches('.ly-name, .tex-row .name')) out.push(`${e.className || e.tagName} is cut off (${e.scrollWidth} in ${e.clientWidth})`);
            if (e.matches('button, .ly-figure, .ly-about, .ly-size, #layers .ly-row:not(:has(.ly-warn:not([hidden])))') && r.height > 40) out.push(`${e.className || e.tagName} wraps (${Math.round(r.height)} px tall)`);
          }
          const hd = document.querySelector('#surface-header')!;
          if (hd.scrollWidth > hd.clientWidth + 1) out.push(`the header runs past its box (${hd.scrollWidth} in ${hd.clientWidth})`);
          return out;
        });
        expect(bad, `${what}: nothing cut off or wrapped`).toEqual([]);
      };
      await widthOf(app, win, 1280);
      await win.locator('#tabs button[data-id="surface"]').click();
      await surfaceHalf(win, 'detailing');
      // The panel's smallest width, as the splitter allows.
      await win.evaluate(() => document.documentElement.style.setProperty('--right-width', '220px'));
      // Sixteen textures, and Layers is in view under them: the textures scroll by themselves, and a pick scrolls nothing.
      const row = win.locator(`#palette .tex-row[data-texture="${texture}"]`);
      await row.scrollIntoViewIfNeeded({ timeout: 30_000 });
      const places = (): Promise<number[]> => win.evaluate(() => ['#surface-right', '#palette .tex-list'].map((q) => document.querySelector(q)!.scrollTop));
      const inView = async (what: string): Promise<void> => {
        const at = await win.evaluate(() => {
          const col = document.querySelector('#surface-right')!.getBoundingClientRect();
          const shown = [...document.querySelectorAll('#layers .ly-row, #layers .ly-start, #layers .ly-set')].filter((e) => e.getClientRects().length > 0).map((e) => e.getBoundingClientRect());
          return { n: shown.length, top: Math.min(...shown.map((r) => r.top)) - col.top, bottom: col.bottom - Math.max(...shown.map((r) => r.bottom)) };
        });
        expect(at.n, what).toBeGreaterThan(0);
        expect(Math.min(at.top, at.bottom), `${what}: the layers are in view without scrolling the column`).toBeGreaterThanOrEqual(0);
      };
      const before = await places();
      expect(before[0], 'the column is at its top').toBe(0);
      await win.waitForTimeout(500);
      await phase('opening the tab');
      await row.click();
      expect(await places(), 'a pick scrolls nothing').toEqual(before);
      // ---- a picture with no layers: Start Layers, and no Source or Game yet.
      const start = win.locator('#layers [data-action="start"]');
      await expect.poll(() => start.isVisible(), { timeout: 30_000 }).toBe(true);
      expect(await win.locator('#surface-header [data-view]').first().isHidden()).toBe(true);
      await shot('1-start-layers-1280-narrowest');
      await fits('before layers, 1280 px');
      await inView('Start Layers');
      await phase('picking the row');
      await start.click();
      await expect.poll(() => rows.count(), { timeout: 30_000 }).toBe(2);
      expect(await rows.evaluateAll((r) => r.map((e) => e.querySelector('.ly-name')!.textContent))).toEqual(['Paint', 'Hull plates']);
      // Source and Game and Commit now are in the header now, and nothing is due: Commit now is gray, saying why.
      const commit = win.locator('#surface-header [data-action="commit"]');
      await expect.poll(() => win.locator('#surface-header [data-view="game"]').isVisible(), { timeout: 30_000 }).toBe(true);
      await expect.poll(() => commit.isDisabled(), { timeout: 30_000 }).toBe(true);
      expect(await commit.getAttribute('title')).toBe(TEXT.surface.layers.header.nothingTip);
      const plain = await view();
      await phase('Start Layers');
      // ---- a paint layer, and a picture dropped on the panel.
      await win.locator('#layers [data-action="add"]').click();
      await expect.poll(() => rows.count(), { timeout: 30_000 }).toBe(3);
      const rust = ((): string => {
        const w = 512, h = 512, px = new Uint8Array(w * h * 4);
        for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
          const on = Math.abs(x - y) < 90 && (x + y) % 40 < 28;
          px.set(on ? [190, 70, 30, 255 - Math.min(180, Math.abs(x - y) * 2)] : [0, 0, 0, 0], (y * w + x) * 4);
        }
        return Buffer.from(encodePngRgba(w, h, px)).toString('base64');
      })();
      await win.evaluate(async (b64) => {
        const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
        const dt = new DataTransfer();
        dt.items.add(new File([bytes], 'Rust streaks.png', { type: 'image/png' }));
        const target = document.querySelector('#layers')!;
        for (const type of ['dragover', 'drop']) target.dispatchEvent(new DragEvent(type, { dataTransfer: dt, bubbles: true, cancelable: true }));
      }, rust);
      await expect.poll(() => rows.count(), { timeout: 30_000 }).toBe(4);
      await phase('Add Layer and the dropped picture');
      expect(await rows.evaluateAll((r) => r.map((e) => e.querySelector('.ly-name')!.textContent))).toEqual(['Paint 2', 'Rust streaks', 'Paint', 'Hull plates']);
      // The sheet is behind its layers now, so the view follows them (Source) and Commit now is ready.
      await expect.poll(() => win.locator('#surface-header [data-view="source"]').getAttribute('aria-pressed'), { timeout: 30_000 }).toBe('true');
      await expect.poll(() => commit.isEnabled(), { timeout: 30_000 }).toBe(true);
      const source = await view();
      await phase('the view following the layers (Source)');
      // ---- opacity: dragged (the view follows, no step), let go (one step), Esc drops one.
      // The thumb dragged with the real mouse from the right end to the middle: the picture follows, and one step is made at release.
      await rows.nth(1).click();
      const slider = win.locator('#layers .ly-opacity');
      const figure = win.locator('#layers .ly-figure');
      await inView('four layers');
      const sb = (await slider.boundingBox())!;
      await win.mouse.move(sb.x + sb.width - 2, sb.y + sb.height / 2);
      await win.mouse.down();
      await win.mouse.move(sb.x + sb.width * 0.55, sb.y + sb.height / 2, { steps: 6 });
      const mid = await figure.inputValue();
      expect(Number.parseInt(mid, 10), `the figure follows the thumb while it is down (${mid})`).toBeLessThan(80);
      await win.mouse.up();
      await expect.poll(async () => Number.parseInt(await rows.nth(1).locator('.ly-about').innerText(), 10), { timeout: 30_000 }).toBeLessThan(80);
      // The figure typed: one step, and Ctrl+Z from the slider, moved by the arrow keys, undoes the design.
      await figure.fill('62');
      await figure.press('Enter');
      await expect.poll(() => rows.nth(1).locator('.ly-about').innerText(), { timeout: 30_000 }).toBe('62%');
      await slider.focus();
      await slider.press('ArrowLeft');
      await expect.poll(() => rows.nth(1).locator('.ly-about').innerText(), { timeout: 30_000 }).toBe('61%');
      await slider.press('Control+z');
      await expect.poll(() => figure.inputValue(), { timeout: 30_000 }).toBe('62%');
      expect(await slider.inputValue()).toBe('62');
      const faded = await view();
      await phase('opacity slider');
      expect(differing(source, faded).n, 'the picture follows the slider').toBeGreaterThan(200);
      await win.locator('#layers .ly-blend').selectOption('multiply');
      await expect.poll(() => rows.nth(1).locator('.ly-about').innerText(), { timeout: 30_000 }).toBe(TEXT.surface.layers.panel.about(62, 'multiply'));
      // ---- Source against Game: Game is the sheet as it was committed, Source the layers.
      await win.locator('#surface-header [data-view="game"]').click();
      const game = await view();
      await shot('3-game-before-commit', win.locator('#view'));
      await win.locator('#surface-header [data-view="source"]').click();
      const again = await view();
      await shot('4-source-before-commit', win.locator('#view'));
      const [gs, sg] = [differing(game, plain), differing(game, again)];
      console.log(`surface paint: view pixels that differ: Game against the picture before layers ${gs.n}, Game against Source ${sg.n} of ${sg.of}`);
      expect(gs.n, 'Game is still the picture as it was').toBeLessThan(sg.of * 0.002);
      expect(sg.n, 'Source shows the layers the sheet does not have yet').toBeGreaterThan(500);
      await phase('Game and Source');
      await rows.nth(0).hover();
      await shot('2-layers-1280-narrowest');
      await fits('four layers, 1280 px at its narrowest');
      // ---- Commit now: one step, gray after, and Game shows the layers.
      await commit.click();
      await expect.poll(() => commit.isDisabled(), { timeout: 60_000 }).toBe(true);
      await win.locator('#surface-header [data-view="game"]').click();
      const committed = await view();
      await phase('Commit now');
      const [cs, cg] = [differing(committed, again), differing(committed, game)];
      console.log(`surface paint: after Commit now, Game against Source ${cs.n}, against Game before ${cg.n} of ${cs.of}`);
      expect(cs.n, 'Game now shows the layers, as the game reduces them').toBeLessThan(cs.of * 0.01);
      expect(cg.n, 'and not the old sheet').toBeGreaterThan(500);
      await shot('5-game-after-commit', win.locator('#view'));
      // One undo takes the commit back: the sheet is behind its layers again.
      await win.locator('#view canvas').hover();
      await win.keyboard.press('Control+z');
      await expect.poll(() => commit.isEnabled(), { timeout: 30_000 }).toBe(true);
      expect(await rows.count()).toBe(4);
      await win.keyboard.press('Control+Shift+z');
      await expect.poll(() => commit.isDisabled(), { timeout: 30_000 }).toBe(true);
      // ---- the panel at 1280 px with the column at its start width, and at 1920 px.
      await win.evaluate(() => document.documentElement.style.setProperty('--right-width', '280px'));
      await rows.nth(2).click();
      // The list by keys: up twice, and the picked layer's controls follow.
      await win.keyboard.press('ArrowUp');
      await expect.poll(() => figure.inputValue(), { timeout: 10_000 }).toBe('62%');
      // A name being typed stays while layers come from elsewhere (undo and redo of the commit leave the list as it is).
      await rows.nth(1).locator('.ly-name').dblclick();
      await win.locator('#layers input.rename').fill('Rust');
      await shot('6b-renaming-1280');
      await win.keyboard.press('Enter');
      await expect.poll(() => rows.nth(1).locator('.ly-name').innerText(), { timeout: 10_000 }).toBe('Rust');
      await shot('6-layers-1280');
      await fits('four layers, 1280 px');
      // ---- the texture row's menu and the UV editor's Layout menu: Start Layers and the layout image, by menu as well as by button.
      await win.locator(`#palette .tex-row[data-texture="${texture}"]`).click({ button: 'right' });
      const items = (): Promise<string[]> => win.locator('.floating-menu button').allInnerTexts();
      await expect.poll(items, { timeout: 10_000 }).toEqual(expect.arrayContaining([TEXT.surface.layers.rowMenu.start, TEXT.surface.layers.rowMenu.layout, TEXT.surface.layers.rowMenu.layoutPicture]));
      expect(await win.locator('.floating-menu button[data-id="startLayers"]').isDisabled(), 'Start Layers is gray on a texture that has layers').toBe(true);
      await shot('8-texture-row-menu');
      await win.keyboard.press('Escape');
      await win.locator('#surface-header [data-action="uvs"]').click();
      await expect.poll(() => win.evaluate(() => window.drydockTest!.uvEditor() !== null), { timeout: 10_000 }).toBe(true);
      await win.locator('#uv-editor [data-action="layout"]').click();
      await expect.poll(items, { timeout: 10_000 }).toEqual([TEXT.surface.layers.rowMenu.layout, TEXT.surface.layers.rowMenu.layoutPicture]);
      await shot('9-uv-layout-menu');
      await win.keyboard.press('Escape');
      await fits('four layers with the UV editor open, 1280 px');
      // ---- the UV editor beside the 3D view shows what the view shows: in Source the layers, followed as they change, and
      // in Game the committed sheet (final review B, I2). The photo shows the two panes side by side in Source.
      const editor = async (): Promise<Buffer> => {
        await win.waitForTimeout(400);
        return win.locator('#uv-editor canvas').screenshot();
      };
      await win.locator('#surface-header [data-view="game"]').click();
      const edGame = await editor();
      await rows.nth(1).locator('.ly-eye:not(.ly-edit)').click();
      await win.locator('#surface-header [data-view="source"]').click();
      const edSource = await editor();
      await shot('10-uv-editor-beside-the-view-in-source');
      const ge = differing(edGame, edSource);
      expect(ge.n, 'the UV editor shows the layers in Source, where the sheet has the hidden layer still').toBeGreaterThan(200);
      await rows.nth(1).locator('.ly-eye:not(.ly-edit)').click();
      const edBack = await editor();
      expect(differing(edSource, edBack).n, 'and follows them as they change').toBeGreaterThan(200);
      await win.locator('#surface-header [data-view="game"]').click();
      const g2 = differing(edGame, await editor());
      expect(g2.n, 'Game shows the committed sheet again').toBeLessThan(g2.of * 0.002);
      await phase('the UV editor following Source');
      await win.locator('#surface-header [data-action="uvs"]').click();
      await widthOf(app, win, 1920);
      await shot('7-layers-1920');
      await fits('four layers, 1920 px');
      await phase('the rest');
      console.log(`surface paint: tasks the page ran longer than 50 ms, by what was being done:\n${longs.filter(Boolean).join('\n') || 'none'}`);
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  }, 600_000);

  it('surface paint: the picture follows the opacity slider at 512, 1024 and 2048 px, and a gradient never holds the page', async () => {
    // Surface C Task 18B, fix round 1. A hand drags the opacity of a fill over the whole sheet with the real mouse, a move
    // every frame or so; each picture sent to the card while the button is down is counted at the GL call. On the 2048 px
    // sheet the layer dragged is a gradient, which the worker lays out. No task of the page runs 50 ms while it goes on.
    const shots = process.env.DRYDOCK_SHOTS;
    for (const size of [512, 1024, 2048]) {
      const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-drag-'));
      const { file, texture } = layeredDesign(root, size);
      let d = api.loadDesign(new Uint8Array(readFileSync(file)));
      let c = api.readCompanion(readFileSync(api.companionPathOf(file), 'utf8')).companion;
      const fill = size === 2048
        ? { kind: 'linear' as const, from: [0, 0, 0] as [number, number, number], to: [14, 0, 0] as [number, number, number], colors: [{ rgba: [255, 40, 0, 255] }, { rgba: [0, 60, 255, 255] }] }
        : { rgba: [30, 160, 90, 255] };
      ({ d, c } = withCompanion(d, c, [api.startStack(texture)]));
      ({ d, c } = withCompanion(d, c, [api.addLayer(texture, { like: 'layer-1', name: 'Copy' })]));
      ({ d, c } = withCompanion(d, c, [api.addLayer(texture, { like: 'layer-1', name: 'Copy 2' })]));
      ({ d, c } = withCompanion(d, c, [api.addLayer(texture, { like: 'layer-1', name: 'Copy 3' })]));
      ({ d, c } = withCompanion(d, c, [api.addLayer(texture, { kind: 'fill', name: 'Wash', fill } as never)]));
      mkdirSync(join(root, 'textures'), { recursive: true });
      const stack = Object.values(c.surface!.stacks!)[0]!;
      for (const l of stack.layers) if (l.file) writeFileSync(join(root, l.file), api.layerPng(c.surface!.pixels![l.file]!));
      writeFileSync(file, api.saveDesign(d));
      writeFileSync(api.companionPathOf(file), api.writeCompanion(c));
      try {
        app = await launch({
          args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
          cwd: appDir,
          env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
        });
        const win = await designPage(app);
        await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
        await widthOf(app, win, 1280);
        await win.evaluate(() => {
          const w = window as unknown as { __long: number[]; __sent: [number, number][] };
          w.__long = [];
          w.__sent = [];
          new PerformanceObserver((l) => l.getEntries().forEach((e) => w.__long.push(Math.round(e.duration)))).observe({ entryTypes: ['longtask'] });
          const gl = WebGL2RenderingContext.prototype as unknown as Record<string, (...a: unknown[]) => void>;
          for (const name of ['texImage2D', 'texSubImage2D']) {
            const was = gl[name]!;
            gl[name] = function (this: unknown, ...a: unknown[]) {
              const px = a.find((x) => x instanceof Uint8Array) as Uint8Array | undefined;
              if (px && px.length >= 256 * 256 * 4) w.__sent.push([performance.now(), px.length / 4]);
              return was.apply(this, a);
            };
          }
        });
        const long = (): Promise<number[]> => win.evaluate(() => (window as unknown as { __long: number[] }).__long.splice(0));
        await win.locator('#tabs button[data-id="surface"]').click();
        await surfaceHalf(win, 'detailing');
        const row = win.locator(`#palette .tex-row[data-texture="${texture}"]`);
        await row.scrollIntoViewIfNeeded({ timeout: 30_000 });
        await row.click();
        await expect.poll(() => win.locator('#layers .ly-row').count(), { timeout: 30_000 }).toBe(6);
        // The sheet is behind (it was never committed), so Source shows by itself, the gradient's answer in.
        await expect.poll(() => win.locator('#surface-header [data-view="source"]').getAttribute('aria-pressed'), { timeout: 60_000 }).toBe('true');
        await expect.poll(() => win.evaluate(() => (window as unknown as { __sent: unknown[] }).__sent.length), { timeout: 60_000 }).toBeGreaterThan(0);
        await win.waitForTimeout(1500);
        const opening = await long();
        // The Sheet group stands over Layers now, so the slider can lie under the column's edge.
        await win.locator('#layers .ly-opacity').scrollIntoViewIfNeeded();
        const box = (await win.locator('#layers .ly-opacity').boundingBox())!;
        const y = box.y + box.height / 2;
        await win.mouse.move(box.x + box.width - 3, y);
        await win.mouse.down();
        const from = await win.evaluate(() => ((window as unknown as { __sent: unknown[] }).__sent.length = 0, performance.now()));
        for (let k = 0; k < 120; k++) {
          await win.mouse.move(box.x + box.width - 3 - ((k % 60) / 60) * (box.width - 10), y);
          await win.waitForTimeout(8);
        }
        const to = await win.evaluate(() => performance.now());
        const during = (await win.evaluate(() => (window as unknown as { __sent: [number, number][] }).__sent.slice())).filter((x) => x[0] < to);
        if (shots && size === 2048) await win.screenshot({ path: join(shots, 'task-18b-10-dragging-2048.png') });
        await win.mouse.up();
        await win.waitForTimeout(2500);
        const last = (await win.evaluate(() => (window as unknown as { __sent: [number, number][] }).__sent.slice())).at(-1)!;
        const drag = await long();
        console.log(`surface paint drag at ${size} px: ${during.length} pictures in ${Math.round(to - from)} ms of dragging, ${during.length ? Math.sqrt(during[0]![1]) : 0} px a side; the whole sheet ${Math.round(last[0] - to)} ms after the release, ${Math.sqrt(last[1])} px a side; tasks over 50 ms: opening ${opening.join(', ') || 'none'}; dragging ${drag.join(', ') || 'none'}`);
        expect(during.length, `pictures shown while dragging at ${size} px`).toBeGreaterThan(8);
        // Pictures keep following the hand: at least 20 a second, at every size, with six layers.
        expect(during.length / ((to - from) / 1000), `pictures a second while dragging at ${size} px`).toBeGreaterThanOrEqual(20);
        expect(last[1], 'the sheet at its own size after the release').toBe(size * size);
        if (shots && size === 2048) await win.screenshot({ path: join(shots, 'task-18b-11-released-2048.png') });
        // Commit now settles a gradient too: gray after one press, and the view goes back to Game by itself.
        const commit = win.locator('#surface-header [data-action="commit"]');
        await commit.click();
        await expect.poll(() => commit.getAttribute('title'), { timeout: 60_000 }).toBe(TEXT.surface.layers.header.nothingTip);
        await expect.poll(() => win.locator('#surface-header [data-view="game"]').getAttribute('aria-pressed'), { timeout: 30_000 }).toBe('true');
        const bar = await win.evaluate(() => {
          const sp = document.querySelector<HTMLElement>('#status-message')!.lastElementChild as HTMLElement;
          return `${sp.scrollWidth} px of text in ${sp.clientWidth} px, text-overflow ${getComputedStyle(sp).textOverflow}`;
        });
        console.log(`surface paint at ${size} px: the status message, ${bar}`);
        if (shots && size === 512) await win.locator('#status').screenshot({ path: join(shots, 'task-18b-fix2-6-status-long-1280.png') });
        console.log(`surface paint at ${size} px: tasks over 50 ms around Commit now: ${(await long()).join(', ') || 'none'}; it said: ${await win.locator('#status-message').innerText()}`);
      } finally {
        await cleanUp(killApp, () => rmSync(root, RM));
      }
    }
  }, 600_000);

  it('surface paint: a typed opacity stays with its layer, Delete follows the keys, and the narrow column reads whole', async () => {
    // Surface C Task 18B, fix round 2. Real focus: a figure typed in the opacity box, then the eye of another layer, then the
    // view. After an eye the Layers list has the keys, so Delete deletes the layer shown as picked; in the view it deletes no
    // layer. The picked row gives its room to the name; the cost cells and the status message are whole or end in an ellipsis,
    // at 220, 280 and 1920 px of column. Photos go to DRYDOCK_SHOTS.
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-keys-'));
    const { file, texture } = layeredDesign(root);
    const shots = process.env.DRYDOCK_SHOTS;
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
      const shot = async (name: string): Promise<void> => {
        await win.waitForTimeout(400);
        if (shots) await win.screenshot({ path: join(shots, `task-18b-fix2-${name}.png`) });
      };
      await widthOf(app, win, 1280);
      await win.locator('#tabs button[data-id="surface"]').click();
      await surfaceHalf(win, 'detailing');
      await win.evaluate(() => document.documentElement.style.setProperty('--right-width', '220px'));
      const row = win.locator(`#palette .tex-row[data-texture="${texture}"]`);
      await row.scrollIntoViewIfNeeded({ timeout: 30_000 });
      await row.click();
      const rows = win.locator('#layers .ly-row');
      await win.locator('#layers [data-action="start"]').click();
      await expect.poll(() => rows.count(), { timeout: 30_000 }).toBe(2);
      await win.locator('#layers [data-action="add"]').click();
      await expect.poll(() => rows.count(), { timeout: 30_000 }).toBe(3);
      const names = (): Promise<string[]> => rows.evaluateAll((r) => r.map((e) => e.querySelector('.ly-name')!.textContent ?? ''));
      const about = (i: number): Promise<string> => rows.nth(i).locator('.ly-about').innerText();
      const holder = (): Promise<string> => win.evaluate(() => (document.activeElement as HTMLElement | null)?.className ?? '');
      const figure = win.locator('#layers .ly-figure');
      expect(await names()).toEqual(['Paint 2', 'Paint', 'Hull plates']);
      // ---- the figure typed for Paint, then the eye of Paint 2, then the view.
      await rows.nth(1).click();
      await figure.click();
      expect(await holder(), 'the figure box has the keys').toContain('ly-figure');
      await figure.fill('40');
      await rows.nth(0).locator('.ly-eye:not(.ly-edit)').click();
      expect(await holder(), 'the eye gives the list the keys').toContain('ly-list');
      await expect.poll(() => about(1), { timeout: 30_000 }).toBe('40%');
      await expect.poll(() => rows.nth(0).evaluate((e) => e.classList.contains('hidden')), { timeout: 30_000 }).toBe(true);
      // The layer whose eye it was keeps its opacity: the row is picked, so the figure box says it.
      await expect.poll(() => figure.inputValue(), { timeout: 10_000 }).toBe('100%');
      expect(await win.locator('#layers .ly-opacity').inputValue()).toBe('100');
      // Picked, its row gives the room to the name: no figures in it. The one not picked says its own.
      expect(await rows.nth(0).locator('.ly-about').isHidden()).toBe(true);
      expect(await rows.nth(1).locator('.ly-about').isVisible()).toBe(true);
      await shot('1-typed-then-eye-220');
      // ---- a click in the view takes the keys from the list: Delete there deletes no layer.
      const canvas = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.click(canvas.x + canvas.width / 2, canvas.y + canvas.height * 0.8);
      expect(await holder(), 'a click in the view takes the keys from the list').not.toContain('ly-list');
      await win.keyboard.press('Delete');
      await win.waitForTimeout(600);
      expect(await rows.count(), 'Delete in the view deletes no layer').toBe(3);
      // ---- Delete with the list: the layer shown as picked goes.
      await rows.nth(0).locator('.ly-eye:not(.ly-edit)').click();
      await rows.nth(0).locator('.ly-eye:not(.ly-edit)').click();
      expect(await holder()).toContain('ly-list');
      await win.keyboard.press('Delete');
      await expect.poll(() => names(), { timeout: 30_000 }).toEqual(['Paint', 'Hull plates']);
      // ---- a long name in the picked row keeps its room; the figures stand above.
      await rows.nth(0).locator('.ly-name').dblclick();
      await win.locator('#layers input.rename').fill('Rust streaks along the keel');
      await win.keyboard.press('Enter');
      await expect.poll(() => rows.nth(0).locator('.ly-name').innerText(), { timeout: 10_000 }).toBe('Rust streaks along the keel');
      await figure.click();
      await figure.fill('62');
      await figure.press('Enter');
      await win.locator('#layers .ly-blend').selectOption('multiply');
      await expect.poll(async () => (await win.locator('#layers .ly-opacity').inputValue()), { timeout: 10_000 }).toBe('62');
      await expect.poll(() => rows.nth(0).locator('.ly-blend, .ly-about').first().evaluate(() => document.querySelector<HTMLSelectElement>('#layers .ly-blend')!.value), { timeout: 30_000 }).toBe('multiply');
      expect(await rows.nth(0).locator('.ly-about').isHidden(), 'the picked row repeats no figures').toBe(true);
      expect(await rows.nth(1).locator('.ly-about').isHidden()).toBe(true);
      const whole = await rows.nth(0).locator('.ly-name').evaluate((e) => [e.scrollWidth, e.clientWidth]);
      console.log(`surface paint keys: the picked row's name, ${whole[0]} px of text in ${whole[1]} px at 220 px`);
      await shot('2-picked-row-name-220');
      // ---- the cost cells of the textures list, whole, at the three column widths.
      for (const [name, width, setWindow] of [['220', 220, 1280], ['280', 280, 1280], ['1920', 280, 1920]] as const) {
        await widthOf(app, win, setWindow);
        await win.evaluate((w) => document.documentElement.style.setProperty('--right-width', `${w}px`), width);
        await win.waitForTimeout(400);
        const cells = await win.evaluate(() => [...document.querySelectorAll<HTMLElement>('#palette .tex-row .cost')].map((e) => [e.textContent ?? '', e.scrollWidth, e.clientWidth] as const));
        const free = cells.filter((c) => c[0] === 'free');
        console.log(`surface paint keys: ${cells.length} cost cells at ${name} (${width} px column), ${free.length} of them "free"; cut: ${cells.filter((c) => c[1] > c[2]).map((c) => c.join('/')).join(', ') || 'none'}`);
        expect(free.length, 'a library texture says free').toBeGreaterThan(0);
        expect(free.filter((c) => c[1] > c[2] + 1), `"free" whole at ${name}`).toEqual([]);
        await shot(`3-palette-${name}`);
      }
      // ---- Commit now says what it did, and a message wider than the bar ends in an ellipsis.
      await widthOf(app, win, 1280);
      await win.evaluate(() => document.documentElement.style.setProperty('--right-width', '220px'));
      const commit = win.locator('#surface-header [data-action="commit"]');
      await expect.poll(() => commit.isEnabled(), { timeout: 30_000 }).toBe(true);
      await commit.click();
      await expect.poll(() => commit.isDisabled(), { timeout: 60_000 }).toBe(true);
      await expect.poll(() => win.locator('#status-message').getAttribute('title'), { timeout: 30_000 }).toMatch(/shows its layers now/);
      const said = await win.evaluate(() => {
        const m = document.querySelector<HTMLElement>('#status-message')!;
        const s = m.lastElementChild as HTMLElement;
        const [a, b] = [s.getBoundingClientRect(), m.getBoundingClientRect()];
        return { text: s.textContent ?? '', title: m.title, scroll: s.scrollWidth, client: s.clientWidth, overflow: getComputedStyle(s).textOverflow, inside: a.right <= b.right + 1 };
      });
      console.log(`surface paint keys: Commit now said "${said.text}" (${said.scroll} px of text in ${said.client} px, text-overflow ${said.overflow})`);
      expect(said.inside, 'the message stays in its place').toBe(true);
      expect(said.text).toMatch(/shows its layers now/);
      if (said.scroll > said.client) expect(said.overflow, 'a cut message ends in an ellipsis').toBe('ellipsis');
      await shot('4-status-1280');
      await widthOf(app, win, 1920);
      await shot('5-status-1920');
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  }, 300_000);

  it('surface paint: Start Layers on a game texture of a new design, and the hull material says why not', async () => {
    // Surface C Task 18B, fix round 1. A design saved with no companion: no texture list but the one its palette gives.
    const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-new-layers-'));
    const shots = process.env.DRYDOCK_SHOTS;
    const file = join(root, 'New.SoH');
    const made = api.applyEdits(api.newDesign('spacecraft', 'New'), [api.addPartOfType('Hull', { faces: api.box([-6, -10, 0], [6, 10, 5]) })]).design;
    writeFileSync(file, api.saveDesign(made));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
      await widthOf(app, win, 1280);
      await win.locator('#tabs button[data-id="surface"]').click();
      await surfaceHalf(win, 'detailing');
      const row = (id: string) => win.locator(`#palette .tex-row[data-texture="${id}"]`);
      const start = win.locator('#layers [data-action="start"]');
      await row('tex-2').click({ timeout: 30_000 });
      expect(await start.isDisabled()).toBe(true);
      expect(await win.locator('#layers .ly-empty').innerText()).toMatch(/^Slot 1 shows the hull material/);
      if (shots) await win.screenshot({ path: join(shots, 'task-18b-12-hull-material.png') });
      await row('tex-4').click();
      await win.waitForTimeout(400);
      if (shots) await win.screenshot({ path: join(shots, 'task-18b-13-game-texture.png') });
      // By the menu of a row that isn't picked: it is picked, and its layers start.
      await row('tex-3').click({ button: 'right' });
      await win.locator('.floating-menu button[data-id="startLayers"]').click();
      await expect.poll(() => win.locator('#layers .ly-row').count(), { timeout: 30_000 }).toBe(2);
      expect(await win.locator('#layers .ly-title').innerText()).toBe(api.surfaceOf(made, api.EMPTY_COMPANION).textures[2]!.name);
      expect(await row('tex-3').evaluate((e) => e.classList.contains('on'))).toBe(true);
      await win.waitForTimeout(400);
      if (shots) await win.screenshot({ path: join(shots, 'task-18b-14-game-texture-layers.png') });
    } finally {
      await cleanUp(killApp, () => rmSync(root, RM));
    }
  }, 300_000);

  it("surface uv: the island under the pointer is outlined in the 3D view in X-Ray, in wireframe and at a device pixel ratio of 1.5", async () => {
    // Surface C Task 18B, from Task 8: the UV editor's hover shows the island's outline on the ship. With the pointer in
    // the editor against out of it, the 3D view's pixels differ where the outline lies, as drawn solid, in X-Ray
    // (Alt+Z), in wireframe (Shift+Z), and in a window at a device pixel ratio of 1.5. Photos go to DRYDOCK_SHOTS.
    const shots = process.env.DRYDOCK_SHOTS;
    const hover = async (win: Page, name: string, ratio: number): Promise<void> => {
      await expect.poll(() => win.evaluate(() => window.devicePixelRatio)).toBe(ratio);
      await expect.poll(() => win.evaluate(() => window.drydockTest!.uvEditor()?.islands ?? 0), { timeout: 60_000 }).toBeGreaterThan(0);
      const box = (await win.locator('#uv-editor canvas').boundingBox())!;
      const spot = (await win.evaluate(() => window.drydockTest!.uvToPx([0.25, 0.5])))! as [number, number];
      const view = (await win.locator('#view canvas').boundingBox())!;
      const page = await win.evaluate(() => window.innerWidth);
      // A click on the island takes it, and then the pointer goes out of the editor and comes back to it: photos of the whole
      // window with the pointer out and in; the 3D view's pixels differ where the outline of the island lies.
      await win.mouse.move(box.x + spot[0], box.y + spot[1], { steps: 4 });
      await win.mouse.click(box.x + spot[0], box.y + spot[1]);
      await win.waitForTimeout(500);
      await win.mouse.move(box.x + box.width + 300, box.y + 40);
      await win.waitForTimeout(800);
      const out = await win.screenshot();
      await win.mouse.move(box.x + spot[0], box.y + spot[1], { steps: 4 });
      await win.waitForTimeout(800);
      const inside = await win.screenshot();
      if (shots) writeFileSync(join(shots, `task-18b-outline-${name}.png`), inside);
      const d = differing(inside, out, { box: view, page });
      console.log(`surface uv outline (${name}, ratio ${ratio}): ${d.n} of the 3D view's ${d.of} pixels differ with the pointer in the editor`);
      expect(d.n, `the outline of the island shows in the 3D view (${name})`).toBeGreaterThan(120);
      await win.mouse.move(box.x + box.width + 300, box.y + 40);
    };
    for (const ratio of [1, 1.5]) {
      const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-outline-'));
      const { file, texture } = layeredDesign(root, 256);
      try {
        app = await launch({
          args: ['.', file, ...(ratio === 1 ? [] : [`--force-device-scale-factor=${ratio}`]), ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
          cwd: appDir,
          env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
        });
        const win = await designPage(app);
        await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
        await win.locator('#tabs button[data-id="surface"]').click();
        await surfaceHalf(win, 'materials');
        await win.locator('#surface-header [data-action="uvs"]').click();
        await win.locator(`#palette .tex-row[data-texture="${texture}"]`).click({ timeout: 30_000 });
        await win.locator('#uv-editor [data-mode="islands"]').click();
        const canvas = (await win.locator('#view canvas').boundingBox())!;
        await win.mouse.move(canvas.x + canvas.width / 2, canvas.y + canvas.height / 2);
        await win.keyboard.press('Home');
        await win.keyboard.press('Numpad7');
        if (ratio === 1) {
          await hover(win, 'solid', ratio);
          await win.keyboard.press('Alt+z');
          await win.waitForTimeout(400);
          await hover(win, 'x-ray', ratio);
          await win.keyboard.press('Alt+z');
          await win.keyboard.press('Shift+z');
          await win.waitForTimeout(400);
          await hover(win, 'wireframe', ratio);
        } else await hover(win, 'solid-ratio-1.5', ratio);
      } finally {
        await cleanUp(killApp, () => rmSync(root, RM));
      }
    }
  }, 600_000);

  // The parts only the game reads are out of sight at first (View > Show Game Parts), and nothing draws an empty vehicle
  // spot: Select All takes them all the same, so a ship moved whole leaves nothing behind.
  for (const sample of ['Normandy']) {
    it(`Select All on ${sample} takes the parts out of sight too: said in the status bar, moved with the rest, and undone in one step`, async () => {
      const from = join(process.env.SOH_SAMPLES ?? join(appDir, '..', '..', 'resources'), `${sample}.SoH`);
      if (!existsSync(from)) return console.log(`select all: ${from} not found, skipped`);
      const root = mkdtempSync(join(tmpdir(), 'drydock-smoke-whole-'));
      const file = join(root, `${sample}.SoH`);
      copyFileSync(from, file);
      try {
        app = await launch({ args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])], cwd: appDir, env: { ...process.env, DRYDOCK_USER_DATA: root, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' } });
        const win = await designPage(app);
        await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
        await expect.poll(() => win.evaluate(() => window.drydockTest!.texturesPending()), { timeout: 60_000 }).toBe(0);
        await win.locator('#tabs button[data-id="model"]').click();
        const saved = async (other?: Buffer): Promise<Buffer> => {
          await expect.poll(async () => (await win.keyboard.press('Control+S'), other === undefined || !readFileSync(file).equals(other)), { timeout: 30_000 }).toBe(true);
          return readFileSync(file);
        };
        const opened = readFileSync(file);
        const canvas = (await win.locator('#view canvas').boundingBox())!;
        await win.mouse.move(canvas.x + canvas.width / 2, canvas.y + canvas.height / 2);
        const status = (): Promise<string> => win.locator('#status-selection').innerText();
        await win.keyboard.press('a');
        const d0 = api.loadDesign(opened);
        const total = d0.parts.length;
        await expect.poll(status, { timeout: 10_000 }).toContain(`${total} parts selected`);
        const unseen = Number(/, (\d+) of them out of sight/.exec(await status())?.[1]);
        console.log(`select all ${sample}: ${await status()}`);
        expect(unseen).toBeGreaterThan(100);
        if (process.env.DRYDOCK_SHOTS) await win.screenshot({ path: join(process.env.DRYDOCK_SHOTS, `select-all-${sample}.png`) });
        for (const k of ['g', 'z', '2', 'Enter']) await win.keyboard.press(k);
        await expect.poll(() => undoLabelOf(app!), { timeout: 30_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
        const moved = await saved(opened);
        const d1 = api.loadDesign(moved);
        const up = 2 * FEET_PER_METER;
        const off = (d: api.Design, dz: number): string[] =>
          d0.parts.filter((p) => {
            const [a, b] = [ownBox(d0, p.id), ownBox(d, p.id)];
            return !a || !b || [0, 1, 2].some((k) => Math.abs(b.min[k]! - a.min[k]! - (k === 2 ? dz : 0)) > 1e-3 || Math.abs(b.max[k]! - a.max[k]! - (k === 2 ? dz : 0)) > 1e-3);
          }).map((p) => `${api.partTypeName(p.type)} #${p.id}`);
        expect(off(d1, up), 'parts left behind').toEqual([]);
        expect(await win.locator('#status-message').innerText(), 'nothing stayed, so nothing is said').not.toContain('out of sight');
        expect(await status(), 'still the whole ship').toContain(`${total} parts selected, ${unseen} of them out of sight`);
        await win.keyboard.press('Control+Z');
        await expect.poll(() => undoLabelOf(app!), { timeout: 30_000 }).not.toBe(TEXT.menu.undoThis(TEXT.transform.move));
        expect(off(api.loadDesign(await saved(moved)), 0), 'parts not put back').toEqual([]);
      } finally {
        await cleanUp(killApp, () => rmSync(root, RM));
      }
    }, 300_000);
  }

  it('copy and paste: Ctrl+C a part, Ctrl+V puts it on the 3D cursor as one step, a new window pastes it with its texture, and a text field keeps its own Ctrl+C', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-clip-'));
    const file = join(dir, 'Clip.SoH');
    const other = join(dir, 'Other.SoH');
    // Part 1 a Hull box; part 2 a Mesh box with every face on palette slot 4, which holds a 4 x 2 picture.
    const onSlot4 = (api.box([12, -2, -2], [14, 2, 2]) as readonly api.Face[]).map((f) => ({ ...f, attr: Uint8Array.from([0x02, 4]) }) as api.Face);
    writeFileSync(file, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Clip'), [
      api.setPaletteSlot(4, { texLibId: 0, image: flatPng(4, 2), imageName: 'flat' }),
      api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
      api.addPartOfType('Mesh', { faces: onSlot4 }),
    ]).design));
    const boxCenter = (d: api.Design, id: number): number[] => {
      const ps = (api.getPart(d, id)?.faces ?? []).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos)));
      return [0, 1, 2].map((i) => (Math.min(...ps.map((q) => q[i]!)) + Math.max(...ps.map((q) => q[i]!))) / 2);
    };
    const cursorOf = async (page: Page): Promise<number[]> => ((await page.evaluate(() => document.getElementById('view')?.dataset.cursor)) ?? '').split(',').map(Number);
    /** The parts the app clipboard holds, as any window's Paste would read it. */
    const clipParts = (page: Page): Promise<number | null> => page.evaluate(() => window.drydock.clipPaste().then((c) => c?.parts ?? null));
    /** The app menu's Edit › Paste: 'on', 'grayed' or 'none'. */
    const pasteItem = (): Promise<string> =>
      app!.evaluate(({ Menu }, [edit, paste]) => {
        const item = Menu.getApplicationMenu()?.items.find((i) => i.label === edit)?.submenu?.items.find((i) => i.label === paste);
        return item ? (item.enabled ? 'on' : 'grayed') : 'none';
      }, [TEXT.menu.edit, TEXT.menu.paste] as const);
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      const outliner = win.locator('#outliner');
      await expect.poll(() => outliner.getAttribute('data-count'), { timeout: 30_000 }).toBe('2');
      expect(await clipParts(win)).toBeNull();
      expect(await pasteItem()).toBe('grayed');
      /** F3 with "paste" typed: Paste's entry, its grayed mark and its reason; then Esc. */
      const search = win.locator('#view .search-box');
      const pasteInF3 = async (): Promise<{ off: boolean; why: string | null }> => {
        await win.keyboard.press('F3');
        await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(1);
        await win.keyboard.type('paste');
        const entry = search.locator('.sb-list button[data-id="object.paste"]');
        await expect.poll(() => entry.count(), { timeout: 10_000 }).toBe(1);
        const off = /\boff\b/.test((await entry.getAttribute('class')) ?? '');
        const why = await entry.getAttribute('title');
        await win.keyboard.press('Escape');
        await expect.poll(() => search.count(), { timeout: 10_000 }).toBe(0);
        return { off, why };
      };
      const mid0 = await win.locator('#view canvas').boundingBox();
      await win.mouse.move(Math.round(mid0!.x + mid0!.width / 2), Math.round(mid0!.y + mid0!.height / 2));
      // With nothing copied, F3 grays Paste with the reason, as the menu does.
      expect(await pasteInF3()).toEqual({ off: true, why: TEXT.clip.empty });

      // Ctrl+C with part 2 selected: the clip holds it, Edit › Paste turns on, and no step is made.
      await outliner.locator('.ol-row[data-part="2"] .ol-name').click();
      await expect.poll(() => outliner.locator('.ol-row.selected').getAttribute('data-part'), { timeout: 10_000 }).toBe('2');
      await win.keyboard.press('Control+C');
      await expect.poll(() => clipParts(win), { timeout: 10_000 }).toBe(1);
      await expect.poll(pasteItem, { timeout: 10_000 }).toBe('on');
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      // F3 hears of the clip from main and lights Paste.
      await expect.poll(async () => (await pasteInF3()).off, { timeout: 10_000 }).toBe(false);

      // On another tab Edit › Paste stays on, as every command does.
      await win.locator('#tabs button[data-id="launch"]').click();
      await expect.poll(pasteItem, { timeout: 10_000 }).toBe('on');
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => outliner.getAttribute('data-count'), { timeout: 30_000 }).toBe('2');
      await expect.poll(pasteItem, { timeout: 10_000 }).toBe('on');

      // The cursor set with Shift+right-click on the hull, then Ctrl+V: one step, the copy's box center on the cursor, selected.
      const box = (await win.locator('#view canvas').boundingBox())!;
      const mid: [number, number] = [Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2)];
      await win.keyboard.press('Home');
      await win.mouse.move(...mid);
      await win.keyboard.down('Shift');
      await win.mouse.down({ button: 'right' });
      await win.mouse.up({ button: 'right' });
      await win.keyboard.up('Shift');
      await expect.poll(async () => (await cursorOf(win)).join(','), { timeout: 10_000 }).not.toBe('0,0,0');
      const cursor = await cursorOf(win);
      await win.keyboard.press('Control+V');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.clip.step(1)));
      await expect.poll(() => outliner.getAttribute('data-count'), { timeout: 10_000 }).toBe('3');
      await expect.poll(() => outliner.locator('.ol-row.selected').getAttribute('data-part'), { timeout: 10_000 }).toBe('3');
      await win.keyboard.press('Control+S');
      await expect.poll(() => api.loadDesign(readFileSync(file)).parts.length, { timeout: 10_000 }).toBe(3);
      const saved = api.loadDesign(readFileSync(file));
      boxCenter(saved, 3).forEach((x, i) => expect(x).toBeCloseTo(cursor[i]!, 6));
      // Within the design the copy keeps slot 4 and the original's face bytes but for the move.
      expect(api.slotsOfPart(saved, 3)).toEqual([4]);
      expect(api.staleNormalCorners(api.getPart(saved, 3)!.faces)).toBe(0);

      // A new window (a second launch, then New Design) and Ctrl+V there: the part arrives in the new design, its
      // picture in a slot of that design.
      const second = await newDesignWindow(app);
      await second.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => second.locator('#outliner').getAttribute('data-count'), { timeout: 30_000 }).toBe('0');
      const secondBox = (await second.locator('#view canvas').boundingBox())!;
      await second.mouse.move(Math.round(secondBox.x + secondBox.width / 2), Math.round(secondBox.y + secondBox.height / 2));
      await second.keyboard.press('Control+V');
      await expect.poll(() => second.locator('#outliner').getAttribute('data-count'), { timeout: 10_000 }).toBe('1');
      await expect.poll(() => second.locator('#outliner .ol-row.selected').getAttribute('data-part'), { timeout: 10_000 }).toBe('1');
      // Saved through Save As (main's dialog answers with a path), its palette read from the file.
      await app.evaluate(({ dialog }, p) => {
        dialog.showSaveDialog = (async () => ({ canceled: false, filePath: p })) as unknown as typeof dialog.showSaveDialog;
      }, other);
      await second.keyboard.press('Control+S');
      await expect.poll(() => existsSync(other), { timeout: 10_000 }).toBe(true);
      const pasted = api.loadDesign(readFileSync(other));
      expect(pasted.parts).toHaveLength(1);
      const slots = api.slotsOfPart(pasted, pasted.parts[0]!.id);
      expect(slots).toHaveLength(1);
      expect(api.slotReport(pasted)[slots[0]!]).toMatchObject({ kind: 'custom' });
      const secondCursor = await cursorOf(second);
      boxCenter(pasted, pasted.parts[0]!.id).forEach((x, i) => expect(x).toBeCloseTo(secondCursor[i]!, 6));

      // Back in the first window: every part selected, then Ctrl+C typed in the Outliner's filter copies its text, not parts.
      await win.bringToFront();
      await outliner.locator('.ol-row[data-part="1"] .ol-name').click();
      await win.keyboard.press('a');
      await expect.poll(() => outliner.locator('.ol-row.selected').count(), { timeout: 10_000 }).toBe(3);
      const filter = outliner.locator('.ol-filter input');
      await filter.fill('Mesh');
      await filter.press('Control+A');
      await filter.press('Control+C');
      expect(await filter.inputValue()).toBe('Mesh');
      expect(await clipParts(win)).toBe(1);
      // The field's Ctrl+C copied its text to the system clipboard.
      await expect.poll(() => app!.evaluate(({ clipboard }) => clipboard.readText()), { timeout: 10_000 }).toBe('Mesh');
      // The field's Ctrl+V is the field's too: no paste of parts, no step.
      await filter.press('Control+V');
      expect(await clipParts(win)).toBe(1);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undoThis(TEXT.clip.step(1)));
      await filter.fill('');
      await expect.poll(() => outliner.getAttribute('data-count'), { timeout: 10_000 }).toBe('3');
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('join and separate: Ctrl+J joins two overlapping hulls as one step with the hull-volume note, Object › Separate by Loose Parts splits them, P › Selection takes a face, and a door is refused by name', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-join-'));
    const file = join(dir, 'Join.SoH');
    // Parts 1 and 2 overlapping Hull boxes (no corner shared), part 3 a Door well apart.
    writeFileSync(file, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Join'), [
      api.addPartOfType('Hull', { faces: api.box([-4, -4, -4], [4, 4, 4]) }),
      api.addPartOfType('Hull', { faces: api.box([2, -3, -3], [10, 3, 3]) }),
      api.addPartOfType('Door', { faces: api.box([30, 0, 0], [30.5, 4, 7]) }),
    ]).design));
    /** Clicks Object › `label` in the app menu. */
    const objectMenu = (label: string): Promise<void> =>
      app!.evaluate(({ Menu }, [object, item]) => {
        const it = Menu.getApplicationMenu()?.items.find((i) => i.label === object)?.submenu?.items.find((i) => i.label === item);
        (it!.click as () => void)();
      }, [TEXT.menu.object, label] as const);
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      const outliner = win.locator('#outliner');
      const row = (id: number) => outliner.locator(`.ol-row[data-part="${id}"] .ol-name`);
      const status = (): Promise<string> => win.locator('#status-message').innerText();
      await expect.poll(() => outliner.getAttribute('data-count'), { timeout: 30_000 }).toBe('3');

      // Parts 1 then 2 selected (2 active), Ctrl+J: one step "Join", part 1 gone, part 2 selected, the hull-volume note shown.
      await row(1).click();
      await row(2).click({ modifiers: ['Control'] });
      await expect.poll(() => outliner.locator('.ol-row.selected').count(), { timeout: 10_000 }).toBe(2);
      await win.keyboard.press('Control+J');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.join.step));
      await expect.poll(() => outliner.getAttribute('data-count'), { timeout: 10_000 }).toBe('2');
      await expect.poll(() => outliner.locator('.ol-row.selected').getAttribute('data-part'), { timeout: 10_000 }).toBe('2');
      await expect.poll(status, { timeout: 10_000 }).toContain(api.HULL_VOLUME_NOTE);

      // Object › Separate by Loose Parts: the two boxes are parts again, as one step "Separate", both selected.
      await objectMenu(TEXT.menu.objectSeparateLoose);
      await expect.poll(() => outliner.getAttribute('data-count'), { timeout: 10_000 }).toBe('3');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.separate.step));
      await expect.poll(() => outliner.locator('.ol-row.selected').count(), { timeout: 10_000 }).toBe(2);

      // Part 2 alone, framed; Tab, faces mode, a click on a face, P › Selection: a new part with that face, the pick empty.
      await row(2).click();
      await expect.poll(() => outliner.locator('.ol-row.selected').count(), { timeout: 10_000 }).toBe(1);
      const box = (await win.locator('#view canvas').boundingBox())!;
      const mid: [number, number] = [Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2)];
      await win.mouse.move(...mid);
      await win.keyboard.press('NumpadDecimal');
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.part, { timeout: 10_000 }).toBe(2);
      await win.keyboard.press('3');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
      await win.mouse.click(...mid);
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(1);
      const faces = (await editState(win))!.drawn.faces;
      await win.keyboard.press('KeyP');
      const pick = win.locator('#view .floating-menu button[data-id="selection"]');
      await expect.poll(() => pick.count(), { timeout: 10_000 }).toBe(1);
      expect(await win.locator('#view .floating-menu button[data-id="loose"]').isDisabled()).toBe(false);
      await pick.click();
      await expect.poll(() => outliner.getAttribute('data-count'), { timeout: 10_000 }).toBe('4');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.separate.step));
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(0);
      await expect.poll(async () => (await editState(win))?.drawn.faces, { timeout: 10_000 }).toBeLessThan(faces);
      await expect.poll(status, { timeout: 10_000 }).toContain(TEXT.separate.madeWith(1, api.HULL_VOLUME_NOTE));
      await win.keyboard.press('Control+S');
      await expect.poll(() => api.loadDesign(readFileSync(file)).parts.length, { timeout: 10_000 }).toBe(4);
      const saved = api.loadDesign(readFileSync(file));
      const made = saved.parts.find((p) => p.id !== 1 && p.id !== 2 && p.id !== 3)!;
      expect(api.partTypeName(made.type)).toBe('Hull');
      expect(api.staleNormalCorners(made.faces)).toBe(0);
      await win.keyboard.press('Tab');
      await expect.poll(() => editState(win), { timeout: 10_000 }).toBeNull();

      // The door and a hull, Ctrl+J: nothing changes, and the status bar names the door.
      const steps = await undoLabelOf(app);
      await row(1).click();
      await row(3).click({ modifiers: ['Control'] });
      await expect.poll(() => outliner.locator('.ol-row.selected').count(), { timeout: 10_000 }).toBe(2);
      await win.keyboard.press('Control+J');
      await expect.poll(status, { timeout: 10_000 }).toContain(TEXT.join.notHullOrMesh(await named(win, 3)));
      expect(await undoLabelOf(app)).toBe(steps);
      expect(await outliner.getAttribute('data-count')).toBe('4');
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('edge extrude: E on an open edge follows the pointer, Z 1 Enter grows one face drawn from outside as one step, E then Esc or a right click adds none, and E on a face puts it straight out', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-extrude-'));
    const file = join(dir, 'Extrude.SoH');
    // An 8 ft box with its top face taken away, so its top edges are open.
    const open = (api.box([-4, -4, -4], [4, 4, 4]) as api.Face[]).filter((f) => !f.tris.every((t) => t.every((v) => Math.abs(v.pos[2] - 4) < 1e-9)));
    writeFileSync(file, api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Extrude'), api.addPartOfType('Hull', { faces: open })).design));
    const trianglesOf = (d: api.Design): number => api.getPart(d, 1)!.faces.reduce((n, f) => n + f.tris.length, 0);
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      const box = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.part, { timeout: 10_000 }).toBe(1);
      await win.keyboard.press('Numpad3');
      const at = await rightViewProjector(win, open);
      const before = trianglesOf(api.loadDesign(readFileSync(file)));

      // Edges mode, a click on the near top edge (x = 4, z = 4): one edge picked.
      await win.keyboard.press('2');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('edges');
      await win.mouse.click(...at([4, 0, 4]));
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(1);

      // E, then Esc: the session ends with nothing made, and no step is on its way.
      await win.keyboard.press('e');
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('transforming');
      await win.keyboard.press('Escape');
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('ready');
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      // E, then a right click: the same, and no context menu opens.
      await win.keyboard.press('e');
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('transforming');
      await win.mouse.click(...at([4, 0, 4]), { button: 'right' });
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('ready');
      expect(await win.locator('#view .floating-menu').count()).toBe(0);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      await noStepLeft(win, app);

      // E, Z, 1, Enter: the edge grows a face 1 m up, as one step "Extrude"; the pick is the new edge.
      for (const k of ['e', 'z', '1', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.extrude.step));
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 10_000 }).toBe(TEXT.extrude.made(1));
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(1);
      await win.keyboard.press('Control+S');
      await expect.poll(() => trianglesOf(api.loadDesign(readFileSync(file))), { timeout: 10_000 }).toBe(before + 2);
      const faces = api.getPart(api.loadDesign(readFileSync(file)), 1)!.faces;
      expect(api.staleNormalCorners(faces)).toBe(0);
      const up = 4 + FEET_PER_METER;
      const grown = faces.find((f) => f.tris.some((t) => t.some((v) => Math.abs(v.pos[2] - up) < 1e-4)))!;
      expect(grown).toBeDefined();
      // Drawn from outside: the game's facing of each triangle, (V2 - V0) x (V1 - V0), points out along +x.
      for (const t of grown.tris) {
        const [a, b, c] = t.map((v) => v.pos);
        const u = [c![0] - a![0], c![1] - a![1], c![2] - a![2]];
        const w = [b![0] - a![0], b![1] - a![1], b![2] - a![2]];
        expect(u[1]! * w[2]! - u[2]! * w[1]!).toBeGreaterThan(0);
      }

      // Faces mode, a click on the +x side, E: it follows the pointer, Esc leaves nothing, and 1 Enter puts it 1 m out as one step.
      await win.keyboard.press('3');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
      await win.mouse.click(...at([4, 0, 0]));
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(1);
      await win.keyboard.press('e');
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('transforming');
      expect(await win.locator('#tool-panel').count()).toBe(0);
      await win.keyboard.press('Escape');
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('ready');
      for (const k of ['e', '1', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 10_000 }).toBe(TEXT.extrude.madeFaces(1));
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(1);
      const farX = (): number => Math.max(...api.getPart(api.loadDesign(readFileSync(file)), 1)!.faces.flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos[0]))));
      await expect.poll(async () => {
        await win.keyboard.press('Control+S');
        return Math.abs(farX() - 4 - FEET_PER_METER) < 1e-3;
      }, { timeout: 10_000 }).toBe(true);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('repeat last: G X 2 Enter then Shift+R moves the part 2 m more as a second step, Shift+R adds a cylinder again as tall as its panel made it at the cursor now, and Shift+R in the Outliner filter types R', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-repeat-'));
    const file = join(dir, 'Repeat.SoH');
    writeFileSync(file, api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Repeat'), api.addPartOfType('Hull', { faces: api.box([-4, -4, -4], [4, 4, 4]) })).design));
    // The 3D cursor starts off to the side, where the first cylinder goes.
    const cursor: api.Vec3 = [40, 0, 0];
    writeFileSync(api.companionPathOf(file), api.writeCompanion(api.withCursor(api.EMPTY_COMPANION, cursor)));
    /** Saves, then reads the saved design: each poll saves again, so a step still on its way is caught by a later save. */
    const saved = async (win: Page): Promise<api.Design> => {
      await win.keyboard.press('Control+S');
      return api.loadDesign(readFileSync(file));
    };
    const minX = (): number => Math.min(...api.getPart(api.loadDesign(readFileSync(file)), 1)!.faces.flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos[0]))));
    const m2 = 2 * FEET_PER_METER;
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      const box = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));

      // Shift+R before anything repeatable: no step, and the status bar says so.
      await win.keyboard.press('Shift+R');
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 10_000 }).toBe(TEXT.repeat.nothing);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);

      // G X 2 Enter, then Shift+R: 2 m, then 2 m more, as two steps named Move.
      for (const k of ['g', 'x', '2', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('ready');
      await win.keyboard.press('Shift+R');
      await expect.poll(async () => (await saved(win), minX()), { timeout: 10_000 }).toBeCloseTo(-4 + 2 * m2, 4);
      await win.keyboard.press('Control+Z');
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      await win.keyboard.press('Control+S');
      await expect.poll(() => minX(), { timeout: 10_000 }).toBeCloseTo(-4 + m2, 4);
      await win.keyboard.press('Control+Shift+Z');
      await win.keyboard.press('Control+S');
      await expect.poll(() => minX(), { timeout: 10_000 }).toBeCloseTo(-4 + 2 * m2, 4);

      // Shift+A › Cylinder at the cursor, Height 4 m in its panel; Shift+C moves the cursor to the origin; Shift+R adds a
      // second cylinder as tall there, as its own step.
      const tallOf = (d: api.Design, id: number): number => {
        const zs = (api.getPart(d, id)?.faces ?? []).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[2])));
        return Math.max(...zs) - Math.min(...zs);
      };
      const centerOf = (d: api.Design, id: number): number[] => {
        const ps = (api.getPart(d, id)?.faces ?? []).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos)));
        return [0, 1, 2].map((i) => (Math.min(...ps.map((p) => p[i]!)) + Math.max(...ps.map((p) => p[i]!))) / 2);
      };
      await win.mouse.move(Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2));
      await win.keyboard.press('Shift+A');
      await win.locator('.floating-menu button[data-id="add.cylinder"]').click();
      const addCylinder = TEXT.menu.undoThis(TEXT.add.label(TEXT.add.cylinder));
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(addCylinder);
      const field = win.locator('#model-right [data-panel="add"] input[data-path="heightFt"]');
      await field.fill('4 m');
      await field.press('Enter');
      await expect.poll(async () => tallOf(await saved(win), 2), { timeout: 10_000 }).toBeCloseTo(4 * FEET_PER_METER, 4);
      await win.keyboard.press('Shift+C');
      await expect.poll(() => win.evaluate(() => document.getElementById('view')?.dataset.cursor), { timeout: 10_000 }).toBe('0,0,0');
      await win.keyboard.press('Shift+R');
      await expect.poll(async () => (await saved(win)).parts.length, { timeout: 10_000 }).toBe(3);
      const after = await saved(win);
      expect(tallOf(after, 3)).toBeCloseTo(4 * FEET_PER_METER, 4);
      centerOf(after, 3).forEach((x) => expect(x).toBeCloseTo(0, 6));
      centerOf(after, 2).forEach((x, i) => expect(x).toBeCloseTo(cursor[i]!, 6));
      expect(await undoLabelOf(app)).toBe(addCylinder);
      await win.keyboard.press('Control+Z');
      await expect.poll(async () => (await saved(win)).parts.length, { timeout: 10_000 }).toBe(2);

      // Shift+R typed in the Outliner's filter is the field's: it types R, and nothing moves.
      const filter = win.locator('#outliner .ol-filter input');
      await filter.click();
      await filter.press('Shift+R');
      expect(await filter.inputValue()).toBe('R');
      await filter.fill('');
      await filter.press('Escape');
      await expect.poll(async () => (await saved(win)).parts.length, { timeout: 10_000 }).toBe(2);
      expect(minX()).toBeCloseTo(-4 + 2 * m2, 4);
      expect(await undoLabelOf(app)).toBe(addCylinder);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('undo history: two steps, Edit › Undo History…, Original undoes both and the last brings both back', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-history-'));
    const file = join(dir, 'History.SoH');
    writeFileSync(file, api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'History'), api.addPartOfType('Hull', { faces: api.box([-4, -4, -4], [4, 4, 4]) })).design));
    const minX = (): number => Math.min(...api.getPart(api.loadDesign(readFileSync(file)), 1)!.faces.flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos[0]))));
    /** Saves, then reads the hull's lowest x: each poll saves again, so a step still on its way is caught by a later save. */
    const savedMinX = async (win: Page): Promise<number> => {
      await win.keyboard.press('Control+S');
      return minX();
    };
    const m2 = 2 * FEET_PER_METER;
    const openList = async (win: Page): Promise<void> => {
      await expect
        .poll(
          () =>
            app!.evaluate(({ Menu }, [top, label]) => {
              const item = Menu.getApplicationMenu()?.items.find((i) => i.label === top)?.submenu?.items.find((i) => i.label === label);
              if (!item?.enabled) return false;
              (item.click as () => void)();
              return true;
            }, [TEXT.menu.edit, TEXT.menu.undoHistory] as const),
          { timeout: 10_000 },
        )
        .toBe(true);
      await expect.poll(() => win.evaluate(() => document.querySelector<HTMLElement>('.floating-menu .fm-title')?.innerText ?? null), { timeout: 10_000 }).toBe(TEXT.history.title);
    };
    const entries = (win: Page): Promise<string[]> => win.evaluate(() => [...document.querySelectorAll<HTMLElement>('.floating-menu button')].map((b) => `${b.dataset.id}:${b.innerText}${b.classList.contains('current') ? '*' : ''}`));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      const box = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));

      // Two steps: G X 2 Enter, twice.
      for (let i = 1; i <= 2; i++) {
        for (const k of ['g', 'x', '2', 'Enter']) await win.keyboard.press(k);
        await expect.poll(() => savedMinX(win), { timeout: 10_000 }).toBeCloseTo(-4 + i * m2, 4);
      }
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undoThis(TEXT.transform.move));

      // Edit › Undo History…: Original, then the two moves, the second current. Original undoes both.
      await openList(win);
      const move = TEXT.transform.move;
      expect(await entries(win)).toEqual([`0:${TEXT.history.original}`, `1:${move}`, `2:${move}*`]);
      await win.locator('.floating-menu button[data-id="0"]').click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      await expect.poll(() => savedMinX(win), { timeout: 10_000 }).toBeCloseTo(-4, 4);

      // Again: Original is current now; the last step brings both back.
      await openList(win);
      expect(await entries(win)).toEqual([`0:${TEXT.history.original}*`, `1:${move}`, `2:${move}`]);
      await win.locator('.floating-menu button[data-id="2"]').click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(move));
      await expect.poll(() => savedMinX(win), { timeout: 10_000 }).toBeCloseTo(-4 + 2 * m2, 4);
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 2_000 }).not.toBe(TEXT.history.stopped);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('grow pick: Ctrl+Numpad + grows a picked face by a ring, again once more, and Ctrl+Numpad - takes the ring back, with no undo step', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-grow-'));
    const file = join(dir, 'Grow.SoH');
    // A 7 by 7 grid of 4 ft squares facing up, centered on the origin, so the middle face is at the view's center from above.
    const n = 7;
    const vs: [number, number, number][] = [];
    for (let i = 0; i <= n; i++) for (let j = 0; j <= n; j++) vs.push([(j - n / 2) * 4, (i - n / 2) * 4, 0]);
    const polys: number[][] = [];
    for (let i = 0; i < n; i++) for (let j = 0; j < n; j++) polys.push([i * (n + 1) + j, i * (n + 1) + j + 1, (i + 1) * (n + 1) + j + 1, (i + 1) * (n + 1) + j]);
    writeFileSync(file, api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Grow'), api.addPartOfType('Hull', { faces: api.mesh(vs, polys) as api.Face[] })).design));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      const box = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      await win.keyboard.press('Tab');
      await expect.poll(async () => (await editState(win))?.part, { timeout: 10_000 }).toBe(1);
      await win.keyboard.press('Numpad7');
      await win.keyboard.press('Home');
      await win.keyboard.press('3');
      await expect.poll(async () => (await editState(win))?.mode, { timeout: 10_000 }).toBe('faces');
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBeGreaterThan(0);
      const one = (await editState(win))!.picked;
      await win.keyboard.press('Control+NumpadAdd');
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBeGreaterThan(one);
      const ring = (await editState(win))!.picked;
      await win.keyboard.press('Control+NumpadAdd');
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBeGreaterThan(ring);
      await win.keyboard.press('Control+NumpadSubtract');
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(ring);
      await win.keyboard.press('Control+NumpadSubtract');
      await expect.poll(async () => (await editState(win))?.picked, { timeout: 10_000 }).toBe(one);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      await noStepLeft(win, app);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('no numpad: ` opens the View pie at the pointer, its Front turns the view to the bow, ` again, a right click, a middle drag and a click away close it, and / turns local view on and off', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-pie-'));
    const file = join(dir, 'Pie.SoH');
    writeFileSync(file, api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Pie'), api.addPartOfType('Hull', { faces: api.box([-6, -3, -2], [6, 3, 2]) })).design));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Home');
      const box = (await win.locator('#view canvas').boundingBox())!;
      const mid: [number, number] = [box.x + box.width / 2, box.y + box.height / 2];
      await win.mouse.click(...mid);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(await named(win, 1));
      const ends = async (): Promise<Record<string, [number, number]>> => JSON.parse((await win.locator('#view .axis-gizmo').getAttribute('data-ends'))!);
      expect((await ends()).fore).not.toEqual([0, 0]);

      // ` opens the pie: eight entries round the pointer, in Blender's order, and what else there is after them.
      await win.keyboard.press('Backquote');
      // The pie holds no box of its own (its entries sit round its center): its title, in the middle, shows it.
      const pie = win.locator('#view .pie-menu');
      const title = pie.locator('.pie-title');
      await expect.poll(() => title.isVisible(), { timeout: 10_000 }).toBe(true);
      expect(await title.innerText()).toBe(TEXT.menu.view);
      expect(await pie.locator('button').evaluateAll((bs) => bs.map((b) => (b as HTMLElement).dataset.id).slice(0, 8))).toEqual([
        'view.left', 'view.right', 'view.bottom', 'view.top', 'view.front', 'view.back', 'view.ortho', 'view.frameSelected',
      ]);
      const front = (await pie.locator('button[data-id="view.front"]').boundingBox())!;
      const t = (await title.boundingBox())!;
      const center = [t.x + t.width / 2, t.y + t.height / 2];
      // Front sits up and to the left of the center (NW), and the center is where the pointer was.
      expect(front.x + front.width / 2).toBeLessThan(center[0]! - 20);
      expect(front.y + front.height / 2).toBeLessThan(center[1]! - 20);
      expect(Math.abs(center[0]! - mid[0])).toBeLessThan(2);
      expect(Math.abs(center[1]! - mid[1])).toBeLessThan(2);
      // A click on Front closes the pie and looks at the bow: the fore end of the gizmo points at the viewer.
      // The entries take no pointer events (a press goes to the view under them), so the click is at the entry's place.
      await win.mouse.click(front.x + front.width / 2, front.y + front.height / 2);
      await expect.poll(async () => (await ends()).fore, { timeout: 10_000 }).toEqual([0, 0]);
      expect(await pie.count()).toBe(0);
      // Esc closes it without a choice.
      await win.keyboard.press('Backquote');
      await expect.poll(() => title.isVisible(), { timeout: 10_000 }).toBe(true);
      await win.keyboard.press('Escape');
      await expect.poll(() => pie.count(), { timeout: 10_000 }).toBe(0);
      // Its key again closes it, as Blender's does.
      const opened = async (): Promise<void> => {
        await win.keyboard.press('Backquote');
        await expect.poll(() => title.isVisible(), { timeout: 10_000 }).toBe(true);
      };
      const gone = (): Promise<void> => expect.poll(() => pie.count(), { timeout: 10_000 }).toBe(0);
      await opened();
      await win.keyboard.press('Backquote');
      await gone();
      // A right click on an entry cancels: no view change, and no Object menu opens under it.
      const before = await ends();
      await opened();
      const back = (await pie.locator('button[data-id="view.back"]').boundingBox())!;
      await win.mouse.click(back.x + back.width / 2, back.y + back.height / 2, { button: 'right' });
      await gone();
      await nextFrame(win);
      expect(await ends()).toEqual(before);
      expect(await win.locator('#view .floating-menu').count()).toBe(0);
      // A middle drag that starts on the pie closes it without a pick and orbits the view.
      await win.mouse.move(...mid);
      await opened();
      await win.mouse.move(back.x + back.width / 2, back.y + back.height / 2);
      await win.mouse.down({ button: 'middle' });
      await win.mouse.move(back.x + back.width / 2 + 60, back.y + back.height / 2 + 20, { steps: 5 });
      await win.mouse.up({ button: 'middle' });
      await gone();
      await expect.poll(async () => (await ends()).fore, { timeout: 10_000 }).not.toEqual([0, 0]);
      // A left click away from the pie closes it and goes no further: the part stays selected.
      await win.mouse.move(...mid);
      await opened();
      await win.mouse.click(box.x + 20, box.y + box.height - 20);
      await gone();
      expect(await win.locator('#status-selection').innerText()).toContain(await named(win, 1));
      // Opening the pie closes a floating menu that is open (Shift+S's Snap menu).
      await win.mouse.move(...mid);
      await win.keyboard.press('Shift+S');
      await expect.poll(() => win.locator('#view .floating-menu').count(), { timeout: 10_000 }).toBe(1);
      await opened();
      expect(await win.locator('#view .floating-menu').count()).toBe(0);
      await win.keyboard.press('Escape');
      await gone();

      // / is local view, on and off, with no step.
      const localNote = win.locator('#model-header [data-note="local-view"]');
      await win.keyboard.press('Slash');
      await expect.poll(() => localNote.isVisible(), { timeout: 10_000 }).toBe(true);
      await win.keyboard.press('Slash');
      await expect.poll(() => localNote.isVisible(), { timeout: 10_000 }).toBe(false);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it("polish: the View pie's entries don't overlap, and empty panel text has a side margin", async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-polish-'));
    const file = join(dir, 'Polish.SoH');
    writeFileSync(file, api.saveDesign(api.newDesign('spacecraft', 'Polish')));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      const box = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
      const pie = win.locator('#view .pie-menu');
      const shot = process.env.DRYDOCK_SHOTS;
      const overlap = (a: { x: number; y: number; width: number; height: number }, b: typeof a): boolean =>
        a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
      for (const ortho of [false, true]) {
        if (ortho) {
          // The pie's projection entry names the mode it switches to; run it, then look again.
          await win.keyboard.press('Backquote');
          await expect.poll(() => pie.locator('button').count(), { timeout: 10_000 }).toBeGreaterThanOrEqual(8);
          expect(await pie.locator('button[data-id="view.ortho"]').innerText()).toContain(TEXT.menu.toOrtho);
          const at = (await pie.locator('button[data-id="view.ortho"]').boundingBox())!;
          await win.mouse.click(at.x + at.width / 2, at.y + at.height / 2); // the entries take no pointer events: the click lands at its place
          await expect.poll(() => pie.count(), { timeout: 10_000 }).toBe(0);
        }
        await win.keyboard.press('Backquote');
        await expect.poll(() => pie.locator('button').count(), { timeout: 10_000 }).toBeGreaterThanOrEqual(8);
        const want = ortho ? TEXT.menu.toPerspective : TEXT.menu.toOrtho;
        await expect.poll(() => pie.locator('button[data-id="view.ortho"]').innerText(), { timeout: 10_000 }).toContain(want);
        const rects = await pie.locator('button').evaluateAll((bs) => bs.map((b) => b.getBoundingClientRect().toJSON() as { x: number; y: number; width: number; height: number }));
        for (let i = 0; i < rects.length; i += 1) for (let j = i + 1; j < rects.length; j += 1) expect(overlap(rects[i]!, rects[j]!), `pie entries ${i} and ${j} overlap`).toBe(false);
        if (shot && !ortho) await win.screenshot({ path: join(shot, 'task-9-view-pie.png') });
        await win.keyboard.press('Escape');
        await expect.poll(() => pie.count(), { timeout: 10_000 }).toBe(0);
      }
      // Empty panel text starts at least 8 px in from its panel's left edge.
      for (const [panel, note] of [['#references', '#references .ref-list .note'], ['#outliner', '#outliner .note'], ['#item', '#item .note']] as const) {
        const n = win.locator(note).first();
        await expect.poll(() => n.isVisible(), { message: note, timeout: 10_000 }).toBe(true);
        const gap = await win.evaluate(([pa, no]) => document.querySelector(no!)!.getBoundingClientRect().left - document.querySelector(pa!)!.getBoundingClientRect().left, [panel, note]);
        expect(gap, `${note} starts ${gap}px in`).toBeGreaterThanOrEqual(8);
      }
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('polish: the tool shelf shows its two groups', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-shelf-'));
    const file = join(dir, 'Shelf.SoH');
    writeFileSync(file, api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Shelf'), api.addPartOfType('Hull', { faces: api.box([-5, -5, -5], [5, 5, 5]) })).design));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      const shot = process.env.DRYDOCK_SHOTS;
      const box = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain('Hull');
      const divider = win.locator('#model-shelf .shelf-divider');
      expect(await divider.count()).toBe(1);
      for (const mode of ['object', 'edit'] as const) {
        if (mode === 'edit') {
          await win.locator('#model-header button[data-mode="edit"]').click();
          await expect.poll(() => win.locator('#model-header button[data-mode="edit"]').getAttribute('class'), { timeout: 10_000 }).toContain('on');
        }
        await expect.poll(() => divider.isVisible(), { timeout: 10_000 }).toBe(true);
        const rect = (sel: string) => win.locator(sel).first().evaluate((el) => el.getBoundingClientRect().toJSON() as { top: number; bottom: number; height: number });
        const [eraser, line, loft] = [await rect('#tools button[data-tool="eraser"]'), await rect('#model-shelf .shelf-divider'), await rect('#shelf-add button')];
        expect(line.height).toBeGreaterThanOrEqual(1);
        expect(line.top, mode).toBeGreaterThanOrEqual(eraser.bottom);
        expect(line.bottom, mode).toBeLessThanOrEqual(loft.top);
        // The extra gap: more room above Loft than the 8 px between two buttons of a group.
        expect(loft.top - eraser.bottom, mode).toBeGreaterThan(12);
        // Every visible shelf button names its group, grayed or not.
        const tips = await win.locator('#model-shelf button[data-tool]').evaluateAll((bs) => bs.filter((b) => !(b as HTMLElement).hidden).map((b) => [b.closest('#shelf-shape') ? 'shape' : 'view', (b as HTMLElement).title] as const));
        expect(tips.length).toBeGreaterThan(8);
        for (const [group, tip] of tips) expect(tip.endsWith(`(${group === 'shape' ? TEXT.tools.shapeGroup : TEXT.tools.viewGroup})`), tip).toBe(true);
        if (shot) await win.locator('#model-shelf').screenshot({ path: join(shot, `task-10-shelf-${mode}.png`) });
      }
      // Edit mode shows Loop Cut in the shape group.
      expect((await win.locator('#shelf-hull button[data-tool="loopCut"]').getAttribute('title')) ?? '').toContain(`(${TEXT.tools.shapeGroup})`);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('polish: each tab shows its own tools; Surface hides Move, Rotate and Scale with their handles, and G still moves', async () => {
    // UI follow-up Task 2: the view frame is one element every tab places, and each tab hides the groups it doesn't use.
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-tabtools-'));
    const file = join(dir, 'Tabs.SoH');
    const made = api.applyEdit(api.newDesign('spacecraft', 'Tabs'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [20, 14, 8]) })).design;
    const id = made.parts.at(-1)!.id;
    writeFileSync(file, api.saveDesign(made));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
      await expect.poll(() => win.evaluate(() => window.drydockTest!.drawnParts().length > 0), { timeout: 60_000 }).toBe(true);
      const shots = process.env.DRYDOCK_SHOTS;
      const tool = (): Promise<string | undefined> => win.evaluate(() => document.getElementById('view')!.dataset.tool);
      const on = (): Promise<string | null> => win.locator('#model-shelf #tools button.on').getAttribute('data-tool');
      const seen = (sel: string): Promise<boolean> => win.locator(sel).first().isVisible();
      const shelf = (t: string): string => `#model-shelf #tools button[data-tool="${t}"]`;
      /** What the frame shows now: the groups of the table, by name. */
      const frame = async (): Promise<Record<string, boolean>> => ({
        select: await seen(shelf('select')), measure: await seen(shelf('measure')), annotate: await seen(shelf('annotate')), eraser: await seen(shelf('eraser')),
        move: await seen(shelf('move')), rotate: await seen(shelf('rotate')), scale: await seen(shelf('scale')),
        shape: await seen('#model-shelf #shelf-shape button[data-tool="loft"]'), divider: await seen('#model-shelf .shelf-divider'),
        modes: await seen('#model-header [data-group="mode"]'), symmetry: await seen('#model-header [data-group="symmetry"]'), transform: await seen('#model-header [data-group="transform"]'),
        display: await seen('#model-header [data-group="display"]'),
      });
      const everywhere = { select: true, measure: true, annotate: true, eraser: true, display: true };
      const full = { ...everywhere, move: true, rotate: true, scale: true, modes: true, symmetry: true, transform: true };
      await win.locator('#tabs button[data-id="model"]').click();
      await win.locator(`#outliner .ol-row[data-part="${id}"]`).click({ timeout: 30_000 });
      await expect.poll(() => win.locator('#status-selection').innerText(), { timeout: 10_000 }).toContain(namedIn(id));
      expect(await frame(), 'Model').toEqual({ ...full, shape: true, divider: true });
      // The tool chosen on Model is Rotate; Surface keeps it, shows Select as the one acting, and Model gives it back.
      await win.locator(shelf('rotate')).click();
      expect(await tool()).toBe('rotate');
      await win.locator('#tabs button[data-id="surface"]').click();
      await surfaceHalf(win, 'materials');
      await expect.poll(() => seen('#surface-header'), { timeout: 10_000 }).toBe(true);
      expect(await frame(), 'Surface').toEqual({ ...everywhere, move: false, rotate: false, scale: false, shape: false, divider: false, modes: false, symmetry: true, transform: true });
      expect(await tool(), 'the chosen tool is kept').toBe('rotate');
      expect(await on(), 'Select shows as the acting tool').toBe('select');
      expect(await win.evaluate(() => document.getElementById('view')?.dataset.handles), 'no handle drawn').toBeUndefined();
      if (shots) await win.locator('#model-stage').screenshot({ path: join(shots, 'task-2-surface-frame.png') });
      expect(await win.locator(`${shelf('select')}.named`).count(), 'the lit Select shows its name').toBe(1);
      expect(await win.locator(`${shelf('move')}.named`).count(), 'the hidden Move shows none').toBe(0);
      await win.locator(shelf('select')).click();
      expect(await tool(), 'a click on the lit Select changes nothing').toBe('rotate');
      // The Shift+Space menu does not offer the three hidden tools.
      const mid = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.move(mid.x + mid.width / 2, mid.y + mid.height / 2);
      await win.keyboard.press('Shift+Space');
      await expect.poll(() => win.locator('#view .floating-menu').count(), { timeout: 10_000 }).toBe(1);
      expect(await win.locator('#view .floating-menu button[data-id="select"]').count()).toBe(1);
      for (const t of ['move', 'rotate', 'scale']) expect(await win.locator(`#view .floating-menu button[data-id="${t}"]`).count(), `${t} is not in the menu`).toBe(0);
      await win.keyboard.press('Escape');
      // G still moves the picked part on Surface: X 2 Enter is one step.
      const before = await undoLabelOf(app);
      const canvas = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.move(canvas.x + canvas.width / 2, canvas.y + canvas.height / 2);
      for (const k of ['g', 'x', '2', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).not.toBe(before);
      // A drag from the picked part draws a selection box and moves nothing.
      const moved = await undoLabelOf(app);
      await win.mouse.move(canvas.x + canvas.width / 2, canvas.y + canvas.height / 2);
      await win.mouse.down();
      await win.mouse.move(canvas.x + canvas.width / 2 + 60, canvas.y + canvas.height / 2 + 40, { steps: 6 });
      expect(await win.locator('#view .select-box').count(), 'the drag draws a box').toBe(1);
      await win.mouse.up();
      await nextFrame(win);
      expect(await undoLabelOf(app), 'a drag on Surface moves nothing').toBe(moved);
      // The tools that stay: Measure, Annotate and the Eraser work here, and leaving Surface with one active keeps it.
      for (const t of ['measure', 'annotate', 'eraser']) {
        await win.locator(shelf(t)).click();
        expect(await tool(), t).toBe(t);
        expect(await on(), t).toBe(t);
        await win.locator('#tabs button[data-id="model"]').click();
        expect(await tool(), `${t} stays active on Model`).toBe(t);
        expect(await on(), t).toBe(t);
        await win.locator('#tabs button[data-id="surface"]').click();
        await surfaceHalf(win, 'materials');
        await expect.poll(() => seen('#surface-header'), { timeout: 10_000 }).toBe(true);
        expect(await tool(), `${t} stays active on Surface`).toBe(t);
        expect(await frame(), `Surface again after ${t}`).toMatchObject({ move: false, shape: false, modes: false });
      }
      // Back to Rotate on Model: every group is back, and the chosen tool with them.
      await win.locator(shelf('select')).click();
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 10_000 }).toBe(TEXT.tools.dragBox);
      await win.locator('#tabs button[data-id="model"]').click();
      expect(await win.locator('#status-message').innerText(), "the box's line doesn't stay on Model").toBe(TEXT.tools.drag.select);
      expect(await frame(), 'Model again').toEqual({ ...full, shape: true, divider: true });
      await win.locator(shelf('rotate')).click();
      await win.locator('#tabs button[data-id="surface"]').click();
      await surfaceHalf(win, 'materials');
      await expect.poll(() => seen('#surface-header'), { timeout: 10_000 }).toBe(true);
      await win.locator('#tabs button[data-id="model"]').click();
      expect(await tool(), 'Rotate comes back with the Model tab').toBe('rotate');
      expect(await on()).toBe('rotate');
      // Launch and Systems: the handles show; the shape tools don't, nor what in the row over the view only shapes.
      for (const tab of ['launch', 'systems']) {
        await win.locator(`#tabs button[data-id="${tab}"]`).click();
        await expect.poll(() => seen(shelf('rotate')), { timeout: 10_000 }).toBe(true);
        expect(await frame(), tab).toEqual({ ...full, shape: false, divider: false, modes: false, symmetry: false, transform: false });
      }
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  }, 300_000);

  it('export: a selected part through File › Export… writes a GLB with the glTF magic that imports back, Whole design as OBJ takes both parts, and neither adds a step', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-export-'));
    const file = join(dir, 'Export.SoH');
    writeFileSync(file, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Export'), [
      api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
      api.addPartOfType('Mesh', { faces: api.box([12, -2, -2], [14, 2, 2]) }),
    ]).design));
    const glb = join(dir, 'Picked.glb');
    const obj = join(dir, 'Whole.obj');
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      const outliner = win.locator('#outliner');
      await expect.poll(() => outliner.getAttribute('data-count'), { timeout: 30_000 }).toBe('2');
      await outliner.locator('.ol-row[data-part="2"] .ol-name').click();
      await expect.poll(() => outliner.locator('.ol-row.selected').getAttribute('data-part'), { timeout: 10_000 }).toBe('2');
      /** Main's save dialog answers with `p`, as a person choosing it would; the default path it was offered is kept. */
      const saveTo = (p: string): Promise<void> => app!.evaluate(({ dialog }, p) => {
        (globalThis as { offered?: string }).offered = '';
        dialog.showSaveDialog = (async (...a: unknown[]) => {
          const o = a.at(-1) as { defaultPath?: string };
          (globalThis as { offered?: string }).offered = o.defaultPath ?? '';
          return { canceled: false, filePath: p };
        }) as unknown as typeof dialog.showSaveDialog;
      }, p);
      const exportMenu = (): Promise<void> => app!.evaluate(({ Menu }, [file, label]) => {
        const item = Menu.getApplicationMenu()?.items.find((i) => i.label === file)?.submenu?.items.find((i) => i.label === label);
        (item!.click as () => void)();
      }, [TEXT.menu.file, TEXT.menu.export] as const);
      const panel = win.locator('#model-right [data-panel="export"]');
      const choose = (path: string, word: string) => panel.locator(`.prop[data-path="${path}"] button`, { hasText: word }).click();

      // The selected part, as GLB in meters with Y up (the defaults).
      await saveTo(glb);
      await exportMenu();
      await expect.poll(() => panel.locator('[data-role="holds"]').textContent(), { timeout: 10_000 }).toBe(TEXT.exporter.holds(1));
      await panel.locator('button[data-action="export"]').click();
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      await expect.poll(() => win.locator('#status-message').innerText().catch(() => ''), { timeout: 10_000 }).toContain(TEXT.exporter.saved('Picked.glb'));
      expect(await app.evaluate(() => (globalThis as { offered?: string }).offered)).toMatch(/Export\.glb$/);
      const bytes = new Uint8Array(readFileSync(glb));
      expect(bytes.length).toBeGreaterThan(0);
      expect(new TextDecoder().decode(bytes.subarray(0, 4))).toBe('glTF');
      const back = api.applyEdit(api.newDesign('spacecraft'), api.importMesh(bytes, { format: 'glb', unitsToFeet: FEET_PER_METER, upAxis: 'y', target: 'mesh', orient: 'file' })).design;
      expect(back.parts[0]!.faces.reduce((n, f) => n + f.tris.length, 0)).toBe(12);

      // Whole design as OBJ: both parts.
      await saveTo(obj);
      await exportMenu();
      await choose('parts', TEXT.exporter.whole);
      await choose('format', TEXT.exporter.formats.obj);
      await expect.poll(() => panel.locator('[data-role="holds"]').textContent(), { timeout: 10_000 }).toBe(TEXT.exporter.holds(2));
      await panel.locator('button[data-action="export"]').click();
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      const text = readFileSync(obj, 'utf8');
      expect(text.split('\n').filter((l) => l.startsWith('o '))).toEqual(['o part_1', 'o part_2']);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      await noStepLeft(win, app);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('view image: View › Save View as Image… writes a PNG as wide as the view, and adds no step', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-viewimage-'));
    const file = join(dir, 'Image.SoH');
    writeFileSync(file, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Image'), [
      api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
    ]).design));
    const png = join(dir, 'Picked.png');
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner').getAttribute('data-count'), { timeout: 30_000 }).toBe('1');
      await win.locator('#outliner .ol-row[data-part="1"] .ol-name').click();
      await expect.poll(() => win.locator('#outliner .ol-row.selected').getAttribute('data-part'), { timeout: 10_000 }).toBe('1');
      await app.evaluate(({ dialog }, p) => {
        (globalThis as { offered?: string }).offered = '';
        dialog.showSaveDialog = (async (...a: unknown[]) => {
          const o = a.at(-1) as { defaultPath?: string };
          (globalThis as { offered?: string }).offered = o.defaultPath ?? '';
          return { canceled: false, filePath: p };
        }) as unknown as typeof dialog.showSaveDialog;
      }, png);
      await app.evaluate(({ Menu }, [view, label]) => {
        const item = Menu.getApplicationMenu()?.items.find((i) => i.label === view)?.submenu?.items.find((i) => i.label === label);
        (item!.click as () => void)();
      }, [TEXT.menu.view, TEXT.menu.saveImage] as const);
      await expect.poll(() => win.locator('#status-message').innerText().catch(() => ''), { timeout: 15_000 }).toContain(TEXT.viewImage.saved('Picked.png'));
      expect(await app.evaluate(() => (globalThis as { offered?: string }).offered)).toMatch(/Image\.png$/);
      const bytes = new Uint8Array(readFileSync(png));
      expect([...bytes.subarray(0, 8)]).toEqual([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
      const head = Buffer.from(bytes.subarray(0, 24));
      const canvas = await win.evaluate(() => {
        const c = document.querySelector<HTMLCanvasElement>('#view canvas')!;
        return { width: c.width, height: c.height, css: c.getBoundingClientRect().width };
      });
      expect(head.readUInt32BE(16)).toBe(canvas.width);
      expect(head.readUInt32BE(20)).toBe(canvas.height);
      expect(canvas.width).toBeGreaterThanOrEqual(Math.floor(canvas.css));
      expect(bytes.length).toBeGreaterThan(1000);
      // Not a blank buffer: the picture holds more than one colour (the background gradient and the hull).
      const px = readPng(bytes);
      const seen = new Set<string>();
      for (let i = 0; i < 400; i++) seen.add(px.at(Math.floor(((i % 20) + 0.5) * px.width / 20), Math.floor((Math.floor(i / 20) + 0.5) * px.height / 20)).join(','));
      expect(seen.size).toBeGreaterThan(5);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      await noStepLeft(win, app);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('view cuts: Page Up shows the lower floor with the upper one cut away, then the upper one; Alt+B and a drag clip to a box a click cannot reach past; Claude sees the cut; Height Cut; saved bytes unchanged, no undo step', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-cuts-'));
    const path = join(dir, 'Cuts.SoH');
    // Two rooms, the upper one standing half past the lower: two floors. A crate on each, the upper one
    // where nothing of the lower room lies under it.
    let d = api.newDesign('spacecraft', 'Cuts');
    const rooms: number[] = [];
    for (const [box, name] of [[[[0, 0, 0], [20, 20, 10]], 'Lower'], [[[10, 0, 12], [30, 20, 22]], 'Upper']] as const) {
      const r = api.applyEdit(d, api.addRoom({ box: box as unknown as [api.Vec3, api.Vec3] }, { name }));
      d = r.design;
      rooms.push(...r.change.added!.filter((id) => api.partTypeName(api.getPart(d, id)!.type) === 'Room'));
    }
    const crate = (lo: api.Vec3, hi: api.Vec3): number => {
      const r = api.applyEdit(d, api.addPartOfType('Mesh', { faces: api.box(lo, hi) }));
      d = r.design;
      return r.change.added![0]!;
    };
    const low = crate([4, 8, 1], [8, 12, 3]);
    const high = crate([24, 8, 13], [28, 12, 15]);
    writeFileSync(path, api.saveDesign(d));
    const opened = api.loadDesign(readFileSync(path));
    const floors = api.roomFloors(opened, api.EMPTY_COMPANION);
    expect(floors).toHaveLength(2);
    const nameOf = (i: number): string => TEXT.cut.floorOf(floors[i]!.names);
    const cutAt = (i: number): unknown => [{ normal: [0, 0, 1], offset: expect.closeTo(floors[i]!.z + api.FLOOR_CUT_ABOVE_FT, 6) }];
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-cuts-claude-'));
    try {
      const { win, call } = await launchWithClaude(path, claudeDir);
      const status = (): Promise<string> => win.locator('#status-message').innerText().catch(() => '');
      const selected = (): Promise<string> => win.locator('#status-selection').innerText();
      /** The status bar's note of what is cut ('' while it is hidden). */
      const cutNote = async (): Promise<string> => ((await win.locator('#status-cut').isVisible()) ? win.locator('#status-cut').innerText() : '');
      /** The planes the view is cut by, in core's form (#view's data-clip, set by the page's CutView). */
      const clip = async (): Promise<{ normal: number[]; offset: number }[]> => JSON.parse((await win.evaluate(() => document.getElementById('view')?.dataset.clip)) ?? 'null') ?? [];
      const keptBy = (planes: { normal: number[]; offset: number }[], p: readonly number[]): boolean => planes.every((c) => c.normal[0]! * p[0]! + c.normal[1]! * p[1]! + c.normal[2]! * p[2]! <= c.offset + 1e-6);
      const corners = (id: number): number[][] => api.facesOf(opened, id).flatMap((f) => f.tris.flat().map((c) => [...c.pos]));
      expect(await clip()).toEqual([]);

      // A save before the cut, to compare with one made during it.
      const saveNow = async (): Promise<{ bytes: Buffer; companion: string | null }> => {
        utimesSync(path, new Date(2001, 0, 1), new Date(2001, 0, 1));
        const before = statSync(path).mtimeMs;
        await win.keyboard.press('Control+S');
        await expect.poll(() => statSync(path).mtimeMs, { timeout: 10_000 }).not.toBe(before);
        return { bytes: readFileSync(path), companion: textInside(path) };
      };
      const uncut = await saveNow();

      // Top view, so each crate's middle is a known pixel.
      await win.keyboard.press('7');
      const at = await rightViewProjector(win, rooms.flatMap((id) => api.facesOf(opened, id) as api.Face[]), 'top');
      const lowPx = at([6, 10, 3]);
      const highPx = at([26, 10, 15]);

      // Page Up from off: the floor view on at the floor under the view's center (the rooms' middle, over the lower one); the
      // upper crate is cut away, so a click on it takes nothing.
      await win.keyboard.press('PageUp');
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.cut.floor(nameOf(0)));
      await expect.poll(clip, { timeout: 10_000 }).toEqual(cutAt(0));
      const under1 = await clip();
      expect(corners(high).some((p) => keptBy(under1, p))).toBe(false);
      expect(corners(low).every((p) => keptBy(under1, p))).toBe(true);
      await win.mouse.click(...highPx);
      await nextFrame(win);
      expect(await selected()).toBe(TEXT.status.nothingSelected);
      await win.mouse.click(...lowPx);
      await expect.poll(selected, { timeout: 10_000 }).toContain('Mesh');
      // The selection's status line took the message's place; the note of the floor shown stays.
      expect(await cutNote()).toBe(TEXT.cut.shows.floor(nameOf(0)));
      // Page Up: the upper floor, and its crate takes the click; Page Up again stays there and says so.
      await win.keyboard.press('PageUp');
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.cut.floor(nameOf(1)));
      expect(await clip()).toEqual(cutAt(1));
      await win.keyboard.press('PageUp');
      await expect.poll(status, { timeout: 10_000 }).toBe(TEXT.cut.top);
      expect(await clip()).toEqual(cutAt(1));
      await win.mouse.click(...highPx);
      await expect.poll(selected, { timeout: 10_000 }).toContain('Mesh');

      // Claude learns the tab's cut through the worker's view: a cut of its own on the tab's view is refused.
      await expect.poll(() => call('render_view', { view: 'window', as_user: true, cut_height: 5, size: 64 }).then(() => 'drawn', (e: Error) => e.message), { timeout: 10_000 }).toContain(TAB_CUT_REFUSAL);

      // Alt+B and a drag in the far corner from the crates: four more planes; the crate outside the box can't be clicked.
      const box = (await win.locator('#view canvas').boundingBox())!;
      // Alt+B called off with Esc: its prompt goes from the status bar.
      await win.keyboard.press('Alt+B');
      await expect.poll(status, { timeout: 10_000 }).toBe(withKeys(TEXT.cut.boxPrompt, KEYMAP));
      await win.keyboard.press('Escape');
      await expect.poll(status, { timeout: 10_000 }).toBe('');
      await win.keyboard.press('Alt+B');
      await expect.poll(status, { timeout: 10_000 }).toBe(withKeys(TEXT.cut.boxPrompt, KEYMAP));
      const corner: [number, number] = [box.x + box.width - 60, box.y + box.height - 140];
      await win.mouse.move(corner[0], corner[1]);
      await win.mouse.down();
      await win.mouse.move(corner[0] + 20, corner[1] + 20, { steps: 4 });
      await win.mouse.move(corner[0] + 40, corner[1] + 40, { steps: 4 });
      await win.mouse.up();
      await expect.poll(async () => (await clip()).length, { timeout: 10_000 }).toBe(5);
      expect(await status()).toBe(withKeys(TEXT.cut.boxOn, KEYMAP));
      expect(await cutNote()).toBe(TEXT.cut.shows.withBox(TEXT.cut.shows.floor(nameOf(1))));
      // A click on empty ground first, so the selected crate's handles don't sit under the next click.
      // Under the floor cut's strip, which is over the view's top.
      await win.mouse.click(box.x + box.width / 2, box.y + 60);
      await expect.poll(selected, { timeout: 10_000 }).toBe(TEXT.status.nothingSelected);
      await win.mouse.click(...highPx);
      await nextFrame(win);
      expect(await selected()).toBe(TEXT.status.nothingSelected);
      // Ctrl+S during the cut writes what a save before it wrote.
      const cut = await saveNow();
      expect(cut.bytes.equals(uncut.bytes)).toBe(true);
      expect(cut.companion).toBe(uncut.companion);
      // Alt+B again clears the box; the floor view stays.
      await win.keyboard.press('Alt+B');
      await expect.poll(async () => (await clip()).length, { timeout: 10_000 }).toBe(1);
      expect(await status()).toBe(TEXT.cut.boxOff);
      await win.mouse.click(...highPx);
      await expect.poll(selected, { timeout: 10_000 }).toContain('Mesh');

      // View › Height Cut: the strip shows, and it replaces the floor view with one level plane; again, off.
      const menuClick = (label: string): Promise<void> =>
        app!.evaluate(({ Menu }, [view, l]) => {
          const item = Menu.getApplicationMenu()?.items.find((i) => i.label === view)?.submenu?.items.find((i) => i.label === l);
          (item!.click as () => void)();
        }, [TEXT.menu.view, label] as const);
      await menuClick(TEXT.menu.heightCut);
      await expect.poll(() => win.locator('#view .cut-strip[data-cut="height"]').isVisible(), { timeout: 10_000 }).toBe(true);
      await expect.poll(async () => (await clip()).map((c) => c.normal), { timeout: 10_000 }).toEqual([[0, 0, 1]]);
      // A height typed in the strip moves the cut (metres, the window's unit).
      await win.locator('#view [data-field="cut-height"]').fill('2');
      await win.locator('#view [data-field="cut-height"]').press('Enter');
      await expect.poll(async () => (await clip())[0]?.offset, { timeout: 10_000 }).toBeCloseTo(2 * FEET_PER_METER, 6);
      expect(await cutNote()).toBe(TEXT.cut.shows.height(formatLength(2 * FEET_PER_METER, 'm')));
      // Esc in the field puts the height back and moves nothing.
      await win.locator('#view [data-field="cut-height"]').fill('3');
      await win.locator('#view [data-field="cut-height"]').press('Escape');
      await nextFrame(win);
      expect((await clip())[0]?.offset).toBeCloseTo(2 * FEET_PER_METER, 6);
      expect(await win.locator('#view [data-field="cut-height"]').inputValue()).not.toBe('3');
      await menuClick(TEXT.menu.heightCut);
      await expect.poll(() => win.locator('#view .cut-strip[data-cut="height"]').isVisible(), { timeout: 10_000 }).toBe(false);
      expect(await clip()).toEqual([]);
      // View › Floor View: on at the floor under the view's center, and off again.
      await menuClick(TEXT.menu.floorView);
      await expect.poll(async () => (await clip()).length, { timeout: 10_000 }).toBe(1);
      await menuClick(TEXT.menu.floorView);
      await expect.poll(async () => (await clip()).length, { timeout: 10_000 }).toBe(0);
      expect(await status()).toBe(TEXT.cut.floorOff);
      expect(await cutNote()).toBe('');

      // None of it was a step.
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);
      await win.mouse.click(...highPx);
      await expect.poll(selected, { timeout: 10_000 }).not.toBe(TEXT.status.nothingSelected);
      await noStepLeft(win, app!);
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM), () => rmSync(dir, RM));
    }
  });

  it("view camera: the wheel zooms toward the corner under the pointer; Alt+double-click stands on a floor at eye height; a walk goes back on Esc, a hidden tab or a blur and stays on a left click, and goes on through the user's and Claude's steps; no undo step", async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-camera-'));
    // The window's own settings, with Claude's endpoint on, so Claude's step can land mid-walk.
    writeFileSync(join(dir, 'settings.json'), JSON.stringify({ claudeEndpoint: true }));
    const path = join(dir, 'Camera.SoH');
    // A room with a crate on its floor.
    let d = api.newDesign('spacecraft', 'Camera');
    const r = api.applyEdit(d, api.addRoom({ box: [[0, 0, 0], [20, 20, 10]] }, { name: 'Hold' }));
    d = r.design;
    const room = r.change.added!.find((id) => api.partTypeName(api.getPart(d, id)!.type) === 'Room')!;
    const withCrate = api.applyEdit(d, api.addPartOfType('Mesh', { faces: api.box([8, 8, 0.5], [12, 12, 3]) }));
    d = withCrate.design;
    const crate = withCrate.change.added![0]!;
    writeFileSync(path, api.saveDesign(d));
    // The room's floor: the highest face looking up (by its stored normals) under the floor view's cut.
    const floorZ = Math.max(...api.facesOf(d, room).flatMap((f) => f.tris.filter((t) => t.every((c) => c.normal[2]! > 0.7 && c.pos[2]! < 5)).map((t) => t[0]!.pos[2]!)));
    expect(floorZ).toBe(0);
    try {
      app = await launch({ args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])], cwd: appDir, env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH } });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const env = Object.fromEntries(Object.entries(process.env).filter((e): e is [string, string] => e[1] !== undefined));
      await expect.poll(() => existsSync(join(dir, 'mcp-endpoint.json')), { timeout: 30_000 }).toBe(true);
      for (let attempt = 0; client === null; attempt++) {
        const c = new Client({ name: 'drydock-smoke', version: '0' });
        try {
          await c.connect(new StdioClientTransport({ command: process.execPath, args: [LAUNCHER], env: { ...env, DRYDOCK_USER_DATA: dir } }));
          client = c;
        } catch (err) {
          await c.close().catch(() => undefined);
          if (attempt >= 20) throw err;
          await new Promise((r) => setTimeout(r, 500));
        }
      }
      type Cam = { eye: number[]; target: number[]; up: number[]; fovDeg: number; orthoHeight: number | null };
      /** The camera as the page drew it last (#view's data-camera). */
      const camera = async (): Promise<Cam> => JSON.parse((await win.evaluate(() => document.getElementById('view')?.dataset.camera)) ?? 'null') as Cam;
      const walking = (): Promise<boolean> => win.evaluate(() => document.getElementById('view')?.dataset.walking === '1');
      const box = (await win.locator('#view canvas').boundingBox())!;
      /** World point `p` in page pixels, through camera `c`. */
      const project = (c: Cam, p: readonly number[]): [number, number] => {
        const cam = new THREE.PerspectiveCamera(c.fovDeg, box.width / box.height, 0.01, 1e6);
        cam.position.set(c.eye[0]!, c.eye[1]!, c.eye[2]!);
        cam.up.set(c.up[0]!, c.up[1]!, c.up[2]!);
        cam.lookAt(c.target[0]!, c.target[1]!, c.target[2]!);
        cam.updateMatrixWorld(true);
        const v = new THREE.Vector3(p[0], p[1], p[2]).project(cam);
        return [box.x + ((v.x + 1) / 2) * box.width, box.y + ((1 - v.y) / 2) * box.height];
      };
      const dist = (a: readonly number[], b: readonly number[]): number => Math.hypot(...a.map((x, i) => x - b[i]!));

      // The floor view cuts the ceiling away; then the top view.
      await win.keyboard.press('PageUp');
      await expect.poll(async () => JSON.parse((await win.evaluate(() => document.getElementById('view')?.dataset.clip)) ?? '[]').length, { timeout: 10_000 }).toBe(1);
      await win.keyboard.press('7');
      await nextFrame(win);
      await nextFrame(win);

      // Zoom to mouse position (on by default): a notch over the crate's top near a corner keeps that point under the
      // pointer, and the eye comes 15% nearer to it.
      const corner = [11.5, 11.5, 3];
      const c0 = await camera();
      const px = project(c0, corner);
      await win.mouse.move(...px);
      await win.mouse.wheel(0, -100);
      await expect.poll(async () => (await camera()).eye[2], { timeout: 10_000 }).not.toBe(c0.eye[2]);
      const c1 = await camera();
      const moved = project(c1, corner);
      expect(Math.hypot(moved[0] - px[0], moved[1] - px[1])).toBeLessThan(2);
      expect(dist(c1.eye, corner) / dist(c0.eye, corner)).toBeCloseTo(0.85, 2);

      // The crate selected; Alt+double-click on the floor: the eye stands eyeHeightFt over the point, looking level,
      // and the selection stays as it was.
      const selected = (): Promise<string> => win.locator('#status-selection').innerText();
      await win.mouse.click(...project(c1, [10, 10, 3]));
      await expect.poll(selected, { timeout: 10_000 }).toContain('Mesh');
      const selection = await selected();
      const spot = [4, 4, floorZ];
      const at = project(c1, spot);
      await win.keyboard.down('Alt');
      await win.mouse.dblclick(...at);
      await win.keyboard.up('Alt');
      await expect.poll(async () => (await camera()).eye[2], { timeout: 10_000 }).toBeCloseTo(floorZ + api.DEFAULT_EYE_FT, 3);
      const stood = await camera();
      expect(Math.hypot(stood.eye[0]! - 4, stood.eye[1]! - 4)).toBeLessThan(0.05);
      expect(stood.target[2]).toBeCloseTo(stood.eye[2]!, 6);
      expect(stood.orthoHeight).toBeNull();
      expect(await selected()).toBe(selection);
      // Standing in the floor view raises the cut: on the only (top) floor it lifts, and the status bar says so.
      const clip = async (): Promise<unknown[]> => JSON.parse((await win.evaluate(() => document.getElementById('view')?.dataset.clip)) ?? '[]') as unknown[];
      const cutNote = async (): Promise<string> => ((await win.locator('#status-cut').isVisible()) ? win.locator('#status-cut').innerText() : '');
      const [floor] = api.roomFloors(d, api.EMPTY_COMPANION);
      const floorName = TEXT.cut.floorOf(floor!.names);
      await expect.poll(clip, { timeout: 10_000 }).toEqual([]);
      expect(await cutNote()).toBe(TEXT.cut.shows.raised(TEXT.cut.shows.floor(floorName)));

      /** Shift+`, then W held until the eye has moved. */
      const walkAWay = async (): Promise<Cam> => {
        const before = await camera();
        await win.keyboard.press('Shift+Backquote');
        await expect.poll(walking, { timeout: 10_000 }).toBe(true);
        await win.keyboard.down('w');
        await expect.poll(async () => dist((await camera()).eye, before.eye), { timeout: 10_000 }).toBeGreaterThan(0.5);
        await win.keyboard.up('w');
        return before;
      };
      const same = async (c: Cam): Promise<void> => {
        await expect.poll(async () => dist((await camera()).eye, c.eye), { timeout: 10_000 }).toBeLessThan(1e-6);
        expect(dist((await camera()).target, c.target)).toBeLessThan(1e-6);
      };

      // Esc: the camera as before the walk.
      const start = await walkAWay();
      await win.keyboard.press('Escape');
      await expect.poll(walking, { timeout: 10_000 }).toBe(false);
      await same(start);
      // A left click keeps the new pose.
      await walkAWay();
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect.poll(walking, { timeout: 10_000 }).toBe(false);
      await nextFrame(win);
      const kept = await camera();
      expect(dist(kept.eye, start.eye)).toBeGreaterThan(0.5);
      await nextFrame(win);
      await same(kept);
      // A step landing while walking leaves the walk going: a move made and undone before, redone (main's Edit › Redo)
      // mid-walk. The crate is still selected.
      for (const key of ['g', 'x', '1', 'Enter']) await win.keyboard.press(key);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      const beforeStep = await walkAWay();
      await app.evaluate((_e, ch) => designPages()[0]!.send(ch, 'edit.redo'), CHANNELS.command);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      expect(await walking()).toBe(true);
      await win.keyboard.down('w');
      const mid = await camera();
      await expect.poll(async () => dist((await camera()).eye, mid.eye), { timeout: 10_000 }).toBeGreaterThan(0.5);
      await win.keyboard.up('w');
      await win.keyboard.press('Escape');
      await expect.poll(walking, { timeout: 10_000 }).toBe(false);
      await same(beforeStep);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      // Claude's step landing mid-walk leaves the walk going too; the walk makes no step and writes nothing to the file.
      const onDisk = readFileSync(path);
      const beforeClaude = await walkAWay();
      const lifted = await client!.callTool({ name: 'apply_edits', arguments: { edits: [{ op: 'transformParts', args: [[crate], api.translation([0, 0, 1])] }], label: 'Lift the crate' } }, undefined, { timeout: 30_000 });
      expect((lifted as { isError?: boolean }).isError ?? false).toBe(false);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis('Lift the crate'));
      expect(await walking()).toBe(true);
      await win.keyboard.down('w');
      const midClaude = await camera();
      await expect.poll(async () => dist((await camera()).eye, midClaude.eye), { timeout: 10_000 }).toBeGreaterThan(0.5);
      await win.keyboard.up('w');
      await win.keyboard.press('Escape');
      await expect.poll(walking, { timeout: 10_000 }).toBe(false);
      await same(beforeClaude);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undoThis('Lift the crate'));
      expect(readFileSync(path).equals(onDisk)).toBe(true);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      // The tab hidden puts the camera back; so does the window losing the focus.
      await walkAWay();
      await app.evaluate((_e, ch) => designPages()[0]!.send(ch, false), CHANNELS.shown);
      await expect.poll(walking, { timeout: 10_000 }).toBe(false);
      await same(kept);
      await app.evaluate((_e, ch) => designPages()[0]!.send(ch, true), CHANNELS.shown);
      await walkAWay();
      await win.evaluate(() => window.dispatchEvent(new Event('blur')));
      await expect.poll(walking, { timeout: 10_000 }).toBe(false);
      await same(kept);

      // A walk stands too, and the cut stays raised through it; a view preset leaves the standing view and puts the set
      // cut back exactly.
      await win.keyboard.press('Shift+Backquote');
      await expect.poll(walking, { timeout: 10_000 }).toBe(true);
      expect(await clip()).toEqual([]);
      await win.keyboard.press('Escape');
      await expect.poll(walking, { timeout: 10_000 }).toBe(false);
      await win.keyboard.press('7');
      await expect.poll(clip, { timeout: 10_000 }).toEqual([{ normal: [0, 0, 1], offset: expect.closeTo(floor!.z + api.FLOOR_CUT_ABOVE_FT, 6) }]);
      expect(await cutNote()).toBe(TEXT.cut.shows.floor(floorName));

      // None of it was a step.
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('door builder: Door › Make Door from Selection on a leaf is one step with its panel, Motion Swing amends it, Claude\'s make_door closes it, and two undos leave the design as it was', async () => {
    const claudeDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-door-'));
    writeFileSync(join(claudeDir, 'settings.json'), JSON.stringify({ claudeEndpoint: true }));
    const file = join(claudeDir, 'Door.SoH');
    const W = 38 / 12;
    const H = 80 / 12;
    // Bridge and Hold 1.5 ft apart, the opening cut between them by addDoorBetween and its door, helpers and lining
    // deleted (a pocket), a Mesh leaf in it, and a second leaf in a second opening for Claude.
    let d = api.applyEdits(api.newDesign('spacecraft', 'Door'), [
      api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }),
      api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Hold' }),
    ]).design;
    const roomOf = (g: string): number => d.parts.find((p) => api.partTypeName(p.type) === 'Room' && p.header.group === g)!.id;
    for (const y of [2, 10]) d = api.applyEdits(d, [api.addDoorBetween(roomOf('Bridge'), roomOf('Hold'), { center: [20.75, y + W / 2, 4] })]).design;
    const strip = d.parts.filter((p) => api.partTypeName(p.type) === 'Door' || api.partTypeName(p.type) === 'Mesh').map((p) => p.id);
    const tied = d.parts.filter((p) => strip.includes(api.readSettings(p).assoc_part as number)).map((p) => p.id);
    d = api.applyEdits(d, [...tied, ...strip].map((id) => api.deletePart(id))).design;
    const leafAt = (y: number): number => {
      const r = api.applyEdit(d, api.addPartOfType('Mesh', { faces: api.box([20.5, y, 0], [21, y + W, H]) }));
      d = r.design;
      return r.change.added![0]!;
    };
    const leaf = leafAt(2);
    const other = leafAt(10);
    writeFileSync(file, api.saveDesign(d));
    const before = Buffer.from(api.saveDesign(d));
    const saved = (): api.Design => api.loadDesign(readFileSync(file));
    const doorsIn = (x: api.Design): number[] => x.parts.filter((p) => api.partTypeName(p.type) === 'Door').map((p) => p.id);
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: claudeDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const env = Object.fromEntries(Object.entries(process.env).filter((e): e is [string, string] => e[1] !== undefined));
      await expect.poll(() => existsSync(join(claudeDir, 'mcp-endpoint.json')), { timeout: 30_000 }).toBe(true);
      for (let attempt = 0; client === null; attempt++) {
        const c = new Client({ name: 'drydock-smoke', version: '0' });
        try {
          await c.connect(new StdioClientTransport({ command: process.execPath, args: [LAUNCHER], env: { ...env, DRYDOCK_USER_DATA: claudeDir } }));
          client = c;
        } catch (err) {
          await c.close().catch(() => undefined);
          if (attempt >= 20) throw err;
          await new Promise((r) => setTimeout(r, 500));
        }
      }
      const call = (name: string, args: Record<string, unknown> = {}) => client!.callTool({ name, arguments: args }, undefined, { timeout: 30_000 });
      /** Clicks the app menu's item at `path` as a person would: 'clicked', or 'grayed' or 'none' and nothing done. */
      const menuClick = (path: readonly string[]): Promise<string> =>
        app!.evaluate(({ Menu }, path) => {
          let items = Menu.getApplicationMenu()?.items ?? [];
          let item: Electron.MenuItem | undefined;
          for (const label of path) {
            item = items.find((i) => i.label === label);
            items = item?.submenu?.items ?? [];
          }
          if (!item) return 'none';
          if (!item.enabled) return 'grayed';
          (item.click as () => void)();
          return 'clicked';
        }, path);
      const panel = win.locator('#model-right [data-panel="door"]');
      const make = [TEXT.menu.movingParts, TEXT.actions['door.make']] as const;
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner .ol-row').count(), { timeout: 30_000 }).toBeGreaterThan(0);
      // Nothing selected: the item is grayed.
      await expect.poll(() => menuClick(make), { timeout: 10_000 }).toBe('grayed');

      // The leaf selected: Make Door is one step "Make Door", one door, the leaf gone, the panel open with the door selected.
      await win.locator(`#outliner .ol-row[data-part="${leaf}"]`).click();
      await expect.poll(() => menuClick(make), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.door.makeStep));
      await expect.poll(() => panel.locator('.tool-title').textContent(), { timeout: 10_000 }).toBe(TEXT.door.makeTitle);
      // Once the opening is read and the door made: the rows take input, and the door's check lines replace the reading line.
      const lines = win.locator('#model-right .door-lines');
      await expect.poll(() => lines.locator('[data-role="door-problem"]').count(), { timeout: 30_000 }).toBeGreaterThan(0);
      expect(await lines.locator('[data-role="reading"]').count()).toBe(0);
      await expect.poll(() => panel.locator('select[data-path="front"]').isDisabled(), { timeout: 10_000 }).toBe(false);
      await win.keyboard.press('Control+S');
      await expect.poll(() => doorsIn(saved()).length, { timeout: 10_000 }).toBe(1);
      const door = doorsIn(saved())[0]!;
      expect(saved().parts.filter((p) => api.partTypeName(p.type) === 'Mesh').map((p) => p.id)).toEqual([other]);
      await expect.poll(() => win.locator('#outliner .ol-row.selected').getAttribute('data-part'), { timeout: 10_000 }).toBe(String(door));
      // The door selected: Make is grayed again.
      await expect.poll(() => menuClick(make), { timeout: 10_000 }).toBe('grayed');
      const companionOf = (): api.Companion => api.readCompanion(textInside(file)!).companion;
      expect(api.doorRecordOf(companionOf(), door)!.motion?.kind).toBe('slide');

      // Motion Swing: still the one step, the door's record a swing, the Swing rows shown.
      await panel.locator('.seg[data-path="kind"] button', { hasText: TEXT.door.motions.swing }).click();
      await expect.poll(() => panel.locator('[data-path="hinge"]').count(), { timeout: 10_000 }).toBeGreaterThan(0);
      expect(await panel.locator('[data-path="direction"]').count()).toBe(0);
      await win.keyboard.press('Control+S');
      await expect.poll(() => api.doorRecordOf(companionOf(), door)?.motion?.kind, { timeout: 10_000 }).toBe('swing');
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undoThis(TEXT.door.makeStep));
      expect(doorsIn(saved())).toEqual([door]);
      expect(await panel.count()).toBe(1);

      // Claude's make_door on the other leaf closes the panel.
      const r = await call('make_door', { ids: [other] });
      expect(r.isError, textOf(r)).toBeFalsy();
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);

      // Two undos: Claude's door, then the panel's; the design as it was.
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.door.makeStep));
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      await win.keyboard.press('Control+S');
      await expect.poll(() => contents(api.saveDesign(saved())).equals(contents(before)), { timeout: 10_000 }).toBe(true);
      // The leaf is back; a keyed move and its undo prove no step is still on its way.
      await win.locator(`#outliner .ol-row[data-part="${leaf}"]`).click();
      await noStepLeft(win, app);
    } finally {
      await cleanUp(killApp, () => rmSync(claudeDir, RM));
    }
  });

  it('props: make a prop', async () => {
    // A project with no library: File › Prop Library › Open Prop Library offers to make one (the question answered
    // Create by a stub), which opens in a tab of its own; a box added there, Object › Prop › Make Prop from Selection is
    // one step "Make Prop" with its panel, a new name amends it, and one undo takes the prop away.
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-props-settings-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-props-'));
    writeFileSync(join(settingsDir, 'settings.json'), JSON.stringify({ units: 'm', recentProjects: [project], lastProject: project, claudeEndpoint: false }));
    const libFile = join(project, 'Props.SoH');
    const libraryIn = (): api.PropLibrary | null => api.libraryOf(api.readCompanion(textInside(libFile)!).companion);
    try {
      app = await launch({
        args: ['.', ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const first = await designPage(app);
      await expect.poll(() => first.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const menuClick = (path: readonly string[]): Promise<string> =>
        app!.evaluate(({ Menu }, path) => {
          let items = Menu.getApplicationMenu()?.items ?? [];
          let item: Electron.MenuItem | undefined;
          for (const label of path) {
            item = items.find((i) => i.label === label);
            items = item?.submenu?.items ?? [];
          }
          if (!item) return 'none';
          if (!item.enabled) return 'grayed';
          (item.click as () => void)();
          return 'clicked';
        }, path);
      await app.evaluate(() => {
        const g = globalThis as { asked?: string[] };
        g.asked = [];
        (globalThis as Answering).answerQuestion = (opts: { message?: string }) => {
          g.asked!.push(opts.message ?? '');
          return 0;
        };
      });
      // The page knows its project once the project list has read it: then the item opens the library.
      await expect.poll(() => menuClick([TEXT.menu.file, TEXT.menu.propLibrary, TEXT.actions['library.open']]), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => existsSync(libFile), { timeout: 10_000 }).toBe(true);
      expect(await app.evaluate(() => (globalThis as { asked?: string[] }).asked)).toEqual([TEXT.props.createAsk(basename(project))]);
      const win = await designPage(app, 1);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();

      // Nothing selected in the library: Make Prop is grayed. A box added is selected, and Make Prop makes it a prop.
      const make = [TEXT.menu.object, TEXT.menu.prop, TEXT.actions['prop.make']] as const;
      await expect.poll(() => menuClick(make), { timeout: 10_000 }).toBe('grayed');
      await expect.poll(() => menuClick([TEXT.menu.add, TEXT.actions['add.box']]), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => undoLabelOf(app!, 1), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.add.label(TEXT.add.box)));
      await expect.poll(() => win.locator('#outliner .ol-row.selected').count(), { timeout: 10_000 }).toBe(1);
      await expect.poll(() => menuClick(make), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => undoLabelOf(app!, 1), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.props.makeTitle));
      const panel = win.locator('#model-right [data-panel="make-prop"]');
      await expect.poll(() => panel.locator('.tool-title').textContent(), { timeout: 10_000 }).toBe(TEXT.props.makeTitle);
      expect(await panel.locator('input[data-path="name"]').inputValue()).toBe(TEXT.props.defaultName(1));

      // A name typed amends the step: still "Make Prop", the saved library holds one prop of that name.
      const box = Number(await win.locator('#outliner .ol-row.selected').getAttribute('data-part'));
      await panel.locator('input[data-path="name"]').fill('Crate');
      await panel.locator('input[data-path="name"]').press('Enter');
      await win.keyboard.press('Control+S');
      await expect.poll(() => Object.values(libraryIn()?.props ?? {}).map((p) => p.name), { timeout: 10_000 }).toEqual(['Crate']);
      expect(Object.values(Object.values(libraryIn()!.props)[0]!.members)).toEqual([box]);
      expect(await undoLabelOf(app!, 1)).toBe(TEXT.menu.undoThis(TEXT.props.makeTitle));

      // One undo takes the prop away whole and closes the panel; the box stays.
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!, 1), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.add.label(TEXT.add.box)));
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      await win.keyboard.press('Control+S');
      await expect.poll(() => libraryIn()?.props, { timeout: 10_000 }).toEqual({});
      await noStepLeft(win, app, 1, TEXT.menu.undoThis(TEXT.add.label(TEXT.add.box)));
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM), () => rmSync(project, RM));
    }
  });

  it('props: add a prop', async () => {
    // A project whose Props.SoH holds one prop (a table of two boxes), opened in a blank design: Add › Prop places it at
    // the 3D cursor as one step "Place Prop" with its panel, Linked; Appended amends the same step to "Append Prop", and
    // one undo takes it away. In the library's own tab Add › Prop is grayed, as props don't go inside props.
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-addprop-settings-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-addprop-'));
    writeFileSync(join(settingsDir, 'settings.json'), JSON.stringify({ units: 'm', recentProjects: [project], lastProject: project, claudeEndpoint: false }));
    const libFile = join(project, 'Props.SoH');
    const lib = new api.DesignDocument(
      api.applyEdits(api.newDesign('spacecraft', 'Props'), [
        api.addPartOfType('Mesh', { faces: api.box([0, 0, 2.5], [4, 2, 3]) }),
        api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.3, 0.3, 2.5]) }),
      ]).design as never,
      { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-smoke', next: 1, props: {} } } } as never,
    );
    lib.apply(api.commandOfCompanionEdit(api.makeProp('Table', (lib.design as unknown as api.Design).parts.map((p) => p.id))) as never);
    writeFileSync(libFile, api.saveDesign(lib.design as unknown as api.Design));
    writeFileSync(api.companionPathOf(libFile), api.writeCompanion(lib.companion as unknown as api.Companion));
    try {
      app = await launch({
        args: ['.', ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      const menuClick = (path: readonly string[]): Promise<string> =>
        app!.evaluate(({ Menu }, path) => {
          let items = Menu.getApplicationMenu()?.items ?? [];
          let item: Electron.MenuItem | undefined;
          for (const label of path) {
            item = items.find((i) => i.label === label);
            items = item?.submenu?.items ?? [];
          }
          if (!item) return 'none';
          if (!item.enabled) return 'grayed';
          (item.click as () => void)();
          return 'clicked';
        }, path);
      const addProp = [TEXT.menu.add, TEXT.actions['add.prop']] as const;
      await expect.poll(() => menuClick(addProp), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.props.place));
      const panel = win.locator('#model-right [data-panel="prop"]');
      await expect.poll(() => panel.locator('.tool-title').textContent(), { timeout: 10_000 }).toBe(TEXT.add.prop);
      expect(await panel.locator('select[data-path="prop"]').inputValue()).toBe('prop-1');
      // Its two parts are selected.
      await expect.poll(() => win.locator('#outliner .ol-row.selected').count(), { timeout: 10_000 }).toBe(2);
      // Both rows carry the link mark, as placed linked parts do.
      await expect.poll(() => win.locator('#outliner .ol-row .ol-mark.link').count(), { timeout: 10_000 }).toBe(2);
      // Appended amends the one step.
      await panel.locator('.seg[data-path="link"] button', { hasText: TEXT.props.appended }).click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.props.append));
      await expect.poll(() => panel.locator('.seg[data-path="link"] button.on').textContent(), { timeout: 10_000 }).toBe(TEXT.props.appended);
      // Appended parts follow nothing, so the marks go.
      await expect.poll(() => win.locator('#outliner .ol-row .ol-mark.link').count(), { timeout: 10_000 }).toBe(0);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      await expect.poll(() => panel.count(), { timeout: 10_000 }).toBe(0);
      await expect.poll(() => win.locator('#outliner .ol-row').count(), { timeout: 10_000 }).toBe(0);
      // No placement is still on its way: a box added and moved, the move undone, leaves Add Box on top.
      await expect.poll(() => menuClick([TEXT.menu.add, TEXT.actions['add.box']]), { timeout: 10_000 }).toBe('clicked');
      const addBox = TEXT.menu.undoThis(TEXT.add.label(TEXT.add.box));
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(addBox);
      // The Undo item follows the worker's state, which can reach main before the page has its answer and selects the
      // new box (model-workspace.ts, the Add panel's took): G with nothing selected moves nothing, and the X after it
      // would delete the box. So the box is selected first.
      await expect.poll(() => win.locator('#outliner .ol-row.selected').count(), { timeout: 10_000 }).toBe(1);
      await noStepLeft(win, app, 0, addBox);
      // The library in its own tab: Add › Prop opens its panel there, which offers to make a prop, and places nothing. Furniture is grayed.
      await expect.poll(() => menuClick([TEXT.menu.file, TEXT.menu.propLibrary, TEXT.actions['library.open']]), { timeout: 10_000 }).toBe('clicked');
      const libWin = await designPage(app, 1);
      await expect.poll(() => libWin.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await libWin.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => menuClick([TEXT.menu.add, TEXT.actions['add.furniture']]), { timeout: 10_000 }).toBe('grayed');
      const before = await undoLabelOf(app, 1);
      const rows = await libWin.locator('#outliner .ol-row').count();
      expect(await menuClick(addProp)).toBe('clicked');
      await expect.poll(() => libWin.locator('#model-right [data-panel="prop"]').count(), { timeout: 10_000 }).toBe(1);
      expect([await undoLabelOf(app, 1), await libWin.locator('#outliner .ol-row').count()]).toEqual([before, rows]);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM), () => rmSync(project, RM));
    }
  });

  it('props: copy from the library', async () => {
    // A project with a design and a Props.SoH holding one prop (a table of two boxes). In the library's tab, the whole
    // prop copied (A, Ctrl+C); in the design's tab Ctrl+V pastes it as one step "Paste 2 parts", linked: the saved
    // companion holds one placed prop from Props.SoH. Ctrl+Shift+V pastes it again as plain parts: still one placed prop.
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-copyprop-settings-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-copyprop-'));
    writeFileSync(join(settingsDir, 'settings.json'), JSON.stringify({ units: 'm', recentProjects: [project], lastProject: project, claudeEndpoint: false }));
    const libFile = join(project, 'Props.SoH');
    const lib = new api.DesignDocument(
      api.applyEdits(api.newDesign('spacecraft', 'Props'), [
        api.addPartOfType('Mesh', { faces: api.box([0, 0, 2.5], [4, 2, 3]) }),
        api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.3, 0.3, 2.5]) }),
      ]).design as never,
      { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-smoke', next: 1, props: {} } } } as never,
    );
    lib.apply(api.commandOfCompanionEdit(api.makeProp('Table', (lib.design as unknown as api.Design).parts.map((p) => p.id))) as never);
    writeFileSync(libFile, api.saveDesign(lib.design as unknown as api.Design));
    writeFileSync(api.companionPathOf(libFile), api.writeCompanion(lib.companion as unknown as api.Companion));
    const path = join(project, 'Ship.SoH');
    writeFileSync(path, api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Ship'), api.addPartOfType('Hull', { faces: api.box([30, 30, 0], [32, 32, 2]) })).design));
    /** The design as saved: its part count and its placed props. */
    const saved = (): { parts: number; placed: string[]; refs: string[] } => {
      const text = textInside(path), c = text === null ? api.EMPTY_COMPANION : api.readCompanion(text).companion;
      const placed = api.placedPropsOf(c);
      return { parts: api.loadDesign(readFileSync(path)).parts.length, placed: Object.values(placed.placed).map((p) => p.prop), refs: Object.values(placed.libraries).map((l) => l.path) };
    };
    const saveNow = async (win: Page): Promise<void> => {
      utimesSync(path, new Date(2001, 0, 1), new Date(2001, 0, 1));
      const before = statSync(path).mtimeMs;
      await win.keyboard.press('Control+S');
      await expect.poll(() => statSync(path).mtimeMs, { timeout: 10_000 }).not.toBe(before);
    };
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      const menuClick = (path: readonly string[]): Promise<string> =>
        app!.evaluate(({ Menu }, path) => {
          let items = Menu.getApplicationMenu()?.items ?? [];
          let item: Electron.MenuItem | undefined;
          for (const label of path) {
            item = items.find((i) => i.label === label);
            items = item?.submenu?.items ?? [];
          }
          if (!item) return 'none';
          if (!item.enabled) return 'grayed';
          (item.click as () => void)();
          return 'clicked';
        }, path);
      const statusOf = (p: Page): Promise<string> => p.evaluate(() => document.getElementById('status-message')?.innerText ?? '');
      // The library in its own tab: the whole prop selected and copied.
      await expect.poll(() => menuClick([TEXT.menu.file, TEXT.menu.propLibrary, TEXT.actions['library.open']]), { timeout: 10_000 }).toBe('clicked');
      const libWin = await designPage(app, 1);
      await expect.poll(() => libWin.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await libWin.locator('#tabs button[data-id="model"]').click();
      await libWin.keyboard.press('KeyA');
      await expect.poll(() => libWin.locator('#outliner .ol-row.selected').count(), { timeout: 10_000 }).toBe(2);
      await libWin.keyboard.press('Control+C');
      await expect.poll(() => statusOf(libWin), { timeout: 10_000 }).toBe(TEXT.clip.copied(2));
      // Back in the design's tab: Ctrl+V pastes the prop linked.
      const strip = app.windows().filter((w) => w.url().endsWith('shell.html')).at(-1)!;
      await strip.locator('#strip .tab').nth(0).click();
      // Edit › Paste is on once main holds the clip.
      const pasteOn = (): Promise<boolean> =>
        app!.evaluate(({ Menu }, [edit, paste]) => Menu.getApplicationMenu()?.items.find((i) => i.label === edit)?.submenu?.items.find((i) => i.label === paste)?.enabled === true, [TEXT.menu.edit, TEXT.menu.paste] as const);
      await expect.poll(pasteOn, { timeout: 10_000 }).toBe(true);
      await win.keyboard.press('Control+V');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.clip.step(2)));
      await expect.poll(() => win.locator('#outliner .ol-row.selected').count(), { timeout: 10_000 }).toBe(2);
      // The pasted parts show the link mark; the design's own Hull part doesn't.
      await expect.poll(() => win.locator('#outliner .ol-row .ol-mark.link').count(), { timeout: 10_000 }).toBe(2);
      await saveNow(win);
      await expect.poll(saved, { timeout: 10_000 }).toEqual({ parts: 3, placed: ['prop-1'], refs: ['Props.SoH'] });
      // Ctrl+Shift+V: the same clip as plain parts, no second placed prop.
      await win.keyboard.press('Control+Shift+V');
      await expect.poll(() => win.locator('#outliner .ol-row').count(), { timeout: 10_000 }).toBe(5);
      expect(await win.locator('#outliner .ol-row .ol-mark.link').count()).toBe(2);
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undoThis(TEXT.clip.step(2)));
      await saveNow(win);
      await expect.poll(saved, { timeout: 10_000 }).toEqual({ parts: 5, placed: ['prop-1'], refs: ['Props.SoH'] });
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM), () => rmSync(project, RM));
    }
  });

  it('props: overrides', async () => {
    // A design holding a table placed linked from Props.SoH, one leg painted there. With the table selected, Object ›
    // Prop › Revert Overrides is on (the leg's paint is an override, so its row shows the override dot): it runs as
    // one step "Revert Overrides", the dot goes, and it grays, nothing left to revert. Make Local is one step "Make Local", after
    // which it grays too, as no part is in a placed prop; the saved companion places nothing.
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-overrides-settings-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-overrides-'));
    writeFileSync(join(settingsDir, 'settings.json'), JSON.stringify({ units: 'm', recentProjects: [project], lastProject: project, claudeEndpoint: false }));
    const lib = new api.DesignDocument(
      api.applyEdits(api.newDesign('spacecraft', 'Props'), [
        api.addPartOfType('Mesh', { faces: api.box([0, 0, 2.5], [4, 2, 3]) }),
        api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.3, 0.3, 2.5]) }),
      ]).design as never,
      { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-smoke', next: 1, props: {} } } } as never,
    );
    lib.apply(api.commandOfCompanionEdit(api.makeProp('Table', (lib.design as unknown as api.Design).parts.map((p) => p.id))) as never);
    const input = { design: lib.design as unknown as api.Design, companion: lib.companion as unknown as api.Companion, path: 'Props.SoH' };
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
    doc.apply(api.commandOf(api.placeProps(input, [{ prop: Object.keys(api.libraryOf(input.companion)!.props)[0]!, matrix: api.translation([0, 10, 0]), roomGroup: null }])) as never);
    const leg = (doc.design as unknown as api.Design).parts[1]!.id;
    doc.apply(api.commandOf(api.setFaceAttributes(leg, [0], { selfIllumination: 1 })) as never);
    expect([...api.propOverrides(doc.design as never, doc.companion as never).keys()]).toEqual([leg]);
    const path = join(project, 'Ship.SoH');
    writeFileSync(path, api.saveDesign(doc.design as unknown as api.Design));
    writeFileSync(api.companionPathOf(path), api.writeCompanion(doc.companion as unknown as api.Companion));
    const placedSaved = (): number => {
      const text = textInside(path);
      return text === null ? 0 : Object.keys(api.placedPropsOf(api.readCompanion(text).companion).placed).length;
    };
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      const menuClick = (path: readonly string[]): Promise<string> =>
        app!.evaluate(({ Menu }, path) => {
          let items = Menu.getApplicationMenu()?.items ?? [];
          let item: Electron.MenuItem | undefined;
          for (const label of path) {
            item = items.find((i) => i.label === label);
            items = item?.submenu?.items ?? [];
          }
          if (!item) return 'none';
          if (!item.enabled) return 'grayed';
          (item.click as () => void)();
          return 'clicked';
        }, path);
      const revert = [TEXT.menu.object, TEXT.menu.prop, TEXT.actions['prop.revert']] as const;
      const local = [TEXT.menu.object, TEXT.menu.prop, TEXT.actions['prop.makeLocal']] as const;
      // Nothing selected: both grayed. The whole table selected: Revert runs, as one step.
      await expect.poll(() => menuClick(revert), { timeout: 10_000 }).toBe('grayed');
      await win.keyboard.press('KeyA');
      await expect.poll(() => win.locator('#outliner .ol-row.selected').count(), { timeout: 10_000 }).toBe(2);
      // The painted leg's row has the override dot, the other row has none.
      await expect.poll(() => win.locator('#outliner .ol-row .ol-mark.override').count(), { timeout: 10_000 }).toBe(1);
      await expect.poll(() => menuClick(revert), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.actions['prop.revert']));
      // Nothing left to revert: grayed, and the dot is gone while the link marks stay.
      await expect.poll(() => menuClick(revert), { timeout: 10_000 }).toBe('grayed');
      await expect.poll(() => win.locator('#outliner .ol-row .ol-mark.override').count(), { timeout: 10_000 }).toBe(0);
      expect(await win.locator('#outliner .ol-row .ol-mark.link').count()).toBe(2);
      // Make Local: one step, and then nothing is placed.
      await expect.poll(() => menuClick(local), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.actions['prop.makeLocal']));
      await expect.poll(() => menuClick(local), { timeout: 10_000 }).toBe('grayed');
      expect(await win.locator('#outliner .ol-row').count()).toBe(2);
      utimesSync(path, new Date(2001, 0, 1), new Date(2001, 0, 1));
      const before = statSync(path).mtimeMs;
      await win.keyboard.press('Control+S');
      await expect.poll(() => statSync(path).mtimeMs, { timeout: 10_000 }).not.toBe(before);
      await expect.poll(placedSaved, { timeout: 10_000 }).toBe(0);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM), () => rmSync(project, RM));
    }
  });

  it('props: library save updates every tab', async () => {
    // A project whose Props.SoH holds a table (a top and a leg), and two designs, A and B, each with the table placed
    // linked. A opens first: its library unchanged, nothing to update. The library opens in a tab of A's window (A's tab
    // hidden then), B in a second window. In the library, the leg moved and saved: A and B each get one step "Update
    // Props", the hidden tab too, and A's note waits until its tab is shown again.
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-libsave-settings-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-libsave-'));
    writeFileSync(join(settingsDir, 'settings.json'), JSON.stringify({ units: 'm', recentProjects: [project], lastProject: project, claudeEndpoint: false }));
    const libFile = join(project, 'Props.SoH');
    const lib = new api.DesignDocument(
      api.applyEdits(api.newDesign('spacecraft', 'Props'), [
        api.addPartOfType('Mesh', { faces: api.box([0, 0, 2.5], [4, 2, 3]) }),
        api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.3, 0.3, 2.5]) }),
      ]).design as never,
      { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-smoke', next: 1, props: {} } } } as never,
    );
    const [, leg] = (lib.design as unknown as api.Design).parts.map((p) => p.id) as [number, number];
    lib.apply(api.commandOfCompanionEdit(api.makeProp('Table', (lib.design as unknown as api.Design).parts.map((p) => p.id))) as never);
    writeFileSync(libFile, api.saveDesign(lib.design as unknown as api.Design));
    writeFileSync(api.companionPathOf(libFile), api.writeCompanion(lib.companion as unknown as api.Companion));
    const input = { design: lib.design as unknown as api.Design, companion: lib.companion as unknown as api.Companion, path: 'Props.SoH' };
    const placedIn = (name: string): string => {
      const doc = new api.DesignDocument(api.newDesign('spacecraft', name) as never);
      doc.apply(api.commandOf(api.placeProps(input, [{ prop: Object.keys(api.libraryOf(input.companion)!.props)[0]!, matrix: api.translation([0, 10, 0]), roomGroup: null }])) as never);
      const file = join(project, `${name}.SoH`);
      writeFileSync(file, api.saveDesign(doc.design as unknown as api.Design));
      writeFileSync(api.companionPathOf(file), api.writeCompanion(doc.companion as unknown as api.Companion));
      return file;
    };
    const fileA = placedIn('A');
    const fileB = placedIn('B');
    try {
      app = await launch({
        args: ['.', fileA, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const winA = await designPage(app);
      await expect.poll(() => winA.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const menuClick = (path: readonly string[]): Promise<string> =>
        app!.evaluate(({ Menu }, path) => {
          let items = Menu.getApplicationMenu()?.items ?? [];
          let item: Electron.MenuItem | undefined;
          for (const label of path) {
            item = items.find((i) => i.label === label);
            items = item?.submenu?.items ?? [];
          }
          if (!item) return 'none';
          if (!item.enabled) return 'grayed';
          (item.click as () => void)();
          return 'clicked';
        }, path);
      const statusOf = (p: Page): Promise<string> => p.evaluate(() => document.getElementById('status-message')?.innerText ?? '');
      // The library in its own tab of A's window: A's tab is hidden now.
      await expect.poll(() => menuClick([TEXT.menu.file, TEXT.menu.propLibrary, TEXT.actions['library.open']]), { timeout: 10_000 }).toBe('clicked');
      const libWin = await designPage(app, 1);
      await expect.poll(() => libWin.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await expect.poll(() => winA.evaluate(() => document.body.dataset.shown), { timeout: 10_000 }).toBe('false');
      // A opened with its library as placed: no step.
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      // B in a second window.
      await libWin.evaluate((p) => window.drydock.openInNewWindow(p), fileB);
      const winB = await designPage(app, 2);
      await expect.poll(() => winB.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      expect(await undoLabelOf(app, 2)).toBe(TEXT.menu.undo);
      // In the library, the leg moved (not the whole table) and saved.
      await libWin.bringToFront();
      await libWin.locator('#tabs button[data-id="model"]').click();
      await libWin.locator(`#outliner .ol-row[data-part="${leg}"]`).click();
      await expect.poll(() => libWin.locator('#outliner .ol-row.selected').count(), { timeout: 10_000 }).toBe(1);
      for (const k of ['g', 'x', '1', 'Enter']) await libWin.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!, 1), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));
      utimesSync(libFile, new Date(2001, 0, 1), new Date(2001, 0, 1));
      const before = statSync(libFile).mtimeMs;
      await libWin.keyboard.press('Control+S');
      await expect.poll(() => statSync(libFile).mtimeMs, { timeout: 10_000 }).not.toBe(before);
      // Both designs take the update as one step each: B in the other window, and A in its hidden tab.
      const update = TEXT.menu.undoThis(TEXT.props.updateStep);
      await expect.poll(() => undoLabelOf(app!, 2), { timeout: 20_000 }).toBe(update);
      await expect.poll(() => undoLabelOf(app!, 0), { timeout: 20_000 }).toBe(update);
      await expect.poll(() => statusOf(winB), { timeout: 10_000 }).toContain('"Table"');
      // A's tab shown again: its note, held while hidden, is in its status line.
      const shells = app.windows().filter((w) => w.url().endsWith('shell.html'));
      let stripA: Page | undefined;
      for (const sh of shells) if ((await sh.locator('#strip .tab').count()) === 2) stripA = sh;
      await stripA!.locator('#strip .tab').nth(0).click();
      await expect.poll(() => winA.evaluate(() => document.body.dataset.shown), { timeout: 10_000 }).toBe('true');
      await expect.poll(() => statusOf(winA), { timeout: 10_000 }).toContain('"Table"');
      expect(await statusOf(winA)).toContain(TEXT.props.saveToKeep);
      // Each update is one step: one undo leaves A as opened.
      await winA.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!, 0), { timeout: 10_000 }).toBe(TEXT.menu.undo);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM), () => rmSync(project, RM));
    }
  });

  it('props: marks follow the library', async () => {
    // A design with a table placed linked from the project's Props.SoH. A leg selected: the status bar says the prop is
    // up to date. With the library file gone and File › Prop Library › Reload Library run, the status bar for the
    // still-selected leg says the library is missing, and the Outliner rows carry the warning mark. The library's own
    // tab shows the prop's name after each member's label.
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-marks-settings-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-marks-'));
    writeFileSync(join(settingsDir, 'settings.json'), JSON.stringify({ units: 'm', recentProjects: [project], lastProject: project, claudeEndpoint: false }));
    const lib = new api.DesignDocument(
      api.applyEdits(api.newDesign('spacecraft', 'Props'), [
        api.addPartOfType('Mesh', { faces: api.box([0, 0, 2.5], [4, 2, 3]) }),
        api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.3, 0.3, 2.5]) }),
      ]).design as never,
      { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-smoke', next: 1, props: {} } } } as never,
    );
    lib.apply(api.commandOfCompanionEdit(api.makeProp('Table', (lib.design as unknown as api.Design).parts.map((p) => p.id))) as never);
    const libFile = join(project, 'Props.SoH');
    writeFileSync(libFile, api.saveDesign(lib.design as unknown as api.Design));
    writeFileSync(api.companionPathOf(libFile), api.writeCompanion(lib.companion as unknown as api.Companion));
    const input = { design: lib.design as unknown as api.Design, companion: lib.companion as unknown as api.Companion, path: 'Props.SoH' };
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
    doc.apply(api.commandOf(api.placeProps(input, [{ prop: Object.keys(api.libraryOf(input.companion)!.props)[0]!, matrix: api.translation([0, 10, 0]), roomGroup: null }])) as never);
    const path = join(project, 'Ship.SoH');
    writeFileSync(path, api.saveDesign(doc.design as unknown as api.Design));
    writeFileSync(api.companionPathOf(path), api.writeCompanion(doc.companion as unknown as api.Companion));
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      const menuClick = (path: readonly string[]): Promise<string> =>
        app!.evaluate(({ Menu }, path) => {
          let items = Menu.getApplicationMenu()?.items ?? [];
          let item: Electron.MenuItem | undefined;
          for (const label of path) {
            item = items.find((i) => i.label === label);
            items = item?.submenu?.items ?? [];
          }
          if (!item) return 'none';
          if (!item.enabled) return 'grayed';
          (item.click as () => void)();
          return 'clicked';
        }, path);
      const selected = (): Promise<string> => win.evaluate(() => document.getElementById('status-selection')?.innerText ?? '');
      // The library is there: the leg's row has a link mark and no warning, and the status bar has the piece's name alone, as all is well.
      await expect.poll(() => win.locator('#outliner .ol-row .ol-mark.link').count(), { timeout: 10_000 }).toBe(2);
      await win.locator('#outliner .ol-row').nth(1).click();
      await expect.poll(selected, { timeout: 10_000 }).toBe(await win.locator('#outliner .ol-row .ol-name').nth(1).innerText());
      expect(await win.locator('#outliner .ol-row .ol-mark.warn').count()).toBe(0);
      // The file goes and Reload Library runs: the same selection now says the library is missing.
      rmSync(libFile);
      await expect.poll(() => menuClick([TEXT.menu.file, TEXT.menu.propLibrary, TEXT.actions['library.reload']]), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(selected, { timeout: 10_000 }).toContain(TEXT.placedStatus.missing);
      await expect.poll(() => win.locator('#outliner .ol-row .ol-mark.warn').count(), { timeout: 10_000 }).toBe(2);
      // The warning mark has a short name, and the long tooltip stays in the title.
      const warn = win.locator('#outliner .ol-row .ol-mark.warn').first();
      expect(await warn.getAttribute('role')).toBe('img');
      expect(await warn.getAttribute('aria-label')).toBe(TEXT.outliner.prop.warnName);
      expect(await warn.getAttribute('title')).toBe(TEXT.outliner.prop.missing);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM), () => rmSync(project, RM));
    }
  });

  it('props: the library tab names each member prop', async () => {
    // The library's own tab: each part of the Table prop shows the prop's name after its label.
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-member-settings-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-member-'));
    writeFileSync(join(settingsDir, 'settings.json'), JSON.stringify({ units: 'm', recentProjects: [project], lastProject: project, claudeEndpoint: false }));
    const lib = new api.DesignDocument(
      api.applyEdits(api.newDesign('spacecraft', 'Props'), [
        api.addPartOfType('Mesh', { faces: api.box([0, 0, 2.5], [4, 2, 3]) }),
        api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.3, 0.3, 2.5]) }),
      ]).design as never,
      { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-smoke', next: 1, props: {} } } } as never,
    );
    lib.apply(api.commandOfCompanionEdit(api.makeProp('Table', (lib.design as unknown as api.Design).parts.map((p) => p.id))) as never);
    const libFile = join(project, 'Props.SoH');
    writeFileSync(libFile, api.saveDesign(lib.design as unknown as api.Design));
    writeFileSync(api.companionPathOf(libFile), api.writeCompanion(lib.companion as unknown as api.Companion));
    try {
      app = await launch({
        args: ['.', ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await expect
        .poll(
          () =>
            app!.evaluate(({ Menu }, path) => {
              let items = Menu.getApplicationMenu()?.items ?? [];
              let item: Electron.MenuItem | undefined;
              for (const label of path) {
                item = items.find((i) => i.label === label);
                items = item?.submenu?.items ?? [];
              }
              if (!item?.enabled) return 'no';
              (item.click as () => void)();
              return 'clicked';
            }, [TEXT.menu.file, TEXT.menu.propLibrary, TEXT.actions['library.open']]),
          { timeout: 10_000 },
        )
        .toBe('clicked');
      const libWin = await designPage(app, 1);
      await expect.poll(() => libWin.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await libWin.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => libWin.locator('#outliner .ol-row .ol-mark.prop').allTextContents(), { timeout: 10_000 }).toEqual(['Table', 'Table']);
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM), () => rmSync(project, RM));
    }
  });

  it('props: missing and relocate', async () => {
    // A design placing a table from Props.SoH, the library renamed to Moved.SoH on disk before the design opens: the
    // status line says the library is missing and File › Prop Library › Relocate Library… is on. Relocate (its dialog
    // answered Moved.SoH by a stub) is one step "Relocate Library"; after it Relocate grays, as every library is found,
    // and the saved companion leads to Moved.SoH.
    const settingsDir = mkdtempSync(join(tmpdir(), 'drydock-smoke-relocate-settings-'));
    const project = mkdtempSync(join(tmpdir(), 'drydock-smoke-relocate-'));
    writeFileSync(join(settingsDir, 'settings.json'), JSON.stringify({ units: 'm', recentProjects: [project], lastProject: project, claudeEndpoint: false }));
    const lib = new api.DesignDocument(
      api.applyEdits(api.newDesign('spacecraft', 'Props'), [
        api.addPartOfType('Mesh', { faces: api.box([0, 0, 2.5], [4, 2, 3]) }),
        api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.3, 0.3, 2.5]) }),
      ]).design as never,
      { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-smoke', next: 1, props: {} } } } as never,
    );
    lib.apply(api.commandOfCompanionEdit(api.makeProp('Table', (lib.design as unknown as api.Design).parts.map((p) => p.id))) as never);
    const input = { design: lib.design as unknown as api.Design, companion: lib.companion as unknown as api.Companion, path: 'Props.SoH' };
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
    doc.apply(api.commandOf(api.placeProps(input, [{ prop: Object.keys(api.libraryOf(input.companion)!.props)[0]!, matrix: api.translation([0, 10, 0]), roomGroup: null }])) as never);
    const path = join(project, 'Ship.SoH');
    writeFileSync(path, api.saveDesign(doc.design as unknown as api.Design));
    writeFileSync(api.companionPathOf(path), api.writeCompanion(doc.companion as unknown as api.Companion));
    // The library as it would be after a rename on disk: only Moved.SoH is there.
    const moved = join(project, 'Moved.SoH');
    writeFileSync(moved, api.saveDesign(input.design));
    writeFileSync(api.companionPathOf(moved), api.writeCompanion(input.companion));
    const refsSaved = (): string[] => Object.values(api.placedPropsOf(api.readCompanion(textInside(path) ?? '{}').companion).libraries).map((r) => r.path);
    try {
      app = await launch({
        args: ['.', path, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: settingsDir, DRYDOCK_WATCH_PID: WATCH },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const relocate = [TEXT.menu.file, TEXT.menu.propLibrary, TEXT.menu.relocateLibrary] as const;
      const menuOf = (path: readonly string[], click: boolean): Promise<string> =>
        app!.evaluate(({ Menu }, [path, click]) => {
          let items = Menu.getApplicationMenu()?.items ?? [];
          let item: Electron.MenuItem | undefined;
          for (const label of path) {
            item = items.find((i) => i.label === label);
            items = item?.submenu?.items ?? [];
          }
          if (!item) return 'none';
          if (!item.enabled) return 'grayed';
          if (click) (item.click as () => void)();
          return click ? 'clicked' : 'on';
        }, [path, click] as const);
      const statusOf = (): Promise<string> => win.evaluate(() => document.getElementById('status-message')?.innerText ?? '');
      // Missing: said, the parts kept, Relocate on, no step.
      await expect.poll(statusOf, { timeout: 10_000 }).toBe(TEXT.props.why.missing('Props.SoH'));
      await expect.poll(() => menuOf(relocate, false), { timeout: 10_000 }).toBe('on');
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner .ol-row').count(), { timeout: 10_000 }).toBe(2);
      // Relocate, the dialog answered Moved.SoH: one step, then nothing left to relocate.
      await app.evaluate(({ dialog }, file) => {
        dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [file] })) as unknown as typeof dialog.showOpenDialog;
      }, moved);
      await expect.poll(() => menuOf(relocate, true), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.actions['library.relocate']));
      await expect.poll(() => menuOf(relocate, false), { timeout: 10_000 }).toBe('grayed');
      utimesSync(path, new Date(2001, 0, 1), new Date(2001, 0, 1));
      const before = statSync(path).mtimeMs;
      await win.keyboard.press('Control+S');
      await expect.poll(() => statSync(path).mtimeMs, { timeout: 10_000 }).not.toBe(before);
      await expect.poll(refsSaved, { timeout: 10_000 }).toEqual(['Moved.SoH']);
      // Reload Library: nothing changed, no step, and the status line says so.
      await expect.poll(() => menuOf([TEXT.menu.file, TEXT.menu.propLibrary, TEXT.actions['library.reload']], true), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(statusOf, { timeout: 10_000 }).toBe(TEXT.props.reloadCurrent);
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undoThis(TEXT.actions['library.relocate']));
    } finally {
      await cleanUp(killApp, () => rmSync(settingsDir, RM), () => rmSync(project, RM));
    }
  });

  it('door edit motion: Door › Edit Motion… on a door made elsewhere adds no step, Size Hatch is one step keeping states 1-10, Motion Swing and Angle 120 amend it, the checks find no empty state, and Ctrl+Z puts the states back', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-door-edit-'));
    const file = join(dir, 'Edit.SoH');
    const W = 38 / 12;
    // Bridge and Hold 1.5 ft apart with addDoorBetween's door between them: all 11 states, made outside the door builder,
    // so the door has no record. Its lining is deleted, so the wall has a pocket and the panel starts from a slide.
    let d = api.applyEdits(api.newDesign('spacecraft', 'Edit'), [
      api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }),
      api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Hold' }),
    ]).design;
    const roomOf = (g: string): number => d.parts.find((p) => api.partTypeName(p.type) === 'Room' && p.header.group === g)!.id;
    d = api.applyEdits(d, [api.addDoorBetween(roomOf('Bridge'), roomOf('Hold'), { center: [20.75, 6 + W / 2, 4] })]).design;
    d = api.applyEdits(d, d.parts.filter((p) => api.partTypeName(p.type) === 'Mesh').map((p) => api.deletePart(p.id))).design;
    const door = d.parts.find((p) => api.partTypeName(p.type) === 'Door')!.id;
    for (let k = 0; k <= 10; k++) expect(api.stateShownFaces(d, door, k)?.faces.length, `state ${k}`).toBeGreaterThan(0);
    writeFileSync(file, api.saveDesign(d));
    const saved = (): api.Design => api.loadDesign(readFileSync(file));
    /** Door states 1-10 as stored in `x`. */
    const states = (x: api.Design): string => JSON.stringify(Array.from({ length: 10 }, (_, k) => api.stateShownFaces(x, door, k + 1)?.faces ?? null));
    const before = states(d);
    const savedAt = (): number => statSync(file).mtimeMs;
    try {
      app = await launch({ args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])], cwd: appDir, env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH } });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      /** Clicks the app menu's item at `path` as a person would: 'clicked', or 'grayed' or 'none' and nothing done. */
      const menuClick = (path: readonly string[]): Promise<string> =>
        app!.evaluate(({ Menu }, path) => {
          let items = Menu.getApplicationMenu()?.items ?? [];
          let item: Electron.MenuItem | undefined;
          for (const label of path) {
            item = items.find((i) => i.label === label);
            items = item?.submenu?.items ?? [];
          }
          if (!item) return 'none';
          if (!item.enabled) return 'grayed';
          (item.click as () => void)();
          return 'clicked';
        }, path);
      /** Saves, and waits for the file to be written. */
      const save = async (): Promise<void> => {
        const at = savedAt();
        await win.keyboard.press('Control+S');
        await expect.poll(savedAt, { timeout: 10_000 }).toBeGreaterThan(at);
      };
      const panel = win.locator('#model-right [data-panel="door"]');
      const lines = win.locator('#model-right .door-lines');
      const editMotion = [TEXT.menu.movingParts, TEXT.menu.editMotion] as const;
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner .ol-row').count(), { timeout: 30_000 }).toBeGreaterThan(0);
      await expect.poll(() => menuClick(editMotion), { timeout: 10_000 }).toBe('grayed');

      // The door selected: the item panel's Edit Motion… button is enabled as the menu item is; the menu opens the panel.
      await win.locator(`#outliner .ol-row[data-part="${door}"]`).click();
      await expect.poll(() => win.locator('#item [data-door="edit-motion"]').isDisabled(), { timeout: 10_000 }).toBe(false);
      await expect.poll(() => menuClick(editMotion), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => panel.locator('.tool-title').textContent(), { timeout: 10_000 }).toBe(TEXT.door.editTitle);
      const preset = panel.locator('select[data-path="preset"]');
      await expect.poll(() => preset.isDisabled(), { timeout: 30_000 }).toBe(false);
      // Opening it is no step; its first line says the states stay until the motion changes.
      expect(await lines.locator('[data-role="keeps-states"]').textContent()).toBe(TEXT.door.keepsStates);
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);

      // Size Hatch: one step "Edit Door Motion", states 1-10 as they were.
      await preset.selectOption('hatch');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.door.editStep));
      await save();
      expect(states(saved())).toBe(before);
      // With nothing to keep, as after the undo, the file has nothing behind the ship.
      const companionOf = (): api.Companion => {
        const text = textInside(file);
        return text === null ? api.EMPTY_COMPANION : api.readCompanion(text).companion;
      };
      expect(api.doorRecordOf(companionOf(), door)?.preset).toBe('hatch');
      // Its states were kept, so its record holds no motion: reopened, the panel keeps them still.
      expect(api.doorRecordOf(companionOf(), door)?.motion).toBeNull();

      // Motion Swing: still the one step, the states rebuilt as a swing, the first line gone.
      await panel.locator('.seg[data-path="kind"] button', { hasText: TEXT.door.motions.swing }).click();
      await expect.poll(() => panel.locator('input[data-path="angleDeg"]').count(), { timeout: 10_000 }).toBe(1);
      await save();
      await expect.poll(() => api.doorRecordOf(companionOf(), door)?.motion?.kind, { timeout: 10_000 }).toBe('swing');
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undoThis(TEXT.door.editStep));
      await expect.poll(() => lines.locator('[data-role="keeps-states"]').count(), { timeout: 10_000 }).toBe(0);

      // Angle 120: still the one step.
      const angle = panel.locator('input[data-path="angleDeg"]');
      await angle.fill('120');
      await angle.press('Enter');
      await save();
      await expect.poll(() => { const m = api.doorRecordOf(companionOf(), door)?.motion; return m?.kind === 'swing' ? m.angleDeg : null; }, { timeout: 10_000 }).toBe(120);
      // Asked here and not at 90 degrees: the door as made already swings 90 on its left hinge, so that rebuild gives the same states.
      expect(states(saved())).not.toBe(before);
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undoThis(TEXT.door.editStep));
      expect(await panel.count()).toBe(1);

      // The Checks workspace has a line for every cause of what the checks find in the design as it is now, and no empty state for the door.
      const now = saved();
      const found = api.allChecks(now).problems;
      expect(found.filter((p) => p.id === 'door-state-empty')).toEqual([]);
      await win.locator('#tabs button[data-id="launch"]').click();
      await win.locator('#checks').waitFor({ state: 'visible', timeout: 10_000 });
      await win.locator('#checks-details').click();
      const rows = win.locator('#checks-list .cause');
      await expect.poll(() => rows.count(), { timeout: 10_000 }).toBe(api.problemCauses(now, api.EMPTY_COMPANION, found).causes.length);
      expect(await win.locator('#checks-list [data-problem-key*="door-state-empty"]').count()).toBe(0);

      // Ctrl+Z: the one step goes, and the door's states are as before, with no record.
      await win.locator('#tabs button[data-id="model"]').click();
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      await save();
      expect(states(saved())).toBe(before);
      expect(api.doorRecordOf(companionOf(), door)).toBeNull();
      await win.locator(`#outliner .ol-row[data-part="${roomOf('Bridge')}"]`).click();
      await noStepLeft(win, app);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('door preview: the item panel\'s slider shows the Open state, Play runs it, Ctrl+S during Play saves the design as stored, Ctrl+Z stops it, and leaving or hiding the tab puts the door back; the door marks show one collision box while the door is selected', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-door-preview-'));
    const file = join(dir, 'Preview.SoH');
    const W = 38 / 12;
    // Bridge and Hold 1.5 ft apart with addDoorBetween's door (all 11 states) between them, and a crate for a step.
    let d = api.applyEdits(api.newDesign('spacecraft', 'Preview'), [
      api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }),
      api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Hold' }),
    ]).design;
    const roomOf = (g: string): number => d.parts.find((p) => api.partTypeName(p.type) === 'Room' && p.header.group === g)!.id;
    d = api.applyEdits(d, [api.addDoorBetween(roomOf('Bridge'), roomOf('Hold'), { center: [20.75, 6 + W / 2, 4] }), api.addPartOfType('Mesh', { faces: api.box([2, 2, 0], [4, 4, 2]) })]).design;
    const door = d.parts.find((p) => api.partTypeName(p.type) === 'Door')!.id;
    const crate = d.parts[d.parts.length - 1]!.id;
    // The door's void and path are game parts, which show, and have their marks, only with Show Game Parts on.
    writeFileSync(join(dir, 'settings.json'), JSON.stringify({ gameParts: true }));
    writeFileSync(file, api.saveDesign(d));
    /** The box of door state `k`'s stored faces. */
    const boxOf = (k: number): { min: number[]; max: number[] } => {
      const pts = api.stateShownFaces(d, door, k)!.faces.flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos)));
      return { min: [0, 1, 2].map((a) => Math.min(...pts.map((q) => q[a]!))), max: [0, 1, 2].map((a) => Math.max(...pts.map((q) => q[a]!))) };
    };
    const openBox = boxOf(api.DOOR_STATES.Open);
    const closedBox = boxOf(api.DOOR_STATES.Closed);
    expect([...openBox.min, ...openBox.max].reduce((n, x, i) => n + Math.abs(x - [...closedBox.min, ...closedBox.max][i]!), 0), 'the Open state is drawn elsewhere than Closed').toBeGreaterThan(1);
    type Hook = { door: number | null; state: number | null; frame: number | null; playing: boolean; box: { min: number[]; max: number[] } | null };
    const same = (a: { min: number[]; max: number[] } | null | undefined, b: { min: number[]; max: number[] }): boolean =>
      !!a && [...a.min, ...a.max].every((x, i) => Math.abs(x - [...b.min, ...b.max][i]!) < 1e-3);
    const savedAt = (): number => statSync(file).mtimeMs;
    try {
      app = await launch({ args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])], cwd: appDir, env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH } });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      // The preview's hook on the view (model-workspace.ts makeDoorPreview), read on the design page.
      const hook = async (): Promise<Hook | null> => JSON.parse((await win.locator('#view').getAttribute('data-door-preview')) ?? 'null') as Hook | null;
      // The door marks' hook (model-workspace.ts makeDoorMarks): the door marked, the marks' names, the dashed boxes drawn.
      type Marks = { door: number | null; marks: string[]; boxes: number };
      const marksHook = async (): Promise<Marks | null> => JSON.parse((await win.locator('#view').getAttribute('data-door-marks')) ?? 'null') as Marks | null;
      const rows = win.locator('#item [data-role="door-rows"]');
      const slider = rows.locator('[data-door="state"]');
      const play = rows.locator('[data-door="play"]');
      const blur = (): Promise<void> => win.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner .ol-row').count(), { timeout: 30_000 }).toBeGreaterThan(0);

      // A step to undo later: the crate moved by a key.
      await win.locator(`#outliner .ol-row[data-part="${crate}"]`).click();
      for (const k of ['g', 'x', '1', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.transform.move));

      // The door selected: its rows show in the item panel, the door at its stored state, nothing drawn in its place.
      await win.locator(`#outliner .ol-row[data-part="${door}"]`).click();
      await expect.poll(async () => (await hook())?.door, { timeout: 10_000 }).toBe(door);
      expect(await rows.isVisible()).toBe(true);
      expect((await hook())!.frame).toBeNull();
      // The door marks show with it: one collision box, and the legend under the rows.
      await expect.poll(async () => (await marksHook())?.door, { timeout: 10_000 }).toBe(door);
      expect((await marksHook())!.marks).toContain('blocking');
      expect((await marksHook())!.boxes).toBe(1);
      expect(await rows.locator('[data-role="legend"]').textContent()).toBe(TEXT.door.marksLegend);
      expect(await rows.locator('[data-role="legend"]').isVisible()).toBe(true);
      // Local view on the door alone: its void and path are no longer drawn, so they lose their marks; leaving it brings them back.
      const helpers = (m: Marks | null): string[] => (m?.marks ?? []).filter((x) => /^(void|path) /.test(x));
      expect(helpers(await marksHook()).length).toBe(2);
      await win.keyboard.press('Slash');
      await expect.poll(async () => helpers(await marksHook()).length, { timeout: 10_000 }).toBe(0);
      expect((await marksHook())!.marks).toContain('blocking');
      await win.keyboard.press('Slash');
      await expect.poll(async () => helpers(await marksHook()).length, { timeout: 10_000 }).toBe(2);
      // A save made before the preview.
      let at = savedAt();
      await win.keyboard.press('Control+S');
      await expect.poll(savedAt, { timeout: 10_000 }).toBeGreaterThan(at);
      const stored = readFileSync(file);

      // The slider to Open: the scene draws the Open state in the door's place.
      await slider.fill('10');
      await blur();
      await expect.poll(async () => (await hook())?.frame, { timeout: 10_000 }).toBe(api.DOOR_STATES.Open);
      expect(same((await hook())!.box, openBox), JSON.stringify((await hook())!.box)).toBe(true);
      expect(await rows.locator('[data-door="state-name"]').textContent()).toBe(TEXT.door.stateName(10));
      // Still one collision box while a state is previewed.
      expect((await marksHook())!.boxes).toBe(1);
      // Back to Closed, then Play: the drawn box comes to Open's while it plays.
      await slider.fill('0');
      await blur();
      await expect.poll(async () => same((await hook())?.box, closedBox), { timeout: 10_000 }).toBe(true);
      await play.click();
      await expect.poll(async () => { const h = await hook(); return !!h?.playing && same(h.box, openBox); }, { timeout: 10_000, interval: 20 }).toBe(true);
      // Ctrl+S during Play writes the design as stored.
      at = savedAt();
      await win.keyboard.press('Control+S');
      await expect.poll(savedAt, { timeout: 10_000 }).toBeGreaterThan(at);
      expect(readFileSync(file).equals(stored)).toBe(true);
      // Play ends on the slider's state, Closed, the door's stored state: the scene draws the door as stored again.
      await expect.poll(async () => (await hook())?.playing, { timeout: 10_000 }).toBe(false);
      expect((await hook())!).toMatchObject({ state: api.DOOR_STATES.Closed, frame: null, box: null });

      // Ctrl+Z during Play: Play stops, the undo label is the one before, and the door shows as stored.
      await play.click();
      await expect.poll(async () => (await hook())?.playing, { timeout: 10_000 }).toBe(true);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      await expect.poll(async () => { const h = await hook(); return h !== null && !h.playing && h.frame === null && h.box === null; }, { timeout: 10_000 }).toBe(true);
      expect((await hook())!.door).toBe(door);
      expect(await rows.getAttribute('data-playing')).toBe('false');

      // Tab: edit mode doesn't open on a door, so the preview stays as it is.
      await slider.fill('10');
      await blur();
      await expect.poll(async () => (await hook())?.frame, { timeout: 10_000 }).toBe(api.DOOR_STATES.Open);
      await win.keyboard.press('Tab');
      expect((await win.locator('#model-header button[data-mode="edit"]').getAttribute('class')) ?? '').not.toContain('on');
      expect((await hook())!.frame).toBe(api.DOOR_STATES.Open);
      // The tab hidden (bridge.onShown(false)) puts the door back as stored.
      await app.evaluate((_e, ch) => designPages()[0]!.send(ch, false), CHANNELS.shown);
      await expect.poll(async () => (await hook())?.frame, { timeout: 10_000 }).toBeNull();
      expect((await hook())!.box).toBeNull();
      // The marks go with it, and come back with the tab.
      await expect.poll(async () => (await marksHook())?.door, { timeout: 10_000 }).toBeNull();
      expect((await marksHook())!).toMatchObject({ marks: [], boxes: 0 });
      await app.evaluate((_e, ch) => designPages()[0]!.send(ch, true), CHANNELS.shown);
      await expect.poll(async () => (await marksHook())?.door, { timeout: 10_000 }).toBe(door);
      // Leaving the Model tab puts it back too, and shows no door.
      await slider.fill('10');
      await blur();
      await expect.poll(async () => (await hook())?.frame, { timeout: 10_000 }).toBe(api.DOOR_STATES.Open);
      await win.locator('#tabs button[data-id="launch"]').click();
      await expect.poll(async () => { const h = await hook(); return h !== null && h.door === null && h.frame === null && h.box === null; }, { timeout: 10_000 }).toBe(true);
      expect((await marksHook())!.door).toBeNull();
      // Back on the Model tab with the door selected, the marks show; selecting a room takes them away.
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(async () => (await marksHook())?.door, { timeout: 10_000 }).toBe(door);
      await win.locator(`#outliner .ol-row[data-part="${roomOf('Bridge')}"]`).click();
      await expect.poll(async () => (await marksHook())?.door, { timeout: 10_000 }).toBeNull();
      expect((await marksHook())!).toMatchObject({ marks: [], boxes: 0 });

      // None of it was a step: the history is as the undo left it, and a save now writes what the first save did.
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);
      at = savedAt();
      await win.keyboard.press('Control+S');
      await expect.poll(savedAt, { timeout: 10_000 }).toBeGreaterThan(at);
      expect(contents(readFileSync(file)).equals(contents(api.saveDesign(d)))).toBe(true);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it("stored states: the Door group's Stored row stores Open as one undo step and the view draws it; Ctrl+Z puts it back; landing gear gets a Landing Gear group, stores Extended and draws it; the Make Door panel has no Stored row", async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-stored-states-'));
    const file = join(dir, 'Stored.SoH');
    const W = 38 / 12;
    const H = 80 / 12;
    // Bridge and Hold 1.5 ft apart. A second opening cut by addDoorBetween at y 10, its door and helpers deleted, and a
    // Mesh leaf in it for Make Door; then addDoorBetween's door at y 2 (all 11 states, stored Closed), and new landing
    // gear out of the rooms (Extended with faces, Retracted empty, stored Retracted).
    let d = api.applyEdits(api.newDesign('spacecraft', 'Stored'), [
      api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }),
      api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Hold' }),
    ]).design;
    const roomOf = (g: string): number => d.parts.find((p) => api.partTypeName(p.type) === 'Room' && p.header.group === g)!.id;
    d = api.applyEdits(d, [api.addDoorBetween(roomOf('Bridge'), roomOf('Hold'), { center: [20.75, 10 + W / 2, 4] })]).design;
    const strip = d.parts.filter((p) => api.partTypeName(p.type) === 'Door' || api.partTypeName(p.type) === 'Mesh').map((p) => p.id);
    const tied = d.parts.filter((p) => strip.includes(api.readSettings(p).assoc_part as number)).map((p) => p.id);
    d = api.applyEdits(d, [...tied, ...strip].map((id) => api.deletePart(id))).design;
    const leafStep = api.applyEdit(d, api.addPartOfType('Mesh', { faces: api.box([20.5, 10, 0], [21, 10 + W, H]) }));
    d = leafStep.design;
    const leaf = leafStep.change.added![0]!;
    d = api.applyEdits(d, [api.addDoorBetween(roomOf('Bridge'), roomOf('Hold'), { center: [20.75, 2 + W / 2, 4] })]).design;
    const door = d.parts.find((p) => api.partTypeName(p.type) === 'Door')!.id;
    const gearStep = api.applyEdit(d, api.addLandingGear(api.box([50, 0, 0], [52, 2, 3])));
    d = gearStep.design;
    const gear = d.parts.find((p) => p.type === api.PART_TYPES.LandingGear)!.id;
    // New landing gear is stored Extended.
    d = api.applyEdit(d, api.setPartState(gear, api.GEAR_STATES.Retracted)).design;
    writeFileSync(file, api.saveDesign(d));
    expect(api.storedStates(d, door)!.current).toBe(api.DOOR_STATES.Closed);
    expect(api.storedStates(d, gear)!.current).toBe(api.GEAR_STATES.Retracted);
    type Hook = { door: number | null; state: number | null; frame: number | null; playing: boolean };
    const savedAt = (): number => statSync(file).mtimeMs;
    try {
      app = await launch({ args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])], cwd: appDir, env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH } });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const hook = async (): Promise<Hook | null> => JSON.parse((await win.locator('#view').getAttribute('data-door-preview')) ?? 'null') as Hook | null;
      const marksHook = async (): Promise<{ door: number | null } | null> => JSON.parse((await win.locator('#view').getAttribute('data-door-marks')) ?? 'null') as { door: number | null } | null;
      const rows = win.locator('#item [data-role="door-rows"]');
      const stored = rows.locator('[data-door="stored"]');
      const empty = rows.locator('[data-role="empty-state"]');
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner .ol-row').count(), { timeout: 30_000 }).toBeGreaterThan(0);

      // The door selected: the Door group, its Stored row at Closed, listing the door's stored states by name.
      await win.locator(`#outliner .ol-row[data-part="${door}"]`).click();
      await expect.poll(async () => (await hook())?.door, { timeout: 10_000 }).toBe(door);
      expect(await rows.locator('h3').textContent()).toBe(TEXT.door.group);
      expect(await stored.inputValue()).toBe('0');
      expect(await stored.locator('option').allTextContents()).toEqual(storedOptions(api.storedStates(d, door)!).map((o) => o.label));
      expect(await stored.isDisabled()).toBe(false);
      const shots = process.env.DRYDOCK_SHOTS;
      if (shots) await win.screenshot({ path: join(shots, 'task-10-door-stored-row.png') });

      // Open picked: one step named for it; the view draws the door as stored, Open, with nothing previewed; a save writes it.
      await stored.selectOption('10');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.door.storeStep));
      await expect.poll(async () => { const h = await hook(); return h && { state: h.state, frame: h.frame, playing: h.playing }; }, { timeout: 10_000 }).toEqual({ state: 10, frame: null, playing: false });
      expect(await stored.inputValue()).toBe('10');
      const at = savedAt();
      await win.keyboard.press('Control+S');
      await expect.poll(savedAt, { timeout: 10_000 }).toBeGreaterThan(at);
      expect(api.storedStates(api.loadDesign(readFileSync(file)), door)!.current).toBe(10);

      // Ctrl+Z: back to Closed, in the row and in the preview.
      await win.keyboard.press('Control+Z');
      await expect.poll(() => stored.inputValue(), { timeout: 10_000 }).toBe('0');
      await expect.poll(async () => (await hook())?.state, { timeout: 10_000 }).toBe(0);
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);

      // The landing gear selected: a Landing Gear group, two stops, stored Retracted and empty, no door extras or marks.
      await win.locator(`#outliner .ol-row[data-part="${gear}"]`).click();
      await expect.poll(async () => (await hook())?.door, { timeout: 10_000 }).toBe(gear);
      await expect.poll(() => rows.locator('h3').textContent(), { timeout: 10_000 }).toBe(TEXT.gear.group);
      expect(await rows.locator('[data-door="state"]').getAttribute('max')).toBe('1');
      expect(await stored.inputValue()).toBe('10');
      expect(await empty.isVisible()).toBe(true);
      // Stored Retracted, it draws nothing, yet it can still be placed: Location is filled and Apply can run.
      await expect.poll(() => win.locator('#item [data-field="location-x"]').inputValue(), { timeout: 10_000 }).not.toBe('');
      expect(await win.locator('#item [data-field="location-x"]').isDisabled()).toBe(false);
      // Edit Motion is there for gear too, which folds.
      expect(await rows.locator('[data-door="edit-motion"]').isVisible()).toBe(true);
      expect(await rows.locator('[data-role="legend"]').isVisible()).toBe(false);
      await expect.poll(async () => (await marksHook())?.door ?? null, { timeout: 10_000 }).toBeNull();
      // The gear, in view off the rooms' end, draws nothing while stored Retracted.
      const canvas = win.locator('#view canvas');
      let blank = await canvas.screenshot();
      await expect.poll(async () => { const now = await canvas.screenshot(); const same = now.equals(blank); blank = now; return same; }, { timeout: 10_000 }).toBe(true);
      if (shots) await win.screenshot({ path: join(shots, 'task-10-gear-stored-retracted.png') });
      // Extended picked: one step named for gear, and the gear is drawn (its stored state has faces).
      await stored.selectOption('0');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.gear.storeStep));
      await expect.poll(() => empty.isVisible(), { timeout: 10_000 }).toBe(false);
      await expect.poll(async () => (await hook())?.state, { timeout: 10_000 }).toBe(0);
      await expect.poll(async () => (await canvas.screenshot()).equals(blank), { timeout: 10_000 }).toBe(false);
      if (shots) await win.screenshot({ path: join(shots, 'task-10-gear-stored-extended.png') });
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);

      // Door › Make Door from Selection on the leaf: the tool panel's door rows have no Stored row.
      const menuClick = (path: readonly string[]): Promise<string> =>
        app!.evaluate(({ Menu }, path) => {
          let items = Menu.getApplicationMenu()?.items ?? [];
          let item: Electron.MenuItem | undefined;
          for (const label of path) {
            item = items.find((i) => i.label === label);
            items = item?.submenu?.items ?? [];
          }
          if (!item) return 'none';
          if (!item.enabled) return 'grayed';
          (item.click as () => void)();
          return 'clicked';
        }, path);
      await win.locator(`#outliner .ol-row[data-part="${leaf}"]`).click();
      await expect.poll(() => menuClick([TEXT.menu.movingParts, TEXT.actions['door.make']]), { timeout: 10_000 }).toBe('clicked');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.door.makeStep));
      const panelRows = win.locator('#model-right .door-slot [data-role="door-rows"]');
      await expect.poll(() => panelRows.isVisible(), { timeout: 30_000 }).toBe(true);
      expect(await panelRows.locator('[data-door="stored"]').count()).toBe(0);
      // The item panel's own rows for the new door keep theirs.
      await expect.poll(() => stored.isVisible(), { timeout: 10_000 }).toBe(true);
      // The landing gear selected with the Make Door panel still open: the panel's rows follow it, and their Play plays it.
      await win.locator(`#outliner .ol-row[data-part="${gear}"]`).click();
      await expect.poll(() => panelRows.locator('h3').textContent(), { timeout: 10_000 }).toBe(TEXT.gear.group);
      await panelRows.locator('[data-door="play"]').click();
      await expect.poll(async () => (await hook())?.playing, { timeout: 10_000 }).toBe(true);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });
  it('systems: drag armor, undo, set quality', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-systems-'));
    const file = join(dir, 'Systems.SoH');
    const built = api.applyEdits(api.newDesign('spacecraft', 'Systems'), [api.addPartOfType('Hull', { faces: api.box([-30, -60, -15], [30, 60, 15]) })]).design;
    writeFileSync(file, api.saveDesign(api.applyEdits(built, [api.fitVolumes()]).design));
    const shots = process.env.DRYDOCK_SHOTS;
    try {
      app = await launch({ args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])], cwd: appDir, env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH } });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      // The tab sits after Interior and before Launch.
      const ids = await win.locator('#tabs button[data-id]').evaluateAll((bs) => bs.map((b) => (b as HTMLElement).dataset.id));
      expect(ids.indexOf('systems')).toBe(ids.indexOf('interior') + 1);
      expect(ids.indexOf('launch')).toBe(ids.indexOf('systems') + 1);
      await win.locator('#tabs button[data-id="systems"]').click();
      const armor = win.locator('#systems .vrow[data-key="armor"]');
      await expect.poll(() => armor.count(), { timeout: 30_000 }).toBe(1);
      const field = armor.locator('.field');
      if (shots) await win.screenshot({ path: join(shots, 'task-5-systems-open.png') });

      // A typed value is one step; dragging the slider is one more; Ctrl+Z takes the drag back.
      await field.fill('1,000');
      await field.press('Enter');
      await expect.poll(() => field.inputValue(), { timeout: 10_000 }).toBe('1,000');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.systems.label.volume('Armor')));
      const slider = armor.locator('.slider');
      const box = await slider.boundingBox();
      if (!box) throw new Error('the armor slider has no box');
      await win.mouse.move(box.x + box.width * 0.2, box.y + box.height / 2);
      await win.mouse.down();
      await win.mouse.move(box.x + box.width * 0.6, box.y + box.height / 2, { steps: 8 });
      if (shots) await win.screenshot({ path: join(shots, 'task-5-systems-drag.png') });
      await win.mouse.up();
      await expect.poll(async () => Number((await field.inputValue()).replace(/,/g, '')), { timeout: 10_000 }).toBeGreaterThan(1000);
      await win.keyboard.press('Control+Z');
      await expect.poll(() => field.inputValue(), { timeout: 10_000 }).toBe('1,000');

      // The quality is one step of its own, and minimum quality stays.
      const quality = win.locator('#systems .quality-input');
      const min = await win.locator('#systems .minq-input').inputValue();
      await quality.fill('252');
      await quality.press('Enter');
      await expect.poll(() => win.locator('.report.sys .report-title').textContent(), { timeout: 10_000 }).toBe(TEXT.systems.report('252'));
      expect(await win.locator('#systems .minq-input').inputValue()).toBe(min);
      if (shots) await win.screenshot({ path: join(shots, 'task-5-systems-q252.png') });
      await win.keyboard.press('Control+Z');
      await expect.poll(() => win.locator('.report.sys .report-title').textContent(), { timeout: 10_000 }).toBe(TEXT.systems.report(String(api.DEFAULT_QUALITY)));
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it("systems: swap a bay's module, read Crew, undo", async () => {
    // Systems S2 Task 3. Runs only on Windows, after a warning (the smoke tests need a window and a GPU).
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-crew-'));
    const file = join(dir, 'Crew.SoH');
    let d = api.applyEdits(api.newDesign('spacecraft', 'Crew'), [api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-30, -60, -15], [30, 60, 15])) })]).design;
    d = api.applyEdit(d, api.addPartOfType('StationFireControl', { at: [0, 12, -10], facing: [0, 1, 0] }, {}, { group: 'Bridge' })).design;
    const bay = d.parts.at(-1)!.id;
    d = api.applyEdit(d, api.addPartOfType('StationHelm', { at: [6, 12, -10], facing: [0, 1, 0] }, {}, { group: 'Bridge' })).design;
    writeFileSync(file, api.saveDesign(d));
    const want = api.partModule(d, bay)!.fits[1]!;
    const shots = process.env.DRYDOCK_SHOTS;
    try {
      app = await launch({ args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])], cwd: appDir, env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH } });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="systems"]').click();
      await win.locator('.job-switch button[data-job="ship"]').click();
      // The report shows, then the Crew section fills in after it: ready, with the flight line naming what is missing.
      await expect.poll(() => win.locator('.report.sys .report-title').textContent(), { timeout: 30_000 }).toBe(TEXT.systems.report(String(api.DEFAULT_QUALITY)));
      await expect.poll(() => win.locator('#systems .crew').getAttribute('data-state'), { timeout: 30_000 }).toBe('ready');
      expect(await win.locator('#systems .crew .flies').textContent()).toContain(TEXT.systems.crew.jobPart.navigator);
      // The Crew section lists both stations.
      const rows = win.locator('#systems .crew-row');
      await expect.poll(() => rows.count(), { timeout: 30_000 }).toBe(2);
      expect(await win.locator('#systems .crew .officer').getAttribute('data-state')).toBe('optional');
      if (shots) await win.screenshot({ path: join(shots, 'task-3-crew-open.png') });
      // A click on the bay's row selects it, and its module row shows with the modules that fit.
      await win.locator(`#systems .crew-row[data-part="${bay}"]`).click();
      const row = win.locator('#systems .module-row');
      await expect.poll(() => row.isVisible(), { timeout: 10_000 }).toBe(true);
      const option = row.locator(`.option[data-cid="${want.cid}"]`);
      // Hovering shows what would change and makes no step.
      await option.hover();
      await expect.poll(() => row.locator('.row-preview').isVisible(), { timeout: 10_000 }).toBe(true);
      expect(await undoLabelOf(app)).not.toBe(TEXT.menu.undoThis(TEXT.systems.partModule.label(want.name, 1)));
      if (shots) await win.screenshot({ path: join(shots, 'task-3-module-hover.png') });
      await option.click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.systems.partModule.label(want.name, 1)));
      await expect.poll(() => win.locator(`#systems .crew-row[data-part="${bay}"]`).textContent(), { timeout: 10_000 }).toContain(want.name);
      if (shots) await win.screenshot({ path: join(shots, 'task-3-module-swapped.png') });
      // One undo brings the old module back.
      await win.keyboard.press('Control+Z');
      await expect.poll(() => win.locator(`#systems .crew-row[data-part="${bay}"]`).textContent(), { timeout: 10_000 }).not.toContain(want.name);
      // Nothing left to undo: undoLabelOf reads the plain Undo item then (it never answers null).
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it("systems: a turret's Gun in the Piece row, G shows the move live, Esc leaves it, G X 2 Enter moves the gun alone as one step", async () => {
    // Systems S2 Task 3 (turret pieces by hand). Runs only on Windows, after a warning (the smoke tests need a window and a GPU).
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-piece-'));
    const file = join(dir, 'Piece.SoH');
    let d = api.applyEdits(api.newDesign('spacecraft', 'Piece'), [api.addPartOfType('Hull', { faces: api.box([-30, -60, -15], [30, 60, 15]) })]).design;
    const hull = d.parts.at(-1)!.id;
    d = api.applyEdit(d, api.addPartOfType('Turret', { faces: api.box([-4, -4, 15], [4, 4, 18]) })).design;
    const turret = d.parts.at(-1)!.id;
    // A turret as the game's designer stores one: a Base, a long Gun above it and a GunnerScreen under the hull's top.
    const body: TurretBody = {
      current: 0,
      meshes: [
        { state: 0, faces: boxFaces([-4, -4, 15], [4, 4, 18]) },
        { state: 1, faces: boxFaces([-1, -2, 18], [1, 16, 20]) },
        { state: 2, faces: boxFaces([-3, -8.1, 6], [3, -8, 10]) },
      ],
      baseAxis: [0, 0, 1], basePivot: [0, 0, 15], basePivotMax: 1.5, basePivotMin: -1.5,
      gunAxis: [1, 0, 0], gunPivot: [0, 0, 19], gunPivotMax: 0.75, gunPivotMin: -0.25, gunEmitLoc: [0, 16, 19], gunEmitVec: [0, 1, 0],
      gunnerLocation: [0, -12, 5], gunnerPosition: 2, gunnerFacing: [0, -8, 8], gunSightLoc: [0, 1, 20.5],
      module: 248,
    };
    d = { ...d, parts: d.parts.map((p) => (p.id === turret ? (encodeTurret(p, body) as unknown as typeof p) : p)) };
    writeFileSync(file, api.saveDesign(d));
    const savedTurret = (): TurretBody => decodeTurret(api.getPart(api.loadDesign(readFileSync(file)), turret)!);
    const shots = process.env.DRYDOCK_SHOTS;
    try {
      app = await launch({ args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])], cwd: appDir, env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH } });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner').getAttribute('data-count'), { timeout: 30_000 }).toBe('2');
      // One turret selected: the Piece row shows, with Whole chosen.
      await win.locator(`#outliner .ol-row[data-part="${turret}"] .ol-name`).click();
      const pieces = win.locator('#item [data-group="piece"]');
      await expect.poll(() => pieces.isVisible(), { timeout: 10_000 }).toBe(true);
      expect(await pieces.locator('button[data-piece="whole"]').getAttribute('aria-pressed')).toBe('true');
      await pieces.locator('button[data-piece="gun"]').click();
      await expect.poll(() => pieces.locator('button[data-piece="gun"]').getAttribute('aria-pressed'), { timeout: 10_000 }).toBe('true');
      const box = (await win.locator('#view canvas').boundingBox())!;
      const mid: [number, number] = [Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2)];
      await win.mouse.move(...mid);
      await nextFrame(win);
      const before = await win.locator('#view canvas').screenshot();

      // G and a pointer move: the status line names the piece and the view draws the gun moved, with no step yet.
      const moveGun = TEXT.transform.onPiece(TEXT.transform.move, TEXT.transform.pieces.gun);
      await win.keyboard.press('g');
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).toBe('transforming');
      await win.mouse.move(mid[0] + 120, mid[1] - 60, { steps: 6 });
      await expect.poll(() => win.locator('#status-message').innerText(), { timeout: 10_000 }).toContain(moveGun);
      await nextFrame(win);
      expect((await win.locator('#view canvas').screenshot()).equals(before), 'the view draws the gun where the drag has it').toBe(false);
      if (shots) await win.screenshot({ path: join(shots, 'task-3-piece-live.png') });
      // Esc: the turret as it was, and no step.
      await win.keyboard.press('Escape');
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 10_000 }).not.toBe('transforming');
      expect(await undoLabelOf(app)).toBe(TEXT.menu.undo);

      // G X 2 Enter: the gun alone 2 m along X, one step named for it; the base and the gunner stay.
      await win.mouse.move(...mid);
      for (const k of ['g', 'x', '2', 'Enter']) await win.keyboard.press(k);
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(moveGun));
      if (shots) await win.screenshot({ path: join(shots, 'task-3-piece-moved.png') });
      await win.keyboard.press('Control+S');
      await expect.poll(() => savedTurret().gunPivot[0], { timeout: 10_000 }).toBeCloseTo(body.gunPivot[0] + 2 * FEET_PER_METER, 6);
      const moved = savedTurret();
      expect(moved.gunEmitLoc[0]).toBeCloseTo(body.gunEmitLoc[0] + 2 * FEET_PER_METER, 6);
      expect(moved.basePivot).toEqual(body.basePivot);
      expect(moved.gunnerLocation).toEqual(body.gunnerLocation);
      expect(moved.meshes.find((m) => m.state === 0)!.faces).toEqual(body.meshes[0]!.faces);
      // One undo puts the gun back.
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);

      // Another selection puts the choice back to Whole, even on the same turret picked again.
      await win.locator(`#outliner .ol-row[data-part="${hull}"] .ol-name`).click();
      await expect.poll(() => pieces.isVisible(), { timeout: 10_000 }).toBe(false);
      await win.locator(`#outliner .ol-row[data-part="${turret}"] .ol-name`).click();
      await expect.poll(() => pieces.locator('button[data-piece="whole"]').getAttribute('aria-pressed'), { timeout: 10_000 }).toBe('true');
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('add: Shift+A › As Mesh (detail) makes the next Box a Mesh part, written with the choice in one step; one undo takes both; the design reopens with the tick', async () => {
    // Systems S2 Task 3 (Shift+A remembers Hull or Mesh). Runs only on Windows, after a warning.
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-asmesh-'));
    const file = join(dir, 'AsMesh.SoH');
    writeFileSync(file, api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'AsMesh'), [api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) })]).design));
    const remembered = (): api.NewPartType | null => {
      const text = textInside(file);
      return text === null ? null : api.newPartTypeOf(api.readCompanion(text).companion);
    };
    const typesSaved = (): string[] => api.loadDesign(readFileSync(file)).parts.map((p) => api.partTypeName(p.type));
    const addBox = TEXT.menu.undoThis(TEXT.add.label(TEXT.add.box));
    const start = async (): Promise<Page> => {
      app = await launch({ args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])], cwd: appDir, env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH } });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="model"]').click();
      await expect.poll(() => win.locator('#outliner').getAttribute('data-count'), { timeout: 30_000 }).not.toBeNull();
      return win;
    };
    /** Shift+A over the view's middle; answers whether As Mesh (detail) shows its tick. */
    const openAdd = async (win: Page): Promise<boolean> => {
      const box = (await win.locator('#view canvas').boundingBox())!;
      await win.mouse.move(Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2));
      await win.keyboard.press('Shift+A');
      await expect.poll(() => win.evaluate(() => document.querySelector<HTMLElement>('.floating-menu .fm-title')?.innerText ?? null), { timeout: 10_000 }).toBe(TEXT.menu.add);
      return (await win.locator('.floating-menu button[data-id="add.asMesh"]').getAttribute('aria-current')) !== null;
    };
    const shots = process.env.DRYDOCK_SHOTS;
    try {
      let win = await start();
      // The Model tab starts at Hull: no tick. The tick itself makes no step and writes no file.
      expect(await openAdd(win)).toBe(false);
      await win.locator('.floating-menu button[data-id="add.asMesh"]').click();
      expect(await undoLabelOf(app!)).toBe(TEXT.menu.undo);
      expect(remembered()).toBeNull();
      expect(await openAdd(win)).toBe(true);
      if (shots) await win.screenshot({ path: join(shots, 'task-3-as-mesh-tick.png') });
      // A Box with the tick: a Mesh part, and the design remembers Mesh, in the one step.
      await win.locator('.floating-menu button[data-id="add.box"]').click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(addBox);
      await win.keyboard.press('Control+S');
      await expect.poll(typesSaved, { timeout: 10_000 }).toEqual(['Hull', 'Mesh']);
      await expect.poll(remembered, { timeout: 10_000 }).toBe('Mesh');
      // One undo takes the Box and the choice back together: the tick is off again.
      await win.keyboard.press('Control+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undo);
      expect(await openAdd(win)).toBe(false);
      await win.keyboard.press('Escape');
      // Redo brings both back; saved, closed and opened again, the tick shows what the file holds.
      await win.keyboard.press('Control+Shift+Z');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(addBox);
      await win.keyboard.press('Control+S');
      await expect.poll(remembered, { timeout: 10_000 }).toBe('Mesh');
      await killApp();
      win = await start();
      expect(await openAdd(win)).toBe(true);
      await win.locator('.floating-menu button[data-id="add.box"]').click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(addBox);
      await win.keyboard.press('Control+S');
      await expect.poll(typesSaved, { timeout: 10_000 }).toEqual(['Hull', 'Mesh', 'Mesh']);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('finalize: a design over its hull is refused at stage 1, Fit to hull volume is one undo step, and nothing is written beside the design', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-finalize-'));
    const file = join(dir, 'Finalize.SoH');
    // Volumes fitted to a big hull, then the hull replaced by a small one: the volumes are over the hull.
    const big = api.applyEdits(api.newDesign('spacecraft', 'Finalize'), [api.addPartOfType('Hull', { faces: api.box([-30, -60, -15], [30, 60, 15]) }), api.fitVolumes()]).design;
    const small = api.applyEdits(big, [api.deletePart(1), api.addPartOfType('Hull', { faces: api.box([-6, -12, -3], [6, 12, 3]) })]).design;
    writeFileSync(file, api.saveDesign(small));
    try {
      app = await launch({ args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])], cwd: appDir, env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH } });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await win.locator('#tabs button[data-id="systems"]').click();
      await win.locator('#tabs button[data-id="launch"]').click();
      await win.locator('#finalize-part .finalize-open').click();
      const box = win.locator('#finalize');
      await expect.poll(() => box.isVisible(), { timeout: 10_000 }).toBe(true);
      // Stage 1 lists what refuses Finalize, among it the volumes over the hull, with Fit to hull volume.
      const fit = box.locator('.stage-one .refusal .fit:visible');
      await expect.poll(() => fit.count(), { timeout: 30_000 }).toBe(1);
      expect(await box.locator('.stage-one .fit-note:visible').textContent()).toBe(TEXT.finalize.fitNote);
      // The view stays usable under the dialog: it is not modal.
      expect(await win.locator('dialog:modal').count()).toBe(0);
      await fit.click();
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.systems.label.fit));
      await expect.poll(() => box.locator('.stage-one .refusal .fit:visible').count(), { timeout: 30_000 }).toBe(0);
      // One undo brings the volumes back over the hull, and the row returns.
      await win.keyboard.press('Control+Z');
      await expect.poll(() => box.locator('.stage-one .refusal .fit:visible').count(), { timeout: 30_000 }).toBe(1);
      await box.locator('.close').click();
      await expect.poll(() => box.isVisible(), { timeout: 10_000 }).toBe(false);
      expect(readdirSync(dir).filter((n) => /\.final\.soh$/i.test(n))).toEqual([]);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it('library: the panel in the Launch column says what is missing, and Save to library opens Finalize', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-library-'));
    const file = join(dir, 'Library.SoH');
    writeFileSync(file, api.saveDesign(api.newDesign('spacecraft', 'Library')));
    try {
      app = await launch({ args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])], cwd: appDir, env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH } });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      // With no hook folder set (a fresh data folder), the panel says so and offers only the way to set it; off Windows, why it can't.
      await win.locator('#tabs button[data-id="launch"]').click();
      const problem = win.locator('#library .library-problem');
      await expect.poll(() => problem.isVisible(), { timeout: 10_000 }).toBe(true);
      expect(await problem.textContent()).toBe(process.platform === 'win32' ? TEXT.library.noFolder : TEXT.library.linux);
      expect(await win.locator('#library .save:visible').count()).toBe(0);
      expect(await win.locator('#library .choose-folder:visible').count()).toBe(process.platform === 'win32' ? 1 : 0);
      // File › Finalize and Save to Library are in the File menu, with no key.
      const labels = await app.evaluate(({ Menu }) => Menu.getApplicationMenu()!.items.find((m) => m.submenu?.items.some((i) => i.label === 'Save')) ?.submenu?.items.map((i) => i.label) ?? []);
      expect(labels).toContain(TEXT.menu.finalize);
      expect(labels).toContain(TEXT.menu.saveToLibrary);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  // Systems S1's smoke (plan Task 9, Step 2), on Windows: the whole road a user takes, with a fake hook
  // in a temporary folder in place of the game. Photos of each stage go to DRYDOCK_SHOTS when it names a folder.
  (process.platform === 'win32' ? it : it.skip)(`systems S1: allocate, finalize, save to the library with one request, the outcome shown, the panel closed and no status request after${process.platform === 'win32' ? '' : ' (skipped: the library hook is Windows only)'}`, async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-s1-'));
    const hookDir = join(dir, 'hook');
    const file = join(dir, 'Gate.SoH');
    // A warp ship the game's checks take (the plan's gate builds the same one): a hull, a room void, five stations, a bay and an FTL drive.
    const station = (type: string, x: number, module: number): api.Edit => api.addPartOfType(type, { at: [x, 0, 3], facing: [0, -1, 0] }, { module });
    let ship = api.applyEdits(api.newDesign('spacecraft', 'Gate'), [
      api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-60, -120, -30], [60, 120, 30])) }),
      api.addPartOfType('RoomVoid', { faces: api.box([-20, -10, 0], [20, 10, 8]) }),
      station('StationHelm', -15, 234), station('StationSensor', -9, 263), station('StationShield', -3, 241), station('StationFireControl', 3, 252), station('StationEngineer', 9, 591),
    ]).design;
    const [bay, ftl] = [ship.parts[5]!.id, ship.parts[6]!.id];
    ship = api.applyEdit(ship, api.setDesignProperties({ props: {
      minQuality: 1, armor: 3000, skeleton: 9000, capacitor: 3000, cryoBerths: 10, fuel: 200, hold: 100, lifeSupport: 20, maneuverDrive: 5000, powerPlant: 4000,
      sensors: 100, shields: 150, bays: [{ partId: bay, m3: 2000 }], ftl: [{ partId: ftl, m3: 4000 }],
    } })).design;
    writeFileSync(file, api.saveDesign(ship));
    // The hook's folder is the app's setting (a drive-letter path); the fake answers status as a game in play, and takes the save.
    writeFileSync(join(dir, 'settings.json'), JSON.stringify({ units: 'm', libraryHookDir: hookDir }));
    const ready = { ready: true, build: { label: '2.0.9.1', md5: 'e101e5507cedcdeba8b73f8fd502c2ca', known: true }, runMode: 2, inGame: true, inDesigner: false, busy: false };
    const hook = new FakeHook(hookDir, {
      status: () => ready,
      finalize: () => ({ passed: true, sizeOk: true, saveCalled: true, runMode: 2, designName: 'Gate', messages: '<p>Hull ok</p>', thumbnail: { origin: 'this file' } }),
    });
    const answering = setInterval(() => hook.step(), 200);
    const shots = process.env.DRYDOCK_SHOTS;
    const shoot = async (win: Page, name: string): Promise<void> => {
      if (shots) await win.screenshot({ path: join(shots, `task-9-${name}.png`) });
    };
    try {
      app = await launch({ args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])], cwd: appDir, env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH } });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      const windowTitle = (): Promise<string> => app!.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.getTitle());

      // Allocate: a typed armor volume on the Systems tab, then Ctrl+S, so Finalize has no save to ask for.
      await win.locator('#tabs button[data-id="systems"]').click();
      const armor = win.locator('#systems .vrow[data-key="armor"] .field');
      await expect.poll(() => armor.count(), { timeout: 30_000 }).toBe(1);
      await shoot(win, 'systems-before');
      await armor.fill('4000');
      await armor.press('Enter');
      await expect.poll(() => undoLabelOf(app!), { timeout: 10_000 }).toBe(TEXT.menu.undoThis(TEXT.systems.label.volume('Armor')));
      await expect.poll(() => windowTitle(), { timeout: 10_000 }).toContain('•');
      await win.locator('#systems .vrow[data-key="armor"] .name').click(); // focus off the field
      await win.keyboard.press('Control+S');
      await expect.poll(async () => (await windowTitle()).includes('•'), { timeout: 10_000 }).toBe(false);
      await shoot(win, 'systems-allocated');
      const working = readFileSync(file);
      expect(api.allocations(api.loadDesign(new Uint8Array(working))).find((a) => a.key === 'armor')!.m3).toBe(4000);

      // Finalize: the pass runs, Write makes Gate.final.SoH beside the design and the dialog goes on to the library step.
      await win.locator('#tabs button[data-id="launch"]').click();
      await win.locator('#finalize-part .finalize-open').click();
      const box = win.locator('#finalize');
      await expect.poll(() => box.isVisible(), { timeout: 10_000 }).toBe(true);
      const write = box.locator('.write');
      await expect.poll(() => write.isVisible(), { timeout: 120_000 }).toBe(true);
      await shoot(win, 'finalize-plan');
      await write.click();
      // On a failure, the dialog's words say what stopped the write.
      await expect.poll(() => box.locator('.stage-three').isVisible(), { timeout: 60_000 }).toBe(true).catch(async (e: unknown) => {
        await shoot(win, 'finalize-not-written');
        throw new Error(`${(e as Error).message}\nThe dialog says: ${await box.innerText()}`);
      });
      const finalFile = join(dir, 'Gate.final.SoH');
      expect(existsSync(finalFile)).toBe(true);
      const finalDesign = api.loadDesign(new Uint8Array(readFileSync(finalFile)));
      expect(api.checkDesign(finalDesign).finalizeBlocked).toBe(false);
      expect(api.allocatedTotal(api.allocations(finalDesign))).toBe(api.hullVolume(finalDesign));
      expect(readFileSync(file).equals(working), 'the design file is as it was saved').toBe(true);
      await shoot(win, 'finalize-written');

      // Save to library: one press, one finalize request, and the outcome in the dialog.
      expect(hook.seen.filter((x) => x.op === 'finalize')).toEqual([]);
      await box.locator('.send').click();
      await expect.poll(() => box.locator('.outcome-text').textContent(), { timeout: 60_000 }).toBe(TEXT.library.sent('Gate'));
      const sent = hook.seen.filter((x) => x.op === 'finalize');
      expect(sent.length, 'one request for one press').toBe(1);
      expect(String(sent[0]!.req.file)).toBe(finalFile.replace(/\\/g, '/'));
      await shoot(win, 'library-outcome');

      // The panel stands open on Launch: it asks the hook's state and shows it; closed, with the dialog closed too, nothing more is asked.
      await box.locator('.close').click();
      await expect.poll(() => box.isVisible(), { timeout: 10_000 }).toBe(false);
      await expect.poll(() => win.locator('#library .library-status').isVisible(), { timeout: 15_000 }).toBe(true);
      await shoot(win, 'library-panel');
      await win.locator('#library summary').click();
      await expect.poll(() => win.locator('#library .library-body').isVisible(), { timeout: 10_000 }).toBe(false);
      await new Promise((r) => setTimeout(r, 1_500)); // a status asked just before the close lands
      const quiet = hook.seen.length;
      await new Promise((r) => setTimeout(r, STATUS_EVERY_MS * 2 + 2_000));
      expect(hook.seen.length, 'no request of any kind after the panel and the dialog are closed').toBe(quiet);
      expect(hook.seen.filter((x) => x.op === 'finalize').length).toBe(1);
      expect(hook.waiting(), 'no request file left waiting').toEqual([]);
    } finally {
      clearInterval(answering);
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });

  it("parity: As in Game lights rooms as core's render does from the same camera: Bright, Dim, Dark, sunlit, and on a round thing", async () => {
    // Four rooms in a row and a ball in the Dim one, for normals all round; one gray paint over all, so the texel plays no
    // part. The view's pixel at each face's middle against core's picture of the same orthographic camera. What a camera
    // can't see is the same in both, so no face has to be picked by sight.
    const grey = { spec: 1, a: 65535, r: 160 * 257, g: 160 * 257, b: 160 * 257, pad: 0 } as NonNullable<Parameters<typeof api.setFaceAttributes>[2]['paint']>;
    const room = (name: string, x: number, light: 'Bright' | 'Dim' | 'Dark', sunlit: boolean): api.Edit =>
      api.addRoom({ box: [[x, 0, 0], [x + 16, 16, 10]] }, { name, light, sunlit });
    let d = api.applyEdits(api.newDesign('spacecraft', 'Lit'), [
      room('Bright', 0, 'Bright', false), room('Dim', 20, 'Dim', false), room('Dark', 40, 'Dark', false), room('Sunlit', 60, 'Dim', true),
      api.addPartOfType('Mesh', { faces: { shapes: [{ shape: 'sphere', args: [[28, 8, 3], 2.5, 16, 8] }] } } as never, undefined, { group: 'Dim' }),
    ]).design;
    d = api.applyEdits(d, d.parts.filter((p) => api.facesOf(d, p.id).length > 0).map((p) => api.setFaceAttributes(p.id, 'all', { paint: grey }))).design;
    const points = d.parts.flatMap((p) => (api.designerFaces(d, p.id)?.faces ?? []).map((f) => {
      const corners = f.tris.flat();
      return [0, 1, 2].map((k) => corners.reduce((a, c) => a + c.pos[k]!, 0) / corners.length) as [number, number, number];
    }));
    const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-game-'));
    const file = join(dir, 'Lit.SoH');
    writeFileSync(file, api.saveDesign(d));
    try {
      app = await launch({
        args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
        cwd: appDir,
        env: { ...process.env, DRYDOCK_USER_DATA: dir, DRYDOCK_WATCH_PID: WATCH, DRYDOCK_TEST_HOOKS: '1' },
      });
      const win = await designPage(app);
      await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 30_000 }).toBe('ready');
      await reportRenderPath(win);
      if ((await win.evaluate(() => document.querySelector<HTMLCanvasElement>('#view canvas')?.dataset.render)) !== 'webgl') {
        console.log('parity As in Game: no WebGL, skipped');
        return;
      }
      await win.locator('#model-header [data-display="as-in-game"]').click();
      await expect.poll(() => win.evaluate(() => window.drydockTest!.texturesPending()), { timeout: 60_000 }).toBe(0);
      const orbit: Orbit = { target: [38, 8, 5], distance: 100, yaw: 0.5, pitch: 1.1, ortho: true };
      const orthoHeight = 2 * orbit.distance * Math.tan((25 * Math.PI) / 180);
      const size = 1024;
      let compared = 0;
      const differing = async (): Promise<string[]> => {
        compared = 0;
        const got = (await win.evaluate(([o, pts]) => window.drydockTest!.litPixels(o, pts), [orbit, points] as const))!;
        const picture = readPng(api.render(d, { view: { eye: got.eye, target: orbit.target, up: [0, 0, 1], orthoHeight }, size, look: 'preview', models: true, shipState: 'rest' }));
        const f = got.back.map((x) => -x) as [number, number, number];
        const unit = (v: number[]): number[] => v.map((x) => x / Math.hypot(...v));
        const right = unit([f[1], -f[0], 0]);
        const up = [right[1]! * f[2] - right[2]! * f[1], right[2]! * f[0] - right[0]! * f[2], right[0]! * f[1] - right[1]! * f[0]];
        return points.flatMap((p, i) => {
          const seen = got.rgb[i];
          const at = (axis: number[]): number => (axis.reduce((a, x, k) => a + x * (p[k]! - orbit.target[k]!), 0) * size) / orthoHeight;
          const x = Math.floor(size / 2 + at(right)), y = Math.floor(size / 2 - at(up));
          if (!seen || x < 0 || y < 0 || x >= size || y >= size) return [];
          const want = picture.at(x, y);
          // At an outline core's picture mixes in what is behind, and the view's doesn't: such a middle says nothing of the light.
          const flat = [-1, 0, 1].every((dx) => [-1, 0, 1].every((dy) => want.every((c, k) => Math.abs(c - (picture.at(x + dx, y + dy)[k] ?? 0)) <= 3)));
          if (!flat) return [];
          compared++;
          return seen.some((c, k) => Math.abs(c - want[k]!) > 3) ? [`${p.map((n) => n.toFixed(1)).join(',')}: view ${seen.join(',')}, core ${want.join(',')}`] : [];
        });
      };
      // The light and the models come from the worker: asked again until they have. A middle on an edge of another face may
      // fall either way, so a few may differ.
      let last: string[] = [];
      await expect.poll(async () => (last = await differing()).length, { timeout: 30_000, interval: 1000 }).toBeLessThanOrEqual(Math.floor(points.length / 20)).catch(() => undefined);
      expect(last.length, last.slice(0, 20).join('\n')).toBeLessThanOrEqual(Math.floor(points.length / 20));
      expect(compared, 'middles compared').toBeGreaterThan(points.length / 2);
    } finally {
      await cleanUp(killApp, () => rmSync(dir, RM));
    }
  });
});

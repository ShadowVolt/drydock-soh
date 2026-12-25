// SPDX-License-Identifier: MIT
// Preview in the built app: in by F5, through a door by E and W, out by Esc, and the editor's picture, view and design as
// they were; and what Claude did to the design meanwhile, all of it in the view after. The rules it walks by are compared
// with the game elsewhere (rust: preview/recording.rs).
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { _electron as electron, type ElectronApplication, type Page } from 'playwright';
import { expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../src/shared/text';
import type {} from '../../src/renderer/test-hooks';
import { readPng } from '../helpers/png';
import { hideWindows } from './hidden';
import { killTree } from './leftover';

const appDir = fileURLToPath(new URL('../..', import.meta.url));
/** For what comes at once on a quiet PC: as Play begins, the page can be busy with its first pictures for more than the second a poll has by itself. */
const SOON = { timeout: 10_000 };

/** A ship of two rooms side by side in a hull, with a door between them at the height of the first one's middle. */
function twoRooms(): Uint8Array {
  let d = api.applyEdits(api.newDesign('spacecraft', 'Walk'), [
    api.addPartOfType('Hull', { faces: api.box([-2, -2, -2], [44, 18, 14]) }),
    api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }),
    api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Hold' }),
  ]).design;
  const room = (g: string): number => d.parts.find((p) => api.partTypeName(p.type) === 'Room' && p.header.group === g)!.id;
  d = api.applyEdits(d, [api.addDoorBetween(room('Bridge'), room('Hold'), { center: [20.75, 8, 4] })]).design;
  return api.saveDesign(d);
}

/** The app on `file`, with its data in `dir`, once the design is shown; `complaints` gets what the page complains of. */
async function open(file: string, dir: string, complaints: string[]): Promise<{ app: ElectronApplication; win: Page }> {
  const app = await electron.launch({
    args: ['.', file, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
    cwd: appDir,
    env: { ...process.env, DRYDOCK_USER_DATA: join(dir, 'data'), DRYDOCK_WATCH_PID: String(process.pid), DRYDOCK_TEST_HOOKS: '1' } as Record<string, string>,
  });
  try {
    await hideWindows(app);
    const page = (): Page | undefined => app.windows().find((p) => p.url().endsWith('index.html'));
    await expect.poll(() => page() !== undefined, { timeout: 30_000 }).toBe(true);
    const win = page()!;
    win.on('pageerror', (e) => complaints.push(String(e.stack ?? e)));
    win.on('console', (m) => void (m.type() === 'error' && complaints.push(m.text())));
    await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
    // A hidden window has no focus, and Preview stands still without it.
    await (await win.context().newCDPSession(win)).send('Emulation.setFocusEmulationEnabled', { enabled: true });
    return { app, win };
  } catch (e) {
    await end(app);
    throw e;
  }
}

async function end(app: ElectronApplication): Promise<void> {
  await killTree(app.process());
  await app.close().catch(() => undefined);
}

/** How far the pictures are apart at most, in steps of a channel. */
function apart(one: Buffer, two: Buffer): number {
  const [a, b] = [readPng(one), readPng(two)];
  expect([b.width, b.height]).toEqual([a.width, a.height]);
  let far = 0;
  for (let y = 0; y < a.height; y++) for (let x = 0; x < a.width; x++) a.at(x, y).forEach((v, k) => void (far = Math.max(far, Math.abs(v - b.at(x, y)[k]!))));
  return far;
}

interface Told {
  room: string | null;
  body: Float64Array;
}
/** The room the core last said they are in, put on the page by a listener on Preview's worker. */
declare global {
  var walkedInto: string | null | undefined;
  /** Where the body stands, in the ship's frame. */
  var stoodAt: string | undefined;
}

it('Preview: in, through a door, out, and all as before', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'drydock-preview-'));
  const file = join(dir, 'Walk.SoH');
  writeFileSync(file, twoRooms());
  const before = readFileSync(file);
  const complaints: string[] = [];
  const { app, win } = await open(file, dir, complaints);
  try {
    await win.evaluate(() => {
      const post = Worker.prototype.postMessage;
      Worker.prototype.postMessage = function (this: Worker, ...a: unknown[]) {
        if ((a[0] as { type?: string }).type === 'enter')
          this.addEventListener('message', (e: MessageEvent<{ frame?: Told; entered?: { frame: Told } }>) => {
            const f = e.data.frame ?? e.data.entered?.frame;
            if (!f) return;
            globalThis.walkedInto = f.room;
            globalThis.stoodAt = [f.body[3], f.body[7]].map((v) => v!.toFixed(3)).join();
          });
        return post.apply(this, a as Parameters<typeof post>);
      } as typeof post;
    });
    const state = (): Promise<string | undefined> => win.evaluate(() => document.body.dataset.preview);
    const room = (): Promise<string | null | undefined> => win.evaluate(() => globalThis.walkedInto);
    const canvas = win.locator('#view canvas');
    const view = (): Promise<number[]> => win.evaluate(() => [[0, 0, 0], [20, 5, 3], [41, 16, 12]].map((p) => window.drydockTest!.project(p as [number, number, number])).flat());

    // The left view looks to starboard, where the door is. They begin aboard, in the first room, looking as the view did, and walk on the ground.
    await win.keyboard.press('Control+Numpad3');
    await win.mouse.move(5, 5);
    await win.waitForTimeout(800); // the view's own move there
    const [picture, placed] = [await canvas.screenshot(), await view()];

    await win.keyboard.press('F5');
    await expect.poll(state, { timeout: 30_000 }).toBe('running');
    expect(await room()).toBe('Bridge');
    // The view has the whole window, and the rest of the page isn't seen.
    expect((await canvas.boundingBox())!.width).toBe(await win.evaluate(() => window.innerWidth));
    await expect.poll(() => win.locator('#tabs').isVisible(), SOON).toBe(false);
    expect(await win.locator('.preview-hud .foot').innerText()).toContain(TEXT.preview.setting.space);
    await win.keyboard.press('KeyG');
    await expect.poll(() => win.locator('.preview-hud .foot').innerText(), SOON).toContain(TEXT.preview.setting.ground);
    await win.keyboard.press('Shift+F5');
    await expect.poll(room, { timeout: 30_000 }).toBe('Bridge');
    await win.keyboard.down('KeyW');
    // On a busy PC the walk is slower than the clock: against the door once it is in reach.
    await expect.poll(() => win.locator('.preview-hud .reach').innerText(), { timeout: 20_000 }).toContain(TEXT.preview.prompt.doorClosed.split('}: ').at(-1)!).catch(async (e: unknown) => {
      if (process.env.DRYDOCK_SHOTS) await win.screenshot({ path: join(process.env.DRYDOCK_SHOTS, 'preview-not-at-the-door.png') });
      throw new Error(`${(e as Error).message}\nstood at ${await win.evaluate(() => globalThis.stoodAt)} in ${await room()}, ${await state()}\n${await win.locator('.preview-hud').innerText()}\n${complaints.join('\n')}`);
    });
    await win.waitForTimeout(1_500);
    expect(await room(), 'a shut door stops them').toBe('Bridge');
    await win.keyboard.press('KeyE');
    await expect.poll(room, { timeout: 10_000 }).toBe('Hold');
    await win.keyboard.up('KeyW');

    // A right click lets the cursor go: the ship runs on, no key moves them, and the page has the mouse; another takes it back.
    const locked = (): Promise<boolean> => win.evaluate(() => document.pointerLockElement !== null);
    const at = (): Promise<string> => win.evaluate(() => String(globalThis.stoodAt));
    const box = (await canvas.boundingBox())!;
    const rightClick = async (): Promise<void> => {
      await win.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
      await win.mouse.click(box.x + box.width / 2, box.y + box.height / 2, { button: 'right' });
    };
    await expect.poll(locked, SOON).toBe(true);
    await rightClick();
    await expect.poll(locked, SOON).toBe(false);
    await win.waitForTimeout(500);
    const stood = await at();
    await win.keyboard.down('KeyS');
    await win.waitForTimeout(500);
    await win.keyboard.up('KeyS');
    expect(await at(), 'the cursor is free').toBe(stood);
    expect(await state()).toBe('running');
    await expect.poll(() => win.locator('.play-bar').isVisible(), SOON).toBe(true);
    await rightClick();
    await expect.poll(() => win.locator('.play-bar').isVisible(), SOON).toBe(false);
    await expect.poll(locked, SOON).toBe(true);
    await win.keyboard.down('KeyS');
    await expect.poll(at, SOON).not.toBe(stood);
    await win.keyboard.up('KeyS');

    // Esc frees the mouse, and the next one leaves.
    await win.keyboard.press('Escape');
    await expect.poll(locked, SOON).toBe(false);
    expect(await state()).toBe('running');
    await win.waitForTimeout(200);
    await win.keyboard.press('Escape');
    await expect.poll(state, SOON).toBeUndefined();
    await expect.poll(() => win.locator('.preview-hud').count(), SOON).toBe(0);
    await win.waitForTimeout(500);
    // The camera is worked out anew, so the last digits may differ.
    (await view()).forEach((v, i) => expect(v).toBeCloseTo(placed[i]!, 6));
    // The picture to within one step of a channel.
    expect(apart(picture, await canvas.screenshot())).toBeLessThanOrEqual(1);
    expect(readFileSync(file).equals(before)).toBe(true);
    expect(await win.locator('#status-message').innerText()).not.toBe(TEXT.preview.failed);
    expect(complaints).toEqual([]);
  } finally {
    await end(app);
    // Not rmSync: under Node 23 it gives up at once on a folder a helper that is just ending still holds (interior-app.ts).
    await rm(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
});

it('what Claude changes while one walks is in the view on leaving, and in the walk that starts over', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'drydock-preview-'));
  const file = join(dir, 'Walk.SoH');
  let d = api.loadDesign(twoRooms());
  const crate = (x: number, z = 14): api.Edit => api.addPartOfType('Mesh', { faces: api.box([x, 4, z], [x + 4, 8, z + 4]) });
  const added = (e: api.Edit): number => {
    const had = new Set(d.parts.map((p) => p.id));
    d = api.applyEdits(d, [e]).design;
    return d.parts.find((p) => !had.has(p.id))!.id;
  };
  const [kept, gone] = [added(crate(4)), added(crate(12))];
  writeFileSync(file, api.saveDesign(d));
  mkdirSync(join(dir, 'data'));
  writeFileSync(join(dir, 'data', 'settings.json'), JSON.stringify({ units: 'ft', claudeEndpoint: true }));
  const complaints: string[] = [];
  const { app, win } = await open(file, dir, complaints);
  const client = new Client({ name: 'drydock-smoke-preview', version: '0' });
  try {
    await expect.poll(() => existsSync(join(dir, 'data', 'mcp-endpoint.json')), { timeout: 30_000 }).toBe(true);
    const env = Object.fromEntries(Object.entries(process.env).filter((e): e is [string, string] => e[1] !== undefined));
    await client.connect(new StdioClientTransport({ command: process.execPath, args: [join(appDir, 'dist', 'launcher', 'drydock-mcp-app.cjs')], env: { ...env, DRYDOCK_USER_DATA: join(dir, 'data') } }));
    const claude = async (label: string, op: string, ...args: unknown[]): Promise<void> => {
      const r = await client.callTool({ name: 'apply_edits', arguments: { edits: [{ op, args }], label } }, undefined, { timeout: 30_000 });
      expect((r as { isError?: boolean }).isError ?? false, JSON.stringify(r)).toBe(false);
    };
    const state = (): Promise<string | undefined> => win.evaluate(() => document.body.dataset.preview);
    const drawn = (): Promise<number[]> => win.evaluate(() => window.drydockTest!.drawnParts());
    const place = (): Promise<string> => win.locator('#item [data-field="location-z"]').inputValue();
    const canvas = win.locator('#view canvas');

    // The crate that will move is selected: from the front, by its middle.
    await win.keyboard.press('Numpad1');
    await win.waitForTimeout(800);
    const at = await win.evaluate(() => window.drydockTest!.project([6, 4, 16]));
    const box = (await canvas.boundingBox())!;
    await win.mouse.click(box.x + at[0], box.y + at[1]);
    await expect.poll(place, SOON).toBe('16.000');
    const was = await drawn();
    expect(was).toEqual(expect.arrayContaining([kept, gone]));

    await win.keyboard.press('F5');
    await expect.poll(state, { timeout: 30_000 }).toBe('running');
    const faces = (x: number): unknown => ({ faces: { shapes: [{ shape: 'box', args: [[x, 4, 14], [x + 4, 8, 18]] }] } });
    await claude('Note', 'addPartOfType', 'Mesh', faces(20));
    await claude('Second', 'addPartOfType', 'Mesh', faces(28));
    await claude('Away', 'deletePart', gone);
    await claude('Up', 'transformParts', [kept], api.translation([0, 0, 3]));
    await expect.poll(() => win.locator('.preview-hud .top').innerText(), { timeout: 15_000 }).toMatch(/Claude changed the design/);
    expect(await drawn(), 'the ship that runs is the one entered').toEqual(was);

    // Started over, the walk is in the design as it is now.
    await win.keyboard.press('Shift+F5');
    await expect.poll(async () => (await drawn()).length, { timeout: 10_000 }).toBe(was.length + 1);
    expect(await drawn()).not.toContain(gone);
    await expect.poll(state, { timeout: 30_000 }).toBe('running');

    // Two more, and out: the view, the selection and its place are the design's.
    await claude('Third', 'addPartOfType', 'Mesh', faces(36));
    await claude('Up again', 'transformParts', [kept], api.translation([0, 0, 3]));
    await win.keyboard.press('F5');
    await expect.poll(state, SOON).toBeUndefined();
    expect((await drawn()).length).toBe(was.length + 2);
    await expect.poll(place, SOON).toBe('22.000');
    // Drawn as a view that never held anything back draws it.
    const held = await canvas.screenshot();
    await win.evaluate(() => window.drydockTest!.drawAfresh());
    expect(apart(held, await canvas.screenshot())).toBeLessThanOrEqual(1);
    expect(complaints).toEqual([]);
  } finally {
    await client.close().catch(() => undefined);
    await end(app);
    // Not rmSync: under Node 23 it gives up at once on a folder a helper that is just ending still holds (interior-app.ts).
    await rm(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
});

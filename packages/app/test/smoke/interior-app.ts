// SPDX-License-Identifier: MIT
// The built app for the Interior tab's smoke cases: started hidden or not, its page driven by places in the ship, and the
// rooms record read through the test hooks. Pictures go to $INTERIOR_SHOTS when that names a folder.
//
// Rooms by hand (rooms-by-hand.smoke.test.ts) are pulled, drawn, moved and turned with the pointer and the keys alone. What the hooks and the core are asked
// here only says where to look and where to aim: `look` puts the camera somewhere, `thing` asks where a wall or an edge is now. Every change goes through `step`,
// which keeps the ship as it was before, so that `takenBack` can hold each Ctrl+Z against it.
import { existsSync, mkdirSync, mkdtempSync, readFileSync } from 'node:fs';
import { rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { _electron as electron, type ElectronApplication, type Locator, type Page } from 'playwright';
import { expect } from 'vitest';
import type { InteriorAsk, InteriorAsks, InteriorKind } from '../../src/shared/interior-protocol';
import { INTERIOR_ENTRIES, type InteriorAction, type InteriorJob } from '../../src/shared/interior-menu';
import { TEXT } from '../../src/shared/text';
import * as api from '@drydock-soh/core/api';
import type { CardRowId } from '../../src/renderer/interior/column/card-row';
import type {} from '../../src/renderer/test-hooks';
import { FOV_DEG, type Orbit } from '../../src/renderer/view/camera-math';
import { standPose } from '../../src/renderer/view/stand-here';
import { textInside } from '../helpers/inside';
import { hideWindows } from './hidden';
import { killTree } from './leftover';

const appDir = fileURLToPath(new URL('../..', import.meta.url));
export type P3 = readonly [number, number, number];
type Px = readonly [number, number];

/** Where Layout's tools stand on the shelf: the button, and the kind in its list; null where it has one alone. */
const KINDS: Readonly<Partial<Record<InteriorAction, readonly [button: string, kind: string | null]>>> = {
  'interior.block': ['room', 'box'], 'interior.outline': ['room', 'corners'], 'interior.useShape': ['room', 'hull'], 'interior.corridor': ['hallway', null], 'interior.door': ['opening', 'door plain'], 'interior.opening': ['opening', 'gap'],
  'interior.platformBox': ['platform', 'box'], 'interior.platformCorners': ['platform', 'corners'], 'interior.wholeFloor': ['platform', 'floor'],
  'interior.window': ['window', 'wall'], 'interior.steps': ['between', 'stairs'], 'interior.lift': ['between', 'lift'], 'interior.markEntrance': ['wayIn', 'mark'],
};

/** What the tabs of one app have in common. */
interface Shared {
  /** Its data, the ships saved in it among them. */
  readonly data: string;
  /** The tab that is worked in: what main complains of is its. */
  now: InteriorApp | null;
  saves: number;
}
/** The ship as a step left it: its rooms and joints, and how many parts are drawn. */
interface Stamp {
  readonly record: string;
  readonly parts: number;
  /** Where its parts are, which tells a hull that was resized and a thing that was moved. */
  readonly places: number;
}
/** Preview's body as its worker last said, put on the page by a listener (watchWalker). */
declare global {
  var walker: { readonly room: string | null; readonly body: readonly number[]; readonly setting: string; readonly been: readonly (readonly number[])[] } | undefined;
}

/** What of a frame of Preview's is read. */
type WalkerFrame = { readonly room: string | null; readonly body: Float64Array; readonly setting: string };

export const plus = (a: P3, b: P3, k = 1): P3 => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k];
export const times = (a: P3, k: number): P3 => [a[0] * k, a[1] * k, a[2] * k];
export const dot = (a: P3, b: P3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export const cross = (a: P3, b: P3): P3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
export const far = (a: P3, b: P3 = [0, 0, 0]): number => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
/** The middle of all the corners of a thing's lines. */
export const middle = (g: Pick<api.Grab, 'lines' | 'at'>): P3 => {
  const all = g.lines.flat();
  return all.length ? all.reduce<P3>((m, p) => plus(m, p, 1 / all.length), [0, 0, 0]) : g.at;
};
/** A place on a wall: `t` of the way along its foot, `h` of the way up. */
export function onWall(g: api.Grab, t = 0.5, h = 0.5): P3 {
  const along = (l: readonly P3[]): P3 => {
    const all = l.slice(1).map((p, i) => far(p, l[i]!));
    let left = t * all.reduce((a, b) => a + b, 0);
    for (const [i, d] of all.entries()) {
      if (left <= d || i === all.length - 1) return plus(l[i]!, plus(l[i + 1]!, l[i]!, -1), d > 0 ? left / d : 0);
      left -= d;
    }
    return l[0]!;
  };
  const [foot, head] = [along(g.lines[0]!), along(g.lines[1]!)];
  return plus(foot, plus(head, foot, -1), h);
}

export class InteriorApp {
  /** What the page or main complained of: a case that ends with any has failed. */
  readonly complaints: string[] = [];
  /** Each step made here, with the ship as it was before it. */
  private readonly history: { readonly what: string; readonly before: Stamp }[] = [];
  private watched = false;
  private named = false;
  private constructor(readonly app: ElectronApplication, readonly win: Page, private readonly shared: Shared) {}

  /** The app on `file`, or on a new design, with its window at 1600 by 1000 and the Interior tab open. */
  static async start(file?: string): Promise<InteriorApp> {
    const data = mkdtempSync(join(tmpdir(), 'drydock-interior-'));
    const app = await electron.launch({
      args: ['.', ...(file ? [file] : []), ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      cwd: appDir,
      env: { ...process.env, DRYDOCK_USER_DATA: data, DRYDOCK_WATCH_PID: String(process.pid), DRYDOCK_TEST_HOOKS: '1', DRYDOCK_CHECK_BUFFERS: '1' } as Record<string, string>,
    });
    await hideWindows(app);
    const page = (): Page | undefined => app.windows().find((p) => p.url().endsWith('index.html'));
    if (!file) await expect.poll(() => app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.webContents.executeJavaScript('window.drydockShell.newDesign()').then(() => true, () => false)), { timeout: 30_000 }).toBe(true);
    await expect.poll(() => page() !== undefined, { timeout: 30_000 }).toBe(true);
    const shared: Shared = { data, now: null, saves: 0 };
    for (const s of ['stdout', 'stderr'] as const) app.process()[s]?.on('data', (b: Buffer) => void (/failed|views into larger/.test(String(b)) && shared.now?.complaints.push(String(b).trim())));
    return InteriorApp.on(app, page()!, shared);
  }
  /** A new, empty design in a tab of its own in the same app; the ones before stay behind it. */
  async fresh(): Promise<InteriorApp> {
    const had = new Set(this.app.windows());
    const page = (): Page | undefined => this.app.windows().find((p) => !had.has(p) && p.url().endsWith('index.html'));
    await this.app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]!.webContents.executeJavaScript('window.drydockShell.newDesign()'));
    await expect.poll(() => page() !== undefined, { timeout: 30_000 }).toBe(true);
    return InteriorApp.on(this.app, page()!, this.shared);
  }
  /** The Interior tab of a page, once it is ready. */
  private static async on(app: ElectronApplication, win: Page, shared: Shared): Promise<InteriorApp> {
    const it = (shared.now = new InteriorApp(app, win, shared));
    win.on('pageerror', (e) => it.complaints.push(String(e.stack ?? e)));
    win.on('console', (m) => void (['error', 'warning'].includes(m.type()) && it.complaints.push(m.text())));
    await expect.poll(() => win.evaluate(() => document.body.dataset.state), { timeout: 60_000 }).toBe('ready');
    await app.evaluate(({ BrowserWindow }) => {
      const w = BrowserWindow.getAllWindows()[0]!;
      w.unmaximize();
      w.setContentSize(1600, 1000);
    });
    await expect.poll(() => win.evaluate(() => innerWidth), { timeout: 10_000 }).toBe(1600);
    await it.tab(TEXT.interior.tab);
    await expect.poll(async () => (await it.now()) !== null, { timeout: 10_000 }).toBe(true);
    return it;
  }
  async close(): Promise<void> {
    await killTree(this.app.process());
    await this.app.close().catch(() => undefined);
    // Not rmSync: under Node 23 it gives up at once on a folder that a killed helper still holds, whatever its retries say.
    await rm(this.shared.data, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }

  async tab(name: string): Promise<void> {
    await this.win.getByText(name, { exact: true }).first().click();
  }
  /** The tab's state and the design's rooms record as they are now; null while another tab shows. */
  async now(): Promise<{ rooms: readonly string[]; link: string | null; floor: number | null; tool: string | null; record: api.RoomsEntry | null } | null> {
    const s = await this.win.evaluate(() => window.drydockTest!.interior());
    return s && { ...s, record: JSON.parse(s.record) as api.RoomsEntry | null };
  }
  ask<K extends InteriorKind>(ask: InteriorAsk<K>): Promise<{ ok: true; found: InteriorAsks[K]['answer'] }> {
    return this.win.evaluate((q) => window.drydockTest!.askInterior(q as never), ask as never) as never;
  }
  names = (): Promise<string[]> => this.win.evaluate(() => [...document.querySelectorAll('.sol-row[data-room-id] .sol-label')].map((r) => r.textContent!.trim()));
  async room(name: string): Promise<api.RoomRecord> {
    const r = Object.values((await this.now())?.record?.rooms ?? {}).find((x) => x.name === name);
    if (!r) throw new Error(`no room is called ${name}`);
    return r;
  }
  /** Each joint as "door Bridge-Mess", with the reason of a gap after it. */
  joints = async (): Promise<string[]> => {
    const e = (await this.now())!.record!;
    return Object.values(e.links).map((l) => `${l.kind} ${l.ends.map((x) => ('room' in x ? e.rooms[x.room]!.name : '?')).join('-')}${l.gap ? ` ${l.gap.why}` : ''}`).sort();
  };
  status = (): Promise<string> => this.win.locator('#status-message').innerText();
  panel = (group: keyof typeof TEXT.interior.groups): ReturnType<Page['locator']> => this.win.locator(`[data-group="interior-${group}"]`);

  /** Presses the button of the app's own question; answers what it asked. */
  async answer(button: number): Promise<string> {
    const q = (): Page | undefined => this.app.windows().find((p) => p.url().endsWith('question.html'));
    await expect.poll(() => q() !== undefined, { timeout: 10_000 }).toBe(true);
    const page = q()!;
    const b = page.locator(`button[data-index="${button}"]`);
    await b.waitFor();
    const words = await page.locator('#message').innerText();
    await b.click().catch(() => undefined); // the page goes with the click
    return words;
  }

  // ------------------------------------------------------------------ the pointer, by places in the ship

  async px(p: P3): Promise<[number, number]> {
    const box = (await this.win.locator('#view canvas').boundingBox())!;
    const q = await this.win.evaluate((v) => window.drydockTest!.project(v), [...p] as [number, number, number]);
    const at: [number, number] = [box.x + q[0], box.y + q[1]];
    if (at[0] < box.x || at[1] < box.y || at[0] > box.x + box.width || at[1] > box.y + box.height) throw new Error(`${p.join(', ')} is outside the view`);
    return at;
  }
  /** Rests on `p` as a hand would, so that what a tool asks about it is there. */
  async hover(p: P3): Promise<Px> {
    const at = await this.px(p);
    await this.win.mouse.move(at[0] - 9, at[1] - 7);
    await this.frames();
    await this.win.mouse.move(at[0], at[1]);
    await this.win.waitForTimeout(250);
    return at;
  }
  async click(p: P3): Promise<void> {
    const at = await this.hover(p);
    await this.win.mouse.click(at[0], at[1]);
    await this.win.waitForTimeout(150);
  }
  /** A left drag from `a` to `b`; `keep` false leaves the button down. */
  async drag(a: P3, b: P3, keep = true): Promise<void> {
    const [from, to] = [await this.hover(a), await this.px(b)];
    await this.win.mouse.down();
    for (let i = 1; i <= 8; i++) {
      await this.win.mouse.move(from[0] + ((to[0] - from[0]) * i) / 8, from[1] + ((to[1] - from[1]) * i) / 8);
      await this.frames();
    }
    if (keep) await this.win.mouse.up();
  }
  /** From straight above, `out` steps of the wheel further off. */
  async fromAbove(out = 5): Promise<void> {
    const box = (await this.win.locator('#view canvas').boundingBox())!;
    await this.win.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    for (let i = 0; i < out; i++) await this.win.mouse.wheel(0, 200);
    // With Num Lock on, as people have it: Playwright's own Numpad7 is Home, which a list with the keys takes for its first row.
    const cdp = await this.win.context().newCDPSession(this.win);
    const key = { code: 'Numpad7', key: '7', windowsVirtualKeyCode: 103, isKeypad: true, location: 3 };
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', text: '7', ...key });
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', ...key });
    await cdp.detach();
    let last = '';
    await expect.poll(async () => {
      const now = JSON.stringify(await this.win.evaluate(() => window.drydockTest!.project([1, 1, 0])));
      const still = now === last;
      last = now;
      return still;
    }, { timeout: 10_000, interval: 150 }).toBe(true);
  }
  key = (k: string): Promise<void> => this.win.keyboard.press(k);
  frames = (): Promise<void> => this.win.evaluate(() => new Promise<void>((r) => requestAnimationFrame(() => requestAnimationFrame(() => r()))));
  /** Turns the switch over the view. */
  job = (j: InteriorJob): Promise<void> => this.win.click(`.job-switch [data-job="${j}"]`);
  async tool(a: InteriorAction): Promise<void> {
    await this.job(INTERIOR_ENTRIES.find((e) => e.action === a)!.job);
    const kind = KINDS[a];
    if (!kind) return this.win.click(`#shelf-interior [data-action="${a}"]`);
    // Layout's buttons list their kinds; a press on one whose tool is open puts that away first.
    const [button, id] = kind;
    await this.listOf(button);
    if (id === null) return;
    await this.win.locator(`.floating-menu button[data-id="${id}"]`).click();
  }
  /** Presses a button of the shelf: its list of kinds, or the one it has. */
  private async listOf(button: string): Promise<void> {
    const b = this.win.locator(`#shelf-interior [data-button="${button}"]`);
    if ((await b.getAttribute('aria-pressed')) === 'true') await b.click();
    await b.click();
  }
  /** The head of the picked rooms' card: name, size, note and what is done with them. */
  head = (): Locator => this.win.locator('.room-card > .room-panel');
  /** A row of the card, opened. */
  async card(row: CardRowId): Promise<Locator> {
    const at = this.win.locator(`.card-row[data-row="${row}"]`);
    await at.waitFor({ state: 'visible', timeout: 10_000 });
    if (await at.evaluate((e) => e.classList.contains('closed'))) await at.locator('.card-row-head').click();
    return at.locator('.card-row-body');
  }

  // ------------------------------------------------------------------ whole steps

  async rename(name: string): Promise<void> {
    const field = this.head().locator('input').first();
    await field.fill(name);
    await field.press('Enter');
    await expect.poll(this.names, { timeout: 10_000 }).toContain(name);
  }
  async pick(name: string): Promise<void> {
    await this.win.locator('.sol-row', { hasText: name }).first().click();
    await expect.poll(async () => (await this.now())!.rooms.length, { timeout: 5_000 }).toBe(1);
  }
  /** Ctrl+Z or Ctrl+Shift+Z until `until` holds, `most` times. */
  async steps(k: 'Control+z' | 'Control+Shift+z', most: number, until: () => Promise<boolean>): Promise<number> {
    for (let n = 1; n <= most; n++) {
      await this.key(k);
      await this.win.waitForTimeout(250);
      if (await until()) return n;
    }
    throw new Error(`${k} ${most} times wasn't enough`);
  }

  // ------------------------------------------------------------------ rooms by hand: where to look and where to aim

  /** Looks at `at` from the way `from` (from it to the eye), `high` feet of the ship from the view's foot to its head. The ship is shown whole, unless `cut` leaves it cut over the floor shown. */
  async look(at: P3, from: P3, high: number, cut = false): Promise<void> {
    if (!cut) {
      const whole = this.win.locator('.sol-root button', { hasText: TEXT.interior.floors.whole });
      if ((await whole.isVisible()) && (await whole.isEnabled())) await whole.click();
    }
    const [x, y, z] = times(from, 1 / far(from));
    const level = Math.hypot(x, y);
    await this.orbit({ target: [...at], distance: high / (2 * Math.tan((FOV_DEG * Math.PI) / 360)), yaw: level > 1e-6 ? Math.atan2(x, y) : Math.PI, pitch: Math.max(-1.5697, Math.min(1.5697, Math.atan2(z, level))), ortho: true });
  }
  /** Puts the camera there: the hook that draws a picture for the parity cases leaves it where it drew. */
  private async orbit(o: Orbit): Promise<void> {
    await this.win.evaluate((x) => void window.drydockTest!.litPixels(x, []), o);
    await this.frames();
  }
  async rooms(): Promise<Readonly<Record<string, api.RoomRecord>>> {
    return (await this.now())?.record?.rooms ?? {};
  }
  async record(room: string): Promise<api.RoomRecord> {
    const r = (await this.rooms())[room];
    if (!r) throw new Error(`there is no ${room} any more`);
    return r;
  }
  async links(): Promise<Readonly<Record<string, api.RoomLink>>> {
    return (await this.now())?.record?.links ?? {};
  }
  /** What the pointer would take, by its name, where it is now; null where the room has no such thing. It is asked by the record alone. */
  async thingOr(room: string, of: string, o: Pick<api.GrabAsk, 'whole' | 'stretch' | 'space'> = {}): Promise<api.Grab | null> {
    const rooms = (await this.now())!.record!;
    return api.roomGrab(api.newDesign('spacecraft', 'Aim'), { ...api.EMPTY_COMPANION, rooms }, { at: [0, 0, 0], toward: [0, 0, 1], nearFt: 0, room, of, ...o });
  }
  async thing(room: string, of: string, o: Pick<api.GrabAsk, 'whole' | 'stretch' | 'space'> = {}): Promise<api.Grab> {
    const g = await this.thingOr(room, of, o);
    if (!g) throw new Error(`${room} has no ${of} to aim at`);
    return g;
  }
  /** The names a room's walls have in its record. */
  private async wallNames(room: string): Promise<readonly string[]> {
    const { seen } = await this.record(room);
    if (seen.kind === 'pieces') return seen.pieces.flatMap((p) => p.outline.map((_, i) => `${p.id}.${i}`));
    if (seen.kind === 'run') return seen.run.legs.flatMap((l) => [`${l.id}.left`, `${l.id}.right`]);
    throw new Error(`${room} has no walls with names`);
  }
  /** The whole wall of a room that is out farthest the way `way`; `piece`: of this piece alone. */
  async wall(room: string, way: P3, piece?: string): Promise<api.Grab> {
    const names = (await this.wallNames(room)).filter((n) => !piece || n.startsWith(`${piece}.`));
    const all = (await Promise.all(names.map((n) => this.thingOr(room, n, { whole: true })))).filter((g) => g !== null);
    const w = all.filter((g) => dot(g.out, way) > 0.9).sort((a, b) => dot(middle(b), way) - dot(middle(a), way))[0];
    if (!w) throw new Error(`${room} has no wall toward ${way.join(', ')}`);
    return w;
  }

  // ------------------------------------------------------------------ rooms by hand: steps

  private async stamp(): Promise<Stamp> {
    return this.win.evaluate(() => {
      const { record, places } = window.drydockTest!.ship();
      return { record, places, parts: window.drydockTest!.drawnParts().length };
    });
  }
  /** Runs what is to be one step of undo, and waits for it. */
  async step(what: string, run: () => Promise<unknown>): Promise<void> {
    const before = await this.stamp();
    await run();
    const same = (a: Stamp): boolean => a.record === before.record && a.parts === before.parts && a.places === before.places;
    await expect.poll(async () => !same(await this.stamp()), { timeout: 20_000 }).toBe(true).catch(async () => {
      throw new Error(`nothing came of ${what}; the status bar says: ${await this.status()}`);
    });
    this.history.push({ what, before });
    await this.settled();
  }
  /** A step that changes neither rooms nor parts, as a group's: it is counted for `takenBack`, and whoever makes it looks whether it came. */
  async unseen(what: string, run: () => Promise<unknown>): Promise<void> {
    const before = await this.stamp();
    await run();
    this.history.push({ what, before });
  }
  /** The list of rooms is of the ship as it is now, and nothing is on its way. */
  async settled(): Promise<void> {
    await expect.poll(async () => (await this.ask<'rooms'>({ kind: 'rooms' }))?.ok ?? true, { timeout: 20_000 }).toBe(true);
    await this.win.waitForTimeout(150);
    await this.frames();
  }
  /** Runs a step that makes rooms; answers the keys of the new ones, the oldest first. */
  async making(what: string, run: () => Promise<unknown>): Promise<readonly string[]> {
    const had = Object.keys(await this.rooms());
    await this.step(what, run);
    const number = (k: string): number => Number(k.split('-').at(-1));
    return Object.keys(await this.rooms()).filter((k) => !had.includes(k)).sort((a, b) => number(a) - number(b));
  }
  /** One Ctrl+Z for each step made here leaves the ship as it was before that step, back to the empty design; then all of it again. */
  async takenBack(): Promise<void> {
    const whole = await this.stamp();
    const box = (await this.win.locator('#view canvas').boundingBox())!;
    await this.win.mouse.move(box.x + 12, box.y + box.height - 12);
    for (const [i, s] of [...this.history.entries()].reverse())
      await this.key('Control+z').then(() => expect.poll(() => this.stamp(), { timeout: 15_000, message: `Ctrl+Z on step ${i + 1} of ${this.history.length}, ${s.what}` }).toEqual(s.before));
    for (const next of [...this.history.slice(1).map((s) => s.before), whole])
      await this.key('Control+Shift+z').then(() => expect.poll(() => this.stamp(), { timeout: 15_000, message: 'a step made again' }).toEqual(next));
    await this.settled();
  }

  /** The one line at the pointer: what a pull there would mean, or while something is held what it will be. Empty for none. */
  async line(): Promise<string> {
    return this.win.evaluate(() => {
      const seen = (e: HTMLElement | null): string => (e && !e.hidden ? (e.textContent ?? '') : '');
      return seen(document.querySelector<HTMLElement>('.hands-line')) || seen(document.querySelector<HTMLElement>('#tooltip.pointed'));
    });
  }
  /** Takes what is at `at` and pulls it by `by`, one step; `keys` are held from the press on (Control sets it free of steps and of what it would catch). Answers the line as it was let go. */
  async pull(at: P3, by: P3, keys: readonly string[] = []): Promise<string> {
    return this.along([at, plus(at, by)], keys);
  }
  /** The same along places one after the other, as a ring is dragged round. */
  async along(places: readonly P3[], keys: readonly string[] = []): Promise<string> {
    const what = `the pull from ${places[0]!.map((x) => x.toFixed(1)).join(', ')} to ${places.at(-1)!.map((x) => x.toFixed(1)).join(', ')}`;
    const px = await Promise.all(places.map((p) => this.px(p)));
    await this.hover(places[0]!);
    const offered = await this.line();
    if (!offered) throw new Error(`${what}: nothing is offered there`);
    let said = '';
    const { mouse, keyboard } = this.win;
    await this.step(`${what} (${offered})`, async () => {
      await mouse.down();
      try {
        for (const [i, to] of px.slice(1).entries()) {
          const [from, n] = [px[i]!, px.length > 2 ? 2 : 8];
          for (let k = 1; k <= n; k++) {
            await mouse.move(from[0] + ((to[0] - from[0]) * k) / n, from[1] + ((to[1] - from[1]) * k) / n);
            if (i === 0 && k === 1) for (const key of keys) await keyboard.down(key);
            await this.frames();
          }
        }
        // The points to catch on come from the worker, and the place is worked out again with them.
        await this.win.waitForTimeout(400);
        said = await this.line();
        if (await this.win.locator('.hands-line.wrong:visible').count()) {
          await this.key('Escape');
          throw new Error(`${what} is refused: ${said}`);
        }
      } finally {
        await mouse.up();
        for (const key of keys) await keyboard.up(key);
      }
    });
    return said;
  }
  /** Drags a room out of empty space, from corner to corner on the ship's zero height or the floor shown. The first one of all answers how rooms come: with plain walls. */
  async drawRoom(a: readonly [number, number], b: readonly [number, number], on?: number): Promise<string> {
    const z = on ?? (await this.now())!.floor ?? 0;
    const [room] = await this.making('a room drawn', async () => {
      await this.drag([a[0], a[1], z], [b[0], b[1], z]);
    });
    return room!;
  }
  /** Lets go of everything: tools, things and rooms. */
  async nothing(): Promise<void> {
    for (let i = 0; i < 3; i++) await this.key('Escape');
    await this.frames();
  }
  /** Picks rooms by a click on their rows. */
  async pickRooms(...rooms: readonly string[]): Promise<void> {
    for (const [i, r] of rooms.entries()) await this.win.locator(`.sol-row[data-room-id="${r}"]`).click(i ? { modifiers: ['Shift'] } : {});
    await expect.poll(async () => [...(await this.now())!.rooms].sort(), { timeout: 5_000 }).toEqual([...rooms].sort());
  }
  /** Clicks what is written there on an opened row of the card. */
  async press(row: CardRowId, words: string): Promise<void> {
    await (await this.card(row)).getByText(words, { exact: true }).first().click();
  }
  /** A right click at `at`, and the entry of that name in the menu. */
  async menu(at: P3, id: string): Promise<void> {
    const [x, y] = await this.hover(at);
    await this.win.mouse.click(x, y, { button: 'right' });
    await this.win.locator(`.floating-menu button[data-id="${id}"]`).click();
  }
  /** Opens a kind of one of the shelf's buttons, in the job that shows it. */
  async kind(job: InteriorJob, button: string, id: string): Promise<void> {
    await this.job(job);
    await this.listOf(button);
    if ((await this.win.locator(`#shelf-interior [data-button="${button}"]`).getAttribute('aria-haspopup')) === null) return;
    await this.win.locator(`.floating-menu button[data-id="${id}"]`).click();
  }

  /** G on what is picked, from a place on it: by `by`, kept to an axis by its key. With 'Shift+D' or 'Alt+D' it is a copy that moves. */
  async carry(at: P3, by: P3, o: { readonly axis?: 'x' | 'y' | 'z'; readonly key?: 'g' | 'Shift+D' | 'Alt+D' } = {}): Promise<void> {
    const [from, to] = [await this.hover(at), await this.px(plus(at, by))];
    await this.step(`${o.key ?? 'G'} by ${by.map((x) => x.toFixed(1)).join(', ')}`, async () => {
      await this.key(o.key ?? 'g');
      if (o.axis) await this.key(o.axis);
      await this.glide([from, to]);
      await this.key('Enter');
    });
  }
  /** S on what is picked: the pointer goes from near its middle outward until it is `k` times as large. */
  async grow(pivot: P3, k: number): Promise<void> {
    const [x, y] = await this.px(pivot);
    const near = k >= 1 ? 50 : 50 / k;
    await this.win.mouse.move(x + near, y);
    await this.frames();
    await this.step(`S by ${k}`, async () => {
      await this.key('s');
      await this.glide([[x + near, y], [x + near * k, y]]);
      await this.key('Enter');
    });
  }
  /** R on what is picked, about an axis that points at the viewer: the pointer goes round `pivot`, over 0 against the clock. It catches at whole steps by itself. */
  async turn(pivot: P3, axis: 'x' | 'y' | 'z', deg: number): Promise<void> {
    const [x, y] = await this.px(pivot);
    const at = (d: number): Px => [x + 160 * Math.cos((d * Math.PI) / 180), y - 160 * Math.sin((d * Math.PI) / 180)];
    await this.win.mouse.move(...at(0));
    await this.frames();
    await this.step(`R by ${deg}`, async () => {
      await this.key('r');
      await this.key(axis);
      await this.glide(Array.from({ length: Math.ceil(Math.abs(deg) / 15) + 1 }, (_, i, all = Math.ceil(Math.abs(deg) / 15)) => at((deg * i) / all)));
      await this.key('Enter');
    });
  }
  private async glide(px: readonly Px[]): Promise<void> {
    for (const [i, to] of px.slice(1).entries()) {
      for (let k = 1; k <= 4; k++) await this.win.mouse.move(px[i]![0] + ((to[0] - px[i]![0]) * k) / 4, px[i]![1] + ((to[1] - px[i]![1]) * k) / 4);
      await this.frames();
    }
    await this.win.waitForTimeout(250);
  }

  // ------------------------------------------------------------------ rooms by hand: the ship as it is saved, and walked

  /** The bytes that Save As writes to `path`. */
  async savedAs(path: string): Promise<Buffer> {
    await this.app.evaluate(({ dialog }, p) => {
      dialog.showSaveDialog = (async () => ({ canceled: false, filePath: p })) as unknown as typeof dialog.showSaveDialog;
    }, path);
    await this.key('Control+Shift+S');
    // A file is put in place whole, so once it is there it is all there.
    await expect.poll(() => existsSync(path) && readFileSync(path).length > 0, { timeout: 30_000 }).toBe(true);
    return readFileSync(path);
  }
  /** The ship as Save As writes it, read again. */
  async saved(): Promise<api.Design> {
    const before = await this.stamp();
    const path = join(this.shared.data, `by-hand-${++this.shared.saves}.SoH`);
    await this.savedAs(path);
    await expect.poll(() => textInside(path) !== null, { timeout: 30_000 }).toBe(true);
    // The first save names the ship after its file, and that is a step of its own (document.ts, firstSave).
    if (!this.named) {
      this.named = true;
      await expect.poll(async () => (await this.win.evaluate(() => window.drydockTest!.ship().name)) !== '', { timeout: 15_000 }).toBe(true);
      this.history.push({ what: 'the name that the first save gives', before });
      await this.settled();
    }
    return api.loadDesign(new Uint8Array(readFileSync(path)));
  }

  /** Preview's frames are listened to from here on, and the page has the focus that Preview needs, hidden or not. */
  private async watchWalker(): Promise<void> {
    if (this.watched) return;
    this.watched = true;
    await (await this.win.context().newCDPSession(this.win)).send('Emulation.setFocusEmulationEnabled', { enabled: true });
    await this.win.evaluate(() => {
      const post = Worker.prototype.postMessage;
      Worker.prototype.postMessage = function (this: Worker, ...a: unknown[]) {
        if ((a[0] as { type?: string }).type === 'enter')
          this.addEventListener('message', (e: MessageEvent<{ frame?: WalkerFrame; entered?: { frame: WalkerFrame } }>) => {
            const f = e.data.frame ?? e.data.entered?.frame;
            if (!f) return;
            const [body, been] = [Array.from(f.body), globalThis.walker?.been ?? []];
            const last = been.at(-1);
            // Every half foot is enough to say where they were.
            const on = last && Math.hypot(body[3]! - last[3]!, body[7]! - last[7]!, body[11]! - last[11]!) < 0.5;
            globalThis.walker = { room: f.room, body, setting: f.setting, been: on ? been : [...been, body] };
          });
        return post.apply(this, a as Parameters<typeof post>);
      } as typeof post;
    });
  }
  /** Everywhere the body has been since Preview began, the newest last. */
  private async walked(): Promise<readonly { readonly at: P3; readonly up: P3 }[]> {
    const all = await this.win.evaluate(() => globalThis.walker?.been ?? []);
    return all.map((m) => ({ at: [m[3]!, m[7]!, m[11]!], up: [m[2]!, m[6]!, m[10]!] }));
  }
  /** Where the body in Preview is, and its up; null before the first frame. */
  async walker(): Promise<{ readonly room: string | null; readonly at: P3; readonly up: P3 } | null> {
    const w = await this.win.evaluate(() => globalThis.walker ?? null);
    const m = w?.body;
    return m ? { room: w.room, at: [m[3]!, m[7]!, m[11]!], up: [m[2]!, m[6]!, m[10]!] } : null;
  }
  /** Preview, begun with the feet at `feet` and the eyes toward `ahead`: over a planet, as a ship with no life support has no gravity in space; in the air, as one with no hull can't stand on the ground. */
  async enter(feet: P3, ahead: P3, up: P3 = [0, 0, 1]): Promise<void> {
    await this.preview(feet, ahead, up);
    const setting = (): Promise<string | undefined> => this.win.evaluate(() => globalThis.walker?.setting);
    if ((await setting()) === 'air') return;
    // It is chosen once, and the app keeps it for the next time.
    for (let was = await setting(); was !== 'air'; was = await setting()) {
      await this.key('g');
      await expect.poll(setting, { timeout: 30_000 }).not.toBe(was);
    }
    await this.leave();
    await this.preview(feet, ahead, up);
  }
  private async preview(feet: P3, ahead: P3, up: P3): Promise<void> {
    await this.nothing();
    await this.watchWalker();
    await this.orbit(standPose(feet, plus(ahead, feet, -1), 5, up[2] > 1 - 1e-9 ? undefined : up));
    await this.win.evaluate(() => void (globalThis.walker = undefined));
    await this.key('F5');
    await expect.poll(() => this.win.evaluate(() => document.body.dataset.preview), { timeout: 30_000 }).toBe('running');
    await expect.poll(async () => (await this.walker()) !== null, { timeout: 10_000 }).toBe(true);
  }
  async leave(): Promise<void> {
    const state = (): Promise<string | undefined> => this.win.evaluate(() => document.body.dataset.preview);
    // The first Esc lets the mouse go, the next one leaves.
    for (let i = 0; i < 4 && (await state()) !== undefined; i++) {
      await this.key('Escape');
      await this.win.waitForTimeout(300);
    }
    await expect.poll(state, { timeout: 10_000 }).toBeUndefined();
  }
  /** Somebody put down there is held by the floor: after a moment they are still at it, their head up as it has it. */
  async stands(feet: P3, up: P3 = [0, 0, 1]): Promise<void> {
    const side = Math.abs(up[2]) < 0.9 ? cross([0, 0, 1], up) : cross([0, 1, 0], up);
    await this.enter(feet, plus(feet, side, 5), up);
    try {
      await this.win.waitForTimeout(700);
      const w = (await this.walker())!;
      const told = `put down at ${feet.map((x) => x.toFixed(1)).join(', ')}, they are at ${w.at.map((x) => x.toFixed(1)).join(', ')} in ${w.room}`;
      expect(far(w.at, feet), told).toBeLessThan(7);
      expect(dot(w.up, up), `${told}, with another up`).toBeGreaterThan(0.9);
    } finally {
      await this.leave();
    }
  }
  /** One stretch of a way that turns: from `from` as far as `to` is, or until they were turned over to another floor; answers where the feet are then, and the up there. */
  async stretch(from: P3, to: P3, up: P3): Promise<{ readonly at: P3; readonly up: P3 }> {
    const far1 = far(from, to);
    await this.enter(from, to, up);
    try {
      await this.win.keyboard.down('KeyW');
      const start = (await this.walker())!.at;
      const there = async (): Promise<boolean> => ((w) => far(w.at, start) > far1 * 0.9 || dot(w.up, up) < -0.95)((await this.walker())!);
      await expect.poll(there, { timeout: 15_000, interval: 50 }).toBe(true).catch(async () => {
        const been = (await this.walked()).map((w) => `${w.at.map((x) => x.toFixed(1)).join(' ')} up ${w.up.map((x) => x.toFixed(1)).join(' ')}`);
        throw new Error(`from ${from.map((x) => x.toFixed(1)).join(', ')} toward ${to.map((x) => x.toFixed(1)).join(', ')} they only come to ${been.join('; ')}`);
      });
      const w = (await this.walker())!;
      return { at: plus(w.at, w.up, -3.1), up: w.up };
    } finally {
      await this.win.keyboard.up('KeyW');
      await this.leave();
    }
  }
  /** Somebody walks straight on from one place toward another until `there` says that they have arrived; by itself, within 4 ft of it across the floor. */
  async walk(from: P3, to: P3, o: { readonly up?: P3; readonly crouched?: boolean; readonly there?: (w: { readonly at: P3; readonly up: P3 }) => boolean } = {}): Promise<void> {
    const arrived = o.there ?? ((w) => {
      const d = plus(to, w.at, -1);
      const over = dot(d, w.up);
      return far(plus(d, w.up, -over)) < 4 && Math.abs(over) < 7;
    });
    await this.enter(from, to, o.up);
    try {
      if (o.crouched) await this.win.keyboard.down('CapsLock');
      await this.win.keyboard.down('KeyW');
      let last = '';
      await expect.poll(async () => {
        const w = (await this.walker())!;
        last = `${w.at.map((x) => x.toFixed(1)).join(', ')} in ${w.room}`;
        return (await this.walked()).some(arrived);
      }, { timeout: 30_000, interval: 100 }).toBe(true).catch(() => {
        throw new Error(`from ${from.map((x) => x.toFixed(1)).join(', ')} nobody gets to ${to.map((x) => x.toFixed(1)).join(', ')}: they stop at ${last}`);
      });
    } finally {
      await this.win.keyboard.up('KeyW');
      if (o.crouched) await this.win.keyboard.up('CapsLock');
      await this.leave();
    }
  }

  /** Somebody walks from one place toward another for some seconds and is stopped on the way: on the same floor, over `least` ft short of it. */
  async held(from: P3, to: P3, least: number): Promise<void> {
    await this.enter(from, to);
    try {
      const start = (await this.walker())!.at;
      await this.win.keyboard.down('KeyW');
      let last = start;
      // They have stopped once a second brings them no further.
      await expect.poll(async () => {
        const at = (await this.walker())!.at;
        const still = far(at, last) < 0.05 && far(at, start) > 1;
        last = at;
        return still;
      }, { timeout: 30_000, interval: 1000 }).toBe(true);
      const told = `from ${from.map((x) => x.toFixed(1)).join(', ')} toward ${to.map((x) => x.toFixed(1)).join(', ')} they come to ${last.map((x) => x.toFixed(1)).join(', ')}`;
      expect(Math.abs(last[2] - start[2]), told).toBeLessThan(1);
      expect(far([last[0], last[1], 0], [to[0], to[1], 0]), told).toBeGreaterThan(least);
    } finally {
      await this.win.keyboard.up('KeyW');
      await this.leave();
    }
  }
  /** Whether a box of this size, [width, length, height], comes into a room of the ship as it is saved. */
  async fits(room: string, box: P3): Promise<api.BayFit> {
    const design = await this.saved();
    const { companion } = api.readCompanion(textInside(join(this.shared.data, `by-hand-${this.shared.saves}.SoH`))!);
    return api.bayFit(design, companion, room, { box });
  }

  /** A picture of the window, in $INTERIOR_SHOTS. */
  async shot(name: string): Promise<void> {
    const dir = process.env.INTERIOR_SHOTS;
    if (!dir) return;
    mkdirSync(dir, { recursive: true });
    await this.win.screenshot({ path: join(dir, `${name}.png`) });
  }
}

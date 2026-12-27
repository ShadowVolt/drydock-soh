// SPDX-License-Identifier: MIT
// The hands without a window: the real Hands, HeldThing, Marks and InteriorState over a host that keeps what is previewed, asked and made, and a view that is looked at
// straight on, ten pixels to the foot. What the core would say of a place and of a pull is the test's to give (`core`), and what lies under the pointer too (`under`): a file
// that uses this mocks '@drydock-soh/core/api', '../src/renderer/view/landing' and '../src/renderer/view/picking' with `coreMock` and `landingMock`.
import * as THREE from 'three';
import { vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { InteriorDeps, Px } from '../../src/renderer/interior/deps';
import { PreviewBoard } from '../../src/renderer/interior/drag';
import { bothSides, setBothSides } from '../../src/renderer/interior/hands/both-sides';
import { Hands } from '../../src/renderer/interior/hands/hands';
import { HeldThing } from '../../src/renderer/interior/hands/held';
import { InteriorState } from '../../src/renderer/interior/state';
import type { InteriorJob } from '../../src/shared/interior-menu';
import { FakeEl, installFakeDom } from './fake-dom';
import { shownParts } from './shown-parts';

/** Feet to pixels. */
export const PX = 10;
const SIZE = [800, 600] as const;

/** A wall of room-1 as the core gives it: `wide` ft at the ship's middle, 8 ft high, its way out +x. The view looks along -z, so x goes right and y up on the screen. */
export const wall = (o: Partial<api.Grab> = {}, wide = 8): api.Grab => ({
  held: 'wall', room: 'room-1', of: 'p1.1', at: [10, 0, 4], out: [1, 0, 0], up: [0, 0, 1], stretch: [-wide / 2, wide / 2],
  lines: [[[10, -wide / 2, 0], [10, wide / 2, 0]], [[10, -wide / 2, 8], [10, wide / 2, 8]]], found: false, whole: false, ...o,
});
export const means = (o: Partial<api.PullMeans> = {}): api.PullMeans => ({ what: 'bay', others: ['hallway', 'room'], feet: 6, joins: null, walked: null, why: null, ...o });

const settled = async (): Promise<void> => {
  for (let i = 0; i < 6; i++) await new Promise((r) => setTimeout(r, 0));
};

/** `core`: the three questions, as mocks. `under`: what the view's ray meets, in place of a ship. */
export async function handsRig(core: { roomGrab: ReturnType<typeof vi.fn>; pullMeans: ReturnType<typeof vi.fn>; pullMade: ReturnType<typeof vi.fn> }, o: { readonly rows?: readonly { readonly id: string; readonly own: readonly number[] }[]; readonly rooms?: Record<string, unknown> } = {}) {
  const dom = installFakeDom();
  const g = globalThis as Record<string, unknown>;
  const answers: number[] = [];
  const asked: string[] = [];
  g.window = Object.assign(new EventTarget(), { drydock: { ask: async (q: { message: string }) => (asked.push(q.message), answers.shift() ?? 0) } });
  const heard = new Set<() => void>();
  const made: { readonly label: string; readonly edits: readonly api.Edit[] }[] = [];
  const previewed: (readonly api.Edit[])[] = [];
  const told: string[] = [];
  let refuses: string | null = null;
  let step = 0;
  const row = (r: { readonly id: string; readonly own: readonly number[] }): unknown => ({ name: r.id, kind: 'room', key: r.id.startsWith('read:') ? null : r.id, parts: r.own, contents: r.own, floorFt: 0, plan: null, worst: null, ...r });
  const view = { rooms: (o.rows ?? [{ id: 'room-1', own: [11] }]).map(row), floors: [], problems: [], lost: [] };
  const host = {
    mark: 'm0', design: api.newDesign('spacecraft', 'Rig'), companion: { ...api.EMPTY_COMPANION, rooms: { rooms: o.rooms ?? {}, links: {} } } as unknown as api.Companion,
    onChange: (fn: () => void) => (heard.add(fn), () => void heard.delete(fn)),
    tell: (m: { type: string; on?: boolean }) => void told.push(`${m.type} ${m.on}`),
    interior: vi.fn(async (q: { kind: string }) => (q.kind === 'rooms' ? { ok: true, found: view } : { stale: true })),
    preview: vi.fn(async (edits: readonly api.Edit[]) => (previewed.push(edits), refuses === null ? { ok: true, edits } : { ok: false, refused: refuses })),
    edit: vi.fn(async (label: string, edits: readonly api.Edit[]) => {
      if (refuses !== null) throw Object.assign(new Error(refuses), { name: 'SohError' });
      made.push({ label, edits });
      stepped();
      return { notes: [], warnings: [] };
    }),
    undo: vi.fn(async () => (stepped(), null)),
    redo: vi.fn(async () => (stepped(), null)),
  };
  const stepped = (): void => {
    host.mark = `m${++step}`;
    for (const fn of [...heard]) fn();
  };
  const element = new FakeEl('div');
  const said: string[] = [];
  const draws = new Set<() => void>();
  const picked: { ids: number[]; alone: boolean } = { ids: [], alone: false };
  const viewport = {
    orbit: {}, cssSize: SIZE, invalidate: () => undefined, onAfterRender: () => () => undefined, inFront: () => true, feetPerPixelAt: () => 1 / PX,
    project: (p: api.Vec3): Px => [SIZE[0] / 2 + p[0] * PX, SIZE[1] / 2 - p[1] * PX],
    ray: (px: Px) => new THREE.Ray(new THREE.Vector3((px[0] - SIZE[0] / 2) / PX, (SIZE[1] / 2 - px[1]) / PX, 100), new THREE.Vector3(0, 0, -1)),
    basis: () => ({ right: [1, 0, 0], up: [0, 1, 0], toward: [0, 0, 1] }),
  };
  let job: InteriorJob = 'layout';
  const pane = {
    element, viewport, mode: 'object', edit: { on: false }, activeTool: 'select', pointer: null, busy: () => false,
    onDraw: (fn: () => void) => (draws.add(fn), () => void draws.delete(fn)),
    // Nothing is drawn, and nothing is cut away.
    scene: { root: new THREE.Group(), object: () => null, boxOf: () => null, glass: () => false, gameSide: () => null, behindPreview: () => false, clipPlanes: (): THREE.Plane[] => [] },
    shown: shownParts(() => host), toolPreview: { show: () => undefined },
    things: { mainOf: (id: number) => id, at: (id: number) => ({ ids: [id] }), clicked: () => undefined },
  };
  const state = new InteriorState({ host: () => host as never });
  const ctx = {
    session: { host, onState: () => () => undefined }, view: pane, units: () => 'ft', status: (t: string) => void said.push(t),
    selection: { get ids() { return picked.ids; }, set: (ids: number[], alone = false) => { Object.assign(picked, { ids: [...ids], alone }); if (ids.length) state.pickRooms([]); } },
    jobs: { interior: { get now() { return job; } } },
  };
  const held = new HeldThing();
  const overlay = new THREE.Group();
  const previews = new PreviewBoard();
  let hands: Hands | null = null;
  const d = { ctx, state, host: () => host, surface: () => null, previews, overlay, held, pull: (to: api.PullTo) => hands!.pull(to), instead: (w: api.As) => hands!.instead(w) } as unknown as InteriorDeps;
  hands = new Hands(d, held);
  const all = hands;
  state.onChange((what) => all.update(what));
  host.onChange(() => state.stepped());
  state.start();
  await settled();
  const mods = { ctrl: false, shift: false };
  return {
    d, state, held, hands: all, host, made, previewed, asked, answers, said, told, picked, element, core, previews, pane, overlay,
    setJob: (j: InteriorJob) => void (job = j),
    refuse: (why: string | null) => void (refuses = why),
    settle: settled,
    /** A step by somebody else. */
    stepped,
    /** Presses at `from`, goes to `to` in one move, and gives the drag. */
    press(from: Px, to: Px, m: Partial<typeof mods> = {}) {
      expectTaken(all.takes(from));
      const drag = all.start(from);
      drag?.move(to, { ...mods, ...m });
      return drag;
    },
    line: (): string => element.querySelector('.hands-line')?.textContent ?? '',
    /** The colors of the wide lines drawn under a name. */
    drawn(name: string): number {
      let n = 0;
      overlay.getObjectByName(name)?.traverse((x) => void (n += (x as THREE.Mesh).isMesh ? 1 : 0));
      return n;
    },
    end(): void {
      all.dispose();
      state.stop();
      if (bothSides()) setBothSides(false);
      dom.restore();
    },
  };
}
function expectTaken(is: boolean): void {
  if (!is) throw new Error('nothing there is taken by a press');
}
export type HandsRig = Awaited<ReturnType<typeof handsRig>>;
/** A key as the page gives it. */
export const key = (code: string): KeyboardEvent => ({ code, ctrlKey: false, altKey: false, metaKey: false, shiftKey: false, preventDefault: () => undefined, target: null }) as unknown as KeyboardEvent;

// SPDX-License-Identifier: MIT
// From the press to the step (renderer/interior/things): what hangs at the pointer is there before the click and is one step at it, and a picked thing that is dragged turns onto
// the surface under the pointer, catches on its neighbors, and is one step at the release. The rooms are bare, so the pointer meets them by their records; what is drawn is made
// up of the parts' own faces.
import * as api from '@drydock-soh/core/api';
import * as THREE from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AtPointer } from '../src/renderer/interior/things/at-pointer';
import { ThingGrips } from '../src/renderer/interior/things/drag-thing';
import { HangTool } from '../src/renderer/interior/things/hang-tool';
import { bareHit, sidesFrom } from '../src/renderer/view/room-surfaces';
import { partRows } from '../src/renderer/view/part-rows';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import { TEXT } from '../src/shared/text';
import { hullBox } from './helpers/column-ship';
import { installFakeDom } from './helpers/fake-dom';
import { furnishRig } from './helpers/furnish-rig';

vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => ({}), settingsSoFar: () => null, hallwayEnds: () => ({}) }));
let rooms: () => api.RoomsEntry | null = () => null;
/** A part that stands between the eye and the room. */
let inFront: { readonly part: number; readonly face: number; readonly point: api.Vec3; readonly normal: api.Vec3; readonly distance: number } | null = null;
vi.mock('../src/renderer/view/landing', async (real) => ({ ...(await real<object>()), surfaceHit: (_: unknown, ray: THREE.Ray, skip: ReadonlySet<number>) => (inFront && !skip.has(inFront.part) ? inFront : bareHit(rooms(), ray)) }));

let dom: ReturnType<typeof installFakeDom>;
const ends: (() => void)[] = [];
beforeEach(() => {
  dom = installFakeDom();
  // Snapping listens for Ctrl on the window.
  Object.assign(window, { addEventListener: () => undefined, removeEventListener: () => undefined });
});
afterEach(() => {
  inFront = null;
  for (const end of ends.splice(0).reverse()) end();
  dom.restore();
});

/** 20 by 20 ft and 10 high, its floor at z = -10. */
const HOLD = api.makeRoom({ starter: 'box', size: [20, 20, 10], frame: api.translation([0, 0, -10]) }, { name: 'Hold', surfaces: { floor: 'none', walls: 'none', ceiling: 'none' } });
const crate = (x: number, y: number): api.Edit => api.addPartOfType('Mesh', { faces: api.box([x, y, -10], [x + 2, y + 2, -8]) });
const NO_KEYS = { ctrl: false, shift: false };
const CTRL = { ctrl: true, shift: false };

async function hold(...more: api.Edit[]) {
  const t = await furnishRig([hullBox(), HOLD, ...more]);
  ends.push(() => t.end());
  rooms = () => t.host.companion.rooms ?? null;
  sidesFrom((key) => api.roomSides(t.host.companion, key));
  const corners = (id: number): number[] => api.facesOf(t.host.design, id).flatMap((f) => f.tris.flatMap((x) => x.flatMap((v) => [...v.pos])));
  const boxOf = (id: number): api.Box => {
    const c = corners(id);
    const on = (k: number): number[] => c.filter((_, i) => i % 3 === k);
    return { min: [0, 1, 2].map((k) => Math.min(...on(k))) as unknown as api.Vec3, max: [0, 1, 2].map((k) => Math.max(...on(k))) as unknown as api.Vec3 };
  };
  const drawn = (id: number): THREE.Mesh => {
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.BufferAttribute(new Float32Array(corners(id)), 3));
    return new THREE.Mesh(g);
  };
  let ray = new THREE.Ray();
  const { scene, viewport, shown } = t.view;
  Object.assign(scene, { object: drawn, frameBox: () => ({ min: [-20, -43, -14], max: [20, 43, 14] }), boxesOf: (ids: Iterable<number>) => new Map([...ids].map((id) => [id, boxOf(id)])), boxOf: () => null });
  // 20 pixels a foot, so that things catch within 0.4 ft.
  Object.assign(viewport, { ray: () => ray, feetPerPixelAt: () => 0.05, inFront: () => true, project: (p: api.Vec3) => [p[0] * 20, p[1] * 20 + p[2] * 20] });
  Object.assign(shown, { unpickable: () => new Set<number>() });
  Object.assign(t.view, { things: { at: (id: number) => ({ ids: [id], group: null }) } });
  const parts = (): number[] => partRows(t.host.design).map((p) => p.id);
  return { ...t, boxOf, parts, /** The pointer looks from inside the room at what is that way. */ look: (from: api.Vec3, way: api.Vec3) => void (ray = new THREE.Ray(new THREE.Vector3(...from), new THREE.Vector3(...way))) };
}
type Hold = Awaited<ReturnType<typeof hold>>;
const DOWN: api.Vec3 = [0, 0, -1];

describe('what hangs at the pointer', () => {
  function hang(t: Hold): HangTool {
    t.state.openTool('thing', { thing: { shape: 'box' } });
    const tool = new HangTool(t.d);
    ends.push(() => tool.dispose());
    return tool;
  }

  it('shows before the click, and the click is one step that undo takes back', async () => {
    const t = await hold();
    const tool = hang(t);
    const before = t.parts();
    const step = t.host.undoLabel;
    t.look([3, 3, -5], DOWN);
    tool.hover([1, 1]);
    await t.wait(6);
    expect(t.d.previews.now).not.toBeNull();
    expect([t.parts(), t.host.undoLabel]).toEqual([before, step]);
    expect(tool.click([1, 1])).toBe(true);
    await t.wait(6);
    const [made, ...rest] = t.parts().filter((id) => !before.includes(id));
    expect(rest).toEqual([]);
    expect(t.boxOf(made!).min[2]).toBeCloseTo(-10, 2);
    expect(t.host.undoLabel).toBe(TEXT.interior.things.label.place(TEXT.add.box));
    // It hangs there for the next one.
    expect(t.state.tool).toBe('thing');
    await t.host.undo();
    await t.wait();
    expect([t.parts(), t.host.undoLabel]).toEqual([before, step]);
  });
  it('is picked once the tool is closed, in place of the room, and the last one of several', async () => {
    const t = await hold();
    const set = vi.fn();
    Object.assign(t.ctx.selection, { set });
    const tool = hang(t);
    const before = t.parts();
    for (const x of [3, -5]) {
      t.look([x, 3, -5], DOWN);
      tool.click([1, 1]);
      await t.wait(8);
    }
    const made = t.parts().filter((id) => !before.includes(id));
    expect(made).toHaveLength(2);
    expect(set).not.toHaveBeenCalled();
    t.state.openTool(null);
    tool.dispose();
    await t.wait(1);
    expect(set.mock.calls).toEqual([[[made.find((id) => t.boxOf(id).min[0] < -4)]]]);
  });
  it('but not where another tool opens in its place', async () => {
    const t = await hold();
    const set = vi.fn();
    Object.assign(t.ctx.selection, { set });
    const tool = hang(t);
    t.look([3, 3, -5], DOWN);
    tool.click([1, 1]);
    await t.wait(8);
    tool.dispose();
    t.state.openTool('route');
    await t.wait(1);
    expect(set).not.toHaveBeenCalled();
  });
  it('is turned by a field in a row of the tool\'s own form, where its name and the field stand side by side', async () => {
    const t = await hold();
    const tool = hang(t);
    const [form] = tool.panel.children;
    expect(form!.id).toBe('tool-panel');
    expect([...form!.children].filter((c) => c.className === 'prop' && c.children[0]!.textContent === TEXT.interior.place.turn)).toHaveLength(1);
    expect(tool.panel.children).toHaveLength(1);
  });
  it('goes flat onto a wall and under a ceiling', async () => {
    for (const [way, k, at] of [[[1, 0, 0], 0, 10], [[0, 0, 1], 2, 0]] as const) {
      const t = await hold();
      const tool = hang(t);
      const before = t.parts();
      t.look([0, 0, -5], way);
      tool.click([1, 1]);
      await t.wait(8);
      const [made] = t.parts().filter((id) => !before.includes(id));
      expect(t.boxOf(made!).max[k], String(way)).toBeCloseTo(at, 2);
    }
  });
  it('is turned by R, and back by Shift+R', async () => {
    const t = await hold();
    const tool = hang(t);
    const key = (shiftKey: boolean): boolean => tool.key({ code: 'KeyR', shiftKey, ctrlKey: false, altKey: false, metaKey: false } as KeyboardEvent);
    const before = t.parts();
    expect(key(false)).toBe(true);
    t.look([0, 0, -5], DOWN);
    tool.click([1, 1]);
    await t.wait(8);
    // The turn is kept for the next thing, so it goes back before anything can fail here.
    key(true);
    const [made] = t.parts().filter((id) => !before.includes(id));
    const b = t.boxOf(made!);
    const a = (15 * Math.PI) / 180;
    expect(b.max[0] - b.min[0]).toBeCloseTo(2 * M * (Math.cos(a) + Math.sin(a)), 2);
  });
  it('what was imported goes down behind itself: the pointer never lands on it', async () => {
    const t = await hold(crate(-6, -6));
    const [model] = partRows(t.host.design).filter((p) => p.type === api.PART_TYPES.Mesh).map((p) => p.id).slice(-1);
    t.state.openTool('thing', { thing: { parts: [model!] } });
    const tool = new HangTool(t.d);
    ends.push(() => tool.dispose());
    inFront = { part: model!, face: 0, point: [3, 3, -8], normal: [0, 0, 1], distance: 3 };
    t.look([3, 3, -5], DOWN);
    tool.click([1, 1]);
    await t.wait(8);
    const b = t.boxOf(model!);
    expect([b.min[2], (b.min[0] + b.max[0]) / 2].map((x) => Number(x.toFixed(2)))).toEqual([-10, 3]);
    expect(t.host.undoLabel).toBe(TEXT.interior.things.label.drag);
  });
  it('over nothing makes no step and says so', async () => {
    const t = await hold();
    const tool = hang(t);
    const step = t.host.undoLabel;
    t.look([0, 0, 100], [0, 0, 1]);
    tool.click([1, 1]);
    await t.wait();
    expect([t.said.at(-1), t.host.undoLabel]).toEqual([TEXT.interior.things.nowhere, step]);
  });
});

describe('a picked thing that is dragged', () => {
  /** The drag of the part added last. */
  function drag(t: Hold) {
    const id = t.parts().at(-1)!;
    t.ctx.selection.ids = [id];
    const grips = new ThingGrips(t.d, new AtPointer(t.d));
    const a = grips.start([0, 0])!;
    ends.push(() => grips.dispose(), () => a.cancel());
    return { id, a };
  }

  it('turns from the floor onto a wall, as one step, and says whether people walk through it', async () => {
    const t = await hold(crate(-1, -1));
    const { id, a } = drag(t);
    const was = t.boxOf(id);
    const step = t.host.undoLabel;
    for (const way of [DOWN, [0.6, 0, -0.8], [1, 0, 0]] as api.Vec3[]) {
      t.look([0, 0, -5], way);
      a.move([1, 1], NO_KEYS);
      await t.wait(2);
    }
    expect(t.host.undoLabel).toBe(step);
    expect(t.d.previews.now).not.toBeNull();
    expect(t.said.some((x) => Object.values(TEXT.interior.things.walk).some((w) => x.includes(w)))).toBe(true);
    a.release();
    await t.wait(6);
    expect(t.boxOf(id).max[0]).toBeCloseTo(10, 2);
    expect([t.host.undoLabel, t.d.previews.now]).toEqual([TEXT.interior.things.label.drag, null]);
    await t.host.undo();
    await t.wait();
    expect([t.boxOf(id), t.host.undoLabel]).toEqual([was, step]);
  });
  it('catches on its neighbor without a key, and Ctrl frees it', async () => {
    for (const [mods, x, y] of [[NO_KEYS, 4, 0], [CTRL, 3.9, 0.1]] as const) {
      // The neighbor's near side is at x = 5.
      const t = await hold(crate(5, -1), crate(-6, 3));
      const { id, a } = drag(t);
      t.look([3.9, 0.1, -5], DOWN);
      a.move([1, 1], mods);
      await t.wait(2);
      a.release();
      await t.wait(6);
      const b = t.boxOf(id);
      expect([(b.min[0] + b.max[0]) / 2, (b.min[1] + b.max[1]) / 2, b.min[2]]).toEqual([expect.closeTo(x, 2), expect.closeTo(y, 2), expect.closeTo(-10, 2)]);
    }
  });
  it('called off leaves everything as it was', async () => {
    const t = await hold(crate(-1, -1));
    const { id, a } = drag(t);
    const [was, step] = [t.boxOf(id), t.host.undoLabel];
    t.look([0, 0, -5], [1, 0, 0]);
    a.move([1, 1], NO_KEYS);
    await t.wait(2);
    a.cancel();
    a.release();
    await t.wait();
    expect([t.boxOf(id), t.host.undoLabel, t.d.previews.now]).toEqual([was, step, null]);
  });
});

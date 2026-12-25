// SPDX-License-Identifier: MIT
// The Interior tab's view in Node: a real ShipScene, the floor's cut, the camera moves and the line of who stands in a room over a document worker in this thread,
// as the page has them. No WebGL: what is drawn is read from the scene. Frames run when the test says so (`frames`).
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { FloorCut } from '../../src/renderer/interior/floor-cut';
import type { InteriorDeps } from '../../src/renderer/interior/deps';
import { PreviewBoard } from '../../src/renderer/interior/drag';
import { HeldThing } from '../../src/renderer/interior/hands/held';
import { StandIn } from '../../src/renderer/interior/stand-in';
import { InteriorState } from '../../src/renderer/interior/state';
import { cameraBasis, applyOrbit, frame, type Orbit } from '../../src/renderer/view/camera-math';
import { CameraMoves } from '../../src/renderer/view/camera-moves';
import { CutView, setPageCut } from '../../src/renderer/view/cut-view';
import { gameKinds } from '../../src/renderer/view/game-parts';
import { FEET_PER_METER as M } from '../../src/shared/grid-snap';
import { KEYMAP } from '../../src/shared/keys';
import type { LinkView, RoomId } from '../../src/shared/interior-protocol';
import type { PlanRoom } from '../../src/renderer/interior/walk-bounds';
import { FakeEl, installFakeDom } from './fake-dom';
import { loopHost, settle } from './loop-host';
import { redraw } from './redraw';
import { plainScene } from './ship-rig';

const at = (x: number, y: number, z: number): api.Mat4 => [1, 0, 0, x * M, 0, 1, 0, y * M, 0, 0, 1, z * M, 0, 0, 0, 1] as unknown as api.Mat4;
/** A room of `w` by `l` by 2.7 m, the middle of its floor at a place in meters. */
export const room = (name: string, x: number, y: number, z: number, w: number, l: number): api.Edit => api.makeRoom({ starter: 'box', size: [w * M, l * M, 2.7 * M], frame: at(x, y, z) }, { name });
/** A hull of 12 by 26 by 8 m round the middle. */
export const HULL = api.addPartOfType('Hull', { faces: api.box([-6 * M, -13 * M, -4 * M], [6 * M, 13 * M, 4 * M]) });

/** The globals a page has and Node hasn't: a window with listeners and frames run by hand. */
export function fakePage() {
  const dom = installFakeDom();
  const g = globalThis as Record<string, unknown>;
  const kept = Object.fromEntries(['requestAnimationFrame', 'cancelAnimationFrame', 'HTMLElement'].map((k) => [k, g[k]]));
  const win = Object.assign(new EventTarget(), { drydock: {} });
  g.window = win;
  g.HTMLElement = FakeEl;
  Object.assign(g.document as object, { pointerLockElement: null, exitPointerLock: () => undefined });
  const due = new Map<number, (t: number) => void>();
  let next = 0;
  g.requestAnimationFrame = (fn: (t: number) => void) => (due.set(++next, fn), next);
  g.cancelAnimationFrame = (id: number) => void due.delete(id);
  return {
    win,
    /** Runs the frames that wait, `n` times over, `ms` apart. */
    frames(n: number, ms = 50): void {
      for (let i = 1; i <= n; i++) {
        const now = [...due.values()];
        due.clear();
        for (const fn of now) fn(performance.now() + i * ms);
      }
    },
    waiting: () => due.size,
    restore(): void {
      dom.restore();
      Object.assign(g, kept);
    },
  };
}

export async function standRig(page: ReturnType<typeof fakePage>, edits: readonly api.Edit[]) {
  const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
  for (const e of edits) await host.edit('made', [e]);
  await settle();
  const scene = plainScene();
  scene.load(host.design);
  const canvas = new FakeEl('canvas');
  const element = new FakeEl('div');
  element.append(canvas);
  const hidden = new Set<string>();
  const cam = new THREE.PerspectiveCamera();
  let ray = new THREE.Ray();
  const viewport = {
    orbit: { target: [3, 2, 1], distance: 70, yaw: 0.5, pitch: 0.4, ortho: false } as Orbit,
    aspect: 1.5, cssSize: [900, 600] as const, webgl: false,
    invalidate: () => undefined,
    ray: () => ray.clone(),
    feetPerPixelAt: () => (viewport.orbit.distance * 2 * Math.tan((25 * Math.PI) / 180)) / 600,
    frameSelected: () => undefined,
    basis: () => (applyOrbit(cam, viewport.orbit, 1.5), cameraBasis(cam)),
    hideGrid: (by: string, on: boolean) => void (on ? hidden.add(by) : hidden.delete(by)),
  };
  const draws = new Set<() => void>();
  const said: string[] = [];
  const gone = (): Set<number> => new Set([...gameKinds(host.design, host.companion).keys()]);
  const view = {
    scene, viewport, element, onNamedView: false, mode: 'object', edit: { on: false, part: null as number | null }, pointer: [450, 300] as [number, number],
    cameraMoved: () => undefined,
    frameAll: () => void (viewport.orbit = frame(viewport.orbit, scene.frameBox(true), 1.5)),
    shown: { putAway: () => new Set<number>(), snapSkip: gone, unpickable: gone },
    toolPreview: { show: () => undefined, glass: new Set<number>() },
    onDraw: (fn: () => void) => (draws.add(fn), () => void draws.delete(fn)),
    things: { linesOf: () => [] as number[] },
  };
  const moves = new CameraMoves({
    element: element as never, viewport, surface: () => null, mode: () => 'object', busy: () => false, keymap: () => KEYMAP, eyeFt: () => 1.68 * M,
    status: (t) => void said.push(t), statusNow: () => said.at(-1) ?? '', run: () => undefined, cameraMoved: () => undefined,
    onDraw: (fn) => (draws.add(fn), () => void draws.delete(fn)),
  });
  const cutView = new CutView({ scene, invalidate: () => undefined, status: () => undefined, units: () => 'm' });
  setPageCut(cutView);
  moves.onStanding(() => cutView.stand(moves.standingEye?.[2] ?? null));
  const selection = { ids: [] as number[], set: (ids: readonly number[]) => void (selection.ids = [...ids]) };
  const state = new InteriorState({ host: () => host });
  const ctx = {
    session: { host, onState: () => () => undefined }, view, moves, selection, keymap: () => KEYMAP, units: () => 'm', gridSnap: () => ({ gridFt: M, snapFt: M }),
    status: (t: string) => void said.push(t),
    jobs: { interior: { now: 'layout' } },
  };
  const overlay = new THREE.Group();
  let cut: FloorCut | null = null;
  const d = { ctx, state, host: () => host, surface: () => cut?.surface ?? null, previews: new PreviewBoard(), overlay, held: new HeldThing() } as unknown as InteriorDeps;
  cut = new FloorCut(d);
  const cutNow = cut;
  state.onChange((what) => cutNow.update(what));
  // The view has a step first, then the tab.
  host.onChange(() => {
    redraw(scene, host.design);
    state.stepped();
  });
  state.start();
  await settle();
  const line = new StandIn(d);
  const off = state.onChange((what) => line.update(what));
  await settle();
  const rows = () => state.view!.rooms;
  return {
    host, scene, state, cut, d, moves, view, viewport, hidden, said, element,
    keyOf: (name: string): RoomId => rows().find((r) => r.name === name)!.id,
    async edit(...list: api.Edit[]): Promise<void> {
      await host.edit('step', list);
      await settle();
    },
    /** A frame of the view is drawn. */
    draw: () => draws.forEach((fn) => fn()),
    /** The pointer goes to where the ray from `from` along `way` leads. */
    pointAlong(from: api.Vec3, way: api.Vec3): void {
      ray = new THREE.Ray(new THREE.Vector3(...from), new THREE.Vector3(...way).normalize());
      element.fire('pointermove', { target: canvas, buttons: 0 });
      page.frames(1);
    },
    /** A key goes down or up while somebody stands in a room. */
    key: (code: string, o: { up?: boolean; ctrl?: boolean } = {}): boolean => {
      const e = { code, ctrlKey: o.ctrl ?? false, shiftKey: false, altKey: false, metaKey: false, preventDefault: () => undefined, target: null } as never;
      return o.up ? (moves.standKeyUp(e), true) : moves.standKey(e);
    },
    /** The box round every line and face named `name` in the tab's overlay; null with none. */
    boxOf(name: string): THREE.Box3 | null {
      const box = new THREE.Box3();
      overlay.getObjectByName(name)?.traverse((o) => {
        const g = (o as THREE.Mesh).geometry;
        if (g?.getAttribute('position')?.count) box.union(new THREE.Box3().setFromBufferAttribute(g.getAttribute('position') as THREE.BufferAttribute));
      });
      return box.isEmpty() ? null : box;
    },
    close(): void {
      off();
      line.dispose();
      cutNow.dispose();
      state.stop();
      moves.dispose();
      setPageCut(null);
    },
  };
}

/** A rectangle in meters as a room is seen from above, for what needs no ship. */
export function planRoom(id: string, x0: number, y0: number, x1: number, y1: number, floorZ = 0): PlanRoom {
  const box = { x0: x0 * M, y0: y0 * M, x1: x1 * M, y1: y1 * M };
  return { id, name: id, outlines: [[[box.x0, box.y0], [box.x1, box.y0], [box.x1, box.y1], [box.x0, box.y1]]], floorZ, heightFt: 2.7 * M, areaFt2: (box.x1 - box.x0) * (box.y1 - box.y0), twin: null } as PlanRoom;
}
/** A joint between two rooms, its middle in a wall that is square to x or to y. */
export function joint(kind: LinkView['kind'], a: string, b: string, x: number, y: number, square: 'x' | 'y'): LinkView {
  // +y up, +z through the wall.
  const m = (square === 'x' ? [0, 0, -1, x * M, 1, 0, 0, y * M, 0, 1, 0, 0, 0, 0, 0, 1] : [1, 0, 0, x * M, 0, 0, 1, y * M, 0, 1, 0, 0, 0, 0, 0, 1]) as unknown as api.Mat4;
  return { key: `${a}-${b}`, kind, names: [a, b], rooms: [a, b], at: [m, m], gap: null, offers: [], planned: false, crew: false, part: null, owned: [], seat: null };
}

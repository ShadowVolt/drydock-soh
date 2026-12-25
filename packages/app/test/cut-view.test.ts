// SPDX-License-Identifier: MIT
// The floor view, the height cut and the clipping box (renderer/view/cut-view.ts): view state only, per tab; the planes
// go to the scene, to picking and to the worker (WindowView.clip). Door builder plan, Task 8.
import { describe, expect, it, vi } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { boxPlanes, CUT_HAIR_FT, CutView, cutLabel, floorStrip, heightStrip } from '../src/renderer/view/cut-view';
import { formatLength } from '../src/renderer/units';
import { FEET_PER_METER } from '../src/shared/grid-snap';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { registerViewActions } from '../src/renderer/actions/view-actions';
import { KEYMAP, withKeys } from '../src/shared/keys';
import { clipOf, viewOf } from '../src/renderer/view/camera-math';
import { hitsAt, Selection } from '../src/renderer/view/picking';
import { ShipScene, type TextureSource } from '../src/renderer/view/ship-scene';
import { partsInRectThrough } from '../src/renderer/view/box-through';
import { TEXT } from '../src/shared/text';

/** Two rooms 2 ft apart, the upper one standing half past the lower: two floors. */
function twoRooms(): api.Design {
  let d = api.newDesign('spacecraft', 'Two floors');
  d = api.applyEdit(d, api.addRoom({ box: [[0, 0, 0], [20, 20, 10]] }, { name: 'Lower' })).design;
  d = api.applyEdit(d, api.addRoom({ box: [[10, 0, 12], [30, 20, 22]] }, { name: 'Upper' })).design;
  return d;
}

/** A CutView over a scene that keeps the planes it is given, with the status lines said. */
function cutOf(d: api.Design): { cut: CutView; scene: { planes: THREE.Plane[]; calls: number }; said: string[] } {
  const scene = { planes: [] as THREE.Plane[], calls: 0 };
  const said: string[] = [];
  const cut = new CutView({
    scene: { setClipPlanes: (p) => void ((scene.planes = p), scene.calls++) },
    invalidate: () => undefined,
    status: (t) => void said.push(t),
    units: () => 'm',
  });
  cut.setDesign(d, api.EMPTY_COMPANION);
  return { cut, scene, said };
}

const kept = (planes: readonly THREE.Plane[], p: readonly number[]): boolean => planes.every((pl) => pl.distanceToPoint(new THREE.Vector3(p[0], p[1], p[2])) >= 0);
const LOW: api.Vec3 = [5, 5, 2];
const HIGH: api.Vec3 = [25, 5, 14];
/** The heights people walk at in the two rooms. */
const [LOWER, UPPER] = api.roomFloors(twoRooms(), api.EMPTY_COMPANION).map((f) => f.z) as [number, number];
/** The level cut `ft` over a floor, as core has a plane. */
const over = (z: number, ft: number = api.FLOOR_CUT_ABOVE_FT): { normal: api.Vec3; offset: number } => ({ normal: [0, 0, 1], offset: expect.closeTo(z + ft, 9) as number });

describe('CutView', () => {
  it('the floor view cuts level over the floor that is under the target', () => {
    const { cut, scene } = cutOf(twoRooms());
    cut.floorView(true, LOW);
    expect(cut.cut).toEqual({ kind: 'floor', z: LOWER });
    const planes = cut.planes();
    expect(planes.map(clipOf)).toEqual([over(LOWER)]);
    expect(scene.planes.map(clipOf)).toEqual([over(LOWER)]);
    expect([kept(planes, [5, 5, LOWER + api.FLOOR_CUT_ABOVE_FT - 1]), kept(planes, [5, 5, LOWER + api.FLOOR_CUT_ABOVE_FT + 1]), kept(planes, [5, 5, -100])]).toEqual([true, false, true]);
    // Off again: no planes.
    cut.floorView(false, LOW);
    expect(cut.cut).toEqual({ kind: 'none' });
    expect(scene.planes).toEqual([]);
  });

  it('Page Up from off turns the floor view on at the floor under the target; Page Up and Down step and stop at the ends with a status line', () => {
    const { cut, said } = cutOf(twoRooms());
    cut.step(1, LOW);
    expect(cut.cut).toEqual({ kind: 'floor', z: LOWER });
    expect(said.at(-1)).toBe(TEXT.cut.floor(cut.floorName()!));
    expect(cut.floorName()).toBe(TEXT.cut.floorOf(['Lower']));
    cut.step(1, LOW);
    expect([cut.cut, cut.floorName()]).toEqual([{ kind: 'floor', z: UPPER }, TEXT.cut.floorOf(['Upper'])]);
    cut.step(1, LOW);
    expect(cut.cut).toEqual({ kind: 'floor', z: UPPER });
    expect(said.at(-1)).toBe(TEXT.cut.top);
    cut.step(-1, LOW);
    cut.step(-1, LOW);
    expect(cut.cut).toEqual({ kind: 'floor', z: LOWER });
    expect(said.at(-1)).toBe(TEXT.cut.bottom);
    // Page Down from off, over the upper room: on at the upper floor.
    cut.floorView(false, LOW);
    cut.step(-1, HIGH);
    expect(cut.cut).toEqual({ kind: 'floor', z: UPPER });
  });

  it('a design with no rooms: Page Up says so and cuts nothing', () => {
    const d = api.applyEdit(api.newDesign('spacecraft', 'T'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [4, 4, 4]) })).design;
    const { cut, scene, said } = cutOf(d);
    const calls = scene.calls;
    cut.step(1, [1, 1, 1]);
    cut.floorView(true, [1, 1, 1]);
    expect(said).toEqual([TEXT.cut.noFloors, TEXT.cut.noFloors]);
    expect(cut.cut).toEqual({ kind: 'none' });
    expect(cut.planes()).toEqual([]);
    expect(scene.calls).toBe(calls);
  });

  it('the height cut and the floor view are one cut: turning one on turns the other off', () => {
    const d = twoRooms();
    const { cut } = cutOf(d);
    cut.floorView(true, LOW);
    cut.heightCut(7);
    expect(cut.cut).toEqual({ kind: 'height', z: 7 });
    const planes = cut.planes();
    expect(planes).toHaveLength(1);
    expect(planes.map(clipOf)).toEqual([{ normal: [0, 0, 1], offset: 7 }]);
    expect(kept(planes, [50, -50, 6])).toBe(true);
    expect(kept(planes, [50, -50, 8])).toBe(false);
    cut.floorView(true, LOW);
    expect(cut.cut.kind).toBe('floor');
    // Turning the height cut off leaves the floor view, which isn't it.
    cut.heightCut(null);
    expect(cut.cut.kind).toBe('floor');
    cut.heightCut(3);
    cut.heightCut(null);
    expect(cut.cut).toEqual({ kind: 'none' });
  });

  it('the clipping box adds four planes to the cut, and clipBox(null) leaves the cut', () => {
    const d = twoRooms();
    const { cut, scene } = cutOf(d);
    cut.floorView(true, LOW);
    const floor = cut.planes();
    const box = boxPlanes(camera(false), { x0: 50, y0: 50, x1: 150, y1: 150 }, { w: 200, h: 200 });
    cut.clipBox(box);
    expect(cut.box).toHaveLength(4);
    expect(cut.planes()).toHaveLength(5);
    expect(cut.planes().slice(0, 1).map(clipOf)).toEqual(floor.map(clipOf));
    expect(scene.planes).toHaveLength(5);
    // The box stays as the floor changes.
    cut.step(1, LOW);
    expect(cut.planes()).toHaveLength(5);
    cut.clipBox(null);
    expect(cut.box).toBeNull();
    expect(cut.planes()).toHaveLength(1);
    expect(cut.cut.kind).toBe('floor');
    // With no cut, the box alone.
    cut.floorView(false, LOW);
    cut.clipBox(box);
    expect(cut.planes()).toHaveLength(4);
  });

  it('boxPlanes keep a point inside the rectangle and drop one outside, in perspective and orthographic', () => {
    const size = { w: 200, h: 200 };
    // The right half of the screen, the full height.
    const rect = { x0: 100, y0: 0, x1: 200, y1: 200 };
    for (const ortho of [false, true]) {
      const planes = boxPlanes(camera(ortho), rect, size);
      expect(planes).toHaveLength(4);
      // Looking along +y from y = -50, x to the right: +x is inside, -x outside, at any depth.
      expect(kept(planes, [2, 0, 0]), `ortho ${ortho}`).toBe(true);
      expect(kept(planes, [5, 80, 0]), `ortho ${ortho}`).toBe(true);
      expect(kept(planes, [-2, 0, 0]), `ortho ${ortho}`).toBe(false);
      expect(kept(planes, [-5, 80, 0]), `ortho ${ortho}`).toBe(false);
    }
    // Either corner first gives the same planes.
    const a = boxPlanes(camera(false), { x0: 40, y0: 30, x1: 120, y1: 150 }, size);
    const b = boxPlanes(camera(false), { x0: 120, y0: 150, x1: 40, y1: 30 }, size);
    for (const p of [[0, 0, 0], [8, 0, 5], [-20, 0, 0], [0, 0, 20]]) expect(kept(a, p)).toBe(kept(b, p));
    // In perspective the region widens with depth: a point 10 ft right of the axis is outside near the camera,
    // inside far behind the target.
    const narrow = boxPlanes(camera(false), { x0: 90, y0: 90, x1: 110, y1: 110 }, size);
    expect(kept(narrow, [10, 0, 0])).toBe(false);
    expect(kept(narrow, [10, 1000, 0])).toBe(true);
  });

  it("a step that takes the floor's rooms away turns the floor view off with a status line", () => {
    const d = twoRooms();
    const { cut, scene, said } = cutOf(d);
    cut.step(1, HIGH);
    expect(cut.cut).toEqual({ kind: 'floor', z: UPPER });
    const upper = api.roomFloors(d, api.EMPTY_COMPANION)[1]!.rooms[0]!;
    const gone = api.applyEdit(d, api.deletePart(Number(upper.split(':')[1]))).design;
    cut.setDesign(gone, api.EMPTY_COMPANION);
    expect(cut.cut).toEqual({ kind: 'none' });
    expect(said.at(-1)).toBe(TEXT.cut.floorGone);
    expect(scene.planes).toEqual([]);
    // A step that keeps the floor keeps the floor view.
    cut.step(1, LOW);
    cut.setDesign(api.applyEdit(gone, api.addPartOfType('Mesh', { faces: api.box([40, 0, 0], [41, 1, 1]) })).design, api.EMPTY_COMPANION);
    expect(cut.cut.kind).toBe('floor');
    expect(scene.planes).toHaveLength(1);
  });

  it('each change is told (onChange), and the worker is told the planes in core\'s form (WindowView.clip)', () => {
    const d = twoRooms();
    const { cut } = cutOf(d);
    let told = 0;
    const off = cut.onChange(() => void told++);
    cut.floorView(true, LOW);
    cut.heightCut(4);
    expect(told).toBe(2);
    off();
    cut.heightCut(5);
    expect(told).toBe(2);
    const orbit = { target: [0, 0, 0] as api.Vec3, distance: 50, yaw: 0, pitch: 0, ortho: false };
    expect(viewOf(new Selection(), orbit, null, null, undefined, cut.planes()).clip).toEqual([{ normal: [0, 0, 1], offset: 5 }]);
    expect('clip' in viewOf(new Selection(), orbit)).toBe(false);
    // Another design in the tab: no cut, no box.
    cut.clipBox(boxPlanes(camera(false), { x0: 0, y0: 0, x1: 100, y1: 100 }, { w: 200, h: 200 }));
    cut.clear();
    expect([cut.cut, cut.box, cut.planes()]).toEqual([{ kind: 'none' }, null, []]);
  });
});

describe('picking follows the cut', () => {
  const noTextures: TextureSource = { texture: () => null, clear: () => {} };

  it('a click passes through a part the cut leaves undrawn; an X-Ray box leaves it out', () => {
    // Part 1 above part 2, seen from above.
    const design = api.applyEdits(api.newDesign('spacecraft', 'T'), [
      api.addPartOfType('Mesh', { faces: api.box([-1, -1, 10], [1, 1, 12]) }),
      api.addPartOfType('Mesh', { faces: api.box([-1, -1, 0], [1, 1, 2]) }),
    ]).design;
    const scene = new ShipScene(noTextures);
    scene.load(design);
    const down = new THREE.Ray(new THREE.Vector3(0, 0, 50), new THREE.Vector3(0, 0, -1));
    expect(hitsAt(scene, down)).toEqual([1, 2]);
    const { cut } = cutOf(design);
    cut.heightCut(5);
    scene.setClipPlanes(cut.planes());
    expect(hitsAt(scene, down)).toEqual([2]);
    // X-Ray's box through faces: the cut part is left out, the part under the cut taken.
    scene.root.updateMatrixWorld(true);
    const cam = new THREE.OrthographicCamera(-20, 20, 20, -20, 0.1, 1000);
    cam.position.set(0, -50, 6);
    cam.up.set(0, 0, 1);
    cam.lookAt(0, 0, 6);
    cam.updateMatrixWorld();
    cam.updateProjectionMatrix();
    const parts = [1, 2].map((id) => ({ id, mesh: scene.object(id) as THREE.Mesh }));
    expect(partsInRectThrough(parts, cam, [200, 200], [0, 0, 200, 200])).toEqual([1, 2]);
    expect(partsInRectThrough(parts, cam, [200, 200], [0, 0, 200, 200], undefined, scene.clipPlanes())).toEqual([2]);
  });
});

/** A camera at y = -50 looking along +y at the origin, z up, square, its matrices current. */
function camera(ortho: boolean): THREE.Camera {
  const cam = ortho ? new THREE.OrthographicCamera(-20, 20, 20, -20, 0.1, 1000) : new THREE.PerspectiveCamera(50, 1, 0.1, 5000);
  cam.position.set(0, -50, 0);
  cam.up.set(0, 0, 1);
  cam.lookAt(0, 0, 0);
  cam.updateMatrixWorld();
  cam.updateProjectionMatrix();
  return cam;
}

describe('fix round 1: what is on stays shown, the strip, the X-Ray box, the Alt+B prompt', () => {
  it('cutLabel names the floor shown, the height cut and the clipping box until each is off', () => {
    const { cut } = cutOf(twoRooms());
    expect(cutLabel(cut, 'm')).toBe('');
    cut.floorView(true, LOW);
    expect(cutLabel(cut, 'm')).toBe(TEXT.cut.shows.floor(cut.floorName()!));
    cut.clipBox(boxPlanes(camera(false), { x0: 0, y0: 0, x1: 100, y1: 100 }, { w: 200, h: 200 }));
    expect(cutLabel(cut, 'm')).toBe(TEXT.cut.shows.withBox(TEXT.cut.shows.floor(cut.floorName()!)));
    cut.heightCut(2 * FEET_PER_METER);
    expect(cutLabel(cut, 'm')).toBe(TEXT.cut.shows.withBox(TEXT.cut.shows.height(formatLength(2 * FEET_PER_METER, 'm'))));
    cut.heightCut(null);
    expect(cutLabel(cut, 'ft')).toBe(TEXT.cut.shows.box);
    cut.clipBox(null);
    expect(cutLabel(cut, 'ft')).toBe('');
  });

  it("the height field: Enter moves the cut to what was typed; Esc puts the old height back and moves nothing", () => {
    const { doc, made } = fakeDocument();
    vi.stubGlobal('document', doc);
    try {
      const { cut } = cutOf(twoRooms());
      const parent = new FakeElement();
      const off = heightStrip(parent as unknown as HTMLElement, cut, () => 'm');
      const field = made.find((e) => e.dataset.field === 'cut-height')!;
      cut.heightCut(4);
      expect(field.value).toBe(formatLength(4, 'm'));
      field.focus();
      field.value = '3';
      field.fire('keydown', { key: 'Escape' });
      expect(cut.cut).toEqual({ kind: 'height', z: 4 });
      expect(field.value).toBe(formatLength(4, 'm'));
      field.focus();
      field.value = '3';
      field.fire('keydown', { key: 'Enter' });
      expect(cut.cut).toEqual({ kind: 'height', z: 3 * FEET_PER_METER });
      off();
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("the floor's height goes along from floor to floor, is held to the next floor, and the strip puts it back and has it kept", () => {
    const { doc, made } = fakeDocument();
    vi.stubGlobal('document', doc);
    try {
      const { cut, scene } = cutOf(twoRooms());
      const saved: number[] = [];
      const off = floorStrip(new FakeElement() as unknown as HTMLElement, cut, () => 'ft', () => () => undefined, (ft) => void saved.push(ft));
      const [el, field] = [made[0]!, made.find((e) => e.dataset.field === 'floor-cut-height')!];
      expect(el.hidden).toBe(true);
      cut.floorView(true, LOW);
      expect([el.hidden, field.value]).toEqual([false, formatLength(api.FLOOR_CUT_ABOVE_FT, 'ft')]);
      field.focus();
      field.value = '8';
      field.fire('keydown', { key: 'Enter' });
      expect(scene.planes.map(clipOf)).toEqual([over(LOWER, 8)]);
      cut.step(1, LOW);
      expect(scene.planes.map(clipOf)).toEqual([over(UPPER, 8)]);
      cut.step(-1, LOW);
      // The next floor is 12 ft up: past it, all of the lower floor is whole and none of the upper one shows.
      expect(cut.setFloorHeight(50)).toBeCloseTo(UPPER - LOWER - CUT_HAIR_FT, 9);
      expect([kept(scene.planes, [5, 5, 11.9]), kept(scene.planes, [25, 5, UPPER])]).toEqual([true, false]);
      made.find((e) => e.dataset.field === 'floor-cut-default')!.fire('click');
      expect(cut.floorHeight?.above).toBe(api.FLOOR_CUT_ABOVE_FT);
      expect(saved).toEqual([8, api.FLOOR_CUT_ABOVE_FT]);
      cut.floorView(false, LOW);
      expect(el.hidden).toBe(true);
      off();
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("goes by the room that is shown where a stand-in says so, and what is set there isn't kept for other floors", () => {
    const { cut } = cutOf(twoRooms());
    let set: number | null | undefined;
    cut.standIn({ name: () => 'Hall', planes: () => [], topFt: () => 20, stood: () => undefined, aboveFt: () => 9.5, setAbove: (ft) => ((set = ft), true) });
    expect(cut.floorHeight).toEqual({ above: 9.5, top: 20 });
    expect([cut.setFloorHeight(50), set, cut.setFloorHeight(null), set]).toEqual([null, 20, null, null]);
    cut.standIn(null);
    cut.floorView(true, LOW);
    expect(cut.floorHeight?.above).toBe(api.FLOOR_CUT_ABOVE_FT);
  });

  it('an X-Ray box over only the cut-away half of a sliced face takes nothing; over the kept half it takes the part', () => {
    // One upright 2 by 10 ft face at y = 0, from z 0 to 10, cut at z = 5; seen from the front, 5 px a foot, z = 5 at y 100 px.
    const design = api.applyEdit(api.newDesign('spacecraft', 'T'), api.addPartOfType('Mesh', { faces: api.mesh([[-1, 0, 0], [1, 0, 0], [1, 0, 10], [-1, 0, 10]], [[0, 1, 2, 3]]) })).design;
    const scene = new ShipScene({ texture: () => null, clear: () => {} });
    scene.load(design);
    scene.root.updateMatrixWorld(true);
    const cam = new THREE.OrthographicCamera(-20, 20, 20, -20, 0.1, 1000);
    cam.position.set(0, -50, 5);
    cam.up.set(0, 0, 1);
    cam.lookAt(0, 0, 5);
    cam.updateMatrixWorld();
    cam.updateProjectionMatrix();
    const parts = [{ id: 1, mesh: scene.object(1) as THREE.Mesh }];
    const cut = [new THREE.Plane(new THREE.Vector3(0, 0, -1), 5)];
    const top: [number, number, number, number] = [95, 60, 105, 80]; // z 7 to 9
    const low: [number, number, number, number] = [95, 120, 105, 140]; // z 1 to 3
    expect(partsInRectThrough(parts, cam, [200, 200], top)).toEqual([1]);
    expect(partsInRectThrough(parts, cam, [200, 200], top, undefined, cut)).toEqual([]);
    expect(partsInRectThrough(parts, cam, [200, 200], low, undefined, cut)).toEqual([1]);
    // A box across the cut line takes it too.
    expect(partsInRectThrough(parts, cam, [200, 200], [95, 90, 105, 110], undefined, cut)).toEqual([1]);
  });

  it("Alt+B's prompt goes from the status bar when its wait is called off, and the box set says so", () => {
    const { doc } = fakeDocument();
    vi.stubGlobal('document', doc);
    try {
      const r = new ActionRegistry({ status: () => undefined, busy: () => false });
      const said: string[] = [];
      let armed: { done(rect: [number, number, number, number]): void; off(): void } | null = null;
      const view = {
        viewport: { orbit: { target: [0, 0, 0] }, cssSize: [200, 200], invalidate: () => undefined, placedCamera: () => camera(false) },
        scene: { setClipPlanes: () => undefined },
        armBox: (_how: string, clip: typeof armed) => void (armed = clip),
        tellView: () => undefined,
        userActed: () => undefined,
      };
      const host = { design: twoRooms(), companion: api.EMPTY_COMPANION, onChange: () => () => undefined };
      registerViewActions(r, view as never, { session: { host, onState: () => () => undefined } as never, status: (t) => void said.push(t), units: () => 'm', keymap: () => KEYMAP, element: new FakeElement() as unknown as HTMLElement, shows: new FakeElement() as unknown as HTMLElement, onUnits: () => () => undefined });
      expect(r.run('view.clipBox', 'object')).toBe(true);
      expect(said.at(-1)).toBe(withKeys(TEXT.cut.boxPrompt, KEYMAP));
      armed!.off();
      expect(said.at(-1)).toBe('');
      r.run('view.clipBox', 'object');
      armed!.done([0, 0, 100, 100]);
      expect(said.at(-1)).toBe(withKeys(TEXT.cut.boxOn, KEYMAP));
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

/** A page element as far as the strip and the status segment use one: listeners, value, focus and blur. */
class FakeElement {
  dataset: Record<string, string> = {};
  style: Record<string, string> = {};
  hidden = false;
  value = '';
  title = '';
  textContent = '';
  className = '';
  type = '';
  min = '';
  max = '';
  step = '';
  private focusedValue: string | null = null;
  private readonly listeners = new Map<string, ((e: unknown) => void)[]>();
  static active: FakeElement | null = null;
  addEventListener(type: string, fn: (e: unknown) => void): void {
    this.listeners.set(type, [...(this.listeners.get(type) ?? []), fn]);
  }
  append(): void {}
  remove(): void {}
  focus(): void {
    this.focusedValue = this.value;
    FakeElement.active = this;
  }
  /** As a browser: leaving a field whose value changed since it took the focus fires change. */
  blur(): void {
    if (FakeElement.active !== this) return;
    FakeElement.active = null;
    if (this.value !== this.focusedValue) this.fire('change');
  }
  fire(type: string, e: Record<string, unknown> = {}): void {
    for (const fn of this.listeners.get(type) ?? []) fn({ preventDefault: () => undefined, ...e });
  }
}

function fakeDocument(): { doc: unknown; made: FakeElement[] } {
  const made: FakeElement[] = [];
  const doc = {
    createElement: () => {
      const el = new FakeElement();
      made.push(el);
      return el;
    },
    get activeElement() {
      return FakeElement.active;
    },
  };
  return { doc, made };
}

describe('fix round 1, item 2: the cut note and the strip follow a unit change at once', () => {
  it("a unit switch rewrites the status bar's height note and the strip's field, with no cut change", () => {
    const { doc, made } = fakeDocument();
    vi.stubGlobal('document', doc);
    try {
      const r = new ActionRegistry({ status: () => undefined, busy: () => false });
      let unit: 'm' | 'ft' = 'm';
      const unitFns = new Set<() => void>();
      const shows = new FakeElement();
      const view = {
        viewport: { orbit: { target: [0, 0, 2 * FEET_PER_METER] }, cssSize: [200, 200], invalidate: () => undefined, placedCamera: () => camera(false) },
        scene: { setClipPlanes: () => undefined },
        armBox: () => undefined,
        tellView: () => undefined,
        userActed: () => undefined,
      };
      const host = { design: twoRooms(), companion: api.EMPTY_COMPANION, onChange: () => () => undefined };
      registerViewActions(r, view as never, {
        session: { host, onState: () => () => undefined } as never,
        status: () => undefined,
        units: () => unit,
        keymap: () => KEYMAP,
        element: new FakeElement() as unknown as HTMLElement,
        shows: shows as unknown as HTMLElement,
        onUnits: (fn: () => void) => (unitFns.add(fn), () => void unitFns.delete(fn)),
      });
      r.run('view.heightCut', 'object');
      const z = 2 * FEET_PER_METER;
      const field = made.find((e) => e.dataset.field === 'cut-height')!;
      expect(shows.textContent).toBe(TEXT.cut.shows.height(formatLength(z, 'm')));
      expect(field.value).toBe(formatLength(z, 'm'));
      unit = 'ft';
      for (const fn of unitFns) fn();
      expect(shows.textContent).toBe(TEXT.cut.shows.height(formatLength(z, 'ft')));
      expect(field.value).toBe(formatLength(z, 'ft'));
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

describe('fix round 2: a unit switch with a height typed and not applied', () => {
  it('puts the shown height back in the new unit and moves nothing', () => {
    const { doc, made } = fakeDocument();
    vi.stubGlobal('document', doc);
    try {
      const { cut } = cutOf(twoRooms());
      let unit: 'm' | 'ft' = 'm';
      const fns = new Set<() => void>();
      const off = heightStrip(new FakeElement() as unknown as HTMLElement, cut, () => unit, (fn) => (fns.add(fn), () => void fns.delete(fn)));
      const field = made.find((e) => e.dataset.field === 'cut-height')!;
      cut.heightCut(4);
      field.focus();
      field.value = '3';
      unit = 'ft';
      for (const fn of fns) fn();
      expect(cut.cut).toEqual({ kind: 'height', z: 4 });
      expect(field.value).toBe(formatLength(4, 'ft'));
      off();
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

describe('standing or walking raises the cut (view only)', () => {
  /** What lies on or under a floor is kept, in core's form. */
  const floorClip = (z: number) => over(z, 0);
  const EYE = api.DEFAULT_EYE_FT;

  it("standing in the floor view raises the cut to the floor above; leaving puts the set cut back exactly", () => {
    const d = twoRooms();
    const { cut, scene } = cutOf(d);
    cut.floorView(true, LOW);
    const set = cut.planes().map(clipOf);
    cut.stand(LOWER + EYE);
    expect(cut.cut).toEqual({ kind: 'floor', z: LOWER });
    expect(cut.raised).toBe(true);
    expect(cut.planes().map(clipOf)).toEqual([floorClip(UPPER)]);
    expect(scene.planes.map(clipOf)).toEqual([floorClip(UPPER)]);
    // The lower room's ceiling shows; the upper floor stays cut away.
    expect(kept(cut.planes(), [5, 5, 9.9])).toBe(true);
    expect(kept(cut.planes(), [25, 5, 13])).toBe(false);
    cut.stand(null);
    expect(cut.raised).toBe(false);
    expect(cut.planes().map(clipOf)).toEqual(set);
    expect(scene.planes.map(clipOf)).toEqual([over(LOWER)]);
  });

  it('standing on the top floor lifts the cut entirely; the clipping box stays', () => {
    const d = twoRooms();
    const { cut } = cutOf(d);
    cut.floorView(true, HIGH);
    expect(cut.cut).toEqual({ kind: 'floor', z: UPPER });
    cut.stand(UPPER + EYE);
    expect(cut.planes()).toEqual([]);
    const box = boxPlanes(camera(false), { x0: 50, y0: 50, x1: 150, y1: 150 }, { w: 200, h: 200 });
    cut.clipBox(box);
    expect(cut.planes().map(clipOf)).toEqual(box.map(clipOf));
    cut.stand(null);
    expect(cut.planes()).toHaveLength(5);
  });

  it('a height cut under eye height plus 1 ft rises to it; one above stays; leaving puts it back exactly', () => {
    const d = twoRooms();
    const { cut } = cutOf(d);
    cut.heightCut(3.25);
    cut.stand(EYE);
    expect(cut.raised).toBe(true);
    expect(cut.planes().map(clipOf)).toEqual([{ normal: [0, 0, 1], offset: EYE + 1 }]);
    expect(cut.cut).toEqual({ kind: 'height', z: 3.25 });
    cut.stand(null);
    expect(cut.planes().map(clipOf)).toEqual([{ normal: [0, 0, 1], offset: 3.25 }]);
    cut.heightCut(9);
    cut.stand(EYE);
    expect(cut.raised).toBe(false);
    expect(cut.planes().map(clipOf)).toEqual([{ normal: [0, 0, 1], offset: 9 }]);
  });

  it('a cut changed while standing changes the set cut, and the raise applies again', () => {
    const d = twoRooms();
    const { cut } = cutOf(d);
    cut.floorView(true, LOW);
    cut.stand(LOWER + EYE);
    cut.step(1, LOW);
    expect(cut.cut).toEqual({ kind: 'floor', z: UPPER });
    expect(cut.planes()).toEqual([]);
    cut.step(-1, LOW);
    expect(cut.planes().map(clipOf)).toEqual([floorClip(UPPER)]);
    cut.heightCut(2);
    expect(cut.planes().map(clipOf)).toEqual([{ normal: [0, 0, 1], offset: LOWER + EYE + 1 }]);
    cut.stand(null);
    expect(cut.planes().map(clipOf)).toEqual([{ normal: [0, 0, 1], offset: 2 }]);
  });

  it("a walk's eye moving up and down moves a raised height cut; a raise that changes nothing redraws nothing", () => {
    const { cut, scene } = cutOf(twoRooms());
    cut.heightCut(20);
    const calls = scene.calls;
    cut.stand(EYE);
    cut.stand(EYE + 2);
    expect(scene.calls).toBe(calls);
    cut.stand(19.5);
    expect(cut.planes().map(clipOf)).toEqual([{ normal: [0, 0, 1], offset: 20.5 }]);
    cut.stand(19.75);
    expect(cut.planes().map(clipOf)).toEqual([{ normal: [0, 0, 1], offset: 20.75 }]);
  });

  it('cutLabel says the cut is raised while standing', () => {
    const { cut } = cutOf(twoRooms());
    cut.floorView(true, LOW);
    cut.stand(LOWER + EYE);
    expect(cutLabel(cut, 'm')).toBe(TEXT.cut.shows.raised(TEXT.cut.shows.floor(cut.floorName()!)));
    cut.clipBox(boxPlanes(camera(false), { x0: 0, y0: 0, x1: 100, y1: 100 }, { w: 200, h: 200 }));
    expect(cutLabel(cut, 'm')).toBe(TEXT.cut.shows.withBox(TEXT.cut.shows.raised(TEXT.cut.shows.floor(cut.floorName()!))));
    cut.clipBox(null);
    cut.heightCut(30);
    expect(cutLabel(cut, 'm')).toBe(TEXT.cut.shows.height(formatLength(30, 'm')));
    cut.stand(null);
    cut.floorView(true, LOW);
    expect(cutLabel(cut, 'm')).toBe(TEXT.cut.shows.floor(cut.floorName()!));
  });

  it("the page's cut follows the camera moves: #view's data-clip and the note show the raise; no step, the saved bytes unchanged", () => {
    const { doc } = fakeDocument();
    vi.stubGlobal('document', doc);
    try {
      const r = new ActionRegistry({ status: () => undefined, busy: () => false });
      const d = twoRooms();
        const bytes = api.saveDesign(d);
      const element = new FakeElement();
      const shows = new FakeElement();
      let told = 0;
      const view = {
        viewport: { orbit: { target: LOW }, cssSize: [200, 200], invalidate: () => undefined, placedCamera: () => camera(false) },
        scene: { setClipPlanes: () => undefined },
        armBox: () => undefined,
        tellView: () => void told++,
        userActed: () => undefined,
      };
      const host = { design: d, companion: api.EMPTY_COMPANION, onChange: () => () => undefined };
      let eye: api.Vec3 | null = null;
      const fns = new Set<() => void>();
      const moves = { get standingEye() { return eye; }, onStanding: (fn: () => void) => (fns.add(fn), () => void fns.delete(fn)) };
      const stand = (e: api.Vec3 | null): void => {
        eye = e;
        for (const fn of fns) fn();
      };
      registerViewActions(r, view as never, { session: { host, onState: () => () => undefined } as never, status: () => undefined, units: () => 'm', keymap: () => KEYMAP, element: element as unknown as HTMLElement, shows: shows as unknown as HTMLElement, onUnits: () => () => undefined }, moves as never);
      r.run('view.floorView', 'object');
      const set = element.dataset.clip;
      expect(JSON.parse(set!)).toEqual([over(LOWER)]);
      const toldBefore = told;
      stand([5, 5, LOWER + api.DEFAULT_EYE_FT]);
      expect(JSON.parse(element.dataset.clip!)).toEqual([floorClip(UPPER)]);
      expect(shows.textContent).toBe(TEXT.cut.shows.raised(TEXT.cut.shows.floor(TEXT.cut.floorOf(['Lower']))));
      expect(told).toBe(toldBefore + 1);
      stand(null);
      expect(element.dataset.clip).toBe(set);
      expect(shows.textContent).toBe(TEXT.cut.shows.floor(TEXT.cut.floorOf(['Lower'])));
      expect(host.design).toBe(d);
      expect(api.saveDesign(host.design)).toEqual(bytes);
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

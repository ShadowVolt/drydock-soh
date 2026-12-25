// SPDX-License-Identifier: MIT
// Looking into rooms (renderer/interior/look): the hull as glass, what stands between the eye and a room, the cut along a room's own up, the arrows of
// down, the person for the size, and standing where down is another than the ship's.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { InteriorDrawing } from '../src/renderer/interior/deps';
import { BareRooms } from '../src/renderer/interior/look/bare-rooms';
import { APART_FT, DownArrows, downMarks } from '../src/renderer/interior/look/down-arrows';
import { GlassHull, glassOf } from '../src/renderer/interior/look/glass-hull';
import { facesAway, NearWalls, standsBefore } from '../src/renderer/interior/look/near-walls';
import { besideGrab, LOST_PX, Person, PERSON_FT } from '../src/renderer/interior/look/person';
import { stepFor, stepIn } from '../src/renderer/interior/look/scale';
import { standInRoom } from '../src/renderer/interior/stand-in';
import { eyeOf, frame, intoUp, namedView, outOfUp, withUp, type Orbit } from '../src/renderer/view/camera-math';
import { partRows } from '../src/renderer/view/part-rows';
import { hitsAt } from '../src/renderer/view/picking';
import { downOf, upOver, walkedAt, walkedBounds } from '../src/renderer/view/room-down';
import { WalkSession } from '../src/renderer/view/walk';
import { floorAt, standPose } from '../src/renderer/view/stand-here';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import { TEXT } from '../src/shared/text';
import type { FakeEl } from './helpers/fake-dom';
import { fakePage, HULL, room, standRig } from './helpers/stand-rig';

type V3 = api.Vec3;
const PLAIN = { floor: 'plain', walls: 'plain', ceiling: 'plain' } as const;
const NONE = { floor: 'none', walls: 'none', ceiling: 'none' } as const;

/** A cylinder about the ship's z, walked on its inside all round: 60 ft to its floor, 40 ft long. */
const RADIUS = 60;
const cylinder = (name: string, r = RADIUS, long = 40): api.Edit => {
  const down = { kind: 'line', at: [0, 0, 0], along: [0, 0, 1], to: 'out' } as const;
  return api.makeRoom(
    { seen: { kind: 'run', run: { start: [r, 0, 0], legs: [{ id: 'l1', to: [-r, 0, 0], bulge: 1 }, { id: 'l2', to: [r, 0, 0], bulge: 1 }], closed: true, width: long, height: 9, down } } } as never,
    { name, surfaces: PLAIN, gravity: [{ mode: 'on', down, middle: 'weightless', pieces: null, turnDeg: 15 }] } as never,
  );
};
/** A ball walked on its inside, 26 ft to its floor. Its model is made first, so that its number is known. */
const FIT = { headroomFt: 2 * M, maxSlopeDeg: 45, insetFt: 0, floorFt: 0.1, sideFt: 0.1, maxFaces: 400 };
const ball = (name: string, of: number): api.Edit =>
  api.makeRoom(
    { seen: { kind: 'parts', ids: [of] }, walked: { kind: 'fit', of: [of], options: FIT, pieces: [] } } as never,
    { name, surfaces: NONE, gravity: [{ mode: 'on', down: { kind: 'point', at: [0, 0, 0], to: 'out' }, middle: 'weightless', pieces: null, turnDeg: 30 }] } as never,
  );
const BALL_FT = 8 * M;
const ballShell = api.addPartOfType('Mesh', { faces: [...api.sphere([0, 0, 0], BALL_FT + 1, 24, 12), ...api.reverseFacing(api.sphere([0, 0, 0], BALL_FT, 24, 12))] });

/** A box room turned by `deg` about the ship's y, its floor's middle at `at` in feet. */
const tilted = (name: string, at: V3, deg: number, surfaces: api.RoomSurfaces = PLAIN): api.Edit => {
  const [c, s] = [Math.cos((deg * Math.PI) / 180), Math.sin((deg * Math.PI) / 180)];
  return api.makeRoom({ starter: 'box', size: [12, 20, 9], frame: [c, 0, s, at[0], 0, 1, 0, at[1], -s, 0, c, at[2], 0, 0, 0, 1] } as never, { name, surfaces });
};

describe('sizes', () => {
  it('a step is the least that can be told from its neighbors on the screen', () => {
    expect([stepFor(0.02), stepFor(8), stepFor(0.05), stepFor(1e6)]).toEqual([0.5, 100, 1, 500]);
    // With meters shown it is a round number of meters.
    expect(stepIn(0.02 * M, 'm') / M).toBeCloseTo(0.5, 9);
    expect(stepIn(8, 'ft')).toBe(100);
  });
  it('a face with its back to the viewer is known by its normal', () => {
    expect(facesAway([0, 0, 1], [0, 1, -0.1])).toBe(true);
    expect(facesAway([0, 0, 1], [0, 1, 0.1])).toBe(false);
  });
});

describe('the camera where up is another', () => {
  const UPS: V3[] = [[1, 0, 0], [0, 0, -1], [0.6, 0, -0.8], [0, 0.8, 0.6]];
  it('tells a direction about an up and back', () => {
    for (const up of UPS) {
      const v: V3 = [0.3, -0.5, 0.7];
      outOfUp(up, intoUp(up, v)).forEach((x, i) => expect(x).toBeCloseTo(v[i]!, 9));
      outOfUp(up, [0, 0, 1]).forEach((x, i) => expect(x).toBeCloseTo(up[i]!, 9));
    }
  });
  it('stands with the feet on the floor and the head up as down has it', () => {
    for (const up of UPS) {
      const o = standPose([4, 5, 6], [0.2, 0.9, 0.1], 5.5, up);
      eyeOf(o).forEach((x, i) => expect(x).toBeCloseTo([4, 5, 6][i]! + up[i]! * 5.5, 6));
      // It looks level there.
      const e = eyeOf(o);
      expect(o.target.reduce((n, x, i) => n + (x - e[i]!) * up[i]!, 0)).toBeCloseTo(0, 6);
    }
    expect(floorAt({ point: [1, 2, 3], normal: [0, 0, -1] }, [0, 0, -1])).toEqual({ floor: [1, 2, 3] });
    expect(floorAt({ point: [1, 2, 3], normal: [0, 0, 1] }, [0, 0, -1])).toEqual({ floor: null, why: 'notFloor' });
  });
  it('a named view and a framed box have the ship upright again, seen from the same side', () => {
    const o = withUp({ target: [0, 0, 0], distance: 50, yaw: 0.7, pitch: 0.4, ortho: false }, [1, 0, 0]);
    expect(o.up).toEqual([1, 0, 0]);
    const f = frame(o, { min: [-1, -1, -1], max: [1, 1, 1] }, 1);
    expect(f.up).toBeUndefined();
    expect([f.yaw, f.pitch]).toEqual([expect.closeTo(0.7, 6), expect.closeTo(0.4, 6)]);
    expect(namedView(o, 'left')).toMatchObject({ pitch: 0, yaw: -Math.PI / 2 });
    expect(namedView(o, 'left').up).toBeUndefined();
  });
  it('who walks round the inside of a cylinder comes back to where they began, still looking ahead', () => {
    // Feet on a circle of 10 ft about y, down away from the middle.
    const upAt = (p: V3): V3 => {
      const l = Math.hypot(p[0], p[2]);
      return [-p[0] / l, 0, -p[2] / l];
    };
    const bounds = { step: (_from: V3, to: V3): V3 => ((l) => [(to[0] / l) * 10, to[1], (to[2] / l) * 10] as V3)(Math.hypot(to[0], to[2])), upAt };
    const w = new WalkSession(standPose([0, 0, -10], [1, 0, 0], 5, [0, 0, 1]), { within: { bounds, eyeFt: 5 } });
    const steps = 2000;
    for (let i = 0; i < steps; i++) w.stride(10 * Math.tan((2 * Math.PI) / steps), 0);
    eyeOf(w.pose).forEach((x, i) => expect(x).toBeCloseTo([0, 0, -5][i]!, 1));
    expect(w.pose.target[0] - eyeOf(w.pose)[0]).toBeCloseTo(3, 1);
  });
});

describe('what stands before a room', () => {
  const box = (x: number, y: number, z: number, h = 5) => ({ min: [x - h, y - h, z - h] as V3, max: [x + h, y + h, z + h] as V3 });
  const from = (p: V3) => () => p;
  it('is what the eye looks through to it, and nothing beside, behind, in or round it', () => {
    const eye = from([0, -100, 0]);
    const closed = box(0, 0, 0);
    expect(standsBefore(eye, closed, box(0, -30, 0))).toBe(true);
    expect(standsBefore(eye, closed, box(0, 30, 0))).toBe(false);
    expect(standsBefore(eye, closed, box(40, -30, 0))).toBe(false);
    expect(standsBefore(eye, closed, box(0, 0, 0, 2))).toBe(false);
    expect(standsBefore(eye, closed, box(0, 0, 0, 200))).toBe(false);
    // From in the room itself nothing does; from in another room, that one does.
    expect(standsBefore(from([0, 0, 0]), closed, box(3, 0, 0, 3))).toBe(false);
    expect(standsBefore(from([0, -30, 0]), closed, box(0, -30, 0))).toBe(true);
  });
});

describe('looking into the rooms of a ship', () => {
  let page: ReturnType<typeof fakePage>;
  beforeEach(() => void (page = fakePage()));
  afterEach(() => page.restore());

  /** The ship with one of the drawings on it, which hears of every change after the cut, as in the tab. */
  async function shown<D extends InteriorDrawing>(edits: readonly api.Edit[], make: (d: Awaited<ReturnType<typeof standRig>>['d']) => D) {
    const r = await standRig(page, edits);
    const it = make(r.d);
    const off = r.state.onChange((what) => it.update(what));
    r.draw();
    return { ...r, it, done: () => (off(), it.dispose(), r.close()) };
  }
  const idsOf = (r: { state: { view: { rooms: readonly { name: string; own: readonly number[]; parts: readonly number[] }[] } | null } }, name: string) => r.state.view!.rooms.find((x) => x.name === name)!;
  const rayTo = (from: V3, to: V3): THREE.Ray => new THREE.Ray(new THREE.Vector3(...from), new THREE.Vector3(...to).sub(new THREE.Vector3(...from)).normalize());
  const SHIP = [HULL, room('Cabin', 0, -3, 0, 4, 6), room('Bridge', 0, 5, 0, 5, 4)];

  it('the hull is glass while the tab shows, a click goes through it to the room, and the button shows it whole', async () => {
    const r = await shown(SHIP, (d) => new GlassHull(d));
    const hull = 1;
    const ray = rayTo([200, -3 * M, M], [0, -3 * M, M]);
    // The page's stand-in has every element in the page: this one isn't in it yet.
    const inPage = (value: boolean): unknown => Object.defineProperty(r.it.element, 'isConnected', { value, configurable: true });
    inPage(false);
    r.draw();
    expect(r.scene.onlyBy).toBeNull();
    expect(hitsAt(r.scene, ray)[0]).toBe(hull);
    // The workspace puts the button in the row: the tab shows.
    r.element.append(r.it.element as unknown as FakeEl);
    inPage(true);
    r.draw();
    expect(r.scene.onlyBy).toBe('rooms');
    expect(r.scene.glass(hull, 0)).toBe(true);
    expect(idsOf(r, 'Cabin').own).toContain(hitsAt(r.scene, ray)[0]);
    // Where no room is behind it, it is no more there than the air.
    expect(hitsAt(r.scene, rayTo([200, 12 * M, 3 * M], [0, 12 * M, 3 * M]))).toEqual([]);
    expect(r.view.toolPreview.glass.has(hull)).toBe(true);
    // A picked hull is seen as it is.
    r.view.edit.part = hull;
    r.draw();
    expect(r.scene.glass(hull, 0)).toBe(false);
    r.view.edit.part = null;
    r.it.element.click();
    expect(r.scene.onlyBy).toBeNull();
    expect(hitsAt(r.scene, ray)[0]).toBe(hull);
    expect(r.it.element.textContent).toBe(TEXT.interior.look.glass);
    r.it.element.click();
    expect(r.scene.onlyBy).toBe('rooms');
    r.done();
    expect(r.scene.onlyBy).toBeNull();
  });

  it('in Crew the walls of the rooms are glass too, and what stands in them is not', async () => {
    const table = api.addPartOfType('Mesh', { faces: api.box([-M / 2, -3 * M, 0], [M / 2, -2 * M, M]) });
    const r = await shown([...SHIP, table], (d) => new GlassHull(d));
    Object.defineProperty(r.it.element, 'isConnected', { value: true, configurable: true });
    const wall = idsOf(r, 'Cabin').own.find((id) => r.scene.object(id) !== null)!;
    const last = Math.max(...partRows(r.host.design).map((p) => p.id));
    r.draw();
    expect([r.scene.glass(1, 0), r.scene.glass(wall, 0)]).toEqual([true, false]);
    (r.d.ctx.jobs.interior as { now: string }).now = 'crew';
    r.draw();
    expect([r.scene.glass(1, 0), r.scene.glass(wall, 0), r.scene.glass(last, 0)]).toEqual([true, true, false]);
    // A click goes through hull and walls to the table.
    expect(hitsAt(r.scene, rayTo([0, -2.5 * M, 200], [0, -2.5 * M, 0]))).toEqual([last]);
    // Whole Hull is about the hull.
    r.it.element.click();
    expect([r.scene.glass(1, 0), r.scene.glass(wall, 0)]).toEqual([false, true]);
    r.it.element.click();
    r.done();
  });

  it('a new part shows without a word to the glass, and what stands outside every room is glass that a click can take', async () => {
    const gear = api.addPartOfType('Mesh', { faces: api.box([20 * M, 0, 0], [21 * M, M, M]) });
    const table = api.addPartOfType('Mesh', { faces: api.box([-M / 2, -3 * M, 0], [M / 2, -2 * M, M]) });
    const r = await standRig(page, [...SHIP, gear, table]);
    const { design, companion } = r.host;
    const last = Math.max(...partRows(design).map((p) => p.id));
    const g = glassOf(design, companion, r.state.view!.rooms, () => [], new Set());
    expect(g.faces.map((f) => f.part).sort()).toEqual([1, last - 1].sort());
    expect([...g.through]).toEqual([1]);
    r.scene.setGlass(g.faces, g.through, 'rooms');
    expect(hitsAt(r.scene, rayTo([200, M / 2, M / 2], [0, M / 2, M / 2]))).toContain(last - 1);
    r.close();
  });

  it('a ball is open to the eye from every side: the near half is neither drawn nor hit, the outside is glass', async () => {
    const r = await standRig(page, [ballShell, ball('Ball', 1)]);
    const row = idsOf(r, 'Ball');
    const { design, companion } = r.host;
    const g = glassOf(design, companion, r.state.view!.rooms, () => [], new Set());
    const outside = g.faces.find((f) => f.part === 1)!.faces as readonly number[];
    // The outer skin, and none of the inner one.
    expect(outside.length).toBe(api.sphere([0, 0, 0], 1, 24, 12).length);
    r.scene.setGlass(g.faces, g.through, 'rooms');
    const drawn = r.scene.object(1) as THREE.Mesh;
    for (const from of [[0, 0, 90], [0, 0, -90], [90, 0, 0], [-60, 60, 10]] as V3[]) {
      const caster = new THREE.Raycaster();
      caster.ray.copy(rayTo(from, [0.5, 0.7, 0.3]));
      const met = caster.intersectObject(drawn).filter((h) => !r.scene.glass(1, r.scene.drawnMaps(1)!.drawnToFace[h.faceIndex!]!));
      // The far inside alone, beyond the middle.
      expect(met.length).toBeGreaterThan(0);
      expect(met.every((h) => h.distance > Math.hypot(...from))).toBe(true);
    }
    // From inside, a wall all round.
    const caster = new THREE.Raycaster(new THREE.Vector3(1, 2, 3), new THREE.Vector3(0.3, -0.8, 0.2).normalize());
    expect(caster.intersectObject(drawn).length).toBeGreaterThan(0);
    expect(downOf(design, row.parts).kind).toBe('turns');
    r.close();
  });

  it('a box and a cylinder are open the same way', async () => {
    const r = await standRig(page, [cylinder('Drum'), room('Cabin', 60, 0, 0, 4, 6)]);
    const before = (own: readonly number[], from: V3, to: V3): number => {
      const caster = new THREE.Raycaster();
      caster.ray.copy(rayTo(from, to));
      const far = Math.hypot(...from.map((x, i) => x - to[i]!));
      return own.flatMap((id) => (r.scene.object(id) ? caster.intersectObject(r.scene.object(id)!) : [])).filter((h) => h.distance < far).length;
    };
    const drum = idsOf(r, 'Drum').own;
    // Up to a place in it from outside, nothing of its own is in the way.
    expect(before(drum, [300, 0, 1], [RADIUS - 1, 0, 1])).toBe(0);
    const cabin = idsOf(r, 'Cabin').own;
    for (const from of [[60 * M, 0, 300], [500, 0, 4], [60 * M, 300, 4], [60 * M, 0, -300]] as V3[]) expect(before(cabin, from, [60 * M, 0, 4])).toBe(0);
    r.close();
  });

  it('the cut goes along the up of the picked room, and Page Down leaves it for the next floor there is', async () => {
    const r = await standRig(page, [tilted('Loft', [0, 0, 40], 60), tilted('Attic', [60, 0, 40], 180), room('Cabin', 0, 0, 0, 4, 6)]);
    r.state.pickRooms([r.keyOf('Loft')]);
    const up: V3 = [Math.sin(Math.PI / 3), 0, 0.5];
    r.cut.surface!.up.forEach((x, i) => expect(x).toBeCloseTo(up[i]!, 5));
    const [plane] = r.scene.clipPlanes();
    [plane!.normal.x, plane!.normal.y, plane!.normal.z].forEach((x, i) => expect(x).toBeCloseTo(-up[i]!, 5));
    // The floor stays, and what is far over it goes.
    expect(plane!.distanceToPoint(new THREE.Vector3(0, 0, 40))).toBeGreaterThan(0);
    expect(plane!.distanceToPoint(new THREE.Vector3(...up.map((x, i) => [0, 0, 40][i]! + 400 * x)))).toBeLessThan(0);
    r.state.pickRooms([r.keyOf('Attic')]);
    expect(r.cut.surface!.up[2]).toBeCloseTo(-1, 5);
    // The camera sees that floor, from below the ship.
    expect(r.viewport.basis().toward[2]).toBeLessThan(0);
    expect(r.state.stepFloor(-1)).toBe(true);
    expect(r.cut.surface!.up).toEqual([0, 0, 1]);
    r.close();
  });

  it('a room whose down turns is not cut, and the rooms between it and the eye are left out while it is picked', async () => {
    const r = await shown([cylinder('Drum'), room('Outer', 40, 0, 1, 4, 6), room('Behind', -40, 0, 1, 4, 6), room('Booth', 5, 0, 1, 3, 3)], (d) => new NearWalls(d));
    const look = (o: Partial<Orbit>): void => {
      r.viewport.orbit = { target: [0, 0, 0], distance: 400, yaw: Math.PI / 2, pitch: 0, ortho: false, ...o };
      r.draw();
    };
    const seen = (name: string): boolean => idsOf(r, name).own.some((id) => r.scene.inSight(id));
    look({});
    expect(seen('Outer')).toBe(true);
    r.state.pickRooms([r.keyOf('Drum')]);
    expect(r.cut.surface).toBeNull();
    expect(r.scene.clipPlanes()).toHaveLength(0);
    expect([seen('Outer'), seen('Behind'), seen('Booth'), seen('Drum')]).toEqual([false, true, true, true]);
    // Seen from the other side it is the other one.
    look({ yaw: -Math.PI / 2 });
    expect([seen('Outer'), seen('Behind')]).toEqual([true, false]);
    // Not while something is held.
    r.d.held.hold(true);
    look({});
    expect(seen('Behind')).toBe(false);
    r.d.held.hold(false);
    r.state.pickRooms([]);
    expect([seen('Outer'), seen('Behind')]).toEqual([true, true]);
    r.done();
  });

  it('arrows stand where down turns, one in a tilted room and none in an upright one', async () => {
    const r = await shown([cylinder('Drum'), tilted('Loft', [0, 0, 80], 60), room('Cabin', 60, 0, 0, 4, 6)], (d) => new DownArrows(d));
    const { design } = r.host;
    const { marks } = downMarks(design, idsOf(r, 'Drum').parts);
    // On the floor all round, each with its up toward the axis, no two neighbors more than 15 degrees or 20 ft apart.
    for (const m of marks) {
      expect(Math.hypot(m.at[0], m.at[1])).toBeGreaterThan(RADIUS - 15);
      expect(m.up[0] * m.at[0] + m.up[1] * m.at[1]).toBeLessThan(0);
    }
    const turns = [...new Set(marks.map((m) => Math.round((Math.atan2(m.up[1], m.up[0]) * 180) / Math.PI)))].sort((a, b) => a - b);
    expect(turns.length).toBeGreaterThanOrEqual(24);
    turns.forEach((t, i) => expect((i ? t : t + 360) - (i ? turns[i - 1]! : turns.at(-1)!)).toBeLessThanOrEqual(16));
    for (const m of marks) expect(marks.some((o) => o !== m && Math.hypot(...o.at.map((x, i) => x - m.at[i]!)) <= APART_FT + 0.5)).toBe(true);
    expect(downMarks(design, idsOf(r, 'Loft').parts).marks).toHaveLength(1);
    expect(downMarks(design, idsOf(r, 'Cabin').parts).marks).toHaveLength(0);
    expect(r.boxOf('which way is down')).not.toBeNull();
    // For the crew's ways they are away.
    (r.d.ctx.jobs.interior as { now: string }).now = 'crew';
    r.draw();
    expect(r.d.overlay.getObjectByName('which way is down')!.children.some((c) => c.visible)).toBe(false);
    r.done();
  });

  it('a cylinder of a mile has no more arrows than one can draw', async () => {
    const r = await standRig(page, [cylinder('Colony', 2600, 5000)]);
    const { marks, apart } = downMarks(r.host.design, idsOf(r, 'Colony').parts);
    expect(apart).toBeGreaterThan(APART_FT);
    expect(marks.length).toBeGreaterThan(24);
    expect(marks.length).toBeLessThan(1000);
    r.close();
  });

  it('a room without walls is drawn by the space where people can be, and so is the space that is picked', async () => {
    const r = await shown([tilted('Walkway', [0, 0, 0], 0, NONE), room('Cabin', 30, 0, 0, 4, 6)], (d) => new BareRooms(d));
    const named = (id: number) => r.d.overlay.getObjectByName(`walked space ${id}`);
    const [walkway, cabin] = [idsOf(r, 'Walkway').parts, idsOf(r, 'Cabin').parts];
    expect(walkway.every((id) => named(id))).toBe(true);
    expect(cabin.some((id) => named(id))).toBe(false);
    // Its fronts look into the room, so the near side is open here too.
    const mesh = named(walkway[0]!) as THREE.Mesh;
    mesh.geometry.computeBoundingBox();
    const middle = mesh.geometry.boundingBox!.getCenter(new THREE.Vector3());
    const at = mesh.geometry.getAttribute('position');
    const [a, b, c] = [0, 1, 2].map((k) => new THREE.Vector3().fromBufferAttribute(at, k)) as [THREE.Vector3, THREE.Vector3, THREE.Vector3];
    expect(b.clone().sub(a).cross(c.clone().sub(a)).dot(middle.sub(a))).toBeGreaterThan(0);
    r.state.pickRooms([r.keyOf('Cabin')]);
    r.state.setSpace('walked');
    expect(cabin.every((id) => named(id))).toBe(true);
    r.state.setSpace('seen');
    expect(cabin.some((id) => named(id))).toBe(false);
    r.done();
  });

  it('a person stands beside what is held, on the floor there, and gets a ring where they would be lost', async () => {
    const r = await shown([room('Cabin', 0, 0, 0, 6, 6), tilted('Attic', [60, 0, 40], 180)], (d) => new Person(d));
    const grab = (g: Partial<api.Grab>): api.Grab => ({ held: 'wall', room: 1, of: 'p1.1', at: [3 * M, 0, 4], out: [1, 0, 0], up: [0, 0, 1], stretch: [-4, 4], lines: [], found: false, whole: false, ...g });
    const { design } = r.host;
    const s = besideGrab(design, grab({}));
    expect(s.feet[2]).toBeCloseTo(0, 0);
    expect(s.feet[0]).toBeLessThan(3 * M);
    const over = besideGrab(design, grab({ at: [54, 0, 36], out: [-1, 0, 0], up: [0, 0, -1] }));
    expect(over.up[2]).toBeCloseTo(-1, 6);
    expect(over.feet[2]).toBeCloseTo(40, 0);
    const figure = () => r.d.overlay.getObjectByName('operator figure')!;
    expect(figure().visible).toBe(false);
    r.viewport.orbit = { target: [0, 0, 0], distance: 40, yaw: 0.5, pitch: 0.4, ortho: false };
    r.d.held.point(grab({}));
    r.d.held.hold(true);
    expect(figure().visible).toBe(true);
    expect(r.boxOf('person')).toBeNull();
    const tall = r.boxOf('operator figure')!;
    expect(tall.max.z - tall.min.z).toBeGreaterThan(PERSON_FT * 0.9);
    // From a mile off.
    r.viewport.orbit = { ...r.viewport.orbit, distance: 5280 };
    expect(PERSON_FT / r.viewport.feetPerPixelAt()).toBeLessThan(LOST_PX);
    r.draw();
    expect(r.boxOf('person')).not.toBeNull();
    r.d.held.hold(false);
    expect(figure().visible).toBe(false);
    expect(r.d.overlay.getObjectByName('person')!.children.some((c) => c.visible)).toBe(false);
    r.done();
  });

  it('Stand Here has the up of the floor that was clicked, in a cylinder and in a ball', async () => {
    for (const edits of [[cylinder('Round')], [ballShell, ball('Round', 1)]]) {
      const r = await standRig(page, edits);
      const { design } = r.host;
      const far = edits.length === 1 ? RADIUS - 1 : BALL_FT - 1;
      for (const way of [[1, 0, 0], [0, 1, 0], [-0.6, 0.8, 0]] as V3[]) {
        const near = way.map((x) => x * far) as unknown as V3;
        const up = upOver(design, near, way.map((x) => -x) as unknown as V3)!;
        // Toward the middle, as near as one down for each patch comes.
        expect(-(up[0] * way[0] + up[1] * way[1] + up[2] * way[2])).toBeGreaterThan(Math.cos((25 * Math.PI) / 180));
      }
      // By its row in the list, and walking on from there: the feet stay on a floor and the up goes along.
      standInRoom(r.d, r.keyOf('Round'));
      expect(r.moves.standsIn).toBe(true);
      const eye = r.moves.standingEye!;
      expect(walkedAt(design, eye)).not.toBeNull();
      const { up } = r.viewport.orbit;
      expect(up ?? [0, 0, 1]).not.toEqual([0, 0, 1]);
      expect(r.key('KeyW')).toBe(true);
      page.frames(80);
      r.key('KeyW', { up: true });
      page.frames(2);
      expect(Math.hypot(...r.moves.standingEye!.map((x, i) => x - eye[i]!))).toBeGreaterThan(3);
      expect(walkedAt(design, r.moves.standingEye!)).not.toBeNull();
      r.key('Escape');
      expect(r.viewport.orbit.up).toBeUndefined();
      r.close();
    }
  });

  it('nobody walks out of the space where people can be', async () => {
    const r = await standRig(page, [tilted('Loft', [0, 0, 40], 60)]);
    const up: V3 = [Math.sin(Math.PI / 3), 0, 0.5];
    const b = walkedBounds(() => r.host.design, up);
    const to = b.step([0, 0, 40], [0, 200, 40]);
    expect(to[1]).toBeGreaterThan(5);
    expect(to[1]).toBeLessThan(10.5);
    r.close();
  });
});

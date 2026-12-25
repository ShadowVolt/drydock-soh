// SPDX-License-Identifier: MIT
// Pointing at the ship lights a strip and names it, and what is lit in the pane lights on the ship (surface/ship-pointer.ts, view/fly.ts).
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TEXT } from '../src/shared/text';
import type { Orbit } from '../src/renderer/view/camera-math';
import { FLY_MS, flyTo } from '../src/renderer/view/fly';
import { GLASS, LIT } from '../src/renderer/view/only-texture';
// Test-only deep import: a door with two stored meshes.
import { boxFaces, decodeStateMeshes, withStateMeshes } from '../../../tools/test/parts';
import { installFakeDom } from './helpers/fake-dom';
import { countOf, listed, marksOf, settle, shipRig } from './helpers/ship-rig';
import { sampleUse } from './helpers/trim-use';

const t = TEXT.surface.ship;
const kinds = TEXT.surface.use.kinds;

/**
 * The parts sampleUse speaks of: 1 and 2 are meshes, 3 a door that stands open (state 10). Every face shows Trim but two:
 * face 4 of part 2 shows Plates, and face 5 of it is on a slot with no texture in the list. No part stands beside another
 * along an axis, so a ray at a face of one meets no other.
 */
function sampleShip(): { d: api.Design; c: api.Companion } {
  const d0 = api.applyEdits(api.newDesign('spacecraft', 'T'), [
    api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [4, 4, 4]) }),
    api.addPartOfType('Mesh', { faces: api.box([20, 20, 20], [24, 24, 24]) }),
    api.addDoor(api.box([40, 40, 40], [40.5, 43, 47])),
  ]).design;
  const door = api.getPart(d0, 3)!;
  const closed = decodeStateMeshes(door)!.meshes.find((m) => m.state === 0)!.faces;
  const two = withStateMeshes(door, [{ state: 0, faces: closed }, { state: 10, faces: boxFaces([40, 43, 40], [40.5, 46, 47]) }]);
  const both = { ...d0, parts: d0.parts.map((p) => (p.id === 3 ? (two as unknown as api.Part) : p)) } as api.Design;
  const d = api.applyEdits(both, [api.setPartState(3, api.DOOR_STATES.Open), api.setFaceAttributes(2, [4], { texIndex: 3 }), api.setFaceAttributes(2, [5], { texIndex: 4 })]).design;
  return { d, c: listed([['Trim', 0], ['Plates', 3]]) };
}

/** That ship with Trim open and the worker's answer there. */
async function rig(use: api.TrimUse = sampleUse()) {
  const { d, c } = sampleShip();
  const r = shipRig(d, c, use);
  r.texture.set('tex-1');
  await settle();
  return r;
}
type Rig = Awaited<ReturnType<typeof rig>>;
/** The lit corners of parts 1, 2 and 3. */
const litOn = (r: Rig): number[] => [1, 2, 3].map((id) => countOf(marksOf(r.scene, id), LIT));

describe('pointing at the ship', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it('pointing at the ship lights its strip and names it', async () => {
    const r = await rig();
    expect(r.pointAt(1, 0)).toEqual([t.strip(1, kinds.walls), t.where('Mesh', 'Bridge')]);
    expect(r.open.hot?.place).toBe('band-1');
    // Faces 0 and 1 of part 1, and face 0 of part 2.
    expect(litOn(r)).toEqual([12, 6, 0]);
    expect(r.scene.litEdges).toBeGreaterThan(0);
    // A door is in no room, and the face of its other state isn't lit.
    expect(r.pointAt(3, 0)?.[1]).toBe(api.PART_REFERENCE[api.getPart(r.host.design, 3)!.type]!.title);
    expect(litOn(r)).toEqual([6, 0, 6]);
  });

  it('a named strip goes by its name', async () => {
    const u = sampleUse();
    const r = await rig(sampleUse({ places: u.places.map((p) => (p.id === 'band-2' ? { ...p, name: 'Skirting' } : p)) }));
    expect(r.pointAt(1, 2)).toEqual(['Skirting', t.where('Mesh', 'Bridge')]);
  });

  it('a piece is named and only that one lights', async () => {
    const r = await rig();
    const piece = sampleUse().places.find((p) => p.id === 'box-4')!;
    // The piece is laid twice, on faces 1 and 2 of part 2.
    expect(r.pointAt(2, 2)).toEqual([TEXT.surface.sheets.picture.pieceName(1), t.where('Mesh', 'Galley')]);
    expect(r.open.hot).toEqual({ place: 'box-4', islands: [6] });
    expect(litOn(r)).toEqual([0, 6, 0]);
  });

  it('over a face of another texture nothing lights and its texture is named', async () => {
    const r = await rig();
    // As glass it is the view's own to name: it says what a click there takes.
    expect(r.pointAt(2, 4)).toBeNull();
    r.open.only = false;
    expect(r.pointAt(1, 0)).not.toBeNull();
    expect(r.pointAt(2, 4)?.[0]).toBe('Plates');
    expect(r.open.hot).toBeNull();
    expect(litOn(r)).toEqual([0, 0, 0]);
    expect(r.pointAt(2, 5)?.[0]).toBe(t.noTexture);
  });

  it('while something is picked the tip still names, and nothing dims', async () => {
    const r = await rig();
    r.open.hold({ place: 'band-2' });
    r.set({ picking: true });
    expect(r.pointAt(1, 0)?.[0]).toBe(t.strip(1, kinds.walls));
    expect(r.open.hot).toBeNull();
    expect(litOn(r)).toEqual([0, 0, 0]);
    expect(r.scene.litEdges).toBe(0);
    // What the pane points at lights all the same: the rows have Map on them.
    r.open.point({ place: 'band-1' });
    expect(litOn(r)).toEqual([12, 6, 0]);
  });

  it('after a click on the ship nothing stays lit from pointing, until the pointer moves', async () => {
    const r = await rig();
    r.pointAt(1, 0);
    expect(litOn(r)).toEqual([12, 6, 0]);
    // The click picks the face, and the pointer rests where it was.
    r.set({ picking: true });
    expect(r.open.hot).toBeNull();
    expect(litOn(r)).toEqual([0, 0, 0]);
    expect(r.scene.litEdges).toBe(0);
    // Unpicked, still at rest: nothing lights by itself. It does as the pointer moves.
    r.set({ picking: false });
    expect(litOn(r)).toEqual([0, 0, 0]);
    r.pointAt(1, 0);
    expect(litOn(r)).toEqual([12, 6, 0]);
    // What the pane points at isn't the ship's to let go.
    r.leave();
    r.open.point({ place: 'band-2' });
    r.set({ picking: true });
    expect(litOn(r)).toEqual([6, 0, 6]);
  });

  it('the pointer leaving gives back what is held', async () => {
    const r = await rig();
    r.open.hold({ place: 'band-2' });
    const held = litOn(r);
    r.pointAt(1, 0);
    expect(litOn(r)).toEqual([12, 6, 0]);
    r.leave();
    expect(r.open.hot).toBeNull();
    expect(litOn(r)).toEqual(held);
    expect(held).toEqual([6, 0, 6]);
  });

  it('on another tab with the pane open the ship stays whole, and strips light on it', async () => {
    const r = await rig();
    r.pointAt(1, 0);
    r.set({ detailing: false });
    expect(r.scene.only).toBe(false);
    // There, and in Materials, the view names its parts itself: the pane's rows light the ship, and the pointer on the ship doesn't.
    expect(r.view.pointed).toBeNull();
    expect(r.open.hot).toBeNull();
    expect(litOn(r)).toEqual([0, 0, 0]);
    r.open.point({ place: 'band-1' });
    expect(litOn(r)).toEqual([12, 6, 0]);
    expect(countOf(marksOf(r.scene, 2), GLASS)).toBe(0);
    r.set({ pane: false });
    expect(r.scene.litEdges).toBe(0);
    r.open.point({ place: 'band-2' });
    expect(r.scene.litEdges).toBe(0);
  });

  it('a tool that aims at faces has the ship to itself', async () => {
    const r = await rig();
    r.open.hold({ place: 'band-1' });
    r.set({ aiming: true });
    expect(r.view.pointed).toBeNull();
    expect(r.scene.litEdges).toBe(0);
    r.set({ aiming: false });
    expect(litOn(r)).toEqual([12, 6, 0]);
  });

  it('lit lines go while a part is dragged and come back with the next answer', async () => {
    const r = await rig();
    r.open.hold({ place: 'band-1' });
    const edges = r.scene.litEdges;
    expect(edges).toBeGreaterThan(0);
    const up = api.translation([0, 0, 2]);
    r.scene.setPreview([1, 2], up);
    expect(r.scene.litEdges).toBe(0);
    // Called off, they stand where they stood.
    r.scene.setPreview([1, 2], null);
    expect(r.scene.litEdges).toBe(edges);
    r.scene.setPreview([1, 2], up);
    r.host.use = sampleUse();
    const step = r.host.edit('Move', [api.transformParts([1, 2], up)]);
    r.scene.setPreview([1, 2], null);
    // The step is there and the answer isn't: the faces stay lit, and their outline would be the old one.
    expect(r.scene.litEdges).toBe(0);
    expect(litOn(r)).toEqual([12, 6, 0]);
    await step;
    await settle();
    expect(r.scene.litEdges).toBe(edges);
  });

  it('what it put on the view goes with it', async () => {
    const r = await rig();
    r.open.hold({ place: 'band-1' });
    r.ship.dispose();
    expect(r.scene.only).toBe(false);
    expect(r.scene.litEdges).toBe(0);
    expect(r.view.pointed).toBeNull();
    expect(r.element.querySelector('.only-chip')).toBeNull();
  });
});

describe('the flight', () => {
  let frames: ((now: number) => void)[];
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
    frames = [];
    vi.stubGlobal('requestAnimationFrame', (fn: (now: number) => void) => frames.push(fn));
    vi.stubGlobal('cancelAnimationFrame', () => void (frames = []));
    vi.spyOn(performance, 'now').mockReturnValue(1_000);
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    dom.restore();
  });
  const frame = (at: number): void => frames.splice(0).forEach((fn) => fn(1_000 + at));
  const from: Orbit = { target: [0, 0, 0], distance: 100, yaw: 0, pitch: 0.2, ortho: false };
  const to: Orbit = { target: [10, 0, 0], distance: 20, yaw: 0, pitch: 0.2, ortho: false };
  const view = () => ({ orbit: from, drawn: 0, invalidate(): void { this.drawn++; } });

  it('it slows toward the end, and ends where it was sent', () => {
    const v = view();
    let there = 0;
    flyTo(v, to, FLY_MS, () => void there++);
    frame(FLY_MS / 2);
    // Half of the time, seven eighths of the way.
    expect(v.orbit.target[0]).toBeCloseTo(8.75, 6);
    expect(v.orbit.distance).toBeCloseTo(30, 6);
    expect(there).toBe(0);
    frame(FLY_MS);
    expect(v.orbit).toBe(to);
    expect([there, frames.length, v.drawn]).toEqual([1, 0, 2]);
  });

  it('a camera drag stops the flight', () => {
    const v = view();
    let there = 0;
    flyTo(v, to, FLY_MS, () => void there++);
    frame(100);
    const dragged = { ...v.orbit, yaw: 1 };
    v.orbit = dragged;
    frame(200);
    expect(v.orbit).toBe(dragged);
    expect([frames.length, there]).toEqual([0, 0]);
  });

  it('its answer stops it', () => {
    const v = view();
    const stop = flyTo(v, to);
    frame(100);
    const at = v.orbit;
    stop();
    frame(200);
    expect(v.orbit).toBe(at);
  });

  it('Show on Ship goes to the lit faces from the side the camera is on, no nearer than 14 ft and no farther than 150', async () => {
    const r = await rig();
    const was = r.view.viewport.orbit;
    const show = (place: string): Orbit => {
      r.open.hold(null);
      r.open.hold({ place });
      r.ship.show(r.open.lit()!);
      frame(FLY_MS);
      return r.view.viewport.orbit;
    };
    for (const place of ['band-1', 'box-4']) {
      const at = show(place);
      expect([at.yaw, at.pitch, at.ortho]).toEqual([was.yaw, was.pitch, was.ortho]);
      expect(at.distance).toBeGreaterThanOrEqual(14);
      expect(at.distance).toBeLessThanOrEqual(150);
    }
    expect(r.moves()).toBe(4);
  });
});

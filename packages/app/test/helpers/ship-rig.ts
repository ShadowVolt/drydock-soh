// SPDX-License-Identifier: MIT
// The open texture on a ship in Node: a real ShipScene, the open texture over a host whose trimUse answer the test gives, and
// the ShipPointer between them, with the tab's state as four flags. No WebGL: what is drawn is read from the scene's buffers.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { ShipPointer } from '../../src/renderer/surface/ship-pointer';
import type { Orbit } from '../../src/renderer/view/camera-math';
import { MARK_ATTRIBUTE } from '../../src/renderer/view/only-texture';
import { ShipScene } from '../../src/renderer/view/ship-scene';
import { FakeEl } from './fake-dom';
import { redraw } from './redraw';
import { rigHost, rigOpen } from './uv-rig';

/** A scene whose pictures are all there and solid. */
export const plainScene = (): ShipScene => new ShipScene({ texture: () => new THREE.Texture(), clear: () => undefined });

/** A companion with a texture on each of `slots`: 'tex-1', 'tex-2' and on, named as given. */
export function listed(slots: readonly (readonly [name: string, slot: number, rect?: readonly [number, number, number, number]])[]): api.Companion {
  const textures = slots.map(([name, slot, rect], i) => ({ id: `tex-${i + 1}`, name, source: { slot }, depth: 32, dither: false, repeats: !rect, place: { slot, ...(rect ? { rect } : {}) } }));
  return { ...api.EMPTY_COMPANION, surface: { textures, pins: [], repeatSize: null } } as unknown as api.Companion;
}

/** The number of each drawn corner of part `id`: GLASS, SHOWS or LIT. */
export const marksOf = (scene: ShipScene, id: number): number[] => marksOn(scene.object(id) as THREE.Mesh);
export const marksOn = (mesh: THREE.Mesh): number[] => Array.from((mesh.geometry.getAttribute(MARK_ATTRIBUTE) as THREE.BufferAttribute | undefined)?.array ?? []);
/** How many of `marks` are `what`. */
export const countOf = (marks: readonly number[], what: number): number => marks.filter((x) => x === what).length;

/** Lets the answers under way come in. */
export const settle = (): Promise<void> => new Promise((done) => setTimeout(done, 0));

export function shipRig(d: api.Design, companion: api.Companion, use: api.TrimUse | null = null) {
  const host = rigHost(d, companion);
  host.use = use;
  const scene = plainScene();
  scene.load(d);
  const { open, texture } = rigOpen(host, null);
  const flags = { detailing: true, pane: true, picking: false, aiming: false };
  let ray = new THREE.Ray();
  let moved = 0;
  const viewport = { orbit: { target: [0, 0, 0], distance: 60, yaw: 0.6, pitch: 0.35, ortho: false } as Orbit, invalidate: () => undefined, ray: () => ray, webgl: false };
  const element = new FakeEl('div');
  const view = { scene, viewport, element, cameraMoved: () => void moved++, pointed: null as ((px: readonly [number, number] | null) => readonly [string, string] | null) | null };
  const ship = new ShipPointer({
    ctx: { session: { host }, view } as never,
    open,
    detailing: () => flags.detailing,
    pane: () => flags.pane,
    picking: () => flags.picking,
    aiming: () => flags.aiming,
  });
  // The view has a step first, then the open texture, then the ship: as the page has it.
  host.onChange(() => {
    redraw(scene, host.design);
    open.stepped();
    ship.changed();
  });
  return {
    host, scene, open, texture, ship, view, element,
    moves: () => moved,
    /** Turns the tab's state to `o` and tells the ship. */
    set(o: Partial<typeof flags>): void {
      Object.assign(flags, o);
      ship.changed();
    },
    /** The pointer goes to the view's face `face` of part `part`, looked at from half a foot before it; what the tip says. */
    pointAt(part: number, face: number): readonly [string, string] | null {
      const { mesh, tris } = scene.faceDrawing(part, face)!;
      const at = mesh.geometry.getAttribute('position');
      const middle = new THREE.Vector3();
      for (let k = 0; k < 3; k++) middle.add(new THREE.Vector3().fromBufferAttribute(at, 3 * tris[0]! + k).divideScalar(3));
      const way = new THREE.Vector3(...scene.faceWay(part, face)!);
      ray = new THREE.Ray(middle.clone().addScaledVector(way, 0.5), way.clone().negate());
      return view.pointed?.([100, 100]) ?? null;
    },
    leave: () => view.pointed?.(null) ?? null,
  };
}

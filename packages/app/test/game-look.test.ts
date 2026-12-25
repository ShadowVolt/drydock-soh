// SPDX-License-Identifier: MIT
// The look "As in game" (renderer/view/game-look.ts) in Node: which light each part is given and what is drawn, no WebGL. What the
// light itself comes to is core's (core-rs: interior/proof/game_look.rs), and the smoke holds the picture against a render.
import { describe, expect, it, vi } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { DEFAULT_DISPLAY, toggled } from '../src/shared/display-state';
import { GameLook } from '../src/renderer/view/game-look';
import { PaintedMaterial } from '../src/renderer/view/painted-material';
import { ROOM_LIGHT_ATTRIBUTE } from '../src/renderer/view/room-light';
import { ShipScene, type TextureSource } from '../src/renderer/view/ship-scene';
import { AT_REST, withEntry } from '../src/shared/ship-condition';
import { ShipModels } from '../src/renderer/view/ship-models';
import { shipStateChoices } from '../src/renderer/view/ship-state';
import { redraw } from './helpers/redraw';

const textures = (): TextureSource => ({ texture: () => null, clear: () => {}, own: () => null });
const GAME = toggled(DEFAULT_DISPLAY, 'game');

/** A hull with a room of each light in it, and a light bulb, which no finished ship shows. */
function ship(): api.Design {
  const room = (name: string, x: number, light: 'Bright' | 'Dim' | 'Dark'): api.Edit => api.addRoom({ box: [[x, 0, 0], [x + 10, 10, 10]] }, { name, light, sunlit: false });
  return api.applyEdits(api.newDesign('spacecraft', 'T'), [
    api.addPartOfType('Hull', { faces: api.box([-40, -40, -40], [40, 40, 40]) }),
    room('Mess', -30, 'Bright'),
    room('Cabin', -10, 'Dim'),
    room('Hold', 10, 'Dark'),
    api.addPartOfType('LightBulb', { at: [0, 0, 50], facing: [0, 1, 0] }),
  ]).design;
}

function shown(d: api.Design) {
  const scene = new ShipScene(textures());
  scene.load(d);
  const draws = new Set<() => void>();
  const warn = vi.fn();
  // One host, as the page has: a question is asked again for as long as the host changes under it.
  const host = { interior: async () => ({ ok: false, stale: true }), onChange: () => () => {} } as never;
  const cam = new THREE.PerspectiveCamera();
  cam.position.set(0, 0, 500);
  cam.updateMatrixWorld();
  const look = new GameLook({ scene, viewport: { invalidate: () => {}, placedCamera: () => cam, gl: null }, host: () => host, clock: () => ({ step: 0, rand: 0, seconds: 0 }), onDraw: (fn) => (draws.add(fn), () => void draws.delete(fn)), warn, words: { cantLook: (w) => w, noModels: '' } });
  /** The part of that type, or the room of that place in ship()'s. */
  const idOf = (type: string, n = 0): number => Array.from(d.parts).filter((p) => api.partTypeName(p.type) === type)[n]!.id;
  const light = (id: number): number[] | null => {
    const a = (scene.object(id) as THREE.Mesh).geometry.getAttribute(ROOM_LIGHT_ATTRIBUTE);
    return a ? [...(a.array as Float32Array)] : null;
  };
  return { scene, look, warn, idOf, light, draw: () => draws.forEach((fn) => fn()) };
}

describe('As in game', () => {
  it('lights a Dim room less than a Bright one and a Dark one least, with no sun in any, and the hull by the suns and the ship', () => {
    const s = shown(ship());
    s.scene.setDisplay(GAME);
    expect(s.warn).not.toHaveBeenCalled();
    const [mess, cabin, hold, hull] = [s.idOf('Room'), s.idOf('Room', 1), s.idOf('Room', 2), s.idOf('Hull')].map((id) => s.light(id)!);
    expect(mess![0]!).toBeGreaterThan(cabin![0]!);
    expect(cabin![0]!).toBeGreaterThan(hold![0]!);
    expect([mess![3], cabin![3], hold![3], hull![3]]).toEqual([0, 0, 0, 3]);
    const m = ((s.scene.object(s.idOf('Hull')) as THREE.Mesh).material as THREE.Material[])[0];
    expect(m instanceof PaintedMaterial && m.onShip).toBe(true);
  });

  it('leaves out what a finished ship has not, and gives all of it back with the solid look', () => {
    const s = shown(ship());
    const bulb = s.idOf('LightBulb');
    expect(s.scene.inSight(bulb)).toBe(true);
    s.scene.setDisplay(GAME);
    expect([s.scene.object(bulb)!.visible, s.scene.inSight(bulb)]).toEqual([false, false]);
    s.scene.setDisplay(DEFAULT_DISPLAY);
    expect([s.scene.object(bulb)!.visible, s.light(s.idOf('Room'))]).toEqual([true, null]);
  });

  it('is another way of drawing for each condition, which the menu marks', () => {
    const s = shown(ship());
    s.scene.setDisplay(GAME);
    expect(s.look.frame(31, { step: 0, rand: 0 })).toBeNull();
    s.scene.setCondition(withEntry(AT_REST, 'state damaged'));
    expect(s.look.frame(31, { step: 0, rand: 0 })).toMatchObject({ file: 'EffDamage5.png', lit: true });
    expect(s.look.moving).toBe(true);
    s.scene.setCondition(withEntry(s.scene.condition, 'state warp'));
    expect(s.look.frame(31, { step: 2, rand: 0 })).toMatchObject({ file: 'EffWarp3.png', lit: false });
    expect(shipStateChoices(s.scene.condition).filter((c) => c.current).map((c) => c.id)).toEqual(['state warp', 'alert off']);
    s.draw();
  });

  it('stands a model where its part is, by its own light, in place of the ones before', () => {
    const s = shown(ship());
    const models = new ShipModels(s.scene, () => null);
    const mesh = { name: 'table' as const, position: Float32Array.of(0, 0, 0, 0, 1, 0, 1, 0, 0), normal: new Float32Array(9), uv: Float32Array.of(0, 0, 0, 1, 1, 0) };
    const placed = { mesh: 0, part: 1, kind: 'table' as const, at: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 5, 6, 7, 1], picture: 'x.png', up: [0, 0, 1] as [number, number, number], unlit: false, room: 'Mess', ambient: [0.5, 0.5, 0.5] as [number, number, number] };
    for (let i = 0; i < 2; i++) models.show({ meshes: [mesh], placed: [placed], floor: 0.2, missing: false });
    expect(models.group.children).toHaveLength(1);
    const m = models.group.children[0] as THREE.Mesh;
    expect(new THREE.Vector3().setFromMatrixPosition(m.matrix).toArray()).toEqual([5, 6, 7]);
    // The game's front, clockwise, turned to three's.
    expect([...(m.geometry.getAttribute('position').array as Float32Array)]).toEqual([0, 0, 0, 1, 0, 0, 0, 1, 0]);
    const l = m.geometry.getAttribute(ROOM_LIGHT_ATTRIBUTE).array;
    expect([l[0]!.toFixed(3), l[3]]).toEqual(['0.400', 1]);
  });

  it('follows a step', () => {
    const d = ship();
    const s = shown(d);
    s.scene.setDisplay(GAME);
    const room = s.idOf('Room');
    const was = s.light(room)![0]!;
    redraw(s.scene, api.applyEdits(d, [api.setPartSettings(room, { light: 0 })]).design);
    expect(s.light(room)![0]!).toBeLessThan(was);
  });
});

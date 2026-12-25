// SPDX-License-Identifier: MIT
// The door marks (renderer/view/door-marks.ts): while one door is selected, its collision box dashed, the voids tied to
// its Open state and its walk paths, and its switches as dots where the game puts them, hollow where unset. Built on
// a real ShipScene's overlays, so the clip planes and the one-box rule are the scene's own.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { questions } from '../src/shared/questions';
import * as api from '@drydock-soh/core/api';
import { DoorMarks } from '../src/renderer/view/door-marks';
import { ShipScene, type TextureSource } from '../src/renderer/view/ship-scene';
import { VIEW_COLOURS } from '../src/renderer/theme';

const W = 38 / 12;

class FakeTextures implements TextureSource {
  texture(): THREE.Texture | null {
    return null;
  }
  clear(): void {}
}

/** Bridge and Hold 1.5 ft apart with addDoorBetween's door between them: 11 states, a doorway void, a path, two switches. */
function builderDoor(): { d: api.Design; id: number; room: number } {
  let d = api.applyEdits(api.newDesign('spacecraft', 'Doors'), [
    api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }),
    api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Hold' }),
  ]).design;
  const room = (g: string): number => d.parts.find((p) => api.partTypeName(p.type) === 'Room' && p.header.group === g)!.id;
  d = api.applyEdits(d, [api.addDoorBetween(room('Bridge'), room('Hold'), { center: [20.75, 6 + W / 2, 4] })]).design;
  return { d, id: d.parts.find((p) => api.partTypeName(p.type) === 'Door')!.id, room: room('Bridge') };
}

/** A lone door from a box, with `opts`' switches. */
function plainDoor(opts: api.DoorOptions = {}): { d: api.Design; id: number } {
  const d = api.applyEdits(api.newDesign('spacecraft', 'S'), [api.addDoor(api.box([0, 0, 0], [0.5, 3, 6]), opts)]).design;
  return { d, id: d.parts.find((p) => p.type === api.PART_TYPES.Door)!.id };
}

function marksOn(scene: ShipScene): { marks: DoorMarks; draws: () => number } {
  let n = 0;
  return { marks: new DoorMarks(scene, () => void n++), draws: () => n };
}

/** The world box of `o`'s drawn points. */
function boxOf(o: THREE.Object3D): THREE.Box3 {
  o.updateWorldMatrix(true, true);
  return new THREE.Box3().setFromObject(o);
}

/** The switch dot named `name`: its point, and whether it is drawn hollow. */
function dot(group: THREE.Group, name: string): { at: number[]; hollow: boolean } {
  const p = group.getObjectByName(name) as THREE.Points;
  const pos = p.geometry.getAttribute('position');
  return { at: [pos.getX(0), pos.getY(0), pos.getZ(0)], hollow: (p.material as THREE.Material).userData.hollow === true };
}

/** Every object in the overlays drawn as a dashed line in the collision box's color. */
function collisionBoxes(scene: ShipScene): THREE.Object3D[] {
  const out: THREE.Object3D[] = [];
  scene.overlays.traverse((o) => {
    const m = (o as THREE.LineSegments).material;
    if (o.visible && m instanceof THREE.LineDashedMaterial && m.color.getHex() === VIEW_COLOURS.doorBlock) out.push(o);
  });
  return out;
}

describe('DoorMarks', () => {
  it('a builder door: the collision box from doorInfo, one void, one path, two solid switches', () => {
    const { d, id } = builderDoor();
    const info = api.doorInfo(d, id)!;
    expect(info.openVoids).toHaveLength(1);
    expect(info.paths).toHaveLength(1);
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const { marks, draws } = marksOn(scene);
    marks.show(d, id);
    expect(marks.group.name).toBe('door marks');
    expect(marks.group.parent).toBe(scene.overlays);
    expect(marks.group.children.map((c) => c.name).sort()).toEqual(['blocking', `path ${info.paths[0]}`, 'reach 1', 'reach 2', 'switch 1', 'switch 2', `void ${info.openVoids[0]}`].sort());
    expect(draws()).toBeGreaterThan(0);
    // The box's corners are doorInfo's blocking box, dashed in the door's orange.
    const box = marks.group.getObjectByName('blocking') as THREE.LineSegments;
    expect((box.material as THREE.LineDashedMaterial).color.getHex()).toBe(VIEW_COLOURS.doorBlock);
    const b = boxOf(box);
    b.min.toArray().forEach((x, k) => expect(x).toBeCloseTo(info.blocking!.min[k]!, 4));
    b.max.toArray().forEach((x, k) => expect(x).toBeCloseTo(info.blocking!.max[k]!, 4));
    // The void's wire edges cover the void's own faces; the path runs between its ends with a dot at each.
    const voidId = info.openVoids[0]!;
    const vb = boxOf(marks.group.getObjectByName(`void ${voidId}`)!);
    const vp = api.facesOf(d, voidId).flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos)));
    expect(vb.min.x).toBeCloseTo(Math.min(...vp.map((q) => q[0])), 4);
    expect(vb.max.z).toBeCloseTo(Math.max(...vp.map((q) => q[2])), 4);
    const pathMark = marks.group.getObjectByName(`path ${info.paths[0]}`)!;
    const ends = api.pathEnds(d, info.paths[0]!)!;
    const pb = boxOf(pathMark);
    for (let k = 0; k < 3; k++) {
      expect(pb.min.getComponent(k)).toBeCloseTo(Math.min(ends[0][k]!, ends[1][k]!), 4);
      expect(pb.max.getComponent(k)).toBeCloseTo(Math.max(ends[0][k]!, ends[1][k]!), 4);
    }
    const helpers: THREE.Material[] = [];
    for (const name of [`void ${voidId}`, `path ${info.paths[0]}`]) marks.group.getObjectByName(name)!.traverse((o) => { const m = (o as THREE.Mesh).material; if (m) helpers.push(m as THREE.Material); });
    expect(helpers.length).toBeGreaterThanOrEqual(3);
    for (const m of helpers) expect((m as THREE.LineBasicMaterial).color.getHex()).toBe(VIEW_COLOURS.doorHelper);
    expect(marks.group.getObjectByName(`path ${info.paths[0]}`)!.children.some((c) => c instanceof THREE.Points)).toBe(true);
    // Both switches set: solid, where they are stored.
    for (const k of [1, 2] as const) {
      const s = dot(marks.group, `switch ${k}`);
      expect(s.hollow).toBe(false);
      s.at.forEach((x, j) => expect(x).toBeCloseTo(info.switches[k - 1]![j]!, 4));
    }
    expect(((marks.group.getObjectByName('switch 1') as THREE.Points).material as THREE.PointsMaterial).size).toBe(6);
  });

  it("both switches unset are hollow at the Closed mesh's center; one unset is hollow at the origin", () => {
    const scene = new ShipScene(new FakeTextures());
    const { marks } = marksOn(scene);
    const none = plainDoor();
    scene.load(none.d);
    marks.show(none.d, none.id);
    for (const k of [1, 2]) {
      const s = dot(marks.group, `switch ${k}`);
      expect(s.hollow).toBe(true);
      s.at.forEach((x, j) => expect(x).toBeCloseTo([0.25, 1.5, 3][j]!, 4));
    }
    const one = plainDoor({ switch1: [0.75, 1.5, 3.77] });
    scene.load(one.d);
    marks.show(one.d, one.id);
    expect(dot(marks.group, 'switch 1')).toEqual({ at: [0.75, 1.5, 3.77].map((x) => Math.fround(x)), hollow: false });
    expect(dot(marks.group, 'switch 2')).toEqual({ at: [0, 0, 0], hollow: true });
  });

  it("show(null) empties the group; a part that isn't a door draws nothing", () => {
    const { d, id, room } = builderDoor();
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const { marks } = marksOn(scene);
    marks.show(d, id);
    expect(marks.group.children.length).toBeGreaterThan(0);
    marks.show(null, null);
    expect(marks.group.children).toHaveLength(0);
    // Nothing drawn: the group leaves the overlays, so an empty overlay group means nothing is drawn over the ship.
    expect(marks.group.parent).toBeNull();
    marks.show(d, room);
    expect(marks.group.children).toHaveLength(0);
    expect(marks.group.parent).toBeNull();
    // Showing another door replaces the marks, never adds to them.
    marks.show(d, id);
    marks.show(d, id);
    expect(marks.group.children.filter((c) => c.name === 'blocking')).toHaveLength(1);
  });

  it("the marks take the scene's clip planes", () => {
    const { d, id } = builderDoor();
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const cut = new THREE.Plane(new THREE.Vector3(0, 0, -1), 5);
    scene.setClipPlanes([cut]);
    const { marks } = marksOn(scene);
    marks.show(d, id);
    const materials = (): THREE.Material[] => {
      const out = new Set<THREE.Material>();
      marks.group.traverse((o) => { const m = (o as THREE.Mesh).material; if (m) out.add(m as THREE.Material); });
      return [...out];
    };
    expect(materials().length).toBeGreaterThan(0);
    for (const m of materials()) expect(m.clippingPlanes).toEqual(scene.clipPlanes());
    // A cut made while the marks are shown reaches them too, and one taken away leaves them whole.
    const box = [new THREE.Plane(new THREE.Vector3(1, 0, 0), 0), new THREE.Plane(new THREE.Vector3(0, 1, 0), 0)];
    scene.setClipPlanes(box);
    for (const m of materials()) expect(m.clippingPlanes).toEqual(box);
    scene.setClipPlanes([]);
    for (const m of materials()) expect(m.clippingPlanes ?? []).toEqual([]);
  });

  it('one collision box shows with and without a state preview', () => {
    const { d, id } = builderDoor();
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const { marks } = marksOn(scene);
    marks.show(d, id);
    expect(collisionBoxes(scene)).toHaveLength(1);
    scene.setStatePreview(id, questions.drawPart({ design: d, companion: api.EMPTY_COMPANION }, id, api.DOOR_STATES.Open));
    expect(scene.overlays.getObjectByName(`state preview ${id}`)).toBeDefined();
    expect(collisionBoxes(scene)).toHaveLength(1);
    scene.setStatePreview(id, null);
    expect(collisionBoxes(scene)).toHaveLength(1);
  });

  it('the marks draw over the faces where the faces hide nothing: in Wireframe and X-Ray, and behind them in Solid', () => {
    const { d, id } = builderDoor();
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const { marks } = marksOn(scene);
    // The box, the voids and the paths: the switches and their reach draw over everything (the next case).
    const depth = (): boolean[] => {
      const out = new Set<boolean>();
      marks.group.traverse((o) => {
        const m = (o as THREE.Mesh).material as THREE.Material | undefined;
        if (m && !/^(switch|reach) /.test(o.name)) out.add(m.depthTest);
      });
      return [...out];
    };
    scene.setDisplay({ shading: 'wireframe', xray: false, faceOrientation: false });
    marks.show(d, id);
    expect(depth()).toEqual([false]);
    scene.setDisplay({ shading: 'solid', xray: false, faceOrientation: true });
    expect(depth()).toEqual([true]);
    scene.setDisplay({ shading: 'solid', xray: true, faceOrientation: false });
    expect(depth()).toEqual([false]);
  });

  it("the switches and their 3 m reach draw over the faces in every mode, so unset ones inside the leaf or the hull show", () => {
    const scene = new ShipScene(new FakeTextures());
    const { marks } = marksOn(scene);
    const none = plainDoor();
    scene.load(none.d);
    for (const display of [
      { shading: 'solid', xray: false, faceOrientation: false },
      { shading: 'solid', xray: false, faceOrientation: true },
      { shading: 'wireframe', xray: false, faceOrientation: false },
      { shading: 'solid', xray: true, faceOrientation: false },
    ] as const) {
      scene.setDisplay(display);
      marks.show(none.d, none.id);
      for (const name of ['switch 1', 'switch 2', 'reach 1', 'reach 2']) {
        const o = marks.group.getObjectByName(name)!;
        expect(((o as THREE.Points).material as THREE.Material).depthTest, `${name} in ${JSON.stringify(display)}`).toBe(false);
      }
    }
  });

  it("each switch's reach is a faint 3 m circle on the floor under it, in the switch's color", () => {
    const { d, id } = builderDoor();
    const info = api.doorInfo(d, id)!;
    const scene = new ShipScene(new FakeTextures());
    scene.load(d);
    const { marks } = marksOn(scene);
    marks.show(d, id);
    const floor = Math.min(...api.stateShownFaces(d, id, api.DOOR_STATES.Closed)!.faces.flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos[2]))));
    expect(api.CLEARANCES.switchReachFt).toBeCloseTo(3 * 3.28084, 3);
    for (const k of [1, 2] as const) {
      const ring = marks.group.getObjectByName(`reach ${k}`) as THREE.LineLoop;
      const m = ring.material as THREE.LineBasicMaterial;
      expect(m.color.getHex()).toBe(VIEW_COLOURS.doorBlock);
      expect(m.transparent).toBe(true);
      expect(m.opacity).toBeLessThan(1);
      const at = info.switchesDrawn[k - 1]!;
      const pos = ring.geometry.getAttribute('position');
      expect(pos.count).toBeGreaterThanOrEqual(32);
      for (let i = 0; i < pos.count; i++) {
        expect(pos.getZ(i)).toBeCloseTo(floor, 4);
        expect(Math.hypot(pos.getX(i) - at[0], pos.getY(i) - at[1])).toBeCloseTo(api.CLEARANCES.switchReachFt, 3);
      }
    }
  });

  it('only the walk paths tied to Open are drawn as the doorway', () => {
    const { d, id } = builderDoor();
    const path = api.doorInfo(d, id)!.paths[0]!;
    const shut = api.applyEdit(d, api.setPartSettings(path, { assoc_state: api.DOOR_STATES.Closed })).design;
    expect(api.doorInfo(shut, id)!.paths).toEqual([path]);
    const scene = new ShipScene(new FakeTextures());
    scene.load(shut);
    const { marks } = marksOn(scene);
    marks.show(shut, id);
    expect(marks.group.getObjectByName(`path ${path}`)).toBeUndefined();
    marks.show(d, id);
    expect(marks.group.getObjectByName(`path ${path}`)).toBeDefined();
  });

  it("a void or path the view doesn't draw gets no mark: hidden with the game's flag, or left out by the view", () => {
    const { d, id } = builderDoor();
    const info = api.doorInfo(d, id)!;
    const voidId = info.openVoids[0]!;
    const pathId = info.paths[0]!;
    const hidden = api.applyEdit(d, api.setPartFlags([voidId], { hidden: true })).design;
    const scene = new ShipScene(new FakeTextures());
    scene.load(hidden);
    const { marks } = marksOn(scene);
    marks.show(hidden, id);
    expect(marks.group.getObjectByName(`void ${voidId}`)).toBeUndefined();
    expect(marks.group.getObjectByName(`path ${pathId}`)).toBeDefined();
    // The page's own rule (hidden, and outside local view) when it gives one.
    const left = new DoorMarks(scene, () => undefined, () => new Set([pathId]));
    left.show(d, id);
    expect(left.group.getObjectByName(`path ${pathId}`)).toBeUndefined();
    expect(left.group.getObjectByName(`void ${voidId}`)).toBeDefined();
  });
});

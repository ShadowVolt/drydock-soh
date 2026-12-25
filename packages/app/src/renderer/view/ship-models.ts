// SPDX-License-Identifier: MIT
// The furniture the game puts in a ship and its designer never shows, in the look "As in game": a table with four chairs at a Game
// Table, a seat and a screen at an old-style console, with its displays (core-rs: render/game_models.rs says where and how lit).
//
// They have the faces' own material and light (ship-light.ts), each with the ambient light and the way up core gives it. They are
// drawn over the ship's scene and are no parts of it, so a click goes through them to what is behind.
import * as THREE from 'three';
import type { GameModels, PlacedModel } from '@drydock-soh/core/api';
import { VIEW_ALPHA, VIEW_COLOURS } from '../theme';
import type { DisplayState } from '../../shared/display-state';
import { SHINE_ATTRIBUTE } from './designer-light';
import { GLOW_ATTRIBUTE } from './game-light';
import { PAINT_ATTRIBUTE, PaintedMaterial } from './painted-material';
import { RoomLight, takeLight } from './room-light';
import { outward } from './ship-glow';
import { DISCARD_ALPHA, type ShipScene } from './ship-scene';

/** What a model shows, by its picture's file. */
export type ModelPicture = (file: string) => THREE.Texture | null;

/** One value at every corner of a mesh (room-light.ts says how). */
const same = (...v: number[]): THREE.InstancedBufferAttribute => new THREE.InstancedBufferAttribute(Float32Array.from(v), v.length);

export class ShipModels {
  readonly group = new THREE.Group();
  private readonly materials = new Map<string, { readonly file: string; readonly material: PaintedMaterial }>();
  private placed: readonly { readonly of: PlacedModel; readonly at: THREE.Matrix4; readonly mesh: THREE.Mesh; readonly material: PaintedMaterial }[] = [];

  constructor(private readonly scene: ShipScene, private readonly picture: ModelPicture, private readonly shows: (of: PlacedModel) => boolean = () => true) {
    this.group.name = 'game models';
    this.group.userData.onClip = (planes: readonly THREE.Plane[]): void => this.clip(planes);
    this.group.userData.onDisplay = (s: DisplayState): void => this.display(s);
  }

  /** Stands `models` in the ship in place of those before; null for none. */
  show(models: GameModels | null): void {
    this.clear();
    if (!models) return;
    // Made anew each time: a buffer goes with the first geometry let go, so none may be older than the others.
    const [paint, shine] = [same(0, 0, 0, 0), same(0, 0)];
    const shapes = models.meshes.map((m) => ({
      position: new THREE.BufferAttribute(outward(m.position, 3), 3),
      normal: new THREE.BufferAttribute(outward(m.normal, 3), 3),
      uv: new THREE.BufferAttribute(outward(m.uv, 2), 2),
    }));
    const lights = new Map<string, { readonly light: RoomLight; readonly floor: THREE.InstancedBufferAttribute }>();
    this.placed = models.placed.map((of) => {
      const key = `${of.ambient.join()}|${of.up.join()}`;
      let l = lights.get(key);
      if (!l) {
        const [r, g, b] = of.ambient;
        const [down, rest] = [models.floor, 1 - models.floor];
        l = { light: new RoomLight(), floor: same(r * down, g * down, b * down) };
        l.light.setOnShip({ ambient: [r * rest, g * rest, b * rest], suns: true, lamp: false, up: of.up });
        lights.set(key, l);
      }
      const g = new THREE.BufferGeometry();
      for (const [name, a] of Object.entries(shapes[of.mesh]!)) g.setAttribute(name, a);
      g.setAttribute(PAINT_ATTRIBUTE, paint);
      g.setAttribute(SHINE_ATTRIBUTE, shine);
      g.setAttribute(GLOW_ATTRIBUTE, l.floor);
      takeLight(g, l.light);
      const material = this.material(of.picture, of.unlit);
      const mesh = new THREE.Mesh(g, material);
      mesh.name = `${of.kind} of part ${of.part}`;
      mesh.matrixAutoUpdate = false;
      mesh.raycast = () => undefined;
      this.group.add(mesh);
      return { of, at: new THREE.Matrix4().fromArray(of.at), mesh, material };
    });
    this.follow();
  }

  /** Each stands where its part does now, is seen when that is and `shows` has it, and is cut as it would be. */
  follow(): void {
    for (const p of this.placed) {
      const moved = this.scene.movedTo(p.of.part);
      if (moved) p.mesh.matrix.multiplyMatrices(moved, p.at);
      else p.mesh.matrix.copy(p.at);
      p.mesh.matrixWorldNeedsUpdate = true;
      p.mesh.visible = !this.scene.setAside(p.of.part) && this.shows(p.of);
    }
  }

  /** A picture has arrived, or a display shows something else. */
  picturesChanged(): void {
    for (const { file, material } of this.materials.values()) this.wear(material, file);
  }

  dispose(): void {
    this.clear();
    for (const { material } of this.materials.values()) material.dispose();
    this.materials.clear();
  }

  private clear(): void {
    this.group.clear();
    for (const p of this.placed) p.mesh.geometry.dispose();
    this.placed = [];
  }

  private material(file: string, unlit: boolean): PaintedMaterial {
    const key = `${file}|${unlit}`;
    const had = this.materials.get(key);
    if (had) return had.material;
    // A display lies in its console's own face, so it is let win there.
    const m = new PaintedMaterial({ color: VIEW_COLOURS.part, clippingPlanes: [...this.scene.clipPlanes()], alphaTest: DISCARD_ALPHA, ...(unlit ? { polygonOffset: true, polygonOffsetFactor: -1, polygonOffsetUnits: -1 } : {}) });
    m.onShip = true;
    m.selfIllumination = unlit ? 1 : 0;
    this.materials.set(key, { file, material: m });
    this.wear(m, file);
    this.seeThrough(m, this.scene.display.xray);
    return m;
  }

  private wear(m: PaintedMaterial, file: string): boolean {
    const t = this.picture(file);
    if (t === m.map) return false;
    m.map = t;
    m.color.set(t ? VIEW_COLOURS.textureTint : VIEW_COLOURS.part);
    m.needsUpdate = true;
    return true;
  }

  private clip(planes: readonly THREE.Plane[]): void {
    for (const { material } of this.materials.values()) {
      material.clippingPlanes = [...planes];
      material.needsUpdate = true;
    }
  }

  private display(s: DisplayState): void {
    for (const { material } of this.materials.values()) this.seeThrough(material, s.xray);
  }

  private seeThrough(m: PaintedMaterial, on: boolean): void {
    if (m.transparent === on) return;
    m.transparent = on;
    m.opacity = on ? VIEW_ALPHA.xray : 1;
    m.alphaTest = DISCARD_ALPHA * m.opacity;
    m.depthWrite = !on;
    m.needsUpdate = true;
  }
}

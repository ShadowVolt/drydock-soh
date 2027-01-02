// SPDX-License-Identifier: MIT
// Preview dynamic lights (16/ship), particles (2,048/ship), room light scaling (1 s auto-reset),
// static part hiding (restored immediately on mod stop), and lit animated 3D meshes (API 1.1).
import * as THREE from 'three';
import type { ModPartMesh } from '@drydock-soh/core-rs';
import type { ModEffects, ModLight, ModMeshCmd, ModParticle, Scene } from '../../shared/mods/protocol';
import { MOST_MOD_LIGHTS, setModLights, setRoomLightScale, type ModLightInput } from '../view/room-light';

const ROOM_SCALE_RESET_MS = 1_000;
const MAX_PARTICLES = 2_048;
const PART_MESH_HANDLE_BASE = 0x4000_0000;

const PARTICLE_VERTEX = /* glsl */ `
attribute float aSize;
attribute vec4 aColor;
varying vec4 vColor;
void main() {
  vColor = aColor;
  vec4 mv = modelViewMatrix * vec4(position, 1.0);
  gl_Position = projectionMatrix * mv;
  float dist = max(-mv.z, 1.0);
  gl_PointSize = clamp(aSize * (300.0 / dist), 1.0, 128.0);
}
`;

const PARTICLE_FRAGMENT = /* glsl */ `
varying vec4 vColor;
void main() {
  vec2 p = gl_PointCoord - vec2(0.5);
  float d2 = dot(p, p);
  if (d2 > 0.25) discard;
  float soft = smoothstep(0.25, 0.0, d2);
  gl_FragColor = vec4(vColor.rgb, vColor.a * soft);
  #include <colorspace_fragment>
}
`;

interface RoomScaleEntry {
  readonly rgb: readonly [number, number, number];
  expiresMs: number;
}

interface CustomMeshEntry {
  readonly mesh: THREE.Object3D;
  readonly geometries: THREE.BufferGeometry[];
  readonly materials: THREE.Material[];
  readonly texture: THREE.DataTexture | null;
  readonly ownsGeometries: boolean;
}

interface ModEffectsState {
  readonly lights: Map<number, ModLight>;
  readonly roomScales: Map<string, RoomScaleEntry>;
  readonly hiddenParts: Set<number>;
  readonly meshes: Map<number, CustomMeshEntry>;
  readonly drawVisible: Set<number>;
  readonly partTransforms: Map<number, THREE.Matrix4>;
  shipSceneGroup: THREE.Group | null;
  shipSceneDisposables: { dispose(): void }[];
}

interface ParticleSlot {
  active: boolean;
  ax: number;
  ay: number;
  az: number;
  vx: number;
  vy: number;
  vz: number;
  sizeStart: number;
  sizeEnd: number;
  r0: number;
  g0: number;
  b0: number;
  a0: number;
  r1: number;
  g1: number;
  b1: number;
  a1: number;
  age: number;
  lifetime: number;
  drag: number;
  gravity: number;
}

const clamp = (v: number, lo: number, hi: number): number => (Number.isFinite(v) ? Math.max(lo, Math.min(hi, v)) : lo);

function unpackRgba(rgba: number): readonly [number, number, number, number] {
  const c = rgba >>> 0;
  return [((c >>> 24) & 0xff) / 255, ((c >>> 16) & 0xff) / 255, ((c >>> 8) & 0xff) / 255, (c & 0xff) / 255];
}

export interface ModEffectsOptions {
  readonly ship?: THREE.Object3D;
  readonly setPartVisible?: (partId: number, visible: boolean) => void;
  readonly partMesh?: (partId: number) => ModPartMesh | null;
  readonly partObject?: (partId: number) => THREE.Object3D | null;
}

export class ModEffectsManager {
  static readonly MOST_MOD_LIGHTS = MOST_MOD_LIGHTS;
  static readonly MAX_PARTICLES = MAX_PARTICLES;
  static readonly ROOM_SCALE_RESET_MS = ROOM_SCALE_RESET_MS;

  readonly group = new THREE.Group();
  private readonly mods = new Map<string, ModEffectsState>();
  private readonly originalPartVisibility = new Map<number, boolean>();
  private readonly ship: THREE.Object3D | null;
  private readonly setPartVisibleCb: ((partId: number, visible: boolean) => void) | null;
  private readonly partMeshCb: ((partId: number) => ModPartMesh | null) | null;
  private readonly partObjectCb: ((partId: number) => THREE.Object3D | null) | null;
  private readonly particlePositions = new Float32Array(MAX_PARTICLES * 3);
  private readonly particleSizes = new Float32Array(MAX_PARTICLES);
  private readonly particleColors = new Float32Array(MAX_PARTICLES * 4);
  private readonly particleGeo = new THREE.BufferGeometry();
  private readonly particleMat: THREE.ShaderMaterial;
  private readonly particlePoints: THREE.Points;
  private readonly pool: ParticleSlot[];
  private activeParticlesCount = 0;
  private hasActiveParticles = false;
  private lastSyncedLightCount = 0;
  private eye: readonly [number, number, number] | null = null;
  private aboard = true;
  private currentRoom = '';
  private disposed = false;

  constructor(opts: ModEffectsOptions = {}) {
    this.ship = opts.ship ?? null;
    this.setPartVisibleCb = opts.setPartVisible ?? null;
    this.partMeshCb = opts.partMesh ?? null;
    this.partObjectCb = opts.partObject ?? null;
    this.group.name = 'mod effects';

    this.pool = Array.from({ length: MAX_PARTICLES }, () => ({
      active: false,
      ax: 0,
      ay: 0,
      az: 0,
      vx: 0,
      vy: 0,
      vz: 0,
      sizeStart: 1,
      sizeEnd: 0,
      r0: 1,
      g0: 1,
      b0: 1,
      a0: 1,
      r1: 1,
      g1: 1,
      b1: 0,
      a1: 0,
      age: 0,
      lifetime: 1,
      drag: 0,
      gravity: 0,
    }));

    this.particleGeo.setAttribute('position', new THREE.BufferAttribute(this.particlePositions, 3));
    this.particleGeo.setAttribute('aSize', new THREE.BufferAttribute(this.particleSizes, 1));
    this.particleGeo.setAttribute('aColor', new THREE.BufferAttribute(this.particleColors, 4));
    this.particleGeo.setDrawRange(0, 0);

    this.particleMat = new THREE.ShaderMaterial({
      vertexShader: PARTICLE_VERTEX,
      fragmentShader: PARTICLE_FRAGMENT,
      transparent: true,
      depthTest: true,
      depthWrite: false,
    });

    this.particlePoints = new THREE.Points(this.particleGeo, this.particleMat);
    this.particlePoints.name = 'mod particles';
    this.particlePoints.frustumCulled = false;
    this.particlePoints.raycast = () => undefined;
    this.group.add(this.particlePoints);
  }

  private ensureGroupAttached(): void {
    if (this.ship && this.group.parent !== this.ship) this.ship.add(this.group);
  }

  private hasVisibleContent(): boolean {
    if (this.activeParticlesCount > 0) return true;
    for (const s of this.mods.values()) {
      if (s.meshes.size > 0 || s.shipSceneGroup !== null) return true;
    }
    return false;
  }

  private detachGroupIfEmpty(): void {
    if (this.group.parent && !this.hasVisibleContent()) this.group.removeFromParent();
  }

  /** Number of currently active billboard particles (capped at 2,048). */
  get activeParticles(): number {
    return this.activeParticlesCount;
  }

  /** Number of currently active dynamic lights sent to PaintedMaterial uniforms (capped at 16). */
  get activeLights(): number {
    let total = 0;
    for (const s of this.mods.values()) total += s.lights.size;
    return Math.min(total, MOST_MOD_LIGHTS);
  }

  private hasAnyLights(): boolean {
    for (const s of this.mods.values()) {
      if (s.lights.size > 0) return true;
    }
    return false;
  }

  setViewerContext(eye: readonly [number, number, number] | null, aboard: boolean): void {
    this.eye = eye;
    this.aboard = aboard;
    if (!this.hasAnyLights() && this.lastSyncedLightCount === 0) return;
    this.syncLights();
  }

  setCurrentRoom(roomName: string, nowMs?: number): void {
    if (roomName === this.currentRoom) return;
    this.currentRoom = roomName;
    if (nowMs !== undefined) this.syncRoomLightScale(nowMs);
  }

  apply(modId: string, effects: ModEffects, nowMs: number): void {
    if (this.disposed) return;
    const state = this.stateOf(modId);

    if (effects.clearLights) {
      for (const slot of effects.clearLights) state.lights.delete(slot);
      this.syncLights();
    }

    if (effects.lights) {
      for (const light of effects.lights) {
        if (light.slot < 0 || light.slot >= MOST_MOD_LIGHTS) continue;
        state.lights.set(light.slot, light);
      }
      this.syncLights();
    }

    if (effects.roomLightScales) {
      for (const s of effects.roomLightScales) {
        const clamped: readonly [number, number, number] = [clamp(s.rgb[0], 0, 2), clamp(s.rgb[1], 0, 2), clamp(s.rgb[2], 0, 2)];
        state.roomScales.set(s.roomName, { rgb: clamped, expiresMs: nowMs + ROOM_SCALE_RESET_MS });
      }
      this.syncRoomLightScale(nowMs);
    }

    if (effects.particles) {
      this.emitParticles(effects.particles);
    }

    if (effects.meshes) {
      this.applyMeshCmds(modId, state, effects.meshes);
    }

    if (effects.shipScene !== undefined) {
      this.applyShipScene(modId, state, effects.shipScene);
    }
  }

  /** Combined per-channel room ambient multiplier clamped [0, 2]; auto-resets expired entries (>1 s stale) to (1, 1, 1). */
  roomLightScale(nowMs: number, roomName = ''): readonly [number, number, number] {
    let r = 1;
    let g = 1;
    let b = 1;
    for (const state of this.mods.values()) {
      for (const [key, entry] of [...state.roomScales]) {
        if (nowMs >= entry.expiresMs) {
          state.roomScales.delete(key);
          continue;
        }
        if (key === '' || key === roomName) {
          r *= entry.rgb[0];
          g *= entry.rgb[1];
          b *= entry.rgb[2];
        }
      }
    }
    return [clamp(r, 0, 2), clamp(g, 0, 2), clamp(b, 0, 2)];
  }

  isPartHidden(partId: number): boolean {
    for (const state of this.mods.values()) {
      if (state.hiddenParts.has(partId)) return true;
    }
    return false;
  }

  /** Active live 4x4 transform matrix if any mod is currently drawing `partId`, or null otherwise. */
  getPartTransform(partId: number): THREE.Matrix4 | null {
    for (const state of this.mods.values()) {
      const mat = state.partTransforms.get(partId);
      if (mat) return mat;
    }
    return null;
  }

  /** Looks up a created `OsmMesh` entry's primary geometry/material for dominant-hand prop attachments. */
  getMeshAsset(modId: string, meshHandle: number): { readonly geometry: THREE.BufferGeometry; readonly material: THREE.Material } | null {
    const entry = this.mods.get(modId)?.meshes.get(meshHandle);
    if (!entry) return null;
    const geo = entry.geometries[0];
    const mat = entry.materials[0];
    return geo && mat ? { geometry: geo, material: mat } : null;
  }

  tick(dtSec: number, nowMs: number): void {
    if (this.disposed) return;
    this.syncRoomLightScale(nowMs);

    if (this.hasActiveParticles || this.activeParticlesCount > 0) {
      const dt = Number.isFinite(dtSec) ? Math.max(0, Math.min(0.25, dtSec)) : 0;
      let writeIdx = 0;
      for (let i = 0; i < MAX_PARTICLES; i++) {
        const slot = this.pool[i]!;
        if (!slot.active) continue;
        slot.age += dt;
        if (slot.age >= slot.lifetime) {
          slot.active = false;
          continue;
        }
        const dragFactor = Math.max(0, 1 - slot.drag * dt);
        slot.vx *= dragFactor;
        slot.vy *= dragFactor;
        slot.vz = slot.vz * dragFactor - slot.gravity * dt;
        slot.ax += slot.vx * dt;
        slot.ay += slot.vy * dt;
        slot.az += slot.vz * dt;

        const t = slot.age / slot.lifetime;
        const o3 = writeIdx * 3;
        this.particlePositions[o3] = slot.ax;
        this.particlePositions[o3 + 1] = slot.ay;
        this.particlePositions[o3 + 2] = slot.az;
        this.particleSizes[writeIdx] = slot.sizeStart + (slot.sizeEnd - slot.sizeStart) * t;
        const o4 = writeIdx * 4;
        this.particleColors[o4] = slot.r0 + (slot.r1 - slot.r0) * t;
        this.particleColors[o4 + 1] = slot.g0 + (slot.g1 - slot.g0) * t;
        this.particleColors[o4 + 2] = slot.b0 + (slot.b1 - slot.b0) * t;
        this.particleColors[o4 + 3] = slot.a0 + (slot.a1 - slot.a0) * t;
        writeIdx++;
      }

      this.activeParticlesCount = writeIdx;
      this.hasActiveParticles = writeIdx > 0;
      this.particleGeo.setDrawRange(0, writeIdx);
      this.particleGeo.attributes.position!.needsUpdate = true;
      this.particleGeo.attributes.aSize!.needsUpdate = true;
      this.particleGeo.attributes.aColor!.needsUpdate = true;
    }
    this.detachGroupIfEmpty();
  }

  stopMod(modId: string): void {
    const state = this.mods.get(modId);
    if (!state) return;
    this.mods.delete(modId);

    // Restore visibility for any parts hidden solely by this mod.
    for (const partId of state.hiddenParts) {
      if (!this.isPartHidden(partId)) {
        this.applyPartVisibility(partId, true);
      }
    }
    state.hiddenParts.clear();

    // Dispose all custom meshes created by this mod (without disposing shared ship geometry/textures).
    for (const meshId of [...state.meshes.keys()]) {
      this.disposeMeshEntry(state, meshId);
    }
    state.meshes.clear();
    state.partTransforms.clear();
    state.lights.clear();
    state.roomScales.clear();
    this.clearShipScene(state);

    this.syncLights();
    this.syncRoomLightScale(Number.POSITIVE_INFINITY);
    this.detachGroupIfEmpty();
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    for (const modId of [...this.mods.keys()]) {
      this.stopMod(modId);
    }
    this.particlePoints.removeFromParent();
    this.particleGeo.dispose();
    this.particleMat.dispose();
    this.group.removeFromParent();
    this.originalPartVisibility.clear();
    setModLights([]);
    setRoomLightScale(1, 1, 1);
  }

  private stateOf(modId: string): ModEffectsState {
    let s = this.mods.get(modId);
    if (!s) {
      s = {
        lights: new Map(),
        roomScales: new Map(),
        hiddenParts: new Set(),
        meshes: new Map(),
        drawVisible: new Set(),
        partTransforms: new Map(),
        shipSceneGroup: null,
        shipSceneDisposables: [],
      };
      this.mods.set(modId, s);
    }
    return s;
  }

  private syncLights(): void {
    const collected: { input: ModLightInput; dist2: number; slot: number }[] = [];
    for (const state of this.mods.values()) {
      for (const l of state.lights.values()) {
        if (l.aboardOnly && !this.aboard) continue;
        const dx = this.eye ? l.at[0] - this.eye[0] : 0;
        const dy = this.eye ? l.at[1] - this.eye[1] : 0;
        const dz = this.eye ? l.at[2] - this.eye[2] : 0;
        collected.push({
          slot: l.slot,
          dist2: dx * dx + dy * dy + dz * dz,
          input: {
            at: new THREE.Vector3(l.at[0], l.at[1], l.at[2]),
            dir: new THREE.Vector3(l.dir[0], l.dir[1], l.dir[2]),
            rgb: l.rgb,
            rangeFt: l.rangeFt,
            cosInner: l.cosInner,
            cosOuter: l.cosOuter,
            aboardOnly: l.aboardOnly,
          },
        });
      }
    }
    collected.sort((a, b) => a.dist2 - b.dist2 || a.slot - b.slot);
    const active = collected.slice(0, MOST_MOD_LIGHTS).map((c) => c.input);
    this.lastSyncedLightCount = active.length;
    setModLights(active);
  }

  private syncRoomLightScale(nowMs: number): void {
    const [r, g, b] = this.roomLightScale(nowMs, this.currentRoom);
    setRoomLightScale(r, g, b);
  }

  private emitParticles(list: readonly ModParticle[]): void {
    let idx = 0;
    for (const p of list) {
      if (this.activeParticlesCount >= MAX_PARTICLES) break;
      if (p.lifetime <= 0 || !Number.isFinite(p.lifetime)) continue;
      while (idx < MAX_PARTICLES && this.pool[idx]!.active) idx++;
      if (idx >= MAX_PARTICLES) break;
      const slot = this.pool[idx]!;
      const [r0, g0, b0, a0] = unpackRgba(p.rgbaStart);
      const [r1, g1, b1, a1] = unpackRgba(p.rgbaEnd);
      slot.active = true;
      slot.ax = p.at[0];
      slot.ay = p.at[1];
      slot.az = p.at[2];
      slot.vx = p.vel[0];
      slot.vy = p.vel[1];
      slot.vz = p.vel[2];
      slot.sizeStart = Math.max(0, p.sizeStart);
      slot.sizeEnd = Math.max(0, p.sizeEnd);
      slot.r0 = r0;
      slot.g0 = g0;
      slot.b0 = b0;
      slot.a0 = a0;
      slot.r1 = r1;
      slot.g1 = g1;
      slot.b1 = b1;
      slot.a1 = a1;
      slot.age = 0;
      slot.lifetime = p.lifetime;
      slot.drag = Math.max(0, p.drag);
      slot.gravity = p.gravity;

      // Mirror immediately into GPU arrays so activeParticles reflects newly emitted count right away.
      const o3 = this.activeParticlesCount * 3;
      this.particlePositions[o3] = slot.ax;
      this.particlePositions[o3 + 1] = slot.ay;
      this.particlePositions[o3 + 2] = slot.az;
      this.particleSizes[this.activeParticlesCount] = slot.sizeStart;
      const o4 = this.activeParticlesCount * 4;
      this.particleColors[o4] = slot.r0;
      this.particleColors[o4 + 1] = slot.g0;
      this.particleColors[o4 + 2] = slot.b0;
      this.particleColors[o4 + 3] = slot.a0;
      this.activeParticlesCount++;
      idx++;
    }
    this.particleGeo.setDrawRange(0, this.activeParticlesCount);
    this.particleGeo.attributes.position!.needsUpdate = true;
    this.particleGeo.attributes.aSize!.needsUpdate = true;
    this.particleGeo.attributes.aColor!.needsUpdate = true;
    if (this.activeParticlesCount > 0) {
      this.hasActiveParticles = true;
      this.ensureGroupAttached();
    }
  }

  private applyMeshCmds(modId: string, state: ModEffectsState, cmds: readonly ModMeshCmd[]): void {
    const sawDraw = cmds.some((c) => c.op === 'draw');
    const drawnParts = sawDraw ? new Set<number>() : null;
    if (sawDraw) state.drawVisible.clear();

    for (const cmd of cmds) {
      switch (cmd.op) {
        case 'hide': {
          if (cmd.hidden) {
            const wasHidden = this.isPartHidden(cmd.partId);
            state.hiddenParts.add(cmd.partId);
            if (!wasHidden) this.applyPartVisibility(cmd.partId, false);
          } else {
            state.hiddenParts.delete(cmd.partId);
            if (!this.isPartHidden(cmd.partId)) this.applyPartVisibility(cmd.partId, true);
          }
          break;
        }
        case 'create': {
          this.disposeMeshEntry(state, cmd.mesh);
          const geo = new THREE.BufferGeometry();
          geo.setAttribute('position', new THREE.BufferAttribute(cmd.positions.slice(), 3));
          if (cmd.normals) geo.setAttribute('normal', new THREE.BufferAttribute(cmd.normals.slice(), 3));
          else geo.computeVertexNormals();
          if (cmd.uvs) geo.setAttribute('uv', new THREE.BufferAttribute(cmd.uvs.slice(), 2));
          geo.setIndex(new THREE.BufferAttribute(cmd.indices.slice(), 1));

          let texture: THREE.DataTexture | null = null;
          if (cmd.textureRgba && cmd.textureW > 0 && cmd.textureH > 0) {
            texture = new THREE.DataTexture(cmd.textureRgba.slice(), cmd.textureW, cmd.textureH, THREE.RGBAFormat);
            // The top row comes first, and v = 0 is the picture's bottom, as the game has it.
            texture.flipY = true;
            texture.colorSpace = THREE.SRGBColorSpace;
            texture.needsUpdate = true;
          }

          const mat = new THREE.MeshLambertMaterial({
            map: texture ?? undefined,
            emissive: new THREE.Color(cmd.emissive, cmd.emissive, cmd.emissive),
            side: cmd.doubleSided ? THREE.DoubleSide : THREE.FrontSide,
            depthTest: true,
            depthWrite: true,
          });

          const mesh = new THREE.Mesh(geo, mat);
          mesh.name = `mod mesh ${modId} ${cmd.mesh}`;
          mesh.matrixAutoUpdate = false;
          mesh.visible = false;
          mesh.raycast = () => undefined;
          this.ensureGroupAttached();
          this.group.add(mesh);
          state.meshes.set(cmd.mesh, { mesh, geometries: [geo], materials: [mat], texture, ownsGeometries: true });
          break;
        }
        case 'free': {
          this.disposeMeshEntry(state, cmd.mesh);
          state.drawVisible.delete(cmd.mesh);
          if (cmd.mesh >= PART_MESH_HANDLE_BASE) state.partTransforms.delete(cmd.mesh & 0xffff);
          this.detachGroupIfEmpty();
          break;
        }
        case 'draw': {
          if (cmd.mesh >= PART_MESH_HANDLE_BASE) {
            const partId = cmd.mesh & 0xffff;
            const mat = state.partTransforms.get(partId) ?? new THREE.Matrix4();
            mat.fromArray(cmd.mat4);
            state.partTransforms.set(partId, mat);
            drawnParts?.add(partId);
          }
          let entry = state.meshes.get(cmd.mesh);
          if (!entry && cmd.mesh >= PART_MESH_HANDLE_BASE) {
            const partId = cmd.mesh & 0xffff;
            const liveObj = this.partObjectCb?.(partId) ?? null;
            if (liveObj) {
              const cloned = liveObj.clone(true);
              const materials: THREE.Material[] = [];
              cloned.traverse((node) => {
                node.visible = true;
                node.raycast = () => undefined;
                if (node instanceof THREE.Mesh) {
                  if (Array.isArray(node.material)) {
                    const nextMats = node.material.map((m) => m.clone());
                    node.material = nextMats;
                    materials.push(...nextMats);
                  } else if (node.material) {
                    const nextMat = node.material.clone();
                    node.material = nextMat;
                    materials.push(nextMat);
                  }
                }
              });
              cloned.name = `mod mesh ${modId} ${cmd.mesh}`;
              cloned.matrixAutoUpdate = false;
              cloned.visible = false;
              cloned.raycast = () => undefined;
              this.ensureGroupAttached();
              this.group.add(cloned);
              entry = { mesh: cloned, geometries: [], materials, texture: null, ownsGeometries: false };
              state.meshes.set(cmd.mesh, entry);
            } else if (this.partMeshCb) {
              const pm = this.partMeshCb(partId);
              if (pm) {
                const geo = new THREE.BufferGeometry();
                geo.setAttribute('position', new THREE.BufferAttribute(pm.positions.slice(), 3));
                geo.setAttribute('normal', new THREE.BufferAttribute(pm.normals.slice(), 3));
                geo.setAttribute('uv', new THREE.BufferAttribute(pm.uvs.slice(), 2));
                geo.setIndex(new THREE.BufferAttribute(pm.indices.slice(), 1));
                const [mr, mg, mb, ma] = pm.materialRef.rgba;
                const mat = new THREE.MeshLambertMaterial({
                  color: new THREE.Color(mr / 255, mg / 255, mb / 255),
                  opacity: pm.materialRef.opacity * (ma / 255),
                  transparent: pm.materialRef.opacity < 0.999 || ma < 255,
                  emissive: new THREE.Color(pm.materialRef.emissive, pm.materialRef.emissive, pm.materialRef.emissive),
                  depthTest: true,
                  depthWrite: true,
                });
                const mesh = new THREE.Mesh(geo, mat);
                mesh.name = `mod mesh ${modId} ${cmd.mesh}`;
                mesh.matrixAutoUpdate = false;
                mesh.visible = false;
                mesh.raycast = () => undefined;
                this.ensureGroupAttached();
                this.group.add(mesh);
                entry = { mesh, geometries: [geo], materials: [mat], texture: null, ownsGeometries: true };
                state.meshes.set(cmd.mesh, entry);
              }
            }
          }
          if (!entry) break;
          entry.mesh.matrix.fromArray(cmd.mat4);
          entry.mesh.matrixWorldNeedsUpdate = true;
          entry.mesh.visible = true;
          const [r, g, b, a] = unpackRgba(cmd.tintRgba);
          for (const mat of entry.materials) {
            if ('color' in mat && mat.color instanceof THREE.Color) mat.color.setRGB(r, g, b);
            if ('opacity' in mat && typeof mat.opacity === 'number') mat.opacity = a;
            if ('transparent' in mat && typeof mat.transparent === 'boolean') mat.transparent = a < 0.999;
            if ('emissive' in mat && mat.emissive instanceof THREE.Color) mat.emissive.setRGB(cmd.emissive, cmd.emissive, cmd.emissive);
          }
          state.drawVisible.add(cmd.mesh);
          break;
        }
      }
    }

    if (sawDraw) {
      for (const [id, entry] of state.meshes) {
        if (!state.drawVisible.has(id)) {
          entry.mesh.visible = false;
          if (id >= PART_MESH_HANDLE_BASE) state.partTransforms.delete(id & 0xffff);
        }
      }
      if (drawnParts) {
        for (const partId of [...state.partTransforms.keys()]) {
          if (!drawnParts.has(partId)) state.partTransforms.delete(partId);
        }
      }
    }
  }

  private clearShipScene(state: ModEffectsState): void {
    if (state.shipSceneGroup) {
      state.shipSceneGroup.removeFromParent();
      state.shipSceneGroup = null;
    }
    for (const d of state.shipSceneDisposables) d.dispose();
    state.shipSceneDisposables.length = 0;
  }

  private applyShipScene(modId: string, state: ModEffectsState, scene: Scene | null): void {
    this.clearShipScene(state);
    if (!scene || scene.pieces.length === 0) {
      this.detachGroupIfEmpty();
      return;
    }
    const grp = new THREE.Group();
    grp.name = `mod ship scene ${modId}`;
    for (const piece of scene.pieces) {
      if (piece.kind === 'lines' && piece.xyz.length >= 6) {
        const geo = new THREE.BufferGeometry();
        geo.setAttribute('position', new THREE.BufferAttribute(piece.xyz.slice(), 3));
        const [r, g, b, a] = unpackRgba(piece.rgba);
        const mat = new THREE.LineBasicMaterial({ color: new THREE.Color(r, g, b), opacity: a, transparent: true, depthTest: true, depthWrite: false });
        grp.add(new THREE.LineSegments(geo, mat));
        state.shipSceneDisposables.push(geo, mat);
      } else if (piece.kind === 'points' && piece.xyz.length >= 3) {
        const geo = new THREE.BufferGeometry();
        geo.setAttribute('position', new THREE.BufferAttribute(piece.xyz.slice(), 3));
        const [r, g, b, a] = unpackRgba(piece.rgba);
        const mat = new THREE.PointsMaterial({ color: new THREE.Color(r, g, b), size: Math.max(1, piece.sizePx), sizeAttenuation: false, opacity: a, transparent: true, depthTest: true, depthWrite: false });
        grp.add(new THREE.Points(geo, mat));
        state.shipSceneDisposables.push(geo, mat);
      } else if (piece.kind === 'mesh' && piece.xyz.length >= 9 && piece.triangles.length >= 3) {
        const geo = new THREE.BufferGeometry();
        geo.setAttribute('position', new THREE.BufferAttribute(piece.xyz.slice(), 3));
        geo.setIndex(new THREE.BufferAttribute(piece.triangles.slice(), 1));
        const [r, g, b, a] = unpackRgba(piece.rgba);
        const mat = new THREE.MeshBasicMaterial({ color: new THREE.Color(r, g, b), opacity: a, transparent: true, depthTest: true, depthWrite: false, side: THREE.DoubleSide });
        grp.add(new THREE.Mesh(geo, mat));
        state.shipSceneDisposables.push(geo, mat);
      }
    }
    this.ensureGroupAttached();
    this.group.add(grp);
    state.shipSceneGroup = grp;
  }

  private disposeMeshEntry(state: ModEffectsState, meshId: number): void {
    const prev = state.meshes.get(meshId);
    if (!prev) return;
    prev.mesh.removeFromParent();
    for (const mat of prev.materials) mat.dispose();
    if (prev.ownsGeometries) {
      for (const geo of prev.geometries) geo.dispose();
      prev.texture?.dispose();
    }
    state.meshes.delete(meshId);
  }

  private applyPartVisibility(partId: number, visible: boolean): void {
    if (this.setPartVisibleCb) {
      this.setPartVisibleCb(partId, visible);
      return;
    }
    if (!this.ship) return;
    this.ship.traverse((obj) => {
      if (obj.userData.partId !== partId) return;
      if (!visible) {
        if (!this.originalPartVisibility.has(partId)) {
          this.originalPartVisibility.set(partId, obj.visible);
        }
        obj.visible = false;
      } else {
        const was = this.originalPartVisibility.get(partId);
        obj.visible = was ?? true;
        this.originalPartVisibility.delete(partId);
      }
    });
  }
}

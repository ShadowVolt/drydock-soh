// SPDX-License-Identifier: MIT
// ModPlaceTool: places enabled mod objects (displays, holograms, lights, 3D rigs, and custom objects)
// in Interior / shared 3D viewport using RoomAim & Snapper conventions.
// - wall: snaps flush (+0.01 ft normal offset), frame + label + UP arrow ghost, Width/Height inputs, R rotates 90 deg
// - floor: snaps level (+Z), hologram wireframe ghost, Size input, -up rising-plate toggle
// - surface: snaps to any surface normal, light cone/sphere, OSMM v1 rig mesh ghost (when pack present), or generic sphere/cone/pin/box gizmo, R rotates 15 deg
// - point: places on floor height plane / 3D cursor
// Commits addPartOfType('Mesh', ...) with mod-geometry fallback faces, tag-codec initial tag, and room assignment as a single undo step;
// selects the placed part and stays active for multi-placement until Esc closes it.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { isFound, roomRefOf } from '../../shared/interior-protocol';
import { actionFor, withKeys } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import type { ModPlacement } from '../../shared/mods/protocol';
import { ModFeatureRegistry, type RegisteredModObject, type RegisteredModelRig } from '../mods/feature-registry';
import { buildModFallbackFaces } from '../mods/mod-geometry';
import { parseOsmmAny } from '../mods/osmm-mesh';
import { parseGroupTags, upsertBehaviorTag, type ModParamValue } from '../mods/tag-codec';
import { VIEW_COLOURS } from '../theme';
import { el } from '../systems/dom';
import { rowOf } from '../view/part-rows';
import { bareMessage, reportRefusal } from '../workspaces';
import type { InteriorDeps, Px } from './deps';
import { cross, dot, minus, plus, size as vecSize } from './draw';
import { RoomAim } from './room-aim';
import { commitRooms } from './room-edits';
import { Snapper } from './snaps';
import type { InteriorChange } from './state';
import { ToolForm } from './tool-form';
import type { InteriorTool } from './tools';
import type { Landing } from './things/at-pointer';

/** Offset in feet along surface normal so wall panels / flat holograms sit flush without z-fighting. */
export const WALL_NORMAL_OFFSET_FT = 0.01;
/** Rotation steps for the Rotate key (R / Shift+R). */
export const WALL_TURN_STEP_DEG = 90;
export const FREE_TURN_STEP_DEG = 15;
/** Default distance along the camera ray when placing a `point` object over empty space with no cursor or floor plane. */
const POINT_FALLBACK_DIST_FT = 12;

export interface ModPlacementFrame {
  readonly origin: api.Vec3;
  readonly xAxis: api.Vec3;
  readonly yAxis: api.Vec3;
  readonly zAxis: api.Vec3;
  readonly normal: api.Vec3;
}

export interface ModPlacementSettings {
  readonly widthFt: number;
  readonly heightFt: number;
  readonly sizeFt: number;
  readonly turnDeg: number;
  readonly riseUp: boolean;
  readonly heightOffsetFt: number;
  readonly colorHex?: string;
}

interface PendingRequest {
  readonly token: number;
  readonly obj: RegisteredModObject;
  readonly registry: ModFeatureRegistry | undefined;
}

let nextRequestToken = 1;
let pendingRequest: PendingRequest | null = null;
const lastSettings = new Map<string, ModPlacementSettings>();
let activeInstance: { readonly qualifiedId: string; readonly host: unknown } | null = null;

/** Opens `ModPlaceTool` for `obj` inside the Interior `ToolBox` (without modifying `ToolId`). */
export function openModPlaceTool(d: InteriorDeps, obj: RegisteredModObject, registry?: ModFeatureRegistry): void {
  pendingRequest = { token: nextRequestToken++, obj, registry };
  // Passing `{}` ensures InteriorState.openTool replaces an already-open mod placement tool with the new object.
  d.state.openTool('thing', {});
}

export function getPendingModPlaceObject(): RegisteredModObject | null {
  return pendingRequest?.obj ?? null;
}

export function isModPlaceToolRequested(d: InteriorDeps): boolean {
  return d.state.toolWith.thing === undefined && pendingRequest !== null;
}

export function isModPlaceActiveFor(d: InteriorDeps, qualifiedId: string): boolean {
  return d.state.tool === 'thing' && d.state.toolWith.thing === undefined && activeInstance?.qualifiedId === qualifiedId && activeInstance.host === d.host();
}

function normalize(v: api.Vec3, fallback: api.Vec3): api.Vec3 {
  const len = vecSize(v);
  if (len < 1e-6) return fallback;
  return [v[0] / len, v[1] / len, v[2] / len];
}

function projectOntoPlane(v: api.Vec3, normal: api.Vec3): api.Vec3 {
  const d = dot(v, normal);
  return minus(v, plus([0, 0, 0], normal, d));
}

function rotateAroundAxis(v: api.Vec3, axis: api.Vec3, deg: number): api.Vec3 {
  const rad = (deg * Math.PI) / 180;
  const c = Math.cos(rad);
  const s = Math.sin(rad);
  const k = dot(axis, v);
  const cx = cross(axis, v);
  return [
    v[0] * c + cx[0] * s + axis[0] * k * (1 - c),
    v[1] * c + cx[1] * s + axis[1] * k * (1 - c),
    v[2] * c + cx[2] * s + axis[2] * k * (1 - c),
  ];
}

function defaultSettingsFor(obj: RegisteredModObject): ModPlacementSettings {
  const cached = lastSettings.get(obj.qualifiedId);
  if (cached) return cached;
  const s = obj.default_size_ft ?? (obj.placement === 'wall' ? [4, 2.5, 0.1] : obj.placement === 'floor' ? [4, 4, 0.25] : [1, 1, 1]);
  const colorParam = obj.params.find((p) => p.type === 'color');
  const upParam = obj.params.find((p) => p.id === 'up' && p.type === 'toggle');
  return {
    widthFt: s[0],
    heightFt: s[1],
    sizeFt: Math.max(s[0], s[1]),
    turnDeg: 0,
    riseUp: upParam && upParam.type === 'toggle' ? upParam.default : obj.fallback === 'hologram',
    heightOffsetFt: 0,
    ...(colorParam && colorParam.type === 'color' ? { colorHex: colorParam.default.replace(/^#/, '') } : {}),
  };
}

/**
 * Computes the right-handed placement basis `{ origin, xAxis, yAxis, zAxis, normal }` for a mod object.
 * - `wall`: flush to surface normal with `+0.01 ft` offset; `zAxis` = normal, `yAxis` = projected up rotated by `turnDeg`.
 * - `floor`: strictly level with `+Z`; rotated around `+Z` by `turnDeg`.
 * - `surface`: aligned to any surface normal; rotated around that normal by `turnDeg`.
 * - `point`: world axes rotated around `+Z` by `turnDeg` at `point` (+ `heightOffsetFt` along `+Z`).
 */
export function computeModPlacementFrame(
  placement: ModPlacement,
  hit: { readonly at: api.Vec3; readonly normal: api.Vec3; readonly up: api.Vec3 },
  turnDeg: number,
  opts: { readonly offsetFt?: number; readonly heightOffsetFt?: number } = {},
): ModPlacementFrame {
  if (placement === 'floor') {
    const zAxis: api.Vec3 = [0, 0, 1];
    const baseY: api.Vec3 = [0, 1, 0];
    const yAxis = normalize(rotateAroundAxis(baseY, zAxis, turnDeg), baseY);
    const xAxis = normalize(cross(yAxis, zAxis), [1, 0, 0]);
    const origin = plus(hit.at, zAxis, opts.offsetFt ?? 0);
    return { origin, xAxis, yAxis, zAxis, normal: zAxis };
  }

  if (placement === 'point') {
    const zAxis: api.Vec3 = [0, 0, 1];
    const baseY: api.Vec3 = [0, 1, 0];
    const yAxis = normalize(rotateAroundAxis(baseY, zAxis, turnDeg), baseY);
    const xAxis = normalize(cross(yAxis, zAxis), [1, 0, 0]);
    const origin: api.Vec3 = [hit.at[0], hit.at[1], hit.at[2] + (opts.heightOffsetFt ?? 0)];
    return { origin, xAxis, yAxis, zAxis, normal: zAxis };
  }

  // `wall` and `surface` align to the surface normal.
  const normal = normalize(hit.normal, [0, 0, 1]);
  const refUp = Math.abs(dot(normal, hit.up)) > 0.98
    ? (Math.abs(normal[1]) < 0.9 ? ([0, 1, 0] as api.Vec3) : ([1, 0, 0] as api.Vec3))
    : hit.up;
  const projUp = normalize(projectOntoPlane(refUp, normal), [0, 0, 1]);
  const yAxis = normalize(rotateAroundAxis(projUp, normal, turnDeg), projUp);
  const xAxis = normalize(cross(yAxis, normal), [1, 0, 0]);
  const offset = placement === 'wall' ? (opts.offsetFt ?? WALL_NORMAL_OFFSET_FT) : (opts.offsetFt ?? 0);
  const origin = plus(hit.at, normal, offset);
  return { origin, xAxis, yAxis, zAxis: normal, normal };
}

function applyFramePoint(f: ModPlacementFrame, p: readonly [number, number, number]): [number, number, number] {
  return [
    f.origin[0] + f.xAxis[0] * p[0] + f.yAxis[0] * p[1] + f.zAxis[0] * p[2],
    f.origin[1] + f.xAxis[1] * p[0] + f.yAxis[1] * p[1] + f.zAxis[1] * p[2],
    f.origin[2] + f.xAxis[2] * p[0] + f.yAxis[2] * p[1] + f.zAxis[2] * p[2],
  ];
}

function applyFrameNormal(f: ModPlacementFrame, n: readonly [number, number, number]): [number, number, number] {
  const out = normalize(
    [
      f.xAxis[0] * n[0] + f.yAxis[0] * n[1] + f.zAxis[0] * n[2],
      f.xAxis[1] * n[0] + f.yAxis[1] * n[1] + f.zAxis[1] * n[2],
      f.xAxis[2] * n[0] + f.yAxis[2] * n[1] + f.zAxis[2] * n[2],
    ],
    f.zAxis,
  );
  return [out[0], out[1], out[2]];
}

function transformFaces(faces: readonly api.Face[], frame: ModPlacementFrame): api.Face[] {
  return faces.map((face) => ({
    ...face,
    attr: face.attr.slice(),
    tris: face.tris.map((tri) =>
      tri.map((v) => ({
        ...v,
        pos: applyFramePoint(frame, v.pos),
        normal: applyFrameNormal(frame, v.normal),
        uv: [v.uv[0], v.uv[1]] as [number, number],
        extra: v.extra.slice(),
      })),
    ),
    edges: face.edges.map((e) => ({ ...e })),
  }));
}

function parseColorRgb(hex: string | undefined): [number, number, number] | undefined {
  if (!hex) return undefined;
  const clean = hex.replace(/^#/, '');
  if (!/^[0-9a-fA-F]{6}$/.test(clean)) return undefined;
  return [
    Number.parseInt(clean.slice(0, 2), 16),
    Number.parseInt(clean.slice(2, 4), 16),
    Number.parseInt(clean.slice(4, 6), 16),
  ];
}

function parseColorNum(hex: string | undefined, fallback: number): number {
  if (!hex) return fallback;
  const clean = hex.replace(/^#/, '');
  if (!/^[0-9a-fA-F]{6}$/.test(clean)) return fallback;
  return Number.parseInt(clean, 16);
}

function paramDefaultsFor(obj: RegisteredModObject, settings: ModPlacementSettings): Record<string, ModParamValue> {
  const values: Record<string, ModParamValue> = {};
  for (const p of obj.params) {
    if (p.id === 'up' && p.type === 'toggle') {
      values[p.id] = settings.riseUp;
    } else if (p.type === 'color' && settings.colorHex) {
      values[p.id] = settings.colorHex;
    } else if (p.type === 'pack-ref') {
      values[p.id] = p.default ?? '';
    } else {
      values[p.id] = p.default;
    }
  }
  return values;
}

/**
 * Builds the initial group string for a placed mod object, preserving any room prefix verbatim
 * and refusing cleanly if the resulting UTF-8 byte length exceeds 127 bytes.
 */
export function buildModPlacementGroup(
  obj: RegisteredModObject,
  roomPrefix: string | null | undefined,
  paramValues: Readonly<Record<string, ModParamValue>>,
  registry?: ModFeatureRegistry,
): { readonly ok: true; readonly group: string; readonly byteLength: number } | { readonly ok: false; readonly error: string; readonly byteLength: number } {
  const baseRoom = roomPrefix ? parseGroupTags(roomPrefix, registry).room : '';
  return upsertBehaviorTag(baseRoom, obj, paramValues, registry);
}

function resolveRigForObject(obj: RegisteredModObject, registry?: ModFeatureRegistry): RegisteredModelRig | null {
  if (!registry || obj.tag.family !== 'model') return null;
  const rest = obj.tag.prefix.startsWith('#osm1-model-') ? obj.tag.prefix.slice('#osm1-model-'.length) : '';
  const dash = rest.indexOf('-');
  if (dash <= 0) return null;
  const packId = rest.slice(0, dash);
  const rigId = rest.slice(dash + 1);
  return registry.getModelRigs().find((r) => r.packId === packId && r.rigId === rigId) ?? null;
}

function fallbackSizeFor(obj: RegisteredModObject, settings: ModPlacementSettings): [number, number, number] {
  if (obj.placement === 'wall') {
    const depth = obj.default_size_ft?.[2] ?? 0.1;
    return [settings.widthFt, settings.heightFt, depth];
  }
  if (obj.placement === 'floor') {
    const depth = obj.default_size_ft?.[2] ?? 0.25;
    return [settings.sizeFt, settings.sizeFt, depth];
  }
  return [settings.sizeFt, settings.sizeFt, settings.sizeFt];
}

function makeMatrix4FromFrame(frame: ModPlacementFrame): THREE.Matrix4 {
  const m = new THREE.Matrix4();
  m.makeBasis(
    new THREE.Vector3(...frame.xAxis),
    new THREE.Vector3(...frame.yAxis),
    new THREE.Vector3(...frame.zAxis),
  );
  m.setPosition(...frame.origin);
  return m;
}

function createLabelSprite(text: string): THREE.Sprite | null {
  if (typeof document === 'undefined') return null;
  const canvas = document.createElement('canvas');
  canvas.width = 256;
  canvas.height = 64;
  const ctx = canvas.getContext?.('2d');
  if (!ctx) return null;
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  const bg = `#${VIEW_COLOURS.cursorEdge.toString(16).padStart(6, '0')}`;
  const fg = `#${VIEW_COLOURS.measure.toString(16).padStart(6, '0')}`;
  ctx.fillStyle = bg;
  ctx.globalAlpha = 0.85;
  ctx.fillRect(4, 10, canvas.width - 8, 44);
  ctx.globalAlpha = 1;
  ctx.fillStyle = fg;
  ctx.font = 'bold 22px sans-serif';
  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';
  ctx.fillText(text.slice(0, 22), canvas.width / 2, canvas.height / 2);
  const tex = new THREE.CanvasTexture(canvas);
  tex.needsUpdate = true;
  const mat = new THREE.SpriteMaterial({ map: tex, depthTest: false, transparent: true });
  const sprite = new THREE.Sprite(mat);
  sprite.scale.set(2.4, 0.6, 1);
  return sprite;
}

function buildLineLoop(points: readonly [number, number, number][], color: number, close = true): THREE.Line {
  const pts = close && points.length > 1 ? [...points, points[0]!] : [...points];
  const geo = new THREE.BufferGeometry().setFromPoints(pts.map((p) => new THREE.Vector3(p[0], p[1], p[2])));
  const mat = new THREE.LineBasicMaterial({ color, depthTest: false, transparent: true, opacity: 0.9 });
  const line = new THREE.Line(geo, mat);
  line.raycast = () => undefined;
  return line;
}

function buildBoxWireframe(w: number, h: number, d: number, color: number, zMin = 0): THREE.LineSegments {
  const geo = new THREE.EdgesGeometry(new THREE.BoxGeometry(w, h, d));
  const mat = new THREE.LineBasicMaterial({ color, depthTest: false, transparent: true, opacity: 0.88 });
  const wire = new THREE.LineSegments(geo, mat);
  wire.position.set(0, 0, zMin + d * 0.5);
  wire.raycast = () => undefined;
  return wire;
}

function buildRigGhostGroup(rig: RegisteredModelRig, fallbackColor: number): THREE.Group | null {
  const meshes = rig.meshes;
  if (!meshes || Object.keys(meshes).length === 0) return null;
  const root = new THREE.Group();
  const nodeGroups = new Map<string, THREE.Group>();
  const pending = [...rig.rig.nodes];
  let created = 0;

  for (let pass = 0; pass < pending.length && pending.length > 0; pass++) {
    let progressed = false;
    for (let i = 0; i < pending.length; ) {
      const node = pending[i]!;
      const parentGroup = node.parent ? nodeGroups.get(node.parent) : root;
      if (node.parent && !parentGroup) {
        i++;
        continue;
      }
      pending.splice(i, 1);
      progressed = true;
      const g = new THREE.Group();
      g.name = `rig-node-${node.name}`;
      const off = node.offset ?? [0, 0, 0];
      g.position.set(off[0], off[1], off[2]);
      if (node.mesh && meshes[node.mesh]) {
        let parsed: ReturnType<typeof parseOsmmAny> | null = null;
        try {
          parsed = parseOsmmAny(meshes[node.mesh]!);
        } catch {
          parsed = null;
        }
        if (parsed) {
          const geo = new THREE.BufferGeometry();
          geo.setAttribute('position', new THREE.BufferAttribute(parsed.positions.slice(), 3));
          geo.setAttribute('normal', new THREE.BufferAttribute(parsed.normals.slice(), 3));
          geo.setAttribute('uv', new THREE.BufferAttribute(parsed.uvs.slice(), 2));
          geo.setIndex(new THREE.BufferAttribute(parsed.indices.slice(), 1));
          const mat = new THREE.MeshBasicMaterial({
            color: fallbackColor,
            wireframe: false,
            transparent: true,
            opacity: 0.5,
            depthWrite: false,
            side: node.double_sided ? THREE.DoubleSide : THREE.FrontSide,
          });
          const mesh = new THREE.Mesh(geo, mat);
          mesh.raycast = () => undefined;
          g.add(mesh);
          created++;
        }
      }
      nodeGroups.set(node.name, g);
      (parentGroup ?? root).add(g);
    }
    if (!progressed) break;
  }

  return created > 0 ? root : null;
}

function disposeObjectTree(obj: THREE.Object3D): void {
  obj.traverse((child) => {
    const anyChild = child as {
      geometry?: { dispose(): void };
      material?: THREE.Material | THREE.Material[];
    };
    anyChild.geometry?.dispose();
    const mats = Array.isArray(anyChild.material) ? anyChild.material : anyChild.material ? [anyChild.material] : [];
    for (const m of mats) {
      const spriteMat = m as THREE.SpriteMaterial;
      spriteMat.map?.dispose();
      m.dispose();
    }
  });
}

export class ModPlaceTool implements InteriorTool {
  readonly panel = el('div', 'mod-place-tool');
  private readonly obj: RegisteredModObject;
  private readonly registry: ModFeatureRegistry | undefined;
  private readonly token: number;
  private readonly aim: RoomAim;
  private readonly snapper: Snapper;
  private readonly form: ToolForm;
  private readonly ghost = new THREE.Group();
  private settings: ModPlacementSettings;
  private lastPx: Px | null;
  private over = false;

  constructor(private readonly d: InteriorDeps) {
    const req = pendingRequest;
    if (!req) {
      throw new Error('ModPlaceTool opened without a pending mod object.');
    }
    this.token = req.token;
    this.obj = req.obj;
    this.registry = req.registry;
    this.settings = defaultSettingsFor(this.obj);
    this.aim = new RoomAim(d);
    this.snapper = new Snapper(d, () => this.refreshGhost());
    this.lastPx = d.ctx.view.pointer;
    this.ghost.name = `mod-place-ghost-${this.obj.id}`;
    this.ghost.visible = false;
    d.overlay.add(this.ghost);
    activeInstance = { qualifiedId: this.obj.qualifiedId, host: d.host() };

    this.form = new ToolForm(d, this.obj.name);
    this.buildForm();
    this.panel.append(this.form.element);
    this.rebuildGhostGeometry();
    this.refreshGhost();
  }

  prompt(): string {
    return `Click to place ${this.obj.name} (${this.obj.placement}). Esc to finish.`;
  }

  hover(px: Px): void {
    this.lastPx = px;
    this.refreshGhost();
  }

  left(): void {
    this.lastPx = null;
    this.ghost.visible = false;
    this.d.ctx.view.viewport.invalidate();
  }

  follows(): boolean {
    return true;
  }

  key(e: KeyboardEvent): boolean {
    if (actionFor({ code: e.code, ctrl: e.ctrlKey || e.metaKey, shift: false, alt: e.altKey }, ['window'], this.d.ctx.keymap()) !== 'transform.rotate') {
      return false;
    }
    const step = this.obj.placement === 'wall' ? WALL_TURN_STEP_DEG : FREE_TURN_STEP_DEG;
    const delta = e.shiftKey ? 360 - step : step;
    this.updateSettings({ turnDeg: (this.settings.turnDeg + delta) % 360 });
    return true;
  }

  click(px: Px): boolean {
    this.lastPx = px;
    if (this.aim.busy) return true;
    const target = this.resolveTarget(px);
    if (!target) {
      this.d.ctx.status(TEXT.interior.things.nowhere, 'warning');
      return true;
    }
    void this.commitPlacement(target);
    return true;
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design') || what.has('snap') || what.has('view')) {
      this.aim.again();
      this.refreshGhost();
    }
  }

  dispose(): void {
    this.over = true;
    if (pendingRequest?.token === this.token) pendingRequest = null;
    if (activeInstance?.qualifiedId === this.obj.qualifiedId) activeInstance = null;
    this.ghost.removeFromParent();
    disposeObjectTree(this.ghost);
    this.form.dispose();
    this.snapper.dispose();
    this.aim.dispose();
    this.d.ctx.view.viewport.invalidate();
  }

  private buildForm(): void {
    const t = TEXT.interior.place;
    const p = this.obj.placement;
    if (p === 'wall') {
      this.form.length(t.width, () => this.settings.widthFt, (ft) => this.updateSettings({ widthFt: ft }), { least: 0.1 });
      this.form.length(t.height, () => this.settings.heightFt, (ft) => this.updateSettings({ heightFt: ft }), { least: 0.1 });
    } else {
      this.form.length('Size', () => this.settings.sizeFt, (ft) => this.updateSettings({ sizeFt: ft }), { least: 0.1 });
    }
    if (p === 'floor' && (this.obj.tag.family === 'display' || this.obj.fallback === 'hologram')) {
      this.form.choice(
        'Rise Up (-up)',
        [
          [false, 'Flat'],
          [true, 'Rising'],
        ] as const,
        () => this.settings.riseUp,
        (riseUp) => this.updateSettings({ riseUp }),
      );
    }
    if (p === 'point') {
      this.form.length('Height Offset', () => this.settings.heightOffsetFt, (ft) => this.updateSettings({ heightOffsetFt: ft }));
    }
    this.form.degrees(t.turn, () => this.settings.turnDeg, (deg) => this.updateSettings({ turnDeg: deg }), { most: 360 });
    this.form.words(() => {
      const step = p === 'wall' ? WALL_TURN_STEP_DEG : FREE_TURN_STEP_DEG;
      return `${withKeys(TEXT.interior.things.turnKey, this.d.ctx.keymap())} (${step}°)`;
    });
    this.form.show();
  }

  private updateSettings(patch: Partial<ModPlacementSettings>): void {
    this.settings = { ...this.settings, ...patch };
    lastSettings.set(this.obj.qualifiedId, this.settings);
    this.form.show();
    this.rebuildGhostGeometry();
    this.refreshGhost();
  }

  private resolveTarget(px: Px): { readonly frame: ModPlacementFrame; readonly room: Landing['room']; readonly at: api.Vec3; readonly normal: api.Vec3 } | null {
    const landing = this.aim.landing(px);
    if (this.obj.placement === 'point') {
      let at: api.Vec3 | null = landing?.at ?? null;
      if (!at) {
        const ray = this.d.ctx.view.viewport.ray(px as [number, number]);
        const planeHit = this.d.surface()?.hit(ray)?.at ?? null;
        const cursor = (this.d.ctx.view.scene as unknown as { cursor?: api.Vec3 | null }).cursor ?? null;
        if (planeHit) at = planeHit;
        else if (cursor) at = cursor;
        else {
          const o: api.Vec3 = [ray.origin.x, ray.origin.y, ray.origin.z];
          const r: api.Vec3 = [ray.direction.x, ray.direction.y, ray.direction.z];
          at = plus(o, r, POINT_FALLBACK_DIST_FT);
        }
      }
      const snapped = this.snapper.on() ? this.snapper.at(at) : null;
      const finalAt = snapped?.at ?? at;
      const frame = computeModPlacementFrame('point', { at: finalAt, normal: [0, 0, 1], up: [0, 0, 1] }, this.settings.turnDeg, {
        heightOffsetFt: this.settings.heightOffsetFt,
      });
      return { frame, room: landing?.room ?? null, at: finalAt, normal: [0, 0, 1] };
    }

    if (!landing) return null;
    const offset = this.obj.placement === 'wall' ? WALL_NORMAL_OFFSET_FT : this.obj.placement === 'floor' && this.obj.fallback === 'hologram' ? WALL_NORMAL_OFFSET_FT : 0;
    const frame = computeModPlacementFrame(this.obj.placement, landing, this.settings.turnDeg, { offsetFt: offset });
    return { frame, room: landing.room, at: landing.at, normal: frame.normal };
  }

  private roomGroupFor(room: Landing['room'], at: api.Vec3, normal: api.Vec3): string | null {
    const { design, companion } = this.d.host();
    if (design) {
      for (const off of [0.5, 2, 3.5]) {
        const g = api.roomGroupAt(design, plus(at, normal, off));
        if (g !== null) return g;
      }
    }
    if (room !== null && !isFound(room)) {
      return companion.rooms?.rooms[roomRefOf(room)]?.light[0]?.group ?? companion.rooms?.rooms[roomRefOf(room)]?.name ?? null;
    }
    return null;
  }

  private rebuildGhostGeometry(): void {
    while (this.ghost.children.length > 0) {
      const child = this.ghost.children.pop()!;
      disposeObjectTree(child);
    }

    const accent = parseColorNum(
      'color' in this.obj.gizmo ? this.obj.gizmo.color : this.settings.colorHex,
      VIEW_COLOURS.doorHelper,
    );

    if (this.obj.placement === 'wall') {
      const hw = this.settings.widthFt * 0.5;
      const hh = this.settings.heightFt * 0.5;
      const planeGeo = new THREE.PlaneGeometry(this.settings.widthFt, this.settings.heightFt);
      const planeMat = new THREE.MeshBasicMaterial({
        color: accent,
        transparent: true,
        opacity: 0.22,
        depthWrite: false,
        side: THREE.DoubleSide,
      });
      const plane = new THREE.Mesh(planeGeo, planeMat);
      plane.raycast = () => undefined;
      this.ghost.add(plane);
      this.ghost.add(
        buildLineLoop(
          [
            [-hw, -hh, 0.01],
            [hw, -hh, 0.01],
            [hw, hh, 0.01],
            [-hw, hh, 0.01],
          ],
          VIEW_COLOURS.preview,
        ),
      );
      // UP arrow pointing along local +Y.
      const arrowLen = Math.max(0.4, Math.min(1.4, hh * 0.8));
      this.ghost.add(
        buildLineLoop(
          [
            [0, 0, 0.02],
            [0, arrowLen, 0.02],
            [-arrowLen * 0.22, arrowLen * 0.72, 0.02],
            [0, arrowLen, 0.02],
            [arrowLen * 0.22, arrowLen * 0.72, 0.02],
          ],
          VIEW_COLOURS.axisZ,
          false,
        ),
      );
      const label = createLabelSprite(this.obj.name);
      if (label) {
        label.position.set(0, 0, 0.05);
        this.ghost.add(label);
      }
      return;
    }

    if (this.obj.placement === 'floor') {
      const rig = resolveRigForObject(this.obj, this.registry);
      if (rig) {
        const rigGroup = buildRigGhostGroup(rig, accent);
        if (rigGroup) {
          this.ghost.add(rigGroup);
          return;
        }
      }
      const s = this.settings.sizeFt;
      const hs = s * 0.5;
      const h = this.settings.riseUp ? Math.max(1.5, s * 0.75) : Math.max(0.25, this.obj.default_size_ft?.[2] ?? 0.25);
      this.ghost.add(buildBoxWireframe(s, s, h, VIEW_COLOURS.doorHelper, 0));
      this.ghost.add(
        buildLineLoop(
          [
            [-hs, -hs, 0.01],
            [hs, -hs, 0.01],
            [hs, hs, 0.01],
            [-hs, hs, 0.01],
          ],
          VIEW_COLOURS.preview,
        ),
      );
      if (this.settings.riseUp) {
        this.ghost.add(
          buildLineLoop(
            [
              [0, 0, 0],
              [0, 0, h],
              [-0.2, 0, h - 0.3],
              [0, 0, h],
              [0.2, 0, h - 0.3],
            ],
            VIEW_COLOURS.axisZ,
            false,
          ),
        );
      }
      return;
    }

    // `surface` / `point`: actual OSMM v1 rig mesh ghost when present, light cone/sphere, or generic gizmo.
    const rig = resolveRigForObject(this.obj, this.registry);
    if (rig) {
      const rigGroup = buildRigGhostGroup(rig, accent);
      if (rigGroup) {
        this.ghost.add(rigGroup);
        return;
      }
    }

    const kind = this.obj.gizmo.kind;
    const s = Math.max(0.3, this.settings.sizeFt);
    if (kind === 'light' || kind === 'sphere') {
      const radius = kind === 'light' ? Math.max(0.35, s * 0.4) : Math.max(0.35, s * 0.5);
      const geo = new THREE.SphereGeometry(radius, 12, 8);
      const mat = new THREE.MeshBasicMaterial({ color: accent, wireframe: true, transparent: true, opacity: 0.75, depthWrite: false });
      const mesh = new THREE.Mesh(geo, mat);
      mesh.raycast = () => undefined;
      this.ghost.add(mesh);
      return;
    }
    if (kind === 'cone') {
      const height = Math.max(0.8, s);
      const radius = height * Math.tan(((('angle_deg' in this.obj.gizmo ? this.obj.gizmo.angle_deg : undefined) ?? 30) * Math.PI) / 180);
      const geo = new THREE.ConeGeometry(Math.max(0.2, radius), height, 12, 1, true);
      const mat = new THREE.MeshBasicMaterial({ color: accent, wireframe: true, transparent: true, opacity: 0.8, depthWrite: false });
      const cone = new THREE.Mesh(geo, mat);
      // Cone points outward along +Z.
      cone.rotation.x = -Math.PI / 2;
      cone.position.z = height * 0.5;
      cone.raycast = () => undefined;
      this.ghost.add(cone);
      return;
    }
    if (kind === 'pin') {
      const pinH = Math.max(0.8, s);
      this.ghost.add(
        buildLineLoop(
          [
            [0, 0, 0],
            [0, 0, pinH],
          ],
          accent,
          false,
        ),
      );
      const head = new THREE.Mesh(
        new THREE.OctahedronGeometry(Math.max(0.18, pinH * 0.22)),
        new THREE.MeshBasicMaterial({ color: accent, wireframe: true, transparent: true, opacity: 0.9, depthWrite: false }),
      );
      head.position.z = pinH;
      head.raycast = () => undefined;
      this.ghost.add(head);
      return;
    }
    // `box` / `model` / `panel` / `hologram` / `motion` fallback ghost.
    this.ghost.add(buildBoxWireframe(s, s, s, accent, 0));
  }

  private refreshGhost(): void {
    if (this.over || this.aim.busy) return;
    const target = this.lastPx ? this.resolveTarget(this.lastPx) : null;
    if (!target) {
      this.ghost.visible = false;
      this.d.ctx.view.viewport.invalidate();
      return;
    }
    const m = makeMatrix4FromFrame(target.frame);
    this.ghost.matrixAutoUpdate = false;
    this.ghost.matrix.copy(m);
    this.ghost.matrixWorldNeedsUpdate = true;
    this.ghost.visible = true;
    this.d.ctx.view.viewport.invalidate();
  }

  private async commitPlacement(target: NonNullable<ReturnType<ModPlaceTool['resolveTarget']>>): Promise<void> {
    const host = this.d.host();
    const roomPrefix = this.roomGroupFor(target.room, target.at, target.normal);
    const paramValues = paramDefaultsFor(this.obj, this.settings);
    const groupRes = buildModPlacementGroup(this.obj, roomPrefix, paramValues, this.registry);
    if (!groupRes.ok) {
      this.d.ctx.status(groupRes.error, 'warning');
      return;
    }

    const rig = resolveRigForObject(this.obj, this.registry);
    const localFaces = buildModFallbackFaces(this.obj.fallback, {
      sizeFt: fallbackSizeFor(this.obj, this.settings),
      ...(rig && this.obj.fallback === 'model-bounds'
        ? { bounds: [rig.boundsMin, rig.boundsMax] as const }
        : {}),
      colorRgb: parseColorRgb(this.settings.colorHex),
    });
    const faces = transformFaces(localFaces, target.frame);
    const addEdit = api.addPartOfType('Mesh', { faces }, undefined, { group: groupRes.group });

    const beforeIds = new Set(host.design.parts.map((p) => p.id));
    const roomRef = target.room !== null && !isFound(target.room) ? roomRefOf(target.room) : null;
    const edits: api.Edit[] = [addEdit];

    if (roomRef !== null) {
      try {
        const trial = await host.preview(api.handEdits([addEdit], host.companion), {});
        if (trial.ok && trial.added.length > 0) {
          edits.push(api.setPartRoom(trial.added, roomRef));
          // Re-apply the combined room + mod tag group so it stays intact even against a pre-rebuild core-rs.wasm.
          for (const id of trial.added) {
            edits.push(api.setPartGroup(id, groupRes.group));
          }
        } else if (!trial.ok && 'refused' in trial) {
          this.d.ctx.status(bareMessage(trial.refused), 'warning');
          return;
        }
      } catch (e) {
        reportRefusal(e, this.d.ctx.status);
        return;
      }
    }

    const roomsToAdopt = target.room !== null && isFound(target.room) ? [target.room] : [];
    const made = await this.aim.sending(() => commitRooms(this.d, `Place ${this.obj.name}`, roomsToAdopt, edits));
    if (!made || this.over) return;

    const added = host.design.parts.map((p) => p.id).filter((id) => !beforeIds.has(id) && rowOf(host.design, id) !== null);
    if (added.length > 0) {
      this.d.ctx.selection.set(added);
    }
    this.refreshGhost();
  }
}

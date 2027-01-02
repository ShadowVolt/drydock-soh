// SPDX-License-Identifier: MIT
// Shared 3D viewport ModOverlays: renders editor gizmos for display frames (with UP arrow,
// eligibility color, and hologram projection wireframes), motion axes/pivots/arcs with live
// playback math matching kit/part-fx/part_fx.cpp, light glyphs + selected range spheres/cones,
// live OSMM v1 rig meshes with PNG textures and per-node pivots (with missing-pack dashed boxes
// and per-part fallback toggle), canonical System Marker pins, and generic manifest gizmos
// (sphere, cone, pin, box). Uses theme.ts tokens exclusively (no raw hex literals).
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { MAX_OSMM_JOINTS } from '../../shared/mods/limits';
import { parseOsma, type OsmaClipData } from '../../shared/mods/osma';
import type {
  ModAxisValue,
  ModGizmoKind,
  ModLightBehavior,
  ModMotionKind,
  ModTriggerValue,
  SystemMarkerKey,
} from '../../shared/mods/protocol';
import type { ModFeatureRegistry, RegisteredModelRig } from '../mods/feature-registry';
import { computeOsmmBounds, parseOsmmAny, type OsmmV2MeshData } from '../mods/osmm-mesh';
import {
  createRigTrack,
  evaluateCustomRigSkin,
  resolveRigPlayback,
  sampleRigTrackForNode,
  skinRigGeometry,
  stepRigTrack,
  type ResolvedRigPlayback,
  type RigTrackState,
} from '../mods/rig-player';
import { parseGroupTags, type ParsedAnimTag, type ParsedGroup } from '../mods/tag-codec';
import { VIEW_COLOURS } from '../theme';
import { partRows, type PartRow } from './part-rows';
import type { ShipScene } from './ship-scene';

const DEG_TO_RAD = Math.PI / 180;
const EASE_RATE = 6.0;
const LABEL_SCALE_Y = 0.7;
const DEFAULT_GIZMO_RANGE_FT = 6;
const DEFAULT_CONE_ANGLE_DEG = 30;
const SYSTEM_MARKER_PIN_HEIGHT_FT = 2.4;
const DISPLAY_UP_OFFSET_RATIO = 0.38;

export const SYSTEM_MARKER_LABELS: Readonly<Record<SystemMarkerKey, string>> = {
  power: 'Power',
  shields: 'Shields',
  capacitor: 'Capacitor',
  maneuver: 'Maneuver',
  sensors: 'Sensors',
  life_support: 'Life Support',
  fuel: 'Fuel',
  hold: 'Hold',
  ftl: 'FTL',
};

export interface ModTriggerSimState {
  power: boolean;
  alert: boolean;
  ftl: boolean;
  gear: boolean;
  seat: boolean;
  dmg: boolean;
}

export interface ModOverlaysOptions {
  readonly registry: ModFeatureRegistry;
  /** Provides the active design so part group tags and face eligibility can be inspected. */
  getDesign?: () => api.Design | null;
  /** Requests a viewport redraw when async textures decode or playback ticks. */
  invalidate?: () => void;
  /** Initial overlay visibility (defaults to true). */
  visible?: boolean;
  /** Initial system marker pin visibility (defaults to false). */
  showSystemMarkers?: boolean;
}

export interface ModMotionInput {
  readonly motion: Exclude<ModMotionKind, 'none'>;
  readonly axis: ModAxisValue;
  readonly speedTenths: number;
  readonly rangeTenths: number;
  readonly trigger?: ModTriggerValue;
  readonly pivot?: 'c' | 'lo' | 'hi';
}

export interface ModMotionTransform {
  readonly active: boolean;
  readonly weight: number;
  readonly phase: number;
  readonly translation: readonly [number, number, number];
  readonly rotationRad: number;
  readonly axis: ModAxisValue;
  readonly scale: number;
  readonly pivot: readonly [number, number, number];
  /** Column-major 4x4 matrix (`T(pivot) * Op * T(-pivot)`), matching `part_fx.cpp`. */
  readonly matrix: THREE.Matrix4;
}

export interface ModOverlayGizmoDescriptor {
  readonly kind: ModGizmoKind;
  readonly source: 'display' | 'anim' | 'light' | 'model' | 'custom' | 'system-marker';
  readonly label: string;
  readonly tag: string;
  readonly color: number;
  readonly missing?: boolean;
  readonly hologram?: boolean;
  readonly up?: boolean;
  readonly scale100?: number;
  readonly motion?: Exclude<ModMotionKind, 'none'>;
  readonly axis?: ModAxisValue;
  readonly speedTenths?: number;
  readonly rangeTenths?: number;
  readonly pivot?: 'c' | 'lo' | 'hi';
  readonly trigger?: ModTriggerValue;
  readonly rangeFt?: number;
  readonly coneDeg?: number | null;
  readonly behavior?: ModLightBehavior;
  readonly pack?: string;
  readonly rigId?: string;
  readonly sizeFt?: readonly [number, number, number];
  readonly systemKey?: SystemMarkerKey;
}

/** Parses a 6-digit RGB hex string (with or without leading hash) into a numeric color. */
function parseDynamicRgbHex(raw: string | undefined): number | null {
  if (!raw) return null;
  const s = raw.startsWith('#') ? raw.slice(1) : raw;
  if (!/^[0-9a-fA-F]{6}$/.test(s)) return null;
  return Number.parseInt(s, 16);
}

function axisIndex(axis: ModAxisValue): 0 | 1 | 2 {
  return axis === 'x' ? 0 : axis === 'y' ? 1 : 2;
}

function axisUnitVector(axis: ModAxisValue): THREE.Vector3 {
  if (axis === 'x') return new THREE.Vector3(1, 0, 0);
  if (axis === 'y') return new THREE.Vector3(0, 1, 0);
  return new THREE.Vector3(0, 0, 1);
}

/** Evaluates whether a mod trigger is active under the simulated editor trigger state. */
export function evalModTrigger(trigger: ModTriggerValue, state: ModTriggerSimState): boolean {
  switch (trigger) {
    case 'always':
      return true;
    case 'pwr':
      return state.power;
    case 'alert':
      return state.alert;
    case 'ftl':
      return state.ftl;
    case 'gear':
      return state.gear;
    case 'seat':
      return state.seat;
    case 'dmg':
      return state.dmg;
  }
}

/** Computes pivot point matching `kit/part-fx/part_fx.cpp` `computePivot`. */
export function computeModPivot(
  min: readonly [number, number, number],
  max: readonly [number, number, number],
  axis: ModAxisValue,
  pivot: 'c' | 'lo' | 'hi',
): [number, number, number] {
  const out: [number, number, number] = [
    (min[0] + max[0]) * 0.5,
    (min[1] + max[1]) * 0.5,
    (min[2] + max[2]) * 0.5,
  ];
  const idx = axisIndex(axis);
  if (pivot === 'lo') out[idx] = min[idx]!;
  else if (pivot === 'hi') out[idx] = max[idx]!;
  return out;
}

function buildPivotMatrix(
  pivot: readonly [number, number, number],
  op: THREE.Matrix4,
): THREE.Matrix4 {
  const tTo = new THREE.Matrix4().makeTranslation(pivot[0], pivot[1], pivot[2]);
  const tFrom = new THREE.Matrix4().makeTranslation(-pivot[0], -pivot[1], -pivot[2]);
  return tTo.multiply(op).multiply(tFrom);
}

function makeAxisRotationMatrix(axis: ModAxisValue, rad: number): THREE.Matrix4 {
  if (axis === 'x') return new THREE.Matrix4().makeRotationX(rad);
  if (axis === 'y') return new THREE.Matrix4().makeRotationY(rad);
  return new THREE.Matrix4().makeRotationZ(rad);
}

/**
 * Pure motion transform helper matching `kit/part-fx/part_fx.cpp`:
 * - Easing rate: `kEaseRate = 6.0` (`weight = 1 - exp(-t * 6.0)` when active)
 * - `spin`: `speedTenths` integer ticks = deg/s (e.g. `s90` -> 90 deg/s)
 * - `hinge`: `rangeTenths / 10` deg oscillation at `speedTenths / 10` Hz
 * - `slide` / `bob`: `rangeTenths / 10` ft oscillation at `speedTenths / 10` Hz along `axis`
 * - `pulse`: `rangeTenths / 10` percent uniform scale oscillation at `speedTenths / 10` Hz
 * Wrapped around `pivot` as `T(pivot) * Op * T(-pivot)`.
 */
export function computeModMotionTransform(
  anim: ModMotionInput | ParsedAnimTag,
  elapsedSec: number,
  triggerActive: boolean,
  pivot: readonly [number, number, number],
): ModMotionTransform {
  const p: readonly [number, number, number] = [pivot[0], pivot[1], pivot[2]];
  const t = Number.isFinite(elapsedSec) ? Math.max(0, elapsedSec) : 0;

  if (!triggerActive || t <= 0) {
    return {
      active: false,
      weight: 0,
      phase: 0,
      translation: [0, 0, 0],
      rotationRad: 0,
      axis: anim.axis,
      scale: 1,
      pivot: p,
      matrix: new THREE.Matrix4(),
    };
  }

  const weight = 1 - Math.exp(-t * EASE_RATE);
  let phase = 0;
  let rotationRad = 0;
  let scale = 1;
  const translation: [number, number, number] = [0, 0, 0];
  let op = new THREE.Matrix4();

  switch (anim.motion) {
    case 'spin': {
      phase = (anim.speedTenths * t) % 360;
      rotationRad = phase * DEG_TO_RAD * weight;
      op = makeAxisRotationMatrix(anim.axis, rotationRad);
      break;
    }
    case 'hinge': {
      const cycPerSec = anim.speedTenths * 0.1;
      phase = (t * cycPerSec) % 1000;
      const rangeDeg = anim.rangeTenths * 0.1;
      const angleDeg = rangeDeg * Math.sin(phase * 2 * Math.PI) * weight;
      rotationRad = angleDeg * DEG_TO_RAD;
      op = makeAxisRotationMatrix(anim.axis, rotationRad);
      break;
    }
    case 'slide':
    case 'bob': {
      const cycPerSec = anim.speedTenths * 0.1;
      phase = (t * cycPerSec) % 1000;
      const rangeFt = anim.rangeTenths * 0.1;
      const disp = rangeFt * Math.sin(phase * 2 * Math.PI) * weight;
      translation[axisIndex(anim.axis)] = disp;
      op.makeTranslation(translation[0], translation[1], translation[2]);
      break;
    }
    case 'pulse': {
      const cycPerSec = anim.speedTenths * 0.1;
      phase = (t * cycPerSec) % 1000;
      const pct = anim.rangeTenths * 0.001;
      scale = 1 + pct * Math.sin(phase * 2 * Math.PI) * weight;
      op.makeScale(scale, scale, scale);
      break;
    }
  }

  return {
    active: true,
    weight,
    phase,
    translation,
    rotationRad,
    axis: anim.axis,
    scale,
    pivot: p,
    matrix: buildPivotMatrix(p, op),
  };
}

/**
 * Pure descriptor builder mapping a `ParsedGroup` and `ModFeatureRegistry` to overlay gizmo
 * descriptors covering all 9 manifest gizmo kinds: `panel`, `hologram`, `motion`, `light`,
 * `model`, `sphere`, `cone`, `pin`, and `box`.
 */
export function describeModOverlayGizmos(
  parsed: ParsedGroup,
  registry: ModFeatureRegistry,
): ModOverlayGizmoDescriptor[] {
  const out: ModOverlayGizmoDescriptor[] = [];

  if (parsed.display) {
    const d = parsed.display;
    const match = registry.getDisplayKinds().find((entry) => {
      if (d.pack === null) return entry.packId === null && entry.kind === d.kind;
      return entry.packId === d.pack && entry.kind === d.kind;
    });
    const isHologram = match?.hologram === true;
    out.push({
      kind: isHologram ? 'hologram' : 'panel',
      source: 'display',
      label: match?.name ?? (d.pack ? `${d.pack}:${d.kind}` : d.kind),
      tag: d.raw,
      color: isHologram ? VIEW_COLOURS.doorHelper : VIEW_COLOURS.game.walked,
      missing: match === undefined,
      hologram: isHologram,
      up: d.up,
      scale100: d.scale100,
      ...(d.pack !== null ? { pack: d.pack } : {}),
    });
  }

  if (parsed.anim) {
    const a = parsed.anim;
    out.push({
      kind: 'motion',
      source: 'anim',
      label: `Motion (${a.motion})`,
      tag: a.raw,
      color: VIEW_COLOURS.doorBlock,
      motion: a.motion,
      axis: a.axis,
      speedTenths: a.speedTenths,
      rangeTenths: a.rangeTenths,
      pivot: a.pivot,
      trigger: a.trigger,
    });
  }

  if (parsed.light) {
    const l = parsed.light;
    const color = parseDynamicRgbHex(l.hexRgb) ?? VIEW_COLOURS.outlineActive;
    out.push({
      kind: 'light',
      source: 'light',
      label: l.coneDeg !== null ? 'Spot Light' : 'Point Light',
      tag: l.raw,
      color,
      rangeFt: l.rangeFt,
      coneDeg: l.coneDeg,
      behavior: l.behavior,
    });
  }

  if (parsed.model) {
    const m = parsed.model;
    const rig = registry.getModelRigs().find((r) => r.packId === m.pack && r.rigId === m.rigId);
    out.push({
      kind: 'model',
      source: 'model',
      label: rig?.name ?? `${m.pack}:${m.rigId}`,
      tag: m.raw,
      color: rig ? VIEW_COLOURS.game.hullVoid : VIEW_COLOURS.marker,
      missing: rig === undefined,
      pack: m.pack,
      rigId: m.rigId,
      trigger: m.trigger,
    });
  }

  for (const c of parsed.custom) {
    const entry = registry.getById(c.key);
    const hasGizmo = entry !== undefined && 'gizmo' in entry;
    const gizmo = hasGizmo ? entry.gizmo : { kind: 'pin' as const };
    const defaultSize: readonly [number, number, number] =
      hasGizmo && entry.default_size_ft ? entry.default_size_ft : [1, 1, 1];
    const baseLabel = hasGizmo ? entry.name : c.behaviorId;

    switch (gizmo.kind) {
      case 'sphere': {
        const rangeVal = gizmo.range_param ? Number(c.values[gizmo.range_param]) : NaN;
        const rangeFt = Number.isFinite(rangeVal) && rangeVal > 0 ? rangeVal : DEFAULT_GIZMO_RANGE_FT;
        out.push({
          kind: 'sphere',
          source: 'custom',
          label: baseLabel,
          tag: c.raw,
          color: parseDynamicRgbHex(gizmo.color) ?? VIEW_COLOURS.doorHelper,
          rangeFt,
        });
        break;
      }
      case 'cone': {
        const rangeVal = gizmo.range_param ? Number(c.values[gizmo.range_param]) : NaN;
        const rangeFt = Number.isFinite(rangeVal) && rangeVal > 0 ? rangeVal : DEFAULT_GIZMO_RANGE_FT;
        out.push({
          kind: 'cone',
          source: 'custom',
          label: baseLabel,
          tag: c.raw,
          color: parseDynamicRgbHex(gizmo.color) ?? VIEW_COLOURS.doorBlock,
          rangeFt,
          coneDeg: gizmo.angle_deg ?? DEFAULT_CONE_ANGLE_DEG,
        });
        break;
      }
      case 'pin': {
        out.push({
          kind: 'pin',
          source: 'custom',
          label: baseLabel,
          tag: c.raw,
          color: parseDynamicRgbHex(gizmo.color) ?? VIEW_COLOURS.game.switch,
        });
        break;
      }
      case 'box': {
        const sizeVal = gizmo.size_param ? Number(c.values[gizmo.size_param]) : NaN;
        const sizeFt: readonly [number, number, number] =
          Number.isFinite(sizeVal) && sizeVal > 0 ? [sizeVal, sizeVal, sizeVal] : defaultSize;
        out.push({
          kind: 'box',
          source: 'custom',
          label: baseLabel,
          tag: c.raw,
          color: parseDynamicRgbHex(gizmo.color) ?? VIEW_COLOURS.outline,
          sizeFt,
        });
        break;
      }
      case 'panel':
        out.push({
          kind: 'panel',
          source: 'custom',
          label: baseLabel,
          tag: c.raw,
          color: VIEW_COLOURS.game.walked,
          hologram: false,
        });
        break;
      case 'hologram':
        out.push({
          kind: 'hologram',
          source: 'custom',
          label: baseLabel,
          tag: c.raw,
          color: VIEW_COLOURS.doorHelper,
          hologram: true,
        });
        break;
      case 'motion':
        out.push({
          kind: 'motion',
          source: 'custom',
          label: baseLabel,
          tag: c.raw,
          color: VIEW_COLOURS.doorBlock,
        });
        break;
      case 'light':
        out.push({
          kind: 'light',
          source: 'custom',
          label: baseLabel,
          tag: c.raw,
          color: VIEW_COLOURS.outlineActive,
          rangeFt: DEFAULT_GIZMO_RANGE_FT,
        });
        break;
      case 'model':
        out.push({
          kind: 'model',
          source: 'custom',
          label: baseLabel,
          tag: c.raw,
          color: VIEW_COLOURS.game.hullVoid,
        });
        break;
    }
  }

  for (const key of parsed.systemMarkerKeys) {
    out.push({
      kind: 'pin',
      source: 'system-marker',
      label: SYSTEM_MARKER_LABELS[key],
      tag: `#osm1-x-sys-${key}`,
      color: VIEW_COLOURS.claude,
      systemKey: key,
    });
  }

  return out;
}

/* ---- Lightweight display face eligibility inspection ---- */

interface DisplayFaceMetrics {
  readonly eligible: boolean;
  readonly center: THREE.Vector3;
  readonly normal: THREE.Vector3;
  readonly tangent: THREE.Vector3;
  readonly up: THREE.Vector3;
  readonly width: number;
  readonly height: number;
}

function inspectDisplayFace(
  design: api.Design | null,
  partId: number,
  isHologram: boolean,
  fallbackBox: { min: readonly [number, number, number]; max: readonly [number, number, number] },
): DisplayFaceMetrics {
  const cx = (fallbackBox.min[0] + fallbackBox.max[0]) * 0.5;
  const cy = (fallbackBox.min[1] + fallbackBox.max[1]) * 0.5;
  const cz = (fallbackBox.min[2] + fallbackBox.max[2]) * 0.5;
  const sx = Math.max(0.25, fallbackBox.max[0] - fallbackBox.min[0]);
  const sy = Math.max(0.25, fallbackBox.max[1] - fallbackBox.min[1]);
  const sz = Math.max(0.25, fallbackBox.max[2] - fallbackBox.min[2]);

  const fallbackResult = (eligible: boolean): DisplayFaceMetrics => ({
    eligible,
    center: new THREE.Vector3(cx, cy, cz),
    normal: isHologram ? new THREE.Vector3(0, 0, 1) : new THREE.Vector3(0, 1, 0),
    tangent: new THREE.Vector3(1, 0, 0),
    up: isHologram ? new THREE.Vector3(0, 1, 0) : new THREE.Vector3(0, 0, 1),
    width: sx,
    height: isHologram ? sy : sz,
  });

  if (!design) return fallbackResult(true);
  const part = api.getPart(design, partId);
  if (!part || part.faces.length === 0) return fallbackResult(false);

  const face = part.faces[0]!;
  const hasPaint = face.attr.byteLength > 0 && (face.attr[0]! & 0x08) !== 0;
  const verts: THREE.Vector3[] = [];
  for (const tri of face.tris) {
    for (const v of tri) {
      const p = new THREE.Vector3(v.pos[0], v.pos[1], v.pos[2]);
      if (!verts.some((e) => e.distanceToSquared(p) < 1e-6)) verts.push(p);
    }
  }
  if (verts.length < 3 || face.tris.length === 0 || face.tris[0]!.length < 3) {
    return fallbackResult(false);
  }
  const t0 = face.tris[0]!;
  const n0 = t0[0]!.normal;
  const normal = new THREE.Vector3(n0[0], n0[1], n0[2]);
  if (normal.lengthSq() < 1e-6) {
    const a = new THREE.Vector3(...t0[0]!.pos);
    const b = new THREE.Vector3(...t0[1]!.pos);
    const c = new THREE.Vector3(...t0[2]!.pos);
    normal.crossVectors(c.clone().sub(a), b.clone().sub(a));
  }
  if (normal.lengthSq() < 1e-6) return fallbackResult(false);
  normal.normalize();

  const origin = verts[0]!;
  let flat = true;
  for (const p of verts) {
    if (Math.abs(p.clone().sub(origin).dot(normal)) > 0.05) {
      flat = false;
      break;
    }
  }
  const rectangular = verts.length === 4;
  const level = Math.abs(normal.z) > 0.98;
  const eligible = flat && rectangular && hasPaint && (!isHologram || level);

  const center = new THREE.Vector3();
  for (const p of verts) center.add(p);
  center.divideScalar(verts.length);

  const worldUp = new THREE.Vector3(0, 0, 1);
  const refUp = Math.abs(normal.dot(worldUp)) > 0.92 ? new THREE.Vector3(0, 1, 0) : worldUp;
  const tangent = new THREE.Vector3().crossVectors(refUp, normal).normalize();
  const up = new THREE.Vector3().crossVectors(normal, tangent).normalize();

  let minU = Infinity;
  let maxU = -Infinity;
  let minV = Infinity;
  let maxV = -Infinity;
  for (const p of verts) {
    const rel = p.clone().sub(center);
    const u = rel.dot(tangent);
    const v = rel.dot(up);
    if (u < minU) minU = u;
    if (u > maxU) maxU = u;
    if (v < minV) minV = v;
    if (v > maxV) maxV = v;
  }

  return {
    eligible,
    center,
    normal,
    tangent,
    up,
    width: Math.max(0.25, maxU - minU),
    height: Math.max(0.25, maxV - minV),
  };
}

/* ---- Geometry helpers ---- */

function makeColor(hex: number): THREE.Color {
  return new THREE.Color(((hex >> 16) & 255) / 255, ((hex >> 8) & 255) / 255, (hex & 255) / 255);
}

function makeLineSegments(
  positions: number[],
  colorHex: number,
  opts: { dashed?: boolean; opacity?: number } = {},
): THREE.LineSegments {
  const geo = new THREE.BufferGeometry();
  geo.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
  const color = makeColor(colorHex);
  const mat = opts.dashed
    ? new THREE.LineDashedMaterial({
        color,
        depthTest: false,
        transparent: true,
        opacity: opts.opacity ?? 0.9,
        dashSize: 0.4,
        gapSize: 0.25,
      })
    : new THREE.LineBasicMaterial({
        color,
        depthTest: false,
        transparent: opts.opacity !== undefined && opts.opacity < 1,
        opacity: opts.opacity ?? 1,
      });
  const lines = new THREE.LineSegments(geo, mat);
  if (opts.dashed) lines.computeLineDistances();
  lines.renderOrder = 3;
  return lines;
}

function pushBoxLines(
  out: number[],
  min: readonly [number, number, number],
  max: readonly [number, number, number],
): void {
  const [x0, y0, z0] = min;
  const [x1, y1, z1] = max;
  const c = [
    [x0, y0, z0],
    [x1, y0, z0],
    [x1, y1, z0],
    [x0, y1, z0],
    [x0, y0, z1],
    [x1, y0, z1],
    [x1, y1, z1],
    [x0, y1, z1],
  ] as const;
  const edges = [
    [0, 1], [1, 2], [2, 3], [3, 0],
    [4, 5], [5, 6], [6, 7], [7, 4],
    [0, 4], [1, 5], [2, 6], [3, 7],
  ] as const;
  for (const [a, b] of edges) {
    out.push(...c[a]!, ...c[b]!);
  }
}

function pushArrowLines(
  out: number[],
  from: THREE.Vector3,
  to: THREE.Vector3,
  headSize: number,
): void {
  out.push(from.x, from.y, from.z, to.x, to.y, to.z);
  const dir = to.clone().sub(from);
  const len = dir.length();
  if (len < 1e-5) return;
  dir.divideScalar(len);
  const ref = Math.abs(dir.z) > 0.9 ? new THREE.Vector3(1, 0, 0) : new THREE.Vector3(0, 0, 1);
  const side = new THREE.Vector3().crossVectors(dir, ref).normalize();
  const up = new THREE.Vector3().crossVectors(side, dir).normalize();
  const base = to.clone().addScaledVector(dir, -headSize);
  const r = headSize * 0.45;
  for (const v of [
    base.clone().addScaledVector(side, r),
    base.clone().addScaledVector(side, -r),
    base.clone().addScaledVector(up, r),
    base.clone().addScaledVector(up, -r),
  ]) {
    out.push(to.x, to.y, to.z, v.x, v.y, v.z);
  }
}

function pushArcLines(
  out: number[],
  center: THREE.Vector3,
  axis: ModAxisValue,
  radius: number,
  startRad: number,
  endRad: number,
  segments = 24,
): void {
  const n = axisUnitVector(axis);
  const u = axis === 'x' ? new THREE.Vector3(0, 1, 0) : new THREE.Vector3(1, 0, 0);
  const v = new THREE.Vector3().crossVectors(n, u).normalize();
  const pt = (a: number): THREE.Vector3 =>
    center
      .clone()
      .addScaledVector(u, Math.cos(a) * radius)
      .addScaledVector(v, Math.sin(a) * radius);
  for (let i = 0; i < segments; i++) {
    const a0 = startRad + ((endRad - startRad) * i) / segments;
    const a1 = startRad + ((endRad - startRad) * (i + 1)) / segments;
    const p0 = pt(a0);
    const p1 = pt(a1);
    out.push(p0.x, p0.y, p0.z, p1.x, p1.y, p1.z);
  }
}

function makeWireSphere(radius: number, colorHex: number, opacity: number): THREE.Mesh {
  const geo = new THREE.SphereGeometry(Math.max(0.1, radius), 16, 12);
  const mat = new THREE.MeshBasicMaterial({
    color: makeColor(colorHex),
    wireframe: true,
    transparent: true,
    opacity,
    depthWrite: false,
    depthTest: true,
  });
  const mesh = new THREE.Mesh(geo, mat);
  mesh.renderOrder = 3;
  return mesh;
}

function makeWireCone(
  length: number,
  halfAngleDeg: number,
  colorHex: number,
  opacity: number,
): THREE.Group {
  const g = new THREE.Group();
  const len = Math.max(0.25, length);
  const rad = Math.max(0.1, Math.tan(Math.min(85, Math.max(2, halfAngleDeg)) * DEG_TO_RAD) * len);
  const geo = new THREE.ConeGeometry(rad, len, 18, 1, true);
  // Orient apex at origin extending along +Y (matching part_fx.cpp spotlight baseDir).
  geo.rotateX(Math.PI);
  geo.translate(0, len * 0.5, 0);
  const mat = new THREE.MeshBasicMaterial({
    color: makeColor(colorHex),
    wireframe: true,
    transparent: true,
    opacity,
    depthWrite: false,
    depthTest: true,
  });
  const mesh = new THREE.Mesh(geo, mat);
  mesh.renderOrder = 3;
  g.add(mesh);
  return g;
}

function makeLabelSprite(text: string, colorHex: number): THREE.Sprite | null {
  if (typeof document === 'undefined' || typeof document.createElement !== 'function') return null;
  const canvas = document.createElement('canvas');
  canvas.width = 512;
  canvas.height = 96;
  const ctx = canvas.getContext('2d');
  if (!ctx) return null;

  const bg = makeColor(VIEW_COLOURS.uvDim);
  const fg = makeColor(colorHex);
  ctx.fillStyle = `rgba(${Math.round(bg.r * 255)}, ${Math.round(bg.g * 255)}, ${Math.round(bg.b * 255)}, 0.88)`;
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.strokeStyle = `rgb(${Math.round(fg.r * 255)}, ${Math.round(fg.g * 255)}, ${Math.round(fg.b * 255)})`;
  ctx.lineWidth = 4;
  ctx.strokeRect(2, 2, canvas.width - 4, canvas.height - 4);
  ctx.fillStyle = `rgb(${Math.round(fg.r * 255)}, ${Math.round(fg.g * 255)}, ${Math.round(fg.b * 255)})`;
  ctx.font = 'bold 34px sans-serif';
  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';
  ctx.fillText(text.slice(0, 32), canvas.width / 2, canvas.height / 2);

  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.needsUpdate = true;
  const mat = new THREE.SpriteMaterial({
    map: tex,
    depthTest: false,
    depthWrite: false,
    transparent: true,
  });
  const sprite = new THREE.Sprite(mat);
  sprite.scale.set(LABEL_SCALE_Y * (canvas.width / canvas.height), LABEL_SCALE_Y, 1);
  sprite.renderOrder = 4;
  return sprite;
}

function makePinGroup(colorHex: number, label?: string): THREE.Group {
  const g = new THREE.Group();
  const pos: number[] = [];
  pushArrowLines(pos, new THREE.Vector3(0, 0, 0), new THREE.Vector3(0, 0, SYSTEM_MARKER_PIN_HEIGHT_FT), 0.35);
  g.add(makeLineSegments(pos, colorHex));

  const head = new THREE.Mesh(
    new THREE.OctahedronGeometry(0.28, 0),
    new THREE.MeshBasicMaterial({
      color: makeColor(colorHex),
      transparent: true,
      opacity: 0.9,
      depthTest: false,
    }),
  );
  head.position.set(0, 0, SYSTEM_MARKER_PIN_HEIGHT_FT + 0.15);
  head.renderOrder = 3;
  g.add(head);

  if (label) {
    const sprite = makeLabelSprite(label, colorHex);
    if (sprite) {
      sprite.position.set(0, 0, SYSTEM_MARKER_PIN_HEIGHT_FT + 0.95);
      g.add(sprite);
    }
  }
  return g;
}

interface AnimatedRigNode {
  readonly pivotGroup: THREE.Group;
  readonly baseMatrix: THREE.Matrix4;
  readonly pivot: readonly [number, number, number];
  readonly anim: ModMotionInput;
  readonly rigTrigger: ModTriggerValue;
  readonly nodeTrigger: ModTriggerValue;
  weight: number;
  phase: number;
}

interface AnimatedSkeletalNode {
  readonly nodeIndex: number;
  readonly rigData: OsmmV2MeshData;
  readonly posAttr: THREE.BufferAttribute;
  readonly nrmAttr: THREE.BufferAttribute;
  readonly posBuf: Float32Array;
  readonly nrmBuf: Float32Array;
}

interface AnimatedSkeletalRig {
  readonly resolved: ResolvedRigPlayback;
  readonly rigTrigger: ModTriggerValue;
  readonly nodes: readonly AnimatedSkeletalNode[];
  track: RigTrackState;
}

interface CachedOsmmEntry {
  readonly version: 1 | 2;
  readonly geo: THREE.BufferGeometry;
  readonly boundsMin: readonly [number, number, number];
  readonly boundsMax: readonly [number, number, number];
  readonly rigData?: OsmmV2MeshData;
}

function isDeployMotion(anim: ModMotionInput, trigger: ModTriggerValue): boolean {
  return (anim.motion === 'hinge' || anim.motion === 'slide') && trigger !== 'always';
}

function stepStatefulMotion(
  anim: ModMotionInput,
  trigger: ModTriggerValue,
  active: boolean,
  dt: number,
  state: { weight: number; phase: number },
): { moving: boolean; op: THREE.Matrix4 } {
  const op = new THREE.Matrix4();
  if (isDeployMotion(anim, trigger)) {
    const rate = Math.max(0.1, anim.speedTenths * 0.1);
    let u = state.phase + (active ? rate : -rate) * dt;
    if (u < 0) u = 0;
    if (u > 1) u = 1;
    state.phase = u;
    state.weight = u;
    const e = u * u * (3 - 2 * u);
    if (anim.motion === 'hinge') {
      op.copy(makeAxisRotationMatrix(anim.axis, anim.rangeTenths * 0.1 * e * DEG_TO_RAD));
    } else {
      const d = anim.rangeTenths * 0.1 * e;
      op.makeTranslation(
        anim.axis === 'x' ? d : 0,
        anim.axis === 'y' ? d : 0,
        anim.axis === 'z' ? d : 0,
      );
    }
    if (!active && u <= 0.0005) {
      state.phase = 0;
      state.weight = 0;
      return { moving: false, op: new THREE.Matrix4() };
    }
    return { moving: true, op };
  }

  const alpha = 1 - Math.exp(-dt * EASE_RATE);
  const target = active ? 1 : 0;
  state.weight += (target - state.weight) * alpha;

  let moving = false;
  if (anim.motion === 'spin') {
    if (active) {
      state.phase = (state.phase + anim.speedTenths * state.weight * dt) % 360;
      moving = true;
    } else {
      let err = (((state.phase + 180) % 360) + 360) % 360 - 180;
      err *= 1 - alpha;
      state.phase = err;
      if (state.weight < 0.002 && Math.abs(state.phase) < 0.05) {
        state.weight = 0;
        state.phase = 0;
      } else {
        moving = true;
      }
    }
    op.copy(makeAxisRotationMatrix(anim.axis, state.phase * DEG_TO_RAD));
  } else {
    const cycPerSec = anim.speedTenths * 0.1;
    if (active) {
      state.phase = (state.phase + cycPerSec * state.weight * dt) % 1000;
      moving = true;
    } else if (state.weight < 0.002) {
      state.weight = 0;
      state.phase = 0;
    } else {
      moving = true;
    }
    const s = Math.sin(state.phase * 2 * Math.PI) * state.weight;
    if (anim.motion === 'hinge') {
      op.copy(makeAxisRotationMatrix(anim.axis, anim.rangeTenths * 0.1 * s * DEG_TO_RAD));
    } else if (anim.motion === 'slide' || anim.motion === 'bob') {
      const d = anim.rangeTenths * 0.1 * s;
      op.makeTranslation(
        anim.axis === 'x' ? d : 0,
        anim.axis === 'y' ? d : 0,
        anim.axis === 'z' ? d : 0,
      );
    } else if (anim.motion === 'pulse') {
      const sc = 1 + anim.rangeTenths * 0.001 * s;
      op.makeScale(sc, sc, sc);
    }
  }
  return { moving, op };
}

interface AnimatedPartEntry {
  readonly partId: number;
  readonly proxyGroup: THREE.Group;
  readonly basePivot: readonly [number, number, number];
  readonly anim: ModMotionInput;
  readonly trigger: ModTriggerValue;
  weight: number;
  phase: number;
}

interface CachedTextureEntry {
  readonly texture: THREE.Texture;
  bitmap: ImageBitmap | null;
}

function disposeObjectTree(root: THREE.Object3D, skipTextures?: ReadonlySet<THREE.Texture>): void {
  root.traverse((obj) => {
    const anyObj = obj as {
      geometry?: THREE.BufferGeometry;
      material?: THREE.Material | THREE.Material[];
    };
    if (!obj.userData?.['sharedOsmmGeo']) {
      anyObj.geometry?.dispose();
    }
    const mats = Array.isArray(anyObj.material)
      ? anyObj.material
      : anyObj.material
        ? [anyObj.material]
        : [];
    for (const mat of mats) {
      const m = mat as THREE.Material & { map?: THREE.Texture | null };
      if (m.map && (!skipTextures || !skipTextures.has(m.map))) {
        m.map.dispose();
      }
      mat.dispose();
    }
  });
}

export class ModOverlays {
  readonly group = new THREE.Group();
  readonly registry: ModFeatureRegistry;
  private readonly opts: ModOverlaysOptions;
  private visible: boolean;
  private playActive = false;
  private showSystemMarkers: boolean;
  private triggerState: ModTriggerSimState = {
    power: true,
    alert: false,
    ftl: false,
    gear: false,
    seat: false,
    dmg: false,
  };
  private readonly showFallbackParts = new Set<number>();
  private readonly animatedParts: AnimatedPartEntry[] = [];
  private readonly animatedRigNodes: AnimatedRigNode[] = [];
  private readonly animatedSkeletalRigs: AnimatedSkeletalRig[] = [];
  private readonly skinScratch = new Float32Array(MAX_OSMM_JOINTS * 12);
  private readonly osmmGeoCache = new Map<string, CachedOsmmEntry>();
  private readonly osmaClipCache = new Map<string, OsmaClipData | null>();
  private readonly rigTextureCache = new Map<string, CachedTextureEntry>();
  private readonly sharedRigTextures = new Set<THREE.Texture>();
  private lastScene: ShipScene | null = null;
  private lastSelectedIds: readonly number[] = [];
  private readonly offRegistry: () => void;
  private disposed = false;

  constructor(opts: ModOverlaysOptions) {
    this.opts = opts;
    this.registry = opts.registry;
    this.visible = opts.visible ?? true;
    this.showSystemMarkers = opts.showSystemMarkers ?? false;
    this.group.name = 'mod-overlays';
    this.group.visible = this.visible;
    this.offRegistry = this.registry.onChange(() => {
      if (this.lastScene) this.update(this.lastScene, this.lastSelectedIds);
      this.opts.invalidate?.();
    });
  }

  setVisible(on: boolean): void {
    if (this.visible === on) return;
    this.visible = on;
    this.group.visible = on;
    this.opts.invalidate?.();
  }

  isVisible(): boolean {
    return this.visible;
  }

  setPlayActive(on: boolean): void {
    if (this.playActive === on) return;
    this.playActive = on;
    if (!on) {
      // Reset live preview transforms back to resting identity.
      for (const entry of this.animatedParts) {
        entry.weight = 0;
        entry.phase = 0;
        entry.proxyGroup.matrix.identity();
        entry.proxyGroup.matrixWorldNeedsUpdate = true;
      }
      for (const node of this.animatedRigNodes) {
        node.weight = 0;
        node.phase = 0;
        node.pivotGroup.matrix.copy(node.baseMatrix);
        node.pivotGroup.matrixWorldNeedsUpdate = true;
      }
      for (const skel of this.animatedSkeletalRigs) {
        skel.track = createRigTrack();
        this.applySkeletalRestPose(skel);
      }
    }
    this.opts.invalidate?.();
  }

  isPlayActive(): boolean {
    return this.playActive;
  }

  setTriggerState(partial: Partial<ModTriggerSimState>): void {
    this.triggerState = { ...this.triggerState, ...partial };
    this.opts.invalidate?.();
  }

  getTriggerState(): ModTriggerSimState {
    return { ...this.triggerState };
  }

  setShowFallback(partId: number, show: boolean): void {
    const had = this.showFallbackParts.has(partId);
    if (had === show) return;
    if (show) this.showFallbackParts.add(partId);
    else this.showFallbackParts.delete(partId);
    if (this.lastScene) this.update(this.lastScene, this.lastSelectedIds);
    this.opts.invalidate?.();
  }

  isShowingFallback(partId: number): boolean {
    return this.showFallbackParts.has(partId);
  }

  setShowSystemMarkers(on: boolean): void {
    if (this.showSystemMarkers === on) return;
    this.showSystemMarkers = on;
    if (this.lastScene) this.update(this.lastScene, this.lastSelectedIds);
    this.opts.invalidate?.();
  }

  update(scene: ShipScene, selectedPartIds: readonly number[]): void {
    if (this.disposed) return;
    this.lastScene = scene;
    this.lastSelectedIds = [...selectedPartIds];
    this.clearChildren();

    const design = this.opts.getDesign?.() ?? null;
    if (!design) return;

    const selected = new Set(selectedPartIds);
    const rows: readonly PartRow[] = partRows(design);

    for (const row of rows) {
      if (!row.group) continue;
      const parsed = parseGroupTags(row.group, this.registry);
      const gizmos = describeModOverlayGizmos(parsed, this.registry);
      if (gizmos.length === 0) continue;

      const box = scene.boxOf([row.id]);
      if (!box) continue;
      const center = new THREE.Vector3(
        (box.min[0] + box.max[0]) * 0.5,
        (box.min[1] + box.max[1]) * 0.5,
        (box.min[2] + box.max[2]) * 0.5,
      );
      const isSelected = selected.has(row.id);

      for (const g of gizmos) {
        if (g.source === 'system-marker') {
          if (!this.showSystemMarkers) continue;
          const pin = makePinGroup(g.color, g.label);
          pin.position.copy(center);
          pin.userData = { partId: row.id, gizmoKind: 'pin', systemKey: g.systemKey };
          this.group.add(pin);
          continue;
        }

        if (g.source === 'display' && parsed.display) {
          this.addDisplayOverlay(design, row.id, box, g);
        } else if (g.source === 'anim' && parsed.anim) {
          this.addMotionOverlay(row.id, box, parsed.anim, g.color);
        } else if (g.source === 'light' && parsed.light) {
          this.addLightOverlay(row.id, center, parsed.light.rangeFt, g.color, parsed.light.coneDeg, isSelected);
        } else if (g.source === 'model' && parsed.model) {
          this.addModelOverlay(row.id, box, center, parsed.model.pack, parsed.model.rigId, parsed.model.trigger);
        } else if (g.source === 'custom') {
          this.addCustomGizmoOverlay(row.id, center, box, g);
        }
      }
    }
  }

  tick(dtSeconds: number): boolean {
    if (this.disposed || !this.visible || !this.playActive) return false;
    const dt = Math.min(0.25, Math.max(0, dtSeconds));
    if (dt === 0) return false;

    let anyMoving = false;

    for (const entry of this.animatedParts) {
      const active = evalModTrigger(entry.trigger, this.triggerState);
      const { moving, op } = stepStatefulMotion(entry.anim, entry.trigger, active, dt, entry);
      if (moving) anyMoving = true;
      entry.proxyGroup.matrix.copy(buildPivotMatrix(entry.basePivot, op));
      entry.proxyGroup.matrixWorldNeedsUpdate = true;
    }

    for (const node of this.animatedRigNodes) {
      const active =
        evalModTrigger(node.rigTrigger, this.triggerState) &&
        evalModTrigger(node.nodeTrigger, this.triggerState);
      const { moving, op } = stepStatefulMotion(node.anim, node.nodeTrigger, active, dt, node);
      if (moving) anyMoving = true;
      node.pivotGroup.matrix.copy(node.baseMatrix).multiply(buildPivotMatrix(node.pivot, op));
      node.pivotGroup.matrixWorldNeedsUpdate = true;
    }

    for (const skel of this.animatedSkeletalRigs) {
      const rigActive = evalModTrigger(skel.rigTrigger, this.triggerState);
      const wasBegun = skel.track.hasBegun;
      const moving = stepRigTrack(
        skel.resolved.plays,
        skel.track,
        dt,
        rigActive,
        skel.rigTrigger !== 'always',
        (trig) => evalModTrigger(trig, this.triggerState),
      );
      if (moving || !wasBegun) {
        if (moving) anyMoving = true;
        this.applySkeletalTrackPose(skel);
      }
    }

    if (anyMoving) this.opts.invalidate?.();
    return anyMoving;
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.offRegistry();
    this.clearChildren();
    for (const entry of this.osmmGeoCache.values()) entry.geo.dispose();
    this.osmmGeoCache.clear();
    this.osmaClipCache.clear();
    for (const entry of this.rigTextureCache.values()) {
      entry.texture.dispose();
      entry.bitmap?.close();
    }
    this.rigTextureCache.clear();
    this.sharedRigTextures.clear();
    this.group.removeFromParent();
  }

  private clearChildren(): void {
    this.animatedParts.length = 0;
    this.animatedRigNodes.length = 0;
    this.animatedSkeletalRigs.length = 0;
    for (const child of [...this.group.children]) {
      disposeObjectTree(child, this.sharedRigTextures);
      this.group.remove(child);
    }
  }

  private addDisplayOverlay(
    design: api.Design,
    partId: number,
    box: { min: readonly [number, number, number]; max: readonly [number, number, number] },
    gizmo: ModOverlayGizmoDescriptor,
  ): void {
    const isHologram = gizmo.hologram === true;
    const m = inspectDisplayFace(design, partId, isHologram, box);
    const frameColor = !m.eligible || gizmo.missing ? VIEW_COLOURS.warning : gizmo.color;

    const hw = m.width * 0.5;
    const hh = m.height * 0.5;
    const lift = 0.03;
    const base = m.center.clone().addScaledVector(m.normal, lift);
    const c0 = base.clone().addScaledVector(m.tangent, -hw).addScaledVector(m.up, -hh);
    const c1 = base.clone().addScaledVector(m.tangent, hw).addScaledVector(m.up, -hh);
    const c2 = base.clone().addScaledVector(m.tangent, hw).addScaledVector(m.up, hh);
    const c3 = base.clone().addScaledVector(m.tangent, -hw).addScaledVector(m.up, hh);

    const pos: number[] = [
      c0.x, c0.y, c0.z, c1.x, c1.y, c1.z,
      c1.x, c1.y, c1.z, c2.x, c2.y, c2.z,
      c2.x, c2.y, c2.z, c3.x, c3.y, c3.z,
      c3.x, c3.y, c3.z, c0.x, c0.y, c0.z,
    ];
    // "UP" arrow centered on face.
    const arrowHalf = Math.max(0.25, m.height * DISPLAY_UP_OFFSET_RATIO);
    const aFrom = base.clone().addScaledVector(m.up, -arrowHalf * 0.6);
    const aTo = base.clone().addScaledVector(m.up, arrowHalf);
    pushArrowLines(pos, aFrom, aTo, Math.max(0.18, arrowHalf * 0.35));

    // Hologram projection volume wireframe extending upward.
    if (isHologram) {
      const projH = Math.max(1.5, Math.max(m.width, m.height) * 0.9);
      const t0 = c0.clone().addScaledVector(m.normal, projH);
      const t1 = c1.clone().addScaledVector(m.normal, projH);
      const t2 = c2.clone().addScaledVector(m.normal, projH);
      const t3 = c3.clone().addScaledVector(m.normal, projH);
      pos.push(
        t0.x, t0.y, t0.z, t1.x, t1.y, t1.z,
        t1.x, t1.y, t1.z, t2.x, t2.y, t2.z,
        t2.x, t2.y, t2.z, t3.x, t3.y, t3.z,
        t3.x, t3.y, t3.z, t0.x, t0.y, t0.z,
        c0.x, c0.y, c0.z, t0.x, t0.y, t0.z,
        c1.x, c1.y, c1.z, t1.x, t1.y, t1.z,
        c2.x, c2.y, c2.z, t2.x, t2.y, t2.z,
        c3.x, c3.y, c3.z, t3.x, t3.y, t3.z,
      );
    }

    const lines = makeLineSegments(pos, frameColor, { dashed: !m.eligible || gizmo.missing });
    lines.userData = { partId, gizmoKind: gizmo.kind };
    this.group.add(lines);
  }

  private addMotionOverlay(
    partId: number,
    box: { min: readonly [number, number, number]; max: readonly [number, number, number] },
    anim: ParsedAnimTag,
    colorHex: number,
  ): void {
    const pivotArr = computeModPivot(box.min, box.max, anim.axis, anim.pivot);
    const pivotVec = new THREE.Vector3(...pivotArr);
    const span = Math.max(
      1.0,
      box.max[0] - box.min[0],
      box.max[1] - box.min[1],
      box.max[2] - box.min[2],
    );
    const dir = axisUnitVector(anim.axis);

    const g = new THREE.Group();
    g.userData = { partId, gizmoKind: 'motion' };

    // Pivot sphere marker.
    const pivotMesh = new THREE.Mesh(
      new THREE.SphereGeometry(Math.max(0.14, span * 0.06), 12, 8),
      new THREE.MeshBasicMaterial({ color: makeColor(colorHex), depthTest: false, transparent: true, opacity: 0.92 }),
    );
    pivotMesh.position.copy(pivotVec);
    pivotMesh.renderOrder = 3;
    g.add(pivotMesh);

    // Axis arrow + swing arc / travel arrow.
    const pos: number[] = [];
    const arrowLen = Math.max(1.2, span * 0.75);
    pushArrowLines(pos, pivotVec, pivotVec.clone().addScaledVector(dir, arrowLen), Math.max(0.22, arrowLen * 0.2));

    if (anim.motion === 'spin') {
      pushArcLines(pos, pivotVec, anim.axis, Math.max(0.8, span * 0.5), 0, Math.PI * 1.85, 28);
    } else if (anim.motion === 'hinge') {
      const halfRad = Math.min(180, anim.rangeTenths * 0.1) * DEG_TO_RAD;
      pushArcLines(pos, pivotVec, anim.axis, Math.max(0.8, span * 0.55), -halfRad, halfRad, 20);
    } else if (anim.motion === 'slide' || anim.motion === 'bob') {
      const travel = Math.max(0.3, anim.rangeTenths * 0.1);
      pushArrowLines(pos, pivotVec, pivotVec.clone().addScaledVector(dir, travel), Math.max(0.18, travel * 0.25));
      pushArrowLines(pos, pivotVec, pivotVec.clone().addScaledVector(dir, -travel), Math.max(0.18, travel * 0.25));
    } else if (anim.motion === 'pulse') {
      const pad = Math.max(0.15, span * anim.rangeTenths * 0.001);
      pushBoxLines(
        pos,
        [box.min[0] - pad, box.min[1] - pad, box.min[2] - pad],
        [box.max[0] + pad, box.max[1] + pad, box.max[2] + pad],
      );
    }
    g.add(makeLineSegments(pos, colorHex));

    // Animated wireframe proxy so Play mode shows live motion around the pivot cleanly.
    const proxyGroup = new THREE.Group();
    proxyGroup.matrixAutoUpdate = false;
    const proxyPos: number[] = [];
    pushBoxLines(proxyPos, box.min, box.max);
    proxyGroup.add(makeLineSegments(proxyPos, VIEW_COLOURS.outlineActive, { dashed: true, opacity: 0.7 }));
    g.add(proxyGroup);

    this.animatedParts.push({
      partId,
      proxyGroup,
      basePivot: pivotArr,
      anim,
      trigger: anim.trigger,
      weight: 0,
      phase: 0,
    });

    this.group.add(g);
  }

  private addLightOverlay(
    partId: number,
    center: THREE.Vector3,
    rangeFt: number,
    colorHex: number,
    coneDeg: number | null,
    selected: boolean,
  ): void {
    const g = new THREE.Group();
    g.position.copy(center);
    g.userData = { partId, gizmoKind: 'light' };

    // Light bulb/emitter glyph (always visible).
    const glyph = new THREE.Mesh(
      new THREE.OctahedronGeometry(0.32, 0),
      new THREE.MeshBasicMaterial({ color: makeColor(colorHex), depthTest: false, transparent: true, opacity: 0.95 }),
    );
    glyph.renderOrder = 3;
    g.add(glyph);

    // Tinted range sphere or spotlight cone when selected.
    if (selected) {
      if (coneDeg !== null) {
        g.add(makeWireCone(rangeFt, coneDeg, colorHex, 0.35));
      } else {
        g.add(makeWireSphere(rangeFt, colorHex, 0.28));
      }
    }
    this.group.add(g);
  }

  private addModelOverlay(
    partId: number,
    box: { min: readonly [number, number, number]; max: readonly [number, number, number] },
    center: THREE.Vector3,
    packId: string,
    rigId: string,
    trigger: ModTriggerValue,
  ): void {
    const rig = this.registry.getModelRigs().find((r) => r.packId === packId && r.rigId === rigId);
    const forceFallback = this.showFallbackParts.has(partId);

    if (!rig || forceFallback) {
      const pos: number[] = [];
      pushBoxLines(pos, box.min, box.max);
      const boxLines = makeLineSegments(pos, rig ? VIEW_COLOURS.game.hullVoid : VIEW_COLOURS.marker, {
        dashed: true,
        opacity: 0.9,
      });
      boxLines.userData = { partId, gizmoKind: 'model', missing: !rig, fallback: forceFallback };
      this.group.add(boxLines);

      if (!rig) {
        const label = makeLabelSprite(`Missing pack: ${packId}`, VIEW_COLOURS.marker);
        if (label) {
          label.position.set(center.x, box.max[1] * 0.5 + center.y * 0.5, box.max[2] + 0.9);
          label.userData = { partId, gizmoKind: 'model' };
          this.group.add(label);
        }
      }
      return;
    }

    const rigGroup = new THREE.Group();
    rigGroup.position.copy(center);
    rigGroup.userData = { partId, gizmoKind: 'model', packId, rigId };

    const nodeGroups = new Map<string, THREE.Group>();
    const nodeV2Meshes: (OsmmV2MeshData | null)[] = new Array(rig.rig.nodes.length).fill(null);
    const skeletalNodes: AnimatedSkeletalNode[] = [];
    let anyMeshLoaded = false;

    for (let nodeIndex = 0; nodeIndex < rig.rig.nodes.length; nodeIndex++) {
      const node = rig.rig.nodes[nodeIndex]!;
      const offsetGroup = new THREE.Group();
      const ox = node.offset?.[0] ?? 0;
      const oy = node.offset?.[1] ?? 0;
      const oz = node.offset?.[2] ?? 0;
      offsetGroup.position.set(ox, oy, oz);

      const pivotGroup = new THREE.Group();
      pivotGroup.matrixAutoUpdate = false;
      const baseMatrix = new THREE.Matrix4();
      pivotGroup.matrix.copy(baseMatrix);
      offsetGroup.add(pivotGroup);

      let meshBoundsMin: readonly [number, number, number] = [0, 0, 0];
      let meshBoundsMax: readonly [number, number, number] = [0, 0, 0];

      if (node.mesh && rig.meshes?.[node.mesh]) {
        const cachedGeo = this.getOrCreateOsmmGeometry(packId, rigId, node.mesh, rig.meshes[node.mesh]!);
        if (cachedGeo) {
          anyMeshLoaded = true;
          meshBoundsMin = cachedGeo.boundsMin;
          meshBoundsMax = cachedGeo.boundsMax;

          const fallbackTexFile =
            cachedGeo.version === 2 && !node.texture && /\.osmm$/i.test(node.mesh)
              ? node.mesh.replace(/\.osmm$/i, '.png')
              : undefined;
          const texFile = node.texture ?? fallbackTexFile;
          const tex = texFile ? this.getOrCreateRigTexture(packId, texFile, rig) : null;
          const emissive = Math.max(0, Math.min(4, node.emissive ?? 0));
          const mat = new THREE.MeshBasicMaterial({
            color: tex ? makeColor(VIEW_COLOURS.textureTint) : makeColor(VIEW_COLOURS.game.hullVoid),
            map: tex,
            side: node.double_sided ? THREE.DoubleSide : THREE.FrontSide,
            transparent: emissive > 0.5,
            opacity: emissive > 0.5 ? 0.92 : 1.0,
          });
          if (cachedGeo.version === 2 && cachedGeo.rigData) {
            nodeV2Meshes[nodeIndex] = cachedGeo.rigData;
            const posBuf = cachedGeo.rigData.positions.slice();
            const nrmBuf = cachedGeo.rigData.normals.slice();
            const posAttr = new THREE.BufferAttribute(posBuf, 3);
            const nrmAttr = new THREE.BufferAttribute(nrmBuf, 3);
            const skelGeo = new THREE.BufferGeometry();
            skelGeo.setAttribute('position', posAttr);
            skelGeo.setAttribute('normal', nrmAttr);
            skelGeo.setAttribute('uv', new THREE.BufferAttribute(cachedGeo.rigData.uvs, 2));
            skelGeo.setIndex(new THREE.BufferAttribute(cachedGeo.rigData.indices, 1));
            const mesh = new THREE.Mesh(skelGeo, mat);
            pivotGroup.add(mesh);
            skeletalNodes.push({
              nodeIndex,
              rigData: cachedGeo.rigData,
              posAttr,
              nrmAttr,
              posBuf,
              nrmBuf,
            });
          } else {
            const mesh = new THREE.Mesh(cachedGeo.geo, mat);
            mesh.userData = { sharedOsmmGeo: true };
            pivotGroup.add(mesh);
          }
        }
      }

      if (node.motion && node.motion.kind !== 'none') {
        const axis = node.motion.axis ?? 'z';
        const pivotKind = node.pivot ?? 'c';
        const nodePivot = computeModPivot(meshBoundsMin, meshBoundsMax, axis, pivotKind);
        this.animatedRigNodes.push({
          pivotGroup,
          baseMatrix,
          pivot: nodePivot,
          anim: {
            motion: node.motion.kind,
            axis,
            speedTenths: Math.round((node.motion.speed ?? 1) * 10),
            rangeTenths: Math.round((node.motion.range ?? 1) * 10),
          },
          rigTrigger: trigger,
          nodeTrigger: node.motion.trigger ?? 'always',
          weight: 0,
          phase: 0,
        });
      }

      const parentGroup = node.parent ? nodeGroups.get(node.parent) : undefined;
      if (parentGroup) parentGroup.add(offsetGroup);
      else rigGroup.add(offsetGroup);
      nodeGroups.set(node.name, pivotGroup);
    }

    if (skeletalNodes.length > 0) {
      const parsedClips = new Map<string, OsmaClipData>();
      if (rig.clips) {
        for (const [clipFile, bytes] of Object.entries(rig.clips)) {
          const parsed = this.getOrParseOsmaClip(packId, clipFile, bytes);
          if (parsed) parsedClips.set(clipFile, parsed);
        }
      }
      const resolved = resolveRigPlayback(rig.rig, nodeV2Meshes, parsedClips);
      const skel: AnimatedSkeletalRig = {
        resolved,
        rigTrigger: trigger,
        nodes: skeletalNodes,
        track: createRigTrack(),
      };
      this.applySkeletalRestPose(skel);
      this.animatedSkeletalRigs.push(skel);
    }

    if (!anyMeshLoaded) {
      const pos: number[] = [];
      pushBoxLines(pos, [box.min[0] - center.x, box.min[1] - center.y, box.min[2] - center.z], [
        box.max[0] - center.x,
        box.max[1] - center.y,
        box.max[2] - center.z,
      ]);
      rigGroup.add(makeLineSegments(pos, VIEW_COLOURS.game.hullVoid, { dashed: true }));
    }

    this.group.add(rigGroup);
  }

  private addCustomGizmoOverlay(
    partId: number,
    center: THREE.Vector3,
    box: { min: readonly [number, number, number]; max: readonly [number, number, number] },
    gizmo: ModOverlayGizmoDescriptor,
  ): void {
    const g = new THREE.Group();
    g.userData = { partId, gizmoKind: gizmo.kind };

    switch (gizmo.kind) {
      case 'sphere':
        g.position.copy(center);
        g.add(makeWireSphere(gizmo.rangeFt ?? DEFAULT_GIZMO_RANGE_FT, gizmo.color, 0.45));
        break;
      case 'cone':
        g.position.copy(center);
        g.add(makeWireCone(gizmo.rangeFt ?? DEFAULT_GIZMO_RANGE_FT, gizmo.coneDeg ?? DEFAULT_CONE_ANGLE_DEG, gizmo.color, 0.5));
        break;
      case 'pin':
        g.position.copy(center);
        g.add(makePinGroup(gizmo.color, gizmo.label));
        break;
      case 'box': {
        const [sx, sy, sz] = gizmo.sizeFt ?? [
          Math.max(0.5, box.max[0] - box.min[0]),
          Math.max(0.5, box.max[1] - box.min[1]),
          Math.max(0.5, box.max[2] - box.min[2]),
        ];
        const pos: number[] = [];
        pushBoxLines(
          pos,
          [center.x - sx * 0.5, center.y - sy * 0.5, center.z - sz * 0.5],
          [center.x + sx * 0.5, center.y + sy * 0.5, center.z + sz * 0.5],
        );
        g.add(makeLineSegments(pos, gizmo.color));
        break;
      }
      default: {
        const pos: number[] = [];
        pushBoxLines(pos, box.min, box.max);
        g.add(makeLineSegments(pos, gizmo.color));
        break;
      }
    }
    this.group.add(g);
  }

  private applySkeletalRestPose(skel: AnimatedSkeletalRig): void {
    for (const node of skel.nodes) {
      evaluateCustomRigSkin(node.rigData, undefined, 0, undefined, 0, 0, this.skinScratch);
      skinRigGeometry(node.rigData, this.skinScratch, node.posBuf, node.nrmBuf);
      node.posAttr.needsUpdate = true;
      node.nrmAttr.needsUpdate = true;
    }
  }

  private applySkeletalTrackPose(skel: AnimatedSkeletalRig): void {
    for (const node of skel.nodes) {
      const sample = sampleRigTrackForNode(skel.resolved, node.nodeIndex, skel.track);
      evaluateCustomRigSkin(
        node.rigData,
        sample.clipA,
        sample.phaseA,
        sample.clipB,
        sample.phaseB,
        sample.blend,
        this.skinScratch,
      );
      skinRigGeometry(node.rigData, this.skinScratch, node.posBuf, node.nrmBuf);
      node.posAttr.needsUpdate = true;
      node.nrmAttr.needsUpdate = true;
    }
  }

  private getOrParseOsmaClip(packId: string, file: string, bytes: Uint8Array): OsmaClipData | null {
    const key = `${packId}:${file}`;
    if (this.osmaClipCache.has(key)) return this.osmaClipCache.get(key) ?? null;
    let parsed: OsmaClipData | null = null;
    try {
      parsed = parseOsma(bytes);
    } catch {
      parsed = null;
    }
    this.osmaClipCache.set(key, parsed);
    return parsed;
  }

  private getOrCreateOsmmGeometry(
    packId: string,
    rigId: string,
    file: string,
    bytes: Uint8Array,
  ): CachedOsmmEntry | null {
    const key = `${packId}:${rigId}:${file}`;
    const existing = this.osmmGeoCache.get(key);
    if (existing) return existing;

    let parsed: ReturnType<typeof parseOsmmAny>;
    try {
      parsed = parseOsmmAny(bytes);
    } catch {
      return null;
    }
    const geo = new THREE.BufferGeometry();
    geo.setAttribute('position', new THREE.BufferAttribute(parsed.positions, 3));
    geo.setAttribute('normal', new THREE.BufferAttribute(parsed.normals, 3));
    geo.setAttribute('uv', new THREE.BufferAttribute(parsed.uvs, 2));
    geo.setIndex(new THREE.BufferAttribute(parsed.indices, 1));
    const bounds = computeOsmmBounds(parsed.positions);
    const entry: CachedOsmmEntry =
      parsed.version === 2
        ? { version: 2, geo, boundsMin: bounds.min, boundsMax: bounds.max, rigData: parsed }
        : { version: 1, geo, boundsMin: bounds.min, boundsMax: bounds.max };
    this.osmmGeoCache.set(key, entry);
    return entry;
  }

  private getOrCreateRigTexture(
    packId: string,
    file: string,
    rig: RegisteredModelRig,
  ): THREE.Texture | null {
    const key = `${packId}:${file}`;
    const existing = this.rigTextureCache.get(key);
    if (existing) return existing.texture;

    const bytes = rig.textures?.[file];
    if (!bytes || typeof createImageBitmap !== 'function' || typeof Blob !== 'function') return null;

    const texture = new THREE.Texture();
    texture.flipY = false;
    texture.colorSpace = THREE.SRGBColorSpace;
    const entry: CachedTextureEntry = { texture, bitmap: null };
    this.rigTextureCache.set(key, entry);
    this.sharedRigTextures.add(texture);

    const blob = new Blob([bytes as Uint8Array<ArrayBuffer>], { type: 'image/png' });
    createImageBitmap(blob, { colorSpaceConversion: 'none', imageOrientation: 'flipY' }).then(
      (bmp) => {
        if (this.disposed || this.rigTextureCache.get(key) !== entry) {
          bmp.close();
          return;
        }
        entry.bitmap = bmp;
        texture.image = bmp;
        texture.needsUpdate = true;
        this.opts.invalidate?.();
      },
      () => undefined,
    );
    return texture;
  }
}

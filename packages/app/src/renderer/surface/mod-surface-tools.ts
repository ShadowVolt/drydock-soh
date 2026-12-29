// SPDX-License-Identifier: MIT
// Surface -> Detailing authoring tools for Wave 2 mods:
// - Make Mod Display: picker over all enabled code-mod displays and `displays` pack kinds from
//   ModFeatureRegistry (panels & holograms), live eligibility checks on the selected part/faces,
//   one-click "Flat Paint + Glow & Apply Display" (single undo step), and "Extract Face to Display Part"
//   for multi-face meshes via `api.extractFaceToPart`.
// - Make Mod Light: attaches `#osm1-light-...` to the selected part/lens, pre-filling the 6-hex RGB
//   color from the selected face's painted color.
//
// Zero literal hex colors: all UI chrome colors use theme tokens (`VIEW_COLOURS`, CSS variables).
import * as api from '@drydock-soh/core/api';
import {
  MOD_LIGHT_BEHAVIORS,
  type ModLightBehavior,
} from '../../shared/mods/protocol';
import type { SlotTool } from '../frame/tool-slot';
import {
  ModFeatureRegistry,
  type RegisteredDisplayKind,
} from '../mods/feature-registry';
import {
  MAX_MOD_GROUP_BYTES,
  parseGroupTags,
  removeBehaviorTag,
  upsertBehaviorTag,
  utf8ByteLength,
} from '../mods/tag-codec';
import { VIEW_COLOURS, css } from '../theme';
import { rowOf } from '../view/part-rows';
import { commitEditsOrReport, type WorkspaceContext } from '../workspaces';
import { button, colorField, note, refilled, row, selectField } from './sheets/mark-tool';

/** Matches `core-rs/rust/src/interior/display_tags.rs` eligibility thresholds. */
export const DISPLAY_FLAT_FT = 0.01;
export const DISPLAY_FILLS = 0.99;
export const DISPLAY_LEVEL_DEGREES = 2.0;

const HEX6_RE = /^[0-9a-fA-F]{6}$/;

type Vec3 = readonly [number, number, number];
type Rgb = readonly [number, number, number];

function rgbFromNumber(n: number): [number, number, number] {
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function rgbToHex6(rgb: Rgb): string {
  return rgb
    .map((c) => Math.max(0, Math.min(255, Math.round(c))).toString(16).padStart(2, '0'))
    .join('');
}

function hex6ToRgb(hex: string): [number, number, number] | null {
  const clean = hex.trim().replace(/^#/, '');
  if (!HEX6_RE.test(clean)) return null;
  const n = Number.parseInt(clean, 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function toQColor(rgb: Rgb): api.Colour {
  const s = (c: number): number => Math.max(0, Math.min(255, Math.round(c))) * 257;
  return { spec: 1, a: 65535, r: s(rgb[0]), g: s(rgb[1]), b: s(rgb[2]), pad: 0 };
}

function normalizeHex6(raw: string): string | null {
  const clean = raw.trim().replace(/^#/, '').toLowerCase();
  return HEX6_RE.test(clean) ? clean : null;
}

const DEFAULT_DISPLAY_RGB: Rgb = rgbFromNumber(VIEW_COLOURS.flatPart);
const DEFAULT_LIGHT_HEX = rgbToHex6(rgbFromNumber(VIEW_COLOURS.light));

// ------------------------------------------------------------------ face attribute & color reading

export interface DecodedFaceAttrInfo {
  readonly colorTheme: number | null;
  readonly texIndex: number | null;
  readonly opacity: number | null;
  readonly paintRgb: [number, number, number] | null;
  readonly paintHex: string | null;
  readonly reflectivity: number | null;
  readonly selfIllumination: number | null;
  readonly shine: number | null;
  readonly surfaceEffect: number | null;
}

/**
 * Decodes big-endian `AuScFace` attribute bytes matching `core-rs/rust/src/format/geometry.rs`.
 * Safely handles truncated or empty buffers without throwing.
 */
export function decodeFaceAttrInfo(attr: Uint8Array | undefined): DecodedFaceAttrInfo {
  const empty: DecodedFaceAttrInfo = {
    colorTheme: null,
    texIndex: null,
    opacity: null,
    paintRgb: null,
    paintHex: null,
    reflectivity: null,
    selfIllumination: null,
    shine: null,
    surfaceEffect: null,
  };
  if (!attr || attr.byteLength < 1) return empty;
  const view = new DataView(attr.buffer, attr.byteOffset, attr.byteLength);
  const has = view.getUint8(0);
  let off = 1;
  const need = (n: number): boolean => off + n <= attr.byteLength;

  let colorTheme: number | null = null;
  let texIndex: number | null = null;
  let opacity: number | null = null;
  let paintRgb: [number, number, number] | null = null;
  let paintHex: string | null = null;
  let reflectivity: number | null = null;
  let selfIllumination: number | null = null;
  let shine: number | null = null;
  let surfaceEffect: number | null = null;

  if (has & 0x01) {
    if (!need(1)) return empty;
    colorTheme = view.getUint8(off);
    off += 1;
  }
  if (has & 0x02) {
    if (!need(1)) return empty;
    texIndex = view.getUint8(off);
    off += 1;
  }
  if (has & 0x04) {
    if (!need(4)) return empty;
    opacity = view.getFloat32(off, false);
    off += 4;
  }
  if (has & 0x08) {
    if (!need(11)) return empty;
    const spec = view.getInt8(off);
    const r = Math.round(view.getUint16(off + 3, false) / 257);
    const g = Math.round(view.getUint16(off + 5, false) / 257);
    const b = Math.round(view.getUint16(off + 7, false) / 257);
    off += 11;
    if (spec !== 0) {
      paintRgb = [r, g, b];
      paintHex = rgbToHex6(paintRgb);
    }
  }
  if (has & 0x10) {
    if (!need(4)) return empty;
    reflectivity = view.getFloat32(off, false);
    off += 4;
  }
  if (has & 0x20) {
    if (!need(4)) return empty;
    selfIllumination = view.getFloat32(off, false);
    off += 4;
  }
  if (has & 0x40) {
    if (!need(4)) return empty;
    shine = view.getFloat32(off, false);
    off += 4;
  }
  if (has & 0x80) {
    if (!need(1)) return empty;
    surfaceEffect = view.getUint8(off);
    off += 1;
  }

  return {
    colorTheme,
    texIndex,
    opacity,
    paintRgb,
    paintHex,
    reflectivity,
    selfIllumination,
    shine,
    surfaceEffect,
  };
}

function hasVertexGlow(face: api.Face): boolean {
  for (const tri of face.tris) {
    for (const v of tri) {
      const extra = (v as { extra?: Uint8Array }).extra;
      if (extra && extra.byteLength > 0 && (extra[0]! & 0x10) !== 0) {
        return true;
      }
    }
  }
  return false;
}

/**
 * Extracts a lowercase 6-hex RGB color string (without leading hash) from the selected face's
 * painted color on part `partId`. Returns `null` when the part/face has no painted color.
 */
export function extractFaceColorHex(
  d: api.Design,
  _c: api.Companion,
  partId: number,
  faceIndex: number | null = null,
): string | null {
  let part: api.Part | null = null;
  try {
    part = api.getPart(d, partId);
  } catch {
    return null;
  }
  if (!part) return null;
  const faces = part.faces;
  if (faces && faces.length > 0) {
    if (faceIndex !== null && faceIndex >= 0 && faceIndex < faces.length) {
      return decodeFaceAttrInfo(faces[faceIndex]!.attr).paintHex;
    }
    for (const face of faces) {
      const hex = decodeFaceAttrInfo(face.attr).paintHex;
      if (hex) return hex;
    }
  }
  // Check lens QColor suffix fallback (spec byte + a, r, g, b u16 BE at start of suffix).
  const s = part.suffix;
  if (s && s.length >= 11 && s[0] === 1) {
    return rgbToHex6([s[3]!, s[5]!, s[7]!]);
  }
  return null;
}

// ------------------------------------------------------------------ pure eligibility checks

export interface SurfaceDisplayEligibilityInput {
  readonly isMesh: boolean;
  readonly faceCount: number;
  readonly selectedFaceCount: number;
  readonly flat: boolean;
  readonly singleQuad: boolean;
  readonly rectangular: boolean;
  readonly painted: boolean;
  readonly glow: boolean;
  readonly level: boolean;
  readonly hologram: boolean;
  readonly up?: boolean;
}

export interface SurfaceDisplayEligibilityResult {
  readonly eligible: boolean;
  readonly reasons: readonly string[];
  readonly glowHint: boolean;
  readonly canExtractFace: boolean;
  readonly faceCount: number;
  readonly isMesh: boolean;
  readonly flat: boolean;
  readonly singleQuad: boolean;
  readonly rectangular: boolean;
  readonly painted: boolean;
  readonly glow: boolean;
  readonly level: boolean;
}

/**
 * Pure eligibility evaluation for attaching a mod display tag to the selected part or face(s).
 */
export function checkSurfaceDisplayEligibility(
  input: SurfaceDisplayEligibilityInput,
): SurfaceDisplayEligibilityResult {
  const reasons: string[] = [];
  if (!input.isMesh) {
    reasons.push('Part must be a Mesh (extract or convert it to a Mesh first).');
  }
  if (!input.flat) {
    reasons.push('Selected surface is not flat planar (within 0.01 ft).');
  }
  if (!input.rectangular) {
    reasons.push('Selected surface does not fill a rectangular quad outline (99% fill).');
  }
  if (!input.painted) {
    reasons.push('Selected face is unpainted or fully transparent.');
  }
  if ((input.hologram || input.up) && !input.level) {
    reasons.push(
      input.hologram
        ? 'Hologram face must lie level facing +Z (within 2 degrees).'
        : 'Display set to Rise Up must lie level facing +Z (within 2 degrees).',
    );
  }
  const canExtractFace = input.isMesh && input.faceCount > 1 && input.selectedFaceCount > 0;
  return {
    eligible: reasons.length === 0,
    reasons,
    glowHint: !input.glow,
    canExtractFace,
    faceCount: input.faceCount,
    isMesh: input.isMesh,
    flat: input.flat,
    singleQuad: input.singleQuad,
    rectangular: input.rectangular,
    painted: input.painted,
    glow: input.glow,
    level: input.level,
  };
}

// ------------------------------------------------------------------ geometry math for live inspection

function vSub(a: Vec3, b: Vec3): Vec3 {
  return [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
}
function vAdd(a: Vec3, b: Vec3): Vec3 {
  return [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
}
function vScale(a: Vec3, s: number): Vec3 {
  return [a[0] * s, a[1] * s, a[2] * s];
}
function vDot(a: Vec3, b: Vec3): number {
  return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}
function vCross(a: Vec3, b: Vec3): Vec3 {
  return [
    a[1] * b[2] - a[2] * b[1],
    a[2] * b[0] - a[0] * b[2],
    a[0] * b[1] - a[1] * b[0],
  ];
}
function vLen(a: Vec3): number {
  return Math.hypot(a[0], a[1], a[2]);
}

function axesIn(n: Vec3): readonly [Vec3, Vec3] {
  const abs = [Math.abs(n[0]), Math.abs(n[1]), Math.abs(n[2])];
  const least = abs[0]! <= abs[1]! && abs[0]! <= abs[2]! ? 0 : abs[1]! <= abs[2]! ? 1 : 2;
  const e: [number, number, number] = [0, 0, 0];
  e[least] = 1;
  const aRaw = vCross(e, n);
  const a = vScale(aRaw, 1 / (vLen(aRaw) || 1));
  const b = vCross(n, a);
  return [a, b];
}

function convexHull2D(pts: readonly (readonly [number, number])[]): [number, number][] {
  const sorted = [...pts].sort((p, q) => p[0] - q[0] || p[1] - q[1]);
  if (sorted.length <= 2) return sorted.map((p) => [p[0], p[1]]);
  const cross2 = (o: readonly [number, number], a: readonly [number, number], b: readonly [number, number]): number =>
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
  const lower: [number, number][] = [];
  for (const p of sorted) {
    while (lower.length >= 2 && cross2(lower[lower.length - 2]!, lower[lower.length - 1]!, p) <= 0) {
      lower.pop();
    }
    lower.push([p[0], p[1]]);
  }
  const upper: [number, number][] = [];
  for (let i = sorted.length - 1; i >= 0; i--) {
    const p = sorted[i]!;
    while (upper.length >= 2 && cross2(upper[upper.length - 2]!, upper[upper.length - 1]!, p) <= 0) {
      upper.pop();
    }
    upper.push([p[0], p[1]]);
  }
  lower.pop();
  upper.pop();
  return [...lower, ...upper];
}

/**
 * Inspects a real part in `d` (either all faces or a specific selected subset of face indices)
 * and evaluates display eligibility matching `core-rs` `display_tags.rs`.
 */
export function inspectSelectedDisplayPart(
  d: api.Design,
  _c: api.Companion,
  partId: number,
  selectedFaces: readonly number[] | 'all' | null,
  opts: { readonly hologram?: boolean; readonly up?: boolean } = {},
): SurfaceDisplayEligibilityResult {
  let part: api.Part | null = null;
  try {
    part = api.getPart(d, partId);
  } catch {
    part = null;
  }
  if (!part) {
    return checkSurfaceDisplayEligibility({
      isMesh: false,
      faceCount: 0,
      selectedFaceCount: 0,
      flat: false,
      singleQuad: false,
      rectangular: false,
      painted: false,
      glow: false,
      level: false,
      hologram: Boolean(opts.hologram),
      up: opts.up,
    });
  }

  const isMesh = part.type === api.PART_TYPES.Mesh;
  const allFaces = part.faces ?? [];
  const faceCount = allFaces.length;
  const activeIndices =
    selectedFaces === null || selectedFaces === 'all'
      ? allFaces.map((_, i) => i)
      : selectedFaces.filter((i) => i >= 0 && i < faceCount);
  const activeFaces = activeIndices.map((i) => allFaces[i]!);

  const tris: { at: [Vec3, Vec3, Vec3]; front: Vec3 }[] = [];
  let painted = activeFaces.length > 0;
  let glow = activeFaces.length > 0;

  for (const f of activeFaces) {
    const info = decodeFaceAttrInfo(f.attr);
    const opaque = info.opacity === null || info.opacity > 0;
    if (opaque && info.paintRgb === null) painted = false;
    const faceHasGlow = (info.selfIllumination !== null && info.selfIllumination > 0) || hasVertexGlow(f);
    if (opaque && !faceHasGlow) glow = false;
    if (!opaque) continue;

    for (const tri of f.tris) {
      if (tri.length < 3) continue;
      const a = tri[0]!.pos as Vec3;
      const b = tri[1]!.pos as Vec3;
      const c = tri[2]!.pos as Vec3;
      const front = vCross(vSub(c, a), vSub(b, a));
      const area2 = vLen(front);
      if (area2 > 0 && Number.isFinite(area2)) {
        tris.push({ at: [a, b, c], front });
      }
    }
  }

  if (tris.length === 0) {
    return checkSurfaceDisplayEligibility({
      isMesh,
      faceCount,
      selectedFaceCount: activeFaces.length,
      flat: false,
      singleQuad: false,
      rectangular: false,
      painted: false,
      glow: false,
      level: false,
      hologram: Boolean(opts.hologram),
      up: opts.up,
    });
  }

  const twiceArea = tris.reduce((s, t) => s + vLen(t.front), 0);
  const sumFront = tris.reduce<Vec3>((s, t) => vAdd(s, t.front), [0, 0, 0]);
  const sumLen = vLen(sumFront);

  let flat = sumLen >= twiceArea * 0.5 && sumLen > 0;
  const front: Vec3 = sumLen > 0 ? vScale(sumFront, 1 / sumLen) : [0, 0, 1];
  const from = tris[0]!.at[0];
  let lo = Infinity;
  let hi = -Infinity;
  const corners: Vec3[] = [];
  for (const t of tris) {
    for (const p of t.at) {
      corners.push(p);
      const dist = vDot(vSub(p, from), front);
      if (dist < lo) lo = dist;
      if (dist > hi) hi = dist;
    }
  }
  if ((hi - lo) / 2 > DISPLAY_FLAT_FT) flat = false;
  if (tris.some((t) => vDot(t.front, front) < 0)) flat = false;

  // Check rectangularity via minimum bounding rectangle of projected convex hull.
  const [ax, bx] = axesIn(front);
  const hull = convexHull2D(
    corners.map((p) => {
      const rel = vSub(p, from);
      return [vDot(rel, ax), vDot(rel, bx)] as const;
    }),
  );
  let bestArea = Infinity;
  for (let i = 0; i < hull.length; i++) {
    const p = hull[i]!;
    const q = hull[(i + 1) % hull.length]!;
    const alongRaw = vAdd(vScale(ax, q[0] - p[0]), vScale(bx, q[1] - p[1]));
    const len = vLen(alongRaw);
    if (len <= 1e-6) continue;
    const along = vScale(alongRaw, 1 / len);
    const across = vCross(along, front);
    let x0 = Infinity;
    let x1 = -Infinity;
    let y0 = Infinity;
    let y1 = -Infinity;
    for (const hp of hull) {
      const worldPt = vAdd(vScale(ax, hp[0]), vScale(bx, hp[1]));
      const x = vDot(worldPt, along);
      const y = vDot(worldPt, across);
      if (x < x0) x0 = x;
      if (x > x1) x1 = x;
      if (y < y0) y0 = y;
      if (y > y1) y1 = y;
    }
    const rectArea = (x1 - x0) * (y1 - y0);
    if (rectArea < bestArea) bestArea = rectArea;
  }
  const rectangular = Number.isFinite(bestArea) && bestArea > 0 && twiceArea / 2 >= DISPLAY_FILLS * bestArea;
  const singleQuad = activeFaces.length === 1 && tris.length === 2 && rectangular;
  const levelZ = Math.cos((DISPLAY_LEVEL_DEGREES * Math.PI) / 180);
  const level = flat && front[2] >= levelZ;

  return checkSurfaceDisplayEligibility({
    isMesh,
    faceCount,
    selectedFaceCount: activeFaces.length,
    flat,
    singleQuad,
    rectangular,
    painted,
    glow,
    level,
    hologram: Boolean(opts.hologram),
    up: opts.up,
  });
}

// ------------------------------------------------------------------ pure edit-batch planners

export interface PlanModDisplayApplyOptions {
  readonly partId: number;
  readonly currentGroup: string;
  readonly kind: string;
  readonly pack?: string | null;
  readonly look?: number;
  readonly high?: boolean;
  readonly scale100?: number;
  readonly up?: boolean;
  /** Subset of face indices to paint & glow; defaults to `'all'`. */
  readonly faces?: readonly number[] | 'all';
  /** When true, prepends flat paint + glow edits into the same single-undo batch. */
  readonly flatPaintAndGlow?: boolean;
  /** Optional 6-hex RGB color for flat paint + glow; defaults to theme flatPart gray. */
  readonly colorHex?: string | null;
  readonly registry?: ModFeatureRegistry;
}

export type PlanModDisplayApplyResult =
  | {
      readonly ok: true;
      readonly edits: readonly api.Edit[];
      readonly nextGroup: string;
      readonly tag: string;
      readonly byteLength: number;
      readonly label: string;
    }
  | {
      readonly ok: false;
      readonly error: string;
      readonly byteLength: number;
    };

/**
 * Plans the atomic edit list (single undo step) for applying a mod display tag,
 * optionally including flat paint + full glow in the exact same transaction.
 */
export function planModDisplayApply(opts: PlanModDisplayApplyOptions): PlanModDisplayApplyResult {
  const upserted = upsertBehaviorTag(
    opts.currentGroup,
    'display',
    {
      kind: opts.kind,
      pack: opts.pack ?? null,
      look: opts.look,
      high: opts.high,
      scale100: opts.scale100,
      up: opts.up,
    },
    opts.registry,
  );
  if (!upserted.ok) {
    return { ok: false, error: upserted.error, byteLength: upserted.byteLength };
  }

  const parsed = parseGroupTags(upserted.group, opts.registry);
  const tag = parsed.display?.raw ?? upserted.group;
  const edits: api.Edit[] = [];

  if (opts.flatPaintAndGlow) {
    const rgb = (opts.colorHex ? hex6ToRgb(opts.colorHex) : null) ?? DEFAULT_DISPLAY_RGB;
    const targets: readonly api.UvSelection[] = [
      { part: opts.partId, faces: opts.faces ?? 'all', state: 'all' },
    ];
    edits.push(
      api.applyLook(targets, 'flat colour'),
      api.setFinish(targets, {
        paint: toQColor(rgb),
        colorTheme: null,
        selfIllumination: 1,
        opacity: 1,
      }),
      api.setCornerGlow(targets, [rgb[0], rgb[1], rgb[2]]),
    );
  }

  edits.push(api.setPartGroup(opts.partId, upserted.group));

  return {
    ok: true,
    edits,
    nextGroup: upserted.group,
    tag,
    byteLength: upserted.byteLength,
    label: opts.flatPaintAndGlow ? 'Flat Paint + Glow & Apply Mod Display' : 'Apply Mod Display',
  };
}

export interface PlanModLightApplyOptions {
  readonly partId: number;
  readonly currentGroup: string;
  readonly hexRgb: string;
  readonly rangeFt?: number;
  readonly behavior?: ModLightBehavior;
  readonly coneDeg?: number | null;
  readonly registry?: ModFeatureRegistry;
}

export type PlanModLightApplyResult =
  | {
      readonly ok: true;
      readonly edits: readonly api.Edit[];
      readonly nextGroup: string;
      readonly tag: string;
      readonly byteLength: number;
      readonly label: string;
    }
  | {
      readonly ok: false;
      readonly error: string;
      readonly byteLength: number;
    };

/**
 * Plans the atomic edit list (single undo step) for attaching or updating `#osm1-light-...`.
 */
export function planModLightApply(opts: PlanModLightApplyOptions): PlanModLightApplyResult {
  const hex = normalizeHex6(opts.hexRgb);
  if (!hex) {
    return {
      ok: false,
      error: 'Light color must be a 6-digit hex RGB value.',
      byteLength: utf8ByteLength(opts.currentGroup),
    };
  }
  const upserted = upsertBehaviorTag(
    opts.currentGroup,
    'light',
    {
      hexRgb: hex,
      rangeFt: opts.rangeFt,
      behavior: opts.behavior,
      coneDeg: opts.coneDeg,
    },
    opts.registry,
  );
  if (!upserted.ok) {
    return { ok: false, error: upserted.error, byteLength: upserted.byteLength };
  }
  const parsed = parseGroupTags(upserted.group, opts.registry);
  return {
    ok: true,
    edits: [api.setPartGroup(opts.partId, upserted.group)],
    nextGroup: upserted.group,
    tag: parsed.light?.raw ?? upserted.group,
    byteLength: upserted.byteLength,
    label: 'Make Mod Light',
  };
}

/**
 * Plans extracting the selected face(s) of a multi-face mesh into a standalone Mesh part
 * ready for a mod display tag.
 */
export function planExtractFaceToDisplay(opts: {
  readonly partId: number;
  readonly faces: readonly number[];
  readonly state?: number;
}): api.Edit {
  return api.extractFaceToPart(
    opts.partId,
    opts.faces,
    'Mesh',
    opts.state !== undefined ? { state: opts.state } : undefined,
  );
}

// ------------------------------------------------------------------ shared tool helpers

function displayKeyOf(kind: RegisteredDisplayKind): string {
  return kind.packId ? `${kind.packId}:${kind.kind}` : kind.kind;
}

function selectedTarget(
  ctx: WorkspaceContext,
  facesFn: () => readonly api.UvSelection[],
): { partId: number; faceIndices: number[] | 'all' | null; primaryFace: number | null } | null {
  const partId = ctx.selection.ids[0];
  if (partId === undefined) return null;
  const sel = facesFn().find((f) => f.part === partId);
  if (!sel || !sel.faces || sel.faces === 'all') {
    return { partId, faceIndices: 'all', primaryFace: null };
  }
  const arr = [...sel.faces];
  return { partId, faceIndices: arr, primaryFace: arr.length > 0 ? arr[0]! : null };
}

function makeCheckLine(ok: boolean, text: string): HTMLElement {
  const line = note(`${ok ? '✓' : '⚠'} ${text}`);
  line.dataset.eligible = String(ok);
  return line;
}

function numberInput(
  field: string,
  value: number,
  min: number,
  max: number,
  onChange: (n: number) => void,
): HTMLInputElement {
  const inp = document.createElement('input');
  inp.type = 'number';
  inp.dataset.field = field;
  inp.min = String(min);
  inp.max = String(max);
  inp.value = String(value);
  inp.addEventListener('change', () => {
    const n = Number(inp.value);
    if (Number.isFinite(n)) onChange(Math.max(min, Math.min(max, Math.round(n))));
  });
  return inp;
}

function checkBox(field: string, checked: boolean, onChange: (v: boolean) => void): HTMLInputElement {
  const inp = document.createElement('input');
  inp.type = 'checkbox';
  inp.dataset.field = field;
  inp.checked = checked;
  inp.addEventListener('change', () => onChange(inp.checked));
  return inp;
}

// ------------------------------------------------------------------ ModDisplayTool

export interface ModSurfaceToolOptions {
  readonly registry?: ModFeatureRegistry;
}

/**
 * Surface -> Detailing tool slot for **Make Mod Display**.
 */
export class ModDisplayTool {
  readonly registry: ModFeatureRegistry;
  private readonly told = new Set<() => void>();
  private tool: SlotTool | null = null;
  private selectedKey = '';
  private look = 0;
  private high = false;
  private scale100 = 100;
  private up = false;
  private paintColorHex: string | null = null;

  constructor(
    private readonly ctx: WorkspaceContext,
    private readonly faces: () => readonly api.UvSelection[],
    opts: ModSurfaceToolOptions = {},
  ) {
    this.registry = opts.registry ?? new ModFeatureRegistry();
  }

  get active(): boolean {
    return this.tool !== null;
  }

  why(): string | null {
    return this.ctx.selection.ids.length > 0 ? null : 'Select a part or face first.';
  }

  open(): void {
    if (this.active) return;
    const { ctx } = this;
    const element = document.createElement('div');
    element.className = 'surface-tool';
    element.dataset.modTool = 'display';
    const fill = (): void => refilled(element, () => this.rows());
    fill();
    const offReg = this.registry.onChange(fill);
    void this.registry.refresh().catch(() => undefined);

    const tool: SlotTool = {
      element,
      dispose: () => {
        if (this.tool !== tool) return;
        offReg();
        this.tool = null;
        this.tell();
      },
    };
    this.tool = tool;
    const { host } = ctx.session;
    ctx.slot.open('surface.modDisplay', tool, (close) => [
      host.onChange(fill),
      ctx.selection.onChange(fill),
      ctx.view.edit.onChange(fill),
      ctx.session.onState(() => {
        if (ctx.session.host !== host) close();
      }),
    ]);
    this.tell();
  }

  putDown(): void {
    this.ctx.slot.closeOf(this.tool);
  }

  onChange(fn: () => void): () => void {
    this.told.add(fn);
    return () => void this.told.delete(fn);
  }

  private tell(): void {
    for (const fn of [...this.told]) fn();
  }

  private activeDisplay(kinds: readonly RegisteredDisplayKind[]): RegisteredDisplayKind | null {
    if (!kinds.length) return null;
    return kinds.find((k) => displayKeyOf(k) === this.selectedKey) ?? kinds[0]!;
  }

  private rows(): HTMLElement[] {
    const h = this.ctx.session.host;
    const kinds = this.registry.getDisplayKinds();
    const out: HTMLElement[] = [note('Make Mod Display')];

    if (!kinds.length) {
      out.push(note('No display mods or display packs are enabled. Enable one in Mod Manager.'));
      return out;
    }

    const picked = this.activeDisplay(kinds)!;
    this.selectedKey = displayKeyOf(picked);
    const kindOptions = kinds.map((k): readonly [string, string] => [
      displayKeyOf(k),
      `${k.name}${k.hologram ? ' (Hologram)' : ' (Panel)'} — ${k.modName}`,
    ]);
    out.push(
      row(
        'Display',
        selectField('mod-display-kind', this.selectedKey, kindOptions, (v) => {
          this.selectedKey = v;
          this.tool?.element && refilled(this.tool.element, () => this.rows());
        }),
      ),
      row('Look', numberInput('mod-display-look', this.look, 0, 99, (n) => (this.look = n))),
      row('High Contrast', checkBox('mod-display-high', this.high, (v) => (this.high = v))),
      row('Scale (%)', numberInput('mod-display-scale', this.scale100, 10, 500, (n) => (this.scale100 = n))),
      row(
        'Rise Up (+Z)',
        checkBox('mod-display-up', this.up, (v) => {
          this.up = v;
          this.tool?.element && refilled(this.tool.element, () => this.rows());
        }),
      ),
    );

    const target = selectedTarget(this.ctx, this.faces);
    if (!target) {
      out.push(note('Select a Mesh part or face to check eligibility and apply.'));
      return out;
    }

    const currentGroup = rowOf(h.design, target.partId)?.group ?? '';
    const check = inspectSelectedDisplayPart(
      h.design,
      h.companion,
      target.partId,
      target.faceIndices,
      { hologram: picked.hologram, up: this.up },
    );

    const faceHex = extractFaceColorHex(h.design, h.companion, target.partId, target.primaryFace);
    const colorHex = this.paintColorHex ?? faceHex ?? rgbToHex6(DEFAULT_DISPLAY_RGB);
    out.push(
      row(
        'Base Color',
        colorField(`#${colorHex}`, (v) => {
          this.paintColorHex = normalizeHex6(v);
        }),
      ),
    );

    // Live eligibility readout.
    out.push(makeCheckLine(check.isMesh, check.isMesh ? 'Part is a Mesh' : 'Part must be a Mesh'));
    out.push(
      makeCheckLine(
        check.flat && check.rectangular,
        check.flat && check.rectangular
          ? check.singleQuad
            ? 'Single flat quad'
            : 'Flat rectangular surface'
          : 'Needs a flat rectangular quad',
      ),
    );
    out.push(
      makeCheckLine(check.painted, check.painted ? 'Painted face' : 'Face is unpainted'),
    );
    out.push(
      makeCheckLine(
        check.glow,
        check.glow ? 'Glow enabled' : 'No glow yet (recommended for displays)',
      ),
    );
    if (picked.hologram || this.up) {
      out.push(
        makeCheckLine(
          check.level,
          check.level ? 'Level (+Z) orientation OK' : 'Hologram / Rise Up must face +Z within 2°',
        ),
      );
    }

    // One-click Flat Paint + Glow & Apply Display (single undo step).
    const applyAllBtn = button('Flat Paint + Glow & Apply Display', () => {
      const plan = planModDisplayApply({
        partId: target.partId,
        currentGroup,
        kind: picked.kind,
        pack: picked.packId,
        look: this.look,
        high: this.high,
        scale100: this.scale100,
        up: this.up,
        faces: target.faceIndices ?? 'all',
        flatPaintAndGlow: true,
        colorHex,
        registry: this.registry,
      });
      if (!plan.ok) {
        this.ctx.status(plan.error, 'problem');
        return;
      }
      void commitEditsOrReport(h, plan.label, plan.edits, this.ctx.status);
    });
    applyAllBtn.dataset.action = 'flatPaintGlowApplyDisplay';
    applyAllBtn.disabled = !check.isMesh;
    out.push(applyAllBtn);

    // Tag-only apply when the face is already prepared.
    const tagOnlyBtn = button('Apply Display Tag Only', () => {
      const plan = planModDisplayApply({
        partId: target.partId,
        currentGroup,
        kind: picked.kind,
        pack: picked.packId,
        look: this.look,
        high: this.high,
        scale100: this.scale100,
        up: this.up,
        flatPaintAndGlow: false,
        registry: this.registry,
      });
      if (!plan.ok) {
        this.ctx.status(plan.error, 'problem');
        return;
      }
      void commitEditsOrReport(h, plan.label, plan.edits, this.ctx.status);
    });
    tagOnlyBtn.dataset.action = 'applyDisplayTagOnly';
    tagOnlyBtn.disabled = !check.isMesh;
    out.push(tagOnlyBtn);

    // Multi-face extraction offer.
    if (check.canExtractFace) {
      const extractFaces = Array.isArray(target.faceIndices) && target.faceIndices.length > 0
        ? target.faceIndices
        : [];
      const extractBtn = button('Extract Face to Display Part', () => {
        if (extractFaces.length === 0) {
          this.ctx.status('Switch to Faces mode and select the face(s) to extract.', 'note');
          return;
        }
        const edit = planExtractFaceToDisplay({
          partId: target.partId,
          faces: extractFaces,
        });
        void commitEditsOrReport(h, 'Extract Face to Display Part', [edit], this.ctx.status);
      });
      extractBtn.dataset.action = 'extractFaceToDisplay';
      out.push(extractBtn);
    }

    const parsed = parseGroupTags(currentGroup, this.registry);
    out.push(note(`Group bytes: ${parsed.byteLength} / ${MAX_MOD_GROUP_BYTES}`));
    if (parsed.display) {
      const removeBtn = button('Remove Display Tag', () => {
        const next = removeBehaviorTag(currentGroup, 'display', this.registry);
        void commitEditsOrReport(h, 'Remove Mod Display Tag', [api.setPartGroup(target.partId, next)], this.ctx.status);
      });
      removeBtn.dataset.action = 'removeDisplayTag';
      out.push(removeBtn);
    }

    return out;
  }
}

// ------------------------------------------------------------------ ModLightTool

/**
 * Surface -> Detailing tool slot for **Make Mod Light**, sitting beside `LensTool` on the shelf.
 * Automatically pre-fills the 6-hex RGB color from the selected face's painted color.
 */
export class ModLightTool {
  readonly registry: ModFeatureRegistry;
  private readonly told = new Set<() => void>();
  private tool: SlotTool | null = null;
  private colorHex = DEFAULT_LIGHT_HEX;
  private rangeFt = 20;
  private behavior: ModLightBehavior = 'on';
  private coneDeg: number | null = null;
  private lastPrefillKey = '';

  constructor(
    private readonly ctx: WorkspaceContext,
    private readonly faces: () => readonly api.UvSelection[],
    opts: ModSurfaceToolOptions = {},
  ) {
    this.registry = opts.registry ?? new ModFeatureRegistry();
  }

  get active(): boolean {
    return this.tool !== null;
  }

  why(): string | null {
    return this.ctx.selection.ids.length > 0 ? null : 'Select a part or face first.';
  }

  private prefillFromSelection(): void {
    const target = selectedTarget(this.ctx, this.faces);
    if (!target) return;
    const h = this.ctx.session.host;
    const key = `${target.partId}:${target.primaryFace ?? 'all'}`;
    if (key === this.lastPrefillKey) return;
    this.lastPrefillKey = key;

    const currentGroup = rowOf(h.design, target.partId)?.group ?? '';
    const existing = parseGroupTags(currentGroup, this.registry).light;
    const faceHex = extractFaceColorHex(h.design, h.companion, target.partId, target.primaryFace);
    if (faceHex) {
      this.colorHex = faceHex;
    } else if (existing) {
      this.colorHex = existing.hexRgb;
    } else {
      this.colorHex = DEFAULT_LIGHT_HEX;
    }
    if (existing) {
      this.rangeFt = existing.rangeFt;
      this.behavior = existing.behavior;
      this.coneDeg = existing.coneDeg;
    }
  }

  open(): void {
    if (this.active) return;
    const { ctx } = this;
    const why = this.why();
    if (why !== null) return ctx.status(why, 'note');
    this.lastPrefillKey = '';
    this.prefillFromSelection();

    const element = document.createElement('div');
    element.className = 'surface-tool';
    element.dataset.modTool = 'light';
    const fill = (): void => {
      this.prefillFromSelection();
      refilled(element, () => this.rows());
    };
    fill();

    const tool: SlotTool = {
      element,
      dispose: () => {
        if (this.tool !== tool) return;
        this.tool = null;
        this.tell();
      },
    };
    this.tool = tool;
    const { host } = ctx.session;
    ctx.slot.open('surface.modLight', tool, (close) => [
      host.onChange(fill),
      ctx.selection.onChange(fill),
      ctx.view.edit.onChange(fill),
      ctx.session.onState(() => {
        if (ctx.session.host !== host) close();
      }),
    ]);
    this.tell();
  }

  putDown(): void {
    this.ctx.slot.closeOf(this.tool);
  }

  onChange(fn: () => void): () => void {
    this.told.add(fn);
    return () => void this.told.delete(fn);
  }

  private tell(): void {
    for (const fn of [...this.told]) fn();
  }

  private rows(): HTMLElement[] {
    const h = this.ctx.session.host;
    const target = selectedTarget(this.ctx, this.faces);
    const out: HTMLElement[] = [note('Make Mod Light')];
    if (!target) {
      out.push(note('Select a part or lens to attach a dynamic mod light.'));
      return out;
    }

    const currentGroup = rowOf(h.design, target.partId)?.group ?? '';
    const faceHex = extractFaceColorHex(h.design, h.companion, target.partId, target.primaryFace);
    const behOpts = MOD_LIGHT_BEHAVIORS.map((b): readonly [string, string] => [b, b]);

    out.push(
      row(
        'Color',
        colorField(`#${this.colorHex}`, (v) => {
          const norm = normalizeHex6(v);
          if (norm) this.colorHex = norm;
        }),
        faceHex ? `Prefilled from face paint (#${faceHex})` : undefined,
      ),
      row('Range (ft)', numberInput('mod-light-range', this.rangeFt, 1, 500, (n) => (this.rangeFt = n))),
      row(
        'Behavior',
        selectField('mod-light-behavior', this.behavior, behOpts, (v) => {
          this.behavior = v as ModLightBehavior;
        }),
      ),
      row(
        'Spot Cone (°)',
        numberInput('mod-light-cone', this.coneDeg ?? 0, 0, 89, (n) => {
          this.coneDeg = n > 0 ? n : null;
        }),
        '0 = omni point light; 1–89 = spotlight cone',
      ),
    );

    const preview = planModLightApply({
      partId: target.partId,
      currentGroup,
      hexRgb: this.colorHex,
      rangeFt: this.rangeFt,
      behavior: this.behavior,
      coneDeg: this.coneDeg,
      registry: this.registry,
    });
    if (preview.ok) {
      out.push(note(`Tag: ${preview.tag} (${preview.byteLength} / ${MAX_MOD_GROUP_BYTES} bytes)`));
    } else {
      out.push(note(preview.error));
    }

    const applyBtn = button('Apply Mod Light', () => {
      const plan = planModLightApply({
        partId: target.partId,
        currentGroup,
        hexRgb: this.colorHex,
        rangeFt: this.rangeFt,
        behavior: this.behavior,
        coneDeg: this.coneDeg,
        registry: this.registry,
      });
      if (!plan.ok) {
        this.ctx.status(plan.error, 'problem');
        return;
      }
      void commitEditsOrReport(h, plan.label, plan.edits, this.ctx.status);
    });
    applyBtn.dataset.action = 'applyModLight';
    out.push(applyBtn);

    const existing = parseGroupTags(currentGroup, this.registry).light;
    if (existing) {
      const removeBtn = button('Remove Light Tag', () => {
        const next = removeBehaviorTag(currentGroup, 'light', this.registry);
        void commitEditsOrReport(h, 'Remove Mod Light Tag', [api.setPartGroup(target.partId, next)], this.ctx.status);
      });
      removeBtn.dataset.action = 'removeModLight';
      out.push(removeBtn);
    }

    if (faceHex) {
      out.push(note(`Face paint detected: ${css(Number.parseInt(faceHex, 16))}`));
    }

    return out;
  }
}

// SPDX-License-Identifier: MIT
// Pure geometry helpers producing valid `.SoH` `Mesh` fallback Face[] descriptors for mod objects:
// `panel`, `hologram`, `fixture`, `box`, and `model-bounds`.
// Winding matches `core-rs` `display_tags.rs` (`cross(v2 - v0, v1 - v0)` points outward from front).
// Face attributes and vertex glow trailers are big-endian QDataStream matching `format/geometry.rs`.
import type * as api from '@drydock-soh/core/api';
import type { ModFallback } from '../../shared/mods/protocol';

export interface ModFallbackGeometryOptions {
  /** `[width, height, depth]` in feet. Defaults vary by fallback kind. */
  readonly sizeFt?: readonly [number, number, number];
  /** Explicit bounds `[min, max]` in feet (primarily for `model-bounds`). */
  readonly bounds?: readonly [readonly [number, number, number], readonly [number, number, number]];
  /** Override face color as `[r, g, b]` in `0..255`. */
  readonly colorRgb?: readonly [number, number, number];
  /** Override glow / self-illumination (`0..1`). Defaults to `1.0` for `panel`/`hologram`/`fixture`. */
  readonly glow?: boolean;
  /** Optional `selfIllumination` value (`0..1`). */
  readonly selfIllumination?: number;
  /** Optional face opacity (`0..1`). */
  readonly opacity?: number;
}

const DEFAULT_SIZES: Readonly<Record<ModFallback, readonly [number, number, number]>> = {
  panel: [4, 2.5, 0.1],
  hologram: [4, 4, 0.25],
  fixture: [0.75, 0.75, 0.4],
  box: [1, 1, 1],
  'model-bounds': [2, 2, 2],
};

function rgbToQColorBytes(rgb: readonly [number, number, number], alpha = 255): Uint8Array {
  const buf = new ArrayBuffer(11);
  const view = new DataView(buf);
  const scale = (c: number): number => Math.max(0, Math.min(255, Math.round(c))) * 257;
  view.setInt8(0, 1); // QColor::Rgb
  view.setUint16(1, scale(alpha), false);
  view.setUint16(3, scale(rgb[0]), false);
  view.setUint16(5, scale(rgb[1]), false);
  view.setUint16(7, scale(rgb[2]), false);
  view.setUint16(9, 0, false);
  return new Uint8Array(buf);
}

/**
 * Encodes a valid big-endian `AuScFace` attribute block matching `core-rs/rust/src/format/geometry.rs`:
 * - bit `0x04`: `opacity` (f32 BE)
 * - bit `0x08`: `paint` (QColor BE)
 * - bit `0x20`: `selfIllumination` (f32 BE)
 */
export function encodeModFaceAttr(opts: {
  readonly paintRgb?: readonly [number, number, number];
  readonly opacity?: number;
  readonly selfIllumination?: number;
}): Uint8Array {
  const chunks: Uint8Array[] = [];
  let has = 0;

  if (opts.opacity !== undefined) {
    has |= 0x04;
    const b = new Uint8Array(4);
    new DataView(b.buffer).setFloat32(0, opts.opacity, false);
    chunks.push(b);
  }
  if (opts.paintRgb !== undefined) {
    has |= 0x08;
    chunks.push(rgbToQColorBytes(opts.paintRgb));
  }
  if (opts.selfIllumination !== undefined) {
    has |= 0x20;
    const b = new Uint8Array(4);
    new DataView(b.buffer).setFloat32(0, opts.selfIllumination, false);
    chunks.push(b);
  }

  let total = 1;
  for (const c of chunks) total += c.byteLength;
  const out = new Uint8Array(total);
  out[0] = has;
  let offset = 1;
  for (const c of chunks) {
    out.set(c, offset);
    offset += c.byteLength;
  }
  return out;
}

/** Encodes a vertex `extra` trailer with `m_Glow` (bit `0x10`, 11-byte QColor BE). */
function encodeVertexGlowExtra(rgb: readonly [number, number, number]): Uint8Array {
  const q = rgbToQColorBytes(rgb);
  const out = new Uint8Array(1 + q.byteLength);
  out[0] = 0x10;
  out.set(q, 1);
  return out;
}

type ModVertex = {
  pos: [number, number, number];
  uv: [number, number];
  normal: [number, number, number];
  extra: Uint8Array;
};

function makeVertex(
  pos: readonly [number, number, number],
  uv: readonly [number, number],
  normal: readonly [number, number, number],
  glowRgb?: readonly [number, number, number],
): ModVertex {
  return {
    pos: [pos[0], pos[1], pos[2]],
    uv: [uv[0], uv[1]],
    normal: [normal[0], normal[1], normal[2]],
    extra: glowRgb ? encodeVertexGlowExtra(glowRgb) : new Uint8Array([0]),
  };
}

/** Builds a single flat quad `Face` (`type: 2`) whose front normal is `cross(p2 - p0, p1 - p0)`. */
function makeQuadFace(
  p0: readonly [number, number, number],
  p1: readonly [number, number, number],
  p2: readonly [number, number, number],
  p3: readonly [number, number, number],
  normal: readonly [number, number, number],
  attr: Uint8Array,
  glowRgb?: readonly [number, number, number],
): api.Face {
  const t1: ModVertex[] = [
    makeVertex(p0, [0, 0], normal, glowRgb),
    makeVertex(p1, [0, 1], normal, glowRgb),
    makeVertex(p2, [1, 1], normal, glowRgb),
  ];
  const t2: ModVertex[] = [
    makeVertex(p0, [0, 0], normal, glowRgb),
    makeVertex(p2, [1, 1], normal, glowRgb),
    makeVertex(p3, [1, 0], normal, glowRgb),
  ];
  return {
    type: 2,
    attr: attr.slice(),
    tris: [t1, t2],
    edges: [],
  };
}

function makeBoxFaces(
  min: readonly [number, number, number],
  max: readonly [number, number, number],
  attr: Uint8Array,
  glowRgb?: readonly [number, number, number],
): api.Face[] {
  const [x0, y0, z0] = min;
  const [x1, y1, z1] = max;
  // Clockwise winding when viewed from outside each face so `cross(v2 - v0, v1 - v0)` points outward.
  return [
    // +Z (top)
    makeQuadFace([x0, y0, z1], [x0, y1, z1], [x1, y1, z1], [x1, y0, z1], [0, 0, 1], attr, glowRgb),
    // -Z (bottom)
    makeQuadFace([x0, y1, z0], [x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [0, 0, -1], attr, glowRgb),
    // +Y (front)
    makeQuadFace([x1, y1, z0], [x1, y1, z1], [x0, y1, z1], [x0, y1, z0], [0, 1, 0], attr, glowRgb),
    // -Y (back)
    makeQuadFace([x0, y0, z0], [x0, y0, z1], [x1, y0, z1], [x1, y0, z0], [0, -1, 0], attr, glowRgb),
    // +X (right)
    makeQuadFace([x1, y0, z0], [x1, y0, z1], [x1, y1, z1], [x1, y1, z0], [1, 0, 0], attr, glowRgb),
    // -X (left)
    makeQuadFace([x0, y1, z0], [x0, y1, z1], [x0, y0, z1], [x0, y0, z0], [-1, 0, 0], attr, glowRgb),
  ];
}

/**
 * Generates valid `.SoH` `Mesh` fallback faces for a mod object fallback kind:
 * - `panel`: flat painted quad in XY plane facing `+Z` with glow enabled by default
 * - `hologram`: flat level painted quad in XY plane facing `+Z` with glow enabled by default
 * - `fixture`: compact glowing box fixture resting on `z = 0`
 * - `box`: solid flat-painted box resting on `z = 0`
 * - `model-bounds`: flat-painted AABB box matching rig bounds (or default size)
 */
export function buildModFallbackFaces(
  fallback: ModFallback,
  opts: ModFallbackGeometryOptions = {},
): api.Face[] {
  const size = opts.sizeFt ?? DEFAULT_SIZES[fallback];
  const emitDefault = fallback === 'panel' || fallback === 'hologram' || fallback === 'fixture';
  const glowOn = opts.glow ?? emitDefault;
  const selfIllum = opts.selfIllumination ?? (glowOn ? 1.0 : undefined);

  const defaultRgb: readonly [number, number, number] =
    fallback === 'hologram'
      ? [64, 210, 255]
      : fallback === 'panel'
        ? [36, 92, 128]
        : fallback === 'fixture'
          ? [255, 224, 160]
          : fallback === 'model-bounds'
            ? [120, 160, 200]
            : [154, 160, 166];

  const paintRgb = opts.colorRgb ?? defaultRgb;
  const glowRgb = glowOn ? paintRgb : undefined;
  const attr = encodeModFaceAttr({
    paintRgb,
    ...(selfIllum !== undefined ? { selfIllumination: selfIllum } : {}),
    ...(opts.opacity !== undefined ? { opacity: opts.opacity } : {}),
  });

  if (fallback === 'panel' || fallback === 'hologram') {
    const hx = Math.max(0.05, size[0] * 0.5);
    const hy = Math.max(0.05, size[1] * 0.5);
    return [
      makeQuadFace(
        [-hx, -hy, 0],
        [-hx, hy, 0],
        [hx, hy, 0],
        [hx, -hy, 0],
        [0, 0, 1],
        attr,
        glowRgb,
      ),
    ];
  }

  if (opts.bounds) {
    return makeBoxFaces(opts.bounds[0], opts.bounds[1], attr, glowRgb);
  }

  const hx = Math.max(0.05, size[0] * 0.5);
  const hy = Math.max(0.05, size[1] * 0.5);
  const sz = Math.max(0.05, size[2]);
  return makeBoxFaces([-hx, -hy, 0], [hx, hy, sz], attr, glowRgb);
}

// SPDX-License-Identifier: MIT
// The parity check's state half, the viewport's side: each face as the view holds it (its look material, its map and
// that map's settings, its paint and UV attributes), with the map sampled in JS as GL_LINEAR reads level 0 and the
// colour worked out as PaintedMaterial's shader works it before lighting. Compared with core's faceColours by
// shared/face-parity.ts. It trusts that the shader does what this reading says; the GPU half (parity-pass.ts) checks that.
// No DOM: the pixels come from a PixelReader (Node's reads a DataTexture's data, the page's also draws a bitmap).
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import type { ViewFaceColour } from '../../shared/face-parity';
import { EFFECT_INT_ATTRIBUTE, PAINT_ATTRIBUTE } from './painted-material';
import { GLOW_ATTRIBUTE } from './game-light';
import type { ShipScene } from './ship-scene';

/** A texture's level-0 pixels as uploaded: RGBA, rows in upload order (the first row is v = 0 unless flipY turns it). Null when they can't be read. */
export type PixelReader = (tex: THREE.Texture) => { w: number; h: number; px: Uint8Array | Uint8ClampedArray } | null;

/** Texel index `i` along a side of `n` texels, wrapped as `wrap` wraps it (mirrored repeat read as repeat: no texture here mirrors). */
function wrapIndex(i: number, n: number, wrap: THREE.Wrapping): number {
  return wrap === THREE.ClampToEdgeWrapping ? Math.min(n - 1, Math.max(0, i)) : ((i % n) + n) % n;
}

/**
 * GL_LINEAR at level 0 of `tex` at (u, v), with its wrap and flipY, from `read`'s rows as uploaded: 0-255, rounded.
 * Null when its pixels can't be read or (u, v) isn't finite.
 */
export function sampleTexture(tex: THREE.Texture, u: number, v: number, read: PixelReader): [number, number, number, number] | null {
  const img = read(tex);
  if (!img || img.w < 1 || img.h < 1 || !Number.isFinite(u) || !Number.isFinite(v)) return null;
  const { w, h, px } = img;
  const x = u * w - 0.5, y = v * h - 0.5;
  const x0 = Math.floor(x), y0 = Math.floor(y);
  const fx = x - x0, fy = y - y0;
  // GL row j counts from v = 0; flipY uploads the data's last row there.
  const row = (j: number): number => (tex.flipY ? h - 1 - j : j);
  const xs = [wrapIndex(x0, w, tex.wrapS), wrapIndex(x0 + 1, w, tex.wrapS)];
  const ys = [row(wrapIndex(y0, h, tex.wrapT)), row(wrapIndex(y0 + 1, h, tex.wrapT))];
  const out: [number, number, number, number] = [0, 0, 0, 0];
  for (let k = 0; k < 4; k++) {
    const at = (xi: number, yi: number): number => px[4 * (ys[yi]! * w + xs[xi]!) + k]!;
    const top = at(0, 0) + (at(1, 0) - at(0, 0)) * fx;
    const bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * fx;
    out[k] = Math.round(top + (bottom - top) * fy);
  }
  return out;
}

const toLinear = (c: number): number => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const toSrgb = (c: number): number => (c <= 0.0031308 ? c * 12.92 : 1.055 * c ** (1 / 2.4) - 0.055);

/**
 * The colour PaintedMaterial gives before lighting, 0-255 in stored values: the tint (material.color, linear) times the
 * texel as the shader reads it (decoded from sRGB when the map is marked sRGB, as is otherwise), encoded to sRGB, the
 * paint mixed over it when its amount is above 0 (painted-material.ts's mix line), as the probe branch writes it.
 */
function shownColour(material: THREE.MeshLambertMaterial, texel: readonly number[] | null, paint: readonly number[]): [number, number, number] {
  const tint = [material.color.r, material.color.g, material.color.b];
  const srgbMap = material.map?.colorSpace === THREE.SRGBColorSpace;
  return [0, 1, 2].map((k) => {
    const t = texel ? texel[k]! / 255 : 1;
    const lin = tint[k]! * (texel && srgbMap ? toLinear(t) : t);
    let c = toSrgb(Math.min(1, Math.max(0, lin)));
    if (paint[3]! > 0) c = c + (paint[k]! - c) * paint[3]!;
    return Math.round(c * 255);
  }) as [number, number, number];
}

/** What the material's map shows, as its source: an image's fallback when the map is that library texture. */
function shownSource(material: THREE.Material, map: THREE.Texture | null): ViewFaceColour['source'] {
  const slot = (material.userData.source ?? { kind: 'none' }) as api.SlotSource;
  if (!map) return slot.kind === 'none' ? slot : { kind: 'pending' };
  const held = map.userData.source as { kind?: string; id?: number; slot?: number } | undefined;
  if (!held?.kind) return { kind: 'pending' };
  const shown = slot.kind === 'image' && held.kind === 'library' ? slot.fallback : slot;
  // The map holds what the source says only when kind and id (or slot) agree: else it is reported as what it holds.
  const agrees = shown.kind === held.kind && (shown.kind === 'library' ? shown.id === held.id : shown.kind === 'image' ? shown.slot === held.slot : false);
  return agrees ? shown : (held as unknown as api.SlotSource);
}

/**
 * Each face `uvs` lists (index i is designerFaces' face i; `uvs[i]` core's probe UV, null where core has none) as part
 * `part` is drawn now: null where the view draws no such face. The texel is read at the given UV (none: null).
 */
export function viewFaceColours(scene: ShipScene, part: number, uvs: readonly (readonly [number, number] | null)[], read: PixelReader): (ViewFaceColour | null)[] {
  return uvs.map((uv, face) => {
    const d = scene.faceDrawing(part, face);
    if (!d) return null;
    const g = d.mesh.geometry;
    const uvAttr = g.getAttribute('uv') as THREE.BufferAttribute;
    const paintAttr = g.getAttribute(PAINT_ATTRIBUTE) as THREE.BufferAttribute;
    const v0 = 3 * d.tris[0]!;
    const storedUv: [number, number] = [0, 1].map((k) => (uvAttr.getComponent(v0, k) + uvAttr.getComponent(v0 + 1, k) + uvAttr.getComponent(v0 + 2, k)) / 3) as [number, number];
    const paint = [0, 1, 2, 3].map((k) => paintAttr.getComponent(v0, k)) as [number, number, number, number];
    const glowAttr = g.getAttribute(GLOW_ATTRIBUTE) as THREE.BufferAttribute | undefined;
    const vertexGlow = [0, 1, 2].map((k) => (glowAttr ? (glowAttr.getComponent(v0, k) + glowAttr.getComponent(v0 + 1, k) + glowAttr.getComponent(v0 + 2, k)) / 3 : 0)) as [number, number, number];
    const m = d.material;
    const map = m.map;
    const texel = map && uv ? sampleTexture(map, uv[0], uv[1], read) : null;
    // The effect frame the material draws now, and the corners' intensity as the shader reads it.
    const effFile = m.effect ? (m.effectMap?.userData.file as string | undefined) : undefined;
    const intAttr = g.getAttribute(EFFECT_INT_ATTRIBUTE) as THREE.BufferAttribute | undefined;
    const effect = effFile ? { file: effFile, intensity: intAttr ? (intAttr.getX(v0) + intAttr.getX(v0 + 1) + intAttr.getX(v0 + 2)) / 3 : 1 } : null;
    return {
      face,
      source: shownSource(m, map),
      storedUv,
      texel,
      paint,
      colour: shownColour(m, texel, paint),
      opacity: m.opacity,
      glow: m.selfIllumination,
      vertexGlow,
      effect,
      texture: map
        ? {
            wrapS: map.wrapS === THREE.ClampToEdgeWrapping ? 'clamp' : 'repeat',
            wrapT: map.wrapT === THREE.ClampToEdgeWrapping ? 'clamp' : 'repeat',
            mipmaps: map.generateMipmaps,
            minFilter: map.minFilter === THREE.LinearMipmapLinearFilter ? 'linear-mipmap-linear' : 'other',
            level: typeof map.userData.level === 'number' ? map.userData.level : 0,
            uvIdentity: uvIdentity(map),
          }
        : null,
    };
  });
}

/** Whether `map` leaves the UVs as stored: no offset, repeat or rotation, and no matrix set by hand. */
function uvIdentity(map: THREE.Texture): boolean {
  const moved = map.offset.x !== 0 || map.offset.y !== 0 || map.repeat.x !== 1 || map.repeat.y !== 1 || map.rotation !== 0;
  return !moved && (map.matrixAutoUpdate || map.matrix.equals(new THREE.Matrix3()));
}

/** What three keeps for a drawn material (WebGLRenderer's properties): the version its program was built at, and the program. */
export interface DrawnProperties {
  get(m: THREE.Material): { __version?: number; currentProgram?: { getUniforms(): { map: Record<string, unknown> } } };
}

/**
 * Whether the programs the live draw uses are the materials as they are now: each material drawn (with a program) is
 * checked that it hasn't changed since its program was built (its version) and that its program samples a map exactly
 * when it has one (a map set without needsUpdate leaves a program with none, and the view draws the face untextured).
 * `undrawn` counts materials with no program yet (no face of theirs drawn), and those not in `worn`, when given: worn only
 * by parts out of sight, whose program three builds again when they are next drawn.
 */
export function liveProgramProblems(materials: readonly THREE.Material[], props: DrawnProperties, worn?: ReadonlySet<THREE.Material>): { checked: number; undrawn: number; problems: string[] } {
  let checked = 0, undrawn = 0;
  const problems: string[] = [];
  materials.forEach((m, i) => {
    const p = props.get(m);
    if (!p.currentProgram || (worn && !worn.has(m))) return void undrawn++;
    checked++;
    if (p.__version !== m.version) return void problems.push(`material ${i}: changed since its program was built`);
    const samples = p.currentProgram.getUniforms().map.map !== undefined;
    const has = (m as THREE.MeshLambertMaterial).map != null;
    if (has !== samples) problems.push(has ? `material ${i}: the map is set but its program samples none` : `material ${i}: its program samples a map it doesn't have`);
  });
  return { checked, undrawn, problems };
}

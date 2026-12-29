// SPDX-License-Identifier: MIT
// A mod's hologram, drawn with three.js as the hook draws it in the game (hook/src/draw of the mods' repository): lines and points as faces of a set width in pixels, meshes in one flat color from both sides, text that faces the
// viewer; nothing lit; tested against the depth of the picture and not written to it.
//
// **The pieces of one hologram are drawn in the order they are given**, later over earlier, whichever is nearer (api/osm.h there, "What lies over what"): three.js sorts what is see-through by distance, so each
// drawing's renderOrder has to say it. Consecutive runs of mesh, lines, or points pieces are merged into one geometry/draw call in exact piece order. Scenes go whole, the one whose face's middle is farthest from the eye first, and after all pictures on faces.
import * as THREE from 'three';
import { displayFrame } from '../../shared/mods/frames';
import { SYSTEM_MARKER_KEYS, type Piece, type Scene, type ShownDisplay } from '../../shared/mods/protocol';
import { threeOf } from './between';

/** Canonical tag prefix for hidden runtime system-marker parts (`#osm1-x-sys-<key>`). */
export const SYSTEM_MARKER_TAG_PREFIX = '#osm1-x-sys-';

const SYSTEM_MARKER_KEY_SET = new Set<string>(SYSTEM_MARKER_KEYS);

/** Returns true when a part's group string carries a canonical `#osm1-x-sys-<key>` marker tag. */
export function isSystemMarkerGroup(group: string): boolean {
  if (!group.includes(SYSTEM_MARKER_TAG_PREFIX)) return false;
  for (const raw of group.split(/\s+/)) {
    const tok = raw.replace(/[,;)]+$/, '');
    if (!tok.startsWith(SYSTEM_MARKER_TAG_PREFIX)) continue;
    const key = tok.slice(SYSTEM_MARKER_TAG_PREFIX.length);
    if (SYSTEM_MARKER_KEY_SET.has(key)) return true;
  }
  return false;
}

/**
 * Ensures all `#osm1-x-sys-*` marker parts remain invisible in Preview at runtime.
 * Returns the part IDs that were identified as system markers.
 */
export function hideSystemMarkerParts(
  parts: readonly { readonly part: number; readonly group: string }[],
  setPartVisible?: (partId: number, visible: boolean) => void,
  lookupObject?: (partId: number) => THREE.Object3D | null,
): number[] {
  const hidden: number[] = [];
  for (const entry of parts) {
    if (!isSystemMarkerGroup(entry.group)) continue;
    hidden.push(entry.part);
    if (setPartVisible) setPartVisible(entry.part, false);
    const obj = lookupObject?.(entry.part);
    if (obj) obj.visible = false;
  }
  return hidden;
}

const MESH_VERTEX = /* glsl */ `
attribute vec4 aColor;
varying vec4 vColor;
void main() {
  vColor = aColor;
  gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
}
`;

// Normalized Uint8 sRGB vertex colors write straight to the sRGB canvas without linear->sRGB conversion.
const VERTEX_COLOR_FRAGMENT = /* glsl */ `
varying vec4 vColor;
void main() {
  gl_FragColor = vColor;
}
`;

const LINE_VERTEX = /* glsl */ `
attribute vec3 aEnd;
attribute float aSide;
attribute float aWidth;
attribute vec4 aColor;
uniform vec2 uRes;
varying vec4 vColor;
void main() {
  vColor = aColor;
  vec4 c0 = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
  vec4 c1 = projectionMatrix * modelViewMatrix * vec4(aEnd, 1.0);
  if (c0.w <= 0.001 && c1.w <= 0.001) {
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    return;
  }
  if (c0.w <= 0.001) {
    float t = (0.001 - c0.w) / (c1.w - c0.w);
    c0 = mix(c0, c1, t);
  }
  vec2 s0 = (c0.xy / c0.w) * uRes * 0.5;
  vec2 s1 = (c1.xy / c1.w) * uRes * 0.5;
  vec2 d = s1 - s0;
  float len = length(d);
  vec2 perp = len > 1e-4 ? vec2(-d.y, d.x) / len : vec2(0.0, 1.0);
  vec2 offset = perp * (aSide * aWidth) / max(uRes, vec2(1.0));
  gl_Position = vec4(c0.xy + offset * c0.w, c0.z, c0.w);
}
`;

const POINT_VERTEX = /* glsl */ `
attribute float aSize;
attribute vec4 aColor;
varying vec4 vColor;
void main() {
  vColor = aColor;
  gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
  gl_PointSize = aSize;
}
`;

const POINT_FRAGMENT = /* glsl */ `
varying vec4 vColor;
void main() {
  vec2 p = gl_PointCoord - vec2(0.5);
  if (dot(p, p) > 0.25) discard;
  gl_FragColor = vColor;
}
`;

const SHARED_MESH_MATERIAL = new THREE.ShaderMaterial({
  vertexShader: MESH_VERTEX,
  fragmentShader: VERTEX_COLOR_FRAGMENT,
  transparent: true,
  depthTest: true,
  depthWrite: false,
  side: THREE.DoubleSide,
});

const SHARED_POINT_MATERIAL = new THREE.ShaderMaterial({
  vertexShader: POINT_VERTEX,
  fragmentShader: POINT_FRAGMENT,
  transparent: true,
  depthTest: true,
  depthWrite: false,
});

const FONT_PX = 64;
const PAD_X = 8;
const PAD_TOP = 10;
const PAD_BOT = Math.ceil(FONT_PX * 0.35);
const TEXT_H = FONT_PX + PAD_TOP + PAD_BOT;
const BASELINE_OFFSET = PAD_BOT / TEXT_H;
const MAX_TEXT_CACHE = 256;

function makeTextQuad(offsetX: number): THREE.PlaneGeometry {
  const geom = new THREE.PlaneGeometry(1, 1);
  geom.translate(offsetX, 0.5 - BASELINE_OFFSET, 0);
  return geom;
}

const TEXT_QUAD_LEFT = makeTextQuad(0.5);
const TEXT_QUAD_CENTER = makeTextQuad(0);
const TEXT_QUAD_RIGHT = makeTextQuad(-0.5);

interface CachedText {
  readonly texture: THREE.Texture | null;
  readonly material: THREE.MeshBasicMaterial;
  readonly widthRatio: number;
}

const textCache = new Map<string, CachedText>();

function rgbaBytes(rgba: number): readonly [number, number, number, number] {
  const c = rgba >>> 0;
  return [(c >>> 24) & 255, (c >>> 16) & 255, (c >>> 8) & 255, c & 255];
}

function fillColorBytes(out: Uint8Array, offset: number, count: number, rgba: number): void {
  const [r, g, b, a] = rgbaBytes(rgba);
  let o = offset;
  for (let i = 0; i < count; i++) {
    out[o] = r;
    out[o + 1] = g;
    out[o + 2] = b;
    out[o + 3] = a;
    o += 4;
  }
}

function getCachedText(text: string, align: number, rgba: number): CachedText {
  const key = `${align & 7}|${rgba >>> 0}|${text}`;
  const hit = textCache.get(key);
  if (hit) {
    textCache.delete(key);
    textCache.set(key, hit);
    return hit;
  }

  let texture: THREE.Texture | null = null;
  let widthRatio = Math.max(0.5, text.length * 0.6);
  if (typeof document !== 'undefined' && typeof document.createElement === 'function') {
    const bold = (align & 4) !== 0;
    const font = `${bold ? 'bold ' : ''}${FONT_PX}px Arial, sans-serif`;
    const canvas = document.createElement('canvas');
    const ctx = canvas.getContext('2d');
    if (ctx) {
      ctx.font = font;
      const m = ctx.measureText(text);
      const w = Math.max(4, Math.ceil(m.width + PAD_X * 2));
      canvas.width = w;
      canvas.height = TEXT_H;
      ctx.clearRect(0, 0, w, TEXT_H);
      const [r, g, b, a] = rgbaBytes(rgba);
      ctx.fillStyle = `rgba(${r},${g},${b},${a / 255})`;
      ctx.font = font;
      ctx.textBaseline = 'alphabetic';
      ctx.textAlign = 'left';
      ctx.fillText(text, PAD_X, FONT_PX + PAD_TOP);
      texture = new THREE.CanvasTexture(canvas);
      texture.colorSpace = THREE.SRGBColorSpace;
      texture.minFilter = THREE.LinearFilter;
      texture.magFilter = THREE.LinearFilter;
      widthRatio = w / TEXT_H;
    }
  }

  const material = new THREE.MeshBasicMaterial({
    map: texture ?? undefined,
    transparent: true,
    depthTest: true,
    depthWrite: false,
    side: THREE.DoubleSide,
  });

  const entry: CachedText = { texture, material, widthRatio };
  textCache.set(key, entry);
  if (textCache.size > MAX_TEXT_CACHE) {
    const oldestKey = textCache.keys().next().value;
    if (oldestKey !== undefined) {
      const oldest = textCache.get(oldestKey);
      textCache.delete(oldestKey);
      oldest?.material.dispose();
      oldest?.texture?.dispose();
    }
  }
  return entry;
}

function arrayEqual(a: Float32Array | Uint32Array | Uint8Array | undefined, b: Float32Array | Uint32Array | Uint8Array | undefined): boolean {
  if (a === b) return true;
  if (!a || !b || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

function vec3Equal(a: readonly [number, number, number], b: readonly [number, number, number]): boolean {
  return a[0] === b[0] && a[1] === b[1] && a[2] === b[2];
}

function scenesEqual(a: Scene | null, b: Scene): boolean {
  if (a === b) return true;
  if (!a || a.pieces.length !== b.pieces.length) return false;
  for (let i = 0; i < a.pieces.length; i++) {
    const pa = a.pieces[i]!;
    const pb = b.pieces[i]!;
    if (pa === pb) continue;
    if (pa.kind !== pb.kind) return false;
    switch (pa.kind) {
      case 'lines': {
        const l = pb as Extract<Piece, { kind: 'lines' }>;
        if (pa.rgba !== l.rgba || pa.widthPx !== l.widthPx || !arrayEqual(pa.xyz, l.xyz)) return false;
        break;
      }
      case 'points': {
        const pt = pb as Extract<Piece, { kind: 'points' }>;
        if (pa.rgba !== pt.rgba || pa.sizePx !== pt.sizePx || !arrayEqual(pa.xyz, pt.xyz)) return false;
        break;
      }
      case 'mesh': {
        const m = pb as Extract<Piece, { kind: 'mesh' }>;
        if (
          pa.rgba !== m.rgba ||
          !arrayEqual(pa.xyz, m.xyz) ||
          !arrayEqual(pa.triangles, m.triangles) ||
          !arrayEqual(pa.vertexColors, m.vertexColors)
        ) {
          return false;
        }
        break;
      }
      case 'text': {
        const t = pb as Extract<Piece, { kind: 'text' }>;
        if (pa.rgba !== t.rgba || pa.sizeFt !== t.sizeFt || pa.align !== t.align || pa.text !== t.text || !vec3Equal(pa.at, t.at)) {
          return false;
        }
        break;
      }
      case 'panel': {
        const pn = pb as Extract<Piece, { kind: 'panel' }>;
        if (!vec3Equal(pa.corner, pn.corner) || !vec3Equal(pa.right, pn.right) || !vec3Equal(pa.up, pn.up)) {
          return false;
        }
        break;
      }
    }
  }
  return true;
}

interface MadePiece {
  readonly object: THREE.Object3D;
  readonly disposables: { dispose(): void }[];
  readonly kind: Piece['kind'];
  readonly billboard?: boolean;
}

/** A display's scene in the world. `object` is in the frame of the ship and has the display's own under it (ShownDisplay.face). `panel`: the display's picture, for a piece 'panel'. */
export class SceneDrawing {
  readonly object: THREE.Object3D = new THREE.Group();
  private readonly made: MadePiece[] = [];
  private readonly tmpWorldQuat = new THREE.Quaternion();
  private readonly tmpCamQuat = new THREE.Quaternion();
  private readonly lineResUniform = { value: new THREE.Vector2(1, 1) };
  private readonly lineMaterial: THREE.ShaderMaterial;
  private readonly panelMaterial: THREE.MeshBasicMaterial;
  private lastScene: Scene | null = null;

  constructor(
    readonly display: ShownDisplay,
    readonly panel: THREE.Texture,
  ) {
    this.object.name = `mod scene ${display.id}`;
    this.object.matrixAutoUpdate = false;
    this.object.matrix.copy(threeOf(displayFrame(display.face)));
    this.object.updateMatrixWorld(true);

    this.lineMaterial = new THREE.ShaderMaterial({
      vertexShader: LINE_VERTEX,
      fragmentShader: VERTEX_COLOR_FRAGMENT,
      uniforms: { uRes: this.lineResUniform },
      transparent: true,
      depthTest: true,
      depthWrite: false,
      side: THREE.DoubleSide,
    });
    this.panelMaterial = new THREE.MeshBasicMaterial({
      map: this.panel,
      transparent: true,
      depthTest: true,
      depthWrite: false,
      side: THREE.DoubleSide,
    });
  }

  /** Another scene in place of the one before. Skips rebuilding when identical. */
  show(scene: Scene): void {
    if (scenesEqual(this.lastScene, scene)) return;
    this.clearPieces();
    this.lastScene = scene;

    const pieces = scene.pieces;
    let i = 0;
    while (i < pieces.length) {
      const piece = pieces[i]!;
      let built: MadePiece | null = null;
      if (piece.kind === 'mesh') {
        let j = i + 1;
        while (j < pieces.length && pieces[j]!.kind === 'mesh') j++;
        built = this.buildMeshRun(pieces as readonly Extract<Piece, { kind: 'mesh' }>[], i, j);
        i = j;
      } else if (piece.kind === 'lines') {
        let j = i + 1;
        while (j < pieces.length && pieces[j]!.kind === 'lines') j++;
        built = this.buildLinesRun(pieces as readonly Extract<Piece, { kind: 'lines' }>[], i, j);
        i = j;
      } else if (piece.kind === 'points') {
        let j = i + 1;
        while (j < pieces.length && pieces[j]!.kind === 'points') j++;
        built = this.buildPointsRun(pieces as readonly Extract<Piece, { kind: 'points' }>[], i, j);
        i = j;
      } else if (piece.kind === 'text') {
        built = this.buildText(piece);
        i++;
      } else {
        built = this.buildPanel(piece);
        i++;
      }
      if (!built) continue;
      built.object.frustumCulled = false;
      built.object.raycast = () => undefined;
      this.made.push(built);
      this.object.add(built.object);
    }
  }

  /** Before each picture: the widths in pixels go by the view's height. `order`: the renderOrder of its first piece; the others count up from it. Returns the next free renderOrder. */
  draw(camera: THREE.Camera, high: number, order: number): number {
    const h = Math.max(1, high);
    const p = camera.projectionMatrix.elements;
    const aspect = Math.abs(p[0]!) > 1e-6 ? Math.abs(p[5]! / p[0]!) : 1;
    const w = h * aspect;
    this.lineResUniform.value.set(w, h);

    this.object.updateMatrixWorld();
    camera.updateMatrixWorld();
    this.object.getWorldQuaternion(this.tmpWorldQuat).invert();
    camera.getWorldQuaternion(this.tmpCamQuat);
    const localBillboard = this.tmpWorldQuat.multiply(this.tmpCamQuat);

    for (let i = 0; i < this.made.length; i++) {
      const item = this.made[i]!;
      item.object.renderOrder = order + i;
      if (item.billboard) item.object.quaternion.copy(localBillboard);
    }
    return order + this.made.length;
  }

  end(): void {
    this.clearPieces();
    this.lastScene = null;
    this.lineMaterial.dispose();
    this.panelMaterial.dispose();
    this.object.removeFromParent();
  }

  private clearPieces(): void {
    for (const m of this.made) {
      m.object.removeFromParent();
      for (const d of m.disposables) d.dispose();
    }
    this.made.length = 0;
  }

  private buildMeshRun(pieces: readonly Extract<Piece, { kind: 'mesh' }>[], start: number, end: number): MadePiece | null {
    if (end - start === 1) {
      const only = pieces[start]!;
      const vCount = Math.floor(only.xyz.length / 3);
      if (vCount < 3 || only.triangles.length < 3) return null;
      const geom = new THREE.BufferGeometry();
      if (only.vertexColors && only.vertexColors.length >= vCount * 4) {
        geom.setAttribute('position', new THREE.BufferAttribute(only.xyz, 3));
        geom.setAttribute('aColor', new THREE.BufferAttribute(only.vertexColors.subarray(0, vCount * 4), 4, true));
        geom.setIndex(new THREE.BufferAttribute(only.triangles, 1));
      } else {
        const colors = new Uint8Array(vCount * 4);
        fillColorBytes(colors, 0, vCount, only.rgba);
        geom.setAttribute('position', new THREE.BufferAttribute(only.xyz, 3));
        geom.setAttribute('aColor', new THREE.BufferAttribute(colors, 4, true));
        geom.setIndex(new THREE.BufferAttribute(only.triangles, 1));
      }
      return { object: new THREE.Mesh(geom, SHARED_MESH_MATERIAL), disposables: [geom], kind: 'mesh' };
    }

    let totalVerts = 0;
    let totalIdx = 0;
    for (let k = start; k < end; k++) {
      const p = pieces[k]!;
      if (p.xyz.length < 9 || p.triangles.length < 3) continue;
      totalVerts += Math.floor(p.xyz.length / 3);
      totalIdx += p.triangles.length;
    }
    if (totalVerts < 3 || totalIdx < 3) return null;

    const xyz = new Float32Array(totalVerts * 3);
    const triangles = new Uint32Array(totalIdx);
    const colors = new Uint8Array(totalVerts * 4);
    let vOff = 0;
    let idxOff = 0;
    for (let k = start; k < end; k++) {
      const p = pieces[k]!;
      if (p.xyz.length < 9 || p.triangles.length < 3) continue;
      const vCount = Math.floor(p.xyz.length / 3);
      xyz.set(p.xyz.subarray(0, vCount * 3), vOff * 3);
      for (let t = 0; t < p.triangles.length; t++) {
        triangles[idxOff + t] = p.triangles[t]! + vOff;
      }
      if (p.vertexColors && p.vertexColors.length >= vCount * 4) {
        colors.set(p.vertexColors.subarray(0, vCount * 4), vOff * 4);
      } else {
        fillColorBytes(colors, vOff * 4, vCount, p.rgba);
      }
      vOff += vCount;
      idxOff += p.triangles.length;
    }
    const geom = new THREE.BufferGeometry();
    geom.setAttribute('position', new THREE.BufferAttribute(xyz, 3));
    geom.setAttribute('aColor', new THREE.BufferAttribute(colors, 4, true));
    geom.setIndex(new THREE.BufferAttribute(triangles, 1));
    return { object: new THREE.Mesh(geom, SHARED_MESH_MATERIAL), disposables: [geom], kind: 'mesh' };
  }

  private buildLinesRun(pieces: readonly Extract<Piece, { kind: 'lines' }>[], start: number, end: number): MadePiece | null {
    let totalSegs = 0;
    for (let k = start; k < end; k++) {
      totalSegs += Math.floor(pieces[k]!.xyz.length / 6);
    }
    if (totalSegs === 0) return null;

    const totalVerts = totalSegs * 6;
    const pos = new Float32Array(totalVerts * 3);
    const endAttr = new Float32Array(totalVerts * 3);
    const side = new Float32Array(totalVerts);
    const width = new Float32Array(totalVerts);
    const colors = new Uint8Array(totalVerts * 4);

    let v = 0;
    const put = (
      ax: number,
      ay: number,
      az: number,
      bx: number,
      by: number,
      bz: number,
      s: number,
      w: number,
      r: number,
      g: number,
      b: number,
      a: number,
    ): void => {
      const o3 = v * 3;
      pos[o3] = ax;
      pos[o3 + 1] = ay;
      pos[o3 + 2] = az;
      endAttr[o3] = bx;
      endAttr[o3 + 1] = by;
      endAttr[o3 + 2] = bz;
      side[v] = s;
      width[v] = w;
      const o4 = v * 4;
      colors[o4] = r;
      colors[o4 + 1] = g;
      colors[o4 + 2] = b;
      colors[o4 + 3] = a;
      v++;
    };

    for (let k = start; k < end; k++) {
      const p = pieces[k]!;
      const segs = Math.floor(p.xyz.length / 6);
      if (segs === 0) continue;
      const w = Math.max(0.5, p.widthPx);
      const [r, g, b, a] = rgbaBytes(p.rgba);
      for (let i = 0; i < segs; i++) {
        const src = i * 6;
        const ax = p.xyz[src]!;
        const ay = p.xyz[src + 1]!;
        const az = p.xyz[src + 2]!;
        const bx = p.xyz[src + 3]!;
        const by = p.xyz[src + 4]!;
        const bz = p.xyz[src + 5]!;
        // Two triangles forming a quad expanded perpendicular to the segment.
        put(ax, ay, az, bx, by, bz, -1, w, r, g, b, a);
        put(bx, by, bz, ax, ay, az, 1, w, r, g, b, a);
        put(bx, by, bz, ax, ay, az, -1, w, r, g, b, a);
        put(ax, ay, az, bx, by, bz, -1, w, r, g, b, a);
        put(ax, ay, az, bx, by, bz, 1, w, r, g, b, a);
        put(bx, by, bz, ax, ay, az, 1, w, r, g, b, a);
      }
    }

    const geom = new THREE.BufferGeometry();
    geom.setAttribute('position', new THREE.BufferAttribute(pos, 3));
    geom.setAttribute('aEnd', new THREE.BufferAttribute(endAttr, 3));
    geom.setAttribute('aSide', new THREE.BufferAttribute(side, 1));
    geom.setAttribute('aWidth', new THREE.BufferAttribute(width, 1));
    geom.setAttribute('aColor', new THREE.BufferAttribute(colors, 4, true));
    return { object: new THREE.Mesh(geom, this.lineMaterial), disposables: [geom], kind: 'lines' };
  }

  private buildPointsRun(pieces: readonly Extract<Piece, { kind: 'points' }>[], start: number, end: number): MadePiece | null {
    let totalPts = 0;
    for (let k = start; k < end; k++) {
      totalPts += Math.floor(pieces[k]!.xyz.length / 3);
    }
    if (totalPts === 0) return null;

    const pos = new Float32Array(totalPts * 3);
    const sizes = new Float32Array(totalPts);
    const colors = new Uint8Array(totalPts * 4);
    let offset = 0;
    for (let k = start; k < end; k++) {
      const p = pieces[k]!;
      const count = Math.floor(p.xyz.length / 3);
      if (count === 0) continue;
      pos.set(p.xyz.subarray(0, count * 3), offset * 3);
      sizes.fill(Math.max(1, p.sizePx), offset, offset + count);
      fillColorBytes(colors, offset * 4, count, p.rgba);
      offset += count;
    }

    const geom = new THREE.BufferGeometry();
    geom.setAttribute('position', new THREE.BufferAttribute(pos, 3));
    geom.setAttribute('aSize', new THREE.BufferAttribute(sizes, 1));
    geom.setAttribute('aColor', new THREE.BufferAttribute(colors, 4, true));
    return { object: new THREE.Points(geom, SHARED_POINT_MATERIAL), disposables: [geom], kind: 'points' };
  }

  private buildText(piece: Extract<Piece, { kind: 'text' }>): MadePiece {
    const cached = getCachedText(piece.text, piece.align, piece.rgba);
    const alignBits = piece.align & 3;
    const quad = alignBits === 1 ? TEXT_QUAD_CENTER : alignBits === 2 ? TEXT_QUAD_RIGHT : TEXT_QUAD_LEFT;
    const mesh = new THREE.Mesh(quad, cached.material);
    const h = Math.max(0.01, piece.sizeFt * 1.5);
    mesh.position.set(piece.at[0], piece.at[1], piece.at[2]);
    mesh.scale.set(h * cached.widthRatio, h, 1);
    return { object: mesh, disposables: [], kind: 'text', billboard: true };
  }

  private buildPanel(piece: Extract<Piece, { kind: 'panel' }>): MadePiece {
    const [cx, cy, cz] = piece.corner;
    const [rx, ry, rz] = piece.right;
    const [ux, uy, uz] = piece.up;
    const pos = new Float32Array([
      cx, cy, cz,
      cx + rx, cy + ry, cz + rz,
      cx + rx + ux, cy + ry + uy, cz + rz + uz,
      cx, cy, cz,
      cx + rx + ux, cy + ry + uy, cz + rz + uz,
      cx + ux, cy + uy, cz + uz,
    ]);
    const uv = new Float32Array([0, 0, 1, 0, 1, 1, 0, 0, 1, 1, 0, 1]);
    const geom = new THREE.BufferGeometry();
    geom.setAttribute('position', new THREE.BufferAttribute(pos, 3));
    geom.setAttribute('uv', new THREE.BufferAttribute(uv, 2));
    return { object: new THREE.Mesh(geom, this.panelMaterial), disposables: [geom], kind: 'panel' };
  }
}

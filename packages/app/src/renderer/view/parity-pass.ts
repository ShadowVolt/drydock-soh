// SPDX-License-Identifier: MIT
// The parity check's GPU half: each probed face drawn alone, with a probe copy of its own material (PaintedMaterial's
// DRYDOCK_PROBE branch: the map read at the probe UV at level 0, the paint mixed, lit by a fixed light factor in place
// of the view's lights, as the game combines them), into a plain render target,
// and the pixel at the centre of its roomiest triangle's inner circle read back. Drawing one face at a time leaves out what a whole-view
// readback brings in: mip levels picked by screen size, occlusion and coplanar decals fighting, antialiasing at edges,
// the view's own lights and blending. Each probe gets its own 9 x 9 tile of one target, read back once for the part.
import * as THREE from 'three';
import { PAINT_ATTRIBUTE, PROBE_UV_ATTRIBUTE, PaintedMaterial } from './painted-material';
import { GLOW_ATTRIBUTE } from './game-light';
import type { GpuProbe } from '../../shared/face-parity';
import type { ShipScene } from './ship-scene';

/** A probe's tile, in pixels: odd, so its centre pixel's centre is the framed triangle's centroid. */
const TILE = 9;

/**
 * The probe mesh of one face: its drawn triangles copied from the part's buffer, with `uv` at every corner, and at every
 * corner the mean glow of its first drawn triangle's corners (core's vertexGlow, taken over the triangle its probe UV
 * comes from), so the pixel read has the glow core compares whichever triangle it lies in.
 */
export function probeGeometry(src: THREE.BufferGeometry, tris: readonly number[], uv: readonly [number, number]): THREE.BufferGeometry {
  const n = 3 * tris.length;
  const pos = new Float32Array(3 * n), nor = new Float32Array(3 * n), paint = new Float32Array(4 * n), uvs = new Float32Array(2 * n), glow = new Float32Array(3 * n);
  const p = src.getAttribute('position') as THREE.BufferAttribute;
  const no = src.getAttribute('normal') as THREE.BufferAttribute;
  const pa = src.getAttribute(PAINT_ATTRIBUTE) as THREE.BufferAttribute;
  const gl = src.getAttribute(GLOW_ATTRIBUTE) as THREE.BufferAttribute | undefined;
  const mean = [0, 0, 0];
  if (gl && tris.length) for (let c = 0; c < 3; c++) for (let a = 0; a < 3; a++) mean[a] = mean[a]! + gl.getComponent(3 * tris[0]! + c, a) / 3;
  let k = 0;
  for (const t of tris) {
    for (let c = 0; c < 3; c++, k++) {
      const v = 3 * t + c;
      for (let a = 0; a < 3; a++) {
        pos[3 * k + a] = p.getComponent(v, a);
        nor[3 * k + a] = no.getComponent(v, a);
      }
      for (let a = 0; a < 4; a++) paint[4 * k + a] = pa.getComponent(v, a);
      uvs[2 * k] = uv[0];
      uvs[2 * k + 1] = uv[1];
      glow.set(mean, 3 * k);
    }
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.BufferAttribute(pos, 3));
  g.setAttribute('normal', new THREE.BufferAttribute(nor, 3));
  g.setAttribute(PAINT_ATTRIBUTE, new THREE.BufferAttribute(paint, 4));
  g.setAttribute(GLOW_ATTRIBUTE, new THREE.BufferAttribute(glow, 3));
  // The map's own uv attribute too (three's shader asks for it with a map), the same probe UV.
  g.setAttribute('uv', new THREE.BufferAttribute(uvs, 2));
  g.setAttribute(PROBE_UV_ATTRIBUTE, new THREE.BufferAttribute(uvs.slice(), 2));
  return g;
}

/** float32's relative step (2^-23): the GPU holds positions at this precision. */
const F32_STEP = 2 ** -23;
/** An inner circle narrower than this many float32 steps at the triangle's coordinates is no area at all. */
const DEGENERATE_STEPS = 64;

/**
 * An orthographic camera on the roomiest of `g`'s triangles (the widest inner circle; every triangle carries the same
 * probe UV, so any shows the face's colour): looking at that circle's centre along the triangle's drawn normal from its
 * front, framed on the circle, so a TILE-square target's centre pixel lies well inside the triangle however thin it is.
 * Null when every triangle is truly degenerate: an inner circle under DEGENERATE_STEPS float32 steps at its
 * coordinates (three corners in a line, as the slivers some community meshes hold), which shows nothing on screen either.
 */
export function probeCamera(g: THREE.BufferGeometry): THREE.OrthographicCamera | null {
  const p = g.getAttribute('position') as THREE.BufferAttribute;
  const a = new THREE.Vector3(), b = new THREE.Vector3(), c = new THREE.Vector3();
  let best: { r: number; centre: THREE.Vector3; n: THREE.Vector3 } | null = null;
  for (let t = 0; t < p.count / 3; t++) {
    a.fromBufferAttribute(p, 3 * t);
    b.fromBufferAttribute(p, 3 * t + 1);
    c.fromBufferAttribute(p, 3 * t + 2);
    // three's front is counter-clockwise: (b - a) x (c - a) points out of the drawn side.
    const cross = new THREE.Vector3().subVectors(b, a).cross(new THREE.Vector3().subVectors(c, a));
    const la = b.distanceTo(c), lb = c.distanceTo(a), lc = a.distanceTo(b);
    const perimeter = la + lb + lc;
    const r = perimeter > 0 ? cross.length() / perimeter : 0; // inradius: area / half the perimeter
    const reach = Math.max(...[a, b, c].flatMap((v) => [Math.abs(v.x), Math.abs(v.y), Math.abs(v.z)]), 1);
    if (!(r > DEGENERATE_STEPS * F32_STEP * reach) || (best && r <= best.r)) continue;
    const centre = new THREE.Vector3().addScaledVector(a, la).addScaledVector(b, lb).addScaledVector(c, lc).divideScalar(perimeter);
    best = { r, centre, n: cross.normalize() };
  }
  if (!best) return null;
  const { r, centre, n } = best;
  g.computeBoundingSphere();
  const reach = g.boundingSphere!.center.distanceTo(centre) + g.boundingSphere!.radius;
  const dist = reach + 1;
  const cam = new THREE.OrthographicCamera(-r, r, r, -r, dist * 1e-3, dist + reach + 1);
  cam.position.copy(centre).addScaledVector(n, dist);
  // Any up not along the normal.
  cam.up.copy(Math.abs(n.z) < 0.9 ? new THREE.Vector3(0, 0, 1) : new THREE.Vector3(0, 1, 0));
  cam.lookAt(centre);
  cam.updateMatrixWorld();
  cam.updateProjectionMatrix();
  return cam;
}

/**
 * Each probe's face of part `part` drawn alone with a probe copy of its own material into its own TILE x TILE tile of a
 * plain render target (no colour conversion: the probe branch writes stored values), lit by light factor `light` (1:
 * the colour before lighting; compareGpuColours compares with core's litFaceColour of the same), read at the tile's centre: 0-255
 * RGB; rgb null for a face whose every triangle is truly degenerate (probeCamera; left out, not compared); null for a face not
 * drawn. The renderer's target, viewport, scissor and clear colour are put back after.
 */
export function gpuFaceColours(
  r: THREE.WebGLRenderer,
  scene: ShipScene,
  part: number,
  probes: readonly { face: number; uv: readonly [number, number] }[],
  light = 1,
): GpuProbe[] {
  if (!probes.length) return [];
  const cols = Math.min(probes.length, 32);
  const rows = Math.ceil(probes.length / cols);
  const target = new THREE.WebGLRenderTarget(cols * TILE, rows * TILE, { depthBuffer: true });
  const world = new THREE.Scene();
  const before = { target: r.getRenderTarget(), colour: r.getClearColor(new THREE.Color()), alpha: r.getClearAlpha(), autoClear: r.autoClear };
  const drawn: boolean[] = [];
  const thin: boolean[] = [];
  try {
    r.autoClear = false;
    // Clear to nothing (alpha 0): a pixel the face missed reads back with alpha 0.
    r.setClearColor(new THREE.Color(), 0);
    target.scissorTest = true;
    probes.forEach((probe, i) => {
      drawn[i] = false;
      const d = scene.faceDrawing(part, probe.face);
      if (!d) return;
      const geometry = probeGeometry(d.mesh.geometry, d.tris, probe.uv);
      const cam = probeCamera(geometry);
      if (!cam) {
        thin[i] = true;
        return void geometry.dispose();
      }
      const material = d.material.clone() as PaintedMaterial;
      material.defines = { ...(material.defines ?? {}), DRYDOCK_PROBE: '' };
      material.probeLight = light;
      // Drawn whole: no cut view's planes, the face's own side only (the camera is on its front).
      material.clippingPlanes = null;
      material.needsUpdate = true;
      const mesh = new THREE.Mesh(geometry, material);
      mesh.frustumCulled = false;
      world.add(mesh);
      const x = (i % cols) * TILE, y = Math.floor(i / cols) * TILE;
      target.viewport.set(x, y, TILE, TILE);
      target.scissor.set(x, y, TILE, TILE);
      r.setRenderTarget(target);
      r.clear(true, true, false);
      r.render(world, cam);
      world.remove(mesh);
      geometry.dispose();
      material.dispose();
      drawn[i] = true;
    });
    const px = new Uint8Array(4 * cols * TILE * rows * TILE);
    r.readRenderTargetPixels(target, 0, 0, cols * TILE, rows * TILE, px);
    const half = (TILE - 1) / 2;
    return probes.map((probe, i): GpuProbe => {
      if (thin[i]) return { face: probe.face, rgb: null };
      if (!drawn[i]) return null;
      const x = (i % cols) * TILE + half, y = Math.floor(i / cols) * TILE + half;
      const o = 4 * (y * cols * TILE + x);
      // Alpha 0: nothing was drawn there (the texel was discarded, or the pixel missed the face).
      if (px[o + 3] === 0) return null;
      return { face: probe.face, rgb: [px[o]!, px[o + 1]!, px[o + 2]!] };
    });
  } finally {
    r.setRenderTarget(before.target);
    r.setClearColor(before.colour, before.alpha);
    r.autoClear = before.autoClear;
    target.dispose();
  }
}

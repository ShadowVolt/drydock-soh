// SPDX-License-Identifier: MIT
// Which parts show inside a screen box, for object mode's box select: one render of the parts with each part's id
// packed into its colour, read back over the box. A part counts when at least one of its pixels is in sight there, so a
// part wholly behind another is not taken, as Blender's box select in solid shading.
//
// Prior art: the selection buffer of OpenGL-era editors (colour-ID picking: each object drawn in a flat colour that
// encodes its id, into an offscreen buffer read back once). depth-pass.ts does the same kind of render for edit mode.
//
// A face whose image is fully transparent is left out of the render, as the game draws nothing there, and with one texture
// alone (ShipScene.setOnly) so is the glass round it: a box takes what shows. The id colours are clipped by the scene's clip
// planes (ShipScene.clipPlanes) as the drawn parts are.
import * as THREE from 'three';
import type { ShipScene } from './ship-scene';

/**
 * What a part's mesh is drawn with in a pass that stands in for its looks: `solid` for each look the game draws, `hidden`
 * for each look whose image is fully clear (ShipScene.seesThrough), which it draws nothing for. A buffer that isn't
 * grouped by look takes `solid` whole. Shared by the id pass and the depth pass.
 */
export function passMaterials(was: THREE.Material | THREE.Material[], clear: (look: number) => boolean, solid: THREE.Material, hidden: THREE.Material): THREE.Material | THREE.Material[] {
  return Array.isArray(was) ? was.map((_, i) => (clear(i) ? hidden : solid)) : solid;
}

/** Part `id`'s colour in the id render: id + 1 in 24 bits, red the low byte. 0 (black) is no part. */
export function idColour(id: number): [number, number, number] {
  const n = id + 1;
  return [n & 0xff, (n >> 8) & 0xff, (n >> 16) & 0xff];
}

/**
 * Part `id`'s flat material for the id render: its id colour as stored, in the working (linear) space, so the render
 * target takes it unchanged, byte for byte; front faces only; clipped by `clip` as the drawn parts are.
 */
export function idMaterial(id: number, clip: readonly THREE.Plane[]): THREE.MeshBasicMaterial {
  const [r, g, b] = idColour(id);
  return new THREE.MeshBasicMaterial({ color: new THREE.Color(r / 255, g / 255, b / 255), side: THREE.FrontSide, toneMapped: false, clippingPlanes: [...clip] });
}

/** The part ids in RGBA bytes read back from the id render (id + 1 packed in RGB, 0 empty), each once, in the order first met. */
export function idsInPixels(rgba: Uint8Array): number[] {
  const seen = new Set<number>();
  for (let o = 0; o + 3 < rgba.length; o += 4) {
    const n = rgba[o]! | (rgba[o + 1]! << 8) | (rgba[o + 2]! << 16);
    if (n !== 0) seen.add(n - 1);
  }
  return [...seen];
}

/**
 * The parts with a pixel in sight inside `rect` ([x0, y0, x1, y1], CSS pixels from the canvas's top left, either
 * corner first): one render of the scene's parts in their id colours at the renderer's CSS size, read back over the
 * rect alone. The camera must be placed for the view (Viewport.placedCamera). Parts in `skip` (locked ones, drawn but
 * not to be picked) draw nothing in the render, so a box takes the parts behind them as a click does.
 */
export function partsInRect(r: THREE.WebGLRenderer, scene: ShipScene, camera: THREE.Camera, rect: readonly [number, number, number, number], skip: ReadonlySet<number> = new Set()): number[] {
  const size = r.getSize(new THREE.Vector2());
  const w = Math.max(1, Math.round(size.x));
  const h = Math.max(1, Math.round(size.y));
  const x0 = Math.max(0, Math.floor(Math.min(rect[0], rect[2])));
  const x1 = Math.min(w, Math.ceil(Math.max(rect[0], rect[2])));
  const y0 = Math.max(0, Math.floor(Math.min(rect[1], rect[3])));
  const y1 = Math.min(h, Math.ceil(Math.max(rect[1], rect[3])));
  if (x1 <= x0 || y1 <= y0) return [];
  const target = new THREE.WebGLRenderTarget(w, h, { type: THREE.UnsignedByteType, format: THREE.RGBAFormat, depthBuffer: true });
  const hidden = new THREE.MeshBasicMaterial({ visible: false });
  const made: THREE.Material[] = [hidden];
  const restore: (() => void)[] = [];
  for (const id of scene.ids()) {
    const mesh = scene.object(id) as THREE.Mesh | null;
    if (!mesh) continue;
    const was = mesh.material;
    restore.push(() => {
      mesh.material = was;
    });
    const flat = idMaterial(id, scene.clipPlanes());
    if (scene.only) scene.cutForPass(flat);
    made.push(flat);
    // A drawn buffer grouped by look keeps its groups: a look whose image is fully clear draws nothing, as in the game.
    mesh.material = skip.has(id) ? hidden : passMaterials(was, (i) => scene.seesThrough(id, i) || (scene.only && scene.glassLook(id, i)), flat, hidden);
  }
  const bytes = new Uint8Array((x1 - x0) * (y1 - y0) * 4);
  const before = r.getRenderTarget();
  const clear = r.getClearColor(new THREE.Color());
  const clearAlpha = r.getClearAlpha();
  try {
    r.setRenderTarget(target);
    r.setClearColor(new THREE.Color(0, 0, 0), 0); // packs to 0: no part
    r.clear(true, true, false);
    r.render(scene.root, camera);
    // Row 0 of the target is the bottom of the view.
    r.readRenderTargetPixels(target, x0, h - y1, x1 - x0, y1 - y0, bytes);
  } finally {
    r.setRenderTarget(before);
    r.setClearColor(clear, clearAlpha);
    for (const back of restore) back();
    target.dispose();
    for (const m of made) m.dispose();
  }
  return idsInPixels(bytes);
}

// SPDX-License-Identifier: MIT
// window.drydockTest: what the smoke's parity cases read from the page, set only when main started it with
// DRYDOCK_TEST_HOOKS=1 (window.drydock.testHooks). Each call reads the view as it is now and changes nothing.
import type * as THREE from 'three';
import { toWire, type GpuProbe, type ViewFaceColour } from '../shared/face-parity';
import { viewFaceColours, type PixelReader } from './view/face-parity';
import type { EditMode } from './model/edit-mode';
import { ownBox } from './view/part-rows';
import type { ViewPane } from './view/view-pane';
import type { Viewport } from './view/viewport';
import type { Orbit } from './view/camera-math';
import type { InteriorAsk } from '../shared/interior-protocol';
import { interiorNow } from './interior/actions';
import { currentUvEditor } from './surface/uv-editor';
import { DISPLAY_KINDS, uvDisplaysNow } from './view/uv-displays';

export interface DrydockTest {
  /** Part `part`'s faces as the view holds them (renderer/view/face-parity.ts), at core's probe UVs. */
  viewFaceColours(part: number, uvs: ([number, number] | null)[]): (ViewFaceColour | null)[];
  /**
   * viewFaceColours for many parts at once, as one string each way (Playwright passes tens of thousands of small objects
   * far slower): `jobs` is JSON of { part, uvs }[]; the answer is toWire of the lists, non-finite numbers kept.
   */
  viewFaceColoursWire(jobs: string): string;
  /** The ids of the parts the view draws now. */
  drawnParts(): number[];
  /** The ship's name, its rooms record as JSON whichever tab shows, and where its parts are: a number that is another as soon as one moves or changes its size. */
  ship(): { name: string; record: string; places: number };
  /** Draws every part of the design shown again from nothing, as at an open: what a picture kept up by steps is held against. */
  drawAfresh(): void;
  /**
   * The ms each of `n` draws of the view takes as it stands, the graphics card's work waited for (one pixel read back), so
   * not held to the screen's rate as frame intervals are; null without WebGL.
   */
  drawTimes(n: number): number[] | null;
  /** Which way the picture drawn last looked: the camera's own, Preview's eye too. */
  toward(): [number, number, number];
  /** Library textures not arrived plus palette images not decoded: the check waits for 0. */
  texturesPending(): number;
  /** The view drawn now, and each look material's program checked against the material (face-parity.ts liveProgramProblems); null without WebGL. */
  liveProgram(): { checked: number; undrawn: number; problems: string[] } | null;
  /** The GPU half (renderer/view/parity-pass.ts) under light factor `light` (default 1: the colour before lighting); null without WebGL. */
  gpuFaceColours(part: number, probes: { face: number; uv: [number, number] }[], light?: number): GpuProbe[] | null;
  /**
   * The view drawn now with the camera at `orbit`, as on screen (the scene's own lights), and the canvas's pixel at each
   * world point of `points`, 0-255 (null off the canvas); with the eye's place and back (unit, toward the viewer). Null
   * without WebGL. Leaves the camera at `orbit`.
   */
  litPixels(orbit: Orbit, points: [number, number, number][]): { rgb: ([number, number, number] | null)[]; eye: [number, number, number]; back: [number, number, number] } | null;
  /**
   * The Surface tab's UV editor as it is now (Surface B Task 4): its corners shown and picked, faces, layer, draws; null
   * while it is closed. `sel`: the picked faces on the picked texture row; `hidden`: the picked faces on other textures.
   */
  uvEditor(): { corners: number; picked: number; faces: number; layer: string; draws: number; sel: unknown; hidden: unknown; islands: number | null } | null;
  /** The view's UV displays (Task 6): whether the worker is still at it (even before the busy mark shows), and what is drawn; null while the Surface tab is not shown. */
  uvDisplays(): { busy: boolean; drawn: { faces: number; breaks: number; dashed: number }; on: string[] } | null;
  /** Where world point `p` is drawn in the view, CSS px from the canvas's top left (to aim a click at a face). */
  project(p: [number, number, number]): [number, number];
  /**
   * The body that edit mode works on: which, its points, lines and areas by their ids with the places of the points and of each line's ends, and what is picked, by id. Null
   * while edit mode is off or the part keeps no lines.
   */
  body(): BodyNow | null;
  /** The Interior tab as it is now: the picked rooms and joint, the floor shown, the open tool, and the design's rooms record as JSON; null while it is away. */
  interior(): { rooms: readonly string[]; link: string | null; floor: number | null; tool: string | null; record: string } | null;
  /** A question of the Interior tab's to the document worker, answered as the panels get it. */
  askInterior(ask: InteriorAsk): Promise<unknown>;
  /** Where UV `uv` is drawn in the UV editor, CSS px from its canvas's top left; null while it is closed. */
  uvToPx(uv: [number, number]): [number, number] | null;
  /** The UV editor's canvas: Repeat, the box the texture quad covers and the box the pane shows, both in UV [u0, v0, u1, v1]; null while it is closed. */
  uvCanvas(): { repeat: boolean | 'along'; quad: number[]; view: number[]; size: [number, number] } | null;
}

/** What DrydockTest.body answers. */
export interface BodyNow {
  readonly subject: { readonly part: number; readonly cut: number | null };
  readonly points: readonly { readonly id: number; readonly at: readonly [number, number, number]; readonly corner: boolean }[];
  readonly lines: readonly { readonly id: number; readonly ends: readonly [number, number]; readonly straight: boolean; readonly hard: boolean }[];
  readonly areas: readonly { readonly id: number; readonly ring: readonly number[] }[];
  readonly picked: { readonly mode: 'points' | 'edges' | 'faces'; readonly ids: readonly number[] };
}

/** What `body` answers for edit mode `edit`. The places are the ship's, as they are drawn and as an edit names them. */
export function bodyNow(edit: Pick<EditMode, 'body' | 'selection'>): BodyNow | null {
  const { subject, shape, view } = edit.body;
  const s = edit.selection;
  if (!subject || !shape || !view || !s) return null;
  const { ids, areas } = s.topology;
  const at = new Map(Array.from(view.pointIds, (id, i) => [id, [view.points[3 * i]!, view.points[3 * i + 1]!, view.points[3 * i + 2]!] as const]));
  const of: ArrayLike<number> = (s.mode === 'points' ? ids?.points : s.mode === 'edges' ? ids?.lines : areas) ?? [];
  return {
    subject,
    points: shape.points.map((p) => ({ id: p.id, at: at.get(p.id) ?? p.at, corner: p.corner === true })),
    lines: shape.lines.map((l) => ({ id: l.id, ends: l.ends, straight: l.straight === true, hard: l.hard === true })),
    areas: shape.areas.map((a) => ({ id: a.id, ring: a.ring })),
    picked: { mode: s.mode, ids: s.picked.map((i) => of[i]!) },
  };
}

declare global {
  interface Window {
    drydockTest?: DrydockTest;
  }
}

/**
 * A PixelReader for the page: a DataTexture's own bytes, or a decoded image (an ImageBitmap) drawn to an
 * OffscreenCanvas and read back, kept per texture and its version for the reader's life (a texture given new pixels
 * is read again). A 2D canvas holds pixels premultiplied, so a texel with alpha below 255 reads back rounded (the
 * check's tolerance allows for it).
 */
function pageReader(): PixelReader {
  const seen = new WeakMap<THREE.Texture, { version: number; got: ReturnType<PixelReader> }>();
  return (tex) => {
    const had = seen.get(tex);
    if (had && had.version === tex.version) return had.got;
    let got: ReturnType<PixelReader> = null;
    const img = tex.image as { data?: Uint8Array; width?: number; height?: number } | ImageBitmap | null;
    if (img && 'data' in img && img.data && img.width && img.height) got = { w: img.width, h: img.height, px: img.data };
    else if (img && typeof ImageBitmap !== 'undefined' && img instanceof ImageBitmap && img.width && img.height) {
      const c = new OffscreenCanvas(img.width, img.height);
      const g = c.getContext('2d', { willReadFrequently: true });
      if (g) {
        g.drawImage(img, 0, 0);
        got = { w: img.width, h: img.height, px: g.getImageData(0, 0, img.width, img.height).data };
      }
    }
    seen.set(tex, { version: tex.version, got });
    return got;
  };
}

/** Sets window.drydockTest over the view's scene and viewport. */
export function installTestHooks(view: ViewPane): void {
  // One reader for the hook's life: each image is read back once, not once per part.
  const read = pageReader();
  window.drydockTest = {
    viewFaceColours: (part, uvs) => viewFaceColours(view.scene, part, uvs, read),
    viewFaceColoursWire: (jobs) => toWire((JSON.parse(jobs) as { part: number; uvs: ([number, number] | null)[] }[]).map((j) => viewFaceColours(view.scene, j.part, j.uvs, read))),
    liveProgram: () => view.viewport.liveProgram(),
    drawnParts: () => view.scene.ids(),
    ship: () => {
      const { design, companion } = view.host;
      const places = view.scene.ids().reduce((sum, id) => {
        const b = ownBox(design, id);
        return b ? [...b.min, ...b.max].reduce((n, x, i) => n + x * (i + 1), sum + id) : sum;
      }, 0);
      return { name: design.name ?? '', record: JSON.stringify(companion.rooms ?? null), places: Math.round(places * 1000) };
    },
    drawAfresh: () => {
      view.scene.applyChange(view.host.design, null);
      view.scene.setShown(view.shown.snapSkip());
      view.highlight();
      view.viewport.render();
    },
    drawTimes: (n) => {
      const v = view.viewport;
      const gl = v.gl?.getContext();
      if (!gl) return null;
      const px = new Uint8Array(4);
      return Array.from({ length: n }, () => {
        const t = performance.now();
        v.render();
        gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px);
        return performance.now() - t;
      });
    },
    toward: () => {
      const e = view.viewport.camera.matrixWorld.elements;
      return [-e[8]!, -e[9]!, -e[10]!];
    },
    texturesPending: () => view.scene.texturesPending(),
    gpuFaceColours: (part, probes, light) => view.viewport.gpuFaceColours(part, probes, light ?? 1),
    litPixels: (orbit, points) => litPixels(view.viewport, orbit, points),
    uvEditor: () => currentUvEditor()?.state() ?? null,
    uvDisplays: () => {
      const x = uvDisplaysNow();
      return x ? { busy: x.working(), drawn: { ...x.drawn }, on: DISPLAY_KINDS.filter((k) => x.on(k)) } : null;
    },
    project: (p) => view.viewport.project(p),
    body: () => bodyNow(view.edit),
    interior: () => {
      const d = interiorNow();
      return d && { rooms: d.state.rooms, link: d.state.link, floor: d.state.floor, tool: d.state.tool, record: JSON.stringify(d.host().companion.rooms ?? null) };
    },
    askInterior: async (ask) => interiorNow()?.host().interior(ask) ?? null,
    uvToPx: (uv) => currentUvEditor()?.uvCanvas.toPx(uv) ?? null,
    uvCanvas: () => {
      const c = currentUvEditor()?.uvCanvas;
      if (!c) return null;
      const p = c.field.geometry.getAttribute('position');
      const [w, h] = c.sizePx;
      const [a, b] = [c.toUv([0, h]), c.toUv([w, 0])];
      return { repeat: c.repeat, quad: [p.getX(0), p.getY(0), p.getX(2), p.getY(2)], view: [a[0], a[1], b[0], b[1]], size: [w, h] };
    },
  };
}

/** DrydockTest.litPixels: drawn and read in the same task, so the drawing buffer still holds the frame. */
function litPixels(v: Viewport, orbit: Orbit, points: [number, number, number][]): ReturnType<DrydockTest['litPixels']> {
  const r = v.gl;
  if (!r) return null;
  v.orbit = orbit;
  v.render();
  const gl = r.getContext();
  const ratio = r.getPixelRatio();
  const w = gl.drawingBufferWidth, h = gl.drawingBufferHeight;
  const px = new Uint8Array(4);
  const rgb = points.map((p): [number, number, number] | null => {
    const [cx, cy] = v.project(p);
    const x = Math.floor(cx * ratio), y = h - 1 - Math.floor(cy * ratio);
    if (!(x >= 0 && x < w && y >= 0 && y < h)) return null;
    gl.readPixels(x, y, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px);
    return [px[0]!, px[1]!, px[2]!];
  });
  const cam = v.placedCamera();
  const { toward } = v.basis();
  return { rgb, eye: [cam.position.x, cam.position.y, cam.position.z], back: [toward[0], toward[1], toward[2]] };
}

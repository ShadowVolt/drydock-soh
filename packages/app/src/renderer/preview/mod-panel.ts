// SPDX-License-Identifier: MIT
// A mod's panel picture: its steps painted on a canvas, and the canvas on the face, lit by itself, or on a rectangle in the display's scene (mod-scene.ts, the piece 'panel'). The hook paints the same steps with QPainter (hook/src/draw/panel.cpp of the mods' repository); how each looks is in api/osm.h
// there: round line ends, even-odd shapes, Arial, y on the line the letters stand on.
import * as THREE from 'three';
import { PANEL_LONG_SIDE } from '../../shared/mods/limits';
import type { ShownDisplay, Steps } from '../../shared/mods/protocol';
import { threeOf } from './between';

const MIN_SIDE_PX = 16;
/** Small offset along the face normal so the picture doesn't z-fight with the painted face behind it. */
const LIFT_FT = 0.005;

/** PANEL_LONG_SIDE on the long side, the other by the face, 16 at the least: the same as the hook's panelSize. */
export function panelSize(widthFt: number, heightFt: number): readonly [w: number, h: number] {
  const w = Math.max(widthFt, 1e-6);
  const h = Math.max(heightFt, 1e-6);
  if (w >= h) return [PANEL_LONG_SIDE, Math.max(MIN_SIDE_PX, Math.round((PANEL_LONG_SIDE * h) / w))];
  return [Math.max(MIN_SIDE_PX, Math.round((PANEL_LONG_SIDE * w) / h)), PANEL_LONG_SIDE];
}

function cssRgba(rgba: number): string {
  const c = rgba >>> 0;
  const r = (c >>> 24) & 0xff;
  const g = (c >>> 16) & 0xff;
  const b = (c >>> 8) & 0xff;
  const a = (c & 0xff) / 255;
  return `rgba(${r},${g},${b},${a})`;
}

function roundedRect(on: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D, x: number, y: number, w: number, h: number, radius: number): void {
  const r = Math.max(0, Math.min(radius, Math.abs(w) / 2, Math.abs(h) / 2));
  on.beginPath();
  if (r <= 0) {
    on.rect(x, y, w, h);
    return;
  }
  const left = w >= 0 ? x : x + w;
  const top = h >= 0 ? y : y + h;
  const aw = Math.abs(w);
  const ah = Math.abs(h);
  on.moveTo(left + r, top);
  on.lineTo(left + aw - r, top);
  on.quadraticCurveTo(left + aw, top, left + aw, top + r);
  on.lineTo(left + aw, top + ah - r);
  on.quadraticCurveTo(left + aw, top + ah, left + aw - r, top + ah);
  on.lineTo(left + r, top + ah);
  on.quadraticCurveTo(left, top + ah, left, top + ah - r);
  on.lineTo(left, top + r);
  on.quadraticCurveTo(left, top, left + r, top);
  on.closePath();
}

function makeScratchCanvas(w: number, h: number): HTMLCanvasElement | OffscreenCanvas | null {
  if (typeof document !== 'undefined' && typeof document.createElement === 'function') {
    const c = document.createElement('canvas');
    c.width = w;
    c.height = h;
    return c;
  }
  if (typeof OffscreenCanvas !== 'undefined') return new OffscreenCanvas(w, h);
  return null;
}

export function paint(on: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D, w: number, h: number, steps: Steps): void {
  on.clearRect(0, 0, w, h);
  const groundAlpha = steps.ground & 0xff;
  if (groundAlpha !== 0) {
    on.fillStyle = cssRgba(steps.ground);
    on.fillRect(0, 0, w, h);
  }
  for (const step of steps.steps) {
    switch (step.kind) {
      case 'rect': {
        on.fillStyle = cssRgba(step.rgba);
        roundedRect(on, step.x, step.y, step.w, step.h, step.radius);
        on.fill();
        break;
      }
      case 'line': {
        on.strokeStyle = cssRgba(step.rgba);
        on.lineWidth = Math.max(0, step.width);
        on.lineCap = 'round';
        on.beginPath();
        on.moveTo(step.x1, step.y1);
        on.lineTo(step.x2, step.y2);
        on.stroke();
        break;
      }
      case 'shape': {
        if (step.xy.length < 6) break;
        on.fillStyle = cssRgba(step.rgba);
        on.beginPath();
        on.moveTo(step.xy[0]!, step.xy[1]!);
        for (let i = 2; i < step.xy.length; i += 2) on.lineTo(step.xy[i]!, step.xy[i + 1]!);
        on.closePath();
        on.fill('evenodd');
        break;
      }
      case 'text': {
        const bold = (step.align & 4) !== 0;
        const alignBits = step.align & 3;
        on.fillStyle = cssRgba(step.rgba);
        on.font = `${bold ? 'bold ' : ''}${Math.max(1, step.size)}px Arial, sans-serif`;
        on.textBaseline = 'alphabetic';
        on.textAlign = alignBits === 1 ? 'center' : alignBits === 2 ? 'right' : 'left';
        on.fillText(step.text, step.x, step.y);
        break;
      }
      case 'pixels': {
        const tmp = makeScratchCanvas(step.w, step.h);
        const ctx = tmp?.getContext('2d') as CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D | null;
        if (!tmp || !ctx) break;
        const clamped = new Uint8ClampedArray(step.px);
        const img = typeof ImageData !== 'undefined' ? new ImageData(clamped, step.w, step.h) : ctx.createImageData(step.w, step.h);
        if (img.data !== clamped) img.data.set(clamped);
        ctx.putImageData(img, 0, 0);
        on.drawImage(tmp as CanvasImageSource, 0, 0, w, h);
        break;
      }
    }
  }
}

function numArrayEqual(a: Float32Array | Uint8Array, b: Float32Array | Uint8Array): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

function stepsEqual(a: Steps | null, b: Steps): boolean {
  if (a === b) return true;
  if (!a || a.ground !== b.ground || a.steps.length !== b.steps.length) return false;
  for (let i = 0; i < a.steps.length; i++) {
    const sa = a.steps[i]!;
    const sb = b.steps[i]!;
    if (sa === sb) continue;
    if (sa.kind !== sb.kind) return false;
    switch (sa.kind) {
      case 'rect': {
        const rb = sb as Extract<Steps['steps'][number], { kind: 'rect' }>;
        if (sa.x !== rb.x || sa.y !== rb.y || sa.w !== rb.w || sa.h !== rb.h || sa.radius !== rb.radius || sa.rgba !== rb.rgba) return false;
        break;
      }
      case 'line': {
        const lb = sb as Extract<Steps['steps'][number], { kind: 'line' }>;
        if (sa.x1 !== lb.x1 || sa.y1 !== lb.y1 || sa.x2 !== lb.x2 || sa.y2 !== lb.y2 || sa.width !== lb.width || sa.rgba !== lb.rgba) return false;
        break;
      }
      case 'shape': {
        const sh = sb as Extract<Steps['steps'][number], { kind: 'shape' }>;
        if (sa.rgba !== sh.rgba || !numArrayEqual(sa.xy, sh.xy)) return false;
        break;
      }
      case 'text': {
        const tb = sb as Extract<Steps['steps'][number], { kind: 'text' }>;
        if (sa.x !== tb.x || sa.y !== tb.y || sa.size !== tb.size || sa.align !== tb.align || sa.rgba !== tb.rgba || sa.text !== tb.text) return false;
        break;
      }
      case 'pixels': {
        const pb = sb as Extract<Steps['steps'][number], { kind: 'pixels' }>;
        if (sa.w !== pb.w || sa.h !== pb.h || !numArrayEqual(sa.px, pb.px)) return false;
        break;
      }
    }
  }
  return true;
}

/** One panel in the world: a rectangle on the face, a hair before it so that the two don't flicker. In the frame of the ship. */
export class PanelDrawing {
  readonly object: THREE.Object3D = new THREE.Group();
  /** The canvas, for the scene. */
  readonly picture: THREE.Texture;

  private readonly canvas: HTMLCanvasElement | OffscreenCanvas | null;
  private readonly ctx: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D | null;
  private readonly geometry: THREE.PlaneGeometry;
  private readonly material: THREE.MeshBasicMaterial;
  private readonly mesh: THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial>;
  private showsOnFace: boolean;
  private hasPicture = false;
  private lastSteps: Steps | null = null;

  constructor(readonly display: ShownDisplay) {
    this.object.name = `mod panel ${display.id}`;
    this.object.matrixAutoUpdate = false;
    this.object.matrix.copy(threeOf(display.face.toShip));
    this.object.updateMatrixWorld(true);

    this.canvas = makeScratchCanvas(display.pxW, display.pxH);
    this.ctx = this.canvas ? (this.canvas.getContext('2d') as CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D | null) : null;
    this.picture = this.canvas ? new THREE.CanvasTexture(this.canvas as HTMLCanvasElement) : new THREE.Texture();
    this.picture.colorSpace = THREE.SRGBColorSpace;
    this.picture.minFilter = THREE.LinearFilter;
    this.picture.magFilter = THREE.LinearFilter;
    this.picture.needsUpdate = false;

    this.geometry = new THREE.PlaneGeometry(display.face.widthFt, display.face.heightFt);
    this.material = new THREE.MeshBasicMaterial({
      map: this.picture,
      transparent: true,
      depthWrite: false,
      side: THREE.DoubleSide,
    });
    this.mesh = new THREE.Mesh(this.geometry, this.material);
    this.mesh.position.z = LIFT_FT;
    this.mesh.raycast = () => undefined;
    this.mesh.visible = false;
    this.object.add(this.mesh);
    this.showsOnFace = !display.hologram;
  }

  /** Whether it lies on the face: not for a hologram, and not while the scene has a 'panel'. */
  onFace(on: boolean): void {
    this.showsOnFace = on && !this.display.hologram;
    this.mesh.visible = this.hasPicture && this.showsOnFace;
  }

  /** Another picture; the first makes it show. Skips painting when identical. */
  show(steps: Steps): void {
    if (this.hasPicture && stepsEqual(this.lastSteps, steps)) return;
    if (this.ctx) paint(this.ctx, this.display.pxW, this.display.pxH, steps);
    this.picture.needsUpdate = true;
    this.hasPicture = true;
    this.lastSteps = steps;
    this.mesh.visible = this.showsOnFace;
  }

  /** Lets go of its canvas, texture and material. */
  end(): void {
    this.lastSteps = null;
    this.object.removeFromParent();
    this.geometry.dispose();
    this.material.dispose();
    this.picture.dispose();
  }
}

// SPDX-License-Identifier: MIT
// A strip's picture large, on the lit strip's card: the strip runs on to the side as it does on the ship, with the outlines of the
// faces that lie on it. A piece, or the part of the sheet that holds all pieces, stands there by itself.
import type * as api from '@drydock-soh/core/api';
import { el } from './form';
import type { PictureOf } from './strips';

/** What to show: a region of the sheet in px, and with `runsOn` the lines of the faces on it (stripLines). */
export interface Region {
  readonly picture: PictureOf | null;
  /** The size the px are counted in. */
  readonly size: readonly [number, number];
  readonly rect: readonly [number, number, number, number];
  readonly runsOn: { readonly lines: Float32Array; readonly faces: number } | null;
}

/**
 * The outlines of the lit faces in px of the sheet, 4 numbers a line, from row `top` down. A face starts in the first copy of the
 * picture however far along the strip it is laid. The line between two lit faces that the picture runs on across is left out.
 */
export function stripLines(u: Pick<api.TrimUse, 'size' | 'edgeUv' | 'edgeOf'>, lit: Uint8Array, top: number): Float32Array {
  const [w, h] = u.size;
  const n = u.edgeOf.length / 3;
  const least = new Float64Array(lit.length).fill(Infinity);
  for (let e = 0; e < n; e++) {
    const f = u.edgeOf[e * 3]!;
    least[f] = Math.min(least[f]!, u.edgeUv[e * 4]!, u.edgeUv[e * 4 + 2]!);
  }
  const out: number[] = [];
  for (let e = 0; e < n; e++) {
    const f = u.edgeOf[e * 3]!, mate = u.edgeOf[e * 3 + 1]!;
    if (!lit[f] || (mate >= 0 && u.edgeOf[e * 3 + 2] && lit[mate])) continue;
    // A corner that lies on the side of the picture can be a hair before it.
    const turn = Math.floor(least[f]! + 1e-4);
    for (const o of [e * 4, e * 4 + 2]) out.push((u.edgeUv[o]! - turn) * w, (1 - u.edgeUv[o + 1]!) * h - top);
  }
  return Float32Array.from(out);
}

export class StripPicture {
  readonly element = el('canvas', 'sc-picture');
  private readonly watch: ResizeObserver | null;
  private img: HTMLImageElement | null = null;
  private url = '';
  private now: Region | null = null;

  constructor() {
    this.element.setAttribute('aria-hidden', 'true');
    this.watch = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(() => this.paint());
    this.watch?.observe(this.element);
  }

  show(r: Region): void {
    this.now = r;
    const url = r.picture?.url ?? '';
    if (url !== this.url) {
      this.url = url;
      this.img = null;
      if (url) {
        const img = (this.img = el('img'));
        img.addEventListener('load', () => this.img === img && this.paint());
        img.src = url;
      }
    }
    this.paint();
  }

  private paint(): void {
    const { now, img, element: canvas } = this;
    const g = canvas.getContext('2d');
    const box = canvas.getBoundingClientRect();
    if (!g || !now || !box.width || !box.height) return;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    canvas.width = Math.round(box.width * dpr);
    canvas.height = Math.round(box.height * dpr);
    if (!now.picture || !img?.complete || !img.naturalWidth) return;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.imageSmoothingQuality = 'high';
    const [x, y, w, h] = now.rect;
    const kx = now.picture.size[0] / now.size[0], ky = now.picture.size[1] / now.size[1];
    if (!now.runsOn) {
      const k = Math.min(box.width / w, box.height / h);
      g.drawImage(img, x * kx, y * ky, w * kx, h * ky, 0, 0, w * k, h * k);
      return;
    }
    const k = box.height / h, step = w * k;
    if (!(step >= 1)) return;
    for (let at = 0; at < box.width; at += step) g.drawImage(img, x * kx, y * ky, w * kx, h * ky, at, 0, step, box.height);
    this.outlines(g, now.runsOn, k);
  }

  /** Many faces lie over one another here: the more there are, the fainter each, so that the strip still shows. */
  private outlines(g: CanvasRenderingContext2D, on: NonNullable<Region['runsOn']>, k: number): void {
    const { width, height } = this.element;
    const px = g.getImageData(0, 0, width, height).data;
    let light = 0, n = 0;
    for (let o = 0; o < px.length; o += 404, n++) light += px[o]! * 0.3 + px[o + 1]! * 0.59 + px[o + 2]! * 0.11;
    const token = light / Math.max(1, n) > 140 ? '--bg-app' : '--text-strong';
    g.strokeStyle = getComputedStyle(document.documentElement).getPropertyValue(token).trim();
    g.globalAlpha = Math.max(0.16, Math.min(0.8, 14 / Math.sqrt(on.faces + 1)));
    g.lineWidth = 0.8;
    g.beginPath();
    for (let i = 0; i < on.lines.length; i += 4) {
      g.moveTo(on.lines[i]! * k, on.lines[i + 1]! * k);
      g.lineTo(on.lines[i + 2]! * k, on.lines[i + 3]! * k);
    }
    g.stroke();
    g.globalAlpha = 1;
  }

  dispose(): void {
    this.watch?.disconnect();
    this.now = null;
    this.img = null;
  }
}

// SPDX-License-Identifier: MIT
// The measure tool's readout in words, and where the overlay puts it over the view: what view-pane.ts asks of them.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { MeasureTool } from '../model/measure-tool';
import type { Units } from '../../shared/ipc';
import { formatLength } from '../units';
import type { MeasureOverlay } from './measure-overlay';
import type { Viewport } from './viewport';

/** The measure tool's readout for its points, in the shown unit (core's measureDesign); none before two points. */
export function measureWords(measure: MeasureTool, design: api.Design, u: Units): { distance: string | null; angle: string | null } {
  const f = measure.facts(design);
  const d = f?.distance;
  const len = (v: number): string => formatLength(v, u);
  const num = (v: number): string => formatLength(v, u).replace(/\s*[a-z]+$/i, '');
  return {
    distance: d ? TEXT.measure.distance(len(d.ft), num(d.dx), num(d.dy), num(d.dz)) : null,
    angle: f?.angle ? TEXT.measure.angle(f.angle.deg) : null,
  };
}

/** Puts the readout where the points are now, kept off the axis gizmo (`gizmo`, its element). */
export function placeMeasure(overlay: MeasureOverlay, v: Viewport, canvas: HTMLElement, gizmo: HTMLElement): void {
  const r = canvas.getBoundingClientRect();
  const g = gizmo.getBoundingClientRect();
  const keepOut = g.width > 0 ? { x: g.left - r.left, y: g.top - r.top, w: g.width, h: g.height } : null;
  overlay.place((p) => v.project(p), (p) => v.inFront(p), (p) => v.feetPerPixelAt(p), keepOut);
}

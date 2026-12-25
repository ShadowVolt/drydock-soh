// SPDX-License-Identifier: MIT
// Where the view's drag handles go and how they are drawn each frame (moved out of view-pane.ts): object mode's spot
// (the header's pivot for the parts that can be moved, or a selected picture's center), the layout on screen in the
// header's orientation, and the draw with the `data-handles` record the smoke test reads.
import type * as api from '@drydock-soh/core/api';
import { EVEN_PX, layoutHandles, type HandleGizmo, type HandleHit, type HandleLayout, type HandleTool } from './handles';
import type { Frame } from './orientation';
import type { PivotPlan } from './pivot';
import type { Viewport } from './viewport';

/** Where the handles are drawn, which, and turned to what frame (press.ts handlePlace). */
export type HandleSpot = { pivot: api.Vec3; only: HandleHit | null; frame: Frame };

/**
 * Object mode's handles: at the header's pivot (`plan`) for the selected parts that can be moved (`movable`), or with
 * no part selected at a selected picture's center; a locked or hidden picture shows none.
 */
export function objectHandleSpot(o: {
  ids: readonly number[];
  plane: { readonly origin: readonly number[]; readonly shown: boolean; readonly locked: boolean } | null;
  movable: (ids: readonly number[]) => readonly number[];
  plan: (ids: readonly number[]) => PivotPlan | null;
}): { pivot: api.Vec3; only: null } | null {
  if (o.ids.length === 0) {
    const p = o.plane;
    return p && p.shown && !p.locked ? { pivot: p.origin as api.Vec3, only: null } : null;
  }
  const ok = o.movable(o.ids);
  const plan = ok.length ? o.plan(ok) : null;
  return plan ? { pivot: plan.center, only: null } : null;
}

/** The handles' layout on screen at `at`, in its frame. */
export function layoutIn(v: Pick<Viewport, 'project' | 'feetPerPixelAt'>, at: { pivot: api.Vec3; frame: Frame }): HandleLayout {
  return layoutHandles(at.pivot, (p) => v.project(p), v.feetPerPixelAt(at.pivot), at.frame);
}

/**
 * Draws `tool`'s handles at `at` for this frame (none when `at` is null), and records on `element` where they fall on
 * screen, to the pixel, with the scale tool's circle's radius, for the smoke test. The measure, annotate and eraser
 * tools leave the handles as they were.
 */
export function drawHandles(
  gizmo: HandleGizmo,
  v: Pick<Viewport, 'project' | 'feetPerPixelAt' | 'camera'>,
  element: HTMLElement,
  tool: HandleTool | 'measure' | 'annotate' | 'eraser',
  at: HandleSpot | null,
): void {
  if (!at) {
    gizmo.show(null);
    delete element.dataset.handles;
    return;
  }
  if (tool === 'measure' || tool === 'annotate' || tool === 'eraser') return;
  const ftPerPx = v.feetPerPixelAt(at.pivot);
  gizmo.show({ tool, pivot: at.pivot, ftPerPx, only: at.only, facing: v.camera.quaternion, frame: at.frame });
  const l = layoutIn(v, at);
  const r = (p: readonly [number, number]): number[] => [Math.round(p[0]), Math.round(p[1])];
  element.dataset.handles = JSON.stringify({ pivot: r(l.pivotPx), ends: l.ends.map(r), even: EVEN_PX });
}

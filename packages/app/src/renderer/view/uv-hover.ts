// SPDX-License-Identifier: MIT
// The UV editor's hover in the 3D view (Surface B Task 4, design 2026-12-14 §4.1): the faces of the island under the
// pointer in the editor, outlined in the view, whether Sync is on or off, so the user sees which part of the hull an
// island is. Drawn over everything in one line set and rebuilt only when the island under the pointer changes.
//
// The outline is the editor's hover color (white) on a dark edge, so it shows on the hull's light gray and reads as the
// same thing as the editor's lit island; amber stays the selection's. WebGL draws every plain line one pixel wide, so
// the lines are three's LineSegments2 (a screen-space quad strip, the way LockLines draws) at a width in CSS pixels: a
// sliver face 0.01 ft wide and 7 ft long still shows as a line, at any zoom, window size or pixel ratio.
//
// Why it draws last: three sorts first by the nearest Group's renderOrder, and an object's own renderOrder only
// orders it inside that group. The first version set renderOrder 10 on a line in the overlays group (order 0), so the
// viewport's selection outlines (group order 2) drew over it. The lines now sit in a Group of their own with a high
// order, and in the transparent list (the opaque list always draws first).
//
// Prior art: Blender's UV editor showing the hovered island's faces highlighted in the 3D viewport.
import * as THREE from 'three';
import { LineSegments2 } from 'three/examples/jsm/lines/LineSegments2.js';
import { LineSegmentsGeometry } from 'three/examples/jsm/lines/LineSegmentsGeometry.js';
import { LineMaterial } from 'three/examples/jsm/lines/LineMaterial.js';
import type * as api from '@drydock-soh/core/api';
import { VIEW_COLOURS } from '../theme';

/** The outline's width on screen, in CSS pixels. */
export const HOVER_LINE_PX = 3;
/** The dark edge is this much wider than the outline, so a pixel and a half shows on each side. */
const CASING_EXTRA_PX = 3;
/** The group's render order: above the viewport's outlines (2) and everything the overlays hold but the 3D cursor. */
export const HOVER_GROUP_ORDER = 20;

/** A face to outline: its corners' places (tris order) and its outline as pairs of corner indices. */
export interface HoverFace {
  readonly pos: readonly api.Vec3[];
  readonly outline: readonly (readonly [number, number])[];
}

const material = (color: number, linewidth: number): LineMaterial => new LineMaterial({ color, linewidth, worldUnits: false, depthTest: false, depthWrite: false, transparent: true });

export class UvHover {
  /** Holds the casing and the outline; it is what goes in the view's overlays. */
  readonly group = new THREE.Group();
  /** The dark edge under the outline. */
  readonly casing: LineSegments2;
  /** The outline: the editor's hover color. */
  readonly lines: LineSegments2;
  /** What is outlined now, by the caller's key, so the same island again draws nothing new. */
  private shownKey: string | null = null;
  private count = 0;

  constructor(private readonly o: { group: THREE.Object3D; invalidate(): void }) {
    const geometry = new LineSegmentsGeometry();
    this.casing = new LineSegments2(geometry, material(VIEW_COLOURS.uvHoveredCasing, HOVER_LINE_PX + CASING_EXTRA_PX));
    this.lines = new LineSegments2(geometry, material(VIEW_COLOURS.uvHovered, HOVER_LINE_PX));
    this.casing.renderOrder = 0;
    this.lines.renderOrder = 1;
    for (const l of [this.casing, this.lines]) l.frustumCulled = false;
    this.group.name = 'uv hover';
    this.group.renderOrder = HOVER_GROUP_ORDER;
    this.group.visible = false;
    this.group.add(this.casing, this.lines);
    o.group.add(this.group);
  }

  /** Outlines `faces` (null clears); `key` names them, so showing the same ones again redraws nothing. */
  show(faces: readonly HoverFace[] | null, key: string | null = null): void {
    const k = faces && faces.length ? (key ?? String(Math.random())) : null;
    if (k !== null && k === this.shownKey) return;
    if (k === null && this.shownKey === null) return;
    this.shownKey = k;
    const at: number[] = [];
    for (const f of faces ?? []) for (const [a, b] of f.outline) at.push(...f.pos[a]!, ...f.pos[b]!);
    this.lines.geometry.dispose();
    const geometry = new LineSegmentsGeometry();
    if (at.length) geometry.setPositions(at);
    this.casing.geometry = this.lines.geometry = geometry;
    this.count = at.length / 6;
    this.group.visible = at.length > 0;
    this.o.invalidate();
  }

  /** How many edges are outlined now. */
  get edges(): number {
    return this.group.visible ? this.count : 0;
  }

  dispose(): void {
    this.o.group.remove(this.group);
    this.lines.geometry.dispose();
    this.lines.material.dispose();
    this.casing.material.dispose();
    this.o.invalidate();
  }
}

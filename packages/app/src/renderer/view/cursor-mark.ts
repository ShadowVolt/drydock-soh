// SPDX-License-Identifier: MIT
// The 3D cursor's drawing: a white ring 12 px across and 2 px wide with a 1 px dark edge, and four 5 px ticks outward
// along the screen's axes, the same size on screen at any distance and drawn over the design. It faces the camera at
// every draw. followCursor keeps it on the window's design's cursor (DocumentHost.cursor), through every design opened.
//
// Prior art: Blender's 3D cursor, a ring with ticks drawn over the scene at a fixed screen size. Its red and white
// dashes are left for Drydock's own white (the look brief keeps amber for the selection).
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { VIEW_COLOURS } from '../theme';
import type { DocumentHost } from '../worker-host';

/** In pixels: the ring's outer and inner radius, the edge's width, and each tick's length and width. */
const RING_OUT = 6;
const RING_IN = 4;
const EDGE = 1;
const TICK = 5;
const TICK_W = 2;
/** Drawn after everything else in the overlays. */
const ORDER = 1000;

/** `g`'s triangles, unindexed, as positions, each vertex in `colour`. */
function trianglesOf(g: THREE.BufferGeometry, colour: THREE.Color, pos: number[], col: number[]): void {
  const flat = g.index ? g.toNonIndexed() : g;
  const p = flat.getAttribute('position');
  for (let i = 0; i < p.count; i++) {
    pos.push(p.getX(i), p.getY(i), 0);
    col.push(colour.r, colour.g, colour.b);
  }
  if (flat !== g) flat.dispose();
  g.dispose();
}

/** A tick along `dir` (one of the four screen axes), from radius `from` for `len`, `w` wide. */
function tick(dir: 0 | 1 | 2 | 3, from: number, len: number, w: number): THREE.BufferGeometry {
  const g = new THREE.PlaneGeometry(len, w);
  g.translate(from + len / 2, 0, 0);
  g.rotateZ((dir * Math.PI) / 2);
  return g;
}

/** The mark's triangles in pixels on the screen's plane: the dark edge first, then the white over it. */
function markGeometry(): THREE.BufferGeometry {
  const pos: number[] = [];
  const col: number[] = [];
  const dark = new THREE.Color(VIEW_COLOURS.cursorEdge);
  const white = new THREE.Color(VIEW_COLOURS.cursor);
  trianglesOf(new THREE.RingGeometry(RING_IN - EDGE, RING_OUT + EDGE, 40), dark, pos, col);
  for (const d of [0, 1, 2, 3] as const) trianglesOf(tick(d, RING_OUT, TICK + EDGE, TICK_W + 2 * EDGE), dark, pos, col);
  trianglesOf(new THREE.RingGeometry(RING_IN, RING_OUT, 40), white, pos, col);
  for (const d of [0, 1, 2, 3] as const) trianglesOf(tick(d, RING_OUT, TICK, TICK_W), white, pos, col);
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute('color', new THREE.Float32BufferAttribute(col, 3));
  return g;
}

export class CursorMark {
  readonly object: THREE.Mesh;
  private readonly at = new THREE.Vector3();
  private feetPerPx = 1;

  constructor() {
    const material = new THREE.MeshBasicMaterial({ vertexColors: true, depthTest: false, depthWrite: false, transparent: true, side: THREE.DoubleSide, forceSinglePass: true });
    const mesh = new THREE.Mesh(markGeometry(), material);
    mesh.name = '3d-cursor';
    mesh.renderOrder = ORDER;
    mesh.frustumCulled = false;
    mesh.raycast = () => undefined; // never picked
    // Faces the camera at each draw: its world matrix is set here, after the scene's own update and before the draw.
    mesh.onBeforeRender = (_r, _s, camera) => {
      mesh.matrixWorld.compose(this.at, camera.quaternion, new THREE.Vector3(this.feetPerPx, this.feetPerPx, this.feetPerPx));
    };
    this.object = mesh;
  }

  /** Puts the mark at `at` (feet). */
  set(at: api.Vec3): void {
    this.at.set(at[0], at[1], at[2]);
    this.object.position.copy(this.at);
  }

  /** Sizes the mark for this draw: its pixels in feet where it stands. */
  fit(ftPerPxAt: (p: api.Vec3) => number): void {
    const f = ftPerPxAt([this.at.x, this.at.y, this.at.z]);
    this.feetPerPx = Number.isFinite(f) && f > 0 ? f : 1;
    this.object.scale.setScalar(this.feetPerPx);
  }

  dispose(): void {
    this.object.geometry.dispose();
    (this.object.material as THREE.Material).dispose();
  }
}

/**
 * Keeps `mark` on the cursor of the session's design: at each cursor move and each design opened. `shown` gets the
 * cursor each time (the view redraws, and the smoke test reads it). The answer stops following.
 */
export function followCursor(session: { readonly host: DocumentHost; onState(fn: () => void): () => void }, mark: CursorMark, shown: (at: api.Vec3) => void): () => void {
  let host: DocumentHost | null = null;
  let offCursor: () => void = () => undefined;
  const put = (): void => {
    const at = session.host.cursor;
    mark.set(at);
    shown(at);
  };
  const follow = (): void => {
    if (session.host === host) return;
    offCursor();
    host = session.host;
    offCursor = host.onCursor(put);
    put();
  };
  const offState = session.onState(follow);
  follow();
  return () => {
    offState();
    offCursor();
  };
}

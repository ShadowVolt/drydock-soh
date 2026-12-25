// SPDX-License-Identifier: MIT
// What the Surface tab's UV displays (view/uv-displays.ts) read from the design, worked out in the document worker so a
// click on a texture row never holds the page: for each picked mesh (a part's faces in one state) its faces' corners
// and UVs, each face's density and stretch, and the seams between its faces.
// The work goes in steps the worker runs a slice at a time (`askedSteps`), so other requests wait for one slice at
// most; every answer is typed arrays, transferred to the page. Pure: no DOM or Node, and nothing here reads a clock.
//
// Prior art: heavy overlays worked out off the UI thread with a version stamp, the latest request winning; a generator
// as a resumable job, so the caller picks where the slices end. Pitfall: one long job blocks everything behind it, so the
// slices must be small in themselves, not only spread across turns.
import * as api from '@drydock-soh/core/api';
import type { On, Questions } from '@drydock-soh/core-rs';

/** The fills the view's UV displays draw: one at a time. */
export type FillKind = 'checker' | 'density' | 'stretch';

/** What the page asks of one picked item (a part and its faces): which of the three parts of the answer it lacks. */
export interface UvDisplayItem {
  sel: api.UvSelection;
  /** The faces' corners and UVs (every display draws on them). */
  geo: boolean;
  /** Density and stretch. */
  figs: boolean;
  /** The seams between the faces. */
  seams: boolean;
}

/** One mesh of an item: part `part` in state `state` (none for a part with no states), its drawn faces in order. */
export interface UvDisplayUnit {
  part: number;
  state?: number;
  /** How many faces the mesh has (the page keeps its answers by face index in it). */
  size: number;
  /** The mesh's face index of each drawn face (those with a triangle). */
  faces: Int32Array;
  geo?: {
    /** Each face's corner count (three a triangle). */
    corners: Uint16Array;
    /** Corner places, three numbers a corner, face after face. */
    pos: Float32Array;
    /** Corner UVs on the Base layer, two numbers a corner. */
    uv: Float32Array;
    /** The palette slot each face shows: the Checker's squares take the shape of its image. */
    slots: Uint8Array;
  };
  /** Per face, in `faces`' order: whether core measured it (an overlay, a degenerate face is left out), and its figures. */
  figs?: { has: Uint8Array; px: Float64Array; target: Float64Array; stretch: Float64Array };
  /** The seams' edges, six numbers an edge (two places). */
  seams?: { break: Float32Array; marked: Float32Array; cleared: Float32Array };
}

/**
 * The texture list as the faces' figures read it (core's surfaceOf: the companion's list, or one derived from the design,
 * which scans every face for the textures it tiles), as text: two designs and companions with the same figures to work out
 * give the same text. The worker sends it with the figures; the page compares it with its own to know whether they hold.
 */
export function figsSig(d: api.Design, c: api.Companion): string {
  try {
    const e = api.surfaceOf(d, c);
    return JSON.stringify([e.textures, e.repeatSize]);
  } catch {
    return '';
  }
}

/** The ArrayBuffers of an answer's typed arrays, for the worker to transfer rather than copy. */
export function unitBuffers(items: readonly (readonly UvDisplayUnit[])[]): ArrayBuffer[] {
  const out: ArrayBuffer[] = [];
  for (const it of items) for (const u of it) {
    const arrays: ArrayBufferView[] = [u.faces];
    if (u.geo) arrays.push(u.geo.corners, u.geo.pos, u.geo.uv, u.geo.slots);
    if (u.figs) arrays.push(u.figs.has, u.figs.px, u.figs.target, u.figs.stretch);
    if (u.seams) arrays.push(u.seams.break, u.seams.marked, u.seams.cleared);
    for (const a of arrays) out.push(a.buffer as ArrayBuffer);
  }
  return out;
}

/**
 * The job as steps, each `next()` one of them (`ask` is questions.uvDisplay): an item's corners, its figures and its seams are a
 * question each, so other requests get in between them. A refusal from core leaves the generator by throwing, so the caller
 * says its words and drops the job.
 */
export function* askedSteps(ask: Questions['uvDisplay'], on: On, items: readonly UvDisplayItem[]): Generator<void, UvDisplayUnit[][]> {
  const out: UvDisplayUnit[][] = [];
  for (const { sel, geo, figs, seams } of items) {
    // With nothing lacking the meshes are still named, as the page counts on an answer for each.
    const parts = [geo && { geo, figs: false, seams: false }, figs && { geo: false, figs, seams: false }, seams && { geo: false, figs: false, seams }].filter((x) => x !== false);
    let units: UvDisplayUnit[] = [];
    for (const want of parts.length ? parts : [{ geo: false, figs: false, seams: false }]) {
      const got = ask(on, [{ sel, ...want }])[0]! as readonly UvDisplayUnit[];
      units = units.length ? units.map((u, i) => ({ ...got[i], ...u })) : [...got];
      yield;
    }
    out.push(units);
  }
  return out;
}

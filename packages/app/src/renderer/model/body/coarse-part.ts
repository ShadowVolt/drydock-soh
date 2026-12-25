// SPDX-License-Identifier: MIT
// A body's points and rings as a plain part in a design of its own, for the core's questions that go from point to point: the rails of a slide and how far a proportional
// move reaches (shared/questions). In the ship the part has the many small faces that the curves are divided into, and an edge there ends at the next of those. The slide of
// a body asks the same of the same coarse mesh (the core's build/body/tools_move.rs), so a rail is the one that it takes. No curve is in here.
import * as api from '@drydock-soh/core/api';
import type { Topology } from '../../../shared/packed-topology';
import { questions } from '../../../shared/questions';

export interface CoarsePart {
  readonly on: { readonly design: api.Design; readonly companion: api.Companion };
  readonly part: number;
  /** By point of its welded view, the body's point. */
  readonly points: Int32Array;
}

const made = new WeakMap<Topology, CoarsePart>();

/** The coarse part of a body's topology, made once. Throws the core's refusal. */
export function coarsePart(t: Topology): CoarsePart {
  let c = made.get(t);
  if (!c) {
    // Polygons are given counterclockwise from outside, and a topology's go the other way.
    const faces = api.mesh(t.points, t.faces.map((ring) => [...ring].reverse()));
    const { design } = api.applyEdit(api.newDesign('spacecraft', 'coarse'), api.addPartOfType('Mesh', { faces }));
    const on = { design, companion: api.EMPTY_COMPANION };
    const part = design.parts.at(-1)!.id;
    const places = questions.topology(on, part)?.points ?? new Float64Array();
    const find = new api.PointLookup(t.points.map((at, value) => ({ at, value })), api.FUZZ, { first: true });
    const points = Int32Array.from({ length: places.length / 3 }, (_, i) => find.near([places[3 * i]!, places[3 * i + 1]!, places[3 * i + 2]!]) ?? -1);
    made.set(t, (c = { on, part, points }));
  }
  return c;
}

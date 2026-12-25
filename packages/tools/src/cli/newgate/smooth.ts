// SPDX-License-Identifier: MIT
// The Marram Light's smoothing step: its drawn hull, mesh and room parts given crease-angle smooth normals
// (smoothParts, build/smooth-parts.ts), so its curved hull reads round. The builder (ship.ts, hull.ts) makes its skin
// with `mesh` from its own sections, not the round builders, so every corner comes out lit by its own facet: each bend
// between sections shows as a seam. This step is run after finishShip, only when asked (finish-looks.ts `--smooth`),
// so the ship built without it stays as it was, byte for byte.
//
// Which parts. Hull, Mesh and Room parts, the parts the game draws as the ship's skin, its furniture and its walls. Not:
// - voids and barriers: never drawn, and the game's Smooth leaves them alone (smoothParts refuses them);
// - paths: no faces;
// - single-quad parts (screens, stations, consoles, berths, panels): smoothParts would flatten them, as the game's
//   Smooth does ("A single flat quad cannot be smoothed",
//   OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:14374-14384), and they are flat already;
// - doors and landing gear (state parts), windows and decals: left as the builder made them (a choice). On this ship the
//   windows and decals are flat panes and smoothing would change none of their normals.
// The crease is SMOOTH_CREASE_DEG (geometry/normals.ts), smoothParts' default.
import { applyEdits, partTypeName, smoothParts, type Design } from '@drydock-soh/core/api';

/** The part types smoothShip smooths. */
export const SMOOTHED_TYPES = ['Hull', 'Mesh', 'Room'] as const;

/**
 * `d` with every Hull, Mesh and Room part that has faces smoothed by smoothParts at its default crease, in one edit;
 * `parts` are their ids, in the design's order. Only those parts' corner normals change.
 */
export function smoothShip(d: Design): { design: Design; parts: number[] } {
  const types: readonly string[] = SMOOTHED_TYPES;
  const parts = d.parts.filter((p) => p.kind === 'list' && p.faces.length > 0 && types.includes(partTypeName(p.type))).map((p) => p.id);
  return { design: parts.length ? applyEdits(d, [smoothParts(parts)]).design : d, parts };
}

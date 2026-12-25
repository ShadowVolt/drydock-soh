// SPDX-License-Identifier: MIT
// The new gate ship's massing: the outside's solids as plain Hull parts, for judging the silhouette. The shapes are in
// hull.ts; this adds nothing else.
import { addPartOfType, applyEdits, newDesign, setFaceAttributes, type Design, type Edit, type Face } from '@drydock-soh/core/api';
import { both, driveFaces, hornFaces, hullFaces, lanternFaces, nacelleFaces, pylonFaces, spineFaces } from './hull';

/** The massing model: every solid a Hull part of its own group. */
export function buildMassing(): Design {
  const part = (faces: Face[], group: string): Edit => addPartOfType('Hull', { faces }, undefined, { group });
  const d = newDesign('spacecraft', 'Marram Light (massing)');
  // A pale paint on every solid, only so the facets read against the dark background of a look.
  const pale = { spec: 1, a: 65535, r: 46000, g: 47500, b: 49000, pad: 0 };
  return applyEdits(d, [
    part(hullFaces(), 'hull'),
    part(lanternFaces(), 'lantern'),
    part(both(hornFaces()), 'horns'),
    part(both(pylonFaces()), 'pylons'),
    part(both(nacelleFaces()), 'nacelles'),
    part(both(driveFaces()), 'drives'),
    part(spineFaces(), 'spine'),
    ...[1, 2, 3, 4, 5, 6, 7].map((id) => setFaceAttributes(id, 'all', { paint: pale })),
  ]).design;
}

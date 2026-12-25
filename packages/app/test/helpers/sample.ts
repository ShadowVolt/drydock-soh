// SPDX-License-Identifier: MIT
import * as api from '@drydock-soh/core/api';

/**
 * A small spacecraft design's bytes, for tests: "Sample", with Hull #1 a 20 x 40 x 10 ft box at the middle and a Mesh
 * part in the group "Fin", a 2 x 4 x 4 ft box beside it.
 */
export function sampleBytes(): Uint8Array {
  const d = api.newDesign('spacecraft', 'Sample');
  const { design } = api.applyEdits(d, [
    api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
    api.addPartOfType('Mesh', { faces: api.box([12, -2, -2], [14, 2, 2]) }, undefined, { group: 'Fin' }),
  ]);
  return api.saveDesign(design);
}

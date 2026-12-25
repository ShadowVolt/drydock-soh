// SPDX-License-Identifier: MIT
// A globe's turn from the world's frame to its own, out of what the core sends (rust: preview/world.rs Globe::own): the 16
// numbers of a 4 by 4 matrix, row by row, with the turn in its upper left. Nine numbers are taken too, row by row.
import * as THREE from 'three';

export function ownTurn(own: readonly number[]): THREE.Matrix3 {
  const w = own.length === 16 ? 4 : 3;
  if (own.length !== w * w) throw new Error(`a globe's turn has ${own.length} numbers, not 16 or 9`);
  const at = (row: number, column: number): number => own[row * w + column]!;
  return new THREE.Matrix3().set(at(0, 0), at(0, 1), at(0, 2), at(1, 0), at(1, 1), at(1, 2), at(2, 0), at(2, 1), at(2, 2));
}

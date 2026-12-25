// SPDX-License-Identifier: MIT
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import { ownTurn } from '../src/renderer/preview/own-turn';

describe("a globe's turn out of the core's numbers", () => {
  const turned = (own: readonly number[]): number[] => new THREE.Vector3(1, 2, 3).applyMatrix3(ownTurn(own)).toArray();
  it('reads 16 numbers row by row, and leaves the way to its middle out', () => {
    expect(turned([0, 1, 0, 50, -1, 0, 0, 60, 0, 0, 1, 70, 0, 0, 0, 1])).toEqual([2, -1, 3]);
  });
  it('reads nine the same way', () => {
    expect(turned([0, 1, 0, -1, 0, 0, 0, 0, 1])).toEqual([2, -1, 3]);
  });
  it('refuses any other count', () => {
    expect(() => ownTurn([1, 0, 0, 0])).toThrow('4 numbers');
  });
});

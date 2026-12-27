// SPDX-License-Identifier: MIT
// The edges of the space where people can be, read from the walked parts themselves: what a room is drawn by that has no outline of its own, as one made of a hull part.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { cross, sub, unit } from '../../../shared/joint-math';
import { shellOf } from '../../view/room-down';

/** Faces that meet at less than this are one side, in degrees. */
const EDGE_DEG = 20;

/** By the part, which a step that leaves it alone keeps. */
const kept = new WeakMap<object, readonly number[]>();

/** The edges between the sides of walked part `id`, end to end: six numbers each. Empty for one without faces. */
export function spaceEdges(d: api.Design, id: number): readonly number[] {
  const part = api.getPart(d, id);
  if (!part) return [];
  let out = kept.get(part);
  if (!out) {
    const flat = (shellOf(d, id) ?? []).filter(([a, b, c]) => unit(cross(sub(b, a), sub(c, a))));
    const g = new THREE.BufferGeometry().setAttribute('position', new THREE.Float32BufferAttribute(flat.flat(2), 3));
    const e = new THREE.EdgesGeometry(g, EDGE_DEG);
    out = Array.from(e.getAttribute('position').array);
    g.dispose();
    e.dispose();
    kept.set(part, out);
  }
  return out;
}

/** The same as lines of two places each. */
export function spaceLines(d: api.Design, ids: readonly number[]): readonly (readonly api.Vec3[])[] {
  return ids.flatMap((id) => {
    const e = spaceEdges(d, id);
    return Array.from({ length: Math.floor(e.length / 6) }, (_, i): api.Vec3[] => [[e[6 * i]!, e[6 * i + 1]!, e[6 * i + 2]!], [e[6 * i + 3]!, e[6 * i + 4]!, e[6 * i + 5]!]]);
  });
}

// SPDX-License-Identifier: MIT
// Of a model that is a room, and of a hull whose inside is one: which of its faces are its outside. A face belongs to the room when the space where people can be is
// before it; behind an outside face there is the wall, and then the room. So a ball is open to the eye, and a ring that people walk on the outside of is not.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { questions } from '@drydock-soh/core-rs';
import { shellOf } from '../../view/room-down';

/** By the part: for which walked parts it was asked, and the answer. */
const kept = new WeakMap<object, { readonly by: readonly (object | null)[]; readonly faces: readonly number[] }>();
/** So many triangles of the walked space, nearest by their middles, are measured. */
const NEAREST = 6;
/** Nearer than this the shell lies on the face, and which side of it is nearer is rounding. */
const ON_FT = 0.01;

/** The stored faces of part `id` that look away from the walked parts `walked`. None where nobody walks. */
export function shellFaces(d: api.Design, id: number, walked: readonly number[]): readonly number[] {
  const part = api.getPart(d, id);
  const by = walked.map((w) => api.getPart(d, w));
  const had = part && kept.get(part);
  if (had && had.by.length === by.length && had.by.every((x, i) => x === by[i])) return had.faces;
  const space = walked.flatMap((w) => shellOf(d, w) ?? []).map(([a, b, c]) => {
    const t = new THREE.Triangle(new THREE.Vector3(...a), new THREE.Vector3(...b), new THREE.Vector3(...c));
    return { t, middle: t.getMidpoint(new THREE.Vector3()), out: t.getNormal(new THREE.Vector3()) };
  });
  const t = space.length ? questions.topology({ design: d, companion: api.EMPTY_COMPANION }, id) : null;
  const faces: number[] = [];
  const [at, n, near] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()];
  for (let f = 0; t && f + 1 < t.cornerStarts.length; f++) {
    // A stored face lies flat, so its first triangle says which way it looks. Drawn as (a, c, b), as every part is (ShipScene).
    const [a, c, b] = [0, 1, 2].map((i) => new THREE.Vector3().fromArray(t.points, 3 * t.triangles[3 * t.cornerStarts[f]! + i]!)) as [THREE.Vector3, THREE.Vector3, THREE.Vector3];
    new THREE.Triangle(a, b, c).getNormal(n);
    at.copy(a).add(b).add(c).divideScalar(3);
    const out = nearestTo(space, at, near);
    if (!out) continue;
    const before = near.sub(at).dot(n);
    // Where the shell lies on the face, the face looks into the space if it looks against the shell, whose front is out of it.
    if (Math.abs(before) < ON_FT ? out.dot(n) > 0 : before < 0) faces.push(f);
  }
  if (part) kept.set(part, { by, faces });
  return faces;
}

/** The place of the space's shell that is nearest to `p`, into `to`, and the way the shell looks there; null for an empty one. */
function nearestTo(space: readonly { readonly t: THREE.Triangle; readonly middle: THREE.Vector3; readonly out: THREE.Vector3 }[], p: THREE.Vector3, to: THREE.Vector3): THREE.Vector3 | null {
  const best: { far: number; i: number }[] = [];
  space.forEach(({ middle }, i) => {
    const far = middle.distanceToSquared(p);
    if (best.length === NEAREST && far >= best[NEAREST - 1]!.far) return;
    const k = best.findIndex((x) => far < x.far);
    best.splice(k < 0 ? best.length : k, 0, { far, i });
    if (best.length > NEAREST) best.pop();
  });
  let least = Infinity;
  let way: THREE.Vector3 | null = null;
  const q = new THREE.Vector3();
  for (const { i } of best) {
    const far = space[i]!.t.closestPointToPoint(p, q).distanceToSquared(p);
    if (far < least) {
      least = far;
      to.copy(q);
      way = space[i]!.out;
    }
  }
  return way;
}

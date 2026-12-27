// SPDX-License-Identifier: MIT
// What a ray through the view passes, nearest first, as three's own Raycaster has it, but quick enough to be asked at each move of the pointer. three tests every triangle of a mesh
// whose box the ray meets, and a model may have tens of thousands. Here a large mesh is looked at in blocks of triangles that follow each other, each with its box, and only the
// blocks that the ray meets are given to three. They are boxed once for each geometry, and again when its corners change.
import * as THREE from 'three';

/** The triangles in one block, and how many a mesh has at least to be looked at so. */
const BLOCK = 64;
const LARGE = 512;
/** The boxes are this much larger, for the rounding of the ray's own numbers. */
const PAD = 1e-4;

interface Blocks {
  readonly position: THREE.BufferAttribute | THREE.InterleavedBufferAttribute;
  readonly version: number;
  readonly index: THREE.BufferAttribute | null;
  readonly indexVersion: number;
  /** Six numbers a block: its least and its greatest corner. */
  readonly boxes: Float32Array;
}
const known = new WeakMap<THREE.BufferGeometry, Blocks>();

const versionOf = (a: THREE.BufferAttribute | THREE.InterleavedBufferAttribute | null): number => (a === null ? 0 : 'data' in a ? a.data.version : a.version);

function blocksOf(g: THREE.BufferGeometry): Blocks {
  const position = g.attributes.position!;
  const { index } = g;
  const had = known.get(g);
  if (had && had.position === position && had.version === versionOf(position) && had.index === index && had.indexVersion === versionOf(index)) return had;
  const corners = index?.count ?? position.count;
  const boxes = new Float32Array(Math.ceil(corners / (3 * BLOCK)) * 6);
  for (let b = 0; b * 6 < boxes.length; b++) {
    const [min, max] = [[Infinity, Infinity, Infinity], [-Infinity, -Infinity, -Infinity]];
    for (let i = b * 3 * BLOCK, end = Math.min(corners, i + 3 * BLOCK); i < end; i++) {
      const v = index ? index.getX(i) : i;
      for (let k = 0; k < 3; k++) {
        const x = position.getComponent(v, k);
        if (x < min[k]!) min[k] = x;
        if (x > max[k]!) max[k] = x;
      }
    }
    const pad = PAD * (1 + Math.max(...min.map(Math.abs), ...max.map(Math.abs)));
    for (let k = 0; k < 3; k++) {
      boxes[b * 6 + k] = min[k]! - pad;
      boxes[b * 6 + 3 + k] = max[k]! + pad;
    }
  }
  const made: Blocks = { position, version: versionOf(position), index, indexVersion: versionOf(index), boxes };
  known.set(g, made);
  return made;
}

const local = new THREE.Ray();
const inverse = new THREE.Matrix4();
const box = new THREE.Box3();
const at = new THREE.Vector3();

/** three's raycast of a mesh, asked of the blocks the ray meets alone. */
function castMesh(mesh: THREE.Mesh, caster: THREE.Raycaster, out: THREE.Intersection[]): void {
  const g = mesh.geometry;
  const { boxes } = blocksOf(g);
  local.copy(caster.ray).applyMatrix4(inverse.copy(mesh.matrixWorld).invert());
  const { start, count } = g.drawRange;
  const from = out.length;
  try {
    for (let b = 0; b * 6 < boxes.length; b++) {
      box.min.fromArray(boxes, b * 6);
      box.max.fromArray(boxes, b * 6 + 3);
      if (!local.intersectBox(box, at)) continue;
      const first = Math.max(start, b * 3 * BLOCK);
      const last = Math.min(start + count, (b + 1) * 3 * BLOCK);
      if (last <= first) continue;
      g.setDrawRange(first, last - first);
      mesh.raycast(caster, out);
    }
  } finally {
    g.setDrawRange(start, count);
  }
  // In three's order, which tells two at one distance apart: look by look, and in each by triangle.
  if (out.length - from > 1 && Array.isArray(mesh.material)) {
    const lookOf = (x: THREE.Intersection): number => g.groups.findIndex((r) => x.faceIndex! * 3 >= r.start && x.faceIndex! * 3 < r.start + r.count);
    out.push(...out.splice(from).map((x) => ({ x, look: lookOf(x) })).sort((a, b) => a.look - b.look || a.x.faceIndex! - b.x.faceIndex!).map(({ x }) => x));
  }
}

function castOn(o: THREE.Object3D, caster: THREE.Raycaster, out: THREE.Intersection[]): void {
  if (o.layers.test(caster.layers)) {
    const mesh = o as THREE.Mesh;
    // One with a raycast of its own, as what is never picked has, is asked by that.
    const large = mesh.isMesh && o.raycast === THREE.Mesh.prototype.raycast && (mesh.geometry.index?.count ?? mesh.geometry.attributes.position?.count ?? 0) >= 3 * LARGE;
    if (large) castMesh(mesh, caster, out);
    else if ((o.raycast(caster, out) as unknown) === false) return;
  }
  for (const c of o.children) castOn(c, caster, out);
}

/** All that `ray` passes under `root`, nearest first: `Raycaster.intersectObject(root, true)`. */
export function castThrough(root: THREE.Object3D, ray: THREE.Ray): readonly THREE.Intersection[] {
  root.updateMatrixWorld(true);
  const caster = new THREE.Raycaster();
  caster.ray.copy(ray);
  const out: THREE.Intersection[] = [];
  castOn(root, caster, out);
  return out.sort((a, b) => a.distance - b.distance);
}

/** A place where a ray goes through a surface, so far from its start: into what the surface closes, by its front, or out of it, by its back. */
export interface Through {
  readonly object: THREE.Object3D;
  readonly at: number;
  readonly into: boolean;
}
/** The far end that the ray is looked along from the other way: farther than any ship reaches, and near enough to be told to a hair. */
const FAR_END = 1e6;

/**
 * Where `ray` goes into and out of all that is under `root`, nearest first. What is drawn has its front alone, so the way in is what the ray meets, and the way out is what one
 * that comes back along it from the far end meets.
 */
export function castInAndOut(root: THREE.Object3D, ray: THREE.Ray): readonly Through[] {
  const back = new THREE.Ray(ray.at(FAR_END, new THREE.Vector3()), ray.direction.clone().negate());
  const out: Through[] = [];
  const n = new THREE.Vector3();
  for (const [cast, into] of [[ray, true], [back, false]] as const) {
    for (const h of castThrough(root, cast)) {
      const far = into ? h.distance : FAR_END - h.distance;
      // A look that is drawn from both sides is met from behind as well: that is the other cast's.
      if (far >= 0 && h.face && n.copy(h.face.normal).transformDirection(h.object.matrixWorld).dot(cast.direction) < 0) out.push({ object: h.object, at: far, into });
    }
  }
  return out.sort((a, b) => a.at - b.at);
}

/** One cast for all who ask about the same ray, made when the first of them does. */
export type Cast = () => readonly THREE.Intersection[];
export function castOnce(scene: { readonly root: THREE.Object3D }, ray: THREE.Ray): Cast {
  let met: readonly THREE.Intersection[] | null = null;
  return () => (met ??= castThrough(scene.root, ray));
}

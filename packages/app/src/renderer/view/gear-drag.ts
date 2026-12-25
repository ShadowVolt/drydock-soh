// SPDX-License-Identifier: MIT
// The sums behind folding gear in the view: where a move takes a point, and the landed corners of each piece.
//
// A move is in the ship with the gear landed (rust/src/build/GEAR.md): a piece stands at
// W = W(what it rides on) · m1 · m2 ..., a hinge being T(at) · R(axis, angle · share) · T(-at), counterclockwise seen
// from the end the axis points to. Core's gearPose gives W for a whole piece; the marks of one of its moves also need
// the part of W before that move, which is worked out here.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { runOfFace, type StateDrawing } from './ship-scene';

export type Move = api.FoldingPiece['moves'][number];

// ------------------------------------------------------------------ moves

/** How far along move `m` is at time `at` (0 landed, 1 flying): 0 to 1, straight (GEAR.md, "The motion"). */
export function shareOf(m: Move, at: number): number {
  const ramp = ([a, b]: readonly [number, number]): number => (at <= a ? 0 : at >= b ? 1 : (at - a) / (b - a));
  const there = ramp(m.go);
  return m.back && at > m.back[0] ? 1 - ramp(m.back) : there;
}

/** Move `m` at `share` of its way. */
export function moveMatrix(m: Move, share: number): THREE.Matrix4 {
  if (m.kind === 'slide') return new THREE.Matrix4().makeTranslation(m.by[0] * share, m.by[1] * share, m.by[2] * share);
  const [x, y, z] = m.at;
  const axis = new THREE.Vector3(...(m.axis as [number, number, number])).normalize();
  return new THREE.Matrix4()
    .makeTranslation(x, y, z)
    .multiply(new THREE.Matrix4().makeRotationAxis(axis, THREE.MathUtils.degToRad(m.angleDeg * share)))
    .multiply(new THREE.Matrix4().makeTranslation(-x, -y, -z));
}

/** The moves `from` to `to` of a list at time `at`, the first outermost. */
function chain(moves: readonly Move[], at: number, from = 0, to = moves.length): THREE.Matrix4 {
  const out = new THREE.Matrix4();
  for (let i = from; i < to; i++) out.multiply(moveMatrix(moves[i]!, shareOf(moves[i]!, at)));
  return out;
}

/** W of piece `key` at time `at`: what it rides on first, then its own moves. A ring of riding (never stored) ends. */
export function pieceMatrix(pieces: readonly api.FoldingPiece[], key: number, at: number): THREE.Matrix4 {
  const own: api.FoldingPiece[] = [];
  for (let p = pieces.find((q) => q.key === key); p && !own.includes(p); p = pieces.find((q) => q.key === p!.on)) own.unshift(p);
  const out = new THREE.Matrix4();
  for (const p of own) out.multiply(chain(p.moves, at));
  return out;
}

/**
 * Where move `index` of piece `key` is drawn at time `at`: `before` carries its line or arrow (what it rides on and the
 * moves listed before it), `after` is what the piece's landed points have been through by the moves listed after it.
 */
export function moveFrame(pieces: readonly api.FoldingPiece[], key: number, index: number, at: number): { before: THREE.Matrix4; after: THREE.Matrix4 } {
  const p = pieces.find((q) => q.key === key)!;
  const before = p.on === undefined ? new THREE.Matrix4() : pieceMatrix(pieces, p.on, at);
  before.multiply(chain(p.moves, at, 0, index));
  return { before, after: chain(p.moves, at, index + 1) };
}

/** A core matrix (row by row) as three's. */
export const fromRows = (m: api.Mat4): THREE.Matrix4 => new THREE.Matrix4().set(...(m as unknown as Parameters<THREE.Matrix4['set']>));

// ------------------------------------------------------------------ the pieces

/** The corners of each piece in the landed drawing. */
export function piecePoints(landed: StateDrawing, starts: readonly number[]): api.Vec3[][] {
  const out: api.Vec3[][] = starts.map(() => []);
  const p = landed.position;
  for (let v = 0; v * 3 < p.length; v++) out[runOfFace(starts, landed.drawnToFace[Math.floor(v / 3)]!)]!.push([p[v * 3]!, p[v * 3 + 1]!, p[v * 3 + 2]!]);
  return out;
}

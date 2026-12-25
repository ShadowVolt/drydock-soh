// SPDX-License-Identifier: MIT
// What the gates of the texture tools judge a hull by, asked of the core itself: the panel lines that lie on it, the edges
// its texture doesn't run on over, and how much an unwrap may stretch.
import { EMPTY_COMPANION, type Design, type Vec3 } from '../../packages/core-rs/src/api/index';
import { inner } from './inner';

/** The mean stretch at which an island still counts as laid flat, and the one a triangle is noted at. */
export const FLAT_MEAN_STRETCH: number = inner('charts.FLAT_MEAN_STRETCH');
export const NOTED_STRETCH: number = inner('wrap.NOTED_STRETCH');

/**
 * A corner of an overlay's face over a triangle of its host: its foot there as weights of the triangle's corners, its height over it in
 * feet along the outward normal, and which way that is (1 along the triangle's winding, -1 against it).
 */
export interface Attachment {
  readonly overlay: number; readonly face: number; readonly corner: number;
  readonly host: number; readonly tri: readonly [Vec3, Vec3, Vec3]; readonly bary: readonly [number, number, number]; readonly offsetFt: number; readonly side: 1 | -1;
}
export const attachOverlays = (d: Design, hosts: readonly number[]): readonly Attachment[] => inner('overlay-follow.attachOverlays', d, EMPTY_COMPANION, hosts);

interface OfFace { readonly part: number; readonly face: number }
/** An edge that two faces on one palette slot share and the texture doesn't run on over, with how far it jumps, in repeats and in scale. */
export interface Seam { readonly a: OfFace; readonly b: OfFace; readonly ends: readonly [Vec3, Vec3]; readonly offset: number; readonly scale: number }
/** Those between faces of part `part`. */
export const textureSeams = (d: Design, part: number): readonly Seam[] => inner<readonly Seam[]>('seams.textureSeams', d).filter((x) => x.a.part === part && x.b.part === part);

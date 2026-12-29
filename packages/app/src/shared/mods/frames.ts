// SPDX-License-Identifier: MIT
// A display's own frame (api/osm.h of the mods' repository, OsmDisplayInfo): the face's, but for a hologram and for one that rises the axes of the ship at that place. Matrices are row by row, the place at [3], [7] and [11].
import type { Vec3 } from '@drydock-soh/core/api';
import type { TaggedFace } from '@drydock-soh/core-rs';

/** The middle of the face, in the ship's frame. */
export const middleOf = (face: TaggedFace): Vec3 => [face.toShip[3]!, face.toShip[7]!, face.toShip[11]!];

/** From the display's own frame to the ship's. */
export function displayFrame(face: TaggedFace): readonly number[] {
  const [x, y, z] = middleOf(face);
  return face.level ? [1, 0, 0, x, 0, 1, 0, y, 0, 0, 1, z, 0, 0, 0, 1] : Array.from(face.toShip);
}

/** The sides of the face along x and y of the display's own frame, or as near to them as the face lies: for a level one the width is the side nearer to the ship's x. */
export function displaySides(face: TaggedFace): readonly [width: number, height: number] {
  const { toShip, widthFt, heightFt } = face;
  const turned = face.level && Math.abs(toShip[0]!) < Math.abs(toShip[4]!);
  return turned ? [heightFt, widthFt] : [widthFt, heightFt];
}

/** A place of the ship's frame in the display's own. */
export function inDisplay(face: TaggedFace, at: Vec3): Vec3 {
  const m = displayFrame(face);
  const by = [at[0] - m[3]!, at[1] - m[7]!, at[2] - m[11]!] as const;
  const along = (k: number): number => m[k]! * by[0] + m[4 + k]! * by[1] + m[8 + k]! * by[2];
  return [along(0), along(1), along(2)];
}

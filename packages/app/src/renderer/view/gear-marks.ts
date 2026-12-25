// SPDX-License-Identifier: MIT
// Folding gear's marks: every move of every piece as an axis with limits (axis-marks.ts), standing where the pieces
// stand at the time shown. The piece in hand is drawn in full and the others faint.
import type * as api from '@drydock-soh/core/api';
import { applyTo, type AxisItem } from './axis-marks';
import { moveFrame } from './gear-drag';

/** What the marks are drawn from. `points[i]`: the landed corners of piece `i`, in the frame its moves are in. */
export interface GearShape {
  readonly pieces: readonly api.FoldingPiece[];
  readonly points: readonly (readonly api.Vec3[])[];
  /** The time shown, 0 landed to 1 flying. */
  readonly at: number;
}

/** The id of move `index` of piece `key` among the marks. */
export const moveId = (key: number, index: number): string => `${key}.${index}`;

/** The piece's key and the move's place in its list, from moveId. */
export function moveOf(id: string): { piece: number; index: number } {
  const [piece, index] = id.split('.').map(Number);
  return { piece: piece!, index: index! };
}

/** The axes of `shape`; `hand` is the key of the piece in hand, null for all of them alike. */
export function gearAxes(shape: GearShape, hand: number | null): AxisItem[] {
  return shape.pieces.flatMap((piece, i) =>
    piece.moves.map((move, index) => {
      const { before, after } = moveFrame(shape.pieces, piece.key, index, shape.at);
      return {
        id: moveId(piece.key, index),
        limit: move,
        points: (shape.points[i] ?? []).map((p) => applyTo(after, p)),
        place: before,
        faint: hand !== null && piece.key !== hand,
      };
    }),
  );
}

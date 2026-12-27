// SPDX-License-Identifier: MIT
// read_reference's `beside` and `mark`: a reference with the ship beside it, from the same side at the same scale, and a place of the ship drawn on the references.
import type { ReferencePlane, Vec3 } from '@drydock-soh/core/api';
import type { Session } from '../session';
import { ToolRefused, type ToolResult } from '../tool';

/**
 * The reference and the ship in one picture: the ship rendered from questions.referenceCamera in the look 'form', the reference beside it at the same feet a pixel, both `size` pixels high. The text has
 * the plane's line, and what one foot is in pixels.
 */
export async function besideShip(s: Session, plane: ReferencePlane, size: number): Promise<ToolResult> {
  void [s, plane, size];
  throw new ToolRefused('read_reference: not built yet: the ship beside a reference');
}

/** A place on each of these references, a picture each, and in words where it is on it in pixels, or that it lies outside. At most 6 pictures; the rest are named. */
export async function markedOn(s: Session, planes: readonly ReferencePlane[], at: Vec3, size: number): Promise<ToolResult> {
  void [s, planes, at, size];
  throw new ToolRefused('read_reference: not built yet: a place marked on the references');
}

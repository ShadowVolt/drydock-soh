// SPDX-License-Identifier: MIT
// A reference plane with its picture, as the core takes it (LaidPicture): for a section's outline, a fit by place, the ship beside a reference, and a place marked on one. How it lies in the ship is
// the core's to say (fit/lay.rs).
import type { LaidPicture } from '@drydock-soh/core-rs';
import type { ReferencePlane } from '@drydock-soh/core/api';
import type { Session } from '../session';
import { planeById, readPlanePicture } from './references';

/** The plane `p`, its picture read; refused, naming `tool`, when it can't be. */
export async function laidPicture(s: Session, tool: string, p: ReferencePlane): Promise<LaidPicture> {
  return { png: await readPlanePicture(s, tool, p), origin: p.origin, u: p.u, v: p.v, widthFt: p.widthFt, name: p.id };
}

/** The same by its id, refused as planeById refuses. */
export const laidPictureOf = (s: Session, tool: string, id: string): Promise<LaidPicture> => laidPicture(s, tool, planeById(s, tool, id));

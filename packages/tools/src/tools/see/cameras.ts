// SPDX-License-Identifier: MIT
// render_view's `camera_name`: cameras kept under a name for as long as the session lasts (Session.cameras), never in the ship's file.
import type { CustomView, ViewName } from '@drydock-soh/core/api';
import type { Session } from '../../session';
import { ToolRefused } from '../../tool';

const MAX_NAME = 40, MAX_KEPT = 50;

/**
 * With `given`, keeps it under `name`, over an older one, and gives it back. Without, the one kept; refused when there is none, naming those there are. A name is 1 to 40 characters, trimmed;
 * at most 50 are kept, the oldest going first.
 */
export function cameraNamed(s: Session, name: string, given: CustomView | ViewName | undefined): CustomView | ViewName {
  const key = name.trim();
  if (key.length === 0 || key.length > MAX_NAME) throw new ToolRefused(`render_view: camera_name is 1 to ${MAX_NAME} characters`);
  if (given === undefined) {
    const kept = s.cameras.get(key);
    if (kept !== undefined) return kept;
    const there = [...s.cameras.keys()].map((k) => `"${k}"`).join(', ');
    throw new ToolRefused(`render_view: no camera "${key}" is kept; ${there ? `those kept are ${there}` : 'give view or camera with camera_name to keep one'}`);
  }
  // Set anew, so that the map's order is the order of keeping.
  s.cameras.delete(key);
  s.cameras.set(key, given);
  if (s.cameras.size > MAX_KEPT) s.cameras.delete(s.cameras.keys().next().value!);
  return given;
}

/** The refusal of a picture's size that the render would refuse under a name no caller knows. */
export function checkSize(size: number | undefined): void {
  if (size !== undefined && !(Number.isInteger(size) && size >= 16 && size <= 4096)) throw new ToolRefused(`render_view: size must be a whole number of pixels from 16 to 4096, not ${size}`);
}

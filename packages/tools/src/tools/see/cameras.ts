// SPDX-License-Identifier: MIT
// render_view's `camera_name`: cameras kept under a name for as long as the session lasts (Session.cameras), never in the ship's file.
import type { CustomView, ViewName } from '@drydock-soh/core/api';
import type { Session } from '../../session';
import { ToolRefused } from '../../tool';

/**
 * With `given`, keeps it under `name`, over an older one, and gives it back. Without, the one kept; refused when there is none, naming those there are. A name is 1 to 40 characters, trimmed;
 * at most 50 are kept, the oldest going first.
 */
export function cameraNamed(s: Session, name: string, given: CustomView | ViewName | undefined): CustomView | ViewName {
  void [s, name, given];
  throw new ToolRefused('render_view: not built yet: kept cameras');
}

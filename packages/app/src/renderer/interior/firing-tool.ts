// SPDX-License-Identifier: MIT
// The Firing Point tool: the next click on the ship is where the station of ToolWith.part fires from.
import { TEXT } from '../../shared/text';
import type { InteriorDeps } from './deps';
import type { InteriorTool } from './tools';

export function firingTool(_d: InteriorDeps): InteriorTool {
  return { panel: null, prompt: () => TEXT.interior.firing.prompt, dispose: () => undefined };
}

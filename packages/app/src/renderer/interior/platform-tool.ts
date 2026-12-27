// SPDX-License-Identifier: MIT
// The Platform tool: Box, By Corners and Whole Floor, by ToolWith.platform.
import { TEXT } from '../../shared/text';
import type { InteriorDeps } from './deps';
import type { InteriorTool } from './tools';

export function platformTool(_d: InteriorDeps): InteriorTool {
  return { panel: null, prompt: () => TEXT.interior.platform.prompt, dispose: () => undefined };
}

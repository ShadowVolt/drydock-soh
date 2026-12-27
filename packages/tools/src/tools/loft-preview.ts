// SPDX-License-Identifier: MIT
// add_section_loft's `preview`: the profiles as a drawing with numbered points, before anything is made. The core draws them (questions.profiles); the edit itself is edits.ts'.
import { questions } from '../questions';
import { ToolRefused, type ToolDef, type ToolResult } from '../tool';

/** The drawing, 768 pixels a side, and its lines; it changes nothing. A spec the core refuses is refused as the edit would be. */
function profilesView(spec: unknown): ToolResult {
  const { png, lines } = questions.profiles(spec, 768);
  const description = lines.join('\n');
  return { text: `The loft's profiles; nothing was made.\n${description}`, images: [{ png, description }] };
}

/** add_section_loft with the field `preview`. */
export function withLoftPreview(tool: ToolDef): ToolDef {
  return {
    ...tool,
    more: `preview: true draws every section's profile over the others, its points numbered from 0 as their lists have them, and makes no part: look at it before a loft of many sections. Two sections at the same place make a step, a shoulder in the hull. round ends a loft in a quarter circle and keeps its length. A point that moves far sideways between two sections close together is told in the answer.\n${tool.more ?? ''}`,
    inputSchema: { ...tool.inputSchema, properties: { ...tool.inputSchema.properties, preview: { type: 'boolean', description: 'true to draw the profiles, points numbered, and make nothing' } } },
    async handler(s, input): Promise<ToolResult> {
      if (input === null || typeof input !== 'object' || Array.isArray(input) || !Object.hasOwn(input, 'preview')) return tool.handler(s, input);
      const { preview, ...edit } = input as { preview?: unknown; spec?: unknown };
      if (preview !== undefined && preview !== null && typeof preview !== 'boolean') throw new ToolRefused('add_section_loft: preview must be true or false');
      return preview === true ? profilesView(edit.spec) : tool.handler(s, edit);
    },
  };
}

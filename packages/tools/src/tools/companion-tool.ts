// SPDX-License-Identifier: MIT
// The shape the interior tools' companion edits take (station sets, probes): read the input,
// build one companion edit, apply it as one undo step through Session.companionEdit.
import type { CompanionEdit } from '@drydock-soh/core/api';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';

/**
 * A companion edit tool: reads the input, builds the edit (from the input and the session, whose companion a default
 * may come from) and applies it as one undo step. `o.oneLine`: the answer is the session's first line alone, what the
 * edit changed; a companion edit leaves the design, and so its check, as it was. `o.about`: what the edit was made on,
 * named after that line in brackets ("Draw sketch: the sketches changed (sketch-1)."), as the undo label names no id.
 */
export function companionTool(
  name: string, description: string, fields: Parameters<typeof objectSchema>[0], build: (v: Record<string, unknown>, s: Session) => CompanionEdit,
  o: { oneLine?: boolean; about?: (edit: CompanionEdit) => string } = {},
): ToolDef {
  return {
    name,
    description: `${description}`,
    inputSchema: objectSchema(fields),
    async handler(s: Session, input): Promise<ToolResult> {
      const v = readInput(name, fields, input) as Record<string, unknown>;
      s.requireDoc(name);
      try {
        const edit = build(v, s);
        const r = await s.companionEdit(edit);
        const [first, ...rest] = r.text.split('\n');
        const head = o.about ? `${first!.replace(/\.$/, '')} (${o.about(edit)}).` : first!;
        return { ...r, text: o.oneLine ? head : [head, ...rest].join('\n') };
      } catch (e) {
        if (e instanceof ToolRefused) throw e;
        throw new ToolRefused(`${name}: ${e instanceof Error ? e.message : String(e)}`);
      }
    },
  };
}

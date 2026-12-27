// SPDX-License-Identifier: MIT
// tool_help: what the tool list leaves out, for one name at a time. The list a client sends with every request has each
// tool's inputs in a short form (listing.ts); this writes them out whole, with every limit, and gives what a ToolDef keeps in
// `more`. It also tells of an edit by its name in the api, for apply_edits and run_script, and of the textures Drydock draws.
import { EDIT_DOCS, EDIT_OPS, EDIT_SIGNATURES, type EditOp } from '@drydock-soh/core/api';
import { inlineRefs, textureKinds, wholeNotation } from '../listing';
import { coreName, listedNames, scriptName, toolName } from '../names';
import { objectSchema, readInput, ToolRefused, type JsonSchema, type ToolDef, type ToolResult } from '../tool';
import { editSchema } from './edits';

const FIELDS = {
  name: { type: 'string', required: true, description: "a tool (bevel_edges), an edit (bevelEdges), a kind of generated texture (windowStrip), or 'textures' for every kind" },
} as const;

const inputs = (schema: JsonSchema): string => {
  const said = wholeNotation(schema);
  return said ? `Inputs ("?" may be left out; feet unless it says otherwise):\n${said}` : 'It takes no input.';
};

/** The kinds of texture some tool of `all` can have drawn, by name. */
function kindsIn(all: readonly ToolDef[]): ReadonlyMap<string, JsonSchema> {
  for (const t of all) {
    const generate = inlineRefs(t.inputSchema).properties?.generate;
    const kinds = generate && textureKinds(generate);
    if (kinds) return new Map(kinds.map((k) => [k.kind, k.schema]));
  }
  return new Map();
}

const kindText = (kind: string, schema: JsonSchema): string => `${kind}\n${wholeNotation(schema.properties?.options ?? {}) || 'no options'}`;

/** The tool, over the tools it can tell of (asked at the call, as it is one of them). */
export function helpTool(all: () => readonly ToolDef[]): ToolDef {
  return {
    name: 'tool_help',
    description:
      "Tells the whole of one tool, where its entry in the list is brief: the limits of every input, and the rarer cases. " +
      "Also an edit's arguments, for apply_edits and run_script, and the options of each kind of texture Drydock draws (generate). Changes nothing.",
    inputSchema: objectSchema(FIELDS),
    async handler(_s, input): Promise<ToolResult> {
      const name = readInput('tool_help', FIELDS, input).name.trim();
      const tool = all().find((t) => t.name === toolName(name));
      if (tool) return { text: [tool.name, tool.description, ...(tool.more ? [tool.more] : []), inputs(tool.inputSchema)].join('\n') };
      if ((EDIT_OPS as readonly string[]).includes(coreName(name))) {
        const op = coreName(name) as EditOp;
        const call = `${scriptName(op)}(${EDIT_SIGNATURES[op].map((p) => p.name + (p.optional ? '?' : '')).join(', ')})`;
        return { text: [call, EDIT_DOCS[op].summary, inputs(editSchema(op))].join('\n') };
      }
      const kinds = kindsIn(all());
      if (name === 'textures') return { text: `generate is { kind, options }. The options of each kind:\n\n${[...kinds].map(([k, s]) => kindText(k, s)).join('\n\n')}` };
      const kind = kinds.get(name);
      if (kind) return { text: `generate: { kind: '${name}', options }, the options:\n${kindText(name, kind)}` };
      const near = [...all().map((t) => t.name), ...listedNames(EDIT_OPS), ...kinds.keys()].filter((n) => n.toLowerCase().includes(name.toLowerCase().replace(/^.*__/, ''))).slice(0, 12);
      throw new ToolRefused(`tool_help: there is no tool, edit or texture kind "${name}"${near.length ? `; near it: ${near.join(', ')}` : ''}. A tool that isn't here has all there is to say in the list.`);
    },
  };
}

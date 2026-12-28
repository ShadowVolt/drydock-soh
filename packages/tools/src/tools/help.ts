// SPDX-License-Identifier: MIT
// tool_help: what the tool list leaves out, for one name at a time. The list a client sends with every request has each
// tool's inputs in a short form (listing.ts); this writes them out whole, with every limit, and gives what a ToolDef keeps in
// `more`. It also tells of an edit by its name in the api, for apply_edits and run_script, and of the textures Drydock draws.
import { EDIT_DOCS, EDIT_OPS, EDIT_SIGNATURES, type EditOp } from '@drydock-soh/core/api';
import { inlineRefs, textureKinds, wholeNotation } from '../listing';
import { coreName, listedNames, scriptName, toolName } from '../names';
import { SCRIPT_FUNCTIONS } from '../sandbox/bridge';
import { FUNCTION_OF, IN_SCRIPTS, inScript, scriptForm } from '../script-help';
import { objectSchema, readInput, ToolRefused, type JsonSchema, type ToolDef, type ToolResult } from '../tool';
import { editSchema } from './edits';

const FIELDS = {
  name: { type: 'string', required: true, description: "a tool (bevel_edges), an edit (bevelEdges), a script function (openEdges), a kind of generated texture (windowStrip), or 'textures' for every kind" },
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
      "Also an edit's arguments and a script function's, for apply_edits and run_script, and the options of each kind of texture Drydock draws (generate). Changes nothing.",
    inputSchema: objectSchema(FIELDS),
    async handler(_s, input): Promise<ToolResult> {
      const name = readInput('tool_help', FIELDS, input).name.trim();
      // A tool by its name, or by the name a script has for it (measureSurface).
      const byFunction = Object.keys(FUNCTION_OF).find((t) => FUNCTION_OF[t] === name) ?? name.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);
      const isEdit = (EDIT_OPS as readonly string[]).includes(coreName(name));
      const tool = all().find((t) => t.name === toolName(name)) ?? (isEdit ? undefined : all().find((t) => t.name === byFunction));
      if (tool) return { text: [tool.name, tool.description, ...(tool.more ? [tool.more] : []), ...[inScript(tool.name)].filter(Boolean), inputs(tool.inputSchema)].join('\n') };
      if (isEdit) {
        const op = coreName(name) as EditOp;
        const call = `${scriptName(op)}(${EDIT_SIGNATURES[op].map((p) => p.name + (p.optional ? '?' : '')).join(', ')})`;
        return { text: [call, EDIT_DOCS[op].summary, inputs(editSchema(op))].join('\n') };
      }
      if (Object.hasOwn(IN_SCRIPTS, name)) return { text: `A function for scripts (run_script): ${scriptForm(name)}` };
      if (SCRIPT_FUNCTIONS.includes(name)) return { text: `api.${scriptName(name)} is a function for scripts (run_script), with no tool of its own.` };
      const kinds = kindsIn(all());
      if (name === 'textures') return { text: `generate is { kind, options }. The options of each kind:\n\n${[...kinds].map(([k, s]) => kindText(k, s)).join('\n\n')}` };
      const kind = kinds.get(name);
      if (kind) return { text: `generate: { kind: '${name}', options }, the options:\n${kindText(name, kind)}` };
      const near = [...all().map((t) => t.name), ...listedNames(EDIT_OPS), ...kinds.keys()].filter((n) => n.toLowerCase().includes(name.toLowerCase().replace(/^.*__/, ''))).slice(0, 12);
      throw new ToolRefused(`tool_help: there is no tool, edit, script function or texture kind "${name}"${near.length ? `; near it: ${near.join(', ')}` : ''}. A tool that isn't here has all there is to say in the list.`);
    },
  };
}

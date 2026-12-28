// SPDX-License-Identifier: MIT
// run_script: JavaScript from Claude, run in the QuickJS sandbox (sandbox/run.ts) against the open design. The script
// calls the api by message; its edits are built into a trial copy of the design and companion whenever it reads the
// design (sandbox/trial.ts), and once it has finished they become one undo step named by its description. A script that throws, runs out of time or out of memory changes nothing.
// Files reach a script only as bytes the host passes in (`inputs`), never as paths (spec 2026-12-02-claude-tools-v2-design.md §5.5). A caller that has only
// JSON (the MCP host) names files by path instead; the host reads them through the session's file access, so the
// project folder and the files the user allowed are the only ones a script can be given. The script itself, and helper
// files run before it, can be kept in such files, so a ship is built again with one of `values` changed.
import { checkDelta, MAX_SHAPE_TRIANGLES, withShapeBudget, type CheckDelta, type Edit } from '@drydock-soh/core/api';
import { Bridge, SCRIPT_DATA, SCRIPT_FUNCTIONS } from '../sandbox/bridge';
import { newEngine, runSandbox, SCRIPT_LIMITS, type SandboxOutcome, type ScriptLimits, type ScriptSource, type StopKind } from '../sandbox/run';
import { platformNotes } from './edits';
import type { Session } from '../session';
import { ToolRefused, type ToolDef, type ToolResult } from '../tool';
import { SHEET_FORMS } from './sheets';
import { listedNames, scriptName } from '../names';
import { claudeWords } from './room-tool';

export interface RunScriptInput {
  /** The script; exactly one of code and file. */
  code?: string;
  /** A script file's path, read by the host as an input's is. */
  file?: string;
  /** Plain data the script reads as `values`. */
  values?: Readonly<Record<string, unknown>>;
  /** Script files run before the script, in order. */
  helpers?: readonly string[];
  description: string;
  /**
   * Bytes for the script by name: each given as bytes, or as a path the host reads through the session's file access
   * (FileAccess.read: the project folder, or a file the user allowed). The script sees bytes either way.
   */
  inputs?: Readonly<Record<string, Uint8Array | string>>;
}

export interface RunScriptResult {
  /** What the script returned, as plain data (bytes as Uint8Array; a design as the text "(a design)"). */
  value: unknown;
  /** What the script wrote with console.log and the rest. */
  console: string;
  /** The ids of the parts its edits added or changed. */
  changed: number[];
  /** Those of them that are new. */
  added: number[];
  /** The check problems its edits added and resolved; empty when it made no edits. */
  delta: CheckDelta;
  /** The edits it made, as it got them back. */
  made?: readonly Edit[];
  /** The undo step's report, as the edit tools give it. */
  text: string;
  /** The core's notes on the script's edits, as the edit tools give them; left out when there are none. */
  warnings?: string[];
}

/** A script that threw or was stopped: the design is unchanged. Carries what it wrote to the console. */
export class ScriptFailed extends ToolRefused {
  override name = 'ScriptFailed';
  constructor(
    readonly kind: StopKind,
    readonly reason: string,
    readonly console: string,
  ) {
    super(`run_script: ${kind === 'threw' ? 'the script failed' : 'the script was stopped'}, so the design is unchanged.\n${reason}${console ? `\nConsole:\n${console}` : ''}`);
  }
}

const count = (n: number): string => n.toLocaleString('en-US');

/** `f`'s result, or its refusal with the field in front ("run_script: inputs.ref: ... is outside the project folder ..."). */
async function hostFile<T>(f: () => T | Promise<T>, field: string): Promise<T> {
  try {
    return await f();
  } catch (e) {
    throw new ToolRefused(`run_script: ${field}: ${(e as Error).message}`);
  }
}

/** A script file at most, how many helpers, and `values` as JSON at most: all of them sit in the sandbox's memory. */
const MAX_SCRIPT_BYTES = 1024 * 1024;
const MAX_HELPERS = 16;
const MAX_VALUES_CHARS = 1024 * 1024;

/** A script file as text, under its full path. */
async function source(s: Session, path: string, field: string): Promise<ScriptSource> {
  const bytes = await hostFile(() => s.files.read(path, { maxBytes: MAX_SCRIPT_BYTES }), field);
  return { name: await s.readPath(path), code: await hostFile(() => new TextDecoder('utf-8', { fatal: true }).decode(bytes), field) };
}

/** Refuses anything but a non-empty string. */
const text = (name: string, v: unknown): string => {
  if (typeof v !== 'string' || v === '') throw new ToolRefused(`run_script: ${name} must be a non-empty string`);
  return v;
};

/**
 * Runs a script on the session's open design (see the tool's description). Throws ScriptFailed, with the design and
 * its history unchanged, when the script throws or is stopped. The undo step runs the very steps the trial
 * built, so it gives the design and companion the script saw. A group of edits refused when the script read the design
 * is not in it, and the answer's warnings say so.
 */
export async function runScript(s: Session, input: RunScriptInput, limits: Readonly<ScriptLimits> = SCRIPT_LIMITS): Promise<RunScriptResult> {
  if ((input.code === undefined) === (input.file === undefined)) {
    throw new ToolRefused(`run_script: ${input.code === undefined ? 'give the script as code, or as file, its path' : 'give code or file, not both'}`);
  }
  const code = input.code === undefined ? undefined : text('code', input.code);
  const file = input.file === undefined ? undefined : text('file', input.file);
  const helpers: unknown = input.helpers ?? [];
  if (!Array.isArray(helpers) || helpers.length > MAX_HELPERS) throw new ToolRefused(`run_script: helpers must be a list of at most ${MAX_HELPERS} script files`);
  const helperPaths = helpers.map((h) => text('each of helpers', h));
  const values: unknown = input.values ?? {};
  if (values === null || typeof values !== 'object' || Array.isArray(values) || values instanceof Uint8Array) {
    throw new ToolRefused('run_script: values must be an object of names and plain values, e.g. { "length": 120 }');
  }
  if (JSON.stringify(values).length > MAX_VALUES_CHARS) throw new ToolRefused(`run_script: values come to at most ${count(MAX_VALUES_CHARS)} characters as JSON`);
  const description = text('description', input.description);
  const given = Object.entries(input.inputs ?? {});
  for (const [k, v] of given) {
    if (!(v instanceof Uint8Array) && typeof v !== 'string') {
      throw new ToolRefused(`run_script: inputs.${k} must be a path to a file in the project folder, or bytes (a Uint8Array) an in-process host passes in`);
    }
  }
  s.requireDoc('run_script');
  // Every path's place is checked before any file is read, so one refused path reads nothing.
  // Checked for reading: the reference pictures of a ship allowed from outside the project folder may be read, never written.
  const readable = async (path: string): Promise<void> => void (s.files.locate ? await s.files.locate(path) : s.files.check(path));
  for (const [k, v] of given) if (typeof v === 'string') await hostFile(() => readable(v), `inputs.${k}`);
  if (file !== undefined) await hostFile(() => readable(file), 'file');
  for (const h of helperPaths) await hostFile(() => readable(h), 'helpers');
  const main = file === undefined ? undefined : await source(s, file, 'file');
  const before: ScriptSource[] = [];
  for (const h of helperPaths) before.push(await source(s, h, 'helpers'));
  const inputs: Record<string, Uint8Array> = {};
  let total = 0;
  for (const [k, v] of given) {
    const bytes = typeof v === 'string' ? await hostFile(() => s.files.read(v), `inputs.${k}`) : v;
    total += bytes.length;
    // The inputs come to no more than a run may pass to the api in all: they sit in the sandbox's memory as well.
    if (total > limits.runBytes) {
      throw new ToolRefused(`run_script: inputs.${k} takes the inputs to ${count(total)} bytes; a script's inputs come to at most ${count(limits.runBytes)} bytes in all`);
    }
    inputs[k] = bytes;
  }
  const engine = await newEngine(limits.memoryBytes);
  const prepare = await s.sourcesForEdits();
  // From here on nothing awaits: the script runs on the open design as it is now, and its edits are applied to that
  // same design before any other tool call can change it.
  const unchanged = (): CheckDelta => checkDelta(s.lastProblems, s.lastProblems);
  const { design, companion } = s.requireDoc('run_script');
  const bridge = new Bridge(design, limits, { companion: companion as never, prepare, unkept: s.companionRefusal() });
  // The script's edits share one triangle budget for faces built from shapes, as one apply_edits call does.
  const outcome = withShapeBudget((): SandboxOutcome => {
    const extras = { values: values as Record<string, unknown>, helpers: before, ...(main ? { name: main.name } : {}) };
    const ran = runSandbox(engine, main?.code ?? code!, bridge, inputs, limits, extras);
    if (!ran.ok) return ran;
    try {
      bridge.finish();
    } catch (e) {
      // The edits after the script's last read were refused together, with no read left to say so at.
      return { ok: false, kind: 'threw', error: (e as Error).message, console: ran.console };
    }
    return ran;
  });
  if (!outcome.ok) throw new ScriptFailed(outcome.kind, claudeWords(outcome.error), outcome.console);
  if (bridge.steps.length === 0) {
    return { value: outcome.value, console: outcome.console, changed: [], added: [], delta: unchanged(), text: `${description}: the script made no edits, so the design is unchanged.`, ...(bridge.dropped.length ? { warnings: [...bridge.dropped] } : {}) };
  }
  // applySteps applies them before it awaits its check, so nothing else changes the design in between.
  const r: ToolResult = await s.applySteps(description, bridge.steps, bridge.again);
  const warnings = [...bridge.dropped, ...(r.warnings ?? []), ...platformNotes(bridge.edits)];
  return { value: outcome.value, made: bridge.ran, console: outcome.console, changed: r.changed ?? [], added: r.added ?? [], delta: r.delta ?? unchanged(), text: r.text, ...(warnings.length ? { warnings } : {}) };
}

/** A returned value as text for the model: JSON, bytes shown by their length, cut at 20,000 characters. `made`: the edits the run made. */
function valueText(v: unknown, made: readonly Edit[] = []): string {
  if (v === undefined) return 'nothing';
  // An edit the run made is told by what it did: its arguments are the caller's own, and may be a whole shape. Any other data is the script's own.
  const key = (x: { op: string; args: unknown }): string => JSON.stringify([x.op, x.args], (_k, y: unknown) => (y instanceof Uint8Array ? y.length : typeof y === 'bigint' ? `${y}n` : y));
  let keys: Set<string> | null = null;
  const own = (x: { op: string; args: unknown }): boolean => (keys ??= new Set(made.map(key))).has(key(x));
  const edit = (x: unknown): x is { op: string; args: unknown } => x !== null && typeof x === 'object' && typeof (x as { op?: unknown }).op === 'string' && Array.isArray((x as { args?: unknown }).args);
  const s = JSON.stringify(v, (_k, x: unknown) => (edit(x) && own(x) ? { ...x, op: scriptName(x.op), args: 'left out' } : x instanceof Uint8Array ? `(${x.length} bytes)` : typeof x === 'bigint' ? `${x}n` : typeof x === 'number' && !Number.isFinite(x) ? String(x) : x), 2) ?? String(v);
  return s.length > 20_000 ? `${s.slice(0, 20_000)}... (cut at 20,000 characters)` : s;
}

const seconds = (ms: number): string => `${ms / 1000} s`;
const megabytes = (b: number): string => `${b / 1024 / 1024} MB`;
const SIDE = Math.sqrt(SCRIPT_LIMITS.callPixels);

export const runScriptTool: ToolDef = {
  name: 'run_script',
  description:
    'Runs JavaScript against the open design in a sandbox with no files or network, and applies its edits as one undo step. For work that repeats or has to read the design to decide. ' +
    'The code is the body of an async function: `return` gives the result. ' +
    '`api` has the edits by their camelCase names (api.addPlates(host, plates, opts)), functions that read a design and build shapes, and tables such as api.PART_TYPES. ' +
    'An edit gives back the part it made: const { id } = api.addShape(shape). ' +
    'console.log writes to the output. ' +
    "For rooms use makeRoom, not addRoom (tool_help apply_edits). " +
    `A script that throws, runs past ${seconds(SCRIPT_LIMITS.timeMs)} (api calls: ${seconds(SCRIPT_LIMITS.coreMs)}) or uses more than ${megabytes(SCRIPT_LIMITS.memoryBytes)} changes nothing. ` +
    "Read tool_help run_script before your first script: it lists every api function and table, and the limits. tool_help with an edit's name gives its arguments.",
  more: "`design` is the open design as the edits so far have left it: pass it to a function that takes one, as in api.facesOf(design, id). " + "A refused edit throws and isn't made; a script can catch it and go on. " +
    'An edit gives back id, the part it made; made, all of them where it made several; and gone, the parts it took away. Never count on to the next number: a new part takes the lowest free one, that of a part which went too. The answer names every part made, changed and gone. ' +
    "Face numbers can change when an edit adds, cuts or removes faces: read the part again then. " +
    '`api` has every api function as api.name(...args), called with plain data (numbers, strings, true/false, null, arrays, plain objects, Uint8Array bytes), and the api tables as read-only properties. ' +
    '`design` stands for the open design as the script\'s edits so far have left it; pass it where a function takes a design, as in api.checkDesign(design). It is a handle: the design itself stays outside the sandbox, and designs an api function returns come back as handles too. ' +
    '`inputs` holds the files named in the inputs field, by name, as Uint8Arrays: give each as a path in the project folder (or a file the user allowed), and the host reads it; the script never sees the path. `console.log`, `info`, `warn` and `error` write to the output. ' +
    'The edits made since the script last read `design` (passed it to an api call) are built together at its next read, or when it ends: live symmetry and linked copies follow them then, once for all of them. ' +
    "If that is refused (a sliver at a symmetric part's seam, say), the read throws, none of those edits is made, and the message names them; the script can catch that too, and the answer's warnings repeat it. " +
    'A face number is the number of a stored face of the part as the script last read it, on parts with live symmetry and on linked copies too. An edit that adds, cuts or removes faces can renumber them, so read the part again (api.facesOf(design, id)) before you use a number after one. ' +
    'Stored faces with the same `group` are one face to the user. The shape edits and setFaceAttributes take a whole joined face from any one of them; the UV and texture edits take just the stored faces listed. ' +
    'Each read after an edit rebuilds the symmetric and linked parts that were edited, which is slow on large ones, so find the faces for several edits in one read when you can. ' +
    'If the script calls `api.editWithSymmetry` itself, automatic live symmetry is off for that group of edits: only the parts the call names are rebuilt. Linked copies still follow. ' +
    'Once the script has finished, all its edits are applied to the open design as one undo step and the design is checked again. ' +
    "`design` carries what the design's companion file holds (names, links, symmetry, overlay settings, textures and layers, placed props), and reads, live symmetry and linked copies answer as the finished step will; api.applyEdit and api.applyEdits use it too, and api.decks, api.listStationSets and the like get it when you leave the companion out. The finished step is one list of edits, and the geometry half of each sees the companion as it was when the script started: a setting one edit changes (setFollowsHull, say) affects the shapes of a later call, not of a later edit in the same script, even after a read. Symmetry planes and linked copies are different: a plane that moved with its part, or a new linked copy, counts from the next read on. " +
    `If the script throws, runs longer than ${seconds(SCRIPT_LIMITS.timeMs)} of its own time, spends more than ${seconds(SCRIPT_LIMITS.coreMs)} inside api calls or uses more than ${megabytes(SCRIPT_LIMITS.memoryBytes)}, it is stopped and the design and its undo history are unchanged; the error and the console output come back. ` +
    'The time limits are checked while the script runs and before each api call, not during one, so the host work a script asks for is capped too: ' +
    `one image call (render, contactSheet, generateTexture, renderScreen, markingLayer, pictureZoom) draws at most ${SCRIPT_LIMITS.callPixels.toLocaleString('en-US')} pixels (${SIDE} x ${SIDE}; pass size: ${SIDE} or less to render, whose default is 768) and a run ${SCRIPT_LIMITS.runPixels.toLocaleString('en-US')} in all; ` +
    `drawPicture draws up to 2048 x 2048, a run's pictures coming to ${SCRIPT_LIMITS.runStepPixels.toLocaleString('en-US')} pixels times steps in all, and its time has a limit of its own, ${seconds(SCRIPT_LIMITS.drawMs)} (the tool draw_picture goes further); ` +
    `one call takes at most ${megabytes(SCRIPT_LIMITS.callBytes)} of bytes and a run ${megabytes(SCRIPT_LIMITS.runBytes)}; the PNG and JPEG images passed to one call may come to ${SCRIPT_LIMITS.callImagePixels.toLocaleString('en-US')} pixels once decoded (counted from their headers) and those of a run ${SCRIPT_LIMITS.runImagePixels.toLocaleString('en-US')}; and a run keeps at most ${SCRIPT_LIMITS.heldDesigns} designs it got from the api, ${megabytes(SCRIPT_LIMITS.heldBytes)} in all. One builder call (array, mesh, loft and the rest) makes at most ${MAX_SHAPE_TRIANGLES.toLocaleString('en-US')} triangles, and a run ${SCRIPT_LIMITS.runTriangles.toLocaleString('en-US')} in all, counting the faces calls return and the triangles edits add. A call past these is refused with a message naming the limit. ` +
    `To measure a picture, give it as an input: api.readPicture(inputs.ref) gives { width, height, pixels }, red, green, blue and alpha for each pixel from the top left, at most ${(SCRIPT_LIMITS.callBytes / 4).toLocaleString('en-US')} pixels a call; its region and maxSide options read a part or a smaller one. api.pictureEdges and api.pictureOutline find edges as measure_reference does. ` +
    'A font is a name or bytes, never a path. ' +
    'Keep a long script in a file, to run it again with one value changed: in place of code, file names a script in the project folder (or one the user allowed); values is read as `values` ({} when left out), as in const length = values.length ?? 120; ' +
    `helpers are up to ${MAX_HELPERS} script files run first, in order, in the global scope, so their functions and constants are there for the script (a function of theirs can use api, design and values). Each file is at most ${megabytes(MAX_SCRIPT_BYTES)}. An error names the file and the line in it; a script given as code is script.js. ` +
    'api.setPartName(id, name) names a part in the same step. api.listParts(design) lists the parts: { id, type, name, group, hidden, locked }. api.partsNamed(design, name) gives the ids of the parts with that display name, so a script finds them after their numbers have moved. ' +
    `The edits of sheets, marks and panel lines take what the core takes, not the fields of their tools. ${SHEET_FORMS} ` +
    'uvIslands, markSpot, flatAreas, previewPanelLines and renderTexture take null for their second argument, the companion, and get the design\'s own: api.markSpot(design, null, mark). ' +
    `Console output is kept up to ${SCRIPT_LIMITS.consoleChars / 1024} KB, and the returned value up to ${SCRIPT_LIMITS.valueChars / 1024 / 1024} MB as JSON. ` +
    `The api functions: ${listedNames(SCRIPT_FUNCTIONS).join(', ')}. The api tables: ${SCRIPT_DATA.join(', ')}.`,
  inputSchema: {
    type: 'object',
    properties: {
      code: { type: 'string', description: "the script: an async function's body; or file" },
      file: { type: 'string', description: "in place of code: a script file, a full path or relative to the design's folder" },
      values: { type: 'object', description: 'plain values the script reads as values.name, to run it again with one changed' },
      helpers: { type: 'array', items: { type: 'string' }, description: 'script files run before it, whose functions it can call' },
      description: { type: 'string', description: "what the script does, in a few words; it names the undo step" },
      inputs: {
        type: 'object',
        additionalProperties: { type: 'string', description: "a file in the project folder or one the user allowed: a full path, or relative to the design's folder" },
        description: `files for the script by name, e.g. { "ref": "refs/side.png" }; the host reads each and the script gets its bytes as inputs.ref. At most ${count(SCRIPT_LIMITS.runBytes)} bytes in all`,
      },
    },
    required: ['description'],
    additionalProperties: false,
  },
  async handler(s, input) {
    if (input === null || typeof input !== 'object' || Array.isArray(input)) throw new ToolRefused('run_script: the input must be an object');
    const { code, description, inputs, file, values, helpers, ...rest } = input as { code?: unknown; description?: unknown; inputs?: unknown; file?: unknown; values?: unknown; helpers?: unknown };
    const extra = Object.keys(rest);
    if (extra.length) throw new ToolRefused(`run_script: there is no field "${extra[0]}"; the fields are code, file, values, helpers, description, inputs`);
    if (inputs !== undefined && inputs !== null && (typeof inputs !== 'object' || Array.isArray(inputs) || inputs instanceof Uint8Array)) {
      throw new ToolRefused('run_script: inputs must be an object of names and paths, e.g. { "ref": "refs/side.png" }');
    }
    const given = Object.fromEntries(Object.entries({ code, file, values, helpers, inputs }).filter(([, v]) => v !== undefined && v !== null));
    const r = await runScript(s, { ...(given as Omit<RunScriptInput, 'description'>), description: description as string });
    return {
      text: `${r.text}\nReturned: ${valueText(r.value, r.made)}${r.console ? `\nConsole:\n${r.console}` : ''}`,
      changed: r.changed,
      added: r.added,
      delta: r.delta,
      ...(r.warnings ? { warnings: r.warnings } : {}),
    };
  },
};

/** The script tool. */
export const scriptTools: readonly ToolDef[] = Object.freeze([runScriptTool]);

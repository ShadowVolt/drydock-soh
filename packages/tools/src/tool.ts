// SPDX-License-Identifier: MIT
// What a tool is, for every host: a name, a description and an input schema for the model, and a handler that works on
// the host's Session. No transport here: the MCP server and the app each turn a ToolDef into their own kind of tool.
import type { CheckDelta } from '@drydock-soh/core/api';
import type { Session } from './session';

/** A JSON Schema, as tool input schemas are written (draft 2020-12 keywords; the tools use a plain subset). */
export interface JsonSchema {
  readonly type?: 'object' | 'string' | 'number' | 'integer' | 'boolean' | 'array' | 'null';
  readonly description?: string;
  readonly properties?: Readonly<Record<string, JsonSchema>>;
  readonly required?: readonly string[];
  readonly additionalProperties?: boolean | JsonSchema;
  readonly items?: JsonSchema;
  readonly enum?: readonly unknown[];
  readonly [keyword: string]: unknown;
}

/**
 * `schema` copied without any key starting `x-`, at every depth: the core marks some fields for a form (`x-unit` on the
 * hull tools' lengths and angles), and a tool schema a model sees carries none of them.
 */
export function withoutExtensions(schema: JsonSchema): JsonSchema {
  const strip = (v: unknown): unknown => {
    if (Array.isArray(v)) return v.map(strip);
    if (v === null || typeof v !== 'object') return v;
    return Object.fromEntries(Object.entries(v).filter(([k]) => !k.startsWith('x-')).map(([k, x]) => [k, strip(x)]));
  };
  return strip(schema) as JsonSchema;
}

/** What a tool call gives back. A refusal is a thrown Error, whose message the host shows as the call's error. */
export interface ToolResult {
  /** What happened, in plain words, for the model and the user. */
  text: string;
  /** Pictures, each with a text description for models without vision. */
  images?: { png: Uint8Array; description: string }[];
  /** The ids of the parts the call added or changed. */
  changed?: number[];
  /** Those of them that are new. */
  added?: number[];
  /** The check problems the call added and resolved, against the check before it. */
  delta?: CheckDelta;
  /** What the core wants the builder to know about the edit (its notes). */
  warnings?: string[];
}

export interface ToolDef {
  /** snake_case, unique among the tools. */
  name: string;
  /** What a host lists, with every request where the client holds no tools back: what the tool is for and what decides whether to call it. */
  description: string;
  /** What only some calls need, for tool_help: rarer cases, limits, the full list of something. */
  more?: string;
  /** The input: always an object schema. */
  inputSchema: JsonSchema;
  handler(s: Session, input: unknown): Promise<ToolResult>;
}

/** At most this many runs of part ids, and this many named parts, are written out in an answer. */
const MAX_RUNS = 5;
const MAX_NAMED = 20;
/**
 * "New: parts 14 to 16, 21 and 30.": every id while there are few runs of them, then the first and how to get the rest; '' for none. `nameOf` gives a part's display name:
 * those that have one are told with it, "New: part 14 (Nacelle) and parts 15 to 18.".
 */
export const newParts = (ids: readonly number[] = [], nameOf?: (id: number) => string | null): string => partsLine('New', ids, nameOf, ', which list_parts has');

/** The same for other parts, under the word `what`: "Gone: part 3.". `rest` follows the count of those left out. */
export function partsLine(what: string, ids: readonly number[], nameOf: (id: number) => string | null = () => null, rest = ''): string {
  const named: string[] = [];
  const runs: [number, number][] = [];
  let unnamed = 0;
  let more = 0;
  for (const id of [...ids].sort((a, b) => a - b)) {
    const name = nameOf(id);
    if (name !== null) {
      if (named.length < MAX_NAMED) named.push(`part ${id} (${name})`);
      else more++;
      continue;
    }
    unnamed++;
    const last = runs.at(-1);
    if (last && id === last[1] + 1) last[1] = id;
    else runs.push([id, id]);
  }
  if (!ids.length) return '';
  const said = runs.slice(0, MAX_RUNS).flatMap(([a, b]) => (a === b ? [`${a}`] : b === a + 1 ? [`${a}`, `${b}`] : [`${a} to ${b}`]));
  more += runs.slice(MAX_RUNS).reduce((n, [a, b]) => n + b - a + 1, 0);
  const joined = (list: readonly string[]): string => (list.length < 2 ? (list[0] ?? '') : `${list.slice(0, -1).join(', ')} and ${list.at(-1)}`);
  // The unnamed run together under one "part(s)"; the named come first, each by itself.
  const word = unnamed === 1 ? 'part' : 'parts';
  const items = [...named, ...(said.length ? [`${word} ${more ? said.join(', ') : joined(said)}`] : [])];
  return `${what}: ${more ? `${items.join(', ')} and ${more} more${rest}` : joined(items)}.`;
}

/** A tool's refusal of its input or of the session's state (no design open, unsaved changes). */
export class ToolRefused extends Error {
  override name = 'ToolRefused';
}

/**
 * Refuses a file name that ends in .final.SoH, in any case, for a tool that writes something other than a final copy
 * (a picture, say) to a path the caller names: only finalize_design writes that name, after the checks Finalize runs.
 */
export function refuseFinalCopyName(tool: string, field: string, path: string): void {
  if (/\.final\.soh$/i.test(path)) {
    throw new ToolRefused(`${tool}: ${field} ${path} ends in .final.SoH, the name of a final copy, and only finalize_design writes those. Give the file another name. Nothing was written.`);
  }
}

/** 'any' is for a field that takes more than one type: its schema says which, and the tool checks it. */
type FieldType = 'string' | 'boolean' | 'integer' | 'number' | 'array' | 'object' | 'any';
/** A field: its type, whether it is needed, and what it is; `schema` gives a structured field its full schema. */
type Fields = Readonly<Record<string, { type: FieldType; required?: boolean; description: string; items?: JsonSchema; schema?: JsonSchema }>>;
type ValueOf<T extends FieldType> = T extends 'string' ? string : T extends 'boolean' ? boolean : T extends 'array' ? unknown[] : T extends 'object' ? Record<string, unknown> : T extends 'any' ? unknown : number;
type Values<F extends Fields> = {
  [K in keyof F]: ValueOf<F[K]['type']> | (F[K]['required'] extends true ? never : undefined);
};

/** The object schema for `fields`. */
export function objectSchema(fields: Fields): JsonSchema {
  const properties: Record<string, JsonSchema> = {};
  for (const [k, f] of Object.entries(fields)) {
    properties[k] = f.schema ? { ...f.schema, description: f.description } : { ...(f.type === 'any' ? {} : { type: f.type }), description: f.description, ...(f.items ? { items: f.items } : {}) };
  }
  const required = Object.entries(fields).filter(([, f]) => f.required).map(([k]) => k);
  return { type: 'object', properties, ...(required.length ? { required } : {}), additionalProperties: false };
}

/**
 * The tool's input read against `fields`: an object (or nothing, for a tool whose fields are all optional) with only
 * those fields, each of its type; null counts as left out. Refuses anything else, naming the tool and the field.
 */
export function readInput<F extends Fields>(tool: string, fields: F, given: unknown): Values<F> {
  const input = given ?? {};
  if (typeof input !== 'object' || Array.isArray(input)) throw new ToolRefused(`${tool}: the input must be an object`);
  const out: Record<string, unknown> = {};
  for (const k of Object.keys(input)) {
    if (!Object.hasOwn(fields, k)) {
      const known = Object.keys(fields);
      throw new ToolRefused(`${tool}: there is no field "${k}"; ${known.length ? `the fields are ${known.join(', ')}` : 'it takes none'}`);
    }
  }
  for (const [k, f] of Object.entries(fields)) {
    const v = (input as Record<string, unknown>)[k];
    if (v === undefined || v === null) {
      if (f.required) throw new ToolRefused(`${tool}: ${k} is needed (${f.description})`);
      continue;
    }
    const fine =
      f.type === 'any' ? true
      : f.type === 'array' ? Array.isArray(v)
      : f.type === 'object' ? typeof v === 'object' && !Array.isArray(v) && !(v instanceof Uint8Array)
      : f.type === 'integer' ? Number.isInteger(v)
      : f.type === 'number' ? typeof v === 'number' && Number.isFinite(v)
      : typeof v === f.type && !(f.type === 'string' && v === '');
    if (!fine) {
      const want = { string: 'a non-empty string', boolean: 'true or false', integer: 'a whole number', number: 'a number', array: 'a list', object: 'an object of names and values', any: 'a value' }[f.type];
      throw new ToolRefused(`${tool}: ${k} must be ${want}`);
    }
    out[k] = v;
  }
  return out as Values<F>;
}

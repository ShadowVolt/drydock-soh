// SPDX-License-Identifier: MIT
// What a host puts in its tool list. A client that doesn't hold tools back sends the whole list with every request, so
// the list carries each tool's inputs in a short form: a flat field stays JSON Schema, and a structured one gets its
// JSON type and a line of notation in its description ({ part: int, faces: 'all' | int[] }), about a quarter of the
// schema's length. A shape used twice in one tool is named and written once. The ToolDef keeps the whole schema:
// tool_help (tools/help.ts) writes it out in the same notation with nothing left out.
//
// The short form leaves out limits, what no caller fills (bytes, second spellings) and the options of each kind of
// texture, and says long descriptions in the shorter words of briefs.ts. Whatever the whole schema accepts, the short one accepts too. The tools check their
// input themselves and say what is wrong with it.
import { briefly } from './briefs';
import type { JsonSchema, ToolDef } from './tool';

/** A schema's subschemas, as the notation reads them. */
type S = JsonSchema & {
  readonly anyOf?: readonly S[];
  readonly oneOf?: readonly S[];
  readonly $ref?: string;
  readonly const?: unknown;
  readonly minimum?: number;
  readonly maximum?: number;
  readonly exclusiveMinimum?: number;
  readonly exclusiveMaximum?: number;
  readonly minItems?: number;
  readonly maxItems?: number;
};

/**
 * `schema` with each local `$ref` ("#/$defs/name") replaced by the definition it names, and `$defs` dropped. Clients
 * differ in how they follow one, so no list has any. A reference that loops, or one that isn't to $defs, is refused:
 * the tools have neither.
 */
export function inlineRefs(schema: JsonSchema): JsonSchema {
  const defs = (schema.$defs ?? {}) as Record<string, JsonSchema>;
  const walk = (node: unknown, via: readonly string[]): unknown => {
    if (Array.isArray(node)) return node.map((n) => walk(n, via));
    if (node === null || typeof node !== 'object') return node;
    const obj = node as Record<string, unknown>;
    if (typeof obj.$ref === 'string') {
      const m = /^#\/\$defs\/([^/]+)$/.exec(obj.$ref);
      const def = m ? defs[m[1]!] : undefined;
      if (!m || !def) throw new Error(`the schema refers to ${obj.$ref}, which is not in its $defs`);
      if (via.includes(m[1]!)) throw new Error(`the schema's $defs/${m[1]} refers to itself`);
      const { $ref: _ref, ...rest } = obj;
      // Keywords beside the $ref (a field's own description) win over the definition's.
      return { ...(walk(def, [...via, m[1]!]) as object), ...(walk(rest, via) as object) };
    }
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(obj)) if (k !== '$defs') out[k] = walk(v, via);
    return out;
  };
  return walk(schema, []) as JsonSchema;
}

const arms = (s: S): readonly S[] | undefined => s.anyOf ?? s.oneOf;

/** The kinds of texture Drydock draws, when `s` is the choice between them ({ kind, options } each), else null. */
export function textureKinds(s: JsonSchema): readonly { kind: string; schema: JsonSchema }[] | null {
  const a = arms(s as S);
  if (!a || a.length < 6) return null;
  const kinds = a.map((x) => ({ kind: (x.properties?.kind as S | undefined)?.const, schema: x }));
  return kinds.every((k) => typeof k.kind === 'string') ? (kinds as { kind: string; schema: JsonSchema }[]) : null;
}

/** Whether a value of `s` can only come as bytes, which JSON can't carry. */
const needsBytes = (s: S): boolean => {
  if (arms(s)) return arms(s)!.every(needsBytes);
  if (s.type === undefined && s.const === undefined && s.enum === undefined) return /JSON can't carry them/.test(s.description ?? '');
  if (s.type === 'array') return s.items !== undefined && needsBytes(s.items as S);
  return (s.required ?? []).some((k) => s.properties?.[k] !== undefined && needsBytes(s.properties[k] as S));
};

/** The names a tuple's description gives its places: "a point [x, y, z]" as "[x, y, z]". */
const placesIn = (text: string, n: number): string | null => new RegExp(`\\[(?:[a-z]+, ){${n - 1}}[a-z]+\\]`).exec(text)?.[0] ?? null;

const q = (v: unknown): string => (typeof v === 'string' ? `'${v}'` : String(v));

/** Fields two or more objects of a tool share, written once under a name. */
interface Group {
  readonly name: string;
  readonly fields: readonly string[];
}

interface Form {
  /** The whole schema: every limit, and the choices that need bytes. */
  readonly whole: boolean;
  /** The names given to shapes used twice, by the shape's notation. */
  readonly names: ReadonlyMap<string, string>;
  readonly groups: readonly Group[];
  /** Hears of each shape as it is written, with the field it is in. */
  seen?(text: string, field: string): void;
  /** Hears of each object's fields as they are written. */
  fields?(texts: readonly string[]): void;
}

/** A description without what the field's name and its notation say already. */
function shorter(description: string, field: string, type: string): string {
  let d = description
    .replace(/ \(\w+(?:Profile|Command)\)/g, '')
    // The choices of an object listed at the end: "a section: points, or { ellipse }, { spline } or { mirror }".
    .replace(/^(?:([^:{]*): )?(?:(?:(?:\[[^\]]*\] )?points|\{(?:[^{}]|\{[^{}]*\})*\}|'all')(?:,? or |, |$))+$/, '$1');
  const range = /(-?[\d.]+)\.\.(-?[\d.]+)/.exec(type);
  if (range) d = d.replace(`, ${range[1]} to ${range[2]}`, '').replace(` (${range[1]} to ${range[2]})`, '');
  if (/^\[[a-z]/.test(type)) d = d.replace(` ${/^\[[^\]]*\]/.exec(type)![0]}`, '').replace(/^\[[^\]]*\],? ?/, '');
  // "the faces" of faces, "how many" of count.
  const bare = d.replace(/^(?:the|an?|its|one|their) /, '').replace(/s$/, '');
  return bare === field.replace(/s$/, '') || d === type || d === range?.slice(1).join(' to ') || d === 'how many' ? '' : d;
}

/** A field no caller of a tool fills: a second spelling, bytes, or what the host puts in itself. */
const notForCallers = (s: S): boolean => /^the same as \w+$|the host fills these/.test(s.description ?? '') || needsBytes(s);

/** A choice of words whose description names each of them: the description says it all. */
const saysChoices = (s: S): boolean => s.enum !== undefined && s.enum.every((v) => typeof v === 'string' && s.description?.includes(`'${v}'`));

/** A field's own words after its notation. */
function comment(s: S, field: string, type: string, form: Form): string {
  const d = form.whole ? (s.description ?? '') : shorter(s.description ?? '', field, type);
  return d && !(!form.whole && saysChoices(s)) ? ` (${d})` : '';
}

/** `s` in the notation. `field` is the name of the field it stands in, for naming a shape used twice. */
function notation(s: S, field: string, form: Form): string {
  const given = arms(s);
  const kinds = textureKinds(s);
  let out: string;
  if (!form.whole && saysChoices(s)) return `(${s.description!})`;
  if (kinds) {
    out = `{ kind: ${kinds.map((k) => q(k.kind)).join(' | ')}, options?: {} (tool_help with a kind lists them) }`;
  } else if (given) {
    const kept = form.whole ? given : given.filter((a) => !needsBytes(a));
    out = [...new Set((kept.length ? kept : given).map((a) => {
      const t = notation(a, field, form);
      return `${t}${form.whole || !a.properties ? comment(a, field, t, form) : ''}`;
    }))].join(' | ');
  } else if (s.const !== undefined) out = q(s.const);
  else if (s.enum) out = s.enum.length > 40 && !form.whole ? 'string' : s.enum.map(q).join(' | ');
  else if (s.type === 'array') out = arrayOf(s, field, form);
  else if (s.type === 'object' || s.properties) out = objectOf(s, field, form);
  else if (s.type === 'integer' || s.type === 'number') out = numberOf(s, form.whole);
  else out = s.type ?? 'any';
  if (out.length > 60) {
    form.seen?.(out, field);
    const name = form.names.get(out);
    if (name) return name;
  }
  return out;
}

function numberOf(s: S, whole: boolean): string {
  const t = s.type === 'integer' ? 'int' : 'number';
  const low = s.minimum ?? s.exclusiveMinimum;
  const high = s.maximum ?? s.exclusiveMaximum;
  if (low !== undefined && high !== undefined && (whole || high < 65535)) {
    return `${t} ${s.exclusiveMinimum !== undefined ? 'over ' : ''}${low}..${s.exclusiveMaximum !== undefined ? 'under ' : ''}${high}`;
  }
  if (!whole) return t;
  if (low !== undefined) return `${t} ${s.exclusiveMinimum !== undefined ? '>' : '>='} ${low}`;
  if (high !== undefined) return `${t} ${s.exclusiveMaximum !== undefined ? '<' : '<='} ${high}`;
  return t;
}

function arrayOf(s: S, field: string, form: Form): string {
  const items = s.items as S | undefined;
  if (!items) return 'any[]';
  const n = s.minItems === s.maxItems ? s.minItems : undefined;
  const plain = items.type === 'number' || items.type === 'integer';
  if (n !== undefined && plain) return `${placesIn(s.description ?? '', n) ?? (n === 3 && items.type === 'number' && items.maximum === undefined ? '[x, y, z]' : `${items.type === 'integer' ? 'int' : 'number'}[${n}]`)}`;
  const t = notation(items, field.replace(/s$/, ''), form);
  // A list's own description says what is in it; an item's is kept where the list has none, and in the whole form.
  const of = `${t}${form.whole || !s.description ? comment(items, field, t, form) : ''}`;
  const list = `${/ [|(]/.test(of) && !/^\{.*\}$/.test(of) || / \| /.test(of.replace(/\{.*\}/g, '')) || /^\w+ -?[\d.]+\.\./.test(of) ? `(${of})` : of}[${n ?? ''}]`;
  if (!form.whole || n !== undefined) return list;
  const low = s.minItems ? `at least ${s.minItems}` : '';
  const high = s.maxItems ? `at most ${s.maxItems}` : '';
  return low || high ? `${list} <${[low, high].filter(Boolean).join(', ')}>` : list;
}

/** Fields as one text; neighbors of one type and comment share it: "left, right: number (degrees)". */
function together(fields: readonly string[]): string {
  const out: { names: string[]; rest: string }[] = [];
  for (const f of fields) {
    const at = f.indexOf(': ');
    const last = out.at(-1);
    if (last && last.rest === f.slice(at)) last.names.push(f.slice(0, at));
    else out.push({ names: [f.slice(0, at)], rest: f.slice(at) });
  }
  return out.map((x) => x.names.join(', ') + x.rest).join(', ');
}

function objectOf(s: S, field: string, form: Form): string {
  const fields = Object.entries(s.properties ?? {})
    .filter(([, p]) => form.whole || !notForCallers(p as S))
    .map(([k, p]) => {
      const t = notation(p as S, k, form);
      return `${k}${s.required?.includes(k) ? '' : '?'}: ${t}${comment(p as S, k, t, form)}`;
    });
  if (s.additionalProperties && typeof s.additionalProperties === 'object') {
    const t = notation(s.additionalProperties as S, field, form);
    fields.push(`[name]: ${t}${comment(s.additionalProperties as S, field, t, form)}`);
  }
  form.fields?.(fields);
  let own = fields;
  const shared: string[] = [];
  for (const g of form.groups) {
    if (!g.fields.every((f) => own.includes(f))) continue;
    own = own.filter((f) => !g.fields.includes(f));
    shared.push(g.name);
  }
  const rest = own.length || !shared.length ? [own.length ? `{ ${together(own)} }` : '{}'] : [];
  return [...shared, ...rest].join(' & ');
}

const capital = (w: string): string => w.charAt(0).toUpperCase() + w.slice(1);

/** How much writing `text` once under a name saves over writing it `n` times. */
const saving = (text: string, n: number): number => (n - 1) * text.length - (n + 1) * 10;

/** The fields the most is saved by sharing among the objects `write` writes. */
function groupsFor(write: (form: Form) => void, whole: boolean): Group[] {
  const groups: Group[] = [];
  for (;;) {
    const objects = new Map<string, readonly string[]>();
    write({ whole, names: new Map(), groups, fields: (t) => {
      const left = t.filter((f) => !groups.some((g) => g.fields.every((x) => t.includes(x)) && g.fields.includes(f)));
      if (left.length > 1) objects.set(left.join('\n'), left);
    } });
    const all = [...objects.values()];
    let best: { fields: readonly string[]; saves: number } | null = null;
    for (const [i, a] of all.entries()) {
      for (const b of all.slice(i + 1)) {
        const fields = a.filter((f) => b.includes(f));
        const n = all.filter((o) => fields.every((f) => o.includes(f))).length;
        const saves = fields.length > 1 ? saving(fields.join(', '), n) : 0;
        if (saves > (best?.saves ?? 40)) best = { fields, saves };
      }
    }
    if (!best) return groups;
    groups.push({ name: groups.length ? `Shared${groups.length + 1}` : 'Shared', fields: best.fields });
  }
}

interface Names {
  readonly form: Form;
  /** The definitions `text` needs that no earlier text had: "Edge = { ... }". */
  define(text: string): string[];
}

/** Names for what `write` writes more than once: fields that objects share, then whole shapes, the longest first. */
function namesFor(write: (form: Form) => string, whole: boolean): Names {
  const groups = groupsFor(write, whole);
  const names = new Map<string, string>();
  const uses = (text: string, name: string): number => text.split(new RegExp(`\\b${name}\\b`)).length - 1;
  const given = (): string[] => [...names.values()];
  for (;;) {
    const fieldOf = new Map<string, string>();
    write({ whole, names, groups, seen: (t, field) => {
      if (!names.has(t) && !fieldOf.has(t)) fieldOf.set(t, field);
    } });
    // Counted in the text as it would be read: each named shape's own text once.
    const text = [write({ whole, names, groups }), ...names.keys(), ...groups.map((g) => together(g.fields))].join('\n');
    const best = [...fieldOf].map(([t, field]) => ({ t, field, saves: saving(t, text.split(t).length - 1) })).filter((x) => x.saves > 0).sort((a, b) => b.t.length - a.t.length)[0];
    if (!best) break;
    const base = capital(best.field) || 'Shape';
    let name = base;
    for (let i = 2; given().includes(name) || uses(text, name) > 0; i++) name = `${base}${i}`;
    names.set(best.t, name);
  }
  const bodies = new Map([...groups.map((g) => [g.name, `{ ${together(g.fields)} }`] as const), ...[...names].map(([t, n]) => [n, t] as const)]);
  const defined = new Set<string>();
  const define = (text: string): string[] => {
    const out: string[] = [];
    const need = (t: string): void => {
      for (const [name, body] of bodies) {
        if (defined.has(name) || uses(t, name) === 0) continue;
        defined.add(name);
        // A shape named after this one was found is by its name in this one's text too.
        let said = body;
        for (const [shape, n] of names) if (n !== name) said = said.replaceAll(shape, n);
        out.push(`${name} = ${said}`);
        need(said);
      }
    };
    need(text);
    return out;
  };
  return { form: { whole, names, groups }, define };
}

const simple = (s: S): boolean => (s.enum !== undefined && typesOf(s).length === 1) || !arms(s) && !s.properties && !(s.additionalProperties && typeof s.additionalProperties === 'object') && s.type !== undefined && s.type !== 'object' && !(s.type === 'array' && s.items && !simpleItem(s.items as S));
const simpleItem = (s: S): boolean => !arms(s) && s.type !== 'array' && s.type !== 'object' && s.type !== undefined;

/** The JSON types a value of `s` can have. */
function typesOf(s: S): (string | undefined)[] {
  if (arms(s)) return [...new Set(arms(s)!.flatMap(typesOf))];
  if (s.const !== undefined) return [typeof s.const];
  if (s.enum) return [...new Set(s.enum.map((v) => (v === null ? 'null' : typeof v)))];
  return [s.type];
}

/** A field of a tool's input in the short form. */
function shortField(name: string, s: S, { form, define }: Names): JsonSchema {
  // An edit's own schemas start with the argument's name, which the field has already.
  const said = (s.description ?? '').replace(new RegExp(`^${name}: `), '');
  if (simple(s)) {
    const { minItems: _a, maxItems: _b, exclusiveMinimum: _c, exclusiveMaximum: _e, minimum, maximum, description: _d, items, type, ...rest } = s;
    return {
      type: type ?? (typesOf(s)[0] as JsonSchema['type']),
      ...rest,
      ...(items ? { items: { type: (items as S).type, ...((items as S).enum ? { enum: (items as S).enum } : {}) } as JsonSchema } : {}),
      ...(minimum !== undefined && maximum !== undefined && maximum < 65535 ? { minimum, maximum } : {}),
      ...(said && said !== name ? { description: said } : {}),
    };
  }
  if (needsBytes(s)) return { type: 'object', description: `${said}. It holds bytes, which JSON can't carry` };
  const t = notation(s, name, form);
  const types = typesOf(s);
  const kinds = [...new Set(types.map((x) => (x === 'integer' && types.includes('number') ? 'number' : x)))];
  const typed: JsonSchema = kinds.includes(undefined) ? {} : kinds.length === 1 ? jsonType(kinds[0]!) : { anyOf: kinds.map((k) => jsonType(k!)) };
  const what = !form.whole && saysChoices(s) ? '' : shorter(said, name, t);
  return { ...typed, description: [`${what}${what ? ': ' : ''}${t}`, ...define(t)].join('. ') };
}

// Some clients refuse a list with no word on what is in it.
const jsonType = (type: string): JsonSchema => (type === 'array' ? { type, items: {} } : { type }) as JsonSchema;

/** A tool's input schema in the short form. */
export function shortSchema(schema: JsonSchema): JsonSchema {
  const whole = briefly(inlineRefs(schema), (f) => !notForCallers(f as S)) as S;
  const fields = Object.entries(whole.properties ?? {}) as [string, S][];
  if (!fields.length) return whole;
  const names = namesFor((form) => fields.filter(([, p]) => !simple(p)).map(([k, p]) => notation(p, k, form)).join('\n'), false);
  return {
    type: 'object',
    properties: Object.fromEntries(fields.map(([k, p]) => [k, shortField(k, p, names)])),
    ...(whole.required?.length ? { required: whole.required } : {}),
  };
}

/** `schema` written out whole in the notation, a line for each field. */
export function wholeNotation(schema: JsonSchema): string {
  const whole = inlineRefs(schema) as S;
  const fields = Object.entries(whole.properties ?? {}) as [string, S][];
  const write = (form: Form): string => fields.map(([k, p]) => {
    const t = notation(p, k, form);
    return `${k}${whole.required?.includes(k) ? '' : '?'}: ${t}${comment({ ...p, description: (p.description ?? '').replace(new RegExp(`^${k}: `), '') } as S, k, t, form)}`;
  }).join('\n');
  const { form, define } = namesFor(write, true);
  const text = write(form);
  return [text, ...define(text)].join('\n');
}

/** A tool as a host lists it. */
export interface ListedTool {
  name: string;
  description: string;
  inputSchema: { type: 'object' } & JsonSchema;
}

/** `t` as a host lists it: its description, and its input in the short form. */
export const listedTool = (t: ToolDef, description = t.description): ListedTool => ({
  name: t.name,
  description,
  inputSchema: shortSchema(t.inputSchema) as { type: 'object' } & JsonSchema,
});

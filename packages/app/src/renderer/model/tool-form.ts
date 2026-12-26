// SPDX-License-Identifier: MIT
// The hull tools' options as form rows, read from the edit's own schema (core's EDIT_DOCS, in EDIT_SIGNATURES' order),
// so every tool's panel looks the same and names what Claude's tools name (look brief §5.6). No DOM here: tool-panel.ts
// draws the rows. A number with `x-unit` is a length or an angle; `integer` a count; `enum` a choice; three numbers a
// vector; the structured schemas the user picks in the view (an edge, faces, a bridge end, a plane, ...) a picked row;
// an `anyOf` a choice of forms; an object a group, its optional fields in a closed More options group. A row's value
// sits in a map under its path joined by dots ('opts.levels'), and argsOf puts the edit's arguments back together.
//
// Prior art: schema-driven forms (JSON Forms, react-jsonschema-form: anyOf as a chooser, a separate UI schema for
// labels) as ideas only, and Blender's operator redo panel (a row per property, its description as the tooltip).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { FEET_PER_METER } from '../core-root';

export type Path = readonly (string | number)[];
export type PickKind = 'part' | 'parts' | 'faces' | 'edge' | 'edges' | 'bridgeEnd' | 'plane' | 'cutter' | 'axis' | 'point' | 'section' | 'plates' | 'lines';
export type FormNode =
  | { kind: 'number'; path: Path; label: string; tip: string; unit: 'length' | 'angle' | null; integer: boolean; min?: number; max?: number; required: boolean }
  | { kind: 'bool'; path: Path; label: string; tip: string; required: boolean }
  | { kind: 'choice'; path: Path; label: string; tip: string; options: readonly unknown[]; required: boolean } // ≤ 4 segmented, else dropdown
  | { kind: 'vector'; path: Path; label: string; tip: string; unit: 'length' | null; required: boolean }
  | { kind: 'picked'; path: Path; label: string; tip: string; pick: PickKind; required: boolean; list?: true } // list: the edit takes a bare list (of edges)
  | { kind: 'forms'; path: Path; label: string; tip: string; forms: { label: string; node: FormNode }[]; required: boolean } // anyOf of objects
  | { kind: 'group'; path: Path; label: string; tip: string; children: FormNode[]; required: boolean };

/** A box in feet, as the view gives one (ShipScene.boxOf). */
export type Box = { readonly min: readonly number[]; readonly max: readonly number[] };

type Schema = Readonly<Record<string, unknown>>;

/** The key a row's value sits under: its path joined by dots. */
export function pathKey(path: Path): string {
  return path.join('.');
}

// ------------------------------------------------------------------ the shared structured schemas

/** A schema without its words and units: two copies of one shared schema compare equal. */
function bare(s: unknown): unknown {
  if (Array.isArray(s)) return s.map(bare);
  if (s === null || typeof s !== 'object') return s;
  return Object.fromEntries(Object.entries(s).filter(([k]) => k !== 'description' && k !== 'x-unit').map(([k, v]) => [k, bare(v)]));
}
const shape = (s: unknown): string => JSON.stringify(bare(s));

let known: Map<string, 'edge' | 'faces' | 'bridgeEnd' | 'elements' | 'section'> | null = null;
/**
 * The shared schemas the user picks in the view, by shape. Core doesn't export them, and EDIT_DOCS holds copies with
 * units marked, so they are read from the edits that take them and compared without words or units.
 */
function knownShapes(): Map<string, 'edge' | 'faces' | 'bridgeEnd' | 'elements' | 'section'> {
  if (known) return known;
  const d = api.EDIT_DOCS;
  const plate = (d.addPlates.params.plates as { items: { properties: Record<string, unknown> } }).items;
  known = new Map([
    [shape(d.loopCut.params.edge), 'edge'],
    [shape(d.pushPull.params.region), 'faces'],
    [shape(d.bridge.params.endA), 'bridgeEnd'],
    [shape(d.dissolve.params.elements), 'elements'],
    [shape(plate.properties.outline), 'section'],
  ]);
  return known;
}

/** Fields of one edit the user picks as a whole in the view, by their path from the argument's name. */
const PICKED_FIELDS: Readonly<Record<string, PickKind>> = {
  'slicePart.plane': 'plane',
  'cutPart.cutter': 'cutter',
  'addPlates.plates': 'plates',
  'knifeCut.cut': 'lines',
};

// ------------------------------------------------------------------ words

const ACRONYMS: Readonly<Record<string, string>> = { uv: 'UV', uvs: 'UVs', id: 'ID', ids: 'IDs' };
/** Unit words ending a field's name: the unit shows beside the value instead. */
const UNIT_WORDS = new Set(['deg', 'ft']);

/** A field's name as words: "maxAngleDeg" → "Max angle", "uvTileFt" → "UV tile", "endA" → "End A". */
export function labelOf(name: string): string {
  const words = name.split(/(?=[A-Z])/).filter(Boolean);
  if (words.length > 1 && UNIT_WORDS.has(words.at(-1)!.toLowerCase())) words.pop();
  return words
    .map((w, i) => {
      const acronym = ACRONYMS[w.toLowerCase()];
      if (acronym) return acronym;
      if (w.length === 1 && i > 0) return w.toUpperCase();
      return i === 0 ? w[0]!.toUpperCase() + w.slice(1).toLowerCase() : w.toLowerCase();
    })
    .join(' ');
}

const labelAt = (op: string, path: Path, fallback: string): string => TEXT.toolPanel.labels[`${op}.${pathKey(path)}`] ?? fallback;
const said = (s: Schema): string => (typeof s.description === 'string' ? s.description : '');

// ------------------------------------------------------------------ the schema read as rows

/** What a field's schema can't be offered as by hand: a name (text) or bytes. Left out of the form, not refused. */
const LEFT_OUT = null;

function unknownShape(op: string, path: Path): never {
  throw new Error(`formOf(${op}): the field ${pathKey(path) || '(the argument)'} has a schema shape the form doesn't know`);
}

/** A field as a row; null for one the form leaves out (LEFT_OUT); throws for a shape it doesn't know. */
function nodeOf(op: string, path: Path, s: Schema, required: boolean, siblings: readonly string[], elementPick: 'faces' | 'edges'): FormNode | null {
  const name = String(path.at(-1));
  const label = labelAt(op, path, typeof path.at(-1) === 'number' ? TEXT.toolPanel.item(Number(path.at(-1)) + 1) : labelOf(name));
  const tip = said(s);
  const base = { path, label, tip, required };
  const picked = (pick: PickKind): FormNode => ({ kind: 'picked', ...base, pick });

  const fixed = PICKED_FIELDS[`${op}.${pathKey(path)}`];
  if (fixed) return picked(fixed);
  const k = knownShapes().get(shape(s));
  if (k) return picked(k === 'elements' ? elementPick : k);
  // An axis with a point it passes through: picked in the view as a line (deform's range, array's radial).
  if (name === 'axis' && siblings.includes('through')) return picked('axis');

  if (Array.isArray(s.anyOf)) {
    const forms = (s.anyOf as Schema[]).filter((f) => f.type !== 'null');
    // A field that may be null (a face attribute, cleared): offered as its one other form.
    if (forms.length === 1) return nodeOf(op, path, { ...forms[0]!, description: tip }, required, siblings, elementPick);
    const out = forms.map((f, i) => {
      const node = nodeOf(op, path, f, true, siblings, elementPick);
      if (!node) return unknownShape(op, path);
      return { label: formLabel(op, path, f, i, label), node };
    });
    return { kind: 'forms', ...base, forms: out };
  }
  if ('const' in s) return { kind: 'choice', ...base, options: [s.const] };
  if (Array.isArray(s.enum)) return { kind: 'choice', ...base, options: s.enum };
  if (s.type === 'boolean') return { kind: 'bool', ...base };
  if (s.type === 'number' || s.type === 'integer') {
    const unit = s['x-unit'] === 'ft' ? 'length' : s['x-unit'] === 'deg' ? 'angle' : null;
    return {
      kind: 'number',
      ...base,
      unit,
      integer: s.type === 'integer',
      ...(typeof s.minimum === 'number' ? { min: s.minimum } : {}),
      ...(typeof s.maximum === 'number' ? { max: s.maximum } : {}),
    };
  }
  if (s.type === 'string') return LEFT_OUT;
  if (s.type === 'array') return listOf(op, path, s, base, elementPick);
  if (s.type === 'object') return groupOf(op, path, s, base, elementPick);
  // Bytes: described, with no type, as JSON can't carry them.
  if (Object.keys(s).every((key) => key === 'description')) return LEFT_OUT;
  return unknownShape(op, path);
}

const isNumber = (s: unknown): boolean => s !== null && typeof s === 'object' && ((s as Schema).type === 'number' || (s as Schema).type === 'integer');
const fixedLength = (s: Schema): number | null => (typeof s.minItems === 'number' && s.minItems === s.maxItems ? s.minItems : null);
const isPoint = (s: unknown): boolean => s !== null && typeof s === 'object' && (s as Schema).type === 'array' && isNumber((s as Schema).items) && fixedLength(s as Schema) === 3;

/** Whether `s` is an edge reference (or a weighted crease edge, carrying optional `weight`). */
function isEdgeItem(s: Schema): boolean {
  if (knownShapes().get(shape(s)) === 'edge') return true;
  if (!Array.isArray(s.anyOf)) return false;
  const stripped = {
    ...s,
    anyOf: (s.anyOf as Schema[]).map((v) => {
      if (v.type !== 'object' || !v.properties) return v;
      return { ...v, properties: Object.fromEntries(Object.entries(v.properties as Record<string, unknown>).filter(([k]) => k !== 'weight')) };
    }),
  };
  return knownShapes().get(shape(stripped)) === 'edge';
}

/** A list: three numbers a vector; a few numbers or points one row each; points or edges of any count a picked row. */
function listOf(op: string, path: Path, s: Schema, base: { path: Path; label: string; tip: string; required: boolean }, elementPick: 'faces' | 'edges'): FormNode | null {
  const items = (s.items ?? null) as Schema | null;
  if (!items) return unknownShape(op, path);
  const n = fixedLength(s);
  if (isNumber(items) && n === 3) return { kind: 'vector', ...base, unit: s['x-unit'] === 'ft' || items['x-unit'] === 'ft' ? 'length' : null };
  if (n !== null && n <= 4 && (isNumber(items) || isPoint(items))) {
    const children = Array.from({ length: n }, (_, i) => nodeOf(op, [...path, i], { ...items, description: said(items) || base.tip }, true, [], elementPick)!);
    return { kind: 'group', ...base, children };
  }
  if (isEdgeItem(items)) return { kind: 'picked', ...base, pick: 'edges', list: true };
  if (isPoint(items)) return { kind: 'picked', ...base, pick: 'point' };
  return unknownShape(op, path);
}

/** An object: its required fields, then its optional ones in a closed More options group (or alone, when all are). */
function groupOf(op: string, path: Path, s: Schema, base: { path: Path; label: string; tip: string; required: boolean }, elementPick: 'faces' | 'edges'): FormNode | null {
  const props = (s.properties ?? {}) as Record<string, Schema>;
  const names = Object.keys(props);
  if (!names.length) return unknownShape(op, path);
  const req = new Set(Array.isArray(s.required) ? (s.required as string[]) : []);
  // A bag of one field it must have ({ taper: {...} }, { triangles }): the field stands for it.
  if (names.length === 1 && req.has(names[0]!)) return nodeOf(op, [...path, names[0]!], props[names[0]!]!, base.required, names, elementPick);
  const row = (k: string): FormNode | null => nodeOf(op, [...path, k], props[k]!, req.has(k), names, elementPick);
  const must = names.filter((k) => req.has(k)).map(row).filter((x): x is FormNode => x !== null);
  const may = names.filter((k) => !req.has(k)).map(row).filter((x): x is FormNode => x !== null);
  const more: FormNode = { kind: 'group', path, label: TEXT.toolPanel.moreOptions, tip: '', children: may, required: false };
  if (!must.length) return { kind: 'group', ...base, label: path.length === 1 && path[0] === 'opts' ? labelAt(op, path, TEXT.toolPanel.moreOptions) : base.label, children: may, required: false };
  return { kind: 'group', ...base, children: may.length ? [...must, more] : must };
}

/** A form's name in the chooser: TEXT's override, else its one field's name, else what it is. */
function formLabel(op: string, path: Path, f: Schema, i: number, fieldLabel: string): string {
  const over = TEXT.toolPanel.labels[`${op}.${pathKey(path)}#${i}`];
  if (over) return over;
  if (f.type === 'object' && f.properties) {
    const props = Object.keys(f.properties as object);
    const req = Array.isArray(f.required) ? (f.required as string[]) : [];
    return labelOf(req[0] ?? props[0]!);
  }
  if ('const' in f) return labelOf(String(f.const));
  if (f.type === 'boolean') return TEXT.toolPanel.formOn;
  return TEXT.toolPanel.formNumber(fieldLabel, i + 1);
}

/**
 * Edit `op`'s options as rows, in EDIT_SIGNATURES' order: a part (`id`) or parts (`ids`) argument as a picked row, each
 * structured argument from its EDIT_DOCS schema. `elementPick` is what a points-edges-or-faces argument is picked as
 * (edit mode's select mode); faces by default. Throws for a schema shape the form doesn't know.
 */
export function formOf(op: api.EditOp, elementPick: 'faces' | 'edges' = 'faces'): FormNode[] {
  const docs = api.EDIT_DOCS[op].params;
  return api.EDIT_SIGNATURES[op].flatMap((p): FormNode[] => {
    const path = [p.name];
    const required = !p.optional;
    const label = labelAt(op, path, labelOf(p.name));
    if (p.kind === 'id' || p.kind === 'ids') return [{ kind: 'picked', path, label, tip: '', pick: p.kind === 'id' ? 'part' : 'parts', required }];
    if (p.kind === 'whole' || p.kind === 'number') return [{ kind: 'number', path, label, tip: '', unit: null, integer: p.kind === 'whole', required }];
    const s = docs[p.name];
    if (!s) return unknownShape(op, path);
    const node = nodeOf(op, path, s, required, [], elementPick);
    return node ? [node] : [];
  });
}

/**
 * The edit's arguments from the rows' values, keyed by pathKey: a value under an argument's own name is the argument;
 * values under it ('opts.levels', 'deform.taper.scale.0') build its bags and lists. Arguments with no value are left
 * undefined (a required bag `{}`, so its defaults apply), and trailing ones dropped, as core's edit() drops them.
 */
export function argsOf(op: api.EditOp, values: ReadonlyMap<string, unknown>): unknown[] {
  const args = api.EDIT_SIGNATURES[op].map((p) => {
    if (values.has(p.name)) return values.get(p.name);
    let out: unknown;
    for (const [key, v] of values) {
      if (!key.startsWith(`${p.name}.`) || v === undefined) continue;
      const steps = key.slice(p.name.length + 1).split('.');
      const index = (step: string): string | number => (/^\d+$/.test(step) ? Number(step) : step);
      const empty = (step: string): Record<string, unknown> | unknown[] => (typeof index(step) === 'number' ? [] : {});
      out ??= empty(steps[0]!);
      let at = out as Record<string | number, unknown>;
      steps.forEach((step, i) => {
        const k = index(step);
        if (i === steps.length - 1) at[k] = v;
        else at = (at[k] ??= empty(steps[i + 1]!)) as Record<string | number, unknown>;
      });
    }
    // A bag the edit must have, every field of it left to its default.
    return out === undefined && p.kind === 'object' && !p.optional ? {} : out;
  });
  while (args.length && args[args.length - 1] === undefined) args.pop();
  return args;
}

/** `x` on the nearest of the 1-2-5 steps, nearest on a log scale: 0.35 → 0.5, 0.12 → 0.1, 2.6 → 2. */
function step125(x: number): number {
  const e = 10 ** Math.floor(Math.log10(x));
  const f = x / e;
  return (f < Math.SQRT2 ? 1 : f < Math.sqrt(10) ? 2 : f < Math.sqrt(50) ? 5 : 10) * e;
}

/** A length in feet put on the nearest 1-2-5 step in metres (the shown unit by default), in feet: 0.38 ft → 0.1 m. */
export function niceFeet(ft: number): number {
  return step125(ft / FEET_PER_METER) * FEET_PER_METER;
}

/**
 * What a row starts with: a required length 2 % of the pick's box diagonal, on a 1-2-5 step in metres (the shown unit
 * by default), in feet; a required count its schema minimum; a required choice its first option and a required
 * checkbox off. Anything else starts unset, so core's default applies.
 */
export function startValue(node: FormNode, box: Box | null): unknown {
  if (!node.required) return undefined;
  if (node.kind === 'number') {
    if (node.unit === 'length' && box) {
      const diag = Math.hypot(...[0, 1, 2].map((i) => (box.max[i] ?? 0) - (box.min[i] ?? 0)));
      return diag > 0 ? niceFeet(0.02 * diag) : undefined;
    }
    return node.integer ? node.min : undefined;
  }
  if (node.kind === 'choice') return node.options[0];
  if (node.kind === 'bool') return false;
  return undefined;
}

/**
 * What a refusal's suggested `value` for field `key` sets (its Use button), as [key, value] pairs: the field the form
 * shows there with the forms chosen (`chosen`, by pathKey; the first form when left out), or, for a group of fields
 * `key.0`, `key.1`... (a per-axis taper's two scales), one pair per field from a list. Null when the form shows no such
 * field, or the value doesn't fit the group.
 */
export function useEntries(nodes: readonly FormNode[], chosen: ReadonlyMap<string, number>, key: string, value: unknown): [string, unknown][] | null {
  const find = (ns: readonly FormNode[]): [string, unknown][] | null => {
    for (const n of ns) {
      const k = pathKey(n.path);
      if (n.kind === 'group') {
        const indexed = n.children.length > 0 && n.children.every((c, i) => c.kind === 'number' && pathKey(c.path) === `${key}.${i}`);
        if (k === key && indexed) return Array.isArray(value) && value.length === n.children.length ? n.children.map((c, i) => [pathKey(c.path), value[i]]) : null;
        const inner = find(n.children);
        if (inner) return inner;
      } else if (n.kind === 'forms') {
        const inner = find([n.forms[chosen.get(k) ?? 0]!.node]);
        if (inner) return inner;
      } else if (k === key) return [[key, Array.isArray(value) ? [...value] : value]];
    }
    return null;
  };
  return find(nodes);
}

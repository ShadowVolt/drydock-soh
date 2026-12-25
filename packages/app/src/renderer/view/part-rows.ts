// SPDX-License-Identifier: MIT
// The part table (questions.partTable) by part, and the figures of whole parts. A design never changes, so its rows are
// kept by the design.
import * as api from '@drydock-soh/core/api';
import { PART_FLAGS, type Figure, type Figures, type PartTable } from '@drydock-soh/core-rs';
import { questions } from '../../shared/questions';

export interface PartRow {
  readonly id: number;
  readonly type: number;
  /** Its type's name ('Hull', 'Door'). */
  readonly typeName: string;
  /** Its group, '' for none. */
  readonly group: string;
  readonly hidden: boolean;
  readonly locked: boolean;
  /** It holds faces of its own (list and quad parts). */
  readonly faces: boolean;
  /** Its shape is kept by state: doors, gear, lifts, turrets. */
  readonly states: boolean;
  /** The palette slots its shown faces show, and the surface effects its stored faces have, a bit each. */
  readonly slots: number;
  readonly effects: number;
}

interface Rows {
  readonly list: readonly PartRow[];
  /** The part an id names: the last of that id. */
  readonly byId: ReadonlyMap<number, PartRow>;
}

const kept = new WeakMap<api.Design, Rows>();
const designs = new WeakMap<PartRow, api.Design>();

/** The design a row was read from; none for one made by hand. */
export const designOfRow = (r: PartRow): api.Design | undefined => designs.get(r);

function rowsFrom(t: PartTable): Rows {
  const flags = t.flags;
  const list = Array.from(t.id, (id, i): PartRow => {
    const bits = flags[i]!;
    const type = t.type[i]!;
    return {
      id,
      type,
      typeName: api.partTypeName(type),
      group: t.group[i] ? t.groups[t.group[i]! - 1]! : '',
      hidden: (bits & PART_FLAGS.hidden) !== 0,
      locked: (bits & PART_FLAGS.locked) !== 0,
      faces: (bits & PART_FLAGS.faces) !== 0,
      states: (bits & PART_FLAGS.states) !== 0,
      get slots() {
        return t.slots[i]!;
      },
      get effects() {
        return t.effects[i]!;
      },
    };
  });
  return { list, byId: new Map(list.map((r) => [r.id, r])) };
}

function rows(d: api.Design): Rows {
  let r = kept.get(d);
  if (!r) {
    r = rowsFrom(questions.partTable({ design: d, companion: api.EMPTY_COMPANION }));
    kept.set(d, r);
    for (const row of r.list) designs.set(row, d);
  }
  return r;
}

/** Every part of `d`, in file order. */
export const partRows = (d: api.Design): readonly PartRow[] => rows(d).list;

/** Part `id` of `d`, or null when it has none. */
export const rowOf = (d: api.Design, id: number): PartRow | null => rows(d).byId.get(id) ?? null;

/**
 * The figures `want` of parts `ids`, over all of them together: of their stored faces, or with `drawn` of what the view
 * draws; with `state`, of that stored state's mesh.
 */
export function figuresOf(d: api.Design, ids: readonly number[], want: readonly Figure[], o: { drawn?: boolean; along?: api.Vec3; state?: number } = {}): Figures {
  const picks = ids.map((part) => ({ part, state: o.state ?? null, faces: null, elements: null }));
  return questions.figures({ design: d, companion: api.EMPTY_COMPANION }, { picks, drawn: o.drawn ?? false, want, along: o.along ?? null });
}

const ownBoxes = new WeakMap<object, FigureBox | null>();
type FigureBox = { readonly min: api.Vec3; readonly max: api.Vec3 };

/**
 * The box of part `id` by itself, whether or not the view draws it: of what it draws, else of its stored faces, else of a
 * path's two ends; null for one with no place at all. By the part, which a step that leaves it alone keeps.
 */
export function ownBox(d: api.Design, id: number): FigureBox | null {
  const part = api.getPart(d, id);
  if (!part) return null;
  let box = ownBoxes.get(part);
  if (box === undefined) {
    box = ((figuresOf(d, [id], ['box'], { drawn: true }).box ?? figuresOf(d, [id], ['box']).box) as FigureBox | null) ?? null;
    const ends = box ? null : api.pathEnds(d, id);
    if (ends?.flat().every(Number.isFinite)) {
      const by = (f: (...x: number[]) => number): api.Vec3 => [0, 1, 2].map((k) => f(...ends.map((e) => e[k]!))) as unknown as api.Vec3;
      box = { min: by(Math.min), max: by(Math.max) };
    }
    ownBoxes.set(part, box);
  }
  return box;
}

/** The bits set in `bits`, lowest first. */
export function bitsOf(bits: number): number[] {
  const out: number[] = [];
  for (let i = 0; i < 32; i++) if ((bits >>> i) & 1) out.push(i);
  return out;
}

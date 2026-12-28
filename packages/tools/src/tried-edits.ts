// SPDX-License-Identifier: MIT
// A list of edits whose later ones name what earlier ones made: `as` calls the parts an edit makes something, and "$name"
// stands for them in the arguments after it. The edits are tried one by one on the design as it is, which is what gives the
// numbers; the caller then applies the list with the numbers in it.
import type { Edit } from '@drydock-soh/core/api';
import { coreEdit } from './names';
import type { Pair } from './questions';
import { Trial, type PrepareEdits } from './sandbox/trial';
import type { Tried } from './session';
import { ToolRefused } from './tool';
import { partsText } from './tools/things';

/** An edit as apply_edits is given it. */
export interface NamedEdit {
  readonly op: string;
  readonly args: readonly unknown[];
  readonly as?: string | null;
}

/** The edits that may take away parts they don't name as plain numbers: only a trial tells which. */
const MAY_TAKE = /^(make(Door|Gear|Turret|Window|Room)|removeRoom|deleteRoom|mergeRooms|roomTo|updateProps|revert|takeOut|putBack|useAs|adopt|withSymmetry|withLinked)/;

const isNamed = (e: NamedEdit | null | undefined): boolean => e?.as !== undefined && e.as !== null;

/** Whether the list has to be tried first. */
export const needsTrial = (edits: readonly NamedEdit[]): boolean =>
  edits.some(isNamed) || edits.slice(0, -1).some((e) => MAY_TAKE.test(String(coreEdit(e as unknown as Edit)?.op)));

/** `args` with every "$name" as the number it stands for. In a list inside them, one that stands for several parts is all of them. `lost`: the parts of a name that are gone, each with the edit that took it. */
function filled(args: readonly unknown[], made: ReadonlyMap<string, readonly number[]>, lost: ReadonlyMap<string, ReadonlyMap<number, number>>): unknown[] {
  const ids = (v: unknown): readonly number[] | null => {
    const m = typeof v === 'string' ? /^\$([A-Za-z_]\w*)(?:\.(\d+))?$/.exec(v) : null;
    if (!m) return null;
    const all = made.get(m[1]!);
    if (!all) throw new Error(`no edit before it is as: "${m[1]}"${made.size ? `; there is ${[...made.keys()].join(', ')}` : ''}`);
    const one = m[2] === undefined ? undefined : all[Number(m[2]) - 1];
    if (m[2] !== undefined && one === undefined) throw new Error(`there is no ${String(v)}: $${m[1]} is ${partsText(all)}`);
    const asked = one === undefined ? all : [one];
    // Its number may be another part's by now.
    const k = all.findIndex((id) => asked.includes(id) && lost.get(m[1]!)?.has(id));
    if (k >= 0) throw new Error(`$${m[1]}${all.length > 1 ? `.${k + 1}` : ''} was joined or deleted by edit ${lost.get(m[1]!)!.get(all[k]!)!}`);
    return asked;
  };
  const walk = (v: unknown): unknown => {
    if (Array.isArray(v)) return v.flatMap((x): readonly unknown[] => ids(x) ?? [walk(x)]);
    const own = ids(v);
    if (own?.length === 1) return own[0];
    if (own) throw new Error(`${String(v)} is ${partsText(own)}: say ${own.length > 3 ? `${String(v)}.1 to ${String(v)}.${own.length}` : own.map((_, i) => `${String(v)}.${i + 1}`).join(' or ')}`);
    if (v === null || typeof v !== 'object' || v instanceof Uint8Array) return v;
    return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, walk(x)]));
  };
  return args.map(walk);
}

/** The edits with the numbers in them, and what the trial found. A refusal names the edit; nothing is changed. `refused` words what the core refuses, given the edits up to that one. `room`: what runs before them, to make room on the palette. */
export function triedEdits(on: Pair, given: readonly NamedEdit[], room: readonly Edit[], prepare: PrepareEdits, refused: (e: unknown, edits: readonly Edit[]) => unknown): { readonly edits: Edit[]; readonly tried: Tried } {
  const trial = new Trial(on, prepare);
  for (const e of room) trial.add(e);
  const made = new Map<string, readonly number[]>();
  const called = new Map<number, string>();
  const lost = new Map<string, Map<number, number>>();
  const names = given.some(isNamed);
  const edits: Edit[] = [];
  given.forEach((e, i) => {
    try {
      const name = e?.as ?? null;
      if (name !== null && (typeof name !== 'string' || !/^[A-Za-z_]\w*$/.test(name))) throw new Error('as must be a name of letters, digits and _');
      if (name !== null && made.has(name)) throw new Error(`as: "${name}" is taken by an edit before it`);
      const edit = coreEdit((names && Array.isArray(e?.args) ? { op: e.op, args: filled(e.args, made, lost) } : e) as Edit);
      edits.push(edit);
      const did = trial.add(edit);
      for (const id of did.gone) {
        called.delete(id);
        for (const [n, ids] of made) if (ids.includes(id) && !lost.get(n)?.has(id)) lost.set(n, (lost.get(n) ?? new Map<number, number>()).set(id, i + 1));
      }
      if (name === null) return;
      if (!did.made.length) throw new Error(`as: "${name}", but it makes no part`);
      made.set(name, did.made);
      did.made.forEach((id, k) => called.set(id, did.made.length > 1 ? `$${name}.${k + 1}` : `$${name}`));
    } catch (x) {
      const why = refused(x, edits);
      throw new ToolRefused(`edit ${i + 1} (${String(e?.op)}): ${why instanceof Error ? why.message : String(why)}`);
    }
  });
  return { edits, tried: { on: on.design, again: trial.again, called } };
}

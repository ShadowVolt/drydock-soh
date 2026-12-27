// SPDX-License-Identifier: MIT
// The user's things, as a click in the app takes them: the groups the user named, hulls with their panel lines, and stations,
// consoles and turrets with their sets (core's belongings, which guesses nothing beyond these). list_things lists them, and the
// game's own parts when asked; delete_part brings what belongs to a part with it, and copy_parts does the same (copy-parts.ts).
// list_parts, get_part and get_selection name them with thingWords.
//
// Prior art: the app's own click, parts list and Delete (renderer/view/things.ts, context-menu.ts deleteEdits).
import { belongings, deleteElements, deletePart, linesOn, partName, PART_TYPES, partTypeName, volumeParts, type Companion, type Design, type Edit } from '@drydock-soh/core/api';
import { op, type On } from '@drydock-soh/core-rs';
import { questions } from '../questions';
import type { Session } from '../session';
import { objectSchema, readInput, type ToolDef, type ToolResult } from '../tool';

/** At most this many part ids of one kind are written out; the rest are counted. */
const MAX_IDS = 40;

/** "part 4", "parts 4 and 5", "parts 4, 5 and 6". */
export function partsText(ids: readonly number[]): string {
  const s = ids.length > MAX_IDS ? [...ids.slice(0, MAX_IDS).map(String), `${ids.length - MAX_IDS} more`] : ids.map(String);
  return `${ids.length === 1 ? 'part' : 'parts'} ${s.length < 2 ? (s[0] ?? '') : `${s.slice(0, -1).join(', ')} and ${s[s.length - 1]}`}`;
}

/** What each part is a piece of and what comes with it, in words: "panel lines of part 1, in the group "Left nacelle""; '' for nothing. */
export function thingWords(d: Design, c: Companion): (id: number) => string {
  const b = belongings(d, c);
  const of = new Map<number, string>();
  const have = new Map<number, string>();
  for (const x of b.of) {
    for (const id of x.lines) of.set(id, `panel lines of part ${x.part}`);
    for (const id of x.set) of.set(id, `goes with part ${x.part}`);
    have.set(x.part, [x.lines.length ? `with panel lines (${partsText(x.lines)})` : '', x.set.length ? `with its set (${partsText(x.set)})` : ''].filter(Boolean).join(', '));
  }
  for (const x of b.shared) of.set(x.part, `panel lines of ${partsText(x.hulls)}`);
  const group = new Map<number, string>();
  for (const g of Object.values(c.groups ?? {})) for (const id of g.parts) group.set(id, `in the group ${JSON.stringify(g.name)}`);
  return (id) => [of.get(id), have.get(id), group.get(id)].filter(Boolean).join(', ');
}

/** A part and the parts that go with it wherever it is taken: the rest of a station's, console's or turret's set. Panel lines are linesOn's. */
export function withSets(d: Design, c: Companion, ids: readonly number[]): number[] {
  const sets = new Map(belongings(d, c).of.map((x) => [x.part, x.set]));
  return [...new Set(ids.flatMap((id) => [id, ...(sets.get(id) ?? [])]))];
}

// ------------------------------------------------------------------ delete_part

const DELETE_FIELDS = {
  id: { type: 'integer', required: true, description: 'the part, by id' },
  alone: { type: 'boolean', description: 'true to delete this part only, and leave what belongs to it' },
} as const;

/**
 * The edits that delete part `id` with what belongs to it, as Delete does in the app: a hull's panel lines and a station's set. Lines
 * that also lie on other hulls lose the faces on this one, before it goes, so that no line is left over nothing.
 */
function deleteWith(d: Design, c: Companion, id: number): { readonly edits: Edit[]; readonly went: number[]; readonly cut: number[] } {
  const whole = withSets(d, c, [id]);
  const lines = linesOn(d, c, whole);
  // Faces come off a Hull or a Mesh part; a shared line of another type stays as it is.
  const cut = lines.filter((x) => !x.all && ['Hull', 'Mesh'].includes(partTypeName(questions.part(d, x.part)!.type)));
  const gone = [...new Set([...whole, ...lines.filter((x) => x.all).map((x) => x.part)])];
  return {
    edits: [...cut.map((x) => deleteElements(x.part, { faces: [...x.faces] })), ...gone.map((p) => deletePart(p))],
    went: gone.filter((p) => p !== id),
    cut: cut.map((x) => x.part),
  };
}

const deletePartTool: ToolDef = {
  name: 'delete_part',
  description:
    "Deletes a part with what belongs to it, in one undo step: a hull's panel lines, and the rest of a station's, console's or turret's set. " +
    'Panel lines that lie over other hulls too lose only the faces on this one. alone: true deletes the one part. Refused while another part, a bay or an FTL list still names what would go.',
  more: 'In a script or apply_edits, deletePart(id) deletes the one part.',
  inputSchema: objectSchema(DELETE_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const { id, alone } = readInput('delete_part', DELETE_FIELDS, input);
    const doc = s.requireDoc('delete_part');
    // A part the design hasn't is the edit's to refuse.
    if (alone === true || !questions.part(doc.design, id)) return s.edit('delete part', [deletePart(id)]);
    const { edits, went, cut } = deleteWith(doc.design, doc.companion, id);
    const r = await s.edit('delete part', edits);
    const said = [went.length ? `With part ${id} went ${partsText(went)}.` : '', cut.length ? `The faces on it were cut from ${partsText(cut)}, panel lines it shares with other hulls.` : ''].filter(Boolean);
    return said.length ? { ...r, text: [...said, r.text].join('\n') } : r;
  },
};

// ------------------------------------------------------------------ list_things

/** The types whose parts are the game's own, by what list_things calls them (the app's renderer/view/game-parts.ts). */
const GAME_TYPES: ReadonlyMap<number, string> = new Map([
  [PART_TYPES.RoomVoid, 'walkable spaces'],
  [PART_TYPES.PathWalk, 'crew paths and ladders'],
  [PART_TYPES.PathLadder, 'crew paths and ladders'],
  [PART_TYPES.Barrier, 'barriers'],
  [PART_TYPES.HullVoid, 'hull and environment voids'],
  [PART_TYPES.EnvironmentVoid, 'hull and environment voids'],
  ...[PART_TYPES.BerthCapt, PART_TYPES.BerthCrew, PART_TYPES.BerthOfficer, PART_TYPES.BerthPassenger, PART_TYPES.BerthTroop, PART_TYPES.TroopPost, PART_TYPES.CitizenPost, PART_TYPES.LivestockPost]
    .map((t): [number, string] => [t, 'berths and posts']),
]);

const LIST_FIELDS = { game: { type: 'boolean', description: "true to list the game's own parts too, by kind: walkable spaces, paths, barriers, voids, unseen hull, berths and posts" } } as const;

/** How many groups, hulls or stations are written out; the rest are counted. */
const MAX_LINES = 60;

const listThingsTool: ToolDef = {
  name: 'list_assemblies',
  description:
    "Lists the open design as the user sees it: the groups they named, hulls with their panel lines, stations, consoles and turrets with their sets, and how many other parts there are by type. " +
    "The game's own parts (walkable spaces, crew paths, barriers, voids, unseen hull) are only counted; game: true lists their ids. Act on a thing by its main part's id: delete_part and copy_parts_to_point bring what belongs to it. list_parts lists every part.",
  inputSchema: objectSchema(LIST_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const { game } = readInput('list_assemblies', LIST_FIELDS, input);
    const { design: d, companion: c } = s.requireDoc('list_assemblies');
    const t = questions.partTable(d);
    const types = new Map(Array.from(t.id, (id, i) => [id, t.type[i]!] as const));
    const title = (id: number): string => {
      const name = partName(c, id);
      return `${id} ${partTypeName(types.get(id)!)}${name === null ? '' : ` ${JSON.stringify(name)}`}`;
    };
    // The game's own, by kind.
    const volume = new Set(volumeParts(d));
    const theirs = new Map<string, number[]>();
    for (const [id, type] of types) {
      const kind = GAME_TYPES.get(type) ?? (volume.has(id) ? 'boxes added for hull volume' : undefined)
        ?? (type === PART_TYPES.Hull && op('surface.finishValues', { on: { design: d, companion: c } as unknown as On, faces: [{ part: id }] }).opacity === 0 ? 'hull that is fully see-through' : undefined);
      if (kind) theirs.set(kind, [...(theirs.get(kind) ?? []), id]);
    }
    const lines: string[] = [];
    const capped = (rows: readonly string[]): string[] => (rows.length > MAX_LINES ? [...rows.slice(0, MAX_LINES), `and ${rows.length - MAX_LINES} more`] : [...rows]);
    const groups = Object.entries(c.groups ?? {});
    if (groups.length) {
      lines.push("The user's groups:", ...capped(groups.map(([key, g]) => `  ${key} ${JSON.stringify(g.name)}${g.within === undefined ? '' : ` inside ${g.within}`}: ${g.parts.length ? partsText(g.parts) : 'the groups inside it'}`)));
    }
    const b = belongings(d, c);
    const hulls = b.of.filter((x) => x.lines.length);
    if (hulls.length) lines.push('Hulls with panel lines:', ...capped(hulls.map((x) => `  ${title(x.part)}: ${partsText(x.lines)}`)));
    if (b.shared.length) lines.push('Panel lines over several hulls:', ...capped(b.shared.map((x) => `  part ${x.part}: on ${partsText(x.hulls)}`)));
    const sets = b.of.filter((x) => x.set.length);
    if (sets.length) lines.push('Stations, consoles and turrets with their sets:', ...capped(sets.map((x) => `  ${title(x.part)}: ${partsText(x.set)}`)));
    const told = new Set([...groups.flatMap(([, g]) => g.parts), ...b.of.flatMap((x) => [x.part, ...x.lines, ...x.set]), ...b.shared.map((x) => x.part), ...[...theirs.values()].flat()]);
    const others = new Map<string, number>();
    for (const [id, type] of types) if (!told.has(id)) others.set(partTypeName(type), (others.get(partTypeName(type)) ?? 0) + 1);
    if (others.size) lines.push(`Other parts: ${[...others].sort((x, y) => y[1] - x[1]).map(([name, n]) => `${name} ${n}`).join(', ')}.`);
    if (theirs.size) {
      lines.push(game === true ? "The game's own parts:" : `The game's own parts (game: true lists them): ${[...theirs].map(([kind, ids]) => `${kind} ${ids.length}`).join(', ')}.`);
      if (game === true) lines.push(...[...theirs].map(([kind, ids]) => `  ${kind}: ${partsText(ids)}`));
    }
    return { text: lines.length ? lines.join('\n') : 'No parts yet.' };
  },
};

/** The tools of the user's things. */
export const thingTools: readonly ToolDef[] = Object.freeze([listThingsTool, deletePartTool]);

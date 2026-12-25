// SPDX-License-Identifier: MIT
// The Outliner's rows, with no DOM: one row a part in part id order, in the words the status bar and the hover name use
// (rowLabel: what it is and where, or the name the user gave), with its hide and lock flags and whether it is selected
// or active. A group the user made stands as one row by its name; its parts have rows while one is inside it, while one
// of them is picked without the rest, and while a search finds them. Then the filter, by kind, place, room and name; the range Shift+click takes; and which rows are drawn for the list's scroll position, so a
// 5,000-part design draws a screenful of rows and not 5,000.
//
// Prior art: Blender's Outliner (its filter field, Shift+click range, the eye and selectability toggles); virtualized
// lists, which draw only the rows in sight over a spacer the height of the whole list.
import * as api from '@drydock-soh/core/api';
import { rowLabel } from '../view/picking';
import { partNames } from '../view/part-names';
import type { PlacedStatus } from '../props/libraries';
import { TEXT } from '../../shared/text';
import { editTarget } from './edit-mode';
import { partRows, rowOf } from '../view/part-rows';
import { gameKinds, type HiddenKind } from '../view/game-parts';
import { groupChain, groupParts, groupsOf } from '../view/things';
import { formsOf, type DrawnForm } from '../view/drawn-forms';

export interface OutlinerRow {
  readonly id: number;
  readonly label: string;
  readonly hidden: boolean;
  readonly locked: boolean;
  readonly selected: boolean;
  readonly active: boolean;
  /** The prop mark: null for a part outside every prop. */
  readonly prop: RowProp | null;
  /** The kind of a part only the game reads (view/game-parts.ts); null for one of the user's. */
  readonly kind: HiddenKind | null;
  /** The name of the outermost group the part is in; '' for none. */
  readonly within?: string;
  /** The cross-sections of a hull form that keeps them. */
  readonly form?: DrawnForm;
  /** A group's own row: its key and its parts. Its `id` is below 0, which no part has. */
  readonly group?: { readonly key: string; readonly parts: readonly number[] };
}

/** What a form's row says of its sections. */
export const formWords = (f: DrawnForm): string => (f.bothSides ? TEXT.model.form.list.bothSides(f.sections) : TEXT.model.form.list.sections(f.sections));

/** The rows of parts alone: what a range runs over. */
export const partsOnly = (rows: readonly OutlinerRow[]): OutlinerRow[] => rows.filter((r) => !r.group);

/**
 * A row's prop mark: in a design, a placed linked part's prop name, its override and its prop's status; in a library,
 * the prop the part belongs to.
 */
export type RowProp =
  | { readonly kind: 'placed'; readonly name: string; readonly override: api.PartOverride | null; readonly status: PlacedStatus }
  | { readonly kind: 'member'; readonly name: string };

/**
 * The prop mark of every part that has one, by part id, in one pass over the companion (a row never searches it). A
 * placed part's override comes from core's propOverrides (memoized per part, so a redraw compares only what changed); a
 * design with no placed prop never calls it.
 */
function propMarks(d: api.Design, c: api.Companion, status: ((placed: string) => PlacedStatus) | undefined): Map<number, RowProp> {
  const marks = new Map<number, RowProp>();
  const placed = c.props?.placed;
  if (placed && Object.keys(placed).length > 0) {
    const overrides = api.propOverrides(d, c);
    for (const [key, pp] of Object.entries(placed)) {
      const name = c.props?.libraries[pp.library]?.cache[pp.prop]?.name ?? pp.prop;
      const st = status?.(key) ?? 'current';
      for (const x of pp.parts) marks.set(x.id, { kind: 'placed', name, override: overrides.get(x.id) ?? null, status: st });
    }
  }
  for (const prop of Object.values(c.library?.props ?? {})) for (const id of Object.values(prop.members)) marks.set(id, { kind: 'member', name: prop.name });
  return marks;
}

/** `text` as the filter reads it: lower case, its words apart by one space, with one before the first. */
const spaced = (text: string): string => ` ${text.toLowerCase().replace(/[^\p{L}\p{N}#]+/gu, ' ')}`;

/**
 * The filter's words: a row is kept when each of them begins a word of what it is found by, in any order. From the start of
 * a word, so that "port" finds the port side and no Transporter.
 */
function filterWords(filter: string): string[] {
  return spaced(filter).split(' ').filter((w) => w !== '');
}

/**
 * The rows of design `d` in part id order, with the names of companion `c` and the parts `selection` picks; `filter`
 * keeps the rows whose kind, place, room, name, prop or group has each of its words, or that are forms and have it in what their row says of
 * the sections, but for the number ('' keeps every row). `inside` is the
 * group one is inside of (view/things.ts). `status`
 * gives a placed prop's standing (left out, current). The parts in `out`, the game's while they are out of sight, get no
 * row (ShownParts.outOfSight); how many of them the filter fits is outlinerLeftOut's answer.
 */
export function outlinerRows(d: api.Design, c: api.Companion, selection: { ids: readonly number[]; active: number | null }, filter: string, status?: (placed: string) => PlacedStatus, out: ReadonlySet<number> = new Set(), inside: string | null = null): OutlinerRow[] {
  const kinds = gameKinds(d, c);
  const words = filterWords(filter);
  const marks = propMarks(d, c, status);
  const picked = new Set(selection.ids);
  const groups = groupsOf(c);
  const fits = (text: string): boolean => {
    const low = spaced(text);
    // A part's number is found with its # and without.
    return words.every((w) => low.includes(` ${w}`) || (/^\d/.test(w) && low.includes(` #${w}`)));
  };
  const names = partNames(d, c);
  // The groups one is inside of: their parts have rows.
  const open = new Set<string>();
  for (let k = inside; k !== null && groups[k] && !open.has(k); k = groups[k]!.within ?? null) open.add(k);
  // The user's groups come first, as the biggest things. One with nothing in sight has no row.
  const rows: OutlinerRow[] = Object.keys(groups).flatMap((key): OutlinerRow[] => {
    const parts = groupParts(groups, key).filter((id) => !out.has(id));
    const of = parts.flatMap((id) => rowOf(d, id) ?? []);
    const label = groups[key]!.name;
    const around = groups[key]!.within;
    // A group in another stands in that one's row until somebody is inside it.
    if (!of.length || !fits(label) || (!words.length && around !== undefined && groups[around] && !open.has(around))) return [];
    return [{ id: -Number(key.slice('group-'.length)), label, hidden: of.every((p) => p.hidden), locked: of.every((p) => p.locked), selected: parts.some((id) => picked.has(id)) && of.every((p) => p.hidden || p.locked || picked.has(p.id)), active: false, prop: null, kind: null, group: { key, parts } }];
  });
  const outer = new Map(Object.values(groups).flatMap((g) => g.parts.map((id) => [id, groups[groupChain(groups, id).at(-1)!]!.name] as const)));
  const forms = formsOf(c);
  for (const p of [...partRows(d)].sort((a, b) => a.id - b.id)) {
    if (out.has(p.id)) continue;
    const label = rowLabel(p, c);
    const prop = marks.get(p.id) ?? null;
    const within = outer.get(p.id);
    const form = forms.get(p.id);
    if (words.length && !fits([names.get(p.id)?.search ?? label, prop?.name, within, form && formWords(form).replace(/\d+/g, '')].filter(Boolean).join(' '))) continue;
    // In a group and not looked for: a row only inside it, or when picked without the rest of it.
    const home = words.length ? undefined : groupChain(groups, p.id)[0];
    if (home !== undefined && !open.has(home) && (!picked.has(p.id) || groupParts(groups, groupChain(groups, p.id).at(-1)!).every((id) => out.has(id) || picked.has(id)))) continue;
    rows.push({ id: p.id, label, hidden: p.hidden, locked: p.locked, selected: picked.has(p.id), active: selection.active === p.id, prop, kind: kinds.get(p.id) ?? null, ...(within === undefined ? {} : { within }), ...(form && { form }) });
  }
  return rows;
}

/**
 * The parts out of sight that a range over every listed row takes too: those of `out` the filter fits, but for the hidden
 * and locked ones. `rows` are the rows listed; none when the range from `fromId` to `toId` isn't all of them, or there is one row alone.
 */
export function rangeUnlisted(d: api.Design, c: api.Companion, rows: readonly OutlinerRow[], filter: string, out: ReadonlySet<number>, fromId: number | null, toId: number): number[] {
  const ends = [rows[0]?.id, rows.at(-1)?.id];
  if (rows.length < 2 || !out.size || fromId === toId || !ends.includes(fromId ?? undefined) || !ends.includes(toId)) return [];
  return partsOnly(outlinerRows(d, c, { ids: [], active: null }, filter)).filter((r) => out.has(r.id) && !r.hidden && !r.locked).map((r) => r.id);
}

/** How many of the parts out of sight `out` the filter fits, so that a search never says there is nothing when there is. */
export function outlinerLeftOut(d: api.Design, c: api.Companion, filter: string, out: ReadonlySet<number>): number {
  if (!out.size) return 0;
  const shown = new Set(partRows(d).filter((p) => !out.has(p.id)).map((p) => p.id));
  return partsOnly(outlinerRows(d, c, { ids: [], active: null }, filter, undefined, shown)).length;
}

/** A prop mark's tooltip lines: where the part comes from, what differs from the library, and the library's standing. */
export function propMarkTips(p: RowProp): { link: string; override: string | null; status: string | null } {
  const t = TEXT.outliner.prop;
  if (p.kind === 'member') return { link: t.member(p.name), override: null, status: null };
  const o = p.override;
  return { link: t.linked(p.name), override: o ? overrideTip(o) : null, status: p.status === 'current' ? null : t[p.status] };
}

/**
 * An override's tooltip line: shape, paint or both in their own words, a module or a crew spot alone in theirs, and
 * any other mix as the list of what changed.
 */
function overrideTip(o: api.PartOverride): string {
  const t = TEXT.outliner.prop;
  if (!o.module && !o.spots) return o.shape && o.paint ? t.overrideBoth : o.shape ? t.overrideShape : t.overridePaint;
  const kinds = (['shape', 'paint', 'module', 'spots'] as const).filter((k) => o[k] === true).map((k) => t.overrideKinds[k]);
  if (kinds.length === 1) return o.module ? t.overrideModule : t.overrideSpots;
  return t.overrideMany(TEXT.interior.listed(kinds.slice(0, -1), kinds.at(-1)!));
}

/**
 * Shift+click's range: the ids of the rows from `fromId` (the active row) to `toId` (the clicked one), in that order so
 * the clicked row comes last and becomes active, leaving out hidden and locked rows. With no active row among `rows`,
 * the clicked row alone; none when the clicked row can't be picked.
 */
export function rangeIds(rows: readonly OutlinerRow[], fromId: number | null, toId: number): number[] {
  const to = rows.findIndex((r) => r.id === toId);
  if (to < 0) return [];
  // The active part may stand in its group's row.
  let from = fromId === null ? -1 : rows.findIndex((r) => r.id === fromId);
  if (from < 0 && fromId !== null) from = rows.findIndex((r) => r.group?.parts.includes(fromId));
  const start = from < 0 ? to : from;
  const step = to >= start ? 1 : -1;
  const out: number[] = [];
  for (let i = start; ; i += step) {
    const r = rows[i]!;
    // A group's row in the range brings its parts.
    if (!r.hidden && !r.locked) out.push(...(r.group?.parts ?? [r.id]));
    if (i === to) break;
  }
  return out.at(-1) === toId ? out : [];
}

/**
 * A row clicked in edit mode on part `editing` (Blender's Outliner): `id` itself changes nothing ('none'); another part
 * edit mode can open on takes it over, its pick empty ('switch'); any other part leaves edit mode and is selected in
 * object mode ('leave').
 */
export function editModeClick(d: api.Design, editing: number, id: number): 'none' | 'switch' | 'leave' {
  if (id === editing) return 'none';
  return 'part' in editTarget(d, [id], id) ? 'switch' : 'leave';
}

/**
 * The rows to draw for a list scrolled to `scrollTop`, `viewPx` high, of `count` rows `rowPx` high each: those in
 * sight and `extra` more above and below, clamped to the list (last is -1 for an empty list).
 */
export function rowsInSight(o: { scrollTop: number; viewPx: number; rowPx: number; count: number; extra: number }): { first: number; last: number } {
  if (o.count <= 0) return { first: 0, last: -1 };
  const first = Math.max(0, Math.floor(o.scrollTop / o.rowPx) - o.extra);
  const last = Math.min(o.count - 1, Math.ceil((o.scrollTop + o.viewPx) / o.rowPx) - 1 + o.extra);
  return { first: Math.min(first, o.count - 1), last };
}

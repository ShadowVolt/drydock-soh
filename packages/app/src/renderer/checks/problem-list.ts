// SPDX-License-Identifier: MIT
// The problem list's rules, without the DOM: the causes it lists and in what order, which are new, where a row jumps
// to, and which place comes next. Every rule about the game stays in core: the problems, their
// causes, keys and parts come from the check result as core gave it.
import * as api from '@drydock-soh/core/api';
import { KEYMAP, withKeys, type Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import type { ChecksState } from '../document';
import type { Box } from '../view/ship-scene';

export interface ProblemRow {
  key: string;
  problem: api.Problem;
  isNew: boolean;
}

/** One line of the list: a cause, with the problems it stands for. */
export interface CauseRow {
  /** The same from one check to the next, as long as the cause is there. */
  key: string;
  cause: api.ProblemCause;
  problems: ProblemRow[];
  isNew: boolean;
}

/** A line of what the user ignores: a kind, or one place. */
export interface IgnoredRow {
  readonly key: string;
  readonly ignored: api.IgnoredCause;
  readonly problems: readonly api.Problem[];
}

export type CauseView = {
  /** The causes to see to, by what they do to the ship, the worst first; no empty groups. */
  groups: { weight: Exclude<api.ProblemWeight, 'detail'>; rows: CauseRow[] }[];
  /** What nobody would notice in play. */
  details: CauseRow[];
  /** What the user ignores and is there now; nothing else here counts or lists it. */
  ignored: IgnoredRow[];
  fine: readonly api.CauseTopic[];
  /** Nothing stops the ship; 'unsure' when a check that could stop it didn't run. */
  ready: 'yes' | 'no' | 'unsure';
  /** How many causes stop it. */
  stops: number;
  notChecked: { id: string; reason: string; blocksFinalize: boolean }[];
};

/** A cause's key: the finding it is named by, and whether it is among the details. No problem's key is like it (those are lists). */
export function causeKey(c: api.ProblemCause): string {
  return `cause ${c.id}${c.weight === 'detail' ? ' detail' : ''}`;
}

/** The mark that ignores place `at` alone, or the cause's only one; null while none is looked at, and for what stops the ship. */
export function placeMark(row: CauseRow, at: number | null): api.IgnoreMark | null {
  return row.cause.ignore.each[at ?? (row.problems.length === 1 ? 0 : -1)] ?? null;
}

export function causeRows(c: ChecksState, found: api.ProblemCauses | null): CauseView | null {
  const r = c.result;
  if (!r || !found) return null;
  const rows = found.causes.map((cause): CauseRow => {
    const problems = cause.problems.map((i): ProblemRow => {
      const key = api.problemKey(r.problems[i]!);
      return { key, problem: r.problems[i]!, isNew: c.newKeys.has(key) };
    });
    return { key: causeKey(cause), cause, problems, isNew: problems.some((p) => p.isNew) };
  });
  const of = (w: api.ProblemWeight): CauseRow[] => rows.filter((x) => x.cause.weight === w);
  const stops = of('stops').length;
  return {
    groups: (['stops', 'breaks', 'shows'] as const).map((weight) => ({ weight, rows: of(weight) })).filter((g) => g.rows.length > 0),
    details: of('detail'),
    ignored: found.ignored.map((x) => ({ key: `ignored ${JSON.stringify(x.marks.map((m) => [m.check, m.parts ?? null]))}`, ignored: x, problems: x.cause.problems.map((i) => r.problems[i]!) })),
    fine: found.fine,
    ready: stops > 0 ? 'no' : r.complete ? 'yes' : 'unsure',
    stops,
    notChecked: r.notCheckable.map((n) => ({ id: n.id, reason: n.reason, blocksFinalize: n.blocksFinalize })),
  };
}

/** Half the side of the box a jump frames about points with no part to frame: a 10 ft box. */
const POINT_BOX_HALF = 5;

/**
 * Where a row jumps to, against the design as it is now: the problem's parts still in the design and drawn are
 * selected; its points are marked; the view frames the parts' box grown to hold the points, or a 10 ft box about the
 * points alone, or nothing. `said` tells the user which parts were left out, and why. Parts `hidden` or `locked` (the
 * game's flags) are never selected but are framed all the same, and `said` names the key that shows hidden parts (in
 * `keymap`) when one of them is hidden. Parts `outside` local view are neither selected nor framed, and `said` names
 * local view's key, which shows them again.
 */
export function jumpTarget(
  p: Pick<api.Problem, 'parts' | 'points'>,
  has: (id: number) => boolean,
  drawn: (id: number) => boolean,
  boxOf: (ids: readonly number[]) => Box | null,
  o: { hidden?(id: number): boolean; locked?(id: number): boolean; outside?(id: number): boolean; keymap?: readonly Binding[] } = {},
): { select: number[]; points: api.Vec3[]; frame: Box | null; said: string | null } {
  const select: number[] = [];
  const flagged: number[] = [];
  let anyHidden = false;
  let outside = 0;
  let gone = 0;
  let hiddenParts = 0;
  for (const id of new Set(p.parts)) {
    if (!has(id)) gone++;
    else if (!drawn(id)) hiddenParts++;
    else if (o.outside?.(id)) outside++;
    else if (o.hidden?.(id) || o.locked?.(id)) {
      flagged.push(id);
      if (o.hidden?.(id)) anyHidden = true;
    }
    else select.push(id);
  }
  const points = (p.points ?? []).filter((q) => q.every((v) => Number.isFinite(v))).map((q) => [q[0], q[1], q[2]] as api.Vec3);
  const framed = [...select, ...flagged];
  let frame: Box | null = framed.length ? boxOf(framed) : null;
  if (frame) {
    frame = { min: [...frame.min] as unknown as api.Vec3, max: [...frame.max] as unknown as api.Vec3 };
    for (const q of points) grow(frame, q);
  } else if (points.length) {
    const h = POINT_BOX_HALF;
    frame = { min: [points[0]![0] - h, points[0]![1] - h, points[0]![2] - h], max: [points[0]![0] + h, points[0]![1] + h, points[0]![2] + h] };
    for (const q of points) {
      grow(frame, [q[0] - h, q[1] - h, q[2] - h]);
      grow(frame, [q[0] + h, q[1] + h, q[2] + h]);
    }
  }
  const said = [
    gone ? TEXT.checks.partsGone(gone) : null,
    hiddenParts ? TEXT.checks.notDrawn(hiddenParts) : null,
    flagged.length ? withKeys(TEXT.checks.hiddenOrLocked(flagged.length, anyHidden), o.keymap ?? KEYMAP) : null,
    outside ? withKeys(TEXT.checks.outsideLocal(outside), o.keymap ?? KEYMAP) : null,
  ].filter((s) => s !== null);
  return { select, points, frame, said: said.length ? said.join(' ') : null };
}

function grow(b: Box, q: api.Vec3): void {
  const min = b.min as unknown as number[];
  const max = b.max as unknown as number[];
  for (let i = 0; i < 3; i++) {
    min[i] = Math.min(min[i]!, q[i]!);
    max[i] = Math.max(max[i]!, q[i]!);
  }
}

/** The badges a row shows, in order: "new", then "Blocks finalize". A not-checked row passes isNew false. */
export function rowBadges(r: { isNew: boolean; blocksFinalize: boolean }): { cls: 'new' | 'blocks'; text: string }[] {
  const out: { cls: 'new' | 'blocks'; text: string }[] = [];
  if (r.isNew) out.push({ cls: 'new', text: TEXT.checks.isNew });
  if (r.blocksFinalize) out.push({ cls: 'blocks', text: TEXT.checks.blocksFinalize });
  return out;
}

/**
 * The row a click in the list is for: the row it was released on, else the row the press was on. The list is rebuilt
 * when a result comes, so a press and its release can land on two copies of the row; the click then goes to the list.
 */
export function clickedKey(releasedOn: string | null, pressedOn: string | null): string | null {
  return releasedOn ?? pressedOn;
}

/** The number of the place `was` in `problems` as they are now, or null when it is gone. Two of one key are told apart by their numbers. */
export function placeNow(problems: readonly ProblemRow[], was: { readonly key: string; readonly at: number }): number | null {
  if (problems[was.at]?.key === was.key) return was.at;
  const i = problems.findIndex((p) => p.key === was.key);
  return i < 0 ? null : i;
}

/**
 * The one of `n` to go to next, round and round: from `at`, or with none in use `resume` itself going on and the one before it going
 * back, so that after a place was mended the next step is what took its number.
 */
export function nextIn(n: number, at: number | null, resume: number, by: 1 | -1): number {
  if (at !== null) return (at + by + n) % n;
  const from = Math.min(resume, n);
  return by > 0 ? from % n : (from - 1 + n) % n;
}

/** The Launch tab's title, with the count of causes that stop the ship or go wrong in play in brackets when above 0. */
export function checksTabTitle(found: api.ProblemCauses | null): string {
  const n = found?.causes.filter((x) => x.weight === 'stops' || x.weight === 'breaks').length ?? 0;
  return n > 0 ? TEXT.frame.launchTabCount(n) : TEXT.frame.launchTab;
}

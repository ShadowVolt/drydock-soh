// SPDX-License-Identifier: MIT
// A problem's words as the Launch tab shows them. With the game's parts shown, core's, by part numbers; else the user's own
// (rooms by name, parts by what the user calls them). Where the app words a title itself (text.ts), that one.
import type * as api from '@drydock-soh/core/api';
import type { ChecksProblem } from '../../shared/interior-protocol';
import type { Units } from '../../shared/ipc';
import { TEXT } from '../../shared/text';
import { formatLength } from '../units';
import { partWords } from '../view/part-names';

/** The problems the app titles with its own words (text.ts), by id. */
const OWN_TITLES: Readonly<Record<string, () => string>> = {
  'compressed-size-near-limit': () => TEXT.checks.compressedNearLimit,
};

/** What to show of `p`; `numbers`: the game's parts show. */
export function problemText(p: ChecksProblem, numbers: boolean): { readonly title: string; readonly detail: string; readonly fix: string } {
  const said = numbers || !p.said ? p : p.said;
  return { title: OWN_TITLES[p.id]?.() ?? said.title, detail: said.detail, fix: said.fix };
}

/** What to say of a cause; core's own words of its first problem stand in for a check that has none here. */
export function causeWords(cause: api.ProblemCause, first: ChecksProblem): { readonly title: string; readonly play: string; readonly fix: string } {
  const said = first.said ?? first;
  return TEXT.causes.words[cause.id] ?? { title: said.title, play: said.detail, fix: said.fix };
}

/** Where a cause is: in which rooms, and how far. */
export function causeWhere(cause: api.ProblemCause, units: Units): string {
  const t = TEXT.causes;
  return [
    cause.rooms.length ? t.rooms(cause.rooms) : '',
    cause.far !== null && cause.far >= LEAST_FT ? t.upTo(formatLength(cause.far, units)) : '',
  ].filter(Boolean).join(' · ');
}

/** The parts of one place in words, the first few; '' for a place with none the design has. */
export function placeParts(d: api.Design, c: api.Companion, p: Pick<api.Problem, 'parts'>): string {
  const names = [...new Set(p.parts)].flatMap((id) => partWords(d, c, id) ?? []);
  const first = names.slice(0, MOST_NAMES);
  return names.length ? TEXT.launch.partList(first, names.length - first.length) : '';
}
const MOST_NAMES = 3;

/** A shorter distance than this says nothing. */
const LEAST_FT = 0.05;

/** The title to show for `p`. */
export function problemTitle(p: ChecksProblem, numbers = false): string {
  return problemText(p, numbers).title;
}

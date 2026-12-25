// SPDX-License-Identifier: MIT
// Problems as Finalize tells them: a line a cause in the groups of the list over it, whatever the pass or the page's check gives.
import * as api from '@drydock-soh/core/api';
import { causeKey } from '../checks/problem-list';
import { causeWords } from '../checks/problem-text';
import { TEXT } from '../../shared/text';
import { el } from '../systems/dom';

export interface CauseLine {
  /** The cause's key in the list of problems (problem-list.ts causeKey). */
  readonly key: string;
  readonly id: string;
  readonly weight: api.ProblemWeight;
  readonly words: { readonly title: string; readonly play: string; readonly fix: string };
  /** How many places it is at. */
  readonly places: number;
  readonly first: api.Problem;
}

/** The causes of `problems`, the worst first, and how many the user ignores, which aren't among them. `design` tells what the ship has; the copy a pass made has the same rooms and stations. */
export function causeLines(design: api.Design, companion: api.Companion, problems: readonly api.Problem[]): { readonly lines: readonly CauseLine[]; readonly ignored: number } {
  if (!problems.length) return { lines: [], ignored: 0 };
  let causes: readonly api.ProblemCause[];
  let ignored = 0;
  try {
    const found = api.problemCauses(design, companion, problems);
    causes = found.causes;
    ignored = found.ignored.length;
  } catch (e) {
    // Never fewer lines for want of their causes: each problem is then its own.
    console.warn(`the causes of the problems were refused: ${e instanceof Error ? e.message : String(e)}`);
    causes = problems.map((p, i) => ({
      id: p.id, weight: p.blocksFinalize ? 'stops' : p.severity === 'note' ? 'detail' : 'breaks', topic: 'hull', area: 'shape', problems: [i], rooms: [], parts: p.parts, points: p.points ?? [], far: null, mend: null,
      ignore: { all: [], each: [null] },
    }));
  }
  const lines = causes.map((c) => {
    const first = problems[c.problems[0]!]!;
    return { key: causeKey(c), id: c.id, weight: c.weight, words: causeWords(c, first), places: c.problems.length, first };
  });
  return { lines, ignored };
}

/** `title`, with the number of places when there are several. */
export const titleOf = (l: CauseLine): string => (l.places > 1 ? `${l.words.title} · ${TEXT.causes.places(l.places)}` : l.words.title);

function lineEl(l: CauseLine): HTMLElement {
  const box = el('details', `cause ${l.weight}`);
  box.dataset.cause = l.id;
  box.append(el('summary', '', titleOf(l)), el('p', 'play', l.words.play), el('p', 'fix', l.words.fix));
  return box;
}

/** The lines under their groups' headings, the details folded at the end. */
export function groupedLines(lines: readonly CauseLine[]): HTMLElement[] {
  const t = TEXT.causes;
  const out: HTMLElement[] = [];
  for (const weight of ['stops', 'breaks', 'shows'] as const) {
    const of = lines.filter((l) => l.weight === weight);
    if (!of.length) continue;
    const h = el('h3', `weight ${weight}`);
    h.append(el('span', 'sev'), t.groups[weight]);
    out.push(h, ...of.map(lineEl));
  }
  const rest = lines.filter((l) => l.weight === 'detail');
  if (rest.length) {
    const fold = el('details', 'fold');
    fold.append(el('summary', '', t.details(rest.length)), ...rest.map(lineEl));
    out.push(fold);
  }
  return out;
}

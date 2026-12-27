// SPDX-License-Identifier: MIT
// What an answer says of the joins: after an edit, beside "Check: 0 new problems", what the edit left wrong where its parts meet others; and in `check`, what is wrong on the whole ship.
// The core finds it (questions.joins, checks/joins.rs); here it is put in words. Nothing is said where nothing is wrong.
import type { JoinsTold } from '@drydock-soh/core-rs';
import { feetText, partText, placeText } from './part-words';
import { questions, type Pair } from './questions';

type Told = JoinsTold['added'][number];
type Names = Pair['companion']['names'];

/** How long the core is asked again while it has pairs left: the document waits meanwhile, in the app for the user's own edits too. A pair begun is finished. */
const EDIT_MS = 800, SHIP_MS = 3000;
const EDIT_FAULTS = 5, SHIP_FAULTS = 20;
/** Of one fault, the other places named; of the faults not listed, the pairs of parts; and of parts not looked at, their names. */
const PLACES = 3, SHIP_PAIRS = 40, SKIPPED = 8;

const count = (n: number, one: string, many = `${one}s`): string => `${n} ${n === 1 ? one : many}`;

/** The core looks at so much and no more in one question, and goes on from there in the next (joins_told). */
function look(now: Pair, before: Pair | null, ms: number): JoinsTold {
  const until = performance.now() + ms;
  let told = questions.joins(now, before);
  while (told.left > 0 && performance.now() < until) told = questions.joins(now, before);
  return told;
}


/** "tongue: part 12 (Nacelle) sticks out of part 4, 6.2 ft long, 0.4 ft wide and 0.3 ft high, at (40.0, 12.0, -6.0)", with where else it is. */
export function faultText(names: Names, { fault: f, also }: Told): string {
  const [part, of] = [partText(names, f.part), partText(names, f.of)];
  const [long, wide, high] = f.sizeFt.map(feetText) as [string, string, string];
  const what = {
    tongue: () => `tongue: ${part} sticks out of ${of}, ${long} long, ${wide} wide and ${high} high`,
    teeth: () => `teeth: ${part} comes through ${of} in ${count(f.count, 'small point')} along ${long}, up to ${high} high`,
    'same-plane': () => `same plane: faces of ${part} and ${of} lie over each other, ${long} by ${wide}, and flicker in the game`,
  }[f.kind]();
  const places = also.slice(0, PLACES).map((a) => {
    const others = [...(a.part === f.part ? [] : [partText(names, a.part)]), ...(a.of === f.of ? [] : [partText(names, a.of)])];
    const across = Math.abs(a.at[0] + f.at[0]) <= 0.5 && Math.abs(a.at[1] - f.at[1]) <= 0.5 && Math.abs(a.at[2] - f.at[2]) <= 0.5;
    return `the same ${across ? 'on the other side ' : ''}${others.length ? `with ${others.join(' and ')} ` : ''}at ${placeText(a.at)}`;
  });
  const more = also.length - places.length;
  return [`${what}, at ${placeText(f.at)}`, ...places, ...(more ? [`and at ${count(more, 'more place')}`] : [])].join('; ');
}

/** How to see the first one. */
function howToLook({ fault: f }: Told): string {
  return `Look at it: see_join { parts: [${f.part}, ${f.of}], at: [${f.at.map((x) => String(Math.round(x * 10) / 10 + 0)).join(', ')}] }.`;
}

export const notLooked = (n: number): string => `${count(n, 'pair')} of parts ${n === 1 ? "wasn't" : "weren't"} looked at, as it would take too long`;
/** "part 3 and part 9 (Fin) aren't closed, so ...", '' for none. */
const notClosed = (ids: readonly number[], names: Names): string => {
  if (!ids.length) return '';
  const said = ids.slice(0, SKIPPED).map((id) => partText(names, id)), more = ids.length - said.length;
  const list = more ? `${said.join(', ')} and ${more} more` : said.length > 1 ? `${said.slice(0, -1).join(', ')} and ${said.at(-1)!}` : said[0]!;
  return `Joins not looked at: ${list} ${ids.length === 1 ? "isn't" : "aren't"} closed.`;
};
const failed = (e: unknown): string => `Joins: not looked at (${e instanceof Error ? e.message : String(e)}).`;

/**
 * The lines for an edit, '' for none, each after a line break, as they follow the check's own:
 *   "\nJoins: 2 new faults."
 *   "\n+ tongue: part 12 (Nacelle) sticks out of part 4, 6.2 ft long, 0.4 ft wide and 0.3 ft high, at (40.0, 12.0, -6.0); the same on the other side at (-40.0, 12.0, -6.0)"
 * and last how to look: see_join. At most 5 faults, then how many more. An edit that touched a join with faults and made no new one has one line, "Joins: 1 resolved, 2 as before.",
 * so that a repair shows what it did. `back`: the change was an undo or a redo, so what it brings was there once and isn't called new. It never throws: an edit stands whatever this finds, so what goes wrong here is said in one line. Pairs of parts there was no time for are said too.
 */
export function joinLines(before: Pair, now: Pair, back = false): string {
  if (before.design === now.design) return '';
  try {
    const { added, resolved, known, left, skipped } = look(now, before, EDIT_MS);
    const counts = [
      ...(added.length ? [back ? `${count(added.length, 'fault')} back` : count(added.length, 'new fault')] : []),
      ...(resolved ? [`${resolved} resolved`] : []),
      ...(known ? [`${known} as before`] : []),
      ...(resolved && !known && !added.length && !left ? ['none left'] : []),
    ];
    const lines = counts.length ? [`Joins${left ? ' so far' : ''}: ${counts.join(', ')}.`] : [];
    if (added.length) {
      lines.push(
        ...added.slice(0, EDIT_FAULTS).map((t) => `+ ${faultText(now.companion.names, t)}`),
        ...(added.length > EDIT_FAULTS ? [`and ${added.length - EDIT_FAULTS} more; check lists them.`] : []),
        howToLook(added[0]!),
      );
    }
    if (skipped.length) lines.push(notClosed(skipped, now.companion.names));
    if (left) lines.push(`${counts.length ? '' : 'Joins: '}${notLooked(left)}; check goes on from there.`);
    return lines.map((l) => `\n${l}`).join('');
  } catch (e) {
    return `\n${failed(e)}`;
  }
}

/** The lines for the whole ship, for `check`; none when nothing is wrong. As joinLines', without the word new, at most 20 faults, then which parts the others are between; and the hulls it can't look at. */
export function shipJoinLines(on: Pair): string[] {
  try {
    const { added, left, skipped } = look(on, null, SHIP_MS);
    const rest = added.slice(SHIP_FAULTS), pairs = [...new Set(rest.map(({ fault: f }) => `${f.part} and ${f.of}`))];
    return [
      ...(added.length ? [`Joins${left ? ' so far' : ''}: ${count(added.length, 'fault')}.`, ...added.slice(0, SHIP_FAULTS).map((t) => `- ${faultText(on.companion.names, t)}`)] : []),
      ...(rest.length ? [`and ${rest.length} more, between parts ${pairs.slice(0, SHIP_PAIRS).join('; ')}${pairs.length > SHIP_PAIRS ? `; and ${pairs.length - SHIP_PAIRS} more pairs` : ''}. see_join { parts: [a, b] } lists those of two parts.`] : []),
      ...(added.length ? [howToLook(added[0]!)] : []),
      ...(skipped.length ? [notClosed(skipped, on.companion.names)] : []),
      ...(left ? [`${added.length ? '' : 'Joins: '}${notLooked(left)}; call check again to go on.`] : []),
    ];
  } catch (e) {
    return [failed(e)];
  }
}

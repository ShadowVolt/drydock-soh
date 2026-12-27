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
/** Of one fault, the other places named. */
const PLACES = 3;

const count = (n: number, one: string, many = `${one}s`): string => `${n} ${n === 1 ? one : many}`;

/** The core looks at so much and no more in one question, and goes on from there in the next (joins_told). */
function look(now: Pair, before: Pair | null, ms: number): JoinsTold {
  const until = performance.now() + ms;
  let told = questions.joins(now, before);
  while (told.left > 0 && performance.now() < until) told = questions.joins(now, before);
  return told;
}

/** The faults of the whole ship. With `left` above 0 there was no time for that many pairs of parts: nothing here speaks for them, and asking again goes on from there. */
export const shipJoins = (on: Pair): JoinsTold => look(on, null, SHIP_MS);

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
  return `Look at it: render_view with join { parts: [${f.part}, ${f.of}], at: [${f.at.map((x) => String(Math.round(x * 10) / 10 + 0)).join(', ')}] }.`;
}

export const notLooked = (n: number): string => `${count(n, 'pair')} of parts ${n === 1 ? "wasn't" : "weren't"} looked at, as it would take too long`;
const failed = (e: unknown): string => `Joins: not looked at (${e instanceof Error ? e.message : String(e)}).`;

/**
 * The lines for an edit, '' for none, each after a line break, as they follow the check's own:
 *   "\nJoins: 2 new faults."
 *   "\n+ tongue: part 12 (Nacelle) sticks out of part 4, 6.2 ft long, 0.4 ft wide and 0.3 ft high, at (40.0, 12.0, -6.0); the same on the other side at (-40.0, 12.0, -6.0)"
 * and last how to look: render_view with join. At most 5 faults, then how many more. An edit that touched a join with faults and made no new one has one line, "Joins: 1 resolved, 2 as before.",
 * so that a repair shows what it did. It never throws: an edit stands whatever this finds, so what goes wrong here is said in one line. Pairs of parts there was no time for are said too.
 */
export function joinLines(before: Pair, now: Pair): string {
  if (before.design === now.design) return '';
  try {
    const { added, resolved, known, left } = look(now, before, EDIT_MS);
    const counts = [
      ...(added.length ? [count(added.length, 'new fault')] : []),
      ...(resolved ? [`${resolved} resolved`] : []),
      ...(known ? [`${known} as before`] : []),
      ...(resolved && !known && !added.length && !left ? ['none left'] : []),
    ];
    const lines = counts.length ? [`Joins: ${counts.join(', ')}.`] : [];
    if (added.length) {
      lines.push(
        ...added.slice(0, EDIT_FAULTS).map((t) => `+ ${faultText(now.companion.names, t)}`),
        ...(added.length > EDIT_FAULTS ? [`and ${added.length - EDIT_FAULTS} more; check lists them.`] : []),
        howToLook(added[0]!),
      );
    }
    if (left) lines.push(`${lines.length ? '' : 'Joins: '}${notLooked(left)}; check goes on from there.`);
    return lines.map((l) => `\n${l}`).join('');
  } catch (e) {
    return `\n${failed(e)}`;
  }
}

/** The lines for the whole ship, for `check`; none when nothing is wrong. As joinLines', without the word new, at most 20 faults. */
export function shipJoinLines(on: Pair): string[] {
  try {
    const { added, left } = shipJoins(on);
    return [
      ...(added.length ? [`Joins: ${count(added.length, 'fault')}.`, ...added.slice(0, SHIP_FAULTS).map((t) => `- ${faultText(on.companion.names, t)}`)] : []),
      ...(added.length > SHIP_FAULTS ? [`and ${added.length - SHIP_FAULTS} more.`] : []),
      ...(added.length ? [howToLook(added[0]!)] : []),
      ...(left ? [`${added.length ? '' : 'Joins: '}${notLooked(left)}; call check again to go on.`] : []),
    ];
  } catch (e) {
    return [failed(e)];
  }
}

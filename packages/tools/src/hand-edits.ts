// SPDX-License-Identifier: MIT
// The hand edits the user made in the window since Claude's last call, and the note Claude reads about them at the start
// of its next one (1b design §5.1). What differs between two designs is the core's answer (questions.between).
import type { ChangeEvent, Design } from '@drydock-soh/core/api';
import { COMPANION_WORDS } from './companion-words';
import { questions, type Between } from './questions';

/** What happened to one part, as the note names it. */
type Kind = 'moved' | 'reshaped' | 'changed' | 'added' | 'deleted';

/** Who made a step on the history: Claude, the user, or not known (a host that doesn't say). */
export type StepOwner = 'claude' | 'user' | null;

/** An undo or redo by hand: which, the label of the step it took back or brought back, and whose step that was. */
interface HandStep {
  readonly kind: 'undo' | 'redo';
  readonly label: string;
  readonly by: StepOwner;
}

/**
 * One hand edit as recorded: its edits' op names, its change, and what differs between the design before and after it. An
 * undo or redo has no ops (its parts read by the diff rule) and says which step it was. It holds neither design: a drag
 * records an entry at each move, and nothing ends the list while Claude isn't called, so they would all stay in the core.
 */
interface Entry {
  readonly ops: readonly string[];
  readonly change: ChangeEvent;
  readonly made: Between;
  /** The fields of the design other than its parts that something else wrote between the entry before and this one. */
  readonly between: readonly string[];
  readonly step?: HandStep;
}

/** Hand edits in the order they were made, with the design before the first and the one after the last. */
interface Span {
  readonly entries: Entry[];
  ends: { readonly from: Design; readonly to: Design } | null;
}
const span = (): Span => ({ entries: [], ends: null });

/** At most this many ids of one kind are listed; the rest are counted. */
const MAX_IDS = 12;
const HEAD = 'Since your last call the user changed the design by hand: ';
const TAIL = "These are the user's own changes; build on them.";
const PROPS = "the design's properties changed";
const ORDER: readonly Kind[] = ['moved', 'reshaped', 'changed', 'added', 'deleted'];

/** What was found to differ, by the two designs: a note asks for the same pair several times. */
const found = new WeakMap<Design, WeakMap<Design, Between>>();
function between(a: Design, b: Design): Between {
  let of = found.get(a);
  if (!of) found.set(a, (of = new WeakMap()));
  let hit = of.get(b);
  if (!hit) of.set(b, (hit = questions.between(a, b)));
  return hit;
}

/**
 * True when the hand entries changed the design's properties for good, the one rule for the carried entries and the
 * recorded ones. A break between two entries (the second does not start from the first's design: a save's settle, or
 * one of Claude's steps) wrote the fields that differ across it, and that write is not the user's. So a field no break
 * wrote is judged over the whole span, first entry's start against last entry's end: a rename, a save and the rename's
 * undo are no change. A field a break did write (an undo may put it back as it was before the save) counts only when a
 * hand edit itself changed it; an undo or redo never does.
 */
function netHeadChange({ entries, ends }: Span): boolean {
  if (ends === null) return false;
  const written = new Set(entries.slice(1).flatMap((e) => e.between));
  for (const k of between(ends.from, ends.to).head) if (!written.has(k)) return true;
  return entries.some((e) => e.ops.length > 0 && e.made.head.some((k) => written.has(k)));
}

/** The part ids a change names: its own ids, or (a design change that doesn't give them) the parts that differ. */
function idsOf(e: Entry): { added: readonly number[]; removed: readonly number[]; changed: readonly number[] } {
  const c = e.change;
  if (c.kind === 'parts') return c;
  if (c.kind === 'design' && c.added && c.removed && c.changed) return { added: c.added, removed: c.removed, changed: c.changed };
  return e.made;
}

const names = (e: Entry, id: number): boolean => {
  const ids = idsOf(e);
  return ids.added.includes(id) || ids.removed.includes(id) || ids.changed.includes(id);
};
const onlyMoves = (e: Entry): boolean => e.ops.length > 0 && e.ops.every((op) => op === 'transformParts');

/** At most this many undos and redos are named; the rest are counted. */
const MAX_STEPS = 12;

/** "undid your step "Lift the fin"", "redid their own step "Move"". */
function stepWords(s: HandStep): string {
  const whose = s.by === 'claude' ? 'your step' : s.by === 'user' ? 'their own step' : 'the step';
  return `${s.kind === 'undo' ? 'undid' : 'redid'} ${whose} "${s.label}"`;
}

/** The undos and redos in the order they were made, joined with "then". */
function stepsWords(steps: readonly HandStep[]): string {
  const said = steps.slice(0, MAX_STEPS).map(stepWords).join(', then ');
  return steps.length > MAX_STEPS ? `${said}, and ${steps.length - MAX_STEPS} more undos and redos` : said;
}

/** "part 3", "parts 3, 7", "parts 1, 2, ..., 12 and 3 more". */
function listIds(ids: readonly number[]): string {
  const shown = ids.slice(0, MAX_IDS).join(', ');
  const more = ids.length > MAX_IDS ? ` and ${ids.length - MAX_IDS} more` : '';
  return `${ids.length === 1 ? 'part' : 'parts'} ${shown}${more}`;
}

export class HandEdits {
  /** The hand edits recorded since the last carry. */
  private now = span();
  /** The hand edits under one of Claude's steps, in the order they were made. */
  private under = span();

  private get entries(): readonly Entry[] {
    return this.now.entries;
  }
  private get carried(): readonly Entry[] {
    return this.under.entries;
  }

  private record(e: { ops: readonly string[]; change: ChangeEvent; step?: HandStep }, before: Design, after: Design): void {
    const { entries, ends } = this.now;
    entries.push({ ...e, made: between(before, after), between: ends && ends.to !== before ? between(ends.to, before).head : [] });
    this.now.ends = { from: ends?.from ?? before, to: after };
  }

  /** One hand edit: its edits' op names, its change, and the design before and after it (to tell a reshape by identity). */
  edit(ops: readonly string[], change: ChangeEvent, before: Design, after: Design): void {
    this.record({ ops: [...ops], change }, before, after);
  }

  /**
   * An undo by hand of the step named `label`, made by `by`: recorded as an edit with no ops (so the parts it changed
   * read by the diff rule) and carried like one, so it reaches the next note even when Claude's step lands after it.
   */
  undo(label: string, by: StepOwner, change: ChangeEvent, before: Design, after: Design): void {
    this.record({ ops: [], change, step: { kind: 'undo', label, by } }, before, after);
  }

  /** A redo by hand of the step named `label`, made by `by`, recorded as undo() is. */
  redo(label: string, by: StepOwner, change: ChangeEvent, before: Design, after: Design): void {
    this.record({ ops: [], change, step: { kind: 'redo', label, by } }, before, after);
  }

  /**
   * At one of Claude's steps: the entries recorded so far are under that step, so the seen → now diff will not show
   * them. They are kept as carried, never dropped, and the next note reports them from their own records.
   */
  carry(): void {
    const [was, now] = [this.under, this.now];
    if (now.ends === null) return;
    const [first, ...rest] = now.entries;
    // What was written between the last one carried and the first of these is known only here.
    was.entries.push({ ...first!, between: was.ends && was.ends.to !== now.ends.from ? between(was.ends.to, now.ends.from).head : [] });
    for (const e of rest) was.entries.push(e);
    was.ends = { from: was.ends?.from ?? now.ends.from, to: now.ends.to };
    this.now = span();
  }

  /**
   * The note: the parts that differ between `seen` and `now`, merged per part id with the carried entries' parts. Null
   * when nothing differs and nothing is carried. Does not clear. `headsFromEntries`: a save settled the design in place
   * since `seen` (the hull volume, paint), so the properties are said changed only when one of the hand entries changed
   * them, never from `seen` against `now`: the save's own change isn't the user's.
   */
  note(seen: Design, now: Design, o: { headsFromEntries?: boolean } = {}): string | null {
    // Each part's records, in the order they happened: the carried entries' first, then the diff's.
    const records = new Map<number, Kind[]>();
    // The parts the seen -> now diff names: Claude saw them, or sees them now.
    const diffed = new Set<number>();
    const add = (id: number, k: Kind): void => {
      const list = records.get(id);
      if (list) list.push(k);
      else records.set(id, [k]);
    };
    let props = false;
    for (const e of this.carried) {
      const ids = idsOf(e);
      for (const id of ids.added) add(id, 'added');
      for (const id of ids.removed) add(id, 'deleted');
      for (const id of ids.changed) add(id, onlyMoves(e) ? 'moved' : e.made.reshaped.includes(id) ? 'reshaped' : 'changed');
    }
    if (netHeadChange(this.under)) props = true;
    if (seen !== now) {
      const diff = between(seen, now);
      for (const id of diff.added) add(id, 'added');
      for (const id of diff.removed) add(id, 'deleted');
      for (const id of [...diff.added, ...diff.removed, ...diff.changed]) diffed.add(id);
      for (const id of diff.changed) {
        const naming = this.entries.filter((e) => names(e, id));
        add(id, naming.length > 0 && naming.every(onlyMoves) ? 'moved' : diff.reshaped.includes(id) ? 'reshaped' : 'changed');
      }
      if (o.headsFromEntries === true ? netHeadChange(this.now) : diff.head.length > 0) props = true;
    }
    const byKind = new Map<Kind, number[]>(ORDER.map((k) => [k, []]));
    for (const [id, list] of records) {
      // Added and then deleted by hand, all under Claude's steps: Claude never saw the part, so it isn't named.
      if (!diffed.has(id) && list[0] === 'added' && list[list.length - 1] === 'deleted') continue;
      byKind.get(kindOf(list))!.push(id);
    }
    const said = ORDER.filter((k) => byKind.get(k)!.length).map((k) => `${k} ${listIds(byKind.get(k)!.sort((a, b) => a - b))}`);
    if (props) said.push(PROPS);
    // The companion's parts every entry changed, carried or not, each once, in the companion's own order: a companion
    // change is said in its own words, never as a part change.
    const keys = new Set([...this.carried, ...this.entries].flatMap((e) => (e.change.kind === 'companion' ? e.change.keys : (e.change.companion ?? []))));
    const companion = (Object.keys(COMPANION_WORDS) as (keyof typeof COMPANION_WORDS)[]).filter((k) => keys.has(k)).map((k) => COMPANION_WORDS[k]);
    if (companion.length) said.push(companion.join(', '));
    // Every undo and redo by hand, carried or not, in the order they were made.
    const steps = [...this.carried, ...this.entries].flatMap((e) => (e.step ? [e.step] : []));
    if (!said.length) {
      // Undos and redos that left the parts and the companion as they were are still said; with none, there is nothing
      // to name (a part that came and went under Claude's steps): no note.
      return steps.length ? `Since your last call the user ${stepsWords(steps)}, which left the parts as they were. ${TAIL}` : null;
    }
    const stepsSaid = steps.length ? ` They ${stepsWords(steps)}.` : '';
    return `${HEAD}${said.join('; ')}.${stepsSaid} ${TAIL}`;
  }

  /** Whether the next note still reads design `d`. */
  holds(d: object): boolean {
    return [this.now, this.under].some(({ ends }) => ends !== null && (ends.from === d || ends.to === d));
  }

  /** Drops the entries and the carried ones (takeHandNote calls it). */
  clear(): void {
    this.now = span();
    this.under = span();
  }
}

/**
 * One part's kind from its records, earliest first: deleted when the latest says so, added when the earliest does;
 * otherwise moved only when every record says moved, reshaped when any does, else changed.
 */
function kindOf(list: readonly Kind[]): Kind {
  if (list[list.length - 1] === 'deleted') return 'deleted';
  if (list[0] === 'added') return 'added';
  if (list.every((k) => k === 'moved')) return 'moved';
  if (list.includes('reshaped')) return 'reshaped';
  return 'changed';
}

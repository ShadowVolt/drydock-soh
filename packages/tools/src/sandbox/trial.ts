// SPDX-License-Identifier: MIT
// A script's working state: the design and the companion as the one undo step of its edits so far would leave them.
//
// The edits made between two reads of the design are a group. A group becomes one step (step.ts: far elements mirrored,
// live symmetry and linked copies followed) and is built once, when the script next reads the design, and the undo step
// runs those same steps. So a face number names a face of the part the script last read, as core reads the numbers of a
// wrapped list on the part before its rebuild, and a part is rebuilt once for a read and not once for an edit.
//
// Each edit is also run by itself as it is made, on the group's design before the rebuild. That finds what the edit
// itself refuses while the script can still catch it at the edit. What the rebuild refuses (a sliver at the seam, a
// change only the far half has) is found when the group is built: the whole group is then dropped.
//
// How an edit runs on what the ones before it left is the core's own (questions.trialRuns).
import type { Design, Edit } from '@drydock-soh/core/api';
import { didOf, givenAgain, type Did } from '../ids-told';
import { scriptName } from '../names';
import { questions, type Pair, type Step, type TrialRuns } from '../questions';

export type { Pair };

/** What `edits` as given become before they run: the session's source pictures put in (surface-sources.ts). */
export type PrepareEdits = (edits: Edit[]) => Edit[];

/** Refuses a design an edit or a group's build would give, by throwing. */
export type CheckDesign = (d: Design) => void;

/** An edit of the group under way: its place among the script's edit calls (the first is 1). */
interface Pending {
  readonly n: number;
  readonly op: string;
  /** The parts it made and took away. */
  readonly did: Did;
}

/** The edits made since the last read. */
interface Group {
  readonly edits: readonly Pending[];
  readonly step: Step | null;
  /** The pair as the group's edits leave it before the rebuild: what the next edit is tried on. */
  readonly ahead: Pair;
}

export class Trial {
  /** The steps built so far, one for each group: what the undo step runs. */
  readonly steps: Step[] = [];
  /** What was said of each group that was refused and dropped, for the script's answer: a script may catch the refusal and say nothing. */
  readonly dropped: string[] = [];
  private readonly runs: TrialRuns;
  private readonly done: Did[] = [];
  private last: Pair;
  private group: Group;
  private calls = 0;

  constructor(
    start: Pair,
    private readonly prepare: PrepareEdits = (edits) => edits,
  ) {
    this.runs = questions.trialRuns(start);
    this.last = start;
    this.group = { edits: [], step: null, ahead: start };
  }

  /** The edits kept so far, in order, those of the group under way among them. */
  get edits(): readonly Edit[] {
    return [...this.steps.flatMap((s) => s.given), ...(this.group.step?.given ?? [])];
  }

  /** The numbers that were a part's when the script started and are a new part's as the edits so far leave the design. */
  get again(): number[] {
    return givenAgain([...this.done, ...this.group.edits.map((e) => e.did)]);
  }

  /** The design and companion the next edit will run on. */
  get ahead(): Pair {
    return this.group.ahead;
  }

  /** The design and companion as the script last read them: read() builds the edits since. */
  get lastRead(): Pair {
    return this.last;
  }

  /**
   * Adds `edit` to the group under way, throwing what it or `check` (given the design before the rebuild) refuses, with
   * the group as it was. Gives the parts it made and took away.
   */
  add(edit: Edit, check?: CheckDesign): Did {
    const n = ++this.calls;
    const { edits, step, ahead } = this.group;
    // Prepared by itself: an edit gets the pictures it would get in a call of its own, whatever comes after it.
    const [given] = this.prepare([edit]) as [Edit];
    const list = [...(step?.given ?? []), given];
    // A list with a withSymmetry of its own is not wrapped (core's liveSymmetryEdits), so the first one a group gets
    // changes how the edits before it run.
    const again = edits.length > 0 && given.op === 'withSymmetry' && !step!.given.some((e) => e.op === 'withSymmetry');
    const next = this.stepWith(list, again ? undefined : { step, ahead });
    const ran = again ? [] : [...edits];
    let pair = again ? this.last : ahead;
    for (let i = ran.length; i < list.length; i++) {
      const inner = next.inner[i]!;
      const { design, companion, change } = this.runs.one(pair, inner);
      pair = { design, companion };
      ran.push({ n: edits[i]?.n ?? n, op: inner.op, did: didOf(change) });
    }
    check?.(pair.design);
    this.group = { edits: ran, step: next, ahead: pair };
    return ran.at(-1)!.did;
  }

  /**
   * The design and companion as the edits kept so far leave them: builds the group under way, when there is one. When
   * it is refused, by core or by `check`, the group is dropped, the pair stays as last read, and the refusal is thrown.
   */
  read(check?: CheckDesign): Pair {
    const { edits, step } = this.group;
    if (!step) return this.last;
    try {
      const { pair, keep } = this.runs.build(step, this.last, this.group.ahead);
      check?.(pair.design);
      keep();
      this.last = pair;
      this.steps.push(step);
      this.done.push(...edits.map((e) => e.did));
    } catch (e) {
      const said = groupRefusal(e, edits, step);
      this.dropped.push(said.message);
      throw said;
    } finally {
      this.group = { edits: [], step: null, ahead: this.last };
    }
    return this.last;
  }

  private stepWith(list: readonly Edit[], earlier?: { step: Step | null; ahead: Pair }): Step {
    try {
      return questions.step(this.last, list, earlier);
    } catch (e) {
      // Core refuses a whole move beside another edit of a part whose plane or placement moves with it.
      if (e instanceof Error && e.message.endsWith(OWN_CALL)) throw reworded(e, `${e.message} In a script, reading the design between the move and the other edit is enough.`);
      throw e;
    }
  }
}

const OWN_CALL = 'Send the move in its own call.';

/** `e` with another message: its name and the value it suggests kept, as the script and the host read them. */
function reworded(e: unknown, message: string): Error {
  const out = new Error(message);
  if (e instanceof Error) {
    out.name = e.name;
    if ('suggest' in e && e.suggest !== undefined) Object.assign(out, { suggest: e.suggest });
  }
  return out;
}

/**
 * The refusal of a group when it was built. Core names an edit by its place in the list and by the wrappers around it;
 * the script knows its edits by the order it made them in.
 */
function groupRefusal(e: unknown, edits: readonly Pending[], step: Step): Error {
  const name = (p: Pending): string => `${p.n} (${scriptName(p.op)})`;
  let why = e instanceof Error ? e.message : String(e);
  if (step.inner !== step.picked) why = why.replace(/^edit 1 \(withSymmetry\): /, '');
  const at = step.wrapped === step.picked ? null : /^edit (\d+) \([^)]*\): /.exec(why);
  const one = at ? edits[Number(at[1]) - 1] : undefined;
  if (one) why = why.slice(at![0].length);
  if (edits.length === 1) return reworded(e, `Edit ${name(edits[0]!)} was refused when the design was read, so it wasn't made: ${why}`);
  const all = `edit ${name(edits[0]!)} to edit ${name(edits[edits.length - 1]!)}`;
  return reworded(e, one
    ? `Edit ${name(one)} was refused when the design was read, so none of the ${edits.length} edits made since the script last read it, ${all}, was made: ${why}`
    : `The ${edits.length} edits made since the script last read the design, ${all}, were refused together, so none of them was made: ${why}`);
}

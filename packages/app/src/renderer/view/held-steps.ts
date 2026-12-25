// SPDX-License-Identifier: MIT
// The design's steps that came while the view showed another moment of it (StepGate.hold, while Preview runs), as one
// step from the design drawn to the design as it is. They can't be drawn one by one afterwards: each says what differs from the
// design before it, and of those only the last is still there.
import type * as api from '@drydock-soh/core/api';
import type { ChangeRecord } from '@drydock-soh/core-rs';

/** A step as the host told it. */
export interface ToldStep {
  readonly e: api.ChangeEvent;
  readonly by: 'user' | 'claude';
  readonly said: string | undefined;
  /** What differs from the design before it; null: not known. */
  readonly record: ChangeRecord | null;
  /** A save's own change in place (DocumentHost.inPlace). */
  readonly inPlace: boolean;
}

/**
 * `steps`, one or more in their order, as one. `record`: null when any of theirs is, so all of it is drawn afresh. `e` and `said` are for Claude's marks
 * and the parts new to local view: the parts Claude touched since the user's last step, or the last step's own where that is the user's.
 * `users`: whether any is the user's.
 */
export function asOneStep(steps: readonly ToldStep[]): ToldStep & { readonly users: boolean } {
  const last = steps.at(-1)!;
  const users = steps.some((s) => s.by === 'user');
  if (steps.length === 1) return { ...last, users };
  let from = steps.length - 1;
  while (from > 0 && steps[from - 1]!.by === last.by) from--;
  const tail = steps.slice(from);
  const ids = (from: readonly ToldStep[], what: 'added' | 'removed' | 'changed'): Set<number> => new Set(from.flatMap((s) => [...(s.e[what] ?? [])]));
  // What came at any time and is still there is new to the view, whoever brought it; the view looks each up in the design as it is.
  const added = ids(steps.filter((s) => s.e.kind === 'parts'), 'added');
  const touched = [...ids(tail, 'added'), ...ids(tail, 'changed')].filter((id) => !added.has(id));
  const e: api.ChangeEvent = { kind: 'parts', added: [...added], removed: [...ids(steps, 'removed')], changed: touched };
  return {
    e,
    by: last.by,
    said: tail.map((s) => s.said).filter(Boolean).at(-1),
    record: steps.every((s) => s.record !== null) ? recordOf(steps.map((s) => s.record!)) : null,
    inPlace: steps.every((s) => s.inPlace),
    users,
  };
}

/** The way of the design's steps to the view: each as it is made, or held back and let through as one. */
export class StepGate {
  private draw: (s: ReturnType<typeof asOneStep>) => void = () => undefined;
  /** The steps not drawn yet, while they are held back; null while they aren't. */
  private held: ToldStep[] | null = null;
  private readonly caughtUp = new Set<() => void>();
  constructor(private readonly dropPress: () => void) {}

  /** `draw` brings the view up to the design as it is now. Another design is drawn whole, whatever was held of the last. */
  bind(draw: (s: ReturnType<typeof asOneStep>) => void): void {
    if (this.held) this.held.length = 0;
    this.draw = draw;
  }
  take(told: ToldStep): void {
    if (this.held) this.held.push(told);
    else this.draw(asOneStep([told]));
  }

  /**
   * Holds the design's steps back from the view, whoever makes them: it goes on showing the design it shows now, while Preview
   * runs that one. A press still held on the view is dropped, as its release won't be heard. Let through again, the view is brought up
   * to the design as it is by then, in one go, and those who read the drawing are told (onCaughtUp).
   */
  hold(on: boolean): void {
    if (on) {
      if (this.held) return;
      this.dropPress();
      this.held = [];
      return;
    }
    const held = this.held;
    this.held = null;
    if (!held?.length) return;
    this.draw(asOneStep(held));
    for (const fn of [...this.caughtUp]) fn();
  }

  /**
   * Calls `fn` when steps held back are drawn: what goes by the design hears each step as it is made (DocumentHost.onChange), and what
   * reads the drawing too must look again here. The returned function stops it.
   */
  onCaughtUp(fn: () => void): () => void {
    this.caughtUp.add(fn);
    return () => void this.caughtUp.delete(fn);
  }
}

/** Every bit of PART_CHANGED: a part that went and came again under its number may be any other. */
const ALL = 0xff;

function recordOf(records: readonly ChangeRecord[]): ChangeRecord {
  /** What is so of a part against the first design: new, gone, or another in these bits. */
  const parts = new Map<number, 'new' | 'gone' | number>();
  for (const r of records) {
    for (const id of r.removed) {
      if (parts.get(id) === 'new') parts.delete(id);
      else parts.set(id, 'gone');
    }
    for (const id of r.added) parts.set(id, parts.get(id) === 'gone' ? ALL : 'new');
    r.changed.forEach((id, i) => {
      const was = parts.get(id);
      if (was !== 'new') parts.set(id, (typeof was === 'number' ? was : 0) | r.what[i]!);
    });
  }
  const those = (is: 'new' | 'gone'): Uint32Array => Uint32Array.from([...parts].flatMap(([id, x]) => (x === is ? [id] : [])));
  const changed = [...parts].filter((x): x is [number, number] => typeof x[1] === 'number');
  const last = records.at(-1)!;
  return {
    ...last,
    added: those('new'),
    removed: those('gone'),
    changed: Uint32Array.from(changed.map(([id]) => id)),
    what: Uint8Array.from(changed.map(([, what]) => what)),
    head: { name: records.some((r) => r.head.name), images: records.some((r) => r.head.images), properties: records.some((r) => r.head.properties) },
    companion: [...new Set(records.flatMap((r) => r.companion))],
    notes: records.flatMap((r) => r.notes),
    warnings: records.flatMap((r) => r.warnings),
    overlays: null,
  };
}

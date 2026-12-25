// SPDX-License-Identifier: MIT
// What the finish panel remembers of the fades it sent. Once a fade is on the faces their corners differ (or, on a
// radial fade over one face, all hold its end), so the value it started from can't be read off them; Fade to, the other
// kind of fade and None all need it. A fade is remembered with the faces and corners it went on, the values it left
// there, and the states of the design (marks) known to hold it, and it answers only while the faces still hold exactly
// those values: undo, redo or another edit that changes them makes it silent, and going back to its state finds it
// again. Values that are all alike prove nothing (someone may have set that one value since), so there only the mark counts.
import type { DocumentHost } from '../document';

/** Glow (a color, each channel 0 to 255) or effect intensity (a number). */
export type FadeWhat = 'glow' | 'intensity';
export type FadeValue = number | [number, number, number];
export type FadeKind = 'linear' | 'radial';

/** A fade as it was sent: its kind and its two values. */
export interface SentFade {
  readonly kind: FadeKind;
  readonly start: FadeValue;
  readonly end: FadeValue;
}

/** Where a fade is: the design, glow or intensity, and the faces and corners (a key naming them). */
export interface FadePlace {
  readonly host: DocumentHost;
  readonly what: FadeWhat;
  readonly key: string;
}

interface Kept extends SentFade, FadePlace {
  /** The values it left at its corners, in their order. */
  readonly left: Float32Array;
  readonly marks: Set<string>;
  /** Until its step is answered: the mark before it, so the state the step makes is taken as its own. */
  before: string | null;
}

/** How many fades are kept: enough for the undos of one sitting. */
const MOST = 20;

const same = (a: Float32Array, b: Float32Array): boolean => a.length === b.length && a.every((x, i) => x === b[i]);
const alike = (xs: Float32Array, per: number): boolean => xs.every((x, i) => x === xs[i % per]);

export class FadeMemory {
  private kept: Kept[] = [];

  /**
   * Keeps fade `f` at `at`, which leaves `left` at its corners, as its step is sent. Call the answer once the step is
   * answered, with whether it was made.
   */
  sending(at: FadePlace, f: SentFade, left: Float32Array): (made: boolean) => void {
    const k: Kept = { ...at, ...f, left, marks: new Set(), before: at.host.mark };
    this.kept = [k, ...this.kept].slice(0, MOST);
    return (made) => {
      k.before = null;
      if (!made) this.kept = this.kept.filter((x) => x !== k);
    };
  }

  /** Keeps fade `f` at `at` for the design as it is: the faces hold `left`, its values, already. */
  holding(at: FadePlace, f: SentFade, left: Float32Array): void {
    this.kept = [{ ...at, ...f, left, marks: new Set([at.host.mark]), before: null }, ...this.kept].slice(0, MOST);
  }

  /** The fade on the corners at `at`, which hold `now`; null when none sent from here left those values. */
  on(at: FadePlace, now: Float32Array): SentFade | null {
    const mark = at.host.mark;
    const fits = this.kept.filter((k) => k.host === at.host && k.what === at.what && k.key === at.key && same(k.left, now));
    for (const k of fits) if (k.before !== null && k.before !== mark) k.marks.add(mark);
    return fits.find((k) => k.marks.has(mark)) ?? (alike(now, at.what === 'glow' ? 3 : 1) ? null : (fits[0] ?? null));
  }

  /**
   * The state of `host`'s design marked `from` took the mark `to` with its faces as they were (a save's own settling:
   * its stored hull volume, its committed paint): every fade known to hold at `from` holds at `to`.
   */
  followed(host: DocumentHost, from: string, to: string): void {
    for (const k of this.kept) if (k.host === host && k.marks.has(from)) k.marks.add(to);
  }

  /** Forgets every fade (another design opened). */
  clear(): void {
    this.kept = [];
  }
}

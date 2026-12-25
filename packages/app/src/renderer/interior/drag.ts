// SPDX-License-Identifier: MIT
// What a drag is in the Interior tab, for rooms, sides, corners, corridor legs, lift stops and drawn outlines alike.
//
// - A press takes a grip (GripSource), and from there the drag gets the pointer (ActiveDrag). It keeps what it held at the
//   press, and works each place out from that start, never from the place before.
// - The preview runs the very edits a release would send, on a trial in the document worker. One is asked at a time: its
//   answer is drawn, though the pointer has moved on, and then the newest place is asked for. After the end nothing is drawn.
// - The worker makes the trial, works the figures out on it and lets it go in the same turn (worker/trial-edits.ts). The
//   page never holds one: it gets triangles and numbers.
// - Release sends that list once, as one undo step. Dragged back to where it began, it sends nothing.
// - Esc, Ctrl+Z, a lost pointer, another design or a step by anyone else end it: the ship is drawn as it is, no step.
// - From the press to the end the worker is told that the user is busy, so Claude's calls wait.
//
// The ghost ship is the one drag with no edit: it asks for figures instead (Newest), and its release keeps the place.
import * as api from '@drydock-soh/core/api';
import type { PreviewAnswer } from '../../shared/doc-protocol';
import type { PreviewWant, RoomId } from '../../shared/interior-protocol';
import { typedOf } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import { parseLength } from '../units';
import { reportRefusal } from '../workspaces';
import type { InteriorDeps, Mods, Px } from './deps';
import { settingsSoFar } from './app-settings';
import { adoptions, asSet, commitRooms } from './room-edits';

/** A drag under way, as the view's pointer and keys drive it (pointer.ts). */
export interface ActiveDrag {
  /** The pointer is at `px`. Called again in place when Ctrl or Shift goes down or up. */
  move(px: Px, mods: Mods): void;
  /** A key while it runs: true when taken. Esc and Ctrl+Z never come here. */
  key?(e: KeyboardEvent): boolean;
  release(): void;
  /** Ends it with nothing changed. Called more than once, it does nothing more. */
  cancel(): void;
}

/** What asks whether a grip is there: the pointer at `rest`, which only lights handles up, or a press with Shift or Ctrl, which draws a `box` from what isn't picked. */
export interface Press {
  readonly rest?: boolean;
  readonly box?: boolean;
}

/** Something in the view a press can take hold of. */
export interface GripSource {
  /** Whether a press at `px` takes a grip of this kind. */
  takes(px: Px, how?: Press): boolean;
  /** It takes presses before the picked parts' own Move, Rotate and Scale handles, and a click on it picks nothing else. */
  readonly first?: boolean;
  /** Whether a mark of its own lies at `px`, which a press takes before those handles too; a click on it goes on to whoever picks. */
  over?(px: Px): boolean;
  /** The pointer rests at `px`: the grip under it lights up. Null: it left. */
  hover?(px: Px | null): void;
  /** A press at `from`, which `takes` said yes to, has moved past a click. */
  start(from: Px): ActiveDrag | null;
}

export type PreviewShown = Extract<PreviewAnswer, { ok: true }>;

/** The preview drawn now, for whoever marks or counts something beside it: fit marks, links that follow, the cost line. */
export class PreviewBoard {
  private readonly listeners = new Set<(a: PreviewShown | null) => void>();
  now: PreviewShown | null = null;

  /** Draws `a` in the view in place of the parts it changes, or the ship as it is with null, and tells the listeners. */
  show(d: Pick<InteriorDeps, 'ctx'>, a: PreviewShown | null): void {
    if (a === null && this.now === null) return;
    this.now = a;
    d.ctx.view.toolPreview.show(a);
    d.ctx.view.viewport.invalidate();
    for (const fn of [...this.listeners]) fn(a);
  }
  onShown(fn: (a: PreviewShown | null) => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }
}

/** Asks `ask` one at a time, always with the newest question: what a preview and the ghost ship both need. */
export class Newest<Q, A> {
  private running = false;
  private next: { q: Q } | null = null;
  private over = false;

  constructor(private readonly ask: (q: Q) => Promise<A>, private readonly got: (a: A, q: Q) => void, private readonly failed: (e: unknown) => void) {}

  want(q: Q): void {
    if (this.over) return;
    this.next = { q };
    if (!this.running) void this.run();
  }
  /** Drops the question that waits; one in flight is still answered. */
  forget(): void {
    this.next = null;
  }
  /** Asks no more, and drops the answer on its way. */
  stop(): void {
    this.over = true;
    this.next = null;
  }
  private async run(): Promise<void> {
    this.running = true;
    try {
      while (this.next) {
        const { q } = this.next;
        this.next = null;
        try {
          const a = await this.ask(q);
          if (!this.over) this.got(a, q);
        } catch (e) {
          if (!this.over) this.failed(e);
        }
      }
    } finally {
      this.running = false;
    }
  }
}

export interface EditDragOptions<To> {
  /** The rooms the edits change: a found one is asked about at release, and its preview has it taken over already. */
  readonly rooms: readonly RoomId[];
  /** The undo step's name. */
  label(to: To): string;
  /** The edits for `to`, from what the drag held at its start; `typed`: the amount typed in place of the pointer's, in feet or degrees. Null: back where it began. */
  edits(to: To, typed: number | null): readonly api.Edit[] | null;
  /** The figures to bring beside the preview. */
  want?: PreviewWant;
  /** What a typed number is; left out, a length in the window's unit. */
  typedAs?: 'length' | 'degrees';
  /** The status bar's words while it runs. */
  says?(to: To, typed: number | null): string;
  /** Picks a line out of core's notes to show once the step is made (commitRooms); left out, only its warnings show. */
  said?(notes: readonly string[]): string | null;
  /** It ended; `made`: with a step. Handles go back to where the design has them. */
  ended?(made: boolean): void;
}

/** A drag that ends in an edit. Its owner turns the pointer into a `To` (a matrix, a length) and calls `to`. */
export class EditDrag<To> {
  private readonly host: DocumentHost;
  private at: { readonly to: To } | null = null;
  private typedText = '';
  private phase: 'live' | 'sending' | 'over' = 'live';
  private readonly previews: Newest<readonly api.Edit[], PreviewAnswer>;
  private readonly off: () => void;

  constructor(private readonly d: InteriorDeps, private readonly o: EditDragOptions<To>) {
    const host = (this.host = d.host());
    this.previews = new Newest(
      (edits) => host.preview(api.handEdits(edits, host.companion), o.want),
      (a) => this.answered(a),
      (e) => reportRefusal(e, d.ctx.status),
    );
    const offStep = host.onChange(() => this.interrupted());
    const offOpen = d.ctx.session.onState(() => {
      if (d.host() !== host) this.interrupted();
    });
    this.off = () => (offStep(), offOpen());
    host.tell({ type: 'busy', on: true });
  }

  get live(): boolean {
    return this.phase === 'live';
  }
  /** The amount typed, null for none: in feet, or degrees. */
  get typed(): number | null {
    if (!/\d/.test(this.typedText)) return null;
    return this.o.typedAs === 'degrees' ? Number(this.typedText) : parseLength(this.typedText, this.d.ctx.units());
  }

  /** The drag is at `to`. */
  to(to: To): void {
    if (this.phase !== 'live') return;
    this.at = { to };
    this.ask();
  }

  /** A typed digit, minus, point or Backspace, and Enter, which releases. True when taken. */
  key(e: KeyboardEvent): boolean {
    if (this.phase !== 'live' || e.ctrlKey || e.altKey || e.metaKey) return false;
    if (e.code === 'Enter' || e.code === 'NumpadEnter') {
      void this.release();
      return true;
    }
    const c = typedOf(e.code);
    if (c === null) return false;
    if (c === 'Backspace') this.typedText = this.typedText.slice(0, -1);
    else if (c === '-') this.typedText = this.typedText.startsWith('-') ? this.typedText.slice(1) : `-${this.typedText}`;
    else this.typedText += c;
    if (this.at) this.ask();
    return true;
  }

  /** Sends the edits of the newest place as one step. True when it was made. */
  async release(): Promise<boolean> {
    if (this.phase !== 'live') return false;
    const edits = this.now();
    if (!edits || !this.at) {
      this.end(false);
      return false;
    }
    this.phase = 'sending';
    this.previews.stop();
    let made = false;
    try {
      // The preview stays drawn until the step is here: the view clears it as it draws the step.
      made = await commitRooms(this.d, this.o.label(this.at.to), this.o.rooms, edits, this.o.said && ((notes) => this.o.said!(notes)));
    } finally {
      this.end(made);
    }
    return made;
  }

  /** Ends it with nothing changed. */
  cancel(): void {
    if (this.phase === 'live') this.end(false);
  }

  private now(): readonly api.Edit[] | null {
    return this.at ? this.o.edits(this.at.to, this.typed) : null;
  }

  private ask(): void {
    let edits: readonly api.Edit[] | null;
    try {
      edits = this.now();
    } catch (e) {
      return reportRefusal(e, this.d.ctx.status);
    }
    if (this.at && this.o.says) this.d.ctx.status(this.o.says(this.at.to, this.typed));
    if (edits) return this.previews.want([...adoptions(this.d, this.o.rooms), ...asSet(edits, settingsSoFar())]);
    this.previews.forget();
    this.d.previews.show(this.d, null);
  }

  private answered(a: PreviewAnswer): void {
    if (this.phase !== 'live') return;
    // Back where it began since it was asked.
    if (this.now() === null) return this.d.previews.show(this.d, null);
    if (a.ok) this.d.previews.show(this.d, a);
    // Refused here: the last picture stays, the bar says why, and a release here is refused the same way.
    else if ('refused' in a) reportRefusal(Object.assign(new Error(a.refused), { name: 'SohError' }), this.d.ctx.status);
  }

  /** A step by Claude or an undo, or another design: what the drag held at its start is no longer so. */
  private interrupted(): void {
    if (this.phase !== 'live') return;
    this.end(false);
    this.d.ctx.status(TEXT.interior.dragEnded, 'warning');
  }

  private end(made: boolean): void {
    if (this.phase === 'over') return;
    const sent = this.phase === 'sending';
    this.phase = 'over';
    this.previews.stop();
    this.off();
    this.d.previews.show(this.d, null);
    this.host.tell({ type: 'busy', on: false });
    // What the bar said was how to go on with the drag. A refusal stays to be read.
    if (this.o.says && (made || !sent)) this.d.ctx.status('');
    this.o.ended?.(made);
  }
}

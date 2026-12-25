// SPDX-License-Identifier: MIT
// Stairs, Ladder or Ramp: a floor clicked, then another at another height. The same room at both ends joins two of its pieces.
import * as api from '@drydock-soh/core/api';
import { FittedSizes } from './players';
import { roomRefOf, type FloorAt, type InteriorAnswer } from '../../shared/interior-protocol';
import { dot, sub, toward, unit } from '../../shared/joint-math';
import { TEXT } from '../../shared/text';
import { FEET_PER_METER } from '../core-root';
import { formatLength } from '../units';
import type { InteriorDeps, Mods, Px } from './deps';
import { Newest } from './drag';
import { Choice, form, lengthField, Lines, shown, type Tone } from './joint-form';
import { JOINT_COLOURS, JointMarks, pxOff, type JointMark } from './joint-marks';
import { StepPreview } from './joint-preview';
import { LineEnd } from './line-end';
import { commitJoint, Joints } from './joint-record';
import type { InteriorChange } from './state';
import type { InteriorTool } from './tools';
import { metAt } from './wall-aim';
import { Snapper } from './snaps';

type Kind = api.StepsSpec['kind'];
const T = TEXT.interior.steps;

/** What the next steps start with: core's own sizes, then the last ones used. */
const size = { width: FEET_PER_METER, riser: 0.6 };
const fitted = new FittedSizes(size, ['width', 'riser'], []);
let kind: Kind = 'stairs';

export class StepsTool implements InteriorTool {
  /** Stairs, Ladder or Ramp (at first what InteriorState.toolWith says), the width and the highest riser. */
  readonly panel: HTMLElement;
  private readonly marks: JointMarks;
  private readonly preview: StepPreview;
  private readonly snapper: Snapper;
  private readonly asks: Newest<Px, InteriorAnswer<'floorAt'> | null>;
  private readonly held: ReturnType<typeof Joints.hold>;
  private readonly lines = new Lines();
  private readonly kinds = new Choice<Kind>(T.kind, [['stairs', T.stairs], ['ladder', T.ladder], ['slope', T.slope]], (k) => {
    kind = k;
    this.changed();
  });
  private readonly width = lengthField(() => this.d.ctx.units(), T.width, (v) => {
    size.width = v;
    this.changed();
  }, { least: 0.5 });
  private readonly riser = lengthField(() => this.d.ctx.units(), T.riser, (v) => {
    size.riser = v;
    this.changed();
  }, { least: 0.1, tip: T.riserTip });
  private first: FloorAt | null = null;
  private second: FloorAt | null = null;
  private px: Px | null = null;
  private readonly line = new LineEnd();
  private said: readonly string[] = [];
  private busy = false;
  private over = false;

  constructor(private readonly d: InteriorDeps) {
    fitted.fit(d);
    kind = d.state.toolWith.steps ?? kind;
    this.marks = new JointMarks(d);
    this.preview = new StepPreview(d, () => this.show());
    this.snapper = new Snapper(d, () => this.px && this.hover(this.px));
    this.held = Joints.hold(d, () => undefined);
    this.asks = new Newest(
      (px) => this.ask(px),
      (a) => this.took(a),
      (e) => console.warn('the floor under the pointer did not come', e),
    );
    this.panel = form(this.kinds, this.width, this.riser, this.lines);
    this.show();
  }

  prompt(): string {
    if (!this.first) return T.prompt;
    return this.line.stopped ? TEXT.interior.line.stoppedFloor : `${T.second(this.first.name)} ${TEXT.interior.line.right}`;
  }
  hover(px: Px): void {
    if (this.first && this.line.stopped) return;
    this.px = px;
    this.asks.want(px);
  }
  left(): void {
    this.px = null;
    this.asks.forget();
    this.second = null;
    this.changed();
  }
  follows(): boolean {
    return !this.line.stopped;
  }
  letGo(): boolean {
    if (this.busy || !this.first || !this.line.stop()) return false;
    this.left();
    this.d.ctx.status(this.prompt());
    return true;
  }
  drop(): boolean {
    return this.first !== null && this.line.stopped && !this.busy && this.back();
  }
  click(px: Px, _mods: Mods): boolean {
    // Two floors, so the second click of a double one on the first is no floor of its own.
    if (this.line.twice(px)) return true;
    if (this.first && this.line.stopped) {
      if (pxOff(this.d, this.first.at, px, 24) !== null) {
        this.line.go();
        this.hover(px);
      }
      this.d.ctx.status(this.prompt());
      return true;
    }
    if (!this.first) this.line.put(px);
    if (!this.busy) void this.clicked(px);
    return true;
  }
  key(e: KeyboardEvent): boolean {
    return e.code === 'Backspace' && this.back();
  }
  undo(): (() => void) | null {
    return this.first ? () => void this.back() : null;
  }
  back(): boolean {
    if (!this.first) return false;
    this.first = null;
    this.line.go();
    this.changed();
    this.d.ctx.status(this.prompt());
    return true;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (!what.has('design') && !what.has('floor')) return;
    // A room that moved, or went, has its floor elsewhere: the first foot is asked for again by hand.
    if (what.has('design') && !this.busy) {
      this.first = null;
      this.line.go();
    }
    this.second = null;
    this.changed();
  }
  dispose(): void {
    this.over = true;
    this.asks.stop();
    this.snapper.dispose();
    this.preview.dispose();
    this.held.drop();
    this.marks.dispose();
  }

  private async ask(px: Px): Promise<InteriorAnswer<'floorAt'> | null> {
    const met = metAt(this.d, px);
    if (!met) return null;
    const p = this.snapper.at(met.at)?.at ?? met.at;
    return this.d.host().interior<'floorAt'>({ kind: 'floorAt', at: p, up: met.normal });
  }
  private took(a: InteriorAnswer<'floorAt'> | null): void {
    // An answer for a pointer that left, or was let go of, is late.
    if (this.over || (a && !a.ok && 'stale' in a) || (!this.busy && this.px === null)) return;
    this.second = a?.ok ? a.found : null;
    this.changed();
  }

  private edit(): api.Edit | null {
    const [a, b] = [this.first, this.second];
    if (!a || !b || a === b) return null;
    const foot = (f: FloorAt): api.StepsSpec['from'] => ({ room: roomRefOf(f.room), at: f.at });
    return api.addSteps({ kind, from: foot(a), to: foot(b), width: size.width, ...(kind === 'stairs' ? { riser: size.riser } : {}) });
  }
  /** The gap the tool was opened for goes with the steps that close it. */
  private gapGone(a: FloorAt, b: FloorAt): api.Edit[] {
    const gap = this.held.joints.one(this.d.state.toolWith.gap ?? null);
    return gap?.gap && [a.room, b.room].every((r) => gap.rooms.includes(r)) ? [api.removeRoomLink(gap.key)] : [];
  }

  private changed(): void {
    const e = this.edit();
    const marks: JointMark[] = [this.first, this.second].flatMap((f) => (f ? [{ dot: toward(f.at, f.up, 0.1), colour: JOINT_COLOURS.new }] : []));
    if (this.first && this.second) marks.push({ line: [toward(this.first.at, this.first.up, 0.1), toward(this.second.at, this.second.up, 0.1)], colour: JOINT_COLOURS.new, dashed: true });
    if (this.second) marks.push({ words: this.second.name, at: toward(this.second.at, unit(this.second.up) ?? [0, 0, 1], 1) });
    this.marks.set(marks);
    this.preview.want(e ? [this.first!.room, this.second!.room] : [], e && [e]);
    this.show();
  }
  private show(): void {
    this.kinds.show(kind);
    this.width.show(size.width);
    this.riser.show(size.riser);
    shown(this.riser, kind === 'stairs');
    const lines: [string, Tone][] = this.said.map((s) => [s, 'plain']);
    if (this.first) {
      const climb = this.second ? Math.abs(dot(sub(this.second.at, this.first.at), this.first.up)) : null;
      lines.push([climb === null ? T.second(this.first.name) : T.from(this.first.name, formatLength(climb, this.d.ctx.units())), 'plain']);
    }
    const p = this.preview.said;
    if (p?.refused) lines.push([p.refused, 'problem']);
    else if (p) lines.push(...p.notes.map((n): [string, Tone] => [n, 'plain']));
    this.lines.show(lines);
  }

  private async clicked(px: Px): Promise<void> {
    this.busy = true;
    this.asks.forget();
    try {
      const a = await this.ask(px);
      if (this.over) return;
      this.took(a);
      const at = a?.ok ? a.found : null;
      if (!at) return this.d.ctx.status(T.noFloor, 'problem');
      this.said = [];
      if (!this.first) {
        this.first = at;
        this.second = null;
        this.changed();
        return this.d.ctx.status(this.prompt());
      }
      const first = this.first;
      this.second = at;
      const e = this.edit();
      if (!e) return;
      const made = await commitJoint(this.d, T.label.add[kind], [first.room, at.room], [e, ...this.gapGone(first, at)]);
      if (!made || this.over) return;
      this.said = made.notes;
      this.first = this.second = null;
      this.px = null;
      this.changed();
      this.d.ctx.status(this.prompt());
    } finally {
      this.busy = false;
    }
  }
}

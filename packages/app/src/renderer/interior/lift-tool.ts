// SPDX-License-Identifier: MIT
// Lift: a click on the floor of a room for each stop, the car drawn at each, then Enter. It is for players unless Crew ride
// this lift is turned on. LiftGrips drags the stops of the lift picked in its panel.
//
// A stop's car stands behind a wall with its door in it, as core builds it, so a click goes to the wall nearest it.
import * as api from '@drydock-soh/core/api';
import { largestSize, playerSize } from './players';
import { roomRefOf, type Doorway, type LinkView, type RoomId } from '../../shared/interior-protocol';
import { col, long, outlineOf, sub, toward } from '../../shared/joint-math';
import { TEXT } from '../../shared/text';
import { FEET_PER_METER } from '../core-root';
import { el, syncChildren } from '../systems/dom';
import { formatLength } from '../units';
import type { InteriorDeps, InteriorDrawing, Mods, Px } from './deps';
import { EditDrag, type ActiveDrag, type GripSource } from './drag';
import { allow, button, form, lengthField, Lines, shown, Switch, type Tone } from './joint-form';
import { boxLines, JOINT_COLOURS, JointMarks, pxOff, type JointMark } from './joint-marks';
import { StepPreview } from './joint-preview';
import { LiftCars } from './lift-cars';
import { LineEnd } from './line-end';
import { commitJoint, Joints, linkRecord, madeOf, stopsOf } from './joint-record';
import type { InteriorChange } from './state';
import type { InteriorTool } from './tools';
import type { Drawing } from './undone';
import { carBehind, doorwayMarks, WallAim } from './wall-aim';

const T = TEXT.interior.lift;
export const MOST_STOPS = 31;
/** A click this far from a wall still means it: a lift stands at one, wherever in the room it was clicked. */
const ANY_WALL_FT = 60;

/** The car the next lift starts with, width, depth and height: core's own, then the last one used. */
let car: [number, number, number] = [2 * FEET_PER_METER, 2 * FEET_PER_METER, 3 * FEET_PER_METER];
/** Whom it is for: its width and depth, and its height (players.ts). */
let carFor: readonly [number, number] = [1, 1];

/** The door a car of a size is given: core makes the same one (rust/src/interior/lifts.rs door_outline). */
const doorFor = (size: api.Vec3): api.Corner[] => outlineOf('square', [Math.min(api.DOOR_PLAY_SIZES.interior.widthFt, size[0] - 0.2), Math.min(api.DOOR_PLAY_SIZES.interior.heightFt, size[2] - 0.2)]);

/** A car standing at `at`, with its words. */
export function carMarks(at: api.Mat4, [w, deep, h]: api.Vec3, colour: number, words?: string): JointMark[] {
  return [...boxLines(at, [-deep / 2, -w / 2, 0], [deep / 2, w / 2, h]).map((line) => ({ line, colour })), ...(words ? [{ words, at: toward(col(at, 3), col(at, 2), h) }] : [])];
}

interface Stop {
  readonly room: RoomId;
  readonly name: string;
  readonly at: api.Mat4;
  readonly door: Doorway;
}

export class LiftTool implements InteriorTool {
  readonly panel: HTMLElement;
  private readonly aim: WallAim;
  private readonly marks: JointMarks;
  private readonly preview: StepPreview;
  private readonly held: ReturnType<typeof Joints.hold>;
  /** The lift a stop is added to; null: a new one. */
  private readonly adds: string | null;
  private readonly fields = (['width', 'depth', 'height'] as const).map((k, i) => lengthField(() => this.d.ctx.units(), T[k], (v) => {
    car = car.map((x, j) => (j === i ? v : x)) as typeof car;
    // The car's middle goes with its depth; its door stays in the wall.
    this.stops = this.stops.map((s) => ({ ...s, at: carBehind(s.door, car[1]) }));
    this.aim.again();
    this.changed();
  }, { least: 2 }));
  private readonly crew = new Switch(T.crew, (on) => {
    this.crewRide = on;
    this.changed();
  }, T.crewTip);
  /** Off on every new lift: it is for players until somebody says so. */
  private crewRide = false;
  private readonly list = el('ol', 'joint-stops');
  private readonly make = button(T.make, () => void this.finish(), 'primary');
  private readonly lines = new Lines();
  private stops: Stop[] = [];
  private readonly line = new LineEnd();
  /** A double click whose first is still asked about: the lift is made with it. */
  private endAfter = false;
  /** The stops the list shows now: it is made again only for others, or a click on it would be lost. */
  private listed: readonly Stop[] | null = null;
  private said: readonly string[] = [];
  private why: string | null = null;
  private busy = false;
  private over = false;

  constructor(private readonly d: InteriorDeps) {
    const now = [playerSize(d), largestSize(d)] as const;
    const wide = now[0] / carFor[0];
    if (wide !== 1 || now[1] !== carFor[1]) car = [car[0] * wide, car[1] * wide, (car[2] * now[1]) / carFor[1]];
    carFor = now;
    this.adds = d.state.toolWith.lift ?? null;
    this.marks = new JointMarks(d);
    this.preview = new StepPreview(d, () => this.show());
    this.held = Joints.hold(d, () => this.changed());
    this.aim = new WallAim(d, {
      kind: 'lift', reachFt: ANY_WALL_FT, outline: () => doorFor(this.size()), lineUp: () => true,
      beside: () => [...this.stops.map((s) => col(s.door.at, 3)), ...(this.lift()?.at.map((m) => col(m, 3)) ?? [])],
      got: (_, why) => {
        this.why = why;
        this.changed();
      },
    });
    this.panel = form(...(this.adds === null ? [...this.fields, this.crew, this.list, this.make] : []), this.lines);
    this.changed();
  }

  prompt(): string {
    if (this.adds !== null) return T.add;
    return this.resting ? TEXT.interior.line.stoppedStop : this.stops.length ? `${T.prompt} ${TEXT.interior.line.drawing}` : T.prompt;
  }
  hover(px: Px): void {
    if (!this.resting) this.aim.hover(px);
  }
  left(): void {
    this.aim.clear();
  }
  follows(): boolean {
    return !this.resting;
  }
  whole(): boolean {
    return this.stops.length > 1;
  }
  letGo(): boolean {
    if (!this.stops.length || !this.line.stop()) return false;
    this.aim.clear();
    this.d.ctx.status(this.prompt());
    return true;
  }
  drop(): boolean {
    if (!this.resting || this.busy) return false;
    this.stops = [];
    this.line.go();
    this.changed();
    this.d.ctx.status(this.prompt());
    return true;
  }
  click(px: Px, _mods: Mods): boolean {
    if (this.adds === null && this.line.twice(px)) {
      if (this.busy) this.endAfter = true;
      else void this.finish();
      return true;
    }
    if (this.resting) {
      const last = this.stops.at(-1)!;
      // Its car, or the door it was put at.
      if ([col(last.at, 3), col(last.door.at, 3)].some((p) => pxOff(this.d, p, px, 24) !== null)) {
        this.line.go();
        this.aim.hover(px);
      }
      this.d.ctx.status(this.prompt());
      return true;
    }
    if (!this.busy) {
      this.line.put(px);
      void this.clicked(px);
    }
    return true;
  }
  key(e: KeyboardEvent): boolean {
    if (e.code === 'Backspace') return this.back();
    if (this.adds !== null || (e.code !== 'Enter' && e.code !== 'NumpadEnter')) return false;
    void this.finish();
    return true;
  }
  undo(): (() => void) | null {
    return this.stops.length ? () => void this.back() : null;
  }
  sketch(): Drawing {
    const { stops } = this;
    const put = (): void => {
      this.stops = stops;
      this.changed();
    };
    return { of: [stops], put };
  }
  back(): boolean {
    if (!this.stops.length) return false;
    this.stops = this.stops.slice(0, -1);
    if (!this.stops.length) this.line.go();
    this.changed();
    return true;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    this.held.joints.update(what);
    if (what.has('design') && !this.busy) {
      // The rooms may stand elsewhere now, or be gone.
      this.stops = this.stops.filter((s) => this.d.state.row(s.room) !== null);
      this.aim.clear();
    }
    if (what.has('floor')) this.aim.clear();
    this.changed();
  }
  dispose(): void {
    this.over = true;
    this.aim.dispose();
    this.preview.dispose();
    this.held.drop();
    this.marks.dispose();
  }

  private get resting(): boolean {
    return this.line.stopped && this.stops.length > 0;
  }
  private lift(): LinkView | null {
    return this.held.joints.one(this.adds);
  }
  private size(): api.Vec3 {
    const l = this.adds === null ? undefined : linkRecord(this.d, this.adds);
    return l ? (madeOf(l).size ?? car) : car;
  }
  private stopAt(w: Doorway | null): Stop | null {
    return w && w.from !== null && !w.hatch ? { room: w.from, name: w.names[0] ?? '', at: carBehind(w, this.size()[1]), door: w } : null;
  }
  /** The step with these stops; null while there are too few. */
  private edits(stops: readonly Stop[]): readonly api.Edit[] | null {
    const more = stops.map((s): api.LiftLinkStop => ({ room: roomRefOf(s.room), at: s.at }));
    if (this.adds !== null) {
      const [l, r] = [this.lift(), linkRecord(this.d, this.adds)];
      return l && r && more.length ? [api.setLiftLink(l.key, { stops: [...stopsOf(l, madeOf(r)), ...more] })] : null;
    }
    if (more.length < 2) return null;
    const gap = this.held.joints.one(this.d.state.toolWith.gap ?? null);
    const closes = gap?.gap && gap.rooms.every((x) => x === null || stops.some((s) => s.room === x)) ? [api.removeRoomLink(gap.key)] : [];
    return [api.addLiftLink({ stops: more, size: car, crew: this.crewRide }), ...closes];
  }

  private changed(): void {
    if (this.over) return;
    const next = this.busy ? null : this.stopAt(this.aim.now);
    const all = next ? [...this.stops, next] : this.stops;
    const size = this.size();
    const n = this.adds === null ? 0 : (this.lift()?.at.length ?? 0);
    this.marks.set([
      ...all.flatMap((s, i) => carMarks(s.at, size, s === next ? JOINT_COLOURS.new : JOINT_COLOURS.joint, T.stop(n + i + 1, s.name))),
      ...(next ? doorwayMarks(next.door, { names: false }) : []),
    ]);
    this.preview.want(all.map((s) => s.room), this.edits(all));
    this.show();
  }
  private show(): void {
    this.fields.forEach((f, i) => f.show(car[i]!));
    this.crew.show(this.crewRide);
    if (this.listed !== this.stops) syncChildren(this.list, this.stops.map((s, i) => {
      const li = el('li', undefined, T.stop(i + 1, s.name));
      li.append(button('×', () => {
        this.stops = this.stops.filter((x) => x !== s);
        this.changed();
      }));
      (li.lastElementChild as HTMLElement).title = T.removeStop;
      return li;
    }));
    this.listed = this.stops;
    shown(this.list, this.stops.length > 0);
    allow(this.make, this.stops.length > 1 ? true : T.needsTwo);
    const lines: [string, Tone][] = this.said.map((s) => [s, 'plain']);
    const p = this.preview.said;
    if (this.why) lines.push([this.why, 'problem']);
    if (p?.refused) lines.push([p.refused, 'problem']);
    else if (p) lines.push(...p.notes.map((x): [string, Tone] => [x, 'plain']));
    if (!lines.length) lines.push([T.noShaft, 'plain']);
    this.lines.show(lines);
  }

  private async clicked(px: Px): Promise<void> {
    this.busy = true;
    let ends = false;
    try {
      const s = this.stopAt(await this.aim.at(px));
      if (this.over) return;
      if (!s) return this.d.ctx.status(this.why ?? T.nowhere, 'problem');
      if (this.stops.length + (this.lift()?.at.length ?? 0) >= MOST_STOPS) return this.d.ctx.status(T.tooMany, 'problem');
      this.said = [];
      this.stops = [...this.stops, s];
      this.aim.clear();
      this.d.ctx.status(this.prompt());
      if (this.adds !== null) await this.commit(this.adds);
    } finally {
      this.busy = false;
      // A second click asked for the end: of this click's stop, never of a later one.
      ends = this.endAfter;
      this.endAfter = false;
      this.changed();
    }
    if (ends && !this.over) await this.finish();
  }
  private async finish(): Promise<void> {
    if (this.busy) return;
    if (this.stops.length < 2) return this.d.ctx.status(T.needsTwo, 'problem');
    this.busy = true;
    try {
      await this.commit(null);
    } finally {
      this.busy = this.endAfter = false;
      this.changed();
    }
  }
  private async commit(adds: string | null): Promise<void> {
    const edits = this.edits(this.stops);
    if (!edits) return;
    const made = await commitJoint(this.d, adds === null ? T.label.add : T.label.stops, this.stops.map((s) => s.room), edits);
    // A stop that can't be added isn't kept waiting; a new lift's stops are.
    if (made || adds !== null) {
      this.stops = [];
      this.line.go();
    }
    if (!made || this.over) return;
    this.said = made.notes;
    const key = adds ?? made.added;
    if (key !== null) this.d.state.pickLink(key);
    // A stop was asked for from the lift's panel: it is there, so the tool is done.
    if (adds !== null) this.d.state.openTool(null);
  }
}

// ------------------------------------------------------------------ the picked lift's stops

/** The picked lift with its record; null when none is picked, or the picked joint is another kind. */
export function pickedLift(d: InteriorDeps, joints: Joints): { readonly l: LinkView; readonly made: ReturnType<typeof madeOf>; readonly size: api.Vec3 } | null {
  const l = joints.one(d.state.link);
  const r = l && linkRecord(d, l.key);
  if (!l || l.kind !== 'lift' || !r) return null;
  const made = madeOf(r);
  return { l, made, size: made.size ?? car };
}

/** The stops of the picked lift: a stop (InteriorState.link) dragged on its floor, one setLiftLink at release. */
export class LiftGrips implements GripSource, InteriorDrawing {
  private readonly marks: JointMarks;
  private readonly held: ReturnType<typeof Joints.hold>;
  /** The cars asked to be at another stop than the design's, drawn there for as long as the tab shows. */
  private readonly cars: LiftCars;
  private on: number | null = null;
  private dragging = false;

  constructor(private readonly d: InteriorDeps) {
    this.marks = new JointMarks(d);
    this.cars = LiftCars.of(d);
    this.held = Joints.hold(d, () => {
      this.cars.draw(this.held.joints.all ?? []);
      this.draw();
    });
    if (this.held.joints.all) this.cars.draw(this.held.joints.all);
  }
  takes(px: Px): boolean {
    return this.stopAt(px) !== null;
  }
  hover(px: Px | null): void {
    const now = px && this.stopAt(px);
    if (now === this.on) return;
    this.on = now;
    this.draw();
  }
  start(from: Px): ActiveDrag | null {
    const p = pickedLift(this.d, this.held.joints);
    const i = this.stopAt(from);
    if (!p || i === null) return null;
    this.dragging = true;
    this.draw();
    return new StopDrag(this.d, p, i, () => {
      this.dragging = false;
      this.draw();
    });
  }
  update(what: ReadonlySet<InteriorChange>): void {
    this.held.joints.update(what);
    // The step put the cars' own drawing back: where they were, until the list of the new design is here.
    if (what.has('design') && this.held.joints.all) this.cars.draw(this.held.joints.all);
    if (what.has('link') || what.has('tool')) this.draw();
  }
  dispose(): void {
    this.held.drop();
    this.cars.dispose();
    this.marks.dispose();
  }

  /** The stops that can be held: not those of a car that is a piece of a floor, which lies where the piece does. */
  private stops(): readonly api.Mat4[] {
    const p = this.d.state.tool === null ? pickedLift(this.d, this.held.joints) : null;
    return p?.made.size ? p.l.at : [];
  }
  private stopAt(px: Px): number | null {
    let best: { i: number; off: number } | null = null;
    this.stops().forEach((m, i) => {
      const off = pxOff(this.d, col(m, 3), px, 12);
      if (off !== null && (!best || off < best.off)) best = { i, off };
    });
    return (best as { i: number } | null)?.i ?? null;
  }
  private draw(): void {
    const p = this.dragging ? null : pickedLift(this.d, this.held.joints);
    this.marks.set(!p ? [] : this.stops().flatMap((m, i) => {
      const colour = i === this.on ? JOINT_COLOURS.handleOn : JOINT_COLOURS.handle;
      return [...carMarks(m, p.size, JOINT_COLOURS.joint, p.made.stops[i]?.name), { dot: col(m, 3), colour }];
    }));
  }
}

interface StopTo {
  readonly room: RoomId;
  readonly at: api.Mat4;
}
class StopDrag implements ActiveDrag {
  private readonly aim: WallAim;
  private readonly drag: EditDrag<StopTo>;
  private readonly marks: JointMarks;
  private room: RoomId | null = null;
  private px: Px | null = null;

  constructor(private readonly d: InteriorDeps, { l, made, size }: NonNullable<ReturnType<typeof pickedLift>>, i: number, ended: () => void) {
    this.marks = new JointMarks(d);
    const was = l.at[i]!;
    const others = l.at.filter((_, k) => k !== i).map((m) => col(m, 3));
    this.aim = new WallAim(d, { kind: 'lift', reachFt: ANY_WALL_FT, outline: () => doorFor(size), lineUp: () => true, beside: () => others, got: (w) => this.aimed(w, size) });
    const rooms = (): RoomId[] => (this.room === null ? [] : [this.room]);
    this.drag = new EditDrag<StopTo>(d, {
      get rooms() {
        return rooms();
      },
      label: () => T.label.move,
      edits: (to) => {
        if (to.room === l.rooms[i] && long(sub(col(to.at, 3), col(was, 3))) < 0.01) return null;
        const stops = stopsOf(l, made);
        // A stop whose room is gone was left out of the list.
        const at = l.rooms.slice(0, i).filter((r) => r !== null).length;
        stops[at] = { ...stops[at]!, room: roomRefOf(to.room), at: to.at };
        return [api.setLiftLink(l.key, { stops })];
      },
      says: (to) => TEXT.interior.corridor.moved(formatLength(long(sub(col(to.at, 3), col(was, 3))), d.ctx.units())),
      ended: () => {
        this.aim.dispose();
        this.marks.dispose();
        ended();
      },
    });
  }
  move(px: Px): void {
    this.px = px;
    this.aim.hover(px);
  }
  release(): void {
    void this.end();
  }
  cancel(): void {
    this.drag.cancel();
  }

  private aimed(w: Doorway | null, size: api.Vec3): void {
    if (!this.drag.live || !w || w.from === null || w.hatch) return;
    this.room = w.from;
    const at = carBehind(w, size[1]);
    this.marks.set(carMarks(at, size, JOINT_COLOURS.new));
    this.drag.to({ room: w.from, at });
  }
  /** The pointer's last place is asked for once more, as its answer may still be on its way. */
  private async end(): Promise<void> {
    if (this.px) await this.aim.at(this.px).catch(() => null);
    await this.drag.release();
  }
}

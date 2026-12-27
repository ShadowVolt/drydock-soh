// SPDX-License-Identifier: MIT
// Corridor: two doorways clicked, or the way drawn leg by leg. The corners between a picked corridor's legs are dragged here, each release one editCorridor; its ends, its
// bends and its twist are the hands' (hands/hands.ts).
//
// Prior art: the connectors of diagram editors leave and reach what they join square to its side, with a corner put in
// where that needs one; so does a way drawn from a doorway here.
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type Doorway, type RoomId } from '../../shared/interior-protocol';
import { anyAcross, col, dot, frameOf, into, outlineOf, placed, sub, times, toward, unit, cross, long } from '../../shared/joint-math';
import type { Settings, Units } from '../../shared/ipc';
import { TEXT } from '../../shared/text';
import { FEET_PER_METER } from '../core-root';
import { formatLength } from '../units';
import { curveInto, endWay, roomToBend, jointMoves, runPoints, runWith, sameRun, smoothBulge, startWay, type Flat, type HeldEnds } from './corridor-run';
import { LandMarks } from './land-aim';
import { levelSurface, type LevelSurface } from './level-surface';
import type { InteriorDeps, InteriorDrawing, Mods, Px } from './deps';
import { EditDrag, type ActiveDrag, type GripSource } from './drag';
import { allow, button, Choice, form, lengthField, Lines, shown, type Tone } from './joint-form';
import { frameSurface } from './draw';
import { alongLine, JOINT_COLOURS, JointMarks, onPlane, pxOff, type JointMark } from './joint-marks';
import { StepPreview } from './joint-preview';
import { commitJoint } from './joint-record';
import { appSettings, changeSettings, hallwayEnds, settingsSoFar } from './app-settings';
import { corridorOptions, newRoomOptions } from './new-room';
import { landOn } from './place-tool';
import { LineEnd } from './line-end';
import { sidesOf, type SidePlace } from './side-angles';
import { SideGuide } from './side-guide';
import { CATCH_PX, Snapper } from './snaps';
import type { InteriorChange } from './state';
import type { InteriorTool } from './tools';
import type { Drawing } from './undone';
import { FittedSizes } from './players';
import { doorwayMarks, roomsAt, WallAim } from './wall-aim';

export { runWith, type LegHandle } from './corridor-run';

const T = TEXT.interior.corridor;

/** The section the next corridor starts with: core's own, then the last one used. */
const section = { width: 2 * FEET_PER_METER, height: 3 * FEET_PER_METER };
const fitted = new FittedSizes(section, ['width'], ['height']);
/** The door a corridor's ends are given: core makes the same one (rust/src/interior/corridors.rs). */
const doorOutline = (): api.Corner[] => outlineOf('square', [Math.min(1.4 * FEET_PER_METER, section.width * 0.8), Math.min(2.3 * FEET_PER_METER, section.height)]);

/** What a preview's walls and light are, which it doesn't show: named, or core says what it chose by itself. */
const LOOKS = { surfaces: { floor: 'plain', walls: 'plain', ceiling: 'plain' }, light: 'Bright' } as const;

/** A place the way goes through: a doorway, or a corner on a floor. */
interface Stop {
  readonly at: api.Vec3;
  readonly up: api.Vec3;
  readonly door: Doorway | null;
  readonly on: LevelSurface | null;
  readonly uv: api.Vec2;
  /** The floor shown when it was put there. */
  readonly floor: number | null;
  /** The stretch that ends here is a curve. */
  readonly curved: boolean;
}

/** The corner a way out of a doorway needs to reach `to`: straight ahead, as far as `to` is, and half a corridor at least. Null: it is straight ahead. */
function squareCorner(door: Doorway, to: api.Vec3): api.Vec3 | null {
  const out = times(col(door.at, 2), -1);
  const d = sub(to, col(door.at, 3));
  const ahead = dot(d, out);
  const up = col(door.at, 1);
  const aside = toward(toward(d, out, -ahead), up, -dot(d, up));
  return long(aside) < 0.1 && ahead > 0 ? null : toward(col(door.at, 3), out, Math.max(ahead, section.width));
}

/** The corridor through `stops`, as the edit takes it; null while there are too few, `why` when no bend fits. */
export function corridorSpec(stops: readonly Stop[], closed: boolean, units: Units): { readonly spec: api.CorridorSpec } | { readonly why: string } | null {
  if (stops.length < 2) return null;
  const [first, last] = [stops[0]!, stops.at(-1)!];
  if (stops.length === 2 && first.door && last.door && !last.curved) {
    const rooms = [first.door.from, last.door.from].map((r) => roomRefOf(r!)) as [api.RoomRef, api.RoomRef];
    return { spec: { join: [first.door.at, last.door.at], rooms, outline: first.door.outline, ...section } };
  }
  const frame = first.door ? frameOf(times(col(first.door.at, 2), -1), cross(first.up, times(col(first.door.at, 2), -1)), first.up, first.at) : frameOf(anyAcross(first.up), cross(first.up, anyAcross(first.up)), first.up, first.at);
  const places = stops.map((x) => into(frame, x.at));
  const legs: api.Leg[] = [];
  const start = places[0]!;
  let at = start;
  let way: Flat | null = first.door ? [1, 0] : null;
  const go = (to: api.Vec3, bulge = 0): void => {
    if (long(sub(to, at)) < 0.05) return;
    const leg: api.Leg = { id: `l${legs.length + 1}`, to, ...(bulge ? { bulge } : {}) };
    legs.push(leg);
    way = endWay(at, leg);
    at = to;
  };
  /** A bend that arrives going `arrive`; false: none from here is wide enough, and `needs` says what would be. */
  let needs = 0;
  const round = (to: api.Vec3, arrive: Flat): boolean => {
    if (!way) {
      go(to, -smoothBulge([-arrive[0], -arrive[1]], to, at));
      return true;
    }
    const w = curveInto(at, way, to, arrive, section.width);
    if ('needsFt' in w) {
      needs = w.needsFt;
      return false;
    }
    for (const l of w.legs) go(l.to, l.bulge);
    return true;
  };
  // Out of a doorway and into one square to the wall: with a corner where a straight way needs one, and a curved one by its bends.
  for (let i = 1; i < stops.length; i++) {
    const s = stops[i]!;
    const to = places[i]!;
    if (s.door && s.curved) {
      const [x, y] = sub(into(frame, toward(s.at, col(s.door.at, 2), 1)), to);
      const l = Math.hypot(x, y);
      if (l > 0.1 && !round(to, [x / l, y / l])) return { why: Number.isFinite(needs) ? T.bendNeeds(formatLength(needs, units)) : T.noBend };
      if (l > 0.1) continue;
    }
    if (i === 1 && first.door && !s.curved) {
      const c = squareCorner(first.door, s.door ? toward(s.at, col(s.door.at, 2), -section.width) : s.at);
      if (c) go(into(frame, c));
    }
    if (s.door) {
      const c = squareCorner(s.door, placed(frame, at));
      if (c) go(into(frame, c));
    }
    go(to, s.curved && !s.door && way ? smoothBulge(way, at, to) : 0);
  }
  if (closed) {
    const out = legs[0] && startWay(start, legs[0]);
    if (!last.curved || !out || !round(start, out)) go(start, last.curved && way ? smoothBulge(way, at, start) : 0);
  }
  return legs.length ? { spec: { run: { start, legs, closed, ...section }, frame } } : null;
}

/** A doorway goes in line with where the hallway comes from when it is this near to it, on screen. */
const LINE_PX = 2 * CATCH_PX;

export class CorridorTool implements InteriorTool {
  readonly panel: HTMLElement;
  private readonly aim: WallAim;
  private readonly marks: JointMarks;
  private readonly land: LandMarks;
  private readonly snapper: Snapper;
  private readonly preview: StepPreview;
  private readonly guide: SideGuide;
  private readonly line = new LineEnd();
  private readonly lines = new Lines();
  private readonly width = lengthField(() => this.d.ctx.units(), T.width, (v) => this.resize('width', v), { least: 1 });
  private readonly height = lengthField(() => this.d.ctx.units(), T.height, (v) => this.resize('height', v), { least: 1 });
  private readonly leg = new Choice<'straight' | 'curved'>(T.leg, [['straight', T.straight], ['curved', T.curved]], (k) => {
    this.curved = k === 'curved';
    this.pointed();
  }, T.curvedTip);
  private readonly pictures = new Choice<Settings['newRoomPictures']>(TEXT.interior.newRoom.pictures, [['own', TEXT.interior.newRoom.ownPictures], ['walls', TEXT.interior.newRoom.asWalls], ['plain', TEXT.interior.newRoom.flat]], (v) => void changeSettings({ newRoomPictures: v }).then(() => this.over || this.show()), TEXT.interior.newRoom.picturesCost);
  private readonly ends = new Choice<Settings['hallwayEnds']>(TEXT.interior.hallShape.endsWord, [['open', TEXT.interior.hallShape.open_], ['walled', TEXT.interior.hallShape.walled]], (hallwayEnds) => {
    void changeSettings({ hallwayEnds }).then(() => this.over || this.pointed());
  }, TEXT.interior.hallShape.endsTip);
  private readonly endIt = button(T.end, () => void this.finish(this.stops, false), 'primary');
  private stops: Stop[] = [];
  /** What a click now would add; `closes`: it is the start again. */
  private next: { readonly stop: Stop; readonly closes: boolean } | null = null;
  private px: Px | null = null;
  private curved = false;
  private said: readonly string[] = [];
  private why: string | null = null;
  /** The stretch to the pointer is held at its least radius. */
  private tight = false;
  private busy = false;
  private over = false;
  /** A double click whose first is still asked about: it ends there. */
  private endAfter = false;

  constructor(private readonly d: InteriorDeps) {
    fitted.fit(d);
    this.marks = new JointMarks(d);
    this.land = new LandMarks(d, 'where the hallway lands', () => this.pointed());
    this.snapper = new Snapper(d, () => this.pointed());
    this.preview = new StepPreview(d, () => this.show());
    this.guide = new SideGuide(d, () => this.pointed());
    this.aim = new WallAim(d, { kind: 'corridor', outline: doorOutline, lineUp: () => true, beside: () => this.stops.map((s) => s.at), from: () => this.stops.at(-1) ?? null, linePx: LINE_PX, got: () => this.pointed() });
    this.panel = form(this.width, this.height, this.leg, this.ends, this.pictures, this.endIt, this.lines);
    this.show();
    void appSettings().then(() => this.over || this.show(), () => undefined);
  }

  prompt(): string {
    if (!this.stops.length) return T.prompt;
    return this.resting ? TEXT.interior.line.stopped : `${this.stops.length === 1 && this.stops[0]!.door ? T.next : T.nextWay} ${TEXT.interior.line.drawing}`;
  }
  hover(px: Px): void {
    if (this.resting) return;
    this.px = px;
    this.aim.hover(px);
    this.pointed();
  }
  left(): void {
    this.px = null;
    this.aim.clear();
  }
  name(): string | null {
    return this.stops.length ? null : this.land.name;
  }
  follows(): boolean {
    return !this.resting;
  }
  whole(): boolean {
    return this.stops.length > 1;
  }
  letGo(): boolean {
    if (!this.stops.length || !this.line.stop()) return false;
    this.guide.reset();
    this.left();
    this.d.ctx.status(this.prompt());
    return true;
  }
  drop(): boolean {
    if (!this.resting || this.busy) return false;
    this.stops = [];
    this.line.go();
    this.pointed();
    this.d.ctx.status(this.prompt());
    return true;
  }
  click(px: Px, mods: Mods): boolean {
    if (this.line.twice(px)) {
      // The first click may still be on its way to its place: the corridor is ended when it is there.
      if (this.busy) this.endAfter = true;
      else if (this.stops.length) void this.finish(this.stops, false);
      return true;
    }
    if (this.resting) {
      if (pxOff(this.d, this.stops.at(-1)!.at, px) !== null) {
        this.line.go();
        this.hover(px);
      }
      this.d.ctx.status(this.prompt());
      return true;
    }
    if (!this.busy) {
      this.line.put(px);
      void this.clicked(px, mods);
    }
    return true;
  }
  key(e: KeyboardEvent): boolean {
    if (e.code === 'Enter' || e.code === 'NumpadEnter') {
      if (this.guide.typing && this.px) void this.clicked(this.px, { ctrl: false, shift: false });
      else if (this.stops.length) void this.finish(this.stops, false);
      return this.stops.length > 0;
    }
    if (this.stops.length && !this.resting && this.guide.key(e)) return true;
    return e.code === 'Backspace' && this.back();
  }
  undo(): (() => void) | null {
    return this.stops.length ? () => void this.back() : null;
  }
  sketch(): Drawing {
    const { stops } = this;
    const put = (): void => {
      this.stops = stops;
      this.pointed();
      this.d.ctx.status(this.prompt());
    };
    return { of: [stops], put };
  }
  back(): boolean {
    if (!this.stops.length) return false;
    if (this.guide.typing) {
      this.guide.reset();
      this.pointed();
      return true;
    }
    this.stops = this.stops.slice(0, -1);
    if (!this.stops.length) this.line.go();
    this.pointed();
    this.d.ctx.status(this.prompt());
    return true;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design') || what.has('floor')) {
      this.aim.clear();
      this.px = null;
      this.pointed();
    }
  }
  dispose(): void {
    this.over = true;
    this.aim.dispose();
    this.guide.dispose();
    this.snapper.dispose();
    this.preview.dispose();
    this.land.dispose();
    this.marks.dispose();
  }

  private resize(k: 'width' | 'height', ft: number): void {
    section[k] = ft;
    this.aim.again();
    this.pointed();
  }

  /** Where the pointer is on the floor, as a corner; null: nowhere (`why`). */
  private corner(px: Px, mods?: Mods): Stop | null {
    const last = this.stops.at(-1);
    const { floor } = this.d.state;
    // On the last corner's surface while its floor is the one shown, and with no floor shown level with the last place, a doorway too.
    const on = !last ? null : last.on && last.floor === floor ? last.on : this.d.surface() ? null : levelSurface({ at: last.at, up: last.up, x: anyAcross(last.up) });
    const land = landOn(this.d, px, on ? { last: { on } } : { middleFt: section.height / 2, typed: this.land.typed });
    if (!land) return null;
    if (!last) this.land.ask(px, land.height);
    const sides = this.sides(land.on, land.uv);
    const point = this.guide.typing ? null : this.snapper.onLevel(land.on, land.uv, mods);
    const angled = this.guide.fit(land.on, land.uv, sides, { snap: this.snapper.on(mods) });
    // A stretch that runs straight goes on so past a wall that is a little off its line; a corner or a middle takes it there.
    const uv = point && !(this.guide.held && (point.kind === 'wall' || point.kind === 'hull')) ? point.uv : angled;
    if (point && uv === point.uv) this.guide.show(land.on, point.uv, sides);
    if (!uv) {
      this.why = TEXT.interior.sides.noMeet;
      return null;
    }
    return this.bends({ at: land.on.toShip(uv), up: land.on.up, door: null, on: land.on, uv, floor, curved: this.curved && this.stops.length > 0 });
  }
  /** The stretch from the last place to `uv`; none for a curved one, whose way is the last one's, or from another floor. */
  private sides(on: LevelSurface, uv: api.Vec2): SidePlace[] {
    const last = this.stops.at(-1);
    if (!last || this.curved) return [];
    if (last.door) {
      // Straight out of the doorway or not at all: any other way out has a corner put in.
      const at = on.toLevel(last.at).uv;
      return [{ at, next: on.toLevel(toward(last.at, col(last.door.at, 2), 1)).uv, step: 90, loose: true }];
    }
    const [at, before] = [last.on === on ? last.uv : on.toLevel(last.at).uv, this.stops.at(-2)];
    // The way the last stretch came in, whatever it is: a bend's end, or the corner put in before it.
    const made = before ? corridorSpec(this.stops, false, this.d.ctx.units()) : null;
    if (made && 'spec' in made && 'run' in made.spec && made.spec.frame) {
      const { run, frame } = made.spec;
      const leg = run.legs.at(-1);
      if (leg) {
        const way = endWay(runPoints(run).at(-2)!, leg);
        return [{ at, next: on.toLevel(placed(frame, toward(leg.to, [way[0], way[1], 0], -1))).uv }];
      }
    }
    return sidesOf([...(before?.on === on ? [{ at: before.uv }] : []), { at }, { at: uv }], false, before?.on === on ? 2 : 1);
  }
  private get resting(): boolean {
    return this.line.stopped && this.stops.length > 0;
  }
  /** A curved stretch to `stop`, or to the nearest place the same way where the corridor is not too wide for its bend, which is said. */
  private bends(stop: Stop): Stop {
    this.tight = false;
    const made = stop.curved ? corridorSpec([...this.stops, stop], false, this.d.ctx.units()) : null;
    if (!made || !('spec' in made) || !('run' in made.spec) || !made.spec.frame) return stop;
    const { run } = made.spec;
    const leg = run.legs.at(-1)!;
    const to = leg.bulge ? roomToBend(runPoints(run).at(-2)!, leg.to, leg.bulge, run.width) : leg.to;
    if (to === leg.to) return stop;
    this.tight = true;
    const uv = stop.on!.toLevel(placed(made.spec.frame, to)).uv;
    return { ...stop, uv, at: stop.on!.toShip(uv) };
  }
  private doorStop(w: Doorway): Stop | null {
    return w.from === null || w.hatch ? null : { at: col(w.at, 3), up: col(w.at, 1), door: w, on: null, uv: [0, 0], floor: this.d.state.floor, curved: this.curved && this.stops.length > 0 };
  }
  /** Whether the pointer is on the start of a way that can close into a loop. */
  private onStart(px: Px): boolean {
    return this.stops.length > 2 && !this.stops.some((s) => s.door) && pxOff(this.d, this.stops[0]!.at, px) !== null;
  }

  /** What a click would add changed: it is drawn, and the corridor as it would be. */
  private pointed(): void {
    if (this.over) return;
    this.why = null;
    this.next = null;
    this.tight = false;
    this.guide.hide();
    if (this.px && !this.busy && !this.resting) {
      if (!this.guide.typing && this.onStart(this.px)) this.next = { stop: this.stops[0]!, closes: true };
      else {
        const door = this.aim.now && !this.guide.typing ? this.doorStop(this.aim.now) : null;
        const stop = door ?? this.corner(this.px);
        this.next = stop && { stop, closes: false };
        // In a wall it goes by the doorway there.
        if (door || !stop) this.land.clear();
      }
    }
    if (!this.stops.length && !this.next) this.land.clear();
    else if (this.stops.length) this.land.begun();
    const all = this.next && !this.next.closes ? [...this.stops, this.next.stop] : this.stops;
    const spec = corridorSpec(all, this.next?.closes ?? false, this.d.ctx.units());
    if (spec && 'why' in spec) this.why = spec.why;
    this.preview.want(all.flatMap((s) => (s.door ? roomsAt(s.door).slice(0, 1) : [])), spec && 'spec' in spec ? [api.addCorridor({ ...spec.spec, ...LOOKS, ...hallwayEnds() })] : null);
    this.draw(all);
    this.show();
  }
  private draw(all: readonly Stop[]): void {
    const line = all.map((s) => toward(s.at, s.up, 0.1));
    if (this.next?.closes) line.push(line[0]!);
    const marks: JointMark[] = all.flatMap((s) => (s.door ? doorwayMarks(s.door, { names: false }) : [{ dot: s.at, colour: JOINT_COLOURS.new }]));
    if (line.length > 1) marks.push({ line, colour: JOINT_COLOURS.new, dashed: true });
    const door = this.next?.stop.door;
    if (door?.names[0]) marks.push({ words: door.names[0], at: toward(this.next!.stop.at, this.next!.stop.up, 7) });
    if (this.tight && this.next) marks.push({ words: T.leastBend, at: toward(this.next.stop.at, this.next.stop.up, 1) });
    this.marks.set(marks);
  }
  private show(): void {
    this.width.show(section.width);
    this.height.show(section.height);
    this.leg.show(this.curved ? 'curved' : 'straight');
    this.ends.show(settingsSoFar()?.hallwayEnds ?? 'open');
    this.pictures.show(settingsSoFar()?.newRoomPictures ?? 'own');
    shown(this.pictures, settingsSoFar()?.newRoomWalls !== 'none');
    allow(this.endIt, this.stops.length > 1 ? true : T.needsTwo);
    const lines: [string, Tone][] = this.said.map((s) => [s, 'plain']);
    const p = this.preview.said;
    if (this.why) lines.push([this.why, 'warning']);
    if (p?.refused) lines.push([p.refused, 'problem']);
    else if (p) lines.push(...p.notes.map((n): [string, Tone] => [n, 'plain']));
    this.lines.show(lines);
  }

  private async clicked(px: Px, mods: Mods): Promise<void> {
    if (!this.guide.typing && this.onStart(px)) return this.finish(this.stops, true);
    this.busy = true;
    let stop: Stop | null;
    this.why = null;
    try {
      const w = this.guide.typing ? null : await this.aim.at(px);
      if (this.over) return;
      stop = (w && this.doorStop(w)) ?? this.corner(px, mods);
    } finally {
      this.busy = false;
    }
    const ends = this.endAfter;
    this.endAfter = false;
    if (!stop) return this.d.ctx.status(this.why ?? TEXT.interior.links.nowhere, 'problem');
    this.said = [];
    this.guide.reset();
    const all = [...this.stops, stop];
    // A doorway after the first place ends the way there.
    if (stop.door && all.length > 1) return this.finish(all, false);
    this.stops = all;
    this.line.go();
    this.line.put(px);
    if (ends) return this.finish(all, false);
    this.px = px;
    this.pointed();
    this.d.ctx.status(this.prompt());
  }

  private async finish(stops: readonly Stop[], closed: boolean): Promise<void> {
    if (this.busy) return;
    const made = corridorSpec(stops, closed, this.d.ctx.units());
    if (!made || 'why' in made) return this.d.ctx.status(made?.why ?? T.needsTwo, 'problem');
    this.busy = true;
    try {
      const o = await newRoomOptions(this.d, { corridor: true });
      if (!o || this.over) return;
      const spec: api.CorridorSpec = { ...made.spec, ...corridorOptions(o), ...hallwayEnds() };
      const step = await commitJoint(this.d, T.label.add, stops.flatMap((s) => (s.door ? [s.door.from] : [])), [api.addCorridor(spec)]);
      if (!step || this.over) return;
      this.stops = [];
      this.line.go();
      this.guide.reset();
      this.said = [...step.notes, T.hint];
      if (step.room) this.d.state.pickRooms([step.room]);
      this.d.ctx.status(this.prompt());
    } finally {
      this.busy = this.endAfter = false;
      this.px = null;
      if (!this.over) this.pointed();
    }
  }
}

// ------------------------------------------------------------------ the picked corridor

export interface PickedRun {
  readonly room: RoomId;
  readonly frame: api.Mat4;
  readonly run: api.Run;
  readonly held: HeldEnds;
}

/** The picked room as a corridor with a way to change, when one alone is picked; null for any other, and one found in the ship. */
export function pickedRun(d: InteriorDeps): PickedRun | null {
  const [room, more] = d.state.rooms;
  const e = d.host().companion.rooms;
  if (room === undefined || more !== undefined || !e || !Object.hasOwn(e.rooms, room)) return null;
  const r = e.rooms[room]!;
  if (r.seen.kind !== 'run') return null;
  const run = r.seen.run;
  const p = runPoints(run);
  const reach = Math.max(run.width, run.height);
  const held = { start: false, end: false };
  if (!run.closed)
    for (const l of Object.values(e.links)) {
      if (l.gap || l.planned) continue;
      for (const x of l.ends) {
        if (!('room' in x) || x.room !== room || x.on?.leg !== undefined) continue;
        const [a, b] = [p[0]!, p.at(-1)!].map((q) => long(sub(col(x.at, 3), q))) as [number, number];
        if (Math.min(a, b) <= reach) held[a <= b ? 'start' : 'end'] = true;
      }
    }
  return { room, frame: r.frame, run, held };
}

/** A corner between two legs: the leg that ends there, and the place. */
interface Corner {
  readonly leg: string;
  readonly at: api.Vec3;
}

/** The corners between the legs of the picked hallway, dots to drag. Its ends, its bends and its twist are the hands' (hands/hands.ts). */
export class CorridorCorners implements GripSource, InteriorDrawing {
  private readonly marks: JointMarks;
  private corners: readonly Corner[] = [];
  private on: Corner | null = null;
  private dragging = false;

  constructor(private readonly d: InteriorDeps) {
    this.marks = new JointMarks(d);
  }
  takes(px: Px): boolean {
    return this.cornerAt(px) !== null;
  }
  hover(px: Px | null): void {
    const now = px && this.cornerAt(px);
    if (now === this.on) return;
    this.on = now;
    this.draw();
  }
  start(from: Px): ActiveDrag | null {
    const p = pickedRun(this.d);
    const c = this.cornerAt(from);
    if (!p || !c) return null;
    this.dragging = true;
    this.draw();
    return new CornerDrag(this.d, p, c, from, () => {
      this.dragging = false;
      this.follow();
    });
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('rooms') || what.has('design') || what.has('tool')) this.follow();
  }
  dispose(): void {
    this.marks.dispose();
  }

  private cornerAt(px: Px): Corner | null {
    let best: { c: Corner; off: number } | null = null;
    for (const c of this.corners) {
      const off = pxOff(this.d, c.at, px);
      if (off !== null && (!best || off < best.off)) best = { c, off };
    }
    return best?.c ?? null;
  }
  private follow(): void {
    const p = pickedRun(this.d);
    this.corners = p && (this.d.state.tool === null || this.d.state.tool === 'corridor') ? cornersOf(p) : [];
    this.on = null;
    this.draw();
  }
  private draw(): void {
    this.marks.set(this.dragging ? [] : this.corners.map((c): JointMark => ({ dot: c.at, colour: c === this.on ? JOINT_COLOURS.handleOn : JOINT_COLOURS.handle })));
  }
}

function cornersOf({ frame, run, held }: PickedRun): Corner[] {
  // Round an axis the way lies on the ring: its corners aren't moved on a flat plane.
  if (run.down) return [];
  const last = run.legs.length - 1;
  return run.legs.flatMap((l, i) => ((i === last && !run.closed) || !jointMoves(run, i + 1, held) ? [] : [{ leg: l.id, at: placed(frame, l.to) }]));
}

/** The two stretches of the corner where the leg `leg` ends, in the run's plan. None where a stretch at a doorway keeps the corner on its line. */
function cornersSides({ run, held }: PickedRun, leg: string): SidePlace[] {
  const n = run.legs.length;
  const i = run.legs.findIndex((l) => l.id === leg) + 1;
  if (!run.closed && ((held.start && i <= 1) || (held.end && i >= n - 1))) return [];
  const p = runPoints(run).map((q, k): api.Corner => ({ at: [q[0], q[1]], ...(run.legs[k]?.bulge ? { bulge: run.legs[k]!.bulge! } : {}) }));
  // A loop's last place is its first.
  return sidesOf(run.closed ? p.slice(0, n) : p, run.closed, run.closed ? i % n : i);
}

/** A corner dragged: the run worked out from the one it began with, one editCorridor at release. */
class CornerDrag implements ActiveDrag {
  private readonly drag: EditDrag<api.Vec3>;
  private readonly snapper: Snapper;
  /** The corner's two stretches; null for one that a doorway keeps on its line. */
  private readonly guide: SideGuide | null;
  private readonly sides: readonly SidePlace[];
  private readonly grab: api.Vec3;
  private readonly began: api.Vec3;
  private last: { px: Px; mods: Mods } | null = null;

  constructor(private readonly d: InteriorDeps, private readonly p: PickedRun, private readonly c: Corner, from: Px, ended: () => void) {
    const again = (): void => void (this.last && this.move(this.last.px, this.last.mods));
    this.snapper = new Snapper(d, again);
    this.snapper.look({ min: c.at, max: c.at }, [roomRefOf(p.room)]);
    this.sides = cornersSides(p, c.leg);
    this.guide = this.sides.length ? new SideGuide(d, again, { lengths: false }) : null;
    this.began = into(p.frame, c.at);
    const met = onPlane(d, from, c.at, col(p.frame, 2));
    this.grab = met ? sub(c.at, met) : [0, 0, 0];
    this.drag = new EditDrag<api.Vec3>(d, {
      rooms: [p.room],
      label: () => T.label.bend,
      edits: (to, typed) => {
        const run = runWith(p.run, { kind: 'joint', leg: c.leg }, this.typedTo(to, typed), p.held);
        return sameRun(run, p.run) ? null : [api.editCorridor(roomRefOf(p.room), run)];
      },
      want: { rooms: [roomRefOf(p.room)] },
      says: (to, typed) => this.says(to, typed),
      ended: () => {
        this.snapper.dispose();
        this.guide?.dispose();
        ended();
      },
    });
  }

  move(px: Px, mods: Mods): void {
    this.last = { px, mods };
    const { frame } = this.p;
    const met = onPlane(this.d, px, this.c.at, col(frame, 2));
    if (!met) return;
    let to = toward(met, this.grab, 1);
    const point = this.guide?.typing ? null : this.snapper.at(to, mods);
    to = point?.at ?? to;
    if (this.guide) {
      const l = into(frame, to);
      const on = frameSurface(frame, l[2]);
      if (point) this.guide.show(on, [l[0], l[1]], this.sides);
      const uv = point ? null : this.guide.fit(on, [l[0], l[1]], this.sides, { snap: this.snapper.on(mods) });
      if (!point && !uv) return;
      if (uv) to = placed(frame, [uv[0], uv[1], l[2]]);
    }
    this.drag.to(into(frame, to));
  }
  key(e: KeyboardEvent): boolean {
    // A number is how far it goes, as for every handle; after Tab, the angle of a stretch.
    return this.guide?.key(e) || this.drag.key(e);
  }
  release(): void {
    void this.drag.release();
  }
  cancel(): void {
    this.drag.cancel();
  }

  /** The place for the amount typed: that far the way the pointer went. */
  private typedTo(to: api.Vec3, typed: number | null): api.Vec3 {
    const way = typed === null ? null : unit(sub(to, this.began));
    return way ? toward(this.began, way, typed!) : to;
  }
  private says(at: api.Vec3, typed: number | null): string {
    if (this.guide?.typing) return this.guide.says();
    const by = formatLength(long(sub(this.typedTo(at, typed), this.began)), this.d.ctx.units());
    return `${T.moved(by)}${this.guide ? `. ${TEXT.interior.sides.tabAngle}` : ''}`;
  }
}

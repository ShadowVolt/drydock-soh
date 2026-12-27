// SPDX-License-Identifier: MIT
// The ship as its crew have it, while the switch is on Crew: rooms faint (../look/glass-hull.ts), the ways they walk as lines, and everybody at their berth with a line to the
// station they are meant for, red where they can't get there. A click on a person shows their way and where it breaks. A click on a door or a lift changes what it is taken for
// (open, closed, locked; its stop), and the ways are asked for again. That is view state: nothing of it is written to the ship, and leaving Crew lets it go.
import * as api from '@drydock-soh/core/api';
import type { CrewAt, CrewNow, RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import type { DocumentHost } from '../../document';
import { VIEW_COLOURS } from '../../theme';
import { partHit } from '../../view/landing';
import { rowOf } from '../../view/part-rows';
import { bodyAt } from '../berth-marks';
import type { InteriorDeps, InteriorDrawing, Px } from '../deps';
import { INK, pxBetween } from '../draw';
import { Settled } from '../fields';
import { Follower } from '../follow';
import { outlineOf, recordOf } from '../hands/rooms-place';
import { JointMarks, type JointMark } from '../joint-marks';
import { Figure } from '../operator-figure';
import { doorName, routeWords } from '../route-panel';
import type { InteriorChange } from '../state';
import { objectName } from '../things/attach-tool';

/** One of the crew, as the view and the list have them. */
export interface CrewMember {
  readonly berth: number;
  /** The station they are meant for; null for none. */
  readonly station: number | null;
  readonly name: string;
  /** Why they can't get there, in the core's words; null when they can. */
  readonly why: string | null;
}
type Taken = Pick<api.DesignState, 'doorIs' | 'liftAt'>;

/** A click this near to somebody is on them. */
const REACH_PX = 14;
const P = api.PART_TYPES;
const NEXT = { open: 'closed', closed: 'locked', locked: 'open' } as const;
const mid = (b: { readonly min: api.Vec3; readonly max: api.Vec3 }): api.Vec3 => [(b.min[0] + b.max[0]) / 2, (b.min[1] + b.max[1]) / 2, (b.min[2] + b.max[2]) / 2];

export class CrewView implements InteriorDrawing {
  private readonly listeners = new Set<() => void>();
  private readonly follower: Follower<'crew'>;
  private readonly again: Settled;
  private readonly marks: JointMarks;
  private readonly figure: Figure;
  private readonly offJob: () => void;
  private now: CrewNow | null = null;
  private members: readonly CrewMember[] = [];
  private takenNow: Taken = {};
  private shownNow: number | null = null;
  /** The ship that what is taken for something is of. */
  private of: DocumentHost;

  constructor(protected readonly d: InteriorDeps) {
    this.of = d.host();
    this.marks = new JointMarks(d);
    this.figure = new Figure(d);
    this.follower = new Follower<'crew'>({
      host: () => d.host(),
      ask: () => (this.on ? { kind: 'crew', state: this.state } : null),
      got: (now) => {
        // Crew was left while it was on its way.
        if (!this.on) return;
        this.now = now;
        this.members = this.membersOf(now);
        if (!now.people.some((p) => p.berth === this.shownNow)) this.shownNow = null;
        this.tell();
      },
    });
    // It walks the whole ship, so it waits until the edits have stopped for a moment.
    this.again = new Settled(() => this.follower.changed());
    this.offJob = d.ctx.jobs.interior.onChange(() => this.turned());
    if (this.on) this.follower.changed();
  }

  /** Everybody, whoever can't get there first; nobody but in Crew. */
  get crew(): readonly CrewMember[] {
    return this.members;
  }
  /** Whether the ship has been asked about: before that nobody says that it has no crew. */
  get known(): boolean {
    return this.now !== null;
  }
  /** The doors and lifts as they are taken for in Crew. */
  get taken(): Taken {
    return this.takenNow;
  }
  /** Whose way shows, by their berth. */
  get shown(): number | null {
    return this.shownNow;
  }
  /** Calls `fn` when the crew, who is shown or what is taken for changed. */
  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }
  /** Shows the way of one of them, by their berth; null for nobody. */
  show(berth: number | null): void {
    if (berth === this.shownNow) return;
    this.shownNow = berth;
    this.tell();
  }
  /** Doors and lifts are as in the ship again. */
  reset(): void {
    this.take({});
  }

  /** Who or what a click at `px` is for while Crew is on: somebody by their berth, a door or a lift by its part. */
  private at(px: Px): { readonly berth: number } | { readonly door: number } | { readonly lift: number } | null {
    if (!this.on) return null;
    const v = this.d.ctx.view;
    const near = (this.now?.people ?? []).filter((p) => v.viewport.inFront(p.at)).map((p) => ({ p, far: pxBetween(px, v.viewport.project(p.at)) })).filter((x) => x.far <= REACH_PX).sort((a, b) => a.far - b.far)[0];
    if (near) return { berth: near.p.berth };
    const part = partHit(v.scene, v.viewport.ray(px as [number, number]), v.shown.snapSkip())?.part;
    const type = part === undefined ? undefined : rowOf(this.d.host().design, part)?.type;
    return part !== undefined && type === P.Door ? { door: part } : part !== undefined && type === P.Lift ? { lift: part } : null;
  }
  has(px: Px): boolean {
    return this.at(px) !== null;
  }
  /** A click in the view while Crew is on: true when it took it. */
  click(px: Px): boolean {
    const at = this.at(px);
    if (!at) return false;
    if ('berth' in at) this.show(at.berth === this.shownNow ? null : at.berth);
    else if ('door' in at) this.turnDoor(at.door);
    else this.turnLift(at.lift);
    return true;
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design')) {
      // What is gone is taken for nothing, and another ship has other doors, whatever numbers they have.
      const host = this.d.host();
      if (host !== this.of) {
        this.of = host;
        this.takenNow = {};
        this.shownNow = null;
      }
      const { design } = host;
      const still = <T>(of: Readonly<Record<number, T>> | undefined, type: number): Record<number, T> => Object.fromEntries(Object.entries(of ?? {}).filter(([id]) => rowOf(design, Number(id))?.type === type)) as Record<number, T>;
      const { doorIs, liftAt } = this.takenNow;
      if (doorIs || liftAt) this.takenNow = tidy(still(doorIs, P.Door), still(liftAt, P.Lift));
    }
    if (this.on && (what.has('design') || what.has('view'))) this.again.again();
    if (what.has('game') || (this.on && (what.has('view') || what.has('floor')))) this.draw();
  }
  dispose(): void {
    this.offJob();
    this.again.stop();
    this.follower.stop();
    this.marks.dispose();
    this.figure.dispose();
    this.listeners.clear();
  }

  private get on(): boolean {
    return this.d.ctx.jobs.interior.now === 'crew';
  }
  private get state(): api.DesignState {
    return { ...api.FLIGHT_STATE, ...this.takenNow };
  }
  private turned(): void {
    // The rooms' outlines come and go at once, whatever is known of the crew.
    this.draw();
    if (this.on) return this.follower.changed();
    if (!this.now && !Object.keys(this.takenNow).length) return;
    this.now = null;
    this.members = [];
    this.takenNow = {};
    this.shownNow = null;
    this.tell();
  }

  private turnDoor(id: number): void {
    const { [id]: was, ...rest } = this.takenNow.doorIs ?? {};
    const to = NEXT[was ?? 'open'];
    this.take(tidy(to === 'open' ? rest : { ...rest, [id]: to }, this.takenNow.liftAt));
  }
  /** From everywhere to its first stop, on to the last, and to everywhere again. */
  private turnLift(id: number): void {
    const { [id]: was, ...rest } = this.takenNow.liftAt ?? {};
    const stops = api.liftStops(this.d.host().design).filter((s) => s.liftId === id).map((s) => s.stop);
    const to = stops[was === undefined ? 0 : stops.indexOf(was) + 1];
    this.take(tidy(this.takenNow.doorIs, to === undefined ? rest : { ...rest, [id]: to }));
  }
  private take(taken: Taken): void {
    this.takenNow = taken;
    this.tell();
    this.follower.changed();
  }
  private tell(): void {
    this.draw();
    for (const fn of [...this.listeners]) fn();
  }

  private membersOf(now: CrewNow): readonly CrewMember[] {
    const { d } = this;
    const words = (p: CrewAt): string | null => {
      if (p.gets || !p.route) return null;
      const w = routeWords(p.route, { numbers: d.state.gameParts, name: (id) => doorName(d, id), locked: (id) => this.takenNow.doorIs?.[id] === 'locked' });
      return [w.says, ...w.notes.slice(0, 1)].join(' ');
    };
    return now.people
      .map((p): CrewMember => ({ berth: p.berth, station: p.station, name: objectName(d, p.berth), why: words(p) }))
      .sort((a, b) => Number(a.why === null) - Number(b.why === null) || a.name.localeCompare(b.name, undefined, { numeric: true }) || a.berth - b.berth);
  }

  private draw(): void {
    const { now, d } = this;
    const people = now?.people ?? [];
    const [first] = people;
    const marks: JointMark[] = (now?.ways ?? []).map(([a, b]) => ({ line: [a, b], colour: VIEW_COLOURS.doorHelper }));
    for (const p of people) {
      if (p.to && p.berth !== this.shownNow) marks.push({ line: [p.at, p.to], colour: p.gets ? INK.quiet : INK.wrong, dashed: true });
    }
    // Glass that lies flat can't be seen, and a click picks the room.
    if (this.on) marks.push(...(d.state.view?.rooms ?? []).filter((r) => d.state.atFloor(r.id) && !inHull(d, r.id)).flatMap((r) => outlineOf(d, r.id)).map((line): JointMark => ({ line, colour: VIEW_COLOURS.referenceFrame })));
    const p = people.find((x) => x.berth === this.shownNow);
    if (p) marks.push(...wayOf(p));
    marks.push(...this.takenMarks());
    this.marks.set(marks);
    if (!first) return this.figure.hide();
    const limbs = people.flatMap((x) => bodyAt(x.at, x.up, x.facing, x.lies, x.berth === this.shownNow ? INK.hot : x.gets ? INK.shape : INK.wrong));
    this.figure.show(limbs, [], INK.shape, d.ctx.view.viewport.feetPerPixelAt(first.at));
  }

  /** What each door and lift that was clicked is taken for, in words over it. */
  private takenMarks(): JointMark[] {
    const t = TEXT.interior.crewView;
    const { scene } = this.d.ctx.view;
    const at = (id: string, words: string): JointMark[] => {
      const b = scene.boxOf([Number(id)]);
      return b ? [{ words, at: mid(b) }] : [];
    };
    return [
      ...Object.entries(this.takenNow.doorIs ?? {}).flatMap(([id, is]) => at(id, t.door[is])),
      ...Object.entries(this.takenNow.liftAt ?? {}).flatMap(([id, stop]) => at(id, t.lift(stop))),
    ];
  }
}

/** Whether a room is the hull's own inside: the hull shows where it is. */
const inHull = (d: InteriorDeps, id: RoomId): boolean => recordOf(d, id)?.seen.kind === 'hull';

/** Without what is taken for nothing. */
function tidy(doorIs: Taken['doorIs'], liftAt: Taken['liftAt']): Taken {
  return { ...(doorIs && Object.keys(doorIs).length ? { doorIs } : {}), ...(liftAt && Object.keys(liftAt).length ? { liftAt } : {}) };
}

/** Somebody's way: its legs with a dot where they turn, as far as it goes, and the gap where it breaks. */
export function wayOf(p: Pick<CrewAt, 'at' | 'to' | 'route'>): JointMark[] {
  const r = p.route;
  if (!r) return p.to ? [{ line: [p.at, p.to], colour: VIEW_COLOURS.measure }] : [];
  const taken = r.walk.ok ? r.walk : r.withLifts?.ok ? r.withLifts : null;
  const legs = (taken ?? r.walk).legs;
  const broken = taken ? null : (r.withLifts?.failure ?? r.walk.failure);
  return [
    ...legs.map((l): JointMark => ({ line: [l.from, l.to], colour: VIEW_COLOURS.measure })),
    ...legs.slice(1).map((l): JointMark => ({ dot: l.from, colour: VIEW_COLOURS.measure })),
    ...(broken?.reason === 'separate-pieces' ? [{ line: [broken.gap.a, broken.gap.b], colour: INK.wrong, dashed: true } as const] : []),
    ...(!taken && !legs.length && p.to ? [{ line: [p.at, p.to], colour: INK.wrong, dashed: true } as const] : []),
  ];
}

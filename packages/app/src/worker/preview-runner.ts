// SPDX-License-Identifier: MIT
// The clock of Preview and the calls to the core, wherever they run: no worker API here and no page's. preview-worker.ts
// puts it in a worker, and preview-link.ts `inPage` in the page; neither changes a line of it, nor of who listens.
// The core's half is rust/src/preview (OUTLINE.md there).
import * as api from '@drydock-soh/core/api';
import { CoreLost, drop, op, questions, type PreviewBehaves, type PreviewChange, type PreviewChoices, type PreviewOrders, type PreviewUnitOrder, type PreviewEntered, type PreviewFrame, type PreviewGround, type PreviewHands, type PreviewKept, type PreviewModShip, type PreviewModWalk, type PreviewPerson, type PreviewPlace, type PreviewUndid } from '@drydock-soh/core-rs';
import { PREVIEW_CATCH_UP, PREVIEW_TICK_MS, type PreviewAsk, type PreviewEntry, type PreviewEstimateAnswer, type PreviewFightList, type PreviewGuns, type PreviewPose, type PreviewSays, type PreviewTargetPart, type PreviewWish } from '../shared/preview-protocol';
import type { ShipPicture } from '../shared/ship-picture';
import { TEXT } from '../shared/text';
import { shipPicture } from './ship-picture';

/** The core as the runner asks it: the ops `preview.*`. */
export interface PreviewCalls {
  enter(bytes: Uint8Array, companion: string, choices: PreviewChoices, entry: PreviewEntry, quality?: number): PreviewEntered;
  /** One of each array a tick; none at all gives the picture as it is. */
  step(run: number, held: Uint32Array, turn: Int32Array, look: Int32Array, does: PreviewWish['does'], hands: PreviewHands | null): PreviewFrame;
  files(m: Extract<PreviewAsk, { type: 'files' }>): void;
  choose(run: number, choices: PreviewChoices, again: boolean): PreviewFrame;
  ground(run: number, m: Extract<PreviewAsk, { type: 'ground' }>): PreviewGround;
  crew(run: number): { readonly now: number; readonly rows: readonly PreviewPerson[]; readonly undid: readonly PreviewUndid[]; readonly kept: readonly PreviewKept[] };
  orders(run: number): PreviewOrders;
  order(run: number, change: PreviewChange): PreviewOrders;
  units(run: number, who: readonly number[], order: PreviewUnitOrder): void;
  /** `refused`: words for the user, and then the target there was stays. `picture`: how it is drawn, whose arrays `transfer` lists. */
  target(run: number, bytes: Uint8Array, name: string, quality: number | null, place: PreviewPlace, behaves?: PreviewBehaves, ready?: boolean): PickedShip;
  /** Where the turrets of an enemy that `frame` turned stand. */
  poses?(frame: PreviewFrame): readonly PreviewPose[];
  changeTarget(run: number, does: 'place' | 'mend' | 'remove', place: PreviewPlace | null): PreviewFrame;
  guns(run: number, m: Extract<PreviewAsk, { type: 'guns' }>): PreviewGuns;
  fight(run: number): PreviewFightList;
  estimate(run: number, m: Extract<PreviewAsk, { type: 'estimate' }>): PreviewEstimateAnswer;
  /** Throws a SohError, with the ship as it was, for volumes that aren't of the ship that runs. */
  tune?(run: number, m: Extract<PreviewAsk, { type: 'tune' }>): PreviewFrame;
  /** The ship as mods see it. */
  modShip?(run: number): PreviewModShip;
  /** The triangles of its hull. */
  modHull?(run: number): Float32Array;
  /** API 1.3 static ship walk-geometry snapshot plus stock crew. */
  modWalk?(run: number): PreviewModWalk;
  leave(run: number): void;
}

/** What came of another ship as the target. */
export interface PickedShip {
  readonly refused: string | null;
  readonly frame: PreviewFrame;
  readonly picture: ShipPicture | null;
  readonly transfer: readonly ArrayBuffer[];
  readonly parts?: readonly PreviewTargetPart[];
}

/** A ship that can't be drawn can still be fired at: the run goes on without its picture. */
function drawn(design: api.Design, moving: boolean): { readonly picture: ShipPicture | null; readonly transfer: readonly ArrayBuffer[] } {
  try {
    return shipPicture(design, moving);
  } catch (e) {
    if (e instanceof CoreLost) throw e;
    console.error('The target could not be drawn', e);
    return { picture: null, transfer: [] };
  }
}

/** The design of the enemy that moves, kept for its turrets' poses (the run's copy shares its parts). */
let enemy: api.Design | null = null;
function keep(design: api.Design | null): void {
  if (enemy !== null) drop(enemy);
  enemy = design;
}

/** What names the parts of a target: from the design that is open and the notes inside its file. Without them a part goes by its number. */
function partsOf(design: api.Design, bytes: Uint8Array): readonly PreviewTargetPart[] {
  try {
    const end = op('inside.end', { head: bytes.subarray(0, 10) });
    const text = end === null ? null : op('inside.read', { tail: bytes.slice(end) }).text;
    const names: Readonly<Record<string, string>> = (text === null ? null : api.readCompanion(text).companion.names) ?? {};
    const t = questions.partTable({ design, companion: api.EMPTY_COMPANION });
    return Array.from(t.id, (id, i) => ({ id, typeName: api.partTypeName(t.type[i]!), group: t.group[i] ? t.groups[t.group[i]! - 1]! : '', name: names[String(id)] ?? null }));
  } catch (e) {
    if (e instanceof CoreLost) throw e;
    console.error("The target's parts could not be named", e);
    return [];
  }
}

/** So many fights the estimate simulates. */
const FIGHTS = 1_000;

/** A file that can't be the target is the user's to hear of, and the run goes on as it was. The core's sentence, without the name of the call it came from. */
function refusedTarget(run: number, name: string, e: unknown): PickedShip {
  if (!(e instanceof Error && e.name === 'SohError')) throw e;
  const t = TEXT.preview.fight.target;
  const why = e.message.replace(/^(loadDesign|preview\.target): /, '');
  const refused = why.includes('support buildings') ? t.building(name) : t.unreadable(name, `${why.charAt(0).toUpperCase()}${why.slice(1)}${/[.!?]$/.test(why) ? '' : '.'}`);
  return { refused, frame: op('preview.step', { run, held: new Uint32Array(0), turn: new Int32Array(0), look: new Int32Array(0), does: [], hands: null }), picture: null, transfer: [] };
}

/** The choices as the core reads them: it takes the five numbers of the views as a Float64Array and nothing else (rust: api/ops/preview.rs ChoicesIn), where the settings keep a plain list. */
const choicesIn = (c: PreviewChoices): PreviewChoices => ({ ...c, views: c.views ? (Float64Array.from(c.views) as unknown as PreviewChoices['views']) : null });

/** The calls to this thread's own core. */
export const coreCalls: PreviewCalls = {
  enter(bytes, companion, choices, entry, quality) {
    const design = api.loadDesign(bytes);
    try {
      return op('preview.enter', { on: { design, companion: api.readCompanion(companion).companion } as never, choices: choicesIn(choices), eye: entry.eye, toward: entry.toward, lookedAt: entry.lookedAt, aboard: entry.aboard, quality: quality ?? null });
    } finally {
      drop(design); // the run keeps what it needs of it
    }
  },
  step: (run, held, turn, look, does, hands) => op('preview.step', { run, held, turn, look, does, hands }),
  files: ({ pictures, fonts }) => {
    for (const { name, bytes } of pictures) op('files.file', { of: 'pictures', name, bytes });
    op('files.font', { name: 'panel', bytes: fonts.panel });
    op('files.font', { name: 'panelBold', bytes: fonts.panelBold });
  },
  choose(run, choices, again) {
    const frame = op('preview.choose', { run, choices: choicesIn(choices), again });
    // Another start took the enemy away.
    if (frame.fight?.left != null) keep(null);
    return frame;
  },
  ground: (run, { eye, have, most }) => op('preview.ground', { run, eye, have, most }),
  crew: (run) => op('preview.crew', { run }),
  orders: (run) => op('preview.orders', { run }),
  order: (run, change) => op('preview.order', { run, change }),
  units: (run, who, order) => void op('preview.units', { run, who, order }),
  target(run, bytes, name, quality, place, behaves, ready) {
    const moving = behaves !== undefined && behaves !== 'standsStill';
    let design: ReturnType<typeof api.loadDesign>;
    try {
      design = api.loadDesign(bytes);
    } catch (e) {
      return refusedTarget(run, name, e);
    }
    let kept = false;
    try {
      let answer: ReturnType<typeof op<'preview.target'>>;
      try {
        answer = op('preview.target', { run, on: design as never, name, quality, place, ...(behaves === undefined ? {} : { behaves }), ...(ready ? { ready } : {}) });
      } catch (e) {
        return refusedTarget(run, name, e); // the core puts the new one in last, so the old one stands
      }
      if (answer.refused !== null) return { ...answer, picture: null, transfer: [] };
      const picture = drawn(design, moving);
      kept = moving;
      keep(moving ? design : null);
      return { ...answer, ...picture, parts: partsOf(design, bytes) };
    } finally {
      if (!kept) drop(design); // the run keeps what it needs of it
    }
  },
  poses(frame) {
    const e = frame.fight?.enemy;
    if (!e || enemy === null) return [];
    const design = enemy;
    return [...e.turrets].flatMap((part, i) => {
      try {
        const { starts, matrices } = api.turretPose(design, part, { turn: e.aims[2 * i]!, tilt: e.aims[2 * i + 1]! });
        return [{ part, starts, matrices }];
      } catch (error) {
        if (!(error instanceof Error && error.name === 'SohError')) throw error;
        return []; // it stands as drawn
      }
    });
  },
  changeTarget(run, does, place) {
    const frame = op('preview.changeTarget', { run, does, place });
    if (does === 'remove') keep(null);
    return frame;
  },
  guns: (run, { quality, rounds, holdFire, skillMs }) => op('preview.guns', { run, quality, rounds: rounds && Uint32Array.from(rounds), holdFire, skillMs }),
  fight: (run) => op('preview.fight', { run }),
  estimate: (run, { quality, rounds, rangeM, speedMs }) => op('preview.estimate', { run, rangeM, speedMs, rounds, roundsQ: quality, seed: 1, fights: FIGHTS }),
  tune: (run, { volumes, quality }) => op('preview.tune', { run, volumes, quality }),
  modShip: (run) => op('preview.modShip', { run }),
  modHull: (run) => op('preview.modHull', { run }),
  modWalk: (run) => op('preview.modWalk', { run }),
  leave: (run) => {
    keep(null);
    op('preview.leave', { run });
  },
};

export interface PreviewRunnerOptions {
  readonly calls: PreviewCalls;
  /** The thread's clock, in ms (performance.now). Only differences are read. */
  now(): number;
  /** `transfer`: arrays of the message that go over whole, where there is another thread. */
  post(m: PreviewSays, transfer?: readonly ArrayBuffer[]): void;
}

/** So many of the last steps are looked at, and half of them must have dropped ticks, before the walk counts as slow: one stop of the page is not that. */
const LOOKED_AT = 30;

export class PreviewRunner {
  private run: number | null = null;
  /** The clock at the step before; null when it stands: at the start and after a pause. */
  private last: number | null = null;
  /** Time that has passed and is not yet a tick, in ms, under one tick. */
  private over = 0;
  /** What was pressed and turned in steps that made no tick (a screen faster than 100 pictures a second): the next tick has it. */
  private kept: PreviewWish = NOTHING;
  /** Whether each of the last steps dropped ticks, up to LOOKED_AT. */
  private dropped: boolean[] = [];
  private ended = false;

  constructor(private readonly o: PreviewRunnerOptions) {}

  handle(m: PreviewAsk): void {
    if (this.ended) return;
    try {
      this.handled(m);
    } catch (e) {
      this.ended = true;
      const text = (e instanceof Error ? e.message : String(e)) || 'unknown error';
      if (e instanceof CoreLost) return this.o.post({ type: 'lost', reason: text });
      this.end();
      this.o.post({ type: 'refused', text, fault: !(e instanceof Error && e.name === 'SohError') });
    }
  }

  private handled(m: PreviewAsk): void {
    switch (m.type) {
      case 'enter': {
        if (this.run !== null) throw new Error('a run is under way already');
        const entered = this.o.calls.enter(m.bytes, m.companion, m.choices, m.entry, m.quality);
        this.run = entered.run;
        this.o.post({ type: 'entered', entered });
        return;
      }
      case 'step': {
        const frame = this.step(this.running(), m.wish);
        this.frame('step', frame, this.slow());
        return;
      }
      case 'choose': {
        const frame = this.o.calls.choose(this.running(), m.choices, m.again ?? false);
        this.frame('choose', frame);
        return;
      }
      case 'ground':
        this.o.post({ type: 'ground', ask: m.ask, ground: this.o.calls.ground(this.running(), m) });
        return;
      case 'files':
        this.o.calls.files(m);
        return;
      case 'crew':
        this.o.post({ type: 'crew', ...this.o.calls.crew(this.running()) });
        return;
      case 'orders':
        this.o.post({ type: 'orders', orders: this.o.calls.orders(this.running()) });
        return;
      case 'order':
        this.o.post({ type: 'orders', orders: this.o.calls.order(this.running(), m.change) });
        return;
      case 'units':
        this.o.calls.units(this.running(), m.who, m.order);
        return;
      case 'target': {
        const { refused, frame, picture, transfer, parts } = this.o.calls.target(this.running(), m.bytes, m.name, m.quality, m.place, m.behaves, m.ready);
        this.last = null; // it took seconds, which the clock must not catch up
        this.frame('fight', frame, false, refused === null);
        this.o.post({ type: 'targeted', refused, picture, ...(parts ? { parts } : {}) }, transfer);
        return;
      }
      case 'changeTarget': {
        const frame = this.o.calls.changeTarget(this.running(), m.does, m.place);
        this.frame('fight', frame);
        return;
      }
      case 'guns':
        this.o.post({ type: 'guns', guns: this.o.calls.guns(this.running(), m) });
        return;
      case 'fight':
        this.o.post({ type: 'fight', fight: this.o.calls.fight(this.running()) });
        return;
      case 'estimate': {
        const from = this.o.now();
        this.o.post({ type: 'estimate', ...this.o.calls.estimate(this.running(), m), rangeM: m.rangeM });
        if (this.last !== null) this.last += this.o.now() - from; // the ship stood still for it: nothing to catch up, and no slow walk
        return;
      }
      case 'tune': {
        const from = this.o.now();
        const run = this.running();
        try {
          const frame = this.o.calls.tune!(run, m);
          this.frame('tune', frame);
        } catch (e) {
          if (!(e instanceof Error && e.name === 'SohError')) throw e;
          this.o.post({ type: 'notTuned', text: e.message });
        }
        if (this.last !== null) this.last += this.o.now() - from; // as for the estimate
        return;
      }
      case 'modShip':
        this.o.post({ type: 'modShip', ship: this.o.calls.modShip!(this.running()) });
        return;
      case 'modHull': {
        const xyz = this.o.calls.modHull!(this.running());
        this.o.post({ type: 'modHull', xyz }, [xyz.buffer as ArrayBuffer]); // copied out of the core's memory for this answer
        return;
      }
      case 'modWalk': {
        const walk = this.o.calls.modWalk!(this.running());
        const transfer = new Set<ArrayBuffer>();
        if (walk.floorVerts.buffer instanceof ArrayBuffer) transfer.add(walk.floorVerts.buffer);
        if (walk.barrierVerts.buffer instanceof ArrayBuffer) transfer.add(walk.barrierVerts.buffer);
        this.o.post({ type: 'modWalk', walk }, [...transfer]);
        return;
      }
      case 'pause':
        this.last = null;
        this.over = 0;
        this.kept = NOTHING;
        this.dropped = [];
        return;
      case 'leave':
        this.ended = true;
        this.end();
        return;
    }
  }

  private frame(to: 'step' | 'choose' | 'fight' | 'tune', frame: PreviewFrame, slow = false, another = false): void {
    const poses = this.o.calls.poses?.(frame);
    this.o.post({ type: 'frame', to, frame, over: this.over, slow, ...(another ? { another } : {}), ...(poses?.length ? { poses } : {}) });
  }

  private running(): number {
    if (this.run === null) throw new Error('no run is under way');
    return this.run;
  }

  /** The ticks due now, each with the keys held; the first has what was pressed. */
  private step(run: number, wish: PreviewWish): PreviewFrame {
    const { ticks, share } = this.due();
    const w = joined(this.kept, wish);
    if (ticks === 0) {
      this.kept = w;
      return this.o.calls.step(run, new Uint32Array(0), new Int32Array(0), new Int32Array(0), [], null);
    }
    const turn = spread(w.turn, ticks, wish.turn === 0 ? 1 : share);
    const look = spread(w.look, ticks, wish.look === 0 ? 1 : share);
    this.kept = { ...NOTHING, turn: w.turn - turn.given, look: w.look - look.given };
    return this.o.calls.step(run, new Uint32Array(ticks).fill(w.held), turn.ticks, look.ticks, w.does, w.hands ?? null);
  }

  /** How many ticks have come due since the step before, and how much of the time that has passed is theirs: the rest belongs to the next. */
  private due(): { ticks: number; share: number } {
    const now = this.o.now();
    const since = this.last === null ? 0 : Math.max(0, now - this.last);
    this.last = now;
    const time = this.over + since;
    const ticks = Math.floor(time / PREVIEW_TICK_MS);
    this.over = time - ticks * PREVIEW_TICK_MS;
    this.dropped = [...this.dropped, ticks > PREVIEW_CATCH_UP].slice(-LOOKED_AT);
    const all = ticks > PREVIEW_CATCH_UP || time <= 0;
    return { ticks: Math.min(ticks, PREVIEW_CATCH_UP), share: all ? 1 : (ticks * PREVIEW_TICK_MS) / time };
  }

  private slow(): boolean {
    return this.dropped.length === LOOKED_AT && this.dropped.filter(Boolean).length * 2 >= LOOKED_AT;
  }

  /** Lets go of the run in the core. A core that fails at it has nothing left to let go of. */
  private end(): void {
    const run = this.run;
    this.run = null;
    if (run === null) return;
    try {
      this.o.calls.leave(run);
    } catch (e) {
      console.warn('a run could not be let go of', e);
    }
  }
}

/** The most a tick turns by itself, in the mouse's unit: 10.8 degrees in the game (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:9761-9810), and a little less here. */
const TURNS_IN_A_TICK = 3_000;

/**
 * The mouse's way over the ticks it was made in. Pictures and ticks don't keep step (at 60 pictures a second a step has one tick or two), so a turn given whole to each
 * step's first tick would go by jerks: each tick has its share, and what belongs to the tick not yet due waits for it. A flick, more than the ticks can turn, goes whole
 * to the first, and the core spreads it over the next ones as the game does: there a new turn takes the place of what is left of the last, and 0 is no new turn.
 */
function spread(way: number, ticks: number, share: number): { readonly ticks: Int32Array; readonly given: number } {
  const out = new Int32Array(ticks);
  if (Math.abs(way) > TURNS_IN_A_TICK * ticks) {
    out[0] = way;
    return { ticks: out, given: way };
  }
  const given = Math.round(way * share) | 0;
  for (let i = 0; i < ticks; i++) out[i] = Math.round((given * (i + 1)) / ticks) - Math.round((given * i) / ticks);
  return { ticks: out, given };
}

const NOTHING: PreviewWish = Object.freeze({ held: 0, turn: 0, look: 0, does: Object.freeze([]) });

/** Two wishes as one: what either held, both turns, and the presses in their order. */
function joined(a: PreviewWish, b: PreviewWish): PreviewWish {
  if (a === NOTHING) return b;
  return { held: a.held | b.held, turn: a.turn + b.turn, look: a.look + b.look, does: [...a.does, ...b.does], hands: bothHands(a.hands, b.hands) };
}

/** All of both: what either held, the mouse's whole way, the clicks and keys in their order, and what the command seat is to become, the later one where both say. */
function bothHands(a: PreviewHands | null | undefined, b: PreviewHands | null | undefined): PreviewHands | null {
  if (!a || !b) return b ?? a ?? null;
  const becomes = b.becomes ?? a.becomes;
  return { ...(becomes ? { becomes } : {}), steer: a.steer | b.steer, stick: [a.stick[0] + b.stick[0], a.stick[1] + b.stick[1]], clicks: [...a.clicks, ...b.clicks], keys: [...a.keys, ...b.keys], fire: (a.fire ?? false) || (b.fire ?? false) };
}

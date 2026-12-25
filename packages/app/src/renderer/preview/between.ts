// SPDX-License-Identifier: MIT
// The camera between the ticks. The ship runs in ticks of 10 ms and the screen in pictures of its own, so a picture is drawn a
// little behind the newest tick, between the two around it. Also the one place where the core's matrices are turned for three.js.
//
// **Once the ship flies, two frames move against each other.** One aboard is mixed in the ship's frame, one outside in the world's, and only then brought into the frame of the ship as it lies in this picture (`lies`):
// so neither shakes against what they stand on, however fast the ship goes or turns. Places of the world stay doubles here.
//
// The right answer: by hand, a turn and a walk along a corridor with no judder at 60 and at 144 pictures a second.
import * as THREE from 'three';
import type { PreviewFlying, PreviewFrame } from '@drydock-soh/core-rs';
import { PREVIEW_TICK_MS } from '../../shared/preview-protocol';

/** Where a picture is taken from, for Viewport.setEye. */
export interface PlacedEye {
  /** From the eye's frame to the ship's: x right, y up, looking along -z. */
  readonly at: THREE.Matrix4;
  /** What is nearer than this isn't drawn, in feet. */
  readonly near: number;
}

/**
 * A matrix of the core's as three.js has it. The core's are row by row with the place at [3], [7] and [11] (shared/preview-protocol.ts);
 * `Matrix4.set` takes its numbers in that order and keeps them column by column. Every matrix of a frame goes through here.
 */
export function threeOf(m: ArrayLike<number>): THREE.Matrix4 {
  return new THREE.Matrix4().set(m[0]!, m[1]!, m[2]!, m[3]!, m[4]!, m[5]!, m[6]!, m[7]!, m[8]!, m[9]!, m[10]!, m[11]!, m[12]!, m[13]!, m[14]!, m[15]!);
}

/** A frame's camera, `camera` or `cameraBefore`: 16 numbers and the near plane. */
export const eyeOfFrame = (a: Float64Array): PlacedEye => ({ at: threeOf(a), near: a[16]! });

/** How the ship lies at one moment: from its frame to the world's. */
export interface Lies {
  readonly place: THREE.Vector3;
  readonly turn: THREE.Quaternion;
}

/** `PreviewFlying.ship`, `shipBefore` or `PreviewPeople.ship`. */
export function liesOf(m: ArrayLike<number>): Lies {
  const l = { place: new THREE.Vector3(), turn: new THREE.Quaternion() };
  threeOf(m).decompose(l.place, l.turn, new THREE.Vector3());
  return l;
}

/** Between two moments, `share` from 0 to 1. */
export function liesBetween(a: Lies, b: Lies, share: number): Lies {
  return { place: a.place.clone().lerp(b.place, share), turn: a.turn.clone().slerp(b.turn, share) };
}

export const matrixOf = (l: Lies): THREE.Matrix4 => new THREE.Matrix4().compose(l.place, l.turn, ONE);

/** A place or a body in the ship's frame as it lay at `said`, in its frame as it lies at `shown`, for what stands in the world. */
export function broughtOver(at: THREE.Matrix4, said: Lies, shown: Lies): THREE.Matrix4 {
  return matrixOf(shown).invert().multiply(matrixOf(said)).multiply(at);
}

/** What of `frame.flying` a picture mixes besides the ship's way: how fast it goes, and what shows that. */
export type Goes = Pick<PreviewFlying, 'specks' | 'tunnel' | 'tunnelTurn' | 'trail'> & { /** ft/s, in the ship's frame. */ readonly speed: THREE.Vector3 };
const goesOf = (f: PreviewFlying): Goes => ({ specks: f.specks, tunnel: f.tunnel, tunnelTurn: f.tunnelTurn, trail: f.trail, speed: new THREE.Vector3(f.speed[0], f.speed[1], f.speed[2]) });

/** One place on the way: the eye at the ship's time `now`, in ms. */
interface Place {
  readonly now: number;
  /** In the world's frame for one who stands `outside`, else in the ship's. */
  readonly pos: THREE.Vector3;
  readonly turn: THREE.Quaternion;
  readonly outside: boolean;
  /** How the ship lay then. */
  readonly lies: Lies;
  readonly goes: Goes;
  readonly near: number;
  /** The ground's height then: it is the ground that moves when the ship goes up or down on its gear, and one who stands on it goes with it. */
  readonly ground: number | null;
}

/** At rest farther than this, in feet, from where it was a frame before, the ship didn't fly there. */
const PUT_FT = 100;

/**
 * Tells a ship that was put somewhere from one that flew there: at another start, at the same start again, which sends no new world, and out in open space for a fight (`PreviewFight.cleared`). Whoever keeps something of its way has one of these.
 */
export class PutElsewhere {
  private place: THREE.Vector3 | null = null;
  private cleared: number | null = null;

  /** Once for each frame: whether nothing lies between it and the frame before. */
  take(frame: PreviewFrame): boolean {
    const { ship, shipBefore } = frame.flying;
    const place = new THREE.Vector3(ship[3]!, ship[7]!, ship[11]!);
    const rests = place.equals(new THREE.Vector3(shipBefore[3]!, shipBefore[7]!, shipBefore[11]!));
    const far = this.place !== null && this.place.distanceTo(place) > PUT_FT;
    this.place = place;
    const was = this.cleared;
    if (frame.fight) this.cleared = frame.fight.cleared;
    return Boolean(frame.world) || (this.cleared !== null && this.cleared !== was) || (rests && far);
  }
}

/** Faster than this nobody moves by themselves, in feet a second. An eye that did, and stands still where it came to, was put there: a lift, or back aboard. */
const PUT_FT_S = 100;
/** How fast the picture catches up with the ship again after answers that came late: what is over falls to a third in this time, in ms. */
const CATCH_UP_MS = 500;
/** A clock that jumped by this much, in ms, has dropped ticks (PREVIEW_CATCH_UP): it drops whole ones, of 10 ms. */
const DROPPED_MS = 5;

/** Both cameras of a frame are in the ship's frame as it lies at the frame's end, `said`. */
const placeOf = (a: Float64Array, now: number, frame: PreviewFrame, lies: Lies, said: Lies): Place => {
  const outside = frame.parent === 'world';
  const p: Place = { now, pos: new THREE.Vector3(), turn: new THREE.Quaternion(), outside, lies, goes: goesOf(frame.flying), near: a[16]!, ground: frame.ground };
  const at = eyeOfFrame(a).at;
  (outside ? at.premultiply(matrixOf(said)) : at).decompose(p.pos, p.turn, new THREE.Vector3());
  return p;
};
/** The same place in the other frame, by how the ship lay then. */
const changed = (p: Place): Place => {
  const { place, turn } = p.lies;
  const back = turn.clone().invert();
  return p.outside
    ? { ...p, outside: false, pos: p.pos.clone().sub(place).applyQuaternion(back), turn: back.multiply(p.turn) }
    : { ...p, outside: true, pos: p.pos.clone().applyQuaternion(turn).add(place), turn: turn.clone().multiply(p.turn) };
};
const same = (a: Float64Array, b: Float64Array): boolean => a.every((x, i) => x === b[i]);

/**
 * Two clocks: the page's, and the ship's, which goes with it but starts elsewhere and drops time when the page was held up. A picture is of
 * one moment of the ship's time, `behind` the one it has now, and that moment goes on as evenly as the pictures come. All of the evenness is
 * in how the two numbers below are taken: neither may shake from picture to picture, and neither follows a single late answer for long.
 */
export class Between {
  /** Oldest first. The first is at or before the moment drawn last. Two of the same time are a jump: nothing lies between them. */
  private way: Place[] = [];
  private readonly elsewhere = new PutElsewhere();
  /** The page's clock when the ship's stood at 0; null before the first frame. */
  private zero: number | null = null;
  /** When the newest frame was asked for. */
  private asked = 0;
  /** The age of the frames: how long before a picture the newest one it has was asked for, in ms. */
  private age = 0;
  /** The moment drawn last, in the ship's time, and the page's time then. */
  private drawn = -Infinity;
  private drawnAt: number | null = null;
  private groundThen: number | null = null;
  private liesThen: Lies = { place: new THREE.Vector3(), turn: new THREE.Quaternion() };
  private goesThen: Goes = { specks: 0, tunnel: 0, tunnelTurn: 0, trail: false, speed: new THREE.Vector3() };

  /**
   * A step's frame, asked for at `askedAt` (performance.now): the ship's time was `frame.now + over` then. It gives two places on the way,
   * at `now - 10` and at `now`; a step of several ticks gives only its last two, and the way between is straight.
   * Where `camera` and `cameraBefore` are the same after a move (a lift), nothing is drawn between that and what came before.
   */
  take(frame: PreviewFrame, over: number, askedAt: number): void {
    this.asked = askedAt;
    // The runner reads its clock a little after the asking, never before: so each frame puts the zero too early by its message's way, and the
    // latest of them is the nearest. Only a clock that dropped time moves it by more, and then the old age says nothing of the new frames.
    const zero = askedAt - (frame.now + over);
    if (this.zero !== null && zero - this.zero > DROPPED_MS) this.age = 0;
    this.zero = this.zero === null ? zero : Math.max(this.zero, zero);

    // Put elsewhere: nothing lies between that and where the ship was.
    if (this.elsewhere.take(frame)) this.way = [];
    const last = this.way.at(-1);
    if (last && frame.now <= last.now) return; // no tick in it: a screen faster than the ship
    const lies = liesOf(frame.flying.ship);
    const to = placeOf(frame.camera, frame.now, frame, lies, lies);
    const from = placeOf(frame.cameraBefore, frame.now - PREVIEW_TICK_MS, frame, liesOf(frame.flying.shipBefore), lies);
    if (last) {
      const far = from.pos.distanceTo((last.outside === from.outside ? last : changed(last)).pos);
      const time = from.now - last.now;
      // The same moment twice with the eye elsewhere is a jump as it stands. One of several ticks needs the older place held until then.
      if (time > 0 && same(frame.camera, frame.cameraBefore) && far > (PUT_FT_S * (time + PREVIEW_TICK_MS)) / 1000) this.way.push({ ...last, lies: from.lies, goes: from.goes, now: from.now });
      if (time >= 0) this.way.push(from);
    } else this.way.push(from);
    this.way.push(to);
  }

  /** The ship was put at another start, by a choice that is no step on the way: what is drawn from here on is where it is now. */
  put(frame: PreviewFrame): void {
    if (this.zero === null) return;
    const lies = liesOf(frame.flying.ship);
    this.way = [placeOf(frame.camera, frame.now, frame, lies, lies)];
  }

  /**
   * The eye for a picture drawn at `t` (the picture's own time, on performance.now's clock), or null before the first frame. The time drawn is the ship's time at `t`
   * less a tick and less the age of the frames as they come, which is about one picture with a worker and nothing in the page: measured here, never told.
   */
  at(t: number): PlacedEye | null {
    const newest = this.way.at(-1);
    if (!newest || this.zero === null) return null;
    // Up at once, or there would be nothing to draw; down slowly, so that one late answer is one held picture and then a way made up unseen.
    const age = Math.max(0, t - this.asked);
    const since = this.drawnAt === null ? 0 : Math.max(0, t - this.drawnAt);
    this.age = age >= this.age ? age : age + (this.age - age) * Math.exp(-since / CATCH_UP_MS);
    this.drawnAt = t;
    const moment = t - this.zero - PREVIEW_TICK_MS - this.age;
    this.drawn = Math.min(newest.now, Math.max(this.drawn, moment, this.way[0]!.now)); // never back, and never past what is known
    return this.eyeAt(this.drawn);
  }

  /** The ground's height in the picture `at` gave last; null where there is none. */
  get ground(): number | null {
    return this.groundThen;
  }

  /** The ship's time in the picture `at` gave last, in ms: what people are drawn at (people-between.ts). */
  get moment(): number {
    return this.drawn;
  }

  /** How the ship lies in the picture `at` gave last. */
  get lies(): Lies {
    return this.liesThen;
  }

  /** How it goes in that picture. */
  get goes(): Goes {
    return this.goesThen;
  }

  /** Forgets the way so far: after a pause. */
  clear(): void {
    this.way = [];
    this.zero = null;
    this.age = 0;
    this.drawn = -Infinity;
    this.drawnAt = null;
  }

  private eyeAt(now: number): PlacedEye {
    // The last place at or before the moment, so of two at the same time the later one.
    while (this.way.length > 1 && this.way[1]!.now <= now) this.way.shift();
    const a = this.way[0]!;
    const next = this.way[1];
    const b = next && next.outside !== a.outside ? changed(next) : next; // on the way in or out
    const f = b ? Math.max(0, (now - a.now) / (b.now - a.now)) : 0;
    const pos = a.pos.clone();
    const turn = a.turn.clone();
    if (b && f > 0) {
      pos.lerp(b.pos, f);
      turn.slerp(b.turn, f);
    }
    this.liesThen = b && f > 0 ? liesBetween(a.lies, b.lies, f) : a.lies;
    this.goesThen = b && f > 0 ? goesBetween(a.goes, b.goes, f) : a.goes;
    this.groundThen = b && a.ground !== null && b.ground !== null ? a.ground + (b.ground - a.ground) * f : a.ground;
    // The near plane lies at the eyes with the camera behind it, so the two go together (preview/camera.rs).
    const at = new THREE.Matrix4().compose(pos, turn, ONE);
    if (a.outside) at.premultiply(matrixOf(this.liesThen).invert());
    return { at, near: b ? a.near + (b.near - a.near) * f : a.near };
  }
}

const ONE = new THREE.Vector3(1, 1, 1);

function goesBetween(a: Goes, b: Goes, f: number): Goes {
  // The turn starts over at a whole one: the shorter way round.
  const by = b.tunnelTurn - a.tunnelTurn;
  const turn = by - 2 * Math.PI * Math.round(by / (2 * Math.PI));
  return { specks: b.specks, trail: b.trail, tunnel: a.tunnel + (b.tunnel - a.tunnel) * f, tunnelTurn: a.tunnelTurn + turn * f, speed: a.speed.clone().lerp(b.speed, f) };
}

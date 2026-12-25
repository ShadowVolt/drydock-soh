// SPDX-License-Identifier: MIT
// Walk and fly navigation, as Blender's Walk Navigation: from where the view's eye is, the mouse looks around and the
// walk keys move the camera: W and S along the way it looks, A and D to the sides, E and Q straight up and down, Shift
// held three times faster. No collision: the camera goes through walls. Pure: the page's camera moves
// (view/camera-moves.ts) feed it the mouse, the keys held and the time, and draw its pose.
//
// With bounds it is a person in a room: the eye stays level over the floor, W goes where they face and never up, and the bounds say
// where the feet may be.
//
// Prior art: Blender's Walk Navigation (WASD, Q and E, Shift to speed up, mouse look under pointer lock, a click to
// confirm and Esc or a right click to cancel); Unreal's editor camera (right button held plus WASD) for the speed and
// turn rate.
import type * as api from '@drydock-soh/core/api';
import { actionFor, type ActionId, type Binding } from '../../shared/keys';
import { eyeOf, intoUp, outOfUp, type Orbit } from './camera-math';
import { STAND_TARGET_FT } from './stand-here';

/** What a held walk key does. */
export type WalkMove = 'forward' | 'back' | 'left' | 'right' | 'up' | 'down' | 'fast';

const MOVES: Readonly<Partial<Record<ActionId, WalkMove>>> = {
  'walk.forward': 'forward',
  'walk.back': 'back',
  'walk.left': 'left',
  'walk.right': 'right',
  'walk.up': 'up',
  'walk.down': 'down',
  'walk.fast': 'fast',
};

/** The move a key held during a walk makes, read from the walk rows of `keymap` (any modifier held); null for none. */
export function heldOf(e: { code: string; ctrl: boolean; shift: boolean; alt: boolean }, keymap: readonly Binding[]): WalkMove | null {
  const a = actionFor(e, ['walk'], keymap);
  return a === null ? null : (MOVES[a] ?? null);
}

const DEG = Math.PI / 180;
/** The pitch is held within ±89°, so up and down never flip. */
const PITCH_MAX = 89 * DEG;
const FAST = 3;

/** Where a person in a room can go. */
export interface WalkBounds {
  /** Where the feet may go from `from`; the nearest allowed spot along the walls when `to` isn't. */
  step(from: api.Vec3, to: api.Vec3): api.Vec3;
  /** What is up for feet at a place; left out or undefined, what was up before. */
  upAt?(feet: api.Vec3): api.Vec3 | undefined;
}
export interface WalkOptions {
  readonly speedFtS?: number;
  readonly turnDegPx?: number;
  /** Left out, the camera goes anywhere. `eyeFt`: how far over the feet the eye is. */
  readonly within?: { readonly bounds: WalkBounds; readonly eyeFt: number };
}

/** One walk: the start (cancel gives it back), the eye, and where it looks. */
export class WalkSession {
  private eye: [number, number, number];
  private yaw: number;
  private pitch: number;
  private readonly speed: number;
  private readonly turn: number;

  private readonly within: WalkOptions['within'];
  /** What is up; undefined: the ship's up. */
  private up: api.Vec3 | undefined;

  constructor(
    private readonly start: Orbit,
    o: WalkOptions,
  ) {
    this.within = o.within;
    this.up = start.up;
    const e = eyeOf(start);
    this.eye = [e[0], e[1], e[2]];
    this.yaw = start.yaw;
    this.pitch = Math.max(-PITCH_MAX, Math.min(PITCH_MAX, start.pitch));
    this.speed = o.speedFtS ?? 10;
    this.turn = (o.turnDegPx ?? 0.15) * DEG;
  }

  /** The way the camera looks, a unit vector: the orbit's eye is target + distance·(sin yaw·cos p, cos yaw·cos p, sin p). */
  private dir(): api.Vec3 {
    const cp = Math.cos(this.pitch);
    return outOfUp(this.up, [-Math.sin(this.yaw) * cp, -Math.cos(this.yaw) * cp, -Math.sin(this.pitch)]);
  }

  /** The mouse moved by `dxPx`, `dyPx`: right turns right, down looks down; the pitch is held within ±89°. */
  look(dxPx: number, dyPx: number): void {
    if (!Number.isFinite(dxPx) || !Number.isFinite(dyPx)) return;
    this.yaw += dxPx * this.turn;
    this.pitch = Math.max(-PITCH_MAX, Math.min(PITCH_MAX, this.pitch + dyPx * this.turn));
  }

  /** `dtS` seconds with the keys of `held` down: 10 ft/s along the look, to the side, or up and down; three times with fast. With bounds up and down do nothing. */
  tick(dtS: number, held: ReadonlySet<WalkMove>): void {
    if (!(dtS > 0) || !Number.isFinite(dtS)) return;
    const f = this.dir();
    const right = outOfUp(this.up, [-Math.cos(this.yaw), Math.sin(this.yaw), 0]);
    const over = this.up ?? [0, 0, 1];
    const way = (a: WalkMove, b: WalkMove): number => (held.has(a) ? 1 : 0) - (held.has(b) ? 1 : 0);
    const [fw, side, up] = [way('forward', 'back'), way('right', 'left'), way('up', 'down')];
    const step = dtS * this.speed * (held.has('fast') ? FAST : 1);
    if (this.within) {
      // Aslant is no faster than straight on.
      const k = fw && side ? step * Math.SQRT1_2 : step;
      return this.stride(fw * k, side * k);
    }
    for (let i = 0; i < 3; i++) this.eye[i] = this.eye[i]! + step * (fw * f[i]! + side * right[i]! + up * over[i]!);
  }

  /** A person's step within the bounds: so many feet the way they face, and to their right. The eye stays as high over the feet as it is. Without bounds it does nothing. */
  stride(forwardFt: number, rightFt: number): void {
    const { within, eye } = this;
    if (!within || (forwardFt === 0 && rightFt === 0)) return;
    const [sin, cos] = [Math.sin(this.yaw), Math.cos(this.yaw)];
    const by = outOfUp(this.up, [-sin * forwardFt - cos * rightFt, -cos * forwardFt + sin * rightFt, 0]);
    const over = this.up ?? [0, 0, 1];
    const feet: api.Vec3 = [eye[0] - over[0] * within.eyeFt, eye[1] - over[1] * within.eyeFt, eye[2] - over[2] * within.eyeFt];
    const at = within.bounds.step(feet, [feet[0] + by[0], feet[1] + by[1], feet[2] + by[2]]);
    const up = within.bounds.upAt?.(at);
    if (up) this.lean(up);
    const now = this.up ?? [0, 0, 1];
    this.eye = [at[0] + now[0] * within.eyeFt, at[1] + now[1] * within.eyeFt, at[2] + now[2] * within.eyeFt];
  }

  /** Another up than before: who walks round the inside of a cylinder goes on ahead, looking as far up or down as they did. */
  private lean(up: api.Vec3): void {
    const was = this.up ?? [0, 0, 1];
    const c = was[0] * up[0] + was[1] * up[1] + was[2] * up[2];
    if (c > 1 - 1e-9) return;
    const v = outOfUp(this.up, [-Math.sin(this.yaw), -Math.cos(this.yaw), 0]);
    // The turn that takes the one up to the other takes the way ahead along; over the pole there is none, and the way stays.
    const n: api.Vec3 = [was[1] * up[2] - was[2] * up[1], was[2] * up[0] - was[0] * up[2], was[0] * up[1] - was[1] * up[0]];
    const k = c > -1 + 1e-6 ? (n[0] * v[0] + n[1] * v[1] + n[2] * v[2]) / (1 + c) : 0;
    const w: api.Vec3 = k === 0 && c <= -1 + 1e-6 ? v : [v[0] * c + n[1] * v[2] - n[2] * v[1] + n[0] * k, v[1] * c + n[2] * v[0] - n[0] * v[2] + n[1] * k, v[2] * c + n[0] * v[1] - n[1] * v[0] + n[2] * k];
    this.up = up;
    const [x, y] = intoUp(up, w);
    this.yaw = Math.atan2(-x, -y);
  }

  /** The camera now: at the eye, the orbit target 3 ft ahead, in perspective. */
  get pose(): Orbit {
    const f = this.dir();
    const t = STAND_TARGET_FT;
    return { target: [this.eye[0] + f[0] * t, this.eye[1] + f[1] * t, this.eye[2] + f[2] * t], distance: t, yaw: this.yaw, pitch: this.pitch, ortho: false, ...(this.up ? { up: this.up } : {}) };
  }

  /** Ends the walk where it is. */
  keep(): Orbit {
    return this.pose;
  }

  /** Ends the walk: the camera as it was at the start. */
  cancel(): Orbit {
    return this.start;
  }
}

// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// What moves of a target with a crew (core-rs/rust/src/preview/VESSEL.md, job C5): where it is between two ticks, its turrets, gear, lamps, and its engines' glow and trail. The frames have it in `PreviewFight.enemy`; its faces are
// other-ship.ts's, and fight-view.ts draws them where this says. For a target that stands still none of this does anything.
//
// **Time.** As the user's own ship (between.ts): a frame has where it was a tick before and where it is, and a picture is drawn between the two round its moment. All of it is kept in the world's frame.
import * as THREE from 'three';
import type { PreviewFrame, PreviewShows } from '@drydock-soh/core-rs';
import type { PreviewPose } from '../../shared/preview-protocol';
import type { PictureMoves, ShipPicture } from '../../shared/ship-picture';
import { liesBetween, liesOf, type Lies } from './between';
import { Trail } from './flying-path';
import type { OtherShip } from './other-ship';

/** As the user's own (stations-view.ts): a strobe is lit for so long of each second. */
const STROBE_MS = 83;
/** A tick of the ship, ms (shared/preview-protocol.ts PREVIEW_TICK_MS). */
const TICK_MS = 10;
/** Farther than this at once, with no way between, it was put there. */
const PUT_FT = 100;

/** How the fight draws what glows: a sprite and a strip by the file of its picture, at places in the frame of the user's ship. */
export interface Paints {
  sprite(file: string, at: THREE.Vector3, size: number, color: readonly number[]): void;
  strip(file: string, from: THREE.Vector3, to: THREE.Vector3, wide: readonly [number, number], run: readonly [number, number], color: readonly number[]): void;
}

/** Whether the core says that its cloak hides the target, in a frame or in the panel's report. */
export const isHidden = (of: object | null | undefined): boolean => !!of && 'hidden' in of && of.hidden === true;

export class EnemyView {
  /** Where it was, oldest first; empty for a target that stands still. */
  private way: { readonly now: number; readonly lies: Lies }[] = [];
  /** Kept from the frames, as the drawing comes after the first of them. */
  private readonly turrets = new Map<number, PreviewPose>();
  private readonly gear = new Map<number, number>();
  private shows: PreviewShows | null = null;
  private trails = false;
  /** Its cloak hides it from the user's ship, by the newest frame: nothing of it is drawn. */
  hidden = false;
  private trail: Trail | null = null;
  private moves: PictureMoves | null = null;
  private other: OtherShip | null = null;

  /** Another drawing of the target, or none. */
  dress(other: OtherShip | null, picture: ShipPicture | null): void {
    this.other = other;
    this.moves = (other && picture?.moves) || null;
    const t = this.moves?.trail;
    this.trail = t ? new Trail(t.glow.map((g) => ({ at: g.at, size: g.size })), t.color, t) : null;
    for (const p of this.turrets.values()) other?.pose(p);
    for (const [part, state] of this.gear) other?.lower(part, state);
  }

  /** The turrets that turned in the frame that is about to be followed. */
  pose(poses: readonly PreviewPose[]): void {
    for (const p of poses) {
      this.turrets.set(p.part, p);
      this.other?.pose(p);
    }
  }

  /** Each frame that has a part of the fight. */
  take(frame: PreviewFrame): void {
    const e = frame.fight?.enemy;
    this.hidden = isHidden(e);
    if (!e) {
      this.way = [];
      return;
    }
    e.gear.forEach((part, i) => {
      this.gear.set(part, e.gearStates[i]!);
      this.other?.lower(part, e.gearStates[i]!);
    });
    if (e.shows) this.shows = e.shows;
    this.trails = e.flying.trail;

    const lies = liesOf(e.flying.ship);
    const before = liesOf(e.flying.shipBefore);
    const last = this.way.at(-1);
    // Put somewhere else, by the user or by another start: nothing lies between.
    if (last && before.place.equals(lies.place) && last.lies.place.distanceTo(lies.place) > PUT_FT) {
      this.way = [];
      this.trail?.clear();
    }
    const newest = this.way.at(-1);
    if (newest && frame.now <= newest.now) this.way.pop();
    else if (!newest) this.way.push({ now: frame.now - TICK_MS, lies: before });
    else if (frame.now - TICK_MS >= newest.now) this.way.push({ now: frame.now - TICK_MS, lies: before });
    this.way.push({ now: frame.now, lies });
  }

  /** How it lies at `moment`, the ship's time in ms; null for a target that stands still. */
  lies(moment: number): Lies | null {
    // Two are kept at or before the moment's place, so that a picture a little earlier still has its way.
    while (this.way.length > 2 && this.way[1]!.now <= moment) this.way.shift();
    const [a, b] = this.way;
    if (!a) return null;
    if (!b || moment <= a.now) return a.lies;
    return moment >= b.now ? b.lies : liesBetween(a.lies, b.lies, (moment - a.now) / (b.now - a.now));
  }

  /** Its lamps, and its engines' glow and trail. `toUser`: from the world into the frame of the user's ship as it lies in this picture, in place. */
  draw(moment: number, lies: Lies, toUser: (p: THREE.Vector3) => THREE.Vector3, paint: Paints): void {
    const moves = this.moves;
    if (!moves || !this.way.length) return;
    const placed = (x: number, y: number, z: number): THREE.Vector3 => toUser(new THREE.Vector3(x, y, z).applyQuaternion(lies.turn).add(lies.place));
    const lit = this.shows?.lights;
    if (lit) {
      const by = { head: lit.head, navigation: lit.navigation, strobe: lit.strobes && moment % 1_000 < STROBE_MS };
      for (const l of moves.lamps) if (by[l.of]) paint.sprite(l.file, placed(l.at[0], l.at[1], l.at[2]), l.size, l.color);
    }
    if (!this.trail || !moves.trail) return;
    const { pieces, glows } = this.trail.pieces(moment, lies, this.trails);
    for (const g of glows) paint.sprite(moves.trail.glowPicture, placed(g.at[0], g.at[1], g.at[2]), g.size, g.color);
    for (const p of pieces) paint.strip(moves.trail.picture, placed(p.from.x, p.from.y, p.from.z), placed(p.to.x, p.to.y, p.to.z), p.wide, p.flip ? [1, 0] : [0, 1], moves.trail.color);
  }

  /** The files its lamps and engines are drawn with. */
  files(): readonly string[] {
    const t = this.moves?.trail;
    return [...(this.moves?.lamps.map((l) => l.file) ?? []), ...(t ? [t.picture, t.glowPicture] : [])];
  }

  /** The target is gone, or another is there, whose parts may have the same numbers. */
  clear(): void {
    this.way = [];
    this.turrets.clear();
    this.gear.clear();
    this.shows = null;
    this.hidden = false;
    this.trail?.clear();
  }
}

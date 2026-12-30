// SPDX-License-Identifier: MIT
// The light aboard: each part's faces by the light of the room it stands in, the sun, and the light of their suit, in the faces' own shader
// (view/room-light.ts, painted-material.ts). What light there is, the core says (rust: preview/light.rs, where the game's lines are).
//
// **A part has the light of its own room, wherever one looks at it from.** So a lit cabin is seen lit from a dark corridor, and nothing
// changes in the picture as one walks from room to room. Two things go by where the person is, as in the game: a door has its
// room's light while they are in a room, and the outside's while they are in none (RenderDoorVAOs, OpenShoresMain@063e763
// src/lib/atom/entities/vehicles/dasc.cpp:13752-13842);
// and the suit's light.
import * as THREE from 'three';
import type { PreviewEntered, PreviewFrame } from '@drydock-soh/core-rs';
import { RoomLight, setLamp, setSun } from '../view/room-light';
import type { ShipScene } from '../view/ship-scene';
import { eyeOfFrame } from './between';
import { FarThings } from './far-stage';
import { buildPrograms, drawnIn } from '../view/build-programs';
import { kindOf, type Drawn, type DrawnKind } from './planet-level';
import { finishPrograms, planetPrograms } from './programs';
import { Sky } from './sky';

/** The places of light.rs's FIXED in `rooms`: these come first in every ship. */
const FIXED = Object.freeze({ outside: 0, sun: 1, sunAt: 2, sky: 3, ground: 4, windows: 5 });
/** Four numbers a light: r, g, b, and 1 for no sun. */
const EACH = 4;
/** What light.rs's names of a window's glow begin with: WINDOW_OF, and those of a window of no room. */
const GLOWS = ['\u0001window ', '\u0001front '];

type Rgb = readonly [number, number, number];

/**
 * The lights are kept from one Preview to the next: three frees a buffer only with a geometry that holds it, and no geometry may be
 * let go with a shared one.
 */
const pool: RoomLight[] = [];

export class AboardLight {
  /** By part, its place in `rooms`. */
  private readonly litBy = new Map<number, number>();
  /** The doors, which go by where the person is. */
  private doors: ReadonlySet<number> = new Set();
  private names: readonly string[] = [];
  private inRoom = true;
  private around: Around | null = null;
  private sun: Rgb = [0, 0, 0];

  /** `skyPlace`: the number of the place that space shows. */
  constructor(protected readonly scene: ShipScene, private readonly skyPlace: () => Promise<number>, private readonly first: () => Drawn, private readonly steps: () => boolean) {}

  /** Which room lights which part (`litParts`, `litRooms`); from here the designer's light is off. */
  begin(entered: PreviewEntered): void {
    this.names = entered.rooms;
    entered.litParts.forEach((part, i) => this.litBy.set(part, entered.litRooms[i]!));
    this.doors = new Set(entered.frame.doors); // the first frame has them all
    this.inRoom = entered.frame.room !== null;
    while (pool.length < this.names.length) pool.push(new RoomLight());
    this.scene.setLights((part) => pool[this.lightOf(part)]!);
    this.around = new Around(this.skyPlace, this.first(), this.steps(), !this.inRoom);
    this.around.far.occlude = (renderer, camera) => this.scene.drawOpaqueOccluders(renderer, camera);
    this.scene.surroundings = this.around;
  }

  /** The rooms' light where the frame has it, and the suit's light; null in `frame.rooms` leaves them as they are. */
  follow(frame: PreviewFrame): void {
    if (frame.rooms) this.take(frame.rooms);
    const inRoom = frame.room !== null;
    if (inRoom !== this.inRoom) {
      this.inRoom = inRoom;
      this.scene.relight(this.doors);
    }
    const t = frame.light;
    // In the frame of the eye it was worked out with, so that it keeps its place over the eye while the picture is between two ticks.
    if (!t) setLamp(null);
    else {
      const toEye = eyeOfFrame(frame.camera).at.invert();
      setLamp({
        at: new THREE.Vector3(t[0], t[1], t[2]).applyMatrix4(toEye),
        colour: [t[3]!, t[4]!, t[5]!],
        kq: t[6]!,
        kl: t[7]!,
        toward: new THREE.Vector3(t[8], t[9], t[10]).transformDirection(toEye),
        full: t[11]!,
        edge: t[12]!,
      });
    }
  }

  /** The sky, for the world that is drawn round the ship (flying.ts). Null before `begin`. */
  get space(): Sky | null {
    return this.around?.space ?? null;
  }

  /** The light outside, for another ship that stands there. Null before `begin`. */
  get outside(): RoomLight | null {
    return pool[FIXED.outside] ?? null;
  }

  /** What is far, for the world and the fight (far-stage.ts); the sky is in it. Null before `begin`. */
  get far(): FarThings | null {
    return this.around?.far ?? null;
  }

  /** Draws `group` round the ship. */
  surround(group: THREE.Object3D): void {
    this.around?.group.add(group);
  }

  /**
   * How the picture that is drawn next has the world: the way to the sun in the ship's frame, which the core tells only by steps, and what shows where nothing is drawn, in stored values.
   */
  shown(toSun: THREE.Vector3 | null, nothing: THREE.Vector3): void {
    if (toSun) setSun([toSun.x, toSun.y, toSun.z], this.sun);
    this.around?.nothing(nothing);
  }

  /** The designer's light again. It is called after a `begin` that failed too, and must not throw. */
  end(): void {
    setLamp(null);
    this.scene.surroundings = null;
    this.around?.dispose();
    this.around = null;
  }

  private lightOf(part: number): number {
    if (!this.inRoom && this.doors.has(part)) return FIXED.outside;
    return this.litBy.get(part) ?? FIXED.outside;
  }

  private take(rooms: Float64Array): void {
    const rgb = (i: number): Rgb => [rooms[i * EACH]!, rooms[i * EACH + 1]!, rooms[i * EACH + 2]!];
    const blocked = (i: number): boolean => rooms[i * EACH + 3] === 1;
    this.names.forEach((name, i) => {
      const interior = i !== FIXED.outside;
      // A window has the light all windows have, and over it the glow of its room.
      if (GLOWS.some((g) => name.startsWith(g))) pool[i]!.set(rgb(FIXED.windows), blocked(FIXED.windows), rgb(i), interior);
      else pool[i]!.set(rgb(i), blocked(i), [0, 0, 0], interior);
    });
    this.sun = blocked(FIXED.sun) ? [0, 0, 0] : rgb(FIXED.sun);
    setSun(rgb(FIXED.sunAt), this.sun);
  }
}

/** What is round the running ship (ShipScene.surroundings): the far things with the sky in them, and in one group with those what of the world the ship flies in is drawn among the ship. flying.ts puts both there and draws them. */
class Around {
  readonly sky = new THREE.Color(0);
  readonly group = new THREE.Group();
  readonly far = new FarThings(this.group);
  readonly space: Sky;
  /** What programs are built for, once they were asked for; and by their kind, if they are there. */
  private at: { readonly renderer: THREE.WebGLRenderer; readonly camera: THREE.Camera; readonly world: THREE.Scene } | null = null;
  private readonly there = new Map<DrawnKind, boolean>();

  constructor(skyPlace: () => Promise<number>, private readonly first: Drawn, private readonly steps: boolean, private readonly outsideFirst: boolean) {
    this.space = new Sky(skyPlace);
    this.far.group.add(this.space.group);
    this.far.ready = (next) => this.ready(next);
  }

  /** The planets' own, and what hangs here by now: the far things as they are drawn into the stage's target, the rest as on the canvas. */
  programs(renderer: THREE.WebGLRenderer, camera: THREE.Camera, world: THREE.Scene): readonly Promise<unknown>[] {
    this.at = { renderer, camera, world };
    this.there.set(kindOf(this.first), true); // no picture is drawn before they are built
    return this.ask(this.at, this.first);
  }

  private ask({ renderer, camera, world }: NonNullable<Around['at']>, as: Drawn, ahead = false): readonly Promise<unknown>[] {
    const planets = planetPrograms(renderer, camera, world, as, ahead);
    const target = as.planets !== 'simple';
    const near = planets.near();
    near.catch(() => undefined); // each is built at its first drawing then; whoever waits hears of it below
    const among = target ? new THREE.Scene() : world;
    return [
      planets.far.then((why) => (why === null ? finishPrograms(renderer, planets, as) : this.far.refuse(why))),
      ...(this.outsideFirst ? [near] : []),
      buildPrograms(renderer, camera, [
        ...drawnIn(this.far.group).map((what) => ({ what, target, among })),
        ...this.group.children.filter((x) => x !== this.far.group).flatMap(drawnIn).map((what) => ({ what, target: false, among: world })),
      ]),
    ];
  }

  /** In flight, for another level or other clouds: whether their programs are there, and asks for them where they aren't. Without any built ahead they come with their first picture. */
  private ready(next: Drawn): boolean {
    const { at } = this;
    if (!at) return true;
    const there = this.there.get(kindOf(next));
    if (there === undefined) this.bring(at, next, false);
    else if (!there) planetPrograms(at.renderer, at.camera, at.world, next); // those begun ahead are wanted now
    return there ?? false;
  }

  private bring(at: NonNullable<Around['at']>, next: Drawn, ahead: boolean): void {
    const kind = kindOf(next);
    this.there.set(kind, false);
    void Promise.allSettled(this.ask(at, next, ahead)).then(() => this.there.set(kind, true));
  }

  /** `auto` goes from the new clouds to the old by itself, on a card that is late already: those are built once the run has its pictures. */
  private next(): void {
    if (this.at && this.steps && kindOf(this.first) === 'new' && !this.there.has('old')) this.bring(this.at, { planets: 'medium', clouds: 'old' }, true);
  }

  before(renderer: THREE.WebGLRenderer, camera: THREE.Camera): void {
    this.space.prepare(renderer, camera, this.far.staged);
    this.far.before(renderer, camera);
    this.next();
  }

  nothing(color: THREE.Vector3): void {
    this.far.nothing.copy(color);
    this.sky.setRGB(color.x, color.y, color.z, THREE.SRGBColorSpace);
  }

  dispose(): void {
    this.space.dispose();
    this.far.dispose();
  }
}

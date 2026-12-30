// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// The people aboard as they are drawn: the crew, and the user's own body (shown in first person too, unless manning a turret). The core says where each stands, how their bones
// are and which room lights them; people-between.ts finds the two moments a picture lies between; here the two are mixed, each
// person's light is eased, and both go into the texture figure-material.ts draws from.
//
// Everybody in a run has the same body, so there are two figures at most, one for each outfit. Each is asked for when somebody is
// first seen in it, and until it comes they aren't drawn. Nothing outlives the run.
import * as THREE from 'three';
import { PREVIEW_BONES, type PreviewBody, type PreviewFrame, type PreviewOutfit, type PreviewPeople } from '@drydock-soh/core-rs';
import type { FigureAnswer } from '../../shared/doc-protocol';
import { pixelTexture } from '../view/game-pictures';
import type { ShipScene } from '../view/ship-scene';
import { LIGHT_TEXEL, PEOPLE_ROW, PLACE_TEXEL, skinMesh } from './figure-material';
import { broughtOver, liesOf, threeOf, type Lies } from './between';
import { PeopleBetween, type PeopleMoment } from './people-between';

/** By the number in PreviewPeople.wears. */
const OUTFITS: readonly PreviewOutfit[] = ['suit', 'uniform'];
const PER_BONES = PREVIEW_BONES * 12;
const PER_PLACE = 16;
/** Four numbers a light in PreviewFrame.rooms: r, g, b, and 1 for no sun. Who is in no room has the first, the light outside (rust: light.rs FIXED). */
const PER_LIGHT = 4;

/** So long the light takes from none to full, and after so long unseen it is what it is at once (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:2234, :2247). */
const GRADUAL_MS = 500;
const UNSEEN_MS = 1_000;

/** The light on one person: r, g, b and the sun's share, each going to where it should be at one speed (DaCreature::GradualLight, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:2236-2267). */
export class GradualLight {
  readonly now = [0, 0, 0, 0];
  private then: number | null = null;

  /** `lights` as in PreviewFrame.rooms, `room` a place in it or -1; `moment` in ms. */
  toward(lights: Float64Array, room: number, moment: number): void {
    const from = Math.max(0, room) * PER_LIGHT;
    const since = this.then === null ? -1 : moment - this.then;
    const step = since < 0 || since > UNSEEN_MS ? Infinity : since / GRADUAL_MS;
    for (let k = 0; k < PER_LIGHT; k++) {
      const to = k === 3 ? 1 - lights[from + 3]! : lights[from + k]!;
      this.now[k]! += Math.max(-step, Math.min(step, to - this.now[k]!));
    }
    this.then = moment;
  }
}

/**
 * Where person `i` stood at a tick, as the ship has it in the picture: twelve numbers, row by row. One aboard has the place they had in the ship then. One outside stands in the world, so the ship's own way since is taken off.
 * Both ends of the way between two ticks are brought over before they are mixed, which is the same as mixing them in the world.
 */
function placeOf(p: PreviewPeople, i: number, shown: Lies | null): ArrayLike<number> {
  const at = p.at.subarray(i * PER_PLACE, (i + 1) * PER_PLACE);
  if (!shown || !p.outside[i]) return at;
  const e = broughtOver(threeOf(at), liesOf(p.ship), shown).elements;
  return [e[0], e[4], e[8], e[12], e[1], e[5], e[9], e[13], e[2], e[6], e[10], e[14]];
}

/** Writes person `i` of a moment into `row` of `out`: the bones and the place, mixed, and `light`. `shown`: how the ship lies in the picture; null where it never moved. */
export function layRow(out: Float32Array, row: number, m: PeopleMoment, i: number, light: readonly number[], shown: Lies | null = null): void {
  const { a, b } = m;
  const share = b.jumped[i] ? 0 : m.share;
  const start = row * PEOPLE_ROW * 4;
  const bones = i * PER_BONES;
  for (let k = 0; k < PER_BONES; k++) {
    const x = a.bones[bones + k]!;
    out[start + k] = x + (b.bones[bones + k]! - x) * share;
  }
  const place = start + PLACE_TEXEL * 4;
  const [from, to] = [placeOf(a, i, shown), placeOf(b, i, shown)];
  for (let k = 0; k < 12; k++) out[place + k] = from[k]! + (to[k]! - from[k]!) * share;
  // Between two turns far apart a mixed one is too small, and the body would thin out as it whirls round.
  for (let k = 0; k < 3; k++) {
    const long = Math.hypot(out[place + k]!, out[place + 4 + k]!, out[place + 8 + k]!) || 1;
    for (let r = 0; r < 12; r += 4) out[place + r + k]! /= long;
  }
  for (let k = 0; k < 4; k++) out[start + LIGHT_TEXEL * 4 + k] = light[k]!;
}

/** All 5 API 1.3 outfit names indexed by `OSM_OUTFIT_*` (0..4). */
export const ALL_OUTFIT_KINDS = ['civilian', 'uniform', 'vacsuit', 'armor', 'workwear'] as const;

/** Writes a single actor instance row into an extended `ACTOR_ROW` texture buffer (bones + place + light + primary/secondary accent RGBA). */
export function layActorRow(
  out: Float32Array,
  rowWidth: number,
  row: number,
  bones: ArrayLike<number>,
  xform: ArrayLike<number>,
  light: readonly [number, number, number, number],
  accentPrimaryRgba: number,
  accentSecondaryRgba: number,
): void {
  const start = row * rowWidth * 4;
  const maxBones = Math.min(bones.length, PER_BONES);
  for (let k = 0; k < maxBones; k++) out[start + k] = bones[k] ?? 0;
  const place = start + PLACE_TEXEL * 4;
  for (let k = 0; k < 12; k++) out[place + k] = xform[k] ?? (k % 5 === 0 ? 1 : 0);
  const lt = start + LIGHT_TEXEL * 4;
  out[lt] = light[0];
  out[lt + 1] = light[1];
  out[lt + 2] = light[2];
  out[lt + 3] = light[3];
  const unpack = (rgba: number, dst: number): void => {
    const c = rgba >>> 0;
    out[dst] = ((c >>> 24) & 255) / 255;
    out[dst + 1] = ((c >>> 16) & 255) / 255;
    out[dst + 2] = ((c >>> 8) & 255) / 255;
    out[dst + 3] = (c & 255) / 255;
  };
  if (rowWidth >= PEOPLE_ROW + 2) {
    unpack(accentPrimaryRgba, start + PEOPLE_ROW * 4);
    unpack(accentSecondaryRgba, start + (PEOPLE_ROW + 1) * 4);
  }
}

/** All who wear one outfit. */
class Worn {
  readonly group = new THREE.Group();
  private rows = new Float32Array(0);
  private readonly people = { value: null as THREE.DataTexture | null };
  private meshes: ReturnType<typeof skinMesh>[] = [];
  private readonly pictures: THREE.Texture[] = [];
  private count = 0;

  constructor(made: Extract<FigureAnswer, { ok: true }>) {
    const kept = new Map<string, THREE.Texture>();
    const keep = (t: THREE.Texture): THREE.Texture => {
      this.pictures.push(t);
      return t;
    };
    // For a picture that can't be read, and where the look has none: its share is 0 then.
    const none = keep(pixelTexture({ w: 1, h: 1, px: Uint8Array.of(158, 158, 158, 255) }, false));
    const picture = (file: string | null): THREE.Texture => {
      const p = file === null ? undefined : made.pictures[file];
      if (!p) return none;
      let t = kept.get(file!);
      if (!t) kept.set(file!, (t = keep(pixelTexture(p, false))));
      return t;
    };
    this.meshes = made.skins.map((s) => skinMesh(s, this.people, picture));
    this.group.name = 'people';
    if (this.meshes.length) this.group.add(...this.meshes);
  }

  begin(): void {
    this.count = 0;
  }

  add(m: PeopleMoment, i: number, light: readonly number[], shown: Lies): void {
    const long = PEOPLE_ROW * 4;
    if ((this.count + 1) * long > this.rows.length) {
      // A texture's size is fixed once it is drawn with, so a larger one takes its place.
      const more = new Float32Array(Math.max(4, this.count * 2) * long);
      more.set(this.rows);
      this.rows = more;
      this.people.value?.dispose();
      this.people.value = new THREE.DataTexture(more, PEOPLE_ROW, more.length / long, THREE.RGBAFormat, THREE.FloatType); // nearest, and no mip levels, by itself
    }
    layRow(this.rows, this.count++, m, i, light, shown);
  }

  end(): void {
    this.group.visible = this.count > 0;
    for (const m of this.meshes) m.geometry.instanceCount = this.count;
    if (this.count && this.people.value) this.people.value.needsUpdate = true;
  }

  dispose(): void {
    this.group.removeFromParent();
    for (const m of this.meshes) {
      m.geometry.dispose();
      m.material.dispose();
    }
    for (const t of this.pictures) t.dispose();
    this.people.value?.dispose();
  }
}

export interface PeopleDeps {
  readonly scene: Pick<ShipScene, 'addToRun'>;
  /** DocumentHost.figure. */
  figure(body: PreviewBody, outfit: PreviewOutfit): Promise<FigureAnswer>;
  /** The core can't make a person, in its words; said once a run. */
  refused(why: string): void;
}

export class People {
  private readonly between = new PeopleBetween();
  /** By outfit: what is drawn, or null while it is asked for and where there is none. */
  private worn = new Map<number, Worn | null>();
  private lights: Float64Array | null = null;
  private readonly crewLight: GradualLight[] = [];
  private readonly yourLight = [new GradualLight()];
  /** Counts the bodies, so that a figure that comes late for one no longer worn is let go. */
  private bodies = 0;
  private told = false;

  constructor(private readonly d: PeopleDeps, private body: PreviewBody) {}

  /** Every frame of the run, the first too. */
  follow(frame: PreviewFrame): void {
    if (frame.rooms) this.lights = frame.rooms;
    this.between.take(frame);
  }

  /** The user walks in another body from now on, and the crew with them. */
  wear(body: PreviewBody): void {
    this.body = body;
    this.clear();
  }

  /** The picture that is drawn next; `moment` is the eye's (Between.moment), `shown` how the ship lies in it (Between.lies). */
  draw(moment: number, shown: Lies): void {
    for (const w of this.worn.values()) w?.begin();
    this.lay(this.between.crew(moment), moment, this.crewLight, shown);
    this.lay(this.between.you(moment), moment, this.yourLight, shown);
    for (const w of this.worn.values()) w?.end();
  }

  /** Frees everything. It must not throw. */
  end(): void {
    this.clear();
  }

  private lay(m: PeopleMoment | null, moment: number, lights: GradualLight[], shown: Lies): void {
    if (!m || !this.lights) return;
    for (let i = 0; i < m.a.wears.length; i++) {
      const light = (lights[i] ??= new GradualLight());
      light.toward(this.lights, m.a.rooms[i]!, moment);
      this.outfit(m.a.wears[i]!)?.add(m, i, light.now, shown);
    }
  }

  private outfit(n: number): Worn | null {
    const had = this.worn.get(n);
    if (had !== undefined) return had;
    this.worn.set(n, null);
    const outfit = OUTFITS[n];
    if (outfit) void this.ask(n, outfit);
    return null;
  }

  private async ask(n: number, outfit: PreviewOutfit): Promise<void> {
    const of = this.bodies;
    try {
      const made = await this.d.figure(this.body, outfit);
      if (of !== this.bodies) return;
      if (made.ok) {
        const w = new Worn(made);
        this.worn.set(n, w);
        this.d.scene.addToRun(w.group);
      } else if ('refused' in made && !this.told) {
        this.told = true;
        this.d.refused(made.refused);
      }
    } catch (e) {
      console.error('a person could not be drawn', e); // the ship runs on without them
    }
  }

  private clear(): void {
    this.bodies++;
    for (const w of this.worn.values()) w?.dispose();
    this.worn = new Map();
  }
}

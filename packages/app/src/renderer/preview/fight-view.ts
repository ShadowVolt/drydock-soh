// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// The fight in the picture (core-rs/rust/src/preview/FIGHT.md, job 4.6): the target, its bubble, beams, what flies with its trail, bursts, and the smoke and fire on both ships. All of it comes from the frames (`PreviewFight`), but for the target's own
// drawing (other-ship.ts), which comes once when it is picked. fight-path.ts has what each effect is made of, fight-look.ts the shaders.
//
// **Far and near** (flying.ts has the order of the picture). The target stands with the far things, among the ground and the globes, by their one depth: so a hill hides it, and it hides the sea. The near plane of the far things is held before it.
// The effects are drawn in two halves that meet at the ship's farthest reach from the eye (`split`): the far one with the target, the near one among the ship. For an eye outside, to which the target may be nearer than the ship is long, it is drawn
// among the ship instead, and the halves meet behind it.
//
// **Time.** A picture is of a moment a little before the newest frame (between.ts), so what a frame tells begins when the picture gets there. Places come in the world's frame; they are kept there, and brought into the ship's at each picture.
import * as THREE from 'three';
import type { PreviewFight, PreviewFrame, PreviewStands } from '@drydock-soh/core-rs';
import type { ShipPicture } from '../../shared/ship-picture';
import { GamePictures, type FetchPicture } from '../view/game-pictures';
import type { Box, ShipScene } from '../view/ship-scene';
import { MOST_BLASTS, setBlasts, type Blast, type RoomLight } from '../view/room-light';
import { matrixOf, PutElsewhere, threeOf, type Goes, type Lies } from './between';
import { bubbleBall, bubbleMaterial, bubbleUniforms, flashShape, modelMaterial, shapeOf, SHIELD_HITS, spriteMaterial, streakMaterial, type Half } from './fight-look';
import { acid, BODIES, Body, BOMB, burst, burstLasts, EFFECT, chance, exhaust, fire, shineLeft, SHINES, Smoke, SPRITES, stunned, type Puts, type Shine, type SpriteKind } from './fight-path';
import { OtherShip } from './other-ship';
import { EnemyView, type Paints } from './enemy-view';
import type { PreviewPose } from '../../shared/preview-protocol';

/** The beams' pictures by their effect (AuEffect::Animate, OpenShoresMain@063e763 src/lib/atom/core/aueffect.cpp:363-385). */
const BEAMS: Readonly<Record<number, string>> = Object.freeze({
  [EFFECT.stun]: 'BeamStun.png', [EFFECT.radiation]: 'BeamRadiation.png', [EFFECT.electric]: 'BeamElectric.png', [EFFECT.bludgeon]: 'BeamBludgeon.png', [EFFECT.cold]: 'BeamCold.png',
  [EFFECT.crush]: 'BeamCrush.png', [EFFECT.sonic]: 'BeamSonic.png', [EFFECT.heat]: 'BeamHeat.png', [EFFECT.pierce]: 'BeamPierce.png', [EFFECT.slash]: 'BeamSlash.png',
});
const SPIKES = 'electricsprite.png';
const STREAK = 'EngineStreak.png';
const FLASH = 'MuzzleFlash.png';
/** Its clouds, and those of a scrambled side. */
const BUBBLE_PICTURES = ['TerNoise.png', 'ShieldScram.png'] as const;
/** A beam is there for a second, and its head goes a tenth of the way at each of the game's pictures, 60 a second (PsWeaponEffect::MoveParticle, src/lib/global/effects/psweaponeffect.cpp:44-48). */
const BEAM_MS = 1_000;
const STEPS = 10;
const STEP_MS = 1_000 / 60;
/** The flash at a gun's mouth (VISUAL_FireCannon, aueffect.h:585). */
const FLASH_MS = 1_500;
/** A turret's round begins so far past its muzzle, where its flash is (davessel.cpp:5801, :5993); a bay's begins at its own. */
const PAST_MUZZLE_FT = 3;
/** The core's tick for what flies. */
const FLY_TICK_MS = 33;
/** A new empire's trails (rust: render/theme.rs DEFAULT_CONTRAIL). */
const CONTRAIL = [128 / 255, 128 / 255, 1] as const;

/** The light of a fire (AuGLLight::ColorTorch, src/lib/graphics/augllight.cpp:29). */
const TORCH = [1, 151 / 255, 45 / 255] as const;
const LIT_WITHIN_FT = 1_000 * 3.280839895013123;

/** So many bursts show at once, the latest; and so many sprites, streaks and bodies in all. */
const MOST_BURSTS = 80;
const MOST_SPRITES = 40_000;
const MOST_STREAKS = 8_000;
const MOST_BODIES = 2_000;
/** What is this near isn't cut by the far things' near plane. */
const LEAST_NEAR_FT = 2;
/** The camera's own end is at 100,000 ft (viewport.ts EYE_FAR_FT). */
const CULLED_WITHIN_FT = 90_000;
/** The bubble drifts by so much a ms, over again at 920 (RenderShieldBubble, src/lib/atom/entities/vehicles/davessel.cpp:18977). */
const DRIFT = 0.0015;
/** After the ship's own parts, windows too. */
const NEAR_EFFECTS = 2;
const FAR_EFFECTS = -25;
/** The bubble comes after the target itself (other-ship.ts). */
const BUBBLE = -44;
const OWN_BUBBLE = 1;

type Three = readonly [number, number, number];
/** Within a bubble of these radii: by the ship's origin, not the bubble's middle, and a little beyond it, as in the game (davessel.cpp:19046-19051). */
export const within = (p: THREE.Vector3, radii: Three): boolean => (p.x / radii[0]) ** 2 + (p.y / radii[1]) ** 2 + (p.z / radii[2]) ** 2 <= 1.01;

/**
 * How far the own bubble is a veil for those within it, 0 to 1. Added whole, as in the game, it burns a day's sky out to white, and the head-up display with it. `day`: the sky's brightness. `clear`: feet from the bubble's lowest place down to the ground; a landed ship's
 * reaches into it, and there, as in space and by night, it stays the game's.
 */
export function veilAt(day: number, clear: number): number {
  const t = Math.min(1, Math.max(0, clear / 60));
  return Math.min(1, Math.max(0, day)) * t * t * (3 - 2 * t);
}

export interface FightDeps {
  readonly scene: ShipScene;
  /** The ship's box in its own frame. */
  readonly box: Box | null;
  /** AboardLight.outside. */
  outside(): RoomLight | null;
  readonly picture: FetchPicture;
  /** The bubble of the user's ship in the ship's frame; null for a ship without. Whether her shields are up is in the frames (`PreviewFight.sides`). */
  ownShield(): { readonly center: readonly [number, number, number]; readonly radii: readonly [number, number, number] } | null;
}

/** What of a picture the fight goes by. `look` gives it before the world is drawn, `draw` after. */
export interface FightShown {
  /** The ship's time, in ms. */
  readonly moment: number;
  readonly lies: Lies;
  readonly goes: Goes;
  /** In the ship's frame. */
  readonly eye: THREE.Matrix4;
  /** The user's body: whether it is aboard, and where it is, in the ship's frame. */
  readonly aboard: boolean;
  readonly body: THREE.Vector3;
  readonly farNear: { readonly value: number };
  readonly fog: { readonly density: number; readonly color: THREE.Vector3 };
  /** The way to the sun in the ship's frame. */
  readonly sunWay: THREE.Vector3 | null;
  /** How bright the day's sky is about the eye, 0 to 1 (Flying.day). */
  readonly day: number;
  /** Where the ground is under the ship, as a height in her frame; null where none is near. */
  readonly ground: number | null;
  /** The picture's height in pixels of the device, and the projection's fifth number from the top left ([1][1]). */
  readonly high: number;
  readonly tall: number;
}

interface Beam {
  readonly start: number;
  /** Both in the ship's frame: the effect lies in it, so all of the beam goes with the ship. */
  readonly from: THREE.Vector3;
  readonly to: THREE.Vector3;
  /** How much of the way it goes: its bits stop at the first that is farther than its length, and as that is kept in 32 bits, half of all beams lose their last tenth (psweaponeffect.h:48, .cpp:96). */
  readonly reach: number;
  readonly file: string;
  readonly half: number;
  readonly gain: number;
}
interface Burst {
  readonly start: number;
  readonly lasts: number;
  /** In the ship's frame when it is `own`, else in the world's. */
  readonly at: THREE.Vector3;
  readonly own: boolean;
  /** The way it came, as z, in the same frame. */
  readonly turn: THREE.Quaternion;
  readonly seed: number;
  /** Effect and reach. */
  readonly effects: readonly (readonly [number, number])[];
  readonly gain: number;
  readonly shine: Shine | null;
}
interface Flash {
  readonly start: number;
  readonly from: THREE.Vector3;
  readonly way: THREE.Vector3;
  readonly gain: number;
}
interface ShieldHit {
  readonly start: number;
  /** From the bubble's middle, in its ship's frame. */
  readonly at: THREE.Vector3;
  readonly gain: number;
}
/** One ship's bubble. */
interface Bubble {
  readonly mesh: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>;
  readonly u: ReturnType<typeof bubbleUniforms>;
  /** Its six, as `PreviewFight.sides` has them; null while no shield is up. */
  sides: readonly number[] | null;
  hits: ShieldHit[];
}
type Looks = NonNullable<PreviewFight['looks']>[number];

/** A ship that smokes: since when it does what, in the ship's time. */
class Ailing {
  readonly smoke = new Smoke();
  looks: Looks | null = null;
  private readonly since = { burns: 0, acid: 0, stunned: 0 };
  take(l: Looks, now: number): void {
    for (const k of ['burns', 'acid', 'stunned'] as const) if (l[k] && !this.looks?.[k]) this.since[k] = now;
    this.looks = l;
  }
  /** Seconds since `what` began; null while it isn't. */
  for(what: 'burns' | 'acid' | 'stunned', now: number): number | null {
    return this.looks?.[what] && now >= this.since[what] ? (now - this.since[what]) / 1_000 : null;
  }
}

export class FightView {
  /** What is drawn among the ship, in its frame. */
  readonly group = new THREE.Group();
  /** What is drawn with the far things (far-stage.ts), in the ship's frame too. */
  readonly far = new THREE.Group();
  private readonly pictures: GamePictures;
  /** What stands in the world: with the far things, and among the ship. The target and its bubble are in the one or the other (`among`). */
  private readonly farWorld = new THREE.Group();
  private readonly inWorld = new THREE.Group();

  private other: OtherShip | null = null;
  /** What moves of a target with a crew. */
  private readonly enemy = new EnemyView();
  private readonly lamps = new Map<string, Lot>();
  private stands: PreviewStands | null = null;
  private targetLies: Lies | null = null;
  private goneAt: number | null = null;
  private readonly own = new Ailing();
  private readonly foe = new Ailing();

  private beams: Beam[] = [];
  private bursts: Burst[] = [];
  private flashes: Flash[] = [];
  private readonly bodies = new Map<number, Body>();
  private seeds = 0;
  private readonly elsewhere = new PutElsewhere();

  private split = 0;
  private among = false;
  private readonly halves: { readonly far: Half; readonly near: Half };
  private readonly targetNear = { value: 0 };
  private readonly targetUp = { value: new THREE.Vector3(0, 0, 1) };
  private readonly targetFog = { value: new THREE.Vector4() };
  private readonly focal = { value: 1 };

  private readonly sprites = new Map<SpriteKind, Lot>();
  private readonly streaks = new Map<string, Lot>();
  /** By BODIES. */
  private readonly models: readonly Lot[];
  private readonly flash: Lot;
  private readonly outside = { value: new THREE.Vector4() };
  private flown = -1;
  private readonly bubble: Bubble;
  private readonly ownBubble: Bubble;
  /** The own bubble once more, laid as a veil (bubbleMaterial): for one within it, in place of the other as far as `veilAt` says. */
  private readonly ownVeil: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>;
  private readonly veilShare = { value: 0 };
  private readonly square = new Float32Array([-1, -1, 0, 1, -1, 0, 1, 1, 0, -1, -1, 0, 1, 1, 0, -1, 1, 0]);
  /** Across from -1 to 1 and along from 0 to 1. */
  private readonly strip = new Float32Array([-1, 0, 0, 1, 0, 0, 1, 1, 0, -1, 0, 0, 1, 1, 0, -1, 1, 0]);

  constructor(private readonly d: FightDeps) {
    this.group.name = 'fight';
    this.far.name = 'far fight';
    this.farWorld.matrixAutoUpdate = this.inWorld.matrixAutoUpdate = false;
    this.far.add(this.farWorld);
    this.group.add(this.inWorld);
    this.pictures = new GamePictures(d.picture, () => undefined);
    this.halves = {
      far: { farNear: { value: 1 }, span: { value: new THREE.Vector2(0, 1e30) } },
      near: { farNear: { value: 0 }, span: { value: new THREE.Vector2(0, 0) } },
    };
    const place = { outside: this.outside, fog: this.targetFog };
    const model = (shape: THREE.BufferGeometry, file: string, flash: boolean): Lot => {
      const own = { map: { value: null as THREE.Texture | null }, ...place };
      return this.lot(shape, [['at', 3], ['turn', 4], ['look', 2]], MOST_BODIES, { file, map: own.map }, (h, near) => modelMaterial(h, near, own, flash), flash ? 0.1 : 0);
    };
    this.models = BODIES.map((b) => model(shapeOf(b.shape), b.file, false));
    this.flash = model(flashShape(), FLASH, true);
    const bubble = (near: THREE.IUniform<number>): Bubble => {
      const u = bubbleUniforms();
      const mesh = new THREE.Mesh(bubbleBall(), bubbleMaterial(near, u));
      mesh.frustumCulled = false;
      mesh.raycast = () => undefined;
      mesh.matrixAutoUpdate = false;
      mesh.visible = false;
      return { mesh, u, sides: null, hits: [] };
    };
    this.bubble = bubble(this.targetNear);
    this.farWorld.add(this.bubble.mesh);
    this.ownBubble = bubble({ value: 0 });
    this.ownBubble.mesh.material.transparent = true;
    this.ownBubble.mesh.renderOrder = OWN_BUBBLE;
    this.group.add(this.ownBubble.mesh);
    this.ownVeil = new THREE.Mesh(this.ownBubble.mesh.geometry, bubbleMaterial({ value: 0 }, { ...this.ownBubble.u, share: this.veilShare }, true));
    this.ownVeil.material.transparent = true;
    this.ownVeil.material.side = THREE.DoubleSide;
    this.ownVeil.renderOrder = OWN_BUBBLE;
    this.ownVeil.frustumCulled = false;
    this.ownVeil.raycast = () => undefined;
    this.ownVeil.matrixAutoUpdate = false;
    this.ownVeil.visible = false;
    this.group.add(this.ownVeil);
  }

  /** The target's drawing, once it is picked (worker/ship-picture.ts); null when there is none any more. */
  target(picture: ShipPicture | null): void {
    // First the old one: both have the same lights.
    this.other?.dispose();
    this.other = null;
    this.enemy.dress(null, null);
    const outside = this.d.outside();
    if (!picture || !outside) return;
    // Asked for now, so that the first shot shows.
    for (const file of [...Object.values(SPRITES).map((x) => x.file), ...Object.values(BEAMS), ...BODIES.map((x) => x.file), SPIKES, STREAK, FLASH, ...BUBBLE_PICTURES]) this.pictures.texture(file, false);
    this.other = new OtherShip(picture, this.d.scene, outside, { farNear: this.targetNear, up: this.targetUp, fog: this.targetFog });
    this.farWorld.add(this.other.group);
    this.enemy.dress(this.other, picture);
    for (const file of this.enemy.files()) this.pictures.texture(file, false);
  }

  /** The frame that is about to be followed is the first of another target: nothing of the one before is so for it. */
  another(): void {
    this.enemy.clear();
  }

  /** The turrets of a target with a crew that turned in the frame that is about to be followed. */
  poses(poses: readonly PreviewPose[]): void {
    this.enemy.pose(poses);
  }

  // ------------------------------------------------------------------ what the frames tell

  /** Each frame. */
  follow(frame: PreviewFrame): void {
    // The ship was put elsewhere: what was under way is a long way off.
    if (this.elsewhere.take(frame)) this.clear();
    const f = frame.fight;
    if (!f) {
      if (this.bodies.size) this.fly(frame, null);
      return;
    }
    if (f.stands) this.stand(f.stands, f.enemy !== null);
    this.enemy.take(frame);
    if (f.sides) [this.ownBubble, this.bubble].forEach((b, i) => (b.sides = f.sides![i * 6]! < 0 ? null : Array.from(f.sides!.subarray(i * 6, i * 6 + 6))));
    if (f.looks) {
      this.own.take(f.looks[0]!, frame.now);
      const foe = f.looks[1]!;
      if (!foe.gone) this.goneAt = null;
      else if (this.goneAt === null && this.stands?.target) this.end(this.stands.target, frame.now);
      this.foe.take(foe, frame.now);
    }
    const ends = this.fly(frame, f);
    if (f.rays.length || f.bursts.length || f.splashes.length) this.shots(frame, f, ends);
  }

  private clear(): void {
    this.beams = [];
    this.bursts = [];
    this.flashes = [];
    this.bubble.hits = [];
    this.ownBubble.hits = [];
    this.bodies.clear();
    this.own.smoke.clear();
    this.foe.smoke.clear();
  }

  private stand(s: PreviewStands, moving: boolean): void {
    this.stands = s;
    const t = s.target;
    // One that moves says where it stands in every frame, and its smoke goes on.
    if (!moving || !t) this.foe.smoke.clear();
    if (!t) {
      this.enemy.clear();
      this.targetLies = null;
      this.goneAt = null;
      this.bubble.hits = [];
      return this.target(null);
    }
    const m = threeOf(t.lies);
    this.moved({ place: new THREE.Vector3().setFromMatrixPosition(m), turn: new THREE.Quaternion().setFromRotationMatrix(m) });
    this.bubble.u.radii.value.fromArray(t.radii);
  }

  /** The target and its bubble are there. */
  private moved(lies: Lies): void {
    this.targetLies = lies;
    const t = this.stands?.target;
    if (!t) return;
    this.bubble.mesh.matrix.copy(matrixOf(lies)).multiply(new THREE.Matrix4().makeTranslation(...t.middle));
    this.bubble.mesh.matrixWorldNeedsUpdate = true;
  }

  /** It is destroyed: two bursts as large as it was strong, from the middle of its box (VISUAL_ExplodeSpacecraft, aueffect.cpp:283-288, aueffect.h:275-276). */
  private end(t: NonNullable<PreviewStands['target']>, now: number): void {
    this.goneAt = now;
    if (!this.targetLies) return;
    const reach = Math.sqrt(t.gain + 15) * 10;
    this.add({ start: now, lasts: burstLasts(0) * 1_000, at: placeOut(this.targetLies, new THREE.Vector3(...t.middle)), own: false, turn: this.targetLies.turn, seed: ++this.seeds, effects: [[EFFECT.heat, reach], [EFFECT.radiation, reach]], gain: t.gain, shine: SHINES.end(reach) });
  }

  private add(b: Burst): void {
    this.bursts.push(b);
    if (this.bursts.length > MOST_BURSTS) this.bursts.shift();
  }

  /** What flies now, and when each that is gone ended, by its shot. */
  private fly(frame: PreviewFrame, f: PreviewFight | null): Map<number, { readonly at: number; readonly way: THREE.Vector3 }> {
    const ends = new Map<number, { readonly at: number; readonly way: THREE.Vector3 }>();
    const flying = new Set<number>();
    const count = f ? f.flying.length / 3 : 0;
    for (let i = 0; i < count; i++) {
      const [shot, many, kind] = [f!.flying[i * 3]!, f!.flying[i * 3 + 1]!, f!.flying[i * 3 + 2]!];
      flying.add(shot);
      const [at, way] = [new THREE.Vector3().fromArray(f!.flies, i * 6), new THREE.Vector3().fromArray(f!.flies, i * 6 + 3)];
      let b = this.bodies.get(shot);
      if (!b) {
        const lies = this.liesOf(frame);
        const ahead = way.clone().normalize();
        // One of the crew's was fired in the tick that is told here, and has flown for it already: then it is off the ship, and began a tick back.
        const back = at.clone().addScaledVector(way, -FLY_TICK_MS / 1_000);
        const flew = f!.fliesAt > this.flown && kind !== BOMB && this.offShip(placeIn(lies, at)) > PAST_MUZZLE_FT && this.offShip(placeIn(lies, back)) < this.offShip(placeIn(lies, at));
        this.bodies.set(shot, (b = new Body(shot, kind, many, f!.fliesAt - (flew ? FLY_TICK_MS : 0))));
        if (flew) b.take(b.born, back, way);
        if (kind === BOMB) b.turn = lies.turn.clone().multiply(X_TO_Y);
        // A shell's gun flashes, and nothing else's does (AuOrdnance::VisualFired, src/lib/atom/core/auschelpers.h:860-900).
        if (kind === 0) {
          const from = (flew ? back : at).clone().addScaledVector(ahead, many === 1 ? -PAST_MUZZLE_FT : 0);
          this.flashes.push({ start: b.born, from: placeIn(lies, from), way: ahead.applyQuaternion(lies.turn.clone().invert()), gain: strength(many) });
        }
      }
      b.take(f!.fliesAt, at, way);
    }
    if (f) this.flown = f.fliesAt;
    const burstAt = new Map<number, THREE.Vector3>();
    if (f) for (let i = 0; i * 3 < f.burstShots.length; i++) burstAt.set(f.burstShots[i * 3]!, new THREE.Vector3().fromArray(f.bursts, i * 4));
    for (const [shot, b] of this.bodies) {
      if (flying.has(shot) || b.ended !== null) continue;
      const way = b.at(frame.now)?.way ?? new THREE.Vector3();
      ends.set(shot, { at: b.end(f ? f.fliesAt : frame.now, burstAt.get(shot) ?? null), way });
    }
    return ends;
  }

  private shots(frame: PreviewFrame, f: PreviewFight, ends: ReadonlyMap<number, { readonly at: number; readonly way: THREE.Vector3 }>): void {
    const lies = this.liesOf(frame);
    const home = lies.turn.clone().invert();
    for (let i = 0; i * 6 < f.rays.length; i++) {
      const file = BEAMS[f.rayLooks[i * 2]!];
      if (!file) continue;
      const gain = f.rayLooks[i * 2 + 1]!;
      // Sonic is twice as wide (aueffect.cpp:396-398).
      const [from, to] = [placeIn(lies, new THREE.Vector3().fromArray(f.rays, i * 6)), placeIn(lies, new THREE.Vector3().fromArray(f.rays, i * 6 + 3))];
      const long = from.distanceTo(to);
      this.beams.push({ start: frame.now, from, to, reach: Math.fround(long) < long ? 1 - 1 / STEPS : 1, file, half: Math.sqrt(gain) * (f.rayLooks[i * 2] === EFFECT.sonic ? 2 : 1), gain });
    }
    for (let i = 0; i * 4 < f.bursts.length; i++) {
      const at = new THREE.Vector3().fromArray(f.bursts, i * 4);
      const [e1, r1, e2, r2, gain, shield] = f.burstLooks.subarray(i * 6, i * 6 + 6) as unknown as [number, number, number, number, number, number];
      const own = f.burstShots[i * 3 + 2] === 0;
      const ended = ends.get(f.burstShots[i * 3]!);
      const start = ended?.at ?? frame.now;
      const effects = ([[e1, r1], [e2, r2]] as const).filter(([e, r]) => e > 0 && r > 0);
      const way = (ended?.way.lengthSq() ? ended.way.clone() : new THREE.Vector3(0, 0, 1)).normalize();
      const turn = new THREE.Quaternion().setFromUnitVectors(Z, own ? way.applyQuaternion(home) : way);
      if (effects.length) this.add({ start, lasts: Math.max(burstLasts(r1), burstLasts(r2)) * 1_000, at: own ? placeIn(lies, at) : at, own, turn, seed: ++this.seeds, effects, gain, shine: SHINES.burst(Math.max(r1, r2)) });
      if (shield) this.shieldHit(start, at, gain, own ? lies : null);
    }
    for (let i = 0; i * 7 < f.splashes.length; i++) {
      const at = new THREE.Vector3().fromArray(f.splashes, i * 7);
      const [effect, gain, foe, shield] = f.splashes.subarray(i * 7 + 3, i * 7 + 7) as unknown as [number, number, number, number];
      // DaAtom::AttackTarget's visuals: crushing shows as a blow, and those three have a reach of 1 ft (aueffect.h:251-273).
      const as = effect === EFFECT.crush ? EFFECT.bludgeon : effect;
      const plain = as === EFFECT.bludgeon || as === EFFECT.pierce || as === EFFECT.slash;
      const reach = plain ? 1 : gain * 2;
      const own = foe === 0;
      const from = cameFrom(f, at);
      const start = from.shot === null ? frame.now : (ends.get(from.shot)?.at ?? frame.now);
      // A cut lies square to the way it came, in the axes of the ship that was hit (DaAtom::AttackTarget, daatom.cpp:6357-6364).
      const way = from.at.sub(at);
      const turn = as === EFFECT.slash && way.lengthSq() > 0 ? new THREE.Quaternion().setFromUnitVectors(Z, own ? way.normalize().applyQuaternion(home) : way.normalize()) : new THREE.Quaternion();
      this.add({ start, lasts: burstLasts(reach) * 1_000, at: own ? placeIn(lies, at) : at, own, turn, seed: ++this.seeds, effects: [[as, reach]], gain, shine: plain ? SHINES.burst(1) : SHINES.splash(as, reach) });
      if (shield) this.shieldHit(start, at, gain, own ? lies : null);
    }
  }

  /** `own`: how the user's ship lies, for a hit on hers. */
  private shieldHit(start: number, at: THREE.Vector3, gain: number, own: Lies | null): void {
    const lies = own ?? this.targetLies;
    const middle = own ? this.d.ownShield()?.center : this.stands?.target?.middle;
    if (!lies || !middle) return;
    const { hits } = own ? this.ownBubble : this.bubble;
    hits.push({ start, at: placeIn(lies, at).sub(new THREE.Vector3(...middle)), gain });
    if (hits.length > SHIELD_HITS) hits.shift();
  }

  private liesOf(frame: PreviewFrame): Lies {
    const m = threeOf(frame.flying.ship);
    return { place: new THREE.Vector3().setFromMatrixPosition(m), turn: new THREE.Quaternion().setFromRotationMatrix(m) };
  }

  // ------------------------------------------------------------------ the picture

  /** Before the world is drawn: how near the far things begin, for its near plane (flying.ts Shown.nearest); undefined where there is no fight. `outside`: the eye is in no room. */
  look(lies: Lies, eye: THREE.Matrix4, outside: boolean, moment: number): number | undefined {
    if (this.idle()) return undefined;
    // One with a crew is where it was at the picture's moment.
    const moving = this.enemy.lies(moment);
    if (moving) this.moved(moving);
    const at = new THREE.Vector3().setFromMatrixPosition(eye);
    this.split = this.shipReach(at);
    this.among = false;
    let nearest = this.split;
    const t = this.stands?.target;
    if (t && this.targetLies) {
      const reach = Math.max(t.radius, this.bubble.sides ? Math.max(...t.radii) + new THREE.Vector3(...t.middle).length() : 0);
      const away = placeIn(lies, this.targetLies.place).distanceTo(at);
      this.among = outside && away - reach < this.split;
      if (this.among) nearest = this.split = Math.max(this.split, away + reach);
      else nearest = Math.min(nearest, away - reach);
    }
    return Math.max(LEAST_NEAR_FT, nearest * 0.9);
  }

  private idle(): boolean {
    return !this.stands?.target && !this.beams.length && !this.bursts.length && !this.flashes.length && !this.bodies.size && !this.ails(this.own);
  }
  private ails(a: Ailing): boolean {
    return a.looks !== null && (a.looks.smokes || a.looks.burns || a.looks.acid || a.looks.stunned);
  }

  /** Whether the target is there to be seen: neither destroyed nor hidden by its cloak. */
  private seen(now: number): boolean {
    return (this.goneAt === null || now < this.goneAt) && !this.enemy.hidden;
  }

  /** Before each picture, after `look` and after the world was drawn. */
  draw(s: FightShown): void {
    const now = s.moment;
    this.beams = this.beams.filter((b) => now < b.start + BEAM_MS);
    this.bursts = this.bursts.filter((b) => now < b.start + b.lasts);
    this.flashes = this.flashes.filter((b) => now < b.start + FLASH_MS);
    for (const b of [this.bubble, this.ownBubble]) b.hits = b.hits.filter((h) => now < h.start + burstLasts(0) * 1_000);
    for (const [shot, b] of this.bodies) if (!b.shows(now)) this.bodies.delete(shot);
    const shield = this.ownBubble.sides ? this.d.ownShield() : null;
    this.far.visible = this.group.visible = shield !== null || !this.idle();
    this.light(s);
    if (!this.group.visible) return;

    this.halves.far.farNear.value = s.farNear.value;
    this.halves.far.span.value.set(this.split, 1e30);
    this.halves.near.span.value.set(0, this.split);
    this.focal.value = Math.max(1, (s.tall * s.high) / 2);
    this.outside.value.fromArray(this.d.outside()?.light.array ?? [0, 0, 0, 1]);
    this.targetFog.value.set(s.fog.color.x, s.fog.color.y, s.fog.color.z, s.fog.density);
    this.inWorld.matrix.copy(matrixOf(s.lies)).invert();
    this.farWorld.matrix.copy(this.inWorld.matrix);
    this.farWorld.matrixWorldNeedsUpdate = this.inWorld.matrixWorldNeedsUpdate = true;

    for (const l of this.lots()) l.empty();
    const there = this.seen(now);
    this.placeTarget(s, there);
    this.placeOwnBubble(s, shield);
    this.fillBeams(s);
    this.fillBodies(s);
    this.fillBursts(s);
    this.fillFlashes(now);
    if (there && this.targetLies) this.enemy.draw(now, this.targetLies, (p) => toShip(s.lies, p), this.paints);
    const own = this.stands?.own;
    if (own) this.fillAiling(this.own, s, new THREE.Vector3(...own.aim), own.radius, null);
    const t = this.stands?.target;
    if (t && this.targetLies && there) this.fillAiling(this.foe, s, new THREE.Vector3(...t.aim), t.radius, this.targetLies);
    for (const l of this.lots()) l.send((file) => this.pictures.texture(file, false));
  }

  /** A lamp's or an engine's sprite and trail, by the file of its picture. */
  private readonly paints: Paints = {
    sprite: (file, at, size, [r, g, b]) => {
      let l = this.lamps.get(file);
      if (!l) this.lamps.set(file, (l = this.spriteLot(file, true)));
      l.put(at.x, at.y, at.z, size, r!, g!, b!, 1);
    },
    strip: (file, from, to, [w0, w1], [u0, u1], [r, g, b]) => this.streakLot(file, false).put(from.x, from.y, from.z, to.x, to.y, to.z, w0, w1, u0, u1, r!, g!, b!, 1),
  };

  /** The light of all this on both ships, which goes through walls as in the game: all of it if there is room, else the nearest to the eye within 1,000 m (DaAtom::SetRenderLights, src/lib/atom/entities/base/daatom.cpp:8530-8625). */
  private light(s: FightShown): void {
    const all: Blast[] = [];
    const add = (at: THREE.Vector3, shine: Shine, share: number, kl = 0.004): void => {
      const reach = shine.reach * share;
      if (reach > 0) all.push({ at, colour: shine.colour, kl, kq: 1 / (reach * reach) });
    };
    const t = (start: number): number => (s.moment - start) / 1_000;
    for (const b of this.beams) add(b.from, SHINES.beam(b.gain), shineLeft(t(b.start), BEAM_MS / 1_000));
    for (const f of this.flashes) add(f.from, SHINES.flash(f.gain), shineLeft(t(f.start), FLASH_MS / 1_000));
    for (const b of this.bursts) if (b.shine) add(b.own ? b.at : placeIn(s.lies, b.at), b.shine, shineLeft(t(b.start), b.lasts / 1_000));
    // A ship on fire, from its origin, flickering ten times a second (DaUnit::GetRenderLightsRecursive, src/lib/atom/entities/units/daunit.cpp:1769-1782; AuItem::LightFlicker, src/lib/data/economy/auitem.cpp:2217-2238).
    const burns = (a: Ailing, radius: number | undefined, at: THREE.Vector3, seed: number): void => {
      if (radius && a.for('burns', s.moment) !== null) add(at, { colour: TORCH, reach: (radius / 3) * 10 }, 0.85 + 0.3 * chance(seed, Math.floor(s.moment / 100)), 0.0065);
    };
    burns(this.own, this.stands?.own?.radius, new THREE.Vector3(), 11);
    if (this.targetLies && this.seen(s.moment)) burns(this.foe, this.stands?.target?.radius, placeIn(s.lies, this.targetLies.place), 12);
    if (all.length <= MOST_BLASTS) return setBlasts(all);
    const eye = new THREE.Vector3().setFromMatrixPosition(s.eye);
    setBlasts(all.map((b) => ({ b, away: b.at.distanceTo(eye) })).filter((x) => x.away < LIT_WITHIN_FT).sort((a, b) => a.away - b.away).map((x) => x.b));
  }

  private placeTarget(s: FightShown, there: boolean): void {
    const t = this.stands?.target;
    const lies = this.targetLies;
    this.targetNear.value = this.among ? 0 : s.farNear.value;
    const among = this.among ? this.inWorld : this.farWorld;
    for (const o of [this.other?.group, this.bubble.mesh]) if (o && o.parent !== among) among.add(o);
    const shown = t !== null && t !== undefined && lies !== null && there;
    if (this.other) {
      this.other.group.visible = shown;
      if (shown) {
        this.other.group.matrix.copy(matrixOf(lies));
        this.other.group.matrixWorldNeedsUpdate = true;
        const away = placeIn(s.lies, placeOut(lies, new THREE.Vector3(...t.middle))).distanceTo(new THREE.Vector3().setFromMatrixPosition(s.eye));
        this.other.culled = away + t.radius < CULLED_WITHIN_FT;
        this.other.draw(away, this.among);
        // Its own up, as the eye has it.
        const eyeTurn = new THREE.Quaternion().setFromRotationMatrix(s.eye);
        this.targetUp.value.set(0, 0, 1).applyQuaternion(lies.turn).applyQuaternion(s.lies.turn.clone().invert()).applyQuaternion(eyeTurn.invert());
        this.targetFog.value.set(s.fog.color.x, s.fog.color.y, s.fog.color.z, s.fog.density);
      }
    }

    const { mesh, sides } = this.bubble;
    if (!shown || !sides) {
      mesh.visible = false;
      return;
    }
    this.fillBubble(this.bubble, sides, s.moment, s, (p) => placeIn(lies!, placeOut(s.lies, p)), t!, false);
    mesh.renderOrder = this.among ? NEAR_EFFECTS - 0.5 : BUBBLE;
    // Among the ship it comes after her windows, which three keeps for the last.
    if (mesh.material.transparent !== this.among) {
      mesh.material.transparent = this.among;
      mesh.material.needsUpdate = true;
    }
  }

  /** The user's own, with a target or without. */
  private placeOwnBubble(s: FightShown, shield: ReturnType<FightDeps['ownShield']>): void {
    const { mesh, u, sides } = this.ownBubble;
    this.ownVeil.visible = false;
    if (!shield || !sides) {
      mesh.visible = false;
      return;
    }
    u.radii.value.fromArray(shield.radii);
    mesh.matrix.makeTranslation(...shield.center);
    mesh.matrixWorldNeedsUpdate = true;
    this.fillBubble(this.ownBubble, sides, s.moment, s, (p) => p, { middle: shield.center, radii: shield.radii }, s.aboard);
    const veil = within(new THREE.Vector3().setFromMatrixPosition(s.eye), shield.radii) ? veilAt(s.day, s.ground === null ? Infinity : shield.center[2] - shield.radii[2] - s.ground) : 0;
    u.share.value = 1 - veil;
    this.veilShare.value = veil;
    this.ownVeil.matrix.copy(mesh.matrix);
    this.ownVeil.matrixWorldNeedsUpdate = true;
    this.ownVeil.visible = mesh.visible && veil > 0;
    mesh.visible &&= veil < 1;
  }

  /** DaVessel::RenderShieldBubble, davessel.cpp:18967-19075. `home`: from the user's ship's frame to its own ship's; `aboard`: the user is in that ship. */
  private fillBubble({ mesh, u, hits }: Bubble, sides: readonly number[], moment: number, s: FightShown, home: (p: THREE.Vector3) => THREE.Vector3, of: { readonly middle: Three; readonly radii: Three }, aboard: boolean): void {
    u.plain.value = this.pictures.texture(BUBBLE_PICTURES[0], false);
    u.scrambled.value = this.pictures.texture(BUBBLE_PICTURES[1], false);
    mesh.visible = u.plain.value !== null && u.scrambled.value !== null;
    sides.forEach((x, i) => u.sides.value[i]!.set((x >= 2 ? x - 2 : x) * 10, x >= 2 ? 1 : 0));
    let strain = 0;
    let many = 0;
    for (const h of hits) {
      const lasts = burstLasts(0) - (moment - h.start) / 1_000;
      if (moment < h.start || lasts <= 0) continue;
      const wide = Math.min(2_000, 100 + h.gain * 50);
      u.hits.value[many]!.set(h.at.x, h.at.y, h.at.z, wide);
      u.lasts.value[many++] = lasts;
      strain += (lasts * wide) / 1_000;
    }
    u.many.value = many;
    // The harder it is hit, the brighter all of it.
    const divisor = Math.max(2, 20 - 20 * (strain / SHIELD_HITS));
    u.tint.value.set(0.145 / divisor, 0.145 / divisor, 0.4325 / divisor);
    const o = (moment * DRIFT) % 920;
    u.offsets.value[1]!.set(o / 20, 0);
    u.offsets.value[2]!.set(0, o / 23);
    u.offsets.value[3]!.set(-o / 40, -o / 23);
    u.eye.value.copy(home(new THREE.Vector3().setFromMatrixPosition(s.eye))).sub(new THREE.Vector3(...of.middle)).divide(new THREE.Vector3(...of.radii));
    // No side is left out for one aboard or within it, wherever the picture is taken from: the game goes by the person, not by the eye (:19037-19052).
    const side = aboard || within(home(s.body.clone()), of.radii) ? THREE.DoubleSide : THREE.FrontSide;
    if (mesh.material.side !== side) {
      mesh.material.side = side;
      mesh.material.needsUpdate = true;
    }
  }

  /** PsWeaponEffect::Render: a strip whose picture runs along with it, narrower toward its end, and a glow at the gun. */
  private fillBeams(s: FightShown): void {
    for (const b of this.beams) {
      const age = s.moment - b.start;
      if (age < 0) continue;
      const steps = age / STEP_MS;
      const head = Math.min(b.reach, steps / STEPS);
      const l = this.streakLot(b.file, false);
      const from = new THREE.Vector3();
      const next = new THREE.Vector3();
      // One piece for each of the game's, so that the picture runs to and fro over four of them.
      const shift = steps - Math.floor(steps);
      const born = Math.floor(steps);
      for (let k = 0; ; k++) {
        const x0 = k === 0 ? 0 : (k - 1 + shift) / STEPS;
        const x1 = Math.min(head, (k + shift) / STEPS);
        if (x0 >= head) break;
        from.copy(b.from).lerp(b.to, x0);
        next.copy(b.from).lerp(b.to, x1);
        // Bit number born - k + 1 is at x0, the one before it at x1.
        const [u0, u1] = [fro(steps - x0 * STEPS), fro(steps - x1 * STEPS)];
        const wide = (x: number): number => b.half * Math.max(0, 1 - (x * STEPS * STEP_MS) / BEAM_MS);
        l.put(from.x, from.y, from.z, next.x, next.y, next.z, wide(x0), wide(x1), u0, u1, 1, 1, 1, 1);
        if (k > born + STEPS) break;
      }
      this.sprite('particle', b.from.x, b.from.y, b.from.z, Math.sqrt(b.gain) * 1_000, 3 * 0.35, 3 * 0.35, 3, 1);
    }
  }

  private fillBodies(s: FightShown): void {
    const home = s.lies.turn.clone().invert();
    for (const b of this.bodies.values()) {
      const kind = BODIES[b.kind];
      if (!kind || s.moment < b.born) continue;
      if (b.ended === null || s.moment < b.ended) {
        const p = b.at(s.moment);
        if (p) {
          const at = placeIn(s.lies, p.at);
          const way = p.way.lengthSq() > 0 ? p.way.clone().normalize().applyQuaternion(home) : Z.clone();
          const turn = b.turn ? home.clone().multiply(b.turn) : new THREE.Quaternion().setFromUnitVectors(Z, way);
          this.models[b.kind]!.put(at.x, at.y, at.z, turn.x, turn.y, turn.z, turn.w, b.count, 1);
          exhaust(b, s.moment, this.puts(at, turn));
        }
      }
      if (!kind.streak) continue;
      // PsEngineTrail::Render. A volley's is as many times as long and as wide as it has missiles, from where they are (damissile.cpp:195-200, :254-259).
      const l = this.streakLot(STREAK, false);
      if (l.full) continue;
      const bits = b.streak(s.moment);
      const from = bits[0] ? placeIn(s.lies, bits[0].at) : null;
      let last: THREE.Vector3 | null = null;
      let mouth: THREE.Vector3 | null = null;
      let age = 0;
      for (const [i, bit] of bits.entries()) {
        const at = placeIn(s.lies, bit.at.clone().addScaledVector(bit.way, -(kind.tail + 1) / Math.max(1, bit.way.length()))).sub(from!).multiplyScalar(b.count).add(from!);
        mouth ??= at;
        if (last) {
          const half = (kind.streak! / 900) * b.count;
          const [u0, u1] = i % 2 ? [1, 0] : [0, 1];
          l.put(last.x, last.y, last.z, at.x, at.y, at.z, half * (1 - age), half * (1 - bit.age), u0!, u1!, CONTRAIL[0], CONTRAIL[1], CONTRAIL[2], 1);
        }
        last = at;
        age = bit.age;
      }
      if (mouth) {
        const k = (3 * 2 * Math.max(bits.length, 7)) / 35;
        this.sprite('particle', mouth.x, mouth.y, mouth.z, kind.streak, CONTRAIL[0] * k, CONTRAIL[1] * k, CONTRAIL[2] * k, 1);
      }
    }
  }

  private fillBursts(s: FightShown): void {
    const home = s.lies.turn.clone().invert();
    for (const b of this.bursts) {
      const t = (s.moment - b.start) / 1_000;
      if (t < 0) continue;
      const puts = this.puts(b.own ? b.at : placeIn(s.lies, b.at), b.own ? b.turn : home.clone().multiply(b.turn));
      b.effects.forEach(([effect, reach], k) => burst(effect, t, b.seed * 2 + k, reach, b.gain, puts));
    }
  }

  /** It fades from the first twentieth of a second on (AuEffect::Alpha). */
  private fillFlashes(now: number): void {
    for (const f of this.flashes) {
      const t = (now - f.start) / 1_000;
      if (t < 0) continue;
      const a = Math.min(1, Math.max(0, 1 - (t - 0.05) / (FLASH_MS / 1_000 - 0.05)));
      const turn = new THREE.Quaternion().setFromUnitVectors(Y, f.way);
      this.flash.put(f.from.x, f.from.y, f.from.z, turn.x, turn.y, turn.z, turn.w, f.gain, a);
    }
  }

  /** DaSc::RenderLast (src/lib/atom/entities/vehicles/dasc.cpp:9655-9692). `stands`: how the ship lies, null for the user's own. */
  private fillAiling(a: Ailing, s: FightShown, aim: THREE.Vector3, radius: number, stands: Lies | null): void {
    if (!a.looks) return;
    const world = placeOut(stands ?? s.lies, aim);
    const at = stands ? placeIn(s.lies, world) : aim;
    const puts = this.puts(at, stands ? s.lies.turn.clone().invert().multiply(stands.turn) : new THREE.Quaternion());
    const burns = a.for('burns', s.moment);
    if (burns !== null) fire(burns, 11, radius / 3, puts);
    if (a.looks.smokes) {
      const moves = !stands && s.goes.speed.lengthSq() > 0;
      const p = new THREE.Vector3();
      a.smoke.next(s.moment / 1_000, world, moves, radius / 2, (x, y, z, size, alpha) => {
        toShip(s.lies, p.set(x, y, z));
        this.sprite('smoke', p.x, p.y, p.z, size, 0.5, 0.5, 0.5, alpha);
      });
    } else a.smoke.clear();
    const eaten = a.for('acid', s.moment);
    if (eaten !== null) acid(eaten, 13, radius / 2, puts);
    const still = a.for('stunned', s.moment);
    if (still !== null) stunned(still, radius / 2, puts);
  }

  // ------------------------------------------------------------------ what is sent to the card

  /** Sprites and spikes about `at`, turned by `turn`, both in the ship's frame. */
  private puts(at: THREE.Vector3, turn: THREE.Quaternion): Puts {
    const p = new THREE.Vector3();
    return {
      full: (kind) => this.sprites.get(kind)?.full ?? false,
      sprite: (kind, x, y, z, size, r, g, b, a) => {
        p.set(x, y, z).applyQuaternion(turn);
        this.sprite(kind, at.x + p.x, at.y + p.y, at.z + p.z, size, r, g, b, a);
      },
      spike: (x, y, z, half, r, g, b, a) => {
        p.set(x, y, z).applyQuaternion(turn);
        this.streakLot(SPIKES, true).put(at.x, at.y, at.z, at.x + p.x, at.y + p.y, at.z + p.z, half, half, 0, 1, r, g, b, a);
      },
    };
  }

  private sprite(kind: SpriteKind, x: number, y: number, z: number, size: number, r: number, g: number, b: number, a: number): void {
    let l = this.sprites.get(kind);
    if (!l) {
      const { file, adds } = SPRITES[kind];
      this.sprites.set(kind, (l = this.spriteLot(file, adds)));
    }
    // By hand: there are thousands of them in a picture.
    const i = l.room();
    if (i < 0) return;
    const to = l.numbers;
    to[i] = x;
    to[i + 1] = y;
    to[i + 2] = z;
    to[i + 3] = size;
    to[i + 4] = r;
    to[i + 5] = g;
    to[i + 6] = b;
    to[i + 7] = a;
  }

  private spriteLot(file: string, adds: boolean): Lot {
    const own = { map: { value: null as THREE.Texture | null }, adds: { value: adds ? 1 : 0 } };
    return this.lot(corners(this.square), [['at', 3], ['size', 1], ['tint', 4]], MOST_SPRITES, { file, map: own.map }, (h, near) => spriteMaterial(h, near, own), adds ? 0 : 0.2);
  }

  /** `across`: the picture stands across the strip (fight-look.ts). */
  private streakLot(file: string, across: boolean): Lot {
    let l = this.streaks.get(file);
    if (!l) {
      const own = { map: { value: null as THREE.Texture | null }, across: { value: across ? 1 : 0 }, focal: this.focal };
      l = this.lot(corners(this.strip), [['from', 3], ['to', 3], ['wide', 2], ['run', 2], ['tint', 4]], MOST_STREAKS, { file, map: own.map }, (h, near) => streakMaterial(h, near, own), 0.1);
      this.streaks.set(file, l);
    }
    return l;
  }

  private lot(shape: THREE.BufferGeometry, fields: readonly (readonly [string, number])[], most: number, picture: { readonly file: string; readonly map: THREE.IUniform } | null, look: (h: Half, near: boolean) => THREE.ShaderMaterial, after = 0): Lot {
    const l = new Lot(shape, fields, most, picture, look(this.halves.far, false), look(this.halves.near, true), after);
    this.far.add(l.meshes[0]);
    this.group.add(l.meshes[1]);
    return l;
  }
  private lots(): Lot[] {
    return [...this.models, this.flash, ...this.sprites.values(), ...this.lamps.values(), ...this.streaks.values()];
  }

  /** How far a place in the ship's frame is off her box, ft. */
  private offShip(p: THREE.Vector3): number {
    const b = this.d.box;
    return b ? Math.hypot(...[p.x, p.y, p.z].map((x, k) => Math.max(0, b.min[k]! - x, x - b.max[k]!))) : 0;
  }

  /** How far the ship reaches from an eye in its frame, and a little more for guns that swing. */
  private shipReach(eye: THREE.Vector3): number {
    const b = this.d.box;
    if (!b) return 100;
    return Math.hypot(...[eye.x, eye.y, eye.z].map((x, k) => Math.max(Math.abs(x - b.min[k]!), Math.abs(x - b.max[k]!)))) * 1.05 + 10;
  }

  /** Everything goes. It must not throw. */
  dispose(): void {
    setBlasts([]);
    this.group.removeFromParent();
    this.far.removeFromParent();
    this.other?.dispose();
    this.other = null;
    for (const l of this.lots()) l.dispose();
    this.ownVeil.material.dispose();
    for (const { mesh } of [this.bubble, this.ownBubble]) {
      mesh.geometry.dispose();
      mesh.material.dispose();
    }
    this.pictures.dispose();
  }
}

/** Many of one kind in one draw for each half of the picture: a row of numbers for each, written anew at every picture. */
class Lot {
  readonly meshes: readonly [THREE.Mesh<THREE.InstancedBufferGeometry, THREE.ShaderMaterial>, THREE.Mesh<THREE.InstancedBufferGeometry, THREE.ShaderMaterial>];
  private readonly geometry = new THREE.InstancedBufferGeometry();
  private readonly each: number;
  private rows: THREE.InstancedInterleavedBuffer;
  private count = 0;

  constructor(shape: THREE.BufferGeometry, private readonly fields: readonly (readonly [string, number])[], private readonly most: number, private readonly picture: { readonly file: string; readonly map: THREE.IUniform } | null, far: THREE.ShaderMaterial, near: THREE.ShaderMaterial, after: number) {
    for (const [name, a] of Object.entries(shape.attributes)) this.geometry.setAttribute(name, a);
    if (shape.index) this.geometry.setIndex(shape.index);
    this.each = fields.reduce((n, [, k]) => n + k, 0);
    this.rows = this.wire(64);
    const mesh = (m: THREE.ShaderMaterial, order: number): THREE.Mesh<THREE.InstancedBufferGeometry, THREE.ShaderMaterial> => {
      const x = new THREE.Mesh(this.geometry, m);
      x.frustumCulled = false;
      x.raycast = () => undefined;
      x.renderOrder = order + after;
      x.visible = false;
      return x;
    };
    this.meshes = [mesh(far, FAR_EFFECTS), mesh(near, NEAR_EFFECTS)];
  }

  empty(): void {
    this.count = 0;
  }

  /** Nothing more goes in, so nothing more need be worked out for it. */
  get full(): boolean {
    return this.count >= this.most;
  }

  get numbers(): Float32Array {
    return this.rows.array as Float32Array;
  }

  /** The fields' numbers, one after the other. */
  put(...row: number[]): void {
    const at = this.room();
    if (at >= 0) this.numbers.set(row, at);
  }

  /** Room for one more: where in `numbers` its row begins, which moves when there are more than ever; -1 when there are too many. */
  room(): number {
    if (this.full) return -1;
    if ((this.count + 1) * this.each > this.rows.array.length) {
      const was = this.rows.array;
      // Another length needs another buffer on the card, and only a geometry's end frees the old one.
      this.geometry.dispose();
      this.rows = this.wire(Math.min(this.most, this.count * 4));
      this.numbers.set(was as Float32Array);
    }
    return this.count++ * this.each;
  }

  send(picture: (file: string) => THREE.Texture | null): void {
    // Asked for with the first of its kind.
    const map = this.count && this.picture ? picture(this.picture.file) : null;
    if (this.picture) this.picture.map.value = map;
    const shows = this.count > 0 && (this.picture === null || map !== null);
    for (const m of this.meshes) m.visible = shows;
    if (!shows) return;
    this.geometry.instanceCount = this.count;
    this.rows.clearUpdateRanges();
    this.rows.addUpdateRange(0, this.count * this.each);
    this.rows.needsUpdate = true;
  }

  dispose(): void {
    for (const m of this.meshes) {
      m.removeFromParent();
      m.material.dispose();
    }
    this.geometry.dispose();
  }

  private wire(rows: number): THREE.InstancedInterleavedBuffer {
    const all = new THREE.InstancedInterleavedBuffer(new Float32Array(rows * this.each), this.each).setUsage(THREE.DynamicDrawUsage) as THREE.InstancedInterleavedBuffer;
    let at = 0;
    for (const [name, size] of this.fields) {
      this.geometry.setAttribute(name, new THREE.InterleavedBufferAttribute(all, size, at));
      at += size;
    }
    return all;
  }
}

/** Where the shot that did something at `at` came from: a beam's gun, or the nearest of the bursts told with it, whose shot is named. */
function cameFrom(f: PreviewFight, at: THREE.Vector3): { readonly at: THREE.Vector3; readonly shot: number | null } {
  for (let i = 0; i * 6 < f.rays.length; i++) {
    if (at.x === f.rays[i * 6 + 3] && at.y === f.rays[i * 6 + 4] && at.z === f.rays[i * 6 + 5]) return { at: new THREE.Vector3().fromArray(f.rays, i * 6), shot: null };
  }
  let best = { at: at.clone(), shot: null as number | null };
  let far = Infinity;
  for (let i = 0; i * 4 < f.bursts.length; i++) {
    const b = new THREE.Vector3().fromArray(f.bursts, i * 4);
    const d = b.distanceTo(at);
    if (d < far) [far, best] = [d, { at: b, shot: f.burstShots[i * 3]! }];
  }
  return best;
}

const Y = new THREE.Vector3(0, 1, 0);
const Z = new THREE.Vector3(0, 0, 1);
const X_TO_Y = new THREE.Quaternion().setFromAxisAngle(Z, Math.PI / 2);
const corners = (xyz: Float32Array): THREE.BufferGeometry => new THREE.BufferGeometry().setAttribute('position', new THREE.BufferAttribute(xyz, 3));
/** There and back over four bits: the game's u of a beam's bits, 0 to 1 and down again. */
const fro = (x: number): number => {
  const r = (((x / 4) % 2) + 2) % 2;
  return r <= 1 ? r : 2 - r;
};
/** How strong a volley of so many fires (davessel.cpp:16978). */
const strength = (count: number): number => 0.9 + Math.sqrt(count) / 10;
/** From the world into the frame of a ship that lies so, in place. */
const toShip = (l: Lies, p: THREE.Vector3): THREE.Vector3 => p.sub(l.place).applyQuaternion(home(l));
const homes = new WeakMap<Lies, THREE.Quaternion>();
const home = (l: Lies): THREE.Quaternion => {
  let q = homes.get(l);
  if (!q) homes.set(l, (q = l.turn.clone().invert()));
  return q;
};
const placeIn = (l: Lies, p: THREE.Vector3): THREE.Vector3 => toShip(l, p.clone());
const placeOut = (l: Lies, p: THREE.Vector3): THREE.Vector3 => p.clone().applyQuaternion(l.turn).add(l.place);

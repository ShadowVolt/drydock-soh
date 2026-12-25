// SPDX-License-Identifier: MIT
// The look "As in game", beside Solid: the ship as one sees it once it is built. Each room has its own light (Bright, Dim or Dark,
// sunlit or not), windows glow by their rooms, the hull has the sun and the ship's own light, parts that only the designer shows are
// gone, screens and names show a ship's, and the game's tables and consoles stand where they will. The ship's condition
// (shared/ship-condition.ts) puts it under way, in warp or a wormhole, damaged, or behind its shields. Core says all of it
// (questions.lookShip and the game's own); a render of the Preview goes by the same.
//
// It is a way of drawing: no edit, no undo step, and nothing of it is in the design. No light in it goes by where the camera looks.
// One thing goes by where the eye is, as in the game: from inside a room, doors have their room's light and windows no light of the
// ship's own.
//
// Prior art: Blender's Material Preview and Rendered shading beside Solid, in the same place of the header.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { questions } from '../../shared/questions';
import type { InteriorAnswer, InteriorAsk, InteriorKind } from '../../shared/interior-protocol';
import { lostIn, screensLive, type ShipCondition } from '../../shared/ship-condition';
import type { DocumentHost } from '../document';
import { Follower } from '../interior/follow';
import { GamePictures, pixelTexture } from './game-pictures';
import { RoomLight } from './room-light';
import type { ShipDrawing, ShipLooker, ShipScene } from './ship-scene';
import { ShipGlow } from './ship-glow';
import { setShipLamp } from './ship-light';
import { ShipModels } from './ship-models';

const on = (design: api.Design) => ({ design, companion: api.EMPTY_COMPANION });

/** The picture of the consoles' lower display, which shows something else with somebody aboard (rust: game_models.rs). */
const LOWER_DISPLAY = 'txConsole_Lower.bmp';
/** The engines' glow of a ship that idles, which a ship in a condition of its own has by that (rust: scene.rs ENGINE_GLOW). */
const IDLE_GLOW = 'particle.bmp';

/**
 * The lights are kept from one design to the next: three frees a buffer with a geometry that holds it, and no geometry may be let go
 * with a shared one (room-light.ts).
 */
const pool: RoomLight[] = [];

/** The effects' clock as the view runs it (effect-clock.ts): its first moment while it is paused. */
export interface GameClock {
  readonly step: number;
  readonly rand: number;
  readonly seconds: number;
}

export interface GameLookDeps {
  readonly scene: ShipScene;
  readonly viewport: { invalidate(): void; placedCamera(): THREE.Camera; readonly gl: { readonly domElement: { readonly height: number } } | null };
  /** Called before each draw, with the camera placed (ViewPane.onDraw). */
  onDraw(fn: () => void): () => void;
  /** The document's, for what needs the game's files. */
  host(): DocumentHost;
  clock(): GameClock;
  /** Said once for a design whose look core can't give (the view stays solid), and once when the models can't all be read. */
  warn(text: string): void;
  readonly words: { readonly cantLook: (why: string) => string; readonly noModels: string };
}

type Screens = { readonly alert: string; readonly mission: THREE.Texture | null; readonly lower: THREE.Texture | null };

export class GameLook implements ShipLooker {
  /** The design last asked about in this condition, and what core said of it. */
  private asked: { readonly design: api.Design; readonly condition: ShipCondition; readonly look: api.ShipLook | null; readonly drawing: ShipDrawing | null } | null = null;
  private outside: ReadonlyMap<number, number> = new Map();
  private within: ReadonlyMap<number, number> = new Map();
  private aboard = false;
  private readonly eye = new THREE.Vector3(NaN, NaN, NaN);

  private readonly pictures: GamePictures;
  private readonly models: ShipModels;
  private readonly glow: ShipGlow;
  private readonly modelsOf: Follower<'gameModels'>;
  private modelsFor: api.Design | null = null;
  private modelsHost: DocumentHost | null = null;
  private warnedModels = false;
  /** What the screens show in an even and in an odd second, for the condition `screensFor`. */
  private screens: (Screens | null)[] = [null, null];
  private screensFor: ShipCondition | null = null;
  private second = 0;

  private frames: { readonly key: string; readonly of: api.Design; readonly shown: ReadonlyMap<number, api.ShownEffect> } | null = null;
  private lamps: { readonly look: api.ShipLook; readonly sprites: readonly api.LightSprite[] } | null = null;
  private streaks: { readonly of: api.Design; readonly key: string; readonly found: api.EngineStreaks | null } | null = null;
  private shield: { readonly of: api.Design; readonly seconds: number; readonly found: api.ShieldBubble | null } | null = null;
  private readonly offs: (() => void)[] = [];

  constructor(private readonly d: GameLookDeps) {
    const { scene } = d;
    this.pictures = new GamePictures(async (file) => {
      const a = await this.ask<'gamePicture'>({ kind: 'gamePicture', file });
      return a.ok ? a.found : 'refused' in a ? null : undefined;
    }, () => this.picturesCame());
    this.models = new ShipModels(scene, (file) => (file === LOWER_DISPLAY ? this.screenNow()?.lower : null) ?? this.pictures.texture(file, true));
    this.glow = new ShipGlow((file) => this.pictures.texture(file, false), scene.clipPlanes());
    this.modelsOf = new Follower<'gameModels'>({
      host: () => d.host(),
      ask: () => (this.shown ? { kind: 'gameModels' } : null),
      got: (m) => {
        this.models.show(m);
        if (m.missing && !this.warnedModels) d.warn(d.words.noModels);
        this.warnedModels ||= m.missing;
        d.viewport.invalidate();
      },
      failed: (why) => {
        this.models.show(null);
        console.warn(`the game's models couldn't be placed: ${why}`);
      },
    });
    scene.setLooker(this);
    this.offs.push(d.onDraw(() => this.beforeDraw()), scene.onDisplay(() => this.showGroups()));
    this.showGroups();
  }

  /** Whether the ship is drawn so now. */
  get shown(): boolean {
    return this.d.scene.asInGame;
  }

  // ------------------------------------------------------------------ what the scene asks

  of(design: api.Design): ShipDrawing | null {
    const { condition } = this.d.scene;
    const was = this.asked;
    if (was?.design === design && was.condition === condition) return was.drawing;
    let look = was?.design === design ? was.look : null;
    if (was?.design !== design) {
      try {
        look = questions.lookShip(on(design));
      } catch (e) {
        this.d.warn(this.d.words.cantLook(e instanceof Error ? e.message : String(e)));
      }
      // Another design has other rooms round the same eye.
      this.eye.set(NaN, NaN, NaN);
    }
    this.asked = { design, condition, look, drawing: look && this.drawingOf(look, condition) };
    return this.asked.drawing;
  }

  follow(): void {
    this.showGroups();
    this.models.follow();
  }

  // ------------------------------------------------------------------ what the effects' clock asks (effect-clock.ts ShipEffects)

  /** The frame surface effect `effect` shows at the clock's moment; null for one that shows nothing in this condition. */
  frame(effect: number, clock: { readonly step: number; readonly rand: number }): api.ShownEffect | null {
    const design = this.asked?.design;
    if (!design) return null;
    const c = this.d.scene.condition;
    const step = Math.max(0, clock.step), rand = Math.max(0, clock.rand);
    const key = `${c.state}|${step}|${rand}`;
    if (this.frames?.key !== key || this.frames.of !== design) {
      this.frames = { key, of: design, shown: new Map(questions.gameEffects(on(design), c.state, null, { step, rand }).map((e) => [e.effect, e])) };
    }
    return this.frames.shown.get(effect) ?? null;
  }

  /** The picture of an effect's frame as it is mixed in, once it is here: also those of the hull, which the designer never shows. */
  frameTexture(file: string): THREE.Texture | null {
    return this.pictures.texture(file, false);
  }

  /** Something here moves by the clock besides the surface effects: the screens go by the second, and the shield drifts. */
  get moving(): boolean {
    const c = this.d.scene.condition;
    return this.shown && (screensLive(c) || c.state === 'shields');
  }

  pending(): number {
    return this.pictures.pending();
  }

  dispose(): void {
    for (const off of this.offs.splice(0)) off();
    this.modelsOf.stop();
    this.d.scene.setLooker(null);
    this.d.scene.overlays.remove(this.models.group, this.glow.group);
    this.models.dispose();
    this.glow.dispose();
    this.dropScreens();
    this.pictures.dispose();
  }

  // ------------------------------------------------------------------

  private async ask<K extends InteriorKind>(q: InteriorAsk<K>): Promise<InteriorAnswer<K>> {
    return this.d.host().interior<K>(q);
  }

  private drawingOf(look: api.ShipLook, condition: ShipCondition): ShipDrawing {
    while (pool.length < look.lights.length) pool.push(new RoomLight());
    look.lights.forEach((l, i) => pool[i]!.setOnShip(l));
    setShipLamp(look.lamp);
    const by = (list: Uint32Array): ReadonlyMap<number, number> => new Map(Array.from(look.parts, (id, i) => [id, list[i]!]));
    this.outside = by(look.outside);
    this.within = by(look.aboard);
    const live = screensLive(condition);
    return {
      seen: new Set(look.parts),
      other: new Set(look.other),
      pictures: new Map(look.pictures.map((p) => [p.part, live && p.live ? `live:${p.live}` : p.key])),
      // The first light is the outside's, which all that is in no room has; so do the game's parts when they are shown.
      light: (part) => pool[(this.aboard ? this.within : this.outside).get(part) ?? 0]!,
      live: (key) => {
        const s = this.screenNow();
        return !s ? null : key === 'live:alert' ? this.pictures.texture(s.alert, true) : s.mission;
      },
    };
  }

  /** The groups are in the overlays only while the look is on, so that nothing else pays for them. With one texture alone they go too: none of it shows that. */
  private showGroups(): void {
    const { scene } = this.d;
    const shown = this.shown && scene.onlyBy !== 'texture';
    if (shown && !this.models.group.parent) {
      for (const g of [this.models.group, this.glow.group]) {
        scene.overlays.add(g);
        // What happened while they were away.
        (g.userData.onClip as (p: readonly THREE.Plane[]) => void)(scene.clipPlanes());
        (g.userData.onDisplay as ((s: typeof scene.display) => void) | undefined)?.(scene.display);
      }
    } else if (!shown) scene.overlays.remove(this.models.group, this.glow.group);
  }

  private beforeDraw(): void {
    const a = this.asked;
    if (!this.shown || !a?.look) return;
    const { design, condition } = a;
    if (this.modelsFor !== design) {
      this.modelsFor = design;
      // Another file was opened: the furniture of the one before goes at once.
      if (this.modelsHost !== this.d.host()) this.models.show(null);
      this.modelsHost = this.d.host();
      this.modelsOf.changed();
    }
    this.goAboard(design);
    const clock = this.d.clock();
    this.turnScreens(condition, Math.floor(clock.seconds));
    this.light(design, a.look, condition, clock.seconds);
  }

  /** Whether the eye is in a room, asked when it has moved. An orthographic view has no eye in the ship. */
  private goAboard(design: api.Design): void {
    const cam = this.d.viewport.placedCamera();
    const at = new THREE.Vector3().setFromMatrixPosition(cam.matrixWorld);
    if (at.equals(this.eye)) return;
    this.eye.copy(at);
    const aboard = cam instanceof THREE.PerspectiveCamera && questions.lookAboard(on(design), [at.x, at.y, at.z]);
    if (aboard === this.aboard) return;
    this.aboard = aboard;
    this.d.scene.lightShip();
  }

  // ---------------------------------------------------------- the screens

  private screenNow(): Screens | null {
    return this.screens[this.second % 2] ?? this.screens[0] ?? null;
  }

  /** The screens go by whether the second is odd, so two answers do for as long as the condition stays. */
  private turnScreens(c: ShipCondition, second: number): void {
    if (this.screensFor !== c) {
      this.screensFor = c;
      this.dropScreens();
      if (screensLive(c)) void this.askScreens(c);
      this.picturesCame();
    }
    const was = this.screenNow();
    this.second = second;
    if (this.screenNow() !== was) this.picturesCame();
  }

  private async askScreens(c: ShipCondition): Promise<void> {
    let tries = 0;
    for (const odd of [0, 1]) {
      let a: InteriorAnswer<'gameScreens'>;
      do a = await this.ask<'gameScreens'>({ kind: 'gameScreens', alert: c.alert, damage: lostIn(c), seconds: odd });
      while (!a.ok && 'stale' in a && this.screensFor === c && ++tries < 10 && (await nextStep(this.d.host())));
      if (this.screensFor !== c) return;
      if (!a.ok) return console.warn(`the ship's screens couldn't be drawn: ${'refused' in a ? a.refused : 'the document has gone'}`);
      const { alert, mission, lower } = a.found;
      this.screens[odd] = { alert, mission: mission && pixelTexture(mission, true), lower: lower && pixelTexture(lower, true) };
      this.picturesCame();
    }
  }

  private dropScreens(): void {
    for (const s of this.screens) {
      s?.mission?.dispose();
      s?.lower?.dispose();
    }
    this.screens = [null, null];
  }

  /** The parts and the models show the pictures there are now. */
  private picturesCame(): void {
    if (this.shown) this.d.scene.texturesArrived();
    this.models.picturesChanged();
    this.d.viewport.invalidate();
  }

  // ---------------------------------------------------------- what glows

  private light(design: api.Design, look: api.ShipLook, c: ShipCondition, seconds: number): void {
    const cam = this.d.viewport.placedCamera();
    if (this.lamps?.look !== look) this.lamps = { look, sprites: look.sprites.filter((s) => s.file !== IDLE_GLOW) };
    const [x, y, z] = [2, 6, 10].map((i) => -cam.matrixWorldInverse.elements[i]!) as [number, number, number];
    const key = `${c.state}|${x}|${y}|${z}`;
    if (this.streaks?.of !== design || this.streaks.key !== key) this.streaks = { of: design, key, found: questions.gameStreaks(on(design), c.state, [x, y, z]) };
    if (c.state !== 'shields') this.shield = null;
    else if (this.shield?.of !== design || this.shield.seconds !== seconds) this.shield = { of: design, seconds, found: questions.gameShield(on(design), seconds) };
    this.glow.show({ sprites: this.lamps.sprites, streaks: this.streaks.found, shield: this.shield?.found ?? null });
    this.glow.place(cam, this.d.viewport.gl?.domElement.height ?? 0);
  }
}

/** Resolves true once the document the page shows has moved on, or after a while without. */
function nextStep(host: DocumentHost): Promise<boolean> {
  return new Promise((done) => {
    const off = host.onChange(() => end());
    const late = setTimeout(() => end(), 1_000);
    const end = (): void => {
      off();
      clearTimeout(late);
      done(true);
    };
  });
}

// SPDX-License-Identifier: MIT
// The view's surface effect clock (Surface A Task 6, design 2026-12-14 §5.5). Effects always draw; paused (the default) each shows its first frame, and playing runs the game's clock:
// core's stepEffectClock and effectImage, 6 frames a second, the sequential and random frames as the game's designer
// picks them. The view draws on demand, never in a loop: after each draw the ticker schedules one wake at the next step
// of the clock, and only while playing, the tab is shown and an effect face is in sight, so an idle view stays idle.
//
// Live alternates Low and High by the second as the game's designer does; which second starts Low is Drydock's own
// alignment (core's oddSecond: whole Unix seconds), where the game counts its seconds on a timer from the machine's boot
// (AuElapsedTimer::CurrentSecIsOdd, OpenShoresMain@1c4a45c src/lib/util/auelapsedtimer.h:93-98, 281-284), so in game the
// switch falls at a phase of the second that differs from machine to machine. The state is the view's, never saved.
//
// Prior art: editors that pause animated materials by default and draw on demand, with a timer that wakes for the next
// keyframe only (not a requestAnimationFrame loop), and that stop while the window is hidden.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import type { LibraryTextureAnswer } from '../../shared/library-texture';
import { EffectFrames } from './effect-frames';
import type { ShipScene } from './ship-scene';
import type { ActionRegistry } from '../actions/registry';

/** The sequential frame (0-5) the game's clock is on at `ms`: core's clock stepped from nowhere, its dice unused. */
function stepAt(ms: number): number {
  return api.stepEffectClock({ step: -1, rand: -1 }, ms, () => 0).step;
}

/** Ms from `ms` to the first ms whose sequential frame differs: the next step of the clock (67 from 1,100). */
export function msToNextStep(ms: number): number {
  const k = stepAt(ms);
  const base = ms - (((ms % 1000) + 1000) % 1000);
  let next = base + Math.ceil(((k + 1) * 1000) / api.EFFECT_FRAMES_PER_SEC);
  // The float rounding of the game's clock decides the exact ms: walk to it.
  while (next - 1 > ms && stepAt(next - 1) !== k) next--;
  while (stepAt(next) === k) next++;
  return Math.max(1, next - ms);
}

export class EffectTicker {
  private c: api.EffectClock = api.EFFECT_CLOCK_START;
  /** The time the clock was last read at (tick). */
  private ms = 0;
  private st: api.EffectState = 'live';
  private on = false;
  private timer: ReturnType<typeof setTimeout> | null = null;

  /**
   * `aerialPlatform`, when given, says whether the open design is an aerial platform, whose maneuver drive the game's
   * designer holds at Low (core's effectImage; final review I5).
   */
  constructor(private readonly o: { now(): number; roll(): number; visible(): boolean; anyEffectInSight(): boolean; invalidate(): void; aerialPlatform?(): boolean }) {}

  /** How the effects show: the view's, never saved; Live on load. A change draws once. */
  get state(): api.EffectState {
    return this.st;
  }
  set state(s: api.EffectState) {
    if (s === this.st) return;
    this.st = s;
    this.o.invalidate();
  }

  /** Whether the clock runs (Settings.effectsPlay). A change draws once; pausing drops a wake already scheduled. */
  get playing(): boolean {
    return this.on;
  }
  set playing(on: boolean) {
    if (on === this.on) return;
    this.on = on;
    if (!on) this.cancel();
    this.o.invalidate();
  }

  /** The time the last tick read, in seconds of the day; 0 while paused. */
  get seconds(): number {
    return this.on ? (this.ms / 1000) % 86_400 : 0;
  }

  /** The clock as the last tick read it. */
  get clock(): api.EffectClock {
    return this.c;
  }

  /**
   * Reads the time once and steps the clock to it: called once before each draw, so every effect in the draw shows the
   * same step (the game's designer reads its clock once per frame too, DaDesigner::AnimateEffectTextures).
   */
  tick(): void {
    if (!this.on) return;
    this.ms = this.o.now();
    this.c = api.stepEffectClock(this.c, this.ms, () => this.o.roll());
  }

  /** The file each effect shows at the last tick: the first frame (step 0, rand 0, an even second) when paused. */
  frame(effect: number): string | null {
    const design = { aerialPlatform: this.o.aerialPlatform?.() === true };
    if (!this.on) return api.effectImage(effect, this.st, api.EFFECT_CLOCK_START, 0, design);
    return api.effectImage(effect, this.st, this.c, this.ms, design);
  }

  /** Called on each draw: when playing, visible and an effect face is in sight, schedules one invalidate at the next step boundary (ms to the next 1/6 s); else nothing. */
  afterDraw(): void {
    if (!this.on || this.st === 'off' || this.timer !== null || !this.o.visible() || !this.o.anyEffectInSight()) return;
    this.timer = setTimeout(() => {
      this.timer = null;
      this.o.invalidate();
    }, msToNextStep(this.o.now()));
  }

  /** Drops a wake scheduled; nothing more is drawn by the ticker. */
  dispose(): void {
    this.cancel();
  }

  private cancel(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
  }
}

/** The ship as the look "As in game" draws it now (view/game-look.ts): which frames its effects show, in place of the designer's. */
export interface ShipEffects {
  frame(effect: number, clock: api.EffectClock): { readonly file: string; readonly lit: boolean } | null;
  frameTexture(file: string): THREE.Texture | null;
  /** Something besides the surface effects goes by the clock. */
  readonly moving: boolean;
  pending(): number;
}

/** What viewEffects reads of the view. */
export interface EffectViewDeps {
  scene: Pick<ShipScene, 'setEffectSource' | 'refreshEffects' | 'effectMeshes'>;
  viewport: { invalidate(): void; placedCamera(): THREE.Camera; readonly isShown: boolean; onAfterRender(fn: () => void): () => void };
  /** Called before each draw, with the camera placed (ViewPane.onDraw). */
  onDraw(fn: () => void): () => void;
  /** A frame file's pixels from the document worker (DocumentHost.effectFrame). */
  fetch(file: string): Promise<LibraryTextureAnswer>;
  /**
   * Whether the open design is an aerial platform (core's render/effect-clock.ts isAerialPlatform). The app opens no
   * building yet (the api refuses them until buildings are supported), so app.ts gives none and this is always false.
   */
  aerialPlatform?(): boolean;
  /** The ship in the look "As in game"; null while the view has another. */
  ship?(): ShipEffects | null;
}

/**
 * Wires the effects into the view: the frames come from the worker (EffectFrames), each effect material takes the
 * frame the ticker says before each draw (a uniform swap), and after each draw the ticker may schedule the next. The
 * dice are Math.random scaled to 0-5: the game's rule, not its sequence, is what matters (design §5.5).
 */
export function viewEffects(d: EffectViewDeps): { ticker: EffectTicker; frames: EffectFrames; dispose(): void } {
  const frustum = new THREE.Frustum();
  const m = new THREE.Matrix4();
  const inSight = (): boolean => {
    if (d.ship?.()?.moving) return true;
    const cam = d.viewport.placedCamera();
    cam.updateMatrixWorld();
    frustum.setFromProjectionMatrix(m.multiplyMatrices(cam.projectionMatrix, cam.matrixWorldInverse));
    return d.scene.effectMeshes().some((mesh) => frustum.intersectsObject(mesh));
  };
  const frames = new EffectFrames({
    fetch: (f) => d.fetch(f),
    arrived: () => {
      if (d.scene.refreshEffects()) d.viewport.invalidate();
    },
  });
  const ticker = new EffectTicker({
    now: () => Date.now(),
    roll: () => Math.min(5, Math.floor(Math.random() * api.EFFECT_FRAMES_PER_SEC)),
    visible: () => d.viewport.isShown && (typeof document === 'undefined' || document.visibilityState !== 'hidden'),
    anyEffectInSight: inSight,
    invalidate: () => d.viewport.invalidate(),
    ...(d.aerialPlatform ? { aerialPlatform: d.aerialPlatform } : {}),
  });
  // The frames an effect can show, asked together the first time the effect is: so playing never waits on a frame.
  const asked = new Set<number>();
  const preload = (e: number): void => {
    if (asked.has(e)) return;
    asked.add(e);
    for (const st of ['high', 'low'] as const) {
      for (let k = 0; k < api.EFFECT_FRAMES_PER_SEC; k++) {
        const f = api.effectImage(e, st, { step: k, rand: k }, 0);
        if (f) frames.texture(f);
      }
    }
  };
  // The last frame each effect drew: kept while the next is still on its way, so the effect never blinks off.
  const last = new Map<number, THREE.Texture>();
  /** What a ship's own frames were drawn with last, kept as `last` is. */
  const lastOnShip = new Map<string, THREE.Texture>();
  const shipFrame = (s: ShipEffects, e: number) => (ticker.state === 'off' ? null : s.frame(e, ticker.playing ? ticker.clock : api.EFFECT_CLOCK_START));
  d.scene.setEffectSource({
    texture: (e) => {
      const ship = d.ship?.();
      if (ship) {
        const f = shipFrame(ship, e);
        if (!f) return null;
        const kind = `${e}|${f.lit}`;
        const t = ship.frameTexture(f.file) ?? lastOnShip.get(kind) ?? null;
        if (t) lastOnShip.set(kind, t);
        return t;
      }
      preload(e);
      const f = ticker.frame(e);
      if (!f) return null;
      const t = frames.texture(f) ?? last.get(e) ?? null;
      if (t) last.set(e, t);
      return t;
    },
    lit: (e) => {
      const ship = d.ship?.();
      return ship ? shipFrame(ship, e)?.lit === true : false;
    },
    pending: () => frames.pending() + (d.ship?.()?.pending() ?? 0),
  });
  const offDraw = d.onDraw(() => {
    ticker.tick();
    d.scene.refreshEffects();
  });
  const offAfter = d.viewport.onAfterRender(() => ticker.afterDraw());
  return {
    ticker,
    frames,
    dispose: () => {
      offDraw();
      offAfter();
      ticker.dispose();
      d.scene.setEffectSource(null);
    },
  };
}

/** Registers view.animateEffects: Play or Pause, the effectsPlay setting (a key the user binds; the menu's checkbox goes through main). */
export function registerEffectActions(r: ActionRegistry, d: { playing(): boolean; setPlaying(on: boolean): void }): () => void {
  return r.register('view.animateEffects', { whileBusy: true, run: () => d.setPlaying(!d.playing()) });
}

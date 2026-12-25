// SPDX-License-Identifier: MIT
// A door's or landing gear's states shown in the view without touching the design (door builder plan, Task 12; landing
// gear since the texture plan's Task 10): the slider picks a stored state and the scene draws that state's mesh in the
// part's place (ShipScene.setStatePreview); Play runs the door open and closed, or the gear up and down, at the game's
// timing. The design, its undo history and its saved bytes never change: the
// preview is in the scene only, and clear() puts the door back as stored. One per page (so one per tab); the Model
// workspace stops it on any step, a selection away from the door, Tab, another tool, the tab hidden or left, and
// another design.
//
// The game steps a moving door through its stored states only, one every 50 ms (DaSc::AnimateRenderStates,
// OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:17074-17077, skipping states not stored at
// :17113-17131), and landing gear the same way (OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:17170-17225);
// a state stored empty counts as there and draws nothing. The door's collision box is drawn by the door
// marks (door-marks.ts), shown whenever the door is selected, so the preview draws none of its own.
//
// Prior art: Blender's timeline scrubbing (a preview of animated state that leaves the scene data alone) and its
// Play/Stop toggle.
import * as api from '@drydock-soh/core/api';
import { questions } from '../../shared/questions';
import type { StateDrawing } from './ship-scene';

/** A repeating timer: window.setInterval in the app, a fake in tests. The answer stops it. */
export interface Clock {
  every(ms: number, fn: () => void): () => void;
}

/** The game's step: one stored state each 50 ms (DaSc::AnimateRenderStates, above). */
export const PLAY_STEP_MS = 50;
/** How long Play holds the door open before running it back. */
export const PLAY_HOLD_MS = 1000;
/** Door states 0 Closed to 10 Open, and gear states 0 Extended to 10 Retracted: the motion states the slider stops at
 * (AuScDoor's and AuScLandingGear's states, OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.h:4501-4519 and
 * 4823-4839). */
const LAST_MOTION_STATE = 10;

/** Which part the preview shows: a door or landing gear. */
export type StateKind = 'door' | 'gear';

/**
 * The motion state `state` moves as. A door: Stuck Closed (11) and Locked Closed (13) as Closed, Stuck Open (12) and
 * Locked Open (14) as Open (DaSc::AnimateRenderStates, OpenShoresMain@ae5f268
 * src/lib/atom/entities/vehicles/dasc.cpp:17098-17101). Landing gear: Stuck Extended (11) as Extended, Stuck Retracted
 * (12) as Retracted; gear has no locked states (OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:17185-17190).
 * The others as themselves. Where the slider's thumb sits for a part stored at one of them.
 */
export function motionStateOf(state: number, kind: StateKind = 'door'): number {
  if (kind === 'gear') return state === 11 ? 0 : state === 12 ? LAST_MOTION_STATE : state;
  return state === 11 || state === 13 ? 0 : state === 12 || state === 14 ? LAST_MOTION_STATE : state;
}

/**
 * Where the slider's thumb sits for `state` among `stops` (an index): a stop at its own place; a stuck or locked state
 * at the stop it moves as (motionStateOf), or the stored stop nearest it when that one isn't stored (the lower on a
 * tie); the start with no stops or no state. The label still names `state` itself.
 */
export function thumbOf(stops: readonly number[], state: number | null, kind: StateKind = 'door'): number {
  if (state === null || stops.length === 0) return 0;
  const want = motionStateOf(state, kind);
  let best = 0;
  for (let i = 1; i < stops.length; i++) if (Math.abs(stops[i]! - want) < Math.abs(stops[best]! - want)) best = i;
  return best;
}

/** What draws the preview: the page's ShipScene and its viewport. */
export interface StatePreviewTarget {
  /** Draws `shown` in part `id`'s place; null puts the part back. */
  setStatePreview(id: number, shown: StateDrawing | null): void;
  invalidate(): void;
}

/** The page's window.setInterval as a Clock. */
export const windowClock: Clock = {
  every(ms, fn) {
    const t = window.setInterval(fn, ms);
    return () => window.clearInterval(t);
  },
};

/** State `state` of part `id` as the view draws it, with its own seam lines for the wireframe, worked out once and only when asked for. */
export function stateDrawing(design: api.Design, id: number, state: number): StateDrawing | null {
  const on = { design, companion: api.EMPTY_COMPANION };
  const drawn = questions.drawPart(on, id, state);
  let wire: ReturnType<typeof questions.wireEdges> | undefined;
  return drawn && { ...drawn, state, wire: () => (wire === undefined ? (wire = questions.wireEdges(on, id, state)) : wire) };
}

export class DoorPreview {
  private design: api.Design | null = null;
  private door: number | null = null;
  private partKind: StateKind | null = null;
  private info: api.StoredStates | null = null;
  private slider: number | null = null;
  private stored: number | null = null;
  private list: number[] = [];
  private empty = new Set<number>();
  /** What draws each state shown so far: Play goes through them again and again. */
  private drawings = new Map<number, StateDrawing | null>();
  /** The state drawn in the door's place now; null while the door shows as stored. */
  private drawn: number | null = null;
  private stopClock: (() => void) | null = null;
  /** Whether something else's drawing stands in the part's place (place). */
  private placed = false;
  private readonly listeners = new Set<() => void>();

  constructor(
    private readonly target: StatePreviewTarget,
    private readonly clock: Clock,
  ) {}

  /** The door or landing gear shown, or null. */
  get id(): number | null {
    return this.door;
  }

  /** Whether the part shown is a door or landing gear; null with none shown. */
  get kind(): StateKind | null {
    return this.partKind;
  }

  /** The slider's state: the door's stored state until one is picked (a stuck or locked one included). */
  get state(): number | null {
    return this.slider;
  }

  /** The door's stored state, as the design holds it. */
  get storedState(): number | null {
    return this.stored;
  }

  /** The part's stored states, its stored state and what Finalize leaves (api.storedStates), as shown; null with none shown. */
  get storedStates(): api.StoredStates | null {
    return this.info;
  }

  /** The state drawn in the door's place now (Play's frame while it runs); null while the door shows as stored. */
  get frame(): number | null {
    return this.drawn;
  }

  get playing(): boolean {
    return this.stopClock !== null;
  }

  /** The slider's stops: the door's stored states 0 to 10, in order. */
  get stops(): readonly number[] {
    return this.list;
  }

  /** Whether stored state `state` has no faces: it draws nothing, as in the game. */
  isEmpty(state: number): boolean {
    return this.empty.has(state);
  }

  /**
   * Door or landing gear `id` of `d` at its stored state, the slider's stops its stored states 0-10. Whatever was shown
   * before (another part, or this one in a state) is put back first, and Play stops. Neither: nothing shown.
   */
  show(d: api.Design, id: number): void {
    this.reset();
    const info = api.storedStates(d, id);
    if (!info) return this.tell();
    this.design = d;
    this.door = id;
    this.partKind = info.kind;
    this.info = info;
    this.list = info.states.filter((s) => s.state <= LAST_MOTION_STATE).map((s) => s.state);
    this.empty = new Set(info.states.filter((s) => s.empty).map((s) => s.state));
    this.stored = info.current;
    // A part stored stuck or locked (11-14) starts there, named so, though the slider stops only at 0-10.
    this.slider = this.list.includes(info.current) || info.current > LAST_MOTION_STATE ? info.current : (this.list[0] ?? null);
    this.tell();
  }

  /** The slider at stored state `state`: the scene draws it in the door's place. A state not among the stops is ignored. */
  setState(state: number): void {
    if (this.door === null || !this.list.includes(state)) return;
    this.halt();
    this.slider = state;
    this.draw(state);
    this.tell();
  }

  /**
   * Runs the door from Closed to Open through its stored states, one each PLAY_STEP_MS, holds it open PLAY_HOLD_MS, runs
   * it back to Closed, then shows the slider's state. Playing already: it starts again from Closed.
   */
  play(): void {
    if (this.door === null || this.list.length === 0) return;
    this.halt();
    const hold = Math.round(PLAY_HOLD_MS / PLAY_STEP_MS);
    const frames: (number | 'hold')[] = [...this.list, ...Array<'hold'>(hold).fill('hold'), ...this.list.slice(0, -1).reverse()];
    let i = 0;
    this.draw(frames[0] as number);
    this.stopClock = this.clock.every(PLAY_STEP_MS, () => {
      i++;
      if (i >= frames.length) return this.stop();
      const f = frames[i]!;
      if (f === 'hold') return;
      this.draw(f);
      this.tell();
    });
    this.tell();
  }

  /** Ends Play at once: the slider's state shows, as it was before Play. */
  stop(): void {
    if (!this.halt()) return;
    this.settle();
    this.tell();
  }

  /**
   * Draws `shown` in part `id`'s place, when it is the one shown: folding gear with its pieces where a drag or a time
   * between the states has them (view/gear-view.ts). Play stops and no listener is told. Null shows the slider's state
   * again. Any other draw here, and clearing, take its place.
   */
  place(id: number, shown: StateDrawing | null): void {
    if (this.door !== id) return;
    this.halt();
    if (!shown) {
      if (!this.placed) return;
      this.placed = false;
      this.drawn = null;
      this.target.setStatePreview(id, null);
      this.settle();
    } else {
      this.placed = true;
      this.drawn = null;
      this.target.setStatePreview(id, shown);
    }
    this.target.invalidate();
  }

  /** The scene back to the door's stored state, Play stopped, no door shown. */
  clear(): void {
    if (this.door === null && !this.playing) return;
    this.reset();
    this.tell();
  }

  /** Calls `fn` on each change: a door shown or cleared, the slider moved, Play started, stepped or stopped. The answer stops it. */
  onState(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  /** Stops the clock; whether it was running. */
  private halt(): boolean {
    if (!this.stopClock) return false;
    this.stopClock();
    this.stopClock = null;
    return true;
  }

  /** After Play: the slider's state when it differs from the stored one, else the door as stored. */
  private settle(): void {
    if (this.slider !== null && this.slider !== this.stored) this.draw(this.slider);
    else this.undraw();
  }

  private draw(state: number): void {
    if (this.door === null || this.design === null) return;
    let shown = this.drawings.get(state);
    if (shown === undefined) this.drawings.set(state, (shown = stateDrawing(this.design, this.door, state)));
    if (!shown) return;
    this.placed = false;
    this.drawn = state;
    this.target.setStatePreview(this.door, shown);
    this.target.invalidate();
  }

  private undraw(): void {
    if (this.door === null || (this.drawn === null && !this.placed)) return;
    this.drawn = null;
    this.placed = false;
    this.target.setStatePreview(this.door, null);
    this.target.invalidate();
  }

  private reset(): void {
    this.halt();
    this.undraw();
    this.design = null;
    this.door = null;
    this.partKind = null;
    this.info = null;
    this.slider = null;
    this.stored = null;
    this.list = [];
    this.empty = new Set();
    this.drawings = new Map();
  }

  private tell(): void {
    for (const fn of [...this.listeners]) fn();
  }
}

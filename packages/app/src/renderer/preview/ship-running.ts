// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// The running ship over the page's own scene: nothing is built twice. It hides what the ship doesn't have, draws doors, gear and
// lift cars as they stand now (ShipScene.setStanding, setPlace), and puts away what belongs to the editor.
//
// The right answer: the leaf's picture goes through its stored states, one every 50 ms (DaSc::AnimateRenderStates,
// OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:17515-17690; door-preview.ts does the same for a door played in
// the editor). The time is the ship's, so a leaf stands still with it.
import type * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import type { PreviewEntered, PreviewFrame } from '@drydock-soh/core-rs';
import { questions } from '../../shared/questions';
import { motionStateOf, PLAY_STEP_MS, type StateKind } from '../view/door-preview';
import type { ShipScene } from '../view/ship-scene';
import { threeOf } from './between';

/** A door or gear: what it stores, and the state its picture has got to. */
interface Moving {
  readonly kind: StateKind;
  /** The states it stores, and those of them with faces. */
  readonly stored: ReadonlySet<number>;
  readonly drawn: ReadonlySet<number>;
  /** The state the design has it in, which the scene's own mesh shows. */
  readonly current: number;
  /** m_DoorRenderState or m_LandingGearRenderState; null before the first. */
  picture: number | null;
  target: number;
}

export class ShipRunning {
  private readonly moving = new Map<number, Moving>();
  /** The doors and gear whose picture isn't yet what they are. */
  private readonly going = new Set<number>();
  private readonly cars = new Map<string, THREE.Matrix4>();
  /** The ship's time when the pictures last went on by a state (m_RenderStateTime). */
  private stepped = 0;

  /** `design`: the one the run was made from, which the scene shows and goes on showing (StepGate.hold). */
  constructor(
    protected readonly scene: ShipScene,
    protected readonly design: api.Design,
  ) {}

  /**
   * Hides `entered.dropped`, and what the user hid themselves shows: the game draws it. The cut, X-Ray, wireframe, the grid, the outlines, the
   * handles and the pictures go for as long as it runs, by a switch each and not by a change of the user's setting, so that `end` has only to turn them back.
   */
  begin(entered: PreviewEntered): void {
    this.scene.beginRun(entered.dropped);
    for (const c of entered.liftCars) this.cars.set(carKey(c.lift, c.stop), threeOf(c.place));
    this.stepped = entered.frame.now;
  }

  /** The doors, gear and lifts that changed; the first frame has them all. */
  follow(frame: PreviewFrame): void {
    frame.doors.forEach((id, i) => this.head(id, frame.doorStates[i]!));
    frame.gear.forEach((id, i) => this.head(id, frame.gearStates[i]!));
    frame.lifts.forEach((id, i) => {
      const at = this.cars.get(carKey(id, frame.liftStops[i]!));
      if (at) this.scene.setPlace(id, at);
    });
    // One state each 50 ms, and one alone after a longer wait, as the game's clock starts afresh at each.
    if (frame.now - this.stepped < PLAY_STEP_MS) return;
    this.stepped = frame.now;
    for (const id of [...this.going]) this.goOn(id);
  }

  /** The part a ray meets as drawn now (a leaf where it stands, not as stored), and where; null for none. */
  partAt(ray: THREE.Ray): { readonly part: number; readonly distance: number } | null {
    return this.scene.runHit(ray);
  }

  /** Puts the scene back as it was. It is called after a `begin` that failed too, and must not throw. */
  end(): void {
    this.moving.clear();
    this.going.clear();
    this.scene.endRun();
  }

  /** Part `id` is in state `state` now: its picture is there at once the first time, and on its way after that. */
  private head(id: number, state: number): void {
    const m = this.movingOf(id);
    if (!m) return;
    m.target = state;
    if (m.picture === null) this.show(id, m, state);
    else if (m.picture !== state) this.going.add(id);
  }

  private movingOf(id: number): Moving | null {
    const had = this.moving.get(id);
    if (had) return had;
    const info = api.storedStates(this.design, id);
    if (!info) return null;
    const m: Moving = {
      kind: info.kind,
      stored: new Set(info.states.map((s) => s.state)),
      drawn: new Set(info.states.filter((s) => !s.empty).map((s) => s.state)),
      current: info.current,
      picture: null,
      target: info.current,
    };
    this.moving.set(id, m);
    return m;
  }

  /** The picture's next state on its way: the next one stored, up or down; at the end the state itself, locked or stuck (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:17544-17586). */
  private goOn(id: number): void {
    const m = this.moving.get(id)!;
    const to = motionStateOf(m.target, m.kind);
    let at = motionStateOf(m.picture ?? m.target, m.kind);
    const way = Math.sign(to - at);
    if (way !== 0) for (at += way; at !== to && !m.stored.has(at); ) at += way;
    const next = at === to ? m.target : at;
    if (next === m.target) this.going.delete(id);
    this.show(id, m, next);
  }

  private show(id: number, m: Moving, state: number): void {
    m.picture = state;
    const at = shownState(m, state);
    // The scene's own mesh is the part in the state the design has it in, when it has faces for that.
    if (at !== null && at === m.current) this.scene.setStanding(id, null);
    else this.scene.setStanding(id, at ?? NOTHING, () => (at === null ? null : questions.drawPart({ design: this.design, companion: api.EMPTY_COMPANION }, id, at)));
  }
}

/** No state's number: a part that shows nothing. */
const NOTHING = -1;
const carKey = (lift: number, stop: string): string => `${lift}|${stop}`;

/**
 * Which of a part's stored meshes shows for state `s`, null for none: its own; for a locked or stuck one the Closed or Open one's; for a
 * missing one between them the nearest before it; for a missing Open (or Retracted) nothing (RenderDoorVAOs and RenderLandingGearVAOs,
 * OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:13760-13781, :13958-13977, and :3789-3796). The core has the same rule for its pictures (render/scene.rs shown_door_state).
 */
export function shownState(m: Pick<Moving, 'kind' | 'drawn'>, s: number): number | null {
  if (m.drawn.has(s)) return s;
  const as = motionStateOf(s, m.kind);
  if (as === 10) return m.drawn.has(10) ? 10 : null;
  for (let k = as; k >= 0; k--) if (m.drawn.has(k)) return k;
  return null;
}

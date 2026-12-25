// SPDX-License-Identifier: MIT
// A lift's car at another stop than the design's (Show the car here). The ship's own drawing has it at the stop the design
// stores, as on every tab; the file keeps its faces in the stops' own frame, by the ship's middle, so here they are drawn
// where the asked stop puts them. The game draws no travel, and the design is never changed: the car is a state preview of
// its part (ShipScene.setStatePreview).
import * as api from '@drydock-soh/core/api';
import type { LinkView } from '../../shared/interior-protocol';
import { placed } from '../../shared/joint-math';
import { questions } from '../../shared/questions';
import { stateDrawing } from '../view/door-preview';
import type { StateDrawing } from '../view/ship-scene';
import type { InteriorDeps } from './deps';

const OWNER = 'lift';

export class LiftCars {
  private static readonly all = new WeakMap<InteriorDeps, LiftCars>();
  static of(d: InteriorDeps): LiftCars {
    let c = LiftCars.all.get(d);
    if (!c) LiftCars.all.set(d, (c = new LiftCars(d)));
    return c;
  }

  /** The stop each lift's car is asked to be at, by the lift's key: the stop's number in its list. */
  private readonly asked = new Map<string, number>();
  private links: readonly LinkView[] = [];
  private readonly stored = new WeakMap<api.Design, Map<number, number>>();
  private drawn = new Set<number>();
  private readonly listeners = new Set<() => void>();

  private constructor(private readonly d: InteriorDeps) {}

  /** The stop the car of lift `l` is drawn at. */
  stop(l: LinkView): number {
    const n = this.asked.get(l.key);
    return n !== undefined && n < l.at.length ? n : this.storedStop(l);
  }
  /** The stop the design has the car at: the one that puts its faces where the ship draws them. */
  private storedStop(l: LinkView): number {
    const { design } = this.d.host();
    if (l.part === null || !api.getPart(design, l.part)) return 0;
    let of = this.stored.get(design);
    if (!of) this.stored.set(design, (of = new Map()));
    let n = of.get(l.part);
    if (n === undefined) {
      const on = { design, companion: api.EMPTY_COMPANION };
      const [own, drawn] = [questions.drawPart(on, l.part, api.LIFT_STATES.Car)?.position, questions.drawPart(on, l.part, null)?.position];
      const first = own && drawn ? l.at.findIndex((m) => placed(m, [own[0]!, own[1]!, own[2]!], 1).every((x, i) => Math.abs(x - drawn[i]!) < 0.01)) : 0;
      of.set(l.part, (n = Math.max(0, first)));
    }
    return n;
  }
  show(l: LinkView, stop: number): void {
    this.asked.set(l.key, stop);
    this.draw(this.links);
    for (const fn of [...this.listeners]) fn();
  }
  onShown(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  /** Draws the cars asked to be at a stop: after each step, as a step puts a part's own drawing back. */
  draw(links: readonly LinkView[]): void {
    this.links = links;
    const { scene, shown, viewport } = this.d.ctx.view;
    const { design } = this.d.host();
    const away = shown.snapSkip();
    const now = new Set<number>();
    for (const l of links) {
      if (l.kind !== 'lift' || l.part === null || away.has(l.part) || !this.asked.has(l.key)) continue;
      const car = api.getPart(design, l.part) ? stateDrawing(design, l.part, api.LIFT_STATES.Car) : null;
      if (!car) continue;
      scene.setStatePreview(l.part, at(car, l.at[this.stop(l)]!), OWNER);
      now.add(l.part);
    }
    for (const id of this.drawn) if (!now.has(id)) scene.setStatePreview(id, null, OWNER);
    if (now.size || this.drawn.size) viewport.invalidate();
    this.drawn = now;
  }
  dispose(): void {
    for (const id of this.drawn) this.d.ctx.view.scene.setStatePreview(id, null, OWNER);
    this.drawn = new Set();
    LiftCars.all.delete(this.d);
  }
}

/** A drawing put where the frame `m` puts its own. */
function at(a: StateDrawing, m: api.Mat4): StateDrawing {
  const moved = (v: Float32Array, w: 0 | 1): Float32Array => {
    const out = new Float32Array(v.length);
    for (let i = 0; i + 2 < v.length; i += 3) out.set(placed(m, [v[i]!, v[i + 1]!, v[i + 2]!], w), i);
    return out;
  };
  return { ...a, position: moved(a.position, 1), normal: moved(a.normal, 0) };
}

// SPDX-License-Identifier: MIT
// The Firing Point tool: the next click on the ship is where the station of ToolWith.part fires from. It goes with the part
// clicked, which is what one sees there, glass as well: before the click it lights up with its name, a dot where the point would be and a line to it
// from the station. The key for the part behind goes on to the next. Esc keeps the old point.
import * as api from '@drydock-soh/core/api';
import { questions } from '@drydock-soh/core-rs';
import { withKeys } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { seenAlong, type PartHit } from '../view/landing';
import { rowOf } from '../view/part-rows';
import type { InteriorDeps, Px } from './deps';
import { INK, Sketchpad } from './draw';
import { firingLine } from './firing-marks';
import { showPointerHint } from './hands/line';
import { behindAt } from './land-aim';
import { objectName } from './things/attach-tool';
import { setFiringPoint } from './things/firing-row';
import type { InteriorTool } from './tools';

class FiringTool implements InteriorTool {
  readonly panel = null;
  private readonly station: number | null;
  private readonly pad: Sketchpad;
  /** The part that is lit. */
  private lit: number | null = null;
  private said: string | null = null;
  private last: Px | null = null;

  constructor(private readonly d: InteriorDeps) {
    this.station = d.state.toolWith.part ?? null;
    this.pad = new Sketchpad(d, 'firing point at the pointer', { fill: INK.hot });
    this.show(d.ctx.view.pointer ?? null);
  }

  prompt(): string {
    return TEXT.interior.firing.prompt;
  }
  hover(px: Px): void {
    this.show(px);
  }
  left(): void {
    this.show(null);
  }
  name(px: Px): string | null {
    const { hit } = this.at(px);
    return hit && objectName(this.d, hit.part);
  }
  click(px: Px): boolean {
    const { d, station } = this;
    if (station === null) return false;
    const { hit } = this.at(px);
    if (!hit) {
      d.ctx.status(TEXT.interior.firing.nowhere);
      return true;
    }
    d.state.openTool(null);
    void setFiringPoint(d, station, { at: hit.point, part: hit.part });
    return true;
  }
  update(what: Parameters<NonNullable<InteriorTool['update']>>[0]): void {
    if (!what.has('design')) return;
    if (this.station === null || rowOf(this.d.host().design, this.station) === null) return this.d.state.openTool(null);
    this.lit = null;
    this.show(this.last);
  }
  dispose(): void {
    this.say(null);
    this.pad.dispose();
  }

  /** What one sees at `px`, or what the key went on to behind it; `more`: whether there is anything else along the line. */
  private at(px: Px): { readonly hit: PartHit | null; readonly more: boolean } {
    const { view } = this.d.ctx;
    const met = seenAlong(view.scene, view.viewport.ray(px), view.shown.snapSkip());
    return { hit: met[behindAt(px) % (met.length || 1)] ?? null, more: met.length > 1 };
  }
  private show(px: Px | null): void {
    const { d } = this;
    this.last = px;
    const { hit, more } = px ? this.at(px) : { hit: null, more: false };
    const part = hit?.part ?? null;
    if (part !== this.lit) this.pad.fillFaces(part === null ? null : Float32Array.from(questions.corners({ design: d.host().design, companion: api.EMPTY_COMPANION }, part)));
    this.lit = part;
    this.pad.lines(hit && this.station !== null ? firingLine(d, this.station, hit.point, INK.hot) : []);
    this.pad.dots(hit ? [{ at: hit.point, color: INK.hot }] : []);
    this.say(hit && [objectName(d, hit.part), ...(more ? [withKeys(TEXT.interior.hands.behind, d.ctx.keymap())] : [])].join('. '));
  }
  private say(words: string | null): void {
    if (words !== this.said) showPointerHint(this.d, (this.said = words));
  }
}

export const firingTool = (d: InteriorDeps): InteriorTool => new FiringTool(d);

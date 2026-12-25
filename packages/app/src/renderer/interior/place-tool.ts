// SPDX-License-Identifier: MIT
// Block: a box, a round or a domed room or a ball of a size, placed with a click on a level plane: the floor shown, that of the
// picked room, else the ship's zero height. It is drawn at the pointer before the click.
import * as api from '@drydock-soh/core/api';
import { FittedSizes } from './players';
import { TEXT } from '../../shared/text';
import { FEET_PER_METER } from '../../shared/grid-snap';
import type { InteriorDeps, Mods, Px } from './deps';
import { levelAt, type LevelSurface } from './level-surface';
import { INK, Sketchpad, column, pieceLines, placed, times, turnedAbout } from './draw';
import { makeOne } from './made-room';
import { Snapper } from './snaps';
import type { InteriorChange } from './state';
import { picturesChoice } from './new-room';
import { ToolForm } from './tool-form';
import type { InteriorTool } from './tools';

export type BlockKind = api.StarterShape['starter'];

export interface Landing {
  readonly on: LevelSurface;
  readonly uv: api.Vec2;
  readonly at: api.Vec3;
}
/**
 * Where a click or a drawn corner lands: on the floor shown, else that of the picked room, else the ship's zero height. Null for
 * nowhere: the sky, or a floor seen from below. Every placing tool lands through this. `last`: the corner before of the same drawing, whose
 * surface this one stays on. Snapping is the tool's to add (Snapper.onLevel).
 */
export function landOn(d: InteriorDeps, px: Px, last?: { readonly on: LevelSurface }): Landing | null {
  const { state, ctx } = d;
  const on = last?.on ?? d.surface() ?? levelAt((state.activeRoom === null ? null : state.row(state.activeRoom)?.floorFt) ?? 0);
  const hit = on.hit(ctx.view.viewport.ray(px));
  return hit && { on, ...hit };
}

/** What Block was last set to, kept while the window is open. */
const chosen: { kind: BlockKind; size: [number, number, number]; turnDeg: number } = { kind: 'box', size: [4, 5, 3].map((m) => m * FEET_PER_METER) as [number, number, number], turnDeg: 0 };

/** What Block makes from now on, for whoever opens it as one kind: the shelf. */
export function blockOf(kind: BlockKind): void {
  chosen.kind = kind;
}
export const blockNow = (): BlockKind => chosen.kind;
const fitted = new FittedSizes<0 | 1 | 2>(chosen.size, [0, 1], [2]);
/** The size as the kind takes it: a ball has one, its width. */
const sizeNow = (): api.Vec3 => (chosen.kind === 'ball' ? [chosen.size[0], chosen.size[0], chosen.size[0]] : [...chosen.size]);

/** Three circles of a ball that stands on the frame's middle, one across each way. */
function ballLines(frame: api.Mat4, across: number): api.Vec3[][] {
  const [r, n] = [across / 2, 48];
  const round = (at: (c: number, s: number) => api.Vec3): api.Vec3[] => Array.from({ length: n + 1 }, (_, i) => placed(frame, at(r * Math.cos((2 * Math.PI * i) / n), r * Math.sin((2 * Math.PI * i) / n))));
  return [round((c, s) => [c, s, r]), round((c, s) => [c, 0, r + s]), round((c, s) => [0, c, r + s])];
}

/** A starter's piece as makeRoom will make it, for the drawing at the pointer (rust/src/interior/shape.rs `starter`). */
export function starterPiece(kind: BlockKind, size: api.Vec3): Pick<api.Piece, 'outline' | 'floor' | 'ceiling'> {
  const [x, y] = [size[0] / 2, size[1] / 2];
  const at = (u: number, v: number, bulge?: number): api.Corner => (bulge === undefined ? { at: [u, v] } : { at: [u, v], bulge });
  const quarter = Math.SQRT2 - 1;
  const outline =
    kind === 'box' ? [at(-x, -y), at(x, -y), at(x, y), at(-x, y)]
    : Math.abs(x - y) <= 1e-6 ? [at(x, 0, quarter), at(0, y, quarter), at(-x, 0, quarter), at(0, -y, quarter)]
    : x > y ? [at(y - x, -y), at(x - y, -y, 1), at(x - y, y), at(y - x, y, 1)]
    : [at(x, x - y), at(x, y - x, 1), at(-x, y - x), at(-x, x - y, 1)];
  return { outline, floor: { z: 0, x: 0, y: 0 }, ceiling: kind === 'dome' ? { z: size[2] / 2, rise: size[2] / 2 } : { z: size[2], x: 0, y: 0 } };
}

/**
 * Snaps a shape that stands on a level surface: whichever of its places (`uvs`, its middle among them) has the least way to go to
 * something takes it all along. Answers how far to go in (u, v).
 */
export function snapShape(snapper: Snapper, on: LevelSurface, uvs: readonly api.Vec2[], mods?: Pick<Mods, 'ctrl'>): api.Vec2 {
  let best: { by: api.Vec2; far: number; uv: api.Vec2 } | null = null;
  if (snapper.on(mods)) {
    for (const uv of uvs) {
      const s = snapper.onLevel(on, uv, mods);
      if (!s) continue;
      const by: api.Vec2 = [s.uv[0] - uv[0], s.uv[1] - uv[1]];
      const far = Math.hypot(...by);
      if (!best || far < best.far) best = { by, far, uv };
    }
  }
  // Once more for the mark, which stands where the last one asked for snapped.
  const mark = best?.uv ?? uvs[0];
  if (mark) snapper.onLevel(on, mark, mods);
  return best?.by ?? [0, 0];
}

export class PlaceTool implements InteriorTool {
  /** Box, Round or Dome, and the size, typed. */
  readonly panel: HTMLElement;
  private readonly form: ToolForm;
  private readonly pad: Sketchpad;
  private readonly snapper: Snapper;
  private last: Px | null = null;
  private making = false;

  constructor(private readonly d: InteriorDeps) {
    fitted.fit(d);
    const t = TEXT.interior.place;
    this.pad = new Sketchpad(d, 'block');
    this.snapper = new Snapper(d, () => this.draw());
    this.form = new ToolForm(d, t.title);
    const again = <T>(fn: (v: T) => void) => (v: T): void => {
      fn(v);
      this.draw();
    };
    this.form.choice<BlockKind>(t.shape, [['box', t.box], ['round', t.round], ['dome', t.dome], ['ball', TEXT.interior.shelf.kinds.room.ball, TEXT.interior.shelf.kindTips.ball]], () => chosen.kind, again((k) => (chosen.kind = k)));
    ([t.width, t.length, t.height] as const).forEach((name, i) => this.form.length(name, () => chosen.size[i]!, again((ft) => (chosen.size[i] = ft)), { least: 0.01, shown: () => i === 0 || chosen.kind !== 'ball' }));
    this.form.degrees(t.turn, () => chosen.turnDeg, again((deg) => (chosen.turnDeg = deg)), { most: 360 });
    picturesChoice(this.form);
    this.form.words(() => t.prompt);
    this.form.show();
    this.panel = this.form.element;
    this.last = d.ctx.view.pointer;
    this.draw();
  }
  prompt(): string {
    return TEXT.interior.place.prompt;
  }
  hover(px: Px): void {
    this.last = px;
    this.draw();
  }
  follows(): boolean {
    return true;
  }
  click(px: Px): boolean {
    if (this.making) return true;
    const frame = this.frameAt(px);
    if (!frame) this.d.ctx.status(TEXT.interior.place.nowhere, 'warning');
    else {
      this.making = true;
      const shape: api.StarterShape = { starter: chosen.kind, size: sizeNow(), frame };
      void makeOne(this.d, TEXT.interior.place.label.add, (o) => api.makeRoom(shape, o)).finally(() => (this.making = false));
    }
    return true;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('floor') || what.has('design') || what.has('snap')) this.draw();
  }
  dispose(): void {
    this.snapper.dispose();
    this.pad.dispose();
    this.form.dispose();
  }

  /** The room's frame with the pointer at `px`: its floor's middle there, or where one of its corners meets something. */
  private frameAt(px: Px): api.Mat4 | null {
    const land = landOn(this.d, px);
    if (!land) return null;
    const { on } = land;
    const turned = (uv: api.Vec2): api.Mat4 => {
      const m = on.frameAt(uv);
      return chosen.turnDeg ? times(turnedAbout(column(m, 3), column(m, 2), chosen.turnDeg), m) : m;
    };
    const here = turned(land.uv);
    const corners = starterPiece(chosen.kind, sizeNow()).outline.map((c) => on.toLevel(placed(here, [c.at[0], c.at[1], 0])).uv);
    const by = snapShape(this.snapper, on, [land.uv, ...corners]);
    return turned([land.uv[0] + by[0], land.uv[1] + by[1]]);
  }
  private draw(): void {
    const frame = this.last && this.frameAt(this.last);
    if (!frame) {
      this.snapper.clear();
      return this.pad.clear();
    }
    this.pad.lines((chosen.kind === 'ball' ? ballLines(frame, chosen.size[0]) : pieceLines(frame, starterPiece(chosen.kind, chosen.size))).map((points) => ({ points, color: INK.shape })));
  }
}

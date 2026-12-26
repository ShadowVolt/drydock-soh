// SPDX-License-Identifier: MIT
// The hull as glass while the tab shows: drawn faintly, and clicks go through it. A button at the right end of the row over the view shows it whole.
//
// Glass is the hull with its panel lines, and whatever stands outside every room, as landing gear does. What is picked or open in edit mode is
// always drawn as it is. Where a room is the hull's own inside, or a model, the faces toward
// the room are its walls and stay, and those of the outside are glass (shell-faces.ts). The tools that point at the hull itself see it whole, and so does whoever
// stands in the ship and looks out.
//
// In Crew the rooms are glass as well, so that people and the ways they walk stand out. What stands in the rooms, the doors and the lifts stay. The button is
// about the hull alone.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { el } from '../../systems/dom';
import { ownBox, partRows } from '../../view/part-rows';
import { gameKinds } from '../../view/game-parts';
import type { RoomListRow } from '../../../shared/interior-protocol';
import type { InteriorDeps, InteriorDrawing } from '../deps';
import type { InteriorChange, ToolId } from '../state';
import { shellFaces } from './shell-faces';

/** Whether the hull shows whole, kept while the window is open. */
let whole = false;
/** Whether Whole Hull is on, over the view. */
export const hullWhole = (): boolean => whole;
const HULL_TOOLS: ReadonlySet<ToolId | null> = new Set<ToolId | null>(['useShape']);
/** Slot tools that let the user pick a hull surface in Interior while keeping the hull translucent glass. */
const PICK_HULL_SLOTS: ReadonlySet<string> = new Set(['conformToSurface', 'filletParts', 'cutPart', 'bridge']);
/** A part this near to a room belongs to it, as a door in its wall does. */
const NEAR_FT = 1;
const NONE: ReadonlySet<number> = new Set();

/** The faces that are glass, and of their parts those that a click never takes. */
export interface Glass {
  readonly faces: readonly api.UvSelection[];
  readonly through: ReadonlySet<number>;
}

/** Which things are glass: the hull with what is outside, and the rooms' own floors, walls and ceilings. */
export interface GlassWhat {
  readonly hull: boolean;
  readonly walls: boolean;
  /** When true, the hull stays translucent glass in `faces` while clicks hit it directly instead of passing through. */
  readonly pickHull?: boolean;
}

/** What is glass of `d`. `rooms`: the parts of each; `linesOf`: the panel lines on hulls; `keep`: parts to be seen as they are. */
export function glassOf(d: api.Design, c: api.Companion, rooms: readonly Pick<RoomListRow, 'key' | 'parts' | 'own' | 'contents'>[], linesOf: (ids: readonly number[]) => readonly number[], keep: ReadonlySet<number>, what: GlassWhat = { hull: true, walls: false }): Glass {
  const records = c.rooms?.rooms ?? {};
  const mine = new Set(rooms.flatMap((r) => [...r.parts, ...r.contents]));
  for (const l of Object.values(c.rooms?.links ?? {})) {
    if (l.part !== null) mine.add(l.part);
    for (const p of l.parts) if (p.part !== null) mine.add(p.part);
  }
  /** The hulls and models that are a room themselves, each with the parts where people walk in it. */
  const inside = new Map<number, number[]>();
  for (const { key, parts } of rooms) {
    const seen = key === null ? undefined : records[key]?.seen;
    if (seen?.kind === 'hull' || seen?.kind === 'parts') for (const id of seen.ids) inside.set(id, [...(inside.get(id) ?? []), ...parts.filter((p) => !seen.ids.includes(p))]);
  }
  const boxes = rooms.flatMap((r) => r.parts.flatMap((id) => ownBox(d, id) ?? []));
  const nearRoom = (id: number): boolean => {
    const b = ownBox(d, id);
    return !b || boxes.some((o) => [0, 1, 2].every((k) => b.min[k]! <= o.max[k]! + NEAR_FT && b.max[k]! >= o.min[k]! - NEAR_FT));
  };
  const game = gameKinds(d, c);
  const rows = partRows(d);
  const hulls = rows.filter((p) => p.type === api.PART_TYPES.Hull && !game.has(p.id)).map((p) => p.id);
  // A found room's walls aren't among its own parts, but they are Room parts all the same.
  const own = new Set(rooms.flatMap((r) => r.own));
  const { Room, Mesh, Hull } = api.PART_TYPES;
  const walls = new Set(what.walls ? rows.filter((p) => p.type === Room || (own.has(p.id) && (p.type === Mesh || p.type === Hull))).map((p) => p.id) : []);
  const hullGlass = new Set(what.hull ? [...hulls, ...linesOf(hulls)] : []);
  const through = new Set([...(what.pickHull ? [] : hullGlass), ...walls]);
  const faces: api.UvSelection[] = [];
  for (const { id } of rows) {
    if (keep.has(id) || game.has(id)) continue;
    if (walls.has(id)) {
      faces.push({ part: id, faces: 'all' });
      continue;
    }
    if (!what.hull) continue;
    const walked = inside.get(id);
    if (walked) {
      const outside = shellFaces(d, id, walked);
      if (outside.length) faces.push({ part: id, faces: outside });
    } else if (hullGlass.has(id) || (boxes.length > 0 && !mine.has(id) && !nearRoom(id))) faces.push({ part: id, faces: 'all' });
  }
  return { faces, through };
}

export class GlassHull implements InteriorDrawing {
  /** The button in the view's row, which the workspace puts there. While it stands in the page the tab shows, and the hull is glass. */
  readonly element = el('button', 'glass-hull', TEXT.interior.look.glass);
  private readonly offs: (() => void)[] = [];
  /** What the glass was worked out from last. */
  private from: readonly unknown[] = [];
  /** The glass as it is drawn, in words; null: none. */
  private drawn: string | null = null;

  constructor(private readonly d: InteriorDeps) {
    const { view } = d.ctx;
    this.element.type = 'button';
    this.element.title = TEXT.interior.look.glassTip;
    this.element.addEventListener('mousedown', (e) => e.preventDefault());
    this.element.addEventListener('click', () => {
      whole = !whole;
      this.look();
    });
    // Before each frame: the tab comes and goes, and edit mode opens and closes, with no word to the drawings.
    this.offs.push(view.onDraw(() => this.look()));
    if (d.ctx.slot) this.offs.push(d.ctx.slot.onChange(() => this.look()));
    this.look();
  }

  update(_what: ReadonlySet<InteriorChange>): void {
    this.look();
  }
  dispose(): void {
    for (const off of this.offs.splice(0)) off();
    this.clear();
    this.element.remove();
  }

  /** Draws the hull as it should be now. */
  private look(): void {
    const { ctx, state } = this.d;
    const { design, companion } = this.d.host();
    const { view, selection, moves } = ctx;
    const any = this.element.isConnected && moves.standingEye === null;
    const slotId = ctx.slot?.now?.id;
    const pickHull = state.tool === 'markEntrance' || (slotId !== undefined && PICK_HULL_SLOTS.has(slotId));
    const what: GlassWhat = { hull: any && !whole && !HULL_TOOLS.has(state.tool), walls: any && ctx.jobs.interior.now === 'crew', pickHull };
    const glass = what.hull || what.walls;
    const now = [what.hull, what.walls, what.pickHull, design, companion.rooms, state.view, selection.ids, view.edit.part, whole, view.scene.onlyBy];
    if (now.length === this.from.length && now.every((x, i) => x === this.from[i])) return;
    this.element.classList.toggle('on', whole);
    this.element.setAttribute('aria-pressed', String(whole));
    if (glass) {
      const keep = new Set([...selection.ids, ...(view.edit.part === null ? [] : [view.edit.part])]);
      const g = glassOf(design, companion, state.view?.rooms ?? [], (ids) => view.things.linesOf(ids), keep, what);
      const words = JSON.stringify([g.faces, [...g.through]]);
      if (words !== this.drawn || view.scene.onlyBy !== 'rooms') {
        view.scene.setGlass(g.faces, g.through, 'rooms');
        view.toolPreview.glass = new Set(g.faces.map((f) => f.part));
        this.drawn = words;
        view.viewport.invalidate();
      }
    } else this.clear();
    // Read again, as setting it may have changed it.
    now[now.length - 1] = view.scene.onlyBy;
    this.from = now;
  }
  private clear(): void {
    if (this.drawn === null) return;
    const { view } = this.d.ctx;
    this.drawn = null;
    view.scene.setGlass(null, NONE, 'rooms');
    view.toolPreview.glass = NONE;
    view.viewport.invalidate();
  }
}

// SPDX-License-Identifier: MIT
// The one line in the view's lower left corner: what a pull of the thing there would mean, and while it is held what it will be, with its length, what it joins, what it caught
// and, for a bend or a twist, what it costs the game. Its words are TEXT.interior.hands.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import type { Units } from '../../../shared/ipc';
import { el, setText } from '../../systems/dom';
import { formatLength } from '../../units';
import type { InteriorDeps } from '../deps';
import { isFloorHeightGrab } from './ways';

/** What the line says besides, for whoever knows it. */
export interface LineMore {
  /** What the thing held caught on, in words. */
  readonly caught?: string | null;
  /** Where on its wall a pull begins in line with something. */
  readonly lined?: string | null;
  /** The plane it goes in, where it could go in another as well. */
  readonly plane?: string;
  /** The name of a room by its key. */
  name?(room: string): string;
  /** The edge is a ledge's open one. */
  readonly ledge?: boolean;
  /** The edge is that of a raised floor. */
  readonly raised?: boolean;
  /** Pulled into the room, the wall or the sill makes a platform. */
  readonly platform?: boolean;
  /** The thing is a platform's own. */
  readonly ofPlatform?: boolean;
  /** The pointer is on the ring round a hallway's end. */
  readonly ring?: boolean;
  /** Closed so, the floor of one end meets the ceiling of the other (rooms-place.ts, turnsOver). */
  readonly turnsOver?: boolean;
}

/** The pulls that are turns: their amount is in degrees. */
const TURNS: ReadonlySet<api.As> = new Set<api.As>(['bend', 'twist', 'closed']);

const WHOLE: ReadonlySet<api.Held> = new Set<api.Held>(['floor', 'rim', 'sill']);

export function lineFor(g: api.Grab, means: api.PullMeans | null, u: Units, more: LineMore = {}): string {
  const t = TEXT.interior.hands;
  // One of the room's two spaces is held by itself: that comes first. By its floor the whole room goes all the same, and an opening is one for both.
  const only = (line: string): string => (g.space && !WHOLE.has(g.held) ? `${t.only[g.space]}. ${line}` : line);
  if (!means) return only(more.lined ? `${more.lined}. ${over(g, more)}` : over(g, more));
  if (means.why !== null) return means.why;
  const amount = TURNS.has(means.what) ? t.degrees(String(Number(means.feet.toFixed(1)))) : formatLength(means.feet, u);
  const line = only([
    t.holding(t.as[means.what], amount),
    ...(more.plane ? [more.plane] : []),
    ...(means.joins === null ? [] : [t.joins(more.name?.(means.joins) ?? means.joins)]),
    ...(more.caught ? [more.caught] : []),
    ...(means.walked ? [t.parts(means.walked.parts), ...(means.walked.crew ? [] : [t.crewLost])] : []),
  ].join(', '));
  return more.turnsOver ? `${line}. ${t.turnsOver}` : line;
}

/** At rest. */
function over(g: api.Grab, { ledge, raised, platform, ofPlatform, ring }: LineMore): string {
  const t = TEXT.interior.hands;
  if (ring) return t.ring;
  if (isFloorHeightGrab(g)) return t.floorHeight;
  if (/^a\d+$/.test(g.of)) return t.area;
  if (/^n\d+$/.test(g.of)) return t.line;
  if (g.held === 'wall' && g.whole) return t.wholeWall;
  if (g.held === 'wall' && platform) return t.over.wallPlatform;
  if (g.held === 'sill' && platform) return t.over.sillPlatform;
  if (g.held === 'floor' && ofPlatform) return t.platformFloor;
  if (g.held === 'edge' && ofPlatform) return t.platformEdge;
  if (g.held === 'edge') return ledge ? t.ledgeEdge : raised ? t.raisedEdge : g.of.endsWith('/floor') ? t.floorEdge : g.of.endsWith('/ceiling') ? t.ceilingEdge : t.over.edge;
  return t.over[g.held];
}

/** The line, in the lower left corner of the view: what the thing pointed at does, and while something is held what it will be. Nothing stands at the pointer itself. */
export class PointerLine {
  private readonly element = el('div', 'hands-line');
  constructor(d: InteriorDeps) {
    this.element.hidden = true;
    d.ctx.view.element.append(this.element);
  }
  show(text: string, wrong = false): void {
    this.element.hidden = false;
    setText(this.element, text);
    this.element.classList.toggle('wrong', wrong);
  }
  hide(): void {
    this.element.hidden = true;
  }
  dispose(): void {
    this.element.remove();
  }
}

/** Shared hover-hint channel per view element so `Hands` and `RoomCorners` use the same `.hands-line` pill without clobbering each other. */
interface SharedHint {
  line: PointerLine;
  /** True when lazily created by `showPointerHint` (disposed on `releasePointerHint`); false when owned by `Hands`. */
  owned: boolean;
  hint: string | null;
}
const sharedHints = new WeakMap<HTMLElement, SharedHint>();

/** Registers `Hands`'s `PointerLine` as the shared `.hands-line` pill for this view. */
export function bindPointerLine(d: InteriorDeps, line: PointerLine): void {
  const host = d.ctx.view.element;
  const prev = sharedHints.get(host);
  if (prev?.owned) prev.line.dispose();
  const hint = prev?.hint ?? null;
  sharedHints.set(host, { line, owned: false, hint });
  if (hint) line.show(hint);
}

/** Unregisters `Hands`'s `PointerLine` on dispose. */
export function unbindPointerLine(d: InteriorDeps, line: PointerLine): void {
  const host = d.ctx.view.element;
  const cur = sharedHints.get(host);
  if (cur && cur.line === line) sharedHints.delete(host);
}

/** The active hover hint set by a non-`Hands` grip (such as `RoomCorners`), or null. */
export function pointerHint(d: InteriorDeps): string | null {
  return sharedHints.get(d.ctx.view.element)?.hint ?? null;
}

/** Shows or clears a hover hint in the view's shared `.hands-line` pill. */
export function showPointerHint(d: InteriorDeps, text: string | null): void {
  const host = d.ctx.view.element;
  let slot = sharedHints.get(host);
  if (!slot) {
    if (text === null) return;
    slot = { line: new PointerLine(d), owned: true, hint: null };
    sharedHints.set(host, slot);
  }
  slot.hint = text;
  if (text !== null) slot.line.show(text);
  else slot.line.hide();
}

/** Clears any hover hint and disposes a lazily created `PointerLine` when the grip itself is disposed. */
export function releasePointerHint(d: InteriorDeps): void {
  const host = d.ctx.view.element;
  const slot = sharedHints.get(host);
  if (!slot) return;
  slot.hint = null;
  slot.line.hide();
  if (slot.owned) {
    slot.line.dispose();
    sharedHints.delete(host);
  }
}

// SPDX-License-Identifier: MIT
// The one line in the view's lower left corner: what a pull of the thing there would mean, and while it is held what it will be, with its length, what it joins, what it caught
// and, for a bend or a twist, what it costs the game. Its words are TEXT.interior.hands.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import type { Units } from '../../../shared/ipc';
import { el, setText } from '../../systems/dom';
import { formatLength } from '../../units';
import type { InteriorDeps } from '../deps';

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
  readonly platform?: boolean;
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
function over(g: api.Grab, { ledge, platform, ring }: LineMore): string {
  const t = TEXT.interior.hands;
  if (ring) return t.ring;
  if (/^a\d+$/.test(g.of)) return t.area;
  if (/^n\d+$/.test(g.of)) return t.line;
  if (g.held === 'wall' && g.whole) return t.wholeWall;
  if (g.held === 'edge') return ledge ? t.ledgeEdge : platform ? t.platformEdge : g.of.endsWith('/floor') ? t.floorEdge : g.of.endsWith('/ceiling') ? t.ceilingEdge : t.over.edge;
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

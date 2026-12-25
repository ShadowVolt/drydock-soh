// SPDX-License-Identifier: MIT
// The gear panel's timeline: time runs left to right from Landed (0) to Flying (1) in the ten steps the game stores,
// one lane for each piece (a piece that rides on another is set in under it), a bar for each move. Amber is the way out,
// blue the way back, and a dashed line between the two says the piece waits there. A bar is dragged to move it, an end
// of it to stretch it, snapped to the steps. The playhead shows the step the view draws. The row of cells under the
// ruler says whose each stored state is.
//
// Prior art: Blender's timeline and dope sheet (a row a thing, a playhead that is scrubbed, keys dragged and snapped to
// frames); After Effects' layer bars with trim handles.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';

/** The steps from landed to flying: state k is time k / STEPS. */
export const STEPS = 10;

/** One bar: which of a move's times it shows ('go' is `move.go`, 'back' is `move.back`), and what it says. */
export interface Bar {
  readonly index: number;
  readonly phase: 'go' | 'back';
  readonly from: number;
  readonly to: number;
  readonly kind: 'hinge' | 'slide';
  readonly text: string;
}

/** What the timeline needs of a piece. */
export interface LanePiece {
  readonly piece: number;
  readonly name: string;
  readonly on: number | null;
  readonly moves: readonly api.GearMove[];
}

export interface Lane {
  readonly piece: number;
  readonly name: string;
  /** How many pieces it rides on in turn. */
  readonly depth: number;
  /** The name of the piece it rides on, or null. */
  readonly onName: string | null;
  readonly bars: readonly Bar[];
  /** The times between a move's way out and its way back. */
  readonly waits: readonly (readonly [number, number])[];
}

/** The pieces with each one after the piece it rides on, and how deep; in the order given otherwise. */
export function rideOrder<T extends { readonly piece: number; readonly on: number | null }>(pieces: readonly T[]): { piece: T; depth: number }[] {
  const out: { piece: T; depth: number }[] = [];
  const done = new Set<number>();
  const put = (p: T, depth: number): void => {
    if (done.has(p.piece)) return;
    done.add(p.piece);
    out.push({ piece: p, depth });
    for (const q of pieces) if (q.on === p.piece) put(q, depth + 1);
  };
  const known = new Set(pieces.map((p) => p.piece));
  for (const p of pieces) if (p.on === null || !known.has(p.on)) put(p, 0);
  // A ring is refused by core; should one be here all the same, its pieces still show.
  for (const p of pieces) put(p, 0);
  return out;
}

/** The bars of a move: its way out, and its way back when it has one. A cover that stays open shows one bar, its shutting. */
export function barsOf(move: api.GearMove, index: number, length: (ft: number) => string): Bar[] {
  const G = TEXT.gear;
  const kind = move.kind;
  const what = move.kind === 'hinge' ? G.turns(round(move.angleDeg)) : G.slides(length(Math.hypot(...move.by)));
  if (move.opens !== undefined) return [{ index, phase: 'go', from: move.go[0], to: move.go[1], kind, text: G.shuts }];
  const go: Bar = { index, phase: 'go', from: move.go[0], to: move.go[1], kind, text: what };
  if (move.back === undefined) return [go];
  return [go, { index, phase: 'back', from: move.back[0], to: move.back[1], kind, text: kind === 'hinge' ? G.turnsBack : G.slidesBack }];
}

const round = (v: number): number => Math.round(v * 100) / 100;

/** The lanes, one a piece. */
export function lanes(pieces: readonly LanePiece[], length: (ft: number) => string): Lane[] {
  const names = new Map(pieces.map((p) => [p.piece, p.name]));
  return rideOrder(pieces).map(({ piece, depth }) => ({
    piece: piece.piece,
    name: piece.name,
    depth,
    onName: piece.on === null ? null : (names.get(piece.on) ?? null),
    bars: piece.moves.flatMap((m, i) => barsOf(m, i, length)),
    waits: piece.moves.flatMap((m) => (m.back !== undefined && m.back[0] > m.go[1] ? [[m.go[1], m.back[0]] as const] : [])),
  }));
}

/** Where a bar is taken: its start, its end, or all of it. */
export type Grip = 'from' | 'to' | 'body';

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));

/**
 * `move` with its opening, which the timeline doesn't show, over before it shuts: core refuses a `go` that starts before `opens` ends. So a
 * cover that stays open can be made to shut early, down to a step in, and its opening is moved up, then shortened.
 */
export function opensBefore(move: api.GearMove): api.GearMove {
  if (move.opens === undefined) return move;
  const go = Math.max(1, Math.round(move.go[0] * STEPS));
  const [from, to] = [Math.round(move.opens[0] * STEPS), Math.round(move.opens[1] * STEPS)];
  if (to <= go) return move;
  const end = Math.min(to, go);
  const start = Math.max(0, Math.min(from, end - (to - from), end - 1));
  return { ...move, go: [go / STEPS, Math.max(go + 1, Math.round(move.go[1] * STEPS)) / STEPS], opens: [start / STEPS, end / STEPS] };
}

/**
 * `move` with the times of `phase` dragged `by` steps: an end moves alone, the body keeps its length. Times are snapped
 * to steps and stay at least a step long, inside 0 to 1, and the way back doesn't start before the way out ends.
 */
export function dragTimes(move: api.GearMove, phase: 'go' | 'back', grip: Grip, by: number): api.GearMove {
  const times = phase === 'go' ? move.go : move.back;
  if (times === undefined) return move;
  const lo = phase === 'go' ? (move.opens === undefined ? 0 : 1) : Math.round(move.go[1] * STEPS);
  const hi = phase === 'go' && move.back !== undefined ? Math.round(move.back[0] * STEPS) : STEPS;
  let a = Math.round(times[0] * STEPS);
  let b = Math.max(a + 1, Math.round(times[1] * STEPS));
  if (grip === 'from') a = clamp(a + by, lo, b - 1);
  else if (grip === 'to') b = clamp(b + by, a + 1, hi);
  else {
    const length = b - a;
    a = clamp(a + by, lo, Math.max(lo, hi - length));
    b = a + length;
  }
  const next = [a / STEPS, b / STEPS] as const;
  return phase === 'go' ? opensBefore({ ...move, go: next }) : { ...move, back: next };
}

/** Whose a stored state is, for its cell under the ruler; 'none' for a step the gear doesn't store. */
export type CellOf = api.GearStateOf | 'none';

/** What the timeline shows. */
export interface TimelineModel {
  readonly pieces: readonly LanePiece[];
  /** The picked piece, or null. */
  readonly picked: number | null;
  /** Each state 0 to 10, or null before the gear is made. */
  readonly cells: readonly { readonly of: CellOf; readonly differs: boolean }[] | null;
  /** The moves no stored step shows under way: the piece and the move's place. */
  readonly skipped: readonly { readonly piece: number; readonly index: number }[];
  readonly length: (ft: number) => string;
  /** Takes no input (pieces are out). */
  readonly disabled: boolean;
}

export interface TimelineCalls {
  /** The user picked step `state`. */
  scrub(state: number): void;
  /** A lane or one of its bars was clicked. */
  pick(piece: number): void;
  /** A bar being dragged: the piece's move as it is under the pointer, not yet kept. Null move: the drag ended without a change. */
  dragging(piece: number, index: number, move: api.GearMove | null): void;
  /** A drag let go with a change. */
  drop(piece: number, index: number, move: api.GearMove): void;
}

const pct = (t: number): string => `${t * 100}%`;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className: string, text?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  e.className = className;
  if (text !== undefined) e.textContent = text;
  return e;
}

export class GearTimeline {
  readonly element: HTMLElement;
  private model: TimelineModel | null = null;
  /** The playhead's step, 0 to 10, and what draws it. */
  private at = 0;
  private head: HTMLElement | null = null;
  /** A bar is being dragged: the lanes are not built again under the pointer. */
  private held = false;

  constructor(private readonly calls: TimelineCalls) {
    this.element = el('div', 'gear-timeline');
  }

  render(model: TimelineModel): void {
    this.model = model;
    if (this.held) return;
    const G = TEXT.gear;
    const rows: HTMLElement[] = [];
    const ends = el('div', 'gear-row');
    const span = el('div', 'gear-span gear-ends');
    span.append(el('span', '', G.landedEnd), el('span', '', G.flyingEnd));
    ends.append(el('span', ''), this.track(span));
    rows.push(ends);

    // The ruler: a cell at each step, pressed or dragged to look at the gear there.
    const ruler = el('div', 'gear-row gear-ruler');
    const cells = el('div', 'gear-span');
    for (let k = 0; k <= STEPS; k++) {
      const c = model.cells?.[k];
      const cell = el('span', `gear-cell ${c ? c.of : ''}${c?.differs ? ' differs' : ''}`, String(k));
      cell.style.left = pct(k / STEPS);
      cell.dataset.state = String(k);
      cell.title = c ? cellTip(k, c) : G.scrubTip;
      cells.append(cell);
    }
    const rulerTrack = this.track(cells);
    rulerTrack.dataset.role = 'scrub';
    rulerTrack.title = G.scrubTip;
    this.scrubbing(rulerTrack, cells);
    ruler.append(el('span', ''), rulerTrack);
    rows.push(ruler);

    for (const lane of lanes(model.pieces, model.length)) rows.push(this.lane(lane, model));
    const head = el('div', 'gear-head');
    this.head = head;
    this.element.replaceChildren(...rows, head);
    this.playhead(this.at);
  }

  /** Moves the playhead to step `state` without building anything. */
  playhead(state: number): void {
    this.at = state;
    this.head?.style.setProperty('--at', String(state / STEPS));
  }

  private track(content: HTMLElement): HTMLElement {
    const t = el('div', 'gear-track');
    t.append(content);
    return t;
  }

  private lane(lane: Lane, m: TimelineModel): HTMLElement {
    const G = TEXT.gear;
    const row = el('div', `gear-row gear-lane${m.picked === lane.piece ? ' on' : ''}`);
    row.dataset.piece = String(lane.piece);
    const name = el('button', 'gear-name', lane.name);
    name.type = 'button';
    name.style.paddingLeft = `${lane.depth * 8}px`;
    name.title = lane.onName === null ? lane.name : `${lane.name}. ${G.ridesUnder(lane.onName)}.`;
    name.addEventListener('mousedown', (e) => e.preventDefault());
    name.addEventListener('click', () => this.calls.pick(lane.piece));

    const span = el('div', 'gear-span');
    for (const [a, b] of lane.waits) {
      const w = el('span', 'gear-wait');
      w.style.left = pct(a);
      w.style.width = pct(b - a);
      span.append(w);
    }
    if (lane.bars.length === 0) span.append(el('span', 'gear-still', G.still));
    for (const bar of lane.bars) {
      const skipped = m.skipped.some((s) => s.piece === lane.piece && s.index === bar.index);
      const b = el('div', `gear-bar ${bar.phase}${skipped ? ' skipped' : ''}`);
      b.style.left = pct(bar.from);
      b.style.width = pct(bar.to - bar.from);
      b.title = G.barTip(bar.text, Math.round(bar.from * STEPS), Math.round(bar.to * STEPS));
      b.dataset.move = String(bar.index);
      b.dataset.phase = bar.phase;
      b.append(el('span', 'gear-grip from'), el('span', 'gear-label', `${bar.phase === 'go' ? '→' : '←'} ${bar.text}`), el('span', 'gear-grip to'));
      if (!m.disabled) this.dragging(b, span, lane.piece, bar);
      span.append(b);
    }
    row.append(name, this.track(span));
    return row;
  }

  private scrubbing(track: HTMLElement, span: HTMLElement): void {
    const to = (x: number): void => {
      const box = span.getBoundingClientRect();
      if (box.width > 0) this.calls.scrub(Math.round(clamp((x - box.left) / box.width, 0, 1) * STEPS));
    };
    track.addEventListener('pointerdown', (e) => {
      if (e.button !== 0 || this.model?.disabled) return;
      e.preventDefault();
      track.setPointerCapture(e.pointerId);
      to(e.clientX);
    });
    track.addEventListener('pointermove', (e) => {
      if (track.hasPointerCapture(e.pointerId)) to(e.clientX);
    });
  }

  private dragging(bar: HTMLElement, span: HTMLElement, piece: number, shown: Bar): void {
    bar.addEventListener('pointerdown', (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      const move = this.model?.pieces.find((p) => p.piece === piece)?.moves[shown.index];
      const width = span.getBoundingClientRect().width;
      if (move === undefined || width <= 0) return;
      const target = e.target as HTMLElement;
      const grip: Grip = target.classList.contains('from') ? 'from' : target.classList.contains('to') ? 'to' : 'body';
      const start = e.clientX;
      let now = move;
      this.held = true;
      bar.setPointerCapture(e.pointerId);
      const moved = (ev: PointerEvent): void => {
        const next = dragTimes(move, shown.phase, grip, Math.round(((ev.clientX - start) / width) * STEPS));
        const t = (shown.phase === 'go' ? next.go : next.back)!;
        bar.style.left = pct(t[0]);
        bar.style.width = pct(t[1] - t[0]);
        bar.title = TEXT.gear.barTip(shown.text, Math.round(t[0] * STEPS), Math.round(t[1] * STEPS));
        const was = (shown.phase === 'go' ? now.go : now.back)!;
        if (was[0] === t[0] && was[1] === t[1]) return;
        now = next;
        this.calls.dragging(piece, shown.index, next);
      };
      const done = (keep: boolean): void => {
        this.held = false;
        bar.removeEventListener('pointermove', moved);
        bar.removeEventListener('pointerup', up);
        bar.removeEventListener('pointercancel', cancel);
        const a = (shown.phase === 'go' ? move.go : move.back)!;
        const b = (shown.phase === 'go' ? now.go : now.back)!;
        if (keep && (a[0] !== b[0] || a[1] !== b[1])) return this.calls.drop(piece, shown.index, now);
        this.calls.dragging(piece, shown.index, null);
        if (this.model) this.render(this.model);
        this.calls.pick(piece);
      };
      const up = (): void => done(true);
      const cancel = (): void => done(false);
      bar.addEventListener('pointermove', moved);
      bar.addEventListener('pointerup', up);
      bar.addEventListener('pointercancel', cancel);
    });
  }
}

/** A cell's tooltip: whose the state is. */
function cellTip(state: number, c: { of: CellOf; differs: boolean }): string {
  const G = TEXT.gear;
  const name = G.stateName(state);
  if (c.differs) return G.differs(name);
  switch (c.of) {
    case 'landed':
      return G.cellLanded;
    case 'drydock':
      return G.cellDrydock(name);
    case 'yours':
      return G.cellYours(name);
    case 'empty':
      return G.cellEmpty(name);
    case 'none':
      return G.cellNotStored(name);
  }
}

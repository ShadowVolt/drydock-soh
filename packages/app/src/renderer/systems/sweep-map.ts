// SPDX-License-Identifier: MIT
// A turret's map as a picture: turn across, tilt up, a cell for every way the gun can point. The middle is the gun as
// modeled, the gunner's left is on the left, and the top is toward the side the mount faces. Clear cells are plain,
// cells that hit the ship striped and cells where crew hold fire dotted, so the three read without their colors. The
// pointer, a click and the arrow keys name a cell; the owner of the map turns the gun there.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { el } from './dom';
import { VIEW_COLOURS, css } from '../theme';

/** A cell of a sweep: its column of turn and its row of tilt, as the sweep counts them. */
export interface Cell {
  readonly turn: number;
  readonly tilt: number;
}
type Size = Pick<api.TurretSweep, 'turns' | 'tilts'>;

/** The cell at fractions `fx` and `fy` of the picture from its left and top. Turn is right-handed, to the gunner's left, so it runs leftward. */
export function cellAt(fx: number, fy: number, s: Size): Cell {
  const index = (f: number, n: number): number => Math.min(n - 1, Math.max(0, Math.floor(f * n)));
  return { turn: s.turns - 1 - index(fx, s.turns), tilt: s.tilts - 1 - index(fy, s.tilts) };
}

/** The cell at the middle: the gun as modeled. */
export const middleCell = (s: Size): Cell => cellAt(0.5, 0.5, s);

/** Where `from` goes with key `key`, `by` cells at a time; null for a key that isn't the map's. Turn goes round, tilt stops at its ends. */
export function movedCell(from: Cell, key: string, by: number, s: Size): Cell | null {
  if (key === 'Home') return middleCell(s);
  const dx = key === 'ArrowLeft' ? by : key === 'ArrowRight' ? -by : 0;
  const dy = key === 'ArrowUp' ? by : key === 'ArrowDown' ? -by : 0;
  if (!dx && !dy) return null;
  return { turn: (((from.turn + dx) % s.turns) + s.turns) % s.turns, tilt: Math.min(s.tilts - 1, Math.max(0, from.tilt + dy)) };
}

/** The cell of a map of size `to` that lies where `c` of a map of size `from` does. */
export function recell(c: Cell, from: Size, to: Size): Cell {
  return { turn: Math.min(to.turns - 1, Math.floor(((c.turn + 0.5) / from.turns) * to.turns)), tilt: Math.min(to.tilts - 1, Math.floor(((c.tilt + 0.5) / from.tilts) * to.tilts)) };
}

const WIDTH = 720;
const HEIGHT = 360;
/** How many cells Shift with an arrow moves. */
const BIG_STEP = 5;

/** A tile that repeats as stripes or dots over `ground`. */
function tile(ctx: CanvasRenderingContext2D, ground: string, ink: string, kind: 'stripes' | 'dots'): CanvasPattern | string {
  const t = document.createElement('canvas');
  t.width = t.height = 12;
  const g = t.getContext('2d');
  if (!g) return ground;
  g.fillStyle = ground;
  g.fillRect(0, 0, 12, 12);
  g.strokeStyle = g.fillStyle = ink;
  if (kind === 'stripes') {
    g.lineWidth = 3;
    g.beginPath();
    for (const x of [-12, 0, 12]) {
      g.moveTo(x, 12);
      g.lineTo(x + 12, 0);
    }
    g.stroke();
  } else {
    for (const [x, y] of [[3, 3], [9, 9]] as const) {
      g.beginPath();
      g.arc(x, y, 2, 0, 2 * Math.PI);
      g.fill();
    }
  }
  return ctx.createPattern(t, 'repeat') ?? ground;
}

export class SweepMap {
  readonly element: HTMLElement;
  private readonly canvas = el('canvas', 'sweep-canvas');
  private readonly turnTicks = el('div', 'sweep-turns');
  private readonly tiltTicks = el('div', 'sweep-tilts');
  private picture: HTMLCanvasElement | null = null;
  private sweep: api.TurretSweep | null = null;
  /** The cell a click or a key left the gun at, and the one under the pointer. */
  private kept: Cell | null = null;
  private over: Cell | null = null;

  /** `point(c)`: the cell to turn the gun to, or null for the gun as it was. */
  constructor(private readonly point: (c: Cell | null) => void) {
    this.element = el('div', 'sweep-map');
    this.canvas.width = WIDTH;
    this.canvas.height = HEIGHT;
    this.canvas.tabIndex = 0;
    this.canvas.setAttribute('role', 'application');
    this.canvas.setAttribute('aria-label', TEXT.turretMap.mapLabel);
    this.canvas.addEventListener('pointermove', (e) => {
      const c = this.under(e);
      if (!c || (this.over && c.turn === this.over.turn && c.tilt === this.over.tilt)) return;
      this.over = c;
      this.moved();
    });
    this.canvas.addEventListener('pointerleave', () => {
      this.over = null;
      this.moved();
    });
    this.canvas.addEventListener('click', (e) => {
      this.kept = this.under(e);
      this.moved();
    });
    this.canvas.addEventListener('keydown', (e) => {
      const s = this.sweep;
      if (!s || e.ctrlKey || e.metaKey || e.altKey) return;
      let next: Cell | null = null;
      if (e.key !== 'Escape') {
        next = movedCell(this.kept ?? middleCell(s), e.key, e.shiftKey ? BIG_STEP : 1, s);
        if (!next) return;
      } else if (!this.kept) return;
      // The window's own keys don't get these.
      e.preventDefault();
      e.stopPropagation();
      this.kept = next;
      this.over = null;
      this.moved();
    });
    const frame = el('div', 'sweep-frame');
    frame.append(this.tiltTicks, this.canvas, this.turnTicks);
    const legend = el('div', 'sweep-legend');
    for (const k of ['clear', 'hits', 'held'] as const) {
      const item = el('span', 'sweep-key');
      item.append(el('span', `swatch ${k}`), TEXT.turretMap.legend[k]);
      legend.append(item);
    }
    this.element.append(frame, legend);
  }

  private under(e: MouseEvent): Cell | null {
    const s = this.sweep;
    const r = this.canvas.getBoundingClientRect();
    return s && r.width > 0 && r.height > 0 ? cellAt((e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height, s) : null;
  }

  private moved(): void {
    this.paint();
    this.point(this.over ?? this.kept);
  }

  /** The words under the picture's left, middle and right, and beside its top, middle and bottom. */
  ticks(turn: readonly string[], tilt: readonly string[]): void {
    this.turnTicks.replaceChildren(...turn.map((t) => el('span', '', t)));
    this.tiltTicks.replaceChildren(...tilt.map((t) => el('span', '', t)));
  }

  /**
   * Shows `sweep`; `crewRows[j]` tells whether row `j` points to the mount's side, where crew look for targets, and a
   * dashed line marks where that changes. A finer map of the same turret keeps the gun where it was pointed.
   */
  draw(sweep: api.TurretSweep, crewRows: readonly boolean[]): void {
    const was = this.sweep;
    this.sweep = sweep;
    if (was) {
      this.kept = this.kept && recell(this.kept, was, sweep);
      this.over = this.over && recell(this.over, was, sweep);
    }
    this.picture = this.picturedOf(sweep, crewRows);
    this.paint();
  }

  /** Forgets the map and where the gun was pointed. */
  clear(): void {
    this.sweep = null;
    this.picture = null;
    this.kept = this.over = null;
    this.paint();
  }

  /** Forgets where the gun was pointed, keeping the map. */
  release(): void {
    this.kept = this.over = null;
    this.paint();
  }

  get pointed(): Cell | null {
    return this.over ?? this.kept;
  }

  private colors(): { clear: string; hits: string; held: string; ink: string; line: string } {
    const style = getComputedStyle(this.canvas);
    const v = (name: string, or: string): string => style.getPropertyValue(name).trim() || or;
    const C = VIEW_COLOURS;
    return { clear: v('--bg-hover', css(C.sweepClear)), hits: v('--problem', css(C.marker)), held: v('--warning', css(C.warning)), ink: v('--bg-field', css(C.point)), line: v('--text-strong', css(C.measure)) };
  }

  private picturedOf(s: api.TurretSweep, crewRows: readonly boolean[]): HTMLCanvasElement | null {
    const picture = document.createElement('canvas');
    picture.width = WIDTH;
    picture.height = HEIGHT;
    const g = picture.getContext('2d');
    if (!g) return null;
    const c = this.colors();
    const fills = [c.clear, tile(g, c.hits, c.ink, 'stripes'), tile(g, c.held, c.ink, 'dots')];
    const x = (column: number): number => Math.round((column * WIDTH) / s.turns);
    const y = (row: number): number => Math.round((row * HEIGHT) / s.tilts);
    for (let row = 0; row < s.tilts; row++) {
      const j = s.tilts - 1 - row;
      const cell = (column: number): number => s.cells[j * s.turns + (s.turns - 1 - column)]!;
      // A run of one kind at a time.
      for (let from = 0, to = 1; to <= s.turns; to++) {
        if (to < s.turns && cell(to) === cell(from)) continue;
        g.fillStyle = fills[cell(from)]!;
        g.fillRect(x(from), y(row), x(to) - x(from), y(row + 1) - y(row));
        from = to;
      }
    }
    g.strokeStyle = c.line;
    g.lineWidth = 2;
    g.setLineDash([10, 6]);
    for (let row = 1; row < s.tilts; row++) {
      if (crewRows[s.tilts - 1 - row] === crewRows[s.tilts - row]) continue;
      g.beginPath();
      g.moveTo(0, y(row));
      g.lineTo(WIDTH, y(row));
      g.stroke();
    }
    return picture;
  }

  /** The picture with the pointed cell's cross lines over it. */
  private paint(): void {
    const g = this.canvas.getContext('2d');
    if (!g) return;
    g.clearRect(0, 0, WIDTH, HEIGHT);
    const s = this.sweep;
    if (!s || !this.picture) return;
    g.drawImage(this.picture, 0, 0);
    const c = this.pointed;
    if (!c) return;
    const cx = ((s.turns - 1 - c.turn + 0.5) * WIDTH) / s.turns;
    const cy = ((s.tilts - 1 - c.tilt + 0.5) * HEIGHT) / s.tilts;
    const colors = this.colors();
    // Dark under light, so the cross shows on every fill.
    for (const [color, width] of [[colors.ink, 6], [colors.line, 2]] as const) {
      g.strokeStyle = color;
      g.lineWidth = width;
      g.beginPath();
      g.moveTo(cx, 0);
      g.lineTo(cx, cy - 10);
      g.moveTo(cx, cy + 10);
      g.lineTo(cx, HEIGHT);
      g.moveTo(0, cy);
      g.lineTo(cx - 10, cy);
      g.moveTo(cx + 10, cy);
      g.lineTo(WIDTH, cy);
      g.stroke();
      g.strokeRect(cx - 10, cy - 10, 20, 20);
    }
  }
}

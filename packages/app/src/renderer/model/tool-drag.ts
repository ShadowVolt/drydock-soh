// SPDX-License-Identifier: MIT
// What a drag of a hull tool's handle makes, from the first move to the last change in the panel. No DOM: tool-panel.ts has the rows, and hull-tools.ts turns the pointer
// into their values.
//
// 1. While it runs (`to`), the part is drawn as letting go would leave it. A body that keeps its lines is drawn by the edit itself, run on its net in the page at every
//    move (body/body-drag.ts); any other part by the document worker's preview, one question at a time and always the newest value (LiveAsk).
// 2. Let go (`keep`), it is one undo step. Esc puts everything back (`back`).
// 3. From then on the panel changes that step (`change`), as the panel of an Add does, until something else is done: AddRun is what does it there, and here too.
//
// The pick goes along: after a pull the pulled faces are picked, after an inset the inner ones, so that the next tool goes on from there; undo picks what was picked before.
//
// Prior art: Blender's Extrude Region (a move that confirms on release, its value left open in the redo panel, the new faces picked).
import * as api from '@drydock-soh/core/api';
import type { PreviewAnswer } from '../../shared/doc-protocol';
import type { HullToolOp } from '../../shared/hull-tool-list';
import type { Topology } from '../../shared/packed-topology';
import { noAnswer } from '../core-log';
import type { DocumentHost } from '../document';
import { AddRun, type Refusal, type RunHost } from './add-panel';
import type { BodyDrag } from './body/body-drag';
import type { BodyState } from './body/body-state';
import { onePerFace, pointsOfFace, wholeFaces, type EditSelection, type PickSnapshot } from './edit-selection';
import type { MoveMemory } from './element-transform';

type V = api.Vec3;
/** The panel's rows by their paths ('opts.distance'). */
export type Rows = ReadonlyMap<string, unknown>;
type Values = Readonly<Record<string, unknown>>;
type Shape = Extract<PreviewAnswer, { ok: true }>;
type Move = { readonly from: V; readonly to: V };

/** The preview under a drag: one question at a time, and after its answer the newest there is. A refusal leaves what was drawn last: letting go says it. */
export class LiveAsk {
  private asking = false;
  private next: (() => readonly api.Edit[]) | null = null;
  private turn = 0;

  constructor(private readonly ask: (edits: readonly api.Edit[]) => Promise<PreviewAnswer>, private readonly show: (a: Shape) => void) {}

  to(edits: () => readonly api.Edit[]): void {
    this.next = edits;
    if (!this.asking) void this.run();
  }

  /** Nothing more is shown, whatever is on its way. */
  stop(): void {
    this.next = null;
    this.turn++;
  }

  private async run(): Promise<void> {
    this.asking = true;
    try {
      while (this.next) {
        const [edits, turn] = [this.next, this.turn];
        this.next = null;
        try {
          const a = await this.ask(edits());
          if (turn === this.turn && a.ok) this.show(a);
        } catch (err) {
          // No edit for this value (the core refused to make it), or no answer: the next one may do.
          noAnswer("a drag's preview", err);
        }
      }
    } finally {
      this.asking = false;
    }
  }
}

/** The pick, for going along with a step. */
export interface PickCarry {
  readonly selection: Pick<EditSelection, 'snapshot' | 'restore'>;
  readonly moves: Pick<MoveMemory, 'expect' | 'drop' | 'renamed'>;
  /** Where the step with these rows takes the points of the pick; none on a body, whose areas keep their ids, and where it isn't known. */
  to(rows: Rows): readonly Move[];
}

export interface DragIo {
  host(): RunHost & Pick<DocumentHost, 'mark' | 'preview' | 'tell'>;
  /** The undo step's name. */
  label(): string;
  /** The edits that the rows make, on the part as it is before the step (api.handEdits). Throws the core's refusal. */
  edits(rows: Rows): api.Edit[];
  /** The open body, while the tool works on its net (body/body-state.ts worksOnNet); else null. */
  body(): { readonly state: Pick<BodyState, 'subject' | 'shape' | 'commits'>; readonly drag: Pick<BodyDrag, 'to' | 'end'> } | null;
  /** Draws the worker's answer in place of the part; null: the part as it is. */
  show(a: Shape | null): void;
  /** The pick as it is now; null outside edit mode. */
  pick(): PickCarry | null;
  /** The step was made, or changed. */
  took(change: api.ChangeEvent): void;
  /** Something else was done, so the panel is over. */
  closed(): void;
}

export class ToolDrag {
  private running = false;
  private readonly live: LiveAsk;
  private step: AddRun<Values> | null = null;
  private carry: { readonly c: PickCarry; readonly was: PickSnapshot } | null = null;
  /** The net that the step was made from: a cutter's change goes out as its whole net, so it has to be made again from there. */
  private before: api.BodyShape | null = null;
  /** What the step had in front that made a body of a room: the step made again begins from the room as it was. */
  private first: api.Edit | null = null;
  private over = false;

  constructor(private readonly io: DragIo) {
    this.live = new LiveAsk((edits) => io.host().preview(edits), (a) => io.show(a));
  }

  /** A drag runs. */
  get on(): boolean {
    return this.running;
  }
  /** Its step is made, and `change` changes it. */
  get made(): boolean {
    return this.step?.open === true;
  }
  /** The rows of the step as it is; null while there is none. */
  get rows(): Rows | null {
    return this.step && new Map(Object.entries(this.step.values));
  }
  /** Why the last change of the step was refused. */
  get refusal(): Refusal | null {
    return this.step?.refusal ?? null;
  }

  /** The drag has the rows at `rows`; null: where it began, which changes nothing. */
  to(rows: Rows | null): void {
    if (!this.running) {
      this.running = true;
      // Claude's calls wait, as they do for a move.
      this.io.host().tell({ type: 'busy', on: true });
    }
    if (rows === null) return this.still();
    const body = this.io.body();
    if (body) body.drag.to(() => this.io.edits(rows));
    else this.live.to(() => this.io.edits(rows));
  }

  /** Called off: the part is as it was. */
  back(): void {
    this.still();
    this.end();
  }

  private still(): void {
    this.live.stop();
    const body = this.io.body();
    if (body) body.drag.end();
    else this.io.show(null);
  }

  private end(): void {
    if (this.running) this.io.host().tell({ type: 'busy', on: false });
    this.running = false;
  }

  /** Let go: the step. 'made', or 'nothing' when it changes nothing, or the core's refusal, with everything back as it was. */
  async keep(rows: Rows): Promise<'made' | 'nothing' | { refused: unknown }> {
    this.live.stop();
    const host = this.io.host();
    const body = this.io.body();
    const mark = host.mark;
    const pick = this.io.pick();
    const was = pick?.selection.snapshot() ?? null;
    this.before = body?.state.shape ?? null;
    pick?.moves.expect(pick.to(rows), mark, { oneWay: true, ...(was ? { pickBefore: was } : {}) });
    let took = false;
    const run: AddRun<Values> = new AddRun<Values>(
      host,
      { label: () => this.io.label(), edits: (v) => this.sent(new Map(Object.entries(v)), took), adjust: (_all, _key, next) => next as Values },
      Object.fromEntries(rows),
      {
        took: (change) => {
          took = true;
          this.io.took(change);
        },
        closed: () => {
          if (!this.over) this.io.closed();
        },
      },
    );
    const undone = (): void => {
      if (host.mark === mark) pick?.moves.drop();
      if (body) body.drag.end();
      else this.io.show(null);
    };
    try {
      const making = run.start();
      // What was drawn last stays until the step is there. Claude may go on once it is on its way.
      body?.drag.end(true);
      this.end();
      await making;
    } catch (err) {
      this.end();
      if (!this.over) undone();
      return { refused: err };
    }
    if (!took) {
      if (!this.over) undone();
      return 'nothing';
    }
    this.step = run;
    this.carry = pick && was ? { c: pick, was } : null;
    if (this.over) run.close();
    return 'made';
  }

  /** The step made again with `rows`. A refusal leaves it as it was (`refusal`, `rows`). */
  async change(rows: Rows): Promise<void> {
    const step = this.step;
    if (!step?.open) return;
    const host = this.io.host();
    const mark = host.mark;
    await step.set('', Object.fromEntries(rows));
    if (this.over || !step.open || host.mark === mark || !this.carry) return;
    // The step ends at another state now: its undo is still the one that brings the pick back, and the pick goes to where its faces are.
    const { c, was } = this.carry;
    c.moves.renamed(mark, host.mark);
    const moved = c.to(new Map(Object.entries(step.values)));
    if (moved.length) c.selection.restore(movedPick(was, moved));
  }

  /** What goes out for `rows`: the edits themselves, or, on a cutter, the one that sets it. `again`: the step is there already. */
  private sent(rows: Rows, again: boolean): api.Edit[] {
    const edits = this.io.edits(rows);
    const state = this.io.body()?.state;
    const s = state?.subject;
    if (!state || !s) return edits;
    if (!again) {
      const out = state.commits(edits);
      this.first = out[0]?.op === 'roomToBody' ? out[0] : null;
      return out;
    }
    if (this.first) return [this.first, ...edits];
    if (s.cut === null || !this.before) return edits;
    return api.handEdits([api.setCutter(s.part, s.cut, edits.reduce((shape, e) => api.bodyAfter(shape, e), this.before))], this.io.host().companion);
  }

  /** The panel closes, or begins again: the step stays as it is. */
  close(): void {
    if (this.running) this.back();
    this.over = true;
    this.live.stop();
    this.step?.close();
    this.step = null;
  }
}

// ------------------------------------------------------------------ where a pick goes

const dot = (a: V, b: V): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: V, b: V): V => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const along = (a: V, b: V, k: number): V => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k];
const unit = (a: V): V | null => {
  const l = Math.hypot(a[0], a[1], a[2]);
  return l > 1e-12 ? [a[0] / l, a[1] / l, a[2] / l] : null;
};

/** The shortest way that is `d` long along each of the unit directions `ways`: a corner's, where up to three faces, or two sides, each go `d`. */
export function cornerMove(ways: readonly V[], d: number): V {
  let x: V = [0, 0, 0];
  const square: V[] = [];
  for (const n of ways) {
    let q = n;
    for (const b of square) q = along(q, b, -dot(q, b));
    const l = Math.hypot(q[0], q[1], q[2]);
    if (l < 1e-6 || square.length === 3) continue;
    const u: V = [q[0] / l, q[1] / l, q[2] / l];
    x = along(x, u, (d - dot(n, x)) / l);
    square.push(u);
  }
  return x;
}

/** The way out of a triangle of a welded view, whose corners go clockwise seen from there, as the game winds them. */
function wayOut(t: Topology, [a, b, c]: readonly [number, number, number]): V | null {
  const [o, p, q] = [t.points[a]!, t.points[b]!, t.points[c]!];
  return unit(cross([q[0] - o[0], q[1] - o[1], q[2] - o[2]], [p[0] - o[0], p[1] - o[1], p[2] - o[2]]));
}

/**
 * Where a push-pull or an inset with `rows` takes the corners of the picked faces `picked`, so that the pick finds them again after the step; none for other tools, and for
 * an inset of each face by itself.
 */
export function pickMoves(op: HullToolOp, t: Topology, picked: readonly number[], rows: Rows): Move[] {
  const faces = wholeFaces(t, picked);
  const ways = new Map<number, V[]>();
  const add = (i: number, way: V): void => void (ways.get(i)?.push(way) ?? ways.set(i, [way]));
  let far: unknown;
  if (op === 'pushPull') {
    far = rows.get('opts.distance');
    const one = rows.get('opts.direction');
    const way = Array.isArray(one) ? unit(one as unknown as V) : null;
    for (const f of faces) {
      for (const x of t.corners[f]!) {
        const n = way ?? wayOut(t, x);
        if (n) for (const i of x) add(i, n);
      }
    }
  } else if (op === 'inset' && rows.get('opts.mode') !== 'each') {
    far = rows.get('opts.width');
    // The rim is the sides that one triangle has alone: every other side is inside.
    const sides = new Map<string, { a: number; b: number; n: V } | null>();
    for (const f of faces) {
      for (const x of t.corners[f]!) {
        const n = wayOut(t, x);
        if (!n) continue;
        for (const [a, b] of [[x[0], x[1]], [x[1], x[2]], [x[2], x[0]]] as const) {
          const key = a < b ? `${a},${b}` : `${b},${a}`;
          sides.set(key, sides.has(key) ? null : { a, b, n });
        }
      }
    }
    for (const s of sides.values()) {
      if (!s) continue;
      const [p, q] = [t.points[s.a]!, t.points[s.b]!];
      const inward = unit(cross([q[0] - p[0], q[1] - p[1], q[2] - p[2]], s.n));
      if (inward) for (const i of [s.a, s.b]) add(i, inward);
    }
  }
  if (typeof far !== 'number') return [];
  const outline = new Set(onePerFace(t, faces).flatMap((f) => pointsOfFace(t, f)));
  for (const f of faces) for (const i of t.faces[f]!) outline.add(i);
  return [...outline].map((i) => {
    const from = [...t.points[i]!] as V;
    return { from, to: along(from, cornerMove(ways.get(i) ?? [], far as number), 1) };
  });
}

/** Pick `s` with its places taken along. */
function movedPick(s: PickSnapshot, moves: readonly Move[]): PickSnapshot {
  const to = new Map(moves.map((m) => [String(m.from), m.to]));
  const at = (p: V): V => to.get(String(p)) ?? p;
  return { mode: s.mode, points: s.points.map(at), edges: s.edges.map(([a, b]) => [at(a), at(b)]), faces: s.faces.map((f) => f.map(at)) };
}

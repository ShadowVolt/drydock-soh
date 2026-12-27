// SPDX-License-Identifier: MIT
// render_view's `before_after`: the ship before the last change beside the ship now, from one camera at one scale.
import { committedDesign, PART_TYPES, renderWithDescription, type CustomView, type Design, type RenderOptions, type Vec3, type ViewName } from '@drydock-soh/core/api';
import { partText } from '../../part-words';
import { questions } from '../../questions';
import type { Session } from '../../session';
import { ToolRefused, type ToolResult } from '../../tool';
import { checkSize } from './cameras';

/** Where each named view looks from, and which way is up on it (core's render/cameras.rs). */
const FROM: Readonly<Record<ViewName, readonly [Vec3, Vec3]>> = {
  front: [[0, 1, 0], [0, 0, 1]],
  back: [[0, -1, 0], [0, 0, 1]],
  left: [[-1, 0, 0], [0, 0, 1]],
  right: [[1, 0, 0], [0, 0, 1]],
  top: [[0, 0, 1], [0, 1, 0]],
  bottom: [[0, 0, -1], [0, 1, 0]],
  'three-quarter': [[-1, 1, 0.8], [0, 0, 1]],
  'three-quarter-rear': [[1, -1, 0.8], [0, 0, 1]],
};

/** The share of a picture a named view leaves clear on each side. */
const MARGIN = 0.07;

/** Parts that no plain render draws, so they don't frame one. */
const UNSEEN: ReadonlySet<number> = new Set([PART_TYPES.RoomVoid, PART_TYPES.HullVoid, PART_TYPES.EnvironmentVoid, PART_TYPES.Barrier, PART_TYPES.PathWalk, PART_TYPES.PathLadder]);

const dot = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit = (a: Vec3): Vec3 => {
  const l = Math.sqrt(dot(a, a));
  return [a[0] / l, a[1] / l, a[2] / l];
};

/**
 * A named view as a camera without perspective that holds what both designs show of `only` (all parts when left out) but `leftOut`; the name itself when they show nothing.
 */
function holding(view: ViewName, designs: readonly Design[], only: readonly number[] | undefined, leftOut: ReadonlySet<number>): CustomView | ViewName {
  const lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
  for (const d of designs) {
    const { id, type } = questions.partTable(d);
    for (let i = 0; i < id.length; i++) {
      const part = id[i]!;
      if (UNSEEN.has(type[i]!) || leftOut.has(part) || (only && !only.includes(part))) continue;
      const { box } = questions.shape(d, part);
      if (!box) continue;
      for (let k = 0; k < 3; k++) {
        lo[k] = Math.min(lo[k]!, box.min[k]!);
        hi[k] = Math.max(hi[k]!, box.max[k]!);
      }
    }
  }
  if (!(lo[0]! <= hi[0]!)) return view;
  const [from, upHint] = FROM[view];
  const fwd = unit([-from[0], -from[1], -from[2]]);
  const right = unit(cross(fwd, upHint));
  const up = cross(right, fwd);
  const size: Vec3 = [hi[0]! - lo[0]!, hi[1]! - lo[1]!, hi[2]! - lo[2]!];
  const across = (axis: Vec3): number => Math.abs(axis[0]) * size[0] + Math.abs(axis[1]) * size[1] + Math.abs(axis[2]) * size[2];
  const high = Math.max(across(right), across(up), 1e-3) / (1 - 2 * MARGIN);
  const target: Vec3 = [(lo[0]! + hi[0]!) / 2, (lo[1]! + hi[1]!) / 2, (lo[2]! + hi[2]!) / 2];
  const far = Math.sqrt(dot(size, size)) + 10;
  return { eye: [target[0] - fwd[0] * far, target[1] - fwd[1] * far, target[2] - fwd[2] * far], target, up: upHint, orthoHeight: high };
}

/** "part 3, part 4 (Fin) and 12 more". */
function listed(names: Readonly<Record<string, string>>, ids: readonly number[]): string {
  const said = ids.slice(0, 10).map((id) => partText(names, id)).join(', ');
  return ids.length > 10 ? `${said} and ${ids.length - 10} more` : said;
}

/** The edges round a part's faces, holes too, by their two ends to 1/1024 ft. */
function edges(d: Design, part: number): Map<string, readonly [Vec3, Vec3]> {
  const t = questions.topology(d, part, null);
  const found = new Map<string, readonly [Vec3, Vec3]>();
  if (!t) return found;
  const at = (i: number): Vec3 => [t.points[3 * i]!, t.points[3 * i + 1]!, t.points[3 * i + 2]!];
  for (let k = 0; k < t.loopFaces.length; k++) {
    const loop = Array.from(t.loopPoints.subarray(t.loopStarts[k]!, t.loopStarts[k + 1] ?? t.loopPoints.length), at);
    loop.forEach((p, i) => {
      const ends = [p, loop[(i + 1) % loop.length]!] as const;
      found.set(ends.map((q) => q.map((x) => Math.round(x * 1024) + 0).join()).sort().join(' '), ends);
    });
  }
  return found;
}

/** The most lines that are marked: more tell nothing. */
const MOST_LINES = 3000;

/** The edges only the ship before has, and those only the ship now has, of the parts in both. A part with more than half its edges new was moved or made over: its outline says enough. */
function changedEdges(before: Design, after: Design, parts: readonly number[]): [Vec3[][], Vec3[][]] {
  const old: Vec3[][] = [], made: Vec3[][] = [];
  for (const part of parts) {
    const a = edges(before, part), b = edges(after, part);
    const lost = [...a].filter(([name]) => !b.has(name)), won = [...b].filter(([name]) => !a.has(name));
    if (lost.length * 2 > a.size) continue;
    old.push(...lost.map(([, ends]) => [...ends]));
    made.push(...won.map(([, ends]) => [...ends]));
    if (old.length + made.length > MOST_LINES) return [[], []];
  }
  return [old, made];
}

/**
 * Both drawn with `opts` from `view`, and put side by side (questions.sideBySide). A named view fits itself to what it draws, so it is made a camera without perspective here that holds both.
 * The last change is Session.lastChange; refused when there is none since the design was opened. The parts it added, changed or took away are named, and outlined when `opts` highlights nothing; no color is laid over them, as the change may be a hole or paint. The edges that a cut or another edit made or took away are drawn in the same orange, through what hides them.
 */
export async function beforeAfter(s: Session, opts: RenderOptions, view: ViewName | CustomView): Promise<ToolResult> {
  const doc = s.requireDoc('render_view');
  checkSize(opts.size);
  const change = s.lastChange;
  if (!change) throw new ToolRefused('render_view: before_after shows the last change, and none was made since the design was opened');
  const now = s.pairNow(doc);
  const before = committedDesign(change.before.design as never, change.before.companion as never);
  const after = committedDesign(now.design as never, now.companion as never);
  const camera = typeof view === 'string' ? holding(view, [before, after], opts.only, new Set(opts.leaveOut)) : view;

  const was = new Set(Array.from(questions.partTable(before).id));
  const is = new Set(Array.from(questions.partTable(after).id));
  const changed = change.changed.filter((id) => is.has(id));
  const gone = [...was].filter((id) => !is.has(id));
  // Marked only where it tells something: not over colors asked for, and not the whole ship.
  const free = !opts.highlight?.length && !opts.colorParts;
  const mark = free && changed.length < is.size ? changed : [];
  const markGone = free && gone.length < was.size ? gone : [];
  const seen = changed.filter((id) => was.has(id) && (!opts.only || opts.only.includes(id)) && !opts.leaveOut?.includes(id));
  const [lost, won] = free ? changedEdges(before, after, seen) : [[], []];
  const drawn: RenderOptions = { ...opts, view: camera, mark, markLines: won };

  // The ship before has not every part the call names.
  const there = (ids: readonly number[] | undefined): number[] | undefined => ids?.filter((id) => was.has(id));
  // Those in both ships first, so that each has one color in both pictures.
  const colors = opts.colorParts && [...opts.colorParts].sort((a, b) => Number(!was.has(a)) - Number(!was.has(b)));
  const only = there(opts.only);
  const { problems: _problems, highlight: _h, mark: _m, colorParts: _c, only: _o, ...plain } = drawn;
  const old: RenderOptions = {
    ...plain,
    mark: [...there(mark)!, ...markGone],
    markLines: lost,
    ...(drawn.highlight ? { highlight: there(drawn.highlight)! } : {}),
    ...(colors ? { colorParts: there(colors)! } : {}),
    // None of the parts asked for was there: nothing of the old ship is drawn.
    ...(only === undefined ? {} : only.length ? { only } : { leaveOut: [...was] }),
  };
  const one = renderWithDescription(before, old);
  const two = renderWithDescription(after, colors ? { ...drawn, colorParts: colors } : drawn);
  const png = questions.sideBySide([{ png: one.png, title: 'Before' }, { png: two.png, title: 'After' }]);
  const names: Readonly<Record<string, string>> = now.companion.names;
  const text = [
    `Before (left) and after (right) the last change (${change.what}), from one camera at one scale.`,
    ...(changed.length ? [`Changed or new${mark.length ? ', outlined in orange' : ''}: ${listed(names, changed)}.`] : []),
    ...(won.length || lost.length ? ['Orange lines: edges that are new, and in the first picture those that went; fainter behind other parts.'] : []),
    ...(gone.length ? [`Gone${markGone.length ? ', outlined in orange before' : ''}: ${listed(change.before.companion.names, gone)}.`] : []),
    'Now:',
    two.description,
  ].join('\n');
  return { text, images: [{ png, description: text }] };
}

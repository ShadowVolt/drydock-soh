// SPDX-License-Identifier: MIT
// The rows of a down that goes to or from a middle: a point, a line or a curve, which way the line runs, where it is, and who is in the middle. The card of a room has them
// (card-down.ts), and so has the tool that makes a room from a model, whose down is asked for before there is a room (../shape-tool.ts).
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { hasPlace, movedTo, placeOf } from '../gravity-grips';
import type { ToolForm } from '../tool-form';

/** The room's axis a line runs along, or null for one at a slant. */
const axisOf = (v: api.Vec3): 0 | 1 | 2 | null => ([0, 1, 2] as const).find((k) => Math.abs(v[k]) / Math.hypot(...v) > 1 - 1e-6) ?? null;
const AXES: readonly api.Vec3[] = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
/** The middle of a room, and the way a line through it starts out: along the longer side of its plan. */
export function middleOf(b: api.Box): { readonly at: api.Vec3; readonly along: api.Vec3 } {
  return { at: [0, 1, 2].map((k) => (b.min[k]! + b.max[k]!) / 2) as unknown as api.Vec3, along: b.max[0] - b.min[0] > b.max[1] - b.min[1] ? AXES[0]! : AXES[1]! };
}

/** A model this near to as wide as it is long and high is taken for a ball: its middle is a point. */
const EVEN = 0.9;
/** An area whose middle was only just put there, for a model: a ball's is a point and not a line. */
export function forModel(a: api.GravityArea, had: boolean, box: () => api.Box): api.GravityArea {
  const { down } = a;
  if (had || down.kind !== 'line') return a;
  const b = box();
  const sides = [0, 1, 2].map((k) => b.max[k]! - b.min[k]!);
  return Math.min(...sides) < EVEN * Math.max(...sides) ? a : { ...a, down: { kind: 'point', at: down.at, to: down.to } };
}

export interface DownOf {
  /** The area the rows are about; null: there is none, and no row stands there. */
  area(): api.GravityArea | null;
  set(to: Partial<api.GravityArea>): void;
  /** The box round the room, in its frame. */
  box(): api.Box;
  drawCurve(): void;
}

export function downRows(f: ToolForm, o: DownOf): void {
  const [t, c] = [TEXT.interior.gravity, TEXT.interior.card.down];
  const down = (): api.GravityDown | null => {
    const a = o.area();
    return a?.mode === 'on' ? a.down : null;
  };
  const on = (is: (down: api.GravityDown) => boolean) => (): boolean => {
    const now = down();
    return now !== null && is(now);
  };
  const placed = on(hasPlace);
  const middle = (): ReturnType<typeof middleOf> => middleOf(o.box());
  f.choice<'point' | 'line' | 'curve'>(t.center, [['point', t.point, t.pointTip], ['line', t.line, t.lineTip], ['curve', c.curve, t.tips.curve]], () => {
    const now = down();
    return now && hasPlace(now) ? now.kind : 'line';
  }, (k) => {
    const now = down();
    if (!now || !hasPlace(now) || now.kind === k) return;
    if (k === 'curve') return o.drawCurve();
    const at = placeOf(now);
    o.set({ down: k === 'point' ? { kind: 'point', at, to: now.to } : { kind: 'line', at, along: middle().along, to: now.to } });
  }, placed);
  f.choice<number>(t.runs, t.axes.map((word, k) => [k, word] as const), () => {
    const now = down();
    return (now?.kind === 'line' ? axisOf(now.along) : null) ?? -1;
  }, (k) => {
    const now = down();
    if (now?.kind === 'line') o.set({ down: { ...now, along: AXES[k]! } });
  }, on((x) => x.kind === 'line'));
  for (const k of [0, 1, 2] as const) {
    f.length(t.place[k], () => {
      const now = down();
      return now && hasPlace(now) ? placeOf(now)[k] : 0;
    }, (ft) => {
      const now = down();
      if (now && hasPlace(now)) o.set({ down: movedTo(now, placeOf(now).map((x, i) => (i === k ? ft : x)) as unknown as api.Vec3) });
    }, { shown: on((x) => hasPlace(x) && !(x.kind === 'line' && axisOf(x.along) === k)) });
  }
}

/** The rows after the place: drawing the curve again, and the middle itself. */
export function middleRows(f: ToolForm, o: DownOf): void {
  const t = TEXT.interior.gravity;
  const placed = (): boolean => {
    const a = o.area();
    return a?.mode === 'on' && hasPlace(a.down);
  };
  f.button(t.redraw, () => o.drawCurve(), { can: () => (placed() && o.area()!.down.kind === 'curve' ? true : null) });
  f.choice<api.GravityArea['middle']>(t.middle, [['nobody', t.nobody, t.nobodyTip], ['weightless', t.weightless, t.weightlessTip]], () => o.area()?.middle ?? 'nobody', (middle) => o.set({ middle }), placed);
}

// SPDX-License-Identifier: MIT
// The links of the picked rooms in the view, and during a drag what becomes of them (DragFigures.follow): corridors that
// stretch, gaps with their reason, those that close again, and the stairs and lifts that go along. Every gap of the ship and
// every marked entrance is drawn at all times: neither has a part of its own to be seen by.
import type * as api from '@drydock-soh/core/api';
import type { LinkView } from '../../shared/interior-protocol';
import { alongSide, between, col, outlineBox, placed, toward } from '../../shared/joint-math';
import { TEXT } from '../../shared/text';
import { runPoints } from './corridor-run';
import type { InteriorDeps, InteriorDrawing } from './deps';
import { arrow, JOINT_COLOURS, JointMarks, outlineAt, type JointMark } from './joint-marks';
import { Joints, linkRecord } from './joint-record';
import { whereTo } from './column/join-rooms';
import type { InteriorChange } from './state';

const T = TEXT.interior.links;
/** A stretch's line lies this far over its floor. */
const OVER_FT = 0.15;

export class DragLinks implements InteriorDrawing {
  private readonly marks: JointMarks;
  private readonly held: ReturnType<typeof Joints.hold>;
  private readonly off: () => void;
  private plan: api.FollowPlan | null = null;

  /** Listens to the preview board. */
  constructor(private readonly d: InteriorDeps) {
    this.marks = new JointMarks(d);
    this.held = Joints.hold(d, () => this.draw());
    this.off = d.previews.onShown((a) => this.show(a?.figures?.drag?.follow ?? null));
  }
  show(plan: api.FollowPlan | null): void {
    if (plan === this.plan) return;
    this.plan = plan;
    this.draw();
  }
  update(what: ReadonlySet<InteriorChange>): void {
    this.held.joints.update(what);
    if (what.has('rooms') || what.has('link')) this.draw();
  }
  dispose(): void {
    this.off();
    this.held.drop();
    this.marks.dispose();
  }

  private draw(): void {
    const all = this.held.joints.all ?? [];
    this.marks.set(this.plan ? this.following(this.plan, all) : all.flatMap((l) => this.standing(l)));
  }

  /** A joint as it is now. */
  private standing(l: LinkView): JointMark[] {
    const { state } = this.d;
    const picked = l.key === state.link || l.rooms.some((r) => r !== null && state.rooms.includes(r));
    const at = l.at[0]!;
    if (l.gap) {
      const words = picked ? [{ words: T.gap(T.gaps[l.gap.why]), at: l.gap.at }] : [];
      return [{ dot: l.gap.at, colour: JOINT_COLOURS.bad }, ...words];
    }
    const outline = linkRecord(this.d, l.key)?.outline ?? [];
    if (l.planned) {
      // The way in, from outside to the opening.
      const z = col(at, 2);
      const o = col(at, 3);
      return [{ line: outlineAt(at, outline), colour: JOINT_COLOURS.joint, dashed: true }, ...arrow(toward(o, z, -4), o, col(at, 1)).map((line) => ({ line, colour: JOINT_COLOURS.joint }))];
    }
    if (!picked) return [];
    if (l.kind === 'lift') return l.at.map((m) => ({ dot: col(m, 3), colour: JOINT_COLOURS.joint }));
    if (l.kind === 'ladder' || l.kind === 'stairs' || l.kind === 'slope') return [{ line: l.at.map((m) => toward(col(m, 3), col(m, 2), OVER_FT)), colour: JOINT_COLOURS.joint }];
    if (!outline.length) return [];
    const top = outlineBox(outline).max[1];
    const active = state.activeRoom;
    return [{ line: outlineAt(at, outline), colour: JOINT_COLOURS.joint }, { words: whereTo(l, active !== null && l.rooms.includes(active) ? active : null), at: placed(at, [0, top, 0]) }];
  }

  /** What follows the rooms being dragged. The preview's own picture has the parts; this says which went along, and what came apart. */
  private following(plan: api.FollowPlan, all: readonly LinkView[]): JointMark[] {
    const rooms = this.d.host().companion.rooms?.rooms ?? {};
    const out: JointMark[] = [];
    for (const s of plan.stretches) {
      const r = Object.hasOwn(rooms, s.room) ? rooms[s.room]! : null;
      if (!r) continue;
      const line = runLine(s.run).map((p) => placed(r.frame, p));
      out.push({ line, colour: JOINT_COLOURS.new }, { words: T.stretches, at: line[Math.floor(line.length / 2)]! });
    }
    for (const g of plan.gaps) out.push({ dot: g.at, colour: JOINT_COLOURS.bad }, { words: T.gap(T.gaps[g.why]), at: g.at });
    const say = (keys: readonly string[], words: string): void => {
      for (const l of all) if (keys.includes(l.key)) out.push({ dot: col(l.at[0]!, 3), colour: JOINT_COLOURS.joint }, { words, at: col(l.at[0]!, 3) });
    };
    say(plan.closes, T.closes);
    say(plan.steps, T.builtAgain);
    say(plan.lifts, T.stopMoves);
    return out;
  }
}

/** A run's middle line a little over its floor, in its own frame. */
function runLine(run: api.Run): api.Vec3[] {
  const p = runPoints(run);
  const out: api.Vec3[] = [toward(p[0]!, [0, 0, 1], OVER_FT)];
  run.legs.forEach((l, i) => {
    const [a, b] = [p[i]!, l.to];
    const n = l.bulge ? 16 : 1;
    for (let k = 1; k <= n; k++) {
      const [x, y] = alongSide([a[0], a[1]], [b[0], b[1]], l.bulge ?? 0, k / n);
      out.push([x, y, between(a, b, k / n)[2] + OVER_FT]);
    }
  });
  return out;
}

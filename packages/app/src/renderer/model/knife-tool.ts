// SPDX-License-Identifier: MIT
// The knife by hand: a hull tool like loop cut (hull-tools.ts), whose one value, `cut`, is made by clicks in the view. The panel's
// preview and Apply are ToolRun's, as every tool's; here is what the pointer and the tool's keys do. DETAIL.md, "Knife".
// Nothing here knows what opened the knife (a key, a menu, the shelf).
//
// Every answer of `draw.knife` comes at once, so none can arrive late or out of order; the pointer's line is asked for once a
// frame, for the newest place alone.
//
// A line takes to the directions of the face's edges and to square corners (knife-guides.ts), and its length and angle stand at the pointer
// and can be typed, as when a room is drawn: length, Tab, angle, Enter. A placed point can be dragged until the cut is made.
//
// Prior art: Blender's Knife Topology Tool (its keys, its snapping, its axis constraint; not Cut Through); the room tool's angles and typed
// figures (interior/side-guide.ts).
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { questions, type KnifeShown } from '@drydock-soh/core-rs';
import type { Units } from '../../shared/ipc';
import { withKeys, type Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { formatLength, fromDisplay } from '../units';
import type { WorkspaceContext } from '../workspaces';
import type { DragNumber } from '../view/drag-number';
import { KnifeLines, type KnifeMarks } from '../view/knife-lines';
import { degreesText } from '../view/plane-gizmo';
import { edgesOfFace, topologyOfPart } from './edit-selection';
import { crossing, figuresAt, guided, type KnifeFace, type KnifeSide } from './knife-guides';
import { ontoLock, SNAP_PX, type SnapHit, type SnapKind, type SnapTargets } from '../view/snap-targets';
import type { ToolView, ToolWant } from './hull-tools';

type Px = readonly [number, number];
type Mods = { shift: boolean; ctrl: boolean };

/** One click: where on the surface, and the view it was seen from. A click after the camera moved begins another KnifeLine from the last point. */
export type KnifeClick = { at: api.Vec3; from: { eye: api.Vec3 } | { along: api.Vec3 } };

/** What the knife needs of the view; made for the tool while its panel is open. */
export interface KnifeHost {
  /** The part being edited; null once edit mode is closed. */
  part(): number | null;
  /** Where a click at `px` lands: snapped to a point, an edge (Shift: its middle) or, with Ctrl, just on the face; null off the part. */
  hit(px: Px, mods: Mods): SnapHit | null;
  /** The face under `px`, by which a line is guided; null off the part. */
  face(px: Px): KnifeFace | null;
  /** The number at the pointer: the length and the angle of the line that follows it. */
  number: Pick<DragNumber, 'show' | 'hide' | 'clear' | 'typed' | 'entered' | 'typing' | 'at'>;
  units(): Units;
  /** Where `at` is drawn. */
  project(at: api.Vec3): Px;
  /** The view now, as a line takes it: the camera's place, or its direction in a flat view. */
  from(): KnifeClick['from'];
  /** `draw.knife` on the part as it is; null when there is nothing to say. */
  ask(cut: api.KnifeCut): KnifeShown | null;
  /** `fn` runs after each step of the design (an edit, an undo); the returned function stops it. */
  onStep(fn: () => void): () => void;
  /** `fn` runs at the next frame; the returned function calls it off. */
  frame(fn: () => void): () => void;
  /** The snap mark on `hit`; null takes it away. */
  mark(hit: SnapHit | null): void;
  keymap(): readonly Binding[];
  lines: Pick<KnifeLines, 'show'>;
  /** The view is drawn again. */
  redraw(): void;
  dispose(): void;
}

/** The knife's side of the view of `ctx`. */
export function knifeHost(ctx: Pick<WorkspaceContext, 'view' | 'session' | 'keymap' | 'units'>): KnifeHost {
  const lines = new KnifeLines();
  const view = ctx.view;
  view.scene.overlays.add(lines.group);
  const part = (): number | null => view.edit.part;
  // One finder a part, as its targets are that part's alone.
  let targets: { part: number; find: SnapTargets } | null = null;
  const finder = (id: number): SnapTargets => {
    if (targets?.part !== id) {
      targets?.find.dispose();
      targets = { part: id, find: view.snapTargets(null, id) };
    }
    return targets.find;
  };
  return {
    part,
    hit: (px, mods) => {
      const id = part();
      if (id === null) return null;
      // Ctrl: just the face. Shift: an edge is taken at its middle.
      const kinds: SnapKind[] = mods.ctrl ? ['face'] : ['point', 'edge', 'face'];
      return finder(id).find(px, new Set(kinds), { middle: mods.shift });
    },
    face: (px) => {
      const id = part();
      const drawn = id === null ? null : view.scene.object(id);
      const on = id === null ? null : finder(id).find(px, new Set<SnapKind>(['face']), {});
      const faces = id === null ? undefined : api.getPart(ctx.session.host.design, id)?.faces;
      if (id === null || !drawn || !faces || !on || !('face' in on.on)) return null;
      const caster = new THREE.Raycaster();
      caster.ray.copy(view.viewport.ray(px));
      const n = caster.intersectObject(drawn, false)[0]?.face?.normal.clone().transformDirection(drawn.matrixWorld);
      const t = topologyOfPart(ctx.session.host.design, id, faces as api.Face[]);
      const at = (i: number): api.Vec3 => [...t.points[i]!] as api.Vec3;
      return n ? { normal: [n.x, n.y, n.z], edges: edgesOfFace(t, on.on.face).map((e) => [at(t.edges[e]![0]), at(t.edges[e]![1])] as const) } : null;
    },
    number: view.pull.number,
    units: () => ctx.units(),
    project: (at) => view.viewport.project(at),
    from: () => {
      const v = view.viewport;
      if (v.orbit.ortho) {
        const [x, y, z] = v.basis().toward;
        return { along: [-x, -y, -z] };
      }
      const p = v.placedCamera().getWorldPosition(new THREE.Vector3());
      return { eye: [p.x, p.y, p.z] };
    },
    ask: (cut) => {
      const id = part();
      // A part deleted under the knife: the panel closes on the same step.
      if (id === null || !api.getPart(ctx.session.host.design, id)) return null;
      return questions.knife(ctx.session.host.design, id, cut);
    },
    onStep: (fn) => ctx.session.host.onChange(fn),
    frame: (fn) => {
      const n = requestAnimationFrame(fn);
      return () => cancelAnimationFrame(n);
    },
    mark: (hit) => view.snapMark.show(hit),
    keymap: () => ctx.keymap(),
    lines,
    redraw: () => view.viewport.invalidate(),
    dispose: () => {
      targets?.find.dispose();
      view.snapMark.show(null);
      lines.dispose();
      view.scene.overlays.remove(lines.group);
      view.viewport.invalidate();
    },
  };
}

const same = (a: api.Vec3, b: api.Vec3): boolean => a[0] === b[0] && a[1] === b[1] && a[2] === b[2];
const sameView = (a: KnifeClick['from'], b: KnifeClick['from']): boolean =>
  'eye' in a ? 'eye' in b && same(a.eye, b.eye) : 'along' in b && same(a.along, b.along);
const apart = (a: Px, b: Px): number => Math.hypot(a[0] - b[0], a[1] - b[1]);

/** The clicks as knifeCut takes them: a line for each run from one view; null with fewer than two. */
export function cutOf(clicks: readonly KnifeClick[]): api.KnifeCut | null {
  if (clicks.length < 2) return null;
  const runs: { from: KnifeClick['from']; points: api.Vec3[] }[] = [];
  // Each segment is seen from the view of the click that ends it.
  for (let i = 1; i < clicks.length; i++) {
    const c = clicks[i]!;
    const run = runs.at(-1);
    if (run && sameView(run.from, c.from)) run.points.push(c.at);
    else runs.push({ from: c.from, points: [clicks[i - 1]!.at, c.at] });
  }
  return { lines: runs.map((r) => ({ points: r.points, ...r.from })) };
}

/** A lone click drawn as a line of one place. */
function dot(at: api.Vec3): KnifeShown {
  return { places: Float64Array.from(at), starts: Uint32Array.of(0), on: Uint8Array.of(2), cuts: Uint8Array.of(0), stop: null };
}

/** Whether a line has a stretch that would be left off: a place that parts no face, before its line's last. */
function looseIn(s: KnifeShown): boolean {
  const last = new Set<number>([...s.starts].map((n) => n - 1));
  last.add(s.places.length / 3 - 1);
  return s.cuts.some((c, i) => c === 0 && !last.has(i));
}

const AXES = ['X', 'Y', 'Z'] as const;
/** How near the line's own end a click is the same place again, in pixels. */
const SAME_PX = 2;
/** How near a placed point a press takes it, in pixels. */
const GRAB_PX = 9;

/** Where the pointer puts a point: the place, its line's figures, and the guides that it holds to. */
interface Place {
  readonly hit: SnapHit;
  readonly guides: readonly (readonly [api.Vec3, api.Vec3])[];
  readonly figures: { readonly ft: number; readonly deg: number | null } | null;
  /** It is the first point, which closes the outline. */
  readonly closes: boolean;
}

/**
 * What the knife does with the view while its panel is open. A click adds a point and sets the row `cut` (v.set), which previews; a press
 * on a placed point that moves drags it, and any other press that moves counts as a click where it is let go, so no selection box is
 * drawn; a click on the first point, or a double click, closes the outline, and no line follows the pointer then; a right click closes
 * the tool (v.close); Ctrl+Z takes back a click or a drag (`undo`). Its keys: X, Y and Z hold the next point to an axis, Enter cuts (v.apply), or with a figure typed puts the point
 * there.
 */
export function knifePointer(v: ToolView): ToolWant {
  const host = v.knife();
  const T = TEXT.toolPanel.handles;
  let clicks: readonly KnifeClick[] = [];
  /** What the clicks were before each change, for Ctrl+Z. */
  let past: (readonly KnifeClick[])[] = [];
  /** The part the clicks are on. */
  let part: number | null = null;
  /** `draw.knife`'s answer for the clicks. */
  let shown: KnifeShown | null = null;
  /** The row `cut` holds what the clicks made: empty again, the user cleared it in the panel. */
  let set = false;
  let lock: 0 | 1 | 2 | null = null;
  /** The last click left a point at the pointer, so a second one there closes. */
  let added = false;
  let at: { px: Px; mods: Mods } | null = null;
  let waiting: (() => void) | null = null;
  /** A press that has moved: the placed point it drags, by its place among the clicks, or null for a click to come. */
  let pressed: { readonly i: number | null; over: boolean } | null = null;
  /** The clicks with the dragged point where it is now; null where the lines can't go there. */
  let trial: readonly KnifeClick[] | null = null;

  const drawn = (): KnifeShown | null => (clicks.length === 1 ? dot(clicks[0]!.at) : shown);
  const draw = (next: KnifeShown | null, by: KnifeMarks = {}): void => {
    host.lines.show(drawn(), next, by);
    host.redraw();
  };
  const keys = (words: string): string => withKeys(words, host.keymap());

  /** Whether the outline is closed: its last point is its first. */
  const closed = (): boolean => clicks.length > 3 && same(clicks[0]!.at, clicks.at(-1)!.at);

  /** What counts now, or why the line can't go on. */
  const say = (): void => {
    const K = TEXT.knife;
    const n = clicks.length;
    const held = lock === null ? '' : K.held(AXES[lock]);
    if (shown?.stop) return v.status(K.stopped(shown.stop.why));
    if (n === 0) return v.status([held, TEXT.toolPanel.hints.knifeCut].filter(Boolean).join(' '));
    if (closed()) return v.status(keys(T.knifeClosed));
    const words = [held, shown && looseIn(shown) ? K.looseEnd : K.points(n), T.knifeTypes, n >= 2 ? K.cutKey : '', n >= 3 ? K.closes : '', K.otherKeys];
    v.status(keys(words.filter(Boolean).join(' ')));
  };

  const take = (next: readonly KnifeClick[]): void => {
    clicks = next;
    part = host.part();
    const cut = cutOf(clicks);
    shown = cut ? host.ask(cut) : null;
    set = cut !== null;
    v.set('cut', cut ?? undefined, cut ? TEXT.knife.lines(cut.lines.length) : undefined);
    draw(null);
    say();
  };
  const commit = (next: readonly KnifeClick[]): void => {
    past.push(clicks);
    take(next);
  };

  /** Lines of another part, or cleared in the panel, are gone. */
  const fresh = (): void => {
    if (!clicks.length || (host.part() === part && !(set && !v.values().has('cut')))) return;
    clicks = [];
    past = [];
    shown = null;
    set = false;
    added = false;
    draw(null);
  };

  /** The placed point under `px`; of several the nearest. */
  const grabAt = (px: Px): number | null => {
    let best: number | null = null;
    let most = GRAB_PX;
    clicks.forEach((c, i) => {
      const d = apart(px, host.project(c.at));
      if (d <= most && (best === null || d < most)) [best, most] = [i, d];
    });
    return best;
  };

  /** The lines that meet at the point looked for: the next one's, or both of placed point `i`'s. */
  const sidesOf = (i: number | null): KnifeSide[] => {
    if (i === null) {
      const last = clicks.at(-1);
      return last ? [{ from: last.at, beyond: clicks.at(-2)?.at ?? null }] : [];
    }
    const ring = closed();
    const all = ring ? clicks.slice(0, -1) : clicks;
    const k = i % all.length;
    const of = (j: number): api.Vec3 | null => all[ring ? (j + all.length) % all.length : j]?.at ?? null;
    return [[k - 1, k - 2], [k + 1, k + 2]].flatMap(([a, b]): KnifeSide[] => {
      const from = of(a!);
      return from ? [{ from, beyond: of(b!) }] : [];
    });
  };

  /** What is typed at the pointer, in feet and degrees. */
  const typed = (): { length: number | null; angle: number | null } => {
    const long = host.number.at(0);
    return { length: long === null ? null : fromDisplay(long, host.units()), angle: host.number.at(1) };
  };

  /** Where the next point would go with the pointer at `px`, or placed point `i` when it is dragged there. */
  const next = (px: Px, mods: Mods, i: number | null = null): Place | null => {
    const hit = host.hit(px, mods);
    if (!hit) return null;
    const first = clicks[0];
    const sides = sidesOf(i);
    const side = sides[0];
    const said = typed();
    const typing = said.length !== null || said.angle !== null;
    const place = (to: SnapHit, guides: Place['guides'] = [], face: KnifeFace | null = null, closes = false): Place => ({ hit: to, guides, closes, figures: side ? figuresAt(to.at, side, face) : null });
    /** `q` as the surface has it there, as it is seen; to the bit where it is on it. */
    const onto = (q: api.Vec3): SnapHit | null => {
      const there = host.hit(host.project(q), { shift: false, ctrl: true });
      if (!there) return null;
      return Math.hypot(there.at[0] - q[0], there.at[1] - q[1], there.at[2] - q[2]) < 1e-6 ? { ...there, at: q } : there;
    };
    if (i === null && lock !== null && side) {
      // Level with the target along the axis, then onto the surface as it is seen there.
      let q = ontoLock(side.from, hit.at, { kind: 'axis', axis: lock });
      if (said.length !== null) {
        const far = Math.abs(said.length) * (q[lock]! < side.from[lock]! ? -1 : 1);
        q = side.from.map((x, k) => (k === lock ? x + far : x)) as unknown as api.Vec3;
      }
      const there = onto(q);
      return there && place(there);
    }
    // The first point is a target too, so an outline closes on it though it is no point of the part.
    if (i === null && !mods.ctrl && !typing && clicks.length >= 3 && first && apart(px, host.project(first.at)) <= SNAP_PX) {
      return place({ ...hit, at: first.at, px: host.project(first.at) }, [], null, true);
    }
    const face = side ? host.face(px) : null;
    // A point of the part comes before any guide, and so does the middle of an edge that Shift asks for.
    if (!face || (!typing && (hit.kind === 'point' || (hit.kind === 'edge' && mods.shift)))) return place(hit, [], face);
    const g = guided(hit.at, sides, face, { snap: !mods.ctrl, level: i === null && clicks.length >= 3 && first ? first.at : null, typed: said });
    if (!g || !(g.guides.length || typing)) return place(hit, [], face);
    if (hit.kind === 'edge' && !typing) {
      // The line still ends on the edge: where it crosses it.
      const on = crossing(side!.from, g.at, hit.at, face);
      return on && apart(px, host.project(on)) <= 2 * SNAP_PX ? place({ ...hit, at: on, px: host.project(on) }, g.guides, face) : place(hit, [], face);
    }
    const there = onto(g.at);
    return there ? place(there, g.guides, face) : typing ? null : place(hit, [], face);
  };

  /** The line's length and angle at the pointer. `loose`: no button is held. */
  const figures = (p: Place | null, loose: boolean): void => {
    if (!at || !p?.figures) {
      // What is typed stays while the place it gives is off the part.
      if (!host.number.typing) host.number.hide();
      return;
    }
    const { ft, deg } = p.figures;
    const u = host.units();
    host.number.show(at.px, [formatLength(ft, u, u === 'm' ? 2 : 3), ...(deg === null ? [] : [T.angle(degreesText(deg))])], { loose });
  };

  /** A point more, unless the line to it can't go there. */
  const add = (place: api.Vec3): void => {
    const all = [...clicks, { at: place, from: host.from() }];
    const cut = cutOf(all);
    const answer = cut ? host.ask(cut) : null;
    if (answer?.stop && !shown?.stop) {
      draw(answer);
      v.status(TEXT.knife.stopped(answer.stop.why));
      return;
    }
    added = true;
    host.number.clear();
    commit(all);
  };

  /** The dragged point `i` where the pointer is: the lines as they would run. */
  const lookMoved = (i: number): void => {
    const p = at ? next(at.px, at.mods, i) : null;
    host.mark(p?.hit ?? null);
    figures(p, false);
    trial = null;
    if (!p) return;
    const moved: KnifeClick = { at: p.hit.at, from: host.from() };
    const twin = closed() && (i === 0 || i === clicks.length - 1);
    const all = clicks.map((c, k) => (k === i ? moved : twin && (k === 0 || k === clicks.length - 1) ? { at: moved.at, from: c.from } : c));
    const cut = cutOf(all);
    const answer = cut ? host.ask(cut) : null;
    host.lines.show(answer ?? dot(moved.at), null, { guides: p.guides, grab: moved.at });
    host.redraw();
    if (answer?.stop) return v.status(TEXT.knife.stopped(answer.stop.why));
    trial = all;
    v.status(keys(T.knifeMoves));
  };

  const look = (): void => {
    waiting = null;
    fresh();
    const i = pressed?.i ?? null;
    if (i !== null) return lookMoved(i);
    // A closed outline is done: no line follows the pointer any more.
    const p = at && !closed() ? next(at.px, at.mods) : null;
    const last = clicks.at(-1);
    const grab = at && !pressed && !host.number.typing ? grabAt(at.px) : null;
    const line = p && last ? cutOf([last, { at: p.hit.at, from: host.from() }]) : null;
    const answer = line ? host.ask(line) : null;
    host.mark(p?.hit ?? null);
    draw(answer, { guides: p?.guides ?? [], closes: p?.closes ? p.hit.at : null, grab: grab === null ? null : clicks[grab]!.at });
    figures(last ? p : null, true);
    if (p?.closes) v.status(T.knifeCloses);
    else if (grab !== null) v.status(T.knifePoint);
    else if (answer?.stop) v.status(TEXT.knife.stopped(answer.stop.why));
    else if (clicks.length) say();
  };

  const hover = (px: Px, mods: Mods): void => {
    at = { px, mods };
    waiting ??= host.frame(look);
  };
  /** What waits for the next frame is done now, or dropped. */
  const settle = (done: boolean): void => {
    if (!waiting) return;
    waiting();
    waiting = null;
    if (done) look();
  };

  const rest = (): void => {
    settle(false);
    host.mark(null);
    host.number.hide();
    draw(null);
  };

  const click = (px: Px, mods: Mods): boolean => {
    fresh();
    if (host.part() === null) return false;
    settle(false);
    added = false;
    if (closed()) {
      say();
      return true;
    }
    const p = next(px, mods);
    // Taken all the same: a click past the part must not change edit mode's pick.
    if (!p) {
      v.status(TEXT.knife.offPart);
      return true;
    }
    const last = clicks.at(-1);
    if (last && (same(last.at, p.hit.at) || apart(host.project(last.at), host.project(p.hit.at)) < SAME_PX)) added = true;
    else add(p.hit.at);
    return true;
  };

  /** The dragged point stays where it is, or goes back. */
  const letGo = (keep: boolean): void => {
    settle(keep);
    const all = trial;
    trial = null;
    host.number.hide();
    if (keep && all) return commit(all);
    host.mark(null);
    draw(null);
    // Where the lines can't go is said already.
    if (!keep) say();
  };

  const hold = (axis: 0 | 1 | 2) => (): void => {
    lock = lock === axis ? null : axis;
    say();
    if (at) hover(at.px, at.mods);
  };

  const offStep = host.onStep(() => {
    fresh();
    const cut = cutOf(clicks);
    if (!cut) return;
    // The surface may have moved under the lines: run again over it as it is now.
    shown = host.ask(cut);
    draw(null);
    if (shown?.stop) say();
  });
  host.number.typed(() => {
    if (at) hover(at.px, at.mods);
  });
  // With a figure typed Enter puts the point there; else it is the cut's.
  host.number.entered(() => {
    if (pressed && pressed.i !== null && !pressed.over) {
      letGo(true);
      pressed = { i: null, over: true };
    } else if (at) {
      click(at.px, at.mods);
      hover(at.px, at.mods);
    }
  });

  return {
    layer: 'knife',
    // The line's figures stand at the pointer, so no part's name does.
    name: () => (clicks.length ? '' : null),
    hover,
    left: () => {
      at = null;
      rest();
    },
    click,
    shiftClick: click,
    double: () => {
      fresh();
      const first = clicks[0];
      const last = clicks.at(-1);
      // The first click of the two added the point; this one gives the first point again.
      if (added && first && last && clicks.length >= 3 && !same(first.at, last.at)) add(first.at);
      added = false;
      return true;
    },
    menu: () => v.close(),
    drag: {
      takes: () => true,
      // Before the view's handles, which the knife has no use for.
      first: () => true,
      move: (a, b, mods) => {
        if (!pressed) {
          fresh();
          const i = grabAt(a);
          pressed = { i, over: false };
          if (i !== null) host.number.clear();
        }
        if (!pressed.over) hover(b, mods);
      },
      end: (keep) => {
        const p = pressed;
        if (p && !p.over && p.i !== null) letGo(keep);
        pressed = null;
        if (!p || p.over || p.i !== null) return;
        if (keep && at) click(at.px, at.mods);
        else rest();
      },
    },
    stop: () => {
      offStep();
      settle(false);
      host.mark(null);
      host.number.typed(null);
      host.number.entered(null);
      host.number.hide();
    },
    keys: {
      'knife.cut': () => {
        fresh();
        if (clicks.length < 2) v.status(TEXT.knife.needTwo);
        else v.apply();
      },
      'knife.axisX': hold(0),
      'knife.axisY': hold(1),
      'knife.axisZ': hold(2),
    },
    undo: {
      takes: () => clicks.length > 0,
      run: () => {
        fresh();
        added = false;
        take(past.pop() ?? clicks.slice(0, -1));
        if (at) hover(at.px, at.mods);
      },
    },
  };
}

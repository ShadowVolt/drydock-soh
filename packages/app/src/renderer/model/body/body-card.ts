// SPDX-License-Identifier: MIT
// The group Shape in the right column, while something is picked in edit mode: for points Runs On and Corner; for lines Straight and Curved, Soft and Hard, Steps, and
// the handles of one line, typed; for areas Flat, One Way (along or across, whose direction is drawn on the areas while a button is pointed at) and Smooth, for smooth
// ones the slider Round, and Turn Diagonal; and always New Lines Are Straight with what the body costs in triangles. On a part without a net the first press gives it one, but Hard and Soft do what Mark
// Sharp and Clear Sharp do there. The button that holds for the whole pick is lit. The same acts are in the Mesh menu (BODY_ACTIONS).
//
// A part drawn with Loft and a piece with an outline of its own are shaped there: the group stays away, or one press would put lines in the place of the drawing.
//
// What a pick is, the core says (api.bodyReading), once for each pick and step. On an older part of thousands of faces that takes a while: there it is asked once the pick
// rests, so that picking stays as quick as it was.
import './body.css';
import * as api from '@drydock-soh/core/api';
import type { ActionId } from '../../../shared/keys';
import type { Topology } from '../../../shared/packed-topology';
import { TEXT } from '../../../shared/text';
import { button, Check, field, lengthText, Settled, TypedField } from '../../interior/fields';
import type { StatusFn } from '../../status-message';
import { el, setText } from '../../systems/dom';
import { parseLength } from '../../units';
import { drawingFor } from '../../view/drawn-forms';
import { partCapabilities } from '../../view/part-capabilities';
import { rowOf } from '../../view/part-rows';
import type { WorkspaceContext } from '../../workspaces';
import type { MenuChoice } from '../edit-menus';
import type { EditMode } from '../edit-mode';
import type { EditSelection, ElementMode } from '../edit-selection';
import { shadingEdit } from '../element-transform';
import { directionFor, sidedAreas, wayLines, wayNow, WAYS, type Piece, type Way } from './one-way';
import { keptRoomOf } from './room-net';
import { ShownLines } from './shown-lines';

const T = TEXT.model.body.card;

/** The acts on points, lines and areas, in the order of the menu, each with the kind of element it works on. */
export const BODY_ACTIONS = {
  'body.runsOn': 'points',
  'body.corner': 'points',
  'body.straight': 'edges',
  'body.curved': 'edges',
  'body.soft': 'edges',
  'body.hard': 'edges',
  'body.flat': 'faces',
  'body.oneWay': 'faces',
  'body.smooth': 'faces',
  'body.turnDiagonal': 'faces',
} as const satisfies Partial<Record<ActionId, 'points' | 'edges' | 'faces'>>;
export type BodyAction = keyof typeof BODY_ACTIONS;

/** The most steps a line is divided into (rust/src/companion/body.rs MOST_STEPS). */
const MOST_STEPS = 64;
/** On a part without a net, a pick is read once it rests when the last reading took longer than this, or the part has more faces than that. */
const SLOW_MS = 8;
const MANY = 1000;
const REST_MS = 150;

// ------------------------------------------------------------------ the acts

/** What an edit by hand is wrapped by: live symmetry and the linked copies. */
const hands = (edit: EditMode): Pick<api.Companion, 'symmetry' | 'links'> => ({ symmetry: edit.live(), links: edit.links() });
/** What the core has to say of an act that went through, as that nothing of the pick can bend. */
const told = (notes: readonly string[]): string | null => (notes.length ? notes.join(' ') : null);

/** The step of an act on `elements`, which are of the kind it works on. */
function editOf(edit: EditMode, s: EditSelection, action: BodyAction, elements: api.MeshElements, way: Way, view: ActView): api.Edit[] {
  const { part } = s;
  const one = (e: api.Edit): api.Edit[] => api.handEdits([e], hands(edit));
  switch (action) {
    case 'body.runsOn':
    case 'body.corner':
      return one(api.setPoints(part, elements, { corner: action === 'body.corner' }));
    case 'body.straight':
    case 'body.curved':
      // Curved leaves a line that was bent by hand to its neighbors again.
      return one(api.setLines(part, elements, action === 'body.straight' ? { straight: true } : { straight: false, handles: null }));
    case 'body.soft':
    case 'body.hard':
      // A part that keeps no lines gets none for this: it is marked, as Mesh › Shading marks it.
      if (!edit.body.subject) return shadingEdit(action === 'body.hard' ? 'mesh.markSharp' : 'mesh.clearSharp', part, elements, edit.live(), edit.links());
      return one(api.setLines(part, elements, { hard: action === 'body.hard' }));
    case 'body.flat':
      return one(api.setAreas(part, elements, { shape: 'flat' }));
    case 'body.smooth':
      return one(api.setAreas(part, elements, { shape: 'smooth' }));
    case 'body.oneWay': {
      const across = directionFor(pickedAreas(s), way) ?? (way === 'along' ? [0, 1, 0] : [1, 0, 0]);
      return one(api.setAreas(part, elements, { shape: 'oneWay', across }));
    }
    case 'body.turnDiagonal':
      return one(api.setAreas(part, elements, { turned: !turnedNow(edit, s, elements, view.host) }));
  }
}

/** The picked areas with their directions, whatever kind is picked: areas round whose points or lines all are picked count. */
function pickedAreas(s: EditSelection): ReturnType<typeof sidedAreas> {
  const e = s.elementsAs('faces');
  if (!e) return [];
  if ('faces' in e) return sidedAreas(s.topology, e.faces);
  if (s.mode === 'faces') return sidedAreas(s.topology, s.picked);
  const ids = 'areas' in e ? new Set(e.areas) : new Set<number>();
  return sidedAreas(s.topology, s.topology.areas?.flatMap((id, f) => (ids.has(id) ? [f] : [])) ?? []);
}

/** Whether all picked areas have their triangles parted the other way already. Of a part without a net the core alone knows. */
function turnedNow(edit: EditMode, s: EditSelection, areas: api.MeshElements, host: ActView['host']): boolean {
  if (!host) return false;
  const { design, companion } = host();
  try {
    return api.bodyReading(design, companion, s.part, areas, edit.body.subject?.cut ?? null).turned === true;
  } catch {
    // What is wrong with the pick, the step itself says.
    return false;
  }
}

/** Where the points of the body go by `edits`, so that a pick follows them; none where it keeps no lines, or the core refuses, which the step says. */
function movesOf(edit: EditMode, edits: () => api.Edit[]): { from: api.Vec3; to: api.Vec3 }[] {
  const { shape } = edit.body;
  if (!shape) return [];
  try {
    const next = edit.body.after(edits());
    const to = new Map(next.points.map((p) => [p.id, p.at]));
    return shape.points.flatMap((p) => {
      const at = to.get(p.id);
      return at && at.some((v, k) => v !== p.at[k]) ? [{ from: api.applyPoint(shape.frame, p.at), to: api.applyPoint(next.frame, at) }] : [];
    });
  } catch {
    return [];
  }
}

/** What the acts need beside edit mode: the status bar, and the ship. */
export interface ActView {
  readonly status?: StatusFn;
  host?(): { readonly design: api.Design; readonly companion: api.Companion };
}

/**
 * Runs one of them on the pick, as one step (edit-actions.ts registers them all). The pick is read as the kind the act works on, as Delete reads it. One Way asks which
 * way in a small menu when `way` is left out, and does nothing before that.
 */
export function bodyAct(edit: EditMode, action: BodyAction, view: ActView = {}, way?: Way): void {
  const { status = () => undefined } = view;
  const s = edit.selection;
  if (!s) return;
  if (edit.onEnds) return status(TEXT.interior.gameParts.pathOnly, 'problem');
  const kind = BODY_ACTIONS[action];
  const elements = s.elementsAs(kind);
  if (!elements) return status(s.picked.length && kind !== 'points' ? TEXT.edit.noWhole[kind] : TEXT.edit.nothingPicked, 'problem');
  if (action === 'body.oneWay' && !way) {
    const choices = WAYS.map((id): MenuChoice<Way> => ({ id, label: T[id], tip: T[`${id}Tip`], enabled: true }));
    edit.choose(T.whichWay, choices, (c) => {
      if (edit.selection !== s) return;
      bodyAct(edit, action, view, c.id);
      edit.userActed();
    });
    return;
  }
  const edits = (): api.Edit[] => editOf(edit, s, action, elements, way ?? 'along', view);
  // Flat alone moves points.
  void edit.stepWithPickBack(s, TEXT.actions[action], edits, action === 'body.flat' ? movesOf(edit, edits) : [], status, told);
}

// ------------------------------------------------------------------ the card

/** The pick that a typed number is for. The same object as long as the pick is the same, so that what is half typed stays with it. */
interface Of {
  readonly key: string;
  readonly part: number;
  readonly cut: number | null;
  readonly elements: api.MeshElements;
  /** Of one bent line: its handles as they are typed so far, so that a second number typed before the first has landed starts from it. */
  handles: readonly [api.Vec3, api.Vec3] | null;
}

/** Whether a button holds for the whole pick. */
const HOLDS: Readonly<Record<Exclude<BodyAction, 'body.oneWay' | 'body.turnDiagonal'>, (r: api.BodyReading) => boolean>> = {
  'body.runsOn': (r) => r.corner === false,
  'body.corner': (r) => r.corner === true,
  'body.straight': (r) => r.straight === true,
  'body.curved': (r) => r.straight === false,
  'body.soft': (r) => r.hard === false,
  'body.hard': (r) => r.hard === true,
  'body.flat': (r) => r.shape === 'flat',
  'body.smooth': (r) => r.shape === 'smooth',
};
const TIPS: Readonly<Record<BodyAction, string>> = {
  'body.runsOn': T.runsOnTip, 'body.corner': T.cornerTip, 'body.straight': T.straightTip, 'body.curved': T.curvedTip, 'body.soft': T.softTip, 'body.hard': T.hardTip,
  'body.flat': T.flatTip, 'body.oneWay': T.oneWayTip, 'body.smooth': T.smoothTip, 'body.turnDiagonal': T.turnDiagonalTip,
};

function light(b: HTMLButtonElement, on: boolean): void {
  b.classList.toggle('on', on);
  b.setAttribute('aria-pressed', String(on));
}

export class BodyCard {
  readonly element = el('div', 'body-card');
  private readonly count = el('p', 'body-count');
  private readonly acts = new Map<BodyAction, HTMLButtonElement>();
  private readonly halves = new Map<Way, HTMLButtonElement>();
  private readonly of: Readonly<Record<ElementMode, HTMLElement>>;
  private readonly steps: TypedField<Of>;
  private readonly bends = el('div', 'body-handles');
  private readonly bendsIn = el('div', 'body-sub');
  private readonly handles: readonly (readonly TypedField<Of>[])[];
  /** How round the pick is to be. It is drawn as it is dragged (BodyDrag), is one step when let go, and starts from 0 again. */
  private readonly round = el('input');
  private readonly roundIs = el('output');
  private readonly roundRow = el('label', 'body-round');
  /** The pick that Round is dragged on. */
  private rounding: Of | null = null;
  private readonly plain: Check;
  private readonly costs = el('p', 'body-dim');
  private readonly lines: ShownLines;
  /** What is drawn in the view for the button or the field that is pointed at. */
  private pointed: (() => readonly Piece[]) | null = null;
  private mode: ElementMode | null = null;

  private pick: Of | null = null;
  /** What `pick` was read from. */
  private pickRead: { readonly picked: readonly number[]; readonly t: Topology; readonly mode: ElementMode } | null = null;
  /** What the core was asked last, and on which view of the part: the step that gives a part its net names its areas anew. */
  private asked: { readonly d: api.Design; readonly c: api.Companion; readonly t: Topology; readonly of: Of; readonly said: api.BodyReading | null } | null = null;
  /** The part that takes long to read, and whether the pick has rested. */
  private slow: number | null = null;
  private rested = false;
  private readonly rest = new Settled(() => {
    this.rested = true;
    this.draw();
  }, REST_MS);

  private host: WorkspaceContext['session']['host'];
  private offHost: () => void = () => undefined;
  private offPick: () => void = () => undefined;
  private readonly offs: (() => void)[] = [];
  private due = false;
  private gone = false;

  /** `shown` is told whenever the card comes or goes: its group in the column goes with it. */
  constructor(private readonly ctx: WorkspaceContext, private readonly shown: (on: boolean) => void = () => undefined) {
    this.lines = new ShownLines(() => ctx.view);
    this.steps = new TypedField<Of>({ take: (text, of) => this.enterSteps(text, of) });
    this.steps.input.dataset.field = 'steps';
    this.handles = [0, 1].map((end) => [0, 1, 2].map((axis) => this.handleField(end as 0 | 1, axis as 0 | 1 | 2)));
    const ends = this.handles.map((fields, end) => {
      const row = el('div', 'body-handle');
      row.append(...fields.map((f) => f.element));
      const box = el('div');
      box.title = T.handlesTip;
      box.append(el('span', 'body-dim', T.handle(end + 1)), row);
      this.pointing(box, () => this.handleLine(end));
      return box;
    });
    this.bends.append(this.bendsIn, ...ends);
    this.of = {
      points: this.box(this.seg('body.runsOn', 'body.corner')),
      edges: this.box(this.seg('body.straight', 'body.curved'), this.seg('body.soft', 'body.hard'), field(T.steps, this.steps.element, T.stepsTip), this.bends),
      faces: this.box(this.ways(), this.roundRow, this.act('body.turnDiagonal')),
    };
    Object.assign(this.round, { type: 'range', min: '0', max: '100', step: '1' });
    this.round.dataset.field = 'round';
    this.round.addEventListener('input', () => this.dragRound());
    this.round.addEventListener('change', () => this.setRound());
    this.roundRow.title = T.roundTip;
    this.roundRow.append(el('span', '', T.round), this.round, this.roundIs);
    this.showRound(0);
    this.plain = new Check(T.plainLines, (on) => this.setPlain(on), T.plainLinesTip);
    this.element.append(this.count, this.of.points, this.of.edges, this.of.faces, this.plain.element, this.costs);

    const { edit } = ctx.view;
    this.host = ctx.session.host;
    this.offHost = this.host.onChange(() => this.later());
    this.offs.push(
      ctx.session.onState(() => this.follow()),
      edit.onChange(() => this.bind()),
      edit.body.onChange((what) => void (what !== 'ahead' && this.later())),
      ctx.view.onUnits(() => this.later()),
      ctx.view.steps.onCaughtUp(() => this.later()),
    );
    this.element.hidden = true;
    this.shown(false);
    this.bind();
    this.draw();
  }

  // ------------------------------------------------------------------ its parts

  private box(...of: HTMLElement[]): HTMLElement {
    const b = el('div', 'body-of');
    b.append(...of);
    return b;
  }
  private act(a: BodyAction): HTMLButtonElement {
    const b = button(TEXT.actions[a], () => void this.ctx.actions.run(a, 'edit'));
    b.title = TIPS[a];
    b.dataset.act = a;
    this.acts.set(a, b);
    return b;
  }
  private seg(...of: BodyAction[]): HTMLElement {
    const s = el('div', 'seg');
    s.setAttribute('role', 'group');
    s.append(...of.map((a) => this.act(a)));
    return s;
  }
  /** Flat, One Way with its two halves under its name, and Smooth. */
  private ways(): HTMLElement {
    const all = el('div', 'body-ways');
    all.setAttribute('role', 'group');
    const name = el('span', 'body-one-way', TEXT.actions['body.oneWay']);
    name.title = T.oneWayTip;
    const halves = WAYS.map((way) => {
      const b = button(T[way], () => {
        bodyAct(this.ctx.view.edit, 'body.oneWay', { status: this.ctx.status, host: () => this.ctx.session.host }, way);
        this.ctx.view.edit.userActed();
      });
      b.title = T[`${way}Tip`];
      b.dataset.way = way;
      b.setAttribute('aria-label', `${TEXT.actions['body.oneWay']}, ${T[way]}`);
      this.pointing(b, () => {
        const s = this.ctx.view.edit.selection;
        return s ? this.onBothHalves(wayLines(pickedAreas(s), way)) : [];
      });
      this.halves.set(way, b);
      return b;
    });
    all.append(this.act('body.flat'), name, ...halves, this.act('body.smooth'));
    return all;
  }
  private handleField(end: 0 | 1, axis: 0 | 1 | 2): TypedField<Of> {
    const f = new TypedField<Of>({ take: (text, of) => this.enterHandle(text, of, end, axis) });
    const letter = 'XYZ'[axis]!;
    f.element.querySelector<HTMLElement>('.num')!.prepend(el('span', `ax ax-${letter.toLowerCase()}`, letter));
    f.element.title = TEXT.ship.axisTip(axis);
    f.input.setAttribute('aria-label', `${T.handle(end + 1)} ${letter}`);
    f.input.dataset.field = `handle-${end + 1}-${letter.toLowerCase()}`;
    return f;
  }
  /** While `e` is pointed at, or typed in, what `lines` gives is drawn over the ship. */
  private pointing(e: HTMLElement, lines: () => readonly Piece[]): void {
    const on = (): void => {
      this.pointed = lines;
      this.lines.show(lines());
    };
    const off = (): void => {
      if (this.pointed !== lines) return;
      this.pointed = null;
      this.lines.show([]);
    };
    e.addEventListener('pointerenter', on);
    e.addEventListener('pointerleave', off);
    e.addEventListener('focusin', on);
    e.addEventListener('focusout', off);
  }
  private onBothHalves(pieces: readonly Piece[]): readonly Piece[] {
    const mirror = this.ctx.view.edit.mirror();
    return mirror ? [...pieces, ...pieces.map(([a, b]): Piece => [api.mirrorPoint(a, mirror), api.mirrorPoint(b, mirror)])] : pieces;
  }
  /** One handle of the picked line, from its end. */
  private handleLine(end: number): readonly Piece[] {
    const way = this.pick?.handles?.[end];
    const line = this.pick && 'edges' in this.pick.elements ? this.pick.elements.edges[0] : undefined;
    if (!way || !line || !('a' in line)) return [];
    const at = end === 0 ? line.a : line.b;
    return this.onBothHalves([[at, [at[0] + way[0], at[1] + way[1], at[2] + way[2]]]]);
  }

  // ------------------------------------------------------------------ what it follows

  /** Another design is open. */
  private follow(): void {
    const { host } = this.ctx.session;
    if (host === this.host) return;
    this.offHost();
    this.host = host;
    this.offHost = host.onChange(() => this.later());
    this.later();
  }
  private bind(): void {
    this.offPick();
    this.offPick = this.ctx.view.edit.selection?.onChange(() => this.later()) ?? (() => undefined);
    this.later();
  }
  /** Once for all that changed together. */
  private later(): void {
    if (this.due || this.gone) return;
    this.due = true;
    const run = (): void => {
      this.due = false;
      if (!this.gone) this.draw();
    };
    if (typeof requestAnimationFrame === 'function') requestAnimationFrame(run);
    else queueMicrotask(run);
  }

  // ------------------------------------------------------------------ what it shows

  /** What is picked, when that is of a part that has lines and areas; null hides the card. */
  private picked(): EditSelection | null {
    const { edit } = this.ctx.view;
    const s = edit.selection;
    if (!s?.picked.length || edit.onEnds) return null;
    const { design, companion } = this.ctx.session.host;
    const row = rowOf(design, s.part);
    const drawn = drawingFor(companion, s.part);
    return (row !== null && (partCapabilities(row.type).canSymmetry || keptRoomOf(companion, s.part) !== null)) && (!drawn || drawn.kind === 'body') ? s : null;
  }

  private draw(): void {
    const s = this.picked();
    // Another pick, by a key say, while Round is held.
    if (this.rounding && (!s || this.pickOf(s) !== this.rounding)) this.dropRound();
    if (this.element.hidden === (s !== null)) {
      this.element.hidden = s === null;
      this.shown(s !== null);
    }
    if (!s) {
      this.pick = this.asked = this.mode = this.pointed = null;
      this.rest.stop();
      this.rested = false;
      this.lines.show([]);
      return;
    }
    if (s.mode !== this.mode) {
      // The button that was pointed at is gone, and says no goodbye.
      this.mode = s.mode;
      this.pointed = null;
      this.lines.show([]);
    }
    const of = this.pickOf(s);
    const r = this.read(of, s);
    setText(this.count, T.picked(s.pickedCount, s.mode));
    for (const mode of ['points', 'edges', 'faces'] as const) this.of[mode].hidden = mode !== s.mode;
    for (const [a, holds] of Object.entries(HOLDS) as [keyof typeof HOLDS, (r: api.BodyReading) => boolean][]) light(this.acts.get(a)!, r !== null && holds(r));
    if (s.mode === 'edges') this.showLines(s, of, r);
    if (s.mode === 'faces') {
      const now = r?.shape === 'oneWay' ? wayNow(pickedAreas(s)) : null;
      for (const [way, b] of this.halves) light(b, way === now);
      this.acts.get('body.turnDiagonal')!.hidden = !r?.turns;
      this.roundRow.hidden = !(this.rounding || (r?.shape === 'smooth' && this.ctx.view.edit.body.subject));
    }
    this.plain.show(r?.plainLines ?? false);
    this.costs.hidden = r === null;
    if (r) setText(this.costs, T.triangles(r.triangles.toLocaleString('en-US')));
    // The pick is another one under the pointer, or its points moved.
    if (this.pointed) this.lines.show(this.pointed());
  }

  private showLines(s: EditSelection, of: Of, r: api.BodyReading | null): void {
    const counts = new Set(s.picked.map((e) => (s.topology.curves?.[e]?.length ?? 2) - 1));
    const [count] = counts;
    this.steps.input.placeholder = counts.size === 1 ? T.stepsAuto(count!) : T.stepsDiffer;
    this.steps.show(r?.steps === undefined ? '' : String(r.steps), of);
    const handles = r?.straight === false ? (r.handles ?? null) : null;
    of.handles = handles;
    this.bends.hidden = handles === null;
    if (!handles) return;
    const units = this.ctx.units();
    setText(this.bendsIn, T.handles(units));
    for (const [end, fields] of this.handles.entries()) for (const [axis, f] of fields.entries()) f.show(lengthText(handles[end]![axis]!, units), of);
  }

  /** The pick now, the same object as before while it is the same one. */
  private pickOf(s: EditSelection): Of {
    const cut = this.ctx.view.edit.body.subject?.cut ?? null;
    // Read again only when the pick or the shape is another object: all of its elements tell it, and there can be thousands.
    const was = this.pickRead;
    if (this.pick && was && was.picked === s.picked && was.t === s.topology && was.mode === s.mode && this.pick.part === s.part && this.pick.cut === cut) return this.pick;
    this.pickRead = { picked: s.picked, t: s.topology, mode: s.mode };
    const places = s.picked.map((i) => {
      const t = s.topology;
      const on = s.mode === 'points' ? [i] : s.mode === 'edges' ? t.edges[i]! : t.faces[i]!;
      return on.map((p) => t.points[p]!.map((v) => v.toFixed(4)).join());
    });
    const key = JSON.stringify([s.part, cut, s.mode, s.picked.length, places]);
    // Its elements by themselves may be named otherwise after a step: areas by their ids, once the part keeps some.
    if (this.pick?.key !== key) this.pick = { key, part: s.part, cut, elements: s.elements()!, handles: null };
    return this.pick;
  }

  /** What the core says of the pick; null while that waits for the pick to rest, or when it can't tell. */
  private read(of: Of, s: EditSelection): api.BodyReading | null {
    const { design: d, companion: c } = this.ctx.session.host;
    const was = this.asked;
    if (was && was.d === d && was.c === c && was.t === s.topology && was.of === of) return was.said;
    const { subject } = this.ctx.view.edit.body;
    if (!subject && !this.rested && (this.slow === of.part || s.topology.faces.length > MANY)) {
      this.rest.again();
      return null;
    }
    this.rested = false;
    const from = performance.now();
    let said: api.BodyReading | null = null;
    try {
      said = api.bodyReading(d, c, of.part, s.elements()!, of.cut);
    } catch (err) {
      console.warn('what the pick is could not be read', err);
    }
    this.slow = performance.now() - from > SLOW_MS && !subject ? of.part : null;
    this.asked = { d, c, t: s.topology, of, said };
    return said;
  }

  // ------------------------------------------------------------------ what is typed and ticked

  /** One step on the pick `of`, as long as it is still what is worked on. */
  private commit(label: string, of: Pick<Of, 'part' | 'cut'>, edit: () => api.Edit): void {
    const e = this.ctx.view.edit;
    const s = e.selection;
    if (!s || s.part !== of.part || (e.body.subject?.cut ?? null) !== of.cut) return;
    void e.stepWithPickBack(s, label, () => api.handEdits([edit()], hands(e)), [], this.ctx.status, told).then(() => this.later());
    e.userActed();
  }

  private enterSteps(text: string, of: Of): string | null {
    const typed = text.trim();
    const steps = typed === '' ? null : Number(typed);
    if (steps !== null && !(Number.isInteger(steps) && steps >= 1 && steps <= MOST_STEPS)) return T.stepsRange(MOST_STEPS);
    this.commit(T.steps, of, () => api.setLines(of.part, of.elements, { steps }));
    return null;
  }

  private enterHandle(text: string, of: Of, end: 0 | 1, axis: 0 | 1 | 2): string | null {
    const ft = parseLength(text, this.ctx.units());
    if (ft === null) return TEXT.units.notALength(text);
    if (!of.handles) return null;
    const next = of.handles.map((h, e) => (e === end ? h.map((v, a) => (a === axis ? ft : v)) : h)) as unknown as readonly [api.Vec3, api.Vec3];
    of.handles = next;
    if (this.pointed) this.lines.show(this.pointed());
    this.commit(T.bend, of, () => api.setLines(of.part, of.elements, { handles: next }));
    return null;
  }

  private showRound(percent: number): void {
    this.round.value = String(percent);
    setText(this.roundIs, `${percent}%`);
  }
  private roundEdits(of: Of): api.Edit[] {
    const round = Number(this.round.value) / 100;
    return round > 0 ? api.handEdits([api.setAreas(of.part, of.elements, { shape: 'smooth', round })], hands(this.ctx.view.edit)) : [];
  }
  private dragRound(): void {
    const of = (this.rounding ??= this.pick);
    if (!of) return;
    this.showRound(Number(this.round.value));
    this.ctx.view.edit.bodyDrag.to(() => this.roundEdits(of));
  }
  /** Let go: one step, and what was drawn stays until it has landed. */
  private setRound(): void {
    const of = this.rounding;
    const { edit } = this.ctx.view;
    const s = edit.selection;
    const edits = of ? this.roundEdits(of) : [];
    if (!of || !s || !edits.length) return this.dropRound();
    this.rounding = null;
    edit.bodyDrag.end(true);
    void edit.stepWithPickBack(s, T.round, () => edits, movesOf(edit, () => edits), this.ctx.status, told).then(() => this.dropRound());
    edit.userActed();
  }
  private dropRound(): void {
    // One that was begun since is another drag.
    if (this.gone) return;
    this.rounding = null;
    this.ctx.view.edit.bodyDrag.end();
    this.showRound(0);
    this.later();
  }

  private setPlain(on: boolean): void {
    const of = this.pick;
    if (of) this.commit(T.plainLines, of, () => api.setBody(of.part, { plainLines: on }));
  }

  dispose(): void {
    if (this.rounding) this.dropRound();
    this.gone = true;
    this.rest.stop();
    this.offPick();
    this.offHost();
    for (const off of this.offs.splice(0)) off();
    this.lines.dispose();
    this.element.remove();
  }
}

// SPDX-License-Identifier: MIT
// Gear › Make Landing Gear's and Gear › Edit Motion's panel in the tool slot. Making: it first asks which pose each
// picked part was modeled in and says what changes for the ship, then Make Gear is one undo step through api.makeGear,
// and every change after it makes that step again with the whole of what the panel holds (the Add panel's adjust-last
// run, as the door panel does). Editing: no step until a value changes; the first is one step through
// api.setGearMotion, later ones amend it. Under the timeline: the picked piece's moves, the whole gear's settings, what
// is tied to one pose, and the checks' lines. The panel's other buttons (take out, a step, mirror, ties, covers) are
// each a step of their own, after which the panel opens again on the gear as it then is.
//
// Prior art: Blender's Adjust Last Operation panel and its timeline; flight simulator gear set up as covers, then legs,
// then covers on one timeline; Onshape's mates, picked on the shape and given limits.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { Units } from '../../shared/ipc';
import { budgetOf } from '../status-budget';
import { parseLength } from '../units';
import { commitEditsOrReport, reportRefusal, type WorkspaceContext } from '../workspaces';
import { thumbOf, type DoorPreview } from '../view/door-preview';
import type { GearTaken } from '../view/gear-view';
import { rowLabel } from '../view/picking';
import { partRows, rowOf } from '../view/part-rows';
import { AddRun, type RunHost } from './add-panel';
import { panelLength } from './add-shapes';
import { GearTimeline, STEPS, type CellOf, type LanePiece, opensBefore } from './gear-timeline';

// ------------------------------------------------------------------ what the view does for the panel

/**
 * What the view draws and takes for the panel (view/gear-marks.ts, view/gear-drag.ts). Pieces are named by their keys.
 * Without it the panel works by its fields alone.
 */
export interface GearView {
  /**
   * Gear `id` is in the panel with piece `piece` picked, or none. Called again whenever either, or the gear, changes.
   * `taken` takes back what the user does on the ship: a piece clicked, a move's arc or arrow dragged.
   */
  show(id: number, piece: number | null, taken: GearTaken): void;
  clear(): void;
  /** The pieces where `spec` would have them at time `at` (api.gearPose), with no meshes made; a null `spec` puts them back. */
  pose(at: number, spec: api.GearSpec | null): void;
  /** The user picks on the ship where a hinge of piece `piece` turns: the line, or null when stopped. The answer stops it. */
  pickHinge(piece: number, done: (hinge: api.GearHinge | null) => void): () => void;
}

// ------------------------------------------------------------------ the values of the run

/** A piece as the panel holds it, named as api.GearPieceSpec names it: the picked part's id while making, else its key. */
export type PieceValue = {
  readonly piece: number;
  readonly name: string | null;
  readonly on: number | null;
  readonly modeled: 'landed' | 'flying';
  readonly moves: readonly api.GearMove[];
  readonly staysOpen: boolean;
};

export type GearValues = {
  /** Making: the parts, a piece each. Editing: nothing. */
  readonly ids: readonly number[];
  readonly pieces: readonly PieceValue[];
  readonly between: readonly number[];
};

export const ALL_STEPS: readonly number[] = Object.freeze([1, 2, 3, 4, 5, 6, 7, 8, 9]);

const blank = (piece: number): PieceValue => ({ piece, name: null, on: null, modeled: 'landed', moves: [], staysOpen: false });

/** A make's values as core would have them with nothing said. */
export const madeDefaults = (ids: readonly number[]): GearValues => ({ ids, pieces: ids.map(blank), between: ALL_STEPS });

/** An edit's values: the gear's record. */
export function recordValues(folding: api.Folding): GearValues {
  return {
    ids: [],
    pieces: folding.pieces.map((p) => ({
      piece: p.key,
      name: p.name ?? null,
      on: p.on ?? null,
      modeled: p.modeled ?? 'landed',
      moves: p.moves,
      staysOpen: p.moves.some((m) => m.opens !== undefined),
    })),
    between: folding.between,
  };
}

const same = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b);

/** What the edit is told: only what differs from `start`, so that core keeps the rest as it is. */
export function specOf(v: GearValues, start: GearValues): api.GearSpec {
  const pieces = v.pieces.flatMap((p): api.GearPieceSpec[] => {
    const was = start.pieces.find((q) => q.piece === p.piece) ?? blank(p.piece);
    const changed = (['name', 'on', 'modeled', 'moves', 'staysOpen'] as const).filter((k) => !same(p[k], was[k]));
    return changed.length ? [{ piece: p.piece, ...Object.fromEntries(changed.map((k) => [k, p[k]])) }] : [];
  });
  return { ...(pieces.length ? { pieces } : {}), ...(same(v.between, start.between) ? {} : { between: v.between }) };
}

/** Times a new there-and-back cover has, and those the moves that took the whole time get beside it. */
const COVER_GO: readonly [number, number] = [0, 0.3];
const COVER_BACK: readonly [number, number] = [0.7, 1];
const BESIDE_COVER: readonly [number, number] = [0.3, 0.7];
const WHOLE: readonly [number, number] = [0, 1];

/**
 * Move `index` of piece `piece` made a there-and-back one: it goes out in the first third and comes back in the last,
 * and every other move that took the whole time runs between. `made` says whether any was moved so.
 */
export function thereAndBack(pieces: readonly PieceValue[], piece: number, index: number): { pieces: PieceValue[]; made: boolean } {
  let made = false;
  const next = pieces.map((p) => ({
    ...p,
    moves: p.moves.map((m, i): api.GearMove => {
      if (p.piece === piece && i === index) return { ...m, go: COVER_GO, back: COVER_BACK };
      if (m.back !== undefined || m.opens !== undefined || !same(m.go, WHOLE)) return m;
      made = true;
      return { ...m, go: BESIDE_COVER };
    }),
  }));
  return { pieces: next, made };
}

/** `move` with no way back: a move whose times are still the cover's own takes the whole time again. */
export function onlyThere(move: api.GearMove): api.GearMove {
  const { back, ...rest } = move;
  return same(rest.go, COVER_GO) && same(back, COVER_BACK) ? { ...rest, go: WHOLE } : rest;
}

/** A piece as the timeline shows it. */
export const lanePiece = (p: PieceValue, index: number): LanePiece => ({ piece: p.piece, name: p.name ?? TEXT.gear.pieceDefault(index + 1), on: p.on, moves: p.moves });

/** Whether `of` rides on `piece`, directly or through others: it can't become what `piece` rides on. */
export function ridesOn(pieces: readonly PieceValue[], of: number, piece: number): boolean {
  let at: number | null = of;
  for (let n = 0; at !== null && n <= pieces.length; n++) {
    if (at === piece) return true;
    at = pieces.find((p) => p.piece === at)?.on ?? null;
  }
  return false;
}

/** A size in bytes as the panel says it. */
export const megabytes = (bytes: number): string => `${(bytes / 1024 ** 2).toFixed(1)} MB`;

// ------------------------------------------------------------------ the DOM

/** What the panel is opened for: parts to make gear of (with what core says of them), or a gear to edit. */
export type GearTarget =
  | { readonly kind: 'make'; readonly ids: readonly number[]; readonly defaults: api.GearDefaults }
  | { readonly kind: 'edit'; readonly id: number };

export interface GearPanelHost {
  readonly ctx: Pick<WorkspaceContext, 'session' | 'selection' | 'units' | 'status' | 'view'>;
  /** The page's state preview: the timeline's playhead and Play are its. */
  readonly preview: DoorPreview | null;
  readonly view: GearView | null;
  /** Closes the panel. */
  close(): void;
  /** Opens the panel again on gear `id`, after a step of one of its buttons. */
  reopen(id: number): void;
}

/** The part types a game part can be tied to one state of. */
const TIED_TYPES: ReadonlySet<number> = new Set([api.PART_TYPES.RoomVoid, api.PART_TYPES.HullVoid, api.PART_TYPES.EnvironmentVoid, api.PART_TYPES.PathWalk, api.PART_TYPES.PathLadder, api.PART_TYPES.Barrier]);

export function el<K extends keyof HTMLElementTagNameMap>(tag: K, className = '', text?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (className) e.className = className;
  if (text !== undefined) e.textContent = text;
  return e;
}

/** A button that never takes the focus, so the keys stay with the view. */
export function button(word: string, tip: string, click: () => void, className = ''): HTMLButtonElement {
  const b = el('button', className, word);
  b.type = 'button';
  b.title = tip;
  b.addEventListener('mousedown', (e) => e.preventDefault());
  b.addEventListener('click', click);
  return b;
}

export const line = (text: string, kind: 'note' | 'problem' = 'note', role = ''): HTMLParagraphElement => {
  const p = el('p', `msg ${kind}`, text);
  if (role) p.dataset.role = role;
  return p;
};

/** A row: its name on the left, its control on the right. */
export function row(label: string, tip: string, ...controls: HTMLElement[]): HTMLElement {
  const box = el('div', 'prop');
  const name = el('label', 'name', label);
  name.title = tip;
  const wrap = controls.length === 1 ? controls[0]! : el('div', 'gear-pair');
  if (controls.length > 1) wrap.append(...controls);
  box.append(name, wrap);
  return box;
}

export function select(path: string, value: string, options: readonly (readonly [string, string])[], change: (v: string) => void): HTMLSelectElement {
  const s = el('select');
  s.dataset.path = path;
  for (const [v, word] of options) s.append(new Option(word, v));
  s.value = value;
  s.addEventListener('change', () => change(s.value));
  return s;
}

export function segments(value: string, options: readonly (readonly [string, string])[], change: (v: string) => void): HTMLElement {
  const seg = el('div', 'seg');
  for (const [v, word] of options) {
    const b = button(word, '', () => v !== value && change(v), v === value ? 'on' : '');
    b.setAttribute('aria-pressed', String(v === value));
    seg.append(b);
  }
  return seg;
}

export class GearPanel {
  readonly element: HTMLElement;
  private readonly title = el('div', 'tool-title');
  private readonly top = el('div', 'gear-section');
  private readonly transport = el('div', 'gear-transport');
  private readonly timeline: GearTimeline;
  private readonly stepTools = el('div', 'gear-section');
  private readonly pieceBox = el('div', 'gear-section');
  private readonly gearBox = el('div', 'gear-section');
  private readonly addBox = el('div', 'gear-section');
  private readonly tiesBox = el('div', 'gear-section');
  private readonly lines = el('div', 'gear-section');
  private readonly timelineBox = el('div', 'gear-section');
  /** The gear, once there is one. */
  private gear: number | null = null;
  private run: AddRun<GearValues> | null = null;
  /** Before the gear is made: what will be made of the picked parts. */
  private draft: GearValues;
  private readonly start: GearValues;
  /** The picked piece, as the values name it. */
  private picked: number | null;
  /** The playhead's step. */
  private at = 0;
  private notes: readonly string[] = [];
  private madeRoom = false;
  /** A step of one of the panel's own buttons is out: it closes the run, not the panel. */
  private stepping = false;
  private stopPick: (() => void) | null = null;
  private bad: { path: string; text: string } | null = null;
  private readonly offs: (() => void)[] = [];
  private gone = false;

  constructor(private readonly h: GearPanelHost, private readonly target: GearTarget) {
    this.element = el('div', 'gear-panel');
    this.element.id = 'tool-panel';
    this.element.dataset.panel = 'gear';
    this.timeline = new GearTimeline({
      scrub: (state) => this.scrub(state),
      pick: (piece) => this.pick(piece),
      dragging: (piece, index, move) => this.dragged(piece, index, move),
      drop: (piece, index, move) => this.setMove(piece, index, move),
    });
    this.timelineBox.append(el('h3', '', TEXT.gear.timeline), this.transport, this.timeline.element, line(TEXT.gear.timelineLine));
    this.element.append(this.title, this.top, this.timelineBox, this.stepTools, this.pieceBox, this.gearBox, this.addBox, this.tiesBox, this.lines);

    const { ctx } = h;
    if (target.kind === 'make') {
      this.start = madeDefaults(target.ids);
      const names = (id: number): string | null => {
        const p = rowOf(ctx.session.host.design, id);
        return p ? rowLabel(p, ctx.session.host.companion) : null;
      };
      this.draft = { ...this.start, pieces: this.start.pieces.map((p) => ({ ...p, name: names(p.piece) })) };
    } else {
      this.gear = target.id;
      const info = api.gearInfo(ctx.session.host.design, ctx.session.host.companion, target.id);
      this.start = recordValues(info.folding);
      this.draft = this.start;
      if (!this.out()) this.begin(true);
    }
    this.picked = this.draft.pieces[0]?.piece ?? null;

    const host = ctx.session.host;
    this.offs.push(
      host.onChecks(() => this.drawLines()),
      ctx.selection.onChange(() => {
        this.drawAdd();
        this.drawTies();
      }),
      ctx.view.onUnits(() => this.render()),
      ctx.view.steps.onCaughtUp(() => this.replay()),
    );
    if (h.preview) this.offs.push(h.preview.onState(() => this.followPreview()));
    this.render();
  }

  dispose(): void {
    if (this.gone) return;
    this.gone = true;
    for (const off of this.offs) off();
    this.stopPick?.();
    this.h.view?.clear();
    this.run?.close();
    this.element.remove();
  }

  // -------------------------------------------------------------- the run

  private get values(): GearValues {
    return this.run?.values ?? this.draft;
  }

  private get made(): boolean {
    return this.gear !== null;
  }

  private out(): boolean {
    const c = this.h.ctx.session.host.companion;
    return this.gear !== null && (c.folding?.[String(this.gear)]?.out?.length ?? 0) > 0;
  }

  /** The run of this panel: the make's, or (`lazy`) the edit's, which makes no step until a value changes. */
  private begin(lazy: boolean): AddRun<GearValues> {
    const host = this.h.ctx.session.host as unknown as RunHost;
    const make = this.target.kind === 'make';
    const run: AddRun<GearValues> = new AddRun<GearValues>(
      host,
      {
        label: () => (make ? TEXT.gear.makeStep : TEXT.gear.editStep),
        edits: (v) => api.handEdits([make ? api.makeGear(v.ids, specOf(v, this.start)) : api.setGearMotion(this.gear!, specOf(v, this.start))], host.companion),
        adjust: (_was, _key, value) => value as GearValues,
      },
      this.draft,
      {
        closed: () => {
          if (this.run === run && !this.stepping && !this.gone) this.h.close();
        },
        took: (change) => this.took(change),
      },
      { lazy },
    );
    this.run = run;
    if (lazy) void run.start();
    return run;
  }

  private async makeGear(): Promise<void> {
    const run = this.begin(false);
    try {
      if (!(await run.start())) return this.h.close();
    } catch (err) {
      this.run = null;
      reportRefusal(err, this.h.ctx.status);
      return;
    }
    this.render();
  }

  private took(change: api.ChangeEvent): void {
    if (change.kind === 'companion') return;
    this.notes = change.notes ?? [];
    if (this.gear === null) {
      const d = this.h.ctx.session.host.design;
      this.gear = [...(change.added ?? []), ...(change.changed ?? [])].find((id) => rowOf(d, id)?.type === api.PART_TYPES.LandingGear) ?? null;
      if (this.gear !== null) this.h.ctx.selection.set([this.gear]);
    }
    this.render();
    // Once the view and the preview have taken the step in, the playhead's step is drawn again.
    queueMicrotask(() => this.replay());
  }

  /** The values as changed: kept, and sent once the gear is made. */
  private change(next: GearValues): void {
    this.bad = null;
    if (this.run)
      void this.run.set('all', next).then(() => {
        // Refused: a bar let go isn't drawn where it was dragged to.
        if (this.run?.refusal && !this.gone) this.h.view?.pose(this.at / STEPS, null);
        this.render();
      });
    else this.draft = next;
    // Drawn once the focus has moved on, so that the next field keeps it.
    setTimeout(() => this.render(), 0);
  }

  private setPiece(piece: number, patch: Partial<PieceValue>): void {
    this.change({ ...this.values, pieces: this.values.pieces.map((p) => (p.piece === piece ? { ...p, ...patch } : p)) });
  }

  private setMoves(piece: number, fn: (moves: readonly api.GearMove[]) => readonly api.GearMove[]): void {
    const p = this.values.pieces.find((x) => x.piece === piece);
    if (p) this.setPiece(piece, { moves: fn(p.moves) });
  }

  private setMove(piece: number, index: number, move: api.GearMove): void {
    this.picked = piece;
    this.setMoves(piece, (moves) => moves.map((m, i) => (i === index ? opensBefore(move) : m)));
  }

  /** One step by one of the panel's buttons, then the panel again on the gear (`again`), or closed. */
  private async step(label: string, edits: () => readonly api.Edit[], again: boolean, after?: (added: readonly number[]) => void): Promise<void> {
    const host = this.h.ctx.session.host;
    const gear = this.gear;
    if (gear === null) return;
    this.stepping = true;
    const before = new Set(partRows(host.design).map((p) => p.id));
    const failed = await commitEditsOrReport(host, label, () => api.handEdits(edits(), host.companion), this.h.ctx.status);
    this.stepping = false;
    if (this.gone || this.h.ctx.session.host !== host) return;
    if (failed) {
      // A run that a step of another's closed meanwhile can't go on; a refused one changed nothing.
      if (this.run && !this.run.open) this.h.close();
      return;
    }
    after?.(partRows(host.design).map((p) => p.id).filter((id) => !before.has(id)));
    if (again) this.h.reopen(gear);
    else this.h.close();
  }

  // -------------------------------------------------------------- the keys of pieces

  /** What the view gives back, its pieces by key. A drag let go is one change, as a timeline bar's is. */
  private readonly taken: GearTaken = {
    pick: (key) => this.pick(this.pieceOf(key)),
    moved: (key, index, move) => this.setMove(this.pieceOf(key), index, move),
  };

  /** The piece the values name, from core's key for it (keyOf the other way). */
  private pieceOf(key: number): number {
    if (this.target.kind === 'edit') return key;
    const i = this.info()?.folding.pieces.findIndex((p) => p.key === key) ?? -1;
    return this.values.ids[i] ?? key;
  }

  /** The key core has for the piece the values name. */
  private keyOf(piece: number, info: api.GearInfo | null): number {
    if (this.target.kind === 'edit') return piece;
    const i = this.values.ids.indexOf(piece);
    return info?.folding.pieces[i]?.key ?? piece;
  }

  /**
   * What core last said of the gear, for the design and companion it was asked of: it makes every state to compare it, which on heavy gear
   * takes long, and a drag, the playhead and each redraw ask.
   */
  private known: { design: api.Design; companion: api.Companion; info?: api.GearInfo; problems?: ReturnType<typeof api.gearProblems> } | null = null;

  private knownNow(): NonNullable<GearPanel['known']> {
    const { design, companion } = this.h.ctx.session.host;
    if (this.known?.design !== design || this.known.companion !== companion) this.known = { design, companion };
    return this.known;
  }

  private info(): api.GearInfo | null {
    const known = this.knownNow();
    if (this.gear === null || rowOf(known.design, this.gear) === null) return null;
    try {
      return (known.info ??= api.gearInfo(known.design, known.companion, this.gear));
    } catch (err) {
      reportRefusal(err, this.h.ctx.status);
      return null;
    }
  }

  // -------------------------------------------------------------- the playhead

  private pick(piece: number): void {
    this.picked = piece;
    this.stopPick?.();
    this.stopPick = null;
    this.render();
  }

  /** Whether the preview shows this panel's gear, selecting the gear first when something else is shown. */
  private previewed(): boolean {
    const p = this.h.preview;
    if (!p || this.gear === null || this.out()) return false;
    if (p.id !== this.gear) this.h.ctx.selection.set([this.gear]);
    return p.id === this.gear;
  }

  private scrub(state: number): void {
    this.at = state;
    if (this.previewed()) this.replay();
    this.timeline.playhead(state);
    this.drawTransport();
    this.drawStepTools(this.info());
  }

  /** The view shows the playhead's step, or the stored step nearest it. */
  private replay(): void {
    const p = this.h.preview;
    if (this.gone || !p || p.id !== this.gear || this.gear === null || p.playing) return;
    const state = p.stops[thumbOf(p.stops, this.at, 'gear')];
    if (state !== undefined && (state !== p.state || p.frame === null)) p.setState(state);
  }

  private followPreview(): void {
    const p = this.h.preview!;
    if (p.id === this.gear && p.frame !== null) {
      this.at = p.frame;
      this.timeline.playhead(this.at);
    }
    this.drawTransport();
  }

  private play(): void {
    const p = this.h.preview;
    if (!p) return;
    if (p.playing) return p.stop();
    if (this.previewed()) p.play();
  }

  private dragged(piece: number, index: number, move: api.GearMove | null): void {
    const view = this.h.view;
    const p = this.values.pieces.find((x) => x.piece === piece);
    if (!view || !p || this.gear === null) return;
    const key = this.keyOf(piece, this.info());
    view.pose(this.at / STEPS, move === null ? null : { pieces: [{ piece: key, moves: p.moves.map((m, i) => (i === index ? move : m)) }] });
  }

  // -------------------------------------------------------------- drawing

  private render(): void {
    if (this.gone) return;
    // A field being typed in keeps its focus, text and caret through the redraw.
    const f = document.activeElement;
    const keep = f instanceof HTMLInputElement && this.element.contains(f) && f.type === 'text' ? { path: f.dataset.path, value: f.value, start: f.selectionStart, end: f.selectionEnd } : null;
    const G = TEXT.gear;
    const info = this.info();
    this.title.textContent = this.target.kind === 'make' ? G.makeTitle : G.editTitle;
    const asking = !this.made;
    for (const e of [this.timelineBox, this.stepTools, this.pieceBox, this.gearBox, this.addBox, this.tiesBox]) e.hidden = asking;
    if (asking) this.drawAsk();
    else {
      this.drawTop(info);
      this.drawTransport();
      this.drawTimeline(info);
      this.drawStepTools(info);
      this.drawPiece(info);
      this.drawGear(info);
      this.drawAdd();
      this.drawTies();
      const piece = this.picked === null ? null : this.keyOf(this.picked, info);
      if (this.gear !== null && !this.out()) this.h.view?.show(this.gear, piece, this.taken);
      else this.h.view?.clear();
    }
    this.drawLines();
    if (keep?.path !== undefined) {
      const again = this.element.querySelector<HTMLInputElement>(`input[data-path="${CSS.escape(keep.path)}"]`);
      if (again) {
        again.focus();
        again.value = keep.value;
        again.setSelectionRange(keep.start, keep.end);
      }
    }
  }

  /** Before the gear is made: the pose of each part, what changes, and Make Gear. */
  private drawAsk(): void {
    if (this.target.kind !== 'make') return;
    const G = TEXT.gear;
    const { defaults } = this.target;
    const { design, companion } = this.h.ctx.session.host;
    const names = (ids: readonly number[]): string =>
      ids.map((id) => (rowOf(design, id) ? rowLabel(rowOf(design, id)!, companion) : String(id))).join('; ');
    const out: HTMLElement[] = [el('h3', '', G.askTitle), line(G.askLine)];
    this.values.pieces.forEach((p, i) => {
      const lines = defaults.picks.find((x) => x.part === p.piece)?.lines.length ?? 0;
      const seg = segments(p.modeled, [['landed', G.landed], ['flying', G.flying]], (v) => this.setPiece(p.piece, { modeled: v as PieceValue['modeled'] }));
      out.push(row(p.name ?? G.pieceDefault(i + 1), G.modeledTip, seg));
      if (lines) out.push(line(G.withLines(lines)));
    });
    out.push(el('h3', '', G.changesTitle));
    const { volumeBefore: before, volumeAfter: after } = defaults;
    if (before !== null && after !== null && after < before) {
      const n = (v: number): string => Math.round(v).toLocaleString('en-US');
      out.push(line(G.volume(n(before), n(after), (((before - after) / before) * 100).toFixed(1)), 'note', 'volume'));
    }
    out.push(line(G.blocks));
    if (defaults.standing.length) out.push(line(G.standing(names(defaults.standing)), 'problem', 'standing'));
    if (defaults.unlinked.length) out.push(line(G.unlinked(names(defaults.unlinked))));
    out.push(line(G.atOnce));
    const [most, ...fewer] = defaults.sizes;
    if (most) {
      out.push(line(this.sizeLine(most.bytes)));
      if (fewer.length) out.push(line(`${G.steps}: ${[most, ...fewer].map((s) => G.stepsCount(s.between.length, megabytes(s.bytes))).join(', ')}`));
    }
    const go = button(G.makeButton, G.makeTip, () => void this.makeGear(), 'primary');
    go.dataset.gear = 'make';
    go.disabled = this.run !== null;
    out.push(go);
    this.top.replaceChildren(...out);
  }

  private sizeLine(bytes: number): string {
    const limit = budgetOf(this.h.ctx.session.host.checks)?.limit;
    return limit === undefined ? TEXT.gear.size(megabytes(bytes), '120 MB') : TEXT.gear.size(megabytes(bytes), megabytes(limit));
  }

  private drawTop(info: api.GearInfo | null): void {
    const G = TEXT.gear;
    const out: HTMLElement[] = [];
    if (this.run?.refusal) out.push(line(this.run.refusal.say(this.h.ctx.units()), 'problem', 'refusal'));
    if (this.out()) {
      const pieces = info?.folding.out?.some((o) => 'piece' in o);
      out.push(line(pieces ? G.outNotice : G.stepOutNotice, 'problem', 'out'));
      if (pieces) out.push(line(G.hingesStay));
      out.push(button(G.putBack, G.putBack, () => void this.step(G.putBackStep, () => [api.putBackGear(this.gear!)], true), 'primary'));
    } else if (info && !info.recorded) out.push(line(G.noRecord));
    if (this.madeRoom) out.push(line(G.madeRoom));
    this.top.replaceChildren(...out);
  }

  private drawTransport(): void {
    const G = TEXT.gear;
    const p = this.h.preview;
    const playing = !!p?.playing && p.id === this.gear;
    const b = button(playing ? G.stop : G.play_, playing ? G.stopTip : G.playTip, () => this.play());
    b.dataset.gear = 'play';
    b.disabled = !p || this.out();
    this.transport.replaceChildren(b, el('span', 'gear-showing', G.at(G.stateName(this.at))));
  }

  private drawTimeline(info: api.GearInfo | null): void {
    const u = this.h.ctx.units();
    const pieces = this.values.pieces;
    const cells = info
      ? Array.from({ length: STEPS + 1 }, (_, k): { of: CellOf; differs: boolean } => {
          const s = info.states.find((x) => x.state === k);
          return s ? { of: s.of, differs: s.differs } : { of: 'none', differs: false };
        })
      : null;
    const skipped = (info?.skipped ?? []).flatMap((s) => pieces.filter((p) => this.keyOf(p.piece, info) === s.piece).map((p) => ({ piece: p.piece, index: s.index })));
    this.timeline.render({ pieces: pieces.map(lanePiece), picked: this.picked, cells, skipped, length: (ft) => panelLength(ft, u), disabled: this.out() });
    this.timeline.playhead(this.at);
  }

  /** Under the timeline: whose the playhead's step is, and what can be done with it. */
  private drawStepTools(info: api.GearInfo | null): void {
    const G = TEXT.gear;
    const state = this.at;
    if (!info || this.out() || state === 0) return this.stepTools.replaceChildren();
    const s = info.states.find((x) => x.state === state);
    const name = G.stateName(state);
    const of: CellOf = s?.of ?? 'none';
    const text = s?.differs ? G.differs(name) : of === 'drydock' ? G.cellDrydock(name) : of === 'yours' ? G.cellYours(name) : of === 'empty' ? G.cellEmpty(name) : G.cellNotStored(name);
    const buttons = el('div', 'gear-buttons');
    if (of !== 'none') {
      buttons.append(
        button(G.takeOutStepButton, G.takeOutStepTip, () => void this.step(G.takeOutOneStep(state), () => [api.takeOutGear(this.gear!, { step: state })], false, (added) => this.takenOut(added, G.stepOutStatus))),
      );
      if (of !== 'drydock') buttons.append(button(G.madeButton, G.madeTip, () => void this.step(G.madeStep, () => [api.setGearStep(this.gear!, state, 'made')], true)));
      if (of !== 'empty') buttons.append(button(G.emptyButton, G.emptyTip, () => void this.step(G.emptyStep, () => [api.setGearStep(this.gear!, state, 'empty')], true)));
    }
    this.stepTools.replaceChildren(line(text, 'note', 'step'), buttons);
  }

  private takenOut(added: readonly number[], said: string): void {
    if (added.length) this.h.ctx.selection.set([...added]);
    this.h.ctx.status(said, 'note');
  }

  private drawPiece(info: api.GearInfo | null): void {
    const G = TEXT.gear;
    const pieces = this.values.pieces;
    const index = pieces.findIndex((p) => p.piece === this.picked);
    const p = pieces[index];
    if (!p) return this.pieceBox.replaceChildren();
    const nameOf = (x: PieceValue): string => lanePiece(x, pieces.indexOf(x)).name;
    const name = this.field('name', p.name ?? '', undefined, (t) => {
      this.setPiece(p.piece, { name: t.trim() === '' ? null : t.trim() });
      return null;
    });
    const others = pieces.filter((x) => x.piece !== p.piece && !ridesOn(pieces, x.piece, p.piece));
    const on = select('on', p.on === null ? '' : String(p.on), [['', G.ridesNothing], ...others.map((x) => [String(x.piece), nameOf(x)] as const)], (v) =>
      this.setPiece(p.piece, { on: v === '' ? null : Number(v) }),
    );
    const out: HTMLElement[] = [
      el('h3', '', G.piece(nameOf(p))),
      row(G.name, G.nameTip, name),
      row(G.ridesOn, G.ridesOnTip, on),
      row(G.modeled, G.modeledTip, segments(p.modeled, [['landed', G.landed], ['flying', G.flying]], (v) => this.setPiece(p.piece, { modeled: v as PieceValue['modeled'] }))),
    ];
    if (p.moves.length === 0) out.push(line(G.noMoves));
    p.moves.forEach((m, i) => out.push(this.moveBox(p, m, i)));
    const add = el('div', 'gear-buttons');
    const hinge = button(G.addHinge, G.addHingeTip, () => this.addMove(p, 'hinge', info));
    hinge.dataset.gear = 'add-hinge';
    add.append(hinge, button(G.addSlide, G.addSlideTip, () => this.addMove(p, 'slide', info)));
    out.push(add);
    if (p.moves.length === 0) out.push(...this.leaveOut(p, index));
    if (this.out()) for (const e of out) e.querySelectorAll<HTMLInputElement>('input, select, button').forEach((c) => (c.disabled = true));
    this.pieceBox.replaceChildren(...out);
  }

  /** Where a new hinge of `p` turns: core's own guess for the piece, else another hinge's line, else the ship's middle. */
  private hingeFor(p: PieceValue, info: api.GearInfo | null): api.GearHinge {
    const known =
      this.target.kind === 'make'
        ? this.target.defaults.picks.find((x) => x.part === p.piece)?.hinge
        : // gearInfo's hinge guesses, one a piece.
          info?.hinges[info.folding.pieces.findIndex((x) => x.key === p.piece)];
    if (known) return known;
    for (const m of [p, ...this.values.pieces].flatMap((x) => x.moves)) if (m.kind === 'hinge') return { at: m.at, axis: m.axis };
    return { at: [0, 0, 0], axis: [1, 0, 0] };
  }

  private addMove(p: PieceValue, kind: 'hinge' | 'slide', info: api.GearInfo | null): void {
    const move: api.GearMove = kind === 'hinge' ? { kind, ...this.hingeFor(p, info), angleDeg: 90, go: WHOLE } : { kind, by: [0, 0, 2], go: WHOLE };
    this.setMoves(p.piece, (moves) => [...moves, move]);
  }

  private moveBox(p: PieceValue, m: api.GearMove, i: number): HTMLElement {
    const G = TEXT.gear;
    const box = el('div', 'gear-move');
    box.dataset.move = String(i);
    const head = el('div', 'gear-move-head');
    const n = p.moves.slice(0, i + 1).filter((x) => x.kind === m.kind).length;
    head.append(el('strong', '', m.kind === 'hinge' ? G.hinge(n) : G.slide(n)), button(G.removeMove, G.removeMoveTip, () => this.setMoves(p.piece, (ms) => ms.filter((_, j) => j !== i))));
    box.append(head);
    const set = (next: api.GearMove): void => this.setMove(p.piece, i, next);
    const path = `m${i}`;
    if (m.kind === 'hinge') {
      const angle = this.field(`${path}.angle`, String(m.angleDeg), '°', (t) => {
        const v = Number(t);
        if (t.trim() === '' || !Number.isFinite(v)) return TEXT.toolPanel.notANumber(t);
        if (!(v > 0 && v <= 360)) return TEXT.door.angleRange;
        set({ ...m, angleDeg: v });
        return null;
      });
      box.append(row(G.angle, G.angleTip, angle));
    } else box.append(row(G.by, G.byTip, this.vector(`${path}.by`, m.by, true, (by) => set({ ...m, by }))));
    const times = (from: number, to: number, lo: number, hi: number, key: string, apply: (t: readonly [number, number]) => void): HTMLElement[] => {
      const a = Math.round(from * STEPS);
      const b = Math.round(to * STEPS);
      const list = (first: number, last: number): (readonly [string, string])[] => Array.from({ length: Math.max(0, last - first) + 1 }, (_, k) => [String(first + k), String(first + k)] as const);
      return [
        select(`${path}.${key}.from`, String(a), list(Math.min(lo, a), Math.max(b - 1, a)), (v) => apply([Number(v) / STEPS, to])),
        select(`${path}.${key}.to`, String(b), list(Math.min(a + 1, b), Math.max(hi, b)), (v) => apply([from, Number(v) / STEPS])),
      ];
    };
    const outEnd = m.back ? Math.round(m.back[0] * STEPS) : STEPS;
    // A cover that stays open shuts no earlier than a step in: it has opened by then.
    box.append(row(G.from, G.fromTip, ...times(m.go[0], m.go[1], m.opens === undefined ? 0 : 1, outEnd, 'go', (go) => set({ ...m, go }))));
    if (m.opens === undefined) {
      const tick = el('input');
      tick.type = 'checkbox';
      tick.checked = m.back !== undefined;
      tick.dataset.path = `${path}.back`;
      tick.addEventListener('change', () => {
        if (!tick.checked) return set(onlyThere(m));
        const next = thereAndBack(this.values.pieces, p.piece, i);
        this.madeRoom = next.made;
        this.change({ ...this.values, pieces: next.pieces });
      });
      box.append(row(G.thereAndBack, G.thereAndBackTip, tick));
      if (m.back) box.append(row(G.backFrom, G.fromTip, ...times(m.back[0], m.back[1], Math.round(m.go[1] * STEPS), STEPS, 'back', (back) => set({ ...m, back }))));
    }
    if (m.kind === 'hinge') {
      const buttons = el('div', 'gear-buttons');
      if (this.h.view) {
        buttons.append(
          button(G.pick, G.pickTip, () => {
            const view = this.h.view!;
            this.stopPick?.();
            this.h.ctx.status(G.pickHint, 'note');
            this.stopPick = view.pickHinge(this.keyOf(p.piece, this.info()), (hinge) => {
              this.stopPick = null;
              this.h.ctx.status('');
              if (hinge && !this.gone) set({ ...m, at: hinge.at, axis: hinge.axis });
            });
          }),
        );
      }
      buttons.append(button(G.reverse, G.reverseTip, () => set({ ...m, axis: [-m.axis[0] || 0, -m.axis[1] || 0, -m.axis[2] || 0] })));
      box.append(buttons);
      box.append(row(G.pointAt, G.pointAtTip, this.vector(`${path}.at`, m.at, true, (at) => set({ ...m, at }))));
      box.append(row(G.axis, G.axisTip, this.vector(`${path}.axis`, m.axis, false, (axis) => set({ ...m, axis }))));
    }
    return box;
  }

  /** A piece with no move may leave the gear: in a make it isn't picked any more, else core takes it out as a Mesh part. */
  private leaveOut(p: PieceValue, index: number): HTMLElement[] {
    const G = TEXT.gear;
    const pieces = this.values.pieces;
    const rider = pieces.find((x) => x.on === p.piece);
    const why = pieces.length === 1 ? G.lastPiece : rider ? G.cantLeave(lanePiece(rider, pieces.indexOf(rider)).name) : null;
    const b = button(G.leaveOut, why ?? G.leaveOutTip, () => {
      if (this.target.kind === 'make') {
        this.picked = pieces[index === 0 ? 1 : 0]!.piece;
        this.change({ ...this.values, ids: this.values.ids.filter((id) => id !== p.piece), pieces: pieces.filter((x) => x.piece !== p.piece) });
      } else void this.step(G.editStep, () => [api.setGearMotion(this.gear!, { leave: [p.piece] })], true);
    });
    b.disabled = why !== null;
    return why === null ? [b] : [b, line(why)];
  }

  private drawGear(info: api.GearInfo | null): void {
    const G = TEXT.gear;
    if (!info) return this.gearBox.replaceChildren();
    const out: HTMLElement[] = [el('h3', '', G.gearTitle)];
    const covers = this.values.pieces.filter((p) => p.moves.some((m) => m.back !== undefined || m.opens !== undefined));
    if (covers.length) {
      const tick = el('input');
      tick.type = 'checkbox';
      tick.checked = covers.every((p) => p.moves.some((m) => m.opens !== undefined));
      tick.dataset.gear = 'covers';
      tick.addEventListener('change', () => {
        const staysOpen = tick.checked;
        const pieces = covers.map((p) => ({ piece: this.keyOf(p.piece, info), staysOpen }));
        void this.step(G.editStep, () => [api.setGearMotion(this.gear!, { pieces })], true);
      });
      out.push(row(G.covers, G.coversTip, tick));
    }
    const sizes = info.sizes.map((s) => [s.between.join(','), G.stepsCount(s.between.length, megabytes(s.bytes))] as const);
    const now = this.values.between.join(',');
    if (!sizes.some(([v]) => v === now)) sizes.push([now, G.stepsCount(this.values.between.length, megabytes(info.bytes))]);
    out.push(row(G.steps, G.stepsTip, select('between', now, sizes, (v) => this.change({ ...this.values, between: v === '' ? [] : v.split(',').map(Number) }))));
    out.push(line(this.sizeLine(info.bytes), 'note', 'size'));
    if (info.folding.twin) out.push(line(G.twin));
    const buttons = el('div', 'gear-buttons');
    buttons.append(
      button(G.takeOut, TEXT.keymap['gear.takeOut'].what, () => void this.step(G.takeOutStep, () => [api.takeOutGear(this.gear!, 'pieces')], false, (added) => this.takenOut(added, G.outStatus))),
      button(G.mirror, TEXT.keymap['gear.mirror'].what, () => void this.step(G.mirrorStep, () => [api.mirrorGear(this.gear!)], true)),
    );
    out.push(buttons);
    if (this.out()) for (const e of out) e.querySelectorAll<HTMLInputElement>('input, select, button').forEach((c) => (c.disabled = true));
    this.gearBox.replaceChildren(...out);
  }

  /** Mesh and Hull parts selected while the panel is open can join the gear, each a new piece. */
  private drawAdd(): void {
    const G = TEXT.gear;
    const gear = this.gear;
    if (gear === null || this.gone) return;
    const { design, companion } = this.h.ctx.session.host;
    const outParts = new Set((companion.folding?.[String(gear)]?.out ?? []).map((o) => o.part));
    const add = this.h.ctx.selection.ids.filter((id) => {
      const type = rowOf(design, id)?.typeName;
      return !outParts.has(id) && (type === 'Mesh' || type === 'Hull');
    });
    if (add.length === 0) return this.addBox.replaceChildren(line(G.addHint));
    const b = button(G.addSelected(add.length), G.addPieces, () => void this.step(G.addPiecesStep, () => [api.putBackGear(gear, { add })], true));
    b.disabled = (companion.folding?.[String(gear)]?.out ?? []).some((o) => 'step' in o);
    this.addBox.replaceChildren(b);
  }

  /** What exists in one pose alone: the game's ties of voids, paths and barriers to a state of this gear. */
  private drawTies(): void {
    const G = TEXT.gear;
    const gear = this.gear;
    if (gear === null || this.gone) return;
    const { design, companion } = this.h.ctx.session.host;
    const tieable = partRows(design).filter((p) => TIED_TYPES.has(p.type));
    const tied = tieable.flatMap((p) => {
      const part = api.getPart(design, p.id);
      const s = part ? api.readSettings(part) : {};
      return Number(s.assoc_part ?? 0) === gear ? [{ p, state: Number(s.assoc_state ?? 0) }] : [];
    });
    const out: HTMLElement[] = [el('h3', '', G.tiesTitle), line(G.tiesLine)];
    for (const { p, state } of tied) {
      const name = rowLabel(p, companion);
      const text = state === 0 ? G.tiedLanded(name) : state === STEPS ? G.tiedFlying(name) : G.tiedState(name, G.stateName(state));
      const item = el('div', 'gear-tie');
      item.append(el('span', '', text), button(G.untie, G.untie, () => void this.step(G.untieStep, () => [api.setPartSettings(p.id, { assoc_part: 0, assoc_state: 0 })], true)));
      out.push(item);
    }
    const picked = tieable.filter((p) => this.h.ctx.selection.ids.includes(p.id));
    const buttons = el('div', 'gear-buttons');
    for (const [word, state] of [[G.tieLanded, 0], [G.tieFlying, STEPS]] as const) {
      const b = button(word, G.tieNeeds, () => void this.step(G.tieStep, () => picked.map((p) => api.setPartSettings(p.id, { assoc_part: gear, assoc_state: state })), true));
      b.disabled = picked.length === 0;
      buttons.append(b);
    }
    out.push(buttons);
    if (picked.length === 0) out.push(line(G.tieNeeds));
    this.tiesBox.replaceChildren(...out);
  }

  private drawLines(): void {
    const gear = this.gear;
    const host = this.h.ctx.session.host;
    const out: HTMLElement[] = this.notes.map((n) => line(n, 'note', 'note'));
    if (gear !== null) {
      const known = this.knownNow();
      const problems = [...(known.problems ??= api.gearProblems(known.design, known.companion)), ...(host.checks.result?.problems ?? []).filter((p) => p.id.includes('gear'))].filter((p) => p.parts.includes(gear));
      const titles = [...new Set(problems.map((p) => p.title))];
      out.push(...(titles.length ? titles.map((t) => line(t, 'problem', 'gear-problem')) : [line(TEXT.gear.noProblems, 'note', 'gear-problem')]));
    }
    this.lines.replaceChildren(...out);
  }

  // -------------------------------------------------------------- fields

  /** Three fields, x y z: lengths in the window's unit (`length`), else plain numbers. */
  private vector(path: string, v: api.Vec3, length: boolean, set: (v: api.Vec3) => void): HTMLElement {
    const u: Units = this.h.ctx.units();
    const wrap = el('div', 'vec');
    (['x', 'y', 'z'] as const).forEach((axis, i) => {
      const shown = length ? panelLength(v[i]!, u).replace(/\s*[a-z]+$/i, '') : String(Math.round(v[i]! * 1000) / 1000);
      const f = this.field(`${path}.${axis}`, shown, length ? u : '', (t) => {
        const read = length ? parseLength(t.trim(), u) : Number(t.trim());
        if (read === null || t.trim() === '' || !Number.isFinite(read)) return length ? TEXT.units.notALength(t) : TEXT.toolPanel.notANumber(t);
        const next: [number, number, number] = [v[0], v[1], v[2]];
        next[i] = read;
        set(next);
        return null;
      });
      const ax = el('span', `ax ax-${axis}`, TEXT.add.axes[axis]);
      f.prepend(ax);
      wrap.append(f);
    });
    return wrap;
  }

  /** A field: Enter or leaving it commits, Esc puts the shown value back. `commit` answers why the typed text can't be taken. */
  private field(path: string, shown: string, unit: string | undefined, commit: (typed: string) => string | null): HTMLElement {
    const wrap = el('label', 'num');
    const input = el('input');
    input.type = 'text';
    input.spellcheck = false;
    input.dataset.path = path;
    input.value = shown;
    if (this.bad?.path === path) {
      input.classList.add('bad');
      input.setAttribute('aria-invalid', 'true');
      wrap.title = this.bad.text;
    }
    let done = false;
    input.addEventListener('focus', () => (done = false));
    input.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        input.blur();
      } else if (e.key === 'Escape') {
        e.preventDefault();
        done = true;
        input.value = shown;
        input.blur();
      }
    });
    input.addEventListener('change', () => {
      if (done) return;
      done = true;
      const why = commit(input.value);
      if (why === null) return;
      this.bad = { path, text: why };
      this.h.ctx.status(why, 'problem');
      setTimeout(() => this.render(), 0);
    });
    wrap.append(input);
    if (unit) wrap.append(el('span', 'unit', unit));
    return wrap;
  }
}

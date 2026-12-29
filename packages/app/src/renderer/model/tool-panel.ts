// SPDX-License-Identifier: MIT
// A hull tool's options in the right panel's tool slot, drawn from the edit's schema (tool-form.ts) on the look brief's
// controls (§5.2-5.6): number fields with their units, checkboxes, segmented choices or a dropdown, vectors, picked rows,
// a chooser between forms, and the optional fields in a closed More options group. A picked row fills from the
// selection (pick-rows.ts), and with Pick in view on keeps following it; a plane row shows the view's plane gizmo,
// whose drags set it, and waits for a line drawn across the view (Slice opens waiting). Cut's cutter row is another
// part or a shape (a section, its frame placed with the gizmo, a depth); Cut's part and cutter rows, and Fillet's two
// parts, follow the selection while it is open (pick-rows.ts cutFromSelection, pairFromSelection). An axis row (deform's
// range, array's radial) holds its point too, set with the gizmo's axis form, whose marks set deform's from and to; an
// array's line step has the gizmo's arrow. Symmetrize's plane is drawn as live symmetry's is. Plates' row is a list of plates, one added where each
// click lands on the host. A tool's own use of the view (HullTool.pointer: loop cut's hover, click and wheel; the drag
// that sets push-pull's distance or inset's and bevel's width, or slides a loop) goes through a ToolView of this panel.
// Such a drag shows its number at the pointer, where it can be typed, and the part as it will be; let go, it is the step,
// and the panel stays open and changes that step until something else is done (tool-drag.ts). While the panel is open, and
// until such a step is made, the handles of Move, Rotate and Scale are off: the view has the tool's alone. A bridge end is set from the pick by its Set from pick button. Each committed field (Enter or leaving it) asks the document worker for a preview 150 ms
// after the last commit; the footer gives the triangles it leaves, or "Updating preview" while one is slow to come.
// Apply makes exactly the previewed edits one undo step; Cancel drops the preview. A refusal sits under the field it
// names, in core's words, with a button setting the value it names when it names one.
//
// Prior art: Blender's operator redo panel (one row per property, the description as its tooltip).
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import type { PreviewAnswer } from '../../shared/doc-protocol';
import { TEXT } from '../../shared/text';
import { icon } from '../icons';
import { budgetOf, grouped } from '../status-budget';
import { formatLength, fromDisplay, parseLength, placesIn, toDisplay } from '../units';
import { partsInWords } from '../view/part-names';
import type { Units } from '../../shared/ipc';
import { keptRoomOf } from './body/room-net';
import { rowLabel } from '../view/picking';
import { PLANE_WAYS, wayKept, wayOf, type PlaneWay } from '../view/plane-angles';
import { ARROW_LEN, planeDrawn, straightLine } from '../view/plane-gizmo';
import { bareMessage, commitEditsOrReport, type WorkspaceContext } from '../workspaces';
import { linesLost } from './body/body-parts';
import { worksOnNet } from './body/body-state';
import { axisDir, axisValue, CREASE_WEIGHT_KEY, defaultKeepCutter, frameOn, isPlane, notMirrored, planeOfFrame, plateAt, plateUnder, retakeStarts, sectionOf, stepDirection, shownRow, SIDE_KEY, sliceSide, type Frame, type HullTool, type Plane, type SectionKind, type ToolView, type ToolWant } from './hull-tools';
import { cutFromSelection, EditRows, fromSelection, keepsFollowing, pairFromSelection, pickMode, pickValue, rowValue, rowsFromPick, samePick, StepGate, togglePick, type CutFollow, type PairFollow, type PairKind, type PickFrom, type Picked as PickAnswer } from './pick-rows';
import { argsOf, formOf, niceFeet, pathKey, startValue, useEntries, type FormNode, type Path } from './tool-form';
import type { GizmoMode, Marks } from '../view/plane-gizmo';
import type { ActionId } from '../../shared/keys';
import { knifeHost, type KnifeHost } from './knife-tool';
import { asideOf, isPlaneField, planeNode, planeStraight, planeValue, planeWith, PLANE_FIELDS, SIDE_BUTTONS, SIDES, WAY_BUTTONS, wayLit } from './slice-rows';
import { pickMoves, ToolDrag, type PickCarry, type Rows } from './tool-drag';
import { ToolRun } from './tool-run';
import { isHullOrMeshLike, partCapabilities } from '../view/part-capabilities';
import { ownBox, partRows, rowOf, type PartRow } from '../view/part-rows';
import { gameKinds } from '../view/game-parts';

const AXES = ['x', 'y', 'z'] as const;

/** Gap between two bounding boxes in feet (0 when they overlap); Infinity when either is missing. */
function boxGap(a: { min: readonly number[]; max: readonly number[] } | null, b: { min: readonly number[]; max: readonly number[] } | null): number {
  if (!a || !b) return Infinity;
  let d2 = 0;
  for (let i = 0; i < 3; i++) {
    const g = Math.max(0, (a.min[i] ?? 0) - (b.max[i] ?? 0), (b.min[i] ?? 0) - (a.max[i] ?? 0));
    d2 += g * g;
  }
  return Math.sqrt(d2);
}

function boxVol(b: { min: readonly number[]; max: readonly number[] } | null): number {
  return b ? Math.max(0, (b.max[0] ?? 0) - (b.min[0] ?? 0)) * Math.max(0, (b.max[1] ?? 0) - (b.min[1] ?? 0)) * Math.max(0, (b.max[2] ?? 0) - (b.min[2] ?? 0)) : 0;
}

type PlaneValue = Plane;
type Picked = Extract<FormNode, { kind: 'picked' }>;
/** A length row of the panel's own (a section's sizes, a depth, a plate's lift): a number field in the panel's units. */
const length = (key: string, label: string, required = true, min?: number): Extract<FormNode, { kind: 'number' }> => ({
  kind: 'number', path: key.split('.'), label, tip: '', unit: 'length', integer: false, required, ...(min === undefined ? {} : { min }),
});
const isFrame = (v: unknown): v is Frame => typeof v === 'object' && v !== null && 'origin' in v && 'u' in v && 'v' in v;
const isVec3 = (v: unknown): v is api.Vec3 => Array.isArray(v) && v.length === 3 && v.every((x) => typeof x === 'number');
/** The point an axis row at `key` passes through: its `through` sibling ('range.axis' → 'range.through'). */
const throughOf = (key: string): string => key.replace(/axis$/, 'through');
/** The row a gizmo sets: its key, the plane or axis shown, its form, the marks on an axis, and how a drag sets the row. */
type GizmoRow = {
  key: string;
  plane: PlaneValue;
  mode: GizmoMode;
  marks?: Marks;
  size?: number;
  set(p: PlaneValue, marks?: Marks): void;
  /** The row's words for the plane a drag reached; null for a row with none, or one redrawn whole (`redraw`). */
  words(p: PlaneValue): string | null;
  /** The row's control is built again mid-drag (an axis row: its X, Y, Z, its point and its direction). */
  redraw?: true;
  /** The number fields a drag changes besides the row (deform's from and to, a step's x, y and z). */
  fields: readonly string[];
};

/** Whether `key` is `under` or inside it ('opts.levels' is inside 'opts'). */
const inside = (key: string, under: string): boolean => key === under || key.startsWith(`${under}.`);

/** A button that never takes the focus, so the keys stay with the view. */
function button(text: string, tip: string, data: Record<string, string>, click: () => void, iconName?: 'x'): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.title = tip;
  for (const [k, v] of Object.entries(data)) b.dataset[k] = v;
  if (iconName) b.append(icon(iconName));
  if (text) {
    const s = document.createElement('span');
    s.textContent = text;
    b.append(s);
  }
  b.addEventListener('mousedown', (e) => e.preventDefault());
  b.addEventListener('click', click);
  return b;
}

export class ToolPanel {
  readonly element: HTMLElement;
  private readonly nodes: FormNode[];
  /** The rows' values, by pathKey; a row with none is left to core's default. */
  private readonly values = new Map<string, unknown>();
  /** A picked row's value in words ("2 parts"), by pathKey. */
  private readonly words = new Map<string, string>();
  /** The form chosen in each chooser, by pathKey; the first when left out. */
  private readonly chosen = new Map<string, number>();
  /** The closed groups the user opened (or a refusal opened), by pathKey and label. */
  private readonly opened = new Set<string>();
  /** The picked row following the selection (Pick in view on), by pathKey; null for none. */
  private following: string | null = null;
  /**
   * Cut's part and cutter rows, or Fillet's two part rows, follow the selection together, from the panel's opening until
   * Pick in view takes one.
   */
  private bothFollow = false;
  /** The user chose the cutter's form, or set something in its shape: the selection no longer turns it. */
  private cutFormChosen = false;
  /** Whether the user picked Custom on Conform to surface's Projection direction presets. */
  private conformCustomDir = false;
  /** Why the selection couldn't fill a picked row, by pathKey, shown under it. */
  private readonly pickNotes = new Map<string, string>();
  /** The line step's last non-zero direction: the arrow's, while the step is zero. */
  private stepDir: api.Vec3 = [0, 1, 0];
  /** What the tool's own start gave each row, by pathKey: a row still holding it follows a changed part. */
  private readonly started = new Map<string, unknown>();
  /** The edit-mode pick listened to, and how to stop. */
  private editPick: { sel: unknown; off: () => void } | null = null;
  /** Whether edit mode was open at the last change: a row following its pick stops as it closes. */
  private editWasOpen: boolean;
  /** A typed value that isn't valid: the field, what is wrong, and the text as typed. */
  private bad: { key: string; text: string; typed: string } | null = null;
  /** The preview and Apply. */
  private readonly run: ToolRun;
  /** What a drag of the tool's handle makes, and the step the panel then changes. */
  private step: ToolDrag;
  /** The rows as they were when the drag that runs began; null while none does. */
  private before: Map<string, unknown> | null = null;
  /** Its step is on the way. */
  private sending = false;
  /** Enter ended it with the button still down: the pointer's moves until that is let go are nobody's. */
  private early = false;
  /** The number stands at the handle with nothing dragged; `before` is set once something is typed into it. */
  private resting = false;
  private readonly letGo = (): void => void (this.early = false);
  /** The arrow in the view opened the panel with the drag that runs: called off, it closes again. */
  private byArrow = false;
  /** The way Slice's plane stands, which its angles count from. */
  private way: PlaneWay | null = null;
  /** Each number field's commit of its typed text, for Apply: true when it had text to commit. */
  private readonly commits = new WeakMap<HTMLInputElement, () => boolean>();
  private disposed = false;
  /** The plane row waits for a line drawn across the view (Slice opens waiting; Draw a line waits again). */
  private lineWait = false;
  /** The plate a click in the view picked (its row highlighted); null for none. */
  private currentPlate: number | null = null;
  /** Apply made the step: its words stay in the status bar as the panel closes. */
  private applied = false;
  /** Apply was asked of lines still being drawn and refused: now the refusal is shown. */
  private asked = false;
  /** What the tool itself does with the view's pointer (HullTool.pointer); null for none. */
  private readonly want: ToolWant | null;
  /** The knife's side of the view, once it asked for it. */
  private knife: KnifeHost | null = null;
  private readonly offs: (() => void)[] = [];
  /** The rows filled from edit mode's pick, carried through steps on the design (pick-rows.ts EditRows). */
  private readonly editRows = new EditRows();
  /** The steps the panel takes in: not while Apply commits, and one that came then after a refusal (pick-rows.ts). */
  private readonly gate: StepGate;
  /** The parts the tool edits, as of before the step being taken in: one gone closes the panel. */
  private targetsSeen: number[] = [];

  constructor(private readonly ctx: WorkspaceContext, private readonly tool: HullTool, private readonly done: () => void) {
    // One set of handles at a time, from here on the tool's.
    ctx.view.setHandlesOff('tool', true);
    this.element = document.createElement('div');
    this.element.id = 'tool-panel';
    this.element.dataset.tool = tool.op;
    this.nodes = formOf(tool.op, ctx.view.edit.selection?.mode === 'edges' ? 'edges' : 'faces');
    this.editWasOpen = ctx.view.edit.selection !== null;
    this.gate = new StepGate(ctx.session.host.design);
    this.run = new ToolRun({
      edits: () => {
        // A tool that says itself what it waits for keeps its own words (tool.edits or idle).
        const why = this.tool.idle?.(this.values) ?? this.unset();
        if (why !== null) throw new Error(why);
        return this.ctx.view.edit.body.commits(this.editsOf(this.values));
      },
      preview: (edits) => this.ctx.session.host.preview(edits),
      blocked: () => this.bad !== null,
      shown: () => {
        const a = this.run.answer;
        // A body that the tool works on is drawn with its curves, by the page itself.
        const body = this.onNet();
        if (!body) this.showShape(a?.ok ? a : null);
        else if (a?.ok) body.drag.to(() => this.editsOf(this.values));
        else body.drag.end();
      },
      answered: () => {
        // A refusal's field is shown, its groups opened.
        const at = this.refusalKey();
        if (at !== null) for (const g of this.groupsAround(at) ?? []) this.opened.add(g);
        this.render();
      },
      footer: () => this.renderFoot(),
    });
    this.step = this.newStep();
    // The first row of each kind the selection can fill starts from it; a plane row through the parts' middle; the
    // other required rows from their schema (startValue).
    for (const n of rowsFromPick(this.pickedRows())) this.fill(n, false);
    // Cut's rows follow the selection: a cutter it can't give (one part selected) starts as a shape on the part's top.
    if (this.cutRows()) {
      this.bothFollow = true;
      this.followCut('both', false);
    }
    // Fillet's or Conform's two parts: the active one and the other selected one.
    if (this.pairRows()) {
      this.bothFollow = true;
      this.followPair('both', false);
    }
    if (this.tool.op === 'conformToSurface') {
      this.autoConformTarget();
      if (this.ctx.view.edit.on) {
        this.bothFollow = false;
        this.following = 'opts.faces';
      }
    }
    this.start(this.nodes);
    this.handled();
    // The groups the tool shows from the start (loop cut's count).
    for (const k of tool.opened ?? []) for (const g of this.groupsAround(k) ?? []) this.opened.add(g);
    this.want = tool.pointer?.(this.toolView()) ?? null;
    // What the tool waits for in the view: a line for a plane row, clicks for plates; what to do, in the status bar.
    this.lineWait = this.pickedRows().some((r) => r.pick === 'plane');
    this.arm();
    // The tool's own keys, and its own steps before the design's for Ctrl+Z.
    for (const [id, run] of Object.entries(this.want?.keys ?? {}) as [ActionId, () => void][]) this.offs.push(ctx.actions.register(id, { run }));
    this.offs.push(ctx.actions.register('tool.apply', { takes: () => !this.step.made && this.run.canApply, run: () => void this.apply() }));
    const undo = this.want?.undo;
    if (undo) this.offs.push(ctx.actions.register('edit.undo', { takes: () => undo.takes(), run: () => undo.run() }));
    if (tool.hint) ctx.status(tool.hint);
    this.offs.push(ctx.view.onUnits(() => this.render()));
    // While a row follows the selection, each change of it fills the row again.
    this.offs.push(ctx.selection.onChange(() => this.selectionChanged()));
    this.offs.push(ctx.view.edit.onChange(() => this.selectionChanged()));
    this.hearPick();
    this.offs.push(() => this.editPick?.off());
    // Claude's change, or an undo, changes what the options would make: the rows naming faces are carried (or the
    // panel closes), and the preview is asked for again.
    this.offs.push(ctx.session.host.onChange(() => this.stepped()));
    // The view dropped the preview it showed.
    this.offs.push(ctx.view.steps.onCaughtUp(() => {
      if (!this.settled) this.schedule();
    }));
    // The footer's change is from the status bar's figure, which comes with each check.
    this.offs.push(ctx.session.host.onChecks(() => this.renderFoot()));
    this.render();
    // Under the arrow's drag the part shows what that has reached, and nothing before.
    if (!this.byArrow) this.schedule();
  }

  // ---------------------------------------------------------------- the handle in the view, and the step its drag makes

  /** The drag, for the rows as they are and the step after it. */
  private newStep(): ToolDrag {
    const { ctx, tool } = this;
    const edit = ctx.view.edit;
    return new ToolDrag({
      host: () => ctx.session.host,
      label: () => edit.body.step(tool.name),
      edits: (rows) => this.editsOf(rows),
      body: () => this.onNet(),
      show: (a) => this.showShape(a),
      pick: () => this.carried(),
      took: (change) => {
        const warned = (change.warnings ?? []).map((w) => w.short).join(', ');
        const told = this.tool.told?.(change.notes ?? [], ctx.units());
        if (warned) ctx.status([told, warned].filter(Boolean).join(' '), 'warning', (change.notes ?? []).join('; '));
        else if (told) ctx.status(told, 'note');
      },
      closed: () => {
        if (!this.disposed) this.done();
      },
    });
  }

  /** The pick as it is now, for going along with the tool's step; null outside edit mode. On a body it goes by the ids of its areas, with no word from here. */
  private carried(): PickCarry | null {
    const { edit } = this.ctx.view;
    const s = edit.selection;
    if (!s) return null;
    const [t, picked] = [s.topology, [...s.picked]];
    return { selection: s, moves: edit.moves, to: (rows) => (t.areas || s.mode !== 'faces' ? [] : pickMoves(this.tool.op, t, picked, rows)) };
  }

  /**
   * The tool's handle takes the place of Move's in the view, and stands at the pick, which its row follows from the start: a click on another face moves both. Opened by a
   * drag on the arrow, the distance begins at 0, where the faces are.
   */
  private handled(): void {
    const h = this.tool.handle;
    if (!h) return;
    const row = this.pickedRows().find((r) => pickMode(r.pick) !== null);
    this.following = row && this.ctx.view.edit.on ? pathKey(row.path) : null;
    this.byArrow = this.ctx.view.pull.pulling;
    if (this.byArrow) this.values.set(h.key, 0);
    this.ctx.view.pull.use({ kind: h.kind, value: () => (typeof this.values.get(h.key) === 'number' ? (this.values.get(h.key) as number) : 0), rest: (px) => this.rest(h.key, px) });
  }

  /** The step is made: the view's own handles are back, and the panel changes the step until something else is done. */
  private stepMade(): void {
    const { view } = this.ctx;
    this.byArrow = false;
    this.following = null;
    // One that Enter ended may have begun anew under the button that is still down.
    this.want?.drag?.end(false);
    view.toolPointer.wait(null);
    view.pull.use(null);
    view.setHandlesOff('tool', false);
  }

  /** The tool once more, on the pick as it is now: its key was pressed, or the arrow dragged, after a drag made its step. */
  private anew(): void {
    this.step.close();
    this.step = this.newStep();
    this.bad = null;
    for (const m of [this.values, this.words, this.pickNotes, this.started]) m.clear();
    this.ctx.view.setHandlesOff('tool', true);
    for (const n of rowsFromPick(this.pickedRows())) this.fill(n, false);
    this.start(this.nodes);
    this.handled();
    this.arm();
    if (this.tool.hint) this.ctx.status(this.tool.hint);
  }

  /** The net that the tool works on, with how a drag of it is drawn; null for a part without one, and for a tool that doesn't work on nets. */
  private onNet(): { state: WorkspaceContext['view']['edit']['body']; drag: WorkspaceContext['view']['edit']['bodyDrag'] } | null {
    const { edit } = this.ctx.view;
    return edit.on && edit.bodyDrag.on && worksOnNet(this.tool.op) ? { state: edit.body, drag: edit.bodyDrag } : null;
  }

  /** The edits that `rows` make on the open part, wrapped as hand edits are. */
  private editsOf(rows: Rows): api.Edit[] {
    return this.tool.edits(argsOf(this.tool.op, this.sent(rows)), this.ctx);
  }

  /** Whether a drag runs, its step is on the way, or it is made: the rows aren't the pick's to fill then, nor a step's to carry. */
  private get settled(): boolean {
    return this.before !== null || this.sending || this.step.made;
  }

  /** Draws the worker's answer `a` in place of the part; null: the part as it is. */
  private showShape(a: Extract<PreviewAnswer, { ok: true }> | null): void {
    this.ctx.view.toolPreview.show(a, a ? (this.tool.shade?.(this.values) ?? null) : null);
    this.sayExtent();
    this.ctx.view.viewport.invalidate();
  }

  /** `v` of number row `n` as it stands at the pointer: as the field shows it, with its unit. */
  private numberText(n: Extract<FormNode, { kind: 'number' }>, v: number): string {
    const words = this.shown(n, v);
    return n.unit === 'length' ? `${words} ${this.ctx.units()}` : n.unit === 'angle' ? `${words}°` : words;
  }

  /** Row `key` as a drag or the number at the handle has it: in its field, and on the part. */
  private reach(key: string, n: Extract<FormNode, { kind: 'number' }>, v: number): void {
    this.values.set(key, v);
    const input = this.element.querySelector<HTMLInputElement>(`input[data-path="${CSS.escape(key)}"]`);
    if (input) input.value = this.shown(n, v);
    // A distance of nothing changes nothing, and the core would refuse it.
    this.step.to(v === 0 ? null : new Map(this.values));
    this.ctx.view.viewport.invalidate();
  }

  /**
   * The number of row `key` at the handle, whose tip is drawn at `px`, while nothing is dragged: typed there, the part shows it, and Enter makes the step as letting a drag
   * go does. Esc takes back what was typed. Null: no handle shows, so there is none.
   */
  private rest(key: string, px: readonly [number, number] | null): void {
    if (this.disposed || this.early || this.sending || this.step.made || (this.before && !this.resting)) return;
    const { number } = this.ctx.view.pull;
    const n = this.nodeAt(key);
    const v = this.values.get(key);
    if (px === null || n?.kind !== 'number' || typeof v !== 'number' || (this.tool.idle?.(this.values) ?? this.unset()) !== null) {
      if (!this.resting) return;
      this.untype();
      this.resting = false;
      return number.hide();
    }
    this.resting = true;
    number.typed((typed) => {
      if (typed === null) return number.typing ? undefined : this.untype();
      if (!this.before) {
        this.before = new Map(this.values);
        this.run.hold();
      }
      this.reach(key, n, n.unit === 'length' ? fromDisplay(typed, this.ctx.units()) : typed);
    });
    number.entered(() => void this.dropped(true));
    number.show(px, this.numberText(n, v), { loose: true, asked: true });
  }

  /** What was typed at the resting handle is taken back: something else is done now. */
  private untype(): void {
    if (this.resting && this.before) void this.dropped(false);
  }

  /** A drag has row `key` at `value`, with the pointer at `px` (ToolView.drag). What is typed at the pointer holds in its place. */
  private dragTo(key: string, value: number, px: readonly [number, number]): void {
    if (this.early || this.sending || this.step.made) return;
    const n = this.nodeAt(key);
    const { number } = this.ctx.view.pull;
    if (n?.kind !== 'number') return;
    if (!this.before || this.resting) {
      // Nothing is picked for it yet, say.
      const why = this.tool.idle?.(this.values) ?? this.unset();
      if (why !== null) return this.ctx.status(why, 'problem');
      // A number typed before the drag is what it begins from, and Esc goes back to before that.
      this.resting = false;
      number.clear();
      this.before ??= new Map(this.values);
      this.run.hold();
      number.entered(() => {
        this.early = true;
        window.addEventListener('pointerup', this.letGo, { capture: true, once: true });
        this.want?.drag?.end(true);
      });
    }
    // Typed on, or taken back, it is worked out again from where the pointer is.
    number.typed(() => this.dragTo(key, value, px));
    const typed = number.at();
    const v = typed === null ? value : n.unit === 'length' ? fromDisplay(typed, this.ctx.units()) : typed;
    number.show(px, this.numberText(n, v));
    this.reach(key, n, v);
  }

  /**
   * The drag is over (ToolView.dropped): kept, its step is made and the panel changes it from then on. Called off, or back where it began, everything is as it was, and a
   * panel that the arrow opened closes. Refused, the panel stays open with the reason and the value.
   */
  private async dropped(keep: boolean): Promise<void> {
    const was = this.before;
    if (!was) return;
    this.before = null;
    this.resting = false;
    const { number } = this.ctx.view.pull;
    number.typed(null);
    number.entered(null);
    number.hide();
    const h = this.tool.handle;
    if (!keep || (h && this.values.get(h.key) === 0)) {
      this.step.back();
      this.values.clear();
      for (const [k, v] of was) this.values.set(k, v);
      if (this.byArrow) return this.done();
      this.render();
      return this.schedule();
    }
    this.sending = this.gate.applying = true;
    const r = await this.step.keep(new Map(this.values));
    this.sending = false;
    if (this.disposed) return;
    this.byArrow = false;
    if (r === 'made') {
      this.gate.applying = false;
      this.gate.take(this.ctx.session.host.design);
      this.stepMade();
      return this.render();
    }
    if (typeof r === 'object') {
      const err = r.refused as { message?: string; suggest?: api.Suggestion } | null;
      const why = bareMessage(err?.message ?? String(r.refused));
      this.ctx.status(this.said(why), 'problem');
      this.run.refused({ refused: why, ...(err?.suggest ? { suggest: err.suggest } : {}) });
    }
    // A step that came meanwhile is taken in now, as after a refused Apply.
    if (this.gate.refused(this.ctx.session.host.design)) this.stepped();
    else if (r === 'nothing') this.schedule();
  }

  /** The step made again with the rows as they are; refused, the rows go back to what it holds. */
  private async amend(): Promise<void> {
    const step = this.step;
    await step.change(new Map(this.values));
    if (this.disposed || step !== this.step || !step.made) return;
    if (step.refusal && step.rows) {
      this.values.clear();
      for (const [k, v] of step.rows) this.values.set(k, v);
    }
    this.render();
  }

  // ---------------------------------------------------------------- what the slot and the rows ask

  /** Whether the panel is actively following an edit-mode pick (faces/edges), so entering edit mode keeps an object-mode tool open. */
  get pickingInEdit(): boolean {
    if (this.following === null) return false;
    const row = this.pickedRows().find((r) => pathKey(r.path) === this.following);
    return row !== undefined && pickMode(row.pick) !== null;
  }

  /** Sets picked row `path` to `value` (undefined empties it), shown as `words`, and previews again. */
  setPicked(path: Path, value: unknown, words: string): void {
    const key = pathKey(path);
    this.editRows.dropped(key);
    if (value === undefined) {
      this.values.delete(key);
      this.words.delete(key);
    } else {
      this.values.set(key, value);
      this.words.set(key, words);
      this.restart();
    }
    this.render();
    this.schedule();
  }

  /**
   * The tool's key or menu entry pressed again with the panel open: its picked rows take the pick as it is now, as
   * opening the panel would (Cut's rows from the selection, as they follow it), and the preview is asked again. The
   * other rows keep their values.
   */
  retake(): void {
    if (this.disposed) return;
    if (this.step.made) this.anew();
    else if (this.cutRows()) this.followCut('both', true);
    else if (this.pairRows()) this.followPair('both', true);
    else for (const n of rowsFromPick(this.pickedRows())) this.fill(n);
    this.render();
    if (!this.byArrow) this.schedule();
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.run.close();
    this.step.close();
    this.onNet()?.drag.end();
    if (this.before || this.resting) {
      this.ctx.view.pull.number.typed(null);
      this.ctx.view.pull.number.entered(null);
      this.ctx.view.pull.number.hide();
    }
    window.removeEventListener('pointerup', this.letGo, { capture: true });
    this.ctx.view.pull.use(null);
    this.ctx.view.setHandlesOff('tool', false);
    this.ctx.view.toolPointer.wait(null);
    this.want?.stop?.();
    this.knife?.dispose();
    if (this.tool.hint && !this.applied) this.ctx.status('');
    this.ctx.view.planeGizmo.use(null);
    this.ctx.view.planeGizmo.show(null, 'plane');
    this.ctx.view.toolPreview.planes.show([]);
    for (const off of this.offs) off();
    this.ctx.view.toolPreview.show(null);
    this.sayExtent();
    this.ctx.view.viewport.invalidate();
    this.element.remove();
  }

  /**
   * The preview's extent on the view as data-preview-box (ToolPreview.extent), written only when it changes; gone with
   * the preview. Only for the smoke test, which can't otherwise see a gizmo drag move the preview or Esc bring it back.
   */
  private sayExtent(): void {
    const el = this.ctx.view.element;
    const box = this.ctx.view.toolPreview.extent();
    if (box === null) delete el.dataset.previewBox;
    else if (el.dataset.previewBox !== box) el.dataset.previewBox = box;
  }

  // ---------------------------------------------------------------- values

  /** Each required row reached through required groups and chosen forms gets its start value. */
  private start(nodes: readonly FormNode[]): void {
    const box = this.box();
    const walk = (n: FormNode): void => {
      const key = pathKey(n.path);
      if (n.kind === 'group') return void (n.required && n.children.forEach(walk));
      if (n.kind === 'forms') return void (n.required && walk(n.forms[this.chosen.get(key) ?? 0]!.node));
      if (this.values.has(key)) return;
      // The tool's own start (decimate's half, deform's range, array's step); else a plane the tool must have across
      // the parts' middle, square to fore and aft, so the gizmo shows at once; else the schema's rule.
      let v = this.ownStart(key, box);
      if (v !== undefined) this.started.set(key, v);
      if (v === undefined) v = n.kind === 'picked' && n.pick === 'plane' && n.required ? this.offMiddle(this.startPlane(box)) : startValue(n, box);
      if (v !== undefined) this.values.set(key, v);
      // An axis row holds the point it passes through as well, so the gizmo shows it there.
      if (n.kind === 'picked' && n.pick === 'axis' && !this.values.has(throughOf(key))) {
        const t = this.ownStart(throughOf(key), box);
        this.values.set(throughOf(key), t ?? [0, 0, 0]);
        if (t !== undefined) this.started.set(throughOf(key), t);
      }
    };
    nodes.forEach(walk);
  }

  /** The rows still holding the tool's own start laid again over the parts now picked (see retakeStarts). */
  private restart(): void {
    if (this.started.size === 0) return;
    const box = this.box();
    retakeStarts(this.values, this.started, (k) => this.ownStart(k, box));
  }

  /** The tool's own start for row `key` (HullTool.start), from the 3D cursor when the header's Pivot is 3D Cursor; undefined leaves it to the schema's rule. */
  private ownStart(key: string, box: { min: readonly number[]; max: readonly number[] } | null): unknown {
    const pivot = this.ctx.choices.pivot === 'cursor' ? { pivot: this.ctx.session.host.cursor } : {};
    return this.tool.start?.(key, { design: this.ctx.session.host.design, ids: this.targets(), box, values: this.values, ...pivot });
  }

  /** The first value the edit must have that no row holds, in words: the edit would refuse it in the api's own terms. */
  private unset(): string | null {
    const args = argsOf(this.tool.op, this.sent());
    const p = api.EDIT_SIGNATURES[this.tool.op].find((x, i) => !x.optional && args[i] === undefined);
    if (!p) return null;
    const row = this.nodes.find((n) => n.path[0] === p.name);
    return row ? TEXT.toolPanel.emptyRow(row.label) : null;
  }

  /** The parts the tool works on: its first argument, a part or a list of them. */
  private targets(): number[] {
    const first = this.nodes[0];
    const v = first?.kind === 'picked' ? this.values.get(pathKey(first.path)) : undefined;
    return typeof v === 'number' ? [v] : Array.isArray(v) ? v.filter((x): x is number => typeof x === 'number') : [];
  }

  private startPlane(box: { min: readonly number[]; max: readonly number[] } | null): PlaneValue {
    const mid = (i: number): number => (box ? ((box.min[i] ?? 0) + (box.max[i] ?? 0)) / 2 : 0);
    return { point: [mid(0), mid(1), mid(2)], normal: [0, 1, 0] };
  }

  /** Plane `p`, moved off the middle that live symmetry mirrors the part about (slice-rows.ts asideOf): set straight on it, a slice would take all of the half that is kept. */
  private offMiddle(p: PlaneValue): PlaneValue {
    const id = this.targets()[0];
    const sym = this.slicing && id !== undefined ? this.ctx.session.host.companion.symmetry[String(id)] : undefined;
    const box = sym ? this.box() : null;
    return sym && box ? asideOf(p, sym, box) : p;
  }

  /** A plane row's words: the point it passes through, in the panel's units. */
  private planeWords(p: PlaneValue): string {
    return this.pointWords(TEXT.toolPanel.planeAt, p.point);
  }

  /**
   * The row the plane gizmo sets as it shows now: a plane row with a value, or a shape cutter's frame (the plane it
   * lies in; a drag keeps its u as near as the new plane lets it). Null for none.
   */
  private gizmoRow(): GizmoRow | null {
    const rows = this.pickedRows();
    const n = rows.find((r) => r.pick === 'plane');
    if (n) {
      const key = pathKey(n.path);
      const v = this.values.get(key);
      return isPlane(v) ? { key, plane: v, mode: 'plane', set: (p) => this.values.set(key, p), words: (p) => this.planeWords(p), fields: this.slicing ? PLANE_FIELDS : [] } : null;
    }
    const a = rows.find((r) => r.pick === 'axis');
    if (a) return this.axisRow(pathKey(a.path));
    const step = this.stepRow();
    if (step) return step;
    const c = rows.find((r) => r.pick === 'cutter');
    const f = c && this.chosen.get(pathKey(c.path)) === 1 ? this.values.get('cutter.frame') : undefined;
    if (!isFrame(f)) return null;
    return { key: 'cutter.frame', plane: planeOfFrame(f), set: (p) => {
      // A shape the user placed is theirs: the selection no longer turns the cutter to a part.
      this.cutFormChosen = true;
      this.values.set('cutter.frame', frameOn(p, f.u));
    }, words: (p) => this.pointWords((at) => at, p.point), mode: 'plane', fields: [] };
  }

  /**
   * An axis row as the gizmo's axis form sets it: its line through the row's point, the ring turning it, and, where the
   * row has from and to beside it (deform's range), their marks, which slide along it. Null without an axis yet.
   */
  private axisRow(key: string): GizmoRow | null {
    const parent = key.slice(0, key.lastIndexOf('.') + 1);
    const t = this.values.get(throughOf(key));
    const point: api.Vec3 = isVec3(t) ? t : [0, 0, 0];
    const dir = axisDir(this.values.get(key));
    if (!dir) return null;
    const from = this.values.get(`${parent}from`);
    const to = this.values.get(`${parent}to`);
    const marks: Marks | undefined = typeof from === 'number' && typeof to === 'number' ? [from, to] : undefined;
    return {
      key,
      plane: { point, normal: dir },
      mode: 'axis',
      ...(marks ? { marks, size: 2.4 * Math.max(Math.abs(marks[0]), Math.abs(marks[1])) } : {}),
      set: (p, m) => {
        this.values.set(key, axisValue(p.normal));
        this.values.set(throughOf(key), p.point.map((x) => Math.round(x * 1e9) / 1e9 + 0));
        if (m) {
          this.values.set(`${parent}from`, m[0]);
          this.values.set(`${parent}to`, m[1]);
        }
      },
      // Redrawn in place mid-drag: the ring may turn it off a world axis.
      words: () => null,
      redraw: true,
      fields: marks ? [`${parent}from`, `${parent}to`] : [],
    };
  }

  /**
   * An array's line step as the gizmo's arrow sets it: shown where the second copy goes (the part's middle and the step),
   * pointing along the step; its arrow moves it along the step and its center handle slides it square to it.
   */
  private stepRow(): GizmoRow | null {
    const key = 'spec.line.step';
    const v = this.values.get(key);
    if (this.tool.op !== 'arrayPart' || (this.chosen.get('spec') ?? 0) !== 0 || !isVec3(v)) return null;
    // At zero length the arrow keeps its last direction (a drawn minimum length, see syncGizmo), so it can be dragged out.
    if (Math.hypot(...v) > 0) this.stepDir = axisDir(v)!;
    const mid = this.startPlane(this.box()).point;
    const point: api.Vec3 = [mid[0] + v[0], mid[1] + v[1], mid[2] + v[2]];
    return {
      key,
      plane: { point, normal: stepDirection(v, this.stepDir) },
      mode: 'arrow',
      size: Math.hypot(...v),
      set: (p) => this.values.set(key, p.point.map((x, i) => Math.round((x - mid[i]!) * 1e9) / 1e9 + 0)),
      words: () => null,
      fields: [0, 1, 2].map((i) => `${key}.${i}`),
    };
  }

  /** An axis row's words: the point it passes through, in the panel's units. */
  private axisWords(key: string): string {
    const t = this.values.get(throughOf(key));
    return this.pointWords(TEXT.toolPanel.planeAt, isVec3(t) ? t : [0, 0, 0]);
  }

  /**
   * The axis at `key` set to world axis `a` (the row's X, Y and Z): a range beside it (deform's from and to) is laid
   * again over the part along the new axis, as the panel started it.
   */
  private axisTo(key: string, a: 'x' | 'y' | 'z'): void {
    const parent = key.slice(0, key.lastIndexOf('.') + 1);
    this.values.set(key, a);
    const box = this.box();
    for (const k of [`${parent}from`, `${parent}to`]) {
      if (!this.values.has(k)) continue;
      const v = this.ownStart(k, box);
      if (typeof v === 'number') {
        this.values.set(k, v);
        this.started.set(k, v);
      }
    }
    this.bad = null;
    this.render();
    this.schedule();
  }

  /**
   * The view's plane gizmo follows the form's plane row or shape cutter's frame: shown on its value, sized to the
   * parts, and each drag of it sets the row (which previews; no undo step). Hidden while the form shows neither.
   */
  private syncGizmo(): void {
    const g = this.ctx.view.planeGizmo;
    const box = this.box();
    // Symmetrize's plane, drawn as live symmetry's.
    const drawn = this.tool.drawnPlane?.(this.sent(), box);
    this.ctx.view.toolPreview.planes.show(drawn ? [drawn] : []);
    const r = this.gizmoRow();
    if (!r) {
      g.use(null);
      g.show(null, 'plane');
      this.ctx.view.viewport.invalidate();
      return;
    }
    const diag = box ? Math.hypot(...[0, 1, 2].map((i) => (box.max[i] ?? 0) - (box.min[i] ?? 0))) : 0;
    // Slice's plane has its angles from the way it stands, and its place from the part's middle, in the view as in the panel.
    const slice = this.slicing && isPlane(r.plane) ? { way: (this.way = wayKept(r.plane.normal, this.way)), from: this.startPlane(box).point } : {};
    g.use((p, m) => {
      const way = this.way;
      if (this.slicing) this.way = wayKept(p.normal, this.way);
      r.set(p, m);
      const words = r.words(p);
      if (words !== null) this.words.set(r.key, words);
      // Mid-drag only the row's words and fields change in place (no redraw each move); the plane put back redraws as any set.
      if (!(g.dragging && way === this.way && this.inPlace(r, words))) this.render();
      this.schedule();
    });
    const size = Math.max(diag > 0 ? 0.75 * diag : 10, r.size ?? 0);
    g.show({ ...r.plane, size: r.mode === 'arrow' ? Math.max(r.size ?? 0, 1) / ARROW_LEN : size, ...(r.marks ? { marks: r.marks } : {}), ...slice }, r.mode);
    this.ctx.view.viewport.invalidate();
  }

  /** Gizmo row `r`'s words and fields drawn again in place mid-drag; false when the row isn't drawn. */
  private inPlace(r: GizmoRow, words: string | null): boolean {
    const row = this.element.querySelector(`.prop[data-path="${CSS.escape(r.key)}"]`);
    if (!row) return false;
    const w = row.querySelector('.words');
    if (w && words !== null) w.textContent = words;
    const lit = this.slicing ? wayLit(r.plane) : null;
    if (lit !== null) this.element.querySelectorAll<HTMLElement>('.seg[data-path="plane#way"] button').forEach((b, i) => this.light(b, i === lit));
    const n = r.redraw ? this.pickedRows().find((x) => pathKey(x.path) === r.key) : undefined;
    if (n) row.querySelector('.picked')?.replaceWith(this.picked(n, r.key));
    for (const k of r.fields) {
      const input = this.element.querySelector<HTMLInputElement>(`input[data-path="${CSS.escape(k)}"]`);
      const vec = /\.(\d)$/.exec(k);
      const v = vec ? (this.values.get(k.slice(0, -2)) as number[] | undefined)?.[Number(vec[1])] : this.read(k);
      const n = this.nodeAt(vec ? k.slice(0, -2) : k);
      if (!input || typeof v !== 'number' || !n || (n.kind !== 'number' && n.kind !== 'vector') || document.activeElement === input) continue;
      input.value = this.shown({ ...n, kind: 'number', integer: false } as Extract<FormNode, { kind: 'number' }>, v);
    }
    return true;
  }

  /** The values the edit is built from: those of the rows the tool shows for them (HullTool.hidden), as the edit takes them (HullTool.taken). */
  private sent(rows: Rows = this.values): Rows {
    const shown = new Map([...rows].filter(([k]) => shownRow(this.tool, k, rows)));
    return this.tool.taken?.(shown) ?? shown;
  }

  /**
   * What the tool waits for in the view (ToolPointer): a line while the plane row waits for one, else a click on the
   * host while the form has plates, else nothing.
   */
  private arm(): void {
    const rows = this.pickedRows();
    const plane = rows.find((r) => r.pick === 'plane');
    const plates = rows.find((r) => r.pick === 'plates');
    this.ctx.view.toolPointer.wait(
      this.lineWait && plane
        ? { line: (a, b, mods) => this.lineDrawn(plane, a, b, mods.ctrl), lineEnd: (a, b, mods) => (mods.ctrl ? b : (straightLine(a, b, this.ctx.view.viewport, this.startPlane(this.box()).point)?.b ?? b)) }
        : plates ? { click: (px) => this.plateClick(plates, px) } : this.want,
    );
  }

  /** The panel as a tool's own pointer handling sees it (HullTool.pointer). */
  private toolView(): ToolView {
    return {
      values: () => this.values,
      set: (key, value, words) => {
        // The drag was ended by Enter: what the pointer still does means nothing.
        if (this.early || this.sending) return;
        if (words !== undefined && value !== undefined) {
          this.values.set(key, value);
          this.words.set(key, words);
          this.pickNotes.delete(key);
          this.schedule();
        } else this.set(key, value);
        this.render();
      },
      status: (words) => this.ctx.status(words),
      drag: (key, value, px) => this.dragTo(key, value, px),
      dropped: (keep) => void this.dropped(keep),
      handle: this.ctx.view.pull,
      project: (at) => this.ctx.view.viewport.project(at),
      open: (key) => {
        for (const g of this.groupsAround(key) ?? []) this.opened.add(g);
        this.render();
      },
      snapFt: () => this.ctx.gridSnap().snapFt,
      edit: this.ctx.view.edit,
      knife: () => (this.knife ??= knifeHost(this.ctx)),
      apply: () => void this.apply(),
      close: () => this.done(),
    };
  }

  /** A line drawn across the view from `a` to `b`: the plane row runs along it, through the parts' middle, straight where the line nearly is, unless `free` (Ctrl). */
  private lineDrawn(n: Picked, a: readonly [number, number], b: readonly [number, number], free: boolean): void {
    if (this.disposed) return;
    const p = planeDrawn(a, b, this.ctx.view.viewport, this.startPlane(this.box()).point, free, this.seenUnder(a, b));
    this.way = wayOf(p.normal);
    this.lineWait = false;
    this.arm();
    this.setPicked(n.path, p, this.planeWords(p));
  }

  /** Where the line from `a` to `b` lies on the parts as they are seen, as near its middle as it meets them; null where it misses them. */
  private seenUnder(a: readonly [number, number], b: readonly [number, number]): api.Vec3 | null {
    const parts = this.targets().map((id) => this.ctx.view.scene.object(id)).filter((o) => !!o);
    const caster = new THREE.Raycaster();
    for (const t of [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8, 0.1, 0.9]) {
      caster.ray.copy(this.ctx.view.viewport.ray([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]));
      const hit = caster.intersectObjects(parts, false)[0];
      if (hit) return [hit.point.x, hit.point.y, hit.point.z];
    }
    return null;
  }

  /**
   * A click at `px`: within a plate already placed (on the preview's plate, or the host's skin under it) it picks that
   * plate's row (plateUnder); elsewhere on the host's skin it adds a plate there (plateAt). True when it did either.
   */
  private plateClick(n: Picked, px: readonly [number, number]): boolean {
    if (this.disposed) return false;
    const host = this.targets()[0];
    const obj = host === undefined ? null : this.ctx.view.scene.object(host);
    if (host === undefined || !obj) return false;
    const caster = new THREE.Raycaster();
    caster.ray.copy(this.ctx.view.viewport.ray(px));
    const hit = caster.intersectObject(obj, false)[0];
    const placed = (argsOf(this.tool.op, this.sent())[1] ?? []) as Parameters<typeof plateUnder>[0];
    const onPlate = caster.intersectObject(this.ctx.view.toolPreview.group, true).find((h) => h.object instanceof THREE.Mesh && !h.object.userData.borrowed);
    const under = [onPlate?.point, hit?.point].map((q) => (q ? plateUnder(placed, [q.x, q.y, q.z]) : -1)).find((i) => i >= 0);
    if (under !== undefined) {
      this.pickPlate(under);
      return true;
    }
    const fi = hit?.faceIndex;
    // The face the view drew there, from its own face list (a door's or gear's stored mesh, not a ship's).
    const face = fi === undefined || fi === null ? undefined : (this.ctx.view.scene.drawnFaceAt(host, fi) ?? undefined);
    if (!hit || !face) return false;
    const plate = plateAt(face, [hit.point.x, hit.point.y, hit.point.z], this.box());
    const k = `${pathKey(n.path)}.${this.plateCount()}`;
    const r = (plate.outline as { roundedRect: { width: number; height: number; radius: number } }).roundedRect;
    this.values.set(`${k}.outline.roundedRect.width`, r.width);
    this.values.set(`${k}.outline.roundedRect.height`, r.height);
    this.values.set(`${k}.outline.roundedRect.radius`, r.radius);
    this.values.set(`${k}.frame`, plate.frame);
    this.values.set(`${k}.lift`, plate.lift);
    this.values.set(`${k}.kind`, plate.kind);
    this.render();
    this.schedule();
    return true;
  }

  /** Plate `i`'s row picked: highlighted, brought into view and focused (the view's keys still work). */
  private pickPlate(i: number): void {
    this.currentPlate = i;
    this.render();
    const row = this.element.querySelector<HTMLElement>(`.plate[data-plate="${i}"]`);
    row?.scrollIntoView({ block: 'nearest' });
    row?.focus({ preventScroll: true });
  }

  /** How many plates the plates row holds: one past the highest index its values name. */
  private plateCount(): number {
    let n = 0;
    for (const k of this.values.keys()) {
      const m = /^plates\.(\d+)\./.exec(k);
      if (m) n = Math.max(n, Number(m[1]) + 1);
    }
    return n;
  }

  /** Plate `i` taken away: the plates after it move up one. */
  private removePlate(i: number): void {
    const moved = new Map<string, unknown>();
    for (const [k, v] of this.values) {
      const m = /^plates\.(\d+)\.(.*)$/.exec(k);
      if (!m) moved.set(k, v);
      else if (Number(m[1]) !== i) moved.set(`plates.${Number(m[1]) > i ? Number(m[1]) - 1 : Number(m[1])}.${m[2]}`, v);
    }
    this.values.clear();
    for (const [k, v] of moved) this.values.set(k, v);
    const c = this.currentPlate;
    this.currentPlate = c === null || c === i ? null : c > i ? c - 1 : c;
    this.bad = null;
    this.render();
    this.schedule();
  }

  /**
   * Cut's cutter as form `form`: 0 another part (left empty for the caller to fill), 1 a shape (a rounded box a third
   * of the part across, on the top of its box facing up, a quarter of its height deep).
   */
  private cutWith(n: Picked, form: number): void {
    const key = pathKey(n.path);
    for (const k of [...this.values.keys()]) if (inside(k, key)) this.values.delete(k);
    for (const k of [...this.words.keys()]) if (inside(k, key)) this.words.delete(k);
    this.pickNotes.delete(key);
    if (this.following === key) this.following = null;
    this.chosen.set(key, form);
    if (form === 0) return;
    const box = this.box();
    const span = (i: number): number => (box ? (box.max[i] ?? 0) - (box.min[i] ?? 0) : 10);
    const mid = this.startPlane(box).point;
    const w = niceFeet(span(0) / 3);
    const h = niceFeet(span(1) / 3);
    this.values.set(`${key}.profile.roundedRect.width`, w);
    this.values.set(`${key}.profile.roundedRect.height`, h);
    this.values.set(`${key}.profile.roundedRect.radius`, niceFeet(Math.min(w, h) / 10));
    this.values.set(`${key}.frame`, frameOn({ point: [mid[0], mid[1], box ? (box.max[2] ?? 0) : 0], normal: [0, 0, 1] }));
    this.values.set(`${key}.depth`, niceFeet(span(2) / 4));
  }

  private box(): { min: readonly number[]; max: readonly number[] } | null {
    const ids = this.targets();
    return ids.length ? this.ctx.view.scene.boxOf(ids) : null;
  }

  /** The picked rows of the form as it shows now (the chosen forms only). */
  private pickedRows(): Extract<FormNode, { kind: 'picked' }>[] {
    const out: Extract<FormNode, { kind: 'picked' }>[] = [];
    const walk = (n: FormNode): void => {
      if (n.kind === 'picked') out.push(n);
      else if (n.kind === 'group') n.children.forEach(walk);
      else if (n.kind === 'forms') walk(n.forms[this.chosen.get(pathKey(n.path)) ?? 0]!.node);
    };
    this.nodes.forEach(walk);
    return out;
  }

  /** What a picked row fills from (pickValue): the selection's Hull and Mesh parts and rooms' walls, the active one, edit mode's pick. */
  private from(): PickFrom {
    const d = this.ctx.session.host.design;
    const hullOrMesh = (id: number): PartRow | null => {
      const p = rowOf(d, id);
      return p && (partCapabilities(p.type).canPullFace || keptRoomOf(this.ctx.session.host.companion, id)) ? p : null;
    };
    const picked = this.ctx.selection.ids.filter((id) => hullOrMesh(id));
    // A room is opened in edit mode without its walls being selected.
    const open = this.ctx.view.edit.selection?.part;
    const parts = !picked.length && open !== undefined && hullOrMesh(open) ? [open] : picked;
    const target = this.targets()[0];
    return { net: worksOnNet(this.tool.op), edit: this.ctx.view.edit.selection, parts, active: this.ctx.selection.active, label: (id) => rowLabel(hullOrMesh(id)!, this.ctx.session.host.companion), keymap: this.ctx.keymap(), ...(target === undefined ? {} : { target }) };
  }

  /** Picked row `n` from the selection (pickValue); a selection it can't take empties it, saying why when `say`. */
  private fill(n: Picked, say = true): void {
    this.take(n, pickValue(n.pick, this.from()), say);
  }

  /** Picked row `n` set to answer `r`: its value and words, or emptied with why under it when `say`. */
  private take(n: Picked, r: PickAnswer, say: boolean): void {
    const key = pathKey(n.path);
    if ('refused' in r) {
      this.values.delete(key);
      this.words.delete(key);
      this.editRows.dropped(key);
      if (say) this.pickNotes.set(key, r.refused);
      return;
    }
    // A row read from edit mode's pick is carried through steps on the design (stepped).
    const sel = this.ctx.view.edit.selection;
    if (pickMode(n.pick) !== null && sel) this.editRows.filled(key, n.pick, sel, this.shapeOf(sel.part));
    else this.editRows.dropped(key);
    this.values.set(key, rowValue(n, r.value));
    this.words.set(key, r.words);
    this.pickNotes.delete(key);
    this.restart();
  }

  /** Cut's part row and cutter row; null for another tool. */
  private cutRows(): { id: Picked; cutter: Picked } | null {
    const rows = this.pickedRows();
    const cutter = rows.find((r) => r.pick === 'cutter');
    const id = rows.find((r) => r.pick === 'part');
    return cutter && id ? { id, cutter } : null;
  }

  /**
   * Cut's rows that follow (`rows`) filled from the selection (cutFromSelection); the cutter turns to Part or Shape as
   * it says, and a shape left to the panel moves onto a new part to cut. `say`: show why a row can't fill.
   */
  private followCut(rows: CutFollow, say: boolean): void {
    const c = this.cutRows();
    if (!c) return;
    const key = pathKey(c.cutter.path);
    const now = this.chosen.get(key) === 1 ? 1 : 0;
    const before = this.targets()[0] ?? null;
    const r = cutFromSelection(this.from(), rows, before, { now, chosen: this.cutFormChosen });
    if (r.id) this.take(c.id, r.id, say);
    const moved = (this.targets()[0] ?? null) !== before;
    if (r.form !== now || (r.form === 1 && moved && !this.cutFormChosen)) this.cutWith(c.cutter, r.form);
    if (r.form === 0 && r.cutter) this.take(c.cutter, r.cutter, say);
  }

  /** Fillet's or Conform to surface's two part rows; null for another tool. */
  private pairRows(): { a: Picked; b: Picked; kind: PairKind } | null {
    if (this.tool.op !== 'filletParts' && this.tool.op !== 'conformToSurface') return null;
    const rows = this.pickedRows().filter((r) => r.pick === 'part');
    return rows.length === 2 ? { a: rows[0]!, b: rows[1]!, kind: this.tool.op === 'conformToSurface' ? 'conform' : 'fillet' } : null;
  }

  /** Candidate target surfaces for Conform to surface: Hull parts first, then Mesh and Window, nearest/enclosing first. */
  private conformTargets(): { id: number; label: string; isHull: boolean }[] {
    const { design, companion } = this.ctx.session.host;
    const partId = this.targets()[0];
    const partBox = partId === undefined ? null : ownBox(design, partId);
    const game = gameKinds(design, companion);
    const rows = partRows(design).filter((p) => p.id !== partId && !p.hidden && p.faces && !game.has(p.id) && isHullOrMeshLike(p.type));
    rows.sort((a, b) => {
      const ah = a.typeName === 'Hull' ? 0 : 1;
      const bh = b.typeName === 'Hull' ? 0 : 1;
      if (ah !== bh) return ah - bh;
      const ba = ownBox(design, a.id);
      const bb = ownBox(design, b.id);
      const da = boxGap(partBox, ba);
      const db = boxGap(partBox, bb);
      if (Math.abs(da - db) > 1e-6) return da - db;
      return boxVol(bb) - boxVol(ba);
    });
    return rows.map((p) => ({ id: p.id, label: rowLabel(p, companion), isHull: p.typeName === 'Hull' }));
  }

  /** Auto-fills Conform to surface's target with the nearest/enclosing Hull when only `part` is selected. */
  private autoConformTarget(): void {
    if (!this.values.has('part') || this.values.has('target')) return;
    const hull = this.conformTargets().find((t) => t.isHull);
    if (!hull) return;
    this.values.set('target', hull.id);
    this.words.set('target', hull.label);
    this.pickNotes.delete('target');
  }

  /** Fillet's or Conform's rows that follow (`rows`) filled from the selection (pairFromSelection). `say`: show why a row can't fill. */
  private followPair(rows: PairFollow, say: boolean): void {
    const p = this.pairRows();
    if (!p) return;
    const first = this.values.get(pathKey(p.a.path));
    const r = pairFromSelection(this.from(), rows, typeof first === 'number' ? first : null, p.kind);
    if (r.a) this.take(p.a, r.a, say);
    if (r.b) {
      if (p.kind === 'conform' && rows === 'both' && 'refused' in r.b && this.from().parts.length === 1) {
        const cur = this.values.get(pathKey(p.b.path));
        if (typeof cur !== 'number' || cur === this.targets()[0]) {
          this.values.delete(pathKey(p.b.path));
          this.words.delete(pathKey(p.b.path));
          this.autoConformTarget();
        }
      } else {
        this.take(p.b, r.b, say);
      }
    }
  }

  /** Edit mode's pick is its own object, made anew each time edit mode opens: listened to as it is now. */
  private hearPick(): void {
    const sel = this.ctx.view.edit.selection;
    if ((this.editPick?.sel ?? null) === sel) return;
    this.editPick?.off();
    this.editPick = sel ? { sel, off: sel.onChange(() => this.selectionChanged()) } : null;
  }

  /** The selection or edit mode changed: the row following it fills again. */
  private selectionChanged(): void {
    if (this.disposed) return;
    this.untype();
    if (this.settled) return;
    this.hearPick();
    const sel = this.ctx.view.edit.selection;
    // The user changed the pick (not a step carrying it): a row filled from it that no longer matches can't be carried.
    if (this.gate.between(this.ctx.session.host.design)) {
      this.editRows.picked((key) => {
        const n = this.pickedRows().find((r) => pathKey(r.path) === key);
        return n !== undefined && samePick(n, this.values.get(key), this.from());
      });
    }
    const edit = { was: this.editWasOpen, now: sel !== null };
    this.editWasOpen = edit.now;
    // Cut's rows, both by default or the one Pick in view follows alone.
    const cut = this.cutRows();
    const alone = cut && this.following !== null ? (this.following === pathKey(cut.cutter.path) ? 'cutter' : this.following === pathKey(cut.id.path) ? 'id' : null) : null;
    if (cut && (this.bothFollow || alone)) {
      this.followCut(this.bothFollow ? 'both' : alone!, true);
      this.render();
      return this.schedule();
    }
    // Fillet's rows, both by default or the one Pick in view follows alone.
    const pair = this.pairRows();
    const one = pair && this.following !== null ? (this.following === pathKey(pair.a.path) ? 'a' : this.following === pathKey(pair.b.path) ? 'b' : null) : null;
    if (pair && (this.bothFollow || one)) {
      this.followPair(this.bothFollow ? 'both' : one!, true);
      this.render();
      return this.schedule();
    }
    const n = this.following === null ? undefined : this.pickedRows().find((r) => pathKey(r.path) === this.following);
    if (!n) return;
    if (!keepsFollowing(n.pick, edit)) {
      // Edit mode closed (to judge the preview, say): Pick in view lets go, and the row keeps the last pick.
      this.following = null;
      this.render();
      return;
    }
    this.fill(n);
    this.render();
    this.schedule();
  }

  /**
   * Pick in view on row `n`: it fills from the selection now and on each change until clicked again. For a row taking
   * faces or edges, edit mode opens in the select mode the row takes (faces, or edges).
   */
  private follow(n: Extract<FormNode, { kind: 'picked' }>): void {
    const key = pathKey(n.path);
    const cut = this.cutRows();
    const pair = this.pairRows();
    const isPairedRow =
      (cut !== null && (key === pathKey(cut.id.path) || key === pathKey(cut.cutter.path))) ||
      (pair !== null && (key === pathKey(pair.a.path) || key === pathKey(pair.b.path)));
    // Cut's or Pair's rows following together: Pick in view takes this one alone, and the other keeps what it holds;
    // clicked off on one of those rows, both follow the selection again.
    const now = togglePick({ following: this.following, cutFollows: this.bothFollow }, key, isPairedRow);
    this.following = now.following;
    this.bothFollow = now.cutFollows;
    if (now.following === null) {
      if (now.cutFollows) this.selectionChanged();
      else this.render();
      return;
    }
    const edit = this.ctx.view.edit;
    const mode = pickMode(n.pick);
    if (mode) {
      if (!edit.on) edit.toggle();
      // A bridge end takes faces or one open edge: edges mode stays; points mode goes to faces.
      if (edit.on && !(n.pick === 'bridgeEnd' && edit.selection?.mode === 'edges')) edit.setMode(mode);
    }
    this.selectionChanged();
    if (this.following === key) this.render();
  }

  /** Sets row `key` (undefined: back to its default) and previews again. */
  private set(key: string, v: unknown): void {
    this.untype();
    if (inside(key, 'cutter')) this.cutFormChosen = true;
    if (isPlaneField(key)) {
      // One of Slice's own fields: it sets the plane. Emptied, it shows what it is again.
      const p = this.values.get('plane');
      if (typeof v !== 'number' || !isPlane(p)) return;
      return this.setPicked(['plane'], planeWith(key, v, p, this.way ?? wayOf(p.normal), this.startPlane(this.box()).point), '');
    }
    this.editRows.dropped(key);
    if (v === undefined) this.values.delete(key);
    else this.values.set(key, v);
    this.schedule();
  }

  /** Whether the tool is Slice, whose plane has controls of its own (slice-rows.ts). */
  private get slicing(): boolean {
    return this.tool.op === 'slicePart';
  }

  /** What field `key` holds: a row's value, Subdivide's default crease weight, or what one of Slice's own fields reads off the plane. */
  private read(key: string): unknown {
    if (key === CREASE_WEIGHT_KEY) return this.values.get(key) ?? 1;
    const p = isPlaneField(key) ? this.values.get('plane') : undefined;
    return isPlaneField(key) && isPlane(p) ? planeValue(key, p, this.way ?? wayOf(p.normal), this.startPlane(this.box()).point) : this.values.get(key);
  }

  // ---------------------------------------------------------------- the preview

  /** A commit: the preview is asked for again. */
  private schedule(): void {
    if (this.disposed || this.before || this.sending) return;
    if (this.step.made) return void this.amend();
    this.asked = false;
    // Between steps, the parts the tool edits as the user set them; during a step, as they were before it.
    if (this.gate.between(this.ctx.session.host.design)) this.targetsSeen = this.targets();
    this.run.schedule();
  }

  /** Part `id`'s faces now, the same object while it is unchanged; null for a part gone. */
  private shapeOf(id: number): unknown {
    return api.getPart(this.ctx.session.host.design, id)?.faces ?? null;
  }

  /**
   * A step on the design (an undo, or Claude's edit) with the panel open, after edit mode carried its pick: a part the
   * tool edits gone, hidden or locked, or a row naming faces that can't be carried, closes the panel with one line in the status bar
   * (pick-rows.ts EditRows); a row still matching the pick is filled again from it, so it names the same faces; then the
   * preview is asked for again. Apply's own step is left alone: the panel closes after it (a step that came while Apply
   * committed is taken in after a refusal, in apply).
   */
  private stepped(): void {
    const d = this.ctx.session.host.design;
    if (this.disposed || this.step.made || !this.gate.take(d)) return;
    this.untype();
    // A part it edits hidden or locked closes it as a part gone does (plan E1 Task 9).
    const flagged = (id: number): boolean => {
      const p = rowOf(d, id);
      return p !== null && (p.hidden || p.locked);
    };
    if (this.targetsSeen.some(flagged)) return this.closeSaying(TEXT.toolPanel.partHidden);
    const r = this.editRows.afterStep({ targets: this.targetsSeen, gone: (id) => rowOf(d, id) === null, sel: this.ctx.view.edit.selection, shapeOf: (id) => this.shapeOf(id) });
    if ('close' in r) return this.closeSaying(r.close);
    for (const key of r.refill) {
      const n = this.pickedRows().find((x) => pathKey(x.path) === key);
      if (!n) continue;
      this.fill(n);
      if (!this.values.has(key)) return this.closeSaying(TEXT.toolPanel.pickLost);
    }
    if (r.refill.length) this.render();
    this.schedule();
  }

  /** Closes the panel, with `line` in the status bar after it. */
  private closeSaying(line: string): void {
    this.done();
    this.ctx.status(line, 'warning');
  }

  /** The field the refusal names, as pathKey, when it names one the form shows; null otherwise. */
  private refusalKey(): string | null {
    const a = this.run.answer;
    if (!a || a.ok || !a.suggest || a.suggest.op !== this.tool.op) return null;
    const path = pathKey(a.suggest.path);
    // An axis's point is shown in its axis row.
    const key = this.folded(path) ? path.replace(/through$/, 'axis') : path;
    return this.groupsAround(key) ? key : null;
  }

  /** Whether `key` is an axis row's point, shown in that row rather than in its own (deform's and array's `through`). */
  private folded(key: string): boolean {
    return key.endsWith('.through') && this.pickedRows().some((r) => r.pick === 'axis' && pathKey(r.path) === key.replace(/through$/, 'axis'));
  }

  /** The closed groups holding field `key`, as their open-keys; null when no field shown has that key. */
  private groupsAround(key: string): string[] | null {
    const find = (nodes: readonly FormNode[], outer: string[]): string[] | null => {
      for (const n of nodes) {
        const here = n.kind === 'group' && !n.required ? [...outer, this.groupKey(n)] : outer;
        if (n.kind !== 'group' && n.kind !== 'forms' && pathKey(n.path) === key) return outer;
        if (n.kind === 'vector' && inside(key, pathKey(n.path))) return outer;
        // A required group of fields named as one value (a per-axis taper's two scales).
        if (n.kind === 'group' && n.required && pathKey(n.path) === key) return outer;
        const inner = n.kind === 'group' ? find(n.children, here) : n.kind === 'forms' ? find([n.forms[this.chosen.get(pathKey(n.path)) ?? 0]!.node], outer) : null;
        if (inner) return inner;
      }
      return null;
    };
    return find(this.nodes, []);
  }

  private groupKey(n: FormNode): string {
    return `${pathKey(n.path)}|${n.label}`;
  }

  /**
   * Apply: the previewed edits, as one undo step named for the tool; the panel closes. Refused as they are made (a step
   * came between the preview and the commit), the refusal is shown in the panel as a preview's is, and the panel stays
   * open with its options.
   */
  private async apply(): Promise<void> {
    if (this.resting && this.before) return this.dropped(true);
    const edits = await this.run.apply(() => this.commitFocused());
    if (this.disposed) return;
    if (!edits) {
      if (this.held()) {
        this.asked = true;
        this.render();
      }
      return;
    }
    this.applied = true;
    this.gate.applying = true;
    // These act on a part as a whole, so the parts out of sight inside it that stay as they were are told of.
    const left = ['symmetrizePart', 'deformPart'].includes(this.tool.op) ? this.ctx.view.shown.watchLeft(this.targets()) : this.tool.op === 'arrayPart' ? this.ctx.view.shown.watchLeft(this.targets(), 'copied') : undefined;
    // What was pulled or inset stays picked, as after a drag.
    const { host } = this.ctx.session;
    const pick = this.tool.handle ? this.carried() : null;
    const mark = host.mark;
    pick?.moves.expect(pick.to(this.values), mark, { oneWay: true, pickBefore: pick.selection.snapshot() });
    const said = (notes: readonly string[]): string | null => [left?.(), this.tool.told?.(notes, this.ctx.units())].filter(Boolean).join(' ') || null;
    const r = await commitEditsOrReport(host, this.ctx.view.edit.body.step(this.tool.name), edits, this.ctx.status, said);
    if (host.mark === mark) pick?.moves.drop();
    if (r !== null && !this.disposed) {
      this.applied = false;
      const err = r.refused;
      const suggest = (err as { suggest?: api.Suggestion } | null)?.suggest;
      this.asked = true;
      this.run.refused({ refused: err instanceof Error ? bareMessage(err.message) : String(err), ...(suggest ? { suggest } : {}) });
      // The step that made the commit refuse came while it was awaited: taken in now, so the rows are carried (or the
      // panel closes), and the preview is asked for again.
      if (this.gate.refused(this.ctx.session.host.design)) this.stepped();
      return;
    }
    this.done();
  }

  /** Whether a refusal is held back: the user is still drawing, and hasn't asked to apply it. */
  private held(): boolean {
    return !this.asked && this.run.answer?.ok === false && this.tool.drawing?.(this.values) === true;
  }

  /** Core's refusal as the panel says it: parts by name, places in the window's unit. */
  private said(words: string): string {
    const { design, companion } = this.ctx.session.host;
    return placesIn(partsInWords(design, companion, bareMessage(words)), this.ctx.units());
  }

  /** The focused field's typed text committed, as leaving it would: true when it had text to commit. */
  private commitFocused(): boolean {
    const f = document.activeElement;
    return f instanceof HTMLInputElement && this.element.contains(f) ? (this.commits.get(f)?.() ?? false) : false;
  }

  // ---------------------------------------------------------------- drawing

  private render(): void {
    if (this.disposed) return;
    // A field being typed in keeps its focus, text and caret through the redraw.
    const focused = document.activeElement instanceof HTMLInputElement && this.element.contains(document.activeElement) ? document.activeElement : null;
    const keep = focused ? { path: focused.dataset.path, value: focused.value, start: focused.selectionStart, end: focused.selectionEnd } : null;
    const a = document.activeElement;
    const plateFocused = a instanceof HTMLElement && a.classList.contains('plate') && this.element.contains(a) ? a.dataset.plate : undefined;
    const el = this.element;
    el.replaceChildren();
    const title = document.createElement('div');
    title.className = 'tool-title';
    title.textContent = this.tool.name;
    title.title = this.tool.tip;
    el.append(title);
    if (this.step.made) el.append(this.message(TEXT.toolPanel.handles.made, 'note', 'made'));
    if (this.tool.note) el.append(this.message(this.tool.note, 'note', 'tool-note'));
    // A body whose curves this tool can't keep: said before it runs.
    const lost = this.step.made ? null : linesLost(this.ctx.session.host, this.tool.op, this.ctx.selection.ids);
    if (lost) el.append(this.message(lost, 'note', 'lines-lost'));
    const held = this.held() || this.step.made;
    const where = held ? null : this.refusalKey();
    const again = this.step.made ? this.step.refusal : null;
    if (again) el.append(this.message(this.said(again.say(this.ctx.units())), 'problem', 'refusal'));
    // A tool waiting for its first click (Plates) isn't refused: its hint shows as a note in its own row.
    const idle = this.tool.idle?.(this.values) ?? this.unset();
    if (this.run.answer && !this.run.answer.ok && where === null && !idle && !held) el.append(this.refusal());
    // What to do first (loop cut before its edge), as a note; Plates shows its own in its list.
    if (idle && !this.pickedRows().some((r) => r.pick === 'plates')) el.append(this.message(idle, 'note', 'idle'));
    for (const n of this.nodes) this.draw(n, el, where, true);
    el.append(this.foot());
    if (!this.step.made) this.syncGizmo();
    if (plateFocused !== undefined) el.querySelector<HTMLElement>(`.plate[data-plate="${plateFocused}"]`)?.focus({ preventScroll: true });
    if (keep?.path !== undefined) {
      const field = el.querySelector<HTMLInputElement>(`input[data-path="${CSS.escape(keep.path)}"]`);
      if (field) {
        field.focus();
        field.value = keep.value;
        field.setSelectionRange(keep.start, keep.end);
      }
    }
  }

  /** Row `n` into `into`, then its typed-value problem or the refusal that names it. */
  private draw(n: FormNode, into: HTMLElement, where: string | null, top = false): void {
    const key = pathKey(n.path);
    if (!shownRow(this.tool, key, this.values) || this.tool.own?.(key) || (n.kind === 'vector' && this.folded(key))) return;
    switch (n.kind) {
      case 'group': {
        if (n.required) {
          // A bag the edit must have: its rows inline (at the top) or under a caption.
          if (!top) {
            const cap = document.createElement('div');
            cap.className = 'caption';
            cap.textContent = n.label;
            if (n.tip) cap.title = n.tip;
            into.append(cap);
          }
          for (const c of n.children) this.draw(c, into, where);
          if (where !== null && key === where) into.append(this.refusal());
          return;
        }
        const det = document.createElement('details');
        det.className = 'more';
        det.dataset.group = key;
        const gk = this.groupKey(n);
        det.open = this.opened.has(gk);
        const sum = document.createElement('summary');
        const word = document.createElement('span');
        word.textContent = n.label;
        if (n.tip) sum.title = n.tip;
        const mark = (): void => sum.replaceChildren(icon(det.open ? 'chevron-down' : 'chevron-right'), word);
        mark();
        sum.addEventListener('mousedown', (e) => e.preventDefault());
        det.addEventListener('toggle', () => {
          if (det.open) this.opened.add(gk);
          else this.opened.delete(gk);
          mark();
        });
        det.append(sum);
        for (const c of n.children) this.draw(c, det, where);
        into.append(det);
        return;
      }
      case 'forms': {
        const i = this.chosen.get(key) ?? 0;
        const pick = (j: number): void => {
          if (j === i) return;
          for (const k of [...this.values.keys()]) if (inside(k, key)) this.values.delete(k);
          this.chosen.set(key, j);
          this.bad = null;
          this.start([n.forms[j]!.node]);
          this.render();
          this.schedule();
        };
        const options = n.forms.map((f, j) => [j, f.label] as const);
        into.append(this.row(n.label, n.tip, key, n.forms.length <= 4 ? this.seg(key, i, options, pick) : this.select(key, i, options, false, pick)));
        const active = n.forms[i]!.node;
        if (active.kind === 'choice' && active.options.length === 1) {
          if (where !== null && key === where) into.append(this.refusal());
        } else {
          const box = document.createElement('div');
          box.className = 'form';
          this.draw(active, box, where, true);
          into.append(box);
        }
        return;
      }
      case 'number':
        if (this.tool.op === 'conformToSurface' && (key === 'opts.offset' || key === 'opts.thickness')) {
          into.append(this.row(n.label, n.tip, key, this.sliderNum(n, key, key === where, key === 'opts.offset' ? -1.5 : 0, 1.5, 0.01, key === 'opts.thickness')));
          break;
        }
        into.append(this.row(n.label, n.tip, key, this.num(n, key, key === where)));
        break;
      case 'bool':
        into.append(this.row(n.label, n.tip, key, this.check(key)));
        break;
      case 'choice': {
        const v = this.values.get(key);
        const at = n.options.findIndex((o) => o === v);
        const options = n.options.map((o, j) => [j, typeof o === 'string' ? o[0]!.toUpperCase() + o.slice(1) : String(o)] as const);
        const pick = (j: number): void => {
          this.set(key, j < 0 ? undefined : n.options[j]);
          this.render();
        };
        into.append(this.row(n.label, n.tip, key, n.options.length <= 4 ? this.seg(key, at, options, pick) : this.select(key, at, options, !n.required, pick)));
        break;
      }
      case 'vector': {
        if (this.tool.op === 'conformToSurface' && key === 'opts.direction') {
          this.drawConformDirection(n, key, where, into);
          break;
        }
        const wrap = document.createElement('div');
        wrap.className = 'vec';
        AXES.forEach((a, i) => wrap.append(this.num({ ...n, kind: 'number', integer: false, path: [...n.path, i] }, `${key}.${i}`, inside(where ?? '', key), a)));
        into.append(this.row(n.label, n.tip, key, wrap));
        break;
      }
      case 'picked': {
        if (n.pick === 'cutter') return this.drawCutter(n, into);
        if (n.pick === 'plates') return this.drawPlates(n, into);
        if (n.pick === 'plane' && this.slicing) {
          this.drawPlane(key, into);
          break;
        }
        into.append(this.row(n.label, n.tip, key, this.picked(n, key)));
        const note = this.pickNotes.get(key);
        if (note) into.append(this.message(note, 'problem', 'pick'));
        if (this.tool.op === 'subdivideParts' && key === 'opts.creases') this.drawCreaseWeight(into);
        break;
      }
    }
    if (this.bad && inside(this.bad.key, key)) into.append(this.message(this.bad.text, 'problem'));
    if (where !== null && key === where) into.append(this.refusal());
  }

  /** A property row (§5.2): the label, right-aligned, with its tooltip, and its control. */
  private row(label: string, tip: string, key: string, control: HTMLElement): HTMLElement {
    const r = document.createElement('div');
    r.className = 'prop';
    r.dataset.path = key;
    const name = document.createElement('label');
    name.className = 'name';
    name.textContent = label;
    if (tip) name.title = tip;
    r.append(name, control);
    return r;
  }

  private message(text: string, kind: 'problem' | 'note', role?: string): HTMLElement {
    const p = document.createElement('p');
    p.className = `msg ${kind}`;
    if (role) p.dataset.role = role;
    p.textContent = text;
    return p;
  }

  /** The refusal (§5.6): core's words, and when it names a value, a button that sets it and previews again. */
  private refusal(): HTMLElement {
    const a = this.run.answer as Extract<PreviewAnswer, { ok: false; refused: string }>;
    const box = this.message(this.said(a.refused), 'problem', 'refusal');
    const s = a.suggest;
    // What the value sets: its field, or each field of a group it fills (a per-axis taper's two scales).
    const sets = s && this.refusalKey() !== null ? useEntries(this.nodes, this.chosen, pathKey(s.path), s.value) : null;
    if (s && sets) {
      const words = this.valueWords(pathKey(s.path), s.value);
      box.append(button(TEXT.toolPanel.use(words), TEXT.toolPanel.useTip, { action: 'use' }, () => {
        this.bad = null;
        for (const [k, v] of sets) this.set(k, v);
        this.render();
      }));
    }
    return box;
  }

  /** A suggested value in the panel's units, rounded as core's words round it: '0.042 m', '15°', '48'. */
  private valueWords(key: string, v: number | readonly number[]): string {
    const n = this.nodeAt(key);
    const one = (x: number): string => {
      if (n?.kind === 'number' && n.unit === 'length') return `${Number(toDisplay(x, this.ctx.units()).toFixed(3))} ${this.ctx.units()}`;
      if (n?.kind === 'vector' && n.unit === 'length') return String(Number(toDisplay(x, this.ctx.units()).toFixed(3)));
      if (n?.kind === 'number' && n.unit === 'angle') return `${Number(x.toFixed(1))}°`;
      return String(Number(x.toFixed(4)));
    };
    if (typeof v === 'number') return one(v);
    const list = v.map(one).join(', ');
    return n?.kind === 'vector' && n.unit === 'length' ? `${list} ${this.ctx.units()}` : list;
  }

  private nodeAt(key: string): FormNode | null {
    if (isPlaneField(key)) return planeNode(key, this.way ?? 'across');
    const find = (nodes: readonly FormNode[]): FormNode | null => {
      for (const n of nodes) {
        if (n.kind !== 'group' && n.kind !== 'forms' && pathKey(n.path) === key) return n;
        const inner = n.kind === 'group' ? find(n.children) : n.kind === 'forms' ? find(n.forms.map((f) => f.node)) : null;
        if (inner) return inner;
      }
      return null;
    };
    return find(this.nodes);
  }

  /** A choice of up to four as segmented buttons (§5.4); a click commits it. A choice is its number, its word and, when the word doesn't say it all, a tooltip. */
  private seg(key: string, at: number, choices: readonly (readonly [number, string, string?])[], pick: (j: number) => void): HTMLElement {
    const s = document.createElement('div');
    s.className = 'seg';
    s.dataset.path = key;
    for (const [j, word, tip] of choices) {
      const b = button(word, tip ?? word, { value: String(j) }, () => pick(j));
      this.light(b, j === at);
      s.append(b);
    }
    return s;
  }

  private light(b: HTMLElement, on: boolean): void {
    b.classList.toggle('on', on);
    b.setAttribute('aria-pressed', String(on));
  }

  /** Slice's plane (slice-rows.ts): set straight at a click or by a line across the view, its place and its angles typed, and which side goes. */
  private drawPlane(key: string, into: HTMLElement): void {
    const T = TEXT.toolPanel.handles;
    const p = this.values.get(key);
    if (!isPlane(p)) return;
    const way = (this.way = wayKept(p.normal, this.way));
    const straight = (i: number): void => {
      this.way = PLANE_WAYS[i]!;
      this.setPicked([key], this.offMiddle(planeStraight(p, i)), '');
    };
    into.append(this.row(T.plane, T.planeTip, key, this.seg(`${key}#way`, wayLit(p), WAY_BUTTONS.map(([word, tip], i) => [i, word, tip] as const), straight)));
    into.append(this.row('', '', `${key}#line`, this.lineButton()));
    for (const f of PLANE_FIELDS) {
      const n = planeNode(f, way);
      into.append(this.row(n.label, n.tip, f, this.num(n, f, false)));
    }
    const side = sliceSide(this.values);
    const take = (i: number): void => {
      this.values.set(SIDE_KEY, SIDES[i]);
      if (SIDES[i] === 'neither') this.values.set('opts.mode', 'split');
      else this.values.delete('opts.mode');
      this.render();
      this.schedule();
    };
    into.append(this.row(T.takeOff, T.takeOffTip, `${key}#side`, this.seg(`${key}#side`, SIDES.indexOf(side), SIDE_BUTTONS.map(([word, tip], i) => [i, word, tip] as const), take)));
  }

  /** Draw a line: the plane row waits for one across the view, or stops waiting. */
  private lineButton(): HTMLButtonElement {
    const b = button(TEXT.toolPanel.drawLine, TEXT.toolPanel.drawLineTip, { action: 'line' }, () => {
      this.lineWait = !this.lineWait;
      this.arm();
      this.render();
    });
    this.light(b, this.lineWait);
    return b;
  }

  /** More than four: a dropdown, with Default first for an optional field. */
  private select(key: string, at: number, choices: readonly (readonly [number, string])[], unset: boolean, pick: (j: number) => void): HTMLElement {
    const s = document.createElement('select');
    s.dataset.path = key;
    if (unset) s.append(new Option(TEXT.toolPanel.unset, '-1'));
    for (const [j, word] of choices) s.append(new Option(word, String(j)));
    s.value = String(at);
    s.addEventListener('change', () => pick(Number(s.value)));
    return s;
  }

  private check(key: string): HTMLElement {
    const box = document.createElement('input');
    box.type = 'checkbox';
    box.dataset.path = key;
    const v = this.values.get(key);
    box.checked = v !== undefined ? v === true : this.tool.op === 'cutPart' && key === 'opts.keepCutter' && defaultKeepCutter(this.values.get('opts.mode'));
    box.addEventListener('mousedown', (e) => e.preventDefault());
    box.addEventListener('change', () => this.set(key, box.checked));
    return box;
  }

  /** A slider paired with a numeric field so values can be scrubbed with the mouse without typing. */
  private sliderNum(n: Extract<FormNode, { kind: 'number' }>, key: string, refused: boolean, min: number, max: number, step: number, zeroClears = false): HTMLElement {
    const wrap = document.createElement('div');
    wrap.className = 'slider-num';
    const slider = document.createElement('input');
    slider.type = 'range';
    slider.min = String(min);
    slider.max = String(max);
    slider.step = String(step);
    slider.dataset.slider = key;
    slider.title = n.tip || n.label;
    slider.setAttribute('aria-label', n.label);
    const cur = this.read(key);
    const numVal = typeof cur === 'number' ? cur : 0;
    slider.value = String(Math.min(max, Math.max(min, numVal)));
    const numEl = this.num(n, key, refused);
    const input = numEl.querySelector<HTMLInputElement>('input');
    const applyVal = (raw: number): void => {
      if (this.bad?.key === key) this.bad = null;
      const v = zeroClears && raw <= 0 ? undefined : Math.round(raw * 1e4) / 1e4 + 0;
      if (v === undefined) this.values.delete(key);
      else this.values.set(key, v);
      if (input) input.value = v === undefined ? '' : this.shown(n, v);
      this.schedule();
    };
    slider.addEventListener('input', () => applyVal(Number(slider.value)));
    slider.addEventListener('change', () => {
      applyVal(Number(slider.value));
      this.render();
    });
    wrap.append(slider, numEl);
    return wrap;
  }

  /** Conform to surface's Projection direction: one-click Nearest, Down, Up, or Custom X/Y/Z fields. */
  private drawConformDirection(n: Extract<FormNode, { kind: 'vector' }>, key: string, where: string | null, into: HTMLElement): void {
    const T = TEXT.toolPanel.conformDirection;
    const v = this.values.get(key);
    const isDir = (x: unknown, a: number, b: number, c: number): boolean => isVec3(x) && x[0] === a && x[1] === b && x[2] === c;
    const preset = this.conformCustomDir ? 3 : v === undefined ? 0 : isDir(v, 0, 0, -1) ? 1 : isDir(v, 0, 0, 1) ? 2 : 3;
    const pick = (j: number): void => {
      this.conformCustomDir = j === 3;
      if (j === 0) this.set(key, undefined);
      else if (j === 1) this.set(key, [0, 0, -1]);
      else if (j === 2) this.set(key, [0, 0, 1]);
      else if (!isVec3(this.values.get(key))) this.set(key, [0, 0, -1]);
      this.render();
    };
    into.append(this.row(n.label, n.tip, `${key}#preset`, this.seg(`${key}#preset`, preset, [[0, T.nearest], [1, T.down], [2, T.up], [3, T.custom]], pick)));
    if (preset === 3) {
      const wrap = document.createElement('div');
      wrap.className = 'vec';
      AXES.forEach((a, i) => wrap.append(this.num({ ...n, kind: 'number', integer: false, path: [...n.path, i] }, `${key}.${i}`, inside(where ?? '', key), a)));
      into.append(this.row('', n.tip, key, wrap));
    }
  }

  /** Subdivide's Crease weight (0..1, default 1): slider and numeric field beside Sharp edges. */
  private drawCreaseWeight(into: HTMLElement): void {
    const T = TEXT.toolPanel;
    const key = CREASE_WEIGHT_KEY;
    const node: Extract<FormNode, { kind: 'number' }> = {
      kind: 'number', path: [key], label: T.creaseWeight, tip: T.creaseWeightTip, unit: null, integer: false, min: 0, max: 1, required: false,
    };
    const wrap = document.createElement('div');
    wrap.className = 'crease-weight';
    const slider = document.createElement('input');
    slider.type = 'range';
    slider.min = '0';
    slider.max = '1';
    slider.step = '0.05';
    slider.dataset.slider = key;
    slider.title = T.creaseWeightTip;
    slider.setAttribute('aria-label', T.creaseWeight);
    const cur = this.read(key);
    slider.value = String(typeof cur === 'number' ? cur : 1);
    const numEl = this.num(node, key, false);
    const input = numEl.querySelector<HTMLInputElement>('input');
    slider.addEventListener('input', () => {
      const w = Number(slider.value);
      if (this.bad?.key === key) this.bad = null;
      this.values.set(key, w);
      if (input) input.value = this.shown(node, w);
      this.schedule();
    });
    slider.addEventListener('change', () => {
      this.set(key, Number(slider.value));
      this.render();
    });
    wrap.append(slider, numEl);
    into.append(this.row(T.creaseWeight, T.creaseWeightTip, key, wrap));
    if (this.bad && inside(this.bad.key, key)) into.append(this.message(this.bad.text, 'problem'));
  }

  /**
   * A picked row: what is picked in words, Pick in view (for the kinds the selection fills; pressed while the row
   * follows it), and a clear button.
   */
  private picked(n: Extract<FormNode, { kind: 'picked' }>, key: string): HTMLElement {
    const wrap = document.createElement('div');
    wrap.className = 'picked';
    const words = document.createElement('span');
    words.className = 'words';
    const v = this.values.get(key);
    if (n.pick === 'axis') {
      // The world axes at a click, then the point the axis passes through (its own row folded into this one), and a
      // direction the gizmo's ring turned it to; its line moves the point.
      const axes = ['x', 'y', 'z'] as const;
      wrap.classList.add('axis');
      wrap.append(this.seg(`${key}#axis`, axes.indexOf(v as 'x'), axes.map((x, i) => [i, x.toUpperCase()] as const), (j) => this.axisTo(key, axes[j]!)));
      words.textContent = this.axisWords(key);
      words.title = words.textContent;
      wrap.append(words);
      if (isVec3(v)) {
        const along = document.createElement('span');
        along.className = 'words';
        along.textContent = TEXT.toolPanel.axisAlong(v.map((x) => String(Number(x.toFixed(2)) + 0)).join(', '));
        wrap.append(along);
      }
      return wrap;
    }
    if (this.tool.op === 'conformToSurface' && key === 'target' && !this.step.made) {
      const targets = this.conformTargets();
      const sel = document.createElement('select');
      sel.dataset.path = key;
      sel.append(new Option(TEXT.toolPanel.nothingPicked, ''));
      for (const t of targets) sel.append(new Option(t.label, String(t.id)));
      sel.value = typeof v === 'number' && targets.some((t) => t.id === v) ? String(v) : '';
      sel.addEventListener('change', () => {
        const id = sel.value === '' ? undefined : Number(sel.value);
        this.bothFollow = false;
        if (this.following === key) this.following = null;
        this.pickNotes.delete(key);
        const picked = targets.find((t) => t.id === id);
        this.setPicked(n.path, picked?.id, picked?.label ?? '');
      });
      wrap.append(sel);
      const on = this.following === key || this.bothFollow;
      const b = button(TEXT.toolPanel.pick, TEXT.toolPanel.pickTip, { action: 'pick' }, () => this.follow(n));
      b.classList.toggle('on', on);
      b.setAttribute('aria-pressed', String(on));
      wrap.append(b);
      return wrap;
    }
    words.textContent = n.pick === 'plane' && isPlane(v) ? this.planeWords(v) : (this.words.get(key) ?? (this.values.has(key) ? TEXT.toolPanel.notByHand : TEXT.toolPanel.nothingPicked));
    wrap.append(words);
    if (n.pick === 'plane') wrap.append(this.lineButton());
    // The step is made of what was picked: its rows say it, and take nothing else.
    if (this.step.made) return wrap;
    if (n.pick === 'bridgeEnd') {
      // A bridge end is taken from the pick once: the two ends are picked in turn, End B maybe on another part.
      wrap.append(button(TEXT.toolPanel.setFromPick, TEXT.toolPanel.setFromPickTip, { action: 'set' }, () => {
        this.fill(n);
        this.render();
        this.schedule();
      }));
    } else if (fromSelection(n.pick)) {
      const on = this.following === key || (this.bothFollow && (n.pick === 'cutter' || (n.pick === 'part' && (this.cutRows() !== null || this.pairRows() !== null))));
      const b = button(TEXT.toolPanel.pick, TEXT.toolPanel.pickTip, { action: 'pick' }, () => this.follow(n));
      b.classList.toggle('on', on);
      b.setAttribute('aria-pressed', String(on));
      wrap.append(b);
    }
    if (this.values.has(key) && n.pick !== 'plane') {
      wrap.append(button('', TEXT.toolPanel.clearTip, { action: 'clear' }, () => {
        if (this.following === key) this.following = null;
        this.pickNotes.delete(key);
        this.setPicked(n.path, undefined, '');
      }, 'x'));
    }
    return wrap;
  }

  /** Cut's cutter (§5.6): Part or Shape; a part is picked as any part row, a shape is a section, a frame and a depth. */
  private drawCutter(n: Picked, into: HTMLElement): void {
    const key = pathKey(n.path);
    const form = this.chosen.get(key) ?? 0;
    const T = TEXT.toolPanel;
    const pick = (j: number): void => {
      if (j === form) return;
      this.bad = null;
      this.cutFormChosen = true;
      this.cutWith(n, j);
      if (j === 0) this.fill(n, false);
      this.render();
      this.schedule();
    };
    into.append(this.row(n.label, n.tip, `${key}#form`, this.seg(`${key}#form`, form, [[0, T.cutter.part], [1, T.cutter.shape]], pick)));
    const box = document.createElement('div');
    box.className = 'form';
    if (form === 0) {
      box.append(this.row(T.cutter.part, '', key, this.picked(n, key)));
      const note = this.pickNotes.get(key);
      if (note) box.append(this.message(note, 'problem', 'pick'));
    } else {
      this.section(`${key}.profile`, box);
      const f = this.values.get(`${key}.frame`);
      const words = document.createElement('span');
      words.className = 'words';
      words.textContent = isFrame(f) ? this.pointWords((at) => at, f.origin) : T.nothingPicked;
      const wrap = document.createElement('div');
      wrap.className = 'picked';
      wrap.append(words);
      box.append(this.row(T.frame, '', `${key}.frame`, wrap));
      box.append(this.row(T.depth, '', `${key}.depth`, this.num(length(`${key}.depth`, T.depth), `${key}.depth`, false)));
    }
    into.append(box);
    if (this.bad && inside(this.bad.key, key)) into.append(this.message(this.bad.text, 'problem'));
  }

  /**
   * Plates' list: each plate's shape, where it sits, lift, sink, kind and chamfer, and Remove. While it is empty the
   * edit can't be made (Apply is off), and a note says to click the part.
   */
  private drawPlates(n: Picked, into: HTMLElement): void {
    const key = pathKey(n.path);
    const T = TEXT.toolPanel;
    const count = this.plateCount();
    const idle = this.tool.idle?.(this.values);
    if (idle) into.append(this.message(idle, 'note', 'idle'));
    for (let i = 0; i < count; i++) {
      const k = `${key}.${i}`;
      const plate = document.createElement('div');
      plate.className = 'plate';
      plate.dataset.plate = String(i);
      // Picked by a click on it in the view: highlighted, and focusable so it can hold the focus.
      plate.tabIndex = -1;
      if (i === this.currentPlate) {
        plate.classList.add('current');
        plate.setAttribute('aria-current', 'true');
      }
      const cap = document.createElement('div');
      cap.className = 'caption plate-head';
      const title = document.createElement('span');
      title.textContent = T.plate(i + 1);
      cap.append(title, button('', T.removeTip, { action: 'remove' }, () => this.removePlate(i), 'x'));
      plate.append(cap);
      this.section(`${k}.outline`, plate);
      const f = this.values.get(`${k}.frame`);
      const words = document.createElement('span');
      words.className = 'words';
      if (isFrame(f)) words.textContent = this.pointWords((at) => at, f.origin);
      plate.append(this.row(T.frame, '', `${k}.frame`, words));
      plate.append(this.row(T.lift, '', `${k}.lift`, this.num(length(`${k}.lift`, T.lift), `${k}.lift`, false)));
      plate.append(this.row(T.sink, '', `${k}.sink`, this.num(length(`${k}.sink`, T.sink, false), `${k}.sink`, false)));
      const block = this.values.get(`${k}.kind`) === 'block';
      const kinds = [[0, T.kinds.plate], [1, T.kinds.block]] as const;
      plate.append(this.row(T.kind, '', `${k}.kind`, this.seg(`${k}.kind`, block ? 1 : 0, kinds, (j) => {
        this.values.set(`${k}.kind`, j === 1 ? 'block' : 'plate');
        this.values.delete(`${k}.chamfer`);
        this.values.delete(`${k}.chamferDeg`);
        this.render();
        this.schedule();
      })));
      // A plate's walls lean at an angle; a block's top edge is cut back by a length.
      const ck = block ? `${k}.chamfer` : `${k}.chamferDeg`;
      const cn: Extract<FormNode, { kind: 'number' }> = block ? length(ck, T.chamfer, false, 0) : { ...length(ck, T.chamfer, false, 0), unit: 'angle', max: 90 };
      plate.append(this.row(T.chamfer, '', ck, this.num(cn, ck, false)));
      if (this.bad && inside(this.bad.key, k)) plate.append(this.message(this.bad.text, 'problem'));
      into.append(plate);
    }
  }

  /**
   * A section control as the loft's (§5.4): Ellipse or Rounded box, its width and height, and a rounded box's corner
   * radius. The values sit under `prefix` in the form the edit takes ('cutter.profile.ellipse.width').
   */
  private section(prefix: string, into: HTMLElement): void {
    const T = TEXT.toolPanel;
    const kind: SectionKind = this.values.has(`${prefix}.roundedRect.width`) ? 'roundedBox' : 'ellipse';
    const form = kind === 'ellipse' ? 'ellipse' : 'roundedRect';
    const pick = (j: number): void => {
      const to: SectionKind = j === 1 ? 'roundedBox' : 'ellipse';
      if (to === kind) return;
      if (inside(prefix, 'cutter')) this.cutFormChosen = true;
      const w = this.values.get(`${prefix}.${form}.width`) as number | undefined;
      const h = this.values.get(`${prefix}.${form}.height`) as number | undefined;
      for (const k of [...this.values.keys()]) if (inside(k, prefix)) this.values.delete(k);
      const made = sectionOf(to, w ?? 0, h ?? 0, niceFeet(Math.max(Math.min(w ?? 1, h ?? 1), 1e-3) / 10)) as Record<string, Record<string, number>>;
      for (const [f, fields] of Object.entries(made)) for (const [name, v] of Object.entries(fields)) if (v > 0) this.values.set(`${prefix}.${f}.${name}`, v);
      this.bad = null;
      this.render();
      this.schedule();
    };
    into.append(this.row(T.section[inside(prefix, 'cutter') ? 'cutter' : 'plate'], '', `${prefix}#shape`, this.seg(`${prefix}#shape`, kind === 'ellipse' ? 0 : 1, [[0, T.ellipse], [1, T.roundedBox]], pick)));
    const field = (name: string, label: string, min?: number): void => {
      const k = `${prefix}.${form}.${name}`;
      into.append(this.row(label, '', k, this.num(length(k, label, true, min), k, false)));
    };
    field('width', T.width);
    field('height', T.height);
    if (kind === 'roundedBox') field('radius', T.radius, 0);
  }
  /** A point in words in the panel's units, as `say` puts it: 'Through 0, 2.5, 1 m', or bare '0, 2.5, 1 m'. */
  /** A point in words in the panel's units, as `say` puts it: 'At 0, 2.5, 1 m'. */
  private pointWords(say: (point: string) => string, p: readonly number[]): string {
    const u = this.ctx.units();
    return say(`${p.map((x) => String(Number(toDisplay(x, u).toFixed(2)) + 0)).join(', ')} ${u}`);
  }

  /** A value as a number field shows it: lengths in the shown unit (2 decimals in metres, 3 in feet), angles 1 decimal, counts none. */
  private shown(n: Extract<FormNode, { kind: 'number' }>, v: number): string {
    const u = this.ctx.units();
    if (n.unit === 'length') return formatLength(v, u, u === 'm' ? 2 : 3).replace(/\s*[a-z]+$/i, '');
    if (n.unit === 'angle') return v.toFixed(1);
    return n.integer ? String(v) : String(Number(v.toFixed(4)));
  }

  /** A typed value as the edit takes it (feet, degrees, a count), or the field's own limit in words. */
  private parse(n: Extract<FormNode, { kind: 'number' }>, typed: string): { value: number | undefined } | { problem: string } {
    const t = typed.trim();
    if (t === '') return { value: undefined };
    const v = n.unit === 'length' ? parseLength(t, this.ctx.units()) : Number(t.replace(/\s*°$/, ''));
    if (v === null || !Number.isFinite(v)) return { problem: n.unit === 'length' ? TEXT.units.notALength(typed) : TEXT.toolPanel.notANumber(typed) };
    if (n.integer && !Number.isInteger(v)) return { problem: TEXT.toolPanel.whole };
    const limit = (x: number): string => (n.unit === 'length' ? formatLength(x, this.ctx.units()) : n.unit === 'angle' ? `${x}°` : String(x));
    if (n.min !== undefined && v < n.min) return { problem: TEXT.toolPanel.atLeast(limit(n.min)) };
    if (n.max !== undefined && v > n.max) return { problem: TEXT.toolPanel.atMost(limit(n.max)) };
    return { value: v };
  }

  /**
   * A number field (§5.3) with its unit, or one axis of a vector (`axis`); Enter or leaving it commits, Esc puts the
   * shown value back. `refused`: the refusal names it, so its border says so.
   */
  private num(n: Extract<FormNode, { kind: 'number' }>, key: string, refused: boolean, axis?: 'x' | 'y' | 'z'): HTMLElement {
    const wrap = document.createElement('label');
    wrap.className = 'num';
    if (axis) {
      const ax = document.createElement('span');
      ax.className = `ax ax-${axis}`;
      ax.textContent = axis.toUpperCase();
      wrap.append(ax);
    }
    const input = document.createElement('input');
    input.type = 'text';
    input.dataset.path = key;
    input.spellcheck = false;
    input.placeholder = TEXT.toolPanel.unset;
    // A vector's axis reads its place in the list; the list starts at 0, 0, 0.
    const vecKey = axis ? key.slice(0, key.lastIndexOf('.')) : null;
    const read = (): number | undefined => {
      const v = vecKey ? (this.values.get(vecKey) as number[] | undefined)?.[AXES.indexOf(axis!)] : this.read(key);
      return typeof v === 'number' ? v : undefined;
    };
    const now = read();
    const text = now === undefined ? '' : this.shown(n, now);
    const bad = this.bad?.key === key ? this.bad : null;
    input.value = bad ? bad.typed : text;
    if (now !== undefined) input.title = String(n.unit === 'length' ? toDisplay(now, this.ctx.units()) : now);
    if (bad || refused) {
      input.classList.add('bad');
      input.setAttribute('aria-invalid', 'true');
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
        input.value = text;
        if (this.bad?.key === key) {
          this.bad = null;
          this.render();
          this.schedule();
        }
        input.blur();
      }
    });
    const shownText = input.value;
    /** Commits the typed text: Enter, leaving the field, or Apply. False when it was committed already. */
    const commit = (): boolean => {
      if (done) return false;
      done = true;
      const r = this.parse(n, input.value);
      if ('problem' in r) {
        this.bad = { key, text: r.problem, typed: input.value };
        this.schedule();
      } else {
        if (this.bad?.key === key) this.bad = null;
        if (vecKey) {
          const list = [...((this.values.get(vecKey) as number[] | undefined) ?? [0, 0, 0])];
          list[AXES.indexOf(axis!)] = r.value ?? 0;
          this.set(vecKey, list);
        } else this.set(key, r.value);
      }
      // Drawn once the focus has moved on (a Tab's change comes before its focus), so the next field keeps it.
      setTimeout(() => this.render(), 0);
      return true;
    };
    input.addEventListener('change', () => void commit());
    this.commits.set(input, () => input.value !== shownText && commit());
    wrap.append(input);
    const unit = n.unit === 'length' ? this.ctx.units() : n.unit === 'angle' ? '°' : null;
    if (unit) {
      const un = document.createElement('span');
      un.className = 'unit';
      un.textContent = unit;
      wrap.append(un);
    }
    return wrap;
  }

  // ---------------------------------------------------------------- the footer

  private foot(): HTMLElement {
    const foot = document.createElement('div');
    foot.className = 'tool-foot-wrap';
    this.fillFoot(foot);
    return foot;
  }

  /** The footer alone, drawn again as the preview's state changes. */
  private renderFoot(): void {
    const foot = this.element.querySelector<HTMLElement>('.tool-foot-wrap');
    if (foot) this.fillFoot(foot);
  }

  private fillFoot(wrap: HTMLElement): void {
    wrap.replaceChildren();
    // The part has live symmetry on and this edit isn't one it follows: said, so the half left alone reads as meant.
    if (notMirrored(this.tool.op, this.targets(), this.ctx.session.host.companion.symmetry)) {
      wrap.append(this.message(TEXT.toolPanel.notMirrored, 'note', 'not-mirrored'));
    }
    const foot = document.createElement('div');
    foot.className = 'tool-foot';
    if (this.step.made) {
      const T = TEXT.toolPanel.handles;
      foot.append(button(T.done, T.doneTip, { action: 'cancel' }, () => this.done()));
      return wrap.append(foot);
    }
    const state = document.createElement('span');
    state.className = 'state';
    state.dataset.role = 'state';
    const run = this.run;
    const a = run.answer;
    const at = run.foot;
    if (at === 'updating') state.textContent = TEXT.toolPanel.updating;
    else if (at === 'preview' && a?.ok) {
      const now = budgetOf(this.ctx.session.host.checks)?.triangles;
      const change = now === undefined ? '' : `${a.triangles >= now ? '+' : ''}${grouped(a.triangles - now)}`;
      state.textContent = TEXT.toolPanel.preview(grouped(a.triangles), change);
    } else if (at === 'failed') state.textContent = TEXT.toolPanel.previewFailed;
    else if (at === 'none') state.textContent = TEXT.toolPanel.noPreview;
    const cancel = button(TEXT.toolPanel.cancel, TEXT.toolPanel.cancelTip, { action: 'cancel' }, () => this.done());
    const can = run.canApply || this.held();
    const apply = button(TEXT.toolPanel.apply, can ? TEXT.toolPanel.applyTip : TEXT.toolPanel.applyWait, { action: 'apply' }, () => void this.apply());
    apply.className = 'primary';
    apply.disabled = !can;
    foot.append(state, cancel, apply);
    wrap.append(foot);
  }
}

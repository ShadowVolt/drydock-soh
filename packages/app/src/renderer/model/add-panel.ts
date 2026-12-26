// SPDX-License-Identifier: MIT
// The adjust-last panel of Add › a shape or Kit Piece…, in the right panel's tool slot (as Blender's Adjust Last
// Operation): the new part is one undo step, and each committed row change makes that step again in place
// (DocumentHost.amend), so one undo still takes the part away. AddRun is the panel's run without the DOM: it sends one
// request at a time, keeps the version its own last reply gave (never one from another host: a worker restart swaps the
// host, and the slot closes the panel on the swap), and closes the panel on any other step (the user's, Claude's, an
// undo or redo): the host's lastStepVersion, as each step event leaves it, differs from the version it kept. A reference
// rename (a save that stored pictures under new names) and a cursor move leave lastStepVersion, so the panel stays open.
// Its own request's step event may come before the reply does (pre-flight F2), so step events are ignored while a
// request is out, and compared once the reply is in. AddPanel draws the rows.
//
// Prior art: Blender's Adjust Last Operation panel (the operator redone with new values, one undo step), and its Add ›
// Mesh operators' options (size, sides, alignment).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { Units } from '../../shared/ipc';
import { parseLength } from '../units';
import { bareMessage, type WorkspaceContext } from '../workspaces';
import { ADD_ROWS, addDefaults, addEdit, kitPlacement, lengthRefusal, panelLength, type AddKind, type AddOptions } from './add-shapes';
import type { PropValues } from '../props/prop-panel';

/** What a run needs of the window's DocumentHost. */
export interface RunHost {
  readonly lastVersion: number | null;
  readonly lastStepVersion: number | null;
  readonly companion: api.Companion;
  edit(label: string, edits: readonly api.Edit[], o?: { companion?: api.CompanionEdit }): Promise<api.ChangeEvent | null>;
  amend(version: number, label: string, edits: readonly api.Edit[], o?: { companion?: api.CompanionEdit }): Promise<api.ChangeEvent | null | 'stale'>;
  onChange(fn: (e: api.ChangeEvent, by: 'user' | 'claude') => void): () => void;
}

/** What a run tells its panel. */
export interface RunCalls {
  /** The run closed: another step came, or its host is gone. Called once. */
  closed(): void;
  /** A step was made or amended: the change (the panel selects the new part). */
  took(change: api.ChangeEvent): void;
  /** The part was built with `values`: the first add, then each amend core took (Repeat Last adds again with them). */
  built?(values: Readonly<Record<string, unknown>>): void;
}

type Values = Readonly<Record<string, unknown>>;

/** What a run makes and how its rows change its values (door-panel.ts's run is one too). */
export interface RunSpec<V extends Values> {
  label(v: V): string;
  /** The edits the values make, wrapped as hand edits are (api.handEdits); throws core's SohError for values it refuses. */
  edits(v: V): readonly api.Edit[];
  /**
   * The companion edit the values make, in the same step as the edits (DocumentHost.edit's `companion`); with no edits,
   * the step is this edit alone, under `label` (Make Prop's panel). Left out: none.
   */
  companion?(v: V): api.CompanionEdit;
  /** The values after `key` is set to `value` (a field that follows another); left out, only `key` changes. */
  adjust?(v: V, key: string, value: unknown): V;
  /** The run's own refusal of `v` after row `key` changed, said in a unit (lengths in the window's), or null; core checks the rest. */
  check?(v: V, key: string): ((u: Units) => string) | null;
  /** Core's words as the panel says them (the door panel names a side as its rows do); left out, as core gave them. */
  words?(text: string): string;
}

/** How a run starts. */
export interface RunOptions {
  /**
   * No step until a row changes (Door › Edit Motion): start() makes none and follows the steps at once, so any step
   * before the first change closes the run; the first change makes the step, later ones amend it. The rows answer
   * from the start.
   */
  lazy?: boolean;
}

/** A refusal under row `key`: what it says in the window's unit. */
export type Refusal = { readonly key: string; say(u: Units): string };

/** Core's words as a refusal, as `words` says them: the same in either unit. */
const coreRefusal = (key: string, err: unknown, words: (text: string) => string = (t) => t): Refusal => {
  const text = words(refusalWords(err));
  return { key, say: () => text };
};

/** Core's words for a refusal, without the call or edit that names it ("shapeBody (capsule): ", "edit 1 (placeKit): "). */
function refusalWords(err: unknown): string {
  const text = err instanceof Error ? err.message : String(err);
  return bareMessage(text.replace(/^shapeBody(?: \([A-Za-z]+\))?: /, ''));
}

const isRefusal = (err: unknown): boolean => err instanceof Error && err.name === 'SohError';

export class AddRun<V extends Values> {
  /** True once the first add made its step (a lazy run: from the start), until the run closes. */
  open = false;
  /** The refusal of the last change, under the row it names (the run's own for lengths, else core's); null when the last change built. */
  refusal: Refusal | null = null;
  /** The values the rows show: the part as built, or the change being sent. */
  values: V;
  /** The version this run's own last reply gave: what its next amend is asked at. */
  private version: number | null = null;
  /** The values the part was built with last. */
  private built: V;
  /** A request is out: step events are ignored until its reply (F2). */
  private busy = false;
  /** The latest change waiting for the request out to finish. */
  private wanted: { key: string; values: V; edits: readonly api.Edit[] } | null = null;
  private flight: Promise<void> | null = null;
  private off: () => void = () => undefined;
  private ended = false;
  private readonly lazy: boolean;
  /** A lazy run: the host's lastStepVersion when it started, which any other step moves on; undefined before start(). */
  private startStep: number | null | undefined = undefined;

  constructor(
    private readonly host: RunHost,
    private readonly spec: RunSpec<V>,
    values: V,
    private readonly calls: RunCalls,
    o: RunOptions = {},
  ) {
    this.values = values;
    this.built = values;
    this.lazy = o.lazy === true;
    this.open = this.lazy;
  }

  /**
   * A kit piece's run: `library`'s pieces (api.kitPieces), the first (or `values`' piece, while the library has it)
   * placed with its bottom center on `at`.
   */
  static kit(host: RunHost, library: api.Design, at: api.Vec3, calls: RunCalls, values?: KitValues): KitRun {
    return new KitRun(host, library, at, calls, values);
  }

  /**
   * Makes the first add, one undo step. True when it made one; false when it changed nothing (no panel then). Rejects
   * with core's refusal, making no panel.
   */
  async start(): Promise<boolean> {
    if (this.lazy) {
      if (this.ended || this.startStep !== undefined) return false;
      this.startStep = this.host.lastStepVersion;
      this.follow();
      return true;
    }
    if (this.open || this.ended) return false;
    const edits = this.spec.edits(this.values);
    const companion = this.companionOf(this.values);
    this.busy = true;
    let change: api.ChangeEvent | null;
    try {
      change = await this.host.edit(this.spec.label(this.values), edits, companion);
    } finally {
      this.busy = false;
    }
    if (change === null || this.ended) return false;
    this.calls.built?.(this.values);
    this.version = this.host.lastVersion;
    this.open = true;
    this.follow();
    this.calls.took(change);
    this.afterReply();
    return this.open;
  }

  /** The companion edit `v` makes, as the host's `edit` and `amend` take it; undefined when the run makes none. */
  private companionOf(v: V): { companion: api.CompanionEdit } | undefined {
    return this.spec.companion ? { companion: this.spec.companion(v) } : undefined;
  }

  /** Closes the run on any step but its own: the history moved past the step it keeps (a lazy run's, the start). */
  private follow(): void {
    this.off = this.host.onChange(() => {
      if (!this.busy && this.open && this.host.lastStepVersion !== this.kept()) this.close();
    });
  }

  /** The step version the run expects the history at: its own step's, or before it has one, where a lazy run started. */
  private kept(): number | null {
    return this.version ?? this.startStep ?? null;
  }

  /**
   * Sets row `key` to `value` and amends the step with the new values. A value core refuses while the faces are built
   * shows under the row, nothing is sent, and the rows go back to the part as built. Changes made while a request is
   * out go in one request after it, with the latest values. Resolves once every request is answered.
   */
  set(key: string, value: unknown): Promise<void> {
    if (!this.open) return Promise.resolve();
    const next = this.spec.adjust ? this.spec.adjust(this.values, key, value) : ({ ...this.values, [key]: value } as V);
    const own = this.spec.check?.(next, key) ?? null;
    if (own !== null) {
      this.refusal = { key, say: own };
      this.values = this.built;
      return this.flight ?? Promise.resolve();
    }
    let edits: readonly api.Edit[];
    try {
      edits = this.spec.edits(next);
    } catch (err) {
      if (!isRefusal(err)) console.error('an add could not be built', err);
      this.refusal = coreRefusal(key, err, this.spec.words);
      this.values = this.built;
      return this.flight ?? Promise.resolve();
    }
    this.refusal = null;
    this.values = next;
    this.wanted = { key, values: next, edits };
    return this.pump();
  }

  /** Stops following the host; tells the panel once. */
  close(): void {
    if (this.ended) return;
    this.ended = true;
    this.open = false;
    this.wanted = null;
    this.off();
    this.calls.closed();
  }

  /** Sends the waiting change, one request at a time, until none waits. */
  private pump(): Promise<void> {
    if (this.flight) return this.flight;
    this.flight = (async () => {
      while (this.wanted && this.open) {
        const w = this.wanted;
        this.wanted = null;
        await this.send(w);
      }
    })().finally(() => {
      this.flight = null;
    });
    return this.flight;
  }

  private async send(w: { key: string; values: V; edits: readonly api.Edit[] }): Promise<void> {
    this.busy = true;
    let r: api.ChangeEvent | null | 'stale';
    try {
      // A lazy run's first change makes its step; every later one amends it.
      const companion = this.companionOf(w.values);
      r = this.version === null ? await this.host.edit(this.spec.label(w.values), w.edits, companion) : await this.host.amend(this.version, this.spec.label(w.values), w.edits, companion);
    } catch (err) {
      this.busy = false;
      if (isRefusal(err)) {
        this.refusal = coreRefusal(w.key, err, this.spec.words);
        if (this.wanted === null) this.values = this.built;
        this.afterReply();
        return;
      }
      // The host is gone (its worker restarted, or the design closed): its version means nothing to another host.
      console.warn('the adjust-last panel closed: its design is gone', err);
      this.close();
      return;
    }
    this.busy = false;
    if (r === 'stale') return this.close();
    this.built = w.values;
    this.calls.built?.(w.values);
    if (r !== null) {
      this.version = this.host.lastVersion;
      this.calls.took(r);
    }
    this.afterReply();
  }

  /** A step that came while the request was out, after it: the history moved past the panel's step (or a lazy run's start). */
  private afterReply(): void {
    const s = this.host.lastStepVersion;
    if (!this.open) return;
    if (this.version !== null) {
      if (s !== null && s > this.version) this.close();
    } else if (this.lazy && s !== this.kept()) this.close();
  }
}

/** A kit piece's values: the piece by its group name in the library, and the group its parts go in here. */
export type KitValues = { readonly piece: string; readonly group: string };

/** What a kit's library holds of the game's textures (api.gameTexturesOf its file), kept beside the design read from it. */
export const kitGame = new WeakMap<api.Design, string>();

/** Add › Kit Piece…'s run: the library's pieces, the first placed at once; a new piece takes its own name as the group while the group was the old one's. */
export class KitRun extends AddRun<KitValues> {
  readonly pieces: readonly api.KitPiece[];

  constructor(host: RunHost, library: api.Design, at: api.Vec3, calls: RunCalls, values?: KitValues) {
    const pieces = api.kitPieces(library);
    const first = pieces[0]?.name ?? '';
    const start = values && pieces.some((p) => p.name === values.piece) ? values : { piece: first, group: first };
    super(
      host,
      {
        label: () => TEXT.add.label(TEXT.add.kitPiece),
        edits: (v) => {
          const piece = pieces.find((p) => p.name === v.piece) ?? pieces[0]!;
          return api.handEdits([api.placeKit(library, [kitPlacement(piece, v.group, at)], kitGame.get(library))], host.companion);
        },
        adjust: (v, key, value) => {
          if (key === 'piece') return { piece: String(value), group: v.group === v.piece ? String(value) : v.group };
          return { ...v, [key]: String(value) };
        },
      },
      start,
      calls,
    );
    this.pieces = pieces;
  }
}

/**
 * A shape's run: `values` (its kind's defaults unless given), centered on `at` (the 3D cursor when it opened), named
 * "Add <shape>". `remember`: the part type Shift+A's "as Mesh" tick holds that the design doesn't yet; the step that
 * adds the shape writes it to the companion too (setNewPartType), so one undo takes the shape and the choice back.
 */
export function shapeRun(host: RunHost, kind: AddKind, at: api.Vec3, calls: RunCalls, values: AddOptions = addDefaults(kind), remember: api.NewPartType | null = null): AddRun<AddOptions & Values> {
  return new AddRun<AddOptions & Values>(
    host,
    {
      label: () => TEXT.add.label(TEXT.add[kind]),
      edits: (v) => api.handEdits([addEdit(kind, v, at)], host.companion),
      check: (v, key) => lengthRefusal(kind, v, key),
      ...(remember === null ? {} : { companion: () => api.setNewPartType(remember) }),
    },
    values as AddOptions & Values,
    calls,
  );
}

/**
 * The values each Add built last in this window, which Edit › Repeat Last adds again with, as Blender reruns an
 * operator with its last-used properties: each shape's, the last kit piece with its library, and the last prop's values
 * (Add › Prop reads the project's library again, so the prop comes as the library has it now). An Add from the menu
 * still starts from the defaults.
 */
export class AddMemory {
  private readonly shapes = new Map<AddKind, AddOptions>();
  private last: { library: api.Design; values: KitValues } | null = null;
  private lastProp: PropValues | null = null;

  keepShape(kind: AddKind, values: AddOptions): void {
    this.shapes.set(kind, values);
  }

  keepKit(library: api.Design, values: KitValues): void {
    this.last = { library, values };
  }

  /** The values `kind` built last, or its defaults (as `type` and `look`, what the next shape is added as) before any. */
  shape(kind: AddKind, type: 'Hull' | 'Mesh' = 'Hull', look?: AddOptions['look']): AddOptions {
    return this.shapes.get(kind) ?? addDefaults(kind, type, look);
  }

  /** The last kit piece placed and its library, or null before any. */
  kit(): { library: api.Design; values: KitValues } | null {
    return this.last;
  }

  /** The core that read the kit's library is gone: the next Repeat Last asks for the library again. */
  forgetKit(): void {
    this.last = null;
  }

  keepProp(values: PropValues): void {
    this.lastProp = values;
  }

  /** The last prop's values (Add › Prop: the prop's key, Linked or Appended, its room groups), or null before any. */
  prop(): PropValues | null {
    return this.lastProp;
  }
}

// ------------------------------------------------------------------ the DOM

/** One row of the panel: its value's key, its words, and the control it has. */
export type PanelRow =
  | { key: string; label: string; tip: string; kind: 'length' | 'count' | 'vector' | 'text' }
  /** A whole number, or null for a round shape: an empty field, which says Round. */
  | { key: string; label: string; tip: string; kind: 'sides' }
  | { key: string; label: string; tip: string; kind: 'choice' | 'select'; options: readonly (readonly [string, string])[] }
  /** A line in place of a control: what the value is, set elsewhere (a hull door's access). */
  | { key: string; label: string; tip: string; kind: 'line'; text: string };

/** What a panel other than Add's gives AddPanel (door-panel.ts). */
export interface PanelOptions {
  /** Stands under the title, over the rows, whatever they show. */
  above?: HTMLElement;
  /** The value row `key` shows, when it isn't the run's own value of that name. */
  valueOf?(key: string): unknown;
  /** Every control drawn grayed and taking no input (the door panel while it reads the opening). */
  disabled?: boolean;
  /** The panel's data-panel name; 'add' when left out. */
  panel?: string;
  /** Optional Convert to Loft action shown below the rows (shape Add panels). */
  onConvertToLoft?: () => void;
}

const AXIS_OPTIONS = [['x', TEXT.add.axes.x], ['y', TEXT.add.axes.y], ['z', TEXT.add.axes.z]] as const;

/** A shape kind's rows, in ADD_ROWS' order. */
export function shapeRows(kind: AddKind): PanelRow[] {
  const A = TEXT.add;
  return ADD_ROWS[kind].map((key): PanelRow => {
    switch (key) {
      case 'sizeFt':
        return { key, label: A.size, tip: A.sizeTip, kind: 'vector' };
      case 'radiusFt':
        return { key, label: A.radius, tip: A.radiusTip, kind: 'length' };
      case 'heightFt':
        return { key, label: A.height, tip: A.heightTip, kind: 'length' };
      case 'ringRadiusFt':
        return { key, label: A.ringRadius, tip: A.ringRadiusTip, kind: 'length' };
      case 'tubeRadiusFt':
        return { key, label: A.tubeRadius, tip: A.tubeRadiusTip, kind: 'length' };
      case 'sides':
        return { key, label: A.sides, tip: A.sidesTip, kind: 'sides' };
      case 'axis':
        return { key, label: A.axis, tip: A.axisTip, kind: 'choice', options: AXIS_OPTIONS };
      case 'slope':
        return { key, label: A.slope, tip: A.slopeTip, kind: 'choice', options: (['x+', 'x-', 'y+', 'y-'] as const).map((s) => [s, A.slopes[s]] as const) };
      case 'type':
        return { key, label: A.type, tip: A.typeTip, kind: 'choice', options: [['Hull', A.hull], ['Mesh', A.mesh]] };
      case 'look':
        return { key, label: A.look, tip: A.lookTip, kind: 'choice', options: [['plain', A.looks.plain], ['texture', A.looks.texture]] };
    }
  });
}

/** The kit piece's rows: the piece, from the library's, and its group. */
export function kitRows(pieces: readonly api.KitPiece[]): PanelRow[] {
  return [
    { key: 'piece', label: TEXT.add.piece, tip: TEXT.add.pieceTip, kind: 'select', options: pieces.map((p) => [p.name, p.name] as const) },
    { key: 'group', label: TEXT.add.group, tip: TEXT.add.groupTip, kind: 'text' },
  ];
}

/** A button that never takes the focus, so the keys stay with the view. */
function segButton(word: string, on: boolean, click: () => void): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.textContent = word;
  b.classList.toggle('on', on);
  b.setAttribute('aria-pressed', String(on));
  b.addEventListener('mousedown', (e) => e.preventDefault());
  b.addEventListener('click', click);
  return b;
}

/**
 * The panel in the tool slot: the shape's name as its title, then a row for each option (look brief §5.2-5.4: number
 * fields with their unit, segmented choices, a dropdown). Enter or leaving a field commits it, Esc puts the shown value
 * back; a typed value that isn't a length or a whole number is said under its row and not sent; core's refusal of a
 * value is said under its row (a length in the window's unit, anything else in core's words), and the part stays as
 * last built.
 */
export class AddPanel {
  readonly element: HTMLElement;
  /** A typed value that couldn't be read: its field, its row, what was typed and why; said under the row until the next commit. */
  private bad: { path: string; key: string; text: string; typed: string } | null = null;

  constructor(
    private readonly ctx: Pick<WorkspaceContext, 'units'>,
    private readonly run: AddRun<Values>,
    private readonly title: string,
    /** The rows, or what gives them at each redraw (rows that follow a choice: the door panel's Motion). */
    private readonly rows: readonly PanelRow[] | (() => readonly PanelRow[]),
    private readonly o: PanelOptions = {},
  ) {
    this.element = document.createElement('div');
    // The hull tools' panel id: one tool is in the slot at a time, and the look brief's rows are styled by it.
    this.element.id = 'tool-panel';
    this.element.dataset.panel = o.panel ?? 'add';
    this.render();
  }

  dispose(): void {
    this.run.close();
    this.element.remove();
  }

  /** Draws the rows again: what they show changed outside them (a step's notes, a check result). */
  refresh(): void {
    this.render();
  }

  /** Puts the cursor in row `key`'s field with what it holds picked, so that typing replaces it. For a panel in the slot. */
  focus(key: string): void {
    const input = this.element.querySelector<HTMLInputElement>(`input[data-path="${CSS.escape(key)}"]`);
    input?.focus();
    input?.select();
  }

  private commit(key: string, value: unknown): void {
    this.bad = null;
    void this.run.set(key, value).then(
      () => this.render(),
      () => this.render(),
    );
    // Drawn once the focus has moved on (a Tab's change comes before its focus), so the next field keeps it.
    setTimeout(() => this.render(), 0);
  }

  /** A typed value that can't be read: said under its row, and not sent. */
  private reject(path: string, key: string, typed: string, text: string): void {
    this.bad = { path, key, typed, text };
    // Drawn once the focus has moved on (a Tab's change comes before its focus), so the next field keeps it.
    setTimeout(() => this.render(), 0);
  }

  private render(): void {
    const el = this.element;
    // A field being typed in keeps its focus, text and caret through the redraw.
    const f = document.activeElement;
    const keep = f instanceof HTMLInputElement && el.contains(f) ? { path: f.dataset.path, value: f.value, start: f.selectionStart, end: f.selectionEnd } : null;
    el.replaceChildren();
    const title = document.createElement('div');
    title.className = 'tool-title';
    title.textContent = this.title;
    el.append(title);
    if (this.o.above) el.append(this.o.above);
    for (const r of typeof this.rows === 'function' ? this.rows() : this.rows) {
      el.append(this.row(r));
      const said = this.bad?.key === r.key ? this.bad.text : this.run.refusal?.key === r.key ? this.run.refusal.say(this.ctx.units()) : null;
      if (said !== null) {
        const p = document.createElement('p');
        p.className = 'msg problem';
        p.dataset.role = 'refusal';
        p.textContent = said;
        el.append(p);
      }
    }
    if (keep?.path !== undefined) {
      const again = el.querySelector<HTMLInputElement>(`input[data-path="${CSS.escape(keep.path)}"]`);
      if (again) {
        again.focus();
        again.value = keep.value;
        again.setSelectionRange(keep.start, keep.end);
      }
    }
    if (this.o.onConvertToLoft) {
      const foot = document.createElement('div');
      foot.className = 'prop';
      const convert = document.createElement('button');
      convert.type = 'button';
      convert.textContent = TEXT.add.convertToLoft;
      convert.title = TEXT.add.convertToLoftTip;
      convert.dataset.convertToLoft = '';
      convert.addEventListener('mousedown', (e) => e.preventDefault());
      convert.addEventListener('click', () => this.o.onConvertToLoft?.());
      foot.append(document.createElement('span'), convert);
      el.append(foot);
    }
  }

  private row(r: PanelRow): HTMLElement {
    const box = document.createElement('div');
    box.className = 'prop';
    box.dataset.path = r.key;
    const name = document.createElement('label');
    name.className = 'name';
    name.textContent = r.label;
    name.title = r.tip;
    const control = this.control(r);
    if (this.o.disabled) {
      for (const c of [control, ...control.querySelectorAll('input, select, button')]) if ('disabled' in c) (c as HTMLInputElement).disabled = true;
    }
    box.append(name, control);
    return box;
  }

  private control(r: PanelRow): HTMLElement {
    // The options' own valueOf only: every object inherits Object.prototype.valueOf, which would hand back the options.
    const v = Object.hasOwn(this.o, 'valueOf') && this.o.valueOf ? this.o.valueOf(r.key) : this.run.values[r.key];
    switch (r.kind) {
      case 'line': {
        const line = document.createElement('span');
        line.className = 'line';
        line.dataset.path = r.key;
        line.setAttribute('aria-disabled', 'true');
        line.textContent = r.text;
        line.title = r.tip;
        return line;
      }
      case 'choice': {
        const seg = document.createElement('div');
        seg.className = 'seg';
        seg.dataset.path = r.key;
        for (const [value, word] of r.options) seg.append(segButton(word, v === value, () => v !== value && this.commit(r.key, value)));
        return seg;
      }
      case 'select': {
        const s = document.createElement('select');
        s.dataset.path = r.key;
        for (const [value, word] of r.options) s.append(new Option(word, value));
        s.value = String(v);
        s.addEventListener('change', () => this.commit(r.key, s.value));
        return s;
      }
      case 'vector': {
        const wrap = document.createElement('div');
        wrap.className = 'vec';
        const list = v as readonly number[];
        (['x', 'y', 'z'] as const).forEach((a, i) =>
          wrap.append(this.field(`${r.key}.${i}`, list[i]!, 'length', a, (x) => this.commit(r.key, list.map((y, j) => (j === i ? x : y))))),
        );
        return wrap;
      }
      case 'text':
        return this.field(r.key, String(v), 'text', undefined, (x) => this.commit(r.key, x));
      case 'sides': {
        // Empty is round, and so is the word itself; the core says why a number can't be.
        return this.field(r.key, v === null ? '' : String(v), 'text', undefined, (x) => {
          const t = x.trim();
          if (t === '' || t.toLowerCase() === TEXT.add.round.toLowerCase()) return this.commit(r.key, null);
          const n = Number(t);
          if (Number.isInteger(n)) return this.commit(r.key, n);
          this.reject(r.key, r.key, x, Number.isFinite(n) ? TEXT.toolPanel.whole : TEXT.toolPanel.notANumber(x));
        }, TEXT.add.round);
      }
      default:
        return this.field(r.key, v as number, r.kind, undefined, (x) => this.commit(r.key, x));
    }
  }

  /** A field (§5.3): Enter or leaving it commits what was typed, Esc puts the shown value back. `empty`: what it says with nothing in it. */
  private field<T extends number | string>(path: string, now: T, kind: 'length' | 'count' | 'text', axis: 'x' | 'y' | 'z' | undefined, commit: (v: T) => void, empty = ''): HTMLElement {
    const u = this.ctx.units();
    const wrap = document.createElement('label');
    wrap.className = 'num';
    if (axis) {
      const ax = document.createElement('span');
      ax.className = `ax ax-${axis}`;
      ax.textContent = TEXT.add.axes[axis];
      wrap.append(ax);
    }
    const input = document.createElement('input');
    input.type = 'text';
    input.spellcheck = false;
    input.dataset.path = path;
    if (empty) input.placeholder = empty;
    const shown = kind === 'length' ? panelLength(now as number, u).replace(/\s*[a-z]+$/i, '') : String(now);
    const bad = this.bad?.path === path ? this.bad : null;
    input.value = bad ? bad.typed : shown;
    if (bad) {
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
        input.value = shown;
        input.blur();
      }
    });
    input.addEventListener('change', () => {
      if (done) return;
      done = true;
      const typed = input.value;
      if (kind === 'text') return commit(typed as T);
      const t = typed.trim();
      const read = kind === 'length' ? parseLength(t, u) : Number(t);
      const key = path.split('.')[0]!;
      const problem =
        read === null || t === '' || !Number.isFinite(read)
          ? kind === 'length'
            ? TEXT.units.notALength(typed)
            : TEXT.toolPanel.notANumber(typed)
          : kind === 'count' && !Number.isInteger(read)
            ? TEXT.toolPanel.whole
            : null;
      if (problem === null) return commit(read as T);
      this.reject(path, key, typed, problem);
    });
    wrap.append(input);
    if (kind === 'length') {
      const unit = document.createElement('span');
      unit.className = 'unit';
      unit.textContent = u;
      wrap.append(unit);
    }
    return wrap;
  }
}

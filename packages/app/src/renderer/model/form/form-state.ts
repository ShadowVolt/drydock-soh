// SPDX-License-Identifier: MIT
// What the form pane, its two drawings, the form's card and its lines in the view share: the picked form with its sections as they are drawn now, the
// section and the corner in hand, what is pointed at, and how far a move reaches. One for the page, as Loft works on two tabs. It is view state: the
// drawing itself is the companion's (api.drawingOf), and nothing here changes it.
import * as api from '@drydock-soh/core/api';
import { questions } from '../../../shared/questions';
import { noAnswer } from '../../core-log';
import type { DocumentHost } from '../../document';
import { formsOf, linkedWith } from '../../view/drawn-forms';
import { partRows } from '../../view/part-rows';
import { rowLabel } from '../../view/picking';
import type { WorkspaceContext } from '../../workspaces';
import { holeAsShape, inShip, LEAST_FT, ringOf, trueSize, undone } from './form-shape';

/** What goes along when a corner moves: this section alone, those near it with less the farther they are, or the same corner in all. */
export type Reach = 'one' | 'near' | 'all';

/** A form of the ship, for the drawing from the side and the choice among them. */
export interface FormRow {
  readonly part: number;
  /** The part that has the drawing: itself, or the linked copy it shares it with. */
  readonly of: number;
  readonly name: string;
  /** As this part has it, a linked copy in its own place. */
  readonly shape: api.FormShape;
  readonly bothSides: boolean;
}
/** What is pointed at: a form, a section by its place in the list, or a corner of the section shown by its id. */
export type FormHot =
  | { readonly form: number }
  | { readonly section: number; readonly edge?: 'top' | 'bottom' }
  /** The dot between section `after` and the next, on the form's upper or lower line. */
  | { readonly after: number; readonly edge: 'top' | 'bottom' }
  | { readonly corner: string }
  /** An edge of a section, `t` of the way along it. */
  | { readonly stretch: string; readonly t: number; readonly image: boolean };

/**
 * What changed: another `form` is picked or none; its `shape`, by a step or by a drag's own copy; the section or the corner in hand (`pick`);
 * what is `hot`; the `reach`; the other `forms` of the ship.
 */
export type FormChange = 'form' | 'shape' | 'pick' | 'hot' | 'reach' | 'forms';

/** A drawn form, as one part has it. */
interface Drawn {
  readonly of: number;
  readonly shape: api.FormShape;
}
/** Whether a frame turns left into right. */
const mirrors = (m: api.Mat4): boolean => m[0]! * (m[5]! * m[10]! - m[6]! * m[9]!) - m[1]! * (m[4]! * m[10]! - m[6]! * m[8]!) + m[2]! * (m[4]! * m[9]! - m[5]! * m[8]!) < 0;

/** Something worked out of the design once, until another of `of` is there. */
class Kept<T> {
  private last: { readonly of: readonly unknown[]; readonly value: T } | null = null;
  get(of: readonly unknown[], make: () => T): T {
    if (!this.last || of.length !== this.last.of.length || of.some((x, i) => x !== this.last!.of[i])) this.last = { of, value: make() };
    return this.last.value;
  }
}

export class FormState {
  private readonly listeners = new Set<(what: FormChange) => void>();
  private readonly offs: (() => void)[] = [];
  protected host: DocumentHost;
  private offHost: () => void;
  private reachNow: Reach = 'one';
  private hotNow: FormHot | null = null;
  protected partNow: number | null = null;
  /** The section, focused loop ('outer' or hole id), and corner in hand by their ids. */
  private sectionNow: string | null = null;
  private focusNow: 'outer' | string = 'outer';
  private cornerNow: string | null = null;
  private aheadNow: api.FormShape | null = null;
  private editing = false;
  /** The words at the two ends of the drawing from the side, in place of Stern and Bow. */
  readonly endNames: readonly [string, string] | null = null;

  /** Every drawn part, linked copies each with their own frame. */
  private readonly drawn = new Kept<ReadonlyMap<number, Drawn>>();
  private readonly rows = new Kept<readonly FormRow[]>();
  private readonly made = new Kept<'drawn' | 'byHand' | null>();
  private readonly standing = new Kept<api.StandsOnForm | null>();
  private readonly flat = new Kept<boolean>();

  constructor(readonly ctx: WorkspaceContext) {
    this.host = ctx.session.host;
    this.offHost = this.host.onChange(() => this.stepped());
    this.offs.push(
      ctx.selection.onChange(() => this.picked()),
      ctx.session.onState(() => this.follow()),
      // What edit mode does by hand and what the pane does don't mix: the pane lets go of its handles meanwhile.
      ctx.view.edit.onChange(() => {
        if (ctx.view.edit.on === this.editing) return;
        this.editing = ctx.view.edit.on;
        this.tell('shape');
      }),
      ctx.view.shown.onLocal(() => this.tell('forms')),
    );
    this.partNow = this.pickedForm();
  }

  /** Calls `fn` once a change; answers what stops it. */
  onChange(fn: (what: FormChange) => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }
  protected tell(what: FormChange): void {
    for (const fn of [...this.listeners]) fn(what);
  }

  /** Another design is open: nothing of the one before is kept. */
  private follow(): void {
    const { host } = this.ctx.session;
    if (host === this.host) return;
    this.offHost();
    this.host = host;
    this.offHost = host.onChange(() => this.stepped());
    this.aheadNow = null;
    this.partNow = null;
    this.sectionNow = this.cornerNow = null;
    this.focusNow = 'outer';
    this.hotNow = null;
    this.tell('form');
    this.picked();
    this.tell('forms');
  }
  protected stepped(): void {
    this.picked();
    if (this.partNow !== null) this.tell('shape');
    this.tell('forms');
  }
  protected pickedForm(): number | null {
    const { ids } = this.ctx.selection;
    return ids.length === 1 && this.drawings.has(ids[0]!) ? ids[0]! : null;
  }
  protected picked(): void {
    const part = this.pickedForm();
    if (part === this.partNow) return;
    this.partNow = part;
    this.aheadNow = null;
    this.focusNow = 'outer';
    this.cornerNow = null;
    this.hotNow = null;
    // Somewhere in its body rather than on its end.
    const sections = this.shape?.sections ?? [];
    this.sectionNow = sections[Math.floor(sections.length / 3)]?.id ?? null;
    this.tell('form');
  }

  // ------------------------------------------------------------------ the forms

  private get drawings(): ReadonlyMap<number, Drawn> {
    const { companion } = this.host;
    return this.drawn.get([companion.drawings, companion.links], () => {
      const own = Object.entries(companion.drawings?.parts ?? {}).filter(([, d]) => d.kind === 'form').map(([id]) => Number(id));
      if (!own.length) return new Map();
      const copies = Object.values(companion.links ?? {}).map((g) => g.parts.map((p) => p.id)).filter((l) => l.some((id) => own.includes(id))).flat();
      return new Map([...new Set([...own, ...copies])].flatMap((id): [number, Drawn][] => {
        const found = api.drawingOf(companion, id);
        if (found?.drawing.kind !== 'form') return [];
        const { axis, frame, corners, half, sections, smooth, ends, holes } = found.drawing;
        return [[id, { of: found.part, shape: trueSize({ axis, frame: api.multiply(found.matrix, frame) as api.Mat4, corners, half, sections, smooth, ends, ...(holes?.length ? { holes } : {}) }) }]];
      }));
    });
  }
  /** The parts that share the picked form's drawing, itself among them, each with the form's sections as they are drawn now in its own place. */
  get copies(): readonly { readonly part: number; readonly shape: api.FormShape }[] {
    const { part, shape } = this;
    const own = part === null ? undefined : this.drawings.get(part);
    if (!own || !shape) return [];
    // A frame that is another now, as where the middle of its halves went, is another by the same way in each.
    const way = shape.frame === own.shape.frame ? null : api.multiply(undone(own.shape.frame), shape.frame);
    const frameOf = (d: Drawn): api.Mat4 => (way ? (api.multiply(d.shape.frame, way) as api.Mat4) : d.shape.frame);
    return [...this.drawings].filter(([, d]) => d.of === own.of).map(([id, d]) => ({ part: id, shape: id === part ? shape : { ...shape, frame: frameOf(d) } }));
  }
  /**
   * A linked mirrored copy of the picked form that stands elsewhere than across the ship from it, as when both were moved the same way: the part. One that is
   * across from another copy is that one's. Null while there is none, and while a copy is across.
   */
  get strayed(): number | null {
    const { partNow: part, host: { companion } } = this;
    const forms = formsOf(companion);
    const all = part === null || forms.get(part)?.bothSides ? [] : linkedWith(companion, part);
    const own = all.find((m) => m.id === part);
    const copy = own && all.find((m) => mirrors(m.matrix) !== mirrors(own.matrix) && !forms.get(m.id)?.bothSides);
    return copy ? copy.id : null;
  }

  /** The picked part when it has a form; null: none, and the pane shows the whole ship. */
  get part(): number | null {
    return this.partNow;
  }
  get name(): string {
    return this.partNow === null ? '' : this.nameOf(this.partNow);
  }
  private nameOf(part: number): string {
    const row = partRows(this.host.design).find((r) => r.id === part);
    return row ? rowLabel(row, this.host.companion) : '';
  }
  /** Its sections as they are drawn now: a drag's own copy while there is one, else the companion's. */
  get shape(): api.FormShape | null {
    return this.aheadNow ?? this.stored;
  }
  /** Its sections as the companion has them. */
  get stored(): api.FormShape | null {
    return this.partNow === null ? null : (this.drawings.get(this.partNow)?.shape ?? null);
  }
  /** 'byHand': the pane shows the sections without handles, with Go Back to the Sections. Null with no form. */
  get state(): 'drawn' | 'byHand' | null {
    const { partNow: part, host: { design, companion } } = this;
    return part === null ? null : this.made.get([design, companion, part], () => {
      try {
        return api.formState(design, companion, part);
      } catch (err) {
        noAnswer('whether a form was shaped by hand', err);
        return 'drawn';
      }
    });
  }
  /** Whether its sections can be changed now. */
  get free(): boolean {
    return this.state === 'drawn' && !this.ctx.view.edit.on;
  }
  /** All of it is in the one flat color a new form begins with, without a texture. */
  get plain(): boolean {
    const { partNow: part, host: { design, companion } } = this;
    return part !== null && this.flat.get([design, companion, part], () => {
      try {
        return questions.finishValues({ design, companion }, [{ part }]).plain === true;
      } catch (err) {
        noAnswer('whether a form is plain', err);
        return false;
      }
    });
  }
  /** A linked copy stands across the ship from it, as its mirror image. */
  get bothSides(): boolean {
    return this.partNow !== null && (formsOf(this.host.companion).get(this.partNow)?.bothSides ?? false);
  }
  /** Whether it reaches over the ship's middle, where a mirrored copy would stand in it. */
  get overMiddle(): boolean {
    const f = this.stored;
    const x = f?.sections.flatMap((s) => ringOf(f, s).map((p) => inShip(f, p)[0])) ?? [];
    return x.length > 0 && Math.min(...x) < -LEAST_FT && Math.max(...x) > LEAST_FT;
  }
  /** What stands on it and goes along; null before a form is picked. */
  get stands(): api.StandsOnForm | null {
    const { partNow: part, host: { design, companion } } = this;
    return part === null ? null : this.standing.get([design, companion, part], () => {
      try {
        return api.standsOn(design, companion, part);
      } catch (err) {
        noAnswer('what stands on a form', err);
        return null;
      }
    });
  }
  /** All forms of the ship that aren't hidden, the nearest to starboard last. */
  get forms(): readonly FormRow[] {
    const { host: { design, companion }, drawings } = this;
    const all = this.rows.get([design, companion, drawings], () => {
      const starboard = (f: api.FormShape): number => Math.max(...f.sections.flatMap((s) => ringOf(f, s).map((p) => inShip(f, p)[0])));
      return [...drawings].map(([part, { of, shape }]) => ({ part, of, name: this.nameOf(part), shape, bothSides: formsOf(companion).get(part)?.bothSides ?? false, out: starboard(shape) }))
        .sort((a, b) => a.out - b.out || a.part - b.part).map(({ out: _, ...row }): FormRow => row);
    });
    const away = all.length ? this.ctx.view.shown.putAway() : null;
    return away?.size ? all.filter((f) => !away.has(f.part)) : all;
  }

  // ------------------------------------------------------------------ in hand

  /** The section shown, by its place in the list, and the corner in hand by its id. */
  get section(): number {
    const sections = this.shape?.sections ?? [];
    const i = sections.findIndex((s) => s.id === this.sectionNow);
    return i < 0 ? 0 : i;
  }
  /** Active loop focus: 'outer' or a hole's id. Falls back to 'outer' if that hole is gone. */
  get focus(): 'outer' | string {
    if (this.focusNow === 'outer') return 'outer';
    return this.shape?.holes?.some((h) => h.id === this.focusNow) ? this.focusNow : 'outer';
  }
  get focusedHole(): api.FormHole | null {
    const f = this.focus;
    return f === 'outer' ? null : (this.shape?.holes?.find((h) => h.id === f) ?? null);
  }
  /** The FormShape of the active editable loop: outer form or Custom hole adapted as FormShape. */
  get activeShape(): api.FormShape | null {
    const f = this.shape;
    if (!f) return null;
    const h = this.focusedHole;
    if (!h) return f;
    return h.mode === 'custom' ? holeAsShape(f, h) : null;
  }
  pickFocus(focus: 'outer' | string): void {
    const next = focus === 'outer' || this.shape?.holes?.some((h) => h.id === focus) ? focus : 'outer';
    if (next === this.focusNow) return;
    this.focusNow = next;
    this.cornerNow = null;
    this.hotNow = null;
    this.tell('pick');
  }
  get corner(): string | null {
    return this.cornerNow !== null && this.activeShape?.corners.includes(this.cornerNow) ? this.cornerNow : null;
  }
  pickSection(i: number): void {
    const id = this.shape?.sections[i]?.id;
    if (id === undefined || id === this.sectionNow) return;
    this.sectionNow = id;
    this.cornerNow = null;
    this.tell('pick');
  }
  pickCorner(id: string | null): void {
    if (id === this.cornerNow) return;
    this.cornerNow = id;
    this.tell('pick');
  }

  get hot(): FormHot | null {
    return this.hotNow;
  }
  set hot(hot: FormHot | null) {
    if (JSON.stringify(hot) === JSON.stringify(this.hotNow)) return;
    this.hotNow = hot;
    this.tell('hot');
  }

  get reach(): Reach {
    return this.reachNow;
  }
  set reach(reach: Reach) {
    if (reach === this.reachNow) return;
    this.reachNow = reach;
    this.tell('reach');
  }

  /** The drawing goes by `shape` until the companion has it, or null calls it off. form-acts.ts sets it at each move of a drag. */
  ahead(shape: api.FormShape | null): void {
    if (shape === this.aheadNow) return;
    this.aheadNow = shape;
    this.tell('shape');
  }
  /** The step that made `shape` is over: the drawing goes by the companion again, unless a newer drag has it by now. */
  landed(shape: api.FormShape): void {
    if (this.aheadNow === shape) this.ahead(null);
  }
  /** Something of a drag, or of a step on its way, is drawn that the companion doesn't have yet. */
  get isAhead(): boolean {
    return this.aheadNow !== null;
  }

  dispose(): void {
    this.offHost();
    for (const off of this.offs.splice(0)) off();
    this.listeners.clear();
  }
}

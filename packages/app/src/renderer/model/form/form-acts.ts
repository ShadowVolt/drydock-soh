// SPDX-License-Identifier: MIT
// What the form pane, the form's card and the view do to a form. While something is dragged the page draws it by itself: the pane from FormState.ahead, the
// view from api.formFaces in place of the part (form-view.ts). The edit runs once, when it is let go: one undo step each. The status bar says what
// went along, and what couldn't is one message with Show (a warning's `parts`).
//
// Steps go one after another, so a second act can begin while the first is on its way: it starts from what is drawn. What a section becomes is
// form-shape.ts's.
import * as api from '@drydock-soh/core/api';
import { FEET_PER_METER, snapTo } from '../../../shared/grid-snap';
import { TEXT } from '../../../shared/text';
import type { Mods, SheetDrag } from '../../drawing/draw-sheet';
import { whyNot } from '../../drawing/outline-model';
import type { DocumentHost } from '../../document';
import { formatLength } from '../../units';
import { reportRefusal } from '../../workspaces';
import { FormNote } from './form-note';
import { ACROSS_UP, alike, ALONG, apart, cornersOf, endAt, fromShip, LEAST_FT, movedCorner, movedSection, newShape, outlineOfSection, pulledEdge, resized, shifted, sizeOf, startOptions, toShip, withCorner, withEnd, withoutCorner, withoutSection, withRadius, withSection, keptHalf, type FormStart, type StartOptions } from './form-shape';
import { alongAt, edgeAt, upWay, type SideEdge } from './form-side';
import type { FormState } from './form-state';

const M = FEET_PER_METER;
/** What a drag lands on: whole centimeters, 5 cm with Ctrl, millimeters with Shift. */
const STEPS = { m: { plain: 0.01 * M, ctrl: 0.05 * M, shift: 0.001 * M }, ft: { plain: 0.05, ctrl: 0.25, shift: 0.005 } } as const;
const L = TEXT.model.form.label;
/** A new form is a Hull in one flat color, as a plain shape from Add: textures come later, on the Surface tab. */
const NEW = { type: 'Hull', flatColor: true } as const;

/** What a new form was begun as. It can be begun otherwise until the next step on the design. */
export interface Begun extends StartOptions {
  readonly part: number;
  readonly version: number;
  readonly start: FormStart;
  readonly axis: api.FormShape['axis'];
  readonly at: api.Vec3;
  readonly name: string;
  /** It is none of the starts any more. */
  readonly other?: boolean;
}

export class FormActs {
  private tail: Promise<unknown> = Promise.resolve();
  /** The shape of the last step that is on its way. */
  private sending: api.FormShape | null = null;
  private dragging = false;
  /** The form as it was when the radius began to slide. */
  private slidFrom: api.FormShape | null = null;
  protected begunNow: Begun | null = null;
  private readonly note: FormNote;
  private readonly offs: (() => void)[] = [];

  constructor(readonly state: FormState) {
    const { ctx } = state;
    this.note = new FormNote(() => ctx.view.element, (parts) => {
      ctx.selection.set(parts);
      void ctx.actions.run('view.frameSelected', ctx.view.mode);
    });
    this.offs.push(state.onChange((what) => {
      if (what === 'forms') this.note.close();
      if (what === 'form' || what === 'pick') this.slidFrom = null;
    }));
  }

  private get steps(): (typeof STEPS)['m' | 'ft'] {
    return STEPS[this.state.ctx.units()];
  }
  private length(ft: number): string {
    return formatLength(ft, this.state.ctx.units());
  }
  private refuse(why: string): Promise<boolean> {
    this.state.ctx.status(why, 'problem');
    return Promise.resolve(false);
  }

  // ------------------------------------------------------------------ drags

  /** A drag of the corner in hand, or of a section along the form, from its press on. */
  corner(id: string, from: api.Vec2): SheetDrag | null {
    const { state } = this;
    const { shape: base, section } = state;
    if (!base || !state.free) return null;
    return this.pullCorner(base, section, id, from, L.corner, TEXT.model.form.did.corner[state.reach]);
  }
  /** A drag from an edge: another corner there, `t` of the way along it in every section, which goes with the pointer. One step. */
  newCorner(after: string, t: number, from: api.Vec2): SheetDrag | null {
    const { state } = this;
    if (!state.shape || !state.free) return null;
    const { shape, corner } = withCorner(state.shape, after, t);
    return this.pullCorner(shape, state.section, corner, from, L.addCorner, TEXT.model.form.did.pulledCorner);
  }
  private pullCorner(base: api.FormShape, section: number, id: string, from: api.Vec2, label: string, says: string): SheetDrag | null {
    const { state } = this;
    const at = cornersOf(base, section, id).find((c) => c.id === id)?.at;
    if (!at) return null;
    state.pickCorner(id);
    const [a, up] = ACROSS_UP[base.axis];
    // Taken hold of on the image, it goes the other way.
    const side = base.half && from[0] < 0 ? -1 : 1;
    return this.drag(base, label, (to, step) => {
      const on = (k: 0 | 1 | 2, v: number): number => fromShip(base, k, snapTo(toShip(base, k, v), step));
      const across = at[0] + side * (to[0] - from[0]);
      const goal: api.Vec2 = [base.half ? snapTo(across, step) : on(a, across), on(up, at[1] + to[1] - from[1])];
      return movedCorner(base, section, id, [goal[0] - at[0], goal[1] - at[1]], state.reach);
    }, () => says);
  }
  /** A drag of the section itself in its own plane, from inside its outline; with both halves alike up and down alone. Its middle lands on whole steps. */
  whole(from: api.Vec2): SheetDrag | null {
    const { state } = this;
    const { shape: base, section } = state;
    if (!base || !state.free) return null;
    const [a, up] = ACROSS_UP[base.axis];
    const s = sizeOf(base, section);
    return this.drag(base, L.shift, (to, step) => {
      const by = (k: 0 | 1 | 2, was: number, v: number): number => fromShip(base, k, snapTo(toShip(base, k, was + v), step)) - was;
      return shifted(base, section, [by(a, s.center, to[0] - from[0]), by(up, s.middle, to[1] - from[1])], state.reach);
    }, () => TEXT.model.form.did.whole[state.reach]);
  }
  section(i: number, from: number): SheetDrag | null {
    const { state } = this;
    const { shape: base } = state;
    const at = base && state.free ? base.sections[i]?.at : undefined;
    if (!base || at === undefined) return null;
    state.pickSection(i);
    const k = ALONG[base.axis];
    return this.drag(base, L.section, (to, step) => movedSection(base, i, fromShip(base, k, snapTo(toShip(base, k, at + alongAt(base, to[0]) - from), step))),
      (now) => TEXT.model.form.did.section(this.length(toShip(now, k, now.sections[i]!.at))));
  }

  /** A drag of the upper or lower line of section `i`, seen from the side: the other line stays. */
  edge(i: number, edge: SideEdge, from: api.Vec2): SheetDrag | null {
    const { state } = this;
    const { shape: base } = state;
    if (!base?.sections[i] || !state.free) return null;
    state.pickSection(i);
    return this.drag(base, L.edge, (to, step) => this.edgeTo(base, i, edge, to[1] - from[1], step), () => TEXT.model.form.did.edge[state.reach]);
  }
  private edgeTo(f: api.FormShape, i: number, edge: SideEdge, by: number, step: number): api.FormShape {
    const was = edgeAt(f, i, edge);
    const way = upWay(f);
    return pulledEdge(f, i, (edge === 'top') === (way === 1) ? 'high' : 'low', way * (snapTo(was + by, step) - was), this.state.reach);
  }
  /** A drag from the dot between section `after` and the next: another section there, whose upper or lower line goes with the pointer, and itself along. One step. */
  newSection(after: number, edge: SideEdge, from: api.Vec2): SheetDrag | null {
    const { state } = this;
    const { shape: f, section } = state;
    const [a, b] = [f?.sections[after], f?.sections[after + 1]];
    if (!f || !a || !b || !state.free) return null;
    const made = withSection(f, (a.at + b.at) / 2);
    if (!made) return null;
    const { shape: base, section: i } = made;
    const { id, at } = base.sections[i]!;
    const k = ALONG[f.axis];
    state.ahead(base);
    state.pickSection(i);
    const drag = this.drag(base, L.addSection, (to, step) => {
      const along = movedSection(base, i, fromShip(base, k, snapTo(toShip(base, k, at + alongAt(base, to[0]) - alongAt(base, from[0])), step)));
      return this.edgeTo(along, i, edge, to[1] - from[1], step);
    }, () => TEXT.model.form.did.pulledSection);
    // Called off or refused there is no such section, and the one before is in hand again.
    const back = (): void => {
      if (!state.shape?.sections.some((s) => s.id === id)) state.pickSection(section);
    };
    return {
      to: drag.to,
      release: async () => {
        await drag.release();
        back();
      },
      cancel: () => {
        drag.cancel();
        back();
      },
    };
  }

  /** One that draws `make` of the pointer's place, and puts it on the form when it is let go. Used by the view for its rings and dots, too. */
  drag(base: api.FormShape, label: string, make: (at: api.Vec2, step: number, m: Mods) => api.FormShape, says: (now: api.FormShape) => string): SheetDrag {
    const { state } = this;
    const { host } = state.ctx.session;
    let now = base;
    // Claude's calls wait meanwhile, as through a move in the view.
    const busy = (on: boolean): void => {
      if (this.dragging === on) return;
      this.dragging = on;
      host.tell({ type: 'busy', on });
    };
    // What is on its way stays drawn.
    const back = (): void => state.ahead(this.sending === base ? base : null);
    return {
      to: (at, m) => {
        busy(true);
        const { steps } = this;
        now = make(at, m.ctrl ? steps.ctrl : m.shift ? steps.shift : steps.plain, m);
        state.ahead(now);
      },
      release: async () => {
        // Made before Claude's turn comes.
        if (now === base) back();
        else await this.put(label, now, { says: says(now) });
        busy(false);
      },
      cancel: () => {
        back();
        busy(false);
      },
    };
  }

  // ------------------------------------------------------------------ steps

  /** One step that puts `shape` on the picked form; false when it was refused, which the status bar says. */
  put(label: string, shape: api.FormShape, o: { readonly says?: string } = {}): Promise<boolean> {
    const { state } = this;
    const { part } = state;
    if (part === null) return Promise.resolve(false);
    const section = Math.min(state.section, shape.sections.length - 1);
    if (whyNot(outlineOfSection(shape, section)) === 'crosses') {
      state.ahead(this.sending);
      return this.refuse(TEXT.model.form.pane.crosses);
    }
    this.sending = shape;
    state.ahead(shape);
    return this.step((host) => this.send(host, label, part, shape), o.says).finally(() => {
      if (this.sending === shape) this.sending = null;
      state.landed(shape);
    });
  }
  /** The step itself. */
  protected send(host: DocumentHost, label: string, part: number, shape: api.FormShape): Promise<api.ChangeEvent | null> {
    return host.edit(label, api.handEdits([api.setForm(part, shape)], host.companion));
  }
  /** Runs one step after those before it, and says what came of it. */
  protected step(run: (host: DocumentHost) => Promise<api.ChangeEvent | null>, says = ''): Promise<boolean> {
    const { ctx } = this.state;
    const { host } = ctx.session;
    const done = this.tail.then(async () => {
      if (host !== ctx.session.host) return false;
      const stands = this.state.stands?.parts ?? [];
      try {
        const change = await run(host);
        this.tell(change, says, stands);
        return change !== null;
      } catch (err) {
        reportRefusal(err, ctx.status);
        return false;
      }
    });
    this.tail = done;
    return done;
  }
  private tell(change: api.ChangeEvent | null, says: string, stands: readonly number[]): void {
    if (!change) return;
    const warnings = change.warnings ?? [];
    const others = warnings.filter((w) => !w.parts?.length);
    const left = [...new Set(warnings.flatMap((w) => w.parts ?? []))];
    const changed = 'changed' in change ? (change.changed ?? []) : [];
    const along = stands.some((id) => changed.includes(id)) ? TEXT.model.form.did.along : '';
    this.state.ctx.status([says, along, others.map((w) => w.short).join(', ')].filter(Boolean).join(' '), others.length ? 'warning' : 'plain', (change.notes ?? []).join('; '));
    if (left.length) this.note.show(warnings.filter((w) => w.parts?.length).map((w) => w.note), left);
  }
  /** Resolves once the steps asked for so far are made. */
  async settled(): Promise<void> {
    await this.tail;
  }

  // ------------------------------------------------------------------ sections and corners

  /** Another section at `at` along the form, on an even 5 cm where there is room for it. `ends`: past the first or last one the form gets longer. */
  addSection(at: number, ends = false): Promise<boolean> {
    const { state } = this;
    const { shape: f, section } = state;
    if (!f || !state.free) return Promise.resolve(false);
    const t = TEXT.model.form;
    const k = ALONG[f.axis];
    const even = fromShip(f, k, snapTo(toShip(f, k, at), this.steps.ctrl));
    const [here, tidy] = [withSection(f, at), withSection(f, even)];
    const made = here ? (tidy?.section === here.section ? tidy : here) : ends ? withEnd(f, even) : null;
    if (!made) return this.refuse(t.pane.outside);
    const to = made.shape.sections[made.section]!.at;
    if (f.sections.some((s) => Math.abs(s.at - to) < LEAST_FT)) return this.refuse(t.pane.tooClose(this.length(LEAST_FT)));
    const done = this.put(L.addSection, made.shape, { says: t.did.addSection(this.length(toShip(f, k, to))) });
    state.pickSection(made.section);
    return this.orBack(done, section);
  }
  /** Another section `by` past the selected end (section 0 extends past the start, any other extends past the last), never inserting in the middle. */
  addEnd(by: number): Promise<boolean> {
    const { state } = this;
    const { shape: f, section } = state;
    if (!f || !state.free) return Promise.resolve(false);
    const t = TEXT.model.form;
    const end: 'start' | 'end' = section === 0 ? 'start' : 'end';
    const k = ALONG[f.axis];
    const base = end === 'start' ? f.sections[0]! : f.sections.at(-1)!;
    const raw = endAt(f, end, by);
    const snapped = fromShip(f, k, snapTo(toShip(f, k, raw), this.steps.ctrl));
    const at = Math.abs(snapped - base.at) >= LEAST_FT && Math.sign(snapped - base.at) === Math.sign(raw - base.at) ? snapped : raw;
    const made = withEnd(f, at, end);
    const to = made.shape.sections[made.section]!.at;
    if (f.sections.some((s) => Math.abs(s.at - to) < LEAST_FT)) return this.refuse(t.pane.tooClose(this.length(LEAST_FT)));
    const done = this.put(L.addSection, made.shape, { says: t.did.addSection(this.length(toShip(f, k, to))) });
    state.pickSection(made.section);
    return this.orBack(done, section);
  }
  /** Halfway to the next one; from the last, halfway back. */
  addHalfway(): Promise<boolean> {
    const { shape: f, section } = this.state;
    if (!f) return Promise.resolve(false);
    const i = Math.min(section, f.sections.length - 2);
    return this.addSection((f.sections[i]!.at + f.sections[i + 1]!.at) / 2);
  }
  deleteSection(i = this.state.section): Promise<boolean> {
    const { state } = this;
    const { shape: f, section } = state;
    if (!f || !state.free) return Promise.resolve(false);
    const left = withoutSection(f, i);
    if (!left) return this.refuse(TEXT.model.form.pane.lastSections);
    const next = left.sections.findIndex((s) => s.id === f.sections[section === i ? Math.max(0, i - 1) : section]!.id);
    const done = this.put(L.deleteSection, left, { says: TEXT.model.form.did.deleteSection });
    state.pickSection(Math.max(0, next));
    return this.orBack(done, section);
  }
  /** Refused, the section that was in hand is again. */
  private async orBack(done: Promise<boolean>, section: number): Promise<boolean> {
    const ok = await done;
    if (!ok) this.state.pickSection(section);
    return ok;
  }
  /** Another corner in stretch `after`, `t` of the way along its edge, and in hand. */
  addCorner(after: string, t: number): Promise<boolean> {
    const { state } = this;
    if (!state.shape || !state.free) return Promise.resolve(false);
    const { shape, corner } = withCorner(state.shape, after, t);
    const done = this.put(L.addCorner, shape, { says: TEXT.model.form.did.addCorner });
    state.pickCorner(corner);
    return done;
  }
  deleteCorner(): Promise<boolean> {
    const { state } = this;
    const { shape: f, section, corner } = state;
    if (!f || corner === null || !state.free) return Promise.resolve(false);
    const left = withoutCorner(f, section, corner);
    if (!left) return this.refuse(TEXT.model.form.pane.lastCorners);
    const done = this.put(L.deleteCorner, left, { says: TEXT.model.form.did.deleteCorner });
    state.pickCorner(null);
    return done;
  }
  /** The corner in hand is drawn with that radius while its slider moves; `slid` makes it a step. */
  slide(radius: number): void {
    const { state } = this;
    if (!state.shape || state.corner === null || !state.free) return;
    this.slidFrom ??= state.shape;
    state.ahead(withRadius(this.slidFrom, state.section, state.corner, radius, state.reach));
  }
  slid(): Promise<boolean> {
    const { state, slidFrom } = this;
    this.slidFrom = null;
    return slidFrom && state.shape && state.shape !== slidFrom ? this.put(L.radius, state.shape) : Promise.resolve(false);
  }

  // ------------------------------------------------------------------ typed

  /** The section in hand to a place along the ship. The first or last one may go back past its neighbor. */
  placeAt(ship: number): Promise<boolean> {
    return this.typed(L.section, (f, i) => movedSection(f, i, fromShip(f, ALONG[f.axis], ship), true), (f, i) => TEXT.model.form.did.section(this.length(toShip(f, ALONG[f.axis], f.sections[i]!.at))));
  }
  size(of: 'width' | 'height', to: number): Promise<boolean> {
    return this.typed(L.size, (f, i) => resized(f, i, of, to, this.state.reach));
  }
  /** The middle of the section in hand to a place across or up, as the ship counts there. */
  center(of: 'across' | 'up', ship: number): Promise<boolean> {
    return this.typed(L.shift, (f, i) => {
      const [a, up] = ACROSS_UP[f.axis];
      const s = sizeOf(f, i);
      return shifted(f, i, of === 'across' ? [fromShip(f, a, ship) - s.center, 0] : [0, fromShip(f, up, ship) - s.middle], this.state.reach);
    });
  }
  private typed(label: string, make: (f: api.FormShape, section: number) => api.FormShape, says?: (f: api.FormShape, section: number) => string): Promise<boolean> {
    const { state } = this;
    const { shape: f, section } = state;
    if (!f || !state.free) return Promise.resolve(false);
    const now = make(f, section);
    return now === f ? Promise.resolve(false) : this.put(label, now, says ? { says: says(now, section) } : {});
  }

  // ------------------------------------------------------------------ the whole form

  smooth(on: boolean): Promise<boolean> {
    const { shape: f, free } = this.state;
    return f && free ? this.put(L.smooth, { ...f, smooth: on }, { says: on ? TEXT.model.form.did.smooth : TEXT.model.form.did.straight }) : Promise.resolve(false);
  }
  ends(ends: api.FormShape['ends']): Promise<boolean> {
    const { shape: f, free } = this.state;
    return f && free ? this.put(L.ends, { ...f, ends }) : Promise.resolve(false);
  }
  /** Both halves alike, by the one that counts for both; or each by itself, which changes nothing yet. */
  alike(on: boolean): Promise<boolean> {
    const { shape: f, free } = this.state;
    if (!f || !free || f.half === on) return Promise.resolve(false);
    const t = TEXT.model.form;
    if (!on) return this.put(L.apart, apart(f), { says: t.did.apart });
    const made = alike(f);
    return made ? this.put(L.alike, made.shape, { says: made.changed ? t.did.alikeNow[keptHalf(f)] : t.did.alike }) : this.refuse(t.pane.noHalf);
  }
  /** A linked copy across the ship, or none. A copy that was moved away from there is put back, with what stands on it, in place of a second one. */
  bothSides(on: boolean): Promise<boolean> {
    const { part, strayed, ctx } = this.state;
    if (part === null || ctx.view.edit.on) return Promise.resolve(false);
    return this.step((host) => host.edit(L.bothSides, [api.setBothSides(part, on)]), on && strayed !== null ? TEXT.model.form.did.across : '');
  }
  /** Go Back to the Sections, once the user said yes. */
  async redraw(): Promise<boolean> {
    const { part } = this.state;
    const t = TEXT.model.form;
    if (part === null) return false;
    if ((await window.drydock.ask({ message: t.card.redrawAsk, buttons: [t.card.redrawYes, t.card.cancel], cancelId: 1 })) !== 0 || this.state.part !== part) return false;
    return this.step((host) => host.edit(L.redraw, api.handEdits([api.redraw(part)], host.companion)), t.did.redrawn);
  }
  /** Removes every recorded cut from the picked form in one undo step. */
  clearCuts(): Promise<boolean> {
    const { part, ctx } = this.state;
    if (part === null) return Promise.resolve(false);
    const { design, companion } = ctx.session.host;
    let rows: readonly api.CutRow[];
    try {
      rows = api.cutsOf(design, companion, part);
    } catch (err) {
      reportRefusal(err, ctx.status);
      return Promise.resolve(false);
    }
    if (!rows.length) return Promise.resolve(false);
    const edits = [...rows].reverse().map((r) => api.setCutter(part, r.step, null));
    return this.step((host) => host.edit(TEXT.model.form.card.clearCutsStep, api.handEdits(edits, host.companion)));
  }

  /** A new form at the 3D cursor, picked, with its pane open. */
  async begin(start: FormStart, axis: api.FormShape['axis']): Promise<boolean> {
    const { state } = this;
    const { selection, session } = state.ctx;
    const { cursor: at } = session.host;
    const name = TEXT.model.form.start.name(new Set(state.forms.map((f) => f.of)).size + 1);
    const options = startOptions(start);
    const edits = [api.addForm(newShape(start, axis, at, options), NEW)];
    let made: Begun | null = null;
    const ok = await this.step(async (host) => {
      const change = await host.edit(L.add, edits);
      const part = change && 'added' in change ? change.added?.[0] : undefined;
      if (part === undefined || host.lastVersion === null) return change;
      // Its number is known only now: the same step again, with its name.
      await host.amend(host.lastVersion, L.add, edits, { companion: api.setPartName(part, name) });
      made = { ...options, part, version: host.lastVersion, start, axis, at, name };
      return change;
    }, TEXT.model.form.did.begun);
    const begun = made as Begun | null;
    if (ok && begun) {
      this.begunNow = begun;
      selection.click(begun.part);
    }
    return ok;
  }
  /** What the picked form was begun as, while nothing else was done since: it can still be begun otherwise. */
  get begun(): Begun | null {
    const { begunNow: b, state } = this;
    return b && b.part === state.part && b.version === state.ctx.session.host.lastStepVersion ? b : null;
  }
  /** The new form begun otherwise, in the same step. */
  async beginAs(o: Partial<Pick<Begun, 'start' | 'axis' | 'points' | 'corner'>>): Promise<boolean> {
    const { begun: was, state } = this;
    if (!was) return false;
    const next = { ...was, ...(o.start && o.start !== was.start ? startOptions(o.start) : {}), ...o };
    let made = false;
    await this.step(async (host) => {
      const change = await host.amend(was.version, L.add, [api.addForm(newShape(next.start, next.axis, next.at, next), NEW)], { companion: api.setPartName(next.part, next.name) });
      if (change === 'stale') return null;
      this.begunNow = { ...next, version: host.lastVersion ?? next.version };
      made = true;
      return change;
    });
    // Made anew, it is another part to the selection.
    if (made) state.ctx.selection.click(next.part);
    return made;
  }

  dispose(): void {
    for (const off of this.offs.splice(0)) off();
    this.note.close();
  }
}

// SPDX-License-Identifier: MIT
// The pane of a form beside the view: the ship from the side above, the section below, each on a DrawSheet, with a row for the section and how far a move reaches,
// and a line that says what comes next. With no form picked the ship has the whole pane. The page owns it, as it owns the UV editor: Loft opens it,
// and on Model a pick of a part with a form does; on Interior the form's card opens it. It goes away on the other tabs and
// comes back.
//
// The hand: a click on a section's line picks it, a drag moves it along, a double click between two adds one there. Below, a corner is dragged, and a
// double click on an edge adds one. What is dragged is form-acts.ts's, what the view shows of it form-view.ts's.
import './form.css';
import type * as api from '@drydock-soh/core/api';
import { FEET_PER_METER } from '../../../shared/grid-snap';
import type { Box2 } from '../../drawing/draw-sheet';
import { actionFor, ctrlHeld, withKeys } from '../../../shared/keys';
import { TEXT } from '../../../shared/text';
import { DrawSheet, sheetView, type SheetPlace, type SheetPress, type SheetView } from '../../drawing/draw-sheet';
import { whyNot } from '../../drawing/outline-model';
import { onPageStart, takeKeys } from '../../frame/page-parts';
import { button, TypedField } from '../../interior/fields';
import { el, setText } from '../../systems/dom';
import { typingInField } from '../../typing';
import { formatLength } from '../../units';
import { sidePane, type SidePane } from '../../view/side-pane';
import type { WorkspaceContext } from '../../workspaces';
import type { FrameTab } from '../frame-tabs';
import { frameStrips } from '../model-workspace';
import { FormActs } from './form-acts';
import { drawFormSection, hitFormSection, type FormSectionLook } from './form-section';
import { cornerCount, cornersOf, isActiveCorner, keptHalf, outlineOfSection, POINTS, radiusRoom, sizeOf, type FormStart } from './form-shape';
import { alongAt, drawFormSide, hitFormSide, sideBounds, type FormSideLook } from './form-side';
import { FormState, type FormChange, type Reach } from './form-state';
import { FormInView } from './form-view';

const M = FEET_PER_METER;
/** The view keeps this much beside the pane. */
const VIEW_MIN_PX = 360;
/** What a section's drawing shows at least, so that a small one isn't blown up. */
const LEAST: api.Vec2 = [2.4 * M, 2.2 * M];
/** What is shown of a ship without forms. */
const NOTHING: Box2 = { x0: -10 * M, x1: 10 * M, y0: -3 * M, y1: 3 * M };
const REACHES: readonly Reach[] = ['one', 'near', 'all'];
const STARTS: readonly FormStart[] = ['block', 'ellipse', 'roundedBox'];
const WAYS: readonly api.FormShape['axis'][] = ['y', 'x', 'z'];

/** What the pane asks of who shows it. */
export interface FormPaneHost {
  close(): void;
  newForm(): void;
  /** The pane stands beside the view: neither closed nor waiting for the UV editor. */
  shown(): boolean;
  /** What it is drawn for: a hallway has no other way to run, is no new form, and says its own words. */
  readonly of?: 'hallway';
  /** The view's clicks are the new form's (form-view.ts), and what ends that. */
  taking(): boolean;
  letGo(): void;
}

/** A few choices side by side, one of them pressed. */
class Choices<V extends string> {
  readonly element = el('div', 'seg');
  private readonly buttons = new Map<V, HTMLButtonElement>();
  constructor(label: string, list: readonly (readonly [V, string, string])[], pick: (v: V) => void) {
    this.element.setAttribute('role', 'group');
    this.element.setAttribute('aria-label', label);
    for (const [v, word, tip] of list) {
      const b = button(word, () => pick(v));
      b.title = tip;
      b.dataset.value = v;
      this.buttons.set(v, b);
      this.element.append(b);
    }
  }
  show(now: V | null): void {
    for (const [v, b] of this.buttons) {
      b.classList.toggle('on', v === now);
      b.setAttribute('aria-pressed', String(v === now));
    }
  }
}

export class FormPane {
  readonly element = el('div', 'draw-pane form-pane');
  private readonly name = el('b', 'form-name');
  private readonly stepper = el('div', 'seg');
  private readonly count = el('span', 'form-count');
  private readonly alike: HTMLButtonElement;
  private readonly moves = el('span', 'form-word', TEXT.model.form.pane.moves);
  private readonly reach: Choices<Reach>;
  private readonly undo: HTMLButtonElement;
  private readonly fitButton: HTMLButtonElement;
  private readonly line = el('div', 'draw-line');
  private readonly radius = el('label', 'form-radius');
  private readonly slider = el('input');
  private readonly radiusIs = el('span', 'form-value');
  private readonly dropCorner: HTMLButtonElement;
  private readonly dropSection: HTMLButtonElement;
  private readonly again: HTMLButtonElement;
  private readonly newForm: HTMLButtonElement;
  private readonly begun = el('div', 'draw-row form-begun');
  private readonly loopsBar = el('div', 'draw-row form-loops');
  private renderedLoopsKey = '';
  private readonly wayWord = el('span', 'form-word', TEXT.model.form.start.way);
  private readonly start: Choices<FormStart>;
  private readonly way: Choices<api.FormShape['axis']>;
  private readonly points: TypedField<number>;
  private readonly corner: TypedField<number>;
  private readonly pointsRow = el('label', 'form-typed');
  private readonly cornerRow = el('label', 'form-typed');
  private readonly figures = el('div', 'draw-figures');

  private readonly above: DrawSheet;
  private readonly below: DrawSheet;
  /** The ship with no form picked, the picked form in it, and its sections. */
  private readonly views: Readonly<Record<'ship' | 'form' | 'section', SheetView>> = {
    ship: sheetView(() => sideBounds({ forms: this.state.forms, form: null }) ?? NOTHING, [0, 0], [60, 80]),
    form: sheetView(() => this.still('form', () => sideBounds(this.sideOf()) ?? NOTHING), [0, 0], [60, 76]),
    section: sheetView(() => this.still('section', () => this.sectionBounds()), [0, 0], [120, 90]),
  };
  private readonly boxes: Partial<Record<'form' | 'section', Box2>> = {};
  private inside = false;
  private between: number | null = null;
  private gone = false;
  private readonly offs: (() => void)[] = [];

  constructor(readonly state: FormState, readonly acts: FormActs, private readonly host: FormPaneHost) {
    const t = TEXT.model.form;
    const { ctx } = state;
    const tipped = (b: HTMLButtonElement, tip: string): HTMLButtonElement => {
      this.offs.push(ctx.keyTip(b, () => withKeys(tip, ctx.keymap())));
      return b;
    };
    this.stepper.append(tipped(button('‹', () => state.pickSection(state.section - 1)), t.pane.before), this.count, tipped(button('›', () => state.pickSection(state.section + 1)), t.pane.after));
    this.alike = button(t.card.alike, () => {
      const f = state.shape;
      if (f) void acts.alike(!f.half);
    });
    this.moves.title = t.pane.movesTip;
    this.reach = new Choices(t.pane.moves, REACHES.map((r) => [r, t.pane.reach[r], t.pane.reachTip[r]]), (r) => void (state.reach = r));
    this.undo = tipped(button(t.pane.undo, () => void ctx.actions.run('edit.undo', ctx.view.mode)), t.pane.undoTip);
    this.fitButton = tipped(button(t.pane.fit, () => this.fit()), t.pane.fitTip);
    const close = tipped(button(t.pane.close, () => host.close()), host.of === 'hallway' ? TEXT.interior.hallShape.closeTip : t.pane.closeTip);
    const top = el('div', 'draw-row');
    top.append(this.name, this.stepper, el('span', 'grow'), this.alike, this.moves, this.reach.element, this.undo, this.fitButton, close);

    this.slider.type = 'range';
    this.slider.min = '0';
    this.slider.setAttribute('aria-label', t.pane.radius);
    this.slider.addEventListener('input', () => {
      host.letGo();
      acts.slide(Number(this.slider.value));
    });
    this.slider.addEventListener('change', () => void acts.slid());
    this.radius.title = t.pane.radiusTip;
    this.radius.append(el('span', 'form-word', t.pane.radius), this.slider, this.radiusIs);
    this.dropCorner = tipped(button(t.pane.deleteCorner, () => void acts.deleteCorner()), t.pane.deleteCornerTip);
    this.dropSection = tipped(button(t.pane.deleteSection, () => void acts.deleteSection()), t.pane.deleteSectionTip);
    this.again = tipped(button(t.card.redraw, () => void acts.redraw()), t.card.redrawTip);
    this.newForm = tipped(button(t.start.title, () => host.newForm(), 'primary'), t.start.tip);
    const next = el('div', 'draw-row');
    next.append(this.line, this.radius, this.dropCorner, this.dropSection, this.again, this.newForm);

    this.start = new Choices(t.start.title, STARTS.map((s) => [s, t.start[s], t.start[`${s}Tip`]]), (start) => void acts.beginAs({ start }));
    this.way = new Choices(t.start.way, WAYS.map((w) => [w, t.start.ways[w], t.start.waysTip[w]]), (axis) => void acts.beginAs({ axis }));
    const number = (text: string): number => (text.trim() === '' ? NaN : Number(text.trim().replace(/\s*%$/, '')));
    this.points = new TypedField({
      take: (text) => {
        const n = number(text);
        if (!Number.isInteger(n) || n < POINTS.least || n > POINTS.most) return t.start.pointsRange(POINTS.least, POINTS.most);
        void acts.beginAs({ points: n });
        return null;
      },
    });
    this.corner = new TypedField({
      unit: () => '%',
      take: (text) => {
        const n = number(text);
        if (!(n >= 0 && n <= 50)) return t.start.cornerRange;
        void acts.beginAs({ corner: n / 100 });
        return null;
      },
    });
    for (const [row, word, tip, f] of [[this.pointsRow, t.start.points, t.start.pointsTip, this.points], [this.cornerRow, t.start.corner, t.start.cornerTip, this.corner]] as const) {
      row.title = tip;
      f.input.setAttribute('aria-label', word);
      row.append(el('span', 'form-word', word), f.element);
    }
    this.begun.append(this.start.element, this.wayWord, this.way.element, this.pointsRow, this.cornerRow);

    const [side, section] = [el('div', 'draw-area form-side'), el('div', 'draw-area form-section')];
    this.above = new DrawSheet(side, {
      label: t.pane.sideDrawing, hand: ctx, view: () => (state.shape ? this.views.form : this.views.ship), shown: () => host.shown(),
      draw: (c, s) => drawFormSide(c, { ...this.sideOf(), ...s }),
      press: (p) => this.onSide(p),
      double: (p) => {
        const hit = this.sideHit(p);
        const f = state.shape;
        if (hit && 'between' in hit) void acts.addSection(hit.between);
        else if (hit && 'after' in hit && f) void acts.addSection((f.sections[hit.after]!.at + f.sections[hit.after + 1]!.at) / 2);
      },
      point: (p) => this.overSide(p),
    });
    this.below = new DrawSheet(section, {
      label: t.pane.drawing, hand: ctx, view: () => this.views.section, shown: () => host.shown() && state.shape !== null,
      draw: (c, s) => {
        const look = this.sectionLook();
        if (look) drawFormSection(c, { ...look, ...s });
      },
      press: (p) => this.onSection(p),
      double: (p) => this.doubleSection(p),
      point: (p) => this.overSection(p),
    });
    this.loopsBar.setAttribute('role', 'tablist');
    this.loopsBar.hidden = true;
    this.element.append(top, next, this.begun, side, this.loopsBar, section, this.figures);
    this.element.addEventListener('pointerenter', () => void (this.inside = true));
    this.element.addEventListener('pointerleave', () => void (this.inside = false));
    this.offs.push(state.onChange((what) => this.changed(what)), ctx.view.onUnits(() => this.changed('shape')));
    this.rows();
  }

  private changed(what: FormChange): void {
    if (what === 'form') {
      this.above.cancel();
      this.below.cancel();
      this.views.form.fit = this.views.section.fit = true;
      this.between = null;
      // The upper sheet has all of the pane now, or a strip of it.
      this.rows();
      this.resized();
    } else if (what !== 'hot') this.rows();
    this.draw();
  }
  private draw(): void {
    if (this.gone) return;
    this.above.draw();
    this.below.draw();
  }

  /** While something is dragged, in either drawing or in the view, both keep their scale. */
  private still(of: 'form' | 'section', make: () => Box2): Box2 {
    if (!this.boxes[of] || !this.state.isAhead) this.boxes[of] = make();
    return this.boxes[of]!;
  }

  /** All of the section in sight, and all of the ship above it. */
  fit(): void {
    this.above.fit();
    if (this.state.shape) this.below.fit();
  }
  /** The place beside the view has another width, or the pane came back to it. */
  resized(): void {
    if (this.gone) return;
    this.above.resized();
    this.below.resized();
  }
  /** Who shows the pane has something new to say in its rows. */
  refresh(): void {
    if (!this.gone) this.rows();
  }

  // ------------------------------------------------------------------ the rows

  private hint(): string {
    const { state } = this;
    const t = TEXT.model.form;
    const f = state.shape;
    if (!f) return state.forms.length ? t.pane.pick : t.pane.noForms;
    if (state.ctx.view.edit.on) return t.pane.editing;
    if (state.state === 'byHand') return t.card.byHand;
    if (this.crosses(f)) return t.pane.crosses;
    if (state.corner !== null) return t.pane.cornerPicked;
    if (this.host.taking()) return t.view.taking;
    return f.sections.length === 2 ? t.pane.between : t.pane.corner;
  }
  private crosses(f: api.FormShape): boolean {
    const active = this.state.activeShape ?? f;
    return whyNot(outlineOfSection(active, this.state.section)) === 'crosses';
  }

  private rows(): void {
    const { state, acts } = this;
    const t = TEXT.model.form;
    const { shape: f, section, corner, free } = state;
    const units = state.ctx.units();
    this.element.classList.toggle('ship', f === null);
    setText(this.name, f ? state.name : t.pane.none);
    this.name.title = f ? state.name : '';
    for (const e of [this.stepper, this.alike, this.moves, this.reach.element, this.undo, this.fitButton]) e.hidden = f === null;
    if (f) {
      this.alike.classList.toggle('on', f.half);
      this.alike.setAttribute('aria-pressed', String(f.half));
      this.alike.disabled = !free;
      this.alike.title = f.half ? t.card.alikeOffTip : t.card.alikeTip[keptHalf(f)];
    }
    setText(this.count, f ? `${t.pane.section} ${t.pane.of(section + 1, f.sections.length)}` : '');
    this.reach.show(state.reach);
    this.undo.disabled = state.ctx.actions.available('edit.undo', state.ctx.view.mode) !== true;

    const hint = this.hint();
    setText(this.line, hint);
    this.line.title = this.host.taking() && corner === null ? withKeys(t.view.takingTip, state.ctx.keymap()) : hint;
    const inHand = f !== null && free && corner !== null && state.activeShape !== null;
    this.radius.hidden = this.dropCorner.hidden = !inHand;
    this.dropSection.hidden = f === null || !free || corner !== null;
    this.again.hidden = state.state !== 'byHand' || state.ctx.view.edit.on;
    this.newForm.hidden = f !== null;
    if (inHand) {
      const af = state.activeShape!;
      const is = cornersOf(af, section, corner).find((c) => c.id === corner)?.radius ?? 0;
      this.slider.step = String(units === 'm' ? 0.01 * M : 0.05);
      this.slider.max = String(Math.max(radiusRoom(af, section, corner), is));
      this.slider.value = String(is);
      setText(this.radiusIs, formatLength(is, units));
      this.dropCorner.disabled = !isActiveCorner(af, section, corner);
    }
    this.drawLoopsBar(f, free);

    const { begun } = acts;
    this.begun.hidden = begun === null;
    const hallway = this.host.of === 'hallway';
    this.way.element.hidden = this.wayWord.hidden = hallway;
    if (begun) {
      this.start.show(begun.other ? null : begun.start);
      this.way.show(begun.axis);
      this.pointsRow.hidden = hallway || begun.start === 'block';
      this.cornerRow.hidden = hallway || begun.start !== 'roundedBox';
      this.points.show(String(begun.points), begun.part);
      this.corner.show(String(Math.round(begun.corner * 1000) / 10), begun.part);
    }

    const words = f ? this.sectionFigures(f, section) : t.pane.all(new Set(state.forms.map((x) => x.of)).size, [...new Map(state.forms.map((x) => [x.of, x.shape.sections.length])).values()].reduce((a, b) => a + b, 0));
    setText(this.figures, f || state.forms.length ? words : '');
    this.figures.title = words;
  }
  private drawLoopsBar(f: api.FormShape | null, free: boolean): void {
    const holes = f?.holes ?? [];
    const show = f !== null && holes.length > 0;
    this.loopsBar.hidden = !show;
    if (!show) {
      this.renderedLoopsKey = '';
      return;
    }
    const focus = this.state.focus;
    const key = JSON.stringify([focus, free, holes.map((h) => [h.id, h.mode])]);
    if (key === this.renderedLoopsKey) return;
    this.renderedLoopsKey = key;

    const H = TEXT.formHoles;
    const items: HTMLElement[] = [];
    const makeTab = (id: 'outer' | string, label: string): HTMLButtonElement => {
      const on = focus === id;
      const b = button(label, () => this.state.pickFocus(id));
      b.classList.add('form-loop-btn');
      b.classList.toggle('on', on);
      b.dataset.loop = id;
      b.setAttribute('role', 'tab');
      b.setAttribute('aria-selected', String(on));
      return b;
    };
    items.push(makeTab('outer', H.outer));
    holes.forEach((h, i) => items.push(makeTab(h.id, H.holeName(i + 1))));
    const add = button('+', () => void this.acts.addHole());
    add.classList.add('form-loop-btn');
    add.title = H.addAnother;
    add.setAttribute('aria-label', H.addAnother);
    add.dataset.addHoleTab = '';
    add.disabled = !free;
    items.push(add);
    this.loopsBar.replaceChildren(...items);
  }

  private sectionFigures(f: api.FormShape, i: number): string {
    const t = TEXT.model.form.pane;
    const units = this.state.ctx.units();
    const s = sizeOf(f, i);
    const step = i > 0 && Math.abs(f.sections[i]!.at - f.sections[i - 1]!.at) < 1e-6;
    return [t.figures(formatLength(s.width, units), formatLength(s.height, units), cornerCount(f, i)), ...(step ? [t.step] : [])].join(' ');
  }

  // ------------------------------------------------------------------ the ship from the side

  private sideOf(): Omit<FormSideLook, 'size' | 'scale' | 'middle'> {
    const { state } = this;
    const { part, shape, section } = state;
    return { units: state.ctx.units(), forms: state.forms, form: part !== null && shape ? { part, shape, section } : null, locked: !state.free, hot: state.hot, between: this.between, ends: state.endNames };
  }
  private sideHit({ px }: SheetPlace): ReturnType<typeof hitFormSide> {
    return hitFormSide(px, { ...this.sideOf(), ...this.above.sight });
  }
  private onSide(p: SheetPlace): SheetPress | null {
    const { state, acts } = this;
    const hit = this.sideHit(p);
    const f = state.shape;
    if (!hit) return null;
    if ('form' in hit) {
      return {
        begin: null,
        click: () => {
          state.ctx.selection.click(hit.form);
          // Picked here and not in the view, it may be out of sight there.
          void state.ctx.actions.run('view.frameSelected', state.ctx.view.mode);
        },
      };
    }
    if (f && 'after' in hit) {
      return {
        begin: () => {
          this.host.letGo();
          return acts.newSection(hit.after, hit.edge, p.at);
        },
        click: () => undefined,
      };
    }
    if (!f || !('section' in hit)) return { begin: null, click: () => undefined };
    return {
      begin: () => {
        this.host.letGo();
        return hit.edge ? acts.edge(hit.section, hit.edge, p.at) : acts.section(hit.section, alongAt(f, p.at[0]));
      },
      click: () => state.pickSection(hit.section),
    };
  }
  private overSide(p: SheetPlace | null): string {
    const { state } = this;
    const hit = p && this.sideHit(p);
    const f = state.shape;
    // Only where a section would go: between the first and the last.
    const at = hit && 'between' in hit ? hit.between : null;
    const between = at !== null && f && state.free && f.sections.some((s, i) => i > 0 && (at - s.at) * (at - f.sections[i - 1]!.at) < 0) ? at : null;
    if (between !== this.between) {
      this.between = between;
      this.above.draw();
    }
    state.hot = hit && !('between' in hit) ? hit : null;
    if (!hit || 'between' in hit) return '';
    if ('after' in hit) return 'move';
    return 'form' in hit ? 'pointer' : state.free ? (hit.edge ? 'ns-resize' : 'ew-resize') : 'pointer';
  }

  // ------------------------------------------------------------------ the section

  private sectionLook(): Omit<FormSectionLook, 'size' | 'scale' | 'middle'> | null {
    const { state } = this;
    const { shape, section, corner, hot, focus } = state;
    return shape && { units: state.ctx.units(), ends: state.endNames, shape, section, corner, focus, hot: hot && 'corner' in hot ? hot.corner : null, stretch: hot && 'stretch' in hot ? hot : null, locked: !state.free, wrong: this.crosses(shape) };
  }
  /** Room for every section, so that the drawing keeps its scale from one to the next. */
  private sectionBounds(): Box2 {
    const f = this.state.shape;
    const all = f?.sections.map((_, i) => sizeOf(f, i)) ?? [];
    if (!all.length) return { x0: -LEAST[0] / 2, x1: LEAST[0] / 2, y0: 0, y1: LEAST[1] };
    const [x0, x1] = [Math.min(...all.map((s) => s.center - s.width / 2)), Math.max(...all.map((s) => s.center + s.width / 2))];
    const [y0, y1] = [Math.min(...all.map((s) => s.low)), Math.max(...all.map((s) => s.low + s.height))];
    const [x, y] = [Math.max(0, LEAST[0] - (x1 - x0)) / 2, Math.max(0, LEAST[1] - (y1 - y0)) / 2];
    return { x0: x0 - x, x1: x1 + x, y0: y0 - y, y1: y1 + y };
  }
  private sectionHit({ px }: SheetPlace): ReturnType<typeof hitFormSection> {
    const look = this.sectionLook();
    return look && hitFormSection(px, { ...look, ...this.below.sight });
  }
  private onSection(p: SheetPlace): SheetPress {
    const { state, acts } = this;
    const hit = this.sectionHit(p);
    if (hit && 'hole' in hit) {
      return {
        begin: null,
        click: () => state.pickFocus(hit.hole),
      };
    }
    if (hit && 'inside' in hit) {
      return {
        begin: () => {
          this.host.letGo();
          state.pickCorner(null);
          return acts.whole(p.at);
        },
        click: () => state.pickCorner(null),
      };
    }
    if (hit && 'stretch' in hit) {
      return {
        begin: () => {
          this.host.letGo();
          return acts.newCorner(hit.stretch, hit.t, p.at);
        },
        click: () => state.pickCorner(null),
      };
    }
    if (!hit || !('corner' in hit)) return { begin: null, click: () => state.pickCorner(null) };
    return {
      begin: () => {
        this.host.letGo();
        return acts.corner(hit.corner, p.at);
      },
      click: () => state.pickCorner(hit.corner),
    };
  }
  private doubleSection(p: SheetPlace): void {
    const hit = this.sectionHit(p);
    if (!hit || 'corner' in hit || 'inside' in hit || 'hole' in hit) return;
    if ('round' in hit) return this.state.ctx.status(TEXT.model.form.pane.rounded, 'problem');
    this.host.letGo();
    void this.acts.addCorner(hit.stretch, hit.t);
  }
  private overSection(p: SheetPlace | null): string {
    const hit = p && this.sectionHit(p);
    this.state.hot = hit && 'corner' in hit ? { corner: hit.corner } : hit && 'stretch' in hit ? hit : null;
    if (hit && 'hole' in hit) return 'pointer';
    if (hit && 'inside' in hit) return this.state.activeShape?.half ? 'ns-resize' : 'move';
    return hit && ('corner' in hit || 'stretch' in hit) ? 'move' : '';
  }

  // ------------------------------------------------------------------ keys

  /** A key press before the view and the actions have it: Page Up and Page Down, Delete, Home, Esc, and all of them while something is dragged. True when taken. */
  key(e: KeyboardEvent): boolean {
    for (const sheet of [this.above, this.below]) if (sheet.pressed) return sheet.key(e);
    // Elsewhere they are the view's: Delete there deletes the part.
    if (!this.inside || !this.host.shown() || typingInField(e)) return false;
    if (!this.takes(e)) return false;
    e.preventDefault();
    return true;
  }
  private takes(e: KeyboardEvent): boolean {
    const { state, acts, host } = this;
    const { ctx } = state;
    const does = actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, ['object', 'window'], ctx.keymap());
    if (does === 'view.frameAll') this.fit();
    else if (does === 'tool.cancel') {
      if (state.corner !== null) state.pickCorner(null);
      else if (host.taking()) host.letGo();
      else if (host.of === 'hallway') return false;
      else if (state.part !== null) ctx.selection.set([]);
      else return false;
    } else if (state.part === null) return false;
    else if (does === 'object.delete') void (state.corner !== null ? acts.deleteCorner() : acts.deleteSection());
    else if ((e.code === 'PageUp' || e.code === 'PageDown') && !ctrlHeld(e) && !e.shiftKey && !e.altKey) state.pickSection(state.section + (e.code === 'PageUp' ? 1 : -1));
    else return false;
    return true;
  }
  keyUp(e: KeyboardEvent): void {
    this.above.keyUp(e);
    this.below.keyUp(e);
  }
  /** A drag runs here, which no command may cut into. */
  get busy(): boolean {
    return this.above.busy || this.below.busy;
  }

  dispose(): void {
    if (this.gone) return;
    this.above.dispose();
    this.below.dispose();
    this.gone = true;
    for (const off of this.offs.splice(0)) off();
    this.element.remove();
  }
}

/** The form's half of the page: one state, one set of acts and one drawing in the view for its whole life, and the pane while it is open. */
export class FormTools {
  readonly state: FormState;
  readonly acts: FormActs;
  readonly view: FormInView;
  private pane: FormPane | null = null;
  private place: SidePane | null = null;
  private tabNow: FrameTab | null = null;
  /** The tabs where the pane is open. */
  private readonly open_ = new Set<FrameTab>();
  /** The form whose pane the user put away on Model: it stays away until another is picked. */
  private putAway: number | null = null;
  private readonly listeners = new Set<() => void>();

  constructor(readonly ctx: WorkspaceContext) {
    this.state = new FormState(ctx);
    this.acts = new FormActs(this.state);
    this.view = new FormInView(this.state, this.acts, () => this.shown);
    this.view.onTaking(() => {
      this.pane?.refresh();
      this.tell();
    });
    this.state.onChange((what) => {
      if (what === 'form') this.picked();
    });
  }

  /** The pane stands beside the view. */
  get shown(): boolean {
    return this.pane !== null && this.place?.shown === 'form';
  }
  /** Loft is on: the view's clicks draw a new form. */
  get drawing(): boolean {
    return this.view.taking;
  }
  /** Calls `fn` when the pane comes or goes, or Loft goes on or off; answers what stops it. */
  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }
  private tell(): void {
    for (const fn of [...this.listeners]) fn();
  }

  private picked(): void {
    const { part } = this.state;
    if (part !== this.putAway) this.putAway = null;
    if (part !== null && this.tabNow === 'model' && this.putAway === null && !this.ctx.view.edit.on) this.show();
  }
  /** A tab puts the view on the page (model-workspace.ts viewFrame): Model and Interior may have the pane, the others put it away. */
  tab(now: FrameTab): void {
    if (now !== this.tabNow) this.view.letGo();
    this.tabNow = now;
    if (this.open_.has(now)) this.show();
    else this.hide();
    // A form picked on another tab shows its sections here.
    this.picked();
  }

  /** Loft: a new form begins, and the pane opens. */
  begin(): void {
    if (this.tabNow !== 'model' && this.tabNow !== 'interior') this.ctx.goTo('model');
    this.show();
    void this.acts.begin('block', 'y').then((made) => {
      if (made && this.acts.begun) this.view.take();
      this.pane?.refresh();
    });
  }
  /** Loft again while it is on: the view's clicks are its own again. What was drawn stays. */
  end(): void {
    this.view.letGo();
  }
  /** Open Its Sections, for the picked form. The UV editor gives its place to it, as its own command closes it. */
  open(): void {
    this.putAway = null;
    this.show();
    if (this.place?.shown === 'uv') void this.ctx.actions.run('uv.editor', this.ctx.view.mode);
  }
  /** Puts the pane away; the form stays picked. The Plan button on Interior asks it, too. */
  close(): void {
    if (this.tabNow) this.open_.delete(this.tabNow);
    this.putAway = this.state.part;
    this.view.letGo();
    this.hide();
  }

  private show(): void {
    const frame = frameStrips()?.centre;
    if (!frame || (this.tabNow !== 'model' && this.tabNow !== 'interior')) return;
    this.open_.add(this.tabNow);
    if (!this.place) {
      this.place = sidePane(frame);
      this.place.onChange(() => {
        this.view.wish();
        this.tell();
      });
    }
    const pane = (this.pane ??= new FormPane(this.state, this.acts, {
      close: () => this.close(), newForm: () => void this.ctx.actions.run('tool.loft', this.ctx.view.mode), shown: () => this.shown, taking: () => this.view.taking, letGo: () => this.view.letGo(),
    }));
    this.place.show('form', pane.element, { changed: () => pane.resized(), viewMin: () => VIEW_MIN_PX });
  }
  private hide(): void {
    const { pane } = this;
    if (!pane) return;
    this.pane = null;
    this.place?.hide('form');
    pane.dispose();
    this.view.wish();
  }

  key(e: KeyboardEvent): boolean {
    return this.pane?.key(e) ?? false;
  }
  keyUp(e: KeyboardEvent): void {
    this.pane?.keyUp(e);
  }
  get busy(): boolean {
    return this.pane?.busy ?? false;
  }
  /** Resolves once the steps asked for so far are made: an undo waits, so that it takes back the newest. */
  settled(): Promise<void> {
    return this.acts.settled();
  }
}

let made: FormTools | null = null;
/** The page's one. */
export const formTools = (ctx: WorkspaceContext): FormTools => (made ??= new FormTools(ctx));

onPageStart((ctx) => void formTools(ctx));
takeKeys({ key: (e) => made?.key(e) ?? false, keyUp: (e) => made?.keyUp(e), busy: () => made?.busy ?? false, beforeUndo: async () => made?.settled() });

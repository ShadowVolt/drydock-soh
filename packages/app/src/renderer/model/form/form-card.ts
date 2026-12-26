// SPDX-License-Identifier: MIT
// A picked form's card in the right column, on Model and on Interior: Open Its Sections, the section in hand in numbers, all of them as a table, Smooth,
// Symmetry, Both Sides, Ends, what stands on it before anything is touched, and what to do when it was shaped by hand since. Out of
// sight while no picked part has a form.
//
// The table is what Loft always had: every section with its place, width, height and the height of its middle, each to be typed. A field that is
// entered takes its own section in hand, and goes as far as Moves says.
import './form.css';
import * as api from '@drydock-soh/core/api';
import { withKeys } from '../../../shared/keys';
import { FEET_PER_METER } from '../../../shared/grid-snap';
import { TEXT } from '../../../shared/text';
import { button, Check, field, lengthText, TypedField } from '../../interior/fields';
import type { InteriorPanel } from '../../interior/deps';
import { el, setText, syncChildren } from '../../systems/dom';
import { parseLength } from '../../units';
import { commitEditsOrReport, reportRefusal, type WorkspaceContext } from '../../workspaces';
import { rowOf } from '../../view/part-rows';
import { ACROSS_UP, ALONG, keptHalf, LEAST_FT, sizeOf, toShip } from './form-shape';
import { formTools, type FormTools } from './form-pane';
import type { FormChange } from './form-state';

/** How far past the last section the next one stands. */
const PAST_FT = 2 * FEET_PER_METER;
const ENDS: readonly api.FormShape['ends'][] = ['both', 'start', 'end', 'none'];
/** The numbers of a section, in the order they are shown. */
const NUMBERS = ['along', 'width', 'height', 'across', 'center'] as const;
type Number_ = (typeof NUMBERS)[number];
/** Those that have another word for each way the sections can stand. */
const NAMED = ['along', 'across', 'center'] as const;

/** A section's row in the table: its key is the part's and the section's id, so that what is half typed stays with it. */
interface Row {
  readonly element: HTMLElement;
  readonly fields: Readonly<Record<Number_, TypedField<string>>>;
}

export class FormCard implements InteriorPanel {
  readonly element = el('div', 'form-card');
  private readonly name: TypedField<number>;
  private readonly badgeRow = el('div', 'kind-badge-row');
  private readonly badge = el('span', 'kind-badge');
  private readonly open: HTMLButtonElement;
  private readonly makeWindow: HTMLButtonElement;
  private readonly byHand = el('div', 'form-buttons');
  private readonly cutsRow = el('div', 'form-buttons');
  private readonly cutsLabel = el('span', 'form-dim');
  private readonly stands = el('p', 'form-dim');
  private readonly smooth: Check;
  private readonly alike: Check;
  private readonly bothSides: Check;
  /** A linked copy that isn't across from it anymore. */
  private readonly strayed = el('p', 'form-dim', TEXT.model.form.card.strayed);
  private readonly ends = new Map<api.FormShape['ends'], HTMLButtonElement>();
  private readonly holesWrap = el('div', 'form-holes');
  private renderedHolesKey = '';
  private readonly numbers = el('div', 'form-numbers');
  private readonly own: Readonly<Record<Number_, TypedField<string>>>;
  private readonly labels: Readonly<Record<Number_, HTMLElement>>;
  private readonly rows = new Map<string, Row>();
  private readonly list = el('div', 'form-rows');
  private readonly dropSection: HTMLButtonElement;
  private readonly offs: (() => void)[] = [];
  private due = false;
  private gone = false;

  /** `shown` is told whenever the card comes or goes: its group in the column goes with it. */
  constructor(private readonly ctx: WorkspaceContext, private readonly shown: (on: boolean) => void = () => undefined, private readonly tools: FormTools = formTools(ctx)) {
    const { state, acts } = tools;
    const t = TEXT.model.form;
    const tipped = (b: HTMLButtonElement, tip: string): HTMLButtonElement => {
      this.offs.push(ctx.keyTip(b, () => withKeys(tip, ctx.keymap())));
      return b;
    };
    this.name = new TypedField<number>({ take: (text, part) => (void this.rename(part, text), null) });
    this.open = tipped(button(t.card.open, () => tools.open()), t.card.openTip);
    this.makeWindow = tipped(button(t.card.makeWindow, () => void this.toWindow()), t.card.makeWindowTip);
    this.makeWindow.dataset.makeWindow = '';
    this.byHand.append(el('span', '', t.card.byHand), tipped(button(t.card.redraw, () => void acts.redraw()), t.card.redrawTip));
    const clearCuts = tipped(button(t.card.clearCuts, () => void acts.clearCuts()), t.card.clearCutsTip);
    clearCuts.dataset.clearCuts = '';
    this.cutsRow.append(this.cutsLabel, clearCuts);
    this.cutsRow.hidden = true;
    this.smooth = new Check(t.card.smooth, (on) => void acts.smooth(on), t.card.smoothTip);
    this.alike = new Check(t.card.alike, (on) => void acts.alike(on).then(() => this.later()));
    this.bothSides = new Check(t.card.bothSides, (on) => void acts.bothSides(on).then(() => this.later()), t.card.bothSidesTip);
    const ends = el('div', 'seg');
    ends.setAttribute('role', 'group');
    for (const e of ENDS) {
      const b = button(t.card.end[e], () => void acts.ends(e));
      b.dataset.value = e;
      this.ends.set(e, b);
      ends.append(b);
    }

    this.own = this.fields();
    this.labels = { along: el('div'), width: field(t.card.width, this.own.width.element), height: field(t.card.height, this.own.height.element), across: el('div'), center: el('div') };
    // Three of them are called by the way the sections stand.
    for (const n of NAMED) this.labels[n].append(field('', this.own[n].element, n === 'along' ? t.card.alongTip : undefined));
    this.numbers.append(...NUMBERS.map((n) => this.labels[n]));
    const add = tipped(button(t.card.addSection, () => void acts.addHalfway()), t.card.addSectionTip);
    this.dropSection = tipped(button(t.pane.deleteSection, () => void acts.deleteSection()), t.pane.deleteSectionTip);
    const past = tipped(button(t.card.addPast, () => this.addPast()), t.card.addPastTip);
    const buttons = el('div', 'form-buttons');
    buttons.append(add, past, this.dropSection);
    const head = el('div', 'form-row form-head');
    head.append(...NUMBERS.map((n) => {
      const word = el('span', '', t.card.columns[n]);
      word.dataset.of = n;
      return word;
    }));
    this.numbers.append(buttons, el('div', 'form-sub', t.card.all), head, this.list);

    const opens = el('div', 'form-buttons');
    opens.append(this.open, this.makeWindow);
    this.badgeRow.append(this.badge);
    this.element.append(this.badgeRow, field(t.card.name, this.name.element), opens, this.byHand, this.cutsRow, this.stands, this.smooth.element, this.alike.element, this.bothSides.element, this.strayed, field(t.card.ends, ends, t.card.endsTip), this.holesWrap, el('div', 'form-sub', t.card.section), this.numbers);
    this.element.firstElementChild?.classList.add('form-name');
    this.offs.push(state.onChange((what) => this.changed(what)), tools.onChange(() => this.later()), ctx.view.onUnits(() => this.later()));
    this.element.hidden = true;
    this.shown(false);
    this.draw();
  }

  /** The Interior tab tells its panels so of its own state. What the card shows comes by FormState.onChange. */
  update(): void {
    // Nothing of Interior's state is in it.
  }
  private changed(what: FormChange): void {
    if (what === 'hot') return this.light();
    if (what === 'form') return this.draw();
    this.later();
  }
  /** Once for all that changed together, and once a frame in a drag. */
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

  private async toWindow(): Promise<void> {
    const part = this.tools.state.part;
    if (part === null) return;
    await commitEditsOrReport(this.ctx.session.host, TEXT.interior.links.label.add.canopy, [api.makeWindowFromPart(part)], this.ctx.status);
  }

  // ------------------------------------------------------------------ what it shows

  private draw(): void {
    const { state } = this.tools;
    const { part, shape: f, section, free } = state;
    const t = TEXT.model.form;
    const there = part !== null && f !== null;
    if (this.element.hidden === there) {
      this.element.hidden = !there;
      this.shown(there);
    }
    if (!there) return;
    const units = this.ctx.units();
    const names = this.ctx.session.host.companion.names;
    this.name.show(Object.hasOwn(names, String(part)) ? names[String(part)]! : '', part);
    this.name.input.placeholder = state.name;
    this.open.hidden = this.tools.shown;
    const partRow = rowOf(this.ctx.session.host.design, part);
    this.makeWindow.hidden = !partRow || (partRow.typeName !== 'Hull' && partRow.typeName !== 'Mesh');
    const kb = TEXT.interior.room.kindBadge;
    const isByHand = state.state === 'byHand';
    setText(this.badge, isByHand ? kb.editedMesh : kb.loft);
    this.badge.title = isByHand ? kb.editedFormTip : kb.loftTip;
    this.badge.classList.toggle('auto', !isByHand);
    this.badge.classList.toggle('edited', isByHand);
    this.byHand.hidden = !isByHand;
    // Not worked out anew at every move of a drag.
    if (!state.isAhead) {
      const { design: d, companion: c } = this.ctx.session.host;
      let cutCount = 0;
      try {
        cutCount = api.cutsOf(d, c, part).length;
      } catch {
        cutCount = 0;
      }
      this.cutsRow.hidden = cutCount === 0;
      if (cutCount > 0) setText(this.cutsLabel, `${t.card.cuts}: ${cutCount}`);
      const on = state.stands;
      const what = on ? [[on.plates, t.card.plates], [on.ribs, t.card.ribs], [on.others, t.card.others]] as const : [];
      const words = what.flatMap(([n, say]) => (n > 0 ? [say(n)] : []));
      this.stands.hidden = words.length === 0;
      if (on) setText(this.stands, t.card.stands(t.card.and(words), on.plates + on.ribs + on.others));
    }
    const off = free ? null : t.card.locked;
    this.smooth.show(f.smooth, off);
    this.alike.show(f.half, off);
    this.alike.element.title = f.half ? t.card.alikeOffTip : t.card.alikeTip[keptHalf(f)];
    this.strayed.hidden = state.strayed === null;
    const middle = !state.bothSides && state.overMiddle ? t.card.overMiddle : null;
    // One that was shaped by hand has its other side too.
    this.bothSides.show(state.bothSides, this.ctx.view.edit.on ? t.card.locked : middle);
    this.bothSides.element.title = middle ?? t.card.bothSidesTip;
    for (const [e, b] of this.ends) {
      b.classList.toggle('on', e === f.ends);
      b.setAttribute('aria-pressed', String(e === f.ends));
      b.disabled = !free;
    }
    this.labels.across.hidden = f.half;
    this.numbers.classList.toggle('apart', !f.half);
    for (const n of NAMED) {
      const word = t.card[n][f.axis];
      setText(this.labels[n].querySelector<HTMLElement>('.name')!, word);
      this.own[n].input.setAttribute('aria-label', word);
    }
    this.dropSection.disabled = !free || f.sections.length < 3;
    this.drawHoles(part, f, units, free);

    const key = (i: number): string => `${part}:${f.sections[i]!.id}`;
    const texts = f.sections.map((s, i): Readonly<Record<Number_, string>> => {
      const z = sizeOf(f, i);
      return { along: lengthText(toShip(f, ALONG[f.axis], s.at), units), width: lengthText(z.width, units), height: lengthText(z.height, units), across: lengthText(toShip(f, ACROSS_UP[f.axis][0], z.center), units), center: lengthText(toShip(f, ACROSS_UP[f.axis][1], z.middle), units) };
    });
    for (const n of NUMBERS) this.own[n].show(texts[section]![n], key(section), off);
    const wanted = new Set(f.sections.map((_, i) => key(i)));
    for (const k of [...this.rows.keys()]) if (!wanted.has(k)) this.rows.delete(k);
    const rows = f.sections.map((_, i) => {
      const k = key(i);
      let row = this.rows.get(k);
      if (!row) this.rows.set(k, (row = this.row(k)));
      for (const n of NUMBERS) row.fields[n].show(texts[i]![n], k, off);
      const on = i === section;
      if (on && !row.element.classList.contains('on')) queueMicrotask(() => row.element.scrollIntoView?.({ block: 'nearest' }));
      row.element.classList.toggle('on', on);
      return row.element;
    });
    syncChildren(this.list, rows);
    this.light();
  }
  private drawHoles(part: number, f: api.FormShape, units: 'm' | 'ft', free: boolean): void {
    const H = TEXT.formHoles;
    const holes = f.holes ?? [];
    const recessed = f.ends === 'start' || f.ends === 'end';
    const key = JSON.stringify([part, units, free, f.ends, holes.map((h) => [h.id, h.mode, h.thickness, Boolean(h.half)])]);
    if (key === this.renderedHolesKey) return;
    this.renderedHolesKey = key;

    const { acts } = this.tools;
    const out: HTMLElement[] = [el('div', 'form-sub', H.title)];
    holes.forEach((h, i) => {
      const box = el('div', 'form-hole-item');
      box.dataset.holeId = h.id;

      const head = el('div', 'form-hole-head');
      const name = el('span', 'form-hole-name', H.holeName(i + 1));
      const rm = button(H.remove, () => void acts.removeHole(h.id));
      rm.title = H.removeTip;
      rm.dataset.removeHole = h.id;
      rm.disabled = !free;
      head.append(name, rm);
      box.append(head);

      const modeSeg = el('div', 'seg');
      modeSeg.setAttribute('role', 'group');
      for (const [m, label] of [['follow', H.modeFollow], ['custom', H.modeCustom]] as const) {
        const b = button(label, () => void acts.setHoleMode(h.id, m));
        b.dataset.value = m;
        b.dataset.holeMode = `${h.id}:${m}`;
        b.classList.toggle('on', h.mode === m);
        b.setAttribute('aria-pressed', String(h.mode === m));
        b.disabled = !free;
        modeSeg.append(b);
      }
      box.append(modeSeg);

      if (h.mode === 'follow') {
        const tf = new TypedField<string>({
          unit: () => units,
          take: (text) => {
            const ft = parseLength(text, units);
            if (ft === null) return TEXT.units.notALength(text);
            if (!(ft > 0)) return TEXT.interior.room.overZero;
            void acts.setHoleThickness(h.id, ft);
            return null;
          },
        });
        tf.input.dataset.holeThickness = h.id;
        tf.input.setAttribute('aria-label', H.wallThickness);
        tf.show(lengthText(h.thickness, units), `${part}:${h.id}:t`, free ? null : TEXT.model.form.card.locked);
        box.append(field(H.wallThickness, tf.element, H.wallThicknessTip));
      } else {
        const sym = new Check(H.symmetry, (on) => void acts.setHoleHalf(h.id, on), H.symmetryTip);
        sym.element.querySelector('input')?.setAttribute('data-hole-symmetry', h.id);
        sym.show(Boolean(h.half), free ? null : TEXT.model.form.card.locked);
        box.append(sym.element);

        const editBtn = button(H.editIn2d, () => {
          this.tools.state.pickFocus(h.id);
          this.tools.open();
        });
        editBtn.dataset.holeEdit = h.id;
        editBtn.title = H.editIn2dTip;
        editBtn.disabled = !free;
        box.append(editBtn);
      }

      if (recessed && h.mode === 'custom') {
        const bw = new TypedField<string>({
          unit: () => units,
          take: (text) => {
            const ft = parseLength(text, units);
            if (ft === null) return TEXT.units.notALength(text);
            if (!(ft > 0)) return TEXT.interior.room.overZero;
            void acts.setHoleThickness(h.id, ft);
            return null;
          },
        });
        bw.input.dataset.holeBackwall = h.id;
        bw.input.setAttribute('aria-label', H.backWall);
        bw.show(lengthText(h.thickness, units), `${part}:${h.id}:bw`, free ? null : TEXT.model.form.card.locked);
        box.append(field(H.backWall, bw.element, H.backWallTip));
      }

      out.push(box);
    });

    const addBtn = button(holes.length === 0 ? H.addHole : H.addAnother, () => void acts.addHole());
    addBtn.title = H.addTip;
    addBtn.dataset.addHole = '';
    addBtn.disabled = !free;
    const btnRow = el('div', 'form-buttons');
    btnRow.append(addBtn);
    out.push(btnRow);

    this.holesWrap.replaceChildren(...out);
  }

  /** White is what is pointed at, in the pane or the view as here. */
  private light(): void {
    const { hot, part, shape } = this.tools.state;
    const id = hot && 'section' in hot ? shape?.sections[hot.section]?.id : undefined;
    for (const [k, row] of this.rows) row.element.classList.toggle('hot', id !== undefined && k === `${part}:${id}`);
  }

  // ------------------------------------------------------------------ its fields

  private fields(): Readonly<Record<Number_, TypedField<string>>> {
    const unit = (): string => this.ctx.units();
    const make = (n: Number_): TypedField<string> => {
      const f = new TypedField<string>({ unit, take: (text, key) => this.enter(n, text, key) });
      f.input.dataset.field = n;
      return f;
    };
    return { along: make('along'), width: make('width'), height: make('height'), across: make('across'), center: make('center') };
  }
  private row(key: string): Row {
    const t = TEXT.model.form.card;
    const element = el('div', 'form-row');
    const fields = this.fields();
    const place = (): number => this.sectionOf(key);
    for (const n of NUMBERS) {
      fields[n].input.setAttribute('aria-label', t.columns[n]);
      fields[n].element.dataset.of = n;
      element.append(fields[n].element);
    }
    const drop = button('×', () => void (place() >= 0 && this.tools.acts.deleteSection(place())));
    drop.title = t.removeTip;
    drop.setAttribute('aria-label', t.removeTip);
    element.append(drop);
    // The section it is of comes in hand with the first field one goes into.
    element.addEventListener('focusin', () => void (place() >= 0 && this.tools.state.pickSection(place())));
    element.addEventListener('pointerenter', () => void (place() >= 0 && (this.tools.state.hot = { section: place() })));
    element.addEventListener('pointerleave', () => void (this.tools.state.hot = null));
    return { element, fields };
  }
  /** Which section of the picked form a key names; -1: none of it. */
  private sectionOf(key: string): number {
    const { part, shape } = this.tools.state;
    return shape?.sections.findIndex((s) => `${part}:${s.id}` === key) ?? -1;
  }
  /** Enters a number for the section it was typed for: null when it was taken, else why not. */
  private enter(n: Number_, text: string, key: string): string | null {
    const { state, acts } = this.tools;
    const i = this.sectionOf(key);
    if (i < 0) return null;
    const units = this.ctx.units();
    const ft = parseLength(text, units);
    if (ft === null) return TEXT.units.notALength(text);
    if ((n === 'width' || n === 'height') && ft < LEAST_FT) return TEXT.interior.room.overZero;
    state.pickSection(i);
    if (n === 'along') void acts.placeAt(ft);
    else if (n === 'center' || n === 'across') void acts.center(n === 'center' ? 'up' : 'across', ft);
    else void acts.size(n, ft);
    return null;
  }
  /** Another section past the current end (start when section 0 is picked, else the last), the same size. */
  private addPast(): void {
    void this.tools.acts.addEnd(PAST_FT);
  }
  private async rename(part: number, text: string): Promise<void> {
    try {
      await this.ctx.session.host.companionEdit(api.setPartName(part, text.trim() === '' ? null : text));
    } catch (err) {
      reportRefusal(err, this.ctx.status);
    }
  }

  dispose(): void {
    this.gone = true;
    for (const off of this.offs.splice(0)) off();
    this.element.remove();
  }
}

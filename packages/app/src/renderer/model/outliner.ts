// SPDX-License-Identifier: MIT
// The Outliner: the right panel's Parts group, as Blender's Outliner. A search box over a flat list of the parts, one row a
// part or group (outliner-rows.ts) in words, with an eye and a lock. The handle under it drags the list taller. A click selects the part, Ctrl+click adds it or takes it
// out, Shift+click adds the range from the active row; a hidden or locked row (or one outside local view) selects
// nothing and the status bar says why. The eye and the lock go through the view's own hide and lock path
// (ShownParts.setFlag: the same edit and undo step as H and Lock Selected). A double-click on the label opens a field:
// Enter names the part in the companion (core's setPartName, one undo step "Rename Part"; empty clears it), Esc keeps
// the old name. The game's group field is never touched. In edit mode a row click works as in Blender: another Hull or
// Mesh part takes edit mode over (editModeClick), any other part leaves it. A row click gives the keys back to the view,
// so the filter keeps them only while it is typed in.
//
// The parts only the game reads (view/game-parts.ts) have rows while View › Show Game Parts is on, each with a dot in its
// kind's color; while it is off a line under the list counts them, and its button turns the switch on.
//
// The list follows the design, the companion and the selection (Claude's renames and an undo included), and draws only
// the rows in sight over a spacer the height of the whole list (rowsInSight), so a 5,000-part design scrolls smoothly.
import * as api from '@drydock-soh/core/api';
import { ctrlHeld, withKeys } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { icon } from '../icons';
import { commitEditsOrReport, type WorkspaceContext } from '../workspaces';
import { labelOf, nameIn } from '../view/picking';
import { shapedByHand } from '../view/drawn-forms';
import { editModeClick, formWords, outlinerLeftOut, outlinerRows, partsOnly, propMarkTips, rangeIds, rangeUnlisted, rowsInSight, type OutlinerRow } from './outliner-rows';
import { partRows, rowOf } from '../view/part-rows';
import { kindLook } from '../view/game-parts';
import { groupsOf } from '../view/things';

/** A row's height in px (the look brief's 22 px list rows), and the rows drawn past each end of the list in sight. */
const ROW_PX = 22;
const EXTRA = 5;
/** The list's height before it is laid out (its CSS max-height). */
const VIEW_PX = 220;
/** The least and most the list can be dragged to: four rows, and a share of the window. */
const LEAST_PX = 4 * ROW_PX;
const MOST_OF_WINDOW = 0.8;
/** How tall the user dragged the list, kept while the app is open; null before. */
let tall: number | null = null;

/** A row's eye or lock button; it never takes the focus, so the keys stay with the view. */
function toggleButton(action: 'shown' | 'locked'): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.dataset.action = action;
  return b;
}

/** A mark's element: `text` in a small badge of kind `kind`, with tooltip `tip`. */
function mark(kind: string, text: string, tip: string, name?: string): HTMLElement {
  const m = document.createElement('span');
  m.className = `ol-mark ${kind}`;
  m.textContent = text;
  m.title = tip;
  // The glyphs say nothing aloud, so they get a short name; the long tooltip stays in the title. A prop's name shows as text.
  if (name !== undefined) {
    m.setAttribute('role', 'img');
    m.setAttribute('aria-label', name);
  }
  return m;
}

/**
 * The marks after a row's name. A placed part: the link mark, a dot after it for an override, and a warning mark unless
 * its prop is current, each with its tooltip. A part in a library's prop: the prop's name, dim. Then what it is a piece of (`of`:
 * its hull or station), or its group. A group's row has how many parts it has. A hull form has its sections first, or that it was shaped by
 * hand since (`byHand`).
 */
function propMarks(r: OutlinerRow, of: string, byHand: boolean): HTMLElement[] {
  if (r.group) return [mark('prop', TEXT.things.count(r.group.parts.length), TEXT.things.mark)];
  const short = r.within ?? of;
  return [...kindMark(r), ...formMark(r, byHand), ...ofProp(r), ...(short ? [mark('prop', short, of || short)] : [])];
}

/** The dot before a prop's marks on a part only the game reads, in the color it has in the view. */
function kindMark(r: OutlinerRow): HTMLElement[] {
  if (r.kind === null) return [];
  const t = TEXT.interior;
  const dot = mark('kind', '\u25cf', `${t.game[r.kind]}. ${t.gameParts.tips[r.kind]}`, t.game[r.kind]);
  dot.style.color = `#${kindLook(r.kind).color.toString(16).padStart(6, '0')}`;
  return [dot];
}

function formMark(r: OutlinerRow, byHand: boolean): HTMLElement[] {
  if (!r.form) return [];
  const words = formWords(r.form), t = TEXT.model.form.list;
  return [mark('prop form', byHand ? t.byHand : words, byHand ? `${words}, ${t.byHand}` : words)];
}

function ofProp(r: OutlinerRow): HTMLElement[] {
  const p = r.prop;
  if (!p) return [];
  const t = TEXT.outliner.prop;
  const tips = propMarkTips(p);
  if (p.kind === 'member') return [mark('prop', p.name, tips.link)];
  const out = [mark('link', t.linkMark, tips.link, t.linkName)];
  if (tips.override) out.push(mark('override', t.overrideMark, tips.override, t.overrideName));
  if (tips.status) out.push(mark('warn', t.warnMark, tips.status, t.warnName));
  return out;
}

export class Outliner {
  readonly element: HTMLElement;
  private readonly filterBox: HTMLInputElement;
  private readonly groupBtn: HTMLButtonElement;
  private readonly ungroupBtn: HTMLButtonElement;
  private readonly list: HTMLElement;
  private readonly spacer: HTMLElement;
  private readonly note: HTMLElement;
  /** How many parts of the game's side aren't listed, with the button that lists them. */
  private readonly unlisted: HTMLElement;
  private readonly unlistedText: HTMLElement;
  private rows: OutlinerRow[] = [];
  /** The row elements drawn now, by part id. */
  private readonly drawn = new Map<number, HTMLElement>();
  /** The rename field open now: the part, its row's label when it opened, and the field. */
  private renaming: { id: number; label: string; group?: string; input: HTMLInputElement; off: () => void } | null = null;
  /** The active part the list last scrolled to, so it scrolls only when the active part changes. */
  private shownActive: number | null = null;
  /** The placed props' standings the list last drew, so a library read that changed none draws nothing again. */
  private shownStandings = '';
  private host: WorkspaceContext['session']['host'];
  private readonly offs: (() => void)[] = [];
  /** The part to bring into sight once the list is laid out. */
  private wanted: number | null = null;

  constructor(private readonly ctx: WorkspaceContext) {
    this.element = document.createElement('div');
    this.element.id = 'outliner';
    const field = document.createElement('label');
    field.className = 'ol-filter';
    this.filterBox = document.createElement('input');
    this.filterBox.type = 'text';
    this.filterBox.placeholder = TEXT.outliner.filter;
    this.filterBox.title = TEXT.outliner.filterTip;
    this.filterBox.spellcheck = false;
    this.filterBox.addEventListener('input', () => {
      this.list.scrollTop = 0;
      this.render();
    });
    field.append(icon('search'), this.filterBox);
    const actionsRow = document.createElement('div');
    actionsRow.className = 'ol-actions';
    const makeAction = (dataAction: 'group' | 'ungroup', actionId: 'object.group' | 'object.ungroup'): HTMLButtonElement => {
      const b = document.createElement('button');
      b.type = 'button';
      b.dataset.action = dataAction;
      b.textContent = TEXT.actions[actionId];
      b.addEventListener('mousedown', (e) => {
        if (document.activeElement === this.filterBox) this.filterBox.blur();
        e.preventDefault();
      });
      b.addEventListener('click', () => void ctx.actions.run(actionId, ctx.view.mode));
      return b;
    };
    this.groupBtn = makeAction('group', 'object.group');
    this.ungroupBtn = makeAction('ungroup', 'object.ungroup');
    actionsRow.append(this.groupBtn, this.ungroupBtn);
    this.list = document.createElement('div');
    this.list.className = 'ol-list';
    this.list.setAttribute('role', 'listbox');
    this.list.setAttribute('aria-multiselectable', 'true');
    this.spacer = document.createElement('div');
    this.spacer.className = 'ol-spacer';
    this.list.append(this.spacer);
    this.note = document.createElement('p');
    this.note.className = 'note';
    this.unlisted = document.createElement('p');
    this.unlisted.className = 'note ol-unlisted';
    this.unlistedText = document.createElement('span');
    const show = document.createElement('button');
    show.type = 'button';
    show.dataset.action = 'gameParts';
    show.textContent = TEXT.interior.gameParts.show;
    show.title = TEXT.interior.gameParts.showTip;
    show.addEventListener('mousedown', (e) => e.preventDefault());
    show.addEventListener('click', () => ctx.gameParts?.set(true));
    show.hidden = !ctx.gameParts;
    this.unlisted.append(this.unlistedText, ' ', show);
    this.element.append(field, actionsRow, this.list, this.grip(), this.note, this.unlisted);
    if (tall !== null) this.setHeight(tall);
    // Also when the list is first laid out: it is built before it is on the page, and a pick made elsewhere waits till then.
    if (typeof ResizeObserver !== 'undefined') {
      const laid = new ResizeObserver(() => {
        if (this.wanted !== null && this.scrollTo(this.wanted)) this.wanted = null;
        this.draw();
      });
      laid.observe(this.list);
      this.offs.push(() => laid.disconnect());
    }

    this.list.addEventListener('scroll', () => this.draw());
    this.list.addEventListener('mousedown', (e) => {
      if (e.target instanceof HTMLInputElement) return;
      // The keys go back to the view: the filter keeps the focus only while it is typed in, so H, G or Ctrl+Z after a
      // row click act on the design, not on the filter's text.
      if (document.activeElement === this.filterBox) this.filterBox.blur();
      e.preventDefault();
    });
    this.list.addEventListener('click', (e) => this.clicked(e));
    this.list.addEventListener('dblclick', (e) => {
      const row = this.rowOf(e.target);
      if (row && (e.target as Element).closest('.ol-name')) this.startRename(row.id);
    });

    this.host = ctx.session.host;
    this.offs.push(
      ctx.session.onState(() => {
        if (ctx.session.host !== this.host) {
          this.host = ctx.session.host;
          this.closeRename();
        }
        this.render();
      }),
      ctx.selection.onChange(() => this.render()),
      ctx.view.shown.onLocal(() => this.render()),
      ctx.view.things.onWithin(() => this.render()),
      ctx.view.edit?.onChange(() => this.syncActions()) ?? (() => undefined),
      ctx.actions?.onChange(() => this.syncActions()) ?? (() => undefined),
      ctx.keyTip?.(this.groupBtn, () => this.actionTip('object.group', TEXT.outliner.groupTip)) ?? (() => undefined),
      ctx.keyTip?.(this.ungroupBtn, () => this.actionTip('object.ungroup', TEXT.outliner.ungroupTip)) ?? (() => undefined),
      ctx.gameParts?.onChange(() => this.render()) ?? (() => undefined),
    );
    // A library read or a change of its standing redraws the marks; a step that changed none was drawn by onState.
    const libs = ctx.libraries;
    if (libs?.onStatus) this.offs.push(libs.onStatus(() => this.standings() !== this.shownStandings && this.render()));
    this.render();
  }

  /** The handle under the list that drags it taller. */
  private grip(): HTMLElement {
    const g = document.createElement('div');
    g.className = 'ol-grip';
    g.tabIndex = 0;
    g.setAttribute('role', 'separator');
    g.setAttribute('aria-orientation', 'horizontal');
    g.setAttribute('aria-label', TEXT.outliner.taller);
    g.title = TEXT.outliner.taller;
    g.style.cssText = 'height:6px;cursor:ns-resize;touch-action:none;border-bottom:2px solid var(--line);';
    g.addEventListener('pointerdown', (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      g.setPointerCapture(e.pointerId);
      const from = this.list.clientHeight - e.clientY;
      const move = (m: PointerEvent): void => this.setHeight(from + m.clientY);
      const done = (): void => {
        g.removeEventListener('pointermove', move);
        g.removeEventListener('lostpointercapture', done);
      };
      g.addEventListener('pointermove', move);
      g.addEventListener('lostpointercapture', done);
    });
    g.addEventListener('keydown', (e) => {
      if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
      e.preventDefault();
      e.stopPropagation();
      this.setHeight(this.list.clientHeight + (e.key === 'ArrowUp' ? -ROW_PX : ROW_PX));
    });
    return g;
  }

  private setHeight(px: number): void {
    tall = Math.round(Math.max(LEAST_PX, Math.min(px, window.innerHeight * MOST_OF_WINDOW)));
    this.list.style.height = this.list.style.maxHeight = `${tall}px`;
    this.draw();
  }

  dispose(): void {
    for (const off of this.offs) off();
    this.renaming?.off();
    this.renaming = null;
    this.element.remove();
  }

  /** The row under event target `t`, or null. */
  private rowOf(t: EventTarget | null): OutlinerRow | null {
    const el = t instanceof Element ? t.closest<HTMLElement>('.ol-row') : null;
    const id = el ? Number(el.dataset.part) : NaN;
    return this.rows.find((r) => r.id === id) ?? null;
  }

  private clicked(e: MouseEvent): void {
    const row = this.rowOf(e.target);
    if (!row || (e.target as Element).closest('input')) return;
    if (this.ctx.view.busy()) return; // a move under way keeps the selection it started with
    if (row.group) return this.groupClicked(e, row, row.group);
    if (rowOf(this.ctx.session.host.design, row.id) === null) return; // a row kept for its open rename field
    const button = (e.target as Element).closest<HTMLElement>('button[data-action]');
    if (button) {
      const flag = button.dataset.action === 'shown' ? 'hidden' : 'locked';
      this.ctx.view.shown.setFlag(row.id, flag, !row[flag]);
      return;
    }
    const why = this.cantSelect(row);
    // A double-click (which renames, hidden or locked parts too) says it once, on its first click.
    if (why !== null) return e.detail > 1 ? undefined : this.ctx.status(why, 'problem');
    const sel = this.ctx.selection;
    const edit = this.ctx.view.edit;
    if (edit.part !== null) {
      // In edit mode, as Blender's Outliner: another Hull or Mesh part takes edit mode over with an empty pick; any
      // other part leaves edit mode and is selected in object mode; the edited part's own row changes nothing.
      const how = editModeClick(this.ctx.session.host.design, edit.part, row.id);
      if (how === 'none') return;
      edit.toggle();
      sel.click(row.id);
      if (how === 'switch') edit.toggle();
      return;
    }
    this.ctx.view.things.clicked(row.id);
    // The range leaves out hidden and locked rows (rangeIds) and, while local view is on, the parts outside it.
    const local = this.ctx.view.shown.local.ids;
    if (e.shiftKey) {
      const { design, companion } = this.ctx.session.host;
      const shown = this.ctx.view.shown;
      const parts = partsOnly(this.rows);
      const off = shown.setAside();
      const range = rangeIds(this.rows, sel.active, row.id).filter((id) => !off.has(id));
      // From the first row to the last is all the filter fits, listed or not; a shorter one takes what goes along with it.
      const all = range.length ? rangeUnlisted(design, companion, parts, this.filterBox.value, shown.gameOut(), sel.active, row.id) : [];
      const these = new Set(range);
      const next = [...all, ...sel.ids.filter((id) => !these.has(id)), ...range].filter((id) => local === null || local.has(id));
      sel.set([...new Set(all.length || !range.length ? next : shown.withAlong(next))]);
    }
    else if (ctrlHeld(e)) sel.shiftClick(row.id);
    else sel.click(row.id);
  }

  /** A click on a group's row: its eye or lock, or the whole group picked, but for what can't be. */
  private groupClicked(e: MouseEvent, row: OutlinerRow, g: NonNullable<OutlinerRow['group']>): void {
    const { shown, edit } = this.ctx.view;
    const button = (e.target as Element).closest<HTMLElement>('button[data-action]');
    if (button) {
      const flag = button.dataset.action === 'shown' ? 'hidden' : 'locked';
      return shown.flagAll(g.parts, flag, !row[flag]);
    }
    const why = this.cantSelect(row);
    if (why !== null) return e.detail > 1 ? undefined : this.ctx.status(why, 'problem');
    if (edit.part !== null) edit.toggle();
    const off = shown.setAside();
    const ids = g.parts.filter((id) => !off.has(id));
    if (ctrlHeld(e)) this.ctx.selection.toggle(ids);
    else this.ctx.selection.set(ids);
  }

  /** Why row `r` can't be selected (hidden, locked, outside local view), or null when it can. */
  private cantSelect(r: OutlinerRow): string | null {
    if (r.hidden) return TEXT.outliner.cantSelectHidden;
    if (r.locked) return TEXT.outliner.cantSelectLocked;
    const local = this.ctx.view.shown.local.ids;
    if (local !== null && !(r.group?.parts ?? [r.id]).some((id) => local.has(id))) return withKeys(TEXT.outliner.cantSelectOutside, this.ctx.keymap());
    return null;
  }

  /** The rows again from the design, the companion and the selection, then the rows in sight drawn. */
  private render(): void {
    const h = this.ctx.session.host;
    const sel = this.ctx.selection;
    const filter = this.filterBox.value;
    this.shownStandings = this.standings();
    const out = this.ctx.view.shown.outOfSight();
    this.rows = outlinerRows(h.design, h.companion, { ids: sel.whole, active: sel.active }, filter, this.ctx.libraries?.status?.bind(this.ctx.libraries), out, this.ctx.view.things.within);
    const r = this.renaming;
    // A part renamed while it left the design (Claude, an undo) keeps its row until Enter or Esc, which say so.
    if (r && !this.rows.some((x) => x.id === r.id)) {
      const at = this.rows.findIndex((x) => x.id > r.id);
      const gone: OutlinerRow = { id: r.id, label: r.label, hidden: false, locked: false, selected: false, active: false, prop: null, kind: null };
      this.rows.splice(at < 0 ? this.rows.length : at, 0, gone);
    }
    this.spacer.style.height = `${this.rows.length * ROW_PX}px`;
    const left = outlinerLeftOut(h.design, h.companion, filter, out);
    const words = filter.trim();
    this.note.hidden = this.rows.length > 0 || left > 0;
    this.note.textContent = partRows(h.design).length === 0 ? TEXT.outliner.none : TEXT.outliner.noMatch(words);
    this.unlisted.hidden = left === 0;
    if (left) this.unlistedText.textContent = words && !this.rows.length ? TEXT.interior.gameParts.onlyThese(words, left) : TEXT.interior.gameParts.notListed(left);
    // Read by the smoke test: how many rows the list has (drawn or not).
    this.element.dataset.count = String(this.rows.length);
    if (sel.active !== this.shownActive) {
      this.shownActive = sel.active;
      this.wanted = this.scrollTo(sel.active) ? null : sel.active;
    }
    this.syncActions();
    this.draw();
  }

  private actionTip(id: 'object.group' | 'object.ungroup', tip: string): string {
    const avail = this.ctx.actions?.available(id, this.ctx.view.mode);
    // Null: it works on whole parts alone, and the view is in edit mode.
    if (avail === null) return TEXT.interior.windowCard.doneEditingTip;
    return typeof avail === 'string' ? avail : withKeys(tip, this.ctx.keymap());
  }

  private syncActions(): void {
    for (const [id, btn, tip] of [
      ['object.group', this.groupBtn, TEXT.outliner.groupTip],
      ['object.ungroup', this.ungroupBtn, TEXT.outliner.ungroupTip],
    ] as const) {
      btn.disabled = this.ctx.actions?.available(id, this.ctx.view.mode) !== true;
      btn.title = this.actionTip(id, tip);
    }
  }

  /** Each placed prop's standing now, as one text (the open design's companion and the libraries' last reads). */
  private standings(): string {
    const libs = this.ctx.libraries;
    const placed = this.ctx.session.host.companion.props?.placed;
    if (!libs?.status || !placed) return '';
    return Object.keys(placed).map((k) => libs.status!(k)).join(',');
  }

  /** Scrolls the list so part `id`'s row, or its group's, is in sight; false while the list isn't laid out, as nothing scrolls then. */
  private scrollTo(id: number | null): boolean {
    let i = id === null ? -1 : this.rows.findIndex((r) => r.id === id);
    if (i < 0 && id !== null) i = this.rows.findIndex((r) => r.group?.parts.includes(id));
    if (i < 0) return true;
    const view = this.list.clientHeight;
    if (!view) return false;
    const top = i * ROW_PX;
    if (top < this.list.scrollTop) this.list.scrollTop = top;
    else if (top + ROW_PX > this.list.scrollTop + view) this.list.scrollTop = top + ROW_PX - view;
    return true;
  }

  /** Draws the rows in sight (and a few more), reusing their elements; the others are taken out. */
  private draw(): void {
    const { first, last } = rowsInSight({ scrollTop: this.list.scrollTop, viewPx: this.list.clientHeight || VIEW_PX, rowPx: ROW_PX, count: this.rows.length, extra: EXTRA });
    const keep = new Set<number>();
    for (let i = first; i <= last; i++) {
      const r = this.rows[i]!;
      keep.add(r.id);
      let el = this.drawn.get(r.id);
      if (!el) {
        el = document.createElement('div');
        el.className = 'ol-row';
        el.dataset.part = String(r.id);
        el.setAttribute('role', 'option');
        this.list.append(el);
        this.drawn.set(r.id, el);
      }
      this.fill(el, r, i);
    }
    // The open rename field's row stays, so the field keeps its focus and text while scrolled away.
    if (this.renaming) keep.add(this.renaming.id);
    for (const [id, el] of this.drawn) {
      if (keep.has(id)) continue;
      el.remove();
      this.drawn.delete(id);
    }
  }

  /** Row element `el` showing row `r`, the `i`th in the list. */
  private fill(el: HTMLElement, r: OutlinerRow, i: number): void {
    el.style.top = `${i * ROW_PX}px`;
    el.classList.toggle('selected', r.selected);
    el.classList.toggle('active', r.active);
    el.classList.toggle('hidden', r.hidden);
    el.classList.toggle('locked', r.locked);
    el.setAttribute('aria-selected', String(r.selected));
    if (this.renaming?.id === r.id) return; // the field stays as the user left it
    const of = r.group ? '' : this.ctx.view.things.belongsTo(r.id, (id) => labelOf(this.ctx.session.host, id) ?? '');
    // Asked for the rows in sight alone: the core makes the form again to tell.
    const byHand = r.form !== undefined && shapedByHand(this.ctx.session.host.design, this.ctx.session.host.companion, r.id);
    const state = JSON.stringify([r.label, r.hidden, r.locked, r.prop, r.kind, r.within, r.group?.parts.length, of, r.form, byHand]);
    if (el.dataset.state === state) return;
    el.dataset.state = state;
    const t = r.group ? { ...TEXT.outliner, ...TEXT.things } : TEXT.outliner;
    const name = document.createElement('span');
    name.className = 'ol-name';
    name.textContent = r.label;
    name.title = `${r.label}\n${t.rowTip}`;
    const eye = toggleButton('shown');
    eye.title = r.hidden ? t.showTip : t.hideTip;
    eye.setAttribute('aria-pressed', String(!r.hidden));
    eye.append(icon(r.hidden ? 'eye-off' : 'eye'));
    const lock = toggleButton('locked');
    lock.title = r.locked ? t.unlockTip : t.lockTip;
    lock.setAttribute('aria-pressed', String(r.locked));
    lock.append(icon(r.locked ? 'lock' : 'lock-open'));
    el.replaceChildren(name, ...propMarks(r, of, byHand), eye, lock);
  }

  /** Opens the rename field on part `id`'s row, holding its name now. */
  private startRename(id: number): void {
    this.closeRename();
    const el = this.drawn.get(id);
    const row = this.rows.find((r) => r.id === id);
    if (!el || !row) return;
    const input = document.createElement('input');
    input.type = 'text';
    input.className = 'ol-rename';
    input.spellcheck = false;
    input.title = TEXT.outliner.renameTip;
    input.maxLength = api.PART_NAME_MAX;
    input.value = row.group ? row.label : (nameIn(this.ctx.session.host.companion, id) ?? '');
    input.addEventListener('keydown', (e) => {
      e.stopPropagation(); // typed letters are the field's, not H or G
      if (e.key === 'Enter') {
        e.preventDefault();
        this.finishRename(true);
      } else if (e.key === 'Escape') {
        e.preventDefault();
        this.finishRename(false);
      }
    });
    // A click elsewhere keeps the typed name, as Blender's Outliner does: a blur, or a press the panels and the view
    // keep from taking the focus.
    input.addEventListener('blur', () => this.finishRename(true));
    const away = (e: Event): void => {
      if (e.target !== input) this.finishRename(true);
    };
    document.addEventListener('pointerdown', away, true);
    this.renaming = { id, label: row.label, ...(row.group ? { group: row.group.key } : {}), input, off: () => document.removeEventListener('pointerdown', away, true) };
    el.querySelector('.ol-name')?.replaceWith(input);
    input.focus();
    input.select();
  }

  /** Closes the rename field without renaming. */
  private closeRename(): void {
    const r = this.renaming;
    if (!r) return;
    this.renaming = null;
    r.off();
    this.redrawRow(r.id);
  }

  /** The row of part `id` drawn afresh (after its rename field closes). */
  private redrawRow(id: number): void {
    const el = this.drawn.get(id);
    if (el) delete el.dataset.state;
    this.render();
  }

  /**
   * Closes the rename field; with `commit`, its text names the part as one undo step (an empty text clears the name).
   * A part gone meanwhile is not renamed (nor its stale name cleared), and the status bar says so.
   */
  private finishRename(commit: boolean): void {
    const r = this.renaming;
    if (!r) return;
    this.renaming = null;
    r.off();
    const host = this.ctx.session.host;
    const text = r.input.value.trim();
    this.redrawRow(r.id);
    if (!commit) return;
    if (r.group !== undefined) {
      // A group keeps its name when the field is left empty: it is known by nothing else.
      const now = groupsOf(host.companion)[r.group];
      if (now && text && text !== now.name) void commitEditsOrReport(host, TEXT.things.renameStep, [api.setGroup(r.group, { name: text })], this.ctx.status);
      return;
    }
    if (rowOf(host.design, r.id) === null) return this.ctx.status(TEXT.outliner.partGone, 'problem');
    if (text === (nameIn(host.companion, r.id) ?? '')) return;
    host.companionEdit(api.setPartName(r.id, text === '' ? null : text)).catch((err: unknown) => {
      if (rowOf(this.ctx.session.host.design, r.id) === null) return this.ctx.status(TEXT.outliner.partGone, 'problem');
      this.ctx.status(err instanceof Error ? err.message.replace(/^edit [0-9]+( \([A-Za-z]+\))?: /, '') : String(err), 'problem');
    });
  }
}

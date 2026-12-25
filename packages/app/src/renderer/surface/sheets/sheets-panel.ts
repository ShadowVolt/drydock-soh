// SPDX-License-Identifier: MIT
// The forms for a trim sheet, a display, lettering, a screen style and a design color, and the list of the design's own
// styles and colors. One form at a time is open, at the top of Surface's column or in the tool slot on another tab, and it
// stays on its own sheet until Apply or Cancel, whatever row is picked meanwhile. What the open texture holds is
// texture-card.ts's and the pane's.
import * as api from '@drydock-soh/core/api';
import type { ActionId } from '../../../shared/keys';
import { TEXT } from '../../../shared/text';
import type { ActionRegistry } from '../../actions/registry';
import { noAnswer } from '../../core-log';
import { changeColor, ColorsPanel, freeColorName } from '../paint/colors-panel';
import { listOf } from '../paint/layer-rules';
import { button, el, same, type SheetsDeps } from './form';
import { ScreenEditor, StyleEditor } from './screen-editor';
import { TextEditor } from './text-editor';
import { bestNow, forgetBest, mapBest, mapFaces, mapping, pickRun, stripsOn, tryAnother, whyNoRun } from './strips';
import { TrimEditor, trimOf } from './trim-editor';
import { whyNoTrim } from './trim-picture';

type Editor = TrimEditor | ScreenEditor | StyleEditor | TextEditor;

/** What a new design color starts as: the middle gray that the list's own button gives. */
const NEW_COLOR = [128, 128, 128] as const;

/** Whether something was typed or chosen in a form that isn't in the design yet. */
const touched = (e: Editor): boolean => e['bad'].size > 0 || !same(e['draft'], e['base']);

/** Texture `id` as the list shows it: a ship that was never edited in Drydock has none in its notes. */
const textureOf = (d: Pick<SheetsDeps, 'host'>, id: string | null): api.SurfaceTexture | undefined => (id === null ? undefined : listOf(d.host())?.textures.find((x) => x.id === id));

/** Why the picked texture takes no lettering, or null: it is a layer on a sheet. */
function whyNoText(d: Pick<SheetsDeps, 'host' | 'chosen'>): string | null {
  const t = textureOf(d, d.chosen());
  if (!t) return TEXT.surface.sheets.pickTexture;
  return 'stack' in t.source ? null : TEXT.surface.sheets.layersFirst;
}

/** The form that is open, for the page: it outlasts the tab with what was typed in it. */
export class SheetForms {
  readonly element = el('div', 'sheets');
  private readonly slot = el('div', 'sh-editor');
  private editor: Editor | null = null;
  /** What the form edits, by name; null for something new. */
  private editing: string | null = null;
  private disposed = false;
  /** Told when the open form is done or left, and none takes its place: the tool slot closes then. */
  closed: (() => void) | null = null;

  constructor(private readonly d: SheetsDeps, parent: HTMLElement) {
    this.element.id = 'sheets';
    this.element.append(this.slot);
    parent.append(this.element);
  }

  /** Puts the editor that `what` makes up in place of the one there, once the user has let go of what they typed in that. `of`: what it edits; its own form open already is left as it is. */
  private open(of: string | null, what: () => ((done: () => void) => Editor) | null): void {
    const was = this.editor;
    if (was && of !== null && this.editing === of) return this.show(was);
    const go = (): void => {
      const make = what();
      if (make) this.put(of, make);
    };
    if (!was || !touched(was)) return go();
    const t = TEXT.surface.sheets.leave;
    void this.d.ask(t.ask, [t.drop, t.keep]).then((k) => {
      if (k === 0 && !this.disposed && this.editor === was) go();
    });
  }

  /** Whether the open form holds something that isn't in the design yet. */
  get touched(): boolean {
    return this.editor !== null && touched(this.editor);
  }

  /** Whether a form stands open. */
  get formOpen(): boolean {
    return this.editor !== null;
  }

  private put(of: string | null, make: (done: () => void) => Editor): void {
    this.editor?.dispose();
    let mine: Editor | null = null;
    mine = make(() => {
      if (this.editor !== mine) return;
      this.editor = null;
      this.refresh();
      this.closed?.();
    });
    this.editor = mine;
    this.editing = of;
    this.slot.replaceChildren(mine.element);
    mine.start();
    this.show(mine);
  }

  private show(e: Editor): void {
    e.focus();
    e.element.scrollIntoView?.({ block: 'nearest' });
  }

  newTrim(): void {
    this.open(null, () => (done) => new TrimEditor(this.d, done, null));
  }

  editTrim(texture: string): void {
    this.open(`trim ${texture}`, () => (trimOf(this.d.host().companion, texture) ? (done) => new TrimEditor(this.d, done, texture) : null));
  }

  /** A new display: on the picked texture's sheet when it has layers, else on a sheet of its own. */
  newScreen(): void {
    this.open(null, () => {
      const t = this.picked();
      return (done) => new ScreenEditor(this.d, done, { texture: t && 'stack' in t.source ? t.id : null, layer: null });
    });
  }

  /** New lettering is a layer on a sheet: the picked texture's. */
  newText(): void {
    const why = whyNoText(this.d), id = this.d.chosen();
    if (why !== null || id === null) return this.d.status(why ?? TEXT.surface.sheets.pickTexture, 'note');
    this.open(null, () => (this.texture(id) ? (done) => new TextEditor(this.d, done, { texture: id, layer: null }) : null));
  }

  private texture(id: string | null): api.SurfaceTexture | undefined {
    return textureOf(this.d, id);
  }

  private picked(): api.SurfaceTexture | undefined {
    return this.texture(this.d.chosen());
  }

  newStyle(): void {
    this.open(null, () => (done) => new StyleEditor(this.d, done, null));
  }

  editStyle(name: string): void {
    this.open(`style ${name}`, () => (done) => new StyleEditor(this.d, done, name));
  }

  /** A new design color, that sheets and faces can share: in the list of them at once, to be changed there. */
  newColor(): void {
    void changeColor(this.d, freeColorName(this.d.host().companion), NEW_COLOR);
  }

  /** Opens the editor of a layer that is drawn from a recipe (the edit button on its row in the Layers list). */
  openLayer(texture: string, layer: string): void {
    const find = (): api.PaintLayer | undefined => {
      const t = this.texture(texture);
      return t && 'stack' in t.source ? this.d.host().companion.surface?.stacks?.[t.source.stack]?.layers.find((x) => x.id === layer) : undefined;
    };
    const l = find();
    if (!l) return;
    const of = `layer ${texture} ${layer}`;
    if (l.strips) this.editTrim(texture);
    else if (l.screen) this.open(of, () => (find()?.screen ? (done) => new ScreenEditor(this.d, done, { texture, layer }) : null));
    else if (l.text) this.open(of, () => (find()?.text ? (done) => new TextEditor(this.d, done, { texture, layer }) : null));
  }

  /** The design took a step, another row was picked, or the picked faces changed. */
  refresh(): void {
    if (this.disposed) return;
    this.editor?.refresh();
  }

  /** Another unit is shown, or the picked faces changed: the fields say it. */
  redraw(): void {
    if (this.disposed) return;
    this.editor?.redraw();
  }

  /** Another design opened: nothing of the old one stays. */
  designChanged(): void {
    this.editor?.dispose();
    this.editor = null;
    mapping.last = null;
    mapping.ticks.clear();
    forgetBest();
    this.refresh();
  }

  dispose(): void {
    this.disposed = true;
    this.editor?.dispose();
    this.editor = null;
    this.element.remove();
  }
}

/** The design's own screen styles and its colors: a group of Surface's column, closed at first. */
export class StylesPanel {
  readonly element = el('div', 'sheets');
  private readonly list = el('div', 'sh-about');
  private readonly colors: ColorsPanel;

  constructor(private readonly d: SheetsDeps, private readonly forms: () => SheetForms, parent: HTMLElement) {
    this.colors = new ColorsPanel(d);
    this.element.append(this.list, this.colors.element);
    parent.append(this.element);
    this.refresh();
  }

  /** The design took a step, or another one opened. */
  refresh(): void {
    this.list.replaceChildren(this.styles());
    this.colors.refresh();
  }

  dispose(): void {
    this.element.remove();
  }

  private styles(): HTMLElement {
    const t = TEXT.surface.sheets.style;
    const box = el('div', 'sh-styles');
    box.append(el('h4', 'sh-heading', t.heading));
    let names: string[] = [];
    try {
      names = Object.keys(this.d.host().companion.surface?.screenStyles ?? {});
    } catch (err) {
      noAnswer('the screen styles', err);
    }
    for (const n of names) {
      const row = el('div', 'sh-map');
      const name = el('span', 'sh-map-name', n);
      name.title = n;
      row.append(name, button(TEXT.surface.sheets.edit, TEXT.surface.sheets.editTip(n), () => this.forms().editStyle(n), 'sh-mini'));
      box.append(row);
    }
    box.append(button(t.add, t.addTip, () => this.forms().newStyle()));
    return box;
  }
}

/** What the sheet actions work with: they run on every tab. */
export interface SheetActions {
  readonly deps: SheetsDeps;
  /** Brings the forms on show, wherever that is. */
  forms(): SheetForms;
  /** The pane, opened first where it is closed. `refresh` draws it again: what Map to Best Strips laid is known only after its step. */
  pane(): { refresh(): void } | null;
  /** The core's answer for the open texture, or null: Map to Best Strips and Map take a found sheet by it. */
  use(): api.TrimUse | null;
}

/** Registers the sheet actions on `r`; the answer takes them out again. */
export function registerSheetActions(r: ActionRegistry, o: SheetActions): () => void {
  const run = (id: ActionId, f: (p: SheetForms) => void): (() => void) => r.register(id, { run: () => f(o.forms()) });
  // The answer is the open texture's, and a strip mapped last may be another's.
  const useOf = (texture: string): api.TrimUse | null => (texture === o.deps.chosen() ? o.use() : null);
  const offs = [
    run('sheet.newTrim', (p) => p.newTrim()),
    run('sheet.newScreen', (p) => p.newScreen()),
    // Asked before the forms are brought on show: on another tab that opens the tool slot, which would stand there empty.
    r.register('sheet.newText', { available: () => whyNoText(o.deps) ?? true, run: () => o.forms().newText() }),
    // The strip mapped last, on the faces picked now.
    r.register('sheet.mapStrip', {
      available: () => (!mapping.last ? TEXT.surface.sheets.noLastStrip : o.deps.faces().length ? true : TEXT.surface.sheets.pickFaces),
      run: () => void mapFaces(o.deps, mapping.last!.texture, mapping.last!.strip, undefined, useOf(mapping.last!.texture)),
    }),
    r.register('sheet.trimPicture', {
      available: () => whyNoTrim(o.deps.host(), o.deps.chosen()) ?? true,
      run: () => {
        const id = o.deps.chosen();
        if (id) o.deps.openPicture?.(id);
      },
    }),
    r.register('sheet.mapBest', {
      available: () => (!stripsOn(o.deps.host(), o.deps.chosen()) && !o.use()?.sheet ? TEXT.surface.sheets.strips.noStrips : o.deps.faces().length ? true : TEXT.surface.sheets.pickFaces),
      run: () => {
        const id = o.deps.chosen();
        if (id) void mapBest(o.deps, id, useOf(id)).then(() => o.pane()?.refresh());
      },
    }),
    r.register('sheet.tryAnother', {
      available: () => ((b) => (!b ? TEXT.surface.sheets.strips.noLastBest : b.got.others ? true : TEXT.surface.sheets.strips.noOther))(bestNow(o.deps.host())),
      run: () => void tryAnother(o.deps).then(() => o.pane()?.refresh()),
    }),
    r.register('sheet.pickRun', { available: () => whyNoRun(o.deps.faces()) ?? true, run: () => void pickRun(o.deps) }),
  ];
  return () => {
    for (const off of offs) off();
  };
}

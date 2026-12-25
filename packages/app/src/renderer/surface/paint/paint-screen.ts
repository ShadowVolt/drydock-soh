// SPDX-License-Identifier: MIT
// The Surface tab's side of layered textures (Surface C Task 18B), put together once for the tab: what is due a commit,
// the Source and Game view, the Layers list, Commit now, and Save UV Layout as Image; and the actions F3 and F1 list, which
// surface-tools.ts registers. That makes one when the tab shows and tells it when the design moved on; it holds no state a step could leave
// stale, and drops everything it drew on leaving, so the view goes back to the game's own sheets.
import * as api from '@drydock-soh/core/api';
import { actionFor, ctrlHeld, KEYMAP, type Binding } from '../../../shared/keys';
import { TEXT } from '../../../shared/text';
import type { ActionRegistry } from '../../actions/registry';
import type { DocumentHost, DocumentSession, OutsideAnswer } from '../../document';
import { outsideWords, sayAnswer } from '../../outside-edits';
import type { StatusFn } from '../../status-message';
import { commitEditsOrReport } from '../../workspaces';
import type { MenuChoice } from '../../model/edit-menus';
import { setSheetOverride, sheetDrawn } from '../../view/sheet-override';
import { CommitWatch } from './commit-watch';
import { layerActionOpen, listOf, startChoice } from './layer-rules';
import { LayersPanel, type LayersDeps } from './layers-panel';
import type { PaintHeaderDeps } from './paint-header';
import { SheetView, type SheetMode } from './sheet-view';
import { hasStacks, stackOf } from './stacks';
import { layoutWhy, saveLayout, usedByFaces, type LayoutDeps } from './uv-layout';

/** The view's delete actions, in object and in edit mode: their keys delete a layer when the Layers list has the keys. */
export const DELETES: ReadonlySet<string | null> = new Set(['object.delete', 'mesh.delete']);

/** A texture row's mark for a file another program changed: a few words on the row, and the question whole with its answers. */
export interface RowNote {
  readonly mark: string;
  readonly text: string;
  readonly answers: ReturnType<typeof outsideWords>['answers'];
  answer(a: OutsideAnswer): Promise<void>;
}

/** What the screen needs of the tab. */
export interface PaintScreenDeps {
  host(): DocumentHost;
  /** The window's session, for the files other programs changed. */
  session: Pick<DocumentSession, 'outsideEdits' | 'onOutsideEdits' | 'answerOutsideEdit'> & Partial<Pick<DocumentSession, 'layerOffRecord'>>;
  /** The Layers group's body. */
  body: HTMLElement;
  status: StatusFn;
  chosen(): string | null;
  /** Picks texture `id`'s row in the palette. */
  choose(id: string): void;
  onChosen(fn: () => void): () => void;
  sources(): Promise<Record<string, Uint8Array>>;
  /** The view draws again with what the sheets answer now. */
  redraw(): void;
  /** Calls `run` once after the view's next frame is drawn. */
  afterDraw(run: () => void): void;
  /** Whether the view can draw a frame: its tab is the one shown, and the window isn't minimized. */
  shown(): boolean;
  /** Calls `fn` each time that changed; answers what stops it. */
  onShown(fn: () => void): () => void;
  /** The header shows the view and Commit now as they are now. */
  refreshHeader(): void;
  /** The texture rows draw again (a note on one changed). */
  rowsChanged(): void;
  ask: LayersDeps['ask'];
  pick: LayersDeps['pick'];
  save: LayoutDeps['save'];
  tools?: LayersDeps['tools'];
  units?: LayersDeps['units'];
  onUnits?: LayersDeps['onUnits'];
  /** The faces picked in the view. */
  pickedFaces?(): api.UvSelection[];
  /** Opens the editor of a layer drawn from a recipe (the Sheet group). */
  openRecipe?: LayersDeps['openRecipe'];
  /** The effective keymap. */
  keymap?(): readonly Binding[];
}

/** Whether the view can draw a frame: no frame comes while its tab is hidden, nor while the window is minimized. For PaintScreenDeps. */
export function pageShown(view: { readonly isShown: boolean; onShown(fn: () => void): () => void }): Pick<PaintScreenDeps, 'shown' | 'onShown'> {
  return {
    shown: () => view.isShown && document.visibilityState !== 'hidden',
    onShown: (fn) => {
      const off = view.onShown(fn);
      document.addEventListener('visibilitychange', fn);
      return () => {
        off();
        document.removeEventListener('visibilitychange', fn);
      };
    },
  };
}

/**
 * What the document worker says of the design as it is now: asked again, a little later each time, while the answer is
 * stale with no step of the design to ask again for it (a save that changes the state's mark, say). Null when it can't
 * say, or `current` says nobody waits for it any more.
 */
export async function askedOf<A extends { readonly ok: true }>(host: () => DocumentHost, ask: (h: DocumentHost) => Promise<A | { ok: false; refused: string } | { ok: false; stale: true }>, current: () => boolean = () => true, wait: (ms: number) => Promise<void> = (ms) => new Promise((r) => setTimeout(r, ms))): Promise<A | null> {
  const h = host();
  for (let ms = 40; ms < 3000 && current() && host() === h; ms *= 2) {
    const a = await ask(h);
    if (a.ok) return a;
    if ('refused' in a) return null;
    await wait(ms);
  }
  return null;
}

/**
 * Commit now: every sheet behind its layers, as core finds them, in one step. The status bar then says what core does:
 * the textures drawn, and, as a save says them, colors that moved, a size over plan, a mask that lost its faces and a
 * texture whose layers couldn't be drawn. False when core refused it.
 */
export async function commitNow(
  d: { host(): Pick<DocumentHost, 'edit' | 'design' | 'companion'>; due(): ReadonlySet<string>; checking?(): boolean; status: StatusFn },
): Promise<boolean> {
  const t = TEXT.surface.layers.commit;
  const { size } = d.due();
  if (!size && !d.checking?.()) return d.status(t.nothing), false;
  d.status(t.working(size));
  return (await commitEditsOrReport(d.host() as DocumentHost, t.step, [api.commitTextures()], d.status, (notes) => notes.join(' '))) === null;
}

export class PaintScreen {
  readonly watch: CommitWatch;
  readonly sheet: SheetView;
  readonly panel: LayersPanel;
  private committing = false;
  private readonly offs: (() => void)[] = [];
  private disposed = false;

  constructor(private readonly d: PaintScreenDeps) {
    const state = (): { design: api.Design; companion: api.Companion } => ({ design: d.host().design, companion: d.host().companion });
    this.watch = new CommitWatch({
      state,
      ask: async (textures, current) => (await askedOf(d.host, (h) => h.paintDue(textures), current))?.due ?? null,
    });
    this.sheet = new SheetView({
      state,
      // The UV editor shows the same picture as the view (uv-editor.ts backgroundNow).
      changed: () => (d.redraw(), sheetDrawn()),
      afterDraw: (run) => d.afterDraw(run),
      shown: () => d.shown(),
      onShown: (fn) => d.onShown(fn),
      due: () => this.watch.due.size > 0,
      checking: () => this.watch.checking,
      laid: async (texture, have, current, asIf) => (await askedOf(d.host, (h) => h.laidLayers(texture, have, asIf), current))?.laid ?? null,
    });
    this.panel = new LayersPanel(
      {
        host: () => d.host(),
        chosen: d.chosen,
        status: d.status,
        commit: async (label, edits, on) => (await commitEditsOrReport(on as DocumentHost, label, edits, d.status)) === null,
        ask: d.ask,
        pick: d.pick,
        sources: d.sources,
        mode: () => this.sheet.mode,
        due: () => this.watch.due,
        preview: (p) => this.sheet.preview(p),
        offRecord: (f) => d.session.layerOffRecord?.(f) ?? false,
        outside: { list: () => d.session.outsideEdits(), answer: (e, a) => d.session.answerOutsideEdit(e, a) },
        ...(d.tools ? { tools: d.tools } : {}),
        ...(d.units ? { units: d.units } : {}),
        ...(d.openRecipe ? { openRecipe: d.openRecipe } : {}),
        ...(d.onUnits ? { onUnits: d.onUnits } : {}),
        pickedFaces: () => {
          const faces = d.pickedFaces?.() ?? [];
          return faces.length ? api.faceMarks(d.host().design, faces) : [];
        },
        deletes: (e) => DELETES.has(actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, ['object', 'edit'], d.keymap?.() ?? KEYMAP)),
      },
      d.body,
    );
    setSheetOverride(this.sheet);
    this.offs.push(
      this.watch.onChange(() => this.moved()),
      this.sheet.onChange(() => (d.refreshHeader(), this.panel.refresh())),
      d.onChosen(() => this.panel.refresh()),
      d.session.onOutsideEdits(() => (this.panel.refresh(), d.refreshHeader(), d.rowsChanged())),
    );
    this.watch.update();
    this.sheet.update();
  }

  /** The design took a step, or another opened: what is due, what shows and the list are worked out again. */
  hostChanged(): void {
    if (this.disposed) return;
    this.watch.update();
    this.sheet.update();
    this.panel.refresh();
    this.d.refreshHeader();
  }

  /** Another design opened: nothing drawn for the old one stays. */
  designChanged(): void {
    this.sheet.reset();
    this.hostChanged();
  }

  private moved(): void {
    this.sheet.update();
    this.panel.refresh();
    this.d.refreshHeader();
  }

  // ---------------------------------------------------------------- what the header reads

  headerDeps(): PaintHeaderDeps {
    return {
      has: () => hasStacks(this.d.host().companion),
      mode: () => this.sheet.mode,
      setMode: (m) => this.sheet.setMode(m),
      commit: () => ({ due: this.watch.due.size, busy: this.committing, checking: this.watch.checking }),
      commitNow: () => void this.commit(),
    };
  }

  /** Whether Commit now is at work. */
  get busy(): boolean {
    return this.committing;
  }

  /** Commit now: the sheets that are due, as one step; the page stays live, the button says it is working. */
  async commit(): Promise<boolean> {
    if (this.committing) return false;
    this.committing = true;
    this.d.refreshHeader();
    try {
      return await commitNow({ host: () => this.d.host(), due: () => this.watch.due, checking: () => this.watch.checking, status: this.d.status });
    } finally {
      this.committing = false;
      this.watch.update();
      this.d.refreshHeader();
    }
  }

  // ---------------------------------------------------------------- the texture row's extras

  /** The texture row's menu entries for Start Layers and the layout image. */
  rowMenu(textureId: string): MenuChoice<'startLayers' | 'layout' | 'layoutPicture'>[] {
    const t = TEXT.surface.layers.rowMenu;
    const why = whyNoStart(this.d.host(), textureId);
    const no = layoutWhy(this.d.host(), textureId);
    return [
      { id: 'startLayers', label: t.start, enabled: why === null, ...(why === null ? {} : { why }), separator: true },
      { id: 'layout', label: t.layout, enabled: no.plain === null, ...(no.plain === null ? {} : { why: no.plain }) },
      { id: 'layoutPicture', label: t.layoutPicture, enabled: no.picture === null, ...(no.picture === null ? {} : { why: no.picture }) },
    ];
  }

  /** Runs one of the row menu's entries on texture `id`. */
  async runRow(choice: 'startLayers' | 'layout' | 'layoutPicture', id: string): Promise<void> {
    if (choice === 'startLayers') {
      // A right-click doesn't pick the row: the layers started are the ones to show.
      this.d.choose(id);
      await this.panel.startLayers(id);
      return;
    }
    await this.layout(id, choice === 'layoutPicture');
  }

  /** Save UV Layout as Image for texture `id`. */
  layout(id: string, picture: boolean): Promise<boolean> {
    return saveLayout({ host: () => this.d.host(), status: this.d.status, save: this.d.save }, id, picture);
  }

  /** The mark on texture `id`'s row for a file another program changed, its own before its layers', with the question and what answering does; null when none. */
  rowNote(textureId: string): RowNote | null {
    const here = this.d.session.outsideEdits().filter((x) => x.texture === textureId);
    const e = here.find((x) => x.layer === null) ?? here[0];
    if (!e) return null;
    const w = outsideWords(e, this.d.host().companion);
    return {
      mark: TEXT.surface.layers.outside[e.why], text: w.text, answers: w.answers,
      answer: (a) => sayAnswer(this.d.session.answerOutsideEdit(e, a), (text) => this.d.status(text, 'problem')),
    };
  }

  dispose(): void {
    this.disposed = true;
    for (const off of this.offs.splice(0)) off();
    setSheetOverride(null);
    this.sheet.dispose();
    this.watch.dispose();
    this.panel.dispose();
    this.d.redraw();
  }
}

/** Why Start Layers can't run on texture `id`, or null when it can. */
export function whyNoStart(h: Pick<DocumentHost, 'design' | 'companion'>, id: string): string | null {
  if (stackOf(h.companion, id)) return TEXT.surface.layers.actions.alreadyLayered;
  const t = listOf(h)?.textures.find((x) => x.id === id);
  return t ? startChoice(h, t).why : TEXT.surface.layers.actions.pickTexture;
}

/** What the paint actions read and do: the screen's, or a test's stand-ins. */
export interface PaintActionHost {
  companion(): api.Companion;
  chosen(): string | null;
  committing(): boolean;
  /** How many sheets are due a commit. */
  due(): number;
  checking(): boolean;
  setMode(m: SheetMode): void;
  commit(): void;
  startLayers(): void;
  /** Why texture `id` can't start layers, or null when it can. */
  whyNoStart(id: string): string | null;
  /** Whether any face shows texture `id`. */
  usedByFaces(id: string): boolean;
  available(a: 'add' | 'addFill' | 'addImage' | 'duplicate' | 'delete' | 'up' | 'down'): true | string;
  run(a: 'add' | 'addFill' | 'addImage' | 'duplicate' | 'delete' | 'up' | 'down'): void;
  layout(id: string): void;
}

/**
 * The paint actions' reading of the page: the screen's figures while there is one (`now`), else the design's own, and `open`,
 * which shows one, for the actions that work in the Layers list.
 */
export function paintActionHost(d: Pick<PaintScreenDeps, 'host' | 'chosen' | 'status' | 'save'> & { now(): PaintScreen | null; open(): PaintScreen }): PaintActionHost {
  return {
    companion: () => d.host().companion,
    chosen: d.chosen,
    committing: () => d.now()?.busy ?? false,
    due: () => d.now()?.watch.due.size ?? 0,
    // With no screen nothing has asked yet which sheets are due: the commit finds them itself.
    checking: () => d.now()?.watch.checking ?? true,
    setMode: (m) => (d.now() ?? d.open()).sheet.setMode(m),
    commit: () => void (d.now()?.commit() ?? commitNow({ host: d.host, due: () => new Set(), checking: () => true, status: d.status })),
    startLayers: () => void d.open().panel.startLayers(),
    whyNoStart: (id) => whyNoStart(d.host(), id),
    usedByFaces: (id) => usedByFaces(d.host(), id),
    available: (a) => {
      const now = d.now();
      if (now) return now.panel.available(a);
      const { companion } = d.host();
      return layerActionOpen(companion, stackOf(companion, d.chosen()), null, a);
    },
    run: (a) => void d.open().panel.run(a),
    layout: (id) => void saveLayout({ host: d.host, status: d.status, save: d.save }, id, false),
  };
}

/**
 * Registers the actions of layered textures on `r`, so the header's buttons, the menus, F3 and the F1
 * list reach them by id (actions/registry.ts); the answer takes them out. None has a key. Each says why it can't run now.
 */
export function registerPaintActions(r: ActionRegistry, h: PaintActionHost): (() => void)[] {
  const t = TEXT.surface.layers.actions;
  const layered = (): true | string => (hasStacks(h.companion()) ? true : t.noLayers);
  const onList = (a: 'add' | 'addFill' | 'addImage' | 'duplicate' | 'delete' | 'up' | 'down'): (() => true | string) => () => {
    const s = stackOf(h.companion(), h.chosen());
    if (!s) return h.chosen() ? t.notLayered : t.pickTexture;
    return h.available(a);
  };
  const view = (m: SheetMode) => ({ whileBusy: true as const, available: layered, run: () => h.setMode(m) });
  return [
    r.register('uv.saveLayout', {
      available: () => {
        const id = h.chosen();
        return !id ? t.pickTexture : h.usedByFaces(id) ? true : TEXT.surface.layers.rowMenu.noFaces;
      },
      run: () => {
        const id = h.chosen();
        if (id) h.layout(id);
      },
    }),
    r.register('paint.viewSource', view('source')),
    r.register('paint.viewGame', view('game')),
    r.register('paint.commitNow', {
      available: () => (!hasStacks(h.companion()) ? t.noLayers : h.committing() ? t.working : h.due() === 0 && !h.checking() ? TEXT.surface.layers.header.nothingTip : true),
      run: () => h.commit(),
    }),
    r.register('paint.startLayers', {
      available: () => {
        const id = h.chosen();
        return id ? (h.whyNoStart(id) ?? true) : t.pickTexture;
      },
      run: () => h.startLayers(),
    }),
    r.register('paint.addLayer', { available: onList('add'), run: () => h.run('add') }),
    r.register('paint.addFillLayer', { available: onList('addFill'), run: () => h.run('addFill') }),
    r.register('paint.addImageLayer', { available: onList('addImage'), run: () => h.run('addImage') }),
    r.register('paint.duplicateLayer', { available: onList('duplicate'), run: () => h.run('duplicate') }),
    r.register('paint.deleteLayer', { available: onList('delete'), run: () => h.run('delete') }),
    r.register('paint.layerUp', { available: onList('up'), run: () => h.run('up') }),
    r.register('paint.layerDown', { available: onList('down'), run: () => h.run('down') }),
  ];
}

// SPDX-License-Identifier: MIT
// The Surface workspace (design 2026-12-14 §6.3): the shared view frame (the same element the Model and Checks tabs
// place, so the view keeps its place and size on a switch) and a right column of the page's one width with its groups:
// the open form of a sheet, Palette (palette-panel.ts; Textures in Detailing, with New and Pack in its heading), Finish (finish-panel.ts), the
// cards of the open texture and the lit strip, Layers, Marks and panel lines, Screen styles and colors, and Item, the last two
// collapsed at first. The switch in the row over the view turns it from
// Materials to Detailing: halves.ts says what stands in which. Its header strip (surface-header.ts: Parts or Faces, Select, Play and the effect state) and the eyedropper (eyedropper.ts) join the
// shared frame's header and shelf while the tab shows. A texture row dragged onto the view goes on the face under the
// pointer, or on the selection when dropped there. The finish panel shows the picked faces, or the faces the Select menu
// chose until the pick changes.
//
// This is what the tab shows. What its commands work with (the picks, the UV editor, the menus, the layers' screen) is the page's:
// surface-tools.ts.
//
// The palette report is asked of the document worker once per design change (its compressed figure runs the game's
// zstd, which never runs on the page), as the checks are, never on a redraw; while the tab is hidden nothing is asked.
// The last report stays for the page, for the status bar's palette line (app.ts reads lastPalette).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import { withKeys } from '../../shared/keys';
import { frameStrips, group, splitter, viewFrame } from '../model/model-workspace';
import { Eyedropper } from './eyedropper';
import { FinishPanel } from './finish-panel';
import { SurfaceHeader } from './surface-header';
import { ItemPanel } from '../view/item-panel';
import { partHit } from '../view/landing';
import type { Workspace, WorkspaceContext } from '../workspaces';
import { headedGroup, type HeadedGroup } from './headed-group';
import { PalettePanel, TEXTURE_DRAG, type Making } from './palette-panel';
import { questions } from '../../shared/questions';
import { DISPLAY_KINDS } from '../view/uv-displays';
import { showHalf, type Half, type SurfaceControl } from './halves';
import { mountSheetTools, type MountedSheetTools } from './sheets/routes';
import { StylesPanel } from './sheets/sheets-panel';
import { StripCard } from './sheets/strip-card';
import { TextureCard } from './sheets/texture-card';
import { stripsOn } from './sheets/strips';
import { whyNoTrim } from './sheets/trim-picture';
import { surfaceTools, type SurfaceTools } from './surface-tools';

// Which of the column's groups are closed, kept while the window is open: Screen styles and colors, and Item, start closed.
const closed = new Set<string>(['surface-styles', 'surface-item']);

/** Whether the UV editor stands open in each half: Detailing starts with it. As the user leaves it, while the window is open; never saved. */
const editorIn: Record<Half, boolean> = { materials: false, detailing: true };

/** The tab while it is mounted. */
let shown: SurfaceTab | null = null;

/** The last palette report, with the host and mark it is of: the status bar shows it while they are the ones open. */
let latest: { host: DocumentHost; mark: string; report: api.PaletteReport } | null = null;
const listeners = new Set<() => void>();

/** The last palette report for `host` as it is now (its mark), or null. */
export function lastPalette(host: DocumentHost): api.PaletteReport | null {
  return latest && latest.host === host && latest.mark === host.mark ? latest.report : null;
}

/** Calls `fn` each time a palette report arrives; returns the call that stops it. */
export function onPalette(fn: () => void): () => void {
  listeners.add(fn);
  return () => void listeners.delete(fn);
}

/**
 * Asks `host` for its palette report once per design change: one ask at a time, and one more after it when the design
 * moved on meanwhile; a stale answer (a step was on its way) is asked again. `got` hears each report.
 */
export class PaletteFollower {
  private asking = false;
  private again = false;
  private stopped = false;

  constructor(private readonly host: () => DocumentHost, private readonly got: (host: DocumentHost, mark: string, r: api.PaletteReport) => void, private readonly failed: (why: string) => void = () => undefined) {}

  /** The design changed (or the tab was shown): ask, or ask again once the ask in flight is answered. */
  changed(): void {
    if (this.stopped) return;
    if (this.asking) {
      this.again = true;
      return;
    }
    void this.ask();
  }

  private async ask(): Promise<void> {
    this.asking = true;
    this.again = false;
    const h = this.host();
    const mark = h.mark;
    try {
      const a = await h.paletteReport();
      if (this.stopped) return;
      // An answer for a design no longer open (the window switched designs meanwhile) is dropped and asked again.
      if (h !== this.host()) this.again = true;
      else if (a.ok) this.got(h, mark, a.report);
      else if ('refused' in a) this.failed(a.refused);
      else if (h.mark !== mark) this.again = true;
    } finally {
      this.asking = false;
    }
    if (this.again && !this.stopped) this.changed();
  }

  stop(): void {
    this.stopped = true;
  }
}

/** The view's canvas pixel under a drag event. */
function canvasPx(view: WorkspaceContext['view'], e: DragEvent): [number, number] | null {
  const canvas = view.element.querySelector('canvas');
  if (!canvas) return null;
  const r = canvas.getBoundingClientRect();
  return [e.clientX - r.left, e.clientY - r.top];
}

/** The tab's panels, from its mount to its unmount. */
class SurfaceTab {
  readonly tools: SurfaceTools;
  readonly finishBody: HTMLElement;
  private readonly palette: PalettePanel;
  private readonly finish: FinishPanel;
  private readonly item: ItemPanel;
  private readonly opened: TextureCard;
  private readonly strip: StripCard;
  private readonly styles: StylesPanel;
  private readonly textures: HeadedGroup;
  private readonly showStyles: () => void;
  private header: SurfaceHeader | null = null;
  private eyedropper: Eyedropper | null = null;
  private readonly offs: (() => void)[] = [];
  /** The controls that stand in one half of the tab or in both (halves.ts). */
  private readonly controls: Partial<Record<SurfaceControl, HTMLElement[]>>;

  constructor(el: HTMLElement, private readonly ctx: WorkspaceContext) {
    const { view } = ctx;
    const tools = (this.tools = surfaceTools(ctx));
    const space = document.createElement('div');
    space.id = 'surfacespace';
    // The view's row, which the UV editor opens in, left of the view (uv-split.ts).
    const middle = viewFrame(ctx, 'surface');
    const right = document.createElement('aside');
    right.id = 'surface-right';
    const title = document.createElement('div');
    title.className = 'ph';
    title.textContent = TEXT.surface.properties;
    const g = TEXT.surface.groups;
    const pal = (this.textures = headedGroup('surface-palette', g.palette, closed));
    const lay = group('surface-layers', g.layers, closed);
    const col = TEXT.surface.column.groups;
    const marks = group('surface-marks', col.marks, closed);
    const styles = group('surface-styles', col.styles, closed);
    const cost = group('surface-costs', g.costs, closed);
    const fin = group('surface-finish', g.finish, closed);
    const it = group('surface-item', g.item, closed);
    this.palette = new PalettePanel(ctx, pal.body, {
      texture: tools.texture,
      facePick: tools.pick,
      paint: {
        rowMenu: (id) => tools.paint?.rowMenu(id) ?? [],
        runRow: (choice, id) => {
          // The layers it starts are shown.
          if (choice === 'startLayers') this.turnTo('detailing');
          return tools.paint?.runRow(choice, id) ?? Promise.resolve();
        },
        rowNote: (id) => tools.paint?.rowNote(id) ?? null,
      },
      trim: {
        has: (id) => stripsOn(ctx.session.host, id) !== null,
        // A sheet that Drydock draws opens its form.
        why: (id) => (stripsOn(ctx.session.host, id)?.marked === false ? null : whyNoTrim(ctx.session.host, id)),
        open: (id) => tools.openTrim(id),
      },
      opens: () => ctx.jobs.surface.now === 'detailing',
      putAway: (id) => tools.open.isPutAway(id),
      make: (what) => this.make(what),
    });
    pal.acts.append(...this.palette.heading);
    // Not a Trim Sheet: the texture's row counts no strips then.
    this.offs.push(tools.open.onChange((what) => {
      if (what === 'use' && tools.open.use?.sheet && !tools.open.sheet) this.palette.redraw();
    }));
    this.showStyles = () => {
      styles.open();
      styles.el.scrollIntoView?.({ block: 'nearest' });
    };
    this.item = new ItemPanel(ctx);
    it.body.append(this.item.element);
    this.finishBody = fin.body;
    cost.body.append(this.palette.costs);
    // The places of the column that hold no group: the open form over the textures, and the two cards under them.
    const place = (id: string): HTMLElement => Object.assign(document.createElement('div'), { id });
    const forms = place('surface-forms'), opened = place('surface-opened'), strip = place('surface-strip');
    this.opened = new TextureCard(tools.sheetsDeps, tools.open);
    this.strip = new StripCard(tools.sheetsDeps, tools.open, (faces) => tools.ship.show(faces));
    opened.append(this.opened.element);
    strip.append(this.strip.element);
    this.styles = new StylesPanel(tools.sheetsDeps, () => tools.openForms(), styles.body);
    // Right under the textures stands what is worked with next: Finish in Materials, the cards and Layers in Detailing.
    right.append(title, forms, pal.el, fin.el, cost.el, opened, strip, lay.el, marks.el, styles.el, it.el);
    ctx.slot.place(right);

    this.finish = new FinishPanel(ctx, fin.body, {
      onUnits: (fn) => view.onUnits(fn),
      setPreview: (st) => ctx.effects?.setState(st),
      effectState: () => ctx.effects?.state() ?? 'live',
      pickedCorners: () => {
        const e = view.edit;
        const sel = e.on && e.part !== null ? e.selection : null;
        const els = sel?.elementsAs('points');
        const pts = els && 'points' in els && Array.isArray(els.points) ? (els.points as number[]) : [];
        if (!pts.length || e.part === null) return [];
        const h = ctx.session.host;
        const at = questions.topology({ design: h.design, companion: h.companion }, e.part)?.points ?? new Float64Array();
        return pts.flatMap((i): api.Vec3[] => (i * 3 + 2 < at.length ? [[at[i * 3]!, at[i * 3 + 1]!, at[i * 3 + 2]!]] : []));
      },
    });
    this.offs.push(ctx.effects?.onChange(() => this.finish.refreshPreview()) ?? (() => undefined));

    space.append(middle, right, splitter(space));
    el.append(space);

    // The palette report, once per design change while the tab is shown.
    const follower = new PaletteFollower(
      () => ctx.session.host,
      (host, mark, r) => {
        latest = { host, mark, report: r };
        this.palette.refresh(r);
        for (const fn of [...listeners]) fn();
      },
      (why) => ctx.status(why, 'problem'),
    );
    const askPalette = (): void => {
      const known = lastPalette(ctx.session.host);
      if (known) this.palette.refresh(known);
      else follower.changed();
    };
    this.offs.push(() => follower.stop());

    // The shared header holds Model's Object/Edit pair, the same switch as this header's Parts | Faces, and the frame hides it
    // and the shape tools for this tab (viewFrame). The handles go too: a drag here only selects, and the tool chosen comes
    // back with the Model tab. G, R and S still work, with the Symmetry, Pivot, Orientation and Snap that stand in the row.
    view.setHandlesOff('surface', true);
    this.offs.push(() => view.setHandlesOff('surface', false));

    tools.show({
      frame: frameStrips()?.centre ?? middle,
      layers: lay.body,
      forms,
      open: (which) => {
        this.turnTo('detailing');
        if (which === 'layers') lay.open();
        (which === 'layers' ? lay.el : forms).scrollIntoView?.({ block: 'nearest' });
      },
      editorToggled: (open) => (editorIn[ctx.jobs.surface.now] = open),
      facesChanged: () => {
        this.finish.show(tools.faces());
        this.redrawCards();
      },
      stepped: () => {
        follower.changed();
        this.styles.refresh();
      },
      designChanged: () => {
        this.palette.designChanged();
        this.finish.designChanged();
        this.styles.refresh();
      },
      designShown: askPalette,
      headerChanged: () => this.header?.refresh(),
      headerWidth: () => this.header?.minWidth() ?? 0,
      rowsChanged: () => this.palette.redraw(),
      pictureCame: () => this.redrawCards(),
      choose: (id) => this.palette.choose(id),
      addPicture: (from) => this.palette.addPicture(from),
    });
    const sheetTools = this.frameTools(right, marks.body);
    this.controls = {
      ...this.palette.parts,
      ...sheetTools,
      finish: [fin.el],
      costs: [cost.el],
      layers: [lay.el],
      forms: [forms],
      opened: [opened],
      strip: [strip],
      marks: [marks.el],
      styles: [styles.el],
      item: [it.el],
      ...(this.header?.displays ? { displays: [this.header.displays] } : {}),
      ...(this.eyedropper ? { eyedropper: [this.eyedropper.button] } : {}),
    };
    this.drops();
    this.offs.push(ctx.jobs.surface.onChange(() => this.showHalf()));
    // The areas, the lengths and the figures say another unit.
    this.offs.push(view.onUnits(() => {
      this.palette.redraw();
      this.redrawCards();
    }));
    // An editor opened on another tab stays.
    if (tools.editorOpen) editorIn[ctx.jobs.surface.now] = true;
    this.showHalf();
    askPalette();
    tools.facesChanged();
  }

  private turnTo(half: Half): void {
    this.ctx.jobs.surface.set(half);
  }

  /** An entry of New: its form opens over the textures, and a design color shows in the list of them. */
  private make(what: Making): void {
    const forms = this.tools.openForms();
    if (what === 'trim') forms.newTrim();
    else if (what === 'screen') forms.newScreen();
    else if (what === 'text') forms.newText();
    else if (what === 'style') forms.newStyle();
    else {
      forms.newColor();
      this.showStyles();
    }
  }

  /** Shows what stands in the half the switch is on, with the UV editor as it was left there. */
  private showHalf(): void {
    const { tools } = this;
    const half = this.ctx.jobs.surface.now;
    // A display that is on keeps its buttons in Materials, as it can only be turned off by them.
    showHalf(this.controls, half, (c) => c === 'displays' && DISPLAY_KINDS.some((k) => tools.displays?.on(k)));
    this.textures.title(half === 'detailing' ? TEXT.surface.column.groups.textures : TEXT.surface.groups.palette);
    // A click on a row does another thing in each half, and its tip says which.
    this.palette.redraw();
    tools.showEditor(editorIn[half]);
    tools.halfChanged();
  }

  /** The picked faces, the design, the unit or a picture is another. Of the open texture the cards hear by themselves. */
  private redrawCards(): void {
    this.opened.redraw();
    this.strip.redraw();
  }

  /** The row's own things, the eyedropper and the sheet tools' buttons, in the shared frame while the tab shows. */
  private frameTools(column: HTMLElement, marks: HTMLElement): MountedSheetTools['parts'] {
    const { ctx, tools } = this;
    const { view } = ctx;
    const strips = frameStrips();
    if (strips) {
      const own = document.createElement('div');
      this.header = new SurfaceHeader(own, {
        playing: () => ctx.effects?.playing() ?? false,
        setPlaying: (on) => ctx.effects?.setPlaying(on),
        state: () => ctx.effects?.state() ?? 'live',
        setState: (st) => ctx.effects?.setState(st),
        onEffects: (fn) => {
          const offFx = ctx.effects?.onChange(fn) ?? (() => undefined);
          const offEdit = view.edit.onChange(fn);
          return () => {
            offFx();
            offEdit();
          };
        },
        level: () => (view.edit.on ? 'faces' : 'parts'),
        toggleLevel: () => view.edit.toggle(),
        openSelect: (anchor) => {
          const at = anchor.getBoundingClientRect(), box = view.element.getBoundingClientRect();
          tools.openSelect([Math.max(0, at.left - box.left), 4]);
        },
        keyed: (text) => withKeys(text, ctx.keymap()),
        uvs: { open: () => tools.editorOpen, toggle: () => tools.toggleEditor() },
        displays: { on: (k) => tools.displays?.on(k) ?? false, toggle: (k) => tools.displays?.toggle(k), busy: (k) => tools.displays?.busy(k) ?? false },
        only: { on: () => tools.open.only, set: (on) => (tools.open.only = on), why: () => (tools.open.id === null ? TEXT.surface.ship.noneOpen : null) },
        ...(tools.paint ? { paint: tools.paint.headerDeps() } : {}),
      });
      this.offs.push(ctx.row.put({ start: ctx.jobs.surface.element, own: [this.header.element] }));
      this.eyedropper = new Eyedropper({
        view,
        host: () => ctx.session.host,
        read: (r) => {
          this.finish.fromFace(r);
          // What it read stands in Finish, with Apply to picked.
          if (r) this.turnTo('materials');
        },
        status: ctx.status,
        armed: (on) => tools.aim('eyedropper', on),
      });
      strips.shelf.append(this.eyedropper.button);
    }
    // Marks, panel lines, lenses, mod displays, mod lights and the two routes (sheets/routes.ts): the rows of the picked ones have a group of their own,
    // and their buttons follow the eyedropper's on the shelf.
    const mounted = mountSheetTools(ctx, {
      column,
      marks,
      turnTo: (half) => this.turnTo(half),
      openForm: (which) => (which === 'trim' ? tools.openForms().newTrim() : tools.openForms().newScreen()),
      openPane: () => void tools.openEditor(),
    }, tools.sheetTools);
    this.offs.push(() => mounted.dispose());
    // Keep the ModDisplayTool registry refreshed when the Surface workspace mounts.
    void tools.sheetTools.modDisplay.registry.refresh().catch(() => undefined);
    return mounted.parts;
  }

  /** A texture row, or a picture file (design §5: "drop a file on the panel or on picked faces"), dropped on the view. */
  private drops(): void {
    const { view } = this.ctx;
    const takes = (e: DragEvent): boolean => e.dataTransfer?.types.includes(TEXTURE_DRAG) === true || e.dataTransfer?.types.includes('Files') === true;
    const over = (e: DragEvent): void => {
      if (!takes(e)) return;
      e.preventDefault();
      e.dataTransfer!.dropEffect = 'copy';
      this.tools.aim('drag', true);
    };
    const left = (e: DragEvent): void => {
      if (!view.element.contains(e.relatedTarget as Node | null)) this.tools.aim('drag', false);
    };
    const drop = (e: DragEvent): void => {
      if (!takes(e)) return;
      e.preventDefault();
      const px = canvasPx(view, e);
      const at = px ? partHit(view.scene, view.viewport.ray(px), view.shown.snapSkip()) : null;
      const hit = at ? { part: at.part, face: at.face } : null;
      this.tools.aim('drag', false);
      const id = e.dataTransfer?.getData(TEXTURE_DRAG);
      if (id) return void this.palette.dropped(id, hit);
      // A file over no part comes in as From file… does, on the selection if any.
      void this.palette.dropFiles([...(e.dataTransfer?.files ?? [])], null, hit ?? 'none');
    };
    view.element.addEventListener('dragover', over);
    view.element.addEventListener('dragleave', left);
    view.element.addEventListener('drop', drop);
    this.offs.push(() => view.element.removeEventListener('dragover', over), () => view.element.removeEventListener('dragleave', left), () => view.element.removeEventListener('drop', drop));
  }

  dispose(): void {
    for (const off of this.offs) off();
    this.tools.hide();
    this.palette.dispose();
    this.finish.dispose();
    this.header?.dispose();
    this.eyedropper?.dispose();
    this.opened.dispose();
    this.strip.dispose();
    this.styles.dispose();
    this.item.dispose();
  }
}

/** The Finish group's body while the tab is mounted, else null. */
export function surfaceFinishBody(): HTMLElement | null {
  return shown?.finishBody ?? null;
}

export const surfaceWorkspace: Workspace = {
  id: 'surface',
  title: TEXT.surface.tab,
  mount(el, ctx) {
    surfaceWorkspace.unmount();
    shown = new SurfaceTab(el, ctx);
  },
  unmount() {
    shown?.dispose();
    shown = null;
  },
};

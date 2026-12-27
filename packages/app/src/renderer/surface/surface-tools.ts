// SPDX-License-Identifier: MIT
// Surface's working half: everything its commands act with, made once for the page. The texture picked, the faces picked across
// parts, the UV editor beside the view, the Unwrap, Seams and Pack menus, the projection gizmo, the Mark and Panel Lines
// tools, the layers' screen and the sheet forms. The Surface tab (surface-workspace.ts) is the other half: it shows what is
// here in its panels, and tells this half when it comes (`show`) and goes (`hide`).
//
// The open texture (open-texture.ts) is made here, once: the pane, the view (ship-pointer.ts) and the column's cards each read
// it, and this file tells it of picks and steps.
//
// Every command works on every tab. The UV editor opens beside the view on any of them; the layers and the sheet forms, which
// stand in the tab's column on Surface, open in the page's tool slot elsewhere (slots `surface.layers`, `surface.sheets`),
// with the design's textures to pick from over them. What takes hold of the view (the click on another part's face, the
// handles hidden) is held only while the tab shows.
import * as api from '@drydock-soh/core/api';
import { actionFor, ctrlHeld } from '../../shared/keys';
import { questions } from '../../shared/questions';
import { TEXT } from '../../shared/text';
import { onPageStart, takeKeys } from '../frame/page-parts';
import { onRightClick } from '../frame/right-click';
import { frameStrips } from '../model/model-workspace';
import { runSurfaceFace, selectBy, selectByChoices, surfaceFaceChoices, type SelectByChoice } from '../model/edit-menus';
import { leavesKeys } from '../pressed-control';
import { FloatingMenu } from '../view/floating-menu';
import { partHit } from '../view/landing';
import { sidePane, type SidePane } from '../view/side-pane';
import { UvDisplays } from '../view/uv-displays';
import { commitEditsOrReport, type WorkspaceContext } from '../workspaces';
import { ChosenTexture } from './chosen-texture';
import { SurfaceFacePick } from './face-pick';
import { OpenTexture } from './open-texture';
import { PackMenu } from './pack-menu';
import { listOf } from './paint/layer-rules';
import { PaintHeader } from './paint/paint-header';
import { DELETES, pageShown, paintActionHost, PaintScreen, registerPaintActions } from './paint/paint-screen';
import { saveLayout } from './paint/uv-layout';
import { sourcesById } from './palette-panel';
import { pickedFaces } from './picked-faces';
import { ProjectionGizmo } from './projection-gizmo';
import { refreshOnce } from './refresh-hold';
import { registerSeamMenu, SeamMenu, seamTarget } from './seam-menu';
import { ShipPointer } from './ship-pointer';
import { countFaces, notesShown } from './sheets/strips';
import { mapNotes, trimOf } from './sheets/trim-editor';
import { whyNoTrim } from './sheets/trim-picture';
import { TexturePictures } from './texture-pictures';
import type { SheetsDeps } from './sheets/form';
import { SheetTools } from './sheets/routes';
import { registerSheetActions, SheetForms } from './sheets/sheets-panel';
import { TextureSelect } from './texture-select';
import { UnwrapMenu } from './unwrap-menu';
import { registerUvActions } from './uv-actions';
import { UvEditor } from './uv-editor';

/** The least width the UV editor leaves the view on another tab than Surface, in px. */
const VIEW_MIN_PX = 360;

type Px = readonly [number, number];
/** A place in an element, in its pixels. */
interface Place {
  readonly el: HTMLElement;
  readonly px: Px;
}

/** What aims at faces of the ship, any of which may show another texture than the open one: the whole ship shows while one does. */
export type Aim = 'mark' | 'lines' | 'lens' | 'eyedropper' | 'drag';

/** What the tab on show gives the working half: where the layers and the sheet forms stand, and what to draw again. */
export interface SurfacePanels {
  /** The view's frame, which the UV editor opens beside. */
  readonly frame: HTMLElement;
  readonly layers: HTMLElement;
  /** The top of the column, for the sheet form that is open. */
  readonly forms: HTMLElement;
  /** Brings the Layers group, or the open form, on show. */
  open(which: 'layers' | 'forms'): void;
  /** The user opened the UV editor or closed it. */
  editorToggled(open: boolean): void;
  /** The faces to show are others, or changed. */
  facesChanged(): void;
  /** The design took a step. */
  stepped(): void;
  /** Another design is open: what is held by id goes. */
  designChanged(): void;
  /** Then what the new design holds is asked for. */
  designShown(): void;
  /** The header's buttons, as they are now. */
  headerChanged(): void;
  /** The width the header needs, which the UV editor leaves the view. */
  headerWidth(): number;
  /** The texture rows draw again. */
  rowsChanged(): void;
  /** A texture's picture that was asked for (SheetsDeps.picture) is there. */
  pictureCame(): void;
  /** Picks a texture's row. */
  choose(id: string): void;
  /** Puts a picture of the game's library, or of a file, in the texture list, on no face: its id, or null for none. */
  addPicture(from: 'library' | 'file'): Promise<string | null>;
}

/**
 * The view's faces of `parts` in sight inside screen box `b`: each face whose middle projects into the box and is the
 * face the view shows there (a ray from that pixel meets it first), so faces behind others aren't taken.
 */
function facesInBox(ctx: WorkspaceContext, b: readonly [number, number, number, number], parts: readonly number[]): { part: number; face: number }[] {
  const view = ctx.view;
  const h = ctx.session.host;
  const on = { design: h.design, companion: h.companion };
  const [x0, x1, y0, y1] = [Math.min(b[0], b[2]), Math.max(b[0], b[2]), Math.min(b[1], b[3]), Math.max(b[1], b[3])];
  const skip = view.shown.unpickable();
  const out: { part: number; face: number }[] = [];
  for (const part of parts) {
    if (skip.has(part)) continue;
    const a = questions.drawPart(on, part);
    if (!a) continue;
    // Each drawn face's middle: the mean of its drawn corners.
    const n = a.triCounts.length;
    const mid = new Float64Array(n * 3), corners = new Uint32Array(n);
    a.drawnToFace.forEach((f, t) => {
      for (let c = t * 9; c < t * 9 + 9; c++) mid[f * 3 + (c % 3)] = mid[f * 3 + (c % 3)]! + a.position[c]!;
      corners[f] = corners[f]! + 3;
    });
    for (let f = 0; f < n; f++) {
      const k = corners[f]!;
      if (!k) continue;
      // What shows as glass isn't boxed: partHit gives it where nothing else is under the pointer.
      if (view.scene.only && view.scene.glass(part, f)) continue;
      const [x, y] = view.viewport.project([mid[f * 3]! / k, mid[f * 3 + 1]! / k, mid[f * 3 + 2]! / k]);
      if (x < x0 || x > x1 || y < y0 || y > y1) continue;
      const hit = partHit(view.scene, view.viewport.ray([x, y]), skip);
      if (hit && hit.part === part && hit.face === f) out.push({ part, face: f });
    }
  }
  return out;
}

export class SurfaceTools {
  readonly texture: ChosenTexture;
  readonly open: OpenTexture;
  /** The open texture on the ship. */
  readonly ship: ShipPointer;
  readonly pick: SurfaceFacePick;
  readonly gizmo: ProjectionGizmo;
  readonly sheetTools: SheetTools;
  readonly sheetsDeps: SheetsDeps;
  /** The layers' screen, the sheet forms and the view's UV displays, while they show. */
  paint: PaintScreen | null = null;
  forms: SheetForms | null = null;
  displays: UvDisplays | null = null;
  editor: UvEditor | null = null;
  /** The place beside the view, once the editor was opened in it. */
  private side: SidePane | null = null;
  private readonly unwrap: UnwrapMenu;
  private readonly packMenu: PackMenu;
  private readonly seams: SeamMenu;
  private readonly selectMenu = new FloatingMenu();
  private panels: SurfacePanels | null = null;
  /** What the tab takes back as it goes. */
  private offs: (() => void)[] = [];
  /** Where the design's textures can be picked while Surface doesn't show: over the UV editor, the layers and the sheet forms. */
  private readonly selects = new Set<TextureSelect>();
  private readonly aims = new Set<Aim>();
  private readonly pictures = new TexturePictures((files) => window.drydock.textureSources(files), () => {
    this.forms?.redraw();
    this.editor?.refresh();
    this.panels?.pictureCame();
  });
  /** The layers' edits asked for before their list went, which an undo still waits for. */
  private tail: Promise<unknown> = Promise.resolve();
  /** The faces the Select menu chose, until the pick changes. */
  private chosen: api.UvSelection[] | null = null;
  private choosing = false;
  private ctrlAtPress = false;
  /** Source, Game and Commit now over the layers in the slot. */
  private paintHead: PaintHeader | null = null;
  /** The slot closes because the tab takes over what it shows. */
  private moving = false;
  /** The display's line about its work, while the status bar shows it. */
  private working = '';

  constructor(readonly ctx: WorkspaceContext) {
    const view = ctx.view;
    this.texture = new ChosenTexture(() => ctx.session.host);
    this.open = new OpenTexture({ host: () => ctx.session.host, texture: this.texture, failed: (why) => ctx.status(why, 'problem'), shown: () => this.detailing || this.editorOpen });
    this.pick = new SurfaceFacePick({
      design: () => ctx.session.host.design,
      edit: view.edit,
      hitAt: (px) => {
        const h = partHit(view.scene, view.viewport.ray(px), view.shown.unpickable());
        return h && h.face >= 0 ? { part: h.part, face: h.face } : null;
      },
      facesInBox: (b, parts) => facesInBox(ctx, b, parts),
      parts: () => ctx.selection.ids,
      ctrl: () => this.ctrlAtPress,
      status: (t) => ctx.status(t),
    });
    this.gizmo = new ProjectionGizmo(ctx, { preview: (d) => this.editor?.showPreview(d), allStates: () => this.editor?.sameInAllStates ?? false });
    this.unwrap = new UnwrapMenu({
      host: () => ctx.session.host,
      status: (t, k) => ctx.status(t, k),
      sources: () => this.sources(),
      camera: () => this.camera(),
      project: (kind, faces, layer) => this.gizmo.start(kind, faces, layer),
      // The Size row in the user's unit of measure, as the game's dialog reads it; core takes feet.
      units: () => ctx.units(),
    });
    this.packMenu = new PackMenu({ host: () => ctx.session.host, status: (t, k) => ctx.status(t, k), sources: () => this.sources() });
    this.seams = new SeamMenu({
      host: () => ctx.session.host,
      status: (t, k) => ctx.status(t, k),
      target: () => seamTarget({ on: view.edit.on, part: view.edit.part, selection: view.edit.selection, design: ctx.session.host.design, faces: this.picked() }),
    });
    this.sheetsDeps = {
      host: () => ctx.session.host,
      chosen: () => this.texture.now,
      choose: (id) => this.choose(id),
      status: ctx.status,
      units: () => ctx.units(),
      commit: async (label, edits, on) => (await commitEditsOrReport(on, label, edits, ctx.status, (notes) => mapNotes(notesShown(on, edits, notes), ctx.units()) || null)) === null,
      sources: () => this.sources(),
      faces: () => this.faces(),
      pick: (faces) => this.pickFaces(faces),
      picture: (id) => this.pictures.of(ctx.session.host, id),
      openPicture: (id) => this.openTrim(id),
      addPicture: () => (this.panels ? (from) => this.panels?.addPicture(from) ?? Promise.resolve(null) : null),
      ask: (message, buttons) => window.drydock.ask({ message, buttons, cancelId: buttons.length - 1 }),
      // A picked font is given to the page's core and the worker's before a layer names it.
      pickFont: async () => {
        const got = await window.drydock.pickFont();
        if (got.ok) await ctx.session.host.giveFonts([{ sha256: got.sha256, bytes: got.bytes }]);
        return got;
      },
    };
    this.sheetTools = new SheetTools(ctx, () => this.faces());
    const { marks, lines, lens } = this.sheetTools;
    marks.onChange(() => this.aim('mark', marks.active));
    lines.onChange(() => this.aim('lines', lines.active));
    lens.onChange(() => this.aim('lens', lens.active));
    this.ship = new ShipPointer({
      ctx,
      open: this.open,
      detailing: () => this.detailing,
      pane: () => this.editorOpen,
      picking: () => this.faces().length > 0,
      aiming: () => this.aims.size > 0,
    });
    // The header has Only This Texture, which needs an open one.
    this.open.onChange((what) => {
      if (what === 'only' || what === 'texture') this.panels?.headerChanged();
    });
    this.register();
    const picked = (): void => this.pickChanged();
    ctx.selection.onChange(picked);
    view.edit.onChange(picked);
    this.pick.onChange(picked);
    this.texture.onChange(() => this.forms?.refresh());
    view.onUnits(() => {
      this.forms?.redraw();
      this.editor?.refresh();
    });
    let host = ctx.session.host;
    let offHost = host.onChange(() => this.stepped());
    ctx.session.onState(() => {
      if (ctx.session.host === host) return;
      offHost();
      host = ctx.session.host;
      offHost = host.onChange(() => this.stepped());
      this.designChanged();
    });
  }

  // ---------------------------------------------------------------- what the commands act on

  /** The faces picked: every face of the picked parts, or at Faces level the faces picked across parts. */
  picked(): api.UvSelection[] {
    return pickedFaces({ ...this.ctx, facePick: this.pick });
  }

  /** The faces picked, or the Select menu's until the pick changes. */
  faces(): api.UvSelection[] {
    return this.chosen ?? this.picked();
  }

  /** The Surface tab shows, on its Detailing half. */
  get detailing(): boolean {
    return this.panels !== null && this.ctx.jobs.surface.now === 'detailing';
  }

  /** Whether the open texture follows the picks: in Detailing, and on another tab while the pane is open. In Materials the row in use is Apply's. */
  private get follows(): boolean {
    return this.panels ? this.detailing : this.editorOpen;
  }

  /** The faces picked are others: the open texture hears of them where it follows the picks. */
  private tellPicked(): void {
    // On another tab the ship shows whole, so a pick beside the open texture says nothing of Only This Texture.
    if (this.follows) this.open.picked(this.faces(), this.ship.showsAlone);
  }

  /** Something that aims at faces began, or ended. */
  aim(what: Aim, on: boolean): void {
    if (this.aims.has(what) === on) return;
    if (on) this.aims.add(what);
    else this.aims.delete(what);
    this.ship.changed();
  }

  /** The tab turned to its other half, or came: the first texture opens by the pick that is there. */
  halfChanged(): void {
    if (this.open.id === null) this.tellPicked();
    this.open.stepped();
    this.ship.changed();
  }

  sources(): Promise<Record<string, Uint8Array>> {
    return sourcesById({ host: () => this.ctx.session.host, readSources: (files) => window.drydock.textureSources(files) });
  }

  private choose(id: string): void {
    if (this.panels) this.panels.choose(id);
    else this.texture.set(id);
  }

  private camera(): { eye: api.Vec3; right: api.Vec3; up: api.Vec3 } {
    const cam = this.ctx.view.viewport.camera;
    cam.updateMatrixWorld();
    const m = cam.matrixWorld.elements;
    return { eye: [cam.position.x, cam.position.y, cam.position.z], right: [m[0]!, m[1]!, m[2]!], up: [m[4]!, m[5]!, m[6]!] };
  }

  // ---------------------------------------------------------------- the commands

  /** Where a menu opens: at `at` in the view, else at the pointer, in the UV editor when it is over that. */
  private place(at?: Px): Place {
    const ed = this.editor, view = this.ctx.view;
    if (ed && at === undefined && ed.element.matches?.(':hover') === true) return { el: ed.element, px: ed.pointer };
    return { el: view.element, px: at ?? view.pointer ?? [8, 8] };
  }

  /**
   * The Unwrap menu on the faces the editor shows (or the pick), on its layer. On another tab than Surface the pick can be of
   * another texture than the editor's, with no list there to say so: from the view the menu then takes the pick.
   */
  openUnwrap(at: Place): void {
    const ed = this.editor;
    const shown = ed && (ed.view.sel.length || this.panels || at.el === ed.element) ? ed.view.sel : null;
    this.unwrap.open(at.el, at.px, shown ?? this.picked(), ed?.layer ?? 'base', !this.ctx.view.edit.on);
  }

  openSeams(at: Place): void {
    this.seams.open(at.el, at.px);
  }

  /** Pack Islands on the faces the editor shows, its options at `px` in the editor. */
  pack(px?: Px): void {
    const ed = this.openEditor();
    if (ed) void this.packMenu.run(ed.view.sel, ed.layer, ed.element, px ?? ed.pointer);
  }

  /** The Select menu (by texture, slot, paint, effect or look) at `at` in the view. */
  openSelect(at: Px): void {
    const { ctx } = this;
    const h = ctx.session.host;
    const v = questions.finishValues({ design: h.design, companion: h.companion }, this.faces());
    const rgb = typeof v.paint === 'string' && v.paint !== 'mixed' && v.paint !== '' ? ([1, 3, 5].map((k) => parseInt((v.paint as string).slice(k, k + 2), 16)) as [number, number, number]) : undefined;
    this.selectMenu.show(ctx.view.element, at, TEXT.surface.header.select, selectByChoices(h.design, h.companion, rgb ? { paint: rgb } : {}), (c: SelectByChoice) => {
      const now = ctx.session.host;
      let got: api.UvSelection[];
      try {
        got = selectBy(now.design, now.companion, c.by);
      } catch (err) {
        return ctx.status(err instanceof Error ? err.message : String(err), 'problem');
      }
      if (!got.length) return ctx.status(TEXT.surface.selectBy.none);
      this.chooseFaces(got);
    });
  }

  /** Picks `got`, whole parts in the view and those faces of them for what acts on faces, until the pick changes. */
  private chooseFaces(got: api.UvSelection[]): void {
    const { ctx } = this;
    this.choosing = true;
    try {
      ctx.selection.set([...new Set(got.map((x) => x.part))]);
    } finally {
      this.choosing = false;
    }
    this.chosen = got;
    this.tellPicked();
    this.facesChanged();
    // The parts may be the ones that were picked: then nothing else tells it that these are its faces now.
    this.editor?.refresh();
    ctx.status(TEXT.surface.selectBy.picked(countFaces(got, ctx.session.host.design)));
  }

  /** Picks `faces` in place of what is picked: at Faces level one by one, else as the Select menu does. */
  private pickFaces(faces: readonly api.UvSelection[]): void {
    const { edit } = this.ctx.view;
    if (!edit.on || edit.part === null) return this.chooseFaces([...faces]);
    this.chosen = null;
    this.pick.set(faces);
    this.ctx.status(TEXT.surface.selectBy.picked(countFaces(faces, this.ctx.session.host.design)));
  }

  // ---------------------------------------------------------------- a texture's strips

  /** Edit Strips, or Use as Trim Sheet: texture `id` opens in the pane with its strips to edit, and the form of a sheet that Drydock draws. */
  openTrim(id: string): void {
    const { ctx } = this;
    const h = ctx.session.host;
    if (trimOf(h.companion, id)) return this.openForms().editTrim(id);
    const why = whyNoTrim(h, id);
    if (why !== null) return ctx.status(why, 'note');
    this.choose(id);
    this.openEditor()?.editStrips(true);
  }

  /** A key press, before the view's: the projection being placed has it first, then a strip that is looked at, then the UV editor under the pointer. */
  key(e: KeyboardEvent): boolean {
    return this.gizmo.key(e) || this.lookKey(e) || (this.editor?.key(e) ?? false);
  }

  /**
   * Esc lets go of the strip that is kept lit, and Up and Down go to the next one: with one kept, or with the pointer over the
   * pane, and for the strip's card with the pane closed too. Only while one looks; not in a field, nor while a tool runs.
   */
  private lookKey(e: KeyboardEvent): boolean {
    const { editor, open } = this;
    if (e.code !== 'Escape' && e.code !== 'ArrowUp' && e.code !== 'ArrowDown') return false;
    if (ctrlHeld(e) || e.shiftKey || e.altKey) return false;
    if (!(this.detailing || this.editorOpen) || this.aims.size || this.faces().length) return false;
    const at = e.target as { tagName?: string; type?: string; isContentEditable?: boolean } | null;
    if (at && !leavesKeys(e.target) && (at.tagName === 'INPUT' || at.tagName === 'SELECT' || at.tagName === 'TEXTAREA' || at.isContentEditable)) return false;
    // A slider or a list of choices moves with the arrows, also when it was used with the mouse and leaves the view its other keys.
    if (e.code !== 'Escape' && at && (at.tagName === 'SELECT' || (at.tagName === 'INPUT' && (at.type === 'range' || at.type === 'radio')))) return false;
    if (editor && (editor.stage !== 'looking' || editor.escapes)) return false;
    if (e.code === 'Escape') {
      if (!open.held) return false;
      open.hold(null);
    } else {
      // A picture has no strips to go to.
      if (!open.sheet || (!open.held && !editor?.pointed)) return false;
      open.step(e.code === 'ArrowDown' ? 1 : -1);
    }
    e.preventDefault();
    return true;
  }

  keyUp(e: KeyboardEvent): void {
    this.editor?.keyUp(e);
  }

  /** Whether a move in the UV editor runs, which nothing may cut into. */
  get busy(): boolean {
    return this.editor?.busy ?? false;
  }

  /** Resolves once the layers' edits asked for so far are made: an undo waits, so that it takes back the newest. */
  async settled(): Promise<void> {
    await this.tail;
    await this.paint?.panel.settled();
  }

  private register(): void {
    const { ctx } = this;
    registerUvActions(ctx.actions, { toggle: () => this.toggleEditor(), open: () => this.openEditor(), unwrapMenu: (at) => this.openUnwrap(this.place(at)), pack: () => this.pack() });
    registerSeamMenu(ctx.actions, { editing: () => ctx.view.edit.on, open: (at) => this.openSeams({ el: ctx.view.element, px: at ?? ctx.view.pointer ?? [8, 8] }) });
    registerSheetActions(ctx.actions, { deps: this.sheetsDeps, forms: () => this.openForms(), pane: () => this.openEditor(), use: () => this.open.sheet });
    registerPaintActions(ctx.actions, paintActionHost({
      host: () => ctx.session.host,
      chosen: () => this.texture.now,
      status: ctx.status,
      save: (name, png) => window.drydock.saveImage(name, png),
      now: () => this.paint,
      open: () => this.openLayers(),
    }));
    this.sheetTools.register();
    ctx.actions.register('surface.selectBy', { run: (at) => this.openSelect(at ?? ctx.view.pointer ?? [8, 8]) });
    // Detail and Own texels, at the end of the view's right-click menu while faces are picked.
    onRightClick({
      adds: () => {
        if (!ctx.view.edit.on) return [];
        const n = this.faces().reduce((k, x) => k + (Array.isArray(x.faces) ? x.faces.length : 0), 0);
        if (!n) return [];
        return surfaceFaceChoices(n).map((c) => ({ ...c, run: () => void runSurfaceFace(ctx.session.host, c.id, this.faces(), ctx.status) }));
      },
    });
  }

  // ---------------------------------------------------------------- the UV editor's place

  get editorOpen(): boolean {
    return this.side?.has('uv') ?? false;
  }

  /** The user opens the editor or closes it (Alt+U, the UVs button). */
  toggleEditor(): void {
    this.showEditor(!this.editorOpen);
    this.panels?.editorToggled(this.editorOpen);
  }

  /** The editor, opened first where it is closed: for the commands that work in it. */
  openEditor(): UvEditor | null {
    if (!this.editorOpen) this.toggleEditor();
    return this.editor;
  }

  showEditor(open: boolean): void {
    if (open === this.editorOpen) return;
    if (open) this.showPane();
    else this.side?.hide('uv');
    // The pane starts on the texture the picked faces show, where none is open.
    if (open && this.open.id === null) this.tellPicked();
    this.open.stepped();
    this.ship.changed();
  }

  private showPane(): void {
    const { ctx } = this;
    const frame = this.panels?.frame ?? frameStrips()?.centre;
    if (!frame) return;
    const el = document.createElement('div');
    let select: TextureSelect | null = null;
    this.side = sidePane(frame);
    this.side.show('uv', el, {
      opened: () => {
        select = this.textureSelect();
        this.editor = new UvEditor(ctx, el, this.pick, {
          readSources: (files) => window.drydock.textureSources(files),
          chosen: () => this.texture.now,
          onChosen: (fn) => this.texture.onChange(fn),
          picker: select.element,
          open: this.open,
          sheets: this.sheetsDeps,
          faces: () => this.faces(),
          deletes: (e) => DELETES.has(actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, ['object', 'edit'], ctx.keymap())),
          commands: {
            unwrap: (px) => this.openUnwrap({ el, px }),
            seams: (px) => this.openSeams({ el, px }),
            pack: (px) => this.pack(px),
          },
          saveLayout: (picture) => {
            const id = this.texture.now;
            if (id) void saveLayout({ host: () => ctx.session.host, status: ctx.status, save: (name, png) => window.drydock.saveImage(name, png) }, id, picture);
          },
        });
      },
      closed: () => {
        this.dropSelect(select);
        select = null;
        this.editor?.dispose();
        this.editor = null;
      },
      changed: () => this.panels?.headerChanged(),
      // The view keeps what its header's widest group needs; the editor gives way first.
      viewMin: () => this.panels?.headerWidth() ?? VIEW_MIN_PX,
    });
  }

  private textureSelect(): TextureSelect {
    const x = new TextureSelect(this.texture, () => this.ctx.session.host);
    this.selects.add(x);
    x.show(!this.panels);
    return x;
  }

  private dropSelect(x: TextureSelect | null): void {
    if (!x) return;
    this.selects.delete(x);
    x.dispose();
  }

  // ---------------------------------------------------------------- the layers and the sheet forms

  /** The layers' screen on show: in the tab's column on Surface, else in the tool slot. */
  openLayers(): PaintScreen {
    if (this.panels) this.panels.open('layers');
    else if (!this.ctx.slot.again('surface.layers')) {
      const body = document.createElement('div');
      const paint = (this.paint = this.makePaint(body));
      const head = document.createElement('div');
      head.className = 'layers-slot-head';
      this.paintHead = new PaintHeader(paint.headerDeps());
      head.append(...this.paintHead.elements);
      this.inSlot('surface.layers', [head, body], () => this.dropPaint());
    }
    return this.paint!;
  }

  /** The sheet forms on show, in the same way. */
  openForms(): SheetForms {
    if (this.panels) this.panels.open('forms');
    else if (!this.ctx.slot.again('surface.sheets')) this.slotForms(this.forms ?? new SheetForms(this.sheetsDeps, document.createElement('div')));
    return this.forms!;
  }

  private slotForms(forms: SheetForms): void {
    this.inSlot('surface.sheets', [forms.element], () => this.dropForms(), () => {
      // Esc in the view, as pressed to clear marks: what was typed isn't thrown away with it.
      if (!forms.touched) return false;
      this.ctx.status(TEXT.surface.sheets.notApplied, 'note');
      return true;
    });
    this.forms = forms;
    forms.closed = () => this.ctx.slot.close('surface.sheets');
  }

  /** Opens `id` in the slot over the design's textures; `drop` ends what it shows, unless the tab has taken it over by then; `back` is its Esc. */
  private inSlot(id: 'surface.layers' | 'surface.sheets', body: readonly HTMLElement[], drop: () => void, back: () => boolean = () => false): void {
    const select = this.textureSelect();
    const element = document.createElement('div');
    element.className = 'surface-slot';
    const done = document.createElement('button');
    done.type = 'button';
    done.className = 'surface-slot-done';
    done.textContent = TEXT.surface.uv.unwrap.close;
    done.addEventListener('click', () => this.ctx.slot.close(id));
    element.append(select.element, ...body, done);
    this.ctx.slot.open(id, {
      element,
      back,
      dispose: () => {
        this.dropSelect(select);
        if (!this.moving) drop();
      },
    });
  }

  private dropPaint(): void {
    const { paint } = this;
    if (!paint) return;
    this.paint = null;
    this.paintHead = null;
    paint.dispose();
    this.tail = paint.panel.settled();
  }

  /** The sheet forms go; one with changes that aren't applied is kept out of sight, for the next time they are asked for. */
  private dropForms(): void {
    if (this.forms?.touched) {
      this.forms.element.remove();
      return this.ctx.status(TEXT.surface.sheets.kept, 'note');
    }
    this.forms?.dispose();
    this.forms = null;
  }

  /** What the slot shows of Surface's goes into the tab's column, as it stands, with what is typed in it. */
  private takeFromSlot(panels: SurfacePanels): void {
    const { slot } = this.ctx;
    const id = slot.now?.id;
    if (id !== 'surface.layers' && id !== 'surface.sheets') return;
    if (this.forms) this.forms.closed = null;
    (id === 'surface.layers' ? panels.layers : panels.forms).append(id === 'surface.layers' ? this.paint!.panel.element : this.forms!.element);
    this.moving = true;
    try {
      slot.close(id);
    } finally {
      this.moving = false;
    }
    this.paintHead = null;
    panels.open(id === 'surface.layers' ? 'layers' : 'forms');
  }

  // ---------------------------------------------------------------- the tab

  /** The tab comes: what its panels hold is put in them, and the view's clicks on faces are Surface's. */
  show(panels: SurfacePanels): void {
    const { ctx } = this;
    const view = ctx.view;
    this.takeFromSlot(panels);
    this.panels = panels;
    for (const x of this.selects) x.show(false);
    const pressed = (e: Event): void => void (this.ctrlAtPress = ctrlHeld(e as PointerEvent));
    view.element.addEventListener('pointerdown', pressed, { capture: true });
    view.edit.facePick = this.pick.hook();
    // Surface's Faces level picks faces: entering it here (edit mode opening, or found open when the tab shows) takes
    // faces mode once; a mode the user picks after that (edges for seams, say) stays, and so does an open tool's pick.
    let levelWas = false;
    const facesMode = (): void => {
      const on = view.edit.on;
      if (on && !levelWas && !ctx.slot.now && view.edit.selection && view.edit.selection.mode !== 'faces') view.edit.setMode('faces');
      levelWas = on;
    };
    facesMode();
    this.paint ??= this.makePaint(panels.layers);
    if (!this.forms) this.forms = new SheetForms(this.sheetsDeps, panels.forms);
    else if (this.forms.element.parentElement !== panels.forms) {
      // Kept with what was typed in it, when another tool took its place.
      panels.forms.append(this.forms.element);
      this.forms.closed = null;
      panels.open('forms');
    }
    this.displays = this.makeDisplays();
    this.offs = [view.edit.onChange(facesMode), () => view.element.removeEventListener('pointerdown', pressed, { capture: true })];
  }

  /**
   * The tab goes: what it held of the view is given back. The UV editor closes with it, as the next tab's view needs the room, and
   * a sheet form that is open goes along in the slot; where another tool is there, what was changed in it is kept for the next time.
   */
  hide(): void {
    if (!this.panels) return;
    const { ctx } = this;
    for (const off of this.offs) off();
    this.offs = [];
    this.closeMenus();
    this.displays?.dispose();
    this.displays = null;
    this.showEditor(false);
    this.panels = null;
    // Edit mode works on its one part again.
    ctx.view.edit.facePick = null;
    this.pick.leave();
    this.dropPaint();
    const { forms } = this;
    if (forms?.formOpen && !ctx.slot.now) this.slotForms(forms);
    else this.dropForms();
    this.chosen = null;
    this.ship.changed();
  }

  private closeMenus(): void {
    this.selectMenu.close();
    this.unwrap.close();
    this.packMenu.closePanel();
    this.seams.close();
  }

  private makePaint(body: HTMLElement): PaintScreen {
    const { ctx } = this;
    const view = ctx.view;
    return new PaintScreen({
      host: () => ctx.session.host,
      session: ctx.session,
      body,
      status: ctx.status,
      chosen: () => this.texture.now,
      choose: (id) => this.choose(id),
      onChosen: (fn) => this.texture.onChange(fn),
      sources: () => this.sources(),
      units: () => ctx.units(),
      onUnits: (fn) => view.onUnits(fn),
      pickedFaces: () => this.faces(),
      openRecipe: (texture, layer) => this.openForms().openLayer(texture, layer),
      redraw: () => {
        view.scene.texturesArrived();
        view.viewport.invalidate();
      },
      afterDraw: (run) => {
        const off = view.viewport.onAfterRender(() => (off(), run()));
        view.viewport.invalidate();
      },
      ...pageShown(view.viewport),
      refreshHeader: () => {
        this.panels?.headerChanged();
        this.paintHead?.refresh();
      },
      rowsChanged: () => this.panels?.rowsChanged(),
      ask: (message, buttons) => window.drydock.ask({ message, buttons, cancelId: buttons.length - 1 }),
      pick: () => window.drydock.pickReferenceImage(),
      save: (name, png) => window.drydock.saveImage(name, png),
      keymap: () => ctx.keymap(),
    });
  }

  /** The view's UV displays from the header's toggles (view/uv-displays.ts): on the picked faces, view only. */
  private makeDisplays(): UvDisplays {
    const { ctx } = this;
    const view = ctx.view;
    return new UvDisplays({
      overlays: () => view.scene.overlays,
      invalidate: () => view.viewport.invalidate(),
      host: () => ctx.session.host,
      faces: () => this.faces(),
      ask: (items) => ctx.session.host.uvDisplay(items),
      changed: () => this.panels?.headerChanged(),
      // The line about the work goes when it ends, but only while the bar still shows it: a message said since stays.
      say: (text, kind) => {
        if (text === null || kind) {
          if (this.working) ctx.status.swap?.(this.working, '');
          this.working = '';
        }
        if (text !== null) {
          if (!kind) this.working = text;
          ctx.status(text, kind ?? 'plain');
        }
      },
    });
  }

  // ---------------------------------------------------------------- what follows the pick and the design

  /** The faces to work on are others, or the design under them is: once for the changes of one action (holdRefreshes). */
  facesChanged(): void {
    refreshOnce(this, () => {
      this.panels?.facesChanged();
      this.displays?.refresh();
      this.forms?.redraw();
      this.ship.changed();
    });
  }

  private pickChanged(): void {
    if (!this.choosing) {
      this.chosen = null;
      this.tellPicked();
    }
    this.facesChanged();
  }

  /** The texture picked is still in the design's list, or goes. */
  private textureListed(): void {
    if (!this.texture.held) return;
    const list = listOf(this.ctx.session.host);
    if (list) this.texture.listed((id) => list.textures.some((x) => x.id === id));
  }

  private stepped(): void {
    this.textureListed();
    // Before all that draws from it.
    this.open.stepped();
    for (const x of this.selects) x.refresh();
    this.panels?.stepped();
    this.facesChanged();
    this.paint?.hostChanged();
    this.forms?.refresh();
  }

  /**
   * Another design opened in the window. Texture ids (tex-N) and part ids mean other things in it, so everything held by id goes
   * here, in one place: the menus and option panels, a projection being placed, the faces picked on other parts, the
   * layers and the forms. (The UV editor, open or not, drops its own; the tab's panels theirs.)
   */
  private designChanged(): void {
    this.chosen = null;
    this.selectMenu.close();
    this.seams.close();
    this.unwrap.forget();
    this.packMenu.forget();
    this.gizmo.cancel();
    this.pick.forget();
    this.texture.opened();
    this.panels?.designChanged();
    this.paint?.designChanged();
    this.forms?.designChanged();
    this.panels?.designShown();
    this.textureListed();
    this.open.stepped();
    for (const x of this.selects) x.refresh();
    this.facesChanged();
  }
}

let made: SurfaceTools | null = null;

/** The page's one working half: made as the page starts, or on the first call. */
export function surfaceTools(ctx: WorkspaceContext): SurfaceTools {
  if (made?.ctx !== ctx) made = new SurfaceTools(ctx);
  return made;
}

onPageStart((ctx) => void surfaceTools(ctx));
takeKeys({
  key: (e) => made?.key(e) ?? false,
  keyUp: (e) => made?.keyUp(e),
  busy: () => made?.busy ?? false,
  beforeUndo: () => made?.settled() ?? Promise.resolve(),
});

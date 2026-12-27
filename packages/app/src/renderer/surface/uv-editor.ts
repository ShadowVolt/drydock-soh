// SPDX-License-Identifier: MIT
// The UV editor, the pane beside the 3D view: the open texture's picture with what its faces, its strips and the user's hand
// do on it. It has three stages (`stage`) on one canvas, so that the picture keeps its place from one to the other.
//
// Looking, with nothing picked: the strips of a trim sheet stand beside the picture as rows that say what each is used for on the
// ship, and pointing at one lights its faces (surface/pane, open-texture.ts). Nothing here changes the selection then. Editing,
// with faces picked: those of them that show the texture lie on it, and the rows have Map. Edit Strips: the strips' own edges
// have handles (sheets/trim-picture.ts).
//
// While one edits: the picked faces of any number of parts over their texture (Surface B Task 4, design 2026-12-14 §4.1). The
// Options menu names the layer (Base: the faces' UVs over their slot's image; Effects: their effect UVs over the effect's
// frame, the one the view shows now, pre-flight ruling R10); a click picks corners, edges or islands. The line under the pane
// counts the picked faces and gives their density, stretch, unused share and memory (the worker's uvIslands answer, R22).
//
// Port of the game's Texture Wrapper conventions (OpenShoresMain@1c4a45c src/lib/designer/core/audesignertexturewrap.cpp):
// the keys Esc, A, G, R, S, X and Y (:91-134), the Base and Effects layers (:411-470), the eight tiles round the
// texture with Repeat on (:487-506), only the picked faces of picked parts (:508-575), and the corner pick within 4 px
// (:718-800). Choosing an effect on Effects sets it on the picked faces at once, as the Wrapper's effect combo does
// (:2088-2095). Moves slide the picked corners over a fixed image (Q3), as the game's moves do
// (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:5652-5700).
//
// It shows only the picked faces on the open texture, over that texture's image (a sheet piece: its rect), and every action acts
// on those faces alone. The line counts the others by their textures, whose names open them. With Sync on, 3D picks of faces on
// other textures stay picked in the view.
//
// Sync is off by default, as Blender's: the 3D pick decides which faces show, and a pick here is the editor's own. With
// it on, every face of the parts shows, and a pick here picks its faces in the view and the other way round.
//
// Prior art: Blender's UV editor (Sync Selection, sticky picks, L for linked, Live Unwrap); the pitfalls the plan names
// are kept off: keys over the editor never reach the view's mode keys, a drag edits once, and an Effects edit never
// goes through the Base layer's path.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { actionFor, ctrlHeld, type ActionId } from '../../shared/keys';
import { WaitingPress } from '../mouse-map';
import { TEXT } from '../../shared/text';
import { leavesKeys } from '../pressed-control';
import { grouped } from '../status-budget';
import { bareMessage, commitEditsOrReport, type WorkspaceContext } from '../workspaces';
import { FloatingMenu } from '../view/floating-menu';
import { largestTexture, libraryDataTexture } from '../view/library-textures';
import { UvHover } from '../view/uv-hover';
import { onSheetDrawn, sheetOverride } from '../view/sheet-override';
import { countWhole, type SurfaceFacePick } from './face-pick';
import type { Looked, OpenTexture } from './open-texture';
import type { SheetsDeps } from './sheets/form';
import { systemOf } from './finish-panel';
import { linkedCorners, linkedEdits } from './linked-paint';
import { LIBRARY_FULL_PX, sourcesById } from './palette-panel';
import { paletteRow, slotPicture } from './palette-pictures';
import { pickedFaces } from './picked-faces';
import { UvCanvas, type CanvasRenderer, type UvBackground } from './uv-canvas';
import {
  CornerGrid, cornerKey, cornerOf, cornerRefs, cornersAt, cornersInBox, cornersOfFaces, viewFacesIn, facesPicked, facesUnder, islandCorners, islandIndex, islandOf, pickWith, pinnedCorners, uvViewOf,
  type CornerKey, type ShownFace, type UvView,
} from './uv-pick';
import { isClick } from '../view/navigation';
import { candidatesAt, FaceCycle } from './uv-cycle';
import { listenPointer, type UvPress } from './uv-pointer';
import { folded } from './pane/folded';
import { optionChoices, PaneHead, type HeadWords } from './pane/pane-head';
import { paneRows, PIECES, stripLayout, TOP_PX, WIDE_PX, type PaneRow, type StripLayout } from './pane/strip-layout';
import { lookOf, placeLabel, StripRows } from './pane/strip-rows';
import { StripShapes } from './pane/strip-shapes';
import { placesOf, stripsOn, stripSheets, wasMapped } from './sheets/strips';
import { TrimPicture, whyNoTrim } from './sheets/trim-picture';
import { facesAt, litEdges, placeAt } from './use-faces';
import { areaWords, holdsWords, textureWords } from './use-words';
import { letGo, liveUnwrapEdit, previewEdit, transformEdit, UvTransformRun, type UvMove } from './uv-transform';
import { refreshOnce } from './refresh-hold';
import { layoutWhy } from './paint/uv-layout';
import { noAnswer } from '../core-log';

type Px = readonly [number, number];
export type UvMode = 'corners' | 'edges' | 'islands';
/**
 * What the pane is for now. `looking`: nothing is picked, and it shows what the open texture's strips are used for. `editing`: faces are
 * picked, or Sync is on with a part open in edit mode, and they are laid on it. `strips`: the strips themselves are edited.
 */
export type Stage = 'looking' | 'editing' | 'strips';

/** What the editor draws with and reads besides the window: stand-ins for tests. */
export interface UvEditorOptions {
  /** The open texture, which it shows and lights. */
  open: OpenTexture;
  /** What laying faces on strips and editing them ask of the page. */
  sheets: SheetsDeps;
  /** The faces picked, those of the Select menu among them; read from the view when left out. */
  faces?: () => api.UvSelection[];
  /** Whether a key press is the view's Delete, which removes a strip while they are edited. */
  deletes?: (e: KeyboardEvent) => boolean;
  renderer?: () => CanvasRenderer;
  schedule?: (fn: () => void) => void;
  /** The 3D view's outline of the island under the pointer; made over the view's overlays when left out. */
  hover?: Pick<UvHover, 'show' | 'dispose'>;
  /** The texture of palette slot `slot` (its stored PNG `png`); null while it decodes or where it can't. */
  image?: (slot: number, png: Uint8Array) => THREE.Texture | null;
  /** The source PNGs read from the textures folder (bridge.textureSources), for an edit keeping the look. */
  readSources?(files: readonly string[]): Promise<Record<string, Uint8Array>>;
  /** The id of the palette's picked texture row, or null (PalettePanel.chosen). */
  chosen?: () => string | null;
  /** Calls `fn` whenever the picked row changes; returns the call that stops it (PalettePanel.onChosenChange). */
  onChosen?: (fn: () => void) => () => void;
  /** Picks the texture the editor shows, first in its second row, where the texture list isn't on show. */
  picker?: HTMLElement;
  /** What the second row's Unwrap, Seams and Pack Islands do, each with the place under its button, in pixels of the editor. Left out, the row has no commands. */
  commands?: { unwrap(at: Px): void; seams(at: Px): void; pack(at: Px): void };
  /** Save UV Layout as Image (Surface C Task 18B): saves the picked texture's layout, with its picture under the lines or not. Left out, no Layout menu. */
  saveLayout?: (picture: boolean) => void;
}

/**
 * The one line of core's notes for a live preview's status: that the picture now repeats past its edge (in the app's words), or
 * that the island was stopped at the edge, scaled about its pin, or given texels of its own. Empty when core said none.
 */
export function liveNote(notes: readonly string[]): string {
  return notes.some((x) => /now repeats past its edge/.test(x)) ? TEXT.surface.uv.repeatsPastEdge : notes.find((x) => /stopped at the edge|about its pin|texels of their own/.test(x)) ?? '';
}

/** The Lines switch: the window's, so it stays as it is when the editor closes and opens. Not saved. */
let linesShown = true;

/**
 * What the user chose for Repeat, per kind of texture: the window's, so it holds across rows and when the editor closes
 * and opens, and is not saved. A kind with no choice starts on for a Surface (a texture that repeats) and off for a Picture.
 * A trim sheet beside its rows repeats along its strips while faces are laid.
 */
const repeatChoice: { surface?: boolean; picture?: boolean; sheet?: boolean } = {};

/** The Strips and Faces switches, the window's in the same way. Faces starts on for a picture, whose faces are all there is to see on it, and off over strips and on a texture of the game. */
const paneChoice: { strips: boolean; faces: { sheet?: boolean; picture?: boolean; game?: boolean } } = { strips: true, faces: {} };

/** Forgets the Repeat, Strips and Faces choices, as a new window would (for the tests). */
export function forgetRepeatChoices(): void {
  for (const k of ['surface', 'picture', 'sheet'] as const) delete repeatChoice[k];
  paneChoice.strips = true;
  paneChoice.faces = {};
}

/** The editor the window shows now, for the test hooks (window.drydockTest.uvEditor). */
let shownEditor: UvEditor | null = null;
export function currentUvEditor(): UvEditor | null {
  return shownEditor;
}

/** A stable name for a corner across rebuilds of the view: part, state, face and corner. */
const stableOf = (v: UvView, k: CornerKey): string => {
  const [f, c] = cornerOf(k);
  const sf = v.faces[f]!;
  return `${sf.part}/${sf.state ?? ''}/${sf.face}/${c}`;
};

/** Whether move `t` carries a corner at `uv`: any move, or a turn or scale whose pivot isn't that corner. */
export function movesCorner(t: UvMove, uv: readonly [number, number]): boolean {
  if (t.mode === 'move') return !!t.offset && (t.offset[0] !== 0 || t.offset[1] !== 0);
  const off = Math.abs(uv[0] - t.pivot[0]) > 1e-9 || Math.abs(uv[1] - t.pivot[1]) > 1e-9;
  if (t.mode === 'rotate') return off && !!t.rotateDeg;
  return off && !!t.scale && (t.scale[0] !== 1 || t.scale[1] !== 1);
}

/** The faces of the islands holding `keys` (each island once), as selections: a live unwrap's faces (review N2). */
export function islandsOf(v: UvView, islands: readonly api.Island[], keys: readonly CornerKey[]): api.UvSelection[] {
  const by = new Map<string, { part: number; state?: number; faces: Set<number> }>();
  for (const k of keys) {
    const f = cornerOf(k)[0];
    const sf = v.faces[f]!;
    const isl = islandOf(v, islands, f);
    const key = `${sf.part}/${sf.state ?? ''}`;
    const e = by.get(key) ?? by.set(key, { part: sf.part, ...(sf.state === undefined ? {} : { state: sf.state }), faces: new Set<number>() }).get(key)!;
    for (const i of isl ? isl.faces : [sf.face]) e.faces.add(i);
  }
  return [...by.values()].map((e) => ({ part: e.part, ...(e.state === undefined ? {} : { state: e.state }), faces: [...e.faces].sort((a, b) => a - b) }));
}

/** The figures of `islands`: mean density, mean stretch, the share of their area stretched evenly, and the worst island. */
export interface Figures {
  pxPerFt: number | null;
  stretch: number;
  /** The share (0 to 1) of the islands' area whose mean stretch is within core's FLAT_MEAN_STRETCH (the mean the Unwrap gate accepts); null with no area. */
  evenShare: number | null;
  /** The island with the highest mean stretch, or null with none. */
  worst: { id: string; stretch: number } | null;
}

/** Area-weighted means of the islands' figures (px per foot over the islands that have one). */
export function islandFigures(islands: readonly api.Island[]): Figures {
  let a = 0, px = 0, pa = 0, st = 0, even = 0;
  let worst: Figures['worst'] = null;
  for (const i of islands) {
    a += i.areaFt2;
    st += i.stretch * i.areaFt2;
    if (i.stretch <= api.FLAT_MEAN_STRETCH) even += i.areaFt2;
    if (!worst || i.stretch > worst.stretch) worst = { id: i.id, stretch: i.stretch };
    if (i.pxPerFt !== null) {
      px += i.pxPerFt * i.areaFt2;
      pa += i.areaFt2;
    }
  }
  return { pxPerFt: pa > 0 ? px / pa : null, stretch: a > 0 ? st / a : 0, evenShare: a > 0 ? even / a : null, worst };
}

/** The figures line's words (TEXT.surface.uv.figures); `flat` counts the faces with no UV area, left out of the others. */
export function figuresText(f: Figures & { waste: number | null; bytes: number; flat?: number }): string {
  const u = TEXT.surface.uv;
  const even = f.evenShare === null || !f.worst ? u.noStretch : u.stretch((f.evenShare * 100).toFixed(0), f.worst.id, f.worst.stretch.toFixed(2));
  const line = u.figures(f.pxPerFt === null ? u.noDensity : u.density(f.pxPerFt.toFixed(1)), even, f.waste === null ? u.noWaste : u.waste((f.waste * 100).toFixed(1)), grouped(f.bytes));
  return f.flat ? `${line} · ${u.oneTexel(f.flat)}` : line;
}

/** Whether two sets hold the same strings. */
function sameSet(a: ReadonlySet<string>, b: ReadonlySet<string>): boolean {
  if (a.size !== b.size) return false;
  for (const x of a) if (!b.has(x)) return false;
  return true;
}

/** Whether a face has a triangle with UV area: a face mapped to one texel (a flat color) has none. */
function hasUvArea(uvs: readonly (readonly [number, number])[]): boolean {
  for (let i = 0; i + 2 < uvs.length; i += 3) {
    const [a, b, c] = [uvs[i]!, uvs[i + 1]!, uvs[i + 2]!];
    if (Math.abs((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) > 1e-12) return true;
  }
  return false;
}

/** A face's name across rebuilds: part, state and index. */
const faceKey = (sf: { part: number; state?: number | undefined; face: number }): string => `${sf.part}/${sf.state ?? ''}/${sf.face}`;

/** `faces` as selections, one per part and state, their faces in the order given. */
function selOf(faces: readonly { part: number; state?: number | undefined; face: number }[]): api.UvSelection[] {
  const by = new Map<string, { part: number; state?: number; faces: number[] }>();
  for (const sf of faces) {
    const k = `${sf.part}/${sf.state ?? ''}`;
    const e = by.get(k) ?? by.set(k, { part: sf.part, ...(sf.state === undefined ? {} : { state: sf.state }), faces: [] }).get(k)!;
    e.faces.push(sf.face);
  }
  return [...by.values()];
}

const NONE: ReadonlySet<string> = new Set();
/** The line under the pane names this many other textures of the picked faces, and counts the rest together. */
const NAMED_TEXTURES = 3;
/** A picture this many times as high as wide is taken for a trim sheet until the core has said what it is, so that it doesn't move when it has. */
const TALL_SHEET = 3;
/** The window's keys that the editor has for itself. */
const OWN_KEYS: ReadonlySet<ActionId> = new Set<ActionId>(['transform.move', 'transform.rotate', 'transform.scale', 'view.frameAll', 'view.frameSelected', 'select.all', 'select.none', 'select.box']);

/** The texture of the list that a face shows, or null: the one its slot is, or on a shared sheet the piece its middle lies on. */
function textureUnder(list: readonly api.SurfaceTexture[], sf: ShownFace, size: readonly [number, number] | null): string | null {
  const on = list.filter((t) => t.place?.slot === sf.slot);
  const whole = on.find((t) => !t.place!.rect);
  if (whole || !on.length || !size) return whole?.id ?? null;
  const n = Math.max(1, sf.uvs.length);
  const u = sf.uvs.reduce((a, x) => a + x[0], 0) / n * size[0];
  const v = (1 - sf.uvs.reduce((a, x) => a + x[1], 0) / n) * size[1];
  return on.find((t) => ((r) => u >= r[0] && u <= r[0] + r[2] && v >= r[1] && v <= r[1] + r[3])(t.place!.rect!))?.id ?? null;
}

/** The texture the editor makes for a picture: repeating both ways, as the game's slot images do, and mipmapped, so a far zoom out doesn't shimmer. */
export function imageTexture(): THREE.Texture {
  const t = new THREE.Texture();
  t.wrapS = t.wrapT = THREE.RepeatWrapping;
  t.colorSpace = THREE.SRGBColorSpace;
  t.generateMipmaps = true;
  t.minFilter = THREE.LinearMipmapLinearFilter;
  return t;
}

/** A texture from a stored PNG, decoded by the page (createImageBitmap); none where it can't decode. */
function defaultImage(): (slot: number, png: Uint8Array) => THREE.Texture | null {
  const made = new WeakMap<Uint8Array, THREE.Texture | null>();
  return (_slot, png) => {
    if (made.has(png)) return made.get(png)!;
    if (typeof createImageBitmap !== 'function' || typeof Blob === 'undefined') return null;
    const t = imageTexture();
    made.set(png, null);
    void createImageBitmap(new Blob([png as BlobPart], { type: 'image/png' }), { imageOrientation: 'flipY' }).then(
      (img) => {
        t.image = img;
        t.flipY = false;
        t.needsUpdate = true;
        made.set(png, t);
        arrived.forEach((fn) => fn());
      },
      () => undefined,
    );
    return null;
  };
}
/** Told when a page-decoded picture lands. */
const arrived = new Set<() => void>();

export class UvEditor {
  private layerNow: api.UvLayer = 'base';
  private modeNow: UvMode = 'corners';
  private syncNow = false;
  /** Same in all states: each edit copied to the other states whose face matches (allStates). */
  sameInAllStates = false;
  private viewNow: UvView = { layer: 'base', faces: [], sel: [] };
  private grid = new CornerGrid(this.viewNow);
  /** The picked corners, by stableOf, so a rebuild of the view keeps them. */
  private picks = new Set<string>();
  private islandsNow: api.Island[] = [];
  /** Each shown face's island (islandIndex), for the view and the islands it was made from. */
  private indexNow: { view: UvView; islands: readonly api.Island[]; of: Int32Array } | null = null;
  /** What the figures line says first about the pointer's place (the faces under it, or where the last click is among them); null with it off every face. */
  private underNote: string | null = null;
  /** The run of clicks through the faces stacked at one place, and the faces shown that it was made over. */
  private readonly cycle = new FaceCycle();
  /** True while `underNote` is the click-run's own line (it says "2 of 5 here" itself). */
  private underRun = false;
  /**
   * While the pick is one thing of several lying at its spot ("2 of 5 here"): the line keeps saying so, whether the
   * pointer is over the editor or not and while a move runs, until the pick changes. `keys` is the pick it is true of.
   */
  private pickNote: { text: string; keys: ReadonlySet<string>; uv: [number, number]; mode: UvMode } | null = null;
  /** The last two clicks (what was picked before each, and where), so a double click can undo its second click. */
  private clicks: { before: ReadonlySet<string>; at: Px }[] = [];
  private faceSig = '';
  private answer: { waste: number | null; bytes: number } = { waste: null, bytes: 0 };
  /** The faces the picked row's texture holds, by faceKey, for the design mark and row it was made for. */
  private texCache: { key: string; faces: Set<string> } | null = null;
  /** The 3D-picked faces on other textures (T1): counted under the pane, kept picked in the view by Sync. */
  private hiddenSel: api.UvSelection[] = [];
  /** How many picked faces show the open texture, and how many each other one, null for none. */
  private tally: { readonly mine: number; readonly others: ReadonlyMap<string | null, number> } = { mine: 0, others: new Map() };
  /** Faces shown that have no UV area (left out of the figures). */
  private flatCount = 0;
  /** The faces the worker is asked about: the shown ones with UV area. */
  private askSel: api.UvSelection[] = [];
  /** The row the view was last framed for, and whether the canvas has had its first real size. */
  private frameFor: string | null | undefined = undefined;
  private sized = false;
  private asked = 0;
  private readonly canvas: UvCanvas;
  /** The two rows over the picture. */
  private readonly head: PaneHead;
  private readonly area: HTMLElement;
  private readonly shapes: StripShapes;
  private readonly list: StripRows;
  /** Under the pane: what is picked, in words and buttons, and the figures. */
  private readonly counts: HTMLElement;
  private readonly line: HTMLElement;
  private readonly box: HTMLElement;
  /** Faces are picked, or Sync shows an open part: they are laid, and the pane isn't for looking. */
  private picking = false;
  /** The faces picked, as they were when the view was built. */
  private pickedSel: api.UvSelection[] = [];
  /** Edit Strips, while it is on, and whether the rows stand beside the picture meanwhile: it stays as it was when it began. */
  private trim: TrimPicture | null = null;
  private trimBeside = false;
  /** Where the picture and its rows stand; null while the picture has the pane to itself. */
  private layoutAt: StripLayout | null = null;
  private rowsAt: readonly PaneRow[] = [];
  /** The size the rows' places are counted in. */
  private sizeAt: readonly [number, number] = [1, 1];
  /** The strips and pieces that hold picked faces. */
  private used: ReadonlySet<string> = NONE;
  private usedFor: readonly unknown[] = [];
  /** The whole sheet that stands in the picture's place: the one the picked faces begin on, and the faces it was chosen for. */
  private tile: readonly [number, number] = [0, 0];
  private tiledFor = '';
  /** The texture and the way it was last put in the pane. */
  private placedAs = '';
  /** What is lit is this pane's doing, so it is this pane's to put out. */
  private pointing = false;
  /** The pointer is over the rows, which light by themselves. */
  private overRows = false;
  /** The view the shapes were drawn for (UvCanvas.viewSig). */
  private shapedFor = '';
  /** What the second row last spoke of as kept lit. */
  private heldSaid: Looked | null = null;
  /** The outlines of the lit faces, for the faces they were made of. */
  private outline: { readonly of: Uint8Array; readonly lines: Float32Array } | null = null;
  /** The answer whose faces are drawn faintly over the picture; null for none. */
  private traced: api.TrimUse | null = null;
  private listed: { readonly design: api.Design; readonly companion: api.Companion; readonly textures: readonly api.SurfaceTexture[] } | null = null;
  private readonly menu = new FloatingMenu();
  private readonly hover: Pick<UvHover, 'show' | 'dispose'>;
  private readonly image: (slot: number, png: Uint8Array) => THREE.Texture | null;
  private readonly offs: (() => void)[] = [];
  private run: UvTransformRun | null = null;
  /** The preview's faces while a run shows one; null shows the design's. */
  private previewView: UvView | null = null;
  private press: UvPress | null = null;
  /** A press that pans, or may still be a click (the Pan button's), and the button that began it. */
  private drag: WaitingPress<{ shiftKey: boolean; ctrlKey: boolean; metaKey: boolean }> | null = null;
  private dragButton = 0;
  private spaceNow = false;
  private spaceCode = 'Space';
  private panToolNow = false;
  /** The pointer is over the editor, its header too (`over` is the canvas only). */
  private inside = false;
  private boxArmed = false;
  private over = false;
  private last: Px = [0, 0];
  /** The 2D pick is being put into the 3D one (sync): its change isn't read back. */
  private syncing = false;
  private framed = false;
  private libraryAsked = new Map<number, THREE.Texture | null>();
  private disposed = false;

  constructor(private readonly ctx: WorkspaceContext, readonly element: HTMLElement, private readonly pick: SurfaceFacePick, private readonly o: UvEditorOptions) {
    element.classList.add('uv-editor');
    element.id = 'uv-editor';
    const make = (cls: string): HTMLElement => Object.assign(document.createElement('div'), { className: cls });
    const area = (this.area = make('uv-area'));
    this.box = make('uv-box');
    this.box.hidden = true;
    this.counts = make('uv-picks');
    this.line = make('uv-figures');
    const foot = make('uv-foot');
    foot.append(this.counts, this.line);
    this.head = new PaneHead(ctx, this, o);
    element.append(this.head.first, this.head.second, area, foot);
    this.canvas = new UvCanvas(area, { ...(o.renderer ? { renderer: o.renderer } : {}), ...(o.schedule ? { schedule: o.schedule } : {}), drawn: () => this.drawnNow() });
    this.canvas.lines = linesShown;
    this.shapes = new StripShapes(area);
    this.list = new StripRows({
      sheets: o.sheets,
      open: o.open,
      point: (l) => this.pointAt(l),
      scrolled: () => this.overlay(),
      changed: () => this.relay(),
      strips: () => this.trim,
    });
    this.list.element.hidden = true;
    this.list.element.addEventListener('pointerenter', () => {
      this.overRows = true;
      this.clearHover();
    });
    this.list.element.addEventListener('pointerleave', () => {
      this.overRows = false;
      this.pointAt(null);
    });
    area.append(this.list.element, this.box);
    this.hover = o.hover ?? new UvHover({ group: ctx.view.scene.overlays, invalidate: () => ctx.view.viewport.invalidate() });
    this.image = o.image ?? defaultImage();
    this.listen(area);
    const r = area.getBoundingClientRect();
    this.canvas.resize(r.width || 300, r.height || 300);
    this.sized = r.width > 0 && r.height > 0;
    if (typeof ResizeObserver !== 'undefined') {
      const ro = new ResizeObserver(() => {
        const b = area.getBoundingClientRect();
        this.resized(b.width, b.height);
      });
      ro.observe(area);
      this.offs.push(() => ro.disconnect());
    }
    // What shows follows the pick, the design and the effects' frame.
    let host = ctx.session.host;
    let offHost = host.onChange(() => this.refresh());
    this.offs.push(
      () => offHost(),
      ctx.session.onState(() => {
        if (ctx.session.host === host) return;
        offHost();
        host = ctx.session.host;
        offHost = host.onChange(() => this.refresh());
        // A move under way and an open menu were for the other design's faces.
        this.run?.cancel();
        this.menu.close();
        this.picks.clear();
        this.refresh();
      }),
      pick.onChange(() => this.refresh()),
      o.onChosen?.(() => this.refresh()) ?? (() => undefined),
      // The core answered for the open texture, or something else on it is lit. Another texture comes by `onChosen`.
      o.open.onChange((what) => {
        if (what === 'use' && !this.run) {
          this.relay();
          this.hoverAgain();
        } else if (what === 'lit') this.relight();
      }),
      ctx.selection.onChange(() => this.refresh()),
      ctx.view.edit.onChange(() => this.refresh()),
      ctx.view.onDraw?.(() => this.frameTick()) ?? (() => undefined),
    );
    const redraw = (): void => this.background();
    arrived.add(redraw);
    this.offs.push(() => arrived.delete(redraw), onSheetDrawn(redraw));
    shownEditor = this;
    this.refresh();
  }

  // ---------------------------------------------------------------- the stages

  get stage(): Stage {
    return this.trim ? 'strips' : this.picking ? 'editing' : 'looking';
  }

  /** Edit Strips on the open texture's picture, begun or ended; the stage after it is the one the pick gives. */
  editStrips(on: boolean): void {
    if (!on) return this.endStrips();
    const id = this.row();
    if (this.trim && this.trim.texture === id) return;
    const why = whyNoTrim(this.ctx.session.host, id);
    if (id === null || why !== null) return this.ctx.status(why ?? TEXT.surface.sheets.picture.pickTexture, 'note');
    this.dropStrips();
    this.run?.cancel();
    this.cancelGesture();
    this.menu.close();
    this.clearHover();
    this.pointAt(null);
    this.layerNow = 'base';
    this.trimBeside = this.layoutAt !== null;
    const { ctx } = this;
    const trim = new TrimPicture({
      ...this.o.sheets,
      found: () => (this.sheet?.from === 'faces' ? this.sheet : null),
      keymap: () => ctx.keymap(),
      emulate: () => ctx.emulate(),
      deletes: (e) => this.o.deletes?.(e) ?? false,
      hand: () => this.spaceNow || this.panToolNow,
      refit: () => this.frameAll(),
      changed: () => {
        if (this.trim) this.relay();
      },
      close: () => this.endStrips(),
    }, id, this.canvas, this.area);
    this.trim = trim;
    this.refresh();
    trim.start();
  }

  /** Takes Edit Strips off the pane, which isn't drawn anew yet. */
  private dropStrips(): void {
    this.trim?.dispose();
    this.trim = null;
  }

  private endStrips(): void {
    const { trim } = this;
    if (!trim) return;
    this.dropStrips();
    this.refresh();
    // Where to go on: the rows have Map while faces are picked.
    const h = this.ctx.session.host;
    if (trim.texture === this.row() && stripsOn(h, trim.texture) && !wasMapped(h, trim.texture)) this.ctx.status(TEXT.surface.sheets.picture.next, 'note');
  }

  /** The core's answer for the texture shown, null before the first. */
  private get use(): api.TrimUse | null {
    return this.o.open.id === this.row() ? this.o.open.use : null;
  }
  /** The same while it is a trim sheet. */
  private get sheet(): api.TrimUse | null {
    return this.o.open.id === this.row() ? this.o.open.sheet : null;
  }

  // ---------------------------------------------------------------- the settings

  get layer(): api.UvLayer {
    return this.layerNow;
  }
  /** Base or Effects: what the editor lays out, each with its own UVs. */
  set layer(l: api.UvLayer) {
    if (l === this.layerNow) return;
    this.layerNow = l;
    this.picks.clear();
    this.refresh();
  }
  get mode(): UvMode {
    return this.modeNow;
  }
  set mode(m: UvMode) {
    this.modeNow = m;
    this.refreshHead();
  }
  get sync(): boolean {
    return this.syncNow;
  }
  /** Sync on: the 3D pick wins once (what is picked there is picked here), then each follows the other. */
  set sync(on: boolean) {
    if (on === this.syncNow) return;
    this.syncNow = on;
    this.refresh();
  }
  /** The kind of texture shown, which Repeat's choice and start follow: the Effects layer's frames repeat on the faces, so they count as a Surface. */
  private kindNow(): 'surface' | 'picture' | 'sheet' {
    if (this.layerNow === 'effect') return 'surface';
    if (this.layoutAt) return 'sheet';
    const t = this.texture();
    return t && !t.repeats ? 'picture' : 'surface';
  }
  get repeat(): boolean {
    const kind = this.kindNow();
    return repeatChoice[kind] ?? kind !== 'picture';
  }
  set repeat(on: boolean) {
    repeatChoice[this.kindNow()] = on;
    this.background();
    this.refreshHead();
  }
  /** How the picture repeats now: beside its rows along the strips alone, and only while faces are laid. */
  private repeatNow(): boolean | 'along' {
    if (this.trim) return false;
    if (!this.layoutAt) return this.repeat;
    return this.picking && this.repeat ? 'along' : false;
  }

  /** Off gives the picture the whole pane. */
  get strips(): boolean {
    return paneChoice.strips;
  }
  set strips(on: boolean) {
    paneChoice.strips = on;
    this.relay();
    this.hoverAgain();
  }

  /** The faces that show the texture are drawn over it while one looks. */
  get faces(): boolean {
    const kind = this.sheet ? 'sheet' : this.pictureRow().kind === 'image' ? 'picture' : 'game';
    return paneChoice.faces[kind] ?? kind === 'picture';
  }
  set faces(on: boolean) {
    paneChoice.faces[this.sheet ? 'sheet' : this.pictureRow().kind === 'image' ? 'picture' : 'game'] = on;
    this.traceFaces();
    this.overlay();
    this.refreshHead();
  }

  get lines(): boolean {
    return linesShown;
  }
  /** Off hides every line and dot but the pick and the island under the pointer, so the texture shows bare. */
  set lines(on: boolean) {
    linesShown = on;
    this.canvas.lines = on;
    this.refreshHead();
  }

  /** The two rows over the picture, as things are now. */
  private refreshHead(): void {
    const { trim } = this;
    this.heldSaid = this.o.open.held;
    const effect = this.layerNow === 'effect' ? (systemOf(this.effectNow()) ?? 'none') : null;
    this.head.refresh({ ...this.words(), stage: this.stage, effect, sheet: this.sheet !== null, beside: this.layoutAt !== null, edits: trim ? { bar: trim.bar, say: trim.say } : null });
  }

  /** What the rows say of the open texture, and what to do next with it. */
  private words(): HeadWords {
    const t = TEXT.surface.pane.say;
    const row = this.pictureRow();
    // On the other tabs there is no list to click in, and the picker stands before the line.
    if (!row.name) return { name: '', kind: '', say: this.o.picker && !this.o.picker.hidden ? TEXT.surface.uv.pickTexture : TEXT.surface.uv.openOne };
    const { sheet } = this;
    const { held } = this.o.open;
    let say: string = t.picture;
    if (this.use?.faces === 0) say = t.unused;
    else if (sheet && !this.layoutAt) say = t.stripsOff;
    else if (sheet && held) say = held.place === null ? t.heldPieces : t.held(placeLabel(sheet, held.place));
    else if (sheet) say = t.point;
    else if (row.kind !== 'image') say = t.game;
    else if (held && this.use) say = t.heldSpot;
    // A guess that was put away is a picture like any other.
    return { name: row.name, kind: textureWords(this.use?.sheet && !sheet ? null : this.use, row), say };
  }

  /** The open texture as the list has it; undefined for none. */
  private texture(): api.SurfaceTexture | undefined {
    const id = this.row();
    return id ? this.textures().find((x) => x.id === id) : undefined;
  }

  /** The design's texture list, asked of core once a design: a pointer move reads it too. */
  private textures(): readonly api.SurfaceTexture[] {
    const { design, companion } = this.ctx.session.host;
    if (this.listed?.design !== design || this.listed.companion !== companion) this.listed = { design, companion, textures: api.surfaceOf(design, companion).textures };
    return this.listed.textures;
  }

  /** The same as a picture: whose it is, and its size where that is known. The kinds are the palette report's (slots.rs). */
  private pictureRow(): { readonly name: string; readonly kind: 'image' | 'library' | 'material'; readonly size: readonly [number, number] | null; readonly shared: boolean } {
    const t = this.texture();
    if (!t) return { name: '', kind: 'image', size: null, shared: false };
    const slot = t.place ? paletteRow(this.ctx.session.host.design, t.place.slot) : undefined;
    const own = slot ? slot.image !== 0 : !('library' in t.source);
    const rect = t.place?.rect;
    return { name: t.name, kind: 'library' in t.source || (!own && t.place!.slot !== 1) ? 'library' : own ? 'image' : 'material', size: rect ? [rect[2], rect[3]] : own ? (slot?.size ?? null) : null, shared: rect !== undefined };
  }

  /** The Pan button's state: on, a left drag pans and a click in place still picks. */
  get panTool(): boolean {
    return this.panToolNow;
  }
  set panTool(on: boolean) {
    this.panToolNow = on;
    this.panClass();
    this.refreshHead();
  }

  /** Whether Space is held over the editor (a left drag pans). */
  get spaceHeld(): boolean {
    return this.spaceNow;
  }

  /** The grab cursor shows while a left drag would pan. */
  private panClass(): void {
    this.element.classList.toggle('pan-ready', this.spaceNow || this.panToolNow);
  }

  /** A pan, a box or a click waiting on its release is called off: nothing is picked, and nothing is left held. */
  private cancelGesture(): void {
    this.drag = null;
    this.press = null;
    this.box.hidden = true;
    this.element.classList.remove('panning');
  }

  /** Space let go, or the window gone out of focus: the hand tool is put down. */
  private releaseSpace(): void {
    this.spaceNow = false;
    this.panClass();
  }

  /** A key let go (the window's keyup, through the Surface tab): Space ends the hold, wherever the pointer is. */
  keyUp(e: KeyboardEvent): void {
    if (!this.spaceNow || e.code !== this.spaceCode) return;
    // The key's own release would press a focused button.
    e.preventDefault?.();
    this.releaseSpace();
  }

  /** The window lost focus: its key and button releases will never come, so nothing stays held. */
  private lostFocus(): void {
    this.releaseSpace();
    this.cancelGesture();
  }

  // ---------------------------------------------------------------- what it shows

  /** The faces shown now. */
  get view(): UvView {
    return this.viewNow;
  }
  /** The picked corners in the view now. */
  get picked(): Set<CornerKey> {
    return this.cornersOfStable(this.picks);
  }
  /** The corners in the view now that `stable` (stableOf keys) names. */
  private cornersOfStable(stable: ReadonlySet<string>): Set<CornerKey> {
    const out = new Set<CornerKey>();
    if (!stable.size) return out;
    this.viewNow.faces.forEach((sf, f) => sf.uvs.forEach((_, c) => {
      if (stable.has(`${sf.part}/${sf.state ?? ''}/${sf.face}/${c}`)) out.add(cornerKey(f, c));
    }));
    return out;
  }
  private setPicked(keys: Iterable<CornerKey>): void {
    this.clicks = [];
    this.picks = new Set([...keys].map((k) => stableOf(this.viewNow, k)));
    this.draw();
    if (this.syncNow) {
      this.syncing = true;
      try {
        this.pick.set([...facesPicked(this.viewNow, this.picked), ...this.hiddenSel]);
      } finally {
        this.syncing = false;
      }
    }
  }
  get islands(): readonly api.Island[] {
    return this.islandsNow;
  }

  /** What the 3D pick holds, before the texture row narrows it: its faces (Sync off), or every face of the picked parts (Sync on). */
  private selection(picked: api.UvSelection[]): api.UvSelection[] {
    if (!this.syncNow) return picked;
    const e = this.ctx.view.edit;
    const parts = new Set([...(e.on && e.part !== null ? [e.part] : []), ...picked.map((s) => s.part), ...this.ctx.selection.ids]);
    return [...parts].map((part) => ({ part, faces: 'all' as const }));
  }

  /** The picked row's id, or null when none is picked or the list no longer has it. */
  private row(): string | null {
    return this.o.chosen?.() ?? null;
  }

  /** The faces on the picked row's texture, by faceKey (a sheet piece: those whose UVs lie in its rect); null with no row. */
  private textureFaces(): Set<string> | null {
    const id = this.row();
    if (!id) return null;
    const host = this.ctx.session.host;
    const key = `${host.mark}|${id}`;
    if (this.texCache?.key === key) return this.texCache.faces;
    const faces = new Set<string>();
    try {
      for (const s of api.facesWhere(host.design, host.companion, { texture: id })) for (const f of s.faces as readonly number[]) faces.add(faceKey({ part: s.part, ...(typeof s.state === 'number' ? { state: s.state } : {}), face: f }));
    } catch (err) {
      noAnswer("a texture's faces", err);
      return null;
    }
    this.texCache = { key, faces };
    return faces;
  }

  /** Builds the view again from the pick, the picked row and the design, and asks the worker for its islands; once for the changes of one action (holdRefreshes). */
  refresh(): void {
    refreshOnce(this, () => this.rebuild());
  }

  private rebuild(): void {
    if (this.disposed || this.run) return;
    const host = this.ctx.session.host;
    const row = this.row();
    if (this.trim && this.trim.texture !== row) this.dropStrips();
    if (this.trim) {
      const { trim } = this;
      trim.refresh();
      // It ends by itself where its texture is gone, and the pane was built anew with that.
      if (this.trim !== trim) return;
    }
    const e = this.ctx.view.edit;
    const pickedSel = this.o.faces?.() ?? pickedFaces({ ...this.ctx, facePick: e.on ? this.pick : null });
    this.pickedSel = pickedSel;
    this.picking = pickedSel.length > 0 || (this.syncNow && e.on && e.part !== null);
    // Looking is at the texture; the effect is laid out only for picked faces.
    if (!this.picking && this.layerNow !== 'base') {
      this.layerNow = 'base';
      this.picks.clear();
    }
    const full = uvViewOf(host.design, this.trim || !this.picking ? [] : this.selection(pickedSel), this.layerNow);
    // Which faces show it is asked of core for picked ones alone: opening a texture has none.
    const tex = full.faces.length ? this.textureFaces() : null;
    const kept = tex ? full.faces.filter((sf) => tex.has(faceKey(sf))) : [];
    this.viewNow = { layer: this.layerNow, faces: kept, sel: selOf(kept) };
    this.faceSig = kept.map(faceKey).join(';');
    // The picked faces on other textures: still picked in the view, counted here.
    const named = viewFacesIn(full, pickedSel).map((i) => full.faces[i]!);
    const hidden = named.filter((sf) => !tex?.has(faceKey(sf)));
    this.hiddenSel = selOf(hidden);
    this.tally = { mine: this.whole(named.filter((sf) => tex?.has(faceKey(sf)))), others: this.texturesOf(hidden) };
    const withArea = kept.filter((sf) => hasUvArea(sf.uvs));
    this.flatCount = this.whole(kept.filter((sf) => !hasUvArea(sf.uvs)));
    this.askSel = selOf(withArea);
    this.grid = new CornerGrid(this.viewNow);
    // Another row: the picks of faces no longer shown go, and the view frames the new image.
    const changed = row !== this.frameFor;
    if (changed) {
      this.frameFor = row;
      const shown = new Set(kept.flatMap((sf) => sf.uvs.map((_, c) => `${faceKey(sf)}/${c}`)));
      this.picks = new Set([...this.picks].filter((k) => shown.has(k)));
    }
    if (this.syncNow && !this.syncing) {
      this.picks = new Set([...cornersOfFaces(this.viewNow, pickedSel)].map((k) => stableOf(this.viewNow, k)));
    }
    const first = !this.framed && this.viewNow.faces.length > 0;
    this.framed ||= first;
    this.relay(changed || first);
    this.draw();
    this.hoverAgain();
    void this.askIslands();
  }

  /** How many faces these are to the user: one that is stored as two triangles is one. */
  private whole(faces: readonly ShownFace[]): number {
    const { design } = this.ctx.session.host;
    return selOf(faces).reduce((n, x) => n + countWhole(design, x.part, x.state as number | undefined, x.faces as readonly number[]), 0);
  }

  /** How many of `faces` show each texture of the list, null for none. */
  private texturesOf(faces: readonly ShownFace[]): Map<string | null, number> {
    const by = new Map<string | null, ShownFace[]>();
    if (!faces.length) return new Map();
    const { design } = this.ctx.session.host;
    const list = this.textures();
    for (const sf of faces) {
      const id = textureUnder(list, sf, paletteRow(design, sf.slot)?.size ?? null);
      (by.get(id) ?? by.set(id, []).get(id)!).push(sf);
    }
    return new Map([...by].map(([id, its]) => [id, this.whole(its)]));
  }

  // ---------------------------------------------------------------- where things stand

  /**
   * Lays the pane out for what is known now: the picture beside its rows, or with the pane to itself, which `reframe` frames again;
   * then the rows, the shapes and the words.
   */
  private relay(reframe = false): void {
    if (this.disposed) return;
    const l = this.layOut();
    // Beside its rows a picture that was zoomed goes back to its place with another texture or stage, and not with an edit.
    const as = `${this.row()} ${l ? this.stage : ''}`;
    const other = as !== this.placedAs;
    this.placedAs = as;
    this.layoutAt = l;
    if (l) {
      this.background();
      this.retile(l);
      if (other) this.canvas.moved = false;
      this.canvas.standAt(l.picture, this.tile);
    } else {
      if (reframe || other) this.frameAll();
      this.background();
    }
    this.element.dataset.stage = this.stage;
    // Asked of core only when the pick, the design or the answer is another: a drag of the divider comes here too.
    const { design, companion } = this.ctx.session.host;
    const of = [this.pickedSel, design, companion, this.use, this.row(), this.stage, l !== null];
    if (of.some((x, i) => x !== this.usedFor[i])) [this.usedFor, this.used] = [of, this.placesPicked()];
    const texture = this.row();
    this.list.show(l && texture ? { texture, stage: this.stage, layout: l, rows: this.rowsAt, size: this.sizeAt, use: this.use, used: this.used } : null);
    this.trim?.place();
    this.traceFaces();
    this.overlay();
    this.showCounts();
    this.showFigures();
    this.refreshHead();
  }

  /** Where the picture and the rows stand, or null while the picture has the pane to itself. */
  private layOut(): StripLayout | null {
    const id = this.row();
    this.rowsAt = [];
    if (id === null || this.layerNow !== 'base' || (this.trim ? !this.trimBeside : !paneChoice.strips)) return null;
    const [w, h] = this.canvas.sizePx;
    const stand = (size: readonly [number, number], places: Parameters<typeof paneRows>[0]): StripLayout => {
      this.sizeAt = size;
      this.rowsAt = paneRows(places);
      return stripLayout({ w, h, size, rows: this.rowsAt.map((r) => r.span), editing: this.stage === 'editing', foot: this.list.footFor(this.stage, id, w > WIDE_PX) });
    };
    if (this.trim) return stand(this.sheet?.size ?? this.sizeAt, this.trim.places);
    const row = this.pictureRow();
    // A piece of a shared sheet has no strips: they run over a whole picture.
    if (row.shared) return null;
    if (this.sheet) return stand(this.sheet.size, this.sheet.places);
    if (this.use || this.o.open.id !== id) return null;
    // The core hasn't answered yet. Strips in the notes stand with their names; a picture as tall as a sheet's waits at its place.
    const host = this.ctx.session.host;
    const kept = stripsOn(host, id);
    const at = placesOf(host, id);
    const size = at.size ?? this.backgroundNow().size;
    if (kept) return stand(size, kept.strips.flatMap((s) => ((r) => (r ? [{ id: s.id, kind: s.kind, rect: [r[0], r[1], r[2] || size[0], r[3]] as const }] : []))(at.rects.get(s.id))));
    return row.kind === 'image' && row.size && row.size[1] >= TALL_SHEET * row.size[0] ? stand(row.size, []) : null;
  }

  /**
   * Which whole sheet stands in the picture's place: the one the picked faces begin on, so that faces laid far along a strip are
   * in sight at once. It stays while their start is in sight, so that a move doesn't slide the picture from under the hand, and
   * for the same faces in a view that was zoomed or moved.
   */
  private retile(l: StripLayout): void {
    const { faces } = this.viewNow;
    let first: ShownFace | null = null;
    let u = Infinity;
    for (const sf of faces) for (const uv of sf.uvs) if (uv[0] < u) [u, first] = [uv[0], sf];
    if (!first) {
      this.tile = [0, 0];
      this.tiledFor = '';
      return;
    }
    const of = `${this.row()} ${this.faceSig}`;
    if (of === this.tiledFor && (this.canvas.moved || (u >= this.canvas.toUv([0, 0])[0] && u < this.canvas.toUv([l.right, 0])[0]))) return;
    this.tiledFor = of;
    this.tile = [Math.floor(u + 1e-4), Math.floor(Math.min(...first.uvs.map((x) => x[1])) + 1e-4)];
  }

  /** The strips and pieces that hold picked faces. The notes' strips core tells; those that were found only its last answer has. */
  private placesPicked(): ReadonlySet<string> {
    const id = this.row();
    if (this.stage !== 'editing' || id === null || !this.layoutAt || !this.pickedSel.length) return NONE;
    const host = this.ctx.session.host;
    if (stripsOn(host, id)) {
      try {
        return new Set(api.stripsOfFaces(host.design, host.companion, this.pickedSel).flatMap((x) => (x.texture === id && x.strip !== null ? [x.strip] : [])));
      } catch (err) {
        noAnswer('the strips of the picked faces', err);
        return NONE;
      }
    }
    const { use } = this;
    if (!use) return NONE;
    const picked = new Set(viewFacesIn(this.viewNow, this.pickedSel).map((i) => faceKey(this.viewNow.faces[i]!)));
    const out = new Set<string>();
    const { storedRows: rows, faceRows } = use;
    for (let o = 0; o < rows.length; o += 4) {
      const state = rows[o + 1]!;
      const place = use.places[faceRows[rows[o + 3]! * 4]!];
      if (place && picked.has(faceKey({ part: rows[o]!, ...(state < 0 ? {} : { state }), face: rows[o + 2]! }))) out.add(place.id);
    }
    return out;
  }

  // ---------------------------------------------------------------- looking

  /** Lights `l`, or puts out what this pane lit. What the ship's own pointer lights stays. */
  private pointAt(l: Looked | null): void {
    this.area.classList.toggle('pointing', l !== null && this.stage === 'looking');
    if (!l && !this.pointing) return;
    this.pointing = l !== null;
    this.o.open.point(l);
  }

  /** What is looked at with the pointer at `px`: the strip or the piece there, on the picture or on its shape, or where the picture has the pane to itself, the faces that show that spot. */
  private under(px: Px): Looked | null {
    const { use } = this;
    if (!use) return null;
    const uv = this.canvas.toUv(px);
    const islands = (faces: readonly number[]): number[] => [...new Set(faces.map((f) => use.faceRows[f * 4 + 1]!))].sort((a, b) => a - b);
    const l = this.layoutAt;
    if (l) {
      if (px[0] >= l.right) {
        const row = this.shapes.placeAt(px);
        return row === null ? null : lookOf(row, use);
      }
      const v = uv[1] - this.tile[1];
      if (px[1] < TOP_PX || v < 0 || v > 1 || (this.stage === 'looking' && (uv[0] < 0 || uv[0] > 1))) return null;
      const at = placeAt(use, [(uv[0] - Math.floor(uv[0])) * use.size[0], (1 - v) * use.size[1]]);
      if (at?.kind !== 'piece') return at && { place: at.id };
      // The layings that show this very spot of it, else all of them.
      const n = use.places.indexOf(at);
      const here = islands(facesAt(use, uv).filter((f) => use.faceRows[f * 4] === n));
      return here.length ? { place: at.id, islands: here } : { place: at.id };
    }
    // Every face shows every spot of a texture of the game, or nearly.
    if (this.pictureRow().kind !== 'image' || (!this.repeat && (uv[0] < 0 || uv[0] > 1 || uv[1] < 0 || uv[1] > 1))) return null;
    const here = islands(facesAt(use, uv));
    return here.length ? { place: null, islands: here } : null;
  }

  /** The strips and pieces that `l` means. */
  private placesOf(l: Looked | null): ReadonlySet<string> {
    const { use } = this;
    if (!l || !use) return NONE;
    if (l.place !== null) return new Set([l.place]);
    const on = new Set(l.islands);
    const out = new Set<string>();
    for (let o = 0; o < use.faceRows.length; o += 4) {
      const p = on.has(use.faceRows[o + 1]!) ? use.places[use.faceRows[o]!] : undefined;
      if (p) out.add(p.id);
    }
    return out;
  }

  /** Something else is lit: the rows, the shapes and the outlines show it, and the line over them says what is kept. */
  private relight(): void {
    if (this.disposed) return;
    const { held } = this.o.open;
    if (held !== this.heldSaid) {
      if (held?.place) this.list.reveal(held.place);
      this.refreshHead();
    }
    this.overlay();
  }

  /** What shows as lit: what is pointed at, else what is kept lit. While faces are laid only the first, as on the ship. */
  private get looked(): Looked | null {
    const { open } = this.o;
    return open.id !== this.row() ? null : (open.hot ?? (this.stage === 'looking' ? open.held : null));
  }

  /** The outlines of the lit faces on the picture: of a piece or a spot, and of a strip while the faces are drawn. */
  private litLines(): Float32Array | null {
    const { use, stage } = this;
    const { open } = this.o;
    const l = this.looked;
    if (!use || !l || stage === 'strips' || (!l.islands && !(stage === 'looking' && this.faces))) return null;
    const lit = open.lit();
    if (!lit) return null;
    if (this.outline?.of !== lit) this.outline = { of: lit, lines: folded(litEdges(use, lit).flatMap((e) => [...use.edgeUv.subarray(e * 4, e * 4 + 4)])) };
    return this.outline.lines;
  }

  /** The faces that show the texture, drawn faintly over it while one looks and Faces is on. */
  private traceFaces(): void {
    const use = this.stage === 'looking' && this.faces ? this.use : null;
    if (use === this.traced) return;
    this.traced = use;
    if (!use) return this.canvas.setTrace(null);
    const lines: number[] = [];
    // Not where the picture runs on from one face to the next.
    for (let e = 0; e * 3 < use.edgeOf.length; e++) if (use.edgeOf[e * 3 + 2] !== 1) lines.push(...use.edgeUv.subarray(e * 4, e * 4 + 4));
    // The more faces lie over one another on a strip, the fainter each, so that the strip still shows.
    const each = use.faces / Math.max(1, use.places.length);
    this.canvas.setTrace(folded(lines), this.sheet ? Math.max(0.05, Math.min(0.55, 3 / Math.sqrt(each + 1))) : undefined);
  }

  /** The canvas over the picture and the marks on the rows, for the view as it is. */
  private overlay(): void {
    if (this.disposed) return;
    this.shapedFor = this.canvas.viewSig;
    const { stage, layoutAt: layout } = this;
    const lit = this.trim ? new Set(this.trim.picked === null ? [] : [this.trim.picked]) : this.placesOf(this.looked);
    this.list.mark(lit, this.placesOf(this.o.open.held));
    const lines = this.litLines();
    if (!layout && !lines) return this.shapes.draw(null);
    const [u, v] = layout ? this.tile : [0, 0];
    const [x0, y0] = this.canvas.toPx([u, v + 1]), [x1, y1] = this.canvas.toPx([u + 1, v]);
    this.shapes.draw({
      pane: this.canvas.sizePx,
      picture: [x0, y0, x1 - x0, y1 - y0],
      size: this.sizeAt,
      layout,
      rows: this.rowsAt,
      editing: stage === 'editing',
      // Before the first answer nothing is known to be unused, and while the strips are edited all of the picture counts.
      dim: stage !== 'strips' && this.rowsAt.length > 0,
      unused: this.sheet?.unused ?? [],
      fans: !this.list.choosing,
      scroll: this.list.scroll,
      lit,
      used: this.used,
      lines,
    });
  }

  /** The canvas drew: what lies over it follows a zoom or a pan. */
  private drawnNow(): void {
    if (this.disposed || this.canvas.viewSig === this.shapedFor) return;
    this.trim?.place();
    this.overlay();
  }

  /** The faces or islands changed under a pointer that hasn't moved. A move under way has no island lit (its answer too). */
  private hoverAgain(): void {
    this.revalidate();
    if (this.overRows) return;
    if (this.over && !this.press && !this.drag && !this.run) this.hoverAt(this.last);
    else this.unhover();
  }

  /** Whether the islands are the worker's answer for the faces shown now (false between a change and its answer). */
  private islandsFresh = false;

  /** What the islands were asked for: the design's mark, the layer and the faces shown. */
  private askedFor = '';

  private async askIslands(): Promise<void> {
    // The same design, layer and faces (a pick changed, say): the islands in hand are still the answer.
    const key = `${this.ctx.session.host.mark}|${this.layerNow}|${JSON.stringify(this.askSel)}`;
    if (key === this.askedFor && this.islandsFresh) return;
    this.askedFor = key;
    const n = ++this.asked;
    this.islandsFresh = false;
    if (!this.askSel.length) {
      this.islandsNow = [];
      this.answer = { waste: null, bytes: 0 };
      return this.showFigures();
    }
    const a = await this.ctx.session.host.uvIslands(this.askSel, this.layerNow);
    if (n !== this.asked || this.disposed) return;
    if (a.ok) {
      this.islandsNow = a.islands;
      this.islandsFresh = true;
      this.answer = { waste: a.waste, bytes: a.bytes };
      this.draw();
      this.hoverAgain();
    } else if ('refused' in a) this.ctx.status(a.refused, 'problem');
    this.showFigures();
  }

  /**
   * Shows the faces as design `d` would leave them (the projection gizmo's live preview, Surface B Task 5), or the
   * design as it is again for null. Nothing is edited.
   */
  showPreview(d: api.Design | null): void {
    if (this.disposed || this.run) return;
    this.previewView = d ? uvViewOf(d, this.viewNow.sel, this.layerNow) : null;
    this.draw();
  }

  /** The figures line's figures: density, stretch, unused share and memory (R22). */
  figures(): Figures & { waste: number | null; bytes: number; flat: number } {
    return { ...islandFigures(this.islandsNow), ...this.answer, flat: this.flatCount };
  }

  private showFigures(): void {
    const { stage, sheet, use } = this;
    const t = TEXT.surface.pane;
    this.line.title = stage === 'editing' ? TEXT.surface.uv.figuresTip : '';
    if (stage === 'editing') {
      const kept = this.noteNow();
      const lead = this.underNote !== null && this.underRun ? [this.underNote] : [...(kept ? [kept] : []), ...(this.underNote !== null ? [this.underNote] : [])];
      const under = lead.length ? `${lead.join(' · ')} · ` : '';
      this.line.textContent = this.viewNow.faces.length ? under + figuresText(this.figures()) : '';
    } else if (stage === 'strips' || !use) this.line.textContent = '';
    else if (sheet) {
      const rows = sheet.places.reduce((n, p) => n + (p.kind === 'piece' ? 0 : p.rect[3]), 0);
      const unused = this.layoutAt ? sheet.unused.reduce((n, x) => n + x[1], 0) : 0;
      this.line.textContent = [t.share((100 * rows / sheet.size[1]).toFixed(0)), ...(unused ? [t.hatched(unused)] : [])].join(' ');
    } else this.line.textContent = t.covers(grouped(use.faces), use.faces, areaWords(use.area, this.o.sheets.units()));
  }

  /** What is picked, before the figures: how many faces show the open texture and on how many strips, and what the others show, whose names open them. */
  private showCounts(): void {
    const t = TEXT.surface.pane;
    const { mine, others } = this.tally;
    const rest = [...others].sort((a, b) => b[1] - a[1]);
    const away = rest.reduce((n, x) => n + x[1], 0);
    this.counts.hidden = this.stage !== 'editing' || mine + away === 0;
    if (this.counts.hidden) return this.counts.replaceChildren();
    const word = (text: string): HTMLElement => Object.assign(document.createElement('span'), { textContent: text });
    const pieces = new Set(this.rowsAt.find((r) => r.id === PIECES)?.places.map((p) => p.id));
    const onPieces = [...this.used].filter((id) => pieces.has(id)).length;
    const holds = holdsWords(this.used.size - onPieces, onPieces);
    // With none of them on the open texture the first number is that of all.
    const out = [word(t.picked(grouped(mine || away), mine || away) + (mine && holds ? t.on(holds) : ''))];
    const names = new Map(this.textures().map((x) => [x.id, x.name]));
    const shown = rest.filter((x) => x[0] !== null);
    const parts: HTMLElement[][] = shown.slice(0, NAMED_TEXTURES).map(([id, n]) => {
      const name = names.get(id!) ?? id!;
      const b = document.createElement('button');
      b.type = 'button';
      b.textContent = name;
      b.title = t.openTip(name);
      b.dataset.texture = id!;
      b.addEventListener('click', () => this.o.sheets.choose(id!));
      return [word(t.shows(grouped(n), n)), b];
    });
    const more = shown.slice(NAMED_TEXTURES).reduce((n, x) => n + x[1], 0);
    if (more) parts.push([word(t.showOthers(grouped(more), more))]);
    const none = others.get(null) ?? 0;
    if (none) parts.push([word(t.noTexture(grouped(none), none))]);
    parts.forEach((x, i) => out.push(word(i ? t.comma : t.others), ...x));
    this.counts.replaceChildren(...out, word(t.end));
  }

  /** Each shown face's island, as its index in the islands in hand. */
  private islandOfFaces(): Int32Array {
    const had = this.indexNow;
    if (had && had.view === this.viewNow && had.islands === this.islandsNow) return had.of;
    const of = islandIndex(this.viewNow, this.islandsNow);
    this.indexNow = { view: this.viewNow, islands: this.islandsNow, of };
    return of;
  }

  private draw(): void {
    const v = this.previewView ?? this.viewNow;
    const pins = pinnedCorners(v, this.ctx.session.host.companion.surface?.uvPins ?? []);
    const dimmed = this.dimmed(v);
    this.canvas.setFaces(v, { picked: this.picked, pinned: pins, island: this.islandOfFaces(), ...(dimmed ? { dim: (f: number) => dimmed.has(f) } : {}) });
    this.element.dataset.corners = String(v.faces.reduce((n, f) => n + f.uvs.length, 0));
    this.element.dataset.picked = String(this.picks.size);
  }

  /** The faces drawn dim on the Effects layer: those whose effect isn't the one the background shows. */
  private dimmed(v: UvView): Set<number> | null {
    if (this.layerNow !== 'effect') return null;
    const e = this.effectNow();
    return new Set(v.faces.flatMap((sf, f) => (sf.effect === e ? [] : [f])));
  }

  /** The effect the Effects layer draws the frame of: the first face shown's. */
  private effectNow(): number {
    return this.viewNow.faces[0]?.effect ?? 0;
  }

  /** The UV box Home frames: the image tile with the faces' bounds, the span capped at four tiles (a repeating texture's UVs may run far). */
  frameBox(): [number, number, number, number] {
    const b: [number, number, number, number] = [0, 0, 1, 1];
    for (const f of this.viewNow.faces) for (const uv of f.uvs) {
      b[0] = Math.min(b[0], uv[0]);
      b[1] = Math.min(b[1], uv[1]);
      b[2] = Math.max(b[2], uv[0]);
      b[3] = Math.max(b[3], uv[1]);
    }
    return [Math.max(b[0], -1.5), Math.max(b[1], -1.5), Math.min(b[2], 2.5), Math.min(b[3], 2.5)];
  }

  /** Frames the image and the faces shown (Home over the editor), or the tile when there are none. Beside its rows the picture goes back to its place. */
  frameAll(): void {
    if (this.layoutAt) {
      this.canvas.moved = false;
      return this.canvas.standAt(this.layoutAt.picture, this.tile);
    }
    this.canvas.frame(this.frameBox());
  }

  /** Frames the picked corners (the period key over the editor); everything when none is picked. */
  frameSelected(): void {
    const v = this.viewNow;
    const uvs = [...this.picked].map((k) => v.faces[cornerOf(k)[0]]!.uvs[cornerOf(k)[1]]!);
    if (!uvs.length) return this.frameAll();
    const b: [number, number, number, number] = [Math.min(...uvs.map((x) => x[0])), Math.min(...uvs.map((x) => x[1])), Math.max(...uvs.map((x) => x[0])), Math.max(...uvs.map((x) => x[1]))];
    const pad = Math.max(0, 1 / 32 - (b[2] - b[0]) / 2, 1 / 32 - (b[3] - b[1]) / 2);
    const box = [b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad] as const;
    // Beside the rows it is a zoom: the picture keeps its place, to go back to, and an edit leaves the view as it is.
    const l = this.layoutAt;
    if (l) this.canvas.lookAt(box, [0, TOP_PX, l.right, this.canvas.sizePx[1] - TOP_PX]);
    else this.canvas.frame(box);
  }

  /** The canvas's size changed (the pane took its share, the window moved the divider): the first real size frames; later ones frame until the user zooms or pans. */
  resized(w: number, h: number): void {
    this.canvas.resize(w, h);
    if (w <= 0 || h <= 0) return;
    if (this.layoutAt) this.relay();
    else if (!this.sized || !this.canvas.moved) this.frameAll();
    this.sized = true;
  }

  /** The texture behind the faces: the picked row's image (a sheet piece: its rect undimmed), or the effect's frame on the Effects layer. */
  private background(): void {
    const b = this.backgroundNow();
    // A texture of another shape that arrives while a move runs waits for its end, whose refresh takes it: the view and
    // the shape the move commits at stay as they were when it began.
    if (this.run && b.size[0] / b.size[1] !== this.canvas.aspect) return;
    this.canvas.setBackground(b, this.repeatNow());
  }
  private backgroundNow(): UvBackground {
    const host = this.ctx.session.host;
    const t = this.texture();
    if (!t) return { texture: null, size: [256, 256], rect: null };
    if (this.layerNow === 'effect') {
      const e = this.effectNow();
      const f = e ? (this.ctx.effects?.frame?.(e) ?? null) : null;
      const img = f?.image as { width?: number; height?: number } | undefined;
      this.frameNow = f;
      return { texture: f, size: [img?.width ?? 64, img?.height ?? 64], rect: null };
    }
    const slotNo = t.place?.slot;
    const slot = slotNo === undefined ? undefined : paletteRow(host.design, slotNo);
    // In Source, the picture the 3D view shows: the layers as they are now, drawn on in place (sheet-override.ts).
    const over = sheetOverride();
    const drawn = slotNo === undefined ? null : (over?.texture(slotNo) ?? null);
    if (drawn) {
      const { width, height } = drawn.image as { width: number; height: number };
      const r = t.place?.rect;
      return { texture: drawn, size: [width, height], rect: r ? [r[0] / width, 1 - (r[1] + r[3]) / height, (r[0] + r[2]) / width, 1 - r[1] / height] : null, version: over!.version?.(slotNo!) ?? drawn.version };
    }
    let texture: THREE.Texture | null = null;
    let size: [number, number] = [256, 256];
    let rect: [number, number, number, number] | null = null;
    const png = slot ? slotPicture(host.design, slotNo!) : null;
    if (slot && png) {
      if (slot.size) size = [slot.size[0], slot.size[1]];
      texture = this.image(slotNo!, png);
      const r = t.place?.rect;
      if (r) rect = [r[0] / size[0], 1 - (r[1] + r[3]) / size[1], (r[0] + r[2]) / size[0], 1 - r[1] / size[1]];
    } else if (slot) {
      texture = this.library(slot.library);
      // Its own size, known before it is here, so the view doesn't change shape as it arrives.
      const [w, h] = api.imageSizeOf(host.design, slotNo!);
      size = [w, h];
    }
    return { texture, size, rect };
  }

  /** Library texture `id`, asked of the worker once. */
  private library(id: number): THREE.Texture | null {
    if (this.libraryAsked.has(id)) return this.libraryAsked.get(id)!;
    this.libraryAsked.set(id, null);
    // Every texel of it, as far as the GPU takes: 122 to 128 are 256 x 8192, and a smaller mip would show a quarter of them.
    void this.ctx.session.host.libraryTexture(id, Math.min(LIBRARY_FULL_PX, largestTexture())).then((a) => {
      if (!a.ok || this.disposed) return;
      this.libraryAsked.set(id, libraryDataTexture(a));
      this.background();
    });
    return null;
  }

  /** The effect frame drawn now: the view's frame may move on (Play), which the editor follows on the view's draws. */
  private frameNow: THREE.Texture | null = null;
  private frameTick(): void {
    if (this.layerNow !== 'effect') return;
    const e = this.effectNow();
    const t = e ? (this.ctx.effects?.frame?.(e) ?? null) : null;
    if (t !== this.frameNow) this.background();
  }

  // ---------------------------------------------------------------- picking

  /** What the clicks here were made over: the layer, the pick mode, the design, the faces shown and where the view is (after a zoom or pan the same pixel is another place). Another one starts a run of clicks again at the top. */
  private scope(): string {
    return `${this.layerNow}|${this.modeNow}|${this.ctx.session.host.mark}|${this.canvas.viewSig}|${this.faceSig}`;
  }

  /**
   * A click at `px`: the first click in a place takes what it always took (the corners there, the edge or the island);
   * a click again in the same place goes through what lies there one at a time, from the top, then back to the first
   * pick (uv-cycle.ts). Shift adds or takes away, Ctrl takes away.
   */
  clickAt(px: Px, mods: { shift: boolean; ctrl: boolean }): void {
    if (this.trim) return;
    if (this.stage === 'looking') {
      // It keeps what is there lit, and lets go of it again; on nothing it lets go too. It picks nothing.
      const l = this.under(px);
      if (l || this.o.open.held) this.o.open.hold(l);
      return;
    }
    // The shapes to the rows cover the picture there.
    if (this.layoutAt && px[0] >= this.layoutAt.right) return;
    const here = candidatesAt(this.modeNow, this.viewNow, this.grid, this.islandOfFaces(), this.islandsNow, this.canvas, px);
    const taken = this.cycle.take(here, px, this.scope());
    const before = this.picks;
    this.setPicked(pickWith(this.picked, taken?.candidate.keys ?? [], mods.ctrl ? 'remove' : mods.shift ? 'toggle' : 'replace'));
    this.clicks = [...this.clicks, { before, at: px }].slice(-2);
    this.noteFromRun(px);
    this.say();
    this.hoverAt(px);
  }

  /** What the pick says about itself: "2 of 5 here" when it is exactly one of several things at its spot (the run holds which). */
  private noteFromRun(px: Px): void {
    const at = this.cycle.place(px, this.scope());
    const keys = at ? new Set([...at.candidate.keys].map((k) => stableOf(this.viewNow, k))) : null;
    this.pickNote = at && keys && !at.all && at.n > 1 && sameSet(keys, this.picks) ? { text: TEXT.surface.uv.hereOf(at.i, at.n), keys, uv: this.canvas.toUv(px), mode: this.modeNow } : null;
    this.showFigures();
  }

  /** The pick's note while the pick is still what it was made of; null once the pick has changed. */
  private noteNow(): string | null {
    const n = this.pickNote;
    return n && sameSet(n.keys, this.picks) ? n.text : null;
  }

  /**
   * The faces or islands changed under the editor (the worker's islands, an undo): a run or a note made over what lay
   * there before is kept only where the same things still lie there, in the same order.
   */
  private revalidate(): void {
    const scope = this.scope();
    const run = this.cycle.origin(scope);
    const lay = (mode: UvMode, px: Px) => candidatesAt(mode, this.viewNow, this.grid, this.islandOfFaces(), this.islandsNow, this.canvas, px);
    if (run) {
      const now = lay(this.modeNow, run.at).map((c) => c.face);
      if (now.length !== run.faces.length || now.some((f, i) => f !== run.faces[i])) this.cycle.reset();
    }
    const n = this.pickNote;
    if (!n) return;
    let next: typeof n | null = null;
    if (sameSet(n.keys, this.picks)) {
      const list = lay(n.mode, this.canvas.toPx(n.uv));
      const skip = list[0]?.all ? 1 : 0;
      const i = list.findIndex((c) => !c.all && sameSet(new Set(c.keys.map((k) => stableOf(this.viewNow, k))), this.picks));
      if (i >= 0 && list.length - skip > 1) next = { ...n, text: TEXT.surface.uv.hereOf(i + 1 - skip, list.length - skip) };
    }
    if ((next?.text ?? null) !== (n.text)) {
      this.pickNote = next;
      this.showFigures();
    } else this.pickNote = next;
  }

  /** The corners of the island of view face `f` (the face alone before the islands arrive). */
  private islandKeys(f: number): CornerKey[] {
    const isl = islandOf(this.viewNow, this.islandsNow, f);
    return isl ? islandCorners(this.viewNow, isl) : this.viewNow.faces[f]!.uvs.map((_, c) => cornerKey(f, c));
  }

  /**
   * L or a double click: the island of the face the last click in this place took (a double click: its first click's,
   * not the second's), else of the face on top at `px`; Shift adds it. A double click also takes back what its two clicks
   * picked: it works from the pick before the first of them, and Ctrl takes the island away from it.
   */
  pickIsland(px: Px = this.last, add = false, doubled = false, remove = false): void {
    if (this.stage !== 'editing') return;
    const here = doubled ? this.cycle.doubled(px, this.scope()) : (this.cycle.held(px, this.scope())?.face ?? null);
    const keys = here !== null ? this.islandKeys(here) : (candidatesAt('islands', this.viewNow, this.grid, this.islandOfFaces(), this.islandsNow, this.canvas, px)[0]?.keys ?? []);
    const first = doubled ? this.clicks[0] : undefined;
    const last = this.clicks.at(-1);
    const from = first && last && isClick(last.at, px) ? this.cornersOfStable(first.before) : this.picked;
    this.setPicked(pickWith(from, keys, remove ? 'remove' : add ? 'add' : 'replace'));
    this.noteFromRun(px);
    this.say();
    this.hoverAt(px);
  }

  /** A box let go: the corners in it; Shift adds, Ctrl takes away. */
  boxPick(b: readonly [number, number, number, number], how: 'replace' | 'add' | 'remove'): void {
    if (this.stage !== 'editing') return;
    this.setPicked(pickWith(this.picked, cornersInBox(this.viewNow, this.canvas, b), how));
    this.say();
  }

  /** A (every corner shown) and Alt+A (none). */
  pickAll(on: boolean): void {
    const all: CornerKey[] = [];
    if (on) this.viewNow.faces.forEach((sf, f) => sf.uvs.forEach((_, c) => all.push(cornerKey(f, c))));
    this.setPicked(all);
    this.say();
  }

  private say(): void {
    this.ctx.status(TEXT.surface.uv.picked(this.picked.size));
  }

  // ---------------------------------------------------------------- moving

  /** G, R or S on the picked corners: previewed while the pointer moves, one edit at the release. */
  startTransform(mode: 'move' | 'rotate' | 'scale'): boolean {
    if (this.run) return false;
    const picked = [...this.picked];
    if (!picked.length) {
      this.ctx.status(TEXT.surface.uv.nothingPicked);
      return false;
    }
    // A pan or a box under way is over: the move has the pointer now.
    this.cancelGesture();
    const v = this.viewNow;
    const uvs = picked.map((k) => v.faces[cornerOf(k)[0]]!.uvs[cornerOf(k)[1]]!);
    const pivot: [number, number] = [(Math.min(...uvs.map((x) => x[0])) + Math.max(...uvs.map((x) => x[0]))) / 2, (Math.min(...uvs.map((x) => x[1])) + Math.max(...uvs.map((x) => x[1]))) / 2];
    const refs = cornerRefs(v, picked);
    // Live unwrap (the brief; review I2, N2): when the move carries a pinned corner among those dragged, the islands
    // holding the picked corners unwrap round the pins, and only those; a move that leaves every pin where it is (a
    // turn or a scale about a pin) slides the corners over the image, their pins going with them (core's movedPins).
    // Round 3: only the islands holding a pinned corner the move carries re-solve; the other picked corners move
    // exactly as dragged. Before the worker has sent the islands of the faces shown, nothing is re-solved (a face
    // alone would be torn from its island): the corners slide, their pins with them.
    const pins = pinnedCorners(v, this.ctx.session.host.companion.surface?.uvPins ?? []);
    const pinnedKeys = picked.filter((k) => pins.has(k));
    const fresh = this.islandsFresh;
    const islands = this.islandsNow;
    const plan = (t: UvMove): { liveSel: api.UvSelection[]; inLive: api.UvCornerRef[]; rest: api.UvCornerRef[] } | null => {
      if (!fresh) return null;
      const moved = pinnedKeys.filter((k) => movesCorner(t, v.faces[cornerOf(k)[0]]!.uvs[cornerOf(k)[1]]!));
      if (!moved.length) return null;
      const liveSel = islandsOf(v, islands, moved);
      const inSel = (k: CornerKey): boolean => {
        const sf = v.faces[cornerOf(k)[0]]!;
        return liveSel.some((s) => s.part === sf.part && s.state === sf.state && Array.isArray(s.faces) && s.faces.includes(sf.face));
      };
      return { liveSel, inLive: cornerRefs(v, picked.filter(inSel)), rest: cornerRefs(v, picked.filter((k) => !inSel(k))) };
    };
    const live = (t: UvMove): boolean => plan(t) !== null;
    const layer = this.layerNow;
    const all = this.sameInAllStates;
    const host = this.ctx.session.host;
    const edit = (t: UvMove, look?: { sources?: api.SurfaceSources }): readonly api.Edit[] => {
      const c = host.companion;
      const p = plan(t);
      if (!p) return linkedEdits(c, [transformEdit(v.sel, refs, t, layer, all)]);
      const out = [liveUnwrapEdit(p.liveSel, p.inLive, t, layer, { allStates: all, ...(look ? look : { keepLook: false }) })];
      // A corner dragged on two linked copies is one corner: what the unwrap moves isn't moved again.
      const rest = linkedCorners(c, [...p.inLive, ...p.rest]).slice(linkedCorners(c, p.inLive).length);
      if (rest.length) out.push(transformEdit(v.sel, rest, t, layer, all));
      return linkedEdits(c, out);
    };
    this.unhover();
    // A turn keeps the island's shape on the image shown (its width over its height); a square image needs no saying.
    const aspect = this.canvas.aspect;
    let note = '';
    let liveNow = false;
    this.run = new UvTransformRun({
      mode,
      pivot,
      pivotPx: this.canvas.toPx(pivot),
      startPx: this.last,
      uvPerPx: this.canvas.uvPerPx[1],
      aspect,
      keymap: () => this.ctx.keymap(),
      preview: (t) => {
        if (!t) {
          this.previewView = null;
          note = '';
        } else {
          // One run of core per pointer move, on the page: the faces as the edit would leave them, nothing edited. The
          // status line says what the commit would: the edge stop (R29), a pinned island fitted to its picture, a refusal.
          liveNow = live(t);
          const r = previewEdit(host.design, host.companion, edit(t), TEXT.surface.uv.steps.unwrap);
          if ('design' in r) {
            this.previewView = uvViewOf(r.design, v.sel, layer);
            letGo(r.design, host.design);
            note = liveNote(r.notes);
          } else note = bareMessage(r.refused);
        }
        this.draw();
      },
      status: (text) => this.ctx.status(text ? [liveNow ? TEXT.surface.uv.liveUnwrap : '', text, note].filter(Boolean).join(' ') : ''),
      commit: async (t) => {
        const u = TEXT.surface.uv.steps;
        if (live(t)) {
          const sources = this.o.readSources ? await sourcesById({ host: () => host, readSources: this.o.readSources }) : {};
          await commitEditsOrReport(host, u.unwrap, edit(t, { sources }), this.ctx.status);
        } else await commitEditsOrReport(host, mode === 'move' ? u.move : mode === 'rotate' ? u.rotate : u.scale, edit(t), this.ctx.status);
      },
      ended: () => {
        this.run = null;
        this.previewView = null;
        this.element.classList.remove('uv-moving');
        this.refresh();
      },
    });
    this.element.classList.add('uv-moving');
    return true;
  }

  /** Where the pointer was last over the editor's canvas (CSS px): where its menus open. */
  get pointer(): Px {
    return this.last;
  }

  /** Whether Esc is the editor's now: for a move, a menu, the Pan button, a box, Edit Strips or the grid of pieces, before it lets go of a lit strip. */
  get escapes(): boolean {
    return this.run !== null || this.menu.open || this.panToolNow || this.boxArmed || this.trim !== null || this.list.choosing;
  }

  /** The pointer is over the editor, its rows and its header too. */
  get pointed(): boolean {
    return this.inside || this.over;
  }

  /** Whether a move runs: every key is its own then. */
  get busy(): boolean {
    return this.run !== null;
  }

  // ---------------------------------------------------------------- the editor's own edits

  private corners(): api.UvCornerRef[] | null {
    const refs = cornerRefs(this.viewNow, this.picked);
    if (!refs.length) {
      this.ctx.status(TEXT.surface.uv.nothingPicked);
      return null;
    }
    return refs;
  }

  /** One step on the design open now, or on `host`, the one an edit was begun on before a wait. */
  private async commit(label: string, edits: api.Edit[], host = this.ctx.session.host): Promise<boolean> {
    return (await commitEditsOrReport(host, label, linkedEdits(host.companion, edits), this.ctx.status)) === null;
  }

  private async sources(): Promise<api.SurfaceSources> {
    return this.o.readSources ? sourcesById({ host: () => this.ctx.session.host, readSources: this.o.readSources }) : {};
  }

  /** Same in all states, as the edits take it (R5's rule in core, review I4). */
  private states(): { allStates?: true } {
    return this.sameInAllStates ? { allStates: true } : {};
  }

  /** P and Alt+P: pins or unpins the picked corners on the layer shown. */
  async pin(on: boolean): Promise<boolean> {
    const c = this.corners();
    return c ? this.commit(on ? TEXT.surface.uv.steps.pin : TEXT.surface.uv.steps.unpin, [api.pinUVs({ corners: c }, on, this.layerNow, this.states())]) : false;
  }
  /** The shown image's shape, as the edits that turn or measure take it; a square one needs no saying. */
  private shape(): { aspect?: number } {
    return this.canvas.aspect === 1 ? {} : { aspect: this.canvas.aspect };
  }
  /** V: stitches across the picked corners' edges, the look kept, the island's shape on the image too. */
  async stitch(): Promise<boolean> {
    const c = this.corners(), host = this.ctx.session.host, shape = this.shape();
    return c ? this.commit(TEXT.surface.uv.steps.stitch, [api.stitchUVs({ corners: c }, { layer: this.layerNow, ...shape, sources: await this.sources(), ...this.states() })], host) : false;
  }
  /** Weld: the picked corners at each spot on their middle, the look kept. */
  async weld(): Promise<boolean> {
    const c = this.corners(), host = this.ctx.session.host;
    return c ? this.commit(TEXT.surface.uv.steps.weld, [api.weldUVs({ corners: c }, { layer: this.layerNow, sources: await this.sources(), ...this.states() })], host) : false;
  }
  /** W: lines the picked corners up (Auto: across the way they spread least on the image). */
  async align(axis: 'u' | 'v' | 'auto' = 'auto'): Promise<boolean> {
    const c = this.corners();
    return c ? this.commit(TEXT.surface.uv.steps.align, [api.alignUVs({ corners: c }, axis, { layer: this.layerNow, ...this.shape(), ...this.states() })]) : false;
  }
  /** Snap: the picked corners on the nearest texel corner. */
  async snap(): Promise<boolean> {
    const c = this.corners();
    return c ? this.commit(TEXT.surface.uv.steps.snap, [api.snapUVsToTexel({ corners: c }, { layer: this.layerNow, ...this.states() })]) : false;
  }
  /** Flip U or V, over the same image. */
  async flip(axis: 'u' | 'v'): Promise<boolean> {
    const c = this.corners();
    return c ? this.commit(TEXT.surface.uv.steps.flip, [api.flipUVs({ corners: c }, axis, { layer: this.layerNow, ...this.states() })]) : false;
  }
  /** A quarter turn (back: clockwise), over the same image. */
  async rotate90(back = false): Promise<boolean> {
    const c = this.corners();
    return c ? this.commit(TEXT.surface.uv.steps.rotate90, [api.transformUV(this.viewNow.sel, { rotateDeg: back ? -90 : 90, ...this.shape(), target: { corners: c }, pivot: 'bounds', layer: this.layerNow, keepLook: false, ...(this.sameInAllStates ? { allStates: true } : {}) })]) : false;
  }

  /** The Effects layer's menu: ties the shown faces to `system` (null: none), as one step. */
  async setEffect(system: api.SystemName | null): Promise<boolean> {
    // The picked faces (review I5): with Sync on the view shows every face of the parts, so only those picked here
    // (or in the view) take it; with Sync off the faces shown are the 3D pick's.
    const sel = this.syncNow ? facesPicked(this.viewNow, this.picked) : this.viewNow.sel;
    if (!sel.length) {
      this.ctx.status(TEXT.surface.uv.noFaces);
      return false;
    }
    const name = system === null ? TEXT.surface.systems.none : TEXT.surface.systems[system];
    return this.commit(TEXT.surface.uv.steps.effect(name), [api.tieToSystem(sel, system)]);
  }

  /** The first row's Layout button: a menu with Save UV Layout as Image, and the same with the picture under the lines. */
  openLayout(at: Px): void {
    const m = TEXT.surface.layers.uvMenu, r = TEXT.surface.layers.rowMenu;
    const picked = this.row();
    const no = picked === null ? { plain: m.pick, picture: m.pick } : layoutWhy(this.ctx.session.host, picked);
    const c = (id: string, label: string, no: string | null) => ({ id, label, enabled: no === null, ...(no === null ? {} : { why: no }) });
    this.menu.show(this.element, at, m.title, [c('plain', r.layout, no.plain), c('picture', r.layoutPicture, no.picture)], (ch) => this.o.saveLayout?.(ch.id === 'picture'));
  }

  /** What is set once in a while, each entry with its tick. */
  openOptions(at: Px): void {
    this.menu.show(this.element, at, TEXT.surface.pane.options, optionChoices(this), (c) => {
      if (c.id === 'sync') this.sync = !this.sync;
      else if (c.id === 'lines') this.lines = !this.lines;
      else if (c.id === 'repeat') this.repeat = !this.repeat;
      else if (c.id === 'states') this.sameInAllStates = !this.sameInAllStates;
      else this.layer = this.layerNow === 'effect' ? 'base' : 'effect';
    });
  }

  /** Opens one of the editor's menus (Weld, Snap, Align, Flip and turn) at `at` in the editor, the pointer's place when left out. */
  openMenu(which: 'weld' | 'snap' | 'uv', at: Px = this.last): void {
    const m = TEXT.surface.uv.menus;
    const c = (id: string, label: string) => ({ id, label, enabled: true });
    const choices = which === 'weld' ? [c('weld', m.weld), c('stitch', m.stitch)] : which === 'snap' ? [c('texel', m.snapTexel)] : [c('alignAuto', m.alignAuto), c('alignU', m.alignU), c('alignV', m.alignV), c('flipU', m.flipU), c('flipV', m.flipV), c('rotate90', m.rotate90), c('rotateBack', m.rotateBack)];
    // Snap also takes the picked islands onto a strip of a trim sheet.
    const sheets = which === 'snap' ? stripSheets(this.ctx.session.host) : [];
    const strips = sheets.flatMap((s) => s.strips.map((x) => ({ id: `strip ${s.texture.id} ${x.id}`, name: x.name, texture: s.texture.id, strip: x.id, label: TEXT.surface.sheets.snapStrip(sheets.length > 1 ? `${s.texture.name}: ${x.name}` : x.name) })));
    for (const s of strips) choices.push(c(s.id, s.label));
    this.menu.show(this.element, at, which === 'weld' ? TEXT.actions['uv.weldMenu'] : which === 'snap' ? TEXT.actions['uv.snapMenu'] : TEXT.surface.uv.title, choices, (ch) => {
      const strip = strips.find((s) => s.id === ch.id);
      if (strip) return void this.snapStrip(strip.texture, strip.strip, strip.name);
      const run: Record<string, () => Promise<boolean>> = {
        weld: () => this.weld(), stitch: () => this.stitch(), texel: () => this.snap(), alignAuto: () => this.align('auto'), alignU: () => this.align('u'), alignV: () => this.align('v'),
        flipU: () => this.flip('u'), flipV: () => this.flip('v'), rotate90: () => this.rotate90(false), rotateBack: () => this.rotate90(true),
      };
      void run[ch.id]?.();
    });
  }

  /** The picked corners' islands moved and scaled evenly to fill a strip, as one step. */
  async snapStrip(texture: string, strip: string, name: string): Promise<boolean> {
    const c = this.corners();
    return c ? this.commit(TEXT.surface.sheets.steps.snap(name), [api.snapToStrip({ corners: c }, texture, strip)]) : false;
  }

  /** Runs one of the editor's actions (its keys, the registry's F3 entries). True when it is the editor's. */
  runAction(a: ActionId): boolean {
    switch (a) {
      case 'transform.move': return this.startTransform('move'), true;
      case 'transform.rotate': return this.startTransform('rotate'), true;
      case 'transform.scale': return this.startTransform('scale'), true;
      case 'view.frameAll': return this.frameAll(), true;
      case 'view.frameSelected': return this.frameSelected(), true;
      case 'select.all': return this.pickAll(true), true;
      case 'select.none': return this.pickAll(false), true;
      // While one looks there is nothing here to box.
      case 'select.box':
        if (this.stage === 'editing') {
          this.boxArmed = true;
          this.element.classList.add('box-armed');
        }
        return true;
      case 'uv.pin': return void this.pin(true), true;
      case 'uv.unpin': return void this.pin(false), true;
      case 'uv.stitch': return void this.stitch(), true;
      case 'uv.weldMenu': return this.openMenu('weld'), true;
      case 'uv.align': return void this.align('auto'), true;
      case 'uv.snapMenu': return this.openMenu('snap'), true;
      case 'uv.pickIsland': return this.pickIsland(this.last, false), true;
      case 'uv.modeCorners': return (this.mode = 'corners'), true;
      case 'uv.modeEdges': return (this.mode = 'edges'), true;
      case 'uv.modeIslands': return (this.mode = 'islands'), true;
      case 'uv.flip': case 'uv.rotate90': return this.openMenu('uv'), true;
      case 'uv.pan': return (this.panTool = !this.panToolNow), true;
      default: return false;
    }
  }

  // ---------------------------------------------------------------- keys and the pointer

  /**
   * A key press, offered by the Surface tab before the view's keys. While a move runs, every key is its own. With the
   * pointer over the editor, its layer comes first ('uv' over 'window'): its own keys and the window's G, R, S, A,
   * Alt+A and B run here; another window key (Ctrl+Z, Ctrl+S) goes on to the page; any other key stops here, so the
   * view's mode keys (X deletes parts in object mode) never act on a key meant for the editor.
   */
  key(e: KeyboardEvent): boolean {
    if (this.run) return this.run.key(e);
    if (this.menu.open && e.code === 'Escape') {
      this.menu.close();
      return true;
    }
    // Esc in the grid of pieces goes back to the rows.
    if (this.list.choosing && e.code === 'Escape' && (this.over || this.inside)) {
      this.list.choosing = false;
      return true;
    }
    // Esc turns the Pan button off from the header too; every other key needs the pointer over the canvas.
    if (!this.over && !(this.inside && this.panToolNow && e.code === 'Escape')) return false;
    const t = e.target as { tagName?: string; isContentEditable?: boolean } | null;
    if (t && !leavesKeys(e.target) && (t.tagName === 'INPUT' || t.tagName === 'SELECT' || t.tagName === 'TEXTAREA' || t.isContentEditable)) return false;
    if (e.code === 'Escape' && this.boxArmed) {
      this.boxArmed = false;
      this.element.classList.remove('box-armed');
      return true;
    }
    if (e.code === 'Escape' && this.panToolNow) {
      this.panTool = false;
      return true;
    }
    const a = actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, ['uv', 'window'], this.ctx.keymap());
    // The hand tool's key is held, not pressed: it repeats while down, and its release would press a focused button.
    if (a === 'uv.pan') {
      e.preventDefault();
      this.spaceNow = true;
      this.spaceCode = e.code;
      this.panClass();
      return true;
    }
    // While the strips are edited the keys are theirs; the faces' own do nothing.
    if (this.trim && (this.trim.key(e) || (a !== null && a !== 'uv.editor' && (a.startsWith('uv.') || OWN_KEYS.has(a))))) {
      e.preventDefault();
      return true;
    }
    if (a !== null && this.runAction(a)) {
      e.preventDefault();
      return true;
    }
    if (a === 'uv.unwrapMenu' || a === 'uv.pack' || a === 'uv.editor' || (a !== null && !a.startsWith('uv.'))) {
      // The registry's: Unwrap and Pack (Task 5 fills them), the editor's toggle, the window's keys.
      if (a.startsWith('uv.')) {
        e.preventDefault();
        this.ctx.actions.run(a, this.ctx.view.mode);
        return true;
      }
      return false;
    }
    if (/^(?:Shift|Control|Alt|Meta)(?:Left|Right)$/.test(e.code)) return false;
    e.preventDefault();
    return true;
  }

  private pxOf(e: { clientX: number; clientY: number }): Px {
    const r = this.canvas.element.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  }

  private listen(area: HTMLElement): void {
    const h = this;
    this.offs.push(...listenPointer({
      element: this.element,
      box: this.box,
      canvas: this.canvas,
      ctx: this.ctx,
      get over() { return h.over; }, set over(v) { h.over = v; },
      get inside() { return h.inside; }, set inside(v) { h.inside = v; },
      get last() { return h.last; }, set last(v) { h.last = v; },
      get run() { return h.run; }, set run(v) { h.run = v; },
      get press() { return h.press; }, set press(v) { h.press = v; },
      get drag() { return h.drag; }, set drag(v) { h.drag = v; },
      get dragButton() { return h.dragButton; }, set dragButton(v) { h.dragButton = v; },
      get boxArmed() { return h.boxArmed; }, set boxArmed(v) { h.boxArmed = v; },
      get spaceNow() { return h.spaceNow; },
      get panToolNow() { return h.panToolNow; },
      pxOf: (e) => this.pxOf(e),
      cancelGesture: () => this.cancelGesture(),
      lostFocus: () => this.lostFocus(),
      unhover: () => this.unhover(),
      hoverAt: (px) => this.hoverAt(px),
      clickAt: (px, mods) => this.clickAt(px, mods),
      boxPick: (b, how) => this.boxPick(b, how),
      pickIsland: (px, add, doubled, remove) => this.pickIsland(px, add, doubled, remove),
    }, area));
  }

  /** Nothing under the pointer: no island stands out, here or in the 3D view. */
  private unhover(): void {
    this.clearHover();
    this.pointAt(null);
  }
  private clearHover(): void {
    this.hover.show(null);
    this.canvas.setHover(null);
    if (this.underNote === null) return;
    this.underNote = null;
    this.underRun = false;
    this.showFigures();
  }

  /**
   * The island under the pointer, the one a click would take: bright here with every copy stacked on it, outlined in the
   * 3D view (Sync on or off), and the figures line says how many faces lie at that place.
   */
  hoverAt(px: Px): void {
    if (this.trim) return;
    if (this.stage === 'looking') return this.pointAt(this.under(px));
    if (this.layoutAt && px[0] >= this.layoutAt.right) {
      this.clearHover();
      return this.pointAt(this.under(px));
    }
    const v = this.viewNow;
    // What a click here took stays lit while the pointer stays in its place (uv-cycle.ts).
    const held = this.cycle.place(px, this.scope());
    let f: number;
    let note: string;
    if (held) {
      f = held.face;
      const u = TEXT.surface.uv;
      note = held.n > 1 ? `${held.all ? u.allTogether(held.n) : u.hereOf(held.i, held.n)} · ${u.clickAgain}` : u.hereOf(1, 1);
    } else {
      let under = facesUnder(v, this.canvas.toUv(px));
      const top = under.at(-1);
      if (top !== undefined) f = top;
      else {
        // As faceAt: off every face, the face of a corner in reach.
        const k = cornersAt(this.grid, this.canvas, px)[0];
        if (!k) {
          this.clearHover();
          return this.pointAt(this.layoutAt ? this.under(px) : null);
        }
        f = cornerOf(k)[0];
        under = facesUnder(v, v.faces[f]!.uvs[cornerOf(k)[1]]!);
      }
      note = TEXT.surface.uv.underPointer(Math.max(1, under.length));
    }
    this.pointAt(null);
    // Alone: one thing of several, not its copies. The first pick of Corners is all of them.
    this.canvas.setHover(f, held !== null && !held.all);
    if (note !== this.underNote || (held !== null) !== this.underRun) {
      this.underNote = note;
      this.underRun = held !== null;
      this.showFigures();
    }
    const of = this.islandOfFaces();
    let faces: UvView['faces'];
    let id: string;
    if (held?.all) {
      const mine = new Set(held.candidate.keys.map((k) => of[cornerOf(k)[0]]!).filter((i) => i >= 0));
      const lone = new Set(held.candidate.keys.map((k) => cornerOf(k)[0]).filter((x) => of[x]! < 0));
      faces = v.faces.filter((_, i) => mine.has(of[i]!) || lone.has(i));
      id = faces.map((x) => `${x.part}/${x.state ?? ''}/${x.face}`).join(',');
    } else {
      const isl = this.islandsNow[of[f]!];
      faces = isl ? v.faces.filter((_, i) => of[i] === of[f]) : [v.faces[f]!];
      id = isl?.id ?? faces.map((x) => `${x.part}/${x.state ?? ''}/${x.face}`).join(',');
    }
    this.hover.show(faces, id);
  }

  /** What the smoke reads (window.drydockTest.uvEditor): `islands`, the worker's uvIslands count for the faces shown, null until it answers. */
  state(): { corners: number; picked: number; faces: number; layer: api.UvLayer; draws: number; sel: api.UvSelection[]; hidden: api.UvSelection[]; islands: number | null } {
    return { corners: this.viewNow.faces.reduce((n, f) => n + f.uvs.length, 0), picked: this.picks.size, faces: this.viewNow.faces.length, layer: this.layerNow, draws: this.canvas.draws, sel: structuredClone([...this.viewNow.sel]) as api.UvSelection[], hidden: structuredClone([...this.hiddenSel]) as api.UvSelection[], islands: this.islandsFresh ? this.islandsNow.length : null };
  }

  /** The canvas, for the tests and the smoke. */
  get uvCanvas(): UvCanvas {
    return this.canvas;
  }

  /** Drops the renderer, the hover, the listeners; the element is emptied. */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.run?.cancel();
    this.menu.close();
    this.dropStrips();
    // What this pane lit goes out with it; what was kept lit stays.
    this.pointAt(null);
    for (const off of this.offs.splice(0)) off();
    this.hover.dispose();
    this.list.dispose();
    this.shapes.dispose();
    this.head.dispose();
    this.canvas.dispose();
    this.element.replaceChildren();
    if (shownEditor === this) shownEditor = null;
  }
}

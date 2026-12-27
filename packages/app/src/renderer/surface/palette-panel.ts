// SPDX-License-Identifier: MIT
// The Surface workspace's palette panel (design 2026-12-14 §6.3): the textures list, which is what the user works with
// (a thumbnail, the name, where it sits, how much of the ship shows it and what it costs; a click selects its faces, a drag
// onto the view puts it on the face under the pointer or on the selection when dropped there, a double click on the
// name renames it), the slots list under it (collapsed at first: the game's 15 entries, with Pin, Move, Merge, Free,
// Replace image and Show in game terms on a right click), the meters for the game's memory and compressed limits, and
// the tools: Add (from the library, a file or the clipboard), Apply, the repeat size and the switch that takes a
// whole part's overlays, effect faces and flat paint too (Task 3's ruling). New and Pack are for the heading over it
// (`heading`), which the tab places. In Detailing a click on a row opens its texture and selects nothing (`opens`).
//
// Every action is one undo step through the host, and every edit that redraws a picture carries the texture list's
// source images, read from the textures folder in one call (pre-flight ruling F3), so the app repacks from the sources,
// never from images already reduced in color. Merge, Move and Free say what they will do before they do it (one
// confirm); a refusal shows core's sentence. The panel asks the worker for nothing itself: the workspace asks for the
// palette report once per design change and calls refresh.
//
// Prior art: Blender's material slots list with Assign and Select, and its asset drag and drop onto an object in the
// viewport; Unity's texture import inspector (import-preview.ts).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import type { StatusFn } from '../status-message';
import { formatLength, parseLength } from '../units';
import { commitEditsOrReport, type WorkspaceContext } from '../workspaces';
import { FloatingMenu } from '../view/floating-menu';
import { icon } from '../icons';
import { ImageView, type ImageViewOpen } from './image-view';
import { slotImage, textureImage, type ImageSource } from './image-source';
import { ChosenTexture } from './chosen-texture';
import type { SurfaceControl } from './halves';
import { decodePicture, ImportPreview, importEdit, type ImportChoice, type PlacedImage, type Replacing } from './import-preview';
import { linkedEdits } from './linked-paint';
import { imageKind } from '../../shared/image-kind';
import { questions } from '../../shared/questions';
import { LibraryPicker, LibraryThumbs, rgbaUrl } from './library-picker';
import { meters } from './meters';
import { moreButton } from './more-button';
import { PackPreview } from './pack-preview';
import { hasPicture, paletteRow, slotPicture } from './palette-pictures';
import { pickedMeshes, pickedSlots } from './picked-meshes';
import { AtlasPreview } from './atlas-preview';
import { wholeFacesOf } from './face-pick';
import { pickedFaces } from './picked-faces';
import { holdRefreshes } from './refresh-hold';
import { gameTerms, slotMenu, slotRows, type SlotAction } from './slot-rows';
import { textureRows, type TextureRow } from './texture-rows';
import type { AtlasPlanView, PackPlanView } from '../../shared/doc-protocol';
import type { MenuChoice } from '../model/edit-menus';
import type { RowNote } from './paint/paint-screen';
import { noAnswer } from '../core-log';
import { grouped } from '../status-budget';

/** Where the face under the pointer of a part with states lives: its state, its index there, and whether every state's face list matches it face by face (triangle count and slot; never for a turret). */
export interface StateFace {
  state: number;
  face: number;
  sameInEvery: boolean;
}

/** The drag's data type: a texture id of the list. */
export const TEXTURE_DRAG = 'application/x-drydock-texture';

/** What the panel's actions need of the window; the page's own by default, a test's stand-ins otherwise. */
export interface PaletteDeps {
  host(): DocumentHost;
  status: StatusFn;
  /** One confirm, as a question box: the index of the button chosen. */
  ask(message: string, buttons: string[]): Promise<number>;
  /** The files named, read from the design's textures folder in one call (bridge.textureSources); missing ones left out. */
  readSources(files: readonly string[]): Promise<Record<string, Uint8Array>>;
  /** Takes back files placed in the textures folder for an edit that was refused (bridge.unplaceTexture). */
  unplace(files: readonly string[]): Promise<unknown>;
  /** The edit that used files placed in the textures folder was accepted (bridge.keepPlacedTexture). */
  keep(files: readonly string[]): void;
  /** Opens a picture in the full-size image view (image-view.ts). */
  view(o: ImageViewOpen): void;
  /** Closes the image view if one is open (the panel is going). */
  closeView(): void;
  /** RGBA pixels as a URL the view can show (a library texture's), or null when the page can't make one. */
  pixelsUrl(w: number, h: number, px: Uint8Array): string | null;
  /** The faces picked across parts at Faces level. Left out, edit mode's on its one part. */
  facePick?: { faces(): api.UvSelection[] };
  /** The texture picked, shared with whatever else works on it. Left out, the panel's own. */
  texture?: ChosenTexture;
  /** Layered textures (Surface C Task 18B): the row menu's extra entries, what they do, and a note on a row. Left out, none. */
  paint?: PalettePaint;
  /**
   * Edit Strips on a row's menu, for a texture that has strips in the notes (`has`), else Use as Trim Sheet: why texture `id` can't, or
   * null, and what opens it. Left out, neither.
   */
  trim?: { has(id: string): boolean; why(id: string): string | null; open(id: string): void };
  /** Whether a click on a row opens its texture and leaves the selection alone, in place of selecting its faces. Left out, it never does. */
  opens?(): boolean;
  /** Whether the user said that texture `id`, whose strips Drydock found, is no trim sheet: its row then counts none. Left out, never. */
  putAway?(id: string): boolean;
  /** What New makes besides a texture from a file. Left out, New has the file alone. */
  make?(what: Making): void;
}

/** What New opens a form for; a design color goes in the list of them at once. */
export type Making = 'trim' | 'screen' | 'text' | 'style' | 'color';
const MAKES: readonly Making[] = ['trim', 'screen', 'text', 'style', 'color'];

/** What the palette's rows take from the layers' side: Start Layers and the layout image in the row menu, and a file another program changed. */
export interface PalettePaint {
  rowMenu(id: string): MenuChoice<'startLayers' | 'layout' | 'layoutPicture'>[];
  runRow(choice: 'startLayers' | 'layout' | 'layoutPicture', id: string): Promise<void>;
  /** The mark on texture `id`'s row for a file another program changed, with the question and its answers; null when none. */
  rowNote(id: string): RowNote | null;
}

/** The side a library texture is asked for in the image view: past every one of the game's, the largest of which are 256 x 8192, so it comes at its own full size. */
export const LIBRARY_FULL_PX = 8192;

// ------------------------------------------------------------------ the actions (tested without a page)

/**
 * The texture list's source PNGs by texture id: every texture whose source is a file in the textures folder, read in one
 * call. A file that is gone is left out, and core falls back to the stored image (and says so). A texture on no slot has no
 * stored image: for one whose file is gone, the copy kept beside it is given (its `original`, when that is a PNG).
 */
export async function sourcesById(d: Pick<PaletteDeps, 'host' | 'readSources'>): Promise<Record<string, Uint8Array>> {
  const h = d.host();
  const byFile = new Map<string, string[]>();
  const spares = new Map<string, string>();
  // A file core holds as an unsaved image (Surface B) isn't read: core reads its own first (R15), and a file of that
  // name on disk is one an earlier save left, not this picture.
  const unsaved = h.companion.surface?.unsaved ?? {};
  for (const t of api.surfaceOf(h.design, h.companion).textures) {
    if (!('file' in t.source) || Object.hasOwn(unsaved, t.source.file)) continue;
    const ids = byFile.get(t.source.file) ?? [];
    ids.push(t.id);
    byFile.set(t.source.file, ids);
    const spare = t.place ? undefined : t.source.original;
    if (spare !== undefined && /\.png$/i.test(spare) && !Object.hasOwn(unsaved, spare)) spares.set(t.id, spare);
  }
  if (!byFile.size) return {};
  const read = await d.readSources([...new Set([...byFile.keys(), ...spares.values()])]);
  const out: Record<string, Uint8Array> = {};
  for (const [file, ids] of byFile) {
    for (const id of ids) {
      const bytes = read[file] ?? read[spares.get(id) ?? ''];
      if (bytes instanceof Uint8Array) out[id] = bytes;
    }
  }
  return out;
}

/**
 * The status line for faces whose repeats were made higher or lower, so a texture of another shape keeps its
 * proportions (core's applyTexture note); null when no face was. commitEditsOrReport's `say`, for each edit that puts a
 * texture on faces.
 */
export function proportionsLine(notes: readonly string[]): string | null {
  const n = notes.reduce((a, x) => a + Number(/(\d+) faces? kept the texture's proportions: /.exec(x)?.[1] ?? 0), 0);
  return n ? TEXT.surface.proportionsKept(n) : null;
}

/** So many faces may be laid again without a question. */
const FEW_FACES = 8;
/** Which faces these are, whatever the include-all switch says of them. */
const facesKey = (faces: readonly api.UvSelection[]): string => JSON.stringify(faces.map((x) => [x.part, x.state ?? null, x.faces ?? 'all']));

/** Puts `texture` on `faces` as one step named after it (applyTexture, with the sources for an automatic repack). False when nothing was done. */
export async function applyToFaces(d: PaletteDeps, faces: readonly api.UvSelection[], texture: api.ApplySource, name: string, o: { size?: number } = {}): Promise<boolean> {
  if (!faces.length) {
    d.status(TEXT.surface.pickFirst, 'problem');
    return false;
  }
  const sources = await sourcesById(d);
  const h = d.host();
  return (await commitEditsOrReport(h, TEXT.surface.steps.apply(name), linkedEdits(h.companion, [api.applyTexture(faces, texture, { ...o, sources })]), d.status, proportionsLine)) === null;
}

/** Renames texture `id` as one step; an empty or unchanged name does nothing. */
export async function renameTo(d: Pick<PaletteDeps, 'host' | 'status'>, id: string, from: string, name: string): Promise<boolean> {
  const to = name.trim();
  if (to === '' || to === from) return false;
  return (await commitEditsOrReport(d.host(), TEXT.surface.steps.rename(to), [api.renameTexture(id, to)], d.status)) === null;
}

/**
 * A slot action from the slots list's menu: Pin and Unpin at once; Move, Merge and Free after one confirm saying what
 * they will do, then as one step (Merge and Free with the source images). A refusal shows core's sentence. False when
 * nothing was done.
 */
export async function slotEdit(d: PaletteDeps, action: Exclude<SlotAction, 'view' | 'replace' | 'gameTerms'>, slot: number, o: { target?: number; faces?: number; lent?: boolean } = {}): Promise<boolean> {
  const t = TEXT.surface;
  const run = async (label: string, edit: () => Promise<api.Edit>): Promise<boolean> => (await commitEditsOrReport(d.host(), label, [await edit()], d.status)) === null;
  // The button says what it does.
  const confirm = async (message: string, yes: string): Promise<boolean> => (await d.ask(message, [yes, t.confirm.no])) === 0;
  switch (action) {
    case 'pin':
      return run(t.steps.pin(slot), async () => api.pinSlot(slot, true));
    case 'unpin':
      return run(t.steps.unpin(slot), async () => api.pinSlot(slot, false));
    case 'move': {
      const to = o.target;
      if (to === undefined || to === slot || !(await confirm(t.confirm.move(slot, to), t.confirm.yes.move))) return false;
      return run(t.steps.move(slot, to), async () => api.moveSlot(slot, to));
    }
    case 'merge': {
      const into = o.target;
      if (into === undefined || into === slot || !(await confirm(t.confirm.merge(slot, into), t.confirm.yes.merge))) return false;
      return run(t.steps.merge(slot, into), async () => api.mergeSlots(slot, into, { sources: await sourcesById(d) }));
    }
    case 'free': {
      // A slot faces still use becomes a merge: its faces go to the slot named (the design's rule, §5), then it is freed.
      const faces = o.faces ?? 0;
      if (faces > 0) {
        const into = o.target;
        if (into === undefined || into === slot || !(await confirm(t.confirm.freeInto(slot, into, faces), t.confirm.yes.free))) return false;
        return run(t.steps.free(slot), async () => api.freeSlot(slot, { into, sources: await sourcesById(d) }));
      }
      if (!(await confirm(o.lent ? t.confirm.freeLent(slot) : t.confirm.free(slot), t.confirm.yes.free))) return false;
      return run(t.steps.free(slot), async () => api.freeSlot(slot, { sources: await sourcesById(d) }));
    }
  }
}

/**
 * Pack: asks core what it would do with the source images (planPack, in the worker), shows it (`show`, Pack's preview),
 * and only on yes packs as one step with the same sources. A refusal ("nothing to pack") is shown as core's sentence.
 */
export async function packNow(d: PaletteDeps, show: (plan: PackPlanView) => Promise<boolean>, opts: { maxSheetPx?: number } = {}): Promise<boolean> {
  const sources = await sourcesById(d);
  const a = await d.host().planPack(sources, opts);
  if (!a.ok) {
    if ('refused' in a) d.status(a.refused, 'problem');
    return false;
  }
  if (!(await show(a.plan))) return false;
  return (await commitEditsOrReport(d.host(), TEXT.surface.steps.pack, [api.packPalette({ ...opts, sources })], d.status)) === null;
}

/**
 * Atlas into One Sheet (Surface B Task 5): asks core what the atlas of `target` (faces, or texture ids) would do with
 * the source images (planAtlas, in the worker), shows it (`show`, the atlas preview), and only on yes makes one
 * atlasTextures with the same sources, as one step. A refusal is shown as core's sentence.
 */
export async function atlasNow(d: PaletteDeps, target: readonly api.UvSelection[] | { readonly textures: readonly string[] }, show: (plan: AtlasPlanView) => Promise<boolean>): Promise<boolean> {
  const sources = await sourcesById(d);
  const a = await d.host().planAtlas(target, sources, {});
  if (!a.ok) {
    if ('refused' in a) d.status(a.refused, 'problem');
    return false;
  }
  if (!(await show(a.plan))) return false;
  return (await commitEditsOrReport(d.host(), TEXT.surface.uv.atlas.step, [api.atlasTextures(target, { sources })], d.status)) === null;
}

/**
 * What a texture row's Atlas into One Sheet takes (review M5, N4): the row's texture, and with faces picked each face's
 * own texture: the piece its UVs lie in on a shared sheet (core's faceTextures), or the list's texture of a slot holding
 * one alone (a library texture). Never every piece of a sheet the faces don't show.
 */
export function atlasTarget(d: api.Design, c: api.Companion, id: string, faces: readonly api.UvSelection[]): { textures: string[] } {
  const ids = new Set<string>([id]);
  if (faces.length) {
    try {
      for (const t of api.faceTextures(d, c, faces)) ids.add(t.id);
    } catch (err) {
      // A selection core can't read: the atlas names it when it reads the faces.
      noAnswer("the picked faces' textures", err);
    }
    const slots = pickedSlots(pickedMeshes(d, faces));
    // A slot holding no picture (a library texture): its list texture, placed whole.
    for (const t of api.surfaceOf(d, c).textures) if (t.place && !t.place.rect && slots.has(t.place.slot) && !hasPicture(d, t.place.slot)) ids.add(t.id);
  }
  return { textures: [...ids] };
}

/**
 * A texture row's right-click menu: View image (grayed with its reason when the row has no picture to show), Replace
 * image… (pictures only), Rename, Atlas into One Sheet (Surface B Task 5), and Free Its Slot where no face shows what is on
 * the slot. `view` is what View image would open, `slots` the report's.
 */
export function rowMenu(row: Pick<TextureRow, 'kind' | 'slot' | 'used'>, view: ImageSource, slots: api.PaletteReport['slots']): MenuChoice<'view' | 'replace' | 'rename' | 'atlas' | 'free'>[] {
  const m = TEXT.surface.rowMenu;
  const on = row.slot === null ? undefined : slots.find((s) => s.slot === row.slot);
  // The game's own textures are no pictures in the ship: freed, one would only lose its place, and couldn't be put on again.
  const kept = !on ? m.freeNoSlot : row.used ? m.freeInUse : on.faces > 0 ? m.freeShared : on.size === null ? m.freeGame : null;
  return [
    { id: 'view', label: m.view, enabled: view.kind !== 'none', ...(view.kind === 'none' ? { why: view.why } : {}) },
    { id: 'replace', label: m.replace, enabled: row.kind === 'image' },
    { id: 'rename', label: m.rename, enabled: true },
    { id: 'atlas', label: TEXT.surface.uv.atlas.menu, enabled: true, separator: true, why: TEXT.surface.uv.atlas.menuTip },
    { id: 'free', label: m.free, enabled: kept === null, ...(kept === null ? {} : { why: kept }) },
  ];
}

/**
 * Commits `edit` as one step; when core refuses it, the files placed in the textures folder for it (`created`) are
 * taken back, so a refusal leaves nothing behind. True when the step was made.
 */
export async function commitPlaced(d: PaletteDeps, label: string, edit: api.Edit, created: readonly string[]): Promise<boolean> {
  const h = d.host();
  const r = await commitEditsOrReport(h, label, linkedEdits(h.companion, [edit]), d.status, proportionsLine);
  if (r !== null && created.length) await d.unplace(created);
  // Accepted: main hears the files are the list's now, so it never takes them back.
  if (r === null && created.length) d.keep(created);
  return r === null;
}

/** Replace image…: texture `id` shows the placed picture at the preview's depth, its PNG and original named, with the sources. */
export function replaceEdit(id: string, c: ImportChoice, img: PlacedImage, sources: Readonly<Record<string, Uint8Array>>): api.Edit {
  return api.replaceTextureImage(id, img.png, { depth: c.depth, dither: c.dither, file: img.file, ...(img.original !== undefined ? { original: img.original } : {}), sources });
}

/**
 * Where a texture dropped on the view goes, and what to say: on the selection when dropped on a picked part (or a
 * picked face in edit mode); else on the face under the pointer. On a door, gear, lift or turret that face is found in
 * its state (`stateOf`): when every state's face list matches face by face (a door made by moving one mesh), the
 * same face in every state; else that state alone, and the note says the others are unchanged. Null over nothing, or over a face
 * that can't be found (the note says so). `wholeOf` gives the rest of the face as the user has it.
 */
export function dropFaces(
  hit: { part: number; face: number } | null,
  picked: readonly api.UvSelection[],
  stateOf: (part: number, face: number) => StateFace | null | undefined,
  wholeOf: (part: number, state: number | undefined, face: number) => number[] = (_part, _state, face) => [face],
  nameOf: (part: number, state: number) => string | null = () => null,
): { faces: api.UvSelection[]; note: string | null } | null {
  if (!hit) return null;
  const onPick = picked.some((s) => s.part === hit.part && (s.faces === undefined || s.faces === 'all' || s.faces.includes(hit.face)));
  if (onPick) return { faces: [...picked], note: null };
  const st = hit.face < 0 ? null : stateOf(hit.part, hit.face);
  if (st === undefined) return { faces: [{ part: hit.part, faces: wholeOf(hit.part, undefined, hit.face) }], note: null };
  if (st === null) return { faces: [], note: TEXT.surface.drop.noFace };
  const faces = wholeOf(hit.part, st.state, st.face);
  if (st.sameInEvery) return { faces: [{ part: hit.part, faces, state: 'all' }], note: TEXT.surface.drop.everyState };
  return { faces: [{ part: hit.part, faces, state: st.state }], note: TEXT.surface.drop.oneState(nameOf(hit.part, st.state)) };
}

/** The largest picture file a drop takes: the 64 MB main keeps to for every picture it reads. */
export const MAX_DROP_BYTES = 64 * 1024 * 1024;

/** A dropped file as a picture to import, or why not (main's read rules: a PNG, JPEG or WebP of at most 64 MB). */
export async function droppedPicture(f: { name: string; size: number; arrayBuffer(): Promise<ArrayBuffer> }): Promise<{ ok: true; name: string; bytes: Uint8Array } | { ok: false; reason: string }> {
  if (f.size > MAX_DROP_BYTES) return { ok: false, reason: TEXT.reference.tooBig(f.name) };
  const bytes = new Uint8Array(await f.arrayBuffer());
  if (imageKind(bytes) === null) return { ok: false, reason: TEXT.reference.notImage(f.name) };
  return { ok: true, name: f.name, bytes };
}

/** The picture files a drag holds: its Files. */
const filesOf = (e: DragEvent): File[] => [...(e.dataTransfer?.files ?? [])];
const holdsFiles = (e: DragEvent): boolean => e.dataTransfer?.types.includes('Files') === true;

// ------------------------------------------------------------------ the panel

/** Whether the slots list is open, kept while the window is open: it starts collapsed. */
let slotsOpen = false;
/** The include-all switch, kept while the window is open. */
let includeAll = false;
/** The repeat size the user last typed, in feet; null: the list's repeatSize, else 2 of the user's units. */
let typed: { host: DocumentHost; ft: number } | null = null;

/** A picture more than three times as high as wide fills the thumbnail squeezed, so that one sees its strips and not a sliver. */
function squeezeTall(thumb: HTMLElement, size: readonly number[] | null | undefined): void {
  if (size && size[1]! > 3 * size[0]!) thumb.style.backgroundSize = '100% 100%';
}

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string, text?: string): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};


export class PalettePanel {
  readonly element: HTMLElement;
  /** The slots list and the meters: under the textures, or where the tab puts them. */
  readonly costs: HTMLElement;
  /** New and Pack, for the heading over the list. */
  readonly heading: readonly HTMLElement[];
  /** Its controls by the half of the tab they stand in (halves.ts). */
  readonly parts: Partial<Record<SurfaceControl, HTMLElement[]>>;
  private readonly deps: PaletteDeps;
  private readonly menu = new FloatingMenu();
  private readonly thumbs: LibraryThumbs;
  private readonly picker: LibraryPicker;
  private readonly importer: ImportPreview;
  private readonly packer: PackPreview;
  private readonly atlasPreview: AtlasPreview;
  private readonly texList: HTMLElement;
  private readonly slotList: HTMLElement;
  private readonly slotHead: HTMLButtonElement;
  private readonly meterBox: HTMLElement;
  private readonly sizeField: HTMLInputElement;
  private report: api.PaletteReport | null = null;
  /** The texture in use: Apply puts it on the selection. */
  private readonly texture: ChosenTexture;
  private readonly offChosen: () => void;
  /** The first report since the panel was made or another design opened: the picked row is brought into sight then. */
  private first = true;
  /** The design a texture row is being dragged from. */
  private draggedIn: DocumentHost | null = null;
  /** The image view this panel opens pictures in; closed with the panel. */
  private readonly imageView = new ImageView();
  /** How many View images were asked for: an answer to an older one is dropped. */
  private viewAsked = 0;
  private disposed = false;

  /** The texture row picked now, or null: the UV editor follows it. */
  get chosen(): string | null {
    return this.texture.now;
  }
  /** Calls `fn` when the picked row changes or goes (its texture left the list). Returns the call that stops it. */
  onChosenChange(fn: () => void): () => void {
    return this.texture.onChange(fn);
  }
  /** Each slot thumbnail's URL with the image bytes it shows: revoked when the slot's image changes, the slot's row goes or the panel closes. */
  private readonly slotUrls = new Map<number, { png: Uint8Array; url: string }>();

  constructor(private readonly ctx: WorkspaceContext, parent: HTMLElement, deps?: Partial<PaletteDeps>) {
    this.deps = {
      host: () => ctx.session.host,
      status: ctx.status,
      ask: (message, buttons) => window.drydock.ask({ message, buttons, cancelId: buttons.length - 1 }),
      readSources: (files) => window.drydock.textureSources(files),
      unplace: (files) => window.drydock.unplaceTexture(files),
      keep: (files) => window.drydock.keepPlacedTexture(files),
      view: (o) => this.imageView.open(o),
      closeView: () => this.imageView.close(),
      pixelsUrl: rgbaUrl,
      ...deps,
    };
    this.texture = this.deps.texture ?? new ChosenTexture(() => this.deps.host());
    this.offChosen = this.texture.onChange(() => {
      for (const r of this.texList.querySelectorAll<HTMLElement>('.tex-row')) r.classList.toggle('on', r.dataset.texture === this.chosen);
    });
    const t = TEXT.surface;
    this.thumbs = new LibraryThumbs((id, max) => this.deps.host().libraryTexture(id, max));
    this.picker = new LibraryPicker(this.thumbs);
    this.importer = new ImportPreview((src, opts) => this.deps.host().previewImage(src, opts));
    this.packer = new PackPreview(() => this.names());
    this.atlasPreview = new AtlasPreview(() => this.names());

    this.element = el('div', 'palette');
    this.element.id = 'palette';
    // The tools: Add and Apply; the repeat size and the include-all switch under them.
    const tools = el('div', 'pal-tools');
    const add = el('button', '', t.add.button);
    add.type = 'button';
    add.title = t.add.tip;
    add.prepend(icon('plus'));
    add.addEventListener('click', () => this.addMenu(add));
    const apply = el('button', '', t.apply);
    apply.type = 'button';
    apply.title = t.applyTip;
    apply.addEventListener('click', () => void this.applyChosen());
    const pack = el('button', '', t.pack);
    pack.type = 'button';
    pack.dataset.action = 'pack';
    pack.title = t.packTip;
    pack.addEventListener('click', () => void packNow(this.here(), (plan) => this.packer.open(plan)));
    tools.append(add, apply);
    const make = el('button', '', t.column.make.button);
    make.type = 'button';
    make.dataset.action = 'new';
    make.title = t.column.make.tip;
    make.setAttribute('aria-haspopup', 'menu');
    make.append(icon('chevron-down'));
    make.addEventListener('click', () => this.makeMenu(make));
    this.heading = [make, pack];
    const opts = el('div', 'pal-opts');
    const sizeLabel = el('label', '', t.size);
    sizeLabel.title = t.sizeTip;
    this.sizeField = el('input');
    this.sizeField.type = 'text';
    this.sizeField.className = 'size';
    this.sizeField.addEventListener('change', () => {
      const v = parseLength(this.sizeField.value, ctx.units());
      if (v !== null && v > 0) typed = { host: this.deps.host(), ft: v };
      this.showSize();
    });
    sizeLabel.append(this.sizeField);
    const allLabel = el('label', 'include-all');
    allLabel.title = t.includeAllTip;
    const all = el('input');
    all.type = 'checkbox';
    all.checked = includeAll;
    all.addEventListener('change', () => (includeAll = all.checked));
    allLabel.append(all, document.createTextNode(t.includeAll));
    opts.append(sizeLabel, allLabel);

    this.texList = el('div', 'tex-list');
    this.texList.setAttribute('role', 'list');
    const slots = el('section', 'slots');
    this.slotHead = el('button', 'gh');
    this.slotHead.type = 'button';
    this.slotHead.addEventListener('mousedown', (e) => e.preventDefault());
    this.slotHead.addEventListener('click', () => {
      slotsOpen = !slotsOpen;
      this.showSlotsOpen();
    });
    this.slotList = el('div', 'slot-list');
    slots.append(this.slotHead, this.slotList);
    this.meterBox = el('div', 'meters');
    const head = el('h3', '', t.texturesHead);
    this.element.append(tools, opts, head, this.texList);
    this.costs = el('div');
    this.costs.id = 'palette-costs';
    this.costs.append(slots, this.meterBox);
    // The tools' row goes with what it holds, and so does the list's own heading: in Detailing the one over the panel says Textures.
    this.parts = { add: [tools, head], apply: [apply], make: [make], pack: [pack], applyOptions: [opts] };
    parent.append(this.element, this.costs);
    // A picture file dropped on the panel comes in as Add › From file… does (on the selection when there is one); on a
    // texture's row it replaces that texture's image (the row takes the drop first).
    this.element.addEventListener('dragover', (e) => {
      if (!holdsFiles(e)) return;
      e.preventDefault();
      if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy';
    });
    this.element.addEventListener('drop', (e) => {
      if (!holdsFiles(e)) return;
      e.preventDefault();
      const row = (e.target as Element | null)?.closest?.<HTMLElement>('.tex-row')?.dataset.texture;
      void this.dropFiles(filesOf(e), row ?? null, null);
    });
    this.showSlotsOpen();
    this.showSize();
  }

  /**
   * Another design opened in the window. Its texture ids are the same tex-N for other textures, so nothing held by id
   * crosses: the open picture closes and one still on its way is dropped, the menu and the rows go (the new design's
   * come with its report), and the picked row stays with the old design while the new one's kept row is taken.
   */
  designChanged(): void {
    this.viewAsked++;
    this.deps.closeView();
    this.menu.close();
    this.texture.opened();
    this.first = true;
    this.report = null;
    for (const box of [this.texList, this.slotList, this.meterBox]) box.replaceChildren();
    this.freeSlotUrls();
    this.showSize();
  }

  private freeSlotUrls(): void {
    for (const u of this.slotUrls.values()) URL.revokeObjectURL(u.url);
    this.slotUrls.clear();
  }

  /**
   * What one action needs of the window, kept to the design it begins on: an action waits (for a dialog, a file, the
   * worker), and if another design opens meanwhile its edit goes to the closed one, which refuses it and says so.
   */
  private here(): PaletteDeps {
    const h = this.deps.host();
    return { ...this.deps, host: () => h };
  }

  /** Whether the design action `d` began on was closed while it waited; the status bar says so. */
  private gone(d: PaletteDeps): boolean {
    if (d.host() === this.deps.host()) return false;
    this.deps.status(TEXT.document.closedHost, 'problem');
    return true;
  }

  /** The texture list's names by id, for the slots list and Pack's words. */
  private names(): Map<string, string> {
    return new Map((this.report?.textures ?? []).map((x) => [x.id, x.name]));
  }

  /** The repeat size field: the size last typed, else the list's repeatSize, else 2 of the user's units. */
  private showSize(): void {
    const h = this.deps.host();
    const u = this.ctx.units();
    const stored = (() => {
      try {
        return api.surfaceOf(h.design, h.companion).repeatSize;
      } catch (err) {
        noAnswer('the repeat size', err);
        return null;
      }
    })();
    const ft = (typed?.host === h ? typed.ft : null) ?? stored ?? parseLength(`2 ${u}`, u) ?? 2;
    this.sizeField.value = formatLength(ft, u);
  }

  /**
   * What the Repeat field adds to an apply of a Surface (its width: the image's shape gives the height): nothing until the user types a size (the list's repeat size, or
   * 2, and usable UVs kept, as core decides); once typed, that size with the faces laid again, so the faces
   * show the size the field shows (core keeps usable UVs, in proportion, unless a projection is named). A size typed for another
   * design (the tab opened another since) counts as none, and one equal to the list's repeat size re-lays nothing.
   */
  private sizeOpt(): { size?: number; projection?: 'repeat' } {
    const h = this.deps.host();
    if (!typed || typed.host !== h) return {};
    let stored: number | null = null;
    try {
      stored = api.surfaceOf(h.design, h.companion).repeatSize;
    } catch (err) {
      noAnswer('the repeat size', err);
      stored = null;
    }
    if (stored !== null && Math.abs(stored - typed.ft) < 1e-9) return {};
    return { size: typed.ft, projection: 'repeat' };
  }

  private showSlotsOpen(): void {
    this.slotHead.replaceChildren(icon(slotsOpen ? 'chevron-down' : 'chevron-right'), document.createTextNode(TEXT.surface.slotsHead));
    this.slotHead.setAttribute('aria-expanded', String(slotsOpen));
    this.slotList.hidden = !slotsOpen;
  }

  /** Draws the rows again from the last report (a note on a row changed, or a guess was put away). */
  redraw(): void {
    if (this.report) this.refresh(this.report);
  }

  /** Draws the report: the textures list, the slots list and the meters. */
  refresh(r: api.PaletteReport): void {
    if (this.disposed) return;
    this.report = r;
    // The texture picked on the last visit comes back with the first report; one gone since is dropped.
    this.texture.listed((id) => r.textures.some((x) => x.id === id));
    const back = this.first ? this.chosen : null;
    this.first = false;
    const rows = textureRows(r, this.ctx.units(), (id) => this.deps.putAway?.(id) ?? false);
    // The list scrolls by itself, and stays where the user has it when its rows are made again.
    const at = this.texList.scrollTop;
    this.texList.replaceChildren(...(rows.length ? rows.map((row) => this.textureRow(row)) : [el('p', 'empty', TEXT.surface.empty)]));
    this.texList.scrollTop = at;
    if (back !== null) this.bringIntoList(back);
    const names = this.names();
    this.slotList.replaceChildren(...slotRows(r, names).map((s, i) => this.slotRow(s, r.slots[i]!)));
    // Thumbnails of slots no row shows now, or whose image changed (fillThumb made a new URL), are let go.
    const h = this.deps.host();
    const shown = new Set(rows.flatMap((row) => (row.slot === null ? [] : [row.slot])));
    for (const [slot, u] of this.slotUrls) {
      if (shown.has(slot) && slotPicture(h.design, slot) === u.png) continue;
      URL.revokeObjectURL(u.url);
      this.slotUrls.delete(slot);
    }
    const ms = meters(r);
    const used = el('p', 'used', TEXT.surface.meters.slots(r.used));
    this.meterBox.replaceChildren(
      ...ms.map((m) => {
        const box = el('div', `meter ${m.level}`);
        box.dataset.meter = m.id;
        box.title = m.tip;
        const bar = el('div', 'bar');
        const fill = el('div', 'fill');
        fill.style.width = `${Math.min(100, Math.max(0, m.share * 100))}%`;
        bar.append(fill);
        box.append(el('span', 'label', m.text), bar);
        return box;
      }),
      ...(r.compressed ? [] : [el('p', 'note', TEXT.surface.meters.noCompressed)]),
      used,
    );
    this.showSize();
  }

  private textureRow(row: TextureRow): HTMLElement {
    const r = el('div', 'tex-row');
    r.setAttribute('role', 'listitem');
    r.dataset.texture = row.id;
    r.classList.toggle('on', row.id === this.chosen);
    const tip = this.deps.opens?.() ? TEXT.surface.column.rowTip : TEXT.surface.rowTip;
    r.title = tip;
    r.draggable = true;
    r.addEventListener('dragstart', (e) => {
      this.draggedIn = this.deps.host();
      e.dataTransfer?.setData(TEXTURE_DRAG, row.id);
      if (e.dataTransfer) e.dataTransfer.effectAllowed = 'copy';
    });
    const thumb = el('div', 'thumb');
    this.fillThumb(thumb, row);
    // Double-click the picture to see it at full size; the name still renames.
    thumb.addEventListener('dblclick', (e) => {
      e.stopPropagation();
      void this.viewImage(row.id);
    });
    const name = el('span', 'name', row.name);
    name.addEventListener('dblclick', (e) => {
      e.stopPropagation();
      this.rename(name, row);
    });
    const place = el('span', 'place', row.place);
    const faces = el('span', 'faces', row.use);
    const cost = el('span', 'cost', row.cost);
    // A narrow column cuts these off: their tooltips say them whole.
    name.title = `${row.name}\n${tip}`;
    place.title = row.place;
    faces.title = row.use;
    cost.title = row.cost === TEXT.surface.noCost ? TEXT.surface.noCostTip : row.cost;
    r.append(thumb, name, place, faces, cost);
    if (row.note) r.append(el('span', 'warn', row.note));
    // A file another program changed: the note, and a click answers it.
    const outside = this.deps.paint?.rowNote(row.id);
    if (outside) {
      const w = el('button', 'warn outside', outside.mark);
      w.type = 'button';
      w.title = outside.text;
      w.addEventListener('click', (e) => {
        e.stopPropagation();
        // As it is now: the question can have changed since the row was drawn.
        const now = this.deps.paint?.rowNote(row.id);
        if (now) this.menu.show(this.element, this.at(e), now.text, now.answers.map((a) => ({ id: a.id, label: a.label, enabled: true })), (c) => void now.answer(c.id));
      });
      r.append(w);
    }
    r.addEventListener('click', () => this.useRow(row.id));
    // The right-click menu, and the button at the row's end: Replace image… (by the texture's id, so a piece of a shared sheet is replaced alone) and Rename.
    const menu = (e: { readonly clientX: number; readonly clientY: number }): void => {
      const extra = this.deps.paint?.rowMenu(row.id) ?? [];
      const { trim } = this.deps, no = trim?.why(row.id) ?? null;
      const strips: MenuChoice<'trim'>[] = trim ? [{ id: 'trim', label: trim.has(row.id) ? TEXT.surface.column.texture.edit : TEXT.surface.sheets.picture.menu, enabled: no === null, ...(no === null ? {} : { why: no }) }] : [];
      this.menu.show(this.element, this.at(e), row.name, [...rowMenu(row, this.imageOf(row), this.report?.slots ?? []), ...strips, ...extra], (c) => {
        if (c.id === 'trim') return trim!.open(row.id);
        if (extra.some((x) => x.id === c.id)) void this.deps.paint!.runRow(c.id as 'startLayers' | 'layout' | 'layoutPicture', row.id);
        else if (c.id === 'view') void this.viewImage(row.id);
        else if (c.id === 'replace') void this.replaceImage(row.id, row.name);
        else if (c.id === 'atlas') void this.atlas(row.id);
        else if (c.id === 'free') void this.freeTexture(row.id);
        else this.rename(name, row);
      });
    };
    r.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      menu(e);
    });
    r.append(moreButton(TEXT.surface.more(row.name), menu));
    return r;
  }

  /** What View image would open for texture row `row`. */
  private imageOf(row: TextureRow): ImageSource {
    const h = this.deps.host();
    return textureImage(h.design, h.companion, row, this.report?.slots ?? []);
  }

  /** Free Its Slot on texture `id`, which no face shows: asks, then one step. False when nothing was done. */
  async freeTexture(id: string): Promise<boolean> {
    const row = this.report ? textureRows(this.report, this.ctx.units()).find((r) => r.id === id) : undefined;
    if (!row || row.slot === null) return false;
    return slotEdit(this.here(), 'free', row.slot);
  }

  /** View image on texture `id`: its picture at full size in the image view, or the reason there is none. */
  async viewImage(id: string): Promise<boolean> {
    const row = this.report ? textureRows(this.report, this.ctx.units()).find((r) => r.id === id) : undefined;
    if (!row) return false;
    return this.showSource(row.name, this.imageOf(row));
  }

  /** View image on slot `slot` of the slots list: what it holds, a sheet whole. */
  async viewSlot(slot: number): Promise<boolean> {
    const s = this.report?.slots[slot];
    if (!s) return false;
    return this.showSource(TEXT.surface.slotLabel(slot), slotImage(this.deps.host().design, s));
  }

  /** Opens `src` in the image view as `name`; what the view makes for it is freed when it closes, and the panel's thumbnail URLs are never passed. */
  private async showSource(name: string, src: ImageSource): Promise<boolean> {
    const t = TEXT.surface.imageView;
    const asked = ++this.viewAsked;
    // After an await the panel may be gone (another tab or design) or a newer View image asked for: the answer is dropped.
    const stale = (): boolean => this.disposed || asked !== this.viewAsked;
    if (src.kind === 'none') {
      this.deps.status(src.why, 'note');
      return false;
    }
    const cant = (): false => {
      this.deps.status(t.cantRead(name), 'problem');
      return false;
    };
    const ownUrl = (png: Uint8Array): string => URL.createObjectURL(new Blob([png as Uint8Array<ArrayBuffer>], { type: 'image/png' }));
    if (src.kind === 'slot') {
      const url = ownUrl(src.png);
      this.deps.view({ title: name, url, size: src.size, depth: src.depth, rect: src.rect, onClose: () => URL.revokeObjectURL(url) });
      return true;
    }
    if (src.kind === 'library') {
      const a = await this.deps.host().libraryTexture(src.id, LIBRARY_FULL_PX);
      if (stale()) return false;
      if (!a.ok) return cant();
      const url = this.deps.pixelsUrl(a.w, a.h, a.px);
      if (!url) return cant();
      this.deps.view({ title: name, url, size: [a.w, a.h], depth: null, rect: null });
      return true;
    }
    const bytes = (await this.deps.readSources([src.file]))[src.file];
    if (stale()) return false;
    if (!bytes) return cant();
    let size: [number, number];
    try {
      size = api.pngSize(bytes);
    } catch {
      return cant();
    }
    const url = ownUrl(bytes);
    this.deps.view({ title: name, url, size, depth: null, rect: null, onClose: () => URL.revokeObjectURL(url) });
    return true;
  }

  /** Slot `slot`'s thumbnail URL for `png`: made once while the slot shows those bytes; the one it held before is revoked. */
  private slotUrl(slot: number, png: Uint8Array): string {
    const had = this.slotUrls.get(slot);
    if (had && had.png === png) return had.url;
    if (had) URL.revokeObjectURL(had.url);
    const url = URL.createObjectURL(new Blob([png as Uint8Array<ArrayBuffer>], { type: 'image/png' }));
    this.slotUrls.set(slot, { png, url });
    return url;
  }

  /** A row's thumbnail: its slot's image (a sheet piece shown alone), or its library texture's. */
  private fillThumb(box: HTMLElement, row: TextureRow): void {
    const h = this.deps.host();
    let lib: number | null = null;
    if (row.slot !== null) {
      const shown = paletteRow(h.design, row.slot);
      const png = shown?.shows === 'image' ? slotPicture(h.design, row.slot) : null;
      if (png) {
        const url = this.slotUrl(row.slot, png);
        if (row.rect && shown?.size) {
          const [sw, sh] = shown.size;
          const [x, y, w, hh] = row.rect;
          Object.assign(box.style, {
            backgroundImage: `url(${url})`,
            backgroundSize: `${(sw / w) * 100}% ${(sh / hh) * 100}%`,
            backgroundPosition: `${w < sw ? (x / (sw - w)) * 100 : 0}% ${hh < sh ? (y / (sh - hh)) * 100 : 0}%`,
          });
        } else {
          box.style.backgroundImage = `url(${url})`;
          squeezeTall(box, shown?.size);
        }
        return;
      }
      if (shown?.shows === 'library' || shown?.shows === 'plate') lib = shown.library;
    } else {
      const t = api.surfaceOf(h.design, h.companion).textures.find((x) => x.id === row.id);
      if (t && 'library' in t.source) lib = t.source.library;
    }
    if (lib !== null) {
      squeezeTall(box, api.TEXTURE_LIBRARY[lib]?.size);
      void this.thumbs.url(lib).then((url) => {
        if (url) box.style.backgroundImage = `url(${url})`;
      });
    }
  }

  /** Scrolls the textures list, and nothing around it, so that texture `id`'s row shows. */
  private bringIntoList(id: string): void {
    const r = [...this.texList.children].find((x) => (x as HTMLElement).dataset.texture === id)?.getBoundingClientRect();
    const box = this.texList.getBoundingClientRect();
    if (!r) return;
    if (r.top < box.top) this.texList.scrollTop -= box.top - r.top;
    else if (r.bottom > box.bottom) this.texList.scrollTop += r.bottom - box.bottom;
  }

  /** Picks texture `id`'s row, as a click on it does, but leaves the selection as it is. */
  choose(id: string): void {
    this.texture.set(id);
  }

  /** What the last click on a row picked, as `faces` names it, and how many faces of it show the row's texture; `parts`: how many whole parts, 0 for faces. */
  private byRow: { readonly host: DocumentHost; readonly id: string; readonly faces: string; readonly count: number; readonly parts: number } | null = null;

  /** Whether something is picked that no click on a row picked: the user's own pick, which such a click leaves alone. */
  private ownPick(): boolean {
    const edit = this.ctx.view.edit;
    const some = edit.on && edit.part !== null && edit.selection ? edit.selection.picked.length > 0 : this.ctx.selection.ids.length > 0;
    if (!some) return false;
    const r = this.byRow;
    return !r || r.host !== this.deps.host() || r.faces !== facesKey(this.faces());
  }

  /**
   * A click on a row: it becomes the one Apply uses. Its faces are selected too (facesWhere), unless the user has a pick
   * of their own. The panels that follow rebuild once. Where a click opens the texture, looking at it selects nothing.
   */
  private useRow(id: string): void {
    if (this.deps.opens?.()) return this.choose(id);
    holdRefreshes(() => this.useRowNow(id));
  }

  private useRowNow(id: string): void {
    const keep = this.ownPick();
    this.choose(id);
    if (keep) return;
    const h = this.deps.host();
    let found: api.UvSelection[] = [];
    try {
      found = api.facesWhere(h.design, h.companion, { texture: id });
    } catch (err) {
      this.deps.status(err instanceof Error ? err.message : String(err), 'problem');
      return;
    }
    const edit = this.ctx.view.edit;
    if (edit.on && edit.part !== null && edit.selection) {
      const faces = found.filter((s) => s.part === edit.part).flatMap((s) => (Array.isArray(s.faces) ? s.faces : []));
      edit.setMode('faces');
      // On a body that keeps its lines the areas they lie on.
      edit.selection?.setMany(edit.selection.ofStored?.(faces) ?? faces, 'replace');
      this.byRow = { host: h, id, faces: facesKey(this.faces()), count: faces.length, parts: 0 };
      return;
    }
    const parts = [...new Set(found.map((s) => s.part))];
    this.ctx.selection.setMany(parts, 'replace');
    this.byRow = { host: h, id, faces: facesKey(this.faces()), count: found.reduce((n, s) => n + (Array.isArray(s.faces) ? s.faces.length : 0), 0), parts: parts.length };
  }

  /** Renames in place: the name becomes a field; Enter or leaving it sends one renameTexture, Esc puts it back. */
  private rename(name: HTMLElement, row: TextureRow): void {
    const field = el('input', 'rename');
    field.type = 'text';
    field.value = row.name;
    field.setAttribute('aria-label', TEXT.surface.renameLabel(row.name));
    const d = this.here();
    let done = false;
    const end = (send: boolean): void => {
      if (done) return;
      done = true;
      field.replaceWith(name);
      // Taken off the page because another design opened: the name was for the old one's texture.
      if (send && d.host() === this.deps.host()) void renameTo(d, row.id, row.name, field.value);
    };
    field.addEventListener('keydown', (e) => {
      e.stopPropagation(); // the view's keys stay out of the field
      if (e.key === 'Enter') end(true);
      else if (e.key === 'Escape') end(false);
    });
    field.addEventListener('blur', () => end(true));
    name.replaceWith(field);
    field.focus();
    field.select();
  }

  private slotRow(s: ReturnType<typeof slotRows>[number], slot: api.PaletteReport['slots'][number]): HTMLElement {
    const r = el('div', `slot-row${s.free ? ' free' : ''}`);
    r.dataset.slot = String(s.slot);
    r.title = TEXT.surface.slotTip;
    r.append(el('span', 'num', s.label), el('span', 'pin', s.pinned ? TEXT.surface.pinned : ''), el('span', 'holds', s.holds), el('span', 'size', s.size), el('span', 'faces', s.faces), el('span', 'cost', s.cost));
    r.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      this.slotMenuAt(slot, this.at(e, this.costs));
    });
    r.append(moreButton(TEXT.surface.more(s.label), (at) => this.slotMenuAt(slot, this.at(at, this.costs))));
    return r;
  }

  /** Where `e` is, in pixels from the top left of `box`, the panel when left out (the menus open there). */
  private at(e: { readonly clientX: number; readonly clientY: number }, box: HTMLElement = this.element): [number, number] {
    const b = box.getBoundingClientRect();
    return [e.clientX - b.left, e.clientY - b.top];
  }

  private slotMenuAt(slot: api.PaletteReport['slots'][number], px: [number, number]): void {
    const r = this.report;
    if (!r) return;
    const entries = slotMenu(slot, r.slots);
    this.menu.show(this.costs, px, TEXT.surface.slotLabel(slot.slot), entries.map((m) => ({ id: m.action, label: m.label, enabled: m.enabled, ...(m.why ? { why: m.why } : {}) })), (c) => {
      const action = c.id as SlotAction;
      if (action === 'view') return void this.viewSlot(slot.slot);
      const entry = entries.find((m) => m.action === action)!;
      if (entry.targets) {
        // Move to, Merge into, and Free on a slot faces use: a second menu of the slots to go to.
        this.menu.show(this.costs, px, entry.label, entry.targets.map((n) => ({ id: String(n), label: TEXT.surface.slotLabel(n), enabled: true })), (to) => {
          void slotEdit(this.here(), action as 'move' | 'merge' | 'free', slot.slot, { target: Number(to.id), faces: slot.faces });
        });
        return;
      }
      if (action === 'replace') {
        // Only a slot holding one texture (slotMenu): replaced by that texture's id.
        const id = slot.ids[0];
        if (id) void this.replaceImage(id, this.names().get(id) ?? id);
        return;
      }
      if (action === 'gameTerms') {
        const h = this.deps.host();
        return this.deps.status(gameTerms(slot.slot, api.slotSources(h.design)[slot.slot], paletteRow(h.design, slot.slot)?.name ?? null), 'note');
      }
      void slotEdit(this.here(), action as 'pin' | 'unpin' | 'free', slot.slot, { faces: slot.lent ? 0 : slot.faces, lent: !!slot.lent });
    });
  }

  /** Add's menu: From library…, From file…, From the clipboard. */
  private addMenu(button: HTMLElement): void {
    const a = TEXT.surface.add;
    const b = button.getBoundingClientRect();
    const p = this.element.getBoundingClientRect();
    this.menu.show(this.element, [b.left - p.left, b.bottom - p.top], a.button, [
      { id: 'library', label: a.library, enabled: true },
      { id: 'file', label: a.file, enabled: true },
      { id: 'clipboard', label: a.clipboard, enabled: true },
    ], (c) => {
      if (c.id === 'library') void this.addLibrary();
      else if (c.id === 'file') void this.addFile();
      else void this.addClipboard();
    });
  }

  /** New's menu, under its button: a picture from a file into the list on no face, or the form of what is made. */
  private makeMenu(button: HTMLElement): void {
    const t = TEXT.surface.column.make;
    // The button stands in the heading, outside the panel, and the menu is longer than that.
    const box = button.closest<HTMLElement>('#surfacespace') ?? this.element;
    const b = button.getBoundingClientRect(), p = box.getBoundingClientRect();
    const kinds: readonly Making[] = this.deps.make ? MAKES : [];
    this.menu.show(box, [b.left - p.left, b.bottom - p.top], t.button, [
      { id: 'file' as const, label: t.items.file, enabled: true },
      // Lines round the sheets and what is on them.
      ...kinds.map((id) => ({ id, label: t.items[id], enabled: true, ...(id === 'trim' || id === 'style' ? { separator: true } : {}) })),
    ], (c) => {
      if (c.id === 'file') void this.addPicture('file');
      else this.deps.make?.(c.id);
    });
  }

  /**
   * Atlas into One Sheet from texture row `id`'s menu: that texture, with each picked face's own texture when parts
   * are picked (atlasTarget); the preview first, the one step only on Apply.
   */
  atlas(id: string): Promise<boolean> {
    const h = this.deps.host();
    return atlasNow(this.here(), atlasTarget(h.design, h.companion, id, this.ctx.selection.ids.length ? this.faces() : []), (plan) => this.atlasPreview.open(plan));
  }

  /** The faces the selection names now, with the include-all switch. */
  private faces(): api.UvSelection[] {
    return pickedFaces({ ...this.ctx, facePick: this.deps.facePick ?? null }, { includeAll });
  }

  /** Whether faces of texture `id` may be laid: asks first when they are what the click on its row picked, and more than a few, as all of those show it already and most were laid with care. */
  private async mayLay(id: string, name: string, faces: readonly api.UvSelection[]): Promise<boolean> {
    const r = this.byRow;
    if (!r || r.id !== id || r.host !== this.deps.host() || r.count <= FEW_FACES || r.faces !== facesKey(faces)) return true;
    const t = TEXT.surface.layAgain;
    const h = r.host;
    return (await this.deps.ask(t.ask(name, grouped(r.count), r.parts), [t.yes, t.no])) === 0 && !this.disposed && this.deps.host() === h;
  }

  /** Apply: the texture row in use on the selection. */
  private async applyChosen(): Promise<void> {
    const id = this.chosen;
    if (!id) return this.deps.status(TEXT.surface.pickTexture, 'problem');
    const row = this.report?.textures.find((x) => x.id === id), faces = this.faces();
    if (!(await this.mayLay(id, row?.name ?? id, faces))) return;
    await applyToFaces(this.here(), faces, id, row?.name ?? id, row?.repeats ? this.sizeOpt() : {});
  }

  /** A picture for a form that uses it (a strip's): into the list as one step, on no face whatever is picked. Its id, or null when none came. */
  async addPicture(from: 'library' | 'file'): Promise<string | null> {
    const ids = (): string[] => {
      const h = this.deps.host();
      return api.surfaceOf(h.design, h.companion).textures.map((x) => x.id);
    };
    const had = new Set(ids()), h = this.deps.host();
    await (from === 'library' ? this.addLibrary([]) : this.addFile([]));
    return this.disposed || this.deps.host() !== h ? null : (ids().find((x) => !had.has(x)) ?? null);
  }

  /** From library…: with faces selected it goes on them (one step), else into the list. */
  private async addLibrary(on?: api.UvSelection[]): Promise<void> {
    const d = this.here();
    const id = await this.picker.open();
    if (id === null || this.gone(d)) return;
    const name = api.TEXTURE_LIBRARY[id]?.label ?? String(id);
    const faces = on ?? this.faces();
    if (faces.length) await applyToFaces(d, faces, { library: id }, name, this.sizeOpt());
    else await commitEditsOrReport(d.host(), TEXT.surface.steps.add(name), [api.addTexture({ library: id })], this.deps.status);
  }

  /** From file…: the open dialog, the import preview, then the file kept in the textures folder and one step. */
  private async addFile(on?: api.UvSelection[]): Promise<void> {
    const d = this.here();
    const picked = await window.drydock.pickReferenceImage();
    if (!picked.ok) {
      if (picked.reason !== 'cancelled') this.deps.status(picked.reason, 'problem');
      return;
    }
    if (this.gone(d)) return;
    await this.importBytes(picked.name, picked.bytes, on ?? this.faces(), d);
  }

  /** From the clipboard: its picture, through the import preview as a picked file. */
  private async addClipboard(): Promise<void> {
    const d = this.here();
    const png = await window.drydock.clipboardImage();
    if (!png) return this.deps.status(TEXT.surface.add.noClipboard, 'problem');
    if (this.gone(d)) return;
    await this.importBytes(`${TEXT.surface.add.clipboardName}.png`, png, this.faces(), d);
  }

  /**
   * The import preview for `bytes`, then the file kept beside the design and one step: on `faces`, or into the list with
   * none. A refused step takes back the files it placed. `d`: the design it was begun on (here).
   */
  private async importBytes(name: string, bytes: Uint8Array, faces: api.UvSelection[], d: PaletteDeps): Promise<void> {
    let rgba: { w: number; h: number; px: Uint8Array };
    try {
      rgba = await decodePicture(bytes);
    } catch {
      return this.deps.status(TEXT.surface.import.cantRead(name), 'problem');
    }
    const choice = await this.importer.open(name, bytes, rgba);
    if (!choice || this.gone(d)) return;
    const size = choice.repeats ? this.sizeOpt() : {};
    const placed = await this.place(name, bytes, rgba);
    if (!placed) return;
    const label = faces.length ? TEXT.surface.steps.apply(placed.name) : TEXT.surface.steps.add(placed.name);
    const sources = faces.length ? await sourcesById(d) : undefined;
    await commitPlaced(d, label, importEdit(choice, placed, faces, { ...size, ...(sources ? { sources } : {}) }), placed.created);
  }

  /** Keeps the picture in the textures folder (main writes a lossless PNG beside a non-PNG) and reads back its PNG. */
  private async place(name: string, bytes: Uint8Array, rgba: { w: number; h: number; px: Uint8Array }): Promise<(PlacedImage & { created: string[] }) | null> {
    const png = bytes[0] === 0x89 && bytes[1] === 0x50;
    const r = await window.drydock.placeTexture(name, bytes, png ? undefined : rgba, api.layerFiles(this.deps.host().companion));
    if (!r.ok) {
      this.deps.status(r.reason, 'problem');
      return null;
    }
    const kept = png ? bytes : (await this.deps.readSources([r.file]))[r.file];
    if (!kept) {
      await this.deps.unplace(r.created);
      this.deps.status(TEXT.surface.import.cantRead(name), 'problem');
      return null;
    }
    const stem = (r.file.split('/').pop() ?? name).replace(/\.[^.]*$/, '');
    return { png: kept, file: r.file, ...(r.original !== undefined ? { original: r.original } : {}), name: stem, created: r.created };
  }

  /**
   * Replace image… on texture `id` (named `name`): a picked file, or `file` when one was dropped on its row, through the
   * import preview (Apply), kept in the textures folder, then replaceTextureImage by the texture's id as one step. A
   * refused step takes back the files it placed.
   */
  private async replaceImage(id: string, name: string, file?: { name: string; bytes: Uint8Array }, d: PaletteDeps = this.here()): Promise<void> {
    let pick = file;
    if (!pick) {
      const picked = await window.drydock.pickReferenceImage();
      if (!picked.ok) {
        if (picked.reason !== 'cancelled') this.deps.status(picked.reason, 'problem');
        return;
      }
      pick = picked;
    }
    let rgba: { w: number; h: number; px: Uint8Array };
    try {
      rgba = await decodePicture(pick.bytes);
    } catch {
      return this.deps.status(TEXT.surface.import.cantRead(pick.name), 'problem');
    }
    const faces = this.report?.textures.find((x) => x.id === id)?.faces ?? 0;
    const was = await this.pictureNow(id);
    const choice: ImportChoice | null = await this.importer.open(pick.name, pick.bytes, rgba, { name, faces, was });
    if (!choice || this.gone(d)) return;
    const placed = await this.place(pick.name, pick.bytes, rgba);
    if (!placed) return;
    await commitPlaced(d, TEXT.surface.steps.replace(name), replaceEdit(id, choice, placed, await sourcesById(d)), placed.created);
  }

  /** The picture texture `id` shows now, for Replace image's preview to stand beside the new one; null when there is none to show. */
  private async pictureNow(id: string): Promise<Replacing['was']> {
    const row = this.report ? textureRows(this.report, this.ctx.units()).find((r) => r.id === id) : undefined;
    if (!row) return null;
    const src = this.imageOf(row);
    if (src.kind !== 'slot' && src.kind !== 'file') return null;
    const png = src.kind === 'slot' ? src.png : (await this.deps.readSources([src.file]))[src.file];
    if (!png) return null;
    const url = URL.createObjectURL(new Blob([png as Uint8Array<ArrayBuffer>], { type: 'image/png' }));
    return { url, rect: src.kind === 'slot' ? src.rect : null, size: src.kind === 'slot' ? src.size : [0, 0] };
  }

  /** The faces a drop at `hit` goes on, with its note in the status bar (dropFaces). */
  private dropTarget(hit: { part: number; face: number } | null): api.UvSelection[] | null {
    const h = this.deps.host();
    const t = dropFaces(hit, this.faces(), (part, face) => {
      const f = questions.drawnFaces({ design: h.design, companion: h.companion }, part, [face])[0];
      // A part with no states: the face as the view numbers it.
      return f ? (f.state === null ? undefined : { state: f.state, face: f.face, sameInEvery: f.sameInEvery }) : null;
    }, (part, state, face) => wholeFacesOf(h.design, part, state, [face]), (part, state) => {
      const kind = api.storedStates(h.design, part)?.kind;
      return kind ? (kind === 'gear' ? TEXT.gear : TEXT.door).stateName(state) : null;
    });
    if (!t) return null;
    if (t.note) this.deps.status(t.note, t.faces.length ? 'note' : 'problem');
    return t.faces.length ? t.faces : null;
  }

  /** A texture dropped on the view at `hit`: on the selection when dropped on it, else on the face there. */
  async dropped(id: string, hit: { part: number; face: number } | null): Promise<void> {
    // A row picked up in a design closed since: its id is another texture here.
    if (this.draggedIn !== null && this.draggedIn !== this.deps.host()) return this.deps.status(TEXT.document.closedHost, 'problem');
    const faces = this.dropTarget(hit);
    if (!faces) return;
    const row = this.report?.textures.find((x) => x.id === id);
    if (!(await this.mayLay(id, row?.name ?? id, faces))) return;
    await applyToFaces(this.here(), faces, id, row?.name ?? id, row?.repeats ? this.sizeOpt() : {});
  }

  /**
   * A picture file dropped: on a texture's row (`row`), it replaces that texture's image; on the view (`hit`), it comes
   * in on the selection when dropped on it, else on the face there; on the panel, as Add › From file… does. Main's
   * read rules hold (a PNG, JPEG or WebP of at most 64 MB), and the import preview opens first.
   */
  async dropFiles(files: readonly File[], row: string | null, hit: { part: number; face: number } | null | 'none'): Promise<void> {
    const f = files[0];
    if (!f) return;
    if (row !== null) {
      // A row takes a picture only to replace its own image: a library texture or the hull material has none.
      const t = this.report?.textures.find((x) => x.id === row);
      if (t && t.kind !== 'image') return this.deps.status(TEXT.surface.dropNotImage(t.name), 'problem');
    }
    // One picture at a time, through its preview: the rest are said, not taken.
    if (files.length > 1) this.deps.status(TEXT.surface.dropFirstOnly(f.name, files.length), 'note');
    const d = this.here();
    const pic = await droppedPicture(f);
    if (!pic.ok) return this.deps.status(pic.reason, 'problem');
    if (this.gone(d)) return;
    if (row !== null) {
      const t = this.report?.textures.find((x) => x.id === row);
      if (t?.kind === 'image') return this.replaceImage(row, t.name, pic, d);
    }
    if (hit !== null && hit !== 'none') {
      const faces = this.dropTarget(hit);
      if (!faces) return;
      return this.importBytes(pic.name, pic.bytes, faces, d);
    }
    await this.importBytes(pic.name, pic.bytes, this.faces(), d);
  }

  dispose(): void {
    this.disposed = true;
    this.offChosen();
    this.deps.closeView();
    this.freeSlotUrls();
    this.menu.close();
    this.element.remove();
    this.costs.remove();
    for (const x of this.heading) x.remove();
  }
}

// SPDX-License-Identifier: MIT
// The Surface tab's two views of a texture painted in layers (Surface C Task 18B, from the plan's Task 6): Game is the
// sheet the game gets (the slot's stored image, what the view always drew), Source is the layers drawn together in full
// color, on the slot or on the texture's piece of a shared sheet, as they are now. Source is drawn here, a tile at a time
// (core's stackDrawer), in slices of a few milliseconds, so the page never waits on a 2048 px stack; a step redraws only
// the tiles whose layers it changed (a layer's tiles are copy-on-write, so a changed tile is a different object). The
// view asks `texture(slot)` through view/sheet-override.ts and takes the stored image while this answers null.
//
// While a slider moves (`preview`), each picture begun is finished and shown before the newest value is taken up, so the
// view follows however fast the moves come. A layer that covers more than a few tiles of a large sheet is drawn on a
// smaller copy of the sheet meanwhile (layer-shrink.ts); the sheet itself stays as it was and is drawn again at the
// release, the copy showing until it is whole.
//
// Where a mask of faces, a mask by the ship's shape or a gradient lies takes up to some seconds to work out, so the
// document worker does it (`laid`) and the piece waits for the answer; what was drawn before shows meanwhile. A mask that
// is still being chosen is worked out at the size of the smaller copy, and kept apart from the layers' own.
//
// Prior art: a raster editor's canvas, which composites only the dirty tiles of the layer stack after an edit, and draws
// a lower zoom level first while a setting is dragged.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { alphaKindOf, type AlphaKind } from '../../view/ship-scene';
import type { SheetOverride } from '../../view/sheet-override';
import { decodePicture } from '../import-preview';
import { paletteRow, slotPicture } from '../palette-pictures';
import { hasShrunk, shrinkLaid, shrinkPicture, shrinkRaster, shrunk } from './layer-shrink';
import { readsFaces, stackedTextures, stackOf, type Stacked } from './stacks';
import { noAnswer, orNull } from '../../core-log';

export type SheetMode = 'source' | 'game';

/** A tile's side in texels (core's TILE_PX); a tile of the drawer is this many texels to a row. */
const TILE = 64;
/** How many layer tiles one picture of a moving slider may draw, about 40 ms of work: a sheet past it is drawn smaller. */
const QUICK_TILES = 320;

/** A change under the pointer that is not a step yet: layer `layer` of texture `texture` with `patch`. A `fill` is one color in place of another: a gradient, before or after, would need the worker. */
export interface LayerPreview {
  readonly texture: string;
  readonly layer: string;
  readonly patch: { readonly opacity?: number; readonly mask?: api.LayerMask | null; readonly fill?: api.PaintLayer['fill'] };
}

type LaidLayers = Readonly<Record<string, api.LaidLayer>>;

export interface SheetDeps {
  /** The design and companion as the page holds them now. */
  state(): { readonly design: api.Design; readonly companion: api.Companion };
  /** What shows changed: the view draws again with what `texture` answers now. */
  changed(): void;
  /** Whether a texture's sheet is out of date with its layers (CommitWatch.due): until the user picks a view, Source shows while it is. */
  due?(): boolean;
  /** Whether that is still being worked out: the view stays as it is until it is known. */
  checking?(): boolean;
  /**
   * The masks and gradients texture `texture`'s layers show (api.laidLayers, in the worker), with no layers when `have` is
   * still their key; null when it has none, can't be read or the design moved on. `current` says whether the answer is
   * still waited for; `asIf` is a mask the user is still choosing, at the size it is drawn at. Left out, core works them out here.
   */
  laid?(texture: string, have: string | null, current: () => boolean, asIf: api.MaskAsIf | null): Promise<{ readonly key: string; readonly layers: LaidLayers | null } | null>;
  /** A slot's stored PNG as RGBA, for a shared sheet's other pieces; null when it can't be read. The browser's decoder by default. */
  decode?(png: Uint8Array): Promise<{ readonly w: number; readonly h: number; readonly px: Uint8Array } | null>;
  /**
   * Calls `run` once the view has drawn a frame after the sheet last told it (`changed`): the card has taken the sheet by
   * then, so the next value of a moving slider may be drawn into it. Left out, the next value follows at once.
   */
  afterDraw?(run: () => void): void;
  /** Whether the view can draw a frame now (true by default). While it can't, no sheet waits for one. */
  shown?(): boolean;
  /** Calls `fn` each time `shown` may answer another thing; answers what stops it. */
  onShown?(fn: () => void): () => void;
  /** Runs `run` soon, after the page has had its turn (setTimeout 0 by default). */
  schedule?(run: () => void): void;
  /** Milliseconds now (performance.now by default). */
  now?(): number;
  /** How long one slice of drawing may run, in milliseconds (8 by default: half a frame). */
  sliceMs?: number;
}

type Rect = readonly [number, number, number, number];
type State = { readonly design: api.Design; readonly companion: api.Companion };
type Entry = NonNullable<api.Companion['surface']>;

/** One texture's piece of a slot's sheet, with what it was drawn from, to find what a step changed. */
interface Piece {
  readonly texture: string;
  /** Where the piece lies on the slot's sheet (x, y, w, h), or the whole sheet, in the stored image's texels. */
  rect: Rect;
  /** The box it is drawn in with its gutter (api.gutterBox: x0, y0, x1, y1), or null when the sheet is all its own. */
  box: readonly [number, number, number, number] | null;
  /** A tile at its edge was drawn since its gutter was last filled. */
  rim: boolean;
  size: readonly [number, number];
  /** The settings of the layers that draw anything, as text, with each one's drawn tiles. */
  layers: { readonly sig: string; readonly raster: api.Raster | null; readonly mask: api.Raster | null; readonly fill: boolean }[];
  colors: string;
  design: api.Design | null;
  /** The tiles to draw, by place; 'all' for every one. */
  dirty: Set<number> | 'all';
  /** Why it can't be drawn, as the end of a sentence about it; null when it can. */
  why: string | null;
  /** What it was last drawn from, for core's drawer: rebuilt when the page's state moves on. */
  drawer: { readonly state: object; readonly draw: api.StackDrawer } | null;
}

interface Sheet {
  readonly slot: number;
  /** 1 for the sheet itself, else the smaller copy a moving slider draws, at one `k`th. */
  readonly k: number;
  /** The sheet's own size; `w` and `h` are the picture's here. */
  readonly full: readonly [number, number];
  readonly w: number;
  readonly h: number;
  readonly data: Uint8Array;
  readonly tex: THREE.DataTexture;
  readonly pieces: Map<string, Piece>;
  /** The slot's stored PNG the base was made from (a shared sheet's other pieces lie in it). */
  baseOf: Uint8Array | null;
  /** 'wait': decoding; 'ready': in; 'none': nothing to read (the sheet is its piece alone); 'bad': it can't be read, so the view keeps the stored image. */
  base: 'none' | 'wait' | 'ready' | 'bad';
  /** The stored image, decoded and not yet laid in `data`: it waits for the frame as the tiles do. */
  decoded: Uint8Array | null;
  /** Every tile of every piece has been drawn at least once: `texture` may answer. */
  whole: boolean;
  alpha: AlphaKind | null;
  /** Changed since the texture was last sent to the card. */
  touched: boolean;
  /**
   * Told to the view, and no frame has taken it yet: the array is the card's until then, so nothing is written into it,
   * whatever the design does, while the view is shown (`held`). Written into while it isn't, it is taken back first (`takeBack`).
   */
  framing: boolean;
  /** How many times it was told to the view whole (SheetOverride.version). */
  told: number;
  /** The picture the card has: the texture's version when it was sent there (0: none was), and its alpha. */
  taken: { readonly version: number; readonly alpha: AlphaKind | null };
}

/** A texture's masks and gradients from the worker: what they were asked for, and what came. */
interface Laid {
  readonly design: api.Design;
  readonly sig: string;
  readonly waiting: boolean;
  readonly key: string | null;
  readonly layers: LaidLayers | null;
}

const sameRect = (a: readonly number[], b: readonly number[]): boolean => a.length === b.length && a.every((x, i) => x === b[i]);
const unfinished = (p: Piece): boolean => p.dirty === 'all' || p.dirty.size > 0;
/** What the masks of texture `id` are kept under, those as they would be with a mask being chosen apart from its own. */
const CHOOSING = '\nchoosing';
const sameLayer = (a: LayerPreview | null, b: LayerPreview | null): boolean => !!a && !!b && a.texture === b.texture && a.layer === b.layer;

export class SheetView implements SheetOverride {
  private modeNow: SheetMode | null = null;
  /** The view the page was last told to draw. */
  private drawing: SheetMode = 'game';
  private readonly sheets = new Map<number, Sheet>();
  /** The smaller copies a moving slider draws, by slot; each goes when the sheet itself is drawn. */
  private readonly quick = new Map<number, Sheet>();
  private readonly laid = new Map<string, Laid>();
  private scheduled = false;
  private disposed = false;
  /** The view was asked to say when it has drawn a frame, and hasn't yet. */
  private awaiting = false;
  /** A sheet was taken back since the view was last told. */
  private backed = false;
  private readonly offShown: () => void;
  private drawn = 0;
  private readonly stateFns = new Set<() => void>();
  /** The change under the pointer as it was last given, and the one being drawn. */
  private wanted: LayerPreview | null = null;
  private pv: LayerPreview | null = null;
  /** What the change being drawn is drawn on: the sheet itself (1), or a copy at one `k`th. */
  private pvK = 1;
  private patched: { readonly base: api.Companion; readonly pv: object; readonly value: api.Companion } | null = null;

  constructor(private readonly d: SheetDeps) {
    // Hidden, the sheets that waited for a frame go on without one; shown again, they wait as before.
    this.offShown = d.onShown?.(() => this.disposed || this.next()) ?? (() => undefined);
  }

  /**
   * What the view shows: the user's choice, else Source while a texture's layers differ from its sheet (so a change shows),
   * and Game once every sheet is committed (what the game gets).
   */
  get mode(): SheetMode {
    // A change being previewed shows in the layers, whatever view was chosen.
    if (this.pv) return 'source';
    if (this.modeNow) return this.modeNow;
    if (this.d.due?.()) return 'source';
    return this.d.checking?.() ? this.drawing : 'game';
  }

  set mode(m: SheetMode) {
    this.setMode(m);
  }

  /** Whether the user has chosen a view (else it follows the layers). */
  get chosen(): boolean {
    return this.modeNow !== null;
  }

  setMode(m: SheetMode): void {
    if (this.modeNow === m) return;
    this.modeNow = m;
    this.update();
  }

  // ---------------------------------------------------------------- a change under the pointer

  /**
   * Draws layer `p.layer` of texture `p.texture` with `p.patch` as if a step had made it, without one; null takes it back. A
   * picture under way is finished and shown first, then the newest change given is drawn: moves between are passed over.
   */
  preview(p: LayerPreview | null): void {
    if (this.wanted === null && p === null) return;
    this.wanted = p;
    if (sameLayer(p, this.pv) && this.previewBusy()) return;
    this.take();
  }

  /** Draws the change last given. */
  private take(): void {
    const p = this.wanted;
    if (p && !sameLayer(p, this.pv)) this.pvK = this.sizeFor(p);
    this.pv = p;
    this.update();
  }

  /** The slot the change being drawn lies on. */
  private slotOfPreview(): number | undefined {
    if (!this.pv) return undefined;
    const slot = stackOf(this.d.state().companion, this.pv.texture)?.texture.place?.slot;
    return slot !== undefined && this.slots(this.d.state()).get(slot)?.some((x) => x.texture.id === this.pv!.texture) ? slot : undefined;
  }

  private previewBusy(): boolean {
    if (this.every().some((s) => this.held(s))) return true;
    const slot = this.slotOfPreview();
    const s = slot === undefined ? undefined : (this.pvK > 1 ? this.quick : this.sheets).get(slot);
    return !!s && this.left(s);
  }

  /** What to draw change `p` on: the sheet itself when its tiles are few, or it can be drawn whole in time; else a copy at a half, a quarter and so on. */
  private sizeFor(p: LayerPreview): number {
    const { companion } = this.d.state();
    const st = stackOf(companion, p.texture);
    if (!st) return 1;
    const shown = st.stack.layers.filter((l) => l.visible && (l.opacity > 0 || l.id === p.layer)).length;
    const file = st.stack.layers.find((l) => l.id === p.layer)?.file;
    const own = file === undefined ? undefined : companion.surface?.pixels?.[file]?.tiles.reduce((n, t) => n + (t ? 1 : 0), 0);
    const slot = st.texture.place?.slot;
    const sheet = slot === undefined ? undefined : this.sheets.get(slot);
    // A mask is worked out over the whole picture, however little the layer holds.
    if (p.patch.mask === undefined && sheet?.whole && !this.left(sheet) && own !== undefined && own * shown <= QUICK_TILES) return 1;
    const all = Math.ceil(st.stack.size[0] / TILE) * Math.ceil(st.stack.size[1] / TILE) * shown;
    let k = 1;
    while (all / (k * k) > QUICK_TILES && k < 16) k *= 2;
    return k;
  }

  /** What the page holds, with the change being drawn laid over it. */
  private current(): State {
    const s = this.d.state();
    const pv = this.pv;
    if (!pv) return s;
    if (this.patched && this.patched.base === s.companion && this.patched.pv === pv) return { design: s.design, companion: this.patched.value };
    const st = stackOf(s.companion, pv.texture);
    const entry = s.companion.surface;
    if (!st || !entry?.stacks) return s;
    const stack = { ...st.stack, layers: st.stack.layers.map((l) => (l.id === pv.layer ? { ...l, ...pv.patch } : l)) };
    const value = { ...s.companion, surface: { ...entry, stacks: { ...entry.stacks, [st.id]: stack } } } as api.Companion;
    this.patched = { base: s.companion, pv, value };
    return { design: s.design, companion: value };
  }

  /** What sheet `s` is drawn from: a change drawn on a smaller copy leaves the sheet itself as it is. */
  private stateOf(s: Sheet): State {
    return s.k === 1 && this.pvK > 1 ? this.d.state() : this.current();
  }

  /** Lets go of everything drawn for the design that was open (another design opened). */
  reset(): void {
    this.wanted = this.pv = null;
    this.patched = null;
    this.laid.clear();
    this.dropAll();
  }

  /** Calls `fn` when the view the header shows may have changed (the mode, or the layers while it follows them). */
  onChange(fn: () => void): () => void {
    this.stateFns.add(fn);
    return () => void this.stateFns.delete(fn);
  }

  private tell(): void {
    for (const fn of [...this.stateFns]) fn();
  }

  /** How many tiles have been drawn in all: a test's way to see that a step drew only what it changed. */
  get tilesDrawn(): number {
    return this.drawn;
  }

  /** Whether any tile is waiting to be drawn, a base is being read, or the worker is asked. */
  get busy(): boolean {
    return this.every().some((s) => this.left(s));
  }

  private every(): Sheet[] {
    return [...this.quick.values(), ...this.sheets.values()];
  }

  /** Whether sheet `s` has work left. */
  private left(s: Sheet): boolean {
    if (s.base === 'bad') return false;
    return s.base === 'wait' || [...s.pieces.values()].some((p) => unfinished(p) || this.waits(s, p));
  }

  /** Whether sheet `s` waits for a frame to take it: nothing is written into it meanwhile. No frame comes while the view isn't shown. */
  private held(s: Sheet): boolean {
    return s.framing && (this.d.shown?.() ?? true);
  }

  /**
   * Sheet `s` is about to be written into, told to the view and with no frame since (the view was hidden). A frame may come
   * before it is whole again: one asked for before the tab was hidden, or the first after it shows. So the texture goes back
   * to the version the card has, which makes three.js send nothing until the next whole picture; with none there, the
   * view shows the slot's stored image until then.
   */
  private takeBack(s: Sheet): void {
    s.framing = false;
    s.tex.version = s.taken.version;
    s.alpha = s.taken.alpha;
    if (s.taken.version === 0) s.whole = false;
    this.backed = true;
  }

  /** Whether sheet `s` shows a mask that is being chosen on texture `id`. */
  private choosing(s: Sheet, id: string): boolean {
    return this.pv !== null && this.pv.texture === id && this.pv.patch.mask !== undefined && s.k === this.pvK;
  }

  /** The masks and gradients texture `id` has on sheet `s`, or null when none were asked for. */
  private laidFor(s: Sheet, id: string): Laid | null {
    return this.laid.get(this.choosing(s, id) ? id + CHOOSING : id) ?? null;
  }

  /** Whether the worker is still laying out the masks and gradients piece `p` of sheet `s` needs. */
  private waits(s: Sheet, p: Piece): boolean {
    return this.laidFor(s, p.texture)?.waiting === true;
  }

  /** Why texture `id`'s layers can't be drawn, or null when they can (or it has no sheet drawn). */
  why(id: string): string | null {
    for (const s of this.sheets.values()) {
      const p = s.pieces.get(id);
      if (p) return p.why;
    }
    return null;
  }

  // ---------------------------------------------------------------- what the view asks

  texture(slot: number): THREE.Texture | null {
    return this.shownOn(slot)?.tex ?? null;
  }

  alpha(slot: number): AlphaKind | null {
    return this.shownOn(slot)?.alpha ?? null;
  }

  version(slot: number): number {
    return this.shownOn(slot)?.told ?? 0;
  }

  /** The sheet slot `slot` shows: the smaller copy while a change is drawn on it and until the sheet itself is drawn; null for the stored image. */
  private shownOn(slot: number): Sheet | null {
    if (this.mode !== 'source' || this.disposed) return null;
    const q = this.quick.get(slot);
    const s = this.sheets.get(slot) ?? (q && this.pv ? null : this.open(slot, 1));
    if (q?.whole) return q;
    return s?.whole ? s : null;
  }

  // ---------------------------------------------------------------- following the design

  /**
   * The design moved on (a step, an undo, another design): each sheet in use finds what changed, and draws that. A sheet
   * whose slot has no layers any more goes.
   */
  update(): void {
    if (this.disposed) return;
    // The view the user sees can change with no choice of theirs (a layer changed, a commit settled): the page draws again.
    const shown = this.mode;
    const flipped = shown !== this.drawing;
    this.drawing = shown;
    if (shown !== 'source') {
      this.dropAll();
      if (flipped) this.d.changed();
      this.tell();
      return;
    }
    const bySlot = this.slots(this.d.state());
    if (this.pv?.patch.mask === undefined) for (const k of [...this.laid.keys()]) if (k.endsWith(CHOOSING)) this.laid.delete(k);
    // The sheet, or the smaller copy, the change under the pointer is drawn on.
    const on = this.slotOfPreview();
    if (on !== undefined && !(this.pvK > 1 ? this.quick : this.sheets).has(on)) this.open(on, this.pvK);
    let lost = false;
    for (const s of this.every()) {
      const here = bySlot.get(s.slot);
      if (here) this.follow(s, here);
      else {
        this.drop(s);
        lost = true;
      }
    }
    if (this.retire() || lost || flipped) this.d.changed();
    this.pump();
    this.tell();
  }

  /** Lets go of each smaller copy that is no longer needed: no change is drawn on it and the sheet itself is drawn, or can't be. True when one went. */
  private retire(): boolean {
    if (this.pv && this.pvK > 1) return false;
    let gone = false;
    for (const q of [...this.quick.values()]) {
      const s = this.sheets.get(q.slot) ?? this.open(q.slot, 1);
      const stuck = !s || s.base === 'bad' || [...s.pieces.values()].some((p) => p.why !== null);
      if (!stuck && (this.left(s) || !s.whole)) continue;
      this.drop(q);
      gone = true;
    }
    return gone;
  }

  /** The textures painted in layers by the slot their picture is on, in the list's order; not one whose place is another texture's now. */
  private slots({ design, companion: c }: State): Map<number, Stacked[]> {
    const out = new Map<number, Stacked[]>();
    const lost = new Set(api.misplacedLayers(design, c).map((x) => x.texture));
    for (const st of stackedTextures(c)) {
      const slot = st.texture.place?.slot;
      if (slot === undefined || lost.has(st.texture.id)) continue;
      out.set(slot, [...(out.get(slot) ?? []), st]);
    }
    return out;
  }

  /** A sheet for `slot`, or its copy at one `k`th, made now and filled over the next slices; null when no layers lie on the slot. */
  private open(slot: number, k: number): Sheet | null {
    const { design, companion } = this.d.state();
    const here = this.slots({ design, companion }).get(slot);
    if (!here) return null;
    const full = this.sizeOf(here, design, slot);
    const [w, h] = shrunk(full[0], full[1], k);
    // A smaller copy starts as the sheet itself, made smaller, when that is drawn: no image to decode.
    const own = k > 1 ? this.sheets.get(slot) : undefined;
    const start = own?.whole ? own : null;
    const data = start ? shrinkPicture(start.data, full[0], full[1], 4, k) : new Uint8Array(w * h * 4);
    const tex = new THREE.DataTexture(data, w, h, THREE.RGBAFormat, THREE.UnsignedByteType);
    // Rows run top first, so flipY puts the bottom row at v = 0 as the game uploads an image (own-textures.ts).
    tex.flipY = true;
    tex.premultiplyAlpha = false;
    tex.colorSpace = THREE.SRGBColorSpace;
    tex.wrapS = tex.wrapT = THREE.RepeatWrapping;
    tex.generateMipmaps = true;
    tex.minFilter = THREE.LinearMipmapLinearFilter;
    tex.magFilter = THREE.LinearFilter;
    const s: Sheet = { slot, k, full, w, h, data, tex, pieces: new Map(), baseOf: start?.baseOf ?? null, base: start?.base === 'ready' ? 'ready' : 'none', whole: false, alpha: null, decoded: null, touched: false, framing: false, told: 0, taken: { version: 0, alpha: null } };
    tex.onUpdate = () => void (s.taken = { version: tex.version, alpha: s.alpha });
    (k > 1 ? this.quick : this.sheets).set(slot, s);
    this.follow(s, here);
    this.pump();
    return s;
  }

  /** The size of a slot's sheet: its stored image when the slot is shared or the stored image has another size, else the layers'. */
  private sizeOf(here: readonly Stacked[], design: api.Design, slot: number): [number, number] {
    const whole = here.find((x) => !x.texture.place?.rect);
    if (whole) return [whole.stack.size[0], whole.stack.size[1]];
    const stored = paletteRow(design, slot)?.size;
    if (stored) return [stored[0], stored[1]];
    const r = here[0]!.texture.place!.rect!;
    return [r[0] + r[2], r[1] + r[3]];
  }

  /** Brings sheet `s` up to date with its slot's layered textures (`here`, as the page holds them): new, changed and gone pieces, and what to draw. */
  private follow(s: Sheet, here: readonly Stacked[]): void {
    const { design, companion } = this.stateOf(s);
    const [w, h] = this.sizeOf(here, design, s.slot);
    if (w !== s.full[0] || h !== s.full[1]) {
      // The picture is another size: a new sheet takes its place and is drawn whole.
      this.drop(s);
      this.d.changed();
      this.open(s.slot, s.k);
      return;
    }
    const entry = companion.surface!;
    const ids = new Set(here.map((x) => x.texture.id));
    for (const id of [...s.pieces.keys()]) {
      if (ids.has(id)) continue;
      // A piece with no layers any more: its rect shows the stored image, so the sheet is made over.
      s.pieces.delete(id);
      s.base = 'none';
      s.baseOf = null;
      s.whole = false;
      for (const p of s.pieces.values()) p.dirty = 'all';
    }
    for (const x of here) {
      const { texture } = x;
      const stack = entry.stacks![x.id]!;
      this.askLaid(s, { ...x, stack }, design);
      const rect = (texture.place!.rect ?? [0, 0, w, h]) as Rect;
      const box = texture.place!.rect ? api.gutterBox(companion, texture.id) : null;
      const now = this.read(companion, texture.id, stack, entry);
      const had = s.pieces.get(texture.id);
      if (!had) {
        s.pieces.set(texture.id, { texture: texture.id, rect, box, rim: false, size: stack.size, layers: now.layers, colors: now.colors, design, dirty: 'all', why: null, drawer: null });
        s.whole = false;
        continue;
      }
      // A piece that couldn't be drawn is tried again whatever changed: its layers may be loaded now.
      const dirty = had.why !== null ? 'all' : this.changes(had, now, rect, stack.size, design);
      // A smaller copy's tiles aren't the layers': any change draws it whole, which is quick.
      had.dirty = s.k > 1 && dirty !== 'all' && dirty.size > 0 ? 'all' : dirty;
      had.rect = rect;
      had.box = box;
      had.size = stack.size;
      had.layers = now.layers;
      had.colors = now.colors;
      had.design = design;
      had.drawer = null;
    }
    // A shared sheet needs the stored image under its pieces: read it again when the slot's image is another one.
    const shared = here.some((x) => x.texture.place?.rect !== undefined);
    const stored = shared ? slotPicture(design, s.slot) : null;
    if (stored && stored !== s.baseOf) {
      s.baseOf = stored;
      s.base = 'wait';
      s.decoded = null;
      s.whole = false;
      for (const p of s.pieces.values()) p.dirty = 'all';
      void this.readBase(s, stored);
    } else if (!shared) {
      s.base = 'none';
      s.decoded = null;
    }
  }

  /** The settings and pixels of a stack's layers that draw anything, as `follow` compares them. */
  private read(companion: api.Companion, texture: string, stack: api.PaintStack, entry: Entry): { layers: Piece['layers']; colors: string } {
    const layers: Piece['layers'][number][] = [];
    for (const l of stack.layers) {
      if (!l.visible || l.opacity <= 0) continue;
      const raster = l.file !== undefined ? (entry.pixels?.[l.file] ?? null) : null;
      // A layer with nothing on it adds nothing, wherever it lies and however it mixes.
      if (l.file !== undefined && raster && raster.tiles.every((t) => t === null)) continue;
      const mask = l.mask && 'file' in l.mask ? (entry.pixels?.[l.mask.file] ?? null) : null;
      // A recipe's change changes no pixels and none of these settings: core's stamp of the layer tells it.
      const stamp = l.strips || l.text || l.screen ? this.stampOf(companion, texture, l, entry) : null;
      layers.push({ sig: JSON.stringify([l.id, l.opacity, l.blend, l.mask ?? null, l.fill ?? null, l.file ?? null, stamp]), raster, mask, fill: l.file === undefined });
    }
    const named = stack.layers.some((l) => l.visible && JSON.stringify(l.fill ?? '').includes('"name"'));
    return { layers, colors: named ? JSON.stringify(entry.colors ?? {}) : '' };
  }

  /** What layer `l`, drawn from a recipe, shows now. Where core can't say, the recipe and what it may name. */
  private stampOf(companion: api.Companion, texture: string, l: api.PaintLayer, entry: Entry): string {
    let stamp: string | null = null;
    try {
      stamp = api.layerStamp(companion, texture, l.id);
    } catch (err) {
      noAnswer('the stamp of a layer', err);
    }
    return stamp ?? JSON.stringify([l.strips, l.text, l.screen, entry.colors, entry.screenStyles]);
  }

  /** The tiles of `had` that `now` draws differently. */
  private changes(had: Piece, now: { layers: Piece['layers']; colors: string }, rect: Piece['rect'], size: readonly [number, number], design: api.Design): Set<number> | 'all' {
    if (had.dirty === 'all') return 'all';
    if (!sameRect(had.rect, rect) || !sameRect(had.size, size) || had.colors !== now.colors) return 'all';
    // Where the faces lie may have moved with the design. The worker's answer says whether they did (askLaid).
    if (!this.d.laid && had.design !== design && now.layers.some((l) => l.fill || l.sig.includes('"faces"') || l.sig.includes('"rules"'))) return 'all';
    const out = new Set<number>(had.dirty);
    const add = (r: api.Raster | null): void => r?.tiles.forEach((t, i) => t && out.add(i));
    const same = had.layers.length === now.layers.length && had.layers.every((l, i) => l.sig === now.layers[i]!.sig);
    if (same) {
      now.layers.forEach((l, i) => this.diffTiles(had.layers[i]!, l, out));
      return out;
    }
    // Layers came, went, moved or were set another way: the tiles where those have pixels are drawn again; a layer with no
    // pixels of its own (a fill) covers every tile.
    const before = new Map(had.layers.map((l) => [l.sig, l] as const));
    const after = new Map(now.layers.map((l) => [l.sig, l] as const));
    const order = (xs: Piece['layers']): string => xs.map((l) => l.sig).filter((k) => before.has(k) && after.has(k)).join('|');
    const moved = order(had.layers) !== order(now.layers);
    for (const [sig, l] of before) {
      if (!after.has(sig) || moved) {
        if (l.fill) return 'all';
        add(l.raster);
        add(l.mask);
      }
    }
    for (const [sig, l] of after) {
      if (!before.has(sig) || moved) {
        if (l.fill) return 'all';
        add(l.raster);
        add(l.mask);
      } else this.diffTiles(before.get(sig)!, l, out);
    }
    return out;
  }

  /** Adds to `out` the tiles `a` and `b` (the same layer before and after) don't hold the same object for. */
  private diffTiles(a: Piece['layers'][number], b: Piece['layers'][number], out: Set<number>): void {
    for (const [x, y] of [[a.raster, b.raster], [a.mask, b.mask]] as const) {
      if (x === y) continue;
      const n = Math.max(x?.tiles.length ?? 0, y?.tiles.length ?? 0);
      for (let i = 0; i < n; i++) if ((x?.tiles[i] ?? null) !== (y?.tiles[i] ?? null)) out.add(i);
    }
  }

  /**
   * Asks the worker for the masks and gradients of `st`'s layers, as sheet `s` shows them, when the design, or those layers, aren't the ones last
   * asked about. Its pieces wait for the answer, and are drawn whole when the key says a texel of them may be another.
   */
  private askLaid(s: Sheet, st: Stacked, design: api.Design): void {
    const choosing = this.choosing(s, st.texture.id);
    const id = choosing ? st.texture.id + CHOOSING : st.texture.id;
    const [w, h] = st.stack.size;
    const asIf: api.MaskAsIf | null = choosing ? { layer: this.pv!.layer, mask: this.pv!.patch.mask ?? null, ...(s.k > 1 ? { size: shrunk(w, h, s.k) } : {}) } : null;
    // Every layer that isn't hidden, at any opacity: a slider at 0 can be dragged up.
    const lies = st.stack.layers.flatMap((l) => {
      const faces = l.mask && !('file' in l.mask) ? l.mask : null, fill = l.fill && 'kind' in l.fill ? l.fill : null;
      return l.visible && (faces || fill) ? [[l.id, faces, fill]] : [];
    });
    if (!this.d.laid || !lies.length) return void this.laid.delete(id);
    const had = this.laid.get(id);
    const sig = JSON.stringify([st.stack.size, asIf?.size ?? null, st.texture.place, lies, this.d.state().companion.surface?.colors ?? null]);
    if (had && had.design === design && had.sig === sig) return;
    const ask: Laid = { design, sig, waiting: true, key: had?.key ?? null, layers: had?.layers ?? null };
    this.laid.set(id, ask);
    const current = (): boolean => !this.disposed && this.laid.get(id) === ask;
    void this.d.laid(st.texture.id, ask.key, current, asIf).catch(orNull("a texture's masks and gradients")).then((a) => {
      if (!current()) return;
      const got: Laid = { design, sig, waiting: false, key: a?.key ?? null, layers: a ? (a.layers ?? ask.layers) : null };
      this.laid.set(id, got);
      if (got.key !== ask.key || got.layers === null) {
        for (const on of this.every()) {
          const p = this.choosing(on, st.texture.id) === choosing ? on.pieces.get(st.texture.id) : undefined;
          if (p) Object.assign(p, { dirty: 'all', drawer: null });
        }
      }
      this.schedule();
    });
  }

  // ---------------------------------------------------------------- drawing, a slice at a time

  private async readBase(s: Sheet, png: Uint8Array): Promise<void> {
    let img: { w: number; h: number; px: Uint8Array } | null = null;
    try {
      img = await (this.d.decode ?? defaultDecode)(png);
    } catch {
      img = null;
    }
    if (this.disposed || (s.k > 1 ? this.quick : this.sheets).get(s.slot) !== s || s.baseOf !== png) return;
    if (img && img.w === s.full[0] && img.h === s.full[1]) {
      s.decoded = s.k > 1 ? shrinkPicture(img.px, img.w, img.h, 4, s.k) : img.px;
    } else {
      // Nothing to put under the pieces: the stored image stays in the view rather than a sheet with holes.
      s.base = 'bad';
    }
    this.schedule();
  }

  /** Lays sheet `s`'s decoded stored image in it, for its pieces to be drawn over. */
  private layBase(s: Sheet): void {
    if (s.framing) this.takeBack(s);
    s.data.set(s.decoded!);
    s.decoded = null;
    s.base = 'ready';
    s.touched = true;
  }

  /** Draws some more soon, while a stored image is to be laid or a piece has tiles to draw. */
  private pump(): void {
    const ready = (s: Sheet): boolean => s.decoded !== null || (s.base !== 'wait' && s.base !== 'bad' && [...s.pieces.values()].some((p) => unfinished(p) && !this.waits(s, p)));
    if (this.every().some((s) => !this.held(s) && ready(s))) this.schedule();
  }

  private schedule(): void {
    if (this.scheduled || this.disposed) return;
    this.scheduled = true;
    (this.d.schedule ?? ((run) => void setTimeout(run, 0)))(() => {
      this.scheduled = false;
      this.slice();
    });
  }

  /** Draws tiles until the slice's time is used; schedules another when some are left. The smaller copies come first. */
  private slice(): void {
    if (this.disposed) return;
    const now = this.d.now ?? (() => performance.now());
    const until = now() + (this.d.sliceMs ?? 8);
    const inTime = (): boolean => now() < until;
    let time = true;
    for (const s of this.every()) {
      if (this.held(s)) continue;
      if (s.decoded) this.layBase(s);
      if (s.base === 'wait' || s.base === 'bad') continue;
      for (const p of s.pieces.values()) if (time && unfinished(p) && !this.waits(s, p)) time = this.draw(s, p, inTime);
    }
    const shown: Sheet[] = [];
    for (const s of this.every()) {
      if (s.base === 'bad' || this.left(s)) continue;
      // A sheet with a piece that can't be drawn is not whole: the view keeps the slot's stored image.
      if ([...s.pieces.values()].some((p) => p.why !== null)) {
        s.whole = false;
        continue;
      }
      if (!s.whole) {
        s.whole = true;
        s.touched = true;
      }
      if (s.touched) {
        s.touched = false;
        s.tex.needsUpdate = true;
        s.told++;
        s.alpha = alphaKindOf(s.data);
        shown.push(s);
      }
    }
    const { backed } = this;
    this.backed = false;
    if (this.retire() || shown.length || backed) this.d.changed();
    // The picture goes to the card at the next frame, and nothing is drawn into the same array before then: not the next
    // value of a slider, and not a step (a layer removed while the hand moves).
    if (shown.length && this.d.afterDraw) {
      for (const s of shown) s.framing = true;
      if (!this.awaiting) {
        this.awaiting = true;
        this.d.afterDraw(() => this.framed());
      }
    }
    // The picture begun is shown: the newest change comes next.
    this.next();
  }

  /** A frame has taken the sheets told to the view: what changed meanwhile is drawn, and the newest value of a moving slider. */
  private framed(): void {
    this.awaiting = false;
    for (const s of this.every()) s.framing = false;
    if (!this.disposed) this.next();
  }

  private next(): void {
    if (this.pv && this.wanted !== this.pv && !this.previewBusy()) this.take();
    this.pump();
  }

  /** Draws the waiting tiles of piece `p` of sheet `s` while there is time; true when none is left. */
  private draw(s: Sheet, p: Piece, inTime: () => boolean): boolean {
    const state = this.stateOf(s);
    if (!p.drawer || p.drawer.state !== state.companion) {
      const got = this.drawerOf(s, p, state, inTime);
      if (got === 'later') return false;
      p.why = got.ok ? null : got.why;
      p.drawer = got.ok ? { state: state.companion, draw: got.drawer } : null;
      if (!got.ok) {
        p.dirty = new Set();
        return true;
      }
    }
    const { draw } = p.drawer!;
    const todo = p.dirty === 'all' ? Array.from({ length: draw.count }, (_, i) => i) : [...p.dirty];
    let k = 0;
    while (k < todo.length && inTime()) {
      const i = todo[k++]!;
      if (s.framing) this.takeBack(s);
      this.blit(s, p, i, draw.draw(i), draw.w, draw.h);
      const perRow = Math.ceil(draw.w / TILE), col = i % perRow, row = Math.floor(i / perRow);
      p.rim ||= col === 0 || row === 0 || col === perRow - 1 || row === Math.ceil(draw.h / TILE) - 1;
      this.drawn++;
    }
    p.dirty = new Set(todo.slice(k));
    if (k === todo.length && p.rim) {
      this.fillGutter(s, p);
      p.rim = false;
    }
    s.touched = true;
    return k === todo.length;
  }

  /**
   * Core's drawer of piece `p`'s layers for sheet `s`. On a smaller copy the layers are made smaller first, one at a time
   * while there is time: 'later' when some are left.
   */
  private drawerOf(s: Sheet, p: Piece, state: State, inTime: () => boolean): ReturnType<typeof api.stackDrawer> | 'later' {
    const { design, companion } = state;
    const st = stackOf(companion, p.texture);
    const entry = companion.surface;
    // With none from the worker, core says why the layers can't be read, or that they can't be drawn; it never lays them out here.
    const laid = this.d.laid && st && readsFaces(st.stack) ? (this.laidFor(s, p.texture)?.layers ?? {}) : null;
    const files = (st?.stack.layers ?? []).filter((l) => l.visible && l.opacity > 0).flatMap((l) => [...(l.file !== undefined ? [l.file] : []), ...(l.mask && 'file' in l.mask ? [l.mask.file] : [])]);
    if (s.k === 1 || !st || !entry) {
      // What the page holds is in the core already. A change laid over it is a copy, which is sent whole: with this texture's pictures alone.
      if (!st || !entry || companion === this.d.state().companion) return api.stackDrawer(design, companion, p.texture, laid);
      const own = Object.fromEntries(files.flatMap((f) => (entry.pixels?.[f] ? [[f, entry.pixels[f]!] as const] : [])));
      return api.stackDrawer(design, { ...companion, surface: { ...entry, pixels: own } } as api.Companion, p.texture, laid);
    }
    const [w, h] = st.stack.size;
    // Those made in a slice before cost nothing now, so each slice gets further.
    const wait = (x: api.Raster | Uint8Array | undefined): boolean => x !== undefined && !hasShrunk(x, s.k) && !inTime();
    const pixels: Record<string, api.Raster> = {};
    for (const f of files) {
      const r = entry.pixels?.[f];
      // One that isn't loaded, or has another size, can't be drawn at any: core says so.
      if (!r || r.w !== w || r.h !== h) return api.stackDrawer(design, companion, p.texture, laid);
      if (wait(r)) return 'later';
      pixels[f] = shrinkRaster(r, s.k);
    }
    const less: Record<string, api.LaidLayer> = {};
    // Those of a mask being chosen were worked out at this size.
    const sized = this.choosing(s, p.texture);
    for (const [id, l] of Object.entries(laid ?? {})) {
      if (sized) {
        less[id] = l;
        continue;
      }
      if (wait(l.mask) || wait(l.fill)) return 'later';
      less[id] = { ...(l.mask ? { mask: shrinkLaid(l.mask, w, h, 1, s.k) } : {}), ...(l.fill ? { fill: shrinkLaid(l.fill, w, h, 4, s.k) } : {}) };
    }
    const small = { ...companion, surface: { ...entry, pixels, stacks: { ...entry.stacks, [st.id]: { ...st.stack, size: shrunk(w, h, s.k) } } } } as api.Companion;
    return api.stackDrawer(design, small, p.texture, laid && less);
  }

  /** Puts stack tile `i` (`tile`, 64 texels to a row) in its place on the sheet: the piece's rect, scaled when it isn't the stack's size. */
  private blit(s: Sheet, p: Piece, i: number, tile: Uint8Array, sw: number, sh: number): void {
    const perRow = Math.ceil(sw / TILE);
    const x0 = (i % perRow) * TILE, y0 = Math.floor(i / perRow) * TILE;
    const cols = Math.min(TILE, sw - x0), rows = Math.min(TILE, sh - y0);
    const [rx, ry, rw, rh] = rectOn(s, p.rect);
    // The sheet's texels whose source texel lies in this tile (nearest, as a texel stands for the one beside it).
    const from = (a: number, scale: number): number => Math.max(0, Math.ceil(a * scale - 0.5));
    const dx0 = from(x0, rw / sw), dx1 = Math.min(rw, from(x0 + cols, rw / sw));
    const dy0 = from(y0, rh / sh), dy1 = Math.min(rh, from(y0 + rows, rh / sh));
    for (let dy = dy0; dy < dy1; dy++) {
      const sy = Math.min(sh - 1, Math.floor(((dy + 0.5) * sh) / rh)) - y0;
      if (sy < 0 || sy >= rows) continue;
      for (let dx = dx0; dx < dx1; dx++) {
        const sx = Math.min(sw - 1, Math.floor(((dx + 0.5) * sw) / rw)) - x0;
        if (sx < 0 || sx >= cols) continue;
        const from4 = (sy * TILE + sx) * 4, to4 = ((ry + dy) * s.w + rx + dx) * 4;
        s.data[to4] = tile[from4]!;
        s.data[to4 + 1] = tile[from4 + 1]!;
        s.data[to4 + 2] = tile[from4 + 2]!;
        s.data[to4 + 3] = tile[from4 + 3]!;
      }
    }
  }

  /** Fills the gutter round piece `p` with its nearest edge texels, as a commit does (core's redrawTexture), so no line of the old colors shows where a face reaches the piece's edge. */
  private fillGutter(s: Sheet, p: Piece): void {
    if (!p.box) return;
    const [x, y, w, h] = rectOn(s, p.rect);
    // On a smaller copy, only the texels that lie whole in the box: those beside it are the neighbor's.
    const on = (a: number, full: number, n: number, end: boolean): number => Math.min(n, Math.max(0, end ? Math.floor((a * n) / full) : Math.ceil((a * n) / full)));
    const x0 = Math.min(x, on(p.box[0], s.full[0], s.w, false)), x1 = Math.max(x + w, on(p.box[2], s.full[0], s.w, true));
    const y0 = Math.min(y, on(p.box[1], s.full[1], s.h, false)), y1 = Math.max(y + h, on(p.box[3], s.full[1], s.h, true));
    const px = new Uint32Array(s.data.buffer, s.data.byteOffset, s.w * s.h);
    for (let row = y; row < y + h; row++) {
      const at = row * s.w;
      px.fill(px[at + x]!, at + x0, at + x);
      px.fill(px[at + x + w - 1]!, at + x + w, at + x1);
    }
    // The rows above and below are the first and the last, sides included.
    for (let row = y0; row < y; row++) px.copyWithin(row * s.w + x0, y * s.w + x0, y * s.w + x1);
    for (let row = y + h; row < y1; row++) px.copyWithin(row * s.w + x0, (y + h - 1) * s.w + x0, (y + h - 1) * s.w + x1);
  }

  // ---------------------------------------------------------------- letting go

  private drop(s: Sheet): void {
    s.tex.dispose();
    const by = s.k > 1 ? this.quick : this.sheets;
    if (by.get(s.slot) === s) by.delete(s.slot);
  }

  private dropAll(): void {
    const all = this.every();
    for (const s of all) this.drop(s);
    if (all.length) this.d.changed();
  }

  /** Waits for the drawing under way to end (a test's); the sheets are whole after it. */
  async settled(): Promise<void> {
    for (let n = 0; n < 10_000 && (this.busy || this.scheduled); n++) await new Promise<void>((r) => setTimeout(r, 0));
  }

  dispose(): void {
    this.disposed = true;
    this.offShown();
    for (const s of this.every()) this.drop(s);
    this.stateFns.clear();
  }
}

/** `r`, in the stored image's texels, on sheet `s`: on a smaller copy, a texel each way at least. */
function rectOn(s: Sheet, r: Rect): Rect {
  if (s.k === 1) return r;
  const side = (a: number, len: number, full: number, n: number): [number, number] => {
    const lo = Math.min(n - 1, Math.round((a * n) / full));
    return [lo, Math.max(1, Math.min(n, Math.round(((a + len) * n) / full)) - lo)];
  };
  const [x, w] = side(r[0], r[2], s.full[0], s.w), [y, h] = side(r[1], r[3], s.full[1], s.h);
  return [x, y, w, h];
}

async function defaultDecode(png: Uint8Array): Promise<{ w: number; h: number; px: Uint8Array } | null> {
  return decodePicture(png, 2048);
}

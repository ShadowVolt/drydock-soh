// SPDX-License-Identifier: MIT
// Sheets, marks and panel lines (rust/src/texture/sheets/SHEETS.md): the edits, each a builder that makes `{ op, args }` and changes
// nothing, what is said of them to a caller, and the questions, which Rust answers (rust/src/api/sheets.rs). Rust alone has them.
import { ask } from './core';
import { edit } from './plain';
import type { Companion, Design, Edit, EditDoc, ParamSchema as S, SurfaceSources, UvSelection, UvTarget, Vec3 } from './types/api';
import type { LayerColor } from './types/companion/surface-paint';
import type { TrimBand, TrimBands, TrimBox } from './types/companion/surface-trim';
import type { FontName, OwnScreenStyle, Rgb8, ScreenRecipe, ShipOutline, TrimStrip } from './types/companion/surface-sheets';

export interface MirrorPlane { readonly axis: 'x' | 'y' | 'z'; readonly at: number }

/** A strip as setTrimSheet takes it. An `id` keeps a strip that is there; without one it is new. */
export interface StripInput {
  readonly id?: string;
  readonly name: string;
  readonly kind?: TrimStrip['kind'];
  readonly heightFt: number;
  readonly color: LayerColor;
  /** A texture of the list whose picture is copied in, or `keep` for the one the strip has. */
  readonly picture?: { readonly texture: string; readonly widthFt: number } | { readonly keep: true; readonly widthFt?: number };
  readonly lines?: TrimStrip['lines'];
  readonly pattern?: TrimStrip['pattern'];
}
export interface TrimSheetInput {
  readonly name?: string;
  readonly strips: readonly StripInput[];
  readonly density?: 'auto' | number;
  readonly widthFt?: 'auto' | number;
  /** For a strip that is left out while faces show it: the strip they go to, both by id. */
  readonly into?: Readonly<Record<string, string>>;
  /** PNGs by texture id for the strips' pictures; a host fills them. Without them the colors a texture is stored in, and none of the game's own. */
  readonly sources?: Readonly<Record<string, Uint8Array>>;
}
/** How large a strip is laid. 'proportions': one size both ways, so that nothing is stretched: as high as the faces, and as much larger along. What to offer first. 'fit': stretched over the height of the faces alone, for flat colors and lines, where it doesn't show; what mapToStrip does when nothing is given, as it always did. 'true': as large as it is, everywhere. 'like': at the `scale` given, as another face lies (placementOf). A picture whose px a foot aren't known takes 'fit' as 'proportions'. */
export type StripLay = 'fit' | 'proportions' | 'true' | 'like';
export interface StripScale {
  /** Px of the sheet to a foot, along the strip and across it. */
  readonly along: number;
  readonly across: number;
  /** Px from the strip's bottom to the face's lower side; 0 when left out. A face that would reach past the strip's top is moved down. */
  readonly up?: number;
}
export interface MapStripOptions {
  /** Turned half round, never mirrored. */
  readonly flip?: boolean;
  /** Turned a quarter round. */
  readonly turn?: boolean;
  readonly along?: Vec3;
  readonly lay?: StripLay;
  /** At true size, which part of the strip a lower face shows; 'bottom' when left out. */
  readonly from?: 'bottom' | 'middle' | 'top';
  /** At true size, cut faces taller than the strip into rows of its height. Without it they are refused (tooTall tells beforehand). */
  readonly cut?: boolean;
  /** With lay: 'proportions', over faces that aren't as high all along. 'straight': along one side, the longer, and the other side cuts the strip. 'both': its lines follow both sides. 'auto', when left out: both while its size changes by no more than 15%, else straight. */
  readonly taper?: 'auto' | 'straight' | 'both';
  /** With lay: 'like', and never without it. */
  readonly scale?: StripScale;
  /** The older name of lay: 'proportions'. */
  readonly keepProportions?: boolean;
}
/** The strips and pieces of a finished picture as setTrimBands takes them: all of them each time. One without an id is new. */
export interface TrimBandsInput {
  /** The picture's size, that the px are counted in. */
  readonly size: readonly [number, number];
  /** Left out, it stays as it is; null: not known. */
  readonly pxPerFt?: number | null;
  readonly bands: readonly (Omit<TrimBand, 'id'> & { readonly id?: string })[];
  readonly boxes?: readonly (Omit<TrimBox, 'id'> & { readonly id?: string })[];
}
/** `lay` is 'proportions' when left out. */
export interface BestOptions extends Omit<MapStripOptions, 'turn' | 'along' | 'scale'> {
  /** The strips and pieces allowed, by id; all when left out. */
  readonly strips?: readonly string[];
  /** Which choice where several fit equally well: 0 the first, and each next number another. The same number gives the same again. */
  readonly attempt?: number;
  /** The most a strip may be stretched, either way; 1.5 when left out. A run that nothing fits within it stays as it is. */
  readonly within?: number;
  /** A face by itself may take a strip that runs up; true when left out. */
  readonly allowTurn?: boolean;
  /** Faces that show another texture stay; true when left out. Free are those on this sheet, on a default texture and Plain ones. */
  readonly leaveTextured?: boolean;
}
export type NewScreen = Partial<Omit<ScreenRecipe, 'rect'>> & Pick<ScreenRecipe, 'layout'> & { readonly sizePx?: readonly [number, number]; readonly on?: readonly UvSelection[] };
export interface MarkSpec {
  readonly what: { readonly text: string; readonly font?: FontName } | { readonly texture: string };
  readonly at: Vec3;
  readonly normal?: Vec3;
  readonly up?: Vec3;
  readonly heightFt: number;
  readonly color?: Rgb8;
  readonly mirror?: MirrorPlane;
  readonly offsetFt?: number;
  readonly overBends?: boolean;
  /** PNGs by texture id, for a picture that no face shows yet and for the repack when no slot is free; a host fills them. The questions need no more of one than its first 64 bytes, which have its size. */
  readonly sources?: SurfaceSources;
}
/** `sources`: PNGs by texture id for the repack when new lettering finds no slot free; a host fills them. */
export interface MarkPatch { readonly text?: string; readonly font?: FontName; readonly color?: Rgb8; readonly heightFt?: number; readonly sources?: SurfaceSources }
export type DecalWhere = { readonly faces: readonly UvSelection[] } | { readonly at: Vec3; readonly normal: Vec3; readonly up?: Vec3; readonly sizeFt: readonly [number, number] };
export type LineInput = { readonly points: readonly (readonly Vec3[])[] } | { readonly edges: readonly (readonly [Vec3, Vec3])[] };
export interface LineLook { readonly inkFt?: number; readonly opacity?: number; readonly color?: Rgb8 }
export interface LinesPatch extends LineLook {
  readonly move?: readonly { readonly point: number; readonly to: Vec3 }[];
  /** Lines by number. */
  readonly remove?: readonly number[];
  /** Build strips that were cut by hand anew. */
  readonly rebuild?: boolean;
}

/** Edit setTrimSheet(texture, o): the strips of a trim sheet, a new one with null. Faces stay on their strips. */
export const setTrimSheet = (texture: string | null, o: TrimSheetInput): Edit => edit('setTrimSheet', texture, o);
/** Edit mapToStrip(faces, texture, strip, opts?): faces laid along a strip, running on from part to part. `texture` is a trim sheet, drawn or marked on a picture; `strip` may be a piece, which is laid once on each flat group of faces. */
export const mapToStrip = (faces: readonly UvSelection[], texture: string, strip: string, opts?: MapStripOptions): Edit => edit('mapToStrip', faces, texture, strip, opts);
/** Edit snapToStrip(target, texture, strip): UV islands moved and scaled evenly to fill a strip. */
export const snapToStrip = (target: UvTarget, texture: string, strip: string): Edit => edit('snapToStrip', target, texture, strip);
/** Edit setTrimBands(texture, bands): the strips and pieces of a finished picture, all of them each time; null for a plain texture again. The picture isn't changed, and no face moves: refitStrip lays those of a strip again. */
export const setTrimBands = (texture: string, bands: TrimBandsInput | null): Edit => edit('setTrimBands', texture, bands);
/** Edit refitStrip(texture, strip, opts?): the faces on a strip or piece whose edges were moved, laid on it as it is now. `was`: its box before, in px, by which each face keeps its place on it. Without it, faces over most of it are fitted to its edges and the others stay. */
export const refitStrip = (texture: string, strip: string, opts?: { readonly was?: readonly [number, number, number, number] }): Edit => edit('refitStrip', texture, strip, opts);
/** Edit mapToBest(faces, texture, opts?): each run of faces on the strip or piece that fits it best, as one step. bestStrips tells what it does. */
export const mapToBest = (faces: readonly UvSelection[], texture: string, opts?: BestOptions): Edit => edit('mapToBest', faces, texture, opts);
/** Edit mirrorTwin(part, opts?): a copy across a plane whose pictures read right; the part's own live symmetry plane when left out. */
export const mirrorTwin = (part: number, opts?: Partial<MirrorPlane>): Edit => edit('mirrorTwin', part, opts);
/** Edit addScreen(sheet, o): a display on a sheet, or on a new one with null. */
export const addScreen = (sheet: string | null, o: NewScreen): Edit => edit('addScreen', sheet, o);
/** Edit setScreenStyle(name, style): an own screen style, or null to remove it; its displays are drawn again. */
export const setScreenStyle = (name: string, style: OwnScreenStyle | null): Edit => edit('setScreenStyle', name, style);
/** Edit setDesignColors(set, opts?): design colors set, or deleted with null. With repaint, what uses one follows it. */
export const setDesignColors = (set: Readonly<Record<string, Rgb8 | null>>, opts?: { readonly repaint?: boolean }): Edit => edit('setDesignColors', set, opts);
/** Edit addMark(mark): lettering or a picture on flat hull, as a Decal part, with its twin when mirrored. */
export const addMark = (mark: MarkSpec): Edit => edit('addMark', mark);
/** Edit setMark(part, patch): a mark's text, font, color or height, where it is now. Its twin follows. */
export const setMark = (part: number, patch: MarkPatch): Edit => edit('setMark', part, patch);
/** Edit placeDecal(texture, where, opts?): a picture as a Decal part over faces, or at a point. `sources` as a mark's. */
export const placeDecal = (texture: string, where: DecalWhere, opts?: { readonly proudFt?: number; readonly sources?: SurfaceSources }): Edit => edit('placeDecal', texture, where, opts);
/** Edit copyToDecal(parts, outline): what the parts show inside an outline drawn on them, as a Decal part. */
export const copyToDecal = (parts: readonly number[], outline: readonly Vec3[]): Edit => edit('copyToDecal', parts, outline);
/** Edit makeLens(parts, kind, color, opts?): parts made into lenses. The game shows all lenses of a kind but Nav in one color; matchOthers sets it on them all. */
export const makeLens = (parts: readonly number[], kind: 'light' | 'nav' | 'beacon' | 'strobe', color: Rgb8, opts?: { readonly axis?: Vec3; readonly matchOthers?: boolean }): Edit => edit('makeLens', parts, kind, color, opts);
/** Edit addPanelLines(lines, opts?): panel lines on the hull. `join`: the network, by its part, that they become part of. */
export const addPanelLines = (lines: LineInput, opts?: LineLook & { readonly mirror?: MirrorPlane; readonly join?: number }): Edit => edit('addPanelLines', lines, opts);
/** Edit editPanelLines(part, patch): a network's points, lines or look; its strips are built anew on the hull as it is. */
export const editPanelLines = (part: number, patch: LinesPatch): Edit => edit('editPanelLines', part, patch);

/** An argument whose fields are in the type of the same name above; the tools' own forms (packages/tools) spell them out. */
const object = (description: string): S => ({ type: 'object', description });
const any = (description: string): S => ({ anyOf: [{ type: 'object' }, { type: 'null' }], description });
const point: S = { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a point [x, y, z] in feet' };
const picked: S = { type: 'array', items: { type: 'object' }, description: 'faces: { part, state?, faces? } each' };

const words = (...of: string[]): S => ({ enum: of, description: 'one of them' });
const orNull = (s: S): S => ({ anyOf: [s, { type: 'null' }], description: `${s.description}; null takes it off` });
const LAYER_BOX: S = { type: 'array', items: { type: 'integer', minimum: 0, maximum: 2048 }, minItems: 4, maxItems: 4, description: 'its box on the sheet, [x, y, width, height] in px from the top left; the whole sheet in a new layer' };
const FONT: S = {
  anyOf: [words('lcars', 'sans'), { type: 'object', properties: { file: { type: 'string', description: 'like textures/Plate.ttf' }, sha256: { type: 'string', description: "the SHA-256 of the file's bytes, 64 hex digits" } }, required: ['file', 'sha256'], description: 'a font file of the textures folder' }],
  description: "the font: 'lcars' (Antonio, narrow), 'sans' (Inter; a new text's) or a font file",
};
const COLOR: S = {
  anyOf: [
    { type: 'object', properties: { name: { type: 'string', description: 'its name' } }, required: ['name'], description: 'a design color' },
    { type: 'object', properties: { rgba: { type: 'array', items: { type: 'integer', minimum: 0, maximum: 255 }, minItems: 4, maxItems: 4, description: 'red, green, blue and alpha, each 0 to 255' } }, required: ['rgba'], description: 'a color of its own' },
  ],
  description: 'its color, { name } or { rgba }; white in a new text',
};
/** `text` of addLayer (`fresh`) and of setLayer. */
export const LAYER_TEXT = (fresh: boolean): S => ({
  type: 'object',
  properties: {
    text: { type: 'string', description: 'the text, one line of up to 400 characters' }, font: FONT, color: COLOR, rect: LAYER_BOX,
    align: { enum: ['left', 'center', 'right'], description: "where it lies across its box; 'center' in a new text" },
    hard: { type: 'boolean', description: 'true for no soft edges, for a 1-bit sheet' },
  },
  ...(fresh ? { required: ['text'] } : {}),
  description: `${fresh ? "a text layer's text" : 'what to change of a text layer'}: drawn as large as fits its box, never stretched`,
});
/** `screen` of addLayer (`fresh`) and of setLayer, which can take off what a display needn't have. */
export const LAYER_SCREEN = (fresh: boolean): S => {
  const may = fresh ? (s: S): S => s : orNull;
  const texts = (description: string): S => may({ type: 'array', items: { type: 'string' }, minItems: 1, maxItems: 200, description });
  return {
    type: 'object',
    properties: {
      layout: { enum: ['frame', 'header', 'sidebarMenu', 'split', 'schematic', 'readoutGrid', 'keypad', 'alert', 'doorPanel', 'consoleStrip', 'wallDisplay'], description: 'its layout; each fits some shapes of box only, and a refusal names those that fit' },
      style: { anyOf: [words('lcars', 'plain'), { type: 'object', properties: { own: { type: 'string', description: 'its name' } }, required: ['own'], description: 'a screen style of your own (setScreenStyle)' }], description: "its style; 'lcars' in a new display" },
      rect: LAYER_BOX,
      palette: may({ type: 'string', description: "one of its style's palettes" }),
      title: may({ type: 'string', description: 'its title' }),
      labels: texts('its labels, in place of filler words'),
      values: texts('its values, in place of filler numbers'),
      seed: { type: 'integer', description: 'another number gives other filler and shapes' },
      panelFt: { type: 'number', exclusiveMinimum: 0, description: 'the shorter side of the panel it is on, in feet; 0.75 in a new display' },
      distanceFt: { type: 'number', exclusiveMinimum: 0, description: 'how far it is read from, in feet, which sets its smallest lettering; 3.5 in a new display, 5 for a doorPanel' },
      silhouette: may(object("a schematic's ship, as shipOutline gives it; without it a plain stand-in is drawn")),
    },
    ...(fresh ? { required: ['layout'] } : {}),
    description: fresh ? "a display layer's display" : 'what to change of a display layer',
  };
};

export type SheetOp = 'setTrimSheet' | 'mapToStrip' | 'snapToStrip' | 'setTrimBands' | 'refitStrip' | 'mapToBest' | 'mirrorTwin' | 'addScreen' | 'setScreenStyle' | 'setDesignColors' | 'addMark' | 'setMark' | 'placeDecal' | 'copyToDecal' | 'makeLens' | 'addPanelLines' | 'editPanelLines';
export const SHEET_DOCS: Readonly<Record<SheetOp, EditDoc>> = {
  setTrimSheet: { summary: 'Makes a trim sheet, or changes its strips. Faces on it stay on their strips.', params: { texture: { anyOf: [{ type: 'string' }, { type: 'null' }], description: 'the sheet, or null for a new one' }, o: object('{ name?, strips, density?, widthFt?, into? }; a strip is { id?, name, heightFt, color, picture?, lines?, pattern?, kind? }') } },
  mapToStrip: { summary: 'Lays faces along a strip of a trim sheet, running on from part to part.', params: { faces: picked, opts: object("{ flip?, turn?, along?, lay?: 'fit', 'proportions', 'true' or 'like', from?, cut?, taper?, scale? }") } },
  snapToStrip: { summary: 'Moves UV islands onto a strip and scales them evenly to fill it.', params: { target: picked } },
  setTrimBands: { summary: 'Marks the strips and pieces of a finished picture, so that it is a trim sheet. The picture stays as it is.', params: { bands: any('{ size: [w, h], pxPerFt?, bands: [{ id?, name, top, bottom }], boxes?: [{ id?, name, rect }] } in px from the top left, or null to remove them') } },
  refitStrip: { summary: 'Lays the faces of a strip whose edges were moved on it again.', params: { opts: object('{ was? }: [x, y, w, h], where the strip was') } },
  mapToBest: { summary: 'Lays many faces at once, each run of them on the strip or piece that fits it best.', params: { faces: picked, opts: object("{ strips?, attempt?, within?, allowTurn?, leaveTextured?, flip?, lay?, from?, cut? }") } },
  mirrorTwin: { summary: 'Copies a part to the other side so that its text and pictures read right there.', params: { opts: object('{ axis?, at? }: the mirror plane; the live symmetry plane when left out') } },
  addScreen: { summary: 'Adds a display to a sheet, or on a new sheet. With on, the faces show it, lit by itself.', params: { sheet: { anyOf: [{ type: 'string' }, { type: 'null' }], description: 'the sheet, or null for a new one' }, o: object('{ layout, style?, palette?, title?, labels?, values?, seed?, panelFt?, distanceFt?, silhouette?, sizePx?, on? }') } },
  setScreenStyle: { summary: 'Adds or changes a screen style of your own, or removes it with null. Its displays are drawn again.', params: { style: any('{ colors: { background, accents, text, ink, dim }, corners, font, bar }, or null') } },
  setDesignColors: { summary: 'Sets or deletes design colors. With repaint, everything that uses one follows it; without, it keeps the old color.', params: { set: object('each color by name: [r, g, b], or null to delete it'), opts: object('{ repaint? }') } },
  addMark: { summary: 'Puts lettering or a picture on a flat place of the hull.', params: { mark: object("{ what: { text, font? } or { texture }, at, heightFt, normal?, up?, color?, mirror?, offsetFt?, overBends? }") } },
  setMark: { summary: "Changes a mark's text, font, color or height where it is now.", params: { patch: object('{ text?, font?, color?, heightFt? }') } },
  placeDecal: { summary: 'Places a picture as a decal over faces, or at a point.', params: { where: object('{ faces } or { at, normal, up?, sizeFt }'), opts: object('{ proudFt? }: how far off the surface') } },
  copyToDecal: { summary: 'Copies what the hull shows inside an outline onto a decal.', params: { outline: { type: 'array', items: point, minItems: 3, description: 'the outline, on the hull' } } },
  makeLens: { summary: 'Makes parts into lenses that glow. The game shows all Light, all Beacon and all Strobe lenses in one color each.', params: { kind: { enum: ['light', 'nav', 'beacon', 'strobe'], description: 'the kind of lens' }, color: { type: 'array', items: { type: 'integer', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 3, description: '[r, g, b]' }, opts: object('{ axis?, matchOthers? }: what a beacon turns about, and whether the others of its kind take the color') } },
  addPanelLines: { summary: 'Draws panel lines on the hull through points or along edges.', params: { lines: object('{ points: [[p, ...], ...] } or { edges: [[a, b], ...] }'), opts: object('{ inkFt?, opacity?, color?, mirror?, join? }') } },
  editPanelLines: { summary: 'Moves points of panel lines, removes lines or changes their look.', params: { patch: object('{ inkFt?, opacity?, color?, move?, remove?, rebuild? }') } },
};

// ------------------------------------------------------------------ the questions

/** Whether a mark fits at a place, and how it would lie there. */
export interface MarkSpot {
  /** Null: it fits. 'bent': the hull bends under it; 'edge': the hull ends or steps; 'blocked': something stands over it. */
  readonly why: 'bent' | 'edge' | 'blocked' | null;
  /** The box, with its margin: bottom left, bottom right, top right, top left, as the mark reads. */
  readonly corners: readonly [Vec3, Vec3, Vec3, Vec3];
  /** The faces in the way, or where the hull bends. */
  readonly faces: readonly UvSelection[];
  /** The largest height that would fit there, ft; null when it fits as it is, or at no height. */
  readonly fitsFt: number | null;
  /** How far a mark over bends is stretched at most: 1 is not at all. */
  readonly stretch: number;
  /** The marks under it, which lift it. */
  readonly over: number;
}
export interface LinesPreview {
  /** The lines as they run over the hull, on both sides with a mirror. */
  readonly runs: readonly (readonly Vec3[])[];
  /** Why they can't be built, in the words the edit refuses with; null when they can. */
  readonly problem: string | null;
}
/** A font file of the design's: by its file in the textures folder, and the SHA-256 of its bytes. */
export interface FontFile {
  readonly file: string;
  readonly sha256: string;
}
export interface RenderTextureOptions {
  /** 'source', the default: its layers in full color; 'game': its piece of the stored sheet, as the game shows it. */
  readonly as?: 'source' | 'game';
  /** These layers alone, by id, hidden ones too. Not with 'game'. */
  readonly layers?: readonly string[];
}

/** shipOutline(design, view): the ship's outline seen from a side, as a schematic display takes it (`silhouette`). It is a snapshot: a display never follows the hull by itself. */
export function shipOutline(d: Design, view: ShipOutline['view']): ShipOutline {
  return ask('shipOutline', [d, view]);
}

/** layerStamp(companion, texture, layer): a hash of what a layer shows: its settings, its pixels, its recipe and the style and fonts that names. By it a view tells that an edit changed the layer, as a text's changes no pixels. Null where there is no such texture in layers, or no such layer. */
export function layerStamp(c: Companion, texture: string, layer: string): string | null {
  return ask('layerStamp', [c, texture, layer]);
}

/** renderTexture(design, companion, texture, opts?): a texture's picture as a PNG. Changes nothing. */
export function renderTexture(d: Design, c: Companion, texture: string, opts?: RenderTextureOptions): Uint8Array {
  return ask('renderTexture', [d, c, texture, opts]);
}

/** markSpot(design, companion, mark): whether addMark would take `mark`, and where it would lie. The mirrored side is not in it. */
export function markSpot(d: Design, c: Companion, mark: MarkSpec): MarkSpot {
  return ask('markSpot', [d, c, mark]);
}

/** flatAreas(design, companion, mark): the faces of the hull where such a mark would fit somewhere, facing about its way. */
export function flatAreas(d: Design, c: Companion, mark: MarkSpec): readonly UvSelection[] {
  return ask('flatAreas', [d, c, mark]);
}

/** previewPanelLines(design, companion, lines, opts?): how lines would run over the hull, before addPanelLines builds them. */
export function previewPanelLines(d: Design, c: Companion, lines: LineInput, opts?: LineLook & { readonly mirror?: MirrorPlane }): LinesPreview {
  return ask('previewPanelLines', [d, c, lines, opts]);
}

/** fontFiles(companion): the font files the design's texts and screen styles name, each once. A host reads them from the textures folder and gives each to the core once (op `files.ownFont`). */
export function fontFiles(c: Companion): readonly FontFile[] {
  return ask('fontFiles', [c]);
}

// ------------------------------------------------------------------ trim sheets, drawn or marked on a picture

export interface TrimStripInfo {
  readonly id: string;
  readonly name: string;
  /** A strip repeats along; a piece is laid once; 'pictures' is a drawn sheet's row of displays, which takes no faces as a strip. */
  readonly kind: 'strip' | 'piece' | 'pictures';
  /** x, y, width, height in px of the sheet's `size`, from the top left. */
  readonly rect: readonly [number, number, number, number];
  /** Its height and its width once, null where the sheet's px a foot aren't known. */
  readonly heightFt: number | null;
  readonly widthFt: number | null;
  /** The faces whose middle lies on it, and those of them that reach past its edges. */
  readonly faces: number;
  readonly off: number;
}
export interface TrimInfo {
  /** Drydock draws it (setTrimSheet changes its strips); else its strips are marked on a picture (setTrimBands). */
  readonly drawn: boolean;
  readonly size: readonly [number, number];
  readonly pxPerFt: number | null;
  readonly strips: readonly TrimStripInfo[];
  /** Why no faces can be laid on it now, as a sentence. */
  readonly problem: string | null;
}
export interface OnStrips {
  readonly faces: readonly UvSelection[];
  readonly texture: string;
  /** Null: the texture has strips, and these lie across several or on none. */
  readonly strip: string | null;
}
/** How a face lies on its texture. Texture and strip, with `lay`, `flip` and `turn` as mapToStrip takes them, lay another face the same way. */
export interface Placement {
  readonly texture: string;
  /** The strip or piece it lies on; null for none. */
  readonly strip: string | null;
  /** Null when it lies in none of the three ways: then lay: 'like' with `scale` is the same way. */
  readonly lay: 'fit' | 'proportions' | 'true' | null;
  readonly flip: boolean;
  readonly turn: boolean;
  readonly scale: Required<StripScale>;
}
export interface TrimProposal {
  /** Read from the UVs of the faces that show it, or from the picture's own rows. */
  readonly from: 'faces' | 'picture';
  /** Ready for setTrimBands. */
  readonly bands: TrimBands;
  /** The faces that show the picture, those the strips were read from, and those left out: across several strips, or repeating it up and down. */
  readonly faces: number;
  readonly used: number;
  readonly across: number;
  readonly tiled: number;
}
export interface TooTall {
  readonly stripFt: number;
  /** 0 without any. */
  readonly tallestFt: number;
  readonly faces: readonly UvSelection[];
}
export interface BestStrips {
  /** The faces it lays, and on which strips. */
  readonly faces: number;
  readonly strips: readonly { readonly strip: string; readonly faces: number }[];
  /** The faces that nothing fits. */
  readonly none: readonly UvSelection[];
  /** The faces left for their texture, and for a pinned corner. */
  readonly textured: number;
  readonly pinned: number;
  /** Whether another attempt gives another choice. */
  readonly others: boolean;
}

export type FaceKind = 'walls' | 'floors' | 'ceilings' | 'slopes' | 'tops' | 'doors' | 'furniture' | 'other';
/** What a strip or piece is used for. A door's faces count once, as it stands closed. Areas in ft². */
export interface PlaceUse {
  readonly id: string;
  readonly name: string;
  readonly kind: 'strip' | 'piece' | 'pictures';
  /** x, y, width, height in px of `size`. */
  readonly rect: readonly [number, number, number, number];
  readonly faces: number;
  readonly parts: number;
  readonly doors: number;
  readonly area: number;
  /** Largest first. */
  readonly kinds: readonly { readonly kind: FaceKind; readonly area: number }[];
  /** Largest first; `room` is its place in TrimUse.rooms. A door is in none. */
  readonly rooms: readonly { readonly room: number; readonly area: number }[];
  /** Shares of the area: at the sheet's own scale, even at another, stretched. */
  readonly laid: { readonly trueSize: number; readonly even: number; readonly stretched: number };
  /** How far its faces reach across it, in feet, at 10, 50 and 90% of the area. */
  readonly across: readonly [number, number, number];
  /** The share of the area that faces up or down, within 45 degrees, whatever it is of: over half, and `across` is a width. */
  readonly flat: number;
  /** Px a foot along it and across it, at the middle of the area. */
  readonly scale: readonly [number, number];
}
export interface TrimUse {
  /** The strips come from the notes, or were found from the faces. */
  readonly from: 'notes' | 'faces';
  /** It counts as a trim sheet: strips in the notes, or three found. */
  readonly sheet: boolean;
  readonly drawn: boolean;
  /** The picture of its slot; on none, that of its layers, or 1 x 1 where it has none and nobody knows. */
  readonly size: readonly [number, number];
  readonly pxPerFt: number | null;
  readonly faces: number;
  readonly parts: number;
  readonly area: number;
  /** Strips by row, then pieces by row and column. */
  readonly places: readonly PlaceUse[];
  readonly rooms: readonly string[];
  /** Rows no face shows: the first and how many. */
  readonly unused: readonly (readonly [number, number])[];
  readonly problem: string | null;
  /** Four numbers a face as the user sees one: its place in `places` or -1, its island, its room or -1, 1 where the view shows its state. */
  readonly faceRows: Int32Array;
  /** Four numbers a stored face: its part, its state or -1, its number in the part, the face it is of. */
  readonly storedRows: Int32Array;
  /** The edges of the faces in the state the view shows, in the order of the faces: both ends in feet (6 an edge), the same ends as UVs (4), and its face, the face in the same plane across it or -1, 1 where the picture runs on across it (3). */
  readonly edgeAt: Float32Array;
  readonly edgeUv: Float32Array;
  readonly edgeOf: Int32Array;
}

/** trimOf(design, companion, texture): a texture's strips and pieces, wherever they come from; null for one without. */
export function trimOf(d: Design, c: Companion, texture: string): TrimInfo | null {
  return ask('trimOf', [d, c, texture]);
}

/** stripsOfFaces(design, companion, faces): which strip or piece faces lie on, a list each. Faces on textures without strips aren't in it. */
export function stripsOfFaces(d: Design, c: Companion, faces: readonly UvSelection[]): readonly OnStrips[] {
  return ask('stripsOfFaces', [d, c, faces]);
}

/** proposeTrim(design, companion, texture, opts?): strips and pieces for a finished picture, from the faces that show it, else from the picture. `sources`: its PNG by texture id, for one that is on no slot yet. */
export function proposeTrim(d: Design, c: Companion, texture: string, opts?: { readonly from?: 'faces' | 'picture'; readonly sources?: SurfaceSources }): TrimProposal {
  return ask('proposeTrim', [d, c, texture, opts]);
}

/** trimUse(design, companion, texture): what each strip and piece of a texture is used for on the ship, and its faces one by one. For a page, which asks it once for a design and a texture. */
export function trimUse(d: Design, c: Companion, texture: string): TrimUse {
  return ask('trimUse', [d, c, texture]);
}

/** stripRun(design, companion, faces): the faces with the rest of the run each is in, across parts: on past every edge that a strip would run over, as far as the faces stay as high. */
export function stripRun(d: Design, c: Companion, faces: readonly UvSelection[]): readonly UvSelection[] {
  return ask('stripRun', [d, c, faces]);
}

/** tooTall(design, companion, faces, texture, strip, opts?): the faces that mapToStrip at true size refuses without `cut`. */
export function tooTall(d: Design, c: Companion, faces: readonly UvSelection[], texture: string, strip: string, opts?: MapStripOptions): TooTall {
  return ask('tooTall', [d, c, faces, texture, strip, opts]);
}

/** bestStrips(design, companion, faces, texture, opts?): what mapToBest with the same arguments does. */
export function bestStrips(d: Design, c: Companion, faces: readonly UvSelection[], texture: string, opts?: BestOptions): BestStrips {
  return ask('bestStrips', [d, c, faces, texture, opts]);
}

/** placementOf(design, companion, face): how one face lies on its texture, read from its UVs, so of a face laid by hand too. Null for one whose UVs have no size. */
export function placementOf(d: Design, c: Companion, face: UvSelection): Placement | null {
  return ask('placementOf', [d, c, face]);
}

// SPDX-License-Identifier: MIT
// Strips as faces take them, whether Drydock draws the sheet or the strips are marked on a finished picture: Map on one strip,
// the way to lay that is kept for the next map, Map to Best Strips with Try Another, and Pick Run. The rows with their
// buttons are the pane's (surface/pane/strip-rows.ts).
//
// Prior art: Zen UV's Fit to Trim and Keep Proportions, and hotspot mapping (Zen UV, Source 2 Hammer), which picks the
// rectangle by size and steps through the ones that fit alike.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { noAnswer } from '../../core-log';
import type { DocumentHost } from '../../document';
import { icon } from '../../icons';
import { grouped } from '../../status-budget';
import { formatLength } from '../../units';
import { countWhole } from '../face-pick';
import { linkedEdits, linkedFaces } from '../linked-paint';
import { listOf } from '../paint/layer-rules';
import { bandsOf } from '../use-faces';
import { givenName } from '../use-words';
import { button, endTrial, trial, type SheetsDeps } from './form';
import { stripRows, trimOf } from './trim-editor';

/** The ways to lay that the user picks among; 'like' is the eyedropper's. */
export type Lay = Exclude<api.StripLay, 'like'>;
export const LAYS: readonly Lay[] = ['proportions', 'fit', 'true'];
/** How a strip that keeps its proportions goes over faces that aren't as high all along (core's `taper`). */
export type Taper = 'auto' | 'straight' | 'both';
export const TAPERS: readonly Taper[] = ['auto', 'straight', 'both'];

/**
 * How faces are laid on a strip, and the strip last used: kept while the window is open. `ticks`: the strips, by texture and
 * id, whose tick the user turned from what it starts as (strips take part in Map to Best Strips, pieces don't).
 */
export const mapping = { flip: false, turn: false, lay: 'proportions' as Lay, taper: 'auto' as Taper, leaveTextured: true, ticks: new Set<string>(), last: null as { texture: string; strip: string } | null };

/** The textures faces were laid on by a strip since their design was opened: moving a strip's edge then concerns them. */
const mapped = new WeakMap<object, Set<string>>();
export const wasMapped = (h: object, texture: string): boolean => mapped.get(h)?.has(texture) === true;
export function noteMapped(h: object, texture: string): void {
  (mapped.get(h) ?? mapped.set(h, new Set()).get(h)!).add(texture);
}

// ---------------------------------------------------------------- what is there

export interface StripOn {
  readonly id: string;
  /** What it is called on the page (shownNames), which isn't always the name that is stored. */
  readonly name: string;
  readonly kind: api.TrimStripInfo['kind'];
}
export interface StripSheet {
  readonly texture: api.SurfaceTexture;
  /** Marked on a finished picture; else Drydock draws the sheet. */
  readonly marked: boolean;
  readonly strips: readonly StripOn[];
}

/** A design with its notes, as the page shows it. */
type On = Pick<DocumentHost, 'design' | 'companion'>;

/** A strip or piece with the name as it is stored, and where it lies: x, y, width, height in px of the picture. */
export interface StoredStrip extends StripOn {
  readonly rect: readonly [number, number, number, number];
}

/** The name somebody typed, or null for one that is only numbered, as "Strip 23" is. */
export const typedName = (name: string): string | null => givenName({ name } as api.PlaceUse);

/** `places` in the order of the picture, as the core answers them: strips by row, then pieces by row and column. */
const inOrder = <T extends Pick<StoredStrip, 'kind' | 'rect'>>(places: readonly T[]): T[] =>
  [...places].sort((a, b) => Number(a.kind === 'piece') - Number(b.kind === 'piece') || a.rect[1] - b.rect[1] || a.rect[0] - b.rect[0]);

/**
 * What the strips and pieces of a sheet are called, by id: the name somebody typed, else "Strip 4" and "Piece 2" by their place on the
 * picture. The number a strip was stored with is another once one was drawn or removed above it, so it is never shown.
 */
export function shownNames(places: readonly StoredStrip[]): ReadonlyMap<string, string> {
  const t = TEXT.surface.sheets.picture;
  let strips = 0, pieces = 0;
  return new Map(inOrder(places).map((p) => {
    const plain = p.kind === 'piece' ? t.pieceName(++pieces) : t.stripName(++strips);
    return [p.id, typedName(p.name) ?? plain];
  }));
}

/** The strips `b` marks, as they are stored. `unnamed`: the id of one that is new. */
export function markedStrips(b: api.TrimBandsInput, unnamed = ''): StoredStrip[] {
  return [
    ...b.bands.map((x): StoredStrip => ({ id: x.id ?? unnamed, name: x.name, kind: 'strip', rect: [0, x.top, b.size[0], x.bottom - x.top] })),
    ...(b.boxes ?? []).map((x): StoredStrip => ({ id: x.id ?? unnamed, name: x.name, kind: 'piece', rect: x.rect })),
  ];
}

/** Those of texture `id`, drawn or marked, from the design's notes; null when it has none there. */
function storedOn(h: On, id: string | null): { readonly texture: api.SurfaceTexture; readonly marked: boolean; readonly strips: readonly StoredStrip[] } | null {
  const drawn = trimOf(h.companion, id);
  if (drawn) {
    const rows = stripRows(drawn.strips, drawn.recipe.pxPerFt);
    return { texture: drawn.texture, marked: false, strips: drawn.strips.map((s, i) => ({ id: s.id, name: s.name, kind: s.kind === 'pictures' ? 'pictures' : 'strip', rect: [0, rows[i]![0], 0, rows[i]![1]] })) };
  }
  const t = listOf(h)?.textures.find((x) => x.id === id);
  return t?.trim ? { texture: t, marked: true, strips: markedStrips(t.trim) } : null;
}

const called = (places: readonly StoredStrip[]): StripOn[] => {
  const names = shownNames(places);
  return inOrder(places).map((p) => ({ id: p.id, name: names.get(p.id)!, kind: p.kind }));
};

/** The strips and pieces of texture `id`, drawn or marked, from the design's notes, in the order and by the names of the pane's rows; null when it has none there, as a found sheet has (OpenTexture.use holds those). */
export function stripsOn(h: On, id: string | null): StripSheet | null {
  const at = storedOn(h, id);
  return at && { ...at, strips: called(at.strips) };
}

/** The same of a sheet that may be found: the notes' strips, and while they have none, those of the core's answer `use`. */
export function stripsIn(h: On, texture: string, use: api.TrimUse | null): readonly StripOn[] {
  return stripsOn(h, texture)?.strips ?? (use ? called(use.places) : []);
}

/** The strips marked on texture `id` as setTrimBands takes them, or null when the notes have none. */
export function bandsIn(h: On, id: string): api.TrimBandsInput | null {
  const t = h.companion.surface?.textures.find((x) => x.id === id)?.trim;
  return t ? { size: t.size, bands: t.bands, ...(t.boxes?.length ? { boxes: t.boxes } : {}) } : null;
}

/** Core's notes on `edits`, with each strip called as the page calls it: core has the names as they are stored. */
export function notesShown(h: On, edits: readonly api.Edit[], notes: readonly string[]): string[] {
  const names = edits.flatMap((e) => (e.op === 'withLinked' ? (e.args[1] as readonly api.Edit[]) : [e])).flatMap((e): (readonly [string, string])[] => {
    const [texture, strip] = e.op === 'mapToStrip' ? [e.args[1], e.args[2]] : e.op === 'refitStrip' ? [e.args[0], e.args[1]] : [];
    const at = typeof texture === 'string' ? storedOn(h, texture) : null;
    const was = at?.strips.find((x) => x.id === strip)?.name, now = at && shownNames(at.strips).get(strip as string);
    return was !== undefined && now && was !== now ? [[was, now]] : [];
  });
  return notes.map((n) => {
    for (const [was, now] of names) for (const how of ['along', 'on']) if (n.includes(` laid ${how} ${was} of `)) return n.replace(` laid ${how} ${was} of `, () => ` laid ${how} ${now} of `);
    return n;
  });
}

export const stripSheets = (h: On): readonly StripSheet[] => (listOf(h)?.textures ?? []).flatMap((t) => stripsOn(h, t.id) ?? []);

/** Where the strips lie on their sheet and how high they are, from the design's notes alone: this is asked at every pick. */
export interface StripPlaces {
  readonly size: readonly [number, number] | null;
  /** Null: the picture's scale isn't known. */
  readonly pxPerFt: number | null;
  readonly rects: ReadonlyMap<string, readonly [number, number, number, number]>;
}
export function placesOf(h: On, id: string): StripPlaces {
  const drawn = trimOf(h.companion, id);
  if (drawn) {
    const { pxPerFt } = drawn.recipe;
    const rows = stripRows(drawn.strips, pxPerFt);
    return { size: null, pxPerFt, rects: new Map(drawn.strips.map((s, i) => [s.id, [0, rows[i]![0], 0, rows[i]![1]] as const])) };
  }
  const t = listOf(h)?.textures.find((x) => x.id === id)?.trim;
  if (!t) return { size: null, pxPerFt: null, rects: new Map() };
  return { size: t.size, pxPerFt: t.pxPerFt ?? null, rects: new Map([...t.bands.map((b) => [b.id, [0, b.top, t.size[0], b.bottom - b.top]] as const), ...(t.boxes ?? []).map((b) => [b.id, b.rect] as const)]) };
}

/** PNGs for a map on a texture that is on no slot yet; none for one that is. */
async function sourcesFor(d: Partial<Pick<SheetsDeps, 'sources'>>, t: api.SurfaceTexture): Promise<{ sources?: api.SurfaceSources }> {
  return t.place || !d.sources ? {} : { sources: await d.sources() };
}

/** What core says of a texture's strips, the faces on each among it: it goes over every face of the ship, so it is asked only where an edge was moved, once a design. */
const infos = new WeakMap<object, Map<string, api.TrimInfo | null>>();
export function trimInfo(h: Pick<DocumentHost, 'design' | 'companion'>, texture: string): api.TrimInfo | null {
  const mine = infos.get(h.companion) ?? new Map<string, api.TrimInfo | null>();
  infos.set(h.companion, mine);
  // The counts are of the design's faces: a step on those alone leaves the notes as they were.
  const key = `${texture} ${designNumber(h.design)}`;
  let got = mine.get(key);
  if (got === undefined) {
    try {
      got = api.trimOf(h.design, h.companion, texture);
    } catch (err) {
      noAnswer("a texture's strips", err);
      got = null;
    }
    mine.set(key, got);
  }
  return got;
}
const numbers = new WeakMap<object, number>();
let numberOf = 0;
const designNumber = (d: object): number => numbers.get(d) ?? (numbers.set(d, ++numberOf), numberOf);

/** How many faces `faces` names, as the user has them in design `d`: one that is stored as two triangles is one. Without `d`, the stored ones. A whole part isn't counted. */
export const countFaces = (faces: readonly api.UvSelection[], d?: api.Design): number =>
  faces.reduce((n, x) => n + (!Array.isArray(x.faces) ? 0 : d ? countWhole(d, x.part, typeof x.state === 'number' ? x.state : undefined, x.faces as readonly number[]) : x.faces.length), 0);

/** What puts the strips of a found sheet in the notes: the first edit on it makes them part of its own step. None when they are there. */
function keeping(h: On, texture: string, use: api.TrimUse | null): readonly api.Edit[] {
  return use?.from === 'faces' && !stripsOn(h, texture) ? [api.setTrimBands(texture, bandsOf(use))] : [];
}

/** `ask` on the design as it is after `first`, which changes its notes alone; the refusal when `first` can't be. */
function asKept<T>(h: On, first: readonly api.Edit[], ask: (on: On) => T): { readonly got: T } | { readonly refused: string } {
  if (!first.length) return { got: ask(h) };
  const t = trial(h, first);
  if ('refused' in t) return t;
  try {
    return { got: ask({ design: h.design, companion: t.companion }) };
  } finally {
    endTrial(t, h.design);
  }
}

// ---------------------------------------------------------------- one strip

/** The way to lay. It is sent every time: left out, core stretches over the height, as it did before there were three. */
const wayNow = (): { lay: Lay; taper?: Taper } => ({ lay: mapping.lay, ...(mapping.lay === 'proportions' && mapping.taper !== 'auto' ? { taper: mapping.taper } : {}) });
/** What Map lays with: the row of three, Flip and Turn. */
export const layNow = (): api.MapStripOptions => ({ flip: mapping.flip, turn: mapping.turn, ...wayNow() });

/**
 * Faces laid along a strip, as one step. At true size, faces taller than it are cut on a yes. `use`: the core's answer for the
 * texture; when its strips were found and aren't in the notes yet, the same step puts them there first (setTrimBands).
 */
export async function mapFaces(d: Pick<SheetsDeps, 'host' | 'faces' | 'status' | 'commit' | 'ask' | 'units' | 'sources'>, texture: string, strip: string, faces: readonly api.UvSelection[] = d.faces(), use: api.TrimUse | null = null): Promise<boolean> {
  const h = d.host();
  const t = TEXT.surface.sheets.strips;
  if (!faces.length) return d.status(TEXT.surface.sheets.pickFaces, 'note'), false;
  const first = keeping(h, texture, use);
  let opts = layNow();
  const asked = asKept(h, first, (on) => {
    const sheet = stripsOn(on, texture);
    const s = sheet?.strips.find((x) => x.id === strip);
    if (!sheet || !s) return null;
    let tall: api.TooTall | null = null;
    try {
      if (opts.lay === 'true') tall = api.tooTall(on.design, on.companion, linkedFaces(on.companion, faces), texture, strip, opts);
    } catch (err) {
      // The map itself says why it can't be, in core's words.
      noAnswer('the faces taller than a strip', err);
    }
    return { texture: sheet.texture, name: s.name, tall };
  });
  if ('refused' in asked) return d.status(asked.refused, 'problem'), false;
  if (!asked.got) return d.status(TEXT.surface.sheets.gone, 'note'), false;
  const { name, tall } = asked.got;
  if (tall?.faces.length) {
    const u = d.units();
    if ((await d.ask(t.cutAsk(countFaces(tall.faces, h.design), name, formatLength(tall.stripFt, u), formatLength(tall.tallestFt, u)), [t.cut, TEXT.surface.sheets.cancel])) !== 0) return false;
    if (d.host() !== h) return false;
    opts = { ...opts, cut: true };
  }
  mapping.last = { texture, strip };
  const sources = await sourcesFor(d, asked.got.texture);
  // A step may have come while it was asked or read, and put the strips in the notes.
  const edits = linkedEdits(h.companion, [...keeping(h, texture, use), api.mapToStrip(faces, texture, strip, { ...opts, ...sources })]);
  if (!(await d.commit(TEXT.surface.sheets.steps.map(name), edits, h))) return false;
  noteMapped(h, texture);
  return true;
}

/**
 * Strip or piece `place` of the open texture named `name`, as one step: setTrimBands, which also puts a found sheet's strips in the
 * notes. False for a sheet Drydock draws, whose form has the names. The pane's rows and the strip's card both rename by it.
 */
export async function renameStrip(d: SheetsDeps, texture: string, use: api.TrimUse, place: string, name: string): Promise<boolean> {
  const h = d.host();
  if (use.drawn || trimOf(h.companion, texture)) return false;
  const now = bandsIn(h, texture) ?? bandsOf(use);
  const all = [...now.bands, ...(now.boxes ?? [])];
  const at = all.findIndex((x) => x.id === place);
  if (at < 0) return d.status(TEXT.surface.sheets.gone, 'note'), false;
  // Left empty, or with a number for a name, it is called by its number again; one that is keeps it.
  const to = typedName(name);
  if (to === typedName(all[at]!.name)) return false;
  const put = (as: string): api.TrimBandsInput => {
    const named = <T extends { readonly id?: string; readonly name: string }>(x: T): T => (x.id === place ? { ...x, name: as } : x);
    return { ...now, bands: now.bands.map(named), ...(now.boxes ? { boxes: now.boxes.map(named) } : {}) };
  };
  const plain = shownNames(markedStrips(put(''))).get(place)!;
  return d.commit(TEXT.surface.sheets.picture.steps.rename(to ?? plain), [api.setTrimBands(texture, put(to ?? plain))], h);
}

// ---------------------------------------------------------------- the best strips

/** Whether strip `s` of `texture` takes part in Map to Best Strips. A drawn sheet's row of pictures never does. */
export const ticked = (texture: string, s: StripOn): boolean => s.kind !== 'pictures' && (s.kind === 'strip') !== mapping.ticks.has(`${texture} ${s.id}`);
/** Turns the tick of strip `id`. */
export function turnTick(texture: string, id: string): void {
  const key = `${texture} ${id}`;
  if (!mapping.ticks.delete(key)) mapping.ticks.add(key);
}

/** The last Map to Best Strips, while Try Another can take its place. */
interface Best {
  readonly host: DocumentHost;
  readonly texture: string;
  readonly faces: readonly api.UvSelection[];
  /** The design as it was before the step, with the strips in its notes: each try is worked out on that. */
  readonly before: { readonly design: api.Design; readonly companion: api.Companion };
  /** What put them there in the same step, when they were found: each try does it too. */
  readonly first: readonly api.Edit[];
  readonly opts: api.BestOptions;
  version: number | null;
  attempt: number;
  got: api.BestStrips;
}
let best: Best | null = null;
let trying = false;

/** The last Map to Best Strips on `h` for Try Another and its line, or null once another step came after it. */
export function bestNow(h: DocumentHost, texture: string | null = null): Best | null {
  if (!best || best.host !== h || (texture !== null && best.texture !== texture)) return null;
  // While another try is made the panel is drawn anew at its step, before the version it left is known here.
  if (!trying && (best.version === null || (h.lastStepVersion != null && h.lastStepVersion !== best.version))) best = null;
  return best;
}
export function forgetBest(): void {
  best = null;
}

function sayBest(a: api.BestStrips, d: api.Design): string {
  const none = countFaces(a.none, d);
  return TEXT.surface.sheets.strips.laid(grouped(a.faces), a.faces, a.strips.length, grouped(none), none);
}

/** How many faces the last try left, as they fit no strip. */
export const leftOver = (b: Best): number => countFaces(b.got.none, b.before.design);

/** Which strips a try chose, and what it left: the lines under the button. */
export function bestLines(b: Best): string[] {
  const t = TEXT.surface.sheets.strips;
  const names = new Map(stripsOn(b.host, b.texture)?.strips.map((s) => [s.id, s.name]));
  const chosen = [...b.got.strips].sort((x, y) => y.faces - x.faces).map((s) => `${names.get(s.strip) ?? s.strip} ${grouped(s.faces)}`);
  // A real sheet has dozens of strips, whose names would push the list out of sight.
  const named = chosen.length > 5 ? [...chosen.slice(0, 4), t.moreStrips(chosen.length - 4)] : chosen;
  return [named.join(', '), ...(b.got.textured ? [t.textured(grouped(b.got.textured), b.got.textured)] : []), ...(b.got.pinned ? [t.pinned(grouped(b.got.pinned), b.got.pinned)] : [])];
}

/** Each run of the picked faces on the ticked strip that fits it best, as one step. `use`: as mapFaces takes it. */
export async function mapBest(d: SheetsDeps, texture: string, use: api.TrimUse | null = null): Promise<boolean> {
  const t = TEXT.surface.sheets.strips;
  const h = d.host();
  const faces = linkedFaces(h.companion, d.faces());
  if (!faces.length) return d.status(TEXT.surface.sheets.pickFaces, 'note'), false;
  const first = keeping(h, texture, use);
  const kept = asKept(h, first, (on): On => ({ design: on.design, companion: on.companion }));
  if ('refused' in kept) return d.status(kept.refused, 'problem'), false;
  const before = kept.got;
  const sheet = stripsOn(before, texture);
  if (sheet && placesOf(before, texture).pxPerFt === null) return d.status(t.bestNoScale, 'note'), false;
  const strips = sheet?.strips.filter((s) => ticked(texture, s)).map((s) => s.id) ?? [];
  if (!strips.length) return d.status(t.noneTicked, 'note'), false;
  const opts: api.BestOptions = { strips, leaveTextured: mapping.leaveTextured, flip: mapping.flip, ...wayNow(), ...(sheet ? await sourcesFor(d, sheet.texture) : {}) };
  let got: api.BestStrips;
  try {
    got = api.bestStrips(before.design, before.companion, faces, texture, opts);
  } catch (err) {
    return d.status(refusal(err), 'problem'), false;
  }
  const none = countFaces(got.none, before.design);
  if (!got.faces) return d.status([t.nothingLaid(grouped(none), none), ...(got.textured ? [t.textured(grouped(got.textured), got.textured)] : [])].join(' '), 'note'), false;
  if (!(await d.commit(t.bestStep, linkedEdits(h.companion, [...first, api.mapToBest(faces, texture, opts)]), h))) return false;
  noteMapped(h, texture);
  best = { host: h, texture, faces, before, first, opts, version: h.lastVersion, attempt: 0, got };
  d.status(sayBest(got, before.design), 'note');
  return true;
}

/** Another choice in the place of the last one: the same step, made again. */
export async function tryAnother(d: SheetsDeps): Promise<boolean> {
  const t = TEXT.surface.sheets.strips;
  const b = bestNow(d.host());
  if (!b || b.version === null) return d.status(t.noLastBest, 'note'), false;
  if (!b.got.others) return d.status(t.noOther, 'note'), false;
  if (trying) return false;
  trying = true;
  try {
    const attempt = b.attempt + 1, opts = { ...b.opts, attempt };
    const got = api.bestStrips(b.before.design, b.before.companion, b.faces, b.texture, opts);
    const r = await b.host.amend(b.version, t.bestStep, linkedEdits(b.before.companion, [...b.first, api.mapToBest(b.faces, b.texture, opts)]));
    if (r === 'stale') {
      best = null;
      return d.status(t.noLastBest, 'note'), false;
    }
    Object.assign(b, { version: b.host.lastVersion, attempt, got });
    d.status(sayBest(got, b.before.design), 'note');
    return true;
  } catch (err) {
    return d.status(refusal(err), 'problem'), false;
  } finally {
    trying = false;
  }
}

const refusal = (err: unknown): string => (err instanceof Error ? err.message : String(err)).replace(/^\w+: /, '');

// ---------------------------------------------------------------- a run

/** The pick grown to the whole run each picked face is in, across parts. */
export function pickRun(d: Pick<SheetsDeps, 'host' | 'faces' | 'status' | 'pick'>): boolean {
  const faces = d.faces();
  const why = whyNoRun(faces);
  if (why !== null || !d.pick) return d.status(why ?? '', 'note'), false;
  const h = d.host();
  let run: readonly api.UvSelection[];
  try {
    run = api.stripRun(h.design, h.companion, faces);
  } catch (err) {
    return d.status(refusal(err), 'problem'), false;
  }
  d.pick(run);
  return true;
}
/** Why Pick Run has nothing to go on from: it takes faces, not whole parts. */
export const whyNoRun = (faces: readonly api.UvSelection[]): string | null => (faces.length && faces.every((x) => Array.isArray(x.faces)) ? null : TEXT.surface.sheets.strips.runNeedsFaces);

// ---------------------------------------------------------------- pictures

/** A texture's picture for the page: `url` shows the whole sheet, `size` big, and `rect` is the texture's piece of it. */
export interface PictureOf {
  readonly url: string;
  readonly size: readonly [number, number];
  readonly rect: readonly [number, number, number, number] | null;
}

/** Puts the square part at the left of region `r` (px of a picture `of`) in `box`, `side` px large. */
export function showPiece(box: HTMLElement, p: PictureOf, of: readonly [number, number], r: readonly [number, number, number, number], side: number): void {
  const [px, py, pw, ph] = p.rect ?? [0, 0, p.size[0], p.size[1]];
  const kx = pw / of[0], ky = ph / of[1];
  const k = side / Math.max(1e-6, Math.min(r[2] * kx, r[3] * ky));
  Object.assign(box.style, { backgroundImage: `url(${p.url})`, backgroundSize: `${p.size[0] * k}px ${p.size[1] * k}px`, backgroundPosition: `${-(px + r[0] * kx) * k}px ${-(py + r[1] * ky) * k}px` });
}

/** The trash button of a strip's label. */
export function trashButton(label: string, run: () => void): HTMLButtonElement {
  const b = button('', label, run, 'sh-tool');
  b.append(icon('trash'));
  b.setAttribute('aria-label', label);
  return b;
}

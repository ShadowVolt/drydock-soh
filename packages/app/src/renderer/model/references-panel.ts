// SPDX-License-Identifier: MIT
// The References group of the Model workspace's right panel: pictures on planes in the view, as Blender's reference
// images. Add picture… picks a file (main's dialog), turns a JPEG or WebP into a PNG,
// brings it down to 4096 px on its longest side while it is decoded, keeps it in the design's references folder and
// puts it on a view. Add from link… does the same with pictures main downloads once the user approves them, all as one
// undo step (addPictures, which Claude's add_reference_from_url uses too). Each row changes one plane as one companion
// edit; what a plane is and how it scales and moves is core's.
import * as api from '@drydock-soh/core/api';
import { imageKind } from '../../shared/image-kind';
import type { FetchedPicture } from '../../shared/ipc';
import { TEXT } from '../../shared/text';
import { withKeys } from '../../shared/keys';
import { icon, type IconName } from '../icons';
import { parseLength, toDisplay } from '../units';
import type { WorkspaceContext } from '../workspaces';
import { planeEntry } from '../view/item-math';
import { planeOf, planeOnView } from './reference-selection';

export { imageKind };

/** The name a picture is kept under: its extension made `.png` ('side.jpg' is 'side.png'). */
export function pngName(name: string): string {
  const base = name.split(/[\\/]/).pop() ?? name;
  const dot = base.lastIndexOf('.');
  return `${dot > 0 ? base.slice(0, dot) : base}.png`;
}


/** The longest side a picture is kept at: under WebGL's usual largest texture. */
const PICTURE_LIMIT_PX = 4096;
/** The views a new picture can go on, in the row's order; Left is the default, as set_reference's. */
const VIEWS: readonly api.ReferenceView[] = ['front', 'back', 'left', 'right', 'top', 'bottom'];

/**
 * A JPEG's EXIF orientation, 1 to 8, from the Orientation tag (0x0112) in IFD0 of its APP1 Exif block, in either byte
 * order. 1 (no turn) for anything else: no Exif block, a broken one, a value out of range, or not a JPEG. Only the
 * bytes it needs are read, each checked against the end of the segment and of the file, and nothing is allocated, so a
 * hostile length or offset costs nothing.
 */
export function exifOrientation(bytes: Uint8Array): number {
  if (imageKind(bytes) !== 'jpeg') return 1;
  const at = (i: number): number => bytes[i] ?? 0;
  let i = 2;
  while (i + 3 < bytes.length) {
    if (at(i) !== 0xff) return 1;
    const m = at(i + 1);
    if (m === 0xff) {
      i++;
      continue;
    }
    if ((m >= 0xd0 && m <= 0xd9) || m === 0x01) {
      i += 2;
      continue;
    }
    // The pixels start at SOS: no headers after it.
    if (m === 0xda) return 1;
    const len = (at(i + 2) << 8) | at(i + 3);
    if (len < 2) return 1;
    if (m === 0xe1) {
      const o = tiffOrientation(bytes, i + 4, Math.min(i + 2 + len, bytes.length));
      if (o !== null) return o;
    }
    i += 2 + len;
  }
  return 1;
}

/** The Orientation in an APP1 body at [start, end) if it is "Exif\0\0" and a sound TIFF IFD0 holds one, else null. */
function tiffOrientation(bytes: Uint8Array, start: number, end: number): number | null {
  const EXIF = [0x45, 0x78, 0x69, 0x66, 0, 0];
  if (start + EXIF.length + 8 > end || EXIF.some((b, k) => bytes[start + k] !== b)) return null;
  const t = start + EXIF.length;
  const le = bytes[t] === 0x49 && bytes[t + 1] === 0x49;
  if (!le && !(bytes[t] === 0x4d && bytes[t + 1] === 0x4d)) return null;
  // Only called with i + 1 < end.
  const u16 = (i: number): number => (le ? bytes[i]! | (bytes[i + 1]! << 8) : (bytes[i]! << 8) | bytes[i + 1]!);
  const u32 = (i: number): number => (le ? u16(i) + u16(i + 2) * 0x10000 : u16(i) * 0x10000 + u16(i + 2));
  if (u16(t + 2) !== 42) return null;
  const off = u32(t + 4);
  if (off < 8 || t + off + 2 > end) return null;
  const ifd = t + off;
  const count = u16(ifd);
  for (let k = 0; k < count; k++) {
    const e = ifd + 2 + 12 * k;
    if (e + 12 > end) return null;
    if (u16(e) !== 0x0112) continue;
    // A SHORT, one of them: the value sits in the entry's first two bytes.
    if (u16(e + 2) !== 3 || u32(e + 4) < 1) return null;
    const v = u16(e + 8);
    return v >= 1 && v <= 8 ? v : null;
  }
  return null;
}

/**
 * A picture's [width, height] in pixels as it shows, from its header, without decoding it: a PNG's IHDR, a JPEG's frame
 * (SOF) marker, turned when its EXIF orientation is 5 to 8 (the browser applies it while it decodes), a WebP's VP8X,
 * VP8 or VP8L chunk. Null when the header can't be read.
 */
export function imageSize(bytes: Uint8Array): [number, number] | null {
  const size = headerSize(bytes);
  return size && exifOrientation(bytes) >= 5 ? [size[1], size[0]] : size;
}

/** The [width, height] a picture's header gives, as stored. */
function headerSize(bytes: Uint8Array): [number, number] | null {
  const at = (i: number): number => bytes[i] ?? 0;
  const be16 = (i: number): number => (at(i) << 8) | at(i + 1);
  const le16 = (i: number): number => at(i) | (at(i + 1) << 8);
  const le24 = (i: number): number => at(i) | (at(i + 1) << 8) | (at(i + 2) << 16);
  const kind = imageKind(bytes);
  if (kind === 'png') {
    if (bytes.length < 24) return null;
    const be32 = (i: number): number => ((at(i) << 24) >>> 0) + ((at(i + 1) << 16) | (at(i + 2) << 8) | at(i + 3));
    return [be32(16), be32(20)];
  }
  if (kind === 'jpeg') {
    let i = 2;
    while (i + 3 < bytes.length) {
      if (at(i) !== 0xff) return null;
      const m = at(i + 1);
      if (m === 0xff) {
        i++; // a fill byte
        continue;
      }
      // Markers with no length: the restart markers, the start and the end.
      if ((m >= 0xd0 && m <= 0xd9) || m === 0x01) {
        i += 2;
        continue;
      }
      // A frame header (SOF0 to SOF15, less DHT, JPG and DAC): height then width.
      if (m >= 0xc0 && m <= 0xcf && m !== 0xc4 && m !== 0xc8 && m !== 0xcc) {
        if (i + 8 >= bytes.length) return null;
        return [be16(i + 7), be16(i + 5)];
      }
      i += 2 + be16(i + 2);
    }
    return null;
  }
  if (kind === 'webp' && bytes.length >= 25) {
    const chunk = String.fromCharCode(...bytes.subarray(12, 16));
    if (chunk === 'VP8X') return [le24(24) + 1, le24(27) + 1];
    if (chunk === 'VP8 ' && at(23) === 0x9d && at(24) === 0x01 && at(25) === 0x2a) return [le16(26) & 0x3fff, le16(28) & 0x3fff];
    if (chunk === 'VP8L' && at(20) === 0x2f) {
      const bits = (at(21) | (at(22) << 8) | (at(23) << 16) | (at(24) << 24)) >>> 0;
      return [(bits & 0x3fff) + 1, ((bits >>> 14) & 0x3fff) + 1];
    }
  }
  return null;
}

/** [width, height] brought down, keeping the aspect, so neither side is over `limit`; within it, the same. */
function fitWithin([w, h]: readonly [number, number], limit: number): [number, number] {
  const k = Math.min(1, limit / Math.max(w, h));
  return k === 1 ? [w, h] : [Math.max(1, Math.round(w * k)), Math.max(1, Math.round(h * k))];
}

/**
 * Decodes a picture to a PNG at `to` pixels (its own size with null): the browser shrinks it while it decodes, so a
 * big scan never has to be held at full size. `from` is its size as decoded, `to` as written.
 */
export type Decode = (bytes: Uint8Array, type: string, to: [number, number] | null) => Promise<{ png: Uint8Array; from: [number, number]; to: [number, number] }>;

const browserDecode: Decode = async (bytes, type, to) => {
  const blob = new Blob([bytes as Uint8Array<ArrayBuffer>], { type });
  const bitmap = await createImageBitmap(blob, to ? { resizeWidth: to[0], resizeHeight: to[1], resizeQuality: 'high' } : {});
  try {
    // With no size from the header, the decoded size is brought down here instead.
    const size = to ?? fitWithin([bitmap.width, bitmap.height], PICTURE_LIMIT_PX);
    const canvas = new OffscreenCanvas(size[0], size[1]);
    const g = canvas.getContext('2d');
    if (!g) throw new Error('no 2D canvas');
    g.imageSmoothingQuality = 'high';
    g.drawImage(bitmap, 0, 0, size[0], size[1]);
    const out = await canvas.convertToBlob({ type: 'image/png' });
    return { png: new Uint8Array(await out.arrayBuffer()), from: to ? size : [bitmap.width, bitmap.height], to: size };
  } finally {
    bitmap.close();
  }
};

/**
 * The picked file as the PNG to keep, at most 4096 px on its longest side: a PNG within that as it is; anything else
 * decoded by the browser straight down to its kept size, however big it is. `from` and
 * `to` are [width, height] before and after, so the panel can say it was brought down. Refused with
 * TEXT.reference.notImage for a file that is no picture, and with words naming its size when it can't be decoded.
 */
export async function pictureToAdd(
  bytes: Uint8Array,
  name: string,
  decode: Decode = browserDecode,
): Promise<{ png: Uint8Array; from: [number, number]; to: [number, number] }> {
  const kind = imageKind(bytes);
  if (kind === null) throw new Error(TEXT.reference.notImage(name));
  const size = imageSize(bytes);
  const fit = size ? fitWithin(size, PICTURE_LIMIT_PX) : null;
  // Only a picture over the cap is given a size to decode to. Within it the decoder keeps its own size, so a photo
  // turned by its EXIF data comes out the right way round.
  const shrink = size && fit && (fit[0] !== size[0] || fit[1] !== size[1]) ? fit : null;
  if (kind === 'png' && size && !shrink) return { png: bytes, from: size, to: size };
  try {
    const r = await decode(bytes, kind === 'png' ? 'image/png' : kind === 'jpeg' ? 'image/jpeg' : 'image/webp', shrink);
    return size && shrink ? { png: r.png, from: size, to: r.to } : r;
  } catch {
    throw new Error(size ? TEXT.reference.cantReadSized(name, size) : TEXT.reference.cantRead(name));
  }
}

/** What addPictures needs of the design's host: the design and companion now, and one companion edit. */
export interface PictureHost {
  readonly design: api.Design;
  readonly companion: api.Companion;
  companionEdit(e: api.CompanionEdit): Promise<unknown>;
}

/** Main's store call (window.drydock.storeReference). */
export type StorePicture = (name: string, png: Uint8Array) => Promise<{ ok: true; file: string; at?: string } | { ok: false; reason: string }>;

/** An edit's refusal as the user reads it: without the edit's number and name. */
const refusalText = (err: unknown): string => (err instanceof Error ? err.message.replace(/^edit [0-9]+( \([A-Za-z]+\))?: /, '') : String(err));

/**
 * Pictures to add, picked or downloaded, each put on a new plane on `view`: per picture pictureToAdd (a PNG within
 * 4096 px as it is, anything else decoded to a PNG), then main keeps it (same name rule, same bytes reused), then one
 * companion edit for them all, so a batch is one undo step (setReference for one, setReferences for more). A picture
 * refused on the way keeps its line and the others go on. Answers one line a picture (added, with its full path, or why
 * not), how many were added, the notes on pictures brought down in size, and the refusals as the panel says them.
 */
export async function addPictures(
  list: readonly FetchedPicture[],
  view: api.ReferenceView,
  o: {
    host: PictureHost;
    store: StorePicture;
    decode?: Decode;
    /**
     * Whether the design the pictures were asked for is still the one open (left out: always). Asked before each
     * picture is kept and before the edit: once it is false, nothing more is kept and nothing is added.
     */
    current?: () => boolean;
  },
): Promise<{ lines: string[]; added: number; notes: string[]; problems: string[] }> {
  const gone = (): { lines: string[]; added: number; notes: string[]; problems: string[] } => ({
    lines: list.map((p) => TEXT.reference.otherDesign(p.url)),
    added: 0,
    notes: [],
    problems: [TEXT.reference.designChanged],
  });
  const current = o.current ?? (() => true);
  const lines: string[] = [];
  const notes: string[] = [];
  const problems: string[] = [];
  const planes: api.ReferencePlane[] = [];
  const at: number[] = [];
  const refuse = (url: string, why: string, own: boolean): void => {
    lines.push(own ? why : `${url}: ${why}`);
    problems.push(why);
  };
  for (const p of list) {
    if (!p.ok) {
      refuse(p.url, p.why, true);
      continue;
    }
    const name = pngName(p.name);
    let sized: { png: Uint8Array; from: [number, number]; to: [number, number] };
    try {
      sized = await pictureToAdd(p.bytes, p.name, o.decode);
    } catch (err) {
      refuse(p.url, err instanceof Error ? err.message : TEXT.reference.cantRead(p.name), false);
      continue;
    }
    if (!current()) return gone();
    const stored = await o.store(name, sized.png);
    if (!stored.ok) {
      refuse(p.url, stored.reason, false);
      continue;
    }
    if (sized.to[0] !== sized.from[0] || sized.to[1] !== sized.from[1]) notes.push(TEXT.reference.downscaled(name, sized.from, sized.to));
    // Each plane after the ones before it in the batch, so each gets its own id.
    const companion = { ...o.host.companion, references: [...o.host.companion.references, ...planes] };
    planes.push(api.newReferencePlane(o.host.design, companion, stored.file, view, sized.to[1] / sized.to[0]));
    at.push(lines.length);
    lines.push(TEXT.reference.added(p.url, stored.at ?? stored.file));
  }
  if (planes.length === 0) return { lines, added: 0, notes, problems };
  if (!current()) return gone();
  try {
    await o.host.companionEdit(planes.length === 1 ? api.setReference(planes[0]!) : api.setReferences(planes));
  } catch (err) {
    const why = refusalText(err);
    for (const k of at) lines[k] = `${list[k]?.url ?? ''}: ${why}`;
    problems.push(why);
    return { lines, added: 0, notes: [], problems };
  }
  return { lines, added: planes.length, notes, problems };
}

/** A button that never takes the focus, so the keys stay with the view. */
function button(text: string | null, iconName: IconName | null, tip: string, data: Record<string, string>, click: () => void): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.title = tip;
  for (const [k, v] of Object.entries(data)) b.dataset[k] = v;
  if (iconName) b.append(icon(iconName));
  if (text !== null) {
    const s = document.createElement('span');
    s.textContent = text;
    b.append(s);
  }
  b.addEventListener('mousedown', (e) => e.preventDefault());
  b.addEventListener('click', click);
  return b;
}

/** A number as a field shows it: fixed decimals, never "-0.00". */
const shown = (v: number, digits: number): string => {
  const s = v.toFixed(digits);
  return Number(s) === 0 ? (0).toFixed(digits) : s;
};

export class ReferencesPanel {
  readonly element: HTMLElement;
  private readonly list: HTMLElement;
  private readonly note: HTMLElement;
  private readonly linkRow: HTMLElement;
  private readonly links: HTMLTextAreaElement;
  private readonly getLinks: HTMLButtonElement;
  private readonly offs: (() => void)[] = [];
  private unsubHost: () => void;
  private host: WorkspaceContext['session']['host'];
  private addView: api.ReferenceView = 'left';
  private adding = false;
  /** Set scale…: the plane whose two points are picked, and the pair once both are. */
  private scaling: { id: string; pair: [[number, number], [number, number]] | null } | null = null;

  constructor(private readonly ctx: WorkspaceContext) {
    this.element = document.createElement('div');
    this.element.id = 'references';
    const add = document.createElement('div');
    add.className = 'ref-add';
    const addButton = button(TEXT.reference.add, 'image', TEXT.reference.addTip, { action: 'add-picture' }, () => void this.add());
    // Six views are more than a segmented row holds (look brief §5.4), so a dropdown, which shows the one chosen.
    const views = document.createElement('select');
    views.dataset.group = 'add-view';
    views.title = TEXT.reference.addOn;
    views.setAttribute('aria-label', TEXT.reference.addOn);
    for (const v of VIEWS) {
      const o = document.createElement('option');
      o.value = v;
      o.textContent = TEXT.reference.views[v];
      views.append(o);
    }
    views.value = this.addView;
    views.addEventListener('change', () => {
      this.addView = views.value as api.ReferenceView;
      // The keys go back to the view: a focused dropdown counts as a text field, so G, R, S, Delete and Ctrl+Z
      // wouldn't reach it, and a typed letter would change the choice.
      views.blur();
    });
    const fromLink = button(TEXT.reference.addFromLink, null, TEXT.reference.addFromLinkTip, { action: 'add-from-link' }, () => this.toggleLinks());
    add.append(addButton, fromLink, views);
    // Add from link…: the links, one a line, then Download, which asks main (and the user, in one list) first.
    this.linkRow = document.createElement('div');
    this.linkRow.className = 'ref-links';
    this.linkRow.hidden = true;
    this.links = document.createElement('textarea');
    this.links.dataset.field = 'links';
    this.links.spellcheck = false;
    this.links.placeholder = TEXT.reference.linksPlaceholder;
    this.links.setAttribute('aria-label', TEXT.reference.linksLabel);
    this.links.title = TEXT.reference.linksLabel;
    this.links.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        this.toggleLinks(false);
      }
    });
    const linkButtons = document.createElement('div');
    linkButtons.className = 'row';
    this.getLinks = button(TEXT.reference.getLinks, null, TEXT.reference.addFromLinkTip, { action: 'get-links' }, () => void this.fromLinks());
    linkButtons.append(button(TEXT.reference.cancelLinks, null, TEXT.reference.cancelLinks, { action: 'cancel-links' }, () => this.toggleLinks(false)), this.getLinks);
    this.linkRow.append(this.links, linkButtons);
    this.note = document.createElement('p');
    this.note.className = 'note';
    this.note.hidden = true;
    this.list = document.createElement('div');
    this.list.className = 'ref-list';
    this.element.append(add, this.linkRow, this.note, this.list);

    this.host = ctx.session.host;
    this.unsubHost = this.host.onChange(() => this.render());
    this.offs.push(
      ctx.session.onState(() => {
        if (ctx.session.host !== this.host) {
          this.unsubHost();
          this.host = ctx.session.host;
          this.unsubHost = this.host.onChange(() => this.render());
          this.stopScaling();
        }
        this.render();
      }),
      ctx.references.onChange(() => this.render()),
      ctx.view.onUnits(() => this.render()),
    );
    this.render();
  }

  dispose(): void {
    this.stopScaling();
    for (const off of this.offs) off();
    this.unsubHost();
    this.element.remove();
  }

  /** A line under the Add row (a picture brought down, a refusal), and the same in the status bar. */
  private say(text: string, kind: 'note' | 'problem' | 'warning'): void {
    this.note.hidden = text === '';
    this.note.textContent = text;
    this.note.dataset.kind = kind;
    this.ctx.status(text, kind);
  }

  /** Add picture…: pick, then addPictures as for a download: convert, bring down to 4096 px, store, one plane on the chosen view. */
  private async add(): Promise<void> {
    if (this.adding) return;
    this.adding = true;
    try {
      const r = await window.drydock.pickReferenceImage();
      if (!r.ok) {
        if (r.reason !== 'cancelled') this.say(r.reason, 'problem');
        return;
      }
      const out = await addPictures([{ url: r.name, ok: true, bytes: r.bytes, name: r.name }], this.addView, this.pictureDeps());
      if (out.problems.length) this.say(out.problems[0]!, 'problem');
      else this.say(out.notes[0] ?? '', 'note');
    } catch (err) {
      this.say(refusalText(err), 'problem');
    } finally {
      this.adding = false;
    }
  }

  private pictureDeps(): { host: PictureHost; store: StorePicture } {
    return { host: this.ctx.session.host, store: (name, png) => window.drydock.storeReference(name, png) };
  }

  /** Shows or hides the links row; shown, the field takes the focus. */
  private toggleLinks(show = this.linkRow.hidden): void {
    this.linkRow.hidden = !show;
    if (show) this.links.focus();
    else this.links.blur();
  }

  /**
   * Add from link…: main sizes the links and asks the user which to download, in one list; the ones downloaded are
   * added as Add picture adds a file, all as one undo step. The status line says how many were added and why any weren't.
   */
  private async fromLinks(): Promise<void> {
    if (this.adding) return;
    const urls = this.links.value.split(/\s+/).filter((u) => u !== '');
    if (urls.length === 0) return this.say(TEXT.reference.noLinks, 'problem');
    this.adding = true;
    this.getLinks.disabled = true;
    this.say(TEXT.reference.fetching, 'note');
    // The design the links are for: pictures that come after another was opened are dropped (addPictures current).
    const deps = this.pictureDeps();
    const host = deps.host;
    try {
      const got = await window.drydock.fetchReferenceLinks(urls);
      const out = await addPictures(got, this.addView, { ...deps, current: () => this.ctx.session.host === host });
      if (out.added > 0) {
        this.links.value = '';
        this.toggleLinks(false);
      }
      const text = [out.added > 0 ? TEXT.reference.addedCount(out.added) : '', ...out.problems, ...out.notes].filter((x) => x !== '').join(' ');
      this.say(text, out.problems.length === 0 ? 'note' : out.added > 0 ? 'warning' : 'problem');
    } catch (err) {
      this.say(refusalText(err), 'problem');
    } finally {
      this.adding = false;
      this.getLinks.disabled = false;
    }
  }

  /** One companion edit: the plane `next` in place of its old self. Core's refusal goes to the status bar. */
  private async change(next: () => api.ReferencePlane | null): Promise<void> {
    try {
      const p = next();
      if (p) await this.ctx.session.host.companionEdit(api.setReference(p));
    } catch (err) {
      this.ctx.status(err instanceof Error ? err.message.replace(/^edit [0-9]+( \([A-Za-z]+\))?: /, '') : String(err), 'problem');
    }
  }

  private stopScaling(): void {
    if (!this.scaling) return;
    this.scaling = null;
    this.ctx.view.endScalePick();
    this.ctx.view.clearScaleMarks();
  }

  /** Set scale…: two clicks on the picture in the view, then the distance between them. */
  private startScaling(id: string): void {
    this.stopScaling();
    this.scaling = { id, pair: null };
    this.ctx.view.pickOnPlane(id, (pair) => {
      if (!this.scaling || this.scaling.id !== id) return;
      if (!pair) {
        this.scaling = null;
        this.render();
        return;
      }
      this.scaling.pair = pair;
      this.render();
      this.list.querySelector<HTMLInputElement>(`[data-ref="${id}"] input[data-field="scale-length"]`)?.focus();
    });
    this.render();
  }

  private async finishScaling(text: string, field: HTMLInputElement): Promise<void> {
    const s = this.scaling;
    if (!s?.pair) return;
    const ft = parseLength(text, this.ctx.units());
    if (ft === null || !(ft > 0)) {
      field.classList.add('bad');
      field.setAttribute('aria-invalid', 'true');
      this.ctx.status(TEXT.units.notALength(text), 'problem');
      return;
    }
    const [a, b] = s.pair;
    this.scaling = null;
    this.ctx.view.clearScaleMarks();
    await this.change(() => {
      const p = planeOf(this.ctx.session.host.companion, s.id);
      return p && api.scaleReference(p, a, b, ft);
    });
    this.render();
  }

  /** The rows, one a plane, from the companion as it is now. */
  private render(): void {
    const c = this.ctx.session.host.companion;
    const units = this.ctx.units();
    const sel = this.ctx.references.id;
    if (this.scaling && !planeOf(c, this.scaling.id)) this.stopScaling();
    const focused = document.activeElement instanceof HTMLInputElement && this.list.contains(document.activeElement) ? document.activeElement.dataset.field : null;
    const rows = c.references.map((p) => this.row(p, units, p.id === sel));
    if (rows.length === 0) {
      const none = document.createElement('p');
      none.className = 'note';
      none.textContent = TEXT.reference.none;
      this.list.replaceChildren(none);
    } else this.list.replaceChildren(...rows);
    // Read by the smoke test: the planes listed.
    this.element.dataset.count = String(c.references.length);
    if (focused) this.list.querySelector<HTMLInputElement>(`[data-ref="${sel}"] input[data-field="${focused}"]`)?.focus();
  }

  private row(p: api.ReferencePlane, units: 'm' | 'ft', selected: boolean): HTMLElement {
    const t = TEXT.reference;
    const box = document.createElement('div');
    box.className = 'ref';
    box.dataset.ref = p.id;
    box.classList.toggle('on', selected);
    const locked = p.locked;
    const lockTip = (tip: string): string => (locked ? t.lockedTip : tip);

    const head = document.createElement('div');
    head.className = 'ref-head';
    const eye = button(null, p.shown ? 'eye' : 'eye-off', t.showTip, { action: 'shown' }, () => void this.change(() => ({ ...p, shown: !p.shown })));
    eye.setAttribute('aria-pressed', String(p.shown));
    const name = document.createElement('button');
    name.type = 'button';
    name.className = 'ref-name';
    name.textContent = p.file.split('/').pop() ?? p.file;
    name.title = p.file;
    name.addEventListener('mousedown', (e) => e.preventDefault());
    name.addEventListener('click', () => this.ctx.references.set(p.id));
    const lock = button(null, locked ? 'lock' : 'lock-open', locked ? t.unlockTip : t.lockTip, { action: 'locked' }, () => void this.change(() => ({ ...p, locked: !p.locked })));
    lock.setAttribute('aria-pressed', String(locked));
    const remove = button(null, 'trash', t.removeTip, { action: 'remove' }, () => {
      void this.ctx.session.host.companionEdit(api.removeReference(p.id)).catch((err: unknown) => this.ctx.status(err instanceof Error ? err.message : String(err), 'problem'));
    });
    head.append(eye, name, lock, remove);

    const prop = (label: string, control: HTMLElement): HTMLElement => {
      const line = document.createElement('div');
      line.className = 'prop';
      const n = document.createElement('span');
      n.className = 'name';
      n.textContent = label;
      line.append(n, control);
      return line;
    };
    const numberField = (field: string, value: string, unit: string, disabled: boolean, commit: (text: string, el: HTMLInputElement) => void): HTMLElement => {
      const wrap = document.createElement('label');
      wrap.className = 'num';
      const el = document.createElement('input');
      el.type = 'text';
      el.autocomplete = 'off';
      el.spellcheck = false;
      el.dataset.field = field;
      el.value = value;
      el.disabled = disabled;
      if (disabled) wrap.title = t.lockedTip;
      el.addEventListener('input', () => {
        el.classList.remove('bad');
        el.removeAttribute('aria-invalid');
      });
      el.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') {
          e.preventDefault();
          commit(el.value.trim(), el);
        } else if (e.key === 'Escape') {
          e.preventDefault();
          if (field === 'scale-length') this.stopScaling();
          el.blur();
          this.render();
        }
      });
      const u = document.createElement('span');
      u.className = 'unit';
      u.textContent = unit;
      wrap.append(el, u);
      return wrap;
    };
    const bad = (el: HTMLInputElement, text: string): void => {
      el.classList.add('bad');
      el.setAttribute('aria-invalid', 'true');
      this.ctx.status(TEXT.units.notALength(text), 'problem');
    };

    const opacity = numberField('opacity', String(Math.round(p.opacity * 100)), '%', false, (text, el) => {
      const v = Number(text);
      if (text === '' || !Number.isFinite(v)) return bad(el, text);
      void this.change(() => ({ ...p, opacity: Math.min(100, Math.max(0, v)) / 100 }));
    });
    const width = numberField('width', shown(toDisplay(p.widthFt, units), 2), units, locked, (text, el) => {
      const ft = parseLength(text, units);
      if (ft === null || !(ft > 0)) return bad(el, text);
      void this.change(() => planeEntry(p, { kind: 'width' }, ft));
    });
    const view = document.createElement('select');
    view.dataset.field = 'view';
    view.disabled = locked;
    view.title = lockTip(t.viewLabel);
    for (const v of [...VIEWS, null]) {
      const o = document.createElement('option');
      o.value = v ?? '';
      o.textContent = v === null ? t.chosen : t.views[v];
      o.disabled = v === null;
      view.append(o);
    }
    view.value = p.view ?? '';
    view.addEventListener('change', () => {
      const v = view.value as api.ReferenceView;
      if (v) void this.change(() => planeOnView(p, v));
    });

    const tools = document.createElement('div');
    tools.className = 'ref-tools';
    const scale = button(t.setScale, 'ruler', lockTip(t.setScaleTip), { action: 'set-scale' }, () => this.startScaling(p.id));
    scale.disabled = locked || !p.shown;
    const align = button(t.alignToView, null, lockTip(t.alignTip), { action: 'align' }, () => {
      this.ctx.references.set(p.id);
      void this.ctx.view.alignToView();
    });
    align.disabled = locked || !p.shown;
    tools.append(scale, align);

    box.append(head, prop(t.opacity, opacity), prop(t.width, width), prop(t.viewLabel, view), tools);
    if (this.scaling?.id === p.id) {
      const s = this.scaling;
      if (s.pair === null) {
        const hint = document.createElement('p');
        hint.className = 'note';
        hint.textContent = withKeys(t.scalePrompt, this.ctx.keymap());
        box.append(hint);
      } else {
        const len = numberField('scale-length', '', units, false, (text, el) => void this.finishScaling(text, el));
        box.append(prop(t.scaleLength, len));
      }
    }
    return box;
  }
}

// SPDX-License-Identifier: MIT
// The import preview (design 2026-12-14 §6.4): before an image comes in, a dialog shows it before and after, the depth
// it would be stored at (Indexed preselected; Two colors preselected when core says the image is two-tone and its
// change doesn't show; Full color), Dither, the kind (a Surface repeats, a Picture is laid once), the color error, its
// memory and compressed cost and its size. When indexed color would show, core's suggestion says so and offers Full
// color. Every figure is core's (api.previewImage, worked out in the document worker, where the game's zstd runs).
// Add (or Apply, when replacing an image) answers the choices; Cancel, Esc or closing it answers null.
//
// Prior art: Unity's texture import inspector (format and compression with a before/after preview and the memory it
// costs); image editors' Indexed Color dialog (palette size and dither, with a live preview).
import * as api from '@drydock-soh/core/api';
import type { ImagePreviewAnswer, ImagePreviewOptions } from '../../shared/doc-protocol';
import { TEXT } from '../../shared/text';
import { grouped } from '../status-budget';

/** The game's memory limit, for the cost line's share (core's MAX_MEMORY_BYTES). */
const MEMORY_LIMIT = 120_000_000;

export type ImportDepth = 'auto' | 1 | 8 | 32;

/** What Add answers: the depth, dither and kind chosen. */
export interface ImportChoice {
  depth: ImportDepth;
  dither: boolean;
  repeats: boolean;
}

/** The depth preselected for a preview: Two colors (1-bit) when core's default is 1-bit (two-tone and invisible), else Indexed. */
export function preselectedDepth(p: Pick<api.ImagePreview, 'twoTone' | 'defaultDepth'>): 1 | 8 {
  return p.twoTone && p.defaultDepth === 1 ? 1 : 8;
}

/** The depth choices the dialog offers, in order: Two colors only for a two-tone image, then Indexed and Full color. */
export function depthChoices(p: Pick<api.ImagePreview, 'twoTone'>): { depth: 1 | 8 | 32; label: string }[] {
  const n = TEXT.surface.import.depthNames;
  return [...(p.twoTone ? [{ depth: 1 as const, label: n.one }] : []), { depth: 8, label: n.indexed }, { depth: 32, label: n.full }];
}

/** The full color suggestion's words, only when core says indexed color would show (suggestFull); null otherwise. */
export function suggestionText(p: Pick<api.ImagePreview, 'suggestFull'>): string | null {
  const s = p.suggestFull;
  return s ? TEXT.surface.import.suggestFull(grouped(s.colours), String(s.worst)) : null;
}

/** The figures under the pictures: colors, the color error (or that nothing shows), memory, compressed, size. */
export function previewLines(p: api.ImagePreview): string[] {
  const t = TEXT.surface.import;
  const lines = [t.colors(grouped(p.colours.before), grouped(p.colours.after))];
  lines.push(p.error.worst > 0 ? t.colorError(String(p.error.worst)) : t.sizeOk);
  if (p.visible) lines.push(t.changeShows);
  else if (p.error.worst > 0) lines.push(t.sizeOk);
  lines.push(t.memory(grouped(p.decodedBytes), `${((p.decodedBytes / MEMORY_LIMIT) * 100).toFixed(1)}%`));
  lines.push(t.compressed(grouped(p.compressedBytes)));
  lines.push(t.size(p.size.to[0], p.size.to[1]));
  if (p.size.from[0] !== p.size.to[0] || p.size.from[1] !== p.size.to[1]) lines.push(t.downscaled(`${p.size.from[0]} x ${p.size.from[1]}`, `${p.size.to[0]} x ${p.size.to[1]}`));
  return lines;
}

/** An image as it was kept in the textures folder: its PNG bytes, its paths there and its name. */
export interface PlacedImage {
  png: Uint8Array;
  file: string;
  original?: string;
  name: string;
}

/**
 * The one edit Add makes with the preview's choices: with faces picked, applyTexture puts the new picture on them at
 * the chosen depth (one step: added, placed and laid); with none, addTexture adds it to the list. The repeat size goes
 * only with a Surface (core refuses it for a Picture), the source images with the apply (its automatic repack).
 */
export function importEdit(c: ImportChoice, img: PlacedImage, faces: readonly api.UvSelection[], o: { size?: number; projection?: 'repeat'; sources?: Readonly<Record<string, Uint8Array>> } = {}): api.Edit {
  if (faces.length) {
    const texture = { png: img.png, name: img.name, file: img.file, ...(img.original !== undefined ? { original: img.original } : {}), repeats: c.repeats, depth: c.depth, dither: c.dither };
    const size = c.repeats && o.size !== undefined ? { size: o.size, ...(o.projection ? { projection: o.projection } : {}) } : {};
    return api.applyTexture(faces, texture, { ...size, ...(o.sources ? { sources: o.sources } : {}) });
  }
  return api.addTexture({ png: img.png, file: img.file, ...(img.original !== undefined ? { original: img.original } : {}), name: img.name }, { depth: c.depth, dither: c.dither, repeats: c.repeats });
}

/** What the dialog asks of the worker. */
export type PreviewFn = (src: Uint8Array | { w: number; h: number; rgba: Uint8Array }, opts: ImagePreviewOptions) => Promise<ImagePreviewAnswer>;

/** A PNG as a URL an <img> shows, freed with the dialog. */
function pngUrl(png: Uint8Array, made: string[]): string {
  const url = URL.createObjectURL(new Blob([png as Uint8Array<ArrayBuffer>], { type: 'image/png' }));
  made.push(url);
  return url;
}

const PNG_HEAD = [0x89, 0x50, 0x4e, 0x47];
const isPng = (b: Uint8Array): boolean => PNG_HEAD.every((x, i) => b[i] === x);

/** The texture whose image is being replaced: its name, the faces that show it and its picture now, when it has one. */
export interface Replacing {
  name: string;
  faces: number;
  /** `url` is revoked with the dialog. With `rect` (x, y, w, h) the picture is that piece of a sheet of `size`. */
  was: { url: string; rect: readonly [number, number, number, number] | null; size: readonly [number, number] } | null;
}

/** The one import preview open in the window, if any: a second waits for it. */
let shown: Promise<unknown> = Promise.resolve();

export class ImportPreview {
  constructor(private readonly preview: PreviewFn) {}

  /**
   * Shows the preview of `bytes` (named `name`; `rgba` its pixels as the page decoded them, sent for anything that
   * isn't a PNG) and answers the choices, or null. `replacing` is the texture whose image it replaces: its picture now
   * stands first, the faces that will change are said, and the button says Apply.
   */
  open(name: string, bytes: Uint8Array, rgba: { w: number; h: number; px: Uint8Array }, replacing?: Replacing): Promise<ImportChoice | null> {
    const next = shown.then(() => this.show(name, bytes, rgba, replacing));
    shown = next.catch(() => undefined);
    return next;
  }

  private show(name: string, bytes: Uint8Array, rgba: { w: number; h: number; px: Uint8Array }, replacing?: Replacing): Promise<ImportChoice | null> {
    const t = TEXT.surface.import;
    const src = isPng(bytes) ? bytes : { w: rgba.w, h: rgba.h, rgba: rgba.px };
    return new Promise((resolve) => {
      const urls: string[] = [];
      const dialog = document.createElement('dialog');
      dialog.className = 'surface-dialog import-preview';
      const title = document.createElement('h2');
      title.textContent = replacing ? `${t.title}: ${replacing.name}` : `${t.title}: ${name}`;
      const pics = document.createElement('div');
      pics.className = 'pics';
      const figure = (label: string): { fig: HTMLElement; img: HTMLImageElement } => {
        const fig = document.createElement('figure');
        const img = document.createElement('img');
        const cap = document.createElement('figcaption');
        cap.textContent = label;
        fig.append(img, cap);
        return { fig, img };
      };
      const before = figure(t.before);
      const after = figure(t.after);
      before.img.src = isPng(bytes) ? pngUrl(bytes, urls) : URL.createObjectURL(new Blob([bytes as Uint8Array<ArrayBuffer>]));
      if (!isPng(bytes)) urls.push(before.img.src);
      if (replacing?.was) {
        const { url, rect, size } = replacing.was;
        const now = figure(TEXT.surface.replacing.now);
        now.img.src = url;
        urls.push(url);
        // A piece of a shared sheet: shown alone.
        if (rect) Object.assign(now.img.style, { objectViewBox: `inset(${rect[1]}px ${size[0] - rect[0] - rect[2]}px ${size[1] - rect[1] - rect[3]}px ${rect[0]}px)` });
        pics.append(now.fig);
      }
      pics.append(before.fig, after.fig);

      const depthRow = document.createElement('div');
      depthRow.className = 'choices';
      const depthLabel = document.createElement('span');
      depthLabel.textContent = t.depth;
      const depthSelect = document.createElement('select');
      depthRow.append(depthLabel, depthSelect);
      const dither = document.createElement('input');
      dither.type = 'checkbox';
      const ditherLabel = document.createElement('label');
      ditherLabel.title = t.ditherTip;
      ditherLabel.append(dither, document.createTextNode(t.dither));
      const kindSelect = document.createElement('select');
      kindSelect.title = t.kindTip;
      for (const [v, label] of [['surface', t.kindNames.surface], ['picture', t.kindNames.picture]] as const) kindSelect.append(new Option(label, v));
      const kindLabel = document.createElement('span');
      kindLabel.textContent = t.kind;
      depthRow.append(ditherLabel, kindLabel, kindSelect);

      const lines = document.createElement('div');
      lines.className = 'lines';
      const suggest = document.createElement('p');
      suggest.className = 'suggest';
      suggest.hidden = true;
      const full = document.createElement('button');
      full.type = 'button';
      full.textContent = t.useFull;
      full.hidden = true;

      const buttons = document.createElement('div');
      buttons.className = 'row';
      const ok = document.createElement('button');
      ok.type = 'button';
      ok.className = 'primary';
      ok.textContent = replacing ? t.apply : t.add;
      ok.disabled = true;
      const cancel = document.createElement('button');
      cancel.type = 'button';
      cancel.textContent = t.cancel;
      buttons.append(ok, cancel);
      const changes = document.createElement('p');
      changes.textContent = replacing ? TEXT.surface.replacing.faces(replacing.faces) : '';
      changes.hidden = !replacing;
      dialog.append(title, pics, depthRow, lines, changes, suggest, full, buttons);

      let current: api.ImagePreview | null = null;
      let asked = 0;
      let first = true;
      const finish = (v: ImportChoice | null): void => {
        dialog.close();
        dialog.remove();
        for (const u of urls) URL.revokeObjectURL(u);
        resolve(v);
      };
      const depthNow = (): ImportDepth => (first ? 'auto' : (Number(depthSelect.value) as 1 | 8 | 32));
      const run = async (): Promise<void> => {
        const n = ++asked;
        ok.disabled = true;
        lines.replaceChildren(Object.assign(document.createElement('p'), { textContent: TEXT.surface.working }));
        const a = await this.preview(src, { depth: depthNow(), dither: dither.checked });
        if (n !== asked || !dialog.isConnected) return;
        if (!a.ok) {
          lines.replaceChildren(Object.assign(document.createElement('p'), { className: 'problem', textContent: a.refused }));
          return;
        }
        const p = a.preview;
        if (first) {
          // The first answer is 'auto': it says which depth to preselect, the kind to guess and which choices to offer.
          first = false;
          for (const c of depthChoices(p)) depthSelect.append(new Option(c.label, String(c.depth)));
          depthSelect.value = String(preselectedDepth(p));
          kindSelect.value = p.kind;
        }
        current = p;
        const old = after.img.src;
        after.img.src = pngUrl(p.png, urls);
        if (old) URL.revokeObjectURL(old);
        lines.replaceChildren(...previewLines(p).map((l) => Object.assign(document.createElement('p'), { textContent: l })));
        const s = Number(depthSelect.value) === 32 ? null : suggestionText(p);
        suggest.textContent = s ?? '';
        suggest.hidden = s === null;
        full.hidden = s === null;
        ok.disabled = false;
      };
      depthSelect.addEventListener('change', () => void run());
      dither.addEventListener('change', () => void run());
      full.addEventListener('click', () => {
        depthSelect.value = '32';
        void run();
      });
      ok.addEventListener('click', () => {
        if (!current) return;
        finish({ depth: Number(depthSelect.value) as 1 | 8 | 32, dither: dither.checked, repeats: kindSelect.value === 'surface' });
      });
      cancel.addEventListener('click', () => finish(null));
      dialog.addEventListener('cancel', (e) => {
        e.preventDefault();
        finish(null);
      });
      document.body.append(dialog);
      dialog.showModal();
      void run();
    });
  }
}

/** A picked picture's pixels, decoded by the browser with its color conversion off, at most `maxPx` a side. */
export async function decodePicture(bytes: Uint8Array, maxPx = 4096): Promise<{ w: number; h: number; px: Uint8Array }> {
  const bitmap = await createImageBitmap(new Blob([bytes as Uint8Array<ArrayBuffer>]), { colorSpaceConversion: 'none', premultiplyAlpha: 'none' });
  try {
    const scale = Math.min(1, maxPx / Math.max(bitmap.width, bitmap.height));
    const w = Math.max(1, Math.round(bitmap.width * scale));
    const h = Math.max(1, Math.round(bitmap.height * scale));
    const canvas = new OffscreenCanvas(w, h);
    const g = canvas.getContext('2d', { colorSpace: 'srgb' });
    if (!g) throw new Error('no 2D canvas');
    g.imageSmoothingQuality = 'high';
    g.drawImage(bitmap, 0, 0, w, h);
    return { w, h, px: new Uint8Array(g.getImageData(0, 0, w, h).data.buffer) };
  } finally {
    bitmap.close();
  }
}

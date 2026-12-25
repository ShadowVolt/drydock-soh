// SPDX-License-Identifier: MIT
// Add › From library…: the game's 129 library textures with their names, a filter box, and a thumbnail each. The
// thumbnails come through the document worker's libraryTexture request at a small size (core decodes each as the game
// loads that id; a long thin sheet is cut into columns side by side, so all of it shows), asked only as a row scrolls into sight and kept for the page's life: the plan's pitfall is a grid
// that decodes all 129 at once. A click picks one; Esc or Cancel picks none.
//
// Prior art: Blender's asset browser (a filterable grid of named previews, rendered on demand and cached).
import * as api from '@drydock-soh/core/api';
import type { LibraryTextureAnswer } from '../../shared/library-texture';
import { TEXT } from '../../shared/text';

/** The thumbnails' side in pixels: the worker sends the mip level that fits. */
export const THUMB_PX = 64;

/**
 * How a `w` x `h` image shows in a square thumbnail: `columns` side by side (1: as it is), and the longest side to ask
 * the worker for, so its texels are no coarser than the thumbnail's. An image up to 4 times as long as it is wide shows
 * whole at its own shape; a longer one would be a sliver a few pixels across (id 123, 256 x 8192, 2 of 64), so it is cut
 * across into as many pieces as come nearest to a square.
 */
export function thumbPlan(w: number, h: number): { columns: number; ask: number } {
  const ratio = h / w;
  if (ratio <= 4) return { columns: 1, ask: THUMB_PX };
  const columns = Math.round(Math.sqrt(ratio));
  return { columns, ask: Math.min(Math.max(w, h), 2 ** Math.ceil(Math.log2((THUMB_PX * ratio) / columns))) };
}

/** RGBA pixels (rows top first) cut across into `columns` pieces set side by side, the top one first and a clear pixel between; the last is clear past the image's end. */
export function inColumns(w: number, h: number, px: Uint8Array, columns: number): { w: number; h: number; px: Uint8Array } {
  const rows = Math.ceil(h / columns), step = w + 1, W = columns * step - 1;
  const out = new Uint8Array(W * rows * 4);
  for (let y = 0; y < h; y++) {
    const at = ((y % rows) * W + Math.floor(y / rows) * step) * 4;
    out.set(px.subarray(y * w * 4, (y + 1) * w * 4), at);
  }
  return { w: W, h: rows, px: out };
}

/** The library textures whose shown name or game name holds every word of `filter` (case ignored), in id order. */
export function libraryMatches(filter: string): { id: number; label: string; name: string; size: readonly [number, number] }[] {
  const words = filter.toLowerCase().split(/\s+/).filter(Boolean);
  return api.TEXTURE_LIBRARY.filter((t) => words.every((w) => t.label.toLowerCase().includes(w) || t.name.toLowerCase().includes(w))).map((t) => ({ id: t.id, label: t.label, name: t.name, size: t.size }));
}

/**
 * The library thumbnails as image URLs, each asked of the worker once (THUMB_PX) and kept for the page's life; a stale
 * answer (the worker was lost) is forgotten so the next ask fetches it again. Null for a texture that couldn't be read.
 */
export class LibraryThumbs {
  private readonly made = new Map<number, Promise<string | null>>();
  constructor(private readonly fetch: (texId: number, maxSize: number) => Promise<LibraryTextureAnswer>) {}

  url(id: number): Promise<string | null> {
    let p = this.made.get(id);
    if (!p) {
      const [w, h] = api.TEXTURE_LIBRARY[id]?.size ?? [1, 1];
      const plan = thumbPlan(w, h);
      p = this.fetch(id, plan.ask).then((a) => {
        if (!a.ok) {
          if (a.reason === 'stale') this.made.delete(id);
          return null;
        }
        const t = plan.columns > 1 ? inColumns(a.w, a.h, a.px, plan.columns) : a;
        return rgbaUrl(t.w, t.h, t.px);
      });
      this.made.set(id, p);
    }
    return p;
  }
}

/** RGBA pixels (rows top first) as a PNG data URL, through a canvas. */
export function rgbaUrl(w: number, h: number, px: Uint8Array): string | null {
  const c = document.createElement('canvas');
  c.width = w;
  c.height = h;
  const g = c.getContext('2d');
  if (!g) return null;
  g.putImageData(new ImageData(new Uint8ClampedArray(px.buffer as ArrayBuffer, px.byteOffset, px.byteLength), w, h), 0, 0);
  return c.toDataURL('image/png');
}

/** The one picker open in the window, if any. */
let shown: Promise<unknown> = Promise.resolve();

export class LibraryPicker {
  constructor(private readonly thumbs: LibraryThumbs) {}

  /** Shows the library and answers the id picked, or null. */
  open(): Promise<number | null> {
    const next = shown.then(() => this.show());
    shown = next.catch(() => undefined);
    return next;
  }

  private show(): Promise<number | null> {
    const t = TEXT.surface.library;
    return new Promise((resolve) => {
      const dialog = document.createElement('dialog');
      dialog.className = 'surface-dialog library-picker';
      const title = document.createElement('h2');
      title.textContent = t.title;
      const filter = document.createElement('input');
      filter.type = 'search';
      filter.placeholder = t.filter;
      filter.setAttribute('aria-label', t.filter);
      const grid = document.createElement('div');
      grid.className = 'grid';
      const none = document.createElement('p');
      none.className = 'none';
      none.textContent = t.none;
      const cancel = document.createElement('button');
      cancel.type = 'button';
      cancel.textContent = t.cancel;
      const row = document.createElement('div');
      row.className = 'row';
      row.append(cancel);
      dialog.append(title, filter, grid, none, row);
      const finish = (v: number | null): void => {
        observer.disconnect();
        dialog.close();
        dialog.remove();
        resolve(v);
      };
      // A row's thumbnail is asked for as the row comes into sight.
      const observer = new IntersectionObserver((seen) => {
        for (const e of seen) {
          if (!e.isIntersecting) continue;
          const b = e.target as HTMLElement;
          observer.unobserve(b);
          void this.thumbs.url(Number(b.dataset.tex)).then((url) => {
            const img = b.querySelector('img');
            if (url && img) img.src = url;
          });
        }
      }, { root: grid });
      const list = (): void => {
        const found = libraryMatches(filter.value);
        grid.replaceChildren(
          ...found.map((x) => {
            const b = document.createElement('button');
            b.type = 'button';
            b.className = 'tex';
            b.dataset.tex = String(x.id);
            b.title = t.tip(x.name, x.size[0], x.size[1], thumbPlan(x.size[0], x.size[1]).columns);
            const img = document.createElement('img');
            img.alt = '';
            const label = document.createElement('span');
            label.textContent = x.label;
            b.append(img, label);
            b.addEventListener('click', () => finish(x.id));
            observer.observe(b);
            return b;
          }),
        );
        none.hidden = found.length > 0;
      };
      filter.addEventListener('input', list);
      cancel.addEventListener('click', () => finish(null));
      dialog.addEventListener('cancel', (e) => {
        e.preventDefault();
        finish(null);
      });
      list();
      document.body.append(dialog);
      dialog.showModal();
      filter.focus();
    });
  }
}

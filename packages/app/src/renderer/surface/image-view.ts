// SPDX-License-Identifier: MIT
// The full-size image view: a texture's picture in a dialog of its own, so a thumbnail is never all there is to see.
// It opens fitted to the window. The wheel zooms about the pointer, a drag pans, 1 shows one image pixel per screen
// pixel, Home fits again and Esc closes. Pixels stay sharp past 100% and transparent areas show a checkerboard. A row
// on a shared sheet opens on its own piece, with a switch to the whole sheet. The title line gives the name, the size
// and the depth.
//
// The picture comes in as a URL the caller owns: this never frees it (the caller passes onClose to do so). Nothing here
// touches the design: it is a view and nothing more.
//
// Prior art: image viewers' fit and 1:1 zoom (zoom about the pointer keeps the pixel under it still, as Blender's image
// editor and GIMP's Navigator do), and the pixel-grid look of nearest-neighbor magnification.
import { TEXT } from '../../shared/text';

/** A size in pixels. */
export interface Box {
  readonly w: number;
  readonly h: number;
}

/** Where the picture sits in the window: its zoom (window pixels per image pixel) and where its top left corner is, in window pixels. */
export interface Framing {
  readonly zoom: number;
  readonly x: number;
  readonly y: number;
}

/** The smallest and largest zoom: a 4096 pixel picture still fits a small window, and one pixel can fill it. */
export const ZOOM_LIMITS = { min: 0.02, max: 64 } as const;

/** The least of the picture that stays in the window while it is panned, in window pixels. */
const KEEP = 48;

const clampZoom = (z: number): number => Math.min(ZOOM_LIMITS.max, Math.max(ZOOM_LIMITS.min, z));

/** Keeps at least KEEP pixels (or the whole side, when it is smaller) of the picture in the window. */
function keepInView(f: Framing, content: Box, view: Box): Framing {
  const w = content.w * f.zoom, h = content.h * f.zoom;
  const keepX = Math.min(KEEP, w), keepY = Math.min(KEEP, h);
  return { zoom: f.zoom, x: Math.min(view.w - keepX, Math.max(keepX - w, f.x)), y: Math.min(view.h - keepY, Math.max(keepY - h, f.y)) };
}

/** The picture fitted in the window and centered: all of it shows, as large as the window allows. */
export function fitFraming(content: Box, view: Box): Framing {
  const zoom = clampZoom(Math.min(view.w / content.w, view.h / content.h));
  return { zoom, x: (view.w - content.w * zoom) / 2, y: (view.h - content.h * zoom) / 2 };
}

/**
 * One image pixel per screen pixel, about the middle of the window: `ratio` is the screen's device pixel ratio, so that on
 * a scaled display the picture is still not stretched past the screen's own pixels.
 */
export function actualFraming(prev: Framing, content: Box, view: Box, ratio: number): Framing {
  return zoomTo(prev, { x: view.w / 2, y: view.h / 2 }, 1 / ratio, content, view);
}

/** Zooms to `zoom`, the picture point under `at` staying where it is. */
export function zoomTo(prev: Framing, at: { x: number; y: number }, zoom: number, content: Box, view: Box): Framing {
  const z = clampZoom(zoom);
  const k = z / prev.zoom;
  return keepInView({ zoom: z, x: at.x - (at.x - prev.x) * k, y: at.y - (at.y - prev.y) * k }, content, view);
}

/** One wheel step: zooms by `factor` about `at`. */
export function zoomAbout(prev: Framing, at: { x: number; y: number }, factor: number, content: Box, view: Box): Framing {
  return zoomTo(prev, at, prev.zoom * factor, content, view);
}

/** Pans by (dx, dy) window pixels. */
export function panBy(prev: Framing, dx: number, dy: number, content: Box, view: Box): Framing {
  return keepInView({ zoom: prev.zoom, x: prev.x + dx, y: prev.y + dy }, content, view);
}

/** The factor one wheel notch of `deltaY` (a pixel mode wheel gives 100 a notch) zooms by. */
export const wheelFactor = (deltaY: number): number => Math.exp(-deltaY * 0.0015);

/** Whether a pixel is drawn as a block (sharp) rather than smoothed: from one screen pixel per image pixel up. */
export const drawnSharp = (zoom: number, ratio: number): boolean => zoom * ratio >= 1;

/** What the view opens. */
export interface ImageViewOpen {
  /** The texture's name. */
  title: string;
  /** The whole picture, as a URL the caller owns: a sheet's whole image when `rect` names a piece of it. */
  url: string;
  /** The whole picture's size in pixels. */
  size: readonly [number, number];
  /** How the picture is stored, or null when it isn't (a library texture). */
  depth: 'one' | 'indexed' | 'full' | null;
  /** x, y, width and height of the piece to open on, when the picture is a shared sheet. */
  rect: readonly [number, number, number, number] | null;
  /** Called once when the view closes: the caller frees what it made for it. */
  onClose?: () => void;
}

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string, text?: string): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

export class ImageView {
  /** Opens the picture in a dialog; a second open closes the first. */
  open(o: ImageViewOpen): void {
    this.current?.();
    const t = TEXT.surface.imageView;
    const dialog = el('dialog', 'surface-dialog image-view');
    dialog.setAttribute('aria-label', o.title);
    const title = el('h2');
    const bar = el('div', 'iv-bar');
    const fit = el('button', '', t.fit);
    fit.type = 'button';
    fit.title = t.fitTip;
    const actual = el('button', '', t.actual);
    actual.type = 'button';
    actual.title = t.actualTip;
    const sheet = el('button', '', t.wholeSheet);
    sheet.type = 'button';
    sheet.hidden = o.rect === null;
    const zoomText = el('span', 'iv-zoom');
    const close = el('button', '', t.close);
    close.type = 'button';
    bar.append(fit, actual, sheet, zoomText, close);
    const viewport = el('div', 'iv-viewport');
    viewport.tabIndex = 0;
    viewport.setAttribute('role', 'group');
    viewport.setAttribute('aria-label', o.title);
    const stage = el('div', 'iv-stage');
    const img = el('img');
    img.alt = o.title;
    img.draggable = false;
    img.src = o.url;
    // A picture the page can't decode: the viewport says so rather than showing an empty stage.
    img.addEventListener('error', () => viewport.replaceChildren(el('p', 'problem', TEXT.surface.imageView.cantRead(o.title))));
    stage.append(img);
    viewport.append(stage);
    const hint = el('p', 'iv-hint', t.hint);
    dialog.append(title, bar, viewport, hint);

    let whole = o.rect === null;
    let framing: Framing = { zoom: 1, x: 0, y: 0 };
    /** Still as fitted: the window's resizing refits it. */
    let fitted = true;
    const content = (): Box => (whole || !o.rect ? { w: o.size[0], h: o.size[1] } : { w: o.rect[2], h: o.rect[3] });
    const ratio = (): number => window.devicePixelRatio || 1;
    const area = (): Box => {
      const b = viewport.getBoundingClientRect();
      return { w: Math.max(1, b.width), h: Math.max(1, b.height) };
    };
    const draw = (): void => {
      const c = content();
      const z = framing.zoom;
      Object.assign(stage.style, { left: `${framing.x}px`, top: `${framing.y}px`, width: `${c.w * z}px`, height: `${c.h * z}px` });
      if (whole || !o.rect) {
        Object.assign(img.style, { left: '0px', top: '0px', width: '100%', height: '100%' });
      } else {
        // The piece: the whole picture, moved so the piece's corner meets the stage's.
        Object.assign(img.style, { left: `${-o.rect[0] * z}px`, top: `${-o.rect[1] * z}px`, width: `${o.size[0] * z}px`, height: `${o.size[1] * z}px` });
      }
      img.style.imageRendering = drawnSharp(z, ratio()) ? 'pixelated' : 'auto';
      viewport.dataset.zoom = String(Number(z.toFixed(4)));
      viewport.dataset.fitted = String(fitted);
      zoomText.textContent = t.zoom(Math.round(z * 100));
      const depth = o.depth ? TEXT.surface.depthWords[o.depth] : null;
      title.textContent = t.title(o.title, c.w, c.h, depth, o.rect !== null && !whole);
      sheet.textContent = whole ? t.thisPiece : t.wholeSheet;
    };
    const refit = (): void => {
      framing = fitFraming(content(), area());
      fitted = true;
      draw();
    };
    const put = (f: Framing): void => {
      framing = f;
      fitted = false;
      draw();
    };

    fit.addEventListener('click', refit);
    actual.addEventListener('click', () => put(actualFraming(framing, content(), area(), ratio())));
    sheet.addEventListener('click', () => {
      whole = !whole;
      refit();
    });
    const at = (e: { clientX: number; clientY: number }): { x: number; y: number } => {
      const b = viewport.getBoundingClientRect();
      return { x: e.clientX - b.left, y: e.clientY - b.top };
    };
    viewport.addEventListener('wheel', (e) => {
      const w = e as unknown as WheelEvent;
      w.preventDefault();
      put(zoomAbout(framing, at(w), wheelFactor(w.deltaY), content(), area()));
    });
    let drag: { x: number; y: number } | null = null;
    viewport.addEventListener('pointerdown', (e) => {
      const p = e as unknown as PointerEvent;
      if (p.button !== 0 && p.button !== 1) return;
      drag = { x: p.clientX, y: p.clientY };
      viewport.setPointerCapture?.(p.pointerId);
      viewport.classList.add('panning');
    });
    viewport.addEventListener('pointermove', (e) => {
      const p = e as unknown as PointerEvent;
      if (!drag) return;
      const dx = p.clientX - drag.x, dy = p.clientY - drag.y;
      drag = { x: p.clientX, y: p.clientY };
      put(panBy(framing, dx, dy, content(), area()));
    });
    const drop = (): void => {
      drag = null;
      viewport.classList.remove('panning');
    };
    viewport.addEventListener('pointerup', drop);
    viewport.addEventListener('pointercancel', drop);
    dialog.addEventListener('keydown', (e) => {
      const k = e as unknown as KeyboardEvent;
      if (k.key === '1') actual.click();
      else if (k.key === 'Home') refit();
      else return;
      k.preventDefault();
      k.stopPropagation();
    });
    let watch: ResizeObserver | null = null;
    let over = false;
    const finish = (): void => {
      // The dialog's own close (the page closing it, not Esc or the button) comes here too, and so does the close below.
      if (over) return;
      over = true;
      watch?.disconnect();
      this.current = null;
      dialog.close();
      dialog.remove();
      o.onClose?.();
    };
    this.current = finish;
    close.addEventListener('click', finish);
    dialog.addEventListener('close', finish);
    dialog.addEventListener('cancel', (e) => {
      e.preventDefault();
      finish();
    });
    document.body.append(dialog);
    dialog.showModal();
    refit();
    if (typeof ResizeObserver !== 'undefined') {
      watch = new ResizeObserver(() => {
        if (fitted) refit();
      });
      watch.observe(viewport);
    }
  }

  /** Closes the view open now, if any. */
  close(): void {
    this.current?.();
  }

  private current: (() => void) | null = null;
}

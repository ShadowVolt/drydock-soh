// SPDX-License-Identifier: MIT
// View › Save View as Image in the registry: the view as it is drawn (Viewport.snapshotPng) goes to main, which shows its
// save dialog and writes the PNG; the page hears the file's name, never its path. It changes nothing in the design (no
// undo step), and runs while a move, turn or resize runs, as the display modes do: the picture is the view as drawn.
//
// Prior art: Blender's View › Viewport Render Image, which writes the 3D view as it is shown.
import { TEXT } from '../../shared/text';
import type { StatusFn } from '../status-message';
import type { Viewport } from '../view/viewport';
import type { ActionRegistry } from './registry';

export interface ImageDeps {
  viewport: Pick<Viewport, 'webgl' | 'cssSize' | 'snapshotPng'>;
  /** The open design's name, for the save dialog's suggested file name. */
  name(): string;
  /** Hands the PNG to main (window.drydock.saveImage). */
  save(name: string, png: Uint8Array): Promise<{ ok: true; name: string } | { ok: false; reason: string }>;
  status: StatusFn;
  /** The user acted (Claude's marks go), as each view action counts. */
  acted?(): void;
}

/** The file name the save dialog starts at: the design's name with .png. */
export function imageFileName(design: string): string {
  return `${design.replace(/\.soh$/i, '') || TEXT.document.untitled}.png`;
}

/** Registers view.saveImage. The answer takes it out again. */
export function registerImageActions(r: ActionRegistry, d: ImageDeps): () => void {
  let saving = false;
  const drawable = (): boolean => d.viewport.webgl && d.viewport.cssSize[0] > 0 && d.viewport.cssSize[1] > 0;
  return r.register('view.saveImage', {
    whileBusy: true,
    available: () => (drawable() ? true : TEXT.viewImage.cantDraw),
    run: () => {
      d.acted?.();
      if (saving) return;
      saving = true;
      void (async () => {
        try {
          let png: Uint8Array;
          try {
            png = await d.viewport.snapshotPng();
          } catch {
            return d.status(TEXT.viewImage.notEncoded, 'problem');
          }
          let out: Awaited<ReturnType<ImageDeps['save']>>;
          try {
            out = await d.save(imageFileName(d.name()), png);
          } catch {
            return d.status(TEXT.viewImage.notSaved, 'problem');
          }
          if (out.ok) d.status(TEXT.viewImage.saved(out.name), 'note');
          else if (out.reason !== 'cancelled') d.status(out.reason, 'problem');
        } finally {
          saving = false;
        }
      })();
    },
  });
}

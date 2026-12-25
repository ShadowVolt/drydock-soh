// SPDX-License-Identifier: MIT
// Save UV Layout as Image (Surface C Task 18B, from Task 18): a texture's islands drawn as a PNG at the texture's own size,
// clear behind the lines, for painting over in another program; with the texture's picture under the lines when asked. On
// a piece of a shared sheet it is the piece. Core draws it (api.uvLayoutImage) and the save dialog writes it
// (window.drydock.saveImage, as View > Save View as Image does).
//
// Prior art: Blender's UV > Export UV Layout, the way every texture painter gets a layout to paint on.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import type { StatusFn } from '../../status-message';
import { hasPicture } from '../palette-pictures';
import { listOf } from './layer-rules';
import { stackOf } from './stacks';
import { noAnswer } from '../../core-log';

export interface LayoutDeps {
  host(): { readonly design: api.Design; readonly companion: api.Companion };
  status: StatusFn;
  /** Hands the PNG to main, which shows its save dialog (window.drydock.saveImage). */
  save(name: string, png: Uint8Array): Promise<{ ok: true; name: string } | { ok: false; reason: string }>;
}

/** Whether any face shows texture `id`: most rows of a new design have a slot and no face, so no islands to draw. */
export function usedByFaces(h: { readonly design: api.Design; readonly companion: api.Companion }, id: string): boolean {
  try {
    return api.facesWhere(h.design, h.companion, { texture: id }).length > 0;
  } catch (err) {
    noAnswer("a texture's faces", err);
    return false;
  }
}

/** Why texture `id` has no picture to lie under the lines: it has neither layers nor an image in its slot (one of the game's own textures). Null when it has one. */
export function whyNoPicture(h: { readonly design: api.Design; readonly companion: api.Companion }, id: string): string | null {
  if (stackOf(h.companion, id)) return null;
  const slot = listOf(h)?.textures.find((x) => x.id === id)?.place?.slot;
  return slot !== undefined && hasPicture(h.design, slot) ? null : TEXT.surface.layers.rowMenu.noPicture;
}

/**
 * Why texture `id`'s layout can't be saved as a plain image, and why not with the picture under the lines, or null where it can. The texture row's menu and
 * the UV editor's Layout menu both use this, so they gray the same entries with the same words.
 */
export function layoutWhy(h: { readonly design: api.Design; readonly companion: api.Companion }, id: string): { readonly plain: string | null; readonly picture: string | null } {
  if (!usedByFaces(h, id)) return { plain: TEXT.surface.layers.rowMenu.noFaces, picture: TEXT.surface.layers.rowMenu.noFaces };
  return { plain: null, picture: whyNoPicture(h, id) };
}

/** The file name the save dialog starts at: the texture's name and "uv layout", with the texture's picture noted when it is under the lines. */
export function layoutFileName(texture: string, picture: boolean): string {
  const stem = texture.replace(/[\\/:*?"<>|\u0000-\u001f]+/g, '-').replace(/\s+/g, ' ').trim().replace(/[. ]+$/, '') || 'texture';
  return `${stem} ${picture ? TEXT.surface.layers.layout.fileWithPicture : TEXT.surface.layers.layout.file}.png`;
}

/**
 * Draws texture `id`'s layout and offers it for saving; the status bar says what happened. True when a file was written. A
 * texture with no faces on it has no islands, so there is nothing to draw, and that is said.
 */
export async function saveLayout(d: LayoutDeps, id: string, picture: boolean): Promise<boolean> {
  const t = TEXT.surface.layers.layout;
  const h = d.host();
  const tex = listOf(h)?.textures.find((x) => x.id === id);
  if (!tex) return d.status(t.noTexture, 'problem'), false;
  if (!usedByFaces(h, id)) return d.status(t.noFaces(tex.name), 'problem'), false;
  d.status(t.drawing(tex.name));
  // The page gets a turn to show the line before the drawing starts.
  await new Promise<void>((r) => setTimeout(r, 0));
  let png: Uint8Array;
  try {
    ({ png } = api.uvLayoutImage(h.design, h.companion, id, { picture }));
  } catch (e) {
    d.status(e instanceof Error ? e.message : String(e), 'problem');
    return false;
  }
  let out: Awaited<ReturnType<LayoutDeps['save']>>;
  try {
    out = await d.save(layoutFileName(tex.name, picture), png);
  } catch {
    d.status(t.notSaved, 'problem');
    return false;
  }
  if (out.ok) d.status(t.saved(out.name), 'note');
  else if (out.reason === 'cancelled') d.status('');
  else d.status(out.reason, 'problem');
  return out.ok;
}

// SPDX-License-Identifier: MIT
// What the full-size image view (image-view.ts) shows for a texture row or a slot, from the design alone: the picture
// stored on the slot (a piece of a shared sheet on its rectangle), the library texture the game draws there (read from
// the worker at its full size), the file of a texture that is not on the palette yet (read from the textures folder), or
// the reason there is nothing to show (the hull material, a texture with nothing stored). Pure, so it is tested without
// a page.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { hasPicture, paletteRow, slotPicture } from './palette-pictures';
import type { TextureRow } from './texture-rows';
import { noAnswer } from '../core-log';

type Rect = readonly [number, number, number, number];
type Slots = api.PaletteReport['slots'];

/** What View image opens. */
export type ImageSource =
  /** The picture stored on a palette slot: the whole sheet, and the piece to open on when the texture is one piece of it. */
  | { kind: 'slot'; slot: number; png: Uint8Array; rect: Rect | null; size: readonly [number, number]; depth: 'one' | 'indexed' | 'full' }
  /** The game's library texture `id`, read from the worker. */
  | { kind: 'library'; id: number }
  /** A file of the design's textures folder, for a texture that no face uses yet. */
  | { kind: 'file'; file: string }
  /** Nothing to show, and why. */
  | { kind: 'none'; why: string };

const none = (why: string): ImageSource => ({ kind: 'none', why });
const depthName = (d: 1 | 8 | 32 | null): 'one' | 'indexed' | 'full' => (d === 1 ? 'one' : d === 32 ? 'full' : 'indexed');

/** The picture of slot `slot` as stored, or what the game draws there instead: its library texture. */
function ofSlot(d: api.Design, slot: number, rect: Rect | null, depth: 1 | 8 | 32 | null): ImageSource {
  const shown = paletteRow(d, slot);
  if (shown?.shows === 'image' && shown.size) {
    const png = slotPicture(d, slot);
    if (png) return { kind: 'slot', slot, png, rect, size: shown.size, depth: depthName(depth) };
  }
  // A slot whose picture the game can't use shows its library texture, as the slot's thumbnail does.
  if (shown?.shows === 'plate') return none(TEXT.surface.imageView.noImageMaterial);
  if (shown?.shows === 'library') return { kind: 'library', id: shown.library };
  return none(TEXT.surface.imageView.noImageYet);
}

/** What View image opens for texture row `row`: its slot's picture, else its source's. */
export function textureImage(d: api.Design, c: api.Companion, row: Pick<TextureRow, 'id' | 'slot' | 'rect' | 'kind'>, slots: Slots): ImageSource {
  if (row.kind === 'material') return none(TEXT.surface.imageView.noImageMaterial);
  if (row.slot !== null) return ofSlot(d, row.slot, row.rect, slots[row.slot]?.depth ?? null);
  // On no slot yet: its source says where its picture is.
  let t: api.SurfaceEntry['textures'][number] | undefined;
  try {
    t = api.surfaceOf(d, c).textures.find((x) => x.id === row.id);
  } catch (err) {
    noAnswer("a texture's picture", err);
    t = undefined;
  }
  if (!t) return none(TEXT.surface.imageView.noImageYet);
  if ('library' in t.source) return { kind: 'library', id: t.source.library };
  if ('file' in t.source) return { kind: 'file', file: t.source.file };
  // Painted in layers and on no slot: it has no sheet yet.
  if ('stack' in t.source) return none(TEXT.surface.imageView.noImageYet);
  // A slot's own picture, or nothing of it stored.
  return hasPicture(d, t.source.slot) ? ofSlot(d, t.source.slot, null, slots[t.source.slot]?.depth ?? null) : none(TEXT.surface.imageView.noImageYet);
}

/** What View image opens for slot `slot` of the slots list: its whole picture, a sheet whole. */
export function slotImage(d: api.Design, slot: Slots[number]): ImageSource {
  if (slot.holds === 'material') return none(TEXT.surface.imageView.noImageMaterial);
  if (slot.holds === 'free' && slot.size === null) return none(TEXT.surface.imageView.noImageSlot);
  return ofSlot(d, slot.slot, null, slot.depth);
}

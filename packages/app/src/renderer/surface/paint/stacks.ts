// SPDX-License-Identifier: MIT
// Where a texture's layers are in the companion (Surface C Task 18B): the stack a texture is painted in, the textures
// that have one, and whether their sheets are out of date. Reads only, from what the page holds; core's own edits change
// them. Pure: no DOM.
import type * as api from '@drydock-soh/core/api';

/** A texture painted in layers, with its stack. */
export interface Stacked {
  readonly texture: api.SurfaceTexture;
  readonly id: string;
  readonly stack: api.PaintStack;
}

/** Texture `textureId`'s stack, or null when it is not painted in layers (or its stack is gone). */
export function stackOf(c: api.Companion, textureId: string | null): Stacked | null {
  const entry = c.surface;
  const t = entry?.textures.find((x) => x.id === textureId);
  if (!entry || !t || !('stack' in t.source)) return null;
  const stack = entry.stacks?.[t.source.stack];
  return stack ? { texture: t, id: t.source.stack, stack } : null;
}

/** Every texture painted in layers, in the list's order. */
export function stackedTextures(c: api.Companion): Stacked[] {
  const entry = c.surface;
  if (!entry?.stacks) return [];
  return entry.textures.flatMap((t) => {
    const s = 'stack' in t.source ? entry.stacks![t.source.stack] : undefined;
    return s && 'stack' in t.source ? [{ texture: t, id: t.source.stack, stack: s }] : [];
  });
}

/** Whether any texture of the design is painted in layers. */
export const hasStacks = (c: api.Companion): boolean => stackedTextures(c).length > 0;

/** The kinds of layer kept as a recipe: the document worker gives their picture at the stack's own size (laidLayers). */
const RECIPES: readonly api.PaintLayer['kind'][] = ['strips', 'text', 'screen'];
/** Whether the page needs the document worker for a stack's picture: a layer that draws has a mask of faces or by the ship's shape, a gradient, or is a recipe. */
export const readsFaces = (s: api.PaintStack): boolean => s.layers.some((l) => l.visible && l.opacity > 0 && ((l.mask && !('file' in l.mask)) || (l.fill && 'kind' in l.fill) || RECIPES.includes(l.kind)));

// SPDX-License-Identifier: MIT
// The palette panel's slots list as rows of words, and each slot's right-click menu, from core's palette report. The
// slots are the game's 15 palette entries; the textures list is what the user works with, so this list starts
// collapsed (the plan's pitfall: slots shown as the main thing). Pure, so it is tested without a page.
//
// Prior art: Blender's material slots list (a row a slot, its context menu with the slot's operations).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { grouped } from '../status-budget';

type Slot = api.PaletteReport['slots'][number];

export interface SlotRow {
  slot: number;
  /** 'Slot 4'. */
  label: string;
  pinned: boolean;
  /** TEXT.surface.holds' word, and the texture names on it. */
  holds: string;
  /** Nothing of the user's is on it. */
  free: boolean;
  /** '512 x 256, indexed', or '' for a library texture or the material. */
  size: string;
  faces: string;
  cost: string;
}

/** The words for a stored image's depth. */
export function depthWord(depth: 1 | 8 | 32 | null): string {
  const w = TEXT.surface.depthWords;
  return depth === 1 ? w.one : depth === 32 ? w.full : w.indexed;
}

/** The slots list's rows, slot 0 first; `names` gives each texture id's name. */
export function slotRows(r: Pick<api.PaletteReport, 'slots'>, names: ReadonlyMap<string, string> = new Map()): SlotRow[] {
  return r.slots.map((s) => {
    const on = s.ids.map((id) => names.get(id) ?? id);
    const word = TEXT.surface.holds[s.holds];
    return {
      slot: s.slot,
      label: TEXT.surface.slotLabel(s.slot),
      pinned: s.pinned,
      holds: s.lent ? TEXT.surface.lent(on.length ? on.join(', ') : word) : on.length && s.holds !== 'free' ? `${word}: ${on.join(', ')}` : word,
      free: s.holds === 'free' || !!s.lent,
      size: s.size ? TEXT.surface.slotSize(s.size[0], s.size[1], depthWord(s.depth)) : '',
      faces: TEXT.surface.faces(s.faces),
      cost: s.bytes > 0 ? TEXT.surface.cost(grouped(s.bytes)) : TEXT.surface.noCost,
    };
  });
}

export type SlotAction = 'view' | 'pin' | 'unpin' | 'move' | 'merge' | 'free' | 'replace' | 'gameTerms';

export interface SlotMenuEntry {
  action: SlotAction;
  label: string;
  /** For Move to and Merge into: the slots it can go to (every other slot); null for the rest. */
  targets: number[] | null;
  enabled: boolean;
  /** Why the entry is grayed. */
  why?: string;
}

/**
 * Slot `slot`'s right-click menu: View image, Pin or Unpin, Move to slot, Merge into, Free, Replace image and Show in game terms.
 * Merge takes the faces somewhere, so it needs faces; Replace needs an image there; Free needs a slot not already free.
 */
export function slotMenu(slot: Slot, all: readonly Slot[]): SlotMenuEntry[] {
  const m = TEXT.surface.slotMenu;
  const others = all.map((s) => s.slot).filter((n) => n !== slot.slot);
  const image = slot.holds === 'texture' || slot.holds === 'sheet' || (slot.holds === 'free' && slot.size !== null);
  // View image shows what the slot holds: its picture, or the library texture; nothing for a slot with neither.
  const viewable = slot.holds === 'texture' || slot.holds === 'sheet' || slot.holds === 'library' || (slot.holds === 'free' && slot.size !== null);
  return [
    { action: 'view', label: m.view, targets: null, enabled: viewable, ...(viewable ? {} : { why: slot.holds === 'material' ? TEXT.surface.imageView.noImageMaterial : TEXT.surface.imageView.noImageSlot }) },
    slot.pinned ? { action: 'unpin', label: m.unpin, targets: null, enabled: true } : { action: 'pin', label: m.pin, targets: null, enabled: true },
    { action: 'move', label: m.move, targets: others, enabled: true },
    { action: 'merge', label: m.merge, targets: others, enabled: slot.faces > 0 },
    // Free on a slot faces use becomes a merge: it asks where they go (the design's rule). Default floors and ceilings go by themselves.
    { action: 'free', label: m.free, targets: slot.faces > 0 && !slot.lent ? others : null, enabled: slot.holds !== 'free' },
    // By slot only when it holds one texture: a sheet's pieces are replaced from their own rows.
    { action: 'replace', label: m.replace, targets: null, enabled: image && slot.ids.length === 1 },
    { action: 'gameTerms', label: m.gameTerms, targets: null, enabled: true },
  ];
}

/** Show in game terms: what the game's own Palette dialog shows for the slot: a library texture by name and id, an image by its name, or the material. */
export function gameTerms(slot: number, src: api.SlotSource | undefined, imageName: string | null): string {
  const t = TEXT.surface;
  if (src?.kind === 'image') return t.gameTerms(slot, imageName ? t.gameImage(imageName) : t.gameImageUnnamed);
  if (src?.kind === 'library' && src.plate) return t.gameTerms(slot, t.gameMaterial);
  if (src?.kind === 'library') return t.gameTerms(slot, t.gameLibrary(libraryName(src.id), src.id));
  return t.gameTerms(slot, t.gameMaterial);
}

/** A library texture's shown name by id (TEXTURE_LIBRARY's label); its number when the library doesn't name it. */
export function libraryName(id: number): string {
  return api.TEXTURE_LIBRARY.find((t) => t.id === id)?.label ?? `#${id}`;
}

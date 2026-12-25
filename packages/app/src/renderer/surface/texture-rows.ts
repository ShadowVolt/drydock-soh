// SPDX-License-Identifier: MIT
// The palette panel's textures list as rows of words, from core's palette report: each texture's name, where it sits
// (a slot of its own, a piece of a shared sheet, nowhere yet), what it is used for and what it costs. Pure, so the
// rows are tested without a page; palette-panel.ts draws them.
import type * as api from '@drydock-soh/core/api';
import type { Units } from '../../shared/ipc';
import { TEXT } from '../../shared/text';
import { grouped } from '../status-budget';
import { areaWords, holdsWords } from './use-words';

export interface TextureRow {
  id: string;
  name: string;
  /** TEXT.surface.place's words: 'own slot 9', 'sheet in 10', or none yet. */
  place: string;
  /** The slot it sits on, or null when no face uses it yet: the thumbnail is read from there. */
  slot: number | null;
  /** On a shared sheet, its rectangle there (x, y, w, h in pixels); null for a slot of its own. */
  rect: readonly [number, number, number, number] | null;
  /** How much of the ship shows it, and its strips and pieces: "131 m², 22 strips"; TEXT.surface.use.notUsed for one that nobody sees on it. */
  use: string;
  /** Whether any face shows it, those nobody sees too: its slot isn't free then. */
  used: boolean;
  /** Its memory cost, or TEXT.surface.noCost for a library texture (the game ships it). */
  cost: string;
  kind: api.PaletteReport['textures'][number]['kind'];
  repeats: boolean;
  /** Set when its source file is gone (TEXT.surface.noSource), or when it is listed as a Picture its faces tile (TEXT.surface.kindDiffers). */
  note: string | null;
}

/** The place words for texture `t`. */
export function placeText(t: Pick<api.PaletteReport['textures'][number], 'place'>): string {
  if (!t.place) return TEXT.surface.place.none;
  return t.place.rect ? TEXT.surface.place.sheet(t.place.slot) : TEXT.surface.place.own(t.place.slot);
}

/** How much of the ship shows texture `t`, and what it holds. The area counts a door once; its faces would count once for each of its positions. `away`: the user said that a guess at its strips is none. */
function useOf(t: Pick<api.PaletteReport['textures'][number], 'area' | 'strips' | 'pieces' | 'found'>, u: Units, away: boolean): string {
  // By the area and not the faces: those of walked spaces, barriers and jigs count in no area, as nobody sees them on a ship.
  if (!(t.area > 0)) return TEXT.surface.use.notUsed;
  // Strips in the notes are no guess: a texture used as a trim sheet after all says them again.
  const holds = t.found && away ? '' : holdsWords(t.strips, t.pieces);
  return holds ? areaWords(t.area, u) + TEXT.surface.use.comma + holds : areaWords(t.area, u);
}

/** The textures list's rows, in the list's order. `putAway`: whether the guess at a texture's strips was put away (Not a Trim Sheet). */
export function textureRows(r: Pick<api.PaletteReport, 'textures'>, u: Units, putAway: (id: string) => boolean = () => false): TextureRow[] {
  return r.textures.map((t) => ({
    id: t.id,
    name: t.name,
    place: placeText(t),
    slot: t.place?.slot ?? null,
    rect: t.place?.rect ? [t.place.rect[0], t.place.rect[1], t.place.rect[2], t.place.rect[3]] : null,
    use: useOf(t, u, putAway(t.id)),
    used: t.faces > 0,
    cost: t.kind === 'library' || t.kind === 'material' ? TEXT.surface.noCost : TEXT.surface.cost(grouped(t.bytes)),
    kind: t.kind,
    repeats: t.repeats,
    note: t.noSource ? TEXT.surface.noSource : t.kindDiffers ? TEXT.surface.kindDiffers : null,
  }));
}

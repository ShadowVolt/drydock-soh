// SPDX-License-Identifier: MIT
// The words and figures made of the core's answer on what a texture's strips are used for (api.TrimUse): the texture list, the
// pane, the cards and the tip in the view all say it with these, so that they never say it in two ways. Pure. The words
// themselves are TEXT.surface.use.
//
// Of a strip that no face shows, kindWords says "Not used" and the other words of a strip are empty.
import type * as api from '@drydock-soh/core/api';
import { FEET_PER_METER } from '../../shared/grid-snap';
import type { Units } from '../../shared/ipc';
import { TEXT } from '../../shared/text';
import { grouped } from '../status-budget';
import { toDisplay } from '../units';

const M2_PER_FT2 = 1 / (FEET_PER_METER * FEET_PER_METER);

/** An area in square feet, in the unit shown: one decimal under 9.95 of it, two under 0.095. */
export function areaWords(ft2: number, u: Units): string {
  const v = u === 'm' ? ft2 * M2_PER_FT2 : ft2;
  return TEXT.surface.use.area(v >= 9.95 ? grouped(v) : v.toFixed(v >= 0.095 ? 1 : 2), u);
}

/** "22 strips", "6 strips and 25 pieces"; '' for neither. */
export function holdsWords(strips: number, pieces: number): string {
  const t = TEXT.surface.use;
  if (strips && pieces) return t.and(t.strips(strips), t.pieces(pieces));
  return strips ? t.strips(strips) : pieces ? t.pieces(pieces) : '';
}

/** How many strips and pieces an answer holds. A row of pictures on a drawn sheet is a strip. */
export function countsOf(u: api.TrimUse): { readonly strips: number; readonly pieces: number } {
  const pieces = u.places.filter((p) => p.kind === 'piece').length;
  return { strips: u.places.length - pieces, pieces };
}

/** What it is on: "Walls", "Walls and ceilings", "A bit of everything" or "Not used". */
export function kindWords(p: api.PlaceUse): string {
  const t = TEXT.surface.use;
  if (!p.faces || !p.kinds.length) return t.none;
  const by = new Map(p.kinds.map((k) => [k.kind, k.area]));
  const floors = by.get('floors') ?? 0, tops = by.get('tops') ?? 0;
  // Where most of what lies flat is walked on, the rest of it is floor too: the edge of a floor, a step.
  if (floors > tops) {
    by.set('floors', floors + tops);
    by.delete('tops');
  }
  const [a, b] = [...by].sort((x, y) => y[1] - x[1]);
  // Faces without a size have no shares.
  if (!b || !(p.area > 0)) return t.kinds[a![0]];
  const most = a![1] / p.area, next = b[1] / p.area;
  if (most >= 0.7 && next < 0.19) return t.kinds[a![0]];
  return most + next < 0.65 ? t.mixed : t.and(t.kinds[a![0]], t.kindsAfter[b[0]]);
}

/** What a room shows of `area` ft² is no more than a trace up to this: 0.04 m², or 2% where the whole is less than 2 m². */
export const traceOf = (area: number): number => Math.min(0.04 / M2_PER_FT2, area / 50);

/** In which rooms, the largest first, with its doors counted. */
export function roomWords(p: api.PlaceUse, u: api.TrimUse): string {
  const t = TEXT.surface.use;
  if (!p.faces) return '';
  const trace = traceOf(p.area);
  const kept = p.rooms.filter((r) => r.area > trace);
  // Where every room is a trace, the largest is still better than nothing.
  const rooms = kept.length || p.doors ? kept : p.rooms.slice(0, 1);
  if (!rooms.length) return p.doors ? t.doors(p.doors) : '';
  // On a sheet that one room shows, its name says more.
  const every = u.rooms.length > 1 && rooms.length === u.rooms.length;
  const names = rooms.map((r) => u.rooms[r.room] ?? '').filter(Boolean).join(t.comma);
  const onDoors = p.kinds.find((k) => k.kind === 'doors')?.area ?? 0;
  if (p.doors && onDoors > rooms[0]!.area) return [t.doors(p.doors), every ? t.everyRoomAfter : names].join(t.comma);
  return every ? t.everyRoom : names;
}

/** "True size", "Not stretched", "Partly stretched" or "Stretched". */
export function laidWord(p: api.PlaceUse, u: api.TrimUse): string {
  const t = TEXT.surface.use.laid;
  if (!p.faces) return '';
  const { trueSize, even, stretched } = p.laid;
  if (u.pxPerFt !== null && trueSize >= 0.7) return t.trueSize;
  if (trueSize + even >= 0.7) return t.even;
  return stretched >= 0.7 ? t.stretched : t.partly;
}

/** Most of it faces up or down, a table's top as well as a floor, so that how far its faces reach across it is a width. */
export function liesFlat(p: api.PlaceUse): boolean {
  return p.flat > 0.5;
}

/** "about 0.7 m high", and "wide" where most of it lies flat. */
export function acrossWords(p: api.PlaceUse, u: Units): string {
  const t = TEXT.surface.use;
  const v = toDisplay(p.across[1], u);
  if (!p.faces || !(v > 0)) return '';
  const small = u === 'm' ? v < 0.095 : v < 0.95;
  const length = !small ? t.length(v.toFixed(1), u) : t.length(String(Math.max(1, Math.round(v * (u === 'm' ? 100 : 12)))), u === 'm' ? 'cm' : 'in');
  return liesFlat(p) ? t.wide(length) : t.high(length);
}

/** The name the user gave, or null for Strip 4 and Piece 2. */
export function givenName(p: api.PlaceUse): string | null {
  const name = p.name.trim();
  const n = /\d+$/.exec(name)?.[0];
  if (!name) return null;
  if (n === undefined) return name;
  // The core names what it finds, and Edit Strips what is drawn there.
  const t = TEXT.surface.sheets.picture;
  return [`Strip ${n}`, `Piece ${n}`, t.stripName(Number(n)), t.pieceName(Number(n))].includes(name) ? null : name;
}

/**
 * What the open texture is: "Trim sheet, 22 strips", "Picture, 27 pieces", "Picture, 1024 × 1024 px", "Texture of the game".
 * `row`: the texture as the palette report has it, with its size where that is known. Null for `u` before the first answer, and
 * for a guess that was put away.
 */
export function textureWords(u: api.TrimUse | null, row: { kind: 'image' | 'library' | 'material'; size: readonly [number, number] | null }): string {
  const t = TEXT.surface.use;
  if (row.kind !== 'image') return t.game;
  if (u?.places.length) {
    const n = countsOf(u);
    return u.sheet ? t.sheet(holdsWords(n.strips, n.pieces)) : t.picture(holdsWords(n.strips, n.pieces));
  }
  // The answer's size is the slot's whole picture, which a texture on a shared sheet has a part of. On no slot it is that of the
  // texture's layers, and 1 x 1 where it has none and nobody knows.
  const size = row.size ?? (u && u.size[0] * u.size[1] > 1 ? u.size : null);
  return size ? t.pictureSize(size[0], size[1]) : t.plainPicture;
}

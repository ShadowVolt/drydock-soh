// SPDX-License-Identifier: MIT
// The furniture that comes with Drydock and the project's own props, as Furnish's shelf lists and hangs them: read through main once and again when it is asked for. A saved room and
// a prop with a door in it are among them; those stand upright where they are put (whole.ts) and not on whatever is there.
import * as api from '@drydock-soh/core/api';
import { noAnswer } from '../../core-log';
import { readPropLibrary, savedRoomKeys, type LibraryBlock, type PlaceableLibrary } from '../../props/prop-panel';
import { partRows } from '../../view/part-rows';

export type LibrarySource = 'furniture' | 'prop';
/** What can be hung from a library, or why nothing can. */
export type LibraryNow = (PlaceableLibrary & { readonly pieces: readonly Piece[] }) | { readonly blocked: LibraryBlock };

/** `whole`: it is put there as it is, a saved room or a prop with a door; null for what stands on a surface, or hangs from one. */
export interface Piece extends api.PropListing {
  readonly whole: 'room' | 'door' | null;
}

const had = new Map<LibrarySource, LibraryNow>();
/** As it was read last; null before the first time. */
export const libraryNow = (from: LibrarySource): LibraryNow | null => had.get(from) ?? null;

/** Reads it. Never rejects: what can't be read is blocked, or stays as it was. */
export async function readLibrary(from: LibrarySource): Promise<LibraryNow | null> {
  try {
    const r = await readPropLibrary(window.drydock, from === 'furniture');
    had.set(from, 'blocked' in r ? r : { ...r, pieces: piecesOf(r) });
  } catch (err) {
    noAnswer('a prop library', err);
  }
  return libraryNow(from);
}

/** The props that can be put down, by name. */
function piecesOf(l: PlaceableLibrary): readonly Piece[] {
  const rooms = savedRoomKeys(l.lib);
  const doors = new Set(partRows(l.lib.design).filter((p) => p.type === api.PART_TYPES.Door).map((p) => p.id));
  const whole = (p: api.PropListing): Piece['whole'] => (rooms.has(p.key) ? 'room' : p.partIds.some((id) => doors.has(id)) ? 'door' : null);
  return l.listing.filter((p) => p.problem === null).map((p) => ({ ...p, whole: whole(p) })).sort((a, b) => a.name.localeCompare(b.name));
}

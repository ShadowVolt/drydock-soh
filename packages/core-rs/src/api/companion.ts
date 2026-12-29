// SPDX-License-Identifier: MIT
// A companion as the api gives it: a plain object of its sections, with the handle of the companion it is of, if any.
// The page and the tools read the sections as they always did.
//
// - A section keeps its object for as long as it is the same in the module: a companion read after an edit shares every
//   section the edit left alone with the one before it, and every tile of paint.
// - The unsaved images and the paint tiles are under `surface` as before; between threads they go apart (`Sent`).
import type { Handle } from '../wire';
import { afterCall, dropLater, isLive, op, stand } from './core';
import { EMPTY_COMPANION } from './constants';
import type { Section, SectionKey, Sent } from './ops';
import { Known, emptyHandle } from './plain';
import { applyDeltas } from './pixels';
import type { Companion, SurfaceEntry } from './types/api';

/** The sections by name, in the order the file and a change name them, and the three that no change names. */
export const SECTIONS: readonly SectionKey[] = Object.freeze([
  'stationSets', 'probes', 'references', 'symmetry', 'links', 'sketches', 'names', 'hiddenFaces', 'doors', 'library', 'props', 'surface', 'systems', 'newPartType', 'rooms', 'groups', 'folding', 'drawings', 'guide', 'ignored', 'firingPoints', 'systemMarkers', 'modPacks',
  'cursor', 'other', 'unused',
]);

/** The companion of a design that has none, one object (`===`): `companionOf` gives it for the module's own empty one, and it crosses as that one's handle. */
export { EMPTY_COMPANION } from './constants';

const companions = new Known<Companion>();
/** The companions filled last, newest first: what the next one is told apart from. The newest is held, so that there is one. */
let recent: WeakRef<Companion>[] = [];
const newest: { held: Companion | null } = { held: null };
const RECENT = 8;

/** Everything known of the instance before (core.ts `restart`). */
export function forgetCompanions(): void {
  companions.clear();
  recent = [];
  newest.held = null;
}

/** The object for a companion's handle, as `designOf` is for a design's. It has its sections once the call that gave it is over. */
export function companionOf(handle: Handle): Companion {
  if (handle.rev === emptyHandle.now?.rev) {
    dropLater(handle);
    return EMPTY_COMPANION;
  }
  const had = companions.get(handle.rev);
  if (had && isLive(had)) {
    dropLater(handle);
    return had;
  }
  const c = stand({} as Companion, handle);
  companions.set(handle.rev, c);
  afterCall(() => fill(c));
  return c;
}

function fill(c: Companion): void {
  const have = recent.map((w) => w.deref()).filter((x) => x !== undefined && isLive(x)) as Companion[];
  const { base, sent, files, images } = op('read.companion', { companion: c, have });
  Object.assign(c, withSent(base === null ? EMPTY_COMPANION : have[base]!, sent));
  const s = c.surface;
  if (s) {
    const [pixels, unsaved] = [inOrder(s.pixels, files), inOrder(s.unsaved, images)];
    if (pixels !== s.pixels || unsaved !== s.unsaved) (c as { surface: SurfaceEntry }).surface = { ...s, ...(unsaved && { unsaved }), ...(pixels && { pixels }) };
  }
  recent = [new WeakRef(c), ...have.map((x) => new WeakRef(x))].slice(0, RECENT);
  newest.held = c;
}

/** `r` with its fields in the order of `keys`, which are all of them; itself when they are. */
function inOrder<T>(r: Readonly<Record<string, T>> | undefined, keys: readonly string[]): Readonly<Record<string, T>> | undefined {
  return !r || Object.keys(r).every((k, i) => k === keys[i]) ? r : Object.fromEntries(keys.map((k) => [k, r[k]!]));
}

/** `c` with what a change sent: the page's own copy, with no module needed. Sections that didn't come stay the same objects. */
export function withSent(c: Companion, sent: Pick<Sent, 'sections' | 'pixels' | 'images'>): Companion {
  const now = new Map<string, unknown>(Object.entries(c));
  for (const s of sent.sections) {
    if (s.value === undefined) now.delete(s.key);
    else now.set(s.key, s.value);
  }
  const surface = surfaceWith(c.surface, now.get('surface') as SurfaceEntry | undefined, sent);
  if (surface) now.set('surface', surface);
  if (!sent.sections.length && surface === c.surface) return c;
  // In one order, whatever came first.
  const out: Record<string, unknown> = { version: c.version };
  for (const k of SECTIONS) if (now.has(k)) out[k] = now.get(k);
  return out as unknown as Companion;
}

/** The surface after a change: `came` is the section as it came, or `was` itself where none did. */
function surfaceWith(was: SurfaceEntry | undefined, came: SurfaceEntry | undefined, sent: Pick<Sent, 'pixels' | 'images'>): SurfaceEntry | undefined {
  if (!came) return undefined;
  const images = Object.entries(sent.images);
  if (came === was && !sent.pixels.length && !images.length) return was;
  const pixels = sent.pixels.length ? applyDeltas(was?.pixels, sent.pixels) : was?.pixels;
  let unsaved = was?.unsaved;
  if (images.length) {
    const u = new Map(Object.entries(unsaved ?? {}));
    for (const [f, png] of images) {
      if (png === null) u.delete(f);
      else u.set(f, png);
    }
    unsaved = Object.fromEntries(u);
  }
  const some = (x: object | undefined): boolean => x !== undefined && Object.keys(x).length > 0;
  const { pixels: _p, unsaved: _u, ...rest } = came;
  void _p, void _u;
  return { ...rest, ...(some(unsaved) ? { unsaved: unsaved! } : {}), ...(some(pixels) ? { pixels: pixels! } : {}) };
}

/** The sections of a whole companion, for one that is sent whole: the surface's without its paint and unsaved images (`Sent.pixels`, `Sent.images`). */
export function sectionsOf(c: Companion): readonly Section[] {
  return SECTIONS.flatMap((key): Section[] => {
    const value = (c as unknown as Readonly<Record<string, unknown>>)[key];
    if (value === undefined) return [];
    if (key !== 'surface') return [{ key, value }];
    const { pixels: _p, unsaved: _u, ...rest } = value as SurfaceEntry;
    void _p, void _u;
    return [{ key, value: rest }];
  });
}

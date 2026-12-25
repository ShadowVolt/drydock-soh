// SPDX-License-Identifier: MIT
// The texture list's source images, read for core (design 2026-12-14 §6.4): the PNGs kept unchanged in the design's
// `textures` folder, which core never reads itself. Every read goes through the host's FileAccess, so its rules (the
// project folder, the files the user named, the allowed design's own textures folder) hold; a path that climbs out of
// the folder is left out before anything is asked of the disk. Surface A Task 3 wires this into Session.edit for the
// edits that redraw an image (pre-flight ruling F5).
import { dirname, join } from 'node:path';
import { libraryTexturePng, type Design, type SurfaceEntry } from '@drydock-soh/core/api';
import type { FileAccess } from './files';
import { questions } from './questions';

/** The folder the source images live in, beside the design. */
export const TEXTURE_FOLDER = 'textures';
/** The largest source read: 64 MB, as the other reads of pictures. */
const MAX_SOURCE_BYTES = 64 * 1024 * 1024;

/**
 * Whether `file` names a file directly in the textures folder, by its text alone: 'textures/<name>', no '..', '.',
 * empty name, backslash or drive.
 */
export function inTextureFolder(file: string): boolean {
  const parts = file.split('/');
  const name = parts[1] ?? '';
  return parts.length === 2 && parts[0] === TEXTURE_FOLDER && name !== '' && name !== '.' && name !== '..' && !/[\\:\u0000-\u001f]/.test(name);
}

/**
 * The source PNGs of the textures `ids` (all when left out), read through `files` from the design's textures folder,
 * by texture id; a missing or refused file is left out, so core falls back to the stored image. A texture on no slot has no
 * stored image: for one whose file is missing, the copy kept beside it is read (its `original`, when that is a PNG). A design with no path
 * (never saved) reads none. A path outside the folder is left out without a read.
 */
export async function surfaceSources(files: FileAccess, designPath: string | null, entry: SurfaceEntry, ids?: readonly string[]): Promise<Map<string, Uint8Array>> {
  const out = new Map<string, Uint8Array>();
  if (designPath === null) return out;
  const folder = dirname(designPath);
  const wanted = ids === undefined ? null : new Set(ids);
  for (const t of entry.textures) {
    if (wanted !== null && !wanted.has(t.id)) continue;
    if (!('file' in t.source) || !inTextureFolder(t.source.file)) continue;
    // An image the list holds unsaved (Surface B, pre-flight ruling R15): core reads it from the list, so a file of that
    // name left from an earlier save is never read in its place.
    if (entry.unsaved && Object.hasOwn(entry.unsaved, t.source.file)) continue;
    const spare = t.place ? undefined : t.source.original;
    for (const file of [t.source.file, ...(spare !== undefined && /\.png$/i.test(spare) && inTextureFolder(spare) && !(entry.unsaved && Object.hasOwn(entry.unsaved, spare)) ? [spare] : [])]) {
      try {
        out.set(t.id, await files.read(join(folder, file), { maxBytes: MAX_SOURCE_BYTES }));
        break;
      } catch {
        // Gone or refused: the stored image stands in.
      }
    }
  }
  return out;
}

/**
 * The edits that redraw a picture, and which argument is their options (Surface A Task 3, pre-flight ruling F5; Surface B's
 * unwrap and packIslands, and Task 2's transformUV, stitchUVs, weldUVs, projectUV and atlasTextures, ruling R14; flipUVs,
 * alignUVs and snapUVsToTexel slide UVs over a fixed image and take no sources; marks, decals and trim sheets, whose picture may be on
 * no slot yet, so that core has only its file's name): the
 * Session fills those options' `sources` with surfaceSources before it builds the command, so core repacks from the
 * source images rather than the stored, already reduced ones.
 */
export const SURFACE_SOURCE_OPS: Readonly<Record<string, number>> = Object.freeze({
  applyTexture: 2, packPalette: 0, mergeSlots: 2, replaceTextureImage: 2, freeSlot: 1, unwrap: 1, packIslands: 1,
  transformUV: 1, stitchUVs: 1, weldUVs: 1, projectUV: 2, atlasTextures: 1, startStack: 1, setTrimSheet: 1,
  addMark: 0, setMark: 1, placeDecal: 2, mapToStrip: 3, mapToBest: 2,
});

/** The textures of the list an edit takes whole pictures from: the one startStack begins layers of, those setTrimSheet's strips copy. */
function picturesOf(e: { op: string; args: readonly unknown[] } | null | undefined): readonly unknown[] {
  if (e?.op === 'startStack') return [e.args[0]];
  const strips = e?.op === 'setTrimSheet' ? (e.args[1] as { strips?: unknown } | null | undefined)?.strips : undefined;
  return Array.isArray(strips) ? strips.map((x: { picture?: { texture?: unknown } | null } | null) => x?.picture?.texture) : [];
}

/**
 * The game's own textures among those that `edits` take whole pictures from (picturesOf), by texture id: core holds no copy
 * of their pictures, so the host gives Drydock's bundled one. One that can't be read is left out, and core refuses the edit.
 */
export function librarySources(edits: readonly { op: string; args: readonly unknown[] }[], design: Design, entry: SurfaceEntry): Map<string, Uint8Array> {
  const out = new Map<string, Uint8Array>();
  for (const of of edits.flatMap(picturesOf)) {
    const t = of === undefined ? undefined : entry.textures.find((x) => x.id === of);
    if (!t) continue;
    const id = 'library' in t.source ? t.source.library : 'slot' in t.source ? questions.slotLibrary(design, t.place?.slot ?? t.source.slot) : null;
    const png = id === null ? null : libraryTexturePng(id);
    if (png) out.set(t.id, png);
  }
  return out;
}

/** Whether any of `edits` redraws a picture and has no sources of its own. */
export const needsSources = (edits: readonly { op: string; args: readonly unknown[] }[]): boolean =>
  edits.some((e) => e && Object.hasOwn(SURFACE_SOURCE_OPS, e.op) && !(e.args[SURFACE_SOURCE_OPS[e.op]!] as { sources?: unknown } | undefined)?.sources);

/** `edits` with `sources` (by texture id) put in the options of each that redraws a picture and has none, as plain data. */
export function withSources<E extends { op: string; args: readonly unknown[] }>(edits: readonly E[], sources: ReadonlyMap<string, Uint8Array>): E[] {
  if (!sources.size) return [...edits];
  const plain = Object.fromEntries(sources);
  return edits.map((e) => {
    if (!e || !Object.hasOwn(SURFACE_SOURCE_OPS, e.op)) return e;
    const at = SURFACE_SOURCE_OPS[e.op]!;
    const opts = (e.args[at] ?? {}) as Record<string, unknown>;
    if (typeof opts !== 'object' || opts === null || opts.sources) return e;
    const args = [...e.args];
    while (args.length < at) args.push(undefined);
    args[at] = { ...opts, sources: plain };
    return { ...e, args };
  });
}

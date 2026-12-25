// SPDX-License-Identifier: MIT
// The paint layers of a save, in main (Surface C Task 5): which files the design's companion names as layers, what a
// save has to write or copy of them, and writing them. The page says what the layers hold; main checks every name, size
// and total again, as it takes nothing a received design brought on trust, and decides itself which files it may
// replace: those it read for this tab as layers the design's companion names and the page then loaded, and those it
// wrote. What may be replaced is the tools' one rule (tools/src/layer-files.ts). No Electron here, so it is tested in Node.
import { lstat, mkdir, readFile } from 'node:fs/promises';
import { basename, dirname, join, resolve } from 'node:path';
import {
  companionPathOf, FONT_MAX_BYTES, fontFileFor, fontNameOf, fontsMissingNote, fontsNamed, hashOf, readFonts, storeFonts, tryFont, type FontGiven, type FontNamed, type FontsStored,
  storeLayers, type LayerStored, type LayerWrite,
} from '@drydock-soh/tools';
import { TEXT } from '../shared/text';
import { writeFileAtomic } from './file-guard';
import { recoveryPathFor } from './recovery';
import { isPlainFolder, MAX_REFERENCE_BYTES } from './references';
import { pngProblem, TEXTURE_FOLDER, unsavedNameProblem } from './texture-files';

export type { LayerWrite } from '@drydock-soh/tools';

/** A loaded layer as the page lists it with a save: the hash its file had when last read or written, and its PNG when that file doesn't hold it. */
export interface LayerListed {
  file: string;
  sha256: string | null;
  png?: Uint8Array;
}

/** The page's list of layers, checked: an entry with a bad name, hash or picture is dropped, and a list that isn't one is none. However long it is, it is taken whole: a layer left out here would be in no file, and nobody would say so. */
export function layersListed(v: unknown): LayerListed[] {
  if (!Array.isArray(v)) return [];
  return v.flatMap((x: unknown): LayerListed[] => {
    if (x === null || typeof x !== 'object') return [];
    const { file, sha256, png } = x as Record<string, unknown>;
    if (typeof file !== 'string' || unsavedNameProblem(file) !== null) return [];
    if (sha256 !== null && !(typeof sha256 === 'string' && /^[0-9a-f]{64}$/.test(sha256))) return [];
    if (png !== undefined && !(png instanceof Uint8Array)) return [];
    return [{ file, sha256, ...(png ? { png } : {}) }];
  });
}

/** `o` with `f` run on every object in it, outermost first. */
function walk(o: unknown, f: (x: Record<string, unknown>) => Record<string, unknown>): unknown {
  if (Array.isArray(o)) return o.map((x) => walk(x, f));
  if (o === null || typeof o !== 'object') return o;
  return Object.fromEntries(Object.entries(f(o as Record<string, unknown>)).map(([k, x]) => [k, walk(x, f)]));
}

/** The layer files a companion's text names in its paint stacks, at any depth (a newer kind of layer may keep its own further in); names no file may have are left out. */
export function layerFilesOf(companionText: string | null): string[] {
  if (companionText === null) return [];
  const out = new Set<string>();
  try {
    const stacks = (JSON.parse(companionText) as { surface?: { stacks?: unknown } } | null)?.surface?.stacks;
    walk(stacks, (x) => {
      if (typeof x.file === 'string' && unsavedNameProblem(x.file) === null) out.add(x.file);
      return x;
    });
  } catch {
    // Text that can't be read, or is nested past what a companion may be, names none.
  }
  return [...out];
}

/** The hashes a companion's text records for the layer files it names, by file in lower case: what a file has to hold to be the design's own. */
export function layerHashesOf(companionText: string | null): Map<string, Set<string>> {
  const out = new Map<string, Set<string>>();
  if (companionText === null) return out;
  try {
    walk((JSON.parse(companionText) as { surface?: { stacks?: unknown } } | null)?.surface?.stacks, (x) => {
      if (typeof x.file === 'string' && typeof x.sha256 === 'string') {
        const file = x.file.toLowerCase();
        (out.get(file) ?? out.set(file, new Set()).get(file)!).add(x.sha256);
      }
      return x;
    });
  } catch {
    // Text that can't be read records none.
  }
  return out;
}

/** The bytes of a plain file of at most 64 MB, or null. */
async function plainFile(path: string): Promise<Uint8Array | null> {
  try {
    const s = await lstat(path);
    return s.isFile() && !s.isSymbolicLink() && s.size <= MAX_REFERENCE_BYTES ? new Uint8Array(await readFile(path)) : null;
  } catch {
    return null;
  }
}

/** Whether the plain file at `path` still holds the bytes of hash `sha256`; one that is there but can't be read now (a program has it open) is taken to. */
async function stillHolds(path: string, sha256: string | null): Promise<boolean> {
  const s = await lstat(path).catch(() => null);
  if (!s || !s.isFile() || s.isSymbolicLink() || s.size > MAX_REFERENCE_BYTES) return false;
  return readFile(path).then((b) => hashOf(b) === sha256, () => true);
}

/**
 * What a save beside `to` has to write of `layers`: those that come with a picture, and, in another folder than `from`
 * (where they are now; null for nowhere), every one, its file copied while that still holds what the design recorded.
 * `need`: the layers whose file is gone or holds something else, which the page has to send: one another program changed
 * would otherwise leave the design naming a file that no longer holds its layer.
 */
export async function layersToWrite(from: string | null, to: string, sameFolder: boolean, layers: readonly LayerListed[]): Promise<{ writes: LayerWrite[]; need: string[] }> {
  const writes: LayerWrite[] = [];
  const need: string[] = [];
  // Nothing is read through a textures folder that is a link.
  const readable = !sameFolder && from !== null && (await isPlainFolder(from, TEXTURE_FOLDER));
  for (const l of layers) {
    // Nothing in another folder is this design's yet: no hash, so no file there is replaced.
    if (l.png) writes.push({ file: l.file, png: l.png, sha256: sameFolder ? l.sha256 : null });
    else if (sameFolder) {
      if (!(await stillHolds(join(to, l.file), l.sha256))) need.push(l.file);
    } else {
      const bytes = !readable || l.sha256 === null ? null : await plainFile(join(from, l.file));
      if (bytes && hashOf(bytes) === l.sha256) writes.push({ file: l.file, png: bytes, sha256: null });
      else need.push(l.file);
    }
  }
  return { writes, need };
}

/** What writeLayerFiles did: each layer's file now and its hash, the notes, and the layers it couldn't write. */
export interface LayersWritten {
  written: Record<string, { file: string; sha256: string }>;
  notes: string[];
  failed: string[];
  /** The files that weren't there before. */
  created: readonly string[];
  /** The files left as they are because another program changed them. */
  outside: readonly string[];
  /** The design wasn't written after all: puts every file back as it was. */
  undo(): Promise<void>;
  /** The design names the layers now: the old bytes, kept until here, go. */
  done(): Promise<void>;
}

const noteOf = (l: LayerStored, theirs: ReadonlySet<string>): string[] => {
  const t = TEXT.surface.paint;
  if ('failed' in l) return [t.layerUnsaved(l.file, l.failed)];
  if (l.kept === 'notOurs' && theirs.has(l.file.toLowerCase())) return [t.layerKept.outside(l.file, l.to)];
  return l.kept === undefined ? [] : [t.layerKept[l.kept](l.file, l.to, l.reason ?? '')];
};

/**
 * Writes `layers` into the textures folder beside `designPath`, before the design that names them. `named`: the layer
 * files the companion being saved names; any other is refused. `ours`: the files this tab wrote since the design was opened,
 * or loaded as the ones it had on record then (lower case), the only ones that may be replaced; `made`, those of them it made where no file was. `taken`: other names the design and its undo
 * history use. `companions`: this design's own companion files beside the one it saves (its recovery copy's). `theirs`: the
 * files another program saved that the design took in (lower case). `wrote`: told of each file and the hash of its bytes, before it is replaced.
 */
export async function writeLayerFiles(
  designPath: string, layers: readonly LayerWrite[], named: readonly string[], ours: ReadonlySet<string>,
  o: { made?: ReadonlySet<string>; taken?: Iterable<string>; companions?: readonly string[]; maxTotal?: number; theirs?: ReadonlySet<string>; wrote?: (path: string, hash: string) => void } = {},
): Promise<LayersWritten> {
  const names = new Set(named);
  const refused: LayerStored[] = [];
  const good = layers.filter((l) => {
    const why = !names.has(l.file) ? "the design doesn't name it as a layer" : (unsavedNameProblem(l.file) ?? pngProblem(l.png));
    if (why !== null) refused.push({ file: l.file, failed: why });
    return why === null;
  });
  const r = await storeLayers(dirname(resolve(designPath)), good, {
    ours, ...(o.made ? { made: o.made } : {}), taken: new Set([...(o.taken ?? [])].map((f) => f.toLowerCase())),
    own: [companionPathOf(designPath), companionPathOf(recoveryPathFor(designPath)), ...(o.companions ?? [])],
    replace: (path, bytes, rename) => {
      o.wrote?.(path, hashOf(bytes));
      return writeFileAtomic(path, bytes, { rename });
    },
    ...(o.maxTotal === undefined ? {} : { maxTotal: o.maxTotal }),
  });
  const all = [...refused, ...r.layers];
  const theirs = o.theirs ?? new Set<string>();
  return {
    written: Object.fromEntries(all.flatMap((l) => ('to' in l ? [[l.file, { file: l.to, sha256: l.sha256 }]] : []))),
    notes: all.flatMap((l) => noteOf(l, theirs)),
    created: r.created,
    outside: all.flatMap((l) => ('kept' in l && (l.kept === 'changed' || (l.kept === 'notOurs' && theirs.has(l.file.toLowerCase()))) ? [l.file] : [])),
    failed: all.flatMap((l) => ('failed' in l ? [l.file] : [])),
    async undo() {
      const left = await r.undo();
      if (left.length) console.warn(`paint layers beside ${designPath} couldn't be put back: ${left.join('; ')}`);
    },
    done: () => r.done(),
  };
}

// ------------------------------------------------------------------ fonts

/** A font the user picked, for the page: how a recipe names it, and its bytes for the cores. */
export type PickedFont = { ok: true; file: string; sha256: string; bytes: Uint8Array } | { ok: false; reason: string };

/**
 * The fonts Drydock has kept, by hash, in a folder of its own on this PC (`<userData>/fonts`): those the user picked, and those
 * of prop libraries read. A design gets a font into its textures folder only with a save, so until then, and in a ship restored
 * after a crash, the font is here. With no folder they are kept for the session.
 */
export class FontKeep {
  private readonly held = new Map<string, Uint8Array>();
  constructor(private readonly dir: string | null) {}

  async put(sha256: string, bytes: Uint8Array): Promise<void> {
    this.held.set(sha256, bytes);
    if (this.dir === null) return;
    try {
      const path = join(this.dir, sha256);
      if (await plainFile(path).then((b) => b !== null && hashOf(b) === sha256)) return;
      await mkdir(this.dir, { recursive: true });
      await writeFileAtomic(path, bytes);
    } catch (e) {
      console.warn(`a font couldn't be kept in ${this.dir}: ${e instanceof Error ? e.message : String(e)}`);
    }
  }

  /** One read beside a design: known for the session, so that parts pasted into another design bring it there. */
  hold(f: FontGiven): void {
    this.held.set(f.sha256, f.bytes);
  }

  async get(sha256: string): Promise<Uint8Array | null> {
    const held = this.held.get(sha256);
    if (held || this.dir === null || !/^[0-9a-f]{64}$/.test(sha256)) return held ?? null;
    const bytes = await plainFile(join(this.dir, sha256));
    if (bytes === null || hashOf(bytes) !== sha256) return null;
    this.held.set(sha256, bytes);
    return bytes;
  }
}

/** The font file at `path`, kept, or why it can't be used. */
export async function takeFont(keep: FontKeep, path: string): Promise<PickedFont> {
  const name = basename(path);
  const t = TEXT.surface.fonts;
  let bytes: Uint8Array;
  try {
    if ((await lstat(path)).size > FONT_MAX_BYTES) return { ok: false, reason: t.tooBig(name) };
    bytes = new Uint8Array(await readFile(path));
  } catch (e) {
    return { ok: false, reason: t.unreadable(name, whyOf(e)) };
  }
  const got = tryFont(bytes);
  if ('why' in got) return { ok: false, reason: t.notAFont(name, got.why) };
  await keep.put(got.sha256, bytes);
  return { ok: true, file: fontFileFor(name), sha256: got.sha256, bytes };
}
const whyOf = (e: unknown): string => (e as { code?: string } | null)?.code ?? (e instanceof Error ? e.message : String(e));

/** The page's list of fonts, checked: only plain names in the textures folder with a hash. */
function fontsListed(v: unknown): FontNamed[] {
  if (!Array.isArray(v)) return [];
  return v.slice(0, 64).flatMap((x: unknown): FontNamed[] => {
    const { file, sha256 } = (x ?? {}) as Record<string, unknown>;
    return typeof file === 'string' && fontNameOf(file) !== null && typeof sha256 === 'string' && /^[0-9a-f]{64}$/.test(sha256) ? [{ file, sha256 }] : [];
  });
}

/** The bytes of a plain file directly in the textures folder of `folder`, never through a link. */
async function inTextures(folder: string, file: string): Promise<Uint8Array> {
  const bytes = (await isPlainFolder(folder, TEXTURE_FOLDER)) ? await plainFile(join(folder, file)) : null;
  if (bytes === null) throw new Error('no such file');
  return bytes;
}
export const inTexturesOf = (folder: string) => (file: string): Promise<Uint8Array> => inTextures(folder, file);

/** The fonts of `asked` that the design's textures folder holds, or that are kept here. */
export async function fontsFor(keep: FontKeep, folder: string | null, asked: unknown): Promise<FontGiven[]> {
  const fonts = fontsListed(asked);
  const got = folder === null ? [] : await readFonts(fonts, inTexturesOf(folder));
  got.forEach((f) => keep.hold(f));
  for (const sha256 of new Set(fonts.map((f) => f.sha256))) {
    if (got.some((g) => g.sha256 === sha256)) continue;
    const bytes = await keep.get(sha256);
    if (bytes) got.push({ sha256, bytes });
  }
  return got;
}

/** Puts the fonts a companion's text names beside the design at `designPath`, before it is written: from `from`, where its files are now, or from those kept here. */
export async function writeFonts(keep: FontKeep, from: string | null, designPath: string, companionText: string | null): Promise<FontsStored & { notes: string[] }> {
  const fonts = fontsNamed(companionText);
  const r = await storeFonts(dirname(resolve(designPath)), fonts, async (sha256) => (await fontsFor(keep, from, fonts.filter((f) => f.sha256 === sha256)))[0]?.bytes ?? null);
  return { ...r, notes: r.missing.length ? [fontsMissingNote(r.missing)] : [] };
}

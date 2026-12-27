// SPDX-License-Identifier: MIT
// The paint layers' PNGs on disk (Surface C Task 5): the one place Drydock replaces a file in a design's textures
// folder, used by the app's main process and, through FileAccess, by Claude's save_design. A received design can name any
// file there as a layer and give its hash, so a file is replaced only when all of this holds: it is a plain file, not a
// link, in a textures folder that is no link either, which lists it by that very name; the name has the form Drydock gives
// layer files; this session wrote it, or loaded it as the file the design had on record when it was opened; its bytes
// still hash to that; nothing else of this design, and no other design in the folder, names it. Anything else stays
// as it is and the layer goes into a new file. Every write goes to a temporary file that is then renamed or linked into
// place. The caller writes the design after the layers, so it can take them back: the old bytes are kept until `done`.
import { createHash } from 'node:crypto';
import { copyFile, link, lstat, mkdir, open, opendir, readdir, readFile, rename, rm } from 'node:fs/promises';
import { basename, dirname, join } from 'node:path';
import { companionPathOf, layerRecords, MAX_LAYER_FILES, pngSize, type LibraryInput } from '@drydock-soh/core/api';
import { giveOwnFont } from '@drydock-soh/core-rs';
import { blockAt } from './companion-inside';
import { deviceName, placeWhole } from './files';
import { inTextureFolder, TEXTURE_FOLDER } from './surface-sources';

/** A layer to write: its file from the design's folder, its PNG, and the hash the layer records for that file, or null. */
export interface LayerWrite {
  file: string;
  png: Uint8Array;
  sha256: string | null;
}

/** Why a layer went into a new file: its old one isn't as last read or written, is a link, isn't known to be Drydock's own, may be used by something else, or couldn't be replaced. */
export type LayerKept = 'changed' | 'link' | 'notOurs' | 'shared' | 'refused';

/** What became of one layer: where it is and its hash, with why it isn't in the file it had; or why it isn't written. */
export type LayerStored = { file: string; to: string; sha256: string; kept?: LayerKept; reason?: string } | { file: string; failed: string };

export interface LayersStored {
  layers: LayerStored[];
  /** The files that weren't there before: once the design is written, they are this session's to replace (StoreLayersOptions.made). */
  created: readonly string[];
  /** Puts the files back as they were (the design wasn't written after all): the files it couldn't. */
  undo(): Promise<string[]>;
  /** The design names the layers now: the old bytes go. */
  done(): Promise<void>;
}

export interface StoreLayersOptions {
  /** The files this session wrote since the design was opened, or loaded as layers with the hash the design recorded for them then; in lower case. */
  ours: ReadonlySet<string>;
  /**
   * Those of them this session made where no file was; in lower case. Another companion that may name anything doesn't
   * keep one of these from being replaced, only one that does name it: else each save would leave one more file.
   */
  made?: ReadonlySet<string>;
  /** Other files the design and its history name, which no layer may be given; in lower case. */
  taken?: ReadonlySet<string>;
  /** The design's own companions, by the path of the file each had (companionPathOf the design): another one naming a layer's file keeps it from being replaced. */
  own: readonly string[];
  /** Refuses a path the caller may not write (FileAccess.check). */
  check?(path: string): void;
  /** Writes a file whole, its last step the rename it is given; default replaceWhole. The app gives its own atomic write. */
  replace?(path: string, bytes: Uint8Array, rename: (from: string, to: string) => Promise<void>): Promise<void>;
  /** The most bytes one save writes; default 256 MB. The layers past it stay unsaved. */
  maxTotal?: number;
  /** The most bytes read of the other companion files in the folder; default 256 MB. One past it counts as naming every file. */
  maxCompanions?: number;
  /** The most time spent on those files, in ms; default 2 s. Those it doesn't reach count as naming every file. */
  checkMs?: number;
}

/** The largest layer: 2048 px a side and 24 MB of PNG, as every picture Drydock writes; and the most one save writes. */
export const LAYER_MAX_PX = 2048;
export const LAYER_MAX_BYTES = 24 * 1024 * 1024;
export const LAYERS_MAX_TOTAL = 256 * 1024 * 1024;
const MAX_NUMBERED = 999;
/** The most read of the other companions in the folder to see whether one names a layer's file: each, and all together. A small one counts as a disk block, so their number is held too. */
const MAX_COMPANION_BYTES = 64 * 1024 * 1024;
const MAX_COMPANIONS_TOTAL = 256 * 1024 * 1024;
const COMPANION_COUNTS_AS = 4096;
/**
 * The largest companion that is parsed (a second or so for one made to be slow, where 64 MB took 16), how much of a
 * larger one is looked through at a time, and the time the whole look may take.
 */
const MAX_PARSED_BYTES = 4 * 1024 * 1024;
const LOOK_BYTES = 1024 * 1024;
const CHECK_MS = 2000;
/**
 * The names Drydock gives layer files, exactly: '<texture>-layer-<n>.png' (core's newLayerFile: at most 80 characters of
 * the texture's name, one more before a device's), with ' 2' to ' 999' after it where that name was in use.
 */
const LAYER_STEM = /^([^\s.].{0,80}-layer-[1-9]\d*)(?: (?:[2-9]|[1-9]\d{1,2}))*$/u;

export const hashOf = (b: Uint8Array): string => createHash('sha256').update(b).digest('hex');
const codeOf = (e: unknown): string => String((e as { code?: unknown } | null)?.code ?? '');
const whyOf = (e: unknown): string => codeOf(e) || (e instanceof Error ? e.message : String(e));
const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));
/** Windows refuses a rename over a file a virus scanner or an indexer has open for a moment. */
const BUSY = new Set(['EPERM', 'EACCES', 'EBUSY']);
const RETRIES_MS = [25, 50, 100, 200, 400];

/** Thrown from inside a replacement whose file turned out to have changed: nothing was replaced. */
class ChangedMeanwhile extends Error {}

async function renamed(from: string, to: string, by: (from: string, to: string) => Promise<void> = rename): Promise<void> {
  for (const wait of RETRIES_MS) {
    try {
      return await by(from, to);
    } catch (e) {
      if (e instanceof ChangedMeanwhile || process.platform !== 'win32' || !BUSY.has(codeOf(e))) throw e;
      await sleep(wait);
    }
  }
  await by(from, to);
}

let temps = 0;
/** A temporary name beside `path`, of the form the app sweeps up when one is left behind (references.ts). */
const tempBeside = (path: string): string => join(dirname(path), `.${basename(path)}.${process.pid}-${Date.now()}${temps++ % 1000}.part`);

/** Writes `bytes` at `path` whole: to a temporary file in its folder, flushed, then renamed over it. The old file stays when any step fails. */
export async function replaceWhole(path: string, bytes: Uint8Array, by?: (from: string, to: string) => Promise<void>): Promise<void> {
  const temp = tempBeside(path);
  try {
    const f = await open(temp, 'wx');
    try {
      await f.writeFile(bytes);
      await f.sync();
    } finally {
      await f.close();
    }
    await renamed(temp, path, by);
  } catch (e) {
    await rm(temp, { force: true }).catch(() => undefined);
    throw e;
  }
}

/** A layer file's name without its folder and ending. */
const stemOf = (file: string): string => file.slice(TEXTURE_FOLDER.length + 1, -4);

/** Why `l` can't be written as a layer, or null: a plain PNG name directly in the textures folder, and a picture of a size Drydock writes. */
export function layerProblem(l: LayerWrite): string | null {
  const stem = /^textures\/([^/\\:<>"|?*\u0000-\u001f]+)\.png$/.exec(l.file)?.[1]; // eslint-disable-line no-control-regex
  if (stem === undefined || !inTextureFolder(l.file) || /^[.\s]|[.\s]$/.test(stem) || deviceName(stem)) return "its name isn't a plain PNG name in the textures folder";
  if (l.png.length > LAYER_MAX_BYTES) return 'it is larger than 24 MB';
  try {
    const [w, h] = pngSize(l.png);
    if (w < 1 || h < 1 || w > LAYER_MAX_PX || h > LAYER_MAX_PX) return `it is ${w} x ${h} px, past the ${LAYER_MAX_PX} px a side Drydock writes`;
  } catch {
    return "it isn't a PNG";
  }
  return null;
}

/** What the other companions name: those of the wanted files, and whether one of them may name anything. */
interface Named {
  files: Set<string>;
  any: boolean;
}

/** Looks through companions' text for `wanted` (lower case, all of them in the textures folder) as plain text, until `until`. */
class Look {
  private readonly lengths: number[];
  /** The most characters a name takes: what of a piece goes before the next, so a name or an escape across two is seen. */
  readonly longest: number;
  constructor(private readonly wanted: ReadonlySet<string>, private readonly until: number) {
    this.lengths = [...new Set([...wanted].map((f) => f.length))];
    this.longest = Math.max(0, ...this.lengths);
  }
  get late(): boolean {
    return performance.now() >= this.until;
  }
  /** Adds to `to` the names `text` holds, and `any` when it has an escape that could spell one (\u0048, \/) or the time is up. */
  at(text: string, to: Named): void {
    if (/\\[u/]/i.test(text)) to.any = true;
    const all = text.toLowerCase(), folder = `${TEXTURE_FOLDER}/`;
    let n = 0;
    for (let i = all.indexOf(folder); i >= 0; i = all.indexOf(folder, i + folder.length)) {
      for (const l of this.lengths) {
        const f = all.slice(i, i + l);
        if (this.wanted.has(f)) to.files.add(f);
      }
      if (++n % 1024 === 0 && this.late) {
        to.any = true;
        return;
      }
    }
  }
}

/** Those of `wanted` (lower case) the texture list in a companion's text names, as a layer, a source or anything else; null for text that can't be parsed. */
function namesIn(text: string, wanted: ReadonlySet<string>): Set<string> | null {
  const out = new Set<string>();
  const see = (v: string): void => void (wanted.has(v.toLowerCase()) && out.add(v.toLowerCase()));
  let surface: unknown;
  try {
    surface = (JSON.parse(text) as { surface?: unknown } | null)?.surface;
  } catch {
    return null;
  }
  // A list of its own, not calls: the file may be nested deeper than calls go. A layer's or a texture's name is no file.
  const todo: unknown[] = [surface];
  while (todo.length) {
    const v = todo.pop();
    if (Array.isArray(v)) for (const x of v) typeof x === 'string' ? see(x) : todo.push(x);
    else if (v !== null && typeof v === 'object') for (const [k, x] of Object.entries(v)) {
      see(k);
      if (typeof x !== 'string') todo.push(x);
      else if (k !== 'name') see(x);
    }
  }
  return out;
}

/** What a companion's text names of what `look` looks for: companionNames' rule, for a text that is there whole. */
function textNames(text: string, look: Look, wanted: ReadonlySet<string>): Named {
  const out: Named = { files: new Set(), any: false };
  look.at(text, out);
  if (look.late || (!out.any && !out.files.size) || text.length > MAX_PARSED_BYTES) return out;
  const files = namesIn(text, wanted);
  // Damaged: what its plain text holds, and with escapes in it, it may name anything.
  return files === null ? out : { files, any: false };
}

/**
 * What one companion file names of what `look` looks for. Its text is looked through first, and parsed only when it holds
 * a wanted name or an escape, as parsing can take seconds on text made for it. One too large to parse counts as naming
 * what its text holds, and as one that may name anything when there is an escape in it.
 */
async function companionNames(path: string, size: number, look: Look, wanted: ReadonlySet<string>): Promise<Named> {
  if (size <= MAX_PARSED_BYTES) return textNames(await readFile(path, 'utf8'), look, wanted);
  const out: Named = { files: new Set(), any: false };
  const f = await open(path, 'r');
  try {
    const piece = new Uint8Array(LOOK_BYTES), decoder = new TextDecoder();
    let tail = '', read = 0;
    for (;;) {
      const { bytesRead } = await f.read(piece, 0, LOOK_BYTES, null);
      read += bytesRead;
      const text = tail + decoder.decode(piece.subarray(0, bytesRead), { stream: bytesRead > 0 });
      look.at(text, out);
      if (bytesRead === 0) return out;
      if (look.late || read > MAX_COMPANION_BYTES) return { ...out, any: true };
      tail = text.slice(-look.longest);
    }
  } finally {
    await f.close();
  }
}

/**
 * Which of `wanted` the companions in `dir` other than `own` name: those inside the designs there, and the files of ships
 * last saved before Drydock kept them inside. `any`: one of them may name anything, as it can't
 * be read, is no plain file (a link is never followed), is too large, or comes past the total or the time; the rest are
 * looked at all the same while there is room. One file, or a piece of one, is held at a time.
 */
async function othersName(dir: string, own: readonly string[], wanted: ReadonlySet<string>, most: number, ms: number): Promise<Named> {
  const mine = new Set(own.map((p) => basename(p).toLowerCase()));
  const out: Named = { files: new Set(), any: false };
  const look = new Look(wanted, performance.now() + ms);
  let total = 0;
  for await (const { name } of await opendir(dir, { bufferSize: 256 })) {
    if (look.late) return { ...out, any: true };
    const design = /\.soh$/i.test(name);
    if (!design && !/\.drydock\.json$/i.test(name)) continue;
    // A design's companion goes by the name its file had, whichever of the two it is in.
    if (mine.has((design ? companionPathOf(name) : name).toLowerCase())) continue;
    try {
      const path = join(dir, name);
      const s = await lstat(path);
      if (s.isDirectory()) continue;
      if (design && s.isFile()) {
        const block = await blockAt(path, Math.min(MAX_COMPANION_BYTES, most - total));
        if (block.is === 'none') continue;
        total += Math.max(Math.min(block.bytes, most - total), COMPANION_COUNTS_AS);
        const named: Named = block.text === null ? { files: new Set(), any: true } : textNames(block.text, look, wanted);
        for (const f of named.files) out.files.add(f);
        out.any ||= named.any;
        continue;
      }
      const counts = Math.max(s.size, COMPANION_COUNTS_AS);
      if (!s.isFile() || s.size > MAX_COMPANION_BYTES || total + counts > most) {
        out.any = true;
        continue;
      }
      total += counts;
      const named = await companionNames(path, s.size, look, wanted);
      for (const f of named.files) out.files.add(f);
      out.any ||= named.any;
    } catch {
      out.any = true;
    }
  }
  return out;
}

/** Stores `layers` in the textures folder of `dir`, the design's folder, by the rule above, one after another; a layer that can't be written is said and the rest go on. */
export async function storeLayers(dir: string, layers: readonly LayerWrite[], o: StoreLayersOptions): Promise<LayersStored> {
  const folder = join(dir, TEXTURE_FOLDER);
  const out: LayerStored[] = [];
  const undos: (() => Promise<void>)[] = [];
  const backups: string[] = [];
  const replace = o.replace ?? replaceWhole;
  /** Names given to a layer in this save, or held by another layer of it. */
  const taken = new Set([...(o.taken ?? []), ...layers.map((l) => l.file.toLowerCase())]);
  const wanted = new Set(layers.map((l) => l.file.toLowerCase()));
  const created: string[] = [];
  let others: Named | null = null;
  const shared = async (file: string): Promise<boolean> => {
    others ??= await othersName(dir, o.own, wanted, o.maxCompanions ?? MAX_COMPANIONS_TOTAL, o.checkMs ?? CHECK_MS);
    return others.files.has(file.toLowerCase()) || (others.any && !o.made?.has(file.toLowerCase()));
  };
  /** The textures folder's own list, by which a short 8.3 name, or letters only the disk takes for the same, isn't the file it leads to. */
  let listed: Set<string> | null = null;
  const inList = async (file: string): Promise<boolean> => {
    listed ??= new Set((await readdir(folder)).map((f) => f.toLowerCase()));
    return listed.has(basename(file).toLowerCase());
  };

  /** Replaces the layer's own file, or answers why it has to stay. */
  const inPlace = async (l: LayerWrite, path: string): Promise<LayerStored | { kept: LayerKept; reason?: string } | 'free'> => {
    let s;
    try {
      s = await lstat(path);
    } catch (e) {
      if (codeOf(e) === 'ENOENT') return 'free';
      return { kept: 'refused', reason: whyOf(e) };
    }
    if (!s.isFile() || s.isSymbolicLink()) return { kept: 'link' };
    if (o.taken?.has(l.file.toLowerCase())) return { kept: 'shared' };
    if (l.sha256 === null || !o.ours.has(l.file.toLowerCase()) || !LAYER_STEM.test(stemOf(l.file)) || !(await inList(l.file))) return { kept: 'notOurs' };
    const now = s.size > LAYER_MAX_BYTES * 3 ? null : hashOf(await readFile(path));
    if (now !== l.sha256) return { kept: 'changed' };
    if (await shared(l.file)) return { kept: 'shared' };
    const sha256 = hashOf(l.png);
    if (sha256 === now) return { file: l.file, to: l.file, sha256 };
    const backup = tempBeside(path);
    try {
      await replace(path, l.png, async (from, to) => {
        // Right before the rename: still the plain file with those bytes, which a second name then keeps.
        const t = await lstat(to);
        if (!t.isFile() || t.isSymbolicLink() || hashOf(await readFile(to)) !== l.sha256) throw new ChangedMeanwhile();
        await rm(backup, { force: true });
        try {
          await link(to, backup);
        } catch {
          await copyFile(to, backup);
        }
        await rename(from, to);
      });
    } catch (e) {
      await rm(backup, { force: true }).catch(() => undefined);
      return e instanceof ChangedMeanwhile ? { kept: 'changed' } : { kept: 'refused', reason: whyOf(e) };
    }
    backups.push(backup);
    undos.push(() => renamed(backup, path));
    return { file: l.file, to: l.file, sha256 };
  };

  /**
   * Writes the layer into a file that isn't there yet: its own name when that is free, else the next number. A layer
   * whose name isn't of Drydock's form gets one that is, so the next save can replace it.
   */
  const asNew = async (l: LayerWrite): Promise<{ to: string; sha256: string }> => {
    const stem = stemOf(l.file);
    const form = LAYER_STEM.exec(stem)?.[1];
    const base = form ?? `${Array.from(stem).slice(0, 80).join('')}-layer-`;
    for (let n = 1; n <= MAX_NUMBERED; n++) {
      const own = form !== undefined && n === 1;
      const to = own ? l.file : `${TEXTURE_FOLDER}/${base}${form === undefined ? '' : ' '}${n}.png`;
      if (own ? o.taken?.has(to.toLowerCase()) : taken.has(to.toLowerCase())) continue;
      const path = join(dir, to);
      o.check?.(path);
      // Looked for before anything is written: a name in use costs no file of the layer's size.
      if (await lstat(path).then(() => true, (e: unknown) => codeOf(e) !== 'ENOENT' && codeOf(e) !== 'ENAMETOOLONG')) continue;
      if (!(await placeWhole(path, l.png))) continue;
      taken.add(to.toLowerCase());
      undos.push(() => rm(path, { force: true }));
      created.push(to);
      return { to, sha256: hashOf(l.png) };
    }
    throw new Error(`${MAX_NUMBERED} files named like ${base}.png are there already`);
  };

  let total = 0;
  const most = o.maxTotal ?? LAYERS_MAX_TOTAL;
  for (const l of [...layers].sort((a, b) => (a.file < b.file ? -1 : 1))) {
    try {
      const why = layerProblem(l);
      if (why) throw new Error(why);
      if (total + l.png.length > most) throw new Error(`one save writes ${Math.round(most / 1024 / 1024)} MB of layers at most; save again for the rest`);
      const path = join(dir, l.file);
      o.check?.(path);
      await mkdir(folder, { recursive: true });
      const f = await lstat(folder);
      if (f.isSymbolicLink() || !f.isDirectory()) throw new Error('the textures folder is a link');
      total += l.png.length;
      const r = await inPlace(l, path);
      if (r !== 'free' && 'sha256' in r) {
        out.push(r);
        continue;
      }
      const stored = await asNew(l);
      // A layer never saved that finds its name in use, and one whose file is gone, lose nothing: no reason to give.
      out.push({ file: l.file, ...stored, ...(r === 'free' || l.sha256 === null ? {} : { kept: (r as { kept: LayerKept }).kept, ...((r as { reason?: string }).reason ? { reason: (r as { reason: string }).reason } : {}) }) });
    } catch (e) {
      out.push({ file: l.file, failed: whyOf(e) });
    }
  }
  return {
    layers: out,
    created,
    async undo() {
      const left: string[] = [];
      for (const u of undos.reverse()) {
        try {
          await u();
        } catch (e) {
          left.push(whyOf(e));
        }
      }
      return left;
    },
    async done() {
      for (const b of backups) await rm(b, { force: true }).catch(() => undefined);
    },
  };
}

// ------------------------------------------------------------------ fonts

// A font goes with a design as its layers do: a file in the textures folder, named by a text's recipe or a screen style, with
// its hash. It is known by that hash alone. A file there with other bytes isn't the font, so nothing is ever drawn with it,
// and no file is ever replaced by a font: one whose name is taken goes in under the next number.

/** A font file as a design names it: from the design's folder, and the SHA-256 of its bytes. */
export interface FontNamed {
  readonly file: string;
  readonly sha256: string;
}
/** A font's bytes under their hash, as each copy of the core is given them. */
export interface FontGiven {
  readonly sha256: string;
  readonly bytes: Uint8Array;
}

/** The largest font the core takes (rust texture/fonts.rs MAX_FONT_BYTES), and the most fonts read for one design. */
export const FONT_MAX_BYTES = 8 * 1024 * 1024;
const MAX_FONTS = 64;

/** The name of font file `file` without its folder, when it is a plain .ttf or .otf name directly in the textures folder. */
export function fontNameOf(file: string): string | null {
  const m = /^textures\/([^/\\:<>"|?*\u0000-\u001f]+)\.(?:ttf|otf)$/i.exec(file); // eslint-disable-line no-control-regex
  return !m || !inTextureFolder(file) || /^[.\s]|[.\s]$/.test(m[1]!) || deviceName(m[1]!) ? null : file.slice(TEXTURE_FOLDER.length + 1);
}

/** The name font `name` (a file's own, from anywhere) gets in a textures folder. */
export function fontFileFor(name: string): string {
  const end = /\.otf$/i.test(name) ? '.otf' : '.ttf';
  const stem = Array.from(name.replace(/\.[^.]*$/, '').replace(/[/\\:<>"|?*\u0000-\u001f]/g, '_').replace(/^[.\s]+/, '')).slice(0, 80).join('').replace(/[.\s]+$/, ''); // eslint-disable-line no-control-regex
  return `${TEXTURE_FOLDER}/${stem === '' ? 'Font' : deviceName(stem) ? `_${stem}` : stem}${end}`;
}

/** The fonts a companion's text names, in its texture list's layers and screen styles, each once; one with a name no font may have is left out. */
export function fontsNamed(companionText: string | null): FontNamed[] {
  const out = new Map<string, FontNamed>();
  let surface: { stacks?: unknown; screenStyles?: unknown } | undefined;
  try {
    surface = companionText === null ? undefined : (JSON.parse(companionText) as { surface?: { stacks?: unknown; screenStyles?: unknown } } | null)?.surface;
  } catch {
    return [];
  }
  const todo: unknown[] = [surface?.stacks, surface?.screenStyles];
  while (todo.length) {
    const v = todo.pop();
    if (v === null || typeof v !== 'object') continue;
    const { file, sha256 } = v as { file?: unknown; sha256?: unknown };
    if (typeof file === 'string' && typeof sha256 === 'string' && /^[0-9a-f]{64}$/.test(sha256) && fontNameOf(file) !== null) out.set(`${sha256} ${file}`, { file, sha256 });
    todo.push(...Object.values(v));
  }
  return [...out.values()];
}

/** Those of `fonts` that `read` (given a file from the design's folder) finds with the very bytes they are named by. The rest aren't there. */
export async function readFonts(fonts: readonly FontNamed[], read: (file: string) => Promise<Uint8Array>): Promise<FontGiven[]> {
  const out = new Map<string, FontGiven>();
  for (const { file, sha256 } of fonts.slice(0, MAX_FONTS)) {
    if (out.has(sha256) || fontNameOf(file) === null) continue;
    const bytes = await read(file).catch(() => null);
    if (bytes !== null && bytes.length <= FONT_MAX_BYTES && hashOf(bytes) === sha256) out.set(sha256, { sha256, bytes });
  }
  return [...out.values()];
}

/** Gives this copy of the core a font. Throws the core's words for one it can't use. */
export function giveFont({ sha256, bytes }: FontGiven): void {
  giveOwnFont({ sha256, bytes });
}

/** Whether the core takes `bytes` as a font, which it then has: its hash, or why not. */
export function tryFont(bytes: Uint8Array): { sha256: string } | { why: string } {
  const sha256 = hashOf(bytes);
  try {
    giveFont({ sha256, bytes });
    return { sha256 };
  } catch (e) {
    return { why: e instanceof Error ? e.message : String(e) };
  }
}

/** What storing a design's fonts came to: where each is now by the file it was named by (only those that moved), those that are nowhere, and the way back. */
export interface FontsStored {
  readonly renamed: Record<string, { file: string; sha256: string }>;
  readonly missing: readonly FontNamed[];
  undo(): Promise<void>;
}

/** How storeFonts looks at a file and makes one: on the disk itself, or through a host's file access. */
export interface FontFiles {
  /** The hash of the plain file at `path`; null when there is none, and '' for anything else that has the name. */
  hashAt(path: string): Promise<string | null>;
  /** Writes a file that isn't there; false when one is. */
  place(path: string, bytes: Uint8Array): Promise<boolean>;
}

const onDisk: FontFiles = {
  hashAt,
  async place(path, bytes) {
    const folder = dirname(path);
    await mkdir(folder, { recursive: true });
    // Nothing is written through a textures folder that is a link.
    const s = await lstat(folder);
    if (s.isSymbolicLink() || !s.isDirectory()) throw new Error('the textures folder is a link');
    return placeWhole(path, bytes);
  },
};

async function hashAt(path: string): Promise<string | null> {
  try {
    const s = await lstat(path);
    return !s.isFile() || s.isSymbolicLink() || s.size > FONT_MAX_BYTES ? '' : hashOf(await readFile(path));
  } catch (e) {
    return codeOf(e) === 'ENOENT' ? null : '';
  }
}

/**
 * Sees to it that each of `fonts` lies in the textures folder of `dir`, before a design that names them is written there. A file with
 * those bytes stays as it is; a font that isn't there is written from `bytesOf` (by its hash), under the next free number when another
 * file has its name.
 */
export async function storeFonts(dir: string, fonts: readonly FontNamed[], bytesOf: (sha256: string) => Promise<Uint8Array | null>, files: FontFiles = onDisk): Promise<FontsStored> {
  const renamed: Record<string, { file: string; sha256: string }> = {};
  const missing: FontNamed[] = [];
  const made: string[] = [];
  const store = async (f: FontNamed): Promise<boolean> => {
    const name = fontNameOf(f.file);
    if (name === null) return false;
    const [stem, end] = [name.slice(0, -4), name.slice(-4)];
    let bytes: Uint8Array | null | undefined;
    for (let n = 1; n <= MAX_NUMBERED; n++) {
      const file = n === 1 ? f.file : `${TEXTURE_FOLDER}/${stem} ${n}${end}`;
      const path = join(dir, file);
      let there = await files.hashAt(path);
      if (there === null) {
        bytes ??= await bytesOf(f.sha256);
        if (bytes === null || bytes.length > FONT_MAX_BYTES || hashOf(bytes) !== f.sha256) return false;
        if (await files.place(path, bytes)) {
          made.push(path);
          there = f.sha256;
        }
      }
      if (there !== f.sha256) continue;
      if (file !== f.file) renamed[f.file] = { file, sha256: f.sha256 };
      return true;
    }
    return false;
  };
  for (const f of fonts) if (!(await store(f).catch(() => false))) missing.push(f);
  return {
    renamed, missing,
    async undo() {
      for (const path of made) await rm(path, { force: true }).catch(() => undefined);
    },
  };
}

/** What the user reads of fonts that aren't there, and Claude by the full path in the design's `folder`. A draft for the owner's text pass. */
export const fontsMissingNote = (fonts: readonly FontNamed[], folder: string | null = null): string => {
  const names = [...new Set(fonts.map((f) => (folder === null ? f.file : join(folder, f.file))))];
  const one = names.length === 1;
  return `The font ${one ? 'file' : 'files'} ${names.join(', ')} ${one ? "isn't" : "aren't"} in the textures folder, or ${one ? 'holds' : 'hold'} other bytes than the design was made with. The sheets with that lettering stay as they are and their text can't be changed until you put ${one ? 'the file' : 'the files'} back and open the design again.`;
};

// ------------------------------------------------------------------ a prop library's files

/** The most bytes read of one library's layer files; its sheets with layers past that come as pictures. */
export const LIBRARY_LAYERS_MAX = 64 * 1024 * 1024;

/**
 * What a prop library keeps beside itself of its sheets: its layers' pictures by file, and its fonts. `read` gets a file from the
 * library's own folder, always one directly in its textures folder. Nothing a library names is ever written.
 */
export async function libraryFiles(companion: LibraryInput['companion'], text: string | null, read: (file: string) => Promise<Uint8Array>): Promise<{ layers: Record<string, Uint8Array>; fonts: FontGiven[] }> {
  const layers: Record<string, Uint8Array> = {};
  let room = LIBRARY_LAYERS_MAX;
  for (const { file } of layerRecords(companion).slice(0, MAX_LAYER_FILES)) {
    if (!inTextureFolder(file)) continue;
    const bytes = await read(file).catch(() => null);
    if (bytes === null || bytes.length > room) continue;
    room -= bytes.length;
    layers[file] = bytes;
  }
  return { layers, fonts: await readFonts(fontsNamed(text), read) };
}

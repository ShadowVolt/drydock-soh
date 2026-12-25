// SPDX-License-Identifier: MIT
// The texture list's source images on disk (design 2026-12-14 §6.4): kept unchanged in the `textures` folder beside
// the design (the project folder's for a design never saved), as reference pictures are kept in `references`
// (references.ts, whose rules this follows: plain names, never written over, a numbered name for other bytes). A
// source that isn't a PNG is kept as it came, with a lossless PNG of its pixels beside it, since core decodes PNG only.
// Save As copies the files the companion's texture list names. No Electron here, so it is tested in Node.
import { lstat, readFile, rm } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { crc32, deflateSync } from 'node:zlib';
import { TEXT } from '../shared/text';
import { samePath } from './grants';
import { isPlainFolder, MAX_REFERENCE_BYTES, plainName, storeReference, storeReferenceFile } from './references';

/** The folder the source images go in, beside the design. */
export const TEXTURE_FOLDER = 'textures';

/** The first eight bytes of every PNG file. */
const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const isPng = (b: Uint8Array): boolean => b.length >= PNG_SIGNATURE.length && PNG_SIGNATURE.every((x, i) => b[i] === x);

/** A lossless 8-bit RGBA PNG of `px` (`w` x `h`, four bytes a pixel, rows top first). */
export function rgbaPng(w: number, h: number, px: Uint8Array): Uint8Array {
  if (!Number.isInteger(w) || !Number.isInteger(h) || w < 1 || h < 1 || px.length !== w * h * 4) throw new Error(TEXT.surface.badCall);
  const chunk = (type: string, data: Uint8Array): Buffer => {
    const head = Buffer.alloc(8);
    head.writeUInt32BE(data.length, 0);
    head.write(type, 4, 'latin1');
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), data])) >>> 0, 0);
    return Buffer.concat([head, data, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8; // bits a channel
  ihdr[9] = 6; // RGBA
  const rows = Buffer.alloc((w * 4 + 1) * h);
  for (let y = 0; y < h; y++) {
    rows[y * (w * 4 + 1)] = 0; // no filter
    rows.set(px.subarray(y * w * 4, (y + 1) * w * 4), y * (w * 4 + 1) + 1);
  }
  return new Uint8Array(Buffer.concat([Buffer.from(PNG_SIGNATURE), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(rows)), chunk('IEND', new Uint8Array(0))]));
}

/** The folder a design's textures belong to: the design's folder; for an unsaved design the project folder; null with neither. */
export function textureFolderOf(designPath: string | null, projectDir: string | null): string | null {
  if (designPath !== null) return dirname(resolve(designPath));
  return projectDir === null ? null : resolve(projectDir);
}

/**
 * Copies `bytes` named `name` into the textures folder (beside the design, else the project folder's), unchanged, under
 * its plain name (a name that climbs out, '../x.png', lands as 'x.png'), or a numbered one when another file of that
 * name has other bytes. A source that isn't a PNG is kept as it came (`original`) with a lossless PNG of `rgba` beside
 * it under the same name ending .png (`file`). Refuses with TEXT.surface.needsFolder when there is neither folder, and
 * a non-PNG that comes without its pixels. Answers the paths from the design's folder ('textures/plates.png'), and
 * `created`, the files it wrote new (a file reused for the same bytes isn't one): what PlacedTextures may take
 * back when the edit that was to use them is refused. `avoid`: the paint layers' files, whose names no picture takes, not
 * even one with the same bytes: two on one file would lock the layers when the design is opened again.
 */
export async function placeTexture(
  designPath: string | null, projectDir: string | null, name: string, bytes: Uint8Array, rgba?: { w: number; h: number; px: Uint8Array }, avoid: readonly string[] = [],
): Promise<{ file: string; original?: string; created: string[] }> {
  const folder = textureFolderOf(designPath, projectDir);
  if (folder === null) throw new Error(TEXT.surface.needsFolder);
  const plain = plainName(name);
  const layers = new Set(avoid.map((f) => f.toLowerCase()));
  const skip = (file: string): boolean => layers.has(file.toLowerCase());
  const made = (r: { file: string; created: boolean }): string[] => (r.created ? [r.file] : []);
  if (isPng(bytes)) {
    const r = await storeReferenceFile(folder, /\.png$/i.test(plain) ? plain : `${plain}.png`, bytes, TEXTURE_FOLDER, skip);
    return { file: r.file, created: made(r) };
  }
  if (!rgba) throw new Error(TEXT.surface.notPng(plain));
  const png = rgbaPng(rgba.w, rgba.h, rgba.px);
  const original = await storeReferenceFile(folder, plain, bytes, TEXTURE_FOLDER, skip);
  const stem = (original.file.split('/').pop() ?? plain).replace(/\.[^.]*$/, '');
  const file = await storeReferenceFile(folder, `${stem}.png`, png, TEXTURE_FOLDER, skip);
  return { file: file.file, original: original.file, created: [...made(original), ...made(file)] };
}

/**
 * The texture files placeTexture wrote new for each tab and no edit has used yet: what unplaceTexture may take back when
 * the edit that was to use them is refused, so a refusal leaves no file behind, and nothing else. Kept by full path, with
 * each tab's folder: an accepted edit (kept) takes its files off, as does any tab placing the same file again (it reused
 * it, so the file is that tab's list's too); a tab whose folder changed (Save As elsewhere, another design opened)
 * starts afresh, and a closed tab's list goes (forget). A file the current texture list names is never on a list: it
 * came off when its edit was accepted.
 */
export class PlacedTextures {
  private readonly byTab = new Map<unknown, { folder: string; files: Set<string> }>();

  /** The tab's list for the folder its design uses now, started afresh when that folder changed. */
  private listOf(tab: unknown, w: { designPath: string | null; projectRoot: string | null }): { folder: string; files: Set<string> } | null {
    const folder = textureFolderOf(w.designPath, w.projectRoot);
    if (folder === null) {
      this.byTab.delete(tab);
      return null;
    }
    let l = this.byTab.get(tab);
    if (!l || !samePath(l.folder, folder)) this.byTab.set(tab, (l = { folder, files: new Set() }));
    return l;
  }

  /** placeTexture's answer for tab `tab`: its file and original are no tab's to take back now; what it wrote new is this tab's. */
  placed(tab: unknown, w: { designPath: string | null; projectRoot: string | null }, r: { file: string; original?: string; created: readonly string[] }): void {
    const l = this.listOf(tab, w);
    if (!l) return;
    for (const f of [r.file, ...(r.original !== undefined ? [r.original] : [])]) {
      const full = resolve(l.folder, f);
      for (const other of this.byTab.values()) for (const x of [...other.files]) if (samePath(x, full)) other.files.delete(x);
    }
    for (const f of r.created) if (inTextures(f)) l.files.add(resolve(l.folder, f));
  }

  /** The edit that used `files` was accepted: they are the texture list's now, never taken back. */
  kept(tab: unknown, w: { designPath: string | null; projectRoot: string | null }, files: unknown): void {
    const l = this.listOf(tab, w);
    if (!l || !Array.isArray(files)) return;
    for (const f of files) if (typeof f === 'string' && inTextures(f)) l.files.delete(resolve(l.folder, f));
  }

  /** The tab closed: its list goes. */
  forget(tab: unknown): void {
    this.byTab.delete(tab);
  }

  /** Removes those of `files` on the tab's list (each taken off it); anything else the page names is left alone. */
  async remove(tab: unknown, w: { designPath: string | null; projectRoot: string | null }, files: unknown): Promise<string[]> {
    const gone: string[] = [];
    const l = this.listOf(tab, w);
    if (!l || !Array.isArray(files)) return gone;
    for (const f of files) {
      if (typeof f !== 'string' || !inTextures(f)) continue;
      const full = resolve(l.folder, f);
      if (!l.files.delete(full)) continue;
      try {
        await rm(full, { force: true });
        gone.push(f);
      } catch {
        // Left as it is: a stray file, never a wrong one.
      }
    }
    return gone;
  }
}

/** Whether `file` names a file directly in the textures folder: 'textures/<name>', no '..', backslash or drive. */
export const inTextures = (file: string): boolean => {
  const parts = file.split('/');
  const n = parts[1] ?? '';
  return parts.length === 2 && parts[0] === TEXTURE_FOLDER && n !== '' && n !== '.' && n !== '..' && !/[\\:]/.test(n);
};

/** The files a companion's text names in its texture list (`surface.textures[].source.file` and `.original`); none for text that can't be read. */
export function textureFilesOf(companionText: string | null): string[] {
  if (companionText === null) return [];
  try {
    const o = JSON.parse(companionText) as { surface?: { textures?: unknown } };
    const list = o.surface?.textures;
    if (!Array.isArray(list)) return [];
    const out: string[] = [];
    for (const t of list) {
      const src = t && typeof t === 'object' ? (t as { source?: unknown }).source : undefined;
      if (!src || typeof src !== 'object') continue;
      for (const k of ['file', 'original'] as const) {
        const f = (src as Record<string, unknown>)[k];
        if (typeof f === 'string') out.push(f);
      }
    }
    return out;
  } catch {
    return [];
  }
}

/**
 * Save As: copies each texture file the companion names (textureFilesOf) from the old folder's `textures` to the new
 * one's, by placeTexture's rule. A file of that name with the same bytes is reused; one with other bytes is left as it
 * is, and this file is stored under the next free number. Returns the notes for the files it couldn't copy or kept
 * under a new name, and the files stored under a new name, old path to new.
 */
export async function copyTexturesForSaveAs(fromDir: string, toDir: string, files: readonly string[]): Promise<{ notes: string[]; renamed: Record<string, string> }> {
  const notes: string[] = [];
  const renamed: Record<string, string> = {};
  if (samePath(resolve(fromDir), resolve(toDir))) return { notes, renamed };
  for (const file of new Set(files)) {
    if (!inTextures(file)) continue;
    try {
      if (!(await isPlainFolder(fromDir, TEXTURE_FOLDER))) throw new Error(TEXT.surface.folderNotRead);
      const path = join(resolve(fromDir), file);
      const s = await lstat(path);
      if (s.isSymbolicLink() || !s.isFile()) throw new Error(TEXT.reference.isLink(file));
      if (s.size > MAX_REFERENCE_BYTES) throw new Error(TEXT.reference.tooBig(file));
      const bytes = new Uint8Array(await readFile(path));
      const stored = await storeReference(toDir, file.slice(TEXTURE_FOLDER.length + 1), bytes, TEXTURE_FOLDER);
      if (stored !== file) {
        renamed[file] = stored;
        notes.push(TEXT.surface.renamedOnCopy(file, stored));
      }
    } catch (e) {
      notes.push(TEXT.surface.notCopied(file, e instanceof Error ? e.message : String(e)));
    }
  }
  return { notes, renamed };
}

/** The largest unsaved image a save writes: 2048 px a side (Drydock never makes a larger one) and 24 MB of PNG. */
export const UNSAVED_MAX_PX = 2048;
export const UNSAVED_MAX_BYTES = 24 * 1024 * 1024;
/** The most one save writes of them together. */
export const UNSAVED_MAX_TOTAL = 256 * 1024 * 1024;
/** Windows' reserved device names, refused as a file's name before its first dot (spaces before it too, as Win32 reads them), in any case. */
const RESERVED = /^(?:con|prn|aux|nul|com[0-9\u00b9\u00b2\u00b3]|lpt[0-9\u00b9\u00b2\u00b3]|conin\$|conout\$|clock\$)\s*(?:\.|$)/i;

/**
 * Why `file` can't name an unsaved image, or null when it can (Surface B Task 4 review I6, core's rule mirrored at the
 * trust boundary): 'textures/<name>.png' directly in the textures folder, a plain name (plainName gives it back as it
 * is: no separators, no <>:"|?* or control characters, no leading dot, nothing trimmed), no trailing dot or space before
 * '.png', and no reserved device name (CON, NUL and the rest).
 */
export function unsavedNameProblem(file: string): string | null {
  const m = /^textures\/([^/]+)\.png$/.exec(file);
  if (!m) return 'not a PNG directly in the textures folder';
  const stem = m[1]!;
  if (plainName(`${stem}.png`) !== `${stem}.png`) return 'not a plain file name';
  if (/[. ]$/.test(stem) || stem === '') return 'a name ending in a dot or a space';
  if (RESERVED.test(stem)) return 'a name Windows keeps for a device';
  return null;
}

/** Why the base64 PNG `b64` can't be written as an unsaved image, or null: too large, not a PNG, or wider or taller than 2048 px. */
export function unsavedImageProblem(b64: string): string | null {
  if (b64.length > Math.ceil(UNSAVED_MAX_BYTES / 3) * 4) return 'larger than 24 MB';
  return pngProblem(Buffer.from(b64, 'base64'));
}

/** Why `png` can't be written as a source image or a paint layer, or null: the same limits, on the bytes. */
export function pngProblem(png: Uint8Array): string | null {
  if (png.length > UNSAVED_MAX_BYTES) return 'larger than 24 MB';
  const bytes = Buffer.from(png.buffer, png.byteOffset, png.byteLength);
  if (!isPng(bytes) || bytes.length < 24 || bytes.toString('latin1', 12, 16) !== 'IHDR') return 'not a PNG';
  const [w, h] = [bytes.readUInt32BE(16), bytes.readUInt32BE(20)];
  if (w < 1 || h < 1 || w > UNSAVED_MAX_PX || h > UNSAVED_MAX_PX) return `${w} x ${h} px, past the ${UNSAVED_MAX_PX} px a side Drydock writes`;
  return null;
}

/**
 * A save's unsaved images (Surface B: a keep-look edit's or the atlas's new source pictures, base64 PNG by the name the
 * companion gives them), written into the textures folder beside `designPath`, before the companion. Only those the
 * companion's texture list names (`named`) are written. Each follows placeTexture's rule (the pre-flight's R11): the same
 * bytes reuse the file, other bytes under that name go in as '<name> 2.png', never over a file, and the new name is in
 * `renamed`. One that can't be written (not a PNG, a folder that refuses it) stays unsaved and is named in the notes.
 * Answers the files written, by their unsaved names, for the page to drop from its history (saveDone).
 */
export async function writeUnsavedSources(
  designPath: string, unsaved: Readonly<Record<string, string>>, named: readonly string[], o: { maxTotal?: number } = {},
): Promise<{ written: string[]; renamed: Record<string, string>; notes: string[] }> {
  const written: string[] = [];
  const renamed: Record<string, string> = {};
  const notes: string[] = [];
  const names = new Set(named);
  let total = 0;
  for (const file of Object.keys(unsaved).sort()) {
    if (!names.has(file) || !inTextures(file)) continue;
    try {
      // The name and the image checked again here, as main takes nothing the page sends on trust (review I6).
      const why = unsavedNameProblem(file) ?? unsavedImageProblem(unsaved[file]!);
      if (why) throw new Error(why);
      const bytes = new Uint8Array(Buffer.from(unsaved[file]!, 'base64'));
      const cap = o.maxTotal ?? UNSAVED_MAX_TOTAL;
      if (total + bytes.length > cap) throw new Error(`past the ${Math.round(cap / 1024 / 1024)} MB one save writes of new source images`);
      total += bytes.length;
      const r = await storeReferenceFile(dirname(resolve(designPath)), file.slice(TEXTURE_FOLDER.length + 1), bytes, TEXTURE_FOLDER);
      written.push(file);
      if (r.file !== file) renamed[file] = r.file;
    } catch (e) {
      notes.push(TEXT.surface.uv.unsavedKept(file, e instanceof Error ? e.message : String(e)));
    }
  }
  return { written, renamed, notes };
}

/** The most source files one call reads, and the most bytes: a texture list never holds more in practice; past either the rest are left out. */
const MAX_SOURCE_FILES = 512;
const MAX_SOURCE_TOTAL = 1024 * 1024 * 1024;

/**
 * The texture:sources call's body (Surface A pre-flight F3): the source PNGs `files` names ('textures/plates.png'),
 * read in one call from the textures folder beside the design (the project folder's for an unsaved design), by
 * placeTexture's rules, so the page can hand core the sources for the edits that redraw a picture. Main doesn't take
 * the page's word for the paths: anything that isn't a plain name directly in the textures folder is left out unread,
 * as is a link, anything in a textures folder that is a link, a folder, a file over 64 MB or one that can't be read, and those past the total. Answers the bytes by path; a missing file is
 * simply not there, and core falls back to the stored image.
 */
export async function textureSourcesHandler(w: { designPath: string | null; projectRoot: string | null }, files: unknown): Promise<Record<string, Uint8Array>> {
  const out: Record<string, Uint8Array> = {};
  if (!Array.isArray(files)) return out;
  const folder = textureFolderOf(w.designPath, w.projectRoot);
  if (folder === null || !(await isPlainFolder(folder, TEXTURE_FOLDER))) return out;
  let total = 0;
  for (const file of new Set(files.slice(0, MAX_SOURCE_FILES))) {
    if (typeof file !== 'string' || !inTextures(file) || Object.hasOwn(out, file)) continue;
    try {
      const path = join(folder, file);
      const s = await lstat(path);
      if (s.isSymbolicLink() || !s.isFile() || s.size > MAX_REFERENCE_BYTES || total + s.size > MAX_SOURCE_TOTAL) continue;
      total += s.size;
      out[file] = new Uint8Array(await readFile(path));
    } catch {
      // Gone or unreadable: the stored image stands in.
    }
  }
  return out;
}

/**
 * The texture:place call's body: the bytes kept in the window's textures folder, or why not. Main doesn't take the
 * page's word for what it sends: a name that isn't text, bytes that aren't bytes, more than 64 MB, or pixels of the
 * wrong shape are refused before anything is written.
 */
export async function placeTextureHandler(
  w: { designPath: string | null; projectRoot: string | null }, name: unknown, bytes: unknown, rgba: unknown, avoid?: unknown,
): Promise<{ ok: true; file: string; original?: string; created: string[] } | { ok: false; reason: string }> {
  if (typeof name !== 'string' || !(bytes instanceof Uint8Array)) return { ok: false, reason: TEXT.surface.badCall };
  if (bytes.length > MAX_REFERENCE_BYTES) return { ok: false, reason: TEXT.reference.tooBigToKeep(plainName(name)) };
  let px: { w: number; h: number; px: Uint8Array } | undefined;
  if (rgba !== undefined && rgba !== null) {
    const r = rgba as { w?: unknown; h?: unknown; px?: unknown };
    if (typeof r !== 'object' || !Number.isInteger(r.w) || !Number.isInteger(r.h) || !(r.px instanceof Uint8Array) || r.px.length !== (r.w as number) * (r.h as number) * 4) {
      return { ok: false, reason: TEXT.surface.badCall };
    }
    px = { w: r.w as number, h: r.h as number, px: r.px };
  }
  try {
    return { ok: true, ...(await placeTexture(w.designPath, w.projectRoot, name, bytes, px, Array.isArray(avoid) ? avoid.filter((f): f is string => typeof f === 'string') : [])) };
  } catch (e) {
    const why = e instanceof Error ? e.message : String(e);
    // The refusals in the panel's own words go as they are; a disk's failure says which file.
    const own = [TEXT.surface.needsFolder, TEXT.surface.notPng(plainName(name))];
    return { ok: false, reason: own.includes(why) ? why : TEXT.surface.notStored(plainName(name), why) };
  }
}

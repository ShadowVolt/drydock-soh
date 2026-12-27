// SPDX-License-Identifier: MIT
// The design lifecycle tools: start or open a design, save it, and step through its undo history.
import { companionPathOf, DesignDocument, layerFiles, newDesign, putBackNotes, type Problem } from '@drydock-soh/core/api';
import { notesHeld, op, type Answer, type CompanionTexts, type DocHandle, type Mark, type SaveDone, type SaveOut } from '@drydock-soh/core-rs';
import { stat } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { keepTakenOut, NOTES_UNREAD, splitSoh, withBlock, withCompanion, withPlaces, type CompanionCopy, type SohFile, type TakenOut } from '../companion-inside';
import { FileRefused } from '../files';
import { fontsMissingNote, hashOf, type LayersStored, type LayerStored, type LayerWrite } from '../layer-files';
import { rebaseRefs, strandedRefs } from '../library-refs';
import { questions } from '../questions';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';
import { describedAs } from './inspect';
import { copyPictures, picturesFolder } from './references';
import { placeTexture } from './surface';

const DISCARD = {
  type: 'boolean',
  description: 'true to drop the open design\'s unsaved changes; without it, a design with unsaved changes stays open and the call is refused',
} as const;

/** Refuses, naming `tool`, when the open design has unsaved changes and the caller didn't say to drop them. */
function guardUnsaved(s: Session, tool: string, discard: boolean | undefined): void {
  if (s.unsaved && !discard) {
    throw new ToolRefused(
      `${tool}: the open design has unsaved changes. Save them with save_design first, or call ${tool} again with discard_changes: true to drop them.`,
    );
  }
}

const nameOf = (s: Session): string => {
  const name = s.requireDoc('name').design.name;
  return name ? `"${name}"` : 'the unnamed design';
};

/** "4 problems, 1 of them blocking Finalize". */
function problemSummary(problems: readonly Problem[]): string {
  const blocking = problems.filter((p) => p.blocksFinalize).length;
  if (!problems.length) return 'no problems';
  return `${problems.length} problem${problems.length === 1 ? '' : 's'}, ${blocking} of them blocking Finalize`;
}

const NEW_FIELDS = {
  name: { type: 'string', description: 'the design\'s name; "New Spacecraft" when left out' },
  discard_changes: DISCARD,
} as const;

const newDesignTool: ToolDef = {
  name: 'new_design',
  description:
    'Starts a new, empty spacecraft design and makes it the open design. It has no file until save_design is given a path. Buildings are not supported yet.',
  inputSchema: objectSchema(NEW_FIELDS),
  async handler(s, input) {
    const { name, discard_changes } = readInput('new_design', NEW_FIELDS, input);
    guardUnsaved(s, 'new_design', discard_changes);
    const design = newDesign('spacecraft', name ?? null);
    // The api's DesignDocument takes the core's (mutable) design type; a new design is never changed in place, as
    // commands are pure, so the read-only one the api gives is passed as it is.
    const { problems } = s.open(new DesignDocument(design as ConstructorParameters<typeof DesignDocument>[0], s.docOptions), null);
    return { text: `Started ${nameOf(s)}, a new spacecraft with no parts. Check: ${problemSummary(problems)}.` };
  },
};

/** What readCompanion says after a file it can't use, for a file that couldn't be read at all. */
const KEPT = 'Drydock uses the station sets it works out from the design, and leaves the file as it is.';

/** What Drydock keeps for a design just read, as Session.open takes it, and what the answer says of it. */
interface Kept {
  readonly text: string | null;
  readonly unreadable?: string;
  readonly block?: Uint8Array | null;
  /** A recovery copy that was made without the notes. */
  readonly bare?: boolean;
  readonly notes: readonly string[];
  /** The copy on this PC that a save outside Drydock made the last there is of. */
  readonly lost: CompanionCopy | null;
  /** The companion goes on from the one the PC's copy is of. */
  readonly follows: boolean;
  /** Where notes that weren't in the ship's own file came from. */
  readonly from?: string;
}

/** Which companion a design opens with: the one inside its file; else, of the PC's copy and the file beside an older ship, the newer. */
async function keptFor(s: Session, path: string, file: SohFile): Promise<Kept> {
  const copy = (await s.copies?.find(absolute(s, path))) ?? null;
  if (file.text === NOTES_UNREAD) {
    return { text: null, bare: true, unreadable: "Drydock couldn't read the names, rooms and notes of the design this recovery copy was made of, so the copy has none. Saved over that design, it leaves the ones there as they are.", notes: [], lost: null, follows: false };
  }
  if (file.text !== null) {
    const text = withPlaces(file.text, copy?.text ?? null);
    return { text, block: file.block, notes: [], lost: null, follows: copy === null || copy.text === text };
  }
  if (file.is === 'newer') {
    return { text: null, block: file.block, unreadable: 'a newer Drydock wrote what it keeps inside this file, so the names, rooms and notes there are not shown. A save keeps them as they are.', notes: [], lost: null, follows: false };
  }
  if (file.is === 'damaged') {
    const has = copy === null ? 'There is no copy of them on this PC.' : '';
    return { text: null, notes: [`What Drydock keeps inside this file (names, rooms, notes) is damaged and can't be read. ${has} The next save writes over it${s.copies === null ? '' : ', and Drydock keeps the damaged data in its own folder on this PC'}.`.replace('  ', ' ')], lost: copy, follows: false };
  }
  const beside = await companionFile(s, path);
  if (beside.text === null && beside.unreadable === undefined) return { text: null, notes: [], lost: copy, follows: false };
  const time = await stat(companionPathOf(absolute(s, path))).then((t) => t.mtimeMs, () => 0);
  if (copy !== null && copy.savedAt > time) return { text: copy.text, notes: [], lost: null, follows: true, from: `Drydock's copy from ${timeOf(copy)}` };
  return { ...beside, notes: [], lost: null, follows: beside.text !== null && copy === null, from: 'the .drydock.json file beside it' };
}

const timeOf = (copy: CompanionCopy): string => new Date(copy.savedAt).toLocaleString();

/** A path as the tools were given it, from the project folder. */
const absolute = (s: Session, path: string): string => resolve(s.projectRoot ?? '.', path);

/** The file open_design or save_design means by `path`, in full: a relative one counts from the project folder, whatever ship is open. */
const designFile = (s: Session, path: string): string =>
  s.files.full === undefined ? path : s.projectRoot === null ? s.files.full(path) : resolve(s.projectRoot, path);

/**
 * The companion file beside the design at `path`, as Drydock wrote one before companions were kept inside: its text; text null when there is no such
 * file; or `unreadable` with the reason when it is there but couldn't be read (or isn't UTF-8 text), so it is never
 * written over.
 */
async function companionFile(s: Session, path: string): Promise<{ text: string | null; unreadable?: string }> {
  let bytes: Uint8Array;
  try {
    bytes = await s.files.read(companionPathOf(path));
  } catch (e) {
    if (e instanceof FileRefused && e.missing) return { text: null };
    return { text: null, unreadable: `The companion file couldn't be read (${e instanceof Error ? e.message : String(e)}): ${KEPT}` };
  }
  try {
    return { text: new TextDecoder('utf-8', { fatal: true }).decode(bytes) };
  } catch {
    return { text: null, unreadable: `The companion file isn't UTF-8 text: ${KEPT}` };
  }
}

const OPEN_FIELDS = {
  path: { type: 'string', required: true, description: 'the .SoH file: a full path, or from the project folder' },
  discard_changes: DISCARD,
  put_notes_back: {
    type: 'boolean',
    description: "true to put back Drydock's names, rooms and notes for a file that lost them to a save outside Drydock, from its copy on this PC, as one undo step; ask the user first",
  },
} as const;

const openDesignTool: ToolDef = {
  name: 'open_design',
  description:
    'Opens a .SoH spacecraft design from a file and makes it the open design, with a fresh undo history. The file must be inside the project folder or one the user named. ' +
    "Drydock's names, rooms, textures and notes come out of the same file (for an older ship, out of the .drydock.json file beside it). When a save outside Drydock dropped them, the answer says so and from when Drydock's copy is. In a ship the user didn't build, odd or unused parts are often meant: read its description, and ask before you repair or delete them. Buildings are refused.",
  inputSchema: objectSchema(OPEN_FIELDS),
  async handler(s, input) {
    const { path: given, discard_changes, put_notes_back } = readInput('open_design', OPEN_FIELDS, input);
    guardUnsaved(s, 'open_design', discard_changes);
    const path = designFile(s, given);
    const bytes = await s.files.read(path);
    // The api's load refuses a building (and anything that isn't a design) before the session changes.
    const file = splitSoh(bytes);
    const doc = DesignDocument.load(file.design, s.docOptions);
    const kept = await keptFor(s, path, file);
    const { problems, warnings } = s.open(doc, path, kept);
    warnings.unshift(...kept.notes);
    if (kept.follows && !s.companionUnreadable) s.copyOf = absolute(s, path);
    // The copy on this PC is of what the file holds from here on, saved or not: a save outside Drydock drops it from the file.
    if (file.text !== null && !s.companionUnreadable && s.copies !== null) {
      const has = await s.copies.keepFound(absolute(s, path), file.text).then(() => true, () => false);
      if (has) s.copyOf = absolute(s, path);
    }
    // What the file held when it was read: save_design won't write over other bytes without being told to.
    s.fileHash = hashOf(bytes);
    s.keepOwnFile(absolute(s, path), s.fileHash);
    const held = (): string => notesHeld(s.requireDoc('open_design').companion);
    let companion = kept.from !== undefined && kept.text !== null && !s.companionUnreadable ? ` Its rooms, names and notes came from ${kept.from}: ${held()}. The next save puts them inside the ship's file.` : '';
    if (kept.lost !== null) {
      const when = timeOf(kept.lost);
      if (put_notes_back === true) {
        const back = await s.companionEdit(putBackNotes(kept.lost.text));
        companion = ` The ship's notes were put back from Drydock's copy of ${when}, as one undo step: ${held()}. save_design puts them in the file.`;
        warnings.push(...(back.warnings ?? []));
      } else {
        const copy = op('inside.takeIn', { design: doc.design as never, text: kept.lost.text });
        const lost = file.is === 'damaged' ? '' : ' This ship was saved outside Drydock, so its rooms, names and notes are no longer in the file.';
        companion = copy.readable
          ? `${lost} Drydock's copy of them from ${when} has ${notesHeld(copy.companion)}: ask the user whether to put them back, then call open_design again with put_notes_back: true.`
          : `${lost} Drydock's copy of them from ${when} can't be read, so there is nothing to put back.`;
      }
    }
    // The fonts first, so a sheet drawn again once its layers are in has its lettering.
    warnings.push(...(await s.loadFonts()), ...(await s.loadLayers()));
    const said = describedAs(s.requireDoc('open_design').design, 300);
    return {
      text: `Opened ${path}: ${nameOf(s)}, ${questions.partTable(s.requireDoc('open_design').design).id.length} parts.${said === null ? '' : ` Its builder describes it as ${said}.`}${companion} Check: ${problemSummary(problems)}.`,
      ...(warnings.length ? { warnings } : {}),
    };
  },
};

/**
 * Whether there is something at `path` for a save to write over: a file that can be read, or one that is there but
 * can't be (not UTF-8, say). A path the file access refuses (a link that leads elsewhere) counts as nothing there, so it
 * is never written through; a missing file is nothing there too.
 */
async function fileAt(s: Session, path: string): Promise<boolean> {
  try {
    s.files.check(path);
  } catch {
    return false;
  }
  try {
    await s.files.read(path);
    return true;
  } catch (e) {
    return !(e instanceof FileRefused && e.missing);
  }
}

/** The bytes of the file at `target` that a save is to write over; null for none. One that can't be read refuses the save, as it may hold notes. */
async function bytesAt(s: Session, target: string): Promise<Uint8Array | null> {
  try {
    return await s.files.read(target);
  } catch (e) {
    if (e instanceof FileRefused && e.missing) return null;
    throw new ToolRefused(`save_design: Drydock couldn't read ${target} to see whether it holds names, rooms and notes, so it wasn't saved over: ${e instanceof Error ? e.message : String(e)}. Try again once it can be read, or give another path. Nothing was written.`);
  }
}

/** Keeps on this PC what a save with `next` behind the design takes out of the file at `target`, which holds `there`. Refuses the save when it can't. */
async function keepGone(s: Session, target: string, there: Uint8Array | null, next: Uint8Array | null): Promise<TakenOut | null> {
  if (there === null || s.copies === null) return null;
  try {
    return await keepTakenOut(absolute(s, target), there, next, s.copies);
  } catch (e) {
    throw new ToolRefused(`save_design: Drydock couldn't keep a copy of the names, rooms and notes in ${target} on this PC (${e instanceof Error ? e.message : String(e)}), and this save would take them out of the file. Give another path, or try again. Nothing was written.`);
  }
}

/** What keepGone kept, in words; nothing for null. */
function goneSaid(target: string, gone: TakenOut | null): string[] {
  if (gone === null) return [];
  if (gone.unread !== null) return [`The names, rooms and notes that were in ${target} couldn't be read. Drydock kept them as they were in ${gone.unread}.`];
  return [`Drydock keeps a copy on this PC of the names, rooms and notes that were in ${target}; the user can put it back in the Drydock app with File › Restore Notes.`];
}

/** Whether there is a file at `path`, without reading it: one past the 0 bytes asked for is there. */
async function isThere(s: Session, path: string): Promise<boolean> {
  try {
    await s.files.read(path, { maxBytes: 0 });
    return true;
  } catch (e) {
    return !(e instanceof FileRefused && e.missing);
  }
}

/**
 * Whether the file at `path` is there without the bytes of hash `sha256`: another program changed it since it was read or
 * written. One that can't be read now is taken to be as it was.
 */
async function changedSince(s: Session, path: string, sha256: string | null): Promise<boolean> {
  return s.files.read(path, { maxBytes: MAX_LAYER_READ }).then((b) => hashOf(b) !== sha256, (e: unknown) => e instanceof FileRefused && e.tooLarge);
}
const MAX_LAYER_READ = 64 * 1024 * 1024;

/** Whether a save to `target` keeps the design where it is: by the companion's path, as that file names the layers. */
const sameDesign = (s: Session, target: string): boolean => s.path !== null && s.files.sameFile(companionPathOf(s.path), companionPathOf(target));

/** The open design's document as the core's calls take it. */
const inCore = (doc: DesignDocument): { readonly handle: DocHandle; readonly mark: Mark; took(a: Answer | null): unknown } =>
  doc as unknown as { readonly handle: DocHandle; readonly mark: Mark; took(a: Answer | null): unknown };

/** A save begun (core-rs `save.begin`), of the state it settled. It ends with `save.done` or `save.drop`. */
interface Begun {
  readonly out: SaveOut;
  /** The layers to write, each with its picture. */
  readonly writes: LayerWrite[];
  /** The state it is of: an edit may come while the files are written. */
  readonly state: { readonly design: DesignDocument['design']; readonly companion: DesignDocument['companion'] };
}

/**
 * Begins a save of the open design to `target`: its sheets are drawn from their layers and its hull volume is stored, with
 * no undo step, and what goes to disk is worked out. The layers to write are those the disk doesn't hold, one whose file
 * is gone or was changed by another program, which would no longer hold its layer, and all of them in another folder (`moved`).
 * Those the core didn't expect to write are asked for by beginning again.
 */
async function begin(s: Session, doc: DesignDocument, target: string, moved: boolean): Promise<Begun> {
  const dir = dirname(target);
  const include = new Set<string>(moved ? layerFiles(doc.companion as never) : []);
  for (;;) {
    const out = op('save.begin', { doc: inCore(doc).handle, forDisk: true, include: [...include], whole: false, send: false });
    let kept = false;
    try {
      inCore(doc).took(out.answer);
      const state = { design: doc.design, companion: doc.companion };
      const writes: LayerWrite[] = [];
      let need = false;
      for (const l of out.layers) {
        if (l.png !== null) writes.push({ file: l.file, png: l.png, sha256: moved ? null : l.sha256 });
        else if (moved || !(await isThere(s, join(dir, l.file))) || (await changedSince(s, join(dir, l.file), l.sha256))) {
          include.add(l.file);
          need = true;
        }
      }
      if (!need) {
        kept = true;
        return { out, writes, state };
      }
    } finally {
      if (!kept) dropSave(doc, out.save);
    }
  }
}

/** Lets a save go that wasn't finished. One that was, or whose document is gone, needs nothing. */
function dropSave(doc: DesignDocument, save: number): void {
  try {
    op('save.drop', { doc: inCore(doc).handle, save });
  } catch {
    // The core stopped, and the save with it: what stopped it is what the call says.
  }
}

/** Stores the paint layers `writes` beside `target`, before the design that names them. `own`: the companion files that are this design's. */
async function saveLayers(s: Session, target: string, own: readonly string[], { out, writes }: Begun, textures: readonly { readonly source: object }[]): Promise<LayersStored> {
  if (!writes.length) return { layers: [], created: [], undo: async () => [], done: async () => undefined };
  // Under another name the files made so far are the design's of that name too: none of them is this one's alone.
  const made = sameDesign(s, target) ? s.madeLayers : new Set<string>();
  const loaded = new Set(out.layers.map((l) => l.file));
  const taken = new Set([...out.layerNames.filter((f) => !loaded.has(f)), ...textures.flatMap(filesOf), ...Object.keys(out.unsaved)].map((f) => f.toLowerCase()));
  // The path as the tools were given it, so the file access resolves it from its own root.
  return s.files.storeLayers(dirname(target), writes, { ours: s.ownLayers, made, taken, own });
}

/** The files a texture's source names. */
function filesOf({ source }: { readonly source: object }): string[] {
  const { file, original } = source as { readonly file?: string; readonly original?: string };
  return [file, original].filter((f) => f !== undefined);
}

/** A line for a layer that isn't in the file it had, or isn't written; `dir` is the design's folder. */
function layerSaid(dir: string, l: LayerStored): string[] {
  const file = join(dir, l.file);
  if ('failed' in l) return [`The layer ${file} couldn't be written (${l.failed}), so it stays unsaved; save again where its textures folder can be written.`];
  if (l.kept === undefined) return [];
  const to = join(dir, l.to);
  const why = {
    changed: "isn't as this session last read or wrote it", link: 'is a link', notOurs: '', shared: 'may belong to another picture or design in the folder too',
    refused: `couldn't be replaced (${l.reason ?? 'unknown error'})`,
  }[l.kept];
  // Whatever the reason it isn't known to be: another name than Drydock gives, or other bytes than the design has on record.
  if (l.kept === 'notOurs') return [`Drydock can't be sure that ${file} is its own file for this design, so it was left as it is and the layer was saved as ${to}.`];
  const bring = l.kept === 'changed' ? ' To bring what another program saved there into the layer, use set_layer_image with that file.' : '';
  return [`${file} ${why}, so it was left as it is and the layer was saved as ${to}.${bring}`];
}

const SAVE_FIELDS = {
  path: {
    type: 'string',
    description: "where to save: a full path, or from the project folder; left out, the design's file",
  },
  copy: { type: 'boolean', description: 'true for a copy at path: the design keeps its own file' },
  replace_changed: {
    type: 'boolean',
    description: 'true to save over a file it refused, once the user agreed',
  },
  without_notes: {
    type: 'boolean',
    description:
      "true to save the ship without Drydock's names, rooms, paint layers and notes, only after a save was refused because they couldn't be made ready and the user agreed",
  },
} as const;

export const COPY_NEEDS_PATH = 'save_design: copy needs a path to save the copy to. Nothing was written.';

/**
 * Whether the file at `target` holds other bytes than this design was opened from or last saved with there: 'changed' for
 * its own files, which another program changed, 'other' for one that was never its own. False when there is nothing to lose. A file that is gone isn't changed (the save writes it again); one too large to read is. Any
 * other read failure (the file locked by another program, no permission) refuses the save with the reason: what is
 * there can't be compared, so it isn't written over.
 */
async function changedOnDisk(s: Session, target: string): Promise<false | 'changed' | 'other'> {
  const here = s.path !== null && s.files.sameFile(s.path, target);
  // The host of an attached document guards its file.
  if (here && s.fileHash === null) return false;
  const known = here ? s.fileHash : s.ownFile(absolute(s, target));
  const is = known === null ? 'other' : 'changed';
  try {
    const there = hashOf(await s.files.read(target));
    return there === known || there === s.fileHash ? false : is;
  } catch (e) {
    if (e instanceof FileRefused && e.missing) return false;
    if (e instanceof FileRefused && e.tooLarge) return is;
    throw new ToolRefused(
      `save_design: Drydock couldn't read ${target} to see whether another program changed it, so it wasn't saved over: ${e instanceof Error ? e.message : String(e)}. Try again once it can be read, or give another path. Nothing was written.`,
    );
  }
}

const saveDesignTool: ToolDef = {
  name: 'save_design',
  description:
    "Saves the open design as a .SoH file: to path, which becomes the design's file (not with copy: true), or without one over the file it has. Drydock's names, rooms, textures and notes go inside the same file. A file another program changed, or another design's, is refused: ask the user, then use replace_changed: true or another path. If the notes can't be made ready, nothing is written either.",
  more:
    "A final copy (.final.SoH) is made by finalize_design only. The file is written whole or not at all. Notes a newer Drydock wrote inside the file are kept as they are. A .drydock.json file beside the ship, from before notes were kept inside, is renamed to .drydock.json.old once they are, so it can't be edited by mistake; one that couldn't be read when the design was opened is left as it was. Saved to another folder, the reference pictures go with it into a references folder there, and the texture list's source images into a textures folder: a file of the same name and bytes is kept, one with other bytes stays and the file goes in as '<name> 2.png', which the design then names. Paint layers are drawn to their sheets first, with no undo step, and written as PNGs in the textures folder. A layer's file is replaced only when it is Drydock's own, as this design has it on record; otherwise it stays and the layer goes into a new file, which the result names. The file gets the hull volume measured now in its stored figure, as the game's report shows it, also with no undo step. A file that can't be read to compare (locked by another program, say) is refused like one that changed, with the reason.",
  inputSchema: objectSchema(SAVE_FIELDS),
  async handler(s, input) {
    const { path, copy, replace_changed, without_notes } = readInput('save_design', SAVE_FIELDS, input);
    const doc = s.requireDoc('save_design');
    if (copy === true && path === undefined) throw new ToolRefused(COPY_NEEDS_PATH);
    const target = path === undefined ? s.path : designFile(s, path);
    if (target === null) throw new ToolRefused("save_design: this design hasn't been saved yet, so it needs a path to save to");
    // A final copy is written only by finalize_design, which runs every check Finalize does on it first: a plain save
    // could write one over its hull volume, with no offset and no check.
    if (/\.final\.soh$/i.test(target)) {
      throw new ToolRefused(
        `save_design: ${target} ends in .final.SoH, the name of a final copy, and only finalize_design writes those, after the checks Finalize runs. Save the design under a name without .final, then call finalize_design. Nothing was written.`,
      );
    }
    const oldFile = companionPathOf(target);
    // A companion file beside the place saved to is from before companions were kept inside. It is renamed after the save:
    // the design's own is in the file then, and another design's would be read with this one. But the one that couldn't be
    // read when the design was opened stays, as nothing of it is in the file.
    // A recovery copy doesn't say what it was that couldn't be read: it may well be the one beside the place saved to, or inside the file there.
    const own = s.ownCompanionAt(oldFile);
    const lacks = s.companionUnreadable && s.carried === null;
    const ofCopy = lacks && /\.recovery\.drydock\.json$/i.test(s.companionPath ?? '');
    const oldThere = await fileAt(s, oldFile);
    // Where the pictures are now, before the save moves the design.
    const pictures = picturesFolder(s), folder = s.designFolder();
    // Checked before anything is written, so a refused place leaves its file as it was.
    s.files.check(target);
    // The app asks before it saves over a file another program changed; here the call says so, or nothing is written.
    const theirs = replace_changed === true ? false : await changedOnDisk(s, target);
    if (theirs === 'other') {
      throw new ToolRefused(
        `save_design: ${target} already exists, and this design was neither opened from it nor saved to it, so it wasn't saved over. Ask the user, then call save_design again with replace_changed: true to replace that file, or give another path. Nothing was written.`,
      );
    }
    if (theirs === 'changed') {
      throw new ToolRefused(
        `save_design: ${target} was changed outside Drydock since the design was opened or last saved, so it wasn't saved over: saving now would replace those changes. Call save_design again with replace_changed: true to save over them, or give another path. Nothing was written.`,
      );
    }
    // A copy over the design's own file is a save of it.
    const copies = copy === true && !(s.path !== null && s.files.sameFile(s.path, target));
    const moved = folder === null || s.path === null || !s.files.sameFile(dirname(s.path), dirname(target));
    // The notes in the file there are this session's own, gone on with, and their copy is on this PC: nothing is lost with them.
    const ship = absolute(s, target), goesOn = s.copyOf === ship;
    const wasThere = goesOn && replace_changed !== true && without_notes !== true ? null : await bytesAt(s, target);
    const left = lacks && (ofCopy || own) && wasThere !== null ? splitSoh(wasThere).block : null;
    const carried = s.carried ?? left;
    const stays = lacks && left === null && (own || (ofCopy && oldThere));
    const there = !stays && left === null && oldThere;
    // The sheets are drawn from their layers first, as part of the save (no undo step), so the file shows the paint, and the
    // hull volume measured now goes into the stored figure. All the core can refuse of the design, it refuses here.
    const begun = await begin(s, doc, target, moved);
    const { out, state } = begun;
    let stored: LayersStored | null = null;
    try {
      const textures = state.companion.surface?.textures ?? [];
      // The layers are stored before the design that names them, and put back if the design can't be written.
      stored = await saveLayers(s, target, [oldFile, oldFile.replace(/\.drydock\.json$/i, '.recovery.drydock.json')], begun, textures);
      const fonts = await s.storeFonts(target, s.companionUnreadable ? null : out.companionText);
      const sheets = out.sheets ?? { notes: [], uncommitted: [] };
      const told = sheets.uncommitted.filter((u) => !s.toldUncommitted.has(u.texture));
      for (const u of told) s.toldUncommitted.add(u.texture);
      const paint = [
        ...sheets.notes, ...told.map((u) => `${u.name}'s last committed sheet was saved, as ${u.why}.`), ...stored.layers.flatMap((l) => layerSaid(dirname(target), l)), ...(fonts.missing.length ? [fontsMissingNote(fonts.missing, dirname(target))] : []),
      ];
      // The pictures before the design, whose notes name any stored under a new name (no undo step: the files moved).
      const pics = pictures === null ? { notes: [], renamed: {} } : await copyPictures(s, pictures, dirname(target), state.companion.references.map((p) => p.file));
      // The texture list's sources go along the same way (one rename map: they live in textures/, pictures in references/).
      // An unsaved image (a keep-look edit's new source, Surface B) isn't on disk yet: it is written below, never copied (R16).
      const { unsaved } = out;
      const layers = Object.fromEntries(stored.layers.flatMap((l) => ('to' in l ? [[l.file, { file: l.to, sha256: l.sha256 }]] : [])));
      // A font under another name goes the way a layer does, by its hash.
      const files = { ...layers, ...fonts.renamed };
      // Those only an undo or redo brings back go too, but for a file that is a layer now, which is stored as one.
      const layersNow = layerFiles(state.companion as never), layerNames = new Set(layersNow.map((f) => layers[f]?.file ?? f));
      const now = textures.flatMap(filesOf).filter((f) => !Object.hasOwn(unsaved, f));
      const sources = [...new Set([...now, ...out.sourceNames.filter((f) => !layerNames.has(f))])];
      // The files of layers that aren't loaded (missing, or of a kind this version can't use) go along too, as they are.
      const loaded = new Set(out.layers.map((l) => l.file));
      if (moved) sources.push(...layersNow.filter((f) => !loaded.has(f)));
      const texs = pictures === null || !sources.length ? { notes: [], renamed: {} } : await copyPictures(s, pictures, dirname(target), sources, 'textures');
      const copied = { notes: [...pics.notes, ...texs.notes], renamed: { ...pics.renamed, ...texs.renamed } as Record<string, string> };
      // The unsaved images the list's textures still name go into the textures folder beside the design, never over a
      // file (a name taken by other bytes goes in as '<name> 2.png': R11); then they leave the list's unsaved
      // images in every history state, with no undo step. One the folder refuses stays unsaved, and the answer says so.
      const named = new Set(textures.flatMap((t) => ('file' in t.source ? [t.source.file] : [])));
      const written: Record<string, string> = {};
      for (const f of Object.keys(unsaved).filter((x) => named.has(x)).sort()) {
        try {
          written[f] = await placeTexture(s, 'save_design', dirname(target), f.split('/').pop()!, new Uint8Array(Buffer.from(unsaved[f]!, 'base64')), [...layerNames]);
        } catch (e) {
          copied.notes.push(`The new source image ${join(dirname(target), f)} couldn't be written (${e instanceof Error ? e.message : String(e)}), so it stays unsaved; save again where its textures folder can be written.`);
        }
      }
      // Library paths are from the design's folder, so in another one they are others, in every state of the history.
      const to = resolve(s.projectRoot ?? '.', dirname(target));
      const libraryPaths = folder !== null && moved ? rebaseRefs(folder, to, out.libraryRefs) : {};
      for (const ref of folder !== null && moved ? strandedRefs(folder, to, out.libraryRefs) : []) {
        copied.notes.push(`No path from the new folder reaches the prop library at ${ref}, so the design's props can't find it from there.`);
      }
      let done: SaveDone = { doc: inCore(doc).handle, save: out.save, moved, renamed: copied.renamed, written, layers: files, sources: {}, libraryPaths, send: false };
      const saidOf = (e: unknown): string => (e instanceof Error ? e.message : String(e));
      const samePlace = s.path !== null && s.files.sameFile(s.path, target);
      /** The open design takes in what was written, in its whole history, and is the design at `target` from here on. */
      const settle = (saved: boolean): void => {
        // An edit made while the files were written isn't in them.
        const still = inCore(doc).mark === out.mark;
        inCore(doc).took(op('save.done', done));
        s.fileHash = fileHash;
        s.keepOwnFile(ship, fileHash);
        if (moved) s.ownLayers.clear();
        if (moved || !sameDesign(s, target)) s.madeLayers.clear();
        for (const l of Object.values(layers)) s.ownLayers.add(l.file.toLowerCase());
        for (const f of stored!.created) s.madeLayers.add(f.toLowerCase());
        s.savedTo(target, saved && still);
      };
      // The companion's text names the files as they are now, and goes into the design's own file: one write, whole or not at
      // all. What the core would refuse of the names, it refuses here, with nothing of the design written.
      let text: string | null, file: Uint8Array;
      let gone: TakenOut | null = null;
      let ready = false;
      try {
        let texts: CompanionTexts;
        try {
          texts = op('save.text', done);
        } catch (e) {
          // The library paths are the one part it may refuse by itself: the rest is worth writing without them.
          if (Object.keys(libraryPaths).length === 0) throw e;
          done = { ...done, libraryPaths: {} };
          texts = op('save.text', done);
          copied.notes.push(`The paths to the design's prop libraries couldn't be changed for the new folder (${saidOf(e)}), so its props can't find them from there.`);
        }
        // With nothing to keep, a file beside the ship that stays (a rename refused) would be read for it, so the file says so itself.
        text = s.companionUnreadable ? null : (texts.companionText ?? (there ? texts.companionTextOverExisting : null));
        file = carried !== null ? withBlock(out.bytes, carried) : text === null ? (ofCopy && own && !oldThere ? withCompanion(out.bytes, NOTES_UNREAD, true) : out.bytes) : withCompanion(out.bytes, text);
        ready = true;
        gone = await keepGone(s, target, wasThere, carried ?? (text === null ? null : splitSoh(file).block));
        await s.files.write(target, file, { whole: true });
      } catch (e) {
        await stored.undo();
        stored = null;
        if (ready) throw e;
        const why = saidOf(e).replace(/\.$/, '');
        if (without_notes !== true) {
          throw new ToolRefused(
            `save_design: Drydock couldn't get the notes of ${nameOf(s)} ready to save (${why}), so nothing was written. Try once more. If it fails again, tell the user that the file would lack the ship's rooms, part names, paint layers, joined faces, prop links and other notes, and ask whether to save it that way. If they agree, call save_design with without_notes: true.`,
          );
        }
        // Notes that couldn't be read stay in the file all the same: they aren't what couldn't be made ready.
        const bare = carried === null ? out.bytes : withBlock(out.bytes, carried);
        gone = await keepGone(s, target, wasThere, carried);
        await s.files.write(target, bare, { whole: true });
        // The session took nothing of this save: over its own file, only what is in it now is known.
        if (samePlace) s.fileHash = hashOf(bare);
        s.keepOwnFile(ship, hashOf(bare));
        const open = `${samePlace ? 'still has' : 'keeps the file it had and has'} unsaved changes`;
        const said = carried === null
          ? `without its rooms, names and notes (${why}). Those of the open design are in no file, and it ${open}.`
          : `(${why}). The rooms, names and notes in the file, which this Drydock can't read, were kept as they are. The open design ${open}.`;
        return { text: [`Saved ${nameOf(s)} to ${target} (${bare.length} bytes) ${said}`, ...goneSaid(target, gone)].join(' ') };
      }
      const fileHash = hashOf(file);
      if (!s.companionUnreadable) {
        try {
          await s.copies?.keep(ship, text, s.copyOf === ship);
        } catch (e) {
          copied.notes.push(`Drydock's own copy of the names, rooms and notes on this PC couldn't be written (${saidOf(e)}). The file has them.`);
        }
        if (!copies) s.copyOf = ship;
      }
      let aside: string | null = null;
      if (there && s.files.setAside) {
        try {
          aside = await s.files.setAside(oldFile);
        } catch (e) {
          copied.notes.push(`${oldFile} isn't used anymore, but it couldn't be renamed (${saidOf(e)}).`);
        }
      }
      // A layer or a new source image that isn't on disk leaves the design with unsaved changes, so the next save writes it.
      const imagesLeft = Object.keys(unsaved).some((f) => named.has(f) && !Object.hasOwn(written, f));
      const unwritten = stored.layers.some((l) => 'failed' in l);
      let untaken: string | null = null;
      try {
        if (copies) {
          s.keepOwnFile(ship, fileHash);
          // In the design's folder, the layers there are the copy's too now.
          if (!moved) {
            s.madeLayers.clear();
            for (const l of Object.values(layers)) s.ownLayers.add(l.file.toLowerCase());
          }
        } else settle(!unwritten && !imagesLeft);
      } catch (e) {
        untaken = saidOf(e);
        // It stays the design it was, where it was. Over its own file, that is the new one all the same.
        if (samePlace) {
          s.fileHash = fileHash;
          s.keepOwnFile(ship, fileHash);
          s.savedTo(target, false);
        }
      }
      if (untaken !== null) {
        throw new ToolRefused(
          `save_design: ${nameOf(s)} was saved to ${target} (${file.length} bytes), but the open design couldn't take the new names of its files (${untaken}), so it isn't the open design's file yet. Open ${target} to go on from what was saved.`,
        );
      }
      // By their full paths: a copied one from the folder it was in.
      const inFull = (from: string, all: [string, string][]): [string, string][] => all.map(([a, b]) => [join(from, a), join(dirname(target), b)]);
      const renamed = [...inFull(folder ?? dirname(target), Object.entries(copied.renamed)), ...inFull(dirname(target), Object.entries(written).filter(([f, file]) => file !== f))];
      const said = [
        ...(text !== null ? ['Its names, rooms and notes are inside the file.'] : []),
        ...(s.carried !== null ? ['The notes a newer Drydock keeps inside the file were left as they are.'] : []),
        ...(aside === null ? [] : [own ? `The file they were in before is now ${aside}.` : `A companion file of another design was beside it; it is now ${aside}, so its rooms and names don't carry over.`]),
        ...(stays && own && (!ofCopy || oldThere) ? [`${oldFile} couldn't be read when the design was opened, so it was left as it was.`] : []),
        ...(ofCopy && !own ? [stays ? `The recovery copy has no names, rooms or notes, so ${oldFile} was left as it was.` : left !== null ? `The recovery copy has no names, rooms or notes, so the ones in ${target} were left as they are.` : 'The recovery copy has no names, rooms or notes, so this file has none.'] : []),
        ...(own && !ofCopy && left !== null ? [`The names, rooms and notes in ${target} were left as they are, because the open design's couldn't be read when it was opened.`] : []),
        ...(lacks && !own && !ofCopy ? [`${s.companionPath} couldn't be read when the design was opened, so this file has no names, rooms or notes. ${s.companionPath} was left as it was.`] : []),
        // Those of this very ship, which the design went on from, aren't gone.
        ...(gone !== null && gone.had && goesOn && text !== null ? [] : goneSaid(target, gone)),
      ].map((x) => ` ${x}`).join('');
      const places = renamed.length ? ` Pictures and texture sources kept under a new name beside it, since other files had theirs: ${renamed.map(([a, b]) => `${a} is now ${b}`).join(', ')}.` : '';
      const notCopied = copied.notes.length || paint.length ? ` ${[...copied.notes, ...paint].join(' ')}` : '';
      const kept = copies ? ` It is a copy: the open design ${s.path === null ? 'still has no file' : `still has its own file, ${s.path}`}.` : '';
      return { text: `Saved ${nameOf(s)} to ${target} (${file.length} bytes).${kept}${said}${places}${notCopied}` };
    } finally {
      // The old bytes of the layers go once the files that name the new ones are written.
      await stored?.done();
      dropSave(doc, out.save);
    }
  },
};

/** The words for a step on the history: whose it was, when the host says (a history shared with a user), and its label. */
function stepNamed(s: Session, which: 'undo' | 'redo', label: string | null): string {
  const by = s.stepOwner?.(which) ?? null;
  const whose = by === 'claude' ? 'your step ' : by === 'user' ? "the user's step " : '';
  return `${whose}"${label}"`;
}

/** Said in the undo and redo descriptions: the history may hold the user's steps too. */
const SHARED =
  'Where the history is shared with the user (in the Drydock app) the step may be one they made by hand, and the answer says whose step it was. ' +
  "Only take back or bring back the user's step when that is what the user wants.";

const undoTool: ToolDef = {
  name: 'undo',
  description:
    "Takes back the last step; one tool call is one step. In the Drydock app the step may be the user's own, and the answer says whose it was: take the user's back only when they want that.",
  inputSchema: objectSchema({}),
  async handler(s, input): Promise<ToolResult> {
    readInput('undo', {}, input);
    const doc = s.requireDoc('undo');
    // Named before the undo: whose step it is changes once it is taken back.
    const named = stepNamed(s, 'undo', doc.undoLabel);
    const before = s.pairNow(doc);
    const change = doc.undo();
    if (!change) return { text: 'Nothing to undo.' };
    return s.recheck(`Undid ${named}`, change, before, true);
  },
};

const redoTool: ToolDef = {
  name: 'redo',
  description:
    "Brings back the last step undo took back. In the Drydock app the step may be the user's own, and the answer says whose it was: bring the user's back only when they want that.",
  inputSchema: objectSchema({}),
  async handler(s, input): Promise<ToolResult> {
    readInput('redo', {}, input);
    const doc = s.requireDoc('redo');
    const named = stepNamed(s, 'redo', doc.redoLabel);
    const before = s.pairNow(doc);
    const change = doc.redo();
    if (!change) return { text: 'Nothing to redo.' };
    return s.recheck(`Redid ${named}`, change, before, true);
  },
};

const historyTool: ToolDef = {
  name: 'history',
  description: 'Says which step undo would take back and which redo would bring back, and whether the design has unsaved changes.',
  inputSchema: objectSchema({}),
  async handler(s, input) {
    readInput('history', {}, input);
    const doc = s.requireDoc('history');
    const lines = [
      doc.undoLabel === null ? 'Nothing to undo.' : `Undo would take back "${doc.undoLabel}".`,
      doc.redoLabel === null ? 'Nothing to redo.' : `Redo would bring back "${doc.redoLabel}".`,
      `${s.path ? `File: ${s.path}` : 'Not saved to a file yet'}${s.unsaved ? ', with unsaved changes.' : '.'}`,
    ];
    return { text: lines.join('\n') };
  },
};

/** The design lifecycle tools. */
export const fileTools: readonly ToolDef[] = Object.freeze([newDesignTool, openDesignTool, saveDesignTool, undoTool, redoTool, historyTool]);

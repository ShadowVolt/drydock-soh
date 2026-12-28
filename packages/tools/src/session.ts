// SPDX-License-Identifier: MIT
// The host's state for the tools: the open design with its undo history (the core's DesignDocument), where it came
// from, the host's file access, and the problems of the last check, which the next edit's delta is measured against.
// One design is open at a time (spec 2026-12-02-claude-tools-v2-design.md §5.1: one open design per MCP server; in the app, the design in the active tab of the window used last).
// In the app the session sits on the window's own document (attach), its checks run in the check worker (checker), and
// it keeps the hand edits for the note Claude reads at the start of each call (hand, takeHandNote, markSeen).
import {
  allChecks, checkDelta, exactCanMatter, layerNotes, layerRecords, MAX_LAYER_FILE_BYTES, MAX_LAYER_FILES, misplacedNotes, commandOfCompanionEdit, companionPathOf, DesignDocument, surfaceOf, withCursor, writeCompanion, EMPTY_COMPANION,
  type Alert, type ChangeEvent, type CheckDelta, type CheckResult, type Companion, type CompanionEdit, type CustomView, type Design, type DrawnFrom, type DrawnPicture, type Edit, type LayerBytes, type LayerTrouble, type LibraryInput, type MeshElements, type Problem, type ReferenceView, type ShipState, type Vec3, type ViewName, partName,
} from '@drydock-soh/core/api';
import { op, type FacesApart, type Mark } from '@drydock-soh/core-rs';
import { dirname, join, resolve } from 'node:path';
import type { CompanionCopies } from './companion-inside';
import { afterRoom, withOffers } from './make-room';
import { inTextureFolder, librarySources, needsSources, surfaceSources, withSources } from './surface-sources';
import { FileRefused, type FileAccess } from './files';
import { COMPANION_WORDS } from './companion-words';
import { HandEdits, type StepOwner } from './hand-edits';
import { fontFileFor, fontsMissingNote, fontsNamed, FONT_MAX_BYTES, giveFont, hashOf, libraryFiles, readFonts, storeFonts, tryFont, type FontNamed, type FontsStored } from './layer-files';
import { refuseOnKeptRoom } from './kept-walls';
import { claudeWords } from './tools/room-tool';
import { halfName, liveSymmetryFeet } from './live-mirror';
import { questions, type Pair, type Step, type Symmetric } from './questions';

export { COMPANION_WORDS };
import { filledLines } from './filled-cuts';
import { joinLines } from './join-words';
import { againByName, idsOf, withAgain } from './ids-told';
import { newParts, partsLine, ToolRefused, type ToolResult } from './tool';

/** The options a tool gives each DesignDocument it makes. */
export type DocumentOptions = NonNullable<ConstructorParameters<typeof DesignDocument>[1]>;

/** The last part of a path, either slash. */
const baseName = (p: string): string => p.split(/[\\/]/).pop() ?? p;

/** A design's checks in this thread, with the game's own compressed size where that could change what they say (it takes seconds on a large design). */
function checked(d: Design, o: { shapeNotes?: boolean } = {}): CheckResult {
  const quick = allChecks(d, { ...o, exactCompressed: false });
  return exactCanMatter(quick.compressed) ? allChecks(d, o) : quick;
}

const count = (n: number, one: string, many = `${one}s`): string => `${n} ${n === 1 ? one : many}`;

/** The largest layer file read: 64 MB, as the other pictures. */
const MAX_ONE_LAYER_BYTES = 64 * 1024 * 1024;


/** What a change did to the parts, in words: "3 parts added, 1 changed". */
export function describeChange(change: ChangeEvent): string {
  if (change.kind === 'companion') return change.keys.length ? change.keys.map((k) => COMPANION_WORDS[k]).join(', ') : 'the companion is as it was';
  const withCompanion = (said: string): string => (change.companion?.length ? `${said}, ${change.companion.map((k) => COMPANION_WORDS[k]).join(', ')}` : said);
  return withCompanion(describeDesignChange(change));
}

/** describeChange for a design or parts change, before any companion keys it carries. */
function describeDesignChange(change: Exclude<ChangeEvent, { kind: 'companion' }>): string {
  const ids = idsOf(change);
  const said = [
    ids.added.length ? `${count(ids.added.length, 'part')} added` : '',
    ids.removed.length ? `${count(ids.removed.length, 'part')} removed` : '',
    ids.changed.length ? `${count(ids.changed.length, 'part')} changed` : '',
    change.kind === 'parts' && change.props ? "the design's properties changed" : '',
  ].filter(Boolean);
  if (change.kind === 'design') return said.length ? `the design changed, ${said.join(', ')}` : 'the design changed';
  return said.length ? said.join(', ') : 'no parts changed';
}

/** The delta in words, with each new problem's id and title. */
function describeDelta(d: CheckDelta): string {
  const head = `Check: ${count(d.added.length, 'new problem')}, ${d.resolved.length} resolved, ${d.unchanged} as before.`;
  const lines = [
    ...d.added.map((p) => `+ ${p.id}: ${p.title}${p.parts.length ? ` (parts ${p.parts.join(', ')})` : ''}`),
    ...d.resolved.map((p) => `- ${p.id}: ${p.title}`),
  ];
  return [head, ...lines].join('\n');
}

/**
 * What the user's window shows: the parts selected (the last one picked is `active`), in edit mode the points, edges or
 * faces picked on one part (`elements`: left out or null means none; `selector` as the edit tools take it, `count` how
 * many it names), and the camera.
 */
export interface WindowView {
  selection: {
    parts: readonly number[];
    active: number | null;
    elements?: { part: number; mode: 'points' | 'edges' | 'faces'; selector: MeshElements; count: number } | null;
  };
  /** `fovDeg` the vertical field of view; `orthoHeight` the feet seen bottom to top when the view is orthographic, else null. */
  camera: { eye: Vec3; target: Vec3; up: Vec3; fovDeg: number; orthoHeight: number | null };
  /** The parts local view shows (the app's View › Local View, view state only); null or left out while it is off. */
  localView?: readonly number[] | null;
  /**
   * How the window draws (the app's View › As in Game, Form, Wireframe, X-Ray and Face Orientation, view state only); left out: solid.
   * render_view's as_user follows it, Form and X-Ray drawn as solid (Claude's renders see every part anyway).
   */
  display?: { readonly shading: 'solid' | 'wireframe' | 'game' | 'form'; readonly xray: boolean; readonly faceOrientation: boolean };
  /** What happens to the ship in the window's look As in Game (display.shading 'game'), as render_view's ship_state and alert; left out: at rest, nobody aboard. */
  ship?: { readonly state: ShipState; readonly alert: Alert | null };
  /**
   * The planes the tab's view is cut by (the app's floor view, height cut and clipping box, view state only), each
   * keeping the points p with normal·p ≤ offset, as RenderOptions.clip; left out: none. render_view's as_user follows it.
   */
  clip?: readonly { readonly normal: Vec3; readonly offset: number }[];
  /** The pictures the window's icon parts show (the app's Preferences › View setting); render_view's icon_parts defaults to it. Left out: 'drydock'. */
  iconParts?: 'drydock' | 'game';
  /** The step the guide panel has open, by its id; left out while the panel is closed. get_guide's index names it. */
  guideStep?: string;
}

/** An answer names at most this many changed parts by their display names; of more it has the numbers. */
const MOST_NAMED_CHANGED = 8;

/** What a trial of a list of edits found (tools/edits.ts): the design it ran on, the numbers it freed and gave to new parts, and what the caller called those it made. */
export interface Tried {
  readonly on: Design;
  readonly again: readonly number[];
  readonly called: ReadonlyMap<number, string>;
}

/** What the answer to a step says of its parts beyond its change: its edits, where it had some, and as Tried. */
interface StepTold {
  readonly given?: readonly Edit[];
  readonly again: readonly number[];
  readonly called?: ReadonlyMap<number, string>;
}

/**
 * The line an edit's answer starts with when live symmetry was involved: the parts it ran with, or the live parts a
 * call's own with_symmetry left out; null when neither.
 */
function liveSymmetryLead(ran: readonly number[], skipped: readonly number[], live: Companion['symmetry'], mirrored: ReadonlyMap<number, 'all' | 'some'> = new Map()): string | null {
  const parts = (ids: readonly number[]): string => (ids.length === 1 ? `Part ${ids[0]} has` : `Parts ${ids.slice(0, -1).join(', ')} and ${ids[ids.length - 1]} have`);
  if (skipped.length) {
    return `${parts(skipped)} live symmetry on, but this call has its own edit_with_symmetry, so it ran as given; check the ${skipped.length === 1 ? "part's" : "parts'"} halves.`;
  }
  if (!ran.length) return null;
  const how = ran.length === 1 ? ` (${liveSymmetryFeet(live[String(ran[0])]!)})` : '';
  const lines = [`${parts(ran)} live symmetry on${how}, so this ran with it.`];
  for (const [id, which] of mirrored) {
    const s = live[String(id)]!;
    const kept = halfName(s, s.keep), far = halfName(s, s.keep === 'positive' ? 'negative' : 'positive');
    const whose = mirrored.size > 1 ? ` of part ${id}` : '';
    lines.push(which === 'all'
      ? `The elements named${whose} are on the ${far} half, which is rebuilt from the ${kept} half, so their mirrors on the ${kept} half were edited (the move mirrored too), and the ${far} half follows.`
      : `Some elements named${whose} are on the ${far} half, which is rebuilt from the ${kept} half, so their mirrors on the ${kept} half were edited with the rest, and the ${far} half follows.`);
  }
  return lines.join('\n');
}

/** The lines of liveSymmetryLead for all the steps of one answer: a part named once, with its plane as its last step had it. */
function liveSymmetryLeads(steps: readonly Symmetric[]): string | null {
  const ran = new Set<number>(), skipped = new Set<number>();
  const live: Record<string, Companion['symmetry'][string]> = {};
  const mirrored = new Map<number, 'all' | 'some'>();
  for (const x of steps) {
    for (const id of x.followed.skipped) skipped.add(id);
    for (const id of x.followed.ran) {
      ran.add(id);
      live[String(id)] = x.live[String(id)]!;
    }
    for (const { part, all } of x.followed.mirrored) mirrored.set(part, all && mirrored.get(part) !== 'some' ? 'all' : 'some');
  }
  const lines = [liveSymmetryLead([...ran], [], live, mirrored), liveSymmetryLead([], [...skipped], live)].filter((x) => x !== null);
  return lines.length ? lines.join('\n') : null;
}

export { liveSymmetryFeet } from './live-mirror';


/** A name for a note or a tool's text (a design's, a file's, a group's): one short line, at most `max` characters. */
export function shortName(name: string, max = 80): string {
  const line = name.replace(/\s+/g, ' ').trim();
  return line.length > max ? `${line.slice(0, max - 3)}...` : line;
}

/** What Claude is told of joined faces that came apart. */
function facesApartLine(apart: readonly FacesApart[]): string {
  const parts = [...new Set(apart.map((a) => a.part))];
  const n = apart.reduce((s, a) => s + a.faces, 0);
  const shown = parts.slice(0, 20).join(', ') + (parts.length > 20 ? ` and ${parts.length - 20} more` : '');
  return `Another program changed the shape of ${parts.length === 1 ? `part ${shown}` : `parts ${shown}`}, so ${n === 1 ? '1 joined face there is' : `${n} joined faces there are`} separate triangles and quads again. joinFlatFaces([${parts.slice(0, 20).join(', ')}]) joins every flat area of one paint.`;
}

/**
 * The companion as its file holds it: the document's own with its 3D cursor, which the document keeps beside it,
 * outside the undo history. The same object for the same companion and cursor (withCursor), so it compares by identity.
 */
function fileCompanion(doc: DesignDocument): Companion {
  return withCursor(doc.companion as Companion, doc.cursor) as Companion;
}

/** The document's state as a mark, equal only for the same design and companion. The 3D cursor isn't in it. */
const markOf = (doc: DesignDocument): Mark => (doc as unknown as { readonly mark: Mark }).mark;

/**
 * The refusal for a tool call when the user opened another design in the window while the call waited: nothing was
 * applied to either design. The host can tell it from other refusals by its class.
 */
export class OpenedAnother extends ToolRefused {
  override name = 'OpenedAnother';
}

/** A resolved path as files are told apart: ignoring case on Windows. */
const fileKey = (abs: string): string => (process.platform === 'win32' ? abs.toLowerCase() : abs);

export class Session {
  /** The open design and its undo history, or null when none is open. */
  doc: DesignDocument | null = null;
  /** The document `open` made the open one, which this session lets go when it opens another; null once a host attached its own. */
  private openedHere: DesignDocument | null = null;
  /** The path the design was opened from or last saved to, as given to the tools; null for a new design. */
  path: string | null = null;
  /**
   * The SHA-256 of the design file as open_design read it or save_design last wrote it; null for a new design and for a
   * document a host attached (the app's own save guards its file). save_design refuses to write over that file when
   * it holds other bytes now, unless told to replace them.
   */
  fileHash: string | null = null;
  /** Each file the open design was opened from or saved to, copies too, resolved, with the hash of what was then in it (ownFile). */
  private readonly ownFiles = new Map<string, string>();
  /** The problems of the last check of the open design: the baseline for the next delta. */
  lastProblems: Problem[] = [];
  /**
   * The problems the last check listed, in the order it numbered them, and the design it checked. explain_problem takes a
   * number into this list; it is stale once the open design is another one. A check does not touch lastProblems.
   */
  listed: { readonly design: Design; readonly problems: readonly Problem[] } | null = null;
  /** The mark of the state that the file on disk holds: as opened or last saved. Null when no state counts as that. */
  saved: Mark | null = null;
  /** The last design the session checked, and its problems: a change that left the design as it was (a companion edit) needs no new check. */
  private checked: { readonly design: Design; readonly problems: Problem[] } | null = null;
  /**
   * Where the open design's companion file goes: companionPathOf the design's path, as the tools were given it; null for
   * a design with no file yet.
   */
  companionPath: string | null = null;
  /**
   * True when the companion file couldn't be read when the design was opened (its reading said readable: false, or the
   * file couldn't be read at all). The document's companion is then the empty one, and must never be written over that
   * file: save_design leaves it alone, and the companion edit tools are refused. It holds until another design is opened.
   */
  companionUnreadable = false;
  /** The block behind the design in its file, when what it holds can't be read (a newer Drydock's, say): each save puts it back as it is. */
  carried: Uint8Array | null = null;
  /** Whether the open design is a recovery copy that was made without its design's notes. */
  private bare = false;
  /** The copies of companions Drydock keeps on this PC; null for a host that keeps none. */
  copies: CompanionCopies | null = null;
  /** The ship file, resolved, whose copy on the PC is of the companion open now; null when it is of another, or there is none. */
  copyOf: string | null = null;
  /** The companion file was there when the design was opened (readable or not). */
  private companionRead = false;

  /** The layer files this session wrote since the design was opened, or loaded with the hash the design recorded for them (lower case): the only ones a save may replace. */
  readonly ownLayers = new Set<string>();
  /** Those of them this session made where no file was (StoreLayersOptions.made). */
  readonly madeLayers = new Set<string>();
  /** The fonts this session read, by hash: a save puts those the design names beside it. Any of them may be in a design opened later. */
  private readonly fonts = new Map<string, Uint8Array>();
  /** The textures the user was told keep their last sheet, as their layers can't be committed: said once for each. */
  readonly toldUncommitted = new Set<string>();

  /** What the user's window shows: null in the standalone server. The host sets it. */
  view: WindowView | null = null;
  /**
   * Downloads the pictures at `urls` once the user approves them (one list, a tick box a link) and adds them as
   * reference planes on `view`, all in one undo step; one line a link, added or why not. The app sets it: its main
   * process downloads, its page converts and stores. Null in the standalone server, which can't ask the user, so
   * add_reference_from_url is refused there.
   */
  fetchPictures: ((urls: readonly string[], view: ReferenceView) => Promise<string[]>) | null = null;
  /** The project folder the host gave (the app's `files` message), or null: the standalone server sets it from its root. */
  projectRoot: string | null = null;
  /** The edits the user made by hand since Claude's last call, for the next note. */
  readonly hand = new HandEdits();
  /**
   * Where the checks run when not here: the host sets it (the app's check worker). Null: `checked` in this thread, as
   * the standalone server does. Resolves with the check of the open design as it is when `checker` is called (the host
   * stamps the version then), not when it resolves: a caller reads the design before it awaits the check.
   */
  checker: ((o: { shapeNotes?: boolean }) => Promise<CheckResult>) | null = null;
  /** Where draw_picture's pictures are drawn when not here: the host sets it (the app's, a thread of their own for large ones). Null: in this thread. */
  drawer: ((picture: DrawnFrom, opts: { readonly preview?: number } | null) => Promise<DrawnPicture>) | null = null;
  /**
   * Whose step undo would take back (`'undo'`) or redo would bring back (`'redo'`), set by a host whose history is
   * shared with a user (the app); null otherwise, and the undo and redo answers name no one.
   */
  stepOwner: ((which: 'undo' | 'redo') => StepOwner) | null = null;
  /**
   * The check of the design an edit of this call was applied to, when it is not the baseline's design (a hand edit
   * landed while the call waited before applying): asked just before the apply, so it is of that design, and made the
   * baseline before the delta is measured. Null when the baseline is already of that design.
   */
  private applyBase: { readonly design: Design; readonly result: Promise<CheckResult> } | null = null;
  /** The design Claude last saw: the next hand-edit note is measured from it. */
  private seen: Design | null = null;
  /** A save settled the design in place since `seen`, which it couldn't move: see savedInPlace. */
  private settledSinceSeen = false;
  /** Set by attach: the next note starts by saying another design was opened. */
  private opened = false;
  /** A call was answered on the open design (takeHandNote ran, or Claude opened it): a design nobody read can be swapped without a note. */
  private told = false;
  /**
   * The document the tool call running now started on, set by a host whose user can open another design while a call
   * waits (the app); null otherwise. The call works on it to its end, and its files go beside `callPath`. Once another
   * document is open a change is refused (OpenedAnother), as the call's own design is gone and the other isn't its.
   */
  callDoc: DesignDocument | null = null;
  /** The file callDoc had as the call began; null for none. */
  callPath: string | null = null;
  /**
   * The call running now has changed its design (the session sets it when it applies a change; the host may too, and
   * clears it at the start of each call). What it goes on to change then isn't refused.
   */
  callChanged = false;
  /** The cameras render_view keeps under a name (tools/see/cameras.ts): for the session, whatever design is open. */
  readonly cameras = new Map<string, CustomView | ViewName>();
  /** The ship before the last step that changed it, for render_view's before_after; null since another design was opened. */
  lastChange: { readonly before: Pair; readonly what: string; readonly changed: readonly number[] } | null = null;
  /** The hulls known to be open, whose joins aren't looked at: as the last check found them, and what edits opened since. */
  readonly openHulls = new Set<number>();
  /** The edits of the running call's step, as given: what says that a part was deleted, whose id may be given again. */
  lastEdits: readonly Edit[] = [];
  /** The offers for room on the palette that the running call was given (make-room.ts). */
  makeRoom: readonly string[] = [];

  /**
   * `docOptions` go to each DesignDocument a tool makes. A long-running host passes onListenerError (the MCP server logs
   * it to stderr), since without one a throwing change listener ends the process.
   */
  constructor(readonly files: FileAccess, readonly docOptions: DocumentOptions = {}) {}

  /**
   * The design's folder (the folder of `path`), else projectRoot, else null: where a relative path counts from in every
   * tool but open_design and save_design (rootedFiles' `beside`). After an open, `attach` leaves `path` null
   * until main's `meta` arrives, so for that moment this is the project root; nothing writes there in that moment.
   */
  designFolder(): string | null {
    // The tools and the app keep `path` in full; one set otherwise is from the project folder.
    const path = this.shipPath;
    if (path !== null) return dirname(this.projectRoot === null ? resolve(path) : resolve(this.projectRoot, path));
    return this.projectRoot;
  }

  /** The full path of `file`, which the design names from its folder ('references/top.png'): what an answer calls it. */
  fullPath(file: string): string {
    const folder = this.designFolder();
    return folder === null ? file : resolve(folder, file);
  }
  /** The full path of the file that `path` was read at; as given where it can't be told anymore (the file went since), as the answer it is for stands all the same. */
  async readPath(path: string): Promise<string> {
    try {
      return (await this.files.locate?.(path)) ?? path;
    } catch {
      return path;
    }
  }

  /**
   * The open design's texture sources: the PNGs its texture list names in the textures folder beside it (the project
   * folder's when it was never saved, as add_texture places them), read through FileAccess; none without a folder.
   */
  async surfaceSourcesNow(): Promise<Map<string, Uint8Array>> {
    const doc = this.requireDoc('edit');
    const folder = this.designFolder();
    if (folder === null) return new Map();
    // surfaceSources takes the design's path and reads beside it.
    return surfaceSources(this.files, join(folder, 'design.SoH'), surfaceOf(doc.design as never, doc.companion as never));
  }

  /**
   * Reads the open design's paint layers from its textures folder, one file at a time, with no undo step, and gives what the
   * user should know of them: files that are missing, can't be used, or aren't the ones the design has on record. open_design calls it, so every later edit and save has them; in the
   * app the window loads them instead, as main keeps the record of what it may replace.
   */
  async loadLayers(): Promise<string[]> {
    const doc = this.requireDoc('open_design');
    // The path as the tools were given it: the file access takes a relative one from its own root.
    const folder = this.path === null ? this.projectRoot : dirname(this.path);
    // As the design recorded them when it was opened: loading changes no record.
    const records = folder === null ? [] : layerRecords(doc.companion as never).filter((l) => inTextureFolder(l.file));
    if (folder === null || !records.length) return [];
    const recorded = new Map(records.map((l) => [l.file, l.sha256]));
    const trouble: LayerTrouble[] = [], older: string[] = [];
    const load = (files: Record<string, LayerBytes>): void => {
      const read = questions.loadLayers(doc, files);
      this.follow(read.became);
      for (const file of read.loaded) {
        const bytes = files[file];
        if (bytes instanceof Uint8Array && recorded.get(file) === hashOf(bytes)) this.ownLayers.add(file.toLowerCase());
      }
      trouble.push(...read.trouble);
      older.push(...read.older);
    };
    let bytes = 0;
    for (const { file } of records.slice(0, MAX_LAYER_FILES)) {
      let got: LayerBytes = 'many';
      if (bytes < MAX_LAYER_FILE_BYTES) {
        got = await this.files.read(join(folder, file), { maxBytes: MAX_ONE_LAYER_BYTES }).catch(() => 'missing' as const);
        if (typeof got !== 'string') bytes += got.length;
      }
      load({ [file]: got });
    }
    const rest = records.slice(MAX_LAYER_FILES);
    if (rest.length) load(Object.fromEntries(rest.map((l) => [l.file, 'many' as const])));
    return layerNotes(trouble, older);
  }

  /** Reads the fonts the open design names from its textures folder and gives them to the core: what the user should know of those that aren't there. */
  async loadFonts(): Promise<string[]> {
    const doc = this.requireDoc('open_design');
    const folder = this.path === null ? this.projectRoot : dirname(this.path);
    const named = fontsNamed(writeCompanion(doc.companion as never)).filter((f) => !this.fonts.has(f.sha256));
    if (!named.length) return [];
    const got = folder === null ? [] : await readFonts(named, (file) => this.files.read(join(folder, file), { maxBytes: FONT_MAX_BYTES }));
    for (const f of got) this.keepFont(f.sha256, f.bytes);
    const missing = named.filter((f) => !this.fonts.has(f.sha256));
    return missing.length ? [fontsMissingNote(missing, folder)] : [];
  }

  /** A font for the open design's texts and styles, from the file at `path`: how a recipe names it. The next save puts it in the textures folder. */
  async takeFont(path: string): Promise<FontNamed> {
    const bytes = await this.files.read(path, { maxBytes: FONT_MAX_BYTES });
    const got = tryFont(bytes);
    if ('why' in got) throw new ToolRefused(`${await this.readPath(path)}: ${got.why}`);
    this.fonts.set(got.sha256, bytes);
    return { file: fontFileFor(path.split(/[\\/]/).pop()!), sha256: got.sha256 };
  }

  private keepFont(sha256: string, bytes: Uint8Array): void {
    try {
      giveFont({ sha256, bytes });
      this.fonts.set(sha256, bytes);
    } catch {
      // No font the core can read: it counts as not there.
    }
  }

  /** Puts the fonts that `companionText` names beside `target`, before the design is written there. */
  storeFonts(target: string, companionText: string | null): Promise<FontsStored> {
    const from = this.designFolder();
    const read = async (path: string): Promise<Uint8Array | null> => this.files.read(path, { maxBytes: FONT_MAX_BYTES }).catch(() => null);
    const named = fontsNamed(companionText);
    const bytesOf = async (sha256: string): Promise<Uint8Array | null> => {
      const f = named.find((x) => x.sha256 === sha256);
      return this.fonts.get(sha256) ?? (from === null || f === undefined ? null : await read(join(from, f.file)));
    };
    return storeFonts(dirname(target), named, bytesOf, {
      hashAt: (path) => this.files.read(path, { maxBytes: FONT_MAX_BYTES }).then(hashOf, (e: unknown) => (e instanceof FileRefused && e.missing ? null : '')),
      place: (path, bytes) => this.files.writeNew(path, bytes),
    });
  }

  /** A prop library's own layer files, for LibraryInput's `layers`, from the textures folder beside `file`; its fonts go to the core and to the next save. */
  async libraryLayers(file: string, companion: LibraryInput['companion']): Promise<Record<string, Uint8Array>> {
    const text = companion.surface === undefined ? null : writeCompanion(companion as never);
    const { layers, fonts } = await libraryFiles(companion, text, (f) => this.files.read(join(dirname(file), f), { maxBytes: MAX_ONE_LAYER_BYTES }));
    for (const f of fonts) this.keepFont(f.sha256, f.bytes);
    return layers;
  }

  /** True when the open design differs from the one opened or last saved (an undo back to it counts as no change). */
  get unsaved(): boolean {
    return this.doc !== null && markOf(this.doc) !== this.saved;
  }

  /** States changed in place by what is on disk (a layer's file read, a file's new name), by their marks before and now: a saved one stays saved. */
  follow(became: readonly (readonly [Mark, Mark])[]): void {
    this.saved = became.find(([was]) => was === this.saved)?.[1] ?? this.saved;
  }

  /** The design the tools work on: in a call the one it began with, else the open one. */
  get ship(): DesignDocument | null {
    return this.callDoc ?? this.doc;
  }
  /** That design's file; null for none. */
  get shipPath(): string | null {
    return this.callDoc === null ? this.path : this.callPath;
  }

  /** The document of `ship`; refuses, naming `tool`, when no design is open. */
  requireDoc(tool: string): DesignDocument {
    if (!this.ship) throw new ToolRefused(`${tool}: no design is open; open one with open_design or start one with new_design`);
    return this.ship;
  }

  /** requireDoc for a change, or for a file only a change needs: refused once the user opened another design in the middle of the call. */
  requireOpen(tool: string): DesignDocument {
    if (this.callDoc !== null && this.doc !== this.callDoc && !this.callChanged) throw this.openedAnother();
    return this.requireDoc(tool);
  }

  /**
   * The refusal for a call when the user opened another design while it waited; it names the design open now. `wrote`
   * is a file the call had already written (an image): it stays, and the refusal says where.
   */
  openedAnother(wrote?: string): OpenedAnother {
    const done = wrote === undefined ? 'so nothing was done.' : `so nothing was done to the design. The image was already written and stays at ${wrote}.`;
    return new OpenedAnother(`The user opened another design in this window, ${done} Call get_design_summary to see it. The design open now is ${this.openName()}.`);
  }

  /** The open design's name for a note: its file's name, else the design's own name, else Untitled. */
  private openName(): string {
    const doc = this.doc;
    if (this.path !== null) return shortName(baseName(this.path));
    return doc?.design.name ? shortName(doc.design.name) : 'Untitled';
  }

  /**
   * Makes `doc` the open design, from `path` (null for a new design), with its check as the baseline. `companion` is the
   * companion's text as read from the design's file, or from the file beside an older one (text null: there is none); left out,
   * the design has none. `block`: the bytes it was read from inside the file, kept as they are when they can't be used. `bare`: a recovery copy made without its design's notes, so no file is to blame. A companion text is read with the design at hand (inside.takeIn) and the document is made again with it, under this
   * session's docOptions, so `doc` must be a fresh document with no history. A companion read as unreadable leaves the
   * document's companion empty and marks it (companionUnreadable). Returns the check's problems and the reading's
   * warnings, each starting with the companion file's path.
   */
  open(doc: DesignDocument, path: string | null, companion?: { text: string | null; unreadable?: string; block?: Uint8Array | null; bare?: boolean }): { problems: readonly Problem[]; warnings: string[] } {
    const companionPath = path === null ? null : companionPathOf(path);
    const fileName = companionPath === null ? 'the companion file' : companion?.block || companion?.bare ? path! : companionPath;
    let warnings: string[] = [];
    let unreadable = false;
    let opened = doc;
    if (companion?.unreadable !== undefined) {
      // The file is there but couldn't be read at all: as unreadable, so it is never written over.
      unreadable = true;
      warnings = [`${fileName}: ${companion.unreadable}`];
    } else if (companion?.text != null) {
      const read = op('inside.takeIn', { design: doc.design as never, text: companion.text });
      unreadable = !read.readable;
      warnings = read.warnings.map((w) => `${fileName}: ${w}`);
      if (read.facesApart.length) warnings.push(facesApartLine(read.facesApart));
      if (read.readable) opened = new DesignDocument(read.design as unknown as ConstructorParameters<typeof DesignDocument>[0], { ...this.docOptions, companion: read.companion as unknown as DocumentOptions['companion'] });
      warnings.push(...misplacedNotes(opened.design, opened.companion as never));
    }
    const problems = [...checked(opened.design).problems];
    // Whoever opens a document closes it: the one this call made without the companion, and the one open before.
    if (opened !== doc) questions.close(doc);
    if (this.openedHere !== null && this.openedHere !== opened) questions.close(this.openedHere);
    this.openedHere = opened;
    this.doc = opened;
    this.path = path;
    this.fileHash = null;
    this.lastChange = null;
    this.openHulls.clear();
    this.ownFiles.clear();
    this.saved = markOf(opened);
    this.lastProblems = problems;
    this.checked = { design: opened.design, problems };
    this.companionPath = companionPath;
    this.companionUnreadable = unreadable;
    this.carried = unreadable ? (companion?.block ?? null) : null;
    this.bare = companion?.bare === true;
    this.copyOf = null;
    this.companionRead = companion !== undefined && (companion.text !== null || companion.unreadable !== undefined);
    this.ownLayers.clear();
    this.madeLayers.clear();
    this.toldUncommitted.clear();
    this.listed = null;
    this.seen = opened.design;
    this.settledSinceSeen = false;
    this.hand.clear();
    this.opened = false;
    this.told = true; // Claude opened it, so it knows this design
    return { problems, warnings };
  }

  /**
   * Makes `doc` (another owner's document, used as it is: no copy) the open design. `path` is as for open(). Runs no
   * check: the host gives the baseline with setBaseline. Sets the design Claude last saw to this one, empties `hand`
   * (nothing carried) and, when another design was open before, marks that a design was opened, so the next note
   * starts with it. The first attach (nothing open yet) marks nothing: there is no design before it.
   */
  attach(doc: DesignDocument, path: string | null, o: { companionUnreadable: boolean }): void {
    // "Another design" only when Claude had a call answered on the one open before and this is another document. The app
    // opens an empty placeholder as it starts, then the start-up design: Claude never saw the placeholder.
    if (doc !== this.doc) {
      this.opened = this.opened || (this.doc !== null && this.told);
      this.told = false;
    } else this.opened = false;
    if (doc !== this.openedHere) this.openedHere = null;
    this.doc = doc;
    this.path = path;
    this.fileHash = null;
    this.lastChange = null;
    this.openHulls.clear();
    this.ownFiles.clear();
    this.saved = markOf(doc);
    this.lastProblems = [];
    this.checked = null;
    this.listed = null;
    this.companionPath = path === null ? null : companionPathOf(path);
    this.companionUnreadable = o.companionUnreadable;
    this.carried = null;
    this.bare = false;
    this.copyOf = null;
    // The host read the companion file, if any; a companion that isn't empty, or one that couldn't be read, came from one.
    this.companionRead = o.companionUnreadable || writeCompanion(fileCompanion(doc)) !== writeCompanion(EMPTY_COMPANION);
    this.seen = doc.design;
    this.settledSinceSeen = false;
    this.hand.clear();
  }

  /** The problems the next delta is measured against (and the design they are of): the host calls it at the start of each tool call. */
  setBaseline(design: Design, problems: readonly Problem[]): void {
    const list = [...problems];
    this.lastProblems = list;
    this.checked = { design, problems: list };
  }

  /** Whether the session may still read `x`, a design or a companion of the open document: a host lets go of no other it was shown before. */
  holds(x: object): boolean {
    return [this.seen, this.checked?.design, this.listed?.design, this.applyBase?.design, this.lastChange?.before.design, this.lastChange?.before.companion].includes(x as never) || this.hand.holds(x);
  }

  /**
   * The note for Claude about hand edits since its last call, or null; then the design now is the one it last saw.
   * Call once at the start of each tool call. After an attach it starts by naming the design that was opened, unless
   * `withoutOpened` (the call's own answer already says so, as an OpenedAnother refusal does); the mark is cleared either way.
   */
  takeHandNote(o: { withoutOpened?: boolean } = {}): string | null {
    const doc = this.doc;
    const lines: string[] = [];
    if (this.opened && doc && o.withoutOpened !== true) {
      lines.push(`The user opened another design in this window: ${this.openName()}. Work from that design; nothing from the one before it carries over.`);
    }
    if (doc && this.seen) {
      const note = this.hand.note(this.seen, doc.design, { headsFromEntries: this.settledSinceSeen });
      if (note !== null) lines.push(note);
    }
    this.seen = doc?.design ?? null;
    this.settledSinceSeen = false;
    this.hand.clear();
    this.opened = false;
    this.told = doc !== null;
    return lines.length ? lines.join('\n') : null;
  }

  /**
   * `design` is the one Claude last saw (call when a tool call ends): the design as Claude's own last step of the call
   * left it, or as it was when the handler began when the call made no step. Not the design now: a hand edit can land
   * while the handler waits for its own check, and it must reach the next note. It sets only what was seen. Hand edits
   * recorded before one of Claude's steps in the same call are under that step: the host calls `hand.carry()` at each
   * of Claude's steps, and the next note reports them from their own records.
   */
  markSeen(design: Design): void {
    this.seen = design;
  }

  /**
   * A save changed the design in place (the measured hull volume settled, paint committed): the user made no change.
   * When Claude had seen the design from before, it has seen this one too, so the next note says nothing of it.
   */
  savedInPlace(before: Design, after: Design): void {
    if (this.seen === before) this.seen = after;
    // Claude saw an older design (a hand change came between): the next note takes the properties from the hand edits.
    else this.settledSinceSeen = true;
  }

  /** The open design's check, through `checker` when there is one. Every tool that needs the problems calls this; none calls allChecks itself. */
  checkNow(o: { shapeNotes?: boolean } = {}): Promise<CheckResult> {
    const doc = this.ship;
    if (!doc) return Promise.reject(new ToolRefused('check: no design is open; open one with open_design or start one with new_design'));
    // The host's checker has the open design only.
    if (this.checker && doc === this.doc) return this.checker(o);
    try {
      return Promise.resolve(checked(doc.design, o));
    } catch (e) {
      return Promise.reject(e);
    }
  }

  /**
   * The checks of a design that is not the open one (a dry run's "after"), run here: the host's checker works on the open
   * design only. Tools that compare a trial design with the open one call this and checkNow, never allChecks.
   */
  checkTrial(design: Design): Promise<CheckResult> {
    try {
      return Promise.resolve(checked(design));
    } catch (e) {
      return Promise.reject(e);
    }
  }

  /**
   * What save_design writes beside the design: the companion file's text, or null with the reason none is written. None
   * is written when the companion file was unreadable at open (it must not be written over, nor copied as empty), or when
   * the companion is empty and no companion file was there at open.
   */
  companionToSave(): { text: string } | { text: null; why: 'unreadable' | 'empty' } {
    const doc = this.requireDoc('save');
    if (this.companionUnreadable) return { text: null, why: 'unreadable' };
    // With the joined faces of the design, which no companion has.
    const text = op('inside.beside', { design: doc.design as never, companion: fileCompanion(doc) as never });
    if (!this.companionRead && text === writeCompanion(EMPTY_COMPANION)) return { text: null, why: 'empty' };
    return { text };
  }

  /**
   * Whether `path` leads to the companion file this design's companion came from: the one read at open, or the one
   * last written. Compared by where the paths lead (FileAccess.sameFile), so "./A.drydock.json" and "A.drydock.json"
   * are one file. False when there was no such file.
   */
  ownCompanionAt(path: string): boolean {
    return this.companionRead && this.companionPath !== null && this.files.sameFile(path, this.companionPath);
  }

  /**
   * Records that the open design was saved to `path`, which becomes the design's path. `companionWritten` says whether
   * the companion went with it: true when its file was written, or when it had nothing to write (companionToSave gave
   * null); false when the write failed, so the design still counts as unsaved. `saved`: the state in the file, when an
   * edit may have come since.
   */
  savedTo(path: string, companionWritten = true, saved: Mark | null = markOf(this.requireDoc('save'))): void {
    this.path = path;
    this.saved = companionWritten ? saved : null;
    if (!this.companionUnreadable) {
      this.companionPath = companionPathOf(path);
      // The file is there now, so a later save writes it even once the companion is empty again.
      if (companionWritten && this.companionToSave().text !== null) this.companionRead = true;
    }
  }

  /** The hash of what this design last left in, or was opened from, the file at `abs` (resolved); null when it is none of its own. */
  ownFile(abs: string): string | null {
    return this.ownFiles.get(fileKey(abs)) ?? null;
  }
  keepOwnFile(abs: string, sha256: string): void {
    this.ownFiles.set(fileKey(abs), sha256);
  }

  /** Refuses a companion change while the companion file is unreadable. */
  private refuseUnreadableCompanion(): void {
    const why = this.companionRefusal();
    if (why !== null) throw new ToolRefused(why);
  }

  /** Why the companion can't be changed, or null: while its file is unreadable, a change could never be saved without writing over that file. */
  companionRefusal(): string | null {
    if (!this.companionUnreadable) return null;
    return (
        this.carried !== null
          ? `What Drydock keeps inside ${this.path ?? "the design's file"} couldn't be read, most likely because a newer Drydock wrote it, so station sets, probes, reference pictures and live symmetry can't be changed here: that would write over it. Open the design with the newer Drydock.`
          : this.bare
          ? "This recovery copy was made without the names, rooms and notes of its design, because Drydock couldn't read them, so station sets, probes, reference pictures and live symmetry can't be changed in it."
          : `${this.companionPath ?? 'The companion file'} couldn't be read when the design was opened, so station sets, probes, reference pictures and live symmetry can't be changed: saving them would write over that file. Fix or remove the file, then open the design again.`
    );
  }

  /**
   * Applies the companion edit as one undo step (commandOfCompanionEdit) and reports it as edit() does. Refused while
   * the companion file is unreadable: the edit could never be saved without writing over that file.
   */
  async companionEdit(edit: CompanionEdit): Promise<ToolResult> {
    const doc = this.requireOpen('edit');
    this.refuseUnreadableCompanion();
    const cmd = commandOfCompanionEdit(edit);
    const before = this.pairNow(doc);
    this.baselineAt(before.design);
    const change = doc.apply(cmd);
    if (doc.design === before.design && (doc.companion as unknown) === before.companion) {
      this.applyBase = null;
      const warnings = change.notes?.length ? { warnings: change.notes.map(claudeWords) } : {};
      return { text: `${cmd.label}: nothing changed, so no undo step was added.`, delta: checkDelta(this.lastProblems, this.lastProblems), ...warnings };
    }
    this.callChanged = true;
    // It can change parts too, by what follows a step: the other side of a form, a room's twin.
    return this.recheck(cmd.label, change, before);
  }

  /**
   * A function that puts in a list of edits the source images those that redraw a picture draw from (the textures
   * folder's, and the game's own for a texture whose layers begin from one), as the design and companion are now. The
   * files are read here; the function itself reads nothing, so a script can use it while it runs.
   */
  async sourcesForEdits(): Promise<(given: Edit[]) => Edit[]> {
    const read = await this.surfaceSourcesNow();
    const { design, companion } = this.requireDoc('edit');
    return (given) => {
      if (!needsSources(given)) return given;
      const all = new Map(read);
      for (const [id, png] of librarySources(given, design, surfaceOf(design as never, companion as never))) all.set(id, png);
      return withSources(given, all);
    };
  }

  /**
   * Applies `edits` as one undo step named `label` (commandOfEdits), checks the design again, and reports what changed
   * and the delta against the last check, which this check then replaces. A refused edit throws the core's error
   * naming the edit ("edit 2 (deletePart): ..."), with the design, its history and the baseline unchanged.
   * Asynchronous because the check may run elsewhere (checkNow): the edit is applied at once, in this call's first turn,
   * and only the result waits for the check. A check that fails leaves the edit and its undo step standing (recheck).
   *
   * `o.companion`: a companion edit applied after the edits in the same command, so both are one undo step and a
   * refusal of either leaves the design and the companion as they were (the host's rule for a hand "Make symmetric
   * now", through api.commandWithCompanion as CheckHost does). Refused, as companionEdit is, while the companion file is unreadable.
   */
  async edit(label: string, given: Edit[], o: { companion?: CompanionEdit; tried?: Tried } = {}): Promise<ToolResult> {
    // The edits that redraw a picture get the texture list's source images, read through FileAccess before anything
    // else is worked out (Surface A Task 3); the rest of the edit is applied in one turn, as before.
    const edits = needsSources(given) ? (await this.sourcesForEdits())(given) : given;
    const doc = this.requireOpen('edit');
    if (o.companion !== undefined || edits.some((e) => (e?.op as string) === 'setPartName')) this.refuseUnreadableCompanion();
    const before = doc.design;
    if (o.tried && o.tried.on !== before) throw new ToolRefused('The user changed the design by hand while this call was worked out, so nothing was done. Send it again.');
    for (const e of edits) refuseOnKeptRoom({ design: before, companion: doc.companion }, e);
    // Live symmetry (the companion's symmetry entries): the edits on a part with it on run inside one withSymmetry, as
    // the user's own edits do, and the answer says so first. Elements named on the far half, which the rebuild
    // replaces, are mirrored onto the kept half first, as the page mirrors a pick there. Edits on a linked copy then
    // run inside one withLinked, so every copy changes with it (handEdits, the page's own rule); the notes name them.
    this.baselineAt(before);
    const companion = doc.companion;
    let made: ReturnType<typeof questions.edit>;
    try {
      made = questions.edit(doc, label, afterRoom(this.makeRoom, edits), o.companion);
    } catch (e) {
      throw withOffers(e, before, companion as never, edits);
    }
    const { change, symmetric } = made;
    this.lastEdits = edits;
    const told = { given: edits, again: o.tried?.again ?? againByName(edits, idsOf(change).changed), called: o.tried?.called };
    return this.said(label, { design: before, companion }, change, [symmetric], told);
  }

  /**
   * edit() for edits already made into steps (questions.step), run in turn as one undo step: a script's, each made on
   * the design and companion its trial had then. Nothing here is awaited before they are applied. `again`: the numbers
   * they free and give to new parts.
   */
  async applySteps(label: string, steps: readonly Step[], again: readonly number[] = []): Promise<ToolResult> {
    const doc = this.requireOpen('edit');
    const before = doc.design;
    const was = this.pairNow(doc);
    this.baselineAt(before);
    this.lastEdits = steps.flatMap((x) => x.given);
    return this.said(label, was, questions.applySteps(doc, label, steps), steps, { given: this.lastEdits, again });
  }

  /** The result of a step on the design `before`, with what live symmetry did in front. */
  private async said(label: string, before: Pair, change: ChangeEvent, symmetric: readonly Symmetric[], told: StepTold): Promise<ToolResult> {
    const result = await this.applied(label, before, change, told);
    const lead = liveSymmetryLeads(symmetric);
    return lead === null ? result : { ...result, text: `${lead}\n${result.text}` };
  }

  /**
   * edit() for a tool that also writes files, all or nothing: the edits are worked out first (a refused edit changes
   * nothing), then `write` runs, and only once it has succeeded is the result applied as the undo step. So a write that
   * fails leaves the design, its history (redo too) and the baseline as they were. The tool checks the paths it will
   * write with files.check before it reads or works out anything, so a path it may not write is refused first.
   */
  async editThenWrite(label: string, edits: Edit[], write: () => Promise<void>): Promise<ToolResult> {
    const doc = this.requireOpen('edit');
    const apply = questions.prepared(doc, label, edits);
    await write();
    // The user may have opened another design while the files were written: then nothing is applied.
    this.requireOpen('edit');
    const atApply = this.pairNow(doc);
    this.baselineAt(atApply.design);
    return this.applied(label, atApply, apply());
  }

  /**
   * Call in the same turn as an apply, just before it, with the design it applies to: when the baseline is of another
   * design (the user changed it by hand while the call waited before applying), the check of this one is asked now, so
   * the delta is the call's own change and not the hand edit's too. The answer is taken in recheck.
   */
  baselineAt(design: Design): void {
    this.applyBase = null;
    if (this.checked === null || this.checked.design === design || this.doc?.design !== design) return;
    const result = this.checkNow();
    result.catch(() => {}); // recheck handles it; one never taken must not be an unhandled rejection
    this.applyBase = { design, result };
  }

  /** The result of applying an undo step named `label` to the design `before`. */
  private applied(label: string, before: Pair, change: ChangeEvent, told?: StepTold): Promise<ToolResult> {
    const doc = this.requireDoc('edit');
    // Edits of the companion alone say so whether or not they changed any of it.
    if (doc.design === before.design && !(change.kind === 'companion' ? change.keys : change.companion)?.length) {
      this.applyBase = null;
      // An edit that changed nothing may still say why (mergeByDistance's "no points were closer than").
      const warnings = change.notes?.length ? { warnings: change.notes.map(claudeWords) } : {};
      return Promise.resolve({ text: `${label}: nothing changed, so no undo step was added.`, delta: checkDelta(this.lastProblems, this.lastProblems), ...warnings });
    }
    this.callChanged = true;
    return this.recheck(label, change, before, false, told);
  }

  /** The design and companion of a document as they are now. */
  pairNow(doc: DesignDocument): Pair {
    return { design: doc.design as Design, companion: doc.companion as unknown as Companion };
  }

  /**
   * Checks the open design again after `change` (an edit, an undo or a redo), makes the check the new baseline, and
   * reports the change and the delta, headed by `what`. The parts it added or changed are the change's own ids (a
   * design-level change from the core carries them too). The check is checkNow, asked in this call's first turn. When
   * it fails the change stands, the text says the check didn't finish and why, there is no delta, and the baseline is
   * left as it was. `before`: the ship before the change, for what it did to the joins (join-words.ts) and for before_after; left out, neither is told. `back`: an undo or a redo. `told`: what its answer says of the parts beyond the change.
   */
  async recheck(what: string, came: ChangeEvent, before: Pair | null = null, back = false, told: StepTold = { again: [] }): Promise<ToolResult> {
    const doc = this.requireDoc('check');
    const change = withAgain(came, told.again);
    // Asked before anything is awaited: both ships are at hand now.
    let joins = '';
    if (before !== null && before.design !== doc.design) {
      const ids = idsOf(change);
      this.lastChange = { before, what, changed: [...ids.added, ...ids.changed] };
      // The parts whose faces a deletion took, so that one left open is told.
      const cut = (told.given ?? []).flatMap((e) => (e?.op === 'deleteElements' && Array.isArray(e.args) ? [e.args[0] as number] : []));
      joins = joinLines(before, this.pairNow(doc), back, { cut, open: this.openHulls, touched: this.lastChange.changed });
      joins += filledLines(before, this.pairNow(doc), told.given ?? []);
    }
    const base = this.applyBase;
    this.applyBase = null;
    let staleBase = false;
    if (base !== null) {
      try {
        this.setBaseline(base.design, (await base.result).problems);
      } catch {
        // The delta is then measured from the earlier baseline, which the user's hand edits since are not in.
        staleBase = true;
      }
    }
    const ids = idsOf(change);
    const [added, changed] = [[...ids.added], [...ids.added, ...ids.changed]];
    // A companion change carries notes too (Make Prop's and Update Prop's: the parts joining and leaving a prop).
    const notes = [...(change.notes ?? []), ...(change.kind === 'companion' ? [] : (change.told ?? []))];
    const warnings = notes.length ? { warnings: notes.map(claudeWords) } : {};
    const nameOf = (id: number): string | null => partName(doc.companion as never, id);
    // The one part that a call by itself changed is the one the caller named.
    const known = !back && (told.given?.length ?? 1) === 1 && ids.changed.length === 1 && !added.length && !ids.removed.length;
    const said = [
      `${what}: ${describeChange(change)}.`,
      newParts(added, (id) => nameOf(id) ?? told.called?.get(id) ?? null),
      partsLine('Gone', ids.removed, (id) => (before === null ? null : partName(before.companion as never, id))),
      // The names of many would drown the rest.
      known ? '' : partsLine('Changed', ids.changed, ids.changed.length > MOST_NAMED_CHANGED ? undefined : nameOf),
      told.again.length ? `${told.again.length === 1 ? `Number ${told.again[0]} was given out again: it is a new part` : `Numbers ${told.again.join(', ')} were given out again: they are new parts`} now.` : '',
    ].filter(Boolean).join(' ');
    // The checks read the design alone, so a change that left it as it was (a companion edit) keeps the last check.
    const design = doc.design;
    let problems: Problem[];
    if (this.checked?.design === design) problems = this.checked.problems;
    else {
      try {
        problems = [...(await this.checkNow()).problems];
      } catch (e) {
        // The edit stands, with its undo step; the baseline is left as it was.
        const reason = e instanceof Error ? e.message : String(e);
        return { text: `${said}\nThe check didn't finish (${reason}), so what it found isn't known. Call check to try again.${joins}`, changed, added, ...warnings };
      }
    }
    const delta = checkDelta(this.lastProblems, problems);
    this.lastProblems = problems;
    this.checked = { design, problems };
    const stale = staleBase ? '\nThe user changed the design by hand while this call waited, and the check before your change did not finish, so the problems above may include ones from their change.' : '';
    return { text: `${said}\n${describeDelta(delta)}${joins}${stale}`, changed, added, delta, ...warnings };
  }
}

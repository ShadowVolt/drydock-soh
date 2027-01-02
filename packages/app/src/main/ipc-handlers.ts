// SPDX-License-Identifier: MIT
// What main does for each bridge call, one tab at a time. Each tab (a page with one design) has its own FileGuard (the
// open file and its watch) and PathGrants (what it may read and write); each window keeps the project folder its tabs
// share. Every path the page sends is checked against that tab's grants; only main changes the grants, from dialogs it
// showed or files it opened itself. No Electron here beyond types: main.ts passes the dialogs, windows and tab model
// in, and the tests pass their own.
import type { IpcMain, IpcMainEvent, IpcMainInvokeEvent } from 'electron';
import { existsSync, promises as fsp } from 'node:fs';
import { readFile, rm, stat } from 'node:fs/promises';
import { basename, dirname, isAbsolute, join, resolve } from 'node:path';
import { libraryIdOfText, readCompanion } from '@drydock-soh/core/api';
import { op } from '@drydock-soh/core-rs';
import { companionPathOf, hashOf, splitSoh, withBlock, withCompanion, type CompanionCopies, type FontGiven, type TakenOut } from '@drydock-soh/tools';
import { FURNITURE_REF,
  CHANNELS,
  type ClipData,
  type DocumentState,
  type FetchedPicture,
  type LibraryRead,
  type SentRoom,
  type TakenRoom,
  type NotesCopy,
  type OpenResult,
  type OutsideNews,
  type OutsideRead,
  type PageReady,
  type ProjectInfo,
  type Question,
  type SavedCharacter,
  type Settings,
  type SettingsPatch,
  type Units,
  type WriteResult,
} from '../shared/ipc';
import type { CompanionTexts } from '@drydock-soh/core-rs';
import type { SaveWritten } from '../shared/doc-protocol';
import type { ModelMenuState } from '../shared/model-menus';
import { isDoorSelection } from '../shared/door-menu';
import { isGearSelection } from '../shared/gear-menu';
import { isTurretSelection } from '../shared/turret-menu';
import { interiorMenuStateOf } from '../shared/interior-menu';
import { propMenuStateOf } from '../shared/prop-menu';
import { MAX_ASSET_PACK_BYTES, MAX_PACK_FILES } from '../shared/mods/limits';
import type { ActionId } from '../shared/keys';
import { saveReason, TEXT } from '../shared/text';
import { blockAt, companionData, companionFor, insideFor, isNewer, isUnreadOne, keepGone, retireCompanion, type CompanionData, type Inside } from './companion-files';
import { copyReferences, MAX_REFERENCE_BYTES, readReferenceHandler, referenceFilesOf, referenceFolderOf, storeReferenceHandler } from './references';
import { FontKeep, fontsFor, layerFilesOf, layerHashesOf, layersToWrite, takeFont, writeFonts, writeLayerFiles, type PickedFont } from './layer-files';
import { copyTexturesForSaveAs, placeTextureHandler, PlacedTextures, textureFolderOf, textureFilesOf, textureSourcesHandler, writeUnsavedSources } from './texture-files';
import { systemSaid, watchTextures, writeFileAtomic, type FileGuard, type FolderWatcher, type SaveError } from './file-guard';
import { changedSince, OutsideFiles, savedAt, savedByAnother, timesOf, type FileTimes, OwnWrites } from './outside-files';
import { PathGrants, samePath } from './grants';
import { checkSettingsPatch } from './settings';
import { listDesigns, listRecovered } from './project';
import { findOlderRecovery, findRecovery, isRecoveryName, isUnsavedRecoveryName, madeByDrydock, recoveryCompanionOf, sourceNameOf, type RecoveryKeeper } from './recovery';
import type { TabId, TabModel, WinId } from './tabs';
import type { KeptCopy } from '../shared/tab-strip';
import { WindowFiles } from './window-files';
import { windowTitle, type WindowRegistry } from './windows';
import { completeExportPath, exportName, imageName, isViewPng, readModelFile, writeExport, type ExportFormat, type ExportWritten, type ModelFile } from './model-files';
import { clipFromPage, clipboardPng, type AppClipboard, type SystemClipItem } from './app-clipboard';
import { openTarget } from './tab-rules';
import { noteRecent } from './recent-files';
import type { FinalCopies } from './final-copy';
import { defaultHookFolder, hookFolderProblem } from './library/hook-client';
import type { LibraryService } from './library/service';
import { statusText } from './library/status';
import type { LibraryListView, LibraryOutcome, LibrarySaveOptions, LibraryStatus } from '../shared/library';
import {
  MODS_CHANNELS,
  type ModFeatureAudioPackEntry,
  type ModFeatureCatalog,
  type ModFeatureDisplayPackEntry,
  type ModFeatureModEntry,
  type ModFeatureModelPackEntry,
  type ModFeatureNpcPackEntry,
  type ModFeatureSource,
  type ModManifest,
  type ModsFound,
  type ModStorageDelta,
} from '../shared/mods/protocol';
import { MAX_STORE_KEYS } from '../shared/mods/limits';
import { MOD_STORAGE_CHANNELS, type ModStorage } from './mod-storage';
import { API_VERSION } from '../shared/mods/layout';
import type {
  BundledPacksListResult,
  BundledPacksSetResult,
  DevFoldersResult,
  PackBuilderExportResult,
  PackBuilderInstallResult,
  PackBuilderOpenResult,
  PackBuilderSaveResult,
  TabBundledPackView,
} from '../preload/mods-bridge';
import {
  FILE_RE,
  ID_RE,
  MAX_MANIFEST_BYTES,
  MODS_KEY,
  readDisplaysJson,
  readManifest,
  readModelsJson,
  readModFeatureMetadata,
  sha256Hex,
  verifyBytesSignature,
} from './mods';
import {
  archiveCachePath,
  buildDeterministicZip,
  installArchive,
  listManagedMods,
  managedModsDir,
  normalizeModArchiveEntries,
  parseZipArchive,
  readManagedSettings,
  readOrBuildPackArchive,
  validateDevFolder,
  writeManagedSettings,
} from './mods-manager';
import {
  estimateModPackChunkBytes,
  extractRawModPackChunk,
  findPackChunkOffset,
  inspectBundledPacks,
  MAX_MOD_PACK_CHUNK_BYTES,
  mergeBundledPackEntries,
  readModPackChunk,
  withRawModPackChunk,
  writeModPackChunk,
  type BundledPackEntry,
} from './soh-mod-packs';
import { createLibraryFiles, LIBRARY_FILE, strandedRefs, libraryBase, libraryRefsOf, librarySheets, readFurniture, readLibraryAt, rebaseRefs, refFor, resolveLibrary } from './prop-library';

/**
 * Whether `path` is a file there now (the recent files list's check on a click; the list drops what isn't). Asked off
 * main's thread: a file on an offline share can take seconds to answer.
 */
export async function isFile(path: string): Promise<boolean> {
  try {
    return (await fsp.stat(path)).isFile();
  } catch {
    return false;
  }
}

// Kept for the importers that took it from here.
export { systemSaid };

/** The most links main takes from the page in one call (fetchPictures refuses more than 10 in its own words), and the longest. */
const MAX_LINK_TEXTS = 100;
/** What settings.ts keeps of a character file; the game's have 26 or 32 bytes. */
const MAX_CHARACTER_BYTES = 64;
/** The largest kit library Add › Kit Piece… reads: 64 MiB, as a reference picture. */
const MAX_KIT_BYTES = 64 * 1024 * 1024;
const MAX_LINK_LENGTH = 8192;

/**
 * How a new window comes to be: its one tab with a file granted to it or none, and the tab that opened it, if any (its
 * window's project carries over), or `fromWin`, the window that opened it when that window has no tab.
 */
export interface NewWindow {
  file: string | null;
  from: TabId | null;
  fromWin?: WinId;
}

export interface HandlerDeps {
  settings: { read(): Settings; update(patch: Partial<Settings>): Settings };
  registry: WindowRegistry;
  /** Main's tab model: the handlers only read it (which window a tab is in, a window's active tab); main changes it. */
  tabs: TabModel;
  platform: NodeJS.Platform;
  /** Where Save As starts when the tab has no project and no file. */
  documentsDir(): string;
  newGuard(): FileGuard;
  /** How the texture files of open designs are watched; the system's own by default, and the tests pass theirs. */
  watchFolder?: FolderWatcher;
  /** The mods for Preview (mods.ts); left out, there are none. */
  mods?(): Promise<ModsFound>;
  /** Managed mods directory override for tests; defaults to `managedModsDir()`. */
  modsDir?(): string;
  /** Bundled kit mods directory for `catalogFeatures` and `bundledPacksSet`. */
  kitModsDir?(): string | null;
  /** Flat dev mods directory (`DRYDOCK_MODS_DIR`) for `catalogFeatures`. */
  flatModsDir?(): string | null;
  /** Public signing key override for tests; defaults to `MODS_KEY`. */
  modsPublicKey?: string;
  /** Sandboxed persistent mod KV store under `<userData>/mod-storage`. */
  modStorage?: ModStorage;
  /** Resolves the window ID for dialogs invoked with no active tab (e.g., Welcome screen). */
  resolveWindow?(id: TabId | null, e?: IpcMainInvokeEvent): WinId | null;
  /** Folder picker for Dev Mod Folders; defaults to `dialogs.openFolder`. */
  pickDevFolder?(win: WinId, defaultDir: string | null): Promise<string | null>;
  /** File/folder picker for `packBuilderOpen`. */
  pickPackSource?(win: WinId, defaultDir: string | null): Promise<string | null>;
  /** Save dialog for `packBuilderExportZip`. */
  savePackZip?(win: WinId, defaultPath: string): Promise<string | null>;
  /** The times a design or a source file counts as having, from its own; the tests pass theirs. */
  fileTimes?(path: string, times: FileTimes): FileTimes;
  /** Each dialog shows over window `win`, the window of the tab that asked (null: over no window). */
  dialogs: {
    /** The open dialog, filtered to designs; the picked path or null. */
    open(win: WinId | null, defaultDir: string | null): Promise<string | null>;
    openFolder(win: WinId): Promise<string | null>;
    /** The save dialog, which asks before overwriting; the chosen path or null. */
    saveAs(win: WinId, defaultPath: string, o?: { copy: boolean; byClaude: boolean }): Promise<string | null>;
    ask(win: WinId, q: Question): Promise<number>;
    /** The open dialog for a reference picture (PNG, JPEG, WebP); the picked path or null. Left out, picking is refused. */
    pickImage?(win: WinId, defaultDir: string | null): Promise<string | null>;
    /** The open dialog for a kit library design (Add › Kit Piece…); the picked path or null. Left out, picking is refused. */
    pickKit?(win: WinId, defaultDir: string | null): Promise<string | null>;
    /** The design of Preview's target. */
    pickTarget?(win: WinId, defaultDir: string | null): Promise<string | null>;
    /** The open dialog for a model file (File › Import…); the picked path or null. Left out, picking is refused. */
    pickModel?(win: WinId, defaultDir: string | null): Promise<string | null>;
    /** The open dialog for a font file (the Sheet group's lettering); the picked path or null. Left out, picking is refused. */
    pickFont?(win: WinId, defaultDir: string | null): Promise<string | null>;
    /** The save dialog for a model file (File › Export…), filtered to `format`; the chosen path or null. Left out, exporting is refused. */
    saveExport?(win: WinId, defaultPath: string, format: ExportFormat): Promise<string | null>;
    /** The save dialog for View › Save View as Image, filtered to .png; the chosen path or null. Left out, saving is refused. */
    saveImage?(win: WinId, defaultPath: string): Promise<string | null>;
  };
  /** Writes an export's bytes (model-files.ts writeExport by default; the tests pass their own). */
  writeExport?(path: string, bytes: Uint8Array): Promise<ExportWritten>;
  /**
   * Downloads pictures from links for the tab, after the user approves them in it (fetch-references.ts
   * fetchPictures). Left out, Add from link refuses every link.
   */
  fetchLinks?(tab: TabId, urls: string[], from: 'user'): Promise<FetchedPicture[]>;
  windows: {
    /** Makes a window with one tab holding o.file; main.ts then calls addWindow and addTab. */
    create(o: NewWindow): WinId | void;
    /** A new tab at the end of window `win`'s strip holding `file` (none for a new design), shown at once. */
    openTab(win: WinId, file: string | null): TabId | void;
    /** Shows the tab and brings its window forward. */
    focusTab(tab: TabId): void;
    /** Closes the tab as Ctrl+W does, so its question runs (TabWindows.closeTab). */
    closeTab(tab: TabId): void;
    /** Shows the tab in its window and brings the window forward (TabWindows.showForDialog), so a dialog raised for it sits over its design. Left out, nothing is shown. */
    show?(tab: TabId): void;
    /**
     * Whether the tab's page can answer a save request now: false while it is gone, stopped (a crash loop) or loading.
     * Left out, it always can.
     */
    canAnswer?(tab: TabId): boolean;
    setTitle(win: WinId, title: string): void;
    send(tab: TabId, channel: string, payload?: unknown): void;
  };
  /** Told after the settings change (the menu shows the units). */
  settingsChanged?(s: Settings): void;
  /** Told after a tab's document state or model menu state changes (the menu shows its undo and redo, and its Object or Mesh menu). */
  documentChanged?(tab: TabId): void;
  /**
   * The design's path for the tab's document worker (its `meta` message): after every accepted open (the same file
   * again too: the worker's open clears the path), after File > New (null) and after a save to a new path (`opened` false: it is the same design).
   */
  docMeta?(tab: TabId, path: string | null, opened: boolean): void;
  /** Tab `to` opened the recovery copy of the design never saved that tab `from` had when its page was lost: what main holds for that design by its tab goes along. */
  movedOver?(from: TabId, to: TabId): void;
  /**
   * Claude's file rule for a new tab (WindowFiles), granting into its PathGrants. Every file the user picks for the
   * tab (an accepted open, the Save As target) and its project go through it, so Claude may use them too and the
   * document worker hears of them. Left out (tests that don't need it), picks only reach the grants.
   */
  windowFiles?(tab: TabId, grants: PathGrants): WindowFiles;
  /** A question of tab `tab` as Claude's, when one of Claude's tools brought it up; else null. */
  claudeAsks?(tab: TabId, q: Question): Question | null;
  /**
   * The tab's recovery copy keeper (recovery.ts). Left out (tests that don't need it), no copy is kept, offered
   * copies are still offered, and the recovery calls do nothing.
   */
  keeper?(tab: TabId): RecoveryKeeper;
  /**
   * The companion's texts of a save of the tab's design, with the names and hashes its other files got: asked of the
   * document worker in the middle of the write (DocWorkers.saveText). Rejects with why there are none. Left out, there never are.
   */
  saveText?(tab: TabId, written: SaveWritten): Promise<CompanionTexts>;
  /** Removes a file (a discarded recovered copy and its companion); default node:fs rm with force. */
  removeFile?(path: string): Promise<void>;
  /** `<userData>/recovery`, where copies go with no project folder or when their own folder can't be written. */
  recoveryDir?: string;
  /** The sample ship that comes with Drydock. Left out, there is none. */
  samplePath?: string;
  /** The recovery companions Drydock wrote (recovery-trust.ts): only those are trusted with unsaved images (review I6). Left out, none is. */
  recoveryTrust?: { trusts(text: string): boolean };
  /** The copies of designs' companions on this PC (tools' companion-inside.ts). Left out, none is kept or offered. */
  copies?: CompanionCopies;
  /** `<userData>/fonts`: the fonts the user picked, by hash. Left out, they are kept for the session alone. */
  fontsDir?: string;
  /** How long a crash or error waits for a window's copy to be written before going on (default 5000 ms). */
  flushWaitMs?: number;
  /** How long a crash's copy may still come after that, before the window is told it was lost (default 60000 ms). */
  lateWaitMs?: number;
  /** The app clipboard every window copies to and pastes from (one for the app). Left out, nothing is held and Paste finds nothing. */
  clipboard?: AppClipboard;
  /** The system clipboard's entries (Electron's clipboard.read()). Left out, the clipboard holds no picture. */
  systemClip?(): Promise<readonly SystemClipItem[]>;
  /** The final copies beside the designs (Systems S1 Task 7). Left out, writing one is refused. */
  finalCopies?: Pick<FinalCopies, 'write' | 'current' | 'wrote'>;
  /** The library actions through the hook (Systems S1 Task 7). Left out, every one is refused as off Windows. */
  library?: LibraryService;
  /** The folder dialog for the library hook folder, starting at `defaultPath`; the picked folder or null. Left out, openFolder. */
  pickHookFolder?(win: WinId, defaultPath: string | null): Promise<string | null>;
  /** The file dialog for the user's character (.chr); the picked file or null. Left out, none is picked. */
  pickCharacter?(win: WinId): Promise<string | null>;
  /** Whether a path exists (the hook folder's check); node:fs existsSync by default. */
  exists?(path: string): boolean;
}

/** What a recovery copy can leave out (core's RecoveryLeftOut). */
const LEFT_OUT = ['textures', 'props', 'library', 'layers'] as const;

/** What the handlers need of a window's RecoveryKeeper. */
type KeeperLike = Pick<
  RecoveryKeeper,
  'state' | 'flush' | 'crashFlush' | 'writeNow' | 'adopt' | 'discard' | 'release' | 'dispose' | 'path' | 'onDisk' | 'holds'
>;

/** What pageGone found: the copy on disk, what the reloaded window should say now, whether the design was dirty, and a later answer when the copy was still being written. */
export interface PageGone {
  copy: string | null;
  notice: string | null;
  dirty: boolean;
  late: Promise<{ copy: string | null; notice: string | null; lost?: boolean }> | null;
  /** The latest changes couldn't be written: `copy` is an earlier copy, if any. */
  lost?: boolean;
}

/** What the handlers need of a window's WindowFiles. */
type FilesLike = Pick<WindowFiles, 'setProject' | 'allow'>;

/**
 * A file main read for a window's page and is waiting to hear about: the window moves to it only when the page says it
 * loaded the design (`opened`). An open claims the path in the registry until then; a reread is of the window's own file.
 */
interface Pending {
  token: number;
  kind: 'open' | 'reread';
  path: string;
  bytes: Uint8Array | null;
  /** The design's newer recovery copy that was offered with this read; null for one whose companion couldn't be read. */
  offered: string | null;
  /** The file read is a recovery copy whose companion couldn't be read. The tab never holds such a copy, so nothing it does removes it. */
  unread: boolean;
  /** The companion file beside the design that was read; null when the companion was inside, or there is none. */
  beside: string | null;
  /** The bytes behind the design, for a save should the page be unable to use what they hold. */
  block: Uint8Array | null;
  /** Exact raw trailing `DRMODPK\x1a` chunk bytes read from disk, preserved byte-for-byte on Save when untouched. */
  rawPackChunk: Uint8Array | null;
  /** Parsed `DRMODPK\x1a` entries read from disk. */
  bundledPacks: readonly BundledPackEntry[] | null;
  /** The PC's copy for this file is of the companion read with it. */
  follows: boolean;
  /** The companion's text out of the file itself, which the PC keeps a copy of once the page has the design; null for none. */
  inside: string | null;
  /** The recovery copy offered with this read is from before the design's last save. */
  older: boolean;
  /** The paint layers' files the companions read with it name. */
  layers: Map<string, Set<string>>;
  /** When the design file read was last saved (outside-files.ts savedAt), the newer recovery copy's time with one; null when not known. */
  savedAt: number | null;
  /** Another program has saved that file, or the copy, since Drydock did (outside-files.ts savedByAnother). */
  doubt: boolean;
}

/** A window's part: the project folder its tabs share. */
interface WinCtx {
  project: string | null;
}

/** No paint layer's file known (TabCtx.layers). */
const noLayers = (): TabCtx['layers'] => ({ recorded: new Map(), read: new Set(), ours: new Set(), made: new Set(), theirs: new Set() });

/** A tab's part: everything a page with one design needs of main. Its grants' project mirrors its window's. */
interface TabCtx {
  guard: FileGuard;
  grants: PathGrants;
  /** Claude's file rule for this tab; its allow grants in `grants` too. */
  files: FilesLike;
  windowFiles: WindowFiles | null;
  /** The file main granted this tab when it made it (command line, a second launch, open in new window). */
  initial: string | null;
  doc: DocumentState | null;
  /** Counts the document states the page sent: a change during a close question shows the tab was edited meanwhile. */
  stateSeq: number;
  /** What the Object and Mesh menus show for this tab; null until the page says. */
  model: ModelMenuState | null;
  /** Set once the tab may close without asking (the page saved, or the user said Don't save). */
  closing: boolean;
  /**
   * The answer this tab gave to its own question during its window's close (closeTabAttempt with forWindow), for
   * closeWindowAttempt to read: nothing is applied until the window's close goes ahead.
   */
  answered: 'dontSave' | null;
  /** Set while the close question is showing, so a second close doesn't ask twice. */
  asking: boolean;
  /** The saves main asked the page for (saveTab), by token: each is answered once, false if the page goes first. */
  saves: Map<number, (ok: boolean) => void>;
  /** The save being written, until its last file is: the tab doesn't close before it, as the document worker, which goes with the tab, gives it the companion's text. */
  writing: Promise<void> | null;
  stopDisk: () => void;
  pending: Pending | null;
  /** The companion file beside the design that this tab's design was opened with, until a save takes it in; null for one that has its companion inside. */
  companion: string | null;
  /** The bytes behind the design as it was read or last saved: a save puts them back when what they hold couldn't be read. */
  block: Uint8Array | null;
  /** Exact raw trailing `DRMODPK\x1a` chunk bytes from open/last save, preserved byte-for-byte when `!bundledPacksDirty`. */
  rawPackChunk: Uint8Array | null;
  /** Current in-memory `DRMODPK\x1a` entries for this document (retained across Save/Save As even when uninstalled locally). */
  bundledPacks: readonly BundledPackEntry[] | null;
  /** True after explicit `bundledPacksSet` mutation; resets to false once written to disk. */
  bundledPacksDirty: boolean;
  /** The design's file whose copy on this PC is of the companion open here; null when that copy, if any, is of another. */
  copyOf: string | null;
  /** The file opened, where that copy is of the notes read with it, whichever of the design and its recovery copy the page took. */
  follows: string | null;
  /** An older recovery copy was offered with the open, and the page hasn't said that it took the saved design. */
  older: boolean;
  /** The copy of the notes in the file just opened, being written: a save waits for it. */
  keeping: Promise<void>;
  keeper: KeeperLike | null;
  /** The recovery copy the page was last offered with an open it took; "Open the saved design" removes it. */
  offered: string | null;
  /**
   * The paint layers' files (lower case, from the design's folder): `recorded`, the hashes the companion gave for each when
   * the design was opened (its own companion's, and the recovery copy's offered with it), which nothing changes after;
   * `read`, those main read for the page since whose bytes had such a hash; and `ours`, those of them the page then loaded
   * as layers, and those a save of this tab wrote. Only `ours` may be replaced by a save, as a received design can name
   * any file. `made`: those of `ours` a save of this tab made where no file was. `theirs`: those the page was given again
   * after another program saved them (outsideFile), which are in neither: a save leaves them and writes their layer elsewhere.
   */
  layers: { recorded: Map<string, Set<string>>; read: Set<string>; ours: Set<string>; made: Set<string>; theirs: Set<string> };
  /** The watch over the texture files the design names (outside-files.ts). */
  outside: OutsideFiles;
  /** When the design file was last saved, as it was when the page took the design; null for a design in no file. */
  savedAt: number | null;
  /** Another program has saved that file, or the copy, since Drydock did (outside-files.ts savedByAnother). */
  doubt: boolean;
  /** The recovery copy of the design never saved that this tab's page had when it was lost: another tab opens it (movedOver). */
  ownCopy: string | null;
  /** A save left something of the design unsaved: its recovery copy is brought up to date at the page's next state. */
  copyOwed: boolean;
  /**
   * For a design never saved, the project folder its pictures were first kept in or read from, so they stay with the
   * design when the user opens another folder; null until then, and again after a save, a New or an open.
   */
  picturesAt: string | null;
  /** Folders the user picked a prop library in with Relocate this session: this tab may read libraries there too (their own files, not the folders below). */
  libraryFolders: string[];
  /**
   * For a design never saved, the folder its library refs are measured from: its window's project when the tab first
   * read, relocated or pasted a library, so the refs stay put when the user opens another folder (as picturesAt keeps
   * pictures). Null until then, and again after a save, a New or an open.
   */
  libraryAt: string | null;
}

const codeOf = (e: unknown): string => {
  const c = (e as { code?: unknown } | null)?.code;
  return typeof c === 'string' ? c : '';
};

const messageOf = (e: unknown): string => (e instanceof Error ? e.message : String(e)) || 'unknown error';

/** How long a recovery copy that is owed waits for the document worker, which may have much paint to pack. */
const OWED_COPY_WAIT_MS = 60_000;

const isBytes = (b: unknown): b is Uint8Array => b instanceof Uint8Array;

/** Why a save failed, in the app's words, from what writeFileAtomic put on the error. */
function whySaveFailed(e: unknown, platform: NodeJS.Platform): string {
  const err = (e ?? {}) as SaveError;
  return saveReason(
    {
      ...(err.failure === undefined ? {} : { failure: err.failure }),
      code: codeOf(e),
      ...(err.folder === undefined ? {} : { folder: err.folder }),
      said: systemSaid(e),
    },
    platform,
  );
}

/** Characters Windows doesn't allow in a file name, and control characters. */
// eslint-disable-next-line no-control-regex
const BAD_NAME = /[<>:"/\\|?*\u0000-\u001f]/g;

/** A file name for the Save As dialog from what the page suggests: no folders, no characters Windows refuses, .SoH. */
export function saveAsName(suggested: unknown): string {
  const raw = typeof suggested === 'string' ? suggested : '';
  const last = raw.split(/[\\/]/).pop() ?? '';
  let name = last.replace(BAD_NAME, '').trim().slice(0, 200);
  if (name === '' || name === '.' || name === '..') name = 'Untitled';
  return /\.soh$/i.test(name) ? name : `${name}.SoH`;
}

/**
 * The Object, Mesh and Door menus' state with every field checked, extra fields dropped; anything malformed comes back
 * as null, but a malformed door kind or prop state only drops that field.
 */
function modelState(s: unknown): ModelMenuState | null {
  if (s === null || typeof s !== 'object' || Array.isArray(s)) return null;
  const o = s as Record<string, unknown>;
  const count = (v: unknown): v is number => Number.isSafeInteger(v) && (v as number) >= 0 && (v as number) <= 1e9;
  if (o.mode !== null && o.mode !== 'object' && o.mode !== 'edit') return null;
  if (!count(o.parts) || !count(o.picked) || typeof o.linked !== 'boolean') return null;
  // The Door menu's kind is kept when it is one of the four; anything else reads as none, so it is left out.
  // The prop menu state is kept when every field is a boolean (shared/prop-menu.ts); anything else reads as none, so it
  // is left out.
  const p = propMenuStateOf(o.props);
  const props = p ? { props: p } : {};
  const interior = interiorMenuStateOf(o.interior);
  return { mode: o.mode, parts: o.parts, picked: o.picked, linked: o.linked, ...(isDoorSelection(o.door) ? { door: o.door } : {}), ...(isGearSelection(o.gear) ? { gear: o.gear } : {}), ...(isTurretSelection(o.turret) ? { turret: o.turret } : {}), ...props, ...(o.asMesh === true ? { asMesh: true } : {}), ...(interior ? { interior } : {}) };
}

/** The document state with every field checked; anything malformed comes back as null. */
function docState(s: unknown): DocumentState | null {
  if (s === null || typeof s !== 'object') return null;
  const o = s as Record<string, unknown>;
  const str = (v: unknown): v is string => typeof v === 'string' && v.length <= 1000;
  const optional = (v: unknown): string | null => (str(v) ? v : null);
  if (!str(o.name) || typeof o.dirty !== 'boolean') return null;
  return {
    path: optional(o.path),
    name: o.name,
    dirty: o.dirty,
    undoLabel: optional(o.undoLabel),
    redoLabel: optional(o.redoLabel),
  };
}

/** A page's word that it started (PageReady), checked: at most 20 lines of 2,000 characters each; null when malformed. */
export function pageReadyOf(r: unknown): PageReady | null {
  if (r === null || typeof r !== 'object') return null;
  const o = r as Record<string, unknown>;
  if (!(o.path === null || (typeof o.path === 'string' && o.path.length <= 4096))) return null;
  if (!Array.isArray(o.said) || !o.said.every((l) => typeof l === 'string')) return null;
  return { path: o.path, said: (o.said as string[]).slice(0, 20).map((l) => l.slice(0, 2000)) };
}

function question(q: unknown): Question {
  const o = (q ?? {}) as Record<string, unknown>;
  const buttons = o.buttons;
  if (
    typeof o.message !== 'string' ||
    (o.detail !== undefined && typeof o.detail !== 'string') ||
    !Array.isArray(buttons) ||
    buttons.length < 1 ||
    buttons.length > 6 ||
    !buttons.every((b) => typeof b === 'string') ||
    !Number.isInteger(o.cancelId) ||
    (o.cancelId as number) < 0 ||
    (o.cancelId as number) >= buttons.length ||
    (o.title !== undefined && typeof o.title !== 'string') ||
    (o.defaultId !== undefined && !(Number.isInteger(o.defaultId) && (o.defaultId as number) >= 0 && (o.defaultId as number) < buttons.length))
  ) {
    throw new Error('ask: a message, up to six buttons and the index of the cancel button');
  }
  return {
    message: o.message,
    ...(o.detail === undefined ? {} : { detail: o.detail as string }),
    buttons: buttons as string[],
    cancelId: o.cancelId as number,
    ...(o.title === undefined ? {} : { title: o.title as string }),
    ...(o.defaultId === undefined ? {} : { defaultId: o.defaultId as number }),
  };
}

export type Handlers = ReturnType<typeof createHandlers>;

/** A room a page sends to the library, every field checked; null for anything else. */
function sentRoomOf(v: unknown): SentRoom | null {
  if (v === null || typeof v !== 'object') return null;
  const { design, companion, rooms, name, shared } = v as Record<string, unknown>;
  const words = (x: unknown): x is string[] => Array.isArray(x) && x.every((s) => typeof s === 'string');
  if (!(design instanceof Uint8Array) || typeof companion !== 'string' || typeof name !== 'string' || !words(rooms) || !rooms.length || !words(shared)) return null;
  return { design, companion, rooms, name, shared };
}

/** Validates and normalizes files + manifest sent from Pack Builders (`saveFolder`, `exportZip`, `installLocal`). */
function preparePackFiles(rawReq: unknown): { readonly manifest: ModManifest; readonly files: Record<string, Uint8Array> } | { readonly reason: string } {
  if (rawReq === null || typeof rawReq !== 'object') return { reason: 'Pack builder request must be an object.' };
  const req = rawReq as { files?: unknown; manifest?: unknown; updateHashes?: unknown };
  if (req.files === null || typeof req.files !== 'object' || Array.isArray(req.files)) {
    return { reason: 'Pack files map is required.' };
  }
  const files: Record<string, Uint8Array> = {};
  let totalBytes = 0;
  let fileCount = 0;
  for (const [name, data] of Object.entries(req.files as Record<string, unknown>)) {
    if (!FILE_RE.test(name) || name.includes('..')) return { reason: `Invalid pack filename: "${name}"` };
    if (!(data instanceof Uint8Array)) return { reason: `Pack file "${name}" must be bytes.` };
    fileCount++;
    if (fileCount > MAX_PACK_FILES + 2) return { reason: `Pack cannot contain more than ${MAX_PACK_FILES} asset files plus mod.json/mod.sig.` };
    totalBytes += data.byteLength;
    if (totalBytes > MAX_ASSET_PACK_BYTES) return { reason: 'Pack exceeds maximum size limit.' };
    files[name] = data;
  }

  let manifestObj: Record<string, unknown> | null = null;
  if (files['mod.json']) {
    if (files['mod.json'].byteLength > MAX_MANIFEST_BYTES) return { reason: 'mod.json exceeds 256 KB.' };
    try {
      const parsed = JSON.parse(Buffer.from(files['mod.json']).toString('utf8')) as unknown;
      if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) manifestObj = parsed as Record<string, unknown>;
    } catch {
      return { reason: 'mod.json is not valid JSON.' };
    }
  } else if (req.manifest && typeof req.manifest === 'object' && !Array.isArray(req.manifest)) {
    manifestObj = { ...(req.manifest as Record<string, unknown>) };
  } else {
    return { reason: 'Pack must include mod.json or manifest.' };
  }
  if (!manifestObj) return { reason: 'mod.json must be a JSON object.' };

  if (req.updateHashes !== false) {
    const hashes: Record<string, string> = {};
    for (const [name, data] of Object.entries(files)) {
      if (name === 'mod.json' || name === 'mod.sig') continue;
      hashes[name] = sha256Hex(data);
    }
    manifestObj = { ...manifestObj, files: hashes };
  }

  const manifestText = `${JSON.stringify(manifestObj, null, 2)}\n`;
  const manifestBytes = new Uint8Array(Buffer.from(manifestText, 'utf8'));
  const validated = readManifest(manifestText);
  if (typeof validated === 'string') return { reason: `Invalid mod.json: ${validated}` };
  if (validated.api[0] !== API_VERSION[0] || validated.api[1] > API_VERSION[1]) {
    return { reason: `API ${validated.api[0]}.${validated.api[1]} is not supported (host supports ${API_VERSION[0]}.${API_VERSION[1]}).` };
  }

  if (validated.pack_type === 'displays') {
    if (!files['displays.json']) return { reason: 'displays pack is missing displays.json.' };
    const dr = readDisplaysJson(Buffer.from(files['displays.json']).toString('utf8'));
    if (typeof dr === 'string') return { reason: `Invalid displays.json: ${dr}` };
  }
  if (validated.pack_type === 'models') {
    if (!files['models.json']) return { reason: 'models pack is missing models.json.' };
    const mr = readModelsJson(Buffer.from(files['models.json']).toString('utf8'));
    if (typeof mr === 'string') return { reason: `Invalid models.json: ${mr}` };
  }

  // Drop stale mod.sig only if mod.json bytes changed during hash refresh.
  const prevManifestBytes = files['mod.json'];
  if (prevManifestBytes && files['mod.sig'] && !Buffer.from(prevManifestBytes).equals(Buffer.from(manifestBytes))) {
    delete files['mod.sig'];
  }
  files['mod.json'] = manifestBytes;

  return { manifest: validated, files };
}

export function createHandlers(d: HandlerDeps) {
  const ctxs = new Map<TabId, TabCtx>();
  const wins = new Map<WinId, WinCtx>();
  const ctxOf = (id: TabId): TabCtx => {
    const c = ctxs.get(id);
    if (!c) throw new Error(`No tab ${id}.`);
    return c;
  };
  /** The window tab `id` is in, as the tab model has it. */
  const winOf = (id: TabId): WinId => {
    const win = d.tabs.windowOf(id);
    if (win === null) throw new Error(`Tab ${id} is in no window.`);
    return win;
  };
  let tokens = 0;
  /** Each copy's number, and the newest one on the clipboard: a slow copy (a library's companion read) never replaces a later one. */
  let copies = 0;
  let copied = 0;
  /** Windows whose close is asking about their unsaved tabs (closeWindowAttempt). */
  const asking = new Set<WinId>();
  // Every tab hears when the app clipboard takes a clip, so its F3 grays Paste as the app menu does.
  d.clipboard?.onChange(() => {
    const held = d.clipboard?.has === true;
    for (const id of ctxs.keys()) d.windows.send(id, CHANNELS.clipChanged, held);
  });
  const refuse = (message: string): { ok: false; cancelled: false; message: string } => ({
    ok: false,
    cancelled: false,
    message,
  });

  /** The tab, other than `except`, whose keeper holds the copy at `path`; null when none does. */
  function holderOf(path: string, except: TabId | null = null): TabId | null {
    for (const [id, c] of ctxs) if (id !== except && c.keeper?.holds(path)) return id;
    return null;
  }

  /** The project's recovered copies, less those a live window is keeping for its own unsaved design. */
  async function recoveredIn(root: string): Promise<string[]> {
    return (await listRecovered(root)).filter((name) => holderOf(join(root, name)) === null);
  }

  /**
   * Where a recovered copy the list names is: the window's project folder, or (`place` 'settings') the settings
   * folder's recovery folder, where a design never saved goes when its window has no project. Null when there is none.
   */
  function recoveredDir(c: TabCtx, place: unknown): string | null {
    return place === 'settings' ? (d.recoveryDir ?? null) : c.grants.project;
  }

  /** What decides where a window's reference pictures are: its design's file and its project folder. */
  function pictureState(c: TabCtx): { designPath: string | null; projectRoot: string | null } {
    return { designPath: c.guard.path, projectRoot: c.picturesAt ?? c.grants.project };
  }

  /** After a picture of a design never saved was kept or read: its folder is the design's from now on. */
  /** Each tab's texture files placeTexture wrote new for an edit not yet accepted: what unplaceTexture may take back. */
  const placed = new PlacedTextures();
  const fonts = new FontKeep(d.fontsDir ?? null);
  /** The layer files this Drydock's tabs wrote: no tab takes another's save for another program's. */
  const ownWrites = new OwnWrites();

  function keepPictures(c: TabCtx, w: { designPath: string | null; projectRoot: string | null }): void {
    if (w.designPath === null && c.picturesAt === null) c.picturesAt = w.projectRoot;
  }

  /** Where window `win` finds kept copies: its project folder and the settings folder's recovery folder, as its project list does. */
  function keptRoot(win: WinId, place: unknown): string | null {
    return place === 'settings' ? (d.recoveryDir ?? null) : (wins.get(win)?.project ?? null);
  }

  /** The kept copy `name` of window `win`'s list, or null: only a listed name is ever opened or removed. */
  async function keptFile(win: WinId, name: unknown, place: unknown): Promise<string | null> {
    const root = keptRoot(win, place);
    return root !== null && typeof name === 'string' && (await listRecovered(root)).includes(name) ? join(root, name) : null;
  }

  /** Why the kept copy at `file` can't be deleted by tab `id` (null: a window with no tab), or null once it is gone. */
  async function removeKept(file: string, id: TabId | null): Promise<string | null> {
    const holder = holderOf(file), has = d.registry.findByPath(file);
    if (id !== null && (holder === id || has === id)) return TEXT.recovery.heldHere(basename(file));
    if (holder !== null || has !== null) return TEXT.recovery.inUse(basename(file));
    await removeFile(file);
    await removeFile(companionPathOf(file));
    return null;
  }

  async function projectInfo(root: string): Promise<ProjectInfo> {
    const [designs, recovered] = await Promise.all([listDesigns(root), recoveredIn(root)]);
    return { root, name: basename(root), designs, recovered };
  }

  /** `p`, or undefined once `ms` have passed: a crash or error goes on without a copy a busy worker can't give. */
  const within = <T,>(p: Promise<T> | undefined, ms: number): Promise<T | undefined> =>
    new Promise((done) => {
      const t = setTimeout(() => done(undefined), ms);
      t.unref?.();
      void (p ?? Promise.resolve(undefined)).then(
        (v) => (clearTimeout(t), done(v)),
        () => (clearTimeout(t), done(undefined)),
      );
    });
  const flushWait = d.flushWaitMs ?? 5000;
  const lateWait = d.lateWaitMs ?? 60_000;

  const removeFile = d.removeFile ?? ((p: string) => rm(p, { force: true }));

  /** Answers every save the tab's page still owes with false: the tab or its page is gone. */
  function dropSaves(c: TabCtx): void {
    const waiting = [...c.saves.values()];
    c.saves.clear();
    for (const done of waiting) done(false);
  }

  /** closeTabAttempt's question (see the handler's). */
  async function closeTabAttempt(id: TabId, o: { forWindow?: boolean }): Promise<'close' | 'keep'> {
    const c = ctxs.get(id);
    if (!c) return 'close';
    if (c.closing || !c.doc?.dirty) {
      await written(c);
      return 'close';
    }
    if (c.asking) return 'keep';
    c.asking = true;
    try {
      for (;;) {
        const answer = await d.dialogs.ask(winOf(id), {
          message: TEXT.closeAsk(c.doc.name),
          buttons: [TEXT.buttons.save, TEXT.buttons.dontSave, TEXT.buttons.cancel],
          cancelId: 2,
        });
        if (answer === 0) {
          if (!(await canSaveOrSay(id)) || !(await saveTab(id))) return 'keep';
          // closeWindowAttempt looks again itself. An edit made while the save ran is asked about in its turn.
          if (o.forWindow) return 'close';
          if (c.doc.dirty) continue;
          c.closing = true;
          return 'close';
        }
        if (answer === 1) {
          if (o.forWindow) {
            c.answered = 'dontSave';
            return 'close';
          }
          c.closing = true;
          await written(c);
          await c.keeper?.discard();
          return 'close';
        }
        return 'keep';
      }
    } finally {
      c.asking = false;
    }
  }

  /** Once the save main is writing for the tab, if any, is over: a tab that closed first would leave the new design beside the old companion. A disk that doesn't answer holds it a minute at most. */
  async function written(c: TabCtx): Promise<void> {
    while (c.writing) {
      let late: ReturnType<typeof setTimeout> | undefined;
      const gaveUp = await Promise.race([c.writing.then(() => false), new Promise<boolean>((r) => (late = setTimeout(() => r(true), lateWait)))]);
      clearTimeout(late);
      if (gaveUp) return;
    }
  }

  /** Whether the tab may close now without a question. */
  function mayCloseTabNow(id: TabId): boolean {
    const c = ctxs.get(id);
    return !c || c.closing || !c.doc?.dirty;
  }

  /**
   * Whether tab `id`'s page can take a save now; when it can't (it stopped in a crash loop, or is still loading), the
   * user hears so: in the status line of the window's shown tab, or another tab of the window shown for it, or in a box
   * when no tab of the window can show it. A close question's Save would otherwise end with no word.
   */
  async function canSaveOrSay(id: TabId): Promise<boolean> {
    if (d.windows.canAnswer?.(id) !== false) return true;
    const win = d.tabs.windowOf(id);
    if (win === null) return false;
    const text = TEXT.tabs.notSaved(ctxs.get(id)?.doc?.name ?? TEXT.document.untitled);
    const can = (t: TabId): boolean => t !== id && ctxs.has(t) && d.windows.canAnswer?.(t) !== false;
    const active = d.tabs.activeOf(win);
    const to = active !== null && can(active) ? active : (d.tabs.tabsOf(win).find(can) ?? null);
    if (to === null) {
      await d.dialogs.ask(win, { message: text, buttons: [TEXT.buttons.ok], cancelId: 0 });
      return false;
    }
    if (to !== active) d.windows.show?.(to);
    d.windows.send(to, CHANNELS.status, text);
    return false;
  }

  /** Asks tab `id`'s page to save; true once it did (see the handler's saveTab). */
  function saveTab(id: TabId): Promise<boolean> {
    const c = ctxs.get(id);
    // A page that can't answer would leave the save, and the close question waiting on it, open for good.
    if (!c || d.windows.canAnswer?.(id) === false) return Promise.resolve(false);
    const token = ++tokens;
    return new Promise<boolean>((done) => {
      c.saves.set(token, done);
      d.windows.send(id, CHANNELS.saveRequest, token);
    });
  }

  /** Forgets the window's pending read, and the registry claim an open made. */
  function dropPending(id: TabId, c: TabCtx): void {
    if (c.pending?.kind === 'open') d.registry.release(id);
    c.pending = null;
  }

  /** Reads `path` for the page, as a pending read of `kind`; on a failure the window is left as it was. */
  async function readPending(id: TabId, c: TabCtx, kind: Pending['kind'], path: string): Promise<OpenResult> {
    dropPending(id, c);
    const token = ++tokens;
    c.pending = { token, kind, path, bytes: null, offered: null, unread: false, beside: null, block: null, rawPackChunk: null, bundledPacks: null, follows: false, inside: null, older: false, layers: new Map(), savedAt: null, doubt: false };
    if (kind === 'open') d.registry.claim(id, path);
    let bytes: Uint8Array;
    try {
      bytes = await c.guard.load(path);
    } catch (e) {
      if (c.pending?.token === token) dropPending(id, c);
      dropSentRooms(path);
      return refuse(TEXT.files.openFailed(path, codeOf(e)));
    }
    // Another read for this window started meanwhile (the page runs one at a time, so only a stray call gets here).
    if (c.pending?.token !== token) return { ok: false, cancelled: true };
    // Separate any trailing DRMODPK\x1a chunk before reading v1 DRYDOCK\x1a so companion/block handling never swallows or duplicates it.
    let rawPackChunk: Uint8Array | null = null;
    let bundledPacks: readonly BundledPackEntry[] | null = null;
    let bytesForCompanion = bytes;
    try {
      const packOff = findPackChunkOffset(bytes);
      const extracted = extractRawModPackChunk(bytes);
      if (extracted !== null && packOff !== null) {
        rawPackChunk = extracted;
        bundledPacks = readModPackChunk(bytes);
        bytesForCompanion = bytes.subarray(0, packOff);
      }
    } catch {
      rawPackChunk = null;
      bundledPacks = null;
    }
    let of: Awaited<ReturnType<typeof companionFor>>;
    try {
      of = await companionFor(path, bytesForCompanion, isRecoveryName(path) || isSample(path) ? null : (d.copies ?? null));
    } catch (e) {
      if (c.pending?.token === token) dropPending(id, c);
      dropSentRooms(path);
      return refuse(TEXT.files.openFailed(path, messageOf(e)));
    }
    const { design, block, inside, follows, ...rest } = of;
    // A final copy as Drydock wrote it: its notes were left out on purpose and are here, so nobody is asked about them.
    const own = rest.lost?.why === 'outside' && rest.lost.text !== null && (await d.finalCopies?.wrote(path, bytes)) === true ? rest.lost.text : null;
    const { lost, ...companion } = own === null ? rest : { ...rest, lost: undefined, companionText: own };
    // After the read: a design saved meanwhile counts as the later one, which loads nothing over its pictures.
    const saved = await designSavedAt(path), doubt = lost?.why === 'outside' || (!inside && (await otherSaved(path)));
    if (c.pending?.token !== token) return { ok: false, cancelled: true };
    c.pending.savedAt = saved;
    c.pending.doubt = doubt;
    c.pending.layers = layerHashesOf(companion.companionText ?? lost?.text ?? null);
    c.pending.block = block;
    c.pending.rawPackChunk = rawPackChunk;
    c.pending.bundledPacks = bundledPacks;
    c.pending.follows = follows;
    c.pending.inside = inside ? companion.companionText : null;
    c.pending.beside = inside || own !== null || (companion.companionText === null && companion.companionUnread === undefined) ? null : resolve(companionPathOf(path));
    const found = { ...companion, ...(inside || own !== null ? { companionInside: true as const } : {}), ...(lost ? { lostNotes: lost } : {}) };
    // Unsaved images and paint are trusted only in a recovery companion Drydock recorded writing, its text unchanged (review I6).
    const trusted = (text: string | null | undefined): boolean => typeof text === 'string' && d.recoveryTrust?.trusts(text) === true;
    if (isSample(path)) {
      c.pending.bytes = bytes;
      return { ok: true, path, bytes: design, token, ...found, asNew: true };
    }
    // A recovery copy opens as a new unsaved design named after its source; a design with a newer copy offers it.
    if (isRecoveryName(path)) {
      if (holderOf(path, id) !== null) {
        dropPending(id, c);
        return refuse(TEXT.recovery.inUse(path));
      }
      c.pending.bytes = bytes;
      c.pending.unread = companion.companionUnread !== undefined;
      return { ok: true, path, bytes: design, token, ...found, unsavedAs: sourceNameOf(path), ...(trusted(companion.companionText) ? { unsavedTrusted: true } : {}) };
    }
    const skip = (p: string): boolean => holderOf(p, id) !== null;
    const copy =
      kind === 'open'
        ? ((await findRecovery(path, d.recoveryDir, skip).catch(() => null)) ?? (await findOlderRecovery(path, d.recoveryDir, skip).catch(() => null)))
        : null;
    const copySaved = copy === null ? null : await designSavedAt(copy.path), copyDoubt = copy !== null && !copy.inside && (await otherSaved(copy.path));
    if (c.pending?.token !== token) return { ok: false, cancelled: true };
    c.pending.bytes = bytes;
    if (copyDoubt) c.pending.doubt = true; // whichever of the two the user takes
    if (copy !== null) c.pending.savedAt = saved === null || copySaved === null ? null : Math.max(saved, copySaved);
    if (copy === null) return { ok: true, path, bytes: design, token, ...found };
    c.pending.offered = copy.companionUnread === undefined ? copy.path : null;
    c.pending.older = copy.older === true;
    for (const [file, hashes] of layerHashesOf(copy.companionText ?? null)) c.pending.layers.set(file, new Set([...(c.pending.layers.get(file) ?? []), ...hashes]));
    const recovery = {
      bytes: copy.bytes,
      savedAt: copy.savedAt,
      ...(copy.companionText === undefined ? {} : { companionText: copy.companionText }),
      ...(copy.companionUnread === undefined ? {} : { companionUnread: copy.companionUnread }),
      ...(trusted(copy.companionText) ? { unsavedTrusted: true } : {}),
      ...(copy.older ? { older: true } : {}),
      ...(copy.others ? { others: copy.others } : {}),
    };
    return { ok: true, path, bytes: design, token, ...found, recovery };
  }

  /** Whether `path` is the sample ship that comes with Drydock, which is never a window's own file. */
  function isSample(path: string): boolean {
    return d.samplePath !== undefined && samePath(path, d.samplePath, d.platform);
  }

  /** When the design file at `path` was last saved; null when its times can't be read. */
  async function designSavedAt(path: string): Promise<number | null> {
    try {
      const t = timesOf(await stat(path));
      return savedAt(d.fileTimes?.(path, t) ?? t);
    } catch {
      return null;
    }
  }

  /** Whether another program has saved the design at `path`, whose companion is in a file beside it, since Drydock did; false where that can't be told. */
  async function otherSaved(path: string): Promise<boolean> {
    const times = async (p: string): Promise<FileTimes> => {
      const t = timesOf(await stat(p));
      return d.fileTimes?.(p, t) ?? t;
    };
    try {
      return savedByAnother(await times(path), await times(companionPathOf(path)));
    } catch {
      return false;
    }
  }

  /**
   * Opens `path` from tab `id` where openTarget (tab-rules.ts) says: read into this tab (`here`: its own file again, or
   * the start file it claimed when made; the tab moves to the file only when its page answers with `opened`), the tab that has it open or is opening it shown with its window
   * forward (`switch`), or a new tab in this tab's window holding it (`newTab`). The last two answer `elsewhere`: the page
   * opens nothing and says nothing. A recovery copy another tab keeps is refused, wherever it would go (and a tab made
   * with it lets go of its claim); one this tab keeps is its own design, read here as its own file is.
   */
  async function readInto(id: TabId, c: TabCtx, path: string): Promise<OpenResult> {
    const kept = isRecoveryName(path) ? holderOf(path) : null;
    if (kept !== null && kept !== id) {
      if (c.pending === null) d.registry.release(id);
      return refuse(TEXT.recovery.inUse(path));
    }
    const to = openTarget({ from: id, path, holder: d.registry.findByPath(path) ?? kept });
    if (to.kind === 'here') return readPending(id, c, 'open', path);
    if (to.kind === 'switch') d.windows.focusTab(to.tab);
    else d.windows.openTab(winOf(id), path);
    return { ok: false, cancelled: true, elsewhere: true };
  }

  /**
   * Shows tab `id` when its window shows another: a dialog raised for a hidden tab (Claude's save_design on an untitled
   * design, the page's own questions for Claude's open) blocks the window anyway, and sits over the design it is about.
   */
  function showFor(id: TabId): void {
    const win = d.tabs.windowOf(id);
    if (win !== null && d.tabs.activeOf(win) !== id) d.windows.show?.(id);
  }

  /** Tells the other tabs of tab `id`'s window to read their project list again. */
  function tellOthers(id: TabId): void {
    const win = d.tabs.windowOf(id);
    if (win !== null) projectChanged(win, id);
  }

  /** Tells window `win`'s tabs, less `except`, to read their project list again. */
  function projectChanged(win: WinId, except: TabId | null): void {
    for (const tab of d.tabs.tabsOf(win)) if (tab !== except && ctxs.has(tab)) d.windows.send(tab, CHANNELS.projectChanged);
  }

  /**
   * Where tab `id`'s library refs are from (its design's folder, else its window's project; null with neither), and the
   * folders it may read a library in: the project, the design's folder tree, and the folders picked with Relocate.
   */
  function libraryPlace(id: TabId, c: TabCtx): { base: string | null; allowed: string[]; only: string[] } {
    const design = d.registry.pathOf(id);
    const project = c.grants.project;
    const allowed = [project, c.libraryAt, design === null ? null : dirname(design)].filter((f): f is string => f !== null);
    return { base: libraryBase(design, c.libraryAt ?? project), allowed, only: [...c.libraryFolders] };
  }

  /** A design never saved keeps the folder its library refs are from, once it has used one (TabCtx.libraryAt). */
  function pinLibraryBase(id: TabId, c: TabCtx, base: string): void {
    if (d.registry.pathOf(id) === null && c.libraryAt === null) c.libraryAt = base;
  }

  /**
   * Shows a library in a tab of its own: the tab that has it open (or is opening it) brought forward, else a new tab in
   * tab `id`'s window. Never read into tab `id` itself.
   */
  /** The rooms ships' tabs (`from`) sent for the library at `file`, in order, until its tab takes them. In memory only. */
  let sentRooms: { readonly file: string; readonly room: SentRoom; readonly from: TabId }[] = [];

  /** The rooms a library's tab (`by`) took and hasn't told of yet, by number, with the ship's tab each came from. */
  const takenRooms = new Map<number, { readonly name: string; readonly from: TabId; readonly by: TabId }>();
  let lastTaken = 0;
  const tellSender = (from: TabId, text: string): void => {
    if (ctxs.has(from)) d.windows.send(from, CHANNELS.status, text);
  };

  /** Library tab `by` is gone, or its page is: what it took and never told of is told of now. */
  function forgetTaken(by: TabId): void {
    for (const [sent, t] of [...takenRooms]) {
      if (t.by !== by) continue;
      takenRooms.delete(sent);
      tellSender(t.from, TEXT.interior.saved.libraryClosed(t.name));
    }
  }

  /** The library at `file` couldn't be opened: the rooms that wait for it are let go, and each tab that sent one hears so. */
  function dropSentRooms(file: string): void {
    const gone = sentRooms.filter((s) => samePath(s.file, file, d.platform));
    sentRooms = sentRooms.filter((s) => !gone.includes(s));
    for (const s of gone) tellSender(s.from, TEXT.interior.saved.notTaken(s.room.name));
  }

  function openLibraryFile(id: TabId, file: string): { ok: true } {
    const holder = d.registry.findByPath(file);
    if (holder !== null) d.windows.focusTab(holder);
    else d.windows.openTab(winOf(id), file);
    return { ok: true };
  }

  /**
   * Writes through the window's guard and turns the outcome into a WriteResult. A save to another folder (Save As or
   * Claude's save to a path) copies the pictures the companion names beside the new file, before the
   * design, whose companion names them; a picture that can't be copied is named in the notes, and one stored under a new name (another
   * picture had its name there) is named so in the companion written and in `renamed`.
   */
  async function save(id: TabId, c: TabCtx, path: string, bytes: Uint8Array, overwrite: boolean, companion: CompanionData): Promise<WriteResult> {
    // A .final.SoH is Finalize's copy, written only by final-copy.ts: Save and Save As never write a design under that name.
    if (/\.final\.soh$/i.test(basename(path))) return refuse(TEXT.finalize.notForSave(basename(path)));
    // What this save writes is no other program's doing: nothing is looked at until it is known.
    const release = c.outside.hold();
    const write = writeDesign(id, c, path, bytes, overwrite, companion);
    const over = write.then(() => undefined, () => undefined);
    c.writing = over;
    try {
      return await write;
    } finally {
      if (c.writing === over) c.writing = null;
      release();
    }
  }
  const changedAt = (c: TabCtx, path: string): WriteResult => ({ ok: false, changedOnDisk: true, ...(c.guard.wasOwn(path) ? {} : { other: true as const }) });

  /** save, with the watch over the texture files held. */
  async function writeDesign(
    id: TabId,
    c: TabCtx,
    path: string,
    bytes: Uint8Array,
    overwrite: boolean,
    companion: CompanionData,
  ): Promise<WriteResult> {
    const other = d.registry.findByPath(path);
    if (other !== null && other !== id) return refuse(TEXT.files.openElsewhere(path));
    // A copy over the design's own file is a save of it.
    const mine = d.registry.pathOf(id);
    const copy = companion.copy === true && !(mine !== null && samePath(mine, path, d.platform));
    if (companion.withoutNotes === true) return writeWithoutNotes(id, c, path, bytes, overwrite, companion.unreadable);
    // What couldn't be read stays as it is: the bytes behind the design go along, and a file beside it is left alone where it
    // is. For anywhere else the session's own work is written, whole.
    await c.keeping;
    let kept: KeptBlock;
    try {
      kept = await blockToKeep(c, path, companion.unreadable);
    } catch (e) {
      return refuse(TEXT.save.failed(path, whySaveFailed(e, d.platform)));
    }
    if (companion.unreadable && companion.anew !== true && kept.block === null && !(await isUnreadOne(path, c.companion, d.platform))) return { ok: false, needAnew: true, path };
    // Where the pictures are now: the old design's folder, or the project folder for a design never saved.
    const pictures = referenceFolderOf(pictureState(c));
    const sameFolder = pictures !== null && samePath(pictures, dirname(path), d.platform);
    const moved = d.registry.pathOf(id) !== path;
    // The paint layers go first (Surface C): a design on disk never names a layer that isn't there. What would refuse
    // the design is looked at before them, and a design that can't be written after all puts them back.
    const named = layerFilesOf(companion.text);
    const listed = (companion.layers ?? []).filter((l) => named.includes(l.file));
    let paint: Awaited<ReturnType<typeof writeLayerFiles>> | null = null;
    const gone: string[] = [];
    // Before any file is written. The write itself looks again.
    if (!overwrite && (await c.guard.changedOnDisk(path).catch(() => false))) return changedAt(c, path);
    if (listed.length) {
      const { writes, need } = await layersToWrite(pictures, dirname(path), sameFolder, listed);
      if (need.length && companion.complete !== true) return { ok: false, needLayers: need, path };
      gone.push(...need);
      if (writes.length) {
        // The recovery copy is brought up to date first: should Drydock stop between two of the files below, it holds the
        // state being saved, whole.
        await c.keeper?.flush();
        const here = new Set(listed.map((l) => l.file));
        paint = await writeLayerFiles(path, writes, named, c.layers.ours, {
          // Under another name the files made so far are the design's of that name too: none of them is this one's alone.
          made: moved ? new Set() : c.layers.made,
          taken: [...textureFilesOf(companion.text), ...Object.keys(companion.unsaved ?? {}), ...[...(companion.layerNames ?? []), ...named].filter((f) => !here.has(f))],
          ...(c.keeper?.onDisk ? { companions: [recoveryCompanionOf(c.keeper.onDisk)] } : {}),
          theirs: c.layers.theirs, wrote: (file, hash) => ownWrites.wrote(id, file, hash),
        });
      }
    }
    // The fonts go before the design too. One written for a design that isn't written after all lies there unused: the next save finds it.
    const lettering = await writeFonts(fonts, pictures, path, companion.unreadable ? null : companion.text);
    // The source files as this window last knew them, for the list.
    const sourceHashes = new Map(textureFilesOf(companion.text).map((f) => [f, c.outside.known(f)]));
    // Where the design's library refs were from before this save (an untitled design's: the folder it kept, else its project).
    const refsFrom = libraryBase(d.registry.pathOf(id), c.libraryAt ?? c.grants.project);
    // The pictures before the design, whose companion names any stored under a new name.
    const copied = pictures === null ? { notes: [], renamed: {} } : await copyReferences(pictures, dirname(path), referenceFilesOf(companion.text));
    // The texture list's sources go along by the same rule. One kept under a new name is renamed in the file written,
    // and goes back with the pictures' renames, so the page renames it in its history too (renamePictures).
    // An unsaved image (Surface B) isn't on disk yet: it is written below, never copied (R16).
    const unsaved = companion.unsaved ?? {};
    // Layers the page holds no pixels of (a missing file, a newer kind) go along as they are.
    const unread = named.filter((f) => !listed.some((l) => l.file === f));
    // Sources only an undo or redo brings back go too (companion.sourceNames), but for a file that is a layer now, which is stored as one.
    const past = (companion.sourceNames ?? []).filter((f) => !named.includes(f));
    const onDisk = [...textureFilesOf(companion.text).filter((f) => !Object.hasOwn(unsaved, f)), ...past, ...unread];
    const textures: { notes: string[]; renamed: Record<string, string> } = pictures === null ? { notes: [], renamed: {} } : await copyTexturesForSaveAs(pictures, dirname(path), onDisk);
    // The unsaved images the texture list names go into the textures folder beside the file, never over a file (R11),
    // before the design that names them; one stored under a new name is renamed in the companion written.
    const fresh = Object.keys(unsaved).length ? await writeUnsavedSources(path, unsaved, textureFilesOf(companion.text)) : { written: [], renamed: {}, notes: [] };
    textures.notes.push(...fresh.notes);
    // A name the state written has an unsaved image under is that image's here, whatever became of a file of that name.
    const names = { ...Object.fromEntries(Object.entries(textures.renamed).filter(([f]) => !Object.hasOwn(unsaved, f))), ...fresh.renamed };
    // Each source's hash goes into the list, under the name the file has here, so a change made while the design is closed is
    // noticed when it opens. Not where the user has still to answer about the file.
    const unsettled = new Set(companion.unsettled ?? []);
    const hashes: Record<string, string> = {};
    const freshHashes: [string, string][] = [];
    for (const [f, known] of sourceHashes) {
      const own = Object.hasOwn(unsaved, f);
      const hash = own ? (fresh.written.includes(f) ? hashOf(Buffer.from(unsaved[f]!, 'base64')) : null) : unsettled.has(f) ? null : known;
      if (hash === null) continue;
      const to = names[f] ?? f;
      hashes[to] = hash;
      if (own) freshHashes.push([to, hash]);
    }
    // Library refs are paths from the design's folder: a save to another folder rebases them, and the page renames them
    // in its history (libraryPaths). A ref no path from the new folder reaches (another drive) stays, with a note.
    const refsTo = dirname(path);
    // Every ref in the page's history (companion.libraryRefs), so a redo never brings back one from the old folder.
    const moving = refsFrom !== null && !samePath(refsFrom, refsTo, d.platform);
    const refs = moving ? libraryRefsOf(companion.text) : [];
    let libraryPaths = moving ? rebaseRefs(refsFrom, refsTo, [...refs, ...(companion.libraryRefs ?? [])]) : {};
    const stranded = moving ? strandedRefs(refsFrom, refsTo, [...refs, ...(companion.libraryRefs ?? [])]) : [];
    // The companion's text with all of that in it comes from the document, which every state of the history then takes the
    // same from. Where nothing was given another name, the text the save began with is it.
    const renamed = { ...copied.renamed, ...textures.renamed };
    const into = Object.fromEntries(fresh.written.map((f) => [f, fresh.renamed[f] ?? f]));
    const elsewhere = named.length > 0 && !sameFolder;
    const asked = (): SaveWritten => ({ save: companion.save ?? 0, moved: elsewhere, renamed, written: into, layers: { ...(paint?.written ?? {}), ...lettering.renamed }, sources: hashes, libraryPaths });
    const ask = async (): Promise<CompanionData> => {
      const w = asked();
      if ([w.renamed, w.written, w.layers, w.sources, w.libraryPaths].every((m) => Object.keys(m).length === 0)) return companion;
      if (!d.saveText) throw new Error(TEXT.save.workerStopped);
      const texts = await d.saveText(id, w);
      return { ...companion, text: texts.companionText, overExisting: texts.companionTextOverExisting };
    };
    const libraryNotes: string[] = [];
    // One write of the design with its companion inside, whole or not at all: until it is done, the file is as it was, and
    // only new files lie beside it, which the next save finds and uses.
    let inside: Inside;
    let file: Uint8Array;
    let takenOut: TakenOut | null = null;
    const goesOn = c.copyOf !== null && samePath(c.copyOf, path, d.platform);
    let r: 'written' | 'changed-on-disk';
    try {
      const written = await ask().catch((e: unknown) => {
        // The library paths are the one part the core may refuse by itself: the rest is worth writing without them.
        if (Object.keys(libraryPaths).length === 0) throw e;
        libraryPaths = {};
        libraryNotes.push(TEXT.save.librariesKept(messageOf(e)));
        return ask();
      });
      inside = await insideFor(path, written, c.companion, kept.block, d.platform);
      if (inside.block !== null && (kept.there || (inside.lost && !isNewer(inside.block)))) inside.notes = [TEXT.companion.leftInside(path, inside.lost)];
      file = inside.block !== null ? withBlock(bytes, inside.block) : inside.text !== null ? withCompanion(bytes, inside.text) : bytes;
      // Preserve untouched DRMODPK\x1a bytes verbatim (even for uninstalled packs), or write explicitly updated set.
      if (!c.bundledPacksDirty && c.rawPackChunk !== null) {
        file = withRawModPackChunk(file, c.rawPackChunk);
      } else if (c.bundledPacks !== null && c.bundledPacks.length > 0) {
        file = writeModPackChunk(file, c.bundledPacks);
      }
    } catch (e) {
      // No reason to keep the ship itself from the disk: the page asks, and sends it again without its notes.
      await paint?.undo();
      return { ok: false, noNotes: messageOf(e), path };
    }
    // Notes in the file that this design didn't go on from are kept on this PC before they are written over.
    if (!goesOn || overwrite) {
      try {
        takenOut = await keepGone(path, inside.block ?? (inside.text === null ? null : file.subarray(bytes.length)), d.copies ?? null);
      } catch (e) {
        await paint?.undo();
        return refuse(TEXT.companion.goneNotKept(path, systemSaid(e) || messageOf(e)));
      }
    }
    try {
      r = copy ? await c.guard.writeCopy(path, file, overwrite) : await c.guard.write(path, file, overwrite);
    } catch (e) {
      await paint?.undo();
      // Built from the design's path: the system's message names the temporary file.
      return refuse(TEXT.save.failed(path, whySaveFailed(e, d.platform)));
    }
    if (r === 'changed-on-disk') {
      await paint?.undo();
      return changedAt(c, path);
    }
    // The design file is this window's from here on, but for a copy's.
    if (!copy) c.doubt = false;
    // In another folder no file is known, whatever the old one's was. A copy there leaves what is known here.
    if (!sameFolder && !copy) {
      c.layers = noLayers();
      c.outside.moved();
    } else if (moved) c.layers.made.clear();
    if (sameFolder || !copy) {
      for (const to of Object.values(paint?.written ?? {})) {
        c.layers.ours.add(to.file.toLowerCase());
        c.layers.theirs.delete(to.file.toLowerCase());
        c.outside.wrote(to.file, to.sha256);
      }
      // A file another program changed unnoticed, which this save left as it is, is news the page should have.
      for (const f of paint?.outside ?? []) c.outside.check(f);
      // Those a copy made are the copy's too.
      if (!copy) for (const f of paint?.created ?? []) c.layers.made.add(f.toLowerCase());
      for (const [to, hash] of freshHashes) c.outside.wrote(to, hash);
    }
    if (!copy) {
      c.picturesAt = null; // the pictures are beside the file now
      c.libraryAt = null;
      d.registry.setPath(id, path);
      if (moved) {
        c.ownCopy = null;
        d.docMeta?.(id, path, false);
        noteRecentFile(path);
      }
    }
    c.grants.grantFile(path);
    const rebased = Object.keys(libraryPaths).length > 0;
    if (takenOut !== null && !(goesOn && takenOut.had && inside.text !== null)) inside.notes.push(TEXT.companion.goneKept(path, takenOut.unread));
    if (inside.retires) inside.notes.push(...(await retireCompanion(path, c.companion, d.platform)));
    if (inside.text !== null && companion.anew && !inside.lost) inside.notes.push(TEXT.companion.begunAnew(path, c.companion));
    if (!copy) {
      if (inside.whole || inside.block !== null) c.companion = null;
      c.block = inside.block;
      if (c.bundledPacksDirty) {
        c.rawPackChunk = c.bundledPacks && c.bundledPacks.length > 0 ? extractRawModPackChunk(file) : null;
        c.bundledPacksDirty = false;
      }
    }
    if (inside.whole) {
      // The text whole, with the places of the libraries, which the file doesn't name.
      try {
        await d.copies?.keep(path, inside.text, goesOn);
      } catch (e) {
        inside.notes.push(TEXT.companion.copyNotKept(systemSaid(e) || messageOf(e)));
      }
      if (!copy) {
        c.copyOf = path;
        c.older = false;
      }
    }
    // The old bytes of the layers go once the files that name the new ones are written.
    await paint?.done();
    if (!sameFolder && !copy) c.outside.start();
    // What isn't in a file is still the window's alone, and the save says so (leftUnsaved): the companion, which alone
    // names the layers, a layer or a new source image.
    const companionLost = inside.lost || (named.length > 0 && inside.text === null);
    const paintNotes = [...(paint?.notes ?? []), ...lettering.notes, ...gone.map((f) => TEXT.surface.paint.layerGone(f)), ...(companionLost && named.length > 0 ? [TEXT.surface.paint.companionUnsaved] : [])];
    const sources = new Set(textureFilesOf(companion.text));
    const imagesLeft = Object.keys(unsaved).some((f) => sources.has(f) && !fresh.written.includes(f));
    const leftUnsaved = companionLost || gone.length > 0 || (paint?.failed.length ?? 0) > 0 || imagesLeft;
    if (!copy) c.copyOwed = leftUnsaved;
    // A library saved: every other tab, in every window, hears its id and updates the props it places from it. 
    const libraryId = inside.text === null ? null : libraryIdOfText(inside.text);
    if (libraryId !== null) for (const tab of ctxs.keys()) if (tab !== id) d.windows.send(tab, CHANNELS.librarySaved, libraryId);
    return {
      ok: true,
      path,
      notes: [...inside.notes, ...copied.notes, ...textures.notes, ...libraryNotes, ...stranded.map((ref) => TEXT.props.notRebased(ref)), ...paintNotes],
      ...(Object.keys(renamed).length > 0 ? { renamed } : {}),
      ...(rebased ? { libraryPaths } : {}),
      ...(fresh.written.length ? { written: into } : {}),
      ...(Object.keys(paint?.written ?? {}).length + Object.keys(lettering.renamed).length ? { layers: { ...(paint?.written ?? {}), ...lettering.renamed } } : {}),
      ...(elsewhere ? { moved: true as const } : {}),
      ...(inside.text !== null && Object.keys(hashes).length ? { sources: hashes } : {}),
      ...(leftUnsaved ? { leftUnsaved: true as const } : {}),
      ...(copy ? { copied: true as const } : {}),
      ...(paint?.outside.length ? { outside: [...paint.outside] } : {}),
    };
  }

  /** The bytes a save puts back behind the design as they are, and whether they were found in the file there, not read with the design. */
  interface KeptBlock {
    readonly block: Uint8Array | null;
    readonly there: boolean;
  }

  /**
   * What stays behind the design at `path` when the open one's notes couldn't be read. A design from a recovery copy doesn't
   * know what that was: it may well be what is in the file there. So it is with a design's own file, where another program may
   * have put notes since. Throws when the file is there and can't be read.
   */
  async function blockToKeep(c: TabCtx, path: string, unreadable: boolean): Promise<KeptBlock> {
    if (!unreadable) return { block: null, there: false };
    if (c.block !== null) return { block: c.block, there: false };
    const own = c.companion === null || samePath(c.companion, resolve(companionPathOf(path)), d.platform);
    return { block: own ? await blockAt(path) : null, there: true };
  }

  /**
   * The ship alone, as the user agreed when its companion couldn't be had. The files beside it aren't touched, and the notes
   * the file had are the PC's copy, with which it is opened next time; notes that couldn't be read stay in it. To another file it is a copy: the window stays
   * on the design it has, whose pictures and layers lie beside its own file.
   */
  async function writeWithoutNotes(id: TabId, c: TabCtx, path: string, bytes: Uint8Array, overwrite: boolean, unreadable: boolean): Promise<WriteResult> {
    await c.keeping;
    const mine = d.registry.pathOf(id);
    const own = mine !== null && samePath(mine, path, d.platform);
    let kept: KeptBlock, gone: TakenOut | null;
    try {
      if (!overwrite && (await c.guard.changedOnDisk(path).catch(() => false))) return changedAt(c, path);
      kept = await blockToKeep(c, path, unreadable);
    } catch (e) {
      return refuse(TEXT.save.failed(path, whySaveFailed(e, d.platform)));
    }
    try {
      gone = await keepGone(path, kept.block, d.copies ?? null);
    } catch (e) {
      return refuse(TEXT.companion.goneNotKept(path, systemSaid(e) || messageOf(e)));
    }
    let file = kept.block === null ? bytes : withBlock(bytes, kept.block);
    try {
      if (!c.bundledPacksDirty && c.rawPackChunk !== null) {
        file = withRawModPackChunk(file, c.rawPackChunk);
      } else if (c.bundledPacks !== null && c.bundledPacks.length > 0) {
        file = writeModPackChunk(file, c.bundledPacks);
      }
    } catch (e) {
      return refuse(TEXT.save.failed(path, messageOf(e)));
    }
    try {
      if (!own) await writeFileAtomic(path, file);
      else if ((await c.guard.write(path, file, overwrite)) === 'changed-on-disk') return changedAt(c, path);
    } catch (e) {
      return refuse(TEXT.save.failed(path, whySaveFailed(e, d.platform)));
    }
    if (own) c.doubt = false;
    // The notes are the window's alone: its recovery copy is brought up to date.
    c.copyOwed = true;
    const said = kept.block !== null ? TEXT.companion.savedUnread(path) : own && unreadable && c.companion !== null ? TEXT.companion.leftAloneUnsaved(c.companion) : own ? TEXT.companion.savedWithout(path) : TEXT.companion.copiedWithout(path);
    return { ok: true, path, notes: [said, ...(gone === null ? [] : [TEXT.companion.goneKept(path, gone.unread)])], leftUnsaved: true, withoutNotes: true };
  }

  /**
   * The notes in the file just opened become the PC's copy, as a save outside Drydock drops them from the file. The copy
   * there of other notes becomes an earlier one. Text that can't be used stays in the file alone.
   */
  function keepOpened(c: TabCtx, path: string, text: string): void {
    const { copies } = d;
    if (!copies) return;
    c.keeping = (async () => {
      const there = await copies.find(path);
      if (there?.text === text || !readCompanion(text).readable) return;
      await copies.keepFound(path, text);
      if (c.guard.path !== path) return;
      c.follows = path;
      if (!c.older) c.copyOf = path;
    })().catch((e: unknown) => console.warn(`the notes of ${path} couldn't be copied: ${messageOf(e)}`));
  }

  /**
   * Puts a design file first in the recent files (Settings.recentFiles), and tells every window's strip (an open empty
   * pane lists them). Only main writes the list, from a file it opened or saved; a settings file that can't be read is
   * left alone (SettingsStore.update) and the file still opens.
   */
  function noteRecentFile(path: string): void {
    // A recovery copy ("Recovered, never saved") is no design file to come back to.
    if (isRecoveryName(path)) return;
    try {
      const s = d.settings.read();
      const next = noteRecent(s.recentFiles, path, s.recentCount, d.platform);
      if (next.length === s.recentFiles.length && next.every((p, i) => p === s.recentFiles[i])) return;
      const saved = d.settings.update({ recentFiles: next });
      d.settingsChanged?.(saved);
    } catch {
      // Not remembering a file is no reason to stop opening or saving it.
    }
  }

  function broadcastSettings(s: Settings): void {
    for (const id of ctxs.keys()) d.windows.send(id, CHANNELS.settings, s);
    d.settingsChanged?.(s);
  }

  /**
   * Opens `path` in window `win`: the tab that has it open, or keeps it as its own recovery copy, is shown (in any
   * window), else a new tab at the end of `win`'s strip holds it. The new tab's page reads it as a start file (its
   * claim and grant come with the tab).
   */
  function openIn(win: WinId, path: string): void {
    const file = resolve(path);
    const holder = d.registry.findByPath(file) ?? (isRecoveryName(file) ? holderOf(file) : null);
    if (holder !== null) d.windows.focusTab(holder);
    else d.windows.openTab(win, file);
  }

  /** Opens `file` in a new window, or shows the tab that has it open. The opener is a tab, or a window with no tab (`fromWin`). */
  function openElsewhere(file: string, from: TabId | null, fromWin?: WinId): void {
    const other = d.registry.findByPath(file);
    if (other !== null) d.windows.focusTab(other);
    else d.windows.create({ file, from, ...(fromWin === undefined ? {} : { fromWin }) });
  }

  return {
    /**
     * Sets up a window main has made, before its tabs. Its project is the opener tab's window's, else the default
     * project, else the last project.
     */
    addWindow(win: WinId, o: { from: TabId | null; fromWin?: WinId }): void {
      const opener = o.fromWin ?? (o.from === null ? null : d.tabs.windowOf(o.from));
      const from = opener === null ? undefined : wins.get(opener);
      const saved = d.settings.read();
      wins.set(win, { project: from?.project ?? saved.defaultProject ?? saved.lastProject });
    },

    /** Sets up a tab main has made in window `win`, with `file` granted to it or none. It takes its window's project. */
    addTab(id: TabId, win: WinId, file: string | null): void {
      const w = wins.get(win);
      if (!w) throw new Error(`No window ${win}.`);
      const grants = new PathGrants();
      grants.setProject(w.project);
      const windowFiles = d.windowFiles?.(id, grants) ?? null;
      const files: FilesLike = windowFiles ?? { setProject: () => undefined, allow: (f) => grants.grantFile(f) };
      files.setProject(grants.project);
      const initial = file === null ? null : resolve(file);
      const guard = d.newGuard();
      const stopDisk = guard.onDisk((e) => d.windows.send(id, CHANNELS.disk, e));
      const keeper = d.keeper?.(id) ?? null;
      const outside = new OutsideFiles({
        watch: d.watchFolder ?? watchTextures,
        folder: () => {
          const c = ctxs.get(id);
          if (!c) return null;
          const w = pictureState(c);
          return textureFolderOf(w.designPath, w.projectRoot);
        },
        tell: (news) => d.windows.send(id, CHANNELS.outside, news),
        later: (path, times) => changedSince(d.fileTimes?.(path, times) ?? times, ctxs.get(id)?.savedAt ?? null),
        doubt: () => ctxs.get(id)?.doubt === true,
        othersWrite: (path, hash) => ownWrites.othersWrite(id, path, hash),
      });
      ctxs.set(id, { outside, savedAt: null, doubt: false, guard, grants, files, windowFiles, initial, doc: null, stateSeq: 0, model: null, closing: false, answered: null, asking: false, saves: new Map(), writing: null, stopDisk, pending: null, companion: null, block: null, rawPackChunk: null, bundledPacks: null, bundledPacksDirty: false, copyOf: null, follows: null, older: false, keeping: Promise.resolve(), keeper, offered: null, layers: noLayers(), copyOwed: false, ownCopy: null, picturesAt: null, libraryFolders: [], libraryAt: null });
      d.registry.add(id, null);
      // Claimed now, so the file isn't opened elsewhere before this tab's page asks for it; granted once it loads.
      if (initial !== null) d.registry.claim(id, initial);
    },

    removeTab(id: TabId): void {
      const c = ctxs.get(id);
      if (!c) return;
      dropSaves(c);
      c.stopDisk();
      c.guard.close();
      c.outside.close();
      // Its copy names are free for other tabs; the files stay as they are.
      c.keeper?.dispose();
      placed.forget(id);
      ctxs.delete(id);
      const file = d.registry.pathOf(id);
      d.registry.remove(id);
      forgetTaken(id);
      if (file !== null) dropSentRooms(file);
    },

    /** Drops a window's part; its tabs went first (removeTab). */
    removeWindow(win: WinId): void {
      wins.delete(win);
    },

    hasTab(id: TabId): boolean {
      return ctxs.has(id);
    },

    hasWin(win: WinId): boolean {
      return wins.has(win);
    },

    /** The project folder window `win`'s tabs share, or null (none, or no such window). */
    projectOf(win: WinId): string | null {
      return wins.get(win)?.project ?? null;
    },

    grantsOf(id: TabId): PathGrants {
      return ctxOf(id).grants;
    },

    /** A WindowFiles holding window `win`'s project and nothing allowed beyond it: open_design's check for a window with no tab. */
    windowFilesOf(win: WinId): WindowFiles {
      return WindowFiles.forEmptyWindow(wins.get(win)?.project ?? null);
    },

    /** The window's WindowFiles (Claude's file rule); throws for a window made without one. */
    filesOf(id: TabId): WindowFiles {
      const f = ctxOf(id).windowFiles;
      if (!f) throw new Error(`Window ${id} has no file rule for Claude.`);
      return f;
    },

    /** What decides where the window's reference pictures are (its design's file, then the folder its pictures went to or its project), for the tests. */
    pictureStateOf(id: TabId): { designPath: string | null; projectRoot: string | null } {
      return pictureState(ctxOf(id));
    },

    documentOf(id: TabId): DocumentState | null {
      return ctxs.get(id)?.doc ?? null;
    },

    modelOf(id: TabId): ModelMenuState | null {
      return ctxs.get(id)?.model ?? null;
    },

    /**
     * The tab with `path` open or opening it, in any window, or keeping it as its own recovery copy (as readInto looks
     * for it): where Claude's open_design switches to, and how it knows a new tab opened the file.
     */
    tabWith(path: string): TabId | null {
      return d.registry.findByPath(path) ?? (isRecoveryName(path) ? holderOf(path) : null);
    },

    async initialFile(id: TabId): Promise<OpenResult | null> {
      const c = ctxOf(id);
      if (c.initial === null) return null;
      // When it isn't read (missing, refused or open elsewhere), the tab stays on the blank design its page started with.
      return readInto(id, c, c.initial);
    },

    async openDialog(id: TabId): Promise<OpenResult> {
      const c = ctxOf(id);
      const start = c.grants.project ?? (c.guard.path ? dirname(c.guard.path) : null);
      showFor(id);
      const picked = await d.dialogs.open(winOf(id), start);
      if (picked === null) return { ok: false, cancelled: true };
      return readInto(id, c, resolve(picked));
    },

    async openPath(id: TabId, path: unknown): Promise<OpenResult> {
      const c = ctxOf(id);
      if (typeof path !== 'string' || !isAbsolute(path) || !(await c.grants.mayRead(path))) {
        return refuse(TEXT.files.notAllowed(String(path)));
      }
      return readInto(id, c, resolve(path));
    },

    /** Open Folder: the picked folder becomes the project of the tab's window, for every tab in it. */
    async openFolderDialog(id: TabId): Promise<ProjectInfo | null> {
      ctxOf(id);
      const win = winOf(id);
      const root = await d.dialogs.openFolder(win);
      if (root === null) return null;
      const w = wins.get(win);
      if (w) w.project = root;
      for (const tab of d.tabs.tabsOf(win)) {
        const c = ctxs.get(tab);
        if (!c) continue;
        c.grants.setProject(root);
        c.files.setProject(c.grants.project);
      }
      // The other tabs' project lists show the new folder (the asking tab reads the answer).
      projectChanged(win, id);
      // Only main records the last and recent projects, and only from a folder the user picked here.
      try {
        const s = d.settings.read();
        d.settings.update({ lastProject: root, recentProjects: [root, ...s.recentProjects] });
      } catch {
        // A settings file that can't be read is left alone (SettingsStore.update); the project still opens.
      }
      return projectInfo(root);
    },

    async project(id: TabId): Promise<ProjectInfo | null> {
      const root = ctxOf(id).grants.project;
      return root === null ? null : projectInfo(root);
    },

    /**
     * The settings folder's copies of designs never saved that no window holds: what a window with no project left when
     * the whole app stopped. The project list offers them with Open and Discard, with or without a project.
     */
    async keptCopies(id: TabId): Promise<string[]> {
      ctxOf(id);
      const dir = d.recoveryDir;
      return dir === undefined ? [] : recoveredIn(dir);
    },

    /** The copies of designs' notes on this PC, for File › Bring Back Drydock's Notes. */
    async notesCopies(id: TabId): Promise<NotesCopy[]> {
      ctxOf(id);
      return ((await d.copies?.list()) ?? []).map((x) => ({ id: x.id, name: basename(x.ship).replace(/\.soh$/i, ''), file: x.ship, savedAt: x.savedAt }));
    },

    /** One of them, for the tab's design, which may load the paint layers it has on record. */
    async readNotes(id: TabId, copy: unknown): Promise<string | null> {
      const c = ctxOf(id);
      const found = typeof copy === 'string' ? ((await d.copies?.read(copy)) ?? null) : null;
      if (found === null) return null;
      for (const [file, hashes] of layerHashesOf(found.text)) c.layers.recorded.set(file, new Set([...(c.layers.recorded.get(file) ?? []), ...hashes]));
      return found.text;
    },

    /**
     * Said once when the app starts in its first tab, when the settings folder holds copies of designs never saved: null
     * when it holds none. A window started with no file lists them on its start page instead (keptForWindow).
     */
    async startNotice(): Promise<string | null> {
      const dir = d.recoveryDir;
      if (dir === undefined) return null;
      const n = (await recoveredIn(dir)).length;
      return n === 0 ? null : TEXT.recovery.keptAtStart(n);
    },

    async write(id: TabId, path: unknown, bytes: unknown, overwriteChanged: unknown, companion: unknown): Promise<WriteResult> {
      const c = ctxOf(id);
      const comp = companionData(companion);
      if (!isBytes(bytes) || typeof overwriteChanged !== 'boolean' || comp === null) {
        throw new Error('write: a path, bytes, a yes or no and the companion');
      }
      if (typeof path !== 'string' || !isAbsolute(path) || !(await c.grants.mayWrite(path))) {
        return refuse(TEXT.files.notAllowed(String(path)));
      }
      return save(id, c, resolve(path), bytes, overwriteChanged, comp);
    },

    async saveAsDialog(id: TabId, suggestedName: unknown, bytes: unknown, companion: unknown): Promise<WriteResult> {
      const c = ctxOf(id);
      const comp = companionData(companion);
      if (!isBytes(bytes) || comp === null) throw new Error('saveAsDialog: a name, bytes and the companion');
      const folder = c.grants.project ?? (c.guard.path ? dirname(c.guard.path) : d.documentsDir());
      showFor(id);
      const target = await d.dialogs.saveAs(winOf(id), join(folder, saveAsName(suggestedName)), { copy: comp.copy === true, byClaude: comp.byClaude === true });
      if (target === null) return { ok: false, cancelled: true };
      const abs = resolve(target);
      const other = d.registry.findByPath(abs);
      if (other !== null && other !== id) return refuse(TEXT.files.openElsewhere(abs));
      // The user picked it: the window and Claude may use it.
      c.files.allow(abs);
      // The dialog already asked about replacing an existing file, so the save goes over whatever is there.
      return save(id, c, abs, bytes, true, comp);
    },

    /** The open dialog for a reference picture, and the picked file's bytes (64 MB at most). */
    async pickReferenceImage(id: TabId): Promise<{ ok: true; name: string; bytes: Uint8Array } | { ok: false; reason: string }> {
      const c = ctxOf(id);
      const pick = d.dialogs.pickImage;
      if (!pick) return { ok: false, reason: 'cancelled' };
      const picked = await pick(winOf(id), referenceFolderOf(pictureState(c)));
      if (picked === null) return { ok: false, reason: 'cancelled' };
      const name = basename(picked);
      try {
        if ((await stat(picked)).size > MAX_REFERENCE_BYTES) return { ok: false, reason: TEXT.reference.tooBig(name) };
        return { ok: true, name, bytes: new Uint8Array(await readFile(picked)) };
      } catch (e) {
        return { ok: false, reason: TEXT.reference.unreadable(name, systemSaid(e) || codeOf(e)) };
      }
    },

    /** A font for a text or a screen style: the open dialog, then the font kept in Drydock's own folder by its hash. The next save puts it beside the design. */
    async pickFont(id: TabId): Promise<PickedFont> {
      ctxOf(id);
      const picked = await d.dialogs.pickFont?.(winOf(id), null);
      return picked == null ? { ok: false, reason: 'cancelled' } : takeFont(fonts, picked);
    },

    /** The fonts the page's design names (`{ file, sha256 }`), from its textures folder or Drydock's own. */
    async readFonts(id: TabId, asked: unknown): Promise<FontGiven[]> {
      return fontsFor(fonts, referenceFolderOf(pictureState(ctxOf(id))), asked);
    },

    /** Add › Kit Piece…: the open dialog for a library design, and the picked file's bytes (MAX_KIT_BYTES at most). */
    async pickKitLibrary(id: TabId): Promise<{ ok: true; name: string; bytes: Uint8Array } | { ok: false; reason: string }> {
      const c = ctxOf(id);
      const pick = d.dialogs.pickKit;
      if (!pick) return { ok: false, reason: 'cancelled' };
      const picked = await pick(winOf(id), c.grants.project ?? (c.guard.path ? dirname(c.guard.path) : null));
      if (picked === null) return { ok: false, reason: 'cancelled' };
      const name = basename(picked);
      try {
        if ((await stat(picked)).size > MAX_KIT_BYTES) return { ok: false, reason: TEXT.add.kitTooBig(name) };
        return { ok: true, name, bytes: new Uint8Array(await readFile(picked)) };
      } catch (e) {
        return { ok: false, reason: TEXT.add.kitUnreadable(name, systemSaid(e) || codeOf(e)) };
      }
    },

    async mods(_id: TabId): Promise<ModsFound> {
      return d.mods ? d.mods() : { mods: [], left: [] };
    },

    /** Preview's target: the open dialog for a ship's design, and the picked file's bytes, 64 MiB at most. Read only: no guard takes the file and nothing watches it. */
    async pickTargetShip(id: TabId): Promise<{ ok: true; name: string; bytes: Uint8Array } | { ok: false; reason: string }> {
      const c = ctxOf(id);
      const pick = d.dialogs.pickTarget;
      if (!pick) return { ok: false, reason: 'cancelled' };
      const picked = await pick(winOf(id), c.grants.project ?? (c.guard.path ? dirname(c.guard.path) : null));
      if (picked === null) return { ok: false, reason: 'cancelled' };
      const name = basename(picked);
      try {
        if ((await stat(picked)).size > MAX_KIT_BYTES) return { ok: false, reason: TEXT.preview.fight.target.tooBig(name) };
        return { ok: true, name: name.replace(/\.soh$/i, ''), bytes: new Uint8Array(await readFile(picked)) };
      } catch (e) {
        return { ok: false, reason: TEXT.preview.fight.target.unreadable(name, systemSaid(e) || codeOf(e)) };
      }
    },

    /** File › Import…: the open dialog for a model file, and the picked file's bytes and format (readModelFile: MAX_MODEL_BYTES at most). */
    async pickModelFile(id: TabId): Promise<ModelFile | { ok: false; reason: 'cancelled' }> {
      const c = ctxOf(id);
      const pick = d.dialogs.pickModel;
      if (!pick) return { ok: false, reason: 'cancelled' };
      const picked = await pick(winOf(id), c.grants.project ?? (c.guard.path ? dirname(c.guard.path) : null));
      if (picked === null) return { ok: false, reason: 'cancelled' };
      return readModelFile(picked);
    },

    /**
     * File › Export…: the save dialog for a model file, starting at the page's suggested name in the project folder or
     * the design's (else Documents), and the bytes written where the user chose. The page hears the file's name only.
     * A name that isn't .obj or .glb, or bytes that aren't bytes, are refused before any dialog.
     */
    async saveExport(id: TabId, name: unknown, bytes: unknown): Promise<ExportWritten | { ok: false; reason: 'cancelled' }> {
      const c = ctxOf(id);
      const ask = d.dialogs.saveExport;
      const named = exportName(name);
      if (named === null || !isBytes(bytes)) return { ok: false, reason: TEXT.exporter.notModel };
      if (!ask) return { ok: false, reason: 'cancelled' };
      const dir = c.grants.project ?? (c.guard.path ? dirname(c.guard.path) : d.documentsDir());
      const chosen = await ask(winOf(id), join(dir, named.name), named.format);
      if (chosen === null) return { ok: false, reason: 'cancelled' };
      // A Linux save dialog can give a typed name back without the filter's ending: it gets the format's. The dialog's
      // overwrite question was about the name it gave, so a file already at the completed path is never written over.
      const picked = completeExportPath(chosen, named.format);
      if (picked === null) return { ok: false, reason: TEXT.exporter.notModel };
      if (picked.added && existsSync(picked.path)) return { ok: false, reason: TEXT.exporter.exists(basename(picked.path)) };
      return (d.writeExport ?? ((p, b) => writeExport(p, b, d.platform)))(picked.path, bytes);
    },

    /**
     * View › Save View as Image: the save dialog for a PNG, starting at the page's suggested name in the project folder
     * or the design's (else Documents), and the bytes written where the user chose; the page hears the file's name only.
     * As an export, a name the dialog gave back without .png gets it, and a file already at that name is never written over.
     */
    async saveImage(id: TabId, name: unknown, png: unknown): Promise<ExportWritten | { ok: false; reason: 'cancelled' }> {
      const c = ctxOf(id);
      const ask = d.dialogs.saveImage;
      const named = imageName(name);
      if (named === null || !isBytes(png) || !isViewPng(png)) return { ok: false, reason: TEXT.viewImage.notPng };
      if (!ask) return { ok: false, reason: 'cancelled' };
      const dir = c.grants.project ?? (c.guard.path ? dirname(c.guard.path) : d.documentsDir());
      const chosen = await ask(winOf(id), join(dir, named));
      if (chosen === null) return { ok: false, reason: 'cancelled' };
      const picked = completeExportPath(chosen, 'png');
      if (picked === null) return { ok: false, reason: TEXT.viewImage.notPng };
      if (picked.added && existsSync(picked.path)) return { ok: false, reason: TEXT.viewImage.exists(basename(picked.path)) };
      return (d.writeExport ?? ((p, b) => writeExport(p, b, d.platform)))(picked.path, png);
    },

    async storeReference(id: TabId, name: unknown, png: unknown): Promise<{ ok: true; file: string; at: string } | { ok: false; reason: string }> {
      const c = ctxOf(id);
      const w = pictureState(c);
      const r = await storeReferenceHandler(w, name, png);
      if (r.ok) keepPictures(c, w);
      return r;
    },

    /** A texture's source kept in the window's textures folder, which goes where its pictures go (pictureState). */
    async placeTexture(id: TabId, name: unknown, bytes: unknown, rgba: unknown, avoid?: unknown): Promise<{ ok: true; file: string; original?: string; created: string[] } | { ok: false; reason: string }> {
      const c = ctxOf(id);
      const w = pictureState(c);
      const r = await placeTextureHandler(w, name, bytes, rgba, avoid);
      if (r.ok) {
        keepPictures(c, w);
        // The files written new are the tab's to take back if the edit that was to use them is refused (unplaceTexture).
        placed.placed(id, w, r);
      }
      return r;
    },

    /** Takes back files placeTexture wrote for this tab, for an edit that was refused; any other path is left alone. */
    async unplaceTexture(id: TabId, files: unknown): Promise<string[]> {
      return placed.remove(id, pictureState(ctxOf(id)), files);
    },

    /** The edit that used these placed files was accepted: they are the texture list's now, never taken back. */
    keepPlacedTexture(id: TabId, files: unknown): void {
      placed.kept(id, pictureState(ctxOf(id)), files);
    },

    /** The texture list's source PNGs from the window's textures folder, which goes where its pictures go (pictureState). */
    async textureSources(id: TabId, files: unknown): Promise<Record<string, Uint8Array>> {
      const c = ctxOf(id);
      const got = await textureSourcesHandler(pictureState(c), files);
      const { recorded, read } = c.layers;
      for (const [f, bytes] of Object.entries(got)) {
        const hashes = recorded.get(f.toLowerCase());
        if (hashes?.has(hashOf(bytes))) read.add(f.toLowerCase());
        else read.delete(f.toLowerCase());
        c.outside.read(f, hashOf(bytes));
      }
      return got;
    },

    /** The page loaded these as the design's paint layers: a save may replace those main read for it as the files on record. */
    layersLoaded(id: TabId, files: unknown): void {
      const { read, ours, theirs } = ctxOf(id).layers;
      if (Array.isArray(files)) for (const f of files) if (typeof f === 'string' && read.has(f.toLowerCase())) {
        ours.add(f.toLowerCase());
        theirs.delete(f.toLowerCase());
      }
    },

    /** The texture files the page's design names now: watched for what other programs save there. */
    watchTextures(id: TabId, files: unknown, known?: unknown): void {
      ctxs.get(id)?.outside.setFiles(files, known);
    },

    /** The page is about to save: these files are looked at now. */
    async lookOutside(id: TabId, files: unknown): Promise<OutsideNews[]> {
      return ctxOf(id).outside.look(files);
    },

    /**
     * One of the watched files for the page, as another program left it. It isn't this tab's file any more, whatever it was,
     * until a save writes it, the bytes the design had on record when it was opened included.
     */
    async outsideFile(id: TabId, file: unknown): Promise<OutsideRead> {
      const c = ctxOf(id);
      return c.outside.take(file, (name) => {
        const f = name.toLowerCase();
        c.layers.ours.delete(f);
        c.layers.made.delete(f);
        c.layers.theirs.add(f);
        c.layers.read.delete(f);
      });
    },

    /** The Surface tab's From the clipboard: the system clipboard's picture as PNG bytes, or null. */
    async clipboardImage(): Promise<Uint8Array | null> {
      if (!d.systemClip) return null;
      try {
        return await clipboardPng(await d.systemClip());
      } catch {
        return null;
      }
    },

    /**
     * Ctrl+C: the window's clip goes on the app clipboard, in place of the one before. False for something that isn't a
     * clip, or one past 64 MiB (AppClipboard.set refuses it), and the clip stays as it was.
     */
    async clipCopy(id: TabId, clip: unknown): Promise<boolean> {
      ctxOf(id);
      let c = clipFromPage(clip);
      if (c === null || !d.clipboard) return false;
      const seq = ++copies;
      // A clip with props keeps the library tab's file as its source, for the ref at paste: only a library's (its
      // companion file holds a library id). A tab with no file, or a design that isn't a library, gives a plain clip; a
      // library whose companion can't be read gives one carrying why, for the paste to say.
      let source = c.props ? d.registry.pathOf(id) : null;
      let plainWhy: string | null = null;
      if (source !== null) {
        const at = await readLibraryAt(source, 'missing');
        const why = at.ok || at.reason !== 'unreadable' ? null : (at.detail ?? '');
        if (why !== null) plainWhy = TEXT.props.plainUnread(basename(source), why);
        if (!at.ok) source = null;
      }
      if (c.props && source === null) {
        const { props: _dropped, ...plain } = c;
        c = plainWhy === null ? plain : { ...plain, plainWhy };
      }
      // A copy that started before the clip on the clipboard now is older than it: the newer clip stays.
      if (seq < copied) return true;
      try {
        d.clipboard.set(c, source);
        copied = seq;
        return true;
      } catch {
        return false;
      }
    },

    /**
     * Ctrl+V: the clip on the app clipboard, whichever window copied it (closed since, too), or null. A clip with props
     * gets the library's ref from this tab's design folder (else its window's project), and a note when that ref leads
     * where this tab doesn't read libraries (another project). With no folder, or no ref reaching the library (another
     * drive), it comes without its props, to paste plain, and `plainWhy` says why.
     */
    clipPaste(id: TabId): ClipData | null {
      const c = ctxOf(id);
      const clip = d.clipboard?.get() ?? null;
      if (!clip?.props) return clip;
      const source = d.clipboard?.source() ?? null;
      const { props, ...plain } = clip;
      if (source === null) return plain;
      const { base, allowed, only } = libraryPlace(id, c);
      if (base === null) return { ...plain, plainWhy: TEXT.props.plainNoFolder };
      const ref = refFor(base, source);
      if (ref === null) return { ...plain, plainWhy: TEXT.props.plainOtherDrive(basename(source)) };
      pinLibraryBase(id, c, base);
      const readable = !('problem' in resolveLibrary(base, ref, allowed, only));
      return { ...plain, props: { ...props, ref, ...(readable ? {} : { note: TEXT.props.pastedOutside(ref) }) } };
    },

    /** Whether the app clipboard holds a clip: a page asks once as it starts, then hears of each change. */
    clipHeld(id: TabId): boolean {
      ctxOf(id);
      return d.clipboard?.has === true;
    },

    /**
     * Reads the prop library at `ref` (from the tab's design folder, else its window's project), or with `ref` null the
     * project's Props.SoH, when it lies in a folder this tab may read libraries in (libraryPlace). The page gets the
     * ref, never the path.
     */
    async readLibrary(id: TabId, ref: unknown): Promise<LibraryRead> {
      const c = ctxOf(id);
      // Drydock's own set is at no path of the user's, so none of the folder rules below are its.
      if (ref === FURNITURE_REF) return readFurniture();
      const { base, allowed, only } = libraryPlace(id, c);
      let want: unknown = ref;
      if (ref === null) {
        const project = c.grants.project;
        if (project === null || base === null) return { ok: false, reason: 'noProject' };
        want = refFor(base, join(project, LIBRARY_FILE));
        if (want === null) return { ok: false, reason: 'otherDrive' };
      }
      if (base === null) return { ok: false, reason: 'noProject' };
      if (typeof want !== 'string') return { ok: false, reason: 'outside' };
      const at = resolveLibrary(base, want, allowed, only);
      if ('problem' in at) return { ok: false, reason: 'outside' };
      const r = await readLibraryAt(at.path, ref === null ? 'none' : 'missing');
      if (!r.ok) return r;
      pinLibraryBase(id, c, base);
      // The file as saved: a tab holding it with changes not saved yet is said, so the page can say why they're missing.
      const holder = d.registry.findByPath(at.path);
      const unsaved = holder !== null && ctxs.get(holder)?.doc?.dirty === true;
      const { layers, fonts: lettering } = await librarySheets(at.path, r.companionText);
      // A prop placed from it is lettered with them, and the design's next save needs them.
      for (const f of lettering) await fonts.put(f.sha256, f.bytes);
      return {
        ok: true, ref: want, bytes: r.bytes, companionText: r.companionText, ...(unsaved ? { unsaved: true as const } : {}),
        ...(Object.keys(layers).length ? { layers } : {}), ...(lettering.length ? { fonts: lettering } : {}),
      };
    },

    /**
     * File › Prop Library: asks, then makes the project's Props.SoH with a new library id (never over a file there, nor
     * beside a companion file of that name), and opens it in a tab of its own (openLibraryFile).
     */
    async createLibrary(id: TabId): Promise<{ ok: true } | { ok: false; reason: string }> {
      const c = ctxOf(id);
      const project = c.grants.project;
      if (project === null) return { ok: false, reason: 'noProject' };
      const file = join(project, LIBRARY_FILE);
      if (existsSync(file) || existsSync(companionPathOf(file))) return { ok: false, reason: TEXT.props.createExists(LIBRARY_FILE) };
      showFor(id);
      const answer = await d.dialogs.ask(winOf(id), { message: TEXT.props.createAsk(basename(project)), buttons: [TEXT.props.create, TEXT.buttons.cancel], cancelId: 1 });
      if (answer !== 0) return { ok: false, reason: 'cancelled' };
      const made = await createLibraryFiles(project);
      if (!made.ok) return { ok: false, reason: made.exists ? TEXT.props.createExists(LIBRARY_FILE) : TEXT.props.createFailed(LIBRARY_FILE, made.why) };
      return openLibraryFile(id, made.path);
    },

    /** File › Prop Library: opens the project's Props.SoH in a tab of its own (the tab that has it is brought forward). */
    async openLibrary(id: TabId): Promise<{ ok: true } | { ok: false; reason: string }> {
      const c = ctxOf(id);
      const project = c.grants.project;
      if (project === null) return { ok: false, reason: 'noProject' };
      const file = join(project, LIBRARY_FILE);
      if (!existsSync(file)) return { ok: false, reason: 'none' };
      return openLibraryFile(id, file);
    },

    /** Save Room from a ship: the library's tab forward or opened, the room held for it. Writes nothing but a new library, asked about. */
    async sendRoom(id: TabId, v: unknown): Promise<{ ok: true } | { ok: false; reason: string }> {
      const c = ctxOf(id);
      const project = c.grants.project;
      if (project === null) return { ok: false, reason: 'noProject' };
      const room = sentRoomOf(v);
      if (room === null) return { ok: false, reason: TEXT.interior.saved.notSent };
      const file = join(project, LIBRARY_FILE);
      const sent = { file, room, from: id };
      sentRooms.push(sent);
      if (!existsSync(file)) {
        const made = await this.createLibrary(id);
        if (!made.ok) sentRooms = sentRooms.filter((s) => s !== sent);
        return made;
      }
      const holder = d.registry.findByPath(file);
      openLibraryFile(id, file);
      if (holder !== null) d.windows.send(holder, CHANNELS.roomSent);
      return { ok: true };
    },

    async takeSentRoom(id: TabId): Promise<TakenRoom | null> {
      const mine = sentRooms.filter((s) => d.registry.findByPath(s.file) === id);
      const [next] = mine;
      if (!next) return null;
      sentRooms = sentRooms.filter((s) => s !== next);
      // The page asks for one at a time.
      if (mine.length > 1) d.windows.send(id, CHANNELS.roomSent);
      takenRooms.set(++lastTaken, { name: next.room.name, from: next.from, by: id });
      return { ...next.room, sent: lastTaken };
    },

    /** The library's tab says what became of a room it took: the tab the room came from hears it, once. */
    roomTaken(id: TabId, sent: unknown, why: unknown): void {
      const t = typeof sent === 'number' ? takenRooms.get(sent) : undefined;
      if (!t || t.by !== id || (why !== null && typeof why !== 'string')) return;
      takenRooms.delete(sent as number);
      tellSender(t.from, why === null ? TEXT.interior.saved.nowInLibrary(t.name) : TEXT.interior.saved.refused(t.name, why));
    },

    /**
     * Relocate: the open dialog for a library, from the tab's library folder. The picked library's ref from the design's
     * folder and its id (core's relocateLibrary then refuses another library's); its folder (not the folders below it)
     * is this tab's to read libraries in for the session.
     */
    async relocateLibrary(id: TabId): Promise<{ ok: true; ref: string; id: string } | { ok: false; reason: string }> {
      const c = ctxOf(id);
      const { base } = libraryPlace(id, c);
      if (base === null) return { ok: false, reason: 'noProject' };
      showFor(id);
      const picked = await d.dialogs.open(winOf(id), base);
      if (picked === null) return { ok: false, reason: 'cancelled' };
      const file = resolve(picked);
      const name = basename(file);
      if (!/\.soh$/i.test(name)) return { ok: false, reason: 'notLibrary' };
      const r = await readLibraryAt(file, 'missing');
      if (!r.ok) {
        if (r.reason === 'notLibrary') return { ok: false, reason: 'notLibrary' };
        if (r.reason === 'unreadable') return { ok: false, reason: TEXT.props.why.unreadable(name, r.detail ?? '') };
        return { ok: false, reason: TEXT.props.why.missing(name) };
      }
      const to = refFor(base, file);
      if (to === null) return { ok: false, reason: TEXT.props.otherDrive(name) };
      c.libraryFolders.push(dirname(file));
      pinLibraryBase(id, c, base);
      return { ok: true, ref: to, id: r.id };
    },

    /** Add from link…: the links checked for shape, then downloaded after the user's approval; one answer a link. */
    async fetchReferenceLinks(id: TabId, urls: unknown): Promise<FetchedPicture[]> {
      ctxOf(id);
      // The page sends what the user typed; main checks its shape. The count, the scheme and the rest are fetchPictures'.
      if (!Array.isArray(urls) || urls.length > MAX_LINK_TEXTS || urls.some((u) => typeof u !== 'string' || u.length > MAX_LINK_LENGTH)) {
        return [{ url: '', ok: false, why: TEXT.reference.badCall }];
      }
      const list = urls as string[];
      if (!d.fetchLinks) return list.map((url) => ({ url, ok: false, why: TEXT.reference.notApproved(url) }));
      return d.fetchLinks(id, list, 'user');
    },

    async readReference(id: TabId, file: unknown): Promise<{ ok: true; bytes: Uint8Array } | { ok: false; reason: string }> {
      const c = ctxOf(id);
      const w = pictureState(c);
      const r = await readReferenceHandler(w, file);
      if (r.ok) keepPictures(c, w);
      return r;
    },

    async reread(id: TabId): Promise<OpenResult> {
      const c = ctxOf(id);
      const path = c.guard.path;
      if (path === null) return refuse(TEXT.files.noFile);
      return readPending(id, c, 'reread', path);
    },

    /**
     * The page's answer to a read: when it loaded the design, the window moves to that file (watch, remembered hash,
     * registry, grant); when it refused it, main stays on the old file. An answer to a read that isn't the window's
     * latest is ignored.
     */
    opened(id: TabId, token: unknown, accepted: unknown): void {
      const c = ctxs.get(id);
      const p = c?.pending;
      if (!c || !p || p.token !== token || typeof accepted !== 'boolean') return;
      dropPending(id, c);
      if (!accepted) dropSentRooms(p.path);
      if (!accepted || p.bytes === null) return;
      const layers = { ...noLayers(), recorded: p.layers };
      c.ownCopy = null;
      if (isSample(p.path)) {
        // As File › New: the design is in no file, so saving asks for a name, and nothing is granted or remembered.
        c.guard.forget();
        d.registry.setPath(id, null);
        c.companion = null;
        c.block = p.block;
        c.rawPackChunk = null;
        c.bundledPacks = null;
        c.bundledPacksDirty = false;
        c.copyOf = null;
        c.older = false;
        c.offered = null;
        c.layers = layers;
        c.savedAt = null;
        c.doubt = false;
        c.outside.reset();
        c.picturesAt = null;
        c.libraryAt = null;
        d.docMeta?.(id, null, true);
        return;
      }
      if (p.kind === 'open' && isRecoveryName(p.path)) {
        // The page took a recovery copy as a new unsaved design: the window has no file, and the copy is its copy.
        c.guard.forget();
        d.registry.setPath(id, null);
        c.companion = null;
        c.block = p.block;
        c.rawPackChunk = p.rawPackChunk;
        c.bundledPacks = p.bundledPacks;
        c.bundledPacksDirty = false;
        c.copyOf = null;
        c.older = false;
        c.offered = null;
        c.layers = layers;
        c.savedAt = p.savedAt;
        c.doubt = p.doubt;
        c.outside.reset();
        // Its pictures, textures and paint layers are in the folder the copy is in, as the design's were (a copy kept in
        // the settings folder has none beside it).
        c.picturesAt = d.recoveryDir !== undefined && samePath(dirname(p.path), d.recoveryDir, d.platform) ? null : dirname(p.path);
        c.libraryAt = null;
        d.docMeta?.(id, null, true);
        for (const [from, was] of ctxs) {
          if (was.ownCopy === null || !samePath(was.ownCopy, p.path, d.platform)) continue;
          was.ownCopy = null;
          d.movedOver?.(from, id);
        }
        // A copy Drydock made becomes the window's copy; someone's own file of that name is opened but never changed.
        if (!p.unread && madeByDrydock(p.path, d.recoveryDir ?? null, existsSync)) c.keeper?.adopt(p.path);
        // The window's "Recovered, never saved" lists drop the copy this tab holds now.
        const win = d.tabs.windowOf(id);
        if (win !== null) projectChanged(win, null);
        return;
      }
      // A reread is of the window's file; if a Save As moved the window meanwhile, it no longer is.
      if (p.kind === 'reread' && c.guard.path !== p.path) return;
      // Restore keeps the offered copy until a save; Open the saved design removes it (dropRecovery).
      c.offered = p.offered;
      c.layers = layers;
      c.savedAt = p.savedAt;
      c.doubt = p.doubt;
      c.outside.reset();
      if (p.offered !== null) c.keeper?.adopt(p.offered);
      c.guard.adopt(p.path, p.bytes);
      c.picturesAt = null;
      c.libraryAt = null;
      d.registry.setPath(id, p.path);
      d.docMeta?.(id, p.path, true);
      // A re-read is the same file again, not an open: it keeps its place in the list.
      if (p.kind !== 'reread') noteRecentFile(p.path);
      c.companion = p.beside;
      c.block = p.block;
      c.rawPackChunk = p.rawPackChunk;
      c.bundledPacks = p.bundledPacks;
      c.bundledPacksDirty = false;
      // An older recovery copy restored isn't what the newest notes became: those stay as an earlier copy (dropRecovery: the saved design was taken).
      c.follows = p.follows ? p.path : null;
      c.older = p.older;
      c.copyOf = c.older ? null : c.follows;
      if (p.inside !== null) keepOpened(c, p.path, p.inside);
      // This window opened it, so it (and Claude, in it) may save it even after Open Folder moves the project elsewhere.
      c.files.allow(p.path);
    },

    /**
     * The page took File > New: its design is in no file. Drops any read still waiting, and lets go of the old file
     * (watch, remembered hash, which window has it) so no "changed outside" banner follows it and another window may
     * open it. The grant stays, as it does for any file the window has had.
     */
    cleared(id: TabId): void {
      const c = ctxs.get(id);
      if (!c) return;
      dropPending(id, c);
      c.ownCopy = null;
      c.guard.forget();
      d.registry.setPath(id, null);
      c.companion = null;
      c.block = null;
      c.rawPackChunk = null;
      c.bundledPacks = null;
      c.bundledPacksDirty = false;
      c.copyOf = null;
      c.older = false;
      c.layers = noLayers();
      c.savedAt = null;
      c.doubt = false;
      c.outside.reset();
      c.picturesAt = null;
      c.libraryAt = null;
      d.docMeta?.(id, null, true);
    },

    /** The project list's Ctrl+click: allowed paths only, and a file open elsewhere focuses its window. */
    async openInNewWindow(id: TabId, path: unknown): Promise<void> {
      const c = ctxOf(id);
      if (typeof path !== 'string' || !isAbsolute(path) || !(await c.grants.mayRead(path))) return;
      openElsewhere(resolve(path), id);
    },

    /** File › Open in New Window: the open dialog, then the picked file in a new window. */
    async openInNewWindowDialog(id: TabId | null): Promise<void> {
      const c = id === null ? undefined : ctxs.get(id);
      const picked = await d.dialogs.open(c && id !== null ? (d.tabs.windowOf(id) ?? null) : null, c?.grants.project ?? null);
      if (picked !== null) openElsewhere(resolve(picked), c ? id : null);
    },

    /** Opens a path in a window: the tab that has it shown, else a new tab there (openIn above). */
    openIn,

    /**
     * The empty pane's click on a recent file. The page names a file; main opens only one its own list holds (matched as
     * the system matches paths), by the list's own entry, never the page's text, through openIn like File › Open. A file
     * that is gone is said so, with the choice to take it off the list, and nothing opens. The disk is checked off main's thread, and a
     * window that closed meanwhile gets nothing.
     */
    async openRecent(win: WinId, path: unknown): Promise<void> {
      if (typeof path !== 'string' || !wins.has(win)) return;
      const entry = d.settings.read().recentFiles.find((p) => samePath(p, path, d.platform));
      if (entry === undefined) return;
      const there = await isFile(entry);
      if (!wins.has(win)) return;
      if (there) {
        openIn(win, entry);
        return;
      }
      const base = basename(entry);
      // It may be on a drive that isn't connected now, so it leaves the list only when the user says so.
      const answer = await d.dialogs.ask(win, {
        message: TEXT.empty.recentGone(/\.soh$/i.test(base) ? base.slice(0, -4) : base),
        detail: TEXT.empty.recentGoneDetail,
        buttons: [TEXT.empty.takeOff, TEXT.empty.keepIt],
        cancelId: 1,
      });
      if (answer !== 0) return;
      try {
        const saved = d.settings.update({ recentFiles: d.settings.read().recentFiles.filter((p) => p !== entry) });
        d.settingsChanged?.(saved);
      } catch {
        // A settings file that can't be read stays as it is.
      }
    },

    /** File › Open from window `win` with no tab: the open dialog over it, starting in its project folder, then openIn. */
    async openDialogIn(win: WinId): Promise<void> {
      const picked = await d.dialogs.open(win, wins.get(win)?.project ?? null);
      if (picked !== null && wins.has(win)) openIn(win, picked);
    },

    /**
     * File › Open in New Window from window `win` with no tab: the open dialog over it, starting in its project folder,
     * then the pick in a new window on that project (or the tab that has it shown).
     */
    async openInNewWindowDialogIn(win: WinId): Promise<void> {
      const picked = await d.dialogs.open(win, wins.get(win)?.project ?? null);
      if (picked !== null) openElsewhere(resolve(picked), null, wins.has(win) ? win : undefined);
    },

    /** A file from the command line of a second launch. */
    openFromLaunch(file: string): void {
      openElsewhere(resolve(file), null);
    },

    setDocumentState(id: TabId, s: unknown): void {
      const c = ctxOf(id);
      const doc = docState(s);
      if (doc === null) return;
      c.doc = doc;
      c.stateSeq += 1;
      c.keeper?.state(doc, c.grants.project);
      if (c.copyOwed && doc.dirty) void c.keeper?.flush(OWED_COPY_WAIT_MS);
      c.copyOwed = false;
      // The window's title is its active tab's.
      const win = d.tabs.windowOf(id);
      if (win !== null && d.tabs.activeOf(win) === id) d.windows.setTitle(win, windowTitle(doc.name, doc.dirty));
      d.documentChanged?.(id);
    },

    /** The page's Object and Mesh menu state: kept when well formed and new, and the menu told; the title and the keeper aren't. */
    setModelState(id: TabId, s: unknown): void {
      const c = ctxOf(id);
      const m = modelState(s);
      if (m === null || JSON.stringify(m) === JSON.stringify(c.model)) return;
      c.model = m;
      d.documentChanged?.(id);
    },

    async ask(id: TabId, q: unknown): Promise<number> {
      ctxOf(id);
      showFor(id);
      const asked = question(q);
      return d.dialogs.ask(winOf(id), asked.title === undefined ? (d.claudeAsks?.(id, asked) ?? asked) : asked);
    },

    /**
     * Actions main does for a tab. file.close closes it as Ctrl+W does, so the close question runs for a dirty one;
     * file.new opens a new tab in its window, always (openTarget's rule for New). Returns whether main took the action.
     */
    runAction(id: TabId, a: ActionId): boolean {
      if (a === 'file.close') {
        d.windows.closeTab(id);
        return true;
      }
      if (a === 'file.new') {
        d.windows.openTab(winOf(id), null);
        return true;
      }
      return false;
    },

    /** Whether the tab may close now without a question. */
    mayCloseTabNow(id: TabId): boolean {
      return mayCloseTabNow(id);
    },

    /** Whether every tab of window `win` may close now: with no question, and no save of it being written (closeWindowAttempt waits for that). */
    mayCloseWindowNow(win: WinId): boolean {
      return d.tabs.tabsOf(win).every((t) => mayCloseTabNow(t) && (ctxs.get(t)?.writing ?? null) === null);
    },

    /**
     * The window's close button or a quit: no unsaved tab, 'close'; one, closeTabAttempt's question for it (shown
     * first); two or more, one question listing them with Save All, Don't save and Cancel. Save All shows and saves each
     * in strip order and stops at the first that doesn't save ('keep': the saved stay saved, all tabs stay open). Don't
     * save closes them all, each unsaved tab's copy discarded. Cancel keeps. Asked once at a time per window (a second
     * close while asking keeps, as does a close while one of its tabs' own close question is up).
     *
     * Nothing is applied until the whole close goes ahead. A tab edited while the question shows (Claude, say), or saved
     * and edited again, is asked about again; so is a tab that had nothing unsaved when the close began. Every 'close'
     * first sets `closing` on every tab of the window, so mayCloseWindowNow(win) is true and the close that follows
     * asks nothing again; only then are the Don't save copies discarded.
     */
    async closeWindowAttempt(win: WinId, show: (tab: TabId) => void): Promise<'close' | 'keep'> {
      if (asking.has(win)) return 'keep';
      asking.add(win);
      // The tabs answered Don't save, with the document state count they had when the user answered.
      const dropped = new Map<TabId, number>();
      const live = (t: TabId): TabCtx | null => ctxs.get(t) ?? null;
      try {
        for (;;) {
          const unsaved = d.tabs.tabsOf(win).filter((t) => {
            const c = live(t);
            if (!c || mayCloseTabNow(t)) return false;
            if (dropped.get(t) === c.stateSeq) return false;
            dropped.delete(t); // edited since its Don't save: asked again
            return true;
          });
          if (unsaved.length === 0) break;
          // A tab's own close question is up (Ctrl+W there, then a quit from another window): no second box over it,
          // and its question keeps its asking flag. The close keeps; the user answers that question first.
          if (unsaved.some((t) => live(t)!.asking)) return 'keep';
          if (unsaved.length === 1) {
            const t = unsaved[0]!;
            const c = live(t)!;
            const seq = c.stateSeq;
            show(t);
            const answer = await closeTabAttempt(t, { forWindow: true });
            const said = c.answered;
            c.answered = null;
            if (answer === 'keep') return 'keep';
            if (said === 'dontSave') dropped.set(t, seq);
            continue;
          }
          const listed = unsaved.map((t) => ({ t, c: live(t)! }));
          for (const { c } of listed) c.asking = true;
          try {
            const seqs = listed.map(({ c }) => c.stateSeq);
            const answer = await d.dialogs.ask(win, {
              message: TEXT.tabs.closeWindowAsk,
              detail: TEXT.tabs.closeWindowList(listed.map(({ c }) => c.doc?.name ?? TEXT.document.untitled)),
              buttons: [TEXT.buttons.saveAll, TEXT.buttons.dontSave, TEXT.buttons.cancel],
              cancelId: 2,
            });
            if (answer === 0) {
              for (const { t } of listed) {
                if (!live(t) || mayCloseTabNow(t)) continue;
                show(t);
                if (!(await canSaveOrSay(t)) || !(await saveTab(t))) return 'keep';
              }
            } else if (answer === 1) {
              listed.forEach(({ t }, i) => dropped.set(t, seqs[i]!));
            } else {
              return 'keep';
            }
          } finally {
            for (const { c } of listed) c.asking = false;
          }
        }
        // The close goes ahead: every tab may close, and nothing above runs again for this window.
        const tabs = d.tabs.tabsOf(win).flatMap((t) => live(t) ?? []);
        for (const c of tabs) c.closing = true;
        for (const c of tabs) await written(c);
      } finally {
        asking.delete(win);
      }
      for (const [t, seq] of dropped) {
        // Only a tab still as it was when the user said Don't save. A copy that can't be removed stays on disk (the next
        // open of its design offers it); the window still closes.
        if (live(t)?.stateSeq !== seq) continue;
        await live(t)
          ?.keeper?.discard()
          .catch((e: unknown) => console.warn(`tab ${t}'s recovery copy couldn't be removed as its window closed: ${String(e)}`));
      }
      return 'close';
    },

    /**
     * Asks the tab's page to save (Save As for a design never saved): true once it did. False when the save is cancelled
     * or fails, or the page goes before it answers.
     */
    saveTab(id: TabId): Promise<boolean> {
      return saveTab(id);
    },

    /** The page's answer to a save request: only the token it was sent, once, and only a yes or no. */
    saveDone(id: TabId, token: unknown, ok: unknown): void {
      const c = ctxs.get(id);
      if (!c || typeof token !== 'number' || typeof ok !== 'boolean') return;
      const done = c.saves.get(token);
      if (!done) return;
      c.saves.delete(token);
      done(ok);
    },

    /**
     * A close of a tab with unsaved changes: asks Save / Don't save / Cancel. Save waits for the page's save and closes
     * only when it saved; Don't save lets it close; Cancel keeps it. For a window's close (`forWindow`) the answer is
     * only kept, for closeWindowAttempt, which applies it once the window's close goes ahead.
     */
    closeTabAttempt(id: TabId, o: { forWindow?: boolean } = {}): Promise<'close' | 'keep'> {
      return closeTabAttempt(id, o);
    },

    /** The page's bytes and companion text for the recovery copy, after its document worker was lost; null for the copy to be made by the new worker. */
    recoverNow(id: TabId, bytes: unknown, companionText?: unknown, companionLeftOut?: unknown): Promise<void> {
      const c = ctxOf(id);
      if (bytes === null) return c.keeper?.flush(OWED_COPY_WAIT_MS) ?? Promise.resolve();
      if (!isBytes(bytes) || (companionText !== null && companionText !== undefined && typeof companionText !== 'string')) {
        throw new Error('recoverNow: bytes and the companion text');
      }
      const left = Array.isArray(companionLeftOut) ? LEFT_OUT.filter((k) => companionLeftOut.includes(k)) : [];
      return c.keeper?.writeNow(bytes, companionText ?? null, left) ?? Promise.resolve();
    },

    /** "Open the saved design": the copy the page was offered goes. */
    async dropRecovery(id: TabId): Promise<void> {
      const c = ctxOf(id);
      if (c.offered === null) return;
      c.offered = null;
      if (c.older) c.copyOf = c.follows;
      c.older = false;
      await c.keeper?.discard();
    },

    /** One of the project's recovered copies, read for the page as a new unsaved design. Only names the list has. */
    async openRecovered(id: TabId, name: unknown, place?: unknown): Promise<OpenResult> {
      const c = ctxOf(id);
      const root = recoveredDir(c, place);
      if (root === null || typeof name !== 'string' || !(await listRecovered(root)).includes(name)) {
        return refuse(TEXT.files.notAllowed(String(name)));
      }
      if (holderOf(join(root, name), id) !== null) return refuse(TEXT.recovery.inUse(name));
      return readInto(id, c, join(root, name));
    },

    /**
     * Deletes one of the project's recovered copies and its companion. A copy a window holds, or is opening, is left
     * alone: the answer is why, for the page to show (null when it was deleted or isn't in the list).
     */
    async discardRecovered(id: TabId, name: unknown, place?: unknown): Promise<string | null> {
      const c = ctxOf(id);
      const root = recoveredDir(c, place);
      if (root === null || typeof name !== 'string' || !(await listRecovered(root)).includes(name)) return null;
      return removeKept(join(root, name), id);
    },

    /** The start page's kept copies: the ones window `win`'s project list would show, newest first. */
    async keptForWindow(win: WinId): Promise<KeptCopy[]> {
      const out: KeptCopy[] = [];
      for (const place of ['project', 'settings'] as const) {
        const root = keptRoot(win, place);
        if (root === null) continue;
        for (const file of await recoveredIn(root)) {
          const path = join(root, file);
          if (d.registry.findByPath(path) !== null) continue;
          const savedAt = await stat(path).then((s) => s.mtimeMs, () => null);
          out.push({ file, place, name: sourceNameOf(file), savedAt });
        }
      }
      return out.sort((a, b) => (b.savedAt ?? 0) - (a.savedAt ?? 0));
    },

    /** The start page's Open on a kept copy: a new tab reads it as an unsaved design (openIn). */
    async openKept(win: WinId, name: unknown, place: unknown): Promise<void> {
      const file = await keptFile(win, name, place);
      if (file !== null && wins.has(win)) openIn(win, file);
    },

    /** The start page's Discard: asked once, since a deleted copy can't be brought back. */
    async discardKept(win: WinId, name: unknown, place: unknown): Promise<void> {
      const file = await keptFile(win, name, place);
      if (file === null || !wins.has(win)) return;
      const answer = await d.dialogs.ask(win, { message: TEXT.recovery.discardAsk(sourceNameOf(file)), buttons: [TEXT.recovery.delete, TEXT.buttons.cancel], cancelId: 1 });
      if (answer !== 0) return;
      const why = await removeKept(file, null);
      if (why !== null) await d.dialogs.ask(win, { message: why, buttons: [TEXT.buttons.ok], cancelId: 0 });
      else projectChanged(win, null);
    },

    /** The start page's sample ship, which opens as a new design (readPending, opened). */
    openSample(win: WinId): void {
      if (d.samplePath !== undefined && wins.has(win)) openIn(win, d.samplePath);
    },

    /**
     * The window's page crashed: its copy is written now, the window will open the file it had (none for a design never
     * saved, whose copy the project list then offers), and the keeper lets go of the copy so the reloaded page's first
     * clean state doesn't remove it. Main then reloads the page. The answer is the copy, and what the reloaded window
     * should say about it (where a design never saved was kept), if anything. The copy is waited for at most the flush
     * wait.
     */
    async pageGone(id: TabId): Promise<PageGone> {
      const c = ctxs.get(id);
      if (!c) return { copy: null, notice: null, dirty: false, late: null };
      // A save the crashed page was asked for never comes.
      dropSaves(c);
      forgetTaken(id);
      const name = c.doc?.name ?? TEXT.document.untitled;
      const dirty = c.doc?.dirty ?? false;
      const earlier = c.keeper?.onDisk ?? null;
      const flushing = c.keeper?.crashFlush() ?? Promise.resolve({ copy: null, wrote: false, dirty });
      const done = await within(flushing, flushWait);
      dropPending(id, c);
      // The reloaded page sends its own model menu state; the crashed page's is not the window's now.
      if (c.model !== null) {
        c.model = null;
        d.documentChanged?.(id);
      }
      c.initial = c.doc?.path ?? null;
      c.offered = null;
      const root = c.grants.project;
      const neverSaved = c.initial === null;
      c.ownCopy = neverSaved ? earlier : null;
      // A design never saved reopens as a new one: the window says where its copy is. A saved design's copy is offered
      // when the window opens the design again.
      const where = (copy: string): string | null => {
        if (!neverSaved) return null;
        const listed = root !== null && resolve(dirname(copy)) === resolve(root) && isUnsavedRecoveryName(basename(copy));
        return listed ? TEXT.recovery.afterCrashProject(copy) : TEXT.recovery.afterCrashFile(copy);
      };
      const lost = (): { copy: string | null; notice: string; lost: true } => ({
        lost: true,
        copy: earlier,
        notice: earlier === null ? TEXT.recovery.lostLatest(name) : TEXT.recovery.lostLatestOlder(name, earlier),
      });
      c.keeper?.release();
      if (neverSaved) {
        // The copy is no tab's now: the reloaded page comes up blank, and the window's other tabs list the copy under
        // "Recovered, never saved".
        tellOthers(id);
      }
      if (done !== undefined) {
        if (neverSaved && done.copy !== null) c.ownCopy = done.copy;
        if (!done.dirty) return { copy: done.copy, notice: null, dirty: false, late: null };
        if (done.copy === null) return { ...lost(), dirty: true, late: null };
        return { copy: done.copy, notice: where(done.copy), dirty: true, late: null };
      }
      // The worker is still busy: the copy is written when its snapshot comes, and the window is told then.
      const late = within(flushing, lateWait).then((r) => {
        if (neverSaved && r?.copy) {
          c.ownCopy = r.copy;
          tellOthers(id);
        }
        if (r === undefined || (r.dirty && r.copy === null)) return lost();
        if (!r.dirty) return { copy: r.copy, notice: null };
        return { copy: r.copy, notice: r.wrote ? TEXT.recovery.lateCopy(r.copy!) : where(r.copy!) };
      });
      return { copy: earlier, notice: null, dirty, late };
    },

    /** Every window's copy, now: the app's own errors. Waits at most the flush wait. */
    async flushAll(): Promise<void> {
      await within(Promise.allSettled([...ctxs.values()].map((c) => c.keeper?.flush())), flushWait);
    },

    async settings(): Promise<Settings> {
      return d.settings.read();
    },

    async setUnits(u: Units): Promise<void> {
      if (u !== 'm' && u !== 'ft') throw new Error('setUnits: m or ft');
      broadcastSettings(d.settings.update({ units: u }));
    },

    /** A page's settings change (checkSettingsPatch): saved, then sent to every window and the menu. */
    async updateSettings(patch: SettingsPatch): Promise<Settings> {
      const saved = d.settings.update(checkSettingsPatch(patch));
      broadcastSettings(saved);
      return saved;
    },

    // ---------------------------------------------------------------- Finalize and the library (Systems S1 Task 7)

    /**
     * Writes Finalize's result as the tab's Name.final.SoH (FinalCopies.write), only when the tab's design has a file,
     * has no unsaved changes and the file on disk is still the one the plan was made from (`source`, the worker's
     * FinalizeAnswer). One sentence when it isn't written. `notes` are kept on this PC as the copy's: none go into the file.
     */
    async writeFinalCopy(id: TabId, bytes: unknown, source: unknown, notes: unknown = null): Promise<{ ok: true; path: string } | { ok: false; text: string }> {
      const c = ctxOf(id);
      if (!isBytes(bytes) || typeof source !== 'string' || !/^[0-9a-f]{64}$/.test(source)) throw new Error('writeFinalCopy: the bytes and the source hash');
      if (!d.finalCopies) return { ok: false, text: TEXT.library.linux };
      const path = d.registry.pathOf(id);
      if (path === null) return { ok: false, text: TEXT.finalize.noFile };
      if (c.doc?.dirty !== false) return { ok: false, text: TEXT.finalize.unsaved };
      showFor(id);
      const r = await d.finalCopies.write(id, path, bytes, { source });
      // The copy is good without them: it then opens as any file from the game does.
      if (r.ok) await d.copies?.keep(r.path, typeof notes === 'string' ? notes : null, true).catch((e: unknown) => console.warn(`the final copy's notes couldn't be kept: ${messageOf(e)}`));
      return r;
    },

    /** The tab's final copy when it was made from the design now on disk (FinalCopies.current), else null. */
    async finalCopyOf(id: TabId): Promise<string | null> {
      ctxOf(id);
      const path = d.registry.pathOf(id);
      return path === null || !d.finalCopies ? null : d.finalCopies.current(path);
    },

    /** The library status as it stands, with the status bar's words. */
    libraryStatus(): { status: LibraryStatus; text: string } {
      const status: LibraryStatus = d.library?.poller.status ?? { kind: 'unavailable', text: TEXT.library.linux };
      return { status, text: statusText(status) };
    },

    /** The tab's Library panel or library box opened or closed: status is asked only while one is open. */
    libraryWant(id: TabId, what: unknown, on: unknown): void {
      ctxOf(id);
      if ((what !== 'panel' && what !== 'box') || typeof on !== 'boolean') return;
      d.library?.want(id, what, on);
    },

    async libraryPreview(id: TabId): Promise<{ png: Uint8Array } | { error: string }> {
      ctxOf(id);
      return d.library ? d.library.preview(id) : { error: TEXT.library.linux };
    },

    async librarySave(id: TabId, o: unknown): Promise<LibraryOutcome> {
      ctxOf(id);
      const opts = (o ?? {}) as Partial<LibrarySaveOptions>;
      const save: LibrarySaveOptions = { mode: opts.mode === 'designer' ? 'designer' : 'anywhere', gamePicture: opts.gamePicture === true };
      return d.library ? d.library.save(id, save) : { kind: 'refused', text: TEXT.library.linux, lines: [] };
    },

    async libraryList(id: TabId, refresh: unknown): Promise<LibraryListView> {
      ctxOf(id);
      return d.library ? d.library.list(id, refresh === true) : { designs: [], text: TEXT.library.linux, nextIsRefresh: false };
    },

    async libraryOpen(id: TabId): Promise<LibraryOutcome> {
      ctxOf(id);
      return d.library ? d.library.openFromLibrary(id) : { kind: 'refused', text: TEXT.library.linux, lines: [] };
    },

    async libraryMediaSave(id: TabId): Promise<LibraryOutcome> {
      ctxOf(id);
      return d.library ? d.library.mediaSave(id) : { kind: 'refused', text: TEXT.library.linux, lines: [] };
    },

    libraryCancel(id: TabId): string {
      ctxOf(id);
      return d.library?.cancel(id) ?? '';
    },

    /**
     * The save dialog for a design from the library: in the tab's project folder (the design's folder without one),
     * .SoH, asking before it replaces a file. The picked file is granted to the tab, as Save As does. Null when cancelled.
     */
    async pickLibraryExport(id: TabId): Promise<{ path: string; replace: boolean } | null> {
      const c = ctxOf(id);
      const folder = c.grants.project ?? (c.guard.path ? dirname(c.guard.path) : d.documentsDir());
      showFor(id);
      const target = await d.dialogs.saveAs(winOf(id), join(folder, saveAsName(TEXT.library.exportName)));
      if (target === null) return null;
      const abs = resolve(target);
      c.files.allow(abs);
      return { path: abs, replace: (d.exists ?? existsSync)(abs) };
    },

    /** Opens a library design's file in the tab's window, as File › Open does (openIn). */
    openFromLibraryFile(from: TabId, path: string): void {
      const win = d.tabs.windowOf(from);
      if (win !== null) openIn(win, path);
    },

    /**
     * Preferences' Choose… for the library hook folder: main's folder dialog, starting at the hook's own default
     * (<LOCALAPPDATA>/Drydock/library-hook), the folder checked (Windows, a drive letter, there) and saved. Answers the
     * settings and one sentence: the refusal, or a note when the folder has no hook.log yet. A cancelled dialog changes
     * nothing.
     */
    async pickHookFolder(parent: WinId): Promise<{ settings: Settings; text: string | null }> {
      const start = defaultHookFolder(process.env);
      const dir = d.pickHookFolder ? await d.pickHookFolder(parent, start) : await d.dialogs.openFolder(parent);
      if (dir === null) return { settings: d.settings.read(), text: null };
      const exists = d.exists ?? existsSync;
      const problem = hookFolderProblem(dir, d.platform, exists);
      if (problem !== null) return { settings: d.settings.read(), text: problem };
      const saved = d.settings.update({ libraryHookDir: resolve(dir) });
      broadcastSettings(saved);
      return { settings: saved, text: exists(join(dir, 'hook.log')) ? null : TEXT.library.noHookLog };
    },

    /** Save to Library's own question for the hook folder, asked only while none is set. Off Windows the save itself says why it can't run. */
    async libraryFolder(id: TabId): Promise<{ ready: boolean; text: string | null }> {
      ctxOf(id);
      const win = d.tabs.windowOf(id);
      if (d.platform !== 'win32' || d.settings.read().libraryHookDir) return { ready: true, text: null };
      if (win === null) return { ready: false, text: null };
      const r = await this.pickHookFolder(win);
      return { ready: Boolean(r.settings.libraryHookDir), text: r.text };
    },

    /**
     * Preferences' Choose… for the character Preview walks in: main's file dialog over window `parent`, and the .chr read by the core. What was in it is saved, and from then on it is the
     * one who walks. A file that is none changes nothing and is told; so does a cancelled dialog, without a word.
     */
    async pickCharacter(parent: WinId): Promise<{ settings: Settings; text: string | null }> {
      const path = (await d.pickCharacter?.(parent)) ?? null;
      const refused = (text: string | null) => ({ settings: d.settings.read(), text });
      if (path === null) return refused(null);
      let file: Uint8Array;
      try {
        // Such a file has 32 bytes: a large one isn't read whole to find out that it is none.
        if ((await stat(path)).size > MAX_CHARACTER_BYTES) return refused(TEXT.prefs.noCharacterFile(basename(path)));
        file = new Uint8Array(await readFile(path));
      } catch {
        return refused(TEXT.prefs.characterNotRead(basename(path)));
      }
      let previewCharacter: SavedCharacter;
      try {
        previewCharacter = { ...op('preview.character', { file }), file: basename(path) };
      } catch (e) {
        console.error('a character file was refused', e);
        return refused(TEXT.prefs.noCharacterFile(basename(path)));
      }
      const saved = d.settings.update({ previewCharacter, previewBody: 'mine' });
      broadcastSettings(saved);
      return { settings: saved, text: null };
    },

    /**
     * Preferences' Choose… for the default project: main's folder dialog over window `parent` (the Preferences window),
     * the picked folder saved and sent to every window. A cancelled dialog changes nothing. Answers the settings.
     */
    async pickDefaultProject(parent: WinId): Promise<Settings> {
      const dir = await d.dialogs.openFolder(parent);
      if (dir === null) return d.settings.read();
      const saved = d.settings.update({ defaultProject: resolve(dir) });
      broadcastSettings(saved);
      return saved;
    },

    // ---------------------------------------------------------------- Wave 2 Mods: Features, Dev Folders, Pack Builders, DRMODPK\x1a

    async catalogFeatures(): Promise<ModFeatureCatalog> {
      const dir = d.modsDir ? d.modsDir() : managedModsDir();
      const publicKey = d.modsPublicKey ?? MODS_KEY;
      const ms = await readManagedSettings(dir);
      const list = await listManagedMods(dir, publicKey, {
        kit: d.kitModsDir ? d.kitModsDir() : null,
        flat: d.flatModsDir ? d.flatModsDir() : (process.env['DRYDOCK_MODS_DIR'] || null),
        ...(ms.devFolders ? { devFolders: ms.devFolders } : {}),
      });
      const mods: ModFeatureModEntry[] = [];
      const displayPacks: ModFeatureDisplayPackEntry[] = [];
      const modelPacks: ModFeatureModelPackEntry[] = [];
      const voicePacks: ModFeatureAudioPackEntry[] = [];
      const klaxonPacks: ModFeatureAudioPackEntry[] = [];
      const npcPacks: ModFeatureNpcPackEntry[] = [];
      for (const item of list) {
        if (!item.enabled || item.broken !== null || !item.manifest) continue;
        const m = item.manifest;
        const source: ModFeatureSource = item.source === 'managed' ? 'installed' : item.source === 'dev' ? 'dev' : 'kit';
        if ((m.kind ?? 'mod') === 'mod') {
          const entry: ModFeatureModEntry & { readonly tag_id?: string } = {
            id: m.id,
            ...(m.tag_id !== undefined ? { tag_id: m.tag_id } : {}),
            name: m.name,
            version: m.version,
            signed: item.signed,
            source,
            displays: m.displays,
            objects: m.objects ?? [],
            behaviors: m.behaviors ?? [],
          };
          mods.push(entry);
          continue;
        }
        if (m.pack_type === 'displays') {
          const meta = await readModFeatureMetadata(item.dir, m);
          if (meta.displayPack && !meta.error) {
            displayPacks.push({
              id: m.id,
              name: m.name,
              version: m.version,
              signed: item.signed,
              source,
              pack: meta.displayPack,
              ...(meta.displayImages ? { images: meta.displayImages } : {}),
            });
          }
        } else if (m.pack_type === 'models') {
          const meta = await readModFeatureMetadata(item.dir, m);
          if (meta.modelPack && meta.rigSummaries && !meta.error) {
            modelPacks.push({
              id: m.id,
              name: m.name,
              version: m.version,
              signed: item.signed,
              source,
              pack: meta.modelPack,
              rigSummaries: meta.rigSummaries,
              ...(meta.modelMeshes ? { meshes: meta.modelMeshes } : {}),
              ...(meta.modelTextures ? { textures: meta.modelTextures } : {}),
              ...(meta.modelClips ? { clips: meta.modelClips } : {}),
            });
          }
        } else if (m.pack_type === 'voice') {
          voicePacks.push({ id: m.id, name: m.name, version: m.version, signed: item.signed, source, packType: 'voice' });
        } else if (m.pack_type === 'klaxon') {
          klaxonPacks.push({ id: m.id, name: m.name, version: m.version, signed: item.signed, source, packType: 'klaxon' });
        } else if (m.pack_type === 'npc') {
          npcPacks.push({ id: m.id, name: m.name, version: m.version, signed: item.signed, source });
        }
      }
      return { mods, displayPacks, modelPacks, voicePacks, klaxonPacks, npcPacks };
    },

    async loadModStorage(rawModId: unknown): Promise<Record<string, Uint8Array>> {
      if (
        typeof rawModId !== 'string' ||
        rawModId.includes('\0') ||
        rawModId.includes('/') ||
        rawModId.includes('\\') ||
        rawModId.includes('..') ||
        !ID_RE.test(rawModId)
      ) {
        throw new Error('Invalid mod ID.');
      }
      if (!d.modStorage) return {};
      return d.modStorage.loadAll(rawModId);
    },

    async flushModStorageDeltas(rawModId: unknown, rawDeltas: unknown): Promise<{ readonly ok: boolean; readonly reason?: string }> {
      const maxDeltasPerFlush = MAX_STORE_KEYS * 4;
      if (
        typeof rawModId !== 'string' ||
        rawModId.includes('\0') ||
        rawModId.includes('/') ||
        rawModId.includes('\\') ||
        rawModId.includes('..') ||
        !ID_RE.test(rawModId) ||
        !Array.isArray(rawDeltas)
      ) {
        return { ok: false, reason: 'Invalid storage delta request.' };
      }
      if (rawDeltas.length > maxDeltasPerFlush) {
        return { ok: false, reason: `Too many storage deltas (max ${maxDeltasPerFlush}).` };
      }
      if (!d.modStorage) {
        return { ok: false, reason: 'Mod storage is unavailable.' };
      }
      const deltas: ModStorageDelta[] = [];
      for (const entry of rawDeltas) {
        if (!entry || typeof entry !== 'object' || Array.isArray(entry)) {
          return { ok: false, reason: 'Invalid storage delta entry.' };
        }
        const rec = entry as { op?: unknown; key?: unknown; data?: unknown };
        if (rec.op === 'del' && typeof rec.key === 'string') {
          deltas.push({ op: 'del', key: rec.key });
        } else if (rec.op === 'set' && typeof rec.key === 'string' && rec.data instanceof Uint8Array) {
          deltas.push({ op: 'set', key: rec.key, data: rec.data });
        } else {
          return { ok: false, reason: 'Invalid storage delta entry.' };
        }
      }
      try {
        await d.modStorage.applyDeltas(rawModId, deltas);
        return { ok: true };
      } catch (err) {
        return { ok: false, reason: err instanceof Error ? err.message : String(err) };
      }
    },

    async listDevFolders(): Promise<readonly string[]> {
      const dir = d.modsDir ? d.modsDir() : managedModsDir();
      const ms = await readManagedSettings(dir);
      return ms.devFolders ?? [];
    },

    async addDevFolder(id: TabId | null, rawFolder?: unknown, e?: IpcMainInvokeEvent): Promise<DevFoldersResult> {
      const dir = d.modsDir ? d.modsDir() : managedModsDir();
      const publicKey = d.modsPublicKey ?? MODS_KEY;
      const cur = await readManagedSettings(dir);
      let folder: string | null = null;
      if (typeof rawFolder === 'string' && rawFolder.trim() !== '') {
        folder = resolve(rawFolder.trim());
      } else if (rawFolder === undefined || rawFolder === null) {
        const win = (id !== null ? d.tabs.windowOf(id) : null) ?? d.resolveWindow?.(id, e) ?? null;
        if (win === null) return { ok: false, devFolders: cur.devFolders ?? [], reason: 'No active window.' };
        const picked = d.pickDevFolder ? await d.pickDevFolder(win, null) : await d.dialogs.openFolder(win);
        if (picked === null) return { ok: false, devFolders: cur.devFolders ?? [], reason: 'cancelled' };
        folder = resolve(picked);
      } else {
        return { ok: false, devFolders: cur.devFolders ?? [], reason: 'Invalid folder path.' };
      }
      const next = [...(cur.devFolders ?? [])];
      if (!next.some((f) => samePath(f, folder!, d.platform))) next.push(folder);
      try {
        await writeManagedSettings({ ...cur, devFolders: next }, dir);
      } catch (err) {
        return { ok: false, devFolders: cur.devFolders ?? [], reason: messageOf(err) };
      }
      const validation = await validateDevFolder(folder, publicKey);
      return { ok: true, devFolders: next, validation };
    },

    async removeDevFolder(_id: TabId | null, rawFolder: unknown): Promise<DevFoldersResult> {
      const dir = d.modsDir ? d.modsDir() : managedModsDir();
      const cur = await readManagedSettings(dir);
      if (typeof rawFolder !== 'string' || rawFolder.trim() === '') {
        return { ok: false, devFolders: cur.devFolders ?? [], reason: 'Folder path is required.' };
      }
      const target = rawFolder.trim();
      const next = (cur.devFolders ?? []).filter((f) => !samePath(f, target, d.platform) && f !== target);
      try {
        const { devFolders: _dropDevFolders, ...restCur } = cur;
        await writeManagedSettings(
          { ...restCur, ...(next.length > 0 ? { devFolders: next } : {}) },
          dir,
        );
      } catch (err) {
        return { ok: false, devFolders: cur.devFolders ?? [], reason: messageOf(err) };
      }
      return { ok: true, devFolders: next };
    },

    async validateDevFolders() {
      const dir = d.modsDir ? d.modsDir() : managedModsDir();
      const publicKey = d.modsPublicKey ?? MODS_KEY;
      const ms = await readManagedSettings(dir);
      const folders = ms.devFolders ?? [];
      return Promise.all(folders.map((f) => validateDevFolder(f, publicKey)));
    },

    async packBuilderOpen(id: TabId | null, source?: unknown, e?: IpcMainInvokeEvent): Promise<PackBuilderOpenResult> {
      const publicKey = d.modsPublicKey ?? MODS_KEY;
      try {
        if (source instanceof Uint8Array) {
          const raw = parseZipArchive(source);
          const entries = normalizeModArchiveEntries(raw);
          const files: Record<string, Uint8Array> = {};
          for (const [k, v] of entries) files[k] = v;
          const mBytes = entries.get('mod.json');
          const errors: string[] = [];
          let manifest: ModManifest | null = null;
          if (!mBytes) {
            errors.push('Archive is missing mod.json.');
          } else {
            const parsed = readManifest(Buffer.from(mBytes).toString('utf8'));
            if (typeof parsed === 'string') errors.push(`Invalid mod.json: ${parsed}`);
            else manifest = parsed;
          }
          if (manifest?.pack_type === 'displays' && files['displays.json']) {
            const dr = readDisplaysJson(Buffer.from(files['displays.json']).toString('utf8'));
            if (typeof dr === 'string') errors.push(`Invalid displays.json: ${dr}`);
          }
          if (manifest?.pack_type === 'models' && files['models.json']) {
            const mr = readModelsJson(Buffer.from(files['models.json']).toString('utf8'));
            if (typeof mr === 'string') errors.push(`Invalid models.json: ${mr}`);
          }
          let signed = false;
          if (files['mod.sig']) {
            if (!mBytes) {
              errors.push('Archive has mod.sig but is missing mod.json.');
            } else {
              const sigText = Buffer.from(files['mod.sig']).toString('utf8');
              const badSig = verifyBytesSignature(mBytes, sigText, publicKey);
              if (badSig !== null) {
                errors.push(`Invalid mod.sig signature: ${badSig}.`);
              } else {
                signed = true;
              }
            }
          }
          return { ok: true, source: 'archive.zip', manifest, files, signed, errors };
        }
        let target: string | null = null;
        if (typeof source === 'string' && source.trim() !== '') {
          target = resolve(source.trim());
        } else if (source === undefined || source === null) {
          const win = (id !== null ? d.tabs.windowOf(id) : null) ?? d.resolveWindow?.(id, e) ?? null;
          if (win === null) return { ok: false, reason: 'No active window.' };
          target = d.pickPackSource ? await d.pickPackSource(win, null) : await d.dialogs.openFolder(win);
          if (target === null) return { ok: false, cancelled: true };
          target = resolve(target);
        } else {
          return { ok: false, reason: 'Invalid pack source.' };
        }
        const st = await stat(target);
        if (st.isFile() && /\.zip$/i.test(target)) {
          const zipBytes = new Uint8Array(await readFile(target));
          const res = await this.packBuilderOpen(id, zipBytes, e);
          return res.ok ? { ...res, source: target } : res;
        }
        if (!st.isDirectory()) return { ok: false, reason: 'Selected path must be a pack folder or .zip archive.' };
        const dirents = await fsp.readdir(target, { withFileTypes: true });
        const files: Record<string, Uint8Array> = {};
        let total = 0;
        let assetCount = 0;
        for (const entry of dirents) {
          if (!entry.isFile() || !FILE_RE.test(entry.name)) continue;
          if (entry.name !== 'mod.json' && entry.name !== 'mod.sig') {
            assetCount += 1;
            if (assetCount > MAX_PACK_FILES) return { ok: false, reason: `Pack cannot contain more than ${MAX_PACK_FILES} asset files.` };
          }
          const buf = await readFile(join(target, entry.name));
          total += buf.byteLength;
          if (total > MAX_ASSET_PACK_BYTES) return { ok: false, reason: 'Pack exceeds maximum size limit.' };
          files[entry.name] = new Uint8Array(buf);
        }
        const checked = await validateDevFolder(target, publicKey);
        return {
          ok: true,
          source: target,
          manifest: checked.manifest ?? null,
          files,
          signed: checked.status === 'ok',
          errors: checked.errors,
        };
      } catch (err) {
        return { ok: false, reason: messageOf(err) };
      }
    },

    async packBuilderSaveFolder(id: TabId | null, rawReq: unknown, e?: IpcMainInvokeEvent): Promise<PackBuilderSaveResult> {
      const prepared = preparePackFiles(rawReq);
      if ('reason' in prepared) return { ok: false, reason: prepared.reason };
      const req = rawReq as { targetDir?: unknown };
      let parentDir: string | null = null;
      if (typeof req.targetDir === 'string' && req.targetDir.trim() !== '') {
        parentDir = resolve(req.targetDir.trim());
      } else {
        const win = (id !== null ? d.tabs.windowOf(id) : null) ?? d.resolveWindow?.(id, e) ?? null;
        if (win === null) return { ok: false, reason: 'No active window.' };
        parentDir = await d.dialogs.openFolder(win);
        if (parentDir === null) return { ok: false, cancelled: true };
        parentDir = resolve(parentDir);
      }
      const folder = join(parentDir, prepared.manifest.id);
      try {
        await fsp.mkdir(folder, { recursive: true });
        for (const [name, data] of Object.entries(prepared.files)) {
          await writeFileAtomic(join(folder, name), data);
        }
        return { ok: true, folder, manifest: prepared.manifest };
      } catch (err) {
        return { ok: false, reason: messageOf(err) };
      }
    },

    async packBuilderExportZip(id: TabId | null, rawReq: unknown, e?: IpcMainInvokeEvent): Promise<PackBuilderExportResult> {
      const prepared = preparePackFiles(rawReq);
      if ('reason' in prepared) return { ok: false, reason: prepared.reason };
      const req = rawReq as { writeDialog?: unknown };
      let zipBytes: Uint8Array;
      try {
        zipBytes = buildDeterministicZip(prepared.files);
      } catch (err) {
        return { ok: false, reason: messageOf(err) };
      }
      const sha = sha256Hex(zipBytes);
      let outPath: string | undefined;
      if (req.writeDialog !== false && d.savePackZip) {
        const win = (id !== null ? d.tabs.windowOf(id) : null) ?? d.resolveWindow?.(id, e) ?? null;
        if (win === null) return { ok: false, reason: 'No active window.' };
        const chosen = await d.savePackZip(win, `${prepared.manifest.id}-${prepared.manifest.version}.zip`);
        if (chosen === null) return { ok: false, cancelled: true };
        outPath = resolve(chosen);
        try {
          await writeFileAtomic(outPath, zipBytes);
        } catch (err) {
          return { ok: false, reason: messageOf(err) };
        }
      }
      return {
        ok: true,
        id: prepared.manifest.id,
        version: prepared.manifest.version,
        sha256: sha,
        bytes: zipBytes,
        ...(outPath !== undefined ? { path: outPath } : {}),
      };
    },

    async packBuilderInstallLocal(_id: TabId | null, rawReq: unknown): Promise<PackBuilderInstallResult> {
      const prepared = preparePackFiles(rawReq);
      if ('reason' in prepared) return { ok: false, reason: prepared.reason };
      const dir = d.modsDir ? d.modsDir() : managedModsDir();
      const publicKey = d.modsPublicKey ?? MODS_KEY;
      try {
        const zipBytes = buildDeterministicZip(prepared.files);
        const sha = sha256Hex(zipBytes);
        const installedId = await installArchive(zipBytes, sha, { managedDir: dir, publicKey });
        return {
          ok: true,
          id: installedId,
          version: prepared.manifest.version,
          sha256: sha,
          cachedPath: archiveCachePath(installedId, prepared.manifest.version, dir),
        };
      } catch (err) {
        return { ok: false, reason: messageOf(err) };
      }
    },

    async bundledPacksList(id: TabId): Promise<BundledPacksListResult> {
      const c = ctxOf(id);
      const entries = c.bundledPacks ?? [];
      const dir = d.modsDir ? d.modsDir() : managedModsDir();
      const publicKey = d.modsPublicKey ?? MODS_KEY;
      const list = await listManagedMods(dir, publicKey, { kit: d.kitModsDir ? d.kitModsDir() : null });
      const installedSizes: Record<string, number> = {};
      for (const item of list) {
        if (!item.manifest || item.broken !== null || !item.signed || (item.manifest.kind ?? 'mod') !== 'assets') continue;
        const cacheFile = archiveCachePath(item.id, item.manifest.version, dir);
        try {
          const st = await stat(cacheFile);
          if (st.isFile() && st.size > 0) {
            installedSizes[item.id] = st.size;
            continue;
          }
        } catch {
          // Fall through to deterministic build from installed folder.
        }
        const archived = await readOrBuildPackArchive(item.id, item.manifest.version, dir, item.dir).catch(() => null);
        if (archived && archived.bytes.byteLength > 0) {
          installedSizes[item.id] = archived.bytes.byteLength;
        }
      }
      if (entries.length === 0) {
        return {
          ok: true,
          packs: [],
          totalBytes: 0,
          maxBytes: MAX_MOD_PACK_CHUNK_BYTES,
          dirty: c.bundledPacksDirty,
          installedSizes,
        };
      }
      const installed = new Map<string, string>();
      for (const item of list) {
        if (item.manifest && item.broken === null) installed.set(item.id, item.manifest.version);
      }
      const synthetic = new Uint8Array([0x24, 0x02, 0x00, 0x00, 0x00, 0x00]);
      const inspected = inspectBundledPacks(writeModPackChunk(synthetic, entries), installed, publicKey);
      const packs: TabBundledPackView[] = entries.map((entry, idx) => {
        const info = inspected[idx];
        return {
          id: entry.id,
          version: entry.version,
          sha256: entry.sha256,
          status: info?.status ?? 'invalid',
          ...(info?.why !== undefined ? { why: info.why } : {}),
          sizeBytes: entry.bytes.byteLength || installedSizes[entry.id] || 0,
        };
      });
      return {
        ok: true,
        packs,
        totalBytes: estimateModPackChunkBytes(entries),
        maxBytes: MAX_MOD_PACK_CHUNK_BYTES,
        dirty: c.bundledPacksDirty,
        installedSizes,
      };
    },

    async bundledPacksSet(id: TabId, rawPackIds: unknown): Promise<BundledPacksSetResult> {
      const c = ctxOf(id);
      if (!Array.isArray(rawPackIds) || !rawPackIds.every((p) => typeof p === 'string')) {
        const cur = c.bundledPacks ?? [];
        return {
          ok: false,
          packs: [],
          totalBytes: estimateModPackChunkBytes(cur),
          maxBytes: MAX_MOD_PACK_CHUNK_BYTES,
          reason: 'Pack ID list must be an array of strings.',
        };
      }
      const dir = d.modsDir ? d.modsDir() : managedModsDir();
      const publicKey = d.modsPublicKey ?? MODS_KEY;
      const existing = c.bundledPacks ?? [];
      const existingIds = new Set(existing.map((e) => e.id));
      const wantedIds = rawPackIds as string[];

      const list = await listManagedMods(dir, publicKey, { kit: d.kitModsDir ? d.kitModsDir() : null });
      const available = new Map<string, BundledPackEntry>();
      for (const pid of wantedIds) {
        if (existingIds.has(pid)) continue;
        if (!ID_RE.test(pid)) continue;
        const item = list.find((m) => m.id === pid);
        if (!item || !item.manifest || item.broken !== null || !item.signed || (item.manifest.kind ?? 'mod') !== 'assets') {
          continue;
        }
        const archived = await readOrBuildPackArchive(item.id, item.manifest.version, dir, item.dir);
        if (archived) {
          available.set(item.id, {
            id: item.id,
            version: item.manifest.version,
            sha256: archived.sha256,
            bytes: archived.bytes,
          });
        }
      }

      const merged = mergeBundledPackEntries(existing, wantedIds, available);
      if (!merged.ok) {
        return {
          ok: false,
          packs: [],
          totalBytes: merged.totalBytes,
          maxBytes: MAX_MOD_PACK_CHUNK_BYTES,
          reason: merged.reason,
        };
      }

      const unchanged =
        merged.entries.length === existing.length &&
        merged.entries.every((e, i) => e === existing[i]);
      if (!unchanged) {
        c.bundledPacks = merged.entries;
        c.bundledPacksDirty = true;
      }
      const listed = await this.bundledPacksList(id);
      return {
        ok: true,
        packs: listed.packs,
        totalBytes: listed.totalBytes,
        maxBytes: listed.maxBytes,
        ...(listed.installedSizes !== undefined ? { installedSizes: listed.installedSizes } : {}),
      };
    },
  };
}

/**
 * Connects the handlers to ipcMain. `idOf` names the tab that sent a call (null for a sender that isn't one of the
 * app's tab pages' main frames, whose calls are refused). `sky` is the number of the place Preview's space shows.
 */
export function registerIpc(
  ipc: IpcMain,
  h: Handlers,
  idOf: (e: IpcMainEvent | IpcMainInvokeEvent) => TabId | null,
  sky: number,
  allowAppOrShell?: (e: IpcMainInvokeEvent) => boolean,
): void {
  const handle = (channel: string, fn: (id: TabId, ...args: unknown[]) => unknown): void => {
    ipc.handle(channel, (e, ...args) => {
      const id = idOf(e);
      if (id === null || !h.hasTab(id)) throw new Error('Not a Drydock window.');
      return fn(id, ...args);
    });
  };
  const handleAny = (channel: string, fn: (id: TabId | null, e: IpcMainInvokeEvent, ...args: unknown[]) => unknown): void => {
    ipc.handle(channel, (e, ...args) => {
      const id = idOf(e);
      if (id !== null && h.hasTab(id)) return fn(id, e, ...args);
      if (allowAppOrShell?.(e)) return fn(null, e, ...args);
      throw new Error('Not a Drydock window.');
    });
  };
  const on = (channel: string, fn: (id: TabId, ...args: unknown[]) => unknown): void => {
    ipc.on(channel, (e, ...args) => {
      const id = idOf(e);
      if (id === null || !h.hasTab(id)) return;
      Promise.resolve(fn(id, ...args)).catch(() => undefined);
    });
  };
  handle(CHANNELS.initialFile, (id) => h.initialFile(id));
  handle(CHANNELS.openDialog, (id) => h.openDialog(id));
  handle(CHANNELS.openPath, (id, p) => h.openPath(id, p));
  handle(CHANNELS.openFolderDialog, (id) => h.openFolderDialog(id));
  handle(CHANNELS.project, (id) => h.project(id));
  handle(CHANNELS.write, (id, p, b, o, k) => h.write(id, p, b, o, k));
  handle(CHANNELS.saveAsDialog, (id, n, b, k) => h.saveAsDialog(id, n, b, k));
  handle(CHANNELS.reread, (id) => h.reread(id));
  on(CHANNELS.opened, (id, t, a) => h.opened(id, t, a));
  on(CHANNELS.cleared, (id) => h.cleared(id));
  handle(CHANNELS.ask, (id, q) => h.ask(id, q));
  handle(CHANNELS.getSettings, () => h.settings());
  handle(CHANNELS.setUnits, (_id, u) => h.setUnits(u as Units));
  handle(CHANNELS.updateSettings, (_id, p) => h.updateSettings(p as SettingsPatch));
  on(CHANNELS.openInNewWindow, (id, p) => h.openInNewWindow(id, p));
  on(CHANNELS.setDocumentState, (id, s) => h.setDocumentState(id, s));
  on(CHANNELS.setModelState, (id, s) => h.setModelState(id, s));
  on(CHANNELS.saveDone, (id, t, ok) => h.saveDone(id, t, ok));
  on(CHANNELS.recoverNow, (id, b, t, l) => h.recoverNow(id, b, t, l));
  on(CHANNELS.dropRecovery, (id) => h.dropRecovery(id));
  handle(CHANNELS.openRecovered, (id, n, place) => h.openRecovered(id, n, place));
  handle(CHANNELS.discardRecovered, (id, n, place) => h.discardRecovered(id, n, place));
  handle(CHANNELS.keptCopies, (id) => h.keptCopies(id));
  handle(CHANNELS.notesCopies, (id) => h.notesCopies(id));
  handle(CHANNELS.readNotes, (id, copy) => h.readNotes(id, copy));
  handle(CHANNELS.skyPlace, () => sky);
  handle(CHANNELS.mods, (id) => h.mods(id));
  handle(CHANNELS.pickReferenceImage, (id) => h.pickReferenceImage(id));
  handle(CHANNELS.pickKitLibrary, (id) => h.pickKitLibrary(id));
  handle(CHANNELS.pickTargetShip, (id) => h.pickTargetShip(id));
  handle(CHANNELS.pickFont, (id) => h.pickFont(id));
  handle(CHANNELS.readFonts, (id, asked) => h.readFonts(id, asked));
  handle(CHANNELS.pickModelFile, (id) => h.pickModelFile(id));
  handle(CHANNELS.saveExport, (id, n, b) => h.saveExport(id, n, b));
  handle(CHANNELS.saveImage, (id, n, b) => h.saveImage(id, n, b));
  handle(CHANNELS.storeReference, (id, n, b) => h.storeReference(id, n, b));
  handle(CHANNELS.placeTexture, (id, n, b, r, avoid) => h.placeTexture(id, n, b, r, avoid));
  handle(CHANNELS.unplaceTexture, (id, f) => h.unplaceTexture(id, f));
  on(CHANNELS.keepPlacedTexture, (id, f) => h.keepPlacedTexture(id, f));
  handle(CHANNELS.textureSources, (id, f) => h.textureSources(id, f));
  on(CHANNELS.layersLoaded, (id, f) => h.layersLoaded(id, f));
  on(CHANNELS.watchTextures, (id, f, known) => h.watchTextures(id, f, known));
  handle(CHANNELS.lookOutside, (id, f) => h.lookOutside(id, f));
  handle(CHANNELS.outsideFile, (id, f) => h.outsideFile(id, f));
  handle(CHANNELS.clipboardImage, () => h.clipboardImage());
  handle(CHANNELS.readReference, (id, f) => h.readReference(id, f));
  handle(CHANNELS.fetchReferenceLinks, (id, u) => h.fetchReferenceLinks(id, u));
  handle(CHANNELS.clipCopy, (id, c) => h.clipCopy(id, c));
  handle(CHANNELS.clipPaste, (id) => h.clipPaste(id));
  handle(CHANNELS.clipHeld, (id) => h.clipHeld(id));
  handle(CHANNELS.readLibrary, (id, ref) => h.readLibrary(id, ref));
  handle(CHANNELS.createLibrary, (id) => h.createLibrary(id));
  handle(CHANNELS.openLibrary, (id) => h.openLibrary(id));
  handle(CHANNELS.relocateLibrary, (id) => h.relocateLibrary(id));
  handle(CHANNELS.sendRoom, (id, room) => h.sendRoom(id, room));
  handle(CHANNELS.takeSentRoom, (id) => h.takeSentRoom(id));
  handle(CHANNELS.roomTaken, (id, sent, why) => h.roomTaken(id, sent, why));
  handle(CHANNELS.writeFinalCopy, (id, b, s, n) => h.writeFinalCopy(id, b, s, n));
  handle(CHANNELS.finalCopyOf, (id) => h.finalCopyOf(id));
  handle(CHANNELS.libraryStatus, () => h.libraryStatus());
  on(CHANNELS.libraryWant, (id, what, on) => h.libraryWant(id, what, on));
  handle(CHANNELS.libraryPreview, (id) => h.libraryPreview(id));
  handle(CHANNELS.libraryFolder, (id) => h.libraryFolder(id));
  handle(CHANNELS.librarySave, (id, o) => h.librarySave(id, o));
  handle(CHANNELS.libraryList, (id, r) => h.libraryList(id, r));
  handle(CHANNELS.libraryOpen, (id) => h.libraryOpen(id));
  handle(CHANNELS.libraryMediaSave, (id) => h.libraryMediaSave(id));
  handle(CHANNELS.libraryCancel, (id) => h.libraryCancel(id));
  handleAny(MODS_CHANNELS.catalogFeatures, () => h.catalogFeatures());
  handleAny(MODS_CHANNELS.listDevFolders, () => h.listDevFolders());
  handleAny(MODS_CHANNELS.addDevFolder, (id, e, folder) => h.addDevFolder(id, folder, e));
  handleAny(MODS_CHANNELS.removeDevFolder, (id, _e, folder) => h.removeDevFolder(id, folder));
  handleAny(MODS_CHANNELS.validateDevFolders, () => h.validateDevFolders());
  handleAny(MODS_CHANNELS.packBuilderOpen, (id, e, source) => h.packBuilderOpen(id, source, e));
  handleAny(MODS_CHANNELS.packBuilderSaveFolder, (id, e, req) => h.packBuilderSaveFolder(id, req, e));
  handleAny(MODS_CHANNELS.packBuilderExportZip, (id, e, req) => h.packBuilderExportZip(id, req, e));
  handleAny(MODS_CHANNELS.packBuilderInstallLocal, (id, _e, req) => h.packBuilderInstallLocal(id, req));
  handle(MODS_CHANNELS.bundledPacksList, (id) => h.bundledPacksList(id));
  handle(MODS_CHANNELS.bundledPacksSet, (id, packIds) => h.bundledPacksSet(id, packIds));
  handleAny(MOD_STORAGE_CHANNELS.load, (_id, _e, modId) => h.loadModStorage(modId));
  handleAny(MOD_STORAGE_CHANNELS.flush, (_id, _e, modId, deltas) => h.flushModStorageDeltas(modId, deltas));
}

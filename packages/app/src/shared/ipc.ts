// SPDX-License-Identifier: MIT
// The types the main process, the preload bridge and the renderer share, and the names of the channels between them.
// Types, the settings' defaults and one table of names; nothing else runs here.
import type { LayerToSave, RecoveryLeftOut } from '@drydock-soh/core/api';
import type { PreviewViews } from '@drydock-soh/core-rs';
import type { MeshFormat } from '@drydock-soh/core/api';
import type { ActionId, KeyOverride, KeySet } from './keys';
import type { ModelMenuState } from './model-menus';
import type { LibraryListView, LibraryOutcome, LibrarySaveOptions, LibraryStatus } from './library';
import type { GuideBridge } from './guide';
import type { ModsFound } from './mods/protocol';
import { PANE_HEIGHTS, type AiProvider } from './claude-pane';
import { DEFAULT_LAYOUT, type EditorLayout } from './layout';
import { DEFAULT_PLAY_START, type PlayStart } from './play-start';
import { DEFAULT_DISPLAY, type DisplayState } from './display-state';

export type { ModelMenuState };

/**
 * The actions main does itself (they open, close or switch tabs and windows, or show main's own dialogs): the page asks
 * for them by id (DrydockBridge.mainAction), so a key, the menu, F3 or a rebinding all reach them.
 */
export const MAIN_ACTIONS = Object.freeze(['file.new', 'file.openInNewWindow', 'file.close', 'tab.next', 'tab.previous', 'help.connectClaude', 'help.claudePane', 'help.checkUpdates', 'help.about', 'help.welcome', 'help.guide', 'help.wiki', 'help.diagnostics', 'help.logFolder'] as const satisfies readonly ActionId[]);
export type MainAction = (typeof MAIN_ACTIONS)[number];

/** Whether `a` names one of main's own actions. */
export function isMainAction(a: unknown): a is MainAction {
  return (MAIN_ACTIONS as readonly unknown[]).includes(a);
}

/** The unit lengths are shown and typed in. The design and the file stay in feet. */
export type Units = 'm' | 'ft';

/**
 * How much of its planets Preview draws. `full`: all of it. `medium`: clouds from a quarter of the screen a side, without their shadow, and no bumps on the ground. `simple`: clouds as spheres, haze by corners, everything in one drawing to the canvas as
 * before there were passes. **`simple` never needs a target of its own,** so it is also what is left where one can't be made.
 */
export type PlanetLevel = 'full' | 'medium' | 'simple';
/** The user's choice (Settings.previewPlanets); `auto` goes by how long pictures take. */
export type PlanetChoice = 'auto' | PlanetLevel;
/**
 * Which clouds they have (Settings.previewClouds), the two of the game's own setting (CloudMode, OpenShoresMain@063e763 src/lib/global/core/auglobal.cpp:268). `old`: one bare shell (DrawClouds 1, :265), without their shadow and without the second air, which
 * the game draws with the new ones alone. `new`: marched, but at `simple`, which has the old ones whatever is chosen.
 */
export type CloudChoice = 'old' | 'new';

/** What the app remembers between runs (settings.json in the user-data folder). */
export interface Settings {
  units: Units;
  /** Project folders, newest first, at most ten, each once. */
  recentProjects: string[];
  /** Design files opened or saved, absolute paths, newest first, each once, at most recentCount; the empty pane lists them. Main's own: the page can't set it. */
  recentFiles: string[];
  /** The project folder a new window opens on, when it has none of its own. */
  lastProject: string | null;
  /** Whether Claude Code may connect (the MCP endpoint is on). Off until the user switches it on. */
  claudeEndpoint: boolean;
  /** The user's keymap changes over the default (keys.ts effectiveKeymap); entries for actions this version lacks are kept. */
  keymap: KeyOverride[];
  /** Emulate 3 Button Mouse: Alt with the left button is the middle button. Off by default, as in Blender. */
  emulate3Button: boolean;
  /** The drawn grid's size and the move snap's step, in feet; null for the unit's default. */
  grid: { sizeFt: number | null; snapFt: number | null };
  /** The project folder new windows open on; null for the last project, as before. Set only through main's dialog. */
  defaultProject: string | null;
  /** How many recent projects and recent files the lists keep, 1 to 20. */
  recentCount: number;
  /** The display mode a new window's view starts in (solid, wireframe, X-Ray, face orientation); each window then keeps its own. */
  view: DisplayState;
  /** Zoom to mouse position: the wheel zooms toward the surface under the pointer. On by default (Preferences › View). */
  zoomToMouse: boolean;
  /** What icon parts show in the view: Drydock's own icons ('drydock', the default) or the game designer's pictures ('game') (Preferences › View). */
  iconParts: 'drydock' | 'game';
  /** Stand here's eye height over the floor, in feet, within EYE_LIMITS_FT; the game's default character's by default (core's DEFAULT_EYE_FT). */
  eyeHeightFt: number;
  /** The .chr file the eye height was read from, or null for the default human. */
  eyeHeightFrom: string | null;
  /** Whether surface effects play in the view (View › Animate Effects, the Surface header's Play); paused by default, as the owner asked. */
  effectsPlay: boolean;
  /**
   * View › Show Game Parts: whether the parts only the game reads show (view/game-parts.ts), inside and out, in the view and
   * the lists, on every tab. The app's one switch for them; off as a new install starts.
   */
  gameParts: boolean;
  /** What a new room's floor, walls and ceiling start as (Interior): plain, or none. Null until the user has answered: the first room asks. */
  newRoomWalls: 'plain' | 'none';
  /** What a new room's plain surfaces show (Interior): floor and ceiling pictures of their own, or the walls' picture; or all of them one flat color and no texture. */
  newRoomPictures: 'own' | 'walls' | 'plain';
  /** Whether a new hallway is open into the rooms it meets, or their walls stay closed until something is cut into them (Interior). */
  hallwayEnds: 'open' | 'walled';
  /** What the shapes of the Add menu start with: one flat color and no texture, or the default texture. The last one used. */
  newShapeLook: 'plain' | 'texture';
  /** The light a new room starts with (Interior). */
  newRoomLight: 'Bright' | 'Dim' | 'Dark';
  /** Whose body the user walks in, in Preview: the game's default human, or `previewCharacter`, which is there when this is 'mine'. */
  previewBody: 'default' | 'mine';
  /** The user's own character, read from a .chr file of the game's that they picked. It stays on this PC, and nothing of it goes into a ship. */
  previewCharacter: SavedCharacter | null;
  /** Which of the game's two sets of keys Preview has (keys.ts keymapOf). Classic is the default, by the owner's choice, though the game's source falls back to Modern. */
  previewKeys: KeySet;
  /** How far off Preview's views are, as its keys have left them: the game keeps them too (rust: preview/camera.rs Views). */
  previewViews: PreviewViews;
  /** The strength of the head-up display at the helm in Preview, 0 to 10; 0 is off. */
  previewHudStrength: number;
  /** How much of the planets Preview draws; 'auto', the default, goes down when pictures come late (renderer/preview/planet-level.ts). */
  previewPlanets: PlanetChoice;
  /** Its clouds. Old is the default, by the owner's choice, though the game's is New. */
  previewClouds: CloudChoice;
  /**
   * What happens to the walked space of a room made outside Drydock when the user gives the room another shape (Interior): it stays and the
   * strip warns ('leave', the default), or it is made again to fit in the same step ('remake'). For changes by hand alone: Claude asks.
   */
  resizeWalked: 'leave' | 'remake';
  /** How high over a floor the ship is cut when a tab opens, in feet, within FLOOR_CUT_LIMITS_FT: what the strip over the view was last set to. */
  floorCutFt: number;
  /**
   * The library hook's folder (its hook-dir: requests/ and results/ are in it), a drive-letter path picked through
   * main's folder dialog (Preferences); null until set, and nothing library-related is sent before (Systems S1 Task 7).
   */
  libraryHookDir: string | null;
  /** Whether a design page shows the guide panel (Help › Building Guide): the last tab that opened or closed it says so for the next. */
  guidePanel: boolean;
  /** The left column's width and fold, and the set of tools each split tab was left on (shared/layout.ts). */
  layout: EditorLayout;
  /** Where the ship is and where one stands as Play starts, as chosen last (shared/play-start.ts). */
  playStart: PlayStart;
  /** The Claude pane's height in DIP, within PANE_HEIGHTS (shared/claude-pane.ts). Main's own: a drag in the pane sets it. */
  claudePaneHeight: number;
  /** The size of the text in the reader windows (the guide), in percent. */
  readerZoom: number;
  /** Whether the pane's introduction was read and Claude started from it once. Main's own. */
  claudePaneTold: boolean;
  /** Default AI assistant provider for the unified pane, or null to auto-detect. */
  aiProvider: AiProvider | null;
  /** Whether Drydock asks once a day for a newer version (Preferences › Updates). It asks nothing while no address is built in (main/update.ts). */
  checkForUpdates: boolean;
  /** When it last asked, ms since 1970. Main's own. */
  updateAskedAt: number | null;
}

/** A character file of the game's as the settings keep it (core's `preview.character`): what is in the file, so it can be moved or deleted. */
export interface SavedCharacter {
  /** The file's name, without its folder. */
  file: string;
  /** The file as hex digits. */
  body: string;
  eyeFt: number;
  flies: boolean;
}

/**
 * Core's DEFAULT_EYE_FT (the game's default character's Eye Height, 1.68 m), copied here as a number: this file is
 * bundled into the sandboxed preloads, and a value import from the core facade pulls all of core into them (4 KB to
 * over 4 MB). test/settings.test.ts holds the two equal.
 */
const DEFAULT_EYE_FT = 1.68 / 0.3048;

/** The eye heights Settings.eyeHeightFt takes, in feet: main checks them and Preferences says them. */
export const EYE_LIMITS_FT = Object.freeze([1, 20] as const);

/** Core's FLOOR_CUT_ABOVE_FT, a number here for the same reason (test/settings.test.ts holds the two equal). */
const FLOOR_CUT_ABOVE_FT = 5;

/** The heights Settings.floorCutFt takes: from just over the floor. */
export const FLOOR_CUT_LIMITS_FT = Object.freeze([0.25, 10000] as const);

/** The settings of a new install, and of a file that can't be read. */
export const DEFAULT_SETTINGS: Readonly<Settings> = Object.freeze({
  units: 'm',
  recentProjects: Object.freeze([]) as unknown as string[],
  recentFiles: Object.freeze([]) as unknown as string[],
  lastProject: null,
  claudeEndpoint: false,
  keymap: Object.freeze([]) as unknown as KeyOverride[],
  emulate3Button: false,
  grid: Object.freeze({ sizeFt: null, snapFt: null }),
  defaultProject: null,
  recentCount: 10,
  view: DEFAULT_DISPLAY,
  zoomToMouse: true,
  iconParts: 'drydock',
  eyeHeightFt: DEFAULT_EYE_FT,
  eyeHeightFrom: null,
  effectsPlay: false,
  gameParts: false,
  newRoomWalls: 'plain',
  newRoomPictures: 'plain',
  hallwayEnds: 'open',
  newShapeLook: 'plain',
  newRoomLight: 'Bright',
  resizeWalked: 'leave',
  floorCutFt: FLOOR_CUT_ABOVE_FT,
  previewBody: 'default',
  previewCharacter: null,
  previewKeys: 'classic',
  // The game's own to begin with (PREVIEW_VIEWS, and 5 for the display).
  previewViews: Object.freeze([0, 0, 10, 20, 300] as const),
  previewHudStrength: 5,
  previewPlanets: 'auto',
  previewClouds: 'old',
  libraryHookDir: null,
  guidePanel: false,
  layout: DEFAULT_LAYOUT,
  playStart: DEFAULT_PLAY_START,
  claudePaneHeight: PANE_HEIGHTS.start,
  readerZoom: 100,
  claudePaneTold: false,
  aiProvider: null,
  checkForUpdates: true,
  updateAskedAt: null,
}) as Readonly<Settings>;

/**
 * What a page may change through updateSettings. The project fields are main's (picked through its dialogs); the page
 * may only clear the default project.
 */
export type SettingsPatch = Partial<Pick<Settings, 'units' | 'playStart' | 'keymap' | 'emulate3Button' | 'grid' | 'recentCount' | 'view' | 'zoomToMouse' | 'iconParts' | 'eyeHeightFt' | 'eyeHeightFrom' | 'effectsPlay' | 'gameParts' | 'newRoomWalls' | 'newRoomPictures' | 'hallwayEnds' | 'newShapeLook' | 'newRoomLight' | 'previewBody' | 'previewKeys' | 'previewViews' | 'previewHudStrength' | 'previewPlanets' | 'previewClouds' | 'resizeWalked' | 'floorCutFt' | 'guidePanel' | 'layout' | 'checkForUpdates' | 'aiProvider'>> & { defaultProject?: null };

/** A project folder and the designs in it. */
export interface ProjectInfo {
  /** The folder's path. */
  root: string;
  /** The folder's name, for the window and the project list. */
  name: string;
  /** The designs (.soh files, any case) under the folder, from the root with `/`, sorted. Recovery copies are not designs. */
  designs: string[];
  /** The folder's own recovery copies of designs never saved (`* (unsaved*).recovery.SoH`), by file name, sorted. */
  recovered: string[];
}

/** Where a recovered copy is: the project folder (the default) or the settings folder's recovery folder. */
export type RecoveredPlace = 'project' | 'settings';

/** What the file guard saw happen to the open design's file outside the app. */
export type DiskEvent = { kind: 'changed' } | { kind: 'deleted' };

/**
 * A design read for the page: its path and bytes, or why there is none. Main stays on the window's old file until the
 * page answers a read with `opened(token, accepted)`.
 */
export type OpenResult =
  | {
      ok: true;
      path: string;
      bytes: Uint8Array;
      token: number;
      /** The design's companion, from inside its file (for an older ship, from the file beside it): its text, or null when there is none (or it could not be read). */
      companionText: string | null;
      /** The companion is there but could not be read: why. */
      companionUnread?: string;
      /** The companion is inside the design's file, not in one beside it. */
      companionInside?: true;
      /** What Drydock kept in the file isn't there or can't be read: the page asks whether to put the PC's copy back. */
      lostNotes?: LostNotes;
      /**
       * The design's recovery copy, newer than the file: its bytes, when it was written (ms), and the companion text
       * kept beside it, if any. The page asks whether to restore it.
       */
      recovery?: { bytes: Uint8Array; savedAt: number; companionText?: string; /** The copy's companion is there but couldn't be read: the system's reason. Main then never removes the copy for this tab. */ companionUnread?: string; /** Older than the saved design: offered to restore or discard. */ older?: boolean; /** The design's other copies still on disk. */ others?: string[]; /** Its companion is one Drydock recorded writing, unchanged: it may carry unsaved images (review I6). */ unsavedTrusted?: boolean };
      /**
       * Set when `path` is a recovery copy: the name of the design it is of. The page opens it as a new unsaved design
       * of that name; main doesn't make the copy the window's file.
       */
      unsavedAs?: string;
      /** The file is one that comes with Drydock (the sample ship): a new design, in no file. */
      asNew?: true;
      /** The companion is a recovery copy's Drydock recorded writing, unchanged: its unsaved images are read (review I6). */
      unsavedTrusted?: boolean;
    }
  /** Nothing opened here: cancelled, or (`elsewhere`) main opened the design in another tab or showed the tab that has it. */
  | { ok: false; cancelled: true; elsewhere?: true }
  | { ok: false; cancelled: false; message: string };

/** Notes gone from a design's file: a save outside Drydock dropped them, or they are damaged. `text` and `savedAt` (ms): the copy on this PC, null when there is none, which is said only of damaged ones. */
export type LostNotes = { why: 'outside' | 'damaged'; text: string | null; savedAt: number | null };
/** A copy of a design's notes on this PC, as File › Bring Back Drydock's Notes lists it: the ship's name, its file, and when it was saved (ms). */
export interface NotesCopy {
  id: string;
  name: string;
  file: string;
  savedAt: number;
}

/** What another program did to a texture file of the open design: saved something else into it, took it away, left something there that is no picture, or put back what it held. `before`: it was so when the design was opened, whose list has another hash for the file; `doubt`: and another program has saved the design since that list was written, so its pictures may be newer. 'link': the textures folder is a link, so nothing in it is watched. */
export type OutsideNews = { what: 'changed' | 'gone' | 'unreadable' | 'back'; file: string; reason?: string; before?: true; doubt?: true } | { what: 'link' };
/** Such a file as main read it for the page, or what is wrong with it (`reason`: the end of a sentence about it). `later`: it was saved after the design file was, or since the design was opened. */
export type OutsideRead = { ok: true; bytes: Uint8Array; later?: true } | { ok: false; what: 'gone' | 'unreadable'; reason?: string };

/** How a save went: written, refused because the file changed on disk (ask, then write with overwriteChanged), or not. */
export type WriteResult =
  | {
      ok: true;
      path: string;
      /** What to tell the user about the companion and the pictures beside the design. */
      notes: string[];
      /**
       * Pictures stored under a new name in the new folder, because a different picture already had theirs there: old
       * path to new ('references/side.png' to 'references/side 2.png'). The companion written names the new ones.
       */
      renamed?: Record<string, string>;
      /**
       * A save to another folder: the library refs main rebased, old relative path to new ('Props.SoH' to
       * '../Props.SoH'). The companion written holds the new ones; the page renames them in its history.
       */
      libraryPaths?: Record<string, string>;
      /**
       * The texture list's unsaved images main wrote into the textures folder (Surface B), by the names the companion
       * held before this save, each with the file it is in now: the page drops them from its history (DocumentHost.saveDone, which takes all of these at once)
       * once this answer is in. Not in `renamed`, which is for files: another state may name a file as this image was named.
       */
      written?: Record<string, string>;
      /**
       * The paint layers main wrote, or copied to another folder: by the name the companion held before this save, the
       * file now and the hash of its bytes. The page records them in its history. `moved`: the design is in
       * another folder now, so no other layer file is known there.
       */
      layers?: Record<string, { file: string; sha256: string }>;
      moved?: boolean;
      /** The hashes the companion written has for source files, by the file's name now: the page records them too. */
      sources?: Record<string, string>;
      /** Something of the design isn't in the files: a paint layer, a new source image or the companion couldn't be written (the notes say which). The design still counts as unsaved. */
      leftUnsaved?: boolean;
      /** The layer files left as they are because another program saved them, by the names the companion held: `layers` has the file each layer is in now. */
      outside?: string[];
      /** The ship alone was written, as the user agreed after `noNotes`. The design took nothing of the save: it still has the file it had, and is unsaved. */
      withoutNotes?: true;
      /** A copy was written (CompanionSave.copy): the design keeps its file and what it has unsaved. */
      copied?: true;
    }
  /** Nothing is written: the companion's text couldn't be had (`noNotes` says why). The page asks whether to write the ship without it. */
  | { ok: false; noNotes: string; path: string }
  /** Nothing is written yet: the files of these layers are gone, or in no state to copy, so the page sends their pictures and writes again at `path`. */
  | { ok: false; needLayers: string[]; path: string }
  /** Nothing is written yet: the design's companion couldn't be read, and it isn't the one at `path`, so the page begins the save again with one of the session's own. */
  | { ok: false; needAnew: true; path: string }
  /** `other`: the file there was never this design's own. */
  | { ok: false; changedOnDisk: true; other?: true }
  | { ok: false; cancelled: boolean; message?: string };

/**
 * The companion's part of a save: its text (null when none is kept), the text for a design with nothing to keep that has
 * to say so, and whether the companion this window opened was unreadable.
 */
export interface CompanionSave {
  text: string | null;
  overExisting: string;
  unreadable: boolean;
  /** The library refs' paths in the companion now and in every undo and redo state: a save to another folder rebases them all. */
  libraryRefs?: string[];
  /** The source files the texture list names now and in every undo and redo state: a save to another folder copies them all. */
  sourceNames?: string[];
  /** The texture list's images not yet in the textures folder (Surface B): 'textures/<name>.png' to base64 PNG; main writes them before the companion. */
  unsaved?: Record<string, string>;
  /** The paint layers whose pixels the page holds: the hash of each one's file as last read or written, and its PNG when that file doesn't hold it. Main writes them before the design. */
  layers?: LayerToSave[];
  /** Every layer file any state of the undo history names. */
  layerNames?: string[];
  /** The source files whose change the user hasn't answered about, or that couldn't be taken in: the hash the list has for them stays. */
  unsettled?: string[];
  /** The save's number in the document worker (SaveBegun.save): main asks it for the companion's text once the other files have their names. */
  save?: number;
  /** The try after needAnew: a companion begun anew. With `unreadable` still true the worker couldn't, and nothing of the session is in the save but the design. */
  anew?: boolean;
  /** With `unreadable`: the session has paint or notes of its own, which are in no file unless they are saved somewhere else. */
  unkept?: boolean;
  /** The second try after needLayers. */
  complete?: boolean;
  /** After noNotes, on the user's word: the ship alone is written, and nothing beside it. */
  withoutNotes?: boolean;
  /** Save a Copy: the file is written whole, and the design stays with the file it has. */
  copy?: boolean;
  /** Claude's save: the save dialog says so. */
  byClaude?: boolean;
}

/** What the page tells main about its design, for the title, the close question and the menu. */
export interface DocumentState {
  path: string | null;
  name: string;
  dirty: boolean;
  undoLabel: string | null;
  redoLabel: string | null;
}

/** What a tab's page opened as it started (its first file, or none) and the status lines said during that open. */
export interface PageReady {
  path: string | null;
  said: string[];
}

/**
 * A file command Claude's new_design, open_design or save_design sends to the window's page. The page runs it as the
 * user's own File command would, with the same questions, and answers with claudeFileDone.
 */
export type ClaudeFileCommand =
  | { kind: 'new'; name?: string }
  | { kind: 'open'; path: string }
  /** `withoutNotes`: what Claude answers, for the user, to the question whether to save a ship whose notes can't be had. */
  | { kind: 'save'; path?: string; withoutNotes?: boolean; copy?: boolean }
  /** finalize_design: Finalize runs on the page (Systems S1 Task 8). */
  | { kind: 'finalize' }
  /** save_to_library: the page's Finalize at its library stage, and the answer once the user has pressed Save there. */
  | { kind: 'library-save'; mode?: 'anywhere' | 'designer' }
  /** open_from_library and media_save: the Library panel asks the user to press its button; the answer is what the game said. */
  | { kind: 'library-open' }
  | { kind: 'library-media' };

/** A link as the download approval lists it: the link, its site, and its size in bytes when the server said. */
export interface LinkToApprove {
  url: string;
  site: string;
  bytes: number | null;
}

/** A link refused after its size was asked (a redirect off https, too many, over 64 MB), with the words saying why. */
export interface RefusedLink {
  url: string;
  why: string;
  /** Set for a link of Claude's blocked as a local-network address. */
  blocked?: true;
}

/** Who asked for a download: the user's own Add from link, or Claude's add_reference_from_url. */
export type LinkAsker = 'user' | 'claude';

/** One approval main asks the page for: the links to tick, who asked, and (for Claude) the links refused already. */
export interface LinkAsk {
  from: LinkAsker;
  list: LinkToApprove[];
  refused: RefusedLink[];
  /** For Claude's call: its number, which its pictures come back with (onClaudePictures), so the page knows the design asked on. */
  batch?: number;
}

/** One link's download: the picture's bytes as they came and the name to keep it under, or why it wasn't downloaded. */
export type FetchedPicture = { url: string; ok: true; bytes: Uint8Array; name: string } | { url: string; ok: false; why: string };

/** A question main shows as a system dialog; the answer is the index of the button picked. */
export interface Question {
  message: string;
  detail?: string;
  buttons: string[];
  cancelId: number;
  /** The button with the focus at first; the first when left out. */
  defaultId?: number;
  /** A line over the message: TEXT.claude.asks for a question one of Claude's tools brought up. */
  title?: string;
}

/**
 * A clip of parts on the app clipboard (main/app-clipboard.ts): Ctrl+C in one window, Ctrl+V in any. `bytes` is a
 * design holding the copied parts and the palette (api.saveDesign(api.clipOf(design, ids))); `parts` how many it holds;
 * `from` the name of the design it was copied from, for the status line.
 */
export interface ClipData {
  readonly bytes: Uint8Array;
  readonly parts: number;
  readonly from: string;
  /** Which of its images hold pictures made from the game's textures (api.gameTexturesOf), whose notice goes with them. */
  readonly game?: string;
  /** The layers of the sheets its parts show, and its marks and panel lines (api.clipSheets). */
  readonly sheets?: string;
  /** Set for a clip copied from a prop library holding whole props: they paste linked. */
  readonly props?: ClipProps;
  /** At paste, for a clip from a library that pastes plain here: why it can't paste linked, for the status line. */
  readonly plainWhy?: string;
  /**
   * Set by the page for a copy in a prop library of something other than whole props, which pastes plain: the prop only
   * some of whose parts were copied, or null when the whole props came with parts in no prop; `noProps` when none of
   * the copied parts is in a prop.
   */
  readonly partial?: { readonly prop: string | null; readonly noProps?: true };
}

/**
 * A clip copied from a library: the whole props it holds (keys), the library's companion text, whether the library tab
 * was unsaved; main adds `ref` at paste (the library as a ref from the pasting design's folder). The page never sends a
 * ref and never gets an absolute path.
 */
export interface ClipProps {
  readonly keys: readonly string[];
  readonly companion: string;
  readonly dirty: boolean;
  readonly ref?: string;
  /** At paste: the ref leads where the pasting design doesn't read libraries yet (another project), said for the status line. */
  readonly note?: string;
}

/** The project's prop library: one per project, in the project folder. Main makes and finds it; the page names it. */
export const LIBRARY_FILE = 'Props.SoH';

/**
 * A prop library read for the page: the ref it was read at (from the design's folder), its bytes and its companion
 * text, and `unsaved` when a tab has the library open with changes not saved yet (the read is of the file as saved); or
 * why not. noProject: neither the design nor its window has a folder to read from; none: the project has no
 * Props.SoH; missing: no file at the ref; outside: the ref leads out of the folders this tab may read libraries from (the
 * project, the design's folder, a folder picked with Relocate), or isn't a ref at all; otherDrive: no ref from the
 * design's folder reaches the project's library (it is on another drive); notLibrary: a design whose companion has no
 * library; unreadable: the file or its companion (or its library header) can't be read, with the system's or core's
 * words in `detail`.
 */
/** A room on its way from a ship to the library: the ship's bytes and companion text, the rooms by key, and what Save Room was told. */
export interface SentRoom {
  readonly design: Uint8Array;
  readonly companion: string;
  readonly rooms: readonly string[];
  readonly name: string;
  readonly shared: readonly string[];
}

/** A sent room as the library's tab takes it. `sent`: its number, by which that tab says what became of it (roomTaken). */
export interface TakenRoom extends SentRoom {
  readonly sent: number;
}

/** The ref that asks readLibrary for Drydock's furniture set (the tools know it by the same name). No file has it: ':' is in no file name on Windows. */
export const FURNITURE_REF = 'drydock:furniture';

/** A library as main read it. `layers`: the pictures of its sheets' layers by file, and `fonts`, those it letters with, both from its own textures folder. */
export type LibraryRead =
  | { ok: true; ref: string; bytes: Uint8Array; companionText: string; unsaved?: true; layers?: Record<string, Uint8Array>; fonts?: { sha256: string; bytes: Uint8Array }[] }
  | { ok: false; reason: 'noProject' | 'none' | 'missing' | 'outside' | 'otherDrive' | 'notLibrary' | 'unreadable'; detail?: string };

/** The argument main gives the design page under DRYDOCK_TEST_HOOKS=1 (main/shell-window.ts tabViewOptions). */
export const TEST_HOOKS_ARG = '--drydock-test-hooks';

/**
 * The page's only way to the main process (window.drydock). Main checks every path against the window's PathGrants;
 * the page can't set the project, the recent list or the last project except through a dialog main shows.
 */
export interface DrydockBridge {
  /** Whether main started the page with TEST_HOOKS_ARG (DRYDOCK_TEST_HOOKS=1): the page then sets window.drydockTest. */
  testHooks: boolean;
  /** A path from the command line or "open in new window", or null. */
  initialFile(): Promise<OpenResult | null>;
  /** Shows the open dialog and grants the picked file to this window. */
  openDialog(): Promise<OpenResult>;
  /** Refused unless the window may read the path. */
  openPath(path: string): Promise<OpenResult>;
  openFolderDialog(): Promise<ProjectInfo | null>;
  project(): Promise<ProjectInfo | null>;
  write(path: string, bytes: Uint8Array, overwriteChanged: boolean, companion: CompanionSave): Promise<WriteResult>;
  /** Shows the Save As dialog in the project folder and writes there; the chosen path is granted to this window. */
  saveAsDialog(suggestedName: string, bytes: Uint8Array, companion: CompanionSave): Promise<WriteResult>;
  reread(): Promise<OpenResult>;
  /**
   * The page's answer to a read (openDialog, openPath, initialFile, reread): whether it loaded the design. Only then
   * does main move the window to that file (its watch, the hash a save compares with, its grant, which window has it).
   */
  opened(token: number, accepted: boolean): void;
  /** The page took File > New: its design is in no file. Main lets go of the old file and any read still waiting. */
  cleared(): void;
  /** The project list's Ctrl+click: main checks the path and opens it, granted, in a new window. */
  openInNewWindow(path: string): void;
  setDocumentState(s: DocumentState): void;
  /**
   * What the Object and Mesh menus depend on (model-menus.ts): the mode, the selected parts, the picked elements. Main
   * keeps one per window and rebuilds the app menu when the focused window's changes; the title and the recovery copy
   * don't hear of it.
   */
  setModelState(s: ModelMenuState): void;
  /** Preview has the page's keys, or lets them go: meanwhile main takes none before the page (menu.ts MAIN_KEYS), as Ctrl is a key of the walk. */
  previewHasKeys(on: boolean): void;
  ask(q: Question): Promise<number>;
  /** Asks main to do one of its own actions (MAIN_ACTIONS) for this tab. */
  mainAction(a: MainAction): void;
  settings(): Promise<Settings>;
  setUnits(u: Units): Promise<void>;
  /** Changes the settings `patch` names (checked by main), saves them, and sends the result to every window; answers it. */
  updateSettings(patch: SettingsPatch): Promise<Settings>;
  onSettings(fn: (s: Settings) => void): () => void;
  /** Opens the Preferences window, or brings it forward when it is open (Edit › Preferences…). */
  openPreferences(): void;
  onDisk(fn: (e: DiskEvent) => void): () => void;
  onCommand(fn: (a: ActionId) => void): () => void;
  /**
   * Main asks the page to save (Save As for a design never saved), before its tab closes: the page saves, then answers
   * the token once with saveDone.
   */
  onSaveRequest(fn: (token: number) => void): () => void;
  /** The page's answer to a save request: whether the design was saved. */
  saveDone(token: number, ok: boolean): void;
  /** A line main has for this tab's status bar, shown as a note (the memory note for many tabs). */
  onStatus(fn: (text: string) => void): () => void;
  /** Whether this tab is the one its window shows: a hidden tab draws nothing until it is shown again. */
  onShown(fn: (shown: boolean) => void): () => void;
  /** The page has started: what it opened, once, after its first document state. */
  pageReady(r: PageReady): void;
  /** The project folder of this tab's window changed in another tab, or its recovered copies did: the list reads it again. */
  onProjectChanged(fn: () => void): () => void;
  /** A request to the window's document worker (doc-protocol.ts); main passes on only the types the page may send. */
  docPost(m: unknown): void;
  /** Each event from the window's document worker that main doesn't keep. */
  onDoc(fn: (m: unknown) => void): () => void;
  /** The window's document worker stopped; main has started a new one, with no design open. */
  onDocLost(fn: (reason: string) => void): () => void;
  /** A recovery copy of the design the page shows, and its companion text, after its worker was lost; with null, one as the new worker holds the design, which is open there. */
  recoverNow(bytes: Uint8Array | null, companionText?: string | null, companionLeftOut?: RecoveryLeftOut[]): void;
  /** The user chose "Open the saved design" over the recovery copy they were offered: main removes the copy. */
  dropRecovery(): void;
  /**
   * Opens one of the project's recovered copies (ProjectInfo.recovered) as a new unsaved design; with `place` 'settings',
   * one of keptCopies.
   */
  openRecovered(name: string, place?: RecoveredPlace): Promise<OpenResult>;
  /** Deletes one of the recovered copies, as openRecovered names it; the page asks the user first. Answers why it didn't, or null. */
  discardRecovered(name: string, place?: RecoveredPlace): Promise<string | null>;
  /** The settings folder's copies of designs never saved that no window holds (left when the whole app stopped), by file name. */
  keptCopies(): Promise<string[]>;
  /** The copies of designs' notes on this PC, the newest first. */
  notesCopies(): Promise<NotesCopy[]>;
  /** The companion text of one of them, for this tab's design; null when it can't be read. */
  readNotes(id: string): Promise<string | null>;
  /** The number of the place Preview's space shows: the same for every tab until the app is closed (main/sky-place.ts). */
  skyPlace(): Promise<number>;
  /** The mods whose displays Preview can show, read and checked anew at each call (main/mods.ts). */
  mods(): Promise<ModsFound>;
  /** Something main has to tell the user about this window (a recovery copy written elsewhere); shown in the status bar. */
  onNotice(fn: (text: string) => void): () => void;
  /** Claude's file command for this window (new, open or save); the page answers each token once with claudeFileDone. */
  onClaudeFile(fn: (token: number, cmd: ClaudeFileCommand) => void): () => void;
  /** The page's answer to a Claude file command: whether it did it, and what to tell Claude. */
  claudeFileDone(token: number, ok: boolean, text: string): void;
  /** Shows the open dialog for a reference picture (PNG, JPEG or WebP) and reads the picked file. */
  pickReferenceImage(): Promise<{ ok: true; name: string; bytes: Uint8Array } | { ok: false; reason: 'cancelled' | string }>;
  /** Add › Kit Piece…: shows the open dialog for a library design (.SoH) and reads the picked file, 64 MiB at most. */
  pickKitLibrary(): Promise<{ ok: true; name: string; bytes: Uint8Array } | { ok: false; reason: 'cancelled' | string }>;
  /** Preview's target: shows the open dialog for a ship's design (.SoH) and reads the picked file, 64 MiB at most. It is only read. */
  pickTargetShip(): Promise<{ ok: true; name: string; bytes: Uint8Array } | { ok: false; reason: 'cancelled' | string }>;
  /**
   * File › Import…: shows the open dialog for a model file (OBJ, glTF, GLB, STL) and reads the picked file, 64 MiB at
   * most (core's MAX_FILE_BYTES); its format comes from its ending. The page never gets the path.
   */
  pickModelFile(): Promise<{ ok: true; name: string; format: MeshFormat; bytes: Uint8Array } | { ok: false; reason: 'cancelled' | string }>;
  /**
   * File › Export…: shows the save dialog for a model file, starting at `name` (its ending, .obj or .glb, picks the
   * format) in the project folder or the design's, and writes `bytes` where the user chose. Answers the written file's
   * name; the page never gets the path.
   */
  saveExport(name: string, bytes: Uint8Array): Promise<{ ok: true; name: string } | { ok: false; reason: 'cancelled' | string }>;
  /**
   * View › Save View as Image: shows the save dialog for a PNG, starting at `name` (it ends in .png) in the project
   * folder or the design's, and writes `png` where the user chose. Answers the written file's name; the page never gets
   * the path.
   */
  saveImage(name: string, png: Uint8Array): Promise<{ ok: true; name: string } | { ok: false; reason: 'cancelled' | string }>;
  /**
   * Keeps a PNG in the design's references folder (the project folder's for a design never saved) under `name`, or a
   * numbered name when another file has it; answers the path from the design's folder ('references/side.png').
   */
  storeReference(name: string, png: Uint8Array): Promise<{ ok: true; file: string; at?: string } | { ok: false; reason: string }>;
  /** Reads a picture the companion names ('references/side.png'), under Claude's own rule for that folder. */
  readReference(file: string): Promise<{ ok: true; bytes: Uint8Array } | { ok: false; reason: string }>;
  /**
   * Keeps a texture's source unchanged in the design's textures folder (the project folder's for a design never saved)
   * under `name`, or a numbered name when another file has it; a source that isn't a PNG comes with its pixels
   * (`rgba`), kept as a lossless PNG beside it. `avoid`: the paint layers' files (api.layerFiles), whose names it never takes. Answers the paths from the design's folder ('textures/plates.png').
   */
  placeTexture(name: string, bytes: Uint8Array, rgba?: { w: number; h: number; px: Uint8Array }, avoid?: readonly string[]): Promise<{ ok: true; file: string; original?: string; created: string[] } | { ok: false; reason: string }>;
  /** Takes back files placeTexture wrote new (its `created`) when the edit that was to use them was refused. */
  unplaceTexture(files: readonly string[]): Promise<string[]>;
  /** The edit that used files placeTexture wrote new was accepted: main never takes them back. */
  keepPlacedTexture(files: readonly string[]): void;
  /**
   * The texture list's source PNGs, read in one call from the design's textures folder (the project folder's for a
   * design never saved), by path ('textures/plates.png'); a file that is gone, or a path outside that folder, is
   * simply not in the answer. The Surface tab hands them to core for the edits that redraw a picture.
   */
  textureSources(files: readonly string[]): Promise<Record<string, Uint8Array>>;
  /** The page loaded these files, read with textureSources, as the design's paint layers: main may replace those that are the files the design has on record. */
  layersLoaded(files: readonly string[]): void;
  /** A font the user picks in a file dialog, kept by Drydock until a save puts it beside the design. `reason` is 'cancelled', or a sentence for the user. */
  pickFont(): Promise<{ ok: true; file: string; sha256: string; bytes: Uint8Array } | { ok: false; reason: string }>;
  /** Those of these fonts (api.fontFiles) that are there with the very bytes the design names. */
  readFonts(fonts: readonly { readonly file: string; readonly sha256: string }[]): Promise<{ sha256: string; bytes: Uint8Array }[]>;
  /**
   * The texture files the open design names now (its paint layers' and its textures' sources): main watches them for what
   * other programs save there (onOutside). An empty list stops it. `known`: the hash the texture list has for a source file,
   * so one changed while the design was closed is told of too.
   */
  watchTextures(files: readonly string[], known?: Readonly<Record<string, string>>): void;
  /** Calls `fn` when another program did something to one of them; returns the call that stops it. */
  onOutside(fn: (news: OutsideNews) => void): () => void;
  /** Before a save: main looks at these files now, and answers what there is to tell of them, told before or not. */
  lookOutside(files: readonly string[]): Promise<OutsideNews[]>;
  /** One of the files watched as it is now, once it holds still: main takes it as read. */
  outsideFile(file: string): Promise<OutsideRead>;
  /** The picture on the system clipboard as PNG bytes, or null when it holds none. */
  clipboardImage(): Promise<Uint8Array | null>;
  /**
   * Add from link…: main sizes the links, asks the user which to download (onAskLinks, in this window), downloads those
   * and answers one entry a link, in order. The page converts and stores the pictures as it does a picked file.
   */
  fetchReferenceLinks(urls: string[]): Promise<FetchedPicture[]>;
  /** Main asks which links to download; the page shows the list and answers each token once with linksChosen. */
  onAskLinks(fn: (token: number, ask: LinkAsk) => void): () => void;
  /** The user's answer: a tick a link, in the list's order, or null for no. */
  linksChosen(token: number, ticks: boolean[] | null): void;
  /** Claude's add_reference_from_url, downloaded: the page adds the pictures on `view` and answers once with claudePicturesDone. */
  onClaudePictures(fn: (token: number, pictures: FetchedPicture[], view: string, batch: number) => void): () => void;
  /** The page's answer to Claude's pictures: one line a link, added or why not. */
  claudePicturesDone(token: number, lines: string[]): void;
  /** Ctrl+C: puts the clip on the app clipboard every window reads, in place of the one before. False when main won't hold it (past 64 MiB). */
  clipCopy(clip: ClipData): Promise<boolean>;
  /** Ctrl+V: the clip on the app clipboard, from whichever window copied it, or null when nothing was copied since the app started. */
  clipPaste(): Promise<ClipData | null>;
  /** Whether the app clipboard holds a clip now: asked once as the page starts, then onClip keeps it. */
  clipHeld(): Promise<boolean>;
  /** Each time the app clipboard takes a clip, from any window: whether it holds one (F3 grays Paste by it, as the menu does). */
  onClip(fn: (held: boolean) => void): () => void;
  /** Reads the library at `ref` (from the design's folder); null: the window's project Props.SoH. */
  readLibrary(ref: string | null): Promise<LibraryRead>;
  /**
   * Asks, then makes the project's Props.SoH (never over a file there) and opens it in a tab of its own (a new tab, or
   * the tab already showing it, brought forward); never in place of this tab's design, blank or not.
   */
  createLibrary(): Promise<{ ok: true } | { ok: false; reason: 'cancelled' | 'noProject' | string }>;
  /** Opens the project's Props.SoH as createLibrary opens it. */
  openLibrary(): Promise<{ ok: true } | { ok: false; reason: 'noProject' | 'none' | string }>;
  /**
   * Relocate: the open dialog for a library; answers the picked file's ref from the design's folder and its library id,
   * and lets this tab read libraries in that folder (not the folders below it) for the session.
   */
  relocateLibrary(): Promise<{ ok: true; ref: string; id: string } | { ok: false; reason: 'cancelled' | 'notLibrary' | 'noProject' | string }>;
  /**
   * Save Room from a ship: main brings the project library's tab forward, or opens it as File > Prop Library does (making
   * the library first, by its usual question), and holds the room for that tab. Nothing is written: the library's page
   * adds it to its own document as one undo step.
   */
  sendRoom(room: SentRoom): Promise<{ ok: true } | { ok: false; reason: 'cancelled' | 'noProject' | string }>;
  /** The room held for this tab's library, once; null when there is none. */
  takeSentRoom(): Promise<TakenRoom | null>;
  /** What became of the room taken as `sent`: it is in the library (null), or why it isn't. Main says so in the tab it came from. */
  roomTaken(sent: number, why: string | null): void;
  /** A room is held for this tab, which was open already. */
  onRoomSent(fn: () => void): () => void;
  /** A library was saved, in any tab of any window but this one: its library id. */
  onLibrarySaved(fn: (libraryId: string) => void): () => void;
  /**
   * Writes Finalize's result (the worker's FinalizeAnswer: its bytes and source) as Name.final.SoH beside the tab's
   * design: only while the design has a file, no unsaved changes, and the file on disk is the one the plan was made
   * from. A copy there that Drydock didn't write is asked about first. One sentence when nothing was written.
   * `notes` (api.finalNotes; null for none) stay on this PC, where the copy opens with them.
   */
  writeFinalCopy(bytes: Uint8Array, source: string, notes: string | null): Promise<{ ok: true; path: string } | { ok: false; text: string }>;
  /** The tab's final copy's path when it was made from the design now on disk, else null. */
  finalCopyOf(): Promise<string | null>;
  /** The game library's status as it stands (the library hook's), with the status bar's words. */
  libraryStatus(): Promise<{ status: LibraryStatus; text: string }>;
  /** The Library panel or the library box opened or closed in this tab: main asks the hook's status only while one is open. */
  libraryWant(what: 'panel' | 'box', on: boolean): void;
  /** Every new library status, with the status bar's words. */
  onLibraryStatus(fn: (status: LibraryStatus, text: string) => void): () => void;
  /** What this tab's waiting library box says now (waiting for you in the game, the game not answering, an old hook). */
  onLibrarySaid(fn: (text: string) => void): () => void;
  /** The library thumbnail of the tab's view, as it would be sent (256 px, unlabelled), or why there is none. */
  libraryPreview(): Promise<{ png: Uint8Array } | { error: string }>;
  /**
   * Save to Library is about to run: with no hook folder set, main's folder dialog asks for one and saves it, as Preferences does.
   * `ready`: go on. `text`: why the folder won't do, or a word about it; null for none (the user called it off, say).
   */
  libraryFolder(): Promise<{ ready: boolean; text: string | null }>;
  /** Saves the tab's final copy to the game library through the hook; `needsFinalize` when there is no current final copy. */
  librarySave(o: LibrarySaveOptions): Promise<LibraryOutcome>;
  /** The library list; `refresh` only when the last view said nextIsRefresh. */
  libraryList(refresh: boolean): Promise<LibraryListView>;
  /** Open from the library: names a new file, then the game's own window picks the design; the file opens in a tab. */
  libraryOpen(): Promise<LibraryOutcome>;
  /** Save a blueprint to storage media through the game's own window (in a studio). */
  libraryMediaSave(): Promise<LibraryOutcome>;
  /** Cancel in the library box: withdraws a request the game hasn't taken. Answers what happened, or '' with none waiting. */
  libraryCancel(): Promise<string>;
  /** The library list Claude's list_library brought (main asked the hook once for it): the Library panel shows it. */
  onLibraryListed(fn: (view: LibraryListView) => void): () => void;
  /** The guide panel's own calls (shared/guide.ts). */
  guide: GuideBridge;
}

/** The IPC channel names. Calls the page invokes and messages main sends. */
export const CHANNELS = Object.freeze({
  initialFile: 'drydock:initial-file',
  openDialog: 'drydock:open-dialog',
  openPath: 'drydock:open-path',
  openFolderDialog: 'drydock:open-folder-dialog',
  project: 'drydock:project',
  write: 'drydock:write',
  saveAsDialog: 'drydock:save-as-dialog',
  reread: 'drydock:reread',
  opened: 'drydock:opened',
  cleared: 'drydock:cleared',
  openInNewWindow: 'drydock:open-in-new-window',
  setDocumentState: 'drydock:set-document-state',
  setModelState: 'drydock:set-model-state',
  previewHasKeys: 'drydock:preview-has-keys',
  ask: 'drydock:ask',
  mainAction: 'drydock:main-action',
  getSettings: 'drydock:settings',
  setUnits: 'drydock:set-units',
  updateSettings: 'drydock:update-settings',
  openPreferences: 'drydock:open-preferences',
  // main to page
  settings: 'drydock:settings-changed',
  disk: 'drydock:disk',
  command: 'drydock:command',
  saveRequest: 'drydock:save-request',
  status: 'drydock:status',
  shown: 'drydock:shown',
  projectChanged: 'drydock:project-changed',
  // page to main
  saveDone: 'drydock:save-done',
  pageReady: 'drydock:page-ready',
  // the document worker
  docPost: 'drydock:doc-post',
  docEvent: 'drydock:doc-event',
  docLost: 'drydock:doc-lost',
  recoverNow: 'drydock:recover-now',
  // recovery copies
  dropRecovery: 'drydock:drop-recovery',
  openRecovered: 'drydock:open-recovered',
  discardRecovered: 'drydock:discard-recovered',
  keptCopies: 'drydock:kept-copies',
  notesCopies: 'drydock:notes-copies',
  readNotes: 'drydock:read-notes',
  skyPlace: 'drydock:sky-place',
  mods: 'drydock:mods',
  notice: 'drydock:notice',
  // Claude's file commands
  claudeFile: 'drydock:claude-file',
  claudeFileDone: 'drydock:claude-file-done',
  // reference pictures
  pickReferenceImage: 'drydock:pick-reference-image',
  // Add › Kit Piece…
  pickKitLibrary: 'drydock:pick-kit-library',
  // Preview's target
  pickTargetShip: 'drydock:pick-target-ship',
  // File › Import…
  pickModelFile: 'drydock:pick-model-file',
  // File › Export…
  saveExport: 'drydock:save-export',
  // View › Save View as Image
  saveImage: 'drydock:save-image',
  storeReference: 'drydock:store-reference',
  readReference: 'drydock:read-reference',
  // the texture list's source images (Surface A)
  placeTexture: 'drydock:texture-place',
  textureSources: 'drydock:texture-sources',
  layersLoaded: 'drydock:layers-loaded',
  pickFont: 'drydock:pick-font',
  readFonts: 'drydock:read-fonts',
  watchTextures: 'drydock:watch-textures',
  outside: 'drydock:outside',
  lookOutside: 'drydock:look-outside',
  outsideFile: 'drydock:outside-file',
  unplaceTexture: 'drydock:texture-unplace',
  keepPlacedTexture: 'drydock:texture-keep-placed',
  clipboardImage: 'drydock:clipboard-image',
  // reference pictures from links
  fetchReferenceLinks: 'drydock:fetch-reference-links',
  askLinks: 'drydock:ask-links',
  linksChosen: 'drydock:links-chosen',
  claudePictures: 'drydock:claude-pictures',
  claudePicturesDone: 'drydock:claude-pictures-done',
  // the app clipboard (Ctrl+C, Ctrl+V)
  clipCopy: 'drydock:clip-copy',
  clipPaste: 'drydock:clip-paste',
  clipHeld: 'drydock:clip-held',
  // main to page
  clipChanged: 'drydock:clip-changed',
  // the prop library
  readLibrary: 'drydock:read-library',
  createLibrary: 'drydock:create-library',
  openLibrary: 'drydock:open-library',
  relocateLibrary: 'drydock:relocate-library',
  sendRoom: 'drydock:send-room',
  takeSentRoom: 'drydock:take-sent-room',
  roomTaken: 'drydock:room-taken',
  // main to page
  roomSent: 'drydock:room-sent',
  librarySaved: 'drydock:library-saved',
  // Finalize's copy and the game library (Systems S1 Task 7)
  writeFinalCopy: 'drydock:write-final-copy',
  finalCopyOf: 'drydock:final-copy-of',
  libraryStatus: 'drydock:game-library-status',
  libraryWant: 'drydock:game-library-want',
  libraryPreview: 'drydock:game-library-preview',
  libraryFolder: 'drydock:game-library-folder',
  librarySave: 'drydock:game-library-save',
  libraryList: 'drydock:game-library-list',
  libraryOpen: 'drydock:game-library-open',
  libraryMediaSave: 'drydock:game-library-media-save',
  libraryCancel: 'drydock:game-library-cancel',
  libraryListed: 'drydock:game-library-listed',
  // main to page
  libraryStatusChanged: 'drydock:game-library-status-changed',
  librarySaid: 'drydock:game-library-said',
  // The guide panel, its notes and the usage log (GuideBridge; main/guide-ipc.ts).
  guideNotes: 'drydock:guide-notes',
  guideSetNote: 'drydock:guide-set-note',
  guideMoved: 'drydock:guide-moved',
  usageStatus: 'drydock:usage-status',
  usageStart: 'drydock:usage-start',
  usageLogging: 'drydock:usage-logging',
  usageShow: 'drydock:usage-show',
  usageDelete: 'drydock:usage-delete',
  // main to page
  usageChanged: 'drydock:usage-changed',
} as const);

/**
 * The Preferences window's bridge (window.drydockPrefs, preload/prefs-preload.ts): the settings, their changes, main's
 * folder dialog for the default project and the Claude Code switch. Main answers these only from that window.
 */
export interface PrefsBridge {
  settings(): Promise<Settings>;
  /** Whether this build can look for a newer version at all: without an address built in, the page has no Updates section. */
  updates(): Promise<boolean>;
  /** Changes the settings `patch` names (checked by main, checkSettingsPatch), saves them and tells every window. */
  update(patch: SettingsPatch): Promise<Settings>;
  /** Main's folder dialog for the default project; a cancelled dialog leaves it as it was. Answers the settings. */
  pickDefaultProject(): Promise<Settings>;
  /**
   * Main's folder dialog for the library hook folder, starting at the hook's own default; the folder is checked and
   * saved. Answers the settings, and the refusal or a note in one sentence (null for none). Cancelled, nothing changes.
   */
  pickHookFolder(): Promise<{ settings: Settings; text: string | null }>;
  /**
   * Main's file dialog for the user's character (.chr), which is read, saved and walked in from then on. Answers the settings, and the refusal in one
   * sentence (null for none). Cancelled or refused, nothing changes.
   */
  pickCharacter(): Promise<{ settings: Settings; text: string | null }>;
  /** Quietly enables or disables the local AI assistant endpoint without opening the Connect dialog. */
  setClaude(on: boolean): Promise<void>;
  /** Status of the Antigravity plugin (installed, up-to-date, etc.). */
  antigravityPluginStatus?(): Promise<{ installed: boolean; version: string | null; dir: string; stale: boolean }>;
  /** Installs or updates the Antigravity plugin. */
  installAntigravityPlugin?(): Promise<{ ok: true; dir: string } | { ok: false; message: string }>;
  /** Removes the Antigravity plugin when safe. */
  removeAntigravityPlugin?(): Promise<{ ok: true } | { ok: false; message: string }>;
  /** Opens the Connect AI Assistant dialog. */
  connectAi?(): Promise<void>;
  /** Each settings change, from any window, the menu or this one. */
  onSettings(fn: (s: Settings) => void): () => void;
  /** Closes the Preferences window. */
  close(): void;
}

/** The Preferences window's channels: calls it invokes, and the settings main sends it. */
export const PREFS_CHANNELS = Object.freeze({
  settings: 'drydock-prefs:settings',
  updates: 'drydock-prefs:updates',
  update: 'drydock-prefs:update',
  pickDefaultProject: 'drydock-prefs:pick-default-project',
  pickHookFolder: 'drydock-prefs:pick-hook-folder',
  pickCharacter: 'drydock-prefs:pick-character',
  setClaude: 'drydock-prefs:set-claude',
  agStatus: 'drydock-prefs:ag-status',
  agInstall: 'drydock-prefs:ag-install',
  agRemove: 'drydock-prefs:ag-remove',
  connectAi: 'drydock-prefs:connect-ai',
  close: 'drydock-prefs:close',
  // main to page
  changed: 'drydock-prefs:changed',
} as const);

/**
 * What the About window shows (Help › About Drydock), read by main: the build's name, version and build id, and the
 * about files the build writes to dist/about (LICENSE, NOTICE, third-party-notices.txt), each by its fixed name. A file
 * that isn't there reads as a line saying so (TEXT.about.missing).
 */
export interface AboutInfo {
  name: string;
  version: string;
  build: string;
  license: string;
  notice: string;
  thirdParty: string;
}

/**
 * The only things the About page may ask main to open, by name: Chromium's licenses beside the app.
 * Main maps each name to a fixed path; the page never sends a URL or a path.
 */
export const ABOUT_LINKS = Object.freeze(['chromiumLicenses'] as const);
export type AboutLink = (typeof ABOUT_LINKS)[number];

/** Whether `l` names one of ABOUT_LINKS. */
export function isAboutLink(l: unknown): l is AboutLink {
  return (ABOUT_LINKS as readonly unknown[]).includes(l);
}

/** The About page's bridge (window.drydockAbout, src/preload/about-preload.ts). */
export interface AboutBridge {
  info(): Promise<AboutInfo>;
  /** Opens one of ABOUT_LINKS with the system (a page in the default browser). */
  open(link: AboutLink): void;
  /** Closes the About window. */
  close(): void;
}

/** The About window's channels; main answers them only from that window's main frame (about-window.ts). */
export const ABOUT_CHANNELS = Object.freeze({
  info: 'drydock-about:info',
  open: 'drydock-about:open',
  close: 'drydock-about:close',
} as const);

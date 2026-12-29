// SPDX-License-Identifier: MIT
// The settings file: settings.json in the folder main passes (app.getPath('userData'), so %APPDATA%\Drydock on Windows
// and ~/.config/Drydock on Linux).
import * as nodeFs from 'node:fs';
import { isAbsolute, join } from 'node:path';
import { GRID_LIMITS_FT } from '../shared/grid-snap';
import { displayOf, isDisplayState } from '../shared/display-state';
import { FLOOR_CUT_LIMITS_FT, DEFAULT_SETTINGS, EYE_LIMITS_FT, type SavedCharacter, type Settings, type SettingsPatch, type Units } from '../shared/ipc';
import { layoutOf } from '../shared/layout';
import { playStartOf } from '../shared/play-start';
import { READER_ZOOMS } from '../shared/report';
import { PANE_HEIGHTS } from '../shared/claude-pane';
import { chordKind, KEYMAP, type Chord, type KeyContext, type KeyOverride } from '../shared/keys';
import { type AtomicSyncFs, writeFileAtomicSync } from './file-guard';
import { samePath } from './grants';

export { DEFAULT_SETTINGS };

const isUnits = (v: unknown): v is Units => v === 'm' || v === 'ft';
const isRecord = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);

// Every key context, kept as a record so the build fails when KeyContext gains one this list lacks (a saved rebinding in it would be dropped).
const CONTEXT_SET: Readonly<Record<KeyContext, true>> = { window: true, object: true, edit: true, loft: true, transform: true, toolMenu: true, walk: true, preview: true, helm: true, command: true, navigation: true, engineer: true, fireControl: true, power: true, sensors: true, shields: true, surgery: true, transporter: true, uv: true, knife: true };
const CONTEXTS = Object.keys(CONTEXT_SET) as readonly KeyContext[];
const MOD_KEYS = ['ctrl', 'shift', 'alt'] as const;

/** A chord from parsed JSON, with only a chord's own fields, or null when one is of the wrong type. */
function chordOf(raw: unknown): Chord | null {
  if (!isRecord(raw) || typeof raw.code !== 'string' || raw.code === '') return null;
  const c: { code: string; ctrl?: boolean; shift?: boolean; alt?: boolean; gesture?: 'click' | 'drag' | 'double' } = { code: raw.code };
  for (const m of MOD_KEYS) {
    if (raw[m] === undefined) continue;
    if (typeof raw[m] !== 'boolean') return null;
    c[m] = raw[m];
  }
  if (raw.gesture !== undefined) {
    if (raw.gesture !== 'click' && raw.gesture !== 'drag' && raw.gesture !== 'double') return null;
    c.gesture = raw.gesture;
  }
  return c;
}

/**
 * Whether every chord is of a kind the row takes (Binding.input): keys on a key row, buttons on a button row, keys or a
 * wheel direction on the zoom rows. An action or context this version has no row for is taken as it is: a newer
 * version's binding survives the round trip, and effectiveKeymap ignores it.
 */
function fitsRow(o: KeyOverride): boolean {
  const row = KEYMAP.find((b) => b.action === o.action && b.context === o.context);
  if (!row) return true;
  return o.chords.every((c) => {
    const kind = chordKind(c);
    return row.input === 'keyOrWheel' ? kind === 'key' || kind === 'wheel' : kind === row.input;
  });
}

/** The keymap's bounds: entries kept, an action id's length, chords an entry. A page bug can't grow the file past them. */
const MAX_OVERRIDES = 1000;
const MAX_ACTION_LENGTH = 100;
const MAX_CHORDS = 8;

/** A keymap entry from parsed JSON, or null when it is of the wrong shape or its chords don't fit its row. */
function overrideOf(raw: unknown): KeyOverride | null {
  if (!isRecord(raw) || typeof raw.action !== 'string' || raw.action === '' || raw.action.length > MAX_ACTION_LENGTH) return null;
  if (!CONTEXTS.includes(raw.context as KeyContext) || !Array.isArray(raw.chords) || raw.chords.length > MAX_CHORDS) return null;
  const chords = raw.chords.map(chordOf);
  if (chords.some((c) => c === null)) return null;
  const o: KeyOverride = { action: raw.action, context: raw.context as KeyContext, chords: chords as Chord[] };
  return fitsRow(o) ? o : null;
}

/** One entry a row (action and context): the last, as effectiveKeymap takes it, in its own place. One pass with a map. */
function lastPerRow(list: readonly KeyOverride[]): KeyOverride[] {
  const key = (o: KeyOverride): string => `${o.context}\u0000${o.action}`;
  const last = new Map<string, number>();
  list.forEach((o, i) => last.set(key(o), i));
  return list.filter((o, i) => last.get(key(o)) === i);
}

/** A grid length in feet: a finite number within `limits` (shared/grid-snap.ts), else null. */
const gridLength = (v: unknown, limits: readonly [number, number]): number | null =>
  typeof v === 'number' && Number.isFinite(v) && v >= limits[0] && v <= limits[1] ? v : null;

const isRecentCount = (v: unknown): v is number => typeof v === 'number' && Number.isInteger(v) && v >= 1 && v <= 20;

/** Stand here's eye height, in feet: a finite number within EYE_LIMITS_FT (1 to 20 ft). */
const isEyeHeight = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v) && v >= EYE_LIMITS_FT[0] && v <= EYE_LIMITS_FT[1];
const isFloorCut = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v) && v >= FLOOR_CUT_LIMITS_FT[0] && v <= FLOOR_CUT_LIMITS_FT[1];
const isRoomWalls = (v: unknown): v is Settings['newRoomWalls'] => v === 'plain' || v === 'none';
const isHallwayEnds = (v: unknown): v is Settings['hallwayEnds'] => v === 'open' || v === 'walled';
const isRoomPictures = (v: unknown): v is Settings['newRoomPictures'] => v === 'own' || v === 'walls' || v === 'plain';
const isShapeLook = (v: unknown): v is Settings['newShapeLook'] => v === 'plain' || v === 'texture';
const isRoomLight = (v: unknown): v is Settings['newRoomLight'] => v === 'Bright' || v === 'Dim' || v === 'Dark';
const isPreviewBody = (v: unknown): v is Settings['previewBody'] => v === 'default' || v === 'mine';
/** A character as pickCharacter saves it; the hex digits of a file of 24 to 64 bytes, which the core reads anew each time. */
const characterOf = (v: unknown): SavedCharacter | null => {
  if (!isRecord(v) || typeof v.file !== 'string' || v.file === '' || typeof v.body !== 'string' || !/^(?:[0-9a-f]{2}){24,64}$/.test(v.body)) return null;
  if (typeof v.eyeFt !== 'number' || !Number.isFinite(v.eyeFt)) return null;
  return { file: v.file, body: v.body, eyeFt: v.eyeFt, flies: v.flies === true };
};
const isPlanetChoice = (v: unknown): v is Settings['previewPlanets'] => v === 'auto' || v === 'full' || v === 'medium' || v === 'simple';
const isCloudChoice = (v: unknown): v is Settings['previewClouds'] => v === 'old' || v === 'new';
const isKeySet = (v: unknown): v is Settings['previewKeys'] => v === 'classic' || v === 'modern';
/** The ends of each of the five (rust: preview/camera.rs Views::held). */
const VIEW_LIMITS: readonly (readonly [number, number])[] = [[0, 10], [0, 45], [1, 20], [0, 60], [75, 2400]];
const isViews = (v: unknown): v is Settings['previewViews'] =>
  Array.isArray(v) && v.length === VIEW_LIMITS.length && VIEW_LIMITS.every(([lo, hi], i) => typeof v[i] === 'number' && v[i] >= lo && v[i] <= hi);
const isHudStrength = (v: unknown): v is number => typeof v === 'number' && Number.isInteger(v) && v >= 0 && v <= 10;
const isPaneHeight = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v) && v >= PANE_HEIGHTS.least && v <= PANE_HEIGHTS.most;
/** The file the eye height was read from: a name, or null for the default human. */
const isEyeFrom = (v: unknown): v is string | null => v === null || (typeof v === 'string' && v !== '');

/** The list newest first, each project once (by samePath), at most `max`. */
function trimRecent(list: readonly string[], max: number): string[] {
  const out: string[] = [];
  for (const p of list) {
    if (out.length === max) break;
    if (!out.some((q) => samePath(p, q))) out.push(p);
  }
  return out;
}

/** Settings from parsed JSON: each field that is missing or of the wrong type gets its default, on its own. */
function fromJson(raw: unknown): Settings {
  const o = isRecord(raw) ? raw : {};
  const recent = o.recentProjects;
  const recentCount = isRecentCount(o.recentCount) ? o.recentCount : DEFAULT_SETTINGS.recentCount;
  const grid = isRecord(o.grid) ? o.grid : {};
  const character = characterOf(o.previewCharacter);
  return {
    units: isUnits(o.units) ? o.units : DEFAULT_SETTINGS.units,
    recentProjects:
      Array.isArray(recent) && recent.every((p) => typeof p === 'string' && p !== '') ? trimRecent(recent, recentCount) : [],
    // Entry by entry: only an absolute path stays (a relative one, an empty one or a non-string is dropped alone).
    recentFiles: Array.isArray(o.recentFiles) ? trimRecent(o.recentFiles.filter((p): p is string => typeof p === 'string' && isAbsolute(p)), recentCount) : [],
    lastProject: typeof o.lastProject === 'string' && o.lastProject !== '' ? o.lastProject : null,
    // On only for a saved true: anything else (missing, "yes", 1) is off, as a new install starts.
    claudeEndpoint: o.claudeEndpoint === true,
    // Entry by entry: a bad one is dropped, not the list.
    keymap: Array.isArray(o.keymap) ? lastPerRow(o.keymap.map(overrideOf).filter((x): x is KeyOverride => x !== null)).slice(0, MAX_OVERRIDES) : [],
    emulate3Button: o.emulate3Button === true,
    grid: { sizeFt: gridLength(grid.sizeFt, GRID_LIMITS_FT.grid), snapFt: gridLength(grid.snapFt, GRID_LIMITS_FT.snap) },
    defaultProject: typeof o.defaultProject === 'string' && o.defaultProject !== '' ? o.defaultProject : null,
    recentCount,
    // Field by field: a bad shading falls back alone, the rest kept.
    view: displayOf(o.view),
    // On unless saved off: a bad value reads as the default, as a new install starts.
    zoomToMouse: o.zoomToMouse !== false,
    // The game's pictures only for a saved 'game': anything else reads as Drydock's icons, as a new install starts.
    iconParts: o.iconParts === 'game' ? 'game' : 'drydock',
    eyeHeightFt: isEyeHeight(o.eyeHeightFt) ? o.eyeHeightFt : DEFAULT_SETTINGS.eyeHeightFt,
    eyeHeightFrom: isEyeHeight(o.eyeHeightFt) && isEyeFrom(o.eyeHeightFrom) ? o.eyeHeightFrom : null,
    // Playing only for a saved true: anything else reads as paused, as a new install starts.
    effectsPlay: o.effectsPlay === true,
    // Shown only for a saved true, as a new install starts without them.
    gameParts: o.gameParts === true,
    // Anything else reads as not answered yet, so the first room asks.
    newRoomWalls: isRoomWalls(o.newRoomWalls) ? o.newRoomWalls : 'plain',
    hallwayEnds: isHallwayEnds(o.hallwayEnds) ? o.hallwayEnds : DEFAULT_SETTINGS.hallwayEnds,
    newRoomPictures: isRoomPictures(o.newRoomPictures) ? o.newRoomPictures : DEFAULT_SETTINGS.newRoomPictures,
    newShapeLook: isShapeLook(o.newShapeLook) ? o.newShapeLook : DEFAULT_SETTINGS.newShapeLook,
    newRoomLight: isRoomLight(o.newRoomLight) ? o.newRoomLight : DEFAULT_SETTINGS.newRoomLight,
    // Made again only for a saved 'remake': anything else leaves what the user made, as a new install does.
    resizeWalked: o.resizeWalked === 'remake' ? 'remake' : 'leave',
    floorCutFt: [o.floorCutFt, o.deckCutFt].find(isFloorCut) ?? DEFAULT_SETTINGS.floorCutFt, // deckCutFt: as versions before 2027 called it
    // The saved 'male' and 'female' of older settings were both the default human. One's own needs its character.
    previewBody: o.previewBody === 'mine' && character !== null ? 'mine' : 'default',
    previewCharacter: character,
    previewKeys: isKeySet(o.previewKeys) ? o.previewKeys : DEFAULT_SETTINGS.previewKeys,
    previewViews: isViews(o.previewViews) ? o.previewViews : DEFAULT_SETTINGS.previewViews,
    previewHudStrength: isHudStrength(o.previewHudStrength) ? o.previewHudStrength : DEFAULT_SETTINGS.previewHudStrength,
    previewPlanets: isPlanetChoice(o.previewPlanets) ? o.previewPlanets : DEFAULT_SETTINGS.previewPlanets,
    previewClouds: isCloudChoice(o.previewClouds) ? o.previewClouds : DEFAULT_SETTINGS.previewClouds,
    // A drive-letter path only (the hook takes no other); anything else, an empty one included, reads as none.
    libraryHookDir: typeof o.libraryHookDir === 'string' && o.libraryHookDir.length <= 1024 && /^[A-Za-z]:[\\/]/.test(o.libraryHookDir) ? o.libraryHookDir : null,
    guidePanel: o.guidePanel === true,
    layout: layoutOf(o.layout),
    playStart: playStartOf(o.playStart),
    claudePaneHeight: isPaneHeight(o.claudePaneHeight) ? o.claudePaneHeight : DEFAULT_SETTINGS.claudePaneHeight,
    readerZoom: typeof o.readerZoom === 'number' && READER_ZOOMS.includes(o.readerZoom) ? o.readerZoom : DEFAULT_SETTINGS.readerZoom,
    claudePaneTold: o.claudePaneTold === true,
    aiProvider: o.aiProvider === 'claude' || o.aiProvider === 'antigravity' ? o.aiProvider : null,
    // Off only for a saved false.
    checkForUpdates: o.checkForUpdates !== false,
    updateAskedAt: typeof o.updateAskedAt === 'number' && Number.isFinite(o.updateAskedAt) && o.updateAskedAt > 0 ? o.updateAskedAt : null,
  };
}

/**
 * A page's settings change, checked: each field of the shape Settings gives it, or the whole change is refused. The
 * project fields are main's, picked through its own dialogs: the page may clear the default project, never set one.
 */
export function checkSettingsPatch(raw: unknown): SettingsPatch {
  if (!isRecord(raw)) throw new Error('A settings change is an object.');
  const out: SettingsPatch = {};
  for (const [k, v] of Object.entries(raw)) {
    switch (k) {
      case 'units':
        if (!isUnits(v)) throw new Error('units: m or ft');
        out.units = v;
        break;
      case 'keymap': {
        if (!Array.isArray(v)) throw new Error('keymap: a list');
        // The length first, so a list far past the bound isn't read entry by entry.
        if (v.length > MAX_OVERRIDES) throw new Error(`keymap: at most ${MAX_OVERRIDES} entries`);
        const list = v.map(overrideOf);
        if (list.some((x) => x === null)) throw new Error('keymap: an entry of the wrong shape, or a chord its row does not take');
        out.keymap = lastPerRow(list as KeyOverride[]);
        break;
      }
      case 'emulate3Button':
        if (typeof v !== 'boolean') throw new Error('emulate3Button: true or false');
        out.emulate3Button = v;
        break;
      case 'grid': {
        if (!isRecord(v) || Object.keys(v).some((g) => g !== 'sizeFt' && g !== 'snapFt') || !('sizeFt' in v) || !('snapFt' in v)) {
          throw new Error('grid: sizeFt and snapFt');
        }
        const size = v.sizeFt === null ? null : gridLength(v.sizeFt, GRID_LIMITS_FT.grid);
        const snap = v.snapFt === null ? null : gridLength(v.snapFt, GRID_LIMITS_FT.snap);
        if ((v.sizeFt !== null && size === null) || (v.snapFt !== null && snap === null)) throw new Error('grid: a length within the limits, or null');
        out.grid = { sizeFt: size, snapFt: snap };
        break;
      }
      case 'recentCount':
        if (!isRecentCount(v)) throw new Error('recentCount: a whole number from 1 to 20');
        out.recentCount = v;
        break;
      case 'aiProvider':
        if (v !== null && v !== 'claude' && v !== 'antigravity') throw new Error('aiProvider: claude, antigravity, or null');
        out.aiProvider = v;
        break;
      case 'view':
        if (!isDisplayState(v)) throw new Error('view: { shading: solid, wireframe, game or form, xray: true or false, faceOrientation: true or false }');
        out.view = { shading: v.shading, xray: v.xray, faceOrientation: v.faceOrientation };
        break;
      case 'zoomToMouse':
        if (typeof v !== 'boolean') throw new Error('zoomToMouse: true or false');
        out.zoomToMouse = v;
        break;
      case 'iconParts':
        if (v !== 'drydock' && v !== 'game') throw new Error('iconParts: drydock or game');
        out.iconParts = v;
        break;
      case 'eyeHeightFt':
        if (!isEyeHeight(v)) throw new Error(`eyeHeightFt: a length from ${EYE_LIMITS_FT[0]} to ${EYE_LIMITS_FT[1]} ft`);
        out.eyeHeightFt = v;
        break;
      case 'eyeHeightFrom':
        if (!isEyeFrom(v)) throw new Error('eyeHeightFrom: a file name or null');
        out.eyeHeightFrom = v;
        break;
      case 'effectsPlay':
        if (typeof v !== 'boolean') throw new Error('effectsPlay: true or false');
        out.effectsPlay = v;
        break;
      case 'gameParts':
        if (typeof v !== 'boolean') throw new Error('gameParts: true or false');
        out.gameParts = v;
        break;
      case 'newRoomWalls':
        if (!isRoomWalls(v)) throw new Error('newRoomWalls: plain or none');
        out.newRoomWalls = v;
        break;
      case 'previewBody':
        if (!isPreviewBody(v)) throw new Error('previewBody: default or mine');
        out.previewBody = v;
        break;
      case 'previewKeys':
        if (!isKeySet(v)) throw new Error('previewKeys: classic or modern');
        out.previewKeys = v;
        break;
      case 'previewViews':
        if (!isViews(v)) throw new Error('previewViews: five numbers within their limits');
        out.previewViews = v;
        break;
      case 'previewHudStrength':
        if (!isHudStrength(v)) throw new Error('previewHudStrength: a whole number from 0 to 10');
        out.previewHudStrength = v;
        break;
      case 'previewPlanets':
        if (!isPlanetChoice(v)) throw new Error('previewPlanets: auto, full, medium or simple');
        out.previewPlanets = v;
        break;
      case 'previewClouds':
        if (!isCloudChoice(v)) throw new Error('previewClouds: old or new');
        out.previewClouds = v;
        break;
      case 'hallwayEnds':
        if (!isHallwayEnds(v)) throw new Error('hallwayEnds: open or walled');
        out.hallwayEnds = v;
        break;
      case 'newRoomPictures':
        if (!isRoomPictures(v)) throw new Error('newRoomPictures: own, walls or plain');
        out.newRoomPictures = v;
        break;
      case 'newShapeLook':
        if (!isShapeLook(v)) throw new Error('newShapeLook: plain or texture');
        out.newShapeLook = v;
        break;
      case 'newRoomLight':
        if (!isRoomLight(v)) throw new Error('newRoomLight: Bright, Dim or Dark');
        out.newRoomLight = v;
        break;
      case 'resizeWalked':
        if (v !== 'leave' && v !== 'remake') throw new Error('resizeWalked: leave or remake');
        out.resizeWalked = v;
        break;
      case 'floorCutFt':
        if (!isFloorCut(v)) throw new Error(`floorCutFt: a length from ${FLOOR_CUT_LIMITS_FT[0]} to ${FLOOR_CUT_LIMITS_FT[1]} ft`);
        out.floorCutFt = v;
        break;
      case 'guidePanel':
        if (typeof v !== 'boolean') throw new Error('guidePanel: true or false');
        out.guidePanel = v;
        break;
      case 'playStart':
        if (!isRecord(v)) throw new Error('playStart: an object');
        out.playStart = playStartOf(v);
        break;
      case 'layout':
        if (!isRecord(v)) throw new Error('layout: an object');
        out.layout = layoutOf(v);
        break;
      case 'checkForUpdates':
        if (typeof v !== 'boolean') throw new Error('checkForUpdates: true or false');
        out.checkForUpdates = v;
        break;
      case 'defaultProject':
        if (v !== null) throw new Error('defaultProject: only null (main sets it through its dialog)');
        out.defaultProject = null;
        break;
      default:
        throw new Error(`${k}: not a setting the page can change`);
    }
  }
  return out;
}

/** The parts of node:fs the store uses; tests pass their own to make a read or a save fail. */
export type SettingsFs = Pick<typeof nodeFs, 'readFileSync' | 'mkdirSync' | 'copyFileSync'> & AtomicSyncFs;

type Loaded =
  | { state: 'ok' | 'missing'; settings: Settings; modOverlays: boolean; hasModOverlays: boolean }
  | { state: 'broken'; settings: Settings; modOverlays: boolean; hasModOverlays: boolean }
  | { state: 'unreadable'; settings: Settings; error: unknown; modOverlays: boolean; hasModOverlays: boolean };

/**
 * Reads and writes the settings file. A missing file reads as the defaults. A file that exists but can't be read or
 * parsed also reads as the defaults, but it is never written over without a trace: one that can't be parsed is copied
 * to settings.json.bad before the next update writes a good file (and `badCopy` says where), and when reading fails
 * for any other reason (a lock held by antivirus or a sync tool, for example) update throws and leaves the file alone.
 * A save goes through a temporary file renamed over settings.json; one that fails throws and leaves the old file.
 */
export class SettingsStore {
  private readonly file: string;
  private copied: string | null = null;

  constructor(
    private readonly dir: string,
    private readonly fs: SettingsFs = nodeFs,
  ) {
    this.file = join(dir, 'settings.json');
  }

  /**
   * Where the last update put a copy of a settings file that couldn't be parsed, or null if it hasn't had to. The app
   * can tell the user: "Your settings file couldn't be read; the old copy is in settings.json.bad."
   */
  get badCopy(): string | null {
    return this.copied;
  }

  private load(): Loaded {
    let text: string;
    try {
      text = this.fs.readFileSync(this.file, 'utf8');
    } catch (error) {
      const missing = (error as NodeJS.ErrnoException | null)?.code === 'ENOENT';
      return missing
        ? { state: 'missing', settings: fromJson(null), modOverlays: true, hasModOverlays: false }
        : { state: 'unreadable', settings: fromJson(null), error, modOverlays: true, hasModOverlays: false };
    }
    // Some editors save UTF-8 with a byte order mark, which JSON.parse refuses.
    if (text.charCodeAt(0) === 0xfeff) text = text.slice(1);
    try {
      const parsed: unknown = JSON.parse(text);
      const raw = isRecord(parsed) ? parsed : {};
      const hasModOverlays = typeof raw.modOverlays === 'boolean';
      const modOverlays = hasModOverlays ? (raw.modOverlays as boolean) : true;
      return { state: 'ok', settings: fromJson(parsed), modOverlays, hasModOverlays };
    } catch {
      return { state: 'broken', settings: fromJson(null), modOverlays: true, hasModOverlays: false };
    }
  }

  read(): Settings {
    return this.load().settings;
  }

  /** Whether editor mod overlays show (View › Show Mod Overlays), defaulting to true. */
  readModOverlays(): boolean {
    return this.load().modOverlays;
  }

  /** Persists View › Show Mod Overlays in settings.json without altering Settings' public shape. */
  updateModOverlays(on: boolean): boolean {
    const now = this.load();
    if (now.state === 'unreadable') {
      const why = now.error instanceof Error ? now.error.message : String(now.error);
      throw new Error(`The settings file couldn't be read, so the change wasn't saved: ${why}`);
    }
    if (now.state === 'broken') {
      const bad = `${this.file}.bad`;
      this.fs.copyFileSync(this.file, bad);
      this.copied = bad;
    }
    const next = { ...now.settings, modOverlays: on === true };
    this.fs.mkdirSync(this.dir, { recursive: true });
    writeFileAtomicSync(this.file, Buffer.from(`${JSON.stringify(next, null, 2)}\n`), this.fs);
    return on === true;
  }

  /** Changes the fields `patch` names, keeps the rest, saves, and returns what was saved. */
  update(patch: Partial<Settings>): Settings {
    const now = this.load();
    if (now.state === 'unreadable') {
      const why = now.error instanceof Error ? now.error.message : String(now.error);
      throw new Error(`The settings file couldn't be read, so the change wasn't saved: ${why}`);
    }
    if (now.state === 'broken') {
      const bad = `${this.file}.bad`;
      this.fs.copyFileSync(this.file, bad);
      this.copied = bad;
    }
    const next = fromJson({ ...now.settings, ...patch });
    const persisted = now.hasModOverlays ? { ...next, modOverlays: now.modOverlays } : next;
    this.fs.mkdirSync(this.dir, { recursive: true });
    // Through a temporary file and a rename, so a failed save leaves the old file whole.
    writeFileAtomicSync(this.file, Buffer.from(`${JSON.stringify(persisted, null, 2)}\n`), this.fs);
    return next;
  }
}
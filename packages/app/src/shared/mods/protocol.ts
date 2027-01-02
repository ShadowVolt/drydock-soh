// SPDX-License-Identifier: MIT
// What goes between the main process, the page and a mod's worker: the mods there are, the displays they show, and what they draw (API 1.3). Types only.
//
// **A mod's life in Preview.** One worker a mod (worker/mod-worker.ts), started by the page when a tagged face asks for one of its displays (or when a mod has
// `ship_draw` / audio / effects), ended with the run. The page sends 'start' first. Then 'open' for each display, 'feed' with the ship ten times a second at the most,
// 'hull' once for a mod with `shape` in its uses, 'close' for a display that goes. 'draw' comes when a display or ship_draw is due by its pace, at the most once a
// picture and only after the answer to the one before.
import type { Vec3 } from '@drydock-soh/core/api';
import type { DisplayKind, PreviewModShip, TaggedFace } from '@drydock-soh/core-rs';

export type ModKind = 'mod' | 'assets';
export type ModPackType = 'voice' | 'klaxon' | 'models' | 'displays' | 'npc';

/** Canonical system marker keys (`#osm1-x-sys-<key>`), matching OSM_SYSTEM_*. */
export const SYSTEM_MARKER_KEYS = [
  'power',
  'shields',
  'capacitor',
  'maneuver',
  'sensors',
  'life_support',
  'fuel',
  'hold',
  'ftl',
] as const;
export type SystemMarkerKey = (typeof SYSTEM_MARKER_KEYS)[number];

export const MOD_CATEGORIES = ['displays', 'motion', 'lights', 'models', 'audio', 'effects', 'utility'] as const;
export type ModCategory = (typeof MOD_CATEGORIES)[number];

export const MOD_ICON_KEYS = [
  'display',
  'hologram',
  'motion',
  'light',
  'model',
  'audio',
  'particle',
  'flame',
  'trigger',
  'marker',
  'zone',
  'wrench',
] as const;
export type ModIconKey = (typeof MOD_ICON_KEYS)[number];

export const MOD_PLACEMENTS = ['wall', 'floor', 'surface', 'point'] as const;
export type ModPlacement = (typeof MOD_PLACEMENTS)[number];

export const MOD_ATTACH_FILTERS = ['any', 'flat-quad', 'level-quad'] as const;
export type ModAttachFilter = (typeof MOD_ATTACH_FILTERS)[number];

export const MOD_FALLBACKS = ['panel', 'hologram', 'box', 'fixture', 'model-bounds'] as const;
export type ModFallback = (typeof MOD_FALLBACKS)[number];

export const MOD_GIZMO_KINDS = ['panel', 'hologram', 'motion', 'light', 'model', 'sphere', 'cone', 'pin', 'box'] as const;
export type ModGizmoKind = (typeof MOD_GIZMO_KINDS)[number];

export const MOD_TAG_FAMILIES = ['display', 'anim', 'light', 'model', 'custom'] as const;
export type ModTagFamily = (typeof MOD_TAG_FAMILIES)[number];

export const MOD_PARAM_TYPES = ['choice', 'number', 'range', 'color', 'toggle', 'axis', 'trigger', 'text', 'pack-ref'] as const;
export type ModParamType = (typeof MOD_PARAM_TYPES)[number];

export const MOD_AXIS_VALUES = ['x', 'y', 'z'] as const;
export type ModAxisValue = (typeof MOD_AXIS_VALUES)[number];

export const MOD_TRIGGER_VALUES = ['always', 'pwr', 'ftl', 'alert', 'gear', 'seat', 'dmg'] as const;
export type ModTriggerValue = (typeof MOD_TRIGGER_VALUES)[number];

export const MOD_MOTION_KINDS = ['none', 'spin', 'slide', 'hinge', 'bob', 'pulse'] as const;
export type ModMotionKind = (typeof MOD_MOTION_KINDS)[number];

export const MOD_LIGHT_BEHAVIORS = ['on', 'pulse', 'flicker', 'alert', 'pwr', 'ftl', 'dmg'] as const;
export type ModLightBehavior = (typeof MOD_LIGHT_BEHAVIORS)[number];

export const DISPLAY_WIDGET_TYPES = ['rect', 'label', 'bar', 'alert_banner', 'system_list', 'shield_ring', 'image'] as const;
export type DisplayWidgetType = (typeof DISPLAY_WIDGET_TYPES)[number];

export const DISPLAY_COLOR_REF_NAMES = ['bg', 'primary', 'accent', 'warn', 'crit', 'text'] as const;
export type DisplayColorRefName = (typeof DISPLAY_COLOR_REF_NAMES)[number];

export const DISPLAY_BAR_METRICS = ['hull', 'shield', 'fuel', 'capacitor', 'power', 'ftl', 'worst_system'] as const;
export type DisplayBarMetric = (typeof DISPLAY_BAR_METRICS)[number];

export const DISPLAY_IMAGE_FITS = ['contain', 'cover', 'stretch'] as const;
export type DisplayImageFit = (typeof DISPLAY_IMAGE_FITS)[number];

export const DISPLAY_TELEMETRY_PLACEHOLDERS = [
  '{hull_pct}',
  '{shield_pct}',
  '{alert}',
  '{ftl}',
  '{power}',
  '{fuel}',
  '{capacitor}',
] as const;

/** Typed IPC channels shared between main, preload, and renderer for Mod Manager, Dev Folders, Pack Builders, and DRMODPK\x1a bundling. */
export const MODS_CHANNELS = Object.freeze({
  status: 'mods:status',
  catalog: 'mods:catalog',
  install: 'mods:install',
  installCatalogEntry: 'mods:install-catalog-entry',
  remove: 'mods:remove',
  setEnabled: 'mods:set-enabled',
  setOption: 'mods:set-option',
  setServers: 'mods:set-servers',
  launch: 'mods:launch',
  inspectSoh: 'mods:inspect-soh',
  installSohPacks: 'mods:install-soh-packs',
  openLog: 'mods:open-log',
  open: 'mods:open',
  installHook: 'mods:install-hook',
  pickClient: 'mods:pick-client',
  catalogFeatures: 'mods:catalog-features',
  listDevFolders: 'mods:list-dev-folders',
  addDevFolder: 'mods:add-dev-folder',
  removeDevFolder: 'mods:remove-dev-folder',
  validateDevFolders: 'mods:validate-dev-folders',
  packBuilderOpen: 'mods:pack-builder-open',
  packBuilderSaveFolder: 'mods:pack-builder-save-folder',
  packBuilderExportZip: 'mods:pack-builder-export-zip',
  packBuilderInstallLocal: 'mods:pack-builder-install-local',
  bundledPacksList: 'mods:bundled-packs-list',
  bundledPacksSet: 'mods:bundled-packs-set',
  pickOptionFolder: 'mods:pick-option-folder',
  stageOptionFolder: 'mods:stage-option-folder',
  readStagedMusic: 'mods:read-staged-music',
  setDisplayOwner: 'mods:set-display-owner',
  setHideUnnamedSystems: 'mods:set-hide-unnamed-systems',
  setUseXwayland: 'mods:set-use-xwayland',
} as const);

/** IPC channels shared between main, preload, and renderer for persistent per-mod storage. */
export const MOD_STORAGE_CHANNELS = Object.freeze({
  load: 'mods:storage-load',
  flush: 'mods:storage-flush',
} as const);

export type ModGizmoDef =
  | { readonly kind: 'panel' }
  | { readonly kind: 'hologram' }
  | { readonly kind: 'motion' }
  | { readonly kind: 'light' }
  | { readonly kind: 'model' }
  | { readonly kind: 'sphere'; readonly color?: string; readonly range_param?: string }
  | { readonly kind: 'cone'; readonly color?: string; readonly range_param?: string; readonly angle_deg?: number }
  | { readonly kind: 'pin'; readonly color?: string }
  | { readonly kind: 'box'; readonly color?: string; readonly size_param?: string };

export interface ModTagSpec {
  readonly family: ModTagFamily;
  readonly prefix: string;
  readonly format: string;
}

export interface ModParamBase {
  readonly id: string;
  readonly name: string;
  readonly description?: string;
}

export interface ModChoiceParamDef extends ModParamBase {
  readonly type: 'choice';
  readonly choices: readonly { readonly value: string; readonly name: string }[];
  readonly default: string;
}

export interface ModNumericParamDef extends ModParamBase {
  readonly type: 'number' | 'range';
  readonly min: number;
  readonly max: number;
  readonly step: number;
  readonly default: number;
  readonly unit?: string;
  readonly scale?: number;
}

export interface ModColorParamDef extends ModParamBase {
  readonly type: 'color';
  readonly default: string;
}

export interface ModToggleParamDef extends ModParamBase {
  readonly type: 'toggle';
  readonly default: boolean;
  readonly on_token?: string;
}

export interface ModAxisParamDef extends ModParamBase {
  readonly type: 'axis';
  readonly default: ModAxisValue;
}

export interface ModTriggerParamDef extends ModParamBase {
  readonly type: 'trigger';
  readonly default: ModTriggerValue;
}

export interface ModTextParamDef extends ModParamBase {
  readonly type: 'text';
  readonly default: string;
  readonly max_length?: number;
}

export interface ModPackRefParamDef extends ModParamBase {
  readonly type: 'pack-ref';
  readonly pack_type: ModPackType;
  readonly default?: string;
}

export type ModParamDef =
  | ModChoiceParamDef
  | ModNumericParamDef
  | ModColorParamDef
  | ModToggleParamDef
  | ModAxisParamDef
  | ModTriggerParamDef
  | ModTextParamDef
  | ModPackRefParamDef;

export interface ModObjectDef {
  readonly id: string;
  readonly name: string;
  readonly description: string;
  readonly category: ModCategory;
  readonly icon: ModIconKey;
  readonly placement: ModPlacement;
  readonly attach_filter?: ModAttachFilter;
  readonly default_size_ft?: readonly [number, number, number];
  readonly fallback: ModFallback;
  /** Optional API 1.3: hides authoring marker box at runtime outside kMaxAnimatedPerShip. */
  readonly runtime_hidden?: boolean;
  readonly gizmo: ModGizmoDef;
  readonly tag: ModTagSpec;
  readonly params: readonly ModParamDef[];
}

export interface ModBehaviorDef {
  readonly id: string;
  readonly name: string;
  readonly description: string;
  readonly category: ModCategory;
  readonly icon: ModIconKey;
  readonly placement?: ModPlacement;
  readonly attach_filter?: ModAttachFilter;
  readonly default_size_ft?: readonly [number, number, number];
  readonly fallback?: ModFallback;
  readonly gizmo: ModGizmoDef;
  readonly tag: ModTagSpec;
  readonly params: readonly ModParamDef[];
}

/* ---- Data-only Display Pack (displays.json) types ---- */

export interface DisplayPaletteColors {
  readonly bg: string;
  readonly primary: string;
  readonly accent: string;
  readonly warn: string;
  readonly crit: string;
  readonly text: string;
}

export interface DisplayLookDef extends DisplayPaletteColors {
  readonly id: number;
  readonly name: string;
  readonly h?: DisplayPaletteColors;
}

export interface DisplayProjectionDef {
  readonly height_ft?: number;
  readonly spin_dps?: number;
  readonly opacity?: number;
  readonly tilt_deg?: number;
}

export interface DisplayWidgetBase {
  readonly type: DisplayWidgetType;
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
}

export interface DisplayRectWidget extends DisplayWidgetBase {
  readonly type: 'rect';
  readonly fill?: string;
  readonly border?: string;
  readonly radius?: number;
}

export interface DisplayLabelWidget extends DisplayWidgetBase {
  readonly type: 'label';
  readonly text: string;
  readonly color?: string;
  readonly size?: number;
  readonly align?: 'left' | 'center' | 'right';
  readonly bold?: boolean;
}

export interface DisplayBarWidget extends DisplayWidgetBase {
  readonly type: 'bar';
  readonly metric: DisplayBarMetric;
  readonly label?: string;
  readonly orientation?: 'horizontal' | 'vertical';
  readonly color?: string;
}

export interface DisplayAlertBannerWidget extends DisplayWidgetBase {
  readonly type: 'alert_banner';
  readonly text_green?: string;
  readonly text_yellow?: string;
  readonly text_red?: string;
}

export interface DisplaySystemListWidget extends DisplayWidgetBase {
  readonly type: 'system_list';
  readonly max_rows?: number;
  readonly compact?: boolean;
}

export interface DisplayShieldRingWidget extends DisplayWidgetBase {
  readonly type: 'shield_ring';
  readonly show_labels?: boolean;
  readonly color?: string;
}

export interface DisplayImageWidget extends DisplayWidgetBase {
  readonly type: 'image';
  readonly file: string;
  readonly opacity?: number;
  readonly fit?: DisplayImageFit;
}

export type DisplayWidgetDef =
  | DisplayRectWidget
  | DisplayLabelWidget
  | DisplayBarWidget
  | DisplayAlertBannerWidget
  | DisplaySystemListWidget
  | DisplayShieldRingWidget
  | DisplayImageWidget;

export interface DisplayDef {
  readonly kind: string;
  readonly name: string;
  readonly hologram: boolean;
  readonly background: string;
  readonly looks: readonly DisplayLookDef[];
  readonly widgets: readonly DisplayWidgetDef[];
  readonly projection?: DisplayProjectionDef;
}

export interface DisplayPackDef {
  readonly displays: readonly DisplayDef[];
}

/* ---- 3D Model Rig Pack (models.json) types ---- */

export interface ModelNodeMotionDef {
  readonly kind: ModMotionKind;
  readonly axis?: ModAxisValue;
  readonly speed?: number;
  readonly range?: number;
  readonly trigger?: ModTriggerValue;
}

export interface ModelNodeLightDef {
  readonly color: string;
  readonly range_ft: number;
  readonly behavior?: ModLightBehavior;
  readonly cone_deg?: number;
}

export interface ModelNodeDef {
  readonly name: string;
  readonly parent?: string;
  readonly mesh?: string;
  readonly texture?: string;
  readonly emissive?: number;
  readonly double_sided?: boolean;
  readonly offset?: readonly [number, number, number];
  readonly pivot?: 'c' | 'lo' | 'hi';
  readonly motion?: ModelNodeMotionDef;
  readonly light?: ModelNodeLightDef;
}

export interface ModelRigClipObj {
  readonly name: string;
  readonly trigger?: ModTriggerValue;
  readonly speed?: number;
  readonly loop?: boolean;
}

export type ModelRigClipDef = string | ModelRigClipObj;

export interface ModelRigDef {
  readonly id: string;
  readonly name?: string;
  readonly clips?: readonly ModelRigClipDef[];
  readonly nodes: readonly ModelNodeDef[];
}

export interface ModelPackDef {
  readonly rigs: readonly ModelRigDef[];
}

export interface ModelRigSummary {
  readonly packId: string;
  readonly rigId: string;
  readonly name: string;
  readonly nodeCount: number;
  readonly triangleCount: number;
  readonly boundsMin: readonly [number, number, number];
  readonly boundsMax: readonly [number, number, number];
  readonly rig: ModelRigDef;
}

/* ---- Editor ModFeatureRegistry catalog payload ---- */

export type ModFeatureSource = 'installed' | 'kit' | 'dev';

export interface ModFeatureModEntry {
  readonly id: string;
  readonly name: string;
  readonly version: string;
  readonly signed: boolean;
  readonly source: ModFeatureSource;
  readonly displays: readonly DisplayKind[];
  readonly objects: readonly ModObjectDef[];
  readonly behaviors: readonly ModBehaviorDef[];
}

export interface ModFeatureDisplayPackEntry {
  readonly id: string;
  readonly name: string;
  readonly version: string;
  readonly signed: boolean;
  readonly source: ModFeatureSource;
  readonly pack: DisplayPackDef;
  readonly images?: Readonly<Record<string, Uint8Array>>;
}

export interface ModFeatureModelPackEntry {
  readonly id: string;
  readonly name: string;
  readonly version: string;
  readonly signed: boolean;
  readonly source: ModFeatureSource;
  readonly pack: ModelPackDef;
  readonly rigSummaries: readonly ModelRigSummary[];
  readonly meshes?: Readonly<Record<string, Uint8Array>>;
  readonly textures?: Readonly<Record<string, Uint8Array>>;
  readonly clips?: Readonly<Record<string, Uint8Array>>;
}

export interface ModFeatureAudioPackEntry {
  readonly id: string;
  readonly name: string;
  readonly version: string;
  readonly signed: boolean;
  readonly source: ModFeatureSource;
  readonly packType: 'voice' | 'klaxon';
}

export interface ModFeatureNpcPackEntry {
  readonly id: string;
  readonly name: string;
  readonly version: string;
  readonly signed: boolean;
  readonly source: ModFeatureSource;
}

/** Returned by `MODS_CHANNELS.catalogFeatures` to populate ModFeatureRegistry in the renderer. */
export interface ModFeatureCatalog {
  readonly mods: readonly ModFeatureModEntry[];
  readonly displayPacks: readonly ModFeatureDisplayPackEntry[];
  readonly modelPacks: readonly ModFeatureModelPackEntry[];
  readonly voicePacks: readonly ModFeatureAudioPackEntry[];
  readonly klaxonPacks: readonly ModFeatureAudioPackEntry[];
  readonly npcPacks?: readonly ModFeatureNpcPackEntry[];
}

/** mod.json (api/manifest.md of the mods' repository), as far as Preview goes by it. */
export interface ModManifest {
  readonly id: string;
  readonly name: string;
  readonly description: string;
  readonly version: string;
  readonly api: readonly [major: number, minor: number];
  /** Optional API 1.1: defaults to 'mod' when omitted. */
  readonly kind?: ModKind;
  /** Optional API 1.3: defaults to true; false makes the mod opt-in via mods.json `on[]`. */
  readonly default_enabled?: boolean;
  /** Optional API 1.1: asset pack subtype when kind is 'assets'. */
  readonly pack_type?: ModPackType;
  /** Optional API 1.2: short non-hyphenated tag identifier (<=15 chars after leading letter, recommended <=4) for #osm1-<tag_id>-<kind> routing. */
  readonly tag_id?: string;
  readonly displays: readonly DisplayKind[];
  readonly uses: readonly ModUse[];
  /** The Windows DLL filename, or null for asset packs. Preview never reads it except for its sha256. */
  readonly native: string | null;
  /** Optional API 1.1: Linux x86_64 .so filename, or null. */
  readonly native_linux?: string | null;
  readonly preview: string | null;
  /** Optional portable WebAssembly binary filename, or null. Takes precedence over `preview` when set. */
  readonly wasm?: string | null;
  readonly options: readonly ModOption[];
  /** Optional API 1.1 / Wave 2: declarative placeable objects on kind="mod". */
  readonly objects?: readonly ModObjectDef[];
  /** Optional API 1.1 / Wave 2: declarative attachable behaviors on kind="mod". */
  readonly behaviors?: readonly ModBehaviorDef[];
  /** Preview runs a mod without them. */
  readonly mixins: readonly unknown[];
  readonly files: Readonly<Record<string, string>>;
}
export type ModUse =
  | 'ship'
  | 'shape'
  | 'contacts'
  | 'events'
  | 'panels'
  | 'holograms'
  | 'mixins'
  | 'audio'
  | 'effects'
  | 'lights'
  | 'parts'
  | 'packs'
  | 'view'
  | 'starmap'
  | 'combat'
  | 'music'
  | 'files'
  | 'actors'
  | 'world'
  | 'ui'
  | 'storage';

export interface ModChoiceOption {
  readonly id: string;
  readonly name: string;
  readonly type?: 'choice';
  readonly description?: string;
  readonly default: string;
  readonly choices: readonly { readonly value: string; readonly name: string }[];
}

export interface ModFolderOption {
  readonly id: string;
  readonly name: string;
  readonly type: 'folder';
  readonly description?: string;
}

export interface ModPackRefOption {
  readonly id: string;
  readonly name: string;
  readonly type: 'pack-ref';
  readonly pack_type: ModPackType;
  readonly default?: string;
  readonly description?: string;
}

export type ModOption = ModChoiceOption | ModFolderOption | ModPackRefOption;

/** Pre-staged sandboxed folder contents returned to Preview without exposing the OS root path. */
export interface StagedFolderData {
  readonly names: readonly string[];
  readonly files: Readonly<Record<string, Uint8Array>>;
  readonly truncated: boolean;
}

/** A mod or signed asset pack as the main process gives it to a page (main/mods.ts). */
export interface ModPack {
  readonly manifest: ModManifest;
  readonly signed: boolean;
  /** Optional API 1.2: label of the trusted P-256 key that verified mod.sig. */
  readonly signer?: string;
  /** Of the WebAssembly file `manifest.wasm ?? manifest.preview`; empty for asset packs. */
  readonly bytes: Uint8Array;
  /** Optional API 1.1: read-only .wav/.ogg/.json assets from the mod's own folder (never listed by osm_pack_list). */
  readonly ownFiles?: Readonly<Record<string, Uint8Array>>;
  /** Optional saved option overrides from the Mod Manager (validated against manifest.options before use; folder options never contain OS paths). */
  readonly options?: Readonly<Record<string, string>>;
}
/** What was found, and what was left out: `why` is for the log. */
export interface ModsFound {
  readonly mods: readonly ModPack[];
  readonly left: readonly { readonly folder: string; readonly why: string }[];
  /** Optional API 1.1: validated asset packs (`kind: "assets"`) available to mods with `uses: ["packs"]`. */
  readonly assetPacks?: readonly ModAssetPackData[];
  /** Optional API 1.2: default owner mod IDs for unqualified #osd1-/#osd2- display kinds. */
  readonly displayOwners?: Readonly<Record<string, string>>;
  /** Optional API 1.2: host privacy toggle to scrub unnamed/auto-generated system names. */
  readonly hideUnnamedSystems?: boolean;
}

/** A display that is open. */
export interface ShownDisplay {
  /** The page's number of it, from 1; the mod gets it as its handle. Never given again in a run. */
  readonly id: number;
  readonly face: TaggedFace;
  /** The kind's, by mod.json. Its panel picture is never laid on the face. */
  readonly hologram: boolean;
  /** The panel picture's size in pixels: panelSize of the sides as the display's own frame has them (frames.ts displaySides). */
  readonly pxW: number;
  readonly pxH: number;
}

/** Colors are 0xRRGGBBAA. The API's drawing calls, in their order. */
export type Step =
  | { readonly kind: 'rect'; readonly x: number; readonly y: number; readonly w: number; readonly h: number; readonly radius: number; readonly rgba: number }
  | { readonly kind: 'line'; readonly x1: number; readonly y1: number; readonly x2: number; readonly y2: number; readonly width: number; readonly rgba: number }
  /** `xy`: pairs. */
  | { readonly kind: 'shape'; readonly xy: Float32Array; readonly rgba: number }
  /** `align`: 0 left, 1 middle, 2 right, and 4 more for bold. */
  | { readonly kind: 'text'; readonly x: number; readonly y: number; readonly size: number; readonly align: number; readonly rgba: number; readonly text: string }
  /** `rgba`: a byte each, the top row first. */
  | { readonly kind: 'pixels'; readonly w: number; readonly h: number; readonly px: Uint8Array };
export interface Steps {
  readonly ground: number;
  readonly steps: readonly Step[];
}

/** `xyz`: threes, in feet, in the display's own frame: the face's, or for `face.level` the place of it with the ship's axes. */
export type Piece =
  /** Each two points are one line. */
  | { readonly kind: 'lines'; readonly xyz: Float32Array; readonly widthPx: number; readonly rgba: number }
  | { readonly kind: 'points'; readonly xyz: Float32Array; readonly sizePx: number; readonly rgba: number }
  | { readonly kind: 'mesh'; readonly xyz: Float32Array; readonly triangles: Uint32Array; readonly rgba: number; readonly vertexColors?: Uint8Array }
  | { readonly kind: 'text'; readonly at: readonly [number, number, number]; readonly sizeFt: number; readonly align: number; readonly rgba: number; readonly text: string }
  /** The display's own panel picture, the newest, on a rectangle: its lower left corner, and its lower and its left edge as they lie. With one in the scene the picture isn't on the face. */
  | { readonly kind: 'panel'; readonly corner: Vec3; readonly right: Vec3; readonly up: Vec3 };
export interface Scene {
  /** Drawn in this order, a later one over an earlier one wherever they meet in the picture; the ship's own depth hides them. Whole holograms go from back to front (api/osm.h, "What lies over what"). */
  readonly pieces: readonly Piece[];
}

/* ---- API 1.1 effect / audio / light / particle / mesh types ---- */

export type ModAudioChannel = 0 | 1 | 2 | 3 | 4; // OSM_AUDIO_VOICE, OSM_AUDIO_KLAXON, OSM_AUDIO_SFX, OSM_AUDIO_AMBIENT, OSM_AUDIO_CHATTER

export type ModAudioCmd =
  | { readonly op: 'load'; readonly handle: number; readonly packId: string; readonly file: string; readonly channel: ModAudioChannel; readonly bytes: Uint8Array }
  | { readonly op: 'play'; readonly voice: number; readonly handle: number; readonly ship: number; readonly at: Vec3 | null; readonly gain: number; readonly pitch: number; readonly loop: boolean }
  | { readonly op: 'stop'; readonly voice: number }
  | { readonly op: 'set'; readonly voice: number; readonly gain: number; readonly pitch: number }
  | { readonly op: 'free'; readonly handle: number }
  | { readonly op: 'muteAlert'; readonly ship: number; readonly mask: number };

export interface ModLight {
  readonly slot: number;
  readonly at: Vec3;
  readonly dir: Vec3;
  readonly rgb: Vec3;
  readonly rangeFt: number;
  readonly cosInner: number;
  readonly cosOuter: number;
  readonly aboardOnly: boolean;
}

export interface ModParticle {
  readonly at: Vec3;
  readonly vel: Vec3;
  readonly sizeStart: number;
  readonly sizeEnd: number;
  readonly rgbaStart: number;
  readonly rgbaEnd: number;
  readonly lifetime: number;
  readonly drag: number;
  readonly gravity: number;
  readonly style: 0 | 1 | 2 | 3; // OSM_PARTICLE_SPARK..FLASH
}

export type ModMeshCmd =
  | { readonly op: 'hide'; readonly partId: number; readonly hidden: boolean }
  | {
      readonly op: 'create';
      readonly mesh: number;
      readonly positions: Float32Array;
      readonly normals: Float32Array | null;
      readonly uvs: Float32Array | null;
      readonly indices: Uint32Array;
      readonly textureRgba: Uint8Array | null;
      readonly textureW: number;
      readonly textureH: number;
      readonly emissive: number;
      readonly doubleSided: boolean;
    }
  | { readonly op: 'free'; readonly mesh: number }
  | { readonly op: 'draw'; readonly mesh: number; readonly mat4: Float32Array; readonly tintRgba: number; readonly emissive: number };

export interface ModRoomLightScale {
  readonly roomName: string; // empty string applies to all rooms
  readonly rgb: Vec3;
}

export interface ModEffects {
  readonly audio?: readonly ModAudioCmd[];
  readonly lights?: readonly ModLight[];
  readonly clearLights?: readonly number[];
  readonly roomLightScales?: readonly ModRoomLightScale[];
  readonly particles?: readonly ModParticle[];
  readonly shipScene?: Scene | null;
  readonly meshes?: readonly ModMeshCmd[];
  readonly shipPace?: number;
}

/** Read-only asset pack entry exposed to mods with `uses: ["packs"]`. */
export interface ModAssetPackData {
  readonly id: string;
  readonly packType: ModPackType;
  readonly files: Readonly<Record<string, Uint8Array>>;
}

/** Tagged part metadata passed from core-rs to worker for `osm_parts_tagged`. */
export interface ModTaggedPartInfo {
  readonly part: number;
  readonly partType: number;
  readonly isRoom: boolean;
  readonly min: Vec3;
  readonly max: Vec3;
  readonly group: string;
}

/** What a mod drew since the 'draw' before: only the displays that it drew anew. */
export interface ModPictures {
  readonly panels: readonly { readonly id: number; readonly steps: Steps }[];
  readonly scenes: readonly { readonly id: number; readonly scene: Scene }[];
  /** The displays whose pace has changed: draws in a second, 1 to MOST_PACE; PACE from the start. */
  readonly paces: readonly { readonly id: number; readonly pace: number }[];
  /** Lines of osm_log, and of calls that were left out. */
  readonly log: readonly string[];
  /** Optional API 1.1 ship-level audio, light, particle, mesh, and scene outputs. */
  readonly effects?: ModEffects;
  /** Optional API 1.3 actor batch, archetype/clip commands, speech bubble, UI prompt/card, and storage deltas. */
  readonly archetypes?: readonly ModArchetypeCmd[];
  readonly clips?: readonly ModClipCmd[];
  readonly actors?: readonly ModActorBatchCmd[];
  readonly bubbles?: readonly ModSpeechBubbleCmd[];
  readonly prompt?: ModUiPromptCmd | null;
  readonly card?: ModDialogueCardCmd | null;
  readonly storageDeltas?: readonly ModStorageDelta[];
}

/* ---- API 1.3 actor, walk snapshot, UI, and storage message types ---- */

export interface ModWalkRoom {
  readonly roomId: number;
  readonly name: string;
  readonly roomType: number;
  readonly access: number;
  readonly gravityType: number;
  readonly gravityUp: Vec3;
  readonly air: number;
  readonly lightState: number;
  readonly sunlit: number;
  readonly bboxMin: Vec3;
  readonly bboxMax: Vec3;
}

export interface ModWalkFloor {
  readonly roomId: number;
  readonly partId: number;
  readonly kind: number;
  readonly normal: Vec3;
  readonly planeD: number;
  readonly min: Vec3;
  readonly max: Vec3;
  readonly vertOffset: number;
  readonly vertCount: number;
}

export interface ModWalkBarrier {
  readonly partId: number;
  readonly tiedPart: number;
  readonly normal: Vec3;
  readonly planeD: number;
  readonly min: Vec3;
  readonly max: Vec3;
  readonly vertOffset: number;
  readonly vertCount: number;
}

export interface ModWalkEdge {
  readonly edgeId: number;
  readonly edgeKind: number;
  readonly fromRoom: number;
  readonly toRoom: number;
  readonly partId: number;
  readonly p0: Vec3;
  readonly p1: Vec3;
  readonly access: number;
  readonly open: number;
  readonly locked: number;
  readonly liftId: number;
  readonly stopIndex: number;
  readonly stopName: string;
  readonly gravityUp: Vec3;
}

export interface ModWalkSpot {
  readonly spotId: number;
  readonly spotKind: number;
  readonly roomId: number;
  readonly partId: number;
  readonly pos: Vec3;
  readonly facing: Vec3;
  readonly posture: number;
  readonly occupied: number;
  readonly gravityUp: Vec3;
  readonly berthType: number;
  readonly flags: number;
}

export interface ModServerActor {
  readonly atomId: number;
  readonly parentKind: number;
  readonly parentHandle: number;
  readonly pos: Vec3;
  readonly yaw: number;
  readonly speed: number;
  readonly npcRole: number;
  readonly stationId: number;
  readonly posture: number;
  readonly speciesKey: string;
  readonly chroma: number;
  readonly flags: number;
}

export interface ModRosterEntry {
  readonly berthId: number;
  readonly occId: number;
  readonly occName: string;
  readonly berthType: number;
  readonly role: number;
  readonly speciesKey: string;
  readonly flags: number;
}

export interface ModWalkRoomGrid {
  readonly roomId: number;
  readonly right: Vec3;
  readonly forward: Vec3;
  readonly up: Vec3;
  readonly originU: number;
  readonly originV: number;
  readonly cellSize: number;
  readonly width: number;
  readonly height: number;
  readonly walkable: readonly number[] | Uint8Array;
  readonly heights: Float32Array;
}

export interface ModWalkSnapshot {
  readonly shipStructure?: number;
  readonly rooms: readonly ModWalkRoom[];
  readonly edges: readonly ModWalkEdge[];
  readonly spots: readonly ModWalkSpot[];
  readonly floors?: readonly ModWalkFloor[];
  readonly floorVerts?: Float32Array;
  readonly barriers?: readonly ModWalkBarrier[];
  readonly barrierVerts?: Float32Array;
  readonly roomGrids?: readonly ModWalkRoomGrid[];
  readonly serverActors?: readonly ModServerActor[];
}

export interface ModArchetypeDesc {
  readonly speciesKey: string;
  readonly dnaHash: number;
  readonly chroma: number;
  readonly outfitKind: 0 | 1 | 2 | 3 | 4;
  readonly accentRgbaPrimary: number;
  readonly accentRgbaSecondary: number;
  readonly bodyScaleHint: number;
  readonly customPackId: string;
  readonly customRigFile: string;
  readonly outfitPackId: string;
  readonly outfitTexFile: string;
}

export type ModArchetypeCmd =
  | {
      readonly op: 'createSpecies';
      readonly handle: number;
      readonly desc: ModArchetypeDesc;
      readonly outfitTexFile?: string | null;
      readonly outfitTexBytes?: Uint8Array | null;
      readonly outfitMaskFile?: string | null;
      readonly outfitMaskBytes?: Uint8Array | null;
    }
  | {
      readonly op: 'createRig';
      readonly handle: number;
      readonly desc: ModArchetypeDesc;
      readonly osmmBytes: Uint8Array;
      readonly textureBytes?: Uint8Array | null;
    }
  | { readonly op: 'free'; readonly handle: number };

export interface ModClipCmd {
  readonly handle: number;
  readonly bytes: Uint8Array;
  readonly file?: string;
}

export interface ModActorInstance {
  readonly actorId: number;
  readonly archetype: number;
  readonly xform: Float32Array;
  readonly clipA: number;
  readonly clipB: number;
  readonly phaseA: number;
  readonly phaseB: number;
  readonly blend: number;
  readonly headYaw: number;
  readonly headPitch: number;
  readonly tintRgba: number;
  readonly light: readonly [number, number, number, number];
  readonly propMesh: number;
  readonly flags: number;
}

export interface ModActorBatchCmd {
  readonly frameKind: number;
  readonly frameHandle: number;
  readonly instances: readonly ModActorInstance[];
}

export interface ModPlayerView {
  readonly parentKind: number;
  readonly parentHandle: number;
  readonly pos: Vec3;
  readonly eye: Vec3;
  readonly look: Vec3;
  readonly roomName: string;
  readonly flags: number;
}

export interface ModSpeechBubbleCmd {
  readonly actorId: number;
  readonly text: string;
  readonly durationS: number;
  readonly style: number;
}

export interface ModUiPromptCmd {
  readonly actorId: number;
  readonly keyLabel: string;
  readonly text: string;
}

export interface ModDialogueCardCmd {
  readonly open: boolean;
  readonly actorId?: number;
  readonly speaker?: string;
  readonly subtitle?: string;
  readonly body?: string;
  readonly choices?: readonly string[];
  readonly flags?: number;
}

export type ModStorageDelta =
  | { readonly op: 'set'; readonly key: string; readonly data: Uint8Array }
  | { readonly op: 'del'; readonly key: string };

/** To the worker. */
export type ModAsk =
  | {
      readonly type: 'start';
      readonly module: WebAssembly.Module;
      readonly manifest: ModManifest;
      /** The choices by the options' ids; the rest by default. */
      readonly options: Readonly<Record<string, string>>;
      /** Optional API 1.1 signed asset packs available to `uses: ["packs"]`. */
      readonly assetPacks?: readonly ModAssetPackData[];
      /** Optional API 1.1 read-only assets from the mod's own folder (never listed by osm_pack_list). */
      readonly ownFiles?: Readonly<Record<string, Uint8Array>>;
      /** Optional API 1.3 pre-loaded persistent KV store entries for `uses: ["storage"]`. */
      readonly storage?: Readonly<Record<string, Uint8Array>>;
    }
  | { readonly type: 'open'; readonly display: ShownDisplay }
  | {
      readonly type: 'feed';
      readonly ship: PreviewModShip;
      /** Optional API 1.1 tagged part info for `osm_parts_tagged`. */
      readonly taggedParts?: readonly ModTaggedPartInfo[];
    }
  /** Optional API 1.3 static ship walk snapshot sent once per Preview run. */
  | { readonly type: 'walkSnapshot'; readonly snapshot: ModWalkSnapshot }
  /** Optional API 1.3 live player view, archetype readiness, & interact/choice events. */
  | { readonly type: 'uiEvent'; readonly kind: 27 | 28; readonly actorId: number; readonly value: number }
  | { readonly type: 'playerView'; readonly view: ModPlayerView }
  | { readonly type: 'archetypeReady'; readonly handle: number; readonly ready: boolean }
  /** The triangles of the ship's hull (`preview.modHull`), a copy for each mod that asks for them. */
  | { readonly type: 'hull'; readonly xyz: Float32Array }
  /** `now`: the page's clock, in ms. `eye`: the viewer's in the last picture, in the ship's frame, in feet; null before the first. */
  | { readonly type: 'draw'; readonly now: number; readonly eye: Vec3 | null; readonly shipDraw?: boolean }
  | { readonly type: 'close'; readonly id: number };
/** From it. `why` is for the log. */
export type ModSays =
  | { readonly type: 'started' }
  | { readonly type: 'pictures'; readonly pictures: ModPictures }
  | { readonly type: 'actorAssets'; readonly archetypes: readonly ModArchetypeCmd[]; readonly clips: readonly ModClipCmd[] }
  | { readonly type: 'storageDeltas'; readonly deltas: readonly ModStorageDelta[] }
  | { readonly type: 'stopped'; readonly why: string };

const SEMVER_RE = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;

/** Parses a strict `MAJOR.MINOR.PATCH` semver string into a numeric triple, or `null` if invalid. */
export function parseSemver(v: string): readonly [number, number, number] | null {
  if (typeof v !== 'string') return null;
  const m = SEMVER_RE.exec(v);
  if (!m) return null;
  return [Number(m[1]), Number(m[2]), Number(m[3])] as const;
}

/**
 * Compares two strict `MAJOR.MINOR.PATCH` semver strings.
 * Returns `-1` if `a < b`, `1` if `a > b`, or `0` if equal or if either string is unparseable.
 */
export function compareSemver(a: string, b: string): -1 | 0 | 1 {
  const pa = parseSemver(a);
  const pb = parseSemver(b);
  if (!pa || !pb) return 0;
  for (let i = 0; i < 3; i++) {
    if (pa[i]! < pb[i]!) return -1;
    if (pa[i]! > pb[i]!) return 1;
  }
  return 0;
}

// SPDX-License-Identifier: MIT
// Typed IPC channels and preload bridge contract for the Mod Manager (Tools > Mods...), Pack Builders, Dev Folders, and .SoH DRMODPK\x1a packs.
import {
  MODS_CHANNELS,
  MOD_STORAGE_CHANNELS,
  type ModFeatureCatalog,
  type ModManifest,
  type ModStorageDelta,
  type ModUse,
  type StagedFolderData,
} from '../shared/mods/protocol';

export { MODS_CHANNELS, MOD_STORAGE_CHANNELS };

/** IPC channel for syncing and broadcasting View › Show Mod Overlays across windows. */
export const MOD_OVERLAYS_CHANNEL = 'mods:mod-overlays' as const;

export interface ManagedModView {
  readonly id: string;
  readonly manifest: ModManifest | null;
  readonly signed: boolean;
  readonly signer?: string;
  readonly broken: string | null;
  readonly enabled: boolean;
  readonly options: Readonly<Record<string, string>>;
  readonly source?: 'kit' | 'managed' | 'dev';
}

export interface ModManagerStatus {
  readonly managedDir: string;
  readonly hookInstalled: boolean;
  readonly hookFile: string;
  readonly hookVersion?: string;
  readonly hookSha256?: string | null;
  readonly hookUpdateVersion?: string | null;
  readonly clientBinaryPath?: string | null;
  readonly clientBuild: { readonly platform: 'win32' | 'linux'; readonly md5: string; readonly stampOrBuildId: string } | null;
  readonly buildSupported: boolean | null;
  readonly installed: readonly ManagedModView[];
  readonly servers: readonly string[];
  readonly displayOwners?: Readonly<Record<string, string>>;
  readonly hideUnnamedSystems?: boolean;
  readonly platform?: NodeJS.Platform;
  readonly useXwayland?: boolean;
  readonly logLines: readonly string[];
}

export interface ModCatalogEntryView {
  readonly id: string;
  readonly name: string;
  readonly description: string;
  readonly kind: 'mod' | 'assets';
  readonly pack_type?: 'voice' | 'klaxon' | 'models' | 'displays';
  readonly category?: 'displays' | 'voice' | 'parts' | 'immersion' | 'utility';
  readonly version: string;
  readonly sha256: string;
  readonly size: number;
  readonly url: string;
  readonly uses: readonly ModUse[];
  readonly preview: boolean;
}

export interface ModCatalogView {
  readonly updated: string | null;
  readonly hookVersion: string | null;
  readonly supportedBuilds: readonly string[];
  readonly entries: readonly ModCatalogEntryView[];
  readonly error?: string;
}

export interface BundledPackView {
  readonly id: string;
  readonly version: string;
  readonly sha256: string;
  readonly status: 'installed' | 'outdated' | 'missing' | 'invalid' | 'unsigned';
  readonly why?: string;
}

export interface ModActionResult {
  readonly ok: boolean;
  readonly reason?: string;
}

export interface ModLaunchResult {
  readonly launched: boolean;
  readonly withMods?: boolean;
  readonly unsupportedBuild?: boolean;
  readonly reason?: string;
}

export interface DevFolderValidationView {
  readonly folder: string;
  readonly status: 'ok' | 'unsigned' | 'error';
  readonly id?: string;
  readonly name?: string;
  readonly version?: string;
  readonly kind?: ModManifest['kind'];
  readonly pack_type?: ModManifest['pack_type'];
  readonly manifest?: ModManifest;
  readonly errors: readonly string[];
}

export interface DevFoldersResult {
  readonly ok: boolean;
  readonly devFolders: readonly string[];
  readonly validation?: DevFolderValidationView;
  readonly reason?: string;
}

export interface PackBuilderOpenResult {
  readonly ok: boolean;
  readonly cancelled?: boolean;
  readonly source?: string;
  readonly manifest?: ModManifest | null;
  readonly files?: Readonly<Record<string, Uint8Array>>;
  readonly signed?: boolean;
  readonly errors?: readonly string[];
  readonly reason?: string;
}

export interface PackBuilderWriteRequest {
  readonly files: Readonly<Record<string, Uint8Array>>;
  readonly manifest?: ModManifest;
  readonly updateHashes?: boolean;
  readonly targetDir?: string;
  readonly writeDialog?: boolean;
}

export interface PackBuilderSaveResult {
  readonly ok: boolean;
  readonly cancelled?: boolean;
  readonly folder?: string;
  readonly manifest?: ModManifest;
  readonly reason?: string;
}

export interface PackBuilderExportResult {
  readonly ok: boolean;
  readonly cancelled?: boolean;
  readonly id?: string;
  readonly version?: string;
  readonly sha256?: string;
  readonly bytes?: Uint8Array;
  readonly path?: string;
  readonly reason?: string;
}

export interface PackBuilderInstallResult {
  readonly ok: boolean;
  readonly id?: string;
  readonly version?: string;
  readonly sha256?: string;
  readonly cachedPath?: string;
  readonly reason?: string;
}

export interface TabBundledPackView extends BundledPackView {
  readonly sizeBytes: number;
}

export interface BundledPacksListResult {
  readonly ok: boolean;
  readonly packs: readonly TabBundledPackView[];
  readonly totalBytes: number;
  readonly maxBytes: number;
  readonly dirty: boolean;
  readonly installedSizes?: Readonly<Record<string, number>>;
}

export interface BundledPacksSetResult {
  readonly ok: boolean;
  readonly packs: readonly TabBundledPackView[];
  readonly totalBytes: number;
  readonly maxBytes: number;
  readonly installedSizes?: Readonly<Record<string, number>>;
  readonly reason?: string;
}

export interface ModsBridge {
  status(clientBinaryPath?: string): Promise<ModManagerStatus>;
  catalog(): Promise<ModCatalogView>;
  install(zipBytes: Uint8Array, expectedSha256: string | null): Promise<ModActionResult & { readonly id?: string }>;
  installCatalogEntry?(id: string): Promise<ModActionResult & { readonly id?: string; readonly version?: string; readonly previousVersion?: string }>;
  remove(modId: string): Promise<ModActionResult>;
  setEnabled(modId: string, enabled: boolean): Promise<ModActionResult>;
  setOption(modId: string, optionId: string, value: string): Promise<ModActionResult>;
  setServers(servers: readonly string[]): Promise<ModActionResult>;
  launch(opts?: { readonly clientBinaryPath?: string; readonly allowWithoutMods?: boolean }): Promise<ModLaunchResult>;
  inspectSoh(fileBytes: Uint8Array): Promise<readonly BundledPackView[]>;
  installSohPacks(fileBytes: Uint8Array, packIds: readonly string[]): Promise<{ readonly ok: boolean; readonly installed: readonly string[]; readonly reason?: string }>;
  openLog(): Promise<ModActionResult>;
  onOpen?(fn: () => void): () => void;
  catalogFeatures?(): Promise<ModFeatureCatalog>;
  listDevFolders?(): Promise<readonly string[]>;
  addDevFolder?(folder?: string | null): Promise<DevFoldersResult>;
  removeDevFolder?(folder: string): Promise<DevFoldersResult>;
  validateDevFolders?(): Promise<readonly DevFolderValidationView[]>;
  packBuilderOpen?(source?: string | Uint8Array | null): Promise<PackBuilderOpenResult>;
  packBuilderSaveFolder?(req: PackBuilderWriteRequest): Promise<PackBuilderSaveResult>;
  packBuilderExportZip?(req: PackBuilderWriteRequest): Promise<PackBuilderExportResult>;
  packBuilderInstallLocal?(req: PackBuilderWriteRequest): Promise<PackBuilderInstallResult>;
  bundledPacksList?(): Promise<BundledPacksListResult>;
  bundledPacksSet?(packIds: readonly string[]): Promise<BundledPacksSetResult>;
  installHook?(): Promise<{ readonly ok: boolean; readonly version?: string; readonly reason?: string }>;
  pickClient?(): Promise<{ readonly ok: boolean; readonly path?: string | null; readonly cancelled?: boolean; readonly reason?: string }>;
  pickOptionFolder?(modId: string, optionId: string): Promise<{ readonly ok: boolean; readonly configured?: boolean; readonly cancelled?: boolean; readonly reason?: string }>;
  stageOptionFolder?(modId: string, optionId: string): Promise<StagedFolderData | null>;
  readStagedMusic?(modId: string, optionId: string, relName: string): Promise<Uint8Array | null>;
  setDisplayOwner?(kind: string, modId: string | null): Promise<ModActionResult>;
  setHideUnnamedSystems?(hide: boolean): Promise<ModActionResult>;
  setUseXwayland?(useXwayland: boolean): Promise<ModActionResult>;
  loadModStorage?(modId: string): Promise<Record<string, Uint8Array>>;
  flushModStorageDeltas?(modId: string, deltas: readonly ModStorageDelta[]): Promise<{ readonly ok: boolean; readonly reason?: string }>;
  setModOverlays?(on: boolean): void;
  onModOverlays?(fn: (on: boolean) => void): () => void;
}

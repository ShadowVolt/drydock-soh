// SPDX-License-Identifier: MIT
// Play with Mods launcher using Qt env vars only: never writes into OpenShores's install or data directory.
import { spawn as nodeSpawn, type SpawnOptions } from 'node:child_process';
import { stat } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { readCachedIndex } from './mods-index';
import {
  appendModsLog,
  checkBuildSupported,
  ensureBundledHook,
  ensureBundledKitMods,
  hookPluginExists,
  managedModsDir,
  readBundledSupportedBuilds,
  readClientBuild,
  readManagedSettings,
  type ClientBuildInfo,
} from './mods-manager';

export type SpawnLike = (command: string, args: readonly string[], options: SpawnOptions) => { unref(): void };

export interface LaunchWithModsOptions {
  readonly clientBinaryPath?: string;
  readonly managedDir?: string;
  readonly bundledHookDir?: string | null;
  readonly bundledKitDir?: string | null;
  readonly libraryHookDir?: string | null;
  readonly devFolders?: readonly string[];
  readonly allowWithoutMods?: boolean;
  readonly useXwayland?: boolean;
  readonly supportedBuilds?: readonly string[];
  readonly platform?: NodeJS.Platform;
  readonly baseEnv?: NodeJS.ProcessEnv;
  readonly spawn?: SpawnLike;
}

export interface LaunchWithModsResult {
  readonly launched: boolean;
  readonly withMods?: boolean;
  readonly unsupportedBuild?: boolean;
  readonly build?: ClientBuildInfo;
  readonly env?: Readonly<Record<string, string | undefined>>;
  readonly reason?: string;
}

const APPIMAGE_ENV_KEYS = ['APPIMAGE', 'APPDIR', 'ARGV0', 'OWD'] as const;

/**
 * Strips leaked AppImage environment variables when launching OpenShores on Linux.
 * Removes `APPIMAGE`, `APPDIR`, `ARGV0`, and `OWD`, and strips only `APPDIR`-prefixed
 * segments from `LD_LIBRARY_PATH` and `PATH` while preserving real user/system entries.
 * Pure helper: never mutates `baseEnv` and leaves non-Linux platforms untouched.
 */
export function sanitizeLinuxLaunchEnv(
  baseEnv: NodeJS.ProcessEnv,
  platform: NodeJS.Platform = process.platform,
): NodeJS.ProcessEnv {
  const env: NodeJS.ProcessEnv = { ...baseEnv };
  if (platform !== 'linux') return env;

  const rawAppDir = env['APPDIR'];
  const appDirPrefix = typeof rawAppDir === 'string' ? rawAppDir.replace(/\/+$/, '') : '';
  for (const key of APPIMAGE_ENV_KEYS) {
    delete env[key];
  }
  if (appDirPrefix.length === 0) return env;

  const isInsideAppDir = (segment: string): boolean => {
    const normalized = segment.replace(/\/+$/, '');
    return normalized === appDirPrefix || normalized.startsWith(`${appDirPrefix}/`);
  };

  for (const key of ['LD_LIBRARY_PATH', 'PATH'] as const) {
    const current = env[key];
    if (typeof current !== 'string') continue;
    const kept = current.split(':').filter((seg) => seg !== '' && !isInsideAppDir(seg));
    if (kept.length > 0) {
      env[key] = kept.join(':');
    } else {
      delete env[key];
    }
  }

  return env;
}

/**
 * Builds the environment variables for launching OpenShores with Drydock's managed mod store.
 * Pure helper: never mutates `baseEnv` and never writes to any OpenShores folder.
 */
export function buildLaunchEnv(
  baseEnv: NodeJS.ProcessEnv,
  opts: {
    readonly managedDir: string;
    readonly libraryHookDir?: string | null;
    readonly devFolders?: readonly string[];
    readonly useXwayland?: boolean;
    readonly platform?: NodeJS.Platform;
  },
): NodeJS.ProcessEnv {
  const platform = opts.platform ?? process.platform;
  const sanitized = sanitizeLinuxLaunchEnv(baseEnv, platform);
  const sep = platform === 'win32' ? ';' : ':';
  const pluginRoot = join(opts.managedDir, 'plugins');
  const existingPluginPath = sanitized['QT_PLUGIN_PATH'] ?? '';
  const pluginPathParts = existingPluginPath.split(sep).filter((p) => p !== '' && p !== pluginRoot);
  const nextPluginPath = [pluginRoot, ...pluginPathParts].join(sep);

  const existingGeneric = sanitized['QT_QPA_GENERIC_PLUGINS'] ?? '';
  const genericParts = existingGeneric
    .split(',')
    .map((p) => p.trim())
    .filter((p) => p !== '');
  if (!genericParts.includes('drydockmods')) genericParts.push('drydockmods');

  const env: NodeJS.ProcessEnv = {
    ...sanitized,
    QT_PLUGIN_PATH: nextPluginPath,
    QT_QPA_GENERIC_PLUGINS: genericParts.join(','),
    DRYDOCK_MODS_DIR: opts.managedDir,
  };

  if (opts.libraryHookDir && opts.libraryHookDir.trim() !== '') {
    env['DRYDOCK_LIBRARY_HOOK_DIR'] = opts.libraryHookDir;
  }

  const devDirs = (opts.devFolders ?? []).map((p) => p.trim()).filter((p) => p !== '');
  if (devDirs.length > 0) {
    env['DRYDOCK_DEV_MODS_DIRS'] = devDirs.join(sep);
  }

  if (platform === 'linux' && opts.useXwayland === true) {
    env['QT_QPA_PLATFORM'] = 'xcb';
  }

  return env;
}

/**
 * Launches OpenShores with managed mods via Qt environment variables only.
 * Refuses unsupported client builds unless `allowWithoutMods` is explicitly true (in which case it launches clean without mod env vars).
 */
export async function launchWithMods(opts: LaunchWithModsOptions = {}): Promise<LaunchWithModsResult> {
  const platform = opts.platform ?? process.platform;
  const managedDir = opts.managedDir ?? managedModsDir(opts.baseEnv ?? process.env, platform);
  const baseEnv = opts.baseEnv ?? process.env;
  const binary = opts.clientBinaryPath;

  if (!binary || binary.trim() === '') {
    return { launched: false, reason: 'No OpenShores client executable is configured.' };
  }

  try {
    const st = await stat(binary);
    if (!st.isFile()) return { launched: false, reason: 'The selected OpenShores path is not a file.' };
  } catch {
    return { launched: false, reason: 'The OpenShores client executable could not be found.' };
  }

  let managedSettingsPromise: Promise<Awaited<ReturnType<typeof readManagedSettings>>> | null = null;
  const getManagedSettings = () => {
    managedSettingsPromise ??= readManagedSettings(managedDir);
    return managedSettingsPromise;
  };
  const resolveUseXwayland = async (): Promise<boolean> =>
    opts.useXwayland !== undefined ? opts.useXwayland === true : (await getManagedSettings()).useXwayland === true;

  const launchPlain = async (): Promise<LaunchWithModsResult> => {
    const spawnFn: SpawnLike = opts.spawn ?? ((cmd, args, o) => nodeSpawn(cmd, [...args], o));
    const cleanEnv = sanitizeLinuxLaunchEnv(baseEnv, platform);
    delete cleanEnv['QT_QPA_GENERIC_PLUGINS'];
    delete cleanEnv['DRYDOCK_MODS_DIR'];
    if (platform === 'linux' && (await resolveUseXwayland())) {
      cleanEnv['QT_QPA_PLATFORM'] = 'xcb';
    }
    const child = spawnFn(binary, [], {
      cwd: dirname(binary),
      env: cleanEnv,
      detached: true,
      stdio: 'ignore',
    });
    child.unref();
    return { launched: true, withMods: false, env: cleanEnv };
  };

  if (opts.bundledHookDir) {
    await ensureBundledHook(managedDir, opts.bundledHookDir, platform);
  }
  if (opts.bundledKitDir) {
    await ensureBundledKitMods(managedDir, opts.bundledKitDir);
  }
  const hasHook = await hookPluginExists(managedDir, platform);
  if (!hasHook) {
    if (opts.allowWithoutMods) return launchPlain();
    return { launched: false, reason: 'The Drydock mod loader plugin is not installed in the managed mods folder.' };
  }

  let build: ClientBuildInfo;
  try {
    build = await readClientBuild(binary);
  } catch (err) {
    if (opts.allowWithoutMods) return launchPlain();
    return {
      launched: false,
      unsupportedBuild: true,
      reason: err instanceof Error ? err.message : 'Could not inspect the OpenShores client build.',
    };
  }

  let supported = opts.supportedBuilds;
  if (!supported) {
    const cached = await readCachedIndex(managedDir);
    supported = platform === 'win32' ? cached?.hooks.win32?.supported_builds : cached?.hooks.linux?.supported_builds;
  }
  if (!supported || supported.length === 0) {
    supported = await readBundledSupportedBuilds(opts.bundledHookDir, platform);
  }

  if (supported && supported.length > 0 && !checkBuildSupported(build, supported)) {
    if (opts.allowWithoutMods) return launchPlain();
    return {
      launched: false,
      unsupportedBuild: true,
      build,
      reason: `This OpenShores build (${build.stampOrBuildId}) is not yet supported by the installed mod loader.`,
    };
  }

  const devFolders = opts.devFolders ?? (await getManagedSettings()).devFolders;
  const useXwayland = platform === 'linux' ? await resolveUseXwayland() : false;
  const env = buildLaunchEnv(baseEnv, {
    managedDir,
    libraryHookDir: opts.libraryHookDir,
    ...(devFolders && devFolders.length > 0 ? { devFolders } : {}),
    ...(useXwayland ? { useXwayland: true } : {}),
    platform,
  });

  const spawnFn: SpawnLike = opts.spawn ?? ((cmd, args, o) => nodeSpawn(cmd, [...args], o));
  const child = spawnFn(binary, [], {
    cwd: dirname(binary),
    env,
    detached: true,
    stdio: 'ignore',
  });
  child.unref();
  await appendModsLog(`Launched OpenShores (${build.stampOrBuildId}) with mods from ${managedDir}`, managedDir).catch(() => undefined);
  return { launched: true, withMods: true, build, env };
}

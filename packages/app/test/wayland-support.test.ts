// SPDX-License-Identifier: MIT
// Native Linux/Wayland behavior in Drydock: Electron Ozone switches, window show/maximize ordering on Wayland
// xdg_toplevel, and Preview pointer-lock fallback when unadjustedMovement rejects with non-NotSupportedError.
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  defaultClientBinaryCandidates,
  detectDefaultClientBinary,
  readManagedSettings,
  writeManagedSettings,
} from '../src/main/mods-manager';
import { buildLaunchEnv, launchWithMods, sanitizeLinuxLaunchEnv } from '../src/main/play-with-mods';
import { applyLinuxWaylandSwitches, showMaximized } from '../src/main/window-show';
import type { ModCatalogView, ModManagerStatus, ModsBridge } from '../src/preload/mods-bridge';
import { ModsManagerDialog } from '../src/renderer/mods/mods-manager-dialog';
import { requestPointerLockWithFallback, type PointerLockState, type PointerLockTarget } from '../src/renderer/preview/preview-mode';
import { TEXT } from '../src/shared/text';
import { installFakeDom } from './helpers/fake-dom';

const flushMicrotasks = (): Promise<void> => new Promise((r) => setTimeout(r, 0));

describe('applyLinuxWaylandSwitches', () => {
  it('enables Ozone auto hint and WaylandWindowDecorations on linux', () => {
    const calls: [string, string | undefined][] = [];
    applyLinuxWaylandSwitches('linux', ['drydock'], {}, (name, value) => calls.push([name, value]));
    expect(calls).toEqual([
      ['ozone-platform-hint', 'auto'],
      ['enable-features', 'WaylandWindowDecorations'],
    ]);
  });

  it('does nothing on win32 and darwin', () => {
    for (const platform of ['win32', 'darwin'] as const) {
      const calls: [string, string | undefined][] = [];
      applyLinuxWaylandSwitches(platform, ['drydock'], {}, (name, value) => calls.push([name, value]));
      expect(calls).toEqual([]);
    }
  });

  it('respects explicit --ozone-platform or --ozone-platform-hint CLI flags without clobbering', () => {
    const cases: readonly (readonly string[])[] = [
      ['drydock', '--ozone-platform=x11'],
      ['drydock', '--ozone-platform', 'wayland'],
      ['drydock', '--ozone-platform-hint=x11'],
      ['drydock', '--ozone-platform-hint', 'auto'],
    ];
    for (const argv of cases) {
      const calls: [string, string | undefined][] = [];
      applyLinuxWaylandSwitches('linux', argv, {}, (name, value) => calls.push([name, value]));
      expect(calls.some(([name]) => name === 'ozone-platform-hint')).toBe(false);
      expect(calls).toEqual([['enable-features', 'WaylandWindowDecorations']]);
    }
  });

  it('respects ELECTRON_OZONE_PLATFORM_HINT env var without clobbering', () => {
    const calls: [string, string | undefined][] = [];
    applyLinuxWaylandSwitches('linux', ['drydock'], { ELECTRON_OZONE_PLATFORM_HINT: 'x11' }, (name, value) => calls.push([name, value]));
    expect(calls.some(([name]) => name === 'ozone-platform-hint')).toBe(false);
    expect(calls).toEqual([['enable-features', 'WaylandWindowDecorations']]);

    // Blank env var does not count as an explicit override.
    const blankCalls: [string, string | undefined][] = [];
    applyLinuxWaylandSwitches('linux', ['drydock'], { ELECTRON_OZONE_PLATFORM_HINT: '   ' }, (name, value) => blankCalls.push([name, value]));
    expect(blankCalls).toEqual([
      ['ozone-platform-hint', 'auto'],
      ['enable-features', 'WaylandWindowDecorations'],
    ]);
  });

  it('merges WaylandWindowDecorations with existing --enable-features without clobbering or duplicating', () => {
    const eqCalls: [string, string | undefined][] = [];
    applyLinuxWaylandSwitches(
      'linux',
      ['drydock', '--enable-features=VaapiVideoDecoder,UseOzonePlatform'],
      {},
      (name, value) => eqCalls.push([name, value]),
    );
    expect(eqCalls).toEqual([
      ['ozone-platform-hint', 'auto'],
      ['enable-features', 'VaapiVideoDecoder,UseOzonePlatform,WaylandWindowDecorations'],
    ]);

    const sepCalls: [string, string | undefined][] = [];
    applyLinuxWaylandSwitches(
      'linux',
      ['drydock', '--enable-features', 'VaapiVideoDecoder', '--enable-features=WaylandWindowDecorations,Foo'],
      {},
      (name, value) => sepCalls.push([name, value]),
    );
    expect(sepCalls).toEqual([
      ['ozone-platform-hint', 'auto'],
      ['enable-features', 'VaapiVideoDecoder,WaylandWindowDecorations,Foo'],
    ]);
  });

  it('ignores flags appearing after -- separator', () => {
    const calls: [string, string | undefined][] = [];
    applyLinuxWaylandSwitches('linux', ['drydock', '--', '--ozone-platform=x11'], {}, (name, value) => calls.push([name, value]));
    expect(calls).toEqual([
      ['ozone-platform-hint', 'auto'],
      ['enable-features', 'WaylandWindowDecorations'],
    ]);
  });
});

describe('showMaximized platform ordering', () => {
  const runFor = (platform: NodeJS.Platform): string[] => {
    const calls: string[] = [];
    let ready: (() => void) | null = null;
    showMaximized(
      {
        once: (ev, f) => {
          expect(ev).toBe('ready-to-show');
          ready = f;
        },
        maximize: () => calls.push('maximize'),
        show: () => calls.push('show'),
      },
      platform,
    );
    expect(calls).toEqual([]);
    ready!();
    return calls;
  };

  it('calls show() before maximize() on linux for Wayland xdg_toplevel configure ordering', () => {
    expect(runFor('linux')).toEqual(['show', 'maximize']);
  });

  it('preserves maximize() before show() on win32 and darwin', () => {
    expect(runFor('win32')).toEqual(['maximize', 'show']);
    expect(runFor('darwin')).toEqual(['maximize', 'show']);
  });
});

describe('Preview pointer-lock fallback', () => {
  it('keeps raw=true and refused=false when unadjustedMovement succeeds', async () => {
    const seen: (PointerLockOptions | undefined)[] = [];
    const target: PointerLockTarget = {
      requestPointerLock: (opts) => {
        seen.push(opts);
        return Promise.resolve();
      },
    };
    const state: PointerLockState = { raw: true, refused: false };
    requestPointerLockWithFallback(target, state, () => true);
    await flushMicrotasks();
    expect(seen).toEqual([{ unadjustedMovement: true }]);
    expect(state).toEqual({ raw: true, refused: false });
  });

  it.each([
    ['NotSupportedError', () => new DOMException('unsupported', 'NotSupportedError')],
    ['SecurityError', () => new DOMException('denied', 'SecurityError')],
    ['generic Error', () => new Error('wayland unadjustedMovement unavailable')],
  ])('retries plain requestPointerLock() when unadjustedMovement rejects with %s', async (_label, makeErr) => {
    const seen: (PointerLockOptions | undefined)[] = [];
    const target: PointerLockTarget = {
      requestPointerLock: (opts) => {
        seen.push(opts);
        return opts?.unadjustedMovement ? Promise.reject(makeErr()) : Promise.resolve();
      },
    };
    const state: PointerLockState = { raw: true, refused: false };
    requestPointerLockWithFallback(target, state, () => true);
    await flushMicrotasks();
    expect(seen).toEqual([{ unadjustedMovement: true }, undefined]);
    expect(state).toEqual({ raw: false, refused: false });
  });

  it('sets refused=true and preserves raw=true on transient double-rejection (e.g. post-Esc cooldown), without looping', async () => {
    const seen: (PointerLockOptions | undefined)[] = [];
    let blocked = true;
    const target: PointerLockTarget = {
      requestPointerLock: (opts) => {
        seen.push(opts);
        return blocked ? Promise.reject(new DOMException('blocked', 'SecurityError')) : Promise.resolve();
      },
    };
    const state: PointerLockState = { raw: true, refused: false };
    requestPointerLockWithFallback(target, state, () => true);
    await flushMicrotasks();
    expect(seen).toEqual([{ unadjustedMovement: true }, undefined]);
    expect(state).toEqual({ raw: true, refused: true });

    // Once the transient cooldown clears, the next lock attempt still requests unadjustedMovement.
    blocked = false;
    state.refused = false;
    requestPointerLockWithFallback(target, state, () => true);
    await flushMicrotasks();
    expect(seen).toEqual([{ unadjustedMovement: true }, undefined, { unadjustedMovement: true }]);
    expect(state).toEqual({ raw: true, refused: false });
  });

  it('goes straight to plain requestPointerLock() once raw is already false', async () => {
    const seen: (PointerLockOptions | undefined)[] = [];
    const target: PointerLockTarget = {
      requestPointerLock: (opts) => {
        seen.push(opts);
        return Promise.reject(new Error('denied'));
      },
    };
    const state: PointerLockState = { raw: false, refused: false };
    requestPointerLockWithFallback(target, state, () => true);
    await flushMicrotasks();
    expect(seen).toEqual([undefined]);
    expect(state).toEqual({ raw: false, refused: true });
  });

  it('does not retry or mark refused if pointer lock is no longer wanted when rejection settles', async () => {
    let wanted = true;
    const seen: (PointerLockOptions | undefined)[] = [];
    const target: PointerLockTarget = {
      requestPointerLock: (opts) => {
        seen.push(opts);
        return Promise.reject(new Error('late failure'));
      },
    };
    const state: PointerLockState = { raw: true, refused: false };
    requestPointerLockWithFallback(target, state, () => wanted);
    wanted = false;
    await flushMicrotasks();
    expect(seen).toEqual([{ unadjustedMovement: true }]);
    expect(state).toEqual({ raw: true, refused: false });
  });

  it('retries plain requestPointerLock() if unadjustedMovement throws synchronously', () => {
    const seen: (PointerLockOptions | undefined)[] = [];
    const target: PointerLockTarget = {
      requestPointerLock: (opts) => {
        seen.push(opts);
        if (opts?.unadjustedMovement) throw new TypeError('options rejected');
        return undefined;
      },
    };
    const state: PointerLockState = { raw: true, refused: false };
    requestPointerLockWithFallback(target, state, () => true);
    expect(seen).toEqual([{ unadjustedMovement: true }, undefined]);
    expect(state).toEqual({ raw: false, refused: false });
  });
});

const tempDirs: string[] = [];

async function makeTempDir(prefix: string): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

function makeFakeElf64(buildIdHex: string): Buffer {
  const idBytes = Buffer.from(buildIdHex, 'hex');
  const noteName = Buffer.from('GNU\0', 'utf8');
  const note = Buffer.alloc(12 + 4 + ((idBytes.length + 3) & ~3));
  note.writeUInt32LE(4, 0);
  note.writeUInt32LE(idBytes.length, 4);
  note.writeUInt32LE(3, 8);
  noteName.copy(note, 12);
  idBytes.copy(note, 16);

  const phOffset = 64;
  const noteOffset = phOffset + 56;
  const buf = Buffer.alloc(noteOffset + note.length);
  buf[0] = 0x7f;
  buf[1] = 0x45;
  buf[2] = 0x4c;
  buf[3] = 0x46;
  buf[4] = 2;
  buf[5] = 1;
  buf.writeBigUInt64LE(BigInt(phOffset), 32);
  buf.writeUInt16LE(56, 54);
  buf.writeUInt16LE(1, 56);
  buf.writeUInt32LE(4, phOffset);
  buf.writeBigUInt64LE(BigInt(noteOffset), phOffset + 8);
  buf.writeBigUInt64LE(BigInt(note.length), phOffset + 32);
  note.copy(buf, noteOffset);
  return buf;
}

function makeFakePe(timestamp: number): Buffer {
  const buf = Buffer.alloc(256);
  buf[0] = 0x4d;
  buf[1] = 0x5a;
  buf.writeUInt32LE(0x80, 0x3c);
  buf.writeUInt32LE(0x00004550, 0x80);
  buf.writeUInt32LE(timestamp >>> 0, 0x88);
  return buf;
}

describe('sanitizeLinuxLaunchEnv', () => {
  it('strips APPIMAGE, APPDIR, ARGV0, OWD and only APPDIR-prefixed segments from LD_LIBRARY_PATH and PATH on linux', () => {
    const base: NodeJS.ProcessEnv = {
      APPIMAGE: '/home/player/Drydock.AppImage',
      APPDIR: '/tmp/.mount_Dryd123',
      ARGV0: './Drydock.AppImage',
      OWD: '/home/player',
      LD_LIBRARY_PATH: '/tmp/.mount_Dryd123/usr/lib:/usr/local/lib:/tmp/.mount_Dryd123:/tmp/.mount_Dryd1234/lib:/opt/custom/lib',
      PATH: '/tmp/.mount_Dryd123/usr/bin:/usr/local/bin:/usr/bin:/tmp/.mount_Dryd1234/bin',
      HOME: '/home/player',
    };
    const snapshot = { ...base };

    const out = sanitizeLinuxLaunchEnv(base, 'linux');

    expect(base).toEqual(snapshot);
    expect(out['APPIMAGE']).toBeUndefined();
    expect(out['APPDIR']).toBeUndefined();
    expect(out['ARGV0']).toBeUndefined();
    expect(out['OWD']).toBeUndefined();
    expect(out['LD_LIBRARY_PATH']).toBe('/usr/local/lib:/tmp/.mount_Dryd1234/lib:/opt/custom/lib');
    expect(out['PATH']).toBe('/usr/local/bin:/usr/bin:/tmp/.mount_Dryd1234/bin');
    expect(out['HOME']).toBe('/home/player');
  });

  it('deletes LD_LIBRARY_PATH when only APPDIR segments were present', () => {
    const out = sanitizeLinuxLaunchEnv(
      {
        APPDIR: '/tmp/.mount_Dryd123/',
        LD_LIBRARY_PATH: '/tmp/.mount_Dryd123/usr/lib:/tmp/.mount_Dryd123/lib',
        PATH: '/usr/bin',
      },
      'linux',
    );
    expect('LD_LIBRARY_PATH' in out).toBe(false);
    expect(out['PATH']).toBe('/usr/bin');
  });

  it('treats APPDIR: "/" as a safe no-op without stripping root paths from PATH or LD_LIBRARY_PATH', () => {
    const out = sanitizeLinuxLaunchEnv(
      {
        APPDIR: '/',
        LD_LIBRARY_PATH: '/usr/local/lib:/usr/lib:/opt/lib',
        PATH: '/usr/local/bin:/usr/bin:/bin',
      },
      'linux',
    );
    expect('APPDIR' in out).toBe(false);
    expect(out['LD_LIBRARY_PATH']).toBe('/usr/local/lib:/usr/lib:/opt/lib');
    expect(out['PATH']).toBe('/usr/local/bin:/usr/bin:/bin');
  });

  it('leaves win32 and darwin environments completely untouched', () => {
    const base: NodeJS.ProcessEnv = {
      APPIMAGE: '/fake/Drydock.AppImage',
      APPDIR: '/tmp/.mount_Dryd123',
      ARGV0: 'drydock',
      OWD: '/home/player',
      LD_LIBRARY_PATH: '/tmp/.mount_Dryd123/usr/lib',
      PATH: '/tmp/.mount_Dryd123/usr/bin:/usr/bin',
    };
    for (const platform of ['win32', 'darwin'] as const) {
      const out = sanitizeLinuxLaunchEnv(base, platform);
      expect(out).toEqual(base);
    }
  });
});

describe('Linux launch environment and opt-in useXwayland', () => {
  afterEach(async () => {
    while (tempDirs.length > 0) await rm(tempDirs.pop()!, { recursive: true, force: true });
  });

  it('buildLaunchEnv strips AppImage env on linux, leaves QT_QPA_PLATFORM unset by default, and sets xcb only when useXwayland is true on linux', () => {
    const appImageBase: NodeJS.ProcessEnv = {
      APPIMAGE: '/opt/Drydock.AppImage',
      APPDIR: '/tmp/.mount_Dryd',
      ARGV0: 'Drydock.AppImage',
      OWD: '/opt',
      LD_LIBRARY_PATH: '/tmp/.mount_Dryd/usr/lib:/opt/user/lib',
      PATH: '/tmp/.mount_Dryd/usr/bin:/usr/bin',
    };

    const nativeDefault = buildLaunchEnv(appImageBase, { managedDir: '/mods', platform: 'linux' });
    expect(nativeDefault['APPIMAGE']).toBeUndefined();
    expect(nativeDefault['APPDIR']).toBeUndefined();
    expect(nativeDefault['ARGV0']).toBeUndefined();
    expect(nativeDefault['OWD']).toBeUndefined();
    expect(nativeDefault['LD_LIBRARY_PATH']).toBe('/opt/user/lib');
    expect(nativeDefault['PATH']).toBe('/usr/bin');
    expect(nativeDefault['QT_QPA_PLATFORM']).toBeUndefined();

    const nativeExplicitFalse = buildLaunchEnv(appImageBase, {
      managedDir: '/mods',
      platform: 'linux',
      useXwayland: false,
    });
    expect(nativeExplicitFalse['QT_QPA_PLATFORM']).toBeUndefined();

    const xwaylandOn = buildLaunchEnv(appImageBase, {
      managedDir: '/mods',
      platform: 'linux',
      useXwayland: true,
    });
    expect(xwaylandOn['QT_QPA_PLATFORM']).toBe('xcb');
    expect(xwaylandOn['APPDIR']).toBeUndefined();

    const winWithFlag = buildLaunchEnv(
      { PATH: 'C:\\Windows\\System32' },
      { managedDir: 'C:\\mods', platform: 'win32', useXwayland: true },
    );
    expect(winWithFlag['QT_QPA_PLATFORM']).toBeUndefined();

    const presetPlatformEnv: NodeJS.ProcessEnv = { ...appImageBase, QT_QPA_PLATFORM: 'wayland' };
    const preserveDefault = buildLaunchEnv(presetPlatformEnv, { managedDir: '/mods', platform: 'linux' });
    expect(preserveDefault['QT_QPA_PLATFORM']).toBe('wayland');
    const preserveFalse = buildLaunchEnv(presetPlatformEnv, {
      managedDir: '/mods',
      platform: 'linux',
      useXwayland: false,
    });
    expect(preserveFalse['QT_QPA_PLATFORM']).toBe('wayland');
    const overrideTrue = buildLaunchEnv(presetPlatformEnv, {
      managedDir: '/mods',
      platform: 'linux',
      useXwayland: true,
    });
    expect(overrideTrue['QT_QPA_PLATFORM']).toBe('xcb');
  });

  it('launchWithMods applies AppImage stripping and opt-in useXwayland to both modded and plain launches on linux, never on win32', async () => {
    const root = await makeTempDir('drydock-wayland-launch-');
    const managedDir = join(root, 'managed');
    await mkdir(join(managedDir, 'plugins', 'generic'), { recursive: true });

    const buildId = 'ba9aed75302ada88c939d7b7730de68d6613ea6f';
    const elfPath = join(root, 'OpenShores');
    await writeFile(elfPath, makeFakeElf64(buildId));
    await writeFile(join(managedDir, 'plugins', 'generic', 'libdrydockmods.so'), Buffer.from('ELF'));

    const appImageBase: NodeJS.ProcessEnv = {
      APPIMAGE: '/opt/Drydock.AppImage',
      APPDIR: '/tmp/.mount_Dryd',
      ARGV0: 'Drydock.AppImage',
      OWD: '/opt',
      LD_LIBRARY_PATH: '/tmp/.mount_Dryd/usr/lib:/usr/lib/custom',
      PATH: '/tmp/.mount_Dryd/usr/bin:/usr/bin',
    };

    let spawnedEnv: NodeJS.ProcessEnv | undefined;
    const fakeSpawn = (_cmd: string, _args: readonly string[], opts: { env?: NodeJS.ProcessEnv }) => {
      spawnedEnv = opts.env;
      return { unref: () => undefined };
    };

    // Modded Linux launch (default: native Wayland, no QT_QPA_PLATFORM)
    const moddedDefault = await launchWithMods({
      clientBinaryPath: elfPath,
      managedDir,
      platform: 'linux',
      supportedBuilds: [buildId],
      baseEnv: appImageBase,
      spawn: fakeSpawn,
    });
    expect(moddedDefault.launched).toBe(true);
    expect(moddedDefault.withMods).toBe(true);
    expect(spawnedEnv?.['APPIMAGE']).toBeUndefined();
    expect(spawnedEnv?.['APPDIR']).toBeUndefined();
    expect(spawnedEnv?.['LD_LIBRARY_PATH']).toBe('/usr/lib/custom');
    expect(spawnedEnv?.['PATH']).toBe('/usr/bin');
    expect(spawnedEnv?.['QT_QPA_PLATFORM']).toBeUndefined();

    // Plain Linux launch via allowWithoutMods: true (default: native Wayland, strips AppImage env)
    const plainDefault = await launchWithMods({
      clientBinaryPath: elfPath,
      managedDir,
      platform: 'linux',
      supportedBuilds: ['deadbeef'],
      allowWithoutMods: true,
      baseEnv: appImageBase,
      spawn: fakeSpawn,
    });
    expect(plainDefault.launched).toBe(true);
    expect(plainDefault.withMods).toBe(false);
    expect(spawnedEnv?.['APPIMAGE']).toBeUndefined();
    expect(spawnedEnv?.['APPDIR']).toBeUndefined();
    expect(spawnedEnv?.['ARGV0']).toBeUndefined();
    expect(spawnedEnv?.['OWD']).toBeUndefined();
    expect(spawnedEnv?.['LD_LIBRARY_PATH']).toBe('/usr/lib/custom');
    expect(spawnedEnv?.['PATH']).toBe('/usr/bin');
    expect(spawnedEnv?.['QT_QPA_PLATFORM']).toBeUndefined();

    // Plain Linux launch with useXwayland: true sets QT_QPA_PLATFORM=xcb
    const plainXwayland = await launchWithMods({
      clientBinaryPath: elfPath,
      managedDir,
      platform: 'linux',
      supportedBuilds: ['deadbeef'],
      allowWithoutMods: true,
      useXwayland: true,
      baseEnv: appImageBase,
      spawn: fakeSpawn,
    });
    expect(plainXwayland.launched).toBe(true);
    expect(plainXwayland.withMods).toBe(false);
    expect(spawnedEnv?.['QT_QPA_PLATFORM']).toBe('xcb');
    expect(spawnedEnv?.['APPDIR']).toBeUndefined();

    // Modded Linux launch reads persisted useXwayland=true from mods.json when option is omitted
    await writeManagedSettings({ off: [], servers: [], options: {}, useXwayland: true }, managedDir);
    const moddedFromSettings = await launchWithMods({
      clientBinaryPath: elfPath,
      managedDir,
      platform: 'linux',
      supportedBuilds: [buildId],
      baseEnv: appImageBase,
      spawn: fakeSpawn,
    });
    expect(moddedFromSettings.launched).toBe(true);
    expect(moddedFromSettings.withMods).toBe(true);
    expect(spawnedEnv?.['QT_QPA_PLATFORM']).toBe('xcb');

    // Windows launch with useXwayland: true NEVER sets QT_QPA_PLATFORM (plain or modded)
    const exePath = join(root, 'OpenShores.exe');
    await writeFile(exePath, makeFakePe(0x6b1c95ad));
    await writeFile(join(managedDir, 'plugins', 'generic', 'drydockmods.dll'), Buffer.from('MZ'));

    const winPlain = await launchWithMods({
      clientBinaryPath: exePath,
      managedDir,
      platform: 'win32',
      supportedBuilds: ['0x00000001'],
      allowWithoutMods: true,
      useXwayland: true,
      baseEnv: { PATH: 'C:\\Windows\\System32' },
      spawn: fakeSpawn,
    });
    expect(winPlain.launched).toBe(true);
    expect(winPlain.withMods).toBe(false);
    expect(spawnedEnv?.['QT_QPA_PLATFORM']).toBeUndefined();

    const winModded = await launchWithMods({
      clientBinaryPath: exePath,
      managedDir,
      platform: 'win32',
      supportedBuilds: ['0x6B1C95AD'],
      useXwayland: true,
      baseEnv: { PATH: 'C:\\Windows\\System32' },
      spawn: fakeSpawn,
    });
    expect(winModded.launched).toBe(true);
    expect(winModded.withMods).toBe(true);
    expect(spawnedEnv?.['QT_QPA_PLATFORM']).toBeUndefined();
  });
});

describe('Linux bin/OpenShores auto-detection and useXwayland persistence', () => {
  afterEach(async () => {
    while (tempDirs.length > 0) await rm(tempDirs.pop()!, { recursive: true, force: true });
  });

  it('defaultClientBinaryCandidates includes bin/OpenShores paths on linux alongside existing candidates', async () => {
    const home = '/home/tester';
    const xdg = '/xdg/data';
    const candidates = defaultClientBinaryCandidates({ XDG_DATA_HOME: xdg }, 'linux', home);

    expect(candidates).toContain(join(home, 'OpenShores', 'bin', 'OpenShores'));
    expect(candidates).toContain(join(xdg, 'OpenShores', 'bin', 'OpenShores'));
    expect(candidates).toContain('/opt/OpenShores/bin/OpenShores');
    expect(candidates).toContain(join(home, 'OpenShores', 'OpenShores'));
    expect(candidates).toContain(join(xdg, 'OpenShores', 'OpenShores'));
    expect(candidates).toContain('/opt/OpenShores/OpenShores');

    const root = await makeTempDir('drydock-linux-bin-detect-');
    const linuxHome = join(root, 'home');
    const binPath = join(linuxHome, 'OpenShores', 'bin', 'OpenShores');
    await mkdir(join(linuxHome, 'OpenShores', 'bin'), { recursive: true });
    await writeFile(binPath, Buffer.from('ELF'));
    expect(await detectDefaultClientBinary({ XDG_DATA_HOME: join(root, 'xdg') }, 'linux', linuxHome)).toBe(binPath);
  });

  it('persists useXwayland in mods.json with default false and preserves unknown keys', async () => {
    const dir = await makeTempDir('drydock-xwayland-settings-');
    const initial = await readManagedSettings(dir);
    expect(initial.useXwayland).toBeUndefined();

    await writeFile(join(dir, 'mods.json'), JSON.stringify({ off: [], servers: [], options: {}, customKey: 42 }), 'utf8');
    await writeManagedSettings({ off: [], servers: [], options: {}, useXwayland: true }, dir);
    const readOn = await readManagedSettings(dir);
    expect(readOn.useXwayland).toBe(true);
    const rawOn = JSON.parse(await readFile(join(dir, 'mods.json'), 'utf8')) as Record<string, unknown>;
    expect(rawOn['useXwayland']).toBe(true);
    expect(rawOn['customKey']).toBe(42);

    await writeManagedSettings({ off: [], servers: [], options: {}, useXwayland: false }, dir);
    const readOff = await readManagedSettings(dir);
    expect(readOff.useXwayland).toBeUndefined();
    const rawOff = JSON.parse(await readFile(join(dir, 'mods.json'), 'utf8')) as Record<string, unknown>;
    expect('useXwayland' in rawOff).toBe(false);
    expect(rawOff['customKey']).toBe(42);
  });
});

describe('ModsManagerDialog Linux Display XWayland toggle', () => {
  function makeStatus(platform: NodeJS.Platform, useXwayland?: boolean): ModManagerStatus {
    return {
      managedDir: '/mods',
      hookInstalled: true,
      hookFile: platform === 'win32' ? 'drydockmods.dll' : 'libdrydockmods.so',
      clientBuild: null,
      buildSupported: null,
      installed: [],
      servers: [],
      platform,
      ...(useXwayland ? { useXwayland: true } : {}),
      logLines: [],
    };
  }

  function makeBridge(
    getStatus: () => ModManagerStatus,
    setUseXwayland: (use: boolean) => Promise<{ readonly ok: boolean; readonly reason?: string }>,
  ): ModsBridge {
    const emptyCatalog: ModCatalogView = { updated: null, hookVersion: null, supportedBuilds: [], entries: [] };
    return {
      status: async () => getStatus(),
      catalog: async () => emptyCatalog,
      install: async () => ({ ok: true }),
      remove: async () => ({ ok: true }),
      setEnabled: async () => ({ ok: true }),
      setOption: async () => ({ ok: true }),
      setServers: async () => ({ ok: true }),
      launch: async () => ({ launched: true }),
      inspectSoh: async () => [],
      installSohPacks: async () => ({ ok: true, installed: [] }),
      openLog: async () => ({ ok: true }),
      setUseXwayland,
    };
  }

  it('renders the Linux Display XWayland checkbox using TEXT labels on linux and saves toggles', async () => {
    const dom = installFakeDom();
    try {
      let currentUseXwayland = false;
      const setUseXwayland = vi.fn(async (next: boolean) => {
        currentUseXwayland = next;
        return { ok: true };
      });
      const dlg = new ModsManagerDialog(makeBridge(() => makeStatus('linux', currentUseXwayland), setUseXwayland));
      dlg.open();
      await dlg.refresh();

      dom.body.querySelector('[data-tab="advanced"]')!.click();
      const section = dom.body.querySelector('[data-section="linux-display"]');
      expect(section).not.toBeNull();
      expect(section!.text()).toContain(TEXT.modsManager.advanced.linuxDisplayLabel);
      expect(section!.text()).toContain(TEXT.modsManager.advanced.useXwayland);

      const checkbox = dom.body.querySelector('[data-field="use-xwayland"]');
      expect(checkbox).not.toBeNull();
      expect(checkbox!.checked).toBe(false);

      checkbox!.checked = true;
      checkbox!.fire('change');
      await flushMicrotasks();
      expect(setUseXwayland).toHaveBeenCalledWith(true);

      const refreshedCheckbox = dom.body.querySelector('[data-field="use-xwayland"]');
      expect(refreshedCheckbox!.checked).toBe(true);
      dlg.close();
    } finally {
      dom.restore();
    }
  });

  it('surfaces res.reason in the launch bar when setUseXwayland returns an error', async () => {
    const dom = installFakeDom();
    try {
      const setUseXwayland = vi.fn(async () => ({ ok: false, reason: 'mods.json is read-only' }));
      const dlg = new ModsManagerDialog(makeBridge(() => makeStatus('linux', false), setUseXwayland));
      dlg.open();
      await dlg.refresh();

      dom.body.querySelector('[data-tab="advanced"]')!.click();
      const checkbox = dom.body.querySelector('[data-field="use-xwayland"]')!;
      checkbox.checked = true;
      checkbox.fire('change');
      await flushMicrotasks();

      expect(setUseXwayland).toHaveBeenCalledWith(true);
      expect(dom.body.querySelector('.mods-launch-bar')!.text()).toContain('mods.json is read-only');
      dlg.close();
    } finally {
      dom.restore();
    }
  });

  it.each(['win32', 'darwin'] as const)('hides the Linux Display XWayland toggle on %s', async (platform) => {
    const dom = installFakeDom();
    try {
      const setUseXwayland = vi.fn(async () => ({ ok: true }));
      const dlg = new ModsManagerDialog(makeBridge(() => makeStatus(platform, false), setUseXwayland));
      dlg.open();
      await dlg.refresh();

      dom.body.querySelector('[data-tab="advanced"]')!.click();
      expect(dom.body.querySelector('[data-section="linux-display"]')).toBeNull();
      expect(dom.body.querySelector('[data-field="use-xwayland"]')).toBeNull();
      dlg.close();
    } finally {
      dom.restore();
    }
  });
});

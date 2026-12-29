// SPDX-License-Identifier: MIT
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { writeManagedSettings } from '../src/main/mods-manager';
import { buildLaunchEnv, launchWithMods } from '../src/main/play-with-mods';

const dirs: string[] = [];

async function makeTemp(prefix: string): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), prefix));
  dirs.push(dir);
  return dir;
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

describe('play-with-mods DRYDOCK_DEV_MODS_DIRS', () => {
  afterEach(async () => {
    while (dirs.length > 0) await rm(dirs.pop()!, { recursive: true, force: true });
  });

  it('joins non-empty devFolders with platform path delimiter and omits when empty', () => {
    const winEnv = buildLaunchEnv({}, { managedDir: 'C:\\mods', devFolders: ['C:\\dev\\a', '  ', 'C:\\dev\\b'], platform: 'win32' });
    expect(winEnv['DRYDOCK_DEV_MODS_DIRS']).toBe('C:\\dev\\a;C:\\dev\\b');

    const linEnv = buildLaunchEnv({}, { managedDir: '/mods', devFolders: ['/dev/a', '/dev/b'], platform: 'linux' });
    expect(linEnv['DRYDOCK_DEV_MODS_DIRS']).toBe('/dev/a:/dev/b');

    const emptyEnv = buildLaunchEnv({}, { managedDir: '/mods', devFolders: [], platform: 'linux' });
    expect(emptyEnv['DRYDOCK_DEV_MODS_DIRS']).toBeUndefined();
  });

  it('reads devFolders automatically from mods.json during launchWithMods', async () => {
    const root = await makeTemp('drydock-pwm-');
    const clientDir = join(root, 'client');
    const managedDir = join(root, 'managed');
    await mkdir(clientDir, { recursive: true });
    await mkdir(join(managedDir, 'plugins', 'generic'), { recursive: true });
    const exePath = join(clientDir, 'OpenShores.exe');
    await writeFile(exePath, makeFakePe(0x6b1c95ad));
    await writeFile(join(managedDir, 'plugins', 'generic', 'drydockmods.dll'), Buffer.from('MZ'));
    await writeManagedSettings({ off: [], servers: [], options: {}, devFolders: ['C:\\dev\\pack1', 'C:\\dev\\pack2'] }, managedDir);

    let spawnedEnv: NodeJS.ProcessEnv | undefined;
    const res = await launchWithMods({
      clientBinaryPath: exePath,
      managedDir,
      platform: 'win32',
      supportedBuilds: ['0x6B1C95AD'],
      spawn: (_cmd, _args, opts) => {
        spawnedEnv = opts.env;
        return { unref: () => undefined };
      },
    });
    expect(res.launched).toBe(true);
    expect(res.withMods).toBe(true);
    expect(spawnedEnv?.['DRYDOCK_DEV_MODS_DIRS']).toBe('C:\\dev\\pack1;C:\\dev\\pack2');
  });

  it('auto-seeds the bundled mod loader before launching OpenShores', async () => {
    const root = await makeTemp('drydock-pwm-seed-');
    const clientDir = join(root, 'client');
    const managedDir = join(root, 'managed');
    const bundledDir = join(root, 'bundled');
    await mkdir(clientDir, { recursive: true });
    await mkdir(join(bundledDir, 'plugins', 'generic'), { recursive: true });
    const exePath = join(clientDir, 'OpenShores.exe');
    await writeFile(exePath, makeFakePe(0x6b1c95ad));
    await writeFile(join(bundledDir, 'plugins', 'generic', 'drydockmods.dll'), Buffer.from('MZ-bundled'));

    let spawned = false;
    const res = await launchWithMods({
      clientBinaryPath: exePath,
      managedDir,
      bundledHookDir: bundledDir,
      platform: 'win32',
      supportedBuilds: ['0x6B1C95AD'],
      spawn: () => {
        spawned = true;
        return { unref: () => undefined };
      },
    });
    expect(res.launched).toBe(true);
    expect(res.withMods).toBe(true);
    expect(spawned).toBe(true);
  });

  it('auto-seeds bundled kit mods into managed mods dir before launching OpenShores', async () => {
    const root = await makeTemp('drydock-pwm-kit-');
    const clientDir = join(root, 'client');
    const managedDir = join(root, 'managed');
    const bundledDir = join(root, 'bundled');
    const kitDir = join(root, 'kit');
    const modDir = join(kitDir, 'demo');
    await mkdir(clientDir, { recursive: true });
    await mkdir(join(bundledDir, 'plugins', 'generic'), { recursive: true });
    await mkdir(modDir, { recursive: true });
    const exePath = join(clientDir, 'OpenShores.exe');
    await writeFile(exePath, makeFakePe(0x6b1c95ad));
    await writeFile(join(bundledDir, 'plugins', 'generic', 'drydockmods.dll'), Buffer.from('MZ-bundled'));
    const dll = Buffer.from('MZ-demo');
    const { createHash } = await import('node:crypto');
    const manifest = {
      id: 'demo',
      name: 'Demo',
      description: 'Demo mod',
      version: '1.0.0',
      api: [1, 2],
      displays: [],
      uses: [],
      native: 'demo.dll',
      preview: null,
      options: [],
      mixins: [],
      files: { 'demo.dll': createHash('sha256').update(dll).digest('hex') },
    };
    await writeFile(join(modDir, 'demo.dll'), dll);
    await writeFile(join(modDir, 'mod.json'), `${JSON.stringify(manifest, null, 2)}\n`);

    const res = await launchWithMods({
      clientBinaryPath: exePath,
      managedDir,
      bundledHookDir: bundledDir,
      bundledKitDir: kitDir,
      platform: 'win32',
      supportedBuilds: ['0x6B1C95AD'],
      spawn: () => ({ unref: () => undefined }),
    });
    expect(res.launched).toBe(true);
    const { readFile } = await import('node:fs/promises');
    const seededManifest = JSON.parse(await readFile(join(managedDir, 'mods', 'demo', 'mod.json'), 'utf8')) as { id: string; version: string };
    expect(seededManifest.id).toBe('demo');
    expect(seededManifest.version).toBe('1.0.0');
  });
});

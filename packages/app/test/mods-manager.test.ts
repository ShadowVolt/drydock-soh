// SPDX-License-Identifier: MIT
import { createHash, generateKeyPairSync, sign } from 'node:crypto';
import { mkdir, mkdtemp, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  appendModsLog,
  archiveCachePath,
  buildDeterministicZip,
  checkBuildSupported,
  crc32,
  detectDefaultClientBinary,
  ensureBundledHook,
  ensureBundledKitMods,
  hookPluginPath,
  installArchive,
  installCatalogEntry,
  installHookRelease,
  installedHookMetaPath,
  isRfc1918Ipv4,
  listManagedMods,
  managedModsDir,
  parseZipArchive,
  readClientBuild,
  readInstalledHookMeta,
  readInstalledHookVersion,
  readManagedSettings,
  readOrBuildPackArchive,
  removeManagedMod,
  validateDevFolder,
  writeManagedSettings,
} from '../src/main/mods-manager';
import type { CuratedIndexEntry } from '../src/main/mods-index';
import { readManifest } from '../src/main/mods';
import { menuTemplate } from '../src/main/menu';
import { KEYMAP } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { buildLaunchEnv, launchWithMods } from '../src/main/play-with-mods';
import type { ModManifest } from '../src/shared/mods/protocol';
import type { ModCatalogView, ModManagerStatus, ModsBridge } from '../src/preload/mods-bridge';
import { ModsManagerDialog } from '../src/renderer/mods/mods-manager-dialog';
import { installFakeDom } from './helpers/fake-dom';

const dirs: string[] = [];

async function makeTemp(prefix: string): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), prefix));
  dirs.push(dir);
  return dir;
}

function makeTestKey() {
  const { publicKey, privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const jwk = publicKey.export({ format: 'jwk' });
  const x = Buffer.from(jwk.x!, 'base64url');
  const y = Buffer.from(jwk.y!, 'base64url');
  return { privateKey, publicHex: Buffer.concat([x, y]).toString('hex') };
}

function sha256(bytes: Uint8Array): string {
  return createHash('sha256').update(bytes).digest('hex');
}

/** Builds a minimal uncompressed (method 0) ZIP archive for unit tests. */
function makeZip(entries: readonly { name: string; data: Uint8Array; externalAttrs?: number }[]): Uint8Array {
  const localParts: Buffer[] = [];
  const cdParts: Buffer[] = [];
  let offset = 0;

  for (const e of entries) {
    const nameBuf = Buffer.from(e.name, 'utf8');
    const dataBuf = Buffer.from(e.data);
    const crc = crc32(dataBuf);

    const lh = Buffer.alloc(30);
    lh.writeUInt32LE(0x04034b50, 0);
    lh.writeUInt16LE(20, 4);
    lh.writeUInt16LE(0, 6);
    lh.writeUInt16LE(0, 8);
    lh.writeUInt32LE(crc, 14);
    lh.writeUInt32LE(dataBuf.length, 18);
    lh.writeUInt32LE(dataBuf.length, 22);
    lh.writeUInt16LE(nameBuf.length, 26);
    lh.writeUInt16LE(0, 28);
    localParts.push(lh, nameBuf, dataBuf);

    const cd = Buffer.alloc(46);
    cd.writeUInt32LE(0x02014b50, 0);
    cd.writeUInt16LE(0x0314, 4);
    cd.writeUInt16LE(20, 6);
    cd.writeUInt16LE(0, 8);
    cd.writeUInt16LE(0, 10);
    cd.writeUInt32LE(crc, 16);
    cd.writeUInt32LE(dataBuf.length, 20);
    cd.writeUInt32LE(dataBuf.length, 24);
    cd.writeUInt16LE(nameBuf.length, 28);
    cd.writeUInt16LE(0, 30);
    cd.writeUInt16LE(0, 32);
    cd.writeUInt32LE(e.externalAttrs ?? 0, 38);
    cd.writeUInt32LE(offset, 42);
    cdParts.push(cd, nameBuf);

    offset += lh.length + nameBuf.length + dataBuf.length;
  }

  const cdBuf = Buffer.concat(cdParts);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(cdBuf.length, 12);
  eocd.writeUInt32LE(offset, 16);
  return new Uint8Array(Buffer.concat([...localParts, cdBuf, eocd]));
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

function manifestBase(over: Partial<ModManifest> = {}): ModManifest {
  return {
    id: 'test-mod',
    name: 'Test Mod',
    description: 'Unit test mod.',
    version: '1.1.0',
    api: [1, 1],
    displays: [],
    uses: [],
    native: 'test.dll',
    preview: null,
    options: [],
    mixins: [],
    files: {},
    ...over,
  };
}

describe('managedModsDir and RFC1918 allowlist', () => {
  afterEach(async () => {
    while (dirs.length > 0) await rm(dirs.pop()!, { recursive: true, force: true });
  });

  it('resolves DRYDOCK_MODS_DIR override and platform defaults', () => {
    expect(managedModsDir({ DRYDOCK_MODS_DIR: 'C:\\custom\\mods' }, 'win32')).toBe('C:\\custom\\mods');
    expect(managedModsDir({ LOCALAPPDATA: 'C:\\Local' }, 'win32')).toBe(join('C:\\Local', 'Drydock', 'mods'));
    expect(managedModsDir({ XDG_DATA_HOME: '/xdg' }, 'linux')).toBe(join('/xdg', 'drydock', 'mods'));
  });

  it('strictly accepts only RFC1918 IPv4 addresses', () => {
    expect(isRfc1918Ipv4('10.0.0.1')).toBe(true);
    expect(isRfc1918Ipv4('172.16.0.5')).toBe(true);
    expect(isRfc1918Ipv4('172.31.255.254')).toBe(true);
    expect(isRfc1918Ipv4('192.168.1.42')).toBe(true);
    expect(isRfc1918Ipv4('172.15.0.1')).toBe(false);
    expect(isRfc1918Ipv4('172.32.0.1')).toBe(false);
    expect(isRfc1918Ipv4('8.8.8.8')).toBe(false);
    expect(isRfc1918Ipv4('127.0.0.1')).toBe(false);
    expect(isRfc1918Ipv4('192.168.1.1:8080')).toBe(false);
    expect(isRfc1918Ipv4('192.168.1.0/24')).toBe(false);
    expect(isRfc1918Ipv4('192.168.01.1')).toBe(false);
  });

  it('persists off[], servers[], and options{} and rejects non-RFC1918 servers', async () => {
    const dir = await makeTemp('drydock-settings-');
    expect(await readManagedSettings(dir)).toEqual({ off: [], servers: [], options: {} });
    await writeManagedSettings(
      { off: ['radar'], servers: ['192.168.1.10', '10.2.3.4'], options: { radar: { names: 'off' } } },
      dir,
    );
    expect(await readManagedSettings(dir)).toEqual({
      off: ['radar'],
      servers: ['192.168.1.10', '10.2.3.4'],
      options: { radar: { names: 'off' } },
    });
    await expect(writeManagedSettings({ off: [], servers: ['1.2.3.4'], options: {} }, dir)).rejects.toThrow();
  });
});

describe('API 1.1 manifest rules and zip install', () => {
  afterEach(async () => {
    while (dirs.length > 0) await rm(dirs.pop()!, { recursive: true, force: true });
  });

  it('accepts assets packs and native_linux while rejecting reserved and hyphenated IDs', () => {
    const okAssets = readManifest(JSON.stringify(manifestBase({ id: 'voicepack', kind: 'assets', pack_type: 'voice', native: null, native_linux: null, preview: null, uses: [] })));
    expect(typeof okAssets).toBe('object');

    const okLinux = readManifest(JSON.stringify(manifestBase({ id: 'linux-mod', native: null, native_linux: 'mod.so', uses: ['audio', 'lights', 'parts', 'effects', 'packs'] })));
    expect(typeof okLinux).toBe('object');

    expect(typeof readManifest(JSON.stringify(manifestBase({ id: 'bad-rig', kind: 'assets', pack_type: 'models', native: null })))).toBe('string');
    expect(typeof readManifest(JSON.stringify(manifestBase({ id: 'anim', displays: [{ kind: 'status', hologram: false }] })))).toBe('string');
    expect(typeof readManifest(JSON.stringify(manifestBase({ id: 'light', pack_type: 'displays', kind: 'assets', native: null })))).toBe('string');
    expect(typeof readManifest(JSON.stringify(manifestBase({ id: 'model', displays: [{ kind: 'status', hologram: false }] })))).toBe('string');
  });

  it('rejects zip-slip, absolute paths, and symlinks', () => {
    expect(() => parseZipArchive(makeZip([{ name: '../evil.dll', data: Buffer.from('x') }]))).toThrow();
    expect(() => parseZipArchive(makeZip([{ name: '/abs.dll', data: Buffer.from('x') }]))).toThrow();
    expect(() => parseZipArchive(makeZip([{ name: 'link', data: Buffer.from('x'), externalAttrs: 0o120777 << 16 }]))).toThrow();
  });

  it('installs a signed archive atomically and lists/removes it cleanly', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const dir = await makeTemp('drydock-install-');
    const dll = Buffer.from('MZ-test');
    const manifest = manifestBase({ id: 'clean-mod', files: { 'test.dll': sha256(dll) } });
    const manifestBytes = Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`, 'utf8');
    const sig = `${sign('sha256', manifestBytes, { key: privateKey, dsaEncoding: 'ieee-p1363' }).toString('base64')}\n`;

    const zip = makeZip([
      { name: 'clean-mod/mod.json', data: manifestBytes },
      { name: 'clean-mod/mod.sig', data: Buffer.from(sig, 'utf8') },
      { name: 'clean-mod/test.dll', data: dll },
    ]);

    await expect(installArchive(zip, '0'.repeat(64), { managedDir: dir, publicKey: publicHex })).rejects.toThrow(/SHA-256/);
    const installedId = await installArchive(zip, sha256(zip), { managedDir: dir, publicKey: publicHex, requireSigned: true });
    expect(installedId).toBe('clean-mod');

    const listed = await listManagedMods(dir, publicHex);
    expect(listed.length).toBe(1);
    expect(listed[0]?.signed).toBe(true);
    expect(listed[0]?.enabled).toBe(true);

    await removeManagedMod('clean-mod', dir);
    expect(await listManagedMods(dir, publicHex)).toEqual([]);
  });

  it('appends and rotates mods.log once it exceeds 512 KB', async () => {
    const dir = await makeTemp('drydock-log-');
    const chunk = 'x'.repeat(1600);
    for (let i = 0; i < 360; i++) {
      await appendModsLog(`line-${i} ${chunk}`, dir);
    }
    const st = await readFile(join(dir, 'mods.log'), 'utf8');
    expect(Buffer.byteLength(st, 'utf8')).toBeLessThanOrEqual(512 * 1024);
    expect(st).toContain('line-359 ');
    expect(st).not.toContain('line-0 ');
  });
});

describe('PE/ELF readiness and Play with Mods launcher', () => {
  afterEach(async () => {
    while (dirs.length > 0) await rm(dirs.pop()!, { recursive: true, force: true });
  });

  it('reads PE TimeDateStamp and ELF GNU_BUILD_ID read-only', async () => {
    const dir = await makeTemp('drydock-builds-');
    const pePath = join(dir, 'OpenShores.exe');
    await writeFile(pePath, makeFakePe(0x6b1c95ad));
    const pe = await readClientBuild(pePath);
    expect(pe.platform).toBe('win32');
    expect(pe.stampOrBuildId).toBe('0x6B1C95AD');
    expect(checkBuildSupported(pe, ['0x6b1aef11', '0x6b1c95ad'])).toBe(true);
    expect(checkBuildSupported(pe, ['0x6b1aef11'])).toBe(false);

    const elfPath = join(dir, 'OpenShores');
    const buildId = 'ba9aed75302ada88c939d7b7730de68d6613ea6f';
    await writeFile(elfPath, makeFakeElf64(buildId));
    const elf = await readClientBuild(elfPath);
    expect(elf.platform).toBe('linux');
    expect(elf.stampOrBuildId).toBe(buildId);
    expect(checkBuildSupported(elf, [buildId])).toBe(true);
  });

  it('refuses unsupported hook builds, sets Qt env vars, and never writes into client dir', async () => {
    const root = await makeTemp('drydock-launch-');
    const clientDir = join(root, 'client');
    const managedDir = join(root, 'managed');
    await mkdir(clientDir, { recursive: true });
    await mkdir(join(managedDir, 'plugins', 'generic'), { recursive: true });
    const exePath = join(clientDir, 'OpenShores.exe');
    await writeFile(exePath, makeFakePe(0x6b1c95ad));
    await writeFile(join(managedDir, 'plugins', 'generic', 'drydockmods.dll'), Buffer.from('MZ'));

    const beforeFiles = await readdir(clientDir);
    let spawnedEnv: NodeJS.ProcessEnv | undefined;
    const fakeSpawn = (_cmd: string, _args: readonly string[], opts: { env?: NodeJS.ProcessEnv }) => {
      spawnedEnv = opts.env;
      return { unref: () => undefined };
    };

    const refused = await launchWithMods({
      clientBinaryPath: exePath,
      managedDir,
      platform: 'win32',
      supportedBuilds: ['0x6B1AEF11'],
      spawn: fakeSpawn,
    });
    expect(refused.launched).toBe(false);
    expect(refused.unsupportedBuild).toBe(true);

    const plain = await launchWithMods({
      clientBinaryPath: exePath,
      managedDir,
      platform: 'win32',
      supportedBuilds: ['0x6B1AEF11'],
      allowWithoutMods: true,
      spawn: fakeSpawn,
    });
    expect(plain.launched).toBe(true);
    expect(plain.withMods).toBe(false);
    expect(spawnedEnv?.['QT_QPA_GENERIC_PLUGINS']).toBeUndefined();

    const ok = await launchWithMods({
      clientBinaryPath: exePath,
      managedDir,
      libraryHookDir: 'C:\\hook',
      platform: 'win32',
      supportedBuilds: ['0x6B1C95AD'],
      spawn: fakeSpawn,
    });
    expect(ok.launched).toBe(true);
    expect(ok.withMods).toBe(true);
    expect(spawnedEnv?.['QT_QPA_GENERIC_PLUGINS']).toBe('drydockmods');
    expect(spawnedEnv?.['DRYDOCK_MODS_DIR']).toBe(managedDir);
    expect(spawnedEnv?.['DRYDOCK_LIBRARY_HOOK_DIR']).toBe('C:\\hook');
    expect(await readdir(clientDir)).toEqual(beforeFiles);

    const built = buildLaunchEnv({ QT_PLUGIN_PATH: '/sys/plugins' }, { managedDir: '/mods', platform: 'linux' });
    expect(built['QT_PLUGIN_PATH']).toBe(`${join('/mods', 'plugins')}:/sys/plugins`);
    expect(await readFile(exePath)).toBeDefined();
  });

  it('lists kit, managed, and flat dev mods with source labels and respects off list', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const kit = await makeTemp('drydock-lm-kit-');
    const store = await makeTemp('drydock-lm-store-');
    const flat = await makeTemp('drydock-lm-flat-');
    await mkdir(join(store, 'mods'), { recursive: true });
    await mkdir(join(flat, 'plugins'), { recursive: true });

    const writePack = async (root: string, id: string, name: string) => {
      const dir = join(root, id);
      await mkdir(dir, { recursive: true });
      const bin = Buffer.from('MZ-stub');
      await writeFile(join(dir, 'mod.dll'), bin);
      const manifest = manifestBase({ id, name, native: 'mod.dll', files: { 'mod.dll': sha256(bin) } });
      const raw = Buffer.from(JSON.stringify(manifest), 'utf8');
      await writeFile(join(dir, 'mod.json'), raw);
      const sig = sign('sha256', raw, { key: privateKey, dsaEncoding: 'ieee-p1363' });
      await writeFile(join(dir, 'mod.sig'), sig.toString('base64'), 'utf8');
    };

    await writePack(kit, 'alpha-mod', 'Alpha Kit');
    await writePack(kit, 'shared-mod', 'Shared Kit');
    await writePack(join(store, 'mods'), 'shared-mod', 'Shared Managed');
    await writePack(flat, 'dev-mod', 'Dev Flat');
    await writeManagedSettings({ off: ['alpha-mod'], servers: [], options: {} }, store);

    const listed = await listManagedMods(store, publicHex, { kit, flat });
    const byId = new Map(listed.map((m) => [m.id, m]));
    expect([...byId.keys()].sort()).toEqual(['alpha-mod', 'dev-mod', 'shared-mod']);
    expect(byId.get('alpha-mod')?.source).toBe('kit');
    expect(byId.get('alpha-mod')?.enabled).toBe(false);
    expect(byId.get('shared-mod')?.source).toBe('managed');
    expect(byId.get('shared-mod')?.manifest?.name).toBe('Shared Managed');
    expect(byId.get('shared-mod')?.enabled).toBe(true);
    expect(byId.get('dev-mod')?.source).toBe('dev');
    expect(byId.get('dev-mod')?.enabled).toBe(true);
  });

  it('keeps Tools > Mods enabled on empty start windows and disabled when a question is up', () => {
    const findModsItem = (empty: boolean, questionUp: boolean) => {
      const menus = menuTemplate({
        platform: 'win32',
        dev: false,
        command: () => undefined,
        keymap: KEYMAP,
        clip: false,
        empty,
        questionUp,
        openModsManager: () => undefined,
      });
      const tools = menus.find((m) => m.label === TEXT.menu.tools);
      const sub = (tools?.submenu ?? []) as Electron.MenuItemConstructorOptions[];
      return sub.find((item) => item.label === `${TEXT.modsManager.title}…`);
    };

    expect(findModsItem(true, false)?.enabled).not.toBe(false);
    expect(findModsItem(false, false)?.enabled).not.toBe(false);
    expect(findModsItem(true, true)?.enabled).toBe(false);
    expect(findModsItem(false, true)?.enabled).toBe(false);
  });

  it('persists devFolders in mods.json and omits the key when empty', async () => {
    const dir = await makeTemp('drydock-devfolders-');
    await writeManagedSettings({ off: [], servers: [], options: {}, devFolders: ['C:\\dev\\mod-a', 'C:\\dev\\mod-b', 'C:\\dev\\mod-a'] }, dir);
    const read = await readManagedSettings(dir);
    expect(read.devFolders).toEqual(['C:\\dev\\mod-a', 'C:\\dev\\mod-b']);

    await writeManagedSettings({ off: [], servers: [], options: {}, devFolders: [] }, dir);
    const empty = await readManagedSettings(dir);
    expect(empty).toEqual({ off: [], servers: [], options: {} });
    expect('devFolders' in empty).toBe(false);
  });

  it('caches original archive bytes on installArchive and falls back to deterministic zip for manual folders', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const dir = await makeTemp('drydock-cache-');
    const wav = Buffer.from('RIFF-voice');
    const manifest = manifestBase({
      id: 'voicepack',
      kind: 'assets',
      pack_type: 'voice',
      native: null,
      preview: null,
      uses: [],
      files: { 'hello.wav': sha256(wav) },
    });
    const manifestBytes = Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`, 'utf8');
    const sig = `${sign('sha256', manifestBytes, { key: privateKey, dsaEncoding: 'ieee-p1363' }).toString('base64')}\n`;
    const zip = makeZip([
      { name: 'voicepack/mod.json', data: manifestBytes },
      { name: 'voicepack/mod.sig', data: Buffer.from(sig, 'utf8') },
      { name: 'voicepack/hello.wav', data: wav },
    ]);

    await installArchive(zip, sha256(zip), { managedDir: dir, publicKey: publicHex });
    const cachedBytes = await readFile(archiveCachePath('voicepack', '1.1.0', dir));
    expect(sha256(cachedBytes)).toBe(sha256(zip));

    const gotCached = await readOrBuildPackArchive('voicepack', '1.1.0', dir);
    expect(gotCached?.cached).toBe(true);
    expect(gotCached?.sha256).toBe(sha256(zip));

    // Manually placed pack without cache falls back to deterministic zip and caches it.
    const manualId = 'manualpack';
    const manualDir = join(dir, 'mods', manualId);
    await mkdir(manualDir, { recursive: true });
    const manualManifest = manifestBase({
      id: manualId,
      kind: 'assets',
      pack_type: 'klaxon',
      native: null,
      preview: null,
      uses: [],
      files: { 'alarm.wav': sha256(wav) },
    });
    await writeFile(join(manualDir, 'mod.json'), JSON.stringify(manualManifest, null, 2), 'utf8');
    await writeFile(join(manualDir, 'alarm.wav'), wav);

    const built1 = await readOrBuildPackArchive(manualId, '1.1.0', dir);
    expect(built1?.cached).toBe(false);
    expect(built1?.sha256).toBe(sha256(buildDeterministicZip({
      'alarm.wav': wav,
      'mod.json': new Uint8Array(await readFile(join(manualDir, 'mod.json'))),
    })));
    const built2 = await readOrBuildPackArchive(manualId, '1.1.0', dir);
    expect(built2?.cached).toBe(true);
    expect(built2?.sha256).toBe(built1?.sha256);
  });

  it('validateDevFolder reports ok, unsigned, and actionable errors for hashes, displays.json, models.json, and API version', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const root = await makeTemp('drydock-validate-dev-');

    // Unsigned valid display pack
    const unsignedDir = join(root, 'hudpack');
    await mkdir(unsignedDir, { recursive: true });
    const displays = Buffer.from(JSON.stringify({
      displays: [{
        kind: 'status',
        name: 'Status',
        hologram: false,
        background: '000000',
        looks: [{ id: 0, name: 'Default', primary: '00ffaa', accent: 'ffffff', warn: 'ffaa00', crit: 'ff0033', bg: '001111', text: 'ffffff' }],
        widgets: [{ type: 'label', x: 0, y: 0, w: 1, h: 0.2, text: '{hull_pct}' }],
      }],
    }), 'utf8');
    const dispManifest = manifestBase({
      id: 'hudpack',
      kind: 'assets',
      pack_type: 'displays',
      native: null,
      preview: null,
      uses: [],
      files: { 'displays.json': sha256(displays) },
    });
    const dispManifestBytes = Buffer.from(JSON.stringify(dispManifest, null, 2), 'utf8');
    await writeFile(join(unsignedDir, 'mod.json'), dispManifestBytes);
    await writeFile(join(unsignedDir, 'displays.json'), displays);

    const unsignedRes = await validateDevFolder(unsignedDir, publicHex);
    expect(unsignedRes.status).toBe('unsigned');
    expect(unsignedRes.id).toBe('hudpack');
    expect(unsignedRes.errors).toEqual([]);

    // Sign it -> ok
    const sig = `${sign('sha256', dispManifestBytes, { key: privateKey, dsaEncoding: 'ieee-p1363' }).toString('base64')}\n`;
    await writeFile(join(unsignedDir, 'mod.sig'), sig, 'utf8');
    const okRes = await validateDevFolder(unsignedDir, publicHex);
    expect(okRes.status).toBe('ok');
    expect(okRes.errors).toEqual([]);

    // Tamper displays.json with hyphenated kind + wrong hash + extra file
    const badDisplays = Buffer.from(JSON.stringify({
      displays: [{
        kind: 'bad-kind',
        name: 'Bad',
        hologram: false,
        background: '000000',
        looks: [{ primary: '00ffaa', accent: 'ffffff', warn: 'ffaa00', crit: 'ff0033', bg: '001111' }],
        widgets: [],
      }],
    }), 'utf8');
    await writeFile(join(unsignedDir, 'displays.json'), badDisplays);
    await writeFile(join(unsignedDir, 'extra.txt'), 'stray');
    const errRes = await validateDevFolder(unsignedDir, publicHex);
    expect(errRes.status).toBe('error');
    expect(errRes.errors.some((e) => e.includes('SHA-256 mismatch'))).toBe(true);
    expect(errRes.errors.some((e) => e.includes('Unlisted file'))).toBe(true);
    expect(errRes.errors.some((e) => e.includes('displays.json'))).toBe(true);

    // Unsupported API version
    const apiDir = join(root, 'future-mod');
    await mkdir(apiDir, { recursive: true });
    const bin = Buffer.from('MZ');
    await writeFile(join(apiDir, 'mod.dll'), bin);
    await writeFile(join(apiDir, 'mod.json'), JSON.stringify(manifestBase({
      id: 'future-mod',
      api: [2, 0],
      native: 'mod.dll',
      files: { 'mod.dll': sha256(bin) },
    })));
    const apiRes = await validateDevFolder(apiDir, publicHex);
    expect(apiRes.status).toBe('error');
    expect(apiRes.errors.some((e) => e.includes('API 2.0'))).toBe(true);
  });

  it('ensureBundledHook installs with loader.json, upgrades legacy/older/dev-rebuilt loaders, and never downgrades catalog loaders', async () => {
    const root = await makeTemp('drydock-hook-seed-');
    const managedDir = join(root, 'managed');
    const bundledDir = join(root, 'bundled');
    const bundledPluginDir = join(bundledDir, 'plugins', 'generic');
    await mkdir(bundledPluginDir, { recursive: true });

    const writeBundled = async (version: string | null, bytes: Buffer) => {
      await writeFile(join(bundledPluginDir, 'drydockmods.dll'), bytes);
      const sidecar = join(bundledDir, 'loader.json');
      if (version === null) {
        await rm(sidecar, { force: true });
      } else {
        await writeFile(
          sidecar,
          JSON.stringify({ version, api: [1, 2], sha256: { 'drydockmods.dll': sha256(bytes) } }),
          'utf8',
        );
      }
    };

    // 1. First-run install writes binary + loader.json
    const v100Bytes = Buffer.from('MZ-bundled-1.0.0');
    await writeBundled('1.0.0', v100Bytes);
    expect(await ensureBundledHook(managedDir, undefined, 'win32')).toBe(false);
    expect(await readInstalledHookVersion(managedDir, 'win32')).toBeNull();
    expect(await ensureBundledHook(managedDir, bundledDir, 'win32')).toBe(true);
    expect(await readFile(hookPluginPath(managedDir, 'win32'))).toEqual(v100Bytes);
    expect(await readInstalledHookMeta(managedDir, 'win32')).toEqual({
      version: '1.0.0',
      sha256: sha256(v100Bytes),
      source: 'bundled',
    });
    expect(await readInstalledHookVersion(managedDir, 'win32')).toBe('1.0.0');

    // 2. Upgrades legacy pre-versioned loader (no loader.json) when SHA-256 differs
    const legacyBytes = Buffer.from('MZ-legacy-pre-versioned');
    await writeFile(hookPluginPath(managedDir, 'win32'), legacyBytes);
    await rm(installedHookMetaPath(managedDir), { force: true });
    expect(await readInstalledHookMeta(managedDir, 'win32')).toBeNull();
    expect(await ensureBundledHook(managedDir, bundledDir, 'win32')).toBe(true);
    expect(await readFile(hookPluginPath(managedDir, 'win32'))).toEqual(v100Bytes);
    expect(await readInstalledHookVersion(managedDir, 'win32')).toBe('1.0.0');

    // 3. Upgrades older bundled version (1.0.0 -> 1.1.2)
    const v112Bytes = Buffer.from('MZ-bundled-1.1.2-build1');
    await writeBundled('1.1.2', v112Bytes);
    expect(await ensureBundledHook(managedDir, bundledDir, 'win32')).toBe(true);
    expect(await readFile(hookPluginPath(managedDir, 'win32'))).toEqual(v112Bytes);
    expect(await readInstalledHookMeta(managedDir, 'win32')).toEqual({
      version: '1.1.2',
      sha256: sha256(v112Bytes),
      source: 'bundled',
    });

    // 4. Upgrades same-version bundled dev rebuild (source === 'bundled', same version, new SHA-256)
    const v112RebuildBytes = Buffer.from('MZ-bundled-1.1.2-dev-rebuild');
    await writeBundled('1.1.2', v112RebuildBytes);
    expect(await ensureBundledHook(managedDir, bundledDir, 'win32')).toBe(true);
    expect(await readFile(hookPluginPath(managedDir, 'win32'))).toEqual(v112RebuildBytes);
    expect(await readInstalledHookMeta(managedDir, 'win32')).toEqual({
      version: '1.1.2',
      sha256: sha256(v112RebuildBytes),
      source: 'bundled',
    });

    // 5. NEVER downgrades a newer catalog-installed loader (1.2.0 catalog vs 1.1.2 bundled)
    const catalogV120Bytes = Buffer.from('MZ-catalog-1.2.0');
    const catalogInstall = await installHookRelease(
      {
        version: '1.2.0',
        sha256: sha256(catalogV120Bytes),
        size: catalogV120Bytes.byteLength,
        url: 'https://example.invalid/drydockmods-1.2.0.dll',
        supported_builds: ['0x6B1C95AD'],
      },
      catalogV120Bytes,
      managedDir,
      'win32',
    );
    expect(catalogInstall.ok).toBe(true);
    expect(await readInstalledHookMeta(managedDir, 'win32')).toEqual({
      version: '1.2.0',
      sha256: sha256(catalogV120Bytes),
      source: 'catalog',
    });

    expect(await ensureBundledHook(managedDir, bundledDir, 'win32')).toBe(true);
    expect(await readFile(hookPluginPath(managedDir, 'win32'))).toEqual(catalogV120Bytes);
    expect(await readInstalledHookMeta(managedDir, 'win32')).toEqual({
      version: '1.2.0',
      sha256: sha256(catalogV120Bytes),
      source: 'catalog',
    });

    // Also does not overwrite a same-version catalog-installed loader
    const bundledV120Bytes = Buffer.from('MZ-bundled-1.2.0-different-build');
    await writeBundled('1.2.0', bundledV120Bytes);
    expect(await ensureBundledHook(managedDir, bundledDir, 'win32')).toBe(true);
    expect(await readFile(hookPluginPath(managedDir, 'win32'))).toEqual(catalogV120Bytes);
    expect(await readInstalledHookMeta(managedDir, 'win32')).toEqual({
      version: '1.2.0',
      sha256: sha256(catalogV120Bytes),
      source: 'catalog',
    });
  });

  it('installHookRelease verifies size and SHA-256, writes catalog loader.json, and refuses tampered bytes', async () => {
    const root = await makeTemp('drydock-hook-update-');
    const managedDir = join(root, 'managed');
    const oldBytes = Buffer.from('MZ-old');
    await mkdir(join(managedDir, 'plugins', 'generic'), { recursive: true });
    await writeFile(hookPluginPath(managedDir, 'win32'), oldBytes);

    const newBytes = Buffer.from('MZ-new-release');
    const release = {
      version: '1.1.0',
      sha256: sha256(newBytes),
      size: newBytes.byteLength,
      url: 'https://example.invalid/drydockmods.dll',
      supported_builds: ['0x6B1C95AD'],
    };

    const badSize = await installHookRelease(release, Buffer.from('MZ'), managedDir, 'win32');
    expect(badSize.ok).toBe(false);
    expect(await readFile(hookPluginPath(managedDir, 'win32'))).toEqual(oldBytes);

    const badHash = await installHookRelease(release, Buffer.from('MZ-wrong-bytes'), managedDir, 'win32');
    expect(badHash.ok).toBe(false);
    expect(await readFile(hookPluginPath(managedDir, 'win32'))).toEqual(oldBytes);

    const ok = await installHookRelease(release, newBytes, managedDir, 'win32');
    expect(ok.ok).toBe(true);
    expect(ok.sha256).toBe(release.sha256);
    expect(await readFile(hookPluginPath(managedDir, 'win32'))).toEqual(newBytes);
    expect(await readInstalledHookMeta(managedDir, 'win32')).toEqual({
      version: '1.1.0',
      sha256: release.sha256,
      source: 'catalog',
    });
  });

  it('installArchive blocks downgrades by default, allows allowDowngrade, and cleans up superseded archive cache on upgrade', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const dir = await makeTemp('drydock-archive-ver-');

    const makeSignedZip = (version: string, payload: string) => {
      const dll = Buffer.from(payload);
      const manifest = manifestBase({ id: 'ver-mod', version, files: { 'test.dll': sha256(dll) } });
      const manifestBytes = Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`, 'utf8');
      const sig = `${sign('sha256', manifestBytes, { key: privateKey, dsaEncoding: 'ieee-p1363' }).toString('base64')}\n`;
      return makeZip([
        { name: 'ver-mod/mod.json', data: manifestBytes },
        { name: 'ver-mod/mod.sig', data: Buffer.from(sig, 'utf8') },
        { name: 'ver-mod/test.dll', data: dll },
      ]);
    };

    const zip110 = makeSignedZip('1.1.0', 'MZ-1.1.0');
    const zip120 = makeSignedZip('1.2.0', 'MZ-1.2.0');

    await installArchive(zip110, sha256(zip110), { managedDir: dir, publicKey: publicHex, requireSigned: true });
    expect(await readFile(archiveCachePath('ver-mod', '1.1.0', dir))).toBeDefined();

    // Upgrade 1.1.0 -> 1.2.0 removes superseded 1.1.0 cache file and keeps 1.2.0
    await installArchive(zip120, sha256(zip120), { managedDir: dir, publicKey: publicHex, requireSigned: true });
    expect(await readFile(archiveCachePath('ver-mod', '1.2.0', dir))).toBeDefined();
    await expect(readFile(archiveCachePath('ver-mod', '1.1.0', dir))).rejects.toThrow();

    // Downgrade 1.2.0 -> 1.1.0 is blocked by default
    await expect(
      installArchive(zip110, sha256(zip110), { managedDir: dir, publicKey: publicHex, requireSigned: true }),
    ).rejects.toThrow('Cannot downgrade "ver-mod" from v1.2.0 to v1.1.0');
    const stillNew = await listManagedMods(dir, publicHex);
    expect(stillNew[0]?.manifest?.version).toBe('1.2.0');

    // Downgrade succeeds when allowDowngrade: true
    await installArchive(zip110, sha256(zip110), {
      managedDir: dir,
      publicKey: publicHex,
      requireSigned: true,
      allowDowngrade: true,
    });
    const downgraded = await listManagedMods(dir, publicHex);
    expect(downgraded[0]?.manifest?.version).toBe('1.1.0');
  });

  it('installCatalogEntry validates HTTPS, size, SHA-256, and signature before installing or upgrading', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const dir = await makeTemp('drydock-catalog-install-');

    const makeSignedZip = (version: string, payload: string, includeSig = true) => {
      const dll = Buffer.from(payload);
      const manifest = manifestBase({ id: 'cat-mod', version, files: { 'test.dll': sha256(dll) } });
      const manifestBytes = Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`, 'utf8');
      const entries = [
        { name: 'cat-mod/mod.json', data: manifestBytes },
        { name: 'cat-mod/test.dll', data: dll },
      ];
      if (includeSig) {
        const sig = `${sign('sha256', manifestBytes, { key: privateKey, dsaEncoding: 'ieee-p1363' }).toString('base64')}\n`;
        entries.push({ name: 'cat-mod/mod.sig', data: Buffer.from(sig, 'utf8') });
      }
      return makeZip(entries);
    };

    const zip100 = makeSignedZip('1.0.0', 'MZ-cat-1.0.0');
    const zip110 = makeSignedZip('1.1.0', 'MZ-cat-1.1.0');
    const unsignedZip = makeSignedZip('1.2.0', 'MZ-cat-1.2.0', false);

    const makeEntry = (over: Partial<CuratedIndexEntry> = {}): CuratedIndexEntry => ({
      id: 'cat-mod',
      name: 'Catalog Mod',
      description: 'Signed catalog test mod.',
      kind: 'mod',
      version: '1.0.0',
      api: [1, 1],
      sha256: sha256(zip100),
      size: zip100.byteLength,
      url: 'https://example.invalid/cat-mod-1.0.0.zip',
      uses: [],
      preview: false,
      ...over,
    });

    // Rejects non-HTTPS
    const nonHttps = await installCatalogEntry(makeEntry({ url: 'http://example.invalid/cat-mod.zip' }), {
      managedDir: dir,
      publicKey: publicHex,
      fetchBytes: async () => zip100,
    });
    expect(nonHttps.ok).toBe(false);
    expect(nonHttps.reason).toContain('HTTPS');

    // Rejects invalid size / fetched size mismatch
    const badMetaSize = await installCatalogEntry(makeEntry({ size: 0 }), {
      managedDir: dir,
      publicKey: publicHex,
      fetchBytes: async () => zip100,
    });
    expect(badMetaSize.ok).toBe(false);

    const sizeMismatch = await installCatalogEntry(makeEntry({ size: zip100.byteLength + 10 }), {
      managedDir: dir,
      publicKey: publicHex,
      fetchBytes: async () => zip100,
    });
    expect(sizeMismatch.ok).toBe(false);
    expect(sizeMismatch.reason).toContain('size mismatch');

    // Rejects SHA-256 mismatch
    const shaMismatch = await installCatalogEntry(makeEntry({ sha256: 'f'.repeat(64) }), {
      managedDir: dir,
      publicKey: publicHex,
      fetchBytes: async () => zip100,
    });
    expect(shaMismatch.ok).toBe(false);
    expect(shaMismatch.reason).toContain('SHA-256');

    // Rejects unsigned zip even when SHA-256 matches
    const unsignedRes = await installCatalogEntry(
      makeEntry({ version: '1.2.0', sha256: sha256(unsignedZip), size: unsignedZip.byteLength }),
      { managedDir: dir, publicKey: publicHex, fetchBytes: async () => unsignedZip },
    );
    expect(unsignedRes.ok).toBe(false);
    expect(unsignedRes.reason).toContain('unsigned');

    // Installs valid signed zip cleanly
    const installed = await installCatalogEntry(makeEntry(), {
      managedDir: dir,
      publicKey: publicHex,
      fetchBytes: async () => zip100,
    });
    expect(installed).toEqual({ ok: true, id: 'cat-mod', version: '1.0.0' });

    // Upgrades cleanly and returns previousVersion
    const upgraded = await installCatalogEntry(
      makeEntry({
        version: '1.1.0',
        sha256: sha256(zip110),
        size: zip110.byteLength,
        url: 'https://example.invalid/cat-mod-1.1.0.zip',
      }),
      { managedDir: dir, publicKey: publicHex, fetchBytes: async () => zip110 },
    );
    expect(upgraded).toEqual({ ok: true, id: 'cat-mod', version: '1.1.0', previousVersion: '1.0.0' });
    const listed = await listManagedMods(dir, publicHex);
    expect(listed[0]?.manifest?.version).toBe('1.1.0');
  });

  it('ModsManagerDialog renders hookVersion and Install / Update / Installed states across Installed and Catalog tabs', async () => {
    const dom = installFakeDom();
    try {
      const installCatalogEntrySpy = vi.fn(async (id: string) => ({
        ok: true,
        id,
        version: id === 'outdated-mod' ? '1.2.0' : '1.0.0',
        ...(id === 'outdated-mod' ? { previousVersion: '1.1.0' } : {}),
      }));

      const statusData: ModManagerStatus = {
        managedDir: 'C:\\mods',
        hookInstalled: true,
        hookFile: 'drydockmods.dll',
        hookVersion: '1.1.2',
        hookSha256: 'a'.repeat(64),
        hookUpdateVersion: null,
        clientBinaryPath: null,
        clientBuild: null,
        buildSupported: null,
        installed: [
          {
            id: 'outdated-mod',
            manifest: manifestBase({ id: 'outdated-mod', name: 'Outdated Mod', version: '1.1.0' }),
            signed: true,
            broken: null,
            enabled: true,
            options: {},
            source: 'managed',
          },
          {
            id: 'current-mod',
            manifest: manifestBase({ id: 'current-mod', name: 'Current Mod', version: '2.0.0' }),
            signed: true,
            broken: null,
            enabled: true,
            options: {},
            source: 'managed',
          },
        ],
        servers: [],
        logLines: [],
      };

      const catalogData: ModCatalogView = {
        updated: '2026-04-01',
        hookVersion: '1.1.2',
        supportedBuilds: [],
        entries: [
          {
            id: 'fresh-mod',
            name: 'Fresh Mod',
            description: 'Not yet installed.',
            kind: 'mod',
            version: '1.0.0',
            sha256: 'b'.repeat(64),
            size: 1024,
            url: 'https://example.invalid/fresh-mod.zip',
            uses: ['ship'],
            preview: true,
          },
          {
            id: 'outdated-mod',
            name: 'Outdated Mod',
            description: 'Has newer catalog version.',
            kind: 'mod',
            version: '1.2.0',
            sha256: 'c'.repeat(64),
            size: 2048,
            url: 'https://example.invalid/outdated-mod.zip',
            uses: [],
            preview: false,
          },
          {
            id: 'current-mod',
            name: 'Current Mod',
            description: 'Already up to date.',
            kind: 'mod',
            version: '2.0.0',
            sha256: 'd'.repeat(64),
            size: 2048,
            url: 'https://example.invalid/current-mod.zip',
            uses: [],
            preview: false,
          },
        ],
      };

      const bridge: ModsBridge = {
        status: async () => statusData,
        catalog: async () => catalogData,
        install: async () => ({ ok: true }),
        installCatalogEntry: installCatalogEntrySpy,
        remove: async () => ({ ok: true }),
        setEnabled: async () => ({ ok: true }),
        setOption: async () => ({ ok: true }),
        setServers: async () => ({ ok: true }),
        launch: async () => ({ launched: true }),
        inspectSoh: async () => [],
        installSohPacks: async () => ({ ok: true, installed: [] }),
        openLog: async () => ({ ok: true }),
      };

      const dlg = new ModsManagerDialog(bridge);
      dlg.open();
      await dlg.refresh();

      // Hook version appears in the status badge
      const launchBarText = dom.body.querySelector('.mods-launch-bar')?.text() ?? '';
      expect(launchBarText).toContain(`${TEXT.modsManager.launch.hookReady} (v1.1.2)`);

      // Installed tab: outdated-mod gets Update v1.2.0 button; current-mod does not
      const installedUpdateBtns = dom.body.querySelectorAll('[data-action="update-catalog-mod"]');
      expect(installedUpdateBtns).toHaveLength(1);
      expect(installedUpdateBtns[0]?.textContent).toBe('Update v1.2.0');
      expect(installedUpdateBtns[0]?.dataset['modId']).toBe('outdated-mod');

      // Switch to Catalog tab
      const catalogTabBtn = dom.body.querySelector('[data-tab="catalog"]');
      expect(catalogTabBtn).not.toBeNull();
      catalogTabBtn!.click();

      const installBtn = dom.body.querySelector('[data-action="install-catalog-mod"]');
      expect(installBtn).not.toBeNull();
      expect(installBtn!.textContent).toBe('Install (v1.0.0)');
      expect(installBtn!.dataset['modId']).toBe('fresh-mod');

      const catalogUpdateBtn = dom.body.querySelector('[data-action="update-catalog-mod"]');
      expect(catalogUpdateBtn).not.toBeNull();
      expect(catalogUpdateBtn!.textContent).toBe('Update (1.1.0 → 1.2.0)');
      expect(catalogUpdateBtn!.dataset['modId']).toBe('outdated-mod');

      const bodyText = dom.body.querySelector('.mods-body')?.text() ?? '';
      expect(bodyText).toContain('Installed (v2.0.0)');

      // Clicking Install and Update invokes bridge.installCatalogEntry with the entry ID
      installBtn!.click();
      await Promise.resolve();
      expect(installCatalogEntrySpy).toHaveBeenCalledWith('fresh-mod');

      catalogUpdateBtn!.click();
      await Promise.resolve();
      expect(installCatalogEntrySpy).toHaveBeenCalledWith('outdated-mod');

      dlg.close();
    } finally {
      dom.restore();
    }
  });

  it('detectDefaultClientBinary finds default win32/linux installs and persists clientBinaryPath', async () => {
    const root = await makeTemp('drydock-client-detect-');
    const winLocal = join(root, 'local');
    const winExe = join(winLocal, 'OpenShores', 'OpenShores.exe');
    await mkdir(join(winLocal, 'OpenShores'), { recursive: true });
    await writeFile(winExe, Buffer.from('MZ'));
    const foundWin = await detectDefaultClientBinary(
      { LOCALAPPDATA: winLocal, ProgramFiles: join(root, 'pf') },
      'win32',
      join(root, 'home'),
    );
    expect(foundWin).toBe(winExe);

    const linuxHome = join(root, 'lhome');
    const linuxBin = join(linuxHome, 'OpenShores', 'OpenShores');
    await mkdir(join(linuxHome, 'OpenShores'), { recursive: true });
    await writeFile(linuxBin, Buffer.from('ELF'));
    const foundLinux = await detectDefaultClientBinary(
      { XDG_DATA_HOME: join(root, 'xdg') },
      'linux',
      linuxHome,
    );
    expect(foundLinux).toBe(linuxBin);

    // Persists clientBinaryPath when set and omits when empty
    const managed = join(root, 'managed');
    await writeManagedSettings({ off: [], servers: [], options: {} }, managed);
    const rawEmpty = JSON.parse(await readFile(join(managed, 'mods.json'), 'utf8')) as Record<string, unknown>;
    expect('clientBinaryPath' in rawEmpty).toBe(false);

    await writeManagedSettings({ off: [], servers: [], options: {}, clientBinaryPath: winExe }, managed);
    expect((await readManagedSettings(managed)).clientBinaryPath).toBe(winExe);
  });

  it('persists displayOwners, hideUnnamedSystems, folder option paths, and preserves unknown keys in mods.json', async () => {
    const dir = await makeTemp('drydock-api12-settings-');
    await writeFile(
      join(dir, 'mods.json'),
      JSON.stringify({ off: [], servers: [], options: {}, futureFlag: 'keep-me', nestedUnknown: { a: 1 } }),
      'utf8',
    );
    await writeManagedSettings(
      {
        off: ['alpha-mod'],
        servers: ['192.168.1.2'],
        options: {
          'music-mod': { 'media-folder': 'C:\\Users\\Player\\My Music\\SciFi', mode: 'auto' },
        },
        displayOwners: { status: 'hud-mod', navmap: 'nav-mod' },
        hideUnnamedSystems: true,
      },
      dir,
    );

    const read = await readManagedSettings(dir);
    expect(read).toEqual({
      off: ['alpha-mod'],
      servers: ['192.168.1.2'],
      options: {
        'music-mod': { 'media-folder': 'C:\\Users\\Player\\My Music\\SciFi', mode: 'auto' },
      },
      displayOwners: { status: 'hud-mod', navmap: 'nav-mod' },
      hideUnnamedSystems: true,
    });

    const raw = JSON.parse(await readFile(join(dir, 'mods.json'), 'utf8')) as Record<string, unknown>;
    expect(raw['display_owners']).toEqual({ status: 'hud-mod', navmap: 'nav-mod' });
    expect(raw['hide_unnamed_systems']).toBe(true);
    expect('displayOwners' in raw).toBe(false);
    expect('hideUnnamedSystems' in raw).toBe(false);
    expect(raw['futureFlag']).toBe('keep-me');
    expect(raw['nestedUnknown']).toEqual({ a: 1 });

    // Removing a mod clears its displayOwners entry while preserving other owners and hideUnnamedSystems.
    await mkdir(join(dir, 'mods', 'hud-mod'), { recursive: true });
    await removeManagedMod('hud-mod', dir);
    const afterRemove = await readManagedSettings(dir);
    expect(afterRemove.displayOwners).toEqual({ navmap: 'nav-mod' });
    expect(afterRemove.hideUnnamedSystems).toBe(true);
    expect(afterRemove.options['music-mod']?.['media-folder']).toBe('C:\\Users\\Player\\My Music\\SciFi');

    // Empty displayOwners and false hideUnnamedSystems omit snake_case keys.
    await writeManagedSettings({ off: [], servers: [], options: {}, displayOwners: {}, hideUnnamedSystems: false }, dir);
    const rawClean = JSON.parse(await readFile(join(dir, 'mods.json'), 'utf8')) as Record<string, unknown>;
    expect('display_owners' in rawClean).toBe(false);
    expect('hide_unnamed_systems' in rawClean).toBe(false);
    expect('displayOwners' in rawClean).toBe(false);
    expect('hideUnnamedSystems' in rawClean).toBe(false);
    expect(rawClean['futureFlag']).toBe('keep-me');

    // Legacy camelCase read fallback, snake_case precedence, and stripping camelCase duplicates on write.
    await writeFile(
      join(dir, 'mods.json'),
      JSON.stringify({
        off: [],
        servers: [],
        options: {},
        displayOwners: { status: 'legacy-mod' },
        hideUnnamedSystems: true,
        futureFlag: 'still-here',
      }),
      'utf8',
    );
    const fromLegacy = await readManagedSettings(dir);
    expect(fromLegacy.displayOwners).toEqual({ status: 'legacy-mod' });
    expect(fromLegacy.hideUnnamedSystems).toBe(true);

    // When both snake_case and legacy camelCase exist, snake_case wins.
    await writeFile(
      join(dir, 'mods.json'),
      JSON.stringify({
        off: [],
        servers: [],
        options: {},
        display_owners: { status: 'canonical-mod' },
        displayOwners: { status: 'legacy-mod' },
        hide_unnamed_systems: false,
        hideUnnamedSystems: true,
        futureFlag: 'still-here',
      }),
      'utf8',
    );
    const preferSnake = await readManagedSettings(dir);
    expect(preferSnake.displayOwners).toEqual({ status: 'canonical-mod' });
    expect(preferSnake.hideUnnamedSystems).toBeUndefined();

    // Writing after reading strips legacy camelCase keys so no duplicates remain.
    await writeManagedSettings(
      { off: [], servers: [], options: {}, displayOwners: { status: 'canonical-mod' }, hideUnnamedSystems: true },
      dir,
    );
    const rawRewritten = JSON.parse(await readFile(join(dir, 'mods.json'), 'utf8')) as Record<string, unknown>;
    expect(rawRewritten['display_owners']).toEqual({ status: 'canonical-mod' });
    expect(rawRewritten['hide_unnamed_systems']).toBe(true);
    expect('displayOwners' in rawRewritten).toBe(false);
    expect('hideUnnamedSystems' in rawRewritten).toBe(false);
    expect(rawRewritten['futureFlag']).toBe('still-here');
  });
});

describe('ensureBundledKitMods', () => {
  afterEach(async () => {
    while (dirs.length > 0) await rm(dirs.pop()!, { recursive: true, force: true });
  });

  async function writeTestMod(
    parentDir: string,
    opts: {
      id: string;
      version: string;
      payload?: string;
      description?: string;
      signer?: ReturnType<typeof makeTestKey> | null;
    },
  ): Promise<string> {
    const modDir = join(parentDir, opts.id);
    await mkdir(modDir, { recursive: true });
    const fileName = `${opts.id}.dll`;
    const fileBytes = Buffer.from(opts.payload ?? `MZ-${opts.id}-${opts.version}`, 'utf8');
    await writeFile(join(modDir, fileName), fileBytes);
    const manifest: ModManifest = {
      id: opts.id,
      name: `Kit ${opts.id}`,
      description: opts.description ?? `Bundled mod ${opts.id} v${opts.version}.`,
      version: opts.version,
      api: [1, 2],
      displays: [],
      uses: [],
      native: fileName,
      preview: null,
      options: [],
      mixins: [],
      files: { [fileName]: sha256(fileBytes) },
    };
    const manifestJson = `${JSON.stringify(manifest, null, 2)}\n`;
    await writeFile(join(modDir, 'mod.json'), manifestJson, 'utf8');
    if (opts.signer) {
      const sig = sign('sha256', Buffer.from(manifestJson, 'utf8'), { key: opts.signer.privateKey, dsaEncoding: 'ieee-p1363' });
      await writeFile(join(modDir, 'mod.sig'), `${sig.toString('base64')}\n`, 'utf8');
    }
    return modDir;
  }

  it('seeds missing kit mods, repairs broken copies, upgrades older versions, and refreshes same-version rebuilds', async () => {
    const root = await makeTemp('drydock-kit-seed-');
    const managed = join(root, 'managed');
    const kit = join(root, 'kit');
    const official = makeTestKey();
    const other = makeTestKey();
    const keys = [
      { label: 'official', hex: official.publicHex },
      { label: 'other', hex: other.publicHex },
    ];

    // Prepare bundled kit mods at 1.0.0 signed by official
    await writeTestMod(kit, { id: 'seed-me', version: '1.0.0', signer: official });
    await writeTestMod(kit, { id: 'upgrade-me', version: '1.0.0', payload: 'new-bin', signer: official });
    await writeTestMod(kit, { id: 'refresh-unsigned', version: '1.0.0', payload: 'signed-bin', signer: official });
    await writeTestMod(kit, { id: 'refresh-same-signer', version: '1.0.0', payload: 'rebuilt-bin', description: 'Rebuilt.', signer: official });
    await writeTestMod(kit, { id: 'keep-newer', version: '1.0.0', payload: 'old-bundled', signer: official });
    await writeTestMod(kit, { id: 'keep-other-signer', version: '1.0.0', payload: 'official-bin', description: 'Official.', signer: official });
    await writeTestMod(kit, { id: 'repair-me', version: '1.0.0', payload: 'good-bin', signer: official });

    // Pre-populate managed/mods/ with edge cases
    const managedMods = join(managed, 'mods');
    await writeTestMod(managedMods, { id: 'upgrade-me', version: '0.9.0', payload: 'old-bin', signer: official });
    await writeTestMod(managedMods, { id: 'refresh-unsigned', version: '1.0.0', payload: 'unsigned-bin', signer: null });
    await writeTestMod(managedMods, { id: 'refresh-same-signer', version: '1.0.0', payload: 'prev-bin', description: 'Previous.', signer: official });
    await writeTestMod(managedMods, { id: 'keep-newer', version: '2.0.0', payload: 'newer-bin', signer: official });
    await writeTestMod(managedMods, { id: 'keep-other-signer', version: '1.0.0', payload: 'other-bin', description: 'Other.', signer: other });
    const brokenDir = await writeTestMod(managedMods, { id: 'repair-me', version: '1.0.0', payload: 'corrupt', signer: official });
    await writeFile(join(brokenDir, 'repair-me.dll'), Buffer.from('TAMPERED', 'utf8'));

    // First pass seeds/upgrades/repairs/refreshes expected set
    const changed = await ensureBundledKitMods(managed, kit, keys);
    expect([...changed].sort()).toEqual([
      'refresh-same-signer',
      'refresh-unsigned',
      'repair-me',
      'seed-me',
      'upgrade-me',
    ]);

    // Second pass is an idempotent no-op
    expect(await ensureBundledKitMods(managed, kit, keys)).toEqual([]);

    // Verify kept mods stayed intact
    const listed = await listManagedMods(managed, keys);
    const byId = new Map(listed.map((m) => [m.id, m]));
    expect(byId.get('seed-me')?.signed).toBe(true);
    expect(byId.get('seed-me')?.manifest?.version).toBe('1.0.0');
    expect(byId.get('upgrade-me')?.manifest?.version).toBe('1.0.0');
    expect(byId.get('refresh-unsigned')?.signed).toBe(true);
    expect(byId.get('refresh-unsigned')?.signer).toBe('official');
    expect(byId.get('refresh-same-signer')?.manifest?.description).toBe('Rebuilt.');
    expect(byId.get('keep-newer')?.manifest?.version).toBe('2.0.0');
    expect(byId.get('keep-other-signer')?.signer).toBe('other');
    expect(byId.get('keep-other-signer')?.manifest?.description).toBe('Other.');
    expect(byId.get('repair-me')?.broken).toBeNull();
    expect(byId.get('repair-me')?.signed).toBe(true);
    expect(await readFile(join(managedMods, 'repair-me', 'repair-me.dll'), 'utf8')).toBe('good-bin');

    // Never creates mods.json when absent
    await expect(readFile(join(managed, 'mods.json'), 'utf8')).rejects.toThrow();
  });

  it('preserves existing mods.json off[] and options{} untouched', async () => {
    const root = await makeTemp('drydock-kit-settings-');
    const managed = join(root, 'managed');
    const kit = join(root, 'kit');
    const official = makeTestKey();
    const keys = [{ label: 'official', hex: official.publicHex }];

    await writeTestMod(kit, { id: 'seed-one', version: '1.0.0', signer: official });
    await writeManagedSettings({ off: ['seed-one'], servers: ['192.168.1.5'], options: { 'seed-one': { mode: 'quiet' } } }, managed);
    const before = await readFile(join(managed, 'mods.json'), 'utf8');

    expect(await ensureBundledKitMods(managed, kit, keys)).toEqual(['seed-one']);
    const after = await readFile(join(managed, 'mods.json'), 'utf8');
    expect(after).toBe(before);
  });
});

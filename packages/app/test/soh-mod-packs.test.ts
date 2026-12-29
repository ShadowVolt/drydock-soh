// SPDX-License-Identifier: MIT
import { createHash, generateKeyPairSync, sign } from 'node:crypto';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { createHandlers } from '../src/main/ipc-handlers';
import { FileGuard } from '../src/main/file-guard';
import { crc32 } from '../src/main/mods-manager';
import { SettingsStore } from '../src/main/settings';
import {
  extractRawModPackChunk,
  inspectBundledPacks,
  MAX_MOD_PACK_CHUNK_BYTES,
  mergeBundledPackEntries,
  readModPackChunk,
  withRawModPackChunk,
  writeModPackChunk,
  type BundledPackEntry,
} from '../src/main/soh-mod-packs';
import { asTab, asWin, TabModel } from '../src/main/tabs';
import { WindowRegistry } from '../src/main/windows';
import { DEFAULT_SETTINGS, type Settings } from '../src/shared/ipc';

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

function makeZip(entries: readonly { name: string; data: Uint8Array }[]): Uint8Array {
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
    lh.writeUInt32LE(crc, 14);
    lh.writeUInt32LE(dataBuf.length, 18);
    lh.writeUInt32LE(dataBuf.length, 22);
    lh.writeUInt16LE(nameBuf.length, 26);
    localParts.push(lh, nameBuf, dataBuf);

    const cd = Buffer.alloc(46);
    cd.writeUInt32LE(0x02014b50, 0);
    cd.writeUInt16LE(20, 4);
    cd.writeUInt16LE(20, 6);
    cd.writeUInt32LE(crc, 16);
    cd.writeUInt32LE(dataBuf.length, 20);
    cd.writeUInt32LE(dataBuf.length, 24);
    cd.writeUInt16LE(nameBuf.length, 28);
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

/** Builds a synthetic `.SoH` containing valid design framing + a v1 `DRYDOCK\x1a` block. */
function makeSyntheticSohWithV1(jsonText: string): Uint8Array {
  const designBody = Buffer.from('FAKE_DESIGN_DATA');
  const head = Buffer.alloc(6);
  head[0] = 0x24;
  head[1] = 2;
  head.writeUInt32BE(designBody.length, 2);

  const rawJson = Buffer.from(jsonText, 'utf8');
  const v1Header = Buffer.alloc(24);
  Buffer.from('DRYDOCK\x1a', 'latin1').copy(v1Header, 0);
  v1Header.writeUInt32BE(1, 8);
  v1Header.writeUInt32BE(0, 12);
  v1Header.writeUInt32BE(rawJson.length, 16);
  v1Header.writeUInt32BE(rawJson.length, 20);
  const v1Body = Buffer.concat([v1Header, rawJson]);
  const v1Crc = Buffer.alloc(4);
  v1Crc.writeUInt32BE(crc32(v1Body), 0);

  return new Uint8Array(Buffer.concat([head, designBody, v1Body, v1Crc]));
}

function makePackEntry(
  id: string,
  version: string,
  opts: { privateKey?: ReturnType<typeof generateKeyPairSync>['privateKey']; badSig?: boolean; zipSlip?: boolean } = {},
): BundledPackEntry {
  const wav = Buffer.from('RIFF-stub');
  const manifest = {
    id,
    name: `Pack ${id}`,
    description: 'Test bundled asset pack.',
    version,
    api: [1, 1],
    kind: 'assets',
    pack_type: 'klaxon',
    displays: [],
    uses: [],
    native: null,
    native_linux: null,
    preview: null,
    options: [],
    mixins: [],
    files: { 'alarm.wav': sha256(wav) },
  };
  const manifestBytes = Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`, 'utf8');
  const entries: { name: string; data: Uint8Array }[] = [
    { name: opts.zipSlip ? '../alarm.wav' : 'alarm.wav', data: wav },
    { name: 'mod.json', data: manifestBytes },
  ];
  if (opts.privateKey) {
    const sig = sign('sha256', manifestBytes, { key: opts.privateKey, dsaEncoding: 'ieee-p1363' });
    if (opts.badSig) sig[0] = (sig[0] ?? 0) ^ 0xff;
    entries.push({ name: 'mod.sig', data: Buffer.from(`${sig.toString('base64')}\n`, 'utf8') });
  }
  const zip = makeZip(entries);
  return { id, version, sha256: sha256(zip), bytes: zip };
}

describe('.SoH DRMODPK trailing chunk', () => {
  it('roundtrips behind v1 DRYDOCK block without touching v1 bytes', () => {
    const { privateKey, publicHex } = makeTestKey();
    const baseSoh = makeSyntheticSohWithV1('{"modPacks":[{"id":"myklaxon","version":"1.2.0"}]}');
    expect(readModPackChunk(baseSoh)).toBeNull();

    const pack = makePackEntry('myklaxon', '1.2.0', { privateKey });
    const withPack = writeModPackChunk(baseSoh, [pack]);
    expect(Buffer.from(withPack.subarray(0, baseSoh.length)).equals(Buffer.from(baseSoh))).toBe(true);

    const parsed = readModPackChunk(withPack);
    expect(parsed?.length).toBe(1);
    expect(parsed?.[0]?.id).toBe('myklaxon');

    expect(inspectBundledPacks(withPack, new Map(), publicHex)[0]?.status).toBe('missing');
    expect(inspectBundledPacks(withPack, new Map([['myklaxon', '1.0.0']]), publicHex)[0]?.status).toBe('outdated');
    expect(inspectBundledPacks(withPack, new Map([['myklaxon', '1.2.0']]), publicHex)[0]?.status).toBe('installed');
  });

  it('rejects bad CRC-32, bad mod.sig, zip-slip, unsigned, and > 25 MB chunks', () => {
    const { privateKey, publicHex } = makeTestKey();
    const baseSoh = makeSyntheticSohWithV1('{}');

    const goodPack = makePackEntry('goodpack', '1.0.0', { privateKey });
    const withPack = writeModPackChunk(baseSoh, [goodPack]);
    const corrupted = new Uint8Array(withPack);
    corrupted[corrupted.length - 1] = (corrupted[corrupted.length - 1] ?? 0) ^ 0x01;
    expect(() => readModPackChunk(corrupted)).toThrow(/CRC-32/);
    expect(inspectBundledPacks(corrupted, new Map(), publicHex)[0]?.status).toBe('invalid');

    const badSigSoh = writeModPackChunk(baseSoh, [makePackEntry('badsig', '1.0.0', { privateKey, badSig: true })]);
    expect(inspectBundledPacks(badSigSoh, new Map(), publicHex)[0]?.status).toBe('invalid');

    const zipSlipSoh = writeModPackChunk(baseSoh, [makePackEntry('slippack', '1.0.0', { privateKey, zipSlip: true })]);
    expect(inspectBundledPacks(zipSlipSoh, new Map(), publicHex)[0]?.status).toBe('invalid');

    const unsignedSoh = writeModPackChunk(baseSoh, [makePackEntry('unsignpack', '1.0.0')]);
    expect(inspectBundledPacks(unsignedSoh, new Map(), publicHex)[0]?.status).toBe('unsigned');

    const hugeBytes = new Uint8Array(MAX_MOD_PACK_CHUNK_BYTES + 1);
    expect(() =>
      writeModPackChunk(baseSoh, [{ id: 'huge', version: '1.0.0', sha256: sha256(hugeBytes), bytes: hugeBytes }]),
    ).toThrow(/maximum size/);
  });

  it('mergeBundledPackEntries preserves uninstalled entries verbatim, drops unchecked IDs, and enforces 25 MB cap', () => {
    const { privateKey } = makeTestKey();
    const uninstalled = makePackEntry('remotepack', '1.0.0', { privateKey });
    const installed = makePackEntry('localpack', '2.0.0', { privateKey });

    const merged = mergeBundledPackEntries(
      [uninstalled],
      ['remotepack', 'localpack'],
      new Map([['localpack', installed]]),
    );
    expect(merged.ok).toBe(true);
    if (merged.ok) {
      expect(merged.entries.map((e) => e.id)).toEqual(['remotepack', 'localpack']);
      expect(merged.entries[0]?.bytes).toBe(uninstalled.bytes);
    }

    const unchecked = mergeBundledPackEntries([uninstalled, installed], ['localpack'], new Map());
    expect(unchecked.ok).toBe(true);
    if (unchecked.ok) {
      expect(unchecked.entries.map((e) => e.id)).toEqual(['localpack']);
    }

    const missing = mergeBundledPackEntries([], ['absentpack'], new Map());
    expect(missing.ok).toBe(false);

    const huge = new Uint8Array(MAX_MOD_PACK_CHUNK_BYTES);
    const over = mergeBundledPackEntries(
      [],
      ['hugepack'],
      new Map([['hugepack', { id: 'hugepack', version: '1.0.0', sha256: sha256(huge), bytes: huge }]]),
    );
    expect(over.ok).toBe(false);
    if (!over.ok) expect(over.reason).toMatch(/maximum size/);
  });

  it('extractRawModPackChunk / withRawModPackChunk preserve chunk bytes verbatim', () => {
    const { privateKey } = makeTestKey();
    const baseSoh = makeSyntheticSohWithV1('{"modPacks":[{"id":"ghostpack","version":"1.0.0"}]}');
    const pack = makePackEntry('ghostpack', '1.0.0', { privateKey });
    const withPack = writeModPackChunk(baseSoh, [pack]);
    const rawChunk = extractRawModPackChunk(withPack);
    expect(rawChunk).not.toBeNull();
    const rebuilt = withRawModPackChunk(baseSoh, rawChunk);
    expect(Buffer.from(rebuilt).equals(Buffer.from(withPack))).toBe(true);
  });
});

describe('ipc-handlers Open -> Save DRMODPK preservation (Review Focus #4)', () => {
  const dirs: string[] = [];
  afterEach(async () => {
    while (dirs.length > 0) await rm(dirs.pop()!, { recursive: true, force: true });
  });

  it('preserves an uninstalled DRMODPK chunk byte-for-byte with matching CRC-32 across Open and Save', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const dir = await mkdtemp(join(tmpdir(), 'drydock-soh-roundtrip-'));
    dirs.push(dir);
    const modsDir = await mkdtemp(join(tmpdir(), 'drydock-empty-mods-'));
    dirs.push(modsDir);

    const shipPath = join(dir, 'MyShip.SoH');
    const baseSoh = makeSyntheticSohWithV1('{"modPacks":[{"id":"uninstalled","version":"1.2.3"}]}');
    const pack = makePackEntry('uninstalled', '1.2.3', { privateKey });
    const originalFile = writeModPackChunk(baseSoh, [pack]);
    const originalChunk = extractRawModPackChunk(originalFile)!;
    await writeFile(shipPath, originalFile);

    const tabs = new TabModel();
    const win = asWin(1);
    const tab = asTab(1);
    tabs.addWindow(win);
    tabs.addTab(win, tab);
    const registry = new WindowRegistry();
    let curSettings: Settings = { ...DEFAULT_SETTINGS };

    const h = createHandlers({
      settings: {
        read: () => curSettings,
        update: (p) => (curSettings = { ...curSettings, ...p }),
      },
      registry,
      tabs,
      platform: process.platform,
      documentsDir: () => dir,
      newGuard: () => new FileGuard(),
      modsDir: () => modsDir,
      kitModsDir: () => null,
      flatModsDir: () => null,
      modsPublicKey: publicHex,
      dialogs: {
        open: async () => shipPath,
        openFolder: async () => dir,
        saveAs: async () => join(dir, 'MyShipCopy.SoH'),
        ask: async () => 0,
      },
      windows: {
        create: () => undefined,
        openTab: () => undefined,
        focusTab: () => undefined,
        closeTab: () => undefined,
        setTitle: () => undefined,
        send: () => undefined,
      },
    });

    h.addWindow(win, { from: null });
    h.addTab(tab, win, shipPath);

    const opened = await h.initialFile(tab);
    expect(opened?.ok).toBe(true);
    if (!opened || !opened.ok) throw new Error('expected open ok');
    h.opened(tab, opened.token, true);

    const listed = await h.bundledPacksList(tab);
    expect(listed.ok).toBe(true);
    expect(listed.packs.length).toBe(1);
    expect(listed.packs[0]?.id).toBe('uninstalled');
    expect(listed.packs[0]?.status).toBe('missing');

    // Save back over shipPath without changing bundled packs.
    const savedDesign = baseSoh.subarray(0, 6 + Buffer.from('FAKE_DESIGN_DATA').length);
    const writeRes = await h.write(tab, shipPath, savedDesign, false, {
      text: '{"modPacks":[{"id":"uninstalled","version":"1.2.3"}]}',
      overExisting: '{}',
      unreadable: false,
    });
    expect(writeRes.ok).toBe(true);

    const savedBytes = new Uint8Array(await readFile(shipPath));
    const savedChunk = extractRawModPackChunk(savedBytes);
    expect(savedChunk).not.toBeNull();
    expect(Buffer.from(savedChunk!).equals(Buffer.from(originalChunk))).toBe(true);
    expect(crc32(savedChunk!)).toBe(crc32(originalChunk));
    expect(readModPackChunk(savedBytes)?.[0]?.id).toBe('uninstalled');

    // Now explicitly uncheck it via bundledPacksSet -> chunk removed on next save.
    const cleared = await h.bundledPacksSet(tab, []);
    expect(cleared.ok).toBe(true);
    expect(cleared.packs).toEqual([]);
    const writeRes2 = await h.write(tab, shipPath, savedDesign, false, {
      text: '{}',
      overExisting: '{}',
      unreadable: false,
    });
    expect(writeRes2.ok).toBe(true);
    expect(readModPackChunk(new Uint8Array(await readFile(shipPath)))).toBeNull();
  });
});

describe('Fix Lane D: signature verification, 256-file cap, shell dialogs, installedSizes, modOverlays', () => {
  const dirs: string[] = [];
  afterEach(async () => {
    while (dirs.length > 0) await rm(dirs.pop()!, { recursive: true, force: true });
  });

  function makeLaneDHandlers(opts: {
    dir: string;
    modsDir: string;
    publicHex: string;
    pickDevFolder?: (win: ReturnType<typeof asWin>) => Promise<string | null>;
    pickPackSource?: (win: ReturnType<typeof asWin>) => Promise<string | null>;
    savePackZip?: (win: ReturnType<typeof asWin>, name: string) => Promise<string | null>;
    openFolder?: (win: ReturnType<typeof asWin>) => Promise<string | null>;
  }) {
    const tabs = new TabModel();
    const shellWin = asWin(9);
    tabs.addWindow(shellWin);
    const registry = new WindowRegistry();
    let curSettings: Settings = { ...DEFAULT_SETTINGS };
    const h = createHandlers({
      settings: {
        read: () => curSettings,
        update: (p) => (curSettings = { ...curSettings, ...p }),
      },
      registry,
      tabs,
      platform: process.platform,
      documentsDir: () => opts.dir,
      newGuard: () => new FileGuard(),
      modsDir: () => opts.modsDir,
      kitModsDir: () => null,
      flatModsDir: () => null,
      modsPublicKey: opts.publicHex,
      resolveWindow: () => shellWin,
      ...(opts.pickDevFolder ? { pickDevFolder: (w) => opts.pickDevFolder!(w) } : {}),
      ...(opts.pickPackSource ? { pickPackSource: (w) => opts.pickPackSource!(w) } : {}),
      ...(opts.savePackZip ? { savePackZip: (w, n) => opts.savePackZip!(w, n) } : {}),
      dialogs: {
        open: async () => null,
        openFolder: async (w) => (opts.openFolder ? opts.openFolder(w) : null),
        saveAs: async () => null,
        ask: async () => 0,
      },
      windows: {
        create: () => undefined,
        openTab: () => undefined,
        focusTab: () => undefined,
        closeTab: () => undefined,
        setTitle: () => undefined,
        send: () => undefined,
      },
    });
    return { h, tabs, shellWin };
  }

  it('verifies real P-256 signature on packBuilderOpen .zip branch (Finding #9)', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const dir = await mkdtemp(join(tmpdir(), 'drydock-sig-check-'));
    const modsDir = await mkdtemp(join(tmpdir(), 'drydock-sig-mods-'));
    dirs.push(dir, modsDir);
    const { h } = makeLaneDHandlers({ dir, modsDir, publicHex });

    const validEntry = makePackEntry('validpack', '1.0.0', { privateKey });
    const validRes = await h.packBuilderOpen(null, validEntry.bytes);
    expect(validRes.ok).toBe(true);
    expect(validRes.signed).toBe(true);
    expect(validRes.errors).toEqual([]);

    const forgedEntry = makePackEntry('forgedpack', '1.0.0', { privateKey, badSig: true });
    const forgedRes = await h.packBuilderOpen(null, forgedEntry.bytes);
    expect(forgedRes.ok).toBe(true);
    expect(forgedRes.signed).toBe(false);
    expect(forgedRes.errors?.some((e) => /signature/i.test(e))).toBe(true);
  });

  it('enforces the 256-asset-file cap on packBuilderOpen folder branch (Finding #13)', async () => {
    const { publicHex } = makeTestKey();
    const dir = await mkdtemp(join(tmpdir(), 'drydock-cap-'));
    const modsDir = await mkdtemp(join(tmpdir(), 'drydock-cap-mods-'));
    dirs.push(dir, modsDir);
    const packFolder = join(dir, 'huge-pack');
    await mkdir(packFolder, { recursive: true });
    for (let i = 0; i < 257; i++) {
      await writeFile(join(packFolder, `f${i}.wav`), Buffer.from('x'));
    }
    const { h } = makeLaneDHandlers({ dir, modsDir, publicHex });
    const res = await h.packBuilderOpen(null, packFolder);
    expect(res.ok).toBe(false);
    expect(res.reason).toMatch(/256/);
  });

  it('resolves shell window dialogs when id is null (Finding #7)', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const dir = await mkdtemp(join(tmpdir(), 'drydock-shell-'));
    const modsDir = await mkdtemp(join(tmpdir(), 'drydock-shell-mods-'));
    dirs.push(dir, modsDir);

    const validEntry = makePackEntry('shellpack', '1.0.0', { privateKey });
    const zipPath = join(dir, 'shellpack.zip');
    await writeFile(zipPath, validEntry.bytes);
    const outZip = join(dir, 'exported.zip');

    const seenWins: number[] = [];
    const { h, shellWin } = makeLaneDHandlers({
      dir,
      modsDir,
      publicHex,
      pickDevFolder: async (w) => {
        seenWins.push(w);
        return dir;
      },
      pickPackSource: async (w) => {
        seenWins.push(w);
        return zipPath;
      },
      openFolder: async (w) => {
        seenWins.push(w);
        return dir;
      },
      savePackZip: async (w) => {
        seenWins.push(w);
        return outZip;
      },
    });

    const devRes = await h.addDevFolder(null, null);
    expect(devRes.ok).toBe(true);

    const openRes = await h.packBuilderOpen(null, null);
    expect(openRes.ok).toBe(true);
    expect(openRes.signed).toBe(true);

    const saveRes = await h.packBuilderSaveFolder(null, { files: openRes.files, manifest: openRes.manifest });
    expect(saveRes.ok).toBe(true);

    const exportRes = await h.packBuilderExportZip(null, { files: openRes.files, manifest: openRes.manifest });
    expect(exportRes.ok).toBe(true);
    expect(exportRes.path).toBe(outZip);
    expect((await readFile(outZip)).byteLength).toBeGreaterThan(0);

    expect(seenWins).toEqual([shellWin, shellWin, shellWin, shellWin]);
  });

  it('computes installedSizes for locally installed signed asset packs in bundledPacksList (Finding #11)', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const dir = await mkdtemp(join(tmpdir(), 'drydock-sizes-'));
    const modsDir = await mkdtemp(join(tmpdir(), 'drydock-sizes-mods-'));
    dirs.push(dir, modsDir);

    const installedPack = makePackEntry('sizeklaxon', '1.0.0', { privateKey });
    const installedDir = join(modsDir, 'mods', 'sizeklaxon');
    await mkdir(installedDir, { recursive: true });
    const { parseZipArchive } = await import('../src/main/mods-manager');
    for (const [name, data] of parseZipArchive(installedPack.bytes)) {
      await writeFile(join(installedDir, name), data);
    }

    const { h, tabs, shellWin } = makeLaneDHandlers({ dir, modsDir, publicHex });
    h.addWindow(shellWin, { from: null });
    const tab = asTab(42);
    tabs.addTab(shellWin, tab);
    h.addTab(tab, shellWin, null);

    const listed = await h.bundledPacksList(tab);
    expect(listed.ok).toBe(true);
    expect(listed.installedSizes?.['sizeklaxon']).toBeGreaterThan(0);

    const bundled = await h.bundledPacksSet(tab, ['sizeklaxon']);
    expect(bundled.ok).toBe(true);
    expect(bundled.packs[0]?.sizeBytes).toBeGreaterThan(0);
    expect(bundled.installedSizes?.['sizeklaxon']).toBe(bundled.packs[0]?.sizeBytes);
  });

  it('persists modOverlays default true in SettingsStore across unrelated updates (Finding #5)', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'drydock-overlays-'));
    dirs.push(dir);
    const store = new SettingsStore(dir);
    expect(store.readModOverlays()).toBe(true);
    expect(store.updateModOverlays(false)).toBe(false);
    expect(new SettingsStore(dir).readModOverlays()).toBe(false);
    // Unrelated update must preserve modOverlays.
    store.update({ units: 'ft' });
    expect(new SettingsStore(dir).readModOverlays()).toBe(false);
    expect(new SettingsStore(dir).read().units).toBe('ft');
    // Setting back to true persists too.
    store.updateModOverlays(true);
    expect(new SettingsStore(dir).readModOverlays()).toBe(true);
  });
});

// SPDX-License-Identifier: MIT
// The mods that the main process finds (main/mods.ts), signed with a key that is made here.
import { createHash, generateKeyPairSync, sign } from 'node:crypto';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { checkMod, checkModTrusted, findMods, MODS_KEY, readManifest, RESERVED_DISPLAY_PACK_IDS, TRUSTED_MOD_KEYS, verifyBytesSignatureTrusted } from '../src/main/mods';
import { API_VERSION, LAYOUT, putMapLane, putMapStar, putNeed, putRoom, putShot, putWeapon, putWhere, textAt } from '../src/shared/mods/layout';
import {
  MAX_ARCHETYPE_VRAM_BYTES,
  MAX_NPC_AUDIO_VOICES,
  MAX_OSMM_JOINTS,
  MAX_OSMM_RIG_TRIS,
  MAX_SCRATCH_BYTES,
  MAX_SERVER_ACTOR_OOF_FT,
  MAX_STORE_KEYS,
  MAX_STORE_KEY_BYTES,
  MAX_STORE_TOTAL_BYTES,
} from '../src/shared/mods/limits';
import type { ModAudioChannel, ModManifest, ModPackType } from '../src/shared/mods/protocol';

const dirs: string[] = [];

async function makeTemp(prefix: string): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), prefix));
  dirs.push(dir);
  return dir;
}

function makeTestKey(): { privateKey: ReturnType<typeof generateKeyPairSync>['privateKey']; publicHex: string } {
  const { publicKey, privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const jwk = publicKey.export({ format: 'jwk' });
  const x = Buffer.from(jwk.x!, 'base64url');
  const y = Buffer.from(jwk.y!, 'base64url');
  return { privateKey, publicHex: Buffer.concat([x, y]).toString('hex') };
}

function sha256(bytes: Uint8Array): string {
  return createHash('sha256').update(bytes).digest('hex');
}

function manifestFor(over: Partial<ModManifest> & { files?: Record<string, string> } = {}): ModManifest {
  return {
    id: 'sample-mod',
    name: 'Sample Mod',
    description: 'A sample mod for tests.',
    version: '1.0.0',
    api: [1, 0],
    displays: [{ kind: 'status', hologram: false }],
    uses: ['ship', 'panels'],
    native: 'sample.dll',
    preview: 'sample.wasm',
    options: [],
    mixins: [],
    files: {},
    ...over,
  };
}

async function writeModFolder(
  root: string,
  folderName: string,
  manifest: ModManifest,
  extraFiles: Record<string, Buffer> = {},
  privateKey?: ReturnType<typeof generateKeyPairSync>['privateKey'],
): Promise<string> {
  const dir = join(root, folderName);
  await mkdir(dir, { recursive: true });
  const wasm = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  const dll = Buffer.from('MZ-stub');
  const allFiles: Record<string, Buffer> = {};
  if (manifest.preview) allFiles[manifest.preview] = wasm;
  if (manifest.native) allFiles[manifest.native] = dll;
  Object.assign(allFiles, extraFiles);

  const hashes: Record<string, string> = {};
  for (const [name, buf] of Object.entries(allFiles)) {
    await writeFile(join(dir, name), buf);
    hashes[name] = sha256(buf);
  }
  const finalManifest = { ...manifest, files: Object.keys(manifest.files).length > 0 ? manifest.files : hashes };
  const manifestBytes = Buffer.from(`${JSON.stringify(finalManifest, null, 2)}\n`, 'utf8');
  await writeFile(join(dir, 'mod.json'), manifestBytes);
  if (privateKey) {
    const sig = sign('sha256', manifestBytes, { key: privateKey, dsaEncoding: 'ieee-p1363' });
    await writeFile(join(dir, 'mod.sig'), `${sig.toString('base64')}\n`, 'utf8');
  }
  return dir;
}

describe('mods on disk', () => {
  afterEach(async () => {
    while (dirs.length > 0) await rm(dirs.pop()!, { recursive: true, force: true });
  });

  it('are read from the kit and from the folder of an author, whose own counts where both have an id', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const kit = await makeTemp('drydock-kit-');
    const own = await makeTemp('drydock-own-');
    await writeModFolder(kit, 'shared-mod', manifestFor({ id: 'shared-mod', name: 'Kit Version' }), {}, privateKey);
    await writeModFolder(kit, 'kit-only', manifestFor({ id: 'kit-only', name: 'Kit Only' }), {}, privateKey);
    await writeModFolder(own, 'shared-mod', manifestFor({ id: 'shared-mod', name: 'Own Version' }), {});

    const found = await findMods({ kit, own }, publicHex);
    expect(found.left).toEqual([]);
    const byId = new Map(found.mods.map((m) => [m.manifest.id, m]));
    expect(byId.size).toBe(2);
    expect(byId.get('kit-only')?.signed).toBe(true);
    expect(byId.get('shared-mod')?.manifest.name).toBe('Own Version');
    expect(byId.get('shared-mod')?.signed).toBe(false);

    // Missing folders return empty cleanly.
    const empty = await findMods({ kit: join(kit, 'nope'), own: null }, publicHex);
    expect(empty).toEqual({ mods: [], left: [] });
  });

  it('merges managed and own folders, skips non-mod subdirs in own, filters off items, and attaches options', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const kit = await makeTemp('drydock-kit-');
    const managed = await makeTemp('drydock-managed-');
    const own = await makeTemp('drydock-own-');

    const optManifest = (id: string, name: string) =>
      manifestFor({
        id,
        name,
        options: [
          {
            id: 'mode',
            name: 'Mode',
            default: 'a',
            choices: [
              { value: 'a', name: 'A' },
              { value: 'b', name: 'B' },
            ],
          },
        ],
      });

    await writeModFolder(kit, 'kit-mod', optManifest('kit-mod', 'Kit Mod'), {}, privateKey);
    await writeModFolder(managed, 'kit-mod', optManifest('kit-mod', 'Managed Mod'), {}, privateKey);
    await writeModFolder(managed, 'off-mod', manifestFor({ id: 'off-mod', name: 'Off Mod' }), {}, privateKey);
    await writeModFolder(
      managed,
      'off-pack',
      manifestFor({
        id: 'off-pack',
        name: 'Off Pack',
        kind: 'assets',
        pack_type: 'voice',
        native: null,
        preview: null,
        displays: [],
        uses: [],
      }),
      { 'line.wav': Buffer.from('RIFFstub') },
      privateKey,
    );
    await writeModFolder(own, 'own-mod', optManifest('own-mod', 'Own Mod'), {});
    // Utility subdir without mod.json in own folder must be skipped without breaking left[].
    await mkdir(join(own, 'plugins'), { recursive: true });

    const found = await findMods(
      {
        kit,
        managed,
        own,
        off: ['off-mod', 'off-pack'],
        options: { 'kit-mod': { mode: 'b' } },
      },
      publicHex,
    );
    expect(found.left).toEqual([]);
    expect(found.assetPacks).toBeUndefined();
    const byId = new Map(found.mods.map((m) => [m.manifest.id, m]));
    expect([...byId.keys()].sort()).toEqual(['kit-mod', 'own-mod']);
    expect(byId.get('kit-mod')?.manifest.name).toBe('Managed Mod');
    expect(byId.get('kit-mod')?.options).toEqual({ mode: 'b' });
    expect(byId.get('own-mod')?.options).toBeUndefined();
  });

  it('with a changed library, a changed mod.json, a missing file or one too many are left out as broken', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const root = await makeTemp('drydock-broken-');

    const goodDir = await writeModFolder(root, 'good-mod', manifestFor({ id: 'good-mod' }), {}, privateKey);
    expect((await checkMod(goodDir, publicHex)).is).toBe('signed');

    const changedLib = await writeModFolder(root, 'bad-lib', manifestFor({ id: 'bad-lib' }), {}, privateKey);
    await writeFile(join(changedLib, 'sample.wasm'), Buffer.from([1, 2, 3, 4]));
    expect((await checkMod(changedLib, publicHex)).is).toBe('broken');

    const changedJson = await writeModFolder(root, 'bad-json', manifestFor({ id: 'bad-json' }), {}, privateKey);
    await writeFile(join(changedJson, 'mod.json'), JSON.stringify({ ...manifestFor({ id: 'bad-json', name: 'Tampered' }) }));
    expect((await checkMod(changedJson, publicHex)).is).toBe('broken');

    const missingFile = await writeModFolder(root, 'bad-miss', manifestFor({ id: 'bad-miss' }), {}, privateKey);
    await rm(join(missingFile, 'sample.dll'));
    expect((await checkMod(missingFile, publicHex)).is).toBe('broken');

    const extraFile = await writeModFolder(root, 'bad-extra', manifestFor({ id: 'bad-extra' }), {}, privateKey);
    await writeFile(join(extraFile, 'surprise.txt'), 'hi');
    expect((await checkMod(extraFile, publicHex)).is).toBe('broken');

    const found = await findMods({ kit: root, own: null }, publicHex);
    expect(found.mods.map((m) => m.manifest.id)).toEqual(['good-mod']);
    expect(found.left.length).toBe(4);
  });

  it('without a signature are there, and not signed', async () => {
    const { publicHex } = makeTestKey();
    const root = await makeTemp('drydock-unsigned-');
    const dir = await writeModFolder(root, 'unsigned-mod', manifestFor({ id: 'unsigned-mod' }));
    expect(await checkMod(dir, publicHex)).toEqual({ is: 'unsigned', why: '' });
    const found = await findMods({ kit: root, own: null }, publicHex);
    expect(found.mods.length).toBe(1);
    expect(found.mods[0]!.signed).toBe(false);
    expect(found.left).toEqual([]);
  });

  it('with a wrong field in mod.json, or for a newer API, are left out, and the log says why', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const root = await makeTemp('drydock-badmeta-');
    expect(typeof readManifest('{not json')).toBe('string');
    expect(typeof readManifest(JSON.stringify({ ...manifestFor(), id: 'BAD' }))).toBe('string');
    expect(typeof readManifest(JSON.stringify({ ...manifestFor(), uses: ['bogus'] }))).toBe('string');
    expect(typeof readManifest(JSON.stringify({ ...manifestFor(), displays: [{ kind: 'status', hologram: false }, { kind: 'status', hologram: true }] }))).toBe('string');
    expect(
      typeof readManifest(
        JSON.stringify({
          ...manifestFor(),
          options: [
            { id: 'mode', name: 'A', default: 'x', choices: [{ value: 'x', name: 'X' }, { value: 'y', name: 'Y' }] },
            { id: 'mode', name: 'B', default: 'x', choices: [{ value: 'x', name: 'X' }, { value: 'y', name: 'Y' }] },
          ],
        }),
      ),
    ).toBe('string');
    expect(
      typeof readManifest(
        JSON.stringify({
          ...manifestFor(),
          options: [{ id: 'mode', name: 'A', default: 'x', choices: [{ value: 'x', name: 'X' }, { value: 'x', name: 'X2' }] }],
        }),
      ),
    ).toBe('string');
    expect(
      typeof readManifest(
        JSON.stringify({
          ...manifestFor(),
          uses: ['ship'],
          mixins: [{ function: 'foo', fingerprints: [], order: 0, alone: false }],
        }),
      ),
    ).toBe('string');
    expect(
      typeof readManifest(
        JSON.stringify({
          ...manifestFor(),
          uses: ['mixins'],
          mixins: [
            { function: 'foo', fingerprints: [], order: 0, alone: false },
            { function: 'foo', fingerprints: [], order: 1, alone: false },
          ],
        }),
      ),
    ).toBe('string');
    expect(typeof readManifest(JSON.stringify({ ...manifestFor(), futureField: 123 }))).toBe('object');

    const badSig = await writeModFolder(root, 'bad-sig', manifestFor({ id: 'bad-sig' }), {}, privateKey);
    const sigPath = join(badSig, 'mod.sig');
    const origSig = (await readFile(sigPath, 'utf8')).trim();
    const b64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
    const lastIdx = b64.indexOf(origSig[origSig.length - 3]!);
    const nonCanonical = `${origSig.slice(0, -3)}${b64[lastIdx ^ 1]}==`;
    expect(Buffer.from(nonCanonical, 'base64').equals(Buffer.from(origSig, 'base64'))).toBe(true);
    await writeFile(sigPath, `${nonCanonical}\n`, 'utf8');
    expect((await checkMod(badSig, publicHex)).is).toBe('broken');
    await rm(badSig, { recursive: true, force: true });

    await writeModFolder(root, 'newer-api', manifestFor({ id: 'newer-api', api: [1, 5] }));
    await writeModFolder(root, 'wrong-folder', manifestFor({ id: 'other-id' }));
    const found = await findMods({ kit: root, own: null }, publicHex);
    expect(found.mods).toEqual([]);
    expect(found.left.length).toBe(2);
    expect(found.left.some((l) => l.why.includes('1.5'))).toBe(true);
    expect(found.left.some((l) => l.why.includes('other-id'))).toBe(true);
  });

  it('loads ownFiles on code mods and exposes kind=assets packs via assetPacks', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const kit = await makeTemp('drydock-assets-');
    const wav = Buffer.from('RIFF-stub-wav');
    const ogg = Buffer.from('OggS-stub-ogg');
    const klaxonJson = Buffer.from('{"klaxon_red":["klaxon_red.wav"]}\n');
    const voiceJson = Buffer.from('{"alert_red":["alert_red.ogg"]}\n');

    await writeModFolder(
      kit,
      'announcer',
      manifestFor({ id: 'announcer', api: [1, 1], kind: 'mod', displays: [], uses: ['audio', 'packs'] }),
      { 'klaxon_red.wav': wav, 'klaxon.json': klaxonJson },
      privateKey,
    );
    await writeModFolder(
      kit,
      'voice-default',
      manifestFor({
        id: 'voice-default',
        api: [1, 1],
        kind: 'assets',
        pack_type: 'voice',
        displays: [],
        uses: [],
        native: null,
        preview: null,
      }),
      { 'alert_red.ogg': ogg, 'voice.json': voiceJson },
      privateKey,
    );

    const found = await findMods({ kit, own: null }, publicHex);
    expect(found.left).toEqual([]);
    expect(found.mods.length).toBe(1);
    expect(found.mods[0]!.manifest.id).toBe('announcer');
    expect(Buffer.from(found.mods[0]!.ownFiles!['klaxon_red.wav']!).equals(wav)).toBe(true);
    expect(Buffer.from(found.mods[0]!.ownFiles!['klaxon.json']!).equals(klaxonJson)).toBe(true);
    expect(found.assetPacks?.length).toBe(1);
    expect(found.assetPacks![0]!.id).toBe('voice-default');
    expect(found.assetPacks![0]!.packType).toBe('voice');
    expect(Buffer.from(found.assetPacks![0]!.files['alert_red.ogg']!).equals(ogg)).toBe(true);
  });

  it('supports API 1.2 multi-key trust, tag_id, reserved sys, new uses, option types, and layout sync', async () => {
    expect(API_VERSION).toEqual([1, 3]);
    expect(MODS_KEY).toBe(TRUSTED_MOD_KEYS[0]!.hex);
    expect(TRUSTED_MOD_KEYS.map((k) => k.label)).toEqual(['drydock-official', 'crazykristi drydock mods']);
    expect(TRUSTED_MOD_KEYS[1]!.hex).toBe(
      'd7c5b462e7941138309df63d65c4bd538e5cb11f1fd3da3f5462296b3d01043414be895415a2b35b96cb40a2363b7d0ef4fbff15386ae2673a2a738a1938f08b',
    );

    const k1 = makeTestKey();
    const k2 = makeTestKey();
    const untrusted = makeTestKey();
    const keys = [
      { label: 'key-one', hex: k1.publicHex },
      { label: 'key-two', hex: k2.publicHex },
    ];
    const root = await makeTemp('drydock-multikey-');
    const mod1Dir = await writeModFolder(
      root,
      'mod-one',
      manifestFor({
        id: 'mod-one',
        api: [1, 2],
        tag_id: 'dd',
        uses: ['ship', 'panels', 'view', 'starmap', 'combat', 'music', 'files'],
        options: [
          {
            id: 'mode',
            name: 'Mode',
            default: 'a',
            choices: [
              { value: 'a', name: 'A' },
              { value: 'b', name: 'B' },
            ],
          },
          { id: 'media-dir', name: 'Media Folder', type: 'folder', description: 'Local music folder' },
          { id: 'voice-pack', name: 'Voice Pack', type: 'pack-ref', pack_type: 'voice', default: 'voicepack' },
        ],
      }),
      {},
      k2.privateKey,
    );
    const mod2Dir = await writeModFolder(root, 'mod-two', manifestFor({ id: 'mod-two', api: [1, 2] }), {}, k1.privateKey);
    const badDir = await writeModFolder(root, 'mod-bad', manifestFor({ id: 'mod-bad', api: [1, 2] }), {}, untrusted.privateKey);

    expect(await checkMod(mod1Dir, keys)).toEqual({ is: 'signed', why: '', signer: 'key-two' });
    expect(await checkMod(mod2Dir, keys)).toEqual({ is: 'signed', why: '', signer: 'key-one' });
    expect((await checkMod(badDir, keys)).is).toBe('broken');
    expect(typeof checkModTrusted).toBe('function');

    const payload = Buffer.from('hello-sig');
    const sig2 = sign('sha256', payload, { key: k2.privateKey, dsaEncoding: 'ieee-p1363' }).toString('base64');
    expect(verifyBytesSignatureTrusted(payload, sig2, keys)).toEqual({ ok: true, signer: 'key-two' });

    const found = await findMods(
      {
        kit: root,
        own: null,
        options: { 'mod-one': { mode: 'b', 'media-dir': 'C:\\Users\\Secret\\Music', 'voice-pack': 'customvoice' } },
        displayOwners: { status: 'mod-one' },
        hideUnnamedSystems: true,
      },
      keys,
    );
    const m1 = found.mods.find((m) => m.manifest.id === 'mod-one')!;
    expect(m1.signed).toBe(true);
    expect(m1.signer).toBe('key-two');
    // Folder option value must NEVER leak the OS path to mods!
    expect(m1.options).toEqual({ mode: 'b', 'media-dir': '1', 'voice-pack': 'customvoice' });
    expect(found.displayOwners).toEqual({ status: 'mod-one' });
    expect(found.hideUnnamedSystems).toBe(true);

    // Reserved 'sys' and tag_id validation
    expect(RESERVED_DISPLAY_PACK_IDS.has('sys')).toBe(true);
    expect(typeof readManifest(JSON.stringify(manifestFor({ id: 'sys' })))).toBe('string');
    expect(typeof readManifest(JSON.stringify(manifestFor({ id: 'ok-mod', tag_id: 'bad-id' })))).toBe('string');
    expect(typeof readManifest(JSON.stringify(manifestFor({ id: 'ok-mod', tag_id: 'sys' })))).toBe('string');
    expect(typeof readManifest(JSON.stringify(manifestFor({ id: 'ok-mod', tag_id: 'dd1' })))).toBe('object');
    expect(
      typeof readManifest(
        JSON.stringify(
          manifestFor({
            id: 'ok-mod',
            options: [{ id: 'vp', name: 'VP', type: 'pack-ref', pack_type: 'bogus' as 'voice' }],
          }),
        ),
      ),
    ).toBe('string');

    // Verify LAYOUT matches mods-cases/layout.json byte-for-byte
    const layoutJson = JSON.parse(await readFile(new URL('./mods-cases/layout.json', import.meta.url), 'utf8')) as Record<string, Record<string, unknown>>;
    const { about: _about, ...expectedStructs } = layoutJson;
    expect(LAYOUT).toEqual(expectedStructs);

    // Spot-check new API 1.2 writers
    const buf = new ArrayBuffer(256);
    const dv = new DataView(buf);
    putRoom(dv, 0, LAYOUT.OsmRoom.bytes, { name: 'Bridge', air: 0.95 });
    expect(textAt(dv, 0, 64)).toBe('Bridge');
    expect(dv.getFloat32(64, true)).toBeCloseTo(0.95, 5);
    putNeed(dv, 0, LAYOUT.OsmNeed.bytes, { name: 'Iron', count: 12 });
    expect(textAt(dv, 0, 64)).toBe('Iron');
    expect(dv.getUint32(64, true)).toBe(12);
    putShot(dv, 0, LAYOUT.OsmShot.bytes, { id: 7, by: 2, from: [1, 2, 3], to: [4, 5, 6], age: 0.5 });
    expect(dv.getUint32(0, true)).toBe(7);
    expect(dv.getFloat32(32, true)).toBeCloseTo(0.5, 5);
    putWeapon(dv, 0, LAYOUT.OsmWeapon.bytes, { part: 9, kind: 1, number: 3, state: 2, at: [1, 0, -1] });
    expect(dv.getUint32(12, true)).toBe(2);
    putWhere(dv, 0, LAYOUT.OsmWhere.bytes, { at: 1, aboard: 42, breathable: true, night: false });
    expect(dv.getUint32(0, true)).toBe(20);
    expect(dv.getUint32(8, true)).toBe(42);
    expect(dv.getUint32(12, true)).toBe(1);
    putMapStar(dv, 0, LAYOUT.OsmMapStar.bytes, { id: 99, flags: 1, at: [10, 20, 30], name: 'Sol' });
    expect(textAt(dv, 20, 64)).toBe('Sol');
    putMapLane(dv, 0, LAYOUT.OsmMapLane.bytes, { from: 1, to: 2, explored: true });
    expect(dv.getUint32(8, true)).toBe(1);
  });

  it('exposes OSM API 1.3 protocol types, limits, and layout vector', async () => {
    expect(API_VERSION).toEqual([1, 3]);
    expect(MAX_STORE_KEY_BYTES).toBe(524_288);
    expect(MAX_STORE_TOTAL_BYTES).toBe(8_388_608);
    expect(MAX_STORE_KEYS).toBe(1_024);
    expect(MAX_ARCHETYPE_VRAM_BYTES).toBe(100_663_296);
    expect(MAX_NPC_AUDIO_VOICES).toBe(16);
    expect(MAX_SERVER_ACTOR_OOF_FT).toBe(25);
    expect(MAX_OSMM_JOINTS).toBe(64);
    expect(MAX_OSMM_RIG_TRIS).toBe(50_000);
    expect(MAX_SCRATCH_BYTES).toBe(4_096);

    const npcType: ModPackType = 'npc';
    const ambient: ModAudioChannel = 3;
    const chatter: ModAudioChannel = 4;
    expect([npcType, ambient, chatter]).toEqual(['npc', 3, 4]);
    expect(LAYOUT.OsmShipState.bytes).toBe(600);
    expect(LAYOUT.OsmDialogueCard.bytes).toBe(656);
    expect(LAYOUT.OsmArchetypeDesc.bytes).toBe(344);
  });

  it('supports wasm field, WASM-only non-mixin code mods, Preview loading manifest.wasm, and rejects WASM-only mixin mods', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const wasmOnly = manifestFor({
      id: 'wasm-only',
      api: [1, 3],
      native: null,
      native_linux: null,
      preview: null,
      wasm: 'wasm-only.wasm',
      uses: ['ship', 'panels'],
    });
    const parsed = readManifest(JSON.stringify(wasmOnly));
    expect(typeof parsed).toBe('object');
    if (typeof parsed === 'object') {
      expect(parsed.wasm).toBe('wasm-only.wasm');
      expect(parsed.preview).toBeNull();
    }

    const previewOnly = manifestFor({
      id: 'preview-only',
      api: [1, 3],
      native: null,
      native_linux: null,
      preview: 'preview-only.wasm',
      uses: ['ship', 'panels'],
    });
    expect(typeof readManifest(JSON.stringify(previewOnly))).toBe('object');

    expect(
      typeof readManifest(
        JSON.stringify(
          manifestFor({
            id: 'bad-mixin',
            api: [1, 3],
            native: null,
            native_linux: null,
            preview: null,
            wasm: 'bad.wasm',
            uses: ['mixins'],
          }),
        ),
      ),
    ).toBe('string');

    expect(
      typeof readManifest(
        JSON.stringify(
          manifestFor({
            id: 'bad-asset',
            api: [1, 3],
            kind: 'assets',
            pack_type: 'voice',
            native: null,
            native_linux: null,
            preview: null,
            wasm: 'bad.wasm',
            uses: [],
          }),
        ),
      ),
    ).toBe('string');

    expect(typeof readManifest(JSON.stringify(manifestFor({ wasm: '../evil.wasm' })))).toBe('string');

    expect(
      typeof readManifest(
        JSON.stringify(
          manifestFor({
            id: 'no-binaries',
            api: [1, 3],
            native: null,
            native_linux: null,
            preview: null,
            wasm: null,
          }),
        ),
      ),
    ).toBe('string');

    const root = await makeTemp('drydock-wasm-only-');
    const wasmOnlyBytes = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0xde, 0xad]);
    const preferredWasmBytes = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0xca, 0xfe]);
    const legacyPreviewBytes = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0xbe, 0xef]);

    await writeModFolder(root, 'wasm-only', wasmOnly, { 'wasm-only.wasm': wasmOnlyBytes }, privateKey);
    await writeModFolder(
      root,
      'dual-wasm',
      manifestFor({
        id: 'dual-wasm',
        api: [1, 3],
        native: 'dual.dll',
        preview: 'legacy.wasm',
        wasm: 'modern.wasm',
      }),
      { 'modern.wasm': preferredWasmBytes, 'legacy.wasm': legacyPreviewBytes },
      privateKey,
    );

    const found = await findMods({ kit: root, own: null }, publicHex);
    expect(found.left).toEqual([]);
    const byId = new Map(found.mods.map((m) => [m.manifest.id, m]));
    expect(Buffer.from(byId.get('wasm-only')!.bytes).equals(wasmOnlyBytes)).toBe(true);
    expect(Buffer.from(byId.get('dual-wasm')!.bytes).equals(preferredWasmBytes)).toBe(true);
  });
});

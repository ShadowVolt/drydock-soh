// SPDX-License-Identifier: MIT
// Tests for opt-in default_enabled lifecycle, "npc" pack type, runtime_hidden,
// self-folder .png/.osmm/.osma assets, hyphenated mod ID longest-prefix matching,
// ModStorage sandboxing/limits, and ModsManagerDialog Opt-in badge + uses labels.
import { createHash, generateKeyPairSync, sign } from 'node:crypto';
import { mkdir, mkdtemp, readFile, rm, symlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { createHandlers } from '../src/main/ipc-handlers';
import { findMods, readManifest } from '../src/main/mods';
import { verifyIndex } from '../src/main/mods-index';
import {
  applyModEnabled,
  isModEnabled,
  listManagedMods,
  readManagedSettings,
  removeManagedMod,
  writeManagedSettings,
} from '../src/main/mods-manager';
import { ModStorage } from '../src/main/mod-storage';
import { TabModel } from '../src/main/tabs';
import { WindowRegistry } from '../src/main/windows';
import type { ManagedModView, ModsBridge } from '../src/preload/mods-bridge';
import { collectModDiagnostics } from '../src/renderer/checks/problems';
import { collectShipReferencedPacks } from '../src/renderer/launch/mod-packs-panel';
import { EMPTY_MOD_FEATURE_CATALOG, ModFeatureRegistry } from '../src/renderer/mods/feature-registry';
import { ModsManagerDialog } from '../src/renderer/mods/mods-manager-dialog';
import { extractMissingModId, packRefChoicesForType } from '../src/renderer/view/mod-behaviors-section';
import { MAX_STORE_KEY_BYTES, MAX_STORE_KEYS, MAX_STORE_TOTAL_BYTES } from '../src/shared/mods/limits';
import type { ModFeatureCatalog, ModManifest } from '../src/shared/mods/protocol';
import { TEXT } from '../src/shared/text';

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

function baseManifest(over: Partial<ModManifest> = {}): ModManifest {
  return {
    id: 'immersive-npcs',
    name: 'Immersive NPCs',
    description: 'Adds living crew and citizens.',
    version: '1.0.0',
    api: [1, 3],
    displays: [],
    uses: ['actors', 'world', 'ui', 'storage'],
    native: 'npcs.dll',
    preview: 'npcs.wasm',
    options: [],
    mixins: [],
    files: {},
    ...over,
  };
}

async function writeModFolder(
  root: string,
  manifest: ModManifest,
  extraFiles: Record<string, Buffer> = {},
  privateKey?: ReturnType<typeof generateKeyPairSync>['privateKey'],
): Promise<string> {
  const dir = join(root, manifest.id);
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
  const finalManifest: ModManifest = {
    ...manifest,
    files: Object.keys(manifest.files).length > 0 ? manifest.files : hashes,
  };
  const manifestBytes = Buffer.from(`${JSON.stringify(finalManifest, null, 2)}\n`, 'utf8');
  await writeFile(join(dir, 'mod.json'), manifestBytes);
  if (privateKey) {
    const sig = sign('sha256', manifestBytes, { key: privateKey, dsaEncoding: 'ieee-p1363' });
    await writeFile(join(dir, 'mod.sig'), `${sig.toString('base64')}\n`, 'utf8');
  }
  return dir;
}

class FakeEl {
  readonly tagName: string;
  className = '';
  type = '';
  value = '';
  placeholder = '';
  title = '';
  checked = false;
  disabled = false;
  hidden = false;
  dataset: Record<string, string> = {};
  style: Record<string, string> = {};
  classList = { toggle: () => false, add: () => undefined, remove: () => undefined };
  readonly children: FakeEl[] = [];
  readonly attrs = new Map<string, string>();
  private readonly listeners = new Map<string, Array<(ev: unknown) => void>>();
  private _text = '';

  constructor(tag: string) {
    this.tagName = tag.toUpperCase();
  }

  get textContent(): string {
    return this.children.length === 0 ? this._text : this._text + this.children.map((c) => c.textContent).join('');
  }

  set textContent(v: string) {
    this._text = v;
    this.children.length = 0;
  }

  append(...nodes: Array<FakeEl | string>): void {
    for (const n of nodes) {
      if (typeof n === 'string') {
        const t = new FakeEl('text');
        t.textContent = n;
        this.children.push(t);
      } else {
        this.children.push(n);
      }
    }
  }

  replaceChildren(...nodes: Array<FakeEl | string>): void {
    this.children.length = 0;
    this._text = '';
    this.append(...nodes);
  }

  setAttribute(k: string, v: string): void {
    this.attrs.set(k, v);
  }

  addEventListener(type: string, fn: (ev: unknown) => void): void {
    const list = this.listeners.get(type) ?? [];
    list.push(fn);
    this.listeners.set(type, list);
  }

  remove(): void {
    // noop
  }

  findAll(pred: (el: FakeEl) => boolean): FakeEl[] {
    const out: FakeEl[] = [];
    if (pred(this)) out.push(this);
    for (const c of this.children) out.push(...c.findAll(pred));
    return out;
  }
}

function makeTestHandlers(modsDir: string, kitDir: string, publicHex: string, modStorage?: ModStorage) {
  return createHandlers({
    settings: {
      read: () => ({
        units: 'metric',
        effectsPlay: false,
        gameParts: false,
        recentFiles: [],
        defaultProject: null,
        keymap: {},
        checkForUpdates: false,
        libraryHookDir: null,
      } as never),
      update: (p) => p as never,
    },
    registry: new WindowRegistry(),
    tabs: new TabModel(),
    platform: process.platform,
    documentsDir: () => modsDir,
    newGuard: () => ({} as never),
    modsDir: () => modsDir,
    kitModsDir: () => kitDir,
    flatModsDir: () => null,
    modsPublicKey: publicHex,
    ...(modStorage ? { modStorage } : {}),
    dialogs: {
      open: async () => null,
      openFolder: async () => null,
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
}

afterEach(async () => {
  vi.unstubAllGlobals();
  while (dirs.length > 0) await rm(dirs.pop()!, { recursive: true, force: true });
});

describe('opt-in default_enabled lifecycle', () => {
  it('enforces the full isModEnabled truth table', () => {
    const optIn = { id: 'immersive-npcs', default_enabled: false as const };
    const regular = { id: 'normal-mod' };
    const explicitOn = { id: 'explicit-on', default_enabled: true as const };

    expect(isModEnabled(optIn, { off: [] })).toBe(false);
    expect(isModEnabled(optIn, { off: [], on: [] })).toBe(false);
    expect(isModEnabled(optIn, { off: [], on: ['immersive-npcs'] })).toBe(true);
    expect(isModEnabled(optIn, { off: ['immersive-npcs'], on: ['immersive-npcs'] })).toBe(false);
    expect(isModEnabled(optIn, { off: ['immersive-npcs'] })).toBe(false);

    expect(isModEnabled(regular, { off: [] })).toBe(true);
    expect(isModEnabled(regular, { off: [], on: [] })).toBe(true);
    expect(isModEnabled(regular, { off: ['normal-mod'] })).toBe(false);
    expect(isModEnabled(regular, { off: ['normal-mod'], on: ['normal-mod'] })).toBe(false);

    expect(isModEnabled(explicitOn, { off: [] })).toBe(true);
    expect(isModEnabled(explicitOn, { off: ['explicit-on'] })).toBe(false);
  });

  it('wires opt-in across findMods, listManagedMods, applyModEnabled, settings round-trip, removeManagedMod, and catalogFeatures', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const store = await makeTemp('mod-store-');
    const kit = await makeTemp('mod-kit-');
    const optInManifest = baseManifest({ id: 'immersive-npcs', default_enabled: false });
    const regularManifest = baseManifest({ id: 'normal-mod', uses: ['ship'], native: 'normal.dll', preview: 'normal.wasm' });
    const npcPackManifest = baseManifest({
      id: 'npcs-pack',
      name: 'NPC Asset Pack',
      kind: 'assets',
      pack_type: 'npc',
      default_enabled: false,
      uses: [],
      native: null,
      preview: null,
    });

    await writeModFolder(kit, optInManifest, {}, privateKey);
    await writeModFolder(kit, regularManifest, {}, privateKey);
    await writeModFolder(kit, npcPackManifest, { 'outfit_civilian.png': Buffer.from('PNG') }, privateKey);

    // Default state: regular enabled, opt-in mod and opt-in npc pack disabled.
    const foundOff = await findMods({ kit, own: null, managed: join(store, 'mods') }, publicHex);
    expect(foundOff.mods.map((m) => m.manifest.id)).toEqual(['normal-mod']);
    expect(foundOff.assetPacks ?? []).toEqual([]);

    const listedOff = await listManagedMods(store, publicHex, { kit });
    expect(listedOff.find((m) => m.id === 'normal-mod')?.enabled).toBe(true);
    expect(listedOff.find((m) => m.id === 'immersive-npcs')?.enabled).toBe(false);
    expect(listedOff.find((m) => m.id === 'npcs-pack')?.enabled).toBe(false);

    const h = makeTestHandlers(store, kit, publicHex);
    const catOff = await h.catalogFeatures();
    expect(catOff.mods.map((m) => m.id)).toEqual(['normal-mod']);
    expect(catOff.npcPacks ?? []).toEqual([]);

    // Enable opt-in mod & opt-in npc pack via applyModEnabled and persist.
    let s = await readManagedSettings(store);
    s = applyModEnabled(s, 'immersive-npcs', true, optInManifest);
    s = applyModEnabled(s, 'npcs-pack', true, npcPackManifest);
    await writeManagedSettings(s, store);

    const roundTrip = await readManagedSettings(store);
    expect(roundTrip.on).toEqual(['immersive-npcs', 'npcs-pack']);
    expect(roundTrip.off).toEqual([]);

    const foundOn = await findMods({ kit, own: null, managed: join(store, 'mods'), off: roundTrip.off, on: roundTrip.on }, publicHex);
    expect(foundOn.mods.map((m) => m.manifest.id).sort()).toEqual(['immersive-npcs', 'normal-mod']);
    expect(foundOn.assetPacks?.map((p) => p.id)).toEqual(['npcs-pack']);

    const catOn = await h.catalogFeatures();
    expect(catOn.mods.map((m) => m.id).sort()).toEqual(['immersive-npcs', 'normal-mod']);
    expect(catOn.npcPacks?.map((p) => p.id)).toEqual(['npcs-pack']);

    // Disable opt-in mod: removed from `on` and added to `off`; not resurrected as an unknown key!
    s = applyModEnabled(roundTrip, 'immersive-npcs', false, optInManifest);
    await writeManagedSettings(s, store);
    const rawJson = JSON.parse(await readFile(join(store, 'mods.json'), 'utf8')) as Record<string, unknown>;
    expect(rawJson['on']).toEqual(['npcs-pack']);
    expect(rawJson['off']).toEqual(['immersive-npcs']);

    // Clear `on` completely by disabling the last opt-in pack and verify KNOWN_SETTINGS_KEYS prevents preservation.
    s = applyModEnabled(await readManagedSettings(store), 'npcs-pack', false, npcPackManifest);
    await writeManagedSettings(s, store);
    const rawCleared = JSON.parse(await readFile(join(store, 'mods.json'), 'utf8')) as Record<string, unknown>;
    expect(rawCleared['on']).toBeUndefined();

    // removeManagedMod cleans `on[]` too.
    await writeManagedSettings({ off: [], on: ['immersive-npcs', 'npcs-pack'], servers: [], options: {} }, store);
    await removeManagedMod('immersive-npcs', store);
    const afterRemove = await readManagedSettings(store);
    expect(afterRemove.on).toEqual(['npcs-pack']);

    // Reject invalid IDs in `on`.
    await expect(writeManagedSettings({ off: [], on: ['../bad'], servers: [], options: {} }, store)).rejects.toThrow();
  });

  it('shows Opt-in badge and plain-English uses labels in ModsManagerDialog when default_enabled is false and disabled', async () => {
    const body = new FakeEl('body');
    vi.stubGlobal('document', {
      body,
      createElement: (tag: string) => new FakeEl(tag),
    });

    const installed: ManagedModView[] = [
      {
        id: 'immersive-npcs',
        manifest: baseManifest({ default_enabled: false }),
        signed: true,
        broken: null,
        enabled: false,
        options: {},
        source: 'kit',
      },
    ];
    const bridge: ModsBridge = {
      status: async () => ({
        managedDir: '/tmp/mods',
        hookInstalled: true,
        hookFile: 'drydockmods.dll',
        clientBuild: null,
        buildSupported: null,
        installed,
        servers: [],
        logLines: [],
      }),
      catalog: async () => ({ updated: null, hookVersion: null, supportedBuilds: [], entries: [] }),
      install: async () => ({ ok: true }),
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

    const fullText = body.textContent;
    expect(fullText).toContain('Opt-in');
    const usesText = TEXT.modsManager.catalog.uses as Readonly<Record<string, string>>;
    for (const key of ['actors', 'world', 'ui', 'storage'] as const) {
      expect(typeof usesText[key]).toBe('string');
      expect(usesText[key]!.length).toBeGreaterThan(0);
      expect(fullText).toContain(usesText[key]!);
    }
    dlg.close();
  });

  it('omits Opt-in badge and uses line in ModsManagerDialog once a default_enabled: false mod is enabled', async () => {
    const body = new FakeEl('body');
    vi.stubGlobal('document', {
      body,
      createElement: (tag: string) => new FakeEl(tag),
    });

    const bridge: ModsBridge = {
      status: async () => ({
        managedDir: '/tmp/mods',
        hookInstalled: true,
        hookFile: 'drydockmods.dll',
        clientBuild: null,
        buildSupported: null,
        installed: [
          {
            id: 'immersive-npcs',
            manifest: baseManifest({ default_enabled: false }),
            signed: true,
            broken: null,
            enabled: true,
            options: {},
            source: 'kit',
          },
        ],
        servers: [],
        logLines: [],
      }),
      catalog: async () => ({ updated: null, hookVersion: null, supportedBuilds: [], entries: [] }),
      install: async () => ({ ok: true }),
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

    const fullText = body.textContent;
    expect(fullText).not.toContain('Opt-in');
    expect(fullText).not.toContain(`${TEXT.modsManager.catalog.usesLabel}:`);
    dlg.close();
  });
});

describe('hyphenated mod ID longest-prefix matching', () => {
  const emptyDesign = {} as api.Design;
  const emptyCompanion = {} as api.Companion;

  it('resolves #osm1-x-immersive-npcs-seat to immersive-npcs across editor, diagnostics, and packs panel', () => {
    const known = ['immersive', 'immersive-npcs'];

    // 1. mod-behaviors-section.ts
    expect(extractMissingModId('#osm1-x-immersive-npcs-seat', known)).toBe('immersive-npcs');
    expect(extractMissingModId('#osm1-x-sys-power', known)).toBeNull();
    // Existing fallback without known list still works.
    expect(extractMissingModId('#osm1-x-missingmod-foo-bar')).toBe('missingmod');

    const registry = new ModFeatureRegistry(undefined, {
      ...EMPTY_MOD_FEATURE_CATALOG,
      mods: [
        {
          id: 'immersive',
          name: 'Immersive Base',
          version: '1.0.0',
          signed: true,
          source: 'kit',
          displays: [],
          objects: [],
          behaviors: [],
        },
      ],
    });
    // Disabled immersive-npcs is omitted from catalog.mods, but present in installed mod IDs.
    registry.setInstalledModIds(['immersive', 'immersive-npcs']);

    // 2. problems.ts
    const diags = collectModDiagnostics(emptyDesign, emptyCompanion, registry, {
      listParts: () => [{ id: 7, typeName: 'Mesh', group: 'Bridge #osm1-x-immersive-npcs-seat' }],
      facesOf: () => [],
    });
    expect(diags.some((d) => d.kind === 'missing-mod' && d.modId === 'immersive-npcs')).toBe(true);
    expect(diags.some((d) => d.modId === 'immersive')).toBe(false);

    // 3. mod-packs-panel.ts
    const refs = collectShipReferencedPacks(
      emptyDesign,
      emptyCompanion,
      registry,
      () => [{ id: 7, group: 'Bridge #osm1-x-immersive-npcs-seat' }],
    );
    expect(refs.map((r) => r.id)).toEqual(['immersive-npcs']);
  });

  it('does not call globalThis.drydockMods.status when ModFeatureRegistry is constructed with a custom loader', async () => {
    const statusSpy = vi.fn(async () => ({ installed: [{ id: 'ignored-mod', broken: null }] }));
    vi.stubGlobal('drydockMods', { status: statusSpy });

    const reg = new ModFeatureRegistry(async () => EMPTY_MOD_FEATURE_CATALOG);
    await reg.refresh();
    expect(statusSpy).not.toHaveBeenCalled();

    const customStatus = vi.fn(async () => ({ installed: [{ id: 'custom-disabled', broken: null }] }));
    const regWithStatus = new ModFeatureRegistry(async () => EMPTY_MOD_FEATURE_CATALOG, undefined, customStatus);
    await regWithStatus.refresh();
    expect(customStatus).toHaveBeenCalledTimes(1);
    expect(regWithStatus.getInstalledModIds()).toEqual(['custom-disabled']);
  });
});

describe('npc pack type, runtime_hidden, and self-folder assets', () => {
  it('validates default_enabled, runtime_hidden, pack_type npc, and discovers .png/.osmm/.osma ownFiles', async () => {
    const manifestJson = JSON.stringify({
      ...baseManifest({
        objects: [
          {
            id: 'npc-seat',
            name: 'NPC Seat',
            description: 'Marks a seat for NPCs.',
            category: 'utility',
            icon: 'marker',
            placement: 'floor',
            fallback: 'box',
            runtime_hidden: true,
            gizmo: { kind: 'pin' },
            tag: { family: 'custom', prefix: '#osm1-x-immersive-npcs-seat', format: '#osm1-x-immersive-npcs-seat' },
            params: [],
          },
        ],
      }),
      default_enabled: false,
    });
    const parsed = readManifest(manifestJson);
    expect(typeof parsed).toBe('object');
    if (typeof parsed !== 'string') {
      expect(parsed.default_enabled).toBe(false);
      expect(parsed.objects?.[0]?.runtime_hidden).toBe(true);
    }

    expect(typeof readManifest(JSON.stringify({ ...baseManifest(), default_enabled: 'yes' }))).toBe('string');
    expect(
      typeof readManifest(
        JSON.stringify({
          ...baseManifest({
            objects: [
              {
                id: 'bad',
                name: 'Bad',
                description: 'Bad runtime_hidden',
                category: 'utility',
                icon: 'marker',
                placement: 'floor',
                fallback: 'box',
                runtime_hidden: 'yes' as unknown as boolean,
                gizmo: { kind: 'pin' },
                tag: { family: 'custom', prefix: '#osm1-x-immersive-npcs-bad', format: '#osm1-x-immersive-npcs-bad' },
                params: [],
              },
            ],
          }),
        }),
      ),
    ).toBe('string');

    const { privateKey, publicHex } = makeTestKey();
    const kit = await makeTemp('mod-assets-');
    await writeModFolder(
      kit,
      baseManifest({ id: 'asset-mod' }),
      {
        'outfit_civilian.png': Buffer.from([1, 2, 3]),
        'prop_mug.osmm': Buffer.from([4, 5, 6]),
        'anim_idle.osma': Buffer.from([7, 8, 9]),
      },
      privateKey,
    );
    const found = await findMods({ kit, own: null }, publicHex);
    expect(found.mods).toHaveLength(1);
    const ownFiles = found.mods[0]?.ownFiles ?? {};
    expect(Object.keys(ownFiles).sort()).toEqual(['anim_idle.osma', 'outfit_civilian.png', 'prop_mug.osmm']);

    // npc pack-ref choices and EMPTY_MOD_FEATURE_CATALOG.
    expect(EMPTY_MOD_FEATURE_CATALOG.npcPacks).toEqual([]);
    const catalog: ModFeatureCatalog = {
      ...EMPTY_MOD_FEATURE_CATALOG,
      npcPacks: [{ id: 'my-npc-pack', name: 'My NPCs', version: '1.0.0', signed: true, source: 'kit' }],
    };
    expect(packRefChoicesForType(catalog, 'npc')).toEqual([{ id: 'my-npc-pack', name: 'My NPCs', signed: true }]);

    // Curated index entry carrying pack_type: "npc" and the 4 new uses.
    const indexBytes = Buffer.from(
      JSON.stringify({
        version: 1,
        updated: '2026-12-30',
        hooks: {},
        entries: [
          {
            id: 'npc-assets',
            name: 'NPC Assets',
            description: 'NPC pack',
            kind: 'assets',
            pack_type: 'npc',
            version: '1.0.0',
            api: [1, 3],
            sha256: 'a'.repeat(64),
            size: 1234,
            url: 'https://example.com/npc-assets.zip',
            uses: ['actors', 'world', 'ui', 'storage'],
            preview: true,
          },
        ],
      }),
      'utf8',
    );
    const indexSig = sign('sha256', indexBytes, { key: privateKey, dsaEncoding: 'ieee-p1363' }).toString('base64');
    const verified = verifyIndex(new Uint8Array(indexBytes), indexSig, publicHex);
    expect(typeof verified).toBe('object');
    if (typeof verified !== 'string') {
      expect(verified.entries[0]?.pack_type).toBe('npc');
      expect(verified.entries[0]?.uses).toEqual(['actors', 'world', 'ui', 'storage']);
    }
  });
});

describe('ModStorage sandboxed KV store', () => {
  it('round-trips loadAll/applyDeltas/get/set/del/list/restart reload and isolates mods', async () => {
    const base = await makeTemp('mod-kv-');
    const storage = new ModStorage(base);

    await storage.set('mod-a', 'npc:rel:01', new Uint8Array([1, 2, 3]));
    await storage.set('mod-a', 'npc:rel:02', new Uint8Array([4, 5]));
    await storage.set('mod-a', 'KeyA', new Uint8Array([10]));
    await storage.set('mod-a', 'keya', new Uint8Array([20]));
    await storage.set('mod-b', 'npc:rel:01', new Uint8Array([99]));

    expect(await storage.get('mod-a', 'npc:rel:01')).toEqual(new Uint8Array([1, 2, 3]));
    expect(await storage.get('mod-b', 'npc:rel:01')).toEqual(new Uint8Array([99]));
    expect(await storage.get('mod-a', 'KeyA')).toEqual(new Uint8Array([10]));
    expect(await storage.get('mod-a', 'keya')).toEqual(new Uint8Array([20]));
    expect(await storage.list('mod-a', 'npc:rel:')).toEqual(['npc:rel:01', 'npc:rel:02']);
    expect(await storage.list('mod-b', 'npc:')).toEqual(['npc:rel:01']);

    await storage.applyDeltas('mod-a', [
      { op: 'set', key: 'npc:rel:03', data: new Uint8Array([7, 8]) },
      { op: 'del', key: 'npc:rel:01' },
    ]);
    await storage.flushAll();

    // Restart reload with fresh ModStorage instance.
    const reloaded = new ModStorage(base);
    const allA = await reloaded.loadAll('mod-a');
    expect(Object.keys(allA).sort()).toEqual(['KeyA', 'keya', 'npc:rel:02', 'npc:rel:03']);
    expect(allA['npc:rel:03']).toEqual(new Uint8Array([7, 8]));
    expect(await reloaded.get('mod-a', 'npc:rel:01')).toBeNull();
    expect(await reloaded.get('mod-b', 'npc:rel:01')).toEqual(new Uint8Array([99]));

    // IPC handler bridge round-trip.
    const { publicHex } = makeTestKey();
    const h = makeTestHandlers(base, base, publicHex, reloaded);
    const loadedViaIpc = await h.loadModStorage('mod-a');
    expect(loadedViaIpc['npc:rel:02']).toEqual(new Uint8Array([4, 5]));
    expect(await h.flushModStorageDeltas('mod-a', [{ op: 'set', key: 'ipc:k', data: new Uint8Array([42]) }])).toEqual({ ok: true });
    expect(await reloaded.get('mod-a', 'ipc:k')).toEqual(new Uint8Array([42]));
    expect((await h.flushModStorageDeltas('../evil', [])).ok).toBe(false);
    // Reject malformed delta entries and oversized batches.
    for (const bad of [null, [null], [{}], [{ op: 'nope', key: 'k' }], [{ op: 'set', key: 'k', data: 'not-bytes' }], [{ op: 'del', key: 123 }]]) {
      expect((await h.flushModStorageDeltas('mod-a', bad)).ok).toBe(false);
    }
    const tooMany = Array.from({ length: MAX_STORE_KEYS * 4 + 1 }, (_, i) => ({ op: 'del' as const, key: `k${i}` }));
    expect((await h.flushModStorageDeltas('mod-a', tooMany)).ok).toBe(false);

    // Reject invalid modId even when modStorage is absent.
    const hNoStorage = makeTestHandlers(base, base, publicHex);
    await expect(hNoStorage.loadModStorage('../escape')).rejects.toThrow();
    await expect(hNoStorage.loadModStorage('UPPER')).rejects.toThrow();
    expect(await hNoStorage.loadModStorage('mod-a')).toEqual({});
  });

  it('uses net-delta accounting on overwrite and enforces key/value/count/total limits and traversal guards', async () => {
    const base = await makeTemp('mod-kv-lim-');
    const storage = new ModStorage(base);

    // Fill exactly MAX_STORE_TOTAL_BYTES across 16 keys of MAX_STORE_KEY_BYTES each (16 * 512 KB = 8 MB).
    expect(16 * MAX_STORE_KEY_BYTES).toBe(MAX_STORE_TOTAL_BYTES);
    const chunk = new Uint8Array(MAX_STORE_KEY_BYTES);
    chunk.fill(0xab);
    for (let i = 0; i < 16; i++) {
      await storage.set('full-mod', `k${i}`, chunk);
    }
    // Overwriting an existing key with the same size must succeed (no double-counting old bytes!).
    const updated = new Uint8Array(MAX_STORE_KEY_BYTES);
    updated.fill(0xcd);
    await expect(storage.set('full-mod', 'k0', updated)).resolves.toBeUndefined();
    expect((await storage.get('full-mod', 'k0'))?.[0]).toBe(0xcd);

    // Adding 1 more byte exceeds 8 MB total.
    await expect(storage.set('full-mod', 'overflow', new Uint8Array([1]))).rejects.toThrow();
    // Deleting a 512 KB key frees byte quota for a new 512 KB key.
    await storage.del('full-mod', 'k15');
    await expect(storage.set('full-mod', 'replacement', updated)).resolves.toBeUndefined();

    // Atomic batch rejection leaves prior state intact.
    await expect(
      storage.applyDeltas('full-mod', [
        { op: 'set', key: 'k1', data: new Uint8Array([1]) },
        { op: 'set', key: 'bad/key', data: new Uint8Array([1]) },
      ]),
    ).rejects.toThrow();
    expect((await storage.get('full-mod', 'k1'))?.byteLength).toBe(MAX_STORE_KEY_BYTES);

    // Single value > MAX_STORE_KEY_BYTES rejected.
    await expect(storage.set('lim-mod', 'big', new Uint8Array(MAX_STORE_KEY_BYTES + 1))).rejects.toThrow();

    // 1024 keys allowed, 1025th rejected.
    for (let i = 0; i < MAX_STORE_KEYS; i++) {
      await storage.set('cnt-mod', `k${i}`, new Uint8Array([1]));
    }
    await expect(storage.set('cnt-mod', 'k-overflow', new Uint8Array([1]))).rejects.toThrow();
    // Overwriting an existing key at 1024 keys still succeeds.
    await expect(storage.set('cnt-mod', 'k0', new Uint8Array([2]))).resolves.toBeUndefined();
    // Deleting a key frees key quota for a new key.
    await storage.del('cnt-mod', 'k1023');
    await expect(storage.set('cnt-mod', 'k-replacement', new Uint8Array([3]))).resolves.toBeUndefined();

    // Bad keys rejected.
    for (const badKey of ['', '../x', 'a/b', 'a\\b', 'a\0b', 'a..b', 'x'.repeat(97), 'bad key']) {
      await expect(storage.set('safe-mod', badKey, new Uint8Array([1]))).rejects.toThrow();
    }

    // Bad modIds rejected.
    for (const badModId of ['', '../escape', 'a/b', 'a\\b', 'a\0b', 'Upper', 'a']) {
      await expect(storage.set(badModId, 'ok', new Uint8Array([1]))).rejects.toThrow();
      await expect(storage.loadAll(badModId)).rejects.toThrow();
    }
  });

  it('does not mutate cache when atomic disk write fails and warns on corrupt or oversized store.json', async () => {
    const base = await makeTemp('mod-kv-fail-');
    const storage = new ModStorage(base);

    // Commit initial state.
    await storage.set('fail-mod', 'k1', new Uint8Array([1, 2, 3]));
    // Replace store.json with a directory so writeFileAtomic rename fails on Windows and Linux.
    const storeFile = join(base, 'fail-mod', 'store.json');
    await rm(storeFile);
    await mkdir(storeFile);

    await expect(
      storage.applyDeltas('fail-mod', [
        { op: 'set', key: 'k1', data: new Uint8Array([9]) },
        { op: 'set', key: 'k2', data: new Uint8Array([8]) },
      ]),
    ).rejects.toThrow();

    // Prior committed cache state must remain completely intact.
    expect(await storage.get('fail-mod', 'k1')).toEqual(new Uint8Array([1, 2, 3]));
    expect(await storage.get('fail-mod', 'k2')).toBeNull();
    expect(await storage.loadAll('fail-mod')).toEqual({ k1: new Uint8Array([1, 2, 3]) });

    // Warn on corrupt and oversized store.json instead of silently discarding.
    const warnSpy = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    await mkdir(join(base, 'corrupt-mod'), { recursive: true });
    await writeFile(join(base, 'corrupt-mod', 'store.json'), '{not-json', 'utf8');
    expect(await new ModStorage(base).loadAll('corrupt-mod')).toEqual({});
    expect(warnSpy).toHaveBeenCalledWith(expect.stringContaining('corrupt-mod'));

    warnSpy.mockClear();
    await mkdir(join(base, 'huge-mod'), { recursive: true });
    await writeFile(join(base, 'huge-mod', 'store.json'), Buffer.alloc(16 * 1024 * 1024 + 1, 0x20));
    expect(await new ModStorage(base).loadAll('huge-mod')).toEqual({});
    expect(warnSpy).toHaveBeenCalledWith(expect.stringContaining('huge-mod'));
    warnSpy.mockRestore();
  });

  it('refuses symlinked baseDir, modDir, and store.json on read path', async () => {
    const canSymlink = async (target: string, linkPath: string, type: 'file' | 'dir'): Promise<boolean> => {
      try {
        await symlink(target, linkPath, type);
        return true;
      } catch (e) {
        const code = (e as { code?: unknown }).code;
        if (code === 'EPERM' || code === 'EACCES' || code === 'ENOSYS') return false;
        throw e;
      }
    };

    const outside = await makeTemp('mod-kv-out-');
    const secretFile = join(outside, 'secret.json');
    await writeFile(secretFile, JSON.stringify({ secret: Buffer.from('nope').toString('base64') }), 'utf8');

    // 1. Symlinked store.json
    const base1 = await makeTemp('mod-kv-sym-file-');
    await mkdir(join(base1, 'sym-mod'), { recursive: true });
    if (!(await canSymlink(secretFile, join(base1, 'sym-mod', 'store.json'), 'file'))) return;
    await expect(new ModStorage(base1).loadAll('sym-mod')).rejects.toThrow(/symlink/i);

    // 2. Symlinked modDir
    const base2 = await makeTemp('mod-kv-sym-dir-');
    if (await canSymlink(outside, join(base2, 'sym-mod'), 'dir')) {
      await expect(new ModStorage(base2).loadAll('sym-mod')).rejects.toThrow(/symlink/i);
    }

    // 3. Symlinked baseDir
    const parent3 = await makeTemp('mod-kv-sym-root-');
    const linkRoot = join(parent3, 'linked-root');
    if (await canSymlink(outside, linkRoot, 'dir')) {
      await expect(new ModStorage(linkRoot).loadAll('sym-mod')).rejects.toThrow(/symlink/i);
    }
  });
});

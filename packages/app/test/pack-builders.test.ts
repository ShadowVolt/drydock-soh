// SPDX-License-Identifier: MIT
// Unit tests for Stage 4A: pack-builder-common, voice-pack-builder (19 events),
// klaxon-pack-builder (7 events), 2 MB/16 MB enforcement, no-hyphen & reserved ID validation,
// Open Existing Pack… round-trip, and ModsManagerDialog Advanced Dev Folders wiring.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ModsBridge, PackBuilderOpenResult } from '../src/preload/mods-bridge';
import {
  createPackBuilderFrame,
  formatPackBytes,
  MAX_PACK_AUDIO_CLIP_BYTES,
  MAX_PACK_AUDIO_TOTAL_BYTES,
  validatePackMeta,
  type PackBuilderDraft,
} from '../src/renderer/mods/pack-builder-common';
import {
  createVoicePackBuilder,
  MAX_VOICE_CLIP_BYTES,
  MAX_VOICE_PACK_BYTES,
  validateVoicePackClips,
  VOICE_EVENT_GROUPS,
  VOICE_EVENT_IDS,
} from '../src/renderer/mods/voice-pack-builder';
import {
  createKlaxonPackBuilder,
  KLAXON_EVENT_IDS,
  KLAXON_EVENTS,
  LOOPABLE_KLAXON_EVENTS,
  MAX_KLAXON_CLIP_BYTES,
  MAX_KLAXON_PACK_BYTES,
  validateKlaxonPackClips,
} from '../src/renderer/mods/klaxon-pack-builder';
import { installFakeDom, type FakeEl } from './helpers/fake-dom';

vi.mock('../src/renderer/mods/model-pack-builder', () => ({
  createModelPackBuilder: () => {
    const el = document.createElement('div');
    el.dataset['stub'] = 'models';
    return { element: el, dispose: () => el.remove() };
  },
}));

vi.mock('../src/renderer/mods/display-pack-builder', () => ({
  createDisplayPackBuilder: () => {
    const el = document.createElement('div');
    el.dataset['stub'] = 'displays';
    return { element: el, dispose: () => el.remove() };
  },
}));

vi.mock('../src/renderer/mods/dev-folders-panel', () => ({
  createDevFoldersPanel: () => {
    const el = document.createElement('div');
    el.dataset['stub'] = 'dev-folders';
    return { element: el, refresh: async () => undefined, dispose: () => el.remove() };
  },
}));

import { ModsManagerDialog } from '../src/renderer/mods/mods-manager-dialog';

const appDir = fileURLToPath(new URL('..', import.meta.url));
const MB = 1024 * 1024;

function makeFakeBridge(overrides: Partial<ModsBridge> = {}): ModsBridge {
  return {
    status: async () => ({
      managedDir: 'C:\\mods',
      hookInstalled: true,
      hookFile: 'drydockmods.dll',
      clientBuild: null,
      buildSupported: null,
      installed: [],
      servers: [],
      logLines: [],
    }),
    catalog: async () => ({
      updated: null,
      hookVersion: null,
      supportedBuilds: [],
      entries: [],
    }),
    install: async () => ({ ok: true }),
    remove: async () => ({ ok: true }),
    setEnabled: async () => ({ ok: true }),
    setOption: async () => ({ ok: true }),
    setServers: async () => ({ ok: true }),
    launch: async () => ({ launched: true }),
    inspectSoh: async () => [],
    installSohPacks: async () => ({ ok: true, installed: [] }),
    openLog: async () => ({ ok: true }),
    ...overrides,
  };
}

async function flushMicrotasks(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
  await new Promise((r) => setTimeout(r, 0));
}

describe('pack-builder-common validation & formatting', () => {
  it('enforces no-hyphen IDs for models/displays and rejects reserved display pack IDs', () => {
    const base = { name: 'Pack', version: '1.0.0', description: 'Test pack.' };

    // voice & klaxon allow hyphens
    expect(validatePackMeta({ ...base, id: 'my-voice-pack' }, 'voice')).toEqual([]);
    expect(validatePackMeta({ ...base, id: 'my-klaxon-pack' }, 'klaxon')).toEqual([]);

    // models & displays reject hyphens and underscores
    expect(validatePackMeta({ ...base, id: 'my-models' }, 'models').some((e) => e.includes('no hyphens'))).toBe(true);
    expect(validatePackMeta({ ...base, id: 'my_displays' }, 'displays').some((e) => e.includes('no hyphens'))).toBe(true);
    expect(validatePackMeta({ ...base, id: 'mymodels1' }, 'models')).toEqual([]);
    expect(validatePackMeta({ ...base, id: 'mydisplays1' }, 'displays')).toEqual([]);

    // reserved display pack IDs rejected
    for (const reserved of ['anim', 'light', 'model', 'x']) {
      const errs = validatePackMeta({ ...base, id: reserved }, 'displays');
      expect(errs.length, `reserved id "${reserved}"`).toBeGreaterThan(0);
    }
    // reserved ID 'x' is also rejected for models because length < 2
    expect(validatePackMeta({ ...base, id: 'x' }, 'models').length).toBeGreaterThan(0);

    // semver, name, description
    expect(validatePackMeta({ id: 'okpack', name: '', version: '1.0', description: '' }, 'voice').length).toBe(3);
  });

  it('formats byte counts cleanly', () => {
    expect(formatPackBytes(0)).toBe('0 B');
    expect(formatPackBytes(-5)).toBe('0 B');
    expect(formatPackBytes(512)).toBe('512 B');
    expect(formatPackBytes(2048)).toBe('2.0 KB');
    expect(formatPackBytes(2.5 * MB)).toBe('2.5 MB');
  });
});

describe('Voice Pack Builder (19 events) & Klaxon Pack Builder (7 events)', () => {
  let dom: ReturnType<typeof installFakeDom>;

  beforeEach(() => {
    dom = installFakeDom();
  });

  afterEach(() => {
    dom.restore();
  });

  it('exposes all 19 canonical voice.schema.json events in 5 groups', () => {
    expect(VOICE_EVENT_GROUPS.map((g) => g.name)).toEqual([
      'Alerts',
      'Combat & Shields',
      'Hull & Systems',
      'Resources',
      'FTL',
    ]);
    expect(VOICE_EVENT_IDS).toHaveLength(19);
    expect(new Set(VOICE_EVENT_IDS).size).toBe(19);
    expect(VOICE_EVENT_IDS).toEqual([
      'alert_red',
      'alert_yellow',
      'alert_green',
      'missile_incoming',
      'shields_half',
      'shields_low',
      'shields_down',
      'hull_75',
      'hull_50',
      'hull_25',
      'hull_10',
      'system_damaged',
      'system_lost',
      'power_low',
      'fuel_low',
      'life_support_low',
      'ftl_charging',
      'ftl_ready',
      'ftl_engaged',
    ]);

    const handle = createVoicePackBuilder();
    const root = handle.element as unknown as FakeEl;
    expect(root.querySelectorAll('.pack-event-card')).toHaveLength(19);
    expect(root.querySelector('.pack-audio-progress')?.textContent).toBe('0 / 19 events mapped');
    expect(root.querySelector('.pack-meter-label')?.textContent).toBe('0.0 / 16.0 MB');
    handle.dispose();
  });

  it('exposes all 7 canonical klaxon.schema.json events with Loop Test toggles', () => {
    expect(KLAXON_EVENTS).toHaveLength(7);
    expect(KLAXON_EVENT_IDS).toEqual([
      'klaxon_red',
      'klaxon_yellow',
      'klaxon_chime',
      'alert_green',
      'missile_incoming',
      'explosion',
      'plasma_crackle',
    ]);
    expect(LOOPABLE_KLAXON_EVENTS.has('klaxon_red')).toBe(true);
    expect(LOOPABLE_KLAXON_EVENTS.has('klaxon_yellow')).toBe(true);
    expect(LOOPABLE_KLAXON_EVENTS.has('plasma_crackle')).toBe(true);

    const handle = createKlaxonPackBuilder();
    const root = handle.element as unknown as FakeEl;
    expect(root.querySelectorAll('.pack-event-card')).toHaveLength(7);
    expect(root.querySelectorAll('.pack-loop-toggle')).toHaveLength(7);
    expect(root.querySelector('.pack-audio-progress')?.textContent).toBe('0 / 7 events mapped');
    expect(root.querySelector('.pack-meter-label')?.textContent).toBe('0.0 / 16.0 MB');
    handle.dispose();
  });

  it('enforces 2 MB per clip and 16 MB per pack budgets and 16 variants/event', () => {
    expect(MAX_VOICE_CLIP_BYTES).toBe(MAX_PACK_AUDIO_CLIP_BYTES);
    expect(MAX_KLAXON_CLIP_BYTES).toBe(2 * MB);
    expect(MAX_VOICE_PACK_BYTES).toBe(MAX_PACK_AUDIO_TOTAL_BYTES);
    expect(MAX_KLAXON_PACK_BYTES).toBe(16 * MB);

    // Empty pack rejected
    expect(validateVoicePackClips(new Map()).some((e) => e.includes('at least one'))).toBe(true);
    expect(validateKlaxonPackClips(new Map()).some((e) => e.includes('at least one'))).toBe(true);

    // Over 2 MB clip rejected
    const bigClip = new Uint8Array(2 * MB + 1);
    const voiceOver = new Map([['alert_red', [{ fileName: 'big.wav', bytes: bigClip, durationSec: null }]]]);
    expect(validateVoicePackClips(voiceOver).some((e) => e.includes('2.0 MB'))).toBe(true);

    const klaxonOver = new Map([['klaxon_red', [{ fileName: 'big.ogg', bytes: bigClip, durationSec: null }]]]);
    expect(validateKlaxonPackClips(klaxonOver).some((e) => e.includes('2.0 MB'))).toBe(true);

    // Over 16 MB total pack rejected (9 distinct 1.9 MB clips = 17.1 MB)
    const almost2Mb = new Uint8Array(Math.floor(1.9 * MB));
    const manyVoice = new Map(
      VOICE_EVENT_IDS.slice(0, 9).map((id, i) => [id, [{ fileName: `clip_${i}.ogg`, bytes: almost2Mb, durationSec: null }]]),
    );
    expect(validateVoicePackClips(manyVoice).some((e) => e.includes('16.0 MB'))).toBe(true);

    // Over 16 variants on a single event rejected
    const small = new Uint8Array(64);
    const seventeen = Array.from({ length: 17 }, (_, i) => ({ fileName: `v_${i}.wav`, bytes: small, durationSec: null }));
    expect(validateKlaxonPackClips(new Map([['explosion', seventeen]])).some((e) => e.includes('16 variants'))).toBe(true);
  });

  it('round-trips Open Existing Pack… for signed voice pack and enables Bundle in Open Ship', async () => {
    const clipBytes = new Uint8Array([0x52, 0x49, 0x46, 0x46, 0x01, 0x02]);
    const voiceJsonBytes = new TextEncoder().encode(
      JSON.stringify({ alert_red: ['red_alert.wav'], ftl_ready: ['ftl_ready.ogg'] }),
    );
    const openResult: PackBuilderOpenResult = {
      ok: true,
      source: 'C:\\packs\\star-voice.zip',
      signed: true,
      manifest: {
        id: 'star-voice',
        name: 'Star Voice',
        description: 'Bridge voice pack.',
        version: '1.2.3',
        api: [1, 1],
        kind: 'assets',
        pack_type: 'voice',
        displays: [],
        uses: [],
        native: null,
        preview: null,
        options: [],
        mixins: [],
        files: {},
      },
      files: {
        'voice.json': voiceJsonBytes,
        'red_alert.wav': clipBytes,
        'ftl_ready.ogg': clipBytes,
      },
      errors: [],
    };
    const bundledSet = vi.fn(async (ids: readonly string[]) => ({
      ok: true,
      packs: [],
      totalBytes: 0,
      maxBytes: 25 * MB,
      dirty: true,
      ids,
    }));
    (globalThis as unknown as { drydockMods?: ModsBridge }).drydockMods = makeFakeBridge({
      packBuilderOpen: async () => openResult,
      bundledPacksList: async () => ({
        ok: true,
        packs: [],
        totalBytes: 0,
        maxBytes: 25 * MB,
        dirty: false,
      }),
      bundledPacksSet: bundledSet,
    });

    const handle = createVoicePackBuilder();
    const root = handle.element as unknown as FakeEl;
    const bundleBtn = root.querySelector('[data-action="bundle"]')!;
    expect(bundleBtn.disabled).toBe(true);

    root.querySelector('[data-action="open"]')!.click();
    await flushMicrotasks();

    expect((root.querySelector('[data-meta-field="id"]') as FakeEl).value).toBe('star-voice');
    expect((root.querySelector('[data-meta-field="version"]') as FakeEl).value).toBe('1.2.3');
    expect(root.querySelector('.pack-audio-progress')?.textContent).toBe('2 / 19 events mapped');
    expect(root.text()).toContain('red_alert.wav');
    expect(root.text()).toContain('ftl_ready.ogg');
    expect(bundleBtn.disabled).toBe(false);

    bundleBtn.click();
    await flushMicrotasks();
    expect(bundledSet).toHaveBeenCalledWith(['star-voice']);

    handle.dispose();
    delete (globalThis as unknown as { drydockMods?: ModsBridge }).drydockMods;
  });

  it('round-trips Open Existing Pack… in pack-builder-common frame directly', async () => {
    let loaded: PackBuilderDraft | null = null;
    (globalThis as unknown as { drydockMods?: ModsBridge }).drydockMods = makeFakeBridge({
      packBuilderOpen: async () => ({
        ok: true,
        source: 'C:\\packs\\customdisp',
        signed: false,
        manifest: {
          id: 'customdisp',
          name: 'Custom Disp',
          description: 'Disp pack.',
          version: '2.0.0',
          api: [1, 1],
          kind: 'assets',
          pack_type: 'displays',
          displays: [],
          uses: [],
          native: null,
          preview: null,
          options: [],
          mixins: [],
          files: {},
        },
        files: {
          'displays.json': new TextEncoder().encode('{"displays":[]}'),
        },
        errors: [],
      }),
    });

    const frame = createPackBuilderFrame({
      kind: 'displays',
      title: 'Display Pack Builder',
      getDraft: () => ({ kind: 'displays', meta: frame.getMeta(), files: [] }),
      validate: () => [],
      onLoadDraft: (d) => {
        loaded = d;
      },
    });
    const root = frame.element as unknown as FakeEl;
    root.querySelector('[data-action="open"]')!.click();
    await flushMicrotasks();

    expect(loaded).not.toBeNull();
    expect(loaded!.kind).toBe('displays');
    expect(loaded!.meta.id).toBe('customdisp');
    expect(loaded!.files.map((f) => f.name)).toEqual(['displays.json']);
    expect(root.querySelector('[data-action="bundle"]')!.disabled).toBe(true);
    frame.dispose();
    delete (globalThis as unknown as { drydockMods?: ModsBridge }).drydockMods;
  });
});

describe('ModsManagerDialog Advanced Dev Folders wiring & theme hygiene', () => {
  let dom: ReturnType<typeof installFakeDom>;

  beforeEach(() => {
    dom = installFakeDom();
  });

  afterEach(() => {
    dom.restore();
  });

  it('keeps Mods Manager focused on Installed/Catalog/Advanced and mounts dev-folders in Advanced', async () => {
    const dialog = new ModsManagerDialog(makeFakeBridge());
    dialog.open();
    await flushMicrotasks();

    const tabs = dom.body.querySelectorAll('.mods-tab-btn').map((b) => b.textContent);
    expect(tabs).toEqual(['Installed', 'Catalog', 'Advanced']);
    expect(dom.body.querySelector('[data-action="create-pack"]')).toBeNull();
    expect(dom.body.querySelector('.mods-create-dev')).toBeNull();

    dom.body.querySelector('[data-tab="advanced"]')!.click();
    expect(dom.body.querySelector('[data-stub="dev-folders"]')).not.toBeNull();

    const pickClientBtn = dom.body.querySelector('[data-action="pick-client"]');
    expect(pickClientBtn).not.toBeNull();
    expect(pickClientBtn!.textContent).toBe('Browse…');

    dialog.close();
    expect(dom.body.querySelector('.mods-manager-backdrop')).toBeNull();
  });

  it('contains zero literal hex colors or rgba() in mods-manager.css and follows spacing scale', () => {
    const css = readFileSync(join(appDir, 'src/renderer/mods/mods-manager.css'), 'utf8');
    expect(css).not.toMatch(/#[0-9a-fA-F]{3,8}\b|\b(?:rgba?|hsla?)\(/);
    const off: string[] = [];
    for (const m of css.matchAll(/(?<![\w-])(?:padding|margin|gap)(?:-[a-z]+)?\s*:\s*([^;}]+)/g)) {
      for (const px of m[1]!.matchAll(/-?(\d+(?:\.\d+)?)px/g)) {
        if (![0, 2, 4, 8, 12, 16, 24].includes(Number(px[1]))) off.push(m[0].trim());
      }
    }
    expect(off).toEqual([]);
  });
});

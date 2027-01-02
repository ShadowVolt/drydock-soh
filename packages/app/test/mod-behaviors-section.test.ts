// SPDX-License-Identifier: MIT
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ModFeatureCatalog, ModManifest } from '../src/shared/mods/protocol';
import type { ModCatalogView, ModManagerStatus, ModsBridge } from '../src/preload/mods-bridge';
import { ModFeatureRegistry, type ModFeatureModEntryWithTagId } from '../src/renderer/mods/feature-registry';
import { ModsManagerDialog } from '../src/renderer/mods/mods-manager-dialog';
import {
  ModBehaviorsSection,
  animRangeToHuman,
  animSpeedToHuman,
  animSpeedUnit,
  animRangeUnit,
  extractMissingModId,
  formatByteCounter,
  humanRangeToAnimTenths,
  humanSpeedToAnimTenths,
  packRefChoicesForType,
  validateTextParam,
} from '../src/renderer/view/mod-behaviors-section';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

function makeCatalog(): ModFeatureCatalog {
  return {
    mods: [
      {
        id: 'myfx',
        name: 'My Effects',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        displays: [{ kind: 'tactical', hologram: false }],
        objects: [],
        behaviors: [
          {
            id: 'steam',
            name: 'Steam Vent',
            description: 'Emits steam puffs with all 9 param types.',
            category: 'effects',
            icon: 'flame',
            gizmo: { kind: 'cone', angle_deg: 25 },
            tag: {
              family: 'custom',
              prefix: '#osm1-x-myfx-steam',
              format: '#osm1-x-myfx-steam[-m{mode}][-n{count}][-r{rate}][-c{tint}][{lit}][-a{axis}][-t{trigger}][-l{label}][-p{voice}]',
            },
            params: [
              {
                id: 'mode',
                name: 'Mode',
                type: 'choice',
                choices: [
                  { value: 'soft', name: 'Soft' },
                  { value: 'blast', name: 'Blast' },
                ],
                default: 'soft',
              },
              { id: 'count', name: 'Count', type: 'number', min: 1, max: 50, step: 1, default: 5 },
              { id: 'rate', name: 'Rate', type: 'range', min: 1, max: 20, step: 1, default: 8, unit: '/s' },
              { id: 'tint', name: 'Tint', type: 'color', default: 'ffffff' },
              { id: 'lit', name: 'Lit', type: 'toggle', default: false, on_token: '-lit' },
              { id: 'axis', name: 'Axis', type: 'axis', default: 'z' },
              { id: 'trigger', name: 'Trigger', type: 'trigger', default: 'always' },
              { id: 'label', name: 'Label', type: 'text', default: 'vent1', max_length: 12 },
              { id: 'voice', name: 'Voice Pack', type: 'pack-ref', pack_type: 'voice', default: 'vp1' },
            ],
          },
        ],
      },
    ],
    displayPacks: [
      {
        id: 'hudpack',
        name: 'HUD Pack',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        pack: {
          displays: [
            {
              kind: 'sensor_holo',
              name: 'Sensor Hologram',
              hologram: true,
              background: '000000',
              looks: [
                { id: 0, name: 'Cyan', primary: '00ffff', accent: '0088ff', warn: 'ffaa00', crit: 'ff3333', bg: '001122', text: 'ffffff' },
                { id: 1, name: 'Amber', primary: 'ffaa00', accent: 'ff6600', warn: 'ffff00', crit: 'ff0000', bg: '110800', text: 'ffffff' },
              ],
              widgets: [],
            },
          ],
        },
      },
    ],
    modelPacks: [
      {
        id: 'myrig',
        name: 'Warp Rigs',
        version: '1.0.0',
        signed: true,
        source: 'installed',
        pack: {
          rigs: [
            { id: 'warp_core', name: 'Warp Core', nodes: [] },
            { id: 'reactor_ring', name: 'Reactor Ring', nodes: [] },
          ],
        },
        rigSummaries: [
          {
            packId: 'myrig',
            rigId: 'warp_core',
            name: 'Warp Core',
            nodeCount: 2,
            triangleCount: 240,
            boundsMin: [-2, -2, -4],
            boundsMax: [2, 2, 4],
            rig: { id: 'warp_core', name: 'Warp Core', nodes: [] },
          },
          {
            packId: 'myrig',
            rigId: 'reactor_ring',
            name: 'Reactor Ring',
            nodeCount: 1,
            triangleCount: 120,
            boundsMin: [-3, -3, -1],
            boundsMax: [3, 3, 1],
            rig: { id: 'reactor_ring', name: 'Reactor Ring', nodes: [] },
          },
        ],
      },
    ],
    voicePacks: [
      { id: 'vp1', name: 'Computer Alpha', version: '1.0.0', signed: true, source: 'installed', packType: 'voice' },
      { id: 'vp2', name: 'Dev Voice', version: '1.0.0', signed: false, source: 'dev', packType: 'voice' },
    ],
    klaxonPacks: [],
  };
}

function asFake(el: unknown): FakeEl {
  return el as FakeEl;
}

describe('ModBehaviorsSection', () => {
  let dom: ReturnType<typeof installFakeDom>;

  beforeEach(() => {
    dom = installFakeDom();
  });

  afterEach(() => {
    dom.restore();
  });

  it('converts motion human units accurately for spin/hinge/slide/bob/pulse', () => {
    expect(animSpeedUnit('spin')).toBe('deg/s');
    expect(animSpeedUnit('slide')).toBe('Hz');
    expect(animRangeUnit('spin')).toBe('');
    expect(animRangeUnit('hinge')).toBe('deg');
    expect(animRangeUnit('slide')).toBe('ft');
    expect(animRangeUnit('bob')).toBe('ft');
    expect(animRangeUnit('pulse')).toBe('%');

    expect(animSpeedToHuman('spin', 455)).toBe(45.5);
    expect(humanSpeedToAnimTenths('spin', 45.5)).toBe(455);
    expect(animRangeToHuman('hinge', 900)).toBe(90);
    expect(humanRangeToAnimTenths('pulse', 12.5)).toBe(125);
  });

  it('validates text params and lists pack-ref choices by pack type', () => {
    expect(validateTextParam('hello_world', 32)).toBeNull();
    expect(validateTextParam('has space', 32)).toMatch(/whitespace/i);
    expect(validateTextParam('a'.repeat(13), 12)).toMatch(/at most 12/i);
    expect(extractMissingModId('#osm1-x-missingmod-foo-bar')).toBe('missingmod');
    expect(extractMissingModId('#osm1-otherpack-holo')).toBe('otherpack');
    expect(extractMissingModId('#osd1-unknown')).toBeNull();

    const choices = packRefChoicesForType(makeCatalog(), 'voice');
    expect(choices.map((c) => c.id)).toEqual(['vp1', 'vp2']);
    expect(formatByteCounter('Brücke').bytes).toBe(7);
  });

  it('renders Display Card with code mods + displays packs, eligibility badge, and one-click fix', () => {
    const registry = new ModFeatureRegistry(undefined, makeCatalog());
    const applied: string[] = [];
    const fixed = vi.fn();

    const sec = new ModBehaviorsSection({
      registry,
      onApplyGroup: (g) => applied.push(g),
      checkEligibility: () => ({ flat: true, rectangular: true, painted: true, glow: false, level: true, hologram: true }),
      onFixEligibility: fixed,
    });
    sec.show('Bridge #osm1-hudpack-sensor_holo-1h-z120-up', 7);

    const root = asFake(sec.element);
    const card = root.querySelector('[data-card="display"]');
    expect(card).not.toBeNull();

    const kindSel = card!.querySelector('[data-field="display-kind"]')!;
    expect(kindSel.options.map((o) => o.value)).toEqual(['tactical', 'hudpack:sensor_holo']);
    expect(kindSel.value).toBe('hudpack:sensor_holo');

    const lookSel = card!.querySelector('[data-field="display-look"]')!;
    expect(lookSel.options.map((o) => o.textContent)).toEqual(['Cyan', 'Amber']);
    expect(lookSel.value).toBe('1');

    const badge = card!.querySelector('.mod-eligibility')!;
    expect(badge.dataset.status).toBe('hint');
    card!.querySelector('[data-action="fix-eligibility"]')!.click();
    expect(fixed).toHaveBeenCalledTimes(1);

    // Toggle high contrast off -> commits single updated group string.
    const high = card!.querySelector('[data-field="display-high"]')!;
    high.checked = false;
    high.fire('change');
    expect(applied.at(-1)).toBe('Bridge #osm1-hudpack-sensor_holo-1-z120-up');

    sec.dispose();
  });

  it('renders Motion Card with Play & Open Motion Editor shortcuts and hides range for Spin', () => {
    const registry = new ModFeatureRegistry(undefined, makeCatalog());
    const applied: string[] = [];
    const onPlay = vi.fn();
    const onOpenEditor = vi.fn();

    const sec = new ModBehaviorsSection({
      registry,
      onApplyGroup: (g) => applied.push(g),
      isPlaying: () => false,
      onTogglePlay: onPlay,
      onOpenMotionEditor: onOpenEditor,
    });
    sec.show('Radar #osm1-anim-spin-z-s300-tpwr-plo', 2);

    const card = asFake(sec.element).querySelector('[data-card="motion"]')!;
    expect(card.querySelector('[data-field="motion-range"]')).toBeNull();
    expect(card.querySelector('[data-field="motion-speed"]')!.value).toBe('30');
    expect(card.querySelector('[data-field="motion-pivot"]')!.value).toBe('lo');

    card.querySelector('[data-action="motion-play"]')!.click();
    card.querySelector('[data-action="open-motion-editor"]')!.click();
    expect(onPlay).toHaveBeenCalledTimes(1);
    expect(onOpenEditor).toHaveBeenCalledTimes(1);

    // Switch Spin -> Hinge: range control appears and commits.
    const kind = card.querySelector('[data-field="motion-kind"]')!;
    kind.value = 'hinge';
    kind.fire('change');
    expect(applied.at(-1)).toContain('#osm1-anim-hinge-z-');
    expect(asFake(sec.element).querySelector('[data-field="motion-range"]')).not.toBeNull();

    sec.dispose();
  });

  it('renders Mod Light Card with color readout, range slider, Point/Spot toggle + cone angle, and behavior', () => {
    const registry = new ModFeatureRegistry(undefined, makeCatalog());
    const applied: string[] = [];
    const sec = new ModBehaviorsSection({ registry, onApplyGroup: (g) => applied.push(g) });
    sec.show('Lamp #osm1-light-2288ff-r45-bpulse', 3);

    const card = asFake(sec.element).querySelector('[data-card="light"]')!;
    expect(card.querySelector('[data-readout="light-hex"]')!.textContent).toBe('#2288FF');
    expect(card.querySelector('[data-field="light-range"]')!.value).toBe('45');
    expect(card.querySelector('[data-field="light-cone"]')).toBeNull();

    // Switch Point -> Spot.
    const mode = card.querySelector('[data-field="light-mode"]')!;
    mode.value = 'spot';
    mode.fire('change');
    expect(applied.at(-1)).toBe('Lamp #osm1-light-2288ff-r45-bpulse-c35');
    expect(asFake(sec.element).querySelector('[data-field="light-cone"]')!.value).toBe('35');

    sec.dispose();
  });

  it('renders Custom Model Rig Card with pack/rig dropdowns and Show Fallback Mesh toggle', () => {
    const registry = new ModFeatureRegistry(undefined, makeCatalog());
    const applied: string[] = [];
    const onToggleFallback = vi.fn();

    const sec = new ModBehaviorsSection({
      registry,
      onApplyGroup: (g) => applied.push(g),
      isShowingFallback: () => true,
      onToggleFallback,
    });
    sec.show('Core #osm1-model-myrig-warp_core-tftl', 9);

    const card = asFake(sec.element).querySelector('[data-card="model"]')!;
    expect(card.querySelector('[data-field="model-pack"]')!.value).toBe('myrig');
    expect(card.querySelector('[data-field="model-rig"]')!.options.map((o) => o.value)).toEqual(['warp_core', 'reactor_ring']);

    const fb = card.querySelector('[data-field="model-fallback"]')!;
    expect(fb.checked).toBe(true);
    fb.checked = false;
    fb.fire('change');
    expect(onToggleFallback).toHaveBeenCalledWith(9, false);

    const rigSel = card.querySelector('[data-field="model-rig"]')!;
    rigSel.value = 'reactor_ring';
    rigSel.fire('change');
    expect(applied.at(-1)).toBe('Core #osm1-model-myrig-reactor_ring-tftl');

    sec.dispose();
  });

  it('auto-renders Generic Manifest Behavior Card for all 9 param types and validates text live', () => {
    const registry = new ModFeatureRegistry(undefined, makeCatalog());
    const applied: string[] = [];
    const sec = new ModBehaviorsSection({ registry, onApplyGroup: (g) => applied.push(g) });
    sec.show('Eng #osm1-x-myfx-steam-msoft-n5-r8-cffffff-az-talways-lvent1-pvp1', 4);

    const card = asFake(sec.element).querySelector('[data-card="custom"]')!;
    for (const id of ['mode', 'count', 'rate', 'tint', 'lit', 'axis', 'trigger', 'label', 'voice']) {
      expect(card.querySelector(`[data-field="param-${id}"]`), id).not.toBeNull();
    }
    const voiceSel = card.querySelector('[data-field="param-voice"]')!;
    expect(voiceSel.options.map((o) => o.value)).toEqual(['', 'vp1', 'vp2']);

    // Invalid text with whitespace is refused live without calling onApplyGroup.
    const labelInput = card.querySelector('[data-field="param-label"]')!;
    labelInput.value = 'bad label';
    labelInput.fire('input');
    expect(labelInput.getAttribute('aria-invalid')).toBe('true');
    labelInput.fire('change');
    expect(applied).toHaveLength(0);

    // Valid text commits cleanly.
    labelInput.value = 'vent2';
    labelInput.fire('input');
    expect(labelInput.getAttribute('aria-invalid')).toBeNull();
    labelInput.fire('change');
    expect(applied.at(-1)).toContain('-lvent2');

    sec.dispose();
  });

  it('preserves missing mod / unrecognized tags verbatim with Mod Manager link and Remove Tag', () => {
    const registry = new ModFeatureRegistry(undefined, makeCatalog());
    const applied: string[] = [];
    const openMods = vi.fn();

    const sec = new ModBehaviorsSection({
      registry,
      onApplyGroup: (g) => applied.push(g),
      onOpenModManager: openMods,
    });
    sec.show('Bridge #osm1-x-unknownmod-thruster-r9 #osm1-ghostpack-panel', 5);

    const missing = asFake(sec.element).querySelectorAll('[data-card="missing"]');
    expect(missing).toHaveLength(2);
    expect(missing[0]!.text()).toContain('Requires mod ghostpack');
    expect(missing[1]!.text()).toContain('Requires mod unknownmod');

    missing[1]!.querySelector('[data-action="open-mod-manager"]')!.click();
    expect(openMods).toHaveBeenCalledTimes(1);

    // Removing one missing tag preserves the room prefix and the other missing tag verbatim.
    missing[1]!.querySelector('[data-action="remove-missing-tag"]')!.click();
    expect(applied.at(-1)).toBe('Bridge #osm1-ghostpack-panel');

    sec.dispose();
  });

  it('supports searchable + Add Mod Behavior menu and refuses raw group edits over 127 UTF-8 bytes', () => {
    const registry = new ModFeatureRegistry(undefined, makeCatalog());
    const applied: string[] = [];
    const sec = new ModBehaviorsSection({ registry, onApplyGroup: (g) => applied.push(g) });
    sec.show('Brücke', 11);

    const root = asFake(sec.element);
    root.querySelector('[data-action="add-mod-behavior"]')!.click();
    const search = root.querySelector('[data-field="add-behavior-search"]')!;
    search.value = 'steam';
    search.fire('input');
    const steamBtn = root.querySelector('[data-behavior-id="myfx:steam"]');
    expect(steamBtn).not.toBeNull();
    steamBtn!.click();
    expect(applied.at(-1)).toContain('Brücke #osm1-x-myfx-steam');

    // Advanced raw group <details> is collapsed by default and refuses >127 UTF-8 bytes (multi-byte aware).
    const details = root.querySelector('[data-section="raw-group"]')!;
    expect(details.open).toBe(false);
    const rawInput = root.querySelector('[data-field="raw-group"]')!;
    const before = applied.length;
    // 64 × 'ü' = 128 UTF-8 bytes (only 64 JS chars!).
    rawInput.value = 'ü'.repeat(64);
    rawInput.fire('input');
    expect(root.querySelector('[data-readout="raw-group-bytes"]')!.textContent).toBe('128 / 127 bytes');
    root.querySelector('[data-action="apply-raw-group"]')!.click();
    expect(applied).toHaveLength(before);
    expect(root.querySelector('[data-error="raw-group-error"]')!.hidden).toBe(false);

    // 63 × 'ü' = 126 UTF-8 bytes succeeds.
    rawInput.value = 'ü'.repeat(63);
    rawInput.fire('input');
    expect(root.querySelector('[data-readout="raw-group-bytes"]')!.textContent).toBe('126 / 127 bytes');
    root.querySelector('[data-action="apply-raw-group"]')!.click();
    expect(applied.at(-1)).toBe('ü'.repeat(63));

    sec.dispose();
  });

  it('exposes -f height and -holo controls on Display Card and upgrades #osd1- to #osd2-', () => {
    const displaysMod: ModFeatureModEntryWithTagId = {
      id: 'displays',
      tag_id: 'dd',
      name: 'Drydock Displays',
      version: '1.2.0',
      signed: true,
      source: 'kit',
      displays: [{ kind: 'navmap', hologram: false }],
      objects: [],
      behaviors: [],
    };
    const registry = new ModFeatureRegistry(undefined, {
      mods: [displaysMod],
      displayPacks: [],
      modelPacks: [],
      voicePacks: [],
      klaxonPacks: [],
    });
    const applied: string[] = [];
    const sec = new ModBehaviorsSection({ registry, onApplyGroup: (g) => applied.push(g) });
    sec.show('Bridge #osd1-navmap', 12);

    const card = asFake(sec.element).querySelector('[data-card="display"]')!;
    const raiseInput = card.querySelector('[data-field="display-raise"]')!;
    raiseInput.value = '4.5';
    raiseInput.fire('change');
    expect(applied.at(-1)).toBe('Bridge #osd2-navmap-f45');

    const holoInput = asFake(sec.element).querySelector('[data-field="display-holo"]')!;
    holoInput.checked = true;
    holoInput.fire('change');
    expect(applied.at(-1)).toBe('Bridge #osd2-navmap-f45-holo');

    // Backwards compat recognition of legacy #osm1-displays-<kind>.
    sec.show('Bridge #osm1-displays-navmap-f20', 12);
    expect(asFake(sec.element).querySelector('[data-card="display"]')).not.toBeNull();
    expect(asFake(sec.element).querySelector('[data-field="display-raise"]')!.value).toBe('2');

    sec.dispose();
  });
});

describe('ModsManagerDialog Wave 3 controls', () => {
  let dom: ReturnType<typeof installFakeDom>;

  beforeEach(() => {
    dom = installFakeDom();
  });

  afterEach(() => {
    dom.restore();
  });

  function makeManifest(over: Partial<ModManifest>): ModManifest {
    return {
      id: 'mod_a',
      name: 'Mod A',
      description: 'Desc',
      version: '1.0.0',
      api: [1, 2],
      displays: [],
      uses: [],
      native: 'mod_a.dll',
      preview: 'mod_a.wasm',
      options: [],
      mixins: [],
      files: {},
      ...over,
    };
  }

  it('renders signer badge, folder picker, pack-ref dropdown, displayOwners conflicts, and hideUnnamedSystems toggle', async () => {
    const status: ModManagerStatus = {
      managedDir: '/mods',
      hookInstalled: true,
      hookFile: 'hook.dll',
      clientBuild: null,
      buildSupported: null,
      servers: [],
      displayOwners: { status: 'mod_b' },
      hideUnnamedSystems: true,
      logLines: [],
      installed: [
        {
          id: 'mod_a',
          manifest: makeManifest({
            id: 'mod_a',
            name: 'Hook Mod',
            displays: [{ kind: 'status', hologram: false }],
            uses: ['combat', 'music', 'files'],
            options: [
              { id: 'music_dir', name: 'Music Folder', type: 'folder' },
              { id: 'voice', name: 'Voice Pack', type: 'pack-ref', pack_type: 'voice', default: '' },
              {
                id: 'theme',
                name: 'Theme',
                type: 'choice',
                default: 'dark',
                choices: [
                  { value: 'dark', name: 'Dark' },
                  { value: 'light', name: 'Light' },
                ],
              },
            ],
          }),
          signed: true,
          signer: 'crazykristi drydock mods',
          broken: null,
          enabled: true,
          options: { music_dir: 'MySongs', voice: 'vp1' },
        },
        {
          id: 'mod_b',
          manifest: makeManifest({
            id: 'mod_b',
            name: 'Official Displays',
            displays: [{ kind: 'status', hologram: false }],
          }),
          signed: true,
          signer: 'drydock-official',
          broken: null,
          enabled: true,
          options: {},
        },
        {
          id: 'vp1',
          manifest: makeManifest({
            id: 'vp1',
            name: 'Alpha Voice',
            kind: 'assets',
            pack_type: 'voice',
            native: null,
            preview: null,
          }),
          signed: true,
          broken: null,
          enabled: true,
          options: {},
        },
      ],
    };

    const catalog: ModCatalogView = {
      updated: null,
      hookVersion: '1.2.0',
      supportedBuilds: [],
      entries: [
        {
          id: 'mod_a',
          name: 'Hook Mod',
          description: 'Desc',
          kind: 'mod',
          version: '1.0.0',
          sha256: '0'.repeat(64),
          size: 100,
          url: 'https://example.test/mod.zip',
          uses: ['view', 'starmap', 'combat', 'music', 'files'],
          preview: true,
        },
      ],
    };

    const setOption = vi.fn(async () => ({ ok: true }));
    const pickOptionFolder = vi.fn(async () => ({ ok: true, configured: true }));
    const setDisplayOwner = vi.fn(async () => ({ ok: true }));
    const setHideUnnamedSystems = vi.fn(async () => ({ ok: true }));

    const bridge: ModsBridge = {
      status: async () => status,
      catalog: async () => catalog,
      install: async () => ({ ok: true }),
      remove: async () => ({ ok: true }),
      setEnabled: async () => ({ ok: true }),
      setOption,
      setServers: async () => ({ ok: true }),
      launch: async () => ({ launched: true }),
      inspectSoh: async () => [],
      installSohPacks: async () => ({ ok: true, installed: [] }),
      openLog: async () => ({ ok: true }),
      pickOptionFolder,
      setDisplayOwner,
      setHideUnnamedSystems,
    };

    const dlg = new ModsManagerDialog(bridge);
    dlg.open();
    await dlg.refresh();

    const body = dom.body as unknown as FakeEl;
    expect(body.text()).toContain('Signed: crazykristi drydock mods');
    expect(body.text()).toContain('Signed: drydock-official');

    // Display ownership conflict selector appears for 'status'.
    const ownerSel = body.querySelector('[data-display-owner="status"]')!;
    expect(ownerSel).not.toBeNull();
    expect(ownerSel.value).toBe('mod_b');
    ownerSel.value = 'mod_a';
    ownerSel.fire('change');
    expect(setDisplayOwner).toHaveBeenCalledWith('status', 'mod_a');

    // Open Configure… for mod_a.
    const cfgBtn = body.querySelectorAll('button').find((b) => b.textContent === 'Configure…')!;
    cfgBtn.click();

    // Folder option: status shows safe basename, Choose Folder… & Clear wired.
    expect(body.querySelector('[data-folder-status="music_dir"]')!.textContent).toBe('Folder selected: MySongs');
    body.querySelector('[data-action="pick-option-folder"]')!.click();
    expect(pickOptionFolder).toHaveBeenCalledWith('mod_a', 'music_dir');
    body.querySelector('[data-action="clear-option-folder"]')!.click();
    expect(setOption).toHaveBeenCalledWith('mod_a', 'music_dir', '');

    // Pack-ref option dropdown populated with Default / Auto + matching voice packs.
    const packSel = body.querySelector('[data-option-type="pack-ref"]')!;
    expect(packSel.options.map((o) => o.value)).toEqual(['', 'vp1']);
    expect(packSel.value).toBe('vp1');

    // Advanced tab: hideUnnamedSystems toggle.
    body.querySelector('[data-tab="advanced"]')!.click();
    const hideToggle = body.querySelector('[data-field="hide-unnamed-systems"]')!;
    expect(hideToggle.checked).toBe(true);
    hideToggle.checked = false;
    hideToggle.fire('change');
    expect(setHideUnnamedSystems).toHaveBeenCalledWith(false);

    // Catalog tab renders new ModUse labels cleanly.
    body.querySelector('[data-tab="catalog"]')!.click();
    expect(body.text()).toContain('Combat telemetry');
    expect(body.text()).toContain('Custom music playback');

    dlg.close();
  });
});

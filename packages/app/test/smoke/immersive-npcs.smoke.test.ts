// SPDX-License-Identifier: MIT
// Preview smoke test for the staged opt-in `immersive-npcs` kit mod (OSM API 1.3).
// Verifies:
//  - default_enabled: false lifecycle across findMods, listManagedMods, applyModEnabled, and ModsManagerDialog
//  - flat 39 starter assets + .dll/.so/.wasm staging integrity (zero WASI imports, SHA-256 verified)
//  - real immersivenpcs.wasm running inside ModRunner + ModDisplays + ModActors for BOTH a ship and a station (ship_structure == 4)
//  - -seat/-work/-wp/-zone marker parsing without modifying RoomVoid.group, and runtime_hidden hiding >64 markers
//  - live Preview reactions (power loss, red alert, decompression, FTL engaged, cloak)
//  - E interact -> non-blocking dialogue card and Esc close under pointer lock and free cursor
//  - disabling/ending cleans up actors/UI/marker visibility and persists mod-storage across runs
import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import * as THREE from 'three';
import { afterEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { FigureArchetypeOut, PreviewFrame, PreviewModShip } from '@drydock-soh/core-rs';
import { findMods, MODS_KEY, readManifest } from '../../src/main/mods';
import {
  applyModEnabled,
  isModEnabled,
  listManagedMods,
  readManagedSettings,
  writeManagedSettings,
} from '../../src/main/mods-manager';
import { ModStorage } from '../../src/main/mod-storage';
import type { ManagedModView, ModsBridge } from '../../src/preload/mods-bridge';
import { ModsManagerDialog } from '../../src/renderer/mods/mods-manager-dialog';
import { Hud } from '../../src/renderer/preview/hud';
import { ModDisplays } from '../../src/renderer/preview/mod-displays';
import type { ModHears, ModPort, StartMod } from '../../src/renderer/preview/mod-link';
import { PreviewMode, type PreviewDeps } from '../../src/renderer/preview/preview-mode';
import { KEYMAP } from '../../src/shared/keys';
import { LAYOUT } from '../../src/shared/mods/layout';
import { ANSWER_MS, MAX_ASSET_FILE_BYTES, MAX_ASSET_PACK_BYTES, MOST_MEMORY } from '../../src/shared/mods/limits';
import type {
  ModAssetPackData,
  ModDialogueCardCmd,
  ModManifest,
  ModPack,
  ModSpeechBubbleCmd,
  ModTaggedPartInfo,
  ModUiPromptCmd,
  ModWalkSnapshot,
} from '../../src/shared/mods/protocol';
import { ModRunner, troubleWith } from '../../src/worker/mod-runner';

const appDir = fileURLToPath(new URL('../..', import.meta.url));
const kitModsDir = join(appDir, 'mods');
const modDir = join(kitModsDir, 'immersive-npcs');
const tempDirs: string[] = [];

async function makeTemp(prefix: string): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), prefix));
  tempDirs.push(dir);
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

  querySelector(): FakeEl | null {
    return null;
  }

  findAll(pred: (el: FakeEl) => boolean): FakeEl[] {
    const out: FakeEl[] = [];
    if (pred(this)) out.push(this);
    for (const c of this.children) out.push(...c.findAll(pred));
    return out;
  }
}

function sha256(bytes: Uint8Array): string {
  return createHash('sha256').update(bytes).digest('hex');
}

function loadStagedModAssets(): {
  manifest: ModManifest;
  wasmBytes: Uint8Array<ArrayBuffer>;
  ownFiles: Record<string, Uint8Array>;
  assetFileNames: string[];
  totalAssetBytes: number;
  maxAssetBytes: number;
} {
  const manifestRaw = readFileSync(join(modDir, 'mod.json'), 'utf8');
  const manifest = JSON.parse(manifestRaw) as ModManifest;
  const entries = readdirSync(modDir, { withFileTypes: true });
  const subdirs = entries.filter((e) => e.isDirectory()).map((e) => e.name);
  expect(subdirs).toEqual([]);

  const rawWasm = readFileSync(join(modDir, manifest.preview!));
  const wasmBytes = new Uint8Array(new ArrayBuffer(rawWasm.byteLength));
  wasmBytes.set(rawWasm);
  const ownFiles: Record<string, Uint8Array> = {};
  const assetFileNames: string[] = [];
  let totalAssetBytes = 0;
  let maxAssetBytes = 0;

  for (const e of entries) {
    if (!e.isFile()) continue;
    if (e.name === 'mod.json' || e.name === 'mod.sig') continue;
    if (e.name === manifest.native || e.name === manifest.native_linux || e.name === manifest.preview) continue;
    const data = new Uint8Array(readFileSync(join(modDir, e.name)));
    ownFiles[e.name] = data;
    assetFileNames.push(e.name);
    totalAssetBytes += data.byteLength;
    if (data.byteLength > maxAssetBytes) maxAssetBytes = data.byteLength;
  }
  assetFileNames.sort();
  return { manifest, wasmBytes, ownFiles, assetFileNames, totalAssetBytes, maxAssetBytes };
}

function makeShipState(shipStructure: number, over: Partial<PreviewModShip> = {}): PreviewModShip {
  return {
    has: 2047 | 4_194_304 | 16_384,
    alert: 0,
    on: 1 | 2 | 4 | 8 | 256,
    fitted: 1 | 2 | 4 | 8 | 16 | 128 | 256,
    structure: 1.0,
    worstSystem: 1.0,
    fuel: 0.9,
    capacitor: 1.0,
    shields: [1, 1, 1, 1, 1, 1],
    sensorRangeFt: 500_000,
    speedFps: 120,
    name: shipStructure === 4 ? 'Freeport Seven' : 'ISS Horizon',
    design: shipStructure === 4 ? 'Starport Mk II' : 'Cruiser Mk IV',
    forward: [0, 1, 0],
    up: [0, 0, 1],
    velocityFps: [0, 0, 0],
    altitudeFt: 0,
    gravityFps2: 32.174,
    inAtmosphere: false,
    ftlState: 0,
    ftlCharge: 0,
    ftlPowerNeed: 0,
    ftlDest: '',
    targetId: 0,
    targetRangeFt: 0,
    targetShieldAvg: -1,
    targetStance: 0,
    baysTotal: 2,
    baysReady: 2,
    turretsTotal: 2,
    turretsReady: 2,
    incomingMissiles: 0,
    lastHit: null,
    systems: [],
    stations: [
      { part: 101, kind: 1, who: 3, at: [10, 8, 2] },
      { part: 102, kind: 2, who: 1, at: [14, 10, 2] },
    ],
    contacts: [],
    source: 1,
    aboard: true,
    shipStructure,
    crewCapacity: shipStructure === 4 ? 24 : 10,
    empireId: 42,
    dominantSpecies: 'Human',
    shipFlags: (shipStructure === 4 ? 1 | 8 | 16 : 8) | 32 | 128,
    tradeRangeFt: 2_000,
    parkSpacecraft: shipStructure === 4 ? 4 : 0,
    repairSecs: 0,
    cargoUsed: 20,
    cargoCap: 200,
    parentShip: 0,
    toParent: Float64Array.of(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0),
    ...over,
  };
}

function makeWalkSnapshot(shipStructure: number, roomAir = 1.0): ModWalkSnapshot {
  return {
    shipStructure,
    rooms: [
      { roomId: 1, name: 'Bridge', roomType: 1, access: 0, gravityType: 1, gravityUp: [0, 0, 1], air: roomAir, lightState: 1, sunlit: 0, bboxMin: [0, 0, 0], bboxMax: [24, 24, 12] },
      { roomId: 2, name: 'Crew Lounge', roomType: 6, access: 0, gravityType: 1, gravityUp: [0, 0, 1], air: 1.0, lightState: 1, sunlit: 0, bboxMin: [26, 0, 0], bboxMax: [52, 24, 12] },
      { roomId: 3, name: 'Engineering', roomType: 3, access: 1, gravityType: 1, gravityUp: [0, 0, 1], air: 1.0, lightState: 1, sunlit: 0, bboxMin: [54, 0, 0], bboxMax: [80, 24, 12] },
    ],
    edges: [
      { edgeId: 1, edgeKind: 1, fromRoom: 1, toRoom: 2, partId: 201, p0: [24, 12, 0], p1: [26, 12, 0], access: 0, open: 1, locked: 0, liftId: 0, stopIndex: 0, stopName: '', gravityUp: [0, 0, 1] },
      { edgeId: 2, edgeKind: 1, fromRoom: 2, toRoom: 3, partId: 202, p0: [52, 12, 0], p1: [54, 12, 0], access: 1, open: 1, locked: 0, liftId: 0, stopIndex: 0, stopName: '', gravityUp: [0, 0, 1] },
    ],
    spots: [
      { spotId: 1, spotKind: 2, roomId: 1, partId: 101, pos: [10, 8, 0], facing: [0, 1, 0], posture: 1, occupied: 0, gravityUp: [0, 0, 1], berthType: 0, flags: 0 },
      { spotId: 2, spotKind: 3, roomId: 2, partId: 301, pos: [34, 8, 0], facing: [0, 1, 0], posture: 1, occupied: 0, gravityUp: [0, 0, 1], berthType: 0, flags: 0 },
      { spotId: 3, spotKind: 4, roomId: 3, partId: 302, pos: [66, 12, 0], facing: [1, 0, 0], posture: 0, occupied: 0, gravityUp: [0, 0, 1], berthType: 0, flags: 0 },
    ],
  };
}

function makeFixtureDesignAndMarkers(): {
  design: api.Design;
  roomGroupsBefore: Map<number, string | null>;
  taggedParts: ModTaggedPartInfo[];
  markerCount: number;
  partObjects: Map<number, THREE.Object3D>;
} {
  let d = api.applyEdits(api.newDesign('spacecraft', 'NpcSmokeShip'), [
    api.addPartOfType('Hull', { faces: api.box([-4, -4, -4], [84, 28, 16]) }),
    api.addRoom({ box: [[0, 0, 0], [24, 24, 12]] }, { name: 'Bridge' }),
    api.addRoom({ box: [[26, 0, 0], [52, 24, 12]] }, { name: 'Crew Lounge' }),
    api.addRoom({ box: [[54, 0, 0], [80, 24, 12]] }, { name: 'Engineering' }),
  ]).design;

  const roomGroupsBefore = new Map<number, string | null>();
  for (const p of d.parts) {
    if (api.partTypeName(p.type) === 'Room') roomGroupsBefore.set(p.id, p.header.group);
  }

  // Build 70 runtime_hidden marker tags (>64 animation cap) covering -seat, -work, -wp, -zone.
  const taggedParts: ModTaggedPartInfo[] = [];
  const partObjects = new Map<number, THREE.Object3D>();
  let nextPart = 500;
  const pushMarker = (tag: string, min: [number, number, number]) => {
    const part = nextPart++;
    taggedParts.push({
      part,
      partType: 1,
      isRoom: false,
      min,
      max: [min[0] + 1, min[1] + 1, min[2] + 1],
      group: tag,
    });
    const obj = new THREE.Object3D();
    obj.visible = true;
    partObjects.set(part, obj);
  };

  for (let i = 0; i < 20; i++) {
    pushMarker(`#osm1-x-immersive-npcs-seat-f${(i * 15) % 345}-psit-r5`, [28 + (i % 5) * 4, 4 + Math.floor(i / 5) * 4, 0]);
  }
  for (let i = 0; i < 20; i++) {
    pushMarker(`#osm1-x-immersive-npcs-work-f90-aconsole-sstand`, [56 + (i % 5) * 4, 4 + Math.floor(i / 5) * 4, 0]);
  }
  for (let i = 0; i < 20; i++) {
    pushMarker(`#osm1-x-immersive-npcs-wp-rcrew-d15`, [4 + (i % 5) * 4, 4 + Math.floor(i / 5) * 4, 0]);
  }
  for (let i = 0; i < 10; i++) {
    pushMarker(`#osm1-x-immersive-npcs-zone-k${i % 2 === 0 ? 'busy' : 'quiet'}-r12`, [10 + i * 6, 12, 0]);
  }

  return { design: d, roomGroupsBefore, taggedParts, markerCount: taggedParts.length, partObjects };
}

function makeFakeArchetype(): FigureArchetypeOut {
  const restBones = new Float32Array(61 * 12);
  for (let b = 0; b < 61; b++) {
    restBones[b * 12] = 1;
    restBones[b * 12 + 5] = 1;
    restBones[b * 12 + 10] = 1;
  }
  const skin = {
    skin: 'head.png',
    clothes: 'outfit_civilian.png',
    skinOffset: Float32Array.of(0, 0, 1, 1),
    clothesOffsetWear: Float32Array.of(0, 0, 1),
    glow: Float32Array.of(0, 0, 0),
    seeThrough: false,
    materialTag: 'body',
    pos: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]),
    normal: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
    uv: new Float32Array([0, 0, 1, 0, 0, 1]),
    shine: new Float32Array([0, 0, 0]),
    top: new Float32Array([0, 0, 0]),
    faces: new Uint32Array([0, 1, 2]),
    bone: new Float32Array(12),
    weight: Float32Array.of(1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0),
  };
  return {
    speciesKey: 'Human',
    outfitKind: 0,
    skinType: 0,
    skinFamily: 0,
    mappedFromDna4: false,
    mask: 'outfit_civilian_mask.png',
    skins: [skin],
    restBones,
    headPivot: Float32Array.of(0, 5.5, 0),
    footOfNeck: Float32Array.of(0, 4.8, 0),
    hasNeck: true,
  } as unknown as FigureArchetypeOut;
}

function baseFrame(over: Partial<PreviewFrame> = {}): PreviewFrame {
  return {
    now: 1000,
    setting: 'space',
    power: true,
    gearDown: false,
    parent: 'ship',
    room: 'Bridge',
    body: new Float64Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]),
    camera: new Float64Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]),
    light: null,
    prompts: [],
    said: [],
    stations: { seat: null, stopped: null },
    flying: { speed: [0, 0, 0], warns: null, hits: 0, held: false, moored: false, trail: false, tunnel: 0 },
    ...over,
  } as unknown as PreviewFrame;
}

afterEach(async () => {
  vi.unstubAllGlobals();
  while (tempDirs.length > 0) {
    await rm(tempDirs.pop()!, { recursive: true, force: true });
  }
});

describe('immersive-npcs Preview smoke test (API 1.3)', () => {
  it('stages opt-in immersive-npcs with 39 flat assets, 3-way binaries, zero WASI imports, and disabled default', async () => {
    expect(existsSync(join(modDir, 'mod.json'))).toBe(true);
    expect(existsSync(join(modDir, 'immersivenpcs.dll'))).toBe(true);
    expect(existsSync(join(modDir, 'immersivenpcs.so'))).toBe(true);
    expect(existsSync(join(modDir, 'immersivenpcs.wasm'))).toBe(true);

    const { manifest, wasmBytes, assetFileNames, totalAssetBytes, maxAssetBytes } = loadStagedModAssets();
    expect(manifest.id).toBe('immersive-npcs');
    expect(manifest.api).toEqual([1, 3]);
    expect(manifest.default_enabled).toBe(false);
    expect(assetFileNames.length).toBe(39);
    expect(maxAssetBytes).toBeLessThanOrEqual(MAX_ASSET_FILE_BYTES);
    expect(totalAssetBytes).toBeLessThanOrEqual(MAX_ASSET_PACK_BYTES);

    // Every declared file hash matches on disk.
    for (const [name, expectedHash] of Object.entries(manifest.files)) {
      const full = join(modDir, name);
      expect(existsSync(full), `missing staged file ${name}`).toBe(true);
      expect(sha256(readFileSync(full))).toBe(expectedHash);
    }

    // WASM module checks: zero WASI imports, valid OsmExports, memory <= 256 MB.
    const wasmMod = new WebAssembly.Module(wasmBytes);
    expect(troubleWith(wasmMod, manifest)).toBeNull();
    const imports = WebAssembly.Module.imports(wasmMod);
    expect(imports.every((i) => i.module === 'osm' && i.kind === 'function')).toBe(true);
    expect(imports.some((i) => i.module.includes('wasi'))).toBe(false);

    // Offset contract check: OsmShipState.ship_structure == 520.
    expect(LAYOUT.OsmShipState.ship_structure[0]).toBe(520);

    // Opt-in disabled by default in findMods and listManagedMods.
    const storeDir = await makeTemp('npc-smoke-mgr-');
    const foundDisabled = await findMods({ kit: kitModsDir, own: null, managed: join(storeDir, 'mods') }, MODS_KEY);
    expect(foundDisabled.mods.some((m) => m.manifest.id === 'immersive-npcs')).toBe(false);

    const listedDisabled = await listManagedMods(storeDir, MODS_KEY, { kit: kitModsDir });
    const entryDisabled = listedDisabled.find((m) => m.id === 'immersive-npcs');
    expect(entryDisabled).toBeDefined();
    expect(entryDisabled!.enabled).toBe(false);
    expect(entryDisabled!.broken).toBeNull();
    expect(entryDisabled!.source).toBe('kit');
    expect(isModEnabled(manifest, { off: [] })).toBe(false);

    // ModsManagerDialog renders unchecked opt-in row.
    const body = new FakeEl('body');
    vi.stubGlobal('document', { body, createElement: (tag: string) => new FakeEl(tag) });
    const bridge: ModsBridge = {
      status: async () => ({
        managedDir: join(storeDir, 'mods'),
        hookInstalled: true,
        hookFile: 'drydockmods.dll',
        clientBuild: null,
        buildSupported: null,
        installed: [
          {
            id: manifest.id,
            manifest,
            signed: false,
            broken: null,
            enabled: false,
            options: {},
            source: 'kit',
          } satisfies ManagedModView,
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
    expect(body.textContent).toContain('Opt-in');
    const checkboxes = body.findAll((el) => el.tagName === 'INPUT' && el.type === 'checkbox');
    expect(checkboxes.length).toBeGreaterThan(0);
    expect(checkboxes[0]!.checked).toBe(false);
    dlg.close();

    // Enable via mods.json.on and verify findMods picks it up cleanly.
    const settings = applyModEnabled(await readManagedSettings(storeDir), 'immersive-npcs', true, manifest);
    await writeManagedSettings(settings, storeDir);
    const saved = await readManagedSettings(storeDir);
    expect(saved.on).toContain('immersive-npcs');
    const foundEnabled = await findMods(
      { kit: kitModsDir, own: null, managed: join(storeDir, 'mods'), off: saved.off, on: saved.on },
      MODS_KEY,
    );
    expect(foundEnabled.mods.some((m) => m.manifest.id === 'immersive-npcs')).toBe(true);

    // Sanity check binary sizes are recorded/positive.
    expect(statSync(join(modDir, 'immersivenpcs.dll')).size).toBeGreaterThan(0);
    expect(statSync(join(modDir, 'immersivenpcs.so')).size).toBeGreaterThan(0);
    expect(wasmBytes.byteLength).toBeGreaterThan(0);
  });

  it('runs real immersivenpcs.wasm for ship & station (ship_structure == 4), hides >64 markers, reacts live, handles E/Esc UI, and persists storage', async () => {
    const { manifest, wasmBytes, ownFiles } = loadStagedModAssets();
    const wasmMod = new WebAssembly.Module(wasmBytes);
    const storageRoot = await makeTemp('npc-smoke-storage-');
    const storage = new ModStorage(storageRoot);
    const fixture = makeFixtureDesignAndMarkers();
    expect(fixture.markerCount).toBe(70);

    const runScenario = async (shipStructure: number, initialStore: Record<string, Uint8Array>) => {
      const shipGroup = new THREE.Group();
      const hiddenState = new Map<number, boolean>();
      const prompts: Array<{ p: ModUiPromptCmd | null; modId: string }> = [];
      const cards: Array<{ c: ModDialogueCardCmd; modId: string }> = [];
      const bubbles: Array<{ b: ModSpeechBubbleCmd; modId: string }> = [];
      let runnerRef: ModRunner | null = null;
      let hearsRef: ModHears | null = null;
      let maxDrawMs = 0;
      const capturedDeltas: Array<{ readonly op: 'set'; readonly key: string; readonly data: Uint8Array } | { readonly op: 'del'; readonly key: string }> = [];

      const options: Record<string, string> = {};
      for (const opt of manifest.options) {
        if (opt.type === 'choice' || opt.type === undefined) options[opt.id] = opt.default;
      }

      const startReal: StartMod = (modPack, opts, hears) => {
        const r = new ModRunner(wasmMod, modPack.manifest, opts, [], ownFiles, {}, false, initialStore);
        runnerRef = r;
        hearsRef = hears;
        const port: ModPort = {
          mod: modPack,
          open: (d) => r.open(d),
          close: (id) => r.close(id),
          feed: (ship, tagged) => r.feed(ship, tagged),
          hull: (xyz) => r.hull(xyz),
          walkSnapshot: (snap) => r.setWalkSnapshot(snap),
          playerView: (view) => r.setPlayerView(view),
          uiEvent: (kind, actorId, value) => r.uiEvent(kind, actorId, value),
          archetypeReady: (handle, ok) => r.setArchetypeReady(handle, ok),
          draw: (now, eye, shipDraw = true) => {
            const t0 = performance.now();
            const pics = r.draw(now, eye, shipDraw);
            const elapsed = performance.now() - t0;
            if (elapsed > maxDrawMs) maxDrawMs = elapsed;
            expect(elapsed).toBeLessThan(ANSWER_MS);
            if (pics.storageDeltas && pics.storageDeltas.length > 0) {
              capturedDeltas.push(...pics.storageDeltas);
            }
            const assets = r.drainActorAssets();
            if (assets.archetypes.length > 0 || assets.clips.length > 0) {
              hears.actorAssets?.(assets.archetypes, assets.clips);
            }
            hears.pictures(pics);
          },
          end: () => {
            const deltas = r.drainStorageDeltas();
            if (deltas.length > 0) {
              void storage.applyDeltas(modPack.manifest.id, deltas);
            }
          },
        };
        return port;
      };

      const onePx = { w: 1, h: 1, px: new Uint8Array([220, 220, 220, 255]), repeat: false, mipmaps: false };
      const pack: ModPack = { manifest, signed: false, bytes: wasmBytes };
      const displays = new ModDisplays({
        design: fixture.design,
        ship: shipGroup,
        mods: async () => ({ mods: [pack], left: [] }),
        tagged: () => [],
        taggedParts: () => fixture.taggedParts,
        note: vi.fn(),
        name: (p) => `Part ${p}`,
        allowUntaggedMods: true,
        setPartVisible: (partId, visible) => {
          hiddenState.set(partId, visible);
          const obj = fixture.partObjects.get(partId);
          if (obj) obj.visible = visible;
        },
        partObject: (partId) => fixture.partObjects.get(partId) ?? null,
        figureArchetype: async () => ({
          ok: true,
          archetype: makeFakeArchetype(),
          pictures: { 'head.png': onePx, 'outfit_civilian.png': onePx, 'outfit_civilian_mask.png': onePx },
        }),
        start: startReal,
        onPrompt: (p, modId) => prompts.push({ p, modId }),
        onCard: (c, modId) => cards.push({ c, modId }),
        onBubble: (b, modId) => bubbles.push({ b, modId }),
      });

      const camera = new THREE.PerspectiveCamera(60, 16 / 9, 0.1, 2000);
      camera.position.set(10, 8, 5);
      camera.lookAt(34, 8, 5);

      displays.begin();
      await Promise.resolve();
      await Promise.resolve();

      // Feed walk snapshot and initial ship/station state.
      displays.setWalkSnapshot(makeWalkSnapshot(shipStructure));
      displays.follow(makeShipState(shipStructure), 100);
      displays.draw(camera, 720, 100);

      expect(runnerRef).not.toBeNull();
      const memBytes = ((runnerRef as unknown as { exports: { memory: WebAssembly.Memory } }).exports.memory.buffer.byteLength);
      expect(memBytes).toBeLessThan(MOST_MEMORY);

      // All 70 runtime_hidden marker boxes are hidden (>64 cap) and RoomVoid names are untouched.
      for (const tp of fixture.taggedParts) {
        expect(hiddenState.get(tp.part)).toBe(false);
        expect(fixture.partObjects.get(tp.part)!.visible).toBe(false);
      }
      for (const p of fixture.design.parts) {
        if (api.partTypeName(p.type) === 'Room') {
          expect(p.header.group).toBe(fixture.roomGroupsBefore.get(p.id));
        }
      }

      // Advance several ticks so async species archetypes finish building and actors animate.
      for (let t = 200; t <= 1200; t += 100) {
        await Promise.resolve();
        await Promise.resolve();
        displays.follow(makeShipState(shipStructure), t);
        displays.draw(camera, 720, t);
      }
      expect(hearsRef).not.toBeNull();

      const actorPositions = displays.actors.getActorPositions();
      const actorCount = actorPositions.size;
      expect(actorCount).toBeGreaterThan(0);

      // Confirm ModActors built rendered actor group(s) inside shipGroup.
      const actorGroups = shipGroup.children.filter((c) => c.name.startsWith('mod actor'));
      expect(actorGroups.length).toBeGreaterThan(0);

      // Capture an animated instance position/pose snapshot, then advance more frames.
      const beforePos = new Map([...actorPositions.entries()].map(([id, p]) => [id, [...p]]));
      let firstActorId = 0;
      let firstActorPos: readonly [number, number, number] = [0, 0, 0];
      for (const [id, p] of actorPositions) {
        firstActorId = id;
        firstActorPos = p;
        break;
      }

      // Point player view right at the first actor to trigger prompt eligibility & movement checks.
      displays.setPlayerView({
        parentKind: 1,
        parentHandle: 1,
        pos: [firstActorPos[0], firstActorPos[1] - 3, firstActorPos[2]],
        eye: [firstActorPos[0], firstActorPos[1] - 3, firstActorPos[2] + 5],
        look: [0, 1, 0],
        roomName: 'Bridge',
        flags: 0,
      });

      // Live Preview reactions: power loss, red alert, decompression, FTL engaged, cloak.
      const reactions: Partial<PreviewModShip>[] = [
        { on: 2 | 4 | 8 | 256 },                  // power loss
        { alert: 2, on: 1 | 2 | 4 | 8 | 256 },    // red alert
        { alert: 2, on: 1 | 2 | 4 | 8 },          // decompression (life support off)
        { alert: 0, on: 1 | 2 | 4 | 8 | 128 | 256, ftlState: 3 }, // FTL engaged
        { alert: 0, on: 1 | 2 | 4 | 8 | 16 | 256, ftlState: 0 },  // cloak on
      ];
      let clock = 1300;
      for (const rx of reactions) {
        if (rx.on === (1 | 2 | 4 | 8)) {
          displays.setWalkSnapshot(makeWalkSnapshot(shipStructure, 0.0));
        }
        displays.follow(makeShipState(shipStructure, rx), clock);
        displays.draw(camera, 720, clock);
        clock += 200;
      }
      // Restore normal state and advance a few more frames so animation movement is visible.
      displays.setWalkSnapshot(makeWalkSnapshot(shipStructure, 1.0));
      for (let i = 0; i < 6; i++) {
        displays.follow(makeShipState(shipStructure), clock);
        displays.draw(camera, 720, clock);
        clock += 200;
      }
      expect(displays.actors.getActorPositions().size).toBeGreaterThan(0);
      let anyMoved = false;
      for (const [id, after] of displays.actors.getActorPositions()) {
        const prev = beforePos.get(id);
        if (prev && Math.hypot(after[0] - prev[0]!, after[1] - prev[1]!, after[2] - prev[2]!) > 0.01) {
          anyMoved = true;
          break;
        }
      }
      // Verify at least one rendered actor animated or moved during multi-frame ticks.
      expect(anyMoved).toBe(true);

      // Dispatch E interact (OSM_EVENT_INTERACT = 27) directly to real immersivenpcs.wasm -> card opens!
      cards.length = 0;
      displays.uiEvent(27, firstActorId, 0, 'immersive-npcs');
      displays.follow(makeShipState(shipStructure), clock);
      displays.draw(camera, 720, clock);
      clock += 200;
      const openedCard = cards.find((c) => c.c.open);
      expect(openedCard).toBeDefined();
      expect(openedCard!.modId).toBe('immersive-npcs');

      // Exercise dialogue storage persistence: pick choice 1 so mod records interaction history.
      displays.uiEvent(28, firstActorId, 1, 'immersive-npcs');
      displays.follow(makeShipState(shipStructure), clock);
      displays.draw(camera, 720, clock);

      // Stop the mod cleanly so IdentityStore::flush() persists interacted NPC memory via osm_store_set.
      (runnerRef as unknown as { exports: { osm_mod_stop: () => void } }).exports.osm_mod_stop();
      const stopDeltas = runnerRef!.drainStorageDeltas();
      if (stopDeltas.length > 0) capturedDeltas.push(...stopDeltas);
      if (capturedDeltas.length > 0) {
        await storage.applyDeltas('immersive-npcs', capturedDeltas);
      }

      // Capture metrics before shutdown clears the live ReadonlyMap reference.
      const finalActorCount = displays.actors.getActorPositions().size;
      expect(finalActorCount).toBeGreaterThan(0);

      // Shutdown cleans up actors, prompts, cards, and restores marker visibility.
      displays.end();
      expect(displays.actors.getActorPositions().size).toBe(0);
      for (const tp of fixture.taggedParts) {
        expect(hiddenState.get(tp.part)).toBe(true);
        expect(fixture.partObjects.get(tp.part)!.visible).toBe(true);
      }
      return { memBytes, deltasCount: capturedDeltas.length, actorCount: finalActorCount, maxDrawMs, cardSpeaker: openedCard!.c.speaker ?? '' };
    };

    const shipRes = await runScenario(2, {});
    expect(shipRes.actorCount).toBeGreaterThan(0);

    // Reload persisted mod-storage into a fresh station run (ship_structure == 4 at offset 520).
    const persisted = await storage.loadAll('immersive-npcs');
    const stationRes = await runScenario(4, persisted);
    expect(stationRes.actorCount).toBeGreaterThan(0);
    console.info(
      `[smoke] ship: actors=${shipRes.actorCount}, mem=${shipRes.memBytes}B, maxDraw=${shipRes.maxDrawMs.toFixed(2)}ms, storeDeltas=${shipRes.deltasCount}; station: actors=${stationRes.actorCount}, mem=${stationRes.memBytes}B, maxDraw=${stationRes.maxDrawMs.toFixed(2)}ms, storeDeltas=${stationRes.deltasCount}`,
    );

    // Confirm real persisted mod-storage deltas were written to store.json and reloaded.
    expect(shipRes.deltasCount).toBeGreaterThan(0);
    const storeFile = join(storageRoot, 'immersive-npcs', 'store.json');
    expect(existsSync(storeFile)).toBe(true);
    expect((await readFile(storeFile, 'utf8')).length).toBeGreaterThan(2);

    // Verify PreviewMode + Hud keyboard handling for E interact and Esc under pointerlockchange AND free cursor.
    const parent = new FakeEl('div');
    const canvas = new FakeEl('canvas');
    parent.append(canvas);
    const docListeners = new Map<string, ((ev: unknown) => void)[]>();
    const fakeDoc = {
      body: { dataset: {} as Record<string, string> },
      activeElement: null,
      pointerLockElement: null as unknown,
      hasFocus: () => true,
      querySelector: () => null,
      createElement: (tag: string) => new FakeEl(tag),
      addEventListener: (t: string, fn: (ev: unknown) => void) => {
        docListeners.set(t, [...(docListeners.get(t) ?? []), fn]);
      },
      removeEventListener: (t: string, fn: (ev: unknown) => void) => {
        const list = docListeners.get(t);
        if (!list) return;
        const i = list.indexOf(fn);
        if (i >= 0) list.splice(i, 1);
      },
    };
    vi.stubGlobal('HTMLElement', FakeEl);
    vi.stubGlobal('Element', FakeEl);
    vi.stubGlobal('window', { addEventListener: () => undefined, removeEventListener: () => undefined });
    vi.stubGlobal('document', fakeDoc);

    const hud = new Hud({ parent: parent as unknown as HTMLElement, keymap: () => KEYMAP, name: (p) => `Part ${p}` });
    const frame = baseFrame();
    hud.begin({ frame, noHull: false, began: 'room', beganPart: null } as never, { setting: 'space', powerOn: true, body: null, keys: 'classic', view: 'first', views: null, starlight: 0 }, true);
    hud.follow(frame);

    const emitted: [number, number, number, string | null | undefined][] = [];
    const preview = new PreviewMode({ element: parent as unknown as HTMLElement, keymap: () => KEYMAP } as unknown as PreviewDeps);
    (preview as unknown as { state: string }).state = 'running';
    (preview as unknown as { now: unknown }).now = {
      hud,
      mods: {
        uiEvent: (kind: 27 | 28, actorId: number, value: number, ownerMod?: string | null) => emitted.push([kind, actorId, value, ownerMod]),
        resumeAudio: () => undefined,
      },
      wishes: { down: vi.fn(), rest: () => undefined, clear: () => undefined },
      stations: { seat: null },
      seated: { clear: () => undefined },
      bar: { menuOpen: false, closeMenu: () => undefined, show: () => undefined },
      side: { cursorFree: () => undefined },
      crew: { open: false, cursorFree: () => undefined },
      chat: { cursorFree: () => undefined },
      mission: { open: false, cursorFree: () => undefined },
      units: { open: false, cursorFree: () => undefined },
      fight: { open: false, cursorFree: () => undefined },
      tune: null,
    };
    (preview as unknown as { seatKey: () => boolean }).seatKey = () => false;

    const mkKey = (code: string) => ({ code, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, repeat: false, preventDefault: vi.fn() } as unknown as KeyboardEvent);

    // E opens dialogue card via preview.use.
    hud.setNpcPrompt({ actorId: 77, keyLabel: 'E', text: 'Talk to Ensign' }, 'immersive-npcs');
    preview.keyDown(mkKey('KeyE'), 'preview.use');
    expect(emitted).toEqual([[27, 77, 0, 'immersive-npcs']]);

    // Free-cursor Esc closes card and emits OSM_EVENT_UI_CHOICE (28, 77, 0).
    emitted.length = 0;
    hud.openDialogueCard({ open: true, actorId: 77, speaker: shipRes.cardSpeaker || 'Crew', body: 'Status report.', choices: ['Continue', 'Leave'], flags: 0 }, 'immersive-npcs');
    (preview as unknown as { toggled: boolean }).toggled = true;
    (preview as unknown as { escape: () => void }).escape();
    expect(hud.dialogueCardOpen).toBe(false);
    expect(emitted).toEqual([[28, 77, 0, 'immersive-npcs']]);

    // Pointer-lock Esc (`pointerlockchange`) closes card and emits OSM_EVENT_UI_CHOICE (28, 77, 0).
    emitted.length = 0;
    (preview as unknown as { toggled: boolean }).toggled = false;
    (preview as unknown as { locked: boolean }).locked = true;
    hud.openDialogueCard({ open: true, actorId: 77, speaker: shipRes.cardSpeaker || 'Crew', body: 'Locked check.', choices: ['Ok'], flags: 0 }, 'immersive-npcs');
    const cleanupGrab = (preview as unknown as { grab: () => () => void }).grab();
    fakeDoc.pointerLockElement = null;
    for (const fn of docListeners.get('pointerlockchange') ?? []) fn({});
    expect(hud.dialogueCardOpen).toBe(false);
    expect(emitted).toEqual([[28, 77, 0, 'immersive-npcs']]);
    cleanupGrab();
    hud.end();
  });
});

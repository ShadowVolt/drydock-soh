// SPDX-License-Identifier: MIT
// End-to-end tests for animated .osmm v2 rigs in model packs:
// - real part-fx.wasm -> ModRunner -> ModActors poses verified against Blender's expected.json
// - outfit_tex_file routing for custom rigs, OSM_ACTOR_TWO_SIDED (128), and OSM_ACTOR_GLOW (256)
// - rig-player.ts clip playback rules (triggers, once/reverse, first-sight end, 0.25 s fade)
// - main/mods.ts readModelsJson(clips) & readModFeatureMetadata(.osmm v2 + .osma clips)
// - view/mod-overlays.ts v2 skeletal playback + v1 spin unit / tag trigger / deploy motion
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as THREE from 'three';
import { afterAll, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { PreviewModShip } from '@drydock-soh/core-rs';
import { readManifest, readModFeatureMetadata, readModelsJson } from '../src/main/mods';
import { ModFeatureRegistry } from '../src/renderer/mods/feature-registry';
import { parseOsmmV2 } from '../src/renderer/mods/osmm-mesh';
import {
  createRigTrack,
  evaluateCustomRigSkin,
  phaseOfRigClip,
  resolveRigPlayback,
  sampleRigTrackForNode,
  stepRigTrack,
} from '../src/renderer/mods/rig-player';
import { ModActors } from '../src/renderer/preview/mod-actors';
import { ModOverlays } from '../src/renderer/view/mod-overlays';
import { partRows } from '../src/renderer/view/part-rows';
import type { ShipScene } from '../src/renderer/view/ship-scene';
import { MAX_ASSET_FILE_BYTES, MAX_OSMM_JOINTS } from '../src/shared/mods/limits';
import { parseOsma } from '../src/shared/mods/osma';
import type { ModAssetPackData, ModFeatureCatalog, ModManifest } from '../src/shared/mods/protocol';
import { ModRunner } from '../src/worker/mod-runner';

type Point = readonly [number, number, number];

const APP_ROOT = join(import.meta.dirname, '..');
const GLB_DIR = join(import.meta.dirname, 'glb');
const PART_FX_DIR = join(APP_ROOT, 'mods', 'part-fx');

const readGlbFixture = (name: string): Uint8Array => new Uint8Array(readFileSync(join(GLB_DIR, name)));
const expected = JSON.parse(readFileSync(join(GLB_DIR, 'expected.json'), 'utf8')) as {
  rig: { fps: number; rest: readonly Point[]; frames: Readonly<Record<string, readonly Point[]>> };
};

const FEET = 1 / 0.3048;
const feet = (p: Point): Point => [p[0] * FEET, p[1] * FEET, p[2] * FEET];
const dist = (a: Point, b: Point): number => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
const place = (m: ArrayLike<number>, o: number, p: Point): Point => [
  m[o]! * p[0] + m[o + 1]! * p[1] + m[o + 2]! * p[2] + m[o + 3]!,
  m[o + 4]! * p[0] + m[o + 5]! * p[1] + m[o + 6]! * p[2] + m[o + 7]!,
  m[o + 8]! * p[0] + m[o + 9]! * p[1] + m[o + 10]! * p[2] + m[o + 11]!,
];

const TINY_PNG = Uint8Array.from([
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d,
  0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
  0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00,
  0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
  0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00,
  0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
]);

function makeShip(overrides: Partial<PreviewModShip> = {}): PreviewModShip {
  return {
    has: 2047,
    alert: 0,
    on: 1, // OSM_POWER_PLANT
    fitted: 1,
    structure: 1,
    worstSystem: 1,
    fuel: 1,
    capacitor: 1,
    shields: [1, 1, 1, 1, 1, 1],
    sensorRangeFt: 1000,
    speedFps: 0,
    name: 'Test Ship',
    design: 'Test Design',
    forward: [0, 1, 0],
    up: [0, 0, 1],
    velocityFps: [0, 0, 0],
    altitudeFt: 0,
    gravityFps2: 0,
    inAtmosphere: false,
    ftlState: 0,
    ftlCharge: 0,
    ftlPowerNeed: 0,
    ftlDest: '',
    targetId: 0,
    targetRangeFt: 0,
    targetShieldAvg: -1,
    targetStance: 0,
    baysTotal: 0,
    baysReady: 0,
    turretsTotal: 0,
    turretsReady: 0,
    incomingMissiles: 0,
    lastHit: null,
    systems: [],
    stations: [],
    contacts: [],
    source: 0,
    aboard: true,
    ...overrides,
  };
}

function assertSamePoints(got: readonly Point[], meters: readonly Point[], label: string): void {
  const want = meters.map(feet);
  const far = (from: readonly Point[], to: readonly Point[]) =>
    Math.max(...from.map((p) => Math.min(...to.map((q) => dist(p, q)))));
  const off = Math.max(far(want, got), far(got, want));
  expect(off, `${label}: ${off.toFixed(4)} ft off`).toBeLessThan(0.02);
}

function skinPointsFromRow(rigBytes: Uint8Array, row: Float32Array, rowOffset = 0): Point[] {
  const rig = parseOsmmV2(rigBytes);
  const xformOff = rowOffset + MAX_OSMM_JOINTS * 12;
  return Array.from({ length: rig.vertexCount }, (_, v) => {
    const p: Point = [rig.positions[v * 3]!, rig.positions[v * 3 + 1]!, rig.positions[v * 3 + 2]!];
    let sx = 0;
    let sy = 0;
    let sz = 0;
    for (let k = 0; k < 4; k++) {
      const w = rig.boneWt[v * 4 + k]! / 255;
      if (w <= 0) continue;
      const q = place(row, rowOffset + rig.boneIdx[v * 4 + k]! * 12, p);
      sx += w * q[0];
      sy += w * q[1];
      sz += w * q[2];
    }
    return place(row, xformOff, [sx, sy, sz]);
  });
}

const tempDirs: string[] = [];
afterAll(() => {
  for (const d of tempDirs) rmSync(d, { recursive: true, force: true });
});

describe('part-fx.wasm + ModRunner + ModActors animated v2 rigs', () => {
  it('plays a Blender v2 rig through part-fx.wasm and ModActors, matching Blender poses, outfit_tex_file, two-sided, and glow', () => {
    const wasmBytes = readFileSync(join(PART_FX_DIR, 'part-fx.wasm'));
    const manifestRaw = readManifest(readFileSync(join(PART_FX_DIR, 'mod.json'), 'utf8'));
    expect(typeof manifestRaw).not.toBe('string');
    const manifest = manifestRaw as ModManifest;
    expect(manifest.api).toEqual([1, 3]);
    expect(manifest.uses).toContain('actors');

    const rigBytes = readGlbFixture('rig.osmm');
    const swingBytes = readGlbFixture('swing.osma');
    const modelsJson = JSON.stringify({
      rigs: [
        {
          id: 'rig',
          name: 'Crane Rig',
          clips: [{ name: 'swing', trigger: 'gear', loop: false }],
          nodes: [
            {
              name: 'arm',
              mesh: 'rig.osmm',
              texture: 'custom_paint.png',
              double_sided: true,
              emissive: 0.75,
            },
          ],
        },
      ],
    });
    const pack: ModAssetPackData = {
      id: 'crane',
      packType: 'models',
      files: {
        'models.json': new TextEncoder().encode(modelsJson),
        'rig.osmm': rigBytes,
        'swing.osma': swingBytes,
        'custom_paint.png': TINY_PNG,
      },
    };

    const mod = new WebAssembly.Module(wasmBytes);
    const runner = new ModRunner(mod, manifest, {}, [pack]);
    const sceneGroup = new THREE.Group();
    const actors = new ModActors({ scene: { addToRun: (obj) => sceneGroup.add(obj) } });

    const tagged = [{
      part: 7,
      partType: 1,
      isRoom: false,
      min: [0, 0, 0] as const,
      max: [0, 0, 0] as const,
      group: '#osm1-model-crane-rig',
    }];

    let seenCustomTexBytes: Uint8Array | null = null;
    let rigHandle = 0;

    const stepAt = (timeMs: number, onBits: number) => {
      runner.feed(makeShip({ on: onBits }), tagged);
      const pic = runner.draw(timeMs, [0, 0, 0], true);
      if (pic.archetypes) {
        for (const cmd of pic.archetypes) {
          if (cmd.op === 'createRig') {
            rigHandle = cmd.handle;
            seenCustomTexBytes = cmd.textureBytes ?? null;
            expect(cmd.desc.outfitTexFile).toBe('custom_paint.png');
            expect(actors.registerRigArchetype(cmd.handle, cmd.osmmBytes)).toBe(1);
            runner.setArchetypeReady(cmd.handle, true);
          } else if (cmd.op === 'free') {
            actors.freeArchetype(cmd.handle);
          }
        }
      }
      if (pic.clips) {
        for (const clip of pic.clips) {
          expect(actors.registerClip(clip.handle, clip.bytes, clip.file)).toBe(1);
        }
      }
      if (pic.actors) {
        actors.applyBatches('part-fx', pic.actors);
      }
      actors.draw();
      return pic;
    };

    // Advance a few ticks with gear OFF (on = 1 = power only) so rig loads and holds frame 1.
    for (let i = 0; i <= 10; i++) stepAt(i * (1000 / 60), 1);
    expect(rigHandle).toBeGreaterThan(0);
    expect(seenCustomTexBytes).not.toBeNull();
    expect([...seenCustomTexBytes!]).toEqual([...TINY_PNG]);

    // Verify frame 1 (held start) matches Blender frame 1.
    const rowStart = actors.getInstanceRowSnapshot(rigHandle)!;
    expect(rowStart).not.toBeNull();
    assertSamePoints(skinPointsFromRow(rigBytes, rowStart), expected.rig.frames['1']!, 'held start (frame 1)');

    // Verify OSM_ACTOR_GLOW (256) populated vGlow texel with emissive 0.75.
    const glowOff = MAX_OSMM_JOINTS * 12 + 12 + 4;
    expect(rowStart[glowOff]).toBeCloseTo(0.75, 4);
    expect(rowStart[glowOff + 1]).toBeCloseTo(0.75, 4);
    expect(rowStart[glowOff + 2]).toBeCloseTo(0.75, 4);

    // Verify OSM_ACTOR_TWO_SIDED (128) routed instance to the DoubleSide mesh only.
    const rigGroup = sceneGroup.children.find((c) => c.name === `mod actor rig ${rigHandle}`) as THREE.Group;
    const meshes = rigGroup.children as THREE.Mesh<THREE.InstancedBufferGeometry, THREE.ShaderMaterial>[];
    const frontMesh = meshes.find((m) => m.material.side === THREE.FrontSide)!;
    const doubleMesh = meshes.find((m) => m.material.side === THREE.DoubleSide)!;
    expect(frontMesh.geometry.instanceCount).toBe(0);
    expect(frontMesh.visible).toBe(false);
    expect(doubleMesh.geometry.instanceCount).toBe(1);
    expect(doubleMesh.visible).toBe(true);

    // Turn gear ON (OSM_LANDED = 64 | OSM_POWER_PLANT = 1 = 65) and step past 1.5 s so once clip reaches its end (frame 25).
    for (let i = 11; i <= 120; i++) stepAt(i * (1000 / 60), 65);
    const rowEnd = actors.getInstanceRowSnapshot(rigHandle)!;
    assertSamePoints(skinPointsFromRow(rigBytes, rowEnd), expected.rig.frames['25']!, 'once end (frame 25)');

    // Turn gear OFF and step past 1.5 s so once clip runs back to frame 1.
    for (let i = 121; i <= 230; i++) stepAt(i * (1000 / 60), 1);
    const rowBack = actors.getInstanceRowSnapshot(rigHandle)!;
    assertSamePoints(skinPointsFromRow(rigBytes, rowBack), expected.rig.frames['1']!, 'once returned (frame 1)');

    actors.dispose();
  });
});

describe('rig-player.ts shared clip playback rules', () => {
  const rig = parseOsmmV2(readGlbFixture('rig.osmm'));
  const swing = parseOsma(readGlbFixture('swing.osma'));
  const clipsMap = new Map([['swing.osma', swing]]);

  it('plays last active trigger, holds clip 0 start when none on, and rests when clips is []', () => {
    const emptyResolved = resolveRigPlayback({ clips: [], nodes: [{ name: 'arm', mesh: 'rig.osmm' }] }, [rig], clipsMap);
    expect(emptyResolved.plays).toHaveLength(0);
    const emptyTr = createRigTrack();
    expect(stepRigTrack(emptyResolved.plays, emptyTr, 0.1, true, false, () => true)).toBe(false);

    const resolved = resolveRigPlayback(
      {
        clips: [
          { name: 'swing', trigger: 'pwr', loop: true },
          { name: 'swing', trigger: 'alert', speed: 2, loop: false },
        ],
        nodes: [{ name: 'arm', mesh: 'rig.osmm' }],
      },
      [rig],
      clipsMap,
    );
    const tr = createRigTrack();
    // Neither trigger on -> holds start of play 0.
    stepRigTrack(resolved.plays, tr, 0.1, true, false, () => false);
    expect(tr.cur).toEqual({ play: 0, isHeld: true, t: 0 });
    expect(phaseOfRigClip(swing, resolved.plays[0]!, tr.cur)).toBe(0);

    // Both pwr and alert on -> last in list (play 1) wins and fades over 0.25 s.
    stepRigTrack(resolved.plays, tr, 0.1, true, false, (t) => t === 'pwr' || t === 'alert');
    expect(tr.cur.play).toBe(1);
    expect(tr.fade).toBeGreaterThan(0);
    expect(tr.fade).toBeLessThan(1);
  });

  it('starts a once clip already at its end when its trigger is on at first sight, and reverses when turned off', () => {
    const resolved = resolveRigPlayback(
      { clips: [{ name: 'swing', trigger: 'gear', loop: false }], nodes: [{ name: 'arm', mesh: 'rig.osmm' }] },
      [rig],
      clipsMap,
    );
    const tr = createRigTrack();
    stepRigTrack(resolved.plays, tr, 0.016, true, false, (t) => t === 'gear');
    expect(tr.cur.t).toBeCloseTo(resolved.plays[0]!.seconds, 5);
    expect(phaseOfRigClip(swing, resolved.plays[0]!, tr.cur)).toBeCloseTo(1, 5);

    // Turn gear off -> runs backward cleanly to 0 without jumping.
    const moving = stepRigTrack(resolved.plays, tr, 0.5, true, false, () => false);
    expect(moving).toBe(true);
    expect(tr.cur.t).toBeCloseTo(resolved.plays[0]!.seconds - 0.5, 4);
    stepRigTrack(resolved.plays, tr, 1.0, true, false, () => false);
    expect(tr.cur.t).toBe(0);
  });

  it('fades cleanly back to rest pose when the next play has no clip on that node', () => {
    const resolved = resolveRigPlayback(
      {
        clips: [
          { name: 'swing', trigger: 'always', loop: true },
          { name: 'missing_other', trigger: 'alert', loop: true },
        ],
        nodes: [{ name: 'arm', mesh: 'rig.osmm' }],
      },
      [rig],
      clipsMap,
    );
    const tr = createRigTrack();
    stepRigTrack(resolved.plays, tr, 0.25, true, false, (t) => t === 'always');
    // Switch to alert (play 1 has no clip on node 0 -> fades from swing to rest).
    stepRigTrack(resolved.plays, tr, 0.125, true, false, (t) => t === 'always' || t === 'alert');
    const sample = sampleRigTrackForNode(resolved, 0, tr);
    expect(sample.clipA).toBeUndefined();
    expect(sample.clipB).toBe(swing);
    expect(sample.blend).toBeGreaterThan(0);
    expect(sample.blend).toBeLessThan(1);
    const skin = new Float32Array(MAX_OSMM_JOINTS * 12);
    evaluateCustomRigSkin(rig, sample.clipA, sample.phaseA, sample.clipB, sample.phaseB, sample.blend, skin);
    expect(Number.isFinite(skin[0]!)).toBe(true);
  });
});

describe('main/mods.ts v2 model pack parsing & metadata', () => {
  it('parses and validates rig clips[] in readModelsJson and reads v2 bounds + .osma clips in readModFeatureMetadata', async () => {
    const parsed = readModelsJson(JSON.stringify({
      rigs: [{
        id: 'crane',
        name: 'Dock Crane',
        clips: ['swing', { name: 'deploy', trigger: 'gear', speed: 1.5, loop: false }],
        nodes: [{ name: 'arm', mesh: 'rig.osmm' }],
      }],
    }));
    expect(typeof parsed).not.toBe('string');
    if (typeof parsed !== 'string') {
      expect(parsed.rigs[0]!.clips).toEqual(['swing', { name: 'deploy', trigger: 'gear', speed: 1.5, loop: false }]);
    }
    expect(typeof readModelsJson(JSON.stringify({
      rigs: [{ id: 'crane', clips: [{ name: 'bad', speed: 0 }], nodes: [{ name: 'arm' }] }],
    }))).toBe('string');

    const dir = mkdtempSync(join(tmpdir(), 'drydock-v2-pack-'));
    tempDirs.push(dir);
    const rigBytes = readGlbFixture('rig.osmm');
    const swingBytes = readGlbFixture('swing.osma');
    const modelsText = JSON.stringify({
      rigs: [{ id: 'rig', name: 'Rig', clips: ['swing'], nodes: [{ name: 'arm', mesh: 'rig.osmm' }] }],
    });
    writeFileSync(join(dir, 'models.json'), modelsText);
    writeFileSync(join(dir, 'rig.osmm'), rigBytes);
    writeFileSync(join(dir, 'swing.osma'), swingBytes);
    writeFileSync(join(dir, 'rig.png'), TINY_PNG);

    const sha = (b: Uint8Array | string) => createHash('sha256').update(b).digest('hex');
    const manifest: ModManifest = {
      id: 'crane',
      name: 'Crane Pack',
      description: 'Animated crane rig.',
      version: '1.0.0',
      api: [1, 3],
      kind: 'assets',
      pack_type: 'models',
      displays: [],
      uses: [],
      native: null,
      preview: null,
      options: [],
      mixins: [],
      files: {
        'models.json': sha(modelsText),
        'rig.osmm': sha(rigBytes),
        'swing.osma': sha(swingBytes),
        'rig.png': sha(TINY_PNG),
      },
    };
    const meta = await readModFeatureMetadata(dir, manifest);
    expect(meta.error).toBeUndefined();
    expect(meta.rigSummaries?.[0]?.triangleCount).toBeGreaterThan(0);
    expect(meta.rigSummaries?.[0]?.boundsMax[2]).toBeGreaterThan(meta.rigSummaries?.[0]?.boundsMin[2]!);
    expect(meta.modelClips?.['swing.osma']).toEqual(swingBytes);
    expect(meta.modelTextures?.['rig.png']).toEqual(TINY_PNG);
  });

  it('skips unreferenced .osma files, loads clips referenced by .osmm v2, and errors on referenced .osma over MAX_ASSET_FILE_BYTES', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-v2-clip-refs-'));
    tempDirs.push(dir);
    const rigBytes = readGlbFixture('rig.osmm');
    const swingBytes = readGlbFixture('swing.osma');
    const oversized = new Uint8Array(MAX_ASSET_FILE_BYTES + 1);
    const sha = (b: Uint8Array | string) => createHash('sha256').update(b).digest('hex');

    // No rig.clips: swing.osma is still loaded because rig.osmm v2 lists "swing" in clipNames;
    // unused.osma is skipped even though it exceeds MAX_ASSET_FILE_BYTES.
    const modelsText = JSON.stringify({
      rigs: [{ id: 'rig', name: 'Rig', nodes: [{ name: 'arm', mesh: 'rig.osmm' }] }],
    });
    writeFileSync(join(dir, 'models.json'), modelsText);
    writeFileSync(join(dir, 'rig.osmm'), rigBytes);
    writeFileSync(join(dir, 'swing.osma'), swingBytes);
    writeFileSync(join(dir, 'unused.osma'), oversized);

    const manifest: ModManifest = {
      id: 'crane',
      name: 'Crane Pack',
      description: 'Clip ref test.',
      version: '1.0.0',
      api: [1, 3],
      kind: 'assets',
      pack_type: 'models',
      displays: [],
      uses: [],
      native: null,
      preview: null,
      options: [],
      mixins: [],
      files: {
        'models.json': sha(modelsText),
        'rig.osmm': sha(rigBytes),
        'swing.osma': sha(swingBytes),
        'unused.osma': sha(oversized),
      },
    };
    const okMeta = await readModFeatureMetadata(dir, manifest);
    expect(okMeta.error).toBeUndefined();
    expect(Object.keys(okMeta.modelClips ?? {})).toEqual(['swing.osma']);

    // Referenced .osma exceeding MAX_ASSET_FILE_BYTES must return { error }.
    const modelsWithRef = JSON.stringify({
      rigs: [{ id: 'rig', name: 'Rig', clips: ['unused'], nodes: [{ name: 'arm', mesh: 'rig.osmm' }] }],
    });
    writeFileSync(join(dir, 'models.json'), modelsWithRef);
    const overMeta = await readModFeatureMetadata(dir, {
      ...manifest,
      files: { ...manifest.files, 'models.json': sha(modelsWithRef) },
    });
    expect(overMeta.error).toMatch(/byte limit.*unused\.osma/i);
  });
});

function makeTaggedDesign(group: string): api.Design {
  const base = api.newDesign('spacecraft', 'Test');
  const added = api.applyEdits(base, [
    api.addPartOfType('Mesh', { faces: api.box([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]) }),
  ]);
  const partId = partRows(added.design)[0]!.id;
  return api.applyEdits(added.design, [api.setPartGroup(partId, group)]).design;
}

describe('view/mod-overlays.ts v2 rig playback & v1 motion alignment', () => {
  it('renders and animates a v2 skeletal rig in Play mode and resets on pause', () => {
    const rigBytes = readGlbFixture('rig.osmm');
    const swingBytes = readGlbFixture('swing.osma');
    const rigDef = { id: 'rig', name: 'Crane', clips: [{ name: 'swing', trigger: 'gear' as const, loop: false }], nodes: [{ name: 'arm', mesh: 'rig.osmm' }] };
    const catalog: ModFeatureCatalog = {
      mods: [],
      displayPacks: [],
      modelPacks: [{
        id: 'crane',
        name: 'Crane Pack',
        version: '1.0.0',
        signed: true,
        source: 'dev',
        pack: { rigs: [rigDef] },
        rigSummaries: [{
          packId: 'crane',
          rigId: 'rig',
          name: 'Crane',
          nodeCount: 1,
          triangleCount: 12,
          boundsMin: [-1, -1, 0],
          boundsMax: [1, 1, 2],
          rig: rigDef,
        }],
        meshes: { 'rig.osmm': rigBytes },
        clips: { 'swing.osma': swingBytes },
      }],
      voicePacks: [],
      klaxonPacks: [],
    };
    const registry = new ModFeatureRegistry(undefined, catalog);
    const design = makeTaggedDesign('#osm1-model-crane-rig');
    const fakeScene = {
      boxOf: () => ({ min: [-0.5, -0.5, -0.5] as const, max: [0.5, 0.5, 0.5] as const }),
    } as unknown as ShipScene;

    const overlays = new ModOverlays({ registry, getDesign: () => design });
    overlays.update(fakeScene, []);
    const rigGroup = overlays.group.children.find((c) => c.userData?.['rigId'] === 'rig') as THREE.Group;
    expect(rigGroup).toBeDefined();
    let mesh: THREE.Mesh | null = null;
    rigGroup.traverse((o) => { if (o instanceof THREE.Mesh) mesh = o; });
    expect(mesh).not.toBeNull();

    const posAttr = (mesh! as THREE.Mesh).geometry.getAttribute('position') as THREE.BufferAttribute;
    const readPoints = (): Point[] =>
      Array.from({ length: posAttr.count }, (_, i) => [posAttr.getX(i), posAttr.getY(i), posAttr.getZ(i)]);

    // Start play mode with gear OFF -> frame 1.
    overlays.setPlayActive(true);
    overlays.tick(0.016);
    assertSamePoints(readPoints(), expected.rig.frames['1']!, 'viewport frame 1');

    // Turn gear ON and step 1.2 s -> reaches frame 25.
    overlays.setTriggerState({ gear: true });
    for (let i = 0; i < 80; i++) overlays.tick(0.016);
    assertSamePoints(readPoints(), expected.rig.frames['25']!, 'viewport frame 25');

    // Pause -> resets to rest pose.
    overlays.setPlayActive(false);
    assertSamePoints(readPoints(), expected.rig.rest, 'viewport reset to rest');
    overlays.dispose();
  });

  it('respects model tag -t trigger with node motion trigger and runs triggered slide out and back', () => {
    const rigDef = {
      id: 'hatch',
      name: 'Hatch',
      nodes: [{
        name: 'leaf',
        motion: { kind: 'slide' as const, axis: 'z' as const, speed: 2, range: 4, trigger: 'gear' as const },
      }],
    };
    const catalog: ModFeatureCatalog = {
      mods: [],
      displayPacks: [],
      modelPacks: [{
        id: 'pack',
        name: 'Pack',
        version: '1.0.0',
        signed: true,
        source: 'dev',
        pack: { rigs: [rigDef] },
        rigSummaries: [{
          packId: 'pack',
          rigId: 'hatch',
          name: 'Hatch',
          nodeCount: 1,
          triangleCount: 0,
          boundsMin: [0, 0, 0],
          boundsMax: [1, 1, 1],
          rig: rigDef,
        }],
      }],
      voicePacks: [],
      klaxonPacks: [],
    };
    const registry = new ModFeatureRegistry(undefined, catalog);
    const design = makeTaggedDesign('#osm1-model-pack-hatch-talert');
    const fakeScene = {
      boxOf: () => ({ min: [0, 0, 0] as const, max: [1, 1, 1] as const }),
    } as unknown as ShipScene;

    const overlays = new ModOverlays({ registry, getDesign: () => design });
    overlays.update(fakeScene, []);
    overlays.setPlayActive(true);

    const rigGroup = overlays.group.children.find((c) => c.userData?.['rigId'] === 'hatch') as THREE.Group;
    const pivotGroup = rigGroup.children[0]!.children[0] as THREE.Group;

    // gear ON but alert OFF (tag requires -talert): node MUST NOT move.
    overlays.setTriggerState({ gear: true, alert: false });
    for (let i = 0; i < 10; i++) overlays.tick(0.05);
    expect(pivotGroup.matrix.elements[14]).toBeCloseTo(0, 4);

    // alert ON + gear ON: deploys out smoothly to +4 ft and holds there (not sine wave back to -4!).
    overlays.setTriggerState({ gear: true, alert: true });
    for (let i = 0; i < 20; i++) overlays.tick(0.05);
    expect(pivotGroup.matrix.elements[14]).toBeCloseTo(4, 3);
    // Keep stepping: still holds at +4 ft!
    for (let i = 0; i < 10; i++) overlays.tick(0.05);
    expect(pivotGroup.matrix.elements[14]).toBeCloseTo(4, 3);

    // Turn gear OFF: retracts smoothly back to 0.
    overlays.setTriggerState({ gear: false });
    for (let i = 0; i < 20; i++) overlays.tick(0.05);
    expect(pivotGroup.matrix.elements[14]).toBeCloseTo(0, 3);

    overlays.dispose();
  });

  it('spins v1 rig nodes at 10 deg/s per unit of models.json speed (matching part_fx.cpp)', () => {
    const rigDef = {
      id: 'rotor',
      name: 'Rotor',
      nodes: [{
        name: 'blades',
        motion: { kind: 'spin' as const, axis: 'z' as const, speed: 9 }, // 90 deg/s
      }],
    };
    const catalog: ModFeatureCatalog = {
      mods: [],
      displayPacks: [],
      modelPacks: [{
        id: 'pack',
        name: 'Pack',
        version: '1.0.0',
        signed: true,
        source: 'dev',
        pack: { rigs: [rigDef] },
        rigSummaries: [{
          packId: 'pack',
          rigId: 'rotor',
          name: 'Rotor',
          nodeCount: 1,
          triangleCount: 0,
          boundsMin: [0, 0, 0],
          boundsMax: [1, 1, 1],
          rig: rigDef,
        }],
      }],
      voicePacks: [],
      klaxonPacks: [],
    };
    const registry = new ModFeatureRegistry(undefined, catalog);
    const design = makeTaggedDesign('#osm1-model-pack-rotor');
    const fakeScene = {
      boxOf: () => ({ min: [0, 0, 0] as const, max: [1, 1, 1] as const }),
    } as unknown as ShipScene;

    const overlays = new ModOverlays({ registry, getDesign: () => design });
    overlays.update(fakeScene, []);
    overlays.setPlayActive(true);
    const rigGroup = overlays.group.children.find((c) => c.userData?.['rigId'] === 'rotor') as THREE.Group;
    const pivotGroup = rigGroup.children[0]!.children[0] as THREE.Group;

    // Warm up weight to ~1, then step 0.25 s at 90 deg/s -> ~22.5 deg change.
    for (let i = 0; i < 40; i++) overlays.tick(0.05);
    const angle0 = Math.atan2(pivotGroup.matrix.elements[1]!, pivotGroup.matrix.elements[0]!);
    for (let i = 0; i < 5; i++) overlays.tick(0.05);
    const angle1 = Math.atan2(pivotGroup.matrix.elements[1]!, pivotGroup.matrix.elements[0]!);
    let deltaDeg = ((angle1 - angle0) * 180) / Math.PI;
    while (deltaDeg < 0) deltaDeg += 360;
    expect(deltaDeg).toBeCloseTo(22.5, 0);

    overlays.dispose();
  });
});

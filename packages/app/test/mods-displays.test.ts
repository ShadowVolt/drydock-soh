// SPDX-License-Identifier: MIT
// Mods' displays on the ship in Preview (renderer/preview/mod-displays.ts), with mods that a fake StartMod stands for.
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import type { DisplayKind, PreviewModShip, TaggedFace } from '@drydock-soh/core-rs';
import { MOST_DISPLAYS } from '../src/shared/mods/limits';
import type { ModPack, ShownDisplay } from '../src/shared/mods/protocol';
import { TEXT } from '../src/shared/text';
import { ModDisplays } from '../src/renderer/preview/mod-displays';
import { ModEffectsManager } from '../src/renderer/preview/mod-effects';
import type { ModHears, ModPort, StartMod } from '../src/renderer/preview/mod-link';
import { PanelDrawing } from '../src/renderer/preview/mod-panel';
import { SceneDrawing } from '../src/renderer/preview/mod-scene';
import { ABOARD_LIGHT_GLSL, RoomLight } from '../src/renderer/view/room-light';

function makeMod(id: string, displays: DisplayKind[], uses: ModPack['manifest']['uses'] = ['ship', 'panels', 'holograms']): ModPack {
  return {
    manifest: {
      id,
      name: id,
      description: 'Test mod',
      version: '1.0.0',
      api: [1, 0],
      displays,
      uses,
      native: `${id}.dll`,
      preview: `${id}.wasm`,
      options: [],
      mixins: [],
      files: {},
    },
    signed: false,
    bytes: new Uint8Array(),
  };
}

function makeFace(part: number, kind: string, at: [number, number, number], over: Partial<TaggedFace> = {}): TaggedFace {
  return {
    part,
    version: 1,
    pack: null,
    kind,
    look: 0,
    high: false,
    scale100: 100,
    up: false,
    toShip: new Float64Array([1, 0, 0, at[0], 0, 1, 0, at[1], 0, 0, 1, at[2], 0, 0, 0, 1]),
    widthFt: 8,
    heightFt: 4,
    level: kind === 'sensmap',
    refused: null,
    ...over,
  };
}

function makeShip(aboard = true): PreviewModShip {
  return {
    has: 2047,
    alert: 0,
    on: 15,
    fitted: 143,
    structure: 1,
    worstSystem: 1,
    fuel: 1,
    capacitor: 1,
    shields: [1, 1, 1, 1, 1, 1],
    sensorRangeFt: 500_000,
    speedFps: 0,
    name: 'Test',
    design: 'Test',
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
    aboard,
  };
}

interface FakePort {
  readonly port: ModPort;
  readonly hears: ModHears;
  readonly opened: ShownDisplay[];
  readonly fed: PreviewModShip[];
  readonly draws: number[];
  readonly hulls: Float32Array[];
  ended: number;
}

function fakeStart(): { start: StartMod; ports: FakePort[] } {
  const ports: FakePort[] = [];
  const start: StartMod = (mod, _opts, hears) => {
    const opened: ShownDisplay[] = [];
    const fed: PreviewModShip[] = [];
    const draws: number[] = [];
    const hulls: Float32Array[] = [];
    const fp: FakePort = {
      hears,
      opened,
      fed,
      draws,
      hulls,
      ended: 0,
      port: {
        mod,
        open: (d) => opened.push(d),
        close: () => undefined,
        feed: (s) => fed.push(s),
        hull: (xyz) => hulls.push(xyz),
        draw: (now) => draws.push(now),
        end: () => {
          fp.ended++;
        },
      },
    };
    ports.push(fp);
    return fp.port;
  };
  return { start, ports };
}

const flush = () => new Promise<void>((r) => setTimeout(r, 0));

function makeCamera(x: number, y: number, z: number): THREE.PerspectiveCamera {
  const cam = new THREE.PerspectiveCamera(60, 16 / 9, 0.1, 1000);
  cam.position.set(x, y, z);
  cam.updateMatrixWorld();
  return cam;
}

describe("mods' displays", () => {
  it('are two in a ship with both tags, and a ship without a tag asks for nothing', async () => {
    const shipGroup = new THREE.Group();
    const { start, ports } = fakeStart();
    let modsAsked = 0;

    const empty = new ModDisplays({
      design: { name: 'Empty' } as api.Design,
      ship: shipGroup,
      mods: async () => {
        modsAsked++;
        return { mods: [], left: [] };
      },
      tagged: () => [],
      note: () => undefined,
      name: (p) => `Part ${p}`,
      start,
    });
    empty.begin();
    await flush();
    expect(modsAsked).toBe(0);
    expect(ports.length).toBe(0);
    expect(empty.wants(1000)).toBe(false);
    empty.end();

    const statusMod = makeMod('status', [{ kind: 'status', hologram: false }]);
    const radarMod = makeMod('radar', [{ kind: 'sensmap', hologram: true }]);
    const faces = [makeFace(1, 'status', [0, 10, 0]), makeFace(2, 'sensmap', [0, 20, 0])];
    const both = new ModDisplays({
      design: { name: 'Two' } as api.Design,
      ship: shipGroup,
      mods: async () => {
        modsAsked++;
        return { mods: [statusMod, radarMod], left: [] };
      },
      tagged: (_d, kinds) => (kinds.length === 0 ? faces.map((f) => ({ ...f, refused: 'kind' as const })) : faces),
      note: () => undefined,
      name: (p) => `Part ${p}`,
      start,
    });
    both.begin();
    await flush();
    both.draw(makeCamera(0, 0, 0), 720, 100);
    expect(modsAsked).toBe(1);
    expect(ports.length).toBe(2);
    expect(ports.flatMap((p) => p.opened).length).toBe(2);
    expect(both.wants(100)).toBe(true);
    expect(both.wants(105)).toBe(false);
    both.follow(makeShip(true), 105);
    expect(both.wants(150)).toBe(false);
    expect(both.wants(205)).toBe(true);
    both.end();
  });

  it('show their resting picture from outside', async () => {
    const shipGroup = new THREE.Group();
    const { start, ports } = fakeStart();
    const statusMod = makeMod('status', [{ kind: 'status', hologram: false }]);
    const faces = [makeFace(1, 'status', [0, 10, 0])];
    const displays = new ModDisplays({
      design: { name: 'Outside' } as api.Design,
      ship: shipGroup,
      mods: async () => ({ mods: [statusMod], left: [] }),
      tagged: (_d, kinds) => (kinds.length === 0 ? faces.map((f) => ({ ...f, refused: 'kind' as const })) : faces),
      note: () => undefined,
      name: (p) => `Part ${p}`,
      start,
    });
    displays.begin();
    await flush();
    displays.draw(makeCamera(0, 0, 0), 720, 0);
    displays.follow(makeShip(false), 0);
    expect(ports[0]!.fed[0]!.aboard).toBe(false);
    displays.end();
  });

  it('have their picture on the face, or where the scene puts it, and never both', async () => {
    const shipGroup = new THREE.Group();
    const { start, ports } = fakeStart();
    const mod = makeMod('combo', [{ kind: 'status', hologram: false }]);
    const faces = [makeFace(1, 'status', [0, 5, 0])];
    const displays = new ModDisplays({
      design: { name: 'Combo' } as api.Design,
      ship: shipGroup,
      mods: async () => ({ mods: [mod], left: [] }),
      tagged: (_d, kinds) => (kinds.length === 0 ? faces.map((f) => ({ ...f, refused: 'kind' as const })) : faces),
      note: () => undefined,
      name: (p) => `Part ${p}`,
      start,
    });
    displays.begin();
    await flush();
    displays.draw(makeCamera(0, 0, 0), 720, 0);
    const panelObj = shipGroup.getObjectByName('mod panel 1')!;
    const panelMesh = panelObj.children[0]!;

    ports[0]!.hears.pictures({ panels: [{ id: 1, steps: { ground: 0x000000ff, steps: [] } }], scenes: [], paces: [], log: [] });
    expect(panelMesh.visible).toBe(true);

    // Putting a 'panel' piece into the scene hides the face mesh.
    ports[0]!.hears.pictures({
      panels: [],
      scenes: [{ id: 1, scene: { pieces: [{ kind: 'panel', corner: [0, 0, 0], right: [1, 0, 0], up: [0, 1, 0] }] } }],
      paces: [],
      log: [],
    });
    expect(panelMesh.visible).toBe(false);

    // Removing 'panel' from the scene puts it back on the face.
    ports[0]!.hears.pictures({ panels: [], scenes: [{ id: 1, scene: { pieces: [] } }], paces: [], log: [] });
    expect(panelMesh.visible).toBe(true);
    displays.end();
  });

  it('are 32 at the most, the nearest first', async () => {
    const shipGroup = new THREE.Group();
    const { start, ports } = fakeStart();
    const notes: string[] = [];
    const mod = makeMod('status', [{ kind: 'status', hologram: false }]);
    const faces = Array.from({ length: MOST_DISPLAYS + 3 }, (_, i) => makeFace(i + 1, 'status', [0, i * 10, 0]));
    const displays = new ModDisplays({
      design: { name: 'Many' } as api.Design,
      ship: shipGroup,
      mods: async () => ({ mods: [mod], left: [] }),
      tagged: (_d, kinds) => (kinds.length === 0 ? faces.map((f) => ({ ...f, refused: 'kind' as const })) : faces),
      note: (t) => notes.push(t),
      name: (p) => `Part ${p}`,
      start,
    });
    displays.begin();
    await flush();
    // Eye near the far end: highest part ids should open first.
    displays.draw(makeCamera(0, (MOST_DISPLAYS + 2) * 10, 0), 720, 0);
    expect(ports[0]!.opened.length).toBe(MOST_DISPLAYS);
    expect(ports[0]!.opened.some((d) => d.face.part === MOST_DISPLAYS + 3)).toBe(true);
    expect(ports[0]!.opened.some((d) => d.face.part === 1)).toBe(false);
    expect(notes.length).toBe(3);
    expect(notes[0]).toBe(TEXT.preview.mods.refused.many('Part 3'));
    displays.end();
  });

  it('leave a face as painted, with one note, for each reason a tag is refused', async () => {
    const shipGroup = new THREE.Group();
    const { start, ports } = fakeStart();
    const notes: string[] = [];
    const mod = makeMod('status', [{ kind: 'status', hologram: false }]);
    const faces: TaggedFace[] = [
      makeFace(1, '', [0, 0, 0], { refused: 'version' }),
      makeFace(2, '', [0, 0, 0], { refused: 'form' }),
      makeFace(3, 'foo', [0, 0, 0], { refused: 'pack', pack: 'other' }),
      makeFace(4, 'bar', [0, 0, 0], { refused: 'kind' }),
      makeFace(5, 'status', [0, 0, 0], { refused: 'bent' }),
      makeFace(6, 'status', [0, 0, 0], { refused: 'outline' }),
      makeFace(7, 'status', [0, 0, 0], { refused: 'tilted' }),
    ];
    const displays = new ModDisplays({
      design: { name: 'Bad' } as api.Design,
      ship: shipGroup,
      mods: async () => ({ mods: [mod], left: [] }),
      tagged: () => faces,
      note: (t) => notes.push(t),
      name: (p) => `Part ${p}`,
      start,
    });
    displays.begin();
    await flush();
    displays.draw(makeCamera(0, 0, 0), 720, 0);
    expect(ports.length).toBe(0);
    expect(notes.length).toBe(7);
    expect(notes[0]).toBe(TEXT.preview.mods.refused.version('Part 1'));
    expect(notes[2]).toBe(TEXT.preview.mods.refused.pack('Part 3', 'foo', 'other'));
    displays.end();
  });

  it('draw the pieces of a hologram in the order given, and holograms from back to front', async () => {
    const shipGroup = new THREE.Group();
    const { start, ports } = fakeStart();
    const radar = makeMod('radar', [{ kind: 'sensmap', hologram: true }]);
    const faces = [makeFace(1, 'sensmap', [0, 10, 0]), makeFace(2, 'sensmap', [0, 50, 0])];
    const displays = new ModDisplays({
      design: { name: 'Order' } as api.Design,
      ship: shipGroup,
      mods: async () => ({ mods: [radar], left: [] }),
      tagged: (_d, kinds) => (kinds.length === 0 ? faces.map((f) => ({ ...f, refused: 'kind' as const })) : faces),
      note: () => undefined,
      name: (p) => `Part ${p}`,
      start,
    });
    displays.begin();
    await flush();
    const cam = makeCamera(0, 0, 0);
    displays.draw(cam, 720, 0);
    const tri = new Uint32Array([0, 1, 2]);
    const xyz = new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]);
    const lineXyz = new Float32Array([0, 0, 0, 1, 0, 0]);
    ports[0]!.hears.pictures({
      panels: [],
      scenes: [
        { id: 1, scene: { pieces: [{ kind: 'mesh', xyz, triangles: tri, rgba: 0xff0000ff }, { kind: 'lines', xyz: lineXyz, widthPx: 2, rgba: 0x00ff00ff }] } },
        { id: 2, scene: { pieces: [{ kind: 'mesh', xyz, triangles: tri, rgba: 0x0000ffff }, { kind: 'lines', xyz: lineXyz, widthPx: 2, rgba: 0xffffffff }] } },
      ],
      paces: [],
      log: [],
    });
    displays.draw(cam, 720, 16);
    const nearScene = shipGroup.getObjectByName('mod scene 1')!;
    const farScene = shipGroup.getObjectByName('mod scene 2')!;
    expect(farScene.children[0]!.renderOrder).toBeLessThan(farScene.children[1]!.renderOrder);
    expect(farScene.children[1]!.renderOrder).toBeLessThan(nearScene.children[0]!.renderOrder);
    expect(nearScene.children[0]!.renderOrder).toBeLessThan(nearScene.children[1]!.renderOrder);
    displays.end();
  });

  it('go back to the painted face when their mod stops, with one note, and let go of every picture and worker at the end', async () => {
    const shipGroup = new THREE.Group();
    const { start, ports } = fakeStart();
    const notes: string[] = [];
    const mod = makeMod('status', [{ kind: 'status', hologram: false }]);
    const faces = [makeFace(1, 'status', [0, 10, 0])];
    const displays = new ModDisplays({
      design: { name: 'Stop' } as api.Design,
      ship: shipGroup,
      mods: async () => ({ mods: [mod], left: [] }),
      tagged: (_d, kinds) => (kinds.length === 0 ? faces.map((f) => ({ ...f, refused: 'kind' as const })) : faces),
      note: (t) => notes.push(t),
      name: (p) => `Part ${p}`,
      start,
    });
    displays.begin();
    await flush();
    displays.draw(makeCamera(0, 0, 0), 720, 0);
    expect(shipGroup.children.length).toBe(1);
    expect(shipGroup.children[0]!.children.length).toBe(2);

    ports[0]!.hears.stopped('boom');
    expect(shipGroup.children.length).toBe(0);
    expect(notes).toEqual([TEXT.preview.mods.stopped('status')]);

    // End is idempotent.
    displays.end();
    displays.end();
    expect(ports[0]!.ended).toBe(0); // already removed when stopped

    const live = new ModDisplays({
      design: { name: 'Live' } as api.Design,
      ship: shipGroup,
      mods: async () => ({ mods: [mod], left: [] }),
      tagged: (_d, kinds) => (kinds.length === 0 ? faces.map((f) => ({ ...f, refused: 'kind' as const })) : faces),
      note: (t) => notes.push(t),
      name: (p) => `Part ${p}`,
      start,
    });
    live.begin();
    await flush();
    live.draw(makeCamera(0, 0, 0), 720, 0);
    expect(shipGroup.children.length).toBe(1);
    expect(shipGroup.children[0]!.children.length).toBe(2);
    live.end();
    live.end();
    expect(shipGroup.children.length).toBe(0);
    expect(ports[1]!.ended).toBe(1);
  });

  it('starts untagged API 1.1 ship-level mods and resets their effects on stop', async () => {
    const shipGroup = new THREE.Group();
    const partMesh = new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), new THREE.MeshBasicMaterial());
    partMesh.userData.partId = 9;
    shipGroup.add(partMesh);

    const { start, ports } = fakeStart();
    const fxMod = makeMod('immersion', [], ['ship', 'effects', 'lights', 'parts']);
    const displays = new ModDisplays({
      design: { name: 'Untagged' } as api.Design,
      ship: shipGroup,
      mods: async () => ({ mods: [fxMod], left: [] }),
      tagged: () => [],
      allowUntaggedMods: true,
      note: () => undefined,
      name: (p) => `Part ${p}`,
      start,
    });
    displays.begin();
    await flush();
    displays.draw(makeCamera(0, 0, 0), 720, 100);
    expect(ports.length).toBe(1);
    expect(displays.wants(100)).toBe(true);

    ports[0]!.hears.pictures({
      panels: [],
      scenes: [],
      paces: [],
      log: [],
      effects: {
        roomLightScales: [{ roomName: '', rgb: [0.25, 0.25, 0.25] }],
        meshes: [{ op: 'hide', partId: 9, hidden: true }],
      },
    });
    expect(displays.effects.roomLightScale(100)).toEqual([0.25, 0.25, 0.25]);
    expect(partMesh.visible).toBe(false);

    ports[0]!.hears.stopped('crash');
    expect(displays.effects.roomLightScale(100)).toEqual([1, 1, 1]);
    expect(partMesh.visible).toBe(true);
    displays.end();
  });

  it('routes #osm1-dd-navmap to displays.json pack, shared tag_id #osm1-oshl-* to separate mods, and honors displayOwners on #osd1-', async () => {
    const shipGroup = new THREE.Group();
    const { start, ports } = fakeStart();
    const ddCodeMod: ModPack = {
      ...makeMod('dd-code', [{ kind: 'navmap', hologram: false }]),
      manifest: { ...makeMod('dd-code', [{ kind: 'navmap', hologram: false }]).manifest, tag_id: 'dd' },
    };
    const navMod: ModPack = {
      ...makeMod('oshl-nav', [{ kind: 'navmap', hologram: true }]),
      manifest: { ...makeMod('oshl-nav', [{ kind: 'navmap', hologram: true }]).manifest, tag_id: 'oshl' },
    };
    const sensMod: ModPack = {
      ...makeMod('oshl-sens', [{ kind: 'sensmap', hologram: true }]),
      manifest: { ...makeMod('oshl-sens', [{ kind: 'sensmap', hologram: true }]).manifest, tag_id: 'oshl' },
    };
    // Alphabetically earlier mod than oshl-nav, overridden by displayOwners.
    const aaaNav = makeMod('aaa-nav', [{ kind: 'navmap', hologram: false }]);

    const faces: TaggedFace[] = [
      makeFace(1, 'navmap', [0, 5, 0], { pack: 'dd' }),
      makeFace(2, 'navmap', [0, 10, 0], { pack: 'oshl', raise10: 25, holo: true }),
      makeFace(3, 'sensmap', [0, 15, 0], { pack: 'oshl' }),
      makeFace(4, 'navmap', [0, 20, 0], { pack: null }),
    ];

    const displayPacks = new Map([
      [
        'dd',
        {
          def: {
            displays: [
              {
                kind: 'navmap',
                name: 'DD Navmap',
                hologram: false,
                background: '#000000',
                looks: [{ id: 0, name: 'Default', bg: '#000000', primary: '#ffffff', accent: '#ffffff', warn: '#ffffff', crit: '#ffffff', text: '#ffffff' }],
                widgets: [],
              },
            ],
          },
        },
      ],
    ]);

    const displays = new ModDisplays({
      design: { name: 'Routing' } as api.Design,
      ship: shipGroup,
      mods: async () => ({
        mods: [ddCodeMod, navMod, sensMod, aaaNav],
        left: [],
        displayOwners: { navmap: 'oshl-nav' },
      }),
      tagged: (_d, kinds) => (kinds.length === 0 ? faces.map((f) => ({ ...f, refused: 'kind' as const })) : faces),
      displayPacks,
      note: () => undefined,
      name: (p) => `Part ${p}`,
      start,
    });
    displays.begin();
    await flush();
    displays.draw(makeCamera(0, 0, 0), 720, 100);

    // #osm1-dd-navmap went to displays.json pack (never started dd-code).
    expect(ports.find((p) => p.port.mod.manifest.id === 'dd-code')).toBeUndefined();
    expect(shipGroup.children.some((c) => c.name.startsWith('display pack dd:navmap'))).toBe(true);

    // #osm1-oshl-navmap and #osd1-navmap (via displayOwners) both routed to oshl-nav (not aaa-nav).
    const navPort = ports.find((p) => p.port.mod.manifest.id === 'oshl-nav')!;
    const sensPort = ports.find((p) => p.port.mod.manifest.id === 'oshl-sens')!;
    expect(navPort).toBeDefined();
    expect(sensPort).toBeDefined();
    expect(ports.find((p) => p.port.mod.manifest.id === 'aaa-nav')).toBeUndefined();
    expect(navPort.opened.map((d) => d.face.part).sort((a, b) => a - b)).toEqual([2, 4]);
    expect(sensPort.opened.map((d) => d.face.part)).toEqual([3]);

    // raise10 and holo forwarded on ShownDisplay.
    const raised = navPort.opened.find((d) => d.face.part === 2)!;
    expect(raised.face.raise10).toBe(25);
    expect(raised.face.holo).toBe(true);
    expect(raised.hologram).toBe(true);

    displays.end();
  });

  it('forwards hideUnnamedSystems, stageOptionFolder, and sanitized folder options without leaking OS paths', async () => {
    const shipGroup = new THREE.Group();
    const seenOpts: Record<string, string>[] = [];
    const seenExtras: unknown[] = [];
    const stageFn = async () => ({ names: ['a.ogg'], files: { 'a.ogg': new Uint8Array([1]) }, truncated: false });
    const start: StartMod = (mod, opts, _hears, _packs, extras) => {
      seenOpts.push({ ...opts });
      seenExtras.push(extras);
      return {
        mod,
        open: () => undefined,
        close: () => undefined,
        feed: () => undefined,
        hull: () => undefined,
        draw: () => undefined,
        end: () => undefined,
      };
    };

    const musicMod: ModPack = {
      manifest: {
        ...makeMod('dj', [{ kind: 'status', hologram: false }], ['ship', 'panels', 'music', 'files']).manifest,
        api: [1, 2],
        options: [
          { id: 'music_dir', name: 'Music', type: 'folder' },
          { id: 'voice_pack', name: 'Voice', type: 'pack-ref', pack_type: 'voice', default: 'default-voice' },
        ],
      },
      signed: false,
      bytes: new Uint8Array(),
      options: { music_dir: 'C:\\secret\\music' },
    };

    const displays = new ModDisplays({
      design: { name: 'Privacy' } as api.Design,
      ship: shipGroup,
      mods: async () => ({ mods: [musicMod], left: [], hideUnnamedSystems: true }),
      tagged: (_d, kinds) => (kinds.length === 0 ? [makeFace(1, 'status', [0, 5, 0], { refused: 'kind' })] : [makeFace(1, 'status', [0, 5, 0])]),
      stageOptionFolder: stageFn,
      note: () => undefined,
      name: (p) => `Part ${p}`,
      start,
    });
    displays.begin();
    await flush();
    displays.draw(makeCamera(0, 0, 0), 720, 0);

    // Folder OS path stripped; pack-ref default kept.
    expect(seenOpts[0]).toEqual({ voice_pack: 'default-voice' });
    expect(seenExtras[0]).toEqual({ hideUnnamedSystems: true, stageOptionFolder: stageFn });
    displays.end();
  });

  it('encodes RoomLight sunsBlocked (bit 0) and interior (bit 1) separately so sunlit interior rooms receive alRoomScale and sunlight', () => {
    const rl = new RoomLight();
    const w = (): number => (rl.light.array as Float32Array)[3]!;

    // Sunlit interior room (e.g. windowed bridge): sunsBlocked=false, interior=true -> w === 2.
    rl.set([0.5, 0.5, 0.5], false, [0, 0, 0], true);
    expect(w()).toBe(2);
    // Default interior parameter is true.
    rl.set([0.5, 0.5, 0.5], false);
    expect(w()).toBe(2);

    // Windowless interior room: sunsBlocked=true, interior=true -> w === 3.
    rl.set([0.5, 0.5, 0.5], true, [0, 0, 0], true);
    expect(w()).toBe(3);

    // Exterior hull: sunsBlocked=false, interior=false -> w === 0.
    rl.set([0.5, 0.5, 0.5], false, [0, 0, 0], false);
    expect(w()).toBe(0);

    // Exterior hull with sun blocked: sunsBlocked=true, interior=false -> w === 1.
    rl.set([0.5, 0.5, 0.5], true, [0, 0, 0], false);
    expect(w()).toBe(1);

    // Shader unpacks bit 0 (sunsBlocked) and bit 1 (isInterior) independently.
    expect(ABOARD_LIGHT_GLSL).toContain('float sunsBlocked = mod( floor( vRoomLight.w + 0.5 ), 2.0 );');
    expect(ABOARD_LIGHT_GLSL).toContain('float isInterior = step( 1.5, vRoomLight.w );');
    expect(ABOARD_LIGHT_GLSL).toContain('isInterior > 0.5 ? vRoomLight.rgb * alRoomScale : vRoomLight.rgb');
    expect(ABOARD_LIGHT_GLSL).toContain('if ( sunsBlocked < 0.5 )');
  });

  it('tracks live animated part transforms in ModEffectsManager and copies them onto display wrapper groups in lockstep, resetting to identity on stopMod', async () => {
    const shipGroup = new THREE.Group();
    const fx = new ModEffectsManager({ ship: shipGroup });
    const partId = 7;
    const handle = 0x4000_0000 | partId;
    const matArr = new Float32Array([
      0, 1, 0, 0,
      -1, 0, 0, 0,
      0, 0, 1, 0,
      3, 4, 5, 1,
    ]);

    expect(fx.getPartTransform(partId)).toBeNull();
    fx.apply('anim', { meshes: [{ op: 'draw', mesh: handle, mat4: matArr, tintRgba: 0xffffffff, emissive: 0 }] }, 0);
    const live = fx.getPartTransform(partId);
    expect(live).not.toBeNull();
    expect(Array.from(live!.elements)).toEqual(Array.from(matArr));

    // Omitting the part from a later draw clears its transform.
    fx.apply('anim', { meshes: [{ op: 'draw', mesh: 0x4000_0000 | 8, mat4: matArr, tintRgba: 0xffffffff, emissive: 0 }] }, 16);
    expect(fx.getPartTransform(partId)).toBeNull();
    expect(fx.getPartTransform(8)).not.toBeNull();

    // Freeing clears its transform.
    fx.apply('anim', { meshes: [{ op: 'free', mesh: 0x4000_0000 | 8 }] }, 32);
    expect(fx.getPartTransform(8)).toBeNull();

    // stopMod clears any active transforms.
    fx.apply('anim', { meshes: [{ op: 'draw', mesh: handle, mat4: matArr, tintRgba: 0xffffffff, emissive: 0 }] }, 48);
    expect(fx.getPartTransform(partId)).not.toBeNull();
    fx.stopMod('anim');
    expect(fx.getPartTransform(partId)).toBeNull();
    fx.dispose();

    // End-to-end with ModDisplays: both code display root and display pack root follow live part transform and reset to identity on stopMod.
    const ship2 = new THREE.Group();
    const { start, ports } = fakeStart();
    const displayMod = makeMod('status', [{ kind: 'status', hologram: false }]);
    const animMod = makeMod('door-anim', [], ['ship', 'effects', 'parts']);
    const faces: TaggedFace[] = [
      makeFace(partId, 'status', [0, 10, 0]),
      makeFace(partId, 'ops', [0, 10, 0], { pack: 'dd' }),
    ];
    const displayPacks = new Map([
      [
        'dd',
        {
          def: {
            displays: [
              {
                kind: 'ops',
                name: 'Ops',
                hologram: false,
                background: '#000000',
                looks: [{ id: 0, name: 'Default', bg: '#000000', primary: '#ffffff', accent: '#ffffff', warn: '#ffffff', crit: '#ffffff', text: '#ffffff' }],
                widgets: [],
              },
            ],
          },
        },
      ],
    ]);

    const displays = new ModDisplays({
      design: { name: 'Animated' } as api.Design,
      ship: ship2,
      mods: async () => ({ mods: [displayMod, animMod], left: [] }),
      tagged: (_d, kinds) => (kinds.length === 0 ? faces.map((f) => ({ ...f, refused: 'kind' as const })) : faces),
      displayPacks,
      allowUntaggedMods: true,
      note: () => undefined,
      name: (p) => `Part ${p}`,
      start,
    });
    displays.begin();
    await flush();
    const cam = makeCamera(0, 0, 0);
    displays.draw(cam, 720, 0);

    const panelObj = ship2.getObjectByName('mod panel 1')!;
    const sceneObj = ship2.getObjectByName('mod scene 1')!;
    const displayRoot = panelObj.parent as THREE.Group;
    expect(displayRoot).toBe(sceneObj.parent);
    expect(displayRoot.parent).toBe(ship2);
    expect(displayRoot.matrixAutoUpdate).toBe(false);

    const packRoot = ship2.children.find((c) => c.name.startsWith('display pack dd:ops')) as THREE.Group;
    expect(packRoot).toBeDefined();
    expect(packRoot.matrixAutoUpdate).toBe(false);
    expect(packRoot.children.length).toBe(1);

    // Animating mod draws partId with matArr.
    const animPort = ports.find((p) => p.port.mod.manifest.id === 'door-anim')!;
    animPort.hears.pictures({
      panels: [],
      scenes: [],
      paces: [],
      log: [],
      effects: { meshes: [{ op: 'draw', mesh: handle, mat4: matArr, tintRgba: 0xffffffff, emissive: 0 }] },
    });
    displays.draw(cam, 720, 16);
    expect(Array.from(displayRoot.matrix.elements)).toEqual(Array.from(matArr));
    expect(Array.from(packRoot.matrix.elements)).toEqual(Array.from(matArr));

    // Stopping the animating mod resets both wrapper groups to identity.
    const identity = Array.from(new THREE.Matrix4().identity().elements);
    animPort.hears.stopped('done');
    displays.draw(cam, 720, 32);
    expect(displays.effects.getPartTransform(partId)).toBeNull();
    expect(Array.from(displayRoot.matrix.elements)).toEqual(identity);
    expect(Array.from(packRoot.matrix.elements)).toEqual(identity);

    displays.end();
    expect(ship2.children.length).toBe(0);
  });

  it('merges consecutive mesh runs and consecutive line runs into single batched draw calls in order', () => {
    const shown: ShownDisplay = {
      id: 1,
      face: makeFace(1, 'damagemap', [0, 0, 0], { level: true }),
      hologram: true,
      pxW: 256,
      pxH: 256,
    };
    const panelTex = new THREE.Texture();
    const sd = new SceneDrawing(shown, panelTex);

    const xyz0 = new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]);
    const xyz1 = new Float32Array([2, 0, 0, 3, 0, 0, 2, 1, 0]);
    const tri = new Uint32Array([0, 1, 2]);
    const line0 = new Float32Array([0, 0, 0, 1, 0, 0]);
    const line1 = new Float32Array([2, 0, 0, 3, 0, 0]);

    sd.show({
      pieces: [
        { kind: 'mesh', xyz: xyz0, triangles: tri, rgba: 0xff0000ff },
        { kind: 'mesh', xyz: xyz1, triangles: tri, rgba: 0x00ff00ff },
        { kind: 'lines', xyz: line0, widthPx: 2, rgba: 0x0000ffff },
        { kind: 'lines', xyz: line1, widthPx: 3, rgba: 0xffffffff },
      ],
    });

    expect(sd.object.children.length).toBe(2);
    const mergedMesh = sd.object.children[0] as THREE.Mesh<THREE.BufferGeometry>;
    const idx = mergedMesh.geometry.getIndex()!.array as Uint32Array;
    expect(Array.from(idx)).toEqual([0, 1, 2, 3, 4, 5]);
    const colors = mergedMesh.geometry.getAttribute('aColor')!.array as Uint8Array;
    expect(Array.from(colors.subarray(0, 4))).toEqual([255, 0, 0, 255]);
    expect(Array.from(colors.subarray(12, 16))).toEqual([0, 255, 0, 255]);

    const mergedLines = sd.object.children[1] as THREE.Mesh<THREE.BufferGeometry>;
    expect(mergedLines.geometry.getAttribute('position')!.count).toBe(12);

    sd.end();
    panelTex.dispose();
  });

  it('skips rebuilding identical scenes and skips repainting identical panels', () => {
    const shown: ShownDisplay = {
      id: 1,
      face: makeFace(1, 'status', [0, 0, 0]),
      hologram: false,
      pxW: 64,
      pxH: 32,
    };
    const panel = new PanelDrawing(shown);
    const steps = { ground: 0x000000ff, steps: [{ kind: 'rect' as const, x: 1, y: 2, w: 3, h: 4, radius: 0, rgba: 0xffffffff }] };
    let uploads = 0;
    const origDesc = Object.getOwnPropertyDescriptor(THREE.Texture.prototype, 'needsUpdate')!;
    Object.defineProperty(panel.picture, 'needsUpdate', {
      configurable: true,
      get: () => false,
      set: (v: boolean) => {
        if (v) uploads++;
        origDesc.set?.call(panel.picture, v);
      },
    });
    panel.show(steps);
    expect(uploads).toBe(1);
    panel.show({ ground: 0x000000ff, steps: [{ kind: 'rect', x: 1, y: 2, w: 3, h: 4, radius: 0, rgba: 0xffffffff }] });
    expect(uploads).toBe(1);
    panel.end();

    const sd = new SceneDrawing(shown, new THREE.Texture());
    const scene = {
      pieces: [{ kind: 'mesh' as const, xyz: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]), triangles: new Uint32Array([0, 1, 2]), rgba: 0xff0000ff }],
    };
    sd.show(scene);
    const firstChild = sd.object.children[0];
    sd.show({
      pieces: [{ kind: 'mesh', xyz: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]), triangles: new Uint32Array([0, 1, 2]), rgba: 0xff0000ff }],
    });
    expect(sd.object.children[0]).toBe(firstChild);
    sd.end();
  });

  it('calls taggedParts only once across multiple follow() calls', async () => {
    const shipGroup = new THREE.Group();
    const { start, ports } = fakeStart();
    const statusMod = makeMod('status', [{ kind: 'status', hologram: false }]);
    const faces = [makeFace(1, 'status', [0, 5, 0])];
    let taggedPartsCalls = 0;
    const displays = new ModDisplays({
      design: { name: 'Cache' } as api.Design,
      ship: shipGroup,
      mods: async () => ({ mods: [statusMod], left: [] }),
      tagged: (_d, kinds) => (kinds.length === 0 ? faces.map((f) => ({ ...f, refused: 'kind' as const })) : faces),
      taggedParts: () => {
        taggedPartsCalls++;
        return [{ part: 1, partType: 1, isRoom: false, min: [0, 0, 0], max: [1, 1, 1], group: '#osd1-status' }];
      },
      note: () => undefined,
      name: (p) => `Part ${p}`,
      start,
    });
    displays.begin();
    await flush();
    displays.draw(makeCamera(0, 0, 0), 720, 0);
    displays.follow(makeShip(true), 100);
    displays.follow(makeShip(true), 200);
    displays.follow(makeShip(true), 300);
    expect(taggedPartsCalls).toBe(1);
    expect(ports[0]!.fed.length).toBe(3);
    displays.end();
  });
});

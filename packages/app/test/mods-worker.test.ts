// SPDX-License-Identifier: MIT
// A mod at work (worker/mod-runner.ts), and what the page does with one that doesn't answer (renderer/preview/mod-link.ts).
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { PreviewModShip, TaggedFace } from '@drydock-soh/core-rs';
import { LAYOUT, putShipState, putText, textAt } from '../src/shared/mods/layout';
import { ANSWER_MS, MOST_MEMORY, MOST_POINTS, MOST_STEPS } from '../src/shared/mods/limits';
import type { ModManifest, ModPack, ShownDisplay } from '../src/shared/mods/protocol';
import { startMod } from '../src/renderer/preview/mod-link';
import { arraysOf, ModRunner, scrubUnnamedSystem, troubleWith } from '../src/worker/mod-runner';

const here = fileURLToPath(new URL('.', import.meta.url));
const casesDir = join(here, 'mods-cases');

function baseManifest(over: Partial<ModManifest> = {}): ModManifest {
  return {
    id: 'test-mod',
    name: 'Test Mod',
    description: 'A test mod.',
    version: '1.0.0',
    api: [1, 0],
    displays: [{ kind: 'status', hologram: false }, { kind: 'sensmap', hologram: true }],
    uses: ['ship', 'shape', 'contacts', 'events', 'panels', 'holograms'],
    native: 'test.dll',
    preview: 'test.wasm',
    options: [{ id: 'mode', name: 'Mode', default: 'a', choices: [{ value: 'a', name: 'A' }, { value: 'b', name: 'B' }] }],
    mixins: [],
    files: { 'test.wasm': '0'.repeat(64) },
    ...over,
  };
}

function makeDisplay(id = 1, kind = 'status', hologram = false): ShownDisplay {
  const face: TaggedFace = {
    part: id,
    version: 1,
    pack: null,
    kind,
    look: 0,
    high: false,
    scale100: 100,
    up: false,
    toShip: new Float64Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]),
    widthFt: 8,
    heightFt: 4,
    level: hologram,
    refused: null,
  };
  return { id, face, hologram, pxW: 1024, pxH: 512 };
}

function makeShip(over: Partial<PreviewModShip> = {}): PreviewModShip {
  return {
    has: 2047,
    alert: 0,
    on: 15,
    fitted: 143,
    structure: 1,
    worstSystem: 1,
    fuel: 0.75,
    capacitor: 1,
    shields: [1, 1, 1, 1, 1, 1],
    sensorRangeFt: 500_000,
    speedFps: 100,
    name: 'Meridian',
    design: 'Meridian class',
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
    systems: [{ kind: 3, part: 0, left: 1, at: [0, -10, 0] }],
    stations: [{ part: 1, kind: 1, who: 3, at: [0, 10, 2] }],
    contacts: [{ id: 1, kind: 1, stance: 4, flags: 0, at: [100, 200, 0], name: 'Target', line: 'Tern class' }],
    source: 1,
    aboard: true,
    ...over,
  };
}

// Tiny WebAssembly binary encoder for building minimal test modules without external tools.
const uleb = (n: number): number[] => {
  const out: number[] = [];
  let v = n >>> 0;
  do {
    let b = v & 0x7f;
    v >>>= 7;
    if (v !== 0) b |= 0x80;
    out.push(b);
  } while (v !== 0);
  return out;
};
const sleb = (n: number): number[] => {
  const out: number[] = [];
  let v = n | 0;
  while (true) {
    const b = v & 0x7f;
    v >>= 7;
    if ((v === 0 && (b & 0x40) === 0) || (v === -1 && (b & 0x40) !== 0)) {
      out.push(b);
      return out;
    }
    out.push(b | 0x80);
  }
};
const str = (s: string): number[] => {
  const b = [...new TextEncoder().encode(s)];
  return [...uleb(b.length), ...b];
};
const sec = (id: number, body: number[]): number[] => [id, ...uleb(body.length), ...body];
const vec = (items: number[][]): number[] => [...uleb(items.length), ...items.flat()];

function buildWasm(opts: {
  initialPages?: number;
  extraImports?: { mod: string; name: string; kind: 'func' | 'mem' }[];
  dropExport?: string;
  startReturns?: number;
  importNames?: { name: string; params: number[]; results: number[] }[];
  startBody?: number[];
  eventBody?: number[];
  drawLocals?: number[];
  drawBody?: number[];
  includeShipDraw?: boolean;
  shipDrawBody?: number[];
  dataSegments?: { offset: number; bytes: number[] }[];
}): Uint8Array {
  const I32 = 0x7f;
  const F32 = 0x7d;
  const F64 = 0x7c;

  // Type indices
  const types: number[][] = [
    [0x60, 0, 0], // 0: () -> ()
    [0x60, 0, 1, I32], // 1: () -> i32
    [0x60, 1, I32, 1, I32], // 2: (i32) -> i32
    [0x60, 1, I32, 0], // 3: (i32) -> ()
    [0x60, 2, I32, I32, 0], // 4: (i32, i32) -> ()
    [0x60, 2, I32, F64, 0], // 5: (i32, f64) -> ()
  ];

  const importEntries: number[][] = [];
  for (const ei of opts.extraImports ?? []) {
    if (ei.kind === 'func') importEntries.push([...str(ei.mod), ...str(ei.name), 0x00, ...uleb(0)]);
    else importEntries.push([...str(ei.mod), ...str(ei.name), 0x02, 0x00, ...uleb(1)]);
  }
  const customImportIndices: number[] = [];
  for (const imp of opts.importNames ?? []) {
    const typeIdx = types.length;
    types.push([0x60, ...uleb(imp.params.length), ...imp.params, ...uleb(imp.results.length), ...imp.results]);
    customImportIndices.push(importEntries.length);
    importEntries.push([...str('osm'), ...str(imp.name), 0x00, ...uleb(typeIdx)]);
  }
  void customImportIndices;
  void F32;

  const funcDefs: { name: string; typeIdx: number; locals?: number[]; body: number[] }[] = [
    { name: '_initialize', typeIdx: 0, body: [0x0b] },
    { name: 'osm_mod_scratch', typeIdx: 2, body: [0x41, ...uleb(1024), 0x0b] },
    { name: 'osm_mod_start', typeIdx: 1, body: opts.startBody ?? [0x41, ...uleb(opts.startReturns ?? 1), 0x0b] },
    { name: 'osm_mod_stop', typeIdx: 0, body: [0x0b] },
    { name: 'osm_display_open', typeIdx: 4, body: [0x0b] },
    { name: 'osm_display_close', typeIdx: 3, body: [0x0b] },
    { name: 'osm_display_draw', typeIdx: 5, locals: opts.drawLocals, body: opts.drawBody ?? [0x0b] },
    { name: 'osm_event', typeIdx: 4, body: opts.eventBody ?? [0x0b] },
    ...(opts.includeShipDraw ? [{ name: 'osm_ship_draw', typeIdx: 5, body: opts.shipDrawBody ?? [0x0b] }] : []),
  ];

  const baseFuncIdx = importEntries.filter((_, i) => {
    const extra = opts.extraImports ?? [];
    if (i < extra.length) return extra[i]!.kind === 'func';
    return true;
  }).length;

  const exportEntries: number[][] = [[...str('memory'), 0x02, ...uleb(0)]];
  funcDefs.forEach((f, i) => {
    if (f.name === opts.dropExport) return;
    exportEntries.push([...str(f.name), 0x00, ...uleb(baseFuncIdx + i)]);
  });

  const parts: number[] = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  parts.push(...sec(1, vec(types)));
  if (importEntries.length > 0) parts.push(...sec(2, vec(importEntries)));
  parts.push(...sec(3, vec(funcDefs.map((f) => uleb(f.typeIdx)))));
  parts.push(...sec(5, vec([[0x00, ...uleb(opts.initialPages ?? 1)]])));
  parts.push(...sec(7, vec(exportEntries)));
  parts.push(
    ...sec(
      10,
      vec(
        funcDefs
          .map((f) => (f.locals && f.locals.length > 0 ? [...vec(f.locals.map((t) => [0x01, t])), ...f.body] : [0x00, ...f.body]))
          .map((b) => [...uleb(b.length), ...b]),
      ),
    ),
  );
  if (opts.dataSegments && opts.dataSegments.length > 0) {
    parts.push(
      ...sec(
        11,
        vec(
          opts.dataSegments.map((seg) => [
            0x00,
            0x41,
            ...sleb(seg.offset),
            0x0b,
            ...uleb(seg.bytes.length),
            ...seg.bytes,
          ]),
        ),
      ),
    );
  }
  return new Uint8Array(parts);
}

describe("the API's structs", () => {
  it('lie as in mods-cases/layout.json', () => {
    const expected = JSON.parse(readFileSync(join(casesDir, 'layout.json'), 'utf8')) as Record<string, unknown>;
    const { about: _about, ...structs } = expected;
    expect(LAYOUT).toEqual(structs);
  });

  it('take text cut between two letters, and a shorter struct of an older mod', () => {
    const buf = new ArrayBuffer(256);
    const view = new DataView(buf);
    // Multi-byte UTF-8: 'é' is 2 bytes (0xc3 0xa9), room=4 fits 'a' + 'é' + NUL.
    putText(view, 0, 4, 'aéx');
    expect(textAt(view, 0, 4)).toBe('aé');
    // room=3 cannot fit 'é' whole, so it cuts before 'é'.
    putText(view, 0, 3, 'aéx');
    expect(textAt(view, 0, 3)).toBe('a');

    // Shorter struct writes only fields that fit within `room`.
    view.setUint32(0, 12, true);
    const ship = makeShip({ alert: 2, on: 7, structure: 0.25 });
    putShipState(view, 0, 12, ship);
    expect(view.getUint32(4, true)).toBe(ship.has);
    expect(view.getUint32(8, true)).toBe(2);
    expect(view.getUint32(12, true)).toBe(0);
    expect(view.getFloat32(20, true)).toBe(0);
  });
});

describe('a mod in Preview', () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('that imports from another module than osm is refused before it starts', () => {
    const mod = new WebAssembly.Module(buildWasm({ extraImports: [{ mod: 'wasi_snapshot_preview1', name: 'fd_write', kind: 'func' }] }) as BufferSource);
    const trouble = troubleWith(mod, baseManifest());
    expect(trouble).toMatch(/disallowed import module/i);
    expect(() => new ModRunner(mod, baseManifest())).toThrow(/disallowed import module/i);

    const badKind = new WebAssembly.Module(buildWasm({ extraImports: [{ mod: 'osm', name: 'mem', kind: 'mem' }] }) as BufferSource);
    expect(troubleWith(badKind, baseManifest())).toMatch(/disallowed import kind/i);

    const missingExport = new WebAssembly.Module(buildWasm({ dropExport: 'osm_display_draw' }) as BufferSource);
    expect(troubleWith(missingExport, baseManifest())).toMatch(/missing exported function osm_display_draw/i);

    const clean = new WebAssembly.Module(buildWasm({}) as BufferSource);
    expect(troubleWith(clean, baseManifest({ api: [2, 0] }))).toMatch(/API 2\.0/);
  });

  it('that asks for more than 256 MB is refused', () => {
    const pagesOver = Math.floor(MOST_MEMORY / 65536) + 1;
    const bytes = buildWasm({ initialPages: pagesOver });
    const mod = new WebAssembly.Module(bytes as BufferSource);
    expect(() => new ModRunner(mod, baseManifest())).toThrow(/memory|limit/i);
  });

  it('that gives a place outside its memory loses that call, and goes on', () => {
    // osm_log(0x70000000) then return cleanly.
    const mod = new WebAssembly.Module(
      buildWasm({
        importNames: [{ name: 'osm_log', params: [0x7f], results: [] }],
        drawBody: [0x41, ...uleb(0x70000000), 0x10, 0x00, 0x0b],
      }) as BufferSource,
    );
    const runner = new ModRunner(mod, baseManifest());
    runner.open(makeDisplay());
    runner.feed(makeShip());
    const pics = runner.draw(100, [0, 0, 5]);
    expect(pics.log).toEqual([]);
  });

  it('gets nothing from a call that is not in its uses, with one line in the log', () => {
    // Calls osm_contacts_source(1) twice inside draw.
    const mod = new WebAssembly.Module(
      buildWasm({
        importNames: [{ name: 'osm_contacts_source', params: [0x7f], results: [0x7f] }],
        drawBody: [
          0x41, 0x01, 0x10, 0x00, 0x1a,
          0x41, 0x01, 0x10, 0x00, 0x1a,
          0x0b,
        ],
      }) as BufferSource,
    );
    const runner = new ModRunner(mod, baseManifest({ uses: ['ship', 'panels'] }));
    runner.open(makeDisplay());
    runner.feed(makeShip());
    const pics = runner.draw(100, [0, 0, 5]);
    expect(pics.log.length).toBe(1);
    expect(pics.log[0]).toMatch(/contacts/);

    // osm_scene_panel requires "panels" as well as "holograms".
    const scenePanelMod = new WebAssembly.Module(
      buildWasm({
        importNames: [
          { name: 'osm_scene_begin', params: [0x7f], results: [] },
          { name: 'osm_scene_panel', params: [0x7f, 0x7f, 0x7f], results: [] },
          { name: 'osm_scene_end', params: [], results: [] },
        ],
        drawBody: [
          0x41, 0x02, 0x10, 0x00,
          0x41, 0x00, 0x41, 0x00, 0x41, 0x00, 0x10, 0x01,
          0x10, 0x02,
          0x0b,
        ],
      }) as BufferSource,
    );
    const scenePanelRunner = new ModRunner(scenePanelMod, baseManifest({ uses: ['ship', 'holograms'] }));
    scenePanelRunner.open(makeDisplay(2, 'sensmap', true));
    scenePanelRunner.feed(makeShip());
    const spPics = scenePanelRunner.draw(100, [0, 0, 5]);
    expect(spPics.scenes[0]?.scene.pieces ?? []).toEqual([]);
    expect(spPics.log.length).toBe(1);
    expect(spPics.log[0]).toMatch(/panels/);
  });

  it('over 4,000 steps or 20,000 points loses the rest, with one line in the log', () => {
    // Panel with 4,001 rects using a loop in wasm.
    const panelMod = new WebAssembly.Module(
      buildWasm({
        importNames: [
          { name: 'osm_panel_begin', params: [0x7f, 0x7f], results: [] },
          { name: 'osm_panel_rect', params: [0x7d, 0x7d, 0x7d, 0x7d, 0x7d, 0x7f], results: [] },
          { name: 'osm_panel_end', params: [], results: [] },
        ],
        drawLocals: [0x7f],
        drawBody: [
          0x41, 0x01, 0x41, ...uleb(0xff), 0x10, 0x00,
          0x41, 0x00, 0x21, 0x02,
          0x03, 0x40,
          0x43, 0, 0, 0, 0, 0x43, 0, 0, 0, 0, 0x43, 0, 0, 0x80, 0x3f, 0x43, 0, 0, 0x80, 0x3f, 0x43, 0, 0, 0, 0, 0x41, ...uleb(0xff), 0x10, 0x01,
          0x20, 0x02, 0x41, 0x01, 0x6a, 0x22, 0x02, 0x41, ...uleb(MOST_STEPS + 1), 0x49, 0x0d, 0x00,
          0x0b,
          0x10, 0x02,
          0x0b,
        ],
      }) as BufferSource,
    );
    const panelRunner = new ModRunner(panelMod, baseManifest());
    panelRunner.open(makeDisplay(1, 'status', false));
    panelRunner.feed(makeShip());
    const panelPics = panelRunner.draw(100, [0, 0, 5]);
    expect(panelPics.panels.length).toBe(1);
    expect(panelPics.panels[0]!.steps.steps.length).toBe(MOST_STEPS);
    expect(panelPics.log.length).toBe(1);
    expect(panelPics.log[0]).toMatch(/4000|steps/);

    const ptsBody = [
      // osm_scene_begin(1)
      0x41, 0x01, 0x10, 0x00,
      // osm_scene_points(0, 20001, 2.0, 0xffffffff)
      0x41, 0x00, 0x41, ...uleb(MOST_POINTS + 1), 0x43, 0, 0, 0, 0x40, 0x41, 0x7f, 0x10, 0x01,
      // osm_scene_end()
      0x10, 0x02,
      0x0b,
    ];
    const ptsMod = new WebAssembly.Module(
      buildWasm({
        initialPages: 4,
        importNames: [
          { name: 'osm_scene_begin', params: [0x7f], results: [] },
          { name: 'osm_scene_points', params: [0x7f, 0x7f, 0x7d, 0x7f], results: [] },
          { name: 'osm_scene_end', params: [], results: [] },
        ],
        drawBody: ptsBody,
      }) as BufferSource,
    );
    const runner = new ModRunner(ptsMod, baseManifest());
    runner.open(makeDisplay(1, 'sensmap', true));
    runner.feed(makeShip());
    const pics = runner.draw(100, [0, 0, 5]);
    expect(pics.scenes.length).toBe(1);
    const piece = pics.scenes[0]!.scene.pieces[0]!;
    expect(piece.kind).toBe('points');
    if (piece.kind === 'points') {
      expect(piece.xyz.length).toBe(MOST_POINTS * 3);
    }
    expect(pics.log.length).toBe(1);
    expect(pics.log[0]).toMatch(/20000|points/);
  });

  it('gets the hull in pieces, and 0 before it is there', () => {
    const mod = new WebAssembly.Module(
      buildWasm({
        importNames: [
          { name: 'osm_ship_triangles', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_panel_begin', params: [0x7f, 0x7f], results: [] },
          { name: 'osm_panel_end', params: [], results: [] },
        ],
        // Call osm_ship_triangles(1, 0, 2048, 2) and pass the returned count as panel ground.
        drawBody: [
          0x41, 0x01,
          0x41, 0x01, 0x41, 0x00, 0x41, ...uleb(2048), 0x41, 0x02, 0x10, 0x00,
          0x10, 0x01,
          0x10, 0x02,
          0x0b,
        ],
      }) as BufferSource,
    );
    const runner = new ModRunner(mod, baseManifest());
    runner.open(makeDisplay());
    runner.feed(makeShip());
    expect(runner.draw(0, null).panels[0]?.steps.ground).toBe(0);

    const hull = JSON.parse(readFileSync(join(casesDir, 'hull.json'), 'utf8')) as { xyz: number[] };
    const f32 = new Float32Array(hull.xyz);
    runner.hull(f32);
    const p = runner.draw(100, null);
    expect(p.panels[0]?.steps.ground).toBe(Math.floor(f32.length / 9));
    expect(arraysOf(p)).toEqual([]);
  });

  it('that loops forever is ended after 2 s while another goes on', async () => {
    vi.useFakeTimers();
    const workers: { terminated: boolean; id: string; listener?: (e: MessageEvent) => void }[] = [];
    vi.stubGlobal(
      'Worker',
      class FakeWorker {
        terminated = false;
        private listener?: (e: MessageEvent) => void;
        private id = '';
        private entry!: { terminated: boolean; id: string; listener?: (e: MessageEvent) => void };
        constructor() {
          const entry: { terminated: boolean; id: string; listener?: (e: MessageEvent) => void } = {
            terminated: false,
            id: '',
          };
          workers.push(entry);
          this.entry = entry;
        }
        addEventListener(type: string, fn: (e: MessageEvent) => void) {
          if (type === 'message') {
            this.listener = fn;
            this.entry.listener = fn;
          }
        }
        postMessage(m: { type: string; manifest?: { id: string } }) {
          if (m.type === 'start') {
            this.id = m.manifest?.id ?? '';
            this.entry.id = this.id;
            this.listener?.({ data: { type: 'started' } } as MessageEvent);
          }
          // Intentionally never answers 'draw' for hung-mod, simulating an infinite loop.
          if (m.type === 'draw' && this.id === 'good-mod') {
            this.listener?.({ data: { type: 'pictures', pictures: { panels: [], scenes: [], paces: [], log: [] } } } as MessageEvent);
          }
        }
        terminate() {
          this.terminated = true;
          this.entry.terminated = true;
        }
      },
    );

    const bytes = buildWasm({});
    const packA: ModPack = { manifest: baseManifest({ id: 'hung-mod' }), signed: false, bytes };
    const packB: ModPack = { manifest: baseManifest({ id: 'good-mod' }), signed: false, bytes };
    const stoppedA: string[] = [];
    const stoppedB: string[] = [];
    let picsB = 0;

    const portA = startMod(packA, {}, { pictures: () => undefined, stopped: (why) => stoppedA.push(why) });
    const portB = startMod(packB, {}, { pictures: () => { picsB++; }, stopped: (why) => stoppedB.push(why) });

    // Let WebAssembly.compile resolve and start both workers.
    await vi.waitFor(() => expect(workers.filter((w) => w.id !== '').length).toBe(2));
    portA.draw(0, null);
    portB.draw(0, null);
    expect(picsB).toBe(1);
    expect(stoppedA).toEqual([]);

    vi.advanceTimersByTime(ANSWER_MS);
    expect(stoppedA.length).toBe(1);
    expect(workers.find((w) => w.id === 'hung-mod')?.terminated).toBe(true);
    expect(stoppedB).toEqual([]);
    expect(workers.find((w) => w.id === 'good-mod')?.terminated).toBe(false);

    portA.end();
    portB.end();
  });

  it('enforces API 1.1 capability gating against manifest.uses', () => {
    const mod = new WebAssembly.Module(
      buildWasm({
        importNames: [
          { name: 'osm_light_clear', params: [0x7f, 0x7f], results: [] },
          { name: 'osm_audio_mute_stock_alert', params: [0x7f, 0x7f], results: [] },
          { name: 'osm_pack_list', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
        ],
        drawBody: [
          0x41, 0x01, 0x41, 0x00, 0x10, 0x00,
          0x41, 0x01, 0x41, 0x01, 0x10, 0x01,
          0x41, 0x00, 0x41, 0x00, 0x41, 0x00, 0x41, 0x00, 0x10, 0x02, 0x1a,
          0x0b,
        ],
      }) as BufferSource,
    );
    const runner = new ModRunner(mod, baseManifest({ api: [1, 1], uses: ['ship', 'panels'] }));
    runner.open(makeDisplay());
    runner.feed(makeShip());
    const pics = runner.draw(100, null);
    expect(pics.effects).toBeUndefined();
    expect(pics.log.some((l) => l.includes('lights'))).toBe(true);
    expect(pics.log.some((l) => l.includes('audio'))).toBe(true);
    expect(pics.log.some((l) => l.includes('packs'))).toBe(true);
  });

  it('runs optional osm_ship_draw with zero #osd1- displays and emits effects + reads assetPacks', () => {
    const mod = new WebAssembly.Module(
      buildWasm({
        includeShipDraw: true,
        importNames: [
          { name: 'osm_room_light_scale', params: [0x7f, 0x7f, 0x7d, 0x7d, 0x7d], results: [] },
          { name: 'osm_pack_list', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_ship_pace', params: [0x7f, 0x7f], results: [] },
        ],
        shipDrawBody: [
          // osm_room_light_scale(1, 0, 0.5, 0.5, 0.5)
          0x41, 0x01, 0x41, 0x00,
          0x43, 0x00, 0x00, 0x00, 0x3f,
          0x43, 0x00, 0x00, 0x00, 0x3f,
          0x43, 0x00, 0x00, 0x00, 0x3f,
          0x10, 0x00,
          // osm_ship_pace(1, 20)
          0x41, 0x01, 0x41, 0x14, 0x10, 0x02,
          0x0b,
        ],
      }) as BufferSource,
    );
    const runner = new ModRunner(
      mod,
      baseManifest({ api: [1, 1], uses: ['ship', 'effects', 'lights', 'packs'] }),
      {},
      [{ id: 'basevoice', packType: 'voice', files: { 'voice.json': new Uint8Array([123, 125]) } }],
    );
    expect(runner.hasShipDraw).toBe(true);
    runner.feed(makeShip());

    const pics = runner.draw(100, null);
    expect(pics.effects?.roomLightScales).toEqual([{ roomName: '', rgb: [0.5, 0.5, 0.5] }]);
    expect(pics.effects?.shipPace).toBe(20);

    // At 20 Hz (50 ms interval): 120 ms does not trigger, 155 ms does.
    expect(runner.draw(120, null).effects).toBeUndefined();
    expect(runner.draw(155, null).effects?.roomLightScales?.length).toBe(1);

    // Explicit shipDraw = false skips callback (cloaked ship outside view).
    expect(runner.draw(300, null, false).effects).toBeUndefined();
  });

  it('preserves audio, log, and particle commands queued in osm_mod_start and osm_event until draw flushes them', () => {
    const fileBytes = [...new TextEncoder().encode('beep.wav'), 0];
    const logBytes = [...new TextEncoder().encode('started'), 0];
    // One valid OsmParticle (56 bytes): at=(1,2,3), vel=(0,0,0), sizeStart=1, sizeEnd=2, rgbaStart/End, lifetime=1.5, drag=0, gravity=0, style=0.
    const particleBuf = new ArrayBuffer(LAYOUT.OsmParticle.bytes);
    const pv = new DataView(particleBuf);
    pv.setFloat32(0, 1, true);
    pv.setFloat32(4, 2, true);
    pv.setFloat32(8, 3, true);
    pv.setFloat32(24, 1, true);
    pv.setFloat32(28, 2, true);
    pv.setUint32(32, 0xff0000ff, true);
    pv.setUint32(36, 0xff000000, true);
    pv.setFloat32(40, 1.5, true);

    const mod = new WebAssembly.Module(
      buildWasm({
        importNames: [
          { name: 'osm_sound_load', params: [0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_log', params: [0x7f], results: [] },
          { name: 'osm_sound_play', params: [0x7f, 0x7f, 0x7f, 0x7d, 0x7d, 0x7f], results: [0x7f] },
          { name: 'osm_particles_emit', params: [0x7f, 0x7f, 0x7f], results: [] },
        ],
        dataSegments: [
          { offset: 16, bytes: fileBytes },
          { offset: 64, bytes: logBytes },
          { offset: 128, bytes: [...new Uint8Array(particleBuf)] },
        ],
        startBody: [
          // osm_sound_load(0, 16, 0); drop
          0x41, 0x00, 0x41, ...sleb(16), 0x41, 0x00, 0x10, 0x00, 0x1a,
          // osm_log(64)
          0x41, ...sleb(64), 0x10, 0x01,
          // return 1
          0x41, 0x01, 0x0b,
        ],
        eventBody: [
          // osm_sound_play(1, ship=local0, at=0, gain=0.8, pitch=1.0, loop=0); drop
          0x41, 0x01, 0x20, 0x00, 0x41, 0x00,
          0x43, 0xcd, 0xcc, 0x4c, 0x3f,
          0x43, 0x00, 0x00, 0x80, 0x3f,
          0x41, 0x00, 0x10, 0x02, 0x1a,
          // osm_particles_emit(ship=local0, listPtr=128, count=1)
          0x20, 0x00, 0x41, ...sleb(128), 0x41, 0x01, 0x10, 0x03,
          0x0b,
        ],
      }) as BufferSource,
    );

    const wav = new Uint8Array([0x52, 0x49, 0x46, 0x46, 0x00, 0x00, 0x00, 0x00]);
    const runner = new ModRunner(
      mod,
      baseManifest({ api: [1, 1], uses: ['ship', 'events', 'audio', 'effects'] }),
      {},
      [],
      { 'beep.wav': wav },
    );

    // Feed initial ship, then trigger alert event (Green -> Red).
    runner.feed(makeShip({ alert: 0 }));
    runner.feed(makeShip({ alert: 2 }));

    const first = runner.draw(100, null);
    expect(first.log).toEqual(['started']);
    expect(first.effects?.audio?.map((a) => a.op)).toEqual(['load', 'play']);
    const loadCmd = first.effects?.audio?.[0];
    expect(loadCmd?.op === 'load' && loadCmd.file).toBe('beep.wav');
    expect(loadCmd?.op === 'load' && loadCmd.bytes.byteLength).toBe(wav.byteLength);
    expect(first.effects?.particles?.length).toBe(1);
    expect(first.effects?.particles?.[0]?.at).toEqual([1, 2, 3]);

    // Subsequent draw does not replay already flushed start/event outputs.
    const second = runner.draw(200, null);
    expect(second.log).toEqual([]);
    expect(second.effects).toBeUndefined();
  });

  it('gates all API 1.2 capability-protected imports and reports osm_ship_aboard without a gate', () => {
    const optBytes = [...new TextEncoder().encode('music_dir'), 0];
    const fileBytes = [...new TextEncoder().encode('a.ogg'), 0];
    const mod = new WebAssembly.Module(
      buildWasm({
        importNames: [
          { name: 'osm_rooms', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_repair_needs', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_shots', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_weapons', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_map_version', params: [], results: [0x7f] },
          { name: 'osm_files', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_music_play', params: [0x7f, 0x7f, 0x7d, 0x7d, 0x7f], results: [0x7f] },
          { name: 'osm_music_stop', params: [0x7d], results: [] },
          { name: 'osm_panel_view', params: [0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_sound_playing', params: [0x7f], results: [0x7f] },
          { name: 'osm_ship_aboard', params: [0x7f], results: [0x7f] },
          { name: 'osm_panel_begin', params: [0x7f, 0x7f], results: [] },
          { name: 'osm_panel_end', params: [], results: [] },
        ],
        dataSegments: [
          { offset: 16, bytes: optBytes },
          { offset: 32, bytes: fileBytes },
        ],
        drawBody: [
          0x41, 0x01, 0x41, 0x00, 0x41, 0x44, 0x41, 0x00, 0x10, 0x00, 0x1a, // osm_rooms
          0x41, 0x01, 0x41, 0x00, 0x41, 0x44, 0x41, 0x00, 0x10, 0x01, 0x1a, // osm_repair_needs
          0x41, 0x01, 0x41, 0x00, 0x41, 0x24, 0x41, 0x00, 0x10, 0x02, 0x1a, // osm_shots
          0x41, 0x01, 0x41, 0x00, 0x41, 0x1c, 0x41, 0x00, 0x10, 0x03, 0x1a, // osm_weapons
          0x10, 0x04, 0x1a, // osm_map_version
          0x41, 0x10, 0x41, 0x00, 0x41, 0x40, 0x41, 0x00, 0x10, 0x05, 0x1a, // osm_files
          0x41, 0x10, 0x41, 0x20, 0x43, 0, 0, 0x80, 0x3f, 0x43, 0, 0, 0, 0, 0x41, 0x01, 0x10, 0x06, 0x1a, // osm_music_play
          0x43, 0, 0, 0, 0, 0x10, 0x07, // osm_music_stop
          0x41, 0x01, 0x41, ...uleb(128), 0x10, 0x08, 0x1a, // osm_panel_view
          0x41, 0x01, 0x10, 0x09, 0x1a, // osm_sound_playing
          // panel ground = osm_ship_aboard(1)
          0x41, 0x01, 0x41, 0x01, 0x10, 0x0a, 0x10, 0x0b, 0x10, 0x0c,
          0x0b,
        ],
      }) as BufferSource,
    );

    const runner = new ModRunner(
      mod,
      baseManifest({
        api: [1, 2],
        uses: ['panels'],
        options: [{ id: 'music_dir', name: 'Music Folder', type: 'folder' }],
      }),
    );
    runner.open(makeDisplay());
    runner.feed(makeShip({ aboard: true }));
    const pics = runner.draw(100, null);
    expect(pics.panels[0]?.steps.ground).toBe(1);
    expect(runner.drainMusic()).toEqual([]);
    expect(pics.log.some((l) => l.includes('ship'))).toBe(true);
    expect(pics.log.some((l) => l.includes('combat'))).toBe(true);
    expect(pics.log.some((l) => l.includes('starmap'))).toBe(true);
    expect(pics.log.some((l) => l.includes('files'))).toBe(true);
    expect(pics.log.some((l) => l.includes('music'))).toBe(true);
    expect(pics.log.some((l) => l.includes('view'))).toBe(true);
    expect(pics.log.some((l) => l.includes('audio'))).toBe(true);

    // Not aboard -> osm_ship_aboard(1) == 0.
    runner.feed(makeShip({ aboard: false }));
    expect(runner.draw(300, null).panels[0]?.steps.ground).toBe(0);
  });

  it('implements osm_rooms, osm_repair_needs, osm_shots (anti-cheat masking), osm_weapons (aboard+seated), and osm_where', () => {
    const mod = new WebAssembly.Module(
      buildWasm({
        initialPages: 2,
        importNames: [
          { name: 'osm_rooms', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_repair_needs', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_shots', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_weapons', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_where', params: [0x7f], results: [0x7f] },
          { name: 'osm_panel_begin', params: [0x7f, 0x7f], results: [] },
          { name: 'osm_panel_rect', params: [0x7d, 0x7d, 0x7d, 0x7d, 0x7d, 0x7f], results: [] },
          { name: 'osm_panel_end', params: [], results: [] },
        ],
        drawBody: [
          // rooms -> 2048, stride=68, most=2
          0x41, 0x01, 0x41, ...sleb(2048), 0x41, ...sleb(LAYOUT.OsmRoom.bytes), 0x41, 0x02, 0x10, 0x00, 0x1a,
          // repair_needs -> 2304, stride=64 (truncated stride omits count!), most=1
          0x41, 0x01, 0x41, ...sleb(2304), 0x41, ...sleb(64), 0x41, 0x01, 0x10, 0x01, 0x1a,
          // shots -> 2560, stride=36, most=4
          0x41, 0x01, 0x41, ...sleb(2560), 0x41, ...sleb(LAYOUT.OsmShot.bytes), 0x41, 0x04, 0x10, 0x02, 0x1a,
          // weapons -> 2816, stride=28, most=2; save count in panel ground
          0x41, 0x01, 0x41, 0x01, 0x41, ...sleb(2816), 0x41, ...sleb(LAYOUT.OsmWeapon.bytes), 0x41, 0x02, 0x10, 0x03,
          0x10, 0x05,
          0x10, 0x07,
          // where -> 3072 (pre-seeded with size=20)
          0x41, ...sleb(3072), 0x10, 0x04, 0x1a,
          0x0b,
        ],
      }) as BufferSource,
    );

    const runner = new ModRunner(mod, baseManifest({ api: [1, 2], uses: ['ship', 'combat', 'panels'] }));
    const mem = (runner as unknown as { exports: { memory: WebAssembly.Memory } }).exports.memory;
    const view = new DataView(mem.buffer);
    view.setUint32(3072, LAYOUT.OsmWhere.bytes, true);
    // Sentinel after truncated OsmNeed stride=64 to confirm no overrun.
    view.setUint32(2304 + 64, 0xdeadbeef, true);

    runner.setPreviewData({
      rooms: [
        { name: 'Bridge', air: 1 },
        { name: 'Cargo', air: 0.4 },
      ],
      repairNeeds: [{ name: 'Hull Plating', count: 7 }],
      shots: [
        // Own bay shot -> not masked.
        { id: 1, by: 1, from: [1, 2, 3], to: [10, 20, 30], age: 0.1 },
        // Incoming from hiding contact (flags & 1) -> masked.
        { id: 2, by: 3, attackerId: 99, from: [500, 600, 700], to: [4, 5, 6], age: 0.2 },
        // Incoming from visible contact -> preserved.
        { id: 3, by: 3, attackerId: 42, from: [80, 90, 100], to: [7, 8, 9], age: 0.3 },
        // Incoming with absent attacker -> masked.
        { id: 4, by: 3, from: [999, 999, 999], to: [11, 12, 13], age: 0.4 },
      ],
      weapons: [{ part: 12, kind: 1, number: 0, state: 1, at: [2, 3, 4] }],
      where: { at: 2, aboard: 1, breathable: true, night: true },
    });

    runner.open(makeDisplay());
    runner.feed(
      makeShip({
        aboard: true,
        stations: [{ part: 1, kind: 1, who: 3, at: [0, 0, 0] }],
        contacts: [
          { id: 42, kind: 1, stance: 4, flags: 0, at: [80, 90, 100], name: 'Raider', line: '' },
          { id: 99, kind: 1, stance: 4, flags: 1, at: [500, 600, 700], name: 'Unidentified', line: '' },
        ],
      }),
    );
    const pics = runner.draw(100, null);
    expect(pics.panels[0]?.steps.ground).toBe(1); // weapons returned 1 when aboard+seated

    expect(textAt(view, 2048, 64)).toBe('Bridge');
    expect(view.getFloat32(2048 + 64, true)).toBeCloseTo(1);
    expect(textAt(view, 2048 + 68, 64)).toBe('Cargo');
    expect(view.getFloat32(2048 + 68 + 64, true)).toBeCloseTo(0.4);

    // Truncated stride=64 preserved sentinel byte.
    expect(textAt(view, 2304, 64)).toBe('Hull Plating');
    expect(view.getUint32(2304 + 64, true)).toBe(0xdeadbeef);

    const shotAt = (i: number) => 2560 + i * LAYOUT.OsmShot.bytes;
    // Shot 0 (own bay): preserved
    expect([view.getFloat32(shotAt(0) + 8, true), view.getFloat32(shotAt(0) + 12, true), view.getFloat32(shotAt(0) + 16, true)]).toEqual([1, 2, 3]);
    // Shot 1 (hiding attacker): masked to to[]
    expect([view.getFloat32(shotAt(1) + 8, true), view.getFloat32(shotAt(1) + 12, true), view.getFloat32(shotAt(1) + 16, true)]).toEqual([4, 5, 6]);
    // Shot 2 (visible attacker): preserved
    expect([view.getFloat32(shotAt(2) + 8, true), view.getFloat32(shotAt(2) + 12, true), view.getFloat32(shotAt(2) + 16, true)]).toEqual([80, 90, 100]);
    // Shot 3 (absent attacker): masked to to[]
    expect([view.getFloat32(shotAt(3) + 8, true), view.getFloat32(shotAt(3) + 12, true), view.getFloat32(shotAt(3) + 16, true)]).toEqual([11, 12, 13]);

    // Weapon struct written.
    expect(view.getUint32(2816, true)).toBe(12);
    expect(view.getUint32(2816 + 12, true)).toBe(1);

    // Where struct written.
    expect(view.getUint32(3072, true)).toBe(LAYOUT.OsmWhere.bytes);
    expect(view.getUint32(3072 + 4, true)).toBe(2);
    expect(view.getUint32(3072 + 8, true)).toBe(1);
    expect(view.getUint32(3072 + 12, true)).toBe(1);
    expect(view.getUint32(3072 + 16, true)).toBe(1);

    // Unseated -> osm_weapons returns 0.
    runner.feed(makeShip({ aboard: true, stations: [{ part: 1, kind: 1, who: 0, at: [0, 0, 0] }] }));
    expect(runner.draw(300, null).panels[0]?.steps.ground).toBe(0);
    // Not aboard -> osm_weapons returns 0.
    runner.feed(makeShip({ aboard: false, stations: [{ part: 1, kind: 1, who: 3, at: [0, 0, 0] }] }));
    expect(runner.draw(500, null).panels[0]?.steps.ground).toBe(0);
  });

  it('supports osm_map_* privacy scrubbing, osm_files/osm_file_read, osm_option folder redaction, osm_music_*, osm_panel_view, and osm_sound_playing', () => {
    const enc = (s: string) => [...new TextEncoder().encode(s), 0];
    const mod = new WebAssembly.Module(
      buildWasm({
        initialPages: 2,
        importNames: [
          { name: 'osm_map_version', params: [], results: [0x7f] },
          { name: 'osm_map_stars', params: [0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_map_lanes', params: [0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_map_route', params: [0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_map_here', params: [0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_map_galaxy', params: [0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_option', params: [0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_files', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_file_read', params: [0x7f, 0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_music_play', params: [0x7f, 0x7f, 0x7d, 0x7d, 0x7f], results: [0x7f] },
          { name: 'osm_music_stop', params: [0x7d], results: [] },
          { name: 'osm_panel_view', params: [0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_sound_playing', params: [0x7f], results: [0x7f] },
        ],
        dataSegments: [
          { offset: 16, bytes: enc('media') },
          { offset: 32, bytes: enc('sub/theme.ogg') },
          { offset: 64, bytes: enc('../secret.ogg') },
          { offset: 96, bytes: enc('empty_dir') },
        ],
        drawBody: [
          // map_version -> u32[2000]
          0x41, ...sleb(2000), 0x10, 0x00, 0x36, 0x02, 0x00,
          // map_stars -> 2048, stride=84, most=2
          0x41, ...sleb(2048), 0x41, ...sleb(LAYOUT.OsmMapStar.bytes), 0x41, 0x02, 0x10, 0x01, 0x1a,
          // map_lanes -> 2304, stride=12, most=2
          0x41, ...sleb(2304), 0x41, ...sleb(LAYOUT.OsmMapLane.bytes), 0x41, 0x02, 0x10, 0x02, 0x1a,
          // map_route -> 2400, most=4
          0x41, 0x01, 0x41, ...sleb(2400), 0x41, 0x04, 0x10, 0x03, 0x1a,
          // map_here -> at=2432, sel=2448
          0x41, 0x01, 0x41, ...sleb(2432), 0x41, ...sleb(2448), 0x10, 0x04, 0x1a,
          // map_galaxy -> w=2460, h=2464, r=2468, c=2472, rgba=2476, max=4
          0x41, ...sleb(2460), 0x41, ...sleb(2464), 0x41, ...sleb(2468), 0x41, ...sleb(2472), 0x41, ...sleb(2476), 0x41, 0x04, 0x10, 0x05, 0x1a,
          // osm_option("media", 2500, 64) -> u32[2492]
          0x41, ...sleb(2492), 0x41, 0x10, 0x41, ...sleb(2500), 0x41, ...sleb(64), 0x10, 0x06, 0x36, 0x02, 0x00,
          // osm_option("empty_dir", 2564, 64) -> u32[2496]
          0x41, ...sleb(2496), 0x41, ...sleb(96), 0x41, ...sleb(2564), 0x41, ...sleb(64), 0x10, 0x06, 0x36, 0x02, 0x00,
          // osm_files("media", 2640, 64, 4) -> u32[2632]
          0x41, ...sleb(2632), 0x41, 0x10, 0x41, ...sleb(2640), 0x41, ...sleb(64), 0x41, 0x04, 0x10, 0x07, 0x36, 0x02, 0x00,
          // osm_file_read("media", "sub/theme.ogg", 2, 2900, 16) -> u32[2636]
          0x41, ...sleb(2636), 0x41, 0x10, 0x41, 0x20, 0x41, 0x02, 0x41, ...sleb(2900), 0x41, 0x10, 0x10, 0x08, 0x36, 0x02, 0x00,
          // osm_file_read("media", "../secret.ogg", 0, 2920, 16) -> u32[2940]
          0x41, ...sleb(2940), 0x41, 0x10, 0x41, ...sleb(64), 0x41, 0x00, 0x41, ...sleb(2920), 0x41, 0x10, 0x10, 0x08, 0x36, 0x02, 0x00,
          // osm_music_play("media", "sub/theme.ogg", 0.5, 1.0, 1)
          0x41, 0x10, 0x41, 0x20, 0x43, 0, 0, 0, 0x3f, 0x43, 0, 0, 0x80, 0x3f, 0x41, 0x01, 0x10, 0x09, 0x1a,
          // osm_music_play("media", "../secret.ogg", 0.5, 1.0, 1) -> rejected
          0x41, 0x10, 0x41, ...sleb(64), 0x43, 0, 0, 0, 0x3f, 0x43, 0, 0, 0x80, 0x3f, 0x41, 0x01, 0x10, 0x09, 0x1a,
          // osm_music_stop(0.5)
          0x43, 0, 0, 0, 0x3f, 0x10, 0x0a,
          // osm_panel_view(1, 256) -> u32[2944]
          0x41, ...sleb(2944), 0x41, 0x01, 0x41, ...sleb(256), 0x10, 0x0b, 0x36, 0x02, 0x00,
          // osm_sound_playing(7) -> u32[2948]
          0x41, ...sleb(2948), 0x41, 0x07, 0x10, 0x0c, 0x36, 0x02, 0x00,
          // osm_sound_playing(99) -> u32[2952]
          0x41, ...sleb(2952), 0x41, ...sleb(99), 0x10, 0x0c, 0x36, 0x02, 0x00,
          0x0b,
        ],
      }) as BufferSource,
    );

    const runner = new ModRunner(
      mod,
      baseManifest({
        api: [1, 2],
        uses: ['starmap', 'files', 'music', 'view', 'audio'],
        options: [
          { id: 'media', name: 'Media', type: 'folder' },
          { id: 'empty_dir', name: 'Empty', type: 'folder' },
        ],
      }),
      { media: 'C:\\secret\\path\\should-never-leak' },
      [],
      {},
      {
        media: {
          names: ['sub/theme.ogg', '../evil.ogg'],
          files: { 'sub/theme.ogg': new Uint8Array([0, 1, 2, 3, 4, 5]) },
          truncated: false,
        },
      },
      true, // hideUnnamedSystems
    );

    runner.setPreviewData({
      mapVersion: 42,
      mapStars: [
        { id: 1, flags: 1, at: [1, 2, 3], name: 'Sol' },
        { id: 2, flags: 0, at: [99, 88, 77], name: 'SYS-0099' },
      ],
      mapLanes: [{ from: 1, to: 2, explored: 0 }],
      mapRoute: [1, 2],
      mapHere: { at: [99, 88, 77], selectedStar: 2 },
      panelViewTargetId: (d, px) => (d === 1 && px === 256 ? 77 : 0),
    });
    runner.setPlayingVoices([7]);
    runner.open(makeDisplay());
    runner.feed(makeShip());
    runner.draw(100, null);

    const view = new DataView((runner as unknown as { exports: { memory: WebAssembly.Memory } }).exports.memory.buffer);
    expect(view.getUint32(2000, true)).toBe(42);
    // Named explored star kept.
    expect(textAt(view, 2048 + 20, 64)).toBe('Sol');
    expect(view.getFloat32(2048 + 8, true)).toBe(1);
    // Unnamed star scrubbed (name and coords).
    expect(textAt(view, 2048 + 84 + 20, 64)).toBe('');
    expect(view.getFloat32(2048 + 84 + 8, true)).toBe(0);
    expect(view.getFloat32(2048 + 84 + 12, true)).toBe(0);
    expect(view.getFloat32(2048 + 84 + 16, true)).toBe(0);
    // Lane & route written.
    expect(view.getUint32(2304, true)).toBe(1);
    expect(view.getUint32(2304 + 4, true)).toBe(2);
    expect(view.getUint32(2400, true)).toBe(1);
    expect(view.getUint32(2404, true)).toBe(2);
    // map_here coords scrubbed because selected star is unnamed.
    expect(view.getFloat32(2432, true)).toBe(0);
    expect(view.getUint32(2448, true)).toBe(2);
    // map_galaxy stub.
    expect(view.getUint32(2460, true)).toBe(1);
    expect(view.getUint32(2464, true)).toBe(1);
    // osm_option folder: staged returns 1/"1" (never OS path), un-staged returns 0/"".
    expect(view.getUint32(2492, true)).toBe(1);
    expect(textAt(view, 2500, 64)).toBe('1');
    expect(view.getUint32(2496, true)).toBe(0);
    expect(textAt(view, 2564, 64)).toBe('');
    // osm_files filtered traversal entry out.
    expect(view.getUint32(2632, true)).toBe(1);
    expect(textAt(view, 2640, 64)).toBe('sub/theme.ogg');
    // osm_file_read read offset 2 -> [2,3,4,5], rejected traversal.
    expect(view.getUint32(2636, true)).toBe(4);
    expect([...new Uint8Array(view.buffer, 2900, 4)]).toEqual([2, 3, 4, 5]);
    expect(view.getUint32(2940, true)).toBe(0);
    // Music commands queued (traversal rejected).
    expect(runner.drainMusic()).toEqual([
      { op: 'play', option: 'media', name: 'sub/theme.ogg', gain: 0.5, fadeS: 1, loop: true },
      { op: 'stop', fadeS: 0.5 },
    ]);
    // osm_panel_view stub returned supplied target id.
    expect(view.getUint32(2944, true)).toBe(77);
    // osm_sound_playing reflected active voice snapshot.
    expect(view.getUint32(2948, true)).toBe(1);
    expect(view.getUint32(2952, true)).toBe(0);
  });

  it('scrubs unnamed system codes and coordinates across osm_map_stars, osm_ship_state, and star/planet osm_contacts', () => {
    expect(scrubUnnamedSystem("A12'B3'C45'd")).toBe('');
    expect(scrubUnnamedSystem("  A12'B3'C45'd  ")).toBe('');
    expect(scrubUnnamedSystem("Sector A12'B3'C45'd orbit")).toBe('Sector UNNAMED orbit');
    expect(scrubUnnamedSystem('Target (12.3, -45.6, 78.9)')).toBe('Target (-, -, -)');
    expect(scrubUnnamedSystem('Sol')).toBe('Sol');

    const mod = new WebAssembly.Module(
      buildWasm({
        initialPages: 2,
        importNames: [
          { name: 'osm_map_stars', params: [0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_ship_state', params: [0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_contacts', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
        ],
        drawBody: [
          // osm_map_stars(2048, 84, 3)
          0x41, ...sleb(2048), 0x41, ...sleb(LAYOUT.OsmMapStar.bytes), 0x41, 0x03, 0x10, 0x00, 0x1a,
          // osm_ship_state(1, 2560)
          0x41, 0x01, 0x41, ...sleb(2560), 0x10, 0x01, 0x1a,
          // osm_contacts(1, 3200, 172, 3)
          0x41, 0x01, 0x41, ...sleb(3200), 0x41, ...sleb(LAYOUT.OsmContact.bytes), 0x41, 0x03, 0x10, 0x02, 0x1a,
          0x0b,
        ],
      }) as BufferSource,
    );

    const runner = new ModRunner(
      mod,
      baseManifest({ api: [1, 2], uses: ['ship', 'contacts', 'starmap'] }),
      {},
      [],
      {},
      {},
      true,
    );
    const mem = (runner as unknown as { exports: { memory: WebAssembly.Memory } }).exports.memory;
    const view = new DataView(mem.buffer);
    view.setUint32(2560, LAYOUT.OsmShipState.bytes, true);

    runner.setPreviewData({
      mapStars: [
        { id: 1, flags: 1, at: [1, 2, 3], name: "A12'B3'C45'd" },
        { id: 2, flags: 1, at: [4, 5, 6], name: "Outpost A12'B3'C45'd (12.3, -45.6, 78.9)" },
        { id: 3, flags: 1, at: [7, 8, 9], name: 'Sol' },
      ],
    });
    runner.open(makeDisplay());
    runner.feed({
      ...makeShip({
        ftlDest: "A12'B3'C45'd",
        contacts: [
          { id: 1, kind: 9, stance: 0, flags: 0, at: [10, 0, 0], name: "A12'B3'C45'd", line: '' }, // OSM_CONTACT_STAR
          { id: 2, kind: 8, stance: 0, flags: 0, at: [20, 0, 0], name: 'Planet (12.3, -45.6, 78.9)', line: '' }, // OSM_CONTACT_PLANET
          { id: 3, kind: 1, stance: 4, flags: 0, at: [30, 0, 0], name: "A12'B3'C45'd", line: '' }, // OSM_CONTACT_SHIP (not scrubbed)
        ],
      }),
      place: "Orbit A12'B3'C45'd (12.3, -45.6, 78.9)",
    } as PreviewModShip);

    runner.draw(100, null);

    // osm_map_stars
    expect(textAt(view, 2048 + 20, 64)).toBe('');
    expect(view.getFloat32(2048 + 8, true)).toBe(0);
    expect(textAt(view, 2048 + 84 + 20, 64)).toBe('Outpost UNNAMED (-, -, -)');
    expect(textAt(view, 2048 + 168 + 20, 64)).toBe('Sol');

    // osm_ship_state.ftl_dest and place
    expect(textAt(view, 2560 + LAYOUT.OsmShipState.ftl_dest[0], 64)).toBe('');
    expect(textAt(view, 2560 + LAYOUT.OsmShipState.place[0], 64)).toBe('Orbit UNNAMED (-, -, -)');

    // osm_contacts: star and planet scrubbed, ship left untouched
    expect(textAt(view, 3200 + 28, 64)).toBe('');
    expect(textAt(view, 3200 + 172 + 28, 64)).toBe('Planet (-, -, -)');
    expect(textAt(view, 3200 + 344 + 28, 64)).toBe("A12'B3'C45'd");
  });

  it('returns 0 from osm_rooms, osm_repair_needs, and osm_shots when not aboard, and clamps osm_panel_view px to [128, 1024]', () => {
    const mod = new WebAssembly.Module(
      buildWasm({
        importNames: [
          { name: 'osm_rooms', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_repair_needs', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_shots', params: [0x7f, 0x7f, 0x7f, 0x7f], results: [0x7f] },
          { name: 'osm_panel_view', params: [0x7f, 0x7f], results: [0x7f] },
        ],
        drawBody: [
          // u32[2000] = osm_rooms(1, 0, 68, 0)
          0x41, ...sleb(2000), 0x41, 0x01, 0x41, 0x00, 0x41, ...sleb(LAYOUT.OsmRoom.bytes), 0x41, 0x00, 0x10, 0x00, 0x36, 0x02, 0x00,
          // u32[2004] = osm_repair_needs(1, 0, 68, 0)
          0x41, ...sleb(2004), 0x41, 0x01, 0x41, 0x00, 0x41, ...sleb(LAYOUT.OsmNeed.bytes), 0x41, 0x00, 0x10, 0x01, 0x36, 0x02, 0x00,
          // u32[2008] = osm_shots(1, 0, 36, 0)
          0x41, ...sleb(2008), 0x41, 0x01, 0x41, 0x00, 0x41, ...sleb(LAYOUT.OsmShot.bytes), 0x41, 0x00, 0x10, 0x02, 0x36, 0x02, 0x00,
          // u32[2012] = osm_panel_view(1, 16) -> clamped to 128
          0x41, ...sleb(2012), 0x41, 0x01, 0x41, 0x10, 0x10, 0x03, 0x36, 0x02, 0x00,
          // u32[2016] = osm_panel_view(1, 4096) -> clamped to 1024
          0x41, ...sleb(2016), 0x41, 0x01, 0x41, ...sleb(4096), 0x10, 0x03, 0x36, 0x02, 0x00,
          0x0b,
        ],
      }) as BufferSource,
    );

    const seenPx: number[] = [];
    const runner = new ModRunner(mod, baseManifest({ api: [1, 2], uses: ['ship', 'combat', 'view'] }));
    runner.setPreviewData({
      rooms: [{ name: 'Bridge', air: 1 }],
      repairNeeds: [{ name: 'Plate', count: 2 }],
      shots: [{ id: 1, by: 1, from: [0, 0, 0], to: [1, 1, 1], age: 0.1 }],
      panelViewTargetId: (_d, px) => {
        seenPx.push(px);
        return px;
      },
    });
    runner.open(makeDisplay());
    runner.feed(makeShip({ aboard: false }));
    runner.draw(100, null);

    const view = new DataView((runner as unknown as { exports: { memory: WebAssembly.Memory } }).exports.memory.buffer);
    expect(view.getUint32(2000, true)).toBe(0);
    expect(view.getUint32(2004, true)).toBe(0);
    expect(view.getUint32(2008, true)).toBe(0);
    expect(view.getUint32(2012, true)).toBe(128);
    expect(view.getUint32(2016, true)).toBe(1024);
    expect(seenPx).toEqual([128, 1024]);

    // Sanity: returns counts when aboard === true.
    runner.feed(makeShip({ aboard: true }));
    runner.draw(300, null);
    expect(view.getUint32(2000, true)).toBe(1);
    expect(view.getUint32(2004, true)).toBe(1);
    expect(view.getUint32(2008, true)).toBe(1);
  });
});

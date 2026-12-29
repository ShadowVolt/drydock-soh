// SPDX-License-Identifier: MIT
// Declarative Display Pack Canvas 2D renderer (display-pack-renderer.ts),
// Display Pack resolution and hidden `#osm1-x-sys-*` markers (mod-displays.ts / mod-scene.ts),
// `osm_image_decode` PNG validation & caps, and `OsmTaggedPart.group[128]` UTF-8 truncation (mod-runner.ts).
import { crc32, deflateSync } from 'node:zlib';
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import type { DisplayKind, PreviewModShip, TaggedFace } from '@drydock-soh/core-rs';
import { LAYOUT } from '../src/shared/mods/layout';
import type { DisplayDef, DisplayPackDef, ModAssetPackData, ModManifest, ModPack, ModTaggedPartInfo } from '../src/shared/mods/protocol';
import {
  formatDisplayTelemetry,
  getDisplayProjection,
  parseDisplayPackJson,
  renderDisplayPackToCanvas,
  resolveDisplayPalette,
  type DisplayTelemetryState,
} from '../src/renderer/preview/display-pack-renderer';
import { ModDisplays } from '../src/renderer/preview/mod-displays';
import type { StartMod } from '../src/renderer/preview/mod-link';
import { hideSystemMarkerParts, isSystemMarkerGroup } from '../src/renderer/preview/mod-scene';
import { decodePngToRgba, ModRunner } from '../src/worker/mod-runner';

/* ---------------- Mock Canvas 2D context ---------------- */

interface RecordedOp {
  readonly op: string;
  readonly args: readonly unknown[];
  readonly fillStyle?: string;
  readonly strokeStyle?: string;
  readonly font?: string;
  readonly textAlign?: string;
  readonly globalAlpha?: number;
}

function makeMockCtx(): { ctx: CanvasRenderingContext2D; ops: RecordedOp[] } {
  const ops: RecordedOp[] = [];
  const state = {
    fillStyle: '',
    strokeStyle: '',
    lineWidth: 1,
    lineCap: 'butt',
    font: '',
    textAlign: 'left',
    textBaseline: 'alphabetic',
    globalAlpha: 1,
  };
  const stack: (typeof state)[] = [];
  const record = (op: string, args: unknown[]): void => {
    ops.push({
      op,
      args,
      fillStyle: state.fillStyle,
      strokeStyle: state.strokeStyle,
      font: state.font,
      textAlign: state.textAlign,
      globalAlpha: state.globalAlpha,
    });
  };
  const ctx = {
    get fillStyle() {
      return state.fillStyle;
    },
    set fillStyle(v: string) {
      state.fillStyle = v;
    },
    get strokeStyle() {
      return state.strokeStyle;
    },
    set strokeStyle(v: string) {
      state.strokeStyle = v;
    },
    get lineWidth() {
      return state.lineWidth;
    },
    set lineWidth(v: number) {
      state.lineWidth = v;
    },
    get lineCap() {
      return state.lineCap;
    },
    set lineCap(v: string) {
      state.lineCap = v;
    },
    get font() {
      return state.font;
    },
    set font(v: string) {
      state.font = v;
    },
    get textAlign() {
      return state.textAlign;
    },
    set textAlign(v: string) {
      state.textAlign = v;
    },
    get textBaseline() {
      return state.textBaseline;
    },
    set textBaseline(v: string) {
      state.textBaseline = v;
    },
    get globalAlpha() {
      return state.globalAlpha;
    },
    set globalAlpha(v: number) {
      state.globalAlpha = v;
    },
    save: () => stack.push({ ...state }),
    restore: () => {
      const prev = stack.pop();
      if (prev) Object.assign(state, prev);
    },
    clearRect: (...a: unknown[]) => record('clearRect', a),
    fillRect: (...a: unknown[]) => record('fillRect', a),
    strokeRect: (...a: unknown[]) => record('strokeRect', a),
    fillText: (...a: unknown[]) => record('fillText', a),
    beginPath: () => record('beginPath', []),
    closePath: () => record('closePath', []),
    rect: (...a: unknown[]) => record('rect', a),
    moveTo: (...a: unknown[]) => record('moveTo', a),
    lineTo: (...a: unknown[]) => record('lineTo', a),
    quadraticCurveTo: (...a: unknown[]) => record('quadraticCurveTo', a),
    arc: (...a: unknown[]) => record('arc', a),
    fill: () => record('fill', []),
    stroke: () => record('stroke', []),
    clip: () => record('clip', []),
    drawImage: (...a: unknown[]) => record('drawImage', a),
  };
  return { ctx: ctx as unknown as CanvasRenderingContext2D, ops };
}

/* ---------------- PNG test helpers ---------------- */

function pngChunk(type: string, data: Buffer): Buffer {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, 4, 'ascii');
  const body = Buffer.concat([head.subarray(4), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body) >>> 0, 0);
  return Buffer.concat([head, data, crc]);
}

function makeRgbaPng(w: number, h: number, rgba: Uint8Array): Uint8Array {
  const sig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  const raw = Buffer.alloc(h * (1 + w * 4));
  for (let y = 0; y < h; y++) {
    raw[y * (1 + w * 4)] = 0; // filter None
    raw.set(rgba.subarray(y * w * 4, (y + 1) * w * 4), y * (1 + w * 4) + 1);
  }
  const idat = deflateSync(raw);
  return new Uint8Array(Buffer.concat([sig, pngChunk('IHDR', ihdr), pngChunk('IDAT', idat), pngChunk('IEND', Buffer.alloc(0))]));
}

function makeOversizedHeaderPng(w: number, h: number): Uint8Array {
  const sig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const idat = deflateSync(Buffer.from([0, 0, 0, 0, 0]));
  return new Uint8Array(Buffer.concat([sig, pngChunk('IHDR', ihdr), pngChunk('IDAT', idat), pngChunk('IEND', Buffer.alloc(0))]));
}

/* ---------------- Minimal WASM builder for osm_image_decode & osm_parts_tagged ---------------- */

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
const str = (s: string): number[] => {
  const b = [...new TextEncoder().encode(s)];
  return [...uleb(b.length), ...b];
};
const sec = (id: number, body: number[]): number[] => [id, ...uleb(body.length), ...body];
const vec = (items: number[][]): number[] => [...uleb(items.length), ...items.flat()];

function buildImageDecodeWasm(): Uint8Array {
  const I32 = 0x7f;
  const types: number[][] = [
    [0x60, 0, 0], // 0: () -> ()
    [0x60, 0, 1, I32], // 1: () -> i32
    [0x60, 1, I32, 1, I32], // 2: (i32) -> i32
    [0x60, 1, I32, 0], // 3: (i32) -> ()
    [0x60, 2, I32, I32, 0], // 4: (i32, i32) -> ()
    [0x60, 2, I32, 0x7c, 0], // 5: (i32, f64) -> ()
    [0x60, 6, I32, I32, I32, I32, I32, I32, 1, I32], // 6: osm_image_decode
    [0x60, 5, I32, I32, I32, I32, I32, 1, I32], // 7: osm_parts_tagged
  ];
  const imports: number[][] = [
    [...str('osm'), ...str('osm_image_decode'), 0x00, ...uleb(6)],
    [...str('osm'), ...str('osm_parts_tagged'), 0x00, ...uleb(7)],
  ];
  // Call layout from memory offsets:
  // [0..3]: dataPtr, [4..7]: len, [8..11]: outWPtr, [12..15]: outHPtr, [16..19]: outRgbaPtr, [20..23]: maxBytes
  // [24..27]: result of osm_image_decode
  // [28..31]: result of osm_parts_tagged(ship=1, prefix=0, outPtr=4096, stride=164, most=1)
  const load = (off: number) => [0x41, ...uleb(off), 0x28, 0x02, 0x00];
  const drawBody = [
    // i32.store(24, osm_image_decode(*0, *4, *8, *12, *16, *20))
    0x41, ...uleb(24),
    ...load(0),
    ...load(4),
    ...load(8),
    ...load(12),
    ...load(16),
    ...load(20),
    0x10, 0x00,
    0x36, 0x02, 0x00,
    // i32.store(28, osm_parts_tagged(1, 0, 4096, 164, 1))
    0x41, ...uleb(28),
    0x41, 0x01,
    0x41, 0x00,
    0x41, ...uleb(4096),
    0x41, ...uleb(LAYOUT.OsmTaggedPart.bytes),
    0x41, 0x01,
    0x10, 0x01,
    0x36, 0x02, 0x00,
    0x0b,
  ];
  const funcs: { name: string; typeIdx: number; body: number[] }[] = [
    { name: '_initialize', typeIdx: 0, body: [0x0b] },
    { name: 'osm_mod_scratch', typeIdx: 2, body: [0x41, ...uleb(1024), 0x0b] },
    { name: 'osm_mod_start', typeIdx: 1, body: [0x41, 0x01, 0x0b] },
    { name: 'osm_mod_stop', typeIdx: 0, body: [0x0b] },
    { name: 'osm_display_open', typeIdx: 4, body: [0x0b] },
    { name: 'osm_display_close', typeIdx: 3, body: [0x0b] },
    { name: 'osm_display_draw', typeIdx: 5, body: drawBody },
    { name: 'osm_event', typeIdx: 4, body: [0x0b] },
  ];
  const baseFunc = 2;
  const exports: number[][] = [[...str('memory'), 0x02, ...uleb(0)]];
  funcs.forEach((f, i) => exports.push([...str(f.name), 0x00, ...uleb(baseFunc + i)]));
  return new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    ...sec(1, vec(types)),
    ...sec(2, vec(imports)),
    ...sec(3, vec(funcs.map((f) => uleb(f.typeIdx)))),
    ...sec(5, vec([[0x00, ...uleb(2)]])),
    ...sec(7, vec(exports)),
    ...sec(10, vec(funcs.map((f) => [0x00, ...f.body]).map((b) => [...uleb(b.length), ...b]))),
  ]);
}

function makeShip(over: Partial<PreviewModShip> = {}): PreviewModShip {
  return {
    has: 0xffffffff,
    alert: 2,
    on: 1, // OSM_POWER_PLANT
    fitted: 1,
    structure: 0.84,
    worstSystem: 0.42,
    fuel: 0.65,
    capacitor: 0.91,
    shields: [1, 0.8, 0.5, 0.2, 0.9, 0.1],
    sensorRangeFt: 500_000,
    speedFps: 120,
    name: 'Aurora',
    design: 'Aurora',
    forward: [0, 1, 0],
    up: [0, 0, 1],
    velocityFps: [0, 0, 0],
    altitudeFt: 0,
    gravityFps2: 0,
    inAtmosphere: false,
    ftlState: 1, // charging
    ftlCharge: 0.5,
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
    systems: [
      { kind: 8, part: 1, left: 0.9, at: [0, 0, 0] },
      { kind: 10, part: 2, left: 0.45, at: [0, 5, 0] },
      { kind: 15, part: 3, left: 0.15, at: [0, -10, 0] },
    ],
    stations: [],
    contacts: [],
    source: 0,
    aboard: true,
    ...over,
  };
}

function sampleDisplayDef(): DisplayDef {
  return {
    kind: 'ops_status',
    name: 'Ops Status',
    hologram: true,
    background: '101418',
    looks: [
      {
        id: 0,
        name: 'Standard',
        bg: '101418',
        primary: '44aaee',
        accent: '22ddaa',
        warn: 'eeaa22',
        crit: 'ee3344',
        text: 'ffffff',
        h: {
          bg: '000000',
          primary: 'ffffff',
          accent: 'ffff00',
          warn: 'ffcc00',
          crit: 'ff0033',
          text: 'ffffff',
        },
      },
    ],
    projection: {
      height_ft: 3.5,
      opacity: 0.75,
      spin_dps: 30,
      tilt_deg: 5,
    },
    widgets: [
      { type: 'rect', x: 0.02, y: 0.02, w: 0.96, h: 0.96, fill: '182028', border: '44aaee', radius: 0.05 },
      { type: 'label', x: 0.05, y: 0.05, w: 0.9, h: 0.12, text: 'HULL {hull_pct} SHD {shield_pct} {alert} FTL {ftl}', align: 'center', bold: true },
      { type: 'bar', x: 0.05, y: 0.2, w: 0.4, h: 0.1, metric: 'hull', label: 'HULL' },
      { type: 'alert_banner', x: 0.05, y: 0.34, w: 0.9, h: 0.12 },
      { type: 'system_list', x: 0.05, y: 0.5, w: 0.45, h: 0.4, max_rows: 4, compact: false },
      { type: 'shield_ring', x: 0.55, y: 0.5, w: 0.35, h: 0.4, show_labels: true },
      { type: 'image', x: 0.8, y: 0.18, w: 0.15, h: 0.12, file: 'badge.png', opacity: 1, fit: 'contain' },
    ],
  };
}

function sampleTelemetry(): DisplayTelemetryState {
  return {
    structure: 0.75,
    shields: [1, 0.8, 0.6, 0.4, 0.2, 0.0],
    alert: 2,
    ftlState: 1,
    ftlCharge: 0.6,
    power: 0.95,
    fuel: 0.5,
    capacitor: 0.33,
    worstSystem: 0.4,
    systems: [
      { key: 'power', name: 'Power', left: 0.9, on: true },
      { key: 'shields', name: 'Shields', left: 0.4, on: true },
      { key: 'ftl', name: 'FTL', left: 0.15, on: false },
    ],
  };
}

describe('display-pack-renderer', () => {
  it('substitutes all 7 canonical telemetry placeholders and handles missing values', () => {
    const out = formatDisplayTelemetry(
      'H={hull_pct} S={shield_pct} A={alert} F={ftl} P={power} U={fuel} C={capacitor}',
      sampleTelemetry(),
    );
    expect(out).toBe('H=75% S=50% A=RED F=CHARGING 60% P=95% U=50% C=33%');

    const empty = formatDisplayTelemetry('{hull_pct}|{shield_pct}|{alert}|{ftl}|{power}|{fuel}|{capacitor}', { has: 0 });
    expect(empty).toBe('--|--|UNKNOWN|OFF|--|--|--');

    expect(formatDisplayTelemetry('{power}', { powerOn: true })).toBe('ONLINE');
    expect(formatDisplayTelemetry('{power}', { powerOn: false })).toBe('OFFLINE');
  });

  it('switches to high-contrast h palette when highContrast is true', () => {
    const def = sampleDisplayDef();
    const normal = resolveDisplayPalette(def, 0, false);
    const high = resolveDisplayPalette(def, 0, true);
    expect(normal.primary).toBe('44aaee');
    expect(normal.bg).toBe('101418');
    expect(high.primary).toBe('ffffff');
    expect(high.bg).toBe('000000');
  });

  it('exposes hologram projection metadata cleanly', () => {
    const proj = getDisplayProjection(sampleDisplayDef());
    expect(proj.isHologram).toBe(true);
    expect(proj.heightFt).toBe(3.5);
    expect(proj.opacity).toBe(0.75);
    expect(proj.spinDegS).toBe(30);
    expect(proj.tiltDeg).toBe(5);
  });

  it('renders all 7 widget types via Canvas 2D context', () => {
    const { ctx, ops } = makeMockCtx();
    const fakeImg = { width: 64, height: 32 } as unknown as CanvasImageSource;
    const images = new Map<string, CanvasImageSource>([['badge.png', fakeImg]]);
    renderDisplayPackToCanvas(sampleDisplayDef(), 0, false, sampleTelemetry(), ctx, 512, 256, images);

    // rect widget (rounded path + fill + stroke)
    expect(ops.some((o) => o.op === 'quadraticCurveTo')).toBe(true);
    // label widget with telemetry substitution
    expect(ops.some((o) => o.op === 'fillText' && String(o.args[0]).includes('HULL 75% SHD 50% RED FTL CHARGING 60%'))).toBe(true);
    // bar widget (strokeRect + HULL label)
    expect(ops.some((o) => o.op === 'strokeRect')).toBe(true);
    expect(ops.some((o) => o.op === 'fillText' && o.args[0] === 'HULL')).toBe(true);
    // alert_banner widget
    expect(ops.some((o) => o.op === 'fillText' && o.args[0] === 'RED ALERT')).toBe(true);
    // system_list widget (name + percentage when compact is false)
    expect(ops.some((o) => o.op === 'fillText' && o.args[0] === 'Power')).toBe(true);
    expect(ops.some((o) => o.op === 'fillText' && o.args[0] === '90%')).toBe(true);
    // shield_ring widget (6 directional arcs + labels)
    expect(ops.filter((o) => o.op === 'arc').length).toBe(6);
    expect(ops.some((o) => o.op === 'fillText' && o.args[0] === 'F')).toBe(true);
    // image widget
    expect(ops.some((o) => o.op === 'drawImage' && o.args[0] === fakeImg)).toBe(true);
  });

  it('uses high-contrast h palette colors when rendering', () => {
    const { ctx, ops } = makeMockCtx();
    renderDisplayPackToCanvas(sampleDisplayDef(), 0, true, sampleTelemetry(), ctx, 256, 128);
    expect(ops.some((o) => o.op === 'fillRect' && o.fillStyle === '#000000')).toBe(true);
    expect(ops.some((o) => o.op === 'fillText' && o.fillStyle === '#ffffff')).toBe(true);
  });

  it('parses valid displays.json and rejects invalid kinds and unknown keys', () => {
    const pack: DisplayPackDef = { displays: [sampleDisplayDef()] };
    expect(parseDisplayPackJson(JSON.stringify(pack))?.displays.length).toBe(1);
    const bad = { displays: [{ ...sampleDisplayDef(), kind: 'bad-hyphen' }] };
    expect(parseDisplayPackJson(JSON.stringify(bad))).toBeNull();
    const unknownKey = { displays: [{ ...sampleDisplayDef(), extra: true }] };
    expect(parseDisplayPackJson(JSON.stringify(unknownKey))).toBeNull();
    const emptyWidgets = { displays: [{ ...sampleDisplayDef(), widgets: [] }] };
    expect(parseDisplayPackJson(JSON.stringify(emptyWidgets))).toBeNull();
  });
});

describe('osm_image_decode and OsmTaggedPart.group[128]', () => {
  it('decodes valid 2x2 RGBA PNG and supports dimension-only query', () => {
    const rgba = new Uint8Array([
      255, 0, 0, 255, 0, 255, 0, 255,
      0, 0, 255, 255, 10, 20, 30, 128,
    ]);
    const png = makeRgbaPng(2, 2, rgba);
    const decoded = decodePngToRgba(png);
    expect(decoded).not.toBeNull();
    expect(decoded!.width).toBe(2);
    expect(decoded!.height).toBe(2);
    expect(Array.from(decoded!.rgba)).toEqual(Array.from(rgba));

    const dims = decodePngToRgba(png, true);
    expect(dims?.width).toBe(2);
    expect(dims?.height).toBe(2);
  });

  it('rejects empty, corrupt, truncated, and >1024x1024 PNGs cleanly', () => {
    expect(decodePngToRgba(new Uint8Array(0))).toBeNull();
    expect(decodePngToRgba(new Uint8Array([1, 2, 3, 4, 5]))).toBeNull();
    const valid = makeRgbaPng(2, 2, new Uint8Array(16).fill(255));
    expect(decodePngToRgba(valid.subarray(0, valid.length - 10))).toBeNull();
    expect(decodePngToRgba(makeOversizedHeaderPng(2048, 2048))).toBeNull();
    expect(decodePngToRgba(makeOversizedHeaderPng(1025, 1))).toBeNull();
  });

  it('enforces osm_image_decode caps and writes UTF-8-truncated group[128] through WASM ModRunner', () => {
    const wasm = new WebAssembly.Module(buildImageDecodeWasm() as BufferSource);
    const manifest: ModManifest = {
      id: 'img-test',
      name: 'Img Test',
      description: 'Tests osm_image_decode and OsmTaggedPart.group[128].',
      version: '1.0.0',
      api: [1, 1],
      displays: [{ kind: 'status', hologram: false }],
      uses: ['ship', 'panels', 'parts'],
      native: 'img-test.dll',
      preview: 'img-test.wasm',
      options: [],
      mixins: [],
      files: {},
    };
    const runner = new ModRunner(wasm, manifest);
    runner.open({
      id: 1,
      face: {
        part: 1,
        version: 1,
        pack: null,
        kind: 'status',
        look: 0,
        high: false,
        scale100: 100,
        up: false,
        toShip: new Float64Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]),
        widthFt: 4,
        heightFt: 2,
        level: false,
        refused: null,
      },
      hologram: false,
      pxW: 256,
      pxH: 128,
    });
    const mem = (runner as unknown as { exports: { memory: WebAssembly.Memory } }).exports.memory;
    const view = new DataView(mem.buffer);
    const u8 = new Uint8Array(mem.buffer);

    // Prepare a group string > 127 UTF-8 bytes with multi-byte 'ü' right across byte 127.
    const prefix = `${'a'.repeat(126)}ü_end`;
    const taggedParts: ModTaggedPartInfo[] = [
      { part: 42, partType: 1, isRoom: false, min: [0, 0, 0], max: [1, 1, 1], group: prefix },
    ];
    runner.feed(makeShip(), taggedParts);

    const runDecode = (data: Uint8Array, outRgbaPtr: number, maxBytes: number, nowMs: number): { ok: number; w: number; h: number; taggedCount: number } => {
      u8.set(data, 2048);
      view.setUint32(0, 2048, true); // dataPtr
      view.setUint32(4, data.length, true); // len
      view.setUint32(8, 100, true); // outWPtr
      view.setUint32(12, 104, true); // outHPtr
      view.setUint32(16, outRgbaPtr, true); // outRgbaPtr
      view.setUint32(20, maxBytes, true); // maxBytes
      view.setUint32(100, 0, true);
      view.setUint32(104, 0, true);
      runner.draw(nowMs, null);
      return {
        ok: view.getUint32(24, true),
        w: view.getUint32(100, true),
        h: view.getUint32(104, true),
        taggedCount: view.getUint32(28, true),
      };
    };

    const validPixels = new Uint8Array([
      255, 0, 0, 255, 0, 255, 0, 255,
      0, 0, 255, 255, 255, 255, 0, 255,
    ]);
    const validPng = makeRgbaPng(2, 2, validPixels);

    // 1. Valid decode into buffer
    const okRes = runDecode(validPng, 8192, 16, 1000);
    expect(okRes).toEqual({ ok: 1, w: 2, h: 2, taggedCount: 1 });
    expect(Array.from(u8.subarray(8192, 8208))).toEqual(Array.from(validPixels));

    // Verify OsmTaggedPart.group[128] was truncated BEFORE 'ü' (126 bytes + NUL, valid UTF-8).
    const groupBytes = u8.subarray(4096 + LAYOUT.OsmTaggedPart.group[0], 4096 + LAYOUT.OsmTaggedPart.group[0] + 128);
    const nulIdx = groupBytes.indexOf(0);
    expect(nulIdx).toBe(126);
    expect(new TextDecoder().decode(groupBytes.subarray(0, nulIdx))).toBe('a'.repeat(126));

    // 2. Dimension-only query (outRgbaPtr == 0)
    expect(runDecode(validPng, 0, 0, 1200)).toMatchObject({ ok: 1, w: 2, h: 2 });

    // 3. maxBytes too small -> returns 0 and leaves buffer untouched
    u8.fill(0xaa, 8192, 8208);
    expect(runDecode(validPng, 8192, 15, 1400).ok).toBe(0);
    expect(u8[8192]).toBe(0xaa);

    // 4. Truncated PNG -> returns 0
    expect(runDecode(validPng.subarray(0, validPng.length - 8), 8192, 64, 1600).ok).toBe(0);

    // 5. Oversized >1024x1024 PNG -> returns 0
    expect(runDecode(makeOversizedHeaderPng(2048, 2048), 8192, 64, 1800).ok).toBe(0);
    expect(runDecode(makeOversizedHeaderPng(2048, 2048), 0, 0, 2000).ok).toBe(0);

    // 6. len == 0 -> returns 0
    view.setUint32(4, 0, true);
    runner.draw(2200, null);
    expect(view.getUint32(24, true)).toBe(0);
  });
});

describe('mod-displays display packs and hidden system markers', () => {
  it('resolves #osm1-<pack>-<kind> faces without spawning a WASM worker and keeps #osm1-x-sys-* hidden', async () => {
    const shipGroup = new THREE.Group();
    let startedMods = 0;
    const start: StartMod = () => {
      startedMods++;
      throw new Error('must not spawn worker for display pack');
    };

    const packDef: DisplayPackDef = { displays: [sampleDisplayDef()] };
    const assetPacks: ModAssetPackData[] = [
      {
        id: 'lcspack',
        packType: 'displays',
        files: {
          'displays.json': new TextEncoder().encode(JSON.stringify(packDef)),
        },
      },
    ];

    const visibility = new Map<number, boolean>([[99, true]]);
    const sysObj = new THREE.Object3D();
    sysObj.visible = true;

    const face: TaggedFace = {
      part: 7,
      version: 1,
      pack: 'lcspack',
      kind: 'ops_status',
      look: 0,
      high: true,
      scale100: 100,
      up: false,
      toShip: new Float64Array([1, 0, 0, 0, 0, 1, 0, 5, 0, 0, 1, 0, 0, 0, 0, 1]),
      widthFt: 6,
      heightFt: 3,
      level: true,
      refused: null,
    };

    let receivedKinds: readonly DisplayKind[] = [];
    const displays = new ModDisplays({
      design: { name: 'PackShip' } as api.Design,
      ship: shipGroup,
      mods: async () => ({ mods: [], left: [], assetPacks }),
      tagged: (_d, kinds) => {
        receivedKinds = kinds;
        if (kinds.length === 0) return [{ ...face, refused: 'pack' as const }];
        return kinds.some((k) => k.kind === 'lcspack:ops_status') ? [face] : [{ ...face, refused: 'pack' as const }];
      },
      taggedParts: () => [
        { part: 99, partType: 1, isRoom: false, min: [0, 0, 0], max: [0.25, 0.25, 0.25], group: 'Engineering #osm1-x-sys-power' },
      ],
      setPartVisible: (partId, visible) => {
        visibility.set(partId, visible);
      },
      partObject: (partId) => (partId === 99 ? sysObj : null),
      note: () => undefined,
      name: (p) => `Part ${p}`,
      start,
    });

    displays.begin();
    await new Promise<void>((r) => setTimeout(r, 0));

    // System marker part is hidden immediately on begin().
    expect(visibility.get(99)).toBe(false);
    expect(sysObj.visible).toBe(false);

    // Display pack kind was registered as `<pack>:<kind>`.
    expect(receivedKinds.some((k) => k.kind === 'lcspack:ops_status' && k.hologram === true)).toBe(true);

    const cam = new THREE.PerspectiveCamera(60, 16 / 9, 0.1, 1000);
    displays.draw(cam, 720, 100);
    expect(startedMods).toBe(0);
    expect(shipGroup.children.some((c) => c.name.startsWith('display pack lcspack:ops_status'))).toBe(true);
    expect(displays.wants(100)).toBe(true);

    displays.follow(makeShip(), 120);
    expect(visibility.get(99)).toBe(false);
    expect(sysObj.visible).toBe(false);

    // Clean end restores visibility and disposes display pack object.
    displays.end();
    expect(shipGroup.children.length).toBe(0);
    expect(visibility.get(99)).toBe(true);
  });

  it('recognizes only canonical #osm1-x-sys-<key> groups', () => {
    expect(isSystemMarkerGroup('#osm1-x-sys-power')).toBe(true);
    expect(isSystemMarkerGroup('Bridge #osm1-x-sys-life_support #osm1-light-ff0000-r8-on')).toBe(true);
    expect(isSystemMarkerGroup('#osm1-x-sys-unknown')).toBe(false);
    expect(isSystemMarkerGroup('#osd1-status')).toBe(false);

    const seen: number[] = [];
    const ids = hideSystemMarkerParts(
      [
        { part: 1, group: 'Hull' },
        { part: 2, group: 'Core #osm1-x-sys-ftl' },
      ],
      (partId, visible) => {
        if (!visible) seen.push(partId);
      },
    );
    expect(ids).toEqual([2]);
    expect(seen).toEqual([2]);
  });
});

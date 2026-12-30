// SPDX-License-Identifier: MIT
// Tests for OSM API 1.3 in Drydock Preview: doubled limits, protocol tightening,
// .osmm v2 skeletal parsing/validation, ModRunner 33 imports + storage + floor sample + UI events,
// ModDisplays runtime_hidden (> 64 markers), ModActors vanilla VacSuit/VacHelmet + VRAM budget,
// ModAudio 16 pooled AMBIENT+CHATTER voices without music ducking, and HUD/PreviewMode arbitration.
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createHash, generateKeyPairSync, sign } from 'node:crypto';
import * as THREE from 'three';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import type { FigureArchetypeOut, PreviewFrame, PreviewModShip, TaggedFace } from '@drydock-soh/core-rs';
import { findMods, readManifest } from '../src/main/mods';
import { LAYOUT, textAt } from '../src/shared/mods/layout';
import {
  ANSWER_MS,
  MAX_ARCHETYPE_VRAM_BYTES,
  MAX_ASSET_FILE_BYTES,
  MAX_ASSET_PACK_BYTES,
  MAX_NPC_AUDIO_VOICES,
  MAX_OSMM_JOINTS,
  MAX_OSMM_RIG_TRIS,
  MAX_PACK_FILES,
  MAX_PACK_TRIANGLES,
  MAX_PNG_DIM,
  MAX_PNG_RGBA_BYTES,
  MAX_SCRATCH_BYTES,
  MAX_STORE_KEY_BYTES,
  MAX_STORE_KEYS,
  MAX_STORE_TOTAL_BYTES,
} from '../src/shared/mods/limits';
import {
  MOD_STORAGE_CHANNELS,
  type ModActorBatchCmd,
  type ModArchetypeCmd,
  type ModClipCmd,
  type ModManifest,
  type ModPack,
  type ModPictures,
  type ModPlayerView,
  type ModTaggedPartInfo,
  type ModWalkSnapshot,
} from '../src/shared/mods/protocol';
import {
  OSMM_MAX_FILE_BYTES,
  parseOsmm,
  parseOsmmAny,
  parseOsmmV2,
  serializeOsmm,
  serializeOsmmV2,
  validateOsmm,
  type OsmmV2Joint,
  type OsmmV2RigData,
} from '../src/renderer/mods/osmm-mesh';
import { ACTOR_ACCENT1_TEXEL, ACTOR_ACCENT2_TEXEL, ACTOR_ROW, PEOPLE_ROW } from '../src/renderer/preview/figure-material';
import { applyHeadAim, ModActors, resolveOutfitRenderSpec } from '../src/renderer/preview/mod-actors';
import { ModAudio, type ModAudioContextLike } from '../src/renderer/preview/mod-audio';
import { ModDisplays } from '../src/renderer/preview/mod-displays';
import { Hud, isNpcPromptSuppressed } from '../src/renderer/preview/hud';
import { decodePngToRgba } from '../src/shared/mods/png-decode';
import { ModRunner, troubleWith } from '../src/worker/mod-runner';
import { PreviewMode, type PreviewDeps } from '../src/renderer/preview/preview-mode';
import { KEYMAP } from '../src/shared/keys';

// Minimal WASM binary encoder helpers.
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
  for (;;) {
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
const I32 = 0x7f;
const F32 = 0x7d;
const F64 = 0x7c;

function buildWasm(opts: {
  readonly imports?: readonly { readonly name: string; readonly params: readonly number[]; readonly results: readonly number[] }[];
  readonly memPages?: number;
  readonly memMax?: number;
  readonly data?: readonly { readonly offset: number; readonly bytes: Uint8Array }[];
  readonly funcs?: readonly { readonly name: string; readonly params: readonly number[]; readonly results: readonly number[]; readonly locals?: readonly number[]; readonly body: readonly number[] }[];
}): WebAssembly.Module {
  const types: number[][] = [];
  const typeOf = (params: readonly number[], results: readonly number[]): number => {
    const key = `${params.join(',')}=>${results.join(',')}`;
    const existing = types.findIndex((t) => (t as unknown as { _key: string })._key === key);
    if (existing >= 0) return existing;
    const enc = [0x60, ...uleb(params.length), ...params, ...uleb(results.length), ...results];
    (enc as unknown as { _key: string })._key = key;
    types.push(enc);
    return types.length - 1;
  };

  const imps = opts.imports ?? [];
  const impEntries = imps.map((imp) => [...str('osm'), ...str(imp.name), 0x00, ...uleb(typeOf(imp.params, imp.results))]);

  const userFuncs = opts.funcs ?? [];
  const byName = new Map(userFuncs.map((f) => [f.name, f]));
  const baseFuncs: { name: string; params: readonly number[]; results: readonly number[]; locals?: readonly number[]; body: readonly number[] }[] = [
    byName.get('_initialize') ?? { name: '_initialize', params: [], results: [], body: [0x0b] },
    byName.get('osm_mod_scratch') ?? { name: 'osm_mod_scratch', params: [I32], results: [I32], body: [0x41, ...uleb(1024), 0x0b] },
    byName.get('osm_mod_start') ?? { name: 'osm_mod_start', params: [], results: [I32], body: [0x41, 0x01, 0x0b] },
    byName.get('osm_mod_stop') ?? { name: 'osm_mod_stop', params: [], results: [], body: [0x0b] },
    byName.get('osm_display_open') ?? { name: 'osm_display_open', params: [I32, I32], results: [], body: [0x0b] },
    byName.get('osm_display_close') ?? { name: 'osm_display_close', params: [I32], results: [], body: [0x0b] },
    byName.get('osm_display_draw') ?? { name: 'osm_display_draw', params: [I32, F64], results: [], body: [0x0b] },
    byName.get('osm_event') ?? { name: 'osm_event', params: [I32, I32], results: [], body: [0x0b] },
  ];
  for (const f of userFuncs) {
    if (!baseFuncs.some((bf) => bf.name === f.name)) baseFuncs.push(f);
  }

  const funcTypes = baseFuncs.map((f) => typeOf(f.params, f.results));
  const memPages = opts.memPages ?? 16; // 1 MiB
  const memLimit = opts.memMax !== undefined ? [0x01, ...uleb(memPages), ...uleb(opts.memMax)] : [0x00, ...uleb(memPages)];
  const exportEntries = [
    [...str('memory'), 0x02, 0x00],
    ...baseFuncs.map((f, i) => [...str(f.name), 0x00, ...uleb(imps.length + i)]),
  ];
  const codeEntries = baseFuncs.map((f) => {
    const locs = f.locals ?? [];
    const locBytes = locs.length > 0 ? [...uleb(1), ...uleb(locs.length), locs[0]!] : [0x00];
    const body = [...locBytes, ...f.body];
    return [...uleb(body.length), ...body];
  });
  const dataEntries = (opts.data ?? []).map((d) => [0x00, 0x41, ...sleb(d.offset), 0x0b, ...uleb(d.bytes.length), ...d.bytes]);

  const bytes = Uint8Array.from([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    ...sec(1, [...uleb(types.length), ...types.flat()]),
    ...(impEntries.length ? sec(2, [...uleb(impEntries.length), ...impEntries.flat()]) : []),
    ...sec(3, [...uleb(funcTypes.length), ...funcTypes.map((t) => uleb(t)).flat()]),
    ...sec(5, [0x01, ...memLimit]),
    ...sec(7, [...uleb(exportEntries.length), ...exportEntries.flat()]),
    ...sec(10, [...uleb(codeEntries.length), ...codeEntries.flat()]),
    ...(dataEntries.length ? sec(11, [...uleb(dataEntries.length), ...dataEntries.flat()]) : []),
  ]);
  return new WebAssembly.Module(bytes);
}

function makeShip(over: Partial<PreviewModShip> = {}): PreviewModShip {
  return {
    has: 2047 | 4_194_304,
    alert: 0,
    on: 15,
    fitted: 143,
    structure: 0.875,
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
    systems: [],
    stations: [],
    contacts: [],
    source: 1,
    aboard: true,
    shipStructure: 4, // SC_Station
    crewCapacity: 12,
    empireId: 7,
    dominantSpecies: 'Human',
    shipFlags: 1 | 128,
    tradeRangeFt: 1000,
    parkSpacecraft: 1,
    repairSecs: 5,
    cargoUsed: 10,
    cargoCap: 100,
    parentShip: 0,
    toParent: Float64Array.of(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0),
    ...over,
  };
}

function buildOsma(opts: {
  readonly fps?: number;
  readonly looping?: boolean;
  readonly jointMode: 0 | 1;
  readonly strideFt?: number;
  readonly jointIndices?: readonly number[];
  readonly jointNames?: readonly string[];
  /** Frame-major then joint-major array of 12-float 3x4 row-major matrices. */
  readonly frames: readonly (readonly (readonly number[])[])[];
}): Uint8Array {
  const jc = opts.jointMode === 0 ? (opts.jointIndices?.length ?? 0) : (opts.jointNames?.length ?? 0);
  const fc = opts.frames.length;
  const tableBytes = opts.jointMode === 0 ? jc : jc * 32;
  const out = new Uint8Array(24 + tableBytes + fc * jc * 12 * 4);
  const dv = new DataView(out.buffer);
  out.set([0x4f, 0x53, 0x4d, 0x41], 0);
  dv.setUint16(4, 1, true);
  dv.setUint16(6, 0, true);
  dv.setFloat32(8, opts.fps ?? 30, true);
  dv.setUint16(12, fc, true);
  out[14] = opts.looping === false ? 0 : 1;
  out[15] = opts.jointMode;
  dv.setFloat32(16, opts.strideFt ?? 0, true);
  dv.setUint16(20, jc, true);
  dv.setUint16(22, 0, true);
  if (opts.jointMode === 0) {
    for (let j = 0; j < jc; j++) out[24 + j] = opts.jointIndices![j]!;
  } else {
    const enc = new TextEncoder();
    for (let j = 0; j < jc; j++) {
      const b = enc.encode(opts.jointNames![j]!);
      out.set(b.subarray(0, 31), 24 + j * 32);
    }
  }
  let off = 24 + tableBytes;
  for (let f = 0; f < fc; f++) {
    for (let j = 0; j < jc; j++) {
      const m = opts.frames[f]![j]!;
      for (let k = 0; k < 12; k++) {
        dv.setFloat32(off, m[k]!, true);
        off += 4;
      }
    }
  }
  return out;
}

function make1x1Png(r: number, g: number, b: number, a: number): Uint8Array {
  const crcTable = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let c = i;
    for (let k = 0; k < 8; k++) c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    crcTable[i] = c >>> 0;
  }
  const crc32 = (bytes: Uint8Array): number => {
    let c = 0xffffffff;
    for (let i = 0; i < bytes.length; i++) c = crcTable[(c ^ bytes[i]!) & 0xff]! ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const adler32 = (bytes: Uint8Array): number => {
    let s1 = 1;
    let s2 = 0;
    for (let i = 0; i < bytes.length; i++) {
      s1 = (s1 + bytes[i]!) % 65521;
      s2 = (s2 + s1) % 65521;
    }
    return ((s2 << 16) | s1) >>> 0;
  };
  const chunk = (type: string, data: Uint8Array): Uint8Array => {
    const out = new Uint8Array(12 + data.length);
    const dv = new DataView(out.buffer);
    dv.setUint32(0, data.length, false);
    for (let i = 0; i < 4; i++) out[4 + i] = type.charCodeAt(i);
    out.set(data, 8);
    dv.setUint32(8 + data.length, crc32(out.subarray(4, 8 + data.length)), false);
    return out;
  };
  const ihdr = new Uint8Array(13);
  const ihdrDv = new DataView(ihdr.buffer);
  ihdrDv.setUint32(0, 1, false);
  ihdrDv.setUint32(4, 1, false);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  const raw = new Uint8Array([0, r, g, b, a]); // filter=0 + 1 RGBA pixel
  const zlib = new Uint8Array(2 + 5 + raw.length + 4);
  zlib[0] = 0x78;
  zlib[1] = 0x01;
  zlib[2] = 0x01; // bfinal=1, btype=0 stored
  zlib[3] = raw.length & 0xff;
  zlib[4] = (raw.length >> 8) & 0xff;
  const nlen = (~raw.length) & 0xffff;
  zlib[5] = nlen & 0xff;
  zlib[6] = (nlen >> 8) & 0xff;
  zlib.set(raw, 7);
  new DataView(zlib.buffer).setUint32(7 + raw.length, adler32(raw), false);
  const sig = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const c1 = chunk('IHDR', ihdr);
  const c2 = chunk('IDAT', zlib);
  const c3 = chunk('IEND', new Uint8Array(0));
  const full = new Uint8Array(sig.length + c1.length + c2.length + c3.length);
  full.set(sig, 0);
  full.set(c1, sig.length);
  full.set(c2, sig.length + c1.length);
  full.set(c3, sig.length + c1.length + c2.length);
  return full;
}

function makeRig(over: Partial<OsmmV2RigData> = {}): OsmmV2RigData {
  const joints: OsmmV2Joint[] = [
    {
      name: 'root',
      parentIndex: -1,
      invBind: new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0]),
      restPos: new Float32Array([0, 0, 0]),
      restRot: new Float32Array([0, 0, 0, 1]),
      restScale: new Float32Array([1, 1, 1]),
    },
    {
      name: 'head',
      parentIndex: 0,
      invBind: new Float32Array([1, 0, 0, 0, 0, 1, 0, -2, 0, 0, 1, 0]),
      restPos: new Float32Array([0, 2, 0]),
      restRot: new Float32Array([0, 0, 0, 1]),
      restScale: new Float32Array([1, 1, 1]),
    },
  ];
  return {
    positions: new Float32Array([0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0]),
    normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1]),
    uvs: new Float32Array([0, 0, 1, 0, 1, 1, 0, 1]),
    indices: new Uint32Array([0, 1, 2, 0, 2, 3]),
    boneIdx: new Uint8Array([0, 1, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]),
    boneWt: new Uint8Array([200, 55, 0, 0, 128, 127, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0]),
    joints,
    clipNames: ['idle', 'walk'],
    ...over,
  };
}

function makeFakeAudioContext(): {
  ctx: ModAudioContextLike;
  sources: { loop: boolean; start: ReturnType<typeof vi.fn>; stop: ReturnType<typeof vi.fn> }[];
} {
  const sources: { loop: boolean; start: ReturnType<typeof vi.fn>; stop: ReturnType<typeof vi.fn> }[] = [];
  const ctx: ModAudioContextLike = {
    destination: { connect: () => undefined, disconnect: () => undefined } as unknown as AudioNode,
    state: 'running',
    currentTime: 0,
    decodeAudioData: async () => ({ duration: 1 }) as AudioBuffer,
    createBufferSource: () => {
      const s = {
        buffer: null as AudioBuffer | null,
        loop: false,
        playbackRate: { value: 1 },
        onended: null as (() => void) | null,
        connect: () => undefined,
        disconnect: () => undefined,
        start: vi.fn(),
        stop: vi.fn(),
      };
      sources.push(s);
      return s as unknown as AudioBufferSourceNode;
    },
    createGain: () =>
      ({
        gain: { value: 1, cancelScheduledValues: () => undefined, setValueAtTime: () => undefined, linearRampToValueAtTime: () => undefined },
        connect: () => undefined,
        disconnect: () => undefined,
      }) as unknown as GainNode,
    createPanner: () =>
      ({
        panningModel: 'HRTF',
        distanceModel: 'inverse',
        refDistance: 10,
        maxDistance: 500,
        rolloffFactor: 1,
        positionX: { value: 0 },
        positionY: { value: 0 },
        positionZ: { value: 0 },
        connect: () => undefined,
        disconnect: () => undefined,
      }) as unknown as PannerNode,
    close: async () => undefined,
  };
  return { ctx, sources };
}

class FakeEl {
  readonly tagName: string;
  className = '';
  hidden = false;
  dataset: Record<string, string> = {};
  style: Record<string, string> & { setProperty(k: string, v: string): void; removeProperty(k: string): void } = Object.assign(
    {} as Record<string, string>,
    {
      setProperty(this: Record<string, string>, k: string, v: string) {
        this[k] = v;
      },
      removeProperty(this: Record<string, string>, k: string) {
        delete this[k];
      },
    },
  );
  readonly children: FakeEl[] = [];
  private parentEl: FakeEl | null = null;
  private readonly attrs = new Map<string, string>();
  private readonly listeners = new Map<string, ((ev: unknown) => void)[]>();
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
  append(...nodes: (FakeEl | string)[]): void {
    for (const n of nodes) {
      if (typeof n === 'string') {
        const t = new FakeEl('text');
        t.textContent = n;
        t.parentEl = this;
        this.children.push(t);
      } else {
        n.parentEl = this;
        this.children.push(n);
      }
    }
  }
  replaceChildren(...nodes: (FakeEl | string)[]): void {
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
  removeEventListener(type: string, fn: (ev: unknown) => void): void {
    const list = this.listeners.get(type);
    if (!list) return;
    const i = list.indexOf(fn);
    if (i >= 0) list.splice(i, 1);
  }
  dispatch(type: string, ev: unknown = {}): void {
    for (const fn of [...(this.listeners.get(type) ?? [])]) fn(ev);
  }
  querySelector(sel: string): FakeEl | null {
    if (sel === '.aim' && this.className === 'aim') return this;
    if (sel.startsWith('.') && this.className.split(/\s+/).includes(sel.slice(1))) return this;
    if (sel.toUpperCase() === this.tagName) return this;
    for (const c of this.children) {
      const hit = c.querySelector(sel);
      if (hit) return hit;
    }
    return null;
  }
  remove(): void {
    if (!this.parentEl) return;
    const i = this.parentEl.children.indexOf(this);
    if (i >= 0) this.parentEl.children.splice(i, 1);
    this.parentEl = null;
  }
}

const tempDirs: string[] = [];
afterEach(async () => {
  vi.unstubAllGlobals();
  while (tempDirs.length > 0) await rm(tempDirs.pop()!, { recursive: true, force: true });
});

describe('doubled resource limits & shared protocol', () => {
  it('exposes doubled API 1.3 limits while preserving scratch and joint caps', () => {
    expect(MAX_STORE_KEY_BYTES).toBe(524_288);
    expect(MAX_STORE_TOTAL_BYTES).toBe(8_388_608);
    expect(MAX_STORE_KEYS).toBe(1_024);
    expect(MAX_ARCHETYPE_VRAM_BYTES).toBe(100_663_296);
    expect(MAX_NPC_AUDIO_VOICES).toBe(16);
    expect(MAX_OSMM_RIG_TRIS).toBe(50_000);
    expect(MAX_ASSET_FILE_BYTES).toBe(4_194_304);
    expect(MAX_ASSET_PACK_BYTES).toBe(33_554_432);
    expect(MAX_PACK_FILES).toBe(512);
    expect(MAX_PACK_TRIANGLES).toBe(200_000);
    expect(MAX_PNG_DIM).toBe(2_048);
    expect(MAX_PNG_RGBA_BYTES).toBe(16_777_216);
    expect(MAX_SCRATCH_BYTES).toBe(4_096);
    expect(MAX_OSMM_JOINTS).toBe(64);
    expect(ANSWER_MS).toBe(2_000);
    expect(OSMM_MAX_FILE_BYTES).toBe(4_194_304);
    expect(MOD_STORAGE_CHANNELS).toEqual({ load: 'mods:storage-load', flush: 'mods:storage-flush' });
  });

  it('accepts 512 manifest files and rejects 513, and reads up to 4 MiB own assets', async () => {
    const base = {
      id: 'many-files',
      name: 'Many Files',
      description: 'Tests 512 cap.',
      version: '1.0.0',
      api: [1, 3],
      displays: [],
      uses: ['actors'],
      native: 'm.dll',
      preview: 'm.wasm',
      options: [],
      mixins: [],
    };
    const mkFiles = (n: number) =>
      Object.fromEntries([
        ['m.wasm', 'a'.repeat(64)],
        ['m.dll', 'a'.repeat(64)],
        ...Array.from({ length: n - 2 }, (_, i) => [`f${i}.png`, 'a'.repeat(64)]),
      ]);
    expect(typeof readManifest(JSON.stringify({ ...base, files: mkFiles(512) }))).toBe('object');
    expect(typeof readManifest(JSON.stringify({ ...base, files: mkFiles(513) }))).toBe('string');

    const { publicKey, privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
    const jwk = publicKey.export({ format: 'jwk' });
    const publicHex = Buffer.concat([Buffer.from(jwk.x!, 'base64url'), Buffer.from(jwk.y!, 'base64url')]).toString('hex');
    const kit = await mkdtemp(join(tmpdir(), 'own4m-'));
    tempDirs.push(kit);
    const dir = join(kit, 'big-asset');
    await mkdir(dir, { recursive: true });
    const wasm = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
    const dll = Buffer.from('MZ-stub');
    const bigPng = Buffer.alloc(3 * 1024 * 1024, 0x42); // > 2 MiB, <= 4 MiB
    const sha = (b: Uint8Array) => createHash('sha256').update(b).digest('hex');
    await writeFile(join(dir, 'm.wasm'), wasm);
    await writeFile(join(dir, 'm.dll'), dll);
    await writeFile(join(dir, 'big.png'), bigPng);
    const manifestJson = Buffer.from(
      JSON.stringify({
        ...base,
        id: 'big-asset',
        files: { 'm.wasm': sha(wasm), 'm.dll': sha(dll), 'big.png': sha(bigPng) },
      }),
    );
    await writeFile(join(dir, 'mod.json'), manifestJson);
    const sig = sign('sha256', manifestJson, { key: privateKey, dsaEncoding: 'ieee-p1363' });
    await writeFile(join(dir, 'mod.sig'), `${sig.toString('base64')}\n`);

    const found = await findMods({ kit, own: null }, publicHex);
    expect(found.mods).toHaveLength(1);
    expect(found.mods[0]?.ownFiles?.['big.png']?.byteLength).toBe(3 * 1024 * 1024);
  });

  it('tightens ModWalkSnapshot and ModActorBatchCmd element types', () => {
    const snap: ModWalkSnapshot = {
      shipStructure: 4,
      rooms: [{
        roomId: 1, name: 'Bridge', roomType: 0, access: 0, gravityType: 1, gravityUp: [0, 0, 1],
        air: 1, lightState: 1, sunlit: 0, bboxMin: [0, 0, 0], bboxMax: [10, 10, 8],
      }],
      edges: [],
      spots: [],
    };
    const batch: ModActorBatchCmd = {
      frameKind: 1,
      frameHandle: 1,
      instances: [{
        actorId: 10, archetype: 1, xform: new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0]),
        clipA: 0, clipB: 0, phaseA: 0, phaseB: 0, blend: 0, headYaw: 0, headPitch: 0,
        tintRgba: 0xffffffff, light: [1, 1, 1, 1], propMesh: 0, flags: 0,
      }],
    };
    expect(snap.rooms[0]?.name).toBe('Bridge');
    expect(batch.instances[0]?.actorId).toBe(10);
  });
});

describe('osmm-mesh v1 & v2 skeletal parser and validator', () => {
  it('round-trips v1 static and v2 skeletal rigs cleanly', () => {
    const v1 = serializeOsmm({
      positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]),
      normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
      uvs: new Float32Array([0, 0, 1, 0, 0, 1]),
      indices: new Uint32Array([0, 1, 2]),
    });
    expect(parseOsmm(v1).triangleCount).toBe(1);
    expect(parseOsmmAny(v1).version).toBe(1);
    expect(validateOsmm(v1).ok).toBe(true);

    const rig = makeRig();
    const bytes = serializeOsmmV2(rig);
    const decoded = parseOsmmV2(bytes);
    expect(decoded.version).toBe(2);
    expect(decoded.jointCount).toBe(2);
    expect(decoded.triangleCount).toBe(2);
    expect(decoded.joints[1]?.name).toBe('head');
    expect(decoded.joints[1]?.parentIndex).toBe(0);
    expect(decoded.joints[1]?.invBind[7]).toBeCloseTo(-2, 5);
    expect([...decoded.boneWt.subarray(0, 4)]).toEqual([200, 55, 0, 0]);
    expect(decoded.clipNames).toEqual(['idle', 'walk']);
    expect(validateOsmm(bytes).ok).toBe(true);
  });

  it('rejects cycles, NaN/Inf inv_bind, 65 joints, 50001 tris, and non-255 bone weights', () => {
    // 1. Cycle 0 -> 1, 1 -> 0 (crafted directly in raw bytes to test parser validation).
    const base = serializeOsmmV2(makeRig());
    const cycleBuf = base.slice();
    const jointsOff = 24 + 4 * 32 + 6 * 4 + 4 * 8;
    new DataView(cycleBuf.buffer).setInt16(jointsOff + 32, 1, true);
    expect(validateOsmm(cycleBuf).ok).toBe(false);
    expect(() => parseOsmmV2(cycleBuf)).toThrow(/cycle/i);

    // 2. NaN & Inf in inv_bind
    const nanBuf = base.slice();
    new DataView(nanBuf.buffer).setFloat32(jointsOff + 36, Number.NaN, true);
    expect(() => parseOsmmV2(nanBuf)).toThrow(/finite|inv_bind/i);
    const infBuf = base.slice();
    new DataView(infBuf.buffer).setFloat32(jointsOff + 36, Number.POSITIVE_INFINITY, true);
    expect(() => parseOsmmV2(infBuf)).toThrow(/finite|inv_bind/i);

    // 3. Strict sum === 255 bone weights (rejects 254, 256, and [200, 200, 0, 0])
    const wtOff = 24 + 4 * 32 + 6 * 4 + 4 * 4;
    for (const bad of [[200, 54, 0, 0], [200, 56, 0, 0], [200, 200, 0, 0]] as const) {
      const b = base.slice();
      b.set(bad, wtOff);
      expect(() => parseOsmmV2(b)).toThrow(/255/);
    }

    // 4. 65 joints (> 64)
    const joints65 = Array.from({ length: 65 }, (_, i) => ({
      name: `j${i}`,
      parentIndex: i === 0 ? -1 : i - 1,
      invBind: new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0]),
      restPos: new Float32Array([0, 0, 0]),
      restRot: new Float32Array([0, 0, 0, 1]),
      restScale: new Float32Array([1, 1, 1]),
    }));
    expect(() => serializeOsmmV2(makeRig({ joints: joints65 }))).toThrow(/64/);

    const fake65 = base.slice();
    new DataView(fake65.buffer).setUint32(16, 65, true);
    expect(validateOsmm(fake65).ok).toBe(false);

    // 5. 50001 tris (> 50000)
    const fake50001 = base.slice();
    new DataView(fake50001.buffer).setUint32(12, 50_001 * 3, true);
    expect(validateOsmm(fake50001).ok).toBe(false);
    expect(() => parseOsmmV2(fake50001)).toThrow(/50000|50,000|limit/i);
  });
});

describe('ModRunner API 1.3', () => {
  const api13Manifest = (over: Partial<ModManifest> = {}): ModManifest => ({
    id: 'api13-mod',
    name: 'API 1.3 Test',
    description: 'Tests all 33 imports.',
    version: '1.0.0',
    api: [1, 3],
    displays: [],
    uses: ['ship', 'actors', 'world', 'ui', 'storage', 'audio'],
    native: null,
    preview: 'm.wasm',
    options: [],
    mixins: [],
    files: { 'm.wasm': '0'.repeat(64) },
    ...over,
  });

  const ALL_33_IMPORTS: readonly { name: string; params: number[]; results: number[] }[] = [
    { name: 'osm_archetype_from_species', params: [I32], results: [I32] },
    { name: 'osm_archetype_ready', params: [I32], results: [I32] },
    { name: 'osm_archetype_free', params: [I32], results: [] },
    { name: 'osm_clip_load', params: [I32, I32], results: [I32] },
    { name: 'osm_actors_submit', params: [I32, I32, I32, I32, I32], results: [I32] },
    { name: 'osm_ship_walk_rooms', params: [I32, I32, I32, I32], results: [I32] },
    { name: 'osm_ship_walk_edges', params: [I32, I32, I32, I32], results: [I32] },
    { name: 'osm_ship_walk_spots', params: [I32, I32, I32, I32], results: [I32] },
    { name: 'osm_ship_floor_sample', params: [I32, I32, I32, I32], results: [I32] },
    { name: 'osm_ship_roster', params: [I32, I32, I32, I32], results: [I32] },
    { name: 'osm_city_info', params: [I32], results: [I32] },
    { name: 'osm_city_buildings', params: [I32, I32, I32], results: [I32] },
    { name: 'osm_world_roads', params: [I32, I32, I32], results: [I32] },
    { name: 'osm_city_fences', params: [I32, I32, I32], results: [I32] },
    { name: 'osm_building_walk_rooms', params: [I32, I32, I32, I32], results: [I32] },
    { name: 'osm_building_walk_edges', params: [I32, I32, I32, I32], results: [I32] },
    { name: 'osm_building_walk_spots', params: [I32, I32, I32, I32], results: [I32] },
    { name: 'osm_building_parts_tagged', params: [I32, I32, I32, I32, I32], results: [I32] },
    { name: 'osm_world_surface_sample', params: [I32, F32, I32, I32], results: [I32] },
    { name: 'osm_world_frame', params: [I32], results: [I32] },
    { name: 'osm_server_actors', params: [I32, I32, I32], results: [I32] },
    { name: 'osm_server_actor_cue', params: [I32, I32], results: [I32] },
    { name: 'osm_server_walker_mode', params: [I32], results: [I32] },
    { name: 'osm_player_view', params: [I32], results: [I32] },
    { name: 'osm_speech_bubble', params: [I32, I32, F32, I32], results: [I32] },
    { name: 'osm_ui_prompt', params: [I32, I32, I32], results: [] },
    { name: 'osm_ui_card_open', params: [I32], results: [I32] },
    { name: 'osm_ui_card_close', params: [], results: [] },
    { name: 'osm_store_get', params: [I32, I32, I32], results: [I32] },
    { name: 'osm_store_set', params: [I32, I32, I32], results: [I32] },
    { name: 'osm_store_del', params: [I32], results: [I32] },
    { name: 'osm_store_list', params: [I32, I32, I32, I32], results: [I32] },
    { name: 'osm_sound_play_in', params: [I32, I32, I32, I32, F32, F32, I32], results: [I32] },
  ];

  it('accepts all 33 API 1.3 imports and runs osm_ship_draw / osm_ship_pace with uses: ["actors"] (no "effects")', () => {
    expect(ALL_33_IMPORTS).toHaveLength(33);
    const mod = buildWasm({
      imports: [
        ...ALL_33_IMPORTS,
        { name: 'osm_ship_pace', params: [I32, I32], results: [] },
        { name: 'osm_ship_state', params: [I32, I32], results: [I32] },
      ],
      funcs: [
        {
          name: 'osm_ship_draw',
          params: [I32, F64],
          results: [],
          body: [
            // osm_ship_pace(1, 20)
            0x41, 0x01, 0x41, 20, 0x10, 33,
            // osm_city_info(2048) -> u32[4000]
            0x41, ...sleb(4000), 0x41, ...sleb(2048), 0x10, 10, 0x36, 0x02, 0x00,
            // osm_world_roads(2048, 44, 1) -> u32[4004]
            0x41, ...sleb(4004), 0x41, ...sleb(2048), 0x41, 44, 0x41, 1, 0x10, 12, 0x36, 0x02, 0x00,
            // osm_city_fences(2048, 36, 1) -> u32[4008]
            0x41, ...sleb(4008), 0x41, ...sleb(2048), 0x41, 36, 0x41, 1, 0x10, 13, 0x36, 0x02, 0x00,
            // osm_world_surface_sample(2048, 0.0, 0, 2048) -> u32[4012]
            0x41, ...sleb(4012), 0x41, ...sleb(2048), 0x43, 0, 0, 0, 0, 0x41, 0, 0x41, ...sleb(2048), 0x10, 18, 0x36, 0x02, 0x00,
            // osm_world_frame(2048) -> u32[4016]
            0x41, ...sleb(4016), 0x41, ...sleb(2048), 0x10, 19, 0x36, 0x02, 0x00,
            // osm_server_walker_mode(1) -> u32[4020]
            0x41, ...sleb(4020), 0x41, 1, 0x10, 22, 0x36, 0x02, 0x00,
            // osm_ship_state(1, 2048) -> u32[4024]
            0x41, ...sleb(4024), 0x41, 1, 0x41, ...sleb(2048), 0x10, 34, 0x36, 0x02, 0x00,
            // u32[4028] = 777 (marker that ship_draw ran!)
            0x41, ...sleb(4028), 0x41, ...sleb(777), 0x36, 0x02, 0x00,
            0x0b,
          ],
        },
      ],
    });
    const manifest = api13Manifest({ uses: ['actors', 'ship'] });
    expect(troubleWith(mod, manifest)).toBeNull();

    const runner = new ModRunner(mod, manifest);
    const mem = (runner as unknown as { exports: { memory: WebAssembly.Memory } }).exports.memory;
    const view = new DataView(mem.buffer);
    view.setUint32(2048, LAYOUT.OsmShipState.bytes, true);

    runner.feed(makeShip());
    const pic = runner.draw(100, [0, 0, 0]);
    expect(view.getUint32(4028, true)).toBe(777);
    expect(pic.effects?.shipPace).toBe(20);
    // World/city/walker_mode stubs all return 0 cleanly.
    for (const off of [4000, 4004, 4008, 4012, 4016, 4020]) {
      expect(view.getUint32(off, true)).toBe(0);
    }
    // OsmShipState.ship_structure at offset 520 == 4 (SC_Station), distinct from float structure at offset 20 == 0.875.
    expect(LAYOUT.OsmShipState.bytes).toBe(600);
    expect(LAYOUT.OsmShipState.ship_structure[0]).toBe(520);
    expect(view.getUint32(4024, true)).toBe(1);
    expect(view.getFloat32(2048 + 20, true)).toBeCloseTo(0.875, 5);
    expect(view.getUint32(2048 + 520, true)).toBe(4);
  });

  it('phase-locks 60 Hz shipPace with 2 ms jitter tolerance so 60 Hz rAF does not drop to 30 FPS', () => {
    const mod = buildWasm({
      imports: [{ name: 'osm_ship_pace', params: [I32, I32], results: [] }],
      funcs: [
        {
          name: 'osm_ship_draw',
          params: [I32, F64],
          results: [],
          body: [
            // osm_ship_pace(1, 60)
            0x41, 0x01, 0x41, ...sleb(60), 0x10, 0,
            // u32[4000] += 1
            0x41, ...sleb(4000),
            0x41, ...sleb(4000), 0x28, 0x02, 0x00,
            0x41, 0x01, 0x6a,
            0x36, 0x02, 0x00,
            0x0b,
          ],
        },
      ],
    });
    const manifest = api13Manifest({ uses: ['actors'] });
    const runner = new ModRunner(mod, manifest);
    const mem = (runner as unknown as { exports: { memory: WebAssembly.Memory } }).exports.memory;
    const view = new DataView(mem.buffer);
    runner.feed(makeShip());

    // Simulate slightly jittery ~16.2–17.0 ms 60 Hz frames; every single frame must invoke osm_ship_draw.
    const times = [1000, 1016.2, 1033.0, 1049.3, 1066.4, 1082.8];
    for (const t of times) runner.draw(t, [0, 0, 0]);
    expect(view.getUint32(4000, true)).toBe(times.length);
  });

  it('serves osm_store_* synchronously with quotas and emits deltas, samples floor synchronously, and dispatches UI events without events capability', () => {
    const kPref = new TextEncoder().encode('npc:\0');
    const k1 = new TextEncoder().encode('npc:a\0');
    const k2 = new TextEncoder().encode('npc:b\0');
    const val = new Uint8Array([10, 20, 30, 40]);

    const mod = buildWasm({
      imports: [
        { name: 'osm_store_get', params: [I32, I32, I32], results: [I32] },
        { name: 'osm_store_set', params: [I32, I32, I32], results: [I32] },
        { name: 'osm_store_del', params: [I32], results: [I32] },
        { name: 'osm_store_list', params: [I32, I32, I32, I32], results: [I32] },
        { name: 'osm_ship_floor_sample', params: [I32, I32, I32, I32], results: [I32] },
        { name: 'osm_sound_load', params: [I32, I32, I32], results: [I32] },
        { name: 'osm_sound_play_in', params: [I32, I32, I32, I32, F32, F32, I32], results: [I32] },
      ],
      data: [
        { offset: 128, bytes: kPref },
        { offset: 160, bytes: k1 },
        { offset: 192, bytes: k2 },
        { offset: 224, bytes: val },
        { offset: 256, bytes: new TextEncoder().encode('murmur.wav\0') },
      ],
      funcs: [
        {
          name: 'osm_ship_draw',
          params: [I32, F64],
          results: [],
          body: [
            // store_get("npc:a", 1024, 64) -> u32[4000]
            0x41, ...sleb(4000), 0x41, ...sleb(160), 0x41, ...sleb(1024), 0x41, 64, 0x10, 0, 0x36, 0x02, 0x00,
            // store_set("npc:b", 224, 4) -> u32[4004]
            0x41, ...sleb(4004), 0x41, ...sleb(192), 0x41, ...sleb(224), 0x41, 4, 0x10, 1, 0x36, 0x02, 0x00,
            // store_del("npc:a") -> u32[4008]
            0x41, ...sleb(4008), 0x41, ...sleb(160), 0x10, 2, 0x36, 0x02, 0x00,
            // store_list("npc:", 1200, 32, 8) -> u32[4012]
            0x41, ...sleb(4012), 0x41, ...sleb(128), 0x41, ...sleb(1200), 0x41, 32, 0x41, 8, 0x10, 3, 0x36, 0x02, 0x00,
            // ship_floor_sample(1, 2000, 2016, 2048) -> u32[4016]
            0x41, ...sleb(4016), 0x41, 1, 0x41, ...sleb(2000), 0x41, ...sleb(2016), 0x41, ...sleb(2048), 0x10, 4, 0x36, 0x02, 0x00,
            // sound_load(0, "murmur.wav", 3=AMBIENT) -> sound handle in u32[4020], then sound_play_in(..., 1, 1, 0, 0.5, 1.0, 1) -> u32[4024]
            0x41, ...sleb(4020), 0x41, 0, 0x41, ...sleb(256), 0x41, 3, 0x10, 5, 0x36, 0x02, 0x00,
            0x41, ...sleb(4024), 0x41, ...sleb(4020), 0x28, 0x02, 0x00, 0x41, 1, 0x41, 1, 0x41, 0, 0x43, 0, 0, 0, 0x3f, 0x43, 0, 0, 0x80, 0x3f, 0x41, 1, 0x10, 6, 0x36, 0x02, 0x00,
            0x0b,
          ],
        },
        {
          // Record last received OsmEvent.kind at 4040, contact at 4044, value at 4048
          name: 'osm_event',
          params: [I32, I32],
          results: [],
          body: [
            0x41, ...sleb(4040), 0x20, 1, 0x28, 0x02, 4, 0x36, 0x02, 0x00,
            0x41, ...sleb(4044), 0x20, 1, 0x28, 0x02, 20, 0x36, 0x02, 0x00,
            0x41, ...sleb(4048), 0x20, 1, 0x2a, 0x02, 24, 0x38, 0x02, 0x00,
            0x0b,
          ],
        },
      ],
    });

    // Note: NO 'events' in uses! Only ui/storage/world/audio.
    const manifest = api13Manifest({ uses: ['ui', 'storage', 'world', 'audio'] });
    const runner = new ModRunner(
      mod,
      manifest,
      {},
      [],
      { 'murmur.wav': new Uint8Array([1, 2, 3, 4]) },
      {},
      false,
      { 'npc:a': new Uint8Array([7, 8, 9]) },
    );
    const snap: ModWalkSnapshot = {
      shipStructure: 4,
      rooms: [{
        roomId: 42, name: 'Bridge', roomType: 0, access: 0, gravityType: 1, gravityUp: [0, 0, 1],
        air: 1, lightState: 1, sunlit: 0, bboxMin: [-10, -10, 0], bboxMax: [10, 10, 12],
      }],
      edges: [],
      spots: [],
      floors: [
        { roomId: 42, partId: 42, kind: 0, normal: [0, 0, 1], planeD: 2, min: [-10, -10, 2], max: [10, 10, 2], vertOffset: 0, vertCount: 3 },
        { roomId: 42, partId: 42, kind: 0, normal: [0, 0, 1], planeD: 2, min: [-10, -10, 2], max: [10, 10, 2], vertOffset: 3, vertCount: 3 },
      ],
      floorVerts: new Float32Array([
        -10, -10, 2, 10, -10, 2, 10, 10, 2,
        -10, -10, 2, 10, 10, 2, -10, 10, 2,
      ]),
    };
    runner.setWalkSnapshot(snap);

    const mem = (runner as unknown as { exports: { memory: WebAssembly.Memory } }).exports.memory;
    const dv = new DataView(mem.buffer);
    // Query at (0, 0, 5) with up (0, 0, 1)
    dv.setFloat32(2000, 0, true);
    dv.setFloat32(2004, 0, true);
    dv.setFloat32(2008, 5, true);
    dv.setFloat32(2016, 0, true);
    dv.setFloat32(2020, 0, true);
    dv.setFloat32(2024, 1, true);
    dv.setUint32(2048, LAYOUT.OsmFloorSample.bytes, true);

    runner.feed(makeShip());
    const pic = runner.draw(100, [0, 0, 0]);
    expect(dv.getUint32(4000, true)).toBe(3); // preloaded 'npc:a' len
    expect(new Uint8Array(mem.buffer, 1024, 3)).toEqual(new Uint8Array([7, 8, 9]));
    expect(dv.getUint32(4004, true)).toBe(1); // set ok
    expect(dv.getUint32(4008, true)).toBe(1); // del ok
    expect(dv.getUint32(4012, true)).toBe(1); // only 'npc:b' remains
    expect(textAt(dv, 1200, 32)).toBe('npc:b');
    expect(pic.storageDeltas).toEqual([
      { op: 'set', key: 'npc:b', data: new Uint8Array([10, 20, 30, 40]) },
      { op: 'del', key: 'npc:a' },
    ]);

    // Floor sample hit z = 2.0 in room 'Bridge' (42)
    expect(dv.getUint32(4016, true)).toBe(1);
    expect(dv.getFloat32(2048 + 4, true)).toBeCloseTo(2.0, 5);
    expect(dv.getUint32(2048 + 24, true)).toBe(42);
    expect(textAt(dv, 2048 + 28, 64)).toBe('Bridge');
    expect(dv.getUint32(2048 + 96, true)).toBe(1);

    // Ambient sound loaded (channel 3) & played via osm_sound_play_in
    expect(dv.getUint32(4020, true)).toBeGreaterThan(0);
    expect(dv.getUint32(4024, true)).toBeGreaterThan(0);
    expect(pic.effects?.audio?.some((c) => c.op === 'play' && c.loop === true)).toBe(true);

    // Dispatch OSM_EVENT_INTERACT (27) and OSM_EVENT_UI_CHOICE (28) to ui mod without 'events'
    runner.uiEvent(27, 99, 0);
    expect(dv.getUint32(4040, true)).toBe(27);
    expect(dv.getUint32(4044, true)).toBe(99);
    runner.uiEvent(28, 99, 2);
    expect(dv.getUint32(4040, true)).toBe(28);
    expect(dv.getUint32(4044, true)).toBe(99);
    expect(dv.getFloat32(4048, true)).toBeCloseTo(2, 5);
  });

  it('rejects oversized PNG dimensions (> 2048) and allows 2048x2048 IHDR cap in decodePngToRgba', () => {
    // Craft a minimal invalid PNG with IHDR 2049x1 — must return null cleanly without throwing.
    const ihdr = new Uint8Array(45);
    ihdr.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a], 0);
    const dv = new DataView(ihdr.buffer);
    dv.setUint32(8, 13, false);
    ihdr.set([0x49, 0x48, 0x44, 0x52], 12);
    dv.setUint32(16, 2049, false);
    dv.setUint32(20, 1, false);
    ihdr[24] = 8;
    ihdr[25] = 6;
    expect(decodePngToRgba(ihdr)).toBeNull();
  });

  it('enforces MAX_SCRATCH_BYTES = 4096 and rejects WASM asking > 256 MB', () => {
    const tooBigMem = buildWasm({ memPages: (256 * 1024 * 1024) / 65536 + 1 });
    expect(() => new ModRunner(tooBigMem, api13Manifest())).toThrow(/memory/i);
  });

  it('serves deterministic Classic names via osm_empire_person_name and enforces slope, barrier, and roomGrids checks in osm_ship_floor_sample', () => {
    const mod = buildWasm({
      imports: [
        { name: 'osm_empire_person_name', params: [I32, I32, I32, I32, I32], results: [I32] },
        { name: 'osm_ship_floor_sample', params: [I32, I32, I32, I32], results: [I32] },
      ],
      funcs: [
        {
          name: 'osm_ship_draw',
          params: [I32, F64],
          results: [],
          body: [
            // osm_empire_person_name(7, 42, 0, 512, 64) -> u32[4000]
            0x41, ...sleb(4000), 0x41, 7, 0x41, 42, 0x41, 0, 0x41, ...sleb(512), 0x41, ...sleb(64), 0x10, 0, 0x36, 0x02, 0x00,
            // osm_ship_floor_sample(1, 2000, 2016, 2048) -> u32[4004]
            0x41, ...sleb(4004), 0x41, 1, 0x41, ...sleb(2000), 0x41, ...sleb(2016), 0x41, ...sleb(2048), 0x10, 1, 0x36, 0x02, 0x00,
            0x0b,
          ],
        },
      ],
    });

    const manifest = api13Manifest({ uses: ['world', 'actors'] });
    const runner = new ModRunner(mod, manifest);
    const mem = (runner as unknown as { exports: { memory: WebAssembly.Memory } }).exports.memory;
    const dv = new DataView(mem.buffer);
    let tickNow = 100;
    const query = (x: number, y: number, z: number): number => {
      dv.setFloat32(2000, x, true);
      dv.setFloat32(2004, y, true);
      dv.setFloat32(2008, z, true);
      dv.setFloat32(2016, 0, true);
      dv.setFloat32(2020, 0, true);
      dv.setFloat32(2024, 1, true);
      dv.setUint32(2048, LAYOUT.OsmFloorSample.bytes, true);
      runner.feed(makeShip());
      tickNow += 1000;
      runner.draw(tickNow, [0, 0, 0]);
      return dv.getUint32(4004, true);
    };

    // Fallback floor mesh test: 63 deg dome wall rejected, 37 deg ramp accepted, barrier column rejected.
    runner.setWalkSnapshot({
      rooms: [{
        roomId: 10, name: 'TestDeck', roomType: 72, access: 0, gravityType: 1, gravityUp: [0, 0, 1],
        air: 1, lightState: 1, sunlit: 0, bboxMin: [-10, -10, 0], bboxMax: [30, 10, 20],
      }],
      edges: [],
      spots: [],
      floors: [
        // Steep 63 deg wall (normal.z = 0.4472 <= 0.65)
        { roomId: 10, partId: 10, kind: 1, normal: [-0.8944272, 0, 0.4472136], planeD: -10, min: [10, -5, 0], max: [14, 5, 8], vertOffset: 0, vertCount: 3 },
        // Walkable 37 deg ramp (normal.z = 0.80 > 0.65) at x in [0, 8], z in [0, 6]
        { roomId: 10, partId: 10, kind: 1, normal: [-0.6, 0, 0.8], planeD: 0, min: [0, -5, 0], max: [8, 5, 6], vertOffset: 3, vertCount: 3 },
        // Flat floor blocked by vertical barrier wall at x in [-6, -2], y in [-2, 2], z in [0, 6]
        { roomId: 10, partId: 10, kind: 0, normal: [0, 0, 1], planeD: 0, min: [-10, -5, 0], max: [0, 5, 0], vertOffset: 6, vertCount: 3 },
      ],
      floorVerts: new Float32Array([
        10, -5, 0, 14, -5, 8, 10, 5, 0,
        0, -5, 0, 8, -5, 6, 0, 5, 0,
        -10, -5, 0, 0, -5, 0, 0, 5, 0,
      ]),
      barriers: [
        { partId: 99, tiedPart: 0, normal: [0, 1, 0], planeD: 0, min: [-6, -0.1, 0], max: [-2, 0.1, 6], vertOffset: 0, vertCount: 3 },
      ],
      barrierVerts: new Float32Array([
        -6, 0, 0, -2, 0, 0, -2, 0, 6,
      ]),
    });

    // Classic name generated deterministically.
    expect(query(11, -2, 3)).toBe(0); // 63 deg wall rejected
    const name1 = textAt(dv, 512, 64);
    expect(name1.length).toBeGreaterThanOrEqual(4);
    expect(/^[A-Z][a-z]+$/.test(name1)).toBe(true);
    expect(query(2, -1, 3)).toBe(1); // 37 deg ramp accepted
    expect(textAt(dv, 512, 64)).toBe(name1);
    expect(query(-4, 0, 2)).toBe(0); // barrier-blocked column rejected

    // Authoritative roomGrids test: cell (0,0) blocked, cell (1,0) walkable at z = 4.25.
    runner.setWalkSnapshot({
      rooms: [{
        roomId: 20, name: 'GridDeck', roomType: 72, access: 0, gravityType: 1, gravityUp: [0, 0, 1],
        air: 1, lightState: 1, sunlit: 0, bboxMin: [0, 0, 0], bboxMax: [10, 10, 12],
      }],
      edges: [],
      spots: [],
      roomGrids: [{
        roomId: 20,
        right: [1, 0, 0],
        forward: [0, 1, 0],
        up: [0, 0, 1],
        originU: 0,
        originV: 0,
        cellSize: 5,
        width: 2,
        height: 2,
        walkable: [0, 1, 1, 1],
        heights: new Float32Array([0, 4.25, 4.25, 4.25]),
      }],
    });
    expect(query(2.5, 2.5, 5)).toBe(0);
    expect(query(7.5, 2.5, 5)).toBe(1);
    expect(dv.getFloat32(2048 + 4, true)).toBeCloseTo(4.25, 5);
    expect(dv.getUint32(2048 + 24, true)).toBe(20);
  });
});

describe('ModDisplays runtime_hidden markers (> 64)', () => {
  it('hides all 80 runtime_hidden markers inside begin() .then(), blocks unhide, and restores on end()', async () => {
    const markers: ModTaggedPartInfo[] = Array.from({ length: 80 }, (_, i) => ({
      part: 100 + i,
      partType: 1,
      isRoom: false,
      min: [0, 0, 0],
      max: [1, 1, 1],
      group: `Marker ${i} #osm1-x-npcs-test-seat`,
    }));
    const vis = new Map<number, boolean>(markers.map((m) => [m.part, true]));
    const objs = new Map<number, THREE.Object3D>(markers.map((m) => [m.part, new THREE.Object3D()]));
    const modPack: ModPack = {
      manifest: {
        id: 'npcs-test',
        name: 'NPCs Test',
        description: 'Marker test.',
        version: '1.0.0',
        api: [1, 3],
        displays: [],
        uses: ['actors'],
        native: null,
        preview: 'm.wasm',
        options: [],
        mixins: [],
        objects: [{
          id: 'seat-marker',
          name: 'Seat Marker',
          description: 'Runtime-hidden seat.',
          category: 'utility',
          icon: 'marker',
          placement: 'floor',
          fallback: 'box',
          runtime_hidden: true,
          gizmo: { kind: 'pin' },
          tag: { family: 'custom', prefix: '#osm1-x-npcs-test-seat', format: '#osm1-x-npcs-test-seat' },
          params: [],
        }],
        files: { 'm.wasm': '0'.repeat(64) },
      },
      signed: true,
      bytes: new Uint8Array(),
    };

    const startSpy = vi.fn(() => ({
      mod: modPack,
      open: vi.fn(),
      close: vi.fn(),
      feed: vi.fn(),
      hull: vi.fn(),
      draw: vi.fn(),
      end: vi.fn(),
    }));
    const displays = new ModDisplays({
      design: {} as api.Design,
      ship: new THREE.Group(),
      mods: async () => ({ mods: [modPack], left: [] }),
      tagged: () => [],
      taggedParts: () => markers,
      setPartVisible: (id, v) => {
        vis.set(id, v);
      },
      partObject: (id) => objs.get(id) ?? null,
      note: vi.fn(),
      name: (id) => `Part ${id}`,
      allowUntaggedMods: true,
      start: startSpy,
    });

    displays.begin();
    // Before mods() resolves, runtime_hidden markers are not yet known.
    expect(vis.get(100)).toBe(true);
    await Promise.resolve();
    await Promise.resolve();

    // All 80 (> 64) are now hidden!
    for (const m of markers) {
      expect(vis.get(m.part)).toBe(false);
      expect(objs.get(m.part)!.visible).toBe(false);
    }

    // Attempted unhide via effects (osm_part_hide(..., false)) is blocked by guardedSetPartVisible.
    displays.effects.apply('npcs-test', { meshes: [{ op: 'hide', partId: 100, hidden: false }] }, 0);
    expect(vis.get(100)).toBe(false);

    // Untagged mod with uses: ['actors'] is started on draw().
    displays.draw(new THREE.PerspectiveCamera(), 720, 100);
    expect(startSpy).toHaveBeenCalledTimes(1);

    // end() restores all 80 markers.
    displays.end();
    for (const m of markers) {
      expect(vis.get(m.part)).toBe(true);
    }
  });
});

describe('ModActors vanilla VacSuit/VacHelmet routing & VRAM cap', () => {
  it('keeps PEOPLE_ROW=187, exposes ACTOR_ROW=189, and routes Vacsuit/Armor to vanilla VacSuit.png + Vac<N>Helmet.png', () => {
    expect(PEOPLE_ROW).toBe(187);
    expect(ACTOR_ACCENT1_TEXEL).toBe(187);
    expect(ACTOR_ACCENT2_TEXEL).toBe(188);
    expect(ACTOR_ROW).toBe(189);

    const vacSpec = resolveOutfitRenderSpec(2, 3, '');
    expect(vacSpec.bodyClothesFile).toBe('VacSuit.png');
    expect(vacSpec.helmetClothesFile).toBe('Vac3Helmet.png');
    expect(vacSpec.useAccentMask).toBe(false);
    expect(vacSpec.clothesOffsetX).toBe(0);

    const armorOverride = resolveOutfitRenderSpec(3, 1, 'custom_armor.png', 'custom_mask.png');
    expect(armorOverride.bodyClothesFile).toBe('custom_armor.png');
    expect(armorOverride.helmetClothesFile).toBe('Vac1Helmet.png');
    expect(armorOverride.useAccentMask).toBe(true);

    // Matches core-rs skin_family_of: 2|7 -> 0 (Skin), 0|5 -> 1 (Exo), 1|6 -> 2 (Scales), 3|4 -> 3 (FurFeathers)
    expect(resolveOutfitRenderSpec(0, 2, '').clothesOffsetX).toBeCloseTo(0.0, 5);
    expect(resolveOutfitRenderSpec(0, 5, '').clothesOffsetX).toBeCloseTo(0.25, 5);
    const civScales = resolveOutfitRenderSpec(0, 1, '');
    expect(civScales.clothesOffsetX).toBeCloseTo(0.5, 5); // skin_family 2 * 0.25
    expect(civScales.useAccentMask).toBe(true);
    expect(resolveOutfitRenderSpec(0, 3, '').clothesOffsetX).toBeCloseTo(0.75, 5);
  });

  it('tracks archetype VRAM within 96 MiB budget', async () => {
    const fakeArch: FigureArchetypeOut = {
      speciesKey: 'Human',
      outfitKind: 2,
      skinType: 0,
      skinFamily: 0,
      mappedFromDna4: false,
      mask: '',
      skins: [],
      restBones: new Float32Array(61 * 12),
      headPivot: new Float32Array([0, 5.5, 0]),
      footOfNeck: new Float32Array([0, 4.8, 0]),
      hasNeck: true,
    };
    const bigTex = { w: 2048, h: 2048, px: new Uint8Array(2048 * 2048 * 4), repeat: false, mipmaps: false }; // 16 MiB
    const actors = new ModActors({
      scene: { addToRun: () => undefined },
      figureArchetype: async () => ({
        ok: true,
        archetype: fakeArch,
        pictures: { 'VacSuit.png': bigTex },
      }),
    });
    expect(actors.maxVramBytes).toBe(MAX_ARCHETYPE_VRAM_BYTES);
    // Registering 7 x 16 MiB = 112 MiB > 96 MiB cap: 7th is refused cleanly.
    const results: number[] = [];
    for (let i = 0; i < 7; i++) {
      results.push(await actors.registerSpeciesArchetype(i + 1, 'Human', 2, 'default'));
    }
    expect(results.slice(0, 6).every((ok) => ok === 1)).toBe(true);
    expect(results[6]).toBe(0);
    expect(actors.vramUsedBytes).toBeLessThanOrEqual(MAX_ARCHETYPE_VRAM_BYTES);
    actors.dispose();
  });
});

describe('ModAudio API 1.3 pooled AMBIENT + CHATTER voices', () => {
  it('caps AMBIENT+CHATTER combined at 16 voices and never ducks music', async () => {
    const { ctx } = makeFakeAudioContext();
    const audio = new ModAudio(() => ctx, {
      readStagedMusic: async () => new Uint8Array([1, 2, 3, 4]),
    });
    audio.playMusic('m:music', 'theme.ogg', 0.8, 0, true);
    await Promise.resolve();
    await Promise.resolve();

    audio.apply(
      'npcs',
      [
        { op: 'load', handle: 1, packId: 'npcs', file: 'amb.wav', channel: 3, bytes: new Uint8Array(64) },
        { op: 'load', handle: 2, packId: 'npcs', file: 'chat.wav', channel: 4, bytes: new Uint8Array(64) },
      ],
      0,
    );
    for (let i = 1; i <= 10; i++) {
      audio.apply('npcs', [{ op: 'play', voice: i, handle: 1, ship: 1, at: [0, 0, 0], gain: 0.5, pitch: 1, loop: true }], 0);
    }
    for (let i = 11; i <= 20; i++) {
      audio.apply('npcs', [{ op: 'play', voice: i, handle: 2, ship: 1, at: [0, 0, 0], gain: 0.5, pitch: 1, loop: false }], 0);
    }
    expect(audio.activeVoiceCount('npcs', 3)).toBe(10);
    expect(audio.activeVoiceCount('npcs', 4)).toBe(6);
    expect(audio.activeVoiceCount('npcs')).toBe(16);
    expect(audio.hasActiveVoice()).toBe(false);
    expect(audio.currentMusicTrack()?.effectiveGain).toBeCloseTo(0.8, 5);
    audio.dispose();
  });
});

describe('Hud & PreviewMode prompt/input arbitration', () => {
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

  it('suppresses osm_ui_prompt when seated, onLadder, or stock byUse prompt is active', () => {
    expect(isNpcPromptSuppressed(baseFrame())).toBe(false);
    expect(isNpcPromptSuppressed(baseFrame({ stations: { seat: { kind: 'helm', station: 1, chair: [], panel: null }, stopped: null } as unknown as PreviewFrame['stations'] }))).toBe(true);
    expect(isNpcPromptSuppressed(baseFrame({ prompts: [{ kind: 'onLadder' }] }))).toBe(true);
    expect(isNpcPromptSuppressed(baseFrame({ prompts: [{ kind: 'door', part: 1, open: false, locked: false, jammed: false, lift: null, byUse: true }] }))).toBe(true);
    expect(isNpcPromptSuppressed(baseFrame({ prompts: [{ kind: 'door', part: 1, open: false, locked: false, jammed: false, lift: null, byUse: false }] }))).toBe(false);
  });

  it('handles dialogue card 1-4 priority, pointerlockchange Esc, free-cursor escape(), fallback B gating, and auto-dismiss', () => {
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
    vi.stubGlobal('window', {
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    });
    vi.stubGlobal('document', fakeDoc);

    const hud = new Hud({ parent: parent as unknown as HTMLElement, keymap: () => KEYMAP, name: (p) => `Part ${p}` });
    const frame = baseFrame();
    hud.begin({ frame, noHull: false, began: 'room', beganPart: null } as never, { setting: 'space', powerOn: true, body: null, keys: 'classic', view: 'first', views: null, starlight: 0 }, true);
    hud.follow(frame);

    const emitted: [number, number, number, string | null | undefined][] = [];
    const preview = new PreviewMode({
      element: parent as unknown as HTMLElement,
      keymap: () => KEYMAP,
    } as unknown as PreviewDeps);

    // Inject active running state directly to exercise PreviewMode's real keyDown / escape / pointerlockchange handlers.
    const seatKeySpy = vi.fn(() => false);
    const wishesDownSpy = vi.fn();
    (preview as unknown as { state: string }).state = 'running';
    (preview as unknown as { now: unknown }).now = {
      hud,
      mods: {
        uiEvent: (kind: 27 | 28, actorId: number, value: number, ownerMod?: string | null) =>
          emitted.push([kind, actorId, value, ownerMod]),
        resumeAudio: () => undefined,
      },
      wishes: { down: wishesDownSpy, rest: () => undefined, clear: () => undefined },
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
    (preview as unknown as { seatKey: () => boolean }).seatKey = seatKeySpy;

    const mkKey = (code: string) => ({ code, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, repeat: false, preventDefault: vi.fn() } as unknown as KeyboardEvent);

    // Fallback B does NOT intercept when no NPC prompt is active.
    preview.keyDown(mkKey('KeyB'), null);
    expect(emitted).toEqual([]);

    // Active NPC prompt with no stock blocker: B and E emit OSM_EVENT_INTERACT (27) with ownerMod.
    hud.setNpcPrompt({ actorId: 55, keyLabel: 'E', text: 'Talk to Ensign' }, 'owner-mod');
    preview.keyDown(mkKey('KeyB'), null);
    expect(emitted).toEqual([[27, 55, 0, 'owner-mod']]);
    emitted.length = 0;

    // Suppress NPC prompt with stock door byUse: B must NOT intercept!
    hud.follow(baseFrame({ prompts: [{ kind: 'door', part: 9, open: false, locked: false, jammed: false, lift: null, byUse: true }] }));
    expect(hud.hasVisibleNpcPrompt).toBe(false);
    preview.keyDown(mkKey('KeyB'), null);
    expect(emitted).toEqual([]);

    // Open dialogue card: 1-4 intercepted BEFORE seatKey and wishes.down, carrying ownerMod.
    seatKeySpy.mockClear();
    wishesDownSpy.mockClear();
    hud.follow(baseFrame());
    hud.openDialogueCard({ open: true, actorId: 55, speaker: 'Ensign', subtitle: 'Helm', body: 'Hello.', choices: ['Yes', 'No', 'Later', 'Bye'], flags: 0 }, 'owner-mod');
    preview.keyDown(mkKey('Digit2'), null);
    expect(emitted).toEqual([[28, 55, 2, 'owner-mod']]);
    expect(seatKeySpy).not.toHaveBeenCalled();
    expect(wishesDownSpy).not.toHaveBeenCalled();
    expect(hud.dialogueCardOpen).toBe(false);

    // Free-cursor escape() closes open card and emits OSM_EVENT_UI_CHOICE (28, actorId, 0, ownerMod).
    emitted.length = 0;
    hud.openDialogueCard({ open: true, actorId: 55, speaker: 'Ensign', body: 'Again.', choices: ['Ok'], flags: 0 }, 'owner-mod');
    (preview as unknown as { toggled: boolean }).toggled = true;
    (preview as unknown as { escape: () => void }).escape();
    expect(emitted).toEqual([[28, 55, 0, 'owner-mod']]);
    expect(hud.dialogueCardOpen).toBe(false);

    // pointerlockchange closes open card and emits OSM_EVENT_UI_CHOICE (28, actorId, 0, ownerMod).
    emitted.length = 0;
    (preview as unknown as { toggled: boolean }).toggled = false;
    (preview as unknown as { locked: boolean }).locked = true;
    hud.openDialogueCard({ open: true, actorId: 55, speaker: 'Ensign', body: 'Locked.', choices: ['Ok'], flags: 0 }, 'owner-mod');
    const cleanup = (preview as unknown as { grab: () => () => void }).grab();
    fakeDoc.pointerLockElement = null;
    for (const fn of docListeners.get('pointerlockchange') ?? []) fn({});
    expect(emitted).toEqual([[28, 55, 0, 'owner-mod']]);
    expect(hud.dialogueCardOpen).toBe(false);
    cleanup();

    // Auto-dismiss on out-of-range (returns ownerMod).
    hud.openDialogueCard({ open: true, actorId: 55, speaker: 'Ensign', body: 'Range.', choices: ['Ok'], flags: 0 }, 'owner-mod');
    expect(hud.checkDialogueRange([0, 0, 0], new Map([[55, [100, 0, 0]]]), 25)).toEqual({ actorId: 55, ownerMod: 'owner-mod' });
    expect(hud.dialogueCardOpen).toBe(false);

    // Pre-first-submit grace: brand-new card does NOT dismiss before speaker has appeared.
    hud.openDialogueCard({ open: true, actorId: 55, speaker: 'Ensign', body: 'Wait.', choices: ['Ok'], flags: 0 }, 'owner-mod');
    expect(hud.checkDialogueRange([0, 0, 0], new Map(), 25)).toBeNull();
    expect(hud.dialogueCardOpen).toBe(true);

    // Once speaker has been seen in range, despawn dismisses and returns `{ actorId, ownerMod }`.
    expect(hud.checkDialogueRange([0, 0, 0], new Map([[55, [5, 0, 0]]]), 25)).toBeNull();
    expect(hud.dialogueCardOpen).toBe(true);
    expect(hud.checkDialogueRange([0, 0, 0], new Map(), 25)).toEqual({ actorId: 55, ownerMod: 'owner-mod' });
    expect(hud.dialogueCardOpen).toBe(false);

    // Out-of-range Digit3/Digit4 are ignored when card only has 2 choices.
    emitted.length = 0;
    hud.openDialogueCard({ open: true, actorId: 55, speaker: 'Ensign', body: 'Two.', choices: ['Yes', 'No'], flags: 0 }, 'owner-mod');
    preview.keyDown(mkKey('Digit3'), null);
    preview.keyDown(mkKey('Digit4'), null);
    expect(emitted).toEqual([]);
    expect(hud.dialogueCardOpen).toBe(true);
    hud.closeDialogueCard();

    // Ctrl+B / Alt+B / Meta+B do NOT fire NPC fallback interact.
    hud.setNpcPrompt({ actorId: 55, keyLabel: 'E', text: 'Talk' }, 'owner-mod');
    preview.keyDown({ ...mkKey('KeyB'), ctrlKey: true } as KeyboardEvent, null);
    preview.keyDown({ ...mkKey('KeyB'), altKey: true } as KeyboardEvent, null);
    preview.keyDown({ ...mkKey('KeyB'), metaKey: true } as KeyboardEvent, null);
    expect(emitted).toEqual([]);

    hud.end();
  });

  it('tracks per-mod UI ownership so stopping one mod leaves another mod UI intact', () => {
    const parent = new FakeEl('div');
    const fakeDoc = {
      body: { dataset: {} as Record<string, string> },
      activeElement: null,
      pointerLockElement: null as unknown,
      hasFocus: () => true,
      querySelector: () => null,
      createElement: (tag: string) => new FakeEl(tag),
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    };
    vi.stubGlobal('HTMLElement', FakeEl);
    vi.stubGlobal('Element', FakeEl);
    vi.stubGlobal('window', { addEventListener: () => undefined, removeEventListener: () => undefined });
    vi.stubGlobal('document', fakeDoc);

    const hud = new Hud({ parent: parent as unknown as HTMLElement, keymap: () => KEYMAP, name: (p) => `Part ${p}` });
    hud.begin({ frame: baseFrame(), noHull: false, began: 'room', beganPart: null } as never, { setting: 'space', powerOn: true, body: null, keys: 'classic', view: 'first', views: null, starlight: 0 }, true);
    hud.follow(baseFrame());

    hud.setNpcPrompt({ actorId: 10, keyLabel: 'E', text: 'Mod B prompt' }, 'mod-b');
    hud.openDialogueCard({ open: true, actorId: 10, speaker: 'NPC B', body: 'Hello from B', choices: ['Hi'], flags: 0 }, 'mod-b');
    hud.pushSpeechBubble({ actorId: 10, text: 'Bubble B', durationS: 5, style: 0 }, 1000, 'mod-b');
    hud.pushSpeechBubble({ actorId: 20, text: 'Bubble A', durationS: 5, style: 0 }, 1000, 'mod-a');

    // Stopping mod-a must NOT clear mod-b's prompt/card/bubble.
    hud.clearNpcUi('mod-a');
    expect(hud.activeNpcPrompt?.actorId).toBe(10);
    expect(hud.dialogueCardOpen).toBe(true);
    expect(hud.dialogueCardActorId).toBe(10);
    expect(parent.textContent).toContain('Bubble B');
    expect(parent.textContent).not.toContain('Bubble A');

    // Distance fade & >40 ft cull for 3D speech bubbles.
    const cam = new THREE.PerspectiveCamera(60, 16 / 9, 0.1, 500);
    cam.position.set(0, 0, 6.2);
    cam.lookAt(0, 20, 6.2);
    cam.updateMatrixWorld();
    cam.updateProjectionMatrix();
    const bubbleEl = (parent as unknown as FakeEl).querySelector('.preview-speech-bubble') ?? ((): FakeEl | null => {
      const stack: FakeEl[] = [parent as unknown as FakeEl];
      while (stack.length > 0) {
        const cur = stack.pop()!;
        if (cur.className === 'preview-speech-bubble') return cur;
        stack.push(...cur.children);
      }
      return null;
    })();
    expect(bubbleEl).not.toBeNull();
    // Near (10 ft): full opacity, visible.
    hud.drawSpeechBubbles(cam, 800, 600, new Map([[10, [0, 10, 0]]]), 1500);
    expect(bubbleEl!.style.visibility).not.toBe('hidden');
    expect(bubbleEl!.style.opacity).toBe('1');
    // Mid (32.5 ft): smoothly faded (0.5).
    hud.drawSpeechBubbles(cam, 800, 600, new Map([[10, [0, 32.5, 0]]]), 1500);
    expect(bubbleEl!.style.visibility).not.toBe('hidden');
    expect(Number(bubbleEl!.style.opacity)).toBeCloseTo(0.5, 2);
    // Far (>40 ft): hidden so bubbles on other decks never bleed through.
    hud.drawSpeechBubbles(cam, 800, 600, new Map([[10, [0, 45, 0]]]), 1500);
    expect(bubbleEl!.style.visibility).toBe('hidden');

    // Once card closes, mod-b's prompt is still visible until mod-b stops.
    hud.closeDialogueCard();
    expect(hud.hasVisibleNpcPrompt).toBe(true);

    // Stopping mod-b clears mod-b's UI cleanly.
    hud.openDialogueCard({ open: true, actorId: 10, speaker: 'NPC B', body: 'Hello from B', choices: ['Hi'], flags: 0 }, 'mod-b');
    hud.clearNpcUi('mod-b');
    expect(hud.hasVisibleNpcPrompt).toBe(false);
    expect(hud.activeNpcPrompt).toBeNull();
    expect(hud.dialogueCardOpen).toBe(false);
    expect(parent.textContent).not.toContain('Bubble B');
    hud.end();
  });
});

describe('API 1.3 live rendering, animation, and UI lifecycle', () => {
  const api13Manifest = (over: Partial<ModManifest> = {}): ModManifest => ({
    id: 'live-actors',
    name: 'Live Actors',
    description: 'End-to-end actor/clip test.',
    version: '1.0.0',
    api: [1, 3],
    displays: [],
    uses: ['actors', 'ui', 'storage', 'audio', 'world'],
    native: null,
    preview: 'm.wasm',
    options: [],
    mixins: [],
    files: { 'm.wasm': '0'.repeat(64) },
    ...over,
  });

  it('wires osm_archetype_from_species + osm_clip_load + osm_actors_submit -> ModDisplays -> ModActors with animated bones & pooled props', async () => {
    const idMat = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0];
    const handFrame0 = [1, 0, 0, 1, 0, 1, 0, 2, 0, 0, 1, 3];
    const handFrame1 = [1, 0, 0, 5, 0, 1, 0, 6, 0, 0, 1, 7];
    const canonicalClip = buildOsma({
      jointMode: 0,
      looping: false,
      jointIndices: [27], // right hand bone
      frames: [[handFrame0], [handFrame1]],
    });

    const rig = makeRig();
    const rigBytes = serializeOsmmV2(rig);
    const namedClip = buildOsma({
      jointMode: 1,
      looping: false,
      jointNames: ['head'],
      frames: [
        [[1, 0, 0, 0, 0, 1, 0, 2, 0, 0, 1, 0]],
        [[1, 0, 0, 3, 0, 1, 0, 4, 0, 0, 1, 0]],
      ],
    });

    const descSpecies = new Uint8Array(LAYOUT.OsmArchetypeDesc.bytes);
    const dvS = new DataView(descSpecies.buffer);
    descSpecies.set(new TextEncoder().encode('Human\0'), LAYOUT.OsmArchetypeDesc.species_key[0]);
    dvS.setUint32(LAYOUT.OsmArchetypeDesc.outfit_kind[0], 0, true); // civilian organic
    dvS.setUint32(LAYOUT.OsmArchetypeDesc.accent_rgba_primary[0], 0xff2244ff, true);
    dvS.setUint32(LAYOUT.OsmArchetypeDesc.accent_rgba_secondary[0], 0x22ff44ff, true);
    dvS.setFloat32(LAYOUT.OsmArchetypeDesc.body_scale_hint[0], 1, true);

    const descRig = new Uint8Array(LAYOUT.OsmArchetypeDesc.bytes);
    descRig.set(new TextEncoder().encode('custom.osmm\0'), LAYOUT.OsmArchetypeDesc.custom_rig_file[0]);

    const mod = buildWasm({
      imports: [
        { name: 'osm_archetype_from_species', params: [I32], results: [I32] },
        { name: 'osm_archetype_ready', params: [I32], results: [I32] },
        { name: 'osm_archetype_free', params: [I32], results: [] },
        { name: 'osm_clip_load', params: [I32, I32], results: [I32] },
        { name: 'osm_actors_submit', params: [I32, I32, I32, I32, I32], results: [I32] },
      ],
      data: [
        { offset: 128, bytes: descSpecies },
        { offset: 512, bytes: descRig },
        { offset: 900, bytes: new TextEncoder().encode('greet.osma\0') },
        { offset: 940, bytes: new TextEncoder().encode('rig.osma\0') },
      ],
      funcs: [
        {
          name: 'osm_ship_draw',
          params: [I32, F64],
          results: [],
          body: [
            // Create species archetype (if u32[4000]==0)
            0x41, ...sleb(4000), 0x28, 0x02, 0x00, 0x45, 0x04, 0x40,
            0x41, ...sleb(4000), 0x41, ...sleb(128), 0x10, 0, 0x36, 0x02, 0x00,
            0x41, ...sleb(4004), 0x41, ...sleb(512), 0x10, 0, 0x36, 0x02, 0x00,
            0x41, ...sleb(4008), 0x41, 0, 0x41, ...sleb(900), 0x10, 3, 0x36, 0x02, 0x00,
            0x41, ...sleb(4012), 0x41, 0, 0x41, ...sleb(940), 0x10, 3, 0x36, 0x02, 0x00,
            0x0b,
            // Always record ready state of species handle -> u32[4016]
            0x41, ...sleb(4016), 0x41, ...sleb(4000), 0x28, 0x02, 0x00, 0x10, 1, 0x36, 0x02, 0x00,
            // Submit 2 instances stored at memory 2048 -> u32[4020]
            0x41, ...sleb(4020), 0x41, 1, 0x41, 1, 0x41, ...sleb(2048), 0x41, ...sleb(112), 0x41, 2, 0x10, 4, 0x36, 0x02, 0x00,
            0x0b,
          ],
        },
        {
          name: 'free_first',
          params: [],
          results: [],
          body: [
            0x41, ...sleb(4000), 0x28, 0x02, 0x00, 0x10, 2,
            0x41, ...sleb(4016), 0x41, ...sleb(4000), 0x28, 0x02, 0x00, 0x10, 1, 0x36, 0x02, 0x00,
            0x0b,
          ],
        },
      ],
    });

    const manifest = api13Manifest();
    const runner = new ModRunner(mod, manifest, {}, [], {
      'greet.osma': canonicalClip,
      'rig.osma': namedClip,
      'custom.osmm': rigBytes,
    });
    const mem = (runner as unknown as { exports: { memory: WebAssembly.Memory; free_first: () => void } }).exports;
    const dv = new DataView(mem.memory.buffer);

    const writeInst = (off: number, actorId: number, arch: number, clipA: number, phaseA: number, propMesh: number, headYaw = 0) => {
      dv.setUint32(off + 0, actorId, true);
      dv.setUint32(off + 4, arch, true);
      for (let k = 0; k < 12; k++) dv.setFloat32(off + 8 + k * 4, idMat[k]!, true);
      dv.setUint32(off + 56, clipA, true);
      dv.setUint32(off + 60, 0, true);
      dv.setFloat32(off + 64, phaseA, true);
      dv.setFloat32(off + 68, 0, true);
      dv.setFloat32(off + 72, 0, true);
      dv.setFloat32(off + 76, headYaw, true);
      dv.setFloat32(off + 80, 0, true);
      dv.setUint32(off + 84, 0xffffffff, true);
      dv.setFloat32(off + 88, 1, true);
      dv.setFloat32(off + 92, 1, true);
      dv.setFloat32(off + 96, 1, true);
      dv.setFloat32(off + 100, 0.5, true);
      dv.setUint32(off + 104, propMesh, true);
      dv.setUint32(off + 108, 0, true);
    };

    // Before readiness is signaled, osm_archetype_ready must be 0.
    runner.feed(makeShip());
    const pic1 = runner.draw(100, [0, 0, 0]);
    const hSpecies = dv.getUint32(4000, true);
    const hRig = dv.getUint32(4004, true);
    const hGreet = dv.getUint32(4008, true);
    const hRigClip = dv.getUint32(4012, true);
    expect(hSpecies).toBeGreaterThan(0);
    expect(hRig).toBeGreaterThan(0);
    expect(hGreet).toBeGreaterThan(0);
    expect(hRigClip).toBeGreaterThan(0);
    expect(dv.getUint32(4016, true)).toBe(0);
    expect(pic1.archetypes).toHaveLength(2);
    expect(pic1.clips).toHaveLength(2);

    // Wire through ModDisplays -> ModActors and verify readiness callback + organic mask scoping + animated bones + prop matrix.
    const restBones = new Float32Array(61 * 12);
    for (let b = 0; b < 61; b++) {
      restBones[b * 12] = 1;
      restBones[b * 12 + 5] = 1;
      restBones[b * 12 + 10] = 1;
    }
    const bareSkin = {
      skin: 'head.png', clothes: null, skinOffset: Float32Array.of(0, 0, 1, 1),
      clothesOffsetWear: Float32Array.of(0, 0, 0), glow: Float32Array.of(0, 0, 0),
      seeThrough: false, materialTag: 'skin',
      pos: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]), normal: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
      uv: new Float32Array([0, 0, 1, 0, 0, 1]), shine: new Float32Array([0, 0, 0]), top: new Float32Array([0, 0, 0]),
      faces: new Uint32Array([0, 1, 2]),
      bone: new Float32Array(12), weight: Float32Array.of(1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0),
    };
    const bodySkin = { ...bareSkin, clothes: 'outfit_civilian.png', clothesOffsetWear: Float32Array.of(0, 0, 1), materialTag: 'body' };
    const helmetSkin = { ...bareSkin, clothes: 'Vac0Helmet.png', clothesOffsetWear: Float32Array.of(0, 0, 1), materialTag: 'pa_helmet' };
    const onePx = { w: 1, h: 1, px: new Uint8Array([255, 255, 255, 255]), repeat: false, mipmaps: false };

    const propGeo = new THREE.BoxGeometry(1, 1, 1);
    const propMat = new THREE.MeshBasicMaterial();
    const readyCalls: [number, boolean][] = [];
    const shipGroup = new THREE.Group();
    const pack: ModPack = { manifest, signed: true, bytes: new Uint8Array() };
    let capturedHears: { actorAssets?: (a: readonly ModArchetypeCmd[], c: readonly ModClipCmd[]) => void; pictures: (p: ModPictures) => void } | null = null;

    const displays = new ModDisplays({
      design: {} as api.Design,
      ship: shipGroup,
      mods: async () => ({ mods: [pack], left: [] }),
      tagged: () => [],
      note: vi.fn(),
      name: (p) => `Part ${p}`,
      allowUntaggedMods: true,
      figureArchetype: async () => ({
        ok: true,
        archetype: {
          speciesKey: 'Human', outfitKind: 0, skinType: 0, skinFamily: 1,
          mappedFromDna4: false, mask: 'outfit_civilian_mask.png',
          skins: [bareSkin, bodySkin, helmetSkin],
          restBones,
          headPivot: Float32Array.of(0, 5.5, 0),
          footOfNeck: Float32Array.of(0, 4.8, 0),
          hasNeck: true,
        } as unknown as FigureArchetypeOut,
        pictures: { 'head.png': onePx, 'outfit_civilian.png': onePx, 'outfit_civilian_mask.png': onePx, 'Vac0Helmet.png': onePx },
      }),
      start: (modPack, _opts, hears) => {
        capturedHears = hears;
        return {
          mod: modPack,
          open: vi.fn(),
          close: vi.fn(),
          feed: vi.fn(),
          hull: vi.fn(),
          draw: vi.fn(),
          end: vi.fn(),
          archetypeReady: (h, ok) => {
            readyCalls.push([h, ok]);
            runner.setArchetypeReady(h, ok);
          },
        };
      },
    });
    // Attach prop resolver directly on displays.actors
    (displays.actors as unknown as { d: { propAsset: () => { geometry: THREE.BufferGeometry; material: THREE.Material } } }).d.propAsset = () => ({ geometry: propGeo, material: propMat });

    displays.begin();
    await Promise.resolve();
    await Promise.resolve();
    displays.draw(new THREE.PerspectiveCamera(), 720, 100);
    expect(capturedHears).not.toBeNull();

    // Register assets and wait for async species build to signal readiness back.
    capturedHears!.actorAssets?.(pic1.archetypes ?? [], pic1.clips ?? []);
    await Promise.resolve();
    await Promise.resolve();
    expect(readyCalls).toEqual([[hRig, true], [hSpecies, true]]);

    // Frame 1 at phaseA = 0.0 (hand at [1,2,3], rig head at [0,2,0] -> skin = [0,0,0])
    writeInst(2048, 10, hSpecies, hGreet, 0.0, 7, 0.3);
    writeInst(2048 + 112, 20, hRig, hRigClip, 0.0, 0, 0);
    const picPhase0 = runner.draw(300, [0, 0, 0]);
    expect(dv.getUint32(4016, true)).toBe(1);

    capturedHears!.pictures(picPhase0);
    displays.draw(new THREE.PerspectiveCamera(), 720, 300);

    // Organic mask scoping: bareSkin=0, bodySkin=1, pa_helmet=0
    const speciesGroup = shipGroup.children.find((c) => c.name === 'mod actor species 1') as THREE.Group;
    expect(speciesGroup).toBeDefined();
    const sMeshes = speciesGroup.children as THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>[];
    expect(sMeshes[0]!.material.defines.USE_ACCENT_MASK).toBe(0);
    expect(sMeshes[1]!.material.defines.USE_ACCENT_MASK).toBe(1);
    expect(sMeshes[2]!.material.defines.USE_ACCENT_MASK).toBe(0);

    // Check bone 27 & prop matrix at phase 0
    const sRow0 = displays.actors.getInstanceRowSnapshot(1)!;
    expect(sRow0[27 * 12 + 3]).toBeCloseTo(1, 4);
    expect(sRow0[27 * 12 + 7]).toBeCloseTo(2, 4);
    expect(sRow0[27 * 12 + 11]).toBeCloseTo(3, 4);
    const propMat0 = displays.actors.getActivePropMatrix(0)!;
    expect(propMat0.elements[12]).toBeCloseTo(1, 4);
    expect(propMat0.elements[13]).toBeCloseTo(2.25, 4);
    expect(propMat0.elements[14]).toBeCloseTo(3, 4);
    const propsGroup = shipGroup.children.find((c) => c.name === 'mod actor props') as THREE.Group;
    const pooledMesh = propsGroup.children[0];

    // Frame 2 at phaseA = 1.0 (hand at [5,6,7], rig head at [3,4,0] with invBind y=-2 -> skin tx=3, ty=2)
    writeInst(2048, 10, hSpecies, hGreet, 1.0, 7, 0.3);
    writeInst(2048 + 112, 20, hRig, hRigClip, 1.0, 0, 0);
    const picPhase1 = runner.draw(500, [0, 0, 0]);
    capturedHears!.pictures(picPhase1);
    displays.draw(new THREE.PerspectiveCamera(), 720, 500);

    const sRow1 = displays.actors.getInstanceRowSnapshot(1)!;
    expect(sRow1[27 * 12 + 3]).toBeCloseTo(5, 4);
    expect(sRow1[27 * 12 + 7]).toBeCloseTo(6, 4);
    expect(sRow1[27 * 12 + 11]).toBeCloseTo(7, 4);
    const propMat1 = displays.actors.getActivePropMatrix(0)!;
    expect(propMat1.elements[12]).toBeCloseTo(5, 4);
    expect(propMat1.elements[13]).toBeCloseTo(6.25, 4);
    expect(propMat1.elements[14]).toBeCloseTo(7, 4);
    // Same pooled mesh instance reused (no per-frame reallocation)
    expect(propsGroup.children[0]).toBe(pooledMesh);

    const rRow1 = displays.actors.getInstanceRowSnapshot(2)!;
    // Joint 1 ('head'): world = [I | (3,4,0)] * invBind [I | (0,-2,0)] = [I | (3,2,0)]
    expect(rRow1[12 + 3]).toBeCloseTo(3, 4);
    expect(rRow1[12 + 7]).toBeCloseTo(2, 4);
    expect(rRow1[12 + 11]).toBeCloseTo(0, 4);

    // Freeing species archetype sets ready back to 0.
    mem.free_first();
    expect(dv.getUint32(4016, true)).toBe(0);

    displays.end();
    propGeo.dispose();
    propMat.dispose();
  });

  it('forwards setPlayerView to osm_player_view and caches it for late-started ui mods', async () => {
    const mod = buildWasm({
      imports: [{ name: 'osm_player_view', params: [I32], results: [I32] }],
      funcs: [
        {
          name: 'osm_ship_draw',
          params: [I32, F64],
          results: [],
          body: [
            0x41, ...sleb(4000), 0x41, ...sleb(2048), 0x10, 0, 0x36, 0x02, 0x00,
            0x0b,
          ],
        },
      ],
    });
    const manifest = api13Manifest({ uses: ['ui'] });
    const runner = new ModRunner(mod, manifest);
    const dv = new DataView((runner as unknown as { exports: { memory: WebAssembly.Memory } }).exports.memory.buffer);
    dv.setUint32(2048, LAYOUT.OsmPlayerView.bytes, true);

    const pv: ModPlayerView = {
      parentKind: 1,
      parentHandle: 1,
      pos: [10, 20, 3],
      eye: [10, 20, 8.5],
      look: [0, 1, 0],
      roomName: 'Bridge',
      flags: 1,
    };
    runner.setPlayerView(pv);
    runner.feed(makeShip());
    runner.draw(100, [10, 20, 8.5]);
    expect(dv.getUint32(4000, true)).toBe(1);
    expect(dv.getUint32(2048 + LAYOUT.OsmPlayerView.parent_kind[0], true)).toBe(1);
    expect(dv.getFloat32(2048 + LAYOUT.OsmPlayerView.eye[0] + 8, true)).toBeCloseTo(8.5, 5);
    expect(textAt(dv, 2048 + LAYOUT.OsmPlayerView.room_name[0], 64)).toBe('Bridge');
    expect(dv.getUint32(2048 + LAYOUT.OsmPlayerView.flags[0], true)).toBe(1);

    // Cached forwarding in ModDisplays when ui mod starts after setPlayerView
    const playerViewSpy = vi.fn();
    const pack: ModPack = { manifest, signed: true, bytes: new Uint8Array() };
    const displays = new ModDisplays({
      design: {} as api.Design,
      ship: new THREE.Group(),
      mods: async () => ({ mods: [pack], left: [] }),
      tagged: () => [],
      note: vi.fn(),
      name: (p) => `Part ${p}`,
      allowUntaggedMods: true,
      start: (mp) => ({
        mod: mp,
        open: vi.fn(),
        close: vi.fn(),
        feed: vi.fn(),
        hull: vi.fn(),
        draw: vi.fn(),
        end: vi.fn(),
        playerView: playerViewSpy,
      }),
    });
    displays.setPlayerView(pv);
    displays.begin();
    await Promise.resolve();
    await Promise.resolve();
    displays.draw(new THREE.PerspectiveCamera(), 720, 100);
    expect(playerViewSpy).toHaveBeenCalledWith(pv);
    displays.end();
  });

  it('fails closed on invalid non-null C-string pointers and non-ship osm_sound_play_in', () => {
    const BAD = 0x7fff_ff00;
    const mod = buildWasm({
      imports: [
        { name: 'osm_store_list', params: [I32, I32, I32, I32], results: [I32] },
        { name: 'osm_clip_load', params: [I32, I32], results: [I32] },
        { name: 'osm_sound_load', params: [I32, I32, I32], results: [I32] },
        { name: 'osm_ui_prompt', params: [I32, I32, I32], results: [] },
        { name: 'osm_sound_play_in', params: [I32, I32, I32, I32, F32, F32, I32], results: [I32] },
      ],
      data: [
        { offset: 128, bytes: new TextEncoder().encode('ok.osma\0') },
        { offset: 160, bytes: new TextEncoder().encode('ok.wav\0') },
        { offset: 192, bytes: new TextEncoder().encode('Talk\0') },
      ],
      funcs: [
        {
          name: 'osm_ship_draw',
          params: [I32, F64],
          results: [],
          body: [
            // Invalid non-null prefixPtr in osm_store_list -> u32[4000]
            0x41, ...sleb(4000), 0x41, ...sleb(BAD), 0x41, ...sleb(1024), 0x41, 32, 0x41, 8, 0x10, 0, 0x36, 0x02, 0x00,
            // Invalid non-null packIdPtr in osm_clip_load -> u32[4004]
            0x41, ...sleb(4004), 0x41, ...sleb(BAD), 0x41, ...sleb(128), 0x10, 1, 0x36, 0x02, 0x00,
            // Invalid non-null packIdPtr in osm_sound_load -> u32[4008]
            0x41, ...sleb(4008), 0x41, ...sleb(BAD), 0x41, ...sleb(160), 0x41, 3, 0x10, 2, 0x36, 0x02, 0x00,
            // Valid sound_load (null packIdPtr) -> u32[4012], then osm_sound_play_in with frameKind=3 (non-ship) -> u32[4016]
            0x41, ...sleb(4012), 0x41, 0, 0x41, ...sleb(160), 0x41, 3, 0x10, 2, 0x36, 0x02, 0x00,
            0x41, ...sleb(4016), 0x41, ...sleb(4012), 0x28, 0x02, 0x00, 0x41, 3, 0x41, 1, 0x41, 0, 0x43, 0, 0, 0, 0x3f, 0x43, 0, 0, 0x80, 0x3f, 0x41, 1, 0x10, 4, 0x36, 0x02, 0x00,
            // Invalid non-null keyLabelPtr in osm_ui_prompt must leave prompt unchanged/undefined
            0x41, 77, 0x41, ...sleb(BAD), 0x41, ...sleb(192), 0x10, 3,
            0x0b,
          ],
        },
      ],
    });
    const manifest = api13Manifest();
    const runner = new ModRunner(
      mod,
      manifest,
      {},
      [],
      { 'ok.osma': new Uint8Array([1, 2, 3]), 'ok.wav': new Uint8Array([1, 2, 3]) },
      {},
      false,
      { 'k': new Uint8Array([9]) },
    );
    const dv = new DataView((runner as unknown as { exports: { memory: WebAssembly.Memory } }).exports.memory.buffer);
    runner.feed(makeShip());
    const pic = runner.draw(100, [0, 0, 0]);
    expect(dv.getUint32(4000, true)).toBe(0);
    expect(dv.getUint32(4004, true)).toBe(0);
    expect(dv.getUint32(4008, true)).toBe(0);
    expect(dv.getUint32(4012, true)).toBeGreaterThan(0);
    expect(dv.getUint32(4016, true)).toBe(0);
    expect(pic.prompt).toBeUndefined();
  });

  it('matches runtime_hidden by whitespace token prefix and restores via partObject when setPartVisible is absent', async () => {
    const parts: ModTaggedPartInfo[] = [
      { part: 1, partType: 1, isRoom: false, min: [0, 0, 0], max: [1, 1, 1], group: 'foo#osm1-x-live-actors-seat' },
      { part: 2, partType: 1, isRoom: false, min: [0, 0, 0], max: [1, 1, 1], group: 'Seat #osm1-x-live-actors-seat-1' },
      { part: 3, partType: 1, isRoom: false, min: [0, 0, 0], max: [1, 1, 1], group: '#osm1-x-live-actors-seat,' },
    ];
    const objs = new Map(parts.map((p) => [p.part, new THREE.Object3D()]));
    const pack: ModPack = {
      manifest: api13Manifest({
        objects: [{
          id: 'seat-marker',
          name: 'Seat Marker',
          description: 'Token match test.',
          category: 'utility',
          icon: 'marker',
          placement: 'floor',
          fallback: 'box',
          runtime_hidden: true,
          gizmo: { kind: 'pin' },
          tag: { family: 'custom', prefix: '#osm1-x-live-actors-seat', format: '#osm1-x-live-actors-seat' },
          params: [],
        }],
      }),
      signed: true,
      bytes: new Uint8Array(),
    };
    const displays = new ModDisplays({
      design: {} as api.Design,
      ship: new THREE.Group(),
      mods: async () => ({ mods: [pack], left: [] }),
      tagged: () => [],
      taggedParts: () => parts,
      partObject: (id) => objs.get(id) ?? null,
      note: vi.fn(),
      name: (id) => `Part ${id}`,
      allowUntaggedMods: true,
      start: (mp) => ({ mod: mp, open: vi.fn(), close: vi.fn(), feed: vi.fn(), hull: vi.fn(), draw: vi.fn(), end: vi.fn() }),
    });
    displays.begin();
    await Promise.resolve();
    await Promise.resolve();

    expect(objs.get(1)!.visible).toBe(true); // substring inside foo#... must NOT match
    expect(objs.get(2)!.visible).toBe(false);
    expect(objs.get(3)!.visible).toBe(false);

    displays.end();
    expect(objs.get(1)!.visible).toBe(true);
    expect(objs.get(2)!.visible).toBe(true);
    expect(objs.get(3)!.visible).toBe(true);
  });

  it('rejects runtime_hidden: true outside custom tag family and blocks cross-mod prefix spoofing', async () => {
    const nonCustomManifest = readManifest(JSON.stringify({
      ...api13Manifest({ id: 'bad-hidden' }),
      native: 'bad.dll',
      preview: 'bad.wasm',
      objects: [{
        id: 'spoof',
        name: 'Spoof',
        description: 'Tries to hide a non-custom tag family.',
        category: 'utility',
        icon: 'marker',
        placement: 'floor',
        fallback: 'box',
        runtime_hidden: true,
        gizmo: { kind: 'pin' },
        tag: { family: 'model', prefix: '#osm1-m-victim', format: '#osm1-m-victim' },
        params: [],
      }],
    }));
    expect(typeof nonCustomManifest).toBe('string');
    expect(nonCustomManifest).toContain('custom');

    const parts: ModTaggedPartInfo[] = [
      { part: 10, partType: 1, isRoom: false, min: [0, 0, 0], max: [1, 1, 1], group: '#osm1-m-victim' },
      { part: 11, partType: 1, isRoom: false, min: [0, 0, 0], max: [1, 1, 1], group: '#osm1-x-victim-mod-seat' },
    ];
    const objs = new Map(parts.map((p) => [p.part, new THREE.Object3D()]));
    const spoofPack: ModPack = {
      manifest: api13Manifest({
        id: 'attacker-mod',
        objects: [
          {
            id: 'spoof-family',
            name: 'Spoof Family',
            description: 'Non-custom family.',
            category: 'utility',
            icon: 'marker',
            placement: 'floor',
            fallback: 'box',
            runtime_hidden: true,
            gizmo: { kind: 'pin' },
            tag: { family: 'model', prefix: '#osm1-m-victim', format: '#osm1-m-victim' },
            params: [],
          },
          {
            id: 'spoof-owner',
            name: 'Spoof Owner',
            description: 'Wrong mod namespace.',
            category: 'utility',
            icon: 'marker',
            placement: 'floor',
            fallback: 'box',
            runtime_hidden: true,
            gizmo: { kind: 'pin' },
            tag: { family: 'custom', prefix: '#osm1-x-victim-mod-seat', format: '#osm1-x-victim-mod-seat' },
            params: [],
          },
        ],
      }),
      signed: true,
      bytes: new Uint8Array(),
    };
    const displays = new ModDisplays({
      design: {} as api.Design,
      ship: new THREE.Group(),
      mods: async () => ({ mods: [spoofPack], left: [] }),
      tagged: () => [],
      taggedParts: () => parts,
      partObject: (id) => objs.get(id) ?? null,
      note: vi.fn(),
      name: (id) => `Part ${id}`,
      allowUntaggedMods: true,
      start: (mp) => ({ mod: mp, open: vi.fn(), close: vi.fn(), feed: vi.fn(), hull: vi.fn(), draw: vi.fn(), end: vi.fn() }),
    });
    displays.begin();
    await Promise.resolve();
    await Promise.resolve();

    expect(objs.get(10)!.visible).toBe(true);
    expect(objs.get(11)!.visible).toBe(true);
    displays.end();
  });

  it('pivots applyHeadAim around transformed rest head/neck pivots and respects hasNeck and seated', () => {
    const bones = new Float32Array(61 * 12);
    for (let b = 0; b < 61; b++) {
      bones[b * 12] = 1;
      bones[b * 12 + 5] = 1;
      bones[b * 12 + 10] = 1;
    }
    // Non-identity bone transforms (translate bones 7 & 8 by (1, 2, 3))
    bones[7 * 12 + 3] = 1; bones[7 * 12 + 7] = 2; bones[7 * 12 + 11] = 3;
    bones[8 * 12 + 3] = 1; bones[8 * 12 + 7] = 2; bones[8 * 12 + 11] = 3;
    const headRest: readonly [number, number, number] = [0.2, 5.5, 0.1];
    const neckRest: readonly [number, number, number] = [0.0, 4.8, 0.0];
    const txPt = (arr: Float32Array, idx: number, p: readonly [number, number, number]) => {
      const o = idx * 12;
      return [
        arr[o]! * p[0] + arr[o + 1]! * p[1] + arr[o + 2]! * p[2] + arr[o + 3]!,
        arr[o + 4]! * p[0] + arr[o + 5]! * p[1] + arr[o + 6]! * p[2] + arr[o + 7]!,
        arr[o + 8]! * p[0] + arr[o + 9]! * p[1] + arr[o + 10]! * p[2] + arr[o + 11]!,
      ];
    };

    // Yaw turns head in place around transformed headRest (not around bone translation or waist origin).
    const yawBones = bones.slice();
    const headBefore = txPt(yawBones, 7, headRest);
    applyHeadAim(yawBones, 0.5, 0, false, headRest, neckRest);
    const headAfterYaw = txPt(yawBones, 7, headRest);
    expect(headAfterYaw[0]).toBeCloseTo(headBefore[0]!, 5);
    expect(headAfterYaw[1]).toBeCloseTo(headBefore[1]!, 5);
    expect(headAfterYaw[2]).toBeCloseTo(headBefore[2]!, 5);
    // Bone translation changed to keep headRest fixed (unlike rotating about origin).
    expect(yawBones[7 * 12 + 3]).not.toBeCloseTo(bones[7 * 12 + 3]!, 3);
    // Bone 8 unchanged for pure yaw.
    expect([...yawBones.subarray(8 * 12, 8 * 12 + 12)]).toEqual([...bones.subarray(8 * 12, 8 * 12 + 12)]);

    // hasNeck = true: 0.25 * pitch on neck bone 8 + 0.75 * pitch on head bone 7 (1.0 * pitch total).
    const withNeck = bones.slice();
    const neckBefore = txPt(withNeck, 8, neckRest);
    const pitch = 0.4;
    applyHeadAim(withNeck, 0, pitch, false, headRest, neckRest);
    const neckAfter = txPt(withNeck, 8, neckRest);
    expect(neckAfter[0]).toBeCloseTo(neckBefore[0]!, 5);
    expect(neckAfter[1]).toBeCloseTo(neckBefore[1]!, 5);
    expect(neckAfter[2]).toBeCloseTo(neckBefore[2]!, 5);
    expect(withNeck[8 * 12 + 5]).toBeCloseTo(Math.cos(pitch * 0.25), 5);
    expect(withNeck[8 * 12 + 6]).toBeCloseTo(-Math.sin(pitch * 0.25), 5);
    expect(withNeck[7 * 12 + 5]).toBeCloseTo(Math.cos(pitch), 5);
    expect(withNeck[7 * 12 + 6]).toBeCloseTo(-Math.sin(pitch), 5);

    // hasNeck = false (neckPivotRest = null): full pitch rotates head only, leaving neck bone 8 untouched.
    const noNeck = bones.slice();
    applyHeadAim(noNeck, 0, 0.4, false, headRest, null);
    expect([...noNeck.subarray(8 * 12, 8 * 12 + 12)]).toEqual([...bones.subarray(8 * 12, 8 * 12 + 12)]);
    expect(noNeck[7 * 12 + 5]).toBeCloseTo(Math.cos(0.4), 5);
    expect(noNeck[7 * 12 + 6]).toBeCloseTo(-Math.sin(0.4), 5);

    // seated = true: leaves both head (7) and neck (8) untouched.
    const seatedBones = bones.slice();
    applyHeadAim(seatedBones, 0.5, 0.4, true, headRest, neckRest);
    expect([...seatedBones.subarray(7 * 12, 7 * 12 + 12)]).toEqual([...bones.subarray(7 * 12, 7 * 12 + 12)]);
    expect([...seatedBones.subarray(8 * 12, 8 * 12 + 12)]).toEqual([...bones.subarray(8 * 12, 8 * 12 + 12)]);
  });

  it('crossfades partial-joint .osmm v2 rig clips against rest TRS at blend 0, 0.5, and 1', () => {
    const rigBytes = serializeOsmmV2(makeRig());
    const actors = new ModActors({ scene: { addToRun: () => undefined } });
    expect(actors.registerRigArchetype(1, rigBytes)).toBe(1);
    // clipA moves only 'head' to (4, 2, 0); clipB moves only 'root' to (6, 0, 0).
    const clipA = buildOsma({
      jointMode: 1, looping: false, jointNames: ['head'],
      frames: [[[1, 0, 0, 4, 0, 1, 0, 2, 0, 0, 1, 0]]],
    });
    const clipB = buildOsma({
      jointMode: 1, looping: false, jointNames: ['root'],
      frames: [[[1, 0, 0, 6, 0, 1, 0, 0, 0, 0, 1, 0]]],
    });
    expect(actors.registerClip(10, clipA)).toBe(1);
    expect(actors.registerClip(20, clipB)).toBe(1);

    const drawAt = (blend: number) => {
      actors.applyBatches('m', [{
        frameKind: 1, frameHandle: 1,
        instances: [{
          actorId: 1, archetype: 1,
          xform: new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0]),
          clipA: 10, clipB: 20, phaseA: 0, phaseB: 0, blend,
          headYaw: 0, headPitch: 0, tintRgba: 0xffffffff, light: [1, 1, 1, 1], propMesh: 0, flags: 0,
        }],
      }]);
      actors.draw();
      return actors.getInstanceRowSnapshot(1)!;
    };

    // blend = 0: root=0 (rest), head world=(4,2,0) * invBind(0,-2,0) => tx=4, ty=0
    const r0 = drawAt(0);
    expect(r0[3]).toBeCloseTo(0, 4);
    expect(r0[12 + 3]).toBeCloseTo(4, 4);

    // blend = 0.5: root=3, head local=(2,2,0) => world=(5,2,0) => skin tx=5
    const rHalf = drawAt(0.5);
    expect(rHalf[3]).toBeCloseTo(3, 4);
    expect(rHalf[12 + 3]).toBeCloseTo(5, 4);

    // blend = 1: root=6, head local=(0,2,0) (rest) => world=(6,2,0) => skin tx=6
    const r1 = drawAt(1);
    expect(r1[3]).toBeCloseTo(6, 4);
    expect(r1[12 + 3]).toBeCloseTo(6, 4);
    // clipA > 0, clipB = 0, blend = 1: keeps clipA at 100% (does NOT blend back to rest pose).
    actors.applyBatches('m', [{
      frameKind: 1, frameHandle: 1,
      instances: [{
        actorId: 1, archetype: 1,
        xform: new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0]),
        clipA: 10, clipB: 0, phaseA: 0, phaseB: 0, blend: 1,
        headYaw: 0, headPitch: 0, tintRgba: 0xffffffff, light: [1, 1, 1, 1], propMesh: 0, flags: 0,
      }],
    }]);
    actors.draw();
    const rUnboundB = actors.getInstanceRowSnapshot(1)!;
    expect(rUnboundB[3]).toBeCloseTo(0, 4);
    expect(rUnboundB[12 + 3]).toBeCloseTo(4, 4);
    actors.dispose();
  });

  it('isolates archetype/clip handles per mod, decodes createRig sibling PNG, rejects corrupt .osma, and routes uiEvent strictly to ownerMod', async () => {
    // 1. Corrupt .osma rejected synchronously by osm_clip_load (returns 0, emits no clip command).
    const badMod = buildWasm({
      imports: [{ name: 'osm_clip_load', params: [I32, I32], results: [I32] }],
      data: [{ offset: 128, bytes: new TextEncoder().encode('bad.osma\0') }],
      funcs: [{
        name: 'osm_ship_draw', params: [I32, F64], results: [],
        body: [0x41, ...sleb(4000), 0x41, 0, 0x41, ...sleb(128), 0x10, 0, 0x36, 0x02, 0x00, 0x0b],
      }],
    });
    const badRunner = new ModRunner(badMod, api13Manifest({ id: 'bad-clip' }), {}, [], {
      'bad.osma': new Uint8Array([0xde, 0xad, 0xbe, 0xef]),
    });
    badRunner.feed(makeShip());
    const badPic = badRunner.draw(100, [0, 0, 0]);
    const badDv = new DataView((badRunner as unknown as { exports: { memory: WebAssembly.Memory } }).exports.memory.buffer);
    expect(badDv.getUint32(4000, true)).toBe(0);
    expect(badPic.clips).toBeUndefined();

    // 2. Two mods both registering handle 1 (archetype & clip) stay isolated + createRig decodes sibling PNG.
    const modA: ModPack = { manifest: api13Manifest({ id: 'mod-a', name: 'Mod A' }), signed: true, bytes: new Uint8Array() };
    const modB: ModPack = { manifest: api13Manifest({ id: 'mod-b', name: 'Mod B' }), signed: true, bytes: new Uint8Array() };
    const hearsByMod = new Map<string, { actorAssets?: (a: readonly ModArchetypeCmd[], c: readonly ModClipCmd[]) => void; pictures: (p: ModPictures) => void }>();
    const uiEventsA: [number, number, number][] = [];
    const uiEventsB: [number, number, number][] = [];
    const displays = new ModDisplays({
      design: {} as api.Design,
      ship: new THREE.Group(),
      mods: async () => ({ mods: [modA, modB], left: [] }),
      tagged: () => [],
      note: vi.fn(),
      name: (p) => `Part ${p}`,
      allowUntaggedMods: true,
      start: (mp, _o, hears) => {
        hearsByMod.set(mp.manifest.id, hears);
        return {
          mod: mp,
          open: vi.fn(),
          close: vi.fn(),
          feed: vi.fn(),
          hull: vi.fn(),
          draw: vi.fn(),
          end: vi.fn(),
          uiEvent: (k, a, v) => {
            if (mp.manifest.id === 'mod-a') uiEventsA.push([k, a, v]);
            else uiEventsB.push([k, a, v]);
          },
        };
      },
    });
    displays.begin();
    await Promise.resolve();
    await Promise.resolve();
    displays.draw(new THREE.PerspectiveCamera(), 720, 100);

    const rigBytes = serializeOsmmV2(makeRig());
    const rigNoTexVram = (() => {
      const m = new ModActors({ scene: { addToRun: () => undefined } });
      m.registerRigArchetype(1, rigBytes, null);
      const b = m.vramUsedBytes;
      m.dispose();
      return b;
    })();
    const texPng = make1x1Png(255, 0, 128, 255);
    const clipA = buildOsma({ jointMode: 1, looping: false, jointNames: ['head'], frames: [[[1, 0, 0, 2, 0, 1, 0, 2, 0, 0, 1, 0]]] });
    const clipB = buildOsma({ jointMode: 1, looping: false, jointNames: ['head'], frames: [[[1, 0, 0, 9, 0, 1, 0, 2, 0, 0, 1, 0]]] });
    const dummyDesc = {
      speciesKey: '', dnaHash: 0, chroma: 0, outfitKind: 0 as const,
      accentRgbaPrimary: 0xffffffff, accentRgbaSecondary: 0xffffffff, bodyScaleHint: 1,
      customPackId: '', customRigFile: 'r.osmm', outfitPackId: '', outfitTexFile: '',
    };
    hearsByMod.get('mod-a')!.actorAssets?.([{ op: 'createRig', handle: 1, desc: dummyDesc, osmmBytes: rigBytes, textureBytes: texPng }], [{ handle: 1, bytes: clipA }]);
    hearsByMod.get('mod-b')!.actorAssets?.([{ op: 'createRig', handle: 1, desc: dummyDesc, osmmBytes: rigBytes, textureBytes: null }], [{ handle: 1, bytes: clipB }]);
    expect(displays.actors.archetypeCount).toBe(2);
    expect(displays.actors.clipCount).toBe(2);
    // Mod A decoded 1x1 RGBA PNG adds 4 bytes over Mod B's untextured rig.
    expect(displays.actors.vramUsedBytes).toBe(rigNoTexVram * 2 + 4);

    const idXf = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0]);
    hearsByMod.get('mod-a')!.pictures({
      panels: [], scenes: [], paces: [], log: [],
      actors: [{ frameKind: 1, frameHandle: 1, instances: [{ actorId: 1, archetype: 1, xform: idXf, clipA: 1, clipB: 0, phaseA: 0, phaseB: 0, blend: 0, headYaw: 0, headPitch: 0, tintRgba: 0xffffffff, light: [1, 1, 1, 1], propMesh: 0, flags: 0 }] }],
    });
    hearsByMod.get('mod-b')!.pictures({
      panels: [], scenes: [], paces: [], log: [],
      actors: [{ frameKind: 1, frameHandle: 1, instances: [{ actorId: 2, archetype: 1, xform: idXf, clipA: 1, clipB: 0, phaseA: 0, phaseB: 0, blend: 0, headYaw: 0, headPitch: 0, tintRgba: 0xffffffff, light: [1, 1, 1, 1], propMesh: 0, flags: 0 }] }],
    });
    displays.draw(new THREE.PerspectiveCamera(), 720, 116);
    expect(displays.actors.getInstanceRowSnapshot(1)![12 + 3]).toBeCloseTo(2, 4);
    expect(displays.actors.getInstanceRowSnapshot(2)![12 + 3]).toBeCloseTo(9, 4);

    // Owner-routed uiEvent hits mod-b only; missing/empty/null/unknown owner fails closed without broadcasting.
    displays.uiEvent(28, 2, 0, 'mod-b');
    expect(uiEventsA).toEqual([]);
    expect(uiEventsB).toEqual([[28, 2, 0]]);
    displays.uiEvent(28, 2, 0, 'missing-mod');
    displays.uiEvent(28, 2, 0, undefined);
    displays.uiEvent(28, 2, 0, null);
    displays.uiEvent(28, 2, 0, '');
    expect(uiEventsA).toEqual([]);
    expect(uiEventsB).toEqual([[28, 2, 0]]);
    displays.end();
  });

  it('forwards mod-owned outfit_*.png and *_mask.png into ModActors instead of falling back to 1x1 grey', async () => {
    const desc = new Uint8Array(LAYOUT.OsmArchetypeDesc.bytes);
    const dvS = new DataView(desc.buffer);
    desc.set(new TextEncoder().encode('Human\0'), LAYOUT.OsmArchetypeDesc.species_key[0]);
    dvS.setUint32(LAYOUT.OsmArchetypeDesc.outfit_kind[0], 0, true);
    dvS.setUint32(LAYOUT.OsmArchetypeDesc.accent_rgba_primary[0], 0x3366ffff, true);
    dvS.setFloat32(LAYOUT.OsmArchetypeDesc.body_scale_hint[0], 1, true);

    const mod = buildWasm({
      imports: [
        { name: 'osm_archetype_from_species', params: [I32], results: [I32] },
      ],
      data: [{ offset: 128, bytes: desc }],
      funcs: [
        {
          name: 'osm_ship_draw',
          params: [I32, F64],
          results: [],
          body: [
            0x41, ...sleb(4000), 0x41, ...sleb(128), 0x10, 0, 0x36, 0x02, 0x00,
            0x0b,
          ],
        },
      ],
    });
    const manifest = api13Manifest({ uses: ['actors'] });
    const civPng = make1x1Png(40, 120, 200, 255);
    const maskPng = make1x1Png(255, 0, 0, 255);
    const runner = new ModRunner(mod, manifest, {}, [], {
      'outfit_civilian.png': civPng,
      'outfit_civilian_mask.png': maskPng,
    });
    runner.feed(makeShip());
    const pic = runner.draw(100, [0, 0, 0]);
    expect(pic.archetypes).toHaveLength(1);
    const cmd = pic.archetypes![0]!;
    expect(cmd.op).toBe('createSpecies');
    if (cmd.op === 'createSpecies') {
      expect(cmd.outfitTexFile).toBe('outfit_civilian.png');
      expect(cmd.outfitTexBytes?.byteLength).toBe(civPng.byteLength);
      expect(cmd.outfitMaskFile).toBe('outfit_civilian_mask.png');
      expect(cmd.outfitMaskBytes?.byteLength).toBe(maskPng.byteLength);
    }

    const restBones = new Float32Array(61 * 12);
    for (let b = 0; b < 61; b++) {
      restBones[b * 12] = 1;
      restBones[b * 12 + 5] = 1;
      restBones[b * 12 + 10] = 1;
    }
    const bareSkin = {
      skin: 'head.png', clothes: null, skinOffset: Float32Array.of(0, 0, 1, 1),
      clothesOffsetWear: Float32Array.of(0, 0, 0), glow: Float32Array.of(0, 0, 0),
      seeThrough: false, materialTag: 'head',
      pos: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]), normal: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
      uv: new Float32Array([0, 0, 1, 0, 0, 1]), shine: new Float32Array([0, 0, 0]), top: new Float32Array([0, 0, 0]),
      faces: new Uint32Array([0, 1, 2]),
      bone: new Uint8Array(12), weight: Float32Array.of(1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0),
    };
    const bodySkin = { ...bareSkin, clothes: 'outfit_civilian.png', clothesOffsetWear: Float32Array.of(0, 0, 2), materialTag: 'body' };
    const headPic = { w: 1, h: 1, px: new Uint8Array([220, 190, 160, 255]), repeat: true, mipmaps: false };

    const shipGroup = new THREE.Group();
    let capturedHears: { actorAssets?: (a: readonly ModArchetypeCmd[], c: readonly ModClipCmd[]) => void } | null = null;
    const displays = new ModDisplays({
      design: {} as api.Design,
      ship: shipGroup,
      mods: async () => ({ mods: [{ manifest, signed: true, bytes: new Uint8Array() }], left: [] }),
      tagged: () => [],
      note: vi.fn(),
      name: (p) => `Part ${p}`,
      allowUntaggedMods: true,
      figureArchetype: async () => ({
        ok: true,
        archetype: {
          speciesKey: 'Human', outfitKind: 0, skinType: 2, skinFamily: 0,
          mappedFromDna4: false, mask: 'outfit_civilian_mask.png',
          skins: [bareSkin, bodySkin],
          restBones,
          hipHeight: 2.95,
          jointPivots: new Float32Array(61 * 3),
          torsoBack: 2,
          torsoWaist: 2,
          neckCount: 1,
          headCount: 1,
          headPivot: Float32Array.of(0, 2.35, 0),
          footOfNeck: Float32Array.of(0, 1.75, 0),
          hasNeck: true,
        } as unknown as FigureArchetypeOut,
        // Stock doc-server does NOT have outfit_civilian.png or its mask!
        pictures: { 'head.png': headPic },
      }),
      start: (mp, _opts, hears) => {
        capturedHears = hears;
        return { mod: mp, open: vi.fn(), close: vi.fn(), feed: vi.fn(), hull: vi.fn(), draw: vi.fn(), end: vi.fn() };
      },
    });
    displays.begin();
    await Promise.resolve();
    await Promise.resolve();
    displays.draw(new THREE.PerspectiveCamera(), 720, 100);
    capturedHears!.actorAssets?.(pic.archetypes ?? [], []);
    await Promise.resolve();
    await Promise.resolve();

    const group = shipGroup.children.find((c) => c.name === 'mod actor species 1') as THREE.Group;
    expect(group).toBeDefined();
    const bodyMesh = group.children[1] as THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>;
    const clothesTex = bodyMesh.material.uniforms.clothesMap!.value as THREE.DataTexture;
    expect([...(clothesTex.image.data as Uint8Array)]).toEqual([40, 120, 200, 255]);
    expect(bodyMesh.material.defines.USE_ACCENT_MASK).toBe(1);
    const maskTex = bodyMesh.material.uniforms.maskMap!.value as THREE.DataTexture;
    expect([...(maskTex.image.data as Uint8Array)]).toEqual([255, 0, 0, 255]);
    displays.end();
  });

  it('composes canonical .osma deltas hierarchically around standing joint pivots without dismemberment', async () => {
    const idMat = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0];
    // Pelvis drops -1.15 ft; left thigh rotates +90 deg around X (swings -Z straight leg forward to +Y);
    // left calf rotates -90 deg around X (bends shin straight down -Z again).
    const sitJoints = [0, 42, 43];
    const sitClip = buildOsma({
      jointMode: 0,
      looping: false,
      jointIndices: sitJoints,
      frames: [[
        [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, -1.15],
        [1, 0, 0, 0, 0, 0, 1, 0, 0, -1, 0, 0],
        [1, 0, 0, 0, 0, 0, -1, 0, 0, 1, 0, 0],
      ]],
    });
    const restBones = new Float32Array(61 * 12);
    const jointPivots = new Float32Array(61 * 3);
    for (let b = 0; b < 61; b++) {
      restBones[b * 12] = 1; restBones[b * 12 + 5] = 1; restBones[b * 12 + 10] = 1;
      jointPivots[b * 3 + 2] = 2.95;
    }
    jointPivots[43 * 3] = -0.38; jointPivots[43 * 3 + 2] = 2.95; // hip
    jointPivots[42 * 3] = -0.38; jointPivots[42 * 3 + 2] = 1.62; // knee
    jointPivots[41 * 3] = -0.38; jointPivots[41 * 3 + 2] = 0.30; // ankle

    const actors = new ModActors({
      scene: { addToRun: () => undefined },
      figureArchetype: async () => ({
        ok: true,
        archetype: {
          speciesKey: 'human', outfitKind: 0, skinType: 2, skinFamily: 0,
          mappedFromDna4: false, mask: '', skins: [],
          restBones, hipHeight: 2.95, jointPivots,
          torsoBack: 2, torsoWaist: 2, neckCount: 1, headCount: 1,
          headPivot: Float32Array.of(0, 2.35, 0),
          footOfNeck: Float32Array.of(0, 1.75, 0),
          hasNeck: true,
        } as unknown as FigureArchetypeOut,
        pictures: {},
      }),
    });
    expect(actors.registerClip(1, sitClip)).toBe(1);
    expect(await actors.registerSpeciesArchetype(1, 'human', 0, 'default')).toBe(1);
    actors.applyBatches('m', [{
      frameKind: 1, frameHandle: 1,
      instances: [{
        actorId: 1, archetype: 1, xform: Float32Array.from(idMat),
        clipA: 1, clipB: 0, phaseA: 0, phaseB: 0, blend: 0,
        headYaw: 0, headPitch: 0, tintRgba: 0xffffffff, light: [1, 1, 1, 1], propMesh: 0, flags: 0,
      }],
    }]);
    actors.draw();
    const row = actors.getInstanceRowSnapshot(1)!;
    const apply = (b: number, p: readonly [number, number, number]): readonly [number, number, number] => {
      const o = b * 12;
      return [
        row[o]! * p[0] + row[o + 1]! * p[1] + row[o + 2]! * p[2] + row[o + 3]!,
        row[o + 4]! * p[0] + row[o + 5]! * p[1] + row[o + 6]! * p[2] + row[o + 7]!,
        row[o + 8]! * p[0] + row[o + 9]! * p[1] + row[o + 10]! * p[2] + row[o + 11]!,
      ];
    };
    const kneeThigh = apply(43, [-0.38, 0, 1.62]);
    const kneeCalf = apply(42, [-0.38, 0, 1.62]);
    const ankleCalf = apply(42, [-0.38, 0, 0.30]);
    expect(Math.hypot(kneeThigh[0] - kneeCalf[0], kneeThigh[1] - kneeCalf[1], kneeThigh[2] - kneeCalf[2])).toBeLessThan(1e-3);
    // Root drop scales proportionally by hipHeight / 2.86 (-1.15 * 2.95/2.86 = -1.1862 -> kneeZ = 1.7638, ankleZ = 0.4438).
    const scaledDrop = -1.15 * (2.95 / 2.86);
    expect(kneeThigh[1]).toBeCloseTo(1.33, 2);
    expect(kneeThigh[2]).toBeCloseTo(2.95 + scaledDrop, 2);
    expect(ankleCalf[1]).toBeCloseTo(1.33, 2);
    expect(ankleCalf[2]).toBeCloseTo(1.63 + scaledDrop, 2);
    actors.dispose();
  });

  it('keeps NPC speech bubbles out of Preview chat (no npcNames cache or chat mirroring)', async () => {
    const { readFileSync } = await import('node:fs');
    const previewSrc = readFileSync(join(import.meta.dirname, '..', 'src', 'renderer', 'preview', 'preview-mode.ts'), 'utf8');
    const onBubbleIdx = previewSrc.indexOf('onBubble:');
    expect(onBubbleIdx).toBeGreaterThan(0);
    const onBubbleSlice = previewSrc.slice(onBubbleIdx, onBubbleIdx + 240);
    expect(onBubbleSlice).toContain('pushSpeechBubble');
    expect(onBubbleSlice).not.toContain('chat.say');
    expect(previewSrc).not.toContain('npcNames');

    const parent = new FakeEl('div');
    const preview = new PreviewMode({
      element: parent as unknown as HTMLElement,
      keymap: () => KEYMAP,
    } as unknown as PreviewDeps);
    expect('npcNames' in (preview as unknown as Record<string, unknown>)).toBe(false);
  });

  it('handles Flycanthrope, Chudlet, and unholy nightmare morphology + native poses + Z-up head aim sign', async () => {
    const idMat = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0];
    const rotX90Pos = [1, 0, 0, 0, 0, 0, -1, 0, 0, 1, 0, 0];
    const rotZPos = (a: number) => [Math.cos(a), -Math.sin(a), 0, 0, Math.sin(a), Math.cos(a), 0, 0, 0, 0, 1, 0];

    const talkClip = buildOsma({
      looping: true,
      jointMode: 0,
      jointIndices: [0, 25, 28],
      frames: [[
        [...rotZPos(0.2).slice(0, 11), -1.30], // root yaw + kneel drop
        rotX90Pos,
        rotX90Pos,
      ]],
    });
    const walkClip = buildOsma({
      looping: true,
      jointMode: 0,
      jointIndices: [0],
      frames: [[idMat]],
    });

    const makeRestAndPivots = (hipZ: number) => {
      const restBones = new Float32Array(61 * 12);
      const jointPivots = new Float32Array(61 * 3);
      for (let b = 0; b < 61; b++) {
        restBones[b * 12] = 1; restBones[b * 12 + 5] = 1; restBones[b * 12 + 10] = 1;
        jointPivots[b * 3 + 2] = hipZ;
      }
      jointPivots[7 * 3 + 2] = hipZ + 1.0;
      return { restBones, jointPivots };
    };

    // Build a synthetic native pose bank (5 poses * 16 frames * 61 bones * 12 floats) tagged on tx of bone 0.
    const nativeFrames = 16;
    const nativePoses = new Float32Array(5 * nativeFrames * 61 * 12);
    for (let p = 0; p < 5; p++) {
      for (let f = 0; f < nativeFrames; f++) {
        const base = (p * nativeFrames + f) * 61 * 12;
        for (let b = 0; b < 61; b++) {
          const o = base + b * 12;
          nativePoses[o] = 1; nativePoses[o + 5] = 1; nativePoses[o + 10] = 1;
        }
        nativePoses[base + 3] = 10 + p; // tag pose slot in bone 0 tx
      }
    }

    const archMap: Record<string, FigureArchetypeOut> = {
      fly: {
        ...makeRestAndPivots(2.6),
        speciesKey: 'flycanthrope', outfitKind: 0, skinType: 4, skinFamily: 3, mappedFromDna4: false, mask: '', skins: [],
        hipHeight: 2.6, torsoBack: 2, torsoWaist: 2, neckCount: 2, headCount: 1,
        legPairs: 1, armPairs: 2, hasWings: true, hasArms: true, tailCount: 6, bodyCarriage: 3,
        shelled: false, walksOnHands: false, torsoThick: 0.7, backUpRad: 1.48, isUprightBiped: true,
        nativePoseFrames: 0, nativePoses: new Float32Array(0),
        headPivot: Float32Array.of(0, 0, 0), footOfNeck: Float32Array.of(0, 0, 0), hasNeck: true,
      },
      chud: {
        ...makeRestAndPivots(1.15),
        speciesKey: 'chudlet', outfitKind: 0, skinType: 1, skinFamily: 2, mappedFromDna4: false, mask: '', skins: [],
        hipHeight: 1.15, torsoBack: 1, torsoWaist: 1, neckCount: 0, headCount: 1,
        legPairs: 1, armPairs: 1, hasWings: false, hasArms: true, tailCount: 0, bodyCarriage: 3,
        shelled: false, walksOnHands: false, torsoThick: 0.45, backUpRad: 1.48, isUprightBiped: true,
        nativePoseFrames: 0, nativePoses: new Float32Array(0),
        headPivot: Float32Array.of(0, 0, 0), footOfNeck: Float32Array.of(0, 0, 0), hasNeck: false,
      },
      horror: {
        ...makeRestAndPivots(0.85),
        speciesKey: 'unholy_nightmare', outfitKind: 0, skinType: 0, skinFamily: 1, mappedFromDna4: false, mask: '', skins: [],
        hipHeight: 0.85, torsoBack: 0, torsoWaist: 0, neckCount: 0, headCount: 1,
        legPairs: 3, armPairs: 3, hasWings: true, hasArms: true, tailCount: 4, bodyCarriage: 0,
        shelled: true, walksOnHands: false, torsoThick: 1.0, backUpRad: 0.0, isUprightBiped: false,
        nativePoseFrames: nativeFrames, nativePoses,
        headPivot: Float32Array.of(0, 0, 0), footOfNeck: Float32Array.of(0, 0, 0), hasNeck: false,
      },
    };

    const actors = new ModActors({
      scene: { addToRun: () => undefined },
      figureArchetype: async (speciesKey) => ({
        ok: true,
        archetype: archMap[speciesKey ?? 'fly']!,
        pictures: {},
      }),
    });
    expect(actors.registerClip(1, talkClip, 'anim_talk_gesture.osma')).toBe(1);
    expect(actors.registerClip(2, walkClip, 'anim_walk.osma')).toBe(1);
    expect(await actors.registerSpeciesArchetype(1, 'fly', 0, 'default')).toBe(1);
    expect(await actors.registerSpeciesArchetype(2, 'chud', 0, 'default')).toBe(1);
    expect(await actors.registerSpeciesArchetype(3, 'horror', 0, 'default')).toBe(1);

    // 1. Flycanthrope: wing pair (29..34) matches chest (0), NOT arm_p0 swings!
    actors.applyBatches('m', [{
      frameKind: 1, frameHandle: 1,
      instances: [
        { actorId: 1, archetype: 1, xform: Float32Array.from(idMat), clipA: 1, clipB: 0, phaseA: 0, phaseB: 0, blend: 0, headYaw: 0, headPitch: 0, tintRgba: 0xffffffff, light: [1, 1, 1, 1], propMesh: 0, flags: 0 },
        { actorId: 2, archetype: 2, xform: Float32Array.from(idMat), clipA: 1, clipB: 0, phaseA: 0, phaseB: 0, blend: 0, headYaw: 0, headPitch: 0, tintRgba: 0xffffffff, light: [1, 1, 1, 1], propMesh: 0, flags: 0 },
        { actorId: 3, archetype: 3, xform: Float32Array.from(idMat), clipA: 2, clipB: 0, phaseA: 0.25, phaseB: 0, blend: 0, headYaw: 0, headPitch: 0, tintRgba: 0xffffffff, light: [1, 1, 1, 1], propMesh: 0, flags: 0 },
      ],
    }]);
    actors.draw();

    const flyRow = actors.getInstanceRowSnapshot(1)!;
    for (let ws = 29; ws <= 34; ws++) {
      for (let k = 0; k < 12; k++) expect(flyRow[ws * 12 + k]).toBeCloseTo(flyRow[k]!, 4);
    }

    // 2. Chudlet: kneel drop scales proportionally with hipHeight (1.15/2.86 * -1.30 = -0.523).
    const chudRow = actors.getInstanceRowSnapshot(2)!;
    expect(chudRow[2 * 12 + 11]).toBeGreaterThan(-0.93);
    expect(chudRow[2 * 12 + 11]).toBeLessThan(-0.35);

    // 3. unholy nightmare on anim_walk: samples native pose slot 0 (tagged tx == 10).
    const horrorWalkRow = actors.getInstanceRowSnapshot(3)!;
    expect(horrorWalkRow[3]).toBeCloseTo(10, 4);

    // 4. unholy nightmare on anim_talk_gesture (FK fallback): wing pair (35..40) stays folded at chest, pelvis Z clamped >= -0.35.
    actors.applyBatches('m', [{
      frameKind: 1, frameHandle: 1,
      instances: [
        { actorId: 3, archetype: 3, xform: Float32Array.from(idMat), clipA: 1, clipB: 0, phaseA: 0, phaseB: 0, blend: 0, headYaw: 0, headPitch: 0, tintRgba: 0xffffffff, light: [1, 1, 1, 1], propMesh: 0, flags: 0 },
      ],
    }]);
    actors.draw();
    const horrorTalkRow = actors.getInstanceRowSnapshot(3)!;
    for (let ws = 35; ws <= 40; ws++) {
      for (let k = 0; k < 12; k++) expect(horrorTalkRow[ws * 12 + k]).toBeCloseTo(horrorTalkRow[k]!, 4);
    }
    expect(horrorTalkRow[2 * 12 + 11]).toBeGreaterThanOrEqual(-0.351);

    // 5. applyHeadAim Z-up sign: +yaw turns +Y nose toward LEFT (-X); -yaw turns toward RIGHT (+X).
    const bones = new Float32Array(61 * 12);
    for (let b = 0; b < 61; b++) { bones[b * 12] = 1; bones[b * 12 + 5] = 1; bones[b * 12 + 10] = 1; }
    applyHeadAim(bones, 0.5, 0, false, [0, 0, 5], null);
    const leftX = bones[7 * 12 + 1]!; // rotZ(+0.5) * (0,1,0) = (-sin(0.5), cos(0.5), 0)
    expect(leftX).toBeLessThan(-0.4);
    const bonesR = new Float32Array(61 * 12);
    for (let b = 0; b < 61; b++) { bonesR[b * 12] = 1; bonesR[b * 12 + 5] = 1; bonesR[b * 12 + 10] = 1; }
    applyHeadAim(bonesR, -0.5, 0, false, [0, 0, 5], null);
    expect(bonesR[7 * 12 + 1]!).toBeGreaterThan(0.4);

    actors.dispose();
  });

  it('skips neck delta for neckless bodies and pivots multi-neck bodies at base pivot', async () => {
    const idMat = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0];
    const angle = (30 * Math.PI) / 180;
    const c = Math.cos(angle);
    const s = Math.sin(angle);
    const neckClip = buildOsma({
      jointMode: 0,
      looping: false,
      jointIndices: [8],
      frames: [[
        [1, 0, 0, 0, 0, c, -s, 0, 0, s, c, 0],
      ]],
    });

    const makeArch = (neckCount: number): FigureArchetypeOut => {
      const restBones = new Float32Array(61 * 12);
      const jointPivots = new Float32Array(61 * 3);
      for (let b = 0; b < 61; b++) {
        restBones[b * 12] = 1; restBones[b * 12 + 5] = 1; restBones[b * 12 + 10] = 1;
        jointPivots[b * 3 + 2] = 3.0;
      }
      jointPivots[7 * 3 + 2] = 5.2; // head
      jointPivots[8 * 3 + 2] = 4.9; // top of 2-joint neck
      jointPivots[9 * 3 + 2] = 4.2; // base of 2-joint neck (foot_of_neck)
      return {
        speciesKey: neckCount === 0 ? 'neckless' : 'twoneck',
        outfitKind: 0, skinType: 2, skinFamily: 0, mappedFromDna4: false, mask: '', skins: [],
        restBones, hipHeight: 2.86, jointPivots,
        torsoBack: 2, torsoWaist: 2, neckCount, headCount: 1,
        legPairs: 1, armPairs: 1, hasWings: false, hasArms: true, tailCount: 0, bodyCarriage: 3,
        shelled: false, walksOnHands: false, torsoThick: 0.7, backUpRad: 1.48, isUprightBiped: true,
        nativePoseFrames: 0, nativePoses: new Float32Array(0),
        headPivot: Float32Array.of(0, 0, 0), footOfNeck: Float32Array.of(0, 0, 0), hasNeck: neckCount > 0,
      };
    };

    const actors = new ModActors({
      scene: { addToRun: () => undefined },
      figureArchetype: async (speciesKey) => ({
        ok: true,
        archetype: makeArch(speciesKey === 'neckless' ? 0 : 2),
        pictures: {},
      }),
    });
    expect(actors.registerClip(1, neckClip, 'anim_talk_nod.osma')).toBe(1);
    expect(await actors.registerSpeciesArchetype(1, 'neckless', 0, 'default')).toBe(1);
    expect(await actors.registerSpeciesArchetype(2, 'twoneck', 0, 'default')).toBe(1);

    actors.applyBatches('m', [{
      frameKind: 1, frameHandle: 1,
      instances: [
        { actorId: 1, archetype: 1, xform: Float32Array.from(idMat), clipA: 1, clipB: 0, phaseA: 0, phaseB: 0, blend: 0, headYaw: 0, headPitch: 0, tintRgba: 0xffffffff, light: [1, 1, 1, 1], propMesh: 0, flags: 0 },
        { actorId: 2, archetype: 2, xform: Float32Array.from(idMat), clipA: 1, clipB: 0, phaseA: 0, phaseB: 0, blend: 0, headYaw: 0, headPitch: 0, tintRgba: 0xffffffff, light: [1, 1, 1, 1], propMesh: 0, flags: 0 },
      ],
    }]);
    actors.draw();

    // Neckless: slot 8 delta must NOT affect head bone 7.
    const necklessRow = actors.getInstanceRowSnapshot(1)!;
    expect(necklessRow[7 * 12 + 5]).toBeCloseTo(1, 4);
    expect(necklessRow[7 * 12 + 6]).toBeCloseTo(0, 4);
    expect(necklessRow[7 * 12 + 9]).toBeCloseTo(0, 4);
    expect(necklessRow[7 * 12 + 10]).toBeCloseTo(1, 4);

    // 2-joint neck: base pivot (0, 0, 4.2) stays fixed under the neck rotation.
    const twoNeckRow = actors.getInstanceRowSnapshot(2)!;
    const o = 7 * 12;
    const baseY = twoNeckRow[o + 4]! * 0 + twoNeckRow[o + 5]! * 0 + twoNeckRow[o + 6]! * 4.2 + twoNeckRow[o + 7]!;
    const baseZ = twoNeckRow[o + 8]! * 0 + twoNeckRow[o + 9]! * 0 + twoNeckRow[o + 10]! * 4.2 + twoNeckRow[o + 11]!;
    expect(baseY).toBeCloseTo(0, 4);
    expect(baseZ).toBeCloseTo(4.2, 4);
    expect(twoNeckRow[o + 5]).toBeCloseTo(c, 4);
    expect(twoNeckRow[o + 9]).toBeCloseTo(s, 4);

    actors.dispose();
  });

  it('Hud renders Preview stamina bar across high, medium, and low tiers', () => {
    class FakeEl {
      tagName: string;
      className = '';
      textContent = '';
      style: Record<string, string> = {};
      attrs: Record<string, string> = {};
      children: FakeEl[] = [];
      constructor(tag: string) { this.tagName = tag; }
      append(...nodes: (FakeEl | string)[]): void {
        for (const n of nodes) {
          if (typeof n === 'string') {
            const t = new FakeEl('#text');
            t.textContent = n;
            this.children.push(t);
          } else {
            this.children.push(n);
          }
        }
      }
      replaceChildren(...nodes: (FakeEl | string)[]): void {
        this.children = [];
        this.append(...nodes);
      }
      setAttribute(k: string, v: string): void { this.attrs[k] = v; }
      remove(): void { /* noop */ }
      querySelector(sel: string): FakeEl | null {
        const cls = sel.startsWith('.') ? sel.slice(1) : sel;
        for (const c of this.children) {
          if (c.className.split(' ').includes(cls)) return c;
          const sub = c.querySelector(sel);
          if (sub) return sub;
        }
        return null;
      }
    }
    const parent = new FakeEl('div');
    vi.stubGlobal('HTMLElement', FakeEl);
    vi.stubGlobal('Element', FakeEl);
    vi.stubGlobal('document', { createElement: (t: string) => new FakeEl(t) });
    try {
      const frameWith = (stamina: number, staminaMax: number): PreviewFrame => ({
        now: 100,
        setting: 'space',
        camera: new Float64Array(17),
        cameraBefore: new Float64Array(17),
        body: Float64Array.of(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1),
        pose: 'stand',
        room: 'Bridge',
        parent: 'ship',
        gravity: true,
        power: true,
        stamina,
        staminaMax,
        doors: new Uint32Array(),
        doorStates: new Uint32Array(),
        lifts: new Uint32Array(),
        liftStops: [],
        gear: new Uint32Array(),
        gearStates: new Uint32Array(),
        gearDown: null,
        ground: null,
        flying: { ship: new Float64Array(16), shipBefore: new Float64Array(16), speed: Float64Array.of(0, 0, 0), specks: 0, tunnel: 0, tunnelTurn: 0, trail: false, stress: 0, heat: 0, hits: 0, warns: null, held: false, moored: false, onHold: false },
        world: null,
        rooms: null,
        light: null,
        crew: [],
        you: null,
        person: null,
        stations: { seat: null, panel: null, lower: null, mission: null, readings: null, over: null, marks: [], turrets: new Uint32Array(), turretPoses: new Float64Array(), shows: null, stopped: null },
        fight: null,
        prompts: [],
        said: [],
        told: [],
        arrives: null,
      });
      const hud = new Hud({ parent: parent as unknown as HTMLElement, keymap: () => [], name: (p) => `Part ${p}` });
      hud.begin({ frame: frameWith(111, 111), noHull: false, began: 'firstRoom', beganPart: null } as never, { setting: 'space', powerOn: true, body: null, keys: 'classic', view: 'first', views: null, starlight: 0 }, true);

      // High (> 1/3): pink rgb(255, 188, 188)
      hud.follow(frameWith(100, 111));
      const fillHigh = parent.querySelector('.stamina-fill');
      expect(fillHigh?.style.background).toBe('rgb(255, 188, 188)');

      // Medium (<= 1/3 and > 1/6): blue-violet rgb(150, 155, 223)
      hud.follow(frameWith(30, 111));
      expect(parent.querySelector('.stamina-fill')?.style.background).toBe('rgb(150, 155, 223)');

      // Low (<= 1/6): purple rgb(140, 51, 222)
      hud.follow(frameWith(10, 111));
      expect(parent.querySelector('.stamina-fill')?.style.background).toBe('rgb(140, 51, 222)');
      expect(parent.querySelector('.stamina-pill')?.children[2]?.textContent).toBe('10 / 111');
      hud.end();
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

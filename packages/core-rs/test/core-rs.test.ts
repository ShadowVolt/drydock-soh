// SPDX-License-Identifier: MIT
// The module itself: the committed modules are the ones pinned, they import only
// what the loader gives and export only what it speaks, the ABI matches, the module runs wasm's 128-bit SIMD, and the
// package imports nothing beyond its own files, core's error class and the game's two compressors.
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { CORE_ABI, CORE_RS_HARNESS_WASM_SHA256, CORE_RS_WASM_SHA256, loadCore, loadCoreFromBytes, loadCoreSync } from '../src/index';
import { checkedHarnessBytes } from '../src/loader';

const wasm = new Uint8Array(readFileSync(new URL('../core-rs.wasm', import.meta.url)));
const harness = new Uint8Array(readFileSync(new URL('../core-rs-harness.wasm', import.meta.url)));
const sha256 = (b: Uint8Array): string => createHash('sha256').update(b).digest('hex');

/** The boundary's exports (rust/src/boundary.rs), which src/index.ts speaks. */
const EXPORTS = ['function dd_abi', 'function dd_alloc', 'function dd_call', 'function dd_free', 'function dd_live', 'function dd_panic_len',
  'function dd_panic_ptr', 'function dd_reserve', 'function dd_result_free', 'function dd_result_len', 'function dd_result_ptr', 'memory memory'];

describe('core-rs', () => {
  it('the committed modules are the ones pinned', () => {
    expect(sha256(wasm)).toBe(CORE_RS_WASM_SHA256);
    expect(sha256(harness)).toBe(CORE_RS_HARNESS_WASM_SHA256);
    expect(CORE_RS_HARNESS_WASM_SHA256).not.toBe(CORE_RS_WASM_SHA256);
    // The builds of this commit: a rebuild that gives other bytes changes these, with its reason.
    // Task 3: the wire's wtf16 strings and keys, the key-order map's hash index, and the js.* harness ops. Its fix
    // round 1: the harness module's js.sortTyped op (the main module is unchanged). Fix round 2: the license comment
    // lines added at the top of jsmath.rs and jsnum.rs move the harness module's panic line numbers (the main module is unchanged).
    // Task 5: mat4 and units, with their h: ops in the harness module; the wire's check of a key's length (a panic
    // message in both); fused_mul_add's infinite z and its dead code gone (atan2, in both).
    // Its fix round 1: the wire's undefined, map, set and i32s (wire.rs, and json.rs's text of them), in both.
    // Its fix round 2: the h: ops give back the arguments a function writes, and harness.sortInto (the main module is unchanged).
    // Unit 1A: the allocator, dd_reserve and dd_live; then the format layer and zlib-rs.
    // The release of 2026-12-22: the whole core, which the app and the tools run on.
    // The same day: Interior and Preview, joined. Then the fixes of its review, built on the box.
    // Then Preview with the stations, the flight and the firing on, for wave 3's testing. Then the fixes of its review.
    // The round of fixes of wave 5's testing (2026-12-23).
    // What the checks tell can be ignored, crew paths go round what crew run into, and the last mends before 1.0.0 (2026-12-23).
    // Panel lines follow their hull again, and the pilot's roll with the bow straight up or down (2026-12-23).
    // New: a command seat as any other station, the tiles and pictures of new rooms and shapes (2026-12-23).
    // Live wall screens, the crew's chat and names, the floor's choice and tiles kept by a resize, rims and shores without teeth (2026-12-23).
    // The last branches before the final 1.0.0: ties, rooms' ramps, things on edge, panel lines on rounded hulls (2026-12-23).
    // Panel lines are bound as before 894d77c6, no slot stays open beside a ramp, and a library texture goes on the slot that shows it (2026-12-23).
    // New rooms and shapes can be plain, panel lines go whole with the hull that most of a piece lies on, doors and lifts of rooms have tiles of 2 m, unnamed rooms with a station break (2026-12-23).
    // What hangs off a hull turns and grows with it (2026-12-23).
    // The strips and pieces of a finished picture; saved furniture keeps its names (2026-12-23).
    // Map to Best Strips and True size answer through the module, leaving by a ramp (2026-12-23).
    // Strips lie straight on walls with doorways, on flat places cut in wedges and alike on rows alike (2026-12-23).
    // What a texture's strips are used for, a guess that joins the parts of a strip, areas in the palette report (2026-12-23).
    // Free room inside a hull, walls moved together, heights that follow the deck above, twins, ceilings that glow, four notes on ways (2026-12-23).
    // Hull forms that keep their sections, what stands on them, outfits, pieces and working places (2026-12-23).
    // A new hull form in one flat color (2026-12-24).
    // Hulls of one body, rooms by hand, hallways with cross-sections, player size; outfits and decks out (2026-12-24).
    // Room-prefix preservation, #osm1-x- reservation, display-pack tags, #osm1-x-sys- markers, and setModPacks (2026-12-29).
    // API 1.2 display tags: #osd2- / #osm1- -f/-holo modifiers, "sys" reserved display pack, raise10/holo in displays.tagged (2026-12-29).
    // API 1.3 multi-archetype FigureSet, deterministic .osma math, preview.modWalk (vec3 helpers), and preview.serverActors (2026-12-30).
    // Floor-origin standing rest_bones (+hip_height), per-bone joint_pivots, DNA3 morphology & native non-humanoid poses (2026-12-30).
    // Canonical OSM_EDGE_* / OSM_SPOT_* enums and non-collinear lift-stop vestibule/gravity resolution in preview.modWalk (2026-12-30).
    // ShipAsks roomGrids, slope filter (0.65), first-person player body, creature flying (Fly/FlyFast/Glide/Hover), and Preview stamina bar (2026-12-30).
    expect(CORE_RS_WASM_SHA256).toBe('9181d517fc98b2f6f02120447cc1bba2e8beddd5391612771227d806d3a087b7');
    expect(CORE_RS_HARNESS_WASM_SHA256).toBe('0e4243b14b8455c181bf8437a0d77184b6a806aa83d9301de23b4d0be9ceb4df');
  });

  it('each opens a design, saves it and opens what it saved', () => {
    // A module can load, answer its smaller ops and still trap here: one built with link-time optimizing did (2026-12-22).
    const file = new Uint8Array(readFileSync(new URL('./fixtures/older-release/pack/Ship.SoH', import.meta.url)));
    for (const core of [loadCoreFromBytes(wasm), loadCoreFromBytes(harness)]) {
      const open = (bytes: Uint8Array<ArrayBuffer>): number => core.call('format.load', { bytes }) as number;
      const first = open(file);
      for (const version of [1, 2]) {
        const saved = core.call('format.save', { design: first, version }) as Uint8Array<ArrayBuffer>;
        const again = open(saved);
        expect(core.call('format.view', { design: again })).toEqual(core.call('format.view', { design: first }));
        core.call('format.close', again);
      }
      core.call('format.close', first);
    }
  });

  it('loadCoreFromBytes loads a module the pins refuse (mutate.mjs builds one), and keeps nothing', () => {
    // The harness module with a custom section appended (id 0, size 3, a name of 2 bytes): another file, the same code.
    const other = new Uint8Array([...harness, 0, 3, 2, 0x64, 0x64]);
    expect(() => checkedHarnessBytes(other)).toThrow(/not the build/);
    const a = loadCoreFromBytes(other);
    expect(a.call('harness.echo', [1, 'x'])).toEqual([1, 'x']);
    expect(a.ported()).toEqual(loadCoreSync({ harness: true }).ported());
    // Another instance each time.
    const b = loadCoreFromBytes(other);
    a.call('harness.grow', { bytes: 80 << 20 });
    expect(a.memoryBytes()).toBeGreaterThan(b.memoryBytes());
  });

  it('a harness module file of another build is refused', () => {
    expect(checkedHarnessBytes(harness.slice())).toEqual(harness);
    const stale = harness.slice();
    stale[stale.length - 1]! ^= 1;
    expect(() => checkedHarnessBytes(stale)).toThrow(/not the build src\/core-rs.bytes.ts pins/);
    expect(() => checkedHarnessBytes(wasm.slice())).toThrow(/not the build/);
  });

  it('the module loads, its ABI matches, and it runs a SIMD instruction', async () => {
    for (const core of [loadCoreSync(), await loadCore(), loadCoreSync({ harness: true }), await loadCore({ harness: true })]) {
      expect(core.abi).toBe(CORE_ABI);
      // abi.simd adds two i32x4 lanes and multiplies by three with wasm's v128 instructions (rust/src/ops.rs).
      const out = core.call('abi.simd', { a: Uint32Array.of(1, 2, 3, 0xffff_ffff), b: Uint32Array.of(10, 20, 30, 2) });
      expect(out).toEqual(Uint32Array.of(33, 66, 99, 3));
      expect(core.memoryBytes()).toBeGreaterThan(0);
    }
    // And the engine runs SIMD at all: a module whose one function returns i32x4.extract_lane 0 of v128.const 7, 0, 0, 0.
    const simd = Uint8Array.from([
      0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7f, 0x03, 0x02, 0x01, 0x00,
      0x07, 0x05, 0x01, 0x01, 0x66, 0x00, 0x00, 0x0a, 0x19, 0x01, 0x17, 0x00, 0xfd, 0x0c, 0x07, 0x00, 0x00, 0x00, 0x00,
      0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xfd, 0x1b, 0x00, 0x0b,
    ]);
    const f = new WebAssembly.Instance(new WebAssembly.Module(simd), {}).exports.f as () => number;
    expect(f()).toBe(7);
  });

  it('it exports the boundary and its memory, and imports at most the two compressors and the files it draws with', () => {
    for (const bytes of [wasm, harness]) {
      const m = new WebAssembly.Module(bytes);
      // The harness module has one more: dd_math, jsmath's functions with no wire, for the harness's Math patch.
      const want = bytes === harness ? [...EXPORTS, 'function dd_math'].sort() : EXPORTS;
      expect(WebAssembly.Module.exports(m).map((e) => `${e.kind} ${e.name}`).sort()).toEqual(want);
      for (const i of WebAssembly.Module.imports(m)) expect(`${i.kind} ${i.module}.${i.name}`).toMatch(/^function env\.((zlib|zstd|file)_size|file_take)$/);
    }
    // The harness module calls both (harness.zlibSize, harness.zstdSize), so it imports them.
    expect(WebAssembly.Module.imports(new WebAssembly.Module(harness)).map((i) => `${i.module}.${i.name}`).sort()).toEqual(['env.file_size', 'env.file_take', 'env.zlib_size', 'env.zstd_size']);
  });

  it('ported() lists every op by name, sorted, and the harness ops only in the harness module', () => {
    const main = loadCoreSync().ported();
    expect(main).toEqual([...main].sort());
    expect(main).toEqual(expect.arrayContaining(['abi.ported', 'abi.simd', 'kernels.planArrangement']));
    expect(main.filter((n) => n.startsWith('harness.') || n.startsWith('h:'))).toEqual([]);
    const h = loadCoreSync({ harness: true }).ported();
    const js = ['js.caseMap', 'js.hypot', 'js.lenUtf16', 'js.math', 'js.numText', 'js.parse', 'js.parseNumber', 'js.reparse', 'js.sortStrings', 'js.sortTyped', 'js.stringify'];
    expect(h).toEqual([...h].sort());
    expect(h).toEqual(expect.arrayContaining([...main]));
    // Of the `harness.` ops only those of the boundary, which this package's tests call.
    expect(h).toEqual(expect.arrayContaining(['harness.echo', 'harness.fail', 'harness.fill', 'harness.give', 'harness.grow', 'harness.sortInto', 'harness.step', 'harness.take', 'harness.trap', 'harness.zlibSize', 'harness.zstdSize']));
    expect(h.filter((n) => n.startsWith('js.'))).toEqual(js);
    expect(h.filter((n) => n.startsWith('h:'))).toEqual(expect.arrayContaining(['h:mat4.multiply', 'h:units.FEET_PER_METER']));
  });

  it('each load is a fresh instance with its own memory', () => {
    const a = loadCoreSync({ harness: true });
    const b = loadCoreSync({ harness: true });
    a.call('harness.grow', { bytes: 80 << 20 });
    expect(a.memoryBytes()).toBeGreaterThan(b.memoryBytes());
  });

  it('the package imports only its own files, core\'s error class and the compressors\'', () => {
    const dir = new URL('../src/', import.meta.url);
    for (const f of readdirSync(dir).filter((n) => n.endsWith('.ts'))) {
      const text = readFileSync(new URL(f, dir), 'utf8');
      for (const m of text.matchAll(/\b(?:from|import)\s*\(?\s*['"]([^'"]+)['"]/g)) {
        expect(m[1], `${f} imports ${m[1]}`).toMatch(/^(\.\/|@drydock-soh\/core\/errors$|@drydock-soh\/(zlib|zstd)-wasm$)/);
      }
    }
  });
});

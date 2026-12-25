// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
// The game's blueprint v2 size check (rust/src/checks/blueprint_v2.rs) and v2 face list (format/face_list_v2.rs): cases
// with the game's numbers (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:79-121), then what the game's own code gives,
// built on the Linux machine by a recorder of the game code (not in this repository), for the synthetic fixtures (test/fixtures/bpv2/) and for the samples, whose
// results are in $SOH_SAMPLES/bpv2/: payloads, frames and sizes, byte for byte.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it, vi } from 'vitest';
import { zlibSize } from '@drydock-soh/zlib-wasm';
import { zstdCompress, zstdSize } from '@drydock-soh/zstd-wasm';
import * as api from '../../src/api/index';
import { itWith, sampleFile } from '../../../../tools/test/files';
import { inner } from '../../../../tools/test/inner';
import { sha256 } from '../../../../tools/test/soh-file';
import { BPV2_FIXTURES, Bytes, doorDesign, facesDesign, noisyDesign } from './bpv2-fixtures';

// zstd-wasm as it is, with the calls the core makes of it counted, and one made to fail.
vi.mock('@drydock-soh/zstd-wasm', async (load) => {
  const m = await load<typeof import('@drydock-soh/zstd-wasm')>();
  return { ...m, zstdSize: vi.fn(m.zstdSize) };
});

type Check = api.CompressedSizeCheck;
/** Header and length: what the game counts beside a zstd frame, and beside a zlib stream. */
const HEADER = 14, ZLIB_LENGTH = 4;
const base = (c: Partial<Check>): Check => ({
  rule: 'client', limit: 0, ceiling: 0, zlib: 0, v2: -1, v2Bound: -1, v2Estimate: -1, codec: 'none',
  ok: false, percent: 0, shown: 0, shownLimit: 0, reportError: false, caveat: '', exact: true, ...c,
});
const judgeSize = (c: Check): Check => inner('blueprint-v2.judgeSize', c);
const encodeOld = (d: api.Design): Uint8Array => inner('design.encodeDesign', d);
const encodeV2 = (d: api.Design): Uint8Array => inner('design.encodeDesign', d, { faceLists: 'v2' });
const decode = (payload: Uint8Array): api.Design => inner('design.decodeDesign', payload);

describe('the size rule', () => {
  it("compressBound matches the game's", () => {
    expect([0, 1000, 131072, 2 ** 32].map((n) => inner('blueprint-v2.compressBound', n))).toEqual([64, 1066, 131584, 4311744512]);
  });

  it('sizePercent truncates as Percent does', () => {
    expect([[13_999_999, 14_000_000], [14_140_000, 14_000_000], [5, 50]].map(([n, of]) => inner('blueprint-v2.sizePercent', n, of))).toEqual([99, 101, 5]);
  });

  it('applyClientMargin takes 2% off the ceiling, and off the limit without the exact zstd', () => {
    const c = base({ limit: 14_000_000, ceiling: 28_000_000 });
    expect(inner('blueprint-v2.applyClientMargin', c, false)).toMatchObject({ ceiling: 27_440_000, limit: 13_720_000 });
    expect(inner('blueprint-v2.applyClientMargin', c, true)).toMatchObject({ ceiling: 27_440_000, limit: 14_000_000 });
  });

  it('judgeSize on the client rule shows the larger share', () => {
    const c = base({ limit: 14_000_000, ceiling: 27_440_000, zlib: 10_000_000, v2: -1, v2Bound: 9_000_000, v2Estimate: 8_000_000 });
    expect(judgeSize(c)).toMatchObject({ ok: true, percent: 57, shown: 8_000_000, shownLimit: 14_000_000, reportError: false });
    expect(judgeSize({ ...c, v2: 14_100_000, v2Bound: 15_000_000 })).toMatchObject({ ok: false, percent: 100, shown: 14_100_000, shownLimit: 14_000_000, reportError: true });
  });

  it('the old rule reports only past 100 whole percent', () => {
    expect(judgeSize(base({ rule: 'old', limit: 14_000_000, zlib: 14_100_000 }))).toMatchObject({ ok: false, percent: 100, reportError: false });
  });
});

describe('the v2 face list', () => {
  /** A face list as the game's files have it (AuScFaceList::operator<<, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:3805-3821). */
  function faceList(faces: readonly api.Face[]): Uint8Array {
    const b = new Bytes().u32(faces.length);
    for (const f of faces) {
      b.u8(f.type).raw(f.attr);
      if (f.type === 3) {
        b.u32(f.edges.length);
        for (const e of f.edges) b.raw(e);
        b.u32(f.tris.length);
      }
      for (const v of f.tris.flat()) b.f64(...v.pos).f32(v.uv[0]).f32(v.uv[1]).f64(...v.normal).raw(v.extra);
    }
    return b.done();
  }

  it('round-trips every face kind and trailer', () => {
    const old = faceList(facesDesign().parts[0]!.faces);
    const block = inner<Uint8Array | null>('face-list-v2.faceListV2', old);
    expect(block).not.toBeNull();
    expect([...inner<Uint8Array>('face-list-v2.faceListFromV2', block)]).toEqual([...old]);
    // The quad's shared corners and the repeated trailers are stored once: the block is smaller than the list.
    expect(block!.length).toBeLessThan(old.length);
  });

  it('a corner trailer bit the game never writes fails the encode, as Encode does', () => {
    const f = facesDesign().parts[0]!.faces[0]!, [a, b, c] = f.tris[0]!;
    expect(inner('face-list-v2.faceListV2', faceList([{ ...f, tris: [[{ ...a!, extra: Uint8Array.of(0x01, 7) }, b!, c!]] }]))).toBeNull();
  });
});

describe('the check on a design', () => {
  it('a design is checked as an exact-zstd client', () => {
    const d = facesDesign();
    const c = api.compressedSizeCheck(d);
    expect(c).toMatchObject({ rule: 'client', limit: 14_000_000, ceiling: 27_440_000, codec: 'none', v2: -1 });
    expect(c.v2Estimate).toBe(HEADER + zstdCompress(encodeV2(d), 3).length);
  });

  it('memoryBreakdown never runs zstd, and passes on the figure it is given', () => {
    const d = facesDesign();
    vi.mocked(zstdSize).mockClear();
    expect(api.memoryBreakdown(d).compressed).toBeNull();
    expect(zstdSize).not.toHaveBeenCalled();
    const c = api.compressedSizeCheck(d);
    expect(zstdSize).toHaveBeenCalled();
    expect(api.memoryBreakdown(d, { compressed: c }).compressed).toEqual(c);
  });

  it('past the bound, the quick figure is the level-3 frame and says it is not final; the default is the exact level-19 one', () => {
    const d = noisyDesign();
    const v2 = encodeV2(d);
    expect(api.compressedSizeCheck(d, { exact: false })).toMatchObject({ codec: 'zstd', exact: false, v2: HEADER + zstdCompress(v2, 3).length, v2Estimate: -1 });
    expect(api.compressedSizeCheck(d)).toMatchObject({ codec: 'zstd', exact: true, v2: HEADER + zstdCompress(v2, 19).length });
    // Under the bound the game's own figure is the level-3 estimate, so it is final either way.
    expect(api.compressedSizeCheck(facesDesign(), { exact: false }).exact).toBe(true);
  });

  it('a zstd failure at the size falls back to zlib 9 with the header, and at the estimate leaves it unmeasured, as FinishSize does', () => {
    const boom = (): never => {
      throw new Error('zstd: out of memory');
    };
    // Renamed, so that no size made for the plain fixture is reused.
    const named = (d: api.Design, name: string): api.Design => api.applyEdit(d, api.setDesignProperties({ name })).design;
    const noisy = named(noisyDesign(), 'Noisy zlib'), faces = named(facesDesign(), 'Faces zlib');
    vi.mocked(zstdSize).mockImplementationOnce(boom);
    expect(api.compressedSizeCheck(noisy)).toMatchObject({ codec: 'zlib', exact: true, v2: HEADER + ZLIB_LENGTH + zlibSize(encodeV2(noisy), 9) });
    vi.mocked(zstdSize).mockImplementationOnce(boom);
    // With no estimate the bound decides, as Judge does.
    expect(api.compressedSizeCheck(faces)).toMatchObject({ codec: 'none', v2: -1, v2Estimate: -1, ok: true });
  });

  it('the payload after an edit is the one a design just loaded gives, though only what changed is written anew', () => {
    const d = api.loadDesign(api.saveDesign(api.applyEdit(doorDesign(), api.addPartOfType('Hull', { faces: api.box([5, 0, 0], [8, 2, 2]) })).design));
    api.compressedSizeCheck(d);
    const hull = d.parts.find((p) => p.type === api.PART_TYPES.Hull)!.id;
    const e = api.applyEdit(d, api.transformParts([hull], api.translation([1, 0, 0]))).design;
    const { zlib, v2Bound, v2Estimate } = api.compressedSizeCheck(e);
    expect({ zlib, v2Bound, v2Estimate }).toEqual({
      zlib: ZLIB_LENGTH + zlibSize(encodeOld(e), 6), v2Bound: HEADER + inner<number>('blueprint-v2.compressBound', encodeV2(e).length), v2Estimate: HEADER + zstdCompress(encodeV2(e), 3).length,
    });
    expect(sha256(encodeV2(e))).toBe(sha256(encodeV2(api.loadDesign(api.saveDesign(e)))));
  });

  it('a design that lists a part twice has the payload of one with a copy of it', () => {
    for (const d of [facesDesign(), doorDesign()].map((x) => ({ ...x }))) {
      const a = d.parts[0]!;
      expect(sha256(encodeV2({ ...d, parts: [...d.parts, a] }))).toBe(sha256(encodeV2({ ...d, parts: [...d.parts, structuredClone({ ...a })] })));
    }
  });
});

describe('the near-limit warning', () => {
  const near = (c: Partial<Check>): api.Problem | null => inner('textures.compressedNearLimit', base({ limit: 14_000_000, shownLimit: 14_000_000, ok: !c.reportError, ...c }));
  const QUICK = inner<string>('blueprint-v2.QUICK_FIGURE_NOTE');

  it('starts 1% below the limit the figure is shown against, and gives way to the error', () => {
    expect(near({ shown: 13_859_999 })).toBeNull();
    const p = near({ shown: 13_860_000 })!;
    expect(p).toMatchObject({ id: 'compressed-size-near-limit', severity: 'warning', blocksFinalize: false, source: 'designer', title: inner('blueprint-v2.COMPRESSED_NEAR_LIMIT_TEXT') });
    expect(near({ shown: 14_000_000 })).not.toBeNull();
    expect(near({ shown: 14_000_001, reportError: true })).toBeNull();
    expect(api.PROBLEM_IDS['compressed-size-near-limit']).toMatchObject({ severity: 'warning', blocksFinalize: false });
  });

  it('says when its figure is an estimate, and not when it is exact', () => {
    expect(near({ shown: 13_900_000, caveat: 'the caveat', exact: false })!.detail).toContain(QUICK);
    expect(near({ shown: 13_900_000, caveat: 'the caveat' })!.detail).not.toContain(QUICK);
  });
});

// ------------------------------------------------------------------ the game's own code

/** Recorded output from the game code for one design. */
interface GameSizeCheck {
  m_Rule: number; m_Limit: number; m_Ceiling: number; m_Zlib: number; m_V2: number; m_V2Bound: number; m_V2Estimate: number;
  m_Codec: number; m_Ok: boolean; m_Percent: number; m_Shown: number; m_ShownLimit: number; reportError: boolean;
}
interface Oracle {
  zstdVersion: number;
  old: { bytes: number; zlib6: number; sha256: string };
  v2: { zstd19: number; zstd3: number; zstd19Sha256: string; zstd3Sha256: string; encodeError: string; sha256: string };
  client: GameSizeCheck;
  new: GameSizeCheck;
}
const FIXTURES = fileURLToPath(new URL('../fixtures/bpv2', import.meta.url));
/** A file the oracle wrote: the committed copy, else the one beside the samples; null when neither is there. */
function oracleFile(file: string): Uint8Array | null {
  const beside = sampleFile(join('bpv2', file));
  const path = existsSync(join(FIXTURES, file)) ? join(FIXTURES, file) : beside;
  return path && existsSync(path) ? new Uint8Array(readFileSync(path)) : null;
}
const sized = (g: GameSizeCheck): Partial<Check> => ({
  rule: (['old', 'new', 'client'] as const)[g.m_Rule]!, limit: g.m_Limit, ceiling: g.m_Ceiling, zlib: g.m_Zlib, v2: g.m_V2, v2Bound: g.m_V2Bound, v2Estimate: g.m_V2Estimate, codec: (['none', 'zstd'] as const)[g.m_Codec]!,
});
const judged = (g: GameSizeCheck): Partial<Check> => ({ ok: g.m_Ok, percent: g.m_Percent, shown: g.m_Shown, shownLimit: g.m_ShownLimit, reportError: g.reportError });

/** The first place where a v2 payload differs from the game's. */
function firstDiff(mine: Uint8Array, game: Uint8Array | null): string {
  if (!game) return 'the hash differs';
  const at = mine.findIndex((x, i) => x !== game[i]);
  return `first difference at byte ${at < 0 ? Math.min(mine.length, game.length) : at} of ${mine.length} (the game's ${game.length})`;
}

/**
 * Synthetic fixtures that Drydock writes exactly as the game packs them: no images, which the game writes again with Qt's
 * PNG writer when it loads a file, and no part with several state meshes, which it writes back in its QHash's order.
 */
const WRITTEN_AS_THE_GAME: Readonly<Record<string, () => api.Design>> = { empty: BPV2_FIXTURES.empty!, faces: facesDesign };

describe.each([...Object.keys(BPV2_FIXTURES), 'Normandy'])("%s by the game's own packer", (name) => {
  const json = oracleFile(`${name}.json`), gameOld = oracleFile(`${name}.old.bin`);
  const o = json && (JSON.parse(new TextDecoder().decode(json)) as Oracle);
  const run = (what: string, fn: (o: Oracle, d: api.Design) => void): void => itWith(what, [json, gameOld], () => fn(o!, decode(gameOld!)));

  run("the v2 payload equals the game's byte for byte", (o, d) => {
    // The game's own payload, read by the core and written again: the old one byte for byte, and with every face list,
    // state meshes included, in the v2 layout, the game's v2 payload byte for byte.
    expect(sha256(encodeOld(d)), 'the old payload round-trips').toBe(o.old.sha256);
    const v2 = encodeV2(d);
    expect(sha256(v2), firstDiff(v2, oracleFile(`${name}.v2.bin`))).toBe(o.v2.sha256);
    expect(o.v2.encodeError).toBe('');
    const mine = WRITTEN_AS_THE_GAME[name]?.();
    if (mine) expect([encodeOld(mine), encodeV2(mine)].map(sha256)).toEqual([o.old.sha256, o.v2.sha256]);
  });

  run("the WebAssembly zstd frames equal the game's byte for byte", (o, d) => {
    expect(o.zstdVersion).toBe(10507);
    const v2 = encodeV2(d);
    for (const [level, length, hash] of [[19, o.v2.zstd19, o.v2.zstd19Sha256], [3, o.v2.zstd3, o.v2.zstd3Sha256]] as const) {
      const frame = zstdCompress(v2, level);
      expect([frame.length, sha256(frame)], `level ${level}`).toEqual([length, hash]);
      const game = oracleFile(`${name}.v2.zst${level}`);
      if (game) expect(sha256(game)).toBe(hash);
    }
  });

  run("the size check equals the game's in every field", (o, d) => {
    for (const g of [o.client, o.new]) expect(judgeSize(base(sized(g)))).toMatchObject(judged(g));
    // With the game's old figure given, and with Drydock's own, which is of the same zlib.
    for (const g of [o.client, o.new]) for (const zlib of [o.old.zlib6, undefined]) {
      expect(api.compressedSizeCheck(d, { rule: sized(g).rule!, ...(zlib !== undefined && { zlib }) })).toMatchObject({ ...sized(g), ...judged(g) });
    }
  });
});

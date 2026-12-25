// SPDX-License-Identifier: MIT
// `soh render`'s options reach the renderer: each writes the PNG the same RenderOptions give.
import { afterAll, afterEach, describe, expect, it, vi } from 'vitest';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { createHash } from 'node:crypto';
import { join } from 'node:path';
import { crc32 } from 'node:zlib';
import * as api from '@drydock-soh/core/api';
import { gameSourceDir, itWith } from '../../../../tools/test/files';
import { decodePng, encodePng } from '../../../../tools/test/png';
import { main } from '../../src/cli/soh';

const { withPngText } = api;
/** A picture of one color. */
const plainPng = (w: number, h: number, rgb: readonly number[] = [0, 0, 0]): Uint8Array => encodePng(w, h, Uint8Array.from({ length: 3 * w * h }, (_, i) => rgb[i % 3]!));

const dir = mkdtempSync(join(tmpdir(), 'soh-render-'));
afterEach(() => vi.restoreAllMocks());
afterAll(() => rmSync(dir, { recursive: true, force: true }));

const white = { spec: 1, a: 65535, r: 65535, g: 65535, b: 65535, pad: 0 };
let d = api.newDesign('spacecraft', 'Options');
for (const [x, theme] of [[0, 0], [12, 2]] as const) {
  d = api.applyEdit(d, api.addPartOfType('Hull', { faces: api.box([x, 0, 0], [x + 8, 8, 8]) })).design;
  d = api.applyEdit(d, api.setFaceAttributes(d.parts[d.parts.length - 1]!.id, 'all', { colorTheme: theme, paint: white, shine: 6, reflectivity: 0.6 } as never)).design;
}
for (const [x, type] of [[4, 'EmpireName'], [16, 'EmpireFlag']] as const) d = api.applyEdit(d, api.addPartOfType(type, { at: [x, 4, 8.02], facing: [0, 0, 1], size: [6, 4], up: [0, 1, 0] } as never)).design;
const file = join(dir, 'options.SoH'), flag = join(dir, 'flag.png');
writeFileSync(file, api.saveDesign(d));
writeFileSync(flag, plainPng(4, 2, [0, 200, 0]));

const run = (args: string[]): { code: number; png: Uint8Array | null; err: string } => {
  const out = join(dir, 'out.png');
  rmSync(out, { force: true });
  let err = '';
  vi.spyOn(console, 'log').mockImplementation(() => undefined);
  vi.spyOn(console, 'error').mockImplementation((x: unknown) => void (err += String(x)));
  const code = main(['render', file, out, '--size', '96', ...args]);
  let png: Uint8Array | null = null;
  try {
    png = new Uint8Array(readFileSync(out));
  } catch {
    // refused
  }
  return { code, png, err };
};

describe('soh render', () => {
  const top = ['--view', 'top'];
  const cases: [string, string[], object][] = [
    ['--look edit', ['--look', 'edit'], { look: 'edit' }],
    ['--look flight', ['--look', 'flight'], { look: 'flight' }],
    ['--background dark', ['--background', 'dark'], { background: 'dark' }],
    ['--empire', ['--empire', 'The Commonwealth of Nowhere'], { empire: { name: 'The Commonwealth of Nowhere' } }],
    ['--flag', ['--flag', flag], { empire: { flag: new Uint8Array(readFileSync(flag)) } }],
    ['--single-user-empire', ['--single-user-empire'], { empire: 'single-user' }],
    ['--theme, more than once', ['--theme', 'exteriorPrimary=200,10,60', '--theme', 'exteriorTertiary=1,200,3'], { themeColors: { exteriorPrimary: [200, 10, 60], exteriorTertiary: [1, 200, 3] } }],
    ['--no-outlines', ['--no-outlines'], { outlines: false }],
    ['--textures flat', ['--textures', 'flat'], { textures: 'flat' }],
  ];
  for (const [name, args, o] of cases) {
    // The single-user empire's colors and flag are read from the game's source; without it they are the defaults.
    itWith(name, name === '--single-user-empire' ? [gameSourceDir()] : [], () => {
      const view = 'look' in o && o.look === 'flight' ? 'back' : 'top'; // the ship's own light and two suns, from a side
      const want = api.render(d, { size: 96, view, ...o }), got = run(['--view', view, ...args]);
      expect(got.err).toBe('');
      expect(got.png).toEqual(want);
      expect(got.png).not.toEqual(api.render(d, { size: 96, view }));
    });
  }

  it('--per-pixel and --room-light, on a camera’s eye and target', () => {
    const view = { eye: [-20, -14, 1] as const, target: [8, 4, 4] as const }, at = ['--eye', '-20,-14,1', '--target', '8,4,4'];
    const got = run([...at, '--per-pixel']).png;
    expect(got).toEqual(api.render(d, { size: 96, view, perPixelLighting: true }));
    expect(got).not.toEqual(api.render(d, { size: 96, view }));
    for (const on of [true, false]) expect(run([...top, '--cutaway', '--room-light', on ? 'on' : 'off']).png).toEqual(api.render(d, { size: 96, view: 'top', cutaway: true, roomLight: on }));
  });

  it('--doors, --gear and --door', () => {
    expect(run([...top, '--doors', 'open', '--gear', 'retracted']).png).toEqual(api.render(d, { size: 96, view: 'top', state: { doors: 'open', gear: 'retracted', canUnlockDoors: true } }));
    const door = run([...top, '--door', '1=open']);
    expect(door.code).toBe(1);
    expect(door.err).toMatch(/no door with part id 1/);
  });

  it('what it can’t read is refused, with a reason', () => {
    for (const args of [['--look', 'space'], ['--look'], ['--background', 'blue'], ['--theme', 'hull=1,2,3'], ['--theme', 'exteriorPrimary=1,2'], ['--theme', 'exteriorPrimary'], ['--room-light', 'maybe'], ['--doors', 'ajar'], ['--gear', 'up'], ['--door', '8710'], ['--door', '8710=half'], ['--eye', '1,2'], ['--eye', '1,2,3'], ['--target', '1,2,3'], ['--eye', '1,2,x', '--target', '1,2,3'], ['--flag', join(dir, 'none.png')], ['--single-user-empire', '--empire', 'Ours'], ['--flag', flag, '--single-user-empire']]) {
      const r = run(args);
      expect(r.code, args.join(' ')).toBe(1);
      expect(r.png, args.join(' ')).toBeNull();
      expect(r.err.length).toBeGreaterThan(10);
    }
  });
});

/** Every tEXt chunk of `png` in order, as [keyword, text], each with its CRC checked. */
const textChunks = (png: Uint8Array): [string, string][] => {
  const out: [string, string][] = [];
  const dv = new DataView(png.buffer, png.byteOffset, png.byteLength);
  for (let at = 8; at + 12 <= png.length; ) {
    const n = dv.getUint32(at), type = String.fromCharCode(...png.subarray(at + 4, at + 8));
    expect(dv.getUint32(at + 8 + n)).toBe(crc32(png.subarray(at + 4, at + 8 + n)));
    if (type === 'tEXt') {
      const body = png.subarray(at + 8, at + 8 + n), z = body.indexOf(0);
      out.push([String.fromCharCode(...body.subarray(0, z)), String.fromCharCode(...body.subarray(z + 1))]);
    }
    at += 12 + n;
  }
  return out;
};

describe('withPngText', () => {
  it('adds one tEXt chunk after IHDR and leaves the image as it was', () => {
    const plain = plainPng(3, 2, [10, 20, 30]);
    const tagged = withPngText(plain, 'drydock-soh-sha256', 'ab'.repeat(32));
    expect(textChunks(tagged)).toEqual([['drydock-soh-sha256', 'ab'.repeat(32)]]);
    expect(tagged.length).toBe(plain.length + 12 + 'drydock-soh-sha256'.length + 1 + 64);
    expect(String.fromCharCode(...tagged.subarray(37, 41))).toBe('tEXt'); // signature 8, IHDR 25, then the length
    expect(decodePng(tagged)).toEqual(decodePng(plain));
  });

  it('refuses a keyword or text PNG does not allow, and bytes that are not a PNG', () => {
    const plain = plainPng(2, 2);
    expect(() => withPngText(plain, '', 'x')).toThrow();
    expect(() => withPngText(plain, 'k'.repeat(80), 'x')).toThrow();
    expect(() => withPngText(plain, ' lead', 'x')).toThrow();
    expect(() => withPngText(plain, 'key', 'a\u0000b')).toThrow();
    expect(() => withPngText(plain, 'key', '€')).toThrow();
    expect(() => withPngText(new Uint8Array(40), 'key', 'x')).toThrow();
  });

  it('the stamp is one tEXt chunk after IHDR, under the key the hook reads, and the picture is untouched', () => {
    // The hook's key: its kSohHashKey, in the library hook repository's pngstamp.h.
    expect(api.LIBRARY_HASH_KEY).toBe('drydock-soh-sha256');
    const plain = api.render(d, { view: 'top', size: 64, labels: false });
    const tagged = api.withPngText(plain, api.LIBRARY_HASH_KEY, 'ab'.repeat(32));
    expect(textChunks(tagged)).toEqual([['drydock-soh-sha256', 'ab'.repeat(32)]]);
    expect(decodePng(tagged)).toEqual(decodePng(plain));
  });
});

describe('soh render --for-library', () => {
  it('writes the same picture with the design file’s SHA-256 in a drydock-soh-sha256 tEXt chunk', () => {
    const plain = run(['--view', 'top']), stamped = run(['--view', 'top', '--for-library']);
    expect(stamped.err).toBe('');
    const sha = createHash('sha256').update(readFileSync(file)).digest('hex');
    expect(textChunks(stamped.png!)).toEqual([['drydock-soh-sha256', sha]]);
    expect(stamped.png).toEqual(withPngText(plain.png!, 'drydock-soh-sha256', sha));
    expect(textChunks(plain.png!)).toEqual([]); // without the flag nothing is added
  });
});

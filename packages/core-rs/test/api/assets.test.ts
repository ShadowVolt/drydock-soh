// SPDX-License-Identifier: MIT
// The game's own files that ship with the core (assets/): the library textures, the pictures and the design models, each
// byte for byte as the official repository has it at OpenShoresMain@ae5f268, with its LICENSE beside it. assets.json holds
// the SHA-256 of each there.
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { TEXTURE_LIBRARY } from '../../src/api/index';
import { officialSourceDir } from '../../../../tools/test/files';
import PINNED from './assets.json' with { type: 'json' };

const ASSETS = fileURLToPath(new URL('../../assets', import.meta.url));
const sha = (path: string): string => createHash('sha256').update(readFileSync(path)).digest('hex');
const COUNTS = { textures: 130, pictures: 973, models: 14 };

describe.each(Object.entries(PINNED))('assets/%s', (folder, pins) => {
  const dir = join(ASSETS, folder), files = Object.keys(pins);
  it('holds these files and a README, and nothing else', () => {
    expect(files).toHaveLength(COUNTS[folder as keyof typeof COUNTS]);
    expect(readdirSync(dir).sort()).toEqual([...files, 'README.md'].sort());
  });
  it('each file is the official one', () => {
    expect(files.filter((f) => sha(join(dir, f)) !== (pins as Record<string, string>)[f])).toEqual([]);
  });
  it('the README names them, says where they are from and under what terms, and the NOTICE lists the folder', () => {
    const readme = readFileSync(join(dir, 'README.md'), 'utf8'), notice = readFileSync(fileURLToPath(new URL('../../../../NOTICE', import.meta.url)), 'utf8');
    for (const words of ['OpenShoresMain@ae5f268', 'LICENSE', 'Shores of Hazeron', 'unchanged']) expect(readme).toContain(words);
    if (folder !== 'textures') expect(files.filter((f) => !readme.includes(f))).toEqual([]);
    expect(notice).toContain(`packages/core-rs/assets/${folder}`);
  });
});

it('assets/bodies holds the official files as they are, 2052 with the LICENSE, under one hash of all', () => {
  const dir = join(ASSETS, 'bodies'), files = readdirSync(dir).filter((f) => f !== 'README.md').sort();
  expect(files).toHaveLength(2052);
  expect(createHash('sha256').update(files.map((f) => `${f} ${sha(join(dir, f))}\n`).join('')).digest('hex')).toBe('b3ad88f3f72bf0a9331558b2a10de4decf003a9f1b6e53893a627d65760bb37d');
});

it('the library names these textures', () => {
  expect(TEXTURE_LIBRARY.map((t) => t.file).sort()).toEqual(Object.keys(PINNED.textures).filter((f) => f !== 'LICENSE').sort());
});

it.runIf(officialSourceDir() !== null)("the game's own table has them by the same number and name", () => {
  const src = readFileSync(join(officialSourceDir()!, 'src/lib/graphics/augleffects.cpp'), 'utf8');
  const start = src.indexOf('s_TextureLibrary[TEXLIB_Count] =');
  const rows = [...src.slice(start, src.indexOf('};', start)).matchAll(/QObject::tr\("([^"]*)"\),\s*":data\/([^"]*)"/g)].map((m) => [m[1], m[2]]);
  expect(rows).toEqual(TEXTURE_LIBRARY.map((t) => [t.label, t.file]));
});

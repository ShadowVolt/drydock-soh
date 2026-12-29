// SPDX-License-Identifier: MIT
import { generateKeyPairSync, sign } from 'node:crypto';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { readCachedIndex, verifyIndex, writeCachedIndex, type CuratedIndex } from '../src/main/mods-index';

const dirs: string[] = [];

async function makeTemp(prefix: string): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), prefix));
  dirs.push(dir);
  return dir;
}

function makeTestKey() {
  const { publicKey, privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const jwk = publicKey.export({ format: 'jwk' });
  const x = Buffer.from(jwk.x!, 'base64url');
  const y = Buffer.from(jwk.y!, 'base64url');
  return { privateKey, publicHex: Buffer.concat([x, y]).toString('hex') };
}

function signBytes(bytes: Uint8Array, privateKey: ReturnType<typeof generateKeyPairSync>['privateKey']): string {
  return `${sign('sha256', bytes, { key: privateKey, dsaEncoding: 'ieee-p1363' }).toString('base64')}\n`;
}

function sampleIndex(over: Partial<CuratedIndex> = {}): CuratedIndex {
  return {
    version: 1,
    updated: '2026-12-29',
    hooks: {
      win32: {
        version: '1.1.0',
        sha256: 'a'.repeat(64),
        size: 1024,
        url: 'https://example.com/drydockmods-win32.zip',
        supported_builds: ['0x6B1AEF11', '0x6B1C95AD'],
      },
      linux: {
        version: '1.1.0',
        sha256: 'b'.repeat(64),
        size: 2048,
        url: 'https://example.com/drydockmods-linux.tar.gz',
        supported_builds: ['ba9aed75302ada88c939d7b7730de68d6613ea6f'],
      },
    },
    entries: [
      {
        id: 'tactical',
        name: 'Tactical Display',
        description: 'Shows target shields and weapon readiness.',
        kind: 'mod',
        category: 'displays',
        version: '1.0.0',
        api: [1, 1],
        sha256: 'c'.repeat(64),
        size: 4096,
        url: 'https://example.com/tactical.zip',
        uses: ['ship', 'panels'],
        preview: true,
      },
    ],
    ...over,
  };
}

describe('curated index verification', () => {
  afterEach(async () => {
    while (dirs.length > 0) await rm(dirs.pop()!, { recursive: true, force: true });
  });

  it('verifies a valid P-256 signed index and caches/re-verifies it on disk', async () => {
    const { privateKey, publicHex } = makeTestKey();
    const bytes = Buffer.from(JSON.stringify(sampleIndex()), 'utf8');
    const sig = signBytes(bytes, privateKey);

    const verified = verifyIndex(bytes, sig, publicHex);
    expect(typeof verified).toBe('object');
    if (typeof verified === 'object') {
      expect(verified.hooks.win32?.supported_builds).toEqual(['0x6B1AEF11', '0x6B1C95AD']);
      expect(verified.entries[0]?.id).toBe('tactical');
    }

    const dir = await makeTemp('drydock-index-');
    await writeCachedIndex(bytes, sig, dir);
    const loaded = await readCachedIndex(dir, publicHex);
    expect(loaded?.entries.length).toBe(1);
    expect(await readCachedIndex(dir, 'f'.repeat(128))).toBeNull();
  });

  it('rejects tampered JSON, bad signature, hyphenated models pack ID, and reserved display pack ID', () => {
    const { privateKey, publicHex } = makeTestKey();
    const bytes = Buffer.from(JSON.stringify(sampleIndex()), 'utf8');
    const sig = signBytes(bytes, privateKey);

    const tampered = Buffer.from(JSON.stringify(sampleIndex({ version: 2 })), 'utf8');
    expect(typeof verifyIndex(tampered, sig, publicHex)).toBe('string');

    const badSig = signBytes(tampered, privateKey);
    expect(typeof verifyIndex(bytes, badSig, publicHex)).toBe('string');

    const hyphenModel = Buffer.from(
      JSON.stringify(
        sampleIndex({
          entries: [
            {
              id: 'bad-rig',
              name: 'Bad Rig',
              description: 'Hyphenated model pack.',
              kind: 'assets',
              pack_type: 'models',
              version: '1.0.0',
              api: [1, 1],
              sha256: 'd'.repeat(64),
              size: 100,
              url: 'https://example.com/rig.zip',
              uses: [],
              preview: false,
            },
          ],
        }),
      ),
      'utf8',
    );
    expect(typeof verifyIndex(hyphenModel, signBytes(hyphenModel, privateKey), publicHex)).toBe('string');

    const reservedDisplay = Buffer.from(
      JSON.stringify(
        sampleIndex({
          entries: [
            {
              id: 'anim',
              name: 'Reserved',
              description: 'Reserved id.',
              kind: 'mod',
              category: 'displays',
              version: '1.0.0',
              api: [1, 1],
              sha256: 'e'.repeat(64),
              size: 100,
              url: 'https://example.com/anim.zip',
              uses: [],
              preview: true,
            },
          ],
        }),
      ),
      'utf8',
    );
    expect(typeof verifyIndex(reservedDisplay, signBytes(reservedDisplay, privateKey), publicHex)).toBe('string');
  });
});

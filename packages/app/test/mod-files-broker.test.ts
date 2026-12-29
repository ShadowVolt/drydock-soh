// SPDX-License-Identifier: MIT
import { mkdir, mkdtemp, rm, symlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import {
  listSandboxedFiles,
  matchesMediaMagic,
  MAX_SANDBOX_READ_BYTES,
  readSandboxedFile,
  readSandboxedMediaFull,
  stageFolderForPreview,
  validateRelativeMediaPath,
} from '../src/main/mod-files-broker';

const dirs: string[] = [];

async function makeTemp(prefix: string): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), prefix));
  dirs.push(dir);
  return dir;
}

const VALID_OGG = Buffer.concat([Buffer.from('OggS'), Buffer.alloc(16, 1)]);
const VALID_WAV = Buffer.concat([Buffer.from('RIFF'), Buffer.alloc(4, 0), Buffer.from('WAVE'), Buffer.alloc(8, 2)]);
const VALID_MP3_ID3 = Buffer.concat([Buffer.from('ID3'), Buffer.alloc(16, 3)]);
const VALID_MP3_SYNC = Buffer.from([0xff, 0xfb, 0x90, 0x00, 0x01, 0x02]);
const VALID_FLAC = Buffer.concat([Buffer.from('fLaC'), Buffer.alloc(16, 4)]);
const VALID_PNG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d]);
const VALID_JPG = Buffer.from([0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10]);
const VALID_WEBP = Buffer.concat([Buffer.from('RIFF'), Buffer.alloc(4, 0), Buffer.from('WEBP'), Buffer.alloc(8, 5)]);

describe('mod-files-broker sandbox (API 1.2 D6)', () => {
  afterEach(async () => {
    while (dirs.length > 0) await rm(dirs.pop()!, { recursive: true, force: true });
  });

  it('rejects traversal, absolute paths, backslashes, drive letters, NUL, hidden entries, depth > 3, and device names', () => {
    expect(validateRelativeMediaPath('theme.ogg')).toEqual(['theme.ogg']);
    expect(validateRelativeMediaPath('combat/theme.ogg')).toEqual(['combat', 'theme.ogg']);
    expect(validateRelativeMediaPath('a/b/theme.png')).toEqual(['a', 'b', 'theme.png']);

    expect(validateRelativeMediaPath('a/b/c/deep.ogg')).toBeNull();
    expect(validateRelativeMediaPath('../escape.ogg')).toBeNull();
    expect(validateRelativeMediaPath('combat/../escape.ogg')).toBeNull();
    expect(validateRelativeMediaPath('/etc/passwd.ogg')).toBeNull();
    expect(validateRelativeMediaPath('combat\\theme.ogg')).toBeNull();
    expect(validateRelativeMediaPath('C:/music/theme.ogg')).toBeNull();
    expect(validateRelativeMediaPath('theme.ogg\0.txt')).toBeNull();
    expect(validateRelativeMediaPath('theme\x01.ogg')).toBeNull();
    expect(validateRelativeMediaPath('theme\x1f.ogg')).toBeNull();
    expect(validateRelativeMediaPath('theme\n.ogg')).toBeNull();
    expect(validateRelativeMediaPath('sub\x01/theme.ogg')).toBeNull();
    expect(validateRelativeMediaPath('.hidden.ogg')).toBeNull();
    expect(validateRelativeMediaPath('.hidden/theme.ogg')).toBeNull();
    expect(validateRelativeMediaPath('CON.ogg')).toBeNull();
    expect(validateRelativeMediaPath('prn.png')).toBeNull();
    expect(validateRelativeMediaPath('AUX/theme.mp3')).toBeNull();
    expect(validateRelativeMediaPath('NUL.wav')).toBeNull();
    expect(validateRelativeMediaPath('COM1.flac')).toBeNull();
    expect(validateRelativeMediaPath('LPT9.webp')).toBeNull();
    expect(validateRelativeMediaPath('script.exe')).toBeNull();
    expect(validateRelativeMediaPath('notes.txt')).toBeNull();
  });

  it('sniffs magic bytes for every allowlisted media extension and rejects spoofed files', () => {
    expect(matchesMediaMagic('.ogg', VALID_OGG)).toBe(true);
    expect(matchesMediaMagic('.wav', VALID_WAV)).toBe(true);
    expect(matchesMediaMagic('.mp3', VALID_MP3_ID3)).toBe(true);
    expect(matchesMediaMagic('.mp3', VALID_MP3_SYNC)).toBe(true);
    expect(matchesMediaMagic('.flac', VALID_FLAC)).toBe(true);
    expect(matchesMediaMagic('.png', VALID_PNG)).toBe(true);
    expect(matchesMediaMagic('.jpg', VALID_JPG)).toBe(true);
    expect(matchesMediaMagic('.jpeg', VALID_JPG)).toBe(true);
    expect(matchesMediaMagic('.webp', VALID_WEBP)).toBe(true);

    const fake = Buffer.from('not-really-media-content-at-all');
    expect(matchesMediaMagic('.ogg', fake)).toBe(false);
    expect(matchesMediaMagic('.wav', VALID_WEBP)).toBe(false);
    expect(matchesMediaMagic('.webp', VALID_WAV)).toBe(false);
    expect(matchesMediaMagic('.mp3', fake)).toBe(false);
    expect(matchesMediaMagic('.flac', fake)).toBe(false);
    expect(matchesMediaMagic('.png', fake)).toBe(false);
    expect(matchesMediaMagic('.jpg', fake)).toBe(false);
  });

  it('lists sorted files up to depth 3, skips hidden/disallowed/empty entries, and rejects spoofed reads', async () => {
    const root = await makeTemp('drydock-broker-');
    await mkdir(join(root, 'combat'), { recursive: true });
    await mkdir(join(root, 'a', 'b', 'c'), { recursive: true });
    await mkdir(join(root, '.secret'), { recursive: true });

    await writeFile(join(root, 'zeta.png'), VALID_PNG);
    await writeFile(join(root, 'alpha.ogg'), VALID_OGG);
    await writeFile(join(root, 'combat', 'battle.mp3'), VALID_MP3_ID3);
    await writeFile(join(root, 'a', 'b', 'ok.webp'), VALID_WEBP);
    await writeFile(join(root, 'a', 'b', 'c', 'too-deep.ogg'), VALID_OGG);
    await writeFile(join(root, '.hidden.ogg'), VALID_OGG);
    await writeFile(join(root, '.secret', 'nope.ogg'), VALID_OGG);
    await writeFile(join(root, 'readme.txt'), Buffer.from('hello'));
    await writeFile(join(root, 'empty.ogg'), Buffer.alloc(0));
    await writeFile(join(root, 'spoof.ogg'), Buffer.from('MZ-executable-disguised'));

    const names = await listSandboxedFiles(root);
    expect(names).toEqual(['a/b/ok.webp', 'alpha.ogg', 'combat/battle.mp3', 'spoof.ogg', 'zeta.png']);

    expect(await readSandboxedFile(root, 'spoof.ogg')).toBeNull();
    expect(await readSandboxedFile(root, '../escape.ogg')).toBeNull();
    expect(await readSandboxedFile(root, 'a/b/c/too-deep.ogg')).toBeNull();
    expect(await readSandboxedFile(root, 'alpha.ogg', 0, MAX_SANDBOX_READ_BYTES)).toEqual(new Uint8Array(VALID_OGG));
    expect(await readSandboxedFile(root, 'alpha.ogg', 4, 4)).toEqual(new Uint8Array(VALID_OGG.subarray(4, 8)));
  });

  it('rejects symlinks/junctions escaping the root directory', async () => {
    const root = await makeTemp('drydock-broker-root-');
    const outside = await makeTemp('drydock-broker-out-');
    const secretFile = join(outside, 'secret.ogg');
    await writeFile(secretFile, VALID_OGG);
    await writeFile(join(root, 'safe.ogg'), VALID_OGG);

    let created = false;
    try {
      await symlink(secretFile, join(root, 'escape.ogg'));
      created = true;
    } catch {
      // Windows without Developer Mode may disallow file symlinks; try directory junction.
      try {
        await symlink(outside, join(root, 'escape-dir'), 'junction');
        created = true;
      } catch {
        created = false;
      }
    }

    if (created) {
      const names = await listSandboxedFiles(root);
      expect(names).toEqual(['safe.ogg']);
      expect(await readSandboxedFile(root, 'escape.ogg')).toBeNull();
      expect(await readSandboxedFile(root, 'escape-dir/secret.ogg')).toBeNull();
    }
  });

  it('rejects symlinks even when targeting a file or directory inside the root directory', async () => {
    const root = await makeTemp('drydock-broker-inroot-');
    await writeFile(join(root, 'safe.ogg'), VALID_OGG);

    let fileLinkCreated = false;
    try {
      await symlink(join(root, 'safe.ogg'), join(root, 'alias.ogg'));
      fileLinkCreated = true;
    } catch {
      fileLinkCreated = false;
    }

    let dirLinkCreated = false;
    try {
      await mkdir(join(root, 'realdir'), { recursive: true });
      await writeFile(join(root, 'realdir', 'inner.ogg'), VALID_OGG);
      await symlink(join(root, 'realdir'), join(root, 'linkdir'), process.platform === 'win32' ? 'junction' : 'dir');
      dirLinkCreated = true;
    } catch {
      dirLinkCreated = false;
    }

    if (!fileLinkCreated && !dirLinkCreated) return;

    const names = await listSandboxedFiles(root);
    const staged = await stageFolderForPreview(root);

    if (fileLinkCreated) {
      expect(names).not.toContain('alias.ogg');
      expect(staged.names).not.toContain('alias.ogg');
      expect(await readSandboxedFile(root, 'alias.ogg')).toBeNull();
      expect(await readSandboxedMediaFull(root, 'alias.ogg')).toBeNull();
    }
    if (dirLinkCreated) {
      expect(names).toContain('realdir/inner.ogg');
      expect(names).not.toContain('linkdir/inner.ogg');
      expect(staged.names).not.toContain('linkdir/inner.ogg');
      expect(await readSandboxedFile(root, 'linkdir/inner.ogg')).toBeNull();
      expect(await readSandboxedMediaFull(root, 'linkdir/inner.ogg')).toBeNull();
    }
  });

  it('stageFolderForPreview caps total bytes, marks truncated, and never exposes OS root path', async () => {
    const root = await makeTemp('drydock-broker-stage-');
    const big1 = Buffer.concat([Buffer.from('OggS'), Buffer.alloc(60, 1)]);
    const big2 = Buffer.concat([Buffer.from('OggS'), Buffer.alloc(60, 2)]);
    await writeFile(join(root, 'first.ogg'), big1);
    await writeFile(join(root, 'second.ogg'), big2);
    await writeFile(join(root, 'spoof.png'), Buffer.from('not-png-at-all'));

    const staged = await stageFolderForPreview(root, 100);
    expect(Object.keys(staged).sort()).toEqual(['files', 'names', 'truncated']);
    expect(staged.truncated).toBe(true);
    expect(staged.names).toEqual(['first.ogg']);
    expect(staged.files['first.ogg']).toEqual(new Uint8Array(big1));
    expect(staged.files['second.ogg']).toBeUndefined();
    expect(staged.files['spoof.png']).toBeUndefined();
    expect(JSON.stringify(staged.names)).not.toContain(root);
  });
});

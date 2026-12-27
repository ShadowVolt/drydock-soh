// SPDX-License-Identifier: MIT
// The updater's refusals, one case each: a pretended GitHub, a key made in memory for the run, files in a temporary
// folder. No network, and no program is started (UpdaterDeps.run).
import { createHash, generateKeyPairSync, sign } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { FetchAnswer } from '../src/main/fetch-references';
import { compareVersions, mayAsk, Updater, type UpdaterDeps } from '../src/main/update';
import { welcomeCallOf } from '../src/shared/report';
import { TEXT } from '../src/shared/text';

const T = TEXT.updates;
const HOME = 'https://github.com/someone/drydock/releases';
const NAME = 'Drydock-1.1.0-setup.exe';
const pair = generateKeyPairSync('ed25519');
const KEY = pair.publicKey.export({ type: 'spki', format: 'der' }).toString('base64');
const APP = Buffer.from('the new installer');

let dir: string;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'update-'));
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

/** A server's answers by address; a string is a redirect. */
type Site = Map<string, Buffer | string>;
function publish(site: Site, version: string, file: Buffer = APP): void {
  const list = Buffer.from(JSON.stringify({ version, files: [{ system: 'win32', file: NAME, bytes: file.length, sha256: createHash('sha256').update(file).digest('hex') }] }));
  site.set(`${HOME}/latest/download/latest.json`, list);
  site.set(`${HOME}/latest/download/latest.json.sig`, Buffer.from(sign(null, list, pair.privateKey).toString('base64')));
  site.set(`${HOME}/download/v${version}/${NAME}`, file);
}

function setUp(more: Partial<UpdaterDeps> = {}) {
  const site: Site = new Map();
  publish(site, '1.1.0');
  const asked: string[] = [];
  const did = { quits: 0, runs: [] as string[][], pages: [] as string[] };
  const u = new Updater({
    version: '1.0.0',
    platform: 'win32',
    installed: { how: 'nsis', at: dir },
    dir: join(dir, 'update'),
    settings: { daily: () => true, askedAt: () => null, saveAskedAt: () => undefined },
    fetch: async (url): Promise<FetchAnswer> => {
      asked.push(url);
      const a = site.get(url);
      if (typeof a === 'string') return { status: 302, location: a, length: null, body: null, cancel: () => undefined };
      const body = (async function* () {
        // In two pieces, as a network would.
        if (a) yield* [a.subarray(0, 5), a.subarray(5)];
      })();
      return { status: a ? 200 : 404, location: null, length: null, body, cancel: () => undefined };
    },
    openPage: (url) => void did.pages.push(url),
    quit: () => void did.quits++,
    log: () => undefined,
    run: (file, args) => void did.runs.push([file, ...args]),
    releases: HOME,
    key: KEY,
    ...more,
  });
  const settled = (): Promise<void> => vi.waitFor(() => expect(['checking', 'fetching']).not.toContain(u.status.is), BUSY);
  const check = async (): Promise<void> => {
    u.check();
    await settled();
  };
  const get = async (): Promise<void> => {
    await check();
    u.get();
    await settled();
  };
  return { u, site, asked, did, check, get, fetched: join(dir, 'update', NAME) };
}
const failed = (why: string) => ({ is: 'failed', why });

// How long to wait for the updater: it reads and hashes files, which takes longer than waitFor's 1 s on a busy PC.
const BUSY = { timeout: 20_000 };

describe('compareVersions', () => {
  it('orders numbers as numbers, and a test version before its release', () => {
    const inOrder = ['0.9.0', '1.0.0-beta.2', '1.0.0-beta.10', '1.0.0', '1.0.1', '1.10.0'];
    expect([...inOrder].reverse().sort(compareVersions)).toEqual(inOrder);
  });
});

describe('asking', () => {
  it('asks nothing without an address, and nothing without a key', async () => {
    const none = setUp({ releases: '' });
    none.u.check();
    expect(none.u.status).toEqual({ is: 'noAddress' });
    // So the start page and Preferences don't offer the daily look.
    expect([none.u.hasAddress, setUp().u.hasAddress]).toEqual([false, true]);
    const keyless = setUp({ key: '' });
    keyless.u.check();
    expect(keyless.u.status).toEqual(failed(T.noKey));
    expect([...none.asked, ...keyless.asked]).toEqual([]);
  });
  it('refuses a list that was changed after it was signed', async () => {
    const s = setUp();
    const at = `${HOME}/latest/download/latest.json`;
    s.site.set(at, Buffer.from(String(s.site.get(at)).replace('1.1.0', '9.1.0')));
    await s.check();
    expect(s.u.status).toEqual(failed(T.badSignature));
  });
  it('offers no version that is older or the same', async () => {
    for (const version of ['0.9.0', '1.0.0', '1.0.0-beta.1']) {
      // A folder each: the newest version ever named is noted there, and an older list after it is refused (the next case).
      const s = setUp({ dir: join(dir, version) });
      publish(s.site, version);
      await s.check();
      expect(s.u.status.is, version).toBe('current');
    }
  });
  it('refuses an old signed list given again after a newer one', async () => {
    const s = setUp();
    publish(s.site, '1.2.0');
    await s.check();
    publish(s.site, '1.1.0');
    await s.check();
    expect(s.u.status).toEqual(failed(T.olderThanBefore('1.1.0', '1.2.0')));
  });
  it('follows a redirect to a GitHub host only', async () => {
    const s = setUp();
    s.site.set(`${HOME}/latest/download/latest.json`, 'https://example.com/latest.json');
    await s.check();
    expect(s.u.status).toEqual(failed(T.elsewhere));
    expect(s.asked).toHaveLength(1);
    expect(mayAsk('https://release-assets.githubusercontent.com/a', HOME)).toBe(true);
    for (const no of ['http://github.com/a', 'https://github.com.example.com/a', 'https://a@github.com/a', 'https://github.com:8443/a', 'http://127.0.0.1:80/a']) expect(mayAsk(no, HOME)).toBe(false);
  });
  it('says so when there is no network', async () => {
    const s = setUp({ fetch: () => Promise.reject(new Error('net::ERR_INTERNET_DISCONNECTED')) });
    await s.check();
    expect(s.u.status).toEqual(failed(T.noNetwork));
  });
});

describe('fetching', () => {
  it('opens the page of the version where this copy has no installer', async () => {
    const s = setUp({ installed: null });
    await s.get();
    expect(s.did.pages).toEqual([`${HOME}/tag/v1.1.0`]);
    expect(existsSync(s.fetched)).toBe(false);
  });
  it.each([
    ['a file cut short', APP.subarray(0, 9), T.cutOff],
    ['a longer file', Buffer.concat([APP, APP]), T.wrongFile],
    ['another file of the same size', Buffer.alloc(APP.length), T.wrongFile],
  ])('keeps nothing of %s', async (_what, bytes, why) => {
    const s = setUp();
    s.site.set(`${HOME}/download/v1.1.0/${NAME}`, bytes);
    await s.get();
    expect(s.u.status).toEqual(failed(why));
    expect(existsSync(s.fetched) || existsSync(`${s.fetched}.part`)).toBe(false);
  });
});

it('says that the download stopped when the line drops midway, and that there is no server when it was gone before', async () => {
  let gone = false;
  const body = (async function* () {
    yield APP.subarray(0, 5);
    throw new Error('net::ERR_CONNECTION_RESET');
  })();
  const { u, site, check } = setUp();
  const real = u.d.fetch;
  (u.d as { fetch: typeof real }).fetch = async (url, o) => {
    if (!url.endsWith(NAME)) return real(url, o);
    if (gone) throw new Error('net::ERR_INTERNET_DISCONNECTED');
    return { status: 200, location: null, length: null, body, cancel: () => undefined };
  };
  expect(site.size).toBe(3);
  for (const why of [T.cutOff, T.noNetwork]) {
    await check();
    u.get();
    await vi.waitFor(() => expect(u.status.is).toBe('failed'));
    expect(u.status).toEqual(failed(why));
    gone = true;
  }
});

describe('putting it in', () => {
  it('starts the installer once, at the quit the user asked for', async () => {
    const s = setUp();
    await s.get();
    expect(s.u.status).toEqual({ is: 'ready', version: '1.1.0' });
    s.u.quitting();
    expect(s.did.runs).toEqual([]);
    s.u.restart();
    await vi.waitFor(() => expect(s.did.quits).toBe(1));
    s.u.quitting();
    s.u.quitting();
    expect(s.did.runs).toEqual([[s.fetched, '--updated']]);
  });
  it('starts nothing at a later quit when that one was stopped', async () => {
    const s = setUp();
    await s.get();
    s.u.restart();
    await vi.waitFor(() => expect(s.did.quits).toBe(1));
    s.u.quitStopped();
    s.u.quitting();
    expect(s.did.runs).toEqual([]);
  });
  it('refuses a file swapped before the restart, and one swapped before the start', async () => {
    const early = setUp();
    await early.get();
    writeFileSync(early.fetched, Buffer.alloc(APP.length));
    early.u.restart();
    await vi.waitFor(() => expect(early.u.status).toEqual(failed(T.changed)), BUSY);
    expect(early.did.quits).toBe(0);
    const late = setUp();
    await late.get();
    late.u.restart();
    await vi.waitFor(() => expect(late.did.quits).toBe(1), BUSY);
    writeFileSync(late.fetched, Buffer.alloc(APP.length));
    late.u.quitting();
    expect(late.did.runs).toEqual([]);
  });
  it('replaces an AppImage whole, and leaves the old one when the new one was swapped', async () => {
    const image = join(dir, 'Drydock.AppImage');
    for (const good of [false, true]) {
      writeFileSync(image, 'the old one');
      const s = setUp({ installed: { how: 'appimage', at: image } });
      await s.get();
      s.u.restart();
      await vi.waitFor(() => expect(s.did.quits).toBe(1));
      if (!good) writeFileSync(s.fetched, Buffer.alloc(APP.length));
      s.u.quitting();
      expect(readFileSync(image, 'utf8')).toBe(good ? String(APP) : 'the old one');
      expect(s.did.runs).toHaveLength(good ? 1 : 0);
      expect(existsSync(`${image}.new`)).toBe(false);
    }
  });
  it('says at the next start that an update never went in', async () => {
    const s = setUp();
    await s.check();
    writeFileSync(join(dir, 'update', 'tried.txt'), '1.1.0');
    const next = setUp();
    next.u.start();
    await vi.waitFor(() => expect(next.u.status).toEqual(failed(T.notPutIn('1.1.0'))));
  });
});

describe("the welcome's box", () => {
  it('passes on or off and nothing else', () => {
    expect(welcomeCallOf({ do: 'set', checkForUpdates: false })).toEqual({ do: 'set', checkForUpdates: false });
    expect(welcomeCallOf({ do: 'set', checkForUpdates: 'no' })).toEqual({ do: 'set' });
  });
});

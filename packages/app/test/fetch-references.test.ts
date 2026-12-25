// SPDX-License-Identifier: MIT
// Reference pictures from links (main/fetch-references.ts): https only, after every redirect too; one approval before
// anything is downloaded; size caps read as a stream; a time limit per link; the bytes sniffed, not the name. The
// network is a stub here: no test reaches a real server.
import { EventEmitter } from 'node:events';
import { describe, expect, it } from 'vitest';
import { fetchPictures, requestFetcher, type ClientRequestLike, type FetchAnswer, type Fetcher, type LinkToApprove, type RefusedLink, type RequestOptions } from '../src/main/fetch-references';
import { TEXT } from '../src/shared/text';

const PNG = Uint8Array.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4]);
const JPEG = Uint8Array.from([0xff, 0xd8, 0xff, 0xe0, 0, 16, 9, 9]);
const HTML = new TextEncoder().encode('<!doctype html><html><body>side.png</body></html>');

/** What a stub server does for a URL: answer 200 with these bytes, redirect, or never answer. */
type Route = { bytes: Uint8Array; length?: number | null } | { redirect: string } | { status: number } | { endless: true } | { hang: true } | { chunks: number; chunk: Uint8Array };

/** A stub network: each request is logged as 'METHOD url'; a URL with no route is a 404. */
function network(routes: Record<string, Route>): { get: Fetcher; log: string[]; read: { chunks: number } } {
  const log: string[] = [];
  const read = { chunks: 0 };
  const get: Fetcher = async (url, { method, signal }) => {
    log.push(`${method} ${url}`);
    const r = routes[url];
    const answer = (status: number, extra: Partial<FetchAnswer> = {}): FetchAnswer => ({ status, location: null, length: null, body: null, cancel: () => undefined, ...extra });
    if (!r) return answer(404);
    if ('redirect' in r) return answer(302, { location: r.redirect });
    if ('status' in r) return answer(r.status);
    if ('hang' in r) return new Promise<FetchAnswer>(() => undefined);
    if ('endless' in r) {
      async function* never(): AsyncGenerator<Uint8Array> {
        yield PNG;
        await new Promise((resolve) => signal.addEventListener('abort', resolve, { once: true }));
      }
      return answer(200, { body: method === 'GET' ? never() : null });
    }
    if ('chunks' in r) {
      const { chunks, chunk } = r;
      async function* many(): AsyncGenerator<Uint8Array> {
        for (let i = 0; i < chunks; i++) {
          read.chunks++;
          yield chunk;
        }
      }
      return answer(200, { body: method === 'GET' ? many() : null });
    }
    const { bytes } = r;
    async function* once(): AsyncGenerator<Uint8Array> {
      yield bytes;
    }
    return answer(200, { length: r.length === undefined ? r.bytes.length : r.length, body: method === 'GET' ? once() : null });
  };
  return { get, log, read };
}

/** An approval that ticks every link, and keeps what it was shown. */
function yes(): { ask: (l: LinkToApprove[]) => Promise<boolean[]>; shown: LinkToApprove[][] } {
  const shown: LinkToApprove[][] = [];
  return { shown, ask: async (l) => (shown.push(l), l.map(() => true)) };
}
const gets = (log: string[]): string[] => log.filter((l) => l.startsWith('GET '));
/** A stub DNS giving every name one public address, so no test asks the system's. */
const publicDns = async (): Promise<string[]> => ['93.184.216.34'];

describe('fetchPictures', () => {
  it('refuses an http link without contacting it, and lists only the https links for approval', async () => {
    const n = network({ 'https://a.test/side.png': { bytes: PNG } });
    const a = yes();
    const r = await fetchPictures(['http://a.test/side.png', 'https://a.test/side.png'], { ask: a.ask, get: n.get });
    expect(r[0]).toEqual({ url: 'http://a.test/side.png', ok: false, why: TEXT.reference.notHttps('http://a.test/side.png') });
    expect(r[1]).toMatchObject({ ok: true, name: 'side.png' });
    expect(n.log.some((l) => l.includes('http://'))).toBe(false);
    expect(a.shown).toEqual([[{ url: 'https://a.test/side.png', site: 'a.test', bytes: PNG.length }]]);
  });

  it('refuses a redirect from https to http, and never requests the http link', async () => {
    const n = network({ 'https://a.test/x.png': { redirect: 'http://b.test/x.png' }, 'http://b.test/x.png': { bytes: PNG } });
    const a = yes();
    const r = await fetchPictures(['https://a.test/x.png'], { ask: a.ask, get: n.get });
    expect(r).toEqual([{ url: 'https://a.test/x.png', ok: false, why: TEXT.reference.redirectNotHttps('https://a.test/x.png') }]);
    expect(n.log).toEqual(['HEAD https://a.test/x.png']);
    expect(a.shown).toEqual([]);
  });

  it('follows an https redirect and names the picture by where it ended', async () => {
    const n = network({ 'https://a.test/get?id=4': { redirect: '/files/top.jpeg' }, 'https://a.test/files/top.jpeg': { bytes: JPEG } });
    const r = await fetchPictures(['https://a.test/get?id=4'], { ask: yes().ask, get: n.get });
    expect(r[0]).toMatchObject({ ok: true, name: 'top.jpg' });
  });

  it('refuses an HTML page with a picture name: the bytes decide, not the name', async () => {
    const n = network({ 'https://a.test/side.png': { bytes: HTML } });
    const r = await fetchPictures(['https://a.test/side.png'], { ask: yes().ask, get: n.get });
    expect(r).toEqual([{ url: 'https://a.test/side.png', ok: false, why: TEXT.reference.notAPicture('https://a.test/side.png') }]);
  });

  it('stops reading a 70 MB body at 64 MB and refuses it, even when the server gives no size', async () => {
    const mb = new Uint8Array(1024 * 1024);
    mb.set(PNG);
    const n = network({ 'https://a.test/big.png': { chunks: 70, chunk: mb } });
    const r = await fetchPictures(['https://a.test/big.png'], { ask: yes().ask, get: n.get });
    expect(r).toEqual([{ url: 'https://a.test/big.png', ok: false, why: TEXT.reference.linkTooBig('https://a.test/big.png') }]);
    expect(n.read.chunks).toBe(65);
  });

  it('refuses a link whose stated size is over 64 MB before it is listed', async () => {
    const n = network({ 'https://a.test/big.png': { bytes: PNG, length: 70 * 1024 * 1024 } });
    const a = yes();
    const r = await fetchPictures(['https://a.test/big.png'], { ask: a.ask, get: n.get });
    expect(r[0]).toMatchObject({ ok: false, why: TEXT.reference.linkTooBig('https://a.test/big.png') });
    expect(a.shown).toEqual([]);
    expect(gets(n.log)).toEqual([]);
  });

  it('stops a batch at its cap: the link that would pass it is refused, the others kept', async () => {
    const n = network({ 'https://a.test/1.png': { bytes: PNG }, 'https://a.test/2.jpg': { bytes: JPEG } });
    const r = await fetchPictures(['https://a.test/1.png', 'https://a.test/2.jpg'], { ask: yes().ask, get: n.get, caps: { batchBytes: PNG.length + 2 } });
    expect(r[0]).toMatchObject({ ok: true });
    expect(r[1]).toMatchObject({ ok: false, why: TEXT.reference.batchTooBig('https://a.test/2.jpg') });
  });

  it('refuses 11 links as a batch, asking nothing and requesting nothing', async () => {
    const n = network({});
    const a = yes();
    const urls = Array.from({ length: 11 }, (_, i) => `https://a.test/${i}.png`);
    const r = await fetchPictures(urls, { ask: a.ask, get: n.get });
    expect(r.every((x) => !x.ok && x.why === TEXT.reference.tooManyLinks(10))).toBe(true);
    expect(r).toHaveLength(11);
    expect(n.log).toEqual([]);
    expect(a.shown).toEqual([]);
  });

  it('never downloads a link the user unticked, and a no downloads nothing; the user is asked once', async () => {
    const n = network({ 'https://a.test/1.png': { bytes: PNG }, 'https://b.test/2.jpg': { bytes: JPEG } });
    let asked = 0;
    const r = await fetchPictures(['https://a.test/1.png', 'https://b.test/2.jpg'], { ask: async () => (asked++, [true, false]), get: n.get });
    expect(asked).toBe(1);
    expect(r[0]).toMatchObject({ ok: true });
    expect(r[1]).toEqual({ url: 'https://b.test/2.jpg', ok: false, why: TEXT.reference.notChosen('https://b.test/2.jpg') });
    expect(gets(n.log)).toEqual(['GET https://a.test/1.png']);

    const m = network({ 'https://a.test/1.png': { bytes: PNG } });
    const no = await fetchPictures(['https://a.test/1.png'], { ask: async () => null, get: m.get });
    expect(no).toEqual([{ url: 'https://a.test/1.png', ok: false, why: TEXT.reference.notApproved('https://a.test/1.png') }]);
    expect(gets(m.log)).toEqual([]);
  });

  it('two links to the same bytes give one picture; the second says it is the same', async () => {
    const n = network({ 'https://a.test/side.png': { bytes: PNG }, 'https://b.test/copy.png': { bytes: PNG } });
    const r = await fetchPictures(['https://a.test/side.png', 'https://b.test/copy.png'], { ask: yes().ask, get: n.get });
    expect(r.filter((x) => x.ok)).toHaveLength(1);
    expect(r[1]).toEqual({ url: 'https://b.test/copy.png', ok: false, why: TEXT.reference.samePicture('https://b.test/copy.png', 'https://a.test/side.png') });
  });

  it('a link that never ends times out alone; the others in the batch are added', async () => {
    const n = network({ 'https://a.test/slow.png': { endless: true }, 'https://a.test/stuck.png': { hang: true }, 'https://a.test/ok.png': { bytes: PNG } });
    const a = yes();
    const r = await fetchPictures(['https://a.test/slow.png', 'https://a.test/stuck.png', 'https://a.test/ok.png'], { ask: a.ask, get: n.get, caps: { timeoutMs: 50 } });
    expect(r[0]).toEqual({ url: 'https://a.test/slow.png', ok: false, why: TEXT.reference.timedOut('https://a.test/slow.png') });
    expect(r[1]).toEqual({ url: 'https://a.test/stuck.png', ok: false, why: TEXT.reference.timedOut('https://a.test/stuck.png') });
    expect(r[2]).toMatchObject({ ok: true });
    // The HEAD that hung lists the link with its size unknown.
    expect(a.shown[0]!.find((l) => l.url === 'https://a.test/stuck.png')!.bytes).toBeNull();
  });

  it('a server error refuses that link with its code', async () => {
    const n = network({ 'https://a.test/gone.png': { status: 500 } });
    const r = await fetchPictures(['https://a.test/gone.png'], { ask: yes().ask, get: n.get });
    expect(r[0]).toMatchObject({ ok: false, why: TEXT.reference.serverSaid('https://a.test/gone.png', 500) });
  });
});

describe('fetchPictures: the window closes after the approval (final review m3)', () => {
  it('the batch stops: the link downloading is aborted and the ones after it are never requested', async () => {
    const urls = ['https://a.test/1.png', 'https://a.test/2.png', 'https://a.test/3.png'];
    const n = network({ [urls[0]!]: { bytes: PNG }, [urls[1]!]: { endless: true }, [urls[2]!]: { bytes: JPEG } });
    const closed = new AbortController();
    const get: Fetcher = async (url, o) => {
      const a = await n.get(url, o);
      // The window closes as the second picture starts to come.
      if (url === urls[1] && o.method === 'GET') setTimeout(() => closed.abort(), 10);
      return a;
    };
    const r = await fetchPictures(urls, { ask: async (l) => l.map(() => true), get, signal: closed.signal });
    expect(gets(n.log)).toEqual(['GET https://a.test/1.png', 'GET https://a.test/2.png']);
    expect(r[0]).toMatchObject({ ok: true });
    expect(r[1]).toEqual({ url: urls[1], ok: false, why: TEXT.reference.windowClosed(urls[1]!) });
    expect(r[2]).toEqual({ url: urls[2], ok: false, why: TEXT.reference.windowClosed(urls[2]!) });
  });

  it('closed before the approval comes: nothing is downloaded', async () => {
    const n = network({ 'https://a.test/1.png': { bytes: PNG } });
    const closed = new AbortController();
    const r = await fetchPictures(['https://a.test/1.png'], { ask: async (l) => (closed.abort(), l.map(() => true)), get: n.get, signal: closed.signal });
    expect(gets(n.log)).toEqual([]);
    expect(r[0]).toMatchObject({ ok: false });
  });
});

describe("Claude's links: the user sees every request that went out", () => {
  /** An approval that keeps what it was shown, refusals included, and ticks every link. */
  function seen(): { ask: (l: LinkToApprove[], refused: RefusedLink[]) => Promise<boolean[]>; shown: { list: LinkToApprove[]; refused: RefusedLink[] }[] } {
    const shown: { list: LinkToApprove[]; refused: RefusedLink[] }[] = [];
    return { shown, ask: async (list, refused) => (shown.push({ list, refused }), list.map(() => true)) };
  }

  it('every link refused after a request: the dialog still shows them and why; Claude is told only that they were refused', async () => {
    const n = network({ 'https://a.test/x.png': { redirect: 'http://b.test/x.png' }, 'https://a.test/big.png': { bytes: PNG, length: 65 * 1024 * 1024 } });
    const a = seen();
    const urls = ['https://a.test/x.png', 'https://a.test/big.png'];
    const r = await fetchPictures(urls, { ask: a.ask, get: n.get, from: 'claude', lookup: publicDns });
    expect(a.shown).toEqual([{ list: [], refused: [
      { url: urls[0], why: TEXT.reference.redirectNotHttps(urls[0]!) },
      { url: urls[1], why: TEXT.reference.linkTooBig(urls[1]!) },
    ] }]);
    expect(r).toEqual(urls.map((url) => ({ url, ok: false, why: TEXT.reference.refusedBeforeDownload(url) })));
  });

  it('a refusal beside a listed link is shown with it, and Claude gets the generic reason for it', async () => {
    const n = network({ 'https://a.test/x.png': { redirect: 'http://b.test/x.png' }, 'https://a.test/side.png': { bytes: PNG } });
    const a = seen();
    const r = await fetchPictures(['https://a.test/x.png', 'https://a.test/side.png'], { ask: a.ask, get: n.get, from: 'claude', lookup: publicDns });
    expect(a.shown).toHaveLength(1);
    expect(a.shown[0]!.list.map((l) => l.url)).toEqual(['https://a.test/side.png']);
    expect(a.shown[0]!.refused).toEqual([{ url: 'https://a.test/x.png', why: TEXT.reference.redirectNotHttps('https://a.test/x.png') }]);
    expect(r[0]).toEqual({ url: 'https://a.test/x.png', ok: false, why: TEXT.reference.refusedBeforeDownload('https://a.test/x.png') });
    expect(r[1]).toMatchObject({ ok: true });
  });

  it('links refused before any request (not https) keep their own reason and need no dialog', async () => {
    const n = network({});
    const a = seen();
    const r = await fetchPictures(['http://a.test/x.png'], { ask: a.ask, get: n.get, from: 'claude', lookup: publicDns });
    expect(a.shown).toEqual([]);
    expect(n.log).toEqual([]);
    expect(r).toEqual([{ url: 'http://a.test/x.png', ok: false, why: TEXT.reference.notHttps('http://a.test/x.png') }]);
  });

  it("the user's own Add from link keeps each reason, and shows no dialog when nothing is left to approve", async () => {
    const n = network({ 'https://a.test/x.png': { redirect: 'http://b.test/x.png' } });
    const a = seen();
    const r = await fetchPictures(['https://a.test/x.png'], { ask: a.ask, get: n.get, from: 'user' });
    expect(a.shown).toEqual([]);
    expect(r).toEqual([{ url: 'https://a.test/x.png', ok: false, why: TEXT.reference.redirectNotHttps('https://a.test/x.png') }]);
  });
});

describe("Claude's links: no local-network addresses", () => {
  /** A stub DNS: public names resolve to a public address, `inside.example` to a private one, `mixed.example` to both. */
  const lookup = async (host: string): Promise<string[]> =>
    host === 'inside.example' ? ['10.1.2.3'] : host === 'mixed.example' ? ['93.184.216.34', '192.168.1.5'] : ['93.184.216.34'];
  const blockedUrls = [
    'https://localhost/x.png', 'https://pics.localhost/x.png', 'https://nas/x.png', 'https://nas.local/x.png', 'https://box.lan/x.png',
    'https://svc.internal/x.png', 'https://router.home.arpa/x.png',
    'https://127.0.0.1/x.png', 'https://127.9.9.9/x.png', 'https://10.0.0.1/x.png', 'https://172.16.0.1/x.png', 'https://172.31.255.255/x.png',
    'https://192.168.0.1/x.png', 'https://169.254.169.254/x.png', 'https://100.64.0.1/x.png', 'https://100.127.255.255/x.png', 'https://0.0.0.0/x.png',
    'https://[::1]/x.png', 'https://[::]/x.png', 'https://[fc00::1]/x.png', 'https://[fd12:3456::1]/x.png', 'https://[fe80::1]/x.png',
    'https://[::ffff:127.0.0.1]/x.png', 'https://[::ffff:10.0.0.1]/x.png',
    'https://inside.example/x.png', 'https://mixed.example/x.png',
    // Multicast, broadcast and the benchmarking range (final review m5).
    'https://224.0.0.1/x.png', 'https://239.255.255.250/x.png', 'https://255.255.255.255/x.png', 'https://198.18.0.1/x.png', 'https://198.19.255.255/x.png',
    'https://[ff02::1]/x.png', 'https://[ff05::fb]/x.png',
  ];

  it('every local name and range is refused before any request, and still shown to the user as blocked', async () => {
    for (const url of blockedUrls) {
      const n = network({});
      const shown: { list: LinkToApprove[]; refused: RefusedLink[] }[] = [];
      const r = await fetchPictures([url], { ask: async (list, refused) => (shown.push({ list, refused }), list.map(() => true)), get: n.get, from: 'claude', lookup });
      expect(n.log, url).toEqual([]);
      expect(r, url).toEqual([{ url, ok: false, why: TEXT.reference.localAddress(url) }]);
      expect(shown, url).toEqual([{ list: [], refused: [{ url, why: TEXT.reference.localBlocked(url), blocked: true }] }]);
    }
  });

  it("a name whose lookup fails is refused before any request, and shown to the user as blocked", async () => {
    const url = 'https://nowhere.example/x.png';
    const n = network({ [url]: { bytes: PNG } });
    const shown: { list: LinkToApprove[]; refused: RefusedLink[] }[] = [];
    const failing = async (): Promise<string[]> => {
      throw new Error('getaddrinfo ENOTFOUND nowhere.example');
    };
    const r = await fetchPictures([url], { ask: async (list, refused) => (shown.push({ list, refused }), list.map(() => true)), get: n.get, from: 'claude', lookup: failing });
    expect(n.log).toEqual([]);
    expect(r).toEqual([{ url, ok: false, why: TEXT.reference.noAddress(url) }]);
    expect(shown).toEqual([{ list: [], refused: [{ url, why: TEXT.reference.noAddressBlocked(url), blocked: true }] }]);
  });

  it('public addresses next to the ranges pass: 172.32, 100.128, 192.169, 11/8, 198.17, 198.20, 223/8, a public name', async () => {
    for (const url of ['https://198.17.0.1/x.png', 'https://198.20.0.1/x.png', 'https://223.255.255.254/x.png', 'https://172.32.0.1/x.png', 'https://100.128.0.1/x.png', 'https://192.169.0.1/x.png', 'https://11.0.0.1/x.png', 'https://pics.example/x.png', 'https://[2606:4700::1]/x.png']) {
      const n = network({ [url]: { bytes: PNG } });
      const r = await fetchPictures([url], { ask: async (l) => l.map(() => true), get: n.get, from: 'claude', lookup });
      expect(r[0], url).toMatchObject({ ok: true });
    }
  });

  it('a redirect from a public host to 127.0.0.1 is refused, and 127.0.0.1 is never requested', async () => {
    const n = network({ 'https://pics.example/x.png': { redirect: 'https://127.0.0.1/x.png' }, 'https://127.0.0.1/x.png': { bytes: PNG } });
    const shown: RefusedLink[][] = [];
    const r = await fetchPictures(['https://pics.example/x.png'], { ask: async (l, refused) => (shown.push(refused), l.map(() => true)), get: n.get, from: 'claude', lookup });
    expect(n.log).toEqual(['HEAD https://pics.example/x.png']);
    expect(r[0]).toMatchObject({ ok: false });
    expect(shown).toEqual([[{ url: 'https://pics.example/x.png', why: TEXT.reference.localBlocked('https://pics.example/x.png'), blocked: true }]]);
  });

  it("the user's own Add from link is not blocked: the same local link is sized and downloaded", async () => {
    const n = network({ 'https://192.168.0.1/x.png': { bytes: PNG } });
    const r = await fetchPictures(['https://192.168.0.1/x.png'], { ask: async (l) => l.map(() => true), get: n.get, from: 'user', lookup });
    expect(r[0]).toMatchObject({ ok: true });
  });
});

describe('requestFetcher (Electron net.request)', () => {
  /** A ClientRequest stand-in: the test emits its events. */
  class FakeRequest extends EventEmitter implements ClientRequestLike {
    aborted = false;
    ended = false;
    abort(): void {
      this.aborted = true;
    }
    end(): void {
      this.ended = true;
    }
  }

  it('asks for redirect manual with no cookies, names neither version nor system, and gives a redirect back with its Location', async () => {
    const made: { o: RequestOptions; r: FakeRequest }[] = [];
    const get = requestFetcher((o) => {
      const r = new FakeRequest();
      made.push({ o, r });
      return r;
    });
    const p = get('https://a.test/x', { method: 'GET', signal: new AbortController().signal });
    expect(made[0]!.o).toEqual({ url: 'https://a.test/x', method: 'GET', redirect: 'manual', credentials: 'omit', useSessionCookies: false, headers: { 'User-Agent': 'Drydock', 'Accept-Language': 'en' } });
    expect(made[0]!.r.ended).toBe(true);
    made[0]!.r.emit('redirect', 301, 'GET', 'https://b.test/y');
    expect(await p).toMatchObject({ status: 301, location: 'https://b.test/y', body: null });
  });

  it('gives a response with its length and body; an abort ends the request', async () => {
    const r = new FakeRequest();
    const c = new AbortController();
    const get = requestFetcher(() => r);
    const p = get('https://a.test/x', { method: 'GET', signal: c.signal });
    async function* body(): AsyncGenerator<Uint8Array> {
      yield PNG;
    }
    r.emit('response', Object.assign(body(), { statusCode: 200, headers: { 'content-length': '12' }, on: () => undefined }));
    const a = await p;
    expect(a).toMatchObject({ status: 200, length: 12 });
    expect(a.body).not.toBeNull();
    const hung = requestFetcher(() => new FakeRequest())('https://a.test/z', { method: 'HEAD', signal: c.signal });
    c.abort();
    await expect(hung).rejects.toThrow();
  });

  it("a network error on a response nobody reads (a HEAD's) is caught, not thrown in main", async () => {
    const r = new FakeRequest();
    const p = requestFetcher(() => r)('https://a.test/x', { method: 'HEAD', signal: new AbortController().signal });
    const res = Object.assign(new EventEmitter(), { statusCode: 200, headers: {}, async *[Symbol.asyncIterator]() {} });
    r.emit('response', res);
    await p;
    expect(() => res.emit('error', new Error('net::ERR_CONNECTION_RESET'))).not.toThrow();
  });
});

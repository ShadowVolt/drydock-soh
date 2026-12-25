// SPDX-License-Identifier: MIT
// Reference pictures from web links (References > Add from link…, and Claude's add_reference_from_url): main asks each
// link's size, shows the user one list to approve, then downloads only the links ticked. Downloads can't be undone, so
// that approval is the hard stop: before it, nothing is fetched beyond a HEAD request per link. Links are https only,
// after every redirect too; each picture and each batch has a size cap, read as a stream and stopped where the cap is
// reached; each link has a time limit of its own, so a server that never ends stops one link, not the batch. The bytes
// must sniff as PNG, JPEG or WebP (imageKind), whatever the name or the Content-Type says. Main decodes nothing: the
// page turns the bytes into a PNG as it does a picked file. No Electron here: main.ts passes the network in.
import { createHash } from 'node:crypto';
import { lookup as dnsLookup } from 'node:dns/promises';
import { isIP } from 'node:net';
import { imageKind } from '../shared/image-kind';
import type { FetchedPicture, LinkAsker, LinkToApprove, RefusedLink } from '../shared/ipc';
import { TEXT } from '../shared/text';
import { MAX_REFERENCE_BYTES } from './references';

/**
 * One answer from the network, for one request, never following a redirect: a 3xx comes back as it is, with its
 * Location. `body` is null for a HEAD or a redirect; `cancel` drops the rest of it.
 */
export interface FetchAnswer {
  status: number;
  location: string | null;
  /** The Content-Length the server gave, or null. */
  length: number | null;
  body: AsyncIterable<Uint8Array> | null;
  cancel(): void;
}

/** One request, redirect mode manual (see requestFetcher); `signal` ends it. */
export type Fetcher = (url: string, o: { method: 'HEAD' | 'GET'; signal: AbortSignal }) => Promise<FetchAnswer>;

/** The limits on one call. */
export interface Caps {
  /** Links in one call. */
  links: number;
  /** Bytes a picture. */
  bytes: number;
  /** Bytes a batch, all pictures together. */
  batchBytes: number;
  /** Time a link, its redirects and its whole body included. */
  timeoutMs: number;
  /** Redirects a link. */
  redirects: number;
}

/** The defaults: 10 links, 64 MB a picture (as a picked file), 256 MB a batch, 30 seconds and 5 redirects a link. */
export const CAPS: Readonly<Caps> = Object.freeze({ links: 10, bytes: MAX_REFERENCE_BYTES, batchBytes: 256 * 1024 * 1024, timeoutMs: 30_000, redirects: 5 });

export type { FetchedPicture, LinkAsker, LinkToApprove, RefusedLink };

export interface FetchOptions {
  /**
   * Shows the user the links and their sizes, one tick box each, and for Claude's links the ones refused after a
   * request went out, with why; a tick per listed link, or null for no. Asked at most once.
   */
  ask(list: LinkToApprove[], refused: RefusedLink[]): Promise<boolean[] | null>;
  /** Who asked: the user's own Add from link (the default), or Claude's add_reference_from_url. */
  from?: LinkAsker;
  /** Every address a host name has, for Claude's links (localAddress). Left out, the system's lookup. */
  lookup?: (host: string) => Promise<string[]>;
  get: Fetcher;
  caps?: Partial<Caps>;
  /** Aborts as the window the links are for closes: the batch stops there, and the links not yet in are refused. */
  signal?: AbortSignal;
}

/** A refusal of one link, with the words to show. */
class Refused extends Error {}
/** A redirect the link may not follow (off https, or too many): refused even when only sizing the link. */
class BadRedirect extends Refused {}

/**
 * A link of Claude's whose host is on a local network: refused before any request to it (the size probe included),
 * and for every redirect. `requested` is true when a request had already gone out (a redirect led there).
 */
class LocalRefused extends BadRedirect {
  constructor(
    readonly url: string,
    readonly requested: boolean,
    /** 'unknown': the host's lookup failed, so it couldn't be checked. */
    readonly why: 'local' | 'unknown' = 'local',
  ) {
    super(why === 'local' ? TEXT.reference.localAddress(url) : TEXT.reference.noAddress(url));
  }

  /** The line the user sees for it in the approval. */
  get shown(): string {
    return this.why === 'local' ? TEXT.reference.localBlocked(this.url) : TEXT.reference.noAddressBlocked(this.url);
  }
}

/** An IPv4 address as its four numbers, or null. */
function v4(text: string): number[] | null {
  const m = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(text);
  if (!m) return null;
  const n = m.slice(1).map(Number);
  return n.every((x) => x <= 255) ? n : null;
}

/** An IPv6 address as its eight 16-bit groups (an IPv4 tail made two), or null. */
function v6(text: string): number[] | null {
  let t = text.toLowerCase().replace(/%.*$/, '');
  const tail = /:(\d+\.\d+\.\d+\.\d+)$/.exec(t);
  if (tail) {
    const q = v4(tail[1]!);
    if (!q) return null;
    t = `${t.slice(0, tail.index)}:${((q[0]! << 8) | q[1]!).toString(16)}:${((q[2]! << 8) | q[3]!).toString(16)}`;
  }
  const halves = t.split('::');
  if (halves.length > 2) return null;
  const part = (h: string): string[] => (h === '' ? [] : h.split(':'));
  const head = part(halves[0]!);
  const back = halves.length === 2 ? part(halves[1]!) : [];
  const fill = 8 - head.length - back.length;
  if (halves.length === 1 ? head.length !== 8 : fill < 1) return null;
  const groups = [...head, ...Array.from({ length: halves.length === 2 ? fill : 0 }, () => '0'), ...back];
  if (groups.some((g) => !/^[0-9a-f]{1,4}$/.test(g))) return null;
  return groups.map((g) => parseInt(g, 16));
}

/**
 * Whether an address (v4 or v6 text) is loopback, private, link-local, CGNAT, unspecified, multicast, reserved or
 * broadcast (240/4), or in the benchmarking range 198.18/15, or an IPv4-mapped one.
 */
export function isLocalAddress(address: string): boolean {
  const a = v4(address);
  if (a) {
    const [x, y] = [a[0]!, a[1]!];
    return x === 127 || x === 10 || x === 0 || (x === 172 && y >= 16 && y <= 31) || (x === 192 && y === 168) || (x === 169 && y === 254) || (x === 100 && y >= 64 && y <= 127) || (x === 198 && (y === 18 || y === 19)) || x >= 224;
  }
  const g = v6(address);
  if (!g) return true; // not an address we can read: refused, to be safe
  if (g.slice(0, 7).every((x) => x === 0) && (g[7] === 0 || g[7] === 1)) return true; // :: and ::1
  if ((g[0]! & 0xfe00) === 0xfc00) return true; // fc00::/7
  if ((g[0]! & 0xffc0) === 0xfe80) return true; // fe80::/10
  if ((g[0]! & 0xff00) === 0xff00) return true; // ff00::/8, multicast
  if (g.slice(0, 5).every((x) => x === 0) && g[5] === 0xffff) {
    return isLocalAddress(`${g[6]! >> 8}.${g[6]! & 255}.${g[7]! >> 8}.${g[7]! & 255}`); // ::ffff:a.b.c.d
  }
  return false;
}

/** Names that only mean something on a local network. */
const LOCAL_SUFFIXES = ['.localhost', '.local', '.lan', '.internal', '.home.arpa'];

/**
 * Whether Claude's link may go to `at`: 'local' when its host is a local name (localhost, a name with no dot, .local,
 * .lan, .internal, .home.arpa) or when any address it resolves to is local (isLocalAddress); 'unknown' when the lookup
 * fails or gives no address, so it can't be checked; null when it may. A filter, not a guarantee: the name could
 * resolve differently between this lookup and the connection Electron makes.
 */
async function hostRefusal(at: URL, lookup: (host: string) => Promise<string[]>): Promise<'local' | 'unknown' | null> {
  const host = at.hostname.toLowerCase().replace(/\.$/, '');
  const bare = host.startsWith('[') && host.endsWith(']') ? host.slice(1, -1) : host;
  if (isIP(bare) !== 0) return isLocalAddress(bare) ? 'local' : null;
  if (host === 'localhost' || !host.includes('.') || LOCAL_SUFFIXES.some((s) => host.endsWith(s))) return 'local';
  let addresses: string[];
  try {
    addresses = await lookup(host);
  } catch {
    return 'unknown';
  }
  if (addresses.length === 0) return 'unknown';
  return addresses.some(isLocalAddress) ? 'local' : null;
}

const systemLookup = async (host: string): Promise<string[]> => (await dnsLookup(host, { all: true })).map((a) => a.address);

/** `text` as an https URL, or the refusal: not a link, not https, or with a user name or password in it. */
function httpsUrl(text: string): URL {
  let u: URL;
  try {
    u = new URL(text);
  } catch {
    throw new Refused(TEXT.reference.badLink(text));
  }
  if (u.protocol !== 'https:') throw new Refused(TEXT.reference.notHttps(text));
  if (u.username !== '' || u.password !== '') throw new Refused(TEXT.reference.badLink(text));
  return u;
}

/** A promise that rejects when `signal` aborts, for racing a step that might never end. */
function whenAborted(signal: AbortSignal): Promise<never> {
  return new Promise((_, reject) => {
    const stop = (): void => reject(new Refused('aborted'));
    if (signal.aborted) stop();
    else signal.addEventListener('abort', stop, { once: true });
  });
}

/**
 * Runs `step` with a fresh signal that aborts after `ms`; a step that is still running then is refused with `late`,
 * whether or not it heeds the signal.
 */
async function timed<T>(ms: number, late: string, step: (signal: AbortSignal, aborted: Promise<never>) => Promise<T>, stop?: { signal: AbortSignal; why: string }): Promise<T> {
  const c = new AbortController();
  const aborted = whenAborted(c.signal);
  aborted.catch(() => undefined);
  const timer = setTimeout(() => c.abort(), ms);
  // The whole batch stopped (its window closed): this step ends too, refused with the batch's reason.
  const halt = (): void => c.abort();
  stop?.signal.addEventListener('abort', halt, { once: true });
  try {
    if (stop?.signal.aborted) throw new Refused(stop.why);
    return await Promise.race([step(c.signal, aborted), aborted]);
  } catch (e) {
    if (stop?.signal.aborted) throw new Refused(stop.why);
    if (c.signal.aborted) throw new Refused(late);
    throw e;
  } finally {
    clearTimeout(timer);
    stop?.signal.removeEventListener('abort', halt);
    c.abort();
  }
}

/** The request for `url` with every redirect followed by hand, each one checked to be https: the answer and where it came from. */
async function follow(
  get: Fetcher,
  url: string,
  method: 'HEAD' | 'GET',
  caps: Caps,
  signal: AbortSignal,
  aborted: Promise<never>,
  local: ((at: URL) => Promise<'local' | 'unknown' | null>) | null,
): Promise<{ answer: FetchAnswer; at: URL }> {
  let at = httpsUrl(url);
  for (let hops = 0; ; hops++) {
    // Claude's links: each place, the first and every redirect, checked before it is asked for.
    const no = local === null ? null : await Promise.race([local(at), aborted]);
    if (no !== null) throw new LocalRefused(url, hops > 0, no);
    const answer = await Promise.race([get(at.href, { method, signal }), aborted]);
    if (answer.status < 300 || answer.status > 399) return { answer, at };
    answer.cancel();
    if (answer.location === null) throw new Refused(TEXT.reference.serverSaid(url, answer.status));
    if (hops >= caps.redirects) throw new BadRedirect(TEXT.reference.tooManyRedirects(url));
    let next: URL;
    try {
      next = new URL(answer.location, at);
    } catch {
      throw new BadRedirect(TEXT.reference.redirectNotHttps(url));
    }
    if (next.protocol !== 'https:' || next.username !== '' || next.password !== '') throw new BadRedirect(TEXT.reference.redirectNotHttps(url));
    at = next;
  }
}

/** The body, read until it ends, or refused once it passes `limit` bytes (`over` says why), the read stopped there. */
async function readCapped(answer: FetchAnswer, limit: number, over: string, aborted: Promise<never>): Promise<Uint8Array> {
  const chunks: Uint8Array[] = [];
  let size = 0;
  const body = answer.body;
  if (body === null) return new Uint8Array(0);
  const it = body[Symbol.asyncIterator]();
  try {
    for (;;) {
      const r = await Promise.race([it.next(), aborted]);
      if (r.done) break;
      size += r.value.length;
      if (size > limit) throw new Refused(over);
      // A copy: the network may reuse its buffer for the next chunk.
      chunks.push(new Uint8Array(r.value));
    }
  } catch (e) {
    answer.cancel();
    void Promise.resolve(it.return?.()).catch(() => undefined);
    throw e;
  }
  const out = new Uint8Array(size);
  let at = 0;
  for (const c of chunks) {
    out.set(c, at);
    at += c.length;
  }
  return out;
}

/** The name a download is kept under: the last part of its path, else 'picture', with the extension of what it is. */
export function downloadName(at: URL, kind: 'png' | 'jpeg' | 'webp'): string {
  let last = at.pathname.split('/').pop() ?? '';
  try {
    last = decodeURIComponent(last);
  } catch {
    // kept as it came
  }
  const stem = last.replace(/\.[^.]*$/, '').trim();
  return `${stem === '' ? 'picture' : stem}.${kind === 'jpeg' ? 'jpg' : kind}`;
}

const hashOf = (b: Uint8Array): string => createHash('sha256').update(b).digest('hex');

/**
 * Downloads the pictures at `urls`, after one approval: refused whole past `caps.links` links; otherwise each link is
 * checked (https), sized by a HEAD request, listed for the user (o.ask, once) with its site and size, and only the
 * links ticked are downloaded, one after another. A link is refused, with words saying why, when it isn't https or is
 * sent on to one that isn't, when the server says no, when it is over the picture's or the batch's cap, when it takes
 * longer than its time, or when its bytes aren't a PNG, JPEG or WebP. A picture with the same bytes as one before it in
 * the batch is refused as the same picture, so it is stored once. One answer a link, in the order given.
 */
export async function fetchPictures(urls: readonly string[], o: FetchOptions): Promise<FetchedPicture[]> {
  const caps: Caps = { ...CAPS, ...o.caps };
  const claude = o.from === 'claude';
  // Only Claude's links are kept off local networks: the user's own Add from link may reach any https host.
  const lookup = o.lookup ?? systemLookup;
  const local = claude ? (at: URL) => hostRefusal(at, lookup) : null;
  if (urls.length > caps.links) return urls.map((url) => ({ url, ok: false, why: TEXT.reference.tooManyLinks(caps.links) }));
  const out: (FetchedPicture | null)[] = urls.map(() => null);
  const refuse = (i: number, why: string): void => {
    out[i] = { url: urls[i]!, ok: false, why };
  };
  const why = (e: unknown, url: string): string => (e instanceof Refused ? e.message : TEXT.reference.linkFailed(url, e instanceof Error ? e.message : String(e)));

  // The sizes, all links at once: a link refused here (not https, a redirect off https, over the cap) is never listed.
  // Those refused after their HEAD went out are kept apart: for Claude's links the user sees them (M2 of the review).
  const listed: { i: number; item: LinkToApprove }[] = [];
  const afterRequest: { i: number; why: string; blocked?: true }[] = [];
  const refuseAfterRequest = (i: number, why: string): void => {
    refuse(i, why);
    afterRequest.push({ i, why });
  };
  // Claude's links blocked as local before any request: shown to the user as blocked, and told to Claude as local.
  const blocked: { i: number; why: string }[] = [];
  await Promise.all(
    urls.map(async (url, i) => {
      let site: string;
      try {
        site = httpsUrl(url).host;
      } catch (e) {
        return refuse(i, why(e, url));
      }
      let bytes: number | null = null;
      try {
        bytes = await timed(caps.timeoutMs, TEXT.reference.timedOut(url), async (signal, aborted) => {
          const { answer } = await follow(o.get, url, 'HEAD', caps, signal, aborted, local);
          answer.cancel();
          return answer.status >= 200 && answer.status < 300 ? answer.length : null;
        });
      } catch (e) {
        // A server that won't answer a HEAD may still answer a GET (its size then shows as unknown): only a redirect
        // the link may not follow is refused now.
        if (e instanceof LocalRefused) {
          if (!e.requested) return (blocked.push({ i, why: e.shown }), refuse(i, e.message));
          refuse(i, e.message);
          return void afterRequest.push({ i, why: e.shown, blocked: true });
        }
        if (e instanceof BadRedirect) return refuseAfterRequest(i, e.message);
        bytes = null;
      }
      if (bytes !== null && bytes > caps.bytes) return refuseAfterRequest(i, TEXT.reference.linkTooBig(url));
      listed.push({ i, item: { url, site, bytes } });
    }),
  );
  listed.sort((a, b) => a.i - b.i);
  afterRequest.sort((a, b) => a.i - b.i);

  // Claude's call: whenever a request went out, or a link was blocked as local, the user sees the dialog, even with
  // nothing left to approve; and Claude learns only that the links refused after a request were refused, not how each
  // server answered.
  const shownRefused: RefusedLink[] = claude
    ? [
        ...blocked.map((b) => ({ i: b.i, why: b.why, blocked: true as const })),
        ...afterRequest,
      ]
        .sort((a, b) => a.i - b.i)
        .map((r) => ({ url: urls[r.i]!, why: r.why, ...(r.blocked ? { blocked: true as const } : {}) }))
    : [];
  const ticks = listed.length || shownRefused.length ? await o.ask(listed.map((l) => l.item), shownRefused) : [];
  if (claude) for (const r of afterRequest) refuse(r.i, TEXT.reference.refusedBeforeDownload(urls[r.i]!));
  const chosen: number[] = [];
  listed.forEach((l, k) => {
    if (ticks === null) refuse(l.i, TEXT.reference.notApproved(l.item.url));
    else if (ticks[k] !== true) refuse(l.i, TEXT.reference.notChosen(l.item.url));
    else chosen.push(l.i);
  });

  let total = 0;
  const seen = new Map<string, string>();
  for (const i of chosen) {
    const url = urls[i]!;
    // The window closed after the approval: the links not yet in are not downloaded.
    if (o.signal?.aborted) {
      refuse(i, TEXT.reference.windowClosed(url));
      continue;
    }
    try {
      const got = await timed(caps.timeoutMs, TEXT.reference.timedOut(url), async (signal, aborted) => {
        const { answer, at } = await follow(o.get, url, 'GET', caps, signal, aborted, local);
        if (answer.status < 200 || answer.status > 299) {
          answer.cancel();
          throw new Refused(TEXT.reference.serverSaid(url, answer.status));
        }
        const left = caps.batchBytes - total;
        const limit = Math.min(caps.bytes, left);
        const over = limit === caps.bytes ? TEXT.reference.linkTooBig(url) : TEXT.reference.batchTooBig(url);
        if (answer.length !== null && answer.length > limit) {
          answer.cancel();
          throw new Refused(over);
        }
        return { bytes: await readCapped(answer, limit, over, aborted), at };
      }, o.signal ? { signal: o.signal, why: TEXT.reference.windowClosed(url) } : undefined);
      const kind = imageKind(got.bytes);
      if (kind === null) throw new Refused(TEXT.reference.notAPicture(url));
      const hash = hashOf(got.bytes);
      const first = seen.get(hash);
      if (first !== undefined) throw new Refused(TEXT.reference.samePicture(url, first));
      seen.set(hash, url);
      total += got.bytes.length;
      out[i] = { url, ok: true, bytes: got.bytes, name: downloadName(got.at, kind) };
    } catch (e) {
      refuse(i, why(e, url));
    }
  }
  return out.map((r, i) => r ?? { url: urls[i]!, ok: false, why: TEXT.reference.notApproved(urls[i]!) });
}

// ------------------------------------------------------------------ Electron's network

/** What requestFetcher needs of Electron's ClientRequest (net.request). */
export interface ClientRequestLike {
  on(event: 'redirect', fn: (status: number, method: string, url: string) => void): unknown;
  on(event: 'response', fn: (r: IncomingLike) => void): unknown;
  on(event: 'error', fn: (e: Error) => void): unknown;
  abort(): void;
  end(): void;
}
/** What requestFetcher needs of Electron's IncomingMessage: a stream of chunks with a status and headers. */
export interface IncomingLike extends AsyncIterable<Uint8Array> {
  statusCode: number;
  headers: Record<string, string | string[]>;
  on(event: 'error', fn: (e: Error) => void): unknown;
}
/** The options requestFetcher gives net.request: redirect manual, no cookies or credentials sent, and the app's bare name. */
export interface RequestOptions {
  url: string;
  method: 'HEAD' | 'GET';
  redirect: 'manual';
  credentials: 'omit';
  useSessionCookies: false;
  headers: { 'User-Agent': string; 'Accept-Language': string };
}

/**
 * A Fetcher on Electron's net.request, which goes through the app's own network settings (proxy, certificates). Not
 * net.fetch: with redirect 'manual' it rejects a redirect ("Redirect was cancelled") and hides where it led, so a link
 * sent on to another https link couldn't be followed. Here a redirect comes back as a 3xx with its Location, and the
 * request ends there (Electron cancels a manual redirect that isn't followed). Each request names itself Drydock alone:
 * Electron's own User-Agent tells the app's version and the system, and a server is to see no more than the address. So it
 * is with the language, the same for everybody: left out, Chromium sends those of the user's system.
 */
export function requestFetcher(request: (o: RequestOptions) => ClientRequestLike): Fetcher {
  return (url, { method, signal }) =>
    new Promise<FetchAnswer>((resolve, reject) => {
      const req = request({ url, method, redirect: 'manual', credentials: 'omit', useSessionCookies: false, headers: { 'User-Agent': 'Drydock', 'Accept-Language': 'en' } });
      let settled = false;
      const cancel = (): void => {
        try {
          req.abort();
        } catch {
          // already ended
        }
      };
      const stop = (): void => {
        cancel();
        if (!settled) {
          settled = true;
          reject(new Error('aborted'));
        }
      };
      if (signal.aborted) return stop();
      signal.addEventListener('abort', stop, { once: true });
      req.on('redirect', (status, _method, location) => {
        if (settled) return;
        settled = true;
        resolve({ status, location, length: null, body: null, cancel });
      });
      req.on('response', (r) => {
        // A response nobody reads (a HEAD's, one refused by its status or length, or before readCapped starts) would
        // otherwise throw its network error in main; a reader still sees the error through the iterator.
        r.on('error', () => undefined);
        if (settled) return cancel();
        settled = true;
        const header = (name: string): string | null => {
          const v = r.headers[name];
          return Array.isArray(v) ? (v[0] ?? null) : (v ?? null);
        };
        const len = Number(header('content-length'));
        resolve({
          status: r.statusCode,
          location: header('location'),
          length: header('content-length') !== null && Number.isFinite(len) && len >= 0 ? len : null,
          body: method === 'HEAD' ? null : r,
          cancel,
        });
      });
      req.on('error', (e) => {
        if (settled) return;
        settled = true;
        reject(e);
      });
      req.end();
    });
}

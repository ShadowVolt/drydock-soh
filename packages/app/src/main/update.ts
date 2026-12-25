// SPDX-License-Identifier: MIT
// A newer Drydock: asks the newest release at most once a day, and at the user's click fetches it and puts it in as the
// app quits. The builds aren't signed for Windows, so what is run is checked here: latest.json by its Ed25519 signature
// against the key built in, the file by its size and SHA-256 in latest.json. Never an older version, never without the
// click, nothing about the user or the design in a request.
//
// Nothing the server says is trusted: a wrong host, size, hash or signature ends in a refusal, and the version that runs
// stays as it was. Programs that run as the same user are out of its reach, as everywhere in Drydock.
import { spawn } from 'node:child_process';
import { createHash, createPublicKey, verify } from 'node:crypto';
import { accessSync, chmodSync, closeSync, constants, createReadStream, existsSync, fsyncSync, openSync, readSync, realpathSync, renameSync, rmSync, statSync, writeFileSync, writeSync } from 'node:fs';
import { mkdir, open, readdir, readFile, rename, rm, stat, statfs, writeFile } from 'node:fs/promises';
import { dirname, isAbsolute, join } from 'node:path';
import { TEXT } from '../shared/text';
import type { UpdateStatus } from '../shared/update';
import type { FetchAnswer, Fetcher } from './fetch-references';

const T = TEXT.updates;

/**
 * Where the newest release is asked for: the repository's releases page, https://github.com/<owner>/<repository>/releases.
 * Under it GitHub serves latest/download/<file> (drafts and prereleases left out), download/v<version>/<file> and
 * tag/v<version>. Empty until the owner says so: then nothing is asked, and the status says 'noAddress'. A build for
 * others must not have one before that word.
 */
export const RELEASES: string = 'https://github.com/ShadowVolt/drydock-soh/releases';
/** The key latest.json is signed with, SPKI in base64. The owner makes it with scripts/release.mjs, which reads this line; empty refuses every update. */
export const UPDATE_KEY: string = 'MCowBQYDK2VwAyEA6q/JqJxBMpDJp7Wu7aeKmaqPbPWNpcKxRb12N0t1t1Q=';

const DAY = 24 * 60 * 60 * 1000;
/** How often the running app looks whether a day has passed. */
const LOOK_EVERY = 60 * 60 * 1000;
/** A copy that never asked waits this long, so that the welcome's box (shell/strip.ts) comes before the first question. */
const FIRST_LOOK = 10 * 60 * 1000;
/** latest.json and its signature: the most they may be, and how long one may take. */
const SMALL_BYTES = 64 * 1024;
const SMALL_MS = 30_000;
/** The file: how long the server may say nothing, and the most a signed size may claim. */
const SILENCE_MS = 60_000;
const FILE_BYTES = 2 * 1024 ** 3;
const HOPS = 5;
/** Files of the update folder besides the fetched one: the newest version ever named with a right signature, and the one last put in. */
const NEWEST = 'newest.txt';
const TRIED = 'tried.txt';

/** One file of a release. */
export interface LatestFile {
  system: 'win32' | 'linux';
  file: string;
  bytes: number;
  sha256: string;
}

/** latest.json, signed as latest.json.sig (base64) over its exact bytes. */
export interface Latest {
  version: string;
  files: LatestFile[];
}

export interface UpdaterDeps {
  version: string;
  platform: NodeJS.Platform;
  /** This copy's own file where it can be replaced: Drydock's folder of the Windows installer, or the AppImage; null for a zip, a tar.gz or a checkout. */
  installed: { how: 'nsis' | 'appimage'; at: string } | null;
  /** Where a fetched file waits: a folder of the updater's own, emptied at each start. */
  dir: string;
  settings: { daily(): boolean; askedAt(): number | null; saveAskedAt(ms: number): void };
  /** The app's own network settings; a redirect comes back instead of being followed (requestFetcher), so each host is checked. */
  fetch: Fetcher;
  openPage(url: string): void;
  /** Starts the ordinary quit, with its questions about unsaved designs. */
  quit(): void;
  log(m: string): void;
  /** For the cases (test/update.test.ts) alone: main.ts gives none of these three. */
  releases?: string;
  key?: string;
  /** Starts a program that outlives the app. */
  run?(file: string, args: readonly string[], env: NodeJS.ProcessEnv, cwd: string): void;
}

/** A refusal whose message is a sentence for the user. */
export class Refusal extends Error {}

// ------------------------------------------------------------------ versions, latest.json

const VERSION = /^(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})(?:-([0-9A-Za-z]{1,20}(?:\.[0-9A-Za-z]{1,20}){0,4}))?$/;

export function isVersion(v: unknown): v is string {
  return typeof v === 'string' && VERSION.test(v);
}

/** Below 0 when `a` is older than `b`, above 0 when newer; by semver's order, so 1.0.0-beta.2 comes before 1.0.0. Both must be versions. */
export function compareVersions(a: string, b: string): number {
  const [x, y] = [VERSION.exec(a), VERSION.exec(b)];
  if (!x || !y) throw new Error(`not a version: ${x ? b : a}`);
  for (let i = 1; i <= 3; i++) {
    const d = Number(x[i]) - Number(y[i]);
    if (d !== 0) return d;
  }
  if (x[4] === undefined || y[4] === undefined) return Number(x[4] === undefined) - Number(y[4] === undefined);
  const [p, q] = [x[4].split('.'), y[4].split('.')];
  for (let i = 0; i < Math.max(p.length, q.length); i++) {
    const [m, n] = [p[i], q[i]];
    if (m === undefined || n === undefined) return m === undefined ? -1 : 1;
    if (m === n) continue;
    const [dm, dn] = [/^\d+$/.test(m), /^\d+$/.test(n)];
    if (dm && dn) {
      const d = Number(m) - Number(n);
      if (d !== 0) return d;
    } else if (dm !== dn) return dm ? -1 : 1;
    else return m < n ? -1 : 1;
  }
  return 0;
}

const ENDS: Readonly<Record<LatestFile['system'], string>> = { win32: '-setup.exe', linux: '.AppImage' };

/** latest.json out of its bytes, only when `signature` (base64) is the key's over exactly them. Nothing is parsed before that. */
export function readLatest(bytes: Uint8Array, signature: string, key: string): Latest {
  let right = false;
  try {
    const k = createPublicKey({ key: Buffer.from(key, 'base64'), format: 'der', type: 'spki' });
    right = k.asymmetricKeyType === 'ed25519' && verify(null, bytes, k, Buffer.from(signature.trim(), 'base64'));
  } catch {
    right = false;
  }
  if (!right) throw new Refusal(T.badSignature);
  let o: Partial<Latest> | null;
  try {
    o = JSON.parse(Buffer.from(bytes).toString('utf8')) as Partial<Latest> | null;
  } catch {
    throw new Refusal(T.badList);
  }
  if (!isVersion(o?.version) || !Array.isArray(o.files)) throw new Refusal(T.badList);
  const files = (o.files as (Partial<LatestFile> | null)[]).map((f): LatestFile => {
    const { system, file, bytes: size, sha256 } = f ?? {};
    if (
      (system !== 'win32' && system !== 'linux') ||
      // A plain file name: it becomes part of an address and of a path.
      typeof file !== 'string' || !/^Drydock-[A-Za-z0-9._-]{1,80}$/.test(file) || !file.endsWith(ENDS[system]) ||
      typeof size !== 'number' || !Number.isSafeInteger(size) || size <= 0 || size > FILE_BYTES ||
      typeof sha256 !== 'string' || !/^[0-9a-f]{64}$/.test(sha256)
    )
      throw new Refusal(T.badList);
    return { system, file, bytes: size, sha256 };
  });
  return { version: o.version, files };
}

// ------------------------------------------------------------------ the network

/**
 * Whether an address may be asked, the first and each redirect: GitHub and the hosts its downloads come from, over https.
 * A release address on this very PC (a try from one build to the next) allows its own origin and no other.
 */
export function mayAsk(url: string, releases: string): boolean {
  let at: URL;
  let home: URL;
  try {
    at = new URL(url);
    home = new URL(releases);
  } catch {
    return false;
  }
  if (at.username !== '' || at.password !== '') return false;
  if (home.protocol === 'http:' && home.hostname === '127.0.0.1') return at.origin === home.origin;
  return home.protocol === 'https:' && at.protocol === 'https:' && at.port === '' && (at.hostname === 'github.com' || at.hostname.endsWith('.githubusercontent.com'));
}

/** Ends a request that says nothing for `ms`; each beat() starts the time anew. */
class Alive {
  private readonly c = new AbortController();
  private timer: NodeJS.Timeout | undefined;
  private readonly gone: Promise<never>;
  constructor(private readonly ms: number) {
    this.gone = new Promise<never>((_, no) => this.c.signal.addEventListener('abort', () => no(this.c.signal.reason), { once: true }));
    this.gone.catch(() => undefined);
    this.beat();
  }
  get signal(): AbortSignal {
    return this.c.signal;
  }
  beat(): void {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.stop(new Refusal(T.silent)), this.ms);
  }
  /** `p`, or the end of the request if that comes first. */
  or<V>(p: Promise<V>): Promise<V> {
    return Promise.race([p, this.gone]);
  }
  stop(why: Error): void {
    clearTimeout(this.timer);
    this.c.abort(why);
  }
  end(): void {
    clearTimeout(this.timer);
  }
}

// ------------------------------------------------------------------ files

/** Reads `file` through a hash; with `to` (an open file) it also copies it there, so that what was hashed is what was written. */
function hashSync(file: string, to?: number): { bytes: number; sha256: string } {
  const from = openSync(file, 'r');
  try {
    const hash = createHash('sha256');
    const block = Buffer.allocUnsafe(1024 * 1024);
    let bytes = 0;
    for (;;) {
      const n = readSync(from, block, 0, block.length, null);
      if (n === 0) return { bytes, sha256: hash.digest('hex') };
      hash.update(block.subarray(0, n));
      if (to !== undefined) for (let at = 0; at < n; ) at += writeSync(to, block, at, n - at);
      bytes += n;
    }
  } finally {
    closeSync(from);
  }
}

async function isFile(file: string, f: LatestFile): Promise<boolean> {
  try {
    if ((await stat(file)).size !== f.bytes) return false;
    const hash = createHash('sha256');
    for await (const chunk of createReadStream(file)) hash.update(chunk as Buffer);
    return hash.digest('hex') === f.sha256;
  } catch {
    return false;
  }
}

/** `env` without what the running AppImage put in: its mount goes away with it. */
function outsideAppImage(env: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  const mount = env.APPDIR;
  const out: NodeJS.ProcessEnv = {};
  for (const [k, v] of Object.entries(env)) {
    if (v === undefined || k === 'APPIMAGE' || k === 'APPDIR' || k === 'ARGV0' || k === 'OWD') continue;
    if (!mount || !v.includes(mount)) {
      out[k] = v;
      continue;
    }
    const left = v.split(':').filter((p) => !p.startsWith(mount)).join(':');
    if (left !== '') out[k] = left;
  }
  return out;
}

function runDetached(file: string, args: readonly string[], env: NodeJS.ProcessEnv, cwd: string): void {
  const child = spawn(file, args, { detached: true, stdio: 'ignore', env, cwd });
  child.on('error', () => undefined); // told by the missing pid
  if (child.pid === undefined) throw new Error("the new version's file didn't start");
  child.unref();
}

/**
 * What starts the new AppImage. It must not start while this copy still holds the single-instance lock, or it would hand
 * over to it and end: so a shell waits for this process first, 30 seconds at most. The paths are the script's arguments,
 * never part of its text.
 */
const START_AFTER = 'n=0; while kill -0 "$1" 2>/dev/null && [ $n -lt 300 ]; do sleep 0.1; n=$((n+1)); done; shift; exec "$@"';

// ------------------------------------------------------------------ the updater

export class Updater {
  private now: UpdateStatus = { is: 'idle', at: null, on: false };
  private readonly listeners = new Set<(s: UpdateStatus) => void>();
  private readonly releases: string;
  private readonly key: string;
  /** What the last good latest.json offers this copy. */
  private offer: { version: string; file: LatestFile } | null = null;
  /** A question, a download or a check of the file is under way: a second call, from whichever window, does nothing. */
  private busy = false;
  private alive: Alive | null = null;
  /** The user said Update and Restart, and the quit it started is still going. */
  private wanted = false;

  constructor(readonly d: UpdaterDeps) {
    this.releases = (d.releases ?? RELEASES).replace(/\/+$/, '');
    this.key = d.key ?? UPDATE_KEY;
  }

  /** Whether there is an address to ask at all; without one, nothing offers the daily look. */
  get hasAddress(): boolean {
    return this.releases !== '';
  }

  get status(): UpdateStatus {
    if (!this.hasAddress) return { is: 'noAddress' };
    return this.now.is === 'idle' ? { is: 'idle', at: this.d.settings.askedAt(), on: this.d.settings.daily() } : this.now;
  }

  /** Each new status. */
  onStatus(fn: (s: UpdateStatus) => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  private set(s: UpdateStatus): void {
    this.now = s;
    for (const fn of this.listeners) fn(this.status);
  }

  /** The app is up: asks now when a day has passed and the setting is on, and once a day while it runs. */
  start(): void {
    if (this.releases === '') return;
    this.busy = true;
    void this.tidy()
      .catch((e: unknown) => this.d.log(`update: the update folder couldn't be tidied: ${String(e)}`))
      .then(() => {
        this.busy = false;
        if (this.d.settings.askedAt() === null) setTimeout(() => this.look(), FIRST_LOOK).unref();
        else this.look();
        setInterval(() => this.look(), LOOK_EVERY).unref();
      });
  }

  /** Removes what an earlier run fetched, and says so if the update it started never went in. */
  private async tidy(): Promise<void> {
    const tried = await this.kept(TRIED);
    await this.empty();
    if (tried !== null && compareVersions(tried, this.d.version) > 0) this.set({ is: 'failed', why: T.notPutIn(tried) });
  }

  /** Empties the folder but for NEWEST. A file still in use (the installer that has just started this copy) goes at a later start. */
  private async empty(): Promise<void> {
    await mkdir(this.d.dir, { recursive: true });
    for (const f of await readdir(this.d.dir)) if (f !== NEWEST) await rm(join(this.d.dir, f), { recursive: true, force: true }).catch(() => undefined);
  }

  /** A version noted in the folder, or null. */
  private async kept(file: string): Promise<string | null> {
    const v = await readFile(join(this.d.dir, file), 'utf8').catch(() => null);
    return isVersion(v) ? v : null;
  }

  private look(): void {
    if (!this.d.settings.daily()) return;
    const at = this.d.settings.askedAt();
    const since = at === null ? DAY : Date.now() - at;
    // A time ahead of the clock (the clock was set back) counts as a day passed.
    if (since >= DAY || since < 0) void this.ask(false);
  }

  /** The user's own Check for Updates. */
  check(): void {
    void this.ask(true);
  }

  private async ask(byUser: boolean): Promise<void> {
    if (this.busy || this.now.is === 'ready' || this.releases === '') return;
    if (this.key === '') return this.set({ is: 'failed', why: T.noKey });
    this.busy = true;
    // The once-a-day question leaves an update already offered on show.
    const quiet = !byUser && this.now.is === 'available';
    if (!quiet) this.set({ is: 'checking' });
    try {
      // Noted before the answer, so a server that fails is asked once a day too.
      this.d.settings.saveAskedAt(Date.now());
      const list = await this.small('latest.json');
      const latest = readLatest(list, Buffer.from(await this.small('latest.json.sig')).toString('latin1'), this.key);
      const newest = await this.kept(NEWEST);
      // An old list, rightly signed in its day, given again: it can't lead to a version already known to be behind.
      if (newest !== null && compareVersions(latest.version, newest) < 0) throw new Refusal(T.olderThanBefore(latest.version, newest));
      await mkdir(this.d.dir, { recursive: true });
      await writeFile(join(this.d.dir, NEWEST), latest.version);
      if (compareVersions(latest.version, this.d.version) <= 0) {
        this.offer = null;
        this.set({ is: 'current', at: Date.now() });
        return;
      }
      const file = latest.files.find((f) => f.system === this.d.platform);
      if (!file) throw new Refusal(T.notForThisSystem(latest.version));
      this.offer = { version: latest.version, file };
      this.set({ is: 'available', version: latest.version, bytes: file.bytes, install: this.d.installed !== null });
    } catch (e) {
      const why = this.why(e);
      if (!quiet) this.set({ is: 'failed', why });
    } finally {
      this.busy = false;
    }
  }

  /** Fetches the offered version, or opens its page where this copy can't be replaced. */
  get(): void {
    if (this.busy || this.now.is !== 'available' || !this.offer) return;
    if (!this.d.installed) return this.d.openPage(`${this.releases}/tag/v${this.offer.version}`);
    void this.fetchOffer(this.offer, this.d.installed.how);
  }

  private async fetchOffer({ version, file }: { version: string; file: LatestFile }, how: 'nsis' | 'appimage'): Promise<void> {
    this.busy = true;
    this.set({ is: 'fetching', version, share: 0 });
    const part = join(this.d.dir, `${file.file}.part`);
    const alive = (this.alive = new Alive(SILENCE_MS));
    let coming = false;
    try {
      await this.empty();
      // The installer unpacks the new files beside the old ones (build/installer.nsi). Five times the download covers
      // both, reasoned from what zlib does to such files.
      const disk = await statfs(this.d.dir);
      if (disk.bavail * disk.bsize < file.bytes * (how === 'nsis' ? 5 : 1.1)) throw new Refusal(T.diskFull);
      const answer = await this.open(`${this.releases}/download/v${version}/${file.file}`, alive);
      coming = true;
      const hash = createHash('sha256');
      let bytes = 0;
      let shown = 0;
      const to = await open(part, 'wx', 0o600);
      try {
        for await (const chunk of this.chunks(answer, alive, true)) {
          bytes += chunk.length;
          if (bytes > file.bytes) throw new Refusal(T.wrongFile);
          hash.update(chunk);
          await to.appendFile(chunk);
          const share = Math.floor((bytes / file.bytes) * 100) / 100;
          if (share > shown) {
            shown = share;
            this.set({ is: 'fetching', version, share });
          }
        }
        await to.sync();
      } finally {
        await to.close();
      }
      if (bytes < file.bytes) throw new Refusal(T.cutOff);
      if (hash.digest('hex') !== file.sha256) throw new Refusal(T.wrongFile);
      await rename(part, join(this.d.dir, file.file));
      this.set({ is: 'ready', version });
    } catch (e) {
      await rm(part, { force: true }).catch(() => undefined);
      this.set({ is: 'failed', why: this.why(e, coming) });
    } finally {
      alive.end();
      this.alive = null;
      this.busy = false;
    }
  }

  /** Update and Restart: remembers it and asks for the quit. The file is checked first, while the user can still be told. */
  restart(): void {
    if (this.busy || this.now.is !== 'ready' || !this.offer) return;
    this.busy = true;
    const { file } = this.offer;
    void isFile(join(this.d.dir, file.file), file).then((good) => {
      this.busy = false;
      if (!good) return this.set({ is: 'failed', why: T.changed });
      this.wanted = true;
      this.d.quit();
    });
  }

  /** The user kept a window open at the quit: nothing is installed at a later one. */
  quitStopped(): void {
    this.wanted = false;
  }

  /** Last thing before the app is gone, every design settled: checks the file again and starts the installer, or puts the new AppImage in place and starts it. Does nothing unless restart() was asked. */
  quitting(): void {
    this.alive?.stop(new Error('Drydock quits'));
    const { installed } = this.d;
    if (!this.wanted || !this.offer || !installed) return;
    this.wanted = false;
    const { version, file } = this.offer;
    const fetched = join(this.d.dir, file.file);
    const run = this.d.run ?? runDetached;
    try {
      // The next start tells the user if this version didn't come up.
      writeFileSync(join(this.d.dir, TRIED), version);
      if (installed.how === 'nsis') {
        const is = hashSync(fetched);
        if (is.bytes !== file.bytes || is.sha256 !== file.sha256) throw new Error('the fetched file changed');
        // The installer waits for this copy to end and starts the new one (build/installer.nsi). Its folder isn't
        // Drydock's own, which it replaces.
        run(fetched, ['--updated'], process.env, this.d.dir);
      } else {
        this.replaceAppImage(fetched, installed.at, file);
        const flags = process.argv.includes('--no-sandbox') ? ['--no-sandbox'] : [];
        run('/bin/sh', ['-c', START_AFTER, 'sh', String(process.pid), installed.at, ...flags], outsideAppImage(process.env), this.d.dir);
      }
    } catch (e) {
      this.d.log(`update: ${version} wasn't put in: ${String(e)}`);
    }
  }

  /** Copies the new AppImage beside the old one, hashing what it writes, and swaps it in with one rename: at any stop one whole file is there. The name stays, so links and Claude's settings stay right. */
  private replaceAppImage(fetched: string, at: string, file: LatestFile): void {
    const next = `${at}.new`;
    rmSync(next, { force: true });
    try {
      const to = openSync(next, 'wx', 0o700);
      let is: { bytes: number; sha256: string };
      try {
        is = hashSync(fetched, to);
        fsyncSync(to);
      } finally {
        closeSync(to);
      }
      if (is.bytes !== file.bytes || is.sha256 !== file.sha256) throw new Error('the fetched file changed');
      chmodSync(next, (statSync(at).mode & 0o777) | 0o100);
      renameSync(next, at);
    } catch (e) {
      rmSync(next, { force: true });
      throw e;
    }
  }

  // ---------------------------------------------------------------- asking

  /** The answer at `url`, each redirect checked before it is followed. */
  private async open(url: string, alive: Alive): Promise<FetchAnswer> {
    let at = url;
    for (let hops = 0; hops <= HOPS; hops++) {
      if (!mayAsk(at, this.releases)) throw new Refusal(T.elsewhere);
      const a = await alive.or(this.d.fetch(at, { method: 'GET', signal: alive.signal }));
      if (a.status === 200 && a.body) return a;
      a.cancel();
      if (a.status < 300 || a.status > 399 || a.location === null) throw new Refusal(T.serverSaid(a.status));
      at = new URL(a.location, at).href;
    }
    throw new Refusal(T.elsewhere);
  }

  private async *chunks(a: FetchAnswer, alive: Alive, beats: boolean): AsyncGenerator<Uint8Array> {
    const it = a.body![Symbol.asyncIterator]();
    try {
      for (;;) {
        const next = await alive.or(it.next());
        if (next.done) return;
        if (beats) alive.beat();
        yield next.value;
      }
    } finally {
      a.cancel();
    }
  }

  /** One of the two small files of the newest release, whole. */
  private async small(file: string): Promise<Uint8Array> {
    const alive = (this.alive = new Alive(SMALL_MS));
    try {
      const got: Uint8Array[] = [];
      let bytes = 0;
      for await (const chunk of this.chunks(await this.open(`${this.releases}/latest/download/${file}`, alive), alive, false)) {
        bytes += chunk.length;
        if (bytes > SMALL_BYTES) throw new Refusal(T.badList);
        got.push(chunk);
      }
      return Buffer.concat(got);
    } finally {
      alive.end();
      this.alive = null;
    }
  }

  /** An error as a sentence for the user; the log gets the error itself. `coming`: the server had answered with the file. */
  private why(e: unknown, coming = false): string {
    this.d.log(`update: ${String(e)}`);
    if (e instanceof Refusal) return e.message;
    const code = (e as NodeJS.ErrnoException | null)?.code;
    if (code === 'ENOSPC' || code === 'EDQUOT') return T.diskFull;
    if (/net::ERR_/.test(String(e))) return coming ? T.cutOff : T.noNetwork;
    return typeof code === 'string' ? T.notSaved : T.cutOff;
  }
}

/** What this copy is, from where it runs (UpdaterDeps.installed). */
export function installedAs(o: { packaged: boolean; execPath: string; env: Readonly<Record<string, string | undefined>>; platform: NodeJS.Platform }): UpdaterDeps['installed'] {
  if (!o.packaged) return null;
  if (o.platform === 'win32') {
    // The installer leaves its uninstaller beside Drydock.exe; the zip has none.
    const at = dirname(o.execPath);
    return existsSync(join(at, 'Uninstall Drydock.exe')) ? { how: 'nsis', at } : null;
  }
  const { APPIMAGE: image, APPDIR: mount } = o.env;
  // Both are inherited by whatever an AppImage starts, so they count only when this program runs from that mount.
  if (o.platform !== 'linux' || !image || !mount || !isAbsolute(image) || !o.execPath.startsWith(`${mount.replace(/\/+$/, '')}/`)) return null;
  try {
    const at = realpathSync(image);
    // One the user may not replace (in a system folder) gets the page.
    accessSync(at, constants.W_OK);
    accessSync(dirname(at), constants.W_OK);
    return { how: 'appimage', at };
  } catch {
    return null;
  }
}

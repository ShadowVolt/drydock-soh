// SPDX-License-Identifier: MIT
// The game's state as the library hook's status replies give it, and the poller that asks for them (Systems S1 Task 7,
// after the 12-07 library plan's Task 3). Status is a request too, so it is asked only while some tab wants it (the
// Library panel, or a library action waiting), one at a time, every STATUS_EVERY_MS.
//
// The hook answers status at once whatever else it holds: while a library job runs or a game dialog is open, its reply
// says `busy` and gives the reason other requests wait as `waiting` (drydock-library-hook packages/library-hook/
// src/plugin.cpp status() and poll()). A ready reply with no `busy` field is from an older hook, one that answered
// nothing while a job ran: with it a wait never ends by itself, as silence means nothing.
import type { HookResult, LibraryStatus } from '../../shared/library';
import { TEXT } from '../../shared/text';
import { Withdrawn, type HookClient, type Pending } from './hook-client';

export const STATUS_EVERY_MS = 10_000;
/** A status not answered in this long means the game isn't running with the hook. */
export const STATUS_WAIT_MS = 3_000;
/** A wait for the game ends when no status has been answered at all for this long: the game or the hook is gone. */
export const QUIET_LIMIT_MS = 30_000;
/** How often the poller looks at its clock. */
export const POLL_TICK_MS = 250;

/** The longest text taken from the hook for one line. */
const MAX_LINE = 300;

/** A string from the hook as one plain line: control characters out, spaces folded, at most MAX_LINE characters; null for anything else or an empty one. */
export function plainLine(v: unknown, max = MAX_LINE): string | null {
  if (typeof v !== 'string') return null;
  // eslint-disable-next-line no-control-regex
  const t = v.replace(/[\u0000-\u001f\u007f-\u009f\u2028\u2029]/g, ' ').replace(/\s+/g, ' ').trim();
  if (t === '') return null;
  return t.length > max ? `${t.slice(0, max - 3)}...` : t;
}

/** The client build as the status names it: the hook's label for a known build, else the exe's md5, else "unknown". */
export function buildName(b: unknown): string {
  const o = b !== null && typeof b === 'object' ? (b as Record<string, unknown>) : {};
  const label = plainLine(o.label, 40);
  if (label) return label;
  if (typeof o.md5 === 'string' && /^[0-9a-f]{32}$/i.test(o.md5)) return o.md5.toLowerCase();
  return 'unknown';
}

/** The status a reply gives; null is no answer within STATUS_WAIT_MS. */
export function statusOf(r: HookResult | null): LibraryStatus {
  if (r === null) return { kind: 'notRunning' };
  if (r.ok !== true) {
    if (typeof r.error === 'string' && r.error.startsWith('Unknown op')) return { kind: 'tooOld', text: TEXT.library.tooOld };
    return { kind: 'notRunning' };
  }
  const build = buildName(r.build);
  if (r.ready !== true) return { kind: 'refused', build, text: TEXT.library.unknownBuild(build) };
  return {
    kind: 'ready',
    build,
    inGame: r.inGame === true,
    inStudio: r.inDesigner === true,
    busy: r.busy === true,
    waiting: plainLine(r.waiting),
    offline: r.runMode === 5 || r.runMode === 6,
    oldHook: typeof r.busy !== 'boolean',
  };
}

/** The status bar's words. */
export function statusText(s: LibraryStatus): string {
  const t = TEXT.library.status;
  switch (s.kind) {
    case 'unavailable':
      return s.text;
    case 'checking':
      return t.checking;
    case 'notRunning':
      return s.oldHook ? t.oldHookJob : t.notRunning;
    case 'tooOld':
      return t.tooOld;
    case 'refused':
      return t.refused(s.build);
    case 'ready': {
      const line = s.busy ? t.busy : s.waiting ? t.waiting(s.waiting) : s.offline ? t.offline : s.inStudio ? t.inStudio : s.inGame ? t.inGame : t.ready(s.build);
      return s.oldHook ? t.oldHook(line) : line;
    }
  }
}

const same = (a: LibraryStatus, b: LibraryStatus): boolean => JSON.stringify(a) === JSON.stringify(b);

export class StatusPoller {
  private readonly keys = new Set<string>();
  private stopTimer: (() => void) | null = null;
  private out: { p: Pending; at: number } | null = null;
  private lastSent = -Infinity;
  private current: LibraryStatus = { kind: 'checking' };
  private answeredAt: number | null = null;
  /** The last status the hook answered (not a silence), shown again when a wait ends and nothing is left asking. */
  private lastAnswered: LibraryStatus | null = null;
  /** When polling last began: the quiet clock counts from then or the last answer, whichever is later. */
  private since = 0;
  private readonly quiet = new Map<string, { fn: () => void; from: number; fired: boolean }>();
  private missed = 0;
  private old = false;
  /** Those waiting on fresh(): told at the next answer, or when it doesn't come in STATUS_WAIT_MS. */
  private waiters: (() => void)[] = [];
  private freshKeys = 0;

  constructor(
    private readonly o: {
      client(): HookClient | null;
      /** Why there is no client (no hook folder, not Windows), shown as the status. */
      why(): string;
      every(ms: number, fn: () => void): () => void;
      now(): number;
      changed(s: LibraryStatus): void;
    },
  ) {}

  get status(): LibraryStatus {
    return this.current;
  }

  /** When a status was last answered (the poller's clock), or null before the first answer since polling began. */
  get lastAnswer(): number | null {
    return this.answeredAt;
  }

  /** The last answer was from a hook older than the one that answers status during a job (kept while later ones go unanswered). */
  get oldHook(): boolean {
    return this.old;
  }

  /** Status requests in a row that got no answer in STATUS_WAIT_MS. */
  get missedInARow(): number {
    return this.missed;
  }

  /** Whether a status request is out now. */
  get asking(): boolean {
    return this.out !== null;
  }

  private set(s: LibraryStatus): void {
    if (same(s, this.current)) return;
    this.current = s;
    this.o.changed(s);
  }

  /** Whether a library action waits on the game now (a `<tab>:wait` key is on). */
  private jobWaits(): boolean {
    for (const k of this.keys) if (k.endsWith(':wait')) return true;
    return false;
  }

  /** Polling runs while any key is on: `<tab>:panel`, `<tab>:box`, `<tab>:wait`. */
  want(key: string, on: boolean): void {
    const was = this.keys.size > 0;
    if (on) this.keys.add(key);
    else this.keys.delete(key);
    // The last wait ended: an older hook's silence no longer means a job runs. If a panel or box still asks, the status
    // is asked again; if nothing asks, the last answered status stays on the bar, as no new answer is coming.
    if (!on && this.current.kind === 'notRunning' && this.current.oldHook === true && !this.jobWaits()) {
      if (this.keys.size > 0) {
        this.set({ kind: 'checking' });
        this.checkNow();
      } else {
        this.set(this.lastAnswered ?? { kind: 'checking' });
      }
    }
    if (!was && this.keys.size > 0) {
      this.since = this.o.now();
      this.answeredAt = null;
      this.stopTimer = this.o.every(POLL_TICK_MS, () => this.tick());
      this.tick();
    } else if (was && this.keys.size === 0) {
      this.stopTimer?.();
      this.stopTimer = null;
    }
  }

  /** Stops for good (the app quits): no key wants status, the timer stops, a status out is withdrawn, and fresh() waiters are told. */
  stop(): void {
    this.keys.clear();
    this.stopTimer?.();
    this.stopTimer = null;
    this.quiet.clear();
    const out = this.out;
    this.out = null;
    out?.p.withdraw();
    this.tell();
  }

  /**
   * The status as of now: the last answer when it is younger than STATUS_EVERY_MS, else one status asked now (or the
   * one out) and waited for, STATUS_WAIT_MS at most.
   */
  async fresh(): Promise<LibraryStatus> {
    if (this.answeredAt !== null && this.o.now() - this.answeredAt < STATUS_EVERY_MS && this.current.kind !== 'notRunning') return this.current;
    const key = `fresh:${++this.freshKeys}`;
    const told = new Promise<void>((r) => this.waiters.push(r));
    this.want(key, true);
    if (!this.out) this.send();
    if (!this.out) this.tell(); // no client, or the request couldn't be written
    await told;
    this.want(key, false);
    return this.current;
  }

  private tell(): void {
    for (const w of this.waiters.splice(0)) w();
  }

  /** One status now, unless one is out (an action found the status stale). */
  checkNow(): void {
    if (!this.out) this.send();
  }

  /**
   * Calls fn once when no status has been answered for QUIET_LIMIT_MS while polling runs, counting from now or the
   * last answer, whichever is later; an answer starts a new spell. Never while the last answer came from an older hook,
   * which is silent during every job. Returns a stop function.
   */
  onQuiet(key: string, fn: () => void): () => void {
    this.quiet.set(key, { fn, from: this.o.now(), fired: false });
    return () => void this.quiet.delete(key);
  }

  private send(): void {
    const client = this.o.client();
    if (!client) {
      this.set({ kind: 'unavailable', text: this.o.why() });
      return;
    }
    let p: Pending;
    try {
      p = client.send('status');
    } catch {
      this.set({ kind: 'notRunning' });
      return;
    }
    const at = this.o.now();
    this.out = { p, at };
    this.lastSent = at;
    if (this.current.kind === 'unavailable') this.set({ kind: 'checking' });
    p.result.then(
      (r) => {
        if (this.out?.p !== p) return;
        this.out = null;
        this.missed = 0;
        this.answeredAt = this.o.now();
        for (const w of this.quiet.values()) w.fired = false;
        const s = statusOf(r);
        this.old = s.kind === 'ready' && s.oldHook;
        this.lastAnswered = s;
        this.set(s);
        this.tell();
        client.clean(p.id);
      },
      (e) => {
        if (!(e instanceof Withdrawn) && this.out?.p === p) this.out = null;
      },
    );
  }

  private tick(): void {
    const now = this.o.now();
    if (this.out && now - this.out.at >= STATUS_WAIT_MS) {
      const { p } = this.out;
      this.out = null;
      this.missed += 1;
      p.withdraw();
      // An older hook answers no status while it runs a job: during a wait its silence is the job, not the game gone.
      this.set(this.old && this.jobWaits() ? { kind: 'notRunning', oldHook: true } : { kind: 'notRunning' });
      this.tell();
    }
    if (!this.out && this.keys.size > 0 && now - this.lastSent >= STATUS_EVERY_MS) this.send();
    if (this.oldHook) return;
    const last = Math.max(this.since, this.answeredAt ?? -Infinity);
    for (const w of [...this.quiet.values()]) {
      if (w.fired) continue;
      if (now - Math.max(last, w.from) >= QUIET_LIMIT_MS) {
        w.fired = true;
        w.fn();
      }
    }
  }
}

// SPDX-License-Identifier: MIT
// The usage log of a guided build: one file a build in the settings folder's usage/, a JSON line an event, appended as
// it happens. Which design has which build is in usage/builds.json, by path, so that no path is in a log. The types in
// shared/usage.ts say what may be in it. It is never sent, and never goes into a .SoH.
//
// Every line is built here field by field. Nothing a page, Claude or the listener hands over is copied whole. Nothing
// here may stop the app or a call: a write that fails is left out, and only its error code is told.
import { createHash, randomUUID } from 'node:crypto';
import { appendFileSync, closeSync, existsSync, fstatSync, mkdirSync, openSync, readFileSync, readSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { GUIDE_STEPS } from '@drydock-soh/core/api';
import type { GuideMove, GuideStepId } from '../shared/guide';
import { TEXT } from '../shared/text';
import { IDLE_MS, NO_USAGE, USAGE_VERSION, type TokenCount, type UsageLine, type UsageStatus } from '../shared/usage';
import { writeFileAtomicSync } from './file-guard';
import type { EndedCall } from './mcp-backend';
import type { TabId } from './tabs';
import type { TokensUsed } from './usage-tokens';

export interface UsageLogDeps {
  /** The settings folder's usage/. */
  dir: string;
  version: string;
  pathOf(tab: TabId): string | null;
  /** The id of the Claude session that runs in the pane of this tab's window, or null (ClaudePanes.session). */
  sessionBeside(tab: TabId): string | null;
  /** Whether a call that reaches Drydock now can be the pane's: whether any pane runs Claude. */
  paneRuns(): boolean;
  /** Tells the tab's page. */
  changed(tab: TabId, s: UsageStatus): void;
  /** Asks the user before a log is deleted. */
  mayDelete(tab: TabId): Promise<boolean>;
  showInFolder(file: string): void;
}

/** A design's build, as builds.json holds it. */
interface Build {
  id: string;
  label: string;
  since: number;
  on: boolean;
}

/** What is held for an open tab, with a build or without: the panel's step is wanted when a build starts. */
interface Open {
  /** The design's key in builds.json; null while it has no file. */
  key: string | null;
  build: Build | null;
  tokens: TokenCount | null;
  step: GuideStepId | null;
  openedAt: number;
  activeAt: number;
  activeMs: number;
  /** The user's edits not yet written. */
  ops: Map<string, number>;
  undos: number;
  redos: number;
  timer: ReturnType<typeof setTimeout> | null;
}

/** How long counted edits wait for another line before they get their own, so a crash loses little. */
const HAND_WAIT_MS = 60_000;
/** An edit op is a name in code. Anything else could be a user's text, and is counted as 'unknown'. */
const OP_NAME = /^[A-Za-z][A-Za-z0-9]{0,39}$/;
/** A build's id is its file's name, so one from builds.json is checked before it becomes a path. */
const BUILD_ID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;

const isRecord = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const codeOf = (e: unknown): string => (isRecord(e) && typeof e.code === 'string' ? e.code : 'error');
const keyOf = (path: string | null): string | null => (path === null ? null : process.platform === 'win32' ? resolve(path).toLowerCase() : resolve(path));

const KINDS = ['input', 'output', 'cacheRead', 'cacheWrite'] as const;

function addTokens(sum: TokenCount | null, more: Record<string, unknown>): TokenCount {
  const out: TokenCount = sum ? { ...sum } : { input: null, output: null, cacheRead: null, cacheWrite: null };
  for (const k of KINDS) {
    const n = more[k];
    if (typeof n === 'number' && Number.isFinite(n)) out[k] = (out[k] ?? 0) + n;
  }
  return out;
}

export class UsageLog {
  private readonly tabs = new Map<TabId, Open>();
  /** The tab last worked on beside each pane session: its tokens go to that tab's build. */
  private readonly beside = new Map<string, TabId>();
  /** Files whose last line is known to end. */
  private readonly whole = new Set<string>();
  private guideHash: string | null = null;
  private warned = false;

  constructor(
    readonly d: UsageLogDeps,
    private readonly now: () => number = Date.now,
  ) {}

  status(tab: TabId): UsageStatus {
    const t = this.open(tab);
    if (!t.build) return NO_USAGE;
    return { state: t.build.on ? 'on' : 'off', label: t.build.label, since: t.build.since, tokens: t.tokens };
  }

  async start(tab: TabId, label: string): Promise<UsageStatus> {
    const t = this.open(tab);
    if (t.build) return t.build.on ? this.status(tab) : this.setLogging(tab, true);
    const build: Build = { id: randomUUID(), label, since: this.now(), on: true };
    t.build = build;
    t.tokens = null;
    this.clearHand(t);
    const head = this.append(t, {
      at: build.since,
      kind: 'build',
      version: USAGE_VERSION,
      build: build.id,
      label,
      app: this.d.version,
      guide: (this.guideHash ??= createHash('sha256').update(JSON.stringify(GUIDE_STEPS)).digest('hex')),
      system: process.platform,
    });
    // A build that couldn't be found again tomorrow isn't started.
    if (!head || !this.keep(t.key, build)) {
      this.erase(build);
      t.build = null;
      throw new Error(TEXT.usage.cantStart);
    }
    this.restartStep(t);
    return this.told(tab);
  }

  async setLogging(tab: TabId, on: boolean): Promise<UsageStatus> {
    const t = this.open(tab);
    if (!t.build || t.build.on === on) return this.status(tab);
    if (on) {
      t.build.on = true;
      this.append(t, { at: this.now(), kind: 'logging', on: true });
      this.restartStep(t);
    } else {
      this.flushHand(t);
      this.append(t, { at: this.now(), kind: 'logging', on: false });
      this.clearHand(t);
      t.build.on = false;
    }
    this.keep(t.key, t.build);
    return this.told(tab);
  }

  async remove(tab: TabId): Promise<UsageStatus> {
    const build = this.open(tab).build;
    if (!build || !(await this.d.mayDelete(tab))) return this.status(tab);
    // The tab may have closed, or shown another design, while the question was up.
    const t = this.tabs.get(tab);
    if (!t || t.build !== build) return NO_USAGE;
    if (!this.erase(build)) throw new Error(TEXT.usage.cantDelete);
    this.clearHand(t);
    t.build = null;
    t.tokens = null;
    this.keep(t.key, null);
    return this.told(tab);
  }

  show(tab: TabId): void {
    const build = this.open(tab).build;
    if (build) this.d.showInFolder(this.fileOf(build));
  }

  /** The panel went to a step. */
  step(tab: TabId, m: GuideMove): void {
    this.guard(() => {
      const t = this.open(tab);
      this.near(tab);
      const at = this.now();
      if (t.build?.on && m.was && m.was.step === t.step) {
        this.active(t, at);
        this.flushHand(t);
        const f = m.was.figures;
        this.append(t, {
          at,
          kind: 'stepEnd',
          step: m.was.step,
          end: m.was.end,
          openMs: at - t.openedAt,
          activeMs: t.activeMs,
          idleMs: IDLE_MS,
          figures: { parts: f.parts, triangles: f.triangles, bytes: f.bytes, hullVolume: f.hullVolume, problems: f.problems },
        });
      } else if (m.step === t.step) return;
      t.step = m.step;
      this.restartStep(t, true);
    });
  }

  /**
   * Every message of a page to its document worker (DocRequest), as it passes main: the user's edits, undos and redos are
   * counted by op name. Called for each one, so it looks at `type` first, never keeps the message and never
   * throws: the message goes on after it.
   */
  sent(tab: TabId, m: unknown): void {
    this.guard(() => {
      if (!isRecord(m)) return;
      const type = m.type;
      if (type !== 'edit' && type !== 'companionEdit' && type !== 'undo' && type !== 'redo') return;
      const t = this.open(tab);
      this.near(tab);
      if (!t.build?.on) return;
      const edits: unknown[] = type === 'edit' && Array.isArray(m.edits) ? m.edits : type === 'companionEdit' ? [m.edit] : [];
      // A tick of the panel is in the stepEnd line already.
      const ops = edits.map((e) => (isRecord(e) && typeof e.op === 'string' && OP_NAME.test(e.op) ? e.op : 'unknown')).filter((op) => op !== 'setGuideStep');
      if (type === 'undo') t.undos++;
      else if (type === 'redo') t.redos++;
      else if (ops.length === 0) return;
      for (const op of ops) t.ops.set(op, (t.ops.get(op) ?? 0) + 1);
      this.active(t, this.now());
      t.timer ??= setTimeout(() => this.guard(() => this.flushHand(t)), HAND_WAIT_MS).unref();
    });
  }

  /** A call of Claude's ended. */
  called(c: EndedCall): void {
    this.guard(() => {
      if (c.tab === null) return;
      const t = this.open(c.tab);
      this.near(c.tab);
      if (!t.build?.on) return;
      const at = this.now();
      this.active(t, at);
      this.flushHand(t);
      const { tool, ok, ms, bytes, edited, brought, cleared } = c;
      this.append(t, { at, kind: 'call', tool, ok, ms, bytes, edited, brought, cleared, from: this.d.paneRuns() ? 'pane' : 'other' });
    });
  }

  tokens(u: TokensUsed): void {
    this.guard(() => {
      const runsBeside = (tab: TabId): boolean => this.d.sessionBeside(tab) === u.session;
      // The tab last worked on beside that session, else one that is beside it now. The last answers for a report that
      // arrives after its Claude ended.
      const tab = this.beside.get(u.session) ?? [...this.tabs.keys()].find(runsBeside);
      const t = tab === undefined ? undefined : this.tabs.get(tab);
      if (tab === undefined || !t?.build?.on) return;
      const { input, output, cacheRead, cacheWrite } = u.tokens;
      const tokens = { input, output, cacheRead, cacheWrite };
      if (!this.append(t, { at: this.now(), kind: 'tokens', model: u.model, source: 'telemetry', tokens })) return;
      t.tokens = addTokens(t.tokens, { ...tokens });
      this.told(tab);
    });
  }

  /** As GuideNotesStore.moved. */
  moved(tab: TabId, path: string | null, opened: boolean): void {
    this.guard(() => {
      const t = this.tabs.get(tab);
      const key = keyOf(path);
      if (opened) {
        const step = t?.step ?? null;
        if (t) this.leave(t);
        this.tabs.delete(tab);
        this.forget(tab);
        const next = this.open(tab, key);
        next.step = step;
        this.restartStep(next);
        this.told(tab);
        return;
      }
      if (!t || t.key === key) return;
      // A first save or Save As: the build follows the design the user goes on with.
      const from = t.key;
      t.key = key;
      if (!t.build) return;
      if (from !== null) this.keep(from, null);
      this.keep(key, t.build);
    });
  }

  dropTab(tab: TabId): void {
    this.guard(() => {
      const t = this.tabs.get(tab);
      if (t) this.leave(t);
      this.tabs.delete(tab);
      this.forget(tab);
    });
  }

  /** The app quits: what is counted and not yet written goes into the files, before this returns. */
  close(): void {
    this.guard(() => {
      for (const t of this.tabs.values()) this.leave(t);
      this.tabs.clear();
      this.beside.clear();
    });
  }

  private guard(f: () => void): void {
    try {
      f();
    } catch (e) {
      this.warn(e);
    }
  }

  /** Once a run, and by code alone: an error's message holds the path. */
  private warn(e: unknown): void {
    if (this.warned) return;
    this.warned = true;
    console.warn(`the usage log couldn't be written (${codeOf(e)})`);
  }

  private told(tab: TabId): UsageStatus {
    const s = this.status(tab);
    this.d.changed(tab, s);
    return s;
  }

  /** The tab's state, read from disk the first time it is asked for. */
  private open(tab: TabId, key = keyOf(this.d.pathOf(tab))): Open {
    let t = this.tabs.get(tab);
    if (t) return t;
    t = { key, build: null, tokens: null, step: null, openedAt: 0, activeAt: 0, activeMs: 0, ops: new Map(), undos: 0, redos: 0, timer: null };
    this.tabs.set(tab, t);
    const build = key === null ? undefined : this.builds()?.[key];
    // A log the user deleted by hand is a build no longer.
    if (build && existsSync(this.fileOf(build))) {
      t.build = { ...build };
      t.tokens = this.tokensIn(build);
      this.append(t, { at: this.now(), kind: 'opened' });
    }
    return t;
  }

  private near(tab: TabId): void {
    try {
      const session = this.d.sessionBeside(tab);
      if (session !== null) this.beside.set(session, tab);
    } catch (e) {
      this.warn(e);
    }
  }

  private forget(tab: TabId): void {
    for (const [session, at] of this.beside) if (at === tab) this.beside.delete(session);
  }

  /** The step's time starts over; with `say`, or with a step open, the file is told which step that is. */
  private restartStep(t: Open, say = false): void {
    const at = this.now();
    t.openedAt = at;
    t.activeAt = at;
    t.activeMs = 0;
    if (say || t.step !== null) this.append(t, { at, kind: 'step', step: t.step });
  }

  /** Adds the time since the last thing done, up to IDLE_MS of it. */
  private active(t: Open, at: number): void {
    t.activeMs += Math.max(0, Math.min(at - t.activeAt, IDLE_MS));
    t.activeAt = at;
  }

  private leave(t: Open): void {
    this.flushHand(t);
    this.clearHand(t);
    // Without the panel's figures there is no stepEnd to write: this line says where the visit ended.
    if (t.step !== null) this.append(t, { at: this.now(), kind: 'step', step: null });
  }

  private clearHand(t: Open): void {
    if (t.timer !== null) clearTimeout(t.timer);
    t.timer = null;
    t.ops.clear();
    t.undos = 0;
    t.redos = 0;
  }

  private flushHand(t: Open): void {
    if (t.ops.size === 0 && t.undos === 0 && t.redos === 0) return;
    this.append(t, { at: this.now(), kind: 'hand', ops: Object.fromEntries(t.ops), undos: t.undos, redos: t.redos });
    // Also when it couldn't be written: the counts don't pile up on a full disk.
    this.clearHand(t);
  }

  private fileOf(b: Build): string {
    return join(this.d.dir, `${b.id}.jsonl`);
  }

  /** Writes a line while the build's log is on. False when nothing was written. */
  private append(t: Open, line: UsageLine): boolean {
    if (!t.build?.on) return false;
    const file = this.fileOf(t.build);
    try {
      mkdirSync(this.d.dir, { recursive: true });
      // A crash or a full disk can leave half a line: the next one starts on its own.
      const start = this.whole.has(file) || endsLine(file) ? '' : '\n';
      appendFileSync(file, `${start}${JSON.stringify(line)}\n`);
      this.whole.add(file);
      return true;
    } catch (e) {
      this.whole.delete(file);
      this.warn(e);
      return false;
    }
  }

  private tokensIn(b: Build): TokenCount | null {
    let sum: TokenCount | null = null;
    try {
      for (const text of readFileSync(this.fileOf(b), 'utf8').split('\n')) {
        try {
          const line: unknown = JSON.parse(text);
          if (isRecord(line) && line.kind === 'tokens' && isRecord(line.tokens)) sum = addTokens(sum, line.tokens);
        } catch {
          // An empty or half line.
        }
      }
    } catch (e) {
      this.warn(e);
    }
    return sum;
  }

  /** builds.json by design key; null when it is there and can't be read, and then it is never written over. */
  private builds(): Record<string, Build> | null {
    let raw: unknown;
    try {
      raw = JSON.parse(readFileSync(join(this.d.dir, 'builds.json'), 'utf8'));
    } catch (e) {
      if (codeOf(e) === 'ENOENT') return {};
      this.warn(e);
      return null;
    }
    if (!isRecord(raw)) return null;
    const out: Record<string, Build> = {};
    for (const [key, v] of Object.entries(raw)) {
      if (isRecord(v) && typeof v.id === 'string' && BUILD_ID.test(v.id) && typeof v.label === 'string' && typeof v.since === 'number') out[key] = { id: v.id, label: v.label, since: v.since, on: v.on === true };
    }
    return out;
  }

  /** Puts a design's build into builds.json, or takes it out. Read anew, so other builds stay. True with no key. */
  private keep(key: string | null, build: Build | null): boolean {
    if (key === null) return true;
    const all = this.builds();
    if (!all) return false;
    if (build) all[key] = build;
    else delete all[key];
    try {
      mkdirSync(this.d.dir, { recursive: true });
      writeFileAtomicSync(join(this.d.dir, 'builds.json'), Buffer.from(JSON.stringify(all, null, 1)));
      return true;
    } catch (e) {
      this.warn(e);
      return false;
    }
  }

  private erase(b: Build): boolean {
    try {
      rmSync(this.fileOf(b), { force: true });
      this.whole.delete(this.fileOf(b));
      return true;
    } catch (e) {
      this.warn(e);
      return false;
    }
  }
}

/** Whether a file ends with a whole line; true for one that isn't there or is empty. */
function endsLine(file: string): boolean {
  if (!existsSync(file)) return true;
  const fd = openSync(file, 'r');
  try {
    const size = fstatSync(fd).size;
    const last = Buffer.alloc(1);
    return size === 0 || (readSync(fd, last, 0, 1, size - 1) === 1 && last[0] === 10);
  } finally {
    closeSync(fd);
  }
}

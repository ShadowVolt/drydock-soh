// SPDX-License-Identifier: MIT
// Main's side of each window's two worker threads (1b design §5.1): the document worker, which holds the design, its
// one history and the Claude tools' session, and the check worker it hands its checks to, joined by a MessageChannel.
// Main passes the page's requests on (only the types the page may send), keeps the tool results and snapshots it asked
// for, and sends everything else to the page. A worker that stops is started again at once. No Electron here: main.ts
// passes in how to start a worker and how to reach the page.
import type { ToolResult } from '@drydock-soh/tools';
import type { CompanionTexts } from '@drydock-soh/core-rs';
import { MAIN_EVENTS, PAGE_REQUESTS, type DocEvent, type DocRequest, type LayerStates, type SaveWritten } from '../shared/doc-protocol';
import type { WindowView } from '@drydock-soh/tools';
import { TEXT } from '../shared/text';
import type { RecoverySnapshot } from './recovery';
import type { TabId } from './tabs';
import type { DesignShape } from '../shared/report';

/** What DocWorkers needs of a worker thread (node:worker_threads' Worker has these). */
export interface WorkerLike {
  postMessage(m: unknown, transfer?: readonly unknown[]): void;
  on(ev: 'message' | 'error' | 'exit', fn: (a: any) => void): void;
  terminate(): Promise<number>;
}

export interface DocWorkersOptions {
  spawnDoc(): WorkerLike;
  /** Starts a check worker on `port` (its workerData.port). */
  spawnCheck(port: unknown): WorkerLike;
  /** A new MessageChannel's two ends: `a` goes to the check worker, `b` to the document worker. */
  channel(): { a: unknown; b: unknown };
  toPage(id: TabId, e: DocEvent): void;
  /**
   * The window's document worker stopped; a new one is already starting. Told once per worker. After RESTARTS stops
   * within RESTART_WINDOW_MS no new one is started, and the reason is TEXT.document.workerKeepsStopping.
   */
  lost(id: TabId, reason: string): void;
  /**
   * The core failed in the window's document worker, just before the worker stops (`lost` follows): `reason` is the core's
   * own words and `asked`, JSON, what was asked of the design since it was opened. For the log.
   */
  coreLost?(id: TabId, e: { readonly reason: string; readonly asked: string }): void;
  /** A fault of a worker's that no other call here tells of, for the error log. */
  fault?(text: string): void;
  /** The clock in ms, for the restart limit; default Date.now. */
  now?(): number;
}

/** How many times a worker is started again within RESTART_WINDOW_MS before main stops starting it. */
export const RESTARTS = 3;
export const RESTART_WINDOW_MS = 60_000;

/**
 * The library thumbnail main gets from a tab's worker: the PNG, the step count it was drawn at, the camera used, and the
 * SHA-256 of the saved design file the drawn design is (null when the design drawn isn't the saved one).
 */
export interface LibraryThumbnail {
  png: Uint8Array;
  seq: number;
  camera: WindowView['camera'];
  source: string | null;
}

interface Waiting<T> {
  resolve(v: T): void;
  reject(e: Error): void;
}

interface Pair {
  doc: WorkerLike;
  /** Null between a document worker's stop and its new pair, and for good once main gave up on the document worker. */
  check: WorkerLike | null;
  /** What main last sent of each kind, sent again to a new document worker. */
  files: DocRequest | null;
  meta: DocRequest | null;
  /** After a restart, the page's next accepted open clears the path the session had: it is sent again then. */
  metaAfterOpen: boolean;
  /** The ids of the page's open requests passed on and not yet answered. */
  opens: Set<number>;
  tools: Map<number, Waiting<ToolResult>>;
  snapshots: Map<number, Waiting<RecoverySnapshot>>;
  layers: Map<number, Waiting<LayerStates>>;
  thumbs: Map<number, Waiting<LibraryThumbnail>>;
  shapes: Map<number, Waiting<DesignShape | null>>;
  texts: Map<number, Waiting<CompanionTexts>>;
  warned: boolean;
  /** When each worker stopped lately, for the restart limit. */
  docStops: number[];
  checkStops: number[];
  /** The document worker said that the core failed in it: that is why it stops. */
  coreFailed: boolean;
  /** The document worker kept stopping and was not started again: the page's requests are refused. */
  gaveUp: boolean;
}

const PASSES: ReadonlySet<string> = new Set(PAGE_REQUESTS);
const KEPT: ReadonlySet<string> = new Set(MAIN_EVENTS);

/** A path inside app.asar as the unpacked copy beside it (app.asar.unpacked); any other path as it is. */
export function unpackedPath(p: string): string {
  return p.replace(/([\\/])app\.asar(?=[\\/])/, '$1app.asar.unpacked');
}

const message = (e: unknown): string => (e instanceof Error ? e.message : String(e)) || 'unknown error';

/** Whether a worker's error is node's stop for passing its heap limit. */
const outOfMemory = (e: unknown): boolean => (e as { code?: unknown } | null)?.code === 'ERR_WORKER_OUT_OF_MEMORY';

export class DocWorkers {
  private readonly pairs = new Map<TabId, Pair>();
  private ids = 0;

  constructor(private readonly o: DocWorkersOptions) {}

  /** Starts the window's two workers. */
  add(id: TabId): void {
    if (this.pairs.has(id)) return;
    const pair: Pair = {
      doc: null as unknown as WorkerLike,
      check: null,
      files: null,
      meta: null,
      metaAfterOpen: false,
      opens: new Set(),
      tools: new Map(),
      snapshots: new Map(),
      thumbs: new Map(),
      shapes: new Map(),
      layers: new Map(),
      texts: new Map(),
      warned: false,
      docStops: [],
      checkStops: [],
      coreFailed: false,
      gaveUp: false,
    };
    this.pairs.set(id, pair);
    this.startDoc(id, pair);
  }

  /** Stops the tab's workers (the tab closed); the calls still waiting are refused with the tab-closed words. */
  remove(id: TabId): void {
    const pair = this.pairs.get(id);
    if (!pair) return;
    this.pairs.delete(id);
    this.failCalls(id, pair, TEXT.claude.windowClosed);
    // Each worker on its own: a throw from one (or none being there) must not stop the other's or the caller's cleanup.
    for (const worker of [pair.doc, pair.check]) {
      try {
        void worker?.terminate().catch(() => 0);
      } catch (e) {
        console.warn(`a worker couldn't be stopped: ${message(e)}`);
      }
    }
  }

  /** A message from the window's page: only PAGE_REQUESTS types pass; anything else is dropped and logged once. */
  fromPage(id: TabId, m: unknown): void {
    const pair = this.pairs.get(id);
    if (!pair) return;
    const type = m !== null && typeof m === 'object' ? (m as { type?: unknown }).type : undefined;
    if (typeof type !== 'string' || !PASSES.has(type)) {
      if (!pair.warned) {
        pair.warned = true;
        console.warn(`window ${id}'s page sent a message the document worker doesn't take from it (${String(type)}); it was dropped`);
      }
      return;
    }
    if (pair.gaveUp) {
      const rid = (m as { id?: unknown }).id;
      // A pick's or preview's id is its own, not a host request's: it is answered stale with its own event type.
      if (typeof rid === 'number' && type === 'pick') this.o.toPage(id, { type: 'picked', id: rid, answer: { ok: false, stale: true } });
      else if (typeof rid === 'number' && type === 'preview') this.o.toPage(id, { type: 'previewed', id: rid, answer: { ok: false, stale: true } });
      else if (typeof rid === 'number' && type === 'wire') this.o.toPage(id, { type: 'wired', id: rid, answer: { ok: false, stale: true } });
      else if (typeof rid === 'number' && (type === 'libraryTexture' || type === 'effectFrame')) this.o.toPage(id, { type: 'libraryTextured', id: rid, answer: { ok: false, reason: 'stale' } });
      else if (typeof rid === 'number' && type === 'uvDisplay') this.o.toPage(id, { type: 'uvDisplayed', id: rid, answer: { ok: false, stale: true } });
      else if (typeof rid === 'number' && type === 'ownTexture') this.o.toPage(id, { type: 'ownTextured', id: rid, answer: { ok: false, reason: 'stale' } });
      else if (typeof rid === 'number') this.o.toPage(id, { type: 'reply', id: rid, ok: false, error: TEXT.document.workerKeepsStopping });
      return;
    }
    if (type === 'open') {
      const rid = (m as { id?: unknown }).id;
      if (typeof rid === 'number') pair.opens.add(rid);
    }
    this.post(pair, m);
  }

  /** Main's own messages to the window's document worker. `files` and `meta` are kept and sent to a new one. */
  send(id: TabId, m: DocRequest): void {
    const pair = this.pairs.get(id);
    if (!pair) return;
    if (m.type === 'files') pair.files = m;
    if (m.type === 'meta') {
      pair.meta = m;
      pair.metaAfterOpen = false;
    }
    this.post(pair, m);
  }

  /** Runs a tool call in the window's document worker. Rejects with its refusal, or when the worker stops first. */
  tool(id: TabId, name: string, args: Record<string, unknown>): Promise<ToolResult> {
    const pair = this.pairs.get(id);
    if (!pair) return Promise.reject(new Error(TEXT.claude.windowClosed));
    if (pair.gaveUp) return Promise.reject(new Error(TEXT.claude.workerStopped));
    const n = ++this.ids;
    return new Promise<ToolResult>((resolve, reject) => {
      pair.tools.set(n, { resolve, reject });
      this.post(pair, { type: 'tool', id: n, name, args });
    });
  }

  /** The design's bytes as the worker has them now (null with no design open), its step count and its companion text. */
  snapshot(id: TabId): Promise<RecoverySnapshot> {
    const pair = this.pairs.get(id);
    if (!pair) return Promise.reject(new Error(TEXT.claude.windowClosed));
    if (pair.gaveUp) return Promise.reject(new Error(TEXT.claude.workerStopped));
    const n = ++this.ids;
    return new Promise((resolve, reject) => {
      pair.snapshots.set(n, { resolve, reject });
      this.post(pair, { type: 'snapshot', id: n });
    });
  }

  /** The design as numbers, for the diagnostics; rejects when the worker stops first. */
  shape(id: TabId): Promise<DesignShape | null> {
    const pair = this.pairs.get(id);
    if (!pair) return Promise.reject(new Error(TEXT.claude.windowClosed));
    if (pair.gaveUp) return Promise.reject(new Error(TEXT.claude.workerStopped));
    const n = ++this.ids;
    return new Promise((resolve, reject) => {
      pair.shapes.set(n, { resolve, reject });
      this.post(pair, { type: 'shape', id: n });
    });
  }

  /** How the disk has each paint layer of the window's design (LayerStates); rejects when the worker stops first. */
  layerStates(id: TabId): Promise<LayerStates> {
    const pair = this.pairs.get(id);
    if (!pair) return Promise.reject(new Error(TEXT.claude.windowClosed));
    if (pair.gaveUp) return Promise.reject(new Error(TEXT.claude.workerStopped));
    const n = ++this.ids;
    return new Promise((resolve, reject) => {
      pair.layers.set(n, { resolve, reject });
      this.post(pair, { type: 'layerStates', id: n });
    });
  }

  /**
   * The companion's texts of save `written.save`, with the names and hashes the files written for it got: asked in the
   * middle of the write, before the companion. Rejects with why there are none: the core refused the names, or the worker
   * that began the save is gone.
   */
  saveText(id: TabId, written: SaveWritten): Promise<CompanionTexts> {
    const pair = this.pairs.get(id);
    if (!pair) return Promise.reject(new Error(TEXT.save.tabClosed));
    if (pair.gaveUp) return Promise.reject(new Error(TEXT.document.workerKeepsStopping));
    const n = ++this.ids;
    return new Promise((resolve, reject) => {
      pair.texts.set(n, { resolve, reject });
      this.post(pair, { type: 'saveText', id: n, written });
    });
  }

  /**
   * The library thumbnail of the tab's design (Systems S1 Task 7): drawn from `camera`, else from the tab's own view,
   * LIBRARY_THUMBNAIL_PX square and unlabelled, with the step count it was drawn at. Rejects with why there is none, or
   * when the worker stops first. Main's own: the page never sees it.
   */
  thumbnail(id: TabId, camera?: WindowView['camera']): Promise<LibraryThumbnail> {
    const pair = this.pairs.get(id);
    if (!pair) return Promise.reject(new Error(TEXT.claude.windowClosed));
    if (pair.gaveUp) return Promise.reject(new Error(TEXT.claude.workerStopped));
    const n = ++this.ids;
    return new Promise((resolve, reject) => {
      pair.thumbs.set(n, { resolve, reject });
      this.post(pair, { type: 'thumbnail', id: n, ...(camera ? { camera } : {}) } satisfies DocRequest);
    });
  }

  /** The window's page is gone or about to reload: tells the document worker `{ type: 'busy', on: false }`, so a drag the page never ended can't hold Claude's calls for good. */
  pageReset(id: TabId): void {
    const pair = this.pairs.get(id);
    if (pair) this.post(pair, { type: 'busy', on: false });
  }

  // ------------------------------------------------------------------ the workers

  private post(pair: Pair, m: unknown, transfer?: readonly unknown[]): void {
    try {
      if (transfer) pair.doc.postMessage(m, transfer);
      else pair.doc.postMessage(m);
    } catch (e) {
      console.warn(`the document worker couldn't be sent a message: ${message(e)}`);
    }
  }

  /** Starts a document worker and its check worker; sends it the files and path main last sent. */
  private startDoc(id: TabId, pair: Pair): void {
    const doc = this.o.spawnDoc();
    pair.doc = doc;
    pair.coreFailed = false;
    let gone = false;
    const stopped = (reason: string, why: string = TEXT.claude.workerStopped): void => {
      if (gone) return;
      gone = true;
      if (this.pairs.get(id) !== pair || pair.doc !== doc) return;
      this.failCalls(id, pair, why);
      pair.opens.clear();
      const check = pair.check;
      // The check worker goes with it: a new pair starts, and the old check worker's exit is not a restart.
      pair.check = null;
      void check?.terminate().catch(() => 0);
      if (this.tooMany(pair.docStops)) {
        // A worker that can't start (a missing file, a throw as it loads) would stop again at once, for good.
        console.warn(`window ${id}'s document worker stopped ${RESTARTS + 1} times within ${RESTART_WINDOW_MS / 1000} s (last: ${reason}); it is not started again`);
        pair.gaveUp = true;
        this.o.lost(id, TEXT.document.workerKeepsStopping);
        return;
      }
      this.startDoc(id, pair);
      if (pair.files) this.post(pair, pair.files);
      if (pair.meta) {
        this.post(pair, pair.meta);
        pair.metaAfterOpen = true;
      }
      this.o.lost(id, reason);
    };
    doc.on('message', (e: DocEvent) => {
      if (pair.doc === doc) this.fromDoc(id, pair, e);
    });
    doc.on('error', (e: unknown) =>
      // Past its heap limit (doc-worker-memory.ts) node stops the worker with ERR_WORKER_OUT_OF_MEMORY and main lives on.
      outOfMemory(e) ? stopped(TEXT.document.outOfMemory, TEXT.claude.workerOutOfMemory) : stopped(`the document worker crashed: ${message(e)}`),
    );
    doc.on('exit', () => stopped(pair.coreFailed ? TEXT.document.coreFailed : 'the document worker stopped'));
    this.startCheck(id, pair);
  }

  /** Starts a check worker on a new channel and gives the document worker the other end. */
  private startCheck(id: TabId, pair: Pair): void {
    const { a, b } = this.o.channel();
    const check = this.o.spawnCheck(a);
    pair.check = check;
    let gone = false;
    const stopped = (why: string): void => {
      if (gone) return;
      gone = true;
      if (this.pairs.get(id) !== pair || pair.check !== check) return;
      if (this.tooMany(pair.checkStops)) {
        console.warn(`window ${id}'s check worker stopped ${RESTARTS + 1} times within ${RESTART_WINDOW_MS / 1000} s (last: ${why}); it is not started again`);
        // Nothing may wait on a checker that isn't coming: the document worker settles every check as failed.
        this.post(pair, { type: 'checksUnavailable' });
        return;
      }
      console.warn(`window ${id}'s check worker stopped (${why}); a new one is starting`);
      this.o.fault?.(`the check worker stopped (${why})`);
      this.startCheck(id, pair);
    };
    check.on('error', (e: unknown) => stopped(message(e)));
    check.on('exit', (code: unknown) => stopped(`exit code ${String(code)}`));
    this.post(pair, { type: 'checker', port: b }, [b]);
  }

  /** Notes a stop; true when it is one more than RESTARTS within RESTART_WINDOW_MS. */
  private tooMany(stops: number[]): boolean {
    const now = this.o.now ? this.o.now() : Date.now();
    stops.push(now);
    while (stops.length > 0 && now - stops[0]! > RESTART_WINDOW_MS) stops.shift();
    return stops.length > RESTARTS;
  }

  private fromDoc(id: TabId, pair: Pair, e: DocEvent): void {
    if (e === null || typeof e !== 'object') return;
    if (e.type === 'coreLost') {
      // The page hears of it by `lost`, and opens the design it shows in the worker started then.
      pair.coreFailed = true;
      console.warn(`window ${id}'s core failed: ${e.reason}`);
      this.o.coreLost?.(id, e);
      return;
    }
    if (KEPT.has(e.type)) {
      if (e.type === 'toolResult') {
        const w = pair.tools.get(e.id);
        pair.tools.delete(e.id);
        if (w) {
          if (e.ok) w.resolve(e.result);
          else w.reject(new Error(e.error));
        }
      } else if (e.type === 'snapshot') {
        const w = pair.snapshots.get(e.id);
        pair.snapshots.delete(e.id);
        if (e.failed !== undefined) w?.reject(new Error(e.failed));
        else w?.resolve({ bytes: e.bytes, seq: e.seq, ...(e.companionText === undefined ? {} : { companionText: e.companionText }), ...(e.companionLeftOut ? { companionLeftOut: e.companionLeftOut } : {}) });
      } else if (e.type === 'thumbnail') {
        const w = pair.thumbs.get(e.id);
        pair.thumbs.delete(e.id);
        if (e.ok) w?.resolve({ png: e.png, seq: e.seq, camera: e.camera, source: e.source });
        else w?.reject(new Error(e.error));
      } else if (e.type === 'shape') {
        const w = pair.shapes.get(e.id);
        pair.shapes.delete(e.id);
        w?.resolve(e.shape);
      } else if (e.type === 'saveTexts') {
        const w = pair.texts.get(e.id);
        pair.texts.delete(e.id);
        if (e.ok) w?.resolve(e.texts);
        else w?.reject(new Error(e.error));
      } else if (e.type === 'layerStates') {
        const w = pair.layers.get(e.id);
        pair.layers.delete(e.id);
        w?.resolve(e.layers);
      }
      return;
    }
    if (e.type === 'reply' && pair.opens.delete(e.id) && e.ok && pair.metaAfterOpen) {
      // The open's attach cleared the session's path; the path main sent before the restart is the design's still.
      pair.metaAfterOpen = false;
      if (pair.meta) this.post(pair, pair.meta);
    }
    this.o.toPage(id, e);
  }

  /** Refuses the pair's waiting calls with `why`: the worker stopped (and restarts), or its tab closed. */
  private failCalls(id: TabId, pair: Pair, why: string): void {
    const tools = [...pair.tools.values()];
    const snaps = [...pair.snapshots.values()];
    pair.tools.clear();
    pair.snapshots.clear();
    for (const w of tools) w.reject(new Error(why));
    for (const w of snaps) w.reject(new Error(why));
    const layers = [...pair.layers.values()];
    pair.layers.clear();
    for (const w of layers) w.reject(new Error(why));
    const texts = [...pair.texts.values()];
    pair.texts.clear();
    for (const w of texts) w.reject(new Error(this.pairs.has(id) ? TEXT.save.workerStopped : TEXT.save.tabClosed));
    const thumbs = [...pair.thumbs.values()];
    pair.thumbs.clear();
    for (const w of thumbs) w.reject(new Error(why));
    const shapes = [...pair.shapes.values()];
    pair.shapes.clear();
    for (const w of shapes) w.reject(new Error(why));
  }
}

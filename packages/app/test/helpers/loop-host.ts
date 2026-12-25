// SPDX-License-Identifier: MIT
// The page's WindowDoc over a DocServer and a CheckServer in this thread: what main and the two workers do, joined by
// ports that clone each message and deliver it a moment later. The server's checks are scheduled with setImmediate.
// `server.tool(name, args)` runs a tool call as main would; `checker.hold()` keeps the check answers back and
// `checker.release()` lets the oldest one go (with none held, it stops holding); `injectStep` posts a made-up step to
// the page; `loseWorker` says the document worker is gone and puts a fresh DocServer behind the next port.
// `versionOf(h)` is the version of the check result `h.checks` holds, recorded from the `checks` events the page gets.
import * as api from '@drydock-soh/core/api';
import { CLAUDE, type CompanionTexts } from '@drydock-soh/core-rs';
import type { ToolResult } from '@drydock-soh/tools';
import type { DocEvent, DocRequest, SaveWritten } from '../../src/shared/doc-protocol';
import { WindowDoc, type DocumentHost } from '../../src/renderer/worker-host';
import { TEXT } from '../../src/shared/text';
import { DocServer } from '../../src/worker/doc-server';
import { recordOf } from './redraw';

type ToolAnswer = Extract<DocEvent, { type: 'toolResult' }>;

export interface LoopServer {
  tool(name: string, args: Record<string, unknown>): Promise<ToolResult>;
  send(m: DocRequest): void;
  /** The worker's recovery snapshot, as main asks for it. */
  snapshot(done: (s: { bytes: Uint8Array | null; seq: number; companionText?: string | null; companionLeftOut?: never }) => void): void;
  /** The companion's texts of a save main is writing, as main asks for them (DocWorkers.saveText): refused when the worker is lost first. */
  saveText(written: SaveWritten): Promise<CompanionTexts>;
  /** What main hears when it asks how the disk has each paint layer. */
  layerStates(): Promise<unknown>;
  /** What main hears when it asks for the library thumbnail (the 'thumbnail' event), with the camera given or the page's. */
  thumbnail(camera?: Extract<DocRequest, { type: 'thumbnail' }>['camera']): Promise<Extract<DocEvent, { type: 'thumbnail' }>>;
  /** Each event the page was sent, as it crossed; kept from the last `sent.length = 0`. */
  readonly sent: DocEvent[];
  readonly raw: DocServer;
}

export interface LoopChecker {
  hold(): void;
  release(): void;
  /** The check worker's copy can't be checked until the next load: every check fails with the same message. */
  breakCopy(): void;
  /** The document worker is handed the check port again, as after a check-worker restart: it loads the design into it. */
  mend(): void;
  /** How many check jobs the check worker has been sent so far (a job a held answer waits on counts). */
  readonly checks: number;
}

export type LoopDoc = WindowDoc & {
  readonly server: LoopServer;
  readonly checker: LoopChecker;
  injectStep(o: { seq: number }): void;
  /** Posts an event to the page as if main or the worker sent it. */
  inject(e: DocEvent): void;
  loseWorker(reason: string): void;
  /** The page's requests wait until releasePage(), as if the worker were busy. */
  holdPage(): void;
  releasePage(): void;
};

/** The version each result the page was sent was checked at, by the result object the page holds. */
const versions = new WeakMap<object, number>();

/** The version of the result `h.checks` holds: 0 before the first. */
export function versionOf(h: DocumentHost): number {
  const r = h.checks.result;
  return r ? versions.get(r) ?? 0 : 0;
}

/** Lets queued messages, promises and setImmediate checks run. */
export const settle = async (): Promise<void> => {
  for (let i = 0; i < 20; i++) await new Promise<void>((r) => setImmediate(r));
};

/** One document worker and its check worker, behind one page port. */
function makeLoop() {
  let pageListener: ((m: unknown) => void) | null = null;
  const closeFns = new Set<(reason: string) => void>();
  let alive = true;
  const sent: DocEvent[] = [];
  const toPage = (m: unknown): void => {
    const copy = structuredClone(m) as { type?: string; mark?: string; version?: number; result?: object };
    if (copy.type === 'checks' && copy.result && typeof copy.version === 'number') versions.set(copy.result, copy.version);
    sent.push(copy as DocEvent);
    queueMicrotask(() => {
      if (alive) pageListener?.(copy);
    });
  };
  const texts = new Map<number, { done: (t: CompanionTexts) => void; failed: (e: Error) => void }>();
  const snaps = new Map<number, (s: never) => void>();

  // The check worker: a CheckServer whose answers arrive a moment later, or wait while held.
  let holding = false;
  const held: api.CheckAnswer[] = [];
  let checkListener: ((m: unknown) => void) | null = null;
  const deliver = (a: api.CheckAnswer): void => {
    const copy = structuredClone(a);
    queueMicrotask(() => checkListener?.(copy));
  };
  const cs = new api.CheckServer({ post: (a) => (holding ? held.push(a) : deliver(a)), now: () => 0 });
  let checksSent = 0;
  const checkPort: api.PortLike = {
    postMessage: (m) => {
      const j = structuredClone(m) as api.CheckJob;
      if (j.type === 'check') checksSent++;
      queueMicrotask(() => cs.handle(j));
    },
    listen: (fn) => {
      checkListener = fn;
      return () => {
        checkListener = null;
      };
    },
  };
  const checker: LoopChecker = {
    hold: () => {
      holding = true;
    },
    release: () => {
      const a = held.shift();
      if (a) deliver(a);
      else holding = false;
    },
    get checks() {
      return checksSent;
    },
    breakCopy: () => cs.handle({ type: 'load', bytes: new Uint8Array([1, 2, 3]) }),
    mend: () => raw.setChecker(checkPort),
  };

  // The document worker, and main's side of its tool calls.
  let nextTool = 0;
  const toolWaiters = new Map<number, (a: ToolAnswer) => void>();
  const raw = new DocServer({
    post: (e) => {
      if (e.type === 'toolResult') {
        const w = toolWaiters.get(e.id);
        toolWaiters.delete(e.id);
        w?.(structuredClone(e));
        return;
      }
      if (e.type === 'saveTexts') {
        const w = texts.get(e.id);
        texts.delete(e.id);
        if (e.ok) w?.done(structuredClone(e.texts));
        else w?.failed(new Error(e.error));
        return;
      }
      if (e.type === 'snapshot' || e.type === 'layerStates' || e.type === 'thumbnail') {
        snaps.get(e.id)?.(structuredClone(e) as never);
        snaps.delete(e.id);
        return;
      }
      toPage(e);
    },
    schedule: (fn) => void setImmediate(fn),
    now: () => 0,
    log: () => undefined,
    sharedViews: (where) => {
      throw new Error(`an event holds views into larger buffers: ${where.join('; ')}`);
    },
  });
  raw.setChecker(checkPort);
  const server: LoopServer = {
    raw,
    send: (m) => raw.handle(structuredClone(m)),
    sent,
    saveText: (written) => new Promise((done, failed) => {
      if (!alive) return failed(new Error(TEXT.save.workerStopped));
      const id = ++nextTool;
      texts.set(id, { done, failed });
      const m = structuredClone({ type: 'saveText', id, written } as const);
      queueMicrotask(() => {
        if (alive) raw.handle(m);
      });
    }),
    layerStates: () => new Promise((done) => {
      const id = ++nextTool;
      snaps.set(id, ((e: { layers: unknown }) => done(e.layers)) as never);
      raw.handle({ type: 'layerStates', id });
    }),
    thumbnail: (camera) => new Promise((done) => {
      const id = ++nextTool;
      snaps.set(id, done as never);
      raw.handle(structuredClone({ type: 'thumbnail', id, ...(camera ? { camera } : {}) }));
    }),
    snapshot: (done) => {
      const id = ++nextTool;
      snaps.set(id, done as never);
      setImmediate(() => raw.handle({ type: 'snapshot', id }));
    },
    tool: (name, args) => {
      const id = ++nextTool;
      const p = new Promise<ToolAnswer>((r) => toolWaiters.set(id, r));
      raw.handle({ type: 'tool', id, name, args: structuredClone(args) });
      return p.then((a) => {
        if (!a.ok) throw new Error(a.error);
        return a.result;
      });
    },
  };

  let pageHeld: DocRequest[] | null = null;
  const port: api.PortLike = {
    postMessage: (m) => {
      const copy = structuredClone(m) as DocRequest;
      if (pageHeld) {
        pageHeld.push(copy);
        return;
      }
      queueMicrotask(() => {
        if (alive) raw.handle(copy);
      });
    },
    listen: (fn) => {
      pageListener = fn;
      return () => {
        pageListener = null;
      };
    },
    onClose: (fn) => {
      closeFns.add(fn);
      return () => void closeFns.delete(fn);
    },
  };
  const lose = (reason: string): void => {
    alive = false;
    for (const w of texts.values()) w.failed(new Error(TEXT.save.workerStopped));
    texts.clear();
    for (const fn of [...closeFns]) fn(reason);
  };
  const inject = (e: DocEvent): void => toPage(e);
  const holdPage = (): void => {
    pageHeld = [];
  };
  const releasePage = (): void => {
    const held = pageHeld ?? [];
    pageHeld = null;
    for (const m of held) queueMicrotask(() => alive && raw.handle(m));
  };
  return { port, server, checker, lose, inject, holdPage, releasePage };
}

export function loopDoc(): LoopDoc {
  let loop: ReturnType<typeof makeLoop> | null = null;
  const doc = new WindowDoc(() => {
    loop = makeLoop();
    return loop.port;
  });
  const now = (): ReturnType<typeof makeLoop> => loop!;
  const blank = api.newDesign('spacecraft', 'Blank');
  return Object.defineProperties(doc, {
    server: { get: () => now().server },
    checker: { get: () => now().checker },
    injectStep: {
      value: (o: { seq: number }) =>
        now().inject({
          type: 'stepped', by: 'claude', seq: o.seq, version: 0, stepVersion: 0, mark: 'made-up', undoLabel: null, redoLabel: null,
          record: { ...recordOf(blank, blank), who: CLAUDE }, data: { patch: null, sections: [], pixels: [], images: {} },
        }),
    },
    inject: { value: (e: DocEvent) => now().inject(e) },
    loseWorker: { value: (reason: string) => now().lose(reason) },
    holdPage: { value: () => now().holdPage() },
    releasePage: { value: () => now().releasePage() },
  }) as LoopDoc;
}

export async function loopHost(bytes: Uint8Array): Promise<DocumentHost> {
  return (await loopDoc().open(bytes, null)).host;
}

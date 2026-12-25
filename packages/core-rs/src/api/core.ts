// SPDX-License-Identifier: MIT
// The one instance of the module a thread has, and every way into it; `op`'s table of types is ops.ts.
//
// - A page calls `ready()` and waits for it before it calls anything of the api (compiling there can't be synchronous).
//   A worker, Node and a test need not: the first call loads the module.
// - A trap ends the instance and everything in it. The call that met it throws CoreLost, as does every call after, and
//   `onLost` hears it once. The host then ends its worker (or calls `restart`), says so in words, and opens the design
//   again from the page's copy, with an empty history (SWITCH.md, "A crash").
import { loadCore, loadCoreSync, sha256Of, type CoreInstance } from '../loader';
import { HANDLE, bare, readHandlesAs, type Handle, type Handled, type WireItem, type WireValue } from '../wire';
import { companionOf, forgetCompanions } from './companion';
import { designOf, forgetDesigns, handPartsOn } from './design';
import type { Answer, Keep, Ops } from './ops';
import type { Design } from './types/api';
import { emptyHandle } from './plain';

/** The module failed in the middle of a call, and what it held is gone. `last` is what was asked of it, newest last. */
export class CoreLost extends Error {
  constructor(message: string, readonly last: readonly Asked[], options?: ErrorOptions) {
    super(message, options);
    this.name = 'CoreLost';
  }
}

/** One thing asked of a document. */
export interface Asked {
  readonly op: string;
  readonly ask: unknown;
}

let instance: CoreInstance | null = null;
let loading: Promise<void> | null = null;
let lost: CoreLost | null = null;
const listeners = new Set<(e: CoreLost) => void>();

/** Loads the module without holding the thread. Again: nothing. */
export function ready(): Promise<void> {
  if (instance || lost) return Promise.resolve();
  return (loading ??= loadCore().then((c) => void (instance ??= c)).finally(() => (loading = null)));
}

/** The instance. Loads it on the spot where it isn't yet, which a page's main thread refuses: see `ready`. */
export function core(): CoreInstance {
  if (lost) throw lost;
  return (instance ??= loadCoreSync());
}

/** Whether a call can be made at once. */
export const isReady = (): boolean => instance !== null && lost === null;

/** Calls `f` when the instance is lost; gives the call that stops it. */
export function onLost(f: (e: CoreLost) => void): () => void {
  listeners.add(f);
  return () => void listeners.delete(f);
}

/**
 * A new instance in the lost one's place, loaded with the next call (on a page: call `ready` again). Every design, companion
 * and document made before is dead: a read of one that needs the module throws, and so does a call that is given one. What was
 * read of it before can still be read.
 */
export function restart(): void {
  instance = null;
  lost = null;
  askedOf.clear();
  queue.length = 0;
  owed.length = 0;
  emptyHandle.now = null;
  generation++;
  forgetDesigns();
  forgetCompanions();
}

/** Which instance this is, counted from 0: a handle's object belongs to the one it was made in. */
let generation = 0;
export const instanceNow = (): number => generation;

// ------------------------------------------------------------------ the list of what was asked

/**
 * What was asked of one document, from the `doc.open` it began with, so that a crash can be made to happen again. It lives
 * outside the module, so it is there after one. An ask is written down before its call: the one that crashed is the last.
 */
interface AskedOf {
  readonly list: Asked[];
  /** The files and pictures in the list that are kept whole, oldest first. */
  readonly whole: Kept[];
  /** Their bytes together. */
  held: number;
  /** The rest of the list's bytes, roughly. */
  plain: number;
}
/** A file or a picture in an ask. One let go of later stays as its length and hash. */
export interface Kept {
  readonly length: number;
  readonly sha256: string;
  bytes?: Uint8Array;
}
/** The most asks kept of a document: past it those after the `doc.open` go, oldest first. */
const MOST_ASKED = 2000;
/** The most bytes of files and pictures kept of a document, past which the oldest are let go; and the most of all else, past which the oldest asks go. */
const MOST_BYTES = 32 * 1024 * 1024;
/** One no longer than this is simply in its ask: a column of numbers, not a file. */
const SMALL = 65536;
const noneAsked = (): AskedOf => ({ list: [], whole: [], held: 0, plain: 0 });
/** By the document's number, for as long as it is kept. */
const askedOf = new Map<number, AskedOf>();
/** The list of the document that was asked something last. */
let current: AskedOf = noneAsked();
/** The ops that change a document, which the lists are of. */
const KEPT = /^(doc\.(open|edit|amend|settle|undo|redo|takeBack|inPlace|cursor|tidy)|save\.(begin|done|loadLayers|takeOutside))$/;

/** An ask as it is kept: plain, so that it holds no handle, which would be dead after a crash and keep a design alive before. */
function noted(v: unknown, of: AskedOf, whole: boolean): unknown {
  if (v === null || typeof v !== 'object') return v;
  const h = stands.get(v)?.h;
  if (h) return whole ? contentOf(v, h) : { ...h };
  if (ArrayBuffer.isView(v)) return v.byteLength > SMALL ? keepWhole(v, of) : v;
  if (Array.isArray(v)) return v.map((x) => noted(x, of, whole));
  return Object.getPrototypeOf(v) === Object.prototype ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, noted(x, of, whole)])) : v;
}
/** `bytes` as an ask keeps them, the oldest let go to make room. Those longer than all there is room for are never held. */
function keepWhole(v: ArrayBufferView, of: AskedOf): Kept {
  const bytes = new Uint8Array(v.buffer, v.byteOffset, v.byteLength);
  // An imported file goes in again with each value its panel tries.
  let sha256 = hashes.get(v);
  if (sha256 === undefined) hashes.set(v, (sha256 = sha256Of(bytes)));
  const k: Kept = { length: bytes.length, sha256 };
  if (bytes.length > MOST_BYTES) return k;
  k.bytes = bytes;
  of.whole.push(k);
  of.held += bytes.length;
  while (of.held > MOST_BYTES) letGoOf(of.whole[0]!, of);
  return k;
}
const hashes = new WeakMap<ArrayBufferView, string>();
function letGoOf(k: Kept, of: AskedOf): void {
  const at = of.whole.indexOf(k);
  if (at < 0) return;
  of.whole.splice(at, 1);
  of.held -= k.length;
  delete k.bytes;
}
/** Those `ask` keeps, let go of with it. */
function forgetIn(ask: unknown, of: AskedOf): void {
  if (ask === null || typeof ask !== 'object' || ArrayBuffer.isView(ask)) return;
  if (of.whole.includes(ask as Kept)) letGoOf(ask as Kept, of);
  else for (const x of Object.values(ask)) forgetIn(x, of);
}
/** Roughly the bytes an ask takes, but for the files and pictures kept whole, which are counted by themselves. */
function roughBytes(v: unknown): number {
  if (typeof v === 'string') return 16 + 2 * v.length;
  if (v === null || typeof v !== 'object') return 8;
  if (ArrayBuffer.isView(v)) return 64 + v.byteLength;
  if ('sha256' in v) return 64;
  let n = 32;
  for (const x of Object.values(v)) n += 8 + roughBytes(x);
  return n;
}
const sizes = new WeakMap<Asked, number>();
/** Takes an ask off the list. */
function dropAsk(at: number, of: AskedOf): void {
  const [gone] = of.list.splice(at, 1);
  if (!gone) return;
  of.plain -= sizes.get(gone) ?? 0;
  forgetIn(gone.ask, of);
}
/** What a design or a companion in an ask holds, for the same place in another instance: made once for each. */
const contents = new WeakMap<object, unknown>();
function contentOf(v: object, h: Handle): unknown {
  let c = contents.get(v);
  if (!c) {
    c = h.kind === 'design' ? { design: op('inside.bytes', { design: v as Design, version: 2 }) } : h.kind === 'companion' ? { companion: ask('writeCompanion', [v, { unsaved: true, recovery: true }]) } : { ...h };
    contents.set(v, c);
  }
  return c;
}

/** Whether an answer says that its ask did something, and whether it held handles that need their content kept (rust: Keep). */
function kept(name: string, answer: unknown): { readonly ask: boolean; readonly whole: boolean } {
  if (answer === null) return { ask: false, whole: false };
  const a = answer as { keep?: Keep; answer?: Answer | null; inPlace?: Answer | null; moved?: boolean; dropped?: number };
  if (name === 'doc.cursor') return { ask: a.moved === true, whole: false };
  if (name === 'doc.tidy') return { ask: a.dropped! > 0, whole: false };
  const said = [a.keep, a.answer?.keep, a.inPlace?.keep].filter((k) => k !== undefined);
  // A save's own answer is kept whatever it says of the document: its end needs its beginning.
  return { ask: name.startsWith('save.') || said.some((k) => k.ask), whole: said.some((k) => k.whole.length > 0) };
}

/**
 * What was asked of `doc` since it was opened, oldest first; of the document asked last when it is left out. A document that
 * was opened on a design, and not on a file, has only that design's numbers in its first ask.
 */
export function askedSoFar(doc?: Handled): readonly Asked[] {
  const n = doc && stands.get(doc)?.h.n;
  return (n === undefined ? current : askedOf.get(n))?.list ?? [];
}

// ------------------------------------------------------------------ calls

/** What reading a result has left to do once the call is over: the module can't be called while its answer is read. */
const owed: (() => void)[] = [];
export const afterCall = (f: () => void): void => void owed.push(f);

/** What an error out of a call is thrown as; a trap ends the instance. */
function thrown(c: CoreInstance, err: unknown): unknown {
  if (lost) return lost;
  if (!c.failed()) return err;
  lost = new CoreLost(err instanceof Error ? err.message : String(err), [...current.list], { cause: err });
  for (const l of [...listeners]) {
    try {
      l(lost);
    } catch (e) {
      // One listener's fault must not keep the loss from the others.
      queueMicrotask(() => {
        throw e;
      });
    }
  }
  return lost;
}

function guarded<T>(f: () => T): T {
  const c = core();
  try {
    // Asked before anything else, so that a companion in an answer is known for the empty one. The handle is read as a bare one.
    if (!emptyHandle.now) {
      emptyHandle.now = { kind: 'companion', n: 0, rev: 0 };
      emptyHandle.now = (c.call('read.empty', null) as unknown as Handled)[HANDLE];
    }
    const out = f();
    for (const todo of owed.splice(0)) todo();
    return out;
  } catch (err) {
    if (emptyHandle.now?.n === 0) emptyHandle.now = null;
    owed.length = 0;
    throw thrown(c, err);
  } finally {
    dropQueued();
  }
}

const run = <K extends keyof Ops>(name: K, asks: Ops[K]['ask']): Ops[K]['answer'] => guarded(() => core().call(name, asks as WireValue)) as Ops[K]['answer'];

/** Runs an op of the table: what it asks and answers is in ops.ts. */
export function op<K extends keyof Ops>(name: K, asks: Ops[K]['ask']): Ops[K]['answer'] {
  if (!KEPT.test(name)) return run(name, asks);
  const opens = name === 'doc.open';
  const n = opens ? undefined : stands.get((asks as { doc: object }).doc)?.h.n;
  const of = (n === undefined ? undefined : askedOf.get(n)) ?? noneAsked();
  current = of;
  const entry = { op: name as string, ask: noted(asks, of, false) };
  of.list.push(entry);
  const forget = (): void => dropAsk(of.list.lastIndexOf(entry), of);
  let answer: Ops[K]['answer'];
  try {
    answer = run(name, asks);
  } catch (err) {
    if (!lost) forget();
    throw err;
  }
  if (opens) {
    askedOf.set(stands.get((answer as Ops['doc.open']['answer']).doc)!.h.n, of);
    return answer;
  }
  const k = kept(name, answer);
  if (!k.ask) {
    forget();
    return answer;
  }
  if (k.whole) {
    forgetIn(entry.ask, of);
    entry.ask = noted(asks, of, true);
  }
  const bytes = roughBytes(entry.ask);
  sizes.set(entry, bytes);
  of.plain += bytes;
  while (of.list.length > MOST_ASKED || (of.plain > MOST_BYTES && of.list.length > 2)) dropAsk(1, of);
  return answer;
}

/** Gives this copy of the core a font file of the user's, by the SHA-256 of its bytes. Refused when the bytes have another hash or are no font. */
export function giveOwnFont({ sha256, bytes }: { readonly sha256: string; readonly bytes: Uint8Array }): void {
  guarded(() => core().call('files.ownFont', { sha256, bytes }));
}

/** Runs a function of the api by its name (rust/src/api/ops/call.rs). */
export function ask(fn: string, args: readonly unknown[]): any {
  return (guarded(() => core().call('api.call', { fn, args: args as readonly WireItem[] })) as readonly unknown[])[0];
}

// ------------------------------------------------------------------ handles

// An object stands for a handle by its HANDLE property, a getter: it refuses once the object was let go or its instance is
// gone, so that no call is ever made with a number that means something else by now.

interface Stand {
  readonly h: Handle;
  /** The instance it is of (`generation`). */
  readonly of: number;
}
const stands = new WeakMap<object, Stand>();
const dropped = new WeakSet<object>();
const NAMES = { design: 'design', companion: 'companion', state: 'trial', doc: 'document' } as const;

function standing(this: object): Handle | undefined {
  const s = stands.get(this);
  if (!s) return undefined;
  if (s.of !== generation) throw new CoreLost(`this ${NAMES[s.h.kind]} went with the core when that failed; a new core was started since, so it has to be opened again`, []);
  if (dropped.has(this)) throw new Error(`core-rs: this ${NAMES[s.h.kind]} was let go (drop), and is used again`);
  return s.h;
}
const STANDS = { get: standing, configurable: true } as const;

/** Makes `v` stand for handle `h`, in the net. Every maker of an object for a handle calls it once. */
export function stand<T extends object>(v: T, h: Handle): T {
  const s = { h, of: generation };
  stands.set(v, s);
  net.register(v, s, v);
  return Object.defineProperty(v, HANDLE, STANDS);
}
/** `to` in place of `from`, an object nobody else was given. */
export function standInstead(from: Handled & object, to: object): void {
  const h = from[HANDLE];
  net.unregister(from);
  stands.delete(from);
  stand(to, h);
}

/** Whether `v` stands for a design (companion, ...) of this instance that wasn't let go. It never throws. */
export const isLive = (v: object): boolean => stands.get(v)?.of === generation && !dropped.has(v);

/** Handles to let go of once no call is running. */
const queue: Handle[] = [];

function dropQueued(): void {
  if (!queue.length || !instance || lost) return;
  const c = instance;
  try {
    c.call('handles.drop', { handles: queue.splice(0).map(bare) } as unknown as WireValue);
  } catch (err) {
    // One that was closed already is no harm: the others went all the same. A trap here is met by the next call.
    if (c.failed()) thrown(c, err);
  }
}

/** Lets a handle go after the call that is running, or with the next one: a result being read must not be interrupted. */
export function dropLater(h: Handle, of = generation): void {
  if (of === generation) queue.push(h);
}

/**
 * Lets go of what an object stands for (a design, companion, trial or document): for whoever made it, when it is done with
 * it. The object is dead after; what was read of it before can still be read. A plain value, and one let go already, does
 * nothing.
 */
export function drop(v: object): void {
  const s = stands.get(v);
  if (!s || dropped.has(v)) return;
  if (s.of === generation && s.h.kind === 'design') handPartsOn(v as never);
  dropped.add(v);
  net.unregister(v);
  letGo(s);
  if (isReady()) dropQueued();
}

/** The net under forgotten handles: the engine tells of an object nobody holds, some time later. Not to be relied on. */
const net = new FinalizationRegistry<Stand>(letGo);
function letGo({ h, of }: Stand): void {
  if (of !== generation) return;
  if (h.kind === 'doc') askedOf.delete(h.n);
  dropLater(h);
}

/** Tells `f` when nobody holds `v` anymore, some time later. `f` must not hold it. */
export function whenGone(v: object, f: () => void): void {
  gone.register(v, f);
}
const gone = new FinalizationRegistry<() => void>((f) => f());

/**
 * What a handle in a result is read as: a design's or a companion's object, and for a trial or a document one with nothing
 * to read.
 */
readHandlesAs((h) => {
  if (emptyHandle.now?.n === 0) return bare(h);
  return (h.kind === 'design' ? designOf(h) : h.kind === 'companion' ? companionOf(h) : stand({}, h)) as unknown as Handled;
});

/** How many designs, states, documents and companions the module keeps: for the log. */
export const handleCount = (): readonly number[] => op('handles.count', null);

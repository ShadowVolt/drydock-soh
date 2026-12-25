// SPDX-License-Identifier: MIT
// The document worker thread: a DocServer on the port to main. Main transfers the check worker's port in a
// { type: 'checker', port } message (again after it starts a new check worker); everything else is a DocRequest.
// What the core does in one long call runs in one more thread of this same file, started for it and ended after it: the
// finalize pass (finalize-run.ts), the seams of a very large part (seams-run.ts), a fitted walked space (fit-run.ts), a turret's
// map of blocked shots (sweep-run.ts), and a large picture drawn from steps (draw-run.ts).
import { Worker, parentPort, workerData, type MessagePort } from 'node:worker_threads';
import { CoreLost, coreModule, onLost, useCoreSync } from '@drydock-soh/core-rs';
import { nodePort } from '@drydock-soh/tools';
import type { DocRequest } from '../shared/doc-protocol';
import { DocServer } from './doc-server';
import { finalizeApart, type Apart, type FinalizeAsk, type FinalizeSaid } from './finalize-run';
import { drawApart, type DrawAnswer, type DrawAsk } from './draw-run';
import { fitApart, type FitRunAsk, type FitSaid } from './fit-run';
import { seamsApart, type SeamsAnswer, type SeamsAsk } from './seams-run';
import { sweepApart, type SweepRunAsk, type SweepSaid } from './sweep-run';

/** What a thread of its own is given: the one thing it does, and the core compiled here. */
type ApartData = ({ readonly finalize: FinalizeAsk } | { readonly seams: SeamsAsk } | { readonly fit: FitRunAsk } | { readonly draw: DrawAsk } | { readonly sweep: SweepRunAsk }) & { readonly core: WebAssembly.Module };

const log = (m: string): void => void process.stderr.write(m + '\n');
const HANDLES_EVERY_MS = 60_000;

/** Starts a thread of this file for `work`. `hear` gets what it posts until it says `last`, or `failed` why it ended before that. */
function startApart<T>(work: { finalize: FinalizeAsk } | { seams: SeamsAsk } | { fit: FitRunAsk } | { draw: DrawAsk } | { sweep: SweepRunAsk }, hear: (said: T) => void, last: (said: T) => boolean, failed: (why: string) => T): Apart {
  const worker = new Worker(new URL(import.meta.url), { workerData: { ...work, core: coreModule() } satisfies ApartData });
  let over = false;
  const end = (): void => {
    over = true;
    void worker.terminate();
  };
  const said = (s: T): void => {
    if (over) return;
    if (last(s)) end();
    hear(s);
  };
  worker.on('message', said);
  worker.on('error', (e: unknown) => said(failed(e instanceof Error ? e.message : String(e))));
  worker.on('exit', () => said(failed('its thread stopped')));
  return { end };
}

const finalize = (ask: FinalizeAsk, hear: (s: FinalizeSaid) => void): Apart =>
  startApart<FinalizeSaid>({ finalize: ask }, hear, (s) => s.type === 'end', (why) => ({ type: 'end', answer: { ok: false, refused: `the final copy couldn't be worked out: ${why}` } }));
const seams = (ask: SeamsAsk, done: (a: SeamsAnswer) => void): Apart =>
  startApart<SeamsAnswer>({ seams: ask }, done, () => true, (why) => ({ ok: false, refused: `the seams couldn't be found: ${why}` }));
const fit = (ask: FitRunAsk, hear: (s: FitSaid) => void): Apart =>
  startApart<FitSaid>({ fit: ask }, hear, (s) => s.type === 'end', (why) => ({ type: 'end', answer: { ok: false, refused: `the walkable space couldn't be fitted: ${why}` } }));
const draw = (ask: DrawAsk, done: (a: DrawAnswer) => void): Apart =>
  startApart<DrawAnswer>({ draw: ask }, done, () => true, (why) => ({ ok: false, refused: `the picture couldn't be drawn: ${why}` }));
const sweep = (ask: SweepRunAsk, hear: (s: SweepSaid) => void): Apart =>
  startApart<SweepSaid>({ sweep: ask }, hear, (s) => s.type === 'end', (why) => ({ type: 'end', answer: { ok: false, refused: `the map couldn't be worked out: ${why}` } }));

function serve(): void {
  // Work put off that finds the core gone: that was told by coreLost, and this thread is about to end.
  const guarded = (fn: () => void) => (): void => {
    try {
      fn();
    } catch (e) {
      if (!(e instanceof CoreLost)) throw e;
    }
  };
  const server = new DocServer({
    post: (e, transfer) => parentPort!.postMessage(e, transfer),
    schedule: (fn) => void setImmediate(guarded(fn)),
    // After the messages that wait, and after a check that is due.
    idle: (fn) => void setTimeout(guarded(fn), 0),
    now: () => performance.now(),
    log,
    finalize,
    seams,
    fit,
    draw,
    sweep,
    // A development check: DRYDOCK_CHECK_BUFFERS=1 logs any event that holds views into larger buffers.
    ...(process.env['DRYDOCK_CHECK_BUFFERS'] === '1'
      ? { sharedViews: (where: string[]) => log(`an event holds views into larger buffers: ${where.join('; ')}`) }
      : {}),
  });
  onLost((e) => {
    server.coreLost(e);
    // The design went with the core: main starts another worker, and the page opens the design it shows there.
    setImmediate(() => process.exit(1));
  });
  setInterval(guarded(() => server.logHandles()), HANDLES_EVERY_MS).unref();
  parentPort!.on('message', (m: DocRequest | { type: 'checker'; port: MessagePort }) => {
    if (m !== null && typeof m === 'object' && m.type === 'checker') guarded(() => server.setChecker(nodePort(m.port)))();
    else server.handle(m);
  });
}

const data = workerData as ApartData | null | undefined;
if (data && typeof data === 'object' && 'core' in data) {
  useCoreSync(data.core);
  if ('finalize' in data) finalizeApart(data.finalize, (s) => parentPort!.postMessage(s), log);
  else if ('fit' in data) fitApart(data.fit, (s) => parentPort!.postMessage(s));
  else if ('draw' in data) parentPort!.postMessage(drawApart(data.draw));
  else if ('sweep' in data) sweepApart(data.sweep, (s) => parentPort!.postMessage(s));
  else parentPort!.postMessage(seamsApart(data.seams));
} else serve();

// SPDX-License-Identifier: MIT
// Main's side of each window's two workers, over fake workers that record what they got and exit when told.
import { tmpdir } from 'node:os';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DocWorkers, unpackedPath, type WorkerLike } from '../src/main/doc-workers';
import { asTab } from '../src/main/tabs';
import type { DocEvent } from '../src/shared/doc-protocol';
import { TEXT } from '../src/shared/text';

/** The one tab these cases use. */
const T1 = asTab(1);

class FakeWorker implements WorkerLike {
  got: { type: string; [k: string]: unknown }[] = [];
  transfers: (readonly unknown[] | undefined)[] = [];
  terminated = false;
  private fns = new Map<string, ((a: unknown) => void)[]>();
  constructor(readonly port: unknown = null) {}
  postMessage(m: unknown, transfer?: readonly unknown[]): void {
    this.got.push(m as { type: string });
    this.transfers.push(transfer);
  }
  on(ev: 'message' | 'error' | 'exit', fn: (a: any) => void): void {
    this.fns.set(ev, [...(this.fns.get(ev) ?? []), fn]);
  }
  async terminate(): Promise<number> {
    this.terminated = true;
    return 0;
  }
  emit(ev: 'message' | 'error' | 'exit', a: unknown): void {
    for (const fn of this.fns.get(ev) ?? []) fn(a);
  }
}

const root = tmpdir();
let spawned: { doc: FakeWorker[]; check: FakeWorker[] };
let lostCalls: [number, string][];
let toPageGot: DocEvent[];
let w: DocWorkers;
let channels = 0;
let clock = 0;
beforeEach(() => {
  clock = 0;
  spawned = { doc: [], check: [] };
  lostCalls = [];
  toPageGot = [];
  channels = 0;
  w = new DocWorkers({
    spawnDoc: () => {
      const f = new FakeWorker();
      spawned.doc.push(f);
      return f;
    },
    spawnCheck: (port) => {
      const f = new FakeWorker(port);
      spawned.check.push(f);
      return f;
    },
    channel: () => {
      channels++;
      return { a: `a${channels}`, b: `b${channels}` };
    },
    toPage: (_id, e) => toPageGot.push(e),
    lost: (id, reason) => lostCalls.push([id, reason]),
    now: () => clock,
  });
});

describe('DocWorkers', () => {
  it('the packaged app starts its workers from app.asar.unpacked', () => {
    expect(unpackedPath('C:\\Apps\\Drydock\\resources\\app.asar\\dist\\main\\doc-worker.mjs')).toBe('C:\\Apps\\Drydock\\resources\\app.asar.unpacked\\dist\\main\\doc-worker.mjs');
    expect(unpackedPath('/opt/Drydock/resources/app.asar/dist/main/check-worker.mjs')).toBe('/opt/Drydock/resources/app.asar.unpacked/dist/main/check-worker.mjs');
    expect(unpackedPath('/src/drydock/packages/app/dist/main/doc-worker.mjs')).toBe('/src/drydock/packages/app/dist/main/doc-worker.mjs');
    expect(unpackedPath('/x/app.asar.unpacked/dist/main/doc-worker.mjs')).toBe('/x/app.asar.unpacked/dist/main/doc-worker.mjs');
  });

  it('add starts both workers, joined by one channel', () => {
    w.add(T1);
    expect(spawned.check[0]!.port).toBe('a1');
    expect(spawned.doc[0]!.got).toEqual([{ type: 'checker', port: 'b1' }]);
    expect(spawned.doc[0]!.transfers).toEqual([['b1']]);
  });

  it('main passes only page requests from the page', () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    w.add(T1); w.fromPage(T1, { type: 'tool', id: 1, name: 'undo', args: {} }); w.fromPage(T1, { type: 'files', root: '/', allow: [], hint: '' });
    expect(spawned.doc[0]!.got.filter((m) => m.type !== 'checker')).toEqual([]);
    w.fromPage(T1, { id: 1, type: 'undo' }); expect(spawned.doc[0]!.got.filter((m) => m.type !== 'checker').length).toBe(1);
    w.fromPage(T1, null); w.fromPage(T1, 'open');
    expect(warn).toHaveBeenCalledTimes(1); warn.mockRestore();
  });

  it('a document worker that dies answers the calls in flight and is replaced', async () => {
    w.add(T1); w.send(T1, { type: 'files', root, allow: [], hint: 'H' }); w.send(T1, { type: 'meta', path: 'a.SoH' });
    const p = w.tool(T1, 'get_part', { id: 1 }); const snap = w.snapshot(T1); spawned.doc[0]!.emit('exit', 1);
    await expect(p).rejects.toThrow(TEXT.claude.workerStopped); await expect(snap).rejects.toThrow(TEXT.claude.workerStopped);
    expect(lostCalls).toEqual([[1, expect.any(String)]]);
    expect(spawned.doc.length).toBe(2); expect(spawned.doc[1]!.got.map((m) => m.type)).toEqual(expect.arrayContaining(['checker', 'files', 'meta']));
    expect(spawned.doc[1]!.got.find((m) => m.type === 'meta')).toEqual({ type: 'meta', path: 'a.SoH' });
    expect(spawned.check.length).toBe(2); expect(spawned.check[0]!.terminated).toBe(true);
  });

  it('a crash is told once, with its message', () => {
    w.add(T1); spawned.doc[0]!.emit('error', new Error('out of memory')); spawned.doc[0]!.emit('exit', 1);
    expect(lostCalls).toEqual([[1, 'the document worker crashed: out of memory']]); expect(spawned.doc.length).toBe(2);
  });

  it('the first open after a restart gets the path again', () => {
    w.add(T1); w.send(T1, { type: 'meta', path: 'a.SoH' }); spawned.doc[0]!.emit('exit', 1);
    const d = spawned.doc[1]!; const metas = (): number => d.got.filter((m) => m.type === 'meta').length;
    expect(metas()).toBe(1);
    w.fromPage(T1, { id: 7, type: 'open', bytes: new Uint8Array([1]) });
    d.emit('message', { type: 'reply', id: 7, ok: true, version: 1, change: null });
    expect(metas()).toBe(2); expect(d.got.at(-1)).toEqual({ type: 'meta', path: 'a.SoH' });
    w.fromPage(T1, { id: 8, type: 'open', bytes: new Uint8Array([1]) });
    d.emit('message', { type: 'reply', id: 8, ok: true, version: 2, change: null });
    expect(metas()).toBe(2);
  });

  it('a document worker that keeps stopping is started three times, then the page is told in plain words', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    w.add(T1);
    for (let i = 0; i < 3; i++) { clock += 1000; spawned.doc.at(-1)!.emit('error', new Error('no such file')); }
    expect(spawned.doc.length).toBe(4); expect(lostCalls).toHaveLength(3);
    clock += 1000; spawned.doc.at(-1)!.emit('error', new Error('no such file'));
    expect(spawned.doc.length).toBe(4); expect(spawned.check.length).toBe(4);
    expect(lostCalls.at(-1)).toEqual([1, TEXT.document.workerKeepsStopping]);
    // The page's requests are refused with the same words, and main's calls at once; nothing is started again.
    w.fromPage(T1, { id: 3, type: 'undo' }); w.fromPage(T1, { type: 'busy', on: true });
    expect(toPageGot.at(-1)).toEqual({ type: 'reply', id: 3, ok: false, error: TEXT.document.workerKeepsStopping });
    expect(toPageGot).toHaveLength(1);
    // A pick (edit mode's loops) is answered stale, never as a reply: its id is not one of the page's host requests.
    w.fromPage(T1, { id: 3, type: 'pick', mark: 'm', part: 1, ask: { kind: 'similar', seeds: [0], by: 'paint' } });
    expect(toPageGot.at(-1)).toEqual({ type: 'picked', id: 3, answer: { ok: false, stale: true } });
    // So is a preview: its answer is `previewed`, so its promise settles and its id is never taken for an edit's.
    w.fromPage(T1, { id: 3, type: 'preview', mark: 'm', edits: [] });
    expect(toPageGot.at(-1)).toEqual({ type: 'previewed', id: 3, answer: { ok: false, stale: true } });
    // And a wire request: `wired`, stale.
    w.fromPage(T1, { id: 3, type: 'wire', mark: 'm', part: 1 });
    expect(toPageGot.at(-1)).toEqual({ type: 'wired', id: 3, answer: { ok: false, stale: true } });
    // And a library texture: `libraryTextured`, stale, so the view asks again with the next design.
    w.fromPage(T1, { id: 3, type: 'libraryTexture', texId: 57, maxSize: 4096 });
    expect(toPageGot.at(-1)).toEqual({ type: 'libraryTextured', id: 3, answer: { ok: false, reason: 'stale' } });
    // And a part's own picture: `ownTextured`, stale.
    w.fromPage(T1, { id: 3, type: 'ownTexture', mark: 'm', part: 1, iconParts: 'drydock' });
    expect(toPageGot.at(-1)).toEqual({ type: 'ownTextured', id: 3, answer: { ok: false, reason: 'stale' } });
    await expect(w.tool(T1, 'get_part', { id: 1 })).rejects.toThrow(TEXT.claude.workerStopped);
    await expect(w.snapshot(T1)).rejects.toThrow(TEXT.claude.workerStopped);
    spawned.doc.at(-1)!.emit('exit', 1); expect(spawned.doc.length).toBe(4);
    warn.mockRestore();
  });

  it('closing the window after the worker gave up removes it cleanly', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    w.add(T1);
    for (let i = 0; i < 4; i++) { clock += 1000; spawned.doc.at(-1)!.emit('error', new Error('no such file')); }
    expect(() => w.remove(T1)).not.toThrow();
    expect(spawned.doc.at(-1)!.terminated).toBe(true);
    // The tab is gone: its calls are refused with the tab-closed words, as for any tab main doesn't have, and add starts it afresh.
    await expect(w.tool(T1, 'get_part', { id: 1 })).rejects.toThrow(TEXT.claude.windowClosed);
    await expect(w.snapshot(T1)).rejects.toThrow(TEXT.claude.windowClosed);
    w.add(T1); expect(spawned.doc.length).toBe(5);
    warn.mockRestore();
  });

  it('stops spread out in time are each restarted', () => {
    w.add(T1);
    for (let i = 0; i < 6; i++) { clock += 120_000; spawned.doc.at(-1)!.emit('exit', 1); }
    expect(spawned.doc.length).toBe(7); expect(lostCalls.every(([, r]) => r === 'the document worker stopped')).toBe(true);
  });

  it('a check worker that keeps stopping is started three times, then left stopped', () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    w.add(T1);
    for (let i = 0; i < 4; i++) { clock += 1000; spawned.check.at(-1)!.emit('exit', 1); }
    expect(spawned.check.length).toBe(4); expect(lostCalls).toEqual([]); expect(spawned.doc.length).toBe(1);
    // The document worker is told no checker is coming, so nothing waits on one.
    expect(spawned.doc[0]!.got.at(-1)).toEqual({ type: 'checksUnavailable' });
    warn.mockRestore();
  });

  it('a check worker that dies is replaced alone, and the document worker gets the new port', () => {
    w.add(T1); spawned.check[0]!.emit('exit', 1);
    expect(lostCalls).toEqual([]); expect(spawned.check.length).toBe(2); expect(spawned.doc.length).toBe(1);
    expect(spawned.doc[0]!.got.filter((m) => m.type === 'checker').length).toBe(2);
    expect(spawned.check[1]!.port).toBe('a2'); expect(spawned.doc[0]!.got.at(-1)).toEqual({ type: 'checker', port: 'b2' });
  });

  it('a page that crashes or reloads lets go of busy', () => {
    w.add(T1); w.fromPage(T1, { type: 'busy', on: true }); w.pageReset(T1); expect(spawned.doc[0]!.got.at(-1)).toEqual({ type: 'busy', on: false });
  });

  it('toolResult and snapshot stay in main; the rest goes to the page', () => {
    w.add(T1); for (const e of [{ type: 'toolResult', id: 5, ok: true, result: { text: 'x' } }, { type: 'snapshot', id: 6, bytes: null, seq: 0 }, { type: 'tool', state: 'running', name: 'x' }]) spawned.doc[0]!.emit('message', e);
    expect(toPageGot.map((e) => e.type)).toEqual(['tool']);
  });

  it('main gets the thumbnail; the page never sees it', async () => {
    w.add(T1);
    const cam = { eye: [1, 2, 3] as [number, number, number], target: [0, 0, 0] as [number, number, number], up: [0, 0, 1] as [number, number, number], fovDeg: 40, orthoHeight: null };
    const t = w.thumbnail(T1, cam);
    const bad = w.thumbnail(T1);
    const asked = spawned.doc[0]!.got.filter((m) => m.type === 'thumbnail') as unknown as { id: number; camera?: unknown }[];
    expect(asked.map((m) => m.camera ?? null)).toEqual([cam, null]);
    spawned.doc[0]!.emit('message', { type: 'thumbnail', id: asked[0]!.id, ok: true, png: new Uint8Array([9]), seq: 4, camera: cam, source: 'f'.repeat(64) });
    spawned.doc[0]!.emit('message', { type: 'thumbnail', id: asked[1]!.id, ok: false, error: TEXT.library.noView });
    expect(await t).toEqual({ png: new Uint8Array([9]), seq: 4, camera: cam, source: 'f'.repeat(64) });
    await expect(bad).rejects.toThrow(TEXT.library.noView);
    expect(toPageGot).toEqual([]);
    // The page can't ask for one: its 'thumbnail' is dropped.
    w.fromPage(T1, { type: 'thumbnail', id: 1 });
    expect(spawned.doc[0]!.got.filter((m) => m.type === 'thumbnail')).toHaveLength(2);
    // A thumbnail waiting when the worker stops is refused.
    const lost = w.thumbnail(T1);
    spawned.doc[0]!.emit('exit', 1);
    await expect(lost).rejects.toThrow();
  });

  it('a tool call and a snapshot resolve with the worker\'s answers', async () => {
    w.add(T1);
    const ok = w.tool(T1, 'get_part', { id: 1 }); const bad = w.tool(T1, 'undo', {}); const snap = w.snapshot(T1);
    const [t1, t2, s1] = spawned.doc[0]!.got.filter((m) => m.type !== 'checker') as unknown as { id: number }[];
    expect(spawned.doc[0]!.got.filter((m) => m.type !== 'checker').map((m) => m.type)).toEqual(['tool', 'tool', 'snapshot']);
    spawned.doc[0]!.emit('message', { type: 'toolResult', id: t1!.id, ok: true, result: { text: 'part' } });
    spawned.doc[0]!.emit('message', { type: 'toolResult', id: t2!.id, ok: false, error: 'nothing to undo' });
    spawned.doc[0]!.emit('message', { type: 'snapshot', id: s1!.id, bytes: new Uint8Array([4]), seq: 3 });
    await expect(ok).resolves.toEqual({ text: 'part' }); await expect(bad).rejects.toThrow('nothing to undo');
    await expect(snap).resolves.toEqual({ bytes: new Uint8Array([4]), seq: 3 });
  });

  it('a snapshot the worker could not make is refused with why, and the worker stays', async () => {
    w.add(T1);
    const snap = w.snapshot(T1);
    const [s1] = spawned.doc[0]!.got.filter((m) => m.type !== 'checker') as unknown as { id: number }[];
    spawned.doc[0]!.emit('message', { type: 'snapshot', id: s1!.id, bytes: null, seq: 3, failed: 'Invalid string length' });
    await expect(snap).rejects.toThrow('Invalid string length');
    expect(spawned.doc.length).toBe(1);
  });

  it('a snapshot that says its companion left something out passes that on', async () => {
    w.add(T1);
    const snap = w.snapshot(T1);
    const [s1] = spawned.doc[0]!.got.filter((m) => m.type !== 'checker') as unknown as { id: number }[];
    spawned.doc[0]!.emit('message', { type: 'snapshot', id: s1!.id, bytes: new Uint8Array([4]), seq: 3, companionText: '{}', companionLeftOut: ['textures'] });
    await expect(snap).resolves.toEqual({ bytes: new Uint8Array([4]), seq: 3, companionText: '{}', companionLeftOut: ['textures'] });
  });

  it('remove (the tab closed) stops both workers and starts none; a call running there is told its tab closed, not that a worker restarted', async () => {
    w.add(T1); const p = w.tool(T1, 'measure', {}); const snap = w.snapshot(T1); w.remove(T1);
    await expect(p).rejects.toThrow(TEXT.claude.windowClosed);
    await expect(snap).rejects.toThrow(TEXT.claude.windowClosed);
    await expect(p).rejects.not.toThrow(TEXT.claude.workerStopped);
    expect(spawned.doc[0]!.terminated).toBe(true); expect(spawned.check[0]!.terminated).toBe(true);
    spawned.doc[0]!.emit('exit', 1); spawned.check[0]!.emit('exit', 1);
    expect(spawned.doc.length).toBe(1); expect(spawned.check.length).toBe(1); expect(lostCalls).toEqual([]);
  });
});

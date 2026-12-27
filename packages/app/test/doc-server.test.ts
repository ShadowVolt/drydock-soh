// SPDX-License-Identifier: MIT
// The document worker's server, in one thread: the page's and main's requests go straight to handle(), and the check
// worker is the api's CheckServer behind a port the test can hold back.
import { wireOfTopology } from '../src/shared/wire-edges';
import { existsSync, mkdtempSync, rmSync, writeFileSync, mkdirSync, symlinkSync, truncateSync } from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { op, questions } from '@drydock-soh/core-rs';
import { rootedFiles, type FileAccess, type Session } from '@drydock-soh/tools';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { APP_FILE_TOOLS, ATLAS_THUMB_PX, PAGE_REQUESTS, type DocEvent, type DocRequest, type StepEvent } from '../src/shared/doc-protocol';
import { checkedPost, DISPLAY_SLICE_MS, DocServer, OPENED_MEANWHILE } from '../src/worker/doc-server';
import { askedSteps, figsSig, unitBuffers, type UvDisplayUnit } from '../src/shared/uv-display';
import { TEXT } from '../src/shared/text';
import { sampleBytes } from './helpers/sample';
import { unpacked, workerApi } from './helpers/worker-core';
// Test-only deep import: the files the core draws with unreadable, as in a broken install.
import { hostFile } from '../../core-rs/src/host-files';
// Test-only deep imports: a Sketch's stored path (a QString) and a real PNG.
import { encodePng } from '../../../tools/test/png';
import { sketchShownFile } from '../src/worker/sketch-file';
import { viewFaces } from '../src/shared/view-faces';
import { trialEdits } from '../src/worker/trial-edits';
// Test-only deep imports: landing gear with an Extended and a Retracted mesh (the api's builder stores one state).
import { boxFaces, withStateMeshes } from '../../../tools/test/parts';

// A spy on the worker's trial edits that runs the real one, so a test can see which previews ran; ownTextureImage the same, so a test
// can make it throw once, and the core's way to its own files.
vi.mock('../../core-rs/src/api/index', async (load) => {
  const real = await load<typeof workerApi>();
  return { ...real, ownTextureImage: vi.fn(real.ownTextureImage) };
});
vi.mock('../../core-rs/src/host-files', async (load) => {
  const real = await load<{ hostFile: typeof hostFile }>();
  return { hostFile: vi.fn(real.hostFile) };
});

// run_script stops a script after 1 s of its own time (the tools' tests hold that limit). Here the script only has to make a
// step for the mirror, and a PC busy with other tests can take longer than that over it.
vi.mock('../../tools/src/sandbox/run', async (load) => {
  const real = await load<typeof import('../../tools/src/sandbox/run')>();
  return { ...real, SCRIPT_LIMITS: { ...real.SCRIPT_LIMITS, timeMs: 30_000 } };
});

vi.mock('../src/worker/trial-edits', async (load) => {
  const real = await load<typeof import('../src/worker/trial-edits')>();
  return { trialEdits: vi.fn(real.trialEdits) };
});

/** A step as the page is told of it, with whether it was in place read off its record. */
type Step = StepEvent & { inPlace: boolean };
const stepOf = (e: StepEvent): Step => ({ ...e, inPlace: e.record.how === 'settled' || e.record.how === 'inPlace' });
type Checks = Extract<api.HostEvent, { type: 'checks' }>;
type ToolAnswer = Extract<DocEvent, { type: 'toolResult' }>;
type OkReply = Extract<DocEvent, { type: 'reply'; ok: true }>;
const replyTo = (id: number): OkReply => posted.find((e): e is OkReply => e.type === 'reply' && e.ok && e.id === id)!;

const CUBE_OBJ = ['v -4 0 0', 'v 4 0 0', 'v 4 20 0', 'v -4 20 0', 'v -4 0 6', 'v 4 0 6', 'v 4 20 6', 'v -4 20 6', 'f 1 4 3 2', 'f 5 6 7 8', 'f 1 2 6 5', 'f 2 3 7 6', 'f 3 4 8 7', 'f 4 1 5 8', ''].join('\n');
const IMPORT = { unitsToFeet: 1, upAxis: 'z', target: 'mesh' };

const sample = sampleBytes();
const other = ((): Uint8Array => {
  const d = api.newDesign('spacecraft', 'Other');
  return api.saveDesign(api.applyEdits(d, [api.addPartOfType('Hull', { faces: api.box([-5, -5, -5], [5, 5, 5]) })]).design);
})();
const moveHull = api.transformParts([1], api.translation([1, 0, 0]));
const liftFin = api.transformParts([2], api.translation([0, 0, 2]));
/**
 * A move of the fin that makes a new problem. The plan's "into the hull" would resolve the sample's one problem (the
 * fin is outside the hull) rather than add one, so the fin goes far to starboard: the model is out of bounds.
 */
const finAway = api.transformParts([2], api.translation([100000, 0, 0]));
const rename = api.setDesignProperties({ name: 'Renamed' });
const camera = { eye: [0, -100, 0] as const, target: [0, 0, 0] as const, up: [0, 0, 1] as const, fovDeg: 45, orthoHeight: null };

let posted: DocEvent[];
let queue: (() => void)[];
/** The server's clock: it moves `clockStep` each time it is read (0: never, so a job runs in one slice). */
let clock = 0;
let clockStep = 0;
let root: string;
let outside: string;
let cubeObj: string;
let outsideObj: string;
let gate: { open(): void; wait: Promise<void> };
let server: DocServer;
let mirror: api.Design;
/** The test's check port: hold() keeps answers back, release() lets the oldest go (or, with none held, stops holding). */
let held: api.CheckAnswer[];
let holding: boolean;
let failNext: string | null;
/** How many check jobs the test's check ports were sent, all ports together. */
let jobsSent: number;
/** Posts a mirrorLost from the held port, as a check worker whose copy went out of step does. */
let loseMirror: (error: string) => void;
const toolWaiters = new Map<number, (a: ToolAnswer) => void>();
const snapWaiters = new Map<number, (b: Uint8Array | null) => void>();
let nextId = 1000;

/** A port over a CheckServer in this thread. Its answers arrive on a later turn, or wait while `hold` says so. */
function checkServerPort(o: { hold: boolean }): api.PortLike {
  let listener: ((m: unknown) => void) | null = null;
  const deliver = (a: api.CheckAnswer): void => void Promise.resolve().then(() => listener?.(a));
  const cs = new api.CheckServer({
    post: (a) => {
      if (o.hold && holding) held.push(a);
      else deliver(a);
    },
    now: () => 0,
  });
  if (o.hold) {
    heldDeliver = deliver;
    loseMirror = (error) => deliver({ type: 'mirrorLost', error });
  }
  return {
    postMessage: (m) => {
      const j = structuredClone(m) as api.CheckJob;
      if (j.type === 'check' && failNext !== null) {
        const error = failNext;
        failNext = null;
        deliver({ type: 'checked', id: j.id, version: j.version, ok: false, error });
        return;
      }
      if (j.type === 'check') jobsSent++;
      cs.handle(j);
    },
    listen: (fn) => {
      listener = fn;
      return () => {
        listener = null;
      };
    },
  };
}
let heldDeliver: (a: api.CheckAnswer) => void;

const hold = (): void => {
  holding = true;
};
const release = (): void => {
  const a = held.shift();
  if (a) heldDeliver(a);
  else holding = false;
};
const freshCheckServerPort = (): api.PortLike => {
  const port = checkServerPort({ hold: false });
  return port;
};
const failNextCheck = (e: string): void => {
  failNext = e;
};

const runQueue = (): void => {
  while (queue.length) queue.shift()!();
};
const settle = async (): Promise<void> => {
  for (let i = 0; i < 20; i++) await new Promise<void>((r) => setImmediate(r));
};
const page = (m: DocRequest): void => server.handle(structuredClone(m));
const main = (m: DocRequest): void => server.handle(structuredClone(m));
const tool = (name: string, args: Record<string, unknown>): Promise<ToolAnswer> => {
  const id = ++nextId;
  const p = new Promise<ToolAnswer>((r) => toolWaiters.set(id, r));
  server.handle({ type: 'tool', id, name, args: structuredClone(args) });
  return p;
};
const snap = (): Promise<Uint8Array | null> => {
  const id = ++nextId;
  const p = new Promise<Uint8Array | null>((r) => snapWaiters.set(id, r));
  server.handle({ type: 'snapshot', id });
  return p;
};
const steps = (): Step[] => posted.flatMap((e) => (e.type === 'stepped' ? [stepOf(e)] : []));
const states = (): string[] => posted.flatMap((e) => (e.type === 'tool' ? [e.state] : []));
const checks = (): Checks[] => posted.filter((e): e is Checks => e.type === 'checks');
const sessionOf = (s: DocServer): Session => (s as unknown as { session: Session }).session;

beforeEach(async () => {
  posted = [];
  queue = [];
  clock = 0;
  clockStep = 0;
  held = [];
  holding = false;
  failNext = null;
  jobsSent = 0;
  toolWaiters.clear();
  snapWaiters.clear();
  root = mkdtempSync(join(tmpdir(), 'drydock-doc-server-'));
  outside = mkdtempSync(join(tmpdir(), 'drydock-doc-server-out-'));
  cubeObj = join(root, 'cube.obj');
  outsideObj = join(outside, 'far.obj');
  writeFileSync(cubeObj, CUBE_OBJ);
  writeFileSync(outsideObj, CUBE_OBJ);
  mkdirSync(join(root, 'sub'));
  let openGate!: () => void;
  gate = { open: () => openGate(), wait: new Promise<void>((r) => (openGate = r)) };
  mirror = api.loadDesign(sample);
  server = new DocServer({
    post: (e) => {
      const ev = structuredClone(e);
      posted.push(ev);
      if (ev.type === 'stepped') mirror = op('mirror.patch', { on: mirror, sent: ev.data! }).design;
      if (ev.type === 'toolResult') toolWaiters.get(ev.id)?.(ev);
      if (ev.type === 'snapshot') snapWaiters.get(ev.id)?.(ev.bytes);
    },
    schedule: (fn) => void queue.push(fn),
    now: () => (clock += clockStep),
    log: () => {},
    sharedViews: (where) => {
      throw new Error(`an event holds views into larger buffers: ${where.join('; ')}`);
    },
    files: (r, allow, hint) => {
      const inner = rootedFiles(r, { outsideHint: hint, beside: () => sessionOf(server).designFolder() });
      for (const a of allow) inner.allow(a);
      const waits: FileAccess = {
        read: async (p, o) => {
          if (inner.sameFile(p, cubeObj)) await gate.wait;
          return inner.read(p, o);
        },
        write: (p, b) => inner.write(p, b),
        writeNew: (p, b) => inner.writeNew(p, b),
        storeLayers: (...a) => inner.storeLayers(...a),
        allow: (p) => inner.allow(p),
        check: (p) => inner.check(p),
        sameFile: (a, b) => inner.sameFile(a, b),
        full: (p) => inner.full!(p),
        locate: (p) => inner.locate!(p),
      };
      return waits;
    },
  });
  server.setChecker(checkServerPort({ hold: true }));
  page({ id: 1, type: 'open', bytes: sample });
  main({ type: 'files', root, allow: [], hint: 'H' });
  runQueue();
  await settle();
});
afterEach(() => {
  rmSync(root, { recursive: true, force: true });
  rmSync(outside, { recursive: true, force: true });
});

describe('the fixtures', () => {
  it('finAway makes a new problem', () => {
    const d = api.loadDesign(sample);
    const moved = api.applyEdits(d, [finAway]).design;
    expect(api.checkDelta(api.allChecks(d).problems, api.allChecks(moved).problems).added.map((p) => p.id)).toContain('model-out-of-bounds-starboard');
  });
});

describe('DocServer', () => {
  it("a pick asked about a design the worker has moved past is answered stale, and one on the edited part is answered (Task 10 review F-1)", () => {
    const mark = (replyTo(1) as OkReply & { mark: string }).mark;
    const faces = api.shownFaces(mirror, 1)!.faces;
    const t = api.meshTopology(faces);
    const edge = { a: [...t.points[t.edges[0]![0]]!] as api.Vec3, b: [...t.points[t.edges[0]![1]]!] as api.Vec3 };
    page({ type: 'pick', id: 7, mark, part: 1, ask: { kind: 'faceLoop', edge } });
    expect(posted.find((e) => e.type === 'picked' && e.id === 7)).toEqual({ type: 'picked', id: 7, answer: { ok: true, faces: api.faceLoop(faces, edge) } });
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] });
    page({ type: 'pick', id: 8, mark, part: 1, ask: { kind: 'faceLoop', edge } });
    expect(posted.find((e) => e.type === 'picked' && e.id === 8)).toEqual({ type: 'picked', id: 8, answer: { ok: false, stale: true } });
    // A part that isn't there is refused in words
    page({ type: 'pick', id: 9, mark: steps().at(-1)!.mark, part: 77, ask: { kind: 'faceLoop', edge } });
    const gone = posted.find((e) => e.type === 'picked' && e.id === 9) as Extract<DocEvent, { type: 'picked' }>;
    expect(gone.answer.ok).toBe(false);
    expect('refused' in gone.answer && gone.answer.refused).toBeTruthy();
  });

  it("a wire request is answered with core's welded edges; stale past a step; refused for a missing part", () => {
    const mark = (replyTo(1) as OkReply & { mark: string }).mark;
    const faces = api.shownFaces(mirror, 1)!.faces;
    const want = wireOfTopology(faces, api.meshTopology(faces));
    page({ type: 'wire', id: 5, mark, part: 1 });
    expect(posted.find((e) => e.type === 'wired' && e.id === 5)).toEqual({ type: 'wired', id: 5, answer: { ok: true, wire: want } });
    page({ type: 'wire', id: 6, mark, part: 77 });
    const gone = posted.find((e) => e.type === 'wired' && e.id === 6) as Extract<DocEvent, { type: 'wired' }>;
    expect('refused' in gone.answer && gone.answer.refused).toBeTruthy();
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] });
    page({ type: 'wire', id: 7, mark, part: 1 });
    expect(posted.find((e) => e.type === 'wired' && e.id === 7)).toEqual({ type: 'wired', id: 7, answer: { ok: false, stale: true } });
  });

  it("a doorDefaults request is answered with core's doorDefaults; refused in core's words; stale past a step (door builder plan, Task 11)", () => {
    const mark = (replyTo(1) as OkReply & { mark: string }).mark;
    const doc = (server as unknown as { host: api.CheckHost }).host.document!;
    const answer = (id: number) => (posted.find((e) => e.type === 'doorDefaulted' && e.id === id) as Extract<DocEvent, { type: 'doorDefaulted' }>).answer;
    page({ type: 'doorDefaults', id: 5, mark, ids: [2] });
    expect(answer(5)).toEqual({ ok: true, defaults: api.doorDefaults(doc.design, doc.companion, [2]) });
    page({ type: 'doorDefaults', id: 6, mark, ids: [77] });
    const gone = answer(6);
    expect('refused' in gone && gone.refused).toMatch(/77/);
    expect('refused' in gone && gone.refused).not.toMatch(/^doorDefaults/);
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] });
    page({ type: 'doorDefaults', id: 7, mark, ids: [2] });
    expect(answer(7)).toEqual({ ok: false, stale: true });
    expect(PAGE_REQUESTS).toContain('doorDefaults');
  });

  it('a hand edit and a tool call are steps on one history, in the order they arrived', async () => {
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] });
    await tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' });
    expect(steps().map((s) => s.by)).toEqual(['user', 'claude']); expect(steps().map((s) => s.seq)).toEqual([1, 2]);
    page({ id: 3, type: 'undo' }); expect(steps().at(-1)!.undoLabel).toBe('Move');       // Ctrl+Z took back Claude's call, whole
    page({ id: 4, type: 'undo' }); expect(steps().at(-1)!.undoLabel).toBeNull();
  });
  it("a cursor move posts no step and leaves the mark, Claude's history and its owners as they were", async () => {
    const history = (id: number) => (page({ type: 'history', id }), posted.filter((e): e is Extract<DocEvent, { type: 'historyList' }> => e.type === 'historyList').at(-1)!);
    const doc = (): api.DesignDocument => (server as unknown as { host: api.CheckHost }).host.document!;
    const markNow = (id: number): string => {
      page({ id, type: 'save' });
      return (replyTo(id) as OkReply & { mark: string }).mark;
    };
    page({ id: 2, type: 'edit', label: 'A', edits: [moveHull] });
    page({ id: 3, type: 'edit', label: 'B', edits: [liftFin] });
    const stepsBefore = steps().length;
    const before = markNow(4);
    page({ id: 5, type: 'setCursor', at: [1, 2, 3] });
    expect(replyTo(5)).toMatchObject({ ok: true, change: null, moved: true });
    expect(steps()).toHaveLength(stepsBefore);
    expect(markNow(6)).toBe(before);
    expect(doc().cursor).toEqual([1, 2, 3]);
    expect(history(1).steps).toHaveLength(2);
    const owners = (): [api.DesignDocument['undoLabel'], number, unknown] => [doc().undoLabel, history(2).at, sessionOf(server).stepOwner?.('undo')];
    expect(owners()).toEqual(['B', 2, 'user']);
    page({ id: 7, type: 'undo' });
    expect(owners()).toEqual(['A', 1, 'user']);
    page({ id: 8, type: 'undo' });
    expect(owners()).toEqual([null, 0, null]);
    page({ id: 9, type: 'redo' });
    expect(owners()).toEqual(['A', 1, 'user']);
    expect(doc().cursor).toEqual([1, 2, 3]);
    expect(steps()).toHaveLength(stepsBefore + 3);
    // Claude isn't told: the hand entries are the two edits, the two undos and the redo, and none for the cursor.
    expect((sessionOf(server).hand as unknown as { entries: unknown[] }).entries).toHaveLength(5);
  });

  it("an amended add stays one step in Claude's history", async () => {
    const history = (id: number) => (page({ type: 'history', id }), posted.filter((e): e is Extract<DocEvent, { type: 'historyList' }> => e.type === 'historyList').at(-1)!);
    const cube = (size: number): api.Edit => api.addPartOfType('Hull', { faces: api.box([50, 0, 0], [50 + size, size, size]) });
    const textOf = (a: ToolAnswer): string => (a.ok ? a.result.text ?? '' : a.error);
    page({ id: 2, type: 'edit', label: 'Add Cube', edits: [cube(2)] });
    const v = replyTo(2).version;
    expect(steps().at(-1)!.stepVersion).toBe(v);
    page({ id: 3, type: 'setCursor', at: [1, 2, 3] });
    page({ id: 4, type: 'amend', version: v, label: 'Add Cube 4', edits: [cube(4)] });
    expect(replyTo(4)).toMatchObject({ ok: true, version: v + 1 });
    // One more step event, the user's, with the amend's version as its step version and the new label on top.
    expect(steps().map((s) => [s.by, s.version, s.stepVersion, s.undoLabel])).toEqual([['user', v, v, 'Add Cube'], ['user', v + 1, v + 1, 'Add Cube 4']]);
    expect(unpacked(await snap())).toEqual(api.saveDesign(mirror, 1));
    expect(mirror.parts).toHaveLength(api.loadDesign(sample).parts.length + 1);
    // Claude's history keeps one step for it, the user's; the hand log has the add and the amend, as the user's edits.
    expect(history(3)).toMatchObject({ steps: [{ by: 'user', label: 'Add Cube 4' }], at: 1 });
    expect(sessionOf(server).stepOwner?.('undo')).toBe('user');
    const entries = (sessionOf(server).hand as unknown as { entries: { ops: string[] }[] }).entries;
    expect(entries.map((e) => e.ops)).toEqual([['addPartOfType'], ['addPartOfType']]);
    // Claude's undo takes it back whole, and finds nothing more.
    const undone = textOf(await tool('undo', {}));
    expect(undone).toMatch(/the user changed the design by hand: added part \d+\./);
    expect(undone).toMatch(/Undid the user's step "Add Cube 4"/);
    expect(api.saveDesign(mirror)).toEqual(api.saveDesign(api.loadDesign(sample)));
    expect(textOf(await tool('undo', {}))).toBe('Nothing to undo.');
    // The cursor is outside all of it.
    expect((server as unknown as { host: api.CheckHost }).host.document!.cursor).toEqual([1, 2, 3]);
  });

  it("a hand edit that names faces on a shape Claude has since changed is refused", async () => {
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] });
    const seen = replyTo(2).version;
    await tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' });
    const fin = (liftFin as unknown as { args: [number[]] }).args[0][0]!;
    const count = steps().length;
    page({ id: 3, type: 'edit', label: 'Delete Faces', edits: [api.deleteElements(fin, { faces: [0] })], seen });
    expect(posted.find((e) => e.type === 'reply' && e.id === 3)).toMatchObject({ ok: false, error: expect.stringContaining('pick them again') });
    expect(steps().length).toBe(count);
    page({ id: 4, type: 'edit', label: 'Delete Faces', edits: [api.deleteElements(fin, { faces: [0] })], seen: replyTo(2).version + 1 });
    expect(posted.find((e) => e.type === 'reply' && e.id === 4)).toMatchObject({ ok: true });
  });

  it("an amend after Claude's step is stale and changes nothing; a picture rename's step keeps the step version before it", async () => {
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] });
    const v = replyTo(2).version;
    await tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' });
    const claude = steps().at(-1)!;
    expect(claude).toMatchObject({ by: 'claude', version: v + 1, stepVersion: v + 1 });
    const count = steps().length;
    page({ id: 3, type: 'amend', version: v, label: 'Move', edits: [api.transformParts([1], api.translation([2, 0, 0]))] });
    expect(posted.find((e) => e.type === 'reply' && e.id === 3)).toMatchObject({ ok: false, error: api.AMEND_STALE });
    expect(steps()).toHaveLength(count);
    // A save that renames pictures is a step for the page, but moves no step on the history.
    const plane = api.newReferencePlane(mirror, api.EMPTY_COMPANION, 'references/side.png', 'left', 1);
    page({ id: 4, type: 'companionEdit', edit: api.setReference(plane) });
    const pictured = replyTo(4).version;
    page({ id: 5, type: 'renameReferences', renamed: { 'references/side.png': 'references/side 2.png' } });
    expect(steps().at(-1)).toMatchObject({ version: pictured + 1, stepVersion: pictured });
    page({ id: 6, type: 'amend', version: pictured, label: 'Picture', edits: [moveHull] });
    expect(replyTo(6)).toMatchObject({ ok: true, version: pictured + 2 });
    expect(steps().at(-1)).toMatchObject({ by: 'user', version: pictured + 2, stepVersion: pictured + 2, undoLabel: 'Picture' });
  });

  it("history lists a hand step and a Claude step with their owners and `at`; an amend stays one step, an undo moves `at`", async () => {
    type Listed = Extract<DocEvent, { type: 'historyList' }>;
    const listed = (id: number): Listed => {
      page({ type: 'history', id });
      return posted.find((e): e is Listed => e.type === 'historyList' && e.id === id)!;
    };
    expect(listed(50)).toEqual({ type: 'historyList', id: 50, steps: [], at: 0 });
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] });
    await tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' });
    expect(listed(51)).toEqual({ type: 'historyList', id: 51, steps: [{ label: 'Move', by: 'user' }, { label: 'Lift the fin', by: 'claude' }], at: 2 });
    page({ id: 3, type: 'undo' });
    expect(listed(52)).toMatchObject({ steps: [{ label: 'Move', by: 'user' }, { label: 'Lift the fin', by: 'claude' }], at: 1 });
    // A new step drops the one undone; an amend of it replaces it in place, one step, under its new label.
    page({ id: 4, type: 'edit', label: 'Add Cube', edits: [api.addPartOfType('Hull', { faces: api.box([50, 0, 0], [52, 2, 2]) })] });
    page({ id: 5, type: 'amend', version: replyTo(4).version, label: 'Add Cube 4', edits: [api.addPartOfType('Hull', { faces: api.box([50, 0, 0], [54, 4, 4]) })] });
    expect(listed(53)).toMatchObject({ steps: [{ label: 'Move', by: 'user' }, { label: 'Add Cube 4', by: 'user' }], at: 2 });
    // Listing makes no step (five: the edit, Claude's, the undo, the add and its amend) and is a request main passes on.
    expect(steps()).toHaveLength(5);
    expect(PAGE_REQUESTS).toContain('history');
  });

  it("Claude's step after a cursor move leaves the cursor, and the snapshot's companion text holds it", async () => {
    page({ id: 2, type: 'setCursor', at: [0, 6, 0] });
    await tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' });
    const doc = (server as unknown as { host: api.CheckHost }).host.document!;
    expect(steps().map((s) => s.by)).toEqual(['claude']);
    expect(doc.cursor).toEqual([0, 6, 0]);
    await snap();
    const ev = posted.filter((e) => e.type === 'snapshot').at(-1) as Extract<DocEvent, { type: 'snapshot' }>;
    expect(api.cursorOf(api.readCompanion(ev.companionText!).companion)).toEqual([0, 6, 0]);
  });

  it("a snapshot carries the step count and the companion's text, for the recovery copy", async () => {
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] });
    expect(unpacked(await snap())).toEqual(api.saveDesign(mirror, 1));
    const ev = posted.filter((e) => e.type === 'snapshot').at(-1) as Extract<DocEvent, { type: 'snapshot' }>;
    expect(ev.seq).toBe(steps().at(-1)!.seq);
    expect(ev.companionText).toBe(api.writeCompanion(api.EMPTY_COMPANION));
  });
  it('Preview gets the companion with the design, which tells it what joins the rooms', () => {
    page({ id: 2, type: 'edit', label: 'Room', edits: [api.makeRoom({ starter: 'box', size: [9, 9, 9] }, { name: 'Cabin' })] });
    const doc = (server as unknown as { host: api.CheckHost }).host.document!;
    page({ type: 'previewLoad', id: 5, mark: steps().at(-1)!.mark });
    const { answer } = posted.find((e) => e.type === 'previewLoaded') as Extract<DocEvent, { type: 'previewLoaded' }>;
    expect(answer).toEqual({ ok: true, bytes: doc.save(1), companion: api.writeCompanion(doc.companion) });
    expect('companion' in answer && answer.companion).toContain('Cabin');
  });

  it('the mirror patched with each step saves to the worker\'s bytes', async () => {
    const check = async () => expect(api.saveDesign(mirror, 1)).toEqual(unpacked(await snap()));
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] }); await check();
    await tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' }); await check();
    const script = await tool('run_script', { code: "api.addPartOfType('Mesh', { faces: api.box([0,0,0],[1,1,1]) })", description: 'Add a box' }); expect(script).toMatchObject({ ok: true }); await check();
    page({ id: 3, type: 'undo' }); await check(); page({ id: 4, type: 'redo' }); await check();
    expect(steps().length).toBe(5);
  });
  it('an undo back to the opened design posts the loaded parts with buffers of their own', () => {
    // Structured clone copies a view with its whole buffer: loaded parts holding views into the file froze the page.
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] });
    page({ id: 3, type: 'undo' });
    const undo = steps().at(-1)!;
    expect(undo.undoLabel).toBeNull();
    expect(undo.data!.patch!.length).toBeGreaterThan(0);
    expect(api.sharedBufferViews(undo.data)).toEqual([]);
  });
  it('a step is posted before its request\'s reply', () => {
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] });
    const step = posted.findIndex((e) => e.type === 'stepped'); const reply = posted.findIndex((e) => e.type === 'reply' && e.id === 2);
    expect(step).toBeGreaterThan(-1); expect(step).toBeLessThan(reply);
  });
  it('every step carries the mark of the state it leaves, and an undo back gives the earlier mark again', () => {
    const opened = replyTo(1).mark;
    expect(typeof opened).toBe('string');
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] }); const moved = steps().at(-1)!.mark; expect(moved).not.toBe(opened);
    page({ id: 3, type: 'undo' }); expect(steps().at(-1)!.mark).toBe(opened);
    page({ id: 4, type: 'redo' }); expect(steps().at(-1)!.mark).toBe(moved);
    page({ id: 5, type: 'save' }); expect(replyTo(5).mark).toBe(moved);
    // that the companion is in the mark too is pinned in Task 7 ('a companion-only change makes the design unsaved, and saving clears it')
  });
  it("the files message sets the session's project root, and only when its files are made", async () => {
    expect(sessionOf(server).projectRoot).toBe(root);
    const notAFolder = join(root, 'plain.txt');
    writeFileSync(notAFolder, 'x');
    main({ type: 'files', root: notAFolder, allow: [], hint: 'H' });
    expect(sessionOf(server).projectRoot).toBeNull();
    await expect(sessionOf(server).files.read(cubeObj)).rejects.toThrow();
    main({ type: 'files', root, allow: [], hint: 'H' });
    expect(sessionOf(server).projectRoot).toBe(root);
  });
  it("a companion edit by hand reaches Claude's next note", async () => {
    const plane = api.newReferencePlane(mirror, api.EMPTY_COMPANION, 'references/side.png', 'left', 0.5);
    page({ id: 2, type: 'companionEdit', edit: api.setReference(plane) });
    const first = await tool('get_part', { id: 2 });
    expect(first.ok && first.result.text).toMatch(/^Since your last call the user changed the design by hand: the reference pictures changed\./);
    page({ id: 3, type: 'companionEdit', edit: api.setLiveSymmetry(1, { axis: 'x', at: 0, keep: 'positive' }) });
    const second = await tool('get_part', { id: 2 });
    expect(second.ok && second.result.text).toMatch(/^Since your last call the user changed the design by hand: the live symmetry changed\./);
  });
  it("Make symmetric now reaches Claude's note as a reshape and a symmetry change", async () => {
    const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
    page({ id: 2, type: 'edit', label: 'Make symmetric', edits: [api.symmetrizePart(1, { axis: 'x' })], companion: api.setLiveSymmetry(1, sym) });
    const r = await tool('get_part', { id: 1 });
    expect(r.ok && r.result.text).toMatch(/^Since your last call the user changed the design by hand: reshaped part 1; the live symmetry changed\./);
  });
  it("a save that settles the hull volume isn't told to Claude as a hand change; a hand change after it still is", async () => {
    const grown = await tool('apply_edits', { edits: [api.scaleShip(2)], label: 'Grow' }); expect(grown.ok).toBe(true);
    const doc = (server as unknown as { host: api.CheckHost }).host.document!;
    expect(api.storeHullVolume(doc.design)).not.toBe(doc.design);   // the stored figure is stale after the edit
    page({ id: 2, type: 'save', forDisk: true });
    const saved = replyTo(2) as OkReply & { bytes: Uint8Array };
    const read = api.loadDesign(saved.bytes);
    expect(api.storeHullVolume(read)).toBe(read);   // the save settled it in place
    // The page hears the settle as a step in place: its edit mode and overlay note take it as no edit (final fix wave).
    const settledStep = steps().at(-1)!;
    expect(settledStep.inPlace).toBe(true);
    expect(steps().filter((s) => s.inPlace).length).toBe(1);   // the edit before it was no step in place
    const next = await tool('get_part', { id: 1 });
    expect(next.ok && next.result.text).not.toContain('by hand');
    page({ id: 3, type: 'edit', label: 'Move', edits: [moveHull] });
    const after = await tool('get_part', { id: 1 });
    expect(after.ok && after.result.text).toMatch(/^Since your last call the user changed the design by hand: moved part 1\./);
  });
  it("a hand change and then a save: the note names the user's change, and never the save's settled hull figure as theirs", async () => {
    const doc = (): api.DesignDocument => (server as unknown as { host: api.CheckHost }).host.document!;
    const cases: [string, api.Edit[], RegExp][] = [
      ['a hand move', [moveHull], /^Since your last call the user changed the design by hand: moved part 1\. These/],
      ['a properties change', [rename], /^Since your last call the user changed the design by hand: the design's properties changed\. These/],
      // A move with a rename in one step reads as a change to the part (only a step of moves alone reads as moved).
      ['both', [moveHull, api.setDesignProperties({ name: 'Renamed again' })], /^Since your last call the user changed the design by hand: \w+ part 1; the design's properties changed\. These/],
    ];
    let id = 10;
    for (const [what, edits, note] of cases) {
      const grown = await tool('apply_edits', { edits: [api.scaleShip(2)], label: 'Grow' }); expect(grown.ok, what).toBe(true);
      await tool('get_part', { id: 1 });                                       // Claude has seen the grown design
      page({ id: ++id, type: 'edit', label: 'Hand', edits });
      expect(api.storeHullVolume(doc().design), what).not.toBe(doc().design);   // the save below settles the figure
      page({ id: ++id, type: 'save', forDisk: true });
      const next = await tool('get_part', { id: 1 });
      expect(next.ok && next.result.text, what).toMatch(note);
    }
  });
  it('Claude is told the hand edits once, at its next call', async () => {
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] });
    const first = await tool('get_part', { id: 2 }); expect(first.ok && first.result.text).toMatch(/^Since your last call the user changed the design by hand: moved part 1\./);
    const second = await tool('get_part', { id: 2 }); expect(second.ok && second.result.text).not.toMatch(/Since your last call/);
  });
  it('a refused tool call still carries the note and adds no step', async () => {
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] }); const n = steps().length;
    const r = await tool('apply_edits', { edits: [api.transformParts([999], api.translation([1, 0, 0]))], label: 'x' });
    expect(r.ok).toBe(false); expect(!r.ok && r.error).toMatch(/^Since your last call the user changed the design by hand: moved part 1\./); expect(steps().length).toBe(n);
  });
  it('a tool call waits while the user is mid-drag', async () => {
    page({ type: 'busy', on: true }); const p = tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' }); await settle();
    expect(steps().length).toBe(0); expect(states()).toEqual(['waiting']);
    page({ type: 'busy', on: false }); await p; expect(steps().length).toBe(1);
  });
  it('two tool calls sent together run one after the other', async () => {
    const a = tool('apply_edits', { edits: [moveHull], label: 'A' }); const b = tool('apply_edits', { edits: [liftFin], label: 'B' });
    await Promise.all([a, b]);
    expect(states()).toEqual(['running', 'done', 'running', 'done']); expect(steps().map((s) => s.undoLabel)).toEqual(['A', 'B']);
  });
  it('the checks follow a tool call as they follow a hand edit', async () => {
    await tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' }); runQueue(); await settle();
    expect(checks().at(-1)!.version).toBe(2);   // the open was version 1, the tool's step version 2
  });
  it('edits made while a check is out are applied at once, and cost one more check', async () => {
    hold(); const before = checks().length;
    for (let i = 0; i < 5; i++) { page({ id: 10 + i, type: 'edit', label: 'Move', edits: [moveHull] }); runQueue(); }
    expect(steps().length).toBe(5); expect(posted.filter((e) => e.type === 'reply' && e.id >= 10 && e.ok).length).toBe(5); expect(checks().length).toBe(before);
    release(); await settle(); release(); await settle();
    expect(checks().slice(before).map((c) => c.version)).toEqual([2, 6]);   // the first move's (in flight), then the last move's
  });
  it('a check job held back is sent for the design as it is then, and a drag drops it', async () => {
    hold(); const before = checks().length;
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] }); runQueue();                    // version 2: sent, held
    page({ id: 3, type: 'edit', label: 'Move', edits: [moveHull] }); runQueue();                    // version 3: comes due and waits
    page({ id: 4, type: 'edit', label: 'Drag', edits: [liftFin], check: false });                   // a drag step: the waiting job goes
    page({ id: 5, type: 'edit', label: 'Drag', edits: [liftFin] }); runQueue();                     // the drag's last step: due, waits, version 5
    release(); await settle(); release(); await settle();
    expect(checks().slice(before).map((c) => c.version)).toEqual([2, 5]); expect(checks().at(-1)!.result).toEqual(api.allChecks(mirror));
  });
  it('an undo while Claude\'s call waits for its check is applied at once', async () => {
    hold(); const p = tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' }); await settle();
    page({ id: 9, type: 'undo' }); expect(posted.some((e) => e.type === 'reply' && e.id === 9)).toBe(true);
    release(); await settle(); release(); expect((await p).ok).toBe(true);
  });
  it('Claude\'s delta is its own edit\'s, not the hand edits\' before it', async () => {
    page({ id: 2, type: 'edit', label: 'Move', edits: [finAway] }); runQueue();
    const r = await tool('apply_edits', { edits: [rename], label: 'Rename' }); expect(r.ok && r.result.delta!.added).toEqual([]);
  });
  it('a hand edit made while Claude\'s call waits for its baseline goes in the note, not the delta', async () => {
    hold(); page({ id: 2, type: 'edit', label: 'Drag', edits: [moveHull], check: false });           // version 2, no check
    const p = tool('apply_edits', { edits: [rename], label: 'Rename' }); await settle();             // its baseline check of version 2 is held
    page({ id: 3, type: 'edit', label: 'Move', edits: [finAway] }); runQueue();                  // lands meanwhile: version 3
    for (let i = 0; i < 4; i++) { release(); await settle(); } const r = await p;
    expect(r.ok && r.result.text).toMatch(/^Since your last call the user changed the design by hand: moved parts 1, 2\./);
    expect(r.ok && r.result.delta!.added).toEqual([]);
  });
  it('a hand edit made while Claude\'s call waits for its own check is in the next call\'s note', async () => {
    hold(); const p = tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' }); await settle();   // the baseline is version 1's; the edit's own check is held
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] }); runQueue();
    for (let i = 0; i < 3; i++) { release(); await settle(); } expect((await p).ok).toBe(true);
    const next = await tool('get_part', { id: 2 });
    expect(next.ok && next.result.text).toMatch(/^Since your last call the user changed the design by hand: moved part 1\./);
  });
  it('a hand edit made while a tool waits before applying is in the next call\'s note', async () => {
    // the test's `files` option wraps rootedFiles so that reads of `cubeObj` (an .obj in root) wait on `gate`
    const p = tool('import_mesh', { path: cubeObj, ...IMPORT }); await settle();                       // the handler waits on its file read
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] }); runQueue();                         // lands before Claude's step
    gate.open(); await settle(); expect((await p).ok).toBe(true); expect(steps().map((s) => s.by)).toEqual(['user', 'claude']);
    const next = await tool('get_part', { id: 1 });
    expect(next.ok && next.result.text).toMatch(/^Since your last call the user changed the design by hand: moved part 1\./);   // carried past Claude's import step
  });
  it("a hand undo made while a tool waits before applying is in the next call's note, by label and whose step", async () => {
    expect((await tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' })).ok).toBe(true);
    const p = tool('import_mesh', { path: cubeObj, ...IMPORT }); await settle();                       // the handler waits on its file read
    page({ id: 2, type: 'undo' }); runQueue();                                                           // lands before Claude's step
    gate.open(); await settle(); expect((await p).ok).toBe(true);
    const next = await tool('get_part', { id: 2 });
    expect(next.ok && next.result.text).toMatch(/^Since your last call the user changed the design by hand: \w+ part 2\. They undid your step "Lift the fin"\. /);
  });
  it("a hand redo made while a tool waits before applying is in the next call's note", async () => {
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] }); runQueue();
    page({ id: 3, type: 'undo' }); runQueue();
    await tool('get_part', { id: 1 });                                                                   // Claude has seen the undo
    const p = tool('import_mesh', { path: cubeObj, ...IMPORT }); await settle();
    page({ id: 4, type: 'redo' }); runQueue();
    gate.open(); await settle(); expect((await p).ok).toBe(true);
    const next = await tool('get_part', { id: 1 });
    expect(next.ok && next.result.text).toMatch(/^Since your last call the user changed the design by hand: \w+ part 1\. They redid their own step "Move"\. /);
  });
  it("a hand undo and redo under Claude's step are both in the next note", async () => {
    expect((await tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' })).ok).toBe(true);
    const p = tool('import_mesh', { path: cubeObj, ...IMPORT }); await settle();
    page({ id: 2, type: 'undo' }); runQueue();
    page({ id: 3, type: 'redo' }); runQueue();
    gate.open(); await settle(); expect((await p).ok).toBe(true);
    const next = await tool('get_part', { id: 2 });
    expect(next.ok && next.result.text).toMatch(/^Since your last call the user changed the design by hand: \w+ part 2\. They undid your step "Lift the fin", then redid your step "Lift the fin"\. /);
  });
  it("a hand edit's new problem made while a tool waits before applying is not in Claude's delta", async () => {
    const p = tool('import_mesh', { path: cubeObj, ...IMPORT }); await settle();
    page({ id: 2, type: 'edit', label: 'Move', edits: [finAway] }); runQueue();                         // makes a new problem
    gate.open(); await settle(); const r = await p;
    expect(r.ok && r.result.delta!.added.map((q) => q.id)).not.toContain('model-out-of-bounds-starboard');
  });
  it("when the check before Claude's change fails after a hand edit in the wait, the answer says the delta may hold the user's problems", async () => {
    const p = tool('import_mesh', { path: cubeObj, ...IMPORT }); await settle();
    page({ id: 2, type: 'edit', label: 'Drag', edits: [finAway], check: false }); runQueue();          // a drag step: no window check
    failNextCheck('stopped'); gate.open(); await settle(); const r = await p;                         // the check of the design before the import fails
    expect(r.ok && r.result.text).toMatch(/the problems above may include ones from their change\.$/);
  });
  it("Claude's undo and redo say whose step they took back or brought back", async () => {
    expect((await tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' })).ok).toBe(true);
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] }); runQueue();
    const a = await tool('undo', {}); expect(a.ok && a.result.text).toMatch(/Undid the user's step "Move"/);
    const b = await tool('undo', {}); expect(b.ok && b.result.text).toMatch(/Undid your step "Lift the fin"/);
    const c = await tool('redo', {}); expect(c.ok && c.result.text).toMatch(/Redid your step "Lift the fin"/);
    const d = await tool('redo', {}); expect(d.ok && d.result.text).toMatch(/Redid the user's step "Move"/);
  });
  it('a move confirmed while a call waits lands first', async () => {
    page({ type: 'busy', on: true }); const p = tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' }); await settle();
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] }); page({ type: 'busy', on: false }); await p;
    expect(steps().map((s) => s.by)).toEqual(['user', 'claude']);
  });
  it('every step carries its version, Claude\'s included', async () => {
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] }); expect(steps().at(-1)!.version).toBe((posted.find((e) => e.type === 'reply' && e.id === 2) as { version: number }).version);
    await tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' }); expect(steps().at(-1)!.version).toBe(3);
    expect(steps().at(-1)!.said).toBe('Claude, apply_edits: 1 part changed');
  });
  it('a tool call is refused when the user opens another design while it waits, and nothing lands on the new one', async () => {
    hold(); page({ id: 2, type: 'edit', label: 'Drag', edits: [moveHull], check: false });
    const p = tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' }); await settle();       // waits on its baseline
    page({ id: 3, type: 'open', bytes: other }); const n = steps().length; for (let i = 0; i < 3; i++) { release(); await settle(); }
    const r = await p; expect(r.ok).toBe(false);
    expect(!r.ok && r.error).toContain('The user opened another design in this window, so nothing was done. Call get_design_summary to see it.');
    expect(!r.ok && r.error).not.toContain('The user opened another design in this window:');   // said once, in the refusal
    expect(steps().length).toBe(n); expect(unpacked(await snap())).toEqual(unpacked(other));
    // The refusal said so: the next note doesn't say it again.
    const next = await tool('get_part', { id: 1 });
    expect(next.ok ? next.result.text : next.error).not.toMatch(/The user opened another design/);
  });
  it('a design opened while Claude\'s own check runs: the answer says where the change went', async () => {
    hold(); const p = tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' }); await settle();   // the baseline is version 1's, already in; the edit's own check is held
    page({ id: 2, type: 'open', bytes: other }); for (let i = 0; i < 3; i++) { release(); await settle(); }
    const r = await p; expect(r.ok && r.result.text).toContain('the change above went with the design that was open before');
    main({ type: 'meta', path: join(root, 'Other.SoH') });
    const next = await tool('get_part', { id: 1 }); const text = next.ok ? next.result.text : next.error;
    expect(text).toMatch(/^The user opened another design in this window: Other\.SoH\. Work from that design; nothing from the one before it carries over\./);
    expect(text).not.toContain('by hand');   // without the fix, markSeen(lastSeen) puts the old design back as seen and every part reads as a hand edit
    const after = await tool('get_part', { id: 1 }); expect(after.ok && after.result.text).not.toMatch(/^The user opened/);
  });
  it('a tool that waits before applying is refused when the user opens another design meanwhile, and nothing lands on either', async () => {
    const p = tool('import_mesh', { path: cubeObj, ...IMPORT }); await settle();                       // the handler waits on its file read
    page({ id: 2, type: 'open', bytes: other }); const n = steps().length;
    gate.open(); await settle(); const r = await p;
    expect(r.ok).toBe(false);
    expect(!r.ok && r.error).toContain('The user opened another design in this window, so nothing was done. Call get_design_summary to see it. The design open now is Other.');
    expect(!r.ok && r.error).not.toContain('went with the design that was open before');
    expect(!r.ok && r.error).not.toContain('The user opened another design in this window:');
    expect(steps().length).toBe(n); expect(unpacked(await snap())).toEqual(unpacked(other));
    const next = await tool('get_part', { id: 1 }); expect(next.ok && next.result.text).not.toMatch(/The user opened another design/);
  });
  it('a drag that starts while the baseline is checked holds the call, and no check runs during it', async () => {
    hold(); page({ id: 2, type: 'edit', label: 'Drag', edits: [moveHull], check: false });           // version 2, no check
    const p = tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' }); await settle();       // its baseline check of version 2 is held
    page({ type: 'busy', on: true }); page({ id: 3, type: 'edit', label: 'Drag', edits: [moveHull], check: false });
    const sent = jobsSent; release(); await settle();
    expect(steps().filter((s) => s.by === 'claude')).toEqual([]); expect(jobsSent).toBe(sent); expect(states().at(-1)).toBe('waiting');
    page({ type: 'busy', on: false }); for (let i = 0; i < 3; i++) { release(); await settle(); }
    expect((await p).ok).toBe(true); expect(steps().map((s) => s.by)).toEqual(['user', 'user', 'claude']);
  });
  it("a check worker replaced while the baseline is out: the existing problems are not counted as Claude's", async () => {
    hold(); page({ id: 2, type: 'edit', label: 'Drag', edits: [moveHull], check: false });
    const p = tool('apply_edits', { edits: [rename], label: 'Rename' }); await settle();             // its baseline check is held
    server.setChecker(freshCheckServerPort()); await settle();
    const r = await p; expect(r.ok && r.result.delta!.added).toEqual([]);
  });
  it("a check worker replaced while the tool's own check is out: the edit stands and the next call works", async () => {
    hold(); const p = tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' }); await settle();   // the edit's own check is held
    server.setChecker(freshCheckServerPort()); await settle();
    const r = await p; expect(r.ok && r.result.text).toContain("The check didn't finish (the check worker stopped)");
    expect(steps().length).toBe(1);
    const next = await tool('get_part', { id: 2 }); expect(next.ok).toBe(true);
  });
  it('a check worker replaced during a drag runs no check until the drag ends', async () => {
    page({ type: 'busy', on: true }); page({ id: 2, type: 'edit', label: 'Drag', edits: [moveHull], check: false });
    const sent = jobsSent; server.setChecker(freshCheckServerPort()); await settle();
    expect(jobsSent).toBe(sent);
    page({ type: 'busy', on: false }); runQueue(); await settle();
    expect(checks().at(-1)!.version).toBe(2);
  });
  it('a check worker whose copy went out of step: the check says so, not that the worker stopped', async () => {
    hold(); page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] }); runQueue();              // the window's check of version 2 is out
    loseMirror("a change didn't fit"); await settle();
    const failed = posted.filter((e) => e.type === 'checksFailed');
    expect(failed.map((e) => e.type === 'checksFailed' && e.error)).toEqual(["the check worker's copy of the design went out of step, so it is being loaded again"]);
  });
  it('a read-only call whose own check waits answers about the ship it began with when the user opens another meanwhile, and says so', async () => {
    main({ type: 'meta', path: join(root, 'A.SoH') });
    hold(); page({ id: 2, type: 'edit', label: 'Drag', edits: [moveHull], check: false });           // version 2, no check
    failNextCheck('out of memory');                                                                    // the baseline fails, so the summary asks again
    const p = tool('get_design_summary', {}); await settle();                                          // its own check is held
    page({ id: 3, type: 'open', bytes: other }); main({ type: 'meta', path: join(root, 'Other.SoH') });
    for (let i = 0; i < 2; i++) { release(); await settle(); }
    const r = await p; expect(r.ok).toBe(true);
    const text = r.ok ? r.result.text : '';
    expect(text).toContain(`File: ${join(root, 'A.SoH')}, unsaved changes`);
    expect(text).toContain(OPENED_MEANWHILE);
  });
  it('a drag that starts during the baseline but has sent no step yet still holds the call', async () => {
    hold(); page({ id: 2, type: 'edit', label: 'Drag', edits: [moveHull], check: false });
    const p = tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' }); await settle();       // its baseline is held
    page({ type: 'busy', on: true }); const sent = jobsSent; release(); await settle();             // the version hasn't moved
    expect(steps().filter((s) => s.by === 'claude')).toEqual([]); expect(states().at(-1)).toBe('waiting'); expect(jobsSent).toBe(sent);
    page({ type: 'busy', on: false }); for (let i = 0; i < 3; i++) { release(); await settle(); } expect((await p).ok).toBe(true);
    expect(steps().map((s) => s.by)).toEqual(['user', 'claude']);
  });
  it('the window is never handed the same check answer twice', async () => {
    page({ type: 'busy', on: true }); page({ id: 2, type: 'edit', label: 'Drag', edits: [moveHull], check: false });
    server.setChecker(freshCheckServerPort());                                                         // asked for again once the drag ends
    page({ id: 3, type: 'edit', label: 'Drag', edits: [moveHull] });                                   // the drag's last step: its check comes due
    page({ type: 'busy', on: false }); await settle(); runQueue(); await settle();
    expect(checks().filter((c) => c.version === 3)).toHaveLength(1);
  });
  it('a design opened before the first call (the start-up one after the placeholder) is not named as another design', async () => {
    page({ id: 2, type: 'open', bytes: other }); main({ type: 'meta', path: join(root, 'Other.SoH') });
    const r = await tool('get_part', { id: 1 });
    expect(r.ok && r.result.text).not.toContain('opened another design');
  });
  it('a design opened between two calls is named in the next note', async () => {
    await tool('get_part', { id: 1 });
    page({ id: 2, type: 'open', bytes: other }); main({ type: 'meta', path: join(root, 'Other.SoH') });
    page({ id: 3, type: 'edit', label: 'Move', edits: [moveHull] });
    const r = await tool('get_part', { id: 1 });
    expect(r.ok && r.result.text).toMatch(/^The user opened another design in this window: Other\.SoH\.[^\n]*\nSince your last call the user changed the design by hand: moved part 1\./);
  });
  it('the check worker\'s mirror saves to the document\'s bytes after every step', async () => {
    // the check worker's own mirror, read through a `check` job's result: equal to api.allChecks of the document's design after each step
    for (const e of [moveHull, liftFin]) { page({ id: 20, type: 'edit', label: 'Move', edits: [e] }); runQueue(); await settle(); expect(checks().at(-1)!.result).toEqual(api.allChecks(api.loadDesign((await snap())!))); }
    page({ id: 21, type: 'undo' }); runQueue(); await settle(); expect(checks().at(-1)!.result).toEqual(api.allChecks(api.loadDesign((await snap())!)));
    expect(checks().at(-1)!.version).toBe(4);
  });
  it('a check worker that is replaced gets the design and the check is asked again', async () => {
    hold(); page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] }); runQueue();
    server.setChecker(freshCheckServerPort()); await settle();
    expect(posted.some((e) => e.type === 'checksFailed' && e.error === 'the check worker stopped')).toBe(true);
    expect(checks().at(-1)!.version).toBe(2);
    expect(checks().at(-1)!.result).toEqual(api.allChecks(mirror));
  });
  it('a tool call whose check fails says the edit was made', async () => {
    failNextCheck('out of memory');   // the edit's own check (the baseline is version 1's, already in)
    const r = await tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' });
    expect(r.ok && r.result.text).toContain("The check didn't finish (out of memory)"); expect(steps().length).toBe(1);
  });
  it('the window\'s file tools and unknown names are not run here', async () => {
    for (const n of [...APP_FILE_TOOLS, 'nope']) { const r = await tool(n, {}); expect(r.ok).toBe(false); expect(!r.ok && r.error).toContain(`There is no tool "${n}" here.`); }
    expect(DocServer.toolNames).not.toContain('open_design');
    expect(DocServer.toolNames).toContain('get_selection');
  });
  it('files outside the project are refused until allowed', async () => {
    main({ type: 'files', root, allow: [], hint: 'HINT-7f3a' });
    const r1 = await tool('import_mesh', { path: outsideObj, ...IMPORT }); expect(r1.ok).toBe(false); expect(!r1.ok && r1.error).toContain('HINT-7f3a');
    main({ type: 'files', root, allow: [outsideObj], hint: 'HINT-7f3a' });
    const r2 = await tool('import_mesh', { path: outsideObj, ...IMPORT }); expect(r2.ok || !/outside|not allowed/i.test(r2.error)).toBe(true);
  });
  it('a picture in the project folder is measured, and laid in the scene', async () => {
    main({ type: 'files', root, allow: [], hint: 'HINT-7f3a' });
    main({ type: 'meta', path: join(root, 'A.SoH') });
    const rgb = new Uint8Array(60 * 20 * 3).fill(255);
    for (let y = 5; y < 15; y++) rgb.fill(30, (y * 60 + 10) * 3, (y * 60 + 50) * 3);
    writeFileSync(join(root, 'plan.png'), encodePng(60, 20, rgb));
    const measured = await tool('measure_reference', { file: 'plan.png', line: { row: 10 }, scale: { a: [0, 0], b: [60, 0], feet: 30 } });
    expect(measured.ok && measured.result.text).toMatch(/x 50 .*40 px after the last \(20 ft\)/);
    const zoomed = await tool('measure_reference', { file: 'plan.png', zoom: [5, 0, 10, 10] });
    expect(zoomed.ok && zoomed.result.images!.length).toBe(1);
    const laid = await tool('add_or_change_reference', { file: 'plan.png', view: 'top', width_ft: 30 });
    expect(laid.ok && laid.result.text).toContain(join(root, 'references', 'plan.png'));
  });
  it('a second open drops the first document\'s listener', async () => {
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] }); const n = steps().length;
    page({ id: 3, type: 'open', bytes: sample }); expect(steps().length).toBe(n);
    page({ id: 4, type: 'edit', label: 'Move', edits: [moveHull] }); expect(steps().length).toBe(n + 1); expect(steps().at(-1)!.seq).toBe(n + 1);
  });
  it('view and busy set the session\'s view and the wait, and are not answered', () => {
    const before = posted.length; page({ type: 'view', view: { selection: { parts: [2], active: 2 }, camera } }); page({ type: 'busy', on: false });
    expect(posted.length).toBe(before); expect(sessionOf(server).view!.selection.parts).toEqual([2]);
  });
  it('meta sets the session\'s path, and reopening the same file gets it back', () => {
    main({ type: 'meta', path: join(root, 'A.SoH') }); expect(sessionOf(server).path).toBe(join(root, 'A.SoH'));
    page({ id: 5, type: 'open', bytes: sample }); expect(sessionOf(server).path).toBeNull();          // attach clears it
    main({ type: 'meta', path: join(root, 'A.SoH') }); expect(sessionOf(server).path).toBe(join(root, 'A.SoH'));   // main sends it after every accepted open (Task 6)
  });
  it("after the app's save the tools' session has no unsaved changes, until the next edit", async () => {
    main({ type: 'meta', path: join(root, 'A.SoH') });
    const fileLine = async (): Promise<string> => {
      const r = await tool('get_design_summary', {});
      return r.ok ? r.result.text.split('\n').find((l) => l.includes('A.SoH'))! : r.error;
    };
    const save = async (between: () => void = () => {}): Promise<void> => {
      page({ type: 'saveBegin', id: 90, include: [] });
      const begun = posted.filter((e) => e.type === 'saveAnswer').at(-1) as unknown as { begun: { save: number } };
      between();
      page({ type: 'saveDone', id: 91, path: join(root, 'A.SoH'), written: { save: begun.begun.save, moved: false, renamed: {}, written: {}, layers: {}, sources: {}, libraryPaths: {} } });
      await settle();
    };
    const clean = await fileLine();
    page({ id: 80, type: 'edit', label: 'Move', edits: [moveHull] });
    expect(await fileLine()).not.toBe(clean);
    await save();
    expect(await fileLine()).toBe(clean);
    // An edit made while the files were written isn't in them.
    await save(() => page({ id: 81, type: 'edit', label: 'Move', edits: [moveHull] }));
    expect(await fileLine()).not.toBe(clean);
  });
  it('with no project folder (root null) only the allowed files pass, a relative path is refused, and no folder is named', async () => {
    main({ type: 'files', root: null, allow: [], hint: 'HINT-9c1e' });
    const r1 = await tool('import_mesh', { path: outsideObj, ...IMPORT });
    expect(r1.ok).toBe(false);
    expect(!r1.ok && r1.error).toContain('HINT-9c1e');
    expect(!r1.ok && r1.error.replace(outsideObj, '')).not.toContain(root);
    const r2 = await tool('import_mesh', { path: 'cube.obj', ...IMPORT });
    expect(!r2.ok && r2.error).toMatch(/relative/);
    main({ type: 'files', root: null, allow: [outsideObj], hint: 'HINT-9c1e' });
    const r3 = await tool('import_mesh', { path: outsideObj, ...IMPORT });
    expect(r3.ok || !/allowed|outside/i.test(r3.error)).toBe(true);
  });
  it('a project folder that is gone is refused in plain words, naming no folder', async () => {
    const gone = join(outside, 'gone');
    main({ type: 'files', root: gone, allow: [], hint: 'H' });
    const r = await tool('import_mesh', { path: outsideObj, ...IMPORT });
    expect(!r.ok && r.error).toContain(TEXT.claude.projectMissing);
    expect(!r.ok && r.error.replace(outsideObj, '')).not.toContain(gone);
  });
  it('before the first files message every path is refused', async () => {
    const s = new DocServer({ post: () => {}, schedule: () => {}, now: () => 0, log: () => {} });
    const files = (s as unknown as { session: Session }).session.files;
    await expect(files.read(cubeObj)).rejects.toThrow(/no project folder/);
  });
});

describe("Claude's checks and the exact compressed figure (Surface A Task 1 fix round 2)", () => {
  /** A check worker whose answers have an old figure at 29% of its limit and a v2 one of `v2`, not exact in the quick ones, exact in the others; it records each job's flag. */
  const quickThenExact = (asked: (boolean | undefined)[], v2 = 13_900_000): api.PortLike => {
    let listener: ((m: unknown) => void) | null = null;
    const cs = new api.CheckServer({
      post: (a) => {
        const out = a.type === 'checked' && a.ok ? { ...a, result: { ...a.result, compressed: { ...a.result.compressed!, zlib: 8_000_000, v2, exact: asked[asked.length - 1] !== false } } } : a;
        void Promise.resolve().then(() => listener?.(out));
      },
      now: () => 0,
    });
    return {
      postMessage: (m) => {
        const j = structuredClone(m) as api.CheckJob;
        if (j.type === 'check') asked.push(j.exactCompressed);
        cs.handle(j);
      },
      listen: (fn) => {
        listener = fn;
        return () => {
          listener = null;
        };
      },
    };
  };

  it("a tool's check whose figure isn't exact waits for the exact check of the same version, and gives that", async () => {
    const asked: (boolean | undefined)[] = [];
    server.setChecker(quickThenExact(asked));
    await settle();
    runQueue();
    await settle();
    // An edit, and the tool's check before the window's comes due: its jobs are the only ones for the new version.
    page({ id: 30, type: 'edit', label: 'Lift the fin', edits: [liftFin] });
    asked.length = 0;
    const r = await sessionOf(server).checker!({});
    expect(r.compressed!.exact).toBe(true);
    expect(asked).toEqual([false, true]);
  });

  it("neither a tool's check nor the window's asks for the exact figure where it can't change the answer", async () => {
    const asked: (boolean | undefined)[] = [];
    server.setChecker(quickThenExact(asked, 1_000_000));
    await settle();
    runQueue();
    await settle();
    page({ id: 30, type: 'edit', label: 'Lift the fin', edits: [liftFin] });
    asked.length = 0;
    const r = await sessionOf(server).checker!({});
    expect(r.compressed!.exact).toBe(false);
    runQueue();
    await settle();
    runQueue();
    await settle();
    expect(asked).toEqual([false]);
  });
});

describe('checkedPost', () => {
  it('checks every event it posts, whatever its type, and posts it unchanged', () => {
    const whole = new Uint8Array(64);
    const sent: DocEvent[] = [];
    const seen: string[][] = [];
    const post = checkedPost((e) => sent.push(e), (where) => seen.push(where));
    const reply = { type: 'reply', id: 1, ok: true, version: 1, change: null, bytes: whole.subarray(8, 16) } as unknown as DocEvent;
    const snapshot = { type: 'snapshot', id: 2, bytes: whole.slice(0, 8), seq: 0 } as DocEvent;
    post(reply);
    post(snapshot);
    expect(sent).toEqual([reply, snapshot]);
    expect(seen).toEqual([['bytes: 8 of 64 bytes']]);
  });
});

describe('no checker past the restart limit', () => {
  it('a Claude call waiting for its check answers: its edit stands, and checks are off for this tab', async () => {
    hold();
    const p = tool('apply_edits', { edits: [liftFin], label: 'Lift the fin' });
    await settle(); runQueue(); await settle();
    expect(steps().filter((s) => s.by === 'claude')).toHaveLength(1);                     // applied; its check is held
    main({ type: 'checksUnavailable' }); runQueue(); await settle();
    const a = await p;
    expect(a.ok).toBe(true);
    expect(a.ok && a.result.text).toContain(TEXT.checks.unavailable);
    expect(api.saveDesign(mirror, 1)).toEqual(unpacked(await snap()));
    // The window's check for that version is settled as failed, with the same words.
    const failed = posted.filter((e) => e.type === 'checksFailed');
    expect(failed.at(-1)).toMatchObject({ error: TEXT.checks.unavailable });
    // Later: a page edit's check fails at once, and a tool that only checks answers at once too.
    const before = jobsSent;
    page({ id: 50, type: 'edit', label: 'Move', edits: [moveHull] }); runQueue(); await settle();
    expect(posted.filter((e) => e.type === 'checksFailed').at(-1)).toMatchObject({ error: TEXT.checks.unavailable });
    const c = await tool('check', {});
    expect(c.ok ? c.result.text : c.error).toContain(TEXT.checks.unavailable);
    expect(jobsSent).toBe(before);
  });
});

describe('previews', () => {
  type Previewed = Extract<DocEvent, { type: 'previewed' }>;
  const spy = vi.mocked(trialEdits);
  const answer = (id: number): Previewed['answer'] | undefined => posted.find((e): e is Previewed => e.type === 'previewed' && e.id === id)?.answer;
  const markNow = (): string => steps().at(-1)?.mark ?? (replyTo(1) as OkReply & { mark: string }).mark;
  /** Opens `other` (one box Hull) and gives its part id. */
  const openBox = (): number => {
    page({ id: 90, type: 'open', bytes: other });
    return api.loadDesign(other).parts[0]!.id;
  };

  it('preview runs the edits on a copy and leaves the history alone', () => {
    const id = openBox();
    const mark = (replyTo(90) as OkReply & { mark: string }).mark;
    const before = api.facesOf(api.loadDesign(other), id).reduce((n, f) => n + f.tris.length, 0);
    const n = posted.length;
    page({ type: 'preview', id: 1, mark, edits: [api.subdivideParts([id], { levels: 1, mode: 'flat' })] });
    const a = answer(1);
    expect(a?.ok).toBe(true);
    if (!a?.ok) return;
    expect(a.parts.map((p) => p.id)).toEqual([id]);
    expect(a.removed).toEqual([]);
    expect(a.triangles).toBe(4 * before);
    // Three numbers a corner, three corners a triangle: the drawn triangles are the part's after.
    expect(a.parts[0]!.positions.length).toBe(9 * 4 * before);
    expect(a.parts[0]!.normals.length).toBe(a.parts[0]!.positions.length);
    // Nothing else was posted: no step, no reply, and the history is as it was.
    expect(posted.slice(n).map((e) => e.type)).toEqual(['previewed']);
    page({ id: 91, type: 'undo' });
    expect(posted.find((e) => e.type === 'reply' && e.id === 91)).toMatchObject({ ok: true, change: null });
  });

  it("preview's triangles are the status bar's figure, the check report's count (every state of a door, a bent quad as four)", () => {
    // A door (two states, each with its mesh) and a Hull with one bent quad: the drawn count is less than the game's.
    const bent = api.box([-5, -5, -5], [5, 5, 5]).map((f, i) => (i === 0 ? { ...f, tris: f.tris.map((t, k) => (k === 1 ? t.map((v, j) => (j === 1 ? { ...v, pos: [v.pos[0] + 0.5, v.pos[1] + 0.5, v.pos[2] + 0.5] as api.Vec3 } : v)) : t)) } : f));
    const made = api.applyEdits(api.newDesign('spacecraft', 'Door'), [
      api.addPartOfType('Hull', { faces: bent }),
      api.addDoor(api.box([-1, -1, -1], [1, 1, 1])),
    ]).design;
    page({ id: 92, type: 'open', bytes: api.saveDesign(made) });
    const mark = (replyTo(92) as OkReply & { mark: string }).mark;
    const hull = made.parts[0]!.id;
    const edit = api.transformParts([hull], api.translation([0, 0, 0]));
    page({ type: 'preview', id: 1, mark, edits: [edit] });
    const a = answer(1);
    expect(a?.ok).toBe(true);
    if (!a?.ok) return;
    const after = api.applyEdits(api.loadDesign(api.saveDesign(made)), [edit]).design;
    const game = api.checkDesign(after).report!.triangleCount;
    const drawn = after.parts.reduce((n, p) => n + (api.shownFaces(after, p.id)?.faces ?? []).reduce((k, f) => k + f.tris.length, 0), 0);
    expect(game).toBeGreaterThan(drawn);
    expect(a.triangles).toBe(game);
  });

  it("a preview draws a part as the view draws it: retracted gear's stored mesh, and an icon part", () => {
    let made = api.applyEdits(api.newDesign('spacecraft', 'Gear'), [api.addPartOfType('Hull', { faces: api.box([-8, -8, -8], [8, 8, 0]) })]).design;
    made = api.applyEdit(made, api.addPartOfType('LandingGear', { faces: api.box([5, 0, 0], [6, 1, 1]) })).design;
    const gear = made.parts.at(-1)!.id;
    const p = api.getPart(made, gear)!;
    // Extended: a sphere-like many-faced mesh; stored Retracted: one small box. The designer and the view draw the box.
    const extended = Array.from({ length: 5 }, (_, i) => boxFaces([5, 20 + 2 * i, 0], [6, 21 + 2 * i, 1])).flat();
    const q = withStateMeshes(p, [{ state: api.GEAR_STATES.Extended, faces: extended }, { state: api.GEAR_STATES.Retracted, faces: boxFaces([5, 30, 0], [6, 31, 1]) }]);
    made = api.applyEdit({ ...made, parts: made.parts.map((x) => (x.id === gear ? (q as unknown as api.Part) : x)) } as api.Design, api.setPartState(gear, api.GEAR_STATES.Retracted)).design;
    made = api.applyEdit(made, api.addPartOfType('BerthCapt' as never, { at: [0, 0, 0.02], facing: [1, 0, 0] } as never)).design;
    const berth = made.parts.at(-1)!.id;
    page({ id: 93, type: 'open', bytes: api.saveDesign(made) });
    const mark = (replyTo(93) as OkReply & { mark: string }).mark;
    const move = api.transformParts([gear, berth], api.translation([0, 0, 1]));
    page({ type: 'preview', id: 1, mark, edits: [move] });
    const a = answer(1);
    expect(a?.ok).toBe(true);
    if (!a?.ok) return;
    const after = api.applyEdits(api.loadDesign(api.saveDesign(made)), [move]).design;
    const tris = (id: number): number => (viewFaces(after, id)?.faces ?? []).reduce((n, f) => n + f.tris.filter((t) => t.length === 3).length, 0);
    expect(tris(gear)).toBe(12);
    expect(a.parts.find((x) => x.id === gear)!.positions.length).toBe(9 * tris(gear));
    expect(tris(berth)).toBeGreaterThan(0);
    expect(a.parts.find((x) => x.id === berth)!.positions.length).toBe(9 * tris(berth));
  });

  it('preview answers a refusal with its suggestion, and stale for an old mark', () => {
    page({ id: 2, type: 'edit', label: 'Plate', edits: [api.addPartOfType('Hull', { faces: api.box([-2, 0, 0], [2, 0.15, 4]) })] });
    const step = steps().at(-1)!;
    const id = step.record.added[0]!;
    const bevel = api.bevelEdges(id, { edges: [{ a: [-2, 0, 4], b: [2, 0, 4] }] }, { width: 0.05 / 0.3048, profile: 'chamfer' });
    page({ type: 'preview', id: 1, mark: markNow(), edits: [bevel] });
    runQueue();
    expect(answer(1)).toEqual({ ok: false, refused: expect.stringMatching(/widest that fits/), suggest: expect.objectContaining({ op: 'bevelEdges', path: ['opts', 'width'] }), index: 0 });
    // In a list, the answer says which edit was refused.
    page({ type: 'preview', id: 2, mark: markNow(), edits: [moveHull, bevel] });
    runQueue();
    expect(answer(2)).toMatchObject({ ok: false, refused: expect.stringMatching(/^edit 2 \(bevelEdges\): /), suggest: { op: 'bevelEdges' }, index: 1 });
    // A refusal that names no value carries none.
    page({ type: 'preview', id: 3, mark: markNow(), edits: [api.deletePart(60000)] });
    runQueue();
    expect(answer(3)).toMatchObject({ ok: false, refused: expect.any(String) });
    expect('suggest' in answer(3)!).toBe(false);
    // A step later, the old mark is stale and nothing runs.
    page({ id: 3, type: 'edit', label: 'Move', edits: [moveHull] });
    spy.mockClear();
    page({ type: 'preview', id: 4, mark: 'old', edits: [moveHull] });
    runQueue();
    expect(answer(4)).toEqual({ ok: false, stale: true });
    expect(spy).not.toHaveBeenCalled();
  });

  it('a newer preview makes the waiting one stale without running it', () => {
    const id = openBox();
    const mark = (replyTo(90) as OkReply & { mark: string }).mark;
    const A = [api.subdivideParts([id], { levels: 3, mode: 'flat' })];
    const B = [api.transformParts([id], api.translation([1, 0, 0]))];
    const C = [api.transformParts([id], api.translation([2, 0, 0]))];
    spy.mockClear();
    page({ type: 'preview', id: 1, mark, edits: A });
    page({ type: 'preview', id: 2, mark, edits: B });
    page({ type: 'preview', id: 3, mark, edits: C });
    expect(answer(2)).toEqual({ ok: false, stale: true });
    expect(answer(3)).toBeUndefined();
    runQueue();
    expect(answer(1)?.ok).toBe(true);
    expect(answer(3)?.ok).toBe(true);
    expect(spy.mock.calls.map((c) => c[1])).toEqual([A, C]);
  });

  it('an open answers the waiting preview stale at once, without running it', () => {
    const id = openBox();
    const mark = (replyTo(90) as OkReply & { mark: string }).mark;
    spy.mockClear();
    page({ type: 'preview', id: 1, mark, edits: [api.subdivideParts([id], { levels: 1, mode: 'flat' })] });
    page({ type: 'preview', id: 2, mark, edits: [api.transformParts([id], api.translation([1, 0, 0]))] });
    expect(answer(2)).toBeUndefined();
    page({ id: 93, type: 'open', bytes: sample });
    expect(answer(2)).toEqual({ ok: false, stale: true });
    runQueue();
    expect(spy).toHaveBeenCalledTimes(1);
  });

  it('a preview answer owns its buffers', () => {
    // The harness's post throws (sharedViews) on any event holding views into larger buffers.
    const id = openBox();
    const mark = (replyTo(90) as OkReply & { mark: string }).mark;
    const transfers: unknown[][] = [];
    const s = new DocServer({ post: (_e, t) => void transfers.push(t ?? []), schedule: () => {}, now: () => 0, log: () => {}, sharedViews: (where) => { throw new Error(where.join('; ')); } });
    s.handle({ id: 1, type: 'open', bytes: other });
    page({ type: 'preview', id: 1, mark, edits: [api.subdivideParts([id], { levels: 1, mode: 'flat' })] });
    const a = answer(1);
    expect(a?.ok).toBe(true);
    if (!a?.ok) return;
    expect(a.parts.every((p) => p.positions.buffer.byteLength === p.positions.byteLength && p.normals.buffer.byteLength === p.normals.byteLength)).toBe(true);
    // The worker hands the buffers over (a transfer list), keeping none of them.
    const mark2 = (s as unknown as { mark(): string }).mark();
    s.handle({ type: 'preview', id: 2, mark: mark2, edits: [api.subdivideParts([id], { levels: 1, mode: 'flat' })] });
    const t = transfers.at(-1)!;
    expect(t).toHaveLength(2);
    expect(t.every((b) => b instanceof ArrayBuffer)).toBe(true);
  });
});

describe('library textures for the view', () => {
  type Textured = Extract<DocEvent, { type: 'libraryTextured' }>;
  /** A server whose posts are kept with their transfer lists. */
  const listening = (): { s: DocServer; got: { e: DocEvent; t: ArrayBuffer[] }[] } => {
    const got: { e: DocEvent; t: ArrayBuffer[] }[] = [];
    const s = new DocServer({ post: (e, t) => void got.push({ e, t: t ?? [] }), schedule: () => {}, now: () => 0, log: () => {}, sharedViews: (where) => { throw new Error(where.join('; ')); } });
    return { s, got };
  };

  it('answers a library texture with its pixels, transferred', () => {
    const { s, got } = listening();
    // Not tied to the design: asked before any open.
    s.handle({ type: 'libraryTexture', id: 1, texId: 122, maxSize: 4096 });
    const { e, t } = got.find((g) => g.e.type === 'libraryTextured')!;
    const a = (e as Textured).answer;
    expect(e).toMatchObject({ type: 'libraryTextured', id: 1 });
    expect(a.ok).toBe(true);
    if (!a.ok) return;
    const want = api.libraryTextureImage(122, api.libraryTexturePng(122)!, 4096);
    expect({ id: a.id, shownId: a.shownId, w: a.w, h: a.h, level: a.level, wrapV: a.wrapV }).toEqual({ id: 122, shownId: 122, w: want.w, h: 4096, level: 1, wrapV: 'clamp' });
    expect(Buffer.compare(Buffer.from(a.px), Buffer.from(want.px))).toBe(0);
    expect(t).toEqual([a.px.buffer]);
    expect(a.px.byteLength).toBe(a.px.buffer.byteLength);
  });

  it("answers missing when the bundle can't be read", () => {
    const { s, got } = listening();
    vi.mocked(hostFile).mockReturnValue(null);
    try {
      s.handle({ type: 'libraryTexture', id: 2, texId: 57, maxSize: 4096 });
    } finally {
      vi.mocked(hostFile).mockRestore();
    }
    expect(got.map((g) => g.e)).toEqual([{ type: 'libraryTextured', id: 2, answer: { ok: false, reason: 'missing' } }]);
    expect(got[0]!.t).toEqual([]);
  });

  it('the page may ask for one', () => {
    expect(PAGE_REQUESTS).toContain('libraryTexture');
  });
});

describe('own pictures for the view', () => {
  type Owned = Extract<DocEvent, { type: 'ownTextured' }>;
  let proj: string, away: string;
  beforeEach(() => {
    proj = mkdtempSync(join(tmpdir(), 'drydock-own-'));
    away = mkdtempSync(join(tmpdir(), 'drydock-own-away-'));
  });
  afterEach(() => {
    rmSync(proj, { recursive: true, force: true });
    rmSync(away, { recursive: true, force: true });
  });
  const PNG = new Uint8Array(encodePng(2, 2, new Uint8Array(12).fill(90)));

  /** A design with a station and a Sketch storing `stored`, opened in a server with real file access on `proj`, saved as proj/ship.SoH. */
  async function opened(stored: string): Promise<{ s: DocServer; got: { e: DocEvent; t: ArrayBuffer[] }[]; mark: string; sketch: number; station: number; d: api.Design }> {
    let d = api.newDesign('spacecraft', 'Own');
    d = api.applyEdit(d, api.addPartOfType('Hull', { faces: api.box([-8, -8, -8], [8, 8, 0]) })).design;
    d = api.applyEdit(d, api.addPartOfType('StationHelm' as never, { at: [0, 0, 0.02], facing: [0, 0, 1], size: [4, 3], up: [0, 1, 0] } as never)).design;
    const station = d.parts.at(-1)!.id;
    d = api.applyEdit(d, api.addPartOfType('Sketch' as never, { at: [3, 0, 0.02], facing: [1, 0, 0] } as never)).design;
    const sketch = d.parts.at(-1)!.id;
    // A QString: its length in bytes, then UTF-16, the high byte first.
    const suffix = Buffer.concat([Buffer.alloc(4), Buffer.from(stored, 'utf16le').swap16()]);
    suffix.writeUInt32BE(2 * stored.length);
    d = { ...d, parts: d.parts.map((p) => (p.id === sketch ? { ...p, suffix: new Uint8Array(suffix) } : p)) } as api.Design;
    const got: { e: DocEvent; t: ArrayBuffer[] }[] = [];
    const s = new DocServer({ post: (e, t) => void got.push({ e, t: t ?? [] }), schedule: () => {}, now: () => 0, log: () => {}, sharedViews: (where) => { throw new Error(where.join('; ')); } });
    s.handle({ type: 'files', root: proj, allow: [], hint: 'H' });
    s.handle({ type: 'open', id: 1, bytes: api.saveDesign(d) });
    s.handle({ type: 'meta', path: join(proj, 'ship.SoH') });
    await new Promise((r) => setTimeout(r, 0));
    const reply = got.find((g) => g.e.type === 'reply' && (g.e as { id: number }).id === 1)!.e as { mark: string };
    return { s, got, mark: reply.mark, sketch, station, d };
  }
  /** Asks for part `part`'s picture and waits for the answer. */
  async function ask(o: Awaited<ReturnType<typeof opened>>, part: number, id: number, mark = o.mark): Promise<{ a: Owned['answer']; t: ArrayBuffer[] }> {
    o.s.handle({ type: 'ownTexture', id, mark, part, iconParts: 'drydock' });
    await expect.poll(() => o.got.some((g) => g.e.type === 'ownTextured' && g.e.id === id)).toBe(true);
    const g = o.got.find((x) => x.e.type === 'ownTextured' && x.e.id === id)!;
    return { a: (g.e as Owned).answer, t: g.t };
  }
  /** Every fs call made while `fn` runs, as text, with the module's ESM bindings following the spies. */
  async function fsCalls(fn: () => Promise<unknown>): Promise<string[]> {
    const mods = [process.getBuiltinModule('node:fs'), process.getBuiltinModule('node:fs/promises')] as unknown as Record<string, unknown>[];
    const spies = mods.flatMap((m) => Object.keys(m).filter((k) => typeof m[k] === 'function' && /^(read|stat|lstat|realpath|open|access|exists)/.test(k)).map((k) => vi.spyOn(m as Record<string, (...a: unknown[]) => unknown>, k)));
    syncBuiltinESMExports();
    try {
      await fn();
      return spies.flatMap((sp) => sp.mock.calls.map((c) => c.map(String).join(' ')));
    } finally {
      for (const sp of spies) sp.mockRestore();
      syncBuiltinESMExports();
    }
  }

  it("answers a station's picture, transferred", async () => {
    const o = await opened(join(proj, 'plan.png'));
    const { a, t } = await ask(o, o.station, 10);
    expect(a.ok).toBe(true);
    if (!a.ok) return;
    expect(a.key).toBe('picture:pc_Console.bmp');
    const want = api.ownTextureImage(o.d, o.station)!;
    expect([a.w, a.h, a.wrapU, a.wrapV, a.mipmaps]).toEqual([want.w, want.h, 'clamp', 'clamp', true]);
    expect(Buffer.compare(Buffer.from(a.px), Buffer.from(want.px))).toBe(0);
    expect(t).toEqual([a.px.buffer]);
    // A copy: core's own pixels stay whole after the transfer.
    expect(a.px.buffer).not.toBe(want.px.buffer);
  });

  it('a stale mark answers stale', async () => {
    const o = await opened(join(proj, 'plan.png'));
    expect((await ask(o, o.station, 11, 'not the mark')).a).toEqual({ ok: false, reason: 'stale' });
    expect(PAGE_REQUESTS).toContain('ownTexture');
  });

  it('a sketch inside the project folder is answered', async () => {
    writeFileSync(join(proj, 'plan.png'), PNG);
    const o = await opened(join(proj, 'plan.png'));
    let a: Owned['answer'] | null = null;
    // The spies see the read (so the refusal cases below, which see none, aren't blind).
    const calls = await fsCalls(async () => void ({ a } = await ask(o, o.sketch, 12)));
    expect(a).toMatchObject({ ok: true, key: `sketch:${join(proj, 'plan.png')}`, w: 2, h: 2 });
    expect(calls.some((c) => c.includes('plan.png'))).toBe(true);
  });

  it('a sketch outside it is refused and never read', async () => {
    writeFileSync(join(away, 'plan.png'), PNG);
    const o = await opened(join(away, 'plan.png'));
    let a: Owned['answer'] | null = null;
    const calls = await fsCalls(async () => void ({ a } = await ask(o, o.sketch, 13)));
    expect(a).toMatchObject({ ok: false, reason: 'refused', sketch: true });
    expect(calls.filter((c) => c.includes(away))).toEqual([]);
  });

  it('a relative path with .. that leaves the folder is refused', async () => {
    writeFileSync(join(away, 'plan.png'), PNG);
    const o = await opened(join('..', away.split(/[\\/]/).at(-1)!, 'plan.png'));
    expect((await ask(o, o.sketch, 14)).a).toMatchObject({ ok: false, reason: 'refused' });
  });

  it('a link inside the folder that leads out is refused', async () => {
    writeFileSync(join(away, 'plan.png'), PNG);
    symlinkSync(away, join(proj, 'linked'), 'junction');
    const o = await opened(join(proj, 'linked', 'plan.png'));
    expect((await ask(o, o.sketch, 15)).a).toMatchObject({ ok: false, reason: 'refused' });
  });

  it('a UNC path is refused before the disk is touched', async () => {
    const o = await opened('\\\\host\\share\\x.png');
    let a: Owned['answer'] | null = null;
    const calls = await fsCalls(async () => void ({ a } = await ask(o, o.sketch, 16)));
    expect(a).toMatchObject({ ok: false, reason: 'refused' });
    expect(calls.filter((c) => /host/i.test(c))).toEqual([]);
  });

  it('a missing sketch answers missing; bytes that aren\'t an image answer unreadable; a file over 64 MB is refused unread', async () => {
    const o = await opened(join(proj, 'gone.png'));
    expect((await ask(o, o.sketch, 17)).a).toMatchObject({ ok: false, reason: 'missing', file: expect.stringContaining('gone.png') });
    writeFileSync(join(proj, 'notes.png'), 'not an image');
    const p = await opened(join(proj, 'notes.png'));
    expect((await ask(p, p.sketch, 18)).a).toMatchObject({ ok: false, reason: 'unreadable' });
    writeFileSync(join(proj, 'huge.png'), PNG);
    truncateSync(join(proj, 'huge.png'), 64 * 1024 * 1024 + 1);
    const q = await opened(join(proj, 'huge.png'));
    expect((await ask(q, q.sketch, 19)).a).toMatchObject({ ok: false, reason: 'tooLarge' });
  });

  it("a sketch whose stored path is gone is found by name in the design's references folder", async () => {
    mkdirSync(join(proj, 'references'));
    writeFileSync(join(proj, 'references', 'plan.png'), PNG);
    const o = await opened('D:\\Drawings that moved\\plan.png');
    expect((await ask(o, o.sketch, 20)).a).toMatchObject({ ok: true, w: 2, h: 2 });
  });

  it("a Sketch whose picture throws while being made keeps its palette and its note; another part draws the plain panel", async () => {
    writeFileSync(join(proj, 'plan.png'), PNG);
    const o = await opened(join(proj, 'plan.png'));
    const make = vi.mocked(workerApi.ownTextureImage);
    make.mockImplementationOnce(() => {
      throw new Error('broken');
    });
    expect((await ask(o, o.sketch, 21)).a).toEqual({ ok: false, reason: 'unreadable', key: `sketch:${join(proj, 'plan.png')}`, file: sketchShownFile(join(proj, 'plan.png')), sketch: true });
    make.mockImplementationOnce(() => {
      throw new Error('broken');
    });
    expect((await ask(o, o.station, 22)).a).toEqual({ ok: false, reason: 'missing' });
  });

  it('a note names the file with the home folder as ~ and a long path cut', () => {
    const home = process.platform === 'win32' ? 'C:\\Users\\Someone' : '/home/someone';
    const sep = process.platform === 'win32' ? '\\' : '/';
    expect(sketchShownFile(`${home}${sep}plans${sep}deck.png`, home)).toBe(`~${sep}plans${sep}deck.png`);
    const long = sketchShownFile(`${home}${sep}${'a'.repeat(100)}${sep}deck.png`, home);
    expect(long.length).toBe(60);
    expect(long.endsWith(`${sep}deck.png`)).toBe(true);
    expect(long).not.toContain('Someone');
  });
});

describe('held imports (File › Import)', () => {
  type Reported = Extract<DocEvent, { type: 'importReported' }>;
  type Previewed = Extract<DocEvent, { type: 'previewed' }>;
  const reported = (id: number): Reported['answer'] | undefined => posted.find((e): e is Reported => e.type === 'importReported' && e.id === id)?.answer;
  const previewed = (id: number): Previewed['answer'] | undefined => posted.find((e): e is Previewed => e.type === 'previewed' && e.id === id)?.answer;
  const markNow = (): string => steps().at(-1)?.mark ?? (replyTo(1) as OkReply & { mark: string }).mark;
  const OBJ = new TextEncoder().encode(CUBE_OBJ);
  const OPTS: api.ImportOptions = { format: 'obj', unitsToFeet: 1, upAxis: 'z', target: 'hull', offset: [100, 0, 0] };
  const held = (token: number): api.Edit => ({ op: 'importMesh', args: [{ held: token }, OPTS] }) as unknown as api.Edit;

  it("importReport answers previewImport's report from held bytes, and stale after a step", () => {
    // The bytes cross once: every later request names the token.
    page({ type: 'holdImport', id: 4, data: OBJ });
    page({ type: 'importReport', id: 1, mark: markNow(), held: 4, opts: OPTS });
    expect(reported(1)).toEqual({ ok: true, report: api.previewImport(mirror, OBJ, OPTS) });
    page({ type: 'importReport', id: 2, mark: markNow(), held: 4, opts: { ...OPTS, target: 'mesh' } });
    expect(reported(2)).toMatchObject({ ok: true, report: { triangles: 12, parts: 1 } });
    page({ type: 'preview', id: 3, mark: markNow(), edits: [held(4)] });
    runQueue();
    const a = previewed(3);
    expect(a?.ok).toBe(true);
    if (!a?.ok) return;
    expect(a.added).toHaveLength(1);
    // The preview is the file at the offset: every corner's x is 100 + the file's -4..4.
    const xs = a.parts[0]!.positions.filter((_, i) => i % 3 === 0);
    expect(Math.min(...xs)).toBe(96);
    expect(Math.max(...xs)).toBe(104);
    // A refusal is core's words.
    page({ type: 'importReport', id: 5, mark: markNow(), held: 4, opts: { ...OPTS, upAxis: 'x' } as unknown as api.ImportOptions });
    expect(reported(5)).toMatchObject({ ok: false, refused: expect.stringMatching(/upAxis/) });
    // A step later, the old mark is stale.
    const old = markNow();
    page({ id: 2, type: 'edit', label: 'Move', edits: [moveHull] });
    page({ type: 'importReport', id: 6, mark: old, held: 4, opts: OPTS });
    expect(reported(6)).toEqual({ ok: false, stale: true });
  });

  it('an edit naming the token imports the held bytes as one step; dropped, or after another open, the token is gone', () => {
    page({ type: 'holdImport', id: 7, data: OBJ });
    const before = mirror.parts.length;
    page({ id: 2, type: 'edit', label: TEXT.importer.step.hull, edits: [held(7)] });
    expect(steps()).toHaveLength(1);
    expect(steps()[0]!.undoLabel).toBe(TEXT.importer.step.hull);
    expect(mirror.parts.length).toBe(before + 1);
    const corners = mirror.parts.at(-1)!.faces.flatMap((f) => f.tris.flat().map((v) => v.pos[0]));
    expect(Math.min(...corners)).toBe(96);
    page({ type: 'dropImport', id: 7 });
    page({ type: 'importReport', id: 8, mark: markNow(), held: 7, opts: OPTS });
    expect(reported(8)).toEqual({ ok: false, refused: TEXT.importer.lost });
    page({ type: 'holdImport', id: 9, data: OBJ });
    page({ id: 93, type: 'open', bytes: sample });
    page({ type: 'importReport', id: 10, mark: (replyTo(93) as OkReply & { mark: string }).mark, held: 9, opts: OPTS });
    expect(reported(10)).toEqual({ ok: false, refused: TEXT.importer.lost });
  });
});

describe('the Surface tab (Surface A Task 5)', () => {
  type Reported = Extract<DocEvent, { type: 'paletteReported' }>;
  type Previewed = Extract<DocEvent, { type: 'imagePreviewed' }>;
  type Planned = Extract<DocEvent, { type: 'packPlanned' }>;
  const report = (id: number): Reported['answer'] | undefined => posted.find((e): e is Reported => e.type === 'paletteReported' && e.id === id)?.answer;
  const previewed = (id: number): Previewed['answer'] | undefined => posted.find((e): e is Previewed => e.type === 'imagePreviewed' && e.id === id)?.answer;
  const planned = (id: number): Planned['answer'] | undefined => posted.find((e): e is Planned => e.type === 'packPlanned' && e.id === id)?.answer;
  const markNow = (): string => steps().at(-1)?.mark ?? (replyTo(1) as OkReply & { mark: string }).mark;

  it('answers a palette report', () => {
    expect(PAGE_REQUESTS).toEqual(expect.arrayContaining(['paletteReport', 'previewImage', 'planPack']));
    page({ type: 'paletteReport', id: 1, mark: markNow() });
    const a = report(1);
    expect(a?.ok).toBe(true);
    if (!a?.ok) return;
    const want = api.paletteReport(mirror, api.EMPTY_COMPANION);
    expect(a.report.slots).toEqual(want.slots);
    expect(a.report.used).toBe(want.used);
    expect(a.report.compressed?.shownLimit).toBe(want.compressed?.shownLimit);
    // An old mark is answered stale: the page asks again with the step's.
    const old = markNow();
    page({ type: 'edit', id: 50, label: 'move', edits: [moveHull] });
    page({ type: 'paletteReport', id: 2, mark: old });
    expect(report(2)).toEqual({ ok: false, stale: true });
  });

  it('previews an image without changing the design', () => {
    const before = posted.length;
    const png = encodePng(4, 2, Uint8Array.from({ length: 24 }, (_, i) => i * 10));
    page({ type: 'previewImage', id: 3, src: png, opts: { depth: 8 } });
    const a = previewed(3);
    expect(a?.ok).toBe(true);
    if (!a?.ok) return;
    expect(a.preview.size.to).toEqual([4, 2]);
    expect(a.preview.png).toEqual(api.previewImage(png, { depth: 8 }).png);
    expect(a.preview.compressedBytes).toBeGreaterThan(0);
    // Nothing but the answer was posted: no step.
    expect(posted.slice(before).map((e) => e.type)).toEqual(['imagePreviewed']);
    page({ type: 'previewImage', id: 4, src: Uint8Array.of(1, 2, 3), opts: {} });
    expect(previewed(4)).toMatchObject({ ok: false });
  });

  it('plans a pack without changing the design', () => {
    // Two pictures on the hull, each in a slot of its own: Pack would put them on one sheet.
    const sign = (v: number): Uint8Array => encodePng(8, 4, new Uint8Array(96).fill(v));
    page({ type: 'edit', id: 60, label: 'apply', edits: [api.applyTexture([{ part: 1, faces: [0] }], { png: sign(40), name: 'A', repeats: false }, { slot: 5 })] });
    page({ type: 'edit', id: 61, label: 'apply', edits: [api.applyTexture([{ part: 1, faces: [1] }], { png: sign(200), name: 'B', repeats: false }, { slot: 6 })] });
    const before = posted.length;
    const mark = markNow();
    page({ type: 'planPack', id: 5, mark, sources: {}, opts: {} });
    const a = planned(5);
    expect(a).toMatchObject({ ok: true });
    if (!a?.ok) return;
    expect(a.plan.before.used).toBe(api.paletteReport(mirror, api.EMPTY_COMPANION).used);
    expect(a.plan).not.toHaveProperty('edits');
    expect(Array.isArray(a.plan.sheets)).toBe(true);
    expect(posted.slice(before).map((e) => e.type)).toEqual(['packPlanned']);
    expect(markNow()).toBe(mark);
    page({ type: 'planPack', id: 6, mark: 'old', sources: {}, opts: {} });
    expect(planned(6)).toEqual({ ok: false, stale: true });
  });

  // Surface B Task 4 (R22): the UV editor's islands with the figures its line reads.
  it('answers uvIslands', () => {
    type Found = Extract<DocEvent, { type: 'uvIslandsFound' }>;
    const found = (id: number): Found['answer'] | undefined => posted.find((e): e is Found => e.type === 'uvIslandsFound' && e.id === id)?.answer;
    expect(PAGE_REQUESTS).toEqual(expect.arrayContaining(['uvIslands', 'saveBegin', 'saveDone', 'saveDrop']));
    expect(PAGE_REQUESTS).not.toContain('dropSavedSources'); // the module does it with saveDone
    // A picture on face 0 of the hull: its island, the share of the picture it leaves unused, and its bytes.
    const png = encodePng(8, 4, new Uint8Array(96).fill(90));
    page({ type: 'edit', id: 70, label: 'apply', edits: [api.applyTexture([{ part: 1, faces: [0] }], { png, name: 'A', repeats: false }, { slot: 5 })] });
    const before = posted.length;
    const faces = [{ part: 1, faces: [0] }];
    page({ type: 'uvIslands', id: 7, mark: markNow(), faces, layer: 'base' });
    const a = found(7);
    expect(a).toMatchObject({ ok: true });
    if (!a?.ok) return;
    const doc = (server as unknown as { host: api.CheckHost }).host.document!;
    const want = api.uvIslands(doc.design, doc.companion, faces, 'base');
    expect(a.islands).toEqual(want);
    expect(a.waste).toBeCloseTo(1 - want.reduce((k, i) => k + i.areaUv, 0), 9);
    const row = api.paletteReport(doc.design, doc.companion).textures.find((t) => t.place?.slot === 5)!;
    expect(a.bytes).toBe(row.bytes);
    expect(a.bytes).toBeGreaterThan(0);
    // Nothing but the answer: no step. The Effects layer has no waste; an old mark is stale.
    expect(posted.slice(before).map((e) => e.type)).toEqual(['uvIslandsFound']);
    page({ type: 'uvIslands', id: 8, mark: markNow(), faces, layer: 'effect' });
    expect(found(8)).toMatchObject({ ok: true, waste: null });
    page({ type: 'uvIslands', id: 9, mark: 'old', faces, layer: 'base' });
    expect(found(9)).toEqual({ ok: false, stale: true });
    page({ type: 'uvIslands', id: 10, mark: markNow(), faces: [{ part: 999 }], layer: 'base' });
    expect(found(10)).toMatchObject({ ok: false });
  });

  // The trim tab: what each strip of a texture is used for, once for a design and a texture.
  it('answers trimUse, its five arrays transferred', () => {
    const got: { e: DocEvent; t: ArrayBuffer[] }[] = [];
    const s = new DocServer({ post: (e, t) => void got.push({ e, t: t ?? [] }), schedule: () => {}, now: () => 0, log: () => {}, sharedViews: (where) => { throw new Error(where.join('; ')); } });
    s.handle({ id: 1, type: 'open', bytes: other });
    // A picture on two faces of the first part, with two strips in the notes.
    const png = encodePng(64, 64, new Uint8Array(64 * 64 * 3).fill(90));
    s.handle({ type: 'edit', id: 2, label: 'apply', edits: [api.applyTexture([{ part: 1, faces: [0, 1] }], { png, name: 'A', repeats: false }, { slot: 5 })] });
    const inner = s as unknown as { host: api.CheckHost; mark(): string };
    const id = api.surfaceOf(inner.host.document!.design, inner.host.document!.companion).textures.find((t) => t.place?.slot === 5)!.id;
    s.handle({ type: 'edit', id: 3, label: 'strips', edits: [api.setTrimBands(id, { size: [64, 64], pxPerFt: 16, bands: [{ name: 'Wall', top: 0, bottom: 32 }, { name: 'Floor', top: 32, bottom: 64 }] })] });
    const answer = (n: number) => got.find((g): g is { e: Extract<DocEvent, { type: 'trimUsed' }>; t: ArrayBuffer[] } => g.e.type === 'trimUsed' && g.e.id === n);
    expect(PAGE_REQUESTS).toContain('trimUse');
    const before = got.length;
    s.handle({ type: 'trimUse', id: 7, mark: inner.mark(), texture: id });
    const { e, t } = answer(7)!;
    expect(got.slice(before).map((g) => g.e.type)).toEqual(['trimUsed']);
    expect(e.answer.ok).toBe(true);
    if (!e.answer.ok) return;
    const { use } = e.answer;
    expect(use).toEqual(api.trimUse(inner.host.document!.design, inner.host.document!.companion, id));
    expect(use.places.map((p) => p.name)).toEqual(['Wall', 'Floor']);
    expect(t).toHaveLength(5);
    expect(new Set(t)).toEqual(new Set([use.faceRows, use.storedRows, use.edgeAt, use.edgeUv, use.edgeOf].map((a) => a.buffer)));
    s.handle({ type: 'trimUse', id: 8, mark: 'old', texture: id });
    expect(answer(8)!.e.answer).toEqual({ ok: false, stale: true });
    s.handle({ type: 'trimUse', id: 9, mark: inner.mark(), texture: 'tex-999' });
    const refused = answer(9)!.e.answer;
    expect(refused).toMatchObject({ ok: false, refused: expect.stringMatching(/^there is no texture tex-999/) });
  });

  // UI follow-up Task 6: the view's UV displays, worked out a slice at a time.
  describe('uvDisplay', () => {
    type Displayed = Extract<DocEvent, { type: 'uvDisplayed' }>;
    const displayed = (id: number): Displayed['answer'] | undefined => posted.find((e): e is Displayed => e.type === 'uvDisplayed' && e.id === id)?.answer;
    const items = [{ sel: { part: 1 }, geo: true, figs: true, seams: true }];
    const whole = (): UvDisplayUnit[][] => {
      const doc = (server as unknown as { host: api.CheckHost }).host.document!;
      const g = askedSteps(questions.uvDisplay, { design: doc.design, companion: doc.companion }, items);
      for (;;) {
        const r = g.next();
        if (r.done) return r.value;
      }
    };
    const markOf = (): string => steps().at(-1)?.mark ?? (replyTo(1) as OkReply & { mark: string }).mark;

    it('answers what the question gives, with no step, and is a page request', () => {
      expect(PAGE_REQUESTS).toContain('uvDisplay');
      const before = posted.length;
      page({ type: 'uvDisplay', id: 7, mark: markOf(), items });
      expect(displayed(7)).toBeUndefined(); // nothing runs inside the request itself
      runQueue();
      const a = displayed(7);
      expect(a).toMatchObject({ ok: true });
      if (!a?.ok) return;
      expect(a.items).toEqual(whole());
      // The texture list the figures were worked out against goes with them, for the page to compare.
      const doc = (server as unknown as { host: api.CheckHost }).host.document!;
      expect(a.sig).toBe(figsSig(doc.design, doc.companion));
      expect(a.items[0]!.length).toBeGreaterThan(0);
      expect(posted.slice(before).map((e) => e.type)).toEqual(['uvDisplayed']);
    });

    it('answers stale for an old mark, and nothing for a part the design lacks', () => {
      page({ type: 'uvDisplay', id: 8, mark: 'old', items });
      expect(displayed(8)).toEqual({ ok: false, stale: true });
      page({ type: 'uvDisplay', id: 9, mark: markOf(), items: [{ sel: { part: 999 }, geo: true, figs: true, seams: true }] });
      runQueue();
      expect(displayed(9)).toEqual({ ok: true, items: [[]], sig: expect.any(String) });
    });

    it('works in slices of DISPLAY_SLICE_MS and handles other requests between them (rule 6)', () => {
      clockStep = DISPLAY_SLICE_MS / 2 + 1;
      const before = steps().length;
      page({ type: 'uvDisplay', id: 10, mark: markOf(), items });
      expect(queue).toHaveLength(1);
      queue.shift()!(); // the first slice
      expect(displayed(10)).toBeUndefined();
      expect(queue).toHaveLength(1); // the rest waits for another turn
      // An edit arrives between slices: it is handled at once, not after the job.
      page({ id: 20, type: 'edit', label: 'Move', edits: [moveHull] });
      expect(steps().length).toBe(before + 1);
      runQueue();
      // The design moved on: the job is answered stale and stops.
      expect(displayed(10)).toEqual({ ok: false, stale: true });
    });

    it("hands every array's buffer over in the post's transfer list (the page gets them without a copy)", () => {
      const got: { e: DocEvent; t: ArrayBuffer[] }[] = [];
      const jobs: (() => void)[] = [];
      const s = new DocServer({ post: (e, t) => void got.push({ e, t: t ?? [] }), schedule: (fn) => void jobs.push(fn), now: () => 0, log: () => {} });
      s.handle({ id: 1, type: 'open', bytes: other });
      const part = api.loadDesign(other).parts[0]!.id;
      s.handle({ type: 'uvDisplay', id: 5, mark: (s as unknown as { mark(): string }).mark(), items: [{ sel: { part }, geo: true, figs: true, seams: true }] });
      while (jobs.length) jobs.shift()!();
      const sent = got.find((g) => g.e.type === 'uvDisplayed' && g.e.id === 5)!;
      const a = (sent.e as Displayed).answer;
      expect(a.ok).toBe(true);
      if (!a.ok) return;
      const all = unitBuffers(a.items);
      // Twelve arrays a mesh: its faces, three of corners and the faces' slots, four of figures, three of seams.
      expect(all.length).toBe(12 * a.items[0]!.length);
      expect(all.length).toBeGreaterThan(0);
      expect(new Set(sent.t)).toEqual(new Set(all));
    });

    it('takes the newest ask: one still running is answered stale', () => {
      clockStep = DISPLAY_SLICE_MS + 1;
      page({ type: 'uvDisplay', id: 11, mark: markOf(), items });
      queue.shift()!();
      page({ type: 'uvDisplay', id: 12, mark: markOf(), items });
      expect(displayed(11)).toEqual({ ok: false, stale: true });
      clockStep = 0;
      runQueue();
      expect(displayed(12)).toMatchObject({ ok: true });
      expect(displayed(11)).toEqual({ ok: false, stale: true });
    });
  });

  // Surface B Task 5: what Atlas into One Sheet would do, with a thumbnail of its sheet and no step.
  it('answers planAtlas with a thumbnail of the sheet', () => {
    type Planned = Extract<DocEvent, { type: 'atlasPlanned' }>;
    const planned = (id: number): Planned['answer'] | undefined => posted.find((e): e is Planned => e.type === 'atlasPlanned' && e.id === id)?.answer;
    expect(PAGE_REQUESTS).toEqual(expect.arrayContaining(['planAtlas']));
    // Two pictures on two faces of the hull, on two slots.
    page({ type: 'edit', id: 71, label: 'a', edits: [api.applyTexture([{ part: 1, faces: [0] }], { png: encodePng(8, 4, new Uint8Array(96).fill(90)), name: 'A', repeats: false }, { slot: 5 })] });
    page({ type: 'edit', id: 72, label: 'b', edits: [api.applyTexture([{ part: 1, faces: [1] }], { png: encodePng(8, 4, new Uint8Array(96).fill(30)), name: 'B', repeats: false }, { slot: 6 })] });
    const before = posted.length;
    const target = [{ part: 1, faces: [0, 1] }];
    page({ type: 'planAtlas', id: 11, mark: markNow(), target, sources: {}, opts: {} });
    const a = planned(11);
    expect(a).toMatchObject({ ok: true });
    if (!a?.ok) return;
    const doc = (server as unknown as { host: api.CheckHost }).host.document!;
    const { png, ...want } = workerApi.planAtlas(doc.design as never, doc.companion as never, target);
    expect(a.plan).toMatchObject(want);
    expect('png' in a.plan).toBe(false);
    // The thumbnail: a PNG no larger than ATLAS_THUMB_PX a side, the sheet's own when it is smaller.
    const [tw, th] = api.pngSize(a.plan.thumb);
    const [sw, sh] = api.pngSize(png);
    expect(Math.max(tw, th)).toBeLessThanOrEqual(ATLAS_THUMB_PX);
    expect([tw, th]).toEqual(Math.max(sw, sh) <= ATLAS_THUMB_PX ? [sw, sh] : [tw, th]);
    // No step; an old mark is stale; a refusal is core's.
    expect(posted.slice(before).map((e) => e.type)).toEqual(['atlasPlanned']);
    page({ type: 'planAtlas', id: 12, mark: 'old', target, sources: {}, opts: {} });
    expect(planned(12)).toEqual({ ok: false, stale: true });
    page({ type: 'planAtlas', id: 13, mark: markNow(), target: { textures: ['tex-99'] }, sources: {}, opts: {} });
    expect(planned(13)).toMatchObject({ ok: false });
  });

  // Surface B Task 4 (R32): the recovery copy's companion keeps the texture list's unsaved images, so a crash before the
  // save loses no relaid pixels; reading it back restores them for the next save.
  it("the recovery copy's companion keeps the unsaved images", async () => {
    const png = Buffer.from(encodePng(8, 4, new Uint8Array(96).fill(90))).toString('base64');
    const c = api.readCompanion(JSON.stringify({ drydock: 1, surface: { textures: [], pins: [0, 1], repeatSize: null, unsaved: { 'textures/a-relaid-1.png': png } } }), { unsaved: true }).companion;
    page({ id: 94, type: 'open', bytes: sample, companionText: api.writeCompanion(c, { unsaved: true, recovery: true }), trustUnsaved: true });
    server.handle({ type: 'snapshot', id: 77 });
    const ev = posted.filter((e): e is Extract<DocEvent, { type: 'snapshot' }> => e.type === 'snapshot' && e.id === 77).at(-1)!;
    expect(api.readCompanion(ev.companionText!, { unsaved: true }).companion.surface!.unsaved).toEqual({ 'textures/a-relaid-1.png': png });
    // Nothing was left out of this copy, so the snapshot says nothing of it.
    expect(ev.companionLeftOut).toBeUndefined();
  });

  it('a snapshot says when its copy leaves out a texture list that was kept as read, and the design still saves it', () => {
    const text = JSON.stringify({ drydock: 1, surface: { textures: 'not a list', junk: 'x'.repeat(40) } });
    page({ id: 95, type: 'open', bytes: sample, companionText: text });
    server.handle({ type: 'snapshot', id: 78 });
    const ev = posted.filter((e): e is Extract<DocEvent, { type: 'snapshot' }> => e.type === 'snapshot' && e.id === 78).at(-1)!;
    expect(ev.companionLeftOut).toEqual(['textures']);
    expect(ev.companionText).not.toContain('junk');
    // An ordinary save of the same companion writes it back as it was read.
    const doc = (server as unknown as { host: api.CheckHost }).host.document!;
    expect(api.writeCompanion(doc.companion)).toContain('junk');
  });

  it('a snapshot that throws is answered with why, and the worker goes on', () => {
    page({ id: 98, type: 'open', bytes: sample });
    const doc = (server as unknown as { host: api.CheckHost }).host.document!;
    const save = vi.spyOn(doc as unknown as { handle: unknown }, 'handle', 'get').mockImplementation(() => { throw new RangeError('Invalid string length'); });
    expect(() => server.handle({ type: 'snapshot', id: 79 })).not.toThrow();
    const of = (id: number): Extract<DocEvent, { type: 'snapshot' }>[] => posted.filter((e): e is Extract<DocEvent, { type: 'snapshot' }> => e.type === 'snapshot' && e.id === id);
    expect(of(79)).toEqual([{ type: 'snapshot', id: 79, bytes: null, seq: expect.any(Number), failed: 'Invalid string length' }]);
    save.mockRestore();
    server.handle({ type: 'snapshot', id: 80 });
    expect(of(80)[0]!.bytes).toBeInstanceOf(Uint8Array);
  });

  it('the copy of the page, which a new worker is opened from, keeps a texture list kept as read', () => {
    const text = JSON.stringify({ drydock: 1, surface: { textures: 'not a list', junk: 'x'.repeat(40) } });
    page({ id: 96, type: 'open', bytes: sample, companionText: text });
    const plane = api.newReferencePlane(mirror, api.EMPTY_COMPANION, 'references/side.png', 'left', 1);
    page({ id: 97, type: 'companionEdit', edit: api.setReference(plane) });
    const whole = posted.filter((e) => e.type === 'whole').at(-1)!;
    const at = op('mirror.load', { file: whole.file, sections: whole.sections, pixels: whole.pixels, images: whole.images });
    const now = op('mirror.patch', { on: { design: at.design, companion: at.companion }, sent: steps().at(-1)!.data! });
    expect(api.writeCompanion(now.companion)).toContain('junk');
    expect(api.writeCompanion(now.companion)).toContain('references/side.png');
  });
});

// The tall plates (ids 122 to 128) had no name in the texture list, so a design holding one couldn't be saved after a
// Surface edit: the edit was answered ok, its step never posted, and the save and the recovery copy failed.
describe('a design with a library texture from 122 to 128 (Surface C Task 13, C1)', () => {
  type Snapshot = Extract<DocEvent, { type: 'snapshot' }>;
  const IDS = [122, 123, 124, 125, 126, 127, 128] as const;
  /** A hull whose faces show library texture `id` on slot 5, in a file with no texture list. */
  const plated = (id: number): api.Design => {
    const d = api.applyEdits(api.newDesign('spacecraft', 'Plates'), [api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [8, 6, 4]) }), api.setPaletteSlot(5, { texLibId: id, image: null, imageName: null })]).design;
    return api.applyEdit(d, api.setFaceAttributes(1, [0, 1, 2], { texIndex: 5 })).design;
  };
  const openWith = (id: number, d: api.Design, companionText?: string): void => {
    page({ id, type: 'open', bytes: api.saveDesign(d), ...(companionText === undefined ? {} : { companionText }) });
    expect(replyTo(id)).toBeDefined();
    mirror = api.loadDesign(api.saveDesign(d));
  };
  /** The edit is answered ok, its step is posted, and the save and the recovery copy hold `name` and open again. */
  const kept = (id: number, run: () => void, name: string): void => {
    const before = steps().length;
    run();
    expect(replyTo(id)).toBeDefined();
    expect(steps()).toHaveLength(before + 1);
    expect(JSON.stringify(steps().at(-1)!.data!.sections)).toContain(name);
    page({ id: id + 1, type: 'save' });
    const saved = replyTo(id + 1) as OkReply & { bytes: Uint8Array; companionText: string | null };
    expect(saved, 'the save').toBeDefined();
    server.handle({ type: 'snapshot', id: id + 2 });
    const copy = posted.find((e): e is Snapshot => e.type === 'snapshot' && e.id === id + 2)!;
    for (const [what, bytes, text] of [['save', saved.bytes, saved.companionText], ['recovery copy', copy.bytes, copy.companionText]] as const) {
      expect(api.saveDesign(api.loadDesign(bytes!)), what).toEqual(api.saveDesign(mirror));
      const read = api.readCompanion(text!);
      expect(read.warnings, what).toEqual([]);
      expect(read.companion.surface!.textures.some((t) => t.name === name), what).toBe(true);
    }
    // Reopened from what was saved, and edited again.
    page({ id: id + 3, type: 'open', bytes: saved.bytes, companionText: saved.companionText! });
    expect(replyTo(id + 3)).toBeDefined();
    mirror = api.loadDesign(saved.bytes);
    page({ id: id + 4, type: 'edit', label: 'Pin slot', edits: [api.pinSlot(7, true)] });
    expect(replyTo(id + 4)).toBeDefined();
    expect(steps()).toHaveLength(before + 2);
  };

  it.each(IDS)('%i with no texture list: a pinned slot is posted, saved, copied for recovery and opens again', (lib) => {
    openWith(200, plated(lib));
    kept(210, () => page({ id: 210, type: 'edit', label: 'Pin slot', edits: [api.pinSlot(3, true)] }), api.TEXTURE_LIBRARY[lib]!.name);
  });

  it('a pin, its undo and another edit on such a design all reach the page, and it saves', () => {
    openWith(220, plated(123));
    const n = steps().length;
    page({ id: 221, type: 'edit', label: 'Pin slot', edits: [api.pinSlot(3, true)] });
    page({ id: 222, type: 'undo' });
    expect(steps()).toHaveLength(n + 2);
    kept(230, () => page({ id: 230, type: 'edit', label: 'Pin slot', edits: [api.pinSlot(4, true)] }), api.TEXTURE_LIBRARY[123]!.name);
  });

  it('a part showing one, pasted into a design that has a texture list, is posted, saved, copied for recovery and opens again', () => {
    const clip = api.clipOf(plated(125), [1]);
    const plain = api.applyEdit(api.newDesign('spacecraft', 'Plain'), api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [8, 6, 4]) })).design;
    const list = api.writeCompanion({ ...api.EMPTY_COMPANION, surface: api.surfaceOf(plain, api.EMPTY_COMPANION) } as api.Companion);
    openWith(240, plain, list);
    kept(250, () => page({ id: 250, type: 'edit', label: 'Paste', edits: [api.pasteParts(clip, api.translation([20, 0, 0]))] }), api.TEXTURE_LIBRARY[125]!.name);
  });
});

// A sketch's step is named by what happened to it, which is known only once its edit has run (commandOfCompanionEdit).
describe("a sketch step's name, through the worker", () => {
  it('draw, erase, hide, lock and their undos are named for what they do, in Undo, Redo and the history', async () => {
    const A = [[0, 0, 0], [1, 1, 1]], B = [[2, 2, 2], [3, 3, 3]];
    const sketch = (strokes: unknown, o: object = {}): api.CompanionEdit => api.setSketch({ id: 'sketch-1', on: 'world', strokes, hidden: false, locked: false, ...o } as never);
    const edits: [string, api.CompanionEdit][] = [
      ['Draw sketch', sketch([A])],
      ['Draw sketch', sketch([A, B])],
      ['Erase sketch', sketch([A])],
      ['Hide sketch', sketch([A], { hidden: true })],
      ['Show sketch', sketch([A])],
      ['Lock sketch', sketch([A], { locked: true })],
    ];
    edits.forEach(([name, edit], i) => {
      page({ id: 400 + i, type: 'companionEdit', edit });
      expect(replyTo(400 + i), name).toBeDefined();
      expect(steps().at(-1)!.undoLabel, name).toBe(name);
    });
    page({ type: 'history', id: 450 });
    expect(posted.find((e) => e.type === 'historyList' && e.id === 450)).toMatchObject({ steps: edits.map(([label]) => ({ label, by: 'user' })), at: edits.length });
    for (let i = edits.length - 1; i >= 0; i--) {
      page({ id: 500 + i, type: 'undo' });
      expect(steps().at(-1)!.redoLabel).toBe(edits[i]![0]);
      expect(steps().at(-1)!.undoLabel).toBe(i ? edits[i - 1]![0] : null);
    }
    edits.forEach(([name], i) => {
      page({ id: 600 + i, type: 'redo' });
      expect(steps().at(-1)!.undoLabel, name).toBe(name);
    });
  });
});

// Last, as drawing leaves the game's textures in the core, which 'answers missing' above needs without them.
describe('another ship opened in the middle of a call', () => {
  it("a picture goes into the folder of the ship the call began with when the user opens another in the middle of it, and the answer names both", async () => {
    main({ type: 'meta', path: join(root, 'a', 'A.SoH') });
    hold(); page({ id: 2, type: 'edit', label: 'Drag', edits: [moveHull], check: false });           // version 2, no check
    failNextCheck('out of memory');                                                                    // the baseline fails, so the picture's problems ask again
    const p = tool('render_view', { view: 'top', size: 64, look: 'form', overlays: ['problems'], save: 'renders/top.png' }); await settle();
    page({ id: 3, type: 'open', bytes: other }); main({ type: 'meta', path: join(root, 'b', 'Other.SoH') });
    for (let i = 0; i < 2; i++) { release(); await settle(); }
    const r = await p; expect(!r.ok && r.error).toBe(false);
    const at = join(root, 'a', 'renders', 'top.png');
    expect(r.ok && r.result.text).toContain(at);
    expect(r.ok && r.result.text).toContain(OPENED_MEANWHILE);
    expect([existsSync(at), existsSync(join(root, 'b'))]).toEqual([true, false]);
    // The next call is about the ship open now, and starts with that.
    const next = await tool('get_part', { id: 1 });
    expect(next.ok && next.result.text).toMatch(/^The user opened another design in this window: Other\.SoH\./);
  });
});

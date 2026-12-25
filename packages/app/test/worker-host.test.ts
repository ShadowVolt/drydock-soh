// SPDX-License-Identifier: MIT
// The page's view of the worker's document: a WindowDoc over a DocServer and a CheckServer in this thread.
import * as api from '@drydock-soh/core/api';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DocumentSession } from '../src/renderer/document';
import { topologyOfPart } from '../src/renderer/model/edit-selection';
import { TEXT } from '../src/shared/text';
import { FakeBridge } from './helpers/bridge';
import { loopDoc, loopHost, settle, type LoopDoc } from './helpers/loop-host';
import { unpackTopology } from '../src/shared/packed-topology';
import { sampleBytes } from './helpers/sample';
import { unpacked } from './helpers/worker-core';

const move = api.transformParts([1], api.translation([1, 0, 0]));
/**
 * An edit that only adds problems, so its undo adds none. The brief's "fin into the hull" (and Task 5's finAway) moves
 * the fin, whose mesh-outside-hull key carries its corner: the undo would bring that problem back as new.
 */
const farHull = api.addPartOfType('Hull', { faces: api.box([100000, -1, -1], [100002, 1, 1]) });
const pngBytes = (): Uint8Array => new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 73, 72, 68, 82]);

/** The 3D cursor as the worker's document has it. */
const workerCursor = (doc: LoopDoc): api.Vec3 => (doc.server.raw as unknown as { host: api.CheckHost }).host.document!.cursor;

let bridge: FakeBridge;
let messages: string[];
beforeEach(() => {
  bridge = new FakeBridge();
  bridge.files.set('a.SoH', sampleBytes());
  messages = [];
});

describe('the page follows the worker', () => {
  it('an edit, an undo and a redo show in the page\'s design', async () => {
    const h = await loopHost(sampleBytes()); const before = h.design; const file = api.saveDesign(before);
    expect(await h.edit('Move', [api.transformParts([1], api.translation([1, 0, 0]))])).toEqual({ kind: 'parts', added: [], removed: [], changed: [1] });
    expect(h.design).not.toBe(before); expect(h.design.parts[1]).toBe(before.parts[1]); expect(h.undoLabel).toBe('Move');
    await h.undo(); expect(api.saveDesign(h.design)).toEqual(file); expect(h.redoLabel).toBe('Move');
    expect(await h.redo()).toEqual({ kind: 'parts', added: [], removed: [], changed: [1] }); expect(h.undoLabel).toBe('Move');
  });

  it('a refused edit rejects with core\'s message and changes nothing', async () => {
    const h = await loopHost(sampleBytes()); const before = h.design; const mark = h.mark;
    await expect(h.edit('Bad', [api.deletePart(999)])).rejects.toThrow(/999/);
    expect(h.design).toBe(before); expect(h.mark).toBe(mark); expect(h.undoLabel).toBeNull();
  });

  it('a preview comes back through the page port with buffers of its own, changes nothing, and is stale once the host is retired', async () => {
    // The loop host's post throws on any event holding views into larger buffers.
    const doc = loopDoc();
    const { host: h } = await doc.open(sampleBytes(), null);
    const added = await h.edit('Plate', [api.addPartOfType('Hull', { faces: api.box([-2, 0, 0], [2, 0.15, 4]) })]);
    const id = added!.kind === 'parts' ? added!.added[0]! : -1;
    const mark = h.mark; const design = h.design;
    const a = await h.preview([api.subdivideParts([id], { levels: 1, mode: 'flat' })]);
    expect(a.ok).toBe(true);
    if (!a.ok) return;
    expect(a.parts.map((p) => p.id)).toEqual([id]);
    expect(a.parts[0]!.positions).toBeInstanceOf(Float32Array);
    expect(a.parts[0]!.positions.buffer.byteLength).toBe(a.parts[0]!.positions.byteLength);
    expect(h.mark).toBe(mark); expect(h.design).toBe(design); expect(h.undoLabel).toBe('Plate');
    // The refusal keeps its suggestion through the port.
    const bevel = api.bevelEdges(id, { edges: [{ a: [-2, 0, 4], b: [2, 0, 4] }] }, { width: 0.05 / 0.3048, profile: 'chamfer' });
    expect(await h.preview([bevel])).toMatchObject({ ok: false, suggest: { op: 'bevelEdges', path: ['opts', 'width'] } });
    await doc.open(sampleBytes(), null);
    expect(await h.preview([bevel])).toEqual({ ok: false, stale: true });
  });

  it("the UV displays' answer comes back through the page port in buffers of their own, and is stale after a step or once the host is retired (Task 6)", async () => {
    const doc = loopDoc();
    const { host: h } = await doc.open(sampleBytes(), null);
    const items = [{ sel: { part: 1 }, geo: true, figs: true, seams: true }];
    const a = await h.uvDisplay(items);
    expect(a.ok).toBe(true);
    if (!a.ok) return;
    const u = a.items[0]![0]!;
    expect(u.geo!.pos).toBeInstanceOf(Float32Array);
    expect(u.geo!.pos.buffer.byteLength).toBe(u.geo!.pos.byteLength);
    expect(u.figs!.px.buffer.byteLength).toBe(u.figs!.px.byteLength);
    expect(u.faces.length).toBe(api.facesOf(h.design, 1).filter((f) => f.tris.length).length);
    const asked = h.uvDisplay(items);
    await h.edit('Move', [move]);
    expect(await asked).toEqual({ ok: false, stale: true });
    await doc.open(sampleBytes(), null);
    expect(await h.uvDisplay(items)).toEqual({ ok: false, stale: true });
  });

  it("a texture's use comes back through the page port in buffers of their own, and is stale after a step or once the host is retired", async () => {
    const doc = loopDoc();
    const { host: h } = await doc.open(sampleBytes(), null);
    const { id } = api.surfaceOf(h.design, h.companion).textures.find((t) => api.facesWhere(h.design, h.companion, { texture: t.id }).length)!;
    const a = await h.trimUse(id);
    expect(a.ok).toBe(true);
    if (!a.ok) return;
    expect(a.use.faceRows).toBeInstanceOf(Int32Array);
    expect(a.use.faces).toBeGreaterThan(0);
    for (const x of [a.use.faceRows, a.use.storedRows, a.use.edgeAt, a.use.edgeUv, a.use.edgeOf]) expect(x.buffer.byteLength).toBe(x.byteLength);
    expect(await h.trimUse('tex-999')).toMatchObject({ ok: false, refused: expect.stringContaining('tex-999') });
    const asked = h.trimUse(id);
    await h.edit('Move', [move]);
    expect(await asked).toEqual({ ok: false, stale: true });
    await doc.open(sampleBytes(), null);
    expect(await h.trimUse(id)).toEqual({ ok: false, stale: true });
  });

  it('a held import: report, preview and edit by token through the page port, one step; stale once the host is retired', async () => {
    const doc = loopDoc();
    const { host: h } = await doc.open(sampleBytes(), null);
    const obj = new TextEncoder().encode(['v 0 0 0', 'v 1 0 0', 'v 0 1 0', 'f 1 2 3'].join('\n'));
    const opts: api.ImportOptions = { format: 'obj', unitsToFeet: 1, upAxis: 'z', target: 'mesh', offset: [50, 0, 0] };
    const token = h.holdImport(obj);
    expect(await h.importReport(token, opts)).toEqual({ ok: true, report: api.previewImport(h.design, obj, opts) });
    const edits = [{ op: 'importMesh', args: [{ held: token }, opts] }] as unknown as api.Edit[];
    const p = await h.preview(edits);
    expect(p.ok && p.added.length).toBe(1);
    const before = h.design.parts.length;
    const change = await h.edit(TEXT.importer.step.mesh, edits);
    expect(change).toMatchObject({ kind: 'parts', removed: [], changed: [] });
    expect(h.design.parts.length).toBe(before + 1);
    expect(h.undoLabel).toBe(TEXT.importer.step.mesh);
    expect(Math.min(...h.design.parts.at(-1)!.faces.flatMap((f) => f.tris.flat().map((v) => v.pos[0])))).toBe(50);
    h.dropImport(token);
    expect(await h.importReport(token, opts)).toEqual({ ok: false, refused: TEXT.importer.lost });
    await doc.open(sampleBytes(), null);
    expect(await h.importReport(token, opts)).toEqual({ ok: false, stale: true });
    expect(h.holdImport(obj)).toBe(-1);
  });

  it("history comes back through the page port with each step's owner and `at`; null once the worker is lost or the host retired", async () => {
    const doc = loopDoc();
    const { host: h } = await doc.open(sampleBytes(), null);
    expect(await h.history()).toEqual({ steps: [], at: 0 });
    await h.edit('Move', [move]);
    await doc.server.tool('apply_edits', { edits: [farHull], label: 'Far hull' });
    await settle();
    await h.undo();
    expect(await h.history()).toEqual({ steps: [{ label: 'Move', by: 'user' }, { label: 'Far hull', by: 'claude' }], at: 1 });
    doc.holdPage();
    const waiting = h.history();
    doc.loseWorker('out of memory');
    expect(await waiting).toBeNull();
    await settle();
    const { host: next } = await doc.open(sampleBytes(), null);
    expect(await h.history()).toBeNull();
    expect(await next.history()).toEqual({ steps: [], at: 0 });
  });

  it('libraryTexture answers stale when the worker is lost first', async () => {
    const doc = loopDoc();
    const { host: h } = await doc.open(sampleBytes(), null);
    const a = await h.libraryTexture(57, 64);
    expect(a.ok && { shownId: a.shownId, fits: a.w <= 64 && a.h <= 64 }).toEqual({ shownId: 57, fits: true });
    doc.holdPage();
    const waiting = h.libraryTexture(60, 64);
    doc.loseWorker('out of memory');
    expect(await waiting).toEqual({ ok: false, reason: 'stale' });
    await settle();
    expect(await h.libraryTexture(60, 64)).toEqual({ ok: false, reason: 'stale' });
  });

  it('a preview waiting when the worker is lost is answered stale, and an edit waiting with it still gets its own reply', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null);
    doc.holdPage();
    const e = h.edit('Move', [move]);
    const p = h.preview([move]);
    // Main answers a preview it can't run as `previewed`, stale; ids 1 to 5 cover both counters' ids, and the edit waits on.
    for (let id = 1; id <= 5; id++) doc.inject({ type: 'previewed', id, answer: { ok: false, stale: true } });
    expect(await p).toEqual({ ok: false, stale: true });
    doc.releasePage();
    expect(await e).toEqual({ kind: 'parts', added: [], removed: [], changed: [1] }); expect(h.undoLabel).toBe('Move');
    // A preview waiting when the worker goes settles as stale too.
    doc.holdPage(); const q = h.preview([move]); doc.loseWorker('out of memory');
    expect(await q).toEqual({ ok: false, stale: true });
  });

  it('a refused edit that names a value that builds rejects with it as data, unchanged', async () => {
    // Oracle: a 5 cm chamfer of a 0.15 ft plate's top-front edge is too wide; core names the widest that fits as its
    // suggest (core hull-suggest.test.ts), and the page gets the same through the worker.
    const h = await loopHost(sampleBytes());
    const added = await h.edit('Plate', [api.addPartOfType('Hull', { faces: api.box([-2, 0, 0], [2, 0.15, 4]) })]);
    const id = added!.kind === 'parts' ? added!.added[0]! : -1;
    const bevel = api.bevelEdges(id, { edges: [{ a: [-2, 0, 4], b: [2, 0, 4] }] }, { width: 0.05 / 0.3048, profile: 'chamfer' });
    let want: api.Suggestion | undefined;
    try {
      api.applyEdit(h.design, bevel);
    } catch (e) {
      want = (e as { suggest?: api.Suggestion }).suggest;
    }
    expect(want).toMatchObject({ op: 'bevelEdges', path: ['opts', 'width'] });
    await expect(h.edit('Bevel', [bevel])).rejects.toMatchObject({ suggest: want });
  });

  it('Claude\'s step reaches the page as a change by claude, with what it says', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null); const seen: unknown[][] = []; h.onChange((e, by, said) => seen.push([e, by, said]));
    await doc.server.tool('apply_edits', { edits: [api.transformParts([2], api.translation([0, 0, 2]))], label: 'Lift the fin' });
    expect(seen).toEqual([[{ kind: 'parts', added: [], removed: [], changed: [2] }, 'claude', 'Claude, apply_edits: 1 part changed']]);
    expect(h.undoLabel).toBe('Lift the fin');
  });

  it('amend answers stale after Claude\'s step', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null);
    const cube = (size: number): api.Edit => api.addPartOfType('Hull', { faces: api.box([50, 0, 0], [50 + size, size, size]) });
    expect(h.lastVersion).toBeNull();
    const added = await h.edit('Add Cube', [cube(2)]);
    const v = h.lastVersion!;
    expect(typeof v).toBe('number');
    expect(h.lastStepVersion).toBe(v);
    const parts = h.design.parts.length;
    // At its own version the amend replaces the step: one more version, the same part count, the new label.
    const amended = await h.amend(v, 'Add Cube 4', [cube(4)]);
    expect(amended).toMatchObject({ kind: 'parts', added: [], removed: [], changed: (added as unknown as { added: number[] }).added });
    expect(h.lastVersion).toBe(v + 1);
    expect(h.lastStepVersion).toBe(v + 1);
    expect(h.design.parts).toHaveLength(parts);
    expect(h.undoLabel).toBe('Add Cube 4');
    const last = h.lastVersion!;
    // Claude's step: the amend is stale, rejected by no one, and changes nothing.
    await doc.server.tool('apply_edits', { edits: [api.transformParts([2], api.translation([0, 0, 2]))], label: 'Lift the fin' });
    expect(h.lastStepVersion).toBe(last + 1);
    const design = h.design;
    expect(await h.amend(last, 'Add Cube 5', [cube(5)])).toBe('stale');
    expect(h.design).toBe(design); expect(h.undoLabel).toBe('Lift the fin');
    expect(h.lastVersion).toBe(last);
    // Core's own refusal rejects as an edit's does, and leaves the step.
    await h.edit('Add Cube', [cube(2)]);
    await expect(h.amend(h.lastVersion!, 'Bad', [api.deletePart(999)])).rejects.toThrow(/999/);
    expect(h.undoLabel).toBe('Add Cube');
  });

  it('after Claude\'s step the list updates, then settles on its result', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null); await settle(); doc.checker.hold();
    const p = doc.server.tool('apply_edits', { edits: [api.transformParts([2], api.translation([0, 0, 2]))], label: 'Lift the fin' });
    await settle(); expect(h.checks.updating).toBe(true);                     // the step's version reached the client, its check is held
    for (let i = 0; i < 3; i++) { doc.checker.release(); await settle(); } await p;
    expect(h.checks.updating).toBe(false); expect(h.checks.result).toEqual(api.allChecks(h.design));   // without noteVersion it would stay "updating"
  });

  it('with edit mode open on a part, each step that changes it brings its welded view from the worker (review I-5)', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null);
    h.tell({ type: 'editing', part: 1 });
    await h.edit('Move', [move]);
    expect(h.weld?.part).toBe(1);
    expect(unpackTopology(h.weld!)).toEqual(topologyOfPart(h.design, 1, [...api.shownFaces(h.design, 1)!.faces]));
    // Claude's step on the part, and an undo, bring theirs too
    await doc.server.tool('apply_edits', { edits: [api.transformParts([1], api.translation([0, 2, 0]))], label: 'Slide' });
    expect(unpackTopology(h.weld!)).toEqual(topologyOfPart(h.design, 1, [...api.shownFaces(h.design, 1)!.faces]));
    await h.undo();
    expect(unpackTopology(h.weld!)).toEqual(topologyOfPart(h.design, 1, [...api.shownFaces(h.design, 1)!.faces]));
    // a step on another part brings none; nor does one after edit mode closes
    await h.edit('Lift', [api.transformParts([2], api.translation([0, 0, 2]))]);
    expect(h.weld).toBeNull();
    h.tell({ type: 'editing', part: null });
    await h.edit('Move', [move]);
    expect(h.weld).toBeNull();
  });

  it("the worker answers edit mode's loops and Select Similar on the part as core does, so the page needn't weld it (Task 10 review F-1)", async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null);
    h.tell({ type: 'editing', part: 1 });
    await h.edit('Move', [move]);
    const faces = api.shownFaces(h.design, 1)!.faces;
    const t = api.meshTopology(faces);
    const [x, y] = t.edges[0]!;
    const edge = { a: [...t.points[x]!] as api.Vec3, b: [...t.points[y]!] as api.Vec3 };
    expect(await h.pick(1, { kind: 'edgeLoop', edge })).toEqual({ ok: true, edges: api.edgeLoop(faces, edge) });
    expect(await h.pick(1, { kind: 'faceLoop', edge })).toEqual({ ok: true, faces: api.faceLoop(faces, edge) });
    expect(await h.pick(1, { kind: 'similar', seeds: [0], by: 'attributes' })).toEqual({ ok: true, faces: api.similarFaces(faces, [0], 'attributes') });
    // An edge the part lacks: core's refusal, as the page would get it
    const lost = await h.pick(1, { kind: 'edgeLoop', edge: { a: [500, 500, 500], b: [501, 500, 500] } });
    expect(lost.ok).toBe(false);
    expect('refused' in lost && lost.refused).toMatch(/can't find the edge loop/);
  });

  it('deleting the part edit mode is open on reaches the page, with no welded view', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null);
    h.tell({ type: 'editing', part: 1 });
    await doc.server.tool('delete_part', { id: 1 });
    expect(api.getPart(h.design, 1) ?? null).toBeNull();
    expect(h.weld).toBeNull();
  });

  it('a step out of order resyncs from the worker', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null); const kinds: string[] = []; h.onChange((e) => kinds.push(e.kind));
    const log = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    await h.edit('Move', [move]); doc.injectStep({ seq: 99 });   // a step whose seq skips: the page resyncs
    await settle(); expect(kinds.at(-1)).toBe('design'); expect(api.saveDesign(h.design, 1)).toEqual(unpacked((await h.save()).bytes));
    expect(log).toHaveBeenCalled(); log.mockRestore();
    // After the resync the next step is taken as it comes.
    await h.edit('Move', [move]); expect(kinds.at(-1)).toBe('parts'); expect(api.saveDesign(h.design, 1)).toEqual(unpacked((await h.save()).bytes));
  });

  it("host.inPlace: set by the step a save's own settle makes, cleared by the next step, and by a resync (final review N1)", async () => {
    // A save that stores the measured hull volume is a step in place: the page's edit mode and overlay note read
    // host.inPlace in the change callback to take it as no edit. A real edit after it must never read as in place.
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null);
    const seen: { kind: string; inPlace: boolean }[] = []; h.onChange((e) => seen.push({ kind: e.kind, inPlace: h.inPlace }));
    expect(h.inPlace).toBe(false);
    const grow = async (): Promise<void> => { await h.edit('Grow', [api.scaleShip(2)]); };   // leaves the stored hull volume stale
    await grow();
    expect(seen.at(-1)!.inPlace).toBe(false);   // an edit is no step in place
    seen.length = 0;
    await h.saveBegin([]); await settle();
    expect(seen.length).toBe(1);   // the save's settle reached the page as one step
    expect(seen[0]!.inPlace).toBe(true);   // and was marked in place while the page's listeners ran
    expect(h.inPlace).toBe(true);
    // The next step, a real edit, clears it, and its own listeners see it clear.
    seen.length = 0;
    await h.edit('Move', [move]);
    expect(seen.at(-1)!.inPlace).toBe(false);
    expect(h.inPlace).toBe(false);
    // An undo is a step too: a save, then the undo of the edit before it, is no step in place.
    await grow(); await h.saveBegin([]); await settle();
    expect(h.inPlace).toBe(true);
    seen.length = 0;
    await h.undo();
    expect(seen.at(-1)!.inPlace).toBe(false);
    // A resync (a step out of order) reads the design again and clears it.
    await grow(); await h.saveBegin([]); await settle();
    expect(h.inPlace).toBe(true);
    const log = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    doc.injectStep({ seq: 99 }); await settle();
    expect(h.inPlace).toBe(false);
    log.mockRestore();
  });

  it('the problem list updates after an edit and marks what is new', async () => {
    const h = await loopHost(sampleBytes()); await settle(); expect(h.checks.updating).toBe(false); expect(h.checks.newKeys.size).toBe(0);
    expect(h.checks.result).toEqual(api.allChecks(h.design));
    await h.edit('Add hull', [farHull]); expect(h.checks.updating).toBe(true); await settle();
    expect(h.checks.updating).toBe(false); expect(h.checks.newKeys.size).toBeGreaterThan(0);
    await h.undo(); await settle(); expect(h.checks.newKeys.size).toBe(0);
  });

  it('a bad file keeps the current host live', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null);
    await expect(doc.open(pngBytes(), null)).rejects.toThrow(); expect(await h.edit('Move', [move])).not.toBeNull();
  });

  it('the worker lost: the session reopens what it shows, dirty, and says so', async () => {
    const doc = loopDoc(); const s = await DocumentSession.start(bridge, doc); s.onMessage((m) => messages.push(m));
    await s.openPath('a.SoH'); await s.host.edit('Move', [move]);
    const shown = api.saveDesign(s.host.design); doc.loseWorker('out of memory'); await settle();
    expect(bridge.recovered).toEqual([shown]); expect(api.saveDesign(s.host.design)).toEqual(shown); expect(s.dirty).toBe(true); expect(s.path).toBe('a.SoH');
    expect(s.host.undoLabel).toBeNull(); expect(messages.at(-1)).toBe(TEXT.document.workerRestarted('out of memory'));
    // The new worker has the design: an edit goes through and an undo goes back to what was shown.
    await s.host.edit('Move', [move]); await s.host.undo(); expect(api.saveDesign(s.host.design)).toEqual(shown);
    expect(bridge.settled).toEqual([{ token: 1, accepted: true }]); expect(bridge.clears).toBe(0);
  });

  it('host.setCursor updates cursor and tells onCursor, without a step or a dirty design', async () => {
    const doc = loopDoc(); const s = await DocumentSession.start(bridge, doc);
    await s.openPath('a.SoH'); const h = s.host; await settle();
    expect(h.cursor).toEqual([0, 0, 0]);
    const heard: api.Vec3[] = []; h.onCursor(() => heard.push(h.cursor));
    let changes = 0; h.onChange(() => changes++);
    const mark = h.mark;
    const p = h.setCursor([1, 2, 3]);
    expect(h.cursor).toEqual([1, 2, 3]); expect(heard).toEqual([[1, 2, 3]]);   // at once, before the worker answers
    expect(await p).toBe(true); await settle();
    expect(changes).toBe(0); expect(h.mark).toBe(mark); expect(h.undoLabel).toBeNull(); expect(s.dirty).toBe(false);
    expect(workerCursor(doc)).toEqual([1, 2, 3]);
    expect(await h.setCursor([1, 2, 3])).toBe(false);
    // A bad point is refused by the worker: the page puts back the cursor of the last call it took.
    await expect(h.setCursor([1, NaN, 3])).rejects.toThrow(/cursor/);
    expect(h.cursor).toEqual([1, 2, 3]); expect(heard.at(-1)).toEqual([1, 2, 3]);
  });

  it('a design opened with a companion holding a cursor starts there', async () => {
    const text = api.writeCompanion(api.withCursor(api.EMPTY_COMPANION, [7, 8, 9]));
    const { host } = await loopDoc().open(sampleBytes(), text);
    expect(host.cursor).toEqual([7, 8, 9]);
  });

  it('two quick setCursor calls end at the second on the page and in the worker', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null);
    const a = h.setCursor([1, 0, 0]); const b = h.setCursor([2, 0, 0]);
    expect(h.cursor).toEqual([2, 0, 0]);
    await Promise.all([a, b]);
    expect(h.cursor).toEqual([2, 0, 0]); expect(workerCursor(doc)).toEqual([2, 0, 0]);
  });

  it("a replaced worker gets the page's cursor back", async () => {
    const doc = loopDoc(); const s = await DocumentSession.start(bridge, doc);
    await s.openPath('a.SoH'); await s.host.setCursor([4, 5, 6]);
    doc.loseWorker('out of memory'); await settle();
    expect(s.host.cursor).toEqual([4, 5, 6]);
    expect(workerCursor(doc)).toEqual([4, 5, 6]);
    // The recovery copy's companion keeps it too.
    expect(api.cursorOf(api.readCompanion(bridge.recoveredCompanions.at(-1)!).companion)).toEqual([4, 5, 6]);
  });

  it('a worker that keeps stopping: the page writes its copy and says so, and opens nothing', async () => {
    const doc = loopDoc(); const s = await DocumentSession.start(bridge, doc); s.onMessage((m) => messages.push(m));
    await s.openPath('a.SoH'); const host = s.host; const shown = api.saveDesign(host.design);
    doc.loseWorker(TEXT.document.workerKeepsStopping); await settle();
    expect(bridge.recovered).toEqual([shown]); expect(s.host).toBe(host); expect(s.dirty).toBe(false);
    expect(messages).toEqual([TEXT.document.workerKeepsStopping]);
  });

  it('a step that comes while an open waits belongs to the old design: a refused open leaves that host in step', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null); await settle();
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    doc.holdPage(); const opening = doc.open(pngBytes(), null);
    await doc.server.tool('apply_edits', { edits: [api.transformParts([2], api.translation([0, 0, 2]))], label: 'Lift the fin' });
    await settle(); expect(h.undoLabel).toBe('Lift the fin');
    doc.releasePage(); await expect(opening).rejects.toThrow();
    expect(api.saveDesign(h.design, 1)).toEqual(unpacked((await h.save()).bytes));
    await h.edit('Move', [move]); expect(api.saveDesign(h.design, 1)).toEqual(unpacked((await h.save()).bytes));
    expect(warn).not.toHaveBeenCalled(); warn.mockRestore();
  });

  it('a step that comes while an open waits does not reach the host the open makes', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null); await settle();
    doc.holdPage(); const opening = doc.open(sampleBytes(), null);
    await doc.server.tool('apply_edits', { edits: [api.transformParts([2], api.translation([0, 0, 2]))], label: 'Lift the fin' });
    await settle(); doc.releasePage(); const { host: h2 } = await opening;
    expect(h.undoLabel).toBe('Lift the fin'); expect(h2.undoLabel).toBeNull();
    expect(api.saveDesign(h2.design)).toEqual(api.saveDesign(api.loadDesign(sampleBytes())));
  });

  it('an edit while a check is running shows at once, and the list ends on the newest result', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null); await settle(); doc.checker.hold();
    const before = h.design; await h.edit('Move', [move]); expect(h.design).not.toBe(before); expect(h.checks.updating).toBe(true);
    await h.edit('Move', [move]); doc.checker.release(); await settle(); doc.checker.release(); await settle();
    expect(h.checks.updating).toBe(false); expect(h.checks.result).toEqual(api.allChecks(h.design));
  });

  // Carried from review: after a failed load the worker sends checksFailed for every version; the page shows it once.
  it('a check that keeps failing the same way is shown once, and clears with the next result', async () => {
    const doc = loopDoc(); const s = await DocumentSession.start(bridge, doc); s.onMessage((m) => messages.push(m)); await s.openPath('a.SoH'); await settle();
    const h = s.host; doc.checker.breakCopy();
    await h.edit('Move', [move]); await settle(); await h.edit('Move', [move]); await settle(); await h.undo(); await settle();
    expect(h.checks.failed).toMatch(/could not be loaded/); expect(h.checks.updating).toBe(false);
    expect(messages).toEqual([TEXT.document.checksFailed(h.checks.failed!)]);
    doc.checker.mend(); await settle();
    expect(h.checks.failed).toBeNull(); expect(h.checks.result).toEqual(api.allChecks(h.design));
    // A new failure after a result is shown again.
    doc.checker.breakCopy(); await h.edit('Move', [move]); await settle(); expect(messages).toHaveLength(2);
  });

  it('no checker coming: the list stops updating and says so once', async () => {
    const doc = loopDoc(); const s = await DocumentSession.start(bridge, doc); s.onMessage((m) => messages.push(m));
    await s.openPath('a.SoH'); await settle(); const h = s.host; doc.checker.hold();
    await h.edit('Move', [move]); await settle(); expect(h.checks.updating).toBe(true);
    doc.server.send({ type: 'checksUnavailable' }); await settle();
    expect(h.checks.updating).toBe(false); expect(h.checks.failed).toBe(TEXT.checks.unavailable);
    await h.edit('Move', [move]); await settle(); await h.undo(); await settle();
    expect(h.checks.updating).toBe(false);
    expect(messages).toEqual([TEXT.document.checksFailed(TEXT.checks.unavailable)]);
  });

  it('the earlier host is retired when an open succeeds', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null);
    const { host: h2 } = await doc.open(sampleBytes(), null);
    await expect(h.edit('Move', [move])).rejects.toThrow(TEXT.document.closedHost);
    expect(await h2.edit('Move', [move])).not.toBeNull();
  });

  it('a tool call\'s state reaches the page', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null); const states: string[] = [];
    h.onTool((s, name) => states.push(`${s} ${name}`));
    await doc.server.tool('get_design_summary', {}); await settle();
    expect(states).toEqual(['running get_design_summary', 'done get_design_summary']);
  });
});

describe('the live symmetry switch reads the companion (Task 12)', () => {
  const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
  /** A design whose part 1 is a hull box off centre: wider on +x than on -x, so not symmetric about x = 0. */
  const lopsidedBytes = api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Lopsided'), api.addPartOfType('Hull', { faces: api.box([-1, -2, -2], [3, 2, 2]) })).design);

  it('the page sees a companion change, its undo, and Claude\'s', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null);
    await h.companionEdit(api.setLiveSymmetry(1, sym)); expect(h.companion.symmetry['1']).toEqual(sym);
    await h.undo(); expect(h.companion.symmetry['1']).toBeUndefined();
    const before = h.companion; await h.edit('Move', [move]); expect(h.companion).toBe(before);   // a design-only step leaves the page's companion as it was
    // Claude's step on the companion shows too: Claude takes the switch back with its undo.
    await h.companionEdit(api.setLiveSymmetry(1, sym)); expect(h.companion.symmetry['1']).toEqual(sym);
    await doc.server.tool('undo', {}); expect(h.companion.symmetry['1']).toBeUndefined();
  });

  it('Make symmetric now is one undo step: the part and the switch together', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(lopsidedBytes, null); const before = api.saveDesign(h.design);
    expect(api.isMirrored(api.facesOf(h.design, 1) as api.Face[], sym)).toBe(false);
    await h.edit('Make symmetric', [api.symmetrizePart(1, { axis: 'x' })], { companion: api.setLiveSymmetry(1, sym) });
    expect(h.companion.symmetry['1']).toEqual(sym); expect(h.undoLabel).toBe('Make symmetric');
    expect(api.isMirrored(api.facesOf(h.design, 1) as api.Face[], sym)).toBe(true);
    await h.undo(); expect(h.companion.symmetry['1']).toBeUndefined(); expect(api.saveDesign(h.design)).toEqual(before); expect(h.undoLabel).toBeNull();
  });

  it('a design opened with companion text shows its symmetry at once', async () => {   // fails at 29d78ae: open didn't keep the text
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), api.writeCompanion({ ...api.EMPTY_COMPANION, symmetry: { '1': sym } }));
    expect(h.companion.symmetry['1']).toEqual(sym); expect(h.companionText).toBeNull();   // companionText keeps its meaning: steps only
    // A design-only step still reads the opened text. (A move along the plane: one across it carries the plane along.)
    await h.edit('Move', [api.transformParts([1], api.translation([0, 1, 0]))]); expect(h.companion.symmetry['1']).toEqual(sym);
  });

  it('an unreadable companion reads as the empty one in the page', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), String.fromCharCode(0)); expect(h.companion).toEqual(api.EMPTY_COMPANION);
  });

  it('companionEdit resolves with the change it brought', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null);
    expect(await h.companionEdit(api.setLiveSymmetry(1, sym))).toEqual({ kind: 'companion', keys: ['symmetry'] });
  });
});

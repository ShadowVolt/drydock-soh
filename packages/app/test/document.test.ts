// SPDX-License-Identifier: MIT
import { addMesh, blank, buildingFile, gradientDisplay, onSlot, pictured, strip2, withUVsFrom } from '../../../tools/test/designs';
import { describe, expect, it, beforeEach, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { DocumentSession } from '../src/renderer/document';
import { TEXT } from '../src/shared/text';
import type { WriteResult } from '../src/shared/ipc';
import { FakeBridge } from './helpers/bridge';
import { loopDoc, settle, type LoopDoc } from './helpers/loop-host';
import { sampleBytes } from './helpers/sample';
import { workerApi } from './helpers/worker-core';
// Test-only deep imports: the api refuses buildings, so a building's bytes come from the format layer.

const sample = sampleBytes();
const pngBytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 73, 72, 68, 82]);
const buildingBytes = buildingFile('B');
const move = (): api.Edit => api.transformParts([1], api.translation([1, 0, 0]));
const otherBytes = ((): Uint8Array => {
  const d = api.newDesign('spacecraft', 'Other');
  return api.saveDesign(api.applyEdits(d, [api.addPartOfType('Hull', { faces: api.box([-5, -5, -5], [5, 5, 5]) })]).design);
})();
/** The sample with the hull moved 2 ft along X: what a recovery copy holds in these tests. */
const moved = api.saveDesign(api.applyEdits(api.loadDesign(sample), [api.transformParts([1], api.translation([2, 0, 0]))]).design);
const same = (a: Uint8Array, b: Uint8Array): boolean => a.length === b.length && a.every((v, i) => v === b[i]);
/** `bytes` as a save for disk writes them: with the hull volume measured now in the stored figure (Systems S1 Task 4). */
const onDisk = (bytes: Uint8Array): Uint8Array => workerApi.saveDesign(workerApi.storeHullVolume(workerApi.loadDesign(bytes)));

let b: FakeBridge;
let bridge: FakeBridge;
let doc: LoopDoc;
let s: DocumentSession;
let messages: string[];
beforeEach(async () => {
  b = bridge = new FakeBridge();
  b.files.set('a.SoH', sample);
  doc = loopDoc();
  s = await DocumentSession.start(b, doc);
  messages = [];
  s.onMessage((m) => messages.push(m));
});

describe('the open document', () => {
  it('an edit makes it dirty, undo makes it clean, save makes it clean', async () => {
    await s.openPath('a.SoH'); expect(s.dirty).toBe(false);
    await s.host.edit('Move', [move()]); expect(s.dirty).toBe(true);
    await s.host.undo(); expect(s.dirty).toBe(false);
    await s.host.redo(); await s.save(); expect(s.dirty).toBe(false);
    await s.host.undo(); expect(s.dirty).toBe(true);
  });

  // Final review triage T5-2: what the page keeps per design keys on the host object (the Surface tab's typed repeat
  // size, palette-panel.ts `typed`), so every open must give the session a host of its own, the same file reopened too.
  it('every open gives the session a new host, so state kept by host starts afresh', async () => {
    const seen = [s.host];
    await s.openPath('a.SoH');
    seen.push(s.host);
    await s.reload();
    seen.push(s.host);
    await s.newDesign();
    seen.push(s.host);
    expect(new Set(seen).size).toBe(4);
  });

  it('one edit call is one undo step', async () => {
    await s.openPath('a.SoH');
    const before = (await s.host.save()).bytes;
    await s.host.edit('Move twice', [move(), api.transformParts([1], api.translation([0, 1, 0]))]);
    expect(s.host.undoLabel).toBe('Move twice');
    await s.host.undo();
    expect(same((await s.host.save()).bytes, before)).toBe(true);
    expect(s.host.undoLabel).toBeNull();
  });

  it('a refused edit changes nothing', async () => {
    await s.openPath('a.SoH');
    const design = s.host.design;
    await expect(s.host.edit('Move', [api.transformParts([999], api.translation([1, 0, 0]))])).rejects.toThrow(/999/);
    expect(s.host.design).toBe(design);
    expect(s.dirty).toBe(false);
  });

  it('save writes core bytes and a no-edit save round-trips but for the measured hull volume', async () => {
    await s.openPath('a.SoH');
    await s.save();
    expect(b.writes).toHaveLength(1);
    // The sample's stored hull volume is out of date: the save writes the measured one, and nothing else changes.
    expect(api.shipReport(api.loadDesign(sample))!.storedHullVolume).not.toBe(api.hullVolume(api.loadDesign(sample)));
    expect(same(b.writes[0]!.bytes, onDisk(sample))).toBe(true);
    expect(api.shipReport(api.loadDesign(b.writes[0]!.bytes))!.storedHullVolume).toBe(api.hullVolume(api.loadDesign(sample)));
    // It makes no undo step, and the design counts as saved.
    expect(s.dirty).toBe(false);
    expect(await s.host.undo()).toBeNull();
    await s.save();
    expect(same(b.writes[1]!.bytes, b.writes[0]!.bytes)).toBe(true);
    expect(b.writes[0]!.overwrite).toBe(false);
  });

  it('name is the file name without its extension', async () => {
    b.files.set('designs/Fin ship.SoH', sample);
    await s.openPath('designs/Fin ship.SoH');
    expect(s.name).toBe('Fin ship');
    expect(s.path).toBe('designs/Fin ship.SoH');
  });

  it('a file that is not a spacecraft design keeps the current one', async () => {
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    const host = s.host;
    const design = host.design;
    for (const bad of [new Uint8Array(0), sample.slice(0, 40), pngBytes, buildingBytes]) {
      b.files.set('bad.SoH', bad);
      messages.length = 0;
      b.answers = [1]; // Don't save: the load itself is what fails
      expect(await s.openPath('bad.SoH'), String(bad.length)).toBe(false);
      expect(messages).toHaveLength(1);
      expect(messages[0]!.startsWith(TEXT.cantOpen('bad.SoH', ''))).toBe(true);
      expect(s.host).toBe(host);
      expect(s.host.design).toBe(design);
      expect(s.dirty).toBe(true);
      expect(s.path).toBe('a.SoH');
    }
  });

  it('the page tells main whether it took each file main read for it', async () => {
    await s.openPath('a.SoH');
    expect(b.settled).toEqual([{ token: 1, accepted: true }]);
    b.files.set('bad.SoH', pngBytes);
    await s.openPath('bad.SoH');
    expect(b.settled.at(-1)).toEqual({ token: 2, accepted: false });
    // A Reload core refuses: main keeps its old baseline.
    b.files.set('a.SoH', pngBytes);
    expect(await s.reload()).toBe(false);
    expect(b.settled.at(-1)).toEqual({ token: 3, accepted: false });
    b.files.set('a.SoH', sample);
    expect(await s.reload()).toBe(true);
    expect(b.settled.at(-1)).toEqual({ token: 4, accepted: true });
    // An initial file from the command line answers the same way.
    await s.openInitial({ ok: true, path: 'x.SoH', bytes: pngBytes, token: 99, companionText: null });
    expect(b.settled.at(-1)).toEqual({ token: 99, accepted: false });
  });

  it('a file read and then dropped (Cancel after an edit during the read) is answered as not taken', async () => {
    await s.openPath('a.SoH');
    b.files.set('b.SoH', sample);
    let release!: () => void;
    b.readGate = new Promise<void>((r) => { release = r; });
    const opening = s.openPath('b.SoH');
    while (b.readGate) await Promise.resolve(); // main is reading b.SoH now
    await s.host.edit('Move', [move()]); // the design changes while b.SoH is read
    b.answers = [2]; // Cancel the question that follows
    release();
    expect(await opening).toBe(false);
    expect(s.path).toBe('a.SoH');
    expect(b.settled.at(-1)).toEqual({ token: 2, accepted: false });
  });

  it('a file main could not read is reported with main\'s own message', async () => {
    expect(await s.openPath('missing.SoH')).toBe(false);
    expect(messages).toEqual(['no missing.SoH']);
  });

  it('saving over an outside change asks first', async () => {
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    b.nextWrite = { ok: false, changedOnDisk: true };
    b.answers = [2]; // Cancel
    expect(await s.save()).toBe(false);
    expect(b.questions[0]!.message).toBe(TEXT.overwriteAsk('a'));
    expect(b.questions[0]!.buttons).toEqual([TEXT.overwriteButtons.saveOver, TEXT.overwriteButtons.saveAs, TEXT.buttons.cancel]);
    expect(b.files.get('a.SoH')).toBe(sample);
    expect(s.dirty).toBe(true);

    b.nextWrite = { ok: false, changedOnDisk: true };
    b.answers = [0]; // Save over it
    expect(await s.save()).toBe(true);
    expect(b.writes.at(-1)!.overwrite).toBe(true);
    expect(s.dirty).toBe(false);
  });

  it('Save as from the overwrite question goes through the dialog', async () => {
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    b.nextWrite = { ok: false, changedOnDisk: true };
    b.answers = [1];
    expect(await s.save()).toBe(true);
    expect(b.saveAsCalls).toHaveLength(1);
    expect(s.path).toBe('new.SoH');
    expect(s.dirty).toBe(false);
  });

  it('a failed write is shown as main worded it and leaves the design dirty', async () => {
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    b.nextWrite = { ok: false, cancelled: false, message: "Couldn't save a.SoH. The disk is full." };
    expect(await s.save()).toBe(false);
    expect(messages).toEqual(["Couldn't save a.SoH. The disk is full."]);
    expect(s.dirty).toBe(true);
  });

  it('replacing a dirty design asks; Cancel keeps it', async () => {
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    const host = s.host;
    b.answers = [2];
    expect(await s.openPath('a.SoH')).toBe(false);
    expect(b.questions[0]!.message).toBe(TEXT.replaceAsk('a'));
    expect(b.questions[0]!.buttons).toEqual([TEXT.buttons.save, TEXT.buttons.dontSave, TEXT.buttons.cancel]);
    expect(s.host).toBe(host);
    expect(s.dirty).toBe(true);
    expect(await s.newDesign()).toBe(false);
    expect(s.host).toBe(host);
    expect(b.writes).toHaveLength(0);
  });

  it("Don't save replaces it, Save writes first", async () => {
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    b.answers = [1];
    expect(await s.openPath('a.SoH')).toBe(true);
    expect(s.dirty).toBe(false);
    expect(b.writes).toHaveLength(0);
    await s.host.edit('Move', [move()]);
    b.answers = [0];
    expect(await s.newDesign()).toBe(true);
    expect(b.writes).toHaveLength(1);
    expect(s.path).toBeNull();
  });

  it('Save in the replace question that fails keeps the design', async () => {
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    const host = s.host;
    b.nextWrite = { ok: false, cancelled: false, message: 'nope' };
    b.answers = [0];
    expect(await s.newDesign()).toBe(false);
    expect(s.host).toBe(host);
  });

  it('New tells main to let go of the old file once it is taken, not after Cancel', async () => {
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    b.answers = [2]; // Cancel
    expect(await s.newDesign()).toBe(false);
    expect(b.clears).toBe(0);
    b.answers = [1]; // Don't save
    expect(await s.newDesign()).toBe(true);
    expect(b.clears).toBe(1);
    expect(s.path).toBeNull();
  });

  it('New with a name names the design; without one it is Untitled', async () => {
    expect(await s.newDesign('Skiff')).toBe(true);
    expect(s.name).toBe('Skiff');
    expect(s.host.design.name).toBe('Skiff');
    expect(await s.newDesign()).toBe(true);
    expect(s.name).toBe(TEXT.document.untitled);
  });

  it("saveTo writes to the path given, which becomes the design's file, and asks before going over a changed file", async () => {
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    expect(await s.saveTo('b.SoH')).toBe(true);
    expect(b.writes.at(-1)).toMatchObject({ path: 'b.SoH', overwrite: false });
    expect(s.path).toBe('b.SoH');
    expect(s.name).toBe('b');
    expect(s.dirty).toBe(false);
    await s.host.edit('Move', [move()]);
    b.nextWrite = { ok: false, changedOnDisk: true };
    b.answers = [2]; // Cancel
    expect(await s.saveTo('c.SoH')).toBe(false);
    expect(b.questions.at(-1)!.message).toBe(TEXT.overwriteAsk('b'));
    expect(s.path).toBe('b.SoH');
    b.nextWrite = { ok: false, changedOnDisk: true };
    b.answers = [0]; // Save over it
    expect(await s.saveTo('c.SoH')).toBe(true);
    expect(b.writes.at(-1)).toMatchObject({ path: 'c.SoH', overwrite: true });
    expect(s.path).toBe('c.SoH');
  });

  it('a new design saves through Save As', async () => {
    expect(await s.newDesign()).toBe(true);
    expect(s.path).toBeNull();
    expect(s.dirty).toBe(false);
    await s.host.edit('Add', [api.addPartOfType('Hull', { faces: api.box([-1, -1, -1], [1, 1, 1]) })]);
    expect(s.dirty).toBe(true);
    expect(await s.save()).toBe(true);
    expect(b.saveAsCalls).toHaveLength(1);
    // Nobody named the ship: it takes its file's name, as one undo step, and the file is written again with it.
    expect(b.writes.map((w) => w.path)).toEqual(['new.SoH']);
    expect(s.host.design.name).toBe('new');
    expect(s.host.undoLabel).toBe(TEXT.shipPage.label.nameFromFile);
    expect(s.path).toBe('new.SoH');
    expect(s.name).toBe('new');
    expect(s.dirty).toBe(false);
  });

  it('Save As that is cancelled changes nothing', async () => {
    await s.newDesign();
    await s.host.edit('Add', [api.addPartOfType('Hull', { faces: api.box([-1, -1, -1], [1, 1, 1]) })]);
    b.saveAsResult = { ok: false, cancelled: true };
    expect(await s.saveAs()).toBe(false);
    expect(s.path).toBeNull();
    expect(s.dirty).toBe(true);
    expect(messages).toEqual([]);
  });

  it('Keep mine clears the banner and the same outside content does not bring it back', async () => {
    await s.openPath('a.SoH');
    b.fireDisk({ kind: 'changed' });
    expect(s.disk).toBe('changed');
    b.fireDisk({ kind: 'deleted' });
    expect(s.disk).toBe('deleted');
    await s.keepMine();
    expect(s.disk).toBeNull();
    // The file guard reports a change once per content; main sends nothing more, so nothing raises it again.
    expect(b.states.at(-1)!.dirty).toBe(false);
    await s.host.edit('Move', [move()]);
    expect(s.disk).toBeNull();
  });

  it('save and reload clear the disk flag', async () => {
    await s.openPath('a.SoH');
    b.fireDisk({ kind: 'changed' });
    await s.reload();
    expect(s.disk).toBeNull();
    b.fireDisk({ kind: 'changed' });
    await s.host.edit('Move', [move()]);
    b.nextWrite = null;
    await s.save();
    expect(s.disk).toBeNull();
  });

  it('openInitial adopts the result of initialFile, and a bad one keeps the current design', async () => {
    expect(await s.openInitial({ ok: true, path: 'a.SoH', bytes: sample, token: 50, companionText: null })).toBe(true);
    expect(s.path).toBe('a.SoH');
    expect(s.dirty).toBe(false);
    const host = s.host;
    expect(await s.openInitial({ ok: true, path: 'x.SoH', bytes: pngBytes, token: 51, companionText: null })).toBe(false);
    expect(messages).toHaveLength(1);
    expect(s.host).toBe(host);
    expect(s.path).toBe('a.SoH');
    expect(await s.openInitial({ ok: false, cancelled: false, message: 'gone' })).toBe(false);
    expect(messages.at(-1)).toBe('gone');
  });

  it('an edit made while a save is writing leaves the design dirty', async () => {
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    let release!: () => void;
    b.gate = new Promise<void>((r) => { release = r; });
    const saving = s.save();
    await settle(); // the write is now in flight (operations start a moment after they are called)
    expect(b.writes).toHaveLength(1);
    await s.host.edit('Move again', [move()]);
    release();
    expect(await saving).toBe(true);
    expect(s.dirty).toBe(true);
  });

  it('every state change reaches setDocumentState', async () => {
    await s.openPath('a.SoH');
    const n = b.states.length;
    await s.host.edit('Move', [move()]);
    expect(b.states.length).toBeGreaterThan(n);
    expect(b.states.at(-1)).toEqual({ path: 'a.SoH', name: 'a', dirty: true, undoLabel: 'Move', redoLabel: null });
    await s.host.undo();
    expect(b.states.at(-1)).toEqual({ path: 'a.SoH', name: 'a', dirty: false, undoLabel: null, redoLabel: 'Move' });
  });

  it('a new session reports its starting state to main', () => {
    expect(b.states).toEqual([{ path: null, name: TEXT.document.untitled, dirty: false, undoLabel: null, redoLabel: null }]);
  });

  it('Open on an edited tab asks no save question: main opens the design in a new tab', async () => {
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    const host = s.host;
    b.elsewhere.add('b.SoH');
    expect(await s.openPath('b.SoH')).toBe(false);
    b.nextOpen = { ok: false, cancelled: true, elsewhere: true };
    expect(await s.open()).toBe(false);
    expect(b.questions).toEqual([]);
    expect(messages).toEqual([]);
    expect(s.host).toBe(host);
    expect(s.path).toBe('a.SoH');
    expect(s.dirty).toBe(true);
  });

  it('re-opening its own dirty file asks the save question first, as today', async () => {
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    const host = s.host;
    b.answers = [2]; // Cancel
    expect(await s.openPath('a.SoH')).toBe(false);
    expect(b.questions.map((q) => q.message)).toEqual([TEXT.replaceAsk('a')]);
    expect(s.host).toBe(host);
    expect(s.dirty).toBe(true);
    // Main read the file before the question: the Cancel answers that read as not taken.
    expect(b.settled.at(-1)).toEqual({ token: 2, accepted: false });
  });

  it('re-opening its own dirty file and answering Save loads the file as saved, not the read made before the save', async () => {
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    const edited = (await s.host.save()).bytes;
    b.answers = [0]; // Save
    expect(await s.openPath('a.SoH')).toBe(true);
    // The tab holds the saved edits, clean, and the read main took is of the file as saved.
    expect(b.writes.map((w) => w.path)).toEqual(['a.SoH']);
    expect(same(b.writes[0]!.bytes, onDisk(edited))).toBe(true);
    expect(same((await s.host.save()).bytes, onDisk(edited))).toBe(true);
    expect(s.dirty).toBe(false);
    // The read made before the save was answered as not taken; the one after it was taken.
    expect(b.settled.slice(-2)).toEqual([{ token: 2, accepted: false }, { token: 3, accepted: true }]);
    // Through File › Open: the dialog shows once; the file picked is read again after the save.
    await s.host.edit('Move', [move()]);
    const again = (await s.host.save()).bytes;
    let dialogs = 0;
    b.openDialog = async () => (dialogs++, b.openPath('a.SoH'));
    b.answers = [0];
    expect(await s.open()).toBe(true);
    expect(dialogs).toBe(1);
    expect(same((await s.host.save()).bytes, again)).toBe(true);
    expect(s.dirty).toBe(false);
  });

  it('a load answered here while the design turned dirty meanwhile still asks', async () => {
    b.files.set('b.SoH', otherBytes);
    const h = hold();
    b.readGate = h.gate; // main is reading b.SoH; the design is fresh as the call goes out
    const opening = s.openPath('b.SoH');
    await settle();
    await s.host.edit('Move', [api.addPartOfType('Hull', { faces: api.box([-1, -1, -1], [1, 1, 1]) })]);
    b.answers = [2]; // Cancel
    h.release();
    expect(await opening).toBe(false);
    expect(b.questions.map((q) => q.message)).toEqual([TEXT.replaceAsk(TEXT.document.untitled)]);
    expect(s.path).toBeNull();
    expect(b.settled.at(-1)).toEqual({ token: 1, accepted: false });
  });

  it('open uses the dialog, and a cancelled dialog changes nothing', async () => {
    expect(await s.open()).toBe(false);
    expect(messages).toEqual([]);
    b.dialogOpen = { ok: true, path: 'a.SoH', bytes: sample, token: 60, companionText: null };
    expect(await s.open()).toBe(true);
    expect(s.path).toBe('a.SoH');
  });

  it('an undo back to the saved design is clean though the page holds a new object', async () => {
    await s.openPath('a.SoH'); const opened = s.host.design;
    await s.host.edit('Move', [move()]); await s.host.undo();
    expect(s.host.design === opened).toBe(false); expect(s.dirty).toBe(false);
  });

  it('a save that fails leaves the saved mark where it was', async () => {
    await s.openPath('a.SoH'); await s.host.edit('Move', [move()]); bridge.failNextWrite('disk full');
    expect(await s.save()).toBe(false); await s.host.edit('Move', [move()]); await s.host.undo(); expect(s.dirty).toBe(true);   // the state of the failed save is not clean
    await s.host.undo(); expect(s.dirty).toBe(false);
  });

  it('Claude\'s edit makes it dirty and its undo clean again', async () => {
    await s.openPath('a.SoH'); await doc.server.tool('apply_edits', { edits: [move()], label: 'Lift' }); await settle(); expect(s.dirty).toBe(true);
    expect(b.states.at(-1)!.dirty).toBe(true);
    await s.host.undo(); expect(s.dirty).toBe(false);
  });

  it('a Claude step that lands while a save is waiting is not counted as saved', async () => {
    await s.openPath('a.SoH'); bridge.holdNextWrite(); const saving = s.save(); await settle();
    await doc.server.tool('apply_edits', { edits: [move()], label: 'Lift' }); bridge.releaseWrite(); await saving; expect(s.dirty).toBe(true);
  });

  it('dispose lets go of the worker connection too', () => {
    const off = vi.spyOn(doc, 'dispose'); s.dispose(); expect(off).toHaveBeenCalledTimes(1);
  });

  it('a worker lost while the replace question is open: Don\'t save opens B, and B stays', async () => {
    b.files.set('b.SoH', otherBytes);
    await s.openPath('a.SoH'); await s.host.edit('Move', [move()]);
    const h = hold(); b.askGate = h.gate; b.answers = [1]; // Don't save, held open
    const opening = s.openPath('b.SoH'); await settle();
    doc.loseWorker('out of memory'); await settle();
    h.release(); expect(await opening).toBe(true); await settle();
    expect(s.path).toBe('b.SoH');
    expect(same((await s.host.save()).bytes, workerApi.saveDesign(workerApi.loadDesign(otherBytes)))).toBe(true);
    expect(s.dirty).toBe(false);
    expect(messages.at(-1)).toBe(TEXT.document.workerRestarted('out of memory'));
    await s.save(); expect(same(b.writes.at(-1)!.bytes, onDisk(otherBytes))).toBe(true);
  });
});

const hold = (): { gate: Promise<void>; release: () => void } => {
  let release!: () => void;
  const gate = new Promise<void>((r) => { release = r; });
  return { gate, release };
};

describe('one document operation at a time', () => {
  it('a save in flight when another file is opened stays with its own design', async () => {
    b.files.set('b.SoH', sample);
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    const h = hold();
    b.gate = h.gate;
    b.answers = [1]; // Don't save, should the open ask
    const saving = s.save();
    const opening = s.openPath('b.SoH');
    h.release();
    await saving;
    await opening;
    expect(s.path).toBe('b.SoH');
    expect(s.name).toBe('b');
    expect(s.dirty).toBe(false);
    b.gate = null;
    await s.host.edit('Move', [move()]);
    await s.save();
    expect(b.writes.at(-1)!.path).toBe('b.SoH');
    expect(same(b.writes.at(-1)!.bytes, (await s.host.save()).bytes)).toBe(true);
  });

  it('an overwrite retry writes the design and path of the moment it was asked', async () => {
    b.files.set('b.SoH', sample);
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    const wanted = (await s.host.save()).bytes;
    b.nextWrite = { ok: false, changedOnDisk: true } as WriteResult;
    const h = hold();
    b.askGate = h.gate;
    b.answers = [0, 1]; // Save over it; then Don't save for the open
    const saving = s.save();
    const opening = s.openPath('b.SoH');
    await settle();
    h.release();
    await saving;
    await opening;
    const retry = b.writes.find((w) => w.overwrite)!;
    expect(retry.path).toBe('a.SoH');
    expect(same(retry.bytes, onDisk(wanted))).toBe(true);
    expect(s.path).toBe('b.SoH');
  });

  it('two saves on a path-less design show one dialog; the second sees the chosen path', async () => {
    const h = hold();
    b.saveAsGate = h.gate;
    const first = s.saveAs();
    const second = s.saveAs();
    await settle();
    expect(b.saveAsCalls).toHaveLength(1);
    h.release();
    expect(await first).toBe(true);
    b.saveAsGate = null;
    expect(await second).toBe(true);
    expect(b.saveAsCalls).toHaveLength(2);
    const third = s.save();
    expect(await third).toBe(true);
    expect(b.writes.map((w) => w.path)).toEqual(['new.SoH', 'new.SoH']); // the ship's name from its file, then this one
  });

  it('a second save() on a path-less design waits and writes to the path the first chose', async () => {
    const h = hold();
    b.saveAsGate = h.gate;
    const first = s.save();
    const second = s.save();
    await settle();
    h.release();
    expect(await first).toBe(true);
    expect(await second).toBe(true);
    expect(b.saveAsCalls).toHaveLength(1);
    expect(b.writes.map((w) => w.path)).toEqual(['new.SoH', 'new.SoH']); // the ship's name from its file, then this one
  });

  it('a ship named before its first save gives the dialog that name, and keeps it', async () => {
    await s.newDesign();
    await s.host.edit('Name', [api.setDesignProperties({ name: 'Kestrel' })]);
    expect(await s.save()).toBe(true);
    expect(b.saveAsCalls.at(-1)!.name).toBe('Kestrel');
    expect(b.writes).toHaveLength(0);
    expect(s.host.design.name).toBe('Kestrel');
  });

  it('a name taken off by undo comes back at the next save; one cleared by an edit stays off, and the checks stop the ship', async () => {
    await s.newDesign();
    expect(await s.save()).toBe(true);
    expect(s.host.design.name).toBe('new');
    await s.host.undo();
    await settle();
    expect(await s.save()).toBe(true);
    expect(s.host.design.name).toBe('new');
    expect(api.loadDesign(b.writes.at(-1)!.bytes).name).toBe('new');
    await s.host.edit('Clear the name', [api.setDesignProperties({ name: '' })]);
    expect(await s.save()).toBe(true);
    expect(s.host.design.name).toBe('');
    await settle();
    expect(s.host.checks.result?.problems.map((p) => p.id)).toContain('name-blank');
    // Named and then undone, the checks say it again.
    await s.host.edit('Name', [api.setDesignProperties({ name: 'Kestrel' })]);
    await settle();
    expect(s.host.checks.result?.problems.map((p) => p.id)).not.toContain('name-blank');
    await s.host.undo();
    await settle();
    expect(s.host.checks.result?.problems.map((p) => p.id)).toContain('name-blank');
  });

  it('an edit during the held save makes the replace ask again', async () => {
    b.files.set('b.SoH', sample);
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    const h = hold();
    b.gate = h.gate;
    b.answers = [0]; // Save; the second question gets the default, Cancel
    const opening = s.openPath('b.SoH');
    await settle();
    await s.host.edit('Move again', [move()]);
    h.release();
    expect(await opening).toBe(false);
    expect(b.questions).toHaveLength(2);
    expect(s.path).toBe('a.SoH');
    expect(s.dirty).toBe(true);
  });

  it('an edit made while main reads the file is part of what the one question answers for', async () => {
    // The open asks main first, then the question: an edit during the read is unsaved work the question covers.
    b.files.set('b.SoH', sample);
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    const h = hold();
    const real = b.openPath.bind(b);
    b.openPath = async (p: string) => { await h.gate; return real(p); };
    b.answers = [2]; // Cancel
    const opening = s.openPath('b.SoH');
    await settle();
    expect(b.questions).toHaveLength(0);
    await s.host.edit('Move again', [move()]);
    h.release();
    expect(await opening).toBe(false);
    expect(b.questions).toHaveLength(1);
    expect(s.path).toBe('a.SoH');
    expect(s.host.undoLabel).toBe('Move again');
  });

  it('a closed host refuses edit, undo and redo with a plain error', async () => {
    b.files.set('b.SoH', sample);
    await s.openPath('a.SoH');
    const old = s.host;
    await s.openPath('b.SoH');
    for (const run of [() => old.edit('Move', [move()]), () => old.undo(), () => old.redo()]) {
      await expect(run()).rejects.toThrow(TEXT.document.closedHost);
    }
    expect(s.dirty).toBe(false);
  });
});

describe('the companion file beside the design', () => {
  const roomDesign = api.applyEdits(api.newDesign('spacecraft', 'Roomy'), [api.addRoom({ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' })]).design;
  const roomBytes = api.saveDesign(roomDesign);
  const voidId = roomDesign.parts.find((p) => p.type === api.PART_TYPES.RoomVoid)!.id;
  beforeEach(() => {
    bridge.files.set('a.SoH', roomBytes);
  });

  it('part names Claude sets are saved beside the design and read back', async () => {
    await s.openPath('a.SoH');
    await doc.server.tool('name_part', { id: voidId, name: 'Main' });
    await settle();
    expect(s.dirty).toBe(true);
    await s.save();
    expect(bridge.companionWritten('a.SoH')).toContain('Main');
    await s.openPath('a.SoH');
    expect((await doc.server.tool('list_parts', {})).text).toContain('Main');
  });

  it('a companion-only change makes the design unsaved, and saving clears it', async () => {
    await s.openPath('a.SoH');
    await doc.server.tool('name_part', { id: voidId, name: 'Main' });
    await settle();
    expect(s.dirty).toBe(true);
    await s.save();
    expect(s.dirty).toBe(false);
  });

  it('a companion that could not be read says why, once, and is never written', async () => {
    bridge.companionUnread('a.SoH', 'permission denied');
    await s.openPath('a.SoH');
    expect(messages).toEqual([TEXT.companion.unread(api.companionPathOf('a.SoH'), 'permission denied')]);
    await s.save();
    expect(bridge.lastWriteCompanion!.unreadable).toBe(true);
  });

  it('a part name set before the worker was lost is still there after the reopen, and still unsaved', async () => {
    await s.openPath('a.SoH');
    await doc.server.tool('name_part', { id: voidId, name: 'Main' });
    await settle();
    doc.loseWorker('out of memory');
    await settle();
    expect((await doc.server.tool('list_parts', {})).text).toContain('Main');
    expect(s.dirty).toBe(true);
    await s.save();
    expect(bridge.companionWritten('a.SoH')).toContain('Main');
  });

  it("a picture main stored under a new name on Save As is renamed in the open companion too, and it stays saved", async () => {
    await s.openPath('a.SoH');
    const plane = api.newReferencePlane(s.host.design, s.host.companion, 'references/side.png', 'left', 1);
    await s.host.companionEdit(api.setReference(plane));
    b.saveAsResult = { ok: true, path: 'there/a.SoH', notes: [], renamed: { 'references/side.png': 'references/side 2.png' } };
    const label = s.host.undoLabel;
    expect(await s.saveAs()).toBe(true);
    expect(s.host.companion.references.map((p) => p.file)).toEqual(['references/side 2.png']);
    expect(s.dirty).toBe(false);
    // The rename is part of the save: no undo step of its own, so Undo takes back the picture's own step.
    expect(s.host.undoLabel).toBe(label);
    await s.host.undo();
    expect(s.host.companion.references).toEqual([]);
    expect(s.dirty).toBe(true);
    // Redo brings the picture back under the name on disk, and that is the saved state again.
    await s.host.redo();
    expect(s.host.companion.references.map((p) => p.file)).toEqual(['references/side 2.png']);
    expect(s.dirty).toBe(false);
  });

  it('a texture source main stored under a new name on Save As is renamed in the open companion too, and it stays saved', async () => {
    await s.openPath('a.SoH');
    const png = api.generateTexture('grating', { sizePx: 64 }).png;
    await s.host.edit('Add texture', [api.addTexture({ png, file: 'textures/sign.png' })]);
    b.saveAsResult = { ok: true, path: 'there/a.SoH', notes: [], renamed: { 'textures/sign.png': 'textures/sign 2.png' } };
    expect(await s.saveAs()).toBe(true);
    expect(s.host.companion.surface!.textures.at(-1)!.source).toEqual({ file: 'textures/sign 2.png' });
    expect(s.dirty).toBe(false);
  });

  it("a save sends the unsaved images to main and drops them from the history only once main has written them (Surface B Task 4)", async () => {
    const png = Buffer.from(api.generateTexture('grating', { sizePx: 64 }).png).toString('base64');
    const tex = { id: 'tex-1', name: 'Hull', source: { file: 'textures/hull-relaid-1.png' }, depth: 32, dither: false, repeats: false, place: null };
    const c = api.readCompanion(JSON.stringify({ drydock: 1, surface: { textures: [tex], pins: [0, 1], repeatSize: null, unsaved: { 'textures/hull-relaid-1.png': png } } }), { unsaved: true }).companion;
    // A recovery copy main recorded keeps them (R32, review I6), so it opens with them.
    await s.openInitial({ ok: true, path: 'a.SoH', bytes: sample, token: 70, companionText: api.writeCompanion(c, { unsaved: true, recovery: true }), unsavedTrusted: true });
    b.files.set('a.SoH', sample);
    const label = s.host.undoLabel;
    b.holdNextWrite();
    b.nextWrite = { ok: true, path: 'a.SoH', notes: [], written: { 'textures/hull-relaid-1.png': 'textures/hull-relaid-1.png' } };
    const saving = s.save();
    await settle();
    // Main hasn't answered: the images are still held.
    expect((await s.host.save()).unsaved).toEqual({ 'textures/hull-relaid-1.png': png });
    b.releaseWrite();
    expect(await saving).toBe(true);
    expect((await s.host.save()).unsaved).toEqual({});
    // No undo step of its own, and the design counts as saved.
    expect(s.host.undoLabel).toBe(label);
    expect(s.dirty).toBe(false);
  });

  it('the save gives main the unsaved images with the companion (Surface B Task 4)', async () => {
    const png = Buffer.from(api.generateTexture('grating', { sizePx: 64 }).png).toString('base64');
    const tex = { id: 'tex-1', name: 'Hull', source: { file: 'textures/hull-relaid-1.png' }, depth: 32, dither: false, repeats: false, place: null };
    const c = api.readCompanion(JSON.stringify({ drydock: 1, surface: { textures: [tex], pins: [0, 1], repeatSize: null, unsaved: { 'textures/hull-relaid-1.png': png } } }), { unsaved: true }).companion;
    // Main didn't trust this companion: its images are left out, with a note, and nothing goes to main.
    const said: string[] = [];
    s.onMessage((m) => void said.push(m));
    await s.openInitial({ ok: true, path: 'a.SoH', bytes: sample, token: 72, companionText: api.writeCompanion(c, { unsaved: true, recovery: true }) });
    expect(said.some((m) => /1 unsaved image/.test(m))).toBe(true);
    b.files.set('a.SoH', sample);
    await s.save();
    expect(bridge.lastWriteCompanion!.unsaved).toBeUndefined();
    // A trusted one: they go to main with the companion.
    await s.openInitial({ ok: true, path: 'a.SoH', bytes: sample, token: 71, companionText: api.writeCompanion(c, { unsaved: true, recovery: true }), unsavedTrusted: true });
    b.files.set('a.SoH', sample);
    await s.save();
    expect(bridge.lastWriteCompanion!.unsaved).toEqual({ 'textures/hull-relaid-1.png': png });
    // The fake main wrote nothing (no `written`), so they stay held for the next save.
    expect((await s.host.save()).unsaved).toEqual({ 'textures/hull-relaid-1.png': png });
  });

  it('a part name survives a second worker loss with no save in between', async () => {
    await s.openPath('a.SoH');
    await doc.server.tool('name_part', { id: voidId, name: 'Main' });
    await settle();
    doc.loseWorker('out of memory');
    await settle();
    doc.loseWorker('out of memory again');
    await settle();
    expect((await doc.server.tool('list_parts', {})).text).toContain('Main');
    expect(s.dirty).toBe(true);
  });

  it('a keep-look image the worker made survives a second worker loss with no step in between (round 3, N4)', async () => {
    // A picture on a panel, opened from a plain file (not trusted with unsaved images: it has none yet).
    const m = addMesh(blank(), withUVsFrom(strip2(), (p, f) => [0.05 + p[0] * 0.3 + (f === 1 ? 0.08 : 0), 0.1 + p[1] * 0.6]));
    const { d, c } = pictured(onSlot(m.d, m.id, 2), gradientDisplay(64, 64), undefined, 32);
    await s.openInitial({ ok: true, path: 'pic.SoH', bytes: api.saveDesign(d as never), token: 80, companionText: api.writeCompanion(c as never) });
    // Unwrap keeps the look: the worker now holds a new source image, unsaved.
    await s.host.edit('Unwrap', [api.unwrap([{ part: m.id }])]);
    const held = (await s.host.save()).unsaved;
    expect(Object.keys(held)).toHaveLength(1);
    doc.loseWorker('out of memory');
    await settle();
    expect((await s.host.save()).unsaved).toEqual(held);
    // A second loss before any step: the image is still there (the reopen's trust is kept).
    doc.loseWorker('out of memory again');
    await settle();
    expect((await s.host.save()).unsaved).toEqual(held);
  });

  it('the session says what kind each message is: a failed open or save is a problem, an unreadable companion a warning', async () => {
    const kinds: [string, string | undefined][] = [];
    s.onMessage((m, kind) => kinds.push([m, kind]));
    b.files.set('bad.SoH', new Uint8Array(0));
    await s.openPath('bad.SoH');
    expect(kinds.at(-1)![1]).toBe('problem');
    await s.openPath('a.SoH');
    await s.host.edit('Move', [move()]);
    b.nextWrite = { ok: false, cancelled: false, message: "Couldn't save a.SoH. The disk is full." };
    await s.save();
    expect(kinds.at(-1)).toEqual(["Couldn't save a.SoH. The disk is full.", 'problem']);
    kinds.length = 0;
    bridge.companionUnread('a.SoH', 'permission denied');
    b.answers = [1];
    await s.openPath('a.SoH');
    expect(kinds).toEqual([[TEXT.companion.unread(api.companionPathOf('a.SoH'), 'permission denied'), 'warning']]);
  });

  it('an unreadable companion stays unreadable after the worker is lost, and the reopen says why again', async () => {
    bridge.companionUnread('a.SoH', 'permission denied');
    await s.openPath('a.SoH');
    messages.length = 0;
    doc.loseWorker('out of memory');
    await settle();
    expect(messages).toEqual([
      TEXT.companion.unread(api.companionPathOf('a.SoH'), 'permission denied'),
      TEXT.document.workerRestarted('out of memory'),
    ]);
    await s.save();
    expect(bridge.lastWriteCompanion!.unreadable).toBe(true);
    expect(bridge.companionWritten('a.SoH')).toBeNull();
  });
});

describe('recovery copies', () => {
  it("Restore opens the copy unsaved under the design's name, and Ctrl+Z after it does nothing", async () => {
    bridge.offerRecovery('a.SoH', moved); bridge.answers.push(0); // Restore
    await s.openPath('a.SoH'); expect(s.dirty).toBe(true); expect(s.path).toBe('a.SoH'); expect(api.saveDesign(s.host.design)).toEqual(moved);
    expect(s.name).toBe('a');
    expect(bridge.questions.at(-1)!.message).toBe(TEXT.recovery.ask('a', new Date(0).toLocaleString()));
    expect(bridge.questions.at(-1)!.buttons).toEqual([TEXT.recovery.restore, TEXT.recovery.openSaved, TEXT.buttons.cancel]);
    // the page never reported the restored design as clean, not even for a moment
    expect(bridge.states.filter((st) => st.path === 'a.SoH').every((st) => st.dirty)).toBe(true);
    expect(await s.host.undo()).toBeNull(); await s.save(); expect(s.dirty).toBe(false);
    expect(bridge.states.at(-1)!.dirty).toBe(false); expect(bridge.droppedRecovery).toBe(0); // main's keeper removes the copy on the clean state (recovery.test.ts); the page never asks
    expect(bridge.files.get('a.SoH')).toEqual(onDisk(moved));
  });

  it('Open the saved design removes the copy; Cancel opens nothing and keeps it', async () => {
    bridge.offerRecovery('a.SoH', moved); bridge.answers.push(2); // Cancel
    expect(await s.openPath('a.SoH')).toBe(false); expect(s.path).toBeNull(); expect(bridge.droppedRecovery).toBe(0);
    expect(bridge.settled.at(-1)!.accepted).toBe(false);
    bridge.offerRecovery('a.SoH', moved); bridge.answers.push(1); // Open the saved design
    expect(await s.openPath('a.SoH')).toBe(true); expect(api.saveDesign(s.host.design)).toEqual(sample); expect(s.dirty).toBe(false); expect(bridge.droppedRecovery).toBe(1);
    expect(bridge.settled.at(-1)!.accepted).toBe(true);
  });

  it('an older copy is asked about as older; Discard opens the saved design and drops the copy', async () => {
    bridge.offerRecovery('a.SoH', moved, undefined, true); bridge.answers.push(1); // Discard the copy
    expect(await s.openPath('a.SoH')).toBe(true);
    expect(bridge.questions.at(-1)!.message).toBe(TEXT.recovery.askOlder('a', new Date(0).toLocaleString()));
    expect(bridge.questions.at(-1)!.buttons).toEqual([TEXT.recovery.restore, TEXT.recovery.discard, TEXT.buttons.cancel]);
    expect(api.saveDesign(s.host.design)).toEqual(sample); expect(s.dirty).toBe(false); expect(bridge.droppedRecovery).toBe(1);
  });

  it("the offer names the design's other copies still on disk", async () => {
    bridge.offerRecovery('a.SoH', moved, undefined, false, ['/p/a.recovery.SoH']); bridge.answers.push(2);
    await s.openPath('a.SoH');
    expect(bridge.questions.at(-1)!.detail).toBe(TEXT.recovery.othersKept('/p/a.recovery.SoH'));
  });

  it('a recovery copy opened through the dialog is an unsaved design named after its source', async () => {
    bridge.nextOpen = { ok: true, path: '/p/Ship.recovery.SoH', unsavedAs: 'Ship', bytes: moved, token: 1, companionText: null };
    await s.open(); expect(s.path).toBeNull(); expect(s.name).toBe('Ship'); expect(s.dirty).toBe(true);
    expect(api.saveDesign(s.host.design)).toEqual(moved);
    // main is told the page took it (main adopts the copy for the window); no File > New clear is sent
    expect(bridge.settled.at(-1)).toEqual({ token: 1, accepted: true });
    expect(bridge.clears).toBe(0);
    expect(bridge.states.at(-1)).toMatchObject({ path: null, name: 'Ship', dirty: true });
  });

  it("the recovered copy's companion text comes with Restore", async () => {
    const roomDesign = api.applyEdits(api.newDesign('spacecraft', 'Roomy'), [api.addRoom({ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' })]).design;
    const voidId = roomDesign.parts.find((p) => p.type === api.PART_TYPES.RoomVoid)!.id;
    bridge.files.set('r.SoH', api.saveDesign(roomDesign));
    const kept = api.writeCompanion({ ...api.EMPTY_COMPANION, names: { [voidId]: 'Lower' } });
    bridge.offerRecovery('r.SoH', api.saveDesign(roomDesign), kept); bridge.answers.push(0);
    await s.openPath('r.SoH');
    expect((await doc.server.tool('list_parts', {})).text).toContain('Lower');
    await s.save();
    expect(bridge.companionWritten('r.SoH')).toContain('Lower');
  });

  it("a lost worker sends the page's bytes and companion for the recovery copy", async () => {
    const roomDesign = api.applyEdits(api.newDesign('spacecraft', 'Roomy'), [api.addRoom({ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' })]).design;
    const voidId = roomDesign.parts.find((p) => p.type === api.PART_TYPES.RoomVoid)!.id;
    bridge.files.set('r.SoH', api.saveDesign(roomDesign));
    await s.openPath('r.SoH');
    await doc.server.tool('name_part', { id: voidId, name: 'Lower' });
    await settle();
    doc.loseWorker('out of memory');
    await settle();
    expect(bridge.recovered.length).toBe(1);
    expect(bridge.recoveredCompanions).toHaveLength(1);
    expect(bridge.recoveredCompanions[0]).toContain('Lower');
    expect(bridge.recoveredLeftOut[0]).toEqual([]);
  });

  it('a lost worker tells main when the copy leaves out a texture list kept as read, from a step or from the opened text', async () => {
    const roomDesign = api.applyEdits(api.newDesign('spacecraft', 'Roomy'), [api.addRoom({ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' })]).design;
    const voidId = roomDesign.parts.find((p) => p.type === api.PART_TYPES.RoomVoid)!.id;
    bridge.files.set('r.SoH', api.saveDesign(roomDesign));
    bridge.companionFile('r.SoH', JSON.stringify({ drydock: 1, surface: { textures: 'not a list', junk: 'x'.repeat(40) } }));
    await s.openPath('r.SoH');
    // After a step the worker's own text is the page's, and it left the list out with the step.
    await doc.server.tool('name_part', { id: voidId, name: 'Lower' });
    await settle();
    doc.loseWorker('out of memory');
    await settle();
    expect(bridge.recovered.length).toBe(1);
    expect(bridge.recoveredCompanions[0]).toContain('Lower');
    expect(bridge.recoveredCompanions[0]).not.toContain('junk');
    expect(bridge.recoveredLeftOut[0]).toEqual(['textures']);
  });

  it('a malformed texture list, a step, a lost worker, the reopen and a save: the file still holds the list as it was read', async () => {
    const roomDesign = api.applyEdits(api.newDesign('spacecraft', 'Roomy'), [api.addRoom({ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' })]).design;
    const voidId = roomDesign.parts.find((p) => p.type === api.PART_TYPES.RoomVoid)!.id;
    bridge.files.set('r.SoH', api.saveDesign(roomDesign));
    const text = JSON.stringify({ drydock: 1, surface: { textures: 'not a list', junk: 'x'.repeat(40) } });
    bridge.companionFile('r.SoH', text);
    await s.openPath('r.SoH');
    await doc.server.tool('name_part', { id: voidId, name: 'Lower' });
    await settle();
    // The page's memory of the companion, which the new worker opens, keeps the list.
    expect((s as unknown as { current: { companionText: string | null } }).current.companionText).toContain('junk');
    doc.loseWorker('out of memory');
    await settle();
    await s.save();
    const written = JSON.parse(bridge.companionWritten('r.SoH')!);
    expect(written.surface).toEqual({ textures: 'not a list', junk: 'x'.repeat(40) });
    expect(written.names).toBeDefined();
  });

  it('a lost worker before any step also leaves the list out of the recovery copy, and tells main', async () => {
    bridge.files.set('r.SoH', api.saveDesign(api.newDesign('spacecraft', 'Roomy')));
    bridge.companionFile('r.SoH', JSON.stringify({ drydock: 1, surface: { textures: 'not a list', junk: 'x'.repeat(40) } }));
    await s.openPath('r.SoH');
    doc.loseWorker('out of memory');
    await settle();
    expect(bridge.recoveredCompanions[0]).not.toContain('junk');
    expect(bridge.recoveredLeftOut[0]).toEqual(['textures']);
  });
});

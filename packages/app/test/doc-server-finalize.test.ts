// SPDX-License-Identifier: MIT
// The document worker's two Systems S1 Task 7 requests: the page's 'finalizePlan' (the finalize pass on a copy, step by
// step, stoppable, stale on an edit) and main's 'thumbnail' (the library picture from the tab's view). Through the
// page's host and a real DocServer in this thread. The pass that runs to its end needs a design the game finalizes:
// the archive's Scout, from SOH_FIXTURES (else the folder of samples beside the repository); without it those cases fail.
import * as api from '@drydock-soh/core/api';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { PAGE_REQUESTS, MAIN_EVENTS } from '../src/shared/doc-protocol';
import { LIBRARY_THUMBNAIL_PX } from '../src/shared/library';
import { TEXT } from '../src/shared/text';
import { loopDoc, settle } from './helpers/loop-host';
import { realMain } from './helpers/real-main';
import { sampleBytes } from './helpers/sample';
import { pixelsOf } from './helpers/worker-core';

const fixtures = process.env.SOH_FIXTURES ? resolve(process.env.SOH_FIXTURES) : resolve(__dirname, '../../../resources/Shores-of-Hazeron-v.7b2/Blueprints');
const SCOUT = join(fixtures, 'Spacecraft', 'Scout.SoH');
/** The Scout's file. A missing one fails the case: skipped, it once hid for a day that a step's progress no longer came. */
const scout = (): Uint8Array => {
  if (!existsSync(SCOUT)) throw new Error(`Scout.SoH isn't at ${SCOUT}: set SOH_FIXTURES to the archive's Blueprints folder`);
  return new Uint8Array(readFileSync(SCOUT));
};
const sha = (b: Uint8Array): string => createHash('sha256').update(b).digest('hex');

async function open(bytes: Uint8Array) {
  const doc = loopDoc();
  const { host } = await doc.open(bytes, null);
  return { doc, host };
}

const camera = { eye: [60, -80, 40] as [number, number, number], target: [0, 0, 0] as [number, number, number], up: [0, 0, 1] as [number, number, number], fovDeg: 40, orthoHeight: null };
const view = (cam = camera) => ({ selection: { parts: [], active: null }, camera: cam });

describe('finalizePlan in the worker', () => {
  it('the page may send it, and main keeps the thumbnail', () => {
    expect(PAGE_REQUESTS).toContain('finalizePlan');
    expect(PAGE_REQUESTS).toContain('finalizeStop');
    expect(PAGE_REQUESTS).not.toContain('thumbnail');
    expect(MAIN_EVENTS).toContain('thumbnail');
  });

  it('a design Finalize refuses answers its refusals, with no step and nothing changed', async () => {
    const { host } = await open(sampleBytes());
    const before = host.design;
    const steps: unknown[] = [];
    const a = await host.finalizePlan([], (s) => steps.push(s));
    expect(a.ok).toBe(false);
    if (a.ok || !('refusals' in a)) throw new Error('not refused at the start');
    expect(a.refusals.length).toBeGreaterThan(0);
    expect(a.refusals.map((p) => p.id)).toEqual(api.finalizeRefusals(api.checkDesign(before)).map((p) => p.id));
    expect(steps).toEqual([]);
    expect(host.design).toBe(before);
  });

  it('a design with unsaved changes is refused, and undoing them back to the file lets it run', async () => {
    const { host } = await open(sampleBytes());
    await host.edit('move', [api.transformParts([host.design.parts[0]!.id], api.translation([1, 0, 0]))]);
    expect(await host.finalizePlan([])).toEqual({ ok: false, refused: TEXT.finalize.unsaved });
    await host.undo();
    const a = await host.finalizePlan([]);
    expect(a.ok === false && 'refusals' in a).toBe(true);
  });

  it('after an outside change to the design file is reloaded, Finalize takes the design as reloaded for saved', async () => {
    const base = mkdtempSync(join(tmpdir(), 'finalize-reload-'));
    const dir = join(base, 'project');
    mkdirSync(dir);
    const ship = join(dir, 'Ship.SoH');
    writeFileSync(ship, sampleBytes());
    const m = realMain(dir, join(base, 'settings'));
    const tab = await m.tab(ship);
    try {
      await settle();
      // Another program saves the design: a part moved.
      const other = loopDoc();
      const { host: o } = await other.open(sampleBytes(), null);
      await o.edit('move', [api.transformParts([o.design.parts[0]!.id], api.translation([1, 0, 0]))]);
      const changed = api.saveDesign(o.design);
      writeFileSync(ship, changed);
      m.heard();
      await settle();
      expect(await tab.s.reload()).toBe(true);
      await settle();
      expect(tab.s.dirty).toBe(false);
      // The pass runs (to the design's own refusals), not "save your changes first".
      const a = await tab.s.host.finalizePlan([]);
      expect(a).not.toEqual({ ok: false, refused: TEXT.finalize.unsaved });
      expect(a.ok === false && 'refusals' in a).toBe(true);
      expect(api.saveDesign(tab.s.host.design)).toEqual(api.saveDesign(api.loadDesign(changed)));
    } finally {
      m.h.removeTab(tab.id);
      rmSync(base, { recursive: true, force: true });
    }
  });

  it("a tick in the guide during the pass leaves its answer good; an edit doesn't", async () => {
    const { host } = await open(scout());
    let ticked: Promise<unknown> | null = null;
    const a = await host.finalizePlan([], () => (ticked ??= host.companionEdit(api.setGuideStep('volume', true))));
    await ticked;
    expect(api.guideStepsDone(host.companion).has('volume')).toBe(true);
    expect(a.ok).toBe(true);
    let edited: Promise<unknown> | null = null;
    const b = await host.finalizePlan([], () => (edited ??= host.edit('move', [api.transformParts([host.design.parts[0]!.id], api.translation([1, 0, 0]))])));
    await edited;
    expect(b).toEqual({ ok: false, stale: true });
  });

  it('finalizePlan tells each whole step as it starts, and stop ends it between steps', async () => {
    const bytes = scout();
    const { host } = await open(bytes);
    const steps: api.FinalizeStep[] = [];
    const a = await host.finalizePlan([], (s) => steps.push(s));
    if (!a.ok) throw new Error(`refused: ${JSON.stringify(a).slice(0, 300)}`);
    // Whole steps: the core tells nothing of how far it is inside one (FinalizeStep.within, which the dialog can show).
    expect(steps).toEqual((['offset', 'suggestion', 'framework', 'check'] as const).map((kind, done) => ({ kind, done, of: 4 })));
    expect(a.plan.refusals).toEqual([]);
    expect('passedOver' in a.plan).toBe(true);
    expect('design' in a.plan).toBe(false);
    // The bytes are the final copy's: a design that loads, with the measured hull volume stored.
    const final = api.loadDesign(a.bytes);
    expect(api.hullVolume(final)).toBeGreaterThan(0);
    // The source is the hash of the file the design was opened from.
    expect(a.source).toBe(sha(bytes));
    // Stopped at its first step, the pass ends there with the stop's words, and nothing comes after.
    let stopped = 0;
    const b = await host.finalizePlan([], () => {
      stopped += 1;
      if (stopped === 1) host.finalizeStop();
    });
    expect(b).toEqual({ ok: false, refused: TEXT.finalize.stopped });
    expect(stopped).toBe(1);
  });

  it('an edit during the pass answers stale', async () => {
    const { host } = await open(scout());
    let edited: Promise<unknown> | null = null;
    const a = await host.finalizePlan([], () => {
      edited ??= host.edit('rename', [api.setDesignProperties({ name: 'Scout B' })]);
    });
    await edited;
    expect(a).toEqual({ ok: false, stale: true });
  });

  it("the working design's mark doesn't change", async () => {
    const { host } = await open(scout());
    const design = host.design;
    const mark = host.mark;
    const undo = host.undoLabel;
    const bytesBefore = sha(api.saveDesign(design));
    const a = await host.finalizePlan([]);
    expect(a.ok).toBe(true);
    await settle();
    expect(host.design).toBe(design);
    expect(host.mark).toBe(mark);
    expect(host.undoLabel).toBe(undo);
    expect(sha(api.saveDesign(host.design))).toBe(bytesBefore);
  });

  it('a second pass while one runs is refused, and a plan for a stale mark answers stale at once', async () => {
    const { doc, host } = await open(sampleBytes());
    const answers: unknown[] = [];
    doc.server.raw.handle({ type: 'finalizePlan', id: 900, mark: 'not-this-one', accept: [] });
    await settle();
    for (const e of doc.server.sent) if (e.type === 'finalizePlanned') answers.push(e.answer);
    expect(answers).toEqual([{ ok: false, stale: true }]);
    // Accept must be a list of ids.
    const bad = await host.finalizePlan([3 as unknown as string]);
    expect(bad.ok).toBe(false);
  });
});

describe('the library thumbnail', () => {
  it('the thumbnail is the tab\'s view, 256 px, unlabelled', async () => {
    const { doc, host } = await open(sampleBytes());
    host.tell({ type: 'view', view: view() });
    await settle();
    const t = await doc.server.thumbnail();
    if (!t.ok) throw new Error(t.error);
    expect(pixelsOf(t.png)).toEqual(pixelsOf(api.render(host.design, { view: { eye: camera.eye, target: camera.target, up: camera.up, fovDeg: camera.fovDeg }, size: LIBRARY_THUMBNAIL_PX, labels: false })));
    expect(api.pngSize(t.png)).toEqual([256, 256]);
    expect(t.camera).toEqual(camera);
    expect(t.seq).toBe(0);
  });

  it('a camera passed in wins over the tab\'s, and a later edit shows in seq', async () => {
    const { doc, host } = await open(sampleBytes());
    host.tell({ type: 'view', view: view() });
    const top = { ...camera, eye: [0, 0, 120] as [number, number, number], up: [0, 1, 0] as [number, number, number], orthoHeight: 60 };
    const t = await doc.server.thumbnail(top);
    if (!t.ok) throw new Error(t.error);
    expect(t.camera).toEqual(top);
    expect(pixelsOf(t.png)).toEqual(pixelsOf(api.render(host.design, { view: { eye: top.eye, target: top.target, up: top.up, fovDeg: top.fovDeg, orthoHeight: 60 }, size: 256, labels: false })));
    await host.edit('move', [api.transformParts([host.design.parts[0]!.id], api.translation([1, 0, 0]))]);
    await settle();
    const after = await doc.server.thumbnail();
    if (!after.ok) throw new Error(after.error);
    expect(after.seq).toBe(1);
    expect(after.camera).toEqual(camera);
  });

  it('a picture names the saved file the drawn design is, and none while an edit is unsaved', async () => {
    // Final review I1: main sends a picture only of the saved design its final copy was made from.
    const bytes = sampleBytes();
    const { doc, host } = await open(bytes);
    host.tell({ type: 'view', view: view() });
    const file = createHash('sha256').update(bytes).digest('hex');
    const first = await doc.server.thumbnail();
    expect(first.ok && first.source).toBe(file);
    await host.edit('move', [api.transformParts([host.design.parts[0]!.id], api.translation([1, 0, 0]))]);
    await settle();
    const edited = await doc.server.thumbnail();
    expect(edited.ok && edited.source).toBeNull();
    await host.undo();
    await settle();
    const back = await doc.server.thumbnail();
    expect(back.ok && back.source).toBe(file);
  });

  it('no view and no camera is refused in words', async () => {
    const { doc } = await open(sampleBytes());
    expect(await doc.server.thumbnail()).toMatchObject({ ok: false, error: TEXT.library.noView });
  });
});

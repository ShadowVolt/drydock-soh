// SPDX-License-Identifier: MIT
// The document worker's answer to the Systems tab's 'systems' request (Systems S1 Task 5): the view of the design as the
// page shows it, or as a preview's edits would give it, worked out in the worker, through the page's host and a real
// DocServer in this thread.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it, vi } from 'vitest';
import { PAGE_REQUESTS } from '../src/shared/doc-protocol';
import { TEXT } from '../src/shared/text';
import { loopDoc, settle } from './helpers/loop-host';
import { workerApi } from './helpers/worker-core';

// api.checkDesign is the full check pass the doc server runs for itself (the check worker has its own copy of core): the
// wrapper counts those calls, so a test can tell the light path of a preview from the full one.
vi.mock('../../core-rs/src/api/index', async (original) => {
  const real = await original<typeof workerApi>();
  return { ...real, checkDesign: vi.fn(real.checkDesign) };
});

/** A spacecraft whose hull holds 227 m³ with some of it given out: armor 50, fuel 20, the framework the rest. */
function designBytes(): Uint8Array {
  const d = api.newDesign('spacecraft', 'Numbers');
  const hull = api.applyEdits(d, [api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) })]).design;
  const set = api.applyEdits(hull, [api.setVolumes([{ key: 'armor', m3: 50 }, { key: 'fuel', m3: 20 }])]).design;
  return api.saveDesign(set);
}

async function open(bytes = designBytes()) {
  const doc = loopDoc();
  const { host } = await doc.open(bytes, null);
  return { doc, host };
}

describe('the Systems tab in the worker', () => {
  it('answers the view of the design as the page shows it', async () => {
    expect(PAGE_REQUESTS).toContain('systems');
    const { host } = await open();
    const a = await host.systems(125);
    expect(a.ok).toBe(true);
    if (!a.ok) return;
    const v = a.view;
    expect(v.hull).toEqual(api.hullVolumeParts(host.design));
    expect(v.allocations).toEqual(api.allocations(host.design));
    expect(v.total).toBe(api.allocatedTotal(v.allocations));
    expect(v.report).toEqual(api.reportLines(host.design, { quality: 125 }));
    expect(v.gap).toEqual(api.qualityGap(host.design, 125));
    expect(v.minQuality).toBe(api.shipReport(host.design)!.quality);
    expect(v.modules.hull).toBe(api.shipReport(host.design)!.hull.module);
    expect(v.stored).toBe(api.shipReport(host.design)!.storedHullVolume);
    expect(v.stations).toEqual({ sensors: false, shields: false });
    // The volumes add up to the hull volume, so there is nothing to fit.
    expect(v.total).toBe(v.hull.volume);
    expect(v.fit).toBeNull();
  });

  it('asks the report at the quality it is given', async () => {
    const { host } = await open();
    const lo = await host.systems(50);
    const hi = await host.systems(252);
    if (!lo.ok || !hi.ok) throw new Error('refused');
    expect(lo.view.report).toEqual(api.reportLines(host.design, { quality: 50 }));
    expect(hi.view.report).toEqual(api.reportLines(host.design, { quality: 252 }));
    expect(lo.view.report).not.toEqual(hi.view.report);
  });

  it('gives the fit when the volumes are under the hull volume, and the preview of edits with no step', async () => {
    const { host } = await open();
    const loose = await host.edit('drop', [api.setVolumes([{ key: 'framework', m3: 10 }], { rebalance: false })]);
    expect(loose).not.toBeNull();
    const before = host.design;
    const label = host.undoLabel;
    const a = await host.systems(125);
    if (!a.ok) throw new Error('refused');
    expect(a.view.total).toBeLessThan(a.view.hull.volume!);
    expect(a.view.fit).toEqual(api.fitToHull(a.view.allocations, a.view.hull.volume!));
    const p = await host.systems(125, [api.setVolumes([{ key: 'armor', m3: 120 }])]);
    if (!p.ok) throw new Error('refused');
    expect(p.view.allocations.find((x) => x.key === 'armor')!.m3).toBe(120);
    // Nothing was done to the design: the same object, the same step.
    expect(host.design).toBe(before);
    expect(host.undoLabel).toBe(label);
    expect(api.allocations(host.design).find((x) => x.key === 'armor')!.m3).toBe(50);
  });

  it('answers a preview that core refuses with its words', async () => {
    const { host } = await open();
    const a = await host.systems(125, [api.setModule('hull', 1)]);
    expect(a.ok).toBe(false);
    if (a.ok || !('refused' in a)) throw new Error('not refused');
    expect(a.refused).toMatch(/module/i);
  });

  it('refuses a quality outside 1 to 255 instead of computing', async () => {
    const { host } = await open();
    for (const q of [0, 256, 1.5]) {
      const a = await host.systems(q);
      expect(a.ok).toBe(false);
      expect('refused' in a).toBe(true);
    }
  });

  it('says a hull past the size limit has no volume, and offers no fit', async () => {
    const d = api.newDesign('spacecraft', 'Far');
    const far = api.applyEdits(d, [api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [10000, 10, 10]) })]).design;
    const { host } = await open(api.saveDesign(far));
    const a = await host.systems(125);
    if (!a.ok) throw new Error('refused');
    expect(a.view.hull.volume).toBeNull();
    expect(a.view.hull.outOfBounds.length).toBeGreaterThan(0);
    expect(a.view.fit).toBeNull();
  });

  it('drops an answer for a design that moved on: a late request is stale', async () => {
    const { doc, host } = await open();
    doc.holdPage();
    const asked = host.systems(125);
    // Another step lands in the worker before the request does.
    doc.server.send({ type: 'edit', id: 900, label: 'rename', edits: [api.setDesignProperties({ name: 'Moved' })] });
    await settle();
    doc.releasePage();
    expect(await asked).toEqual({ ok: false, stale: true });
  });

  /** A design with a hull, a fire control station, a shield station and a turret (new, so it holds no module yet). */
  function crewBytes(): { bytes: Uint8Array; bay: number; helm: number; turret: number } {
    let d = api.applyEdit(api.newDesign('spacecraft', 'Crew'), api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-60, -60, -20], [60, 60, 20])) })).design;
    d = api.applyEdit(d, api.addPartOfType('StationFireControl', { at: [0, 12, 2.4], facing: [0, 1, 0] }, {}, { group: 'Bridge' })).design;
    const bay = d.parts.at(-1)!.id;
    d = api.applyEdit(d, api.addPartOfType('StationHelm', { at: [6, 12, 2.4], facing: [0, 1, 0] }, {}, { group: 'Bridge' })).design;
    const helm = d.parts.at(-1)!.id;
    d = api.applyEdit(d, api.addPartOfType('Turret', { faces: api.box([10, 0, 0], [14, 6, 8]) }, {}, { group: 'Gun' })).design;
    return { bytes: api.saveDesign(d), bay, helm, turret: d.parts.at(-1)!.id };
  }

  it('answers who crews the ship as core gives it', async () => {
    const { bytes } = crewBytes();
    const { host } = await open(bytes);
    const a = await host.systems(125);
    if (!a.ok) throw new Error('refused');
    // The answer holds no crew: its checks take long, so the Crew section is asked for apart, and is core's own for the design.
    expect(a.view.crew).toBeNull();
    const c = await host.systemsCrew(125);
    expect(c).toEqual({ ok: true, crew: api.crewRoles(host.design, { quality: 125 }) });
    // The answer to a plain request carries no preview figures.
    expect(a.view.problems).toBeUndefined();
  });

  it('a preview names the checks its edits would start and clear, with no step', async () => {
    const { bytes, turret } = crewBytes();
    const { host } = await open(bytes);
    const label = host.undoLabel;
    const before = host.design;
    const fit = api.partModule(host.design, turret)!.fits[0]!;
    const edit = api.setPartModule(turret, fit.cid);
    const a = await host.systems(125, [edit]);
    if (!a.ok) throw new Error('refused');
    const delta = api.checkDelta(api.checkDesign(before).problems, api.checkDesign(api.applyEdit(before, edit).design).problems);
    expect(a.view.problems).toEqual({ starts: delta.added.map((p) => p.title), clears: delta.resolved.map((p) => p.title) });
    // A turret with no module is refused by Finalize; fitting one clears that check, so the preview says so.
    expect(delta.resolved.map((p) => p.id)).toContain('turret-no-module');
    expect(a.view.problems!.clears.length).toBeGreaterThan(0);
    // A preview leaves the Crew section out (the hover does not draw it), which the full checks would have cost.
    expect(a.view.crew).toBeNull();
    expect(host.design).toBe(before);
    expect(host.undoLabel).toBe(label);
    // Asking the same design twice gives the same answer.
    const again = await host.systems(125, [edit]);
    expect(again.ok && again.view.problems).toEqual(a.view.problems);
  });

  it('answers the report and the volumes before the checks finish, and the Crew section after them', async () => {
    const { bytes } = crewBytes();
    const { doc, host } = await open(bytes);
    await settle();
    doc.checker.hold();
    await host.edit('rename', [api.setDesignProperties({ name: 'Crew 2' })]);
    await settle();
    // The checks of this design are out and held; the view does not wait for them.
    const a = await host.systems(125);
    if (!a.ok) throw new Error('refused');
    expect(a.view.crew).toBeNull();
    expect(a.view.report).toEqual(api.reportLines(host.design, { quality: 125 }));
    expect(a.view.allocations).toEqual(api.allocations(host.design));
    let crew: Awaited<ReturnType<typeof host.systemsCrew>> | null = null;
    const asked = host.systemsCrew(125).then((c) => (crew = c));
    await settle();
    expect(crew).toBeNull();
    for (let i = 0; i < 4; i++) {
      doc.checker.release();
      await settle();
    }
    await asked;
    expect(crew).toEqual({ ok: true, crew: api.crewRoles(host.design, { quality: 125 }) });
  });

  it('drops the Crew section of a design that was edited while its checks ran', async () => {
    const { bytes, bay } = crewBytes();
    const { doc, host } = await open(bytes);
    await settle();
    doc.checker.hold();
    await host.edit('rename', [api.setDesignProperties({ name: 'Crew 2' })]);
    await settle();
    let first: Awaited<ReturnType<typeof host.systemsCrew>> | null = null;
    const asked = host.systemsCrew(125).then((c) => (first = c));
    await settle();
    expect(first).toBeNull();
    // The edit lands while the checks run: the answer for the old design must never show for the new one.
    await host.edit('delete the fire control station', [api.deletePart(bay)]);
    await settle();
    for (let i = 0; i < 6; i++) {
      doc.checker.release();
      await settle();
    }
    await asked;
    expect(first).toEqual({ ok: false, stale: true });
    // The new design's own answer is for the new design.
    const now = await host.systemsCrew(125);
    if (!now.ok) throw new Error('refused');
    expect(now.crew).toEqual(api.crewRoles(host.design, { quality: 125 }));
    expect(now.crew.rows.some((r) => r.part === bay)).toBe(false);
  });

  it('runs the checks of a design once: the window\'s check is the one the Crew section reads, and a second ask reuses it', async () => {
    const { bytes } = crewBytes();
    const { doc, host } = await open(bytes);
    await settle();
    const sent = doc.checker.checks;
    expect(sent).toBeGreaterThan(0);
    const one = await host.systemsCrew(125);
    const two = await host.systemsCrew(125);
    const other = await host.systemsCrew(200);
    expect(one.ok && two.ok && other.ok).toBe(true);
    expect(one).toEqual(two);
    // No check job went out for the Crew section: the window's own check of this design answered it.
    expect(doc.checker.checks).toBe(sent);
    // A step that changes only the companion (the chosen quality) leaves the design as it was: its checks stand.
    const home = host.design;
    await host.edit('quality', [], { companion: api.setQuality(150) });
    await settle();
    expect(host.design).toBe(home);
    const now = doc.checker.checks;
    const back = await host.systemsCrew(125);
    expect(back).toEqual(one);
    expect(doc.checker.checks).toBe(now);
  });

  it('a preview of only a module or the volumes runs no full check, and one that moves, deletes or adds a part runs them', async () => {
    const { bytes, helm, turret } = crewBytes();
    const { host } = await open(bytes);
    await settle();
    const spy = vi.mocked(workerApi.checkDesign);
    const before = host.design;
    const names = (d: api.Design, e: api.Edit): ReturnType<typeof api.checkDelta> => api.checkDelta(api.checkDesign(before).problems, api.checkDesign(api.applyEdit(d, e).design).problems);
    const titles = (x: ReturnType<typeof api.checkDelta>): { starts: string[]; clears: string[] } => ({ starts: x.added.map((p) => p.title), clears: x.resolved.map((p) => p.title) });
    const lightTitles = (e: api.Edit): { starts: string[]; clears: string[] } => titles(api.checkDelta(api.systemChecks(before), api.systemChecks(api.applyEdit(before, e).design)));

    for (const edit of [api.setPartModule(turret, api.partModule(before, turret)!.fits[0]!.cid), api.setVolumes([{ key: 'armor', m3: 40 }])]) {
      spy.mockClear();
      const a = await host.systems(125, [edit]);
      expect(a.ok, edit.op).toBe(true);
      expect(spy, edit.op).not.toHaveBeenCalled();
    }
    // Each of these changes a check the system checks alone don't show, so the full delta differs from the light one.
    const hull = api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([200, 200, 200], [260, 260, 240])) });
    for (const edit of [api.transformParts([helm], api.translation([500, 0, 0])), api.deletePart(helm), hull]) {
      const want = titles(names(before, edit));
      expect(want, edit.op).not.toEqual(lightTitles(edit));
      spy.mockClear();
      const a = await host.systems(125, [edit]);
      if (!a.ok) throw new Error('refused');
      expect(spy, edit.op).toHaveBeenCalled();
      expect(a.view.problems, edit.op).toEqual(want);
    }
  });

  it('a hover of a structure or a streamlining runs no full check', async () => {
    const { host } = await open();
    await settle();
    const spy = vi.mocked(workerApi.checkDesign);
    for (const edit of [api.setDesignProperties({ streamlining: 2 }), api.setDesignProperties({ structure: api.SPACECRAFT_STRUCTURES.Station })]) {
      spy.mockClear();
      const a = await host.systems(125, [edit]);
      expect(a.ok, JSON.stringify(edit)).toBe(true);
      expect(spy, JSON.stringify(edit)).not.toHaveBeenCalled();
    }
  });

  it('a hover of a hold volume shows the hold note the full check shows, and runs no full check', async () => {
    const { host } = await open();
    const spy = vi.mocked(workerApi.checkDesign);
    const before = host.design;
    const note = 'No room void gives access to the hold.';
    // No hold in the design as it is; the edit gives it some, so the note starts.
    expect(api.checkDesign(before).problems.map((p) => p.title)).not.toContain(note);
    const edit = api.setVolumes([{ key: 'hold', m3: 30 }]);
    const full = api.checkDelta(api.checkDesign(before).problems, api.checkDesign(api.applyEdit(before, edit).design).problems);
    expect(full.added.map((p) => p.title)).toContain(note);
    spy.mockClear();
    const a = await host.systems(125, [edit]);
    if (!a.ok) throw new Error('refused');
    expect(spy).not.toHaveBeenCalled();
    expect(a.view.problems!.starts).toContain(note);
    expect(a.view.problems).toEqual({ starts: full.added.map((p) => p.title), clears: full.resolved.map((p) => p.title) });
    // The other way: a design that has the hold and the note, and a hover that takes the hold away, clears it.
    const held = api.applyEdit(before, edit).design;
    const { host: h2 } = await open(api.saveDesign(held));
    const gone = await h2.systems(125, [api.setVolumes([{ key: 'hold', m3: 0 }])]);
    if (!gone.ok) throw new Error('refused');
    expect(gone.view.problems!.clears).toContain(note);
  });

  it('answers the Crew section as refused, in the check worker\'s words, when no check worker is coming', async () => {
    const { doc, host } = await open();
    await settle();
    doc.server.send({ type: 'checksUnavailable' });
    await settle();
    // A design edited since, so the old job is no answer.
    await host.edit('rename', [api.setDesignProperties({ name: 'Unchecked' })]);
    await settle();
    const c = await host.systemsCrew(125);
    expect(c).toEqual({ ok: false, refused: TEXT.checks.unavailable });
  }, 10_000);

  it('answers a Crew ask whose design moved before it arrived as stale, without waiting on any check', async () => {
    const { doc, host } = await open();
    await settle();
    doc.holdPage();
    doc.checker.hold();
    const asked = host.systemsCrew(125);
    doc.server.send({ type: 'edit', id: 901, label: 'rename', edits: [api.setDesignProperties({ name: 'Moved' })] });
    await settle();
    doc.releasePage();
    // The checks of the new design are held, so an ask that waited on them would never answer.
    expect(await asked).toEqual({ ok: false, stale: true });
  }, 10_000);
});

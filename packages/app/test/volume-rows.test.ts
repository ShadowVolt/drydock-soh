// SPDX-License-Identifier: MIT
// The Systems tab's volume rows and the slider drag (Systems S1 Task 5), over a real document worker in this thread.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import type { SystemsView } from '../src/shared/doc-protocol';
import { changedLines, fromTo, groupDigits, parseTyped, readTyped, VolumeDrag, volumeRows, type DragEnd } from '../src/renderer/systems/volume-rows';
import { systemsView } from '../src/worker/systems-view';
import { loopDoc, settle } from './helpers/loop-host';

/** A hull holding 227 m³ with armor 50 and fuel 20 given out and the framework the rest. */
function designBytes(more: api.Edit[] = []): Uint8Array {
  const hull = api.applyEdits(api.newDesign('spacecraft', 'Numbers'), [api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) })]).design;
  return api.saveDesign(api.applyEdits(hull, [api.setVolumes([{ key: 'armor', m3: 50 }, { key: 'fuel', m3: 20 }]), ...more]).design);
}

async function open() {
  const doc = loopDoc();
  const { host } = await doc.open(designBytes(), null);
  return { doc, host };
}

const amounts = (d: api.Design): Record<string, number> => Object.fromEntries(api.allocations(d).map((a) => [a.key, a.m3]));
const bytes = (host: { design: api.Design }): Uint8Array => api.saveDesign(host.design);

function drag(host: Awaited<ReturnType<typeof open>>['host'], key: api.VolumeKey = 'armor') {
  const ended: DragEnd[] = [];
  const refused: unknown[] = [];
  const d = new VolumeDrag(host, key, amounts(host.design)[key]!, 'Set Armor volume', { changed: () => undefined, refused: (e) => refused.push(e), ended: (w) => ended.push(w) });
  return { d, ended, refused };
}

describe('from what to what', () => {
  const say = (a: string, b: string): string => `${a} to ${b}`;
  it('says only what differs twice, and a unit once', () => {
    expect(fromTo('206m/sec² Acceleration', '231m/sec² Acceleration', say)).toBe('206 to 231m/sec² Acceleration');
    expect(fromTo('Armor 0.28 Absorbs 11%+14hp Damage', 'Armor 0.3 Absorbs 12%+15hp Damage', say, true)).toBe('0.28 to 0.3 Absorbs 11%+14hp to 12%+15hp Damage');
    expect(fromTo('5,297 Units of Hydrogen (H²)', '5,297 Units of Hydrogen (H²)', say, true)).toBe('5,297 Units of Hydrogen (H²)');
    expect(fromTo('Armor 0.28', 'Armor 0.28 Absorbs 1hp', say)).toBe('Armor 0.28 Absorbs 1hp');
  });
});

describe('typed values', () => {
  it('reads grouped digits, holds the value to the hull volume and refuses what is no number', () => {
    expect(groupDigits(1250000)).toBe('1,250,000');
    expect(parseTyped('1,250,000', 9_000_000)).toBe(1250000);
    expect(parseTyped(' 1 250 000 ', 9_000_000)).toBe(1250000);
    expect(parseTyped('12.6', 100)).toBe(13);
    expect(parseTyped('5000', 227)).toBe(227);
    expect(parseTyped('0', 227)).toBe(0);
    for (const bad of ['abc', '', '-5', '1e3', '12x']) expect(parseTyped(bad, 227)).toBeNull();
  });

  it('reads a decimal comma and dots as thousands as the person meant, or refuses with a reason', () => {
    const big = 9_000_000;
    // A decimal comma or point is rounded as any decimal is.
    expect(parseTyped('12,5', big)).toBe(13);
    expect(parseTyped('12,4', big)).toBe(12);
    expect(parseTyped('1,25', big)).toBe(1);
    // Dots as thousands marks, alone or with a decimal comma.
    expect(parseTyped('1.250.000', big)).toBe(1250000);
    expect(parseTyped('1.250,5', big)).toBe(1251);
    expect(parseTyped('1,250.4', big)).toBe(1250);
    expect(parseTyped('1,250', big)).toBe(1250);
    // A leading zero before a lone comma or dot is a decimal, whatever follows it: "0,500" is a half, not five hundred.
    expect(parseTyped('0,500', big)).toBe(1);
    expect(parseTyped('0,250', big)).toBe(0);
    expect(parseTyped('0.500', big)).toBe(1);
    // What can't be told apart or isn't a grouping is refused with its reason, never read as something else.
    // Zero can't head a thousands group: "0.500.000" is no grouping, so it is refused, never read as 500,000.
    for (const bad of ['0.500.000', '0,500,000', '0.500,5', '012.500.000']) {
      expect(parseTyped(bad, big), bad).toBeNull();
      expect(readTyped(bad, big), bad).toEqual({ ok: false, why: 'separators' });
    }
    expect(parseTyped('1.500.000', big)).toBe(1500000);
    expect(parseTyped('10.500.000', 99_000_000)).toBe(10500000);
    for (const bad of ['1.250', '1.2.3', '1,25,000', '1,2.3,4', '1.250,5,5']) {
      expect(parseTyped(bad, big)).toBeNull();
      expect(readTyped(bad, big)).toEqual({ ok: false, why: 'separators' });
    }
    expect(readTyped('abc', big)).toEqual({ ok: false, why: 'notNumber' });
    expect(readTyped('12,5', big)).toEqual({ ok: true, value: 13 });
  });
});

describe('the rows', () => {
  const view = (more: api.Edit[] = [], quality = 125): SystemsView => {
    const d = api.loadDesign(designBytes(more));
    return systemsView(d, quality)!;
  };

  it("list the systems in the game's order with the report's figure on the row", () => {
    const rows = volumeRows(view());
    expect(rows.map((r) => r.key)).toEqual(['framework', 'armor', 'capacitor', 'cryo', 'fuel', 'hold', 'lifeSupport', 'maneuverDrive', 'powerPlant']);
    expect(rows.find((r) => r.key === 'armor')!.m3).toBe(50);
    expect(rows.find((r) => r.key === 'framework')!.framework).toBe(true);
    expect(rows.find((r) => r.key === 'armor')!.figure).toMatch(/^Armor/);
    expect(rows.find((r) => r.key === 'framework')!.figure).toMatch(/^Framework \d+%/);
  });

  it("follow the game's Design Properties order: the systems, then the FTL drives, then the bays, each by part id", () => {
    const v = view();
    const extra = (key: string): { key: string; m3: number } => ({ key, m3: 1 });
    const shuffled = [extra('bay:30'), extra('shields'), extra('ftl:12'), ...v.allocations.filter((a) => a.key !== 'sensors' && a.key !== 'shields'), extra('bay:4'), extra('sensors'), extra('ftl:3')].reverse();
    const rows = volumeRows({ ...v, allocations: shuffled as unknown as SystemsView['allocations'] });
    expect(rows.map((r) => r.key)).toEqual([
      'framework', 'armor', 'capacitor', 'cryo', 'fuel', 'hold', 'lifeSupport', 'maneuverDrive', 'powerPlant', 'sensors', 'shields',
      'ftl:3', 'ftl:12', 'bay:4', 'bay:30',
    ]);
  });

  it('show sensors and shields with a station or with a volume left in them', () => {
    expect(volumeRows(view()).some((r) => r.key === 'sensors' || r.key === 'shields')).toBe(false);
    const withVolume = view([api.setVolumes([{ key: 'sensors', m3: 10 }])]);
    expect(volumeRows(withVolume).find((r) => r.key === 'sensors')!.m3).toBe(10);
    const withStation: SystemsView = { ...view(), stations: { sensors: true, shields: false } };
    expect(volumeRows(withStation).find((r) => r.key === 'sensors')!.m3).toBe(0);
    expect(volumeRows(withStation).some((r) => r.key === 'shields')).toBe(false);
  });

  it('name the report lines a change would alter', () => {
    const say = { changed: (n: string, w: string) => `${n} <- ${w}`, added: (n: string) => `+${n}`, gone: (w: string) => `-${w}` };
    const a = view([], 125).report;
    const b = view([api.setVolumes([{ key: 'armor', m3: 120 }])], 125).report;
    const out = changedLines(b, a, say);
    expect(out.length).toBeGreaterThan(0);
    expect(out.some((l) => l.includes('<-') && l.includes('Armor'))).toBe(true);
    expect(changedLines(a, a, say)).toEqual([]);
  });
});

describe('a slider drag', () => {
  it('out and back is no step and restores every row', async () => {
    const { host } = await open();
    const before = bytes(host);
    const { d, ended } = drag(host);
    await d.move(150);
    expect(amounts(host.design).armor).toBe(150);
    await d.move(90);
    await d.move(50);
    await d.finish();
    expect(amounts(host.design)).toEqual(amounts(api.loadDesign(before)));
    expect(bytes(host)).toEqual(before);
    expect(host.undoLabel).toBeNull();
    expect(ended).toEqual(['done']);
  });

  it('a step taken back at a version that another step came after is refused, and both steps stay', async () => {
    const { host } = await open();
    const { d } = drag(host);
    await d.move(150);
    const mine = host.lastVersion;
    await host.edit('rename', [api.setDesignProperties({ name: 'Later' })]);
    await expect(host.undo({ forget: true, version: mine! })).rejects.toThrow(api.AMEND_STALE);
    expect(amounts(host.design).armor).toBe(150);
    expect(host.undoLabel).toBe('rename');
  });

  it('out, back and out again is one undo step', async () => {
    const { host } = await open();
    const before = bytes(host);
    const { d } = drag(host);
    await d.move(150);
    await d.move(50);
    await d.move(120);
    await d.finish();
    expect(amounts(host.design).armor).toBe(120);
    await host.undo();
    expect(host.undoLabel).toBeNull();
    expect(bytes(host)).toEqual(before);
  });

  it('works each value from the value the drag began with, so the others come back', async () => {
    const { host } = await open();
    const before = amounts(host.design);
    const { d } = drag(host);
    await d.move(227);
    expect(amounts(host.design).framework).toBe(0);
    await d.move(60);
    await d.finish();
    // Armor 60: only the framework gave 10, as from the start.
    expect(amounts(host.design)).toEqual({ ...before, armor: 60, framework: before.framework! - 10 });
  });

  it('keeps only the newest value while a request is out', async () => {
    const { host } = await open();
    const { d } = drag(host);
    const sent: Promise<void>[] = [d.move(70), d.move(80), d.move(90), d.move(100)];
    await Promise.all(sent);
    await d.finish();
    expect(amounts(host.design).armor).toBe(100);
    await host.undo();
    expect(host.undoLabel).toBeNull();
  });

  it('ends on an undo during the drag, and the next drag starts from what is shown', async () => {
    const { host } = await open();
    const before = bytes(host);
    const { d, ended } = drag(host);
    await d.move(150);
    await d.flush();
    await host.undo();
    await d.move(200);
    expect(ended).toEqual(['stale']);
    expect(bytes(host)).toEqual(before);
    // The next drag begins from the 50 on show, and is a step of its own.
    const next = drag(host);
    await next.d.move(100);
    await next.d.finish();
    expect(amounts(host.design).armor).toBe(100);
    await host.undo();
    expect(bytes(host)).toEqual(before);
  });

  it("doesn't overwrite Claude's edit made during the drag", async () => {
    const { doc, host } = await open();
    const { d, ended } = drag(host);
    await d.move(150);
    // The first call is told what the user did by hand (the drag's step); the second is Claude's edit.
    await doc.server.tool('set_volumes', { volumes: { fuel: 30 } }).catch(() => undefined);
    await doc.server.tool('set_volumes', { volumes: { fuel: 30 } });
    await settle();
    await d.move(160);
    expect(ended).toEqual(['stale']);
    const now = amounts(host.design);
    expect(now.fuel).toBe(30);
    expect(now.armor).toBe(150);
  });

  it('two drags in a row are two steps', async () => {
    const { host } = await open();
    const before = bytes(host);
    for (const to of [100, 140]) {
      const { d } = drag(host);
      await d.move(to);
      await d.finish();
    }
    expect(amounts(host.design).armor).toBe(140);
    await host.undo();
    expect(amounts(host.design).armor).toBe(100);
    await host.undo();
    expect(bytes(host)).toEqual(before);
  });

  it('Esc puts the start value back and leaves no step', async () => {
    const { host } = await open();
    const before = bytes(host);
    const { d, ended } = drag(host);
    await d.move(150);
    await d.move(190);
    await d.cancel();
    expect(bytes(host)).toEqual(before);
    expect(host.undoLabel).toBeNull();
    expect(ended).toEqual(['cancelled']);
  });

  it('Esc leaves no redo entry, and the redo the drag cleared is back as it was', async () => {
    const { host } = await open();
    await host.edit('Set Armor volume', api.handEdits([api.setVolumes([{ key: 'armor', m3: 60 }])], host.companion));
    await host.undo();
    const was = { redo: host.redoLabel, undo: host.undoLabel, bytes: bytes(host), history: await host.history() };
    expect(was.redo).toBe('Set Armor volume');
    const { d } = drag(host);
    await d.move(150);
    expect(host.redoLabel).toBeNull();
    await d.cancel();
    expect(host.redoLabel).toBe(was.redo);
    expect(host.undoLabel).toBe(was.undo);
    expect(bytes(host)).toEqual(was.bytes);
    expect(await host.history()).toEqual(was.history);
    await host.redo();
    expect(amounts(host.design).armor).toBe(60);
  });

  it("after Esc the hand-edit note names the cancelled drag, not an older redo that came back", async () => {
    const { doc, host } = await open();
    await host.edit('Earlier step', api.handEdits([api.setVolumes([{ key: 'armor', m3: 60 }])], host.companion));
    await host.undo();
    await doc.server.tool('get_design_summary', {}); // Claude has seen the undo of the earlier step
    const { d } = drag(host);
    await d.move(150);
    await d.cancel();
    const r = (await doc.server.tool('get_design_summary', {})) as { text: string };
    expect(r.text).toContain('"Set Armor volume"');
    expect(r.text).not.toContain('Earlier step');
  });

  it('an undo or redo of a step made after a drag clears what the drag cut off, so a later forgotten step cannot splice it back', async () => {
    const { host } = await open();
    await host.edit('Earlier step', api.handEdits([api.setVolumes([{ key: 'armor', m3: 60 }])], host.companion));
    await host.undo();
    const { d } = drag(host);
    await d.move(150);
    await d.finish(); // the drag's step cut the redo off
    await host.undo();
    await host.redo();
    const was = await host.history();
    const { d: later } = drag(host);
    await later.move(140);
    await later.cancel();
    expect(await host.history()).toEqual(was);
    expect(host.redoLabel).toBeNull();
  });

  it('a drag out and back, let go at the start, leaves no redo entry either', async () => {
    const { host } = await open();
    const was = { bytes: bytes(host), history: await host.history() };
    const { d } = drag(host);
    await d.move(150);
    await d.move(50);
    await d.finish();
    expect(host.redoLabel).toBeNull();
    expect(host.undoLabel).toBeNull();
    expect(bytes(host)).toEqual(was.bytes);
    expect(await host.history()).toEqual(was.history);
    // Redo does nothing, and an undo and redo after the next drag are exact.
    expect(await host.redo()).toBeNull();
    const next = drag(host);
    await next.d.move(100);
    await next.d.finish();
    const after = bytes(host);
    await host.undo();
    expect(bytes(host)).toEqual(was.bytes);
    await host.redo();
    expect(bytes(host)).toEqual(after);
  });

  it("Esc after Claude's edit leaves Claude's step and the drag's step alone", async () => {
    const { doc, host } = await open();
    const { d, ended } = drag(host);
    await d.move(150);
    await doc.server.tool('set_volumes', { volumes: { fuel: 30 } }).catch(() => undefined);
    await doc.server.tool('set_volumes', { volumes: { fuel: 30 } });
    await settle();
    const label = host.undoLabel;
    const shown = bytes(host);
    await d.cancel();
    expect(ended).toEqual(['stale']);
    expect(bytes(host)).toEqual(shown);
    expect(host.undoLabel).toBe(label);
    expect(host.redoLabel).toBeNull();
    expect(amounts(host.design)).toMatchObject({ fuel: 30, armor: 150 });
  });

  it('Esc drops the value that waits: no request is made for it', async () => {
    const { host } = await open();
    const before = bytes(host);
    const amended: number[] = [];
    const watched = Object.create(host, { amend: { value: (...a: Parameters<typeof host.amend>) => (amended.push(1), host.amend(...a)) } }) as typeof host;
    const { d } = drag(watched);
    const first = d.move(150);
    void d.move(190);
    await d.cancel();
    await first;
    expect(amended).toEqual([]);
    expect(bytes(host)).toEqual(before);
    expect(host.redoLabel).toBeNull();
  });

  it('letting go with a request out waits for it, and for the newest value after it', async () => {
    const { host } = await open();
    const { d, ended } = drag(host);
    void d.move(150);
    void d.move(190);
    const done = d.finish();
    // Nothing has ended while the first request is still out.
    expect(ended).toEqual([]);
    await done;
    expect(ended).toEqual(['done']);
    expect(amounts(host.design).armor).toBe(190);
    await host.undo();
    expect(host.undoLabel).toBeNull();
  });
});

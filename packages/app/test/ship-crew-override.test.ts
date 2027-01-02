// SPDX-License-Identifier: MIT
// Builder UI and tag-edit contract for ship-wide NPC crew count override (`#osm1-x-immersive-npcs-crew-n{count}`).
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  NPC_CREW_MAX,
  NPC_CREW_MIN,
  NPC_CREW_TAG_PREFIX,
  formatShipCrewTag,
  parseShipCrewTag,
  readShipCrewOverride,
  setShipCrewOverrideEdits,
} from '../src/renderer/systems/ship-crew-override';
import { Selection } from '../src/renderer/view/picking';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { loopDoc, settle } from './helpers/loop-host';
import type { LoopDoc } from './helpers/loop-host';
import type { DocumentHost } from '../src/renderer/worker-host';

vi.mock('../src/renderer/model/model-workspace', async (load) => {
  const real = await load<typeof import('../src/renderer/model/model-workspace')>();
  return { ...real, viewFrame: () => new FakeEl('div') };
});

function hullDesign(extra: api.Edit[] = []): api.Design {
  const base = api.applyEdits(api.newDesign('spacecraft', 'CrewTest'), [
    api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
  ]).design;
  return extra.length ? api.applyEdits(base, extra).design : base;
}

function fakeJobs() {
  const told = new Set<() => void>();
  return {
    element: new FakeEl('div'),
    now: 'ship',
    set(job: string): void {
      this.now = job;
      for (const fn of [...told]) fn();
    },
    onChange: (fn: () => void) => (told.add(fn), () => void told.delete(fn)),
  };
}

describe('ship NPC crew override helpers', () => {
  it('returns null when absent and parses canonical and hand-typed crew tags with 0..120 clamping', () => {
    expect(readShipCrewOverride(hullDesign())).toBeNull();
    expect(readShipCrewOverride(null)).toBeNull();

    expect(parseShipCrewTag('')).toBeNull();
    expect(parseShipCrewTag('Bridge #osd1-nav')).toBeNull();
    expect(parseShipCrewTag(`${NPC_CREW_TAG_PREFIX}-abc`)).toBeNull();
    expect(parseShipCrewTag(`${NPC_CREW_TAG_PREFIX}-n`)).toBeNull();

    expect(parseShipCrewTag('#osm1-x-immersive-npcs-crew-n0')).toBe(0);
    expect(parseShipCrewTag('#osm1-x-immersive-npcs-crew-n12')).toBe(12);
    expect(parseShipCrewTag('#osm1-x-immersive-npcs-crew-n120')).toBe(120);
    expect(parseShipCrewTag('#osm1-x-immersive-npcs-crew-12')).toBe(12);
    expect(parseShipCrewTag('#osm1-x-immersive-npcs-crew-0')).toBe(0);
    expect(parseShipCrewTag('Bridge #osd1-nav #osm1-x-immersive-npcs-crew-n24')).toBe(24);
    expect(parseShipCrewTag('#osm1-x-immersive-npcs-crew-n250')).toBe(NPC_CREW_MAX);
    expect(parseShipCrewTag('#osm1-x-immersive-npcs-crew-999')).toBe(NPC_CREW_MAX);
    expect(parseShipCrewTag('#osm1-x-immersive-npcs-crew--5')).toBeNull();
    expect(parseShipCrewTag('#osm1-x-immersive-npcs-crew-n-3')).toBeNull();
    expect(parseShipCrewTag('#OSM1-X-IMMERSIVE-NPCS-CREW-N12')).toBeNull();
    expect(parseShipCrewTag('#osm1-x-immersive-npcs-crew-N12')).toBeNull();

    expect(formatShipCrewTag(0)).toBe('#osm1-x-immersive-npcs-crew-n0');
    expect(formatShipCrewTag(24)).toBe('#osm1-x-immersive-npcs-crew-n24');
    expect(formatShipCrewTag(999)).toBe('#osm1-x-immersive-npcs-crew-n120');
    expect(formatShipCrewTag(-7)).toBe('#osm1-x-immersive-npcs-crew-n0');

    const withHandTyped = hullDesign([
      api.addPartOfType('Mesh', { faces: api.box([-1, -1, -1], [1, 1, 1]) }, undefined, {
        group: '#osm1-x-immersive-npcs-crew-12',
      }),
    ]);
    expect(readShipCrewOverride(withHandTyped)).toBe(12);

    const withIgnoredTags = hullDesign([
      api.addPartOfType('Mesh', { faces: api.box([-1, -1, -1], [1, 1, 1]) }, undefined, {
        group: '#osm1-x-immersive-npcs-crew--5 #osm1-x-immersive-npcs-crew-n-3 #OSM1-X-IMMERSIVE-NPCS-CREW-N12 #osm1-x-immersive-npcs-crew-N12',
      }),
    ]);
    expect(readShipCrewOverride(withIgnoredTags)).toBeNull();
  });

  it('creates a hidden Mesh marker for 0/24, updates in place without duplicates, and deletes marker on Auto (null)', () => {
    const start = hullDesign();
    const startCount = start.parts.length;

    // Setting 0 creates one hidden Mesh marker with #osm1-x-immersive-npcs-crew-n0.
    const edits0 = setShipCrewOverrideEdits(start, 0);
    expect(edits0.length).toBeGreaterThan(0);
    const d0 = api.applyEdits(start, edits0).design;
    expect(d0.parts.length).toBe(startCount + 1);
    expect(readShipCrewOverride(d0)).toBe(0);
    const marker0 = d0.parts.find((p) => (p.header.group ?? '').includes(NPC_CREW_TAG_PREFIX));
    expect(marker0).toBeDefined();
    expect(api.partTypeName(marker0!.type)).toBe('Mesh');
    expect((marker0!.header.bits & api.BIT_HIDE) !== 0).toBe(true);
    expect(marker0!.header.group).toBe('#osm1-x-immersive-npcs-crew-n0');

    // Changing to 24 updates the same marker in place (no duplicate parts).
    const edits24 = setShipCrewOverrideEdits(d0, 24);
    const d24 = api.applyEdits(d0, edits24).design;
    expect(d24.parts.length).toBe(startCount + 1);
    expect(readShipCrewOverride(d24)).toBe(24);
    const marker24 = d24.parts.find((p) => p.id === marker0!.id);
    expect(marker24?.header.group).toBe('#osm1-x-immersive-npcs-crew-n24');
    expect((marker24!.header.bits & api.BIT_HIDE) !== 0).toBe(true);

    // Changing to 8 updates in place again.
    const d8 = api.applyEdits(d24, setShipCrewOverrideEdits(d24, 8)).design;
    expect(d8.parts.length).toBe(startCount + 1);
    expect(readShipCrewOverride(d8)).toBe(8);
    expect(d8.parts.find((p) => p.id === marker0!.id)?.header.group).toBe('#osm1-x-immersive-npcs-crew-n8');

    // Setting the same value is a no-op.
    expect(setShipCrewOverrideEdits(d8, 8)).toEqual([]);

    // Setting null ("Auto") deletes the dedicated hidden marker cleanly.
    const editsAuto = setShipCrewOverrideEdits(d8, null);
    expect(editsAuto.length).toBeGreaterThan(0);
    const dAuto = api.applyEdits(d8, editsAuto).design;
    expect(dAuto.parts.length).toBe(startCount);
    expect(readShipCrewOverride(dAuto)).toBeNull();
    expect(setShipCrewOverrideEdits(dAuto, null)).toEqual([]);
  });

  it('preserves room prefix and sibling tags on a real part when updating or clearing to Auto', () => {
    const start = hullDesign([
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [2, 2, 2]) }, undefined, {
        group: 'Bridge #osd1-nav #osm1-x-immersive-npcs-crew-12',
      }),
    ]);
    const realPart = start.parts[start.parts.length - 1]!;
    expect(readShipCrewOverride(start)).toBe(12);

    // Updating preserves room prefix and sibling tag verbatim.
    const updated = api.applyEdits(start, setShipCrewOverrideEdits(start, 18)).design;
    expect(updated.parts.length).toBe(start.parts.length);
    expect(api.getPart(updated, realPart.id)?.header.group).toBe(
      'Bridge #osd1-nav #osm1-x-immersive-npcs-crew-n18',
    );
    expect(readShipCrewOverride(updated)).toBe(18);

    // Clearing to Auto keeps the real part and strips only the crew token.
    const cleared = api.applyEdits(updated, setShipCrewOverrideEdits(updated, null)).design;
    expect(cleared.parts.length).toBe(start.parts.length);
    expect(api.getPart(cleared, realPart.id)?.header.group).toBe('Bridge #osd1-nav');
    expect(readShipCrewOverride(cleared)).toBeNull();
  });

  it('does not delete a visible Mesh or non-Mesh part even when its group held only the crew tag', () => {
    const start = hullDesign([
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [2, 2, 2]) }, undefined, {
        group: '#osm1-x-immersive-npcs-crew-n6',
      }),
    ]);
    const visibleMesh = start.parts[start.parts.length - 1]!;
    const cleared = api.applyEdits(start, setShipCrewOverrideEdits(start, null)).design;
    expect(cleared.parts.length).toBe(start.parts.length);
    expect(api.getPart(cleared, visibleMesh.id)?.header.group ?? '').toBe('');
    expect(readShipCrewOverride(cleared)).toBeNull();
  });
});

describe('ShipPanel NPC Crew UI', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  async function setup(design: api.Design = hullDesign()) {
    const { systemsWorkspace } = await import('../src/renderer/systems/systems-workspace');
    const doc: LoopDoc = loopDoc();
    const { host } = await doc.open(api.saveDesign(design), null);
    const said: string[] = [];
    const listeners = new Set<() => void>();
    const session = {
      host: host as DocumentHost,
      onState: (fn: () => void) => (listeners.add(fn), () => void listeners.delete(fn)),
    };
    const selection = new Selection();
    const jobs = fakeJobs();
    const layout = {
      now: { reportWidth: 700 },
      change(part: { reportWidth: number }): void {
        this.now = { ...this.now, ...part };
      },
    };
    const ctx = {
      session,
      selection,
      status: (t: string) => void said.push(t),
      units: () => 'ft' as const,
      keymap: () => [],
      view: { element: new FakeEl('div'), mode: 'object' },
      actions: { run: () => undefined },
      row: { put: () => () => undefined },
      jobs: { systems: jobs },
      layout,
    };
    const el = new FakeEl('main');
    systemsWorkspace.mount(el as never, ctx as never);
    await settle();
    const sw = async (to: DocumentHost): Promise<void> => {
      session.host = to;
      for (const fn of [...listeners]) fn();
      await settle();
    };
    return { ws: systemsWorkspace, doc, host, el, said, sw };
  }

  it('renders TEXT labels, edits NPC crew count with single-step undo/redo, and supports Auto button & blank clear', async () => {
    const t = await setup();
    const row = t.el.querySelector('.ship-crew-row')!;
    const input = t.el.querySelector('.ship-npc-crew')!;
    const autoBtn = t.el.querySelector('.ship-crew-auto')!;

    expect(row).toBeDefined();
    expect(row.text()).toContain(TEXT.shipPage.npcCrew);
    expect(autoBtn.textContent).toBe(TEXT.shipPage.npcCrewAuto);
    expect(input.placeholder).toBe(TEXT.shipPage.npcCrewAuto);
    expect(input.value).toBe('');
    expect(autoBtn.getAttribute('aria-pressed')).toBe('true');

    // Type 24 and commit: creates hidden marker in one undo step.
    const baseParts = t.host.design.parts.length;
    input.value = '24';
    input.fire('input');
    input.fire('change');
    await settle();
    expect(readShipCrewOverride(t.host.design)).toBe(24);
    expect(t.host.design.parts.length).toBe(baseParts + 1);
    expect(t.host.undoLabel).toBe(TEXT.shipPage.label.npcCrew('24'));
    expect(input.value).toBe('24');
    expect(autoBtn.getAttribute('aria-pressed')).toBe('false');

    // Change to 0: updates marker in place.
    input.value = '0';
    input.fire('input');
    input.fire('change');
    await settle();
    expect(readShipCrewOverride(t.host.design)).toBe(0);
    expect(t.host.design.parts.length).toBe(baseParts + 1);
    expect(t.host.undoLabel).toBe(TEXT.shipPage.label.npcCrew('0'));
    expect(input.value).toBe('0');
    expect(autoBtn.getAttribute('aria-pressed')).toBe('false');

    // Click Auto button: removes dedicated hidden marker in one undo step.
    autoBtn.click();
    await settle();
    expect(readShipCrewOverride(t.host.design)).toBeNull();
    expect(t.host.design.parts.length).toBe(baseParts);
    expect(t.host.undoLabel).toBe(TEXT.shipPage.label.npcCrew(TEXT.shipPage.npcCrewAuto));
    expect(input.value).toBe('');
    expect(autoBtn.getAttribute('aria-pressed')).toBe('true');

    // Undo restores 0 -> 24 -> Auto, and UI stays in sync.
    await t.host.undo();
    await settle();
    expect(readShipCrewOverride(t.host.design)).toBe(0);
    expect(input.value).toBe('0');
    expect(autoBtn.getAttribute('aria-pressed')).toBe('false');

    await t.host.undo();
    await settle();
    expect(readShipCrewOverride(t.host.design)).toBe(24);
    expect(input.value).toBe('24');

    await t.host.undo();
    await settle();
    expect(readShipCrewOverride(t.host.design)).toBeNull();
    expect(t.host.design.parts.length).toBe(baseParts);
    expect(input.value).toBe('');
    expect(autoBtn.getAttribute('aria-pressed')).toBe('true');

    // Redo restores 24 cleanly.
    await t.host.redo();
    await settle();
    expect(readShipCrewOverride(t.host.design)).toBe(24);
    expect(input.value).toBe('24');

    // Clearing the field to blank and committing also sets Auto.
    input.value = '';
    input.fire('input');
    input.fire('change');
    await settle();
    expect(readShipCrewOverride(t.host.design)).toBeNull();
    expect(input.value).toBe('');
    expect(autoBtn.getAttribute('aria-pressed')).toBe('true');

    t.ws.unmount();
  });

  it('restores stored value on Escape and updates when switching designs', async () => {
    const withCrew = hullDesign([
      api.addPartOfType('Mesh', { faces: api.box([-0.2, -0.2, -0.2], [0.2, 0.2, 0.2]) }, undefined, {
        group: '#osm1-x-immersive-npcs-crew-n15',
      }),
    ]);
    const t = await setup(withCrew);
    const input = t.el.querySelector('.ship-npc-crew')!;
    expect(input.value).toBe('15');

    // Escape reverts unsaved edit.
    input.value = '99';
    input.fire('input');
    input.fire('keydown', { key: 'Escape' });
    await settle();
    expect(input.value).toBe('15');
    expect(readShipCrewOverride(t.host.design)).toBe(15);

    // Switching to another design resets field to that design's state.
    const { host: other } = await t.doc.open(api.saveDesign(hullDesign()), null);
    await t.sw(other as DocumentHost);
    expect(input.value).toBe('');
    expect(t.el.querySelector('.ship-crew-auto')!.getAttribute('aria-pressed')).toBe('true');

    t.ws.unmount();
  });

  it('records at most one undo step when clicking Auto with an uncommitted typed edit', async () => {
    const withCrew = hullDesign([
      api.addPartOfType('Mesh', { faces: api.box([-0.2, -0.2, -0.2], [0.2, 0.2, 0.2]) }, undefined, {
        group: '#osm1-x-immersive-npcs-crew-n15',
      }),
    ]);
    const t = await setup(withCrew);
    const input = t.el.querySelector('.ship-npc-crew')!;
    const autoBtn = t.el.querySelector('.ship-crew-auto')!;

    // Type an uncommitted value, then click Auto (mousedown -> blur -> change -> click).
    input.value = '24';
    input.fire('input');
    autoBtn.fire('mousedown');
    input.fire('blur');
    input.fire('change');
    autoBtn.click();
    await settle();

    expect(readShipCrewOverride(t.host.design)).toBeNull();
    expect(input.value).toBe('');
    expect(autoBtn.getAttribute('aria-pressed')).toBe('true');
    expect(t.host.undoLabel).toBe(TEXT.shipPage.label.npcCrew(TEXT.shipPage.npcCrewAuto));

    // One undo goes straight back to 15 (no intermediate step for 24).
    await t.host.undo();
    await settle();
    expect(readShipCrewOverride(t.host.design)).toBe(15);
    expect(input.value).toBe('15');
    expect(autoBtn.getAttribute('aria-pressed')).toBe('false');

    // From Auto, typing an uncommitted value and clicking Auto records 0 undo steps.
    autoBtn.click();
    await settle();
    expect(readShipCrewOverride(t.host.design)).toBeNull();
    const afterClearUndo = t.host.undoLabel;

    input.value = '30';
    input.fire('input');
    autoBtn.fire('mousedown');
    input.fire('blur');
    input.fire('change');
    autoBtn.click();
    await settle();

    expect(readShipCrewOverride(t.host.design)).toBeNull();
    expect(input.value).toBe('');
    expect(autoBtn.getAttribute('aria-pressed')).toBe('true');
    expect(t.host.undoLabel).toBe(afterClearUndo);

    t.ws.unmount();
  });
});

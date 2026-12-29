// SPDX-License-Identifier: MIT
// Explicit station-set Attach/Detach UI row (renderer/view/station-link-row.ts).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../src/shared/text';
import { explicitOwnerOf, explicitStationMembers, nextStationSetChange, StationLinkRow } from '../src/renderer/view/station-link-row';
import { rowLabel } from '../src/renderer/view/picking';
import { rowOf } from '../src/renderer/view/part-rows';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => {
  dom = installFakeDom();
});
afterEach(() => {
  dom.restore();
});

const design = api.applyEdits(api.newDesign('spacecraft', 'StationLink'), [
  api.addPartOfType('StationHelm', { at: [0, 0, 0], facing: [0, 1, 0] }),
  api.addPartOfType('Mesh', { faces: api.box([0, -1, 0], [1, 0, 1]) }),
  api.addPartOfType('Mesh', { faces: api.box([2, -1, 0], [3, 0, 1]) }),
]).design;

function makeRow(companion: api.Companion) {
  const doc = new api.DesignDocument(design as never, { companion } as never);
  const companionEdit = vi.fn(async (edit: api.CompanionEdit) => {
    doc.apply(api.commandOfCompanionEdit(edit));
    return doc.companion;
  });
  const row = new StationLinkRow({
    host: () => ({ design: doc.design as unknown as api.Design, companion: doc.companion, companionEdit }),
  });
  return { row, companionEdit, getCompanion: () => doc.companion };
}

describe('StationLinkRow', () => {
  it('stays hidden when nothing is selected or a plain unattached part is selected', () => {
    const { row } = makeRow(api.EMPTY_COMPANION);
    row.show([]);
    expect(row.element.hidden).toBe(true);
    row.show([2]);
    expect(row.element.hidden).toBe(true);
    row.show([1]);
    expect(row.element.hidden).toBe(true);
  });

  it('shows Attach button when 1 station and 1+ other parts are selected together', async () => {
    const { row, companionEdit } = makeRow(api.EMPTY_COMPANION);
    const stationName = rowLabel(rowOf(design, 1)!, api.EMPTY_COMPANION);
    row.show([1, 2, 3]);
    expect(row.element.hidden).toBe(false);
    const btn = row.element.querySelector('button[data-action="attach"]') as unknown as FakeEl;
    expect(btn).not.toBeNull();
    expect(btn.textContent).toBe(TEXT.stationLink.attachTo(stationName));
    btn.fire('click');
    await Promise.resolve();
    expect(companionEdit).toHaveBeenCalledWith(api.setStationSet(1, { add: [2, 3] }));
  });

  it('shows attached count and per-part Detach buttons when a station with members is selected', async () => {
    const companion: api.Companion = {
      ...api.EMPTY_COMPANION,
      stationSets: { 1: { add: [2, 3], remove: [] } },
    };
    const { row, companionEdit } = makeRow(companion);
    row.show([1]);
    expect(row.element.hidden).toBe(false);
    expect(row.element.querySelector('.station-link-count')!.textContent).toBe(TEXT.stationLink.attachedCount(2));
    const detachBtns = row.element.querySelectorAll('button[data-action="detach"]') as unknown as FakeEl[];
    expect(detachBtns).toHaveLength(2);
    detachBtns[0]!.fire('click');
    await Promise.resolve();
    expect(companionEdit).toHaveBeenCalledWith(api.setStationSet(1, { add: [3] }));
  });

  it('shows Attached to label and Detach button when a single member part is selected', async () => {
    const companion: api.Companion = {
      ...api.EMPTY_COMPANION,
      stationSets: { 1: { add: [2], remove: [] } },
    };
    const stationName = rowLabel(rowOf(design, 1)!, companion);
    const { row, companionEdit } = makeRow(companion);
    row.show([2]);
    expect(row.element.hidden).toBe(false);
    expect(row.element.querySelector('.station-link-owner')?.querySelector('.name')?.textContent).toBe(TEXT.stationLink.attachedTo(stationName));
    const btn = row.element.querySelector('button[data-action="detach"]') as unknown as FakeEl;
    btn.fire('click');
    await Promise.resolve();
    expect(companionEdit).toHaveBeenCalledWith(api.setStationSet(1, null));
  });

  it('transfers ownership cleanly when re-attaching a part from Station 1 to higher-ID Station 2', async () => {
    const twoStationDesign = api.applyEdits(api.newDesign('spacecraft', 'StationTransfer'), [
      api.addPartOfType('StationHelm', { at: [0, 0, 0], facing: [0, 1, 0] }),
      api.addPartOfType('StationHelm', { at: [5, 0, 0], facing: [0, 1, 0] }),
      api.addPartOfType('Mesh', { faces: api.box([0, -1, 0], [1, 0, 1]) }),
      api.addPartOfType('Mesh', { faces: api.box([2, -1, 0], [3, 0, 1]) }),
    ]).design;
    const companion: api.Companion = {
      ...api.EMPTY_COMPANION,
      stationSets: { 1: { add: [3, 4], remove: [] } },
    };
    const doc = new api.DesignDocument(twoStationDesign as never, { companion } as never);
    const companionEdit = vi.fn(async (edit: api.CompanionEdit) => {
      doc.apply(api.commandOfCompanionEdit(edit));
      return doc.companion;
    });
    const row = new StationLinkRow({
      host: () => ({ design: doc.design as unknown as api.Design, companion: doc.companion, companionEdit }),
    });
    row.show([2, 3]);
    const btn = row.element.querySelector('button[data-action="attach"]') as unknown as FakeEl;
    expect(btn).not.toBeNull();
    btn.fire('click');
    await Promise.resolve();
    await Promise.resolve();
    expect(companionEdit).toHaveBeenNthCalledWith(1, api.setStationSet(1, { add: [4] }));
    expect(companionEdit).toHaveBeenNthCalledWith(2, api.setStationSet(2, { add: [3] }));
    expect(explicitOwnerOf(twoStationDesign, doc.companion, 3)).toBe(2);
    expect(explicitOwnerOf(twoStationDesign, doc.companion, 4)).toBe(1);

    // Transferring the remaining member removes Station 1's empty override.
    companionEdit.mockClear();
    row.show([2, 4]);
    (row.element.querySelector('button[data-action="attach"]') as unknown as FakeEl).fire('click');
    await Promise.resolve();
    await Promise.resolve();
    expect(companionEdit).toHaveBeenNthCalledWith(1, api.setStationSet(1, null));
    expect(companionEdit).toHaveBeenNthCalledWith(2, api.setStationSet(2, { add: [3, 4] }));
    expect(doc.companion.stationSets?.[1]).toBeUndefined();
    expect(explicitOwnerOf(twoStationDesign, doc.companion, 4)).toBe(2);
  });

  it('helpers track explicit stationSets cleanly without mixing add and remove', () => {
    const companion: api.Companion = {
      ...api.EMPTY_COMPANION,
      stationSets: { 1: { add: [2], remove: [3] } },
    };
    expect(explicitStationMembers(design, companion, 1)).toEqual([2]);
    expect(explicitOwnerOf(design, companion, 2)).toBe(1);
    expect(explicitOwnerOf(design, companion, 3)).toBeNull();
    expect(nextStationSetChange(companion, 1, { add: [3] })).toEqual({ add: [2, 3] });
    expect(nextStationSetChange(companion, 1, { remove: [2] })).toEqual({ remove: [3] });
  });
});

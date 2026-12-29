// SPDX-License-Identifier: MIT
import { describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../src/shared/text';
import { registerGroupActions } from '../src/renderer/actions/group-actions';
import { ActionRegistry } from '../src/renderer/actions/registry';
import type { DocumentHost } from '../src/renderer/document';
import { Selection } from '../src/renderer/view/picking';
import { Things } from '../src/renderer/view/things';

function makeHost(groups: Readonly<Record<string, api.PartGroup>>) {
  const design = api.newDesign('spacecraft');
  const companion: api.Companion = { ...api.EMPTY_COMPANION, groups };
  const edit = vi.fn().mockResolvedValue({ ok: true, notes: [] });
  const host = {
    design,
    companion,
    edit,
    step: vi.fn().mockResolvedValue({ ok: true, notes: [] }),
    companionEdit: vi.fn().mockResolvedValue(undefined),
  } as unknown as DocumentHost;
  return { host, edit };
}

describe('group-actions mixed group ungrouping', () => {
  it('calls setGroup({ remove }) instead of ungroup on a mixed group so rooms stay intact', async () => {
    const { host, edit } = makeHost({
      'group-1': { name: 'Bridge Set', parts: [1, 2], rooms: ['room-1'] },
    });
    const status = vi.fn();
    const selection = new Selection();
    selection.set([1, 2], true);
    const things = new Things(() => host);
    const registry = new ActionRegistry({ status, busy: () => false });
    const dispose = registerGroupActions(registry, {
      host: () => host,
      selection,
      things,
      element: {} as HTMLElement,
      place: () => [0, 0],
      status,
      acted: () => undefined,
    });

    expect(registry.available('object.ungroup', 'object')).toBe(true);
    expect(registry.run('object.ungroup', 'object')).toBe(true);
    await Promise.resolve();
    await Promise.resolve();

    expect(edit).toHaveBeenCalledTimes(1);
    const [, edits] = edit.mock.calls[0] as [string, readonly api.Edit[]];
    expect(edits).toHaveLength(1);
    expect(edits[0]).toEqual(api.setGroup('group-1', { remove: [1, 2] }));
    expect(edits.some((e) => e.op === 'ungroup')).toBe(false);
    expect(status).toHaveBeenCalledWith(TEXT.outliner.ungroupPartsOnly, 'note', '');

    dispose();
  });

  it('removes only selected parts when partially ungrouping a mixed group', async () => {
    const { host, edit } = makeHost({
      'group-1': { name: 'Bridge Set', parts: [1, 2], rooms: ['room-1'] },
    });
    const status = vi.fn();
    const selection = new Selection();
    selection.set([1], true);
    const things = new Things(() => host);
    const registry = new ActionRegistry({ status, busy: () => false });
    const dispose = registerGroupActions(registry, {
      host: () => host,
      selection,
      things,
      element: {} as HTMLElement,
      place: () => [0, 0],
      status,
      acted: () => undefined,
    });

    expect(registry.available('object.ungroup', 'object')).toBe(true);
    expect(registry.run('object.ungroup', 'object')).toBe(true);
    await Promise.resolve();
    await Promise.resolve();

    expect(edit).toHaveBeenCalledTimes(1);
    const [, edits] = edit.mock.calls[0] as [string, readonly api.Edit[]];
    expect(edits).toEqual([api.setGroup('group-1', { remove: [1] })]);
    expect(status).toHaveBeenCalledWith(TEXT.outliner.ungroupPartsOnly, 'note', '');

    dispose();
  });

  it('still calls ungroup on a part-only non-mixed group', async () => {
    const { host, edit } = makeHost({
      'group-1': { name: 'Wing', parts: [1, 2] },
    });
    const status = vi.fn();
    const selection = new Selection();
    selection.set([1, 2], true);
    const things = new Things(() => host);
    const registry = new ActionRegistry({ status, busy: () => false });
    const dispose = registerGroupActions(registry, {
      host: () => host,
      selection,
      things,
      element: {} as HTMLElement,
      place: () => [0, 0],
      status,
      acted: () => undefined,
    });

    expect(registry.available('object.ungroup', 'object')).toBe(true);
    expect(registry.run('object.ungroup', 'object')).toBe(true);
    await Promise.resolve();
    await Promise.resolve();

    expect(edit).toHaveBeenCalledTimes(1);
    const [, edits] = edit.mock.calls[0] as [string, readonly api.Edit[]];
    expect(edits).toEqual([api.ungroup('group-1')]);

    dispose();
  });

  it('removes direct parts and ungroups wholly selected nested part-only child groups inside a mixed group', async () => {
    const { host, edit } = makeHost({
      'group-1': { name: 'Bridge Set', parts: [1], rooms: ['room-1'] },
      'group-2': { name: 'Console Cluster', parts: [2, 3], within: 'group-1' },
    });
    const status = vi.fn();
    const selection = new Selection();
    selection.set([1, 2, 3], true);
    const things = new Things(() => host);
    const registry = new ActionRegistry({ status, busy: () => false });
    const dispose = registerGroupActions(registry, {
      host: () => host,
      selection,
      things,
      element: {} as HTMLElement,
      place: () => [0, 0],
      status,
      acted: () => undefined,
    });

    expect(registry.available('object.ungroup', 'object')).toBe(true);
    expect(registry.run('object.ungroup', 'object')).toBe(true);
    await Promise.resolve();
    await Promise.resolve();

    expect(edit).toHaveBeenCalledTimes(1);
    const [, edits] = edit.mock.calls[0] as [string, readonly api.Edit[]];
    expect(edits).toEqual([
      api.setGroup('group-1', { remove: [1] }),
      api.ungroup('group-2'),
    ]);
    expect(status).toHaveBeenCalledWith(
      `${TEXT.things.ungrouped('Console Cluster')} ${TEXT.outliner.ungroupPartsOnly}`,
      'note',
      '',
    );

    dispose();
  });

  it('restricts attachLines to Mesh and Decal parts via partCapabilities', () => {
    const face = api.box([0, 0, 0], [1, 1, 1]);
    const d = api.applyEdits(api.newDesign('spacecraft'), [
      api.addPartOfType('Mesh', { faces: face }),
      api.addPartOfType('Decal', { faces: face }),
      api.addPartOfType('Hull', { faces: face }),
      api.addPartOfType('Window', { faces: face }),
      api.addPartOfType('RoomVoid', { faces: face }),
    ]).design;
    const host = {
      design: d,
      companion: api.EMPTY_COMPANION,
      edit: vi.fn().mockResolvedValue({ ok: true, notes: [] }),
      step: vi.fn().mockResolvedValue({ ok: true, notes: [] }),
      companionEdit: vi.fn().mockResolvedValue(undefined),
    } as unknown as DocumentHost;
    const status = vi.fn();
    const selection = new Selection();
    const things = {
      off: () => new Set<number>(),
      hullsUnder: () => [],
      linesTouching: () => [],
    } as unknown as Things;
    const registry = new ActionRegistry({ status, busy: () => false });
    const dispose = registerGroupActions(registry, {
      host: () => host,
      selection,
      things,
      element: {} as HTMLElement,
      place: () => [0, 0],
      status,
      acted: () => undefined,
    });

    selection.set([1], true);
    expect(registry.available('object.attachLines', 'object')).toBe(true);
    selection.set([2], true);
    expect(registry.available('object.attachLines', 'object')).toBe(true);
    selection.set([3], true);
    expect(registry.available('object.attachLines', 'object')).toBe(TEXT.things.noneToAttach);
    selection.set([4], true);
    expect(registry.available('object.attachLines', 'object')).toBe(TEXT.things.noneToAttach);
    selection.set([5], true);
    expect(registry.available('object.attachLines', 'object')).toBe(TEXT.things.noneToAttach);

    dispose();
  });
});

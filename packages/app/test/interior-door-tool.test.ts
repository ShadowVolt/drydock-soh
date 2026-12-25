// SPDX-License-Identifier: MIT
// Which door the Door tool begins with (renderer/interior/link-tool.ts): the one used last, else the user's own first, the library's, one picked in the ship, and the plain one last.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { partRows } from '../src/renderer/view/part-rows';
import { installFakeDom } from './helpers/fake-dom';
import { furnishRig } from './helpers/furnish-rig';

/** A library with one door prop, as the main process reads it. */
function library(id: string, name: string): { ok: true; bytes: Uint8Array; companionText: string; ref: string; key: string } {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Props') as never, { companion: { ...api.EMPTY_COMPANION, library: { id, next: 1, props: {} } } } as never);
  /** The lowest number among what it added. */
  const does = (e: api.Edit): number => {
    const before = new Set(partRows(doc.design as never).map((p) => p.id));
    doc.apply(api.commandOf(e) as never);
    return Math.min(...partRows(doc.design as never).map((p) => p.id).filter((x) => !before.has(x)));
  };
  const bridge = does(api.addRoom({ box: [[0, 20, 0], [20, 36, 12]] }, { name: 'Bridge' }));
  const hold = does(api.addRoom({ box: [[21.5, 20, 0], [41.5, 36, 12]] }, { name: 'Hold' }));
  does(api.addDoorBetween(bridge, hold, { center: [20.75, 28, 4] }));
  const door = partRows(doc.design as never).find((p) => p.type === api.PART_TYPES.Door)!.id;
  doc.apply(api.commandOfCompanionEdit(api.makeProp(name, [door])) as never);
  const companion = doc.companion as unknown as api.Companion;
  return { ok: true, bytes: api.saveDesign(doc.design as never), companionText: api.writeCompanion(companion), ref: `${name}.SoH`, key: Object.keys(api.libraryOf(companion)!.props)[0]! };
}

let dom: ReturnType<typeof installFakeDom>;
let end: () => void = () => undefined;
beforeEach(() => void (dom = installFakeDom()));
afterEach(() => {
  end();
  dom.restore();
});

/** The tool of a window that was just opened, over these libraries: each null for none. */
async function open(yours: ReturnType<typeof library> | null, furniture: ReturnType<typeof library> | null) {
  vi.resetModules();
  const { LinkTool, doorFrom, doorNow } = await import('../src/renderer/interior/link-tool');
  const t = await furnishRig();
  Object.assign(t.view.viewport, { onAfterRender: () => () => undefined });
  end = () => t.end();
  const readLibrary = vi.fn(async (ref: string | null) => (ref === null ? yours : furniture) ?? { ok: false, reason: 'none' });
  Object.assign(window.drydock, { readLibrary });
  const door = async (from?: Parameters<typeof doorFrom>[0]) => {
    if (from) doorFrom(from);
    const tool = new LinkTool(t.d, 'door');
    await t.wait(4);
    return tool;
  };
  return { ...t, door, doorNow, readLibrary };
}

describe('the door that the tool begins with', () => {
  it("is the user's own, then the library's, then the plain one", async () => {
    const [mine, theirs] = [library('mine', 'Airlock'), library('theirs', 'Hatch')];
    for (const [a, b, now] of [[mine, theirs, { of: 'yours', key: mine.key }], [null, theirs, { of: 'library', key: theirs.key }], [null, null, { of: 'plain' }]] as const) {
      const t = await open(a, b);
      const tool = await t.door();
      expect(t.doorNow()).toEqual(now);
      tool.dispose();
      end();
      end = () => undefined;
    }
  });
  it('is the one that was chosen last, and the libraries are read only once', async () => {
    const t = await open(library('mine', 'Airlock'), null);
    (await t.door()).dispose();
    const asked = t.readLibrary.mock.calls.length;
    (await t.door({ of: 'plain' })).dispose();
    const tool = await t.door();
    expect(t.doorNow()).toEqual({ of: 'plain' });
    expect(t.readLibrary.mock.calls.length).toBe(asked);
    tool.dispose();
  });
  it('is one that is picked in the ship where the libraries have none', async () => {
    const t = await open(null, null);
    await t.host.edit('door', [api.addPartOfType('Door', { faces: api.box([0, 0, 0], [4, 0.3, 7]) })]);
    t.ctx.selection.ids = partRows(t.host.design).filter((p) => p.type === api.PART_TYPES.Door).map((p) => p.id);
    expect(t.ctx.selection.ids).toHaveLength(1);
    const tool = await t.door();
    expect(t.doorNow()).toEqual({ of: 'picked' });
    tool.dispose();
  });
});

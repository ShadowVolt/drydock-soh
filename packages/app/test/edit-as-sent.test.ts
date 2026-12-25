// SPDX-License-Identifier: MIT
// A confirmed move, turn or resize of whole parts reaches core exactly as the page sent it: the document worker takes
// nothing out of it, adds nothing, and tries nothing first. So every picked part goes whole by the change it was given.
import * as api from '@drydock-soh/core/api';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { commitTransform, transformEdits, TransformSession } from '../src/renderer/view/transform';
import type { DocumentHost } from '../src/renderer/worker-host';
import { workerApi } from './helpers/worker-core';
import { loopDoc } from './helpers/loop-host';

// The ways the app itself can run an edit on a design: counted, so a trial ahead of the edit shows.
vi.mock('@drydock-soh/core/api', async (load) => {
  const real = await load<typeof api>();
  return { ...real, applyEdit: vi.fn(real.applyEdit), applyEdits: vi.fn(real.applyEdits), commandOf: vi.fn(real.commandOf), commandOfEdits: vi.fn(real.commandOfEdits) };
});
afterEach(() => void vi.restoreAllMocks());

/** A ceiling, and a light just under it that reaches past its edge. */
async function room() {
  let d = api.newDesign('spacecraft', 'Room') as api.Design;
  const box = (type: 'Hull' | 'Mesh', lo: api.Vec3, hi: api.Vec3): number => {
    const r = api.applyEdit(d, api.addPartOfType(type, { faces: api.box(lo, hi) }));
    d = r.design;
    return (r.change as { added: readonly number[] }).added[0]!;
  };
  const ceiling = box('Hull', [0, 0, 8], [10, 10, 9]);
  const light = box('Mesh', [7, 4, 7.9], [12, 6, 7.99]);
  const { host } = await loopDoc().open(api.saveDesign(d), null);
  return { host: host as DocumentHost, ceiling, light };
}

/** A turn of parts `ids` by 37 degrees, about one pivot or each about its own. */
function turn(ids: number[], each: ReadonlyMap<number, api.Vec3> | null = null): TransformSession {
  const s = new TransformSession({ mode: 'rotate', ids, pivot: [6, 5, 8], each, viewRight: [1, 0, 0], viewUp: [0, 1, 0], viewToward: [0, 0, 1], ftPerPx: 0.1, pivotPx: [100, 100], startPx: [150, 100], units: 'ft' as never, snapFt: 1 });
  s.modal('axisZ');
  for (const c of '37') s.modal({ typed: c });
  return s;
}

const points = (d: api.Design, id: number): api.Vec3[] => (api.getPart(d, id) as unknown as { faces: api.Face[] }).faces.flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos as api.Vec3)));

describe('an edit of whole parts goes to core as the page sent it', () => {
  it('a light picked with its ceiling and turned 37 degrees at Median is saved whole', async () => {
    const { host, ceiling, light } = await room();
    const before = host.design;
    const s = turn([ceiling, light]);
    await commitTransform(host, s);
    const saved = api.loadDesign(api.saveDesign(host.design));
    for (const id of [ceiling, light]) {
      const want = points(before, id).map((p) => api.applyPoint(s.matrix(), p));
      const off = points(saved, id).map((p, i) => Math.hypot(p[0] - want[i]![0], p[1] - want[i]![1], p[2] - want[i]![2]));
      expect(off).toHaveLength(want.length);
      expect(Math.max(...off), `part ${id}`).toBeLessThan(1e-4);
    }
  });

  for (const kind of ['Median', 'Individual Origins'] as const) {
    it(`${kind}: one request, with the page's own edits, and no trial`, async () => {
      const { host, ceiling, light } = await room();
      const s = turn([ceiling, light], kind === 'Median' ? null : new Map<number, api.Vec3>([[ceiling, [5, 5, 8.5]], [light, [9.5, 5, 7.95]]]));
      const want = transformEdits(s);
      expect(want.map((e) => e.op)).toEqual([kind === 'Median' ? 'transformParts' : 'withLinked']);
      const toCore = vi.spyOn(workerApi.CheckHost.prototype, 'handle');
      const runs = [api.applyEdit, api.applyEdits, api.commandOf, api.commandOfEdits].map((f) => vi.mocked(f as () => unknown).mockClear());
      await commitTransform(host, s);
      const got = toCore.mock.calls.map(([r]) => r).filter((r) => r.type === 'edit');
      expect(got).toHaveLength(1);
      expect((got[0] as { edits: unknown }).edits).toEqual(want);
      expect(runs.map((f) => f.mock.calls.length)).toEqual([0, 0, 0, 0]);
    });
  }
});

// SPDX-License-Identifier: MIT
// The document worker's previews give what the edit would give, the companion included: a hull tool's preview and the
// Systems tab's, through the page's host and a real DocServer. An overlay part set never to follow its hull
// (companion surface.overlays) stays put in the preview, as it does in the edit.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it, vi } from 'vitest';
import { drawnTriangles } from '../src/shared/drawn-triangles';
import { viewFaces } from '../src/shared/view-faces';
import { loopDoc } from './helpers/loop-host';
import { workerApi } from './helpers/worker-core';

// api.checkDesign is the full check pass the Systems preview runs: the wrapper keeps the designs it was given, which is
// the only way to see what design that preview worked from.
vi.mock('../../core-rs/src/api/index', async (original) => {
  const real = await original<typeof workerApi>();
  return { ...real, checkDesign: vi.fn(real.checkDesign) };
});

/** A Hull slab with two plates just over its top: one that follows the hull, one set never to. */
function fixture() {
  let d = api.newDesign('spacecraft', 'Overlays') as api.Design;
  const add = (e: api.Edit): number => {
    const r = api.applyEdit(d, e);
    d = r.design;
    return (r.change as { added: readonly number[] }).added[0]!;
  };
  const hull = add(api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [10, 10, 2]) }));
  // A plate is a box's top face alone, 0.03 ft over the slab's top.
  const plate = (x: number): api.Edit => api.addPartOfType('Mesh', { faces: api.box([x, 4.5, 1], [x + 1, 5.5, 2.03]).filter((f) => f.tris.every((t) => t.every((c) => c.pos[2] > 2))) });
  const follows = add(plate(2));
  const never = add(plate(7));
  const companion: api.Companion = { ...api.EMPTY_COMPANION, surface: { ...api.surfaceOf(d, api.EMPTY_COMPANION), overlays: { [String(never)]: 'never' } } };
  return { bytes: api.saveDesign(d), companionText: api.writeCompanion(companion), hull, follows, never };
}

async function open() {
  const f = fixture();
  const doc = loopDoc();
  const { host } = await doc.open(f.bytes, f.companionText);
  return { ...f, host };
}

const zTop = (d: api.Design, id: number): number => Math.max(...api.facesOf(d, id).flatMap((x) => x.tris.flat().map((v) => v.pos[2])));

describe("a preview gives what the edit would give", () => {
  it('a hull tool preview leaves an overlay set never to follow where it is, as the edit does', async () => {
    const { host, hull, follows, never } = await open();
    const move = api.transformParts([hull], api.translation([0, 0, 1]));
    const answer = await host.preview([move]);
    expect(answer.ok).toBe(true);
    if (!answer.ok) return;
    await host.edit('Move', [move]);
    const after = host.design;
    // The fixture is worth something: the edit moved one plate and left the other.
    expect(zTop(after, follows)).toBeCloseTo(3.03, 3);
    expect(zTop(after, never)).toBeCloseTo(2.03, 3);
    expect(answer.parts.map((p) => p.id).sort()).toEqual([hull, follows].sort());
    for (const p of answer.parts) expect(p).toEqual({ id: p.id, ...drawnTriangles(viewFaces(after, p.id)!.faces) });
  });

  it('a list of edits previews as it applies', async () => {
    const { host, hull, follows, never } = await open();
    const edits = [api.transformParts([hull], api.translation([0, 0, 1])), api.transformParts([hull], api.translation([0, 0, 1]))];
    const answer = await host.preview(edits);
    expect(answer.ok).toBe(true);
    if (!answer.ok) return;
    await host.edit('Move', edits);
    expect(zTop(host.design, follows)).toBeCloseTo(4.03, 3);
    expect(answer.parts.map((p) => p.id).sort()).toEqual([hull, follows].sort());
    expect(answer.parts.map((p) => p.id)).not.toContain(never);
  });

  it("a Systems preview that moves a part works from the edit's design", async () => {
    const { host, hull } = await open();
    const move = api.transformParts([hull], api.translation([0, 0, 1]));
    // The trial's design is gone once the worker has answered, so what it held is read as it is checked.
    const checks = vi.mocked(workerApi.checkDesign), real = checks.getMockImplementation()!;
    let previewed: Uint8Array | null = null;
    checks.mockImplementation((d, o) => {
      previewed = workerApi.saveDesign(d, 1);
      return real(d, o);
    });
    const answer = await host.systems(125, [move]);
    expect(answer.ok).toBe(true);
    checks.mockImplementation(real);
    await host.edit('Move', [move]);
    expect(previewed).toEqual(api.saveDesign(host.design, 1));
  });
});

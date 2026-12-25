// SPDX-License-Identifier: MIT
// Where people can be on a model (renderer/interior/model-fit.ts): one down is fitted in the worker's thread, a turning one is tried with the very edits and never fitted along the
// ship's down, which a ball walked on its outside would be refused for.
import { describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { PreviewAnswer } from '../src/shared/doc-protocol';
import type { DocumentHost } from '../src/renderer/document';
import { downTurns, fitModel, type ModelAsk } from '../src/renderer/interior/model-fit';
import { FLAT } from '../src/renderer/interior/room-areas';
import { loopHost, settle } from './helpers/loop-host';

const TOWARD: api.GravityArea = { mode: 'on', down: { kind: 'point', at: [0, 0, 10], to: 'in' }, middle: 'nobody', pieces: null, turnDeg: 45 };
const ask = (gravity: api.GravityArea, edits: ModelAsk['edits'] = () => []): ModelAsk => ({ of: [1], frame: api.identity(), gravity: [gravity], options: api.FIT_DEFAULTS, edits });

function hostOf(answer: PreviewAnswer) {
  const fitWalked = vi.fn(() => ({ end: Promise.resolve({ ok: false as const, refused: 'fitted' }), stop: () => undefined }));
  const preview = vi.fn(async () => answer);
  return { fitWalked, preview, host: { companion: api.EMPTY_COMPANION, fitWalked, preview } as unknown as DocumentHost };
}

describe('the way it is found', () => {
  it('goes by whether down turns', () => {
    expect([FLAT, { ...FLAT, down: { kind: 'floor' } as const }, TOWARD, { ...TOWARD, mode: 'none' as const }].map((a) => downTurns([a]))).toEqual([false, false, true, false]);
  });
  it('is a fit along one down, and a trial of the edits where it turns', async () => {
    const h = hostOf({ ok: true, parts: [{ id: 1, positions: new Float32Array(90), normals: new Float32Array(90) }, { id: 2, positions: new Float32Array(9), normals: new Float32Array(9) }, { id: 3, positions: new Float32Array(0), normals: new Float32Array(0) }, { id: 4, positions: new Float32Array(0), normals: new Float32Array(0) }], removed: [], added: [2, 3, 4], notes: ['said'], triangles: 0, figures: { walked: [new Float32Array(36).fill(1), new Float32Array(36).fill(2)] } });
    await fitModel(h.host, ask(FLAT), () => undefined).end;
    expect([h.fitWalked.mock.calls.length, h.preview.mock.calls.length]).toEqual([1, 0]);
    const edits = vi.fn((_pieces: readonly api.Piece[]): readonly api.Edit[] => []);
    const a = await fitModel(h.host, ask(TOWARD, edits), () => undefined).end;
    expect([h.fitWalked.mock.calls.length, h.preview.mock.calls.length]).toEqual([1, 1]);
    expect(edits).toHaveBeenCalledWith([]);
    // The picture has no walked parts, so they are asked for: neither the model itself nor the triangle that carries the room's light is a place for people.
    expect(h.preview).toHaveBeenCalledWith(expect.anything(), { walked: true });
    expect(a).toMatchObject({ ok: true, turned: { parts: 2, notes: ['said'] }, fit: { pieces: [] } });
    expect(a.ok && [...a.fit.positions]).toEqual([...new Array<number>(36).fill(1), ...new Array<number>(36).fill(2)]);
  });
  it('says why it is refused without the number of the edit, and nothing once it was stopped', async () => {
    const h = hostOf({ ok: false, refused: 'edit 1 (makeRoom): nobody can stand there. Nothing was changed.' });
    expect(await fitModel(h.host, ask(TOWARD), () => undefined).end).toEqual({ ok: false, refused: 'Nobody can stand there.' });
    const run = fitModel(h.host, ask(TOWARD), () => undefined);
    run.stop();
    expect(await run.end).toEqual({ ok: false, stale: true });
  });
});

it('a ball walked on its outside is one step, down and all', async () => {
  const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
  await host.edit('ball', [api.addPartOfType('Hull', { faces: { shapes: [{ shape: 'sphere', args: [[0, 0, 0], 26, 24, 12] }] } as never })]);
  await settle();
  const [{ id }] = host.design.parts as unknown as [{ id: number }];
  const area: api.GravityArea = { ...TOWARD, down: { kind: 'point', at: [0, 0, 26], to: 'in' } };
  const frame = api.translation([0, 0, -26]);
  const edits = (pieces: readonly api.Piece[]): readonly api.Edit[] => [api.makeRoom({ seen: { kind: 'parts', ids: [id] }, walked: { kind: 'fit', of: [id], options: api.FIT_DEFAULTS, pieces }, frame }, { name: 'Moon', surfaces: { floor: 'none', walls: 'none', ceiling: 'none' }, gravity: [area] })];
  const a = await fitModel(host, { of: [id], frame, gravity: [area], options: api.FIT_DEFAULTS, edits }, () => undefined).end;
  expect(a.ok && a.turned!.parts).toBeGreaterThan(6);
  await host.edit('room', edits([]));
  await settle();
  const [r] = Object.values(host.companion.rooms!.rooms);
  expect(r!.parts.filter((p) => p.job === 'walked')).toHaveLength(a.ok ? a.turned!.parts : -1);
});

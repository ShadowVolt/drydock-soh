// SPDX-License-Identifier: MIT
// File › Import's run without the DOM: the file is held once, the preview and the report follow the choices and the 3D
// cursor, a step asks again, and closing lets the file go.
import type * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ImportAnswer, PreviewAnswer } from '../src/shared/doc-protocol';
import { ImportRun, memoryLine, type ImportHost } from '../src/renderer/model/import-panel';
import { DEBOUNCE_MS } from '../src/renderer/model/tool-run';
import { TEXT } from '../src/shared/text';

const REPORT: api.ImportReport = { triangles: 12, faces: 12, bent: 0, dropped: 0, flippedToCw: 0, parts: 1, bytesEstimate: 1000, budgetLeftAfter: 27_000_000, materialsUsed: [], glowClampedCorners: 0, fileNormalsFlipped: 0 };
const OK: PreviewAnswer = { ok: true, parts: [], removed: [], added: [9], notes: [], triangles: 12 };

function fakeHost() {
  const cursorFns = new Set<() => void>();
  const changeFns = new Set<() => void>();
  const host = {
    cursor: [1, 2, 3] as api.Vec3,
    held: [] as Uint8Array[],
    dropped: [] as number[],
    previews: [] as api.Edit[][],
    reports: [] as api.ImportOptions[],
    holdImport(data: Uint8Array) {
      host.held.push(data);
      return 7;
    },
    dropImport(t: number) {
      host.dropped.push(t);
    },
    async preview(edits: readonly api.Edit[]) {
      host.previews.push([...edits]);
      return OK;
    },
    async importReport(_t: number, opts: api.ImportOptions): Promise<ImportAnswer> {
      host.reports.push(opts);
      return { ok: true, report: REPORT };
    },
    onCursor(fn: () => void) {
      cursorFns.add(fn);
      return () => void cursorFns.delete(fn);
    },
    onChange(fn: () => void) {
      changeFns.add(fn);
      return () => void changeFns.delete(fn);
    },
    moveCursor(at: api.Vec3) {
      host.cursor = at;
      for (const f of cursorFns) f();
    },
    step() {
      for (const f of changeFns) f();
    },
    listeners: () => cursorFns.size + changeFns.size,
  };
  return host;
}

const io = { shown: () => undefined, answered: () => undefined, footer: () => undefined };
const bytes = new Uint8Array([1, 2, 3]);

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe('ImportRun', () => {
  it('holds the file once; the preview and the report name its token, at the cursor, and follow a cursor move', async () => {
    const h = fakeHost();
    const r = new ImportRun(h as unknown as ImportHost, { name: 'Cube.obj', format: 'obj', bytes }, io);
    expect(h.held).toEqual([bytes]);
    await vi.advanceTimersByTimeAsync(DEBOUNCE_MS + 1);
    expect(h.previews).toHaveLength(1);
    expect(h.previews[0]).toEqual([{ op: 'importMesh', args: [{ held: 7 }, expect.objectContaining({ format: 'obj', offset: [1, 2, 3], target: 'hull' })] }]);
    expect(h.reports.at(-1)).toMatchObject({ offset: [1, 2, 3] });
    expect(r.report).toEqual({ ok: true, report: REPORT });
    expect(r.label()).toBe(TEXT.importer.step.hull);
    h.moveCursor([10, 0, 0]);
    await vi.advanceTimersByTimeAsync(DEBOUNCE_MS + 1);
    expect(h.previews.at(-1)![0]!.args[1]).toMatchObject({ offset: [10, 0, 0] });
    expect(h.reports.at(-1)).toMatchObject({ offset: [10, 0, 0] });
    // The bytes were sent once, whatever was asked since.
    expect(h.held).toHaveLength(1);
  });

  it('a choice or a step asks again; closing drops the file and stops following', async () => {
    const h = fakeHost();
    const r = new ImportRun(h as unknown as ImportHost, { name: 'Part.stl', format: 'stl', bytes }, io);
    await vi.advanceTimersByTimeAsync(DEBOUNCE_MS + 1);
    r.set({ unit: 'mm', target: 'mesh' }, () => undefined);
    await vi.advanceTimersByTimeAsync(DEBOUNCE_MS + 1);
    expect(h.reports.at(-1)).toMatchObject({ format: 'stl', upAxis: 'z', target: 'mesh' });
    expect(r.label()).toBe(TEXT.importer.step.mesh);
    const n = h.previews.length;
    h.step();
    await vi.advanceTimersByTimeAsync(DEBOUNCE_MS + 1);
    expect(h.previews.length).toBe(n + 1);
    r.close();
    expect(h.dropped).toEqual([7]);
    expect(h.listeners()).toBe(0);
    r.close();
    expect(h.dropped).toEqual([7]);
  });
});

// Final review M5: between 100% and the refusal threshold, what is left is below 0; the line says how far past it is.
describe("the import's memory line", () => {
  it('says what is left of the limit, or how far past it the import goes', () => {
    expect(memoryLine({ ...REPORT, bytesEstimate: 1_200_000, budgetLeftAfter: 20_100_000 })).toBe(TEXT.importer.memory(TEXT.importer.bytes(1_200_000), TEXT.importer.bytes(20_100_000)));
    expect(memoryLine({ ...REPORT, bytesEstimate: 1_200_000, budgetLeftAfter: -300_000 })).toBe(TEXT.importer.memoryOver(TEXT.importer.bytes(1_200_000), TEXT.importer.bytes(300_000)));
    expect(memoryLine({ ...REPORT, bytesEstimate: 1_200_000, budgetLeftAfter: -300_000 })).not.toContain('-');
  });
});

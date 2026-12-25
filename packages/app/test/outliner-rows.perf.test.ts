// SPDX-License-Identifier: MIT
// The Outliner's time budget (plan E1 Task 10): a 5,000-part design makes its rows in under 50 ms, so the list stays
// responsive as it follows each change. In the perf group (pre-flight F14), one file at a time, on the main machine.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { outlinerRows } from '../src/renderer/model/outliner-rows';

describe('outlinerRows time', () => {
  it('5,000 parts make rows in under 50 ms', () => {
    const one = api.applyEdits(api.newDesign('spacecraft', 'T'), [api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [1, 1, 1]) })]).design;
    const p = one.parts[0]!;
    // Copies of one part under 5,000 ids, every tenth named and every seventh hidden.
    const parts = Array.from({ length: 5000 }, (_, i) => ({ ...p, id: i + 1, header: { ...p.header, bits: i % 7 === 0 ? p.header.bits | api.BIT_HIDE : p.header.bits } }));
    const d = { ...one, parts } as api.Design;
    const names: Record<string, string> = {};
    for (let i = 1; i <= 5000; i += 10) names[String(i)] = `Deck ${i}`;
    const c = { ...api.EMPTY_COMPANION, names };
    const sel = { ids: Array.from({ length: 500 }, (_, i) => i * 10 + 1), active: 4991 };
    outlinerRows(d, c, sel, ''); // warm up
    const t0 = performance.now();
    const rows = outlinerRows(d, c, sel, '');
    const filtered = outlinerRows(d, c, sel, 'deck 49');
    const ms = performance.now() - t0;
    expect(rows).toHaveLength(5000);
    expect(rows[4990]!.label).toBe('Deck 4991');
    expect(filtered.length).toBeGreaterThan(0);
    expect(ms).toBeLessThan(50);
  });

  it('5,000 parts with 200 placed props make rows in under 50 ms', () => {
    // A library holding one two-part prop, placed 200 times into a design that already holds 4,600 parts.
    const lib = new api.DesignDocument(api.newDesign('spacecraft', 'Props') as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-perf', next: 1, props: {} } } } as never);
    for (const x of [0, 2]) lib.apply(api.commandOf(api.addPartOfType('Mesh', { faces: api.box([x, 0, 0], [x + 1, 1, 1]) })) as never);
    lib.apply(api.commandOfCompanionEdit(api.makeProp('Stool', lib.design.parts.map((p) => p.id))) as never);
    const input: api.LibraryInput = { design: lib.design as unknown as api.Design, companion: lib.companion as unknown as api.Companion, path: 'Props.SoH' };
    const key = Object.keys(api.libraryOf(input.companion)!.props)[0]!;
    const one = api.applyEdits(api.newDesign('spacecraft', 'T'), [api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [1, 1, 1]) })]).design;
    const p = one.parts[0]!;
    const base = { ...one, parts: Array.from({ length: 4600 }, (_, i) => ({ ...p, id: i + 1 })) } as api.Design;
    const doc = new api.DesignDocument(base as never);
    doc.apply(api.commandOf(api.placeProps(input, Array.from({ length: 200 }, (_, i) => ({ prop: key, matrix: api.translation([10 * i, 10, 0]), roomGroup: null })), true)) as never);
    const d = doc.design as unknown as api.Design;
    const c = doc.companion as unknown as api.Companion;
    expect(d.parts).toHaveLength(5000);
    const sel = { ids: [1, 4700], active: 4700 };
    outlinerRows(d, c, sel, '', () => 'current'); // warm up: the first read compares each placed part with its library part
    const t0 = performance.now();
    const rows = outlinerRows(d, c, sel, '', () => 'current');
    const filtered = outlinerRows(d, c, sel, 'stool', () => 'outOfDate');
    const ms = performance.now() - t0;
    expect(rows).toHaveLength(5000);
    expect(rows.filter((r) => r.prop?.kind === 'placed')).toHaveLength(400);
    expect(filtered).toHaveLength(400);
    expect(ms).toBeLessThan(50);
  });
});

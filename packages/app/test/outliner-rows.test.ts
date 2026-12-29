// SPDX-License-Identifier: MIT
// The Outliner's rows (renderer/model/outliner-rows.ts): one row a part in id order, with its shown label, its flags and
// whether it is picked; the filter; Shift+click's range; and which rows are drawn. Plan E1 Task 10. The 5,000-part time
// bound is in outliner-rows.perf.test.ts (the perf group).
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { editModeClick, outlinerRows, propMarkTips, rangeIds, rowsInSight, type OutlinerRow } from '../src/renderer/model/outliner-rows';
import type { PlacedStatus } from '../src/renderer/props/libraries';
import { partsInWords, showPartNumbers } from '../src/renderer/view/part-names';
import { labelWithProp } from '../src/renderer/view/picking';
import { TEXT } from '../src/shared/text';

/** Hull parts 1 to `n`, unit boxes along x, with `more` after them. */
function hulls(n: number, ...more: api.Edit[]): api.Design {
  const adds = Array.from({ length: n }, (_, i) => api.addPartOfType('Hull', { faces: api.box([2 * i, 0, 0], [2 * i + 1, 1, 1]) }));
  return api.applyEdits(api.newDesign('spacecraft', 'T'), [...adds, ...more]).design;
}

const named = (names: Record<string, string>): api.Companion => ({ ...api.EMPTY_COMPANION, names });
const none = { ids: [], active: null };
const [, center, starboard] = TEXT.parts.side as readonly [string, string, string];
const middle = TEXT.parts.long[1]!;
/** A part's label as the list glues it: its name or kind, then where it is. */
const label = (...words: string[]): string => words.join(', ');

describe('outlinerRows', () => {
  it('parts that share a name are told apart by where they are and a number, and core\'s words call them so', () => {
    const d = hulls(4);
    const c = named({ '1': 'Chair', '2': 'Chair', '3': 'Chair', '4': 'Bridge' });
    const labels = outlinerRows(d, c, none, '').map((r) => r.label);
    expect(labels).toEqual([label('Chair', center), label('Chair', starboard, middle), TEXT.parts.twin(label('Chair', starboard, middle), 2), 'Bridge']);
    expect(partsInWords(d, c, "Hull 2 and part 4 can't be joined.")).toBe("Hull 2 and Bridge can't be joined.".replace('Hull 2', labels[1]!));
    for (const same of ['Moved parts 1 to 4 by 3 ft.', 'Saved Hull 3.SoH.']) expect(partsInWords(d, c, same)).toBe(same);
  });

  it("core's ids of textures and layers aren't said: the name alone is, and a file keeps its name", () => {
    const tex = { id: 'tex-18', name: 'Deck sign', source: { slot: 4 }, depth: 32, dither: false, repeats: false, place: null };
    const c = { ...api.EMPTY_COMPANION, surface: { textures: [tex], pins: [], repeatSize: null } } as unknown as api.Companion;
    const say = (s: string): string => partsInWords(hulls(1), c, s);
    expect(say('Shade (layer-2) is a new layer of Deck sign (tex-18), on top.')).toBe('Shade is a new layer of Deck sign, on top.');
    expect(say('Texture tex-18 takes no slot.')).toBe('Texture Deck sign takes no slot.');
    expect(say('Wrote textures/a-layer-1.png and tex-18.png.')).toBe('Wrote textures/a-layer-1.png and tex-18.png.');
  });

  it("a part's number finds it with Show Game Parts on, with its # and without", () => {
    const d = hulls(12);
    showPartNumbers(true);
    try {
      for (const f of ['12', '#12', 'hull 12']) expect(outlinerRows(d, api.EMPTY_COMPANION, none, f).map((r) => r.id), f).toEqual([12]);
    } finally {
      showPartNumbers(false);
    }
  });

  it('rows carry the name, the flags and the pick; the filter matches the shown label', () => {
    const d = hulls(4, api.setPartFlags([2], { hidden: true }), api.setPartFlags([3], { locked: true }));
    const c = named({ '1': 'Bridge' });
    const rows = outlinerRows(d, c, { ids: [1, 3], active: 3 }, '');
    expect(rows.map((r) => r.label)).toEqual(['Bridge', label('Hull', starboard, middle), TEXT.parts.twin(label('Hull', starboard, middle), 2), TEXT.parts.twin(label('Hull', starboard, middle), 3)]);
    expect(rows.map((r) => [r.id, r.hidden, r.locked, r.selected, r.active])).toEqual([
      [1, false, false, true, false],
      [2, true, false, false, false],
      [3, false, true, true, true],
      [4, false, false, false, false],
    ]);
    // Case doesn't matter, and the words can come in any order.
    expect(outlinerRows(d, c, none, 'bridge').map((r) => r.id)).toEqual([1]);
    expect(outlinerRows(d, c, none, `${middle} 2`).map((r) => r.id)).toEqual([3]);
    // A part with a name of its own is still found by its kind and place.
    expect(outlinerRows(d, c, none, `${center} HULL`).map((r) => r.id)).toEqual([1]);
    expect(outlinerRows(d, c, none, '  ').map((r) => r.id)).toEqual([1, 2, 3, 4]);
    expect(outlinerRows(d, c, none, 'mesh')).toEqual([]);
  });

  it('rows come in part id order, whatever order the design keeps them in', () => {
    const d = hulls(3);
    const shuffled = { ...d, parts: [d.parts[2]!, d.parts[0]!, d.parts[1]!] } as api.Design;
    expect(outlinerRows(shuffled, api.EMPTY_COMPANION, none, '').map((r) => r.id)).toEqual([1, 2, 3]);
  });
});

/**
 * A library (design plus companion) with a Table prop of three Mesh parts, and a design with two Hull parts of its own
 * and the Table placed linked from it. `legs` are the placed copies' part ids in member order; `plain` is a part that
 * isn't placed.
 */
function placedTable(): { lib: api.LibraryInput; d: api.Design; c: api.Companion; key: string; legs: number[]; plain: number } {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Props') as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-test', next: 1, props: {} } } } as never);
  const ids: number[] = [];
  for (const box of [[[0, 0, 2.5], [4, 2, 3]], [[0, 0, 0], [0.3, 0.3, 2.5]], [[3.7, 0, 0], [4, 0.3, 2.5]]] as const) {
    const before = doc.design.parts.length;
    doc.apply(api.commandOf(api.addPartOfType('Mesh', { faces: api.box([...box[0]] as [number, number, number], [...box[1]] as [number, number, number]) })) as never);
    ids.push(doc.design.parts[before]!.id);
  }
  doc.apply(api.commandOfCompanionEdit(api.makeProp('Table', ids)) as never);
  const lib: api.LibraryInput = { design: doc.design as unknown as api.Design, companion: doc.companion as unknown as api.Companion, path: 'Props.SoH' };
  const key = Object.keys(api.libraryOf(lib.companion)!.props)[0]!;
  const target = new api.DesignDocument(hulls(1) as never);
  target.apply(api.commandOf(api.placeProps(lib, [{ prop: key, matrix: api.translation([5, 5, 0]), roomGroup: null }], true)) as never);
  const d = target.design as unknown as api.Design;
  const c = target.companion as unknown as api.Companion;
  return { lib, d, c, key, legs: d.parts.map((p) => p.id).filter((id) => id !== 1), plain: 1 };
}

describe('outlinerRows prop marks', () => {
  it("a placed leg's row carries the prop name, no override, status current; painted: override paint", () => {
    const t = placedTable();
    const rows = outlinerRows(t.d, t.c, none, '', () => 'current');
    const leg = rows.find((r) => r.id === t.legs[1])!;
    expect(leg.prop).toEqual({ kind: 'placed', name: 'Table', override: null, status: 'current' });
    expect(rows.find((r) => r.id === t.plain)!.prop).toBeNull();
    const doc = new api.DesignDocument(t.d as never, { companion: t.c } as never);
    doc.apply(api.commandOf(api.setFaceAttributes(t.legs[1]!, 'all', { texIndex: 3 })) as never);
    const after = outlinerRows(doc.design as unknown as api.Design, doc.companion as unknown as api.Companion, none, '', () => 'current');
    expect(after.find((r) => r.id === t.legs[1])!.prop).toEqual({ kind: 'placed', name: 'Table', override: { shape: false, paint: true }, status: 'current' });
    expect(after.find((r) => r.id === t.legs[0])!.prop).toMatchObject({ override: null });
  });

  it('with the library missing, every placed row says missing', () => {
    const t = placedTable();
    const rows = outlinerRows(t.d, t.c, none, '', () => 'missing');
    for (const id of t.legs) expect(rows.find((r) => r.id === id)!.prop).toMatchObject({ kind: 'placed', status: 'missing' });
    // The two words only the page's reads give pass through as they are.
    for (const s of ['outside', 'unreadable'] as const) expect(outlinerRows(t.d, t.c, none, '', () => s).find((r) => r.id === t.legs[0])!.prop).toMatchObject({ status: s });
    // With no status source, a placed row is current.
    expect(outlinerRows(t.d, t.c, none, '').find((r) => r.id === t.legs[0])!.prop).toMatchObject({ status: 'current' });
  });

  it("in a library, a member row carries its prop's name; the filter finds parts by prop name", () => {
    const t = placedTable();
    const rows = outlinerRows(t.lib.design, t.lib.companion, none, '');
    expect(rows.every((r) => r.prop?.kind === 'member' && r.prop.name === 'Table')).toBe(true);
    expect(rows).toHaveLength(3);
    expect(outlinerRows(t.lib.design, t.lib.companion, none, 'table').map((r) => r.id)).toEqual(rows.map((r) => r.id));
    expect(outlinerRows(t.lib.design, t.lib.companion, none, 'sofa')).toEqual([]);
    // In the design, the placed parts are found by the prop's name too, the part of its own is not.
    expect(outlinerRows(t.d, t.c, none, 'table').map((r) => r.id)).toEqual(t.legs);
  });
});

describe('prop mark words', () => {
  it('every standing has its own tooltip line, a current prop has none, and an override says which kind', () => {
    const placed = (status: PlacedStatus, override: { shape: boolean; paint: boolean } | null = null) => propMarkTips({ kind: 'placed', name: 'Table', override, status });
    expect(placed('current').status).toBeNull();
    const lines = (['outOfDate', 'missing', 'otherLibrary', 'notInLibrary', 'outside', 'unreadable', 'noProject'] as const).map((s) => placed(s).status);
    expect(new Set(lines).size).toBe(7);
    expect(lines).not.toContain(null);
    expect(placed('current', { shape: false, paint: true }).override).toBe(TEXT.outliner.prop.overridePaint);
    expect(placed('current', { shape: true, paint: false }).override).toBe(TEXT.outliner.prop.overrideShape);
    expect(placed('current', { shape: true, paint: true }).override).toBe(TEXT.outliner.prop.overrideBoth);
    // A module or a crew spot is named as itself, never as paint; with anything else, as the list of what changed.
    const tip = (o: api.PartOverride): string | null => propMarkTips({ kind: 'placed', name: 'Table', override: o, status: 'current' }).override;
    const P = TEXT.outliner.prop;
    expect(tip({ shape: false, paint: false, module: true })).toBe(P.overrideModule);
    expect(tip({ shape: false, paint: false, spots: true })).toBe(P.overrideSpots);
    const K = P.overrideKinds;
    expect(tip({ shape: true, paint: false, module: true })).toBe(P.overrideMany(TEXT.interior.listed([K.shape], K.module)));
    expect(tip({ shape: false, paint: true, spots: true })).toBe(P.overrideMany(TEXT.interior.listed([K.paint], K.spots)));
    expect(tip({ shape: true, paint: true, module: true, spots: true })).toBe(P.overrideMany(TEXT.interior.listed([K.shape, K.paint, K.module], K.spots)));
    expect(new Set([P.overrideModule, P.overrideSpots, P.overridePaint, P.overrideShape]).size).toBe(4);
    expect(propMarkTips({ kind: 'member', name: 'Table' })).toEqual({ link: TEXT.outliner.prop.member('Table'), override: null, status: null });
  });

  it("the status line's label adds a placed part's prop and standing, and leaves another part's alone", () => {
    const t = placedTable();
    expect(labelWithProp('Hull #1', t.c, t.plain, () => 'missing')).toBe('Hull #1');
    expect(labelWithProp('Mesh #2', t.c, t.legs[0]!, () => 'unreadable')).toBe(TEXT.placedStatus.after('Mesh #2', 'Table', TEXT.placedStatus.unreadable));
    expect(labelWithProp('Mesh #2', t.c, t.legs[0]!)).toBe(TEXT.placedStatus.after('Mesh #2', 'Table', TEXT.placedStatus.current));
  });
});

describe('rangeIds', () => {
  const row = (id: number, o: Partial<OutlinerRow> = {}): OutlinerRow => ({ id, label: `Hull #${id}`, hidden: false, locked: false, selected: false, active: false, prop: null, kind: null, ...o });

  it('rangeIds takes the rows between the active one and the clicked one, skipping hidden and locked', () => {
    const rows = [row(1), row(2, { hidden: true }), row(3), row(4, { locked: true }), row(5), row(6)];
    // Downward and upward; the clicked row comes last, so it becomes the active one.
    expect(rangeIds(rows, 1, 5)).toEqual([1, 3, 5]);
    expect(rangeIds(rows, 6, 3)).toEqual([6, 5, 3]);
    expect(rangeIds(rows, 3, 3)).toEqual([3]);
    // No active row, or one the filter left out: the clicked row alone.
    expect(rangeIds(rows, null, 5)).toEqual([5]);
    expect(rangeIds(rows, 99, 5)).toEqual([5]);
    // A clicked row that can't be picked gives nothing.
    expect(rangeIds(rows, 1, 4)).toEqual([]);
  });
});

describe('rowsInSight', () => {
  it("rowsInSight keeps the drawn rows to the panel's height and a few more", () => {
    expect(rowsInSight({ scrollTop: 0, viewPx: 220, rowPx: 22, count: 5000, extra: 5 })).toEqual({ first: 0, last: 14 });
    expect(rowsInSight({ scrollTop: 22000, viewPx: 220, rowPx: 22, count: 5000, extra: 5 })).toEqual({ first: 995, last: 1014 });
    // At the end, and with fewer rows than fit, nothing past the last row.
    expect(rowsInSight({ scrollTop: 109780, viewPx: 220, rowPx: 22, count: 5000, extra: 5 })).toEqual({ first: 4985, last: 4999 });
    expect(rowsInSight({ scrollTop: 0, viewPx: 220, rowPx: 22, count: 3, extra: 5 })).toEqual({ first: 0, last: 2 });
    expect(rowsInSight({ scrollTop: 0, viewPx: 220, rowPx: 22, count: 0, extra: 5 })).toEqual({ first: 0, last: -1 });
  });
});

describe('editModeClick', () => {
  it('a row clicked in edit mode: its own part changes nothing, another editable part takes edit mode, a missing part leaves it', () => {
    const d = api.applyEdits(api.newDesign('spacecraft', 'T'), [
      api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [1, 1, 1]) }),
      api.addPartOfType('Mesh', { faces: api.box([2, 0, 0], [3, 1, 1]) }),
      api.addPartOfType('Turret', { faces: api.box([4, 0, 0], [5, 1, 1]) }),
    ]).design;
    expect(editModeClick(d, 1, 1)).toBe('none');
    expect(editModeClick(d, 1, 2)).toBe('switch');
    expect(editModeClick(d, 2, 1)).toBe('switch');
    expect(editModeClick(d, 1, 3)).toBe('switch');
    expect(editModeClick(d, 1, 999)).toBe('leave');
  });
});

describe('a companion with no names', () => {
  it('rows still read, as core reads a companion made before part names were kept', () => {
    const { names: _names, ...old } = JSON.parse(api.writeCompanion(api.EMPTY_COMPANION)) as Record<string, unknown>;
    expect(outlinerRows(hulls(2), api.readCompanion(JSON.stringify(old)).companion as unknown as api.Companion, none, '').map((r) => r.label)).toEqual(outlinerRows(hulls(2), api.EMPTY_COMPANION, none, '').map((r) => r.label));
  });
});

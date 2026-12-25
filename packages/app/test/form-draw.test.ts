// SPDX-License-Identifier: MIT
// The ship from the side and a cross-section on a canvas that writes down its calls, and what lies under the pointer (renderer/model/form/form-side.ts,
// form-section.ts).
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { C, ink, pxAt, type Px } from '../src/renderer/drawing/sheet';
import { drawFormSection, hitFormSection, type FormSectionLook } from '../src/renderer/model/form/form-section';
import { movedCorner, newShape, withCorner, withSection } from '../src/renderer/model/form/form-shape';
import { alongAt, drawFormSide, hitFormSide, sideBounds, type FormSideLook } from '../src/renderer/model/form/form-side';
import type { FormRow } from '../src/renderer/model/form/form-state';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import { TEXT } from '../src/shared/text';
import { pen } from './helpers/pen';

const T = TEXT.model.form.pane;
/** 4 m wide, 3 m high, 12 m long, with a third section in the middle. */
const block = withSection(newShape('block', 'y', [0, 0, 0]), 0)!.shape;
const round = newShape('roundedBox', 'y', [0, 0, 0]);

/** A section at 100 px a meter, the middle of a 4 by 3 m one in the middle of 600 by 500 px. */
const section = (shape: api.FormShape, more: Partial<FormSectionLook> = {}): FormSectionLook => ({ size: [600, 500], scale: 100 / M, middle: [0, 1.5 * M], units: 'm', shape, section: 1, corner: null, hot: null, locked: false, wrong: false, ...more });
/** A place of it by meters. */
const spot = (p: FormSectionLook, u: number, v: number): Px => pxAt(p, [u * M, v * M]);

describe('a cross-section', () => {
  it('is drawn with its neighbors dashed and its handles, and without them when it is locked', () => {
    const wide = movedCorner(block, 0, 'c2', [M, 0], 'one');
    const c = pen();
    drawFormSection(c.ctx, section(wide));
    // The section itself, four sides; the neighbor aft, wider at the top; the one forward.
    expect(c.lines(ink(C.text))).toHaveLength(4);
    const p = section(wide);
    const [top, other] = [spot(p, 3, 3), spot(p, -3, 3)].map((q) => q.map(Math.round));
    expect(c.lines(ink(C.wayIn, 0.55))).toEqual(expect.arrayContaining([[top, other]]));
    expect(c.lines(ink(C.hull, 0.6))).toHaveLength(4);
    expect(c.words()).toEqual([T.beside.y[0], T.beside.y[1]]);
    const locked = pen();
    drawFormSection(locked.ctx, section(wide, { locked: true, corner: 'c2' }));
    // Two corners and their images are squares of four lines each.
    expect(c.lines(ink(C.plate, 0.9))).toHaveLength(8);
    expect(locked.lines(ink(C.plate, 0.9))).toHaveLength(0);
    expect(locked.words()).toEqual([T.beside.y[0], T.beside.y[1]]);
  });

  it('says where the corner in hand is, and shows a line that crosses itself in red', () => {
    const c = pen();
    drawFormSection(c.ctx, section(block, { corner: 'c2', wrong: true }));
    expect(c.words()).toContain(T.at('2.00 m', '3.00 m'));
    expect(c.lines(ink(C.text))).toHaveLength(0);
    // The place is the ship's: a form that stands 1 m higher has its corner there.
    const high = pen();
    drawFormSection(high.ctx, section(withSection(newShape('block', 'y', [0, 0, 1 * M]), 0)!.shape, { corner: 'c2' }));
    expect(high.words()).toContain(T.at('2.00 m', '4.00 m'));
  });

  it('of a wing, whose halves differ, has every corner by itself, fore and aft of one another', () => {
    const wing = newShape('block', 'x', [0, 0, 0]);
    const p = section(wing, { corner: '-c2' });
    const c = pen();
    drawFormSection(c.ctx, p);
    expect(c.words()).toContain(T.atAlong('-2.00 m', '3.00 m'));
    // Four handles of its own, and no line for a middle.
    expect(c.lines(ink(C.plate, 0.9))).toHaveLength(16);
    expect(c.lines(ink(C.middle, 0.45))).toHaveLength(0);
    expect(hitFormSection(spot(p, -2, 3), p)).toEqual({ corner: '-c2', image: false });
    expect(hitFormSection(spot(p, 0.5, 0), p)).toMatchObject({ stretch: '-c1', image: false });
  });

  it('gives the pointer its corners first, on either half, then its edges', () => {
    const p = section(block);
    expect(hitFormSection(spot(p, 2, 3), p)).toEqual({ corner: 'c2', image: false });
    expect(hitFormSection(spot(p, -2.05, 0.05), p)).toEqual({ corner: 'c1', image: true });
    const edge = hitFormSection(spot(p, 2.03, 0.75), p);
    expect(edge).toMatchObject({ stretch: 'c1', image: false });
    expect((edge as { t: number }).t).toBeCloseTo(0.25, 6);
    // Under the hull from the middle out, and over it back to the middle.
    expect(hitFormSection(spot(p, 1, 0), p)).toMatchObject({ stretch: 'middle', image: false });
    expect(hitFormSection(spot(p, -1, 3), p)).toMatchObject({ stretch: 'c2', image: true });
    // On none of them it is the section itself, or nothing beside it.
    expect(hitFormSection(spot(p, 0.5, 1.5), p)).toEqual({ inside: true });
    expect(hitFormSection(spot(p, 2.5, 1.5), p)).toBeNull();
    expect(hitFormSection(spot(p, 2, 3), section(block, { locked: true }))).toBeNull();
  });

  it('shows and hits collinear rail corners from other sections, and draws neighbor tie lines on hover', () => {
    const { shape, corner } = withCorner(block, 'c1', 0.5);
    const bent = movedCorner(shape, 0, corner, [0.5 * M, 0], 'one');
    // On section 1, `corner` lies straight along the side edge, yet is drawn as a rail diamond and directly hittable.
    const plain = section(bent, { section: 1 });
    expect(hitFormSection(spot(plain, 2, 1.5), plain)).toEqual({ corner, image: false });
    const c = pen();
    drawFormSection(c.ctx, section(bent, { section: 1, hot: corner }));
    // Tie lines to both aft (C.wayIn) and forward (C.hull) neighbor outlines are drawn when hovered.
    expect(c.lines(ink(C.wayIn, 0.85)).length).toBeGreaterThan(0);
    expect(c.lines(ink(C.hull, 0.85)).length).toBeGreaterThan(0);
    // Hovering an edge also draws preview tie lines to neighboring outlines.
    const edgePen = pen();
    drawFormSection(edgePen.ctx, section(block, { section: 1, stretch: { stretch: 'c1', t: 0.5, image: false } }));
    expect(edgePen.lines(ink(C.wayIn, 0.85)).length).toBeGreaterThan(0);
    expect(edgePen.lines(ink(C.hull, 0.85)).length).toBeGreaterThan(0);
  });

  it('takes a round corner in the middle of its rounding, and says of the rest that it is one', () => {
    const p = section(round, { section: 0 });
    const r = 0.75, on = (deg: number): Px => spot(p, 2 - r + r * Math.cos((deg * Math.PI) / 180), 3 - r + r * Math.sin((deg * Math.PI) / 180));
    expect(hitFormSection(on(45), p)).toEqual({ corner: 'c2', image: false });
    expect(hitFormSection(on(22.5), p)).toEqual({ round: 'c2', image: false });
  });
});

describe('the ship from the side', () => {
  const row = (part: number, shape: api.FormShape, name = `Form ${part}`): FormRow => ({ part, of: part, name, shape, bothSides: false });
  const pylon = newShape('block', 'x', [0, 0, 6 * M]);
  const side = (more: Partial<FormSideLook> = {}): FormSideLook => ({ size: [800, 300], scale: 40 / M, middle: [0, 1.5 * M], units: 'm', forms: [row(1, block), row(2, pylon)], form: null, locked: false, hot: null, between: null, ...more });

  it('without a form picked gives the one under the pointer, the nearest to starboard first', () => {
    const p = side();
    expect(hitFormSide(pxAt(p, [5 * M, 1 * M]), p)).toEqual({ form: 1 });
    expect(hitFormSide(pxAt(p, [1 * M, 7 * M]), p)).toEqual({ form: 2 });
    expect(hitFormSide(pxAt(p, [5 * M, 7 * M]), p)).toBeNull();
    const over = side({ forms: [row(1, block), row(3, block)] });
    expect(hitFormSide(pxAt(over, [0, 1 * M]), over)).toEqual({ form: 3 });
    const c = pen();
    drawFormSide(c.ctx, side({ hot: { form: 2 } }));
    expect(c.words()).toEqual(['Form 2', T.stern]);
    expect(sideBounds(p)).toEqual({ x0: expect.closeTo(-6 * M, 6), x1: expect.closeTo(6 * M, 6), y0: expect.closeTo(0, 6), y1: expect.closeTo(9 * M, 6) });
    expect(sideBounds({ forms: [], form: null })).toBeNull();
  });

  it('shows the sections of the picked form, the one in hand in amber, and where another would go', () => {
    const p = side({ form: { part: 1, shape: block, section: 1 }, hot: { section: 2 }, between: 3 * M });
    const c = pen();
    drawFormSide(c.ctx, p);
    const x = (at: number): number => Math.round(pxAt(p, [at * M, 0])[0]);
    expect(c.lines(ink(C.picked)).map(([a]) => Math.round(a[0]))).toEqual([x(0)]);
    // White: the hot one, and the dashed line between two.
    expect(c.lines(ink(C.light)).map(([a]) => Math.round(a[0]))).toEqual([x(6), x(3)]);
    expect(c.words()).toEqual([T.stern, T.side(3)]);
    expect(c.lines(ink(C.hull, 0.3)).length).toBeGreaterThan(0);
    const narrow = pen();
    drawFormSide(narrow.ctx, { ...p, size: [400, 300] });
    expect(narrow.words()).toContain(T.sideShort);
  });

  it('gives the pointer a section by its line, and else the place along the form', () => {
    const p = side({ form: { part: 1, shape: block, section: 1 } });
    expect(hitFormSide(pxAt(p, [6.1 * M, 1.5 * M]), p)).toEqual({ section: 2 });
    expect(hitFormSide(pxAt(p, [6.1 * M, 0]), p)).toEqual({ section: 2, edge: 'bottom' });
    const between = hitFormSide(pxAt(p, [3 * M, 1.5 * M]), p) as { between: number };
    expect(hitFormSide(pxAt(p, [3 * M, 0]), p)).toEqual({ after: 1, edge: 'bottom' });
    expect(between.between).toBeCloseTo(3 * M, 6);
  });

  it('counts along a form as the ship does, and draws one that is turned alone', () => {
    const moved: api.FormShape = { ...block, frame: [1, 0, 0, 0, 0, 1, 0, 10 * M, 0, 0, 1, 0, 0, 0, 0, 1] };
    expect(alongAt(moved, 12 * M)).toBeCloseTo(2 * M, 6);
    const turned: api.FormShape = { ...block, frame: [0, -1, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] };
    const c = pen();
    drawFormSide(c.ctx, side({ form: { part: 1, shape: turned, section: 0 } }));
    expect(c.lines(ink(C.hull, 0.3))).toHaveLength(0);
    expect(c.words()).toEqual([T.side(3)]);
    // A pylon is seen along itself.
    const b = sideBounds({ forms: [row(1, block)], form: { part: 2, shape: pylon } } as never)!;
    expect([b.x0 / M, b.x1 / M, b.y0 / M, b.y1 / M].map((v) => +v.toFixed(6))).toEqual([-6, 6, 6, 9]);
  });
});

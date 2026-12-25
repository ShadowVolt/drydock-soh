// SPDX-License-Identifier: MIT
// The editor's layout as it is saved: what isn't one reads as the default, part by part.
import { describe, expect, it } from 'vitest';
import { DEFAULT_LAYOUT, layoutOf, SHELF_ICONS, SHELF_WIDTHS, shelfWidthOf } from '../src/shared/layout';
import { addedEntries, onRightClick, ownMenu } from '../src/renderer/frame/right-click';

describe('the layout', () => {
  it('reads what is right and leaves the rest at the default', () => {
    expect(layoutOf(undefined)).toEqual(DEFAULT_LAYOUT);
    expect(layoutOf({ leftWidth: 9999, leftFolded: 'yes', jobs: { interior: 'crew', surface: 'crew' } })).toEqual({ ...DEFAULT_LAYOUT, jobs: { ...DEFAULT_LAYOUT.jobs, interior: 'crew' } });
    expect(layoutOf({ leftWidth: 300.4, leftFolded: true }).leftWidth).toBe(300);
    expect([layoutOf({ reportWidth: 900.2 }).reportWidth, layoutOf({ reportWidth: 90 }).reportWidth]).toEqual([900, DEFAULT_LAYOUT.reportWidth]);
  });
  it('keeps the tool shelf at icons or at a width its names fit', () => {
    expect([0, 90, 100, 180, 999].map(shelfWidthOf)).toEqual([SHELF_ICONS, SHELF_ICONS, SHELF_WIDTHS[0], 180, SHELF_WIDTHS[1]]);
  });
});

describe('a right click', () => {
  it('opens the menu of the newest owner with something there; the others add to the Object menu, until they leave', () => {
    const entry = { id: 'x', label: 'X', enabled: true, run: () => undefined };
    const off = [onRightClick({ own: (px) => (px[0] < 10 ? { title: 'Old', entries: [entry] } : null), adds: () => [entry] }), onRightClick({ own: (px) => (px[0] < 5 ? { title: 'New', entries: [entry] } : null) })];
    expect([ownMenu([1, 0])?.title, ownMenu([7, 0])?.title, ownMenu([20, 0])]).toEqual(['New', 'Old', null]);
    expect(addedEntries([20, 0])).toEqual([{ ...entry, separator: true }]);
    off.forEach((x) => x());
    expect([ownMenu([1, 0]), addedEntries([1, 0])]).toEqual([null, []]);
  });
});

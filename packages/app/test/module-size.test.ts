// SPDX-License-Identifier: MIT
// The view's file (view/view-pane.ts) does not grow: new features go in modules of their own (plan E1's Global
// Constraints). The cap is the line count after Task 2 moved the dispatch out (pre-flight F15), lowered to 1,701 when
// Task 9's fix round moved the picture commits to model/reference-selection.ts, so freed lines aren't spent later; plan
// E2 Task 2 lowered it to 1,657 when the landing code moved to view/landing.ts, and Task 3 to 1,645 when the pivot
// went to view/pivot.ts and the swallowed clicks after a session to view/window-grab.ts; Task 4 to 1,628 when the
// handles' placing and drawing went to view/handle-spot.ts; Task 13 to 1,596 when the tool shelf went to
// view/view-toolbar.ts, the edge extrude session taking part of what it freed. The trim tab lowered it to 1,579 when the
// words at the pointer went to view/hover-tip.ts.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const lineCount = (rel: string): number => readFileSync(fileURLToPath(new URL(`../${rel}`, import.meta.url)), 'utf8').split('\n').length - 1;

describe('module size', () => {
  it("view-pane.ts does not grow past its size after Task 11 (1,787 at the plan's base)", () => {
    expect(lineCount('src/renderer/view/view-pane.ts')).toBeLessThanOrEqual(1579);
  });
});

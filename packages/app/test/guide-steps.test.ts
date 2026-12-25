// SPDX-License-Identifier: MIT
import { GUIDE_STEPS } from '@drydock-soh/core/api';
import { expect, it } from 'vitest';
import { GUIDE_STEP_IDS } from '../src/shared/guide';
import { TEXT } from '../src/shared/text';

it("the panel's stages hold each of the core's guide steps once, each with words", () => {
  expect([...GUIDE_STEP_IDS].sort()).toEqual(GUIDE_STEPS.map((s) => s.id).sort());
  for (const id of GUIDE_STEP_IDS) {
    const w = TEXT.guide.steps[id];
    expect(w.title && w.todo.length && w.doneWhen.length && w.where.length, id).toBeTruthy();
  }
});

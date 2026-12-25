// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../src/shared/text';
import { problemTitle } from '../src/renderer/checks/problem-text';

const problem = (id: string, title: string): api.Problem =>
  ({ id, severity: 'warning', blocksFinalize: false, source: 'designer', shownByGame: false, title, detail: '', fix: '', parts: [] }) as api.Problem;

describe('problem titles in the checks panel', () => {
  it("the compressed size near the game's limit is titled with the app's own words; any other problem with core's", () => {
    expect(problemTitle(problem('compressed-size-near-limit', 'core words'))).toBe(TEXT.checks.compressedNearLimit);
    expect(problemTitle(problem('no-helm', 'No helm.'))).toBe('No helm.');
  });
});

describe("a problem's words and the game's parts", () => {
  it('are by part numbers only while the parts show', () => {
    const p = { ...problem('door-narrow', 'Door 12 is narrow.'), said: { title: 'The door in Mess is narrow.', detail: '', fix: '' } };
    expect(problemTitle(p, true)).toBe('Door 12 is narrow.');
    expect(problemTitle(p, false)).toBe('The door in Mess is narrow.');
  });
});

// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { openTarget } from '../src/main/tab-rules';
import { asTab } from '../src/main/tabs';

describe('where an opened design goes', () => {
  const a = asTab(10);
  const b = asTab(20);

  it('a file open anywhere switches to its tab; any other open adds a tab, from a blank untitled tab too', () => {
    expect(openTarget({ from: a, path: '/x.SoH', holder: b })).toEqual({ kind: 'switch', tab: b });
    expect(openTarget({ from: a, path: '/x.SoH', holder: null })).toEqual({ kind: 'newTab' });
  });

  it('a tab opening its own file again stays here, edited or not: the page asks', () => {
    expect(openTarget({ from: a, path: '/x.SoH', holder: a })).toEqual({ kind: 'here' });
  });

  it('from no tab (an empty window), an open never stays here', () => {
    expect(openTarget({ from: null, path: '/x.SoH', holder: null })).toEqual({ kind: 'newTab' });
    expect(openTarget({ from: null, path: '/x.SoH', holder: b })).toEqual({ kind: 'switch', tab: b });
  });

  it('New always adds a tab, and never switches', () => {
    expect(openTarget({ from: a, path: null, holder: null })).toEqual({ kind: 'newTab' });
    expect(openTarget({ from: a, path: null, holder: b })).toEqual({ kind: 'newTab' });
  });
});

// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { ClaudeMarks } from '../src/renderer/view/claude-marks';

describe('Claude\'s marks', () => {
  it('Claude\'s change is marked until the user acts, and the selection is left alone', () => {
    const shown: number[][] = []; const said: string[] = [];
    const m = new ClaudeMarks({ show: (ids) => shown.push([...ids]), status: (t) => said.push(t), drawn: (id) => id !== 7 });
    m.change({ kind: 'parts', added: [7, 9], removed: [], changed: [2] }, 'claude', 'Claude, apply_edits: 3 parts changed');
    expect(shown.at(-1)).toEqual([9, 2]); expect(said).toEqual(['Claude, apply_edits: 3 parts changed']);
    m.userActed(); expect(shown.at(-1)).toEqual([]);
    m.change({ kind: 'parts', added: [], removed: [], changed: [2] }, 'claude'); m.change({ kind: 'parts', added: [], removed: [], changed: [1] }, 'user');
    expect(shown.at(-1)).toEqual([]);
  });

  it('a Claude change with no said line leaves the status alone, and a change with unknown parts marks none', () => {
    const shown: number[][] = []; const said: string[] = [];
    const m = new ClaudeMarks({ show: (ids) => shown.push([...ids]), status: (t) => said.push(t), drawn: () => true });
    m.change({ kind: 'design' }, 'claude');
    expect(shown.at(-1)).toEqual([]); expect(said).toEqual([]);
    m.change({ kind: 'parts', added: [3], removed: [5], changed: [3, 4] }, 'claude');
    expect(shown.at(-1)).toEqual([3, 4]); // a part named twice is marked once; a removed one is not drawn
  });
});

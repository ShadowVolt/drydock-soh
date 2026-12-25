// SPDX-License-Identifier: MIT
// What a selection box takes in the Interior tab (renderer/interior/room-box.ts): rooms or parts, never both.
import { describe, expect, it } from 'vitest';
import { boxTakes, type BoxAsk } from '../src/renderer/interior/room-box';
import type { RoomListRow } from '../src/shared/interior-protocol';

const row = (id: string, own: number[], things: number[]): RoomListRow => ({ id, own, contents: [...own, ...things] }) as unknown as RoomListRow;
// Two rooms with a chair each (12, 22), a third, and the hull (1).
const rows = [row('bridge', [10, 11], [12]), row('mess', [20, 21], [22]), row('pod', [30], [])];
const box = (ids: number[], more: Partial<BoxAsk> = {}): ReturnType<typeof boxTakes> => boxTakes({ ids, game: new Set(), rows, whole: () => false, how: 'replace', picked: null, ...more });

describe('a selection box in the Interior tab', () => {
  it('takes the rooms that lie whole in it, whatever else it touches', () => {
    expect(box([1, 10, 12, 20, 22], { whole: (r) => r.id === 'bridge' })).toEqual({ rooms: ['bridge'] });
  });
  it('takes the furniture it is drawn round, without the floor behind it', () => {
    expect(box([1, 10, 12])).toEqual({ parts: [12] });
  });
  it('takes the rooms it touches when nothing stands there', () => {
    expect(box([1, 10, 20])).toEqual({ rooms: ['bridge', 'mess'] });
    expect(box([1, 30])).toEqual({ rooms: ['pod'] });
  });
  it('leaves a box with no room in it to the view, and the parts of the game while they show', () => {
    expect(box([1])).toEqual({ parts: [1] });
    expect(box([10, 11], { game: new Set([11]) })).toEqual({ parts: [11] });
  });
  it('adds and removes what is of a kind with what is picked', () => {
    expect(box([10, 12, 20], { how: 'add', picked: 'rooms' })).toEqual({ rooms: ['bridge', 'mess'] });
    expect(box([10, 12], { how: 'remove', picked: 'parts', whole: () => true })).toEqual({ parts: [10, 12] });
  });
});

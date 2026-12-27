// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../src/shared/text';
import { inUserWords } from '../src/worker/interior/problem-words';

const d = api.applyEdits(api.newDesign('spacecraft', 'Words'), [
  api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
  api.addPartOfType('Mesh', { faces: api.box([12, -2, -2], [14, 2, 2]) }),
]).design;
const on = { design: d, companion: { ...api.EMPTY_COMPANION, names: { '2': 'Fin' } } };
const said = (words: string): string => inUserWords(on, words, () => null, new Map());

describe("a check's words with the game's parts out of sight", () => {
  const hull = TEXT.interior.problems.parts.alone('hull');

  it('calls every part it mentions by number what the user calls it, in a list too', () => {
    expect(said('Delete part 1 or part 2.')).toBe(`Delete ${hull} or Fin.`);
    expect(said('Hulls 1 and 2 overlap.')).toBe(`${hull} and Fin overlap.`);
    expect(said('Nothing. Hull 1 ("Saucer") is open.')).toBe(`Nothing. ${hull.charAt(0).toUpperCase()}${hull.slice(1)} ("Saucer") is open.`);
  });

  it("leaves a room's name as it is, also where a side stands after the number", () => {
    const rooms = { a: { name: 'Room 2, port' } } as unknown as NonNullable<api.Companion['rooms']>['rooms'];
    const two = { design: d, companion: { ...on.companion, rooms: { rooms, links: {} } } };
    expect(inUserWords(two as never, 'Room 2, port has no way in.', () => null, new Map())).toBe('Room 2, port has no way in.');
    expect(inUserWords(two as never, 'room 2 is open.', () => null, new Map())).toBe('Fin is open.');
  });

  it('still names a part where a room is called by its kind alone', () => {
    const rooms = { a: { name: 'Hull' } } as unknown as NonNullable<api.Companion['rooms']>['rooms'];
    const one = { design: d, companion: { ...on.companion, rooms: { rooms, links: {} } } };
    expect(inUserWords(one as never, 'Hull 1 is open.', () => null, new Map())).toBe(said('Hull 1 is open.'));
  });

  it('leaves a length in feet and a number no part has', () => {
    expect(said('It reaches past part 1 ft.')).toBe('It reaches past part 1 ft.');
    expect(said('Clear the reference to part 99.')).toBe('Clear the reference to part 99.');
  });
});

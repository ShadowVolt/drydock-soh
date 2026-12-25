// SPDX-License-Identifier: MIT
// What the room list says beside rooms of one name: only words that separate two of them, and those true of the ship.
import { expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { tellAll, tellApart, type Placed } from '../src/worker/interior/namesakes';

const T = TEXT.interior.rooms.apart;
/** The words of one room, as the list glues them. */
const say = (...words: string[]): string => words.join(', ');
const at = (name: string, x: number, y: number, z = 0): Placed => ({ name, at: [x, y, z] });

it('tells rooms of one name apart by height, side, and place along the ship, and no further than needed', () => {
  expect(tellApart([at('Seats', -4, 10), at('Seats', 4, 10), at('Seats', -4, 2), at('Seats', 4, 2.4), at('Bridge', 0, 0)])).toEqual([say(T.sides.port, T.fore), say(T.sides.starboard, T.fore), say(T.sides.port, T.aft), say(T.sides.starboard, T.aft), null]);
  expect(tellApart([at('Bath', 3, 0), at('Bath', 3, 0, 9)])).toEqual([T.lower, T.upper]);
  expect(tellApart([at('Cabin', -9, 30), at('Cabin', -9, 10), at('Cabin', -9, 20), at('Cabin', 9, 20)])).toEqual([say(T.sides.port, T.fromBow(1)), say(T.sides.port, T.fromBow(3)), say(T.sides.port, T.fromBow(2)), T.sides.starboard]);
  expect(tellApart([at('Shaft', 0, 0, 0), at('Shaft', 0, 0.3, 12)])).toEqual([T.lower, T.upper]);
  // Two in one place: nothing true separates them, so nothing is said.
  expect(tellApart([at('Twin', 5, 5), at('Twin', 5, 5)])).toEqual([null, null]);
});

it('numbers stations that no word tells apart, from port, so that none reads as another', () => {
  expect(tellAll([at('Helm', -3, 9), at('Helm', -8, 9), at('Helm', 6, 9), at('Sensor', 0, 0)])).toEqual([say(T.sides.port, '2'), say(T.sides.port, '1'), T.sides.starboard, null]);
  expect(tellAll([at('Twin', 5, 5), at('Twin', 5, 5)])).toEqual(['1', '2']);
});

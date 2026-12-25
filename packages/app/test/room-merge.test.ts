// SPDX-License-Identifier: MIT
// Merge Rooms keeps the name of the room that was there first, whichever was picked first (renderer/interior/aim.ts).
import { expect, it } from 'vitest';
import { oldestFirst } from '../src/renderer/interior/aim';
import type { RoomId } from '../src/shared/interior-protocol';

it('the room made first stands in front, and rooms only found come last', () => {
  const rooms: RoomId[] = ['room-12', 'read:7', 'room-3'];
  expect(oldestFirst(rooms)).toEqual(['room-3', 'room-12', 'read:7']);
});

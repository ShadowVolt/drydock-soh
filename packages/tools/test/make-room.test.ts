// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { ROOM_TAKERS } from '../src/make-room';
import { tools } from '../src/index';

describe('make_room', () => {
  it('is a field of every tool that can need it, and of no other', () => {
    expect(tools.filter((t) => t.inputSchema.properties?.make_room !== undefined).map((t) => t.name).sort()).toEqual([...ROOM_TAKERS].sort());
  });
});

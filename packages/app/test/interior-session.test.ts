// SPDX-License-Identifier: MIT
// The window's one Interior state over designs opened one after another.
import { describe, expect, it } from 'vitest';
import { interiorState } from '../src/renderer/interior/session';

describe("the Interior tab's state", () => {
  it('can be asked for by a listener while it lets go of the last design', () => {
    const session = { host: {} };
    const ctx = { session } as never;
    const state = interiorState(ctx);
    let told = 0;
    state.onChange(() => {
      told++;
      interiorState(ctx);
    });
    session.host = {};
    interiorState(ctx);
    expect(told).toBe(1);
  });
});

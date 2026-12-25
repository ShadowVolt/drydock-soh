// SPDX-License-Identifier: MIT
// Baked light (renderer/interior/column/baked-light.ts) without the DOM: what it starts with and takes, and that only Make
// these and a bake change the ship, each as one step. What the light does is core's (core-rs: interior/proof/room_light.rs).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { dimTicked, fixStrokes, BakedLight, typedStrength } from '../src/renderer/interior/column/baked-light';
import type { InteriorDeps } from '../src/renderer/interior/deps';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

const fix: api.DimFix = { kind: 'window', key: 'window 7', parts: [7], outline: [[0, 0, 0], [1, 0, 0]], cost: { parts: 2, faces: 12, bytes: 300 }, note: 'The window glows.', made: false };

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => {
  dom = installFakeDom();
  Object.assign((globalThis as unknown as { window: { drydock: object } }).window.drydock, { onSettings: () => {}, settings: async () => ({}) });
});
afterEach(() => dom.restore());

const settle = async (): Promise<void> => {
  for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0));
};

/** The panel on one picked room, over a host that answers its questions and counts the edits it is asked to make. */
function panel() {
  const edit = vi.fn(async () => undefined);
  const host = {
    design: api.newDesign('spacecraft', 'Light'),
    companion: api.EMPTY_COMPANION,
    mark: 1,
    edit,
    interior: async (a: { kind: string }) => ({
      ok: true,
      found: a.kind === 'dimFixes' ? [fix] : a.kind === 'bakeStep' ? { done: 1, of: 1 } : { lights: { parts: 1, faces: 2 }, notes: [], dim: true, baked: false },
    }),
  };
  const deps = {
    ctx: { selection: { ids: [], onChange: () => () => {} }, status: vi.fn(), view: { mode: 'object', viewport: { invalidate: () => {} } } },
    state: { rooms: ['r1'], activeRoom: 'r1', row: () => null },
    host: () => host,
    overlay: new THREE.Group(),
  } as unknown as InteriorDeps;
  return { panel: new BakedLight(deps), edit };
}

describe('baked light', () => {
  it('ticks Dim only for a room that is not Dim, takes a strength of 0 to 10, and dashes an unticked fix', () => {
    expect(dimTicked(null, null)).toBe(false);
    expect(dimTicked({ dim: true }, true)).toBe(false);
    expect(dimTicked({ dim: false }, null)).toBe(true);
    expect(dimTicked({ dim: false }, false)).toBe(false);
    expect(typedStrength('2,5')).toBe(2.5);
    for (const bad of ['', '-1', '11', 'much']) expect(typeof typedStrength(bad)).toBe('string');
    expect(fixStrokes([fix], new Set())[0]!.dashed).toBe(false);
    expect(fixStrokes([fix], new Set(['window 7']))[0]!.dashed).toBe(true);
  });

  it('changes nothing while it only shows fixes, and makes them in one step', async () => {
    const p = panel();
    await settle();
    expect(p.edit).not.toHaveBeenCalled();
    const make = (p.panel.element as unknown as FakeEl).querySelectorAll('button').find((b) => b.textContent === TEXT.interior.light.makeThese)!;
    make.click();
    await settle();
    expect(p.edit).toHaveBeenCalledTimes(1);
  });

  it('stands on the card for rooms, and in the column for objects', () => {
    // One host for good, as the page has: a new one at each question would be asked anew without end.
    const host = { design: api.newDesign('spacecraft', 'Light'), companion: api.EMPTY_COMPANION, mark: 1, interior: async () => ({ ok: false, stale: true }) };
    const deps = { ctx: { selection: { ids: [], onChange: () => () => {} }, status: vi.fn(), view: { mode: 'object', viewport: { invalidate: () => {} } } }, state: { rooms: ['r1'], activeRoom: 'r1', row: () => null }, host: () => host, overlay: new THREE.Group() } as unknown as InteriorDeps;
    expect([new BakedLight(deps, 'rooms').element.hidden, new BakedLight(deps, 'objects').element.hidden, new BakedLight(deps).element.hidden]).toEqual([false, true, false]);
  });

  it('bakes in one step', async () => {
    const p = panel();
    await settle();
    await p.panel.bake();
    expect(p.edit).toHaveBeenCalledTimes(1);
  });
});

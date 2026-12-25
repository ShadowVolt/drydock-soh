// SPDX-License-Identifier: MIT
// The Interior tab for its columns, without a window: a ship on the worker loop, the real InteriorState, and a context that
// keeps what is said and run. A panel is `put` on it and hears of the state as the tab's panels do. Install the fake DOM first.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { FEET_PER_METER as M } from '../../src/shared/grid-snap';
import type { InteriorJob } from '../../src/shared/interior-menu';
import type { Units } from '../../src/shared/ipc';
import type { InteriorDeps, InteriorPanel } from '../../src/renderer/interior/deps';
import { PreviewBoard } from '../../src/renderer/interior/drag';
import { HeldThing } from '../../src/renderer/interior/hands/held';
import { InteriorState } from '../../src/renderer/interior/state';
import type { FakeEl } from './fake-dom';
import { loopHost, settle } from './loop-host';

export { settle } from './loop-host';

/** A hull of 12 x 26 x 8 m about the ship's middle: its bottom is 4 m under it. */
export const hullBox = (): api.Edit => api.addPartOfType('Hull', { faces: api.box([-6 * M, -13 * M, -4 * M], [6 * M, 13 * M, 4 * M]) });
/** A room of `size` meters with the middle of its floor at `at`, the height over the hull's bottom. */
export const roomAt = (name: string, size: api.Vec3, at: api.Vec3): api.Edit =>
  api.makeRoom({ starter: 'box', size: size.map((x) => x * M) as unknown as api.Vec3, frame: [1, 0, 0, at[0] * M, 0, 1, 0, at[1] * M, 0, 0, 1, (at[2] - 4) * M, 0, 0, 0, 1] as unknown as api.Mat4 }, { name, surfaces: { floor: 'plain', walls: 'plain', ceiling: 'plain' } });

/** Everything under a fake element, itself first. */
export const under = (e: unknown): FakeEl[] => [e as FakeEl, ...(e as FakeEl).all()];
/** Those of them with this text of their own. */
export const saying = (e: unknown, text: string): FakeEl[] => under(e).filter((x) => x.textContent === text);

export async function columnsOf(edits: readonly api.Edit[], units: Units = 'm') {
  const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
  for (const e of edits) await host.edit('ship', [e]);
  await settle();
  const state = new InteriorState({ host: () => host });
  const said: string[] = [], ran: string[] = [];
  const turned = new Set<() => void>();
  let job: InteriorJob = 'layout';
  const off = (): (() => void) => () => undefined;
  const ctx = {
    units: () => units, keymap: () => [], keyTip: off, status: (text: string) => void said.push(text), goTo: (tab: string) => void ran.push(tab),
    selection: { ids: [] as number[], onChange: off, set: () => undefined },
    session: { host, onState: off },
    actions: { available: () => true, run: (a: string) => (ran.push(a), true) },
    moves: { standsIn: false },
    jobs: { interior: { all: ['layout', 'furnish', 'crew'], get now() { return job; }, set: (to: InteriorJob) => ((job = to), turned.forEach((fn) => fn())), onChange: (fn: () => void) => (turned.add(fn), () => void turned.delete(fn)) } },
    view: { mode: 'object', onUnits: off, edit: { on: false, toggle: () => undefined, onChange: off }, scene: { boxOf: () => null, frameBox: () => null }, viewport: { invalidate: () => undefined } },
  };
  const held = new HeldThing();
  const pulled: { readonly pull?: api.PullTo; readonly instead?: api.As }[] = [];
  const d = {
    ctx, state, host: () => host, surface: () => null, previews: new PreviewBoard(), overlay: new THREE.Group(), held,
    pull: async (pull: api.PullTo) => (pulled.push({ pull }), true), instead: async (instead: api.As) => (pulled.push({ instead }), true),
  } as unknown as InteriorDeps;
  host.onChange(() => state.stepped());
  state.start();
  await state.fresh;
  await settle();
  const put = <P extends InteriorPanel>(p: P): P => {
    state.onChange((what) => p.update(what));
    return p;
  };
  /** The room of a name, by its key. */
  const room = (name: string): string => state.view!.rooms.find((r) => r.name === name)!.id;
  return { host, state, d, said, ran, put, room, held, pulled };
}

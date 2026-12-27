// SPDX-License-Identifier: MIT
// The Interior tab as the placing tools need it, without a window: a ship on the worker loop with a corridor and two cabins, the real InteriorState, a scene with nothing drawn, and a context that keeps what is said, run and asked. Install the fake DOM first; `answers` are what
// the questions with buttons get, in turn.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import type { InteriorDeps, InteriorPanel } from '../../src/renderer/interior/deps';
import { PreviewBoard } from '../../src/renderer/interior/drag';
import { InteriorState } from '../../src/renderer/interior/state';
import type { InteriorJob } from '../../src/shared/interior-menu';
import type { RoomId } from '../../src/shared/interior-protocol';
import { KEYMAP } from '../../src/shared/keys';
import { FakeEl } from './fake-dom';
import { loopHost, settle } from './loop-host';
import { shownParts } from './shown-parts';
import { hullBox, roomAt } from './column-ship';

/** The corridor is 1.6 m wide, 6 m long and 2.5 m high; the cabins are 3 by 3 m. */
export const SHIP: readonly api.Edit[] = [hullBox(), roomAt('Corridor', [1.6, 6, 2.5], [0, 0, 0.5]), roomAt('Port cabin', [3, 3, 2.5], [-3, 0, 0.5]), roomAt('Starboard cabin', [3, 3, 2.5], [3, 0, 0.5])];

export async function furnishRig(edits: readonly api.Edit[] = SHIP) {
  const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
  for (const e of edits) await host.edit('ship', [e]);
  await settle();
  const said: string[] = [], ran: string[] = [], asked: string[] = [], answers: number[] = [];
  if (!('addEventListener' in (globalThis as unknown as { window: object }).window)) Object.assign((globalThis as unknown as { window: object }).window, { addEventListener: () => undefined, removeEventListener: () => undefined });
  (globalThis as unknown as { window: { drydock: object } }).window.drydock = {
    ask: async (q: { message: string }) => (asked.push(q.message), answers.shift() ?? 0),
    textureSources: async () => ({}),
  };
  // What asks whether a key was pressed in a field looks for it.
  const g = globalThis as Record<string, unknown>;
  const was = g.HTMLElement;
  g.HTMLElement = FakeEl;
  const state = new InteriorState({ host: () => host });
  const off = (): (() => void) => () => undefined;
  let job: InteriorJob = 'furnish';
  const element = new FakeEl('div');
  const canvas = new FakeEl('canvas');
  element.append(canvas);
  const view = {
    mode: 'object', element, pointer: null as [number, number] | null, onUnits: off, edit: { on: false, toggle: () => undefined, onChange: off },
    scene: { clipPlanes: () => [], inSight: () => false, object: () => null, root: new THREE.Group() },
    viewport: { invalidate: () => undefined, orbit: { target: [0, 0, 0] }, ray: () => new THREE.Ray(), basis: () => ({ toward: [0, -1, 0] }) },
    shown: shownParts(() => host), toolPreview: { show: () => undefined },
  };
  const ctx = {
    session: { host, onState: off }, view, units: () => 'm', keymap: () => KEYMAP, emulate: () => false, status: (t: string) => void said.push(t),
    keyTip: (e: { title: string }, text: () => string) => ((e.title = text()), () => undefined),
    selection: { ids: [] as number[], onChange: off, set: () => undefined }, slot: { now: null }, moves: { standsIn: false },
    actions: { available: () => (host.undoLabel === null ? 'nothing' : true), run: (id: string) => void ran.push(id) },
    jobs: { interior: { get now() { return job; }, set: (to: InteriorJob) => void (job = to), onChange: off } },
  };
  const d = { ctx, state, host: () => host, surface: () => null, previews: new PreviewBoard(), overlay: new THREE.Group() } as unknown as InteriorDeps;
  host.onChange(() => state.stepped());
  state.start();
  await state.fresh;
  await settle();
  const room = (name: string): RoomId => state.view!.rooms.find((r) => r.name === name)!.id;
  return {
    host, state, d, ctx, view, said, ran, asked, answers, room,
    put: <P extends InteriorPanel>(p: P): P => {
      state.onChange((what) => p.update(what));
      return p;
    },
    /** Lets a few steps go by, each with its answers. */
    async wait(n = 3): Promise<void> {
      for (let i = 0; i < n; i++) await settle();
    },
    end(): void {
      state.stop();
      g.HTMLElement = was;
    },
  };
}
export type FurnishRig = Awaited<ReturnType<typeof furnishRig>>;

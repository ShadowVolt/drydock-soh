// SPDX-License-Identifier: MIT
// The ship as its crew have it (renderer/interior/crew, worker/interior/people.ts).
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { CrewView, wayOf } from '../src/renderer/interior/crew/crew-view';
import type { InteriorDeps } from '../src/renderer/interior/deps';
import { crewNow } from '../src/worker/interior/people';
import { installFakeDom } from './helpers/fake-dom';

const place = (x: number, y: number): api.Mat4 => [1, 0, 0, x, 0, 1, 0, y, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4;

/** Two rooms with solid wall between them, a berth in one and a helm in each asked for. */
function ship(helm: 'here' | 'there'): api.DesignDocument {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
  const does = (e: api.Edit): void => void doc.apply(api.commandOf(e));
  does(api.addPartOfType('Hull', { faces: api.box([-40, -40, -10], [80, 40, 30]) }));
  does(api.makeRoom({ starter: 'box', size: [20, 20, 10], frame: place(0, 0) }, { name: 'Bunks' }));
  does(api.makeRoom({ starter: 'box', size: [20, 20, 10], frame: place(40, 0) }, { name: 'Bridge' }));
  const key = (name: string): string => Object.entries(doc.companion.rooms!.rooms).find(([, r]) => r.name === name)![0];
  does(api.addUse(key('Bunks'), { kind: 'berth', type: 'BerthCrew', at: api.useFrame(api.PART_TYPES.BerthCrew, [-5, 0, 0], [0, 1, 0], [0, 0, 1]) }));
  const x = helm === 'here' ? 5 : 45;
  does(api.addUse(key(helm === 'here' ? 'Bunks' : 'Bridge'), { kind: 'station', type: 'StationHelm', at: api.useFrame(api.PART_TYPES.StationHelm, [x, 0, 3.5], [-1, 0, 0], [0, 0, 1]) }));
  return doc;
}

describe('who gets where', () => {
  it('has everybody with the station they take, and their way', () => {
    const doc = ship('here');
    const { people } = crewNow(doc, api.FLIGHT_STATE);
    expect(people.length).toBe(1);
    expect(people[0]).toMatchObject({ gets: true, works: true, lies: true, up: [0, 0, 1] });
    expect(doc.design.parts.find((p) => p.id === people[0]!.station)!.type).toBe(api.PART_TYPES.StationHelm);
  });
  it('says who does not get there, with the route that breaks', () => {
    const [p] = crewNow(ship('there'), api.FLIGHT_STATE).people;
    expect(p!.gets).toBe(false);
    expect(p!.route!.walk.failure).not.toBeNull();
    expect(wayOf(p!).length).toBeGreaterThan(0);
  });
});

describe('in the view', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => void (dom = installFakeDom()));
  afterEach(() => dom.restore());

  /** The view over a host that answers as the worker does; `asked`: the states it was asked for. */
  function rig(doc: api.DesignDocument) {
    let job = 'crew';
    const turned: (() => void)[] = [];
    const asked: api.DesignState[] = [];
    const off = () => () => undefined;
    let host = { design: doc.design, companion: doc.companion, mark: '1', interior: async (a: { state: api.DesignState }) => (asked.push(a.state), { ok: true, found: crewNow(doc, a.state) }) };
    const group = { add: () => undefined, remove: () => undefined };
    const viewport = { invalidate: () => undefined, onAfterRender: off, feetPerPixelAt: () => 0.05, inFront: () => true, project: (p: api.Vec3) => [p[0] * 10, p[1] * 10], orbit: { target: [0, 0, 0] } };
    const d = {
      host: () => host, overlay: group, state: { gameParts: false },
      ctx: { view: { element: document.createElement('div'), viewport, scene: { boxOf: () => null }, shown: { snapSkip: () => new Set() } }, jobs: { interior: { get now() { return job; }, onChange: (fn: () => void) => (turned.push(fn), () => undefined) } } },
    } as unknown as InteriorDeps;
    return { view: new CrewView(d), asked, another: () => void (host = { ...host }), leave: () => ((job = 'layout'), turned.forEach((fn) => fn())), wait: async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); } };
  }

  it('puts whoever is lost first with the reason, and a click on them shows their way', async () => {
    const t = rig(ship('there'));
    await t.wait();
    expect(t.view.crew.length).toBe(1);
    expect(t.view.crew[0]!.why).toBeTruthy();
    const { berth } = t.view.crew[0]!;
    // The berth's middle is at x -5.
    expect(t.view.click([-50, 0])).toBe(true);
    expect(t.view.shown).toBe(berth);
    t.view.click([-50, 0]);
    expect(t.view.shown).toBeNull();
    t.view.dispose();
  });
  it('another ship that is opened while Crew is on has its own doors, though one of them has the same number', async () => {
    const doc = ship('here');
    doc.apply(api.commandOf(api.addPartOfType('Door', { faces: api.box([0, 0, 0], [4, 0.3, 7]) })));
    const door = doc.design.parts.find((p) => p.type === api.PART_TYPES.Door)!.id;
    const t = rig(doc);
    await t.wait();
    (t.view as unknown as { turnDoor(id: number): void }).turnDoor(door);
    t.view.update(new Set(['design']));
    expect(t.view.taken).toEqual({ doorIs: { [door]: 'closed' } });
    t.another();
    t.view.update(new Set(['design']));
    expect(t.view.taken).toEqual({});
    t.view.dispose();
  });
  it('asks again for what a door is taken for, and lets go of it with Crew', async () => {
    const t = rig(ship('here'));
    await t.wait();
    const turn = (): void => (t.view as unknown as { turnDoor(id: number): void }).turnDoor(7);
    turn();
    expect(t.view.taken).toEqual({ doorIs: { 7: 'closed' } });
    turn();
    await t.wait();
    expect(t.asked.at(-1)!.doorIs).toEqual({ 7: 'locked' });
    turn();
    expect(t.view.taken).toEqual({});
    turn();
    t.leave();
    expect([t.view.taken, t.view.crew, t.view.known]).toEqual([{}, [], false]);
    t.view.dispose();
  });
});

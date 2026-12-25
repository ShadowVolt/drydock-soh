// SPDX-License-Identifier: MIT
// A door's states shown in the view without touching the design (renderer/view/door-preview.ts): the slider's stops are
// the stored states 0-10, setState draws one through the scene, Play steps them at the game's 50 ms, and clear puts the
// door back as stored. A fake clock and a fake scene that records each call.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { boxFaces, withStateMeshes } from '../../../tools/test/parts';
import { DoorPreview, motionStateOf, PLAY_HOLD_MS, thumbOf, PLAY_STEP_MS, type Clock, type StatePreviewTarget } from '../src/renderer/view/door-preview';
import { ShipScene } from '../src/renderer/view/ship-scene';
import type { DrawArrays } from '@drydock-soh/core-rs';
import { questions } from '../src/shared/questions';
import type { StateDrawing } from '../src/renderer/view/ship-scene';

const W = 38 / 12;

/** Bridge and Hold 1.5 ft apart with addDoorBetween's door between them: 11 stored states. */
function builderDoor(): { d: api.Design; id: number } {
  let d = api.applyEdits(api.newDesign('spacecraft', 'Doors'), [
    api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }),
    api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Hold' }),
  ]).design;
  const room = (g: string): number => d.parts.find((p) => api.partTypeName(p.type) === 'Room' && p.header.group === g)!.id;
  d = api.applyEdits(d, [api.addDoorBetween(room('Bridge'), room('Hold'), { center: [20.75, 6 + W / 2, 4] })]).design;
  return { d, id: d.parts.find((p) => api.partTypeName(p.type) === 'Door')!.id };
}

/** A door storing exactly `states` (each a box moved along y by its number), those in `empty` with no faces, stored Closed. */
function doorWith(states: readonly number[], empty: readonly number[] = []): { d: api.Design; id: number } {
  const d0 = api.applyEdits(api.newDesign('spacecraft', 'S'), [api.addDoor(api.box([0, 0, 0], [0.5, 3, 6]))]).design;
  const id = d0.parts.find((p) => p.type === api.PART_TYPES.Door)!.id;
  const p = api.getPart(d0, id)!;
  const meshes = states.map((s) => ({ state: s, faces: empty.includes(s) ? [] : boxFaces([0, s, 0], [0.5, s + 3, 6]) }));
  const door = withStateMeshes(p, meshes);
  const d = { ...d0, parts: d0.parts.map((x) => (x.id === id ? (door as unknown as api.Part) : x)) } as api.Design;
  // Stored Closed, as a new builder door is (addDoor stores Open, as the game's Make Door).
  return { d: api.applyEdit(d, api.setPartState(id, api.DOOR_STATES.Closed)).design, id };
}

/** Landing gear storing exactly `states` (each a box moved along y by its number), stored in `current`. */
function gearWith(states: readonly number[], current: number): { d: api.Design; id: number } {
  const d0 = api.applyEdits(api.newDesign('spacecraft', 'G'), [api.addLandingGear(api.box([0, 0, 0], [0.5, 3, 6]))]).design;
  const id = d0.parts.find((p) => p.type === api.PART_TYPES.LandingGear)!.id;
  const p = api.getPart(d0, id)!;
  const gear = withStateMeshes(p, states.map((s) => ({ state: s, faces: boxFaces([0, s, 0], [0.5, s + 3, 6]) })));
  const d = { ...d0, parts: d0.parts.map((x) => (x.id === id ? (gear as unknown as api.Part) : x)) } as api.Design;
  return { d: api.applyEdit(d, api.setPartState(id, current)).design, id };
}

/** A clock whose time moves only by advance(ms), running each due tick in order. */
function fakeClock() {
  let now = 0;
  const timers = new Set<{ ms: number; next: number; fn: () => void }>();
  const clock: Clock & { advance(ms: number): void; readonly running: number; now(): number } = {
    every(ms, fn) {
      const t = { ms, next: now + ms, fn };
      timers.add(t);
      return () => void timers.delete(t);
    },
    advance(ms) {
      const end = now + ms;
      for (;;) {
        const due = [...timers].filter((t) => t.next <= end).sort((a, b) => a.next - b.next)[0];
        if (!due) break;
        now = due.next;
        due.next += due.ms;
        due.fn();
      }
      now = end;
    },
    get running() {
      return timers.size;
    },
    now: () => now,
  };
  return clock;
}

/** A scene that records each setStatePreview: the part, and the lowest y of what is drawn (the state's number), or null. */
function fakeTarget() {
  const calls: { id: number; shown: DrawArrays | null; more: number }[] = [];
  const target: StatePreviewTarget & { draws: number } = {
    draws: 0,
    setStatePreview: (id, shown, ...more: unknown[]) => void calls.push({ id, shown, more: more.length }),
    invalidate: () => void target.draws++,
  };
  return { target, calls };
}

/** The state a recorded preview shows, read back from its corners: the y of its lowest corner (doorWith's moves). */
const stateOf = (shown: DrawArrays | null): number | null => (shown === null ? null : Math.min(...shown.position.filter((_, k) => k % 3 === 1)));

describe('a part with two state previews', () => {
  it("a projection preview and a door preview on one part don't replace each other", () => {
    const { d, id } = builderDoor();
    const scene = new ShipScene({ texture: () => null, clear: () => undefined });
    scene.load(d);
    const drawn = (): number => scene.overlays.children.filter((c) => c.name === `door preview ${id}`).length;
    const p = new DoorPreview({ setStatePreview: (i, shown) => scene.setStatePreview(i, shown), invalidate: () => undefined }, fakeClock());
    p.show(d, id);
    p.setState(5);
    expect(drawn()).toBe(1);
    // The gizmo's preview of the same part comes up beside it, then goes without taking the door's.
    scene.setStatePreview(id, questions.drawPart({ design: d, companion: api.EMPTY_COMPANION }, id, 0), 'projection');
    expect(drawn()).toBe(2);
    scene.setStatePreview(id, null, 'projection');
    expect(drawn()).toBe(1);
    // The door's goes without taking one of the gizmo's.
    scene.setStatePreview(id, questions.drawPart({ design: d, companion: api.EMPTY_COMPANION }, id, 0), 'projection');
    p.clear();
    expect(drawn()).toBe(1);
    // The part's own drawing stays hidden while either shows, and returns when both are gone.
    expect(scene.object(id)!.visible).toBe(false);
    scene.setStatePreview(id, null, 'projection');
    expect(drawn()).toBe(0);
    expect(scene.object(id)!.visible).toBe(true);
  });
});

describe('DoorPreview', () => {
  it('setState draws that stored state through the target, and clear puts the part back', () => {
    const { d, id } = builderDoor();
    const { target, calls } = fakeTarget();
    const p = new DoorPreview(target, fakeClock());
    p.show(d, id);
    expect(p.id).toBe(id);
    expect(calls).toEqual([]);
    p.setState(5);
    expect(calls).toHaveLength(1);
    expect(calls[0]!.id).toBe(id);
    expect(calls[0]!.shown).toMatchObject(questions.drawPart({ design: d, companion: api.EMPTY_COMPANION }, id, 5)!);
    // The wireframe's seam lines are the previewed state's own.
    expect((calls[0]!.shown as StateDrawing).wire?.()).toEqual(questions.wireEdges({ design: d, companion: api.EMPTY_COMPANION }, id, 5));
    // No collision box with it: the door marks draw the one box, with or without a preview.
    expect(calls[0]!.more).toBe(0);
    expect(p.state).toBe(5);
    expect(p.frame).toBe(5);
    p.clear();
    expect(calls.map((c) => [c.id, c.shown === null])).toEqual([[id, false], [id, true]]);
    expect(p.id).toBeNull();
    expect(p.frame).toBeNull();
    // The design is the same object, untouched.
    expect(api.doorInfo(d, id)!.current).toBe(api.DOOR_STATES.Closed);
  });

  it('the stops are the stored states 0-10 only: a door with 0, 5 and 10 has three', () => {
    const { d, id } = doorWith([0, 5, 10, 12]);
    const p = new DoorPreview(fakeTarget().target, fakeClock());
    p.show(d, id);
    expect(p.stops).toEqual([0, 5, 10]);
    expect(p.state).toBe(0);
    const { target, calls } = fakeTarget();
    const q = new DoorPreview(target, fakeClock());
    q.show(d, id);
    q.setState(3); // not stored: ignored
    q.setState(12); // a stuck or locked state: not a stop
    expect(calls).toEqual([]);
    expect(q.state).toBe(0);
    const builder = builderDoor();
    q.show(builder.d, builder.id);
    expect(q.stops).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
  });

  it("Play steps every stored state at 50 ms, holds Open 1 s, runs back, then shows the slider's state", () => {
    expect(PLAY_STEP_MS).toBe(50);
    expect(PLAY_HOLD_MS).toBe(1000);
    const { d, id } = doorWith([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    const { target, calls } = fakeTarget();
    const clock = fakeClock();
    const p = new DoorPreview(target, clock);
    p.show(d, id);
    p.setState(3);
    calls.length = 0;
    const seen: [number, number | null][] = [];
    p.onState(() => seen.push([clock.now(), p.frame]));
    p.play();
    expect(p.playing).toBe(true);
    clock.advance(3000);
    expect(p.playing).toBe(false);
    expect(clock.running).toBe(0);
    const at = (t: number): number | null => seen.filter(([s]) => s <= t).at(-1)![1];
    for (let k = 0; k <= 10; k++) expect(at(50 * k), `t ${50 * k}`).toBe(k);
    expect(at(1500)).toBe(10);
    for (let k = 9; k >= 0; k--) expect(at(1550 + 50 * (9 - k)), `t ${1550 + 50 * (9 - k)}`).toBe(k);
    // Then the slider's state, which Play left as it was.
    expect(at(3000)).toBe(3);
    expect(p.state).toBe(3);
    // Each state drawn once each way, the hold drawing nothing new, then the slider's.
    expect(calls.map((c) => stateOf(c.shown))).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 3]);
  });

  it('a door stored at a stuck or locked state starts the slider there, the thumb at its Closed or Open', () => {
    const { d: d0, id } = doorWith([0, 5, 10, 12]);
    const d = api.applyEdit(d0, api.setPartState(id, 12)).design;
    const { target, calls } = fakeTarget();
    const clock = fakeClock();
    const p = new DoorPreview(target, clock);
    p.show(d, id);
    expect(p.state).toBe(12);
    expect(p.storedState).toBe(12);
    // StuckOpen moves as Open does (DaSc::AnimateRenderStates).
    expect(motionStateOf(12)).toBe(api.DOOR_STATES.Open);
    expect(motionStateOf(11)).toBe(api.DOOR_STATES.Closed);
    expect(motionStateOf(5)).toBe(5);
    expect(calls).toEqual([]);
    // Play ends with the door as stored again: the slider was never moved off it.
    p.play();
    clock.advance(5000);
    expect(calls.at(-1)).toEqual({ id, shown: null, more: 0 });
    expect(p.state).toBe(12);
    p.setState(5);
    expect(p.state).toBe(5);
  });

  it("the slider's thumb: a stop's own place; a stuck or locked state at the stored stop nearest the Closed or Open it moves as, else the start", () => {
    expect(thumbOf([0, 5, 10], 5)).toBe(1);
    expect(thumbOf([0, 5, 10], 12)).toBe(2);
    expect(thumbOf([0, 5, 10], 11)).toBe(0);
    // Open not stored: Stuck Open sits at the nearest stored stop, 5.
    expect(thumbOf([0, 5], 12)).toBe(1);
    // Closed not stored: Locked Closed sits at the nearest, 4 (of 4 and 9).
    expect(thumbOf([4, 9], 13)).toBe(0);
    expect(thumbOf([3, 7], 11)).toBe(0);
    expect(thumbOf([], 12)).toBe(0);
    expect(thumbOf([0, 10], null)).toBe(0);
  });

  it('a stored empty state draws nothing, as the game does', () => {
    const { d, id } = doorWith([0, 5, 10], [10]);
    const { target, calls } = fakeTarget();
    const p = new DoorPreview(target, fakeClock());
    p.show(d, id);
    expect(p.isEmpty(10)).toBe(true);
    expect(p.isEmpty(5)).toBe(false);
    p.setState(10);
    expect(calls).toHaveLength(1);
    expect(calls[0]!.shown!.position.length).toBe(0);
    expect(p.frame).toBe(10);
  });

  it('stop ends Play at once; show of another door stops the first', () => {
    const { d, id } = doorWith([0, 5, 10]);
    const { target, calls } = fakeTarget();
    const clock = fakeClock();
    const p = new DoorPreview(target, clock);
    p.show(d, id);
    p.play();
    clock.advance(PLAY_STEP_MS);
    expect(p.frame).toBe(5);
    p.stop();
    expect(p.playing).toBe(false);
    expect(clock.running).toBe(0);
    // The slider was at the stored state, Closed: the door shows as stored again.
    expect(calls.at(-1)).toEqual({ id, shown: null, more: 0 });
    expect(p.state).toBe(0);
    clock.advance(5000);
    expect(calls).toHaveLength(3);

    const other = doorWith([0, 10]);
    p.play();
    clock.advance(PLAY_STEP_MS);
    p.show(other.d, other.id);
    expect(p.playing).toBe(false);
    expect(clock.running).toBe(0);
    expect(calls.at(-1)).toEqual({ id, shown: null, more: 0 });
    expect(p.id).toBe(other.id);
    const n = calls.length;
    clock.advance(5000);
    expect(calls).toHaveLength(n);
  });

  it('landing gear shows with its stored stops and kind gear; Play steps them at 50 ms', () => {
    const { d, id } = gearWith([0, 5, 10], 0);
    const { target, calls } = fakeTarget();
    const clock = fakeClock();
    const p = new DoorPreview(target, clock);
    p.show(d, id);
    expect(p.id).toBe(id);
    expect(p.kind).toBe('gear');
    expect(p.stops).toEqual([0, 5, 10]);
    p.play();
    clock.advance(PLAY_STEP_MS);
    expect(stateOf(calls.at(-1)!.shown)).toBe(5);
    const door = builderDoor();
    p.show(door.d, door.id);
    expect(p.kind).toBe('door');
  });

  it("gear's stuck states move as the game moves them: Stuck Extended as Extended, Stuck Retracted as Retracted", () => {
    expect(motionStateOf(11, 'gear')).toBe(api.GEAR_STATES.Extended);
    expect(motionStateOf(12, 'gear')).toBe(api.GEAR_STATES.Retracted);
    // Doors unchanged.
    expect(motionStateOf(12)).toBe(api.DOOR_STATES.Open);
    expect(motionStateOf(13)).toBe(api.DOOR_STATES.Closed);
    expect(thumbOf([0, 10], 12, 'gear')).toBe(1);
    const { d, id } = gearWith([0, 10, 12], 12);
    const p = new DoorPreview(fakeTarget().target, fakeClock());
    p.show(d, id);
    expect(p.stops).toEqual([0, 10]);
    expect(p.state).toBe(12);
    expect(thumbOf(p.stops, p.state, p.kind ?? 'door')).toBe(1);
  });

  it('a part neither door nor gear shows nothing and kind is null', () => {
    const d = api.applyEdits(api.newDesign('spacecraft', 'R'), [api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' })]).design;
    const room = d.parts.find((p) => api.partTypeName(p.type) === 'Room')!.id;
    const p = new DoorPreview(fakeTarget().target, fakeClock());
    p.show(d, room);
    expect(p.id).toBeNull();
    expect(p.kind).toBeNull();
  });
});

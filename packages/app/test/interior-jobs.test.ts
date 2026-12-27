// SPDX-License-Identifier: MIT
// The Interior tab's one list of places (interior/jobs.ts), its list of rooms, and what its commands act on. Written with the code.
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { INTERIOR_ENTRIES } from '../src/shared/interior-menu';
import type { RoomListRow } from '../src/shared/interior-protocol';
import { TEXT } from '../src/shared/text';
import { roomsInList, stillThere } from '../src/renderer/interior/aim';
import { interiorFigures } from '../src/renderer/interior/interior-workspace';
import { PANELS, SHELF } from '../src/renderer/interior/jobs';
import { BUTTONS } from '../src/renderer/interior/shelf-kinds';
import type { InteriorDeps } from '../src/renderer/interior/deps';

const room = (id: string, floorFt: number | null, own: readonly number[] = []): RoomListRow => ({ id, key: id, name: id, kind: 'room', floorFt, parts: own, own, contents: own, worst: null, apart: null }) as unknown as RoomListRow;
const rooms = [room('Bridge', 12), room('Mess', 0.1), room('Hold', 0), room('Pod', null)];

/** What a shelf's kind does to the state: the tool it opens, and with what. */
function shelfDeps() {
  const state = { tool: null as string | null, toolWith: {} as object, openTool: (t: string | null, w: object = {}) => void Object.assign(state, { tool: t, toolWith: w }) };
  const view = { edit: { on: false, toggle: () => undefined } };
  return { state, d: { state, ctx: { view } } as unknown as InteriorDeps };
}

describe('where Interior has its controls', () => {
  it('each tool of making and joining rooms and of the crew is reached on the shelf of its own job', () => {
    const { state, d } = shelfDeps();
    // The platform's three kinds are one tool told how, and each has its action.
    const platform = { box: 'platformBox', corners: 'platformCorners', floor: 'wholeFloor' } as const;
    const action = (): string => `interior.${state.tool === 'platform' ? platform[(state.toolWith as { platform: keyof typeof platform }).platform] : state.tool}`;
    const opened = new Set(BUTTONS.layout.flatMap((b) => b.kinds(d).map((k) => (k.run(d), action()))));
    for (const { action, job, place } of INTERIOR_ENTRIES) {
      if (place !== 'shape' && place !== 'joint' && place !== 'crew') continue;
      // Snap stands in the row over the view.
      if (action === 'interior.snap') continue;
      const has = opened.has(action) || SHELF[job].some((x) => x.action === action);
      expect(has, action).toBe(true);
    }
  });
  it('every action has a job and a place in a menu, and a name there', () => {
    for (const { action, job, place } of INTERIOR_ENTRIES) expect([TEXT.actions[action], TEXT.frame.job[job], place].every(Boolean), action).toBe(true);
  });
  it('Layout has seven buttons, each with its kinds, and each kind knows when it is on', () => {
    const { state, d } = shelfDeps();
    const t = TEXT.interior.shelf;
    expect(BUTTONS.layout.map((b) => b.word)).toEqual([t.buttons.room, t.buttons.hallway, t.buttons.platform, t.buttons.opening, t.buttons.window, t.buttons.between, t.buttons.wayIn]);
    const kinds = (id: string): string[] => BUTTONS.layout.find((b) => b.id === id)!.kinds(d).map((k) => k.word);
    expect(kinds('room')).toEqual(Object.values(t.kinds.room));
    expect(kinds('platform')).toEqual(Object.values(t.kinds.platform));
    expect(kinds('window')).toEqual([t.kinds.window.wall, t.kinds.window.canopy]);
    expect(kinds('between')).toEqual([t.kinds.between.stairs, t.kinds.between.ramp, t.kinds.between.ladder, t.kinds.between.lift]);
    expect(kinds('wayIn')).toEqual([t.kinds.wayIn.ramp, t.kinds.wayIn.stairs, t.kinds.wayIn.ladder, t.kinds.wayIn.hatch, t.kinds.wayIn.open, t.kinds.wayIn.mark]);
    for (const b of BUTTONS.layout) {
      for (const k of b.kinds(d)) {
        k.run(d);
        expect(b.kinds(d).filter((x) => x.on?.(d)).map((x) => x.id), `${b.id} ${k.id}`).toEqual([k.id]);
        // Of all the buttons it is on at one alone: a gap between rooms and an opening to space are one tool.
        expect(BUTTONS.layout.filter((x) => x.kinds(d).some((y) => y.on?.(d))).map((x) => x.id), `${b.id} ${k.id}`).toEqual([b.id]);
        state.openTool(null);
      }
    }
  });
  it('the plain door is the last of the doors', () => {
    const { d } = shelfDeps();
    const doors = BUTTONS.layout.find((b) => b.id === 'opening')!.kinds(d).filter((k) => k.id.startsWith('door '));
    expect(doors.at(-1)!.word).toBe(TEXT.interior.shelf.doors.plain);
  });
  it('furniture stands before props, and no panel is listed twice', () => {
    const furnish = BUTTONS.furnish.map((b) => b.id);
    expect(furnish.indexOf('furniture')).toBeLessThan(furnish.indexOf('prop'));
    expect(new Set(PANELS.map((p) => p.id)).size).toBe(PANELS.length);
  });
  it('every panel under the card has its name, and a job where it shows', () => {
    for (const p of PANELS) expect([p.jobs.length > 0, !!TEXT.interior.groups[p.id]], p.id).toEqual([true, true]);
  });
});

describe('the interior in figures, while nothing is picked', () => {
  it('counts rooms always, and the rest where there is any', () => {
    expect(interiorFigures({ rooms } as never)).toEqual([['rooms', 4]]);
    expect(interiorFigures({ rooms: [{ ...room('Hall', 0), kind: 'corridor' }, { ...room('Hold', 0), worst: 'warning' }] } as never)).toEqual([['rooms', 1], ['corridors', 1], ['problems', 1]]);
    expect(interiorFigures({ rooms: [] } as never)).toEqual([['rooms', 0]]);
  });
});

describe('what a command acts on', () => {
  it('takes the room a picked wall is of', () => {
    expect(roomsInList([room('Bridge', null, [4, 5]), room('Mess', null, [6])], [5])).toEqual(['Bridge']);
  });
  it('lets go of a kept room that is no longer in the record', () => {
    const record = { rooms: { a: {} } } as unknown as api.RoomsEntry;
    expect(stillThere({} as api.Design, record, ['a', 'b'])).toEqual(['a']);
  });
});

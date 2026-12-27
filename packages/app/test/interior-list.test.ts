// SPDX-License-Identifier: MIT
// The list of rooms (renderer/interior/column/rooms-list.ts): its order, search and groups, platforms under their room, the ways in under it, and that it stays quick.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { InteriorProblem, RoomListRow } from '../src/shared/interior-protocol';
import { TEXT } from '../src/shared/text';
import { groupsRound, listed, roomLines, RoomsList, wayWords, worstOf } from '../src/renderer/interior/column/rooms-list';
import { stripItems } from '../src/renderer/interior/problem-strip';
import { standInRoom } from '../src/renderer/interior/stand-in';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { columnsOf, hullBox, roomAt, settle, under } from './helpers/column-ship';

vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => ({ resizeWalked: 'leave' }), settingsSoFar: () => null, hallwayEnds: () => ({}) }));
vi.mock('../src/renderer/interior/stand-in', () => ({ standInRoom: vi.fn() }));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => {
  dom = installFakeDom();
  vi.stubGlobal('Element', FakeEl);
  vi.stubGlobal('ResizeObserver', class { observe(): void {} disconnect(): void {} });
});
afterEach(() => {
  vi.unstubAllGlobals();
  dom.restore();
});

const row = (id: string, floorFt: number | null = 0, worst: RoomListRow['worst'] = null): RoomListRow => ({ id, key: id, name: id, kind: 'room', floorFt, parts: [], own: [], contents: [], worst, apart: null, plan: null, platform: false, within: null }) as unknown as RoomListRow;
const platform = (id: string, within: string, floorFt: number | null = 0): RoomListRow => ({ ...row(id, floorFt), platform: true, within });
const rooms = [row('Bridge', 12), row('Mess', 0.1), row('Hold', 0), row('Pod', null)];
const none = new Set<string>();
const words = (lines: ReturnType<typeof roomLines>): string[] => lines.map((l) => `${'  '.repeat('depth' in l ? l.depth : 0)}${l.kind === 'group' ? `[${l.name}]` : l.id}`);

describe('the order of the rooms', () => {
  it('has the highest floor first, on each the rooms by name, and those on none last', () => {
    expect(listed(rooms, '').map((r) => r.id)).toEqual(['Bridge', 'Hold', 'Mess', 'Pod']);
    expect(listed(rooms, 'mess').map((r) => r.id)).toEqual(['Mess']);
  });
  it('by cost has the largest first, and no groups', () => {
    const bytes = new Map([['Mess', 9], ['Pod', 5]]);
    expect(listed(rooms, '', bytes).map((r) => r.id)).toEqual(['Mess', 'Pod', 'Bridge', 'Hold']);
    expect(words(roomLines(rooms, { 'group-1': { name: 'Aft', parts: [], rooms: ['Mess'] } }, '', none, bytes))).toEqual(['Mess', 'Pod', 'Bridge', 'Hold']);
  });
});

describe('groups of rooms', () => {
  const groups = { 'group-1': { name: 'Quarters', parts: [], rooms: ['Mess'] }, 'group-2': { name: 'Aft', parts: [], rooms: ['Hold'], within: 'group-1' }, 'group-3': { name: 'Only parts', parts: [4] } };
  it('stand first, closed as one row and open with what is in them', () => {
    expect(words(roomLines(rooms, groups, '', none))).toEqual(['[Quarters]', 'Bridge', 'Pod']);
    expect(words(roomLines(rooms, groups, '', new Set(['group-1'])))).toEqual(['[Quarters]', '  [Aft]', '  Mess', 'Bridge', 'Pod']);
    expect(roomLines(rooms, groups, '', none)[0]).toMatchObject({ rooms: [{ id: 'Mess' }, { id: 'Hold' }] });
  });
  it('open for a search that finds something in them, and one whose name is found keeps all of it', () => {
    expect(words(roomLines(rooms, groups, 'hold', none))).toEqual(['[Quarters]', '  [Aft]', '    Hold']);
    expect(words(roomLines(rooms, groups, 'quart', none))).toEqual(['[Quarters]', '  [Aft]', '    Hold', '  Mess']);
    expect(roomLines(rooms, groups, 'no such room', none)).toEqual([]);
  });
  it('closed has the mark of the worst in it', () => {
    expect(worstOf([row('a', 0, 'note'), row('b', 0, 'error'), row('c', 0, 'warning')])).toBe('error');
    expect(worstOf([row('a')])).toBeNull();
  });
  it('round a room are told from the inside out, and a circle of them ends', () => {
    expect(groupsRound(groups, 'Hold')).toEqual(['group-2', 'group-1']);
    expect(groupsRound({ a: { name: 'a', parts: [], rooms: ['x'], within: 'b' }, b: { name: 'b', parts: [], within: 'a' } }, 'x')).toEqual(['a', 'b']);
    expect(roomLines([row('x')], { a: { name: 'a', parts: [], rooms: ['x'], within: 'b' }, b: { name: 'b', parts: [], within: 'a' } }, '', none).length).toBeLessThan(2);
  });
});

describe('platforms', () => {
  const all = [...rooms, platform('Upper', 'Hold', 6), platform('Lower', 'Hold', 2), platform('Deck', 'Pod')];
  it('stand under their room, the highest first, whatever floor they are on', () => {
    expect(words(roomLines(all, {}, '', none))).toEqual(['Bridge', 'Hold', '  Upper', '  Lower', 'Mess', 'Pod', '  Deck']);
  });
  it('stay with a room that a search finds, and one that it finds alone stands for itself', () => {
    expect(words(roomLines(all, {}, 'hold', none))).toEqual(['Hold', '  Upper', '  Lower']);
    expect(words(roomLines(all, {}, 'lower', none))).toEqual(['Lower']);
  });
  it('go with their room into its group, and count there only when they were put in it', () => {
    const lines = (rooms: readonly string[], open = none) => roomLines(all, { 'group-1': { name: 'Aft', parts: [], rooms: [...rooms] } }, '', open);
    expect(words(lines(['Hold'], new Set(['group-1'])))).toEqual(['[Aft]', '  Hold', '    Upper', '    Lower', 'Bridge', 'Mess', 'Pod', '  Deck']);
    expect(lines(['Hold'])[0]).toMatchObject({ rooms: [{ id: 'Hold' }] });
    expect(lines(['Hold', 'Upper'])[0]).toMatchObject({ rooms: [{ id: 'Hold' }, { id: 'Upper' }] });
    // Without its room it stands in the group by itself.
    expect(words(lines(['Deck'], new Set(['group-1'])))).toEqual(['[Aft]', '  Deck', 'Bridge', 'Hold', '  Upper', '  Lower', 'Mess', 'Pod']);
  });
  it('are never left out, whatever a file says they stand in', () => {
    expect(words(roomLines([platform('A', 'B'), platform('B', 'A'), platform('C', 'gone')], {}, '', none))).toEqual(['A', 'B', 'C']);
  });
});

it('a way in is called after the room it leads into, and one that is only marked says so', () => {
  const t = TEXT.interior;
  expect(wayWords({ names: ['Bridge', null], planned: false })).toBe(t.entrance.into('Bridge'));
  expect(wayWords({ names: [null], planned: true })).toBe(`${t.entrance.noRoom} · ${t.roomsList.marked}`);
});

async function list() {
  const c = await columnsOf([hullBox(), roomAt('Bridge', [4, 4, 2.7], [0, 8, 0.5]), roomAt('Corridor', [2, 6, 2.7], [0, 3, 0.5]), roomAt('Loft', [2, 2, 2.7], [0, 3, 3.5])]);
  const l = c.put(new RoomsList(c.d));
  await settle();
  const at = (name: string): FakeEl => under(l.element).find((e) => e.dataset.room === c.room(name))!;
  const tall = l.element.querySelector('.tall') as unknown as FakeEl;
  return { ...c, l, at, tall };
}

describe('the list', () => {
  it('has the area of each room, and says that there is no way in yet', async () => {
    const { l, at } = await list();
    expect(at('Bridge').querySelector('.area')!.textContent).toBe('16 m²');
    expect(under(l.element).some((e) => e.textContent === TEXT.interior.roomsList.noWayIn)).toBe(true);
  });
  it('turns a room white when its row is pointed at, and picks it at a click', async () => {
    const { at, tall, room, held, state } = await list();
    tall.fire('pointerover', { target: at('Bridge') });
    expect([held.overRoom, state.rooms]).toEqual([room('Bridge'), []]);
    expect(at('Bridge').classList.contains('hot')).toBe(true);
    tall.fire('pointerleave');
    expect([held.overRoom, at('Bridge').classList.contains('hot')]).toEqual([null, false]);
    tall.fire('click', { target: at('Bridge') });
    expect(state.rooms).toEqual([room('Bridge')]);
    tall.fire('click', { target: at('Loft'), shiftKey: true });
    expect(state.rooms).toEqual([room('Bridge'), room('Loft')]);
  });
  it('names a room in its row, by a double click and by rename()', async () => {
    const { l, at, tall, host, room, state } = await list();
    const id = room('Bridge');
    tall.fire('dblclick', { target: at('Bridge') });
    const input = at('Bridge').querySelector('input')!;
    expect(input.value).toBe('Bridge');
    input.value = 'Helm';
    input.fire('input');
    input.fire('change');
    await settle();
    expect(host.companion.rooms!.rooms[id]!.name).toBe('Helm');
    input.fire('blur');
    state.pickRooms([room('Loft')]);
    l.rename();
    expect(at('Loft').querySelector('input')!.value).toBe('Loft');
  });
  it('leaves Enter to what moves in the view, though its row was clicked before', async () => {
    const { l, at, tall, d } = await list();
    let runs = true;
    Object.assign(d.ctx.view, { busy: () => runs });
    tall.fire('click', { target: at('Bridge') });
    const scroll = under(l.element).find((e) => e.getAttribute('role') === 'tree')!;
    const enter = (): boolean => {
      let taken = false;
      scroll.fire('keydown', { target: scroll, key: 'Enter', stopPropagation: () => (taken = true) });
      return taken;
    };
    expect(enter()).toBe(false);
    expect(at('Bridge').querySelector('input')).toBeNull();
    runs = false;
    expect(enter()).toBe(true);
    expect(at('Bridge').querySelector('input')).not.toBeNull();
  });
  it('opens and names a group, and picks all of its rooms', async () => {
    const { l, tall, host, room, state } = await list();
    await host.edit('group', [api.groupRooms([room('Bridge'), room('Corridor')], 'Front')]);
    await settle();
    const group = (): FakeEl => under(l.element).find((e) => e.dataset.kind === 'group')!;
    tall.fire('click', { target: group() });
    expect([...state.rooms].sort()).toEqual([room('Bridge'), room('Corridor')].sort());
    // The pick opened it: its rooms have rows.
    expect(under(l.element).filter((e) => e.dataset.room !== undefined)).toHaveLength(3);
    group().querySelector('.chevron')!.fire('click');
    expect(under(l.element).filter((e) => e.dataset.room !== undefined)).toHaveLength(1);
    tall.fire('dblclick', { target: group() });
    const input = group().querySelector('input')!;
    input.value = 'Forward';
    input.fire('input');
    input.fire('change');
    await settle();
    expect(Object.values(host.companion.groups ?? {}).map((g) => g.name)).toEqual(['Forward']);
  });
  it("has a person at a row's end who stands in the room, and picks nothing", async () => {
    const { d, at, room, state } = await list();
    const person = at('Bridge').querySelector('.stand')!;
    expect(person.title).toBe(TEXT.interior.stand.standIn('Bridge'));
    person.fire('click');
    expect(standInRoom).toHaveBeenCalledWith(d, room('Bridge'));
    expect(state.rooms).toEqual([]);
  });
  it('draws 500 rooms in under 50 ms, and filters them in under 16', async () => {
    const { l, state } = await list();
    const many = Array.from({ length: 500 }, (_, i) => row(`Cabin ${i}`, (i % 9) * 10));
    Object.assign(state as unknown as { viewNow: object }, { viewNow: { ...state.view!, rooms: many } });
    const took = (work: () => void): number => {
      const from = performance.now();
      work();
      return performance.now() - from;
    };
    expect(took(() => l.update(new Set(['view'])))).toBeLessThan(50);
    expect(under(l.element).filter((e) => e.dataset.room !== undefined).length).toBeLessThan(60);
    const search = l.element.querySelector('input') as unknown as FakeEl;
    search.value = '49';
    expect(took(() => search.fire('input'))).toBeLessThan(16);
    expect(under(l.element).filter((e) => e.dataset.room !== undefined).map((e) => e.dataset.room)).toEqual(expect.arrayContaining(['Cabin 49', 'Cabin 149', 'Cabin 490']));
  });
});

it('the line under the view has the worst thing wrong with what is picked first, a room, a thing or a joint, else with the ship', () => {
  const problem = (id: string, severity: api.Problem['severity'], more: object = {}): InteriorProblem => ({ problem: { id, severity, parts: [], title: id, detail: '', fix: '' }, rooms: [], at: null, words: id, link: null, mend: [], ...more }) as unknown as InteriorProblem;
  const all = [problem('ship', 'error'), problem('room', 'warning', { rooms: ['Bridge'] }), problem('joint', 'warning', { link: 'link-1' }), { ...problem('thing', 'note'), problem: { id: 'thing', severity: 'note', parts: [7], title: '', detail: '', fix: '' } } as unknown as InteriorProblem];
  const first = (...a: Parameters<typeof stripItems>): string => a[0].length ? (stripItems(...a)[0] as { p: InteriorProblem }).p.problem.id : '';
  expect(first(all, [], [])).toBe('ship');
  expect(first(all, [], ['Bridge'])).toBe('room');
  expect(first(all, [], [], { parts: [7], link: null })).toBe('thing');
  expect(first(all, [], [], { parts: [], link: 'link-1' })).toBe('joint');
});

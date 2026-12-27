// SPDX-License-Identifier: MIT
// The card of the picked rooms (renderer/interior/column): what could be done in the panels it took the place of, each by the edit it sends; its lines; several rooms at once.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import type { LinkView } from '../src/shared/interior-protocol';
import { TEXT } from '../src/shared/text';
import { Card } from '../src/renderer/interior/column/card';
import { costMark, costOfAll } from '../src/renderer/interior/column/card-cost';
import { chosen, choiceOf, lieWords, shipDown, takesDown, upright } from '../src/renderer/interior/column/card-down';
import { forModel } from '../src/renderer/interior/column/down-rows';
import { layTurn, lieOf, tiltOf } from '../src/renderer/interior/column/room-lies';
import { JointCard, joinedWords } from '../src/renderer/interior/column/card-joined';
import { lightWords } from '../src/renderer/interior/column/card-light';
import { CARD_ROWS, type CardRowId } from '../src/renderer/interior/column/card-row';
import { CORE_ENGINEER_TUNES, STORAGE, usesWords } from '../src/renderer/interior/column/card-uses';
import { fittedToHull, insetOf, peopleIn, whatWords } from '../src/renderer/interior/column/card-what';
import { whoWords } from '../src/renderer/interior/column/card-who';
import { changedIn, linesOf } from '../src/renderer/interior/column/card-yours';
import { isModel, walkedAs } from '../src/renderer/interior/column/walked-fit';
import { sizeEdits, sizeLocks } from '../src/renderer/interior/column/room-size';
import { waysInto } from '../src/renderer/interior/column/ways-into';
import { outerOf } from '../src/renderer/interior/column/joint-row';
import { cardRowOpen, openCardRow, turnCardRow } from '../src/renderer/interior/column/open-rows';
import { FLAT } from '../src/renderer/interior/room-areas';
import { staysWithHull } from '../src/renderer/interior/room-edits';
import { standInRoom } from '../src/renderer/interior/stand-in';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { columnsOf, hullBox, roomAt, saying, settle, under } from './helpers/column-ship';

/** As the row puts a name inside its line. */
const low = (x: string): string => x.charAt(0).toLowerCase() + x.slice(1);

vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => ({ resizeWalked: 'leave' }), settingsSoFar: () => null, changeSettings: async () => true, hallwayEnds: () => ({}) }));
vi.mock('../src/renderer/interior/stand-in', () => ({ standInRoom: vi.fn() }));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => {
  dom = installFakeDom();
  vi.stubGlobal('Element', FakeEl);
  vi.stubGlobal('HTMLElement', FakeEl);
});
afterEach(() => {
  vi.unstubAllGlobals();
  dom.restore();
});

const c = TEXT.interior.card;
const t = TEXT.interior.room;
const SHIP = [hullBox(), roomAt('Bridge', [4, 4, 2.7], [0, 8, 0.5]), roomAt('Mess', [2, 6, 2.7], [0, 3, 0.5])];

async function card(...pick: string[]) {
  const x = await columnsOf(SHIP);
  const edits: (readonly api.Edit[])[] = [];
  const edit = x.host.edit.bind(x.host);
  vi.spyOn(x.host, 'edit').mockImplementation((label, list, ...rest) => {
    edits.push(typeof list === 'function' ? [] : [...list]);
    return edit(label, list, ...rest);
  });
  const p = x.put(new Card(x.d));
  const picked = async (...names: string[]): Promise<void> => {
    x.state.pickRooms(names.map(x.room));
    await settle();
    await settle();
  };
  await picked(...(pick.length ? pick : ['Bridge']));
  const row = (id: CardRowId): FakeEl => under(p.element).find((e) => e.dataset.row === id)!;
  const open = async (id: CardRowId): Promise<FakeEl> => {
    openCardRow(id);
    await settle();
    return row(id);
  };
  const says = (id: CardRowId): string | null => (row(id).hidden ? null : row(id).querySelector('.says')!.textContent);
  /** Presses what has this word in a row, and lets the step be made. */
  const press = async (id: CardRowId, word: string): Promise<void> => {
    saying(await open(id), word).find((e) => e.tagName.toLowerCase() === 'button')!.fire('click');
    await settle();
    await settle();
  };
  const tick = async (id: CardRowId, word: string, on: boolean): Promise<void> => {
    const label = under(await open(id)).find((e) => e.classList.contains('icheck') && e.text() === word)!;
    const box = label.querySelector('input')!;
    box.checked = on;
    box.fire('change');
    await settle();
    await settle();
  };
  const type = async (input: FakeEl, text: string): Promise<void> => {
    input.value = text;
    input.fire('input');
    input.fire('change');
    await settle();
    await settle();
  };
  const field = (word: string): FakeEl => under(p.element).find((e) => e.attrs['aria-label'] === word && e.tagName.toLowerCase() !== 'div')!;
  const record = (name: string): api.RoomRecord => Object.values(x.host.companion.rooms!.rooms).find((r) => r.name === name)!;
  const ops = (): string[] => edits.flat().map((e) => e.op);
  return { ...x, p, picked, row, open, says, press, tick, type, field, record, ops, edits };
}

describe('the lines of the closed rows', () => {
  it('say what a room is', () => {
    const all = ['floor', 'walls', 'ceiling'] as const;
    expect(whatWords({ hallway: false, plain: all, model: false, people: 'same' })).toBe(c.kind.room);
    expect(whatWords({ hallway: true, plain: all, model: false, people: 'own' })).toBe(`${c.kind.hallway}, ${c.people.said(c.people.own.toLowerCase())}`);
    expect(whatWords({ hallway: false, plain: ['floor'], model: false, people: 'same' })).toBe(`${c.kind.room}, ${c.sees.floor.toLowerCase()}`);
    expect(whatWords({ hallway: false, plain: [], model: false, people: 'same' })).toBe(`${c.kind.room}, ${c.sees.said(low(c.sees.nothing))}`);
    expect(whatWords({ hallway: 'mixed', plain: [], model: true, people: 'nowhere' })).toBe(`${c.differs}, ${low(c.sees.model)}, ${c.people.said(low(c.people.nowhere))}`);
  });
  it('say how it is lit, for one room and for several', () => {
    const area = (light: api.LightArea['light'], sunlit = false): api.LightArea => ({ group: light, light, sunlit, pieces: null });
    expect(lightWords([[area('Bright')]])).toBe(c.light.bright);
    expect(lightWords([[area('Dim', true)]])).toBe(`${c.light.dim}, ${c.light.sunlit.toLowerCase()}`);
    expect(lightWords([[area('Dim'), area('Dim')]])).toBe(`${c.light.dim}, ${c.areas(2)}`);
    expect(lightWords([[area('Dim')], [area('Dark')]])).toBe(c.differs);
  });
  it('say who it is for, and what is wrong with what is there first', () => {
    expect([whoWords(true, false), whoWords(false, true), whoWords('mixed', false)]).toEqual([c.who.everyone, `${c.who.players}, ${c.who.crawl.toLowerCase()}`, c.differs]);
    const k = TEXT.interior.uses.kinds;
    expect(usesWords([], null)).toBe(c.uses.nothing);
    expect(usesWords([{ kind: 'berth', troubles: [], count: 4 }, { kind: 'station', troubles: ['x'], count: 1 }], 'Pantry')).toBe(`${c.uses.wrong(1)}. ${c.uses.many(k.berth, 4)}, ${k.station}, Pantry`);
    // That the engineer needs no module is no trouble.
    expect(usesWords([{ kind: 'station', troubles: [CORE_ENGINEER_TUNES], count: 1 }], null)).toBe(k.station);
  });

  const link = (kind: LinkView['kind'], to: string | null, more: Partial<LinkView> = {}): LinkView => ({ key: `${kind}${to}`, kind, rooms: ['a', to], names: ['Cabin', to], gap: null, planned: false, ...more }) as unknown as LinkView;
  it('say where the doors lead, a kind at a time', () => {
    const l = TEXT.interior.links;
    expect(waysInto('a', [])).toBe(`${t.noDoor}.`);
    expect(waysInto('a', [link('door', 'Bridge')])).toBe(`${t.doors('Bridge', 1)}.`);
    expect(waysInto('a', [link('door', 'Bridge'), link('opening', 'Corridor'), link('entrance', null), link('window', 'Mess')])).toBe(`${t.doors(TEXT.interior.listed(['Bridge', 'Corridor'], t.outside), 3)}.`);
    expect(waysInto('a', [link('stairs', 'Hold')])).toBe(`${l.to(l.kinds.stairs, 'Hold')}.`);
    expect(waysInto('a', [link('door', 'Bridge', { gap: {} as never }), link('entrance', null, { planned: true })])).toBe(`${t.noDoor}.`);
  });
  it('say what came apart first, and nothing for a room joined to nothing', () => {
    expect(joinedWords('a', [], 0)).toBeNull();
    expect(joinedWords('a', [link('door', 'Bridge', { gap: {} as never }), link('stairs', 'Hold')], 0)).toMatch(new RegExp(`^${c.joined.apart(1)}\\.`));
    expect(joinedWords('a', [], 2)).toBe(`${c.joined.linked(2)}.`);
    expect(joinedWords('a', [link('window', null)], 0)).toBe(c.joined.more(1));
  });
});

describe('what down is', () => {
  const upside: api.Mat4 = [1, 0, 0, 0, 0, -1, 0, 0, 0, 0, -1, 0, 0, 0, 0, 1];
  const box = { min: [0, 0, 0], max: [4, 10, 3] } as const;
  it("is the ship's in an upright room, and the ship's and its own are two in one that is turned", () => {
    const id = api.identity();
    expect([upright(id), upright(upside)]).toEqual([true, false]);
    expect(choiceOf(FLAT, id)).toBe('ship');
    expect(choiceOf(FLAT, upside)).toBe('own');
    expect(shipDown(upside)).toEqual([0, 0, 1]);
    expect(choiceOf(chosen('ship', FLAT, upside, () => box), upside)).toBe('ship');
    expect(choiceOf({ mode: 'on', down: { kind: 'flat', dir: [1, 0, 0] } }, id)).toBeNull();
  });
  it('goes from the middle of the room along its longer side, and keeps a middle that was set', () => {
    const away = chosen('out', FLAT, api.identity(), () => box);
    expect(away.down).toEqual({ kind: 'line', at: [2, 5, 1.5], along: [0, 1, 0], to: 'out' });
    const moved: api.GravityArea = { ...away, down: { kind: 'point', at: [1, 1, 1], to: 'out' } };
    expect(chosen('in', moved, api.identity(), () => box).down).toEqual({ kind: 'point', at: [1, 1, 1], to: 'in' });
    // Weightless for a while, it has its middle still.
    expect(chosen('none', moved, api.identity(), () => box)).toMatchObject({ mode: 'none', down: moved.down });
  });
});

describe('where people can be', () => {
  const pieces = { kind: 'pieces', pieces: [] } as const;
  const fit = { kind: 'fit', of: [1], options: api.FIT_DEFAULTS, pieces: [] } as const;
  it('goes with the room, has a shape of its own, or is nowhere', () => {
    expect(peopleIn({ seen: pieces, walked: 'seen' })).toBe('same');
    expect(peopleIn({ seen: pieces, walked: pieces })).toBe('own');
    expect(peopleIn({ seen: pieces, walked: null })).toBe('nowhere');
    expect(peopleIn({ seen: { kind: 'parts', ids: [1] }, walked: fit })).toBe('same');
    expect(peopleIn({ seen: { kind: 'hull', ids: [1], at: [0, 0, 0] }, walked: { kind: 'filled', of: [1], insetFt: 1 } })).toBe('same');
  });
  it('is with the walls in a room shaped by its points, as in a drawn one', () => {
    const body = { kind: 'body', body: { kind: 'body', frame: api.identity(), points: [], lines: [], areas: [], plainLines: false, next: 1, steps: [] } } as const;
    expect(peopleIn({ seen: body, walked: 'seen' })).toBe('same');
    expect(peopleIn({ seen: body, walked: pieces })).toBe('own');
    expect(isModel(body)).toBe(false);
    expect(walkedAs({ seen: body, walked: 'seen' } as unknown as api.RoomRecord)).toBe('walls');
  });
  it('can come after its down in a model, and not in a drawn room only to look into', () => {
    expect(takesDown({ seen: { kind: 'parts', ids: [1] }, walked: null })).toBe(true);
    expect(takesDown({ seen: pieces, walked: null })).toBe(false);
    expect(takesDown({ seen: pieces, walked: 'seen' })).toBe(true);
  });
});

describe('how a room lies', () => {
  const at: api.Vec3 = [3, 4, 5];
  const stood: api.Mat4 = [1, 0, 0, 3, 0, 1, 0, 4, 0, 0, 1, 5, 0, 0, 0, 1];
  it('is laid each way from each other, about the middle of its floor', () => {
    let m = stood;
    for (const lie of ['side', 'upside', 'side', 'upright', 'upside', 'upright'] as const) {
      m = api.multiply(layTurn(m, at, lie), m) as api.Mat4;
      expect(lieOf(m), lie).toBe(lie);
      [m[3], m[7], m[11]].forEach((x, i) => expect(x).toBeCloseTo(at[i]!, 9));
    }
  });
  it('is said in the closed row, a slant by its degrees and an upright room not at all', () => {
    const { short } = c.down.lies;
    expect(lieWords(stood)).toBe('');
    expect(lieWords(api.multiply(layTurn(stood, at, 'upside'), stood) as api.Mat4)).toBe(short.upside);
    const [s, k] = [Math.sin(Math.PI / 6), Math.cos(Math.PI / 6)];
    const slant: api.Mat4 = [1, 0, 0, 0, 0, k, -s, 0, 0, s, k, 0, 0, 0, 0, 1];
    expect(tiltOf(slant)).toBeCloseTo(30, 9);
    expect(lieWords(slant)).toBe(short.tilted(30));
  });
});

it('the middle of a model starts as a point in one as wide as it is long and high, and as a line in a long one', () => {
  const away: api.GravityArea = { mode: 'on', down: { kind: 'line', at: [0, 0, 5], along: [0, 1, 0], to: 'in' }, middle: 'nobody', pieces: null };
  const box = (x: number) => (): api.Box => ({ min: [-x, -5, 0], max: [x, 5, 10] });
  expect(forModel(away, false, box(5)).down).toEqual({ kind: 'point', at: [0, 0, 5], to: 'in' });
  expect(forModel(away, false, box(2))).toBe(away);
  // One that was set stays.
  expect(forModel(away, true, box(5))).toBe(away);
});

describe('what is changed by hand, and what it costs', () => {
  const own = (state: string, key = 'p1'): never => ({ job: 'edge', key, state, painted: false, part: 1 }) as never;
  it('leaves out what follows the room, and has a line for each part that was changed', () => {
    const states = [own('follows'), own('edited', 'p1.0'), own('deleted', 'p1.1'), own('not-made-here', 'p1.2'), own('not-made-here', 'p1.3')];
    expect(linesOf('room-1', states).lines).toHaveLength(3);
    expect(linesOf('room-1', [own('follows')]).lines).toEqual([]);
    expect(changedIn(states)).toBe(2);
  });
  it('is plain under 2% of the memory, marked to 10%, and has a note over it', () => {
    expect([0.019, 0.02, 0.1, 0.11].map(costMark)).toEqual(['plain', 'marked', 'marked', 'note']);
    const one = { triangles: 3, bytes: 10, share: 0.01, hidden: { parts: 1, faces: 2 } } as unknown as api.RoomCost;
    expect(costOfAll([one, one])).toMatchObject({ triangles: 6, bytes: 20, parts: 2, faces: 4 });
  });
});

describe('Position', () => {
  const place = (x: Awaited<ReturnType<typeof card>>): string[] => (['x', 'y', 'z'] as const).map((a) => x.field(`${t.place} ${t.axes[a]}`).value);
  it('is the middle of the floor after a typed Size, turned and not', async () => {
    const x = await card();
    await x.open('what');
    expect(place(x)).toEqual(['0', '8', '-3.5']);
    // The side at starboard goes out by 2 m, and the middle with it by 1.
    await x.type(x.field(t.width), '6');
    await vi.waitFor(() => expect(place(x)).toEqual(['1', '8', '-3.5']));

    const turned = await card();
    await turned.open('what');
    await turned.host.edit('turn', [api.moveRooms([turned.room('Bridge')], [0, -1, 0, 8 * M, 1, 0, 0, 8 * M, 0, 0, 1, 0, 0, 0, 0, 1])]);
    await vi.waitFor(() => expect(place(turned)).toEqual(['0', '8', '-3.5']));
    await turned.type(turned.field(t.width), '6');
    await vi.waitFor(() => expect(place(turned)).toEqual(['0', '9', '-3.5']));
  });
  it('a typed one puts the middle there', async () => {
    const x = await card();
    await x.open('what');
    await x.type(x.field(t.width), '6');
    await vi.waitFor(() => expect(place(x)[0]).toBe('1'));
    await x.type(x.field(`${t.place} ${t.axes.x}`), '0');
    await vi.waitFor(() => expect(place(x)).toEqual(['0', '8', '-3.5']));
    const a = await x.host.interior<'room'>({ kind: 'room', room: x.room('Bridge') });
    expect(a.ok && a.found.middle[0]).toBeCloseTo(0, 6);
  });
});

describe('the card of a room of a hull part', () => {
  const h = TEXT.interior.shape;
  const NONE = { floor: 'none', walls: 'none', ceiling: 'none' } as const;
  async function hullCard() {
    const x = await card();
    const part = x.host.design.parts[0]!.id;
    await x.host.edit('hall', [api.removeRoom(x.room('Bridge')), api.removeRoom(x.room('Mess')), api.makeRoom({ inside: part }, { name: 'Hall', surfaces: NONE, gravity: [{ ...FLAT, mode: 'none' }] })]);
    await settle();
    await x.picked('Hall');
    await x.open('what');
    return { ...x, words: () => under(x.p.element).filter((e) => !e.hidden).map((e) => e.textContent).join(' ') };
  }
  it('says what one sees from inside and how far from the hull people stop, and offers no place, no size and no hull overlap', async () => {
    const x = await hullCard();
    const a = await x.host.interior<'hullSpace'>({ kind: 'hullSpace', room: x.room('Hall') });
    const far = `${((a.ok ? a.found!.farthestFt : NaN) / M).toFixed(2)} m`;
    await vi.waitFor(() => expect(x.words()).toContain(`${h.seeThrough} ${h.stopsAt(far)}`));
    for (const f of [t.width, `${t.place} ${t.axes.x}`]) expect(x.field(f).disabled, f).toBe(true);
    expect(x.words()).not.toContain(c.hull.title);
    expect(x.says('down')).toBe(c.down.none);
  });
  it('Inner Walls are off, and a tick puts them there, one step', async () => {
    const x = await hullCard();
    await x.tick('what', h.line, true);
    expect(x.edits.at(-1)).toMatchObject([{ op: 'setRoom', args: [x.room('Hall'), { innerWalls: true }] }]);
    await vi.waitFor(() => expect(x.record('Hall').seen.kind).toBe('parts'));
    expect(x.words()).not.toContain(h.seeThrough);
    // Nor is it offered to lay it another way, which the core would refuse.
    const lay = saying(await x.open('down'), c.down.lies.side).filter((e) => e.tagName.toLowerCase() === 'button');
    expect(lay.every((e) => { let at: FakeEl | null = e; while (at && !at.hidden) at = at.parent; return at !== null; })).toBe(true);
    // Open rows are kept while the window is: the tests after this one find it closed, as a first card has it.
    turnCardRow('down');
    // It is where its hull part is all the same.
    expect(x.field(t.width).disabled).toBe(true);
  });
  it('painted inner walls are taken away only with a yes, and plain ones without a question', async () => {
    const x = await hullCard();
    await x.tick('what', h.line, true);
    await vi.waitFor(() => expect(x.record('Hall').seen.kind).toBe('parts'));
    const { seen } = x.record('Hall');
    const wall = seen.kind === 'parts' ? seen.ids[0]! : 0;
    const asked: { readonly message: string }[] = [];
    let answer = 1;
    vi.stubGlobal('window', { ...(globalThis as { window?: object }).window, drydock: { ask: async (q: { readonly message: string }) => (asked.push(q), answer) } });
    await x.host.edit('paint', [api.setFaceAttributes(wall, 'all', { colorTheme: 5 })]);
    await settle();
    const before = x.host.mark;
    await x.tick('what', h.line, false);
    await vi.waitFor(() => expect(asked).toHaveLength(1));
    await settle();
    expect(x.host.mark).toBe(before);
    answer = 0;
    await x.tick('what', h.line, false);
    await vi.waitFor(() => expect(x.record('Hall').seen.kind).toBe('hull'));
    expect(asked).toHaveLength(2);
    // Nothing on them, nothing to ask.
    await x.tick('what', h.line, true);
    await vi.waitFor(() => expect(x.record('Hall').seen.kind).toBe('parts'));
    await x.tick('what', h.line, false);
    await vi.waitFor(() => expect(x.record('Hall').seen.kind).toBe('hull'));
    expect(asked).toHaveLength(2);
  });
  it('Distance to Hull takes any number', async () => {
    const x = await hullCard();
    await x.type(x.field(h.inset), '0.1');
    const [e] = x.edits.at(-1)!;
    expect(e).toMatchObject({ op: 'setRoom', args: [x.room('Hall'), { insetFt: expect.closeTo(0.1 * M, 6) }] });
    await vi.waitFor(() => expect(x.field(h.inset).value).toBe('0.1'));
  });
});

describe('a room that goes by a hull part', () => {
  const at: api.Vec3 = [0, 0, 0];
  const filled = { kind: 'filled', of: [1], insetFt: 2 } as const;
  const fit = { kind: 'fit', of: [1], options: api.FIT_DEFAULTS, pieces: [] } as const;
  const parts = { kind: 'parts', ids: [1] } as const;
  const room = (o: Partial<api.RoomRecord>): api.RoomRecord => ({ seen: { kind: 'pieces', pieces: [] }, walked: 'seen', gravity: [FLAT], ...o }) as api.RoomRecord;
  it('stays where the part is, with inner walls too, and has no size to be typed', () => {
    const lined = { seen: { kind: 'parts', ids: [9] }, walked: filled } as const;
    expect([{ seen: { kind: 'hull', ids: [1], at }, walked: null } as const, lined, { seen: parts, walked: fit }].map(staysWithHull)).toEqual([true, true, false]);
    expect(sizeLocks(lined)).toEqual([t.hullSize, t.hullSize, t.hullSize]);
    expect(sizeEdits({ ...lined, id: 'room-1', size: [1, 1, 1] } as never, [2, 1, 1])).toEqual([]);
  });
  it("has a distance to the hull of its own, and a trimmed room the core's until one is set", () => {
    expect(insetOf(room({ walked: filled }))).toBe(2);
    expect(insetOf(room({ extra: { atHull: 'trim' } }))).toBe('auto');
    expect(insetOf(room({ extra: { atHull: 'trim', hullInsetFt: 0 } }))).toBe(0);
    expect(insetOf(room({}))).toBeNull();
  });
  it('is offered the whole inside when it was made of a hull part before', () => {
    const { design } = api.applyEdits(api.newDesign('spacecraft', 'T'), [hullBox(), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) })]);
    const is = (o: Partial<api.RoomRecord>): boolean => fittedToHull(design, room({ seen: parts, walked: fit, ...o }));
    expect(is({})).toBe(true);
    expect(is({ walked: filled })).toBe(false);
    // A model, several parts, and a down to a middle stay fitted.
    expect(is({ seen: { kind: 'parts', ids: [2] }, walked: { ...fit, of: [2] } })).toBe(false);
    expect(is({ seen: { kind: 'parts', ids: [1, 2] }, walked: { ...fit, of: [1, 2] } })).toBe(false);
    expect(is({ gravity: [{ ...FLAT, down: { kind: 'point', at, to: 'in' } }] })).toBe(false);
  });
});

describe('the card of a plain box room', () => {
  it('shows its name and size, and every row closed with what it is in a line', async () => {
    const { p, says, row, field } = await card();
    expect(p.element.hidden).toBe(false);
    expect([field(t.name).value, ...[t.width, t.length, t.height].map((w) => field(w).value)]).toEqual(['Bridge', '4', '4', '2.7']);
    // The first card of this window: Shape starts open so room controls are discoverable, and other rows start closed.
    for (const id of CARD_ROWS) expect(row(id).classList.contains('closed'), id).toBe(id !== 'what');
    expect([says('what'), says('down'), says('light'), says('uses'), says('who')]).toEqual([c.kind.room, c.down.ship, c.light.bright, c.uses.nothing, c.who.everyone]);
    expect(says('cost')).not.toBeNull();
    // Nothing is joined to it and nobody changed anything by hand.
    expect([says('joined'), says('yours')]).toEqual([null, null]);
  });
  it("has the format's words in tips alone", async () => {
    const { p, open } = await card();
    for (const id of CARD_ROWS) await open(id);
    const shown = under(p.element).filter((e) => !e.hidden).map((e) => e.textContent).join(' ');
    expect(shown).not.toMatch(/\b(void|patch|patches|barrier)\b/i);
  });
  it('is out of sight with nothing picked', async () => {
    const { p, picked } = await card();
    await picked();
    expect(p.element.hidden).toBe(true);
  });
});

describe('what the old panels could do', () => {
  it('Room: name, size, place, note, Stand Here, Delete', async () => {
    const x = await card();
    await x.type(x.field(t.name), 'Helm');
    expect(x.record('Helm')).toBeDefined();
    await x.type(x.field(t.height), '3');
    await x.open('what');
    await x.type(x.field(`${t.place} ${t.axes.x}`), '1');
    await x.type(under(x.p.element).find((e) => e.tagName.toLowerCase() === 'textarea')!, 'Where the ship is flown from');
    expect(x.ops()).toEqual(['setRoom', 'resizeRoom', 'moveRooms', 'setRoom']);
    expect(x.record('Helm').note!.text).toBe('Where the ship is flown from');
    saying(x.p.element, t.stand)[0]!.fire('click');
    expect(standInRoom).toHaveBeenCalled();
    saying(x.p.element, TEXT.actions['interior.deleteRoom'])[0]!.fire('click');
    expect(x.ran).toContain('interior.deleteRoom');
  });
  it('More: plain surfaces, textures, hallway, Split, Try a Ship, View from Its Floor, Save', async () => {
    const x = await card();
    await x.tick('what', t.ceiling, false);
    expect(x.record('Bridge').surfaces).toEqual({ floor: 'plain', walls: 'plain', ceiling: 'none' });
    expect(x.says('what')).toBe(`${c.kind.room}, ${TEXT.interior.listed([low(c.sees.floor)], low(c.sees.walls))}`);
    await x.press('what', c.kind.hallway);
    expect(x.record('Bridge').corridor).toBe(true);
    await x.press('what', c.kind.room);
    expect(x.record('Bridge').corridor).toBe(false);
    await x.press('what', c.hull.cut);
    expect(x.record('Bridge').extra?.atHull).toBe('cut');
    await x.press('what', c.hull.trim);
    expect(x.record('Bridge').extra?.atHull).toBe('trim');
    await x.press('what', c.hull.whole);
    expect(x.record('Bridge').extra?.atHull).toBeUndefined();
    const row = await x.open('what');
    expect(row.querySelectorAll('select').some((s) => s.dataset.field === 'pictures')).toBe(true);
    for (const a of ['interior.splitRoom', 'interior.tryShip', 'interior.viewFromFloor'] as const) {
      saying(row, TEXT.actions[a])[0]!.fire('click');
      expect(x.ran.at(-1)).toBe(a);
    }
    saying(row, TEXT.interior.saved.save)[0]!.fire('click');
    expect(x.ran.at(-1)).toBe('interior.saveRoom');
  });
  it('turning the walls off leaves a walkway: people can still be there', async () => {
    const x = await card();
    for (const s of [t.floor, t.sides, t.ceiling]) await x.tick('what', s, false);
    expect(x.record('Bridge')).toMatchObject({ surfaces: { floor: 'none', walls: 'none', ceiling: 'none' }, walked: 'seen' });
  });
  it('Walked space: with the room, its own, nowhere', async () => {
    const x = await card();
    await x.press('what', c.people.nowhere);
    expect(x.record('Bridge').walked).toBeNull();
    // A room only to look into has no down, and is for nobody.
    expect([x.says('down'), x.says('who')]).toEqual([null, c.who.nobody]);
    await x.press('what', c.people.same);
    expect(x.record('Bridge').walked).toBe('seen');
    await x.press('what', c.people.own);
    expect(x.state.tool).toBe('walkedSpace');
  });
  it('a gravity choice is one step at once', async () => {
    const x = await card();
    const is = (to: object): Promise<void> => vi.waitFor(() => expect(x.record('Bridge').gravity[0]).toMatchObject(to));
    await x.press('down', c.down.away);
    await is({ mode: 'on', down: { kind: 'line', to: 'out' } });
    expect(x.ops()).toEqual(['setRoom']);
    expect(x.says('down')).toBe(c.down.away);
    const row = await x.open('down');
    const slider = row.querySelectorAll('input').find((i) => i.type === 'range')!;
    await vi.waitFor(() => expect(slider.attrs['aria-valuetext']).toContain(TEXT.interior.hands.parts(24)));
    slider.value = slider.attrs.max ?? '1';
    slider.fire('change');
    await vi.waitFor(() => expect(x.record('Bridge').gravity[0]!.turnDeg).toBeGreaterThan(api.TURNS_PER_PATCH_DEG[0]!));
    for (const [word, to] of [[c.down.toward, { mode: 'on', down: { to: 'in' } }], [c.down.floor, { mode: 'on', down: { kind: 'floor' } }], [c.down.none, { mode: 'none' }], [c.down.ship, { mode: 'on', down: { kind: 'flat' } }]] as const) {
      await x.press('down', word);
      await is(to);
    }
  });
  it("Esc in a place field of a gravity's middle makes no step", async () => {
    const x = await card();
    await x.press('down', c.down.away);
    await vi.waitFor(() => expect(x.record('Bridge').gravity[0]).toMatchObject({ mode: 'on', down: { kind: 'line' } }));
    const row = await x.open('down');
    const across = under(row).find((e) => e.attrs['aria-label'] === TEXT.interior.gravity.place[0] && e.tagName.toLowerCase() === 'input')!;
    const [steps, was] = [x.ops().length, across.value];
    across.focus();
    across.value = '7';
    across.fire('input');
    across.fire('keydown', { key: 'Escape' });
    across.blur();
    across.fire('blur');
    await settle();
    await settle();
    expect([x.ops().length, across.value]).toEqual([steps, was]);
  });
  it('Light: brightness and sunlit at once, and baked light under them', async () => {
    const x = await card();
    await x.press('light', c.light.dim);
    await x.press('light', TEXT.interior.gravity.yes);
    expect(x.record('Bridge').light[0]).toMatchObject({ light: 'Dim', sunlit: true });
    expect(saying(await x.open('light'), TEXT.actions['interior.bakeLight'])).toHaveLength(1);
  });
  it('In this room, and how people walk in it: storage, crew use, crawlspace', async () => {
    const x = await card();
    const select = (await x.open('uses')).querySelectorAll('select').find((s) => s.dataset.field === 'storage')!;
    select.value = '7';
    select.fire('change');
    await settle();
    await settle();
    expect(x.record('Bridge').access & STORAGE).toBe(7);
    await x.press('who', c.who.players);
    await x.tick('who', c.who.lowOnPurpose, true);
    expect(x.record('Bridge')).toMatchObject({ crew: false, crawl: true });
    // Plain walls stop sight by themselves; one's own are asked about.
    expect(under(await x.open('what')).some((e) => e.text() === c.who.sight && e.classList.contains('icheck'))).toBe(false);
    await x.tick('what', t.sides, false);
    await x.tick('what', c.who.sight, true);
    expect(x.record('Bridge').sight).toBe(true);
  });
  it('Joined to: a joint opens as it is picked, is changed and taken away', async () => {
    const x = await card();
    const at = [1, 0, 0, 0, 0, 0, -1, 19.685, 0, 1, 0, -11.482, 0, 0, 0, 1] as unknown as api.Mat4;
    await x.host.edit('door', [api.addRoomLink({ kind: 'opening', from: x.room('Bridge'), to: x.room('Mess'), at, outline: [{ at: [-1.5, 0] }, { at: [1.5, 0] }, { at: [1.5, 7] }, { at: [-1.5, 7] }] })]);
    await settle();
    await settle();
    const [key] = Object.keys(x.host.companion.rooms!.links);
    x.state.pickLink(key!);
    await settle();
    expect(cardRowOpen('joined')).toBe(true);
    // The room has a width of its own on the card.
    const width = under(await x.open('joined')).find((e) => e.attrs['aria-label'] === TEXT.interior.links.width && e.tagName.toLowerCase() === 'input')!;
    await x.type(width, '2');
    width.fire('blur');
    await settle();
    await x.press('joined', TEXT.interior.links.remove);
    expect(x.ops()).toEqual(expect.arrayContaining(['addRoomLink', 'setRoomLink', 'removeRoomLink']));
    expect(x.says('joined')).toBeNull();
  });
  it('Joined to: an opening to space in a floor or a wall has Rim Barrier, and one in a ceiling has none', async () => {
    const x = await card();
    const F = 2.7 * M;
    const places = {
      floor: [1, 0, 0, 0, 0, 1, 0, 8 * M, 0, 0, 1, -3.5 * M, 0, 0, 0, 1],
      wall: [1, 0, 0, 0, 0, 0, -1, 10 * M, 0, 1, 0, -3.5 * M, 0, 0, 0, 1],
      ceiling: [-1, 0, 0, 0, 0, 1, 0, 8 * M, 0, 0, -1, -3.5 * M + F, 0, 0, 0, 1],
    } as const;
    for (const [where, at] of Object.entries(places)) {
      const before = new Set(Object.keys(x.host.companion.rooms!.links));
      const outline: readonly api.Vec2[] = where === 'wall' ? [[-1.5, 0], [1.5, 0], [1.5, 7], [-1.5, 7]] : [[-1.5, -1.5], [1.5, -1.5], [1.5, 1.5], [-1.5, 1.5]];
      await x.host.edit('opening', [api.addRoomLink({ kind: 'opening', from: x.room('Bridge'), to: 'outside', at: at as unknown as api.Mat4, outline: outline.map((c) => ({ at: c })) })]);
      await settle();
      await settle();
      const key = Object.keys(x.host.companion.rooms!.links).find((k) => !before.has(k))!;
      x.state.pickLink(key);
      await settle();
      const rim = async (): Promise<FakeEl | undefined> => under(await x.open('joined')).find((e) => e.classList.contains('check') && e.text() === TEXT.interior.links.rimBarrier);
      const found = await rim();
      if (where === 'ceiling') expect(found!.hidden).toBe(true);
      else {
        const held = (): boolean => x.host.companion.rooms!.links[key]!.parts.some((p) => p.key === 'rim');
        const input = found!.querySelector('input')!;
        expect([found!.hidden, input.checked], where).toEqual([false, held()]);
        for (const on of [!held(), held()]) {
          input.checked = on;
          input.fire('change');
          await settle();
          await settle();
          expect(held(), where).toBe(on);
          expect((await rim())!.querySelector('input')!.checked, where).toBe(on);
        }
      }
      await x.host.edit('gone', [api.removeRoomLink(key)]);
      await settle();
    }
  });
});

it('an opening to the outside has its own size at the hull where somebody set one', () => {
  const four = [{ at: [0, 0] }, { at: [4, 0] }, { at: [4, 7] }, { at: [0, 7] }];
  expect(outerOf({})).toBeNull();
  expect(outerOf({ extra: { outer: 'no outline' } })).toBeNull();
  expect(outerOf({ extra: { outer: four } })).toEqual(four);
});

describe('what is done with a whole room', () => {
  it('Upside Down is one click under Down, one step, and is said there', async () => {
    const x = await card();
    await x.press('down', c.down.lies.upside);
    expect(x.ops()).toEqual(['moveRooms']);
    expect(lieOf(x.record('Bridge').frame)).toBe('upside');
    expect(x.says('down')).toBe(`${c.down.own}, ${c.down.lies.short.upside}`);
    await x.press('down', c.down.lies.upright);
    expect(x.says('down')).toBe(c.down.ship);
  });
  it('its linked copies stand by name, a click goes to one, and Unlink lets it go', async () => {
    const x = await card();
    const before = new Set(Object.keys(x.host.companion.rooms!.rooms));
    await x.host.edit('copy', [api.duplicateRooms([x.room('Bridge')], [1, 0, 0, 0, 0, 1, 0, -60, 0, 0, 1, 0, 0, 0, 0, 1], { linked: true })]);
    await settle();
    await settle();
    const [key] = Object.keys(x.host.companion.rooms!.rooms).filter((k) => !before.has(k));
    const row = await x.open('joined');
    const named = (): FakeEl[] => row.querySelector('.with')!.children as unknown as FakeEl[];
    expect(named().map((b) => b.textContent)).toEqual([expect.stringContaining(x.host.companion.rooms!.rooms[key!]!.name)]);
    named()[0]!.fire('click');
    await settle();
    expect(x.state.rooms).toEqual([key]);
    await x.press('joined', c.joined.unlink);
    expect(x.ops()).toContain('unlinkRooms');
    expect(api.linkedWith(x.host.companion, key!)).toEqual([]);
  });
});

describe('a room that becomes a hallway', () => {
  it('is a step in plain words, and so is the way back', async () => {
    const x = await card();
    await x.press('what', c.kind.hallway);
    expect(x.host.undoLabel).toBe(TEXT.interior.room.label.hallway);
    await x.press('what', c.kind.room);
    expect(x.host.undoLabel).toBe(TEXT.interior.room.label.roomAgain);
  });
});

describe('what a pull was taken for', () => {
  it('stands on the card with what it could be instead, and one click makes it that', async () => {
    const x = await card();
    x.held.pick({ held: 'wall', room: x.room('Bridge'), of: 'p2.1', at: [0, 0, 0], out: [1, 0, 0], up: [0, 0, 1], stretch: [0, 0], lines: [], found: false, whole: true }, { what: 'bay', others: ['hallway'] });
    x.p.update(new Set(['rooms']));
    await settle();
    const row = await x.open('what');
    const as = TEXT.interior.hands.as;
    expect(under(row).some((e) => e.textContent === `${c.tookFor}: ${as.bay}`)).toBe(true);
    under(row).find((e) => e.dataset.as === 'hallway')!.fire('click');
    expect(x.pulled).toEqual([{ instead: 'hallway' }]);
  });
});

describe('several rooms', () => {
  it('show what they share, and a change is one step for all of them', async () => {
    const x = await card('Bridge', 'Mess');
    expect(x.says('down')).toBe(c.down.ship);
    await x.press('light', c.light.dark);
    await x.press('down', c.down.none);
    await x.press('who', c.who.players);
    await x.tick('what', t.ceiling, false);
    for (const name of ['Bridge', 'Mess']) expect(x.record(name), name).toMatchObject({ crew: false, light: [{ light: 'Dark' }], gravity: [{ mode: 'none' }], surfaces: { ceiling: 'none' } });
    expect(x.edits.filter((e) => e.length)).toHaveLength(4);
    await x.picked('Mess');
    await x.press('light', c.light.bright);
    await x.picked('Bridge', 'Mess');
    expect(x.says('light')).toBe(c.differs);
    for (const a of ['interior.joinRooms', 'interior.mergeRooms', 'interior.deleteRoom'] as const) expect(saying(x.p.element, TEXT.actions[a]), a).toHaveLength(1);
  });
});

it('a way in stands alone on the card while no room of it is picked, with what it is built with', async () => {
  const x = await columnsOf(SHIP);
  const p = x.put(new JointCard(x.d));
  await x.host.edit('mark', [api.markEntrance(null, api.identity(), [4, 7])]);
  await settle();
  await settle();
  expect(p.element.hidden).toBe(true);
  const [key] = Object.keys(x.host.companion.rooms!.links);
  x.state.pickLink(key!);
  await settle();
  expect(p.element.hidden).toBe(false);
  const build = saying(p.element, TEXT.interior.entrance.build)[0]!;
  // No room is behind it: it can't be built yet, and says why.
  expect([build.disabled, build.title]).toEqual([true, TEXT.interior.entrance.needsRoom]);
  // Rooms picked after it are what the card is about.
  x.state.pickRooms([x.room('Bridge')]);
  await settle();
  expect(p.element.hidden).toBe(true);
});

describe('wall window card Opacity and Edit Shape', () => {
  it('shows Opacity slider and Edit Shape button on a wall window link, commits opacity, and enters edit mode on the Window part', async () => {
    const x = await card();
    const picked: number[][] = [];
    const editToggle = vi.fn();
    Object.assign(x.d.ctx.selection, { set: (ids: readonly number[]) => void picked.push([...ids]) });
    Object.assign(x.d.ctx.view.edit, { on: false, toggle: editToggle });

    const at = [-1, 0, 0, 0, 0, 0, 1, 6 * M, 0, 1, 0, -3.5 * M, 0, 0, 0, 1] as unknown as api.Mat4;
    await x.host.edit('window', [api.addRoomLink({ kind: 'window', from: x.room('Bridge'), to: x.room('Mess'), at, outline: [{ at: [-1.5, 1] }, { at: [1.5, 1] }, { at: [1.5, 5] }, { at: [-1.5, 5] }] })]);
    await settle();
    await settle();

    const [key] = Object.keys(x.host.companion.rooms!.links);
    const link = x.host.companion.rooms!.links[key!]!;
    expect(link.gap).toBeNull();
    const winPart = link.parts.find((p) => p.part !== null && api.getPart(x.host.design, p.part)?.type === api.PART_TYPES.Window)?.part ?? null;
    expect(winPart).not.toBeNull();
    x.state.pickLink(key!);
    await settle();
    const row = await x.open('joined');

    const slider = row.querySelector('[data-field="windowOpacity"]')!;
    expect(slider).not.toBeNull();
    expect(slider.closest('.prop')!.hidden).toBe(false);
    slider.value = '65';
    slider.fire('input');
    slider.fire('change');
    await settle();
    await settle();
    expect(x.host.undoLabel).toBe(c.joined.labelOpacity);
    expect(api.faceAttributes(api.facesOf(x.host.design, winPart!)[0]!).opacity).toBeCloseTo(0.65, 2);

    const editBtn = row.querySelector('[data-action="editWindowShape"]')!;
    expect(editBtn).not.toBeNull();
    expect(editBtn.hidden).toBe(false);
    expect(editBtn.textContent).toBe(c.joined.editShape);
    expect(editBtn.title).toBe(c.joined.editShapeTip);
    editBtn.fire('click');
    expect(picked).toEqual([[winPart!]]);
    expect(editToggle).toHaveBeenCalledTimes(1);

    // Already in edit mode: selects the window part without toggling edit mode off.
    Object.assign(x.d.ctx.view.edit, { on: true });
    editBtn.fire('click');
    expect(picked).toEqual([[winPart!], [winPart!]]);
    expect(editToggle).toHaveBeenCalledTimes(1);
  });

  it('hides Opacity slider and Edit Shape button for non-window links', async () => {
    const x = await card();
    const at = [1, 0, 0, 0, 0, 0, -1, 19.685, 0, 1, 0, -11.482, 0, 0, 0, 1] as unknown as api.Mat4;
    await x.host.edit('opening', [api.addRoomLink({ kind: 'opening', from: x.room('Bridge'), to: x.room('Mess'), at, outline: [{ at: [-1.5, 0] }, { at: [1.5, 0] }, { at: [1.5, 7] }, { at: [-1.5, 7] }] })]);
    await settle();
    await settle();
    const [key] = Object.keys(x.host.companion.rooms!.links);
    x.state.pickLink(key!);
    await settle();
    const row = await x.open('joined');
    expect(row.querySelector('[data-field="windowOpacity"]')!.closest('.prop')!.hidden).toBe(true);
    expect(row.querySelector('[data-action="editWindowShape"]')!.hidden).toBe(true);
  });
});

describe('multi-room Floor height', () => {
  it('shows shared floor elevation, commits a single undo step for all selected rooms, shows Differs when unequal, and skips hull rooms', async () => {
    const x = await card('Bridge', 'Mess');
    await x.open('what');
    const floorInput = x.field(t.floorHeight);
    expect(floorInput).toBeDefined();
    // Both Bridge and Mess start at 0.5 m above the hull bottom (-4 m) => -3.5 m.
    expect(floorInput.value).toBe('-3.5');

    // Changing floor height with both selected commits one undo step touching both rooms.
    x.edits.length = 0;
    await x.type(floorInput, '-3');
    const committed = x.edits.filter((e) => e.length);
    expect(committed).toHaveLength(1);
    expect(committed[0]!.map((e) => e.op)).toEqual(['resizeRoom', 'resizeRoom']);
    expect(x.host.undoLabel).toBe(t.label.floorHeight);
    expect(x.field(t.floorHeight).value).toBe('-3');

    // Move only Bridge to -2.5 m, then re-select both -> shows Differs.
    await x.picked('Bridge');
    await x.type(x.field(t.floorHeight), '-2.5');
    await x.picked('Bridge', 'Mess');
    expect(x.field(t.floorHeight).value).toBe(c.differs);

    // Typing a new elevation while differing brings both to -3.2 m in a single undo step.
    x.edits.length = 0;
    await x.type(x.field(t.floorHeight), '-3.2');
    const both = x.edits.filter((e) => e.length);
    expect(both).toHaveLength(1);
    expect(both[0]!.map((e) => e.op)).toEqual(['resizeRoom', 'resizeRoom']);
    expect(x.field(t.floorHeight).value).toBe('-3.2');

    // Including a hull-interior room hides Floor height.
    const key = x.room('Mess');
    const rooms = x.host.companion.rooms!.rooms as Record<string, api.RoomRecord>;
    rooms[key] = { ...rooms[key]!, seen: { kind: 'hull', ids: [1], at: [0, 0, 0] } };
    x.p.update(new Set(['rooms']));
    await settle();
    expect(under(await x.open('what')).some((e) => e.attrs['aria-label'] === t.floorHeight)).toBe(false);
  });

  it('reports noFlatFloor when none of the selected rooms has a movable flat floor', async () => {
    const x = await card('Bridge');
    await x.open('what');
    await x.press('down', c.down.lies.side);
    await settle();
    await settle();
    x.said.length = 0;
    await x.type(x.field(t.floorHeight), '-1');
    expect(x.said).toContain(t.noFlatFloor);
  });
});

describe('CardHead More… room actions menu', () => {
  it('opens a FloatingMenu with right-click room actions, includes Unlink when linked and Cut Out when nested, and works on multi-room selections', async () => {
    Object.assign(window, { addEventListener: vi.fn(), removeEventListener: vi.fn() });
    const x = await card('Bridge');
    const moreBtn = under(x.p.element).find((e) => e.dataset.action === 'moreRoomActions')!;
    expect(moreBtn).toBeDefined();
    expect(moreBtn.textContent).toBe(t.moreActions);
    expect(moreBtn.title).toBe(t.moreActionsTip);

    const menuLabels = (): string[] => dom.body.querySelector('.floating-menu')!.querySelectorAll('button').map((b) => b.textContent);
    const menuBtn = (label: string): FakeEl => dom.body.querySelector('.floating-menu')!.querySelectorAll('button').find((b) => b.textContent === label)!;
    const hm = TEXT.interior.hands.menu;

    moreBtn.fire('click');
    expect(menuLabels()).toEqual([hm.duplicate, hm.linked, hm.turnOver, hm.row, hm.ring, hm.group]);

    menuBtn(hm.row).fire('click');
    expect(x.ran).toContain('interior.row');

    moreBtn.fire('click');
    menuBtn(hm.turnOver).fire('click');
    await settle();
    await settle();
    expect(lieOf(x.record('Bridge').frame)).toBe('upside');

    // After creating a linked copy, Unlink appears in More….
    await x.host.edit('link-copy', [api.duplicateRooms([x.room('Bridge')], [1, 0, 0, 0, 0, 1, 0, -60, 0, 0, 1, 0, 0, 0, 0, 1], { linked: true })]);
    await settle();
    await settle();
    moreBtn.fire('click');
    expect(menuLabels()).toContain(hm.unlink);

    // Works for multi-room selections too.
    await x.picked('Bridge', 'Mess');
    const multiMore = under(x.p.element).find((e) => e.dataset.action === 'moreRoomActions')!;
    expect(multiMore).toBeDefined();
    multiMore.fire('click');
    expect(menuLabels()).toContain(hm.duplicate);
    expect(menuLabels()).toContain(hm.group);

    // Put a smaller room inside Mess -> Cut Out of Outer Room appears and commits keepInside.
    await x.host.edit('inner', [roomAt('Closet', [1, 1, 1.5], [0, 3, 0.7])]);
    await settle();
    await settle();
    await x.picked('Closet');
    moreBtn.fire('click');
    expect(menuLabels()).toContain(hm.cutOut);
    menuBtn(hm.cutOut).fire('click');
    await settle();
    await settle();
    expect(x.ops()).toContain('keepInside');
  });
});

describe('CardHead Wrap Hull button', () => {
  it('appears for both single and multi-room selections and commits wrapHull with the selected room refs', async () => {
    const x = await card('Bridge');
    const wrapBtn = under(x.p.element).find((e) => e.dataset.action === 'wrapHull')!;
    expect(wrapBtn).toBeDefined();
    expect(wrapBtn.textContent).toBe(t.wrapHull);
    expect(wrapBtn.title).toBe(t.wrapHullTip);

    // Single room: commits wrapHull([Bridge])
    x.edits.length = 0;
    wrapBtn.fire('click');
    await settle();
    await settle();
    const single = x.edits.flat().find((e) => e.op === 'wrapHull');
    expect(single).toBeDefined();
    expect(single!.args[0]).toEqual([x.room('Bridge')]);

    // Multi-room: commits wrapHull([Bridge, Mess])
    await x.picked('Bridge', 'Mess');
    const multiWrap = under(x.p.element).find((e) => e.dataset.action === 'wrapHull')!;
    expect(multiWrap).toBeDefined();
    x.edits.length = 0;
    multiWrap.fire('click');
    await settle();
    await settle();
    const multi = x.edits.flat().find((e) => e.op === 'wrapHull');
    expect(multi).toBeDefined();
    expect(multi!.args[0]).toEqual([x.room('Bridge'), x.room('Mess')]);
  });
});

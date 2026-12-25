// SPDX-License-Identifier: MIT
// The words and figures of what strips are used for (surface/use-words.ts).
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { grouped } from '../src/renderer/status-budget';
import { acrossWords, areaWords, countsOf, givenName, holdsWords, kindWords, laidWord, liesFlat, roomWords, textureWords } from '../src/renderer/surface/use-words';
import { sampleUse } from './helpers/trim-use';

const t = TEXT.surface.use;
const FT2_PER_M2 = 1 / 0.09290304, FT_PER_M = 1 / 0.3048;

/** A strip of 100 ft² that faces of one kind show. */
const strip = (o: Partial<api.PlaceUse> = {}): api.PlaceUse => ({
  id: 'band-1', name: 'Strip 1', kind: 'strip', rect: [0, 0, 64, 64], faces: 4, parts: 2, doors: 0, area: 100,
  kinds: [{ kind: 'walls', area: 100 }], rooms: [{ room: 0, area: 100 }],
  laid: { trueSize: 1, even: 0, stretched: 0 }, across: [4, 4, 4], flat: 0, scale: [16, 16],
  ...o,
});
/** The kinds by their share of it in percent, largest first. */
const on = (shares: Partial<Record<api.FaceKind, number>>): api.PlaceUse =>
  strip({ kinds: Object.entries(shares).map(([kind, area]) => ({ kind: kind as api.FaceKind, area })).sort((a, b) => b.area - a.area), flat: ((shares.floors ?? 0) + (shares.ceilings ?? 0) + (shares.tops ?? 0)) / 100 });
const unused = strip({ faces: 0, parts: 0, area: 0, kinds: [], rooms: [], laid: { trueSize: 0, even: 0, stretched: 0 }, across: [0, 0, 0], scale: [0, 0] });
/** Its rooms by their area in m², in a sheet that `rooms` show. */
const inRooms = (rooms: readonly string[], m2: number, areas: readonly number[], o: Partial<api.PlaceUse> = {}): string =>
  roomWords(strip({ area: m2 * FT2_PER_M2, rooms: areas.map((a, room) => ({ room, area: a * FT2_PER_M2 })), ...o }), { rooms } as api.TrimUse);

describe('areas and counts', () => {
  it.each([
    [1406.2, 'm', t.area('131', 'm')],
    [77.4, 'm', t.area('7.2', 'm')],
    [0.86, 'm', t.area('0.08', 'm')],
    [15140, 'm', t.area(grouped(1407), 'm')],
    [1406.2, 'ft', t.area(grouped(1406), 'ft')],
    [7.24, 'ft', t.area('7.2', 'ft')],
    [0.05, 'ft', t.area('0.05', 'ft')],
  ] as const)('%d ft² in %s', (a, u, want) => expect(areaWords(a, u)).toBe(want));

  it('counts strips and pieces', () => {
    expect([[22, 0], [6, 25], [0, 27], [0, 0]].map(([s, p]) => holdsWords(s!, p!))).toEqual([t.strips(22), t.and(t.strips(6), t.pieces(25)), t.pieces(27), '']);
    expect(countsOf(sampleUse())).toEqual({ strips: 3, pieces: 1 });
  });
});

describe('what a strip is on', () => {
  it.each([
    [{ walls: 98, slopes: 2 }, t.kinds.walls],
    [{ walls: 44, ceilings: 32, slopes: 23, tops: 1 }, t.and(t.kinds.walls, t.kindsAfter.ceilings)],
    [{ walls: 75, furniture: 23, slopes: 2 }, t.and(t.kinds.walls, t.kindsAfter.furniture)],
    [{ floors: 65, tops: 35 }, t.kinds.floors],
    [{ tops: 60, walls: 30, slopes: 10 }, t.and(t.kinds.tops, t.kindsAfter.walls)],
    [{ furniture: 25, floors: 21, walls: 18, doors: 14, ceilings: 11, tops: 10, slopes: 1 }, t.mixed],
  ] as const)('%j', (shares, want) => expect(kindWords(on(shares))).toBe(want));

  it('says when no face shows it', () => expect(kindWords(unused)).toBe(t.none));
});

describe('its rooms', () => {
  const all = ['Cockpit', 'Aft'];
  it('are named by area, and all of them are every room', () => {
    expect(inRooms(['Cockpit', 'Aft', 'Galley'], 5, [3, 2])).toBe(['Cockpit', 'Aft'].join(t.comma));
    expect(inRooms(all, 5, [3, 2])).toBe(t.everyRoom);
    // On a sheet that one room shows, its name says more.
    expect(inRooms(['Cockpit'], 5, [5])).toBe('Cockpit');
  });

  it('leave out traces, which are less on a small strip', () => {
    expect(inRooms(all, 5, [4.97, 0.03])).toBe('Cockpit');
    expect(inRooms([...all, 'Galley'], 1, [0.97, 0.03])).toBe(['Cockpit', 'Aft'].join(t.comma));
  });

  it('count the doors, first where most of it is on them', () => {
    const doors = (area: number): Partial<api.PlaceUse> => ({ doors: 14, kinds: [{ kind: 'doors', area: area * FT2_PER_M2 }] });
    expect(inRooms(all, 5, [], doors(5))).toBe(t.doors(14));
    expect(inRooms(all, 5, [1, 1], doors(3))).toBe([t.doors(14), t.everyRoomAfter].join(t.comma));
    expect(inRooms([...all, 'Galley'], 5, [1, 1], doors(3))).toBe([t.doors(14), 'Cockpit', 'Aft'].join(t.comma));
    expect(inRooms(all, 5, [3, 1], doors(1))).toBe(t.everyRoom);
  });
});

describe('how it is laid', () => {
  const laid = (trueSize: number, even: number, stretched: number, pxPerFt: number | null = 16): string => laidWord(strip({ laid: { trueSize, even, stretched } }), sampleUse({ pxPerFt }));
  it('by the shares of its area', () => {
    expect(laid(0.9, 0.1, 0)).toBe(t.laid.trueSize);
    // Without the scale of the picture nobody can say so.
    expect(laid(0.9, 0.1, 0, null)).toBe(t.laid.even);
    expect(laid(0.02, 0.93, 0.05)).toBe(t.laid.even);
    expect(laid(0, 0.32, 0.68)).toBe(t.laid.partly);
    expect(laid(0, 0, 1)).toBe(t.laid.stretched);
  });

  it('and how high its faces are, or how wide where they lie flat', () => {
    const across = (ft: number, u: 'm' | 'ft', shares: Partial<Record<api.FaceKind, number>> = { walls: 100 }): string => acrossWords({ ...on(shares), across: [ft, ft, ft] }, u);
    expect(across(0.74 * FT_PER_M, 'm')).toBe(t.high(t.length('0.7', 'm')));
    expect(across(0.52 * FT_PER_M, 'm', { floors: 30, walls: 45, ceilings: 15, tops: 10 })).toBe(t.wide(t.length('0.5', 'm')));
    expect(across(0.05 * FT_PER_M, 'm')).toBe(t.high(t.length('5', 'cm')));
    expect(across(2.4, 'ft')).toBe(t.high(t.length('2.4', 'ft')));
    expect(across(0.2, 'ft')).toBe(t.high(t.length('2', 'in')));
    expect([liesFlat(on({ floors: 51, walls: 49 })), liesFlat(on({ walls: 60, tops: 40 }))]).toEqual([true, false]);
    // A table is furniture whichever way its faces lie, and the strip runs across its top.
    const table = { ...on({ furniture: 100 }), across: [0.1, 1.72 * FT_PER_M, 1.72 * FT_PER_M] as const };
    expect([acrossWords({ ...table, flat: 0.89 }, 'm'), acrossWords({ ...table, flat: 0.1 }, 'm')]).toEqual([t.wide(t.length('1.7', 'm')), t.high(t.length('1.7', 'm'))]);
  });
});

describe('names, and the texture as a whole', () => {
  it('a name the user gave, and none for a number', () => {
    expect(['Strip 4', 'Piece 2', 'Baseboard', 'Deck 2', ' '].map((name) => givenName(strip({ name })))).toEqual([null, null, 'Baseboard', 'Deck 2', null]);
  });

  it('what the texture is', () => {
    const image = { kind: 'image' as const, size: [1024, 1024] as const };
    const piece = sampleUse().places[3]!;
    expect(textureWords(sampleUse(), image)).toBe(t.sheet(t.and(t.strips(3), t.pieces(1))));
    expect(textureWords(sampleUse({ sheet: false, places: Array.from({ length: 27 }, () => piece) }), image)).toBe(t.picture(t.pieces(27)));
    expect(textureWords(sampleUse({ sheet: false, places: [] }), image)).toBe(t.pictureSize(1024, 1024));
    expect(textureWords(null, image)).toBe(t.pictureSize(1024, 1024));
    expect(textureWords(null, { kind: 'image', size: null })).toBe(t.plainPicture);
    // A new display, on no slot yet: the core has the size of its layers, and of a picture from a file it has none.
    const onNone = (size: readonly [number, number]): string => textureWords(sampleUse({ sheet: false, places: [], size }), { kind: 'image', size: null });
    expect([onNone([320, 200]), onNone([1, 1])]).toEqual([t.pictureSize(320, 200), t.plainPicture]);
    for (const kind of ['library', 'material'] as const) expect(textureWords(sampleUse(), { kind, size: null })).toBe(t.game);
  });

  it('a strip no face shows has words without a figure that is none', () => {
    const u = sampleUse({ places: [unused], faces: 0, parts: 0, area: 0 });
    const said = [kindWords(unused), roomWords(unused, u), laidWord(unused, u), acrossWords(unused, 'm'), acrossWords(unused, 'ft'), areaWords(unused.area, 'm'), textureWords(u, { kind: 'image', size: null })];
    expect(said.filter((x) => /NaN|Infinity|undefined/.test(x))).toEqual([]);
    expect(said.slice(0, 4)).toEqual([t.none, '', '', '']);
  });
});

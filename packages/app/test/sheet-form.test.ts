// SPDX-License-Identifier: MIT
// What a Sheet form keeps when the design moves on while it is open (surface/sheets/form.ts merge), and which panel lines the next
// line joins (line-tool.ts goesOn).
import { describe, expect, it } from 'vitest';
import { merge } from '../src/renderer/surface/sheets/form';
import { goesOn } from '../src/renderer/surface/sheets/line-tool';

const strip = (id: string, name: string, heightFt: number) => ({ id, name, heightFt });

describe('a draft laid on the design as it is now', () => {
  it("keeps the fields the user changed and takes the rest from the design, strip by strip", () => {
    const base = { name: 'Trim', strips: [strip('a', 'Deck', 1), strip('b', 'Edge', 0.5)] };
    const mine = { name: 'Trim', strips: [strip('a', 'Deck', 2), strip('b', 'Edge', 0.5)] };
    const theirs = { name: 'Walls', strips: [strip('a', 'Floor', 1), strip('b', 'Edge', 0.5), strip('c', 'Rail', 0.25)] };
    expect(merge(base, mine, theirs)).toEqual({ name: 'Walls', strips: [strip('a', 'Floor', 2), strip('b', 'Edge', 0.5), strip('c', 'Rail', 0.25)] });
  });

  it('keeps a removal, and a strip the user changed that the design removed', () => {
    const base = [strip('a', 'Deck', 1), strip('b', 'Edge', 0.5)];
    expect(merge(base, [strip('b', 'Edge', 0.5)], base)).toEqual([strip('b', 'Edge', 0.5)]);
    expect(merge(base, [strip('a', 'Deck', 3), strip('b', 'Edge', 0.5)], [strip('b', 'Edge', 0.5)])).toEqual([strip('a', 'Deck', 3), strip('b', 'Edge', 0.5)]);
  });
});

describe('a line drawn while panel lines are picked', () => {
  const net = { inkFt: 0.12, opacity: 0.25, color: [255, 0, 16], mirror: { axis: 'x', at: 0 } } as const;
  const same = { inkFt: null, opacity: 0.25, color: '#ff0010', mirror: null };
  it('joins them in their own look, with a width and a mirror left to Drydock taken from them', () => {
    expect(goesOn(same, net, undefined)).toBe(true);
    expect(goesOn({ ...same, inkFt: 0.12, mirror: true }, net, { axis: 'x', at: 0 })).toBe(true);
  });
  it('starts a network of its own when any setting says something else', () => {
    for (const other of [{ inkFt: 0.2 }, { opacity: 0.5 }, { color: '#000000' }, { mirror: false }]) expect(goesOn({ ...same, ...other }, net, undefined)).toBe(false);
    expect(goesOn({ ...same, mirror: true }, net, { axis: 'x', at: 2 })).toBe(false);
  });
});

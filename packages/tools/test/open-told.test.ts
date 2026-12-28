// SPDX-License-Identifier: MIT
// A part that is open: the answer to the edit that opened it says where, the check and find_shape_faults do too, and the
// joins it keeps from being looked at are said to be so.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { newlyOpen, openPlaces, placesText } from '../src/open-places';
import { Session } from '../src/session';

const call = (s: Session, name: string, input: unknown = {}) => tools.find((t) => t.name === name)!.handler(s, input);
type Box = [api.Vec3, api.Vec3];
const part = (type: 'Hull' | 'Mesh', ...boxes: Box[]): api.Edit => api.addPartOfType(type, { faces: boxes.flatMap(([a, b]) => api.box(a, b)) });
/** Three boxes of 10 ft in one part, 10 ft from each other. */
const ROW: Box[] = [0, 20, 40].map((x): Box => [[x, 0, 0], [x + 10, 10, 10]]);

function on(...edits: api.Edit[]): Session {
  const s = new Session(rootedFiles('.'));
  s.attach(api.DesignDocument.load(api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Open'), edits).design)), null, { companionUnreadable: false });
  return s;
}
const line = (text: string, start: RegExp): string | undefined => text.split('\n').find((l) => start.test(l));
/** Takes the tops of the first two boxes, and all of nothing. */
const TOPS = { box: [[-1, -1, 5], [31, 11, 11]] };

describe('delete_elements', () => {
  it('says which part it left open and where, for a Hull and for a Mesh part', async () => {
    for (const type of ['Hull', 'Mesh'] as const) {
      const s = on(part(type, ...ROW));
      const r = await call(s, 'delete_elements', { id: 1, elements: TOPS });
      expect(line(r.text, /^Part 1 is open now/), type).toBe('Part 1 is open now at 2 places: 4 edges round (5.0, 5.0, 10.0), 10.0 by 10.0 ft; 4 edges round (25.0, 5.0, 10.0), 10.0 by 10.0 ft.');
    }
  });

  it('says it of a part that was open already, for the new places alone', async () => {
    const s = on(part('Mesh', ...ROW));
    await call(s, 'delete_elements', { id: 1, elements: { box: [[-1, -1, 5], [11, 11, 11]] } });
    const r = await call(s, 'delete_elements', { id: 1, elements: { box: [[39, -1, 5], [51, 11, 11]] } });
    expect(line(r.text, /open now/)).toBe('Part 1 is open now at 1 more place: 4 edges round (45.0, 5.0, 10.0), 10.0 by 10.0 ft.');
  });

  it('says nothing where whole shapes go, or faces of a sheet', async () => {
    const s = on(part('Mesh', ...ROW));
    expect((await call(s, 'delete_elements', { id: 1, elements: { box: [[-1, -1, -1], [11, 11, 11]] } })).text).not.toContain('open');
    const sheet = on(api.addPartOfType('Mesh', { faces: [0, 10, 20].flatMap((x) => api.box([x, 0, 0], [x + 10, 10, 1]).filter((f) => f.tris.every((t) => t.every((c) => c.pos[2] > 0.5)))) }));
    expect((await call(sheet, 'delete_elements', { id: 1, elements: { box: [[-1, -1, 0], [11, 11, 2]] } })).text).not.toContain('open');
  });

  it('says it in apply_edits and in a script too', async () => {
    for (const go of [
      (s: Session) => call(s, 'apply_edits', { edits: [{ op: 'deleteElements', args: [1, TOPS] }] }),
      (s: Session) => call(s, 'run_script', { description: 'cut', code: `api.deleteElements(1, ${JSON.stringify(TOPS)});` }),
    ]) expect((await go(on(part('Mesh', ...ROW)))).text).toContain('Part 1 is open now at 2 places');
  });

  it("says in its help how a whole shape goes", async () => {
    expect((await call(null as never, 'tool_help', { name: 'delete_elements' })).text).toContain('maxAngleDeg: 180');
    const s = on(part('Mesh', ...ROW));
    const r = await call(s, 'delete_elements', { id: 1, elements: { seed: 6, maxAngleDeg: 180 } });
    expect(api.facesOf(s.doc!.design, 1)).toHaveLength(12);
    expect(r.text).not.toContain('open');
  });
});

describe('where a part is open', () => {
  const opened = async (): Promise<Session> => {
    const s = on(part('Hull', ...ROW), part('Hull', [[100, 0, 0], [110, 10, 10]]));
    await call(s, 'name_part', { id: 1, name: 'Works' });
    await call(s, 'delete_elements', { id: 1, elements: TOPS });
    return s;
  };

  it('is in check, with the word that its joins were not looked at', async () => {
    expect(line((await call(await opened(), 'check')).text, /^Joins not looked at/)).toBe(
      "Joins not looked at: part 1 (Works) isn't closed. It is open at 2 places: 4 edges round (5.0, 5.0, 10.0), 10.0 by 10.0 ft; 4 edges round (25.0, 5.0, 10.0), 10.0 by 10.0 ft.",
    );
  });

  it('is in find_shape_faults, and edge by edge for one part', async () => {
    const s = await opened();
    expect((await call(s, 'find_shape_faults')).text).toContain('- open: part 1 (Works) is open at 2 places: 4 edges round (5.0, 5.0, 10.0)');
    const one = (await call(s, 'find_shape_faults', { part: 1 })).text;
    expect(one).toMatch(/^Part 1 \(Works\) is open at 2 places:\n- 4 edges round \(5\.0, 5\.0, 10\.0\), 10\.0 by 10\.0 ft\n  \(\S+, \S+, 10\.0\)( to \(\S+, \S+, 10\.0\)){4}\n- /);
    expect((await call(s, 'find_shape_faults', { part: 2 })).text).toBe('Part 2 is closed.');
    await expect(call(s, 'find_shape_faults', { part: 9 })).rejects.toThrow('there is no part 9');
  });

  it('is said of an open part when an edit comes near it, as its joins stay unseen', async () => {
    const s = await opened();
    // Its side lies in one plane with the open part's: a fault nobody looks for.
    const r = await s.edit('beside', [part('Hull', [[-5, 0, 0], [5, 10, 8]])]);
    expect(r.text).toContain('Joins with open part 1 (Works) not looked at.');
    // Said once: the next edit beside it has nothing new to say.
    expect((await s.edit('again', [part('Hull', [[-5, 0, 0], [5, 10, 6]])])).text).not.toContain('not looked at');
    await call(s, 'undo');
    expect((await s.edit('far', [part('Hull', [[-500, 0, 0], [-490, 10, 8]])])).text).not.toContain('not looked at');
    // Closed again, and its joins are looked at.
    await call(s, 'undo'); await call(s, 'undo'); await call(s, 'undo');
    expect((await s.edit('beside', [part('Hull', [[-5, 0, 0], [5, 10, 8]])])).text).toMatch(/Joins: \d+ new fault/);
  });
});

describe('after check', () => {
  it('a hull edit says nothing more of the open parts check told', async () => {
    const s = on(part('Hull', ...ROW), part('Hull', [[-5, 0, 0], [5, 10, 8]]));
    await call(s, 'delete_elements', { id: 1, elements: TOPS });
    await call(s, 'check');
    expect((await s.edit('beside', [part('Hull', [[-6, 0, 0], [4, 10, 7]])])).text).not.toContain('not looked at');
  });

  it('several open parts an edit comes near are one line, and the touched one is no part of it', async () => {
    const s = on(part('Hull', [[0, 0, 0], [10, 10, 10]]), part('Hull', [[12, 0, 0], [22, 10, 10]]));
    await s.edit('open', [api.deleteElements(1, { box: [[-1, -1, 5], [11, 11, 11]] }), api.deleteElements(2, { box: [[11, -1, 5], [23, 11, 11]] })]);
    const moved = (await s.edit('move', [api.transformParts([1], api.translation([0, 0, 0.1]))])).text;
    expect(moved).not.toContain('open part 1');
    const r = await s.edit('beside', [part('Hull', [[8, 0, 0], [14, 10, 8]])]);
    expect(r.text.split('\n').filter((l) => l.includes('not looked at'))).toEqual(['Joins with open part 1 and part 2 not looked at.']);
  });
});

describe('a second hole', () => {
  it('in a piece that is open somewhere already is told, for a Mesh part and a Hull', async () => {
    for (const type of ['Hull', 'Mesh'] as const) {
      const s = on(part(type, [[0, 0, 0], [10, 10, 10]]));
      await call(s, 'delete_elements', { id: 1, elements: { box: [[-1, -1, 9], [11, 11, 11]] } });
      const r = await call(s, 'delete_elements', { id: 1, elements: { box: [[-1, -1, -1], [11, 11, 1]] } });
      expect(line(r.text, /open now/), type).toBe('Part 1 is open now at 1 more place: 4 edges round (5.0, 5.0, 0.0), 10.0 by 10.0 ft.');
    }
  });
});

describe('openPlaces', () => {
  it('puts the edges that meet together, the largest place first', () => {
    const faces = [...api.box([0, 0, 0], [2, 2, 2]).slice(1), ...api.box([10, 0, 0], [30, 20, 20]).slice(1)];
    expect(openPlaces(faces).map((p) => p.edges.length)).toEqual([4, 4]);
    expect(openPlaces(faces)[0]!.at[0]).toBeGreaterThan(9);
    expect(openPlaces(api.box([0, 0, 0], [2, 2, 2]))).toEqual([]);
  });

  it('takes a sheet of many open edges', () => {
    const quad = api.box([0, 0, 0], [1, 1, 1])[0]!;
    const moved = (dx: number) => ({ ...quad, tris: quad.tris.map((t) => t.map((c) => ({ ...c, pos: [c.pos[0]! + dx, c.pos[1]!, c.pos[2]!] }))) }) as typeof quad;
    const places = openPlaces(Array.from({ length: 3000 }, (_, i) => moved(2 * i)));
    expect(places).toHaveLength(3000);
    expect(placesText(places)).toMatch(/^3000 places: .*; and 2997 more$/);
  });

  it('newlyOpen leaves out what was open and the flat sheets', () => {
    const top = (x: number) => api.box([x, 0, 0], [x + 2, 2, 1]).find((f) => f.tris.every((t) => t.every((c) => c.pos[2] > 0.5)))!;
    // Two faces side by side in one plane, so that taking one leaves a new open edge on the other.
    const whole = api.box([0, 0, 0], [2, 2, 2]), sheet = [top(10), top(12)];
    expect(newlyOpen([...whole, ...sheet], [...whole.slice(1), ...sheet.slice(1)])).toHaveLength(1);
  });
});

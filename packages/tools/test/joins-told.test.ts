// SPDX-License-Identifier: MIT
// What an edit's answer says of the joins beside the check's line, by every road, and what `check` says of the whole ship.
import { afterEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { JoinsTold } from '@drydock-soh/core-rs';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { joinLines, shipJoinLines } from '../src/join-words';
import { questions, type Pair } from '../src/questions';
import { Session } from '../src/session';

const call = (s: Session, name: string, input: unknown = {}) => tools.find((t) => t.name === name)!.handler(s, input);
const box = (min: api.Vec3, max: api.Vec3): api.Edit => api.addPartOfType('Hull', { faces: api.box(min, max) });
/** A slab with its top at z 4, and a bar let into its side: with its top at 4 too, the two lie in one plane over x 28 to 30, y 2 to 8. */
const SLAB = box([20, 0, 0], [30, 10, 4]);
const bar = (top: number): api.Edit => box([28, 2, 1], [34, 8, top]);
const FAR = box([20, 90, 0], [30, 95, 4]);

/** A session on a document of its owner's, as in the app's window. */
function on(...edits: api.Edit[]): Session {
  const s = new Session(rootedFiles('.'));
  s.attach(api.DesignDocument.load(api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Joins'), edits).design)), null, { companionUnreadable: false });
  return s;
}
const ids = (s: Session): number[] => s.doc!.design.parts.map((p) => p.id);
const raise = (id: number, z: number): api.Edit => api.transformParts([id], api.translation([0, 0, z]));
const joinsOf = (text: string): string[] => {
  const lines = text.split('\n');
  const at = lines.findIndex((l) => l.startsWith('Joins'));
  return at < 0 ? [] : lines.slice(at);
};

const fault = (o: Partial<JoinsTold['added'][number]['fault']> = {}, also: JoinsTold['added'][number]['also'] = []): JoinsTold['added'][number] => ({
  fault: { kind: 'tongue', part: 12, of: 4, at: [40, 12, -6], sizeFt: [6.2, 0.4, 0.3], box: { min: [37, 12, -6], max: [43, 12, -6] }, count: 1, ...o },
  also,
});
const told = (o: Partial<JoinsTold> = {}): JoinsTold => ({ added: [], resolved: 0, known: 0, left: 0, skipped: [], ...o });
const pair = (): Pair => ({ design: api.newDesign('spacecraft', 'Any'), companion: { ...api.EMPTY_COMPANION, names: { 12: 'Nacelle' } } as Pair['companion'] });
const says = (...answers: JoinsTold[]) => {
  const spy = vi.spyOn(questions, 'joins');
  answers.forEach((a) => spy.mockReturnValueOnce(a));
  return spy.mockReturnValue(answers.at(-1)!);
};
afterEach(() => void vi.restoreAllMocks());

describe('the joins beside the check', () => {
  it('says nothing of an edit that makes no fault', async () => {
    const s = on(SLAB, bar(3), FAR);
    const r = await s.edit('raise', [raise(ids(s)[2]!, 5)]);
    expect(r.text).toContain('Check: ');
    expect(r.text).not.toContain('Joins');
  });

  it('tells a new fault in the lines after the check, with its place, its parts and its size', async () => {
    const s = on(SLAB, bar(3));
    const [slab, low] = ids(s) as [number, number];
    const [head, line, look] = joinsOf((await s.edit('raise', [raise(low, 1)])).text);
    expect(head).toBe('Joins: 1 new fault.');
    expect(line).toMatch(new RegExp(`^\\+ same plane: faces of part ${slab}.* and part ${low}.* lie over each other, 6\\.0 ft by 2\\.0 ft, and flicker in the game, at \\(29\\.0, 5\\.0, 4\\.0\\)$`));
    expect(look).toBe(`Look at it: see_join { parts: [${slab}, ${low}], at: [29, 5, 4] }.`);
  });

  it('tells it by a tool, apply_edits, run_script, undo and redo alike', async () => {
    const roads: [string, (s: Session, id: number) => Promise<{ text: string }>][] = [
      ['a tool', (s, id) => call(s, 'transform_parts', { ids: [id], matrix: api.translation([0, 0, 1]) })],
      ['apply_edits', (s, id) => call(s, 'apply_edits', { label: 'raise', edits: [raise(id, 1)] })],
      ['run_script', (s, id) => call(s, 'run_script', { description: 'raise', code: `api.transformParts([${id}], api.translation([0, 0, 1]));` })],
    ];
    for (const [road, go] of roads) {
      const s = on(SLAB, bar(3));
      expect(joinsOf((await go(s, ids(s)[1]!)).text)[0], road).toBe('Joins: 1 new fault.');
      expect(joinsOf((await call(s, 'undo')).text), road).toEqual(['Joins: 1 resolved, none left.']);
      // It was there once, so it isn't new.
      expect(joinsOf((await call(s, 'redo')).text)[0], road).toMatch(/^Joins: 1 fault(?!.*new)/);
    }
  });

  it('says nothing of a fault that was there before, when another part is edited or both its parts move', async () => {
    const s = on(SLAB, bar(4), FAR);
    const [slab, high, far] = ids(s) as [number, number, number];
    expect(joinsOf((await s.edit('raise', [raise(far, 5)])).text)).toEqual([]);
    expect(joinsOf((await s.edit('move', [api.transformParts([slab, high], api.translation([0, 12, 3]))])).text)).toEqual([]);
  });

  it('tells a fault on both sides of the ship once', async () => {
    const s = on(SLAB, bar(3), box([-30, 0, 0], [-20, 10, 4]), box([-34, 2, 1], [-28, 8, 3]));
    const [, low, , port] = ids(s) as [number, number, number, number];
    const [head, line] = joinsOf((await s.edit('raise', [raise(low, 1), raise(port, 1)])).text);
    expect(head).toBe('Joins: 1 new fault.');
    expect(line).toContain('; the same on the other side with part ');
    expect(line).toMatch(/at \(29\.0, 5\.0, 4\.0\).* at \(-29\.0, 5\.0, 4\.0\)$/);
  });

  it('check lists the faults of the whole ship, and says nothing of a good one', async () => {
    const lines = joinsOf((await call(on(SLAB, bar(4)), 'check')).text);
    expect(lines[0]).toBe('Joins: 1 fault.');
    expect(lines[1]).toMatch(/^- same plane: /);
    expect((await call(on(SLAB, bar(3)), 'check')).text).not.toContain('Joins');
  });
});

describe('the words for the joins', () => {
  it('names the parts, the size, the place and where else it is', () => {
    says(told({ added: [fault({}, [{ part: 12, of: 4, at: [-40, 12, -6] }])], resolved: 1, known: 3 }));
    expect(joinLines(pair(), pair())).toBe(
      '\nJoins: 1 new fault, 1 resolved, 3 as before.' +
      '\n+ tongue: part 12 (Nacelle) sticks out of part 4, 6.2 ft long, 0.40 ft wide and 0.30 ft high, at (40.0, 12.0, -6.0); the same on the other side at (-40.0, 12.0, -6.0)' +
      '\nLook at it: see_join { parts: [12, 4], at: [40, 12, -6] }.',
    );
  });

  it('names a few of many copies, and counts the rest', () => {
    says(told({ added: [fault({ kind: 'teeth', count: 6 }, [1, 2, 3, 4, 5].map((i) => ({ part: 12 + i, of: 4, at: [40, 12 + 20 * i, -6] })))] }));
    const line = joinLines(pair(), pair()).split('\n')[2]!;
    expect(line).toContain('+ teeth: part 12 (Nacelle) comes through part 4 in 6 small points along 6.2 ft, up to 0.30 ft high, at (40.0, 12.0, -6.0); the same with part 13 at (40.0, 32.0, -6.0);');
    expect(line).toMatch(/; and at 2 more places$/);
  });

  it('lists at most 5 after an edit and 20 in check, then how many more', () => {
    says(told({ added: Array.from({ length: 23 }, (_, i) => fault({ at: [40, i * 10, 0] })) }));
    const edit = joinLines(pair(), pair()).split('\n');
    expect(edit.filter((l) => l.startsWith('+ '))).toHaveLength(5);
    expect(edit).toContain('and 18 more; check lists them.');
    const ship = shipJoinLines(pair());
    expect(ship.filter((l) => l.startsWith('- '))).toHaveLength(20);
    // The parts of the others are named, for see_join.
    expect(ship.find((l) => l.startsWith('and 3 more'))).toContain('12 and 4');
  });

  it('says in one line what a repair did, and nothing where no fault was touched', () => {
    says(told({ resolved: 2 }));
    expect(joinLines(pair(), pair())).toBe('\nJoins: 2 resolved, none left.');
    says(told({ resolved: 1, known: 2 }));
    expect(joinLines(pair(), pair())).toBe('\nJoins: 1 resolved, 2 as before.');
    says(told({ known: 2 }));
    expect(joinLines(pair(), pair())).toBe('\nJoins: 2 as before.');
    says(told());
    expect(joinLines(pair(), pair())).toBe('');
  });

  it('asks again while pairs are left, and says how many there was no time for', () => {
    const spy = says(told({ left: 9 }), told({ left: 4 }), told({ added: [fault()] }));
    expect(joinLines(pair(), pair())).toContain('Joins: 1 new fault.');
    expect(spy).toHaveBeenCalledTimes(3);
    let now = 0;
    vi.spyOn(performance, 'now').mockImplementation(() => (now += 500));
    says(told({ left: 9, resolved: 1 }));
    expect(joinLines(pair(), pair())).toMatch(/^\nJoins so far: 1 resolved\.\n9 pairs of parts weren't looked at/);
    says(told({ left: 9 }));
    expect(joinLines(pair(), pair())).toBe("\nJoins: 9 pairs of parts weren't looked at, as it would take too long; check goes on from there.");
    says(told({ added: [fault()], left: 1 }));
    expect(joinLines(pair(), pair()).split('\n').at(-1)).toBe("1 pair of parts wasn't looked at, as it would take too long; check goes on from there.");
    expect(shipJoinLines(pair()).at(-1)).toBe("1 pair of parts wasn't looked at, as it would take too long; call check again to go on.");
  });

  it('names the parts it could not look at', () => {
    says(told({ skipped: [12, 9] }));
    for (const text of [joinLines(pair(), pair()), shipJoinLines(pair()).join('\n')]) {
      expect(text).toContain('part 12 (Nacelle) and part 9');
      expect(text).toContain('closed');
    }
  });

  it('asks nothing when the design is the same', () => {
    const spy = says(told());
    const { design, companion } = pair();
    expect(joinLines({ design, companion }, { design, companion: { ...companion } })).toBe('');
    expect(spy).not.toHaveBeenCalled();
  });

  it('keeps the edit, and says so in one line, when the join check fails', async () => {
    vi.spyOn(questions, 'joins').mockImplementation(() => { throw new Error('no reason'); });
    const s = on(SLAB, bar(3));
    const r = await s.edit('raise', [raise(ids(s)[1]!, 1)]);
    expect(joinsOf(r.text)).toEqual(['Joins: not looked at (no reason).']);
    expect(r.delta).toBeDefined();
    expect(s.doc!.undoLabel).toBe('raise');
    expect(shipJoinLines(pair())).toEqual(['Joins: not looked at (no reason).']);
  });
});

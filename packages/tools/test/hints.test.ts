// SPDX-License-Identifier: MIT
// The lines that bring a feature up: given once, not after the feature was used, and on a refusal each time.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { rootedFiles } from '../src/files';
import { hinting } from '../src/hints';
import { tools } from '../src/index';
import { Session } from '../src/session';
import { ToolRefused, type ToolDef, type ToolResult } from '../src/tool';

const session = (): Session => new Session(rootedFiles('.'));
/** A tool of that name which answers `r`, or refuses with it. */
const fake = (name: string, r: Partial<ToolResult> | Error = {}): ToolDef =>
  hinting({ name, description: '', inputSchema: { type: 'object' }, handler: () => (r instanceof Error ? Promise.reject(new ToolRefused(r.message)) : Promise.resolve({ text: 'done', ...r })) });
/** The lines added to the answer. */
const added = async (s: Session, t: ToolDef, input: unknown = {}): Promise<number> => (await t.handler(s, input)).text.split('\n').length - 1;
const refusal = async (s: Session, t: ToolDef, input: unknown = {}): Promise<string[]> =>
  t.handler(s, input).then(() => [], (e: Error) => e.message.split('\n').slice(1));

const reading = fake('read_reference');
const score = (n: number): ToolDef => fake('compare_with_reference', { text: `Mean silhouette score: ${n.toFixed(3)}.` });

describe('a line that brings a feature up', () => {
  it('is given once a session, and again in another', async () => {
    const s = session();
    expect(await added(s, reading, { id: 'ref-1' })).toBe(1);
    expect(await added(s, reading, { id: 'ref-1' })).toBe(0);
    expect(await added(session(), reading, { id: 'ref-1' })).toBe(1);
  });

  it('is not given once the feature was used', async () => {
    const s = session();
    await fake('measure_reference').handler(s, {});
    expect(await added(s, reading, { id: 'ref-1' })).toBe(0);
  });

  it('counts a field of another tool as the feature', async () => {
    const s = session();
    await reading.handler(s, { id: 'ref-1', beside: true });
    expect(await added(s, score(0.98))).toBe(0);
  });

  it('waits for its condition', async () => {
    const s = session();
    expect(await added(s, score(0.5))).toBe(0);
    expect(await added(s, score(0.98))).toBe(1);
    expect(await added(s, fake('render_view'), { view: 'top' })).toBe(0);
    expect(await added(s, fake('render_view'), { view: 'bottom' })).toBe(1);
  });

  it('names only the ways not used yet', async () => {
    const short = fake('cut_part', { warnings: ['Stops 4.0 ft deep; 2.0 ft left behind it at the thinnest, at (0.0, 0.0, 0.0).'] });
    const both = (await short.handler(session(), {})).text;
    const s = session();
    await fake('see_section').handler(s, {});
    const one = (await short.handler(s, {})).text;
    expect(one.length).toBeLessThan(both.length);
    expect(one).not.toContain('see_section');
  });

  it('comes for a long script sent again, mostly the same', async () => {
    const run = fake('run_script');
    const code = (last: string): string => [...Array.from({ length: 80 }, (_, i) => `api.step(${i}, 'the same');`), last].join('\n');
    const s = session();
    expect(await added(s, run, { code: code('one();') })).toBe(0);
    expect(await added(s, run, { code: code('two();') })).toBe(1);
  });

  it('follows a refusal each time where there is a way that works', async () => {
    const s = session();
    const apart = fake('see_join', new ToolRefused("part 1 lies wholly inside part 2, so there is no join"));
    expect(await refusal(s, apart)).toHaveLength(1);
    expect(await refusal(s, apart)).toHaveLength(1);
    expect(await refusal(s, fake('see_join', new ToolRefused('see_join: parts must be two ids')))).toHaveLength(0);
    // A refusal that says the gap already is not followed by the tool that gives it.
    expect(await refusal(s, fake('see_join', new ToolRefused("parts 1 and 2 don't meet; they are 3.00 ft apart at the nearest")))).toHaveLength(0);
  });
});

describe('after a step on the ship', () => {
  const box = (min: api.Vec3, max: api.Vec3): api.Edit => api.addPartOfType('Hull', { faces: api.box(min, max) });
  const on = (...edits: api.Edit[]): Session => {
    const s = session();
    s.attach(api.DesignDocument.load(api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'Hints'), edits).design)), null, { companionUnreadable: false });
    return s;
  };
  const apply = async (s: Session, ...edits: api.Edit[]): Promise<string> =>
    (await tools.find((t) => t.name === 'apply_edits')!.handler(s, { edits })).text;
  /** The lines of the answer that bring a feature up. */
  const lines = (text: string): string[] => text.split('\n').filter((l) => l.startsWith('Also: '));

  it('tells of the hull volume at each step that changes it by a tenth or more', async () => {
    const s = on(box([-10, 0, 0], [10, 40, 10]));
    const told = (text: string): boolean => /^Hull volume: [\d,]+ to [\d,]+ m³\.$/m.test(text);
    expect(told(await apply(s, box([-10, 50, 0], [10, 90, 10])))).toBe(true);
    expect(told(await apply(s, box([-10, 100, 0], [10, 140, 10])))).toBe(true);
    expect(told(await apply(s, box([-10, 150, 0], [-9, 151, 1])))).toBe(false);
  });

  it('tells of both sides when a part is mirrored by hand', async () => {
    const s = on(box([-10, 0, 0], [10, 200, 30]), box([20, 0, 0], [24, 10, 4]));
    expect(await apply(s, box([-24, 0, 0], [-20, 10, 4]))).toContain('keep_on_both_sides');
  });
});

describe('a part deleted and made again in one script', () => {
  it('tells of replacing, though the id is given again', async () => {
    const spec = (w: number) => `{ axis: 'y', sections: [{ at: 0, profile: [[-${w},0],[${w},0],[${w},8],[-${w},8]] }, { at: 40, profile: [[-${w},0],[${w},0],[${w},8],[-${w},8]] }] }`;
    const s = session();
    s.attach(api.DesignDocument.load(api.saveDesign(api.newDesign('spacecraft', 'Hints'))), null, { companionUnreadable: false });
    const run = async (code: string): Promise<string> => (await tools.find((t) => t.name === 'run_script')!.handler(s, { code, description: 'loft' })).text;
    await run(`api.addSectionLoft(${spec(10)});`);
    const id = s.doc!.design.parts[0]!.id;
    expect(await run(`api.deletePart(${id}); api.addSectionLoft(${spec(9)});`)).toContain('replace_loft');
  });
});

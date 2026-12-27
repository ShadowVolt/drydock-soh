// SPDX-License-Identifier: MIT
import { pngSize } from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { Session } from '../src/session';

const call = (s: Session, name: string, input: unknown) => tools.find((x) => x.name === name)!.handler(s, input);

/** A design of one loft, a box 8 by 20 by 8 ft. */
async function bar(): Promise<{ s: Session; id: number }> {
  const s = new Session(rootedFiles('.'));
  await call(s, 'new_design', { name: 'Bar' });
  const r = await call(s, 'add_section_loft', { spec: loft() });
  return { s, id: r.added![0]! };
}
const square = (h: number) => [[-h, -h], [h, -h], [h, h], [-h, h]];
const loft = () => ({ axis: 'y', sections: [{ profile: square(4), at: 0 }, { profile: square(4), at: 20 }] });

describe('a section and a preview as pictures', () => {
  it('draws a section across x, y and z and at a slanted plane', async () => {
    const { s } = await bar();
    for (const section of [{ x: 0 }, { y: 10 }, { z: 0 }, { point: [0, 10, 0], normal: [1, 1, 0] }]) {
      const r = await call(s, 'render_view', { section, size: 512 });
      expect(pngSize(r.images![0]!.png)).toEqual([512, 512]);
    }
  });

  it('takes some parts only, and names one that is not there', async () => {
    const { s, id } = await bar();
    expect((await call(s, 'render_view', { section: { y: 10, parts: [id] } })).images).toHaveLength(1);
    await expect(call(s, 'render_view', { section: { y: 10, parts: [999] } })).rejects.toThrow(/999/);
  });

  it('refuses a reference that is not there', async () => {
    const { s } = await bar();
    await expect(call(s, 'render_view', { section: { x: 0, reference: 'ref-9' } })).rejects.toThrow(/ref-9/);
  });

  it('refuses fields that do not go with section', async () => {
    const { s } = await bar();
    await expect(call(s, 'render_view', { section: { x: 0 }, view: 'top' })).rejects.toThrow(/section goes with size, save alone/);
    await expect(call(s, 'render_view', { section: { x: 0, y: 0 } })).rejects.toThrow(/one of x, y and z/);
  });

  it('add_section_loft preview: draws the profiles, makes no part and adds no undo step', async () => {
    const { s } = await bar();
    const before = s.requireDoc('test').design;
    const r = await call(s, 'add_section_loft', { spec: loft(), preview: true });
    expect(r.images).toHaveLength(1);
    expect(r.text).toContain('sections 0 to 1, at 0.0 to 20.0: 4 points, 8.0 x 8.0 ft');
    expect(s.requireDoc('test').design).toBe(before);
  });

  it('a profile the loft refuses is refused in the preview in the same words', async () => {
    const { s } = await bar();
    const spec = { axis: 'y', sections: [{ profile: square(0), at: 0 }, { profile: square(4), at: 20 }] };
    const told = await call(s, 'add_section_loft', { spec }).then(() => '', (e: Error) => e.message);
    const previewed = await call(s, 'add_section_loft', { spec, preview: true }).then(() => '', (e: Error) => e.message);
    expect(previewed).not.toBe('');
    expect(told).toContain(previewed);
  });
});

describe('the preview and the loft', () => {
  it('refuse a step at an end in the same words', async () => {
    const { s } = await bar();
    const spec = { axis: 'y', sections: [{ profile: square(4), at: 0 }, { profile: square(3), at: 0 }, { profile: square(3), at: 20 }] };
    const told = await call(s, 'add_section_loft', { spec }).then(() => '', (e: Error) => e.message);
    const previewed = await call(s, 'add_section_loft', { spec, preview: true }).then(() => '', (e: Error) => e.message);
    expect(previewed).toContain('at an end of the loft');
    expect(told).toContain(previewed);
  });

  it('number the points of a clockwise list the same way', async () => {
    const { s } = await bar();
    const out = (x: number): readonly (readonly [number, number])[] => [[-5, -5], [-5, 5], [5, 5], [5 + x, -5]];
    const r = await call(s, 'add_section_loft', { spec: { axis: 'y', sections: [{ profile: out(0), at: 0 }, { profile: out(20), at: 2 }] }, preview: true });
    expect(r.text).toContain('20.0 ft, point 3 from section 0');
  });
});

// SPDX-License-Identifier: MIT
// render_view's color_parts, only and the look 'form'.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { partLooks } from '../src/tools/see/part-looks';

function twoBoxes(): { d: api.Design; ids: number[] } {
  const { design } = api.applyEdits(api.newDesign('spacecraft', 'Sample'), [
    api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
    api.addPartOfType('Mesh', { faces: api.box([12, -2, -2], [14, 2, 2]) }),
  ]);
  return { d: design, ids: design.parts.map((p) => p.id) };
}

describe('color_parts and only', () => {
  it('gives each id once, in the order given', () => {
    const { d, ids } = twoBoxes();
    const [a, b] = ids as [number, number];
    expect(partLooks(d, { color_parts: [b, a, b], only: [a] }, [])).toEqual({ colorParts: [b, a], only: [a] });
    expect(partLooks(d, {}, [])).toEqual({});
  });

  it('refuses what names no part to draw', () => {
    const { d, ids } = twoBoxes();
    expect(() => partLooks(d, { only: [] }, [])).toThrow(/only is empty/);
    expect(() => partLooks(d, { color_parts: [1.5] }, [])).toThrow(/list of part ids/);
    expect(() => partLooks(d, { color_parts: [999] }, [])).toThrow(/no part 999/);
    expect(() => partLooks(d, { only: [ids[0]!] }, [ids[0]!])).toThrow(/user's view/);
  });

  it('draws them in the Form look, and names the colors', () => {
    const { d, ids } = twoBoxes();
    const at = { view: 'top', look: 'form', size: 200 } as const;
    const plain = api.renderWithDescription(d, at);
    const colored = api.renderWithDescription(d, { ...at, colorParts: ids });
    expect(colored.description).toContain(`Part colors: part ${ids[0]} blue, part ${ids[1]} yellow.`);
    expect(colored.png).not.toEqual(plain.png);
    expect(api.renderWithDescription(d, { ...at, only: [ids[0]!] }).png).not.toEqual(plain.png);
  });
});

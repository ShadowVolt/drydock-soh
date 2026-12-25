// SPDX-License-Identifier: MIT
// The halves of the Surface tab, and the texture picked, which outlives the tab.
import { describe, expect, it } from 'vitest';
import { ChosenTexture, rememberedRow } from '../src/renderer/surface/chosen-texture';
import { HALVES, showHalf, standsIn, type SurfaceControl } from '../src/renderer/surface/halves';
import { halfOf, ROUTES } from '../src/renderer/surface/sheets/routes';

describe("Surface's halves", () => {
  it('leave no control out of both', () => {
    for (const c of Object.keys(HALVES) as SurfaceControl[]) expect(standsIn(c, 'materials') || standsIn(c, 'detailing'), c).toBe(true);
  });

  it('show their own controls, and one of the other half that is on', () => {
    const on = { finish: [{ hidden: false }], layers: [{ hidden: false }], displays: [{ hidden: false }], textures: [{ hidden: true }] };
    showHalf(on, 'materials', (c) => c === 'displays');
    expect([on.finish, on.layers, on.displays, on.textures].map((x) => x[0]!.hidden)).toEqual([false, true, false, false]);
    showHalf(on, 'detailing');
    expect([on.finish, on.layers, on.displays, on.textures].map((x) => x[0]!.hidden)).toEqual([true, false, false, false]);
  });

  it('are turned by each step of a route to where its group stands', () => {
    for (const s of [...ROUTES.exterior, ...ROUTES.interior]) if ('group' in s.opens && s.opens.group === 'surface-finish') expect(standsIn('finish', halfOf(s.opens)), s.id).toBe(true);
      else expect(halfOf(s.opens), s.id).toBe('detailing');
  });
});

describe('the texture picked', () => {
  it('stays with its design, and comes back only while the design still has it', () => {
    const a = {} as never, b = {} as never;
    let open = a;
    const t = new ChosenTexture(() => open);
    const told: (string | null)[] = [];
    t.onChange(() => told.push(t.now));
    t.set('tex-2');
    open = b;
    t.opened();
    expect([t.now, rememberedRow(a), rememberedRow(b)]).toEqual([null, 'tex-2', null]);
    open = a;
    t.opened();
    expect(t.now).toBeNull();
    t.listed((id) => id === 'tex-2');
    expect(t.now).toBe('tex-2');
    t.listed(() => false);
    expect([t.now, rememberedRow(a)]).toEqual([null, null]);
    expect(told).toEqual(['tex-2', null, 'tex-2', null]);
  });
});

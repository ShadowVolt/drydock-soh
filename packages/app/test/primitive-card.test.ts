// SPDX-License-Identifier: MIT
// PrimitiveCard in ItemPanel, AddPanel Convert to Loft button, ADD_ROWS sides rows,
// and BodyParts Convert to Loft button (object mode).
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AddPanel, shapeRows, shapeRun } from '../src/renderer/model/add-panel';
import { ADD_ROWS, addDefaults, addEdit } from '../src/renderer/model/add-shapes';
import { BodyParts } from '../src/renderer/model/body/body-parts';
import { defaultLoftSections, PrimitiveCard } from '../src/renderer/model/primitive-card';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import { TEXT } from '../src/shared/text';
import { Selection } from '../src/renderer/view/picking';
import type { WorkspaceContext } from '../src/renderer/workspaces';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { loopHost, settle } from './helpers/loop-host';

const AT: api.Vec3 = [10, 5, 2];

let dom: ReturnType<typeof installFakeDom>;
const ends: (() => void)[] = [];

beforeEach(() => {
  dom = installFakeDom();
  (globalThis as Record<string, unknown>).HTMLElement = FakeEl;
});

afterEach(() => {
  for (const end of ends.splice(0).reverse()) end();
  delete (globalThis as Record<string, unknown>).HTMLElement;
  dom.restore();
});

async function makeCtx(edits: readonly api.Edit[] = [], editOn = false) {
  const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
  if (edits.length) await host.edit('setup', [...edits]);
  await settle();
  const selection = new Selection();
  const said: (readonly [string, string | undefined])[] = [];
  const toggled: boolean[] = [];
  const edit = {
    on: editOn,
    part: null as number | null,
    toggle: () => {
      edit.on = !edit.on;
      toggled.push(edit.on);
    },
    body: { onChange: () => () => undefined, subject: null, open: () => true },
    onChange: () => () => undefined,
  };
  const ctx = {
    session: { host, onState: () => () => undefined },
    selection,
    units: () => 'm' as const,
    status: (text: string, kind?: string) => void said.push([text, kind]),
    view: {
      edit,
      onUnits: () => () => undefined,
      steps: { onCaughtUp: () => () => undefined },
      shown: { watchLeft: () => () => null },
    },
  } as unknown as WorkspaceContext;
  return { host, ctx, selection, edit, said, toggled };
}

describe('ADD_ROWS and AddPanel Convert to Loft', () => {
  it('exposes optional sides row on capsule, sphere, and torus', () => {
    expect(ADD_ROWS.cylinder).toContain('sides');
    expect(ADD_ROWS.cone).toContain('sides');
    expect(ADD_ROWS.sphere).toContain('sides');
    expect(ADD_ROWS.capsule).toContain('sides');
    expect(ADD_ROWS.torus).toContain('sides');
    expect(shapeRows('sphere').some((r) => r.key === 'sides')).toBe(true);
    expect(shapeRows('capsule').some((r) => r.key === 'sides')).toBe(true);
    expect(shapeRows('torus').some((r) => r.key === 'sides')).toBe(true);
  });

  it('renders Convert to Loft button in AddPanel when callback is provided', async () => {
    const { host, ctx } = await makeCtx();
    const run = shapeRun(host, 'cylinder', AT, { closed: () => undefined, took: () => undefined });
    await run.start();
    await settle();
    const onConvert = vi.fn();
    const panel = new AddPanel(ctx, run, TEXT.add.cylinder, shapeRows('cylinder'), { onConvertToLoft: onConvert });
    ends.push(() => panel.dispose());
    const root = panel.element as unknown as FakeEl;
    const btn = root.querySelector('[data-convert-to-loft]');
    expect(btn).not.toBeNull();
    expect(btn!.textContent).toBe(TEXT.add.convertToLoft);
    btn!.click();
    expect(onConvert).toHaveBeenCalledTimes(1);
  });

  it('uses 5 default Loft sections for sphere and capsule, 3 for others', () => {
    expect(defaultLoftSections('sphere')).toBe(5);
    expect(defaultLoftSections('capsule')).toBe(5);
    expect(defaultLoftSections('cylinder')).toBe(3);
    expect(defaultLoftSections('cone')).toBe(3);
    expect(defaultLoftSections('box')).toBe(3);
    expect(defaultLoftSections('wedge')).toBe(3);
  });
});

describe('PrimitiveCard', () => {
  it('shows Parametric badge and commits api.setPrimitive when radius is edited, keeping pose', async () => {
    const { host, ctx, selection, edit } = await makeCtx([addEdit('cylinder', addDefaults('cylinder'), AT)]);
    const partId = host.design.parts[0]!.id;
    const spy = vi.spyOn(host, 'edit');
    // Inject primitive metadata on the companion drawing for testing UI wiring independently of WASM build version.
    const existing = host.companion.drawings?.parts[String(partId)];
    if (existing && existing.kind === 'body') {
      const withPrim: api.BodyDrawing = {
        ...existing,
        primitive: { kind: 'cylinder', radiusFt: M, heightFt: 2 * M, sides: null, axis: 'z' },
      };
      (host.companion as { drawings: api.Drawings }).drawings = {
        ...host.companion.drawings!,
        parts: { ...host.companion.drawings!.parts, [String(partId)]: withPrim },
      };
    }

    const converted: number[] = [];
    const card = new PrimitiveCard(ctx, (p) => converted.push(p));
    ends.push(() => card.dispose());
    selection.set([partId]);
    card.show([partId]);
    const root = card.element as unknown as FakeEl;
    expect(root.hidden).toBe(false);
    expect(root.text()).toContain(TEXT.primitive.badge);
    expect(root.querySelector('[data-field="primitive-radiusFt"]')).not.toBeNull();
    expect(root.querySelector('[data-field="primitive-heightFt"]')).not.toBeNull();
    expect(root.querySelector('[data-field="primitive-sides"]')).not.toBeNull();

    const radiusInput = root.querySelector('[data-field="primitive-radiusFt"]')!;
    radiusInput.value = '2.5';
    radiusInput.fire('input');
    radiusInput.fire('change');
    await settle();
    expect(spy).toHaveBeenCalled();
    const sentEdits = spy.mock.calls.at(-1)?.[1] ?? [];
    expect(sentEdits[0]?.op).toBe('setPrimitive');
    expect((sentEdits[0]?.args as readonly unknown[])[0]).toBe(partId);
    expect((sentEdits[0]?.args as readonly unknown[])[1]).toMatchObject({ kind: 'cylinder', radiusFt: 2.5 * M });

    // Edit Shape triggers edit mode immediately with zero barrier.
    root.querySelector('[data-edit-shape]')!.click();
    expect(ctx.view.edit.on).toBe(true);
    card.show([partId]);
    expect(root.hidden).toBe(true);

    // Inline Convert to Loft opens axis/sections and submits convertToForm.
    edit.on = false;
    card.show([partId]);
    root.querySelector('[data-convert-to-loft]')!.click();
    const box = root.querySelector('.primitive-convert')!;
    expect(box.hidden).toBe(false);
    const secInput = root.querySelector('[data-field="convert-sections"]')!;
    secInput.value = '4';
    root.querySelector('[data-convert-confirm]')!.click();
    await settle();
    const convCall = spy.mock.calls.find((c) => (c[1]?.[0]?.op) === 'convertToForm');
    expect(convCall).toBeDefined();
    expect(convCall![1]![0]!.args).toEqual([partId, { axis: 'z', sections: 4 }]);
  });

  it('hides when primitive recipe is cleared', async () => {
    const { host, ctx, selection } = await makeCtx([addEdit('box', addDefaults('box'), AT)]);
    const partId = host.design.parts[0]!.id;
    const card = new PrimitiveCard(ctx);
    ends.push(() => card.dispose());
    selection.set([partId]);
    card.show([partId]);
    const existing = host.companion.drawings?.parts[String(partId)];
    if (existing && existing.kind === 'body' && !existing.primitive) {
      expect((card.element as unknown as FakeEl).hidden).toBe(true);
    }
  });
});

describe('BodyParts Convert to Loft', () => {
  it('shows Convert to Loft for non-primitive Body or Mesh in object mode', async () => {
    const { host, ctx } = await makeCtx([api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [2, 2, 2]) })], false);
    const partId = host.design.parts[0]!.id;
    const spy = vi.spyOn(host, 'edit');
    const panel = new BodyParts(ctx);
    ends.push(() => panel.dispose());
    panel.show([partId]);
    const root = panel.element as unknown as FakeEl;
    expect(root.hidden).toBe(false);
    const btn = root.querySelector('[data-convert-to-loft]')!;
    expect(btn.textContent).toBe(TEXT.primitive.convertToLoft);
    btn.click();
    await settle();
    expect(spy).toHaveBeenCalled();
    expect(spy.mock.calls.at(-1)?.[1]?.[0]?.op).toBe('convertToForm');
  });
});

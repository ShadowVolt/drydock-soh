// SPDX-License-Identifier: MIT
// The sheet forms and the open texture's card on a ship that was never edited in Drydock: they read the list as the palette
// shows it, not the notes (surface/sheets/sheets-panel.ts, texture-card.ts).
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { blocks, boxes, onSlot, pictured } from '../../../tools/test/designs';
import { TEXT } from '../src/shared/text';
import { SheetForms } from '../src/renderer/surface/sheets/sheets-panel';
import { TextureCard } from '../src/renderer/surface/sheets/texture-card';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { rigHost, rigOpen } from './helpers/uv-rig';

vi.mock('../src/renderer/icons', () => ({ icon: () => new FakeEl('svg') }));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => (dom = installFakeDom()));
afterEach(() => dom.restore());

/** A box that shows a picture on slot 2, with nothing in Drydock's notes, and that picture open. */
function world() {
  const { d } = pictured(onSlot(boxes(1), 1, 2), blocks(3, 64, 128));
  const host = rigHost(d, api.EMPTY_COMPANION);
  const texture = api.surfaceOf(d, api.EMPTY_COMPANION).textures.find((x) => x.place?.slot === 2)!;
  const said: string[] = [];
  const { open, sheets } = rigOpen(host, texture.id, { status: (x: string) => void said.push(x) });
  const forms = new SheetForms(sheets, new FakeEl('div') as never), card = new TextureCard(sheets, open);
  const el = card.element as unknown as FakeEl, form = forms.element as unknown as FakeEl;
  return { host, name: texture.name, id: texture.id, said, forms, el, form, card, button: (text: string) => el.querySelectorAll('button').find((b) => b.textContent === text)! };
}

describe('a ship without notes', () => {
  it('has the picked texture on its card, with what can be done with it', () => {
    const w = world(), t = TEXT.surface.column.texture;
    expect(w.host.companion.surface).toBeUndefined();
    expect(w.el.querySelector('.is')!.textContent).toBe(w.name);
    expect(w.button(t.use).disabled).toBe(false);
    expect(w.button(t.startLayers).disabled).toBe(false);
  });

  it('says what lettering needs there, and offers the picture for a strip', () => {
    const w = world();
    w.forms.newText();
    expect(w.said.at(-1)).toBe(TEXT.surface.sheets.layersFirst);
    expect(w.form.querySelector('.sh-form')).toBeNull();
    w.forms.newTrim();
    const pictures = w.form.querySelectorAll('select').find((s) => s.dataset.key?.startsWith('pic-'))!;
    expect(pictures.querySelectorAll('option').map((o) => o.textContent)).toContain(w.name);
    w.forms.dispose();
  });

  it('gets a design color by New, gray and by the next free name', async () => {
    const w = world();
    w.forms.newColor();
    await new Promise((r) => setTimeout(r, 0));
    const name = TEXT.surface.sheets.colors.name(1);
    expect(w.host.sent).toEqual([{ label: TEXT.surface.sheets.colors.setStep(name), edits: [api.setDesignColors({ [name]: [128, 128, 128] }, { repaint: false })] }]);
  });
});

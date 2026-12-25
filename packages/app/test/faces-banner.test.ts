// SPDX-License-Identifier: MIT
// The line for joined faces that came apart: what it counts, and that a part's other states are offered no join.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { facesBanner } from '../src/renderer/faces-banner';
import { TEXT } from '../src/shared/text';

class El {
  hidden = false;
  textContent = '';
  title = '';
  addEventListener(): void {}
}

describe('the line for joined faces that came apart', () => {
  it('counts every face and part, offers no join where none can be made, and goes once the list is empty', () => {
    const el = { bar: new El(), text: new El(), join: new El(), close: new El() };
    let apart = [{ part: 7, state: 1, faces: 2 }, { part: 7, state: 2, faces: 1 }], render = (): void => undefined;
    facesBanner(el as never, {
      get facesApart() { return apart; },
      dismissFacesApart: () => undefined,
      onState: (fn: () => void) => ((render = fn), () => undefined),
      host: { design: api.newDesign('spacecraft', 'x') },
    } as never, () => undefined);
    expect([el.bar.hidden, el.join.hidden, el.text.textContent]).toEqual([false, true, TEXT.faces.apart(3, 1)]);
    apart = [];
    render();
    expect(el.bar.hidden).toBe(true);
  });
});

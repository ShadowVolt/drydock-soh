// SPDX-License-Identifier: MIT
// The bar for a texture file another program changed (Surface C Task 18A): one file at a time, its answers, how many wait.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { outsideBanner } from '../src/renderer/outside-banner';
import { outsideWords, type OutsideEdit } from '../src/renderer/outside-edits';
import { TEXT } from '../src/shared/text';
import { plated } from './helpers/paint';

const t = TEXT.surface.paint.outside;
/** As much of an element as the bar uses. */
class El {
  hidden = false;
  textContent = '';
  type = '';
  dataset: Record<string, string> = {};
  children: El[] = [];
  private click: (() => void) | null = null;
  replaceChildren(...c: El[]): void { this.children = c; }
  addEventListener(_e: string, fn: () => void): void { this.click = fn; }
  press(): void { this.click!(); }
}

describe('the bar for a file another program changed', () => {
  it('shows the first, its answers and how many more; stays as it is while nothing changes; goes once answered', async () => {
    const was = globalThis.document;
    globalThis.document = { createElement: () => new El() } as never;
    try {
      const { companion } = api.readCompanion(plated().text);
      const texture = companion.surface!.textures.at(-1)!.id;
      const one: OutsideEdit = { texture, layer: null, file: 'textures/plate.png', why: 'conflict', because: 'part' };
      const two: OutsideEdit = { texture, layer: null, file: 'textures/else.png', why: 'unreadable', reason: t.why.large };
      let list: OutsideEdit[] = [one, two], render = (): void => undefined;
      const answered: unknown[] = [], problems: string[] = [];
      const el = { bar: new El(), text: new El(), buttons: new El() };
      outsideBanner(el as never, {
        outsideEdits: () => list, onOutsideEdits: (fn: () => void) => ((render = fn), () => undefined), onState: () => () => undefined, host: { companion },
        answerOutsideEdit: async (e: OutsideEdit, a: string) => (answered.push([e.file, a]), e === two ? 'still not' : null),
      } as never, (x) => problems.push(x));
      expect(el.text.textContent).toBe(`${t.part('textures/plate.png', 'Plate')} (${t.more(1)})`);
      expect(el.buttons.children.map((b) => [b.dataset.answer, b.textContent])).toEqual([['use', t.use], ['keep', t.keep]]);
      const buttons = el.buttons.children;
      render();
      expect(el.buttons.children).toBe(buttons);
      buttons[1]!.press();
      list = [two];
      render();
      expect(el.text.textContent).toBe(outsideWords(two, companion).text);
      expect(el.buttons.children.map((b) => b.textContent)).toEqual([t.again, t.dismiss]);
      el.buttons.children[0]!.press();
      await Promise.resolve();
      await Promise.resolve();
      expect([answered, problems]).toEqual([[['textures/plate.png', 'keep'], ['textures/else.png', 'use']], ['still not']]);
      list = [];
      render();
      expect(el.bar.hidden).toBe(true);
    } finally {
      globalThis.document = was;
    }
  });
});

// SPDX-License-Identifier: MIT
// The bar over the workspace for a texture file another program changed that the user has to answer about (Surface C Task
// 18A): what happened and the answers, one file at a time, with how many more wait. It stays until it is answered and
// blocks nothing meanwhile, like the bar for the design's own file (app.ts). It shows in every tab. On the Surface tab the
// rows of the textures and layers are marked too (surface/paint/), in a few words each, and say and answer the same.
import { TEXT } from '../shared/text';
import type { DocumentSession } from './document';
import { outsideWords, sayAnswer } from './outside-edits';

export function outsideBanner(
  el: { bar: HTMLElement; text: HTMLElement; buttons: HTMLElement },
  session: Pick<DocumentSession, 'outsideEdits' | 'onOutsideEdits' | 'answerOutsideEdit' | 'onState' | 'host'>,
  problem: (text: string) => void,
): void {
  let shown = '';
  const render = (): void => {
    const list = session.outsideEdits();
    const e = list[0];
    el.bar.hidden = e === undefined;
    if (!e) {
      shown = '';
      return;
    }
    const w = outsideWords(e, session.host.companion);
    const more = list.length > 1 ? ` (${TEXT.surface.paint.outside.more(list.length - 1)})` : '';
    const key = JSON.stringify([e, w, more]);
    // The state changes at every step: the buttons stay as they are, focus and all, while they say the same.
    if (key === shown) return;
    shown = key;
    el.text.textContent = w.text + more;
    el.buttons.replaceChildren(...w.answers.map(({ id, label }) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.textContent = label;
      b.dataset.answer = id;
      b.addEventListener('click', () => {
        void sayAnswer(session.answerOutsideEdit(e, id), problem);
      });
      return b;
    }));
  };
  session.onOutsideEdits(render);
  session.onState(render);
  render();
}

// SPDX-License-Identifier: MIT
// Writing with an input method (shared/composing.ts): its keys reach nothing of the app's.
import { expect, it } from 'vitest';
import { leaveToInputMethod } from '../src/shared/composing';

it('keeps the keys of an input method from the page, and no others', () => {
  const page = new EventTarget();
  leaveToInputMethod(page);
  const heard: string[] = [];
  for (const t of ['keydown', 'keyup']) page.addEventListener(t, (e) => void heard.push(`${t} ${(e as KeyboardEvent).code}`));
  const press = (type: string, o: object): void => void page.dispatchEvent(Object.assign(new Event(type), { isComposing: false, keyCode: 0, ...o }));
  press('keydown', { code: 'Enter', isComposing: true });
  press('keydown', { code: 'Enter', keyCode: 229 });
  press('keyup', { code: 'Enter', isComposing: true });
  expect(heard).toEqual([]);
  press('keydown', { code: 'Enter', keyCode: 13 });
  expect(heard).toEqual(['keydown Enter']);
});

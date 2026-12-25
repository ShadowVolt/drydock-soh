// SPDX-License-Identifier: MIT
// A group of Surface's column (frame/group.ts) whose heading has buttons at its right and words that change: the textures with New
// and Pack, the open texture by its name, the lit strip with the ways to the next one.
import { group } from '../frame/group';

export interface HeadedGroup {
  readonly el: HTMLElement;
  readonly body: HTMLElement;
  open(): void;
  /** Its heading, in words or elements of their own. */
  title(...words: readonly (string | HTMLElement)[]): void;
  /** Where the buttons stand. */
  readonly acts: HTMLElement;
  /** A field to type in, in place of the heading; null puts the heading back. */
  field(f: HTMLElement | null): void;
}

/** `shut`: the set of closed group ids it keeps, as for `group`. */
export function headedGroup(id: string, title: string, shut: Set<string>, ...acts: readonly HTMLElement[]): HeadedGroup {
  const g = group(id, title, shut);
  const head = g.el.querySelector<HTMLElement>('.gh')!, label = head.querySelector<HTMLElement>('span')!;
  const row = document.createElement('div');
  row.className = 'gh-row';
  const box = document.createElement('div');
  box.className = 'gh-acts';
  box.append(...acts);
  head.replaceWith(row);
  row.append(head, box);
  let typing: HTMLElement | null = null;
  return {
    ...g,
    title: (...words) => {
      label.textContent = '';
      label.replaceChildren(...words);
    },
    acts: box,
    field: (f) => {
      typing?.remove();
      typing = f;
      head.hidden = f !== null;
      if (f) row.insertBefore(f, box);
    },
  };
}

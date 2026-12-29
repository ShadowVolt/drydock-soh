// SPDX-License-Identifier: MIT
// Pure label helper for room entrances, shared by joint rows and outliner projections.
import type { LinkView } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';

/** What a way in is called in the list: the room it leads into, else that it is marked, or built with no room behind it. */
export function wayWords(l: Pick<LinkView, 'names' | 'planned'>): string {
  const t = TEXT.interior;
  const into = l.names.find((n) => n !== null);
  return `${into ? t.entrance.into(into) : t.entrance.noRoom}${l.planned ? ` · ${t.roomsList.marked}` : ''}`;
}

// SPDX-License-Identifier: MIT
// Which rows of the card are open: kept while the window is, and the same for every room. In a file of its own, so that whoever leads to a row needs nothing of the card.
import type { CardRowId } from './card-row';

const opened = new Set<CardRowId>(['what']);
let standing: ((id: CardRowId) => void) | null = null;

/** Opens a row of the card and brings it into sight: for whoever leads there from elsewhere. */
export function openCardRow(id: CardRowId): void {
  opened.add(id);
  standing?.(id);
}
/** Whether a row is open. */
export const cardRowOpen = (id: CardRowId): boolean => opened.has(id);
/** Opens a closed row without going to it, and closes an open one. */
export function turnCardRow(id: CardRowId): void {
  if (!opened.delete(id)) opened.add(id);
}
/** The card that stands says how a row is brought into sight; the answer takes that back. */
export function cardStands(reveal: (id: CardRowId) => void): () => void {
  standing = reveal;
  return () => {
    if (standing === reveal) standing = null;
  };
}

// SPDX-License-Identifier: MIT
// What the view draws a palette slot with instead of its stored image (Surface C Task 18B): the Surface tab's Source
// view shows each slot as its layers make it, in full color. The tab sets one while it shows and clears it on leaving,
// so the view's texture source (viewport.ts BrowserTextures) asks it first for each slot. No DOM.
import type * as THREE from 'three';
import type { AlphaKind } from './ship-scene';

export interface SheetOverride {
  /** Slot `slot` as its layers draw it, once that is whole; null shows the slot's stored image (the game's sheet). */
  texture(slot: number): THREE.Texture | null;
  /** What that picture holds (alphaKindOf); null while it isn't drawn. */
  alpha(slot: number): AlphaKind | null;
  /**
   * How many times the picture `texture` answers for slot `slot` has been told to the view: another number means other
   * pixels. A sheet drawn on in place keeps its texture object and image, and may set its own version back while it is
   * half drawn, so a second pane follows this, never the texture's version.
   */
  version?(slot: number): number;
}

let active: SheetOverride | null = null;

/** The override in use, or null. */
export const sheetOverride = (): SheetOverride | null => active;

const drawnFns = new Set<() => void>();

/** Puts `o` in use (null takes it out). */
export function setSheetOverride(o: SheetOverride | null): void {
  active = o;
  sheetDrawn();
}

/** The override drew a slot anew, or what it shows changed (Source or Game): every pane that shows it looks again. */
export function sheetDrawn(): void {
  for (const fn of [...drawnFns]) fn();
}

/** Calls `fn` at each sheetDrawn; answers what stops it. */
export function onSheetDrawn(fn: () => void): () => void {
  drawnFns.add(fn);
  return () => void drawnFns.delete(fn);
}

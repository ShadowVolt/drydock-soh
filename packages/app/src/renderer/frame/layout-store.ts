// SPDX-License-Identifier: MIT
// This page's layout (shared/layout.ts): read once as the page starts, kept here, and saved at each change, so that the next
// design tab starts as this one was left. A change in another tab doesn't move anything under the user's hand here.
import type { EditorLayout } from '../../shared/layout';

export class LayoutStore {
  constructor(private kept: EditorLayout, private readonly save: (l: EditorLayout) => void) {}

  get now(): EditorLayout {
    return this.kept;
  }

  change(part: Partial<EditorLayout>): void {
    this.kept = { ...this.kept, ...part };
    this.save(this.kept);
  }
}

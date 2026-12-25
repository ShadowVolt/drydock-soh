// SPDX-License-Identifier: MIT
// The texture picked in the texture list. The list shows it and Apply uses it, but it isn't the list's: the UV editor, the layer
// commands and the sheet forms work on it too, on whatever tab they run, so it lives as long as the page. Each design keeps
// its own while the window is open; nothing is saved, and a closed design isn't kept alive by it.
import type { DocumentHost } from '../document';

const kept = new WeakMap<DocumentHost, string>();

/** The texture last picked in `host`'s design, or null (another design's is not given). */
export function rememberedRow(host: DocumentHost): string | null {
  return kept.get(host) ?? null;
}

export class ChosenTexture {
  private id: string | null = null;
  /** The design the pick is of. */
  private of: DocumentHost;
  /** The design's last pick, until its list is known to hold it still. */
  private back: string | null;
  private readonly told = new Set<() => void>();

  constructor(private readonly host: () => DocumentHost) {
    this.of = host();
    this.back = rememberedRow(this.of);
  }

  get now(): string | null {
    return this.id;
  }

  /** Whether a texture is picked, or one waits for its list. */
  get held(): boolean {
    return this.id !== null || this.back !== null;
  }

  set(id: string | null): void {
    this.back = null;
    if (id === null) kept.delete(this.of);
    else kept.set(this.of, id);
    this.put(id);
  }

  /** The design's list is known: a texture gone from it is let go, and the one picked when the design was last shown comes back. */
  listed(has: (id: string) => boolean): void {
    if (this.id !== null) {
      if (!has(this.id)) this.set(null);
      return;
    }
    if (this.back === null) return;
    this.set(has(this.back) ? this.back : null);
  }

  /** Another design is open in the window: its textures have the same ids for other pictures, so the pick stays with the old one. */
  opened(): void {
    if (this.host() === this.of) return;
    this.of = this.host();
    this.back = rememberedRow(this.of);
    this.put(null);
  }

  /** Calls `fn` when another texture is picked, or none; answers what stops it. */
  onChange(fn: () => void): () => void {
    this.told.add(fn);
    return () => void this.told.delete(fn);
  }

  private put(id: string | null): void {
    if (id === this.id) return;
    this.id = id;
    for (const fn of [...this.told]) fn();
  }
}

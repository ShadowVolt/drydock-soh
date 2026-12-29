// SPDX-License-Identifier: MIT
// The page's one place for a running tool's options. It belongs to the page and not to a tab: each tab puts it on top of its
// right column when it shows (viewFrame's `column`), and with no tool open it takes no room. One tool is open at a time, whatever
// tab it is of, and it stays through a change of tab until it is done, called off, or another opens.
//
// Prior art: Blender's Adjust Last Operation panel, one for the editor whatever its tab, and its tools, which outlive a
// change of the sidebar's tab.
import { TEXT } from '../../shared/text';
import type { HullToolOp } from '../../shared/hull-tool-list';
import { group } from './group';

/**
 * What the slot can hold: the loft, a hull tool, the adjust-last panel of an Add, of Door › Make Door, of landing gear, of a turret,
 * or of a prop, File › Import's and Export's panels; and the Interior tab's and the Surface tab's tools and forms by their own names.
 */
export type SlotId = 'loft' | HullToolOp | 'add' | 'door' | 'gear' | 'turret' | 'prop' | 'import' | 'export' | 'modMotion' | `interior.${string}` | `surface.${string}`;

/** A tool as the slot has it. */
export interface SlotTool {
  /** Its options. A tool with nothing to choose has none, and the slot stays out of sight. */
  readonly element: HTMLElement | null;
  /** The tool was opened again while open (its key, its menu entry): it takes the pick as it is now. */
  retake?(): void;
  /**
   * Esc: true when the tool took something of its own back and stays open. False, or left out, closes it. 'own': the tool has its Esc
   * by another way (the loft's, in the view), so the slot leaves it alone.
   */
  back?: (() => boolean) | 'own';
  /** The tool is over: it draws nothing more and gives the pointer back. The slot takes its element out. */
  dispose(): void;
}

export interface OpenTool {
  readonly id: SlotId;
  readonly tool: SlotTool;
}

export class ToolSlot {
  /** What a tab places: the group with the options in it. */
  readonly element: HTMLElement;
  private readonly body: HTMLElement;
  private readonly unfold: () => void;
  private open_: (OpenTool & { off(): void }) | null = null;
  private readonly told = new Set<() => void>();
  /** The column the slot stands in, and whether the pointer is in it. */
  private column: HTMLElement | null = null;
  private pointed = false;
  /** What a tool closed in place left: its height with a line of words. */
  private rest: HTMLElement | null = null;
  private readonly entered = (): void => void (this.pointed = true);
  private readonly left = (): void => {
    this.pointed = false;
    this.clearRest();
  };

  constructor() {
    const g = group('tool', TEXT.model.tool);
    this.element = g.el;
    this.element.classList.add('tool-slot');
    this.body = g.body;
    this.unfold = g.open;
  }

  /** The tool open now, or null. */
  get now(): OpenTool | null {
    return this.open_;
  }

  /** Whether `tool` is still the open one: an answer that comes late asks this first. */
  has(tool: SlotTool | null): boolean {
    return tool !== null && this.open_?.tool === tool;
  }

  /**
   * Opens `tool` in place of the one open. `until` is given the call that closes this tool and no other, and answers what stops its
   * listening: what ends the tool besides Esc, its own Done and another tool (edit mode, another design).
   */
  open(id: SlotId, tool: SlotTool, until: (close: () => void) => readonly (() => void)[] = () => []): void {
    this.end();
    if (tool.element) this.body.append(tool.element);
    const offs: (() => void)[] = [];
    this.open_ = { id, tool, off: () => offs.splice(0).forEach((off) => off()) };
    offs.push(...until(() => this.closeOf(tool)));
    this.unfold();
    this.tell();
    this.reveal();
  }

  /** The options on top of a column that is scrolled down come into sight. */
  private reveal(): void {
    this.element.scrollIntoView?.({ block: 'nearest' });
  }

  /** Closes the open tool; with `id`, only that one. True when one was closed. */
  close(id?: SlotId): boolean {
    this.clearRest();
    if (!this.open_ || (id !== undefined && this.open_.id !== id)) return false;
    this.end();
    this.tell();
    return true;
  }

  /** Closes `tool` if it is still the open one. */
  closeOf(tool: SlotTool | null): void {
    if (this.has(tool)) this.close();
  }

  /**
   * Closes `tool` if it is still the open one, as closeOf. With the pointer in the column its height stays, with `words` in it, until
   * the pointer leaves: what the user is aiming at under it doesn't move.
   */
  closeInPlace(tool: SlotTool | null, words: string): void {
    if (!this.has(tool)) return;
    const height = tool?.element?.offsetHeight ?? 0;
    this.close();
    if (!this.pointed || height === 0) return;
    const p = document.createElement('p');
    p.className = 'slot-rest';
    p.dataset.role = 'slot-rest';
    p.style.minHeight = `${height}px`;
    p.textContent = words;
    this.rest = p;
    this.body.append(p);
  }

  /** `id` was asked for while it is open: it takes the pick as it is now and its options are unfolded. False when it isn't open. */
  again(id: SlotId): boolean {
    if (this.open_?.id !== id) return false;
    this.open_.tool.retake?.();
    this.unfold();
    this.reveal();
    return true;
  }

  /** Esc: the open tool takes a step back, or closes. False when none is open, or it has its Esc by another way. */
  back(): boolean {
    const tool = this.open_?.tool;
    if (!tool || tool.back === 'own') return false;
    if (tool.back?.()) return true;
    return this.close();
  }

  /** Puts the slot on top of `column`, under its title when it has one. */
  place(column: HTMLElement): void {
    if (this.column !== column) {
      this.column?.removeEventListener('pointerenter', this.entered);
      this.column?.removeEventListener('pointerleave', this.left);
      this.left();
      this.column = column;
      column.addEventListener('pointerenter', this.entered);
      column.addEventListener('pointerleave', this.left);
    }
    const first = column.firstElementChild;
    if (first?.classList.contains('ph') || first?.classList.contains('head')) first.after(this.element);
    else column.prepend(this.element);
  }

  /** Calls `fn` after a tool opened, closed or gave way to another; answers what stops it. */
  onChange(fn: () => void): () => void {
    this.told.add(fn);
    return () => void this.told.delete(fn);
  }

  /** Whether the words of a tool closed in place stand there. */
  get resting(): boolean {
    return this.rest !== null;
  }
  /** Takes away what a tool closed in place left. */
  clearRest(): void {
    this.rest?.remove();
    this.rest = null;
  }
  private end(): void {
    this.clearRest();
    const was = this.open_;
    if (!was) return;
    this.open_ = null;
    was.off();
    was.tool.dispose();
    was.tool.element?.remove();
  }
  private tell(): void {
    for (const fn of [...this.told]) fn();
  }
}

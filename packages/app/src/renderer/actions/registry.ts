// SPDX-License-Identifier: MIT
// The page's one list of what each action does: every action registers its run, and whether it can run now, once, and
// the keys, the app menu's commands, the right-click menu, the tool menu and the shelf all reach it by its id. Which
// key layers are live at a moment (keyContexts) decides what a key press asks the keymap for.
//
// Prior art: Blender's operators (an id, a poll that says whether it can run, an exec), reached the same way from the
// keymap, the menus, the buttons and F3; the command pattern behind VS Code's command palette.
import type { ActionId, KeyContext } from '../../shared/keys';

/** Whether an action can run now: true, or a sentence saying why not, in TEXT's words. */
export type Availability = true | string;

export interface ActionHandler {
  /** Whether it takes the action now; one that doesn't leaves it to the handler registered before it. Left out: always. */
  takes?(): boolean;
  /** Whether it can run now; left out: always. */
  available?(): Availability;
  /** Runs it; `at` is where a menu it opens goes (the place the right-click menu opened), else the pointer. */
  run(at?: readonly [number, number]): void | Promise<void>;
  /** View-only actions that may run mid-drag (Task 12's display toggles). */
  whileBusy?: true;
  /** Edit › Repeat Last (Shift+R) may run it again: a run of it that goes ahead makes it the registry's lastRepeatable. */
  repeatable?: true;
  /** How Repeat Last runs it, when not as `run` does: with the choice its menu took last time (Mesh › Separate's). */
  again?(): void | Promise<void>;
}

type Mode = 'object' | 'edit';

interface Entry {
  readonly id: ActionId;
  readonly mode: Mode | undefined;
  readonly h: ActionHandler;
}

/**
 * The window's actions by id. A handler registered for a mode wins in that mode over one with no mode; a later
 * registration for the same id and mode shadows the earlier until its dispose runs (a workspace's mount and unmount).
 */
export class ActionRegistry {
  private readonly entries: Entry[] = [];
  private readonly listeners = new Set<() => void>();
  private queued = false;
  /**
   * The repeatable action whose run went ahead last, for Edit › Repeat Last (actions/repeat.ts); a confirmed move, turn
   * or resize of parts sets it back to null, as it comes after.
   */
  lastRepeatable: ActionId | null = null;

  constructor(private readonly deps: { status(text: string): void; busy(): boolean }) {}

  /** Registers `h` for `id`, in `mode` only when given. The answer takes it out again (once). */
  register(id: ActionId, h: ActionHandler, mode?: Mode): () => void {
    const e: Entry = { id, mode, h };
    this.entries.push(e);
    this.changed();
    return () => {
      const i = this.entries.indexOf(e);
      if (i < 0) return;
      this.entries.splice(i, 1);
      this.changed();
    };
  }

  /** The handler `id` has in `mode`: the latest for that mode, else the latest with no mode. */
  private find(id: ActionId, mode: Mode): Entry | undefined {
    let any: Entry | undefined;
    for (let i = this.entries.length - 1; i >= 0; i--) {
      const e = this.entries[i]!;
      if (e.id !== id || e.h.takes?.() === false) continue;
      if (e.mode === mode) return e;
      if (e.mode === undefined && any === undefined) any = e;
    }
    return any;
  }

  /** Whether `id` can run in `mode` now; null when nothing is registered for it there. */
  available(id: ActionId, mode: Mode): Availability | null {
    const e = this.find(id, mode);
    if (!e) return null;
    return e.h.available ? e.h.available() : true;
  }

  /** Whether `id`'s handler in `mode` may be repeated (Edit › Repeat Last); false when nothing is registered there. */
  repeatable(id: ActionId, mode: Mode): boolean {
    return this.find(id, mode)?.h.repeatable === true;
  }

  /**
   * Runs `id` in `mode`. False when nothing is registered for it, while a move, turn or resize runs (unless the handler
   * says whileBusy), or when it can't run now, in which case the status bar says why. A run that fails says why too.
   * `again`: Repeat Last runs it, through the handler's `again` when it has one.
   */
  run(id: ActionId, mode: Mode, at?: readonly [number, number], again = false): boolean {
    const e = this.find(id, mode);
    if (!e) return false;
    if (!e.h.whileBusy && this.deps.busy()) return false; // nothing cuts into a move, turn or resize
    const can = e.h.available ? e.h.available() : true;
    if (can !== true) {
      this.deps.status(can);
      return false;
    }
    if (e.h.repeatable) this.lastRepeatable = id;
    const done = again && e.h.again ? e.h.again() : e.h.run(at);
    if (done instanceof Promise) done.catch((err: unknown) => this.deps.status(err instanceof Error ? err.message : String(err)));
    return true;
  }

  /** Every id with a handler, once each, in the order first registered. */
  registered(): ActionId[] {
    return [...new Set(this.entries.map((e) => e.id))];
  }

  /** Calls `fn` after registrations and disposes: once for each batch of them made in one go (a mount, the page's start). */
  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  private changed(): void {
    if (this.queued) return;
    this.queued = true;
    queueMicrotask(() => {
      this.queued = false;
      for (const fn of [...this.listeners]) fn();
    });
  }
}

/**
 * The key layers live now, in the order a key press asks them: Preview (`previewing`) alone, a running walk (`walking`) alone, a running move, turn
 * or resize alone, or the open tool menu alone; a key typed into a text field (`field`) the window's alone; otherwise
 * the loft's (while it is open), or an open tool's own (`tool`, the knife's), over the view's mode over the window's.
 */
export function keyContexts(s: { previewing?: boolean; walking?: boolean; transforming: boolean; toolMenu: boolean; loft: boolean; tool?: KeyContext | null; mode: Mode; field?: boolean }): KeyContext[] {
  if (s.previewing) return ['preview'];
  if (s.walking) return ['walk'];
  if (s.transforming) return ['transform'];
  if (s.toolMenu) return ['toolMenu'];
  if (s.field) return ['window'];
  if (s.tool) return [s.tool, s.mode, 'window'];
  return s.loft ? ['loft', s.mode, 'window'] : [s.mode, 'window'];
}

/**
 * Whether action `a` still runs from a key typed into a text field: the app's File, Edit and Help commands. The rest
 * (the view, the selection, the pick, the tools) leave the key to the field, as Blender sends every key to a field
 * being edited.
 */
export function runsFromField(a: ActionId): boolean {
  return /^(?:file|edit|help)\./.test(a);
}

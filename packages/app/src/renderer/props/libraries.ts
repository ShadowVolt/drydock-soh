// SPDX-License-Identifier: MIT
// The page's prop libraries (prop library plan, Tasks 12-13): the libraries the open design's placed props come from,
// read through main when the design opens, when a library is saved in any tab of any window, and on Reload Library;
// each placed prop's status from the last read; and the update itself, one "Update Props" step (core's updateProps)
// when a prop is out of date. A save notice reads only the refs of that library and updates only the props whose
// library content changed since this tab last read it, so an update the user undid stays undone until the next open
// or Reload. The update waits while a move, turn, scale or tool drag runs, or while edit mode is on a part it would
// change. A library missing, outside the folders the tab reads, another library or unreadable is said once per open or
// Reload, and once more only when that changes; its props keep their last known parts. Relocate picks the file through
// main (which answers its ref and the library id read there) and moves the ref as one step, then reads again. Notes
// for a tab the window doesn't show wait until it is shown. The Object and File menus read menu() for the prop menu
// state (shared/prop-menu.ts), and onStatus says when that, or a status, may have changed.
//
// Prior art: Blender's reload of linked libraries when a file opens, File › External Data › Reload and Relocate, and
// its Outliner's missing-library mark; Unity's prefab refresh after the asset is saved.
import * as api from '@drydock-soh/core/api';
import { libraryFrom } from '../../shared/design-bytes';
import type { DrydockBridge, LibraryRead } from '../../shared/ipc';
import { TEXT } from '../../shared/text';
import type { MessageKind, StatusFn } from '../status-message';
import { bareMessage, reportRefusal } from '../workspaces';
import type { DocumentHost } from '../worker-host';
import { noAnswer } from '../core-log';

/** What the prop menu state reads from the page's libraries, and when to read it again. */
export interface LibraryMenuSource {
  /**
   * The prop menu state's window fields (shared/prop-menu.ts propMenuState's `libs`), and whether the open design has
   * placed props (`anyPlaced`), which the menus take from here outside object mode so they don't read the document.
   */
  menu(): { project: boolean; relocatable: boolean; anyPlaced?: boolean };
  /** Calls `fn` each time what menu() gives may have changed; returns the call that stops it. */
  onStatus(fn: () => void): () => void;
  /** A placed prop's standing from the last reads (the Outliner's and the status line's source); left out, 'current'. */
  status?(placed: string): PlacedStatus;
}

/**
 * A placed prop's standing: core's PropStatus, plus the three a read can give that core has no word for: 'outside' (the
 * ref leads out of the folders this tab reads libraries from), 'unreadable' (the file is there but can't be read) and
 * 'noProject' (the design has no folder yet, nor its window a project, so no ref can be read; Relocate can't help).
 */
export type PlacedStatus = api.PropStatus | 'outside' | 'unreadable' | 'noProject';

/** The host the libraries read and update: the page's open design. */
export type LibraryHost = Pick<DocumentHost, 'design' | 'companion' | 'edit' | 'companionEdit' | 'onChange' | 'lastStepVersion'>;

/** What the page lends its libraries. */
export interface PropLibrariesDeps {
  /** Whether the window has a project folder, as the project list last read it. */
  project(): boolean;
  /** The design open in the tab now. */
  host(): LibraryHost;
  /** Reads the library at `ref` from the design's folder (main's readLibrary). */
  read(ref: string): Promise<LibraryRead>;
  /** Relocate's pick: the open dialog, then the picked library's ref and its id (main's relocateLibrary). */
  pick(): ReturnType<DrydockBridge['relocateLibrary']>;
  /** The status line. */
  status: StatusFn;
  /**
   * True while a move, turn, scale or tool drag runs, or while edit mode is on one of `parts` (the parts of the placed
   * props an update would change); `idle` calls back each time that may have ended.
   */
  busy(parts: readonly number[]): boolean;
  idle(fn: () => void): () => void;
  /** Whether the window shows this tab; left out, always. Notes for a hidden tab wait for tabShown(). */
  shown?(): boolean;
}

/** One ref's last read: the library as read, with its id and its props' fingerprints, or why it couldn't be read. */
type RefRead =
  | { readonly ok: true; readonly lib: api.LibraryInput; readonly id: string | null; readonly prints: Readonly<Record<string, string>> }
  | { readonly ok: false; readonly reason: Exclude<LibraryRead, { ok: true }>['reason']; readonly detail?: string };

/** The ref states Relocate fixes: no file there, outside the folders this tab reads, or another library. */
const RELOCATABLE: ReadonlySet<PlacedStatus> = new Set(['missing', 'outside', 'otherLibrary']);

export class PropLibraries implements LibraryMenuSource {
  private readonly listeners = new Set<() => void>();
  /** The host the reads below are of; another design opened starts afresh. */
  private forHost: LibraryHost | null = null;
  private offHost: () => void = () => undefined;
  /** The last read of each ref, by ref key and the path read, so an undone Relocate finds the old path's read again. */
  private readonly reads = new Map<string, RefRead>();
  /** Each ref's props' fingerprints as this tab last read its own library, by ref key: what a save notice compares. */
  private readonly prints = new Map<string, Readonly<Record<string, string>>>();
  /** Each ref's library state as last said, by ref key: a save notice says a problem only when it changed. */
  private readonly saidState = new Map<string, string>();
  /** Statuses worked out for one companion. */
  private memo: { c: api.Companion; byPlaced: Map<string, PlacedStatus> } | null = null;
  /** Whether a companion has placed props, for menu(). */
  private placedMemo: { c: api.Companion; any: boolean } | null = null;
  /** Notes for a hidden tab, said when it is shown. */
  private held: { text: string; kind: MessageKind } | null = null;
  /** Refreshes and relocations run one after another. */
  private tail: Promise<void> = Promise.resolve();

  constructor(private readonly d: PropLibrariesDeps) {}

  menu(): { project: boolean; relocatable: boolean; anyPlaced: boolean } {
    return { project: this.d.project(), relocatable: this.relocatableRefs().length > 0, anyPlaced: this.anyPlaced() };
  }

  /** Whether the open design has placed props, as of the last step: worked out once per companion. */
  private anyPlaced(): boolean {
    const c = this.d.host().companion;
    if (this.placedMemo?.c !== c) this.placedMemo = { c, any: Object.keys(api.placedPropsOf(c).placed).length > 0 };
    return this.placedMemo.any;
  }

  onStatus(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  /** The project folder may have changed (opened, closed, read again): the listeners hear it. */
  projectChanged(): void {
    this.tell();
  }

  /**
   * 'open' and 'reload': reads every library the design's companion names, then one updateProps step when any prop is
   * out of date. 'saved': only the refs whose library id is `libraryId`, and only the props whose fingerprints changed
   * since this tab last read that library, so an undone update stays undone. Waits while busy. Notes name each prop
   * changed and each library that can't be read.
   */
  refresh(why: 'open' | 'reload'): Promise<void>;
  refresh(why: 'saved', libraryId: string): Promise<void>;
  refresh(why: 'open' | 'reload' | 'saved', libraryId?: string): Promise<void> {
    return this.queued(() => this.run(why, libraryId));
  }

  /** By placed prop key, from the last read: the Outliner's and the status line's source. 'current' before any read. */
  status(placed: string): PlacedStatus {
    return this.statuses().get(placed) ?? 'current';
  }

  /**
   * Relocate: the bridge's pick, then relocateLibrary for ref `libraryKey` as one step ("Relocate Library", refused in
   * core's words for another library), then refresh('reload'). Cancel changes nothing.
   */
  relocate(libraryKey: string): Promise<void> {
    return this.queued(async () => {
      const host = this.d.host();
      const picked = await this.d.pick();
      if (!picked.ok) {
        if (picked.reason === 'cancelled') return;
        const words = picked.reason === 'notLibrary' ? TEXT.props.relocateNotLibrary : picked.reason === 'noProject' ? TEXT.props.why.noProject : picked.reason;
        return this.say(words, 'problem');
      }
      if (this.d.host() !== host) return;
      try {
        await host.companionEdit(api.relocateLibrary(libraryKey, picked.ref, picked.id));
      } catch (err) {
        reportRefusal(err, (text, kind) => this.say(text, kind ?? 'problem'));
        return;
      }
      await this.run('reload');
    });
  }

  /**
   * Relocate Library…: the first ref Relocate can fix (missing, outside, another library); with several, the status
   * line names them first. Nothing when every library was found.
   */
  relocateFirst(): Promise<void> {
    const keys = this.relocatableRefs();
    if (!keys.length) {
      this.say(TEXT.props.nothingToRelocate, 'problem');
      return Promise.resolve();
    }
    if (keys.length > 1) {
      const refs = api.placedPropsOf(this.d.host().companion).libraries;
      this.say(TEXT.props.relocateSeveral(keys.map((k) => refs[k]!.path)), 'note');
    }
    return this.relocate(keys[0]!);
  }

  /** The page's core was started again: the libraries read before went with the old one, so they are read again, with nothing said. */
  viewBack(): void {
    this.reads.clear();
    this.reading.clear();
    this.memo = null;
    this.placedMemo = null;
    this.tell();
    if (this.forHost && this.forHost === this.d.host()) this.readUnread(this.forHost);
  }

  /** The window shows this tab now: notes held while it was hidden are said. */
  tabShown(): void {
    const h = this.held;
    if (h === null) return;
    this.held = null;
    this.d.status(h.text, h.kind);
  }

  // ------------------------------------------------------------------ inside

  private queued(fn: () => Promise<void>): Promise<void> {
    const run = this.tail.then(fn);
    this.tail = run.catch((err: unknown) => console.error('the prop libraries could not be read', err));
    return run;
  }

  /** The listeners hear that menu() or a status may have changed. */
  private tell(): void {
    for (const fn of [...this.listeners]) fn();
  }

  /** Says `text`, or keeps it for when the tab is shown. */
  private say(text: string, kind: MessageKind): void {
    if (this.d.shown?.() === false) {
      const h = this.held;
      this.held = h === null ? { text, kind } : { text: `${h.text} ${text}`, kind: graver(h.kind, kind) };
      return;
    }
    this.d.status(text, kind);
  }

  /** Follows host `h`: another design forgets the reads of the last one, and each step may change a status. */
  private follow(h: LibraryHost): void {
    if (this.forHost === h) return;
    this.offHost();
    this.forHost = h;
    this.reads.clear();
    this.prints.clear();
    this.saidState.clear();
    this.memo = null;
    this.offHost = h.onChange(() => {
      this.tell();
      this.readUnread(h);
    });
  }

  /** Reads now in flight for refs with no read at their path yet, by read key. */
  private readonly reading = new Set<string>();

  /**
   * Reads each ref of host `h` with no read at its path yet (a Save As into another folder rebased it): the read only,
   * so its status and Relocate show what is there, with no update step and no note. The next open, Reload or save of
   * the library updates as usual.
   */
  private readUnread(h: LibraryHost): void {
    const refs = api.placedPropsOf(h.companion).libraries;
    const want = Object.entries(refs).filter(([k, r]) => !this.reads.has(this.readKey(k, r.path)) && !this.reading.has(this.readKey(k, r.path)));
    if (!want.length) return;
    for (const [k, r] of want) this.reading.add(this.readKey(k, r.path));
    void this.queued(async () => {
      for (const [k, r] of want) {
        const at = this.readKey(k, r.path);
        const read = await this.readRef(r.path);
        this.reading.delete(at);
        if (this.forHost !== h || this.d.host() !== h) return;
        if (!this.reads.has(at)) this.reads.set(at, read);
      }
      this.memo = null;
      this.tell();
    });
  }

  private readKey = (key: string, path: string): string => `${key}\n${path}`;

  /** The refs of the open design Relocate can fix, by key in the companion's order. */
  private relocatableRefs(): string[] {
    const h = this.d.host();
    if (this.forHost !== h) return [];
    const refs = api.placedPropsOf(h.companion).libraries;
    return Object.keys(refs).filter((k) => {
      const r = this.reads.get(this.readKey(k, refs[k]!.path));
      return r !== undefined && RELOCATABLE.has(refStatus(r, refs[k]!));
    });
  }

  /** Each placed prop's status in the open design's companion, from the last reads. */
  private statuses(): Map<string, PlacedStatus> {
    const h = this.d.host();
    const c = h.companion;
    if (this.memo?.c === c && this.forHost === h) return this.memo.byPlaced;
    const out = new Map<string, PlacedStatus>();
    if (this.forHost === h) {
      const props = api.placedPropsOf(c);
      for (const [key, ref] of Object.entries(props.libraries)) {
        const r = this.reads.get(this.readKey(key, ref.path));
        if (r === undefined) continue;
        const st = refStatus(r, ref);
        if (st === 'current' && r.ok) for (const [k, s] of Object.entries(api.propStatus(c, key, r.lib))) out.set(k, s);
        else for (const [k, p] of Object.entries(props.placed)) if (p.library === key) out.set(k, st);
      }
    }
    this.memo = { c, byPlaced: out };
    return out;
  }

  /** Reads the library at `ref`: the design and companion loaded, or why not. */
  private async readRef(ref: string): Promise<RefRead> {
    let r: LibraryRead;
    try {
      r = await this.d.read(ref);
    } catch (err) {
      return { ok: false, reason: 'unreadable', detail: bareMessage(err instanceof Error ? err.message : String(err)) };
    }
    if (!r.ok) return r.detail === undefined ? { ok: false, reason: r.reason } : { ok: false, reason: r.reason, detail: r.detail };
    try {
      const lib = libraryFrom(r.bytes, r.companionText, ref, r);
      const id = api.libraryOf(lib.companion)?.id ?? null;
      return { ok: true, lib, id, prints: id === null ? {} : api.propFingerprints(lib) };
    } catch (err) {
      return { ok: false, reason: 'unreadable', detail: bareMessage(err instanceof Error ? err.message : String(err)) };
    }
  }

  private async run(why: 'open' | 'reload' | 'saved', libraryId?: string): Promise<void> {
    const host = this.d.host();
    this.follow(host);
    const props = api.placedPropsOf(host.companion);
    const keys = Object.keys(props.libraries).filter((k) => why !== 'saved' || props.libraries[k]!.id === libraryId);
    // A save of a library this design doesn't name costs nothing.
    if (!keys.length) return;
    const problems: string[] = [];
    const libs: Record<string, api.LibraryInput> = {};
    const only = why === 'saved' ? new Set<string>() : undefined;
    // Each read library's fingerprints, kept as this tab's last read only once its update went through (or had nothing
    // to do), so a failed update is tried again on the next save.
    const prints = new Map<string, Readonly<Record<string, string>>>();
    for (const key of keys) {
      const ref = props.libraries[key]!;
      const r = await this.readRef(ref.path);
      if (this.d.host() !== host) return; // another design opened: its own open reads its libraries
      this.reads.set(this.readKey(key, ref.path), r);
      const st = refStatus(r, ref);
      const state = r.ok ? `${st}:${r.id ?? ''}` : `${r.reason}:${r.detail ?? ''}`;
      const changed = this.saidState.get(key) !== state;
      this.saidState.set(key, state);
      if (st === 'current' && r.ok) {
        libs[key] = r.lib;
        const was = this.prints.get(key);
        if (only) for (const p of new Set([...Object.keys(r.prints), ...Object.keys(was ?? {})])) if (was?.[p] !== r.prints[p]) only.add(p);
        prints.set(key, r.prints);
      } else if (why !== 'saved' || changed) problems.push(problemNote(r, ref.path));
    }
    this.memo = null;
    this.tell();

    const notes: string[] = [];
    let stepped = false;
    let failed = false;
    if (Object.keys(libs).length && (only === undefined || only.size > 0)) {
      await this.untilIdle(host, libs, only);
      if (this.d.host() !== host) return;
      const before = host.lastStepVersion;
      try {
        const change = await host.edit(TEXT.props.updateStep, [api.updateProps(libs, only ? [...only] : undefined)]);
        notes.push(...(change?.notes ?? []));
      } catch (err) {
        problems.push(bareMessage(err instanceof Error ? err.message : String(err)));
        failed = true;
      }
      stepped = host.lastStepVersion !== before;
      this.memo = null;
      this.tell();
    }
    if (!failed) for (const [key, p] of prints) this.prints.set(key, p);
    if (stepped) notes.push(TEXT.props.saveToKeep);
    else if (why === 'reload' && !notes.length && !problems.length) notes.push(TEXT.props.reloadCurrent);
    const all = [...problems, ...notes];
    if (all.length) this.say(all.join(' '), problems.length ? 'warning' : 'note');
  }

  /**
   * Waits while the view is busy with the parts of the placed props of `libs` an update would change (those out of
   * date, among `only` when given); each time it may have ended, asks again.
   */
  private async untilIdle(host: LibraryHost, libs: Readonly<Record<string, api.LibraryInput>>, only: ReadonlySet<string> | undefined): Promise<void> {
    let told = false;
    for (;;) {
      if (this.d.host() !== host) return;
      const parts = outOfDateParts(host.companion, libs, only);
      if (!parts.length || !this.d.busy(parts)) return;
      // Said once a wait: Reload and Relocate queue behind it, so the status line tells why nothing happens yet.
      if (!told) this.say(TEXT.props.updateWaits, 'note');
      told = true;
      await new Promise<void>((resolve) => {
        const off = this.d.idle(() => {
          off();
          resolve();
        });
      });
    }
  }
}

/** A ref's standing from its last read: 'current' when its own library was read (each prop then as core says). */
function refStatus(r: RefRead, ref: api.LibraryRef): PlacedStatus {
  if (r.ok) return r.id === ref.id ? 'current' : 'otherLibrary';
  switch (r.reason) {
    case 'outside':
      return 'outside';
    case 'unreadable':
      return 'unreadable';
    case 'notLibrary':
      return 'otherLibrary';
    case 'noProject':
      return 'noProject';
    default:
      return 'missing';
  }
}

/** The graver of two message kinds: a problem over a warning over a note over plain words. */
function graver(a: MessageKind, b: MessageKind): MessageKind {
  const rank: Record<string, number> = { problem: 3, warning: 2, note: 1 };
  return (rank[b] ?? 0) > (rank[a] ?? 0) ? b : a;
}

/** The status line's words for a ref whose own library wasn't read at `path`. */
function problemNote(r: RefRead, path: string): string {
  const W = TEXT.props.why;
  if (r.ok) return TEXT.props.otherLibrary(path);
  switch (r.reason) {
    case 'outside':
      return W.outside(path);
    case 'unreadable':
      return W.unreadable(path, r.detail ?? '');
    case 'notLibrary':
      return TEXT.props.otherLibrary(path);
    case 'noProject':
      return W.noProject;
    default:
      return W.missing(path);
  }
}

/** The parts of the placed props of `libs`' refs whose prop is out of date (among `only` when given). */
function outOfDateParts(c: api.Companion, libs: Readonly<Record<string, api.LibraryInput>>, only: ReadonlySet<string> | undefined): number[] {
  const placed = api.placedPropsOf(c).placed;
  const out: number[] = [];
  for (const [key, lib] of Object.entries(libs)) {
    let st: Record<string, api.PropStatus>;
    try {
      st = api.propStatus(c, key, lib);
    } catch (err) {
      noAnswer('which props are out of date', err);
      continue; // the ref went (an undo): the update finds nothing there either
    }
    for (const [k, s] of Object.entries(st)) if (s === 'outOfDate' && (!only || only.has(placed[k]!.prop))) out.push(...placed[k]!.parts.map((p) => p.id));
  }
  return out;
}

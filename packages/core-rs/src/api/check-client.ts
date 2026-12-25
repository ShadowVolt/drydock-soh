// SPDX-License-Identifier: MIT
// CheckClient: the caller's side of a CheckHost. Each call is a request on the port and a promise of its reply; the
// checks arrive on their own as 'checks' events. The client keeps the newest version a reply gave and the newest check
// result, and is `updating` while the two differ: the view shows the edit at once and the problem list says it is
// waiting. A result older than the one it holds is dropped, so a late one is never shown as current.
// No DOM, Node or Electron APIs.
import type { ChangeEvent, CompanionEdit, Edit, LayerBytes, LayerTrouble, NoteWarning, Raster, Vec3 } from './types/api';
import { SohError } from '../errors';
import type { HeldPaint, HostEvent, HostRequest, LayerToSave, OutsideHow, OutsideResult, PortLike, SheetNotes } from './types/host/protocol';

type Checks = HostEvent & { type: 'checks' };
type Timing = HostEvent & { type: 'timing' };
type Failed = HostEvent & { type: 'checksFailed' };
type Ok = HostEvent & { type: 'reply'; ok: true };
/** A request as the caller writes it: the client adds the id. */
const DRAGGING = "the design was edited again with the checks held back (a drag), so no check is coming for that version: ask again when the drag ends";
type Ask = HostRequest extends infer R ? (R extends unknown ? Omit<R, 'id'> : never) : never;

/** The client. */
export class CheckClient {
  private nextId = 1;
  private readonly pending = new Map<number, { resolve: (r: Ok) => void; reject: (e: Error) => void; noCheck: boolean; changes: boolean; asks?: boolean; shapeNotes?: boolean }>();
  private readonly waiters: { version: number; resolve: (e: Checks) => void; reject: (e: Error) => void }[] = [];
  private readonly checksFns = new Set<(e: Checks) => void>();
  private readonly updatingFns = new Set<(u: boolean) => void>();
  private readonly failedFns = new Set<(e: Failed) => void>();
  private readonly timingFns = new Set<(e: Timing) => void>();
  private current = 0;
  private newest: Checks | null = null;
  /** The newest version whose check failed; it counts as settled, so `updating` is false for it. */
  private failedVersion = 0;
  private failedError = '';
  private wasUpdating = false;
  /** Why the host is gone, once the port said so: every call after that is refused with it. */
  private closedBecause: string | null = null;
  /** The newest change asked for no check (a drag step), so none is coming for the versions before it. */
  private noCheckPending = false;
  /** The shape-notes flag as the host has it (off until set), to tell whether setShapeNotes asks for a new check. */
  private shapeNotes = false;

  constructor(private readonly port: PortLike) {
    port.listen((m) => this.receive(m));
    port.onClose?.((reason) => this.close(reason));
  }

  /** The newest version a reply gave: 0 before a design is open. */
  get version(): number {
    return this.current;
  }

  /** True while the newest check result is for an older version than the design's (never before a design is open). */
  get updating(): boolean {
    return this.current > 0 && this.closedBecause === null && this.newest?.version !== this.current && this.failedVersion !== this.current;
  }

  /** The newest check result, or null before the first one lands. Must not be mutated. */
  get latest(): Checks | null {
    return this.newest;
  }

  /**
   * Opens a design's bytes, with its companion file's text when there is one; the warnings are the companion's. The
   * text's unsaved images are read only with `trustUnsaved` (a recovery copy Drydock recorded, or the worker's own
   * text the page kept); otherwise they are left out with a warning. `held` is the paint the page kept for a worker it lost.
   * `companionUnreadable`: the companion file couldn't be read, whatever the text says, so no save writes over it; the answer
   * has it true also when the text can't be used.
   */
  async open(bytes: Uint8Array, companionText?: string | null, o: { companionUnreadable?: boolean; trustUnsaved?: boolean; held?: HeldPaint } = {}): Promise<{ version: number; warnings: string[]; companionUnreadable: boolean; facesApart: { part: number; state: number | null; faces: number }[] }> {
    const r = await this.ask({ type: 'open', bytes, companionText: companionText ?? null, ...(o.companionUnreadable ? { companionUnreadable: true } : {}), ...(o.trustUnsaved ? { trustUnsaved: true } : {}), ...(o.held ? { held: o.held } : {}) });
    return { version: r.version, warnings: r.warnings ?? [], companionUnreadable: r.companionUnreadable === true, facesApart: r.facesApart ?? [] };
  }

  /**
   * Applies edits as one undo step named `label`. check: false is a drag step: no check runs until a step asks for one.
   * `notes` are core's notes on an edit that changed nothing (change null), and `noteWarnings` those of them that warn;
   * the change carries them otherwise. `companion` goes with the edits as the same undo step (a hand "Make symmetric
   * now": the part and its live symmetry together); a refusal of either refuses both. With no edits, the step is the
   * companion edit alone, with its notes, under `label`.
   */
  async edit(label: string, edits: Edit[], o?: { check?: boolean; companion?: CompanionEdit }): Promise<{ version: number; change: ChangeEvent | null; notes: string[]; noteWarnings: NoteWarning[] }> {
    const r = await this.ask({ type: 'edit', label, edits, seen: this.current, ...(o?.check === false ? { check: false } : {}), ...(o?.companion !== undefined ? { companion: o.companion } : {}) });
    return { version: r.version, change: r.change, notes: r.notes ?? [], noteWarnings: r.noteWarnings ?? [] };
  }

  /**
   * Makes the last step again with `edits` in its place, as one undo step named `label` (the adjust-last panel).
   * `version` is the version the reply to that step's own request gave: when another step has moved the history since,
   * the host refuses with AMEND_STALE and changes nothing. Other refusals are core's, as an edit's, and leave the step.
   * `companion` goes with the edits as an edit's does; with no edits, the step is that companion edit alone, under its
   * given label (Make Prop's panel renaming its prop).
   */
  async amend(version: number, label: string, edits: Edit[], o?: { companion?: CompanionEdit }): Promise<{ version: number; change: ChangeEvent | null }> {
    const r = await this.ask({ type: 'amend', version, label, edits, ...(o?.companion !== undefined ? { companion: o.companion } : {}) });
    return { version: r.version, change: r.change };
  }

  /** Applies a companion edit as one undo step: its version and what it changed (null when it changed nothing). */
  async companionEdit(edit: CompanionEdit): Promise<{ version: number; change: ChangeEvent | null }> {
    const r = await this.ask({ type: 'companionEdit', edit, seen: this.current });
    return { version: r.version, change: r.change };
  }

  /**
   * Renames reference pictures a save stored under new names (old relative path to new) in the companion and its whole
   * history, with no undo step: its version and what it changed (null when no picture had one of those names).
   */
  async renameReferences(renamed: Record<string, string>): Promise<{ version: number; change: ChangeEvent | null }> {
    const r = await this.ask({ type: 'renameReferences', renamed });
    return { version: r.version, change: r.change };
  }

  /**
   * Renames library refs a save to another folder rebased (old relative path to new) in the companion and its whole
   * history, with no undo step: its version and what it changed (null when no ref had one of those paths).
   */
  async renameLibraryPaths(renamed: Record<string, string>): Promise<{ version: number; change: ChangeEvent | null }> {
    const r = await this.ask({ type: 'renameLibraryPaths', renamed });
    return { version: r.version, change: r.change };
  }

  /**
   * Drops the texture list's unsaved images written into the textures folder for save `of` (its saveId, a save for the
   * disk) from the companion and its whole history, with no undo step: its version and what it changed (null when none was
   * held). `files`: each image's name to the file it is in, which the states take. Only the bytes that save gave are
   * dropped: another image made under the same name since stays unsaved.
   */
  async dropSavedSources(of: number, files: Record<string, string>): Promise<{ version: number; change: ChangeEvent | null }> {
    const r = await this.ask({ type: 'dropSavedSources', of, files });
    return { version: r.version, change: r.change };
  }

  /**
   * Gives the paint layers their pixels from the PNGs the textures folder holds (by the names the companion gives them),
   * with no undo step, in every state of the history that has none for them. Send them one at a time. `loaded`: those some state took. `trouble`: those of them the user should know of, and `older`: the
   * textures, whole now, whose sheet wasn't drawn from such a file; give both, gathered, to layerNotes.
   */
  async loadLayers(files: Record<string, LayerBytes>, fonts?: { sha256: string; bytes: Uint8Array }[]): Promise<{ version: number; change: ChangeEvent | null; trouble: LayerTrouble[]; older: string[]; loaded: string[] }> {
    const r = await this.ask({ type: 'loadLayers', files, ...(fonts?.length ? { fonts } : {}) });
    return { version: r.version, change: r.change, trouble: r.trouble ?? [], older: r.older ?? [], loaded: r.loaded ?? [] };
  }

  /** Draws every sheet that is out of date with its layers again, with no undo step, and gives what that has to say. A save for the disk does it too. `only`: the ids of the textures to draw. */
  async commitSheets(only?: readonly string[]): Promise<{ version: number; change: ChangeEvent | null; sheets: SheetNotes }> {
    const r = await this.ask({ type: 'commitSheets', ...(only ? { only: [...only] } : {}) });
    return { version: r.version, change: r.change, sheets: r.sheets ?? { notes: [], uncommitted: [] } };
  }

  /**
   * Records what was written for save `of` (its saveId): each layer file's name now and the hash of its bytes, in every
   * state of the history, with no undo step. `moved`: the design is in another folder, so no other file is known there.
   * `sources`: the hash the companion written has for each source file.
   */
  async savedLayers(of: number, files: Record<string, { file: string; sha256: string }>, moved = false, sources: Record<string, string> = {}): Promise<{ version: number; change: ChangeEvent | null }> {
    const r = await this.ask({ type: 'savedLayers', of, files, ...(moved ? { moved } : {}), ...(Object.keys(sources).length ? { sources } : {}) });
    return { version: r.version, change: r.change };
  }

  /**
   * Takes in a file another program changed (HostRequest 'takeOutside'): what became of it for each layer or texture that
   * has it. Loads of the same file within half a minute, with nothing between them, are one undo step.
   */
  async takeOutside(o: { file: string; png: Uint8Array; how: OutsideHow; label: string; into?: { texture: string; layer: string; mask?: boolean }; check?: 'load' | 'tell' | 'doubt'; only?: string; sources?: Record<string, Uint8Array> }): Promise<{ version: number; change: ChangeEvent | null; outside: OutsideResult[] }> {
    const r = await this.ask({ type: 'takeOutside', ...o });
    return { version: r.version, change: r.change, outside: r.outside ?? [] };
  }

  /** Takes the last change back: its version and what it changed; null when there is nothing to undo. */
  async undo(o?: { forget?: boolean; version?: number }): Promise<{ version: number; change: ChangeEvent } | null> {
    const r = await this.ask(o?.forget === true ? { type: 'undo', forget: true, ...(o.version !== undefined ? { version: o.version } : {}) } : { type: 'undo' });
    return r.change ? { version: r.version, change: r.change } : null;
  }

  /** Makes the last undone change again: its version and what it changed; null when there is nothing to redo. */
  async redo(): Promise<{ version: number; change: ChangeEvent } | null> {
    const r = await this.ask({ type: 'redo' });
    return r.change ? { version: r.version, change: r.change } : null;
  }

  /**
   * A change the client made no request for (one a caller in the host's own thread made, then told the host of with
   * noteChange) moved the design to version `v`. Raises `version` when `v` is newer and updates `updating` as a reply
   * does; that change asked for a check, so a drag held before it no longer holds checksFor back. An older `v` changes
   * nothing.
   */
  noteVersion(v: number): void {
    if (typeof v !== 'number' || !(v > this.current)) return;
    this.current = v;
    this.noCheckPending = false;
    this.flip();
  }

  /**
   * The design's file bytes and its companion file's text. `companionText` is null when the companion file was read as
   * unreadable at open (`companionUnreadable` is true, and `warnings` says so), or when the design was opened with no
   * companion and it is still empty (no empty file need appear). `companionTextOverExisting` is companionText, or the
   * empty companion's text when that is null; the app needs it only in the null case. The caller owns the paths and
   * decides by where they lead (resolved, links followed, names compared as the platform does: ignoring case on
   * Windows), so it follows this rule for the companion path beside the save's path:
   * - the same file the design's companion was read from (or last written to), and `companionUnreadable` is true: write
   *   nothing there, even if the user has fixed the file since; tell the user it was left as it was;
   * - any other file already there, readable or not: write `companionTextOverExisting` over it, unless it is a link
   *   (never write through one), and tell the user in plain words that the old companion file was replaced, since left
   *   alone it would be applied to this design, by part id, at the next open;
   * - otherwise: write companionText when it isn't null, and nothing when it is.
   * `libraryRefs` lists the library refs' paths in the companion now and in every undo and redo state (none for an
   * unreadable companion): a save to another folder rebases them all. `unsaved` holds the texture list's images not in
   * the textures folder yet (file to base64 PNG, Surface B): write them there before the companion, then dropSavedSources.
   * `sourceNames` lists the source files the companion now and every undo and redo state name: a save to another folder copies them.
   * `forDisk`: a save to a file. The sheets are committed first (`sheets` is what that has to say), and `layers` lists the
   * loaded paint layers, with a PNG for each the disk doesn't hold and each `include` names; write those before the
   * design, then say so with savedLayers(saveId, …). `whole` gives every layer's pixels, for a page that lost its place.
   */
  async save(o: { forDisk?: boolean; include?: readonly string[]; whole?: boolean } = {}): Promise<{ saveId: number; layers: LayerToSave[]; layerNames: string[]; sheets: SheetNotes | null; pixels: Record<string, Raster> | null;  bytes: Uint8Array; companionText: string | null; companionUnreadable: boolean; companionTextOverExisting: string; warnings: string[]; libraryRefs: string[]; sourceNames: string[]; unsaved: Record<string, string> }> {
    const r = await this.ask({ type: 'save', ...(o.forDisk ? { forDisk: true } : {}), ...(o.include?.length ? { include: [...o.include] } : {}), ...(o.whole ? { whole: true } : {}) });
    return {
      saveId: r.id,
      layers: r.layers ?? [],
      layerNames: r.layerNames ?? [],
      sheets: r.sheets ?? null,
      pixels: r.pixels ?? null,
      unsaved: r.unsaved ?? {},
      bytes: r.bytes!,
      companionText: r.companionText ?? null,
      companionUnreadable: r.companionUnreadable === true,
      companionTextOverExisting: r.companionTextOverExisting!,
      warnings: r.warnings ?? [],
      libraryRefs: r.libraryRefs ?? [],
      sourceNames: r.sourceNames ?? [],
    };
  }

  /**
   * Puts the 3D cursor at `at` (feet): no undo step, no version, no check; the next save writes it into the companion
   * text. `moved` is false when it was there already. Rejects for a point that isn't three finite numbers.
   */
  async setCursor(at: Vec3): Promise<{ moved: boolean }> {
    return { moved: (await this.ask({ type: 'setCursor', at })).moved === true };
  }

  /** Turns shape notes on or off for the checks from now on; the design is checked again when the flag changes. */
  async setShapeNotes(on: boolean): Promise<{ version: number }> {
    return { version: (await this.ask({ type: 'setShapeNotes', on })).version };
  }

  /**
   * The first check result for `version` or a later one: what a Claude call waits on to report its own edit's delta.
   * When a later change overtook that version's check, the result is the later one's. Rejects at once when that
   * version's check (or a later one's) already failed and no result for it came, when the newest change was a drag step
   * that asked for no check (so none is coming; ask again after the drag's last step), and when the host is gone.
   */
  checksFor(version: number): Promise<Checks> {
    if (this.newest && this.newest.version >= version) return Promise.resolve(this.newest);
    if (this.failedVersion >= version) return Promise.reject(new SohError(this.failedError));
    if (this.closedBecause !== null) return Promise.reject(new SohError(this.closedBecause));
    if (this.noCheckPending) return Promise.reject(new SohError(DRAGGING));
    return new Promise((resolve, reject) => this.waiters.push({ version, resolve, reject }));
  }

  onChecks(fn: (e: Checks) => void): () => void {
    return subscribe(this.checksFns, fn);
  }

  /** Called with the new value each time `updating` flips. */
  onUpdating(fn: (updating: boolean) => void): () => void {
    return subscribe(this.updatingFns, fn);
  }

  /** Called when a check threw: the version it was for and the message. The design is as it was; the next change is checked again. */
  onChecksFailed(fn: (e: Failed) => void): () => void {
    return subscribe(this.failedFns, fn);
  }

  onTiming(fn: (e: Timing) => void): () => void {
    return subscribe(this.timingFns, fn);
  }

  private ask(req: Ask): Promise<Ok> {
    if (this.closedBecause !== null) return Promise.reject(new SohError(this.closedBecause));
    const id = this.nextId++;
    return new Promise<Ok>((resolve, reject) => {
      this.pending.set(id, { resolve, reject, noCheck: req.type === 'edit' && req.check === false, asks: req.type === 'open' || req.type === 'edit' || req.type === 'amend', changes: req.type !== 'save' && req.type !== 'setShapeNotes' && req.type !== 'setCursor', ...(req.type === 'setShapeNotes' ? { shapeNotes: req.on } : {}) });
      this.port.postMessage({ ...req, id });
    });
  }

  private receive(m: unknown): void {
    const e = m as HostEvent;
    if (e === null || typeof e !== 'object') return;
    if (e.type === 'reply') {
      const p = this.pending.get(e.id);
      if (!p) return;
      this.pending.delete(e.id);
      if (!e.ok) {
        p.reject(new SohError(e.error, e.suggest, undefined, e.noRoom));
        return;
      }
      // A reply older than the version now (one noteVersion moved past) changes nothing about a drag: the change after it asked for a check.
      const newest = e.version >= this.current;
      if (e.version > this.current) this.current = e.version;
      if (p.noCheck) {
        // The host cancels the check a drag step overtakes, and a check it posted came before this reply on the port.
        if (newest) {
          this.noCheckPending = true;
          this.rejectWaiters(e.version, DRAGGING);
        }
      } else if (p.shapeNotes !== undefined) {
        // The host checks the version again only when the flag flips.
        if (p.shapeNotes !== this.shapeNotes) this.noCheckPending = false;
        this.shapeNotes = p.shapeNotes;
      } else if (p.changes && (e.change !== null || p.asks)) {
        // Only a call that asked for a check ends the drag: open and a full edit always do; an undo, redo or companion edit only when it changed something.
        this.noCheckPending = false;
      }
      this.flip();
      p.resolve(e);
    } else if (e.type === 'checks') {
      if (this.newest && e.version < this.newest.version) return; // older than what is shown: dropped
      this.newest = e;
      this.flip();
      for (let i = this.waiters.length - 1; i >= 0; i--) {
        const w = this.waiters[i]!;
        if (w.version <= e.version) {
          this.waiters.splice(i, 1);
          w.resolve(e);
        }
      }
      call(this.checksFns, e);
    } else if (e.type === 'checksFailed') {
      if (e.version > this.failedVersion) {
        this.failedVersion = e.version;
        this.failedError = e.error;
      }
      this.flip();
      for (let i = this.waiters.length - 1; i >= 0; i--) {
        const w = this.waiters[i]!;
        if (w.version <= e.version) {
          this.waiters.splice(i, 1);
          w.reject(new SohError(e.error));
        }
      }
      call(this.failedFns, e);
    } else if (e.type === 'timing') {
      call(this.timingFns, e);
    }
  }

  /** The host is gone: every call and waiter still open is refused with `reason`, and `updating` is false. */
  private close(reason: string): void {
    if (this.closedBecause !== null) return;
    this.closedBecause = reason;
    const err = (): SohError => new SohError(reason);
    const calls = [...this.pending.values()];
    this.pending.clear();
    for (const p of calls) p.reject(err());
    this.rejectWaiters(Infinity, reason);
    this.flip();
  }

  private rejectWaiters(upTo: number, message: string): void {
    for (let i = this.waiters.length - 1; i >= 0; i--) {
      const w = this.waiters[i]!;
      if (w.version <= upTo) {
        this.waiters.splice(i, 1);
        w.reject(new SohError(message));
      }
    }
  }

  private flip(): void {
    const u = this.updating;
    if (u === this.wasUpdating) return;
    this.wasUpdating = u;
    call(this.updatingFns, u);
  }
}

function subscribe<T>(set: Set<T>, fn: T): () => void {
  set.add(fn);
  return () => {
    set.delete(fn);
  };
}

/** Calls each listener; one that throws doesn't stop the rest, and its error is thrown again from a microtask. */
function call<T>(set: Set<(v: T) => void>, v: T): void {
  for (const fn of [...set]) {
    if (!set.has(fn)) continue;
    try {
      fn(v);
    } catch (err) {
      queueMicrotask(() => {
        throw err;
      });
    }
  }
}

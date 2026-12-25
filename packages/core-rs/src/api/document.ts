// SPDX-License-Identifier: MIT
// The open design with its undo history, over a document in the module, and the commands it takes.
//
// The class has the old one's names, so its callers and their tests stay as they are. A host that knows Rust uses what is
// new: `edit`, `last`, `tidy`, `close` and the save's three calls (`op('save.begin', ..)` with `handle`).
import { SohError } from '../errors';
import { HANDLE, type Handle, type Handled } from '../wire';
import { drop, op, standInstead } from './core';
import { isHeld, isOwn, partOf } from './design';
import { EMPTY_COMPANION } from './constants';
import { USER, type Answer, type DocHandle, type EditAsk, type FacesApart, type InPlaceAsk, type Mark, type On, type OpenAsk, type OpenOut, type Who } from './ops';
import type { CompanionEdit, Edit } from './types/api';
import type { Companion } from './types/companion/index';
import type { Raster } from './types/companion/surface-paint';
import type { Vec3 } from './types/format/binary';
import type { Design } from './types/format/design';
import type { Part } from './types/format/parts';
import type { ChangeEvent, Command as OldCommand, DesignDocument as OldDocument, DesignDocumentOptions, LayerState } from './types/model/document';

/** What a command is made of, under a key of its own: what the module is sent. A command built by hand has none and is refused, as a closure can't cross. */
export const COMMAND: unique symbol = Symbol('drydock command');
export type CommandData =
  | { readonly edits: readonly Edit[]; readonly companion: CompanionEdit | null; readonly label: string | null; /** Refused as a list is, one edit too. */ readonly listed?: boolean }
  | { readonly settle: 'commitSheets' | 'settleHullVolume'; readonly only?: readonly string[] };
export interface Command extends OldCommand { readonly [COMMAND]: CommandData }

/** A document's state as its two halves. */
interface Shown { readonly design: Design; readonly companion: Companion }
/** The api's types are readonly all through, and the model's of the same values are not. */
const rw = <T>(v: unknown): T => v as T;

/** A copy of an edit's arguments. What stands for something in the module is that very thing, and what the module made is never changed: neither is copied. */
function copied<T>(v: T): T {
  if (v === null || typeof v !== 'object' || HANDLE in v || isOwn(v)) return v;
  if (ArrayBuffer.isView(v)) return (v as unknown as Uint8Array).slice() as unknown as T;
  if (Array.isArray(v)) return v.map(copied) as unknown as T;
  // What isn't plain is refused by the module's reading, in words.
  if (Object.getPrototypeOf(v) !== Object.prototype && Object.getPrototypeOf(v) !== null) return v;
  return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, copied(x)])) as T;
}

/**
 * A command of its data, checked as the module reads it. `run` and `companion` go through a trial, for a caller that runs one
 * by hand. `one`: a single edit of the design, refused in its own words.
 */
export function command(given: CommandData, one = false): Command {
  const data = copied(given);
  const label = 'settle' in data ? data.settle : op('read.command', { edits: data.edits, companion: data.companion, label: data.label, one }).label;
  let ran: Shown | null = null;
  const cmd: OldCommand = {
    label,
    run(d, c) {
      if ('settle' in data) throw new SohError(`${label} runs in a document alone: DesignDocument.settle`);
      const t = numbered(data, () => op('trial.make', { on: rw<On>(c ? { design: d, companion: c } : { design: d }), edits: data.edits, companion: data.companion, follow: false }));
      try {
        const { design, companion } = op('read.state', { on: t.state });
        ran = rw<Shown>({ design, companion });
        return { design: ran.design, change: rw<ChangeEvent>(t.event) };
      } finally {
        drop(t.state);
      }
    },
    companion(c, d) {
      // The module makes both in one run, which `run` was.
      return ran && ran.design === d ? ran.companion : c;
    },
  };
  // Not enumerable: a copy with another `run` isn't this command, and is refused like any built by hand.
  return Object.defineProperty(cmd, COMMAND, { value: data }) as Command;
}
/** What `f` gives, for a command's edits: a list's refusal names its edit, one of a single edit too, which the module runs as itself. A command of commandOf has no label of its own. */
function numbered<T>(data: { readonly label: string | null }, f: () => T): T {
  try {
    return f();
  } catch (e) {
    if (!(e instanceof SohError) || data.label === null || e.edit?.reason !== e.message) throw e;
    throw new SohError(`edit ${e.edit.number}${e.edit.op === null ? '' : ` (${e.edit.op})`}: ${e.message}`, e.suggest, e.edit, e.noRoom);
  }
}
const dataOf = (cmd: OldCommand, what: string): CommandData => {
  const data = (cmd as Partial<Command> | null)?.[COMMAND];
  if (!data) throw new SohError(`${what}: a command is made by commandOf, commandOfEdits, commandOfCompanionEdit, commandWithCompanion, commitSheets or settleHullVolume; one with a function of its own can't run in the core`);
  return data;
};
/**
 * The undoable Command an edit stands for, for the host's DesignDocument (doc.apply(commandOf(edit))). The edit is
 * checked first: its op must be one of EDIT_OPS, and its arguments plain data of the shapes the edit takes. They are
 * copied, so the command never shares them with the caller; an optional argument given as null counts as left out.
 * Throws SohError, naming the argument, when the edit isn't one. Host only: a Command holds functions.
 */
export const commandOf = (e: Edit): Command => command({ edits: [e], companion: null, label: null }, true);
/**
 * One Command for several edits, so a document undoes them in one step: doc.apply(commandOfEdits(edits, 'build hatch'))
 * adds one undo entry named `label`, and one undo() takes all the edits back. Every edit is checked and copied when the
 * command is built, as commandOf checks one: a malformed edit throws a SohError naming it ("edit 2 (formatDisk): ...")
 * then, and changing the list or any edit's args afterwards changes nothing. The edits run in turn as applyEdits runs
 * them: all or nothing, and a refusal throws a SohError naming the edit (its suggest kept), with the document unchanged. An empty list
 * is a no-op that adds no undo entry. Host only: a Command holds functions.
 */
export const commandOfEdits = (edits: readonly Edit[], label: string): Command => {
  if (!Array.isArray(edits)) throw new SohError('commandOfEdits: edits must be a list of edits');
  if (typeof label !== 'string' || label === '') throw new SohError("commandOfEdits: label must be the undo step's name, a non-empty string");
  return command({ edits, companion: null, label, listed: true });
};
/**
 * The undoable Command a companion edit stands for, for the host's DesignDocument
 * (doc.apply(commandOfCompanionEdit(setPartName(81, 'Mast')))). The edit is checked and copied first, as commandOf
 * checks an edit: a malformed one throws a SohError naming the argument. The command leaves the design as it is and
 * changes the document's companion; it is refused when the edit names a part of the wrong kind (setStationSet a part that
 * isn't a room void, setStationSet one that isn't a station or console). Host only: a Command holds functions.
 */
export const commandOfCompanionEdit = (e: CompanionEdit): Command => command({ edits: [], companion: e, label: null });
/**
 * `cmd` with the companion edit `e` run after it, as one undoable Command under `cmd`'s label: a hand "Make symmetric
 * now" (the part rebuilt and its switch turned on) is one undo step, and a refusal of either leaves the design and the
 * companion as they were. The CheckHost's edit request and the tools' Session.edit both use it. `e` is checked as commandOfCompanionEdit checks it. Host only: a Command holds functions.
 */
export function commandWithCompanion(cmd: OldCommand, e: CompanionEdit): Command {
  const data = dataOf(cmd, 'commandWithCompanion');
  if ('settle' in data) throw new SohError(`commandWithCompanion: ${cmd.label} makes no step, so nothing can go with it`);
  if (data.companion) throw new SohError('commandWithCompanion: one companion edit goes with a command, and this one has its own');
  return command({ edits: data.edits, companion: e, label: cmd.label, ...(data.listed ? { listed: true } : {}) });
}
/** commitSheets(): committedSheets' commit as the one command a save settles (DesignDocument.settle): no undo step. Host only. */
export const commitSheets = (): Command => command({ settle: 'commitSheets' });
/**
 * settleHullVolume(): storeHullVolume as the Command a host's DesignDocument.settle runs before it writes a design to
 * disk, after commitSheets: no undo step, redo kept. Host only: a Command holds functions.
 */
export const settleHullVolume = (): Command => command({ settle: 'settleHullVolume' });

type Names = Readonly<Record<string, string>>;
const gone = (what: string): never => {
  throw new Error(`DesignDocument.${what}: the module keeps this itself (save.takeOutside, host/outside.rs)`);
};
/** A kind of change in place with its fields. */
type InPlace = InPlaceAsk extends infer A ? (A extends unknown ? Omit<A, 'doc' | 'send'> : never) : never;

/**
 * The design's host keeps one of these: the open design with its undo history. Host only: it is a class. It won't open a
 * building. `design` and `companion` are the same objects until a change. Whoever opened it closes it.
 *
 * A host that calls `op` with `handle` itself (a save, a file from outside) gives each answer to `took`, or this object goes
 * on showing the state before.
 */
export class DesignDocument implements OldDocument {
  /** The document in the module: a DesignDocument is itself a `DocHandle`. */
  declare readonly [HANDLE]: Handle;
  /** False when the companion's text couldn't be read; what the reading said (`openFile`). */
  /** Whether the companion the design came with could be read, or a save has begun one anew (CheckHost.saveDone sets it). */
  readable: boolean;
  readonly warnings: readonly string[];
  /** The joined faces that came apart, as another program changed the ship since its text was written. */
  readonly facesApart: readonly FacesApart[];
  /** The state shown, or null after a change until somebody asks for it. */
  private shown: Shown | null;
  private at: Vec3 | null = null;
  private now: { mark: Mark; undo: string | null; redo: string | null };
  private said: Answer | null = null;
  private who: Who = USER;
  private readonly listeners = new Set<(e: ChangeEvent) => void>();
  private readonly onListenerError: ((err: unknown) => void) | undefined;

  constructor(design: Design, options: DesignDocumentOptions = {}) {
    const out = pending ?? op('doc.open', {
      file: null, on: rw<On>({ design, companion: options.companion ?? EMPTY_COMPANION }), companion: null, unreadable: false, trustUnsaved: false, held: null, limits: limitsOf(options),
    });
    pending = null;
    standInstead(out.doc as Handled & object, this);
    this.readable = out.readable;
    this.warnings = out.warnings;
    this.facesApart = out.facesApart;
    this.shown = rw<Shown>(out.state);
    this.now = { mark: out.state.mark, undo: null, redo: null };
    this.onListenerError = options.onListenerError;
  }
  static load(blob: Uint8Array, options: DesignDocumentOptions = {}): DesignDocument {
    if (options.companion !== undefined) {
      const { design } = op('mirror.load', { file: blob, sections: [], pixels: {}, images: {} });
      return new DesignDocument(rw<Design>(design), options);
    }
    return DesignDocument.openFile({ file: blob, on: null, companion: null, unreadable: false, trustUnsaved: false, held: null, limits: limitsOf(options) }, options);
  }
  /** Opens a file with its companion's text, as `doc.open` takes them. */
  static openFile(ask: OpenAsk, options: Pick<DesignDocumentOptions, 'onListenerError'> = {}): DesignDocument {
    pending = op('doc.open', ask);
    return new DesignDocument(rw<Design>(pending.state.design), options);
  }

  /** The handle, for `op`. */
  get handle(): DocHandle { return this as unknown as DocHandle; }
  /** What the last call that changed something said: its record, marks and what to send. */
  get last(): Answer | null { return this.said; }
  get mark(): Mark { return this.now.mark; }
  /** Edits as one step, with who made it and whether symmetry and links are followed. `apply` follows nothing. */
  edit(ask: Omit<EditAsk, 'doc'>): Answer {
    const a = op('doc.edit', { ...ask, doc: this.handle });
    this.took(a);
    return a;
  }
  /** Who makes the steps of `apply`, `amendLast` and `settle` from now on; the user at first. */
  by(who: Who): void { this.who = who; }
  /** Does one piece of the work edits left, and says whether there is more. */
  tidy(): { readonly dropped: number; readonly more: boolean } { return op('doc.tidy', { doc: this.handle }); }
  /** Lets the document go. */
  close(): void {
    this.listeners.clear();
    drop(this);
  }
  /** Takes in what a call of `op` on this document answered: the state is read anew, and the listeners hear of the change. Gives its event, or null when the state shown stayed. */
  took(a: Answer | null): ChangeEvent | null {
    if (!a) return null;
    this.said = a;
    const same = a.mark === this.now.mark;
    this.now = { mark: a.mark, undo: a.undo, redo: a.redo };
    if (!same) this.shown = null;
    if (!a.changed) return null;
    const e = rw<ChangeEvent>(a.event);
    this.emit(e);
    return e;
  }

  private state(): Shown {
    // One that was let go by whoever was given it is read again.
    if (this.shown && isHeld(this.shown.design)) return this.shown;
    return (this.shown = rw<Shown>(op('doc.state', { doc: this.handle })));
  }
  get design(): Design { return this.state().design; }
  get companion(): Companion { return this.state().companion; }
  get cursor(): Vec3 { return (this.at ??= Object.freeze(op('doc.cursor', { doc: this.handle, at: null }).at) as Vec3); }
  setCursor(at: readonly [number, number, number]): boolean {
    if (!Array.isArray(at) || at.length !== 3 || !at.every((x) => typeof x === 'number' && Number.isFinite(x))) throw new SohError('setCursor: the 3D cursor is a point [x, y, z] of three finite numbers in feet');
    const r = op('doc.cursor', { doc: this.handle, at: [at[0], at[1], at[2]] });
    if (r.moved) this.at = Object.freeze(r.at) as Vec3;
    return r.moved;
  }
  part(id: number): Part | undefined { return rw<Part | null>(partOf(rw(this.design), id)) ?? undefined; }
  save(fileVersion: 1 | 2 = 2): Uint8Array { return op('save.bytes', { doc: this.handle, version: fileVersion }); }

  apply(cmd: OldCommand): ChangeEvent {
    const asks = this.asks(cmd, 'apply');
    const a = numbered(asks, () => op('doc.edit', asks));
    // Some edits tell their step's name only when they ran, and a caller may say it from the command.
    if (a.changed && a.undo !== null) (cmd as { label: string }).label = a.undo;
    this.took(a);
    return rw<ChangeEvent>(a.event);
  }
  amendLast(cmd: OldCommand): ChangeEvent | null {
    const asks = this.asks(cmd, 'amendLast');
    return this.took(numbered(asks, () => op('doc.amend', asks)));
  }
  settle(cmd: OldCommand): ChangeEvent | null {
    const data = dataOf(cmd, 'settle');
    if (!('settle' in data)) throw new SohError('settle: only commitSheets and settleHullVolume settle: an edit makes a step');
    return this.took(op('doc.settle', { doc: this.handle, what: data.settle, ...(data.only ? { only: data.only } : {}), who: this.who, send: false }).answer);
  }
  private asks(cmd: OldCommand, what: string): EditAsk {
    const data = dataOf(cmd, what);
    if ('settle' in data) throw new SohError(`${what}: ${cmd.label} makes no step: DesignDocument.settle runs it`);
    return { doc: this.handle, ...data, who: this.who, follow: false, send: false };
  }

  historyStates(): { states: { design: Design; companion: Companion; label: string | null }[]; at: number } {
    const { steps, at, marks } = op('doc.history', { doc: this.handle });
    const states = marks.map((_, index) => {
      const { design, companion } = index === at ? this.state() : rw<Shown>(op('doc.stateAt', { doc: this.handle, index }));
      return { design, companion, label: index ? steps[index - 1]!.label : null };
    });
    return { states, at };
  }

  private inPlace(ask: InPlace): ChangeEvent | null { return this.took(op('doc.inPlace', { ...ask, doc: this.handle, send: false } as InPlaceAsk)); }
  renameReferenceFiles(renamed: Names): ChangeEvent | null { return this.inPlace({ kind: 'renameReferences', renamed }); }
  renameLibraryPaths(renamed: Names): ChangeEvent | null { return this.inPlace({ kind: 'renameLibraryPaths', renamed }); }
  dropSavedSources(saved: Readonly<Record<string, { readonly file: string; readonly png: string }>>): ChangeEvent | null { return this.inPlace({ kind: 'dropSavedSources', saved }); }
  loadPixels(p: Readonly<Record<string, Raster>>, hashes: Names = {}): ChangeEvent | null { return this.inPlace({ kind: 'loadPixels', pixels: p, hashes }); }
  savedPixels(files: Readonly<Record<string, { readonly file: string; readonly sha256: string }>>, o: { wrote?: ReadonlyMap<string, Raster>; moved?: boolean; sources?: Names } = {}): ChangeEvent | null {
    return this.inPlace({
      kind: 'savedPixels', files,
      ...(o.wrote ? { pixels: Object.fromEntries(o.wrote) } : {}),
      ...(o.moved !== undefined ? { moved: o.moved } : {}),
      ...(o.sources ? { sources: o.sources } : {}),
    });
  }

  // These four served only core/src/host/outside.ts, which is `save.takeOutside` now: they stay refused.
  tookFile(file: string, raster: Raster, sha256: string): void { void file, void raster, void sha256; gone('tookFile'); }
  isFile(raster: Raster, sha256: string): boolean { void raster, void sha256; return gone('isFile'); }
  filePixels(file: string): Raster | null { void file; return gone('filePixels'); }
  fileOffRecord(file: string): { readonly sha256: string; readonly raster: Raster } | null { void file; return gone('fileOffRecord'); }

  layerStates(): LayerState[] { return op('doc.files', { doc: this.handle }).layers.map((l) => ({ ...l })); }
  layersOffRecord(): ReadonlySet<string> { return new Set(op('doc.files', { doc: this.handle }).offRecord); }
  layerFilesInHistory(): string[] { return [...op('doc.files', { doc: this.handle }).layerFiles]; }
  sourceFilesInHistory(): string[] { return [...op('doc.files', { doc: this.handle }).sourceFiles]; }
  libraryPathsInHistory(): string[] { return [...op('doc.files', { doc: this.handle }).libraryPaths]; }

  takeBack(): ChangeEvent | null { return this.took(op('doc.takeBack', { doc: this.handle, send: false })); }
  undo(): ChangeEvent | null { return this.took(op('doc.undo', { doc: this.handle, send: false })); }
  redo(): ChangeEvent | null { return this.took(op('doc.redo', { doc: this.handle, send: false })); }
  get canUndo(): boolean { return this.now.undo !== null; }
  get canRedo(): boolean { return this.now.redo !== null; }
  get undoLabel(): string | null { return this.now.undo; }
  get redoLabel(): string | null { return this.now.redo; }

  onChange(fn: (e: ChangeEvent) => void): () => void {
    this.listeners.add(fn);
    return () => {
      this.listeners.delete(fn);
    };
  }

  private emit(e: ChangeEvent): void {
    for (const fn of [...this.listeners]) {
      if (!this.listeners.has(fn)) continue; // unsubscribed during this emit
      try {
        fn(e);
      } catch (err) {
        let rethrow = err;
        if (this.onListenerError) {
          try {
            this.onListenerError(err);
            continue;
          } catch (handlerErr) {
            rethrow = handlerErr; // a failing handler is reported as before
          }
        }
        queueMicrotask(() => {
          throw rethrow;
        });
      }
    }
  }
}

/** What `openFile` opened, on its way to the constructor. */
let pending: OpenOut | null = null;
const limitsOf = (o: DesignDocumentOptions): OpenAsk['limits'] => (o.maxHistoryPixels === undefined ? null : { steps: null, geometry: null, pixels: o.maxHistoryPixels });

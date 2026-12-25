// SPDX-License-Identifier: MIT
// CheckHost over Rust: the open document, its versions, and when its checks run.
//
// types/api.ts says what a host does; this file does the same over a document in the module (document.ts). The document keeps the history, says what each change did and judges a file another
// program changed; the host counts versions and asks for checks.
//
// A save goes through `save.begin`, and what was written through `save.done`: the module knows a layer's pixels by their
// number, which they lose on the way out and back. The app's document worker saves as one thing (`beginSave`, `saveDone`);
// the requests that take a save in part by part are the client's still.
import { SohError } from '../errors';
import { AMEND_STALE } from './constants';
import { allChecks, checkDelta, exactCanMatter } from './calls';
import { CoreLost, giveOwnFont, op } from './core';
import { DesignDocument } from './document';
import { USER, type Answer, type SaveDone, type SaveOut, type SheetNotes as Said } from './ops';
import type { ChangeEvent, CheckHostOptions, CheckResult, HostEvent, HostRequest, LayerTrouble, OutsideResult, Problem, SheetNotes } from './types/api';

const NO_DESIGN = 'no design is open: open one first';
const UNREADABLE_EDIT =
  "the companion file couldn't be read when the design was opened, so station sets and probes can't be changed: fix or remove the file and open the design again";
const UNREADABLE_SAVE =
  "the companion file wasn't written: it couldn't be read when the design was opened, and writing it now would lose what it holds";
/** Loads of one file this soon after the step's first are in that step (ms), with no save between them: a program that saves by itself every few seconds would otherwise use the whole history up. */
const OUTSIDE_STEP_MS = 30_000;
/** How many saves may wait to hear what was written: those before are given up, as the module gives them up. */
const SAVES = 4;

type Reply = Extract<HostEvent, { type: 'reply'; ok: true }>;
/** A successful reply's body. */
type Body = Omit<Reply, 'type' | 'id' | 'ok'>;
type Request<T extends HostRequest['type']> = Extract<HostRequest, { type: T }>;

/** What a host over Rust is given besides. */
export interface RustHostOptions extends CheckHostOptions {
  /** Hears what the document answered to each request that did something, before its listeners hear of the change: also where only states that aren't shown changed, of which no listener hears. */
  answered?(a: Answer): void;
}

const isMap = (v: unknown, each: (x: any) => boolean): boolean => v !== null && typeof v === 'object' && Object.values(v).every(each);
const isText = (v: unknown): v is string => typeof v === 'string';

const PICK_STALE = 'the part was just changed by another, so the picked faces may be others now: pick them again';

/** The parts that edits naming faces by number name; none for edits that name no face so. */
function partsNamedWithFaces(edits: readonly unknown[]): Set<number> {
  const out = new Set<number>();
  for (const e of edits) {
    const args = (e as { args?: readonly unknown[] })?.args;
    if (!Array.isArray(args)) continue;
    const parts = new Set<number>();
    let byNumber = false;
    // A leading number, or list of numbers, is the part or the parts the edit is on.
    for (const id of [args[0]].flat()) if (typeof id === 'number') parts.add(id);
    const walk = (v: unknown): void => {
      if (Array.isArray(v)) return v.forEach(walk);
      if (v === null || typeof v !== 'object' || ArrayBuffer.isView(v)) return;
      for (const [k, x] of Object.entries(v)) {
        if (k === 'faces' || k === 'face') byNumber ||= ArrayBuffer.isView(x) || [x].flat().some((n) => typeof n === 'number');
        if (k === 'part' || k === 'id' || k === 'parts' || k === 'ids') for (const id of [x].flat()) if (typeof id === 'number') parts.add(id);
        walk(x);
      }
    };
    walk(args);
    if (byNumber) for (const id of parts) out.add(id);
  }
  return out;
}
const plainNotes = (s: Said): SheetNotes => ({ notes: [...s.notes], uncommitted: s.uncommitted.map((u) => ({ ...u })) });

export class CheckHost {
  private doc: DesignDocument | null = null;
  /** Each change adds one; never goes back, not even when another design is opened. */
  private versionNow = 0;
  /** The version the last open made: a result for a version before it is for a design since replaced. */
  private openedAt = 0;
  private stepVersion = 0;
  /** The version of the last result posted since the open; 0 when none has been. */
  private postedVersion = 0;
  private shapeNotes = false;
  /** The problems the last posted result held; null until the first result after an open. */
  private lastProblems: readonly Problem[] | null = null;
  /** The check that should run: the ticket of the latest request for one, or null when a drag step cancelled it. */
  private wanted: number | null = null;
  private tickets = 0;
  /** The saves for the disk nobody has said the end of, by the request's id: the module's number for each, and the unsaved images it gave. */
  private readonly saves = new Map<number, { readonly save: number; readonly layers: boolean; images: Readonly<Record<string, string>> }>();
  /** The last step, while it is a file taken in (takeOutside) and no save has come since: the file, the step's version and when its first load came. */
  private took: { readonly file: string; readonly version: number; readonly at: number } | null = null;
  private takingNow: 'step' | 'amend' | 'inPlace' | null = null;
  /** The version at which each part was last changed by another than the caller of `handle` (noteChange). */
  private readonly changedByOthers = new Map<number, number>();

  constructor(private readonly o: RustHostOptions) {}

  get document(): DesignDocument | null {
    return this.doc;
  }
  get companionUnreadable(): boolean {
    return this.doc !== null && !this.doc.readable;
  }
  get taking(): 'step' | 'amend' | 'inPlace' | null {
    return this.takingNow;
  }
  get version(): number {
    return this.versionNow;
  }
  get lastStepVersion(): number {
    return this.stepVersion;
  }

  noteChange(): number {
    if (!this.doc) throw new SohError(NO_DESIGN);
    this.stepped();
    const record = this.doc.last?.record;
    if (record) for (const id of [...record.changed, ...record.removed]) this.changedByOthers.set(id, this.versionNow);
    this.requestCheck();
    return this.versionNow;
  }

  /** Refuses edits that name faces by number on a part another has changed since version `seen`: the numbers may be other faces now. */
  private picked(edits: readonly unknown[], seen: number | undefined): void {
    if (seen === undefined) return;
    for (const id of partsNamedWithFaces(edits)) if ((this.changedByOthers.get(id) ?? 0) > seen) throw new SohError(PICK_STALE);
  }

  checked(version: number, result: CheckResult, ms: number): void {
    if (!this.current(version) || version < this.postedVersion) return;
    this.postResult(version, result, ms);
    this.exactWhenSettled(version, result);
  }

  checkFailed(version: number, error: string): void {
    if (!this.current(version)) return;
    this.o.post({ type: 'checksFailed', version, error: error || 'the check failed' });
  }

  /** True when `version` is one of the open document's: made since its open, and not after now. */
  private current(version: number): boolean {
    return this.doc !== null && typeof version === 'number' && version >= this.openedAt && version <= this.versionNow;
  }

  /** Answers one request with one 'reply', and schedules the check a change asks for. A failure of the core itself is thrown on: the design is gone here, and only the caller can open it again. */
  handle(r: HostRequest): void {
    const id = r?.id;
    try {
      this.o.post({ type: 'reply', id, ok: true, ...this.run(r) });
    } catch (e) {
      if (e instanceof CoreLost) throw e;
      const { suggest, noRoom } = e instanceof SohError ? e : ({} as Partial<SohError>);
      this.o.post({ type: 'reply', id, ok: false, error: e instanceof Error ? e.message : String(e), ...(suggest ? { suggest } : {}), ...(noRoom ? { noRoom } : {}) });
    }
  }

  private run(r: HostRequest): Body {
    if (r === null || typeof r !== 'object') throw new SohError('a host request is an object with an id and a type');
    if (r.type === 'open') return this.open(r);
    const doc = this.doc;
    if (!doc) throw new SohError(NO_DESIGN);
    switch (r.type) {
      case 'edit': {
        if (!Array.isArray(r.edits)) throw new SohError('edit: edits must be a list of edits');
        this.readable(r.companion);
        this.picked([...r.edits, ...(r.companion ? [r.companion] : [])], r.seen);
        const a = op('doc.edit', { doc: doc.handle, edits: r.edits, companion: r.companion ?? null, label: r.label, who: USER, follow: false, send: false });
        const change = this.take(doc, a);
        if (change !== null) this.stepVersion = this.versionNow;
        if (r.check === false) this.wanted = null; // a drag step: no check now, and none left pending from before it
        else this.requestCheck();
        if (change !== null) return { version: this.versionNow, change };
        // An edit that changed nothing makes no step, but what core said about it (a merge by distance that found no
        // points close enough) still reaches whoever asked.
        const { notes, warnings } = a.event;
        return { version: this.versionNow, change, ...(notes?.length ? { notes: [...notes] } : {}), ...(warnings?.length ? { noteWarnings: warnings.map((w) => ({ ...w })) } : {}) };
      }
      case 'companionEdit': {
        this.readable(r.edit);
        this.picked([r.edit], r.seen);
        const change = this.take(doc, op('doc.edit', { doc: doc.handle, edits: [], companion: r.edit, label: null, who: USER, follow: false, send: false }));
        if (change) {
          this.stepVersion = this.versionNow;
          this.requestCheck();
        }
        return { version: this.versionNow, change };
      }
      case 'amend': {
        // Only the step the asker made last: any step since (theirs or another's) makes the request stale.
        if (r.version !== this.stepVersion) throw new SohError(AMEND_STALE);
        if (!Array.isArray(r.edits) || (r.edits.length === 0 && r.companion === undefined)) throw new SohError('amend: edits must be a list of one or more edits, or none with a companion edit');
        this.readable(r.companion);
        const change = this.take(doc, op('doc.amend', { doc: doc.handle, edits: r.edits, companion: r.companion ?? null, label: r.label, who: USER, follow: false, send: false }));
        if (change !== null) this.stepVersion = this.versionNow;
        this.requestCheck(); // as an edit's: the client counts on one
        return { version: this.versionNow, change };
      }
      case 'undo':
      case 'redo': {
        // A step taken back to be forgotten is the asker's own, with no redo: not one that came after it.
        if (r.type === 'undo' && r.version !== undefined && r.version !== this.stepVersion) throw new SohError(AMEND_STALE);
        const change = this.take(doc, op(r.type === 'redo' ? 'doc.redo' : r.forget === true ? 'doc.takeBack' : 'doc.undo', { doc: doc.handle, send: false }));
        if (change) {
          this.stepVersion = this.versionNow;
          this.requestCheck();
        }
        return { version: this.versionNow, change };
      }
      // No undo step for the rest: the save stored the files under these names, so every state of the history names them so.
      case 'renameReferences':
      case 'renameLibraryPaths': {
        this.readable();
        if (!isMap(r.renamed, isText)) throw new SohError(`${r.type}: renamed must map each old ${r.type === 'renameReferences' ? 'picture' : 'library'} path to its new one`);
        const change = this.take(doc, op('doc.inPlace', { doc: doc.handle, kind: r.type, renamed: r.renamed, send: false }));
        if (change) this.requestCheck();
        return { version: this.versionNow, change };
      }
      case 'dropSavedSources': {
        this.readable();
        if (!isMap(r.files, isText)) throw new SohError("dropSavedSources: files must map each image's name to the file it is in");
        // They go by the bytes that save took: an image made since under the same name isn't on disk.
        const of = this.saves.get(r.of);
        const images = of?.images ?? {};
        const saved = Object.fromEntries(Object.entries(r.files).flatMap(([f, file]) => (Object.hasOwn(images, f) ? [[f, { file, png: images[f]! }]] : [])));
        const change = this.take(doc, op('doc.inPlace', { doc: doc.handle, kind: 'dropSavedSources', saved, send: false }));
        // Asked once a save: the images go now, and with no layer in it (savedLayers isn't asked then) the whole save.
        if (of?.layers) of.images = {};
        else this.forget(doc, r.of);
        return { version: this.versionNow, change };
      }
      case 'loadLayers': {
        this.readable();
        if (!isMap(r.files, (b) => b instanceof Uint8Array || b === 'missing' || b === 'many')) throw new SohError("loadLayers: files must map each layer's path to its PNG, or to 'missing' or 'many'");
        // A font that can't be used is one that isn't there: the caller has compared the bytes, and the sheets stay as committed.
        for (const f of r.fonts ?? []) {
          try {
            giveOwnFont(f);
          } catch (e) {
            if (e instanceof CoreLost) throw e;
          }
        }
        const { answer, trouble, loaded, older } = op('save.loadLayers', { doc: doc.handle, files: r.files, send: false });
        const change = this.take(doc, answer);
        return { version: this.versionNow, change, trouble: [...trouble] as LayerTrouble[], loaded: [...loaded], older: [...older] };
      }
      case 'commitSheets': {
        if (r.only !== undefined && (!Array.isArray(r.only) || !r.only.every(isText))) throw new SohError('commitSheets: only is a list of texture ids');
        const { design } = doc;
        const { answer, sheets } = op('doc.settle', { doc: doc.handle, what: 'commitSheets', ...(r.only ? { only: r.only } : {}), who: USER, send: false });
        const change = this.take(doc, answer);
        if (doc.design !== design) this.requestCheck();
        return { version: this.versionNow, change, sheets: plainNotes(sheets) };
      }
      case 'takeOutside':
        return this.takeOutside(doc, r);
      case 'savedLayers': {
        this.readable();
        if (!isMap(r.files, (x) => isText(x?.file) && isText(x?.sha256))) throw new SohError("savedLayers: files must map each layer's path to { file, sha256 }");
        const sources = r.sources ?? {};
        if (!isMap(sources, (x) => isText(x) && /^[0-9a-f]{64}$/.test(x))) throw new SohError("savedLayers: sources must map each source file's path to its SHA-256");
        const of = this.saves.get(r.of);
        const moved = r.moved === true;
        // A save no longer known gave no pixels: nothing shown now counts as on disk by its name alone.
        const answer = of
          ? op('save.done', { doc: doc.handle, save: of.save, moved, renamed: {}, written: {}, layers: r.files, sources, libraryPaths: {}, send: false })
          : op('doc.inPlace', { doc: doc.handle, kind: 'savedPixels', files: r.files, pixels: {}, moved, sources, send: false });
        this.saves.delete(r.of);
        return { version: this.versionNow, change: this.take(doc, answer) };
      }
      case 'save':
        return this.save(doc, r);
      case 'setCursor':
        // No version, no check, no step. Taken on an unreadable companion too, in memory only: the save writes no companion
        // there, and its reply says so.
        return { version: this.versionNow, change: null, moved: doc.setCursor(r.at) };
      case 'setShapeNotes': {
        if (typeof r.on !== 'boolean') throw new SohError('setShapeNotes: on must be true or false');
        if (r.on !== this.shapeNotes) {
          this.shapeNotes = r.on;
          this.requestCheck(); // the same version, checked again with the flag
        }
        return { version: this.versionNow, change: null };
      }
      default:
        throw new SohError(`there is no host request named ${JSON.stringify((r as { type?: unknown }).type)}`);
    }
  }

  /** Refuses an edit of a companion that couldn't be read; nothing for an edit that has none of it. */
  private readable(...edit: unknown[]): void {
    if (this.companionUnreadable && (edit.length === 0 || edit[0] !== undefined)) throw new SohError(UNREADABLE_EDIT);
  }

  private stepped(): void {
    this.versionNow++;
    this.stepVersion = this.versionNow;
  }

  /** What the document answered, taken in: the change, or null where the state shown is the one it was, which is no version. */
  private take(doc: DesignDocument, a: Answer | null): ChangeEvent | null {
    if (!a) return null;
    this.o.answered?.(a);
    const change = doc.took(a);
    if (change) this.versionNow++;
    return change;
  }

  private takeOutside(doc: DesignDocument, r: Request<'takeOutside'>): Body {
    this.readable();
    if (!isText(r.file) || !(r.png instanceof Uint8Array) || !['auto', 'use', 'resample'].includes(r.how) || !isText(r.label)) throw new SohError("takeOutside: give the file, its bytes, how ('auto', 'use' or 'resample') and the step's label");
    if (r.check !== undefined && !['load', 'tell', 'doubt'].includes(r.check)) throw new SohError("takeOutside: check is 'load', 'tell' or 'doubt'");
    const now = this.o.now(), last = this.took;
    const merge = r.how === 'auto' && last !== null && last.file === r.file && last.version === this.stepVersion && now - last.at < OUTSIDE_STEP_MS && !doc.canRedo;
    const { answer, inPlace, outside } = op('save.takeOutside', {
      doc: doc.handle, file: r.file, png: r.png, how: r.how, label: r.label,
      into: r.into ? { texture: r.into.texture, layer: r.into.layer, mask: r.into.mask ?? null } : null,
      check: r.check ?? null, only: r.only ?? null, sources: r.sources ?? null, amend: merge, send: false,
    });
    try {
      this.takingNow = 'inPlace';
      this.take(doc, inPlace);
      const amended = answer?.record.how === 'amend';
      this.takingNow = amended ? 'amend' : 'step';
      const change = this.take(doc, answer);
      if (change !== null) {
        this.stepVersion = this.versionNow;
        this.took = { file: r.file, version: this.stepVersion, at: amended ? last!.at : now };
        this.requestCheck();
      }
      return { version: this.versionNow, change, outside: outside.map((x) => ({ ...x })) as OutsideResult[] };
    } finally {
      this.takingNow = null;
    }
  }

  /** A save for the disk as one thing: `save.begin`, with what it settled taken in as a request's change is. `anew`: with a companion of the session's own, where the design's couldn't be read. The caller ends it: `saveDone`, or `save.drop`. */
  beginSave(include: readonly string[], anew = false): SaveOut {
    const doc = this.doc;
    if (!doc) throw new SohError(NO_DESIGN);
    const { design } = doc;
    const out = op('save.begin', { doc: doc.handle, forDisk: true, include, ...(anew ? { anew } : {}), whole: false, send: false });
    this.take(doc, out.answer);
    if (doc.design !== design) this.requestCheck();
    this.took = null;
    return out;
  }

  /** `save.done` of a save of the open design, taken in. `anew`: it began the companion anew, so the design has a readable one from here on. */
  saveDone(written: Omit<SaveDone, 'doc' | 'send'>, anew = false): void {
    if (!this.doc) throw new SohError(NO_DESIGN);
    this.take(this.doc, op('save.done', { ...written, doc: this.doc.handle, send: false }));
    if (anew) this.doc.readable = true;
  }

  private save(doc: DesignDocument, r: Request<'save'>): Body {
    const { design } = doc;
    const forDisk = r.forDisk === true;
    const s = op('save.begin', { doc: doc.handle, forDisk, include: r.include ?? [], whole: r.whole === true, send: false });
    this.take(doc, s.answer);
    if (doc.design !== design) this.requestCheck();
    // What is on disk stays a state of its own: the next file taken in is another step.
    if (forDisk) this.took = null;
    const sheets = s.sheets ? { sheets: plainNotes(s.sheets) } : {};
    const over = s.companionTextOverExisting;
    if (this.companionUnreadable) {
      if (forDisk) op('save.drop', { doc: doc.handle, save: s.save });
      return { version: this.versionNow, change: null, bytes: s.bytes, companionUnreadable: true, companionTextOverExisting: over, warnings: [UNREADABLE_SAVE], libraryRefs: [], ...sheets };
    }
    if (forDisk) {
      this.saves.set(r.id, { save: s.save, layers: s.layers.length > 0, images: s.unsaved });
      // A save that failed is never answered for: only the last few are kept.
      for (const id of [...this.saves.keys()].slice(0, -SAVES)) this.forget(doc, id);
    }
    return {
      version: this.versionNow, change: null, bytes: s.bytes, companionText: s.companionText, companionUnreadable: false, companionTextOverExisting: over, warnings: [],
      libraryRefs: [...s.libraryRefs], unsaved: { ...s.unsaved }, sourceNames: [...s.sourceNames],
      ...(forDisk ? { ...sheets, layers: s.layers.map(({ file, sha256, png }) => ({ file, sha256, ...(png ? { png } : {}) })), layerNames: [...s.layerNames] } : {}),
      ...(s.pixels ? { pixels: { ...s.pixels } } : {}),
    };
  }

  private forget(doc: DesignDocument, id: number): void {
    const of = this.saves.get(id);
    if (!of) return;
    this.saves.delete(id);
    op('save.drop', { doc: doc.handle, save: of.save });
  }

  /** Opens a file with its companion's text; on a refusal the design open before stays open, unchanged. The document before is the caller's to close: a call may still be reading it. */
  private open(r: Request<'open'>): Body {
    const doc = DesignDocument.openFile({ file: r.bytes, on: null, companion: r.companionText ?? null, unreadable: r.companionUnreadable === true, trustUnsaved: r.trustUnsaved === true, held: r.held ?? null, limits: null });
    this.saves.clear();
    this.took = null;
    this.doc = doc;
    this.lastProblems = null;
    this.stepped();
    this.openedAt = this.versionNow;
    this.postedVersion = 0;
    this.requestCheck();
    return { version: this.versionNow, change: null, warnings: [...doc.warnings], ...(doc.facesApart.length ? { facesApart: doc.facesApart.map((f) => ({ ...f })) } : {}), ...(doc.readable ? {} : { companionUnreadable: true }) };
  }

  /**
   * Schedules one check; any earlier one still pending is overtaken by it. An edit's check takes the quick compressed
   * figure (`exactCompressed` false: the level-3 frame where the game makes a level-19 one, seconds on a large payload);
   * exactWhenSettled asks for the exact one after it.
   */
  private requestCheck(exactCompressed = false): void {
    const ticket = ++this.tickets;
    this.wanted = ticket;
    this.o.schedule(() => {
      if (this.wanted !== ticket) return; // overtaken by a later change, or cancelled by a drag step
      this.wanted = null;
      try {
        if (this.o.check) this.o.check({ version: this.versionNow, design: this.doc!.design, shapeNotes: this.shapeNotes, exactCompressed });
        else this.check(exactCompressed);
      } catch (e) {
        if (e instanceof CoreLost) throw e;
        // A check that throws must not take the host down with the document: say so, and leave the document and the last result as they are.
        const error = (e instanceof Error ? e.message : String(e)) || 'the check failed';
        try {
          this.o.post({ type: 'checksFailed', version: this.versionNow, error });
        } catch {
          // the port is gone; nothing left to tell
        }
      }
    });
  }

  private check(exactCompressed: boolean): void {
    const t = this.o.now();
    const version = this.versionNow;
    const result = allChecks(this.doc!.design, { shapeNotes: this.shapeNotes, exactCompressed });
    this.postResult(version, result, this.o.now() - t);
    this.exactWhenSettled(version, result);
  }

  /**
   * After a result whose compressed figure isn't exact, where the exact one could change what it says: when it is for the
   * version now and no other check is waiting (the edits have settled), checks the same version again for the exact
   * figure. A later change overtakes it.
   */
  private exactWhenSettled(version: number, result: CheckResult): void {
    if (version !== this.versionNow || this.wanted !== null) return;
    if (!exactCanMatter(result.compressed)) return;
    this.requestCheck(true);
  }

  /** Posts a result for `version` with its delta against the one posted before it, then its timing. */
  private postResult(version: number, result: CheckResult, ms: number): void {
    const delta = checkDelta(this.lastProblems ?? [], result.problems);
    this.lastProblems = result.problems;
    this.postedVersion = version;
    this.o.post({ type: 'checks', version, result, delta, ms });
    // The part count is the document's now: for a result that ran elsewhere, it is the design of a version at or before this one.
    this.o.post({ type: 'timing', version, ms, parts: op('read.parts', { design: this.doc!.design }).id.length, problems: result.problems.length, shapeNotes: this.shapeNotes });
  }
}

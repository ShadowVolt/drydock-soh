// SPDX-License-Identifier: MIT
// The document worker's server (1b design §5.1): the window's open design, its one undo history, and the Claude tools'
// session over the same document. The page's edits, undo and redo go to a CheckHost; Claude's tool calls run on the
// host's own document, one at a time. Every change, whoever made it, is one 'stepped' with its patch, so the page and the
// check worker both follow the design without being sent it whole. The checks run in the check worker (setChecker):
// nothing here runs allChecks, and no edit waits for a check; only a tool call's answer waits for its own.
//
// The design, its companion and the history are in the core (Rust): one document, which says of each change what it was,
// who made it and what became of the history's states.
import { NOTES_UNREAD } from '../shared/notes-unread';
import { resolve } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { CLAUDE, CoreLost, RustCheckHost, askedSoFar, drop, handleCount, hostFile, op, questions, sectionsOf, PART_CHANGED, type Answer, type Asked, type RustDocument } from '@drydock-soh/core-rs';
import {
  companionPathOf, describeChange, FileRefused, hashOf, librarySources, OpenedAnother, readSketch, rootedFiles, Session, toolName, tools, viewTools, type FileAccess, type StepOwner, type ToolDef, type ToolResult,
} from '@drydock-soh/tools';
import { askedSteps, unitBuffers, type UvDisplayUnit } from '../shared/uv-display';
import { MOD_MCP_TOOLS } from '../shared/mods/mcp-mod-tools';
import { APP_FILE_TOOLS, type Became, type CheckMirrorJob, type DocEvent, type DocRequest, type StepData, type DoorDefaultsAnswer, type HistoryAnswer, type ImagePreviewAnswer, type ImportAnswer, type LaidLayersAnswer, type PackPlanAnswer, type RoomAnswer, type PaintDueAnswer, type PaletteAnswer, type PickAnswer, type PreviewAnswer, type FigureAnswer, type FigureArchetypeAnswer, type PanelFilesAnswer, type PreviewLoadAnswer, type SystemsAnswer, type SystemsView, type StarterAnswer, type SystemsCrewAnswer, type SweepAnswer, type FinalizeAnswer, type UvIslandsAnswer, type TrimUseAnswer, type UvDisplayAnswer, type AtlasPlanAnswer, ATLAS_THUMB_PX } from '../shared/doc-protocol';
import type { LibraryTextureAnswer, OwnTextureAnswer } from '../shared/library-texture';
import { sketchShownFile } from './sketch-file';
import { finalizeAsk, finalizeSays, type FinalizeAsk, type Apart, type FinalizeSaid } from './finalize-run';
import { drawnBy, type DrawAnswer, type DrawAsk } from './draw-run';
import { fitShown, type FitRunAsk, type FitSaid } from './fit-run';
import type { SweepRunAsk, SweepSaid } from './sweep-run';
import { interiorFound, previewFigures } from './interior';
import { forgetCraft } from './interior/placing';
import type { FitAnswer, InteriorAnswer } from '../shared/interior-protocol';
import { largeSeams, type SeamsAnswer, type SeamsAsk } from './seams-run';
import { crewOf, systemsView } from './systems-view';
import { starterVolumes } from './starter-volumes';
import { designBytes } from '../shared/design-bytes';
import { viewFaces } from '../shared/view-faces';
import { trialEdits, type Trial } from './trial-edits';
import type { PackedTopology } from '../shared/packed-topology';
import type { WireAnswer } from '../shared/wire-edges';
import { shipAsItWas } from '../shared/guide';
import { TEXT } from '../shared/text';
import type { DesignShape } from '../shared/report';
import { namesIn } from './names-in';
import { LIBRARY_THUMBNAIL_PX } from '../shared/library';

/** A state as the api's calls take it. */
interface Shown {
  readonly design: api.Design;
  readonly companion: api.Companion;
}
/** The open document, its design and companion by the types of the core the app is typechecked with. */
type OpenDoc = RustDocument & Shown;
const shown = (doc: OpenDoc): Shown => ({ design: doc.design, companion: doc.companion });

export interface DocServerOptions {
  /** `transfer`, when given, lists buffers the event alone holds: the worker hands them over rather than copying them. */
  post(e: DocEvent, transfer?: ArrayBuffer[]): void;
  schedule(fn: () => void): void;
  /** Runs `fn` once nothing else waits: for the work edits leave for later (doc.tidy). Left out, that work waits for the next edit. */
  idle?(fn: () => void): void;
  now(): number;
  log(m: string): void;
  /** How a `files` message becomes the session's FileAccess; default `rootedFiles(root, { outsideHint: hint })` with each `allow` entry allowed. Tests wrap it to hold a read. */
  files?(root: string | null, allow: readonly string[], hint: string): FileAccess;
  /**
   * When given, every event is checked before it is posted (checkedPost), and this is called with where it holds typed
   * arrays that are views into larger buffers (api.sharedBufferViews). Structured clone copies such a view with its
   * whole buffer, which once froze the page on an undo. Tests throw; the worker logs when DRYDOCK_CHECK_BUFFERS=1.
   */
  sharedViews?(where: string[]): void;
  /** Runs the finalize pass in a thread of its own, which `end` ends; left out, it runs here a step a turn. */
  finalize?(ask: FinalizeAsk, hear: (s: FinalizeSaid) => void): Apart;
  /** Finds the seams of parts too large to find them here in a thread of its own, and says once what came of it; left out, they are found here. */
  seams?(ask: SeamsAsk, done: (a: SeamsAnswer) => void): Apart;
  /** Fits a walked space in a thread of its own, which `end` ends; left out, a fit is refused. */
  fit?(ask: FitRunAsk, hear: (s: FitSaid) => void): Apart;
  /** Draws a large picture of Claude's in a thread of its own, and says once what came of it; left out, it is drawn here. */
  draw?(ask: DrawAsk, done: (a: DrawAnswer) => void): Apart;
  /** Works out a turret's map of blocked shots in a thread of its own, which `end` ends; left out, a sweep is refused. */
  sweep?(ask: SweepRunAsk, hear: (s: SweepSaid) => void): Apart;
}

/** `post`, checking each event first: `sharedViews` hears where an event holds views into larger buffers. */
export function checkedPost(
  post: (e: DocEvent, transfer?: ArrayBuffer[]) => void,
  sharedViews: (where: string[]) => void,
): (e: DocEvent, transfer?: ArrayBuffer[]) => void {
  return (e, transfer) => {
    const where = api.sharedBufferViews(e);
    if (where.length > 0) sharedViews(where);
    post(e, transfer);
  };
}

const STOPPED = 'the check worker stopped';
const OUT_OF_STEP = "the check worker's copy of the design went out of step, so it is being loaded again";
/** The core's folders of the game's pictures and of the fonts (core-rs/src/host-files.ts), and the station panels' two (rust: texture/font.rs PANEL_FONTS). */
const PICTURE_FOLDER = 1;
const FONT_FOLDER = 4;
const PANEL_FONTS = ['LiberationSans-Regular.ttf', 'LiberationSans-Bold.ttf'] as const;
const NO_FOLDER = "no project folder is set yet, so files can't be read or written";
const OPENED_DURING_RUN =
  'The user opened another design in this window while this ran, so the change above went with the design that was open before. Call get_design_summary to see the one open now.';
/** The same after a call that changed nothing. */
export const OPENED_MEANWHILE =
  'The user opened another design in this window while this ran. The answer above is about the design that was open before. Call get_design_summary to see the one open now.';
/** A check job failed because the check worker was replaced or its copy is being loaded again: asking again gets an answer. */
class ChecksRestarted extends Error {
  override name = 'ChecksRestarted';
}
/** No checker is coming (main stopped starting the check worker): every check fails with this, at once. */
class ChecksUnavailable extends Error {
  override name = 'ChecksUnavailable';
  constructor() {
    super(TEXT.checks.unavailable);
  }
}

const RUN_HERE: readonly ToolDef[] = Object.freeze([...tools, ...viewTools, ...MOD_MCP_TOOLS.filter((t) => t.name !== 'list_mod_features')].filter((t) => !(APP_FILE_TOOLS as readonly string[]).includes(t.name)));
const BY_NAME = new Map(RUN_HERE.map((t) => [t.name, t]));

/** A job's key among the jobs of one version: its shape-notes and exact flags. */
const jobKey = (shapeNotes: boolean, exact: boolean): string => `${shapeNotes ? 'shape' : 'plain'}/${exact ? 'exact' : 'quick'}`;

/** An edit's name, or for moves that only count as one (withLinked with no groups) theirs: Claude hears of parts moved, not changed. */
const opsOf = (e: api.Edit): readonly string[] => (e.op === 'withLinked' && !(e.args[0] as readonly unknown[]).length ? (e.args[1] as readonly api.Edit[]).map((x) => x.op) : [e.op]);

const message = (e: unknown): string => (e instanceof Error ? e.message : String(e)) || 'unknown error';

/** One check job sent to the check worker: its answer, once in, is kept while its version is the current one. */
interface Job {
  readonly id: number;
  readonly version: number;
  readonly shapeNotes: boolean;
  /** Whether the compressed figure is the exact one (allChecks' exactCompressed): the window's edit checks are quick. */
  readonly exact: boolean;
  answer: { result: api.CheckResult; ms: number } | null;
  readonly promise: Promise<{ result: api.CheckResult; ms: number }>;
  resolve(a: { result: api.CheckResult; ms: number }): void;
  reject(e: Error): void;
}

/** The tool call running now. */
interface Call {
  readonly name: string;
  /** The document open when the call came. */
  readonly started: OpenDoc | null;
  /** The design as Claude's last step of this call left it, or as it was when the handler began. */
  lastSeen: api.Design | null;
}

/** File access that passes each call to the one main last gave; before that, every path is refused. */
class SwappableFiles implements FileAccess {
  current: FileAccess | null = null;
  private refused(): FileRefused {
    return new FileRefused(NO_FOLDER);
  }
  read(path: string, o?: { readonly maxBytes?: number }): Promise<Uint8Array> {
    return this.current ? this.current.read(path, o) : Promise.reject(this.refused());
  }
  locate(path: string): Promise<string> {
    return this.current ? this.current.locate!(path) : Promise.reject(this.refused());
  }
  full(path: string): string {
    if (!this.current) throw this.refused();
    return this.current.full!(path);
  }
  write(path: string, bytes: Uint8Array, o?: { readonly whole?: boolean }): Promise<void> {
    return this.current ? this.current.write(path, bytes, o) : Promise.reject(this.refused());
  }
  storeLayers(...a: Parameters<FileAccess['storeLayers']>): ReturnType<FileAccess['storeLayers']> {
    return this.current ? this.current.storeLayers(...a) : Promise.reject(this.refused());
  }
  writeNew(path: string, bytes: Uint8Array): Promise<boolean> {
    return this.current ? this.current.writeNew(path, bytes) : Promise.reject(this.refused());
  }
  allow(path: string): void {
    this.current?.allow(path);
  }
  check(path: string): void {
    if (!this.current) throw this.refused();
    this.current.check(path);
  }
  sameFile(a: string, b: string): boolean {
    return this.current ? this.current.sameFile(a, b) : resolve(a) === resolve(b);
  }
}

/** A FileAccess that refuses everything with `why` (a project folder that couldn't be used). */
const refusingFiles = (why: string): FileAccess => ({
  read: () => Promise.reject(new FileRefused(why)),
  locate: () => Promise.reject(new FileRefused(why)),
  full: (p) => resolve(p),
  write: () => Promise.reject(new FileRefused(why)),
  writeNew: () => Promise.reject(new FileRefused(why)),
  storeLayers: () => Promise.reject(new FileRefused(why)),
  allow: () => {},
  check: () => {
    throw new FileRefused(why);
  },
  sameFile: (a, b) => resolve(a) === resolve(b),
});

/** The requests that change the document with no step of the user's: parts of a save or an open. */
const IN_PLACE: ReadonlySet<string> = new Set<api.HostRequest['type']>(['renameReferences', 'renameLibraryPaths', 'dropSavedSources', 'loadLayers', 'commitSheets', 'savedLayers', 'save']);

type SavePart = Extract<DocRequest, { type: 'saveBegin' | 'saveDone' }>;

/** Those of them that only take in what is on disk (names, hashes, files read): a state they change is the same state after, saved if it was. A commit isn't one: the disk has it once it is written. */
const FROM_DISK: ReadonlySet<string> = new Set<api.HostRequest['type'] | SavePart['type']>(['renameReferences', 'renameLibraryPaths', 'dropSavedSources', 'loadLayers', 'savedLayers', 'saveDone']);

/** How long one slice of the UV displays' job runs before the worker looks at its other messages (the last step may run past it). */
export const DISPLAY_SLICE_MS = 30;

/** Edits that move no shape and no place: a module swap or the volumes. A preview of only these takes the light path (DocServer.systems). */
const LIGHT_OPS: ReadonlySet<string> = new Set(['setPartModule', 'setModule', 'setVolumes']);
/** The ship page's choices that move no shape and no place either. */
const LIGHT_PROPERTIES: ReadonlySet<string> = new Set(['structure', 'streamlining']);

/** Whether a preview of edit `e` takes the light path: the full checks take seconds on a large ship, and hold up every edit and save meanwhile. */
function light(e: api.Edit): boolean {
  const { op, args } = e as unknown as { op: string; args: readonly unknown[] };
  return LIGHT_OPS.has(op) || (op === 'setDesignProperties' && Object.keys(args[0] as object).every((k) => LIGHT_PROPERTIES.has(k)));
}

/** A question that waits for masks (DocServer.masksReady). */
interface MasksJob {
  /** Before the others: the user is looking at a mask being chosen. */
  readonly first: boolean;
  wanted(): boolean;
  /** Works out one slice; true once all of its masks are there. */
  step(): boolean;
  done(ready: boolean): void;
  fail(e: unknown): void;
}

/** Whether a layer texture `id` shows has a mask by the ship's shape, which is worked out in slices. */
function hasShapeMask(c: api.Companion, id: string, asIf: api.MaskAsIf | null): boolean {
  const s = c.surface;
  const source = s?.textures.find((t) => t.id === id)?.source;
  const layers = source && 'stack' in source ? s!.stacks?.[source.stack]?.layers ?? [] : [];
  return layers.some((l) => {
    const mask = asIf?.layer === l.id ? asIf.mask : l.mask;
    return l.visible && !!mask && 'rules' in mask;
  });
}

export class DocServer {
  /** The tools this server runs: tools + viewTools without APP_FILE_TOOLS. For the worker and its tests; main lists the tools itself from @drydock-soh/tools and never imports this class. */
  static readonly toolNames: readonly string[] = Object.freeze(RUN_HERE.map((t) => t.name));

  private readonly host: RustCheckHost;
  /** Every event leaves through here: o.post, checked when o.sharedViews is given. */
  private readonly post: (e: DocEvent, transfer?: ArrayBuffer[]) => void;
  private readonly files = new SwappableFiles();
  private readonly session: Session;
  private readonly makeFiles: (root: string | null, allow: readonly string[], hint: string) => FileAccess;

  /** This server's run: no mark from a worker before a restart equals one after it. */
  private readonly run = Math.random().toString(36).slice(2, 10);

  /** The page request being handled now: its steps are the user's. */
  private handling: api.HostRequest | SavePart | null = null;
  private seq = 0;
  /** The state before the next step: the patch is measured from it. */
  private before: { readonly design: api.Design; readonly companion: api.Companion } | null = null;
  /** The label of the step an undo would have taken back before the request being handled: what a forgotten step was called. */
  private undoWas: string | null = null;
  private stopListening: (() => void) | null = null;
  /** The core failed: the design is gone from here, and nothing more is posted (coreLost). */
  private dead = false;
  private tidying = false;

  /** The part the page's edit mode is open on, or null: a step that changes it carries its welded view. */
  private editing: number | null = null;
  private busy = false;
  private busyWaiters: (() => void)[] = [];
  private chain: Promise<void> = Promise.resolve();
  private call: Call | null = null;

  private port: api.PortLike | null = null;
  private stopPort: (() => void) | null = null;
  private jobIds = 0;
  /** Every job sent and not yet answered, by id. */
  private readonly out = new Map<number, Job>();
  /** The jobs of `jobsVersion`, by shape-notes and exact flags (jobKey): a second ask for one of them takes the same job. */
  private readonly jobs = new Map<string, Job>();
  private jobsVersion = -1;
  /** The window's job in flight (at most one), and the one that came due meanwhile (only the newest is kept). */
  private windowJob: { token: number; version: number } | null = null;
  private windowTokens = 0;
  private waiting: { shapeNotes: boolean; exact: boolean } | null = null;
  /** The shape-notes and exact flags of the window's last job: a re-asked check uses them. */
  private windowShapeNotes = false;
  private windowExact = false;
  /** The job whose answer the window was last given: the same answer is not handed to the host twice. */
  private handed: Job | null = null;
  /** The check workers were restarted during a drag: the window's check is asked for when it ends. */
  private askAfterBusy = false;
  /** Main said no checker is coming: every check, waiting or new, fails at once with ChecksUnavailable. */
  private noChecker = false;

  constructor(private readonly o: DocServerOptions) {
    this.makeFiles =
      o.files ??
      ((root, allow, hint) => {
        const f = rootedFiles(root, { outsideHint: hint, beside: () => this.session.designFolder() });
        for (const a of allow) f.allow(a);
        return f;
      });
    const post = o.sharedViews ? checkedPost((e, t) => o.post(e, t), (where) => o.sharedViews!(where)) : (e: DocEvent, t?: ArrayBuffer[]): void => o.post(e, t);
    this.post = (e, t) => {
      if (!this.dead) post(e, t);
    };
    this.host = new RustCheckHost({
      post: (e) => this.post(this.marked(e as api.HostEvent)),
      answered: (a) => this.changedInPlace(a),
      schedule: (fn) => this.o.schedule(fn),
      now: () => this.o.now(),
      check: (job) => this.windowDue(job.shapeNotes, job.exactCompressed),
    });
    this.session = new Session(this.files, { onListenerError: (e) => this.o.log(`a tool's document listener failed: ${message(e)}`) });
    // A tool's check is the window's job for the same version; when its compressed figure is the quick one and the game's
    // own could change the answer, it waits for the exact check of that version (the window's, once the edits settle, or
    // its own).
    this.session.checker = (opts) => this.exactCheckAt(this.host.version, opts.shapeNotes ?? false);
    if (o.draw) this.session.drawer = drawnBy((ask, done) => o.draw!(ask, done));
    this.session.stepOwner = (which) => {
      const { steps, at } = this.historyList();
      return steps[which === 'undo' ? at - 1 : at]?.by ?? null;
    };
  }

  private get doc(): OpenDoc | null {
    return this.host.document as unknown as OpenDoc | null;
  }

  /**
   * The core failed in a call (core-rs onLost), and the design, its history and every handle went with it. The page and
   * main are told, with what was asked of the document so far; whoever runs this server ends it, and the page opens the
   * design it shows in a new one.
   */
  coreLost(e: CoreLost): void {
    if (this.dead) return;
    const doc = this.doc;
    this.post({ type: 'coreLost', reason: e.message, asked: askedText(askedSoFar(doc?.handle)) });
    this.dead = true;
  }

  /** How many designs, trials, documents and companions the core holds, to the log: one that only grows is a leak. */
  logHandles(): void {
    if (this.dead || !this.doc) return;
    const [designs, trials, documents, companions] = handleCount();
    this.o.log(`the core holds ${designs} designs, ${trials} trials, ${documents} documents and ${companions} companions`);
  }

  handle(m: DocRequest): void {
    if (this.dead || m === null || typeof m !== 'object') return;
    try {
      this.handled(m);
    } catch (e) {
      // Told by coreLost: there is no design here to answer about.
      if (!(e instanceof CoreLost)) throw e;
    }
  }

  private handled(m: DocRequest): void {
    switch (m.type) {
      case 'view':
        this.session.view = m.view;
        return;
      case 'editing':
        this.editing = typeof m.part === 'number' ? m.part : null;
        return;
      case 'unsaved':
        this.session.saved = null;
        return;
      case 'pick':
        this.pick(m);
        return;
      case 'preview':
        this.preview(m);
        return;
      case 'wire':
        this.wire(m);
        return;
      case 'doorDefaults':
        this.doorDefaults(m);
        return;
      case 'holdImport':
        if (Number.isInteger(m.id) && m.data instanceof Uint8Array) this.held.set(m.id, m.data);
        return;
      case 'dropImport':
        this.held.delete(m.id);
        forgetCraft(m.id);
        return;
      case 'importReport':
        this.importReport(m);
        return;
      case 'history':
        if (Number.isInteger(m.id)) this.post({ type: 'historyList', id: m.id, ...this.historyList() });
        return;
      case 'libraryTexture':
        this.libraryTexture(m);
        return;
      case 'effectFrame':
        this.effectFrame(m);
        return;
      case 'ownTexture':
        void this.ownTexture(m);
        return;
      case 'paletteReport':
        this.paletteReport(m);
        return;
      case 'systems':
        this.systems(m);
        return;
      case 'systemsStarter':
        this.systemsStarter(m);
        return;
      case 'systemsCrew':
        void this.systemsCrew(m);
        return;
      case 'previewImage':
        this.previewImage(m);
        return;
      case 'planPack':
        this.planPack(m);
        return;
      case 'roomOffers':
        this.roomOffers(m);
        return;
      case 'paintDue':
        void this.paintDue(m);
        return;
      case 'laidLayers':
        void this.laidLayers(m);
        return;
      case 'uvIslands':
        this.uvIslands(m);
        return;
      case 'trimUse':
        this.trimUse(m);
        return;
      case 'uvDisplay':
        this.uvDisplay(m);
        return;
      case 'planAtlas':
        this.planAtlas(m);
        return;
      case 'finalizePlan':
        this.finalizePlan(m);
        return;
      case 'interior':
        this.interior(m);
        return;
      case 'fitWalked':
        this.fitWalked(m);
        return;
      case 'fitStop':
        if (this.fitting?.id === m.id) this.fitting.end({ ok: false, stale: true });
        return;
      case 'sweep':
        this.sweep(m);
        return;
      case 'sweepStop':
        if (this.sweeping?.id === m.id) this.sweeping.end({ ok: false, stale: true });
        return;
      case 'finalizeStop':
        if (this.finalizing?.id === m.id) this.finalizing.end({ ok: false, refused: TEXT.finalize.stopped });
        return;
      case 'previewLoad':
        this.previewLoad(m);
        return;
      case 'panelFiles':
        this.panelFiles(m.id);
        return;
      case 'figure':
        this.figure(m);
        return;
      case 'figureArchetype':
        this.figureArchetype(m);
        return;
      case 'whole':
        this.whole(m.id);
        return;
      case 'saveBegin':
      case 'saveDone':
        this.savePart(m);
        return;
      case 'saveText':
        this.saveText(m);
        return;
      case 'saveDrop':
        this.dropSave(m.save);
        return;
      case 'thumbnail':
        this.thumbnail(m);
        return;
      case 'busy':
        this.busy = m.on === true;
        if (!this.busy) {
          if (this.askAfterBusy) {
            this.askAfterBusy = false;
            if (this.doc && this.windowJob === null) this.sendWindow(this.windowShapeNotes, this.windowExact);
          }
          for (const w of this.busyWaiters.splice(0)) w();
        }
        return;
      case 'tool':
        this.tool(m);
        return;
      case 'files':
        try {
          this.files.current = this.makeFiles(m.root, m.allow ?? [], m.hint ?? '');
          this.session.projectRoot = m.root;
        } catch (e) {
          this.session.projectRoot = null;
          this.o.log(`the project folder couldn't be used: ${message(e)}`);
          // Plain words for Claude, naming no folder; the system's reason is in the log.
          this.files.current = refusingFiles(TEXT.claude.projectMissing);
        }
        return;
      case 'meta':
        this.session.path = m.path;
        this.session.companionPath = m.path === null ? null : companionPathOf(m.path);
        return;
      case 'snapshot':
        // Asked for by a timer while the user works: one that can't be made (a text past the longest string) is answered
        // with why, and the worker goes on with the design it holds.
        try {
          this.post(this.snapshot(m.id));
        } catch (e) {
          this.post({ type: 'snapshot', id: m.id, bytes: null, seq: this.seq, failed: message(e) });
        }
        return;
      case 'shape':
        this.post({ type: 'shape', id: m.id, shape: this.designShape() });
        return;
      case 'layerStates':
        this.post({ type: 'layerStates', id: m.id, layers: this.doc?.layerStates() ?? [] });
        return;
      case 'checksUnavailable':
        this.checksUnavailable();
        return;
      default:
        this.hostRequest(this.withLibrary(this.withHeld(m)));
    }
  }

  /**
   * The design's bytes for its recovery copy, its step count, and its companion's text with the 3D cursor to keep beside
   * the copy. One that couldn't be read at open is never written: a line that says so goes there, which no reader takes for a
   * companion, so a design made of the copy leaves that file alone too.
   */
  private snapshot(id: number): Extract<DocEvent, { type: 'snapshot' }> {
    const doc = this.doc;
    if (!doc) return { type: 'snapshot', id, bytes: null, seq: this.seq, companionText: null };
    // With the 3D cursor, which the document keeps beside its companion: the copy reopens with it where it was.
    // With the texture list's unsaved images too (Surface B, R32): a crash before the save keeps the relaid pixels' source.
    // And the pixels of the paint layers the files on disk don't hold (Surface C): each tile is packed once, so a copy
    // costs the tiles changed since the one before.
    const { bytes, companionText, leftOut } = op('save.recovery', { doc: doc.handle });
    return { type: 'snapshot', id, bytes, seq: this.seq, companionText: this.host.companionUnreadable ? NOTES_UNREAD : companionText, ...(leftOut.length ? { companionLeftOut: [...leftOut] } : {}) };
  }

  /** The design as numbers for the diagnostics; null with none open or when it can't be counted. */
  private designShape(): DesignShape | null {
    const doc = this.doc;
    if (!doc) return null;
    try {
      const t = questions.partTable(doc.design);
      const byType: Record<string, number> = {};
      for (const type of Array.from(t.type)) {
        const name = api.partTypeName(type);
        byType[name] = (byType[name] ?? 0) + 1;
      }
      const ft = (b: { min: readonly number[]; max: readonly number[] } | null): [number, number, number] | null =>
        b === null ? null : [b.max[0]! - b.min[0]!, b.max[1]! - b.min[1]!, b.max[2]! - b.min[2]!];
      const box = api.designExtents(doc.design);
      return {
        parts: t.id.length,
        byType,
        triangles: api.designTriangleCount(doc.design),
        hullFt: ft(box.hull),
        modelFt: ft(box.model),
        fileBytes: designBytes(doc.design).length,
        names: namesIn([doc.design.name, doc.design.archName, ...t.groups], doc.companion),
      };
    } catch (e) {
      this.o.log(`the design couldn't be counted for the diagnostics: ${message(e)}`);
      return null;
    }
  }

  /** The check worker's port: now, and again after a new check worker was started. The current design is loaded into it. */
  setChecker(port: api.PortLike): void {
    this.noChecker = false;
    this.stopPort?.();
    this.port = port;
    this.stopPort = port.listen((a) => this.answered(port, a as api.CheckAnswer));
    this.restartChecks(STOPPED);
  }

  // ------------------------------------------------------------------ the page's requests

  private hostRequest(r: api.HostRequest): void {
    const opened = this.doc;
    // A file another program saved never lands in the middle of a drag: it waits for its end, as a tool call does.
    if (r.type === 'takeOutside' && this.busy) {
      this.busyWaiters.push(() => {
        if (this.doc === opened) this.hostRequest(r);
        else this.post({ type: 'reply', id: r.id, ok: false, error: TEXT.document.closedHost });
      });
      return;
    }
    // A drag step: the window's waiting job goes, so no check runs for a drag; its last step asks for one.
    if (r.type === 'edit' && r.check === false) this.waiting = null;
    this.handling = r;
    this.undoWas = opened?.undoLabel ?? null;
    this.becameNow = {};
    try {
      this.host.handle(r as never);
    } finally {
      this.handling = null;
    }
    const doc = this.doc;
    if (r.type === 'open' && doc !== null && doc !== opened) {
      this.stopListening?.();
      // The files held for the design before go with it: a panel open on it closes as the page opens another.
      this.held.clear();
      forgetCraft();
      this.finalizing?.check();
      this.fitting?.check();
      this.sweeping?.check();
      this.session.attach(doc as unknown as api.DesignDocument, null, { companionUnreadable: this.host.companionUnreadable });
      // A preview waiting for the next turn asked about the design that was open: it is answered now, unrun.
      const waiting = this.previewWaiting;
      this.previewWaiting = null;
      if (waiting) this.previewed(waiting.id, { ok: false, stale: true });
      this.before = shown(doc);
      // The steps the page doesn't ask for are the tools'.
      doc.by(CLAUDE);
      this.stopListening = doc.onChange((change) => {
        try {
          this.step(doc, change as api.ChangeEvent);
        } catch (e) {
          if (e instanceof CoreLost) return; // told by coreLost
          this.o.log(`a step couldn't be posted: ${message(e)}`);
        }
      });
      this.send({ type: 'load', bytes: r.bytes });
      this.whole(null, r.bytes);
      // The tool calls that wait may still be reading the design before: it is let go after them.
      if (opened) this.letGo(opened);
      this.logHandles();
    }
  }

  // ------------------------------------------------------------------ a save, as one thing

  /**
   * The saves under way, by the number the page and main know them by: the document each is of, the core's own number for
   * it, and the design in its file. A number is never given twice, not by a worker started again either, so what main asks
   * in the middle of a write is answered for that very save or refused.
   */
  private readonly saves = new Map<number, { readonly doc: OpenDoc; readonly save: number; readonly design: api.Design; readonly mark: string; readonly file: string; readonly anew: boolean }>();
  private lastSave = Math.floor(Math.random() * 2 ** 40);
  /** A design no longer open whose save main is still writing: it is let go once its companion's text was asked for. */
  private leaving: OpenDoc | null = null;

  /** The start and the end of a save of the open design, asked by the page: each answered once, refused with nothing changed. */
  private savePart(m: SavePart): void {
    this.handling = m;
    this.becameNow = {};
    try {
      if (m.type === 'saveBegin') this.saveBegin(m);
      else this.saveDone(m);
    } catch (e) {
      if (e instanceof CoreLost) throw e; // told by coreLost, and the page's ask ends with the worker
      this.post({ type: 'saveAnswer', id: m.id, ok: false, error: message(e) });
    } finally {
      this.handling = null;
    }
  }

  private saveBegin(m: Extract<SavePart, { type: 'saveBegin' }>): void {
    const s = this.host.beginSave(m.include, m.anew === true);
    const doc = this.doc!;
    const save = ++this.lastSave;
    this.saves.set(save, { doc, save: s.save, design: doc.design, mark: doc.mark, file: hashOf(s.bytes), anew: m.anew === true && s.readable === true });
    // The core keeps its last four: those before are gone there too.
    for (const n of [...this.saves.keys()].slice(0, -4)) this.dropSave(n);
    this.post({
      type: 'saveAnswer', id: m.id, ok: true, onDisk: this.onDisk(doc),
      begun: {
        save, bytes: s.bytes, mark: `${this.run}.${s.mark}`, unreadable: this.host.companionUnreadable && s.readable !== true,
        companion: { companionText: s.companionText, companionTextOverExisting: s.companionTextOverExisting },
        libraryRefs: s.libraryRefs, sourceNames: s.sourceNames, unsaved: s.unsaved, layers: s.layers, layerNames: s.layerNames, sheets: s.sheets,
      },
    });
  }

  /** The save is on disk: every state of the history takes the names and hashes of what was written. */
  private saveDone(m: Extract<SavePart, { type: 'saveDone' }>): void {
    const of = this.saves.get(m.written.save);
    if (!of || of.doc !== this.doc) throw new Error(TEXT.save.replaced);
    // The file has the design whatever the core makes of the names.
    this.saved = { design: of.design, file: of.file, bytes: of.file };
    // The state in the file is the saved one, whatever edit came since, and stays it under the names it takes in (changedInPlace).
    this.session.saved = of.mark;
    this.host.saveDone({ ...m.written, save: of.save }, of.anew);
    if (of.anew) this.session.companionUnreadable = false;
    // The tools' session hears of it too, or Claude is told the design has unsaved changes.
    const path = m.path ?? this.session.path;
    if (path !== null) {
      try {
        this.session.savedTo(path, m.left !== true, this.session.saved);
      } catch (e) {
        if (e instanceof CoreLost) throw e;
        this.o.log(`the tools couldn't be told of a save: ${message(e)}`); // the file is written all the same
      }
    }
    this.saves.delete(m.written.save);
    this.post({ type: 'saveAnswer', id: m.id, ok: true, done: true, onDisk: this.onDisk(of.doc), ...this.became() });
  }

  /** Main has written a save's other files, and asks for the companion that names them. */
  private saveText(m: Extract<DocRequest, { type: 'saveText' }>): void {
    const of = this.saves.get(m.written.save);
    try {
      if (!of) throw new Error(TEXT.save.workerStopped);
      this.post({ type: 'saveTexts', id: m.id, ok: true, texts: op('save.text', { ...m.written, save: of.save, doc: of.doc.handle, send: false }) });
    } catch (e) {
      if (e instanceof CoreLost) throw e; // main hears of it as the worker ends
      this.post({ type: 'saveTexts', id: m.id, ok: false, error: message(e) });
    }
    // Its page has moved on to another design, so nothing more is asked of this one.
    if (of && of.doc === this.leaving) this.closeLeaving();
  }

  /** Ends a save that wasn't written, or that nobody will say the end of. One that isn't there is no fault. */
  private dropSave(n: number): void {
    const of = this.saves.get(n);
    this.saves.delete(n);
    if (of) op('save.drop', { doc: of.doc.handle, save: of.save });
  }

  /** Lets a design go that isn't open anymore: after the tool calls that wait, which may still be reading it, and after a save of it that main is writing. */
  private letGo(doc: OpenDoc): void {
    this.closeLeaving();
    if ([...this.saves.values()].some((s) => s.doc === doc)) this.leaving = doc;
    else this.closeSoon(doc);
  }
  private closeLeaving(): void {
    const doc = this.leaving;
    this.leaving = null;
    if (!doc) return;
    for (const [n, s] of [...this.saves]) if (s.doc === doc) this.saves.delete(n);
    this.closeSoon(doc);
  }
  private closeSoon(doc: OpenDoc): void {
    this.chain = this.chain.then(() => doc.close()).catch((e) => this.o.log(`the design before couldn't be let go: ${message(e)}`));
  }

  /** The layer files that hold the pixels shown now. */
  private onDisk(doc: OpenDoc): string[] {
    return doc.layerStates().filter((l) => l.loaded && !l.changed).map((l) => l.file);
  }

  /** The host's post, with the mark added to the ok reply of the open or save being handled. */
  private marked(e: api.HostEvent): DocEvent {
    const r = this.handling;
    if (e.type !== 'reply' || !e.ok || r === null || e.id !== r.id) return e;
    const doc = this.doc;
    const onDisk = (IN_PLACE.has(r.type) || r.type === 'takeOutside') && doc ? { onDisk: this.onDisk(doc) } : {};
    if (r.type === 'open' || r.type === 'save') {
      // The bytes the file on disk holds now (as read, or as this save makes them), with the design they are of.
      const b = r.type === 'open' ? r.bytes : (e as { bytes?: unknown }).bytes;
      this.saved = doc && b instanceof Uint8Array ? { design: doc.design, file: hashOf(b), bytes: r.type === 'save' ? hashOf(b) : null } : null;
      return { ...e, mark: this.mark(), ...onDisk };
    }
    return IN_PLACE.has(r.type) || r.type === 'takeOutside' ? { ...e, ...this.became(), ...onDisk } : e;
  }

  /** The states the request being handled changed in place, when it takes in what is on disk (FROM_DISK), by their mark before: gathered until they are told (became). */
  private becameNow: Record<string, string> = {};

  /** What the document answered to a part of the request being handled. */
  private changedInPlace(a: Answer): void {
    if (this.handling === null || !FROM_DISK.has(this.handling.type)) return;
    this.session.follow(a.became);
    for (const [was, now] of a.became) {
      const [from, to] = [`${this.run}.${was}`, `${this.run}.${now}`];
      // One changed twice before it is told is told once.
      const known = Object.keys(this.becameNow).find((k) => this.becameNow[k] === from);
      this.becameNow[known ?? from] = to;
    }
  }

  /** The states that request has changed since it began, or since this was last asked, by their mark before. */
  private became(): { became?: Became } {
    const became = this.becameNow;
    this.becameNow = {};
    return Object.keys(became).length ? { became } : {};
  }

  /** The document's state, as a mark: equal only for the same design and companion in this run. */
  private mark(): string {
    return `${this.run}.${this.doc?.mark ?? 'none'}`;
  }

  /** One change to the document, from the page or from a tool: the one place steps come from. */
  private step(doc: OpenDoc, change: api.ChangeEvent): void {
    const now = shown(doc);
    const before = this.before ?? now;
    this.before = now;
    const { how, who } = doc.last!.record;
    // The check worker's copy first, so a job sent after this is for this design.
    const data = this.stepData(before, now);
    if (data) this.send({ type: 'patchBytes', patch: data.patch });
    else this.send({ type: 'load', bytes: doc.save() });
    if (shipAsItWas(change)) this.finalizing?.ticked();
    this.finalizing?.check();
    this.fitting?.check();
    this.sweeping?.check();
    const r = this.handling;
    // Part of a save or an open (a commit, files loaded, written or stored under new names): no step, every state in its place.
    // A file taken in is a step, the last one made again, or only its new hash.
    const inPlace = how === 'settled' || how === 'inPlace';
    const by = who === CLAUDE ? 'claude' : 'user';
    let version: number;
    let stepVersion: number;
    let said: string | undefined;
    if (r !== null) {
      // The host counts the change once apply returns: the reply to this request carries this version.
      version = this.host.version + 1;
      // That moves no step: an amend is still taken at the version of the step before it.
      stepVersion = inPlace ? this.host.lastStepVersion : version;
      const { hand } = this.session;
      // A forgotten step (a drag put back) is named itself: the redo that came back is an older step.
      if (how === 'undo' || how === 'takenBack') hand.undo((how === 'undo' ? doc.redoLabel : this.undoWas) ?? 'a step', by, change, before.design, now.design);
      else if (how === 'redo') hand.redo(doc.undoLabel ?? 'a step', by, change, before.design, now.design);
      else if (r.type === 'edit' || r.type === 'amend') hand.edit([...r.edits.flatMap(opsOf), ...(r.companion ? [r.companion.op] : [])], change, before.design, now.design);
      else if (r.type === 'companionEdit') hand.edit([r.edit.op], change, before.design, now.design);
      else if (r.type === 'takeOutside' && !inPlace) hand.edit(['setLayerImage'], change, before.design, now.design);
      // A save's own change (the hull volume settled, paint committed): not the user's, so what Claude saw moves with it.
      if (r.type === 'save' || r.type === 'saveBegin' || r.type === 'commitSheets') {
        this.session.savedInPlace(before.design, now.design);
        if (this.call && this.call.lastSeen === before.design) this.call.lastSeen = now.design;
      }
    } else {
      version = this.host.noteChange();
      stepVersion = version;
      const call = this.call;
      said = `Claude, ${call?.name ?? 'a tool'}: ${describeChange(change)}`;
      this.session.callChanged = true;
      if (call && this.doc === call.started) {
        call.lastSeen = now.design;
        this.session.hand.carry();
      }
    }
    const weld = this.weldOf(doc);
    const same = {
      seq: ++this.seq, version, stepVersion, mark: this.mark(), undoLabel: doc.undoLabel, redoLabel: doc.redoLabel, ...(said !== undefined ? { said } : {}), ...(weld ? { weld } : {}), ...this.became(),
    };
    this.post({ type: 'stepped', ...same, by: r !== null ? 'user' : 'claude', record: doc.last!.record, ...(data ? { data } : {}) }, data?.patch ? [data.patch.buffer as ArrayBuffer] : undefined);
    if (!data) this.whole(null);
    this.letStateGo(before, now);
    this.tidySoon(doc);
  }

  /**
   * Lets the state before a step go, now that the step is told: the engine does it too, but it sees only a small object and
   * not the parts behind it, so in a drag it leaves hundreds. Kept are those somebody here reads later: a save's, the
   * session's own, and all of them while a tool runs, as its handler may have any.
   */
  private letStateGo(was: Shown, now: Shown): void {
    if (this.call !== null) return;
    const kept: object[] = [now.design, now.companion, api.EMPTY_COMPANION];
    if (this.saved) kept.push(this.saved.design);
    for (const s of this.saves.values()) kept.push(s.design);
    for (const x of [was.design, was.companion]) if (!kept.includes(x) && !this.session.holds(x)) drop(x);
  }

  /** What a page on Rust and the check worker follow a step with; undefined when memory has no room for it, and they load the design again. */
  private stepData(before: Shown, now: Shown): StepData | undefined {
    try {
      return op('mirror.diff', { before, after: now } as never) as StepData;
    } catch (e) {
      if (e instanceof CoreLost) throw e;
      this.o.log(`a step couldn't be told as a patch: ${message(e)}`);
      return undefined;
    }
  }

  /** The whole state for a page on Rust: at an open (`id` null), for a copy that lost its place, and after a step too big to tell. */
  private whole(id: number | null, file?: Uint8Array): void {
    const doc = this.doc;
    if (!doc) return;
    const { companion } = shown(doc);
    // The file has no place for the joined faces, so they go beside it.
    const faces = op('mirror.faces', { on: doc.handle });
    this.post({
      type: 'whole', id, seq: this.seq, version: this.host.version, mark: this.mark(),
      // A file with its notes inside is handed over cut from them, and a view would take the whole of it along.
      file: file === undefined ? doc.save() : file.byteLength === file.buffer.byteLength ? file : file.slice(),
      sections: [...sectionsOf(companion as never), ...(faces ? [faces] : [])], pixels: companion.surface?.pixels ?? {}, images: companion.surface?.unsaved ?? {}, cursor: [...doc.cursor],
    });
  }

  /** The work edits leave for later (packing the older undo steps, letting go of those past what the history holds), a piece at a time once nothing else waits. */
  private tidySoon(doc: OpenDoc): void {
    if (this.tidying || !this.o.idle) return;
    this.tidying = true;
    this.o.idle(() => {
      this.tidying = false;
      if (!this.dead && this.doc === doc && doc.tidy().more) this.tidySoon(doc);
    });
  }

  /**
   * The welded view of the part the page's edit mode is open on, when the change just made is one of its faces; else null.
   * Welding a 50 000-triangle part would hold the page's pointer up.
   */
  private weldOf(doc: OpenDoc): PackedTopology | null {
    const id = this.editing;
    if (id === null) return null;
    const { added, changed, what } = doc.last!.record;
    const at = changed.indexOf(id);
    if (at < 0 ? !added.includes(id) : (what[at]! & ~PART_CHANGED.header) === 0) return null;
    try {
      return questions.topology(doc.handle, id);
    } catch (e) {
      if (e instanceof CoreLost) throw e;
      this.o.log(`the welded view of part ${id} could not be made: ${message(e)}`);
      return null;
    }
  }

  /**
   * Edit mode's loop or Select Similar on part `m.part`, worked out here on core's welded view, which this worker
   * already holds after each step (weldOf), so the page doesn't weld the part again: about 450 ms on a 50 000-triangle
   * part after each step (Task 10 review F-1). Answered stale when the design here is no longer the one the page asked
   * about (a step is on its way to it), and with core's refusal when there is no loop there.
   */
  private pick(m: Extract<DocRequest, { type: 'pick' }>): void {
    const answer = (a: PickAnswer): void => this.post({ type: 'picked', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    try {
      // The faces the view draws (shared/view-faces.ts), so the wire and the drawn buffer agree face for face.
      // A walked space, hull void or barrier isn't drawn: its own.
      const part = api.getPart(doc.design, m.part);
      const faces = part ? (viewFaces(doc.design, m.part)?.faces ?? (part.kind === 'path' ? undefined : api.facesOf(doc.design, m.part))) : undefined;
      if (!faces) throw new Error(`there is no part ${m.part} with faces`);
      const a = m.ask;
      if (a.kind === 'similar') return answer({ ok: true, faces: api.similarFaces(faces, a.seeds, a.by) });
      if (a.kind === 'edgeLoop') return answer({ ok: true, edges: api.edgeLoop(faces, a.edge) });
      return answer({ ok: true, faces: api.faceLoop(faces, a.edge) });
    } catch (e) {
      answer({ ok: false, refused: message(e) });
    }
  }

  // ------------------------------------------------------------------ File › Import's held file

  /** File › Import's files, by the page's token, from holdImport to dropImport or the next open. */
  private readonly held = new Map<number, Uint8Array>();

  /**
   * The edits with each importMesh whose data is `{ held: token }` given the held bytes, so the file crosses from the page
   * once. A token with no file held is left as it is, and core refuses the edit (its data isn't bytes).
   */
  private heldEdits(edits: readonly api.Edit[]): api.Edit[] {
    return edits.map((e) => {
      const data = (e as { op?: unknown; args?: unknown[] }).op === 'importMesh' ? e.args[0] : undefined;
      const token = data !== null && typeof data === 'object' && !(data instanceof Uint8Array) ? (data as { held?: unknown }).held : undefined;
      const bytes = typeof token === 'number' ? this.held.get(token) : undefined;
      return bytes ? ({ ...e, args: [bytes, ...e.args.slice(1)] } as api.Edit) : e;
    });
  }

  /** A page edit or amend with its held files put in (heldEdits); any other request as it came. */
  private withHeld(r: api.HostRequest): api.HostRequest {
    return (r.type === 'edit' || r.type === 'amend') && Array.isArray(r.edits) && this.held.size ? { ...r, edits: this.heldEdits(r.edits) } : r;
  }

  /**
   * A page edit that starts layers on one of the game's own textures, or puts one in a strip of a trim sheet, with that
   * texture's picture put in: the page has none, and core holds no copy. What the page sent stays; any other request goes as it came.
   */
  private withLibrary(r: api.HostRequest): api.HostRequest {
    const doc = this.doc;
    // Both have their options, `sources` among them, as the second argument.
    const takes = (e: api.Edit): boolean => (e?.op === 'startStack' || e?.op === 'setTrimSheet') && Array.isArray(e.args);
    if (!doc || (r.type !== 'edit' && r.type !== 'amend') || !Array.isArray(r.edits) || !r.edits.some(takes)) return r;
    const list = api.surfaceOf(doc.design, doc.companion);
    const edits = r.edits.map((e) => {
      const game = takes(e) ? librarySources([e], doc.design, list) : null;
      if (!game?.size) return e;
      const opts = (e.args[1] ?? {}) as { sources?: Record<string, Uint8Array> };
      return { ...e, args: [e.args[0], { ...opts, sources: { ...Object.fromEntries(game), ...opts.sources } }] } as api.Edit;
    });
    return { ...r, edits };
  }

  /**
   * api.previewImport on the held file with the page's options, on the design as the page shows it: stale when the
   * design here is no longer that one, TEXT.importer.lost when no file is held under the token, else the report or
   * core's refusal.
   */
  private importReport(m: Extract<DocRequest, { type: 'importReport' }>): void {
    const answer = (a: ImportAnswer): void => this.post({ type: 'importReported', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    const data = this.held.get(m.held);
    if (!data) return answer({ ok: false, refused: TEXT.importer.lost });
    try {
      answer({ ok: true, report: api.previewImport(doc.design, data, m.opts) });
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`an import report failed: ${message(e)}`);
      answer({ ok: false, refused: message(e) });
    }
  }

  // ------------------------------------------------------------------ the Surface tab (Surface A Task 5)

  /**
   * The palette as the Surface tab shows it (api.paletteReport) for the design the page asked about: stale when the
   * design here is no longer that one, core's refusal otherwise. Worked out here because its compressed figure runs the
   * game's zstd, which never runs on the page.
   */
  private paletteReport(m: Extract<DocRequest, { type: 'paletteReport' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: PaletteAnswer): void => this.post({ type: 'paletteReported', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    try {
      answer({ ok: true, report: this.paletteNow() });
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`a palette report failed: ${message(e)}`);
      answer({ ok: false, refused: message(e).replace(/^paletteReport: /, '') });
    }
  }

  /** The file of the design the page asked about, for Preview: stale when the design here is no longer that one. No save: nothing is settled and no state changes. */
  private previewLoad(m: Extract<DocRequest, { type: 'previewLoad' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: PreviewLoadAnswer): void => this.post({ type: 'previewLoaded', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    try {
      answer({ ok: true, bytes: doc.save(1), companion: api.writeCompanion(doc.companion) });
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`the design for Preview couldn't be written: ${message(e)}`);
      answer({ ok: false, refused: message(e) });
    }
  }

  /** What Preview's station panels are painted with. Read here, as the preview's own worker reads no files. A picture that can't be read is left out: its panel lacks it. */
  private panelFiles(id: number): void {
    if (!Number.isInteger(id)) return;
    const answer = (a: PanelFilesAnswer, transfer?: ArrayBuffer[]): void => this.post({ type: 'panelFilesRead', id, answer: a }, transfer);
    try {
      const transfer: ArrayBuffer[] = [];
      // A buffer of its own for each, so that the transfer takes nothing else with it.
      const read = (folder: number, name: string): Uint8Array | null => {
        const bytes = hostFile(folder, name);
        if (!bytes) return null;
        const own = new Uint8Array(bytes);
        transfer.push(own.buffer);
        return own;
      };
      const pictures = op('preview.pictures', {}).flatMap((name) => {
        const bytes = read(PICTURE_FOLDER, name);
        if (!bytes) this.o.log(`a station panel's picture ${name} couldn't be read`);
        return bytes ? [{ name, bytes }] : [];
      });
      const [panel, panelBold] = PANEL_FONTS.map((f) => read(FONT_FOLDER, f));
      if (!panel || !panelBold) return answer({ ok: false, refused: "the font of the station panels couldn't be read" });
      answer({ ok: true, pictures, fonts: { panel, panelBold } }, transfer);
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`the station panels' files couldn't be read: ${message(e)}`);
      answer({ ok: false, refused: message(e) });
    }
  }

  /** A person of Preview to draw. Here, as the preview's own worker reads no files. */
  private figure(m: Extract<DocRequest, { type: 'figure' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: FigureAnswer): void => this.post({ type: 'figureMade', id: m.id, answer: a });
    try {
      const { skins } = op('figure.make', { body: m.body, outfit: m.outfit });
      const pictures: Record<string, api.GamePicture> = {};
      for (const file of new Set(skins.flatMap((s) => [s.skin, s.clothes]))) {
        if (file === null) continue;
        const p = op('figure.picture', { file });
        if (p) pictures[file] = p;
        else this.o.log(`a person's picture ${file} couldn't be read`);
      }
      answer({ ok: true, skins, pictures });
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`a person couldn't be made: ${message(e)}`);
      answer({ ok: false, refused: message(e) });
    }
  }

  /** API 1.3 multi-archetype figure and textures loaded from dist/assets/bodies (disk worker). */
  private figureArchetype(m: Extract<DocRequest, { type: 'figureArchetype' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: FigureArchetypeAnswer): void => this.post({ type: 'figureArchetypeMade', id: m.id, answer: a });
    try {
      const archetype = op('figure.archetype', { speciesKey: m.speciesKey, body: m.body, outfitKind: m.outfitKind });
      const pictures: Record<string, api.GamePicture> = {};
      const wanted = new Set<string>();
      for (const s of archetype.skins) {
        if (s.skin !== null) wanted.add(s.skin);
        if (s.clothes !== null) wanted.add(s.clothes);
      }
      // Vanilla Vacsuit (2) / Armor (3) carry mask === "" and load VacSuit.png + Vac<N>Helmet.png directly.
      if (archetype.mask && archetype.mask.length > 0) wanted.add(archetype.mask);
      if (m.outfitTexFile && m.outfitTexFile.length > 0) wanted.add(m.outfitTexFile);
      if (m.maskFile && m.maskFile.length > 0) wanted.add(m.maskFile);
      for (const file of wanted) {
        const p = op('figure.picture', { file });
        if (p) pictures[file] = p;
        // Mod-owned outfit/mask PNGs live in the mod's own folder rather than stock assets/bodies.
        else if (!/^outfit_/i.test(file) && file !== m.outfitTexFile && file !== m.maskFile) {
          this.o.log(`an archetype picture ${file} couldn't be read`);
        }
      }
      answer({ ok: true, archetype, pictures });
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`an archetype couldn't be made: ${message(e)}`);
      answer({ ok: false, refused: message(e) });
    }
  }

  /** The design's checks, kept by design object: a Systems view and its hovers ask again for a design that has not changed. */
  private readonly checked = new WeakMap<api.Design, readonly api.Problem[]>();
  private readonly systemChecked = new WeakMap<api.Design, readonly api.Problem[]>();
  /** The design's system checks alone (api.systemChecks), kept by design object. */
  private systemChecksOf(d: api.Design): readonly api.Problem[] {
    let c = this.systemChecked.get(d);
    if (!c) this.systemChecked.set(d, (c = api.systemChecks(d, { hold: true })));
    return c;
  }
  private checksOf(d: api.Design): readonly api.Problem[] {
    let c = this.checked.get(d);
    // Never the exact compressed size: it takes many times the rest, and this runs where the document is.
    if (!c) this.checked.set(d, (c = api.checkDesign(d, { exactCompressed: false }).problems));
    return c;
  }

  /**
   * The Systems tab's view (systemsView) of the design the page asked about, or of the design the `preview` edits would
   * give, with no step: stale when the design here is no longer that one, core's refusal in its words otherwise. It never
   * waits on the design's checks: the report and the volumes answer at once, and the Crew section, which reads the checks,
   * comes apart (systemsCrew). A preview leaves the Crew section out altogether.
   */
  private systems(m: Extract<DocRequest, { type: 'systems' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: SystemsAnswer): void => this.post({ type: 'systemsFound', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    if (!Number.isInteger(m.quality) || m.quality < 1 || m.quality > 255) return answer({ ok: false, refused: TEXT.systems.badQuality });
    try {
      const now = shown(doc).design;
      const previewing = Array.isArray(m.preview) && m.preview.length > 0;
      const view = previewing ? trialEdits(doc, m.preview!, ({ design }): SystemsView | null => {
        const view = systemsView(design, m.quality);
        if (!view) return null;
        // What the edits would start and clear among the checks, against the design as shown (checks are kept by design, so a hover costs two at most).
        // Edits that move no shape and no place (a module, the volumes, the ship page's structure and streamlining) can start or clear only the system checks
        // (api.systemChecks with the hold note), so a hover of those costs two light passes, not the full checks of a design the page hasn't shown.
        const delta = m.preview!.every(light) ? api.checkDelta(this.systemChecksOf(now), api.systemChecks(design, { hold: true })) : api.checkDelta(this.checksOf(now), this.checksOf(design));
        return { ...view, problems: { starts: delta.added.map((p) => p.title), clears: delta.resolved.map((p) => p.title) } };
      }) : systemsView(now, m.quality);
      answer(view ? { ok: true, view } : { ok: false, refused: TEXT.systems.noProps });
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`a systems view failed: ${message(e)}`);
      answer({ ok: false, refused: message(e).replace(/^edit [0-9]+( \([A-Za-z]+\))?: /, '') });
    }
  }

  /** First volumes for the design the page shows (starter-volumes.ts), with no step: the page stores them. */
  private systemsStarter(m: Extract<DocRequest, { type: 'systemsStarter' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: StarterAnswer): void => this.post({ type: 'systemsStarterFound', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    try {
      const s = starterVolumes(shown(doc).design);
      answer(s ? { ok: true, volumes: [...s.volumes], short: [...s.short], slow: s.slow } : { ok: false, refused: TEXT.systems.starterNone });
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`starter volumes failed: ${message(e)}`);
      answer({ ok: false, refused: message(e).replace(/^edit [0-9]+( \([A-Za-z]+\))?: /, '') });
    }
  }

  /**
   * The Crew section of the design the page shows (systemsView leaves it out): worked out from the design's checks, which
   * run in the check worker (the quick job of the version, which the window's own check shares, so no check runs twice for
   * one design). The answer is stale when the design has moved on by the time the checks are in, so it never shows for
   * another design.
   */
  private async systemsCrew(m: Extract<DocRequest, { type: 'systemsCrew' }>): Promise<void> {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: SystemsCrewAnswer): void => this.post({ type: 'systemsCrewFound', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    if (!Number.isInteger(m.quality) || m.quality < 1 || m.quality > 255) return answer({ ok: false, refused: TEXT.systems.badQuality });
    const design = doc.design;
    try {
      let problems: readonly api.Problem[] | undefined;
      while (!problems) {
        const version = this.host.version;
        try {
          const r = await this.checkAt(version, false, false);
          // The check worker's problems end with the operator notes (allChecks); crewOf leaves them out.
          if (this.doc === doc && this.host.version === version && this.doc.design === design) problems = r.problems;
        } catch (e) {
          // A check worker that was replaced answers again for this version: ask once more, while the design is still the one.
          if (!(e instanceof ChecksRestarted)) throw e;
        }
        if (this.doc !== doc || this.doc.design !== design || this.mark() !== m.mark) return answer({ ok: false, stale: true });
      }
      const crew = crewOf(design, m.quality, problems);
      answer(crew ? { ok: true, crew } : { ok: false, refused: TEXT.systems.noProps });
    } catch (e) {
      if (!(e instanceof Error && (e.name === 'SohError' || e instanceof ChecksUnavailable))) this.o.log(`a crew view failed: ${message(e)}`);
      if (this.doc !== doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
      answer({ ok: false, refused: message(e) });
    }
  }

  // ------------------------------------------------------------------ the Interior tab

  /** One question of the Interior tab (worker/interior/), on the design as it is here: stale when the page asked about another. */
  private interior(m: Extract<DocRequest, { type: 'interior' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: InteriorAnswer): void => this.post({ type: 'interiorFound', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    try {
      answer({ ok: true, found: interiorFound({ ...shown(doc), handle: doc.handle, held: (t) => this.held.get(t) }, m.ask) });
    } catch (e) {
      if (e instanceof CoreLost) throw e;
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`a question of the interior failed (${String(m.ask?.kind)}): ${message(e)}`);
      answer({ ok: false, refused: message(e) });
    }
  }

  /** The fit running now, at most one: a newer one ends it, and `check` does when the design moved on. */
  private fitting: { readonly id: number; end(a: FitAnswer): void; check(): void } | null = null;

  /** A walked space fitted in a thread of its own (fit-run.ts). The result is kept here for the edit that asks for it. */
  private fitWalked(m: Extract<DocRequest, { type: 'fitWalked' }>): void {
    if (!Number.isInteger(m.id)) return;
    this.fitting?.end({ ok: false, stale: true });
    const answer = (a: FitAnswer): void => this.post({ type: 'fitEnded', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    if (!this.o.fit) return answer({ ok: false, refused: "there is no thread to fit a walkable space in" });
    let run: Apart | null = null;
    const job = {
      id: m.id,
      end: (a: FitAnswer): void => {
        if (this.fitting !== job) return;
        this.fitting = null;
        run?.end();
        answer(a);
      },
      check: (): void => {
        if (this.doc !== doc || this.mark() !== m.mark) job.end({ ok: false, stale: true });
      },
    };
    this.fitting = job;
    const hear = (s: FitSaid): void => {
      job.check();
      if (this.fitting !== job) return;
      try {
        if (s.type === 'coarse') return this.post({ type: 'fitCoarse', id: m.id, fit: fitShown(s.fit, m.fit.frame) });
        if (!s.answer.ok) return job.end(s.answer);
        api.keepFit(doc.design, m.parts, m.fit, s.answer.fit);
        job.end({ ok: true, fit: fitShown(s.answer.fit, m.fit.frame) });
      } catch (e) {
        if (e instanceof CoreLost) throw e;
        job.end({ ok: false, refused: message(e) });
      }
    };
    try {
      run = this.o.fit({ bytes: doc.save(1), parts: m.parts, fit: m.fit }, hear);
    } catch (e) {
      if (e instanceof CoreLost) throw e;
      job.end({ ok: false, refused: message(e) });
    }
  }

  /** The sweep running now, at most one: a newer one ends it, and `check` does when the design was edited. */
  private sweeping: { readonly id: number; end(a: SweepAnswer): void; check(): void } | null = null;

  /** A turret's map of blocked shots worked out in a thread of its own (sweep-run.ts). */
  private sweep(m: Extract<DocRequest, { type: 'sweep' }>): void {
    if (!Number.isInteger(m.id)) return;
    this.sweeping?.end({ ok: false, stale: true });
    const answer = (a: SweepAnswer): void => this.post({ type: 'sweepEnded', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    if (!this.o.sweep) return answer({ ok: false, refused: 'there is no thread to work out the map in' });
    // The map is of the design alone, so a change of the companion's doesn't end it.
    const design = shown(doc).design;
    let run: Apart | null = null;
    const job = {
      id: m.id,
      end: (a: SweepAnswer): void => {
        if (this.sweeping !== job) return;
        this.sweeping = null;
        run?.end();
        answer(a);
      },
      check: (): void => {
        if (this.doc !== doc || shown(doc).design !== design) job.end({ ok: false, stale: true });
      },
    };
    this.sweeping = job;
    const hear = (s: SweepSaid): void => {
      job.check();
      if (this.sweeping !== job) return;
      if (s.type === 'coarse') return this.post({ type: 'sweepCoarse', id: m.id, sweep: s.sweep });
      job.end(s.answer);
    };
    try {
      run = this.o.sweep({ bytes: doc.save(1), part: m.part, state: m.state }, hear);
    } catch (e) {
      if (e instanceof CoreLost) throw e;
      job.end({ ok: false, refused: message(e) });
    }
  }

  // ------------------------------------------------------------------ Finalize and the library (Systems S1 Task 7)

  /**
   * The design as the file on disk last held it (the last open or save): the design object, the SHA-256 of the file's
   * bytes, and of the bytes a save of that design makes (worked out when first needed; a file Drydock didn't write can
   * differ from them). Null with no file.
   */
  private saved: { readonly design: api.Design; readonly file: string; bytes: string | null } | null = null;

  /** The file's SHA-256 when the design as shown is the one the file holds (the same object, or one a save writes the same), else null. */
  private savedSource(doc: OpenDoc): string | null {
    const s = this.saved;
    if (!s) return null;
    if (shown(doc).design === s.design) return s.file;
    s.bytes ??= hashOf(api.saveDesign(s.design));
    return hashOf(doc.save()) === s.bytes ? s.file : null;
  }

  /** The finalize pass running now, at most one. `end` ends it with an answer; `check` ends it when the design moved on; `ticked`: the step just made was a tick in the guide or a check ignored, which it goes on with. */
  private finalizing: { readonly id: number; end(a: FinalizeAnswer): void; check(): void; ticked(): void } | null = null;

  /**
   * The finalize pass (finalize-run.ts) on the design the page asked about, in a thread of its own where there is one, so
   * a stop, an edit or Claude's call never waits for it. Each step is told as 'finalizeProgress'. The pass works on a
   * copy: the design here is never changed. Stale when the design here is no longer the one asked about, at the start or
   * before the pass ends, but for a tick in the guide or a check ignored meanwhile; refused in words for a stop, a second pass while one runs, or core's refusal.
   */
  private finalizePlan(m: Extract<DocRequest, { type: 'finalizePlan' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: FinalizeAnswer): void => this.post({ type: 'finalizePlanned', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    if (this.finalizing) return answer({ ok: false, refused: TEXT.finalize.running });
    // The file's hash when the design shown is the one on disk: main writes the final copy only while the file has it.
    const source = this.savedSource(doc);
    if (source === null) return answer({ ok: false, refused: TEXT.finalize.unsaved });
    let asked = m.mark;
    let run: Apart | null = null;
    const job = {
      id: m.id,
      end: (a: FinalizeAnswer): void => {
        if (this.finalizing !== job) return;
        this.finalizing = null;
        run?.end();
        answer(a);
      },
      check: (): void => {
        if (this.doc !== doc || this.mark() !== asked) job.end({ ok: false, stale: true });
      },
      ticked: (): void => void (asked = this.mark()),
    };
    this.finalizing = job;
    const hear = (s: FinalizeSaid): void => {
      job.check();
      if (this.finalizing !== job) return;
      if (s.type === 'step') this.post({ type: 'finalizeProgress', id: m.id, step: s.step });
      else job.end(s.answer.ok ? { ...s.answer, source } : s.answer);
    };
    try {
      run = this.o.finalize ? this.o.finalize(finalizeAsk(doc), hear) : this.finalizeHere(shown(doc), hear);
    } catch (e) {
      if (e instanceof CoreLost) throw e;
      job.end({ ok: false, refused: message(e) });
    }
  }

  /** The pass with no thread for it: a step a turn. */
  private finalizeHere({ design, companion }: Shown, hear: (s: FinalizeSaid) => void): Apart {
    const says = finalizeSays(design, companion, (m) => this.o.log(m));
    let over = false;
    const next = (): void => {
      if (over) return;
      this.finalizing?.check();
      const s = over ? undefined : says.next().value;
      if (!s) return;
      hear(s);
      this.o.schedule(next);
    };
    this.o.schedule(next);
    return { end: () => void (over = true) };
  }

  /**
   * The library thumbnail (main's 'thumbnail'): the design drawn from `camera`, else from the tab's own view, as the
   * Preview draws it, LIBRARY_THUMBNAIL_PX square, unlabelled. Queued behind a running tool call, so a picture is never
   * of a call's halfway state. `seq` is the step count it was drawn at; `source` the saved file's hash when the design
   * drawn is the one the file holds (savedSource), else null, so main never sends a picture of an edit the copy lacks.
   */
  private thumbnail(m: Extract<DocRequest, { type: 'thumbnail' }>): void {
    if (!Number.isInteger(m.id)) return;
    this.chain = this.chain
      .then(() => {
        const fail = (error: string): void => this.post({ type: 'thumbnail', id: m.id, ok: false, error });
        const doc = this.doc;
        if (!doc) return fail(TEXT.library.noPicture(TEXT.library.noDesign));
        const cam = m.camera ?? this.session.view?.camera ?? null;
        if (!cam) return fail(TEXT.library.noView);
        try {
          const png = api.render(doc.design, {
            view: { eye: cam.eye, target: cam.target, up: cam.up, fovDeg: cam.fovDeg, ...(cam.orthoHeight === null ? {} : { orthoHeight: cam.orthoHeight }) },
            size: LIBRARY_THUMBNAIL_PX,
            labels: false,
          });
          this.post({ type: 'thumbnail', id: m.id, ok: true, png, seq: this.seq, camera: structuredClone(cam), source: this.savedSource(doc) }, [png.buffer as ArrayBuffer]);
        } catch (e) {
          fail(TEXT.library.noPicture(message(e)));
        }
      })
      .catch((e) => this.o.log(`a thumbnail failed: ${message(e)}`));
  }

  /** The palette report of the design as it is now, worked out once per mark (the Surface tab and the UV editor both ask). */
  private palette: { mark: string; report: api.PaletteReport } | null = null;
  private paletteNow(): api.PaletteReport {
    const doc = this.doc!;
    const mark = this.mark();
    if (this.palette?.mark !== mark) this.palette = { mark, report: api.paletteReport(doc.design, doc.companion) };
    return this.palette.report;
  }

  /**
   * The UV editor's islands of the faces the page names on `layer` (api.uvIslands), with the figures its line reads
   * (UvIslandsAnswer: R22): stale when the design here moved on, core's refusal otherwise.
   */
  private uvIslands(m: Extract<DocRequest, { type: 'uvIslands' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: UvIslandsAnswer): void => this.post({ type: 'uvIslandsFound', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    try {
      const islands = api.uvIslands(doc.design, doc.companion, m.faces, m.layer) as api.Island[];
      answer({ ok: true, islands, ...uvFigures(doc.design, m.layer, islands, this.paletteNow()) });
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`a UV islands ask failed: ${message(e)}`);
      answer({ ok: false, refused: message(e).replace(/^uvIslands: /, '') });
    }
  }

  /** What each strip and piece of the texture the page names is used for (TrimUseAnswer): stale when the design here moved on, core's refusal otherwise. */
  private trimUse(m: Extract<DocRequest, { type: 'trimUse' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: TrimUseAnswer, transfer?: ArrayBuffer[]): void => this.post({ type: 'trimUsed', id: m.id, answer: a }, transfer);
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    try {
      const use = api.trimUse(doc.design, doc.companion, m.texture);
      answer({ ok: true, use }, [use.faceRows, use.storedRows, use.edgeAt, use.edgeUv, use.edgeOf].map((a) => a.buffer as ArrayBuffer));
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`asking what a texture's strips are used for failed: ${message(e)}`);
      answer({ ok: false, refused: message(e).replace(/^trimUse: /, '') });
    }
  }

  /** The UV displays' job in progress (at most one): its steps still to run, and the design it works on. */
  private display: { readonly id: number; readonly mark: string; readonly steps: Generator<void, UvDisplayUnit[][]>; seams: Apart | null } | null = null;

  /**
   * The view's UV displays' corners, figures and seams for the faces the page names (UvDisplayAnswer, Task 6), worked
   * out a slice of DISPLAY_SLICE_MS at a time with the worker's other messages handled between slices, so an edit or
   * Claude's call waits for one slice, not the whole job. The newest ask wins: one still running is answered stale. Stale
   * too when the design moved on before the work ended; core's refusal in its words. The seams of a very large part are
   * found in a thread of their own (seams-run.ts), which ends with the ask.
   */
  private uvDisplay(m: Extract<DocRequest, { type: 'uvDisplay' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (id: number, a: UvDisplayAnswer): void => this.post({ type: 'uvDisplayed', id, answer: a }, a.ok ? unitBuffers(a.items) : undefined);
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark || !Array.isArray(m.items)) return answer(m.id, { ok: false, stale: true });
    if (this.display) {
      this.display.seams?.end();
      answer(this.display.id, { ok: false, stale: true });
    }
    const apart = this.o.seams ? largeSeams(doc, m.items) : new Set();
    const here = m.items.map((i) => (apart.has(i) ? { ...i, seams: false } : i));
    const job: NonNullable<typeof this.display> = { id: m.id, mark: m.mark, steps: askedSteps(questions.uvDisplay, doc.handle, here), seams: null };
    this.display = job;
    const refuse = (why: string): void => answer(job.id, { ok: false, refused: why.replace(/^(faceFigures|seamEdges|seamEdgeSteps): /, '') });
    const done = (items: UvDisplayUnit[][]): void => {
      this.display = null;
      answer(job.id, { ok: true, items, ...(m.items.some((i) => i.figs) ? { sig: questions.figuresSign(doc.handle) } : {}) });
    };
    /** The rest is done here: the answer waits for the seams found apart, each a unit of the same place. */
    const withSeams = (items: UvDisplayUnit[][]): void => {
      const asked = m.items.flatMap((i, at) => (apart.has(i) ? [{ at, item: { ...i, geo: false, figs: false } }] : []));
      job.seams = this.o.seams!({ bytes: designBytes(doc.design, 1), companionText: api.writeCompanion(doc.companion), items: asked.map((x) => x.item) }, (a) => {
        if (this.display !== job) return;
        if (this.doc !== doc || this.mark() !== job.mark) {
          this.display = null;
          return answer(job.id, { ok: false, stale: true });
        }
        if (!a.ok) {
          this.display = null;
          return refuse(a.refused);
        }
        asked.forEach(({ at }, k) => items[at]!.forEach((u, n) => Object.assign(u, { seams: a.items[k]![n]?.seams })));
        done(items);
      });
    };
    const slice = (): void => {
      if (this.display !== job) return;
      if (this.doc !== doc || this.mark() !== job.mark) {
        this.display = null;
        return answer(job.id, { ok: false, stale: true });
      }
      const from = this.o.now();
      try {
        for (;;) {
          const r = job.steps.next();
          if (r.done) {
            return apart.size ? withSeams(r.value) : done(r.value);
          }
          if (this.o.now() - from >= DISPLAY_SLICE_MS) break;
        }
      } catch (e) {
        this.display = null;
        if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`a UV display ask failed: ${message(e)}`);
        return refuse(message(e));
      }
      this.o.schedule(slice);
    };
    this.o.schedule(slice);
  }

  /**
   * What Atlas into One Sheet would do (api.planAtlas, Surface B Task 5) on the design the page asked about, with the
   * source images the page read from the textures folder, changing nothing: stale when the design here moved on, core's
   * refusal otherwise. The sheet stays here; the page gets a thumbnail of it (AtlasPlanView).
   */
  private planAtlas(m: Extract<DocRequest, { type: 'planAtlas' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: AtlasPlanAnswer): void => this.post({ type: 'atlasPlanned', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    try {
      const o = m.opts ?? {};
      const { png, ...plan } = api.planAtlas(doc.design, doc.companion, m.target, { ...(o.density !== undefined ? { density: o.density } : {}), ...(o.depth !== undefined ? { depth: o.depth } : {}), sources: m.sources ?? {} });
      const thumb = api.previewImage(png, { depth: 32, maxPx: ATLAS_THUMB_PX }).png;
      answer({ ok: true, plan: { ...plan, thumb } });
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`an atlas plan failed: ${message(e)}`);
      answer({ ok: false, refused: message(e).replace(/^planAtlas: /, '') });
    }
  }

  /**
   * An import's before and after (api.previewImage, its compressed figure by the game's zstd): not tied to the design,
   * so never stale, and the design is left as it is. The stored PNG goes to the page; the decoded pixels stay here.
   */
  private previewImage(m: Extract<DocRequest, { type: 'previewImage' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: ImagePreviewAnswer): void => this.post({ type: 'imagePreviewed', id: m.id, answer: a });
    try {
      const o = m.opts ?? {};
      const opts = { ...(o.depth !== undefined ? { depth: o.depth } : {}), ...(o.dither !== undefined ? { dither: o.dither } : {}), ...(o.maxPx !== undefined ? { maxPx: o.maxPx } : {}) };
      answer({ ok: true, preview: api.previewImage(m.src, opts) });
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`an image preview failed: ${message(e)}`);
      answer({ ok: false, refused: message(e).replace(/^previewImage: /, '') });
    }
  }

  /**
   * What Pack would do (api.planPack) on the design the page asked about, with the source images the page read from
   * the textures folder, changing nothing: stale when the design here moved on, core's refusal otherwise. The plan's
   * edits stay here (Pack sends packPalette itself); its sheets go as PNGs.
   */
  private planPack(m: Extract<DocRequest, { type: 'planPack' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: PackPlanAnswer): void => this.post({ type: 'packPlanned', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    try {
      const { edits: _edits, ...plan } = api.planPack(doc.design, doc.companion, m.sources ?? null, m.opts ?? null);
      answer({ ok: true, plan });
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`a pack plan failed: ${message(e)}`);
      answer({ ok: false, refused: message(e).replace(/^planPack: /, '') });
    }
  }

  /**
   * Works out the masks by the ship's shape that the layers of `textures` show, a slice at a time, so that a step, an undo
   * or a save the page asks for meanwhile isn't kept waiting; false as soon as the design moved on from `mark` or the page
   * asked again for the same (`what`), which stops the work. What asks for the masks after it finds them done. With nothing
   * to work out it is true at once, and the answer goes out in its turn. One request is worked on at a time, a mask that
   * the user is choosing (`asIf`) before the others.
   */
  private masksReady(doc: OpenDoc, mark: string, what: string, textures: readonly string[], asIf: api.MaskAsIf | null = null): boolean | Promise<boolean> {
    const mine = Symbol(what);
    this.masksAsked.set(what, mine);
    // A texture that is done isn't asked about again: together they may be more than core keeps.
    let at = 0;
    const step = (): boolean => {
      for (; at < textures.length; at++) {
        const { done, of } = api.layStep(doc.design, doc.companion, textures[at]!, asIf);
        if (done < of) return false;
      }
      return true;
    };
    if (this.masksBusy.length ? !textures.some((id) => hasShapeMask(doc.companion, id, asIf)) : step()) return true;
    return new Promise<boolean>((done, fail) => {
      const wanted = (): boolean => this.doc === doc && this.mark() === mark && this.masksAsked.get(what) === mine;
      this.masksBusy.push({ first: asIf !== null, wanted, step, done, fail });
      if (this.masksBusy.length === 1) setTimeout(() => this.masksTurn(), 0);
    });
  }
  /** The requests masks are being worked out for, in the order they came, and the newest for each thing asked about. */
  private readonly masksBusy: MasksJob[] = [];
  private readonly masksAsked = new Map<string, symbol>();

  /** One slice of the request whose turn it is; those nobody waits for any more are answered first. */
  private masksTurn(): void {
    const jobs = this.masksBusy;
    const end = (j: MasksJob): void => void jobs.splice(jobs.indexOf(j), 1);
    for (const j of [...jobs]) if (!j.wanted()) end(j), j.done(false);
    const job = jobs.find((j) => j.first) ?? jobs[0];
    if (!job) return;
    try {
      if (job.step()) end(job), job.done(true);
    } catch (e) {
      end(job);
      job.fail(e);
    }
    if (jobs.length) setTimeout(() => this.masksTurn(), 0);
  }

  /** What can make room on the palette for edits that were refused (api.roomOffers), on the design the page asked about, changing nothing. */
  private roomOffers(m: Extract<DocRequest, { type: 'roomOffers' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: RoomAnswer): void => this.post({ type: 'roomOffered', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark || !Array.isArray(m.edits)) return answer({ ok: false, stale: true });
    try {
      answer({ ok: true, offers: api.roomOffers(doc.design, doc.companion, this.heldEdits(m.edits)) });
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`asking what can make room failed: ${message(e)}`);
      answer({ ok: false, refused: message(e).replace(/^roomOffers: /, '') });
    }
  }

  /** Which of the layered textures named have a sheet behind its layers, on the design the page asked about. */
  private async paintDue(m: Extract<DocRequest, { type: 'paintDue' }>): Promise<void> {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: PaintDueAnswer): void => this.post({ type: 'paintDueFound', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark || !Array.isArray(m.textures)) return answer({ ok: false, stale: true });
    try {
      const ready = this.masksReady(doc, m.mark, 'due', m.textures);
      if (ready !== true && !(await ready)) return answer({ ok: false, stale: true });
      answer({ ok: true, due: m.textures.filter((id) => api.commitDue(doc.design, doc.companion, id)) });
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`asking which sheets are behind failed: ${message(e)}`);
      answer({ ok: false, refused: message(e) });
    }
  }

  /** A texture's face-set masks and gradients laid out (api.laidLayers), copies of core's own handed over. */
  private async laidLayers(m: Extract<DocRequest, { type: 'laidLayers' }>): Promise<void> {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: LaidLayersAnswer, transfer?: ArrayBuffer[]): void => this.post({ type: 'layersLaid', id: m.id, answer: a }, transfer);
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    try {
      const ready = this.masksReady(doc, m.mark, `${m.asIf ? 'choosing' : 'laid'} ${m.texture}`, [m.texture], m.asIf);
      if (ready !== true && !(await ready)) return answer({ ok: false, stale: true });
      const laid = api.laidLayers(doc.design, doc.companion, m.texture, m.have, m.asIf);
      if (!laid?.layers) return answer({ ok: true, laid: laid && { key: laid.key, layers: null } });
      const transfer: ArrayBuffer[] = [];
      const copy = (a: Uint8Array): Uint8Array => {
        const c = a.slice();
        transfer.push(c.buffer as ArrayBuffer);
        return c;
      };
      const layers = Object.fromEntries(Object.entries(laid.layers).map(([id, l]) => [id, { ...(l.mask ? { mask: copy(l.mask) } : {}), ...(l.fill ? { fill: copy(l.fill) } : {}) }]));
      answer({ ok: true, laid: { key: laid.key, layers } }, transfer);
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`laying out a texture's layers failed: ${message(e)}`);
      answer({ ok: false, refused: message(e) });
    }
  }

  /**
   * Library texture `m.texId`'s pixels as the game loads that id (api.libraryTextureImage), at the mip level whose sides
   * fit `m.maxSize`, read from the bundled file and decoded here so the page never decodes one; the buffer is handed
   * over. Not tied to the design: any design's view may ask. 'missing' when the file can't be read or doesn't decode.
   */
  private libraryTexture(m: Extract<DocRequest, { type: 'libraryTexture' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: LibraryTextureAnswer): void => this.post({ type: 'libraryTextured', id: m.id, answer: a }, a.ok ? [a.px.buffer as ArrayBuffer] : undefined);
    try {
      const png = api.libraryTexturePng(m.texId);
      if (!png) return answer({ ok: false, reason: 'missing' });
      const img = api.libraryTextureImage(m.texId, png, Number.isFinite(m.maxSize) && m.maxSize >= 1 ? m.maxSize : null);
      // A buffer of its own (a mip level is one already), so the transfer takes nothing else with it.
      const px = img.px.byteLength === img.px.buffer.byteLength ? img.px : img.px.slice();
      answer({ ok: true, id: img.id, shownId: img.shownId, w: img.w, h: img.h, px, level: img.level, wrapV: img.wrapV });
    } catch (e) {
      this.o.log(`library texture ${String(m.texId)} couldn't be read: ${message(e)}`);
      answer({ ok: false, reason: 'missing' });
    }
  }

  /**
   * Surface effect frame `m.file` (a name core's effectImage gives) as core's renderer samples it (api.effectFrameImage),
   * decoded here from the copy bundled with core, answered as a library texture is (the same answer, level 0, repeating
   * up and down) with the buffer handed over. Not tied to the design. 'missing' when it can't be read; a name that isn't
   * a frame is refused by core and answered 'missing' too.
   */
  private effectFrame(m: Extract<DocRequest, { type: 'effectFrame' }>): void {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: LibraryTextureAnswer): void => this.post({ type: 'libraryTextured', id: m.id, answer: a }, a.ok ? [a.px.buffer as ArrayBuffer] : undefined);
    try {
      const img = api.effectFrameImage(m.file);
      if (!img) return answer({ ok: false, reason: 'missing' });
      answer({ ok: true, id: 0, shownId: 0, w: img.w, h: img.h, px: img.px.slice(), level: 0, wrapV: 'repeat' });
    } catch (e) {
      this.o.log(`effect frame ${String(m.file)} couldn't be read: ${message(e)}`);
      answer({ ok: false, reason: 'missing' });
    }
  }

  /**
   * Part `m.part`'s own picture as core's 'edit' look samples it (api.ownTextureImage, with the page's icon set), the
   * buffer handed over. Stale when the design here is no longer the one the page asked about. A Sketch's image is read
   * through the session's file access (readSketch: the stored path, then the same name in the design's references
   * folder), never past it; a refusal, a missing file, one too large or bytes that aren't an image answer why, with the
   * file as a note may name it (sketchShownFile).
   */
  private async ownTexture(m: Extract<DocRequest, { type: 'ownTexture' }>): Promise<void> {
    if (!Number.isInteger(m.id)) return;
    const answer = (a: OwnTextureAnswer): void => this.post({ type: 'ownTextured', id: m.id, answer: a }, a.ok ? [a.px.buffer as ArrayBuffer] : undefined);
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, reason: 'stale' });
    const iconParts = m.iconParts === 'game' ? 'game' : 'drydock';
    try {
      if (m.iconParts === 'ship') {
        const img = questions.lookPicture(doc.handle, m.part);
        return answer(img ? ownAnswer(img) : { ok: false, reason: 'missing' });
      }
      const d = doc.design;
      const pic = api.getPart(d, m.part) ? api.ownPicture(d, m.part, { iconParts }) : null;
      if (!pic) return answer({ ok: false, reason: 'missing' });
      const stored = api.sketchPath(d, m.part);
      let sketch: Uint8Array | undefined;
      if (stored !== null) {
        const designPath = this.session.path === null ? null : this.session.projectRoot === null ? resolve(this.session.path) : resolve(this.session.projectRoot, this.session.path);
        const got = await readSketch(this.files, stored, designPath);
        const file = sketchShownFile(stored);
        if (!got.ok) return answer({ ok: false, reason: got.why === 'missing' ? 'missing' : got.why === 'tooLarge' ? 'tooLarge' : 'refused', key: pic.key, file, sketch: true });
        sketch = got.bytes;
        // The design may have moved on while the file was read.
        if (this.doc !== doc || this.mark() !== m.mark) return answer({ ok: false, reason: 'stale' });
        const img = api.ownTextureImage(d, m.part, { sketch, iconParts });
        if (!img) return answer({ ok: false, reason: 'unreadable', key: pic.key, file, sketch: true });
        return answer(ownAnswer(img));
      }
      const img = api.ownTextureImage(d, m.part, { iconParts });
      answer(img ? ownAnswer(img) : { ok: false, reason: 'missing' });
    } catch (e) {
      this.o.log(`part ${String(m.part)}'s own picture couldn't be made: ${message(e)}`);
      // A Sketch keeps its palette faces and its note, as for any image it can't show; other parts draw the plain panel.
      let sketchOf: { key: string; file: string } | null = null;
      try {
        const stored = api.sketchPath(doc.design, m.part);
        if (stored !== null) sketchOf = { key: `sketch:${stored}`, file: sketchShownFile(stored) };
      } catch {
        // The part can't be read at all: the plain panel.
      }
      answer(sketchOf ? { ok: false, reason: 'unreadable', ...sketchOf, sketch: true } : { ok: false, reason: 'missing' });
    }
  }

  /**
   * Part `m.part`'s wireframe edges (shared/wire-edges.ts): core's welded edges, worked out here so the page never welds.
   * Stale when the design here is no longer the one the page asked about; refused when the part shows no faces.
   */
  private wire(m: Extract<DocRequest, { type: 'wire' }>): void {
    const answer = (a: WireAnswer): void =>
      this.post({ type: 'wired', id: m.id, answer: a }, a.ok ? [a.wire.ends.buffer as ArrayBuffer, a.wire.faces.buffer as ArrayBuffer] : undefined);
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    try {
      const wire = questions.wireEdges(doc.handle, m.part);
      if (!wire) throw new Error(`there is no part ${m.part} with faces`);
      answer({ ok: true, wire });
    } catch (e) {
      answer({ ok: false, refused: message(e) });
    }
  }

  /** Make Door's starting rows (api.doorDefaults) for parts `m.ids` of the design the page asked about. */
  private doorDefaults(m: Extract<DocRequest, { type: 'doorDefaults' }>): void {
    const answer = (a: DoorDefaultsAnswer): void => this.post({ type: 'doorDefaulted', id: m.id, answer: a });
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return answer({ ok: false, stale: true });
    try {
      answer({ ok: true, defaults: api.doorDefaults(doc.design, doc.companion, m.ids) });
    } catch (e) {
      // Core's words, without the query that names them.
      answer({ ok: false, refused: message(e).replace(/^doorDefaults: /, '') });
    }
  }

  /** A preview ran this turn: one that comes now waits for the next turn (previewNext), so only the newest waiting one runs. */
  private previewRan = false;
  /** The preview waiting for the next turn: a newer one answers it stale. */
  private previewWaiting: Extract<DocRequest, { type: 'preview' }> | null = null;

  /**
   * A hull tool's result before it is applied: the page's edits run on the design here with no step, as Blender's
   * Adjust Last Operation redoes an operation on each change. One runs at a time, at once when none ran this turn;
   * those that come meanwhile wait for the next turn, where only the newest runs and each older one is answered stale
   * without running. A preview that has started runs to its end: a heavy one can't be stopped, and tool calls wait
   * behind it.
   */
  private preview(m: Extract<DocRequest, { type: 'preview' }>): void {
    if (!this.previewRan) return this.runPreview(m);
    const old = this.previewWaiting;
    this.previewWaiting = m;
    if (old) this.previewed(old.id, { ok: false, stale: true });
  }

  private previewNext(): void {
    this.previewRan = false;
    const m = this.previewWaiting;
    this.previewWaiting = null;
    if (m) this.runPreview(m);
  }

  private previewed(id: number, answer: PreviewAnswer, transfer?: ArrayBuffer[]): void {
    this.post({ type: 'previewed', id, answer }, transfer);
  }

  private runPreview(m: Extract<DocRequest, { type: 'preview' }>): void {
    const doc = this.doc;
    if (!doc || this.mark() !== m.mark) return this.previewed(m.id, { ok: false, stale: true });
    this.previewRan = true;
    this.o.schedule(() => this.previewNext());
    try {
      const { answer, transfer } = trialEdits(doc, this.heldEdits(m.edits), (t) => {
        const p = previewOf(doc, t);
        // The figures come from the same trial, which is let go of when this returns.
        if (m.want && p.answer.ok) p.answer = { ...p.answer, figures: previewFigures(doc, t, m.want) };
        return p;
      });
      this.previewed(m.id, answer, transfer);
    } catch (e) {
      const suggest = (e as { suggest?: api.Suggestion } | null)?.suggest;
      const at = /^edit (\d+)\b/.exec(message(e));
      if (!(e instanceof Error && e.name === 'SohError')) this.o.log(`a preview failed: ${message(e)}`);
      this.previewed(m.id, {
        ok: false, refused: message(e), ...(suggest ? { suggest } : {}), ...(at ? { index: Number(at[1]) - 1 } : {}),
      });
    }
  }

  /**
   * Edit › Undo History's list: the steps after the first state, each with its label and who made it, and `at`. A
   * window with no design open has none.
   */
  private historyList(): HistoryAnswer {
    if (this.doc === null) return { steps: [], at: 0 };
    const { steps, at } = op('doc.history', { doc: this.doc.handle });
    return { steps: steps.map(({ label, who }) => ({ label, by: who === CLAUDE ? 'claude' : 'user' })), at };
  }


  // ------------------------------------------------------------------ tool calls

  private tool(m: Extract<DocRequest, { type: 'tool' }>): void {
    const def = BY_NAME.get(toolName(m.name));
    if (!def) {
      this.post({ type: 'toolResult', id: m.id, ok: false, error: `There is no tool "${m.name}" here.` });
      return;
    }
    this.chain = this.chain
      .then(() => this.runTool(m.id, def, m.args))
      .catch((e) => this.o.log(`a tool call failed outside its handler: ${message(e)}`));
  }

  private async runTool(id: number, def: ToolDef, args: unknown): Promise<void> {
    const name = def.name;
    const started = this.doc;
    let state: 'waiting' | 'running' | null = null;
    const say = (s: 'waiting' | 'running'): void => {
      if (state === s) return;
      state = s;
      this.post({ type: 'tool', state: s, name });
    };
    let note: string | null = null;
    try {
      // Until steady: nothing busy (no drag running) and no hand edit landed while the baseline was asked for. The
      // baseline is the check of the design as it is then; a call that finds another design open after any wait refuses.
      let base: api.CheckResult | null = null;
      for (;;) {
        if (this.busy) {
          say('waiting');
          await new Promise<void>((r) => this.busyWaiters.push(r));
          if (this.doc !== started) return this.refuseOpened(id);
          continue;
        }
        if (this.doc !== started) return this.refuseOpened(id);
        say('running');
        if (started === null) break; // no design open: the tools' own refusal stands
        const v = this.host.version;
        try {
          base = await this.exactCheckAt(v, false); // the figure the call's own check after it gives
        } catch (e) {
          // A check worker that was replaced (or reloaded) answers again for this version: ask once more.
          if (e instanceof ChecksRestarted) continue;
          base = null; // the baseline stays as it was; the call goes on
          this.o.log(`a baseline check failed: ${message(e)}`);
        }
        if (this.doc !== started) return this.refuseOpened(id);
        if (!this.busy && this.host.version === v) break;
      }
      note = this.session.takeHandNote();
      if (started !== null && base) this.session.setBaseline(started.design, base.problems);
      const call: Call = { name, started, lastSeen: started?.design ?? null };
      this.call = call;
      // Pinned, with its file: the call works on this design to its end, and a change that waited (for a file read, say) is refused if the user opened another meanwhile.
      this.session.callDoc = started as api.DesignDocument | null;
      this.session.callPath = this.session.path;
      this.session.callChanged = false;
      let result: ToolResult;
      try {
        result = await def.handler(this.session, args);
      } finally {
        this.call = null;
        this.session.callDoc = null;
        if (started !== null && this.doc === started && call.lastSeen !== null) this.session.markSeen(call.lastSeen);
      }
      const changed = this.session.callChanged;
      this.session.callChanged = false;
      const lines = [note !== null ? `${note}\n\n${result.text}` : result.text];
      // The user opened another design while the call waited (for its own check, say).
      if (this.doc !== started) lines.push(changed ? OPENED_DURING_RUN : OPENED_MEANWHILE);
      this.post({ type: 'toolResult', id, ok: true, result: { ...result, text: lines.join('\n') } });
    } catch (e) {
      let lead = note;
      if (e instanceof OpenedAnother) {
        // The refusal says another design was opened: the next note leaves that out, and keeps any hand edits since.
        const later = this.session.takeHandNote({ withoutOpened: true });
        lead = [note, later].filter((x) => x !== null).join('\n') || null;
      }
      const error = message(e);
      this.post({ type: 'toolResult', id, ok: false, error: lead !== null ? `${lead}\n\n${error}` : error });
    } finally {
      this.post({ type: 'tool', state: 'done', name });
    }
  }

  /**
   * The call is refused before its handler ran: the user opened another design while it waited. The refusal names it,
   * so the note leaves out its own line about the open (and clears it); any hand edits since the open come first.
   */
  private refuseOpened(id: number): void {
    const note = this.session.takeHandNote({ withoutOpened: true });
    const refusal = this.session.openedAnother().message;
    this.post({ type: 'toolResult', id, ok: false, error: note !== null ? `${note}\n\n${refusal}` : refusal });
  }

  // ------------------------------------------------------------------ checks

  private send(j: CheckMirrorJob): void {
    try {
      this.port?.postMessage(j);
    } catch (e) {
      this.o.log(`the check worker couldn't be sent a job: ${message(e)}`);
    }
  }

  /**
   * The check of the design as it is now, at `version`: one job per (version, shapeNotes) while that version is the
   * current one, so the window's check and a tool's check of one version are one job.
   */
  private checkAt(version: number, shapeNotes: boolean, exact: boolean): Promise<api.CheckResult> {
    return this.job(version, shapeNotes, exact).promise.then((a) => a.result);
  }

  /**
   * checkAt's quick job, then, when the exact compressed figure could change what it says, the exact job of the same version and flag
   * (shared with the window's). When a change has moved the version on meanwhile, the quick result stands: it is marked
   * as quick, and there is no longer a design of that version to check.
   */
  private exactCheckAt(version: number, shapeNotes: boolean): Promise<api.CheckResult> {
    return this.checkAt(version, shapeNotes, false).then((r) => {
      if (this.host.version !== version || !api.exactCanMatter(r.compressed)) return r;
      return this.checkAt(version, shapeNotes, true);
    });
  }

  private job(version: number, shapeNotes: boolean, exact: boolean): Job {
    if (this.jobsVersion !== version) {
      this.jobs.clear();
      this.jobsVersion = version;
    }
    const key = jobKey(shapeNotes, exact);
    const known = this.jobs.get(key);
    if (known) return known;
    let resolveJob!: Job['resolve'];
    let rejectJob!: Job['reject'];
    const promise = new Promise<{ result: api.CheckResult; ms: number }>((res, rej) => {
      resolveJob = res;
      rejectJob = rej;
    });
    promise.catch(() => {}); // whoever asked handles it; a job nobody waits on any more must not be an unhandled rejection
    const job: Job = { id: ++this.jobIds, version, shapeNotes, exact, answer: null, promise, resolve: resolveJob, reject: rejectJob };
    if (this.noChecker) {
      // Not kept: the next ask fails the same way, at once.
      rejectJob(new ChecksUnavailable());
      return job;
    }
    this.out.set(job.id, job);
    this.jobs.set(key, job);
    this.send({ type: 'check', id: job.id, version, shapeNotes, exactCompressed: exact });
    return job;
  }

  /** An answer from the check worker on `port` (one from a port since replaced is dropped). */
  private answered(port: api.PortLike, a: api.CheckAnswer): void {
    if (port !== this.port || a === null || typeof a !== 'object') return;
    if (a.type === 'mirrorLost') {
      this.o.log(`the check worker's copy of the design was lost: ${a.error}`);
      this.restartChecks(OUT_OF_STEP);
      return;
    }
    if (a.type !== 'checked') return;
    const job = this.out.get(a.id);
    if (!job) return;
    this.out.delete(a.id);
    if (a.ok) {
      job.answer = { result: a.result, ms: a.ms };
      job.resolve(job.answer);
    } else {
      // A failed job is not kept: the next ask sends another.
      const key = jobKey(job.shapeNotes, job.exact);
      if (this.jobs.get(key) === job && this.jobsVersion === job.version) this.jobs.delete(key);
      job.reject(new Error(a.error));
    }
  }

  /** The host's check hook: a window check came due. One is in flight at a time; only the newest due one waits. */
  private windowDue(shapeNotes: boolean, exact: boolean): void {
    this.windowShapeNotes = shapeNotes;
    this.windowExact = exact;
    if (this.windowJob !== null) {
      this.waiting = { shapeNotes, exact };
      return;
    }
    this.sendWindow(shapeNotes, exact);
  }

  /** Sends the window's check, stamped with the version now (not when it came due). */
  private sendWindow(shapeNotes: boolean, exact: boolean): void {
    const version = this.host.version;
    if (this.noChecker) {
      this.host.checkFailed(version, TEXT.checks.unavailable);
      return;
    }
    const job = this.job(version, shapeNotes, exact);
    if (job.answer !== null) {
      // A tool asked first and its answer is in: the window takes it at once (once: not again for the same job).
      if (this.handed !== job) {
        this.handed = job;
        this.host.checked(version, job.answer.result, job.answer.ms);
      }
      return;
    }
    const token = ++this.windowTokens;
    this.windowJob = { token, version };
    const settled = (): boolean => {
      if (this.windowJob?.token !== token) return false;
      this.windowJob = null;
      return true;
    };
    job.promise.then(
      (a) => {
        if (!settled()) return;
        this.handed = job;
        this.host.checked(version, a.result, a.ms);
        this.sendWaiting();
      },
      (e: unknown) => {
        if (!settled()) return;
        this.host.checkFailed(version, message(e));
        this.sendWaiting();
      },
    );
  }

  private sendWaiting(): void {
    const w = this.waiting;
    if (w === null) return;
    this.waiting = null;
    this.sendWindow(w.shapeNotes, w.exact);
  }

  /**
   * Main stopped starting the check worker: the port goes, every job still out fails with ChecksUnavailable (a tool
   * waiting on its own check answers that its edit stands and why the check didn't finish), the window's check for the
   * version now is settled as failed, and every later check fails at once. Nothing waits for a checker.
   */
  private checksUnavailable(): void {
    this.noChecker = true;
    this.stopPort?.();
    this.stopPort = null;
    this.port = null;
    const out = [...this.out.values()];
    this.out.clear();
    this.jobs.clear();
    this.windowJob = null;
    this.waiting = null;
    this.askAfterBusy = false;
    for (const job of out) job.reject(new ChecksUnavailable());
    if (this.doc) this.host.checkFailed(this.host.version, TEXT.checks.unavailable);
  }

  /**
   * A new check worker, or one whose copy was lost: load the design into it, fail the jobs still out with `why`, and
   * ask for the current version's check again; during a drag, once the drag ends.
   */
  private restartChecks(why: string): void {
    const doc = this.doc;
    if (doc) this.send({ type: 'load', bytes: doc.save() });
    const out = [...this.out.values()];
    this.out.clear();
    this.jobs.clear();
    const windowJob = this.windowJob;
    this.windowJob = null;
    this.waiting = null;
    for (const job of out) job.reject(new ChecksRestarted(why));
    if (windowJob) this.host.checkFailed(windowJob.version, why);
    if (!doc) return;
    if (this.busy) this.askAfterBusy = true;
    else this.sendWindow(this.windowShapeNotes, this.windowExact);
  }
}

/** What a trial shows of itself, against the document it was made on: the parts it changes and adds, as the view draws them. */
function previewOf(doc: OpenDoc, { design: after, change: c }: Trial): { answer: PreviewAnswer; transfer: ArrayBuffer[] } {
  const before = doc.design;
  const ids = (k: 'added' | 'removed' | 'changed'): number[] => (c.kind === 'companion' ? [] : [...(c[k] ?? [])]);
  let added = ids('added');
  let removed = ids('removed');
  let changed = ids('changed');
  if (c.kind === 'design' && c.changed === undefined) {
    // A change that names no parts: every part whose object differs.
    const was = new Set(before.parts.map((p) => p.id));
    const now = new Set(after.parts.map((p) => p.id));
    added = [...now].filter((id) => !was.has(id));
    removed = [...was].filter((id) => !now.has(id));
    changed = [...now].filter((id) => was.has(id) && api.getPart(before, id) !== api.getPart(after, id));
  }
  const parts: { id: number; positions: Float32Array; normals: Float32Array }[] = [];
  const transfer: ArrayBuffer[] = [];
  for (const id of new Set([...changed, ...added])) {
    const part = api.getPart(after, id);
    if (!part && removed.includes(id)) continue; // gone after (an id removed and added again is drawn)
    const drawn = part ? questions.drawPart(after as never, id) : null;
    const [positions, normals] = drawn ? [drawn.position, drawn.normal] : [new Float32Array(0), new Float32Array(0)];
    parts.push({ id, positions, normals });
    transfer.push(positions.buffer as ArrayBuffer, normals.buffer as ArrayBuffer);
  }
  return { answer: { ok: true, parts, removed, added, notes: [...(c.notes ?? [])], triangles: api.designTriangleCount(after) }, transfer };
}

/**
 * What was asked of a document, for the log: JSON, each file and picture still held as base64. It is what somebody who looks
 * into the failure runs again.
 */
function askedText(asked: readonly Asked[]): string {
  return JSON.stringify(asked, (_k, v: unknown) => (v instanceof Uint8Array ? { base64: Buffer.from(v.buffer, v.byteOffset, v.byteLength).toString('base64') } : ArrayBuffer.isView(v) ? Array.from(v as unknown as ArrayLike<number>) : v));
}

/** An own picture as the page takes it: its pixels in a buffer of their own, so the transfer takes nothing else. */
function ownAnswer(img: api.OwnTextureImage): OwnTextureAnswer {
  // Always a copy: core keeps the picture's own pixels, which a transfer would take away.
  const px = img.px.slice();
  return { ok: true, key: img.key, w: img.w, h: img.h, px, wrapU: img.wrapU, wrapV: img.wrapV, mipmaps: img.mipmaps };
}

/**
 * The UV editor's waste and bytes (R22): the texture the first picked face shows, by its slot and, on a sheet, the piece
 * whose rect holds the islands' middle; waste is 1 less its islands' UV area over the picture's (its rect's share of the
 * sheet), null on a repeating texture, a library texture, a slot with no texture or the Effects layer; bytes are the
 * texture row's (its slot's when no row holds the face).
 */
export function uvFigures(d: api.Design, layer: api.UvLayer, islands: readonly api.Island[], report: api.PaletteReport): { waste: number | null; bytes: number } {
  const slotOf = (i: api.Island): number | null => {
    const face = api.facesOf(d, i.part, i.state ?? null)[i.faces[0]!];
    return face ? (api.faceAttributes(face).texIndex ?? 0) & 0x0f : null;
  };
  const first = islands[0];
  const slot = first ? slotOf(first) : null;
  if (!first || slot === null) return { waste: null, bytes: 0 };
  const row = report.slots.find((x) => x.slot === slot);
  const size = row?.size ?? null;
  // Whether island `i`'s middle lies in rect `r` (px on the slot's sheet, y down from the top; UV v up).
  const inRect = (i: api.Island, r: readonly number[]): boolean => {
    if (!size) return false;
    const [x, y] = [((i.bounds[0] + i.bounds[2]) / 2) * size[0], (1 - (i.bounds[1] + i.bounds[3]) / 2) * size[1]];
    return x >= r[0]! && x <= r[0]! + r[2]! && y >= r[1]! && y <= r[1]! + r[3]!;
  };
  const on = report.textures.filter((t) => t.place?.slot === slot);
  const tex = on.find((t) => t.place?.rect && inRect(first, t.place.rect)) ?? on.find((t) => !t.place?.rect) ?? null;
  const bytes = tex?.bytes ?? row?.bytes ?? 0;
  if (layer !== 'base' || !tex || tex.repeats || tex.kind !== 'image' || !size) return { waste: null, bytes };
  const rect = tex.place?.rect;
  const area = rect ? (rect[2] * rect[3]) / (size[0] * size[1]) : 1;
  // The islands on the same texture: the same slot, and on a sheet the same piece.
  const used = islands.filter((i) => slotOf(i) === slot && (!rect || inRect(i, rect))).reduce((a, i) => a + i.areaUv, 0);
  return { waste: Math.max(0, Math.min(1, 1 - used / area)), bytes };
}

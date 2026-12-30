// SPDX-License-Identifier: MIT
// The page's view of the window's document, which lives in the document worker (1b design §5.1). A WindowDoc holds
// the port to it and the CheckClient over that port; each open gives a DocumentHost, a view of that document that
// follows the worker's steps: the page's own core holds a copy of the design and its companion, and patches it with each
// step ('stepped'), or reads it whole ('whole': at an open, and when a step was missed). The marks say which
// state the page shows: two equal marks are the same design and companion.
import * as api from '@drydock-soh/core/api';
import { giveOwnFont, onLost, op, ready, restart, type ChangeRecord, type FacesApart, type PreviewBody, type PreviewOutfit, type PreviewOutfitKind } from '@drydock-soh/core-rs';
import type { Became, DocEvent, DocRequest, SaveAnswer, SaveBegun, SaveWritten, StepEvent, WholeEvent, DoorDefaultsAnswer, HistoryAnswer, ImagePreviewAnswer, ImagePreviewOptions, ImportAnswer, LaidLayersAnswer, PackPlanAnswer, PackPlanOptions, RoomAnswer, PaintDueAnswer, PaletteAnswer, PickAnswer, PickAsk, PreviewAnswer, SweepAnswer, SweepStateName, SystemsAnswer, StarterAnswer, SystemsCrewAnswer, FinalizeAnswer, UvIslandsAnswer, UvDisplayAnswer, AtlasPlanAnswer, AtlasPlanOptions, FigureAnswer, FigureArchetypeAnswer, PanelFilesAnswer, PreviewLoadAnswer, TrimUseAnswer } from '../shared/doc-protocol';
import type { FitAnswer, FitShown, InteriorAnswer, InteriorAsk, InteriorKind, PreviewWant } from '../shared/interior-protocol';
import type { UvDisplayItem } from '../shared/uv-display';
import type { WireAnswer } from '../shared/wire-edges';
import type { LibraryTextureAnswer, OwnTextureAnswer } from '../shared/library-texture';
import type { DrydockBridge } from '../shared/ipc';
import type { PackedTopology } from '../shared/packed-topology';
import { TEXT } from '../shared/text';
import { pastStates, type State } from './past-states';
import { givePageFonts } from './page-fonts';

/** The problem list's state: the newest result, which problems in it are new, whether a newer one is coming, a failure. */
export interface ChecksState {
  result: api.CheckResult | null;
  newKeys: ReadonlySet<string>;
  updating: boolean;
  failed: string | null;
}

export type SaveData = Awaited<ReturnType<api.CheckClient['save']>>;

/** What takeOutside takes (HostRequest 'takeOutside'). */
export type OutsideTake = Parameters<api.CheckClient['takeOutside']>[0];

/**
 * Asks the user what may be done for room on the palette, when a hand edit was refused for want of slots. `offers` answers
 * what there is, on the design as shown; `take` tries the edit again with the offers named and answers null once it is made,
 * else why not. Answers whether it was made.
 */
export type RoomAsker = (ask: { offers: Promise<RoomAnswer>; take: (names: readonly string[]) => Promise<Error | null> }) => Promise<boolean>;
let askRoom: RoomAsker | null = null;
/** The window's one way to ask (surface/room-dialog.ts). With none, the refusal stands. */
export function setRoomAsker(ask: RoomAsker | null): void {
  askRoom = ask;
}

/** What the page needs from an open design. */
export interface DocumentHost {
  readonly design: api.Design;
  /**
   * One undo step named `label`, and what it changed (with core's notes). Null when nothing changed and core said
   * nothing; when nothing changed but core said why (a merge by distance that found no points close enough), a parts
   * change naming no parts, with those notes, and still no step. Rejects with core's SohError on a refusal, changing
   * nothing. `companion` goes with the edits as the same step (a hand "Make symmetric now": the part and its switch
   * together); a refusal of either refuses both. With no edits, the step is the companion edit alone, under
   * `label`, with its notes (Make Prop). An edit refused for want of palette slots asks the user first what may be done for
   * room (setRoomAsker), and goes in with that as one step; it is refused as it was when they decline.
   */
  edit(label: string, edits: readonly api.Edit[], o?: { companion?: api.CompanionEdit }): Promise<api.ChangeEvent | null>;
  /**
   * The version the reply to this page's last `edit` or `amend` that made a step carried, or null before one: what an
   * amend of that step is asked at, so the adjust-last panel never depends on when the step event arrives. An edit
   * that made no step, or a refusal, leaves it.
   */
  readonly lastVersion: number | null;
  /**
   * The host's lastStepVersion as the last step event gave it (DocEvent 'step' `stepVersion`): the version an amend is
   * taken at now. A reference rename's step leaves it; null before the first step since the open.
   */
  readonly lastStepVersion: number | null;
  /**
   * Makes the last step again with `edits` in its place, as one undo step named `label` (the adjust-last panel), when
   * `version` is still the version of the last step on the history (pass lastVersion); the change from the state shown
   * before. 'stale' when another step (the user's, Claude's, an undo or redo) came after it: nothing changed. Other
   * refusals reject with core's SohError as `edit` does, and leave the step as it was. Wrap `edits` with api.handEdits
   * as every hand edit is. `companion` goes with the edits as `edit`'s does; with no edits, the step is that companion
   * edit alone, under `label` (Make Prop's panel renaming its prop).
   */
  amend(version: number, label: string, edits: readonly api.Edit[], o?: { companion?: api.CompanionEdit }): Promise<api.ChangeEvent | null | 'stale'>;
  /** One companion edit as an undo step, and the change it brought; null when it changed nothing. */
  companionEdit(e: api.CompanionEdit): Promise<api.ChangeEvent | null>;
  /**
   * Renames reference pictures a save stored under new names (old relative path to new) in the companion and its whole
   * undo history, with no undo step of its own. saveDone does this; it is asked alone of a worker started after the one that
   * began the save was lost.
   */
  renameReferences(renamed: Record<string, string>): Promise<api.ChangeEvent | null>;
  /**
   * Renames library refs a save to another folder rebased (old relative path to new) in the companion and its whole
   * undo history, with no undo step of its own. saveDone does this; it is asked alone of a worker started after the one that
   * began the save was lost.
   */
  renameLibraryPaths(renamed: Record<string, string>): Promise<api.ChangeEvent | null>;
  /**
   * Gives paint layers their pixels from their PNGs (by the names the companion gives them), one at a time say, with no
   * undo step, and answers those loaded, those the user should know of and the textures whose sheet may be older (CheckClient.loadLayers).
   */
  loadLayers(files: Readonly<Record<string, api.LayerBytes>>): Promise<{ trouble: api.LayerTrouble[]; older: string[]; loaded: string[] }>;
  /** Gives font files to the page's core and the worker's. */
  giveFonts(fonts: readonly { readonly sha256: string; readonly bytes: Uint8Array }[]): Promise<void>;
  /**
   * Begins a save to a file: the sheets are drawn from their layers and the hull volume is stored, as part of the state
   * shown and with no undo step, and this gives the bytes and every file to write, of the state `mark`. `include`: layers to
   * give the picture of though their files should hold it. `anew`: with a companion of the session's own, where the design's couldn't be read. End it with saveDone, or saveDrop where the design wasn't written.
   */
  saveBegin(include: readonly string[], anew?: boolean): Promise<SaveBegun>;
  /**
   * Says what main wrote for a save: every state of the undo history takes the names and hashes the files have, with no
   * step, and `saved` moves along where it names one of them. Refused, no state has any of it.
   */
  saveDone(written: SaveWritten, path?: string, left?: boolean): Promise<void>;
  /** Ends save `save` with nothing written, or after a saveDone that was refused. One that is over is no fault. */
  saveDrop(save: number): void;
  /**
   * Takes in a file another program changed (CheckClient.takeOutside): what became of it for each layer or texture that has
   * it, and the change when it was loaded, one undo step named `label`. Waits for a drag to end.
   */
  takeOutside(o: OutsideTake): Promise<{ change: api.ChangeEvent | null; outside: api.OutsideResult[] }>;
  /** Draws the sheets of the textures `only` names again, when they are out of date with their layers, as part of the step before: no undo step of its own. */
  commitSheets(only: readonly string[]): Promise<api.SheetNotes>;
  /** The paint and the unsaved images as the page holds them, and which layers' files still hold their pixels: what a replaced worker, or a recovery copy, is given. */
  readonly held: api.HeldPaint;
  /** `forget`: the last step goes as if it had never been made (a drag put back): no redo entry, and the redo it cleared is back. */
  undo(o?: { forget?: boolean; version?: number }): Promise<api.ChangeEvent | null>;
  redo(): Promise<api.ChangeEvent | null>;
  readonly undoLabel: string | null;
  readonly redoLabel: string | null;
  /** The worker's mark of the state the page shows: equal marks are the same design and companion, whatever objects the page holds. */
  readonly mark: string;
  /**
   * The mark of the state the disk holds, null when no state may count as that: the page sets it when a save or an open
   * says which state it was. A part of a save or an open that changes that state in place (a file's name, hash or pixels)
   * moves it along, by what the worker says the state became, so an edit still on its way never counts as saved.
   */
  saved: string | null;
  /** The companion's text as it is now, or null when no step has changed the companion since the open. */
  readonly companionText: string | null;
  /**
   * The companion as the page shows it, with its paint layers' pixels and its unsaved images. An unreadable text reads as
   * api.EMPTY_COMPANION. A step that leaves the companion as it was leaves this the same object.
   */
  readonly companion: api.Companion;
  /**
   * The 3D cursor in feet: the opened companion's (api.cursorOf) until setCursor moves it. Kept beside the companion,
   * outside the undo history: undo, redo and Claude's steps leave it, and it never makes the design unsaved.
   */
  readonly cursor: api.Vec3;
  /**
   * Puts the 3D cursor at `at`: `cursor` changes and the onCursor listeners hear it at once, in call order, then the
   * worker is told (no step, no mark change; the next save writes it). Resolves true when the worker's cursor moved.
   * The worker takes requests in the order posted, so the last call wins on both sides. A refusal (only a point that
   * isn't three finite numbers) rejects and puts back the cursor of the last call the worker took.
   */
  setCursor(at: api.Vec3): Promise<boolean>;
  /** Calls `fn` each time `cursor` changes; returns the call that stops it. */
  onCursor(fn: () => void): () => void;
  /** The design's bytes and companion as they are, with nothing settled; `mark` is the state the bytes are of, or null when the worker gave none. */
  save(): Promise<SaveData & { mark: string | null }>;
  /**
   * Calls `fn` after each change. `record` says what differs between the state shown before and now, part by part; null when
   * that isn't known (a step was missed, so the design was read again), and everything may differ.
   */
  onChange(fn: (e: api.ChangeEvent, by: 'user' | 'claude', said: string | undefined, record: ChangeRecord | null) => void): () => void;
  readonly checks: ChecksState;
  onChecks(fn: () => void): () => void;
  setShapeNotes(on: boolean): Promise<void>;
  tell(m: { type: 'view'; view: WindowView } | { type: 'busy'; on: boolean } | { type: 'editing'; part: number | null }): void;
  /**
   * The welded view of the part edit mode is open on, as the worker sent it with the last step, when that step changed
   * the part (tell 'editing' names the part); null otherwise. Read it from onChange.
   */
  readonly weld: PackedTopology | null;
  /**
   * Whether the last step was a request's own change in place, with no undo step and no step undone (a save's settled
   * hull volume, its committed paint): the state shown took a new mark, and the history moved nowhere. Read it from onChange.
   */
  readonly inPlace: boolean;
  /**
   * Asks the worker for a loop or Select Similar on part `part` of the design as the page shows it (PickAsk). Answered
   * stale when a step is on its way, and stale too when the worker is gone or the host retired, so the caller works it
   * out itself.
   */
  pick(part: number, ask: PickAsk): Promise<PickAnswer>;
  /**
   * Asks the worker what `edits` would give, run on the design as the page shows it, with no step (PreviewAnswer). Send
   * the list the page would commit (live symmetry's wrapping included). Ask only when a field is committed or a pick
   * changes, never during a drag. Stale when a step is on its way, when a newer preview came before this one ran, and
   * when the worker is gone or the host retired. `want`: figures worked out on the same trial (Interior's drags, which
   * ask at every move, one at a time: renderer/interior/drag.ts).
   */
  preview(edits: readonly api.Edit[], want?: PreviewWant): Promise<PreviewAnswer>;
  /**
   * A question of the Interior tab (InteriorAsks) about the design as the page shows it. Stale when a step is on its way,
   * the worker is lost first or the host retired. Panels ask through interior/follow.ts, which asks again by itself.
   */
  interior<K extends InteriorKind>(ask: InteriorAsk<K>): Promise<InteriorAnswer<K>>;
  /**
   * Fits a walked space to a modeled room's parts in a thread of its own: `coarse` hears a first form of it, the answer is
   * the end. `stop` ends it (it answers stale), as a newer fit or a step does.
   */
  fitWalked(parts: readonly number[], fit: api.FitAsk, coarse: (f: FitShown) => void): { readonly end: Promise<FitAnswer>; stop(): void };
  /**
   * Asks the worker for part `part`'s wireframe edges (shared/wire-edges.ts) on the design as the page shows it. Stale
   * when a step is on its way, when the worker is gone or the host retired.
   */
  wire(part: number): Promise<WireAnswer>;
  /**
   * Asks the worker for api.doorDefaults on parts `ids` of the design as the page shows it (Make Door's starting rows).
   * Stale when a step is on its way, when the worker is gone or the host retired.
   */
  doorDefaults(ids: readonly number[]): Promise<DoorDefaultsAnswer>;
  /**
   * File › Import: sends the file's bytes to the worker once and gives the token they are held under until
   * dropImport (or another design is opened). An importMesh edit or preview whose data is `{ held: token }` gets them
   * in the worker. -1 when the worker is gone or the host retired (nothing is held then).
   */
  holdImport(data: Uint8Array): number;
  /** The worker lets go of the file held under `token`. */
  dropImport(token: number): void;
  /**
   * api.previewImport's report for the file held under `token` with `opts`, on the design as the page shows it
   * (ImportAnswer). Stale when a step is on its way, and when the worker is gone or the host retired.
   */
  importReport(token: number, opts: api.ImportOptions): Promise<ImportAnswer>;
  /**
   * Edit › Undo History's list: the worker's undo history, each step's label and who made it, and how many are in the
   * design now (HistoryAnswer). Null when the worker is gone or the host retired.
   */
  history(): Promise<HistoryAnswer | null>;
  /**
   * Turret `part`'s map of blocked shots on the ship in `state`, worked out in a thread of its own: `coarse` hears the
   * coarse map, the answer is the fine one. `stop` ends it (it answers stale), as a newer sweep or an edit does.
   */
  sweep(part: number, state: SweepStateName, coarse: (s: api.TurretSweep) => void): { readonly end: Promise<SweepAnswer>; stop(): void };
  /**
   * Library texture `texId`'s pixels as the game loads that id, decoded by core in the worker at the mip level that fits
   * `maxSize` (LibraryTextureAnswer). Not tied to the design. 'stale' when the worker is lost first or the host retired.
   */
  libraryTexture(texId: number, maxSize: number): Promise<LibraryTextureAnswer>;
  /**
   * Surface effect frame `file`'s pixels (a name core's effectImage gives), decoded by core in the worker from its
   * bundled copy (LibraryTextureAnswer, level 0). Not tied to the design. 'stale' when the worker is lost first or the
   * host retired.
   */
  effectFrame(file: string): Promise<LibraryTextureAnswer>;
  /**
   * Part `part`'s own picture as core's 'edit' look samples it, with icon parts in set `iconParts`, or the one a finished ship shows ('ship') (OwnTextureAnswer),
   * for the design as the page shows it: stale when a step is on its way, the worker is lost first or the host retired.
   */
  ownTexture(part: number, iconParts: 'drydock' | 'game' | 'ship'): Promise<OwnTextureAnswer>;
  /**
   * The Surface tab's palette (api.paletteReport) for the design as the page shows it, worked out in the worker (its
   * compressed figure runs zstd). Stale when a step is on its way, the worker is lost first or the host retired.
   */
  paletteReport(): Promise<PaletteAnswer>;
  /**
   * The Systems tab's view (SystemsView) at `quality`, worked out in the worker for the design as the page shows it; with
   * `preview`, for the design those edits would give, with no step. Stale when a step is on its way, the worker is lost
   * first or the host retired. Core's refusal comes as `refused`.
   */
  systems(quality: number, preview?: readonly api.Edit[]): Promise<SystemsAnswer>;
  /** First volumes for a ship whose hull nobody has shared out yet, found by the worker; the caller stores them. */
  systemsStarter(): Promise<StarterAnswer>;
  /** The Crew section of the design shown, from its checks: they take seconds on a large ship, so this answers after `systems` (stale if the design moved on first). */
  systemsCrew(quality: number): Promise<SystemsCrewAnswer>;
  /**
   * The finalize pass on a copy of the design as the page shows it (FinalizeAnswer, Systems S1 Task 7); `onStep` hears each step as it starts. The design itself is never changed. Stale
   * when a step comes during the pass, the worker is lost first or the host retired. One pass at a time.
   */
  finalizePlan(onStep?: (s: api.FinalizeStep) => void): Promise<FinalizeAnswer>;
  /** Stops the running finalize pass between two of its steps; its answer is then refused with TEXT.finalize.stopped. Nothing when none runs. */
  finalizeStop(): void;
  /**
   * The UV editor's islands of `faces` on `layer`, with its figures' waste and bytes (UvIslandsAnswer, Surface B Task 4),
   * for the design as the page shows it. Stale when a step is on its way, the worker is lost first or the host retired.
   */
  uvIslands(faces: readonly api.UvSelection[], layer: api.UvLayer): Promise<UvIslandsAnswer>;
  /**
   * What each strip and piece of `texture` is used for on the ship (TrimUseAnswer), for the design as the page shows it.
   * Stale when a step is on its way, the worker is lost first or the host retired.
   */
  trimUse(texture: string): Promise<TrimUseAnswer>;
  /**
   * The view's UV displays' corners, figures and seams for `items` (UvDisplayAnswer, Task 6), for the design as the page
   * shows it, worked out in the worker a slice at a time. Stale when a step is on its way, a newer ask took its place, the
   * worker is lost first or the host retired.
   */
  uvDisplay(items: readonly UvDisplayItem[]): Promise<UvDisplayAnswer>;
  /**
   * What Atlas into One Sheet would do with `target` (faces, or texture ids) and the source images `sources`
   * (AtlasPlanAnswer, Surface B Task 5): the plan with a thumbnail of the sheet, changing nothing. Stale when the
   * design moved on, the worker is gone or the host retired.
   */
  planAtlas(target: readonly api.UvSelection[] | { readonly textures: readonly string[] }, sources: Readonly<Record<string, Uint8Array>>, opts: AtlasPlanOptions): Promise<AtlasPlanAnswer>;
  /**
   * An import's before and after (api.previewImage) worked out in the worker, not tied to the design. Refused with
   * TEXT.document.closedHost when the worker is lost first or the host retired.
   */
  previewImage(src: Uint8Array | { w: number; h: number; rgba: Uint8Array }, opts: ImagePreviewOptions): Promise<ImagePreviewAnswer>;
  /**
   * What Pack would do (api.planPack) with `sources` (the texture list's source PNGs, by texture id), on the design as
   * the page shows it, changing nothing. Stale when a step is on its way, the worker is lost first or the host retired.
   */
  planPack(sources: Readonly<Record<string, Uint8Array>>, opts: PackPlanOptions): Promise<PackPlanAnswer>;
  /**
   * Which of the layered textures `textures` have a sheet behind its layers (api.commitDue, worked out in the worker), for
   * the design as the page shows it. Stale when a step is on its way, the worker is lost first or the host retired.
   */
  paintDue(textures: readonly string[]): Promise<PaintDueAnswer>;
  /**
   * The face-set masks and gradients texture `texture`'s layers show (api.laidLayers, worked out in the worker), for
   * api.stackDrawer; `have`, the key of those the page holds, is answered with no layers while they are still right. With
   * `asIf`, as they would be with a mask the user is still choosing. Stale as paintDue is.
   */
  laidLayers(texture: string, have: string | null, asIf?: api.MaskAsIf | null): Promise<LaidLayersAnswer>;
  /**
   * The file of the design as the page shows it, for Preview to run (PreviewLoadAnswer): not packed, and with no undo step and
   * nothing settled. Stale when a step is on its way, the worker is lost first or the host retired.
   */
  previewLoad(): Promise<PreviewLoadAnswer>;
  /** The pictures and fonts Preview's station panels are painted with (PanelFilesAnswer). Not tied to the design. Stale when the worker is lost first or the host retired. */
  panelFiles(): Promise<PanelFilesAnswer>;
  /** A person of Preview to draw, in what they wear, with the pictures (FigureAnswer). Not tied to the design. Stale when the worker is lost first or the host retired. */
  figure(body: PreviewBody, outfit: PreviewOutfit): Promise<FigureAnswer>;
  /** API 1.3 multi-archetype figure + pictures loaded from dist/assets/bodies. */
  figureArchetype(speciesKey: string | null, body: PreviewBody, outfitKind: PreviewOutfitKind, outfitTexFile?: string | null, maskFile?: string | null): Promise<FigureArchetypeAnswer>;
  onTool(fn: (state: 'waiting' | 'running' | 'done', name: string) => void): () => void;
  dispose(): void;
}

/** What the worker answers the Surface tab's asks with (surfaceAsk). */
type SurfaceAnswer = InteriorAnswer | PaletteAnswer | SystemsAnswer | SystemsCrewAnswer | StarterAnswer | ImagePreviewAnswer | PackPlanAnswer | RoomAnswer | UvIslandsAnswer | TrimUseAnswer | UvDisplayAnswer | AtlasPlanAnswer | PaintDueAnswer | LaidLayersAnswer | PreviewLoadAnswer | FigureAnswer | FigureArchetypeAnswer | PanelFilesAnswer;
type SaveAnswered = Extract<SaveAnswer, { ok: true }>;
/** The view the page tells the worker of (the tools' WindowView, through the shared protocol). */
type WindowView = Extract<DocRequest, { type: 'view' }>['view'];
type ChangeFn = (e: api.ChangeEvent, by: 'user' | 'claude', said: string | undefined, record: ChangeRecord | null) => void;
type ToolFn = (state: 'waiting' | 'running' | 'done', name: string) => void;

const EMPTY: ReadonlySet<string> = new Set();

/** Calls each listener; one that throws is logged and doesn't stop the rest. */
function each<A extends unknown[]>(fns: Set<(...a: A) => void>, ...a: A): void {
  for (const fn of [...fns]) {
    try {
      fn(...a);
    } catch (err) {
      console.error('a document listener failed', err);
    }
  }
}

/** What `r` changed, as the listeners that don't draw hear it: a 'design' change where the design's own name or palette did, a 'companion' one where the design is the same. */
export function eventOf(r: ChangeRecord): api.ChangeEvent {
  const parts = { added: [...r.added], removed: [...r.removed], changed: [...r.changed] };
  const said = { ...(r.notes.length ? { notes: r.notes } : {}), ...(r.warnings.length ? { warnings: r.warnings } : {}) };
  const keys = [...r.companion];
  const rest = { ...said, ...(r.overlays ? { overlays: r.overlays } : {}), ...(r.across?.length ? { across: r.across } : {}), ...(keys.length ? { companion: keys } : {}) };
  if (r.head.name || r.head.images) return { kind: 'design', ...parts, ...rest };
  if (r.head.properties || parts.added.length || parts.removed.length || parts.changed.length || !keys.length) return { kind: 'parts', ...parts, ...(r.head.properties ? { props: true as const } : {}), ...rest };
  return { kind: 'companion', keys, ...(r.notes.length ? { notes: r.notes } : {}) };
}

function subscribe<T>(set: Set<T>, fn: T): () => void {
  set.add(fn);
  return () => void set.delete(fn);
}

/** The worker's port as the bridge carries it: requests go to main, the worker's events and its loss come back. */
export function bridgePort(bridge: Pick<DrydockBridge, 'docPost' | 'onDoc' | 'onDocLost'>): api.PortLike {
  return {
    postMessage: (m) => bridge.docPost(m),
    listen: (fn) => bridge.onDoc(fn),
    onClose: (fn) => bridge.onDocLost(fn),
  };
}

/** An open under way: what its host is made with, and who waits for it. */
interface Opening {
  readonly onDisk: readonly string[];
  readonly made: (host: Shown) => void;
  readonly failed: (err: unknown) => void;
}

/** One worker's connection: its port, the CheckClient over it, and what the WindowDoc saw go out. */
class Link {
  readonly client: api.CheckClient;
  private clientFn: ((m: unknown) => void) | null = null;
  private closeFn: ((reason: string) => void) | null = null;
  private readonly stops: (() => void)[] = [];
  /** The id of the newest save and open requests posted. */
  lastSave = 0;
  lastOpen = 0;
  /** Open requests whose design the page hasn't yet, by id. */
  readonly opens = new Map<number, Opening>();
  /** The one of them the worker has taken: the next 'whole' is its design. */
  opened: Opening | null = null;
  /** Save requests sent and not yet answered; then the mark their ok reply carried, until taken. */
  readonly saves = new Map<number, string | null>();
  dead = false;
  /** Why it ended, as main said it. */
  private why: string = TEXT.document.closedHost;
  /** Picks asked and not yet answered, by id. */
  private readonly picks = new Map<number, (a: PickAnswer) => void>();
  private lastPick = 0;
  /** Previews asked and not yet answered, by id. */
  private readonly previews = new Map<number, (a: PreviewAnswer) => void>();
  private lastPreview = 0;

  constructor(
    readonly port: api.PortLike,
    incoming: (link: Link, m: unknown) => void,
    lost: (link: Link, reason: string) => void,
  ) {
    this.stops.push(
      port.listen((m) => {
        if (this.dead) return;
        incoming(this, m);
        this.clientFn?.(m);
      }),
    );
    const onClose = port.onClose?.((reason) => {
      if (this.dead) return;
      this.dead = true;
      this.why = reason;
      this.closeFn?.(reason);
      lost(this, reason);
    });
    if (onClose) this.stops.push(onClose);
    // The client's port: each request is seen first, so the WindowDoc knows the ids of the opens and saves.
    this.client = new api.CheckClient({
      postMessage: (m) => {
        const r = m as api.HostRequest;
        if (r.type === 'open') {
          this.lastOpen = r.id;
        } else if (r.type === 'save') {
          this.lastSave = r.id;
          this.saves.set(r.id, null);
        }
        port.postMessage(m);
      },
      listen: (fn) => {
        this.clientFn = fn;
        return () => {
          this.clientFn = null;
        };
      },
      onClose: (fn) => {
        this.closeFn = fn;
        return () => {
          this.closeFn = null;
        };
      },
    });
  }

  private lastWhole = 0;
  /** Asks the worker for the whole state ('whole'). */
  askWhole(): void {
    this.port.postMessage({ type: 'whole', id: ++this.lastWhole } satisfies DocRequest);
  }

  /** Posts a pick about the design marked `mark` and waits for its answer (stale if the worker is lost first). */
  pick(mark: string, part: number, ask: PickAsk): Promise<PickAnswer> {
    const id = ++this.lastPick;
    return new Promise((resolve) => {
      this.picks.set(id, resolve);
      this.port.postMessage({ type: 'pick', id, mark, part, ask } satisfies DocRequest);
    });
  }

  private readonly wires = new Map<number, (a: WireAnswer) => void>();
  private lastWire = 0;

  /** Posts a wire request about the design marked `mark` and waits for its answer (stale if the worker is lost first). */
  wire(mark: string, part: number): Promise<WireAnswer> {
    const id = ++this.lastWire;
    return new Promise((resolve) => {
      this.wires.set(id, resolve);
      this.port.postMessage({ type: 'wire', id, mark, part } satisfies DocRequest);
    });
  }

  private readonly defaults = new Map<number, (a: DoorDefaultsAnswer) => void>();
  private lastDefaults = 0;

  /** Posts a doorDefaults request about the design marked `mark` and waits for its answer (stale if the worker is lost first). */
  doorDefaults(mark: string, ids: readonly number[]): Promise<DoorDefaultsAnswer> {
    const id = ++this.lastDefaults;
    return new Promise((resolve) => {
      this.defaults.set(id, resolve);
      this.port.postMessage({ type: 'doorDefaults', id, mark, ids: [...ids] } satisfies DocRequest);
    });
  }

  /** A doorDefaults request's answer from the worker. */
  doorDefaulted(id: number, a: DoorDefaultsAnswer): void {
    const done = this.defaults.get(id);
    this.defaults.delete(id);
    done?.(a);
  }

  /** A wire request's answer from the worker. */
  wired(id: number, a: WireAnswer): void {
    const done = this.wires.get(id);
    this.wires.delete(id);
    done?.(a);
  }

  /** A pick's answer from the worker. */
  picked(id: number, a: PickAnswer): void {
    const done = this.picks.get(id);
    this.picks.delete(id);
    done?.(a);
  }

  /** Posts a preview of `edits` on the design marked `mark` and waits for its answer (stale if the worker is lost first). */
  preview(mark: string, edits: readonly api.Edit[], want?: PreviewWant): Promise<PreviewAnswer> {
    const id = ++this.lastPreview;
    return new Promise((resolve) => {
      this.previews.set(id, resolve);
      this.port.postMessage({ type: 'preview', id, mark, edits: [...edits], ...(want ? { want } : {}) } satisfies DocRequest);
    });
  }

  /** A preview's answer from the worker. */
  previewed(id: number, a: PreviewAnswer): void {
    const done = this.previews.get(id);
    this.previews.delete(id);
    done?.(a);
  }

  /** Tokens for held imports: one counter for the link, so no two files share one. */
  private lastHeld = 0;
  private readonly reports = new Map<number, (a: ImportAnswer) => void>();
  private lastReport = 0;

  /** Posts a file to hold and gives its token. */
  holdImport(data: Uint8Array): number {
    const id = ++this.lastHeld;
    this.port.postMessage({ type: 'holdImport', id, data } satisfies DocRequest);
    return id;
  }

  dropImport(id: number): void {
    this.port.postMessage({ type: 'dropImport', id } satisfies DocRequest);
  }

  /** Posts an import report request about the design marked `mark` and waits for its answer (stale if the worker is lost first). */
  importReport(mark: string, held: number, opts: api.ImportOptions): Promise<ImportAnswer> {
    const id = ++this.lastReport;
    return new Promise((resolve) => {
      this.reports.set(id, resolve);
      this.port.postMessage({ type: 'importReport', id, mark, held, opts } satisfies DocRequest);
    });
  }

  /** An import report's answer from the worker. */
  importReported(id: number, a: ImportAnswer): void {
    const done = this.reports.get(id);
    this.reports.delete(id);
    done?.(a);
  }

  private readonly histories = new Map<number, (a: HistoryAnswer | null) => void>();
  private lastHistory = 0;

  /** Asks the worker for its undo history and waits for the list (null if the worker is lost first). */
  history(): Promise<HistoryAnswer | null> {
    const id = ++this.lastHistory;
    return new Promise((resolve) => {
      this.histories.set(id, resolve);
      this.port.postMessage({ type: 'history', id } satisfies DocRequest);
    });
  }

  /** The history's list from the worker. */
  historyListed(id: number, a: HistoryAnswer): void {
    const done = this.histories.get(id);
    this.histories.delete(id);
    done?.(a);
  }

  private readonly textures = new Map<number, (a: LibraryTextureAnswer) => void>();
  private lastTexture = 0;

  /** Asks the worker for a library texture's pixels and waits for them (stale if the worker is lost first). */
  libraryTexture(texId: number, maxSize: number): Promise<LibraryTextureAnswer> {
    const id = ++this.lastTexture;
    return new Promise((resolve) => {
      this.textures.set(id, resolve);
      this.port.postMessage({ type: 'libraryTexture', id, texId, maxSize } satisfies DocRequest);
    });
  }

  /** Asks the worker for an effect frame's pixels and waits for them (stale if the worker is lost first); answered as a library texture. */
  effectFrame(file: string): Promise<LibraryTextureAnswer> {
    const id = ++this.lastTexture;
    return new Promise((resolve) => {
      this.textures.set(id, resolve);
      this.port.postMessage({ type: 'effectFrame', id, file } satisfies DocRequest);
    });
  }

  private readonly owns = new Map<number, (a: OwnTextureAnswer) => void>();

  /** Asks the worker for part `part`'s own picture on the design marked `mark` and waits for it (stale if the worker is lost first). */
  ownTexture(mark: string, part: number, iconParts: 'drydock' | 'game' | 'ship'): Promise<OwnTextureAnswer> {
    const id = ++this.lastTexture;
    return new Promise((resolve) => {
      this.owns.set(id, resolve);
      this.port.postMessage({ type: 'ownTexture', id, mark, part, iconParts } satisfies DocRequest);
    });
  }

  /** An own picture's answer from the worker. */
  ownTextured(id: number, a: OwnTextureAnswer): void {
    const done = this.owns.get(id);
    this.owns.delete(id);
    done?.(a);
  }

  /** The Surface tab's asks (palette report, image preview, pack plan), answered by id; lost ones answer stale. */
  private readonly surfaceAsks = new Map<number, (a: SurfaceAnswer | null) => void>();
  private lastSurface = 0;

  /** Posts one of the Surface tab's asks and waits for its answer (null if the worker is lost first). */
  surfaceAsk<A extends SurfaceAnswer>(make: (id: number) => DocRequest): Promise<A | null> {
    const id = ++this.lastSurface;
    return new Promise((resolve) => {
      this.surfaceAsks.set(id, resolve as (a: SurfaceAnswer | null) => void);
      this.port.postMessage(make(id));
    });
  }

  /** A Surface ask's answer from the worker. */
  surfaceAnswered(id: number, a: SurfaceAnswer): void {
    const done = this.surfaceAsks.get(id);
    this.surfaceAsks.delete(id);
    done?.(a);
  }

  /** The finalize passes asked for and not answered yet, by id, with their step listener; at most one runs in the worker. */
  private readonly finalizes = new Map<number, { done: (a: FinalizeAnswer) => void; step?: (s: api.FinalizeStep) => void }>();
  private lastFinalize = 0;

  /** Posts a 'finalizePlan' and waits for its answer (stale if the worker is lost first). */
  finalizePlan(mark: string, onStep?: (s: api.FinalizeStep) => void): Promise<FinalizeAnswer> {
    const id = ++this.lastFinalize;
    return new Promise((done) => {
      this.finalizes.set(id, { done, ...(onStep ? { step: onStep } : {}) });
      this.port.postMessage({ type: 'finalizePlan', id, mark } satisfies DocRequest);
    });
  }

  /** Stops every pass this page asked for and the worker hasn't answered. */
  finalizeStop(): void {
    for (const id of this.finalizes.keys()) this.port.postMessage({ type: 'finalizeStop', id } satisfies DocRequest);
  }

  finalizeStepped(id: number, step: api.FinalizeStep): void {
    const f = this.finalizes.get(id);
    try {
      f?.step?.(step);
    } catch (e) {
      console.error('a finalize step listener failed', e);
    }
  }

  finalizePlanned(id: number, a: FinalizeAnswer): void {
    const f = this.finalizes.get(id);
    this.finalizes.delete(id);
    f?.done(a);
  }

  /** The fits asked for and not ended yet, by id, with who hears the coarse form. */
  private readonly fits = new Map<number, { done: (a: FitAnswer) => void; coarse: (f: FitShown) => void }>();
  private lastFit = 0;

  /** Posts a 'fitWalked' and waits for its end (stale if the worker is lost first). */
  fitWalked(mark: string, parts: readonly number[], fit: api.FitAsk, coarse: (f: FitShown) => void): { end: Promise<FitAnswer>; stop(): void } {
    const id = ++this.lastFit;
    const end = new Promise<FitAnswer>((done) => {
      this.fits.set(id, { done, coarse });
      this.port.postMessage({ type: 'fitWalked', id, mark, parts: [...parts], fit: structuredClone(fit) } satisfies DocRequest);
    });
    return { end, stop: () => void (this.fits.has(id) && !this.dead && this.port.postMessage({ type: 'fitStop', id } satisfies DocRequest)) };
  }

  fitCoarse(id: number, f: FitShown): void {
    this.fits.get(id)?.coarse(f);
  }

  fitEnded(id: number, a: FitAnswer): void {
    const f = this.fits.get(id);
    this.fits.delete(id);
    f?.done(a);
  }

  /** The sweeps asked for and not ended yet, by id, with who hears the coarse map. */
  private readonly sweeps = new Map<number, { done: (a: SweepAnswer) => void; coarse: (s: api.TurretSweep) => void }>();
  private lastSweep = 0;

  /** Posts a 'sweep' and waits for its end (stale if the worker is lost first). */
  sweep(mark: string, part: number, state: SweepStateName, coarse: (s: api.TurretSweep) => void): { end: Promise<SweepAnswer>; stop(): void } {
    const id = ++this.lastSweep;
    const end = new Promise<SweepAnswer>((done) => {
      this.sweeps.set(id, { done, coarse });
      this.port.postMessage({ type: 'sweep', id, mark, part, state } satisfies DocRequest);
    });
    return { end, stop: () => void (this.sweeps.has(id) && !this.dead && this.port.postMessage({ type: 'sweepStop', id } satisfies DocRequest)) };
  }

  sweepCoarse(id: number, s: api.TurretSweep): void {
    this.sweeps.get(id)?.coarse(s);
  }

  sweepEnded(id: number, a: SweepAnswer): void {
    const s = this.sweeps.get(id);
    this.sweeps.delete(id);
    s?.done(a);
  }

  private readonly saveAsks = new Map<number, { done: (a: SaveAnswered) => void; failed: (e: Error) => void }>();
  private lastSaveAsk = 0;

  /** Posts the start or the end of a save and waits for its answer. Rejects with the worker's refusal, or when the worker is lost first. */
  saveAsk(make: (id: number) => DocRequest): Promise<SaveAnswered> {
    if (this.dead) return Promise.reject(new Error(this.why));
    const id = ++this.lastSaveAsk;
    return new Promise((done, failed) => {
      this.saveAsks.set(id, { done, failed });
      this.port.postMessage(make(id));
    });
  }

  /** The worker's answer to a saveAsk. */
  saveAnswered(a: SaveAnswer): void {
    const asked = this.saveAsks.get(a.id);
    this.saveAsks.delete(a.id);
    if (a.ok) asked?.done(a);
    else asked?.failed(new Error(a.error));
  }

  /** A library texture's answer from the worker. */
  libraryTextured(id: number, a: LibraryTextureAnswer): void {
    const done = this.textures.get(id);
    this.textures.delete(id);
    done?.(a);
  }

  stop(): void {
    this.dead = true;
    for (const s of this.stops.splice(0)) s();
    for (const done of this.picks.values()) done({ ok: false, stale: true });
    this.picks.clear();
    for (const done of this.wires.values()) done({ ok: false, stale: true });
    this.wires.clear();
    for (const done of this.defaults.values()) done({ ok: false, stale: true });
    for (const done of this.surfaceAsks.values()) done(null);
    this.surfaceAsks.clear();
    for (const a of this.saveAsks.values()) a.failed(new Error(this.why));
    this.saveAsks.clear();
    for (const f of this.finalizes.values()) f.done({ ok: false, stale: true });
    this.finalizes.clear();
    for (const f of this.fits.values()) f.done({ ok: false, stale: true });
    this.fits.clear();
    for (const s of this.sweeps.values()) s.done({ ok: false, stale: true });
    this.sweeps.clear();
    this.defaults.clear();
    for (const done of this.previews.values()) done({ ok: false, stale: true });
    this.previews.clear();
    for (const done of this.reports.values()) done({ ok: false, stale: true });
    this.reports.clear();
    for (const done of this.histories.values()) done(null);
    this.histories.clear();
    for (const done of this.textures.values()) done({ ok: false, reason: 'stale' });
    this.textures.clear();
    for (const done of this.owns.values()) done({ ok: false, reason: 'stale' });
    this.owns.clear();
  }
}

/** The page's copy of one opened document, and the host the page uses on it. */
class Shown implements DocumentHost {
  mark: string;
  private savedMark: string | null = null;
  /** The layers' pixels as their files on disk hold them, by file: the same objects while they are unchanged. */
  private onDisk = new Map<string, api.Raster>();
  /** Whether a step has changed the companion since the open. */
  private companionStepped = false;
  private written: { of: api.Companion; text: string } | null = null;
  undoLabel: string | null = null;
  redoLabel: string | null = null;
  lastVersion: number | null = null;
  /** The offers the user took for the step of `version`: an amend of it takes them again. */
  private room: { readonly version: number; readonly names: readonly string[] } | null = null;
  lastStepVersion: number | null = null;
  retired = false;
  weld: PackedTopology | null = null;
  inPlace = false;
  /**
   * The design is on its way whole; until it comes the page shows the state before. `record`: what differs from that,
   * null when it isn't known. `asked`: it was asked for, or comes by itself.
   */
  waiting: { record: ChangeRecord | null; by: 'user' | 'claude'; said?: string; weld?: PackedTopology; asked: boolean } | null = null;
  readonly changeFns = new Set<ChangeFn>();
  readonly checkFns = new Set<() => void>();
  readonly toolFns = new Set<ToolFn>();
  readonly cursorFns = new Set<() => void>();
  cursor: api.Vec3;
  /** The cursor the worker last took (or the opened one), put back when a later call is refused. */
  private acceptedCursor: api.Vec3;
  /** setCursor calls made: a refusal puts the cursor back only when no call came after it. */
  private cursorCalls = 0;
  readonly checks: ChecksState = { result: null, newKeys: EMPTY, updating: true, failed: null };
  private readonly stops: (() => void)[] = [];
  /** No result has come since the open: the first one marks nothing as new. */
  private first = true;

  constructor(
    readonly link: Link,
    private state: State,
    /** The seq of the last step in `state`. */
    public lastSeq: number,
    mark: string,
    onDisk: readonly string[],
    cursor: api.Vec3,
  ) {
    this.mark = mark;
    this.saved = mark;
    this.noteOnDisk(onDisk);
    this.cursor = cursor;
    this.acceptedCursor = this.cursor;
    const c = link.client;
    this.checks.updating = c.updating;
    this.stops.push(
      c.onChecks((e) => {
        this.checks.result = e.result;
        this.checks.newKeys = this.first ? EMPTY : new Set(e.delta.added.map((p) => api.problemKey(p)));
        this.first = false;
        this.checks.failed = null;
        this.checks.updating = c.updating;
        each(this.checkFns);
      }),
      c.onUpdating((u) => {
        this.checks.updating = u;
        // A result that ends the wait flips `updating` just before it is handed over: the list is told once, with the
        // result, so it never shows the old result as current.
        if (!u && c.latest !== null && c.latest.result !== this.checks.result) return;
        each(this.checkFns);
      }),
      // After a failed load every version's check fails the same way: the list is told once, not once per version.
      c.onChecksFailed((e) => {
        this.checks.updating = c.updating;
        if (this.checks.failed === e.error) return;
        this.checks.failed = e.error;
        each(this.checkFns);
      }),
      c.onTiming((e) => {
        if (e.ms >= 250) console.info(`check: ${Math.round(e.ms)} ms, ${e.parts} parts`);
      }),
    );
  }

  get saved(): string | null {
    return this.savedMark;
  }
  set saved(mark: string | null) {
    // The worker counts for Claude by itself, but only the page knows of this.
    if (mark === null && this.savedMark !== null && !this.retired && !this.link.dead) this.link.port.postMessage({ type: 'unsaved' } satisfies DocRequest);
    this.savedMark = mark;
  }

  get design(): api.Design {
    return this.state.design;
  }

  get companion(): api.Companion {
    return this.state.companion;
  }

  get companionText(): string | null {
    if (!this.companionStepped) return null;
    const c = this.companion;
    // As the worker's own: the unsaved images and the paint go beside it (`held`).
    if (this.written?.of !== c) this.written = { of: c, text: api.writeCompanion(c) };
    return this.written.text;
  }

  private get pixels(): Readonly<Record<string, api.Raster>> {
    return this.companion.surface?.pixels ?? {};
  }

  get held(): api.HeldPaint {
    const { pixels } = this;
    return { pixels, images: this.companion.surface?.unsaved ?? {}, onDisk: Object.keys(pixels).filter((f) => this.onDisk.get(f) === pixels[f]) };
  }

  /** Shows `now`, which `record` says the difference to. The listeners aren't told yet. */
  take(now: State, record: ChangeRecord | null): void {
    const was = this.state;
    if (now.companion !== was.companion) this.companionStepped ||= record ? record.companion.length > 0 : api.writeCompanion(now.companion) !== api.writeCompanion({ ...was.companion });
    // Not known, and the core may be a new one: what the old one held is only read as a copy.
    this.state = now;
    pastStates.shown(now, was);
  }

  private live(): void {
    if (this.retired) throw new Error(TEXT.document.closedHost);
  }

  async edit(label: string, edits: readonly api.Edit[], o?: { companion?: api.CompanionEdit }): Promise<api.ChangeEvent | null> {
    this.live();
    const send = (list: readonly api.Edit[]) => this.link.client.edit(label, [...list], o?.companion !== undefined ? { companion: o.companion } : undefined);
    let r: Awaited<ReturnType<typeof send>> | undefined;
    let names: readonly string[] = [];
    try {
      r = await send(edits);
    } catch (err) {
      const ask = askRoom;
      if (ask === null || !(err as { noRoom?: number } | null)?.noRoom) throw err;
      const take = async (chosen: readonly string[]): Promise<Error | null> => {
        try {
          this.live();
          r = await send([api.clearSlots(chosen), ...edits]);
          names = chosen;
          return null;
        } catch (e) {
          return e instanceof Error ? e : new Error(String(e));
        }
      };
      await ask({ offers: this.roomOffers(edits), take });
      if (r === undefined) throw err;
    }
    if (r.change !== null) {
      this.lastVersion = r.version;
      this.room = names.length ? { version: r.version, names } : null;
    }
    if (r.change === null && r.notes.length) {
      return { kind: 'parts', added: [], removed: [], changed: [], notes: r.notes, ...(r.noteWarnings.length ? { warnings: r.noteWarnings } : {}) };
    }
    return r.change;
  }
  async amend(version: number, label: string, edits: readonly api.Edit[], o?: { companion?: api.CompanionEdit }): Promise<api.ChangeEvent | null | 'stale'> {
    this.live();
    let r: { version: number; change: api.ChangeEvent | null };
    // The step made anew starts on the design before the room was made.
    const room = this.room?.version === version ? this.room : null;
    try {
      r = await this.link.client.amend(version, label, room ? [api.clearSlots(room.names), ...edits] : [...edits], o?.companion !== undefined ? { companion: o.companion } : undefined);
    } catch (err) {
      if (err instanceof Error && err.message === api.AMEND_STALE) return 'stale';
      throw err;
    }
    if (r.change !== null) {
      this.lastVersion = r.version;
      if (room) this.room = { ...room, version: r.version };
    }
    return r.change;
  }
  async companionEdit(e: api.CompanionEdit): Promise<api.ChangeEvent | null> {
    this.live();
    return (await this.link.client.companionEdit(e)).change;
  }
  async renameReferences(renamed: Record<string, string>): Promise<api.ChangeEvent | null> {
    this.live();
    return (await this.link.client.renameReferences(renamed)).change;
  }
  async renameLibraryPaths(renamed: Record<string, string>): Promise<api.ChangeEvent | null> {
    this.live();
    return (await this.link.client.renameLibraryPaths(renamed)).change;
  }
  async loadLayers(files: Readonly<Record<string, api.LayerBytes>>): Promise<{ trouble: api.LayerTrouble[]; older: string[]; loaded: string[] }> {
    this.live();
    const { trouble, older, loaded } = await this.link.client.loadLayers({ ...files });
    return { trouble, older, loaded };
  }
  async giveFonts(fonts: readonly { readonly sha256: string; readonly bytes: Uint8Array }[]): Promise<void> {
    if (!fonts.length) return;
    this.live();
    for (const f of fonts) giveOwnFont(f);
    await this.link.client.loadLayers({}, [...fonts]);
  }
  async takeOutside(o: OutsideTake): Promise<{ change: api.ChangeEvent | null; outside: api.OutsideResult[] }> {
    this.live();
    const { change, outside } = await this.link.client.takeOutside(o);
    return { change, outside };
  }
  async commitSheets(only: readonly string[]): Promise<api.SheetNotes> {
    this.live();
    return (await this.link.client.commitSheets(only)).sheets;
  }
  /** The worker changed states in place: the saved one is the same state under its new mark. */
  follow(became: Became | undefined): void {
    if (became && this.saved !== null && Object.hasOwn(became, this.saved)) this.saved = became[this.saved]!;
  }
  /** Which layer files hold the pixels shown now, as the worker said with a reply: the steps before it are in. */
  noteOnDisk(files: readonly string[]): void {
    this.onDisk = new Map(files.flatMap((f) => (this.pixels[f] ? [[f, this.pixels[f]!] as const] : [])));
  }
  async saveBegin(include: readonly string[], anew = false): Promise<SaveBegun> {
    this.live();
    const a = await this.link.saveAsk((id) => ({ type: 'saveBegin', id, include: [...include], ...(anew ? { anew } : {}) }));
    if (!('begun' in a)) throw new Error(TEXT.save.workerStopped);
    return a.begun;
  }
  async saveDone(written: SaveWritten, path?: string, left?: boolean): Promise<void> {
    this.live();
    await this.link.saveAsk((id) => ({ type: 'saveDone', id, written, ...(path === undefined ? {} : { path }), ...(left ? { left } : {}) }));
  }
  saveDrop(save: number): void {
    if (!this.retired && !this.link.dead) this.link.port.postMessage({ type: 'saveDrop', id: 0, save } satisfies DocRequest);
  }
  async undo(o?: { forget?: boolean; version?: number }): Promise<api.ChangeEvent | null> {
    this.live();
    return (await this.link.client.undo(o))?.change ?? null;
  }
  async redo(): Promise<api.ChangeEvent | null> {
    this.live();
    return (await this.link.client.redo())?.change ?? null;
  }
  async save(): Promise<SaveData & { mark: string | null }> {
    this.live();
    const p = this.link.client.save();
    const id = this.link.lastSave;
    try {
      const data = await p;
      // Never the mark the page holds now: a Claude step may have landed after the bytes were made.
      return { ...data, mark: this.link.saves.get(id) ?? null };
    } finally {
      this.link.saves.delete(id);
    }
  }
  async setCursor(at: api.Vec3): Promise<boolean> {
    this.live();
    const n = ++this.cursorCalls;
    const put: api.Vec3 = [at[0], at[1], at[2]];
    this.cursor = put;
    each(this.cursorFns);
    try {
      const { moved } = await this.link.client.setCursor(put);
      this.acceptedCursor = put;
      return moved;
    } catch (err) {
      // A worker lost on the way refuses every call: the page keeps its cursor and gives it to the next worker.
      if (n === this.cursorCalls && !this.link.dead && !this.retired) {
        this.cursor = this.acceptedCursor;
        each(this.cursorFns);
      }
      throw err;
    }
  }
  onCursor(fn: () => void): () => void {
    return subscribe(this.cursorFns, fn);
  }
  async setShapeNotes(on: boolean): Promise<void> {
    this.live();
    await this.link.client.setShapeNotes(on);
  }
  tell(m: { type: 'view'; view: WindowView } | { type: 'busy'; on: boolean } | { type: 'editing'; part: number | null }): void {
    if (this.retired || this.link.dead) return;
    this.link.port.postMessage(m satisfies DocRequest);
  }
  pick(part: number, ask: PickAsk): Promise<PickAnswer> {
    if (this.retired || this.link.dead) return Promise.resolve({ ok: false, stale: true });
    return this.link.pick(this.mark, part, ask);
  }
  wire(part: number): Promise<WireAnswer> {
    if (this.retired || this.link.dead) return Promise.resolve({ ok: false, stale: true });
    return this.link.wire(this.mark, part);
  }
  doorDefaults(ids: readonly number[]): Promise<DoorDefaultsAnswer> {
    if (this.retired || this.link.dead) return Promise.resolve({ ok: false, stale: true });
    return this.link.doorDefaults(this.mark, ids);
  }
  preview(edits: readonly api.Edit[], want?: PreviewWant): Promise<PreviewAnswer> {
    if (this.retired || this.link.dead) return Promise.resolve({ ok: false, stale: true });
    return this.link.preview(this.mark, edits, want);
  }
  async interior<K extends InteriorKind>(ask: InteriorAsk<K>): Promise<InteriorAnswer<K>> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    const mark = this.mark;
    // The event of an ask's id carries that ask's answer.
    const found = await this.link.surfaceAsk<InteriorAnswer>((id) => ({ type: 'interior', id, mark, ask: structuredClone(ask) as InteriorAsk }));
    return (found as InteriorAnswer<K> | null) ?? { ok: false, stale: true };
  }
  fitWalked(parts: readonly number[], fit: api.FitAsk, coarse: (f: FitShown) => void): { end: Promise<FitAnswer>; stop(): void } {
    if (this.retired || this.link.dead) return { end: Promise.resolve({ ok: false, stale: true }), stop: () => undefined };
    return this.link.fitWalked(this.mark, parts, fit, coarse);
  }
  sweep(part: number, state: SweepStateName, coarse: (s: api.TurretSweep) => void): { end: Promise<SweepAnswer>; stop(): void } {
    if (this.retired || this.link.dead) return { end: Promise.resolve({ ok: false, stale: true }), stop: () => undefined };
    return this.link.sweep(this.mark, part, state, coarse);
  }
  holdImport(data: Uint8Array): number {
    if (this.retired || this.link.dead) return -1;
    return this.link.holdImport(data);
  }
  dropImport(token: number): void {
    if (this.retired || this.link.dead || token < 0) return;
    this.link.dropImport(token);
  }
  importReport(token: number, opts: api.ImportOptions): Promise<ImportAnswer> {
    if (this.retired || this.link.dead) return Promise.resolve({ ok: false, stale: true });
    return this.link.importReport(this.mark, token, opts);
  }
  history(): Promise<HistoryAnswer | null> {
    if (this.retired || this.link.dead) return Promise.resolve(null);
    return this.link.history();
  }
  libraryTexture(texId: number, maxSize: number): Promise<LibraryTextureAnswer> {
    if (this.retired || this.link.dead) return Promise.resolve({ ok: false, reason: 'stale' });
    return this.link.libraryTexture(texId, maxSize);
  }
  effectFrame(file: string): Promise<LibraryTextureAnswer> {
    if (this.retired || this.link.dead) return Promise.resolve({ ok: false, reason: 'stale' });
    return this.link.effectFrame(file);
  }
  ownTexture(part: number, iconParts: 'drydock' | 'game' | 'ship'): Promise<OwnTextureAnswer> {
    if (this.retired || this.link.dead) return Promise.resolve({ ok: false, reason: 'stale' });
    return this.link.ownTexture(this.mark, part, iconParts);
  }
  async paletteReport(): Promise<PaletteAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    const mark = this.mark;
    return (await this.link.surfaceAsk<PaletteAnswer>((id) => ({ type: 'paletteReport', id, mark }))) ?? { ok: false, stale: true };
  }
  async systems(quality: number, preview?: readonly api.Edit[]): Promise<SystemsAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    const mark = this.mark;
    return (await this.link.surfaceAsk<SystemsAnswer>((id) => ({ type: 'systems', id, mark, quality, ...(preview ? { preview: structuredClone([...preview]) as api.Edit[] } : {}) }))) ?? { ok: false, stale: true };
  }
  async systemsStarter(): Promise<StarterAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    const mark = this.mark;
    return (await this.link.surfaceAsk<StarterAnswer>((id) => ({ type: 'systemsStarter', id, mark }))) ?? { ok: false, stale: true };
  }
  async systemsCrew(quality: number): Promise<SystemsCrewAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    const mark = this.mark;
    return (await this.link.surfaceAsk<SystemsCrewAnswer>((id) => ({ type: 'systemsCrew', id, mark, quality }))) ?? { ok: false, stale: true };
  }
  async finalizePlan(onStep?: (s: api.FinalizeStep) => void): Promise<FinalizeAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    return this.link.finalizePlan(this.mark, onStep);
  }
  finalizeStop(): void {
    if (!this.retired && !this.link.dead) this.link.finalizeStop();
  }
  async uvIslands(faces: readonly api.UvSelection[], layer: api.UvLayer): Promise<UvIslandsAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    const mark = this.mark;
    return (await this.link.surfaceAsk<UvIslandsAnswer>((id) => ({ type: 'uvIslands', id, mark, faces: structuredClone([...faces]) as api.UvSelection[], layer }))) ?? { ok: false, stale: true };
  }
  async trimUse(texture: string): Promise<TrimUseAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    const mark = this.mark;
    const a = await this.link.surfaceAsk<TrimUseAnswer>((id) => ({ type: 'trimUse', id, mark, texture }));
    // Answered before a step that the page has by now, it is of an older design.
    return a && !this.retired && this.mark === mark ? a : { ok: false, stale: true };
  }
  async uvDisplay(items: readonly UvDisplayItem[]): Promise<UvDisplayAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    const mark = this.mark;
    return (await this.link.surfaceAsk<UvDisplayAnswer>((id) => ({ type: 'uvDisplay', id, mark, items: structuredClone([...items]) as UvDisplayItem[] }))) ?? { ok: false, stale: true };
  }
  async planAtlas(target: readonly api.UvSelection[] | { readonly textures: readonly string[] }, sources: Readonly<Record<string, Uint8Array>>, opts: AtlasPlanOptions): Promise<AtlasPlanAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    const mark = this.mark;
    const t = Array.isArray(target) ? (structuredClone([...target]) as api.UvSelection[]) : { textures: [...(target as { textures: readonly string[] }).textures] };
    return (await this.link.surfaceAsk<AtlasPlanAnswer>((id) => ({ type: 'planAtlas', id, mark, target: t, sources: { ...sources }, opts: { ...opts } }))) ?? { ok: false, stale: true };
  }
  async previewImage(src: Uint8Array | { w: number; h: number; rgba: Uint8Array }, opts: ImagePreviewOptions): Promise<ImagePreviewAnswer> {
    if (this.retired || this.link.dead) return { ok: false, refused: TEXT.document.closedHost };
    return (await this.link.surfaceAsk<ImagePreviewAnswer>((id) => ({ type: 'previewImage', id, src, opts: { ...opts } }))) ?? { ok: false, refused: TEXT.document.closedHost };
  }
  async planPack(sources: Readonly<Record<string, Uint8Array>>, opts: PackPlanOptions): Promise<PackPlanAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    const mark = this.mark;
    return (await this.link.surfaceAsk<PackPlanAnswer>((id) => ({ type: 'planPack', id, mark, sources: { ...sources }, opts: { ...opts } }))) ?? { ok: false, stale: true };
  }
  private async roomOffers(edits: readonly api.Edit[]): Promise<RoomAnswer> {
    const mark = this.mark;
    return (await this.link.surfaceAsk<RoomAnswer>((id) => ({ type: 'roomOffers', id, mark, edits: [...edits] }))) ?? { ok: false, stale: true };
  }
  async paintDue(textures: readonly string[]): Promise<PaintDueAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    const mark = this.mark;
    return (await this.link.surfaceAsk<PaintDueAnswer>((id) => ({ type: 'paintDue', id, mark, textures: [...textures] }))) ?? { ok: false, stale: true };
  }
  async laidLayers(texture: string, have: string | null, asIf: api.MaskAsIf | null = null): Promise<LaidLayersAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    const mark = this.mark;
    return (await this.link.surfaceAsk<LaidLayersAnswer>((id) => ({ type: 'laidLayers', id, mark, texture, have, asIf }))) ?? { ok: false, stale: true };
  }
  async previewLoad(): Promise<PreviewLoadAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    const mark = this.mark;
    return (await this.link.surfaceAsk<PreviewLoadAnswer>((id) => ({ type: 'previewLoad', id, mark }))) ?? { ok: false, stale: true };
  }
  async panelFiles(): Promise<PanelFilesAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    return (await this.link.surfaceAsk<PanelFilesAnswer>((id) => ({ type: 'panelFiles', id }))) ?? { ok: false, stale: true };
  }
  async figure(body: PreviewBody, outfit: PreviewOutfit): Promise<FigureAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    return (await this.link.surfaceAsk<FigureAnswer>((id) => ({ type: 'figure', id, body, outfit }))) ?? { ok: false, stale: true };
  }
  async figureArchetype(
    speciesKey: string | null,
    body: PreviewBody,
    outfitKind: PreviewOutfitKind,
    outfitTexFile?: string | null,
    maskFile?: string | null,
  ): Promise<FigureArchetypeAnswer> {
    if (this.retired || this.link.dead) return { ok: false, stale: true };
    return (
      (await this.link.surfaceAsk<FigureArchetypeAnswer>((id) => ({
        type: 'figureArchetype',
        id,
        speciesKey,
        body,
        outfitKind,
        ...(outfitTexFile ? { outfitTexFile } : {}),
        ...(maskFile ? { maskFile } : {}),
      }))) ?? { ok: false, stale: true }
    );
  }
  onChange(fn: ChangeFn): () => void {
    return subscribe(this.changeFns, fn);
  }
  onChecks(fn: () => void): () => void {
    return subscribe(this.checkFns, fn);
  }
  onTool(fn: ToolFn): () => void {
    return subscribe(this.toolFns, fn);
  }
  dispose(): void {
    this.retire();
  }
  retire(): void {
    this.retired = true;
    for (const s of this.stops.splice(0)) s();
  }
}

/** How often the page's core may fail within FAILURES_MS before it is left stopped: a design that fails it at every drawing would never let the page rest. */
const FAILURES = 3;
const FAILURES_MS = 60_000;

/** The window's document worker, as the page sees it: one per window. */
export class WindowDoc {
  private link: Link;
  private shown: Shown | null = null;
  private readonly lostFns = new Set<(reason: string) => void>();

  /** `port` is called again for a fresh port after the worker was lost. */
  constructor(private readonly port: () => api.PortLike) {
    this.link = this.connect();
    this.offCore = onLost((e) => this.viewLost(e.message));
  }
  private readonly offCore: () => void;

  /**
   * Opens a design in the worker and gives the host over it. Rejects with the worker's refusal; the host before it then
   * stays the live one. Once it succeeds, the host before it is retired: its calls throw TEXT.document.closedHost.
   */
  async open(bytes: Uint8Array, companionText: string | null, o: { companionUnreadable?: boolean; trustUnsaved?: boolean; held?: api.HeldPaint } = {}): Promise<{ host: DocumentHost; warnings: string[]; companionUnreadable: boolean; facesApart: readonly FacesApart[] }> {
    const link = this.link;
    // trustUnsaved: the text may carry unsaved images (a recovery copy main recorded, or the worker's own text: review I6).
    // held: the paint and images the page kept for a worker it lost.
    // companionUnreadable: the companion file couldn't be read, whatever the text holds. The answer says it of a text that can't be used too.
    const p = link.client.open(bytes, companionText, { ...(o.companionUnreadable ? { companionUnreadable: true } : {}), ...(o.trustUnsaved ? { trustUnsaved: true } : {}), ...(o.held ? { held: o.held } : {}) });
    const id = link.lastOpen;
    // The host is made of the design the worker sends after its reply (incoming).
    const shown = new Promise<Shown>((made, failed) => link.opens.set(id, { onDisk: o.held?.onDisk ?? [], made, failed }));
    shown.catch(() => undefined);
    try {
      const { warnings, companionUnreadable, facesApart } = await p;
      return { host: await shown, warnings, companionUnreadable, facesApart };
    } finally {
      link.opens.delete(id);
    }
  }

  onLost(fn: (reason: string) => void): () => void {
    return subscribe(this.lostFns, fn);
  }

  dispose(): void {
    this.offCore();
    this.shown?.retire();
    this.shown = null;
    this.link.stop();
  }

  private connect(): Link {
    return new Link(
      this.port(),
      (link, m) => this.incoming(link, m),
      (link, reason) => this.lost(link, reason),
    );
  }

  private lost(link: Link, reason: string): void {
    if (link !== this.link) return;
    link.stop();
    for (const o of link.opens.values()) o.failed(new Error(reason));
    this.link = this.connect();
    each(this.lostFns, reason);
  }

  /** Each event from the worker, before the client sees it. */
  private incoming(link: Link, m: unknown): void {
    if (link !== this.link || m === null || typeof m !== 'object') return;
    const e = m as DocEvent;
    switch (e.type) {
      case 'stepped':
        this.step(e);
        return;
      case 'whole':
        this.whole(link, e);
        return;
      case 'tool':
        if (this.shown) each(this.shown.toolFns, e.state, e.name);
        return;
      case 'picked':
        link.picked(e.id, e.answer);
        return;
      case 'previewed':
        link.previewed(e.id, e.answer);
        return;
      case 'wired':
        link.wired(e.id, e.answer);
        return;
      case 'doorDefaulted':
        link.doorDefaulted(e.id, e.answer);
        return;
      case 'importReported':
        link.importReported(e.id, e.answer);
        return;
      case 'historyList':
        link.historyListed(e.id, { steps: e.steps, at: e.at });
        return;
      case 'ownTextured':
        link.ownTextured(e.id, e.answer);
        return;
      case 'libraryTextured':
        link.libraryTextured(e.id, e.answer);
        return;
      case 'fitCoarse':
        link.fitCoarse(e.id, e.fit);
        return;
      case 'sweepCoarse':
        link.sweepCoarse(e.id, e.sweep);
        return;
      case 'sweepEnded':
        link.sweepEnded(e.id, e.answer);
        return;
      case 'fitEnded':
        link.fitEnded(e.id, e.answer);
        return;
      case 'interiorFound':
      case 'paletteReported':
      case 'systemsFound':
      case 'systemsStarterFound':
      case 'systemsCrewFound':
      case 'imagePreviewed':
      case 'packPlanned':
      case 'roomOffered':
      case 'previewLoaded':
      case 'panelFilesRead':
      case 'figureMade':
      case 'figureArchetypeMade':
      case 'uvIslandsFound':
      case 'trimUsed':
      case 'paintDueFound':
      case 'layersLaid':
      case 'uvDisplayed':
      case 'atlasPlanned':
        link.surfaceAnswered(e.id, e.answer);
        return;
      case 'finalizeProgress':
        link.finalizeStepped(e.id, e.step);
        return;
      case 'finalizePlanned':
        link.finalizePlanned(e.id, e.answer);
        return;
      case 'saveAnswer':
        // The step it made, if any, is in: what the state shown is now, the answer is about.
        if (e.ok) {
          if ('done' in e) this.shown?.follow(e.became);
          this.shown?.noteOnDisk(e.onDisk);
        }
        link.saveAnswered(e);
        return;
      case 'reply':
        this.reply(link, e);
        return;
      default:
        return;
    }
  }

  private reply(link: Link, e: Extract<DocEvent, { type: 'reply' }>): void {
    const opened = link.opens.get(e.id);
    if (opened) {
      // The worker has the new document from here on: its design is the next message.
      if (e.ok) link.opened = opened;
      return;
    }
    if (link.saves.has(e.id)) link.saves.set(e.id, e.ok ? (e.mark ?? null) : null);
    if (!e.ok) return;
    this.shown?.follow(e.became);
    if (e.onDisk) this.shown?.noteOnDisk(e.onDisk);
  }

  /** The whole state: an open's design, or the page's copy again. */
  private whole(link: Link, e: WholeEvent): void {
    const { opened } = link;
    link.opened = null;
    const s = this.shown;
    // Asked for, and another that came by itself was sooner.
    if (!opened && (!s || (!s.waiting && e.seq === s.lastSeq))) return;
    let state: State;
    try {
      state = op('mirror.load', { file: e.file, sections: e.sections, pixels: e.pixels, images: e.images });
    } catch (err) {
      if (opened) return opened.failed(err);
      console.warn(`the page's copy of the design couldn't be read again: ${err instanceof Error ? err.message : String(err)}`);
      if (s?.waiting) s.waiting.asked = false; // asked for again at the next step
      return;
    }
    if (opened) {
      const host = new Shown(link, state, e.seq, e.mark, opened.onDisk, e.cursor);
      if (s) pastStates.shown(host, s);
      s?.retire();
      this.shown = host;
      this.away = false;
      opened.made(host);
      return;
    }
    const w = s!.waiting ?? { record: null, by: 'user' as const };
    s!.waiting = null;
    link.client.noteVersion(e.version);
    const back = this.away;
    this.away = false;
    this.show(s!, state, e.seq, e.mark, w);
    // Not when drawing it made the core fail once more.
    if (back && !this.away) each(this.viewLostFns, false);
  }

  /** Shows `state` and tells the listeners what `w` says of the change. */
  private show(s: Shown, state: State, seq: number, mark: string, w: { record: ChangeRecord | null; by: 'user' | 'claude'; said?: string; weld?: PackedTopology }): void {
    s.take(state, w.record);
    s.mark = mark;
    s.lastSeq = seq;
    s.weld = w.weld ?? null;
    s.inPlace = w.record?.how === 'settled' || w.record?.how === 'inPlace';
    each(s.changeFns, w.record ? eventOf(w.record) : { kind: 'design' }, w.by, w.said, w.record);
  }

  /** One change to the document: patch the page's copy, or, when it doesn't follow, read the design again. */
  private step(e: StepEvent): void {
    const s = this.shown;
    if (!s) return;
    s.follow(e.became);
    // The labels and the mark follow each step, also while the whole design is on its way (it has those steps in it).
    s.undoLabel = e.undoLabel;
    s.redoLabel = e.redoLabel;
    s.lastStepVersion = e.stepVersion;
    s.weld = null;
    // The client counts every step's version, taken or not, so the list's "updating" ends on the step's check.
    s.link.client.noteVersion(e.version);
    const { by } = e;
    const told = { record: e.record, by, ...(e.said !== undefined ? { said: e.said } : {}), ...(e.weld ? { weld: e.weld } : {}) } as const;
    if (s.waiting) {
      s.mark = e.mark;
      const asked = s.waiting.asked;
      s.waiting = { record: null, by, asked: true };
      if (!asked) s.link.askWhole();
      return;
    }
    let why: string;
    if (e.seq !== s.lastSeq + 1) why = `step ${e.seq} came after step ${s.lastSeq}`;
    else if (!e.data) {
      s.mark = e.mark;
      s.waiting = { ...told, asked: true };
      return;
    } else {
      try {
        const state = op('mirror.patch', { on: { design: s.design, companion: s.companion }, sent: e.data });
        return this.show(s, state, e.seq, e.mark, told);
      } catch (err) {
        why = `step ${e.seq} didn't fit the page's copy: ${err instanceof Error ? err.message : String(err)}`;
      }
    }
    console.warn(`the page's copy of the design went out of step (${why}), so it is read again`);
    s.mark = e.mark;
    s.waiting = { record: null, by, asked: true };
    s.link.askWhole();
  }

  private readonly viewLostFns = new Set<(stays: boolean) => void>();
  /** The page's core failed, and the design hasn't come back from the worker yet. */
  private away = false;
  /** When the page's core failed, the last times. */
  private failures: number[] = [];

  /**
   * Calls `fn` when the page's own core failed. The worker has the design and its history, so nothing of them is lost: a new
   * core reads the design from it, and `fn` is called once that is shown and the listeners of the change have heard. `stays`:
   * it failed too often (FAILURES within FAILURES_MS), or a new one couldn't be started, and it is left stopped. The core's own words go to the log.
   */
  onViewLost(fn: (stays: boolean) => void): () => void {
    return subscribe(this.viewLostFns, fn);
  }

  private viewLost(reason: string): void {
    console.error(`the page's core failed: ${reason}`);
    this.away = true;
    const now = performance.now();
    this.failures = [...this.failures.filter((t) => now - t < FAILURES_MS), now];
    const stays = this.failures.length >= FAILURES;
    const s = this.shown;
    pastStates.clear();
    // Every state the page asks the worker about from here on is one it reads anew.
    if (s) s.waiting = { record: null, by: 'user', asked: true };
    const again = async (): Promise<void> => {
      if (!stays) {
        restart();
        await ready();
        void givePageFonts(); // the new core has none: those read before go in at once
        if (!s || s !== this.shown || s.link.dead) this.away = false; // nothing to read again, or an open brings its own
        else return s.link.askWhole();
      }
      each(this.viewLostFns, stays);
    };
    // Not in the middle of the call that failed.
    setTimeout(() => void again().catch((err: unknown) => {
      console.error("the page's core could not be started again", err);
      each(this.viewLostFns, true);
    }));
  }
}

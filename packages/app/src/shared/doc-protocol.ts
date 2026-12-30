// SPDX-License-Identifier: MIT
// The messages to and from the document worker (src/worker/doc-worker.ts), which holds the open design, its undo
// history and the Claude tools' session. The page sends the host requests, its view and whether a drag is running;
// main sends the tool calls, the file access, the design's path and snapshot requests. Main and the page both import
// this file, so it holds types and constants only: nothing here pulls in the worker's code.
import type { DesignShape } from './report';
import type * as api from '@drydock-soh/core/api';
import type { ChangeRecord, CompanionTexts, FacesSection, FigureArchetypeOut, FigureSkin, Mark, PreviewBody, PreviewOutfit, PreviewOutfitKind, SaveDone, Section, SheetNotes, ShipPage } from '@drydock-soh/core-rs';
import type { ToolResult, WindowView } from '@drydock-soh/tools';
import type { FitAnswer, FitShown, InteriorAnswer, InteriorAsk, PreviewFigures, PreviewWant } from './interior-protocol';
import type { LibraryTextureAnswer, OwnTextureAnswer } from './library-texture';
import type { PackedTopology } from './packed-topology';
import type { UvDisplayItem, UvDisplayUnit } from './uv-display';
import type { WireAnswer } from './wire-edges';

export type DocRequest =
  | api.HostRequest // from the page
  | RustRequest // from the page, and main: the last part of this file
  | { type: 'view'; view: WindowView } // from the page
  | { type: 'busy'; on: boolean } // from the page: a transform or handle drag is running
  | { type: 'editing'; part: number | null } // from the page: the part edit mode is open on, or null
  | { type: 'unsaved' } // from the page: no state of the design counts as the one on disk (a recovery copy was restored, a layer's file is gone), for what Claude is told
  | { type: 'pick'; id: number; mark: string; part: number; ask: PickAsk } // from the page: a loop or Select Similar on the edited part
  | { type: 'preview'; id: number; mark: string; edits: api.Edit[]; want?: PreviewWant } // from the page: a hull tool's result before it is applied; Interior's drags ask for figures beside it (`want`)
  | { type: 'interior'; id: number; mark: string; ask: InteriorAsk } // from the page: a question of the Interior tab (shared/interior-protocol.ts), answered as interiorFound
  | { type: 'fitWalked'; id: number; mark: string; parts: number[]; fit: api.FitAsk } // from the page: a walked space fitted to these parts in a thread of its own, its coarse form told as fitCoarse, its end as fitEnded; one at a time, a newer one ends it
  | { type: 'fitStop'; id: number } // from the page: ends that fit; it answers stale
  | { type: 'sweep'; id: number; mark: string; part: number; state: SweepStateName } // from the page: a turret's map of blocked shots in a thread of its own, the coarse map told as sweepCoarse, its end as sweepEnded; one at a time, a newer one or an edit ends it
  | { type: 'sweepStop'; id: number } // from the page: ends that sweep; it answers stale
  | { type: 'wire'; id: number; mark: string; part: number } // from the page: a part's wireframe edges (shared/wire-edges.ts)
  | { type: 'doorDefaults'; id: number; mark: string; ids: number[] } // from the page: Make Door's starting rows (api.doorDefaults)
  | { type: 'holdImport'; id: number; data: Uint8Array } // from the page: File › Import's file, kept under token `id` (ImportAnswer)
  | { type: 'dropImport'; id: number } // from the page: the import panel closed, so the held file goes
  | { type: 'importReport'; id: number; mark: string; held: number; opts: api.ImportOptions } // from the page: previewImport on the held file
  | { type: 'history'; id: number } // from the page: Edit › Undo History's list (HistoryList)
  | { type: 'libraryTexture'; id: number; texId: number; maxSize: number } // from the page: a library texture's pixels for the view (LibraryTextureAnswer), not tied to the design
  | { type: 'effectFrame'; id: number; file: string } // from the page: a surface effect frame's pixels for the view (api.effectFrameImage), answered as libraryTextured; not tied to the design
  | { type: 'ownTexture'; id: number; mark: string; part: number; iconParts: 'drydock' | 'game' | 'ship' } // from the page: a part's own picture for the view (OwnTextureAnswer); a stale mark answers stale
  | { type: 'paletteReport'; id: number; mark: string } // from the page: the Surface tab's palette (PaletteAnswer)
  | { type: 'systems'; id: number; mark: string; quality: number; preview?: api.Edit[] } // from the page: the Systems tab's volumes, report and modules at a quality (SystemsAnswer); `preview`'s edits are applied first when given, with no step made
  | { type: 'systemsStarter'; id: number; mark: string } // from the page: first volumes for a ship with none given out (StarterAnswer); makes no step
  | { type: 'systemsCrew'; id: number; mark: string; quality: number } // from the page: the Crew section of the design the page shows, once its checks are done (SystemsCrewAnswer); stale when the design moved on meanwhile
  | { type: 'previewImage'; id: number; src: Uint8Array | { w: number; h: number; rgba: Uint8Array }; opts: ImagePreviewOptions } // from the page: an import's before and after (ImagePreviewAnswer), not tied to the design
  | { type: 'planPack'; id: number; mark: string; sources: Record<string, Uint8Array>; opts: PackPlanOptions } // from the page: what Pack would do (PackPlanAnswer), changing nothing
  | { type: 'roomOffers'; id: number; mark: string; edits: api.Edit[] } // from the page: what can make room on the palette for edits refused for want of slots (RoomAnswer), changing nothing
  | { type: 'paintDue'; id: number; mark: string; textures: string[] } // from the page: which of these layered textures' sheets are behind their layers (PaintDueAnswer)
  | { type: 'laidLayers'; id: number; mark: string; texture: string; have: string | null; asIf: api.MaskAsIf | null } // from the page: the masks and gradients a texture's layers show by where its faces lie, or would with a mask that is being chosen (LaidLayersAnswer)
  | { type: 'uvIslands'; id: number; mark: string; faces: api.UvSelection[]; layer: api.UvLayer } // from the page: the UV editor's islands and figures (UvIslandsAnswer)
  | { type: 'trimUse'; id: number; mark: string; texture: string } // from the page: what each strip and piece of a texture is used for on the ship (TrimUseAnswer)
  | { type: 'uvDisplay'; id: number; mark: string; items: UvDisplayItem[] } // from the page: the view's UV displays' corners, figures and seams for picked faces (UvDisplayAnswer), worked out a slice at a time
  | { type: 'planAtlas'; id: number; mark: string; target: api.UvSelection[] | { textures: string[] }; sources: Record<string, Uint8Array>; opts: AtlasPlanOptions } // from the page: what Atlas into One Sheet would do (AtlasPlanAnswer), changing nothing
  | { type: 'finalizePlan'; id: number; mark: string } // from the page: the finalize pass on a copy of the design as the page shows it (FinalizeAnswer), its steps told as finalizeProgress
  | { type: 'finalizeStop'; id: number } // from the page: stops the finalize pass `id` between two steps; it answers refused (TEXT.finalize.stopped)
  | { type: 'panelFiles'; id: number } // from the page: the pictures and fonts Preview's station panels are painted with, whose worker reads no files (PanelFilesAnswer)
  | { type: 'previewLoad'; id: number; mark: string } // from the page: the file of the design as the page shows it, for Preview to run a copy of (PreviewLoadAnswer)
  | { type: 'figure'; id: number; body: PreviewBody; outfit: PreviewOutfit } // from the page: a person of Preview to draw, with the pictures (FigureAnswer), not tied to the design
  | { type: 'figureArchetype'; id: number; speciesKey: string | null; body: PreviewBody; outfitKind: PreviewOutfitKind; outfitTexFile?: string | null; maskFile?: string | null } // from the page: API 1.3 multi-archetype figure + pictures
  | { type: 'thumbnail'; id: number; camera?: WindowView['camera'] } // main only: the library thumbnail from the tab's view (ThumbnailEvent)
  | { type: 'tool'; id: number; name: string; args: Record<string, unknown> } // main only
  | { type: 'files'; root: string | null; allow: string[]; hint: string } // main only: root null is a window with no project folder
  | { type: 'meta'; path: string | null } // main only
  | { type: 'snapshot'; id: number } // main only
  | { type: 'shape'; id: number } // main only: the design as numbers, for Help › Copy Diagnostics (ShapeEvent)
  | { type: 'layerStates'; id: number } // main only: how the disk has each paint layer (LayerStates)
  | { type: 'checksUnavailable' }; // main only: the check worker passed its restart limit, so no checker is coming

/**
 * api.doorDefaults for the parts the page named, worked out in the worker so a large design doesn't hold the page
 * (Door › Make Door from Selection's rows): stale when the design there is no longer the one the page asked about,
 * refused with core's words.
 */
export type DoorDefaultsAnswer = { ok: true; defaults: api.DoorDefaults } | { ok: false; stale: true } | { ok: false; refused: string };

/** The requests the page may send; main passes on no other type from the page. */
export const PAGE_REQUESTS = Object.freeze(['open', 'whole', 'edit', 'companionEdit', 'renameReferences', 'renameLibraryPaths', 'loadLayers', 'takeOutside', 'commitSheets', 'undo', 'redo', 'save', 'saveBegin', 'saveDone', 'saveDrop', 'setShapeNotes', 'setCursor', 'amend', 'view', 'busy', 'editing', 'unsaved', 'pick', 'preview', 'wire', 'doorDefaults', 'holdImport', 'dropImport', 'importReport', 'history', 'libraryTexture', 'effectFrame', 'ownTexture', 'paletteReport', 'systems', 'systemsStarter', 'systemsCrew', 'previewImage', 'planPack', 'roomOffers', 'paintDue', 'laidLayers', 'uvIslands', 'trimUse', 'uvDisplay', 'planAtlas', 'finalizePlan', 'finalizeStop', 'interior', 'fitWalked', 'fitStop', 'sweep', 'sweepStop', 'previewLoad', 'panelFiles', 'figure', 'figureArchetype'] as const);

/**
 * What edit mode asks the document worker to work out on the part it is open on: an edge loop or a face loop through
 * an edge, or the faces like `seeds` (api.edgeLoop, api.faceLoop, api.similarFaces). The worker already holds core's
 * welded view of the part after each step, so its answer comes without the page welding the part again.
 */
export type PickAsk =
  | { kind: 'edgeLoop' | 'faceLoop'; edge: api.EdgeRef }
  | { kind: 'similar'; seeds: number[]; by: api.SimilarBy };

/**
 * The worker's answer to a 'pick': the loop's edges as positions ('edgeLoop'), or face indices ('faceLoop', 'similar');
 * core's refusal (an edge with no loop through it); or 'stale' when the worker's design is no longer the one the page
 * asked about (its mark differs: a step is on its way), so the page works it out itself.
 */
export type PickAnswer =
  | { ok: true; edges: readonly { readonly a: api.Vec3; readonly b: api.Vec3 }[] }
  | { ok: true; faces: readonly number[] }
  | { ok: false; refused: string }
  | { ok: false; stale: true };

/**
 * The worker's answer to a 'preview': the edits run on the design as the page shows it, with no step and no undo entry.
 * `parts` are the changed and added parts as the view would draw them after, each a flat triangle list (three corners a
 * triangle, in drawn order, three numbers a corner) holding a buffer of its own; a part left showing nothing has empty
 * lists. `removed` are the parts the edits deleted, `notes` core's, and `triangles` the design's count after
 * as the game has it, by the function the check report's count (the status bar's figure) uses: every state of a door,
 * gear or lift part, a bent quad as four. It can differ from the triangles `parts` draw. A refusal carries core's words, its suggestion when it names a value that builds, and `index`, the
 * refused edit's place in the list. Stale when the design is no longer the one the page asked about, or a newer preview
 * came before this one ran.
 */
export type PreviewAnswer =
  | { ok: true; parts: { id: number; positions: Float32Array; normals: Float32Array }[]; removed: number[]; added: number[]; notes: string[]; triangles: number; /** What `want` asked for. */ figures?: PreviewFigures }
  | { ok: false; refused: string; suggest?: api.Suggestion; index?: number }
  | { ok: false; stale: true };

/**
 * The worker's answer to an 'importReport': api.previewImport's report for the file held under the token, run on the
 * design as the page shows it; core's refusal (or TEXT.importer.lost when no file is held under the token: the worker
 * restarted, the panel closed, or another design was opened); stale when the design is no longer the one the page asked
 * about. A file is held from its holdImport to its dropImport, and dropped with the design; while held, a preview's or an
 * edit's importMesh whose data is `{ held: token }` gets the file's bytes in the worker, so they cross from the page once.
 */
export type ImportAnswer = { ok: true; report: api.ImportReport } | { ok: false; refused: string } | { ok: false; stale: true };

/**
 * The worker's answer to a 'paletteReport': api.paletteReport on the design as the page shows it (it runs the game's
 * zstd for the compressed figure, so it is worked out here, never on the page); core's refusal; stale when the design
 * here is no longer the one the page asked about.
 */
export type PaletteAnswer = { ok: true; report: api.PaletteReport } | { ok: false; refused: string } | { ok: false; stale: true };

/** The design-level modules the Systems tab's pickers show, by slot (api.DESIGN_MODULE_SLOTS): each one's commodity id. */
export type SystemsModules = Record<'cnc' | 'hull' | 'lifeSupport' | 'maneuverDrive' | 'powerPlant' | 'capacitor', number>;

/**
 * What the Systems tab shows (Systems S1 Task 5), worked out in the worker for the design as the page shows it, or as
 * a `preview`'s edits would leave it. `hull` is the measured hull volume with the figures that decide it, `stored` the
 * figure the file holds; `zeroParts` the Hull parts that add no grid point; `allocations` the volumes as they stand and
 * `total` what they add up to; `fit` the volumes after the game's rule with no slider held (null when they already
 * equal the hull volume, or no volume is measured); `report` the game's report at `quality`; `gap` the checks that
 * block Finalize at the design's Min Quality and pass at `quality`; `minQuality` the design's own; `modules` the six
 * design-level modules. `stations` says whether the design has a sensor station and a shield station: Drydock shows
 * those two sliders then, with a module or with none yet (the game's dialog only with one), and when a volume is left in
 * them. `crew` is who
 * crews the ship (Systems S2 Task 3). It needs the design's
 * checks, which take seconds on a large ship, so the answer leaves it null and the page asks for it apart (a
 * 'systemsCrew' request, SystemsCrewAnswer); a preview's view never has it.
 */
export interface SystemsView {
  /** The Ship section: what the game's Design Properties dialog holds besides modules and volumes, the hits at `quality`. */
  ship: ShipPage | null;
  hull: api.HullVolumeParts;
  stored: number;
  zeroParts: number[];
  allocations: readonly api.Allocation[];
  total: number;
  fit: api.Rebalanced | null;
  report: ReturnType<typeof api.reportLines>;
  gap: api.Problem[];
  minQuality: number;
  modules: SystemsModules;
  stations: { sensors: boolean; shields: boolean };
  /** Who crews the ship (api.crewRoles) at `quality`: the Crew section. Null until the checks it reads are done (see above). */
  crew: api.CrewRoles | null;
  /**
   * Only on an answer to a preview: the checks the preview's edits would start and clear, by title, against the design as
   * the page shows it.
   */
  problems?: { starts: string[]; clears: string[] };
}

/**
 * The worker's answer to a 'systemsCrew': who crews the design as the page shows it, from the checks of that design;
 * core's refusal or the checks' failure in words; stale when the design here is no longer the one the page asked about
 * (it moved on while the checks ran, so the answer is never for another design).
 */
export type SystemsCrewAnswer = { ok: true; crew: api.CrewRoles } | { ok: false; refused: string } | { ok: false; stale: true };

/**
 * The worker's answer to a 'systemsStarter' (worker/starter-volumes.ts): every volume, adding up to the hull's, with the systems
 * the hull has no room for and whether the ship is still slow; why there are none, in words; stale when the design moved on.
 */
export type StarterAnswer = { ok: true; volumes: { key: api.VolumeKey; m3: number }[]; short: string[]; slow: boolean } | { ok: false; refused: string } | { ok: false; stale: true };

/** The ship a turret's map is worked out on: flight (gear up, doors shut), landed, or as the file stores it. */
export type SweepStateName = 'flight' | 'landed' | 'stored';
/** How a 'sweep' ended: the fine map; core's refusal in its words; stale when it was stopped or the design moved on. */
export type SweepAnswer = { ok: true; sweep: api.TurretSweep } | { ok: false; refused: string } | { ok: false; stale: true };

/** The worker's answer to a 'systems': the view; core's refusal in its words; stale when the design here is no longer the one the page asked about. */
export type SystemsAnswer = { ok: true; view: SystemsView } | { ok: false; refused: string } | { ok: false; stale: true };

/**
 * The worker's answer to a 'finalizePlan' (Systems S1 Task 7): the pass's result without its design, and the final
 * copy's bytes (api.saveDesign of it) with `source`, the SHA-256 of the design file the pass started from, as the last
 * open or save had it: main writes the copy only while the file on disk has that hash. A design shown that isn't the
 * one on disk (unsaved changes, no file) is refused with TEXT.finalize.unsaved. Refused at the start with the design's
 * refusals (`refusals`); core's or the worker's refusal in words (`refused`, a stop too); stale when the design moved
 * on before the pass ended (an edit, an undo, another design opened).
 */
export type FinalizeAnswer =
  | { ok: true; plan: Omit<api.FinalizeResult, 'design'>; bytes: Uint8Array; source: string }
  | { ok: false; refusals: api.Problem[] }
  | { ok: false; refused: string }
  | { ok: false; stale: true };

/**
 * The library thumbnail the worker answers main's 'thumbnail' with: the PNG, the step count it was drawn at, the camera
 * used, and the SHA-256 of the saved file the drawn design is (null when it is not the saved design); or why there is none.
 */
export type ThumbnailEvent =
  | { type: 'thumbnail'; id: number; ok: true; png: Uint8Array; seq: number; camera: WindowView['camera']; source: string | null }
  | { type: 'thumbnail'; id: number; ok: false; error: string };

/**
 * The worker's answer to a 'uvIslands' (Surface B Task 4, pre-flight ruling R22): api.uvIslands on the design as the
 * page shows it, with the figures the UV editor's line reads that islands don't carry: `waste`, the share of the first
 * picked face's picture (or its piece of a sheet) no island covers, null on a repeating texture, a library texture or
 * the Effects layer; `bytes`, that texture's decoded bytes as the palette report counts them (its slot's when no texture
 * row holds it). Core's refusal; stale when the design moved on.
 */
export type UvIslandsAnswer = { ok: true; islands: api.Island[]; waste: number | null; bytes: number } | { ok: false; refused: string } | { ok: false; stale: true };

/** The worker's answer to a 'trimUse': api.trimUse on the design as the page shows it, its five arrays' buffers transferred, not copied; core's refusal; stale when the design moved on. */
export type TrimUseAnswer = { ok: true; use: api.TrimUse } | { ok: false; refused: string } | { ok: false; stale: true };

/**
 * The worker's answer to a 'uvDisplay' (Surface UI follow-up, Task 6): for each item asked, the meshes it names with the
 * parts of the answer asked for (UvDisplayUnit), as typed arrays whose buffers are transferred, not copied. Core's refusal
 * in its words; stale when the design moved on before the work ended, or a newer ask took its place. `sig` is what the
 * figures were worked out against besides the part (figsSig), present when any were asked for.
 */
export type UvDisplayAnswer = { ok: true; items: UvDisplayUnit[][]; sig?: string } | { ok: false; refused: string } | { ok: false; stale: true };

/**
 * The worker's answer to a 'previewLoad': the design's file, not packed, which is quicker at both ends, and what Drydock keeps beside it, as text; core's refusal; stale when
 * the design here is no longer the one the page shows, whose picture Preview runs in.
 */
export type PreviewLoadAnswer = { ok: true; bytes: Uint8Array; companion: string } | { ok: false; refused: string } | { ok: false; stale: true };

/** The worker's answer to a 'panelFiles': the bundled pictures by their names, and the panels' two fonts; refused when a font can't be read; stale when the worker was lost first. */
export type PanelFilesAnswer =
  | { ok: true; pictures: readonly { readonly name: string; readonly bytes: Uint8Array }[]; fonts: { readonly panel: Uint8Array; readonly panelBold: Uint8Array } }
  | { ok: false; refused: string }
  | { ok: false; stale: true };

/**
 * The worker's answer to a 'figure': a person's skin (op 'figure.make'), and by its file each picture the skin names, but for one that
 * can't be read. Core's refusal in its words; stale when the worker was lost first.
 */
export type FigureAnswer = { ok: true; skins: readonly FigureSkin[]; pictures: Readonly<Record<string, api.GamePicture>> } | { ok: false; refused: string } | { ok: false; stale: true };

/**
 * The worker's answer to a 'figureArchetype': API 1.3 multi-archetype build (`op 'figure.archetype'`)
 * plus every picture named by the skins and optional accent mask.
 */
export type FigureArchetypeAnswer =
  | { ok: true; archetype: FigureArchetypeOut; pictures: Readonly<Record<string, api.GamePicture>> }
  | { ok: false; refused: string }
  | { ok: false; stale: true };

/** planAtlas's options as the page sends them (its sources go beside them): the density and the sheet's depth. */
export interface AtlasPlanOptions {
  density?: number | 'auto';
  depth?: 'auto' | 1 | 8 | 32;
}

/** The largest side of the atlas preview's thumbnail of the sheet, in px. */
export const ATLAS_THUMB_PX = 256;

/**
 * What Atlas into One Sheet would do, as the page shows it (Surface B Task 5): api.planAtlas without its full sheet,
 * with a thumbnail of the sheet instead (at most ATLAS_THUMB_PX a side, full color), so a 2048 px sheet doesn't cross
 * to the page for a preview.
 */
export type AtlasPlanView = Omit<api.AtlasPlan, 'png'> & { thumb: Uint8Array };

/** The worker's answer to a 'planAtlas': the plan (AtlasPlanView); core's refusal; stale when the design moved on. */
export type AtlasPlanAnswer = { ok: true; plan: AtlasPlanView } | { ok: false; refused: string } | { ok: false; stale: true };

/** previewImage's options as the page sends them: the depth, dither and the largest side. */
export interface ImagePreviewOptions {
  depth?: 'auto' | 1 | 8 | 32;
  dither?: boolean;
  maxPx?: number;
}

/** The worker's answer to a 'previewImage': api.previewImage's figures and stored PNG (its pixels stay in the worker), or core's refusal. */
export type ImagePreviewAnswer = { ok: true; preview: api.ImagePreview } | { ok: false; refused: string };

/** planPack's options as the page sends them (its sources go beside them). */
export interface PackPlanOptions {
  maxSheetPx?: number;
  budget?: { memoryShare?: number; compressedShare?: number };
}

/** What Pack would do, as the page shows it: api.PackPlan without its edits (Pack itself sends packPalette), its sheets as PNGs. */
export type PackPlanView = Omit<api.PackPlan, 'edits'>;

/** The worker's answer to a 'roomOffers': core's offers, null when the edits need no room now; core's refusal; stale when the design moved on. */
export type RoomAnswer = { ok: true; offers: api.RoomOffers | null } | { ok: false; refused: string } | { ok: false; stale: true };

/** The worker's answer to a 'planPack': the plan (PackPlanView); core's refusal; stale when the design moved on. */
export type PackPlanAnswer = { ok: true; plan: PackPlanView } | { ok: false; refused: string } | { ok: false; stale: true };

/**
 * The worker's answer to a 'paintDue' (Surface C Task 18B): the textures among those asked about whose sheet is out of
 * date with its layers (api.commitDue; one whose layers can't be read isn't). The page asks about the stacks drawn by
 * where the faces lie, as laying them out holds it too long. Core's refusal; stale when the design moved on.
 */
export type PaintDueAnswer = { ok: true; due: string[] } | { ok: false; refused: string } | { ok: false; stale: true };

/**
 * The worker's answer to a 'laidLayers': api.laidLayers on the design as the page shows it, for the page's drawer. Its
 * `layers` are null when the key is the one the page has; their buffers are transferred, not copied. Null for a texture
 * whose layers have none, or can't be read. Core's refusal; stale when the design moved on.
 */
export type LaidLayersAnswer = { ok: true; laid: { key: string; layers: Record<string, api.LaidLayer> | null } | null } | { ok: false; refused: string } | { ok: false; stale: true };

/** One step of the undo history as Edit › Undo History lists it: its undo label and who made it. */
export interface HistoryStep {
  label: string;
  by: 'user' | 'claude';
}

/**
 * The worker's answer to a 'history': every step it keeps, oldest first (the one undo would take back last first), and
 * `at`, how many of them are in the design now: 0 is the design as opened (or as far back as undo reaches), steps.length
 * means nothing to redo. The steps after `at` are the ones redo brings back.
 */
export interface HistoryAnswer {
  steps: HistoryStep[];
  at: number;
}

/**
 * What the document worker posts. The host's events; a 'stepped' for each change to the design, by hand or by Claude
 * (StepEvent), and the whole state at an open (WholeEvent). An ok reply to an open or a save carries `mark`, the state it is of. Then where a tool call is; a tool call's result; and a snapshot's bytes.
 */
export type DocEvent =
  | RustEvent // the last part of this file
  | Exclude<api.HostEvent, { type: 'reply'; ok: true }>
  | (Extract<api.HostEvent, { type: 'reply'; ok: true }> & { mark?: string; became?: Became; /** After a change in place: the layer files that hold the pixels the state shown now has. */ onDisk?: string[] })
  | { type: 'tool'; state: 'waiting' | 'running' | 'done'; name: string }
  | { type: 'picked'; id: number; answer: PickAnswer }
  | { type: 'previewed'; id: number; answer: PreviewAnswer }
  | { type: 'wired'; id: number; answer: WireAnswer }
  | { type: 'doorDefaulted'; id: number; answer: DoorDefaultsAnswer }
  | { type: 'importReported'; id: number; answer: ImportAnswer }
  | ({ type: 'historyList'; id: number } & HistoryAnswer)
  | { type: 'libraryTextured'; id: number; answer: LibraryTextureAnswer } // the pixels' buffer is transferred, not copied
  | { type: 'ownTextured'; id: number; answer: OwnTextureAnswer } // the pixels' buffer is transferred, not copied
  | { type: 'paletteReported'; id: number; answer: PaletteAnswer }
  | { type: 'systemsFound'; id: number; answer: SystemsAnswer }
  | { type: 'systemsStarterFound'; id: number; answer: StarterAnswer }
  | { type: 'systemsCrewFound'; id: number; answer: SystemsCrewAnswer }
  | { type: 'imagePreviewed'; id: number; answer: ImagePreviewAnswer }
  | { type: 'packPlanned'; id: number; answer: PackPlanAnswer }
  | { type: 'roomOffered'; id: number; answer: RoomAnswer }
  | { type: 'uvIslandsFound'; id: number; answer: UvIslandsAnswer }
  | { type: 'trimUsed'; id: number; answer: TrimUseAnswer } // the arrays' buffers are transferred, not copied
  | { type: 'paintDueFound'; id: number; answer: PaintDueAnswer }
  | { type: 'layersLaid'; id: number; answer: LaidLayersAnswer } // the arrays' buffers are transferred, not copied
  | { type: 'uvDisplayed'; id: number; answer: UvDisplayAnswer } // the arrays' buffers are transferred, not copied
  | { type: 'atlasPlanned'; id: number; answer: AtlasPlanAnswer }
  | { type: 'interiorFound'; id: number; answer: InteriorAnswer }
  | { type: 'fitCoarse'; id: number; fit: FitShown }
  | { type: 'fitEnded'; id: number; answer: FitAnswer }
  | { type: 'sweepCoarse'; id: number; sweep: api.TurretSweep }
  | { type: 'sweepEnded'; id: number; answer: SweepAnswer }
  | { type: 'finalizeProgress'; id: number; step: api.FinalizeStep }
  | { type: 'finalizePlanned'; id: number; answer: FinalizeAnswer }
  | { type: 'previewLoaded'; id: number; answer: PreviewLoadAnswer }
  | { type: 'panelFilesRead'; id: number; answer: PanelFilesAnswer }
  | { type: 'figureMade'; id: number; answer: FigureAnswer }
  | { type: 'figureArchetypeMade'; id: number; answer: FigureArchetypeAnswer }
  | ThumbnailEvent
  | { type: 'shape'; id: number; shape: DesignShape | null }
  | { type: 'toolResult'; id: number; ok: true; result: ToolResult }
  | { type: 'toolResult'; id: number; ok: false; error: string }
  | { type: 'snapshot'; id: number; bytes: Uint8Array | null; seq: number; /** The companion's text for the recovery copy, the texture list's unsaved images and the paint layers the disk lacks in it (Surface B, R32); null when none is kept. */ companionText?: string | null; /** What the text leaves out (parts kept as read, paint past what a copy holds); main tells the user once per design. */ companionLeftOut?: api.RecoveryLeftOut[]; /** Why no copy could be made of the design (bytes is null then): main says that none was kept. */ failed?: string }
  | { type: 'layerStates'; id: number; layers: LayerStates };

/**
 * Each paint layer's file as the design and the disk have it: the hash of the file as last read or written (null for one
 * never saved), whether its pixels are loaded, and whether they have changed since. Main asks for it (DocWorkers.layerStates).
 */
export type LayerStates = { file: string; sha256: string | null; loaded: boolean; changed: boolean }[];

/**
 * The marks of the undo history's states that a part of a save or an open changed in place (names, hashes and pixels of
 * files on disk): each one's mark before, and its mark now. With it the page knows which state the disk holds without
 * comparing it with the state shown, which an edit of a moment ago may have moved on from.
 */
export type Became = Readonly<Record<string, string>>;

/** The events main keeps; everything else goes on to the page. */
export const MAIN_EVENTS = Object.freeze(['toolResult', 'snapshot', 'layerStates', 'thumbnail', 'saveTexts', 'shape'] as const);

/** The tools the window answers itself, never the document worker. */
export const APP_FILE_TOOLS = Object.freeze(['new_design', 'open_design', 'save_design', 'finalize_design', 'save_to_library', 'list_library', 'open_from_library', 'media_save'] as const);

// ------------------------------------------------------------------ the messages of the Rust core
//
// Between the document worker and the copies of its state. packages/core-rs/SWITCH.md has the steps of a save and what
// follows a crash. 'coreLost' goes to main too.

/** What another copy of the state follows a change with (core-rs `Sent`), its patch's buffer transferred. */
export interface StepData {
  /** The design's patch as bytes; null when the design is the same. */
  readonly patch: Uint8Array | null;
  /** The companion's sections as they are now; the surface's without its pixels and unsaved images. */
  readonly sections: readonly Section[];
  readonly pixels: readonly api.PixelDelta[];
  readonly images: Readonly<Record<string, string | null>>;
}

/**
 * A change to the design as the page hears of it. `version` is the host's; `stepVersion`, its lastStepVersion after the change:
 * the version an amend is taken at now (equal to `version` but for a change in place). `weld`: when the change is one of the
 * part edit mode is open on, that part's welded view.
 */
export interface StepEvent {
  type: 'stepped';
  seq: number;
  version: number;
  stepVersion: number;
  /** Who asked for the change. The record's `who` is who made the step, which an undo of the user's may not be: it can take back Claude's. */
  by: 'user' | 'claude';
  record: ChangeRecord;
  /** Undefined when the copy has to be loaded again: a 'whole' follows. */
  data?: StepData;
  /** Each of these marks has the worker's run before it (`${run}.${mark}`). */
  mark: Mark;
  became?: Became;
  undoLabel: string | null;
  redoLabel: string | null;
  said?: string;
  weld?: PackedTopology;
}

/** The whole state, for a copy that is new or lost its place: at an open, and in answer to a 'whole' request. */
export interface WholeEvent {
  type: 'whole';
  /** The request it answers; null for an open. */
  id: number | null;
  seq: number;
  version: number;
  mark: Mark;
  file: Uint8Array;
  sections: readonly (Section | FacesSection)[];
  pixels: Readonly<Record<string, api.Raster>>;
  images: Readonly<Record<string, string>>;
  /** The 3D cursor, which the document keeps beside its companion. */
  cursor: api.Vec3;
}

/** The module failed in a call and the worker ends after this: the page says so, and opens a new worker with the design it holds. */
export interface CoreLostEvent {
  type: 'coreLost';
  /** The panic's words, for the log. */
  reason: string;
  /** What was asked of the document since it was opened (core-rs `askedSoFar`), as JSON for the log: main writes it. */
  asked: string;
}

/**
 * A save begun: the bytes and every file to write, of the state `mark`. The page hands it to main, which writes the
 * layers, the design, the pictures and the images, asks the worker for the companion's text with the names and hashes
 * those files got ('saveText') and writes the companion. Then the page says 'saveDone', or 'saveDrop' where the design wasn't written.
 */
export interface SaveBegun {
  /** Its number: no other save of the window has it, on this design or another, before a restart of the worker or after. */
  save: number;
  bytes: Uint8Array;
  mark: Mark;
  companion: CompanionTexts;
  /** The companion file couldn't be read at the open, and the save begins none anew: this design has none to write. */
  unreadable: boolean;
  libraryRefs: readonly string[];
  sourceNames: readonly string[];
  unsaved: Readonly<Record<string, string>>;
  layers: readonly { readonly file: string; readonly sha256: string | null; readonly png: Uint8Array | null }[];
  layerNames: readonly string[];
  sheets: SheetNotes | null;
}
/** What was written, by the name each file had in the save. */
export type SaveWritten = Omit<SaveDone, 'doc' | 'send'>;

/** The requests that go with them. Each is answered once by the event of its id: 'whole', or 'saveAnswer'. */
export type RustRequest =
  | { type: 'whole'; id: number } // from the page: its copy is lost
  | { type: 'saveBegin'; id: number; include: readonly string[]; /** Begin a companion of the session's own, where the design's couldn't be read. */ anew?: boolean } // from the page
  | { type: 'saveText'; id: number; written: SaveWritten } // main only, in the middle of its write: answered by 'saveTexts'
  | { type: 'saveDone'; id: number; written: SaveWritten; /** Where the design was written. */ path?: string; /** Something of the design didn't reach the disk, so it stays unsaved. */ left?: boolean } // from the page, once main has written
  | { type: 'saveDrop'; id: number; save: number }; // from the page: the write failed

/**
 * To the page. A 'stepped' in place comes before either when the state shown changed. `onDisk` and `became` as a reply has
 * them: the layer files that hold the pixels shown, and the states changed in place. Refused (`ok` false), nothing changed.
 */
export type SaveAnswer =
  | { type: 'saveAnswer'; id: number; ok: true; begun: SaveBegun; onDisk: string[] }
  | { type: 'saveAnswer'; id: number; ok: true; done: true; onDisk: string[]; became?: Became }
  | { type: 'saveAnswer'; id: number; ok: false; error: string };

/** To main: the companion's texts of a save with all that was written in them, or why there are none. */
export type SaveTextsEvent = { type: 'saveTexts'; id: number; ok: true; texts: CompanionTexts } | { type: 'saveTexts'; id: number; ok: false; error: string };

export type RustEvent = SaveTextsEvent | StepEvent | WholeEvent | CoreLostEvent | SaveAnswer;

/** What the check worker is sent once it is a mirror in the module: the old CheckJob with the patch as bytes. */
export type CheckMirrorJob =
  | { type: 'load'; bytes: Uint8Array }
  | { type: 'patchBytes'; patch: Uint8Array | null }
  | { type: 'check'; id: number; version: number; shapeNotes: boolean; exactCompressed?: boolean };

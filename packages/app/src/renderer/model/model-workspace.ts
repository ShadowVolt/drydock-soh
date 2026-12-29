// SPDX-License-Identifier: MIT
// The Model workspace's frame, laid out as Blender's editor and the look brief's mockup: the shared 3D view in the
// middle, a 26 px header strip along its top (mode switch, select modes, Correct UVs, symmetry: Tasks 10 to 12; the
// display modes, Wireframe, X-Ray and Face Orientation, at its right end: plan E1 Task 12), the
// tool shelf on the view's left edge holding the view's own tool buttons (icons, with names when dragged wide), and the right panel, 280 px and resizable
// from 220 to 480, with groups that open and close: Parts (the Outliner), Item (the item panel), References (the reference pictures),
// Sketches (the strokes drawn over them or in the view with the Annotate tool: hide, lock, erase all) and the tool's options, where one tool opens at a time: the adjust-last panel of a shape or kit piece from the Add menu (Shift+A, or Add in the menu bar), File › Import…'s or File › Export…'s panel, or a hull tool (its shelf button in the Hull tools group, Shift+Space, the Object or Mesh menu, a
// right click). The header, the shelf and the view are one frame (viewFrame) made once and placed by every workspace
// that shows the view, beside a right column of one shared width, so the view keeps its size on a tab switch; Loft and
// the hull tools are greyed where they can't open, and the shelf shows the hull tools of the view's mode.
import * as api from '@drydock-soh/core/api';
import { designFrom } from '../../shared/design-bytes';
import { withKeys } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { icon, type IconName } from '../icons';
import { group } from '../frame/group';
import type { SlotId, SlotTool } from '../frame/tool-slot';
import type { ElementMode } from './edit-selection';
import { editOptions } from './edit-options';
import { ItemPanel } from '../view/item-panel';
import { deleteParts } from '../view/context-menu';
import { canExtractFaceToQuad, openPartTypePicker } from '../view/type-row';
import { ReferencesPanel } from './references-panel';
import { SketchesPanel } from './sketches-panel';
import { SceneOutliner } from '../outliner/scene-outliner';
import { requestRoomOwned, scenePartsOf } from '../outliner/scene-parts';
import { isFound, roomRefOf, type RoomId, type RoomListRow } from '../../shared/interior-protocol';
import { Follower } from '../interior/follow';
import { roomsLocked } from '../interior/room-edits';
import { editModeClick } from './outliner-rows';
import { BodyCard } from './body/body-card';
import { FormCard } from './form/form-card';
import { formTools } from './form/form-pane';
import { onOtherDesign } from './other-design';
import { HULL_TOOLS, hullTool } from './hull-tools';
import { markNamed, namedTool } from '../view/tool-name';
import { ToolPanel } from './tool-panel';
import { worksIn, type HullToolOp } from '../../shared/hull-tool-list';
import { FloatingMenu, menuPlace, openAlone } from '../view/floating-menu';
import { surfaceHit } from '../view/landing';
import { ModFeatureRegistry, type RegisteredModObject } from '../mods/feature-registry';
import { buildModFallbackFaces } from '../mods/mod-geometry';
import { removeBehaviorTag } from '../mods/tag-codec';
import { ModMotionPanel, type ModMotionPlayback } from './mod-motion-panel';
import {
  buildModObjectPlacementTag,
  modMotionMenuChoices,
  modMotionSelection,
  modObjectChoices,
  placeModFaces,
  type MenuChoice,
  type ModMotionMenuId,
} from './edit-menus';
import { axisLook, takesSymmetry, turnSymmetry, type Axis } from './symmetry-switch';
import { bothSides, onBothSides, setBothSides } from '../interior/hands/both-sides';
import type { Workspace, WorkspaceContext } from '../workspaces';
import type { ActionRegistry } from '../actions/registry';
import { transformHeader } from './transform-header';
import { hiddenOn, shelfGroups, showFrameTab, type FrameGroup, type FrameTab } from './frame-tabs';
import type { DisplayState } from '../../shared/display-state';
import { ADD_ENTRIES, addEntryAvailable } from '../../shared/add-menu';
import { movingPartRows } from '../../shared/model-menus';
import { kitGame, AddMemory, AddPanel, AddRun, kitRows, shapeRows, shapeRun, type KitValues, type PanelRow, type RunCalls } from './add-panel';
import { appSettings, changeSettings, settingsSoFar } from '../interior/app-settings';
import { ADD_KINDS, addDefaults, type AddKind, type AddOptions } from './add-shapes';
import { addsIn, ADD_WORKSPACE, asMeshNow, partTypeNow, standsAt, toggleAsMesh, unwrittenType, wasWritten } from './new-part-choice';
import { bareMessage, commitEditsOrReport, reportRefusal } from '../workspaces';
import { ImportPanel } from './import-panel';
import { DoorPanel, doorRun, doorStart, editStart, READING_VALUES, sideNames, sideOptions } from './door-panel';
import { doorEditAvailable, doorSelection, registerDoorActions } from './door-selection';
import { GearPanel, type GearTarget, type GearView } from './gear-panel';
import { gearAvailable, gearSelection, registerGearActions, type GearPick } from './gear-selection';
import { DoorRows } from './door-rows';
import { storeStep } from './stored-state';
import { DoorPreview, windowClock } from '../view/door-preview';
import { DoorMarks } from '../view/door-marks';
import { GearInView } from '../view/gear-view';
import { TurretInView } from '../view/turret-drag';
import { TurretPanel, type TurretTarget } from './turret-panel';
import { registerTurretActions, turretAvailable, turretSelection, type TurretPick } from './turret-selection';
import { ExportPanel } from './export-panel';
import { keptMembers, makePropRows, makePropRun, propRunCalls, propTarget, updatePropRun } from '../props/make-prop';
import { dissolveSelected, makeLocalSelected, registerPropActions, revertSelected } from '../props/prop-actions';
import { makeLibrary, propButton, propNotice, propRows, propRun, readPropLibrary, savedRoomKeys, type LibraryBlock, type PropValues } from '../props/prop-panel';
import { madeParts } from '../view/made-parts';
import { partCapabilities } from '../view/part-capabilities';
import { partRows, rowOf } from '../view/part-rows';
import { gearWithPiecesOut } from '../view/part-flags';

/**
 * The right panels' width, shared by the Model, Surface and Systems tabs as the page's --right-width: 220 to 480 px
 * when dragged. It starts from the window (startRightWidth); `start` is the CSS's fallback in index.html.
 */
export const RIGHT_PANEL = { start: 280, min: 220, max: 480 } as const;

/** The panel's start width as a share of the window's width: gives RIGHT_PANEL.max at a window 2560 px wide. */
export const RIGHT_START_SHARE = 0.1875;

/** The panel's width when the page starts: RIGHT_START_SHARE of the window's width, within the panel's limits (480 px at 2560, 360 at 1920, 256 at 1366). */
export function startRightWidth(windowWidth: number): number {
  return clampPanelWidth(windowWidth * RIGHT_START_SHARE);
}

/** What applyStartRightWidth last set on each root: a width that still is that one follows the window. */
const startedAt = new WeakMap<object, string>();

/** Sets the page's --right-width from the window's width, unless a drag has set another; index.html's value is the fallback. */
export function applyStartRightWidth(root: { style: { getPropertyValue(k: string): string; setProperty(k: string, v: string): void } }, windowWidth: number): void {
  const now = root.style.getPropertyValue('--right-width');
  if ((now !== '' && now !== startedAt.get(root.style)) || !(windowWidth > 0)) return;
  const width = `${startRightWidth(windowWidth)}px`;
  root.style.setProperty('--right-width', width);
  startedAt.set(root.style, width);
}

/** A dragged width kept within the panel's limits. */
function clampPanelWidth(px: number): number {
  return Math.round(Math.min(RIGHT_PANEL.max, Math.max(RIGHT_PANEL.min, px)));
}

export { group };

/** The view with its header and shelf, made once for the page (viewFrame). */
let shared: { middle: HTMLElement; centre: HTMLElement; header: HTMLElement; shelf: HTMLElement } | null = null;
/** The tab that placed the frame last, and the elements each hideable group is made of (frame-tabs.ts). */
let tabNow: FrameTab = 'model';
const frameGroups: Partial<Record<FrameGroup, HTMLElement[]>> = {};
/** Shows the header's own parts again after a tab change (Correct UVs follows edit mode and the tab). */
let showHeader: () => void = () => undefined;
let panel: ItemPanel | null = null;
let formCard: FormCard | null = null;
/** What the picked points, lines or areas are, in edit mode. */
let bodyCard: BodyCard | null = null;
let panelExtract: { dispose(): void } | null = null;
let refsPanel: ReferencesPanel | null = null;
let sketchPanel: SketchesPanel | null = null;
let outliner: { element: HTMLElement; dispose(): void } | null = null;
/** The page's context, from the first tab that placed the frame on: the tools here work on every tab with it. */
let held: WorkspaceContext | null = null;
/** The shelf's tool buttons, by tool: 'loft' and each hull tool's op. */
const shelfButtons = new Map<string, HTMLButtonElement>();
/** Shift+A's Add menu. */
const addMenu = new FloatingMenu();
/** Searchable Add -> Mod Object… floating picker cleanup. */
let closeModObjectPicker: (() => void) | null = null;
/** Floating Moving Parts -> Mod Motion menu. */
const modMotionMenu = new FloatingMenu();
/** Live ModFeatureRegistry (shared once wired, else lazy default). */
let modRegistry: ModFeatureRegistry | null = null;
/** Live ModOverlays playback bridge (optional until attached). */
let modMotionPlayback: ModMotionPlayback | null = null;
/** Fallback playback flag used when ModOverlays is not attached yet. */
let localModMotionPlaying = false;

/** Supplies the live ModFeatureRegistry used by Add -> Mod Object… and ModMotionPanel. */
export function setModFeatureRegistry(registry: ModFeatureRegistry | null): void {
  modRegistry = registry;
}

/** Supplies the live ModOverlays playback bridge used by Play Mod Motion and ModMotionPanel. */
export function setModMotionPlayback(playback: ModMotionPlayback | null): void {
  modMotionPlayback = playback;
}

function activeModRegistry(): ModFeatureRegistry {
  return (modRegistry ??= new ModFeatureRegistry());
}
/** The page's door preview (view/door-preview.ts), made with the shared frame: one per page, so one per tab. */
let preview: DoorPreview | null = null;
/** The page's door marks (view/door-marks.ts), made with the preview: one per page, so one per tab. */
let marks: DoorMarks | null = null;
/** Whether the page's tab is shown (bridge.onShown): a hidden tab draws no door marks. */
let tabShown = true;
/** The view's marks and drag for the gear panel; null: the panel works by its fields alone. */
let gearView: GearView | null = null;
let turretView: TurretInView | null = null;

/** Gives the gear panel what the view does for it. */
export function setGearView(view: GearView | null): void {
  gearView = view;
}

/** Shows the shape tools on the shelf, which Interior has only while things are picked. */
export function showShapeShelf(on: boolean): void {
  for (const e of frameGroups.shape ?? []) e.hidden = !on;
}

function div(id: string): HTMLElement {
  const el = document.createElement('div');
  el.id = id;
  return el;
}

/** The tool open in the page's slot (frame/tool-slot.ts), or null. */
const openId = (): SlotId | null => held?.slot.now?.id ?? null;

/** The shelf's tool that is on: the one open in the slot, or Loft while the view draws a new form. */
const shelfTool = (): SlotId | null => openId() ?? (held && formTools(held).drawing ? 'loft' : null);

/** Shows which tool is open on the shelf: its button pressed. */
function showOpen(): void {
  const now = shelfTool();
  for (const [id, b] of shelfButtons) {
    b.classList.toggle('on', now === id);
    b.setAttribute('aria-pressed', String(now === id));
  }
  showNamed();
}

/** Names the active tool beside its icon on the shelf: the tool open in the slot, else the view's tool. */
function showNamed(): void {
  if (!shared || !held) return;
  // The adjust-last, door, import and export panels are no tools of the shelf's: the view's tool stays named while one is open.
  const now = shelfTool();
  const id = now !== null && shelfButtons.has(now) ? now : null;
  markNamed(shared.shelf.querySelectorAll<HTMLButtonElement>('button[data-tool]'), namedTool(held.view.activeTool, id));
}

/** Opens `panel` in the page's slot as tool `id`: `closeWhen`'s calls and another design close it. */
function fillSlot(ctx: WorkspaceContext, id: SlotId, panel: SlotTool, closeWhen: (close: () => void) => (() => void)[]): void {
  ctx.slot.open(id, panel, (close) => [...closeWhen(close), onOtherDesign(ctx.session, close)]);
  // Another tool in the slot puts a previewed door back as stored.
  followDoor(true);
}

/** Loft: a new form in the form pane, with the view's clicks for its sections (in object mode: edit mode closes first, as Blender's Add works on objects). */
function openLoft(ctx: WorkspaceContext): void {
  closeTool();
  if (ctx.view.edit.on) ctx.view.edit.toggle();
  formTools(ctx).begin();
}

/**
 * Opens hull tool `op`'s options, in its mode (edit mode turns on or off first, as the tool needs). Another tool open
 * closes; the mode turned the other way, or another design, closes this one. Opened again while open (its key or menu
 * entry), its picked rows take the pick as it is now.
 */
function openHull(ctx: WorkspaceContext, op: HullToolOp): void {
  if (ctx.slot.again(op)) return;
  closeTool();
  const tool = hullTool(op);
  const edit = ctx.view.edit;
  // A tool of both modes opens in the mode the view is in, and stays open as it turns.
  const fits = (): boolean => worksIn(tool.mode, edit.on ? 'edit' : 'object');
  if (!fits()) edit.toggle();
  if (!fits()) return; // edit mode didn't open: the status bar says why
  const panel = new ToolPanel(ctx, tool, closeTool);
  fillSlot(ctx, op, panel, (close) => [
    edit.onChange(() => {
      if (!fits() && !panel.pickingInEdit) close();
    }),
  ]);
}

/** Counts Add runs: an Add started after another one waits for its answer takes the slot, and the earlier one opens nothing. */
let adds = 0;
/** The values each Add built last in this window, for Edit › Repeat Last; made on first use (add-panel.ts and this module import each other through workspaces.ts). */
let memory: AddMemory | null = null;
const addMemory = (): AddMemory => (memory ??= new AddMemory());

/**
 * Add › a shape or Kit Piece… (in object mode, where Blender's Add makes objects): the new part lands at the 3D cursor
 * as one undo step, selected and active, and its adjust-last panel opens in the tool slot (add-panel.ts). Another tool
 * closes first. Tab into edit mode, another tool or another design closes the panel, as does any
 * other step (the run's own rule). A refused add says core's words in the status bar and opens nothing. `again`
 * (Edit › Repeat Last): the shape's values as last built, or the last kit piece from its library without asking.
 */
async function openAdd(ctx: WorkspaceContext, kind: AddKind | 'kitPiece', again = false): Promise<void> {
  const seq = ++adds;
  closeTool();
  if (ctx.view.edit.on) ctx.view.edit.toggle();
  let made: { run: AddRun<Readonly<Record<string, unknown>>>; title: string; rows: readonly PanelRow[] };
  // The panel the run belongs to, once it has one: the run's close closes it.
  let panel: AddPanel | null = null;
  // The part or parts the run made last.
  let parts: readonly number[] = [];
  // The kit piece's library, kept with what it built for Repeat Last.
  let kitLibrary: api.Design | null = null;
  const calls: RunCalls = {
    closed: () => {
      // An undo took the part away: nothing is left to say of it.
      const h = ctx.session.host;
      const there = (): boolean => parts.length > 0 && parts.every((id) => h.design.parts.some((p) => p.id === id));
      if (!there()) return ctx.slot.closeOf(panel);
      ctx.slot.closeInPlace(panel, withKeys(TEXT.add.over, ctx.keymap()));
      if (!ctx.slot.resting) return;
      // The words are about these parts: an undo that takes them away takes the words along.
      const off = h.onChange(() => {
        if (ctx.slot.resting && there()) return;
        off();
        ctx.slot.clearRest();
      });
    },
    took: (change) => {
      if (change.kind === 'companion') return;
      const ids = madeParts(change);
      if (ids.length) {
        parts = ids;
        ctx.selection.set([...ids]);
      }
    },
    built: (v) => {
      if (kind !== 'kitPiece') {
        const o = v as unknown as AddOptions;
        addMemory().keepShape(kind, o);
        // The next shape starts with the look of this one.
        if (settingsSoFar()?.newShapeLook !== o.look) void changeSettings({ newShapeLook: o.look });
      } else if (kitLibrary) addMemory().keepKit(kitLibrary, v as KitValues);
    },
  };
  const remembered = kind === 'kitPiece' && again ? addMemory().kit() : null;
  if (remembered) {
    kitLibrary = remembered.library;
    const run = AddRun.kit(ctx.session.host, remembered.library, ctx.session.host.cursor, calls, remembered.values);
    made = { run, title: TEXT.add.kitPiece, rows: kitRows(run.pieces) };
  } else if (kind === 'kitPiece') {
    const picked = await window.drydock.pickKitLibrary();
    if (!picked.ok) {
      if (picked.reason !== 'cancelled') ctx.status(picked.reason, 'problem');
      return;
    }
    let library: api.Design;
    try {
      library = designFrom(picked.bytes);
      const game = api.gameTexturesOf(picked.bytes);
      if (game !== null) kitGame.set(library, game);
    } catch (err) {
      ctx.status(TEXT.add.kitNotDesign(picked.name, bareMessage(err instanceof Error ? err.message : String(err))), 'problem');
      return;
    }
    if (seq !== adds) return;
    if (api.kitPieces(library).length === 0) return ctx.status(TEXT.add.noPieces(picked.name), 'problem');
    kitLibrary = library;
    const run = AddRun.kit(ctx.session.host, library, ctx.session.host.cursor, calls);
    made = { run, title: TEXT.add.kitPiece, rows: kitRows(run.pieces) };
  } else {
    const look = await appSettings().then((s) => s.newShapeLook, () => undefined);
    if (seq !== adds) return;
    const h = ctx.session.host;
    const values = again ? addMemory().shape(kind, partTypeNow(h), look) : addDefaults(kind, partTypeNow(h), look);
    made = { run: shapeRun(h, kind, h.cursor, calls, values, unwrittenType(h)), title: TEXT.add[kind], rows: shapeRows(kind) };
  }
  const host = ctx.session.host;
  try {
    if (!(await made.run.start())) return;
  } catch (err) {
    reportRefusal(err, ctx.status);
    return;
  }
  // The first shape added with the "as Mesh" tick wrote it into the design in the same step.
  if (kind !== 'kitPiece') wasWritten(host);
  // Another Add or another design came while the step was made: the part stays, with no panel.
  if (seq !== adds || ctx.session.host !== host || ctx.view.edit.on) {
    made.run.close();
    return;
  }
  closeTool();
  const onConvertToLoft = kind === 'kitPiece'
    ? undefined
    : () => {
        if (parts.length !== 1) return;
        const part = parts[0]!;
        void commitEditsOrReport(host, TEXT.add.convertToLoft, [api.convertToForm(part)], ctx.status).then((err) => {
          if (err !== null) return;
          ctx.slot.closeOf(panel);
          ctx.selection.set([part]);
          formTools(ctx).open();
        });
      };
  panel = new AddPanel(ctx, made.run, made.title, made.rows, onConvertToLoft ? { onConvertToLoft } : undefined);
  const edit = ctx.view.edit;
  fillSlot(ctx, 'add', panel, (close) => [
    edit.onChange(() => {
      if (edit.on) close();
    }),
  ]);
}

/** The selection Door's actions take, with hidden and locked parts and those outside local view left out, as Join's. */
function doorIds(ctx: WorkspaceContext): number[] {
  const off = ctx.view.shown.setAside();
  return ctx.selection.ids.filter((id) => !off.has(id));
}

/** Selects parts in `ctx`'s design once a step is made, unless another design or tab came meanwhile. */
function selectOn(ctx: WorkspaceContext): (ids: readonly number[]) => void {
  const host = ctx.session.host;
  return (ids) => {
    if (ctx.session.host === host) ctx.selection.set(ids);
  };
}

/** Whether two id lists hold the same ids in the same order. */
const sameIds = (a: readonly number[], b: readonly number[]): boolean => a.length === b.length && a.every((x, i) => x === b[i]);

/** Whether Play was asked for off the Model tab, where no rows show the door: the preview follows it until the run ends. */
let asked: 'no' | 'starting' | 'on' = 'no';

/**
 * The part the door rows show: the one door (or lift door) or landing gear selected, in object mode, and which; else null. The Model
 * tab has the rows always; the other tabs have them while the door's or the gear's panel is open, and show the door while it plays.
 */
function doorTarget(): { id: number; kind: 'door' | 'liftDoor' | 'gear' } | null {
  const ctx = held;
  if (!ctx || ctx.view.edit.on) return null;
  if (tabNow !== 'model' && asked === 'no' && openId() !== 'door' && openId() !== 'gear') return null;
  const ids = doorIds(ctx);
  const design = ctx.session.host.design;
  if (ids.length === 1 && rowOf(design, ids[0]!)?.type === api.PART_TYPES.LandingGear)
    return gearWithPiecesOut(ctx.session.host.companion).includes(ids[0]!) ? null : { id: ids[0]!, kind: 'gear' };
  const kind = doorSelection(design, ctx.session.host.companion, ids).kind;
  return kind === 'door' || kind === 'liftDoor' ? { id: ids[0]!, kind } : null;
}

/** What the selection is to the Gear menu, as the menu and F3 ask it. */
function gearPick(): GearPick {
  return held ? gearSelection(held.session.host.design, held.session.host.companion, doorIds(held)) : { kind: 'none', gear: null, add: [], why: TEXT.gear.needsGear };
}

/**
 * Gear › Make Landing Gear (`edit` null) or Gear › Edit Motion… on gear `edit`: the panel in the tool slot, in object
 * mode (gear-panel.ts). A selection gear can't be made of, or parts core refuses, say why in the status bar and leave no
 * panel. Its close rules are the door panel's: any other step, Tab, another tool, another design.
 */
function openGear(ctx: WorkspaceContext, edit: number | null): void {
  ++adds;
  closeTool();
  if (ctx.view.edit.on) ctx.view.edit.toggle();
  const host = ctx.session.host;
  let panel: GearPanel | null = null;
  try {
    let target: GearTarget;
    if (edit === null) {
      const ids = doorIds(ctx);
      const can = gearAvailable('make', gearSelection(host.design, host.companion, ids));
      if (can !== true) return ctx.status(can, 'problem');
      target = { kind: 'make', ids, defaults: api.gearDefaults(host.design, host.companion, ids) };
    } else target = { kind: 'edit', id: edit };
    panel = new GearPanel(
      {
        ctx,
        preview,
        view: gearView,
        close: () => {
          ctx.slot.closeOf(panel);
        },
        reopen: (id) => {
          ctx.selection.set([id]);
          openGear(ctx, id);
        },
      },
      target,
    );
  } catch (err) {
    return reportRefusal(err, ctx.status);
  }
  const mode = ctx.view.edit;
  fillSlot(ctx, 'gear', panel, (close) => [
    mode.onChange(() => {
      if (mode.on) close();
    }),
  ]);
}

/** What the selection is to the Turret menu, as the menu and F3 ask it. */
function turretPick(): TurretPick {
  return held ? turretSelection(held.session.host.design, held.session.host.companion, doorIds(held)) : { kind: 'none', turret: null, add: [], why: TEXT.turret.needsTurret };
}

/**
 * Turret › Make Turret (`edit` null) or Turret › Edit Turret on turret `edit`: the panel in the tool slot, in object mode
 * (turret-panel.ts), with the gear panel's close rules. Parts core refuses say why in the status bar and leave no panel.
 */
function openTurret(ctx: WorkspaceContext, edit: number | null): void {
  ++adds;
  closeTool();
  if (ctx.view.edit.on) ctx.view.edit.toggle();
  const host = ctx.session.host;
  let panel: TurretPanel | null = null;
  try {
    let target: TurretTarget;
    if (edit === null) {
      const ids = doorIds(ctx);
      const can = turretAvailable('make', turretSelection(host.design, host.companion, ids));
      if (can !== true) return ctx.status(can, 'problem');
      target = { kind: 'make', ids, defaults: api.turretDefaults(host.design, host.companion, ids) };
    } else target = { kind: 'edit', id: edit };
    panel = new TurretPanel(
      {
        ctx,
        view: turretView,
        close: () => {
          ctx.slot.closeOf(panel);
        },
      },
      target,
    );
  } catch (err) {
    return reportRefusal(err, ctx.status);
  }
  const mode = ctx.view.edit;
  fillSlot(ctx, 'turret', panel, (close) => [
    mode.onChange(() => {
      if (mode.on) close();
    }),
  ]);
}

/** Turret › Take Out Base or Gun, and Use as Base or Gun: one step each. */
function takeOutTurret(ctx: WorkspaceContext, piece: api.TurretShape): void {
  const { turret } = turretPick();
  if (turret === null) return;
  void gearStep(ctx, TEXT.turret.takeOutStep[piece], () => api.takeOutTurretPiece(turret, piece), (added) => {
    ctx.selection.set(added);
    ctx.status(TEXT.turret.outStatus, 'note');
  });
}

function useAsTurret(ctx: WorkspaceContext, piece: api.TurretShape): void {
  const { turret, add } = turretPick();
  if (turret !== null) void gearStep(ctx, TEXT.turret.useAsStep[piece], () => api.useAsTurretPiece(turret, piece, add), () => ctx.selection.set([turret]));
}

/** One step of a Gear or Turret menu entry; `after` is given the parts it added. */
async function gearStep(ctx: WorkspaceContext, label: string, edit: () => api.Edit, after: (added: number[]) => void): Promise<void> {
  const host = ctx.session.host;
  const before = new Set(partRows(host.design).map((p) => p.id));
  if (await commitEditsOrReport(host, label, () => api.handEdits([edit()], host.companion), ctx.status)) return;
  if (ctx.session.host === host) after(partRows(host.design).map((p) => p.id).filter((id) => !before.has(id)));
}

/** The Gear menu's entries that are one step each. */
function takeOutPieces(ctx: WorkspaceContext): void {
  const { gear } = gearPick();
  if (gear === null) return;
  void gearStep(ctx, TEXT.gear.takeOutStep, () => api.takeOutGear(gear, 'pieces'), (added) => {
    ctx.selection.set(added);
    ctx.status(TEXT.gear.outStatus, 'note');
  });
}

function putBack(ctx: WorkspaceContext, add: boolean): void {
  const pick = gearPick();
  const gear = pick.gear;
  if (gear === null) return;
  // With nothing to add, the parts picked beside the gear's stay as they are.
  void gearStep(ctx, add ? TEXT.gear.addPiecesStep : TEXT.gear.putBackStep, () => (add ? api.putBackGear(gear, { add: pick.add }) : api.putBackGear(gear)), () => ctx.selection.set([gear]));
}

function mirror(ctx: WorkspaceContext): void {
  const { gear } = gearPick();
  if (gear !== null) void gearStep(ctx, TEXT.gear.mirrorStep, () => api.mirrorGear(gear), () => undefined);
}

/** The Stored row's step: part `id` stored in `state` as one undo step (stored-state.ts storeStep); none when it already is. */
async function storeState(ctx: WorkspaceContext, id: number | null, state: number): Promise<void> {
  if (id === null) return;
  const host = ctx.session.host;
  let step: ReturnType<typeof storeStep>;
  try {
    step = storeStep(host.design, id, state);
  } catch (err) {
    return reportRefusal(err, ctx.status);
  }
  if (step) await commitEditsOrReport(host, step.label, [step.edit], ctx.status);
}

/**
 * The door preview's stop rules (door builder plan, Task 12): a selection away from the shown door, Tab, or the Model
 * tab left puts the door back as stored; `fresh` (any step, another design or worker, another tool in the slot, the
 * tab hidden) puts it back even while the same door stays selected. A door selected then shows at its stored state.
 * Nothing here makes a step or touches what a save writes: the preview is in the scene only.
 */
function followDoor(fresh: boolean): void {
  if (!preview) return;
  const t = doorTarget();
  const target = t?.id ?? null;
  if (fresh || target !== preview.id) preview.clear();
  if (target !== null && preview.id === null) preview.show(held!.session.host.design, target);
  // The door marks follow the same door, redrawn on each step, and none while the tab is hidden or for landing gear.
  const marked = tabShown && t !== null && t.kind !== 'gear' ? target : null;
  if (marks && (fresh || marked !== marks.id)) marks.show(marked === null ? null : held!.session.host.design, marked);
}

/** Door › Play Door: Play on the selected door, or Stop while it plays. */
function playDoor(): void {
  if (!preview || !held) return;
  if (preview.playing) return preview.stop();
  asked = 'starting';
  followDoor(false);
  preview.play();
  asked = tabNow === 'model' || !preview.playing ? 'no' : 'on';
  followDoor(false);
}

/** The page's tab shown or hidden (bridge.onShown): a hidden tab's door goes back as stored. */
export function doorTabShown(on: boolean): void {
  tabShown = on;
  followDoor(true);
}

/**
 * The door rows' Play: Door › Play Door (door.play) for a door; landing gear plays directly, since the Door menu is
 * about doors. Every panel's rows follow the one preview, which may show gear while a door panel is open.
 */
function rowsPlay(ctx: WorkspaceContext): () => void {
  return () => void (preview?.kind === 'gear' ? playDoor() : ctx.actions.run('door.play', ctx.view.mode));
}

/** The door rows for a panel: they follow the page's preview, and their Play is rowsPlay's. */
function doorRowsFor(ctx: WorkspaceContext): DoorRows | null {
  return preview ? new DoorRows(preview, rowsPlay(ctx)) : null;
}

/** The sides by the names the door panel's rows give them, for core's words about sides (door-panel.ts sideNames). */
const doorSideNames = (host: WorkspaceContext['session']['host']) => (): Readonly<Record<string, string>> => sideNames(sideOptions(host.design, host.companion));

/**
 * The page's door preview, drawn in the shared view's scene, and what it follows; made once with the frame. The
 * view's `data-door-preview` holds the door shown, the slider's state, the state drawn, whether it plays, and the box
 * of what the scene draws in the door's place (read by the smoke test).
 */
function makeDoorPreview(ctx: WorkspaceContext): DoorPreview {
  const scene = ctx.view.scene;
  const p = new DoorPreview({ setStatePreview: (id, shown) => scene.setStatePreview(id, shown), invalidate: () => ctx.view.viewport.invalidate() }, windowClock);
  p.onState(() => {
    ctx.view.element.dataset.doorPreview = JSON.stringify({ door: p.id, state: p.state, frame: p.frame, playing: p.playing, box: scene.statePreviewBox() });
    if (asked === 'on' && !p.playing) {
      asked = 'no';
      followDoor(false);
    }
  });
  ctx.selection.onChange(() => followDoor(false));
  ctx.view.edit.onChange(() => followDoor(false));
  ctx.view.steps.onCaughtUp(() => followDoor(true));
  let host = ctx.session.host;
  let offStep = host.onChange(() => followDoor(true));
  ctx.session.onState(() => {
    if (ctx.session.host === host) return;
    offStep();
    host = ctx.session.host;
    offStep = host.onChange(() => followDoor(true));
    followDoor(true);
  });
  return p;
}

/**
 * The page's door marks, drawn in the shared view's scene; made once with the frame, and shown by followDoor. The
 * view's `data-door-marks` holds the door marked, the marks' names, and how many dashed boxes the overlays draw (read
 * by the smoke test: one collision box, with or without a state preview).
 */
function makeDoorMarks(ctx: WorkspaceContext): DoorMarks {
  const scene = ctx.view.scene;
  const m = new DoorMarks(scene, () => {
    ctx.view.viewport.invalidate();
    let boxes = 0;
    // Every dashed outline drawn over the ship counts: the marks' box, and any other drawing one.
    scene.overlays.traverse((o) => void (o.visible && (o as { material?: { isLineDashedMaterial?: boolean } }).material?.isLineDashedMaterial && boxes++));
    ctx.view.element.dataset.doorMarks = JSON.stringify({ door: m.id, marks: m.group.children.map((c) => c.name), boxes });
  }, () => ctx.view.shown.snapSkip());
  // Local view on or off changes what the view draws without a step: the marks follow it. (Hiding and showing parts
  // are steps, which followDoor redraws on.)
  ctx.view.shown.onLocal(() => {
    if (m.id !== null && held) m.show(held.session.host.design, m.id);
  });
  return m;
}

/**
 * Door › Make Door from Selection (in object mode): the panel opens in the tool slot at once, its rows grayed and
 * "Reading the opening…" under them, while the worker works out api.doorDefaults for the selected Mesh or Hull parts
 * (a large design takes a moment, and the page stays free). With the answer, the parts become one door as one undo step
 * "Make Door", the door selected and active, and the rows take input (door-panel.ts). An answer for a selection, design
 * or tab that has changed since is dropped, and the panel closes. Another tool closes first; the close rules are Add's
 * (any other step, Tab, another tool, another design). A selection that isn't leaves, or a make core
 * refuses, says why in the status bar and leaves no panel.
 */
async function openDoor(ctx: WorkspaceContext): Promise<void> {
  const seq = ++adds;
  closeTool();
  if (ctx.view.edit.on) ctx.view.edit.toggle();
  const host = ctx.session.host;
  const ids = doorIds(ctx);
  const sel = doorSelection(host.design, host.companion, ids);
  if (sel.kind !== 'leaves') return ctx.status(sel.why ?? TEXT.door.nothingSelected, 'problem');
  let door: number | null = null;
  const none = { closed: () => undefined, took: () => undefined };
  const panel = new DoorPanel(ctx, TEXT.door.makeTitle, () => door, doorRun(host, ids, READING_VALUES, none), doorRowsFor(ctx));
  const edit = ctx.view.edit;
  fillSlot(ctx, 'door', panel, (close) => [
    edit.onChange(() => {
      if (edit.on) close();
    }),
  ]);
  /** Whether the panel is still the slot's and nothing it was opened for has changed. */
  const current = (): boolean => ctx.slot.has(panel) && seq === adds && ctx.session.host === host && !edit.on;
  const answer = await host.doorDefaults(ids);
  if (!ctx.slot.has(panel)) return;
  if (!current() || !sameIds(doorIds(ctx), ids)) return closeTool();
  if (!answer.ok) {
    closeTool();
    if ('refused' in answer) ctx.status(answer.refused, 'problem');
    return;
  }
  const start = doorStart(answer.defaults);
  const run = doorRun(
    host,
    ids,
    start.values,
    {
      closed: () => {
        ctx.slot.closeOf(panel);
      },
      took: (change) => {
        if (change.kind === 'companion') return;
        // The door among the parts the step added or changed (its helpers are added with it).
        const made = [...(change.added ?? []), ...(change.changed ?? [])].find((id) => {
          return rowOf(host.design, id)?.typeName === 'Door';
        });
        if (made !== undefined) {
          door = made;
          ctx.selection.set([made]);
        }
        panel.refresh();
      },
    },
    { ...start, names: doorSideNames(host) },
  );
  try {
    if (!(await run.start())) {
      ctx.slot.closeOf(panel);
      return;
    }
  } catch (err) {
    ctx.slot.closeOf(panel);
    reportRefusal(err, ctx.status);
    return;
  }
  // Another Add or door, or another design, came while the step was made: the door stays, with no panel.
  if (!current()) {
    run.close();
    ctx.slot.closeOf(panel);
    return;
  }
  panel.start(run);
}

/**
 * Door › Edit Motion… (in object mode, on one door that isn't a lift's): the panel opens in the tool slot at once over
 * the rows grayed, while the worker works out api.doorDefaults for the door. With the answer the rows take input,
 * starting from the door's record (its picked sides too), else from doorDefaults (door-panel.ts editStart), and no step
 * is made until a row changes: the first change is one undo step "Edit Door Motion", later ones amend it. A door
 * doorDefaults refuses (its Closed state empty) opens with core's refusal as its first line and its rows grayed. An
 * answer for a selection, design, tab or history that has changed since is dropped, and the panel closes; its close
 * rules are then Add's (any other step, Tab, another tool, another design).
 */
async function openEditMotion(ctx: WorkspaceContext): Promise<void> {
  const seq = ++adds;
  closeTool();
  if (ctx.view.edit.on) ctx.view.edit.toggle();
  const host = ctx.session.host;
  const ids = doorIds(ctx);
  const sel = doorSelection(host.design, host.companion, ids);
  const can = doorEditAvailable(sel);
  if (can !== true) return ctx.status(can, 'problem');
  const door = ids[0]!;
  const step = host.lastStepVersion;
  const none = { closed: () => undefined, took: () => undefined };
  const panel = new DoorPanel(ctx, TEXT.door.editTitle, () => door, doorRun(host, ids, READING_VALUES, none, { lazy: true }), doorRowsFor(ctx));
  const edit = ctx.view.edit;
  fillSlot(ctx, 'door', panel, (close) => [
    edit.onChange(() => {
      if (edit.on) close();
    }),
  ]);
  const current = (): boolean => ctx.slot.has(panel) && seq === adds && ctx.session.host === host && !edit.on && host.lastStepVersion === step;
  const answer = await host.doorDefaults(ids);
  if (!ctx.slot.has(panel)) return;
  if (!current() || !sameIds(doorIds(ctx), ids) || (!answer.ok && 'stale' in answer)) return closeTool();
  const start = editStart(answer.ok ? answer.defaults : null, api.doorRecordOf(host.companion, door), api.doorInfo(host.design, door));
  const names = doorSideNames(host);
  const run = doorRun(
    host,
    ids,
    start.values,
    {
      closed: () => {
        ctx.slot.closeOf(panel);
      },
      took: () => panel.refresh(),
    },
    { ...start, lazy: true, names },
  );
  await run.start();
  panel.start(run, !answer.ok && 'refused' in answer ? api.nameDoorSides(answer.refused, names()) : null);
}

/**
 * Object › Prop › Make Prop from Selection or Update Prop from Selection (in object mode, in a prop library): the step
 * is made at once (props/make-prop.ts), and its panel opens in the tool slot with the prop's name; each name change
 * amends the step. Update Prop on exactly the prop's parts opens with no step, and the first new name makes it (a
 * rename). Core's notes (a door's helpers brought along, the parts joining and leaving) are said in the status bar once. Another tool closes first; the close rules are Add's. A refusal says core's words and opens nothing.
 */
async function openMakeProp(ctx: WorkspaceContext, which: 'make' | 'update'): Promise<void> {
  const seq = ++adds;
  closeTool();
  if (ctx.view.edit.on) ctx.view.edit.toggle();
  const host = ctx.session.host;
  const ids = doorIds(ctx);
  let panel: AddPanel | null = null;
  const calls = propRunCalls(ctx.status, () => {
    ctx.slot.closeOf(panel);
  });
  const key = propTarget(host.companion, ids);
  const run =
    which === 'make'
      ? makePropRun(host, ids, calls)
      : updatePropRun(host, key, ids, keptMembers(host.companion, key, ctx.view.shown.setAside()), calls);
  try {
    if (!(await run.start())) return;
  } catch (err) {
    reportRefusal(err, ctx.status);
    return;
  }
  // Another Add or another design came while the step was made: the prop stays, with no panel.
  if (seq !== adds || ctx.session.host !== host || ctx.view.edit.on) {
    run.close();
    return;
  }
  closeTool();
  panel = new AddPanel(ctx, run, which === 'make' ? TEXT.props.makeTitle : TEXT.props.updateTitle, makePropRows(), { panel: 'make-prop' });
  const edit = ctx.view.edit;
  fillSlot(ctx, 'prop', panel, (close) => [
    edit.onChange(() => {
      if (edit.on) close();
    }),
  ]);
  // A name typed at once is the name, not the view's keys, as with Group.
  panel.focus('name');
}

/** What the status bar says of a placed piece. The set's own pictures taking palette slots would push "Click where it goes" out of sight. */
export const placedNotes = (notes: readonly string[], furniture: boolean): readonly string[] =>
  furniture ? notes.filter((n) => !/^palette slot \d+ now holds /.test(n)) : notes;

/**
 * Add › Prop (in object mode): the project's prop library read through main (props/prop-panel.ts readPropLibrary, which
 * says why in the status bar when there is none to place from, and offers to make one), then the first placeable prop
 * placed at the 3D cursor as one undo step, selected, with core's notes in the status bar, and its panel in the tool
 * slot; each row change amends the step. `again` (Edit › Repeat Last): the last prop's values, from the library as it
 * is now. The close rules are Add's. `furniture`: Add › Furniture, the same from Drydock's own set, with no Link row.
 */
async function openProp(ctx: WorkspaceContext, again: boolean, furniture = false): Promise<void> {
  const seq = ++adds;
  closeTool();
  if (ctx.view.edit.on) ctx.view.edit.toggle();
  const host = ctx.session.host;
  if (!furniture && api.libraryOf(host.companion) !== null) return openMakeHere(ctx);
  const read = await readPropLibrary(window.drydock, furniture);
  if (seq !== adds || ctx.session.host !== host) return;
  if ('blocked' in read) return furniture ? ctx.status(read.blocked.why, 'problem') : openBlocked(ctx, read.blocked);
  const at = await standsAt(ctx);
  if (seq !== adds || ctx.session.host !== host) return;
  let panel: AddPanel | null = null;
  let placed: readonly number[] = [];
  let notes = '';
  const calls: RunCalls = {
    closed: () => {
      ctx.slot.closeOf(panel);
    },
    took: (change) => {
      if (change.kind === 'companion') return;
      const ids = madeParts(change);
      if (ids.length) ctx.selection.set((placed = [...ids]));
      // Each change says core's notes, after the library tab's unsaved changes when it has some.
      const said = [...(read.note === null ? [] : [read.note]), ...placedNotes(change.notes ?? [], furniture)];
      notes = said.join(' ');
      if (notes) ctx.status(notes, read.note === null ? 'note' : 'warning');
    },
    built: (v) => addMemory().keepProp(v as unknown as PropValues),
  };
  const run = propRun(host, read.lib, at, calls, again ? (addMemory().prop() ?? undefined) : undefined);
  try {
    if (!(await run.start())) return;
  } catch (err) {
    reportRefusal(err, ctx.status);
    return;
  }
  if (seq !== adds || ctx.session.host !== host || ctx.view.edit.on) {
    run.close();
    return;
  }
  closeTool();
  const rooms = savedRoomKeys(read.lib);
  panel = new AddPanel(ctx, run as unknown as AddRun<Readonly<Record<string, unknown>>>, furniture ? TEXT.add.furniture : TEXT.add.prop, () => propRows(run.listing, run.roomGroups, run.door, rooms, run.values.prop, run.cost, furniture), {
    panel: 'prop',
    valueOf: (key) => run.shown(key),
    ...(furniture ? {} : { above: propButton(TEXT.props.openButton, () => void ctx.actions.run('library.open', ctx.view.mode)) }),
  });
  const edit = ctx.view.edit;
  // It goes where the user clicks, as a station does. Esc leaves it where it is.
  let waits = false;
  const ask = (before: string): void => {
    waits = true;
    ctx.view.clickOnce([before, TEXT.props.clickPlace].filter(Boolean).join(' '), (px) => {
      waits = false;
      if (!run.open) return;
      const to = ctx.view.floorUnder(px, placed);
      if (to) void run.set('at', to);
      else ask(TEXT.props.clickNothing);
    });
  };
  fillSlot(ctx, 'add', panel, (close) => [
    edit.onChange(() => {
      if (edit.on) close();
    }),
    () => {
      if (waits) ctx.view.clickOff();
    },
  ]);
  ask(notes);
}

/** The prop panel with no list in the slot; edit mode closes it, as it closes the list. */
function fillNotice(ctx: WorkspaceContext, element: HTMLElement, offs: (() => void)[] = []): SlotTool {
  const held: SlotTool = { element, dispose: () => offs.splice(0).forEach((off) => off()) };
  fillSlot(ctx, 'add', held, (close) => [
    ctx.view.edit.onChange(() => {
      if (ctx.view.edit.on) close();
    }),
  ]);
  return held;
}

/** Add › Prop with nothing to place: why, and the button that mends it. */
export function openBlocked(ctx: WorkspaceContext, blocked: LibraryBlock): void {
  const T = TEXT.props;
  const mend = {
    folder: [T.openFolderButton, () => void ctx.actions.run('file.openFolder', ctx.view.mode)],
    open: [T.openButton, () => void ctx.actions.run('library.open', ctx.view.mode)],
    // Main asks before it makes anything.
    make: [T.makeLibraryButton, () => void makeLibrary(window.drydock, ctx.status)],
  } as const;
  const [label, run] = mend[blocked.mend];
  const offs: (() => void)[] = [];
  const held = fillNotice(ctx, propNotice(TEXT.add.prop, blocked.why, propButton(label, run)), offs);
  // A folder opened from here brings the list.
  const libraries = ctx.libraries;
  if (blocked.mend === 'folder' && libraries && !libraries.menu().project) {
    offs.push(libraries.onStatus(() => {
      if (ctx.slot.has(held) && libraries.menu().project) void openProp(ctx, false);
    }));
  }
}

/** Add › Prop in the library's own tab: nothing to place there, so it makes a prop of the selection. */
export function openMakeHere(ctx: WorkspaceContext): void {
  const button = propButton(TEXT.actions['prop.make'], () => void ctx.actions.run('prop.make', ctx.view.mode));
  const show = (): void => {
    const can = ctx.actions.available('prop.make', ctx.view.mode);
    button.disabled = can !== true;
    button.title = typeof can === 'string' ? can : '';
  };
  show();
  fillNotice(ctx, propNotice(TEXT.add.prop, TEXT.props.thisIsLibrary, button), [ctx.selection.onChange(show), ctx.session.host.onChange(show)]);
}

/** Counts File › Import… runs: one started while another waits for its dialog takes the slot, and the earlier one opens nothing. */
let imports = 0;

/**
 * File › Import…: main's open dialog for a model file, then its panel in the tool slot (import-panel.ts),
 * in object mode. Another tool closes first; edit mode, another tool or another design closes it.
 * A file main refused (too big, another ending, unreadable) is said in the status bar and opens nothing.
 */
async function openImport(ctx: WorkspaceContext): Promise<void> {
  const seq = ++imports;
  const picked = await window.drydock.pickModelFile();
  if (!picked.ok) {
    if (picked.reason !== 'cancelled') ctx.status(picked.reason, 'problem');
    return;
  }
  if (seq !== imports) return;
  closeTool();
  if (ctx.view.edit.on) ctx.view.edit.toggle();
  const edit = ctx.view.edit;
  fillSlot(ctx, 'import', new ImportPanel(ctx, picked, closeTool), (close) => [
    edit.onChange(() => {
      if (edit.on) close();
    }),
  ]);
}

/** File › Import… for the page (app-actions.ts): opens the import. */
export function importModel(): void {
  if (held) void openImport(held);
}

/**
 * File › Export… for the page (app-actions.ts): its panel in the tool slot (export-panel.ts), in object mode as
 * Import's. Another tool closes first; edit mode, another tool or another design closes it.
 */
export function exportModel(): void {
  const ctx = held;
  if (!ctx) return;
  closeTool();
  if (ctx.view.edit.on) ctx.view.edit.toggle();
  const edit = ctx.view.edit;
  fillSlot(ctx, 'export', new ExportPanel(ctx, closeTool), (close) => [
    edit.onChange(() => {
      if (edit.on) close();
    }),
  ]);
}

/**
 * Registers Add's entries (add.box to add.torus, add.kitPiece, add.prop, add.furniture) in object mode, for the page: each runs `open`
 * with its kind, on every tab, and can run as addEntryAvailable says for the design (`library`: it is a prop library), as main's Add menu grays it. Each may
 * be repeated (Shift+R): `open` is then told `again`, and adds with the values its panel last built.
 */
export function registerAddActions(
  r: ActionRegistry,
  open: (kind: AddKind | 'kitPiece' | 'prop' | 'furniture' | 'asMesh', again: boolean) => void,
  library: () => boolean = () => false,
): () => void {
  const offs = [...ADD_KINDS, 'kitPiece' as const, 'prop' as const, 'furniture' as const].map((kind) =>
    r.register(
      `add.${kind}`,
      { available: () => addEntryAvailable(`add.${kind}`, { library: library() }), run: () => open(kind, false), again: () => open(kind, true), repeatable: true },
      'object',
    ),
  );
  // Add › as Mesh (detail): the tick on the next shapes' part type. It adds nothing, so Repeat Last never runs it.
  offs.push(r.register('add.asMesh', { run: () => open('asMesh', false) }, 'object'));
  return () => offs.forEach((off) => off());
}

/** Closes the open tool, drawing nothing more and taking no more clicks. */
function closeTool(): void {
  held?.slot.close();
}

/**
 * The page's core was started again (DocumentSession.onViewBack): a kit's or a prop library's design read before is dead, so
 * Repeat Last forgets it and an open Add panel, which may hold one, closes. What it added stays.
 */
export function modelViewBack(): void {
  memory?.forgetKit();
  held?.slot.close('add');
}

/** A shelf button that never takes the focus, so the keys stay with the view. */
function shelfButton(id: string, name: IconName, word: string, click: () => void): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.dataset.tool = id;
  b.setAttribute('aria-pressed', 'false');
  const label = document.createElement('span');
  label.className = 'label';
  label.textContent = word;
  b.append(icon(name), label);
  b.addEventListener('mousedown', (e) => e.preventDefault());
  b.addEventListener('click', click);
  shelfButtons.set(id, b);
  return b;
}

/**
 * The Hull tools group on the tool shelf, below Loft: the tools of the view's mode, each opening through the registry
 * (hull.<op>) and greyed as it says; a click on the open tool's button closes it.
 */
export function hullShelf(ctx: WorkspaceContext): HTMLElement {
  const bar = document.createElement('div');
  bar.id = 'shelf-hull';
  // The knife stands first, right under Loft, as it stands first in the menus.
  const buttons = HULL_TOOLS.filter((t) => !t.shading).sort((a, b) => Number(b.op === 'knifeCut') - Number(a.op === 'knifeCut')).map((t) => {
    const b = shelfButton(t.op, t.icon, t.name, () => (openId() === t.op ? closeTool() : void ctx.actions.run(`hull.${t.op}`, ctx.view.mode)));
    return { t, b };
  });
  bar.append(...buttons.map((x) => x.b));
  const show = (): void => {
    for (const { t, b } of buttons) {
      const can = ctx.actions.available(`hull.${t.op}`, ctx.view.mode);
      b.hidden = !worksIn(t.mode, ctx.view.mode);
      b.disabled = can !== true && openId() !== t.op;
      b.title = TEXT.tools.inGroup(b.disabled ? (typeof can === 'string' ? can : '') : TEXT.tools.tip(t.name, t.tip), TEXT.tools.shapeGroup);
    }
    bar.hidden = buttons.every((x) => x.b.hidden);
  };
  ctx.view.onLoftTool(show);
  ctx.view.edit.onChange(show);
  // The shelf is made before every action is registered: asked again as they come.
  ctx.actions.onChange(show);
  show();
  return bar;
}

/** The Loft button on the tool shelf, below the view's tool buttons. */
export function loftShelf(ctx: WorkspaceContext): HTMLElement {
  const bar = document.createElement('div');
  bar.id = 'shelf-add';
  const b = shelfButton('loft', 'loft', TEXT.loft.tool, () => (formTools(ctx).drawing ? formTools(ctx).end() : void ctx.actions.run('tool.loft', ctx.view.mode)));
  bar.append(b);
  // Greyed as the registry says (in edit mode), with the reason as its tooltip.
  const show = (): void => {
    const can = ctx.actions.available('tool.loft', ctx.view.mode);
    b.disabled = can !== true;
    // Through keyTip, so a rebinding of the Add menu's key shows in the tooltip at once.
    ctx.keyTip(b, () => TEXT.tools.inGroup(b.disabled ? (typeof can === 'string' ? can : TEXT.frame.loftObjectMode) : withKeys(TEXT.loft.tip, ctx.keymap()), TEXT.tools.shapeGroup));
  };
  ctx.view.onLoftTool(show);
  ctx.view.edit.onChange(show);
  // The shelf is made before every action is registered: asked again as they come.
  ctx.actions.onChange(show);
  show();
  return bar;
}

/** The thin rule between the view tools and the shape tools. */
function shelfDivider(): HTMLElement {
  const d = document.createElement('div');
  d.className = 'shelf-divider';
  d.setAttribute('role', 'separator');
  return d;
}

/** The shape tools group: Loft, then the hull tools of the view's mode. */
function shapeShelf(ctx: WorkspaceContext): HTMLElement {
  const group = div('shelf-shape');
  group.setAttribute('role', 'group');
  group.setAttribute('aria-label', TEXT.tools.shapeGroup);
  group.append(loftShelf(ctx), hullShelf(ctx));
  return group;
}

/** The shared view frame's header strip and tool shelf, once viewFrame has made them: the Surface tab adds its own there while it shows; and
 * `centre`, the view with both, for what opens beside it in the frame's row (the UV editor). */
export function frameStrips(): { header: HTMLElement; shelf: HTMLElement; centre: HTMLElement } | null {
  return shared ? { header: shared.header, shelf: shared.shelf, centre: shared.centre } : null;
}

/**
 * The shared view with its header strip and tool shelf, made on the first call and kept for the page: every workspace
 * that shows the view places this one element, so the view sits in the same place at the same size on every tab. `column` is
 * the tab's right column, filled: the running tool's options go on top of it (frame/tool-slot.ts).
 */
export function viewFrame(ctx: WorkspaceContext, tab: FrameTab, column?: HTMLElement): HTMLElement {
  tabNow = tab;
  if (column) ctx.slot.place(column);
  ctx.shelf.tab(tab);
  formTools(ctx).tab(tab);
  if (shared) {
    showTab();
    // A door shown on the tab before goes back as stored, unless this tab shows it too.
    followDoor(false);
    return shared.middle;
  }
  held = ctx;
  const centre = div('model-centre');
  const header = ctx.row.element;
  const stage = div('model-stage');
  const shelf = ctx.shelf.element;
  const divider = shelfDivider();
  const shape = shapeShelf(ctx);
  shelf.append(ctx.view.toolbar, divider, shape);
  Object.assign(frameGroups, shelfGroups(ctx.view.toolbar, divider, shape));
  ctx.slot.onChange(showOpen);
  formTools(ctx).onChange(showOpen);
  ctx.view.onToolChange(showNamed);
  stage.append(ctx.view.element, shelf, ctx.left.element);
  centre.append(header, stage);
  // Every tab places this row: what opens beside the view (the UV editor) stands in it, left of the view, and moves along with it.
  const middle = div('frame-middle');
  middle.append(centre);
  fillHeader(ctx);
  shared = { middle, centre, header, shelf };
  // The tools the view's menus, keys and shelf open, on every tab.
  ctx.view.setLoftTool({ can: () => !ctx.view.edit.on, open: () => openLoft(ctx), hull: (op) => openHull(ctx, op) });
  registerAddMenu(ctx.actions, () => openAddMenu(ctx));
  // Add's entries, registered once for the page.
  registerAddActions(
    ctx.actions,
    (kind, again) => {
      if (!held) return;
      if (kind === 'asMesh') toggleAsMesh(held.session.host);
      else void (kind === 'prop' || kind === 'furniture' ? openProp(held, again, kind === 'furniture') : openAdd(held, kind, again));
    },
    () => api.libraryOf((held ?? ctx).session.host.companion) !== null,
  );
  // The Door menu's actions, the same way: each grayed as doorSelection says.
  preview = makeDoorPreview(ctx);
  marks = makeDoorMarks(ctx);
  // Folding gear's marks and drags, for the selected gear and for its panel (view/gear-view.ts).
  setGearView(new GearInView(ctx, preview));
  turretView = new TurretInView(ctx);
  registerDoorActions(ctx.actions, {
    selection: () => (held ? doorSelection(held.session.host.design, held.session.host.companion, doorIds(held)) : { kind: 'none', why: TEXT.door.nothingSelected }),
    make: () => {
      if (held) void openDoor(held);
    },
    editMotion: () => {
      if (held) void openEditMotion(held);
    },
    play: playDoor,
  });
  // The Gear menu's actions, the same way: each grayed as gear-selection.ts says.
  registerGearActions(ctx.actions, {
    selection: gearPick,
    make: () => {
      if (held) openGear(held, null);
    },
    editMotion: () => {
      const { gear } = gearPick();
      if (held && gear !== null) openGear(held, gear);
    },
    play: playDoor,
    takeOut: () => {
      if (held) takeOutPieces(held);
    },
    putBack: () => {
      if (held) putBack(held, false);
    },
    addPieces: () => {
      if (held) putBack(held, true);
    },
    mirror: () => {
      if (held) mirror(held);
    },
  });
  // The Turret menu's actions, the same way: each grayed as turret-selection.ts says.
  registerTurretActions(ctx.actions, {
    selection: turretPick,
    make: () => {
      if (held) openTurret(held, null);
    },
    edit: () => {
      const { turret } = turretPick();
      if (held && turret !== null) openTurret(held, turret);
    },
    takeOut: (piece) => {
      if (held) takeOutTurret(held, piece);
    },
    useAs: (piece) => {
      if (held) useAsTurret(held, piece);
    },
  });
  // Object › Prop's actions, the same way: each grayed as prop-actions.ts says.
  registerPropActions(ctx.actions, {
    design: () => (held ?? ctx).session.host.design,
    companion: () => (held ?? ctx).session.host.companion,
    ids: () => (held ? doorIds(held) : []),
    unpickable: () => (held ? held.view.shown.setAside() : new Set<number>()),
    make: () => {
      if (held) void openMakeProp(held, 'make');
    },
    update: () => {
      if (held) void openMakeProp(held, 'update');
    },
    dissolve: () => {
      if (held) void dissolveSelected(held.session.host, doorIds(held), held.status);
    },
    makeLocal: () => {
      if (held) void makeLocalSelected(held.session.host, doorIds(held), held.status, selectOn(held), held.view.shown.setAside());
    },
    revert: () => {
      if (held) void revertSelected(held.session.host, doorIds(held), held.status, selectOn(held), held.view.shown.setAside());
    },
  });
  showNamed();
  showTab();
  return middle;
}

/** Shows each group of the frame as the tab placing it has them (frame-tabs.ts). */
function showTab(): void {
  showFrameTab(frameGroups, tabNow, () => showHeader());
}

/** A header button: an icon and its word, with a tooltip; it never takes the focus, so the keys stay with the view. */
function headerButton(name: IconName, word: string, tip: string, data: Record<string, string>, click: () => void): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.title = tip;
  for (const [k, v] of Object.entries(data)) b.dataset[k] = v;
  const label = document.createElement('span');
  label.className = 'label';
  label.textContent = word;
  b.append(icon(name), label);
  b.addEventListener('mousedown', (e) => e.preventDefault());
  b.addEventListener('click', click);
  return b;
}

/** Returns the edited `list` part and stored face indices when extractable to a quad part, else null. */
function extractableFaces(ctx: WorkspaceContext): { readonly part: number; readonly faces: number[] } | null {
  const edit = ctx.view.edit;
  const s = edit.selection;
  if (!edit.on || edit.part === null || !s || s.mode !== 'faces' || !s.picked.length) return null;
  const row = rowOf(ctx.session.host.design, s.part);
  if (!row || partCapabilities(row.type).kind !== 'list') return null;
  const faces = s.storedFaces();
  if (!faces.length || !canExtractFaceToQuad(ctx.session.host.design, s.part, faces)) return null;
  return { part: s.part, faces };
}

/** Creates a `Make Face into Part…` button synced with edit mode, face selection, and design changes. */
function createExtractFaceButton(
  ctx: WorkspaceContext,
  className: string,
  onVisibility?: (visible: boolean) => void,
): { readonly element: HTMLButtonElement; dispose(): void } {
  const edit = ctx.view.edit;
  let closeFacePicker: (() => void) | null = null;
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = className;
  btn.dataset.action = 'make-face-into-part';
  btn.textContent = TEXT.model.makeFaceIntoPart;
  btn.title = TEXT.model.makeFaceIntoPartTip;
  btn.hidden = true;
  btn.addEventListener('mousedown', (e) => e.preventDefault());
  btn.addEventListener('click', () => {
    const target = extractableFaces(ctx);
    if (!target) return;
    closeFacePicker?.();
    const handle = openPartTypePicker({
      anchor: btn,
      quadOnly: true,
      showGameParts: ctx.gameParts?.shown() ?? false,
      onPick: (targetType) => {
        closeFacePicker = null;
        void commitEditsOrReport(
          ctx.session.host,
          TEXT.partType.extractStep,
          [api.extractFaceToPart(target.part, target.faces, targetType)],
          ctx.status,
        );
      },
      onClose: () => {
        closeFacePicker = null;
      },
    });
    closeFacePicker = () => handle.close();
  });

  let boundEditSel: typeof edit.selection = null;
  let offEditSel: (() => void) | null = null;
  let boundHost = ctx.session.host;
  const sync = (): void => {
    const row = edit.on && edit.part !== null ? rowOf(ctx.session.host.design, edit.part) : null;
    const inFaces = edit.on && edit.part !== null && row !== null && partCapabilities(row.type).kind === 'list' && edit.selection?.mode === 'faces';
    btn.hidden = !inFaces;
    if (!inFaces) {
      closeFacePicker?.();
      closeFacePicker = null;
      btn.disabled = true;
    } else {
      btn.disabled = extractableFaces(ctx) === null;
    }
    onVisibility?.(inFaces);
  };
  const rebindSelection = (): void => {
    if (edit.selection !== boundEditSel) {
      offEditSel?.();
      boundEditSel = edit.selection;
      offEditSel = boundEditSel?.onChange(sync) ?? null;
    }
    sync();
  };
  let offHost = boundHost.onChange(sync);
  const offSession = ctx.session.onState(() => {
    if (ctx.session.host !== boundHost) {
      offHost();
      boundHost = ctx.session.host;
      offHost = boundHost.onChange(sync);
    }
    sync();
  });
  const offEdit = edit.onChange(rebindSelection);
  rebindSelection();
  return {
    element: btn,
    dispose: () => {
      offEdit();
      offEditSel?.();
      offSession();
      offHost();
      closeFacePicker?.();
    },
  };
}

/**
 * The header's mode switch (Object, Edit), the three select modes (Points, Edges, Faces) and Options (edit-options.ts),
 * kept in step with the view's edit mode, and "Local view" while local view is on. The select modes and Options are
 * shown only in edit mode. Returns what stops the following.
 */
function fillHeader(ctx: WorkspaceContext): () => void {
  const edit = ctx.view.edit;
  const modes = document.createElement('div');
  modes.className = 'seg';
  modes.dataset.group = 'mode';
  const object = headerButton('select', TEXT.model.objectMode, '', { mode: 'object' }, () => {
    if (edit.on) edit.toggle();
  });
  const editB = headerButton('point-select', TEXT.model.editMode, '', { mode: 'edit' }, () => {
    if (!edit.on) edit.toggle();
  });
  // Their tooltips name keys: through keyTip, so a rebinding shows in them at once.
  ctx.keyTip(object, () => withKeys(TEXT.model.objectModeTip, ctx.keymap()));
  ctx.keyTip(editB, () => withKeys(TEXT.model.editModeTip, ctx.keymap()));
  // Their words go out of sight in a narrow row, so each is named for a screen reader too.
  object.setAttribute('aria-label', TEXT.model.objectMode);
  editB.setAttribute('aria-label', TEXT.model.editMode);
  modes.append(object, editB);
  const selects = document.createElement('div');
  selects.className = 'seg';
  selects.dataset.group = 'select';
  const kinds: [ElementMode, IconName, string, string][] = [
    ['points', 'point-select', TEXT.model.points, TEXT.model.pointsTip],
    ['edges', 'edge-select', TEXT.model.edges, TEXT.model.edgesTip],
    ['faces', 'face-select', TEXT.model.faces, TEXT.model.facesTip],
  ];
  const selectButtons = kinds.map(([m, i, word, tip]) => {
    const b = headerButton(i, word, '', { select: m }, () => edit.setMode(m));
    b.setAttribute('aria-label', word);
    ctx.keyTip(b, () => withKeys(tip, ctx.keymap()));
    return b;
  });
  selects.append(...selectButtons);
  // Correct UVs and Show Triangles, kept by the view's edit mode for the window.
  const options = editOptions(ctx, () => !hiddenOn('correctUvs', tabNow));
  const makeFace = createExtractFaceButton(ctx, 'hd-btn');
  const sym = symmetrySwitch(ctx);
  // "Local view" while it is on (View › Local View), as Blender's header names it.
  const local = document.createElement('span');
  local.className = 'hd-note';
  local.dataset.note = 'local-view';
  local.textContent = TEXT.model.localView;
  ctx.keyTip(local, () => withKeys(TEXT.model.localViewTip, ctx.keymap()));
  const showLocal = (): void => void (local.hidden = ctx.view.shown.localIds === null);
  showLocal();
  const offLocal = ctx.view.shown.onLocal(showLocal);
  const display = displayToggles(ctx);
  const choices = transformHeader(ctx);
  ctx.row.fill([modes, selects, sym.element, choices.element, local], [display.element, options, makeFace.element]);
  frameGroups.modes = [modes];
  frameGroups.symmetry = [sym.element];
  frameGroups.transform = [choices.element];
  const show = (): void => {
    const on = edit.on;
    sym.show(); // on Interior it is the rooms' while no part is picked
    for (const [b, pressed] of [[object, !on], [editB, on]] as const) {
      b.classList.toggle('on', pressed);
      b.setAttribute('aria-pressed', String(pressed));
    }
    selects.hidden = !on;
    options.hidden = !on;
    const mode = edit.selection?.mode;
    for (const b of selectButtons) {
      const pressed = on && b.dataset.select === mode;
      b.classList.toggle('on', pressed);
      b.setAttribute('aria-pressed', String(pressed));
    }
  };
  show();
  showHeader = show;
  const off = edit.onChange(show);
  return () => {
    off();
    makeFace.dispose();
    offLocal();
    sym.dispose();
    choices.dispose();
    display.dispose();
  };
}

/** The header's display toggles, in order: the action each runs, its icon, its word and tooltip, and when it is pressed. */
export const DISPLAY_TOGGLES = [
  ['view.asInGame', 'as-in-game', TEXT.display.asInGame, TEXT.display.asInGameTip, (s: DisplayState) => s.shading === 'game'],
  ['view.form', 'form', TEXT.display.form, TEXT.display.formTip, (s: DisplayState) => s.shading === 'form'],
  ['view.wireframe', 'wireframe', TEXT.display.wireframe, TEXT.display.wireframeTip, (s: DisplayState) => s.shading === 'wireframe'],
  ['view.xray', 'xray', TEXT.display.xray, TEXT.display.xrayTip, (s: DisplayState) => s.xray],
  ['view.faceOrientation', 'face-orientation', TEXT.display.faceOrientation, TEXT.display.faceOrientationTip, (s: DisplayState) => s.faceOrientation],
] as const;

/**
 * The header's display toggles: As in Game, Form, Wireframe, X-Ray and Face Orientation, each pressed while on. A click runs the action
 * (the keys' and View menu's, so it works mid-drag as they do); the buttons follow the view's display however it changed.
 */
function displayToggles(ctx: WorkspaceContext): { element: HTMLElement; dispose(): void } {
  const seg = document.createElement('div');
  seg.className = 'seg';
  seg.dataset.group = 'display';
  const buttons = DISPLAY_TOGGLES.map(([action, name, word, tip, on]) => {
    // It passes a move's grab (passesGrab): clicked during G, R or S it changes the drawing and the move goes on.
    const b = headerButton(name, word, '', { display: name, passesGrab: '' }, () => void ctx.actions.run(action, ctx.view.mode));
    b.setAttribute('aria-label', word); // the word itself is out of sight: the row shows these as icons
    ctx.keyTip(b, () => withKeys(tip, ctx.keymap()));
    return { b, on };
  });
  seg.append(...buttons.map((x) => x.b));
  // What the ship is doing, beside the look that shows it and only while it does.
  const state = headerButton('chevron-down', '', '', { display: 'ship-state', passesGrab: '' }, () => {
    const [at, box] = [state.getBoundingClientRect(), ctx.view.element.getBoundingClientRect()];
    void ctx.actions.run('view.shipState', ctx.view.mode, [Math.max(0, at.left - box.left), 4]);
  });
  ctx.keyTip(state, () => withKeys(TEXT.display.shipState.tip, ctx.keymap()));
  buttons[0]!.b.after(state);
  const show = (s: DisplayState): void => {
    state.hidden = s.shading !== 'game';
    state.querySelector('.label')!.textContent = TEXT.display.shipState.states[ctx.view.scene.condition.state];
    for (const { b, on } of buttons) {
      b.classList.toggle('on', on(s));
      b.setAttribute('aria-pressed', String(on(s)));
    }
  };
  show(ctx.view.scene.display);
  return { element: seg, dispose: ctx.view.scene.onDisplay(show) };
}

/** Each symmetry axis button's word and tooltip. */
const AXIS_WORDS: Readonly<Record<Axis, string>> = { x: TEXT.symmetry.axisX, y: TEXT.symmetry.axisY, z: TEXT.symmetry.axisZ };
const AXIS_TIPS: Readonly<Record<Axis, string>> = { x: TEXT.symmetry.axisXTip, y: TEXT.symmetry.axisYTip, z: TEXT.symmetry.axisZTip };
/** The plane chosen for the next turn on, X at start, kept while the window is open. */
let chosenAxis: Axis = 'x';

/**
 * The header's Symmetry switch, with its X, Y, Z choice beside it, for any symmetry-capable part or a room's walls (the edited one in
 * edit mode) in either mode. It reads the companion (DocumentHost.companion), so Claude's change to it and an undo show
 * at once; turnSymmetry does the switching (a question first when the halves differ). On the Interior tab, with no part
 * picked, it is the rooms': what the hands pull is made on both sides of the ship then (interior/hands/both-sides.ts).
 */
function symmetrySwitch(ctx: WorkspaceContext): { element: HTMLElement; show(): void; dispose(): void } {
  const el = document.createElement('div');
  el.className = 'sym';
  el.dataset.group = 'symmetry';
  const target = (): number | null => {
    const { design, companion } = ctx.session.host;
    const id = ctx.view.edit.part ?? ctx.selection.active;
    return id !== null && takesSymmetry(design, companion, id) ? id : null;
  };
  const rooms = (): boolean => tabNow === 'interior' && !ctx.view.edit.on && !ctx.selection.ids.length;
  const entry = (id: number | null): api.LiveSymmetry | undefined => {
    const live = ctx.session.host.companion.symmetry;
    return id !== null && Object.hasOwn(live, String(id)) ? live[String(id)] : undefined;
  };
  const ask = (message: string, buttons: string[]): Promise<number> => window.drydock.ask({ message, buttons, cancelId: buttons.length - 1 });
  let running = false;
  const turn = (id: number, axis: Axis | null): void => {
    if (running) return;
    running = true;
    void turnSymmetry(ctx.session.host, id, axis, ask, ctx.status).finally(() => {
      running = false;
      show();
    });
  };
  const toggle = headerButton('symmetry', TEXT.symmetry.label, TEXT.symmetry.offTip, { toggle: 'symmetry' }, () => {
    const id = target();
    if (rooms()) return setBothSides(!bothSides());
    if (id === null) return ctx.status(TEXT.symmetry.needsPart, 'problem');
    turn(id, entry(id) ? null : chosenAxis);
  });
  toggle.setAttribute('aria-label', TEXT.symmetry.label);
  const axes = document.createElement('div');
  axes.className = 'seg';
  axes.title = TEXT.symmetry.axisTip;
  axes.setAttribute('role', 'radiogroup');
  axes.setAttribute('aria-label', TEXT.symmetry.axisTip);
  const axisButtons = (['x', 'y', 'z'] as const).map((a) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = AXIS_WORDS[a];
    b.title = AXIS_TIPS[a];
    b.dataset.axis = a;
    b.setAttribute('role', 'radio');
    b.addEventListener('mousedown', (e) => e.preventDefault());
    b.addEventListener('click', () => {
      chosenAxis = a;
      const id = target();
      const on = entry(id);
      // With the switch on, another axis moves it to that plane (asking again if the part isn't symmetric there).
      if (id !== null && on && on.axis !== a) turn(id, a);
      else show();
    });
    return b;
  });
  axes.append(...axisButtons);
  el.append(toggle, axes);
  const show = (): void => {
    const id = target();
    const on = entry(id);
    const ofRooms = rooms();
    const label = ofRooms ? TEXT.interior.hands.bothSides.label : TEXT.symmetry.label;
    toggle.querySelector('.label')!.textContent = label;
    toggle.setAttribute('aria-label', label);
    toggle.disabled = id === null && !ofRooms;
    toggle.title = ofRooms ? TEXT.interior.hands.bothSides[bothSides() ? 'on' : 'off'] : id === null ? TEXT.symmetry.needsPart : on ? TEXT.symmetry.onTip(api.liveSymmetryText(on)) : TEXT.symmetry.offTip;
    const pressed = ofRooms ? bothSides() : on !== undefined;
    toggle.classList.toggle('on', pressed);
    toggle.setAttribute('aria-pressed', String(pressed));
    // Rooms are twins across the ship's middle, port and starboard, and no other way.
    axes.hidden = ofRooms;
    for (const b of axisButtons) {
      const a = b.dataset.axis as Axis;
      const look = axisLook(on, chosenAxis, a);
      b.classList.toggle('on', look === 'on');
      b.classList.toggle('chosen', look === 'chosen');
      b.setAttribute('aria-checked', String(look !== null));
      b.title = look === 'chosen' ? TEXT.symmetry.axisChosenTip(AXIS_WORDS[a]) : AXIS_TIPS[a];
      b.disabled = id === null;
    }
    // Read by the smoke test: the part the switch is for and whether it is on.
    el.dataset.state = JSON.stringify({ part: id, on: on ?? null });
  };
  let offHost = ctx.session.host.onChange(() => show());
  const offs = [
    onBothSides(show),
    ctx.selection.onChange(show),
    ctx.view.edit.onChange(show),
    ctx.session.onState(() => {
      offHost();
      offHost = ctx.session.host.onChange(() => show());
      show();
    }),
  ];
  show();
  return {
    element: el,
    show,
    dispose: () => {
      offHost();
      for (const off of offs) off();
    },
  };
}

/**
 * The splitter on the right panel's left edge: dragging it sets the panel's width. It sits in the workspace, not in
 * the panel, so the panel's scrolling neither clips its 4 px nor carries it away. With `own`, the tab has a width of its own:
 * `width` is given each one, within its limits, and the page's stays as it is.
 */
export function splitter(space: HTMLElement, own?: { readonly min: number; readonly max: number; width(px: number): void }): HTMLElement {
  const s = document.createElement('div');
  s.className = 'splitter';
  s.title = TEXT.model.resize;
  s.addEventListener('pointerdown', (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    s.setPointerCapture(e.pointerId);
    s.classList.add('dragging');
    const right = space.getBoundingClientRect().right;
    const move = (m: PointerEvent): void => {
      if (own) return own.width(Math.round(Math.min(own.max, Math.max(own.min, right - m.clientX))));
      // On the page, so the other tabs' right columns match it and the view keeps its size.
      document.documentElement.style.setProperty('--right-width', `${clampPanelWidth(right - m.clientX)}px`);
    };
    const up = (): void => {
      s.classList.remove('dragging');
      s.removeEventListener('pointermove', move);
      s.removeEventListener('pointerup', up);
      s.removeEventListener('pointercancel', up);
    };
    s.addEventListener('pointermove', move);
    s.addEventListener('pointerup', up);
    s.addEventListener('pointercancel', up);
  });
  return s;
}

/**
 * tool.cancel (Esc by default) on every tab, its one handler: View › Stand Here's wait is called off first (`disarm`), then what the
 * view has under way (ViewPane.cancelTool), then the tool open in the page's slot steps back or closes (`closeTool`, true when it did),
 * as Blender's Esc leaves a tool; the loft takes its own in the view.
 */
export function registerToolCancel(r: ActionRegistry, view: { cancelTool(): boolean; userActed(): void }, closeTool: () => boolean, disarm: () => boolean): () => void {
  return r.register('tool.cancel', {
    run: () => {
      if (disarm() || view.cancelTool() || closeTool()) view.userActed();
    },
  });
}

/** Registers the Add menu (Shift+A), in object mode. The answer takes it out. */
export function registerAddMenu(r: ActionRegistry, show: () => void): () => void {
  return r.register('add.menu', { run: () => show() }, 'object');
}

/** Launches surface/cursor placement for a chosen Mod Object, committing a single undo step via `api.addPartOfType('Mesh', ...)`. */
export function startModObjectPlacement(ctx: WorkspaceContext, obj: RegisteredModObject): void {
  closeTool();
  if (ctx.view.edit.on) ctx.view.edit.toggle();
  const host = ctx.session.host;
  const tag = buildModObjectPlacementTag(obj);
  const rawFaces = buildModFallbackFaces(obj.fallback, { sizeFt: obj.default_size_ft });

  const commitAt = (at: readonly [number, number, number], normal: readonly [number, number, number]): void => {
    const offset = obj.placement === 'wall' || obj.placement === 'surface' ? 0.01 : 0;
    const faces = placeModFaces(rawFaces, at, normal, offset);
    const before = new Set(partRows(host.design).map((p) => p.id));
    void commitEditsOrReport(
      host,
      `Add ${obj.name}`,
      [api.addPartOfType('Mesh', { faces }, undefined, { group: tag })],
      ctx.status,
    ).then((failed) => {
      if (failed || ctx.session.host !== host) return;
      const added = partRows(host.design).map((p) => p.id).filter((id) => !before.has(id));
      if (added.length) ctx.selection.set(added);
    });
  };

  if (obj.placement === 'point') {
    commitAt(host.cursor, [0, 0, 1]);
    return;
  }

  ctx.view.clickOnce(`Click on a hull or interior surface to place ${obj.name} (Esc to place at cursor).`, (px) => {
    if (ctx.session.host !== host) return;
    const hit = surfaceHit(ctx.view.scene, ctx.view.viewport.ray(px), ctx.view.shown.snapSkip());
    if (hit) {
      commitAt(hit.point, obj.placement === 'floor' ? [0, 0, 1] : hit.normal);
    } else {
      commitAt(host.cursor, [0, 0, 1]);
    }
  });
}

/** Opens a searchable floating picker of enabled placeable objects from `ModFeatureRegistry`. */
export function openModObjectPicker(ctx: WorkspaceContext, px?: readonly [number, number]): void {
  closeModObjectPicker?.();
  const registry = activeModRegistry();
  const at = px ?? ctx.view.pointer ?? [ctx.view.viewport.cssSize[0] / 2, ctx.view.viewport.cssSize[1] / 2];

  const parent = ctx.view.element;
  const el = document.createElement('div');
  el.className = 'floating-menu fm-scroll';
  el.dataset.role = 'mod-object-picker';
  el.setAttribute('role', 'dialog');
  el.setAttribute('aria-label', 'Add Mod Object');

  const head = document.createElement('div');
  head.className = 'fm-title';
  head.textContent = 'Mod Object…';

  const searchRow = document.createElement('div');
  searchRow.className = 'fm-row';
  const search = document.createElement('input');
  search.type = 'search';
  search.placeholder = 'Search mod objects…';
  search.setAttribute('aria-label', 'Search mod objects');
  searchRow.append(search);

  const list = document.createElement('div');
  el.append(head, searchRow, list);

  const close = (): void => {
    if (closeModObjectPicker !== close) return;
    closeModObjectPicker = null;
    alone();
    window.removeEventListener('pointerdown', away, captureOpts);
    window.removeEventListener('keydown', onKey, captureOpts);
    window.removeEventListener('blur', close);
    el.remove();
  };

  const renderList = (): void => {
    const objs = registry.getObjects();
    const choices = modObjectChoices(objs, search.value);
    list.replaceChildren();
    if (choices.length === 0) {
      const empty = document.createElement('div');
      empty.className = 'fm-note';
      empty.textContent = objs.length === 0
        ? 'No mod objects are enabled. Enable a mod or pack in Mod Manager.'
        : 'No matching mod objects.';
      list.append(empty);
      return;
    }
    for (const c of choices) {
      if (c.heading) {
        const heading = document.createElement('div');
        heading.className = 'fm-note';
        heading.textContent = c.heading;
        list.append(heading);
      }
      const b = document.createElement('button');
      b.type = 'button';
      b.setAttribute('role', 'menuitem');
      b.dataset.id = c.id;
      b.textContent = c.label;
      if (c.tip) b.title = c.tip;
      b.addEventListener('mousedown', (e) => e.preventDefault());
      b.addEventListener('click', () => {
        const picked = registry.getById(c.id);
        close();
        if (picked && 'fallback' in picked) {
          startModObjectPlacement(ctx, picked as RegisteredModObject);
        }
      });
      list.append(b);
    }
  };

  const away = (e: Event): void => {
    if (!el.contains(e.target as Node)) close();
  };
  const onKey = (e: KeyboardEvent): void => {
    if (e.code === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      close();
    }
  };
  const captureOpts = { capture: true };

  search.addEventListener('input', renderList);
  renderList();

  el.style.left = `${Math.round(at[0])}px`;
  el.style.top = `${Math.round(at[1])}px`;
  parent.append(el);
  const [left, top] = menuPlace(at, [el.offsetWidth, el.offsetHeight], [parent.clientWidth, parent.clientHeight]);
  el.style.left = `${Math.round(left)}px`;
  el.style.top = `${Math.round(top)}px`;
  search.focus({ preventScroll: true });

  const alone = openAlone(close);
  closeModObjectPicker = close;
  window.addEventListener('pointerdown', away, captureOpts);
  window.addEventListener('keydown', onKey, captureOpts);
  window.addEventListener('blur', close);

  if (registry.getObjects().length === 0) {
    void registry.refresh().then(() => {
      if (closeModObjectPicker === close) renderList();
    }).catch(() => undefined);
  }
}

/** Opens `ModMotionPanel` in the shared tool slot for the single selected `Mesh`/`Hull` part. */
export function openModMotion(ctx: WorkspaceContext): void {
  ++adds;
  closeTool();
  if (ctx.view.edit.on) ctx.view.edit.toggle();
  const host = ctx.session.host;
  const sel = modMotionSelection(host.design, doorIds(ctx));
  if (!sel.eligible || sel.partId === null) {
    ctx.status(sel.why ?? 'Select a single Mesh or Hull part.', 'problem');
    return;
  }
  let motionPanel: ModMotionPanel | null = null;
  motionPanel = new ModMotionPanel({
    ctx,
    partId: sel.partId,
    registry: activeModRegistry(),
    playback: modMotionPlayback,
    close: () => {
      ctx.slot.closeOf(motionPanel);
    },
  });
  const mode = ctx.view.edit;
  fillSlot(ctx, 'modMotion', motionPanel, (close) => [
    mode.onChange(() => {
      if (mode.on) close();
    }),
  ]);
}

/** Toggles live mod motion playback via `ModOverlays.setPlayActive`. */
export function playModMotion(ctx?: WorkspaceContext): boolean {
  const next = modMotionPlayback ? !modMotionPlayback.isPlayActive() : !localModMotionPlaying;
  localModMotionPlaying = next;
  modMotionPlayback?.setPlayActive(next);
  ctx?.status(next ? 'Mod motion playback started.' : 'Mod motion playback stopped.', 'note');
  return next;
}

/** Removes the `#osm1-anim-...` tag from the selected `Mesh`/`Hull` part as one undo step. */
export function removeModMotion(ctx: WorkspaceContext): void {
  const host = ctx.session.host;
  const sel = modMotionSelection(host.design, doorIds(ctx));
  if (!sel.eligible || sel.partId === null || !sel.hasAnim) {
    ctx.status(sel.why ?? 'Selected part has no motion tag.', 'problem');
    return;
  }
  const row = rowOf(host.design, sel.partId);
  if (!row) return;
  const next = removeBehaviorTag(row.group, 'anim', activeModRegistry());
  if (next === row.group) return;
  void commitEditsOrReport(host, 'Remove Mod Motion', [api.setPartGroup(sel.partId, next || null)], ctx.status);
}

/** Returns the `Mod Motion` section choices for the `Moving Parts` menu. */
export function modMotionChoicesFor(ctx: WorkspaceContext): MenuChoice<ModMotionMenuId>[] {
  const sel = modMotionSelection(ctx.session.host.design, doorIds(ctx));
  const playing = modMotionPlayback ? modMotionPlayback.isPlayActive() : localModMotionPlaying;
  return modMotionMenuChoices(sel, playing);
}

/** Dispatches a `Mod Motion` menu action by id. */
export function runModMotionMenuChoice(ctx: WorkspaceContext, id: ModMotionMenuId): void {
  switch (id) {
    case 'modMotion.add':
    case 'modMotion.edit':
      openModMotion(ctx);
      break;
    case 'modMotion.play':
      playModMotion(ctx);
      break;
    case 'modMotion.remove':
      removeModMotion(ctx);
      break;
  }
}

/** Opens a floating `Moving Parts` menu including Door, Landing Gear, Turret, and `Mod Motion` sections. */
export function openMovingPartsModMotionMenu(ctx: WorkspaceContext, px?: readonly [number, number]): void {
  const at = px ?? ctx.view.pointer ?? [ctx.view.viewport.cssSize[0] / 2, ctx.view.viewport.cssSize[1] / 2];
  const ids = doorIds(ctx);
  const baseRows = movingPartRows({
    mode: ctx.view.mode,
    parts: ids.length,
    picked: ctx.view.edit.selection?.picked.length ?? 0,
    linked: false,
    door: doorSelection(ctx.session.host.design, ctx.session.host.companion, ids).kind,
    gear: gearPick().kind,
    turret: turretPick().kind,
  });
  const baseChoices: MenuChoice[] = [];
  let pendingHeading: string | undefined;
  let pendingSeparator = false;
  for (const r of baseRows) {
    if (r === 'line') {
      pendingSeparator = true;
      continue;
    }
    if ('heading' in r) {
      pendingHeading = r.heading;
      pendingSeparator = baseChoices.length > 0;
      continue;
    }
    baseChoices.push({
      id: r.action,
      label: r.label,
      enabled: r.enabled,
      ...(pendingHeading ? { heading: pendingHeading } : {}),
      ...(pendingSeparator ? { separator: true } : {}),
      ...(r.checked ? { current: true } : {}),
    });
    pendingHeading = undefined;
    pendingSeparator = false;
  }
  const choices: MenuChoice[] = [...baseChoices, ...modMotionChoicesFor(ctx)];
  modMotionMenu.show(ctx.view.element, at, TEXT.menu.movingParts, choices, (c) => {
    if (c.id.startsWith('modMotion.')) {
      runModMotionMenuChoice(ctx, c.id as ModMotionMenuId);
      return;
    }
    void ctx.actions.run(c.id as Parameters<typeof ctx.actions.run>[0], ctx.view.mode);
  });
}

/** Shift+A: the Add menu at the pointer. */
function openAddMenu(ctx: WorkspaceContext): void {
  const px = ctx.view.pointer ?? [ctx.view.viewport.cssSize[0] / 2, ctx.view.viewport.cssSize[1] / 2];
  // Blender's Add menu: the shapes, then Loft, Kit Piece, Prop, Furniture, Mod Object…, and As Mesh.
  const choices: MenuChoice[] = [];
  for (const e of ADD_ENTRIES) {
    const can = ctx.actions.available(e.action, ctx.view.mode);
    // Insert `Mod Object…` directly below `Furniture` and above `As Mesh`.
    if (e.action === 'add.asMesh') {
      choices.push({
        id: 'add.modObject',
        label: 'Mod Object…',
        enabled: true,
        tip: 'Place an object from enabled mods or packs',
      });
    }
    // The tick on "as Mesh (detail)" shows the part type the next shapes are added as.
    choices.push({
      id: e.action,
      label: TEXT.actions[e.action],
      enabled: can === true,
      ...(typeof can === 'string' ? { why: can } : {}),
      separator: e.action === 'tool.loft' || e.action === 'add.asMesh',
      ...(e.action === 'add.asMesh' && asMeshNow(ctx.session.host) ? { current: true } : {}),
    });
  }
  addMenu.show(ctx.view.element, px, TEXT.menu.add, choices, (c) => {
    if (c.id === 'add.modObject') {
      openModObjectPicker(ctx, px);
      return;
    }
    void ctx.actions.run(c.id as Parameters<typeof ctx.actions.run>[0], ctx.view.mode);
  });
}

export const modelWorkspace: Workspace = {
  id: 'model',
  title: TEXT.page.modelTab,
  mount(el, ctx) {
    modelWorkspace.unmount();
    const space = div('modelspace');
    // First, as it makes the door's preview, which the Item panel shows.
    const centre = viewFrame(ctx, 'model');

    const right = document.createElement('aside');
    right.id = 'model-right';
    const title = document.createElement('div');
    title.className = 'ph';
    title.textContent = TEXT.model.properties;
    const parts = group('parts', TEXT.outliner.group);
    const form = group('form', TEXT.model.form.card.title);
    const body = group('body', TEXT.model.body.card.title);
    const item = group('item', TEXT.model.item);
    const references = group('references', TEXT.model.references);
    const sketches = group('sketches', TEXT.sketch.group);
    // The Door group's Edit Motion… button asks the registry, so it is grayed with the reason the menu and F3 give.
    const editMotion = { run: () => void ctx.actions.run('door.editMotion', ctx.view.mode), available: () => ctx.actions.available('door.editMotion', ctx.view.mode) ?? TEXT.door.editNeedsDoor };
    const editGear = { run: () => void ctx.actions.run('gear.editMotion', ctx.view.mode), available: () => ctx.actions.available('gear.editMotion', ctx.view.mode) ?? TEXT.gear.needsGear };
    // The Stored row stores a state as one step, a lift's door's too.
    const store = { run: (state: number) => storeState(ctx, preview?.id ?? null, state), available: () => true as const };
    const onConvertToLoft = (part: number): void => {
      ctx.selection.set([part]);
      formTools(ctx).open();
    };
    const play = rowsPlay(ctx);
    panel = new ItemPanel(ctx, preview ? { preview, play, editMotion, editGear, store, onConvertToLoft } : { onConvertToLoft });
    item.body.append(panel.element);
    // Its group is there only while a picked part has a form.
    formCard = new FormCard(ctx, (on) => void (form.el.hidden = !on));
    form.body.append(formCard.element);
    // And this one while something is picked in edit mode, or while extracting faces in the Edit panel.
    let bodyCardShown = false;
    let panelExtractShown = false;
    const syncBodyGroup = (): void => {
      body.el.hidden = !(bodyCardShown || panelExtractShown);
    };
    bodyCard = new BodyCard(ctx, (on) => {
      bodyCardShown = on;
      syncBodyGroup();
    });
    const extractInPanel = createExtractFaceButton(ctx, 'body-extract-btn', (shown) => {
      panelExtractShown = shown;
      syncBodyGroup();
    });
    panelExtract = extractInPanel;
    const extractWrap = document.createElement('div');
    extractWrap.className = 'body-card';
    extractWrap.append(extractInPanel.element);
    body.body.append(bodyCard.element, extractWrap);
    refsPanel = new ReferencesPanel(ctx);
    references.body.append(refsPanel.element);
    // Its group is there only while the design has sketches, and starts closed.
    sketchPanel = new SketchesPanel(ctx, (are) => void (sketches.el.hidden = !are));
    sketches.body.append(sketchPanel.element);
    const roomListNow: { rows: readonly RoomListRow[]; selected: readonly RoomId[] } = { rows: [], selected: [] };
    let syncingRoomSel = false;
    const roomFollower = new Follower<'rooms'>({
      host: () => ctx.session.host,
      ask: () => ({ kind: 'rooms' }),
      got: (view) => {
        roomListNow.rows = view.rooms;
        const live = new Set(view.rooms.map((r) => r.id));
        roomListNow.selected = roomListNow.selected.filter((id) => live.has(id));
        sol.update();
      },
    });
    const deleteSelectedRooms = (roomIds: readonly RoomId[]): void => {
      void (async () => {
        const lockedWhy = roomsLocked(ctx.session.host.companion);
        if (lockedWhy !== null) {
          ctx.status(lockedWhy, 'warning');
          return;
        }
        const deletable = roomIds.filter((id) => !isFound(id));
        if (!deletable.length) {
          if (ctx.selection.ids.length > 0) {
            deleteParts(ctx.session.host, ctx.selection, ctx.status, ctx.view.shown.watchLeft(ctx.selection.whole));
          }
          roomListNow.selected = [];
          return;
        }
        const targets = deletable.map((id) => roomListNow.rows.find((r) => r.id === id)).filter((r): r is RoomListRow => r !== undefined);
        const askKeep = targets.some((r) => r.hasInnerWalls || r.hasCustomParts);
        let parts: boolean | undefined;
        if (askKeep) {
          const t = TEXT.interior.deleteRooms;
          const pick = await window.drydock.ask({
            message: t.askKeepMeshes(targets.length),
            buttons: [t.deleteRoomAndParts, t.deleteRoomOnlyKeepMeshes, t.cancel],
            cancelId: 2,
          });
          if (pick === 2) return;
          parts = pick === 0;
        }
        const edits = deletable.map((id) => api.removeRoom(roomRefOf(id), parts === undefined ? undefined : { parts }));
        await commitEditsOrReport(ctx.session.host, TEXT.interior.label.delete(deletable.length), edits, ctx.status);
        roomListNow.selected = [];
      })();
    };
    const pickRange = (fromId: number | null, toId: number): readonly number[] => {
      const ids = sol.visiblePartIds();
      const to = ids.indexOf(toId);
      if (to === -1) return [toId];
      const from = fromId === null ? -1 : ids.indexOf(fromId);
      if (from === -1) return [toId];
      const [lo, hi] = from <= to ? [from, to] : [to, from];
      return ids.slice(lo, hi + 1);
    };
    const sol = new SceneOutliner({
      mode: 'model',
      host: () => ctx.session.host,
      rooms: () => roomListNow.rows,
      parts: () => scenePartsOf(ctx.session.host),
      selectedParts: () => ctx.selection.ids,
      selectedRooms: () => roomListNow.selected,
      activePart: () => ctx.selection.active,
      activeRoom: () => roomListNow.selected.at(-1) ?? null,
      units: () => ctx.units(),
      lockedMessage: () => roomsLocked(ctx.session.host.companion),
      canUseKeys: () => !ctx.view.busy(),
      showGameParts: () => ctx.gameParts?.shown() ?? false,
      onToggleGameParts: () => ctx.gameParts?.set(!(ctx.gameParts?.shown() ?? false)),
      onPickPart: (id, mods) => {
        const partsNow = scenePartsOf(ctx.session.host);
        const byId = new Map(partsNow.map((p) => [p.id, p]));
        const info = byId.get(id);
        if (info?.hidden) {
          ctx.status(TEXT.outliner.cantSelectHidden, 'warning');
          return;
        }
        if (info?.locked) {
          ctx.status(TEXT.outliner.cantSelectLocked, 'warning');
          return;
        }
        roomListNow.selected = [];
        if (ctx.view.edit.on && ctx.view.edit.part !== null) {
          const action = editModeClick(ctx.session.host.design, ctx.view.edit.part, id);
          if (action === 'switch') {
            ctx.view.edit.toggle();
            ctx.selection.set([id], true);
            if (!ctx.view.edit.on) ctx.view.edit.toggle();
            return;
          }
          if (action === 'leave') ctx.view.edit.toggle();
          else return;
        }
        if (mods.shift) {
          const range = pickRange(ctx.selection.active, id).filter((pid) => {
            const p = byId.get(pid);
            return p !== undefined && !p.hidden && !p.locked;
          });
          if (range.length === 0) return;
          const next = mods.ctrl ? [...new Set([...ctx.selection.ids, ...range])] : range;
          ctx.selection.set(next, true);
        } else if (mods.ctrl) {
          const cur = new Set(ctx.selection.ids);
          if (cur.has(id)) cur.delete(id);
          else cur.add(id);
          ctx.selection.set([...cur], true);
        } else {
          ctx.selection.set([id], true);
        }
      },
      onPickGroup: (_groupKey, memberIds, mods) => {
        const byId = new Map(scenePartsOf(ctx.session.host).map((p) => [p.id, p]));
        const selectable = memberIds.filter((id) => {
          const p = byId.get(id);
          return p !== undefined && !p.hidden && !p.locked;
        });
        if (!selectable.length) {
          const existing = memberIds.map((id) => byId.get(id)).filter((p): p is NonNullable<typeof p> => p !== undefined);
          if (existing.some((p) => p.hidden)) ctx.status(TEXT.outliner.cantSelectHidden, 'warning');
          else if (existing.some((p) => p.locked)) ctx.status(TEXT.outliner.cantSelectLocked, 'warning');
          return;
        }
        if (ctx.view.edit.on) ctx.view.edit.toggle();
        roomListNow.selected = [];
        if (mods.ctrl) {
          const cur = new Set(ctx.selection.ids);
          const allSelected = selectable.every((id) => cur.has(id));
          if (allSelected) {
            for (const id of selectable) cur.delete(id);
          } else {
            for (const id of selectable) cur.add(id);
          }
          ctx.selection.set([...cur], true);
        } else {
          ctx.selection.set(selectable, true);
        }
      },
      onPickRoom: (roomId, mods) => {
        if (mods.ctrl || mods.shift) {
          const cur = new Set(roomListNow.selected);
          if (cur.has(roomId)) cur.delete(roomId);
          else cur.add(roomId);
          roomListNow.selected = [...cur];
        } else {
          roomListNow.selected = [roomId];
        }
        const byId = new Map(scenePartsOf(ctx.session.host).map((p) => [p.id, p]));
        const union = new Set<number>();
        for (const rid of roomListNow.selected) {
          const row = roomListNow.rows.find((r) => r.id === rid);
          if (!row) continue;
          for (const pid of row.own) {
            const p = byId.get(pid);
            if (p && !p.hidden && !p.locked && api.getPart(ctx.session.host.design, pid) !== null) {
              union.add(pid);
            }
          }
        }
        syncingRoomSel = true;
        try {
          ctx.selection.set([...union], true);
        } finally {
          syncingRoomSel = false;
        }
        sol.refreshSelection();
      },
      onPickRoomGroup: (_groupKey, roomIds, mods) => {
        if (!roomIds.length) return;
        const add = mods.ctrl || mods.shift;
        if (!add) {
          roomListNow.selected = [...roomIds];
        } else {
          const cur = new Set(roomListNow.selected);
          if (roomIds.every((id) => cur.has(id))) {
            for (const id of roomIds) cur.delete(id);
          } else {
            for (const id of roomIds) cur.add(id);
          }
          roomListNow.selected = [...cur];
        }
        const byId = new Map(scenePartsOf(ctx.session.host).map((p) => [p.id, p]));
        const union = new Set<number>();
        for (const rid of roomListNow.selected) {
          const row = roomListNow.rows.find((r) => r.id === rid);
          if (!row) continue;
          for (const pid of row.own) {
            const p = byId.get(pid);
            if (p && !p.hidden && !p.locked && api.getPart(ctx.session.host.design, pid) !== null) {
              union.add(pid);
            }
          }
        }
        syncingRoomSel = true;
        try {
          ctx.selection.set([...union], true);
        } finally {
          syncingRoomSel = false;
        }
        sol.refreshSelection();
      },
      onDeleteRoom: deleteSelectedRooms,
      onDropPartToRoom: (partIds, roomId) => {
        const label = roomId === null ? TEXT.interior.roomPart.removeFromRoom : TEXT.interior.roomPart.moveToRoom(roomListNow.rows.find((r) => r.id === roomId)?.name ?? null);
        void commitEditsOrReport(ctx.session.host, label, [api.setPartRoom(partIds, roomId === null ? null : roomRefOf(roomId))], ctx.status);
      },
      onDropPartToGroup: (partIds, groupKey) => {
        if (!partIds.length) return;
        const host = ctx.session.host;
        if (groupKey !== null) {
          void commitEditsOrReport(host, TEXT.things.groupStep, [api.setGroup(groupKey, { add: partIds })], ctx.status);
          return;
        }
        const idSet = new Set(partIds);
        const edits: api.Edit[] = [];
        for (const [k, g] of Object.entries(host.companion.groups ?? {})) {
          const remove = g.parts.filter((id) => idSet.has(id));
          if (remove.length > 0) edits.push(api.setGroup(k, { remove }));
        }
        if (edits.length > 0) {
          void commitEditsOrReport(host, TEXT.things.ungroupStep, edits, ctx.status);
        }
      },
      onSyncRoomGroups: (roomId) => {
        const label = TEXT.interior.roomPart.syncGroups(roomListNow.rows.find((r) => r.id === roomId)?.name ?? null);
        void commitEditsOrReport(ctx.session.host, label, [api.syncRoomGroups(roomRefOf(roomId))], ctx.status);
      },
      onToggleFlag: (ids, flag, on) => {
        if (ids.length > 0) ctx.view.shown.flagAll(ids, flag, on);
      },
      onRenamePart: (id, name) => {
        const trimmed = name.trim();
        ctx.session.host.companionEdit(api.setPartName(id, trimmed === '' ? null : trimmed)).catch((err: unknown) => {
          reportRefusal(err, ctx.status);
        });
      },
      onRenameGroup: (groupKey, name) => {
        const trimmed = name.trim();
        if (!trimmed) return;
        void commitEditsOrReport(ctx.session.host, TEXT.things.renameStep, [api.setGroup(groupKey, { name: trimmed })], ctx.status);
      },
      onGroup: () => void ctx.actions.run('object.group', ctx.view.mode),
      onUngroup: () => void ctx.actions.run('object.ungroup', ctx.view.mode),
      canGroup: () => (ctx.view.edit.on ? TEXT.outliner.groupDisabledEdit : (ctx.actions.available('object.group', ctx.view.mode) ?? TEXT.outliner.groupDisabledEdit)),
      canUngroup: () => (ctx.view.edit.on ? TEXT.outliner.groupDisabledEdit : (ctx.actions.available('object.ungroup', ctx.view.mode) ?? TEXT.outliner.groupDisabledEdit)),
      onStatus: (msg) => ctx.status(msg, 'warning'),
      registry: () => ctx.modRegistry ?? activeModRegistry(),
      requestOwned: (roomId) => requestRoomOwned(ctx.session.host, roomId),
    });
    let boundHost = ctx.session.host;
    let offHost = boundHost.onChange(() => {
      roomFollower.changed();
      sol.update();
    });
    const offSession = ctx.session.onState(() => {
      if (ctx.session.host !== boundHost) {
        offHost();
        boundHost = ctx.session.host;
        offHost = boundHost.onChange(() => {
          roomFollower.changed();
          sol.update();
        });
        roomFollower.changed();
        sol.update();
      }
    });
    const offDelete = ctx.actions.register('object.delete', {
      available: () => (roomListNow.selected.length || ctx.selection.ids.length ? true : TEXT.menu.needsParts),
      run: () => {
        if (roomListNow.selected.length > 0) {
          deleteSelectedRooms(roomListNow.selected);
          return;
        }
        if (!ctx.selection.ids.length) {
          ctx.status(TEXT.menu.needsParts, 'problem');
          return;
        }
        deleteParts(ctx.session.host, ctx.selection, ctx.status, ctx.view.shown.watchLeft(ctx.selection.whole));
      },
    }, 'object');
    const offSel = ctx.selection.onChange(() => {
      if (!syncingRoomSel && roomListNow.selected.length > 0) roomListNow.selected = [];
      sol.refreshSelection();
    });
    const offEdit = ctx.view.edit.onChange(() => sol.syncActions());
    const offActions = ctx.actions.onChange(() => sol.syncActions());
    const offUnits = ctx.view.onUnits(() => sol.update());
    const offGame = ctx.gameParts?.onChange(() => sol.update()) ?? (() => undefined);
    roomFollower.changed();
    outliner = {
      element: sol.element,
      dispose: () => {
        roomFollower.stop();
        offDelete();
        offSession();
        offHost();
        offSel();
        offEdit();
        offActions();
        offUnits();
        offGame();
        sol.dispose();
      },
    };
    parts.body.append(outliner.element);
    right.append(title, parts.el, body.el, form.el, item.el, references.el, sketches.el);

    ctx.slot.place(right);
    space.append(centre, right, splitter(space));
    el.append(space);
    followDoor(false);
  },
  unmount() {
    addMenu.close();
    closeModObjectPicker?.();
    modMotionMenu.close();
    panel?.dispose();
    panel = null;
    formCard?.dispose();
    formCard = null;
    bodyCard?.dispose();
    bodyCard = null;
    panelExtract?.dispose();
    panelExtract = null;
    refsPanel?.dispose();
    refsPanel = null;
    sketchPanel?.dispose();
    sketchPanel = null;
    outliner?.dispose();
    outliner = null;
  },
};

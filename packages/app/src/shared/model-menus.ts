// SPDX-License-Identifier: MIT
// The lists of the menus that depend on the design: Object (object mode) or Mesh (edit mode), Tools, Select, Moving
// Parts, Interior and UV. One table feeds both places a menu is drawn: main builds the app menu from it (menu.ts) with
// the state the window's page sends, and the page opens the same entries at the pointer on a right click
// (contextEntries, renderer/view/context-menu.ts). Nothing here touches Electron or the DOM.
//
// Prior art: Blender's header menus (Select, Object, Mesh, UV) and its Object and Mesh context menus.
import { hullToolsOf } from './hull-tool-list';
import { offered } from './detail-tools';
import { DOOR_ENTRIES, type DoorSelection } from './door-menu';
import { GEAR_ENTRIES, type GearSelection } from './gear-menu';
import { TURRET_ENTRIES, type TurretSelection } from './turret-menu';
import { hullToolKey, type ActionId, type Binding } from './keys';
import { INTERIOR_ENTRIES, interiorMeets, type InteriorEntry, type InteriorMenuState } from './interior-menu';
import { NO_PROPS, placedPropWhy, type PropMenuState } from './prop-menu';
import { TEXT } from './text';

/** What the menus depend on, for one window. `mode` null: the page hasn't said, so the menus that need it don't show. */
export interface ModelMenuState {
  mode: 'object' | 'edit' | null;
  /** How many parts are selected. */
  parts: number;
  /** How many points, edges or faces are picked in edit mode. */
  picked: number;
  /** Whether the selection holds a linked duplicate. */
  linked: boolean;
  /** What the selection is to the Door menu (door-menu.ts); left out, read as 'none'. */
  door?: DoorSelection;
  /** What the selection is to the Gear menu (gear-menu.ts); left out, read as 'none'. */
  gear?: GearSelection;
  /** What the selection is to the Turret menu (turret-menu.ts); left out, read as 'none'. */
  turret?: TurretSelection;
  /**
   * The prop menu state (shared/prop-menu.ts propMenuState): what the selection and the window are to Object › Prop,
   * Duplicate Linked, Add › Prop and File › Prop Library, whole: main keeps it whole or not at all (ipc-handlers.ts).
   * Left out, every field reads as false.
   */
  props?: PropMenuState;
  /** Whether the next shapes are added as Mesh (Add › As Mesh (detail)'s tick); left out, false. */
  asMesh?: boolean;
  /** The Interior tab's state while it shows; left out, the Interior menu is grayed. */
  interior?: InteriorMenuState;
}

/** What a menu entry needs to act (MenuEntry's `needs`). */
type Needs = 'parts' | 'twoParts' | 'picked' | 'linked' | PropLibraryNeeds | 'placed' | 'overridden' | 'unmixedParts';
/** Object › Prop's library entries' needs: what the prop menu state says of each (canMake, canUpdate, canDissolve). */
type PropLibraryNeeds = 'propMake' | 'propUpdate' | 'propDissolve';
const PROP_LIBRARY_FIELD = { propMake: 'canMake', propUpdate: 'canUpdate', propDissolve: 'canDissolve' } as const;
const isPropLibrary = (needs: Needs): needs is PropLibraryNeeds => Object.hasOwn(PROP_LIBRARY_FIELD, needs);

export type MenuEntry =
  | {
      kind: 'action';
      action: ActionId;
      label: string;
      /**
       * What must be there for the entry to act; null: nothing. 'twoParts': two or more parts selected (Join; the page
       * grays it further by joinPlan, with the reason, where main can't see the parts). 'propMake', 'propUpdate',
       * 'propDissolve': the prop menu state says that Object › Prop entry can run (the page's propLibraryWhy, which its
       * action and F3 ask too; the right-click menu shows their reason).
       * 'placed': a part of a placed prop selected (Make Local); 'overridden': and something of it to revert (Revert
       * Overrides); 'unmixedParts': parts selected, not placed-prop parts with others (Duplicate Linked).
       */
      needs: Needs | null;
      /** The entry opens a floating menu of its own, and its label ends in "…". */
      opensMenu: boolean;
      /**
       * The app menu's submenu it sits in (Object › Show/Hide): the entries in a row with the same one go in it there.
       * The right-click menu lists them in place.
       */
      submenu?: string;
      /** The app menu has it in Select (selectRows), not here; the right-click menu keeps it. */
      inSelect?: true;
    }
  | { kind: 'separator' }
  /** The hull tools for this mode (HULL_TOOL_LIST): the app menu's Tools, and on a right click an entry leading to their list. */
  | { kind: 'hullTools'; mode: 'object' | 'edit' };

/** A hull tool in the menus: `hull.<op>`, the tool's name, and its key when it has one (hullToolKey). */
export type HullToolEntry = { action: ActionId; label: string; key?: { accelerator: string; shown: string } };

/** An entry as menuEntries gives it: the hull tools come with their label and their list (HullToolEntry). */
export type ShownEntry = (
  | Exclude<MenuEntry, { kind: 'hullTools' }>
  | (Extract<MenuEntry, { kind: 'hullTools' }> & { label: string; tools: readonly HullToolEntry[] })
) & { enabled: boolean; why?: string };

/**
 * Object › 3D Cursor and Mesh › 3D Cursor, as Blender's Snap menu (Shift+S). Cursor to Selected and Selection to
 * Cursor need selected parts (`needs` 'parts') in object mode, or a pick ('picked') in edit mode.
 */
function snapEntries(needs: 'parts' | 'picked'): MenuEntry[] {
  return [
    { kind: 'separator' },
    { kind: 'action', action: 'cursor.toSelected', label: TEXT.cursor.toSelected, needs, opensMenu: false, submenu: TEXT.cursor.snap },
    { kind: 'action', action: 'cursor.toOrigin', label: TEXT.cursor.toOrigin, needs: null, opensMenu: false, submenu: TEXT.cursor.snap },
    { kind: 'action', action: 'cursor.toGrid', label: TEXT.cursor.toGrid, needs: null, opensMenu: false, submenu: TEXT.cursor.snap },
    { kind: 'action', action: 'selection.toCursor', label: TEXT.cursor.selectionToCursor, needs, opensMenu: false, submenu: TEXT.cursor.snap },
    // Where Shift+right-click puts it, asked for from a menu: at the click that opened the right-click menu, else at the next one.
    { kind: 'action', action: 'cursor.place', label: TEXT.frame.placeCursor, needs: null, opensMenu: false, submenu: TEXT.cursor.snap },
  ];
}

export const MODEL_MENUS: { readonly object: readonly MenuEntry[]; readonly edit: readonly MenuEntry[] } = Object.freeze({
  object: Object.freeze<MenuEntry[]>([
    { kind: 'action', action: 'object.duplicate', label: TEXT.menu.objectDuplicate, needs: 'parts', opensMenu: false },
    { kind: 'action', action: 'object.duplicateLinked', label: TEXT.menu.objectDuplicateLinked, needs: 'unmixedParts', opensMenu: false },
    { kind: 'action', action: 'object.mirrorTwin', label: TEXT.menu.objectMirrorTwin, needs: 'parts', opensMenu: false },
    { kind: 'action', action: 'object.join', label: TEXT.menu.objectJoin, needs: 'twoParts', opensMenu: false },
    { kind: 'action', action: 'object.separateLoose', label: TEXT.menu.objectSeparateLoose, needs: 'parts', opensMenu: false },
    { kind: 'action', action: 'object.joinFlat', label: TEXT.menu.joinFlatFaces, needs: 'parts', opensMenu: false },
    { kind: 'action', action: 'object.unlink', label: TEXT.menu.objectUnlink, needs: 'linked', opensMenu: false },
    // Blender's Object › Shade Auto Smooth: by an angle, over whole parts.
    { kind: 'action', action: 'hull.smoothParts', label: `${TEXT.hullTools.smoothParts}…`, needs: 'parts', opensMenu: true, submenu: TEXT.menu.shading },
    { kind: 'separator' },
    // Whether the selection is a group already, or has panel lines, only the page knows: its right-click menu grays them with the reason.
    { kind: 'action', action: 'object.group', label: `${TEXT.actions['object.group']}…`, needs: 'parts', opensMenu: true },
    { kind: 'action', action: 'object.ungroup', label: TEXT.actions['object.ungroup'], needs: 'parts', opensMenu: false },
    { kind: 'action', action: 'select.panelLines', label: TEXT.actions['select.panelLines'], needs: 'parts', opensMenu: false, submenu: TEXT.things.linesMenu },
    { kind: 'action', action: 'object.detachLines', label: TEXT.actions['object.detachLines'], needs: 'parts', opensMenu: false, submenu: TEXT.things.linesMenu },
    { kind: 'action', action: 'object.attachLines', label: TEXT.actions['object.attachLines'], needs: 'parts', opensMenu: false, submenu: TEXT.things.linesMenu },
    { kind: 'separator' },
    { kind: 'action', action: 'object.hide', label: TEXT.menu.hideSelected, needs: 'parts', opensMenu: false, submenu: TEXT.menu.showHide },
    { kind: 'action', action: 'object.hideUnselected', label: TEXT.menu.hideUnselected, needs: null, opensMenu: false, submenu: TEXT.menu.showHide },
    { kind: 'action', action: 'object.showHidden', label: TEXT.menu.showHidden, needs: null, opensMenu: false, submenu: TEXT.menu.showHide },
    { kind: 'action', action: 'object.lock', label: TEXT.menu.lockSelected, needs: 'parts', opensMenu: false, submenu: TEXT.menu.showHide },
    { kind: 'action', action: 'object.unlockAll', label: TEXT.menu.unlockAll, needs: null, opensMenu: false, submenu: TEXT.menu.showHide },
    ...snapEntries('parts'),
    // Object › Prop, as Blender's Object › Collection and its Library Override menu: a placed prop's link cut or its
    // overrides reverted; in a prop library, a prop made, redefined or dissolved.
    { kind: 'separator' },
    { kind: 'action', action: 'prop.makeLocal', label: TEXT.actions['prop.makeLocal'], needs: 'placed', opensMenu: false, submenu: TEXT.menu.prop },
    { kind: 'action', action: 'prop.revert', label: TEXT.actions['prop.revert'], needs: 'overridden', opensMenu: false, submenu: TEXT.menu.prop },
    { kind: 'action', action: 'prop.make', label: TEXT.actions['prop.make'], needs: 'propMake', opensMenu: false, submenu: TEXT.menu.prop },
    { kind: 'action', action: 'prop.update', label: TEXT.actions['prop.update'], needs: 'propUpdate', opensMenu: false, submenu: TEXT.menu.prop },
    { kind: 'action', action: 'prop.dissolve', label: TEXT.actions['prop.dissolve'], needs: 'propDissolve', opensMenu: false, submenu: TEXT.menu.prop },
    { kind: 'separator' },
    { kind: 'action', action: 'object.delete', label: TEXT.menu.objectDelete, needs: 'parts', opensMenu: false },
    { kind: 'separator' },
    { kind: 'hullTools', mode: 'object' },
  ]),
  edit: Object.freeze<MenuEntry[]>([
    { kind: 'action', action: 'mesh.delete', label: TEXT.menu.meshDelete, needs: 'picked', opensMenu: true },
    { kind: 'action', action: 'mesh.merge', label: TEXT.menu.meshMerge, needs: 'picked', opensMenu: true },
    { kind: 'action', action: 'mesh.dissolve', label: TEXT.menu.meshDissolve, needs: 'picked', opensMenu: true },
    // Faces on hulls: the picked ones made one face, or every flat area of the edited part.
    { kind: 'action', action: 'mesh.joinFaces', label: TEXT.menu.joinFaces, needs: 'picked', opensMenu: false },
    { kind: 'action', action: 'mesh.joinFlat', label: TEXT.menu.joinFlatFaces, needs: null, opensMenu: false },
    // The lines inside faces, drawn or not.
    { kind: 'action', action: 'mesh.showTriangles', label: TEXT.actions['mesh.showTriangles'], needs: null, opensMenu: false },
    // P's menu: By Loose Parts needs no pick, so the entry needs none; its Selection entry grays with nothing picked.
    { kind: 'action', action: 'mesh.separate', label: TEXT.menu.meshSeparate, needs: null, opensMenu: true },
    // E: the picked edges grow a strip that follows the pointer (faces picked: Push-pull opens).
    { kind: 'action', action: 'mesh.extrude', label: TEXT.menu.meshExtrude, needs: 'picked', opensMenu: false },
    // G twice or Shift+V: the pick slides along the edges and faces beside it.
    { kind: 'action', action: 'mesh.slide', label: TEXT.actions['mesh.slide'], needs: 'picked', opensMenu: false },
    // Ctrl+Numpad + and -: grow or shrink the pick by one ring.
    { kind: 'action', action: 'select.more', label: TEXT.menu.selectMore, needs: 'picked', opensMenu: false, inSelect: true },
    { kind: 'action', action: 'select.less', label: TEXT.menu.selectLess, needs: 'picked', opensMenu: false, inSelect: true },
    { kind: 'separator' },
    { kind: 'action', action: 'mesh.hide', label: TEXT.menu.hideSelected, needs: 'picked', opensMenu: false, submenu: TEXT.menu.showHide },
    { kind: 'action', action: 'mesh.hideUnpicked', label: TEXT.menu.hideUnselected, needs: null, opensMenu: false, submenu: TEXT.menu.showHide },
    { kind: 'action', action: 'mesh.showHidden', label: TEXT.menu.showHidden, needs: null, opensMenu: false, submenu: TEXT.menu.showHide },
    // What points, lines and areas are, as the column's group Shape has them.
    ...(['body.runsOn', 'body.corner', 'body.straight', 'body.curved', 'body.soft', 'body.hard', 'body.flat', 'body.oneWay', 'body.smooth', 'body.turnDiagonal'] as const).map((action): MenuEntry => {
      // One Way asks which way.
      const asks = action === 'body.oneWay';
      return { kind: 'action', action, label: asks ? TEXT.model.body.card.oneWayMenu : TEXT.actions[action], needs: 'picked', opensMenu: asks, submenu: TEXT.menu.bodyShape };
    }),
    // Smoothing by hand: Blender has the first two in its Face menu and the others in its Edge menu.
    ...(['mesh.shadeSmooth', 'mesh.shadeFlat', 'mesh.markSharp', 'mesh.clearSharp'] as const).map((action): MenuEntry => ({ kind: 'action', action, label: TEXT.actions[action], needs: 'picked', opensMenu: false, submenu: TEXT.menu.shading })),
    // The whole edited part by an angle, so it needs nothing picked.
    { kind: 'action', action: 'hull.smoothParts', label: `${TEXT.hullTools.smoothParts}…`, needs: null, opensMenu: true, submenu: TEXT.menu.shading },
    ...snapEntries('picked'),
    { kind: 'separator' },
    { kind: 'hullTools', mode: 'edit' },
  ]),
});

const WHY: Record<Exclude<Needs, PropLibraryNeeds | 'placed' | 'overridden' | 'unmixedParts'>, string> = {
  parts: TEXT.menu.needsParts,
  twoParts: TEXT.join.needsTwo,
  picked: TEXT.edit.nothingPicked,
  linked: TEXT.menu.needsLinked,
};

/**
 * Why state `s` lacks what `needs` asks for: a Prop entry outside a library or with nothing selected says so (other
 * reasons name parts, which only the page knows: its right-click menu shows the action's), Make Local and Revert
 * Overrides as prop-menu.ts says, Duplicate Linked of mixed parts why it can't, else what it needs.
 */
function why(s: ModelMenuState, needs: Needs): string | undefined {
  if (needs === 'placed' || needs === 'overridden') return placedPropWhy(s.props ?? NO_PROPS, needs) as string;
  if (needs === 'unmixedParts') return s.parts > 0 ? TEXT.props.mixedDuplicate : TEXT.menu.needsParts;
  if (!isPropLibrary(needs)) return WHY[needs];
  if (!s.props?.library) return TEXT.props.notLibrary;
  return s.parts === 0 ? TEXT.menu.needsParts : undefined;
}

/** Whether state `s` has what `needs` asks for. */
function has(s: ModelMenuState, needs: Needs): boolean {
  if (needs === 'twoParts') return s.parts >= 2;
  if (isPropLibrary(needs)) return s.props?.[PROP_LIBRARY_FIELD[needs]] === true;
  if (needs === 'placed' || needs === 'overridden') return placedPropWhy(s.props ?? NO_PROPS, needs) === true;
  if (needs === 'unmixedParts') return s.parts > 0 && s.props?.mixed !== true;
  return needs === 'linked' ? s.linked : s[needs] > 0;
}

/**
 * The menu for state `s`: Object in object mode, Mesh in edit mode, null while the mode isn't known. Each entry says
 * whether it can act now, and when it can't, why. The hull tools come filled from HULL_TOOL_LIST, the knife first; a
 * mode with none drops them, and the separator before them, each with its key in `keymap` (the effective keymap).
 */
export function menuEntries(s: ModelMenuState, keymap: readonly Binding[]): { title: string; entries: readonly ShownEntry[] } | null {
  if (s.mode === null) return null;
  const list = (s.mode === 'object' ? MODEL_MENUS.object : MODEL_MENUS.edit).filter((e) => e.kind !== 'action' || offered(e.action));
  const entries = list.flatMap((e, i): ShownEntry[] => {
    if (e.kind === 'hullTools') {
      // The knife leads Edit mode's tools in the menus.
      const inOrder = [...hullToolsOf(e.mode)].sort((a, b) => Number(b.op === 'knifeCut') - Number(a.op === 'knifeCut'));
      const tools = inOrder.map((t): HullToolEntry => {
        const key = hullToolKey(t.op, keymap);
        return { action: `hull.${t.op}` as ActionId, label: TEXT.hullTools[t.op], ...(key ? { key } : {}) };
      });
      return tools.length ? [{ ...e, label: TEXT.menu.tools, tools, enabled: true }] : [];
    }
    if (e.kind === 'separator' && list[i + 1]?.kind === 'hullTools' && hullToolsOf((list[i + 1] as { mode: 'object' | 'edit' }).mode).length === 0) return [];
    if (e.kind !== 'action' || e.needs === null || has(s, e.needs)) return [{ ...e, enabled: true }];
    const reason = why(s, e.needs);
    return [{ ...e, enabled: false, ...(reason === undefined ? {} : { why: reason }) }];
  });
  return { title: s.mode === 'object' ? TEXT.menu.object : TEXT.menu.mesh, entries };
}

/**
 * The right-click menu's entries: menuEntries' and, before the tools, what else fits the picked thing: with parts picked,
 * a door, landing gear or a turret made of them and their unwrap; in edit mode, unwrap and seams.
 */
export function contextEntries(s: ModelMenuState, keymap: readonly Binding[]): { title: string; entries: readonly ShownEntry[] } | null {
  const menu = menuEntries(s, keymap);
  if (!menu) return null;
  const entry = (action: ActionId, label: string, enabled: boolean): ShownEntry => ({ kind: 'action', action, label, needs: null, opensMenu: true, enabled });
  const unwrap = entry('uv.unwrapMenu', TEXT.menu.unwrap, true);
  const extra: ShownEntry[] =
    s.mode === 'edit'
      ? [unwrap, entry('mesh.seamMenu', TEXT.menu.seams, true)]
      : s.parts > 0
        ? [
            entry('door.make', TEXT.actions['door.make'], makes(DOOR_ENTRIES, 'door.make', s.door ?? 'none')),
            entry('gear.make', TEXT.gear.make, makes(GEAR_ENTRIES, 'gear.make', s.gear ?? 'none')),
            entry('turret.make', TEXT.turret.make, makes(TURRET_ENTRIES, 'turret.make', s.turret ?? 'none')),
            unwrap,
          ]
        : [];
  if (!extra.length) return menu;
  const tools = menu.entries.findIndex((e) => e.kind === 'hullTools');
  // Before the line over the tools, or at the end of a menu with none.
  const at = tools < 0 ? menu.entries.length : tools - 1;
  const line: ShownEntry = { kind: 'separator', enabled: true };
  return { title: menu.title, entries: [...menu.entries.slice(0, at), line, ...extra, ...menu.entries.slice(at)] };
}

const makes = <K>(list: readonly { action: ActionId; enabledFor: readonly K[] }[], action: ActionId, kind: K): boolean => list.find((e) => e.action === action)!.enabledFor.includes(kind);

/** A row of a menu only the app menu draws: an entry, a line or a heading over the rows after it. */
export type BarRow = { action: ActionId; label: string; enabled: boolean; checked?: boolean; keyless?: true } | 'line' | { heading: string };

/** Select, in the app menu: what selects, by the mode `s` is in; an entry of the other mode is grayed. */
export function selectRows(s: ModelMenuState): BarRow[] {
  const object = s.mode === 'object';
  const row = (action: ActionId, label: string, enabled = true): BarRow => ({ action, label, enabled });
  return [
    row('select.all', TEXT.menu.selectEvery),
    row('select.none', TEXT.menu.selectNothing),
    row('select.invert', TEXT.menu.selectInvert),
    row('select.box', TEXT.actions['select.box']),
    row('select.boxRemove', TEXT.actions['select.boxRemove']),
    'line',
    row('select.similar', TEXT.menu.selectSimilar, !object),
    row('select.linked', TEXT.menu.selectLinked, object),
    // The Surface tab's header Select.
    row('surface.selectBy', TEXT.menu.selectBy),
    row('sheet.pickRun', TEXT.menu.pickRun, !object),
    ...(object ? [] : (['line', row('select.more', TEXT.menu.selectMore, s.picked > 0), row('select.less', TEXT.menu.selectLess, s.picked > 0)] satisfies BarRow[])),
  ];
}

/** Moving Parts, in the app menu: doors, landing gear and turrets, each entry grayed by the selection's kind. */
export function movingPartRows(s: ModelMenuState): BarRow[] {
  const object = s.mode === 'object';
  const group = <K>(heading: string, list: readonly { action: ActionId; label: string; enabledFor: readonly K[] }[], kind: K): BarRow[] => [
    { heading },
    ...list.map((e): BarRow => ({ action: e.action, label: e.label, enabled: object && e.enabledFor.includes(kind) })),
  ];
  return [
    ...group(TEXT.menu.headDoor, DOOR_ENTRIES, s.door ?? 'none'),
    ...group(TEXT.menu.headGear, GEAR_ENTRIES, s.gear ?? 'none'),
    ...group(TEXT.menu.headTurret, TURRET_ENTRIES, s.turret ?? 'none'),
  ];
}

/** Interior, in the app menu: INTERIOR_ENTRIES under Layout, Furnish and Crew, each grayed by the Interior tab's state. */
export function interiorRows(s: ModelMenuState | null | undefined): BarRow[] {
  const inside = s?.interior;
  const ticked: Partial<Record<ActionId, boolean | undefined>> = { 'interior.snap': inside?.snap, 'interior.keepTurn': inside?.keepTurn };
  const row = (e: InteriorEntry): BarRow => ({
    action: e.action,
    label: TEXT.actions[e.action],
    enabled: inside !== undefined && interiorMeets(e.needs, inside),
    ...(Object.hasOwn(ticked, e.action) ? { checked: ticked[e.action] === true } : {}),
  });
  const of = (job: 'layout' | 'furnish' | 'crew'): readonly InteriorEntry[] => INTERIOR_ENTRIES.filter((e) => e.job === job);
  // Layout alone is long enough for lines: between the shapes, the joints, and the rooms' own.
  const layout = of('layout').flatMap((e, i, list): BarRow[] => (i > 0 && list[i - 1]!.place !== e.place ? ['line', row(e)] : [row(e)]));
  return [{ heading: TEXT.menu.headLayout }, ...layout, { heading: TEXT.menu.headFurnish }, ...of('furnish').map(row), { heading: TEXT.menu.headCrew }, ...of('crew').map(row)];
}

/** UV, in the app menu. Each entry but Pack opens a menu or a panel, which says for itself what can't run. */
export const UV_ROWS: readonly BarRow[] = Object.freeze<BarRow[]>([
  { action: 'uv.unwrapMenu', label: TEXT.menu.unwrap, enabled: true },
  { action: 'mesh.seamMenu', label: TEXT.menu.seams, enabled: true },
  { action: 'uv.pack', label: TEXT.menu.packIslands, enabled: true },
  'line',
  { action: 'uv.weldMenu', label: TEXT.menu.weldStitch, enabled: true },
  { action: 'uv.snapMenu', label: TEXT.menu.uvSnap, enabled: true },
  // Its key (W) aligns at once and opens no menu, so the entry shows none.
  { action: 'uv.align', label: TEXT.menu.alignFlipTurn, enabled: true, keyless: true },
]);

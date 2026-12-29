// SPDX-License-Identifier: MIT
// The view's Object and Mesh menus, as Blender's: a right click in the Model tab opens the mode's menu at the pointer
// (shared/model-menus.ts lists its entries), and the app menu's Object and Mesh items land here too. Delete…, Merge…
// and Dissolve… open edit mode's own floating menus at the same place, as Blender's context menu leads to its Delete
// and Merge menus, and Hull tools… opens the mode's hull tools there; a hull tool's action opens its panel. The page tells main the state these menus depend on, at most once a frame, so the app menu
// follows the window. The view (view-pane.ts) keeps only the calls.
//
// Prior art: Blender's Object and Mesh context menus (right click in the 3D View), and its header menus' Delete and
// Merge submenus.
import { mirrorTwinEdits } from '../model/edit-menus';
import * as api from '@drydock-soh/core/api';
import { HULL_TOOL_LIST, type HullToolOp } from '../../shared/hull-tool-list';
import type { ActionId, Binding } from '../../shared/keys';
import type { MouseRole } from '../mouse-map';
import { contextEntries, menuEntries, type HullToolEntry, type ModelMenuState } from '../../shared/model-menus';
import { TEXT } from '../../shared/text';
import type { ActionRegistry, Availability } from '../actions/registry';
import type { DocumentHost } from '../document';
import type { EditMode } from '../model/edit-mode';
import type { StatusFn } from '../status-message';
import { bareMessage, commitEditsOrReport } from '../workspaces';
import type { MenuChoice } from '../model/edit-menus';
import { runJoinFlat } from '../model/join-faces';
import type { EditSelection } from '../model/edit-selection';
import { isCutter } from '../model/body/body-topology';
import { joinPlan, runJoin, runSeparateLoose, runSeparatePick, separateChoices } from '../model/join-separate';
import { doorSelection } from '../model/door-selection';
import { gearSelection } from '../model/gear-selection';
import { turretSelection } from '../model/turret-selection';
import { NO_PROPS, propMenuState, type PropMenuState } from '../../shared/prop-menu';
import { movableIds } from './transform';
import type { LibraryMenuSource } from '../props/libraries';
import { asMeshNow, onNewPartChoice } from '../model/new-part-choice';
import { interiorMenu, onInteriorMenu } from '../interior/menu-state';
import { addedEntries, ownMenu, type AddedEntry } from '../frame/right-click';
import { FloatingMenu } from './floating-menu';
import { isClick } from './navigation';
import type { Selection } from './picking';
import { canDeleteLines, canMakeWindow, partCapabilities } from './part-capabilities';
import { rowOf } from './part-rows';
import { subjectSource } from './session-subject';
import { canExtractFaceToQuad, openPartTypePicker } from './type-row';

type Px = [number, number];

const contextMenu = new FloatingMenu();

/**
 * Opens the menu for `state` at `px` in `pane`: grayed entries carry their reason as the tooltip. Each entry is grayed
 * as `available` says (the registry's answer) where it answers, else as menuEntries does. `run` gets the chosen action
 * and the place the menu opened, where an entry that opens a menu of its own opens it.
 */
export function openContextMenu(o: { pane: HTMLElement; px: Px; state: ModelMenuState; keymap: readonly Binding[]; available?(a: ActionId): Availability | null; run(a: ActionId, px: Px): void; added?: readonly AddedEntry[] }): void {
  const menu = contextEntries(o.state, o.keymap);
  if (!menu) return;
  const choices: (MenuChoice & { act(): void })[] = menu.entries.flatMap((e, i) => {
    if (e.kind === 'separator') return [];
    const prev = menu.entries[i - 1];
    const [id, label]: [ActionId, string] = e.kind === 'action' ? [e.action, e.label] : ['tool.hull', TEXT.menu.toolsAtPointer];
    const can = o.available?.(id) ?? (e.enabled ? true : (e.why ?? ''));
    return [{ id, label, enabled: can === true, ...(can !== true && can ? { why: can } : {}), ...(prev?.kind === 'separator' ? { separator: true } : {}), act: () => o.run(id, o.px) }];
  });
  choices.push(...(o.added ?? []).map((e) => ({ ...e, act: () => e.run(o.px) })));
  contextMenu.show(o.pane, o.px, menu.title, choices, (c) => c.act());
}

/** The hull tools' list on a right click: each tool, with its key at its right when it has one (shown only). */
export function hullToolChoices(tools: readonly HullToolEntry[]): MenuChoice<ActionId>[] {
  return tools.map((t) => ({ id: t.action, label: t.label, enabled: true, ...(t.key ? { key: { shown: t.key.shown } } : {}) }));
}

/**
 * Whether a press from `down`, released at `up`, opens the context menu: a press whose click is the menu's
 * (pressRoles: view.contextMenu's chord, the right click by default, so no Alt or Shift) that ends within isClick's
 * 3 px, while the view is idle (no transform, tool drag or loft drag), on every tab. The same button's drag still
 * orbits, and Shift pans.
 */
export function rightClickOpens(o: { click: MouseRole | null; down: Px; up: Px; idle: boolean }): boolean {
  return o.click === 'menu' && o.idle && isClick(o.down, o.up);
}

/** What the view lends the menus. */
export interface ModelMenuView {
  element: HTMLElement;
  edit: EditMode;
  host(): DocumentHost;
  selection: Selection;
  status: StatusFn;
  /** Where a menu from the app menu opens: the pointer's last place in the view, else the view's middle. */
  menuPx(): Px;
  /** Tells main the menus' state (window.drydock.setModelState). */
  send(s: ModelMenuState): void;
  /** The effective keymap now: the keys the menus show beside their entries. */
  keymap(): readonly Binding[];
  /** Runs `fn` before the next frame (requestAnimationFrame). */
  frame?(fn: () => void): void;
  /** Opens hull tool `op`'s panel. */
  hull?(op: HullToolOp): void;
  /** Shift+D or Alt+D (`linked`): copies the selected parts, which follow the pointer until they are put down. */
  duplicate?(linked: boolean): void;
  /** The user acted through one of the menus' actions (ClaudeMarks.userActed). */
  acted?(): void;
  /** Hidden and locked parts, and those outside local view (part-flags.ts unpickable): Join and Separate leave them out. */
  unpickable?(): ReadonlySet<number>;
  /** Before a delete: what gives the line about the parts out of sight that stayed (ShownParts.watchLeft). */
  watchLeft?(ids: readonly number[]): () => string | null;
  /** The page's libraries (props/libraries.ts): the prop menu state's window fields; left out, none. */
  libraries?: LibraryMenuSource;
  /** Whether game-only part types are currently shown (used by the part type picker). */
  showGameParts?(): boolean;
}

/**
 * The Object menu's actions (for object mode) and what each needs to run. Kept apart from menuEntries' MODEL_MENUS on
 * purpose: registry.test holds the two to one answer for every state, so either drifting shows.
 */
const OBJECT_ACTIONS = {
  'object.duplicate': 'parts',
  'object.duplicateLinked': 'parts',
  'object.mirrorTwin': 'parts',
  'object.join': 'twoParts',
  'object.separateLoose': 'parts',
  'object.joinFlat': 'parts',
  'object.unlink': 'linked',
  'object.delete': 'parts',
} as const;
const MESH_ACTIONS = ['mesh.delete', 'mesh.merge', 'mesh.dissolve', 'mesh.separate', 'mesh.joinFaces', 'mesh.joinFlat', 'mesh.showTriangles'] as const;
const TOPOLOGY_MESH_ACTIONS: ReadonlySet<ActionId> = new Set<ActionId>([
  'mesh.delete', 'mesh.merge', 'mesh.dissolve', 'mesh.separate', 'mesh.joinFaces', 'mesh.joinFlat',
  'mesh.shadeSmooth', 'mesh.shadeFlat', 'mesh.markSharp', 'mesh.clearSharp',
]);
const TOPOLOGY_HULL_OPS: ReadonlySet<string> = new Set<string>([
  'subdivideParts', 'slicePart', 'cutPart', 'addPlates', 'loopCut', 'pushPull', 'inset', 'bevelEdges', 'knifeCut', 'bridge', 'decimateParts', 'shellPart', 'filletParts', 'symmetrizePart',
  'deformPart', 'conformToSurface', 'arrayPart',
]);
/** The menus' actions Edit › Repeat Last (Shift+R) runs again. */
const REPEATABLE: ReadonlySet<ActionId> = new Set<ActionId>(['object.duplicate', 'object.duplicateLinked', 'object.join', 'object.separateLoose', 'mesh.separate', 'mesh.joinFaces', 'mesh.joinFlat', 'object.joinFlat']);

/**
 * The placed props parts `ids` belong to in `c` (their keys, in selection order), and the name of the first only some
 * of whose pickable parts (those not in `off`: hidden, locked, outside local view) are among `ids`; null when none of
 * `ids` is in a placed prop; 'mixed' when some are and some aren't.
 */
export function placedSelection(c: api.Companion, ids: readonly number[], off: ReadonlySet<number> = new Set()): { keys: string[]; partial: string | null } | 'mixed' | null {
  const keys: string[] = [];
  let free = false;
  for (const id of ids) {
    const at = api.placedOf(c, id);
    if (at === null) free = true;
    else if (!keys.includes(at.key)) keys.push(at.key);
  }
  if (!keys.length) return null;
  if (free) return 'mixed';
  const placed = api.placedPropsOf(c);
  const cut = keys.find((k) => placed.placed[k]!.parts.some((p) => !off.has(p.id) && !ids.includes(p.id)));
  if (cut === undefined) return { keys, partial: null };
  const p = placed.placed[cut]!;
  return { keys, partial: placed.libraries[p.library]?.cache[p.prop]?.name ?? p.prop };
}

/**
 * Shift+D's or Alt+D's edits for parts `ids` of `d` (its companion `c`), each copy moved by `m` (none: in place): with
 * `linked`, a Hull or Mesh part gets api.duplicateLinked and any other part api.duplicatePart, as Blender links only
 * what has a mesh to share; parts of placed props get core's duplicatePlacedProps, each prop copied whole as it stands
 * (its local paint, shapes and deleted parts carried, a door keeping its ties and record), never a part on its own.
 * `note` says what the status line adds: other parts copied on their own, or a prop copied whole from some of its
 * pickable parts (`off` holds the rest). Throws TEXT.props.mixedDuplicate for placed-prop parts mixed with others.
 */
export function duplicateEdits(
  d: api.Design,
  c: api.Companion,
  ids: readonly number[],
  m: api.Mat4 | undefined,
  linked: boolean,
  off: ReadonlySet<number> = new Set(),
): { edits: api.Edit[]; note: string | null } {
  const placed = linked ? placedSelection(c, ids, off) : null;
  if (placed === 'mixed') throw new Error(TEXT.props.mixedDuplicate);
  if (placed !== null) return { edits: [api.duplicatePlacedProps(placed.keys, m ?? api.identity())], note: placed.partial === null ? null : TEXT.props.duplicatedWhole(placed.partial) };
  let unlinked = false;
  const edits = ids.map((id) => {
    const type = rowOf(d, id)?.typeName ?? null;
    const link = linked && (type === 'Hull' || type === 'Mesh');
    if (linked && !link) unlinked = true;
    return link ? api.duplicateLinked(id, m) : api.duplicatePart(id, m);
  });
  return { edits, note: unlinked ? TEXT.menu.notLinked : null };
}

/** Whether any of parts `ids` is a linked duplicate in `companion` (its links). */
export function anyLinked(companion: Pick<api.Companion, 'links'>, ids: readonly number[]): boolean {
  return Object.values(companion.links ?? {}).some((g) => g.parts.some((p) => ids.includes(p.id)));
}

/** What Delete reads of a selection. */
type Picked = Pick<Selection, 'whole' | 'alone'> & Partial<Pick<Selection, 'aside'>>;

/**
 * The edits that delete what `s` picks: its parts and those that come along. Panel lines over hulls that stay lose the faces on
 * those that go, before these do, so that no line is left over nothing. Lines that are set aside (hidden, locked, outside local view) stay
 * as they are.
 */
export function deleteEdits(d: api.Design, c: api.Companion, s: Picked): api.Edit[] {
  const lines = s.alone ? [] : api.linesOn(d, c, s.whole).filter((x) => !s.aside?.has(x.part));
  const cut = lines.filter((x) => {
    if (x.all) return false;
    const row = rowOf(d, x.part);
    return row !== null && canDeleteLines(row.type);
  });
  const gone = [...new Set([...s.whole, ...lines.filter((x) => x.all).map((x) => x.part)])];
  return [...cut.map((x) => api.deleteElements(x.part, { faces: [...x.faces] })), ...gone.map((id) => api.deletePart(id))];
}

/** Deletes what `s` picks in one undo step: core lets go of what was tied to the parts. */
export function deleteParts(host: Parameters<typeof commitEditsOrReport>[0], s: Picked, status: Parameters<typeof commitEditsOrReport>[3], say?: () => string | null): void {
  // Read before the step: the lines that stay over nothing are said, as those that are hidden can't be seen.
  const { aside } = s;
  const stay = s.alone || !aside?.size ? 0 : api.linesOn(host.design, host.companion, s.whole).filter((x) => aside.has(x.part)).length;
  const said = (): string | null => [say?.(), stay ? TEXT.things.linesStayed(stay) : null].filter(Boolean).join(' ') || null;
  void commitEditsOrReport(host, TEXT.menu.deleteStep, () => deleteEdits(host.design, host.companion, s), status, said);
}

/** What Separate takes out of the part: the pick, and on a body that keeps its lines the stored faces on it. Null for none, as of a body that made a cut, which has none. */
function separable(s: EditSelection): api.MeshElements | null {
  if (!s.topology.areas) return s.elements();
  const faces = isCutter(s.topology) ? [] : s.storedFaces();
  return faces.length ? { faces } : null;
}

/** The Object and Mesh menus of one view: the state main is told, the app menu's actions and the right click. */
export class ModelMenus {
  private sent = '';
  private queued = false;
  /** The window's registry, once register has put the menus' actions in it. */
  private registry: ActionRegistry | null = null;
  /** The Separate chosen last from P's menu, which Repeat Last runs again; null after the menu opens until a choice. */
  private separateKind: 'selection' | 'loose' | null = null;

  /** Stops following the page's libraries. */
  private readonly offLibraries: () => void;

  /** Stops following the "as Mesh" tick. */
  private readonly offTick: () => void;

  /** Stops following the Interior tab's state. */
  private readonly offInterior: () => void;

  constructor(private readonly v: ModelMenuView) {
    // File › Prop Library's entries follow the window's project folder and libraries, as the selection.
    this.offLibraries = v.libraries?.onStatus(() => this.changed()) ?? (() => undefined);
    this.offTick = onNewPartChoice(() => this.changed());
    this.offInterior = onInteriorMenu(() => this.changed());
  }

  /** The state the menus depend on now. */
  state(): ModelMenuState {
    const v = this.v;
    const mode = v.edit.on ? 'edit' : 'object';
    const libs = v.libraries?.menu() ?? { project: false, relocatable: false };
    return {
      mode,
      parts: v.selection.ids.length,
      picked: v.edit.selection?.picked.length ?? 0,
      // Only the Object menu's Unlink asks, so the document is read only then.
      linked: mode === 'object' && v.selection.ids.length > 0 && anyLinked(v.host().companion, v.selection.ids),
      // The Door menu's, in object mode: the selection as Join takes it (hidden, locked and outside local view left out).
      door: mode === 'object' ? doorSelection(v.host().design, v.host().companion, this.joining().ids).kind : 'none',
      gear: mode === 'object' ? gearSelection(v.host().design, v.host().companion, this.joining().ids).kind : 'none',
      turret: mode === 'object' ? turretSelection(v.host().design, v.host().companion, this.joining().ids).kind : 'none',
      // The prop menu state (shared/prop-menu.ts) of the same selection, in object mode: the document is read only then.
      // The window's fields in any mode and on any tab, for File › Prop Library.
      props: mode === 'object' ? this.propState(libs) : { ...NO_PROPS, ...libs },
      // Add › As Mesh (detail)'s tick, for the native menu's checkbox.
      ...(mode === 'object' && asMeshNow(v.host()) ? { asMesh: true } : {}),
      ...(interiorMenu() ? { interior: interiorMenu()! } : {}),
    };
  }

  /**
   * The prop menu state in object mode, of the selection Join takes, with `mixed` read from the parts Duplicate Linked's
   * run checks (those that can move, unpickable ones counted), so the menu never offers a Duplicate Linked the run refuses.
   */
  private propState(libs: { project: boolean; relocatable: boolean }): PropMenuState {
    const { design, companion } = this.v.host();
    const off = this.v.unpickable?.() ?? new Set<number>();
    return propMenuState(design, companion, this.joining().ids, libs, off, movableIds(design, this.v.selection.ids).ok);
  }

  /** Something the state depends on may have changed: main is told before the next frame, once, if it did. */
  changed(): void {
    if (this.queued) return;
    this.queued = true;
    (this.v.frame ?? ((fn) => void requestAnimationFrame(fn)))(() => {
      this.queued = false;
      const s = this.state();
      const key = JSON.stringify(s);
      if (key === this.sent) return;
      this.sent = key;
      this.v.send(s);
    });
  }

  /**
   * Puts the menus' actions in `r`: the Object menu's for object mode, the Mesh menu's for edit mode, Hull tools… and
   * each hull tool (hull.<op>) for both. Each can run as its menu entry is enabled (menuEntries for the state now), on
   * every tab. The answer takes them out again.
   */
  register(r: ActionRegistry): () => void {
    this.registry = r;
    const add = (a: ActionId, mode?: 'object' | 'edit') =>
      r.register(
        a,
        {
          ...(REPEATABLE.has(a) ? { repeatable: true as const } : {}),
          // Shift+R after P runs the Separate chosen last without its menu, as Blender repeats with the last settings.
          ...(a === 'mesh.separate' ? { again: () => this.separateAgain() } : {}),
          available: () => this.available(a),
          run: (at) => {
            this.command(a, at ? [at[0], at[1]] : undefined);
            this.v.acted?.();
          },
        },
        mode,
      );
    const offs = [
      ...(Object.keys(OBJECT_ACTIONS) as (keyof typeof OBJECT_ACTIONS)[]).map((a) => add(a, 'object')),
      ...MESH_ACTIONS.map((a) => add(a, 'edit')),
      add('tool.hull'),
      ...HULL_TOOL_LIST.map((t) => add(`hull.${t.op}` as ActionId)),
    ];
    return () => {
      offs.forEach((off) => off());
      if (this.registry === r) this.registry = null;
    };
  }

  /**
   * Whether action `a` of these menus can run now, on any tab: the Object menu's with what they need selected, the Mesh
   * menu's in edit mode (as their keys always have) with something picked. The hull tools always can, but for Smooth by angle.
   */
  private available(a: ActionId): Availability {
    if (this.v.edit.on && this.v.edit.canEditTopology === false) {
      if (TOPOLOGY_MESH_ACTIONS.has(a) || (a.startsWith('hull.') && TOPOLOGY_HULL_OPS.has(a.slice('hull.'.length)))) {
        return this.v.edit.onEnds ? TEXT.interior.gameParts.pathOnly : TEXT.model.quadNoTopology;
      }
    }
    // Smooth by angle is over whole parts: in object mode it needs one, as its Object menu entry does.
    if (a === 'hull.smoothParts') {
      const s = this.state();
      return s.mode === 'object' && s.parts === 0 ? TEXT.menu.needsParts : true;
    }
    // P's menu opens with nothing picked: its By Loose Parts needs no pick.
    if (a === 'tool.hull' || a.startsWith('hull.') || a === 'mesh.separate') return true;
    if (a in OBJECT_ACTIONS) {
      const needs = OBJECT_ACTIONS[a as keyof typeof OBJECT_ACTIONS];
      const s = this.state();
      if (needs === 'linked') return s.linked ? true : TEXT.menu.needsLinked;
      // Join grays by joinPlan, with the reason: what main's menu can't see (no active part, a door, a linked copy).
      if (needs === 'twoParts') {
        const plan = s.parts >= 2 ? joinPlan(this.v.host().design, this.v.host().companion, this.joining()) : { refused: TEXT.join.needsTwo };
        return 'refused' in plan ? plan.refused : true;
      }
      if (s.parts === 0) return TEXT.menu.needsParts;
      // Duplicate Linked copies placed props whole, so it can't take their parts with others (the prop menu state's mixed).
      return a === 'object.duplicateLinked' && s.props?.mixed ? TEXT.props.mixedDuplicate : true;
    }
    // Join Flat Faces does the whole edited part, so it needs no pick.
    if (a === 'mesh.joinFlat' || a === 'mesh.showTriangles') return true;
    return (this.v.edit.selection?.picked.length ?? 0) > 0 ? true : TEXT.edit.nothingPicked;
  }

  /**
   * The right click at `px`: the menu of whoever has something of its own there (frame/right-click.ts), else the Object or Mesh menu,
   * whose entries run, and gray, through the registry, with what others add for the pick at its end.
   */
  open(px: Px): boolean {
    const own = ownMenu(px);
    if (own) {
      contextMenu.show(this.v.element, px, own.title, own.entries, (e, typed) => e.run(px, typed));
      return true;
    }
    const state = this.state();
    const mode = this.v.edit.on ? 'edit' : 'object';
    const r = this.registry;
    const windowEntry = this.makeWindowEntry(mode);
    const extractEntry = this.makeFaceIntoPartEntry(mode, px);
    openContextMenu({
      pane: this.v.element,
      px,
      state,
      keymap: this.v.keymap(),
      added: [...addedEntries(px), ...(windowEntry ? [windowEntry] : []), ...(extractEntry ? [extractEntry] : [])],
      ...(r ? { available: (a: ActionId) => r.available(a, mode) } : {}),
      run: (a, at) => void (r ? r.run(a, mode, at) : this.command(a, at)),
    });
    return true;
  }

  /** Object-mode right-click entry converting a selected canopy-eligible part (Hull or Mesh, per canMakeWindow) into a 3D canopy Window. */
  private makeWindowEntry(mode: 'object' | 'edit'): AddedEntry | null {
    if (mode !== 'object') return null;
    const { ids } = this.joining();
    if (ids.length !== 1) return null;
    const row = rowOf(this.v.host().design, ids[0]!);
    if (!row || !canMakeWindow(row.type)) return null;
    const part = ids[0]!;
    return {
      id: 'object.makeWindow',
      label: TEXT.menu.makeWindow,
      enabled: true,
      separator: true,
      run: () => this.makeWindow(part),
    };
  }

  /** Edit-mode right-click entry extracting the selected face(s) on a `list` part into a new `quad` part. */
  private makeFaceIntoPartEntry(mode: 'object' | 'edit', px: Px): AddedEntry | null {
    if (mode !== 'edit') return null;
    const s = this.v.edit.selection;
    if (!s || s.mode !== 'faces' || !s.picked.length) return null;
    const host = this.v.host();
    const row = rowOf(host.design, s.part);
    if (!row || partCapabilities(row.type).kind !== 'list') return null;
    const faceIndices = s.storedFaces();
    if (!faceIndices.length || !canExtractFaceToQuad(host.design, s.part, faceIndices)) return null;
    const partId = s.part;
    return {
      id: 'mesh.makeFaceIntoPart',
      label: TEXT.model.makeFaceIntoPart,
      tip: TEXT.model.makeFaceIntoPartTip,
      enabled: true,
      separator: true,
      run: () => this.openExtractPicker(partId, faceIndices, px),
    };
  }

  private openExtractPicker(partId: number, faceIndices: number[], px: Px): void {
    const anchor = document.createElement('span');
    const rect = this.v.element.getBoundingClientRect();
    anchor.style.position = 'fixed';
    anchor.style.left = `${rect.left + px[0]}px`;
    anchor.style.top = `${rect.top + px[1]}px`;
    anchor.style.width = '1px';
    anchor.style.height = '1px';
    anchor.style.pointerEvents = 'none';
    this.v.element.append(anchor);
    const cleanup = (): void => anchor.remove();
    const host = this.v.host();
    openPartTypePicker({
      anchor,
      quadOnly: true,
      showGameParts: this.v.showGameParts?.() ?? false,
      onPick: (targetType) => {
        cleanup();
        void commitEditsOrReport(
          host,
          TEXT.partType.extractStep,
          () => [api.extractFaceToPart(partId, faceIndices, targetType)],
          this.v.status,
          (notes) => notes.join(' ') || null,
        );
      },
      onClose: cleanup,
    });
  }

  private makeWindow(part: number): void {
    const host = this.v.host();
    void commitEditsOrReport(host, TEXT.menu.makeWindow, () => [api.makeWindowFromPart(part, { cutHull: true, opacity: 0.25 })], this.v.status, (notes) => notes.join(' ') || null);
  }

  /** The Object and Mesh menus' actions, from the app menu (at menuPx) or the context menu (at `px`). True when taken. */
  command(a: ActionId, px: Px = this.v.menuPx()): boolean {
    const edit = this.v.edit;
    if (a.startsWith('hull.')) {
      this.v.hull?.(a.slice('hull.'.length) as HullToolOp);
      return true;
    }
    switch (a) {
      case 'tool.hull': {
        // The mode's hull tools at the place the menu opened.
        const entries = menuEntries(this.state(), this.v.keymap())?.entries ?? [];
        const tools = entries.flatMap((e) => (e.kind === 'hullTools' ? e.tools : []));
        if (tools.length) contextMenu.show(this.v.element, px, TEXT.menu.tools, hullToolChoices(tools), (c) => void (this.registry?.run(c.id, edit.on ? 'edit' : 'object', px) ?? this.command(c.id, px)));
        return true;
      }
      case 'object.delete':
        if (this.state().mode === 'object') this.deleteParts(); // by key too, so only out of edit mode
        return true;
      case 'object.duplicate':
      case 'object.duplicateLinked':
        if (this.state().mode !== 'object') return true; // by key too, so only out of edit mode
        if (!this.v.selection.ids.length && !subjectSource()?.spot('move')) this.v.status(TEXT.menu.needsParts, 'problem');
        else {
          if (a === 'object.duplicateLinked' && this.v.selection.ids.length) this.growToPlacedProps();
          this.v.duplicate?.(a === 'object.duplicateLinked');
        }
        return true;
      case 'object.unlink':
        if (this.state().mode === 'object') this.unlink();
        return true;
      case 'object.mirrorTwin':
        if (this.state().mode === 'object') this.mirrorTwin();
        return true;
      case 'object.join':
        if (this.state().mode === 'object') void runJoin(this.v, this.joining(), (ids) => this.v.selection.set(ids));
        return true;
      case 'object.separateLoose':
        if (this.state().mode === 'object') void runSeparateLoose(this.v, this.joining().ids, (ids) => this.v.selection.set(ids));
        return true;
      case 'object.joinFlat':
        if (this.state().mode === 'object') void runJoinFlat(this.v.host(), this.joining().ids, this.v.status);
        return true;
      case 'mesh.joinFaces':
        edit.joinFaces();
        return true;
      case 'mesh.joinFlat':
        edit.joinFlat();
        return true;
      case 'mesh.showTriangles':
        edit.setShowTriangles(!edit.showTriangles);
        return true;
      case 'mesh.separate':
        this.openSeparate(px);
        return true;
      case 'mesh.delete':
        edit.openDelete(px);
        return true;
      case 'mesh.merge':
        edit.openMerge(px);
        return true;
      case 'mesh.dissolve':
        edit.openDissolve(px);
        return true;
      default:
        return false;
    }
  }

  /**
   * Duplicate Linked copies placed props whole: the selection grows to every pickable part of the placed props it
   * touches before the move starts, so the parts following the pointer are the ones put down.
   */
  private growToPlacedProps(): void {
    const c = this.v.host().companion;
    const off = this.v.unpickable?.() ?? new Set<number>();
    const ids = this.v.selection.ids;
    const placed = placedSelection(c, ids, off);
    if (placed === null || placed === 'mixed' || placed.partial === null) return;
    const all = api.placedPropsOf(c).placed;
    const more = placed.keys.flatMap((k) => all[k]!.parts.map((p) => p.id)).filter((id) => !off.has(id) && !ids.includes(id));
    this.v.selection.set([...ids, ...more]);
  }

  /** The selected parts Join and Separate take (hidden, locked and outside local view left out), and the active one. */
  private joining(): { ids: readonly number[]; active: number | null } {
    const off = this.v.unpickable?.() ?? new Set<number>();
    const sel = this.v.selection;
    const active = sel.active !== null && !off.has(sel.active) ? sel.active : null;
    return { ids: sel.ids.filter((id) => !off.has(id)), active };
  }

  /**
   * P or Mesh › Separate… at `px`: Selection moves the faces the pick covers to a new part, By Loose Parts splits the
   * edited part; one step each, after which the pick is empty and the status bar says how many parts were made.
   */
  private openSeparate(px: Px): void {
    const edit = this.v.edit;
    const s = edit.selection;
    if (!s) return;
    if (edit.canEditTopology === false) {
      this.v.status(edit.onEnds ? TEXT.interior.gameParts.pathOnly : TEXT.model.quadNoTopology, 'problem');
      return;
    }
    this.separateKind = null;
    contextMenu.show(this.v.element, px, TEXT.separate.title, separateChoices(s.picked.length), (c) => {
      if (edit.selection !== s) return;
      this.separateKind = c.id;
      void runSeparatePick(this.v, s.part, c.id, separable(s), () => s.none());
      this.v.acted?.();
    });
  }

  /** Repeat Last after P: the Separate chosen last on the pick now, or P's menu again when none was chosen. */
  private separateAgain(): void {
    const s = this.v.edit.selection;
    if (!s) return;
    if (this.separateKind === null) return this.openSeparate(this.v.menuPx());
    void runSeparatePick(this.v, s.part, this.separateKind, separable(s), () => s.none());
    this.v.acted?.();
  }

  /** Object › Delete, X or Delete in object mode: the selected parts go in one undo step; core's refusal reaches the status bar. */
  private deleteParts(): void {
    const s = this.v.selection;
    if (!s.ids.length) return this.v.status(TEXT.menu.needsParts, 'problem');
    deleteParts(this.v.host(), s, this.v.status, this.v.watchLeft?.(s.whole));
  }

  /** Object › Unlink: the selected linked duplicates leave their groups in one undo step (Blender's Make Single User). */
  private mirrorTwin(): void {
    const host = this.v.host();
    const { ids } = this.joining();
    if (!ids.length) return this.v.status(TEXT.menu.needsParts, 'problem');
    void commitEditsOrReport(host, TEXT.menu.mirrorTwinStep, () => mirrorTwinEdits(host.companion, ids), this.v.status, (notes) => notes.join(' ') || null);
  }

  private unlink(): void {
    const host = this.v.host();
    const ids = this.v.selection.ids.filter((id) => anyLinked(host.companion, [id]));
    if (!ids.length) return this.v.status(TEXT.menu.needsLinked, 'problem');
    host.companionEdit(api.unlinkPart(ids)).catch((err: unknown) => this.v.status(err instanceof Error ? bareMessage(err.message) : String(err), 'problem'));
  }

  dispose(): void {
    this.offLibraries();
    this.offTick();
    this.offInterior();
    contextMenu.close();
  }
}

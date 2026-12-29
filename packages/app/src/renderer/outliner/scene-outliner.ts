// SPDX-License-Identifier: MIT
// Shared virtualized SceneOutliner mounted in both Model and Interior (Crew sub-mode keeps CrewList).
// Offers a switchable Collections | Rooms view:
// - Collections shows nested user part groups holding ALL member parts (including room-owned parts)
//   and ungrouped parts below, with selection, recursive eye/lock, rename, drag-to-group, and Group/Ungroup bar.
// - Rooms shows user roomGroups, rooms with Openings & Connections / Voids & Barriers subgroups,
//   entrances, and lifts. Detailed ownedStates diffs are fetched lazily only when a room is expanded and visible.
import * as api from '@drydock-soh/core/api';
import type { LinkView, OwnedState, RoomId, RoomListRow } from '../../shared/interior-protocol';
import type { Units } from '../../shared/ipc';
import { actionFor, ctrlHeld, KEYMAP, RENAME_KEY, shownOf, type Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { icon } from '../icons';
import { wayWords } from '../interior/column/way-words';
import { SAME_FLOOR_FT } from '../interior/state';
import { pressed } from '../pressed-control';
import { areaWords } from '../surface/use-words';
import { kindLook } from '../view/game-parts';
import { nameIn } from '../view/picking';
import type { ModFeatureRegistry } from '../mods/feature-registry';
import { deriveModOutlinerInfo, type ModOutlinerIcon } from './scene-parts';
import {
  buildSceneTree,
  isEligibleForRoom,
  type ChildRole,
  type PartGroupEntry,
  type SceneOutlinerMode,
  type SceneOutlinerRow,
  type SceneOutlinerView,
  type ScenePartInfo,
} from './tree';

const ROW_PX = 24;
const OVERSCAN = 6;
const STEP_PX = 12;
const LEAST_PX = 4 * ROW_PX;
const DEFAULT_HEIGHT_PX = 240;

const DRAG_PART_MIME = 'application/x-drydock-part';
const DRAG_PARTS_MIME = 'application/x-drydock-parts';

/** Persisted viewport height while the window is open. */
let savedHeight: number | null = null;

export interface SceneOutlinerOptions {
  readonly mode: SceneOutlinerMode;
  readonly host: () => { readonly design: api.Design; readonly companion: api.Companion };
  readonly rooms: () => readonly RoomListRow[];
  readonly parts: () => readonly ScenePartInfo[];
  readonly selectedParts: () => readonly number[];
  readonly selectedRooms: () => readonly RoomId[];
  readonly activePart?: () => number | null;
  readonly activeRoom?: () => RoomId | null;
  readonly units?: () => Units;
  readonly floors?: () => { readonly floors: readonly api.RoomFloor[]; readonly floor: number | null; readonly hasFloors: boolean };
  readonly onStepFloor?: (by: 1 | -1) => void;
  readonly onShowWholeShip?: () => void;
  readonly keyTip?: (el: { title: string }, text: () => string) => () => void;
  readonly keymap?: () => readonly Binding[];
  readonly lockedMessage?: () => string | null;
  readonly canUseKeys?: () => boolean;
  readonly showGameParts: () => boolean;
  readonly onToggleGameParts?: () => void;
  readonly onPickPart: (partId: number, mods: { readonly ctrl: boolean; readonly shift: boolean }) => void;
  readonly onPickRoom: (roomId: RoomId, mods: { readonly ctrl: boolean; readonly shift: boolean }) => void;
  readonly onPickRoomGroup?: (groupKey: string, roomIds: readonly RoomId[], mods: { readonly ctrl: boolean; readonly shift: boolean }) => void;
  readonly onDeleteRoom: (roomIds: readonly RoomId[]) => void;
  readonly onDropPartToRoom: (partIds: readonly number[], roomId: RoomId | null) => void;
  readonly onDropPartToGroup?: (partIds: readonly number[], groupKey: string | null) => void;
  readonly onSyncRoomGroups?: (roomId: RoomId) => void;
  readonly onToggleFlag?: (ids: readonly number[], flag: 'hidden' | 'locked', on: boolean) => void;
  readonly onRenamePart?: (id: number, name: string) => void;
  readonly onRenameRoom?: (id: RoomId, name: string) => void;
  readonly onRenameGroup?: (groupKey: string, name: string) => void;
  readonly onPickGroup?: (groupKey: string, memberIds: readonly number[], mods: { readonly ctrl: boolean; readonly shift: boolean }) => void;
  readonly onHoverRoom?: (id: RoomId | null) => void;
  readonly onStandInRoom?: (id: RoomId) => void;
  readonly onGroup?: () => void;
  readonly onUngroup?: () => void;
  readonly canGroup?: () => boolean | string;
  readonly canUngroup?: () => boolean | string;
  readonly onStatus?: (message: string) => void;
  readonly onSelectLink?: (link: LinkView) => void;
  readonly onSelectLift?: (lift: api.LiftDependents) => void;
  readonly requestOwned: (roomId: RoomId) => Promise<readonly OwnedState[] | null>;
  readonly entrances?: () => readonly LinkView[];
  readonly lifts?: () => readonly api.LiftDependents[];
  readonly costBytes?: () => ReadonlyMap<string, number> | undefined;
  readonly onToggleCost?: (on: boolean) => void;
  readonly registry?: () => ModFeatureRegistry;
  readonly viewportHeight?: number;
}

const ROLE_LABEL: Readonly<Record<ChildRole, () => string>> = {
  innerWalls: () => TEXT.outliner.roles.innerWalls,
  walkableSpace: () => TEXT.outliner.roles.walkableSpace,
  light: () => TEXT.outliner.roles.light,
  walls: () => TEXT.outliner.roles.walls,
  floor: () => TEXT.outliner.roles.floor,
  ceiling: () => TEXT.outliner.roles.ceiling,
  barriers: () => TEXT.outliner.roles.barriers,
  window: () => '',
  door: () => '',
  content: () => '',
};

export function isModTagGroup(group: string): boolean {
  return /#os[dm]/i.test(group);
}

const SVG_NS = 'http://www.w3.org/2000/svg';

type SvgNodeSpec = readonly [tag: string, attrs: Readonly<Record<string, string>>];

const MOD_OUTLINER_ICON_NODES: Readonly<Record<ModOutlinerIcon, readonly SvgNodeSpec[]>> = {
  display: [
    ['rect', { x: '2', y: '3', width: '12', height: '8', rx: '1' }],
    ['path', { d: 'M5.5 13.5h5M8 11v2.5' }],
  ],
  hologram: [
    ['polygon', { points: '8,2 13,5.5 13,10.5 8,14 3,10.5 3,5.5' }],
    ['path', { d: 'M3 5.5 8 8.5l5-3M8 8.5V14' }],
  ],
  motion: [
    ['path', { d: 'M13 8a5 5 0 1 1-1.5-3.6' }],
    ['path', { d: 'M13 2.5V6H9.5' }],
  ],
  light: [
    ['circle', { cx: '8', cy: '7', r: '3' }],
    ['path', { d: 'M8 1.5v1.5M3 7H1.5M14.5 7H13M6.2 12h3.6M6.8 14h2.4' }],
  ],
  model: [
    ['path', { d: 'M8 1.8 13.5 5v6L8 14.2 2.5 11V5z' }],
    ['path', { d: 'M2.5 5 8 8.2 13.5 5M8 8.2v6' }],
  ],
  mod: [
    ['path', { d: 'M8 2 10 6l4 .6-3 2.8.7 4-3.7-2-3.7 2 .7-4-3-2.8L6 6z' }],
  ],
};

/** Creates a compact inline SVG icon element for a mod-tagged part in the Outliner. */
export function createModIconSvg(kind: ModOutlinerIcon): HTMLElement {
  const wrap = document.createElement('span');
  wrap.className = `sol-mod-icon sol-mod-icon-${kind}`;
  wrap.dataset.modIcon = kind;
  wrap.setAttribute('aria-hidden', 'true');
  const svg = document.createElementNS(SVG_NS, 'svg');
  for (const [k, v] of [
    ['width', '14'],
    ['height', '14'],
    ['viewBox', '0 0 16 16'],
    ['fill', 'none'],
    ['stroke', 'currentColor'],
    ['stroke-width', '1.5'],
    ['stroke-linecap', 'round'],
    ['stroke-linejoin', 'round'],
  ] as const) {
    svg.setAttribute(k, v);
  }
  for (const [tag, attrs] of MOD_OUTLINER_ICON_NODES[kind]) {
    const child = document.createElementNS(SVG_NS, tag);
    for (const [k, v] of Object.entries(attrs)) child.setAttribute(k, v);
    svg.append(child);
  }
  wrap.append(svg);
  return wrap;
}

const escapeRe = (s: string): string => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** Simplifies a child part's label when already nested under its parent room row. */
export function inRoomPartLabel(label: string, roomName: string, group: string, role: ChildRole | null): string {
  let out = label;
  if (group && out.endsWith(` (${group})`)) {
    out = out.slice(0, -(group.length + 3));
  }
  if (roomName) {
    out = out.replace(new RegExp(`, ${escapeRe(roomName)}(?=$| )`), '');
  }
  if (role === 'walkableSpace' && /^Room Void(?=$| )/.test(out)) {
    return out.replace(/^Room Void/, TEXT.outliner.roles.walkableSpace);
  }
  if (role === 'light' && /^Room(?=$| )/.test(out)) {
    return out.replace(/^Room/, TEXT.outliner.roles.light);
  }
  const roleName = role ? ROLE_LABEL[role]() : '';
  return roleName ? `${roleName} \u00b7 ${out}` : out;
}

function readDraggedPartIds(dt: DataTransfer | null): number[] {
  if (!dt) return [];
  const rawMany = dt.getData(DRAG_PARTS_MIME);
  if (rawMany) {
    try {
      const parsed: unknown = JSON.parse(rawMany);
      if (Array.isArray(parsed)) {
        const ids = parsed.filter((x): x is number => typeof x === 'number' && Number.isFinite(x));
        if (ids.length > 0) return ids;
      }
    } catch {
      // Fall through to single-part payload.
    }
  }
  const raw = dt.getData(DRAG_PART_MIME);
  const id = raw ? Number(raw) : NaN;
  return Number.isFinite(id) ? [id] : [];
}

function collectLinkPartIds(companion: api.Companion): ReadonlySet<number> {
  const out = new Set<number>();
  const links = companion.rooms?.links;
  if (!links) return out;
  for (const link of Object.values(links)) {
    if (link.kind === 'window') continue;
    if (link.part !== null) out.add(link.part);
    for (const op of link.parts ?? []) {
      if (op.part !== null) out.add(op.part);
    }
  }
  return out;
}

type GroupSelState = 'none' | 'partial' | 'all';

function selectionStateForMembers(
  memberIds: readonly number[],
  selParts: ReadonlySet<number>,
  partById: ReadonlyMap<number, ScenePartInfo>,
): GroupSelState {
  if (memberIds.length === 0 || selParts.size === 0) return 'none';
  let selectableCount = 0;
  let selectedCount = 0;
  for (const id of memberIds) {
    const info = partById.get(id);
    if (info && (info.hidden || info.locked)) continue;
    selectableCount++;
    if (selParts.has(id)) selectedCount++;
  }
  if (selectableCount === 0 || selectedCount === 0) return 'none';
  return selectedCount === selectableCount ? 'all' : 'partial';
}

function selectionStateForRooms(roomIds: readonly RoomId[], selRooms: ReadonlySet<RoomId>): GroupSelState {
  if (roomIds.length === 0 || selRooms.size === 0) return 'none';
  let selectedCount = 0;
  for (const id of roomIds) {
    if (selRooms.has(id)) selectedCount++;
  }
  if (selectedCount === 0) return 'none';
  return selectedCount === roomIds.length ? 'all' : 'partial';
}

function domIdForRow(key: string): string {
  return `sol-row-${key.replace(/[^a-zA-Z0-9_-]/g, '-')}`;
}

export class SceneOutliner {
  readonly element: HTMLElement;
  private readonly filterBox: HTMLInputElement;
  private readonly modsFilterBtn: HTMLButtonElement;
  private readonly groupBar: HTMLElement;
  private readonly groupBtn: HTMLButtonElement;
  private readonly ungroupBtn: HTMLButtonElement;
  private readonly lockedNote: HTMLElement;
  private readonly floorBar: HTMLElement | null = null;
  private readonly floorUp: HTMLButtonElement | null = null;
  private readonly floorDown: HTMLButtonElement | null = null;
  private readonly floorWhole: HTMLButtonElement | null = null;
  private readonly sortRow: HTMLElement | null = null;
  private readonly list: HTMLElement;
  private readonly spacer: HTMLElement;
  private readonly viewport: HTMLElement;
  private readonly noRoomDrop: HTMLElement;
  private readonly ungroupedDrop: HTMLElement;
  private readonly unlisted: HTMLElement;
  private readonly expanded = new Set<string>();
  private readonly ownedCache = new Map<RoomId, readonly OwnedState[]>();
  private readonly inFlight = new Set<RoomId>();
  private readonly rowMembers = new WeakMap<HTMLElement, readonly number[]>();
  private readonly rowRoomMembers = new WeakMap<HTMLElement, readonly RoomId[]>();
  private readonly keyTipOffs: (() => void)[] = [];
  private cacheDesign: api.Design | null = null;
  private cacheCompanion: api.Companion | null = null;
  private view: SceneOutlinerView;
  private modsFilter = false;
  private sortByCost = false;
  private rows: readonly SceneOutlinerRow[] = [];
  private activeGroupKey: string | null = null;
  private keyAt: string | null = null;
  private renaming: { readonly kind: 'part' | 'room' | 'group'; readonly key: string; readonly input: HTMLInputElement } | null = null;
  private disposed = false;

  constructor(private readonly opts: SceneOutlinerOptions) {
    this.view = opts.mode === 'model' ? 'collections' : 'rooms';
    this.element = document.createElement('div');
    this.element.className = `sol-root sol-${opts.mode}`;
    this.element.tabIndex = -1;

    // Search + shared [Collections | Rooms] pill toggle.
    const top = document.createElement('div');
    top.className = 'sol-top';
    this.filterBox = document.createElement('input');
    this.filterBox.type = 'search';
    this.filterBox.className = 'sol-search';
    this.filterBox.placeholder = TEXT.outliner.filter;
    this.filterBox.title = TEXT.outliner.filterTip;
    this.filterBox.addEventListener('input', () => this.update());
    top.append(this.filterBox);

    this.modsFilterBtn = document.createElement('button');
    this.modsFilterBtn.type = 'button';
    this.modsFilterBtn.className = 'sol-filter-chip';
    this.modsFilterBtn.dataset.filter = 'mods';
    this.modsFilterBtn.textContent = 'Mods';
    this.modsFilterBtn.title = 'Show only parts with mod objects, displays, motion, lights, or custom rigs.';
    this.modsFilterBtn.setAttribute('aria-pressed', 'false');
    this.modsFilterBtn.addEventListener('mousedown', (e) => e.preventDefault());
    this.modsFilterBtn.addEventListener('click', () => {
      this.blurSearch();
      this.modsFilter = !this.modsFilter;
      this.modsFilterBtn.classList.toggle('active', this.modsFilter);
      this.modsFilterBtn.setAttribute('aria-pressed', String(this.modsFilter));
      this.update();
    });
    top.append(this.modsFilterBtn);

    const pills = document.createElement('div');
    pills.className = 'sol-pills';
    for (const id of ['collections', 'rooms'] as const) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'sol-pill';
      b.dataset.view = id;
      b.textContent = id === 'collections' ? TEXT.outliner.collectionsView : TEXT.outliner.roomsView;
      b.title = id === 'collections' ? TEXT.outliner.collectionsViewTip : TEXT.outliner.roomsViewTip;
      b.addEventListener('mousedown', (e) => e.preventDefault());
      b.addEventListener('click', () => {
        this.blurSearch();
        this.activeGroupKey = null;
        this.keyAt = null;
        this.view = id;
        for (const sib of pills.querySelectorAll('button')) sib.classList.toggle('active', sib === b);
        this.syncChrome();
        this.update();
      });
      if (id === this.view) b.classList.add('active');
      pills.append(b);
    }
    top.append(pills);
    this.element.append(top);

    // [Group] [Ungroup] action bar visible in Collections view on both Model and Interior.
    this.groupBar = document.createElement('div');
    this.groupBar.className = 'sol-group-bar';
    const mkActionBtn = (
      action: 'group' | 'ungroup',
      label: string,
      defaultTip: string,
      canFn?: () => boolean | string,
      runFn?: () => void,
    ): HTMLButtonElement => {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'sol-btn';
      b.dataset.action = action;
      b.textContent = label;
      b.title = defaultTip;
      b.addEventListener('mousedown', (e) => e.preventDefault());
      b.addEventListener('click', () => {
        this.blurSearch();
        const can = canFn?.();
        if (typeof can === 'string') {
          this.opts.onStatus?.(can);
          return;
        }
        if (can === false) return;
        runFn?.();
      });
      return b;
    };
    this.groupBtn = mkActionBtn('group', TEXT.actions['object.group'], TEXT.outliner.groupTip, opts.canGroup, opts.onGroup);
    this.ungroupBtn = mkActionBtn('ungroup', TEXT.actions['object.ungroup'], TEXT.outliner.ungroupTip, opts.canUngroup, opts.onUngroup);
    this.groupBar.append(this.groupBtn, this.ungroupBtn);
    this.element.append(this.groupBar);

    // Rooms-locked banner (shown in Rooms view when the companion holds an unreadable or newer room schema).
    this.lockedNote = document.createElement('p');
    this.lockedNote.className = 'sol-locked message';
    this.lockedNote.hidden = true;
    this.element.append(this.lockedNote);

    // Floor stepper (placed before sortRow so Tab from the last input in Interior lands on the tree).
    if (opts.mode === 'interior' && opts.floors) {
      const t = TEXT.interior.floors;
      const bar = document.createElement('div');
      bar.className = 'sol-floors seg';
      const mkFloorBtn = (text: string, onClick: () => void): HTMLButtonElement => {
        const b = document.createElement('button');
        b.type = 'button';
        b.textContent = text;
        b.addEventListener('mousedown', (e) => e.preventDefault());
        b.addEventListener('click', () => {
          this.blurSearch();
          onClick();
        });
        return b;
      };
      const up = mkFloorBtn('\u25b2', () => this.opts.onStepFloor?.(1));
      const down = mkFloorBtn('\u25bc', () => this.opts.onStepFloor?.(-1));
      for (const [b, action, label] of [[up, 'floor.up', t.up], [down, 'floor.down', t.down]] as const) {
        b.setAttribute('aria-label', label);
        if (opts.keyTip && opts.keymap) {
          const tip = (): string => [label, ...opts.keymap!().filter((k) => k.action === action && k.chords.length > 0).map((k) => shownOf(k, undefined, opts.keymap!()))].join('\n');
          this.keyTipOffs.push(opts.keyTip(b, tip));
        } else {
          b.title = label;
        }
      }
      const whole = mkFloorBtn(t.whole, () => this.opts.onShowWholeShip?.());
      whole.title = t.wholeTip;
      bar.append(up, down, whole);
      this.floorBar = bar;
      this.floorUp = up;
      this.floorDown = down;
      this.floorWhole = whole;
      this.element.append(bar);
    }

    // Interior-only Sort by cost checkbox (shown in Rooms view).
    if (opts.mode === 'interior') {
      const sortRow = document.createElement('label');
      sortRow.className = 'sol-sort-row';
      const cb = document.createElement('input');
      cb.type = 'checkbox';
      cb.addEventListener('change', () => {
        this.sortByCost = cb.checked;
        this.opts.onToggleCost?.(cb.checked);
        this.update();
      });
      sortRow.append(cb, document.createTextNode(TEXT.outliner.sortByCost));
      this.sortRow = sortRow;
      this.element.append(sortRow);
    }

    // Root "Ungrouped" drop target shown during drag in Collections view.
    this.ungroupedDrop = document.createElement('div');
    this.ungroupedDrop.className = 'sol-ungrouped-drop';
    this.ungroupedDrop.dataset.drop = 'ungrouped';
    this.ungroupedDrop.textContent = TEXT.outliner.ungroupedDrop;
    this.ungroupedDrop.hidden = true;
    this.ungroupedDrop.addEventListener('dragover', (e) => {
      e.preventDefault();
      this.ungroupedDrop.classList.add('drag-over');
    });
    this.ungroupedDrop.addEventListener('dragleave', () => this.ungroupedDrop.classList.remove('drag-over'));
    this.ungroupedDrop.addEventListener('drop', (e) => {
      e.preventDefault();
      this.ungroupedDrop.classList.remove('drag-over');
      this.ungroupedDrop.hidden = true;
      const ids = readDraggedPartIds(e.dataTransfer);
      if (ids.length > 0) this.opts.onDropPartToGroup?.(ids, null);
    });
    this.element.append(this.ungroupedDrop);

    // Exterior / "No Room" drop target shown during eligible drag in Rooms view.
    this.noRoomDrop = document.createElement('div');
    this.noRoomDrop.className = 'sol-no-room-drop';
    this.noRoomDrop.dataset.drop = 'no-room';
    this.noRoomDrop.textContent = TEXT.outliner.noRoomDrop;
    this.noRoomDrop.hidden = true;
    this.noRoomDrop.addEventListener('dragover', (e) => {
      e.preventDefault();
      this.noRoomDrop.classList.add('drag-over');
    });
    this.noRoomDrop.addEventListener('dragleave', () => this.noRoomDrop.classList.remove('drag-over'));
    this.noRoomDrop.addEventListener('drop', (e) => {
      e.preventDefault();
      this.noRoomDrop.classList.remove('drag-over');
      this.noRoomDrop.hidden = true;
      const ids = readDraggedPartIds(e.dataTransfer);
      if (ids.length > 0) this.opts.onDropPartToRoom(ids, null);
    });
    this.element.append(this.noRoomDrop);

    // Virtualized scroll viewport with ARIA tree semantics.
    this.viewport = document.createElement('div');
    this.viewport.className = 'sol-viewport';
    this.viewport.setAttribute('role', 'tree');
    this.viewport.setAttribute('aria-multiselectable', 'true');
    this.viewport.tabIndex = 0;
    const initialHeight = opts.viewportHeight ?? savedHeight ?? DEFAULT_HEIGHT_PX;
    this.viewport.style.height = `${initialHeight}px`;
    this.spacer = document.createElement('div');
    this.spacer.className = 'sol-spacer';
    this.list = document.createElement('div');
    this.list.className = 'sol-list';
    this.spacer.append(this.list);
    this.viewport.append(this.spacer);
    this.viewport.addEventListener('scroll', () => this.renderWindow());
    this.viewport.addEventListener('keydown', (e) => this.handleTreeKey(e));
    this.element.append(this.viewport);

    // Drag-resize handle below viewport.
    const handle = document.createElement('div');
    handle.className = 'sol-resize';
    handle.title = TEXT.outliner.taller;
    handle.addEventListener('mousedown', (e) => {
      e.preventDefault();
      const startY = e.clientY;
      const startH = this.viewport.clientHeight || initialHeight;
      const onMove = (ev: MouseEvent) => {
        const next = Math.max(LEAST_PX, startH + (ev.clientY - startY));
        savedHeight = next;
        this.viewport.style.height = `${next}px`;
        this.renderWindow();
      };
      const onUp = () => {
        window.removeEventListener('mousemove', onMove);
        window.removeEventListener('mouseup', onUp);
      };
      window.addEventListener('mousemove', onMove);
      window.addEventListener('mouseup', onUp);
    });
    this.element.append(handle);

    // Unlisted game-parts footer.
    this.unlisted = document.createElement('div');
    this.unlisted.className = 'sol-unlisted';
    this.unlisted.hidden = true;
    this.element.append(this.unlisted);

    // Keyboard shortcuts: Delete on selected Room row (Model), F2 rename.
    this.element.addEventListener('keydown', (e) => {
      if (this.renaming) return;
      if (e.key === RENAME_KEY && document.activeElement !== this.filterBox) {
        if (this.activeGroupKey !== null && this.opts.onRenameGroup) {
          const gRow = this.rows.find((x): x is Extract<SceneOutlinerRow, { kind: 'group' }> => x.kind === 'group' && !x.isRoomGroup && x.groupKey === this.activeGroupKey);
          if (gRow) {
            e.preventDefault();
            this.startRename('group', gRow.groupKey, gRow.name);
            return;
          }
        }
        const parts = this.opts.selectedParts();
        const rooms = this.opts.selectedRooms();
        // Check room rename first: selecting a room in Model mode also selects its owned parts.
        if (rooms.length === 1 && this.opts.onRenameRoom) {
          const id = rooms[0]!;
          const r = this.opts.rooms().find((x) => x.id === id);
          if (r) {
            e.preventDefault();
            this.startRename('room', id, r.name);
          }
        } else if (parts.length === 1 && this.opts.onRenamePart) {
          const id = parts[0]!;
          const p = this.opts.parts().find((x) => x.id === id);
          if (p) {
            e.preventDefault();
            this.startRename('part', String(id), p.label);
          }
        }
        return;
      }
      if (this.opts.mode === 'model' && document.activeElement !== this.filterBox) {
        const hit = actionFor({ code: e.code || e.key, ctrl: Boolean(ctrlHeld(e)), shift: Boolean(e.shiftKey), alt: Boolean(e.altKey) }, ['object'], this.opts.keymap?.() ?? KEYMAP);
        if (hit === 'object.delete') {
          const rooms = this.opts.selectedRooms();
          if (rooms.length > 0) {
            e.preventDefault();
            e.stopPropagation();
            this.opts.onDeleteRoom(rooms);
          }
        }
      }
    });

    this.syncChrome();
    this.update();
  }

  /** Ordered part IDs currently visible in the flattened tree (for Shift+click range selection). */
  visiblePartIds(): readonly number[] {
    const out: number[] = [];
    for (const r of this.rows) {
      if (r.kind === 'part') out.push(r.part.id);
    }
    return out;
  }

  /** Updates FloorSteps visibility and button enabled state without rebuilding the tree. */
  syncFloors(): void {
    if (this.disposed || !this.floorBar || !this.floorUp || !this.floorDown || !this.floorWhole || !this.opts.floors) return;
    const { floors, floor, hasFloors } = this.opts.floors();
    this.floorBar.hidden = this.view !== 'rooms' || !hasFloors;
    this.floorWhole.disabled = floor === null;
    this.floorUp.disabled = floor !== null && !floors.some((f) => f.z > floor + SAME_FLOOR_FT);
    this.floorDown.disabled = floor !== null && !floors.some((f) => f.z < floor - SAME_FLOOR_FT);
  }

  /** Updates Group/Ungroup unavailable states and tooltips using aria-disabled so clicks still report status. */
  syncActions(): void {
    if (this.disposed) return;
    const apply = (btn: HTMLButtonElement, canFn: (() => boolean | string) | undefined, defaultTip: string): void => {
      const res = canFn?.();
      const enabled = res === undefined || res === true;
      btn.classList.toggle('is-disabled', !enabled);
      btn.setAttribute('aria-disabled', String(!enabled));
      btn.title = typeof res === 'string' ? res : defaultTip;
    };
    apply(this.groupBtn, this.opts.canGroup, TEXT.outliner.groupTip);
    apply(this.ungroupBtn, this.opts.canUngroup, TEXT.outliner.ungroupTip);
  }

  /** Updates `.selected`, `.partial`, and `.active` classes and ARIA states on drawn rows without rebuilding the tree. */
  refreshSelection(): void {
    if (this.disposed) return;
    const selList = this.opts.selectedParts();
    const selParts = new Set(selList);
    const active = this.opts.activePart ? this.opts.activePart() : (selList.length ? selList[selList.length - 1]! : null);
    const selRoomList = this.opts.selectedRooms();
    const selRooms = new Set(selRoomList);
    const activeRoom = this.opts.activeRoom ? this.opts.activeRoom() : (selRoomList.length ? selRoomList[selRoomList.length - 1]! : null);
    const partById = new Map<number, ScenePartInfo>();
    for (const p of this.opts.parts()) partById.set(p.id, p);

    let activeDesc: string | null = null;
    for (const el of this.list.querySelectorAll('.sol-row')) {
      const html = el as HTMLElement;
      const pid = html.dataset.partId;
      const rid = html.dataset.roomId;
      const gkey = html.dataset.groupKey;
      const subkey = html.dataset.subgroupKey;
      if (pid !== undefined) {
        const id = Number(pid);
        const on = selParts.has(id);
        html.classList.toggle('selected', on);
        html.classList.toggle('active', active !== null && id === active);
        html.setAttribute('aria-selected', String(on));
      } else if (rid !== undefined) {
        const on = selRooms.has(rid);
        const isAct = activeRoom !== null && rid === activeRoom;
        html.classList.toggle('selected', on);
        html.classList.toggle('active', isAct);
        html.setAttribute('aria-selected', String(on));
        if (isAct && html.id) activeDesc = html.id;
      } else if (gkey !== undefined) {
        const st = html.dataset.groupKind === 'room'
          ? selectionStateForRooms(this.rowRoomMembers.get(html) ?? [], selRooms)
          : selectionStateForMembers(this.rowMembers.get(html) ?? [], selParts, partById);
        html.classList.toggle('selected', st === 'all');
        html.classList.toggle('partial', st === 'partial');
        html.setAttribute('aria-selected', String(st === 'all'));
        const dot = html.querySelector('.sol-partial-dot') as HTMLElement | null;
        if (dot) dot.hidden = st !== 'partial';
      } else if (subkey !== undefined) {
        const members = this.rowMembers.get(html) ?? [];
        const st = selectionStateForMembers(members, selParts, partById);
        html.classList.toggle('selected', st === 'all');
        html.classList.toggle('partial', st === 'partial');
        html.setAttribute('aria-selected', String(st === 'all'));
        const dot = html.querySelector('.sol-partial-dot') as HTMLElement | null;
        if (dot) dot.hidden = st !== 'partial';
      }
    }
    if (activeDesc !== null) this.viewport.setAttribute('aria-activedescendant', activeDesc);
    else this.viewport.removeAttribute?.('aria-activedescendant');
    this.syncActions();
  }

  private syncLocked(): void {
    const msg = this.view === 'rooms' ? (this.opts.lockedMessage?.() ?? null) : null;
    this.lockedNote.textContent = msg ?? '';
    this.lockedNote.hidden = msg === null;
  }

  private syncChrome(): void {
    this.groupBar.hidden = this.view !== 'collections';
    if (this.sortRow) this.sortRow.hidden = this.view !== 'rooms';
    this.viewport.setAttribute('aria-label', this.view === 'rooms' ? TEXT.interior.rooms.list : TEXT.outliner.group);
    this.noRoomDrop.hidden = true;
    this.ungroupedDrop.hidden = true;
    this.syncFloors();
    this.syncLocked();
  }

  private blurSearch(): void {
    if (document.activeElement === this.filterBox) this.filterBox.blur();
  }

  private revealRow(key: string): void {
    const i = this.rows.findIndex((r) => r.key === key);
    if (i < 0) return;
    const top = i * ROW_PX;
    const high = this.opts.viewportHeight ?? (this.viewport.clientHeight || DEFAULT_HEIGHT_PX);
    if (top < this.viewport.scrollTop) this.viewport.scrollTop = top;
    else if (high > 0 && top + ROW_PX > this.viewport.scrollTop + high) this.viewport.scrollTop = top + ROW_PX - high;
    this.renderWindow();
  }

  private pickRoomGroup(row: Extract<SceneOutlinerRow, { kind: 'group' }>, mods: { readonly ctrl: boolean; readonly shift: boolean }): void {
    const ids = row.memberRoomIds ?? [];
    if (ids.length === 0) return;
    this.opts.onPickRoomGroup?.(row.groupKey, ids, mods);
  }

  private handleTreeKey(e: KeyboardEvent): void {
    if (this.renaming) return;
    if (e.target !== this.viewport || e.ctrlKey || e.altKey || e.metaKey) return;
    if (this.opts.canUseKeys && !this.opts.canUseKeys()) return;
    const stops = this.rows.filter((r): r is Extract<SceneOutlinerRow, { kind: 'room' | 'group' | 'part' }> => r.kind === 'room' || r.kind === 'group' || r.kind === 'part');
    if (stops.length === 0) return;
    const selList = this.opts.selectedParts();
    const activePart = this.opts.activePart ? this.opts.activePart() : (selList.length ? selList[selList.length - 1]! : null);
    const selRoomList = this.opts.selectedRooms();
    const activeRoom = this.opts.activeRoom ? this.opts.activeRoom() : (selRoomList.length ? selRoomList[selRoomList.length - 1]! : null);
    const activeRowKey = this.activeGroupKey !== null
      ? (this.view === 'rooms' ? `rgroup:${this.activeGroupKey}` : `group:${this.activeGroupKey}`)
      : this.view === 'rooms' && activeRoom !== null
        ? `room:${activeRoom}`
        : activePart !== null
          ? (stops.find((x) => x.kind === 'part' && x.part.id === activePart)?.key ?? null)
          : null;
    const now = Math.max(stops.findIndex((x) => x.key === this.keyAt), stops.findIndex((x) => x.key === activeRowKey && this.keyAt === null));
    const here = stops[now];
    // Clicked with the mouse, the tree leaves Home to the 3D view.
    if (e.key === 'Home' && pressed(this.viewport)) return;
    const to = e.key === 'ArrowDown' ? now + 1
      : e.key === 'ArrowUp' ? (now < 0 ? stops.length - 1 : now - 1)
        : e.key === 'Home' ? 0
          : e.key === 'End' ? stops.length - 1
            : undefined;
    if (to !== undefined) {
      const target = stops[Math.min(Math.max(to, 0), stops.length - 1)];
      if (!target) return;
      if (target.kind === 'room') {
        this.activeGroupKey = null;
        this.opts.onPickRoom(target.room.id, { ctrl: false, shift: false });
      } else if (target.kind === 'part') {
        this.activeGroupKey = null;
        this.opts.onPickPart(target.part.id, { ctrl: false, shift: false });
      } else if (target.isRoomGroup) {
        this.activeGroupKey = null;
        this.pickRoomGroup(target, { ctrl: false, shift: false });
      } else {
        this.activeGroupKey = target.groupKey;
        this.opts.onPickGroup?.(target.groupKey, target.memberIds, { ctrl: false, shift: false });
      }
      this.keyAt = target.key;
      this.revealRow(target.key);
    } else if ((e.key === 'ArrowRight' || e.key === 'ArrowLeft') && here?.kind === 'group') {
      if (here.open !== (e.key === 'ArrowRight')) {
        const k = here.isRoomGroup ? `rgroup:${here.groupKey}` : `group:${here.groupKey}`;
        if (this.expanded.has(k)) this.expanded.delete(k);
        else this.expanded.add(k);
        this.update();
      }
    } else if ((e.key === 'ArrowRight' || e.key === 'ArrowLeft') && here?.kind === 'room' && here.hasChildren) {
      if (here.open !== (e.key === 'ArrowRight')) {
        if (this.expanded.has(here.room.id)) {
          this.expanded.delete(here.room.id);
        } else {
          this.expanded.add(here.room.id);
          this.ensureOwned(here.room.id);
        }
        this.update();
      }
    } else if (e.key === 'Enter' || e.key === RENAME_KEY) {
      if (!here) return;
      if (here.kind === 'group' && !here.isRoomGroup && this.opts.onRenameGroup) {
        this.startRename('group', here.groupKey, here.name);
      } else if (here.kind === 'room' && this.opts.onRenameRoom) {
        this.startRename('room', here.room.id, here.room.name);
      } else if (here.kind === 'part' && this.opts.onRenamePart) {
        this.startRename('part', String(here.part.id), here.part.label);
      } else {
        return;
      }
    } else {
      return;
    }
    e.preventDefault();
    e.stopPropagation();
  }

  private syncCache(): void {
    const { design, companion } = this.opts.host();
    if (design !== this.cacheDesign || companion !== this.cacheCompanion) {
      if (design !== this.cacheDesign) {
        this.activeGroupKey = null;
        this.keyAt = null;
      }
      this.cacheDesign = design;
      this.cacheCompanion = companion;
      this.ownedCache.clear();
      this.inFlight.clear();
    }
  }

  private ensureOwned(roomId: RoomId): void {
    if (this.ownedCache.has(roomId) || this.inFlight.has(roomId)) return;
    const design = this.cacheDesign;
    const companion = this.cacheCompanion;
    this.inFlight.add(roomId);
    void this.opts.requestOwned(roomId).then((states) => {
      if (this.disposed) return;
      if (this.cacheDesign !== design || this.cacheCompanion !== companion) return;
      this.inFlight.delete(roomId);
      if (states === null) return;
      this.ownedCache.set(roomId, states);
      this.update();
    });
  }

  private startRename(kind: 'part' | 'room' | 'group', key: string, current: string): void {
    if (kind === 'part') {
      const id = Number(key);
      if (!this.rows.some((r) => r.kind === 'part' && r.part.id === id)) {
        const groups = (this.opts.host().companion.groups ?? {}) as Readonly<Record<string, PartGroupEntry>>;
        let opened = false;
        for (const [gk, g] of Object.entries(groups)) {
          if (g.parts.includes(id)) {
            let cur: string | undefined = gk;
            const seen = new Set<string>();
            while (cur && Object.hasOwn(groups, cur) && !seen.has(cur)) {
              seen.add(cur);
              const expKey = `group:${cur}`;
              if (!this.expanded.has(expKey)) {
                this.expanded.add(expKey);
                opened = true;
              }
              cur = groups[cur]!.within;
            }
          }
        }
        if (opened) this.update();
      }
    }
    this.renaming = { kind, key, input: document.createElement('input') };
    this.renderWindow();
    const input = this.renaming.input;
    input.value = current;
    input.focus?.();
    input.select?.();
  }

  private finishRename(commit: boolean): void {
    const r = this.renaming;
    if (!r) return;
    this.renaming = null;
    if (commit) {
      const next = r.input.value;
      if (r.kind === 'part') this.opts.onRenamePart?.(Number(r.key), next);
      else if (r.kind === 'room') this.opts.onRenameRoom?.(r.key, next);
      else this.opts.onRenameGroup?.(r.key, next);
    }
    this.update();
  }

  update(): void {
    if (this.disposed) return;
    this.syncCache();
    const { companion } = this.opts.host();
    const allGroups = (companion.groups ?? {}) as Readonly<Record<string, PartGroupEntry>>;
    if (this.activeGroupKey !== null && !Object.hasOwn(allGroups, this.activeGroupKey)) {
      this.activeGroupKey = null;
    }
    const roomGroups: Record<string, PartGroupEntry> = {};
    const partGroups: Record<string, PartGroupEntry> = {};
    for (const [k, g] of Object.entries(allGroups)) {
      if ((g.rooms?.length ?? 0) > 0) roomGroups[k] = g;
      if (g.parts.length > 0 || (g.rooms?.length ?? 0) === 0) partGroups[k] = g;
    }
    const allParts = this.opts.parts();
    const allRooms = this.opts.rooms();
    const partsForTree = this.modsFilter ? allParts.filter((p) => isModTagGroup(p.group)) : allParts;
    const modPartIds = this.modsFilter ? new Set(partsForTree.map((p) => p.id)) : null;
    const roomsForTree = modPartIds
      ? allRooms.filter((r) => [...r.own, ...r.contents, ...r.lining, ...r.walked, ...r.lights].some((id) => modPartIds.has(id)))
      : allRooms;
    this.rows = buildSceneTree({
      mode: this.opts.mode,
      view: this.view,
      search: this.filterBox.value,
      showGameParts: this.opts.showGameParts(),
      sortByCost: this.sortByCost,
      rooms: roomsForTree,
      roomGroups,
      partGroups,
      parts: partsForTree,
      expanded: this.expanded,
      ownedByRoom: this.ownedCache,
      costBytes: this.opts.costBytes?.(),
      entrances: this.modsFilter ? [] : this.opts.entrances?.(),
      lifts: this.modsFilter ? [] : this.opts.lifts?.(),
      linkPartIds: collectLinkPartIds(companion),
    });
    this.spacer.style.height = `${this.rows.length * ROW_PX}px`;
    this.renderWindow();
    this.renderUnlisted();
    this.syncFloors();
    this.syncLocked();
    this.syncActions();
  }

  private renderUnlisted(): void {
    if (this.opts.showGameParts() || !this.opts.onToggleGameParts) {
      this.unlisted.hidden = true;
      return;
    }
    const hiddenCount = this.opts.parts().filter((p) => p.gameKind !== null).length;
    if (hiddenCount === 0) {
      this.unlisted.hidden = true;
      return;
    }
    this.unlisted.hidden = false;
    this.unlisted.replaceChildren();
    const txt = document.createElement('span');
    txt.textContent = TEXT.outliner.gamePartsHidden(hiddenCount);
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'sol-btn';
    btn.textContent = TEXT.outliner.showGameParts;
    btn.addEventListener('mousedown', (e) => e.preventDefault());
    btn.addEventListener('click', () => {
      this.blurSearch();
      this.opts.onToggleGameParts?.();
    });
    this.unlisted.append(txt, btn);
  }

  private renderWindow(): void {
    const height = this.opts.viewportHeight ?? (this.viewport.clientHeight || DEFAULT_HEIGHT_PX);
    const scrollTop = this.viewport.scrollTop;
    const first = Math.max(0, Math.floor(scrollTop / ROW_PX) - OVERSCAN);
    const last = Math.min(this.rows.length, Math.ceil((scrollTop + height) / ROW_PX) + OVERSCAN);
    const selList = this.opts.selectedParts();
    const selParts = new Set(selList);
    const active = this.opts.activePart ? this.opts.activePart() : (selList.length ? selList[selList.length - 1]! : null);
    const selRoomList = this.opts.selectedRooms();
    const selRooms = new Set(selRoomList);
    const activeRoom = this.opts.activeRoom ? this.opts.activeRoom() : (selRoomList.length ? selRoomList[selRoomList.length - 1]! : null);
    const roomById = new Map<RoomId, RoomListRow>();
    for (const r of this.opts.rooms()) roomById.set(r.id, r);
    const partById = new Map<number, ScenePartInfo>();
    for (const p of this.opts.parts()) partById.set(p.id, p);

    this.list.style.transform = `translateY(${first * ROW_PX}px)`;
    this.viewport.removeAttribute?.('aria-activedescendant');
    const nodes: HTMLElement[] = [];
    for (let i = first; i < last; i++) {
      const row = this.rows[i]!;
      if (row.kind === 'room' && row.open) this.ensureOwned(row.room.id);
      nodes.push(this.makeRow(row, selParts, active, selRooms, activeRoom, roomById, partById));
    }
    this.list.replaceChildren(...nodes);
  }

  private attachRenameInput(el: HTMLElement, kind: 'part' | 'room' | 'group', key: string, current: string): HTMLElement {
    const input = this.renaming!.input;
    input.type = 'text';
    input.className = 'sol-rename-input';
    input.title = kind === 'group' ? TEXT.outliner.groupRenameTip : TEXT.outliner.renameTip;
    input.value = current;
    input.addEventListener('keydown', (e) => {
      e.stopPropagation();
      if (e.key === 'Enter') {
        e.preventDefault();
        this.finishRename(true);
      } else if (e.key === 'Escape') {
        e.preventDefault();
        this.finishRename(false);
      }
    });
    input.addEventListener('blur', () => {
      if (this.renaming && this.renaming.kind === kind && this.renaming.key === key) {
        this.finishRename(true);
      }
    });
    el.append(input);
    return el;
  }

  private makeFlagButtons(
    memberIds: readonly number[],
    partById: ReadonlyMap<number, ScenePartInfo>,
    eyeTip: string,
    lockTip: string,
  ): [HTMLButtonElement, HTMLButtonElement] {
    const memberParts: ScenePartInfo[] = [];
    for (const id of memberIds) {
      const info = partById.get(id);
      if (info) memberParts.push(info);
    }
    const allHidden = memberParts.length > 0 && memberParts.every((p) => p.hidden);
    const allLocked = memberParts.length > 0 && memberParts.every((p) => p.locked);

    const eye = document.createElement('button');
    eye.type = 'button';
    eye.className = 'sol-icon-btn';
    eye.dataset.action = 'shown';
    eye.title = eyeTip;
    eye.textContent = allHidden ? '\u25cb' : '\u25cf';
    eye.addEventListener('mousedown', (e) => e.preventDefault());
    eye.addEventListener('click', (e) => {
      e.stopPropagation();
      this.blurSearch();
      this.opts.onToggleFlag?.(memberIds, 'hidden', !allHidden);
    });

    const lock = document.createElement('button');
    lock.type = 'button';
    lock.className = 'sol-icon-btn';
    lock.dataset.action = 'locked';
    lock.title = lockTip;
    lock.textContent = allLocked ? '\ud83d\udd12' : '\ud83d\udd13';
    lock.addEventListener('mousedown', (e) => e.preventDefault());
    lock.addEventListener('click', (e) => {
      e.stopPropagation();
      this.blurSearch();
      this.opts.onToggleFlag?.(memberIds, 'locked', !allLocked);
    });

    return [eye, lock];
  }

  private makeRow(
    row: SceneOutlinerRow,
    selParts: ReadonlySet<number>,
    activePart: number | null,
    selRooms: ReadonlySet<RoomId>,
    activeRoom: RoomId | null,
    roomById: ReadonlyMap<RoomId, RoomListRow>,
    partById: ReadonlyMap<number, ScenePartInfo>,
  ): HTMLElement {
    const el = document.createElement('div');
    el.id = domIdForRow(row.key);
    el.className = `sol-row sol-kind-${row.kind}`;
    el.style.height = `${ROW_PX}px`;

    if (row.kind === 'sectionHeader') {
      el.setAttribute('role', 'presentation');
      el.textContent = row.label;
      return el;
    }
    if (row.kind === 'entrance' || row.kind === 'lift') {
      el.setAttribute('role', 'treeitem');
      el.setAttribute('aria-selected', 'false');
      el.textContent = row.kind === 'entrance' ? wayWords(row.link) : row.name;
      el.addEventListener('mousedown', () => this.blurSearch());
      if (row.kind === 'entrance' && this.opts.onSelectLink) {
        el.addEventListener('click', () => {
          this.activeGroupKey = null;
          this.keyAt = null;
          this.blurSearch();
          this.opts.onSelectLink?.(row.link);
        });
      } else if (row.kind === 'lift' && this.opts.onSelectLift) {
        el.addEventListener('click', () => {
          this.activeGroupKey = null;
          this.keyAt = null;
          this.blurSearch();
          this.opts.onSelectLift?.(row.lift);
        });
      }
      return el;
    }

    el.setAttribute('role', 'treeitem');
    el.style.paddingLeft = `${4 + row.depth * STEP_PX}px`;
    el.addEventListener('mousedown', (e) => {
      if (!(e.target instanceof HTMLInputElement)) this.blurSearch();
    });

    if (row.kind === 'room') {
      const r = row.room;
      const isSelected = selRooms.has(r.id);
      const isActive = activeRoom !== null && r.id === activeRoom;
      el.dataset.roomId = r.id;
      el.classList.toggle('selected', isSelected);
      el.classList.toggle('active', isActive);
      el.setAttribute('aria-selected', String(isSelected));
      if (row.hasChildren) el.setAttribute('aria-expanded', String(row.open));
      if (isActive) this.viewport.setAttribute('aria-activedescendant', el.id);
      const chev = document.createElement('button');
      chev.type = 'button';
      chev.className = 'sol-chev';
      chev.dataset.action = 'expand';
      chev.textContent = row.hasChildren ? (row.open ? '\u25be' : '\u25b8') : '';
      chev.addEventListener('mousedown', (e) => e.preventDefault());
      chev.addEventListener('click', (e) => {
        e.stopPropagation();
        this.blurSearch();
        if (this.expanded.has(r.id)) {
          this.expanded.delete(r.id);
        } else {
          this.expanded.add(r.id);
          this.ensureOwned(r.id);
        }
        this.update();
      });
      el.append(chev);
      if (this.renaming?.kind === 'room' && this.renaming.key === r.id) {
        return this.attachRenameInput(el, 'room', r.id, r.name);
      }
      const label = document.createElement('span');
      label.className = 'sol-label';
      label.textContent = r.name;
      if (this.opts.onRenameRoom) {
        label.addEventListener('dblclick', (e) => {
          e.stopPropagation();
          this.startRename('room', r.id, r.name);
        });
      }
      el.append(label);

      const roomGroup = r.gameGroup ?? '';
      const driftedName = roomGroup !== '' && roomGroup !== r.name;
      let hasMismatch = false;
      if (roomGroup !== '') {
        for (const id of [...r.own, ...r.contents]) {
          const cp = partById.get(id);
          if (cp && cp.typeName !== 'Hull' && !isModTagGroup(cp.group) && cp.group !== roomGroup) {
            hasMismatch = true;
            break;
          }
        }
      }
      if (this.opts.showGameParts() && driftedName) {
        const g = document.createElement('span');
        g.className = 'sol-badge sol-badge-group';
        g.textContent = TEXT.outliner.roomGroupChip(roomGroup);
        g.title = TEXT.outliner.roomGroupTip(r.name, roomGroup);
        el.append(g);
      }
      if (this.opts.onSyncRoomGroups && r.key !== null && (hasMismatch || driftedName)) {
        const sync = document.createElement('button');
        sync.type = 'button';
        sync.className = 'sol-badge sol-badge-warn';
        sync.dataset.action = 'sync-groups';
        sync.textContent = TEXT.outliner.syncGroups;
        sync.title = TEXT.outliner.syncGroupsTip;
        sync.addEventListener('mousedown', (e) => e.preventDefault());
        sync.addEventListener('click', (e) => {
          e.stopPropagation();
          this.blurSearch();
          this.opts.onSyncRoomGroups?.(r.id);
        });
        el.append(sync);
      }

      if (r.plan && r.plan.areaFt2 > 0) {
        const area = document.createElement('span');
        area.className = 'sol-meta';
        area.textContent = areaWords(r.plan.areaFt2, this.opts.units?.() ?? 'm');
        el.append(area);
      }
      if (r.worst) {
        const dot = document.createElement('span');
        dot.className = `sol-worst sol-${r.worst}`;
        dot.textContent = r.worst === 'error' ? '!' : '\u2022';
        el.append(dot);
      }
      if (this.opts.mode === 'interior' && this.opts.onStandInRoom) {
        const stand = document.createElement('button');
        stand.type = 'button';
        stand.className = 'sol-icon-btn';
        stand.title = TEXT.outliner.standHere;
        stand.append(icon('person'));
        stand.addEventListener('mousedown', (e) => e.preventDefault());
        stand.addEventListener('click', (e) => {
          e.stopPropagation();
          this.blurSearch();
          this.opts.onStandInRoom?.(r.id);
        });
        el.append(stand);
      }

      if (this.opts.onHoverRoom) {
        el.addEventListener('mouseenter', () => this.opts.onHoverRoom?.(r.id));
        el.addEventListener('mouseleave', () => this.opts.onHoverRoom?.(null));
      }
      el.addEventListener('click', (e) => {
        this.activeGroupKey = null;
        this.keyAt = null;
        this.blurSearch();
        this.opts.onPickRoom(r.id, { ctrl: Boolean(e.ctrlKey || e.metaKey), shift: Boolean(e.shiftKey) });
      });
      el.addEventListener('dragover', (e) => {
        e.preventDefault();
        el.classList.add('drag-over');
      });
      el.addEventListener('dragleave', () => el.classList.remove('drag-over'));
      el.addEventListener('drop', (e) => {
        e.preventDefault();
        el.classList.remove('drag-over');
        this.noRoomDrop.hidden = true;
        const ids = readDraggedPartIds(e.dataTransfer);
        if (ids.length > 0) this.opts.onDropPartToRoom(ids, r.id);
      });
      return el;
    }

    if (row.kind === 'group') {
      el.dataset.groupKey = row.groupKey;
      el.dataset.groupKind = row.isRoomGroup ? 'room' : 'part';
      if (row.isMixed) el.dataset.mixed = 'true';
      el.setAttribute('aria-expanded', String(row.open));
      let selState: GroupSelState;
      if (row.isRoomGroup) {
        const roomIds = row.memberRoomIds ?? [];
        this.rowRoomMembers.set(el, roomIds);
        selState = selectionStateForRooms(roomIds, selRooms);
      } else {
        this.rowMembers.set(el, row.memberIds);
        selState = selectionStateForMembers(row.memberIds, selParts, partById);
      }
      el.classList.toggle('selected', selState === 'all');
      el.classList.toggle('partial', selState === 'partial');
      el.setAttribute('aria-selected', String(selState === 'all'));

      const chev = document.createElement('button');
      chev.type = 'button';
      chev.className = 'sol-chev';
      chev.dataset.action = 'expand';
      chev.textContent = row.open ? '\u25be' : '\u25b8';
      chev.addEventListener('mousedown', (e) => e.preventDefault());
      chev.addEventListener('click', (e) => {
        e.stopPropagation();
        this.blurSearch();
        const k = row.isRoomGroup ? `rgroup:${row.groupKey}` : `group:${row.groupKey}`;
        if (this.expanded.has(k)) this.expanded.delete(k);
        else this.expanded.add(k);
        this.update();
      });
      el.append(chev);

      if (!row.isRoomGroup && this.renaming?.kind === 'group' && this.renaming.key === row.groupKey) {
        return this.attachRenameInput(el, 'group', row.groupKey, row.name);
      }

      const label = document.createElement('span');
      label.className = 'sol-label';
      label.textContent = `${row.name} (${row.count})`;
      if (!row.isRoomGroup && this.opts.onRenameGroup) {
        label.addEventListener('dblclick', (e) => {
          e.stopPropagation();
          this.startRename('group', row.groupKey, row.name);
        });
      }
      el.append(label);

      const partialDot = document.createElement('span');
      partialDot.className = 'sol-partial-dot';
      partialDot.title = TEXT.outliner.partialSelected;
      partialDot.hidden = selState !== 'partial';
      el.append(partialDot);

      if (!row.isRoomGroup) {
        if (this.opts.onToggleFlag && row.memberIds.length > 0) {
          const [eye, lock] = this.makeFlagButtons(row.memberIds, partById, TEXT.outliner.groupEyeTip, TEXT.outliner.groupLockTip);
          el.append(eye, lock);
        }
        el.addEventListener('click', (e) => {
          this.activeGroupKey = row.groupKey;
          this.keyAt = null;
          this.blurSearch();
          this.opts.onPickGroup?.(row.groupKey, row.memberIds, {
            ctrl: Boolean(e.ctrlKey || e.metaKey),
            shift: Boolean(e.shiftKey),
          });
        });
        if (this.opts.onDropPartToGroup) {
          el.addEventListener('dragover', (e) => {
            e.preventDefault();
            el.classList.add('drag-over');
          });
          el.addEventListener('dragleave', () => el.classList.remove('drag-over'));
          el.addEventListener('drop', (e) => {
            e.preventDefault();
            el.classList.remove('drag-over');
            this.ungroupedDrop.hidden = true;
            const ids = readDraggedPartIds(e.dataTransfer);
            if (ids.length > 0) this.opts.onDropPartToGroup?.(ids, row.groupKey);
          });
        }
      } else {
        el.addEventListener('click', (e) => {
          this.activeGroupKey = null;
          this.keyAt = null;
          this.blurSearch();
          this.pickRoomGroup(row, {
            ctrl: Boolean(e.ctrlKey || e.metaKey),
            shift: Boolean(e.shiftKey),
          });
        });
      }
      return el;
    }

    if (row.kind === 'subgroup') {
      el.dataset.subgroupKey = row.key;
      el.dataset.subgroup = row.subgroup;
      el.setAttribute('aria-expanded', String(row.open));
      this.rowMembers.set(el, row.memberIds);

      const selState = selectionStateForMembers(row.memberIds, selParts, partById);
      el.classList.toggle('selected', selState === 'all');
      el.classList.toggle('partial', selState === 'partial');
      el.setAttribute('aria-selected', String(selState === 'all'));

      const chev = document.createElement('button');
      chev.type = 'button';
      chev.className = 'sol-chev';
      chev.dataset.action = 'expand';
      chev.textContent = row.open ? '\u25be' : '\u25b8';
      chev.addEventListener('mousedown', (e) => e.preventDefault());
      chev.addEventListener('click', (e) => {
        e.stopPropagation();
        this.blurSearch();
        if (this.expanded.has(row.key)) this.expanded.delete(row.key);
        else this.expanded.add(row.key);
        this.update();
      });
      const label = document.createElement('span');
      label.className = 'sol-label';
      label.textContent = `${row.label} (${row.count})`;
      el.append(chev, label);

      const partialDot = document.createElement('span');
      partialDot.className = 'sol-partial-dot';
      partialDot.title = TEXT.outliner.partialSelected;
      partialDot.hidden = selState !== 'partial';
      el.append(partialDot);

      if (this.opts.onToggleFlag && row.memberIds.length > 0) {
        const [eye, lock] = this.makeFlagButtons(row.memberIds, partById, TEXT.outliner.subgroupEyeTip, TEXT.outliner.subgroupLockTip);
        el.append(eye, lock);
      }
      return el;
    }

    // Part row.
    const p = row.part;
    const isPartSelected = selParts.has(p.id);
    el.dataset.partId = String(p.id);
    el.setAttribute('aria-selected', String(isPartSelected));
    el.classList.toggle('selected', isPartSelected);
    el.classList.toggle('active', activePart !== null && p.id === activePart);
    el.classList.toggle('is-hidden', p.hidden);
    el.classList.toggle('is-locked', p.locked);

    const draggable = this.view === 'collections' ? Boolean(this.opts.onDropPartToGroup) : isEligibleForRoom(p.typeName);
    el.draggable = draggable;
    if (draggable) {
      el.addEventListener('dragstart', (e) => {
        const curSel = this.opts.selectedParts();
        const dragged = curSel.includes(p.id) && curSel.length > 1 ? curSel : [p.id];
        e.dataTransfer?.setData(DRAG_PART_MIME, String(p.id));
        e.dataTransfer?.setData(DRAG_PARTS_MIME, JSON.stringify(dragged));
        if (this.view === 'collections' && this.opts.onDropPartToGroup) {
          this.ungroupedDrop.hidden = false;
        } else if (this.view === 'rooms' && isEligibleForRoom(p.typeName)) {
          this.noRoomDrop.hidden = false;
        }
      });
      el.addEventListener('dragend', () => {
        this.noRoomDrop.hidden = true;
        this.ungroupedDrop.hidden = true;
      });
    }

    const hasCustomName = Boolean(nameIn(this.opts.host().companion, p.id)?.trim());
    const modInfo = deriveModOutlinerInfo(p.group, hasCustomName, this.opts.registry?.());
    if (modInfo) {
      el.append(createModIconSvg(modInfo.icon));
    } else if (p.gameKind !== null) {
      const dot = document.createElement('span');
      dot.className = 'sol-kind-dot';
      dot.textContent = '\u25cf';
      dot.style.color = `#${kindLook(p.gameKind).color.toString(16).padStart(6, '0')}`;
      dot.title = `${TEXT.interior.game[p.gameKind]}. ${TEXT.interior.gameParts.tips[p.gameKind]}`;
      el.append(dot);
    }

    if (this.renaming?.kind === 'part' && this.renaming.key === String(p.id)) {
      return this.attachRenameInput(el, 'part', String(p.id), p.label);
    }

    const parentRoom = row.roomId !== null ? roomById.get(row.roomId) : undefined;
    const label = document.createElement('span');
    label.className = 'sol-label';
    const roleName = row.role ? ROLE_LABEL[row.role]() : '';
    label.textContent = parentRoom
      ? inRoomPartLabel(p.label, parentRoom.name, p.group, row.role)
      : roleName
        ? `${roleName} \u00b7 ${p.label}`
        : p.label;
    if (this.opts.onRenamePart) {
      label.addEventListener('dblclick', (e) => {
        e.stopPropagation();
        this.startRename('part', String(p.id), p.label);
      });
    }
    el.append(label);

    if (modInfo && modInfo.badges.length > 0) {
      const modChip = document.createElement('span');
      modChip.className = 'sol-badge sol-badge-mod';
      modChip.dataset.badge = 'mod';
      modChip.textContent = modInfo.badges.join(' \u00b7 ');
      modChip.title = `Mod behaviors: ${modInfo.badges.join(', ')}`;
      el.append(modChip);
    }

    if (parentRoom && parentRoom.gameGroup && p.typeName !== 'Hull' && p.group !== parentRoom.gameGroup) {
      const chip = document.createElement('span');
      if (isModTagGroup(p.group)) {
        chip.className = 'sol-badge sol-badge-tag';
        chip.textContent = p.group;
        chip.title = TEXT.outliner.modTagTip;
        el.append(chip);
      } else {
        chip.className = 'sol-badge sol-badge-warn';
        chip.textContent = p.group ? TEXT.outliner.partGroupChip(p.group) : TEXT.outliner.noPartGroupChip;
        chip.title = TEXT.outliner.groupMismatchTip(p.group, parentRoom.gameGroup);
        el.append(chip);
      }
    }

    if (row.badge) {
      const b = document.createElement('span');
      b.className = `sol-badge sol-badge-${row.badge}`;
      b.textContent = row.badge === 'auto' ? TEXT.outliner.badges.auto : TEXT.outliner.badges.custom;
      b.title = row.badge === 'auto' ? TEXT.outliner.badges.autoTip : TEXT.outliner.badges.customTip;
      el.append(b);
    }

    if (this.opts.onToggleFlag) {
      const eye = document.createElement('button');
      eye.type = 'button';
      eye.className = 'sol-icon-btn';
      eye.dataset.action = 'shown';
      eye.title = p.hidden ? TEXT.outliner.showTip : TEXT.outliner.hideTip;
      eye.textContent = p.hidden ? '\u25cb' : '\u25cf';
      eye.addEventListener('mousedown', (e) => e.preventDefault());
      eye.addEventListener('click', (e) => {
        e.stopPropagation();
        this.blurSearch();
        this.opts.onToggleFlag?.([p.id], 'hidden', !p.hidden);
      });
      const lock = document.createElement('button');
      lock.type = 'button';
      lock.className = 'sol-icon-btn';
      lock.dataset.action = 'locked';
      lock.title = p.locked ? TEXT.outliner.unlockTip : TEXT.outliner.lockTip;
      lock.textContent = p.locked ? '\ud83d\udd12' : '\ud83d\udd13';
      lock.addEventListener('mousedown', (e) => e.preventDefault());
      lock.addEventListener('click', (e) => {
        e.stopPropagation();
        this.blurSearch();
        this.opts.onToggleFlag?.([p.id], 'locked', !p.locked);
      });
      el.append(eye, lock);
    }

    el.addEventListener('click', (e) => {
      this.activeGroupKey = null;
      this.keyAt = null;
      this.blurSearch();
      this.opts.onPickPart(p.id, { ctrl: Boolean(e.ctrlKey || e.metaKey), shift: Boolean(e.shiftKey) });
    });
    return el;
  }

  dispose(): void {
    this.disposed = true;
    for (const off of this.keyTipOffs.splice(0)) off();
    this.element.remove();
  }
}

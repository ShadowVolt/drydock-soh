// SPDX-License-Identifier: MIT
// Shared virtualized SceneOutliner mounted in both Model and Interior (Crew sub-mode keeps CrewList).
// Displays collapsible Rooms (with user roomGroups) containing their real .SoH child parts with
// Auto/Custom badges, user part groups, and standalone parts. Detailed ownedStates diffs are fetched
// lazily only when a room is expanded and visible, keeping 5,000-part / 500-room ships responsive.
import * as api from '@drydock-soh/core/api';
import type { LinkView, OwnedState, RoomId, RoomListRow } from '../../shared/interior-protocol';
import { RENAME_KEY } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { icon } from '../icons';
import { kindLook } from '../view/game-parts';
import { buildSceneTree, isEligibleForRoom, type ChildRole, type PartGroupEntry, type SceneOutlinerFilter, type SceneOutlinerMode, type SceneOutlinerRow, type ScenePartInfo } from './tree';

const ROW_PX = 24;
const OVERSCAN = 6;
const STEP_PX = 12;
const LEAST_PX = 4 * ROW_PX;
const DEFAULT_HEIGHT_PX = 240;

/** Persisted viewport height while the window is open. */
let savedHeight: number | null = null;

export interface SceneOutlinerOptions {
  readonly mode: SceneOutlinerMode;
  readonly host: () => { readonly design: api.Design; readonly companion: api.Companion };
  readonly rooms: () => readonly RoomListRow[];
  readonly parts: () => readonly ScenePartInfo[];
  readonly selectedParts: () => readonly number[];
  readonly selectedRooms: () => readonly RoomId[];
  readonly showGameParts: () => boolean;
  readonly onToggleGameParts?: () => void;
  readonly onPickPart: (partId: number, mods: { readonly ctrl: boolean; readonly shift: boolean }) => void;
  readonly onPickRoom: (roomId: RoomId, mods: { readonly ctrl: boolean; readonly shift: boolean }) => void;
  readonly onDeleteRoom: (roomIds: readonly RoomId[]) => void;
  readonly onDropPartToRoom: (partIds: readonly number[], roomId: RoomId | null) => void;
  readonly onSyncRoomGroups?: (roomId: RoomId) => void;
  readonly onToggleFlag?: (ids: readonly number[], flag: 'hidden' | 'locked', on: boolean) => void;
  readonly onRenamePart?: (id: number, name: string) => void;
  readonly onRenameRoom?: (id: RoomId, name: string) => void;
  readonly onHoverRoom?: (id: RoomId | null) => void;
  readonly onStandInRoom?: (id: RoomId) => void;
  readonly onGroup?: () => void;
  readonly onUngroup?: () => void;
  readonly onSelectLink?: (link: LinkView) => void;
  readonly onSelectLift?: (lift: api.LiftDependents) => void;
  readonly requestOwned: (roomId: RoomId) => Promise<readonly OwnedState[] | null>;
  readonly entrances?: () => readonly LinkView[];
  readonly lifts?: () => readonly api.LiftDependents[];
  readonly costBytes?: () => ReadonlyMap<string, number> | undefined;
  readonly onToggleCost?: (on: boolean) => void;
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

export class SceneOutliner {
  readonly element: HTMLElement;
  private readonly filterBox: HTMLInputElement;
  private readonly list: HTMLElement;
  private readonly spacer: HTMLElement;
  private readonly viewport: HTMLElement;
  private readonly noRoomDrop: HTMLElement;
  private readonly unlisted: HTMLElement;
  private readonly expanded = new Set<string>();
  private readonly ownedCache = new Map<RoomId, readonly OwnedState[]>();
  private readonly inFlight = new Set<RoomId>();
  private cacheDesign: api.Design | null = null;
  private cacheCompanion: api.Companion | null = null;
  private filter: SceneOutlinerFilter = 'all';
  private sortByCost = false;
  private rows: readonly SceneOutlinerRow[] = [];
  private renaming: { readonly kind: 'part' | 'room'; readonly key: string; readonly input: HTMLInputElement } | null = null;
  private disposed = false;

  constructor(private readonly opts: SceneOutlinerOptions) {
    this.element = document.createElement('div');
    this.element.className = `sol-root sol-${opts.mode}`;
    this.element.tabIndex = -1;

    // Search + optional [All | Rooms] pill.
    const top = document.createElement('div');
    top.className = 'sol-top';
    this.filterBox = document.createElement('input');
    this.filterBox.type = 'search';
    this.filterBox.className = 'sol-search';
    this.filterBox.placeholder = TEXT.outliner.filter;
    this.filterBox.title = TEXT.outliner.filterTip;
    this.filterBox.addEventListener('input', () => this.update());
    top.append(this.filterBox);

    if (opts.mode === 'interior') {
      const pills = document.createElement('div');
      pills.className = 'sol-pills';
      for (const id of ['all', 'rooms'] as const) {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'sol-pill';
        b.dataset.filter = id;
        b.textContent = id === 'all' ? TEXT.outliner.allFilter : TEXT.outliner.roomsFilter;
        b.title = id === 'all' ? TEXT.outliner.allFilterTip : TEXT.outliner.roomsFilterTip;
        b.addEventListener('mousedown', (e) => e.preventDefault());
        b.addEventListener('click', () => {
          this.blurSearch();
          this.filter = id;
          for (const sib of pills.querySelectorAll('button')) sib.classList.toggle('active', sib === b);
          this.update();
        });
        if (id === this.filter) b.classList.add('active');
        pills.append(b);
      }
      top.append(pills);
    }
    this.element.append(top);

    // Model-only [Group] [Ungroup] action bar.
    if (opts.mode === 'model') {
      const bar = document.createElement('div');
      bar.className = 'sol-group-bar';
      const mkBtn = (label: string, tip: string, fn?: () => void) => {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'sol-btn';
        b.textContent = label;
        b.title = tip;
        b.addEventListener('mousedown', (e) => e.preventDefault());
        b.addEventListener('click', () => {
          this.blurSearch();
          fn?.();
        });
        return b;
      };
      bar.append(
        mkBtn(TEXT.actions['object.group'], TEXT.outliner.groupTip, opts.onGroup),
        mkBtn(TEXT.actions['object.ungroup'], TEXT.outliner.ungroupTip, opts.onUngroup),
      );
      this.element.append(bar);
    }

    // Interior-only Sort by cost checkbox.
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
      this.element.append(sortRow);
    }

    // Exterior / "No Room" drop target shown during eligible drag.
    this.noRoomDrop = document.createElement('div');
    this.noRoomDrop.className = 'sol-no-room-drop';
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
      const raw = e.dataTransfer?.getData('application/x-drydock-part');
      const id = raw ? Number(raw) : NaN;
      if (Number.isFinite(id)) this.opts.onDropPartToRoom([id], null);
    });
    this.element.append(this.noRoomDrop);

    // Virtualized scroll viewport.
    this.viewport = document.createElement('div');
    this.viewport.className = 'sol-viewport';
    const initialHeight = opts.viewportHeight ?? savedHeight ?? DEFAULT_HEIGHT_PX;
    this.viewport.style.height = `${initialHeight}px`;
    this.spacer = document.createElement('div');
    this.spacer.className = 'sol-spacer';
    this.list = document.createElement('div');
    this.list.className = 'sol-list';
    this.spacer.append(this.list);
    this.viewport.append(this.spacer);
    this.viewport.addEventListener('scroll', () => this.renderWindow());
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
        const parts = this.opts.selectedParts();
        const rooms = this.opts.selectedRooms();
        if (parts.length === 1 && this.opts.onRenamePart) {
          const id = parts[0]!;
          const p = this.opts.parts().find((x) => x.id === id);
          if (p) {
            e.preventDefault();
            this.startRename('part', String(id), p.label);
          }
        } else if (rooms.length === 1 && this.opts.onRenameRoom) {
          const id = rooms[0]!;
          const r = this.opts.rooms().find((x) => x.id === id);
          if (r) {
            e.preventDefault();
            this.startRename('room', id, r.name);
          }
        }
        return;
      }
      if (e.key === 'Delete' && this.opts.mode === 'model' && document.activeElement !== this.filterBox) {
        const rooms = this.opts.selectedRooms();
        if (rooms.length > 0 && this.opts.selectedParts().length === 0) {
          e.preventDefault();
          this.opts.onDeleteRoom(rooms);
        }
      }
    });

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

  /** Updates `.selected` classes on drawn rows without rebuilding the tree. */
  refreshSelection(): void {
    if (this.disposed) return;
    const selParts = new Set(this.opts.selectedParts());
    const selRooms = new Set(this.opts.selectedRooms());
    for (const el of this.list.querySelectorAll('.sol-row')) {
      const html = el as HTMLElement;
      const pid = html.dataset.partId;
      const rid = html.dataset.roomId;
      if (pid !== undefined) html.classList.toggle('selected', selParts.has(Number(pid)));
      else if (rid !== undefined) html.classList.toggle('selected', selRooms.has(rid));
    }
  }

  private blurSearch(): void {
    if (document.activeElement === this.filterBox) this.filterBox.blur();
  }

  private syncCache(): void {
    const { design, companion } = this.opts.host();
    if (design !== this.cacheDesign || companion !== this.cacheCompanion) {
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

  private startRename(kind: 'part' | 'room', key: string, current: string): void {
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
      else this.opts.onRenameRoom?.(r.key, next);
    }
    this.update();
  }

  update(): void {
    if (this.disposed) return;
    this.syncCache();
    const { companion } = this.opts.host();
    const allGroups = (companion.groups ?? {}) as Readonly<Record<string, PartGroupEntry>>;
    const roomGroups: Record<string, PartGroupEntry> = {};
    const partGroups: Record<string, PartGroupEntry> = {};
    for (const [k, g] of Object.entries(allGroups)) {
      if ((g.rooms?.length ?? 0) > 0) roomGroups[k] = g;
      if (g.parts.length > 0) partGroups[k] = g;
    }
    this.rows = buildSceneTree({
      mode: this.opts.mode,
      filter: this.filter,
      search: this.filterBox.value,
      showGameParts: this.opts.showGameParts(),
      sortByCost: this.sortByCost,
      rooms: this.opts.rooms(),
      roomGroups,
      partGroups,
      parts: this.opts.parts(),
      expanded: this.expanded,
      ownedByRoom: this.ownedCache,
      costBytes: this.opts.costBytes?.(),
      entrances: this.opts.entrances?.(),
      lifts: this.opts.lifts?.(),
    });
    this.spacer.style.height = `${this.rows.length * ROW_PX}px`;
    this.renderWindow();
    this.renderUnlisted();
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
    const selParts = new Set(this.opts.selectedParts());
    const selRooms = new Set(this.opts.selectedRooms());
    const roomById = new Map<RoomId, RoomListRow>();
    for (const r of this.opts.rooms()) roomById.set(r.id, r);
    const partById = new Map<number, ScenePartInfo>();
    for (const p of this.opts.parts()) partById.set(p.id, p);

    this.list.style.transform = `translateY(${first * ROW_PX}px)`;
    const nodes: HTMLElement[] = [];
    for (let i = first; i < last; i++) {
      const row = this.rows[i]!;
      if (row.kind === 'room' && row.open) this.ensureOwned(row.room.id);
      nodes.push(this.makeRow(row, selParts, selRooms, roomById, partById));
    }
    this.list.replaceChildren(...nodes);
  }

  private attachRenameInput(el: HTMLElement, kind: 'part' | 'room', key: string, current: string): HTMLElement {
    const input = this.renaming!.input;
    input.type = 'text';
    input.className = 'sol-rename-input';
    input.title = TEXT.outliner.renameTip;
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

  private makeRow(
    row: SceneOutlinerRow,
    selParts: ReadonlySet<number>,
    selRooms: ReadonlySet<RoomId>,
    roomById: ReadonlyMap<RoomId, RoomListRow>,
    partById: ReadonlyMap<number, ScenePartInfo>,
  ): HTMLElement {
    const el = document.createElement('div');
    el.className = `sol-row sol-kind-${row.kind}`;
    el.style.height = `${ROW_PX}px`;

    if (row.kind === 'sectionHeader') {
      el.textContent = row.label;
      return el;
    }
    if (row.kind === 'entrance' || row.kind === 'lift') {
      el.textContent = row.kind === 'entrance' ? row.link.names.filter(Boolean).join(' - ') : row.name;
      el.addEventListener('mousedown', (e) => e.preventDefault());
      if (row.kind === 'entrance' && this.opts.onSelectLink) {
        el.addEventListener('click', () => {
          this.blurSearch();
          this.opts.onSelectLink?.(row.link);
        });
      } else if (row.kind === 'lift' && this.opts.onSelectLift) {
        el.addEventListener('click', () => {
          this.blurSearch();
          this.opts.onSelectLift?.(row.lift);
        });
      }
      return el;
    }

    el.style.paddingLeft = `${4 + row.depth * STEP_PX}px`;
    el.addEventListener('mousedown', (e) => {
      if (!(e.target instanceof HTMLInputElement)) e.preventDefault();
    });

    if (row.kind === 'room') {
      const r = row.room;
      el.dataset.roomId = r.id;
      el.classList.toggle('selected', selRooms.has(r.id));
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
        area.textContent = `${Math.round(r.plan.areaFt2 * 0.092903)} m²`;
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
        const raw = e.dataTransfer?.getData('application/x-drydock-part');
        const id = raw ? Number(raw) : NaN;
        if (Number.isFinite(id)) this.opts.onDropPartToRoom([id], r.id);
      });
      return el;
    }

    if (row.kind === 'group') {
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
      const label = document.createElement('span');
      label.className = 'sol-label';
      label.textContent = `${row.name} (${row.count})`;
      el.append(chev, label);
      return el;
    }

    // Part row.
    const p = row.part;
    el.dataset.partId = String(p.id);
    el.classList.toggle('selected', selParts.has(p.id));
    el.classList.toggle('is-hidden', p.hidden);
    el.classList.toggle('is-locked', p.locked);

    const eligible = isEligibleForRoom(p.typeName);
    el.draggable = eligible;
    if (eligible) {
      el.addEventListener('dragstart', (e) => {
        e.dataTransfer?.setData('application/x-drydock-part', String(p.id));
        this.noRoomDrop.hidden = false;
      });
      el.addEventListener('dragend', () => {
        this.noRoomDrop.hidden = true;
      });
    }

    if (p.gameKind !== null) {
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

    if (parentRoom && parentRoom.gameGroup && p.typeName !== 'Hull' && p.group !== parentRoom.gameGroup) {
      const chip = document.createElement('span');
      if (isModTagGroup(p.group)) {
        chip.className = 'sol-badge sol-badge-tag';
        chip.textContent = p.group;
        chip.title = TEXT.outliner.modTagTip;
      } else {
        chip.className = 'sol-badge sol-badge-warn';
        chip.textContent = p.group ? TEXT.outliner.partGroupChip(p.group) : TEXT.outliner.noPartGroupChip;
        chip.title = TEXT.outliner.groupMismatchTip(p.group, parentRoom.gameGroup);
      }
      el.append(chip);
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
      this.blurSearch();
      this.opts.onPickPart(p.id, { ctrl: Boolean(e.ctrlKey || e.metaKey), shift: Boolean(e.shiftKey) });
    });
    return el;
  }

  dispose(): void {
    this.disposed = true;
    this.element.remove();
  }
}

// SPDX-License-Identifier: MIT
// Categorized, searchable part-type picker and Inspector Type row shared by Model ItemPanel and Interior ThingCard.
// Filters to Spacecraft-legal part types matching core-rs (excluding the 9 BUILDING types and OldPlan), hides internal
// jig types unless showGameParts is enabled, and offers an inline Fit/Add Front choice when converting a multi-face
// List or State part to a single-quad part type.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import type { StatusFn } from '../status-message';
import { el } from '../systems/dom';
import { commitEditsOrReport } from '../workspaces';
import { rowOf } from './part-rows';

const T = api.PART_TYPES;
const QUAD_TOL = 1e-4;
const COPLANAR_DOT_MIN = 0.999;
const CONVEX_SIN_MIN = 1e-6;
const TINY = 1e-5;

export type PartTypeCategory = keyof typeof TEXT.partType.categories;

/** The 9 BUILDING-only part types from core-rs prop_part_types.rs plus OldPlan, excluded for Spacecraft designs. */
export const EXCLUDED_SPACECRAFT_TYPES: ReadonlySet<number> = new Set<number>([
  T.Site,
  T.Tree,
  T.Shrub,
  T.Fence,
  T.CitizenPost,
  T.LivestockPost,
  T.SpacecraftParkingSpot,
  T.StationDesigner,
  T.BuildZone,
  T.OldPlan,
]);

/** Internal jig types hidden unless `showGameParts` is true (OldPlan is excluded outright in EXCLUDED_SPACECRAFT_TYPES). */
export const LEGACY_INTERNAL_TYPES: ReadonlySet<number> = new Set<number>([
  T.DoorJig,
  T.WindowJig,
  T.LaunchTubeJig,
  T.CuttingJig,
  T.DecalJig,
]);

const CATEGORY_ORDER: readonly PartTypeCategory[] = [
  'structure',
  'lights',
  'voidsBarriers',
  'stationsConsoles',
  'screensSigns',
  'berthsSpots',
  'movingParts',
  'paths',
];

const CATEGORY_TYPES: Readonly<Record<PartTypeCategory, readonly number[]>> = {
  structure: [
    T.Mesh,
    T.Hull,
    T.Window,
    T.Decal,
    T.GameTable,
    T.Camera,
    T.ContrailEmitter,
    T.Sketch,
    T.DoorJig,
    T.WindowJig,
    T.LaunchTubeJig,
    T.CuttingJig,
    T.DecalJig,
  ],
  lights: [
    T.Room,
    T.LightBulb,
    T.LightLens,
    T.HeadlightLens,
    T.NavLightLens,
    T.RotatingBeaconLens,
    T.StrobeLens,
  ],
  voidsBarriers: [
    T.EnvironmentVoid,
    T.HullVoid,
    T.RoomVoid,
    T.Barrier,
  ],
  stationsConsoles: [
    T.StationCommand,
    T.StationEngineer,
    T.StationFireControl,
    T.StationHelm,
    T.StationMedic,
    T.StationNavigator,
    T.StationPowerRelay,
    T.StationSensor,
    T.StationShield,
    T.StationTransporter,
    T.ConsoleCommand,
    T.ConsoleEngineer,
    T.ConsoleFireControl,
    T.ConsoleHelm,
    T.ConsoleMedic,
    T.ConsoleNavigator,
    T.ConsolePowerRelay,
    T.ConsoleSensor,
    T.ConsoleShield,
    T.ConsoleTransporter,
  ],
  screensSigns: [
    T.StatusAlert,
    T.StatusLifeSupport,
    T.StatusMission,
    T.StatusWorldMap,
    T.PanelFTLDrive,
    T.PanelLifeSupport,
    T.PanelManeuverDrive,
    T.PanelPowerPlant,
    T.PanelSensor,
    T.PanelShield,
    T.PanelWeapon,
    T.PanelCapacitor,
    T.EmpireFlag,
    T.EmpireName,
    T.ShipName,
    T.CaptName,
    T.BerthName,
  ],
  berthsSpots: [
    T.TroopPost,
    T.BerthCapt,
    T.BerthCrew,
    T.BerthOfficer,
    T.BerthPassenger,
    T.BerthTroop,
    T.GroundVehicleParkingSpot,
    T.SpaceVehicleParkingSpot,
    T.SpaceVehicleLauncher,
    T.PodBay,
    T.SpaceVehicleLandingSystem,
    T.WaterVehicleParkingSpot,
    T.RocketParkingSpot,
    T.ItemSpot,
    T.VehicleSpot,
  ],
  movingParts: [
    T.Door,
    T.LandingGear,
    T.Lift,
    T.Turret,
  ],
  paths: [
    T.PathWalk,
    T.PathLadder,
  ],
};

export interface PartTypeEntry {
  readonly type: number;
  readonly name: string;
  readonly category: PartTypeCategory;
}

export interface PartTypeGroup {
  readonly category: PartTypeCategory;
  readonly label: string;
  readonly items: readonly PartTypeEntry[];
}

export interface ListPartTypesOptions {
  readonly showGameParts?: boolean;
  readonly quadOnly?: boolean;
  readonly search?: string;
}

/** Returns categorized Spacecraft-legal part types matching the given filters. */
export function listPartTypeGroups(opts: ListPartTypesOptions = {}): PartTypeGroup[] {
  const showGameParts = opts.showGameParts ?? false;
  const quadOnly = opts.quadOnly ?? false;
  const needle = (opts.search ?? '').trim().toLowerCase();
  const out: PartTypeGroup[] = [];

  for (const category of CATEGORY_ORDER) {
    const items: PartTypeEntry[] = [];
    for (const type of CATEGORY_TYPES[category]) {
      if (EXCLUDED_SPACECRAFT_TYPES.has(type)) continue;
      if (!showGameParts && LEGACY_INTERNAL_TYPES.has(type)) continue;
      if (quadOnly && api.partKindOf(type) !== 'quad') continue;
      const name = api.partTypeName(type);
      if (needle && !name.toLowerCase().includes(needle)) continue;
      items.push({ type, name, category });
    }
    if (items.length > 0) {
      out.push({ category, label: TEXT.partType.categories[category], items });
    }
  }
  return out;
}

function sub(a: api.Vec3, b: api.Vec3): api.Vec3 {
  return [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
}

function cross(a: api.Vec3, b: api.Vec3): api.Vec3 {
  return [
    a[1] * b[2] - a[2] * b[1],
    a[2] * b[0] - a[0] * b[2],
    a[0] * b[1] - a[1] * b[0],
  ];
}

function dot(a: api.Vec3, b: api.Vec3): number {
  return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}

function len(a: api.Vec3): number {
  return Math.hypot(a[0], a[1], a[2]);
}

function dist(a: api.Vec3, b: api.Vec3): number {
  return Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
}

function unitOrNone(a: api.Vec3): api.Vec3 | null {
  const l = len(a);
  return l > TINY ? [a[0] / l, a[1] / l, a[2] / l] : null;
}

/**
 * Whether two triangles (each 3 vertex positions) share a diagonal edge with consistent winding
 * and form a convex coplanar 4-corner quad, matching core-rs `build/part_convert.rs`.
 */
function twoTrisFormConvexQuad(triA: readonly api.Vec3[], triB: readonly api.Vec3[]): boolean {
  if (triA.length !== 3 || triB.length !== 3) return false;
  const n0 = unitOrNone(cross(sub(triA[1]!, triA[0]!), sub(triA[2]!, triA[0]!)));
  const n1 = unitOrNone(cross(sub(triB[1]!, triB[0]!), sub(triB[2]!, triB[0]!)));
  if (!n0 || !n1) return false;

  // Match shared vertices between triangle A and triangle B within QUAD_TOL.
  const matchA: (number | null)[] = [null, null, null];
  const matchB: (number | null)[] = [null, null, null];
  let shared = 0;
  for (let ia = 0; ia < 3; ia++) {
    for (let ib = 0; ib < 3; ib++) {
      if (matchB[ib] !== null) continue;
      if (dist(triA[ia]!, triB[ib]!) <= QUAD_TOL) {
        matchA[ia] = ib;
        matchB[ib] = ia;
        shared++;
        break;
      }
    }
  }
  if (shared !== 2) return false;

  const ka = matchA.indexOf(null);
  const kb = matchB.indexOf(null);
  if (ka < 0 || kb < 0) return false;

  // Consistent winding across the shared diagonal: A traverses u -> v, so B must traverse v -> u.
  const p = triA[ka]!;
  const u = triA[(ka + 1) % 3]!;
  const v = triA[(ka + 2) % 3]!;
  const q = triB[kb]!;
  const bV = triB[(kb + 1) % 3]!;
  const bU = triB[(kb + 2) % 3]!;
  if (dist(bV, v) > QUAD_TOL || dist(bU, u) > QUAD_TOL) return false;

  // Ensure all 4 quad corners are distinct.
  const quadPos: readonly api.Vec3[] = [v, p, u, q];
  for (let i = 0; i < 4; i++) {
    for (let j = i + 1; j < 4; j++) {
      if (dist(quadPos[i]!, quadPos[j]!) <= QUAD_TOL) return false;
    }
  }

  // Coplanarity: normal agreement plus both plane-distance checks within QUAD_TOL.
  if (
    dot(n0, n1) < COPLANAR_DOT_MIN
    || Math.abs(dot(sub(q, v), n0)) > QUAD_TOL
    || Math.abs(dot(sub(p, q), n1)) > QUAD_TOL
  ) {
    return false;
  }

  // Strict convexity around perimeter [v, p, u, q] relative to winding normal n0.
  for (let k = 0; k < 4; k++) {
    const e1 = sub(quadPos[(k + 1) % 4]!, quadPos[k]!);
    const e2 = sub(quadPos[(k + 2) % 4]!, quadPos[(k + 1) % 4]!);
    const denom = len(e1) * len(e2);
    if (denom <= 0 || dot(cross(e1, e2), n0) <= CONVEX_SIN_MIN * denom) return false;
  }
  return true;
}

/** Whether `faceIndices` in `faces` is either 1 quad face (`type === 2`) or 2 coplanar convex triangles. */
function facesFormConvexQuad(faces: readonly api.Face[], faceIndices: readonly number[]): boolean {
  const unique = [...new Set(faceIndices)];
  if (unique.length === 0) return false;
  if (unique.some((i) => !Number.isInteger(i) || i < 0 || i >= faces.length)) return false;

  if (unique.length === 1 && faces[unique[0]!]!.type === 2) {
    return true;
  }

  const tris: api.Vec3[][] = [];
  for (const idx of unique) {
    for (const tri of faces[idx]!.tris) {
      tris.push(tri.map((v) => v.pos));
    }
  }
  if (tris.length !== 2) return false;
  return twoTrisFormConvexQuad(tris[0]!, tris[1]!);
}

/**
 * Returns true only when `partId` is a `List` part and `faceIndices` is either 1 quad face or 2 coplanar triangles
 * sharing a diagonal edge that form a convex 4-corner quad (matching core-rs part_convert.rs).
 */
export function canExtractFaceToQuad(design: api.Design, partId: number, faceIndices: readonly number[]): boolean {
  const row = rowOf(design, partId);
  if (!row || api.partKindOf(row.type) !== 'list') return false;
  return facesFormConvexQuad(api.facesOf(design, partId), faceIndices);
}

/** Whether converting `partId` to a `Quad` part requires choosing between `fit` and `addFront`. */
export function needsQuadModeChoice(design: api.Design, partId: number, targetType: number): boolean {
  const row = rowOf(design, partId);
  if (!row) return false;
  const kind = api.partKindOf(row.type);
  if ((kind !== 'list' && kind !== 'state') || api.partKindOf(targetType) !== 'quad') return false;
  const state = kind === 'state' ? api.storedStates(design, partId)?.current : undefined;
  const faces = api.facesOf(design, partId, state);
  if (faces.length === 1 && facesFormConvexQuad(faces, [0])) return false;
  if (faces.length === 2 && facesFormConvexQuad(faces, [0, 1])) return false;
  return true;
}

export interface PartTypePickerOptions {
  readonly anchor?: HTMLElement | null;
  readonly currentType?: number;
  readonly showGameParts?: boolean;
  readonly quadOnly?: boolean;
  readonly container?: HTMLElement;
  readonly onPick: (targetType: number) => void;
  readonly onClose?: () => void;
}

export interface PartTypePickerHandle {
  readonly element: HTMLElement;
  close(): void;
}

/** Opens the categorized, searchable part-type picker popover. */
export function openPartTypePicker(opts: PartTypePickerOptions): PartTypePickerHandle {
  const t = TEXT.partType;
  const root = el('div', 'part-type-popover');
  root.setAttribute('role', 'dialog');
  root.setAttribute('aria-label', t.label);

  const search = el('input', 'part-type-search');
  search.type = 'search';
  search.placeholder = t.searchPlaceholder;
  search.setAttribute('aria-label', t.searchPlaceholder);

  const list = el('div', 'part-type-list');
  root.append(search, list);

  let closed = false;
  const onDocClick = (e: MouseEvent): void => {
    const target = e.target as Node | null;
    if (target && (root.contains(target) || (opts.anchor && opts.anchor.contains(target)))) return;
    close();
  };
  const onKey = (e: KeyboardEvent): void => {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      close();
    }
  };
  const close = (): void => {
    if (closed) return;
    closed = true;
    document.removeEventListener?.('mousedown', onDocClick);
    document.removeEventListener?.('keydown', onKey);
    root.remove();
    opts.onClose?.();
  };

  const render = (): void => {
    const groups = listPartTypeGroups({
      showGameParts: opts.showGameParts,
      quadOnly: opts.quadOnly,
      search: search.value,
    });
    list.replaceChildren();
    if (groups.length === 0) {
      list.append(el('p', 'note part-type-empty', t.empty));
      return;
    }
    for (const g of groups) {
      const section = el('div', 'part-type-category');
      section.dataset.category = g.category;
      section.append(el('div', 'part-type-category-label', g.label));
      for (const item of g.items) {
        const btn = el('button', 'part-type-option', item.name);
        btn.type = 'button';
        btn.dataset.type = String(item.type);
        btn.dataset.typeName = item.name;
        if (item.type === opts.currentType) btn.classList.add('active');
        btn.addEventListener('click', () => {
          close();
          opts.onPick(item.type);
        });
        section.append(btn);
      }
      list.append(section);
    }
  };

  search.addEventListener('input', render);
  render();

  const container = opts.container ?? document.body;
  container.append(root);
  if (opts.anchor && typeof opts.anchor.getBoundingClientRect === 'function') {
    const rect = opts.anchor.getBoundingClientRect();
    root.style.position = 'fixed';
    let top = Math.max(0, rect.bottom + 2);
    let left = Math.max(0, rect.left);
    if (typeof root.getBoundingClientRect === 'function') {
      const pop = root.getBoundingClientRect();
      const margin = 8;
      const vw = typeof window !== 'undefined' && typeof window.innerWidth === 'number' ? window.innerWidth : 0;
      const vh = typeof window !== 'undefined' && typeof window.innerHeight === 'number' ? window.innerHeight : 0;
      if (vw > 0) left = Math.max(margin, Math.min(left, vw - pop.width - margin));
      if (vh > 0) {
        if (top + pop.height > vh - margin) {
          const above = rect.top - pop.height - 2;
          top = above >= margin ? above : Math.max(margin, vh - pop.height - margin);
        } else {
          top = Math.max(margin, top);
        }
      }
    }
    root.style.top = `${top}px`;
    root.style.left = `${left}px`;
  }
  document.addEventListener?.('mousedown', onDocClick);
  document.addEventListener?.('keydown', onKey);
  if (typeof search.focus === 'function') search.focus();

  return { element: root, close };
}

export interface TypeRowOptions {
  readonly host: () => DocumentHost;
  readonly showGameParts?: () => boolean;
  readonly status: StatusFn;
  readonly onChanged?: () => void;
}

export class TypeRow {
  readonly element: HTMLElement;
  private readonly trigger: HTMLButtonElement;
  private readonly choiceBox: HTMLElement;
  private readonly choiceTitle: HTMLElement;
  private readonly fitBtn: HTMLButtonElement;
  private readonly addFrontBtn: HTMLButtonElement;
  private picker: PartTypePickerHandle | null = null;
  private partId: number | null = null;
  private pendingTargetType: number | null = null;

  constructor(private readonly opts: TypeRowOptions) {
    const t = TEXT.partType;
    this.element = el('div', 'type-row-wrap');
    this.element.hidden = true;

    const line = el('div', 'prop type-row');
    const name = el('span', 'name', t.label);
    this.trigger = el('button', 'type-row-trigger', '');
    this.trigger.type = 'button';
    this.trigger.title = t.changeTip;
    this.trigger.dataset.action = 'changePartType';
    this.trigger.addEventListener('click', () => this.togglePicker());
    line.append(name, this.trigger);

    this.choiceBox = el('div', 'part-type-multiface');
    this.choiceBox.hidden = true;
    this.choiceTitle = el('p', 'note', t.multiFaceTitle);
    const buttons = el('div', 'buttons');
    this.fitBtn = el('button', 'part-type-fit', t.fitQuad);
    this.fitBtn.type = 'button';
    this.fitBtn.title = t.fitQuadTip;
    this.fitBtn.dataset.quadMode = 'fit';
    this.fitBtn.addEventListener('click', () => {
      const id = this.partId;
      const target = this.pendingTargetType;
      this.hideChoice();
      if (id !== null && target !== null) void this.commit(id, target, { quadMode: 'fit' });
    });
    this.addFrontBtn = el('button', 'part-type-add-front', t.addFront);
    this.addFrontBtn.type = 'button';
    this.addFrontBtn.title = t.addFrontTip;
    this.addFrontBtn.dataset.quadMode = 'addFront';
    this.addFrontBtn.addEventListener('click', () => {
      const id = this.partId;
      const target = this.pendingTargetType;
      this.hideChoice();
      if (id !== null && target !== null) void this.commit(id, target, { quadMode: 'addFront' });
    });
    buttons.append(this.fitBtn, this.addFrontBtn);
    this.choiceBox.append(this.choiceTitle, buttons);

    this.element.append(line, this.choiceBox);
  }

  dispose(): void {
    this.closePicker();
    this.element.remove();
  }

  show(ids: readonly number[]): void {
    if (ids.length !== 1) {
      this.partId = null;
      this.closePicker();
      this.hideChoice();
      this.element.hidden = true;
      return;
    }
    const id = ids[0]!;
    if (id !== this.partId) {
      this.closePicker();
      this.hideChoice();
    }
    const row = rowOf(this.opts.host().design, id);
    if (!row) {
      this.partId = null;
      this.closePicker();
      this.hideChoice();
      this.element.hidden = true;
      return;
    }
    this.partId = id;
    this.trigger.textContent = row.typeName;
    this.element.hidden = false;
  }

  /** Programmatically selects a target type for the current part (used by picker and tests). */
  chooseType(targetType: number): void {
    const id = this.partId;
    if (id === null) return;
    const host = this.opts.host();
    const row = rowOf(host.design, id);
    if (!row || row.type === targetType) return;
    if (needsQuadModeChoice(host.design, id, targetType)) {
      this.pendingTargetType = targetType;
      this.choiceBox.hidden = false;
      return;
    }
    this.hideChoice();
    void this.commit(id, targetType);
  }

  private togglePicker(): void {
    if (this.picker) {
      this.closePicker();
      return;
    }
    const id = this.partId;
    if (id === null) return;
    const row = rowOf(this.opts.host().design, id);
    if (!row) return;
    this.picker = openPartTypePicker({
      anchor: this.trigger,
      currentType: row.type,
      showGameParts: this.opts.showGameParts?.() ?? false,
      onPick: (targetType) => this.chooseType(targetType),
      onClose: () => {
        this.picker = null;
      },
    });
  }

  private closePicker(): void {
    const p = this.picker;
    this.picker = null;
    p?.close();
  }

  private hideChoice(): void {
    this.pendingTargetType = null;
    this.choiceBox.hidden = true;
  }

  private async commit(id: number, targetType: number, opts?: api.ChangePartTypeOptions): Promise<void> {
    const host = this.opts.host();
    await commitEditsOrReport(
      host,
      TEXT.partType.changeStep,
      () => [api.changePartType(id, targetType, opts)],
      this.opts.status,
    );
    this.opts.onChanged?.();
    if (this.partId !== null) this.show([this.partId]);
  }
}

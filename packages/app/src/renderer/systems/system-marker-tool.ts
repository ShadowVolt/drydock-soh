// SPDX-License-Identifier: MIT
// Lightweight 3D pin-placement and dragging controller for canonical System Markers (`#osm1-x-sys-<key>`).
// Reads current markers from both hidden `#osm1-x-sys-<key>` Mesh parts (winning, matching `core-rs`) and
// `companion.systemMarkers`, renders lightweight viewport pins using `theme.ts` tokens only, and commits
// every pin placement, drag move, or clear-to-auto via `api.setSystemMarkers(...)` as a single undo step.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { SYSTEM_MARKER_KEYS, type SystemMarkerKey } from '../../shared/mods/protocol';
import type { DocumentHost } from '../worker-host';
import type { StatusFn } from '../status-message';
import { SYSTEM_MARKER_TAG_PREFIX } from '../mods/tag-codec';
import { VIEW_COLOURS } from '../theme';
import { ownBox, partRows } from '../view/part-rows';
import type { ShipScene } from '../view/ship-scene';
import type { Viewport } from '../view/viewport';
import { reportRefusal } from '../workspaces';

const SYSTEM_MARKER_SET: ReadonlySet<string> = new Set(SYSTEM_MARKER_KEYS);

/** Screen-space hit radius (CSS pixels) for grabbing an existing pin to drag it. */
const PIN_HIT_PX = 14;
/** Render order above ship geometry and handles so pins stay visible while placing/dragging. */
const PIN_RENDER_ORDER = 7;
/** On-screen pin size in CSS pixels (scaled by depth each draw). */
const PIN_PX = 11;

/** Human-readable labels for all 9 canonical `SYSTEM_MARKER_KEYS`. */
export const SYSTEM_MARKER_LABELS: Readonly<Record<SystemMarkerKey, string>> = {
  power: 'Power Plant',
  shields: 'Shields',
  capacitor: 'Capacitor',
  maneuver: 'Maneuver Drive',
  sensors: 'Sensors',
  life_support: 'Life Support',
  fuel: 'Fuel',
  hold: 'Cargo Hold',
  ftl: 'FTL Drive',
};

export function isSystemMarkerKey(key: string): key is SystemMarkerKey {
  return SYSTEM_MARKER_SET.has(key);
}

/** Extracts a canonical `#osm1-x-sys-<key>` key from a part's group string, if present. */
export function extractSystemMarkerKey(group: string | null | undefined): SystemMarkerKey | null {
  if (!group || !group.includes(SYSTEM_MARKER_TAG_PREFIX)) return null;
  for (const raw of group.split(/\s+/)) {
    const tok = raw.replace(/[,;)]+$/, '');
    if (!tok.startsWith(SYSTEM_MARKER_TAG_PREFIX)) continue;
    const key = tok.slice(SYSTEM_MARKER_TAG_PREFIX.length);
    if (isSystemMarkerKey(key)) return key;
  }
  return null;
}

function isFiniteVec3(v: unknown): v is api.Vec3 {
  return (
    Array.isArray(v) &&
    v.length === 3 &&
    typeof v[0] === 'number' &&
    Number.isFinite(v[0]) &&
    typeof v[1] === 'number' &&
    Number.isFinite(v[1]) &&
    typeof v[2] === 'number' &&
    Number.isFinite(v[2])
  );
}

function cleanCoord(n: number): number {
  const r = Math.round(n * 1000) / 1000;
  return Object.is(r, -0) ? 0 : r;
}

function cloneVec3(v: api.Vec3): api.Vec3 {
  return [cleanCoord(v[0]), cleanCoord(v[1]), cleanCoord(v[2])];
}

function copyFiniteMarkers(current: Readonly<Record<string, api.Vec3>> | null | undefined): Record<string, api.Vec3> {
  const next: Record<string, api.Vec3> = {};
  if (!current) return next;
  for (const [k, v] of Object.entries(current)) {
    if (isSystemMarkerKey(k) && isFiniteVec3(v)) {
      next[k] = cloneVec3(v);
    }
  }
  return next;
}

/** Formats marker coordinates as `[x, y, z] ft`, or `'Auto'` when unset / invalid. */
export function formatMarkerCoords(point: api.Vec3 | null | undefined): string {
  if (!isFiniteVec3(point)) return 'Auto';
  const fmt = (n: number): string => {
    const r = Math.round(n * 10) / 10;
    return (Object.is(r, -0) ? 0 : r).toFixed(1);
  };
  return `[${fmt(point[0])}, ${fmt(point[1])}, ${fmt(point[2])}] ft`;
}

/** Returns a new marker map with `key` set to `point`, preserving all other valid markers. */
export function buildNextSystemMarkers(
  current: Readonly<Record<string, api.Vec3>> | null | undefined,
  key: SystemMarkerKey,
  point: api.Vec3,
): Record<string, api.Vec3> {
  if (!isFiniteVec3(point)) {
    throw new Error(`Invalid system marker coordinates for "${key}".`);
  }
  const next = copyFiniteMarkers(current);
  next[key] = cloneVec3(point);
  return next;
}

/** Returns a new marker map without `key`, or `null` when the last marker is cleared. */
export function clearSystemMarker(
  current: Readonly<Record<string, api.Vec3>> | null | undefined,
  key: SystemMarkerKey,
): Record<string, api.Vec3> | null {
  const next = copyFiniteMarkers(current);
  delete next[key];
  return Object.keys(next).length === 0 ? null : next;
}

/**
 * Reads current system marker coordinates from both hidden `#osm1-x-sys-<key>` `Mesh` parts
 * (winning on conflict, matching `core-rs` `Places::of_with_companion`) and `companion.systemMarkers`.
 */
export function readSystemMarkers(
  design: api.Design | null | undefined,
  companion: api.Companion | null | undefined,
): Partial<Record<SystemMarkerKey, api.Vec3>> {
  const out: Partial<Record<SystemMarkerKey, api.Vec3>> = {};

  if (design) {
    const found: { id: number; key: SystemMarkerKey; at: api.Vec3 }[] = [];
    for (const row of partRows(design)) {
      if (row.typeName !== 'Mesh' || !row.hidden) continue;
      const key = extractSystemMarkerKey(row.group);
      if (!key) continue;
      const box = ownBox(design, row.id);
      if (!box) continue;
      const at: api.Vec3 = [
        cleanCoord((box.min[0] + box.max[0]) / 2),
        cleanCoord((box.min[1] + box.max[1]) / 2),
        cleanCoord((box.min[2] + box.max[2]) / 2),
      ];
      found.push({ id: row.id, key, at });
    }
    found.sort((a, b) => a.id - b.id);
    for (const item of found) {
      if (!(item.key in out)) out[item.key] = item.at;
    }
  }

  const comp = companion?.systemMarkers;
  if (comp) {
    for (const [key, pt] of Object.entries(comp)) {
      if (isSystemMarkerKey(key) && !(key in out) && isFiniteVec3(pt)) {
        out[key] = cloneVec3(pt);
      }
    }
  }

  return out;
}

export interface SystemMarkerViewLike {
  readonly element?: EventTarget & {
    getBoundingClientRect?: () => { left: number; top: number; width: number; height: number };
    setPointerCapture?: (id: number) => void;
    releasePointerCapture?: (id: number) => void;
    style?: { cursor?: string };
  };
  readonly scene?: Pick<ShipScene, 'root' | 'overlays' | 'clipPlanes'>;
  readonly viewport?: Pick<Viewport, 'ray' | 'project' | 'inFront' | 'basis' | 'feetPerPixelAt' | 'invalidate' | 'orbit'>;
}

export interface SystemMarkerToolDeps {
  host(): Pick<DocumentHost, 'design' | 'companion' | 'companionEdit'>;
  readonly view?: SystemMarkerViewLike;
  readonly status: StatusFn;
  onChange?(): void;
}

interface ActiveDrag {
  readonly key: SystemMarkerKey;
  readonly pointerId: number;
  readonly plane: THREE.Plane;
  readonly startedFromArmed: boolean;
  point: api.Vec3;
}

/** Shared octahedron pin geometry (origin at tip, head slightly above). */
function pinGeometry(): THREE.BufferGeometry {
  const geo = new THREE.OctahedronGeometry(0.65, 0);
  geo.scale(0.75, 0.75, 1.3);
  geo.translate(0, 0, 0.85);
  return geo;
}

/**
 * Lightweight 3D controller for placing and dragging canonical `#osm1-x-sys-<key>` pins inside the shared viewport.
 * Commits one `api.setSystemMarkers(...)` undo step per placement, drag release, or clear action.
 */
export class SystemMarkerTool {
  private armedKey: SystemMarkerKey | null = null;
  private dragging: ActiveDrag | null = null;
  private disposed = false;

  private readonly group = new THREE.Group();
  private readonly pins = new Map<SystemMarkerKey, THREE.Mesh>();
  private readonly geo = pinGeometry();
  private readonly matDefault = new THREE.MeshBasicMaterial({
    color: VIEW_COLOURS.sheet.hull,
    depthTest: false,
    depthWrite: false,
    transparent: true,
    opacity: 0.9,
  });
  private readonly matActive = new THREE.MeshBasicMaterial({
    color: VIEW_COLOURS.outlineActive,
    depthTest: false,
    depthWrite: false,
    transparent: true,
    opacity: 1,
  });
  private readonly matDragging = new THREE.MeshBasicMaterial({
    color: VIEW_COLOURS.outline,
    depthTest: false,
    depthWrite: false,
    transparent: true,
    opacity: 1,
  });
  private readonly raycaster = new THREE.Raycaster();
  private readonly tempVec = new THREE.Vector3();
  private readonly tempHit = new THREE.Vector3();

  private readonly onPointerDown = (e: Event): void => this.handlePointerDown(e as PointerEvent);
  private readonly onPointerMove = (e: Event): void => this.handlePointerMove(e as PointerEvent);
  private readonly onPointerUp = (e: Event): void => this.handlePointerUp(e as PointerEvent);
  private readonly onPointerCancel = (e: Event): void => this.handlePointerCancel(e as PointerEvent);
  private readonly onBeforeRender: (() => void) | null = null;
  private prevBeforeRender: (() => void) | null = null;

  constructor(private readonly deps: SystemMarkerToolDeps) {
    this.group.name = 'system markers';
    const viewEl = deps.view?.element;
    if (viewEl && typeof viewEl.addEventListener === 'function') {
      viewEl.addEventListener('pointerdown', this.onPointerDown, true);
      viewEl.addEventListener('pointermove', this.onPointerMove, true);
      viewEl.addEventListener('pointerup', this.onPointerUp, true);
      viewEl.addEventListener('pointercancel', this.onPointerCancel, true);
    }
    const overlays = deps.view?.scene?.overlays;
    if (overlays && typeof overlays.add === 'function') {
      overlays.add(this.group);
    }
    const vp = deps.view?.viewport as { beforeRender?: (() => void) | null } | undefined;
    if (vp && 'beforeRender' in vp) {
      this.prevBeforeRender = vp.beforeRender ?? null;
      this.onBeforeRender = () => {
        this.prevBeforeRender?.();
        this.sizePins();
      };
      vp.beforeRender = this.onBeforeRender;
    }
    this.syncPins();
  }

  get activeKey(): SystemMarkerKey | null {
    return this.armedKey;
  }

  busy(): boolean {
    return this.dragging !== null;
  }

  /** Returns the current marker map read from both `#osm1-x-sys-<key>` parts and `companion.systemMarkers`. */
  markers(): Partial<Record<SystemMarkerKey, api.Vec3>> {
    const h = this.deps.host();
    return readSystemMarkers(h.design, h.companion);
  }

  /** Arms or disarms click-to-place mode for `key`. */
  togglePin(key: SystemMarkerKey): void {
    if (this.armedKey === key) {
      this.cancel();
      return;
    }
    this.startPin(key);
  }

  startPin(key: SystemMarkerKey): void {
    this.dragging = null;
    this.armedKey = key;
    this.setCursor('crosshair');
    this.deps.status(`Click in the view to pin ${SYSTEM_MARKER_LABELS[key]} (Esc to cancel).`);
    this.syncPins();
    this.deps.onChange?.();
  }

  cancel(): void {
    const hadState = this.armedKey !== null || this.dragging !== null;
    this.armedKey = null;
    this.dragging = null;
    this.setCursor('');
    this.syncPins();
    if (hadState) this.deps.onChange?.();
  }

  /** Esc cancels an active drag or armed pin placement. */
  key(e: Pick<KeyboardEvent, 'code'>): boolean {
    if (e.code !== 'Escape') return false;
    if (this.dragging === null && this.armedKey === null) return false;
    this.cancel();
    return true;
  }

  /** Commits a pin position for `key` as one undo step via `api.setSystemMarkers`. */
  async pin(key: SystemMarkerKey, point: api.Vec3): Promise<boolean> {
    const h = this.deps.host();
    const current = readSystemMarkers(h.design, h.companion);
    const next = buildNextSystemMarkers(current, key, point);
    try {
      await h.companionEdit(api.setSystemMarkers(next));
      if (!this.disposed) {
        this.deps.status(`Pinned ${SYSTEM_MARKER_LABELS[key]} at ${formatMarkerCoords(next[key])}.`);
        this.syncPins();
        this.deps.onChange?.();
      }
      return true;
    } catch (err) {
      reportRefusal(err, this.deps.status);
      return false;
    }
  }

  /** Clears `key` back to auto-inferred position as one undo step (`null` when last marker cleared). */
  async clear(key: SystemMarkerKey): Promise<boolean> {
    const h = this.deps.host();
    const current = readSystemMarkers(h.design, h.companion);
    if (!(key in current)) return false;
    const next = clearSystemMarker(current, key);
    if (this.armedKey === key) {
      this.armedKey = null;
      this.setCursor('');
    }
    try {
      await h.companionEdit(api.setSystemMarkers(next));
      if (!this.disposed) {
        this.deps.status(`Cleared ${SYSTEM_MARKER_LABELS[key]} marker (auto).`);
        this.syncPins();
        this.deps.onChange?.();
      }
      return true;
    } catch (err) {
      reportRefusal(err, this.deps.status);
      return false;
    }
  }

  refresh(): void {
    if (this.disposed) return;
    this.syncPins();
    this.deps.onChange?.();
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.setCursor('');
    const viewEl = this.deps.view?.element;
    if (viewEl && typeof viewEl.removeEventListener === 'function') {
      viewEl.removeEventListener('pointerdown', this.onPointerDown, true);
      viewEl.removeEventListener('pointermove', this.onPointerMove, true);
      viewEl.removeEventListener('pointerup', this.onPointerUp, true);
      viewEl.removeEventListener('pointercancel', this.onPointerCancel, true);
    }
    const vp = this.deps.view?.viewport as { beforeRender?: (() => void) | null } | undefined;
    if (vp && this.onBeforeRender && vp.beforeRender === this.onBeforeRender) {
      vp.beforeRender = this.prevBeforeRender;
    }
    this.prevBeforeRender = null;
    this.group.clear();
    this.pins.clear();
    this.group.removeFromParent();
    this.geo.dispose();
    this.matDefault.dispose();
    this.matActive.dispose();
    this.matDragging.dispose();
    this.deps.view?.viewport?.invalidate?.();
  }

  // ------------------------------------------------------------------ pointer interaction

  private localPx(e: PointerEvent): [number, number] {
    const rect = this.deps.view?.element?.getBoundingClientRect?.();
    if (!rect) return [e.clientX, e.clientY];
    return [e.clientX - rect.left, e.clientY - rect.top];
  }

  private handlePointerDown(e: PointerEvent): void {
    if (this.disposed || e.button !== 0 || e.altKey) return;
    const vp = this.deps.view?.viewport;
    if (!vp) return;
    const px = this.localPx(e);

    if (this.armedKey !== null) {
      const key = this.armedKey;
      const point = this.pickPlacementPoint(px, this.markers()[key] ?? null);
      if (!point) return;
      e.preventDefault();
      e.stopPropagation();
      const toward = vp.basis().toward;
      const plane = new THREE.Plane().setFromNormalAndCoplanarPoint(
        new THREE.Vector3(toward[0], toward[1], toward[2]),
        new THREE.Vector3(point[0], point[1], point[2]),
      );
      this.dragging = { key, pointerId: e.pointerId, plane, startedFromArmed: true, point };
      this.deps.view?.element?.setPointerCapture?.(e.pointerId);
      this.syncPins();
      this.deps.onChange?.();
      return;
    }

    // Direct drag on an existing pin even when not explicitly armed.
    const hitKey = this.pickPinAt(px);
    if (!hitKey) return;
    const existing = this.markers()[hitKey];
    if (!existing) return;
    e.preventDefault();
    e.stopPropagation();
    const toward = vp.basis().toward;
    const plane = new THREE.Plane().setFromNormalAndCoplanarPoint(
      new THREE.Vector3(toward[0], toward[1], toward[2]),
      new THREE.Vector3(existing[0], existing[1], existing[2]),
    );
    this.dragging = { key: hitKey, pointerId: e.pointerId, plane, startedFromArmed: false, point: [...existing] };
    this.setCursor('grabbing');
    this.deps.view?.element?.setPointerCapture?.(e.pointerId);
    this.syncPins();
    this.deps.onChange?.();
  }

  private handlePointerMove(e: PointerEvent): void {
    const drag = this.dragging;
    if (!drag || e.pointerId !== drag.pointerId) return;
    e.preventDefault();
    e.stopPropagation();
    const nextPt = this.dragPoint(this.localPx(e), drag, e.shiftKey);
    if (!nextPt) return;
    drag.point = nextPt;
    this.syncPins();
    this.deps.onChange?.();
  }

  private handlePointerUp(e: PointerEvent): void {
    const drag = this.dragging;
    if (!drag || e.pointerId !== drag.pointerId) return;
    e.preventDefault();
    e.stopPropagation();
    this.deps.view?.element?.releasePointerCapture?.(e.pointerId);
    const { key, point, startedFromArmed } = drag;
    this.dragging = null;
    if (startedFromArmed) this.armedKey = null;
    this.setCursor('');
    void this.pin(key, point);
  }

  private handlePointerCancel(e: PointerEvent): void {
    const drag = this.dragging;
    if (!drag || e.pointerId !== drag.pointerId) return;
    this.deps.view?.element?.releasePointerCapture?.(e.pointerId);
    this.dragging = null;
    this.setCursor(this.armedKey ? 'crosshair' : '');
    this.syncPins();
    this.deps.onChange?.();
  }

  private pickPinAt(px: readonly [number, number]): SystemMarkerKey | null {
    const vp = this.deps.view?.viewport;
    if (!vp) return null;
    const markers = this.markers();
    let best: { key: SystemMarkerKey; dist: number } | null = null;
    for (const key of SYSTEM_MARKER_KEYS) {
      const pt = markers[key];
      if (!pt || !vp.inFront(pt)) continue;
      const screen = vp.project(pt);
      const dist = Math.hypot(screen[0] - px[0], screen[1] - px[1]);
      if (dist <= PIN_HIT_PX && (!best || dist < best.dist)) {
        best = { key, dist };
      }
    }
    return best?.key ?? null;
  }

  private pickPlacementPoint(px: readonly [number, number], fallbackAt: api.Vec3 | null): api.Vec3 | null {
    const vp = this.deps.view?.viewport;
    if (!vp) return null;
    const ray = vp.ray(px);
    const root = this.deps.view?.scene?.root;
    if (root) {
      this.raycaster.ray.copy(ray);
      const clipPlanes = this.deps.view?.scene?.clipPlanes?.() ?? [];
      const hits = this.raycaster.intersectObject(root, true);
      for (const hit of hits) {
        if (!hit.object.visible) continue;
        if (clipPlanes.some((p) => p.distanceToPoint(hit.point) < 0)) continue;
        return cloneVec3([hit.point.x, hit.point.y, hit.point.z]);
      }
    }
    const z = fallbackAt ? fallbackAt[2] : (vp.orbit?.target?.[2] ?? 0);
    const zPlane = new THREE.Plane(new THREE.Vector3(0, 0, 1), -z);
    if (ray.intersectPlane(zPlane, this.tempHit)) {
      return cloneVec3([this.tempHit.x, this.tempHit.y, this.tempHit.z]);
    }
    return fallbackAt ? cloneVec3(fallbackAt) : null;
  }

  private dragPoint(px: readonly [number, number], drag: ActiveDrag, horizontalOnly: boolean): api.Vec3 | null {
    const vp = this.deps.view?.viewport;
    if (!vp) return null;
    const ray = vp.ray(px);
    if (horizontalOnly) {
      const zPlane = new THREE.Plane(new THREE.Vector3(0, 0, 1), -drag.point[2]);
      if (ray.intersectPlane(zPlane, this.tempHit)) {
        return cloneVec3([this.tempHit.x, this.tempHit.y, drag.point[2]]);
      }
    }
    if (ray.intersectPlane(drag.plane, this.tempHit)) {
      return cloneVec3([this.tempHit.x, this.tempHit.y, this.tempHit.z]);
    }
    return null;
  }

  private setCursor(cursor: string): void {
    const style = this.deps.view?.element?.style;
    if (style) style.cursor = cursor;
  }

  private syncPins(): void {
    const markers = this.markers();
    const shown = new Set<SystemMarkerKey>();
    for (const key of SYSTEM_MARKER_KEYS) {
      const pt = this.dragging?.key === key ? this.dragging.point : markers[key];
      if (!pt) continue;
      shown.add(key);
      let mesh = this.pins.get(key);
      if (!mesh) {
        mesh = new THREE.Mesh(this.geo, this.matDefault);
        mesh.renderOrder = PIN_RENDER_ORDER;
        mesh.userData.systemMarkerKey = key;
        this.pins.set(key, mesh);
        this.group.add(mesh);
      }
      mesh.position.set(pt[0], pt[1], pt[2]);
      mesh.material =
        this.dragging?.key === key
          ? this.matDragging
          : this.armedKey === key
            ? this.matActive
            : this.matDefault;
    }
    for (const [key, mesh] of [...this.pins.entries()]) {
      if (!shown.has(key)) {
        this.group.remove(mesh);
        this.pins.delete(key);
      }
    }
    this.sizePins();
    this.deps.view?.viewport?.invalidate?.();
  }

  private sizePins(): void {
    const vp = this.deps.view?.viewport;
    if (!vp) return;
    for (const mesh of this.pins.values()) {
      this.tempVec.copy(mesh.position);
      const scale = PIN_PX * vp.feetPerPixelAt([this.tempVec.x, this.tempVec.y, this.tempVec.z]);
      if (Number.isFinite(scale) && scale > 0) mesh.scale.setScalar(scale);
    }
  }
}

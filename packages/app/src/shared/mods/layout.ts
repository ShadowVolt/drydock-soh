// SPDX-License-Identifier: MIT
// How the mod API's structs lie in a mod's memory (api/osm.h of the mods' repository, API 1.2), and the writing of what Preview knows into them. Little-endian, as WebAssembly is.
import type { DisplayKind, PreviewModContact, PreviewModShip, PreviewModStation, PreviewModSystem } from '@drydock-soh/core-rs';
import type { Vec3 } from '@drydock-soh/core/api';
import type { ModEvent } from './events';
import { displaySides, middleOf } from './frames';
import type { ShownDisplay } from './protocol';

/** A field: where it lies, in bytes, its type, and how many numbers or bytes of text. */
export type Field = readonly [at: number, type: 'u32' | 'f32' | 'text', count: number];

/** As cases/layout.json of the mods' repository has it, which its own test prints: a test holds the two together. */
export const LAYOUT = {
  OsmShipState: {
    bytes: 448,
    size: [0, 'u32', 1],
    has: [4, 'u32', 1],
    alert: [8, 'u32', 1],
    on: [12, 'u32', 1],
    fitted: [16, 'u32', 1],
    structure: [20, 'f32', 1],
    worst_system: [24, 'f32', 1],
    fuel: [28, 'f32', 1],
    capacitor: [32, 'f32', 1],
    shields: [36, 'f32', 6],
    sensor_range_ft: [60, 'f32', 1],
    speed_fps: [64, 'f32', 1],
    name: [68, 'text', 64],
    design: [132, 'text', 64],
    forward: [196, 'f32', 3],
    up: [208, 'f32', 3],
    velocity_fps: [220, 'f32', 3],
    altitude_ft: [232, 'f32', 1],
    gravity_fps2: [236, 'f32', 1],
    in_atmosphere: [240, 'u32', 1],
    ftl_state: [244, 'u32', 1],
    ftl_charge: [248, 'f32', 1],
    ftl_power_need: [252, 'f32', 1],
    ftl_dest: [256, 'text', 64],
    target_id: [320, 'u32', 1],
    target_range_ft: [324, 'f32', 1],
    target_shield_avg: [328, 'f32', 1],
    target_stance: [332, 'u32', 1],
    bays_total: [336, 'u32', 1],
    bays_ready: [340, 'u32', 1],
    turrets_total: [344, 'u32', 1],
    turrets_ready: [348, 'u32', 1],
    incoming_missiles: [352, 'u32', 1],
    throttle: [356, 'u32', 1],
    capacitor_units: [360, 'f32', 1],
    capacitor_most: [364, 'f32', 1],
    shield_units: [368, 'f32', 1],
    shield_units_working: [372, 'f32', 1],
    warp_setting: [376, 'u32', 1],
    burning: [380, 'u32', 1],
    place: [384, 'text', 64],
  },
  OsmContact: {
    bytes: 172,
    id: [0, 'u32', 1],
    kind: [4, 'u32', 1],
    stance: [8, 'u32', 1],
    flags: [12, 'u32', 1],
    at: [16, 'f32', 3],
    name: [28, 'text', 64],
    line: [92, 'text', 64],
    velocity_fps: [156, 'f32', 3],
    plane_ft: [168, 'f32', 1],
  },
  OsmSystem: {
    bytes: 96,
    kind: [0, 'u32', 1],
    part: [4, 'u32', 1],
    placed: [8, 'u32', 1],
    left: [12, 'f32', 1],
    at: [16, 'f32', 3],
    on: [28, 'u32', 1],
    name: [32, 'text', 64],
  },
  OsmStation: {
    bytes: 24,
    part: [0, 'u32', 1],
    kind: [4, 'u32', 1],
    who: [8, 'u32', 1],
    at: [12, 'f32', 3],
  },
  OsmEvent: {
    bytes: 48,
    size: [0, 'u32', 1],
    kind: [4, 'u32', 1],
    side: [8, 'u32', 1],
    system: [12, 'u32', 1],
    part: [16, 'u32', 1],
    contact: [20, 'u32', 1],
    value: [24, 'f32', 1],
    at: [28, 'f32', 3],
    flags: [40, 'u32', 1],
    severity: [44, 'f32', 1],
  },
  OsmDisplayInfo: {
    bytes: 172,
    size: [0, 'u32', 1],
    ship: [4, 'u32', 1],
    at: [8, 'f32', 3],
    width_ft: [20, 'f32', 1],
    height_ft: [24, 'f32', 1],
    px_w: [28, 'u32', 1],
    px_h: [32, 'u32', 1],
    hologram: [36, 'u32', 1],
    look: [40, 'u32', 1],
    high: [44, 'u32', 1],
    scale_100: [48, 'u32', 1],
    kind: [52, 'text', 32],
    options: [84, 'text', 64],
    raise_ft: [148, 'f32', 1],
    building: [152, 'u32', 1],
    place: [156, 'f32', 3],
    holo: [168, 'u32', 1],
  },
  OsmLight: {
    bytes: 52,
    at: [0, 'f32', 3],
    dir: [12, 'f32', 3],
    rgb: [24, 'f32', 3],
    range_ft: [36, 'f32', 1],
    cos_inner: [40, 'f32', 1],
    cos_outer: [44, 'f32', 1],
    aboard_only: [48, 'u32', 1],
  },
  OsmParticle: {
    bytes: 56,
    at: [0, 'f32', 3],
    vel: [12, 'f32', 3],
    size_start: [24, 'f32', 1],
    size_end: [28, 'f32', 1],
    rgba_start: [32, 'u32', 1],
    rgba_end: [36, 'u32', 1],
    lifetime: [40, 'f32', 1],
    drag: [44, 'f32', 1],
    gravity: [48, 'f32', 1],
    style: [52, 'u32', 1],
  },
  OsmTaggedPart: {
    bytes: 164,
    part: [0, 'u32', 1],
    part_type: [4, 'u32', 1],
    is_room: [8, 'u32', 1],
    min: [12, 'f32', 3],
    max: [24, 'f32', 3],
    group: [36, 'text', 128],
  },
  OsmRoom: {
    bytes: 68,
    name: [0, 'text', 64],
    air: [64, 'f32', 1],
  },
  OsmNeed: {
    bytes: 68,
    name: [0, 'text', 64],
    count: [64, 'u32', 1],
  },
  OsmShot: {
    bytes: 36,
    id: [0, 'u32', 1],
    by: [4, 'u32', 1],
    from: [8, 'f32', 3],
    to: [20, 'f32', 3],
    age: [32, 'f32', 1],
  },
  OsmWeapon: {
    bytes: 28,
    part: [0, 'u32', 1],
    kind: [4, 'u32', 1],
    number: [8, 'u32', 1],
    state: [12, 'u32', 1],
    at: [16, 'f32', 3],
  },
  OsmWhere: {
    bytes: 20,
    size: [0, 'u32', 1],
    at: [4, 'u32', 1],
    aboard: [8, 'u32', 1],
    breathable: [12, 'u32', 1],
    night: [16, 'u32', 1],
  },
  OsmMapStar: {
    bytes: 84,
    id: [0, 'u32', 1],
    flags: [4, 'u32', 1],
    at: [8, 'f32', 3],
    name: [20, 'text', 64],
  },
  OsmMapLane: {
    bytes: 12,
    from: [0, 'u32', 1],
    to: [4, 'u32', 1],
    explored: [8, 'u32', 1],
  },
} as const;

/** The version of the API that Preview gives: major and minor. */
export const API_VERSION: readonly [number, number] = [1, 2];

/** Optional API 1.2 struct inputs for Preview writers (compatible with core-rs types). */
export interface ModShipStateInput extends PreviewModShip {
  readonly throttle?: number;
  readonly capacitorUnits?: number;
  readonly capacitorMost?: number;
  readonly shieldUnits?: number;
  readonly shieldUnitsWorking?: number;
  readonly warpSetting?: number;
  readonly burning?: boolean;
  readonly place?: string;
}

export interface ModSystemInput extends PreviewModSystem {
  readonly on?: boolean;
  readonly name?: string;
}

export interface ModContactInput extends PreviewModContact {
  readonly velocityFps?: Vec3;
  readonly planeFt?: number;
}

export interface ModDisplayFaceExtras {
  readonly raise10?: number;
  readonly holo?: boolean;
  readonly building?: number;
  readonly place?: Vec3;
}

export interface ModRoomInput {
  readonly name: string;
  readonly air: number;
}

export interface ModNeedInput {
  readonly name: string;
  readonly count: number;
}

export interface ModShotInput {
  readonly id: number;
  readonly by: number;
  readonly from: Vec3;
  readonly to: Vec3;
  readonly age: number;
}

export interface ModWeaponInput {
  readonly part: number;
  readonly kind: number;
  readonly number: number;
  readonly state: number;
  readonly at: Vec3;
}

export interface ModWhereInput {
  readonly at: number;
  readonly aboard: number;
  readonly breathable: boolean | number;
  readonly night: boolean | number;
}

export interface ModMapStarInput {
  readonly id: number;
  readonly flags: number;
  readonly at: Vec3;
  readonly name: string;
}

export interface ModMapLaneInput {
  readonly from: number;
  readonly to: number;
  readonly explored: boolean | number;
}

type Layout = Readonly<Record<string, Field | number>>;

const UTF8 = new TextEncoder();
const FROM_UTF8 = new TextDecoder();

/** Puts numbers and texts into a struct at `at`, as far as each field lies whole within its first `room` bytes. */
function put(memory: DataView, at: number, room: number, layout: Layout, values: Readonly<Record<string, number | string | readonly number[]>>): void {
  for (const [name, value] of Object.entries(values)) {
    const [from, type, count] = layout[name] as Field;
    if (from + count * (type === 'text' ? 1 : 4) > room) continue;
    if (typeof value === 'string') {
      putText(memory, at + from, count, value);
      continue;
    }
    const all = typeof value === 'number' ? [value] : value;
    for (let i = 0; i < count; i++) {
      const x = all[i] ?? 0;
      if (type === 'f32') memory.setFloat32(at + from + 4 * i, x, true);
      else memory.setUint32(at + from + 4 * i, x, true);
    }
  }
}

/** Text as UTF-8 with a 0 behind it, in `room` bytes at the most, cut between two letters. */
export function putText(memory: DataView, at: number, room: number, text: string): void {
  if (room < 1) return;
  const bytes = UTF8.encode(text);
  let end = Math.min(bytes.length, room - 1);
  // 10xxxxxx goes on with a letter that began before it.
  while (end < bytes.length && end > 0 && (bytes[end]! & 0xc0) === 0x80) end--;
  const to = new Uint8Array(memory.buffer, memory.byteOffset + at, room);
  to.fill(0);
  to.set(bytes.subarray(0, end));
}
/** Text up to its 0, `most` bytes of it, cut between two letters; what isn't UTF-8 is replaced. Throws a RangeError where it leaves the memory. */
export function textAt(memory: DataView, at: number, most: number): string {
  let end = at;
  while (end < at + most && memory.getUint8(end) !== 0) end++;
  if (end === at + most && end < memory.byteLength) while (end > at && (memory.getUint8(end) & 0xc0) === 0x80) end--;
  return FROM_UTF8.decode(new Uint8Array(memory.buffer, memory.byteOffset + at, end - at));
}
/** `room`: the `size` that the mod gave: a mod built with an older version has a shorter struct, and gets no more than that. */
export function putShipState(memory: DataView, at: number, room: number, ship: ModShipStateInput): void {
  const hasTargetShield = (ship.has & 131_072) !== 0;
  put(memory, at, room, LAYOUT.OsmShipState, {
    has: ship.has,
    alert: ship.alert,
    on: ship.on,
    fitted: ship.fitted,
    structure: ship.structure,
    worst_system: ship.worstSystem,
    fuel: ship.fuel,
    capacitor: ship.capacitor,
    shields: ship.shields,
    sensor_range_ft: ship.sensorRangeFt,
    speed_fps: ship.speedFps,
    name: ship.name,
    design: ship.design,
    forward: ship.forward ?? [0, 0, 0],
    up: ship.up ?? [0, 0, 0],
    velocity_fps: ship.velocityFps ?? [0, 0, 0],
    altitude_ft: ship.altitudeFt ?? 0,
    gravity_fps2: ship.gravityFps2 ?? 0,
    in_atmosphere: ship.inAtmosphere ? 1 : 0,
    ftl_state: (ship.ftlState ?? 0) >>> 0,
    ftl_charge: ship.ftlCharge ?? 0,
    ftl_power_need: ship.ftlPowerNeed ?? 0,
    ftl_dest: ship.ftlDest ?? '',
    target_id: (ship.targetId ?? 0) >>> 0,
    target_range_ft: ship.targetRangeFt ?? 0,
    // Anti-cheat: target_shield_avg is -1.0f unless OSM_TARGET_HAS_SHIELD (131072) is set.
    target_shield_avg: hasTargetShield ? (ship.targetShieldAvg ?? -1) : -1,
    target_stance: (ship.targetStance ?? 0) >>> 0,
    bays_total: (ship.baysTotal ?? 0) >>> 0,
    bays_ready: (ship.baysReady ?? 0) >>> 0,
    turrets_total: (ship.turretsTotal ?? 0) >>> 0,
    turrets_ready: (ship.turretsReady ?? 0) >>> 0,
    incoming_missiles: (ship.incomingMissiles ?? 0) >>> 0,
    throttle: (ship.throttle ?? 0) >>> 0,
    capacitor_units: ship.capacitorUnits ?? 0,
    capacitor_most: ship.capacitorMost ?? 0,
    shield_units: ship.shieldUnits ?? 0,
    shield_units_working: ship.shieldUnitsWorking ?? 0,
    warp_setting: (ship.warpSetting ?? 0) >>> 0,
    burning: ship.burning ? 1 : 0,
    place: ship.place ?? '',
  });
}
/** One entry of a list, `stride` bytes of room. */
export function putSystem(memory: DataView, at: number, stride: number, system: ModSystemInput): void {
  put(memory, at, stride, LAYOUT.OsmSystem, {
    kind: system.kind,
    part: system.part,
    placed: system.at ? 1 : 0,
    left: system.left,
    at: system.at ?? [0, 0, 0],
    on: system.on ? 1 : 0,
    name: system.name ?? '',
  });
}
export function putStation(memory: DataView, at: number, stride: number, station: PreviewModStation): void {
  put(memory, at, stride, LAYOUT.OsmStation, { part: station.part, kind: station.kind, who: station.who, at: station.at });
}
export function putContact(memory: DataView, at: number, stride: number, contact: ModContactInput): void {
  put(memory, at, stride, LAYOUT.OsmContact, {
    id: contact.id,
    kind: contact.kind,
    stance: contact.stance,
    flags: contact.flags,
    at: contact.at,
    name: contact.name,
    line: contact.line,
    velocity_fps: contact.velocityFps ?? [0, 0, 0],
    plane_ft: contact.planeFt ?? 0,
  });
}
export function putEvent(memory: DataView, at: number, event: ModEvent): void {
  const { bytes } = LAYOUT.OsmEvent;
  put(memory, at, bytes, LAYOUT.OsmEvent, {
    size: bytes,
    kind: event.kind,
    side: event.side,
    system: event.system,
    part: event.part,
    contact: event.contact,
    value: event.value,
    at: event.at ?? [0, 0, 0],
    flags: (event.flags ?? 0) >>> 0,
    severity: event.severity ?? 0,
  });
}
/** `ship`: the handle the mod gets for the ship. */
export function putDisplayInfo(memory: DataView, at: number, ship: number, display: ShownDisplay, kind: DisplayKind, extras?: ModDisplayFaceExtras): void {
  const { bytes } = LAYOUT.OsmDisplayInfo;
  const { face } = display;
  const faceWithExtras = face as typeof face & { readonly raise10?: number; readonly holo?: boolean };
  const [width, height] = displaySides(face);
  const mid = middleOf(face);
  const raise10 = extras?.raise10 ?? faceWithExtras.raise10 ?? 0;
  const holo = extras?.holo ?? faceWithExtras.holo ?? false;
  put(memory, at, bytes, LAYOUT.OsmDisplayInfo, {
    size: bytes,
    ship,
    at: mid,
    width_ft: width,
    height_ft: height,
    px_w: display.pxW,
    px_h: display.pxH,
    hologram: kind.hologram ? 1 : 0,
    look: face.look,
    high: face.high ? 1 : 0,
    scale_100: face.scale100,
    kind: kind.kind,
    options: face.up ? 'up' : '',
    raise_ft: raise10 / 10,
    building: (extras?.building ?? 0) >>> 0,
    place: extras?.place ?? mid,
    holo: holo ? 1 : 0,
  });
}

export function putRoom(memory: DataView, at: number, stride: number, room: ModRoomInput): void {
  put(memory, at, stride, LAYOUT.OsmRoom, {
    name: room.name,
    air: room.air,
  });
}

export function putNeed(memory: DataView, at: number, stride: number, need: ModNeedInput): void {
  put(memory, at, stride, LAYOUT.OsmNeed, {
    name: need.name,
    count: need.count >>> 0,
  });
}

export function putShot(memory: DataView, at: number, stride: number, shot: ModShotInput): void {
  put(memory, at, stride, LAYOUT.OsmShot, {
    id: shot.id >>> 0,
    by: shot.by >>> 0,
    from: shot.from,
    to: shot.to,
    age: shot.age,
  });
}

export function putWeapon(memory: DataView, at: number, stride: number, weapon: ModWeaponInput): void {
  put(memory, at, stride, LAYOUT.OsmWeapon, {
    part: weapon.part >>> 0,
    kind: weapon.kind >>> 0,
    number: weapon.number >>> 0,
    state: weapon.state >>> 0,
    at: weapon.at,
  });
}

export function putWhere(memory: DataView, at: number, room: number, where: ModWhereInput): void {
  const { bytes } = LAYOUT.OsmWhere;
  put(memory, at, room, LAYOUT.OsmWhere, {
    size: bytes,
    at: where.at >>> 0,
    aboard: where.aboard >>> 0,
    breathable: where.breathable ? 1 : 0,
    night: where.night ? 1 : 0,
  });
}

export function putMapStar(memory: DataView, at: number, stride: number, star: ModMapStarInput): void {
  put(memory, at, stride, LAYOUT.OsmMapStar, {
    id: star.id >>> 0,
    flags: star.flags >>> 0,
    at: star.at,
    name: star.name,
  });
}

export function putMapLane(memory: DataView, at: number, stride: number, lane: ModMapLaneInput): void {
  put(memory, at, stride, LAYOUT.OsmMapLane, {
    from: lane.from >>> 0,
    to: lane.to >>> 0,
    explored: lane.explored ? 1 : 0,
  });
}

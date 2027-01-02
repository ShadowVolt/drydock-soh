// SPDX-License-Identifier: MIT
// One mod at work, wherever it runs: no worker API here and no page's. mod-worker.ts puts it in a worker; the tests run it as it is.
// It is the host of the mod API 1.2 (api/osm.h of the mods' repository): the module's imports are the API's calls, answered from the
// ship that was fed last, and its exports are called as the hook calls them in the game.
//
// The module reaches nothing but these calls and its own memory. A number from it is never trusted: a place outside its memory, a
// count over the limits, a path traversal, or a text without an end refuses the call, not Preview.
import type { Vec3 } from '@drydock-soh/core/api';
import type { DisplayKind, PreviewModShip } from '@drydock-soh/core-rs';
import { eventsBetween } from '../shared/mods/events';
import { inDisplay } from '../shared/mods/frames';
import {
  API_VERSION,
  LAYOUT,
  putContact,
  putDisplayInfo,
  putEvent,
  putMapLane,
  putMapStar,
  putNeed,
  putRoom,
  putShipState,
  putShot,
  putStation,
  putSystem,
  putText,
  putWeapon,
  putWhere,
  textAt,
  type ModMapLaneInput,
  type ModMapStarInput,
  type ModNeedInput,
  type ModRoomInput,
  type ModShotInput,
  type ModWeaponInput,
  type ModWhereInput,
} from '../shared/mods/layout';
import { MAX_ASSET_FILE_BYTES, MAX_ASSET_PACK_BYTES, MAX_PNG_RGBA_BYTES, MAX_SCRATCH_BYTES, MAX_STORE_KEY_BYTES, MAX_STORE_KEYS, MAX_STORE_TOTAL_BYTES, MOST_CONTACTS, MOST_INDICES, MOST_LOG_LINES, MOST_MEMORY, MOST_PACE, MOST_PIXELS, MOST_POINTS, MOST_STEPS, MOST_TEXT_BYTES, PACE } from '../shared/mods/limits';
import { isValidOsma } from '../shared/mods/osma';
import { decodePngToRgba } from '../shared/mods/png-decode';
export { decodePngToRgba };
import type {
  ModActorBatchCmd,
  ModActorInstance,
  ModArchetypeCmd,
  ModArchetypeDesc,
  ModAssetPackData,
  ModAudioChannel,
  ModAudioCmd,
  ModClipCmd,
  ModDialogueCardCmd,
  ModEffects,
  ModLight,
  ModManifest,
  ModMeshCmd,
  ModOption,
  ModParticle,
  ModPictures,
  ModPlayerView,
  ModRoomLightScale,
  ModRosterEntry,
  ModSpeechBubbleCmd,
  ModStorageDelta,
  ModTaggedPartInfo,
  ModUiPromptCmd,
  ModUse,
  ModWalkSnapshot,
  Piece,
  Scene,
  ShownDisplay,
  StagedFolderData,
  Step,
} from '../shared/mods/protocol';

const MAX_MOD_LIGHTS = 16;
const MAX_PARTICLES = 2_048;
const IS_LITTLE_ENDIAN = new Uint16Array(new Uint8Array([1, 0]).buffer)[0] === 1;

/** Merges consecutive runs of 2+ 'mesh' pieces into one vertex-colored mesh piece preserving painter's order. */
function coalesceScenePieces(pieces: readonly Piece[]): Piece[] {
  const out: Piece[] = [];
  let i = 0;
  while (i < pieces.length) {
    const first = pieces[i]!;
    if (first.kind !== 'mesh') {
      out.push(first);
      i++;
      continue;
    }
    let j = i + 1;
    while (j < pieces.length && pieces[j]!.kind === 'mesh') j++;
    if (j - i === 1) {
      out.push(first);
      i = j;
      continue;
    }
    let totalVerts = 0;
    let totalIdx = 0;
    for (let k = i; k < j; k++) {
      const p = pieces[k] as Extract<Piece, { kind: 'mesh' }>;
      totalVerts += p.xyz.length / 3;
      totalIdx += p.triangles.length;
    }
    const xyz = new Float32Array(totalVerts * 3);
    const triangles = new Uint32Array(totalIdx);
    const vertexColors = new Uint8Array(totalVerts * 4);
    let vOff = 0;
    let idxOff = 0;
    for (let k = i; k < j; k++) {
      const p = pieces[k] as Extract<Piece, { kind: 'mesh' }>;
      const vCount = p.xyz.length / 3;
      xyz.set(p.xyz, vOff * 3);
      for (let t = 0; t < p.triangles.length; t++) {
        triangles[idxOff + t] = p.triangles[t]! + vOff;
      }
      if (p.vertexColors && p.vertexColors.length >= vCount * 4) {
        vertexColors.set(p.vertexColors.subarray(0, vCount * 4), vOff * 4);
      } else {
        const c = p.rgba >>> 0;
        const r = (c >>> 24) & 255;
        const g = (c >>> 16) & 255;
        const b = (c >>> 8) & 255;
        const a = c & 255;
        const base = vOff * 4;
        for (let v = 0; v < vCount; v++) {
          const o = base + v * 4;
          vertexColors[o] = r;
          vertexColors[o + 1] = g;
          vertexColors[o + 2] = b;
          vertexColors[o + 3] = a;
        }
      }
      vOff += vCount;
      idxOff += p.triangles.length;
    }
    out.push({ kind: 'mesh', xyz, triangles, rgba: first.rgba, vertexColors });
    i = j;
  }
  return out;
}
const MAX_CLIP_BYTES = MAX_ASSET_FILE_BYTES;
const MAX_PACK_BYTES = MAX_ASSET_PACK_BYTES;
const MAX_MESH_TRIANGLES = 200_000;
const OSM_MESH_DESC_BYTES = 48;
const PART_MESH_HANDLE_BASE = 0x4000_0000;
const STORE_KEY_RE = /^[A-Za-z0-9_.:-]{1,96}$/;
const STORE_PREFIX_RE = /^[A-Za-z0-9_.:-]{0,96}$/;
const MAX_ACTOR_BATCH = 512;
const MAX_BUBBLE_BYTES = 128;
const OSM_FRAME_SHIP = 1;

const HOST_IMPORTS = new Set([
  // API 1.0
  'osm_log',
  'osm_aboard',
  'osm_viewer',
  'osm_ship_state',
  'osm_systems',
  'osm_stations',
  'osm_contacts',
  'osm_contacts_source',
  'osm_ship_triangles',
  'osm_option',
  'osm_pace',
  'osm_panel_begin',
  'osm_panel_rect',
  'osm_panel_line',
  'osm_panel_shape',
  'osm_panel_text',
  'osm_panel_pixels',
  'osm_panel_end',
  'osm_scene_begin',
  'osm_scene_lines',
  'osm_scene_points',
  'osm_scene_mesh',
  'osm_scene_text',
  'osm_scene_panel',
  'osm_scene_end',
  // API 1.1
  'osm_ship_pace',
  'osm_sound_load',
  'osm_sound_play',
  'osm_sound_stop',
  'osm_sound_set',
  'osm_sound_free',
  'osm_audio_mute_stock_alert',
  'osm_particles_emit',
  'osm_ship_scene_begin',
  'osm_ship_scene_lines',
  'osm_ship_scene_points',
  'osm_ship_scene_mesh',
  'osm_ship_scene_text',
  'osm_ship_scene_end',
  'osm_light_set',
  'osm_light_clear',
  'osm_room_light_scale',
  'osm_parts_tagged',
  'osm_part_hide',
  'osm_part_mesh_of',
  'osm_mesh_create',
  'osm_mesh_free',
  'osm_draw_mesh',
  'osm_pack_list',
  'osm_pack_file',
  'osm_image_decode',
  // API 1.2
  'osm_rooms',
  'osm_repair_needs',
  'osm_shots',
  'osm_weapons',
  'osm_where',
  'osm_map_version',
  'osm_map_stars',
  'osm_map_lanes',
  'osm_map_route',
  'osm_map_here',
  'osm_map_galaxy',
  'osm_files',
  'osm_file_read',
  'osm_music_play',
  'osm_music_stop',
  'osm_panel_view',
  'osm_ship_aboard',
  'osm_sound_playing',
  // API 1.3 (33 imports)
  'osm_archetype_from_species',
  'osm_archetype_ready',
  'osm_archetype_free',
  'osm_clip_load',
  'osm_actors_submit',
  'osm_ship_walk_rooms',
  'osm_ship_walk_edges',
  'osm_ship_walk_spots',
  'osm_ship_floor_sample',
  'osm_ship_roster',
  'osm_empire_person_name',
  'osm_city_info',
  'osm_city_buildings',
  'osm_world_roads',
  'osm_city_fences',
  'osm_building_walk_rooms',
  'osm_building_walk_edges',
  'osm_building_walk_spots',
  'osm_building_parts_tagged',
  'osm_world_surface_sample',
  'osm_world_frame',
  'osm_server_actors',
  'osm_server_actor_cue',
  'osm_server_walker_mode',
  'osm_player_view',
  'osm_speech_bubble',
  'osm_ui_prompt',
  'osm_ui_card_open',
  'osm_ui_card_close',
  'osm_store_get',
  'osm_store_set',
  'osm_store_del',
  'osm_store_list',
  'osm_sound_play_in',
]);

const MOD_EXPORTS = [
  '_initialize',
  'osm_mod_scratch',
  'osm_mod_start',
  'osm_mod_stop',
  'osm_display_open',
  'osm_display_close',
  'osm_display_draw',
  'osm_event',
] as const;

const UTF8_DECODER = new TextDecoder();

/** Why a module can't be started: it imports something else than the API's functions, lacks an export, or is for a newer API. In words for the log; null for one that can. */
export function troubleWith(module: WebAssembly.Module, manifest: ModManifest): string | null {
  const [major, minor] = manifest.api;
  if (major !== API_VERSION[0] || minor > API_VERSION[1]) {
    return `API ${major}.${minor} is not supported (host is ${API_VERSION[0]}.${API_VERSION[1]})`;
  }
  for (const imp of WebAssembly.Module.imports(module)) {
    if (imp.module !== 'osm') return `disallowed import module "${imp.module}" (${imp.name})`;
    if (imp.kind !== 'function') return `disallowed import kind "${imp.kind}" for osm.${imp.name}`;
    if (!HOST_IMPORTS.has(imp.name)) return `unknown import osm.${imp.name}`;
  }
  const exports = new Map(WebAssembly.Module.exports(module).map((e) => [e.name, e.kind]));
  if (exports.get('memory') !== 'memory') return 'missing exported memory';
  for (const name of MOD_EXPORTS) {
    if (exports.get(name) !== 'function') return `missing exported function ${name}`;
  }
  return null;
}

interface ModExports {
  readonly memory: WebAssembly.Memory;
  _initialize(): void;
  osm_mod_scratch(bytes: number): number;
  osm_mod_start(): number;
  osm_mod_stop(): void;
  osm_display_open(display: number, infoPtr: number): void;
  osm_display_close(display: number): void;
  osm_display_draw(display: number, seconds: number): void;
  osm_event(ship: number, eventPtr: number): void;
  osm_ship_draw?(ship: number, seconds: number): void;
  osm_world_tick?(seconds: number): void;
  osm_building_draw?(building: number, seconds: number): void;
}

interface OpenEntry {
  readonly display: ShownDisplay;
  readonly kind: DisplayKind;
  opened: boolean;
  pace: number;
  hasDrawn: boolean;
  lastDrawMs: number;
}

interface PanelBuild {
  readonly id: number;
  readonly ground: number;
  readonly steps: Step[];
}

interface SceneBuild {
  readonly id: number;
  readonly pieces: Piece[];
  points: number;
  indices: number;
  readonly isShip: boolean;
}

interface LoadedSoundMeta {
  readonly packId: string;
  readonly bytes: number;
  readonly channel: ModAudioChannel;
}

interface CreatedMeshMeta {
  readonly packKey: string;
  readonly triangles: number;
  readonly bytes: number;
}

const allFinite = (arr: ArrayLike<number>): boolean => {
  for (let i = 0; i < arr.length; i++) if (!Number.isFinite(arr[i]!)) return false;
  return true;
};

const clampFinite = (v: number, lo: number, hi: number): number => {
  if (!Number.isFinite(v)) return lo;
  return Math.max(lo, Math.min(hi, v));
};

function isSafePackFile(file: string): boolean {
  if (file.length === 0 || file.startsWith('/') || file.startsWith('\\')) return false;
  if (file.includes('\\') || file.includes('\0') || /^[a-zA-Z]:/.test(file)) return false;
  const parts = file.split('/');
  return parts.every((seg) => seg.length > 0 && seg !== '.' && seg !== '..');
}

function putVec3(v: DataView, at: number, room: number, offset: number, vec: Vec3 | undefined): void {
  if (!vec || offset + 12 > room) return;
  v.setFloat32(at + offset, vec[0], true);
  v.setFloat32(at + offset + 4, vec[1], true);
  v.setFloat32(at + offset + 8, vec[2], true);
}

export type ModMusicCmd =
  | { readonly op: 'play'; readonly option: string; readonly name: string; readonly gain: number; readonly fadeS: number; readonly loop: boolean }
  | { readonly op: 'stop'; readonly fadeS: number };

export interface ModShotWithAttacker extends ModShotInput {
  readonly attackerId?: number;
  readonly attackerHiding?: boolean;
}

function isValidStoreKey(key: string): boolean {
  return key.length > 0 && !key.includes('..') && STORE_KEY_RE.test(key);
}

function isValidStorePrefix(prefix: string): boolean {
  return !prefix.includes('..') && STORE_PREFIX_RE.test(prefix);
}

function classicPersonName(seedIn: number): string {
  const vowels = 'aeiou';
  const before = ['b', 'c', 'd', 'f', 'g', 'h', 'j', 'k', 'l', 'm', 'n', 'p', 'qu', 'r', 's', 't', 'v', 'w', 'x', 'y', 'z'];
  const after = 'bcdfghjklmnprstvwxyz';
  const bad = ['quu', 'quy', 'yy'];
  const isSaid = (s: string): boolean => !bad.some((b) => s.startsWith(b));
  const open: string[] = [];
  for (const b of before) for (const v of 'aeiouy') {
    const s = b + v;
    if (isSaid(s)) open.push(s);
  }
  const shut: string[] = [];
  for (const v of vowels) for (const a of after) shut.push(v + a);
  const both: string[] = [];
  for (const b of before) for (const v of vowels) for (const a of after) {
    const s = b + v + a;
    if (isSaid(s)) both.push(s);
  }
  const tables = [open, shut, both];
  let state = (seedIn >>> 0) || 1;
  const roll = (sides: number): number => {
    state = (Math.imul(state, 1103515245) + 12345) >>> 0;
    return ((state >>> 16) & 0x7fff) % sides;
  };
  const r = roll(100);
  const many = r < 15 ? 4 : r < 50 ? 2 : 3;
  let place = Math.pow(3, many);
  const pattern = roll(place);
  let out = '';
  for (let i = 0; i < many; i++) {
    place = Math.floor(place / 3);
    const tbl = tables[Math.floor(pattern / place) % 3]!;
    out += tbl[roll(tbl.length)]!;
  }
  return out.length > 0 ? out[0]!.toUpperCase() + out.slice(1) : 'Alex';
}

function isColumnBlockedByBarrier(
  px: number, py: number, pz: number,
  ux: number, uy: number, uz: number,
  barriers: readonly { readonly normal: readonly [number, number, number]; readonly planeD: number; readonly min: readonly [number, number, number]; readonly max: readonly [number, number, number]; readonly vertOffset: number; readonly vertCount: number }[],
  verts: Float32Array | undefined,
): boolean {
  if (!verts || barriers.length === 0) return false;
  const ox = px + ux * 0.4;
  const oy = py + uy * 0.4;
  const oz = pz + uz * 0.4;
  const ex = ox + ux * 5.1;
  const ey = oy + uy * 5.1;
  const ez = oz + uz * 5.1;
  const pad = 0.65;
  const sMinX = Math.min(ox, ex) - pad, sMaxX = Math.max(ox, ex) + pad;
  const sMinY = Math.min(oy, ey) - pad, sMaxY = Math.max(oy, ey) + pad;
  const sMinZ = Math.min(oz, ez) - pad, sMaxZ = Math.max(oz, ez) + pad;
  const cx = px + ux * 2.5;
  const cy = py + uy * 2.5;
  const cz = pz + uz * 2.5;

  for (const b of barriers) {
    if (b.max[0] < sMinX || b.min[0] > sMaxX ||
        b.max[1] < sMinY || b.min[1] > sMaxY ||
        b.max[2] < sMinZ || b.min[2] > sMaxZ) {
      continue;
    }
    const base = b.vertOffset * 3;
    if (b.vertCount < 3 || base + 9 > verts.length) continue;
    const nx = b.normal[0], ny = b.normal[1], nz = b.normal[2];
    const nu = nx * ux + ny * uy + nz * uz;
    if (Math.abs(nu) > 0.25) {
      const t = (b.planeD - (nx * ox + ny * oy + nz * oz)) / nu;
      if (t >= 0 && t <= 5.1 && pointInTri3D(
        ox + ux * t, oy + uy * t, oz + uz * t,
        verts[base]!, verts[base + 1]!, verts[base + 2]!,
        verts[base + 3]!, verts[base + 4]!, verts[base + 5]!,
        verts[base + 6]!, verts[base + 7]!, verts[base + 8]!,
      )) {
        return true;
      }
    }
    if (Math.abs(nu) <= 0.5) {
      const d = (nx * cx + ny * cy + nz * cz) - b.planeD;
      if (Math.abs(d) <= pad && pointInTri3D(
        cx - nx * d, cy - ny * d, cz - nz * d,
        verts[base]!, verts[base + 1]!, verts[base + 2]!,
        verts[base + 3]!, verts[base + 4]!, verts[base + 5]!,
        verts[base + 6]!, verts[base + 7]!, verts[base + 8]!,
      )) {
        return true;
      }
    }
  }
  return false;
}

function pointInTri3D(
  px: number, py: number, pz: number,
  ax: number, ay: number, az: number,
  bx: number, by: number, bz: number,
  cx: number, cy: number, cz: number,
): boolean {
  const v0x = cx - ax;
  const v0y = cy - ay;
  const v0z = cz - az;
  const v1x = bx - ax;
  const v1y = by - ay;
  const v1z = bz - az;
  const v2x = px - ax;
  const v2y = py - ay;
  const v2z = pz - az;
  const d00 = v0x * v0x + v0y * v0y + v0z * v0z;
  const d01 = v0x * v1x + v0y * v1y + v0z * v1z;
  const d02 = v0x * v2x + v0y * v2y + v0z * v2z;
  const d11 = v1x * v1x + v1y * v1y + v1z * v1z;
  const d12 = v1x * v2x + v1y * v2y + v1z * v2z;
  const denom = d00 * d11 - d01 * d01;
  if (Math.abs(denom) < 1e-10) return false;
  const inv = 1 / denom;
  const u = (d11 * d02 - d01 * d12) * inv;
  const v = (d00 * d12 - d01 * d02) * inv;
  return u >= -1e-4 && v >= -1e-4 && u + v <= 1 + 1e-4;
}

function putShipStateApi13(v: DataView, at: number, room: number, ship: PreviewModShip): void {
  const hasCrew = (ship.has & 4_194_304) !== 0;
  if (!hasCrew) return;
  const L = LAYOUT.OsmShipState;
  const putU = (f: readonly [number, string, number], val: number | undefined): void => {
    if (f[0] + 4 <= room && val !== undefined) v.setUint32(at + f[0], val >>> 0, true);
  };
  const putF = (f: readonly [number, string, number], val: number | undefined): void => {
    if (f[0] + 4 <= room && val !== undefined && Number.isFinite(val)) v.setFloat32(at + f[0], val, true);
  };
  putU(L.crew_capacity, ship.crewCapacity);
  putU(L.empire_id, ship.empireId);
  if (L.dominant_species[0] + L.dominant_species[2] <= room && ship.dominantSpecies) {
    putText(v, at + L.dominant_species[0], L.dominant_species[2], ship.dominantSpecies);
  }
  putU(L.ship_structure, ship.shipStructure);
  putU(L.ship_flags, ship.shipFlags);
  putF(L.trade_range_ft, ship.tradeRangeFt);
  putU(L.park_spacecraft, ship.parkSpacecraft);
  putF(L.repair_secs, ship.repairSecs);
  putF(L.cargo_used, ship.cargoUsed);
  putF(L.cargo_cap, ship.cargoCap);
  putU(L.parent_ship, ship.parentShip);
  if (L.to_parent[0] + 48 <= room && ship.toParent && ship.toParent.length >= 12) {
    for (let i = 0; i < 12; i++) v.setFloat32(at + L.to_parent[0] + i * 4, ship.toParent[i]!, true);
  }
}

export interface ModRunnerPreviewData {
  readonly rooms?: readonly ModRoomInput[];
  readonly repairNeeds?: readonly ModNeedInput[];
  readonly shots?: readonly ModShotWithAttacker[];
  readonly weapons?: readonly ModWeaponInput[];
  readonly where?: ModWhereInput;
  readonly mapVersion?: number;
  readonly mapStars?: readonly ModMapStarInput[];
  readonly mapLanes?: readonly ModMapLaneInput[];
  readonly mapRoute?: readonly number[];
  readonly mapHere?: { readonly at: Vec3; readonly selectedStar: number };
  readonly panelViewTargetId?: (displayId: number, px: number) => number;
  readonly roster?: readonly ModRosterEntry[];
}

const MAX_FILE_READ_BYTES = 4 * 1024 * 1024;
const OSM_CONTACT_PLANET = 8;
const OSM_CONTACT_STAR = 9;
const SYSTEM_CODE_RE = /(?<![A-Za-z0-9])[A-Z0-9]{1,8}'[A-Z0-9]{1,8}'[A-Z0-9]{1,8}'[a-h](?![A-Za-z0-9])/g;
const SYSTEM_CODE_WHOLE_RE = /^[A-Z0-9]{1,8}'[A-Z0-9]{1,8}'[A-Z0-9]{1,8}'[a-h]$/;
const SYSTEM_COORDS_RE = /\(-?[0-9.]+(e[-+]?[0-9]+)?, -?[0-9.]+(e[-+]?[0-9]+)?, -?[0-9.]+(e[-+]?[0-9]+)?\)/g;
const DEFAULT_STUB_STARS: readonly ModMapStarInput[] = [
  { id: 1, flags: 1 | 8, at: [0, 0, 0], name: 'Sol' },
  { id: 2, flags: 0, at: [12, 8, -3], name: 'SYS-0042' },
];
const DEFAULT_STUB_LANES: readonly ModMapLaneInput[] = [{ from: 1, to: 2, explored: 0 }];

/** Port of hook/src/game/privacy.cpp scrubUnnamedSystem(text). */
export function scrubUnnamedSystem(text: string): string {
  if (text.length === 0) return text;
  if (SYSTEM_CODE_WHOLE_RE.test(text.trim())) return '';
  return text.replace(SYSTEM_CODE_RE, 'UNNAMED').replace(SYSTEM_COORDS_RE, '(-, -, -)');
}

function isUnnamedSystem(star: ModMapStarInput): boolean {
  return (star.flags & 1) === 0 || scrubUnnamedSystem(star.name).trim() === '';
}

function scrubStar(star: ModMapStarInput, hideUnnamed: boolean): ModMapStarInput {
  if (!hideUnnamed) return star;
  const scrubbedName = scrubUnnamedSystem(star.name);
  if ((star.flags & 1) === 0 || scrubbedName.trim() === '') {
    return { id: star.id, flags: star.flags, at: [0, 0, 0], name: '' };
  }
  return scrubbedName === star.name ? star : { ...star, name: scrubbedName };
}

function maskShotAttacker(
  shot: ModShotWithAttacker,
  contacts: readonly { readonly id: number; readonly flags: number }[],
): ModShotInput {
  const mask = (): ModShotInput => ({
    id: shot.id,
    by: shot.by,
    from: [shot.to[0], shot.to[1], shot.to[2]],
    to: shot.to,
    age: shot.age,
  });
  if (shot.attackerHiding === true) return mask();
  // Own ship's fired shots (OSM_SHOT_BAY = 1, OSM_SHOT_TURRET = 2) are always visible.
  if (shot.by === 1 || shot.by === 2) return shot;
  if (shot.by === 0) return mask();
  if (shot.attackerId !== undefined) {
    if (shot.attackerId === 0) return mask();
    const attacker = contacts.find((c) => c.id === shot.attackerId);
    if (!attacker || (attacker.flags & 1) !== 0) return mask();
    return shot;
  }
  // Absent attacker on incoming/other shot: mask origin to equal target.
  return mask();
}

export class ModRunner {
  private readonly exports: ModExports;
  private readonly uses: ReadonlySet<ModUse>;
  private readonly kinds: ReadonlyMap<string, DisplayKind>;
  private readonly assetPacks: ReadonlyMap<string, ModAssetPackData>;
  private readonly ownFiles: Readonly<Record<string, Uint8Array>>;
  private readonly shipHandle = 1;
  private readonly displays = new Map<number, OpenEntry>();
  private readonly loggedOnce = new Set<string>();
  private readonly soundHandles = new Map<number, LoadedSoundMeta>();
  private readonly soundPackBytes = new Map<string, number>();
  private readonly meshHandles = new Map<number, CreatedMeshMeta>();
  private readonly meshPackTris = new Map<string, number>();
  private readonly meshPackBytes = new Map<string, number>();
  private readonly partMeshHandles = new Set<number>();
  private stagedFolders: Readonly<Record<string, StagedFolderData>>;
  private hideUnnamedSystems: boolean;
  private playingVoices = new Set<number>();
  private previewData: ModRunnerPreviewData = {};

  private ship: PreviewModShip | null = null;
  private taggedParts: readonly ModTaggedPartInfo[] = [];
  private hullXyz: Float32Array | null = null;
  private eye: Vec3 | null = null;
  private startMs: number | null = null;
  private inCall = 0;

  private shipPace = PACE;
  private shipHasDrawn = false;
  private lastShipDrawMs = -Infinity;
  private nextShipDrawMs = -Infinity;
  private nextSoundHandle = 1;
  private nextVoiceHandle = 1;
  private nextMeshHandle = 1;
  private nextArchetypeHandle = 1;
  private nextClipHandle = 1;

  private readonly archetypes = new Set<number>();
  private readonly readyArchetypes = new Set<number>();
  private readonly clips = new Set<number>();
  private readonly store = new Map<string, Uint8Array>();
  private storeBytes = 0;
  private walkSnapshot: ModWalkSnapshot | null = null;
  private playerView: ModPlayerView | null = null;

  private panel: PanelBuild | null = null;
  private scene: SceneBuild | null = null;
  private outPanels: { id: number; steps: { ground: number; steps: Step[] } }[] = [];
  private outScenes: { id: number; scene: Scene }[] = [];
  private outPaces: { id: number; pace: number }[] = [];
  private outLog: string[] = [];

  private outAudio: ModAudioCmd[] = [];
  private outMusic: ModMusicCmd[] = [];
  private outLights: ModLight[] = [];
  private outClearLights: number[] = [];
  private outRoomLightScales: ModRoomLightScale[] = [];
  private outParticles: ModParticle[] = [];
  private outShipScene: Scene | null | undefined = undefined;
  private outMeshes: ModMeshCmd[] = [];
  private outShipPace: number | undefined = undefined;
  private outArchetypes: ModArchetypeCmd[] = [];
  private outClips: ModClipCmd[] = [];
  private outActors: ModActorBatchCmd[] = [];
  private outBubbles: ModSpeechBubbleCmd[] = [];
  private outPrompt: ModUiPromptCmd | null | undefined = undefined;
  private outCard: ModDialogueCardCmd | null | undefined = undefined;
  private outStorageDeltas: ModStorageDelta[] = [];

  /** Starts the mod: `_initialize`, then osm_mod_start. Throws an Error with the reason when `troubleWith` has one or the mod says it can't run. */
  constructor(
    readonly module: WebAssembly.Module,
    readonly manifest: ModManifest,
    readonly options: Readonly<Record<string, string>> = {},
    assetPacks: readonly ModAssetPackData[] = [],
    ownFiles: Readonly<Record<string, Uint8Array>> = {},
    stagedFolders: Readonly<Record<string, StagedFolderData>> = {},
    hideUnnamedSystems = false,
    initialStorage: Readonly<Record<string, Uint8Array>> = {},
  ) {
    const trouble = troubleWith(module, manifest);
    if (trouble !== null) throw new Error(trouble);

    this.uses = new Set(manifest.uses);
    this.kinds = new Map(manifest.displays.map((d) => [d.kind, d]));
    this.assetPacks = new Map(assetPacks.map((p) => [p.id, p]));
    this.ownFiles = ownFiles;
    this.stagedFolders = stagedFolders;
    this.hideUnnamedSystems = hideUnnamedSystems;

    for (const [k, v] of Object.entries(initialStorage)) {
      if (this.store.size >= MAX_STORE_KEYS) break;
      if (!isValidStoreKey(k) || !(v instanceof Uint8Array)) continue;
      if (v.byteLength > MAX_STORE_KEY_BYTES) continue;
      if (this.storeBytes + v.byteLength > MAX_STORE_TOTAL_BYTES) break;
      this.store.set(k, v.slice());
      this.storeBytes += v.byteLength;
    }

    const instance = new WebAssembly.Instance(module, { osm: this.imports() });
    this.exports = instance.exports as unknown as ModExports;

    if (this.exports.memory.buffer.byteLength > MOST_MEMORY) {
      throw new Error(`memory ${this.exports.memory.buffer.byteLength} exceeds limit of ${MOST_MEMORY} bytes`);
    }

    this.exports._initialize();
    const ok = this.call(() => this.exports.osm_mod_start());
    if (!ok) throw new Error(`${manifest.id} refused to start`);
  }

  /** Whether the module exports the optional API 1.1 `osm_ship_draw` callback. */
  get hasShipDraw(): boolean {
    return typeof this.exports.osm_ship_draw === 'function';
  }

  /** Updates pre-staged sandboxed folder contents for API 1.2 `osm_files` / `osm_file_read`. */
  setStagedFolders(folders: Readonly<Record<string, StagedFolderData>>): void {
    this.stagedFolders = { ...this.stagedFolders, ...folders };
  }

  /** Updates the API 1.2 privacy toggle for scrubbing unnamed system codes/coords in `osm_map_*`. */
  setHideUnnamedSystems(hide: boolean): void {
    this.hideUnnamedSystems = hide;
  }

  /** Updates the snapshot of actively playing audio voice handles from `ModAudio`. */
  setPlayingVoices(voices: readonly number[]): void {
    this.playingVoices = new Set(voices.map((v) => v >>> 0));
  }

  /** Supplies optional API 1.2 preview data (`rooms`, `repairNeeds`, `shots`, `weapons`, `where`, `map*`, `panelViewTargetId`). */
  setPreviewData(data: ModRunnerPreviewData): void {
    this.previewData = { ...this.previewData, ...data };
  }

  /** Drains queued async music commands emitted by `osm_music_play` / `osm_music_stop`. */
  drainMusic(): ModMusicCmd[] {
    if (this.outMusic.length === 0) return [];
    const out = this.outMusic;
    this.outMusic = [];
    return out;
  }

  /** Drains queued persistent storage write/delete deltas emitted outside `draw()`. */
  drainStorageDeltas(): ModStorageDelta[] {
    if (this.outStorageDeltas.length === 0) return [];
    const out = this.outStorageDeltas;
    this.outStorageDeltas = [];
    return out;
  }

  /** Drains queued archetype/clip creation and free commands emitted outside `draw()`. */
  drainActorAssets(): { readonly archetypes: readonly ModArchetypeCmd[]; readonly clips: readonly ModClipCmd[] } {
    if (this.outArchetypes.length === 0 && this.outClips.length === 0) {
      return { archetypes: [], clips: [] };
    }
    const archetypes = this.outArchetypes;
    const clips = this.outClips;
    this.outArchetypes = [];
    this.outClips = [];
    return { archetypes, clips };
  }

  /** Updates readiness status of an archetype handle once the renderer finishes loading (or fails). */
  setArchetypeReady(handle: number, ready: boolean): void {
    const id = handle >>> 0;
    if (!this.archetypes.has(id)) return;
    if (ready) this.readyArchetypes.add(id);
    else this.readyArchetypes.delete(id);
  }

  /** Stores the API 1.3 static ship walk-geometry snapshot forwarded once per Preview run. */
  setWalkSnapshot(snapshot: ModWalkSnapshot): void {
    this.walkSnapshot = snapshot;
  }

  /** Updates the API 1.3 live player pose/gaze view for `osm_player_view`. */
  setPlayerView(view: ModPlayerView | null): void {
    this.playerView = view;
  }

  /** Dispatches `OSM_EVENT_INTERACT (27)` or `OSM_EVENT_UI_CHOICE (28)` to mods holding `ui` (without requiring `events`). */
  uiEvent(kind: 27 | 28, actorId: number, value: number): void {
    if (!this.allow('ui', kind === 27 ? 'OSM_EVENT_INTERACT' : 'OSM_EVENT_UI_CHOICE')) return;
    const ptr = this.scratch(LAYOUT.OsmEvent.bytes);
    if (ptr === 0) return;
    putEvent(this.view(), ptr, {
      kind,
      side: 0,
      system: 0,
      part: 0,
      contact: actorId >>> 0,
      value,
    });
    this.call(() => this.exports.osm_event(this.shipHandle, ptr));
  }

  private hasShipDrawCap(): boolean {
    return (
      this.uses.has('effects') ||
      this.uses.has('actors') ||
      this.uses.has('world') ||
      this.uses.has('ui') ||
      this.uses.has('storage')
    );
  }

  /** The mod hears of it with the next draw, once a ship was fed. */
  open(d: ShownDisplay): void {
    const kind = this.kinds.get(d.face.kind) ?? { kind: d.face.kind, hologram: d.hologram };
    this.displays.set(d.id, { display: d, kind, opened: false, pace: PACE, hasDrawn: false, lastDrawMs: -Infinity });
  }

  /** The ship as it is now. Gives the mod the events since the feed before (`events` in its uses). */
  feed(ship: PreviewModShip, taggedParts?: readonly ModTaggedPartInfo[]): void {
    const before = this.ship;
    this.ship = ship;
    if (taggedParts !== undefined) this.taggedParts = taggedParts;
    if (before === null || !this.uses.has('events')) return;
    const allowContacts = this.uses.has('contacts');
    for (const ev of eventsBetween(before, ship)) {
      if (!allowContacts && (ev.kind === 7 || ev.kind === 8)) continue;
      const ptr = this.scratch(LAYOUT.OsmEvent.bytes);
      if (ptr === 0) break;
      putEvent(this.view(), ptr, ev);
      this.call(() => this.exports.osm_event(this.shipHandle, ptr));
    }
  }

  /** The triangles of the ship's hull; until then osm_ship_triangles answers 0. */
  hull(xyz: Float32Array): void {
    this.hullXyz = xyz;
  }

  /**
   * Has each open display draw that is due by its pace, and calls optional `osm_ship_draw` even when zero `#osd1-` displays are open.
   * `now`: the page's clock, in ms; the mod's seconds run from its start. `eye`: the viewer's, in the ship's frame.
   * `shipDraw`: pass `false` to skip `osm_ship_draw` (for example on externally viewed cloaked ships).
   */
  draw(now: number, eye: Vec3 | null, shipDraw = true): ModPictures {
    this.eye = eye;
    if (this.startMs === null) this.startMs = now;
    const seconds = Math.max(0, (now - this.startMs) / 1000);

    if (this.ship !== null) {
      for (const entry of this.displays.values()) {
        if (!entry.opened) this.openNow(entry);
        const intervalMs = 1000 / entry.pace;
        if (entry.hasDrawn && now - entry.lastDrawMs < intervalMs - 1e-3) continue;
        this.panel = null;
        this.scene = null;
        this.call(() => this.exports.osm_display_draw(entry.display.id, seconds));
        this.panel = null;
        this.scene = null;
        entry.hasDrawn = true;
        entry.lastDrawMs = now;
      }

      if (shipDraw && this.hasShipDraw && this.hasShipDrawCap()) {
        const tolMs = this.shipPace >= 30 ? 2.0 : 1e-3;
        if (!this.shipHasDrawn || now + tolMs >= this.nextShipDrawMs) {
          this.panel = null;
          this.scene = null;
          this.call(() => this.exports.osm_ship_draw!(this.shipHandle, seconds));
          this.panel = null;
          this.scene = null;
          const nextIntervalMs = 1000 / this.shipPace;
          this.nextShipDrawMs =
            !this.shipHasDrawn || now - this.nextShipDrawMs > nextIntervalMs
              ? now + nextIntervalMs
              : this.nextShipDrawMs + nextIntervalMs;
          this.shipHasDrawn = true;
          this.lastShipDrawMs = now;
        }
      }
    }

    const effects = this.collectEffects();
    const pictures: ModPictures = {
      panels: this.outPanels,
      scenes: this.outScenes,
      paces: this.outPaces,
      log: this.outLog,
      ...(effects !== undefined ? { effects } : {}),
      ...(this.outArchetypes.length > 0 ? { archetypes: this.outArchetypes } : {}),
      ...(this.outClips.length > 0 ? { clips: this.outClips } : {}),
      ...(this.outActors.length > 0 ? { actors: this.outActors } : {}),
      ...(this.outBubbles.length > 0 ? { bubbles: this.outBubbles } : {}),
      ...(this.outPrompt !== undefined ? { prompt: this.outPrompt } : {}),
      ...(this.outCard !== undefined ? { card: this.outCard } : {}),
      ...(this.outStorageDeltas.length > 0 ? { storageDeltas: this.outStorageDeltas } : {}),
    };
    this.resetOutputs();
    return pictures;
  }

  private resetOutputs(): void {
    this.outPanels = [];
    this.outScenes = [];
    this.outPaces = [];
    this.outLog = [];
    this.outAudio = [];
    this.outLights = [];
    this.outClearLights = [];
    this.outRoomLightScales = [];
    this.outParticles = [];
    this.outShipScene = undefined;
    this.outMeshes = [];
    this.outShipPace = undefined;
    this.outArchetypes = [];
    this.outClips = [];
    this.outActors = [];
    this.outBubbles = [];
    this.outPrompt = undefined;
    this.outCard = undefined;
    this.outStorageDeltas = [];
  }

  close(id: number): void {
    const entry = this.displays.get(id);
    if (!entry) return;
    if (entry.opened) this.call(() => this.exports.osm_display_close(id));
    this.displays.delete(id);
  }

  private collectEffects(): ModEffects | undefined {
    const hasAny =
      this.outAudio.length > 0 ||
      this.outLights.length > 0 ||
      this.outClearLights.length > 0 ||
      this.outRoomLightScales.length > 0 ||
      this.outParticles.length > 0 ||
      this.outShipScene !== undefined ||
      this.outMeshes.length > 0 ||
      this.outShipPace !== undefined;
    if (!hasAny) return undefined;
    return {
      ...(this.outAudio.length > 0 ? { audio: this.outAudio } : {}),
      ...(this.outLights.length > 0 ? { lights: this.outLights } : {}),
      ...(this.outClearLights.length > 0 ? { clearLights: this.outClearLights } : {}),
      ...(this.outRoomLightScales.length > 0 ? { roomLightScales: this.outRoomLightScales } : {}),
      ...(this.outParticles.length > 0 ? { particles: this.outParticles } : {}),
      ...(this.outShipScene !== undefined ? { shipScene: this.outShipScene } : {}),
      ...(this.outMeshes.length > 0 ? { meshes: this.outMeshes } : {}),
      ...(this.outShipPace !== undefined ? { shipPace: this.outShipPace } : {}),
    };
  }

  private openNow(entry: OpenEntry): void {
    const ptr = this.scratch(LAYOUT.OsmDisplayInfo.bytes);
    if (ptr === 0) {
      this.logOnce('scratch', 'osm_mod_scratch refused OsmDisplayInfo');
      return;
    }
    const face = entry.display.face as typeof entry.display.face & {
      readonly raise10?: number;
      readonly holo?: boolean;
      readonly building?: number;
      readonly place?: Vec3;
    };
    const mid: Vec3 = [face.toShip[3]!, face.toShip[7]!, face.toShip[11]!];
    putDisplayInfo(this.view(), ptr, this.shipHandle, entry.display, entry.kind, {
      raise10: face.raise10 ?? 0,
      holo: face.holo ?? false,
      building: face.building ?? 0,
      place: face.place ?? mid,
    });
    this.call(() => this.exports.osm_display_open(entry.display.id, ptr));
    entry.opened = true;
  }

  private call<T>(fn: () => T): T {
    this.inCall++;
    try {
      return fn();
    } finally {
      this.inCall--;
    }
  }

  private scratch(bytes: number): number {
    if (!Number.isFinite(bytes) || bytes <= 0 || bytes > MAX_SCRATCH_BYTES) return 0;
    const ptr = this.exports.osm_mod_scratch(bytes) >>> 0;
    if (ptr === 0 || !this.hasBytes(ptr, bytes)) return 0;
    return ptr;
  }

  private view(): DataView {
    const buf = this.exports.memory.buffer;
    if (buf.byteLength > MOST_MEMORY) {
      throw new Error(`memory ${buf.byteLength} exceeds limit of ${MOST_MEMORY} bytes`);
    }
    return new DataView(buf);
  }

  private hasBytes(ptr: number, bytes: number): boolean {
    const p = ptr >>> 0;
    if (!Number.isFinite(bytes) || bytes < 0) return false;
    return p + bytes <= this.view().byteLength;
  }

  private readCString(ptr: number, most = MOST_TEXT_BYTES): string | null {
    const p = ptr >>> 0;
    const v = this.view();
    if (p >= v.byteLength) return null;
    const limit = Math.min(most, v.byteLength - p);
    let end = 0;
    while (end < limit && v.getUint8(p + end) !== 0) end++;
    if (end === limit && p + end < v.byteLength) {
      while (end > 0 && (v.getUint8(p + end) & 0xc0) === 0x80) end--;
    }
    return UTF8_DECODER.decode(new Uint8Array(v.buffer, v.byteOffset + p, end));
  }

  /** Reads an optional C string: returns `''` when `ptr === 0`, or `null` if non-null and invalid/out-of-bounds. */
  private readOptionalCString(ptr: number, most = MOST_TEXT_BYTES): string | null {
    if ((ptr >>> 0) === 0) return '';
    return this.readCString(ptr, most);
  }

  private resolvePackFile(rawPackId: string, file: string): Uint8Array | undefined {
    const isOwn = rawPackId === '' || rawPackId === this.manifest.id;
    if (isOwn && Object.hasOwn(this.ownFiles, file)) return this.ownFiles[file];
    if (rawPackId !== '') return this.assetPacks.get(rawPackId)?.files[file];
    return undefined;
  }

  private readFloats(ptr: number, count: number): Float32Array | null {
    const p = ptr >>> 0;
    const bytes = count * 4;
    if (!this.hasBytes(p, bytes)) return null;
    if (IS_LITTLE_ENDIAN) return new Float32Array(this.exports.memory.buffer.slice(p, p + bytes));
    const v = this.view();
    const out = new Float32Array(count);
    for (let i = 0; i < count; i++) out[i] = v.getFloat32(p + i * 4, true);
    return out;
  }

  private readU32s(ptr: number, count: number): Uint32Array | null {
    const p = ptr >>> 0;
    const bytes = count * 4;
    if (!this.hasBytes(p, bytes)) return null;
    if (IS_LITTLE_ENDIAN) return new Uint32Array(this.exports.memory.buffer.slice(p, p + bytes));
    const v = this.view();
    const out = new Uint32Array(count);
    for (let i = 0; i < count; i++) out[i] = v.getUint32(p + i * 4, true);
    return out;
  }

  private readU8s(ptr: number, count: number): Uint8Array | null {
    const p = ptr >>> 0;
    if (!this.hasBytes(p, count)) return null;
    const buf = this.exports.memory.buffer;
    return new Uint8Array(buf.slice(p, p + count));
  }

  private logLine(line: string): void {
    if (this.outLog.length < MOST_LOG_LINES) this.outLog.push(line);
  }

  private logOnce(key: string, line: string): void {
    if (this.loggedOnce.has(key)) return;
    this.loggedOnce.add(key);
    this.logLine(line);
  }

  private allow(use: ModUse, callName: string): boolean {
    if (this.uses.has(use)) return true;
    this.logOnce(`use:${use}`, `call to ${callName} ignored: "${use}" is not in uses`);
    return false;
  }

  private canStep(b: PanelBuild): boolean {
    if (b.steps.length < MOST_STEPS) return true;
    this.logOnce('steps', `panel exceeds ${MOST_STEPS} steps`);
    return false;
  }

  private sceneLinesInto(xyzPtr: number, points: number, widthPx: number, rgba: number): void {
    const b = this.scene;
    if (!b || !Number.isFinite(widthPx)) return;
    const wanted = Math.floor((points >>> 0) / 2) * 2;
    if (wanted === 0) return;
    const room = Math.floor((MOST_POINTS - b.points) / 2) * 2;
    if (wanted > room) this.logOnce('points', `scene exceeds ${MOST_POINTS} points`);
    const take = Math.min(wanted, room);
    if (take < 2) return;
    const xyz = this.readFloats(xyzPtr, take * 3);
    if (!xyz || !allFinite(xyz)) return;
    b.points += take;
    b.pieces.push({ kind: 'lines', xyz, widthPx, rgba: rgba >>> 0 });
  }

  private scenePointsInto(xyzPtr: number, points: number, sizePx: number, rgba: number): void {
    const b = this.scene;
    if (!b || !Number.isFinite(sizePx)) return;
    const wanted = points >>> 0;
    if (wanted === 0) return;
    const room = MOST_POINTS - b.points;
    if (wanted > room) this.logOnce('points', `scene exceeds ${MOST_POINTS} points`);
    const take = Math.min(wanted, room);
    if (take < 1) return;
    const xyz = this.readFloats(xyzPtr, take * 3);
    if (!xyz || !allFinite(xyz)) return;
    b.points += take;
    b.pieces.push({ kind: 'points', xyz, sizePx, rgba: rgba >>> 0 });
  }

  private sceneMeshInto(xyzPtr: number, points: number, triPtr: number, indices: number, rgba: number): void {
    const b = this.scene;
    if (!b) return;
    const pts = points >>> 0;
    const idx = Math.floor((indices >>> 0) / 3) * 3;
    if (pts === 0 || idx === 0) return;
    if (pts > MOST_POINTS - b.points) {
      this.logOnce('points', `scene exceeds ${MOST_POINTS} points`);
      return;
    }
    if (idx > MOST_INDICES - b.indices) {
      this.logOnce('indices', `scene exceeds ${MOST_INDICES} indices`);
      return;
    }
    const xyz = this.readFloats(xyzPtr, pts * 3);
    if (!xyz || !allFinite(xyz)) return;
    const triangles = this.readU32s(triPtr, idx);
    if (!triangles) return;
    for (let i = 0; i < triangles.length; i++) {
      if (triangles[i]! >= pts) return;
    }
    b.points += pts;
    b.indices += idx;
    b.pieces.push({ kind: 'mesh', xyz, triangles, rgba: rgba >>> 0 });
  }

  private sceneTextInto(x: number, y: number, z: number, sizeFt: number, align: number, rgba: number, textPtr: number): void {
    const b = this.scene;
    if (!b) return;
    if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(z) || !Number.isFinite(sizeFt)) return;
    if (b.points >= MOST_POINTS) {
      this.logOnce('points', `scene exceeds ${MOST_POINTS} points`);
      return;
    }
    const text = this.readCString(textPtr, MOST_TEXT_BYTES);
    if (text === null) return;
    b.points += 1;
    b.pieces.push({ kind: 'text', at: [x, y, z], sizeFt, align: align >>> 0, rgba: rgba >>> 0, text });
  }

  private imports(): Record<string, (...args: number[]) => number | void> {
    return {
      // ---- API 1.0 ----
      osm_log: (textPtr) => {
        const text = this.readCString(textPtr, MOST_TEXT_BYTES);
        if (text !== null) this.logLine(text);
      },
      osm_aboard: (display) => {
        const id = display >>> 0;
        return this.ship !== null && this.ship.aboard && this.displays.has(id) ? 1 : 0;
      },
      osm_viewer: (display, eyePtr) => {
        const id = display >>> 0;
        if (!this.hasBytes(eyePtr, 12)) return 0;
        const v = this.view();
        const p = eyePtr >>> 0;
        const entry = this.displays.get(id);
        if (!entry || this.eye === null) {
          v.setFloat32(p, 0, true);
          v.setFloat32(p + 4, 0, true);
          v.setFloat32(p + 8, 0, true);
          return 0;
        }
        const local = inDisplay(entry.display.face, this.eye);
        v.setFloat32(p, local[0], true);
        v.setFloat32(p + 4, local[1], true);
        v.setFloat32(p + 8, local[2], true);
        return 1;
      },
      osm_ship_state: (ship, outPtr) => {
        if (!this.allow('ship', 'osm_ship_state')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null) return 0;
        if (!this.hasBytes(outPtr, 4)) return 0;
        const p = outPtr >>> 0;
        const v = this.view();
        const size = v.getUint32(p, true);
        if (size < 4 || !this.hasBytes(p, size)) return 0;
        const room = Math.min(size, LAYOUT.OsmShipState.bytes);
        new Uint8Array(v.buffer, v.byteOffset + p, room).fill(0);
        v.setUint32(p, size, true);
        if (this.hideUnnamedSystems) {
          const shipWithPlace = this.ship as PreviewModShip & { readonly place?: string };
          putShipState(v, p, room, {
            ...this.ship,
            ftlDest: scrubUnnamedSystem(this.ship.ftlDest ?? ''),
            ...(shipWithPlace.place !== undefined ? { place: scrubUnnamedSystem(shipWithPlace.place) } : {}),
          });
        } else {
          putShipState(v, p, room, this.ship);
        }
        putShipStateApi13(v, p, room, this.ship);
        return 1;
      },
      osm_systems: (ship, outPtr, stride, most) => {
        if (!this.allow('ship', 'osm_systems')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null) return 0;
        const list = this.ship.systems;
        const st = stride >>> 0;
        const m = most >>> 0;
        if (m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          const p = outPtr >>> 0;
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putSystem(v, p + i * st, st, list[i]!);
          }
        }
        return list.length;
      },
      osm_stations: (ship, outPtr, stride, most) => {
        if (!this.allow('ship', 'osm_stations')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null) return 0;
        const list = this.ship.stations;
        const st = stride >>> 0;
        const m = most >>> 0;
        if (m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          const p = outPtr >>> 0;
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putStation(v, p + i * st, st, list[i]!);
          }
        }
        return list.length;
      },
      osm_contacts: (ship, outPtr, stride, most) => {
        if (!this.allow('contacts', 'osm_contacts')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null) return 0;
        const all = this.ship.contacts;
        if (all.length > MOST_CONTACTS) this.logOnce('contacts', `contacts truncated to ${MOST_CONTACTS}`);
        const count = Math.min(all.length, MOST_CONTACTS);
        const st = stride >>> 0;
        const m = most >>> 0;
        if (m > 0 && st > 0 && count > 0) {
          const n = Math.min(count, m);
          const p = outPtr >>> 0;
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) {
              const c = all[i]!;
              const scrubbed =
                this.hideUnnamedSystems && (c.kind === OSM_CONTACT_STAR || c.kind === OSM_CONTACT_PLANET)
                  ? { ...c, name: scrubUnnamedSystem(c.name) }
                  : c;
              putContact(v, p + i * st, st, scrubbed);
            }
          }
        }
        return count;
      },
      osm_contacts_source: (ship) => {
        if (!this.allow('contacts', 'osm_contacts_source')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null) return 0;
        return this.ship.source;
      },
      osm_ship_triangles: (ship, first, xyzPtr, most) => {
        if (!this.allow('shape', 'osm_ship_triangles')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.hullXyz === null || this.hullXyz.length < 9) return 0;
        const total = Math.floor(this.hullXyz.length / 9);
        const f = first >>> 0;
        const m = most >>> 0;
        if (m > 0 && f < total) {
          const n = Math.min(m, total - f);
          const p = xyzPtr >>> 0;
          if (this.hasBytes(p, n * 36)) {
            const src = f * 9;
            if (IS_LITTLE_ENDIAN) {
              if ((p & 3) === 0) {
                new Float32Array(this.exports.memory.buffer, p, n * 9).set(this.hullXyz.subarray(src, src + n * 9));
              } else {
                new Uint8Array(this.exports.memory.buffer, p, n * 36).set(
                  new Uint8Array(this.hullXyz.buffer, this.hullXyz.byteOffset + src * 4, n * 36),
                );
              }
            } else {
              const v = this.view();
              for (let i = 0; i < n * 9; i++) v.setFloat32(p + i * 4, this.hullXyz[src + i]!, true);
            }
          }
        }
        return total;
      },
      osm_option: (idPtr, outPtr, most) => {
        const id = this.readCString(idPtr, 128);
        if (id === null) return 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        const opt = this.manifest.options.find((o) => o.id === id);
        if (!opt) {
          if (m > 0 && this.hasBytes(p, 1)) this.view().setUint8(p, 0);
          return 0;
        }
        const optType = opt.type ?? 'choice';
        if (optType === 'folder') {
          const configured = Object.hasOwn(this.stagedFolders, id) || this.options[id] === '1';
          if (m > 0 && this.hasBytes(p, m)) putText(this.view(), p, m, configured ? '1' : '');
          return configured ? 1 : 0;
        }
        if (optType === 'pack-ref') {
          const packOpt = opt as Extract<ModOption, { type: 'pack-ref' }>;
          const chosen = this.options[id];
          const value = chosen !== undefined && chosen !== '' ? chosen : (packOpt.default ?? '');
          if (m > 0 && this.hasBytes(p, m)) putText(this.view(), p, m, value);
          return value !== '' ? 1 : 0;
        }
        const choiceOpt = opt as Extract<ModOption, { choices: readonly { value: string; name: string }[]; default: string }>;
        const chosen = this.options[id];
        const value = chosen !== undefined && choiceOpt.choices.some((c) => c.value === chosen) ? chosen : choiceOpt.default;
        if (m > 0 && this.hasBytes(p, m)) putText(this.view(), p, m, value);
        return 1;
      },
      osm_pace: (display, times) => {
        const entry = this.displays.get(display >>> 0);
        if (!entry) return;
        const pace = Math.max(1, Math.min(MOST_PACE, Math.round(times >>> 0)));
        if (pace === entry.pace) return;
        entry.pace = pace;
        this.outPaces.push({ id: entry.display.id, pace });
      },
      osm_panel_begin: (display, rgba) => {
        if (this.inCall === 0) return;
        if (!this.allow('panels', 'osm_panel_begin')) return;
        const id = display >>> 0;
        if (!this.displays.has(id)) return;
        this.panel = { id, ground: rgba >>> 0, steps: [] };
      },
      osm_panel_rect: (x, y, w, h, radius, rgba) => {
        const b = this.panel;
        if (!b || !this.canStep(b)) return;
        if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(w) || !Number.isFinite(h) || !Number.isFinite(radius)) return;
        b.steps.push({ kind: 'rect', x, y, w, h, radius, rgba: rgba >>> 0 });
      },
      osm_panel_line: (x1, y1, x2, y2, width, rgba) => {
        const b = this.panel;
        if (!b || !this.canStep(b)) return;
        if (!Number.isFinite(x1) || !Number.isFinite(y1) || !Number.isFinite(x2) || !Number.isFinite(y2) || !Number.isFinite(width)) return;
        b.steps.push({ kind: 'line', x1, y1, x2, y2, width, rgba: rgba >>> 0 });
      },
      osm_panel_shape: (xyPtr, points, rgba) => {
        const b = this.panel;
        if (!b || !this.canStep(b)) return;
        const n = points >>> 0;
        if (n < 3) return;
        if (n > MOST_POINTS) {
          this.logOnce('points', `scene or shape exceeds ${MOST_POINTS} points`);
          return;
        }
        const xy = this.readFloats(xyPtr, n * 2);
        if (!xy || !allFinite(xy)) return;
        b.steps.push({ kind: 'shape', xy, rgba: rgba >>> 0 });
      },
      osm_panel_text: (x, y, size, align, rgba, textPtr) => {
        const b = this.panel;
        if (!b || !this.canStep(b)) return;
        if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(size)) return;
        const text = this.readCString(textPtr, MOST_TEXT_BYTES);
        if (text === null) return;
        b.steps.push({ kind: 'text', x, y, size, align: align >>> 0, rgba: rgba >>> 0, text });
      },
      osm_panel_pixels: (w, h, rgbaPtr) => {
        const b = this.panel;
        if (!b || !this.canStep(b)) return;
        const width = w >>> 0;
        const height = h >>> 0;
        if (width === 0 || height === 0) return;
        if (width > MOST_PIXELS || height > MOST_PIXELS) {
          this.logOnce('pixels', `panel pixels exceed ${MOST_PIXELS} a side`);
          return;
        }
        const px = this.readU8s(rgbaPtr, width * height * 4);
        if (!px) return;
        b.steps.push({ kind: 'pixels', w: width, h: height, px });
      },
      osm_panel_end: () => {
        const b = this.panel;
        if (!b) return;
        this.panel = null;
        const idx = this.outPanels.findIndex((p) => p.id === b.id);
        const item = { id: b.id, steps: { ground: b.ground, steps: b.steps } };
        if (idx >= 0) this.outPanels[idx] = item;
        else this.outPanels.push(item);
      },
      osm_scene_begin: (display) => {
        if (this.inCall === 0) return;
        if (!this.allow('holograms', 'osm_scene_begin')) return;
        const id = display >>> 0;
        if (!this.displays.has(id)) return;
        this.scene = { id, pieces: [], points: 0, indices: 0, isShip: false };
      },
      osm_scene_lines: (xyzPtr, points, widthPx, rgba) => {
        if (this.scene && !this.scene.isShip) this.sceneLinesInto(xyzPtr, points, widthPx, rgba);
      },
      osm_scene_points: (xyzPtr, points, sizePx, rgba) => {
        if (this.scene && !this.scene.isShip) this.scenePointsInto(xyzPtr, points, sizePx, rgba);
      },
      osm_scene_mesh: (xyzPtr, points, triPtr, indices, rgba) => {
        if (this.scene && !this.scene.isShip) this.sceneMeshInto(xyzPtr, points, triPtr, indices, rgba);
      },
      osm_scene_text: (x, y, z, sizeFt, align, rgba, textPtr) => {
        if (this.scene && !this.scene.isShip) this.sceneTextInto(x, y, z, sizeFt, align, rgba, textPtr);
      },
      osm_scene_panel: (cornerPtr, rightPtr, upPtr) => {
        if (!this.allow('panels', 'osm_scene_panel')) return;
        const b = this.scene;
        if (!b || b.isShip) return;
        if (b.points >= MOST_POINTS) {
          this.logOnce('points', `scene exceeds ${MOST_POINTS} points`);
          return;
        }
        const corner = this.readFloats(cornerPtr, 3);
        const right = this.readFloats(rightPtr, 3);
        const up = this.readFloats(upPtr, 3);
        if (!corner || !right || !up || !allFinite(corner) || !allFinite(right) || !allFinite(up)) return;
        b.points += 1;
        b.pieces.push({
          kind: 'panel',
          corner: [corner[0]!, corner[1]!, corner[2]!],
          right: [right[0]!, right[1]!, right[2]!],
          up: [up[0]!, up[1]!, up[2]!],
        });
      },
      osm_scene_end: () => {
        const b = this.scene;
        if (!b || b.isShip) return;
        this.scene = null;
        const idx = this.outScenes.findIndex((s) => s.id === b.id);
        const item = { id: b.id, scene: { pieces: coalesceScenePieces(b.pieces) } };
        if (idx >= 0) this.outScenes[idx] = item;
        else this.outScenes.push(item);
      },

      // ---- API 1.1: Ship pace & effects ----
      osm_ship_pace: (ship, times) => {
        if (!this.hasShipDrawCap()) {
          this.logOnce('use:ship_pace', 'call to osm_ship_pace ignored: requires effects, actors, world, ui, or storage in uses');
          return;
        }
        if ((ship >>> 0) !== this.shipHandle) return;
        const pace = Math.max(1, Math.min(MOST_PACE, Math.round(times >>> 0)));
        if (pace === this.shipPace) return;
        this.shipPace = pace;
        this.outShipPace = pace;
        if (this.shipHasDrawn) this.nextShipDrawMs = this.lastShipDrawMs + 1000 / pace;
      },
      osm_particles_emit: (ship, listPtr, count) => {
        if (!this.allow('effects', 'osm_particles_emit')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        const wanted = count >>> 0;
        const room = MAX_PARTICLES - this.outParticles.length;
        if (wanted === 0 || room <= 0) return;
        const take = Math.min(wanted, room);
        if (wanted > room) this.logOnce('particles', `particles capped at ${MAX_PARTICLES}`);
        const stride = LAYOUT.OsmParticle.bytes;
        const p = listPtr >>> 0;
        if (!this.hasBytes(p, take * stride)) return;
        const v = this.view();
        for (let i = 0; i < take; i++) {
          const base = p + i * stride;
          const ax = v.getFloat32(base, true);
          const ay = v.getFloat32(base + 4, true);
          const az = v.getFloat32(base + 8, true);
          const vx = v.getFloat32(base + 12, true);
          const vy = v.getFloat32(base + 16, true);
          const vz = v.getFloat32(base + 20, true);
          const sizeStart = v.getFloat32(base + 24, true);
          const sizeEnd = v.getFloat32(base + 28, true);
          const rgbaStart = v.getUint32(base + 32, true);
          const rgbaEnd = v.getUint32(base + 36, true);
          const lifetime = v.getFloat32(base + 40, true);
          const drag = v.getFloat32(base + 44, true);
          const gravity = v.getFloat32(base + 48, true);
          const styleRaw = v.getUint32(base + 52, true);
          if (!allFinite([ax, ay, az, vx, vy, vz, sizeStart, sizeEnd, lifetime, drag, gravity])) continue;
          if (lifetime <= 0) continue;
          const style = (styleRaw <= 3 ? styleRaw : 0) as 0 | 1 | 2 | 3;
          this.outParticles.push({
            at: [ax, ay, az],
            vel: [vx, vy, vz],
            sizeStart: Math.max(0, sizeStart),
            sizeEnd: Math.max(0, sizeEnd),
            rgbaStart,
            rgbaEnd,
            lifetime,
            drag: Math.max(0, drag),
            gravity,
            style,
          });
        }
      },
      osm_ship_scene_begin: (ship) => {
        if (this.inCall === 0) return;
        if (!this.allow('effects', 'osm_ship_scene_begin')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        this.scene = { id: this.shipHandle, pieces: [], points: 0, indices: 0, isShip: true };
      },
      osm_ship_scene_lines: (xyzPtr, points, widthPx, rgba) => {
        if (this.scene && this.scene.isShip) this.sceneLinesInto(xyzPtr, points, widthPx, rgba);
      },
      osm_ship_scene_points: (xyzPtr, points, sizePx, rgba) => {
        if (this.scene && this.scene.isShip) this.scenePointsInto(xyzPtr, points, sizePx, rgba);
      },
      osm_ship_scene_mesh: (xyzPtr, points, triPtr, indices, rgba) => {
        if (this.scene && this.scene.isShip) this.sceneMeshInto(xyzPtr, points, triPtr, indices, rgba);
      },
      osm_ship_scene_text: (x, y, z, sizeFt, align, rgba, textPtr) => {
        if (this.scene && this.scene.isShip) this.sceneTextInto(x, y, z, sizeFt, align, rgba, textPtr);
      },
      osm_ship_scene_end: () => {
        const b = this.scene;
        if (!b || !b.isShip) return;
        this.scene = null;
        this.outShipScene = b.pieces.length > 0 ? { pieces: coalesceScenePieces(b.pieces) } : null;
      },

      // ---- API 1.1: Audio ----
      osm_sound_load: (packIdPtr, filePtr, channelRaw) => {
        if (!this.allow('audio', 'osm_sound_load')) return 0;
        const rawPackId = this.readOptionalCString(packIdPtr, 64);
        const file = this.readCString(filePtr, 256);
        const channel = channelRaw >>> 0;
        if (rawPackId === null || !file || !isSafePackFile(file) || channel > 4) return 0;
        const bytes = this.resolvePackFile(rawPackId, file);
        if (!bytes || bytes.byteLength === 0 || bytes.byteLength > MAX_CLIP_BYTES) return 0;
        const packId = rawPackId || this.manifest.id;
        const used = this.soundPackBytes.get(packId) ?? 0;
        if (used + bytes.byteLength > MAX_PACK_BYTES) return 0;
        const handle = this.nextSoundHandle++;
        this.soundHandles.set(handle, { packId, bytes: bytes.byteLength, channel: channel as ModAudioChannel });
        this.soundPackBytes.set(packId, used + bytes.byteLength);
        this.outAudio.push({ op: 'load', handle, packId, file, channel: channel as ModAudioChannel, bytes: bytes.slice() });
        return handle;
      },
      osm_sound_play: (sound, ship, atPtr, gain, pitch, loop) => {
        if (!this.allow('audio', 'osm_sound_play')) return 0;
        if ((ship >>> 0) !== this.shipHandle) return 0;
        const handle = sound >>> 0;
        if (!this.soundHandles.has(handle)) return 0;
        let at: Vec3 | null = null;
        if ((atPtr >>> 0) !== 0) {
          const xyz = this.readFloats(atPtr, 3);
          if (!xyz || !allFinite(xyz)) return 0;
          at = [xyz[0]!, xyz[1]!, xyz[2]!];
        }
        const voice = this.nextVoiceHandle++;
        this.outAudio.push({
          op: 'play',
          voice,
          handle,
          ship: this.shipHandle,
          at,
          gain: clampFinite(gain, 0, 4),
          pitch: clampFinite(pitch, 0.1, 4),
          loop: (loop >>> 0) !== 0,
        });
        return voice;
      },
      osm_sound_stop: (voice) => {
        if (!this.allow('audio', 'osm_sound_stop')) return;
        const id = voice >>> 0;
        if (id === 0) return;
        this.playingVoices.delete(id);
        this.outAudio.push({ op: 'stop', voice: id });
      },
      osm_sound_set: (voice, gain, pitch) => {
        if (!this.allow('audio', 'osm_sound_set')) return;
        const id = voice >>> 0;
        if (id === 0) return;
        this.outAudio.push({ op: 'set', voice: id, gain: clampFinite(gain, 0, 4), pitch: clampFinite(pitch, 0.1, 4) });
      },
      osm_sound_free: (sound) => {
        if (!this.allow('audio', 'osm_sound_free')) return;
        const handle = sound >>> 0;
        const meta = this.soundHandles.get(handle);
        if (!meta) return;
        this.soundHandles.delete(handle);
        const left = (this.soundPackBytes.get(meta.packId) ?? 0) - meta.bytes;
        if (left > 0) this.soundPackBytes.set(meta.packId, left);
        else this.soundPackBytes.delete(meta.packId);
        this.outAudio.push({ op: 'free', handle });
      },
      osm_audio_mute_stock_alert: (ship, mask) => {
        if (!this.allow('audio', 'osm_audio_mute_stock_alert')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        this.outAudio.push({ op: 'muteAlert', ship: this.shipHandle, mask: (mask >>> 0) & 0x7 });
      },

      // ---- API 1.1: Lights ----
      osm_light_set: (ship, slot, lightPtr) => {
        if (!this.allow('lights', 'osm_light_set')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        const s = slot >>> 0;
        if (s >= MAX_MOD_LIGHTS) {
          this.logOnce('lights', `light slot ${s} exceeds limit ${MAX_MOD_LIGHTS}`);
          return;
        }
        const p = lightPtr >>> 0;
        if (!this.hasBytes(p, LAYOUT.OsmLight.bytes)) return;
        const v = this.view();
        const at: Vec3 = [v.getFloat32(p, true), v.getFloat32(p + 4, true), v.getFloat32(p + 8, true)];
        const dir: Vec3 = [v.getFloat32(p + 12, true), v.getFloat32(p + 16, true), v.getFloat32(p + 20, true)];
        const r = clampFinite(v.getFloat32(p + 24, true), 0, 4);
        const g = clampFinite(v.getFloat32(p + 28, true), 0, 4);
        const b = clampFinite(v.getFloat32(p + 32, true), 0, 4);
        const rangeFt = v.getFloat32(p + 36, true);
        const cosInner = v.getFloat32(p + 40, true);
        const cosOuter = v.getFloat32(p + 44, true);
        const aboardOnly = v.getUint32(p + 48, true) !== 0;
        if (!allFinite([...at, ...dir, rangeFt, cosInner, cosOuter])) return;
        this.outLights.push({ slot: s, at, dir, rgb: [r, g, b], rangeFt: Math.max(rangeFt, 1), cosInner, cosOuter, aboardOnly });
      },
      osm_light_clear: (ship, slot) => {
        if (!this.allow('lights', 'osm_light_clear')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        const s = slot >>> 0;
        if (s >= MAX_MOD_LIGHTS) return;
        this.outClearLights.push(s);
      },
      osm_room_light_scale: (ship, roomNamePtr, r, g, b) => {
        if (!this.allow('lights', 'osm_room_light_scale')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        const roomName = this.readOptionalCString(roomNamePtr, 128);
        if (roomName === null) return;
        this.outRoomLightScales.push({
          roomName,
          rgb: [clampFinite(r, 0, 2), clampFinite(g, 0, 2), clampFinite(b, 0, 2)],
        });
      },

      // ---- API 1.1: Animated & custom 3D parts ----
      osm_parts_tagged: (ship, prefixPtr, outPtr, stride, most) => {
        if (!this.allow('parts', 'osm_parts_tagged')) return 0;
        if ((ship >>> 0) !== this.shipHandle) return 0;
        const prefix = this.readOptionalCString(prefixPtr, 128);
        if (prefix === null) return 0;
        const matching = prefix.length === 0 ? this.taggedParts : this.taggedParts.filter((tp) => tp.group.includes(prefix));
        const st = stride >>> 0;
        const m = most >>> 0;
        if (m > 0 && st > 0 && matching.length > 0) {
          const n = Math.min(matching.length, m);
          const p = outPtr >>> 0;
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            const layout = LAYOUT.OsmTaggedPart;
            for (let i = 0; i < n; i++) {
              const tp = matching[i]!;
              const base = p + i * st;
              if (layout.part[0] + 4 <= st) v.setUint32(base + layout.part[0], tp.part >>> 0, true);
              if (layout.part_type[0] + 4 <= st) v.setUint32(base + layout.part_type[0], tp.partType >>> 0, true);
              if (layout.is_room[0] + 4 <= st) v.setUint32(base + layout.is_room[0], tp.isRoom ? 1 : 0, true);
              putVec3(v, base, st, layout.min[0], tp.min);
              putVec3(v, base, st, layout.max[0], tp.max);
              const groupRoom = st > layout.group[0] ? Math.min(layout.group[2], st - layout.group[0]) : 0;
              if (groupRoom > 0) putText(v, base + layout.group[0], groupRoom, tp.group);
            }
          }
        }
        return matching.length;
      },
      osm_part_hide: (ship, partId, hidden) => {
        if (!this.allow('parts', 'osm_part_hide')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        this.outMeshes.push({ op: 'hide', partId: partId & 0xffff, hidden: (hidden >>> 0) !== 0 });
      },
      osm_part_mesh_of: (ship, partId) => {
        if (!this.allow('parts', 'osm_part_mesh_of')) return 0;
        if ((ship >>> 0) !== this.shipHandle) return 0;
        const pid = partId & 0xffff;
        const handle = (PART_MESH_HANDLE_BASE | pid) >>> 0;
        this.partMeshHandles.add(handle);
        return handle;
      },
      osm_mesh_create: (descPtr) => {
        if (!this.allow('parts', 'osm_mesh_create')) return 0;
        const p = descPtr >>> 0;
        if (!this.hasBytes(p, OSM_MESH_DESC_BYTES)) return 0;
        const v = this.view();
        const posPtr = v.getUint32(p, true);
        const normPtr = v.getUint32(p + 4, true);
        const uvPtr = v.getUint32(p + 8, true);
        const vertexCount = v.getUint32(p + 12, true);
        const idxPtr = v.getUint32(p + 16, true);
        const indexCount = v.getUint32(p + 20, true);
        const texPtr = v.getUint32(p + 24, true);
        const texW = v.getUint32(p + 28, true);
        const texH = v.getUint32(p + 32, true);
        const emissive = clampFinite(v.getFloat32(p + 36, true), 0, 4);
        const doubleSided = v.getUint32(p + 40, true) !== 0;
        const packIdPtr = v.getUint32(p + 44, true);
        const packKey = this.readOptionalCString(packIdPtr, 64);
        if (packKey === null) return 0;

        if (vertexCount === 0 || indexCount < 3 || indexCount % 3 !== 0) return 0;
        const tris = indexCount / 3;
        const usedTris = this.meshPackTris.get(packKey) ?? 0;
        if (usedTris + tris > MAX_MESH_TRIANGLES) {
          this.logOnce('meshTris', `mesh pack exceeds ${MAX_MESH_TRIANGLES} triangles`);
          return 0;
        }
        const texBytes = texPtr !== 0 && texW > 0 && texH > 0 ? texW * texH * 4 : 0;
        if (texW > MOST_PIXELS || texH > MOST_PIXELS) return 0;
        const totalBytes = vertexCount * 12 + (normPtr !== 0 ? vertexCount * 12 : 0) + (uvPtr !== 0 ? vertexCount * 8 : 0) + indexCount * 4 + texBytes;
        const usedBytes = this.meshPackBytes.get(packKey) ?? 0;
        if (usedBytes + totalBytes > MAX_PACK_BYTES) return 0;

        const positions = this.readFloats(posPtr, vertexCount * 3);
        const indices = this.readU32s(idxPtr, indexCount);
        if (!positions || !indices || !allFinite(positions)) return 0;
        for (let i = 0; i < indices.length; i++) if (indices[i]! >= vertexCount) return 0;
        const normals = normPtr !== 0 ? this.readFloats(normPtr, vertexCount * 3) : null;
        if (normPtr !== 0 && (!normals || !allFinite(normals))) return 0;
        const uvs = uvPtr !== 0 ? this.readFloats(uvPtr, vertexCount * 2) : null;
        if (uvPtr !== 0 && (!uvs || !allFinite(uvs))) return 0;
        const textureRgba = texBytes > 0 ? this.readU8s(texPtr, texBytes) : null;
        if (texBytes > 0 && !textureRgba) return 0;

        const mesh = this.nextMeshHandle++;
        this.meshHandles.set(mesh, { packKey, triangles: tris, bytes: totalBytes });
        this.meshPackTris.set(packKey, usedTris + tris);
        this.meshPackBytes.set(packKey, usedBytes + totalBytes);
        this.outMeshes.push({
          op: 'create',
          mesh,
          positions,
          normals,
          uvs,
          indices,
          textureRgba,
          textureW: texBytes > 0 ? texW : 0,
          textureH: texBytes > 0 ? texH : 0,
          emissive,
          doubleSided,
        });
        return mesh;
      },
      osm_mesh_free: (mesh) => {
        if (!this.allow('parts', 'osm_mesh_free')) return;
        const id = mesh >>> 0;
        const meta = this.meshHandles.get(id);
        if (!meta) return;
        this.meshHandles.delete(id);
        const trisLeft = (this.meshPackTris.get(meta.packKey) ?? 0) - meta.triangles;
        const bytesLeft = (this.meshPackBytes.get(meta.packKey) ?? 0) - meta.bytes;
        if (trisLeft > 0) this.meshPackTris.set(meta.packKey, trisLeft);
        else this.meshPackTris.delete(meta.packKey);
        if (bytesLeft > 0) this.meshPackBytes.set(meta.packKey, bytesLeft);
        else this.meshPackBytes.delete(meta.packKey);
        this.outMeshes.push({ op: 'free', mesh: id });
      },
      osm_draw_mesh: (ship, mesh, mat4Ptr, tintRgba, emissive) => {
        if (!this.allow('parts', 'osm_draw_mesh')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        const id = mesh >>> 0;
        if (!this.meshHandles.has(id) && !this.partMeshHandles.has(id)) return;
        const mat4 = this.readFloats(mat4Ptr, 16);
        if (!mat4 || !allFinite(mat4)) return;
        this.outMeshes.push({ op: 'draw', mesh: id, mat4, tintRgba: tintRgba >>> 0, emissive: clampFinite(emissive, 0, 4) });
      },

      // ---- API 1.1: Read-only asset packs ----
      osm_pack_list: (packTypePtr, outPtr, stride, most) => {
        if (!this.allow('packs', 'osm_pack_list')) return 0;
        const wantedType = this.readOptionalCString(packTypePtr, 32);
        if (wantedType === null) return 0;
        const matching: string[] = [];
        for (const pack of this.assetPacks.values()) {
          if (wantedType.length === 0 || pack.packType === wantedType) matching.push(pack.id);
        }
        matching.sort();
        const st = stride >>> 0;
        const m = most >>> 0;
        if (m > 0 && st > 0 && matching.length > 0) {
          const n = Math.min(matching.length, m);
          const p = outPtr >>> 0;
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putText(v, p + i * st, st, matching[i]!);
          }
        }
        return matching.length;
      },
      osm_pack_file: (packIdPtr, filePtr, outPtr, most) => {
        if (!this.allow('packs', 'osm_pack_file')) return 0;
        const rawPackId = this.readOptionalCString(packIdPtr, 64);
        if (rawPackId === null) return 0;
        const file = this.readCString(filePtr, 256);
        if (!file || !isSafePackFile(file)) return 0;
        const isOwn = rawPackId === '' || rawPackId === this.manifest.id;
        const bytes =
          isOwn && Object.hasOwn(this.ownFiles, file)
            ? this.ownFiles[file]
            : rawPackId !== ''
              ? this.assetPacks.get(rawPackId)?.files[file]
              : undefined;
        if (!bytes) return 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (m > 0 && p !== 0) {
          const n = Math.min(bytes.byteLength, m);
          if (this.hasBytes(p, n)) {
            const dst = new Uint8Array(this.exports.memory.buffer, p, n);
            dst.set(bytes.subarray(0, n));
          }
        }
        return bytes.byteLength;
      },

      // ---- API 1.1: Safe PNG decode (available to every mod; hard cap 1024x1024 / 4 MB RGBA) ----
      osm_image_decode: (dataPtr, len, outWPtr, outHPtr, outRgbaPtr, maxBytes) => {
        const dp = dataPtr >>> 0;
        const dataLen = len >>> 0;
        const wp = outWPtr >>> 0;
        const hp = outHPtr >>> 0;
        const rp = outRgbaPtr >>> 0;
        const maxOut = maxBytes >>> 0;
        if (dp === 0 || dataLen === 0 || !this.hasBytes(dp, dataLen)) return 0;
        if (wp !== 0 && !this.hasBytes(wp, 4)) return 0;
        if (hp !== 0 && !this.hasBytes(hp, 4)) return 0;
        const src = new Uint8Array(this.exports.memory.buffer, dp, dataLen);
        const decoded = decodePngToRgba(src, rp === 0);
        if (!decoded) return 0;
        const needBytes = decoded.width * decoded.height * 4;
        if (needBytes > MAX_PNG_RGBA_BYTES) return 0;
        if (rp !== 0) {
          if (needBytes > maxOut || !this.hasBytes(rp, needBytes)) return 0;
          new Uint8Array(this.exports.memory.buffer, rp, needBytes).set(decoded.rgba);
        }
        const v = this.view();
        if (wp !== 0) v.setUint32(wp, decoded.width, true);
        if (hp !== 0) v.setUint32(hp, decoded.height, true);
        return 1;
      },

      // ---- API 1.2 ----
      osm_rooms: (ship, outPtr, stride, most) => {
        if (!this.allow('ship', 'osm_rooms')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null || !this.ship.aboard) return 0;
        const shipRooms = (this.ship as { rooms?: readonly ModRoomInput[] }).rooms;
        const list = shipRooms ?? this.previewData.rooms ?? [];
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putRoom(v, p + i * st, st, list[i]!);
          }
        }
        return list.length;
      },
      osm_repair_needs: (ship, outPtr, stride, most) => {
        if (!this.allow('ship', 'osm_repair_needs')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null || !this.ship.aboard) return 0;
        const shipNeeds = (this.ship as { repairNeeds?: readonly ModNeedInput[] }).repairNeeds;
        const list = shipNeeds ?? this.previewData.repairNeeds ?? [];
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putNeed(v, p + i * st, st, list[i]!);
          }
        }
        return list.length;
      },
      osm_shots: (ship, outPtr, stride, most) => {
        if (!this.allow('combat', 'osm_shots')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null || !this.ship.aboard) return 0;
        const shipShots = (this.ship as { shots?: readonly ModShotWithAttacker[] }).shots;
        const list = shipShots ?? this.previewData.shots ?? [];
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) {
              putShot(v, p + i * st, st, maskShotAttacker(list[i]!, this.ship.contacts));
            }
          }
        }
        return list.length;
      },
      osm_weapons: (ship, outPtr, stride, most) => {
        if (!this.allow('combat', 'osm_weapons')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null) return 0;
        // Aboard + seated gated (OSM_THIS_PLAYER = 3).
        if (!this.ship.aboard || !this.ship.stations.some((st) => st.who === 3)) return 0;
        const shipWeapons = (this.ship as { weapons?: readonly ModWeaponInput[] }).weapons;
        const list = shipWeapons ?? this.previewData.weapons ?? [];
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putWeapon(v, p + i * st, st, list[i]!);
          }
        }
        return list.length;
      },
      osm_where: (outPtr) => {
        if (!this.hasBytes(outPtr, 4)) return 0;
        const p = outPtr >>> 0;
        const v = this.view();
        const size = v.getUint32(p, true);
        if (size < 4 || !this.hasBytes(p, size)) return 0;
        const where: ModWhereInput | undefined =
          this.previewData.where ??
          (this.ship !== null
            ? {
                at: 1, // OSM_AT_SPACE
                aboard: this.ship.aboard ? this.shipHandle : 0,
                breathable: this.ship.aboard ? 1 : 0,
                night: 0,
              }
            : undefined);
        if (!where) return 0;
        const room = Math.min(size, LAYOUT.OsmWhere.bytes);
        new Uint8Array(v.buffer, v.byteOffset + p, room).fill(0);
        putWhere(v, p, room, where);
        v.setUint32(p, size, true);
        return 1;
      },
      osm_map_version: () => {
        if (!this.allow('starmap', 'osm_map_version')) return 0;
        return (this.previewData.mapVersion ?? 1) >>> 0;
      },
      osm_map_stars: (outPtr, stride, most) => {
        if (!this.allow('starmap', 'osm_map_stars')) return 0;
        const list = this.previewData.mapStars ?? DEFAULT_STUB_STARS;
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putMapStar(v, p + i * st, st, scrubStar(list[i]!, this.hideUnnamedSystems));
          }
        }
        return list.length;
      },
      osm_map_lanes: (outPtr, stride, most) => {
        if (!this.allow('starmap', 'osm_map_lanes')) return 0;
        const list = this.previewData.mapLanes ?? (this.previewData.mapStars !== undefined ? [] : DEFAULT_STUB_LANES);
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putMapLane(v, p + i * st, st, list[i]!);
          }
        }
        return list.length;
      },
      osm_map_route: (ship, starIdsPtr, most) => {
        if (!this.allow('starmap', 'osm_map_route')) return 0;
        if ((ship >>> 0) !== this.shipHandle) return 0;
        const list = this.previewData.mapRoute ?? [];
        const m = most >>> 0;
        const p = starIdsPtr >>> 0;
        if (p !== 0 && m > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * 4)) {
            const v = this.view();
            for (let i = 0; i < n; i++) v.setUint32(p + i * 4, list[i]! >>> 0, true);
          }
        }
        return list.length;
      },
      osm_map_here: (ship, atPtr, selectedStarPtr) => {
        if (!this.allow('starmap', 'osm_map_here')) return 0;
        if ((ship >>> 0) !== this.shipHandle) return 0;
        if (this.ship === null && this.previewData.mapHere === undefined) return 0;
        const here = this.previewData.mapHere ?? { at: [0, 0, 0] as Vec3, selectedStar: 0 };
        let at: Vec3 = here.at;
        if (this.hideUnnamedSystems && here.selectedStar !== 0) {
          const stars = this.previewData.mapStars ?? DEFAULT_STUB_STARS;
          const star = stars.find((s) => s.id === here.selectedStar);
          if (star && isUnnamedSystem(star)) at = [0, 0, 0];
        }
        const ap = atPtr >>> 0;
        const sp = selectedStarPtr >>> 0;
        if (ap !== 0 && !this.hasBytes(ap, 12)) return 0;
        if (sp !== 0 && !this.hasBytes(sp, 4)) return 0;
        const v = this.view();
        if (ap !== 0) {
          v.setFloat32(ap, at[0], true);
          v.setFloat32(ap + 4, at[1], true);
          v.setFloat32(ap + 8, at[2], true);
        }
        if (sp !== 0) v.setUint32(sp, here.selectedStar >>> 0, true);
        return 1;
      },
      osm_map_galaxy: (wPtr, hPtr, radiusPtr, corePtr, rgbaPtr, maxBytes) => {
        if (!this.allow('starmap', 'osm_map_galaxy')) return 0;
        const wp = wPtr >>> 0;
        const hp = hPtr >>> 0;
        const rp = radiusPtr >>> 0;
        const cp = corePtr >>> 0;
        const bp = rgbaPtr >>> 0;
        if (wp !== 0 && !this.hasBytes(wp, 4)) return 0;
        if (hp !== 0 && !this.hasBytes(hp, 4)) return 0;
        if (rp !== 0 && !this.hasBytes(rp, 4)) return 0;
        if (cp !== 0 && !this.hasBytes(cp, 4)) return 0;
        const w = 1;
        const h = 1;
        if (bp !== 0) {
          if ((maxBytes >>> 0) < 4 || !this.hasBytes(bp, 4)) return 0;
          const dst = new Uint8Array(this.exports.memory.buffer, bp, 4);
          dst[0] = 0;
          dst[1] = 0;
          dst[2] = 0;
          dst[3] = 255;
        }
        const v = this.view();
        if (wp !== 0) v.setUint32(wp, w, true);
        if (hp !== 0) v.setUint32(hp, h, true);
        if (rp !== 0) v.setFloat32(rp, 50_000, true);
        if (cp !== 0) v.setFloat32(cp, 10_000, true);
        return 1;
      },
      osm_files: (optionPtr, namesPtr, stride, most) => {
        if (!this.allow('files', 'osm_files')) return 0;
        const optionId = this.readCString(optionPtr, 128);
        if (!optionId) return 0;
        const opt = this.manifest.options.find((o) => o.id === optionId);
        if (!opt || opt.type !== 'folder') return 0;
        if (!Object.hasOwn(this.stagedFolders, optionId)) return 0;
        const staged = this.stagedFolders[optionId]!;
        const safeNames = staged.names.filter((n) => isSafePackFile(n));
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = namesPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && safeNames.length > 0) {
          const n = Math.min(safeNames.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putText(v, p + i * st, st, safeNames[i]!);
          }
        }
        return safeNames.length;
      },
      osm_file_read: (optionPtr, namePtr, offset, outPtr, most) => {
        if (!this.allow('files', 'osm_file_read')) return 0;
        const optionId = this.readCString(optionPtr, 128);
        const name = this.readCString(namePtr, 512);
        if (!optionId || !name || !isSafePackFile(name)) return 0;
        const opt = this.manifest.options.find((o) => o.id === optionId);
        if (!opt || opt.type !== 'folder') return 0;
        if (!Object.hasOwn(this.stagedFolders, optionId)) return 0;
        const staged = this.stagedFolders[optionId]!;
        if (!Object.hasOwn(staged.files, name)) return 0;
        const bytes = staged.files[name]!;
        const off = offset >>> 0;
        if (off >= bytes.byteLength) return 0;
        const available = bytes.byteLength - off;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p === 0 || m === 0) return available;
        const n = Math.min(available, m, MAX_FILE_READ_BYTES);
        if (!this.hasBytes(p, n)) return 0;
        new Uint8Array(this.exports.memory.buffer, p, n).set(bytes.subarray(off, off + n));
        return n;
      },
      osm_music_play: (optionPtr, namePtr, gain, fadeS, loop) => {
        if (!this.allow('music', 'osm_music_play')) return 0;
        const optionId = this.readCString(optionPtr, 128);
        const name = this.readCString(namePtr, 512);
        if (!optionId || !name || !isSafePackFile(name)) return 0;
        const opt = this.manifest.options.find((o) => o.id === optionId);
        if (!opt || opt.type !== 'folder') return 0;
        if (!Object.hasOwn(this.stagedFolders, optionId) && this.options[optionId] !== '1') return 0;
        this.outMusic.push({
          op: 'play',
          option: optionId,
          name,
          gain: clampFinite(gain, 0, 4),
          fadeS: clampFinite(fadeS, 0, 60),
          loop: (loop >>> 0) !== 0,
        });
        return 1;
      },
      osm_music_stop: (fadeS) => {
        if (!this.allow('music', 'osm_music_stop')) return;
        this.outMusic.push({ op: 'stop', fadeS: clampFinite(fadeS, 0, 60) });
      },
      osm_panel_view: (display, px) => {
        if (!this.allow('view', 'osm_panel_view')) return 0;
        const id = display >>> 0;
        if (!this.displays.has(id)) return 0;
        const size = Math.max(128, Math.min(1024, px >>> 0));
        return this.previewData.panelViewTargetId ? this.previewData.panelViewTargetId(id, size) | 0 : 0;
      },
      osm_ship_aboard: (ship) => {
        return (ship >>> 0) === this.shipHandle && this.ship !== null && this.ship.aboard ? 1 : 0;
      },
      osm_sound_playing: (voice) => {
        if (!this.allow('audio', 'osm_sound_playing')) return 0;
        const id = voice >>> 0;
        if (id === 0) return 0;
        return this.playingVoices.has(id) ? 1 : 0;
      },

      // ---- API 1.3: Actors, clips, navigation, UI, storage, spatial audio (33 imports) ----
      osm_archetype_from_species: (descPtr) => {
        if (!this.allow('actors', 'osm_archetype_from_species')) return 0;
        const p = descPtr >>> 0;
        if (p === 0 || !this.hasBytes(p, LAYOUT.OsmArchetypeDesc.bytes)) return 0;
        const v = this.view();
        const L = LAYOUT.OsmArchetypeDesc;
        const rawOutfit = v.getUint32(p + L.outfit_kind[0], true);
        if (rawOutfit > 4) return 0;
        const scaleRaw = v.getFloat32(p + L.body_scale_hint[0], true);
        const desc: ModArchetypeDesc = {
          speciesKey: textAt(v, p + L.species_key[0], L.species_key[2]),
          dnaHash: v.getUint32(p + L.dna_hash[0], true),
          chroma: v.getUint32(p + L.chroma[0], true),
          outfitKind: rawOutfit as 0 | 1 | 2 | 3 | 4,
          accentRgbaPrimary: v.getUint32(p + L.accent_rgba_primary[0], true),
          accentRgbaSecondary: v.getUint32(p + L.accent_rgba_secondary[0], true),
          bodyScaleHint: Number.isFinite(scaleRaw) && scaleRaw > 0 ? scaleRaw : 1,
          customPackId: textAt(v, p + L.custom_pack_id[0], L.custom_pack_id[2]),
          customRigFile: textAt(v, p + L.custom_rig_file[0], L.custom_rig_file[2]),
          outfitPackId: textAt(v, p + L.outfit_pack_id[0], L.outfit_pack_id[2]),
          outfitTexFile: textAt(v, p + L.outfit_tex_file[0], L.outfit_tex_file[2]),
        };

        if (desc.customRigFile.length > 0) {
          if (!isSafePackFile(desc.customRigFile)) return 0;
          const osmmBytes = this.resolvePackFile(desc.customPackId, desc.customRigFile);
          if (!osmmBytes || osmmBytes.byteLength === 0 || osmmBytes.byteLength > MAX_ASSET_FILE_BYTES) return 0;
          let rawTex: Uint8Array | undefined;
          if (desc.outfitTexFile.length > 0) {
            if (isSafePackFile(desc.outfitTexFile)) {
              const texPack = desc.outfitPackId.length > 0 ? desc.outfitPackId : desc.customPackId;
              rawTex = this.resolvePackFile(texPack, desc.outfitTexFile);
            }
          } else {
            const pngName = desc.customRigFile.replace(/\.osmm$/i, '.png');
            rawTex = pngName !== desc.customRigFile ? this.resolvePackFile(desc.customPackId, pngName) : undefined;
          }
          const textureBytes = rawTex && rawTex.byteLength > 0 && rawTex.byteLength <= MAX_ASSET_FILE_BYTES ? rawTex.slice() : null;
          const handle = this.nextArchetypeHandle++;
          this.archetypes.add(handle);
          this.outArchetypes.push({ op: 'createRig', handle, desc, osmmBytes: osmmBytes.slice(), textureBytes });
          return handle;
        }

        const handle = this.nextArchetypeHandle++;
        this.archetypes.add(handle);
        const defaultAlbedo =
          desc.outfitKind === 0
            ? 'outfit_civilian.png'
            : desc.outfitKind === 1
              ? 'outfit_uniform.png'
              : desc.outfitKind === 4
                ? 'outfit_workwear.png'
                : '';
        const defaultMask =
          desc.outfitKind === 0
            ? 'outfit_civilian_mask.png'
            : desc.outfitKind === 1
              ? 'outfit_uniform_mask.png'
              : desc.outfitKind === 4
                ? 'outfit_workwear_mask.png'
                : '';
        const texFile = desc.outfitTexFile || defaultAlbedo;
        let outfitTexFile: string | null = null;
        let outfitTexBytes: Uint8Array | null = null;
        let outfitMaskFile: string | null = null;
        let outfitMaskBytes: Uint8Array | null = null;
        if (texFile.length > 0 && isSafePackFile(texFile)) {
          const rawTex = this.resolvePackFile(desc.outfitPackId, texFile);
          if (rawTex && rawTex.byteLength > 0 && rawTex.byteLength <= MAX_ASSET_FILE_BYTES) {
            outfitTexFile = texFile;
            outfitTexBytes = rawTex.slice();
          }
        }
        const derivedMask =
          desc.outfitTexFile && /\.png$/i.test(desc.outfitTexFile)
            ? desc.outfitTexFile.replace(/\.png$/i, '_mask.png')
            : '';
        for (const candidate of [derivedMask, defaultMask]) {
          if (!candidate || !isSafePackFile(candidate)) continue;
          const rawMask = this.resolvePackFile(desc.outfitPackId, candidate);
          if (rawMask && rawMask.byteLength > 0 && rawMask.byteLength <= MAX_ASSET_FILE_BYTES) {
            outfitMaskFile = candidate;
            outfitMaskBytes = rawMask.slice();
            break;
          }
        }
        this.outArchetypes.push({
          op: 'createSpecies',
          handle,
          desc,
          ...(outfitTexFile ? { outfitTexFile, outfitTexBytes } : {}),
          ...(outfitMaskFile ? { outfitMaskFile, outfitMaskBytes } : {}),
        });
        return handle;
      },
      osm_archetype_ready: (arch) => {
        if (!this.allow('actors', 'osm_archetype_ready')) return 0;
        const id = arch >>> 0;
        return this.archetypes.has(id) && this.readyArchetypes.has(id) ? 1 : 0;
      },
      osm_archetype_free: (arch) => {
        if (!this.allow('actors', 'osm_archetype_free')) return;
        const id = arch >>> 0;
        if (!this.archetypes.delete(id)) return;
        this.readyArchetypes.delete(id);
        this.outArchetypes.push({ op: 'free', handle: id });
      },
      osm_clip_load: (packIdPtr, filePtr) => {
        if (!this.allow('actors', 'osm_clip_load')) return 0;
        const rawPackId = this.readOptionalCString(packIdPtr, 64);
        const file = this.readCString(filePtr, 256);
        if (rawPackId === null || !file || !isSafePackFile(file)) return 0;
        const bytes = this.resolvePackFile(rawPackId, file);
        if (!bytes || bytes.byteLength === 0 || bytes.byteLength > MAX_CLIP_BYTES || !isValidOsma(bytes)) return 0;
        const handle = this.nextClipHandle++;
        this.clips.add(handle);
        this.outClips.push({ handle, bytes: bytes.slice(), file });
        return handle;
      },
      osm_actors_submit: (frameKind, frameHandle, listPtr, stride, count) => {
        if (!this.allow('actors', 'osm_actors_submit')) return 0;
        const fk = frameKind >>> 0;
        const fh = frameHandle >>> 0;
        if (fk !== OSM_FRAME_SHIP || fh !== this.shipHandle) return 0;
        const n = Math.min(count >>> 0, MAX_ACTOR_BATCH);
        const st = stride >>> 0;
        const p = listPtr >>> 0;
        const instances: ModActorInstance[] = [];
        if (n > 0 && st >= LAYOUT.OsmActorInstance.bytes && this.hasBytes(p, n * st)) {
          const v = this.view();
          for (let i = 0; i < n; i++) {
            const b = p + i * st;
            const xform = new Float32Array(12);
            for (let k = 0; k < 12; k++) xform[k] = v.getFloat32(b + 8 + k * 4, true);
            if (!allFinite(xform)) continue;
            instances.push({
              actorId: v.getUint32(b, true),
              archetype: v.getUint32(b + 4, true),
              xform,
              clipA: v.getUint32(b + 56, true),
              clipB: v.getUint32(b + 60, true),
              phaseA: v.getFloat32(b + 64, true),
              phaseB: v.getFloat32(b + 68, true),
              blend: clampFinite(v.getFloat32(b + 72, true), 0, 1),
              headYaw: clampFinite(v.getFloat32(b + 76, true), -Math.PI, Math.PI),
              headPitch: clampFinite(v.getFloat32(b + 80, true), -Math.PI, Math.PI),
              tintRgba: v.getUint32(b + 84, true),
              light: [
                v.getFloat32(b + 88, true),
                v.getFloat32(b + 92, true),
                v.getFloat32(b + 96, true),
                v.getFloat32(b + 100, true),
              ],
              propMesh: v.getUint32(b + 104, true),
              flags: v.getUint32(b + 108, true),
            });
          }
        }
        const idx = this.outActors.findIndex((b) => b.frameKind === fk && b.frameHandle === fh);
        const batch: ModActorBatchCmd = { frameKind: fk, frameHandle: fh, instances };
        if (idx >= 0) this.outActors[idx] = batch;
        else this.outActors.push(batch);
        return instances.length;
      },
      osm_ship_walk_rooms: (ship, outPtr, stride, most) => {
        if (!this.allow('world', 'osm_ship_walk_rooms')) return 0;
        if ((ship >>> 0) !== this.shipHandle || !this.walkSnapshot) return 0;
        const list = this.walkSnapshot.rooms;
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            const L = LAYOUT.OsmWalkRoom;
            for (let i = 0; i < n; i++) {
              const r = list[i]!;
              const b = p + i * st;
              new Uint8Array(v.buffer, v.byteOffset + b, Math.min(st, L.bytes)).fill(0);
              if (L.room_id[0] + 4 <= st) v.setUint32(b + L.room_id[0], r.roomId >>> 0, true);
              if (L.name[0] < st) putText(v, b + L.name[0], Math.min(L.name[2], st - L.name[0]), r.name);
              if (L.room_type[0] + 4 <= st) v.setUint32(b + L.room_type[0], r.roomType >>> 0, true);
              if (L.access[0] + 4 <= st) v.setUint32(b + L.access[0], r.access >>> 0, true);
              if (L.gravity_type[0] + 4 <= st) v.setUint32(b + L.gravity_type[0], r.gravityType >>> 0, true);
              putVec3(v, b, st, L.gravity_up[0], r.gravityUp);
              if (L.air[0] + 4 <= st) v.setFloat32(b + L.air[0], r.air, true);
              if (L.light_state[0] + 4 <= st) v.setUint32(b + L.light_state[0], r.lightState >>> 0, true);
              if (L.sunlit[0] + 4 <= st) v.setUint32(b + L.sunlit[0], r.sunlit >>> 0, true);
              putVec3(v, b, st, L.bbox_min[0], r.bboxMin);
              putVec3(v, b, st, L.bbox_max[0], r.bboxMax);
            }
          }
        }
        return list.length;
      },
      osm_ship_walk_edges: (ship, outPtr, stride, most) => {
        if (!this.allow('world', 'osm_ship_walk_edges')) return 0;
        if ((ship >>> 0) !== this.shipHandle || !this.walkSnapshot) return 0;
        const list = this.walkSnapshot.edges;
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            const L = LAYOUT.OsmWalkEdge;
            for (let i = 0; i < n; i++) {
              const e = list[i]!;
              const b = p + i * st;
              new Uint8Array(v.buffer, v.byteOffset + b, Math.min(st, L.bytes)).fill(0);
              if (L.edge_id[0] + 4 <= st) v.setUint32(b + L.edge_id[0], e.edgeId >>> 0, true);
              if (L.edge_kind[0] + 4 <= st) v.setUint32(b + L.edge_kind[0], e.edgeKind >>> 0, true);
              if (L.from_room[0] + 4 <= st) v.setUint32(b + L.from_room[0], e.fromRoom >>> 0, true);
              if (L.to_room[0] + 4 <= st) v.setUint32(b + L.to_room[0], e.toRoom >>> 0, true);
              if (L.part_id[0] + 4 <= st) v.setUint32(b + L.part_id[0], e.partId >>> 0, true);
              putVec3(v, b, st, L.p0[0], e.p0);
              putVec3(v, b, st, L.p1[0], e.p1);
              if (L.access[0] + 4 <= st) v.setUint32(b + L.access[0], e.access >>> 0, true);
              if (L.open[0] + 4 <= st) v.setUint32(b + L.open[0], e.open >>> 0, true);
              if (L.locked[0] + 4 <= st) v.setUint32(b + L.locked[0], e.locked >>> 0, true);
              if (L.lift_id[0] + 4 <= st) v.setUint32(b + L.lift_id[0], e.liftId >>> 0, true);
              if (L.stop_index[0] + 4 <= st) v.setUint32(b + L.stop_index[0], e.stopIndex >>> 0, true);
              if (L.stop_name[0] < st) putText(v, b + L.stop_name[0], Math.min(L.stop_name[2], st - L.stop_name[0]), e.stopName);
              putVec3(v, b, st, L.gravity_up[0], e.gravityUp);
            }
          }
        }
        return list.length;
      },
      osm_ship_walk_spots: (ship, outPtr, stride, most) => {
        if (!this.allow('world', 'osm_ship_walk_spots')) return 0;
        if ((ship >>> 0) !== this.shipHandle || !this.walkSnapshot) return 0;
        const list = this.walkSnapshot.spots;
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            const L = LAYOUT.OsmWalkSpot;
            for (let i = 0; i < n; i++) {
              const s = list[i]!;
              const b = p + i * st;
              new Uint8Array(v.buffer, v.byteOffset + b, Math.min(st, L.bytes)).fill(0);
              if (L.spot_id[0] + 4 <= st) v.setUint32(b + L.spot_id[0], s.spotId >>> 0, true);
              if (L.spot_kind[0] + 4 <= st) v.setUint32(b + L.spot_kind[0], s.spotKind >>> 0, true);
              if (L.room_id[0] + 4 <= st) v.setUint32(b + L.room_id[0], s.roomId >>> 0, true);
              if (L.part_id[0] + 4 <= st) v.setUint32(b + L.part_id[0], s.partId >>> 0, true);
              putVec3(v, b, st, L.pos[0], s.pos);
              putVec3(v, b, st, L.facing[0], s.facing);
              if (L.posture[0] + 4 <= st) v.setUint32(b + L.posture[0], s.posture >>> 0, true);
              if (L.occupied[0] + 4 <= st) v.setUint32(b + L.occupied[0], s.occupied >>> 0, true);
              putVec3(v, b, st, L.gravity_up[0], s.gravityUp);
              if (L.berth_type[0] + 4 <= st) v.setUint32(b + L.berth_type[0], s.berthType >>> 0, true);
              if (L.flags[0] + 4 <= st) v.setUint32(b + L.flags[0], s.flags >>> 0, true);
            }
          }
        }
        return list.length;
      },
      osm_ship_floor_sample: (ship, atPtr, upPtr, outPtr) => {
        if (!this.allow('world', 'osm_ship_floor_sample')) return 0;
        if ((ship >>> 0) !== this.shipHandle || !this.walkSnapshot) return 0;
        const ap = atPtr >>> 0;
        const op = outPtr >>> 0;
        if (ap === 0 || op === 0 || !this.hasBytes(ap, 12) || !this.hasBytes(op, 4)) return 0;
        const v = this.view();
        const size = v.getUint32(op, true);
        if (size < 4 || !this.hasBytes(op, size)) return 0;
        const room = Math.min(size, LAYOUT.OsmFloorSample.bytes);
        new Uint8Array(v.buffer, v.byteOffset + op, room).fill(0);
        v.setUint32(op, size, true);

        const ax = v.getFloat32(ap, true);
        const ay = v.getFloat32(ap + 4, true);
        const az = v.getFloat32(ap + 8, true);
        let ux = 0;
        let uy = 0;
        let uz = 1;
        const up = upPtr >>> 0;
        if (up !== 0 && this.hasBytes(up, 12)) {
          const rx = v.getFloat32(up, true);
          const ry = v.getFloat32(up + 4, true);
          const rz = v.getFloat32(up + 8, true);
          const ul = Math.hypot(rx, ry, rz);
          if (Number.isFinite(ul) && ul > 1e-4) {
            ux = rx / ul;
            uy = ry / ul;
            uz = rz / ul;
          }
        }
        if (!allFinite([ax, ay, az, ux, uy, uz])) return 0;

        const queryH = ax * ux + ay * uy + az * uz;
        let bestH = -Infinity;
        let bestRoomId = 0;
        let bestN: readonly [number, number, number] = [ux, uy, uz];
        let hit = false;

        const roomGrids = this.walkSnapshot.roomGrids;
        if (roomGrids && roomGrids.length > 0) {
          for (const g of roomGrids) {
            const align = g.up[0] * ux + g.up[1] * uy + g.up[2] * uz;
            if (align <= 0.85) continue;
            const gu = ax * g.right[0] + ay * g.right[1] + az * g.right[2];
            const gv = ax * g.forward[0] + ay * g.forward[1] + az * g.forward[2];
            const gx = Math.floor((gu - g.originU) / g.cellSize);
            const gy = Math.floor((gv - g.originV) / g.cellSize);
            if (gx < 0 || gy < 0 || gx >= g.width || gy >= g.height) continue;
            const idx = gy * g.width + gx;
            if ((g.walkable[idx] ?? 0) === 0) continue;
            const h = g.heights[idx]!;
            if (!Number.isFinite(h) || h > queryH + 2.5) continue;
            if (!hit || h > bestH) {
              hit = true;
              bestH = h;
              bestRoomId = g.roomId;
              bestN = g.up;
            }
          }
        } else {
          const floors = this.walkSnapshot.floors ?? [];
          const verts = this.walkSnapshot.floorVerts;
          const barriers = this.walkSnapshot.barriers ?? [];
          const barrierVerts = this.walkSnapshot.barrierVerts;
          if (!verts || floors.length === 0) return 0;

          for (const fl of floors) {
            const denom = fl.normal[0] * ux + fl.normal[1] * uy + fl.normal[2] * uz;
            if (denom <= 0.65) continue;
            const t = (fl.planeD - (fl.normal[0] * ax + fl.normal[1] * ay + fl.normal[2] * az)) / denom;
            // Project downward along -up (allowing +2.5 ft step-up above feet).
            if (t > 2.5) continue;
            const px = ax + ux * t;
            const py = ay + uy * t;
            const pz = az + uz * t;
            if (px < fl.min[0] - 1e-3 || px > fl.max[0] + 1e-3 ||
                py < fl.min[1] - 1e-3 || py > fl.max[1] + 1e-3 ||
                pz < fl.min[2] - 1e-3 || pz > fl.max[2] + 1e-3) {
              continue;
            }
            const base = fl.vertOffset * 3;
            if (fl.vertCount < 3 || base + 9 > verts.length) continue;
            if (
              !pointInTri3D(
                px, py, pz,
                verts[base]!, verts[base + 1]!, verts[base + 2]!,
                verts[base + 3]!, verts[base + 4]!, verts[base + 5]!,
                verts[base + 6]!, verts[base + 7]!, verts[base + 8]!,
              )
            ) {
              continue;
            }
            if (isColumnBlockedByBarrier(px, py, pz, ux, uy, uz, barriers, barrierVerts)) {
              continue;
            }
            const h = queryH + t;
            if (!hit || h > bestH) {
              hit = true;
              bestH = h;
              bestRoomId = fl.roomId;
              bestN = fl.normal;
            }
          }
        }

        if (!hit) return 0;
        const L = LAYOUT.OsmFloorSample;
        const matchedRoom = this.walkSnapshot.rooms.find((r) => r.roomId === bestRoomId);
        if (L.floor_z[0] + 4 <= room) v.setFloat32(op + L.floor_z[0], bestH, true);
        putVec3(v, op, room, L.normal[0], bestN);
        if (L.ceiling_z[0] + 4 <= room) {
          v.setFloat32(op + L.ceiling_z[0], matchedRoom ? matchedRoom.bboxMax[2] : bestH + 8, true);
        }
        if (L.room_id[0] + 4 <= room) v.setUint32(op + L.room_id[0], bestRoomId >>> 0, true);
        if (matchedRoom && L.room_name[0] + L.room_name[2] <= room) {
          putText(v, op + L.room_name[0], L.room_name[2], matchedRoom.name);
        }
        if (L.in_gravity_well[0] + 4 <= room) {
          v.setUint32(op + L.in_gravity_well[0], matchedRoom && matchedRoom.gravityType > 0 ? 1 : 0, true);
        }
        if (L.has_floor[0] + 4 <= room) v.setUint32(op + L.has_floor[0], 1, true);
        return 1;
      },
      osm_ship_roster: (ship, outPtr, stride, most) => {
        if (!this.allow('world', 'osm_ship_roster')) return 0;
        if ((ship >>> 0) !== this.shipHandle) return 0;
        const list: readonly ModRosterEntry[] = this.previewData.roster ?? [];
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0 && this.hasBytes(p, Math.min(list.length, m) * st)) {
          const v = this.view();
          const L = LAYOUT.OsmRosterEntry;
          const n = Math.min(list.length, m);
          for (let i = 0; i < n; i++) {
            const e = list[i]!;
            const b = p + i * st;
            new Uint8Array(v.buffer, v.byteOffset + b, Math.min(st, L.bytes)).fill(0);
            if (L.berth_id[0] + 4 <= st) v.setUint32(b + L.berth_id[0], e.berthId >>> 0, true);
            if (L.occ_id[0] + 4 <= st) v.setUint32(b + L.occ_id[0], e.occId >>> 0, true);
            if (L.occ_name[0] < st) putText(v, b + L.occ_name[0], Math.min(L.occ_name[2], st - L.occ_name[0]), e.occName);
            if (L.berth_type[0] + 4 <= st) v.setUint32(b + L.berth_type[0], e.berthType >>> 0, true);
            if (L.role[0] + 4 <= st) v.setUint32(b + L.role[0], e.role >>> 0, true);
            if (L.species_key[0] < st) putText(v, b + L.species_key[0], Math.min(L.species_key[2], st - L.species_key[0]), e.speciesKey);
            if (L.flags[0] + 4 <= st) v.setUint32(b + L.flags[0], e.flags >>> 0, true);
          }
        }
        return list.length;
      },
      osm_empire_person_name: (_empireId, seed, _sex, outPtr, most) => {
        if (!this.allow('world', 'osm_empire_person_name')) return 0;
        const p = outPtr >>> 0;
        const m = most >>> 0;
        if (p === 0 || m === 0 || !this.hasBytes(p, m)) return 0;
        const name = classicPersonName(seed >>> 0);
        const enc = new TextEncoder().encode(name);
        const n = Math.min(enc.byteLength, m - 1);
        const dst = new Uint8Array(this.exports.memory.buffer, p, m);
        dst.fill(0);
        dst.set(enc.subarray(0, n), 0);
        return n;
      },
      // City / building / world-frame queries return 0 cleanly in Preview.
      osm_city_info: () => 0,
      osm_city_buildings: () => 0,
      osm_world_roads: () => 0,
      osm_city_fences: () => 0,
      osm_building_walk_rooms: () => 0,
      osm_building_walk_edges: () => 0,
      osm_building_walk_spots: () => 0,
      osm_building_parts_tagged: () => 0,
      osm_world_surface_sample: () => 0,
      osm_world_frame: () => 0,
      osm_server_actors: (outPtr, stride, most) => {
        if (!this.allow('actors', 'osm_server_actors')) return 0;
        const list = this.walkSnapshot?.serverActors ?? [];
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0 && this.hasBytes(p, Math.min(list.length, m) * st)) {
          const v = this.view();
          const L = LAYOUT.OsmServerActor;
          const n = Math.min(list.length, m);
          for (let i = 0; i < n; i++) {
            const a = list[i]!;
            const b = p + i * st;
            new Uint8Array(v.buffer, v.byteOffset + b, Math.min(st, L.bytes)).fill(0);
            if (L.atom_id[0] + 4 <= st) v.setUint32(b + L.atom_id[0], a.atomId >>> 0, true);
            if (L.parent_kind[0] + 4 <= st) v.setUint32(b + L.parent_kind[0], a.parentKind >>> 0, true);
            if (L.parent_handle[0] + 4 <= st) v.setUint32(b + L.parent_handle[0], a.parentHandle >>> 0, true);
            putVec3(v, b, st, L.pos[0], a.pos);
            if (L.yaw[0] + 4 <= st) v.setFloat32(b + L.yaw[0], a.yaw, true);
            if (L.speed[0] + 4 <= st) v.setFloat32(b + L.speed[0], a.speed, true);
            if (L.npc_role[0] + 4 <= st) v.setUint32(b + L.npc_role[0], a.npcRole >>> 0, true);
            if (L.station_id[0] + 4 <= st) v.setUint32(b + L.station_id[0], a.stationId >>> 0, true);
            if (L.posture[0] + 4 <= st) v.setUint32(b + L.posture[0], a.posture >>> 0, true);
            if (L.species_key[0] < st) putText(v, b + L.species_key[0], Math.min(L.species_key[2], st - L.species_key[0]), a.speciesKey);
            if (L.chroma[0] + 4 <= st) v.setUint32(b + L.chroma[0], a.chroma >>> 0, true);
            if (L.flags[0] + 4 <= st) v.setUint32(b + L.flags[0], a.flags >>> 0, true);
          }
        }
        return list.length;
      },
      osm_server_actor_cue: (atomId, cuePtr) => {
        if (!this.allow('actors', 'osm_server_actor_cue')) return 0;
        const id = atomId >>> 0;
        const p = cuePtr >>> 0;
        if (id === 0 || p === 0 || !this.hasBytes(p, LAYOUT.OsmActorCue.bytes)) return 0;
        const v = this.view();
        const text = textAt(v, p + LAYOUT.OsmActorCue.bubble_text[0], LAYOUT.OsmActorCue.bubble_text[2]);
        const dur = clampFinite(v.getFloat32(p + LAYOUT.OsmActorCue.bubble_duration_s[0], true), 0, 15);
        if (text.length > 0 && dur > 0) {
          this.outBubbles.push({ actorId: id, text, durationS: dur, style: 0 });
        }
        return 1;
      },
      osm_server_walker_mode: () => 0,
      osm_player_view: (outPtr) => {
        if (!this.allow('ui', 'osm_player_view')) return 0;
        if (!this.playerView) return 0;
        const p = outPtr >>> 0;
        if (p === 0 || !this.hasBytes(p, 4)) return 0;
        const v = this.view();
        const size = v.getUint32(p, true);
        if (size < 4 || !this.hasBytes(p, size)) return 0;
        const room = Math.min(size, LAYOUT.OsmPlayerView.bytes);
        new Uint8Array(v.buffer, v.byteOffset + p, room).fill(0);
        v.setUint32(p, size, true);
        const L = LAYOUT.OsmPlayerView;
        if (L.parent_kind[0] + 4 <= room) v.setUint32(p + L.parent_kind[0], this.playerView.parentKind >>> 0, true);
        if (L.parent_handle[0] + 4 <= room) v.setUint32(p + L.parent_handle[0], this.playerView.parentHandle >>> 0, true);
        putVec3(v, p, room, L.pos[0], this.playerView.pos);
        putVec3(v, p, room, L.eye[0], this.playerView.eye);
        putVec3(v, p, room, L.look[0], this.playerView.look);
        if (L.room_name[0] + L.room_name[2] <= room) putText(v, p + L.room_name[0], L.room_name[2], this.playerView.roomName);
        if (L.flags[0] + 4 <= room) v.setUint32(p + L.flags[0], this.playerView.flags >>> 0, true);
        return 1;
      },
      osm_speech_bubble: (actorId, textPtr, durationS, style) => {
        if (!this.allow('ui', 'osm_speech_bubble')) return 0;
        const text = this.readCString(textPtr, MAX_BUBBLE_BYTES);
        if (text === null) return 0;
        this.outBubbles.push({
          actorId: actorId >>> 0,
          text,
          durationS: clampFinite(durationS, 0, 15),
          style: style >>> 0,
        });
        return 1;
      },
      osm_ui_prompt: (actorId, keyLabelPtr, textPtr) => {
        if (!this.allow('ui', 'osm_ui_prompt')) return;
        const id = actorId >>> 0;
        const rawKey = this.readOptionalCString(keyLabelPtr, 16);
        const text = this.readOptionalCString(textPtr, 96);
        if (rawKey === null || text === null) return;
        const keyLabel = (keyLabelPtr >>> 0) === 0 || rawKey.length === 0 ? 'E' : rawKey;
        if (id === 0 || text.length === 0) this.outPrompt = null;
        else this.outPrompt = { actorId: id, keyLabel, text };
      },
      osm_ui_card_open: (cardPtr) => {
        if (!this.allow('ui', 'osm_ui_card_open')) return 0;
        const p = cardPtr >>> 0;
        if (p === 0 || !this.hasBytes(p, 4)) return 0;
        const v = this.view();
        const size = v.getUint32(p, true);
        if (size < LAYOUT.OsmDialogueCard.bytes || !this.hasBytes(p, LAYOUT.OsmDialogueCard.bytes)) return 0;
        const L = LAYOUT.OsmDialogueCard;
        const choiceCount = Math.min(4, v.getUint32(p + L.choice_count[0], true));
        const choices: string[] = [];
        for (let i = 0; i < choiceCount; i++) {
          choices.push(textAt(v, p + L.choices[0] + i * 64, 64));
        }
        this.outCard = {
          open: true,
          actorId: v.getUint32(p + L.actor_id[0], true),
          speaker: textAt(v, p + L.speaker[0], L.speaker[2]),
          subtitle: textAt(v, p + L.subtitle[0], L.subtitle[2]),
          body: textAt(v, p + L.body[0], L.body[2]),
          choices,
          flags: v.getUint32(p + L.flags[0], true),
        };
        return 1;
      },
      osm_ui_card_close: () => {
        if (!this.allow('ui', 'osm_ui_card_close')) return;
        this.outCard = { open: false };
      },
      osm_store_get: (keyPtr, outPtr, most) => {
        if (!this.allow('storage', 'osm_store_get')) return 0;
        const key = this.readCString(keyPtr, 128);
        if (key === null || !isValidStoreKey(key)) return 0;
        const val = this.store.get(key);
        if (!val) return 0;
        const p = outPtr >>> 0;
        const m = most >>> 0;
        if (p !== 0 && m > 0) {
          const n = Math.min(val.byteLength, m);
          if (!this.hasBytes(p, n)) return 0;
          new Uint8Array(this.exports.memory.buffer, p, n).set(val.subarray(0, n));
        }
        return val.byteLength;
      },
      osm_store_set: (keyPtr, dataPtr, len) => {
        if (!this.allow('storage', 'osm_store_set')) return 0;
        const key = this.readCString(keyPtr, 128);
        const size = len >>> 0;
        if (key === null || !isValidStoreKey(key)) return 0;
        if (size > MAX_STORE_KEY_BYTES) return 0;
        const existing = this.store.get(key);
        const nextCount = existing ? this.store.size : this.store.size + 1;
        if (nextCount > MAX_STORE_KEYS) return 0;
        const nextTotal = this.storeBytes - (existing ? existing.byteLength : 0) + size;
        if (nextTotal > MAX_STORE_TOTAL_BYTES) return 0;
        const data = size === 0 ? new Uint8Array(0) : this.readU8s(dataPtr, size);
        if (!data) return 0;
        this.store.set(key, data);
        this.storeBytes = nextTotal;
        this.outStorageDeltas.push({ op: 'set', key, data: data.slice() });
        return 1;
      },
      osm_store_del: (keyPtr) => {
        if (!this.allow('storage', 'osm_store_del')) return 0;
        const key = this.readCString(keyPtr, 128);
        if (key === null || !isValidStoreKey(key)) return 0;
        const existing = this.store.get(key);
        if (!existing) return 0;
        this.store.delete(key);
        this.storeBytes = Math.max(0, this.storeBytes - existing.byteLength);
        this.outStorageDeltas.push({ op: 'del', key });
        return 1;
      },
      osm_store_list: (prefixPtr, outPtr, stride, most) => {
        if (!this.allow('storage', 'osm_store_list')) return 0;
        const prefix = this.readOptionalCString(prefixPtr, 128);
        if (prefix === null || !isValidStorePrefix(prefix)) return 0;
        const keys: string[] = [];
        for (const k of this.store.keys()) {
          if (k.startsWith(prefix)) keys.push(k);
        }
        keys.sort();
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && keys.length > 0) {
          const n = Math.min(keys.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putText(v, p + i * st, st, keys[i]!);
          }
        }
        return keys.length;
      },
      osm_sound_play_in: (sound, frameKind, frameHandle, atPtr, gain, pitch, flags) => {
        if (!this.allow('audio', 'osm_sound_play_in')) return 0;
        if ((frameKind >>> 0) !== OSM_FRAME_SHIP || (frameHandle >>> 0) !== this.shipHandle) return 0;
        const handle = sound >>> 0;
        if (!this.soundHandles.has(handle)) return 0;
        let at: Vec3 | null = null;
        if ((atPtr >>> 0) !== 0) {
          const xyz = this.readFloats(atPtr, 3);
          if (!xyz || !allFinite(xyz)) return 0;
          at = [xyz[0]!, xyz[1]!, xyz[2]!];
        }
        const voice = this.nextVoiceHandle++;
        this.outAudio.push({
          op: 'play',
          voice,
          handle,
          ship: this.shipHandle,
          at,
          gain: clampFinite(gain, 0, 4),
          pitch: clampFinite(pitch, 0.1, 4),
          loop: ((flags >>> 0) & 1) !== 0,
        });
        return voice;
      },
    };
  }
}

function addSceneBuffers(scene: Scene, add: (v: ArrayBufferView) => void): void {
  for (const piece of scene.pieces) {
    if (piece.kind === 'lines' || piece.kind === 'points') add(piece.xyz);
    else if (piece.kind === 'mesh') {
      add(piece.xyz);
      add(piece.triangles);
      if (piece.vertexColors) add(piece.vertexColors);
    }
  }
}

/** The arrays in the pictures, which can go over to another thread whole. */
export function arraysOf(p: ModPictures): readonly ArrayBuffer[] {
  const seen = new Set<ArrayBuffer>();
  const add = (view: ArrayBufferView): void => {
    if (view.buffer instanceof ArrayBuffer) seen.add(view.buffer);
  };
  for (const panel of p.panels) {
    for (const step of panel.steps.steps) {
      if (step.kind === 'shape') add(step.xy);
      else if (step.kind === 'pixels') add(step.px);
    }
  }
  for (const scene of p.scenes) {
    addSceneBuffers(scene.scene, add);
  }
  if (p.effects) {
    if (p.effects.audio) {
      for (const cmd of p.effects.audio) {
        if (cmd.op === 'load') add(cmd.bytes);
      }
    }
    if (p.effects.shipScene) {
      addSceneBuffers(p.effects.shipScene, add);
    }
    if (p.effects.meshes) {
      for (const cmd of p.effects.meshes) {
        if (cmd.op === 'create') {
          add(cmd.positions);
          if (cmd.normals) add(cmd.normals);
          if (cmd.uvs) add(cmd.uvs);
          add(cmd.indices);
          if (cmd.textureRgba) add(cmd.textureRgba);
        } else if (cmd.op === 'draw') {
          add(cmd.mat4);
        }
      }
    }
  }
  if (p.archetypes) {
    for (const cmd of p.archetypes) {
      if (cmd.op === 'createRig') {
        add(cmd.osmmBytes);
        if (cmd.textureBytes) add(cmd.textureBytes);
      } else if (cmd.op === 'createSpecies') {
        if (cmd.outfitTexBytes) add(cmd.outfitTexBytes);
        if (cmd.outfitMaskBytes) add(cmd.outfitMaskBytes);
      }
    }
  }
  if (p.clips) {
    for (const c of p.clips) add(c.bytes);
  }
  if (p.actors) {
    for (const batch of p.actors) {
      for (const inst of batch.instances) add(inst.xform);
    }
  }
  if (p.storageDeltas) {
    for (const d of p.storageDeltas) {
      if (d.op === 'set') add(d.data);
    }
  }
  return [...seen];
}

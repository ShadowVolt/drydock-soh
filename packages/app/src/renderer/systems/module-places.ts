// SPDX-License-Identifier: MIT
// Where a ship's modules sit, for the sliders and what stands under them: the six the design holds itself, and those of its
// stations, consoles and turrets, together by what they do. A place that has a slider names it, so its row can say what it lacks.
// Stations of one kind can hold different modules: then a place has several kinds. No DOM here. What fits, and which shield or
// sensor station counts, comes from core (api.partModule).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { SystemsView } from '../../shared/doc-protocol';
import { partRows, rowOf } from '../view/part-rows';

/** One module and the parts that hold it; no parts for a module the design holds itself. */
export interface ModuleKind {
  /** 0: none is fitted. */
  readonly cid: number;
  readonly parts: readonly number[];
}

export interface ModulePlace {
  /** 'hull', 'lifeSupport' ... for the design's own; 'ftl:12', 'bay:7', 'sensors', 'shields', 'transporter', 'medic', 'turret'. */
  readonly id: string;
  readonly name: string;
  /** The design's own slot, or null for the modules of parts. */
  readonly slot: api.DesignModuleSlot | null;
  /** The slider it belongs to, or null when nothing on the hull's volume decides what it gives. */
  readonly row: api.VolumeKey | null;
  readonly fits: readonly api.ModuleInfo[];
  /** At least one, the one that counts first. */
  readonly kinds: readonly ModuleKind[];
}

const T = api.PART_TYPES;
type Group = 'ftl' | 'bay' | 'sensors' | 'shields' | 'transporter' | 'medic' | 'turret';
const GROUP: ReadonlyMap<number, Group> = new Map([
  [T.StationEngineer, 'ftl'], [T.ConsoleEngineer, 'ftl'],
  [T.StationFireControl, 'bay'], [T.ConsoleFireControl, 'bay'],
  [T.StationSensor, 'sensors'], [T.ConsoleSensor, 'sensors'],
  [T.StationShield, 'shields'], [T.ConsoleShield, 'shields'],
  [T.StationTransporter, 'transporter'], [T.ConsoleTransporter, 'transporter'],
  [T.StationMedic, 'medic'], [T.ConsoleMedic, 'medic'],
  [T.Turret, 'turret'],
]);

/** The design's own slots, in the order of the game's dialog (volume-rows.ts MODULE_ORDER), with the slider each belongs to. */
const SLOTS: readonly (readonly [api.DesignModuleSlot, api.VolumeKey | null])[] = [
  ['hull', null], ['cnc', null], ['lifeSupport', 'lifeSupport'], ['capacitor', 'capacitor'], ['powerPlant', 'powerPlant'], ['maneuverDrive', 'maneuverDrive'],
];

/** The id of the place that holds part `id`'s module, or null. */
export function placeOf(d: api.Design, id: number): string | null {
  const g = GROUP.get(rowOf(d, id)?.type ?? -1);
  return g === undefined ? null : g === 'ftl' || g === 'bay' ? `${g}:${id}` : g;
}

/** Every place of `d` that holds a module a user picks: the design's own first, then the parts' in the order above. */
export function modulePlaces(d: api.Design, own: SystemsView['modules']): ModulePlace[] {
  const t = TEXT.systems;
  const out: ModulePlace[] = SLOTS.map(([slot, row]) => ({ id: slot, name: t.slots[slot], slot, row, fits: api.modulesFor(slot), kinds: [{ cid: own[slot] ?? 0, parts: [] }] }));
  const found = new Map<string, { group: Group; parts: api.PartModule[] }>();
  for (const r of partRows(d)) {
    const group = GROUP.get(r.type);
    const m = group && api.partModule(d, r.id);
    if (!group || !m) continue;
    // An engineer's drive and a fire control's bay have a volume each, so each is a place of its own.
    const id = group === 'ftl' || group === 'bay' ? `${group}:${r.id}` : group;
    const at = found.get(id);
    if (at) at.parts.push(m);
    else found.set(id, { group, parts: [m] });
  }
  const order: readonly Group[] = ['sensors', 'shields', 'ftl', 'bay', 'transporter', 'medic', 'turret'];
  const sorted = [...found].sort(([, a], [, b]) => order.indexOf(a.group) - order.indexOf(b.group) || a.parts[0]!.part - b.parts[0]!.part);
  for (const [id, { group, parts }] of sorted) {
    const kinds = new Map<number, number[]>();
    for (const m of [...parts].sort((a, b) => Number(b.counts) - Number(a.counts) || a.part - b.part)) {
      const k = kinds.get(m.module);
      if (k) k.push(m.part);
      else kinds.set(m.module, [m.part]);
    }
    const row = group === 'ftl' || group === 'bay' ? (id as api.VolumeKey) : group === 'sensors' || group === 'shields' ? group : null;
    out.push({ id, name: t.places[group], slot: null, row, fits: parts[0]!.fits, kinds: [...kinds].map(([cid, ids]) => ({ cid, parts: ids })) });
  }
  return out;
}

/** The order of the section Modules after those that go by a slider: the design's own hull and command and control, then what stands on stations and turrets, the bays last. */
const LATER: readonly string[] = ['hull', 'cnc', 'transporter', 'medic', 'turret'];

/** `places` as the section Modules lists them: in the order of the sliders `rows`, then LATER, then the bays in the sliders' order. */
export function inListOrder(places: readonly ModulePlace[], rows: readonly api.VolumeKey[]): ModulePlace[] {
  const at = (p: ModulePlace): number => {
    const row = p.row === null ? -1 : rows.indexOf(p.row);
    if (p.id.startsWith('bay:')) return 2000 + row;
    const later = LATER.indexOf(p.id);
    return later >= 0 ? 1000 + later : row >= 0 ? row : 999;
  };
  return [...places].sort((a, b) => at(a) - at(b));
}

/** The sliders whose system works by a module. */
const BY_MODULE: ReadonlySet<string> = new Set(['capacitor', 'lifeSupport', 'maneuverDrive', 'powerPlant', 'sensors', 'shields']);

/** What a slider's system lacks: a module, one that fits, or the station that would hold it; null for nothing. The module that counts decides. */
export function lackOf(key: api.VolumeKey, places: readonly ModulePlace[]): 'module' | 'fit' | 'station' | null {
  const p = places.find((x) => x.row === key);
  if (!p) return BY_MODULE.has(key) ? 'station' : null;
  const { cid } = p.kinds[0]!;
  return cid === 0 ? 'module' : p.fits.some((m) => m.cid === cid) ? null : 'fit';
}

/** Which parts of a place a choice is for: those that hold one module (its cid), the ones listed, or all of them (null). */
export type ForParts = number | readonly number[] | null;

/** The kinds of `p` that `which` leaves, each with those of its parts. */
const kindsFor = (p: ModulePlace, which: ForParts): readonly ModuleKind[] =>
  which === null ? p.kinds : typeof which === 'number' ? p.kinds.filter((k) => k.cid === which) : p.kinds.map((k) => ({ cid: k.cid, parts: k.parts.filter((id) => which.includes(id)) })).filter((k) => k.parts.length > 0);

/** The parts a choice at `p` changes. */
export const partsOf = (p: ModulePlace, which: ForParts): readonly number[] => kindsFor(p, which).flatMap((k) => k.parts);
/** The modules those parts hold now. */
export const modulesOf = (p: ModulePlace, which: ForParts): readonly number[] => kindsFor(p, which).map((k) => k.cid);

/** What fits module `cid` at `p`, on the parts `which` says: no edit when all of them hold it already. */
export function moduleEdits(p: ModulePlace, which: ForParts, cid: number): api.Edit[] {
  if (p.slot !== null) return p.kinds[0]!.cid === cid ? [] : [api.setModule(p.slot, cid)];
  return kindsFor(p, which).filter((k) => k.cid !== cid).flatMap((k) => k.parts.map((id) => api.setPartModule(id, cid)));
}

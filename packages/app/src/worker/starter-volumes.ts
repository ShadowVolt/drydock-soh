// SPDX-License-Identifier: MIT
// First volumes for a ship whose hull nobody has shared out yet. The game's own designer puts all of it into the framework, and
// then six errors stop the ship. Here each system starts with a share, and grows until the ship-system checks (api.systemChecks,
// the ones Finalize goes by) name it no more. Those checks decide; the shares are only where it begins.
//
// Beyond that it aims for an acceleration the game's report doesn't call SLOW, growing the maneuver drive while it does.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../shared/text';

export interface StarterVolumes {
  /** Every volume of the design, in whole cubic meters: they add up to the hull volume. */
  readonly volumes: readonly { readonly key: api.VolumeKey; readonly m3: number }[];
  /** The systems the hull has no room for, by name. */
  readonly short: readonly string[];
  /** Whether the report would still write SLOW beside the acceleration. */
  readonly slow: boolean;
}

/**
 * Where each begins, as a share of the hull. The drive, the power plant, the capacitor and the fuel are near what ships that
 * players fly give them; more than a quarter of the hull is left to the framework.
 */
const SHARE: Readonly<Partial<Record<string, number>>> = { maneuverDrive: 0.27, powerPlant: 0.12, capacitor: 0.15, fuel: 0.05, lifeSupport: 0.02, sensors: 0.03, shields: 0.05, bay: 0.04 };

/** Which systems a check asks more of. */
const GROWS: Readonly<Record<string, 'powerPlant' | 'capacitor' | 'fuel' | 'lifeSupport' | 'maneuverDrive' | 'ftl' | 'bay' | 'sensors' | 'shields'>> = {
  'no-power-plant': 'powerPlant', 'power-plant-inadequate': 'powerPlant',
  'no-capacitor': 'capacitor', 'capacitor-inadequate': 'capacitor', 'ftl-capacitor-inadequate': 'capacitor',
  'energy-bay-capacitor-inadequate': 'capacitor', 'harvester-bay-capacitor-inadequate': 'capacitor', 'tractor-beam-capacitor-inadequate': 'capacitor',
  'no-fuel': 'fuel', 'no-life-support': 'lifeSupport', 'life-support-inadequate': 'lifeSupport',
  'no-maneuver-drive': 'maneuverDrive', 'vertical-acceleration-weak': 'maneuverDrive',
  'ftl-drive-inadequate': 'ftl', 'ftl-drive-barely-adequate': 'ftl', 'weapon-bay-no-volume': 'bay',
  'sensor-no-volume': 'sensors', 'shield-no-volume': 'shields',
};
/** Each round grows what is short by this. */
const STEP = 1.3;
const ROUNDS = 16;
/** What gives way when a system the ship needs is short of room: down to this share of where it began. */
const LEAST = 0.3;

const CUBIC_FEET = 35.3147;
/** The volume an FTL drive needs in a hull of `hull` m³ (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5057-5063), and 1 m³ over it. */
const ftlNeeds = (hull: number): number => Math.ceil((256 * Math.pow(0.75 * hull * CUBIC_FEET * Math.PI, 1 / 3)) / CUBIC_FEET) + 1;

const kindOf = (key: string): string => (key.includes(':') ? key.slice(0, key.indexOf(':')) : key);

/** Whether the report writes SLOW beside the acceleration, at the design's Min Quality (the game's own mark, under 200 m/s²). */
function slow(d: api.Design): boolean {
  const line = (api.reportLines(d) ?? []).flatMap((s) => s.lines).find((l) => l.key === 'engineering.acceleration');
  return line !== undefined && line.text.endsWith(' SLOW');
}

/** The systems `asks` want more of, by their names as a sentence has them ("capacitor", "FTL drive"). */
function named(asks: readonly api.Problem[]): string[] {
  const names = asks.map((p) => {
    const kind = GROWS[p.id]!;
    const name = kind === 'ftl' || kind === 'bay' ? TEXT.systems.rowName[kind] : api.volumeName(kind);
    return name.replace(/^[A-Z](?=[a-z])/, (c) => c.toLowerCase());
  });
  return [...new Set(names)];
}

interface Tried {
  readonly volumes: { key: api.VolumeKey; m3: number }[];
  /** The systems a check still asks more of, by name. */
  readonly short: string[];
}

const withVolumes = (d: api.Design, volumes: Tried['volumes']): api.Design => api.applyEdits(d, [api.setVolumes(volumes, { rebalance: false })]).design;
const asked = (tried: api.Design): api.Problem[] => api.systemChecks(tried).filter((p) => p.id in GROWS);

/**
 * Shares out `hull` m³ beginning at `start`, growing what the checks ask for, and the maneuver drive while the ship is slow.
 */
function grown(d: api.Design, hull: number, start: ReadonlyMap<api.VolumeKey, number>): Tried {
  const now = new Map(start);
  const keys = [...start.keys()];
  /** Those a check asked more of: they give nothing back. */
  const firm = new Set<api.VolumeKey>(keys.filter((k) => k.startsWith('ftl:')));
  const sum = (): number => [...now.values()].reduce((a, b) => a + b, 0);
  /** Brings the sum within the hull by what isn't firm; false when that isn't enough. */
  const within = (): boolean => {
    let over = sum() - hull;
    if (over <= 0) return true;
    const soft = [...now].filter(([k, v]) => !firm.has(k) && v > 1).map(([k, v]) => ({ k, v, room: Math.max(0, v - Math.max(1, Math.ceil(start.get(k)! * LEAST))) }));
    const room = soft.reduce((a, s) => a + s.room, 0);
    if (room < over) return false;
    const total = over;
    for (const s of soft) {
      const less = Math.min(s.room, over, Math.ceil((s.room / room) * total));
      now.set(s.k, s.v - less);
      over -= less;
    }
    for (const s of soft) {
      if (over <= 0) break;
      const v = now.get(s.k)!;
      const less = Math.min(over, s.room - (s.v - v));
      now.set(s.k, v - less);
      over -= less;
    }
    return over <= 0;
  };
  const listed = (): { key: api.VolumeKey; m3: number }[] => [...[...now].map(([key, m3]) => ({ key, m3 })), { key: 'framework' as const, m3: hull - sum() }];

  let best: Tried | null = null;
  for (let i = 0; i < ROUNDS; i++) {
    if (!within()) break;
    const volumes = listed();
    const tried = withVolumes(d, volumes);
    const asks = asked(tried);
    const short = named(asks);
    const late = slow(tried);
    // Else the first of equals: a check no volume can clear must not take the hull from the rest.
    // While the drive grows for speed, the later of equals is the faster one.
    if (!best || short.length < best.short.length || (late && short.length === best.short.length)) best = { volumes, short };
    if (asks.length === 0 && !late) {
      best = { volumes, short };
      break;
    }
    const more = asks.flatMap((p) => {
      const kind = GROWS[p.id]!;
      return kind === 'ftl' || kind === 'bay' ? p.parts.map((id) => `${kind}:${id}` as api.VolumeKey) : [kind];
    });
    for (const k of new Set<api.VolumeKey>(late ? [...more, 'maneuverDrive'] : more)) {
      if (!now.has(k)) continue;
      firm.add(k);
      now.set(k, Math.ceil(now.get(k)! * STEP) + 1);
    }
  }
  if (best) return best;
  // Not even what it begins with has room (a drive in a very small hull): everything in the proportion it has, as far as the hull goes.
  const all = sum();
  for (const [k, v] of now) now.set(k, Math.floor((v / all) * hull));
  const volumes = listed();
  return { volumes, short: named(asked(withVolumes(d, volumes))) };
}

/** First volumes for `d`; null when its hull has no volume to share, or its properties can't be read. */
export function starterVolumes(d: api.Design): StarterVolumes | null {
  const hull = api.hullVolumeParts(d).volume;
  const report = api.shipReport(d);
  if (hull === null || hull <= 0 || !report) return null;
  const has = { sensors: report.sensor.module !== 0, shields: report.shield.module !== 0 };
  const keys = api.allocations(d).map((a) => a.key).filter((k) => k !== 'framework');
  const start = new Map<api.VolumeKey, number>();
  for (const k of keys) {
    const kind = kindOf(k);
    const share = (kind === 'sensors' && !has.sensors) || (kind === 'shields' && !has.shields) ? 0 : (SHARE[kind] ?? 0);
    start.set(k, kind === 'ftl' ? ftlNeeds(hull) : share > 0 ? Math.max(1, Math.round(share * hull)) : 0);
  }
  const got = grown(d, hull, start);
  return { ...got, slow: slow(withVolumes(d, got.volumes)) };
}

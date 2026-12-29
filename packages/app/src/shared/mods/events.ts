// SPDX-License-Identifier: MIT
// What happened to a ship between two copies of its data. The rules and their order are the mod API's (api/manifest.md, Events, of the mods' repository), and the hook in the game goes by the
// same; cases/events.json there is the test of both.
import type { PreviewModContact, PreviewModShip, PreviewModSystem } from '@drydock-soh/core-rs';

/** OsmEvent; what its kind doesn't use is 0. */
export interface ModEvent {
  /** 1 alert, 2 hit, 3 shield side low, 4 shield side down, 5 system damaged, 6 system lost, 7 contact new, 8 contact gone, 9 landed, 10 took off, 11 FTL on, 12 FTL off, 13 missile incoming, 14 hull threshold, 15 system threshold, 16 power low, 17 fuel low, 18 life support low. */
  readonly kind: number;
  /** 1 front, 2 back, 3 left, 4 right, 5 top, 6 bottom. */
  readonly side: number;
  readonly system: number;
  readonly part: number;
  readonly contact: number;
  readonly value: number;
  /** Optional API 1.1 hit location (ship frame, feet), flags (`OSM_HIT_HAS_AT = 1`, `OSM_HIT_SHIELD = 2`), and severity. */
  readonly at?: readonly [number, number, number];
  readonly flags?: number;
  readonly severity?: number;
}

/** OsmShipState.has, as far as an event asks for it. */
const HAS = { alert: 1, on: 2, structure: 4, fuel: 16, capacitor: 32, shields: 64, weapons: 65536 } as const;
/** OsmShipState.on, the same. */
const ON = { shields: 2, landed: 64, ftl: 128 } as const;
/** OsmSystem.kind / OsmContact.kind constants for API 1.1 events. */
const SYS_LIFE_SUPPORT = 1;
const CONTACT_MISSILE = 3;
/** A side that fell by no more than this was drained, not hit. */
const DRAINS = 0.02;
const LOW = 0.25;
const FUEL_LOW = 0.20;
const POWER_LOW = 0.20;
const LIFE_SUPPORT_LOW = 0.20;
const HULL_THRESHOLDS = [0.75, 0.50, 0.25, 0.10] as const;
const SYSTEM_THRESHOLDS = [0.50, 0.25, 0.0] as const;

const event = (kind: number, more: Partial<ModEvent> = {}): ModEvent => ({ kind, side: 0, system: 0, part: 0, contact: 0, value: 0, ...more });
const away = (c: PreviewModContact): number => Math.hypot(c.at[0], c.at[1], c.at[2]);

export function eventsBetween(before: PreviewModShip, after: PreviewModShip): readonly ModEvent[] {
  const both = (bit: number): boolean => (before.has & after.has & bit) !== 0;
  const out: ModEvent[] = [];
  if (both(HAS.alert) && before.alert !== after.alert) out.push(event(1, { value: after.alert }));

  // Shields that are switched off aren't shot down.
  const shielded = both(HAS.shields) && both(HAS.on) && (before.on & after.on & ON.shields) !== 0;
  const sides = shielded ? after.shields.map((now, i) => ({ side: i + 1, was: before.shields[i]!, now })) : [];
  const key = (s: PreviewModSystem): string => `${s.kind} ${s.part}`;
  const had = new Map(before.systems.map((s) => [key(s), s.left]));
  const worse = after.systems.filter((s) => s.left < (had.get(key(s)) ?? s.left));

  const lost = both(HAS.structure) ? Math.max(0, before.structure - after.structure) : 0;
  let side = 0;
  let most = DRAINS;
  for (const s of sides) {
    if (s.was - s.now > most) [side, most] = [s.side, s.was - s.now];
  }
  if (lost > 0 || worse.length > 0 || side !== 0) {
    const hit = after.lastHit;
    if (hit) {
      const flags = (hit.flags ?? 0) | (hit.at ? 1 : 0) | (hit.shield ? 2 : 0);
      out.push(event(2, { side, value: lost, at: hit.at ?? [0, 0, 0], flags, severity: hit.severity }));
    } else {
      out.push(event(2, { side, value: lost }));
    }
  }

  for (const s of sides) if (s.was >= LOW && s.now < LOW && s.now > 0) out.push(event(3, { side: s.side, value: s.now }));
  for (const s of sides) if (s.was > 0 && s.now === 0) out.push(event(4, { side: s.side }));
  for (const s of worse) if (s.left > 0) out.push(event(5, { system: s.kind, part: s.part, value: s.left }));
  for (const s of worse) if (s.left === 0) out.push(event(6, { system: s.kind, part: s.part }));

  // Another list is no news of the contacts.
  if (before.source === after.source && after.source !== 0) {
    const [old, now] = [before, after].map((x) => new Set(x.contacts.map((c) => c.id))) as [Set<number>, Set<number>];
    for (const c of after.contacts) if (!old.has(c.id)) out.push(event(7, { contact: c.id, value: away(c) }));
    for (const c of before.contacts) if (!now.has(c.id)) out.push(event(8, { contact: c.id, value: away(c) }));
  }
  if (both(HAS.on)) {
    const turned = (bit: number, on: number, off: number): void => {
      if (((before.on ^ after.on) & bit) !== 0) out.push(event((after.on & bit) !== 0 ? on : off));
    };
    turned(ON.landed, 9, 10);
    turned(ON.ftl, 11, 12);
  }

  // API 1.1 threshold & warning events (matching hook/src/game/events.cpp).
  if (both(HAS.weapons) && after.incomingMissiles > before.incomingMissiles) {
    let bestDist = Number.POSITIVE_INFINITY;
    let bestId = 0;
    for (const c of after.contacts) {
      if (c.kind === CONTACT_MISSILE) {
        const d = away(c);
        if (d < bestDist) {
          bestDist = d;
          bestId = c.id;
        }
      }
    }
    out.push(event(13, { contact: bestId, value: after.incomingMissiles }));
  }

  if (both(HAS.structure)) {
    for (const th of HULL_THRESHOLDS) {
      if (before.structure > th && after.structure <= th) out.push(event(14, { value: th * 100 }));
    }
  }

  for (const s of after.systems) {
    const prev = had.get(key(s));
    if (prev === undefined || !(s.left < prev)) continue;
    for (const th of SYSTEM_THRESHOLDS) {
      const crossed = th === 0 ? prev > 0 && s.left <= 0 : prev > th && s.left <= th;
      if (crossed) out.push(event(15, { system: s.kind, part: s.part, value: th * 100 }));
    }
  }

  if (both(HAS.capacitor) && before.capacitor >= POWER_LOW && after.capacitor < POWER_LOW) out.push(event(16, { value: after.capacitor }));
  if (both(HAS.fuel) && before.fuel >= FUEL_LOW && after.fuel < FUEL_LOW) out.push(event(17, { value: after.fuel }));

  for (const s of after.systems) {
    const prev = had.get(key(s));
    if (s.kind === SYS_LIFE_SUPPORT && prev !== undefined && prev >= LIFE_SUPPORT_LOW && s.left < LIFE_SUPPORT_LOW) {
      out.push(event(18, { system: s.kind, part: s.part, value: s.left }));
    }
  }
  return out;
}

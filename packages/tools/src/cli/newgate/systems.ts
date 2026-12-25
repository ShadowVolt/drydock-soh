// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// The gate ship's systems: the modules it fits, its scale, and sizeSystems, which ports the game's sums for the volume a
// hull needs to engage an FTL drive, the life support a berth needs and a power plant's output, to size each system.
// The firing cost and the warp cycle are the play checks' own sums.
import { applyEdit, checkDesign, hullVolume, partTypeName, setDesignProperties, type Design, type Edit } from '@drydock-soh/core/api';
import { designName } from '../files';

const CF = 35.314666212661322;
const U_DAYS_PER_REAL_DAY = 28;
/** Warp fires again about this often, and drops when the capacitor holds less than one firing (DaSc::CycleFTLDrive:
 * OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:4258-4346). */
export const WARP_CYCLE_S = 49;
/** The power plant's worst skew: -25% output (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:4041-4044). */
const WORST_SKEW_OUTPUT = 0.75;
/** What quality MIN_QUALITY (50) gives, a C++ float (QualityBoostF, OpenShoresMain@5972fc2 src/lib/util/audef.h:2193-2456). */
const MIN_QUALITY_BOOST = Math.fround(0.990272);
/** One firing of the first warp setting: AuScReport::PowerNeededToEngageFTLDrive (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:4591-4616). */
const warpFiring = (unitsToEngageCuFt: number, boost: number): number => (-0.5 + unitsToEngageCuFt / 256) / boost;

/** The design's name, before any version. The hull lettering (finish.ts) stays "MARRAM LIGHT" whatever the version. */
export const SHIP_NAME = 'Marram Light';

/**
 * The design name: "Marram Light", or "Marram Light (V13)" for version 13. The name goes through the same rule the game's
 * Properties dialog applies (at most 30 characters, none of the characters it reserves; format/qt-name.ts), so a version that
 * wouldn't give one is refused here, naming the version, not later in newDesign.
 */
export function shipName(version?: string | number): string {
  if (version === undefined) return SHIP_NAME;
  const v = String(version).trim().replace(/^[Vv]/, '');
  if (!v) throw new Error('the version is empty: give one such as 13');
  const name = `${SHIP_NAME} (V${v})`;
  try {
    designName(name);
  } catch (err) {
    throw new Error(`the version "${v}" doesn't make a design name the game takes: ${(err as Error).message}`);
  }
  return name;
}

/** A Starship needs an FTL drive (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:570-578); without one the ship is a Spaceship. */
export const shipStructure = (ftl: boolean): 'Starship' | 'Spaceship' => (ftl ? 'Starship' : 'Spaceship');

/** The FTL drive fitted: Warp 1 (CID_Warp1FTLDriveModule 260, OpenShoresMain@5972fc2 src/lib/global/world/dbcommodity.h:459). */
export const FTL_MODULE = 260;
/** The personnel transporter, the sensor and the energy shield modules (OpenShoresMain@5972fc2 src/lib/global/world/dbcommodity.h:445, 462, 439). */
export const TRANSPORTER_MODULE = 246, SENSOR_MODULE = 263, SHIELD_MODULE = 240;
/** HOLD_Hold, a room void's hold access (the low nibble of m_Access: OpenShoresMain@5972fc2 src/lib/util/audef.h:413-426). */
export const HOLD_ACCESS = 6;
/**
 * The whole ship is built to the drawing and then scaled by this (scaleShip), for a little more volume: the user's
 * "We need to add a bit more total volume". The game's volume moves in steps with scale (1.03 failed a check, 1.035 gave
 * less volume on the hand copy), so the final number is tested, not assumed.
 */
export const SCALE = 1.025;
/** Minimum quality: at 1 the capacitor fails ftl-capacitor-inadequate (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:836). Streamlining:
 * SLINE_Atmospheric (OpenShoresMain@5972fc2 src/lib/util/audef.h:722). */
export const MIN_QUALITY = 50, STREAMLINE = 1;

/** What the warp drive asks of the power plant (sizeSystems). */
export interface WarpBudget {
  /** One firing at setting 0 at quality boost 0.9: (units to engage / 256 - 0.5) / 0.9 (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:4591-4616,
   * OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2720-2724). */
  firing: number;
  /** One firing at the drive's own quality. */
  firingAtQuality: number;
  /** The capacitor's most (CalcCapacitorMax, OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5049-5055). */
  capacitorMax: number;
  /** Standing draw a second: life support, maneuver, sensors, shields (CalcPowerUsageIdling,
   * OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5134-5147) and the idle FTL drive (FTLDrivePowerRate, OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:4479-4486). */
  standing: number;
  /** What the plant puts in over one cycle at 75% output (worst skew,
   * OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:4042-4045), less the standing draw over it. */
  recharge: number;
  powerPlant: number;
}

/**
 * The system volumes for a hull, m3: the gate's fixed choices (the user's, from the hand copy), the FTL drive 5% over
 * the volume it needs to engage (CalcFTLDriveUnitsToEngage: OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5057-5063), life support 1 m3 a berth over
 * the quality boost (AuScDesign::LifeSupportNeeded: OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2727-2734), and the power plant sized so one warp cycle's recharge covers a firing.
 */
export function sizeSystems(d: Design, engineer: number): { volumes: Record<string, number>; warp: WarpBudget; edit: Edit } {
  const v = hullVolume(d) ?? 0;
  const engage = Math.pow(0.75 * v * CF * Math.PI, 0.33333333) * 256;
  const ftl = Math.ceil(engage / CF * 1.05);
  const berthTypes = new Set(['BerthCapt', 'BerthCrew', 'BerthOfficer', 'BerthPassenger', 'BerthTroop']);
  const berths = d.parts.filter((p) => berthTypes.has(partTypeName(p.type))).length;
  const base = { capacitor: 385, maneuverDrive: 291, fuel: 50, lifeSupport: Math.ceil(berths / MIN_QUALITY_BOOST - 1e-9), sensors: 16, shields: 60, hold: 86 };
  const edit = (powerPlant: number): Edit => setDesignProperties({ props: { ...base, powerPlant, ftl: [{ partId: engineer, m3: ftl }], minQuality: MIN_QUALITY, streamline: STREAMLINE } } as never);
  // The standing draw doesn't depend on the plant: read it off the game's sums once.
  const calc = checkDesign(applyEdit(d, edit(1)).design).calculated;
  const firing = warpFiring(engage, 0.9), firingAtQuality = warpFiring(engage, MIN_QUALITY_BOOST);
  const standing = (calc?.idlePowerWithShields ?? 0) + ftl * CF / 256 * U_DAYS_PER_REAL_DAY / (24 * 3600);
  // A power plant's output a second: CalcFuelBurnRate (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5079-5089)
  // x PowerPerFuel 10 (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.h:771).
  const perM3 = CF * U_DAYS_PER_REAL_DAY / (24 * 3600 / 24) / 256 * 10;
  const powerPlant = Math.ceil((firing / WARP_CYCLE_S + standing) / (WORST_SKEW_OUTPUT * perM3));
  const recharge = (WORST_SKEW_OUTPUT * powerPlant * perM3 - standing) * WARP_CYCLE_S;
  const capacitorMax = base.capacitor * CF / 256 * MIN_QUALITY_BOOST;
  return { volumes: { ...base, ftl, powerPlant }, warp: { firing, firingAtQuality, capacitorMax, standing, recharge, powerPlant }, edit: edit(powerPlant) };
}

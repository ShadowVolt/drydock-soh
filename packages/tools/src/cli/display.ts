// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// A check's calculated values as `soh check` prints them: in the game's units and rounding, only where the game's design
// statistics show them (ReportAnalysis, OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp, the lines cited).
import { reportLines, type CheckResult, type Design } from '@drydock-soh/core/api';
import { FEET_PER_METER } from './files';

type Calculated = NonNullable<CheckResult['calculated']>;
type Report = NonNullable<CheckResult['report']>;

const M3 = 'm³';
const CUBIC_FEET_PER_CUBIC_METER = 35.314666212661322;
/** PowerPerFuel (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.h:771). */
const POWER_PER_FUEL = 10;
/** CID_SolarArrayModule (OpenShoresMain@5972fc2 src/lib/global/world/dbcommodity.h:828). */
const SOLAR_ARRAY_MODULE = 644;

const grouped = (n: number, digits = 0): string =>
  new Intl.NumberFormat('en-US', { minimumFractionDigits: digits, maximumFractionDigits: digits }).format(n);
/** Three significant figures, for the values the game doesn't print. */
const sig3 = (n: number): string => (n === 0 ? '0' : String(Number(n.toPrecision(3))));

/** QString::arg(double): printf's %g, so six significant digits, trailing zeros dropped, an exponent of two digits or more. */
function qtDouble(x: number): string {
  if (!Number.isFinite(x)) return x !== x ? 'nan' : x > 0 ? 'inf' : '-inf';
  if (x === 0) return '0';
  const [mantissa, expText] = x.toExponential(5).split('e') as [string, string];
  const exp = Number(expText);
  const strip = (s: string): string => (s.includes('.') ? s.replace(/0+$/, '').replace(/\.$/, '') : s);
  if (exp < -4 || exp >= 6) return `${strip(mantissa)}e${exp < 0 ? '-' : '+'}${String(Math.abs(exp)).padStart(2, '0')}`;
  return strip(x.toFixed(5 - exp));
}

/** C's (int) of a double. */
const toInt = (x: number): number => (Math.abs(x) < 2147483648 ? Math.trunc(x) + 0 : -2147483648);
/** FROUND(val, rndval) with its int cast (OpenShoresMain@1c4a45c src/lib/math/aumath.h:46). */
const fround = (val: number, rndval: number): number => toInt((val + (val > 0 ? 0.5 * rndval : -0.5 * rndval)) / rndval) * rndval;

/** The power plant's output in terawatts: the fuel it burns, or for a solar array what the game's report of `d` says. */
function plantOutput(d: Design, r: Report, c: Calculated): string {
  if (r.powerPlant.module !== SOLAR_ARRAY_MODULE) return grouped(c.fuelBurnRate * POWER_PER_FUEL, 2);
  for (const s of reportLines(d) ?? []) for (const l of s.lines) {
    const said = /^Output (\S+) Terawatts$/.exec(l.text);
    if (said) return said[1]!;
  }
  return 'not computed';
}

/**
 * The calculated values of `d`, each with its label. The game rounds both accelerations up to a whole m/s² (1921,
 * 1938), so 64.0 shows as 65, and prints power to 0.0001 TW with FROUND and %1 (1955-1978). The two values the game
 * doesn't show at all (turn rate, extra life support needed) come last.
 */
export function displayCalculated(d: Design, c: Calculated, r: Report): { label: string; text: string }[] {
  const out: { label: string; text: string }[] = [];
  // A value that rests on a hull volume that wasn't computed says so instead.
  const add = (key: string, label: string, text: string): void => {
    out.push({ label, text: c.notComputed.includes(key) ? 'not computed' : text });
  };
  // HULL, always (1832-1896). Mass: %L1kg with 'f', 0 (1891-1895).
  add('massKg', 'Mass', `${grouped(c.massKg)} kg`); // 1891
  add('massEquipmentKg', 'Equipment mass', `${grouped(c.massEquipmentKg)} kg`); // 1893
  add('massFuelKg', 'Fuel mass', `${grouped(c.massFuelKg)} kg`); // 1894
  add('massHullKg', 'Hull mass', `${grouped(c.massHullKg)} kg`); // 1895
  // ENGINEERING, when there is a capacitor, power plant, maneuver drive or FTL drive (1910).
  const ftl = Object.keys(r.ftlDrives).length > 0;
  if (r.capacitor.volume || r.powerPlant.volume || r.maneuverDrive.volume || ftl) {
    // The accelerations, inside `if(m_ManeuverDrive.Volume())` (1913): int accm = (int)ceil(...), %L1m/sec²
    // (1921-1943).
    if (r.maneuverDrive.volume) {
      add('acceleration', 'Acceleration', `${grouped(Math.ceil(c.acceleration / FEET_PER_METER))} m/s²`); // 1921
      add('accelerationVert', 'Vertical acceleration', `${grouped(Math.ceil(c.accelerationVert / FEET_PER_METER))} m/s²`); // 1938
    }
    // %1 Terawatts with FROUND(x, .0001) (1955-1978): QString::arg(double), so %g with six significant digits. The
    // shields-up lines only with a shield (`if(m_Shield.Volume())`, 1953).
    const tw = (x: number): string => `${qtDouble(fround(x, 0.0001))} TW`;
    if (r.shield.volume) {
      add('idlePowerNoShields', 'Power idling', tw(c.idlePowerNoShields)); // 1955
      add('idlePowerWithShields', 'Power idling, shields up', tw(c.idlePowerWithShields)); // 1959
      add('holdPowerNoShields', 'Power holding', tw(c.holdPowerNoShields)); // 1963
      add('holdPowerWithShields', 'Power holding, shields up', tw(c.holdPowerWithShields)); // 1967
    } else {
      add('idlePowerNoShields', 'Power idling', tw(c.idlePowerNoShields)); // 1973
      add('holdPowerNoShields', 'Power holding', tw(c.holdPowerNoShields)); // 1976
    }
    // Storage %L2 Terajoules, 'f', 2: in both capacitor branches (1984-2017).
    add('capacitorMax', 'Capacitor', `${grouped(c.capacitorMax, 2)} TJ`); // 1991
    // powerOutput = NominalPowerOutput() (5072-5077: m_FuelBurnRate * PowerPerFuel(), or the solar array's output in
    // full sunlight for a solar plant), Ouput %L5 Terawatts 'f', 2: in every power plant branch (2019-2095). A solar
    // plant adds the line "Output depends on starlight" (2097-2102).
    const solar = r.powerPlant.module === SOLAR_ARRAY_MODULE ? ' (output depends on starlight)' : '';
    add('fuelBurnRate', 'Power plant output', `${plantOutput(d, r, c)} TW${solar}`); // 2020
    // (quint32)ceil(m_FTLDriveUnitsToEngage / CubicFeetPerCubicMeter()), shown per FTL drive (2105-2106).
    if (ftl) {
      add('ftlDriveUnitsToEngage', 'FTL drive needed to engage', `${grouped(Math.ceil(c.ftlDriveUnitsToEngage / CUBIC_FEET_PER_CUBIC_METER))} ${M3}`); // 2105
    }
  }
  // FUEL, `if(m_FuelVolume)` (2232).
  if (r.fuelVolume) {
    add('fuelCapacity', 'Fuel', `${grouped(c.fuelCapacity)} units of hydrogen`); // 2236
    // Per real day idling: idle power / PowerPerFuel plus maneuver fuel, per day, FROUND 0.01 ('f', 2) (2243-2259).
    // For a solar array power plant the game leaves out the idle power term (2245) and shows the line only when the
    // burn is above 0 (2258).
    const solarPlant = r.powerPlant.module === SOLAR_ARRAY_MODULE;
    const idleBurn = (solarPlant ? 0 : (c.idlePowerNoShields * 86400) / POWER_PER_FUEL) + c.maneuverFuelRate * 86400;
    const rrate = fround(idleBurn, 0.01);
    const burn = rrate < 0 ? Math.ceil(idleBurn) : rrate;
    const days = burn > 0 ? fround(c.fuelCapacity / burn, 0.1) : 0;
    if (!solarPlant || burn > 0) {
      add('maneuverFuelRate', 'Fuel use idling', `${grouped(burn, 2)} units per real day (${grouped(days, 1)} days)`); // 2259
    }
  }
  // AVIONICS sensor, `if(m_Sensor.Volume())` (2480): double meters = ceil(m_SensorRange / FeetPerMeter()) (2491).
  if (r.sensor.volume) add('sensorRange', 'Sensor coverage radius', `${grouped(Math.ceil(c.sensorRange / FEET_PER_METER))} m`); // 2491
  // HOLD, `if(m_HoldVolume)` (2983).
  if (r.holdVolume) add('holdCapacity', 'Cargo hold', `room for ${grouped(c.holdCapacity)} commodities`); // 2988
  add('turnRate', 'Turn rate', `${sig3((c.turnRate * 180) / Math.PI)} °/s`);
  if (c.lifeSupportNeeded > 0) add('lifeSupportNeeded', 'Life support needed', `${grouped(c.lifeSupportNeeded)} ${M3} more`);
  return out;
}

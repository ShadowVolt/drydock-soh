// SPDX-License-Identifier: MIT
// The Systems tools (Systems S1 Task 4): the game's report at a chosen quality, the chosen quality itself (companion),
// the volumes by the game designer's rule, and the six design-level modules. Results are short text in the game's units,
// with the quality stated.
import {
  allocatedTotal, allocations, applyEdit, checkDelta, crewRoles, DESIGN_MODULE_SLOTS, hullVolume, moduleInfo, modulesFor, modulesForSystem, partModule, partReference, qualityGap, qualityOf,
  REPORT_SECTIONS, reportLines, setModule, setPartModule, setQuality, setVolumes, shipReport, systemChecks,
  type CrewJob, type CrewRoles, type Design, type DesignModuleSlot, type ModuleInfo, type ModuleSystemName, type PartModule, type Problem, type ReportLine, type ReportSection, type VolumeKey,
} from '@drydock-soh/core/api';
import { basename, dirname, join } from 'node:path';
import { finalizeCopy, saveDesign, volumeSuggestions, type FinalizeResult, type HullSuggestion } from '@drydock-soh/core/api';
import { FileRefused } from '../files';
import { hashOf } from '../layer-files';
import { questions } from '../questions';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';
import { companionTool } from './companion-tool';

const num = (x: number): string => x.toLocaleString('en-US');
const M3 = 'm³';

/** The quality the numbers are worked out at: the one given, or the design's chosen quality. */
const qualityFor = (s: Session, given: number | undefined): number => given ?? qualityOf(s.requireDoc('systems').companion);

const SECTION_WORDS: Readonly<Record<ReportSection, string>> = {
  hull: 'Hull', engineering: 'Engineering', fuel: 'Fuel', sensors: 'Sensors and life support', shields: 'Shields', weapons: 'Weapons', crew: 'Crew', damage: 'Damage Control', quarters: 'Quarters and Hold',
};

/** One report line as text: indented by its level, Drydock's own lines marked. */
const lineText = (l: ReportLine): string => `${'  '.repeat(l.indent)}${l.text}${l.from === 'drydock' ? " (Drydock's line)" : ''}`;

/** The report's lines by key, for comparing two of them. */
function linesByKey(d: Design, quality: number): Map<string, ReportLine> {
  const out = new Map<string, ReportLine>();
  for (const sec of reportLines(d, { quality }) ?? []) for (const l of sec.lines) out.set(l.key, l);
  return out;
}

/** The report lines that differ between two designs at one quality, a line each: the new text, then what it was. */
export function changedLines(before: Design, after: Design, quality: number): string[] {
  const a = linesByKey(before, quality);
  const b = linesByKey(after, quality);
  const out: string[] = [];
  for (const [k, l] of b) {
    const was = a.get(k);
    if (!was) out.push(`+ ${l.text.trim()}`);
    else if (was.text !== l.text) out.push(`${l.text.trim()} (was: ${was.text.trim()})`);
  }
  for (const [k, l] of a) if (!b.has(k)) out.push(`- ${l.text.trim()}`);
  return out;
}

/** The checks Finalize refuses at the design's Min Quality and `quality` passes, in a line; nothing when the two agree. */
function gapLines(d: Design, quality: number): string[] {
  const gap = qualityGap(d, quality);
  if (!gap.length) return [];
  const min = shipReport(d)?.quality ?? 1;
  return [`Finalize checks at the design's Min Quality ${min}, and there it refuses: ${gap.map((p) => p.title.replace(/\.$/, '')).join('; ')}. At Q${quality} these pass.`, `If the ship will be built from parts of Q${quality} or better, raise Min Quality: set_design_properties { "patch": { "props": { "minQuality": ${quality} } } }. The ship can then not be built from lesser parts, so ask the user first. Else give the systems more volume.`];
}

// ------------------------------------------------------------------ systems_report

const REPORT_FIELDS = {
  quality: { type: 'integer', description: "the quality to work the numbers out at, 1 to 255; the design's chosen quality (set_quality) when left out" },
  sections: { type: 'array', items: { type: 'string', enum: REPORT_SECTIONS }, description: `only these sections: ${REPORT_SECTIONS.join(', ')}` },
} as const;

const systemsReportTool: ToolDef = {
  name: 'systems_report',
  description:
    "The game's ship report for the open design, its lines as the game prints them, worked out at the design's chosen quality (set_quality) or the one given: hull, engineering, fuel, sensors, shields, weapons, damage control, quarters and hold. " +
    "A line Drydock can't compute says \"not computed\" and why; Drydock's own lines are marked. Changes nothing: a quality given here is for this answer only.",
  inputSchema: objectSchema(REPORT_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const { quality, sections } = readInput('systems_report', REPORT_FIELDS, input);
    const d = s.requireDoc('systems_report').design;
    if (quality !== undefined && (quality < 1 || quality > 255)) throw new ToolRefused('systems_report: quality must be a whole number from 1 to 255');
    const bad = (sections ?? []).find((x) => !REPORT_SECTIONS.includes(x as ReportSection));
    if (bad !== undefined) throw new ToolRefused(`systems_report: there is no section ${JSON.stringify(bad)}; the sections are ${REPORT_SECTIONS.join(', ')}`);
    const q = qualityFor(s, quality);
    const report = reportLines(d, { quality: q, ...(sections ? { sections: sections as ReportSection[] } : {}) });
    if (report === null) throw new ToolRefused("systems_report: this design's properties can't be read, so there is no report");
    const chosen = qualityOf(s.requireDoc('systems_report').companion);
    const min = shipReport(d)?.quality ?? 1;
    const head = `Report at Q${q}${quality !== undefined && quality !== chosen ? ` (the chosen quality stays Q${chosen})` : ' (the chosen quality)'}; Min Quality, which Finalize checks, is ${min}.`;
    const body = report.flatMap((sec) => [`${SECTION_WORDS[sec.section]}:`, ...sec.lines.map((l) => `  ${lineText(l)}`)]);
    return { text: [head, ...gapLines(d, q), ...(body.length ? body : ['The report has nothing to print for these sections.'])].join('\n') };
  },
};

// ------------------------------------------------------------------ set_quality

const setQualityTool = companionTool(
  'set_quality',
  "Sets the quality the open design's Systems numbers are worked out at, 1 to 255: what the ship does with parts of that quality. Kept in the companion; the design's own Min Quality, which Finalize checks, stays as it is (set_design_properties sets it). The answer says when Min Quality refuses what this quality passes.",
  { quality: { type: 'integer', required: true, description: 'the quality, 1 to 255' } },
  (v) => setQuality(v.quality as number),
  { oneLine: true },
);

const setQualityWithGap: ToolDef = {
  ...setQualityTool,
  async handler(s, input) {
    const r = await setQualityTool.handler(s, input);
    const d = s.requireDoc('set_quality').design;
    const gap = gapLines(d, qualityOf(s.requireDoc('set_quality').companion));
    return gap.length ? { ...r, text: [r.text, ...gap].join('\n') } : r;
  },
};

// ------------------------------------------------------------------ set_volumes

const FIXED = ['armor', 'framework', 'capacitor', 'cryo', 'fuel', 'hold', 'lifeSupport', 'maneuverDrive', 'powerPlant', 'sensors', 'shields'] as const;
const M3_FIELD = { type: 'integer', minimum: 0, description: 'whole cubic meters' } as const;
const BY_PART = { type: 'object', additionalProperties: M3_FIELD, description: 'part id to whole cubic meters; the parts of one object go in part id order, lowest first, whatever order you write them in' } as const;

const VOLUME_FIELDS = {
  volumes: {
    type: 'object', required: true,
    description: 'the volumes to set, in the order given (the parts inside bays or ftl in part id order): any of armor, framework, capacitor, cryo, fuel, hold, lifeSupport, maneuverDrive, powerPlant, sensors, shields (whole cubic meters), and bays and ftl, each { part id: cubic meters }',
    schema: {
      type: 'object',
      properties: { ...Object.fromEntries(FIXED.map((k) => [k, M3_FIELD])), bays: BY_PART, ftl: BY_PART },
      additionalProperties: false,
    },
  },
  rebalance: { type: 'boolean', description: "true (the default): the game's rule after each, the framework giving way first and taking the spare; false: stored as given, refused when the total is over the hull volume" },
} as const;

/** The volumes object as the edit's list, in the order the caller wrote it. */
function volumeList(given: Record<string, unknown>): { key: VolumeKey; m3: number }[] {
  const out: { key: VolumeKey; m3: number }[] = [];
  const whole = (v: unknown, what: string): number => {
    if (!Number.isInteger(v) || (v as number) < 0) throw new ToolRefused(`set_volumes: ${what} must be a whole number of cubic meters from 0`);
    return v as number;
  };
  for (const [k, v] of Object.entries(given)) {
    if (k === 'bays' || k === 'ftl') {
      if (v === null || typeof v !== 'object' || Array.isArray(v)) throw new ToolRefused(`set_volumes: ${k} must be an object of part id to cubic meters`);
      for (const [id, m3] of Object.entries(v)) {
        if (!/^(0|[1-9]\d*)$/.test(id)) throw new ToolRefused(`set_volumes: ${k} takes part ids as its keys, not ${JSON.stringify(id)}`);
        out.push({ key: `${k === 'bays' ? 'bay' : 'ftl'}:${Number(id)}` as VolumeKey, m3: whole(m3, `${k}.${id}`) });
      }
    } else if ((FIXED as readonly string[]).includes(k)) out.push({ key: k as VolumeKey, m3: whole(v, k) });
    else throw new ToolRefused(`set_volumes: there is no volume "${k}"; they are ${FIXED.join(', ')}, bays and ftl`);
  }
  if (!out.length) throw new ToolRefused('set_volumes: volumes names none; give one or more, like { armor: 15000000 }');
  return out;
}

/** The edit's note of what moved ("Armor: 0 to 1,000 m³; Framework: 9,000 to 8,000 m³, by the game's rule."), as core words it. */
const MOVE_PART = `[^;:]+: [\\d,]+ to [\\d,]+ ${M3}(?:, by the game's rule)?`;
const MOVE_NOTE = new RegExp(`^${MOVE_PART}(?:; ${MOVE_PART})*\\.$`);
const isMoveNote = (w: string): boolean => MOVE_NOTE.test(w);

/** The volumes' total against the hull volume, in a line. */
function totalLine(d: Design): string {
  const v = hullVolume(d);
  const total = allocatedTotal(allocations(d));
  if (v === null) return `Allocated ${num(total)} ${M3}; the hull volume isn't measured.`;
  return total > v ? `Allocated ${num(total)} ${M3} of ${num(v)} ${M3}: ${num(total - v)} ${M3} over the hull volume.` : `Allocated ${num(total)} ${M3} of ${num(v)} ${M3}.`;
}

const setVolumesTool: ToolDef = {
  name: 'set_volumes',
  description:
    "Sets the open design's volumes, in the order given, as the game's Spacecraft Design Properties dialog takes each slider: over the hull volume the others give way (the framework first, then shares of the rest), under it the framework takes the spare. " +
    'A value is held to 0 through the hull volume. With rebalance: false they are stored as given, and a total over the hull volume is refused. Says what moved, the framework included. ' +
    "Refused on a design whose hull volume isn't measured (a hull past the 800 m size limit).",
  inputSchema: objectSchema(VOLUME_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const { volumes, rebalance } = readInput('set_volumes', VOLUME_FIELDS, input);
    s.requireDoc('set_volumes');
    const r = await s.edit('set volumes', [setVolumes(volumeList(volumes), rebalance === undefined ? null : { rebalance })]);
    const d = s.requireDoc('set_volumes').design;
    // Only the edit's own note, which says what moved, reads as "Moved:"; any other warning (a link note, say) stays one.
    const warnings = r.warnings ?? [];
    const moved = warnings.filter(isMoveNote);
    const others = warnings.filter((w) => !isMoveNote(w));
    const [first, ...rest] = r.text.split('\n');
    return { ...r, text: [first!, ...moved.map((m) => `Moved: ${m}`), totalLine(d), ...rest].join('\n'), warnings: others };
  },
};

// ------------------------------------------------------------------ list_modules, swap_module

const SLOT_FIELD = { type: 'string', description: `the design-level slot: ${DESIGN_MODULE_SLOTS.join(', ')}` } as const;
const PART_FIELD = { type: 'integer', description: "the id of an engineer, fire control, medic, sensor, shield or transporter station or console, or a turret: its own module, instead of a design-level slot" } as const;

/** The slot asked for; one that isn't a slot is refused. */
function slotOf(tool: string, slot: string | undefined): DesignModuleSlot {
  if (slot === undefined) throw new ToolRefused(`${tool}: slot is needed: one of ${DESIGN_MODULE_SLOTS.join(', ')}`);
  if (!(DESIGN_MODULE_SLOTS as readonly string[]).includes(slot)) throw new ToolRefused(`${tool}: there is no slot ${JSON.stringify(slot)}; the slots are ${DESIGN_MODULE_SLOTS.join(', ')}`);
  return slot as DesignModuleSlot;
}

/** The module fitted in a slot now. */
function fitted(d: Design, slot: DesignModuleSlot): number | null {
  const r = shipReport(d);
  if (!r) return null;
  return { cnc: r.cncModule, hull: r.hull.module, lifeSupport: r.lifeSupport.module, maneuverDrive: r.maneuverDrive.module, powerPlant: r.powerPlant.module, capacitor: r.capacitor.module }[slot];
}

const SYSTEM_CATEGORIES = ['shield', 'ftl', 'weapon', 'weaponBay', 'turret', 'transporter', 'sensor', 'medic'] as const;
const ALL_MODULE_SYSTEMS: readonly ModuleSystemName[] = [...DESIGN_MODULE_SLOTS, ...SYSTEM_CATEGORIES];
const LIST_SLOT_FIELD = {
  type: 'string',
  description: `a design-level slot (${DESIGN_MODULE_SLOTS.join(', ')}) or station/turret system category (${SYSTEM_CATEGORIES.join(', ')})`,
} as const;
const LIST_FIELDS = { slot: LIST_SLOT_FIELD, part: PART_FIELD } as const;

/** One catalog module as a line, without needing an open design. */
function catalogModuleLine(m: ModuleInfo): string {
  const details: string[] = [];
  if (m.ftl) details.push(`${m.ftl.kind}, max ${m.ftl.max}`);
  if (m.hull) details.push(`absorb ${m.hull.absorb}, block ${m.hull.block}, hits x${m.hull.hitFactor}`);
  if (m.scales.length) details.push(`scales with ${m.scales.join(', ')}`);
  if (m.rules.length) details.push(m.rules.join(', '));
  return `- ${m.name} (${m.cid})${details.length ? `: ${details.join('; ')}` : ''}.`;
}

/** Validates a slot or station/turret system category for list_modules. */
function moduleSystemOf(slot: string | undefined): ModuleSystemName {
  if (slot === undefined) throw new ToolRefused(`list_modules: slot or part is needed; slot is one of ${ALL_MODULE_SYSTEMS.join(', ')}`);
  if (!(ALL_MODULE_SYSTEMS as readonly string[]).includes(slot)) {
    throw new ToolRefused(`list_modules: there is no slot or system ${JSON.stringify(slot)}; choose one of ${ALL_MODULE_SYSTEMS.join(', ')}`);
  }
  return slot as ModuleSystemName;
}

/** The part's module and what fits it, or a refusal in setPartModule's own words (a part with none to pick, an old turret, a part that isn't there). */
function partModuleOf(tool: string, d: Design, id: number): PartModule {
  const pm = partModule(d, id);
  if (pm) return pm;
  let why = `part ${id} holds no module you can choose`;
  if (!questions.part(d, id)) why = `the design has no part ${id}`;
  else {
    try {
      applyEdit(d, setPartModule(id, 0));
    } catch (e) {
      why = (e instanceof Error ? e.message : String(e)).replace(/^can't swap the module of part \d+: /, '').replace(/ Nothing was changed\.$/, '').replace(/\.$/, '');
    }
  }
  throw new ToolRefused(`${tool}: ${why}. Nothing was changed.`);
}

/** The two systems the ship counts one module of (ScSystem Sensor 8 and Shield 9), by name. */
const SYSTEM_NAMES: Readonly<Record<number, string>> = { 8: 'sensors', 9: 'shields' };

/** Where a swap changes nothing yet: a second shield or sensor station, when the ship uses the first one's module. */
function notCounted(pm: PartModule): string | null {
  return pm.counts ? null : `Part ${pm.part} isn't the one the ship uses for ${SYSTEM_NAMES[pm.system] ?? 'this system'}; part ${pm.first} is, so a swap here changes nothing yet. Drydock counts the lowest part id, and the game may pick the other one.`;
}

/** " (Shield Station)" for part `id`. */
const titleOf = (d: Design, id: number): string => {
  const p = questions.part(d, id);
  return p ? ` (${partReference(p.type).title})` : '';
};

function listPartModules(d: Design, id: number, q: number): ToolResult {
  const pm = partModuleOf('list_modules', d, id);
  const lines = [`The modules that fit part ${id}${titleOf(d, id)}, at Q${q}:`];
  const note = notCounted(pm);
  if (note) lines.push(note);
  for (const m of pm.fits) {
    if (m.cid === pm.module) {
      lines.push(`- ${m.name} (${m.cid}): fitted now.`);
      continue;
    }
    let changes: string[];
    try {
      changes = changedLines(d, applyEdit(d, setPartModule(id, m.cid)).design, q);
    } catch (e) {
      lines.push(`- ${m.name} (${m.cid}): can't be fitted (${e instanceof Error ? e.message : String(e)})`);
      continue;
    }
    const shown = changes.slice(0, 4);
    lines.push(`- ${m.name} (${m.cid}): ${shown.length ? shown.join('; ') : 'the report reads the same'}${changes.length > 4 ? `; and ${changes.length - 4} more lines` : ''}.`);
  }
  if (pm.module === 0) lines.push('Fitted now: none. The part was added with no module.');
  else if (!pm.fits.some((m) => m.cid === pm.module)) lines.push(`Fitted now: ${moduleInfo(pm.module)?.name ?? `module ${pm.module}`}, which isn't one of these.`);
  return { text: lines.join('\n') };
}

const listModulesTool: ToolDef = {
  name: 'list_modules',
  description:
    'Lists the modules for a design-level slot (cnc, hull, lifeSupport, maneuverDrive, powerPlant, capacitor) or station/turret system category (shield, ftl, weapon, weaponBay, turret, transporter, sensor, medic), or with part the modules fitting a station, console or turret. ' +
    "Catalog lookups by slot work without an open design; with an open design and a design slot or part, shows which module is fitted and the report lines that would change at the design's chosen quality. Changes nothing.",
  more:
    "slot accepts all six design slots and station/turret categories (shield, ftl, weapon, weaponBay, turret, transporter, sensor, medic) without needing an open design or part id. part requires an open design and names an engineer, fire control, medic, sensor, shield or transporter station or console, or a turret. The modules come from Drydock's game catalog.",
  inputSchema: objectSchema(LIST_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const { slot: given, part } = readInput('list_modules', LIST_FIELDS, input);
    if (part !== undefined && given !== undefined) throw new ToolRefused('list_modules: give a slot or a part, not both');
    if (part !== undefined) {
      const d = s.requireDoc('list_modules').design;
      const q = qualityFor(s, undefined);
      return listPartModules(d, part, q);
    }
    const sys = moduleSystemOf(given);
    const isDesignSlot = (DESIGN_MODULE_SLOTS as readonly string[]).includes(sys);
    if (isDesignSlot && s.doc !== null) {
      const slot = sys as DesignModuleSlot;
      const d = s.requireDoc('list_modules').design;
      const q = qualityFor(s, undefined);
      const now = fitted(d, slot);
      const lines = [`The ${slot} modules, at Q${q}:`];
      for (const m of modulesFor(slot)) {
        if (m.cid === now) {
          lines.push(`- ${m.name} (${m.cid}): fitted now.`);
          continue;
        }
        let changes: string[];
        try {
          changes = changedLines(d, applyEdit(d, setModule(slot, m.cid)).design, q);
        } catch (e) {
          lines.push(`- ${m.name} (${m.cid}): can't be fitted (${e instanceof Error ? e.message : String(e)})`);
          continue;
        }
        const shown = changes.slice(0, 4);
        lines.push(`- ${m.name} (${m.cid}): ${shown.length ? shown.join('; ') : 'the report reads the same'}${changes.length > 4 ? `; and ${changes.length - 4} more lines` : ''}.`);
      }
      if (now !== null && !modulesFor(slot).some((m) => m.cid === now)) lines.push(`Fitted now: ${moduleInfo(now)?.name ?? `module ${now}`}, which isn't one of these.`);
      return { text: lines.join('\n') };
    }
    const mods = modulesForSystem(sys);
    const lines = [`The ${sys} modules (catalog):`, ...(mods.length ? mods.map(catalogModuleLine) : ['None.'])];
    return { text: lines.join('\n') };
  },
};

const SWAP_FIELDS = {
  slot: SLOT_FIELD,
  part: PART_FIELD,
  module: { type: 'string', required: true, description: "the module: its name as list_modules gives it ('Fusion Reactor'), or its id ('77')", schema: { anyOf: [{ type: 'string' }, { type: 'integer' }] } },
  dry_run: { type: 'boolean', description: 'true: say what would change, and change nothing' },
} as const;

/** The module asked for, by name or id, among a slot's; refused, listing the slot's, when it is none of them. */
function moduleOf(slot: DesignModuleSlot, given: unknown): number {
  const fits = modulesFor(slot);
  const asText = String(given).trim();
  if (/^\d+$/.test(asText)) return Number(asText);
  const m = fits.find((x) => x.name.toLowerCase() === asText.toLowerCase());
  if (m) return m.cid;
  throw new ToolRefused(`swap_module: there is no ${slot} module named ${JSON.stringify(asText)}; they are ${fits.map((x) => `${x.name} (${x.cid})`).join(', ')}. Nothing was changed.`);
}

/** The problems that start and clear between two problem lists, a line each. */
function problemLines(before: readonly Problem[], after: readonly Problem[]): string[] {
  const delta = checkDelta(before, after);
  return [...delta.added.map((p) => `Starts: ${p.title}`), ...delta.resolved.map((p) => `Clears: ${p.title}`)];
}

/** The module asked for by name or id among a part's, refused with the ones that fit. */
function partFitOf(pm: PartModule, given: unknown): number {
  const asText = String(given).trim();
  if (/^\d+$/.test(asText)) return Number(asText);
  const m = pm.fits.find((x) => x.name.toLowerCase() === asText.toLowerCase());
  if (m) return m.cid;
  throw new ToolRefused(`swap_module: part ${pm.part} has no module named ${JSON.stringify(asText)}; its modules are ${pm.fits.map((x) => `${x.name} (${x.cid})`).join(', ')}. Nothing was changed.`);
}

/** swap_module with a part: setPartModule, one undo step; a dry run says what would change and changes nothing. */
async function swapPartModule(s: Session, id: number, given: unknown, dry: boolean): Promise<ToolResult> {
  const d = s.requireDoc('swap_module').design;
  const pm = partModuleOf('swap_module', d, id);
  const cid = partFitOf(pm, given);
  const q = qualityFor(s, undefined);
  let after: Design;
  try {
    after = applyEdit(d, setPartModule(id, cid)).design;
  } catch (e) {
    throw new ToolRefused(`swap_module: ${e instanceof Error ? e.message : String(e)}`);
  }
  const name = moduleInfo(cid)?.name ?? String(cid);
  const lines = changedLines(d, after, q);
  const said = [`Report lines at Q${q}: ${lines.length ? '' : 'none change.'}`.trimEnd(), ...lines.map((l) => `  ${l}`)];
  const note = notCounted(pm);
  if (dry) {
    if (after === d) return { text: `${name} is fitted already; nothing would change.` };
    const problems = problemLines((await s.checkNow()).problems, (await s.checkTrial(after)).problems);
    return { text: [`Dry run, nothing is changed. Swapping the module of part ${id}${titleOf(d, id)} to ${name} would give:`, ...said, ...(problems.length ? problems : ['No check starts or clears.']), ...(note ? [note] : [])].join('\n') };
  }
  const r = await s.edit(`swap the module of part ${id}`, [setPartModule(id, cid)]);
  return { ...r, text: [r.text.split('\n')[0]!, ...said, ...(note ? [note] : []), ...r.text.split('\n').slice(1)].join('\n') };
}

const swapModuleTool: ToolDef = {
  name: 'swap_module',
  description:
    "Swaps the module in one of the ship's six design-level slots, or with part that of a station, console or turret, for another of its system, by name or id (list_modules lists them). Volumes and every other setting stay. Answers with the report lines that change at the chosen quality and the check problems that start or clear. dry_run: true says the same and changes nothing.",
  more:
    "The slots: cnc, hull, lifeSupport, maneuverDrive, powerPlant, capacitor. A module of another system is refused, listing the ones that fit. With part: an engineer, fire control, medic, sensor, shield or transporter station or console, or a turret; its shape, place, effect, operator and ties stay. dry_run tells of the system checks and the report lines, not of design notes. Several parts in one undo step: apply_edits with one setPartModule(id, cid) edit for each part. A second shield or sensor station's module changes nothing yet, since the ship uses the first one's, and the answer says so.",
  inputSchema: objectSchema(SWAP_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    if (input === null || typeof input !== 'object' || Array.isArray(input)) throw new ToolRefused('swap_module: the input must be an object');
    const { module: given, ...rest } = input as Record<string, unknown>;
    if (given === undefined || given === null || given === '') throw new ToolRefused(`swap_module: module is needed (${SWAP_FIELDS.module.description})`);
    if (typeof given !== 'string' && !Number.isInteger(given)) throw new ToolRefused('swap_module: module must be a name or a whole number id');
    const { slot: slotGiven, part, dry_run } = readInput('swap_module', { slot: SLOT_FIELD, part: PART_FIELD, dry_run: SWAP_FIELDS.dry_run }, rest);
    if (part !== undefined && slotGiven !== undefined) throw new ToolRefused('swap_module: give a slot or a part, not both');
    if (part !== undefined) return swapPartModule(s, part, given, dry_run === true);
    const slot = slotOf('swap_module', slotGiven);
    const d = s.requireDoc('swap_module').design;
    const cid = moduleOf(slot, given);
    const q = qualityFor(s, undefined);
    let after: Design;
    try {
      after = applyEdit(d, setModule(slot, cid)).design;
    } catch (e) {
      throw new ToolRefused(`swap_module: ${e instanceof Error ? e.message : String(e)}`);
    }
    const name = moduleInfo(cid)?.name ?? String(cid);
    const lines = changedLines(d, after, q);
    const said = [`Report lines at Q${q}: ${lines.length ? '' : 'none change.'}`.trimEnd(), ...lines.map((l) => `  ${l}`)];
    if (dry_run) {
      // A module swap changes no part, so the checks it can start or clear are the system checks (systemChecks), with
      // the hold note as the app's preview and the part path give it.
      const problems = problemLines(systemChecks(d, { hold: true }), systemChecks(after, { hold: true }));
      const head = after === d ? `${name} is fitted already; nothing would change.` : `Dry run: swapping the ${slot} module to ${name} changes nothing yet. It would give:`;
      return { text: [head, ...(after === d ? [] : [...said, ...(problems.length ? problems : ['No system check starts or clears.']), 'The dry run compares the system checks only; the swap itself reports design notes too.'])].join('\n') };
    }
    const r = await s.edit(`swap ${slot} module`, [setModule(slot, cid)]);
    return { ...r, text: [r.text.split('\n')[0]!, ...said, ...r.text.split('\n').slice(1)].join('\n') };
  },
};

// ------------------------------------------------------------------ crew_roles

const JOB_WORDS: Readonly<Record<CrewJob, string>> = {
  navigator: 'Navigator', helm: 'Helm', engineer: 'Engineer', command: 'Command', fireControl: 'Fire control', shields: 'Shields', sensors: 'Sensors',
  transporter: 'Transporter', medic: 'Medic', powerRelay: 'Power relay', turret: 'Turret',
};
const JOB_PART: Readonly<Record<string, string>> = { navigator: 'a Navigator Station', helm: 'a Helm Station', engineer: 'an Engineer Station' };
const NEED_WORDS = { module: 'a transporter module', pads: 'transporter pads', sensors: 'a sensor station with a module', operator: 'a reachable station' } as const;

/** The Crew section as short text: the two summary lines, a row for each job, the bays, the transporter, berths, life support and doors. */
export function crewText(r: CrewRoles): string {
  const out: string[] = [];
  out.push(r.missing.length ? `Flies itself: no. No station for ${r.missing.map((j) => JOB_WORDS[j].toLowerCase()).join(', ')}; add ${r.missing.map((j) => JOB_PART[j]).join(', ')}.` : r.fliesItself ? 'Flies itself: yes. Navigator, helm and engineer stations all have crew who can reach them.' : 'Flies itself: no. Every flight job has a station, but crew can not reach all of them: walk paths or a berth within reach of the station are missing.');
  out.push(r.officer.ready ? `Officer: ready (${r.officer.berths} officer berth${r.officer.berths === 1 ? '' : 's'}, ${r.officer.seats} command seat${r.officer.seats === 1 ? '' : 's'}).` : `Officer: optional, none yet. An officer runs the order queue and needs an officer berth and a command seat; you have ${r.officer.berths} berth${r.officer.berths === 1 ? '' : 's'} and ${r.officer.seats} seat${r.officer.seats === 1 ? '' : 's'}.`);
  out.push('Stations:');
  if (!r.rows.length) out.push('  none');
  for (const row of r.rows) {
    const module = row.module === null ? '' : `, module ${row.module === 0 ? 'none' : (moduleInfo(row.module)?.name ?? row.module)}`;
    out.push(`  ${JOB_WORDS[row.job]}: part ${row.part}, ${row.name}${row.room ? ` in ${row.room}` : ''}${module}${row.problems.length ? `; problems: ${row.problems.join(', ')}` : ''}`);
  }
  out.push(`Bays crewed: ${r.bays.crewed} of ${r.bays.of}.`);
  if (r.transporter) out.push(`Transporter: ${r.transporter.pads} pads, range ${r.transporter.rangeM.toLocaleString('en-US')} m${r.transporter.needs.length ? `; it needs ${r.transporter.needs.map((n) => NEED_WORDS[n]).join(', ')}` : ''}.`);
  const b = r.berths;
  out.push(`Berths: captain ${b.captain}, officer ${b.officer}, crew ${b.crew}, passenger ${b.passenger}, troop ${b.troop}, cryo ${b.cryo}.`);
  out.push(r.lifeSupportFor === null ? "Life support: Drydock has no figures for this module." : `Life support keeps ${r.lifeSupportFor} people.`);
  if (r.doors.length) {
    const kinds = (r.doors.filter((x) => x.hull).length ? [`${r.doors.filter((x) => x.hull).length} hull`] : []).concat(r.doors.filter((x) => x.remoteShip || x.remoteVehicle).length ? [`${r.doors.filter((x) => x.remoteShip || x.remoteVehicle).length} remote`] : [], r.doors.filter((x) => x.stop !== null).length ? [`${r.doors.filter((x) => x.stop !== null).length} lift`] : [], r.doors.filter((x) => x.launcher).length ? [`${r.doors.filter((x) => x.launcher).length} launcher`] : []);
    out.push(`Doors: ${r.doors.length}${kinds.length ? ` (${kinds.join(', ')})` : ''}.`);
  }
  return out.join('\n');
}

const crewRolesTool: ToolDef = {
  name: 'crew_roles',
  description:
    "Who crews the open design: whether it flies itself, whether an officer can run its orders, what each station, console and turret does, the bays crewed, the transporter, the berths, how many people the life support keeps, and what the ship's systems make of each door. A missing flight job names the station to add. Changes nothing.",
  more:
    "It flies itself with navigator, helm and engineer stations that crew can reach. An officer needs an officer berth and a command seat. Worked out at the design's chosen quality.",
  inputSchema: objectSchema({}),
  async handler(s, input): Promise<ToolResult> {
    readInput('crew_roles', {}, input);
    const doc = s.requireDoc('crew_roles');
    const r = crewRoles(doc.design, { quality: qualityOf(doc.companion) });
    if (r === null) throw new ToolRefused("crew_roles: this design's properties can't be read, so there are no crew roles to show");
    return { text: crewText(r) };
  },
};

// ------------------------------------------------------------------ volume_suggestions, finalize_design

/** Which estimate sets the hull volume, in words, as HullVolume picks it. */
const ESTIMATE_WORDS = { outlines: 'the summed outlines of the hull parts', grid: 'the grid corners', box: 'the box round the hulls' } as const;

/** Where a box sits: the grid corners it spans, in meters. */
const placeWords = (x: HullSuggestion): string => `over the grid corners from (${x.from.join(', ')}) to (${x.to.join(', ')}) m`;

/**
 * A suggestion in a line: "core@-3,2,1..4,6,3: a hidden core box inside Hull part 3, over the grid corners from
 * (-3, 2, 1) to (4, 6, 3) m, +1,485 m³". A stacked box says why it gains: the estimate that sets the volume counts the
 * same space twice.
 */
export const suggestionLine = (x: HullSuggestion): string =>
  x.kind === 'core'
    ? `${x.id}: a hidden core box inside Hull part ${x.near}, ${placeWords(x)}, +${num(x.gain)} ${M3}`
    : `${x.id}: a box stacked inside Hull part ${x.near}, ${placeWords(x)}, +${num(x.gain)} ${M3}. It gains because ${ESTIMATE_WORDS[x.by]}, which set${x.by === 'box' ? 's' : ''} the hull volume, count${x.by === 'box' ? 's' : ''} the same space twice`;

/** An accepted box in the final copy's answer: where it sits and what it gained. */
export const addedLine = (x: HullSuggestion): string =>
  `Added ${x.id}: ${x.kind === 'core' ? 'a hidden core box' : 'a stacked box'} inside Hull part ${x.near}, ${placeWords(x)}; it gained ${num(x.gain)} ${M3} measured alone.`;

/** The offset as words, in meters. */
const metres = (t: readonly number[]): string => t.map((v) => (v / 3.28083989501312).toFixed(3)).join(', ');

const volumeSuggestionsTool: ToolDef = {
  name: 'volume_suggestions',
  description:
    "What finalize_design would do to raise the open design's hull volume, and changes nothing: the off-grid offset it moves the copy by (under a meter on each axis), and the closed Hull boxes it can add, by id: hidden core boxes inside a skin of thin hull parts, and stacked parts, which gain only because the game counts the same space twice. Each with where it sits and its gain measured; an id names the grid corners its box spans. Pass the ids you want to finalize_design's accept.",
  inputSchema: objectSchema({}),
  async handler(s, input): Promise<ToolResult> {
    readInput('volume_suggestions', {}, input);
    const d = s.requireDoc('volume_suggestions').design;
    const v = volumeSuggestions(d);
    const lines: string[] = [];
    const now = hullVolume(d);
    lines.push(`Hull volume now: ${now === null ? 'not measured' : `${num(now)} ${M3}`}.`);
    if (v.offset.found) lines.push(`Offset: ${metres(v.offset.found.offsetFt)} m, +${num(v.offset.found.gain)} ${M3} (${v.offset.counts} grid counts).`);
    else lines.push(`No offset: ${v.offset.why ?? 'none gains.'}`);
    if (v.suggestions.length) lines.push('Boxes to accept, after the offset:', ...v.suggestions.map((x) => `- ${suggestionLine(x)}`));
    else lines.push('No boxes to suggest.');
    lines.push(...v.notes);
    return { text: lines.join('\n') };
  },
};

/** The final copies each session wrote, by path, with the hash of what it wrote. */
const written = new WeakMap<Session, Map<string, string>>();

/** Whether `path` names a final copy: a file ending in .final.SoH, in any case. */
export function isFinalCopy(path: string): boolean {
  return /\.final\.soh$/i.test(basename(path));
}

/** Where the final copy of the design file at `path` goes: Name.final.SoH beside it. */
export function finalPathOf(path: string): string {
  const name = basename(path).replace(/\.soh$/i, '');
  return join(dirname(path), `${name}.final.SoH`);
}

/** Runs the pass to its end. */
function finish(gen: Generator<unknown, FinalizeResult>): FinalizeResult {
  for (;;) {
    const r = gen.next();
    if (r.done) return r.value;
  }
}

const FINALIZE_FIELDS = {
  accept: { type: 'array', items: { type: 'string' }, description: 'the ids from volume_suggestions to add, as it gives them, like ["core@-3,2,1..4,6,3"]; none when left out. An id names where its box sits, so after an edit an id that no longer fits is refused' },
  replace: { type: 'boolean', description: 'true to write over a .final.SoH this session did not write, or one changed since' },
} as const;

const finalizeDesignTool: ToolDef = {
  name: 'finalize_design',
  description:
    "Makes the final copy of the open design, the file that goes into the game, as Name.final.SoH beside the design's file; the design itself stays as it is. It commits the paint, adds the boxes in accept (ids from volume_suggestions), stores the measured hull volume and runs every check on the copy. Refused, writing nothing, when a check refuses Finalize (the answer lists them), when the design has unsaved changes (save_design first) or was opened from a final copy.",
  more:
    "The copy also gets the off-grid offset, and the volume gained goes into the framework. An accepted id that is not offered is refused. The answer says where each added box sits, what it gained, and for a refusal the step that brought the problem. No companion file is written beside the copy. A .final.SoH this session didn't write is kept unless replace is true. Near the game's compressed-size limit it writes and says so.",
  inputSchema: objectSchema(FINALIZE_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const { accept, replace } = readInput('finalize_design', FINALIZE_FIELDS, input);
    if (accept && !accept.every((x): x is string => typeof x === 'string')) throw new ToolRefused('finalize_design: accept is a list of suggestion ids as volume_suggestions gives them, like ["core@-3,2,1..4,6,3"]');
    const doc = s.requireDoc('finalize_design');
    if (s.path === null) throw new ToolRefused('finalize_design: the design has no file yet. Save it with save_design first; the final copy goes beside it.');
    if (isFinalCopy(s.path)) {
      throw new ToolRefused(`finalize_design: ${basename(s.path)} is a final copy already, so it isn't finalized again. Open the design it was made from and finalize that one. Nothing was written.`);
    }
    if (s.unsaved) throw new ToolRefused('finalize_design: the design has unsaved changes. Save them with save_design first, so the final copy matches the saved design.');
    const target = finalPathOf(s.path);
    s.files.check(target);
    let r: FinalizeResult;
    try {
      r = finish(finalizeCopy(doc.design, doc.companion as never, accept ? { accept: accept as string[] } : {}));
    } catch (e) {
      throw new ToolRefused(`finalize_design: ${e instanceof Error ? e.message : String(e)}`);
    }
    if (r.refusals.length) {
      const where = r.refusedAt === 'design' ? 'The design itself' : `The copy, after the ${r.refusedAt} step,`;
      const list = r.refusals.map((p) => `- ${p.title} ${p.detail} ${p.fix}`.trim());
      throw new ToolRefused([`finalize_design: ${where} is refused by Finalize. Nothing was written.`, ...list].join('\n'));
    }
    const bytes = saveDesign(r.design);
    const ours = written.get(s) ?? new Map<string, string>();
    if (!replace) {
      let there: Uint8Array | null = null;
      try {
        there = await s.files.read(target);
      } catch (e) {
        if (!(e instanceof FileRefused && e.missing)) throw new ToolRefused(`finalize_design: ${target} couldn't be read to see whose it is (${e instanceof Error ? e.message : String(e)}), so it was left as it is. Nothing was written.`);
      }
      if (there !== null && ours.get(target) !== hashOf(there)) {
        throw new ToolRefused(`finalize_design: ${target} is there already and this session didn't write it, or it changed since. It was left as it is. Call again with replace: true to write over it. Nothing was written.`);
      }
    }
    try {
      await s.files.write(target, bytes, { whole: true });
    } catch (e) {
      throw new ToolRefused(`finalize_design: ${target} couldn't be written (${e instanceof Error ? e.message : String(e)}). Any file there before is as it was.`);
    }
    ours.set(target, hashOf(bytes));
    written.set(s, ours);
    const lines = [`Wrote ${target} (${num(bytes.length)} bytes). The design itself is unchanged.`];
    lines.push(`Hull volume: ${num(r.volume.before)} to ${num(r.volume.after)} ${M3}; framework ${num(r.framework.before)} to ${num(r.framework.after)} ${M3}.`);
    if (r.offset) lines.push(`Moved by ${metres(r.offset.offsetFt)} m, +${num(r.offset.gain)} ${M3}.`);
    for (const id of r.accepted) lines.push(addedLine(r.suggestions.find((y) => y.id === id)!));
    if (r.nearLimit) lines.push(`${r.nearLimit.title} ${r.nearLimit.detail}`);
    lines.push(...r.notes);
    return { text: lines.join('\n') };
  },
};

/** The Systems tools. */
export const systemsTools: readonly ToolDef[] = Object.freeze([systemsReportTool, setQualityWithGap, setVolumesTool, listModulesTool, swapModuleTool, crewRolesTool, volumeSuggestionsTool, finalizeDesignTool]);

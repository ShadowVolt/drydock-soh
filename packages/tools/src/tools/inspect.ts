// SPDX-License-Identifier: MIT
// The tools that look at the open design without changing it: a summary, the parts, measurements, the fit of the interior,
// the check and its problems, and the part types. Every figure comes from the core api; this file only chooses what to say
// and keeps it short enough to read (the summary fits in 4,000 characters whatever the design's size).
import {
  allocatedTotal, allocations, BIT_HIDE, BIT_LOCK, CLEARANCES, designProperties, drawingOf, qualityOf, explainProblem, fitReport, gearProblems, INTERIOR_CHECKS, measureDesign, PART_REFERENCE, partName, partPlaces,
  partReference, partsOnSlots, partTypeName, problemCauses, problemKey, REPAIRS, slotsOfPart,
  unanswered, type Companion, type Design, type PartReference, type Problem, type ProblemCause, type ProblemCauses, type ProblemWeight, type Vec3,
} from '@drydock-soh/core/api';
import { HIDDEN, LOCKED, questions, type PartFacts } from '../questions';
import { listFacesTool } from './faces';
import { byRoom } from './rooms';
import { calledOf, pairOf, problemsOf, roomsOf } from './room-tool';
import { liveSymmetryFeet, type Session } from '../session';
import { thingWords } from './things';
import { firingWords } from './uses';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';
import { shipFilledLines } from '../filled-cuts';
import { shipJoinLines } from '../join-words';
import { APART_SCHEMA, apartLines } from './part-distances';

// ------------------------------------------------------------------ small formatting helpers

const plural = (n: number, one: string, many = `${one}s`): string => `${n} ${n === 1 ? one : many}`;
/** A number to two decimals with no trailing zeros, and thousands grouped when it is large. */
const num = (x: number): string => {
  const r = Math.round(x * 100) / 100;
  return Math.abs(r) >= 10000 ? Math.round(r).toLocaleString('en-US') : String(r === 0 ? 0 : r);
};
const point = (p: readonly number[]): string => `(${p.map(num).join(', ')})`;
const clip = (s: string, n: number): string => (s.length > n ? `${s.slice(0, n - 1)}…` : s);
const ids = (list: readonly number[]): string => list.join(', ');

/** The design's own text for a part type: its name, as the game's reference gives it. */
const typeName = (t: number): string => partTypeName(t);

/** What a design's builder wrote of it, on one line and cut to `n` characters; null when nothing. It is the file's text, so it is quoted. */
export function describedAs(d: Design, n: number): string | null {
  if (d.designType !== 1) return null;
  const text = designProperties(d).description.replace(/\s+/g, ' ').trim();
  return text === '' ? null : JSON.stringify(clip(text, n));
}

interface Bounds {
  min: Vec3;
  max: Vec3;
}

const sizeOf = (b: Bounds): Vec3 => [b.max[0] - b.min[0], b.max[1] - b.min[1], b.max[2] - b.min[2]];
const sizeText = (b: Bounds): string => `${sizeOf(b).map(num).join(' x ')} ft`;

/** Part `id` of the design, or a refusal naming `tool`. */
function partOrRefuse(tool: string, d: Design, id: number): PartFacts {
  const p = questions.part(d, id);
  if (!p) throw new ToolRefused(`${tool}: the design has no part ${id}; list_parts shows the ids`);
  return p;
}

/** A part type given as a name ('Room') or a number (5 or '5'), as its number. */
function typeOf(tool: string, given: string): number {
  try {
    return partReference(/^\d+$/.test(given) ? Number(given) : given).type;
  } catch (e) {
    throw new ToolRefused(`${tool}: ${(e as Error).message}; list_part_types shows them`);
  }
}

const bySeverity = (ps: readonly Problem[]) => ({
  errors: ps.filter((p) => p.severity === 'error').length,
  warnings: ps.filter((p) => p.severity === 'warning').length,
  notes: ps.filter((p) => p.severity === 'note').length,
});
const severityLine = (ps: readonly Problem[]): string => {
  const c = bySeverity(ps);
  return `${plural(c.errors, 'error')}, ${plural(c.warnings, 'warning')}, ${plural(c.notes, 'note')}`;
};

// ------------------------------------------------------------------ get_design_summary

const getDesignSummary: ToolDef = {
  name: 'get_design_summary',
  description:
    'A short summary of the open design: its kind, description, hull size, rooms, stations and berths, mass and performance, and the check problems by severity. ' +
    'Read it first; list_parts, check and check_rooms_in_hull give the detail. It stays under 4,000 characters whatever the design\'s size.',
  inputSchema: objectSchema({}),
  async handler(s: Session, input): Promise<ToolResult> {
    readInput('get_design_summary', {}, input);
    const doc = s.requireDoc('get_design_summary');
    const d = doc.design;
    // Of the ship as it is now, whatever the user opens while the check runs.
    const file = `File: ${s.shipPath ?? 'none yet'}${s.unsaved ? ', unsaved changes' : ''}`;
    // The same problems check lists: the session's check (allChecks), with the operator notes.
    const result = await s.checkNow();
    const r = result.report;
    const c = result.calculated;
    const lines: string[] = [];
    const parts = questions.partTable(d);
    lines.push(file);
    lines.push(`Project folder: ${s.projectRoot ?? 'none'}`);
    lines.push(`${d.name ? clip(d.name, 80) : 'Unnamed design'}: ${d.designType === 1 ? 'spacecraft' : 'design'}, ${plural(parts.id.length, 'part')}.`);

    const of = d.designType === 1 && r ? designProperties(d) : null;
    if (of) {
      const turned = of.structure === 'Station' ? `, orbit orientation ${of.orbitOrientation ?? 'not stored'}` : `, landing orientation ${of.landingOrientation ?? 'not stored'}`;
      lines.push(`Kind: ${of.structure}, streamlining ${of.streamlining}${turned} (set_design_properties).${r!.architectName ? ` Architect: ${clip(r!.architectName, 60)}.` : ''}`);
      const said = describedAs(d, 600);
      lines.push(said === null ? 'Description: none.' : `Description, in its builder's words: ${said}`);
    }

    // Counts by part type, the commonest first.
    const counts = new Map<number, number>();
    for (const t of Array.from(parts.type)) counts.set(t, (counts.get(t) ?? 0) + 1);
    const rooms = Array.from(parts.type).filter((t) => typeName(t) === 'Room').length;
    const ranked = [...counts].sort((a, b) => b[1] - a[1] || a[0] - b[0]);
    lines.push(`Parts by type: ${ranked.slice(0, 10).map(([t, n]) => `${typeName(t)} ${n}`).join(', ')}${ranked.length > 10 ? `, and ${ranked.length - 10} more types` : ''}.`);

    if (r) {
      lines.push(
        r.hullExtents
          ? `Hull: ${sizeText(r.hullExtents)}${r.modelExtents ? `; the whole model is ${sizeText(r.modelExtents)}` : ''}.`
          : `Hull: none yet (no Hull parts).${r.modelExtents ? ` The model is ${sizeText(r.modelExtents)}.` : ''}`,
      );
      if (r.hullVolume > 0) lines.push(`Hull volume: ${num(r.hullVolume)} m3.`);
      // The systems lines: the chosen quality, Min Quality, and the volumes against the hull volume.
      const total = allocatedTotal(allocations(d));
      const over = r.hullVolume > 0 && total > r.hullVolume ? `, ${num(total - r.hullVolume)} m3 over the hull volume` : '';
      lines.push(`Systems: numbers at the chosen quality Q${qualityOf(doc.companion)}; Min Quality ${r.quality}; volumes allocated ${num(total)} m3${over}. systems_report gives the full report.`);
      lines.push(`Rooms: ${rooms}.`);
      const command = Object.keys(r.commandStations).length;
      const crew = Object.keys(r.crewStations).length;
      const designer = Object.keys(r.designerStations).length;
      lines.push(
        `Stations: ${command + crew + designer} (command ${command}, crew ${crew}, designer ${designer}); transporters ${Object.keys(r.transporters).length}; lifts ${Object.keys(r.lifts).length}.`,
      );
      const berths = r.captBerths + r.crewBerths + r.officerBerths + r.passengerBerths + r.troopBerths;
      lines.push(
        `Berths: ${berths} (captain ${r.captBerths}, officer ${r.officerBerths}, crew ${r.crewBerths}, passenger ${r.passengerBerths}, troop ${r.troopBerths}).`,
      );
      lines.push(`Triangles: ${r.triangleCount.toLocaleString('en-US')}; faces ${r.faceCount.toLocaleString('en-US')}.`);
    } else {
      lines.push(`Rooms: ${rooms}.`);
    }
    if (c) {
      lines.push(
        `Mass: ${num(c.massKg / 1000)} t (hull ${num(c.massHullKg / 1000)}, equipment ${num(c.massEquipmentKg / 1000)}, fuel ${num(c.massFuelKg / 1000)}).`,
      );
      lines.push(
        `Acceleration ${num(c.acceleration)} ft/s2 (vertical ${num(c.accelerationVert)}); turn rate ${num(c.turnRate)}; fuel capacity ${c.fuelCapacity.toLocaleString('en-US')}; hold capacity ${c.holdCapacity.toLocaleString('en-US')}.`,
      );
      if (c.lifeSupportNeeded > 0) lines.push(`Life support is short by ${num(c.lifeSupportNeeded)} m3.`);
    }

    const blocking = result.problems.filter((p) => p.blocksFinalize);
    lines.push(`Problems: ${severityLine(result.problems)}; ${blocking.length} block Finalize.`);
    if (blocking.length) {
      const byId = new Map<string, number>();
      for (const p of blocking) byId.set(p.id, (byId.get(p.id) ?? 0) + 1);
      const shown = [...byId].slice(0, 12).map(([id, n]) => (n > 1 ? `${id} x${n}` : id));
      lines.push(`Blocking: ${shown.join(', ')}${byId.size > 12 ? `, and ${byId.size - 12} more` : ''}.`);
    }
    if (!result.complete) lines.push(`${plural(result.notCheckable.length, 'check')} could not run on this design.`);
    lines.push('check tells what causes them; check_rooms_in_hull says how the interior sits in the hull.');
    return { text: lines.join('\n') };
  },
};

// ------------------------------------------------------------------ list_parts, get_part, measure

const LIST_FIELDS = {
  type: { type: 'string', description: "only parts of this type, by name ('Room') or number ('5')" },
  group: { type: 'string', description: "only parts in this group (a room's name groups its room, void and fittings)" },
  offset: { type: 'integer', description: 'how many matching parts to skip; 0 when left out' },
  limit: { type: 'integer', description: 'how many to list, at most 500; 100 when left out' },
  material: { type: 'integer', description: 'only parts with a face on this palette slot, 0 to 14 (every state of a door, gear or lift counted)' },
  like_part: { type: 'integer', description: "only parts sharing a palette slot with this part (it is listed too); not with material" },
  hidden: { type: 'boolean', description: "true: only the parts hidden with the game's designer flag (hide_or_lock_parts); false: only those shown" },
  locked: { type: 'boolean', description: "true: only the locked parts; false: only those not locked" },
} as const;

const listParts: ToolDef = {
  name: 'list_parts',
  description:
    "Lists the open design's parts, one per line: id, its name in quotes when it has one (name_part), type, group, count of faces (as list_faces has them) and of triangles, then what it is a piece of or comes with (panel lines, a station's set, the user's own group), and ', hidden' or ', locked' at the end for the game's designer flags (hide_or_lock_parts). Long lists are paged: the result says the offset for the next page.",
  more: "Filter by type, group, palette slot (material), the slots another part uses (like_part), hidden or locked.",
  inputSchema: objectSchema(LIST_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const { type, group, offset = 0, limit = 100, material, like_part, hidden, locked } = readInput('list_parts', LIST_FIELDS, input);
    const doc = s.requireDoc('list_parts');
    const d = doc.design;
    if (offset < 0 || limit < 1 || limit > 500) throw new ToolRefused('list_parts: offset must be 0 or more, and limit from 1 to 500');
    if (material !== undefined && like_part !== undefined) throw new ToolRefused('list_parts: give material or like_part, not both');
    if (material !== undefined && (material < 0 || material > 14)) throw new ToolRefused('list_parts: material is a palette slot, 0 to 14');
    if (like_part !== undefined) partOrRefuse('list_parts', d, like_part);
    const wantType = type === undefined ? null : typeOf('list_parts', type);
    // By material: the parts with a face on the slot, or on any slot the other part's faces show.
    const onSlots =
      material !== undefined ? new Set(partsOnSlots(d, [material]))
      : like_part !== undefined ? new Set(partsOnSlots(d, slotsOfPart(d, like_part)))
      : null;
    const t = questions.partTable(d);
    const parts = Array.from(t.id, (id, i) => ({
      id, type: t.type[i]!, group: t.group[i] ? t.groups[t.group[i]! - 1]! : '', faces: t.faces[i]!, triangles: t.triangles[i]!, hidden: (t.flags[i]! & HIDDEN) !== 0, locked: (t.flags[i]! & LOCKED) !== 0,
    }));
    const matching = parts.filter((p) => (wantType === null || p.type === wantType) && (group === undefined || p.group === group) && (onSlots === null || onSlots.has(p.id))
      && (hidden === undefined || p.hidden === hidden) && (locked === undefined || p.locked === locked));
    const page = matching.slice(offset, offset + limit);
    const what = [
      material === undefined ? '' : ` on slot ${material}`,
      like_part === undefined ? '' : ` sharing a material with part ${like_part}`,
      wantType === null ? '' : ` of type ${typeName(wantType)}`, group === undefined ? '' : ` in group "${group}"`,
      hidden === undefined ? '' : hidden ? ', hidden' : ', not hidden', locked === undefined ? '' : locked ? ', locked' : ', not locked',
    ].join('');
    const head =
      matching.length > page.length || offset > 0
        ? `${plural(matching.length, 'part')}${what}, showing ${page.length} of ${matching.length} from offset ${offset}.${offset + page.length < matching.length ? ` Call again with offset ${offset + page.length} for the next.` : ''}`
        : `${plural(matching.length, 'part')}${what}.`;
    const thing = thingWords(d, doc.companion);
    const rows = page.map((p) => {
      const name = partName(doc.companion, p.id);
      const of = thing(p.id);
      const flags = `${p.hidden ? ', hidden' : ''}${p.locked ? ', locked' : ''}`;
      // Faces as the user picks them, as get_part and list_faces count them.
      const t = p.faces ? questions.topology(d, p.id, null) : null;
      const faces = t ? new Set(t.face).size : p.faces;
      return `${p.id}${name === null ? '' : ` ${JSON.stringify(name)}`} ${typeName(p.type)}${p.group ? ` [${p.group}]` : ''}${p.faces ? `, ${plural(faces, 'face')}, ${plural(p.triangles, 'triangle')}` : ''}${of ? `, ${of}` : ''}${flags}`;
    });
    return { text: [head, ...rows].join('\n') };
  },
};

/** A part's place as the user's part list words it: its room, and its side and length on the ship; '' when the core can't say. */
function whereWords(d: Design, c: Companion, id: number): string {
  try {
    const at = partPlaces(d, c).find((p) => p[0] === id);
    if (!at) return '';
    const [, room, side, long] = at;
    const place = `${['port', 'center', 'starboard'][side + 1]}, ${['aft', 'middle', 'fore'][long + 1]}`;
    return room === null ? place : `${room} (${place})`;
  } catch {
    return '';
  }
}

const GET_PART_FIELDS = { id: { type: 'integer', required: true, description: "the part's id, as list_parts shows it" } } as const;

const getPartTool: ToolDef = {
  name: 'get_part',
  description:
    "One part in detail: its type, name (name_part), group, architect, whether it is hidden or locked in the designer (hide_or_lock_parts), face and triangle counts, bounds and every setting with its value (a choice shown by name). list_faces lists the faces.",
  inputSchema: objectSchema(GET_PART_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const { id } = readInput('get_part', GET_PART_FIELDS, input);
    const d = s.requireDoc('get_part').design;
    const p = partOrRefuse('get_part', d, id);
    const { faces, triangles, box: b } = questions.shape(d, id);
    const ref = PART_REFERENCE[p.type];
    const lines = [`Part ${p.id}: ${typeName(p.type)} (type ${p.type}${ref ? `, ${ref.family}` : ''})`];
    const name = partName(s.requireDoc('get_part').companion, p.id);
    if (name !== null) lines.push(`Name: ${JSON.stringify(name)}`);
    const where = whereWords(d, s.requireDoc('get_part').companion, id);
    if (where) lines.push(`Where: ${where}`);
    if (p.group) lines.push(`Group: ${p.group}`);
    const of = thingWords(d, s.requireDoc('get_part').companion)(p.id);
    if (of) lines.push(`Belongs: ${of}`);
    if (p.archName) lines.push(`Architect: ${p.archName}`);
    // The hide and lock flags in words when they are the only bits set; any other bit keeps the raw line.
    if (p.bits & ~(BIT_HIDE | BIT_LOCK)) lines.push(`Header bits: ${p.bits}`);
    else {
      if (p.hidden) lines.push('Hidden in the designer');
      if (p.locked) lines.push('Locked in the designer');
    }
    // Faces as the user picks them; the stored ones are what the game has, and a face's number is one of theirs.
    const t = faces ? questions.topology(d, id, null) : null;
    const picks = t ? new Set(t.face).size : faces;
    lines.push(`Faces: ${picks}${picks === faces ? '' : `, of ${faces} stored faces`} (${plural(triangles, 'triangle')})`);
    if (b) lines.push(`Bounds: ${point(b.min)} to ${point(b.max)}, size ${sizeText(b)}`);
    const { specs, values, pads } = questions.settings(d, id);
    if (specs.length) {
      lines.push('Settings:');
      for (const spec of specs) {
        const v = values[spec.name];
        const shown = spec.choices && typeof v === 'number' ? `${spec.choices[v] ?? v} (${v})` : Array.isArray(v) ? point(v) : String(v);
        lines.push(`  ${spec.name}: ${shown}`);
      }
    }
    if (pads.length) lines.push(`Pads: ${pads.map(point).join(', ')}`);
    const fires = firingWords(d as unknown as Design, s.requireDoc('get_part').companion as unknown as Companion, id);
    if (fires) lines.push(fires);
    const companion = s.requireDoc('get_part').companion;
    const draw = drawingOf(companion, id);
    if (draw?.drawing.kind === 'body' && draw.drawing.primitive) {
      const pr = draw.drawing.primitive;
      const details: string[] = [];
      if (pr.sizeFt) details.push(`size ${pr.sizeFt.map(num).join(' x ')} ft`);
      if (pr.radiusFt !== undefined) details.push(`radius ${num(pr.radiusFt)} ft`);
      if (pr.heightFt !== undefined) details.push(`height ${num(pr.heightFt)} ft`);
      if (pr.ringRadiusFt !== undefined) details.push(`ring radius ${num(pr.ringRadiusFt)} ft`);
      if (pr.tubeRadiusFt !== undefined) details.push(`tube radius ${num(pr.tubeRadiusFt)} ft`);
      if (pr.sides !== undefined) details.push(pr.sides === null ? 'smooth' : `${pr.sides} sides`);
      if (pr.slope) details.push(`slope ${pr.slope}`);
      if (pr.axis) details.push(`axis ${pr.axis}`);
      lines.push(`Primitive: ${pr.kind} (parametric)${details.length ? `, ${details.join(', ')}` : ''}`);
    } else if (draw?.drawing.kind === 'form') {
      const f = draw.drawing;
      const flags = [f.half ? 'half' : null, f.smooth ? 'smooth' : null].filter(Boolean);
      lines.push(
        `Loft form: axis ${f.axis}, ${plural(f.sections.length, 'section')}, ${plural(f.corners.length, 'corner')}${flags.length ? `, ${flags.join(', ')}` : ''}, ends ${f.ends}`,
      );
      if (f.holes && f.holes.length) {
        lines.push(`Holes (${f.holes.length}):`);
        for (const h of f.holes) {
          const bits: string[] = [h.mode];
          const thickLabel = h.mode === 'custom' && (f.ends === 'start' || f.ends === 'end') ? 'back wall' : 'thickness';
          bits.push(`${thickLabel} ${num(h.thickness)} ft`);
          if (h.half) bits.push('half');
          if (h.mode === 'custom') {
            if (h.sections) bits.push(plural(h.sections.length, 'section'));
            if (h.corners) bits.push(plural(h.corners.length, 'corner'));
          }
          lines.push(`  ${h.id}: ${bits.join(', ')}`);
        }
      }
    }
    const live = companion.symmetry[String(p.id)];
    if (live) lines.push(`Live symmetry: on (${liveSymmetryFeet(live)}).`);
    return { text: lines.join('\n') };
  },
};

const MEASURE_FIELDS = {
  part: { type: 'integer', description: "a part's id: its bounds and size" },
  from: { type: 'array', items: { type: 'number' }, description: 'a point [x, y, z] in feet; with to, the distance between them' },
  to: { type: 'array', items: { type: 'number' }, description: 'the other point [x, y, z] in feet' },
  corner: { type: 'array', items: { type: 'number' }, description: 'a point [x, y, z] in feet; with from and to, the angle at it between them' },
  at: { type: 'array', items: { type: 'number' }, description: 'a point [x, y, z] in feet: the height above the floor and the ceiling over it, in the rooms' },
  apart: { type: 'object', schema: APART_SCHEMA, description: 'two parts against each other, { parts: [12, 14], at? or from? and to? }: the gap or how deep they lie in each other, and which stands out, where they are nearest, at a point, or along a line' },
} as const;

/** A point given as a list of three numbers, or a refusal naming the field. */
function pointArg(tool: string, field: string, v: unknown[]): Vec3 {
  if (v.length !== 3 || v.some((x) => typeof x !== 'number' || !Number.isFinite(x))) {
    throw new ToolRefused(`${tool}: ${field} must be three numbers, [x, y, z] in feet`);
  }
  return v as unknown as Vec3;
}

const measureTool: ToolDef = {
  name: 'measure',
  description:
    'Measures the open design. With part: that part\'s bounds and size. With from and to: the distance between the points. With from, to and corner: the angle at corner. With at: the height above the floor and the ceiling over a point (z is up, feet). ' +
    'Any of them can be given together; with none, the design\'s bounds. Distances are in feet.',
  inputSchema: objectSchema(MEASURE_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const f = readInput('measure', MEASURE_FIELDS, input);
    const d = s.requireDoc('measure').design;
    if ((f.from === undefined) !== (f.to === undefined)) throw new ToolRefused('measure: give both from and to for a distance, or neither');
    if (f.corner !== undefined && f.from === undefined) throw new ToolRefused('measure: an angle needs from and to as well as the corner');
    const from = f.from && pointArg('measure', 'from', f.from);
    const to = f.to && pointArg('measure', 'to', f.to);
    const corner = f.corner && pointArg('measure', 'corner', f.corner);
    const at = f.at && pointArg('measure', 'at', f.at);
    if (f.part !== undefined) partOrRefuse('measure', d, f.part);
    let m: ReturnType<typeof measureDesign>;
    try {
      m = measureDesign(d, { ...(f.part === undefined ? {} : { part: f.part }), ...(from ? { from, to: to! } : {}), ...(corner ? { corner } : {}), ...(at ? { at } : {}) });
    } catch (e) {
      throw new ToolRefused(`measure: ${(e as Error).message.replace(/^measureDesign: /, '')}`);
    }
    const lines: string[] = [];
    if (f.apart) lines.push(apartLines(s, f.apart));
    if (m.part) {
      const b = m.part.box;
      lines.push(
        b ? `Part ${m.part.id} (${m.part.type}): ${point(b.min)} to ${point(b.max)}, size ${sizeText(b)}, center ${point([0, 1, 2].map((i) => (b.min[i]! + b.max[i]!) / 2))}.` : `Part ${m.part.id} (${m.part.type}) has no faces to measure.`,
      );
    }
    if (m.distance) {
      const v = m.distance;
      lines.push(`Distance ${num(v.ft)} ft from ${point(v.from)} to ${point(v.to)} (x ${num(v.dx)}, y ${num(v.dy)}, z ${num(v.dz)}).`);
    }
    if (m.angle) lines.push(`Angle ${m.angle.deg.toFixed(2)}° at ${point(m.angle.corner)} between ${point(m.distance!.from)} and ${point(m.distance!.to)}.`);
    if (m.at) {
      if (m.at.void === null) lines.push(`At ${point(m.at.point)}: no room, hull or environment void holds this point, so there is no floor or ceiling to measure.`);
      else {
        lines.push(`At ${point(m.at.point)}, inside void part ${m.at.void}:`);
        lines.push(`Height above the floor: ${num(m.at.aboveFloorFt!)} ft`);
        lines.push(`Ceiling above: ${num(m.at.ceilingFt!)} ft`);
      }
    }
    if (m.bounds && !f.apart) {
      // The check report's own bounds rule (designExtents), so no check runs.
      const { hull, model } = m.bounds;
      if (hull) lines.push(`Design bounds, hull: ${point(hull.min)} to ${point(hull.max)}, size ${sizeText(hull)}.`);
      if (model) lines.push(`Design bounds, whole model: ${point(model.min)} to ${point(model.max)}, size ${sizeText(model)}.`);
      if (!lines.length) lines.push('Design bounds: the design has no parts with faces to measure.');
    }
    return { text: lines.join('\n') };
  },
};

// ------------------------------------------------------------------ fit_report

const fitReportTool: ToolDef = {
  name: 'check_rooms_in_hull',
  description:
    'How the interior sits in the hull: each room\'s vertices outside the hull, its headroom, clearances under the builders\' minimums, and the smallest uniform scale-up that clears the headroom and clearance shortfalls. ' +
    'Use it before deciding whether to scale a hull up; the scale grows hull and interior together.',
  inputSchema: objectSchema({}),
  async handler(s: Session, input): Promise<ToolResult> {
    readInput('check_rooms_in_hull', {}, input);
    const d = s.requireDoc('check_rooms_in_hull').design;
    const fit = fitReport(d);
    const lines = [fit.fits ? `The interior fits the hull (${plural(fit.rooms.length, 'room')}).` : 'The interior does not fit the hull.'];
    if (fit.scaleToFit !== null) {
      lines.push(
        fit.scaleToFit > 1
          ? `Scaling the whole ship by ${fit.scaleToFit} clears every headroom and clearance shortfall. It grows hull and interior together, so it does not fix a room outside the hull.`
          : 'No scale-up helps: the only problem is rooms outside the hull, which scaling does not fix.',
      );
    }
    const rows = fit.rooms.map((r) => {
      const bits: string[] = [];
      if (r.outsideHull.length) bits.push(`${plural(r.outsideHull.length, 'vertex', 'vertices')} outside the hull`);
      if (Number.isNaN(r.headroomFt)) bits.push('headroom cannot be measured');
      else bits.push(r.headroomShortFt > 0 ? `headroom ${num(r.headroomFt)} ft, ${num(r.headroomShortFt)} ft under the ${num(CLEARANCES.headroomFt)} ft minimum` : `headroom ${num(r.headroomFt)} ft`);
      for (const t of r.tight) bits.push(t);
      const bad = r.outsideHull.length > 0 || r.headroomShortFt > 0 || r.tight.length > 0;
      return { bad, text: `- ${r.name}: ${bits.join('; ')} (part ${r.roomId})` };
    });
    rows.sort((a, b) => Number(b.bad) - Number(a.bad));
    const CAP = 40;
    lines.push(...rows.slice(0, CAP).map((r) => r.text));
    if (rows.length > CAP) lines.push(`... and ${rows.length - CAP} more rooms, none of them with a problem.`.replace('none of them with a problem', `${rows.slice(CAP).filter((r) => r.bad).length} with a problem`));
    return { text: lines.join('\n') };
  },
};

// ------------------------------------------------------------------ check, explain_problem

const CHECK_FIELDS = {
  details: { type: 'boolean', description: 'true to list every problem by itself, with its number, parts and repair, in place of the causes; so do severity, offset and limit' },
  ignored: { type: 'boolean', description: 'true to list what the user ignores, and nothing else' },
  shape_notes: { type: 'boolean', description: 'true to add the shape faults (the field keeps its old name): faces lit from behind, collapsed and sliver faces, T-junctions, void shells the inside test misreads, ragged seams, thin wedges, flat bands, shading lines, the triangle budget' },
  severity: { type: 'string', description: "only 'error', 'warning' or 'note' problems" },
  offset: { type: 'integer', description: 'how many listed problems to skip; 0 when left out' },
  limit: { type: 'integer', description: 'how many to list, at most 200; 40 when left out' },
} as const;
/** How many lines of problems a check gives unless told otherwise. */
const LISTED = 40;
const SEVERITIES = ['error', 'warning', 'note'];
const SEVERITY_RANK: Readonly<Record<string, number>> = { error: 0, warning: 1, note: 2 };

/** The most rooms check names for what is wrong inside; list_rooms has them all. */
const ROOMS_NAMED = 5;

/**
 * What is wrong inside, for check: how much, then the worst rooms with their first problem. `numberOf` gives
 * a problem's number in this check. Empty when nothing is wrong.
 */
function interiorLines(s: Session, problems: readonly Problem[], numberOf: (p: Problem) => number): string[] {
  if (!problems.length) return [];
  const pair = pairOf(s, 'check');
  const every = roomsOf(pair.design, pair.companion);
  const weight = (l: readonly Problem[]): number => l.reduce((n, p) => n + (p.severity === 'error' ? 100 : p.severity === 'warning' ? 10 : 1), 0);
  const wrong = byRoom(pair, every, problems).map((l, i) => ({ row: every[i]!, l })).filter((x) => x.l.length).sort((a, b) => weight(b.l) - weight(a.l));
  const placed = new Set(wrong.flatMap((x) => x.l));
  const line = (p: Problem): string => `#${numberOf(p)} ${clip(p.title, 160)}`;
  const loose = problems.filter((p) => !placed.has(p));
  return [
    `Inside, which never blocks Finalize: ${severityLine(problems)}${wrong.length ? `, in ${plural(wrong.length, 'room')}` : ''}. list_rooms with a room tells what mends each.`,
    ...wrong.slice(0, ROOMS_NAMED).map(({ row, l }) => {
      const worst = [...l].sort((a, b) => SEVERITY_RANK[a.severity]! - SEVERITY_RANK[b.severity]!)[0]!;
      return `- ${calledOf(row, every)}: ${line(worst)}${l.length > 1 ? ` And ${l.length - 1} more.` : ''}`;
    }),
    ...(wrong.length > ROOMS_NAMED ? [`- ${plural(wrong.length - ROOMS_NAMED, 'more room')}.`] : []),
    ...(loose.length ? [`- In no room: ${line(loose[0]!)}${loose.length > 1 ? ` And ${loose.length - 1} more.` : ''}`] : []),
  ];
}

const WEIGHT_WORDS: Readonly<Record<ProblemWeight, string>> = { stops: 'stops the ship', breaks: 'goes wrong in play', shows: 'only shows', detail: 'a detail' };

/** One cause: its first problem's number and title, how bad, how many more, where, and what mends it. */
function causeLine(c: ProblemCause, problems: readonly Problem[]): string {
  const first = c.problems[0]!;
  const rest = c.problems.length - 1;
  const where = c.rooms.length ? ` In ${c.rooms.slice(0, ROOMS_NAMED).join(', ')}${c.rooms.length > ROOMS_NAMED ? ` and ${c.rooms.length - ROOMS_NAMED} more rooms` : ''}.` : '';
  const mend = c.mend ? ` [${INTERIOR_CHECKS[c.id] ? 'edit' : 'repair'}: ${c.mend.name}${c.mend.all ? '' : ', for part of it'}]` : '';
  return `- #${first + 1} ${c.id} (${WEIGHT_WORDS[c.weight]}): ${clip(problems[first]!.title, 160)}${rest ? ` And ${rest} more from the same cause.` : ''}${where}${c.far === null ? '' : ` Up to ${num(c.far)} ft.`}${mend}`;
}

/** Which of `problems` the user ignores, and a line that says how many causes that is; none without any. */
function ignoredOf(causes: ProblemCauses): { readonly at: ReadonlySet<number>; readonly said: string[] } {
  const n = causes.ignored.length;
  return { at: new Set(causes.ignored.flatMap((x) => x.cause.problems)), said: n ? [`${plural(n, 'cause')} the user ignores ${n === 1 ? "isn't" : "aren't"} listed or counted: check with ignored: true lists ${n === 1 ? 'it' : 'them'}.`] : [] };
}

/** The causes, a line each: how bad, what (its first problem's title), in which rooms, how many, and what mends it. The details are counted. */
function causeLines({ causes, fine }: ProblemCauses, problems: readonly Problem[], complete: boolean): string[] {
  const listed = causes.filter((c) => c.weight !== 'detail');
  const stops = causes.filter((c) => c.weight === 'stops').length;
  const details = causes.filter((c) => c.weight === 'detail').reduce((n, c) => n + c.problems.length, 0);
  const lines = [stops ? `Not ready for the game: ${plural(stops, 'cause')} to mend first.` : complete ? 'Ready for the game: nothing stops this ship.' : "Nothing found stops this ship, but not every check could run."];
  for (const c of listed) lines.push(causeLine(c, problems));
  if (fine.length) lines.push(`Fine: ${fine.join(', ')}.`);
  if (details) lines.push(`${plural(details, 'detail')} nobody would notice in play.`);
  lines.push('check with details: true lists every problem by itself; explain_problem takes a number.');
  return lines;
}

const checkTool: ToolDef = {
  name: 'check',
  description:
    "Checks the open design: whether it is ready for the game, then a line a cause, the worst first: what stops the ship, what goes wrong in play, what only shows. Each line names its first problem by a number (#3), which explain_problem takes until the design changes. details: true lists every problem, errors first, with its id, title, parts and repair.",
  more:
    "It runs the game's Finalize checks, the designer's collision and pathing checks, and the checks of operators and of rooms. Badly placed operators are seated at the floor or with no seat under them, standing above the floor, in a wall, facing away from the screen, with the screen hidden or the eye below it. The interior's problems are counted, and the worst rooms named with their first problem; list_rooms has them all. Its lines come out of the 40 a call lists. After the joins it names a hull part that runs through a hollow cut out of another and takes 30% of it or more, as a deck laid through a bay does: of the cuts that lofts and shapes keep a record of (list_cuts), 8 ft wide or more. The user can ignore a cause on the Launch tab (Ignore, or Ignore All for the kind); you can't, but you may tell them, for something meant that isn't a fault. A check does not change what the next edit's new and cleared problems are measured against.",
  inputSchema: objectSchema(CHECK_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const { details, ignored, shape_notes, severity, offset = 0, limit: asked } = readInput('check', CHECK_FIELDS, input);
    const d = s.requireDoc('check').design;
    if (severity !== undefined && !SEVERITIES.includes(severity)) throw new ToolRefused(`check: severity is one of ${SEVERITIES.join(', ')}`);
    if (offset < 0 || (asked !== undefined && (asked < 1 || asked > 200))) throw new ToolRefused('check: offset must be 0 or more, and limit from 1 to 200');
    // The session's check (allChecks): the checks with the notes on badly placed operators after them (and the shape
    // notes before those).
    const result = await s.checkNow({ shapeNotes: shape_notes === true });
    // Folding gear's problems that take its record (the design's own check is given no companion), with the design's.
    const open = pairOf(s, 'check');
    const found = open.companion.folding ? [...result.problems, ...gearProblems(open.design, open.companion)] : result.problems;
    // Without what the rooms' record answers, as the app shows them.
    const problems = open.companion.rooms ? unanswered(open.design, open.companion, found) : found;
    const blocking = problems.filter((p) => p.blocksFinalize).length;
    const lines: string[] = [];
    if (!result.complete) lines.push(`${plural(result.notCheckable.length, 'check')} could not run on this design: ${result.notCheckable.slice(0, 6).map((n) => n.id).join(', ')}${result.notCheckable.length > 6 ? ', ...' : ''}.`);
    if (result.compressed?.exact === false) lines.push("The compressed size is an estimate, too far from its limit for the exact figure to change anything here; Finalize works out the exact one.");
    // Shape notes never shift a regular number: they and the operator notes are all severity note, non-blocking and
    // appended after every regular problem (core checks/index.ts allChecks, operators.ts), and the sort is stable on that
    // order. An operator note's number does move by the shape notes before it, so it belongs to its own check as well.
    // Numbered over the whole list, before the severity filter and the paging, so a number means the same problem in
    // every page of this check.
    const all = problems
      .map((p, i) => ({ p, i }))
      .sort((a, b) => SEVERITY_RANK[a.p.severity]! - SEVERITY_RANK[b.p.severity]! || Number(b.p.blocksFinalize) - Number(a.p.blocksFinalize) || a.i - b.i)
      .map((x) => x.p);
    const within = problemsOf(d, pairOf(s, 'check').companion);
    // The interior's own problems are numbered after the design's, so explain_problem takes them too. They are told on the
    // first page, out of its lines, so an answer is no longer than it was without them.
    s.listed = { design: d, problems: [...all, ...within] };
    const causes = problemCauses(d, open.companion, s.listed.problems);
    if (ignored) {
      const kinds = causes.ignored.map((x) => `${causeLine(x.cause, s.listed!.problems)} ${x.kind ? 'The whole kind is ignored.' : 'This place alone is ignored.'}`);
      return { text: [`The user ignores ${plural(kinds.length, 'cause')} on this ship${kinds.length ? '; the Launch tab brings each back, under Ignored' : ''}.`, ...kinds].join('\n') };
    }
    const { at: left, said } = ignoredOf(causes);
    const counts = s.listed.problems.filter((_, i) => !left.has(i) && i < all.length);
    lines.unshift(`Check${shape_notes ? ' with shape faults' : ''}: ${severityLine(counts)}; ${blocking} block Finalize.`, ...said);
    if (!(details ?? (severity !== undefined || asked !== undefined || offset > 0))) {
      return { text: [...lines, ...causeLines(causes, s.listed.problems, result.complete), ...shipJoinLines(open, s.openHulls), ...shipFilledLines(open)].join('\n') };
    }
    const inside = offset > 0 ? [] : interiorLines(s, within.filter((p, i) => !left.has(all.length + i) && (severity === undefined || p.severity === severity)), (p) => all.length + within.indexOf(p) + 1);
    const limit = asked ?? LISTED - inside.length;
    const sorted = all.map((p, n) => ({ p, n: n + 1 })).filter((x) => !left.has(x.n - 1) && (severity === undefined || x.p.severity === severity));
    const page = sorted.slice(offset, offset + limit);
    // Three notes or more of one kind on a page share the first one's line, or the same words come once for every stock door.
    const alike = new Map<string, typeof page>();
    for (const x of page) if (x.p.severity === 'note') alike.set(x.p.id, [...(alike.get(x.p.id) ?? []), x]);
    for (const x of page) {
      const { p, n } = x;
      const kin = alike.get(p.id) ?? [];
      const more = kin.length > 2 ? kin.slice(1) : [];
      if (more.includes(x)) continue;
      const parts = [...new Set([p, ...more.map((m) => m.p)].flatMap((q) => q.parts))];
      lines.push(
        `- #${n} ${p.id} (${p.severity}${p.blocksFinalize ? ', blocks Finalize' : ''}): ${clip(p.title, 160)}${more.length ? ` And ${more.length} more of this kind: ${more.map((m) => `#${m.n}`).join(', ')}.` : ''}${parts.length ? ` [parts ${ids(parts)}]` : ''}${p.repair ? ` [repair: ${p.repair}]` : ''}`,
      );
    }
    if (sorted.length > offset + page.length) lines.push(`${sorted.length - offset - page.length} more problems; call again with offset ${offset + page.length}${severity ? '' : ', or with severity to list one kind'}.`);
    if (!sorted.length) lines.push(severity ? `No ${severity} problems.` : 'No problems.');
    lines.push(...inside, ...(offset > 0 || severity !== undefined ? [] : [...shipJoinLines(open, s.openHulls), ...shipFilledLines(open)]));
    return { text: lines.join('\n') };
  },
};

const EXPLAIN_FIELDS = {
  key: { type: 'string', required: true, description: "the number check printed before the problem, like '#3'; or a full problem key, which stays valid across edits" },
} as const;

/** One problem in full: its title, detail, what to do, the parts and points, and its repair. */
function describeProblem(p: Problem): string {
  const lines = [`${p.id} (${p.severity}${p.blocksFinalize ? ', blocks Finalize' : ''}${p.source === 'game' ? '' : ', a designer check the game does not run'})`, explainProblem(p)];
  if (p.parts.length) lines.push(`Parts: ${ids(p.parts)}`);
  if (p.points?.length) lines.push(`Points: ${p.points.slice(0, 8).map(point).join(', ')}${p.points.length > 8 ? ', ...' : ''}`);
  if (p.repair) lines.push(`Repair: ${p.repair}${REPAIRS[p.repair] ? ` (${REPAIRS[p.repair]!.label})` : ''}`);
  return lines.join('\n');
}

const explainProblemTool: ToolDef = {
  name: 'explain_problem',
  description: 'Explains one problem from the check: its title, detail, what to do, the parts and points it concerns, and its repair. Takes the number check printed for it (#3), which holds until the design changes.',
  inputSchema: objectSchema(EXPLAIN_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const { key } = readInput('explain_problem', EXPLAIN_FIELDS, input);
    const d = s.requireDoc('explain_problem').design;
    const handle = /^#?(\d+)$/.exec(key.trim());
    if (handle) {
      const n = Number(handle[1]);
      const listed = s.listed;
      if (!listed) throw new ToolRefused(`explain_problem: no check has listed problems yet, so #${n} means nothing; run check first`);
      if (listed.design !== d) throw new ToolRefused(`explain_problem: the design changed since the last check, so #${n} may be another problem now; run check again`);
      const q = listed.problems[n - 1];
      if (!q) throw new ToolRefused(`explain_problem: no problem #${n}; the last check numbered 1 to ${listed.problems.length}. Run check to see them`);
      return { text: describeProblem(q) };
    }
    // A full key still works. The shape notes are problems too, so a key from a check with shape_notes is explained as well.
    const all = [...(await s.checkNow({ shapeNotes: true })).problems, ...problemsOf(d, pairOf(s, 'explain_problem').companion)];
    const p = all.find((q) => problemKey(q) === key);
    if (!p) {
      throw new ToolRefused(`explain_problem: no problem has the key ${clip(key, 120)} in the open design now. Run check for the current numbers; an edit can change a problem's key.`);
    }
    return { text: describeProblem(p) };
  },
};

// ------------------------------------------------------------------ part types

const TYPES_FIELDS = { family: { type: 'string', description: 'only types of this family, e.g. void, station, console, mesh' } } as const;

const listPartTypes: ToolDef = {
  name: 'list_part_types',
  description: 'Lists the part types: number, name, family and what each is for, in a line. describe_part_type gives one type in full. Needs no open design.',
  inputSchema: objectSchema(TYPES_FIELDS),
  async handler(_s: Session, input): Promise<ToolResult> {
    const { family } = readInput('list_part_types', TYPES_FIELDS, input);
    const all = Object.values(PART_REFERENCE).sort((a, b) => a.type - b.type);
    const families = [...new Set(all.map((r) => r.family))];
    if (family !== undefined && !(families as string[]).includes(family)) throw new ToolRefused(`list_part_types: the families are ${families.join(', ')}`);
    const rows = all.filter((r) => family === undefined || r.family === family).map((r) => {
      const first = r.purpose.split(/(?<=\.)\s/)[0] ?? r.purpose;
      return `${r.type} ${r.name} (${r.family}): ${clip(first, 110)}`;
    });
    return { text: [`${plural(rows.length, 'part type')}${family ? ` in the ${family} family` : ''}:`, ...rows].join('\n') };
  },
};

const DESCRIBE_FIELDS = { type: { type: 'string', required: true, description: "a part type by name ('Room') or number ('5')" } } as const;

function describeType(r: PartReference): string {
  const lines = [`${r.name} (type ${r.type}), family ${r.family}${r.title !== r.name ? `. The game's designer calls it ${r.title}` : ''}.`, r.purpose];
  if (r.requires.length) lines.push('Needs:', ...r.requires.map((x) => `- ${x}`));
  lines.push(`Placement: ${r.placement} (add_part_of_type says how to give it).`);
  if (r.states?.length) lines.push(`States: ${r.states.map((x) => `${x.name} (${x.id})`).join(', ')}.`);
  if (r.settings.length) {
    lines.push('Settings:');
    for (const x of r.settings) {
      const dflt = x.choices && typeof x.default === 'number' ? `${x.choices[x.default] ?? x.default}` : Array.isArray(x.default) ? point(x.default) : String(x.default);
      lines.push(`- ${x.name} (${x.choices ? `one of ${x.choices.map((c, i) => `${c} ${i}`).join(', ')}` : x.kind}; default ${dflt}): ${x.meaning}`);
    }
  }
  lines.push(`Source: ${r.source}`);
  return lines.join('\n');
}

const describePartType: ToolDef = {
  name: 'describe_part_type',
  description: 'One part type in full: what it is for, what it needs, how it is placed, its states, and its settings with their choices, defaults and meanings. Needs no open design.',
  inputSchema: objectSchema(DESCRIBE_FIELDS),
  async handler(_s: Session, input): Promise<ToolResult> {
    const { type } = readInput('describe_part_type', DESCRIBE_FIELDS, input);
    return { text: describeType(partReference(typeOf('describe_part_type', type))) };
  },
};

/** The tools that look at the open design. */
export const inspectTools: readonly ToolDef[] = Object.freeze([
  getDesignSummary,
  listParts,
  getPartTool,
  listFacesTool,
  measureTool,
  fitReportTool,
  checkTool,
  explainProblemTool,
  listPartTypes,
  describePartType,
]);

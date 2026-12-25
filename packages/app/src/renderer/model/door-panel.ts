// SPDX-License-Identifier: MIT
// Door › Make Door from Selection's panel in the tool slot (door builder plan, Task 11), and Door › Edit Motion's on
// one door (Task 14: one undo step "Edit Door Motion", made only once a row changes, so opening it changes nothing),
// run by the Add panel's adjust-last machinery (add-panel.ts AddRun): the make is one undo step "Make Door" through api.makeDoor, and each row
// change makes that step again in place (DocumentHost.amend), so one undo still takes the door away and the leaves come
// back. The rows start from api.doorDefaults, read once when the panel opens; a value equal to its default goes to core
// as no option at all, so core's own default (and its notes, the no-pocket one among them) is what the step makes.
// Under the rows: core's notes from the last step (a doorway it couldn't read, in its words), then the door's problems
// from the latest check result. The panel closes as the Add panel does: on any other step, Tab, another tool, another
// design or the Model tab left.
//
// Prior art: Blender's Adjust Last Operation panel; Hammer's door entity properties (move direction, distance, lip) as
// the row set.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { WorkspaceContext } from '../workspaces';
import { AddPanel, AddRun, type PanelRow, type RunCalls, type RunHost, type RunSpec } from './add-panel';

export type DoorValues = {
  motion: api.DoorMotion;
  preset: 'hatch' | 'interior';
  access: 0 | 1 | 5 | 6;
  /** Front and back as picked in the panel; null: the side core finds. */
  sides: [api.DoorSide | null, api.DoorSide | null];
  /** False leaves the states as they are (a rebuild, Task 14); a make always builds them. */
  states: boolean;
};

type Side = api.DoorSide | null;
/**
 * What the run knows besides the values: the sides core found, and the width a slide moves by when none is set yet.
 * `lazy`: Edit Motion's run on a door (no step until a row changes; the step is "Edit Door Motion"). `names`: the
 * sides by the rows' names (sideNames), for core's words about sides (api.nameDoorSides). `hull`: the door is a hull
 * door as it stands (doorStart, editStart), so the Access row says Hull while the sides are as they started, even when
 * no side shown is Outside (an outer side core couldn't read).
 */
export type DoorRunOptions = { found?: readonly [Side, Side]; widthFt?: number; lazy?: boolean; names?: () => Readonly<Record<string, string>>; hull?: boolean };

const ACCESSES = [0, 1, 5, 6] as const;
/** Hull access: set by the game from the voids tied to Open, never picked. */
const DOOR_HULL = 4;
const SWING: api.DoorMotion = { kind: 'swing', hinge: 'left', angleDeg: 90, opensTo: 'front' };

/**
 * The panel's starting values from api.doorDefaults: its motion, preset and access, sides left to core, and what core
 * found; `hull` when the access the step would store is Hull (4), which the Access choice has no entry for.
 */
export function doorStart(def: api.DoorDefaults): { values: DoorValues; found: [Side, Side]; widthFt: number; hull: boolean } {
  const access = (ACCESSES as readonly number[]).includes(def.access) ? (def.access as DoorValues['access']) : 0;
  const side = (s: api.DoorDefaults['sides'][number]): Side => (s === null ? null : s === 'outside' ? 'outside' : s.void);
  return {
    values: { motion: def.motion, preset: def.preset, access, sides: [null, null], states: true },
    found: [side(def.sides[0]), side(def.sides[1])],
    // A level hatch slides by its shorter side, its frame's height.
    widthFt: def.frame.level ? def.frame.height : def.frame.width,
    hull: def.access === DOOR_HULL,
  };
}

/**
 * Edit Motion's starting values for a door: doorDefaults' (`def`), its sides as the record picked them; when doorDefaults
 * refused (an empty Closed state, a body that won't decode: the first change says why under its row), the record's
 * motion, preset and sides, else the reading values, with its access from `info`. `states` is false for a door with no
 * record, or one whose record holds no motion (its own states were kept), so Size, Access and the sides leave its
 * states as they are until a motion row changes. `hull`: doorDefaults' access is Hull, or with no defaults the stored one.
 */
export function editStart(def: api.DoorDefaults | null, record: api.DoorRecord | null, info: api.DoorInfo | null): { values: DoorValues; found: [Side, Side]; widthFt: number; hull: boolean } {
  const states = record !== null && record.motion !== null;
  const sides: [Side, Side] = record?.sides ? [record.sides[0], record.sides[1]] : [null, null];
  if (def !== null) {
    const s = doorStart(def);
    return { ...s, values: { ...s.values, sides: record?.sides ? sides : s.values.sides, states } };
  }
  const access = info !== null && (ACCESSES as readonly number[]).includes(info.access) ? (info.access as DoorValues['access']) : 0;
  return {
    values: { motion: (record?.motion as api.DoorMotion | undefined) ?? READING_VALUES.motion, preset: record?.preset ?? READING_VALUES.preset, access, sides, states },
    found: [null, null],
    widthFt: api.DOOR_PLAY_SIZES.interior.widthFt,
    hull: info?.access === DOOR_HULL,
  };
}

/** Every side choice by the name its row shows it with, keyed as api.nameDoorSides takes them: a void's id, or 'outside'. */
export const sideNames = (choices: readonly (readonly [string, string])[]): Readonly<Record<string, string>> => Object.fromEntries(choices);

/** The motion rows: a change to any of them rebuilds the states of a door with no record. */
const MOTION_KEYS: readonly string[] = ['kind', 'direction', 'distanceFt', 'hinge', 'angleDeg', 'opensTo'];

/**
 * A door's run: the Add panel's, with the sides core found and the notes of its last step. (No subclass: add-panel.ts
 * and model-workspace.ts import each other through workspaces.ts, so AddRun may not be defined yet when this loads.)
 */
export type DoorRun = AddRun<DoorValues> & {
  /** The sides core found when the panel opened: what a side left to core shows. */
  readonly found: readonly [Side, Side];
  /** Core's notes from the last step the run made or amended. */
  readonly notes: readonly string[];
  /** The door started as a hull door (DoorRunOptions `hull`) and its sides are still as they started. */
  readonly hullAsStarted: boolean;
};

const sameMotion = (a: api.DoorMotion, b: api.DoorMotion): boolean => JSON.stringify(a) === JSON.stringify(b);
const sameSides = (a: readonly [Side, Side], b: readonly [Side, Side]): boolean => a[0] === b[0] && a[1] === b[1];

/** A side as a select's value: '' for none, 'outside', or the part id. */
const sideValue = (s: Side): string => (s === null ? '' : String(s));
const sideOf = (v: unknown): Side => (v === '' || v === null ? null : v === 'outside' ? 'outside' : Number(v));

/**
 * The run of Door › Make Door from Selection on parts `ids`, or with `o.lazy` of Door › Edit Motion on door `ids[0]`:
 * the step is api.makeDoor(ids) with the options that differ from `start` (the defaults; states false while `start`
 * says so), made at once, or for Edit Motion with the first row change; each later change amends it. A motion row
 * changed turns states on for good. Motion's choice keeps each kind's values as last set (Slide by `widthFt` to the
 * right, Swing 90° on the left hinge into the front, until set). A side picked Outside makes the Size a hatch, and a
 * room side an interior door, until Size is picked by hand. Core's notes and refusals name the sides by `o.names`.
 */
export function doorRun(host: RunHost, ids: readonly number[], start: DoorValues, calls: RunCalls, o: DoorRunOptions = {}): DoorRun {
  const leaves = [...ids];
  const said = { notes: [] as readonly string[] };
  const last: Partial<Record<api.DoorMotion['kind'], api.DoorMotion>> = { [start.motion.kind]: start.motion };
  let presetPicked = false;
  const fallback = (kind: api.DoorMotion['kind']): api.DoorMotion =>
    kind === 'slide' ? { kind: 'slide', direction: 'right', distanceFt: o.widthFt ?? api.DOOR_PLAY_SIZES.interior.widthFt } : kind === 'swing' ? SWING : { kind: 'split' };
  const options = (v: DoorValues): Record<string, unknown> => ({
    ...(sameMotion(v.motion, start.motion) ? {} : { motion: v.motion }),
    ...(v.preset === start.preset ? {} : { preset: v.preset }),
    ...(v.access === start.access ? {} : { access: v.access }),
    ...(sameSides(v.sides, start.sides) ? {} : { sides: v.sides }),
    // A run that started keeping the door's states asks for them built once a motion row turns states on, so a motion
    // equal to the one the rows started from (sent as no motion) builds them too.
    ...(v.states ? (start.states ? {} : { states: true }) : { states: false }),
  });
  const words = (text: string): string => (o.names ? api.nameDoorSides(text, o.names()) : text);
  const spec: RunSpec<DoorValues> = {
    label: () => (o.lazy ? TEXT.door.editStep : TEXT.door.makeStep),
    words,
    edits: (v) => api.handEdits([api.makeDoor(leaves, options(v) as api.MakeDoorOptions)], host.companion),
    adjust: (was, key, value) => {
      const v = MOTION_KEYS.includes(key) ? { ...was, states: true } : was;
      const m = v.motion as Record<string, unknown>;
      switch (key) {
        case 'kind': {
          last[v.motion.kind] = v.motion;
          const kind = value as api.DoorMotion['kind'];
          return { ...v, motion: last[kind] ?? fallback(kind) };
        }
        case 'direction':
        case 'distanceFt':
        case 'hinge':
        case 'angleDeg':
        case 'opensTo':
          return { ...v, motion: { ...m, [key]: value } as api.DoorMotion };
        case 'preset':
          presetPicked = true;
          return { ...v, preset: value as DoorValues['preset'] };
        case 'access':
          return { ...v, access: Number(value) as DoorValues['access'] };
        case 'front':
        case 'back': {
          const sides: [Side, Side] = key === 'front' ? [sideOf(value), v.sides[1]] : [v.sides[0], sideOf(value)];
          const shown = [sides[0] ?? o.found?.[0] ?? null, sides[1] ?? o.found?.[1] ?? null];
          // Core's own rule for a door with no preset given: a hatch with an Outside side, else an interior door.
          const preset = presetPicked ? v.preset : shown.includes('outside') ? 'hatch' : 'interior';
          return { ...v, sides, preset };
        }
        default:
          return { ...v, [key]: value };
      }
    },
    check: (v, key) => {
      const m = v.motion;
      if (key === 'distanceFt' && m.kind === 'slide' && !(m.distanceFt > 0)) return () => TEXT.add.moreThanZero(TEXT.door.distance);
      if (key === 'angleDeg' && m.kind === 'swing' && !(m.angleDeg >= 1 && m.angleDeg <= 180)) return () => TEXT.door.angleRange;
      return null;
    },
  };
  const told: RunCalls = {
    ...calls,
    took: (change) => {
      said.notes = (change.notes ?? []).map(words);
      calls.took(change);
    },
  };
  const run = new AddRun<DoorValues>(host, spec, start, told, { lazy: o.lazy === true });
  return Object.defineProperties(run, {
    found: { value: o.found ?? [null, null] },
    notes: { get: () => said.notes },
    hullAsStarted: { get: () => o.hull === true && sameSides(run.values.sides, start.sides) },
  }) as DoorRun;
}

/** The Front and Back choices: each room void core offers (api.doorSideChoices) as [value, label], then Outside. */
export function sideOptions(d: api.Design, c: api.Companion): (readonly [string, string])[] {
  return [
    ...api.doorSideChoices(d, c).map((s) => [String(s.void), s.name === null ? TEXT.door.voidLabel(s.void) : TEXT.door.sideLabel(s.name, s.void)] as const),
    ['outside', TEXT.door.outside] as const,
  ];
}

const pairs = <K extends string>(words: Readonly<Record<K, string>>, keys: readonly K[]): (readonly [string, string])[] => keys.map((k) => [k, words[k]] as const);

/**
 * The rows for `v` (its sides as shown: picked, else found): Motion, then the motion's own rows (Slide: Direction and
 * Distance; Swing: Hinge, Angle and Opens into; Split: none), Size, Access (a line saying Hull when `hull`), Front and
 * Back. A side still unknown offers "Pick a side" first.
 */
export function doorRows(v: DoorValues, sides: readonly (readonly [string, string])[], hull: boolean): PanelRow[] {
  const D = TEXT.door;
  const rows: PanelRow[] = [{ key: 'kind', label: D.motion, tip: D.motionTip, kind: 'choice', options: pairs(D.motions, ['slide', 'swing', 'split']) }];
  if (v.motion.kind === 'slide') {
    rows.push(
      { key: 'direction', label: D.direction, tip: D.directionTip, kind: 'select', options: pairs(D.directions, ['left', 'right', 'up', 'down']) },
      { key: 'distanceFt', label: D.distance, tip: D.distanceTip, kind: 'length' },
    );
  } else if (v.motion.kind === 'swing') {
    rows.push(
      { key: 'hinge', label: D.hinge, tip: D.hingeTip, kind: 'select', options: pairs(D.hinges, ['left', 'right', 'top', 'bottom']) },
      { key: 'angleDeg', label: D.angle, tip: D.angleTip, kind: 'count' },
      { key: 'opensTo', label: D.opensInto, tip: D.opensIntoTip, kind: 'select', options: pairs(D.faces, ['front', 'back']) },
    );
  }
  rows.push({ key: 'preset', label: D.size, tip: D.sizeTip, kind: 'select', options: pairs(D.sizes, ['hatch', 'interior']) });
  rows.push(
    hull
      ? { key: 'access', label: D.access, tip: D.hullTip, kind: 'line', text: D.hull }
      : { key: 'access', label: D.access, tip: D.accessTip, kind: 'select', options: ACCESSES.map((a) => [String(a), D.accesses[a]] as const) },
  );
  const side = (key: 'front' | 'back', i: 0 | 1): PanelRow => ({
    key,
    label: D[key],
    tip: key === 'front' ? D.frontTip : D.backTip,
    kind: 'select',
    options: v.sides[i] === null ? [['', D.pickSide], ...sides] : [...sides],
  });
  rows.push(side('front', 0), side('back', 1));
  return rows;
}

/** The value row `key` shows for `v`, its sides shown as picked, else as `found`. */
export function rowValue(v: DoorValues, key: string, found: readonly [Side, Side]): unknown {
  switch (key) {
    case 'kind':
      return v.motion.kind;
    case 'preset':
      return v.preset;
    case 'access':
      return String(v.access);
    case 'front':
      return sideValue(v.sides[0] ?? found[0]);
    case 'back':
      return sideValue(v.sides[1] ?? found[1]);
    default:
      return (v.motion as Record<string, unknown>)[key];
  }
}

/** The titles of door `id`'s problems in `result`: those naming it whose id starts door- or hull-door. */
export function doorProblems(result: api.CheckResult | null, id: number | null): string[] {
  if (result === null || id === null) return [];
  return result.problems.filter((p) => p.parts.includes(id) && (p.id.startsWith('door-') || p.id.startsWith('hull-door'))).map((p) => p.title);
}

/** One line under the door panel's rows: its words, how it is drawn, and its role (what the smoke test reads). */
export type DoorLine = { text: string; kind: 'note' | 'problem'; role: 'reading' | 'refused' | 'keeps-states' | 'note' | 'door-problem' };

/**
 * The lines under the rows: while the opening is read, only that; then core's refusal of the door when it opened
 * (`refused`: Edit Motion on a door core can't rebuild), or, while a door with no motion of record keeps its states
 * (`keepsStates`), that; core's notes from the last step, then door `door`'s problems in `result` (doorProblems), or
 * that it has none.
 */
export function doorLines(o: {
  reading: boolean;
  notes: readonly string[];
  result: api.CheckResult | null;
  door: number | null;
  keepsStates?: boolean;
  refused?: string | null;
}): DoorLine[] {
  if (o.reading) return [{ text: TEXT.door.reading, kind: 'note', role: 'reading' }];
  const problems = doorProblems(o.result, o.door);
  if (o.refused) return [{ text: o.refused, kind: 'problem', role: 'refused' }, ...doorLines({ ...o, refused: null, keepsStates: false })];
  return [
    ...(o.keepsStates ? [{ text: TEXT.door.keepsStates, kind: 'note', role: 'keeps-states' } as const] : []),
    ...o.notes.map((text): DoorLine => ({ text, kind: 'note', role: 'note' })),
    ...(problems.length ? problems.map((text): DoorLine => ({ text, kind: 'problem', role: 'door-problem' })) : [{ text: TEXT.door.noProblems, kind: 'note', role: 'door-problem' } as const]),
  ];
}

/** The values the rows show grayed while the opening is read, before doorDefaults answers. */
export const READING_VALUES: DoorValues = Object.freeze({
  motion: { kind: 'slide', direction: 'right', distanceFt: api.DOOR_PLAY_SIZES.interior.widthFt },
  preset: 'interior',
  access: 0,
  sides: [null, null],
  states: true,
}) as DoorValues;

/**
 * The panel in the tool slot: the rows (add-panel.ts AddPanel draws them, rebuilt as Motion changes), the door rows
 * (door-rows.ts) when given, then the lines (doorLines) in an element of their own. It opens at once over `reading`, a
 * run never started, its rows grayed and "Reading the opening…" under them, until start() gives it the door's own run.
 * A check result redraws the lines only, so a dropdown open in the rows stays open, and the door rows follow the
 * preview on their own. Disposing it closes its run.
 */
export class DoorPanel {
  readonly element: HTMLElement;
  private rows: AddPanel;
  private run: DoorRun;
  private reading = true;
  /** Core's refusal of the door when the panel opened: its first line, the rows grayed. */
  private refused: string | null = null;
  private readonly lines: HTMLElement;
  private readonly off: () => void;
  /** doorSideChoices for the design and companion it was last asked for. */
  private sides: { d: api.Design; c: api.Companion; list: (readonly [string, string])[] } | null = null;

  constructor(
    private readonly ctx: Pick<WorkspaceContext, 'units' | 'session'>,
    private readonly title: string,
    private readonly doorId: () => number | null,
    reading: DoorRun,
    /** The door rows (door-rows.ts), shown under the rows once the door is made and selected. */
    private readonly doorRows: { element: HTMLElement; dispose(): void } | null = null,
  ) {
    this.element = document.createElement('div');
    this.element.className = 'door-slot';
    this.lines = document.createElement('div');
    this.lines.className = 'door-lines';
    this.run = reading;
    this.rows = this.rowsOf(reading);
    this.element.append(this.rows.element, ...(doorRows ? [doorRows.element] : []), this.lines);
    this.drawLines();
    this.off = ctx.session.host.onChecks(() => this.drawLines());
  }

  /**
   * The door's own run, once the opening is read: its rows take input; or, with `refused` (core's words: Edit Motion on
   * a door it can't rebuild, an empty Closed state), they show the run's values grayed under that line.
   */
  start(run: DoorRun, refused: string | null = null): void {
    const was = this.rows;
    this.reading = false;
    this.refused = refused;
    this.run = run;
    this.rows = this.rowsOf(run);
    was.element.replaceWith(this.rows.element);
    was.dispose();
    this.drawLines();
  }

  /** The rows and the lines again, with the notes of the step just made. */
  refresh(): void {
    this.rows.refresh();
    this.drawLines();
  }

  dispose(): void {
    this.off();
    this.doorRows?.dispose();
    this.rows.dispose();
    this.element.remove();
  }

  private rowsOf(run: DoorRun): AddPanel {
    const shown = (): DoorValues => {
      const v = run.values;
      return { ...v, sides: [v.sides[0] ?? run.found[0], v.sides[1] ?? run.found[1]] };
    };
    return new AddPanel(this.ctx, run as unknown as AddRun<Readonly<Record<string, unknown>>>, this.title, () => {
      const v = shown();
      return doorRows(v, this.sideList(), v.sides.includes('outside') || run.hullAsStarted);
    }, { valueOf: (key) => rowValue(run.values, key, run.found), panel: 'door', disabled: this.reading || this.refused !== null });
  }

  private sideList(): (readonly [string, string])[] {
    const h = this.ctx.session.host;
    if (this.sides?.d !== h.design || this.sides.c !== h.companion) this.sides = { d: h.design, c: h.companion, list: sideOptions(h.design, h.companion) };
    return this.sides.list;
  }

  /** The lines under the rows, drawn again. */
  private drawLines(): void {
    const lines = doorLines({ reading: this.reading, notes: this.run.notes, result: this.ctx.session.host.checks.result, door: this.doorId(), keepsStates: !this.run.values.states, refused: this.refused });
    this.lines.replaceChildren(
      ...lines.map((l) => {
        const p = document.createElement('p');
        p.className = `msg ${l.kind}`;
        p.dataset.role = l.role;
        p.textContent = l.text;
        return p;
      }),
    );
  }
}

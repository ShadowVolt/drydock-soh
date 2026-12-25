// SPDX-License-Identifier: MIT
// Door › Make Door from Selection's panel without the DOM (renderer/model/door-panel.ts): the make is one undo step
// "Make Door" through api.makeDoor, and each row change amends it, as the Add panel's run does; the rows follow the
// motion and the sides; core's notes and the door's problems from the latest check result go under them.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { doorLines, DoorPanel, doorProblems, doorRows, doorRun, doorStart, editStart, READING_VALUES, sideOptions, type DoorValues } from '../src/renderer/model/door-panel';
import { TEXT } from '../src/shared/text';
import { loopDoc, settle } from './helpers/loop-host';

const W = 38 / 12;
const H = 80 / 12;

/**
 * Bridge [0,0,0]-[20,16,12] and Hold [21.5,0,0]-[41.5,16,12], the opening cut between them by addDoorBetween and its
 * door, helpers and lining deleted (a pocket), and a Mesh leaf in it 38 in wide along y, 0.5 ft thick, 80 in high.
 */
function pocket(): { d: api.Design; leaf: number; bridgeVoid: number; holdVoid: number } {
  let d = api.applyEdits(api.newDesign('spacecraft', 'Doors'), [
    api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }),
    api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Hold' }),
  ]).design;
  const room = (g: string): api.Part => d.parts.find((p) => api.partTypeName(p.type) === 'Room' && p.header.group === g)!;
  const voidOf = (g: string): number => d.parts.find((p) => api.partTypeName(p.type) === 'RoomVoid' && p.header.group === g)!.id;
  const bridgeVoid = voidOf('Bridge');
  const holdVoid = voidOf('Hold');
  d = api.applyEdits(d, [api.addDoorBetween(room('Bridge').id, room('Hold').id, { center: [20.75, 6 + W / 2, 4] })]).design;
  const door = d.parts.find((p) => api.partTypeName(p.type) === 'Door')!.id;
  const gone = d.parts.filter((p) => api.readSettings(p).assoc_part === door || api.partTypeName(p.type) === 'Mesh').map((p) => p.id);
  d = api.applyEdits(d, [...gone, door].map((id) => api.deletePart(id))).design;
  d = api.applyEdits(d, [api.addPartOfType('Mesh', { faces: api.box([20.5, 6, 0], [21, 6 + W, H]) })]).design;
  return { d, leaf: d.parts[d.parts.length - 1]!.id, bridgeVoid, holdVoid };
}

const doorsIn = (d: api.Design): number[] => d.parts.filter((p) => api.partTypeName(p.type) === 'Door').map((p) => p.id);
/** The Mesh parts of `d`: the leaf, while it is no door. */
const meshesIn = (d: api.Design): number[] => d.parts.filter((p) => api.partTypeName(p.type) === 'Mesh').map((p) => p.id);

/** The pocket design open in a page over the two workers, with each edit the run sends kept. */
async function opened() {
  const { d, leaf, bridgeVoid, holdVoid } = pocket();
  const doc = loopDoc();
  const { host } = await doc.open(api.saveDesign(d), null);
  await settle();
  const sent: (readonly api.Edit[])[] = [];
  const edit = host.edit.bind(host);
  const amend = host.amend.bind(host);
  Object.assign(host, {
    edit: (label: string, edits: readonly api.Edit[], o?: { companion?: api.CompanionEdit }) => (sent.push(edits), edit(label, edits, o)),
    amend: (version: number, label: string, edits: readonly api.Edit[]) => (sent.push(edits), amend(version, label, edits)),
  });
  return { doc, host, leaf, bridgeVoid, holdVoid, sent };
}

/** A door run over `host` for parts `ids`, its rows starting from doorDefaults, with what it told kept. */
function runFor(host: Parameters<typeof doorRun>[0] & { design: api.Design }, ids: number[]) {
  const s = doorStart(api.doorDefaults(host.design, host.companion, ids));
  const told = { closed: 0, took: [] as api.ChangeEvent[] };
  const run = doorRun(host, ids, s.values, { closed: () => told.closed++, took: (c) => told.took.push(c) }, s);
  return { run, told, start: s };
}

/**
 * A host as add-panel.test.ts's (its own copy): an edit or an amend at the last step's version makes a step one version
 * on, its event first; the change answered is `change` with the run's own door id 9.
 */
function stubHost(change: api.ChangeEvent) {
  const fns = new Set<(e: api.ChangeEvent, by: 'user' | 'claude') => void>();
  const h = {
    version: 0,
    lastVersion: null as number | null,
    lastStepVersion: null as number | null,
    companion: api.EMPTY_COMPANION,
    sent: [] as { label: string; edits: readonly api.Edit[] }[],
    onChange(fn: (e: api.ChangeEvent, by: 'user' | 'claude') => void) {
      fns.add(fn);
      return () => void fns.delete(fn);
    },
    step(by: 'user' | 'claude') {
      h.version += 1;
      h.lastStepVersion = h.version;
      for (const fn of [...fns]) fn(change, by);
    },
    async edit(label: string, edits: readonly api.Edit[]) {
      h.sent.push({ label, edits });
      await Promise.resolve();
      h.step('user');
      h.lastVersion = h.version;
      return change;
    },
    async amend(version: number, label: string, edits: readonly api.Edit[]) {
      h.sent.push({ label, edits });
      await Promise.resolve();
      if (version !== h.lastStepVersion) return 'stale' as const;
      h.step('user');
      h.lastVersion = h.version;
      return change;
    },
  };
  return h;
}

const SLIDE: DoorValues = { motion: { kind: 'slide', direction: 'right', distanceFt: W }, preset: 'interior', access: 0, sides: [null, null], states: true };
const keysOf = (v: DoorValues, hull = false): string[] => doorRows(v, [['outside', TEXT.door.outside]], hull).map((r) => r.key);

describe('the door panel', () => {
  it('the first add is one api.makeDoor step with the default values; a Motion change amends it', async () => {
    const { host, leaf, sent } = await opened();
    const { run, told, start } = runFor(host, [leaf]);
    expect(start.values.motion).toEqual({ kind: 'slide', direction: 'right', distanceFt: expect.closeTo(W, 9) });
    expect(await run.start()).toBe(true);
    await settle();
    // The defaults go as no options at all, so core's own defaults (and its notes) are what the step makes.
    expect(sent).toHaveLength(1);
    expect(sent[0]).toEqual([api.makeDoor([leaf], {})]);
    expect(host.undoLabel).toBe(TEXT.door.makeStep);
    const [door] = doorsIn(host.design);
    expect(door).toBeDefined();
    expect(meshesIn(host.design)).toEqual([]);
    expect(told.took).toHaveLength(1);
    expect(told.took[0]!.kind === 'parts' && told.took[0]!.added).toContain(door);

    await run.set('kind', 'swing');
    await settle();
    expect(run.open).toBe(true);
    expect(run.values.motion).toEqual({ kind: 'swing', hinge: 'left', angleDeg: 90, opensTo: 'front' });
    expect(sent.at(-1)).toEqual([api.makeDoor([leaf], { motion: { kind: 'swing', hinge: 'left', angleDeg: 90, opensTo: 'front' } })]);
    expect(host.undoLabel).toBe(TEXT.door.makeStep);
    expect(doorsIn(host.design)).toEqual([door]);
    expect(api.doorRecordOf(host.companion, door!)!.motion?.kind).toBe('swing');
    // Back to Slide: the slide as it was, so no motion is sent.
    await run.set('kind', 'slide');
    await settle();
    expect(sent.at(-1)).toEqual([api.makeDoor([leaf], {})]);
    // One undo takes the door away whole: the leaf is back.
    await host.undo();
    await settle();
    expect(run.open).toBe(false);
    expect(host.undoLabel).toBeNull();
    expect(doorsIn(host.design)).toEqual([]);
    expect(meshesIn(host.design)).toEqual([leaf]);
  });

  it('Motion Swing shows Hinge, Angle and Opens into and hides Direction and Distance', () => {
    expect(keysOf(SLIDE)).toEqual(['kind', 'direction', 'distanceFt', 'preset', 'access', 'front', 'back']);
    const swing: DoorValues = { ...SLIDE, motion: { kind: 'swing', hinge: 'left', angleDeg: 90, opensTo: 'front' } };
    expect(keysOf(swing)).toEqual(['kind', 'hinge', 'angleDeg', 'opensTo', 'preset', 'access', 'front', 'back']);
    expect(keysOf({ ...SLIDE, motion: { kind: 'split' } })).toEqual(['kind', 'preset', 'access', 'front', 'back']);
    const rows = doorRows(swing, [], false);
    expect(rows.find((r) => r.key === 'kind')).toMatchObject({ kind: 'choice', label: TEXT.door.motion });
    expect(rows.find((r) => r.key === 'angleDeg')).toMatchObject({ kind: 'count', label: TEXT.door.angle });
    expect(rows.find((r) => r.key === 'opensTo')).toMatchObject({ kind: 'select', options: [['front', TEXT.door.faces.front], ['back', TEXT.door.faces.back]] });
    expect(rows.find((r) => r.key === 'preset')).toMatchObject({ options: [['hatch', TEXT.door.sizes.hatch], ['interior', TEXT.door.sizes.interior]] });
  });

  it('a side Outside replaces Access with the hull line', () => {
    const access = (hull: boolean) => doorRows({ ...SLIDE, sides: ['outside', 4] }, [['4', 'Bridge'], ['outside', TEXT.door.outside]], hull).find((r) => r.key === 'access');
    expect(access(false)).toMatchObject({ kind: 'select', options: [['0', TEXT.door.accesses[0]], ['1', TEXT.door.accesses[1]], ['5', TEXT.door.accesses[5]], ['6', TEXT.door.accesses[6]]] });
    expect(access(true)).toMatchObject({ kind: 'line', label: TEXT.door.access, text: TEXT.door.hull });
    // An unknown side offers "Pick a side" first; a known one doesn't.
    const front = (v: DoorValues) => doorRows(v, [['4', 'Bridge'], ['outside', TEXT.door.outside]], false).find((r) => r.key === 'front');
    expect(front(SLIDE)).toMatchObject({ options: [['', TEXT.door.pickSide], ['4', 'Bridge'], ['outside', TEXT.door.outside]] });
    expect(front({ ...SLIDE, sides: [4, null] })).toMatchObject({ options: [['4', 'Bridge'], ['outside', TEXT.door.outside]] });
  });

  it('picking one side on a door made with DOOR_SIDES_NOTE amends with that side and null for the other', async () => {
    const host = stubHost({ kind: 'parts', added: [9], removed: [3], changed: [], notes: [api.DOOR_SIDES_NOTE] });
    const told = { took: [] as api.ChangeEvent[] };
    const run = doorRun(host as never, [3], SLIDE, { closed: () => undefined, took: (c) => told.took.push(c) }, { found: [null, null], widthFt: W });
    expect(await run.start()).toBe(true);
    expect(run.notes).toEqual([api.DOOR_SIDES_NOTE]);
    await run.set('front', '12');
    expect(host.sent.at(-1)!.edits).toEqual([api.makeDoor([3], { sides: [12, null] })]);
    expect(host.sent.at(-1)!.label).toBe(TEXT.door.makeStep);
    // Outside for the back: a hatch now, unless Size was picked by hand.
    await run.set('back', 'outside');
    expect(host.sent.at(-1)!.edits).toEqual([api.makeDoor([3], { preset: 'hatch', sides: [12, 'outside'] })]);
    await run.set('preset', 'interior');
    await run.set('back', '');
    expect(host.sent.at(-1)!.edits).toEqual([api.makeDoor([3], { sides: [12, null] })]);
    expect(run.open).toBe(true);
  });

  it("a length or angle the panel refuses is said in the window's words and nothing is sent", async () => {
    const host = stubHost({ kind: 'parts', added: [9], removed: [3], changed: [] });
    const run = doorRun(host as never, [3], SLIDE, { closed: () => undefined, took: () => undefined }, { found: [null, null], widthFt: W });
    await run.start();
    await run.set('distanceFt', 0);
    expect(run.refusal?.say('m')).toBe(TEXT.add.moreThanZero(TEXT.door.distance));
    await run.set('kind', 'swing');
    await run.set('angleDeg', 200);
    expect(run.refusal?.say('m')).toBe(TEXT.door.angleRange);
    expect(host.sent).toHaveLength(2);
  });

  it("Claude's step closes the panel; a save leaves it open", async () => {
    const { doc, host, leaf } = await opened();
    const { run, told } = runFor(host, [leaf]);
    await run.start();
    await settle();
    await host.save();
    await settle();
    expect(run.open).toBe(true);
    await run.set('preset', 'hatch');
    await settle();
    expect(run.open).toBe(true);
    expect(host.undoLabel).toBe(TEXT.door.makeStep);
    await doc.server.tool('add_part_of_type', { type: 'Mesh', geom: { faces: { shapes: [{ shape: 'box', args: [[60, 0, 0], [61, 1, 1]] }] } } });
    await settle();
    expect(run.open).toBe(false);
    expect(told.closed).toBe(1);
  });

  it("the panel lists the door's problems from the latest check result, door-switch-unreachable included, and nothing for other parts", () => {
    const problem = (id: string, parts: number[], title: string): api.Problem =>
      ({ id, severity: 'warning', blocksFinalize: false, source: 'designer', shownByGame: false, title, detail: '', fix: '', parts }) as api.Problem;
    const result = {
      problems: [
        problem('door-switch-unreachable', [5], 'A switch is out of reach'),
        problem('door-narrow', [5, 6], 'The door is narrow'),
        problem('hull-door-outside', [5], 'The hull door opens onto nothing'),
        problem('door-narrow', [9], 'Another narrow door'),
        problem('room-too-small', [5], 'A room is too small'),
      ],
      report: null,
      calculated: null,
      notCheckable: [],
    } as unknown as api.CheckResult;
    expect(doorProblems(result, 5)).toEqual(['A switch is out of reach', 'The door is narrow', 'The hull door opens onto nothing']);
    expect(doorProblems(result, 7)).toEqual([]);
    expect(doorProblems(null, 5)).toEqual([]);
    expect(doorProblems(result, null)).toEqual([]);
  });

  it("sideOptions lists the room voids with their rooms' names, then Outside", () => {
    const { d, bridgeVoid, holdVoid } = pocket();
    expect(sideOptions(d, api.EMPTY_COMPANION)).toEqual([
      [String(bridgeVoid), TEXT.door.sideLabel('Bridge', bridgeVoid)],
      [String(holdVoid), TEXT.door.sideLabel('Hold', holdVoid)],
      ['outside', TEXT.door.outside],
    ]);
    // A room's display name comes first; a void with no room reads by its id.
    const bridge = d.parts.find((p) => api.partTypeName(p.type) === 'Room' && p.header.group === 'Bridge')!.id;
    const named = { ...api.EMPTY_COMPANION, names: { [String(bridge)]: 'Flight deck' } };
    expect(sideOptions(d, named)[0]).toEqual([String(bridgeVoid), TEXT.door.sideLabel('Flight deck', bridgeVoid)]);
    const loose = api.applyEdits(api.newDesign('spacecraft', 'V'), [api.addPartOfType('RoomVoid', { faces: api.box([0, 0, 0], [4, 4, 4]) })]).design;
    expect(sideOptions(loose, api.EMPTY_COMPANION)).toEqual([[String(loose.parts[0]!.id), TEXT.door.voidLabel(loose.parts[0]!.id)], ['outside', TEXT.door.outside]]);
  });
});

describe('Door › Edit Motion (door builder plan, Task 14)', () => {
  const SWING: api.DoorMotion = { kind: 'swing', hinge: 'left', angleDeg: 90, opensTo: 'front' };
  /** Door `id`'s state meshes 1-10 as stored, to see whether the states were left as they are. */
  const statesOf = (d: api.Design, id: number): string => JSON.stringify(Array.from({ length: 10 }, (_, k) => api.stateShownFaces(d, id, k + 1)?.faces ?? null));

  it('Edit Motion on a builder door starts from its record; on a door made elsewhere from doorDefaults', () => {
    const { d, leaf, bridgeVoid, holdVoid } = pocket();
    // A builder door with its sides picked by hand (its front faces the Hold, at +x) and a swing.
    const made = new api.DesignDocument(d as never);
    made.apply(api.commandOfEdits([api.makeDoor([leaf], { motion: SWING, sides: [holdVoid, bridgeVoid] })], TEXT.door.makeStep));
    const c = made.companion as api.Companion;
    const door = doorsIn(made.design as api.Design)[0]!;
    const record = api.doorRecordOf(c, door)!;
    expect(record.sides).toEqual([holdVoid, bridgeVoid]);
    const s = editStart(api.doorDefaults(made.design as api.Design, c, [door]), record, api.doorInfo(made.design as api.Design, door));
    expect(s.values.motion).toEqual(record.motion);
    expect(s.values.preset).toBe(record.preset);
    expect(s.values.sides).toEqual([holdVoid, bridgeVoid]);
    expect(s.values.states).toBe(true);

    // The game's own Make Door: a door with no record. Its rows are doorDefaults', its states kept until the motion changes.
    const game = api.applyEdits(d, [api.makeDoorFromPart(leaf)]).design;
    const gameDoor = doorsIn(game)[0]!;
    expect(api.doorRecordOf(api.EMPTY_COMPANION, gameDoor)).toBeNull();
    const def = api.doorDefaults(game, api.EMPTY_COMPANION, [gameDoor]);
    const g = editStart(def, null, api.doorInfo(game, gameDoor));
    expect(g.values).toEqual({ ...doorStart(def).values, states: false });
    expect(g.found).toEqual(doorStart(def).found);

    // A door doorDefaults refuses (its Closed state is empty): the record's values, else the reading ones; the first change says why.
    const r = editStart(null, record, null);
    expect(r.values).toEqual({ motion: record.motion, preset: record.preset, access: 0, sides: [holdVoid, bridgeVoid], states: true });
    expect(editStart(null, null, null).values).toEqual({ ...READING_VALUES, states: false });
  });

  it('Edit Motion on a hull door whose Outside side is not found starts as Hull, not Automatic', () => {
    const { d, leaf } = pocket();
    const game = api.applyEdits(d, [api.makeDoorFromPart(leaf)]).design;
    const gameDoor = doorsIn(game)[0]!;
    const def = api.doorDefaults(game, api.EMPTY_COMPANION, [gameDoor]);
    // doorDefaults' access is what the step would store: 4 for a door with a hull void and a room void tied to Open.
    const hull = editStart({ ...def, access: 4, sides: [null, null] }, null, api.doorInfo(game, gameDoor));
    expect(hull.hull).toBe(true);
    expect(editStart(def, null, api.doorInfo(game, gameDoor)).hull).toBe(false);
    // A door doorDefaults refused: its stored access says.
    const info = api.doorInfo(game, gameDoor)!;
    expect(editStart(null, null, { ...info, access: 4, hull: true }).hull).toBe(true);
    expect(editStart(null, null, info).hull).toBe(false);
  });

  it('on a door with no record, a Size change sends states false; a Motion change then sends states true', async () => {
    const { d, leaf } = pocket();
    const game = api.applyEdits(d, [api.makeDoorFromPart(leaf)]).design;
    const doc = loopDoc();
    const { host } = await doc.open(api.saveDesign(game), null);
    await settle();
    const door = doorsIn(host.design)[0]!;
    const sent: (readonly api.Edit[])[] = [];
    const edit = host.edit.bind(host);
    const amend = host.amend.bind(host);
    Object.assign(host, {
      edit: (label: string, edits: readonly api.Edit[], o?: { companion?: api.CompanionEdit }) => (sent.push(edits), edit(label, edits, o)),
      amend: (version: number, label: string, edits: readonly api.Edit[]) => (sent.push(edits), amend(version, label, edits)),
    });
    const before = statesOf(host.design, door);
    const s = editStart(api.doorDefaults(host.design, host.companion, [door]), null, api.doorInfo(host.design, door));
    const told = { closed: 0 };
    const run = doorRun(host, [door], s.values, { closed: () => told.closed++, took: () => undefined }, { ...s, lazy: true });
    expect(await run.start()).toBe(true);
    await settle();
    // Opening it changes nothing.
    expect(sent).toEqual([]);
    expect(host.undoLabel).toBeNull();
    // The panel's first line says the states stay until the motion changes.
    expect(doorLines({ reading: false, notes: [], result: null, door, keepsStates: !run.values.states })[0]).toEqual({ text: TEXT.door.keepsStates, kind: 'note', role: 'keeps-states' });

    await run.set('preset', 'hatch');
    await settle();
    expect(sent).toEqual([[api.makeDoor([door], { preset: 'hatch', states: false })]]);
    expect(host.undoLabel).toBe(TEXT.door.editStep);
    expect(statesOf(host.design, door)).toBe(before);
    // From now on the door has a record.
    expect(api.doorRecordOf(host.companion, door)).not.toBeNull();

    await run.set('kind', 'swing');
    await settle();
    expect(run.values.states).toBe(true);
    expect(sent.at(-1)).toEqual([api.makeDoor([door], { motion: SWING, preset: 'hatch', states: true })]);
    expect(statesOf(host.design, door)).not.toBe(before);
    expect(doorLines({ reading: false, notes: [], result: null, door, keepsStates: !run.values.states })[0]!.role).not.toBe('keeps-states');
    // Still one step: one undo puts the door back as it was, with no record.
    expect(host.undoLabel).toBe(TEXT.door.editStep);
    await host.undo();
    await settle();
    expect(host.undoLabel).toBeNull();
    expect(statesOf(host.design, door)).toBe(before);
    expect(api.doorRecordOf(host.companion, door)).toBeNull();
    expect(told.closed).toBe(1);
  });

  it('a door whose own states were kept stays so when reopened: an Access change keeps states 1-10, a Motion change then builds them', async () => {
    const { d, leaf } = pocket();
    const game = api.applyEdits(d, [api.makeDoorFromPart(leaf)]).design;
    const doc = loopDoc();
    const { host } = await doc.open(api.saveDesign(game), null);
    await settle();
    const door = doorsIn(host.design)[0]!;
    const before = statesOf(host.design, door);
    const open = () => {
      const s = editStart(api.doorDefaults(host.design, host.companion, [door]), api.doorRecordOf(host.companion, door), api.doorInfo(host.design, door));
      return { s, run: doorRun(host, [door], s.values, { closed: () => undefined, took: () => undefined }, { ...s, lazy: true }) };
    };
    const first = open();
    await first.run.start();
    await first.run.set('preset', 'hatch');
    await settle();
    // The door had nothing tied to it: the step added its doorway void, walk path and switches, and says so.
    expect(first.run.notes).toContain(api.doorAddedNote(['doorwayVoid', 'walkPath', 'switches']));
    expect(api.doorRecordOf(host.companion, door)!.motion).toBeNull();
    first.run.close();

    // Reopened: the record holds no motion, so the panel still keeps the states, and says so.
    const second = open();
    expect(second.s.values.states).toBe(false);
    expect(second.s.values.preset).toBe('hatch');
    await second.run.start();
    await second.run.set('access', '1');
    await settle();
    expect(host.undoLabel).toBe(TEXT.door.editStep);
    expect(statesOf(host.design, door)).toBe(before);
    expect(api.doorRecordOf(host.companion, door)!.motion).toBeNull();
    // A motion picked: the states are built from it.
    await second.run.set('kind', 'swing');
    await settle();
    expect(statesOf(host.design, door)).not.toBe(before);
    expect(api.doorRecordOf(host.companion, door)!.motion).toEqual(SWING);
  });

  it('on a door keeping its states, Swing then back to the motion the rows started from builds the states from it', async () => {
    const { d, leaf } = pocket();
    const game = api.applyEdits(d, [api.makeDoorFromPart(leaf)]).design;
    const doc = loopDoc();
    const { host } = await doc.open(api.saveDesign(game), null);
    await settle();
    const door = doorsIn(host.design)[0]!;
    const before = statesOf(host.design, door);
    const sent: (readonly api.Edit[])[] = [];
    const edit = host.edit.bind(host);
    const amend = host.amend.bind(host);
    Object.assign(host, {
      edit: (label: string, edits: readonly api.Edit[], o?: { companion?: api.CompanionEdit }) => (sent.push(edits), edit(label, edits, o)),
      amend: (version: number, label: string, edits: readonly api.Edit[]) => (sent.push(edits), amend(version, label, edits)),
    });
    const s = editStart(api.doorDefaults(host.design, host.companion, [door]), null, api.doorInfo(host.design, door));
    expect(s.values.motion.kind).toBe('slide');
    const run = doorRun(host, [door], s.values, { closed: () => undefined, took: () => undefined }, { ...s, lazy: true });
    await run.start();
    await run.set('kind', 'swing');
    await settle();
    await run.set('kind', 'slide');
    await settle();
    // The slide the rows started from, asked for by states true: core builds the states from it.
    expect(sent.at(-1)).toEqual([api.makeDoor([door], { states: true })]);
    expect(statesOf(host.design, door)).not.toBe(before);
    expect(api.doorRecordOf(host.companion, door)!.motion).toEqual(s.values.motion);
    expect(doorLines({ reading: false, notes: [], result: null, door, keepsStates: !run.values.states }).some((l) => l.role === 'keeps-states')).toBe(false);
  });

  it("core's swap note and refusal name the sides as the rows do", async () => {
    const raw = "the door's front faces part 12, so the sides were read as front part 12 and back Outside";
    const names = { '12': TEXT.door.sideLabel('Bridge', 12), outside: TEXT.door.outside };
    const host = stubHost({ kind: 'parts', added: [], removed: [], changed: [9], notes: [raw] });
    const run = doorRun(host as never, [9], SLIDE, { closed: () => undefined, took: () => undefined }, { found: [null, null], widthFt: W, lazy: true, names: () => names });
    await run.start();
    await run.set('preset', 'hatch');
    expect(run.notes).toEqual([api.nameDoorSides(raw, names)]);
    expect(run.notes[0]).toContain(TEXT.door.sideLabel('Bridge', 12));
    expect(run.notes[0]).not.toContain('part 12');
    // A refusal in the same words is said under its row with the rows' names too.
    const refusal = "can't rebuild door 9: the door's front faces part 12, and a motion is read as seen from its front, so it would open the other way from the one meant: give the sides as front part 12, back Outside, or leave the motion out";
    Object.assign(host, {
      amend: async () => {
        throw Object.assign(new Error(refusal), { name: 'SohError' });
      },
    });
    await run.set('kind', 'swing');
    expect(run.refusal?.key).toBe('kind');
    expect(run.refusal?.say('m')).toContain(TEXT.door.sideLabel('Bridge', 12));
    expect(run.refusal?.say('m')).not.toContain('part 12');
    expect(host.sent.at(-1)!.label).toBe(TEXT.door.editStep);
  });
});

describe("the door panel's lines", () => {
  const result = (problems: [string, number[], string][]): api.CheckResult =>
    ({
      problems: problems.map(([id, parts, title]) => ({ id, severity: 'warning', blocksFinalize: false, source: 'designer', shownByGame: false, title, detail: '', fix: '', parts })),
      report: null,
      calculated: null,
      notCheckable: [],
    }) as unknown as api.CheckResult;

  it("doorLines: while reading, only that; then core's notes, then the door's problems, or that it has none", () => {
    expect(doorLines({ reading: true, notes: ['a note'], result: null, door: 5 })).toEqual([{ text: TEXT.door.reading, kind: 'note', role: 'reading' }]);
    expect(doorLines({ reading: false, notes: ['a note'], result: null, door: 5 })).toEqual([
      { text: 'a note', kind: 'note', role: 'note' },
      { text: TEXT.door.noProblems, kind: 'note', role: 'door-problem' },
    ]);
    expect(doorLines({ reading: false, notes: [], result: result([['door-narrow', [5], 'Narrow'], ['door-narrow', [6], 'Other']]), door: 5 })).toEqual([
      { text: 'Narrow', kind: 'problem', role: 'door-problem' },
    ]);
  });

  /** A small stand-in for the page's DOM: enough elements for the panel to draw into, no layout. */
  class El {
    children: El[] = [];
    parent: El | null = null;
    dataset: Record<string, string> = {};
    className = '';
    id = '';
    textContent = '';
    title = '';
    value = '';
    type = '';
    spellcheck = false;
    disabled = false;
    classList = { toggle: () => undefined, add: () => undefined };
    constructor(readonly tag: string) {}
    append(...c: El[]): void {
      for (const x of c) {
        x.parent = this;
        this.children.push(x);
      }
    }
    replaceChildren(...c: El[]): void {
      this.children = [];
      this.append(...c);
    }
    replaceWith(x: El): void {
      const list = this.parent!.children;
      list[list.indexOf(this)] = x;
      x.parent = this.parent;
    }
    remove(): void {
      if (this.parent) this.parent.children = this.parent.children.filter((x) => x !== this);
    }
    setAttribute(): void {}
    addEventListener(): void {}
    contains(): boolean {
      return false;
    }
    all(): El[] {
      return this.children.flatMap((c) => [c, ...c.all()]);
    }
    querySelectorAll(sel: string): El[] {
      const tags = sel.split(',').map((t) => t.trim());
      return this.all().filter((e) => tags.includes(e.tag));
    }
  }
  const g = globalThis as Record<string, unknown>;
  const saved: Record<string, unknown> = {};
  beforeEach(() => {
    for (const k of ['document', 'Option', 'HTMLInputElement']) saved[k] = g[k];
    g.document = { createElement: (t: string) => new El(t), activeElement: null };
    g.Option = class extends El {
      constructor(text: string, value: string) {
        super('option');
        this.textContent = text;
        this.value = value;
      }
    };
    g.HTMLInputElement = El;
  });
  afterEach(() => {
    for (const k of Object.keys(saved)) g[k] = saved[k];
  });

  it("a door core refuses to rebuild opens with core's refusal as its first line and its rows grayed", async () => {
    expect(doorLines({ reading: false, notes: [], result: null, door: 5, refused: 'its Closed state is empty' })[0]).toEqual({ text: 'its Closed state is empty', kind: 'problem', role: 'refused' });
    const host = {
      ...stubHost({ kind: 'parts', added: [], removed: [], changed: [9] }),
      design: api.newDesign('spacecraft', 'D'),
      checks: { result: null as api.CheckResult | null },
      onChecks: () => () => undefined,
    };
    const ctx = { units: () => 'm' as const, session: { host } } as never;
    const none = { closed: () => undefined, took: () => undefined };
    const panel = new DoorPanel(ctx, TEXT.door.editTitle, () => 9, doorRun(host as never, [9], READING_VALUES, none, { lazy: true }));
    const run = doorRun(host as never, [9], SLIDE, none, { found: [null, null], widthFt: W, lazy: true });
    await run.start();
    panel.start(run, "can't rebuild door 9: its Closed state is empty, so there is no leaf to move");
    const root = panel.element as unknown as El;
    const texts = root.all().filter((e) => e.tag === 'p').map((e) => e.textContent);
    expect(texts[0]).toBe("can't rebuild door 9: its Closed state is empty, so there is no leaf to move");
    expect(root.querySelectorAll('select').every((e) => e.disabled)).toBe(true);
    expect(host.sent).toEqual([]);
    panel.dispose();
  });

  it('a hull door opened with no Outside side shows Hull in the Access row until a side is picked', async () => {
    const host = {
      ...stubHost({ kind: 'parts', added: [], removed: [], changed: [9] }),
      design: api.newDesign('spacecraft', 'D'),
      checks: { result: null as api.CheckResult | null },
      onChecks: () => () => undefined,
    };
    const ctx = { units: () => 'm' as const, session: { host } } as never;
    const none = { closed: () => undefined, took: () => undefined };
    const panel = new DoorPanel(ctx, TEXT.door.editTitle, () => 9, doorRun(host as never, [9], READING_VALUES, none, { lazy: true }));
    const run = doorRun(host as never, [9], { ...SLIDE, states: false }, none, { found: [null, null], widthFt: W, lazy: true, hull: true });
    await run.start();
    panel.start(run);
    const root = panel.element as unknown as El;
    const shows = (t: string): boolean => root.all().some((e) => e.textContent === t);
    expect(shows(TEXT.door.hull)).toBe(true);
    expect(shows(TEXT.door.accesses[0])).toBe(false);
    // A side picked: the rebuild reads Hull or not from the sides now, and so do the rows.
    await run.set('front', '4');
    panel.refresh();
    expect(shows(TEXT.door.hull)).toBe(false);
    panel.dispose();
  });

  it("the panel opens reading the opening with its rows grayed; a check result redraws only the lines, so an open dropdown stays", async () => {
    const host = {
      ...stubHost({ kind: 'parts', added: [9], removed: [3], changed: [], notes: ['a note'] }),
      design: api.newDesign('spacecraft', 'D'),
      checks: { result: null as api.CheckResult | null },
      fire: () => undefined as void,
      onChecks(fn: () => void) {
        host.fire = fn;
        return () => undefined;
      },
    };
    const ctx = { units: () => 'm' as const, session: { host } } as never;
    const none = { closed: () => undefined, took: () => undefined };
    const panel = new DoorPanel(ctx, TEXT.door.makeTitle, () => 9, doorRun(host as never, [3], READING_VALUES, none));
    const root = panel.element as unknown as El;
    const texts = (): string[] => root.all().filter((e) => e.tag === 'p').map((e) => e.textContent);
    const selects = (): El[] => root.querySelectorAll('select');
    expect(texts()).toEqual([TEXT.door.reading]);
    expect(selects().length).toBeGreaterThan(0);
    expect(selects().every((e) => e.disabled)).toBe(true);

    const run = doorRun(host as never, [3], SLIDE, none, { found: [null, null], widthFt: W });
    await run.start();
    panel.start(run);
    expect(texts()).toEqual(['a note', TEXT.door.noProblems]);
    expect(selects().every((e) => !e.disabled)).toBe(true);
    const front = selects().find((e) => e.dataset.path === 'front')!;

    host.checks.result = result([['door-switch-unreachable', [9], 'A switch is out of reach']]);
    host.fire();
    expect(texts()).toEqual(['a note', 'A switch is out of reach']);
    // The rows were left as drawn: the same dropdown, not a new one.
    expect(selects().find((e) => e.dataset.path === 'front')).toBe(front);
    host.checks.result = result([]);
    host.fire();
    expect(texts()).toEqual(['a note', TEXT.door.noProblems]);
    expect(selects().find((e) => e.dataset.path === 'front')).toBe(front);
    panel.dispose();
  });
});


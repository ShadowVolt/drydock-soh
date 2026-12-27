// SPDX-License-Identifier: MIT
// The inspect, check and see tools: summary, part lists, measurements, checks, problem explanations, part types, renders.
import { existsSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { box, DesignDocument, PART_TYPES, problemCauses, renderWithDescription, setIgnored, translation } from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import type { ToolDef } from '../src/tool';

const here = dirname(fileURLToPath(import.meta.url));
const resources = resolve(here, '../../../resources');
const find = (name: string): ToolDef => {
  const t = tools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t;
};
const call = (s: Session, name: string, input: unknown = {}) => find(name).handler(s, input);
async function refusal(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error('expected a refusal, got none');
}

/** A hold with a hull round it. */
async function hold(): Promise<Session> {
  const s = new Session(rootedFiles('.'));
  await call(s, 'new_design', { name: 'Poker' });
  await call(s, 'apply_edits', { edits: [{ op: 'addRoom', args: [{ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' }] }] });
  await call(s, 'add_part_of_type', { type: 'Hull', geom: { faces: box([-1, -1, -1], [13, 11, 9]) } });
  return s;
}
/** The hold with its room void pushed 3 ft through the wall: a void-past-wall problem, which has a repair. */
async function poker(): Promise<Session> {
  const s = await hold();
  const v = s.requireDoc('test').design.parts.find((p) => p.type === PART_TYPES.RoomVoid)!;
  await call(s, 'transform_parts', { ids: [v.id], matrix: translation([3, 0, 0]) });
  return s;
}
const PNG = [0x89, 0x50, 0x4e, 0x47];

describe('check and explain_problem', () => {
  it('check lists a known problem with its repair id, severity and parts', async () => {
    const s = await poker();
    const r = await call(s, 'check', { details: true });
    expect(r.text).toMatch(/void-past-wall/);
    expect(r.text).toMatch(/repair: shrink-void-inside-room/);
    expect(r.text).toMatch(/parts 2, 1/);
    expect(r.text).toMatch(/\d+ errors?, \d+ warnings?/);
  });

  it('check answers first whether the ship is ready, then with a line a cause, whose number explain_problem takes', async () => {
    const s = await poker();
    const { text } = await call(s, 'check');
    expect(text).toMatch(/^Not ready for the game: \d+ causes? to mend first\.$/m);
    expect(text).toMatch(/^- #\d+ void-past-wall \((goes wrong in play|only shows)\): .* Up to [\d.]+ ft\. \[repair: shrink-void-inside-room\]$/m);
    expect(text).not.toMatch(/success|memory-size/);
    expect(text).toMatch(/^\d+ details? nobody would notice in play\.$/m);
    const n = /#(\d+) void-past-wall/.exec(text)![1]!;
    expect((await call(s, 'check', { details: true })).text).toContain(`#${n} void-past-wall`);
  });

  it('check leaves out what the user ignores, says how many, and lists them on asking', async () => {
    const s = await poker();
    const { design, companion } = s.requireDoc('test');
    const cause = problemCauses(design, companion, s.lastProblems).causes.find((c) => c.id === 'void-past-wall')!;
    await s.companionEdit(setIgnored(cause.ignore.all, true));
    for (const input of [{}, { details: true }]) {
      const { text } = await call(s, 'check', input);
      expect(text).not.toMatch(/^- #\d+ void-past-wall/m);
      expect(text).toMatch(/^1 cause the user ignores isn't listed or counted: check with ignored: true lists it\.$/m);
    }
    expect((await call(s, 'check', { ignored: true })).text).toMatch(/^The user ignores 1 cause .*\n- #\d+ void-past-wall .* The whole kind is ignored\.$/);
  });

  it('check does not move the baseline the next edit is measured against', async () => {
    const s = await poker();
    const before = s.lastProblems;
    await call(s, 'check', { shape_notes: true });
    expect(s.lastProblems).toBe(before);
  });

  it('check refuses when no design is open', async () => {
    expect(await refusal(call(new Session(rootedFiles('.')), 'check'))).toMatch(/no design is open/);
  });

  it('explain_problem by the number check printed gives title, detail, fix and parts', async () => {
    const s = await poker();
    const text = (await call(s, 'check')).text;
    const key = /#(\d+) void-past-wall/.exec(text)?.[1];
    expect(key).toBeTruthy();
    const r = await call(s, 'explain_problem', { key: `#${key}` });
    expect(r.text).toMatch(/void-past-wall/);
    expect(r.text).toContain(s.lastProblems.find((p) => p.id === 'void-past-wall')!.detail);
    expect(r.text).toMatch(/What to do:/);
    expect(r.text).toMatch(/Parts: 2, 1/);
    expect(r.text).toMatch(/Repair: shrink-void-inside-room/);
  });

  it('check prints a short handle for each problem and no key JSON', async () => {
    const s = await poker();
    const text = (await call(s, 'check')).text;
    expect(text).not.toMatch(/key:/);
    expect(text).not.toMatch(/\[\[/);
    expect(text).toMatch(/^- #\d+ void-past-wall/m);
  });

  it('explain_problem takes the handle check printed, also after paging', async () => {
    const s = await poker();
    const full = (await call(s, 'check')).text;
    const n = /#(\d+) void-past-wall/.exec(full)![1]!;
    const direct = await call(s, 'explain_problem', { key: `#${n}` });
    expect(direct.text).toMatch(/void-past-wall/);
    expect(direct.text).toMatch(/What to do/);
    // Page past the first problems: the same problem keeps its number.
    const paged = (await call(s, 'check', { offset: Number(n) - 1, limit: 1 })).text;
    expect(paged).toMatch(new RegExp(`#${n} void-past-wall`));
    expect((await call(s, 'explain_problem', { key: `#${n}` })).text).toBe(direct.text);
    // A severity filter keeps the numbers too.
    const warn = (await call(s, 'check', { severity: 'warning' })).text;
    expect(warn).toMatch(new RegExp(`#${n} void-past-wall`));
  });

  it('explain_problem still takes the full problem key', async () => {
    const s = await poker();
    await call(s, 'check');
    const { problemKey } = await import('@drydock-soh/core/api');
    const p = s.lastProblems.find((q) => q.id === 'void-past-wall')!;
    expect((await call(s, 'explain_problem', { key: problemKey(p) })).text).toMatch(/void-past-wall/);
  });

  it('a handle refuses after the design changed, and says to run check again', async () => {
    const s = await poker();
    const n = /#(\d+) void-past-wall/.exec((await call(s, 'check')).text)![1]!;
    await call(s, 'apply_edits', { edits: [{ op: 'addRoom', args: [{ box: [[30, 0, 0], [34, 4, 4]] }, { name: 'Closet' }] }] });
    expect(await refusal(call(s, 'explain_problem', { key: `#${n}` }))).toMatch(/design changed.*run check again/is);
  });

  it('a handle refuses before any check, and a number past the list', async () => {
    const s = await poker();
    expect(await refusal(call(s, 'explain_problem', { key: '#1' }))).toMatch(/run check/i);
    await call(s, 'check');
    expect(await refusal(call(s, 'explain_problem', { key: '#9999' }))).toMatch(/no problem #9999.*run check/is);
  });

  it('check always lists the operator notes, which explain_problem takes, and leaves lastProblems alone', async () => {
    const s = await poker();
    await call(s, 'add_part_of_type', { type: 'StationHelm', geom: { at: [6, 7, 2.4], facing: [0, 1, 0] }, opts: { operator: { height: 0 } } });
    const { operatorNotes } = await import('@drydock-soh/core/api');
    const notes = operatorNotes(s.requireDoc('t').design);
    expect(notes.map((n) => n.id)).toContain('operator-seated-at-floor');
    await call(s, 'check');
    const before = s.lastProblems;
    const text = (await call(s, 'check', { details: true })).text;
    expect(s.lastProblems).toBe(before);
    for (const n of notes) expect(text).toContain(n.id);
    {
      const h = new RegExp(`#(\\d+) ${notes[0]!.id}`).exec(text)![1]!;
      expect((await call(s, 'explain_problem', { key: `#${h}` })).text).toMatch(new RegExp(notes[0]!.id));
    }
  });

  it('check has no operator_notes field any more', async () => {
    const s = await poker();
    expect(await refusal(call(s, 'check', { operator_notes: true }))).toMatch(/check: there is no field "operator_notes"/);
  });

  it("an edit's delta now includes operator notes", async () => {
    const s = await poker();
    const r = await call(s, 'add_part_of_type', { type: 'StationHelm', geom: { at: [6, 7, 2.4], facing: [0, 1, 0] }, opts: { operator: { height: 0 } } });
    expect(r.delta!.added.map((p) => p.id)).toContain('operator-seated-at-floor');
    expect(s.lastProblems.map((p) => p.id)).toContain('operator-seated-at-floor');
  });

  it('a check with find_shape_faults does not renumber the regular problems either', async () => {
    const s = await poker();
    const plain = (await call(s, 'check', { limit: 200 })).text;
    const shaped = (await call(s, 'check', { shape_notes: true, limit: 200 })).text;
    const lines = plain.split('\n').filter((l) => /^- #\d+ /.test(l));
    expect(lines.length).toBeGreaterThan(0);
    for (const l of lines) {
      const [, n, id] = /^- #(\d+) (\S+)/.exec(l)!;
      expect(shaped).toMatch(new RegExp(`- #${n} ${id} `));
    }
    const n = /#(\d+) void-past-wall/.exec(plain)![1]!;
    expect((await call(s, 'explain_problem', { key: `#${n}` })).text).toMatch(/void-past-wall/);
  });

  it("counts what is wrong inside and names the worst rooms, on the first page, out of the lines the answer had; explain_problem takes the numbers", async () => {
    const s = new Session(rootedFiles('.'));
    await call(s, 'new_design', {});
    for (const [name, x] of [['Galley', 0], ['Mess', 3], ['Hold', 40]] as const) await call(s, 'add_room', { name, size: [12, 10, 8], at: [x, 0, 0], walls: 'none', light: 'Dim' });
    const { text } = await call(s, 'check', { details: true });
    expect(text).toMatch(/^Inside, which never blocks Finalize: \d+ errors?, \d+ warnings?, \d+ notes?, in 3 rooms\./m);
    const n = /^- Galley: #(\d+) (.+?)(?: And \d+ more\.)?$/m.exec(text)!;
    expect((await call(s, 'explain_problem', { key: `#${n[1]}` })).text).toContain(n[2]!);
    expect(text.split('\n').filter((l) => /^- /.test(l) || l.startsWith('Inside')).length).toBeLessThanOrEqual(40);
    expect((await call(s, 'check', { offset: 1 })).text).not.toContain('Inside, which');
  });

  it('explain_problem refuses a key no problem has, and says what to do', async () => {
    const s = await poker();
    expect(await refusal(call(s, 'explain_problem', { key: 'nonsense' }))).toMatch(/no problem has the key.*check/s);
  });
});

describe('render_view', () => {
  it('returns a PNG with the description the core wrote for it', async () => {
    const s = await hold();
    const r = await call(s, 'render_view', { view: 'top', size: 256 });
    expect(r.images).toHaveLength(1);
    expect([...r.images![0]!.png.slice(0, 4)]).toEqual(PNG);
    const want = renderWithDescription(s.requireDoc('t').design, { view: 'top', size: 256 });
    expect(r.images![0]!.description).toBe(want.description);
    expect(r.images![0]!.description).toMatch(/top/);
  });

  it('puts the description in the text too, so a host that prints only text still gives it to a model without vision', async () => {
    const s = await hold();
    const one = await call(s, 'render_view', { view: 'top', size: 256 });
    expect(one.text).toContain(one.images![0]!.description);
    const sheet = await call(s, 'render_view', { views: ['top', 'front'], size: 128 });
    expect(sheet.text).toContain(sheet.images![0]!.description);
  });

  it('makes a contact sheet from a list of views, with its description', async () => {
    const s = await hold();
    const r = await call(s, 'render_view', { views: ['top', 'front'], size: 128 });
    expect(r.images).toHaveLength(1);
    expect([...r.images![0]!.png.slice(0, 4)]).toEqual(PNG);
    expect(r.images![0]!.description).toMatch(/top/);
    expect(r.images![0]!.description).toMatch(/front/);
  });

  it('refuses a view name it does not have, listing the ones it does, and view given with views', async () => {
    const s = await hold();
    expect(await refusal(call(s, 'render_view', { view: 'sideways' }))).toMatch(/three-quarter/);
    expect(await refusal(call(s, 'render_view', { view: 'top', views: ['front'] }))).toMatch(/either/);
  });
});

describe('get_design_summary', () => {
  it('names the hull size, the room and station counts and the problems by severity', async () => {
    const s = await hold();
    await call(s, 'add_part_of_type', { type: 'StationHelm', geom: { at: [3, 5, 2], facing: [1, 0, 0], up: [0, 0, 1] } });
    const r = await call(s, 'get_design_summary');
    expect(r.text).toMatch(/Poker/);
    expect(r.text).toMatch(/Hull: 14 x 12 x 10 ft/);
    expect(r.text).toMatch(/Rooms: 1/);
    expect(r.text).toMatch(/Stations: 1/);
    expect(r.text).toMatch(/Problems: \d+ errors?, \d+ warnings?, \d+ notes?/);
  });

  for (const [name, file] of [
    ['Lancer, the largest design the core tests load (3.3 MB)', join(resources, 'Lancer.SoH')],
    ['Atlantis, the largest in the game archive', join(resources, 'Shores-of-Hazeron-v.7b2/Blueprints/Spacecraft/Atlantis.SoH')],
  ] as const) {
    it.skipIf(!existsSync(file))(`fits in 4,000 characters for ${name}`, async () => {
      const s = new Session(rootedFiles(dirname(file)));
      await call(s, 'open_design', { path: file });
      const r = await call(s, 'get_design_summary');
      expect(r.text.length).toBeLessThanOrEqual(4000);
      expect(r.text).toMatch(/Rooms: \d+/);
      expect(r.text).toMatch(/Hull: /);
    }, 60_000);
  }

  it('names the file and the project folder first', async () => {
    const s = await hold();
    expect((await call(s, 'get_design_summary')).text.split('\n').slice(0, 2)).toEqual([expect.stringMatching(/^File: none yet(, unsaved changes)?$/), 'Project folder: none']);
    s.path = join(resources, 'Ship.SoH');
    s.projectRoot = resources;
    const lines = (await call(s, 'get_design_summary')).text.split('\n');
    expect(lines[0]!.startsWith(`File: ${s.path}`)).toBe(true);
    expect(lines[1]).toBe(`Project folder: ${resources}`);
  });

  it('refuses when no design is open', async () => {
    expect(await refusal(call(new Session(rootedFiles('.')), 'get_design_summary'))).toMatch(/no design is open/);
  });
});

describe('check output size', () => {
  const lancer = join(resources, 'Lancer.SoH');
  // 11,000 since the door checks (door builder plan, Task 6): Lancer's 17 game-made doors add 38 notes and warnings
  // (empty and missing states, unset switches), about 2,700 characters; it was 9,000.
  it.skipIf(!existsSync(lancer))('check on Lancer lists all its problems in under 11,000 characters', async () => {
    const s = new Session(rootedFiles(dirname(lancer)));
    await call(s, 'open_design', { path: lancer });
    const r = await call(s, 'check', { limit: 200 });
    expect(r.text.length).toBeLessThan(11000);
  }, 60_000);
});

describe('list_parts, get_part and measure', () => {
  it('list_parts lists every part, and filters by type name, number and group', async () => {
    const s = await hold();
    const all = await call(s, 'list_parts');
    expect(all.text).toMatch(/3 parts/);
    expect(all.text).toMatch(/RoomVoid/);
    const rooms = await call(s, 'list_parts', { type: 'Room' });
    expect(rooms.text).toMatch(/1 part/);
    expect(rooms.text).not.toMatch(/Hull/);
    expect((await call(s, 'list_parts', { type: '72' })).text).toMatch(/RoomVoid/);
    expect((await call(s, 'list_parts', { group: 'Hold' })).text).toMatch(/2 parts/);
    expect(await refusal(call(s, 'list_parts', { type: 'Nonsense' }))).toMatch(/Nonsense/);
  });

  it('readInput refuses a number, a whole number and a list of the wrong kind, naming the field', async () => {
    const s = await hold();
    expect(await refusal(call(s, 'list_parts', { limit: 'ten' }))).toMatch(/limit must be a whole number/);
    expect(await refusal(call(s, 'list_parts', { limit: 1.5 }))).toMatch(/limit must be a whole number/);
    expect(await refusal(call(s, 'measure', { from: 'a', to: [1, 2, 3] }))).toMatch(/from must be a list/);
    expect(await refusal(call(s, 'render_view', { views: 'top' }))).toMatch(/views must be a list/);
  });

  it('list_parts shows names and flags and filters hidden and locked', async () => {
    const s = await hold();
    const doc = s.requireDoc('t');
    const [a, b] = doc.design.parts.map((p) => p.id);
    await call(s, 'hide_or_lock_parts', { ids: [a], flags: { hidden: true } });
    await call(s, 'hide_or_lock_parts', { ids: [b], flags: { locked: true } });
    await call(s, 'name_part', { id: a, name: 'Bridge' });
    const all = (await call(s, 'list_parts')).text.split('\n');
    const rowA = all.find((l) => l.startsWith(`${a} `))!;
    expect(rowA).toMatch(new RegExp(`^${a} "Bridge" \\w+.*, hidden$`));
    expect(all.find((l) => l.startsWith(`${b} `))).toMatch(/, locked$/);
    const hidden = await call(s, 'list_parts', { hidden: true });
    expect(hidden.text).toMatch(/^1 part, hidden\./);
    expect(hidden.text.split('\n').slice(1)).toEqual([rowA]);
    expect((await call(s, 'list_parts', { hidden: false })).text).toMatch(/^2 parts, not hidden\./);
    expect((await call(s, 'list_parts', { locked: true })).text.split('\n')).toHaveLength(2);
    expect((await call(s, 'list_parts', { locked: false, hidden: false })).text).toMatch(/^1 part, not hidden, not locked\./);
  });

  it('get_part says hidden and locked in words, keeps the raw bits for others, and gives the name', async () => {
    const s = await hold();
    const room = s.requireDoc('t').design.parts.find((p) => p.type === PART_TYPES.Room)!;
    await call(s, 'hide_or_lock_parts', { ids: [room.id], flags: { hidden: true, locked: true } });
    await call(s, 'name_part', { id: room.id, name: 'Main hold' });
    const r = (await call(s, 'get_part', { id: room.id })).text;
    expect(r).toMatch(/^Name: "Main hold"$/m);
    expect(r).toMatch(/^Hidden in the designer$/m);
    expect(r).toMatch(/^Locked in the designer$/m);
    expect(r).not.toMatch(/Header bits/);
    // Another bit (omit) keeps the raw line.
    const { design: d, companion } = s.requireDoc('t');
    // The omit bit as the game's designer sets it: no edit here sets it, so the design is made with it.
    const parts = d.parts.map((p) => (p.id === room.id ? { ...p, header: { ...p.header, bits: 0x05 } } : p));
    s.attach(new DesignDocument({ ...d, parts } as never, { companion: companion as never }), null, { companionUnreadable: false });
    const o = (await call(s, 'get_part', { id: room.id })).text;
    expect(o).toMatch(/^Header bits: 5$/m);
    expect(o).not.toMatch(/in the designer/);
  });

  it('list_parts pages long lists and says how to get the rest', async () => {
    const s = await hold();
    const r = await call(s, 'list_parts', { limit: 1 });
    expect(r.text).toMatch(/showing 1 of 3/);
    expect(r.text).toMatch(/offset 1/);
    expect((await call(s, 'list_parts', { limit: 1, offset: 2 })).text).toMatch(/Hull/);
  });

  it('get_part gives a part its header, bounds and settings; refuses an id the design has not', async () => {
    const s = await hold();
    const room = s.requireDoc('t').design.parts.find((p) => p.type === PART_TYPES.Room)!;
    const r = await call(s, 'get_part', { id: room.id });
    expect(r.text).toMatch(new RegExp(`Part ${room.id}: Room`));
    expect(r.text).toMatch(/Group: Hold/);
    expect(r.text).toMatch(/Bounds: \(0, 0, 0\) to \(12, 10, 8\)/);
    expect(r.text).toMatch(/light: Bright \(1\)/);
    expect(await refusal(call(s, 'get_part', { id: 999 }))).toMatch(/no part 999/);
  });

  it("measure gives a part's bounds, the distance between two points and the headroom at a point", async () => {
    const s = await hold();
    const room = s.requireDoc('t').design.parts.find((p) => p.type === PART_TYPES.Room)!;
    expect((await call(s, 'measure', { part: room.id })).text).toMatch(/size 12 x 10 x 8 ft/);
    expect((await call(s, 'measure', { from: [0, 0, 0], to: [3, 4, 0] })).text).toMatch(/Distance 5 ft/);
    const h = await call(s, 'measure', { at: [6, 5, 3] });
    expect(h.text).toMatch(/Height above the floor/);
    expect(h.text).toMatch(/Ceiling/);
    expect((await call(s, 'measure', {})).text).toMatch(/Design bounds/);
    expect(await refusal(call(s, 'measure', { from: [0, 0, 0] }))).toMatch(/both from and to/);
    expect(await refusal(call(s, 'measure', { at: [1, 2] }))).toMatch(/three numbers/);
  });
});

describe('check_rooms_in_hull', () => {
  it('lists the rooms when the interior fits, and the vertices outside the hull when it does not', async () => {
    const s = await hold();
    expect((await call(s, 'check_rooms_in_hull')).text).toMatch(/Hold/);
    const out = new Session(rootedFiles('.'));
    await call(out, 'new_design');
    await call(out, 'apply_edits', { edits: [{ op: 'addRoom', args: [{ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' }] }] });
    await call(out, 'add_part_of_type', { type: 'Hull', geom: { faces: box([4, 4, 4], [8, 8, 6]) } });
    const r = await call(out, 'check_rooms_in_hull');
    expect(r.text).toMatch(/does not fit/i);
    expect(r.text).toMatch(/Hold: \d+ vertices? outside the hull/);
  });
});

describe('part type tools', () => {
  it('list_part_types names every type with its family, and filters by family', async () => {
    const s = new Session(rootedFiles('.'));
    const all = await call(s, 'list_part_types');
    expect(all.text).toMatch(/\b5 Room \(mesh\)/);
    expect(all.text).toMatch(/\b72 RoomVoid/);
    const voids = await call(s, 'list_part_types', { family: 'void' });
    expect(voids.text).toMatch(/RoomVoid/);
    expect(voids.text).not.toMatch(/\b5 Room \(/);
    expect(await refusal(call(s, 'list_part_types', { family: 'wibble' }))).toMatch(/families are/);
  });

  it('describe_part_type gives purpose, requirements, placement and settings, by name or number', async () => {
    const s = new Session(rootedFiles('.'));
    const r = await call(s, 'describe_part_type', { type: 'Room' });
    expect(r.text).toMatch(/Room \(type 5\)/);
    expect(r.text).toMatch(/Needs:/);
    expect(r.text).toMatch(/light/);
    expect((await call(s, 'describe_part_type', { type: '5' })).text).toBe(r.text);
    expect(await refusal(call(s, 'describe_part_type', { type: 'Nonsense' }))).toMatch(/Nonsense/);
  });
});

describe('the inspect tools are listed', () => {
  it('every one is in the tool list once', () => {
    for (const n of ['get_design_summary', 'list_parts', 'get_part', 'measure', 'check_rooms_in_hull', 'check', 'explain_problem', 'list_part_types', 'describe_part_type', 'render_view']) {
      expect(tools.filter((t) => t.name === n), n).toHaveLength(1);
    }
  });
});

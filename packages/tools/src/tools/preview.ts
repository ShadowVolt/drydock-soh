// SPDX-License-Identifier: MIT
// Claude's walk of the crew: Preview's run (rust: preview/run.rs), played with nobody pressing anything, and read at the end by the
// crew's list (preview/crew/list.rs). The answer counts who got to a station and says each trouble once, with who had it, the part
// and the place. It is never a line a tick, and the design is not changed.
import { EMPTY_COMPANION, getPart, partName, partTypeName } from '@drydock-soh/core/api';
import { op, SohError, type PreviewGoal, type PreviewPerson, type PreviewTrouble } from '@drydock-soh/core-rs';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';

const SECONDS_DEFAULT = 180;
const SECONDS_MOST = 600;
/** After this much, a walk ends as soon as everyone is at a station or stays put. */
const SECONDS_LEAST = 30;
/** The list is looked at so often, in seconds of the ship's time. */
const SECONDS_STEP = 10;
/** The ship's ticks in a second (rust: preview/given.rs PLAYER_TICK_MS). */
const TICKS_A_SECOND = 100;
/** The user's edits and saves get their turn after so much of the ship's time, in ticks, and a walk ends after so long, in ms. */
const TICKS_A_TURN = TICKS_A_SECOND;
const MOST_MS = 30_000;
/** Lets whatever waits on this thread run: the user's edits, undo and saves in the app. */
export const otherWork = (): Promise<void> => new Promise((r) => setTimeout(r, 0));
/** The most names in a line, and the most lines of one kind: the rest is counted. */
const NAMES = 6;
const LINES = 15;

type Named = (part: number) => string;
type Told = PreviewPerson['troubles'][number];

const ROLES: Readonly<Record<PreviewPerson['role'], string>> = { officer: 'Officer', crew: 'Crew', troop: 'Troop', passenger: 'Passenger' };
const who = (p: PreviewPerson): string => `${ROLES[p.role]} ${p.number}`;
const some = (names: readonly string[]): string => (names.length > NAMES ? `${names.slice(0, NAMES).join(', ')} and ${names.length - NAMES} more` : names.join(', '));
const few = (lines: readonly string[]): string[] => (lines.length > LINES ? [...lines.slice(0, LINES), `- and ${lines.length - LINES} more like these`] : [...lines]);
const settled = (p: PreviewPerson): boolean => p.doing.kind === 'at' || p.doing.kind === 'stays';

const goal = (g: PreviewGoal, named: Named): string => (g.kind === 'room' ? `room "${g.room}"` : `${g.kind === 'door' ? 'door' : g.kind} ${named(g.part)}`);

function trouble(w: PreviewTrouble, named: Named): string {
  switch (w.kind) {
    case 'stuck':
      return `stuck against ${w.part === null ? 'something with no part' : named(w.part)} at (${w.at.map((x) => Math.round(x * 10) / 10).join(', ')}) ft`;
    case 'noWay':
      return `no walk path to ${goal(w.to, named)}${w.part === null ? '' : `; the search ended at ${named(w.part)}`}`;
    case 'liftWaits':
      return `had to wait for lift ${named(w.part)}`;
    case 'liftFailed':
      return `lift ${named(w.part)} failed (${w.what})`;
    case 'doorShut':
      return `door ${named(w.part)} stayed shut`;
    case 'tooLong':
      return `gave up on the way to ${goal(w.to, named)}, after too long`;
    case 'stationTaken':
      return `station ${named(w.part)} was taken by someone else`;
    case 'noStation':
      return 'no station is free for them';
    case 'leftShip':
      return 'left the ship and was put back at their berth';
  }
}

/** Each trouble once, by what it is and its part: who had it, the most times one of them did, and the place as it was met last. */
function troubleLines(rows: readonly PreviewPerson[], over: boolean, named: Named): string[] {
  const all = new Map<string, { last: Told; who: string[]; times: number }>();
  for (const p of rows) {
    for (const t of p.troubles) {
      if (t.over !== over) continue;
      // Where one stood differs a little from one to the next, against the same part.
      const key = JSON.stringify(t.what.kind === 'stuck' ? [t.what.kind, t.what.part] : t.what);
      const had = all.get(key);
      if (!had) all.set(key, { last: t, who: [who(p)], times: t.times });
      else {
        had.who.push(who(p));
        had.times = Math.max(had.times, t.times);
        if (t.last > had.last.last) had.last = t;
      }
    }
  }
  return [...all.values()].sort((a, b) => b.who.length - a.who.length).map((x) => `- ${trouble(x.last.what, named)}: ${some(x.who)}${x.times > 1 ? ` (up to ${x.times} times)` : ''}`);
}

/** Why a walk ended before the ship time asked for. */
type Cut = 'changed' | 'time';
const cutWords = (cut: Cut, walked: number, asked: number): string =>
  `Cut short after ${walked} of ${asked} s of ship time: ` +
  (cut === 'changed' ? 'the design changed while the walk ran. This is what was found on the design as it was. Call again.'
    : `it had run for ${MOST_MS / 1000} s of real time. This is what was found so far; those still on their way may yet arrive.`);

function answer(rows: readonly PreviewPerson[], seconds: number, named: Named, cut: string | null): string {
  const head = `Crew walk, ${seconds} s of ship time: the ship on the ground with its power off, default human bodies, the user aboard as commander.` + (cut === null ? '' : `\n${cut}`);
  if (!rows.length) return `${head}\nNobody is aboard: the crew comes from berths, one person a berth.`;
  const working = rows.filter((p) => p.role !== 'passenger');
  const passengers = rows.filter((p) => p.role === 'passenger');
  const out = [head, `At a station: ${working.filter((p) => p.doing.kind === 'at').length} of ${working.length} officers, crew and troops.`];
  if (passengers.length) out.push(`Passengers: ${passengers.length}, ${passengers.filter(settled).length} of them settled.`);

  // Those who aren't there and have no open trouble to say why.
  const rest = working.filter((p) => p.doing.kind !== 'at' && p.troubles.every((t) => t.over));
  const still = (doing: PreviewPerson['doing']): string =>
    doing.kind === 'goingTo' ? `going to ${goal(doing.to, named)}` : doing.kind === 'waitsForLift' ? `waiting for lift ${named(doing.part)}` : { looks: 'choosing a station', naps: 'waiting to try again', stays: 'staying put', at: '' }[doing.kind];
  if (rest.length) out.push('Not at a station, with no open trouble:', ...few(rest.map((p) => `- ${who(p)}: ${still(p.doing)}`)));

  const open = troubleLines(rows, false, named);
  const past = troubleLines(rows, true, named);
  if (open.length) out.push('Troubles they did not get past:', ...few(open));
  if (past.length) out.push('Troubles they got past:', ...few(past));
  if (!open.length && !past.length) out.push('No troubles.');
  return out.join('\n');
}

const WALK_FIELDS = {
  seconds: { type: 'integer', description: `how much ship time the crew get, ${SECONDS_LEAST} to ${SECONDS_MOST}; ${SECONDS_DEFAULT} when left out. The walk ends sooner when everyone has settled, after ${MOST_MS / 1000} s of real time, or when the design changes; the answer says how far it came` },
} as const;

const walkCrewTool: ToolDef = {
  name: 'walk_crew',
  description:
    "Runs the ship by the game's rules with a person at every berth, and tells how many got to a station and each thing that stopped someone (stuck, no walk path, a lift, a shut door, no free station), with its part and place. " +
    'Use it after laying out berths, stations, doors, lifts or walk paths. Changes nothing.',
  inputSchema: objectSchema(WALK_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const { seconds = SECONDS_DEFAULT } = readInput('walk_crew', WALK_FIELDS, input);
    if (seconds < SECONDS_LEAST || seconds > SECONDS_MOST) throw new ToolRefused(`walk_crew: seconds must be from ${SECONDS_LEAST} to ${SECONDS_MOST}`);
    const doc = s.requireDoc('walk_crew');
    const d = doc.design;
    const named: Named = (id) => {
      const part = getPart(d, id);
      const name = partName(doc.companion, id);
      return `${id}${name === null ? '' : ` ${JSON.stringify(name)}`}${part ? ` (${partTypeName(part.type)})` : ''}`;
    };

    let run: number | null = null;
    try {
      run = op('preview.enter', {
        on: { design: d, companion: EMPTY_COMPANION } as never,
        choices: { setting: 'ground', powerOn: false, view: 'first', body: null, keys: 'classic', starlight: null },
        eye: [0, 0, 0],
        toward: [0, 1, 0],
        lookedAt: null,
        aboard: true,
      }).run;
      const began = performance.now();
      const still = new Uint32Array(TICKS_A_TURN);
      const no = new Int32Array(TICKS_A_TURN);
      let walked = 0;
      let rows: readonly PreviewPerson[] = [];
      let cut: Cut | null = null;
      while (cut === null) {
        op('preview.step', { run, held: still, turn: no, look: no, does: [] });
        walked += TICKS_A_TURN / TICKS_A_SECOND;
        const looks = walked % SECONDS_STEP === 0 || walked >= seconds;
        if (looks) rows = op('preview.crew', { run }).rows;
        if (walked >= seconds || (looks && walked >= SECONDS_LEAST && rows.every(settled))) break;
        await otherWork();
        // Throws where the user opened another design.
        if (s.requireDoc('walk_crew').design !== d) cut = 'changed';
        else if (performance.now() - began >= MOST_MS) cut = 'time';
      }
      if (cut !== null) rows = op('preview.crew', { run }).rows;
      return { text: answer(rows, walked, named, cut === null ? null : cutWords(cut, walked, seconds)) };
    } catch (e) {
      if (e instanceof SohError) throw new ToolRefused(`walk_crew: ${e.message}`);
      throw e;
    } finally {
      if (run !== null) op('preview.leave', { run });
    }
  },
};

export const previewTools: readonly ToolDef[] = [walkCrewTool];

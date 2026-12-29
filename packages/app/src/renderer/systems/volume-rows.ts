// SPDX-License-Identifier: MIT
// The Systems tab's volume rows (Systems S1 Task 5): which rows show and in what order, what each row's own figure is, how
// a typed value is read, and the drag that makes one undo step. No DOM here; the workspace draws what this decides. The
// math (the game's rule that moves the other volumes) stays in the worker and core: a drag only sends setVolumes.
import * as api from '@drydock-soh/core/api';
import type { SystemsView } from '../../shared/doc-protocol';
import { SYSTEM_MARKER_KEYS, type SystemMarkerKey } from '../../shared/mods/protocol';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../worker-host';

/** A number with its digits in threes ("1,250,000"). */
export function groupDigits(n: number): string {
  return Math.round(n).toLocaleString('en-US');
}

/** What reading a typed volume gave: the whole number, or why the text was refused. */
export type Typed = { ok: true; value: number } | { ok: false; why: 'notNumber' | 'separators' };

/** Thousands groups: one to three digits, none of them a leading zero (zero can't head a thousands group, so "0.500.000" is no grouping), then groups of three. */
const GROUPED = /^[1-9]\d{0,2}([.,])\d{3}(\1\d{3})*$/;

/**
 * A typed volume, as the person meant it. Volumes are whole m³, so a decimal is rounded and the value is held between 0
 * and `max`. Spaces group digits ("1 250 000"). A comma or a dot is read by these rules, and any other use is refused
 * with `separators`, never read as something else:
 * - Both kinds present: the one that comes last is the decimal mark (once), the other marks thousands ("1.250,5", "1,250.5").
 * - One kind more than once: it marks thousands, in threes ("1.250.000", "1,250,000"); a first group of zero is no group ("0.500.000" is refused).
 * - A comma once, then exactly three digits: thousands, as the field itself shows them ("1,250").
 * - A dot once, then exactly three digits: refused, as it could be 1250 or 1.25 ("1.250").
 * - Either of those after nothing but zeros ("0,500", "0.500"): a decimal, as zero can't head a thousands group.
 * - Otherwise a comma or a dot once is a decimal mark ("12,5", "12.6").
 * Text that holds no number at all is `notNumber`.
 */
export function readTyped(text: string, max: number): Typed {
  const t = text.replace(/[\s\u00a0\u202f]/g, '');
  if (!/^\d[\d.,]*$/.test(t)) return { ok: false, why: 'notNumber' };
  const bad: Typed = { ok: false, why: 'separators' };
  const commas = (t.match(/,/g) ?? []).length;
  const dots = (t.match(/\./g) ?? []).length;
  let plain: string;
  if (commas === 0 && dots === 0) plain = t;
  else if (commas > 0 && dots > 0) {
    const mark = t.lastIndexOf(',') > t.lastIndexOf('.') ? ',' : '.';
    const group = mark === ',' ? '.' : ',';
    const at = t.lastIndexOf(mark);
    const whole = t.slice(0, at);
    if ((mark === ',' ? commas : dots) !== 1 || whole.includes(mark) || !GROUPED.test(whole)) return bad;
    if (!/^\d+$/.test(t.slice(at + 1))) return bad;
    plain = `${whole.split(group).join('')}.${t.slice(at + 1)}`;
  } else if (commas + dots > 1) {
    if (!GROUPED.test(t)) return bad;
    plain = t.replace(/[.,]/g, '');
  } else {
    const at = t.search(/[.,]/);
    const sep = t[at]!;
    const after = t.slice(at + 1);
    if (after === '' || at === 0) return bad;
    if (after.length === 3 && at <= 3 && !/^0+$/.test(t.slice(0, at))) {
      if (sep === '.') return bad;
      plain = t.replace(',', '');
    } else plain = t.replace(',', '.');
  }
  const n = Math.round(Number(plain));
  if (!Number.isFinite(n)) return { ok: false, why: 'notNumber' };
  return { ok: true, value: Math.min(Math.max(n, 0), Math.max(0, max)) };
}

/** A typed volume (see readTyped); null when the text was refused, so the caller puts the old value back. */
export function parseTyped(text: string, max: number): number | null {
  const r = readTyped(text, max);
  return r.ok ? r.value : null;
}

/**
 * The rows in the order the game's Design Properties lists them (OpenShoresMain@1c4a45c
 * src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:585-664): the hull volume total (not a row here), then
 * Framework, Armor, Capacitor, Cryo, Fuel, Hold, Life support, Maneuver drive, Power plant, Sensors (when shown, :626),
 * Shields (when shown, :633), then the FTL drives (:641-647), then the bays (:658-664). The game walks a QHash for the
 * drives and the bays, which has no stable order, so those two keep part-id order. The game's report (report-text)
 * keeps its own order.
 */
const FIXED: readonly api.VolumeKey[] = ['framework', 'armor', 'capacitor', 'cryo', 'fuel', 'hold', 'lifeSupport', 'maneuverDrive', 'powerPlant', 'sensors', 'shields'];

/** Fixed volume keys corresponding to canonical `SYSTEM_MARKER_KEYS` (`ftl` matches any `ftl:<id>` row). */
export const SYSTEM_MARKER_BY_VOLUME: Readonly<Partial<Record<api.VolumeKey, SystemMarkerKey>>> = {
  powerPlant: 'power',
  shields: 'shields',
  capacitor: 'capacitor',
  maneuverDrive: 'maneuver',
  sensors: 'sensors',
  lifeSupport: 'life_support',
  fuel: 'fuel',
  hold: 'hold',
};

/** Maps a volume row key (including `ftl:<id>`) to its canonical `#osm1-x-sys-<key>` marker key, if any. */
export function systemMarkerKeyForVolume(key: api.VolumeKey): SystemMarkerKey | null {
  if (key.startsWith('ftl:')) return 'ftl';
  return SYSTEM_MARKER_BY_VOLUME[key] ?? null;
}

export interface SystemMarkerRowEntry {
  readonly key: SystemMarkerKey;
  readonly volumeKey: api.VolumeKey | null;
  readonly hasVolumeRow: boolean;
}

/**
 * Returns row descriptors for all 9 canonical `SYSTEM_MARKER_KEYS` in canonical order, indicating whether
 * each key is already backed by a visible volume row in `rows`.
 */
export function systemMarkerEntries(rows: readonly Pick<VolumeRow, 'key'>[]): SystemMarkerRowEntry[] {
  const byMarker = new Map<SystemMarkerKey, api.VolumeKey>();
  for (const r of rows) {
    const mk = systemMarkerKeyForVolume(r.key);
    if (mk && !byMarker.has(mk)) byMarker.set(mk, r.key);
  }
  return SYSTEM_MARKER_KEYS.map((key) => {
    const volumeKey = byMarker.get(key) ?? null;
    return { key, volumeKey, hasVolumeRow: volumeKey !== null };
  });
}

/** Returns any of the 9 canonical `SYSTEM_MARKER_KEYS` not yet covered by a shown volume row. */
export function missingSystemMarkerKeys(rows: readonly Pick<VolumeRow, 'key'>[]): SystemMarkerKey[] {
  return systemMarkerEntries(rows)
    .filter((entry) => !entry.hasVolumeRow)
    .map((entry) => entry.key);
}

/**
 * The module slots in the order the game's Design Properties picks them (OpenShoresMain@1c4a45c
 * src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:693-718): Hull, Command and Control, Life Support, Capacitor,
 * Power Plant, Maneuver Drive. (core's DESIGN_MODULE_SLOTS keeps its own order.)
 */
export const MODULE_ORDER: readonly api.DesignModuleSlot[] = ['hull', 'cnc', 'lifeSupport', 'capacitor', 'powerPlant', 'maneuverDrive'];

/**
 * A row's name: the game dialog's word for a fixed system; for a bay or an FTL drive its kind, numbered by place among its
 * kind when the design has more than one ("FTL drive 2"). The part's id stays out of it: the row's tip and second line name the
 * station instead (the page does that, as it knows the parts).
 */
export function rowName(key: api.VolumeKey, keys: readonly api.VolumeKey[]): string {
  const kind = key.startsWith('bay:') ? 'bay' : key.startsWith('ftl:') ? 'ftl' : null;
  if (kind === null) return api.volumeName(key);
  const same = keys.filter((k) => k.startsWith(`${kind}:`));
  const base = TEXT.systems.rowName[kind];
  return same.length > 1 ? TEXT.systems.rowNumbered(base, same.indexOf(key) + 1) : base;
}

/** The report line that holds a row's own figure, by the volume's key; none for a system the report has no one line for. */
function figureKey(key: api.VolumeKey): string | null {
  if (key.startsWith('bay:')) return `weapons.bay.${key.slice(4)}.count`;
  if (key.startsWith('ftl:')) return `engineering.ftl.${key.slice(4)}.engage`;
  const by: Partial<Record<api.VolumeKey, string>> = {
    armor: 'hull.armor',
    framework: 'hull.framework',
    shields: 'shields.absorbs',
    cryo: 'quarters.cryo',
    capacitor: 'engineering.capacitor.storage',
    powerPlant: 'engineering.plant.output',
    maneuverDrive: 'engineering.acceleration',
    fuel: 'fuel.capacity',
    hold: 'quarters.hold.commodities',
    sensors: 'sensors.sensor.range',
  };
  return by[key] ?? null;
}

/** What the rows are drawn from: the part of the worker's view that the sliders need. */
export type RowFigures = Pick<SystemsView, 'allocations' | 'report' | 'stations'>;

export interface VolumeRow {
  readonly key: api.VolumeKey;
  readonly m3: number;
  /** The report line its figure is, by key; null for a system without one. */
  readonly line: string | null;
  /** The game's own figure for the row, as its report prints it ("Armor 3.37"); null when none. */
  readonly figure: string | null;
  readonly framework: boolean;
}

/**
 * The rows to show for `view`: one per system in the game's order. Sensors and shields show when the design has a station
 * for them or a volume sits in them (the game hides them with no station, and a volume left there escapes its sum, so
 * here it always shows and always counts).
 */
export function volumeRows(view: RowFigures): VolumeRow[] {
  const lines = new Map<string, string>();
  for (const s of view.report ?? []) for (const l of s.lines) lines.set(l.key, l.text);
  const by = new Map(view.allocations.map((a) => [a.key, a.m3]));
  const rank = (k: api.VolumeKey): number => {
    const i = FIXED.indexOf(k);
    if (i >= 0) return i;
    return FIXED.length + (k.startsWith('ftl:') ? 0 : 1_000_000) + Number(k.slice(k.indexOf(':') + 1));
  };
  return [...by.keys()]
    .filter((k) => (k === 'sensors' ? view.stations.sensors || by.get(k)! > 0 : k === 'shields' ? view.stations.shields || by.get(k)! > 0 : true))
    .sort((a, b) => rank(a) - rank(b))
    .map((key) => {
      const fk = figureKey(key);
      return { key, m3: by.get(key)!, line: fk, figure: (fk && lines.get(fk)) ?? null, framework: key === 'framework' };
    });
}

/** A word that is one number with its unit on it: "206m/sec²", "5,297". */
const AMOUNT = /^([+-]?\d[\d.,]*)(\D*)$/;

/**
 * One printed line as it was and as it is, with only what differs said twice: "206 to 231m/sec² Acceleration". `short` leaves
 * out the words before the first difference, for a row whose name says them already.
 */
export function fromTo(was: string, now: string, say: (was: string, now: string) => string, short = false): string {
  const a = was.split(' ');
  const b = now.split(' ');
  if (was === now) return now;
  let from = 0;
  while (from < a.length && from < b.length && a[from] === b[from]) from++;
  let tail = 0;
  while (tail < a.length - from && tail < b.length - from && a[a.length - 1 - tail] === b[b.length - 1 - tail]) tail++;
  const out: string[] = short ? [] : b.slice(0, from);
  const both = (x: readonly string[], y: readonly string[]): string => {
    const [m, n] = x.length === 1 && y.length === 1 ? [AMOUNT.exec(x[0]!), AMOUNT.exec(y[0]!)] : [null, null];
    return m && n && m[2] === n[2] ? `${say(m[1]!, n[1]!)}${n[2]}` : say(x.join(' '), y.join(' '));
  };
  if (a.length === b.length) {
    // Word for word: each run of words that differ is said as a pair, and what lies between stays.
    for (let i = from; i < b.length - tail; ) {
      let j = i;
      while (j < b.length - tail && a[j] !== b[j]) j++;
      if (j > i) out.push(both(a.slice(i, j), b.slice(i, j)));
      for (i = j; i < b.length - tail && a[i] === b[i]; i++) out.push(b[i]!);
    }
  } else if (from === a.length - tail || from === b.length - tail) return now; // words came or went, nothing to put beside them
  else out.push(both(a.slice(from, a.length - tail), b.slice(from, b.length - tail)));
  return [...out, ...b.slice(b.length - tail)].join(' ');
}

/** What a row says under its slider: its figure, or with `was`, what changed: the figure from what to what, or its volume when it has none. */
export function rowSays(now: VolumeRow, was: VolumeRow | undefined, say: (was: string, now: string) => string): { text: string; changed: boolean } {
  if (was && was.figure !== now.figure && was.figure !== null && now.figure !== null) return { text: fromTo(was.figure, now.figure, say, true), changed: true };
  if (was && was.figure === null && now.figure !== null) return { text: now.figure, changed: true };
  if (was && was.m3 !== now.m3) return { text: TEXT.systems.hullFigure(say(groupDigits(was.m3), groupDigits(now.m3))), changed: true };
  return { text: now.figure ?? '', changed: false };
}

/** Whether two answers show the same volumes and the same report. */
export function sameFigures(a: RowFigures, b: RowFigures): boolean {
  const sig = (v: RowFigures): string => JSON.stringify([v.allocations.map((x) => [x.key, x.m3]), (v.report ?? []).map((s) => s.lines.map((l) => l.text))]);
  return sig(a) === sig(b);
}

/** A ship nobody has shared the hull of yet: every volume is 0 but the framework's, where the game's own dialog puts what is left. */
export function nothingGiven(v: Pick<SystemsView, 'allocations' | 'hull'>): boolean {
  return (v.hull.volume ?? 0) > 0 && v.allocations.length > 0 && v.allocations.every((a) => a.key === 'framework' || a.m3 === 0);
}

/**
 * The report lines that differ between two reports, as "now (was before)", "New: ..." and "Gone: ...", in the report's order;
 * without the lines `skip` names.
 */
export function changedLines(
  now: SystemsView['report'],
  was: SystemsView['report'],
  say: { changed(n: string, w: string): string; added(n: string): string; gone(w: string): string },
  skip: ReadonlySet<string> = new Set(),
): string[] {
  const text = (r: SystemsView['report']): Map<string, string> => new Map((r ?? []).flatMap((s) => s.lines.filter((l) => !skip.has(l.key)).map((l) => [l.key, l.text] as const)));
  const a = text(now);
  const b = text(was);
  const out: string[] = [];
  for (const [k, t] of a) {
    const w = b.get(k);
    if (w === undefined) out.push(say.added(t));
    else if (w !== t) out.push(say.changed(t, w));
  }
  for (const [k, w] of b) if (!a.has(k)) out.push(say.gone(w));
  return out;
}

type DragHost = Pick<DocumentHost, 'edit' | 'amend' | 'undo' | 'lastVersion' | 'lastStepVersion' | 'companion'>;

/** Why a drag ended: the pointer let go, Esc, the history moved on under it (an undo, or another step), or core refused. */
export type DragEnd = 'done' | 'cancelled' | 'stale';

/**
 * One slider drag as one undo step. The first move is an edit; each later one amends that step, always from the value the
 * drag began with (the amend replays on the state before the step), so dragging out and back restores every row. While
 * one request is out only the newest value waits. When the history moves on (an undo, Claude's step) the next amend is
 * answered stale and the drag ends, leaving what is there.
 */
export class VolumeDrag {
  private step: number | null = null;
  private wanted: number | null = null;
  private flight: Promise<void> | null = null;
  private over = false;

  constructor(
    private readonly host: DragHost,
    readonly key: api.VolumeKey,
    /** The value the drag began with. */
    private readonly start: number,
    private readonly label: string,
    private readonly calls: { changed(e: api.ChangeEvent | null): void; refused(err: unknown): void; ended(why: DragEnd): void },
  ) {}

  get ended(): boolean {
    return this.over;
  }

  /** Asks for `m3`; resolves when it, or a newer value, has been made. */
  move(m3: number): Promise<void> {
    if (this.over) return Promise.resolve();
    this.wanted = m3;
    return this.pump();
  }

  /** Resolves once the request in flight and the one waiting are made; the drag goes on. An undo waits for this. */
  flush(): Promise<void> {
    return this.flight ?? Promise.resolve();
  }

  /** The pointer let go: waits for the last value to be made, then ends. */
  async finish(): Promise<void> {
    await this.flush();
    this.end('done');
  }

  /** Esc: drops what waits and, when the drag made a step, takes it back. No step is left. */
  async cancel(): Promise<void> {
    this.wanted = null;
    await this.flight;
    if (!this.over) await this.back();
    this.end('cancelled');
  }

  private end(why: DragEnd): void {
    if (this.over) return;
    this.over = true;
    this.wanted = null;
    this.calls.ended(why);
  }

  private pump(): Promise<void> {
    if (this.flight) return this.flight;
    this.flight = (async () => {
      while (this.wanted !== null && !this.over) {
        const v = this.wanted;
        this.wanted = null;
        await this.send(v);
      }
    })().finally(() => {
      this.flight = null;
    });
    return this.flight;
  }

  /** Takes the drag's step back (the value is the start again), when it is still the last step. */
  private async back(): Promise<void> {
    if (this.step === null) return;
    // The step event can still be on its way, so only a version past the drag's own says the history moved on.
    const last = this.host.lastStepVersion;
    if (last !== null && last > this.step) return this.end('stale');
    const step = this.step;
    this.step = null;
    try {
      // Forgotten, not undone: no redo entry is left, and the redo the step cleared is back. The version goes along, as
      // a step of Claude's may land first.
      this.calls.changed(await this.host.undo({ forget: true, version: step }));
    } catch (err) {
      if (err instanceof Error && err.message === api.AMEND_STALE) return this.end('stale');
      this.calls.refused(err);
    }
  }

  private async send(m3: number): Promise<void> {
    if (m3 === this.start) return this.back();
    let r: api.ChangeEvent | null | 'stale';
    try {
      const edits = api.handEdits([api.setVolumes([{ key: this.key, m3 }])], this.host.companion);
      if (this.step === null) {
        r = await this.host.edit(this.label, edits);
        if (r !== null) this.step = this.host.lastVersion;
      } else {
        r = await this.host.amend(this.step, this.label, edits);
        // Each amend is a new version of the step: the next one is asked at it.
        if (r !== 'stale' && r !== null) this.step = this.host.lastVersion;
      }
    } catch (err) {
      // An amend that gives the state before the step has nothing to take its place: the value is the start again.
      if (err instanceof Error && /changes nothing/.test(err.message)) return this.back();
      this.calls.refused(err);
      return;
    }
    if (r === 'stale') return this.end('stale');
    this.calls.changed(r);
  }
}

// SPDX-License-Identifier: MIT
// The fight panel over the running ship: the target, the guns, and what the hits did beside the estimate. It is a window like the
// orders' (order-window.ts) with three pages. Up and Down choose a row, Left and Right change it (or the page, from a row with nothing
// to change), Enter presses, and a click does the same while the cursor is free. It asks the runner for what it shows while it is open;
// the core counts (rust: preview/fight), and the words are TEXT.preview.fight. Nothing here names a winner.
//
// Prior art: a simulator's scenario panel (place a dummy, fire, read the log), and the orders' windows here.
import type { PreviewBehaves, PreviewEnemyReport, PreviewFrame, PreviewGun, PreviewOrders, PreviewPerson, PreviewPlace, PreviewShot, PreviewShipHurt, PreviewTally, PreviewWhose, PreviewWhy } from '@drydock-soh/core-rs';
import type { PreviewAsk, PreviewSays, PreviewTargetPart } from '../../shared/preview-protocol';
import { TEXT } from '../../shared/text';
import { BEHAVES, FIRST_RANGE_M, QUALITIES, RANGES_M, type ChosenEnemy } from '../play/start';
import type { PartRow } from '../view/part-rows';
import { rowLabel } from '../view/picking';
import { isHidden } from './enemy-view';
import { OrderWindow, type OrderModel, type OrderRow, type OrderWindowDeps } from './order-window';
import { personName } from './unit-window';

/** A file the user picked for the target; `refused` in words; null when they chose none. */
export type PickedTarget = { readonly name: string; readonly bytes: Uint8Array } | { readonly refused: string } | null;

export interface FightPanelDeps extends OrderWindowDeps {
  send(ask: PreviewAsk): void;
  /** Stops the ship and shows the system's open dialog. */
  pick(): Promise<PickedTarget>;
  /** A part of the user's ship, by its name as the rest of the page has it. */
  name(part: number): string;
}

type Says<T extends PreviewSays['type']> = Extract<PreviewSays, { type: T }>;

interface Row extends OrderRow {
  /** Left and Right. */
  readonly change?: (by: 1 | -1) => void;
  /** Enter, or a click; a row with `change` alone steps on. */
  readonly press?: () => void;
}

const FT_PER_M = 3.280839895;
const BEARING_STEP = 15;
const SKILL_STEP_MS = 500;
/** While the panel is open its figures are asked for so often, in ms of pictures, and sooner after a change. */
const ASK_MS = 1_000;
const SOONER_MS = 250;
/** A new estimate when the distance has changed by this share. */
const MOVED = 0.05;
/** And when the ship's speed has changed what it does to the chance to hit by as much: v / (v + 600), in ft/s (rust: checks/fight.rs hit_chance). */
const dodges = (ftS: number): number => ftS / (ftS + 600);
/** The rockets and missiles, by commodity number: they burst on the shield bubble while any side of it holds (the game's own code, run against a ship with sides down). */
const BURSTS_ON_BUBBLE: ReadonlySet<number> = new Set([55, 56, 67, 68, 297, 298, 299, 300, 301, 302, 303, 304]);

/** A side that holds no more units than this stops nothing (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:11433). */
const STOPS_NOTHING = 2;

/** The next of `list` from `at`, stopping at the ends; a value between two goes to the neighbor that way. */
export function along(list: readonly number[], at: number, by: 1 | -1): number {
  const next = by > 0 ? list.find((x) => x > at) : [...list].reverse().find((x) => x < at);
  return next ?? at;
}

const whole = (n: number): string => Math.round(n).toLocaleString('en-US');

export class FightPanel extends OrderWindow {
  private page = 0;
  /** The row under the cursor; -1 is the page itself. */
  private cursor = -1;
  private readonly place: { rangeM: number; bearing: number } = { rangeM: FIRST_RANGE_M, bearing: 0 };
  private quality: number | null = null;
  /** The file of the target there is, and the one being loaded. */
  private loaded: { readonly name: string; readonly bytes: Uint8Array } | null = null;
  private loading: { readonly name: string; readonly bytes: Uint8Array } | null = null;
  /** The names of the target's parts, by their numbers. */
  private theirs: ReadonlyMap<number, string> = new Map();
  /** Those names as each shot was first listed: its target may have been replaced since. */
  private readonly namesAt = new Map<number, ReadonlyMap<number, string>>();
  /** The target is there and can't be drawn. */
  private undrawn = false;
  private refused: string | null = null;
  /** A target with a crew can be had. */
  private enemies = false;
  private behaves: PreviewBehaves = BEHAVES[0]!;
  /** The ship's time at which the user's ship would have been lost, and at which both were put out in open space; null while neither is so. */
  private lost: number | null = null;
  private cleared: number | null = null;
  /** The same for when another start took an enemy away. */
  private leftAt: number | null = null;
  private guns: Says<'guns'>['guns'] | null = null;
  private fight: Says<'fight'>['fight'] | null = null;
  private estimate: Says<'estimate'> | null = null;
  private people: readonly PreviewPerson[] = [];
  /** The ship in the world's frame, as the last frame had it: its place in feet, and its speed in ft/s. */
  private own: readonly [number, number, number] | null = null;
  private speedFtS = 0;
  private asked = -Infinity;
  private changed = false;
  /** An estimate is out, or what it was made of has changed; and the speed the last one was asked for, in ft/s. */
  private estimating = false;
  private estimatedAt = 0;
  private outdated = true;

  constructor(private readonly f: FightPanelDeps) {
    super(f, 'fight');
  }

  reset(): void {
    this.page = 0;
    this.cursor = -1;
  }

  override show(): void {
    super.show();
    this.refresh();
  }

  /** A target is being made, which takes seconds, or an estimate: no step is answered meanwhile. */
  get busy(): boolean {
    return this.loading !== null || this.estimating;
  }

  // ------------------------------------------------------------ what comes in

  follow(frame: PreviewFrame): readonly string[] {
    const s = frame.flying?.ship;
    if (s) this.own = [s[3]!, s[7]!, s[11]!];
    const v = frame.flying?.speed;
    const e = frame.fight?.enemy;
    // How fast the target goes as seen from the ship: each speed is in its own ship's frame.
    if (v && e && s) {
      const mine = inWorld(s, v);
      const its = inWorld(e.flying.ship, e.flying.speed);
      this.speedFtS = Math.hypot(its[0] - mine[0], its[1] - mine[1], its[2] - mine[2]);
    } else if (v) this.speedFtS = Math.hypot(v[0]!, v[1]!, v[2]!);
    if (frame.fight?.changes != null) this.changed = true;
    // Both are in every frame for as long as they hold.
    const news: string[] = [];
    const lost = frame.fight?.lost ?? null;
    const cleared = frame.fight?.cleared ?? null;
    if (cleared !== null && cleared !== this.cleared) news.push(TEXT.preview.enemy.cleared);
    if (lost !== null && this.lost === null) news.push(TEXT.preview.enemy.lostSaid);
    const left = frame.fight?.left ?? null;
    if (left !== null && left !== this.leftAt) {
      news.push(TEXT.preview.enemy.leftSaid);
      this.estimate = null;
      this.stale();
    }
    const another = lost !== this.lost || cleared !== this.cleared || left !== this.leftAt;
    this.lost = lost;
    this.cleared = cleared;
    this.leftAt = left;
    if (another) this.draw();
    return news;
  }

  takeOrders(orders: PreviewOrders): void {
    this.enemies = orders.enemies;
    this.draw();
  }

  /** From the picture's round, while the panel is open. */
  tick(now: number): void {
    const since = now - this.asked;
    if (since >= ASK_MS || (this.changed && since >= SOONER_MS)) {
      this.asked = now;
      this.refresh();
    }
  }

  takeGuns(guns: Says<'guns'>['guns']): void {
    this.guns = guns;
    this.draw();
  }

  takeFight(fight: Says<'fight'>['fight']): void {
    this.fight = fight;
    for (const s of fight.shots) if (!this.namesAt.has(s.id)) this.namesAt.set(s.id, this.theirs);
    this.draw();
  }

  takeEstimate(m: Says<'estimate'>): void {
    this.estimate = m;
    this.estimating = false;
    this.draw();
  }

  takeCrew(people: readonly PreviewPerson[]): void {
    this.people = people;
    this.draw();
  }

  /** The runner's answer to a target; `drawn`: it has a picture. A refused one leaves the target there was, and its file. */
  targeted(refused: string | null, drawn = true, parts: readonly PreviewTargetPart[] = []): void {
    if (refused === null) {
      this.theirs = new Map(parts.map((p) => [p.id, rowLabel(p as unknown as PartRow, { names: p.name === null ? {} : { [p.id]: p.name } } as never)]));
      this.loaded = this.loading;
      this.undrawn = !drawn;
      this.estimate = null;
    }
    this.loading = null;
    this.refused = refused;
    this.stale();
    if (this.open) this.refresh(); // the ship may be paused, and then nothing ticks
    this.draw();
  }

  // ------------------------------------------------------------ asking

  private refresh(): void {
    this.changed = false;
    this.f.send({ type: 'guns', quality: null, rounds: null, holdFire: null, skillMs: null });
    this.f.send({ type: 'fight' });
    this.f.send({ type: 'crew' });
    this.askEstimate();
  }

  /** What the estimate is made of has changed. `tick` asks, so that a held arrow doesn't ask at each repeat. */
  private stale(): void {
    this.outdated = true;
    this.changed = true;
  }

  /** Meters from the ship to the target, as they are now; null without one. */
  private distanceM(): number | null {
    const at = this.fight?.ships[1]?.at;
    if (!at || !this.own) return null;
    return Math.hypot(at[0]! - this.own[0], at[1]! - this.own[1], at[2]! - this.own[2]) / FT_PER_M;
  }

  private askEstimate(): void {
    const distance = this.distanceM();
    if (this.page !== 2 || this.estimating || !this.guns || distance === null) return;
    const was = this.estimate?.rangeM;
    const as = was !== undefined && Math.abs(distance - was) <= MOVED * was && Math.abs(dodges(this.speedFtS) - dodges(this.estimatedAt)) <= MOVED;
    if (!this.outdated && as) return;
    this.outdated = false;
    this.estimating = true;
    this.estimatedAt = this.speedFtS;
    const rounds = Object.fromEntries(this.guns.guns.flatMap((g) => (!g.turret && g.round !== null ? [[g.gun, g.round] as const] : [])));
    this.f.send({ type: 'estimate', quality: this.guns.quality, rounds, rangeM: distance, speedMs: this.speedFtS / FT_PER_M });
  }

  private change(what: Partial<{ quality: number; rounds: readonly [number, number]; holdFire: boolean; skillMs: number }>): void {
    this.f.send({ type: 'guns', quality: what.quality ?? null, rounds: what.rounds ?? null, holdFire: what.holdFire ?? null, skillMs: what.skillMs ?? null });
    if (what.quality !== undefined || what.rounds !== undefined) this.outdated = true;
    this.changed = true;
  }

  private send(does: 'place' | 'mend' | 'remove'): void {
    this.f.send({ type: 'changeTarget', does, place: does === 'place' ? { ...this.place } : null });
    if (does === 'remove') {
      this.estimate = null;
      this.loaded = null;
      this.undrawn = false;
    }
    this.stale();
  }

  /** `ready`: the user's ship is made ready to fight, as the other always is. */
  private load(picked: { readonly name: string; readonly bytes: Uint8Array }, ready = false): void {
    this.loading = picked;
    this.refused = null;
    const place: PreviewPlace = { ...this.place };
    this.f.send({ type: 'fight' }); // the shots at the target there is, listed while its names are still here
    this.f.send({ type: 'target', bytes: picked.bytes, name: picked.name, quality: this.quality, place, ...(this.enemies ? { behaves: this.behaves } : {}), ...(ready ? { ready } : {}) });
    this.draw();
  }

  /** The enemy chosen before the start, once the orders have said that there can be one. The user's ship is cold then, and would be lost before anybody aboard has the shields up: so it starts ready too. */
  begin(e: ChosenEnemy): void {
    this.place.rangeM = e.rangeM;
    this.quality = e.quality;
    this.behaves = e.behaves;
    this.load({ name: e.name, bytes: e.bytes }, true);
  }

  /** The user's ship has other volumes or another quality: its guns and the estimate are asked for anew. */
  shipTuned(): void {
    this.stale();
  }

  private async choose(): Promise<void> {
    if (this.loading) return;
    const picked = await this.f.pick();
    if (!picked) return;
    if ('refused' in picked) {
      this.refused = picked.refused;
      return this.draw();
    }
    this.load(picked);
  }

  // ------------------------------------------------------------ the keys

  up(): void {
    this.cursor = Math.max(-1, this.cursor - 1);
    this.draw();
  }

  down(): void {
    this.cursor = Math.min(this.rows().length - 1, this.cursor + 1);
    this.draw();
  }

  left(): void {
    this.sideways(-1);
  }

  right(): void {
    this.sideways(1);
  }

  private sideways(by: 1 | -1): void {
    const row = this.rows()[this.cursor];
    if (row?.change) row.change(by);
    else this.turn(Math.max(0, Math.min(TEXT.preview.fight.pages.length - 1, this.page + by)));
    this.draw();
  }

  private turn(page: number): void {
    if (page === this.page) return;
    this.page = page;
    this.cursor = -1;
    this.fromTop();
    this.askEstimate();
  }

  enter(): void {
    const row = this.rows()[this.cursor];
    if (row?.press) row.press();
    else row?.change?.(1);
    this.draw();
  }

  clickButton(at: number): void {
    this.turn(at);
    this.draw();
  }

  clickRow(_list: number, at: number): void {
    this.cursor = at;
    this.enter();
  }

  // ------------------------------------------------------------ what it shows

  model(): OrderModel {
    const t = TEXT.preview.fight;
    const rows = this.rows();
    if (this.cursor >= rows.length) this.cursor = rows.length - 1;
    return {
      title: t.title,
      tab: null,
      buttons: t.pages,
      button: this.page,
      head: this.page === 0 ? [this.enemies ? TEXT.preview.enemy.ours : t.ours] : [],
      lists: [{ title: t.pages[this.page]!, rows, at: this.cursor < 0 ? null : this.cursor, empty: t.waiting }],
      // Under the lists, so that no row moves as they come.
      warnings: [...(this.lost !== null ? [TEXT.preview.enemy.lost] : []), ...(this.leftAt !== null ? [TEXT.preview.enemy.left] : []), ...(this.refused !== null && this.page === 0 ? [this.refused] : [])],
      hint: t.hint,
    };
  }

  private rows(): readonly Row[] {
    return this.page === 0 ? this.targetRows() : this.page === 1 ? this.gunRows() : this.resultRows();
  }

  private targetRows(): Row[] {
    const t = TEXT.preview.fight.target;
    const foe = this.fight?.ships[1] ?? null;
    const rows: Row[] = [];
    if (this.loading) rows.push({ text: t.loading });
    else rows.push({ text: foe ? t.another : t.load, press: () => void this.choose() });
    const move = (): void => {
      if (this.fight?.ships[1]) this.send('place');
    };
    rows.push({
      text: t.range(whole(this.place.rangeM)),
      change: (by) => {
        this.place.rangeM = along(RANGES_M, this.place.rangeM, by);
        move();
      },
    });
    rows.push({
      text: t.bearing(this.place.bearing),
      change: (by) => {
        this.place.bearing = (this.place.bearing + by * BEARING_STEP + 360) % 360;
        move();
      },
    });
    rows.push({
      text: t.quality(this.quality),
      note: t.qualityNote,
      change: (by) => {
        const at = QUALITIES.indexOf(this.quality);
        this.quality = QUALITIES[Math.max(0, Math.min(QUALITIES.length - 1, at + by))] ?? null;
      },
    });
    if (this.enemies) {
      const e = TEXT.preview.enemy;
      rows.push({
        text: e.does(e.behaves[this.behaves]),
        note: this.behaves === 'standsStill' ? t.qualityNote : e.openSpaceNote,
        change: (by) => {
          this.behaves = BEHAVES[(BEHAVES.indexOf(this.behaves) + by + BEHAVES.length) % BEHAVES.length]!;
        },
      });
    }
    const loaded = this.loaded;
    if (loaded && !this.loading) rows.push({ text: t.again(loaded.name), press: () => this.load(loaded) });
    if (!foe) return rows;
    rows.push({ text: t.place, press: () => this.send('place') });
    rows.push({ text: t.mend, press: () => this.send('mend') });
    rows.push({ text: t.remove, press: () => this.send('remove') });
    const distance = this.distanceM();
    rows.push({ text: t.is(foe.name ?? '', foe.kind ?? ''), ...(distance === null ? {} : { note: t.away(whole(distance)) }) });
    rows.push({ text: t.structure(whole(Math.max(0, foe.structure - foe.structureHurt)), whole(foe.structure)) });
    if (this.undrawn) rows.push({ text: t.undrawn });
    if (foe.ended) rows.push({ text: t.destroyed });
    const report = this.fight?.enemy;
    if (report && !foe.ended) rows.push(...this.crewRows(report));
    return rows;
  }

  /** How the target is manned, after all that can be pressed. */
  private crewRows(r: PreviewEnemyReport): Row[] {
    const t = TEXT.preview.enemy;
    const rows: Row[] = [...(isHidden(r) ? [{ text: t.cloaked }] : r.cloaked ? [{ text: t.detected }] : []), { text: t.alert[r.alert] }];
    if (r.attacks) rows.push({ text: t.attacking });
    if (!r.officer) rows.push({ text: t.noOfficer });
    const empty = r.unmanned.filter((u) => u.count > 0).map((u) => t.stations(t.work[u.work], u.count));
    rows.push({ text: empty.length ? t.unmanned(empty.join(', ')) : t.manned });
    return rows;
  }

  private gunRows(): Row[] {
    const t = TEXT.preview.fight.guns;
    const g = this.guns;
    if (!g) return [];
    const rows: Row[] = [
      { text: g.holdFire ? t.holding : t.firing, press: () => this.change({ holdFire: !g.holdFire }) },
      { text: t.quality(g.quality), change: (by) => this.change({ quality: along(QUALITIES.filter((q): q is number => q !== null), g.quality, by) }) },
      {
        text: t.skill((g.skillMs / 1000).toFixed(1)),
        ...(this.fight?.enemy ? { note: t.skillTheirs } : {}),
        change: (by) => this.change({ skillMs: Math.max(500, Math.min(5_000, g.skillMs + by * SKILL_STEP_MS)) }),
      },
    ];
    if (!g.guns.length) rows.push({ text: t.none });
    for (const gun of g.guns) {
      const status = this.status(gun);
      const left = gun.turret && gun.left !== null ? t.left(gun.left) : null;
      rows.push({
        text: t.gun(this.f.name(gun.gun), gun.round === null ? t.nothing : roundName(gun.round)),
        note: left === null ? status : `${status} ${left}`,
        ...(gun.takes.length > 1
          ? {
              change: (by: 1 | -1) => {
                const at = gun.takes.indexOf(gun.round ?? -1);
                const next = gun.takes[(at + by + gun.takes.length) % gun.takes.length]!;
                this.change({ rounds: [gun.gun, next] });
              },
            }
          : {}),
      });
    }
    return rows;
  }

  /** Who is at a gun, and what keeps its shots from the target: for the crew by what holds them now, for the user by their last pull too, and with nobody there by what it could do. */
  private status(gun: PreviewGun): string {
    const t = TEXT.preview.fight.guns;
    if (gun.takes.length === 0) return t.noTarget;
    // Without a target there is none of these.
    const bears = this.fight?.bears.find((b) => b.gun === gun.gun);
    const at = this.people.find((p) => p.doing.kind === 'at' && p.doing.part === gun.gun);
    if (at) {
      const held = this.fight?.held.find((h) => h.who === at.who);
      if (held) return t.held(personName(at), this.why(held.why, gun));
      // The crew's range for a beam isn't the beam's own (rust: guns.rs crew_range_ft).
      if (bears?.why?.kind === 'outOfRange') return t.fallsShort(personName(at));
      return this.fight?.ships[1] ? t.bears(personName(at)) : t.waits(personName(at));
    }
    const could = bears ? (bears.why ? this.why(bears.why, gun) : t.couldFire) : null;
    if (bears?.user) {
      const mine = [...(this.fight?.refused ?? [])].reverse().find((r) => r.gun === gun.gun);
      return [t.you, could, mine ? t.youTried(this.why(mine.why, gun)) : null].filter(Boolean).join(' ');
    }
    return could ? `${t.nobody} ${could}` : t.nobody;
  }

  private why(w: PreviewWhy, gun: PreviewGun): string {
    const t = TEXT.preview.fight.why;
    // A bay is never blocked by its own ship: with no part in the way its line goes past the target.
    if (w.kind === 'blocked') return w.part !== null ? t.blockedBy(this.f.name(w.part)) : gun.turret ? t.blocked : t.misses;
    // A lost fight holds everybody's fire, whatever the switch says.
    if (w.kind === 'holdFire' && this.lost !== null && !this.guns?.holdFire) return t.stopped;
    return t[w.kind];
  }

  private resultRows(): Row[] {
    const t = TEXT.preview.fight.results;
    const fight = this.fight;
    if (!fight) return [];
    const [own, foe] = fight.ships;
    if (!foe) return [{ text: t.noTarget }];
    const rows: Row[] = [];
    const add = (text: string, note?: string): void => void rows.push(note === undefined ? { text } : { text, note });
    const e = TEXT.preview.enemy;
    /** It has a crew, so the damage to the user's ship is its doing too. */
    const fights = fight.enemy !== null;

    if (this.cleared !== null) add(e.cleared);
    if (this.lost !== null) add(e.lost);
    const all = fight.tally;
    add(t.soFar(all.shots, all.met, all.missed, cameToNothing(all), all.under));
    const theirs = fight.enemyTally;
    if (fights) add(e.soFar(theirs.shots, theirs.met, theirs.missed, cameToNothing(theirs), theirs.under));
    if (foe.ended) add(TEXT.preview.fight.target.destroyed);

    add(t.bySystem);
    this.hurtRows(foe, add, 'target');

    add(t.bySide);
    const sideRows = (ship: PreviewShipHurt, took: readonly number[]): void => {
      const weak = ship.sideFull <= STOPS_NOTHING;
      if (weak) add(t.weak(whole(ship.sideFull)));
      if (weak && took.every((n) => n === 0)) return;
      ship.sides.forEach((s, i) => {
        const why = s.down > 0 ? [t.scrambled(s.down)] : s.stops || weak ? [] : [t.tooLow];
        add(t.side(t.sides[s.side], whole(s.charge), whole(ship.sideFull)), [t.took(whole(took[i]!)), ...why].join(' '));
      });
    };
    if (foe.sideFull <= 0) add(t.noShields);
    else sideRows(foe, all.took);

    if (own && (fights || own.structureHurt > 0 || own.systems.some((s) => s.hurt > 0) || own.onFire || own.acid)) {
      add(fights ? e.own : t.own);
      // With a crew there, the fight's loss is said above.
      if (own.ended && !fights) add(t.ownEnded);
      this.hurtRows(own, add, 'own');
      if (fights && own.sideFull > 0) {
        add(e.ownSides);
        sideRows(own, theirs.took);
      }
    }

    this.estimateRows(add);

    add(t.overTime);
    if (!fight.shots.length) add(t.noShots);
    for (const s of [...fight.shots].reverse()) {
      const ago = Math.max(0, Math.round((fight.now - s.at) / 1000));
      const names = this.namesAt.get(s.id);
      add(s.ship === 'target' ? e.shot(ago, this.partName(s.gun, s.ship, names), s.count, roundName(s.round)) : t.shot(ago, this.f.name(s.gun), s.count, roundName(s.round), s.by === null), this.outcome(s, names));
    }
    return rows;
  }

  /** The two ships number their parts alike, so each is asked for its own. */
  private partName(part: number, ship: PreviewWhose, names = this.theirs): string {
    return ship === 'own' ? this.f.name(part) : (names.get(part) ?? TEXT.parts.unknown(part));
  }

  private hurtRows(ship: PreviewShipHurt, add: (text: string, note?: string) => void, whose: PreviewWhose): void {
    const t = TEXT.preview.fight.results;
    // A hit goes whole into one system, past its end too, and the game's own report stops at 100% (DamageReportPercent, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:18975-19012).
    const lost = (what: string, hurt: number, most: number): void => add(t.lost(what, whole(Math.min(hurt, most)), whole(most)));
    lost(t.structure, ship.structureHurt, ship.structure);
    for (const s of ship.systems) if (s.hurt > 0) lost(this.system(s.system, s.part, whose), s.hurt, s.most);
    if (ship.onFire) add(t.onFire);
    if (ship.acid) add(t.acid);
  }

  /** A kind of system by the game's number, or the part for those a ship has several of. */
  private system(system: number, part: number | null, whose: PreviewWhose): string {
    if (part !== null) return this.partName(part, whose);
    const name = TEXT.preview.crew.undid.system[system] ?? TEXT.preview.crew.undid.other;
    return name.charAt(0).toUpperCase() + name.slice(1);
  }

  private outcome(s: PreviewShot, names?: ReadonlyMap<number, string>): string {
    const t = TEXT.preview.fight.results;
    const e = TEXT.preview.enemy;
    const theirs = s.ship === 'target';
    const c = s.came;
    if (c.kind === 'missed') return t.came.missed(Math.round(c.chance * 100));
    if (c.kind === 'tooFar' && theirs) return e.outOfRange;
    if (c.kind !== 'met') return t.came[c.kind];
    const what = c.side !== null ? t.came.side(t.sides[c.side]) : c.part !== null && c.part !== 0 ? this.partName(c.part, c.ship, names) : null;
    const met = theirs && c.ship === 'own' ? e.met(what) : t.came.met(c.ship === 'target', what);
    const sum = (of: (h: PreviewShot['hits'][number]) => readonly number[]): number => s.hits.reduce((a, h) => a + of(h)[0]! + of(h)[1]!, 0);
    const nothing = sum((h) => h.shield) + sum((h) => h.armor) + sum((h) => h.damage) === 0;
    if (nothing && (c.ship === 'target' || theirs) && c.side !== null && BURSTS_ON_BUBBLE.has(s.round)) return [met, t.came.onBubble].join(' ');
    if (!s.hits.length) return [met, t.came.reachedNothing].join(' ');
    const parts = [
      met,
      t.came.amounts(s.hits.length, whole(sum((h) => h.shield)), whole(sum((h) => h.armor)), whole(sum((h) => h.damage))),
      ...(s.hits.some((h) => h.crits > 0) ? [t.came.critical] : []),
      ...(s.hits.some((h) => h.sideDown) ? [t.came.sideDown] : []),
      ...(s.hits.some((h) => h.setFire) ? [t.came.setFire] : []),
      ...(s.hits.some((h) => h.setAcid) ? [t.came.setAcid] : []),
      ...(s.hits.some((h) => h.stunnedMs !== null) ? [t.came.stuns] : []),
      ...(s.hits.some((h) => h.ship === 'own' && h.ended !== null) ? [t.came.ownEnded] : []),
    ];
    return parts.join(' ');
  }

  private estimateRows(add: (text: string, note?: string) => void): void {
    const t = TEXT.preview.fight.estimate;
    add(t.title);
    const m = this.estimate;
    const e = m?.estimate;
    if (!m || !e) return add(t.working);
    add(m.checked === null ? t.unchecked : t.checked(m.checked));
    add(t.of(whole(m.rangeM)));
    if (this.guns?.guns.some((g) => g.turret)) add(t.noTurrets);
    if (e.cantEstimate !== null) add(e.cantEstimate);
    else {
      add(t.hits(Math.round(e.hitChance * 100)));
      const by = (s: NonNullable<typeof e.shieldDown>, one: (n: string) => string): string => {
        const fights = (n: number | null): string | null => (n === null ? null : one(whole(n)));
        return t.spread(fights(s.half), fights(s.most), whole(s.unfinished));
      };
      if (e.shieldDown) add(t.shieldDown, by(e.shieldDown, t.byVolley));
      add(t.destroyed, by(e.destroyed, t.byVolley));
      add(t.seconds, by(e.seconds, t.bySecond));
    }
    for (const d of e.direct) add(t.direct(this.f.name(d.bay), d.round), t.directly(whole(d.onShield[0]!), whole(d.onShield[1]!), whole(d.onHull[0]!), whole(d.onHull[1]!)));
    add(t.notCounted);
    for (const l of e.left) add(l.text);
  }
}

/** The shots that neither met the other ship nor missed it by the dice: their way ended with nothing there, out of range, as duds or shot down. */
const cameToNothing = (t: PreviewTally): number => Math.max(0, t.shots - t.met - t.missed - t.under);

/** A direction in a ship's frame, in the world's: by the turn of its matrix, row by row. */
const inWorld = (m: ArrayLike<number>, v: ArrayLike<number>): [number, number, number] => [0, 4, 8].map((r) => m[r]! * v[0]! + m[r + 1]! * v[1]! + m[r + 2]! * v[2]!) as [number, number, number];

const roundName = (cid: number): string => TEXT.preview.fight.rounds[cid] ?? String(cid);

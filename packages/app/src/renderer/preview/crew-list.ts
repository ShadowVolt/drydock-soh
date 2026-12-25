// SPDX-License-Identifier: MIT
// The list of the crew over the running ship: who is in trouble first, with what stopped them, then the rest a line each. The core
// writes the facts (rust: preview/crew/list.rs); the words are TEXT.preview.crew. Keys choose a person, so the pointer stays the
// walk's; a click works only while the cursor is free.
//
// Prior art: the compiler's problem list (what is wrong first, each with a way to its place) and a game's roster overlay (read over
// a moving picture, by keys alone).
import type { PreviewGoal, PreviewKept, PreviewPerson, PreviewTrouble, PreviewUndid } from '@drydock-soh/core-rs';
import { withKeys, type Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';

type Told = PreviewPerson['troubles'][number];
type Name = (part: number) => string;

/** Where to look for one of the list: the spot, where there is one, and the part that stopped them or that they are at. */
export interface CrewPlace {
  readonly part: number | null;
  readonly at: readonly [number, number, number] | null;
}

export interface CrewListDeps {
  /** The view's element, which holds it. */
  readonly parent: HTMLElement;
  keymap(): readonly Binding[];
  name: Name;
  /** The user asked to see a person's place. */
  show(place: CrewPlace): void;
}

/** What they met and haven't got past, the newest first; then what they got past. */
function ordered(p: PreviewPerson): Told[] {
  return [...p.troubles].sort((a, b) => Number(a.over) - Number(b.over) || b.last - a.last);
}

const inTrouble = (p: PreviewPerson): boolean => p.troubles.some((t) => !t.over);

/** Those in trouble now, then those who were, then the rest; each in berth order, as they come. */
function sorted(rows: readonly PreviewPerson[], behind: ReadonlySet<number>): PreviewPerson[] {
  const rank = (p: PreviewPerson): number => (inTrouble(p) || behind.has(p.who) ? 0 : p.troubles.length ? 1 : 2);
  return [...rows].sort((a, b) => rank(a) - rank(b));
}

function goalName(g: PreviewGoal, name: Name): string {
  return g.kind === 'room' ? g.room || TEXT.preview.crew.unnamedRoom : name(g.part);
}

export function doingText(p: PreviewPerson, name: Name): string {
  const t = TEXT.preview.crew.doing;
  const d = p.doing;
  switch (d.kind) {
    case 'at':
      return t.at(name(d.part));
    case 'waitsForLift':
      return t.waitsForLift(name(d.part));
    case 'goingTo':
      if (d.to.kind === 'bunk') return t.goingToBunk(name(d.to.part));
      return d.to.kind === 'door' ? t.goingToClose(name(d.to.part)) : t.goingTo(goalName(d.to, name));
    case 'looks':
      return t.looks;
    case 'naps':
      return t.naps;
    case 'stays':
      return t.stays;
  }
}

function troubleText(w: PreviewTrouble, name: Name): string {
  const t = TEXT.preview.crew.trouble;
  switch (w.kind) {
    case 'stuck':
      return w.part === null ? t.stuckUnknown : t.stuck(name(w.part));
    case 'noWay':
      return w.part === null ? t.noWay(goalName(w.to, name)) : t.noWayPast(goalName(w.to, name), name(w.part));
    case 'liftWaits':
      return t.liftWaits(name(w.part));
    case 'liftFailed':
      switch (w.what) {
        case 'noDoorAtStop':
          return t.liftNoDoor(name(w.part));
        case 'doorStuck':
          return t.liftStuck(name(w.part));
        case 'doorBlocked':
          return t.liftBlocked(name(w.part));
        case 'broken':
          return t.liftBroken(name(w.part));
        case 'waits':
          return t.liftWaits(name(w.part));
        default:
          return t.liftFailed(name(w.part));
      }
    case 'doorShut':
      return t.doorShut(name(w.part));
    case 'tooLong':
      return t.tooLong(goalName(w.to, name));
    case 'stationTaken':
      return t.stationTaken(name(w.part));
    case 'noStation':
      return t.noStation;
    case 'leftShip':
      return t.leftShip;
  }
}

function toldText(told: Told, name: Name): string {
  const t = TEXT.preview.crew;
  return [troubleText(told.what, name), ...(told.times > 1 ? [t.times(told.times)] : []), ...(told.over ? [t.past] : [])].join(' ');
}

/** What they set back that the user had set at a station (core: the latest last). */
function undidText(u: PreviewUndid, name: Name): string {
  const t = TEXT.preview.crew.undid;
  if (u.kind === 'shunt') return t.shunt((u.shunt ?? 0) + 1);
  // A part's name where the ship can have several of the kind, else the kind's.
  const what = u.part ? name(u.part) : (t.system[u.system ?? -1] ?? t.other);
  return u.kind === 'link' ? t.link(what) : u.kind === 'overclock' ? t.overclock(what) : t.transporter(what);
}

/** Why they, or the whole crew, don't do their duty now. */
function keptText(k: PreviewKept, name: Name): string {
  const t = TEXT.preview.crew.kept;
  switch (k.kind) {
    case 'dead':
      return t.dead(TEXT.preview.crew.undid.system[k.system ?? -1] ?? TEXT.preview.crew.undid.other);
    case 'jammedDoor':
      return t.jammedDoor(k.part === null ? TEXT.preview.crew.aDoor : name(k.part));
    default:
      return t[k.kind];
  }
}

const whoText = (p: PreviewPerson): string => TEXT.preview.crew.who(p.name, TEXT.preview.crew.role[p.role]);
const headText = (p: PreviewPerson, name: Name): string => TEXT.preview.crew.row(whoText(p), doingText(p, name));

/** The line for the one in the crosshair: who, what they are doing, and what stops them now. */
export function personLine(p: PreviewPerson, name: Name): string {
  const now = ordered(p).find((t) => !t.over);
  return now ? `${headText(p, name)}. ${troubleText(now.what, name)}` : headText(p, name);
}

function partOfGoal(g: PreviewGoal): number | null {
  return g.kind === 'room' ? null : g.part;
}

/** The place of what stopped them; with no trouble, the part they are at or bound for; else their berth. */
function placeOf(p: PreviewPerson): CrewPlace {
  const w = ordered(p)[0]?.what;
  let part: number | null = null;
  if (w) {
    if (w.kind === 'tooLong') part = partOfGoal(w.to);
    else if (w.kind === 'noWay') part = w.part ?? partOfGoal(w.to);
    else if ('part' in w) part = w.part;
  } else if (p.doing.kind === 'at' || p.doing.kind === 'waitsForLift') part = p.doing.part;
  else if (p.doing.kind === 'goingTo') part = partOfGoal(p.doing.to);
  return w?.kind === 'stuck' ? { part, at: w.at } : { part: part ?? p.berth, at: null };
}

export class CrewList {
  private root: HTMLElement | null = null;
  private rows: PreviewPerson[] = [];
  /** As they came, in berth order. */
  private given: readonly PreviewPerson[] = [];
  /** Those outside whom the ship has flown off without, by `who`. */
  private behind: ReadonlySet<number> = new Set();
  private undid: readonly PreviewUndid[] = [];
  private kept: readonly PreviewKept[] = [];
  /** By `who`, as the rows move as troubles come and go. */
  private picked: number | null = null;
  private free = false;
  /** What is drawn, so that an answer that changes nothing touches nothing. */
  private shown = '';
  private list: HTMLUListElement | null = null;

  constructor(private readonly d: CrewListDeps) {}

  get open(): boolean {
    return this.root !== null;
  }

  /** Opens or closes it; whether it is open now. The choice is kept for the next time. */
  toggle(): boolean {
    if (this.root) {
      this.end();
      return false;
    }
    this.root = document.createElement('div');
    this.root.className = 'preview-crew';
    this.root.classList.toggle('free', this.free);
    // On the press, by one listener: the rows are made anew several times a second (order-window.ts).
    this.root.addEventListener('pointerdown', (e) => {
      const on = (e as PointerEvent).button === 0 ? (e.target as HTMLElement).closest<HTMLElement>('[data-who]') : null;
      if (!on) return;
      this.picked = Number(on.dataset.who);
      this.showPicked();
    });
    this.d.parent.append(this.root);
    this.draw();
    return true;
  }

  take(rows: readonly PreviewPerson[], undid: readonly PreviewUndid[] = [], kept: readonly PreviewKept[] = []): void {
    this.given = rows;
    this.rows = sorted(rows, this.behind);
    this.undid = undid;
    this.kept = kept;
    if (!this.rows.some((p) => p.who === this.picked)) this.picked = this.rows[0]?.who ?? null;
    this.draw();
  }

  /** Who is outside and left behind, as the pictures have them. */
  leftBehind(who: ReadonlySet<number>): void {
    if (who.size === this.behind.size && [...who].every((n) => this.behind.has(n))) return;
    this.behind = who;
    this.rows = sorted(this.given, who);
    this.draw();
  }

  /** The person above or below. */
  move(by: 1 | -1): void {
    if (!this.root || !this.rows.length) return;
    const at = this.rows.findIndex((p) => p.who === this.picked);
    this.picked = this.rows[Math.max(0, Math.min(this.rows.length - 1, at + by))]!.who;
    this.draw();
    this.list?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' });
  }

  showPicked(): void {
    const p = this.rows.find((x) => x.who === this.picked);
    if (this.root && p) this.d.show(placeOf(p));
  }

  cursorFree(on: boolean): void {
    this.free = on;
    this.root?.classList.toggle('free', on);
    this.draw();
  }

  /** Takes it off the view. */
  end(): void {
    this.root?.remove();
    this.root = null;
    this.list = null;
    this.shown = '';
  }

  private draw(): void {
    if (!this.root) return;
    const t = TEXT.preview.crew;
    const items = this.rows.map((p) => ({
      who: p.who,
      trouble: inTrouble(p) || this.behind.has(p.who),
      head: headText(p, this.d.name),
      lines: [
        ...(this.behind.has(p.who) ? [{ text: withKeys(t.behind, this.d.keymap()), over: false }] : []),
        ...ordered(p).map((told) => ({ text: toldText(told, this.d.name), over: told.over })),
        ...this.kept.filter((k) => k.who === p.who).map((k) => ({ text: keptText(k, this.d.name), over: false })),
        ...this.undid.filter((u) => u.who === p.who).map((u) => ({ text: undidText(u, this.d.name), over: false })),
      ],
    }));
    const summary = this.rows.length ? t.summary(this.rows.length, items.filter((i) => i.trouble).length) : t.nobody;
    // Of the whole ship: said once, above everybody.
    const ship = this.rows.length ? this.kept.filter((k) => k.who === null).map((k) => keptText(k, this.d.name)) : [];
    const hint = withKeys(this.free ? t.hintFree : t.hint, this.d.keymap());
    const what = JSON.stringify([summary, ship, hint, this.picked, items]);
    if (what === this.shown) return;
    this.shown = what;

    const scrolled = this.list?.scrollTop ?? 0;
    const box = document.createElement('div');
    const title = document.createElement('h2');
    title.textContent = t.title;
    const count = document.createElement('p');
    count.textContent = summary;
    const all = ship.map((text) => {
      const p = document.createElement('p');
      p.textContent = text;
      return p;
    });
    const list = document.createElement('ul');
    list.setAttribute('role', 'listbox');
    list.setAttribute('aria-label', t.title);
    for (const item of items) {
      const li = document.createElement('li');
      li.setAttribute('role', 'option');
      li.dataset.who = String(item.who);
      li.setAttribute('aria-selected', String(item.who === this.picked));
      if (item.trouble) li.className = 'trouble';
      li.textContent = item.head;
      for (const l of item.lines) {
        const line = document.createElement('div');
        if (l.over) line.className = 'over';
        line.textContent = l.text;
        li.append(line);
      }
      list.append(li);
    }
    const keys = document.createElement('p');
    keys.textContent = hint;
    box.append(title, count, ...all, list, ...(this.rows.length ? [keys] : []));
    this.root.replaceChildren(box);
    this.list = list;
    list.scrollTop = scrolled;
  }
}

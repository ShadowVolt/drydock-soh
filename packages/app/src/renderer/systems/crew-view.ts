// SPDX-License-Identifier: MIT
// The Crew section of the Systems tab (Systems S2 Task 3): who crews the ship. Two lines first (can it fly itself, and
// can an officer run its orders), then a row for each station, console and turret by its job, the bays crewed, the
// transporter and what it still needs, the berths and the life support, and what the ship's systems make of each door.
// Everything comes from core's crewRoles through the worker; nothing here works out a figure. Clicking a row selects
// and frames its part. A missing flight job names the station to add. An officer is optional, so none reads as plain
// information, never as a fault; no line asks for more berths.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { el, syncChildren } from './dom';
import { moduleIcon, setModuleIcon } from './module-icons';

type Crew = api.CrewRoles;

/** The two summary lines as words: whether the ship can fly itself, and whether an officer can run its orders. */
export function summaryLines(c: Crew): { flies: string; officer: string } {
  const t = TEXT.systems.crew;
  const flies = c.missing.length
    ? t.fliesMissing(c.missing.map((j) => t.jobs[j].toLowerCase()), c.missing.map((j) => t.jobPart[j as keyof typeof t.jobPart]).join(', '))
    : c.fliesItself
      ? t.fliesYes
      : t.fliesReach;
  return { flies, officer: c.officer.ready ? t.officerReady : t.officerNone(c.officer.seats, c.officer.berths) };
}

/** The door kinds the ship has, counted: "2 Hull, 1 Lift". */
function doorKinds(c: Crew): string {
  const t = TEXT.systems.crew;
  const n = {
    hull: c.doors.filter((d) => d.hull).length,
    remote: c.doors.filter((d) => d.remoteShip || d.remoteVehicle).length,
    lift: c.doors.filter((d) => d.stop !== null).length,
    launcher: c.doors.filter((d) => d.launcher).length,
  };
  return (Object.keys(n) as (keyof typeof n)[]).filter((k) => n[k] > 0).map((k) => `${n[k]} ${t.doorKinds[k]}`).join(', ');
}

export class CrewView {
  readonly element: HTMLElement;
  private readonly flies = el('p', 'flies');
  private readonly officer = el('p', 'officer');
  private readonly rows = el('div', 'crew-rows');
  private readonly rowEls = new Map<number, HTMLButtonElement>();
  private readonly facts = el('div', 'crew-facts');
  private readonly empty = el('p', 'message');
  private readonly stationsHead = el('h4', '', TEXT.systems.crew.stations);

  private drawn: { crew: Crew; nameOf: (id: number) => string | null } | null = null;
  private picked: number | null = null;
  /** The picked part's row is still to be brought into sight: once, as it is picked. */
  private goTo = false;

  /**
   * `pick(id)`: a row was clicked; the owner selects the part and frames it. `detail` is what the tab shows of the picked part (its
   * module, a turret's map): it stands under the part's row, or over the rows when the part has none.
   */
  constructor(private readonly pick: (id: number) => void, private readonly detail: HTMLElement) {
    this.element = el('section', 'crew');
    this.element.dataset.section = 'crew';
    this.element.append(el('h3', '', TEXT.systems.sections.crew), this.flies, this.officer, this.stationsHead, this.empty, this.detail, this.rows, this.facts);
    this.element.dataset.state = 'working';
  }

  /**
   * The section while there is no crew to show: `working` while the checks it reads are running (the answer of the design
   * just drawn does not wait for them), `failed` when they could not be made. The rows go; nothing of another design stays.
   */
  note(kind: 'working' | 'failed', text: string): void {
    this.element.dataset.state = kind;
    this.drawn = null;
    this.element.insertBefore(this.detail, this.rows);
    this.flies.textContent = text;
    this.flies.dataset.state = kind;
    this.officer.textContent = '';
    this.stationsHead.hidden = this.empty.hidden = this.rows.hidden = this.facts.hidden = true;
  }

  /** The part picked now, or null: what is shown of it goes under its row. */
  show(id: number | null): void {
    if (id === this.picked) return;
    this.picked = id;
    this.goTo = id !== null;
    if (this.drawn) this.draw(this.drawn.crew, this.drawn.nameOf);
  }

  /** Brings the picked part's row to the top, with what is shown of it under it, and gives it the keys. */
  reveal(): void {
    const row = this.picked === null ? undefined : this.rowEls.get(this.picked);
    row?.scrollIntoView?.({ block: 'start' });
    row?.focus({ preventScroll: true });
  }

  /** Draws `c`, replacing what was shown; a row whose part is gone goes, and the rows already there stay in place. */
  draw(c: Crew, nameOf: (id: number) => string | null): void {
    const t = TEXT.systems.crew;
    const s = summaryLines(c);
    this.drawn = { crew: c, nameOf };
    this.element.dataset.state = 'ready';
    this.stationsHead.hidden = this.rows.hidden = this.facts.hidden = false;
    this.flies.textContent = s.flies;
    this.flies.dataset.state = c.fliesItself ? 'yes' : 'no';
    this.officer.textContent = s.officer;
    this.officer.dataset.state = c.officer.ready ? 'ready' : 'optional';
    this.empty.textContent = c.rows.length ? '' : t.noStations;
    this.empty.hidden = c.rows.length > 0;
    const wanted: HTMLElement[] = [];
    for (const r of c.rows) {
      let b = this.rowEls.get(r.part);
      if (!b) {
        b = el('button', 'crew-row');
        b.type = 'button';
        b.dataset.part = String(r.part);
        const id = r.part;
        b.addEventListener('click', () => this.pick(id));
        this.rowEls.set(r.part, b);
      }
      b.dataset.job = r.job;
      const place = r.room ? ` ${t.rowRoom(r.room)}` : '';
      const label = nameOf(r.part) ?? r.name;
      b.replaceChildren(el('span', 'job', t.jobs[r.job]), el('span', 'what', `${label}${place}`));
      if (r.module !== null) {
        const m = el('span', 'crew-module');
        const pic = moduleIcon();
        setModuleIcon(pic, r.module);
        m.append(pic, el('span', 'module-name', r.module === 0 ? t.rowNoModule : (api.moduleInfo(r.module)?.name ?? String(r.module))));
        b.append(m);
      }
      if (r.problems.length) b.append(el('span', 'problems', t.rowProblems(r.problems.length)));
      b.title = r.problems.length ? `${t.rowTip(label)} ${r.problems.join(', ')}` : t.rowTip(label);
      b.classList.toggle('picked', r.part === this.picked);
      wanted.push(b);
      if (r.part === this.picked) wanted.push(this.detail);
    }
    if (!wanted.includes(this.detail) && this.detail.parentElement !== this.element) this.element.insertBefore(this.detail, this.rows);
    for (const k of [...this.rowEls.keys()]) if (!c.rows.some((r) => r.part === k)) this.rowEls.delete(k);
    syncChildren(this.rows, wanted);

    if (this.goTo && this.picked !== null) this.rowEls.get(this.picked)?.scrollIntoView?.({ block: 'nearest' });
    this.goTo = false;

    const facts: HTMLElement[] = [el('p', 'bays', t.bays(c.bays.crewed, c.bays.of))];
    if (c.transporter) {
      facts.push(el('p', 'transporter', t.transporter(c.transporter.pads, c.transporter.rangeM.toLocaleString('en-US'))));
      if (c.transporter.needs.length) facts.push(el('p', 'transporter-needs', t.transporterNeeds(c.transporter.needs.map((n) => t.needs[n]).join(', '))));
    }
    facts.push(el('p', 'berths', `${t.berths}: ${(Object.keys(t.berthKinds) as (keyof typeof t.berthKinds)[]).map((k) => `${t.berthKinds[k]} ${c.berths[k]}`).join(', ')}`));
    facts.push(el('p', 'life', c.lifeSupportFor === null ? t.lifeSupportUnknown : t.lifeSupport(c.lifeSupportFor)));
    facts.push(el('p', 'doors', c.doors.length ? `${t.doors}: ${t.doorLine(c.doors.length, doorKinds(c))}` : `${t.doors}: ${t.noDoors}`));
    this.facts.replaceChildren(...facts);
  }
}

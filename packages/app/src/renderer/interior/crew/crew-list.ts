// SPDX-License-Identifier: MIT
// The column in Crew: everybody by name with their station, whoever can't get there first and with the reason. A click shows their way in the view. Under them Lay Crew Paths,
// Test a Route and the saved routes (../route-panel.ts).
import { TEXT } from '../../../shared/text';
import { el, setText, syncChildren } from '../../systems/dom';
import type { InteriorDeps, InteriorPanel } from '../deps';
import { button } from '../fields';
import type { InteriorChange } from '../state';
import { objectName } from '../things/attach-tool';
import type { CrewMember, CrewView } from './crew-view';

interface Line {
  readonly root: HTMLElement;
  readonly name: HTMLButtonElement;
  readonly station: HTMLElement;
  readonly why: HTMLElement;
}

export class CrewList implements InteriorPanel {
  readonly element = el('div', 'crew-list');
  private readonly says = el('p', 'what');
  private readonly reset: HTMLButtonElement;
  private readonly list = el('div', 'lines');
  private readonly lines = new Map<number, Line>();
  private readonly offs: (() => void)[];

  constructor(protected readonly d: InteriorDeps, protected readonly view: CrewView) {
    const t = TEXT.interior.crewView;
    this.says.setAttribute('role', 'status');
    this.reset = button(t.reset, () => view.reset());
    this.element.append(this.says, el('p', 'note', t.doorTip), this.reset, this.list);
    this.offs = [view.onChange(() => this.draw()), d.ctx.jobs.interior.onChange(() => this.draw())];
    this.draw();
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('view')) this.draw();
  }
  dispose(): void {
    for (const off of this.offs) off();
    this.element.remove();
  }

  private draw(): void {
    const t = TEXT.interior.crewView;
    const { view } = this;
    this.element.hidden = this.d.ctx.jobs.interior.now !== 'crew' || !view.known;
    if (this.element.hidden) return;
    const { crew } = view;
    const lost = crew.filter((m) => m.why !== null).length;
    setText(this.says, !crew.length ? t.nobody : lost ? t.lost(lost) : t.everybody);
    this.says.classList.toggle('trouble', lost > 0);
    this.reset.hidden = !Object.keys(view.taken).length;
    for (const id of [...this.lines.keys()]) if (!crew.some((m) => m.berth === id)) this.lines.delete(id);
    syncChildren(this.list, crew.map((m) => this.line(m)));
  }
  private line(m: CrewMember): HTMLElement {
    const t = TEXT.interior.crewView;
    let l = this.lines.get(m.berth);
    if (!l) {
      const { berth } = m;
      l = { root: el('div', 'crew-line'), name: button('', () => this.view.show(this.view.shown === berth ? null : berth)), station: el('span', 'note'), why: el('p', 'trouble') };
      l.name.title = t.way;
      l.root.append(l.name, l.station, l.why);
      this.lines.set(berth, l);
    }
    setText(l.name, m.name);
    l.name.setAttribute('aria-pressed', String(this.view.shown === m.berth));
    l.root.classList.toggle('on', this.view.shown === m.berth);
    setText(l.station, m.station === null ? t.noStation : objectName(this.d, m.station));
    setText(l.why, m.why ?? '');
    l.why.hidden = m.why === null;
    return l.root;
  }
}

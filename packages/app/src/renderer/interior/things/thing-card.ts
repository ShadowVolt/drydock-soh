// SPDX-License-Identifier: MIT
// The card of a picked thing in a room, in the place of the room's. First what matters of it in a line: whether people walk through it, and for a station whether somebody can work
// there, or why not. Then all there is to set: how people meet it, the room it stands in, its module and who works it (../people-panel.ts), and Put On and Arrange
// (../contents-panel.ts).
import { TEXT } from '../../../shared/text';
import { el, setText } from '../../systems/dom';
import { ContentsPanel } from '../contents-panel';
import { pickedThings } from '../contents';
import { button } from '../fields';
import { cutOutOfRoom, roomToCut } from './cut-out';
import type { InteriorDeps, InteriorPanel } from '../deps';
import { operatorOf } from '../operator-place';
import { PeoplePanel } from '../people-panel';
import type { InteriorChange } from '../state';
import { meets } from './drag-thing';

export class ThingCard implements InteriorPanel {
  readonly element = el('div', 'thing-card');
  private readonly walk = el('p', 'note');
  private readonly work = el('p', 'worker');
  /** What it takes up becomes a part of its room. */
  private readonly cut = button('', () => void cutOutOfRoom(this.d, this.d.ctx.selection.ids[0]!));
  private readonly people: PeoplePanel;
  private readonly contents: ContentsPanel;
  private readonly offs: (() => void)[];

  constructor(protected readonly d: InteriorDeps) {
    this.people = new PeoplePanel(d);
    this.contents = new ContentsPanel(d);
    this.work.setAttribute('role', 'status');
    this.cut.title = TEXT.interior.things.cutOut.tip;
    this.element.append(this.work, this.walk, this.cut, this.people.element, this.contents.element);
    this.offs = [d.ctx.selection.onChange(() => this.draw()), operatorOf(d).onChange(() => this.draw()), d.ctx.jobs.interior.onChange(() => this.draw())];
    this.draw();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    this.people.update(what);
    this.contents.update(what);
    if (what.has('view') || what.has('design') || what.has('rooms')) this.draw();
  }
  dispose(): void {
    for (const off of this.offs) off();
    this.people.dispose();
    this.contents.dispose();
    this.element.remove();
  }

  private draw(): void {
    const { d } = this;
    // In Crew the column is the crew's.
    this.element.hidden = d.ctx.selection.ids.length === 0 || d.state.view === null || d.ctx.jobs.interior.now === 'crew';
    if (this.element.hidden) return;
    const t = TEXT.interior.things.worker;
    const place = operatorOf(d);
    const wrongs = place.wrongs();
    this.work.hidden = place.now === null;
    this.work.classList.toggle('trouble', wrongs.length > 0);
    // The reasons stand with the operator, further down.
    setText(this.work, wrongs.length ? `${t.cannot}: ${wrongs[0]}` : t.fine);
    const { ids } = d.ctx.selection;
    const room = ids.length === 1 ? roomToCut(d, ids[0]!) : null;
    this.cut.hidden = room === null;
    setText(this.cut, room === null ? '' : TEXT.interior.things.cutOut.word(d.state.row(room)?.name ?? ''));
    const how = meets(d, pickedThings(d));
    this.walk.hidden = how === '';
    setText(this.walk, how);
  }
}

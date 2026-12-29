// SPDX-License-Identifier: MIT
// The card of the picked rooms, under the list: name, size and note, then the rows, closed until somebody opens them, each with what it is in a line. It asks what somebody
// means and not which part of the file, so the format's own words stand in tips alone. With several rooms picked a row shows what they share and sets it for all.
//
// Which rows are open is the same for every room (open-rows.ts): whoever sets the light of ten rooms opens it once. A joint picked in the view or the list opens its row.
import * as api from '@drydock-soh/core/api';
import { roomRefOf } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { icon } from '../../icons';
import { el, setText } from '../../systems/dom';
import { deleteRooms } from '../delete-rooms';
import type { InteriorDeps, InteriorPanel } from '../deps';
import { commitRooms } from '../room-edits';
import type { InteriorChange } from '../state';
import { costRow } from './card-cost';
import { downRow } from './card-down';
import { edgesRow } from './card-edges';
import { CardHead } from './card-head';
import { heightRow } from './card-height';
import { joinedRow } from './card-joined';
import { lightRow } from './card-light';
import { CARD_ROWS, type CardRow, type CardRowId, type MakeRow } from './card-row';
import { usesRow } from './card-uses';
import { whatRow } from './card-what';
import { whoRow } from './card-who';
import { yoursRow } from './card-yours';
import { cardRowOpen, cardStands, turnCardRow } from './open-rows';
export type { CardRow, CardRowId } from './card-row';

const MAKE: Readonly<Record<CardRowId, MakeRow>> = { what: whatRow, down: downRow, height: heightRow, light: lightRow, edges: edgesRow, joined: joinedRow, uses: usesRow, who: whoRow, cost: costRow, yours: yoursRow };
const WORDS: Readonly<Record<CardRowId, string>> = { ...TEXT.interior.card.rows, height: TEXT.interior.platform.gravityHeight };

/** Nothing changed but which rows are open. */
const TURNED: ReadonlySet<InteriorChange> = new Set();

interface Shown {
  readonly root: HTMLElement;
  readonly head: HTMLButtonElement;
  readonly says: HTMLElement;
  readonly chevron: HTMLElement;
  row: CardRow | null;
  open: boolean | null;
}

export class Card implements InteriorPanel {
  readonly element = el('div', 'room-card');
  private readonly head: CardHead;
  private readonly emptyBanner = el('div', 'empty-walked-banner');
  private readonly rows = new Map<CardRowId, Shown>();
  /** The lines are written once after everything that changed them. */
  private due = false;
  private over = false;
  private readonly off: () => void;

  constructor(private readonly d: InteriorDeps) {
    this.off = cardStands((id) => this.reveal(id));
    this.head = new CardHead(d);
    const eText = TEXT.interior.emptyWalked;
    const eMsg = el('p', 'msg warn', eText.banner);
    const eRefit = el('button', '', eText.refit);
    eRefit.type = 'button';
    eRefit.addEventListener('mousedown', (e) => e.preventDefault());
    eRefit.addEventListener('click', () => {
      const id = d.state.activeRoom;
      if (id !== null) void commitRooms(d, TEXT.interior.kept.label.refit, [id], [api.refitWalked(roomRefOf(id))]);
    });
    const eDel = el('button', '', eText.deleteEmpty);
    eDel.type = 'button';
    eDel.addEventListener('mousedown', (e) => e.preventDefault());
    eDel.addEventListener('click', () => void deleteRooms(d));
    const eBtns = el('div', 'row-actions');
    eBtns.append(eRefit, eDel);
    this.emptyBanner.append(eMsg, eBtns);
    this.emptyBanner.hidden = true;
    this.element.append(this.head.element, this.emptyBanner);
    for (const id of CARD_ROWS) {
      const word = WORDS[id];
      const s: Shown = { root: el('section', 'card-row closed'), head: el('button', 'card-row-head'), says: el('span', 'says'), chevron: el('span', 'chevron'), row: null, open: null };
      s.root.dataset.row = id;
      s.head.type = 'button';
      s.head.append(s.chevron, el('span', 'word', word), s.says);
      s.head.addEventListener('mousedown', (e) => e.preventDefault()); // the keys stay with the view
      s.head.addEventListener('click', () => this.turn(id));
      this.rows.set(id, s);
      this.element.append(s.root);
    }
    for (const [id, s] of this.rows) {
      s.row = MAKE[id](d, () => this.again());
      s.row.element.classList.add('card-row-body');
      s.root.append(s.head, s.row.element);
    }
    this.show();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    this.head.update(what);
    if (what.has('link') && this.d.state.link !== null && !cardRowOpen('joined')) turnCardRow('joined');
    for (const { row } of this.rows.values()) row!.update(what);
    this.show();
  }
  /** Shows a row that was opened from elsewhere. */
  private reveal(id: CardRowId): void {
    this.show();
    this.rows.get(id)?.root.scrollIntoView({ block: 'nearest' });
  }
  /** Baked light as it is set on the card, while that row is open. */
  get baked(): { bake(): Promise<void> } | null {
    const s = this.rows.get('light')!;
    return !this.element.hidden && s.open ? (s.row?.baked ?? null) : null;
  }
  dispose(): void {
    this.over = true;
    this.off();
    this.head.dispose();
    for (const { row } of this.rows.values()) row!.dispose();
    this.element.remove();
  }

  private turn(id: CardRowId): void {
    turnCardRow(id);
    this.show();
  }
  private again(): void {
    if (this.due) return;
    this.due = true;
    queueMicrotask(() => {
      this.due = false;
      if (!this.over) this.show();
    });
  }

  private show(): void {
    const { state } = this.d;
    const room = state.activeRoom === null ? null : state.row(state.activeRoom);
    this.element.hidden = room === null;
    this.emptyBanner.hidden = !room || !room.emptyWalked;
    for (const [id, s] of this.rows) {
      const says = room && s.row!.says(room);
      s.root.hidden = says === null;
      setText(s.says, says ?? '');
      s.says.title = says ?? '';
      const open = cardRowOpen(id) && says !== null;
      if (open === s.open) continue;
      s.open = open;
      s.root.classList.toggle('closed', !open);
      s.row!.element.hidden = !open;
      s.head.setAttribute('aria-expanded', String(open));
      s.head.title = open ? TEXT.interior.card.close : TEXT.interior.card.open;
      s.chevron.replaceChildren(icon(open ? 'chevron-down' : 'chevron-right'));
      s.row!.update(TURNED);
    }
  }
}

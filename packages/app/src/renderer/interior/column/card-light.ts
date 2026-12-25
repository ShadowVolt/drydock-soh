// SPDX-License-Identifier: MIT
// The card's "Light": bright, dim or dark, and sunlit, for the room or an area of it, done at once as it makes no parts; and baked light with the fixes of a dim room
// (baked-light.ts). New areas can change how many parts there are, so they are set up first and made by their button. With several rooms picked a choice is for all of them.
import * as api from '@drydock-soh/core/api';
import { isFound, roomRefOf, type RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { el } from '../../systems/dom';
import { costRows, CostBook, foldedAway, offerOf, panelForm, type Offer } from '../costs';
import type { InteriorDeps } from '../deps';
import { shared } from '../fields';
import { draftOf, lightWith, piecesOfArea, type RoomDraft } from '../room-areas';
import { commitRooms, inTurn, roomsLocked } from '../room-edits';
import type { InteriorChange } from '../state';
import type { ToolForm } from '../tool-form';
import { areaEnds, areaRows } from './area-rows';
import { BakedLight } from './baked-light';
import type { CardRow, MakeRow } from './card-row';

type Lit = Pick<api.LightArea, 'light' | 'sunlit'>;
/** A room's areas without those a Dim room's fixes made: Baked Light has them, and core keeps them whatever is set here. */
const areasOf = (r: api.RoomRecord): readonly api.LightArea[] => r.light.filter((l) => !l.fix);

/** What the closed row says: "Bright", "Dim, sunlit", "Bright, 2 areas". */
export function lightWords(rooms: readonly (readonly api.LightArea[])[]): string {
  const c = TEXT.interior.card;
  const all = rooms.flat();
  const [light, sunlit] = [shared(all, (l) => l.light), shared(all, (l) => l.sunlit)];
  const word = light === 'mixed' ? c.differs : { Bright: c.light.bright, Dim: c.light.dim, Dark: c.light.dark }[light];
  return [word, ...(sunlit === true ? [c.light.sunlit.toLowerCase()] : []), ...(rooms.length === 1 && all.length > 1 ? [c.areas(all.length)] : [])].join(', ');
}

class LightRow implements CardRow {
  readonly id = 'light';
  readonly element = el('div');
  readonly baked: BakedLight;
  private readonly form: ToolForm;
  private readonly draft: RoomDraft;
  private readonly book: CostBook;
  private readonly off: () => void;

  constructor(private readonly d: InteriorDeps, private readonly again: () => void) {
    const [t, c] = [TEXT.interior.gravity, TEXT.interior.card.light];
    const draft = (this.draft = draftOf(d));
    this.book = new CostBook(d, () => this.show());
    const f = (this.form = panelForm(d));
    f.words(() => (this.rooms().length ? '' : t.found));
    areaRows(d, draft, f, 'light', () => draft.record !== null);
    const some = (): boolean => this.rooms().length > 0;
    f.choice<api.LightArea['light'] | 'mixed'>(t.bright, [['Bright', c.bright], ['Dim', c.dim], ['Dark', c.dark]], () => this.now((l) => l.light), (light) => void this.set({ light: light as api.LightArea['light'] }), some);
    f.choice<boolean | 'mixed'>(c.sunlit, [[true, t.yes], [false, t.no]], () => this.now((l) => l.sunlit), (sunlit) => void this.set({ sunlit: sunlit === true }), some);
    f.words(() => {
      const names = this.sharers(this.d.state.rooms, this.lit().map((l) => l.group)).map(([, r]) => r.name);
      return names.length ? t.shared(names.join(', ')) : '';
    });
    // What a change of the areas makes of the room's cost. How bright an area is costs nothing.
    costRows(f, () => (this.offer() ? this.book.of(draft.room!, []) : null), () => this.offer(), () => null);
    areaEnds(d, draft, f, 'light', t.setLight, t.label.light, () => this.offer(), () => this.show());
    this.baked = new BakedLight(d, 'rooms');
    this.element.append(f.element, el('div', 'card-head', c.baked), this.baked.element);
    this.off = draft.onChange(() => this.show());
    draft.follow();
    this.show();
  }

  says(): string | null {
    if (roomsLocked(this.d.host().companion) !== null) return null;
    const rooms = this.rooms();
    return rooms.length ? lightWords(rooms.map(([, r]) => areasOf(r))) : TEXT.interior.card.light.asMade;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    this.draft.follow();
    if (what.has('design')) this.book.clear();
    // Opened: what it was too folded to ask for is asked for now.
    this.baked.update(what.size ? what : new Set(['design']));
    this.show();
  }
  dispose(): void {
    this.off();
    this.baked.dispose();
    this.book.dispose();
    this.form.dispose();
    this.element.remove();
  }

  /** The picked rooms Drydock keeps. */
  private rooms(): readonly (readonly [RoomId, api.RoomRecord])[] {
    const all = this.d.host().companion.rooms?.rooms ?? {};
    return this.d.state.rooms.flatMap((id) => (!isFound(id) && Object.hasOwn(all, id) ? [[id, all[id]!] as const] : []));
  }
  /** The areas the choices are about: the one shown, or all of several rooms'. */
  private lit(): readonly api.LightArea[] {
    if (this.d.state.rooms.length > 1) return this.rooms().flatMap(([, r]) => areasOf(r));
    const one = this.draft.areas('light')[this.draft.shown('light')];
    return one ? [one] : [];
  }
  private now<V>(read: (l: api.LightArea) => V): V | 'mixed' {
    const lit = this.lit();
    return lit.length ? shared(lit, read) : 'mixed';
  }
  private offer(): Offer | null {
    const { draft } = this;
    const r = draft.record;
    return r && draft.room !== null && draft.has('light') ? offerOf(this.book, draft.room, r, [api.setRoom(roomRefOf(draft.room), { light: draft.areas('light') })]) : null;
  }
  /** The other rooms these lights go on in: the game has one light a group. */
  private sharers(but: readonly RoomId[], groups: readonly string[]): readonly (readonly [string, api.RoomRecord])[] {
    return Object.entries(this.d.host().companion.rooms?.rooms ?? {}).filter(([key, r]) => !but.includes(key) && r.light.some((l) => groups.includes(l.group)));
  }

  private async set(to: Partial<Lit>): Promise<void> {
    const { d, draft } = this;
    const several = d.state.rooms.length > 1;
    const at = draft.shown('light');
    // Areas that aren't made yet: it goes with them.
    if (!several && draft.has('light')) {
      const areas = draft.areas('light');
      const lit = areas[at]!;
      return draft.set('light', lightWith(areas, piecesOfArea(areas, at), { light: lit.light, sunlit: lit.sunlit, ...to }, lit.group));
    }
    const ids = this.rooms().map(([id]) => id);
    // Brightness and Sunlit are one value: each is put on the areas as the step before left them.
    await inTurn(d, () => {
      const rooms = this.rooms().filter(([id]) => ids.includes(id));
      const meant = rooms.flatMap(([, r]) => (several ? areasOf(r) : areasOf(r).slice(at, at + 1)));
      if (!meant.some((l) => (to.light ?? l.light) !== l.light || (to.sunlit ?? l.sunlit) !== l.sunlit)) return Promise.resolve(false);
      const groups = meant.map((l) => l.group);
      const changed = [...rooms, ...this.sharers(ids, groups)];
      return commitRooms(d, TEXT.interior.gravity.label.light, changed.map(([id]) => id), changed.map(([id, r]) => api.setRoom(roomRefOf(id), { light: (ids.includes(id) ? areasOf(r) : r.light).map((l) => (groups.includes(l.group) ? { ...l, ...to } : l)) })));
    });
    this.show();
  }

  private show(): void {
    const offer = this.offer();
    if (offer && !foldedAway(this.element)) this.book.want(this.draft.room!, offer.wants);
    else this.book.forget();
    this.form.show();
    this.again();
  }
}
export const lightRow: MakeRow = (d, again) => new LightRow(d, again);

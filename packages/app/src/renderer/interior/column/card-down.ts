// SPDX-License-Identifier: MIT
// The card's "Down": the ship's, the room's own, away from or toward a middle, along the floor, none; and one slider from smooth to light on the game, which names the price in
// walked parts. A choice is made at once, as one step. The middle is dragged in the view (../gravity-grips.ts), or typed, and made once it is let go of or the field is left.
//
// A model has its down set before people can be in it, as where they can stand on it goes by that. Under it stands how the room lies, with the three ways to lay it.
//
// With several rooms picked it says what they share, and a choice is one step for all of them at once.
import * as api from '@drydock-soh/core/api';
import { isFound, roomRefOf, type RoomCost, type RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { el } from '../../systems/dom';
import { costRows, CostBook, foldedAway, panelForm, pickedRoom, PLAYER_SPACE_PATCHES } from '../costs';
import type { InteriorDeps } from '../deps';
import { dot, times, undone } from '../draw';
import { hasPlace, type PlacedDown } from '../gravity-grips';
import { draftOf, FLAT, gravityWith, inOrder, piecesOfArea, roomBox, type RoomDraft } from '../room-areas';
import { commitRooms, inTurn, roomsLocked, staysWithHull } from '../room-edits';
import { reportRefusal } from '../../workspaces';
import type { InteriorChange } from '../state';
import type { ToolForm } from '../tool-form';
import { areaRows, range } from './area-rows';
import type { CardRow, MakeRow } from './card-row';
import { downRows, forModel, middleOf, middleRows } from './down-rows';
import { layRoom, lieOf, tiltOf, type Lie } from './room-lies';
import { modelOf } from './walked-fit';

export type DownChoice = 'ship' | 'own' | 'out' | 'in' | 'floor' | 'none';
const OWN: api.Vec3 = [0, 0, -1];
const along = (a: api.Vec3, b: api.Vec3): boolean => dot(a, b) > 1 - 1e-6;

/** The ship's own down in a room's frame. */
export const shipDown = (frame: api.Mat4): api.Vec3 => [-frame[8]!, -frame[9]!, -frame[10]!].map((x) => x + 0) as unknown as api.Vec3;
/** Whether a room stands as the ship does: its own down and the ship's are one then, and there is one choice for both. */
export const upright = (frame: api.Mat4): boolean => along(shipDown(frame), OWN);

/** Which choice an area is in a room of this frame; null for a flat one that leans some other way. */
export function choiceOf(a: Pick<api.GravityArea, 'mode' | 'down'>, frame: api.Mat4): DownChoice | null {
  if (a.mode === 'none') return 'none';
  const { down } = a;
  if (down.kind === 'floor') return 'floor';
  if (down.kind !== 'flat') return down.to;
  return along(down.dir, shipDown(frame)) ? 'ship' : along(down.dir, OWN) ? 'own' : null;
}
/** The same in the closed row, after its down; empty for an upright room. */
export function lieWords(frame: api.Mat4): string {
  const { lies } = TEXT.interior.card.down;
  const lie = lieOf(frame);
  return lie === 'upright' ? '' : lie ? lies.short[lie] : lies.short.tilted(Math.round(tiltOf(frame)));
}
/** The turn per patch an area takes: its own, else the least. */
export const turnOf = (a: Pick<api.GravityArea, 'turnDeg'>): number => a.turnDeg ?? api.TURNS_PER_PATCH_DEG[0]!;

/** An area as a choice makes it from what it was. A middle that was set stays where it is. */
export function chosen(c: DownChoice, was: api.GravityArea, frame: api.Mat4, box: () => api.Box): api.GravityArea {
  if (c === 'none') return { ...was, mode: 'none' };
  const { down } = was;
  if (c === 'ship' || c === 'own') return { ...was, mode: 'on', down: { kind: 'flat', dir: c === 'ship' ? shipDown(frame) : OWN } };
  if (c === 'floor') return { ...was, mode: 'on', down: { kind: 'floor' } };
  return { ...was, mode: 'on', down: hasPlace(down) ? { ...down, to: c } : { kind: 'line', ...middleOf(box()), to: c } };
}

/** Whether a room has a down to set: people can be in it, or it is a model that they are still to be let into. */
export const takesDown = (r: Pick<api.RoomRecord, 'walked' | 'seen'>): boolean => r.walked !== null || modelOf(r) !== null;

class DownRow implements CardRow {
  readonly id = 'down';
  readonly element = el('div');
  private readonly form: ToolForm;
  private readonly draft: RoomDraft;
  private readonly book: CostBook;
  private readonly slide: () => void;
  private readonly offs: readonly (() => void)[];
  private live: api.GameLoad | null = null;
  /** The fields a middle's place is typed into. */
  private readonly typed: readonly HTMLInputElement[];

  constructor(private readonly d: InteriorDeps, private readonly again: () => void) {
    this.draft = draftOf(d);
    this.book = new CostBook(d, () => this.show());
    const f = (this.form = panelForm(d));
    this.element.append(f.element);
    const [t, c] = [TEXT.interior.gravity, TEXT.interior.card.down];
    const { draft } = this;
    const kept = (): boolean => draft.record !== null;
    f.words(() => (this.rooms().length ? '' : t.found));

    // One room: its areas. Several: what each has over all of it.
    areaRows(d, draft, f, 'gravity', kept);
    const words: readonly (readonly [DownChoice, string, string])[] = [['ship', c.ship, t.tips.flat], ['own', c.own, c.ownTip], ['out', c.away, t.tips.out], ['in', c.toward, t.tips.in], ['floor', c.floor, t.tips.floor], ['none', c.none, t.tips.none]];
    f.choice<DownChoice | null>(t.down, () => words.filter(([k]) => k !== 'own' || this.leans()), () => this.choice(), (k) => this.choose(k!), () => this.rooms().length > 0);
    f.words(() => (this.several() && this.choice() === null ? TEXT.interior.card.differs : ''));
    f.words(() => (draft.record?.walked === null && this.rooms().length ? c.before : ''));

    const on = (is: (down: api.GravityDown) => boolean) => (): boolean => kept() && this.area().mode === 'on' && is(this.area().down);
    const placed = on(hasPlace);
    // The middle: dragged in the view, or typed here.
    const of = { area: () => (kept() ? this.area() : null), set: (to: Partial<api.GravityArea>) => this.setArea(to), box: () => this.box(), drawCurve: () => this.drawCurve() };
    downRows(f, of);
    this.typed = [...f.element.querySelectorAll<HTMLInputElement>('input')].filter((i) => i.type === 'text');
    for (const i of this.typed) i.addEventListener('blur', () => void draft.take('gravity'));
    // Esc takes the typing back, so what was held for the step goes with it.
    f.onCancel(() => draft.drop('gravity'));
    f.words(() => (placed() ? t.dragIt : ''));
    middleRows(f, of);

    const turns = on((x) => x.kind !== 'flat');
    this.slide = range(f, t.turn, [c.smooth, c.cheap], t.turnTip, {
      count: () => this.turns().length,
      now: () => this.turns().indexOf(turnOf(this.area())),
      word: (i) => {
        const deg = this.turns()[i];
        // With nobody there yet there is nothing to count.
        if (draft.record?.walked === null) return `${deg}°`;
        const cost = deg === undefined || draft.room === null ? null : this.book.of(draft.room, this.turnEdits(deg));
        return cost && typeof cost !== 'string' ? c.costs(cost.patches) : '…';
      },
      set: (i) => {
        const turnDeg = this.turns()[i];
        if (turnDeg !== undefined) this.setArea({ turnDeg });
      },
      shown: turns,
    });
    f.words(() => (turns() ? `${turnOf(this.area()) > api.TURNS_PER_PATCH_DEG[0]! ? c.facets(turnOf(this.area())) : c.smoothest} ${c.dark}` : ''));

    // Flat gravity makes no parts, so it has no figures here: the room's are in its Cost row.
    costRows(f, () => (turns() ? this.costNow() : null), () => null, () => (draft.has('gravity') ? this.live : null));
    f.words(() => {
      const r = draft.record;
      const cost = this.costNow();
      return r && !r.crew && cost && typeof cost !== 'string' && cost.patches > PLAYER_SPACE_PATCHES ? c.players(cost.patches) : '';
    });
    const lies = (): api.Mat4 | null => (this.several() ? null : (draft.record?.frame ?? null));
    f.words(() => {
      const frame = lies();
      return frame ? this.lies(frame) : '';
    });
    f.choice<Lie | null>(c.lies.title, [['upright', c.lies.upright, c.lies.tip], ['side', c.lies.side, c.lies.tip], ['upside', c.lies.upside, c.lies.upsideTip]], () => {
      const frame = lies();
      return frame && lieOf(frame);
    }, (k) => this.lay(k!), () => lies() !== null && draft.record !== null && !staysWithHull(draft.record));
    this.offs = [
      draft.onChange(() => this.show()),
      d.previews.onShown((a) => {
        const live = a?.figures?.load ?? null;
        if (live === this.live) return;
        this.live = live;
        this.show();
      }),
    ];
    draft.follow();
    this.show();
  }

  says(): string | null {
    const c = TEXT.interior.card;
    const { state } = this.d;
    // Nobody can be in a room for looks, so it has no down to set; a model they are still to be let into has.
    if (!this.rooms().length && state.rooms.every((id) => state.row(id)?.kind === 'look-only')) return null;
    if (roomsLocked(this.d.host().companion) !== null) return null;
    if (!this.rooms().length) return c.light.asMade;
    const all = this.rooms().map(([, r]) => r.gravity);
    const now = this.choice(0);
    const word = now === null ? (this.several() ? c.differs : c.down.leans) : { ship: c.down.ship, own: c.down.own, out: c.down.away, in: c.down.toward, floor: c.down.floor, none: c.down.none }[now];
    const one = !this.several() && this.draft.record;
    return [word, all.length === 1 && all[0]!.length > 1 ? c.areas(all[0]!.length) : '', one ? lieWords(one.frame) : ''].filter(Boolean).join(', ');
  }
  update(what: ReadonlySet<InteriorChange>): void {
    this.draft.follow();
    if (what.has('design')) this.book.clear();
    this.show();
  }
  dispose(): void {
    for (const off of this.offs) off();
    this.book.dispose();
    this.form.dispose();
    this.element.remove();
  }

  // ------------------------------------------------------------------ what it is about

  /** The picked rooms Drydock keeps that have a down. */
  private rooms(): readonly (readonly [RoomId, api.RoomRecord])[] {
    const all = this.d.host().companion.rooms?.rooms ?? {};
    return this.d.state.rooms.flatMap((id) => (!isFound(id) && Object.hasOwn(all, id) && takesDown(all[id]!) ? [[id, all[id]!] as const] : []));
  }
  private several(): boolean {
    return this.d.state.rooms.length > 1;
  }
  private leans(): boolean {
    return this.rooms().some(([, r]) => !upright(r.frame));
  }
  /** The choice that is on: of the area shown, or what all of several rooms have. */
  private choice(at = this.draft.shown('gravity')): DownChoice | null {
    if (!this.several()) {
      const r = this.draft.record;
      return r ? choiceOf(this.draft.areas('gravity')[at] ?? FLAT, r.frame) : null;
    }
    const all = this.rooms().map(([, r]) => (r.gravity.length > 1 ? null : choiceOf(r.gravity[0] ?? FLAT, r.frame)));
    return all.length && all.every((c) => c === all[0]) ? all[0]! : null;
  }
  private area(): api.GravityArea {
    return this.draft.areas('gravity')[this.draft.shown('gravity')] ?? FLAT;
  }
  private box(): api.Box {
    return roomBox(this.d, this.draft.record!);
  }

  // ------------------------------------------------------------------ setting it up

  private choose(c: DownChoice): void {
    if (c === this.choice()) return;
    if (this.several()) return void this.setAll(c);
    const r = this.draft.record;
    if (r) this.setArea(this.made(c, this.area(), r));
  }
  /** What a choice makes of an area of this room. */
  private made(c: DownChoice, was: api.GravityArea, r: api.RoomRecord): api.GravityArea {
    const box = (): api.Box => roomBox(this.d, r);
    const to = chosen(c, was, r.frame, box);
    return modelOf(r) ? forModel(to, hasPlace(was.down), box) : to;
  }
  /** How the room lies, in a sentence; empty for an upright one. */
  private lies(frame: api.Mat4): string {
    const { lies } = TEXT.interior.card.down;
    const lie = lieOf(frame);
    return lie === 'upright' ? '' : lie ? lies.says[lie] : lies.tilted(Math.round(tiltOf(frame)));
  }
  private lay(lie: Lie): void {
    const { room } = this.draft;
    if (room !== null) void inTurn(this.d, () => layRoom(this.d, room, lie)).catch((e: unknown) => reportRefusal(e, this.d.ctx.status));
  }
  /** One step for all of several rooms, each about its own middle. */
  private setAll(c: DownChoice): Promise<boolean> {
    const ids = this.rooms().map(([id]) => id);
    return inTurn(this.d, () => {
      const rooms = this.rooms().filter(([id]) => ids.includes(id));
      return commitRooms(this.d, TEXT.interior.gravity.label.gravity, rooms.map(([id]) => id), rooms.map(([id, r]) => api.setRoom(roomRefOf(id), { gravity: [{ ...this.made(c, r.gravity[0] ?? FLAT, r), pieces: null }] })));
    });
  }
  /** The areas with the shown one changed by `to`. */
  private changed(to: Partial<api.GravityArea>): readonly api.GravityArea[] {
    const areas = this.draft.areas('gravity');
    const { turnDeg, ...rest } = { ...this.area(), ...to };
    // The least turn is what an area has anyway, so it isn't written down.
    const own = turnDeg !== undefined && !(to.turnDeg !== undefined && turnDeg === turnOf({}));
    return gravityWith(areas, piecesOfArea(areas, this.draft.shown('gravity')), own ? { ...rest, turnDeg } : rest);
  }
  private setArea(to: Partial<api.GravityArea>): void {
    // While a place is being typed, each key would be a step.
    if (this.typed.includes(document.activeElement as HTMLInputElement)) this.draft.hold('gravity', this.changed(to));
    else this.draft.set('gravity', this.changed(to));
  }

  /** Opens the drawing of a curve; the area takes it once it is ended. */
  private drawCurve(): void {
    const { draft } = this;
    const { room } = draft;
    const at = draft.shown('gravity');
    this.d.state.openTool('gravityCurve', {
      drawn: ({ corners, closed, on }) => {
        const r = draft.record;
        if (!r || draft.room !== room) return this.d.ctx.status(TEXT.interior.gravity.curveLost, 'warning');
        const flat = on.outline(corners);
        const areas = draft.areas('gravity');
        const was = areas[at] ?? FLAT;
        const to = hasPlace(was.down) ? was.down.to : 'in';
        const down: PlacedDown = { kind: 'curve', frame: times(undone(r.frame), flat.frame), path: flat.corners, closed, to };
        draft.set('gravity', gravityWith(areas, piecesOfArea(areas, at), { ...was, mode: 'on', down }), at);
      },
    });
  }

  // ------------------------------------------------------------------ what it costs

  private edits(areas: readonly api.GravityArea[]): readonly api.Edit[] {
    return [api.setRoom(roomRefOf(this.draft.room!), { gravity: areas })];
  }
  private costNow(): RoomCost | string | null {
    return this.draft.room === null ? null : this.book.of(this.draft.room, []);
  }
  /** The turns to choose from, the smoothest first; one read from a file is kept, whatever it is. */
  private turns(): readonly number[] {
    const now = turnOf(this.area());
    return [...new Set([...api.TURNS_PER_PATCH_DEG, now])].sort((a, b) => a - b);
  }
  /** What a turn would leave, with everything else as it is set up; the room itself for the one it has. */
  private turnEdits(deg: number): readonly api.Edit[] {
    const areas = deg === turnOf(this.area()) ? this.draft.areas('gravity') : this.changed({ turnDeg: deg });
    return inOrder(areas) === inOrder(this.draft.record?.gravity) ? [] : this.edits(areas);
  }

  private show(): void {
    const { draft } = this;
    const r = pickedRoom(this.d)?.record ?? null;
    if (draft.room === null || !r || foldedAway(this.element)) this.book.forget();
    else {
      // What is chosen comes first; then the other turns, the ones with the fewest parts before the slow ones.
      const a = this.area();
      const turned = r.walked !== null && a.mode === 'on' && a.down.kind !== 'flat';
      this.book.want(draft.room, [[], ...(turned ? [...this.turns()].reverse().map((deg) => this.turnEdits(deg)) : [])]);
    }
    this.form.show();
    this.slide();
    this.again();
  }
}

export const downRow: MakeRow = (d, again) => new DownRow(d, again);

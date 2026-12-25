// SPDX-License-Identifier: MIT
// Rooms repeated in a row or a ring: the form beside the view, which shows what comes of it as its fields change. The copies are linked, so a change of one is a change of all
// (api.arrayRooms); nothing changes until Apply. How many, how far apart and a ring's middle are dragged in the view as well (array-grips.ts). A ring begins round the ring
// that the rooms open onto. What stands in a room is repeated by its own form (../arrange-tool.ts).
import * as api from '@drydock-soh/core/api';
import type { PreviewAnswer } from '../../../shared/doc-protocol';
import { TEXT } from '../../../shared/text';
import { reportRefusal } from '../../workspaces';
import type { InteriorDeps } from '../deps';
import { Newest } from '../drag';
import { commitRooms, adoptions, inTurn } from '../room-edits';
import type { InteriorForm } from '../session';
import type { InteriorChange } from '../state';
import { ToolForm } from '../tool-form';
import { column, dot, minus, plus } from '../draw';
import { ArrayGrips, ringBeside, type ArrayChange, type ArrayNow } from './array-grips';
import { placeOf, refsOf, type RoomsPlace } from './rooms-place';

/** What the forms were last set to, kept while the window is open. */
const chosen = { row: 3, ring: { count: 6, sweep: 360 } };

/** A way in the ship along the rooms' own axes, and back. */
const own = ({ frame }: RoomsPlace, v: api.Vec3): api.Vec3 => [dot(v, column(frame, 0)), dot(v, column(frame, 1)), dot(v, column(frame, 2))];
const inShip = ({ frame }: RoomsPlace, v: api.Vec3): api.Vec3 => plus(plus(plus([0, 0, 0], column(frame, 0), v[0]), column(frame, 1), v[1]), column(frame, 2), v[2]);
const put = (v: api.Vec3, at: number, ft: number): api.Vec3 => v.map((x, i) => (i === at ? ft : x)) as unknown as api.Vec3;

export class RoomArrayForm implements InteriorForm {
  readonly element: HTMLElement;
  readonly grips: ArrayGrips;
  private readonly form: ToolForm;
  private readonly previews: Newest<readonly api.Edit[], PreviewAnswer>;
  /** From one copy to the next, along the rooms' own axes. */
  private step: api.Vec3;
  /** The ring's middle, from the middle of the rooms' floor and along their own axes, and the ring's axis in the ship; null for the rooms' own up. */
  private middle: api.Vec3;
  private axis: api.Vec3 | null = null;
  private over = false;

  constructor(private readonly d: InteriorDeps, private readonly kind: 'row' | 'ring', private readonly shut: () => void) {
    const t = TEXT.interior.contents;
    const words = TEXT.interior.hands.array;
    const place = placeOf(d, d.state.rooms);
    const wide = place ? place.max[0] - place.min[0] : 10;
    // A row begins with its copies side by side, and a ring with room in its middle for as many as it has.
    this.step = [wide, 0, 0];
    this.middle = [0, Math.max(wide, (wide * chosen.ring.count) / 5), 0];
    const ring = kind === 'ring' && place ? ringBeside(d, d.state.rooms, place.at) : null;
    if (place && ring) {
      this.middle = own(place, minus(ring.through, place.at));
      this.axis = ring.axis;
    }
    this.grips = new ArrayGrips(d, () => this.now(), (c) => this.changed(c));
    this.previews = new Newest(
      (edits) => d.host().preview(api.handEdits([...adoptions(d, d.state.rooms), ...edits], d.host().companion)),
      (a) => {
        if (this.over) return;
        if (a.ok) d.previews.show(d, a);
        else if ('refused' in a) d.ctx.status(a.refused, 'warning');
      },
      (e) => reportRefusal(e, d.ctx.status),
    );
    const f = (this.form = new ToolForm(d, words[kind]));
    const set = <T>(fn: (v: T) => void) => (v: T): void => (fn(v), this.again());
    if (kind === 'row') {
      f.count(t.count, () => chosen.row, set((n) => (chosen.row = n)), api.MAX_ARRAY_COUNT);
      ([t.across, t.deep, t.up] as const).forEach((name, i) => f.length(name, () => this.step[i]!, set((ft) => (this.step = put(this.step, i, ft)))));
    } else {
      f.count(t.count, () => chosen.ring.count, set((n) => (chosen.ring.count = n)), api.MAX_ARRAY_COUNT);
      f.degrees(t.sweep, () => chosen.ring.sweep, set((deg) => (chosen.ring.sweep = deg)), { most: 360 });
      f.words(() => words.middle);
      ([t.axis.x, t.axis.y, t.axis.z] as const).forEach((name, i) => f.length(name, () => this.middle[i]!, set((ft) => (this.middle = put(this.middle, i, ft)))));
    }
    f.words(() => words.prompt);
    f.button(t.apply, () => void this.apply(), { primary: true, can: () => (this.edits() ? true : TEXT.interior.needs.room) });
    this.element = f.element;
    f.show();
    this.again();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    this.element.hidden = this.d.state.rooms.length === 0;
    if (what.has('design') || what.has('rooms')) this.again();
  }
  dispose(): void {
    this.over = true;
    this.previews.stop();
    this.grips.dispose();
    this.d.previews.show(this.d, null);
    this.form.dispose();
  }

  /** What the numbers come to in the ship; null with no room to repeat. */
  private now(): ArrayNow | null {
    const { rooms } = this.d.state;
    const place = placeOf(this.d, rooms);
    if (!place) return null;
    const { kind } = this;
    const { count, sweep } = kind === 'row' ? { count: chosen.row, sweep: 360 } : chosen.ring;
    return { kind, place, count, sweep, step: inShip(place, this.step), through: plus(place.at, inShip(place, this.middle)), axis: this.axis ?? place.up };
  }
  /** The numbers as they were dragged in the view. */
  private changed(c: ArrayChange): void {
    const place = placeOf(this.d, this.d.state.rooms);
    if (!place) return;
    if (c.count !== undefined) {
      if (this.kind === 'row') chosen.row = c.count;
      else chosen.ring.count = c.count;
    }
    if (c.sweep !== undefined) chosen.ring.sweep = c.sweep;
    if (c.step) this.step = own(place, c.step);
    if (c.through) this.middle = own(place, minus(c.through, place.at));
    this.again();
  }
  private edits(): readonly api.Edit[] | null {
    const now = this.now();
    if (!now || now.count < 2) return null;
    const { count, step, axis, through, sweep } = now;
    return [api.arrayRooms(refsOf(this.d.state.rooms), now.kind === 'row' ? { line: { count, step }, frame: 'ship' } : { radial: { count, axis, through, sweepDeg: sweep }, frame: 'ship' })];
  }
  private again(): void {
    if (this.over) return;
    this.form.show();
    this.grips.draw();
    const edits = this.edits();
    if (edits) return this.previews.want(edits);
    this.previews.forget();
    this.d.previews.show(this.d, null);
  }
  private apply(): Promise<boolean> {
    return inTurn(this.d, async () => {
      const edits = this.over ? null : this.edits();
      if (!edits) return false;
      this.previews.forget();
      const made = await commitRooms(this.d, TEXT.interior.hands.label.array, this.d.state.rooms, edits);
      if (made) this.shut();
      return made;
    });
  }
}

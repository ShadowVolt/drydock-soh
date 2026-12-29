// SPDX-License-Identifier: MIT
// The hands: a room is its own handle. Pointing turns white what a press would take, pulling at once works, a click picks, and what is let go is one step.
//
// - **Pointing asks the core in the page** (api.roomGrab), once for each place of the pointer and never through the worker. It changes no pick.
// - **A pull is one edit,** pullRoom with the thing as it was at the press and how far it went since. Its preview is an EditDrag's, so Ctrl, Shift, Esc, typed
//   lengths, a refusal and a step by anyone else go as in every drag of the tab. A found room is asked about at the release (room-edits.ts).
// - **What was made is picked afterward** (api.pullMade), so that the next pull goes on from there.
// - **A click takes all of a wall,** and its next pull moves the wall. The dots at its ends make a stretch of it again.
import * as api from '@drydock-soh/core/api';
import type { RoomId } from '../../../shared/interior-protocol';
import { HeldKeys } from '../held-keys';
import { TEXT } from '../../../shared/text';
import type { DocumentHost } from '../../document';
import { el, setText } from '../../systems/dom';
import { partHit } from '../../view/landing';
import { isClick } from '../../view/navigation';
import { labelOf } from '../../view/picking';
import type { InteriorDeps, InteriorDrawing, Mods, Px } from '../deps';
import { EditDrag, type ActiveDrag, type GripSource, type Press } from '../drag';
import { FinePointer, dot, minus, plus, shifted, size } from '../draw';
import { commitRooms, inTurn, pullSettings } from '../room-edits';
import { RoomPick } from '../room-pick';
import { SNAP_PX, Snapper } from '../snaps';
import type { InteriorChange } from '../state';
import { bothSides } from './both-sides';
import { piecesNow } from './delete-held';
import { linkOf, roomOfGrab, type Added, type HeldThing, type Made } from './held';
import { PointerLine, bindPointerLine, lineFor, pointerHint, showPointerHint, unbindPointerLine, type LineMore } from './line';
import { Marks, isOf, type Mark } from './marks';
import { portalAt, type PortalHit } from './portal-hit';
import { anchorsOf, ceilingUnder, placeOf, recordOf, refsOf, turnsOver } from './rooms-place';
import { hullHas } from './rooms-session';
import { again, alone, under, type Under } from './under';
import { linedUp, type WallMarks } from './wall-line';
import { gone, overFloor, still, typedTo, wayOf, type Pulled, type Way } from './ways';

export { LEAST_PX } from './under';

/** How far round the thing held points to catch on are looked for ahead of time. */
const LOOK_FT = 30;
/** The least a stretch is, and how long the answer for a place counts while nothing says that the view changed. */
const LEAST_STRETCH_FT = 1;
const KEEP_MS = 250;
/** The tools of the view that leave a drag in it to the hands. */
const TOOLS: ReadonlySet<string> = new Set(['select', 'move', 'rotate', 'scale']);
/** What clicks in one place go through, before what lies behind. */
const DEPTHS = ['both', 'walked', 'seen'] as const;

/** What pullMeans says, or null while the core can't tell. */
function meansOf(host: DocumentHost, g: api.Grab, to: api.PullTo): api.PullMeans | null {
  try {
    return api.pullMeans(host.design, host.companion, g, to);
  } catch (e) {
    console.warn('what a pull means could not be told', e);
    return null;
  }
}

/** `to` with what a catch takes it farther. */
const lifted = (to: api.PullTo, { lift }: Pulled, typed: number | null): api.PullTo => (lift && typed === null ? { ...to, by: plus(to.by ?? [0, 0, 0], lift) } : to);

/** What the pointer is on: a mark of the picked thing, or a thing of a room. */
interface Look {
  readonly mark: Mark | null;
  readonly under: Under | null;
  /** Direct hit inside a wall portal cutout (door, opening, wall window, entrance). */
  readonly portal?: PortalHit | null;
  /** Of a wall: where on it a pull can begin. */
  readonly lined?: WallMarks | null;
  /** In Crew, where nothing is pulled: the room that a click picks. */
  readonly room?: RoomId;
}

export class Hands implements GripSource, InteriorDrawing {
  private readonly marks: Marks;
  private readonly line: PointerLine;
  private readonly spaceBadge: HTMLButtonElement;
  private readonly picker: RoomPick;
  private drag: ActiveDrag | null = null;
  private seen: { readonly px: Px; readonly of: readonly unknown[]; readonly at: number; readonly look: Look } | null = null;
  /** The clicks in one place: where, on which thing, and how deep they have got. */
  private run: { readonly px: Px; readonly room: RoomId; readonly of: string; depth: number } | null = null;
  /** The last pull, for as long as no other step came after it. */
  private last: { readonly host: DocumentHost; readonly mark: string; readonly grab: api.Grab; readonly to: api.PullTo; readonly was: Added | null } | null = null;
  /** What the thing at the pointer makes when it is pulled the way that tells: asked once for each in each state of the design. */
  private makes: { readonly of: string; readonly what: api.As | null } | null = null;

  constructor(private readonly d: InteriorDeps, private readonly held: HeldThing) {
    this.marks = new Marks(d, held);
    this.line = new PointerLine(d);
    bindPointerLine(d, this.line);
    this.spaceBadge = el('button', 'hands-space-badge');
    this.spaceBadge.type = 'button';
    this.spaceBadge.hidden = true;
    this.spaceBadge.addEventListener('mousedown', (e) => e.preventDefault());
    this.spaceBadge.addEventListener('click', () => this.d.state.setSpace('both'));
    d.ctx.view.element.append(this.spaceBadge);
    this.showSpaceBadge();
    this.picker = new RoomPick(d);
  }

  // ------------------------------------------------------------------ pointing

  /** Where the pointer rests, and whether Ctrl is down: it turns the snapping round, also before anything is held. */
  private rests: Px | null = null;
  /** Ctrl and Shift, which count before anything is held as well. */
  private readonly keys = new HeldKeys(() => void (this.rests && !this.drag && this.hover(this.rests)));
  private get free(): boolean {
    return !this.keys.snaps(this.d.state);
  }

  takes(px: Px, _how?: Press): boolean {
    // Where the crew are looked at nothing is pulled; and a wall is not to be dragged out of its room by the view either.
    if (this.crew) return this.look(px).room !== undefined;
    const l = this.look(px);
    return l.mark !== null || l.under !== null;
  }
  /** The white dot in a room's middle stands where the view has its own handles: it is the dot that is pressed there. */
  over(px: Px): boolean {
    return this.look(px).mark !== null;
  }
  hover(px: Px | null): void {
    this.rests = px;
    const l = px && !this.drag ? this.look(px) : null;
    this.marks.light(l?.mark ?? null);
    if (l?.room !== undefined) return this.held.pointRoom(l.room);
    if (l?.mark || !l?.under) this.held.point(null);
    else if (l.under.grab) this.held.point(l.under.grab, l.lined ?? null);
    else this.held.pointRoom(l.under.room);
  }
  /** The line at the resting pointer, null for the room's name. */
  says(px: Px): string | null {
    if (this.drag) return '';
    const hint = pointerHint(this.d);
    if (hint !== null) return hint;
    const { mark, under: u, portal, lined } = this.look(px);
    if (portal) return TEXT.interior.hands.portalHover(portal.label);
    if (mark?.kind === 'ring') return lineFor(mark.grab, null, this.d.ctx.units(), { ring: true });
    const g = mark?.grab ?? u?.grab;
    return g ? lineFor(g, null, this.d.ctx.units(), { ...this.moreOf(g), lined: mark || !lined?.caught ? null : TEXT.interior.hands.lined[lined.caught.on] }) : null;
  }

  /** Says a line for the resting pointer, null for none. What is held has the line to itself. */
  tell(text: string | null): void {
    if (this.drag) return;
    const hint = pointerHint(this.d);
    const shown = hint ?? text;
    if (shown) this.line.show(shown);
    else this.line.hide();
  }

  /** Shows or clears a hover hint on the shared `.hands-line` pill. */
  showHint(text: string | null): void {
    if (this.drag) return;
    showPointerHint(this.d, text);
  }

  /** What a right click at `px` is about: the thing there, or in Crew the room alone. */
  there(px: Px): { readonly room: RoomId; readonly grab: api.Grab | null } | null {
    const { mark, under: u, room } = this.look(px);
    if (mark) return { room: roomOfGrab(mark.grab), grab: mark.end === undefined ? mark.grab : this.held.picked };
    return room === undefined ? u : { room, grab: null };
  }

  private get usable(): boolean {
    const { state, ctx } = this.d;
    return state.tool === null && !ctx.view.edit.on && TOOLS.has(ctx.view.activeTool);
  }
  /** In Crew: whether somebody, a door or a lift is there, whose click it is (crew/crew-view.ts). */
  crewHas: (px: Px) => boolean = () => false;
  private get crew(): boolean {
    return this.d.ctx.jobs.interior.now === 'crew';
  }

  /** What is at `px`, asked once for each place: the view asks for the same one to light it, to name it and to take it. */
  private look(px: Px): Look {
    if (!this.usable) return { mark: null, under: null };
    const host = this.d.host();
    const of = [host, host.mark, this.d.ctx.view.viewport.orbit, this.held.picked, this.d.state.space, this.d.state.view, this.d.state.floor, this.free, this.crew];
    const s = this.seen;
    if (s && s.px[0] === px[0] && s.px[1] === px[1] && s.of.every((x, i) => x === of[i]) && performance.now() - s.at < KEEP_MS) return s.look;
    if (this.crew) {
      const first = this.crewHas(px) ? undefined : this.picker.under(px)[0];
      const look: Look = { mark: null, under: null, ...(first && 'room' in first ? { room: first.room } : {}) };
      this.seen = { px, of, at: performance.now(), look };
      return look;
    }
    const mark = this.marks.at(px);
    const u = mark ? null : under(this.d, px, this.held.over);
    const g = u?.grab ?? null;
    const p = this.held.picked;
    // On the picked thing it is that which is held, all of it or the stretch that was set, at the place that is pressed now: low down a wall makes a raised floor, high up a ledge.
    const own = g && p && g.held === p.held && g.of === p.of && (g.held !== 'post' || dot(g.out, p.out) > 0) && isOf(this.d, g, roomOfGrab(p));
    const at = g && !own ? linedUp(this.d, g, px, this.free) : null;
    const ray = this.d.ctx.view.viewport.ray(px);
    const maxDist = u ? size(minus(u.at, [ray.origin.x, ray.origin.y, ray.origin.z])) : Infinity;
    const portal = !mark && (!g || (g.held !== 'rim' && g.held !== 'sill')) ? portalAt(this.d, px, maxDist) : null;
    const look: Look = { mark, under: own ? { ...u!, grab: { ...p, at: g.at } } : at ? { ...u!, grab: at.grab } : u, portal, lined: at?.marks ?? null };
    this.seen = { px, of, at: performance.now(), look };
    return look;
  }

  /**
   * What the line needs to know that the thing itself doesn't tell. The open edge of a ledge pulls out to a deeper ledge, and that of a raised floor to a larger one; a wall or a
   * sill pulled in is a platform where the room floats, is round or is a model. The core knows.
   */
  private moreOf(g: api.Grab): Pick<LineMore, 'ledge' | 'raised' | 'platform' | 'ofPlatform'> {
    if (this.d.state.row(roomOfGrab(g))?.platform) return { ofPlatform: true };
    const edge = g.held === 'edge' && g.of.endsWith('/floor');
    if (!edge && g.held !== 'sill' && (g.held !== 'wall' || g.whole)) return {};
    const host = this.d.host();
    const of = [host.mark, g.room, g.of, g.held].join(' ');
    if (this.makes?.of !== of) this.makes = { of, what: meansOf(host, g, { by: edge ? g.out : minus([0, 0, 0], g.out) })?.what ?? null };
    const { what } = this.makes;
    return { ledge: edge && what === 'ledge', raised: edge && what === 'raised', platform: !edge && what === 'platform' };
  }

  // ------------------------------------------------------------------ picking

  /** A click that no tool took: true when it picked something of a room. Again in the same place it takes one of the room's two spaces alone, then what lies behind. */
  click(px: Px, mods: Mods): boolean {
    const { state, ctx } = this.d;
    const { mark, under: seen, portal } = this.look(px);
    if (portal && !mods.shift) {
      this.run = null;
      state.pickRooms([portal.room]);
      state.pickLink(portal.link);
      this.pick(null);
      return true;
    }
    // The arrow stands in the middle of its wall: a click there is one on the wall.
    const u = mark?.kind === 'arrow' ? under(this.d, px, null) : seen;
    if (mark && mark.kind !== 'arrow') {
      if (mark.kind === 'dot' && mark.end === undefined) this.held.pick(mark.grab);
      return true;
    }
    if (state.insideRoom !== null && !mods.shift) {
      const hit = partHit(ctx.view.scene, ctx.view.viewport.ray(px), ctx.view.shown.unpickable());
      const roomRow = state.row(state.insideRoom);
      if (hit && roomRow && (roomRow.own.includes(hit.part) || roomRow.contents.includes(hit.part))) {
        this.run = null;
        ctx.selection.set([hit.part], true);
        ctx.status(TEXT.outliner.insideStatus(roomRow.name, labelOf(this.d.host(), hit.part) ?? `#${hit.part}`));
        return true;
      }
    }
    if (!u) {
      this.run = null;
      if (state.insideRoom !== null) state.leaveRoom();
      return false;
    }
    if (state.insideRoom !== null && u.room !== state.insideRoom) state.leaveRoom();
    if (mods.shift) {
      this.run = null;
      state.pickRooms([u.room], 'toggle');
      return true;
    }
    const of = u.grab?.of ?? '';
    const r = this.run;
    if (r && r.room === u.room && r.of === of && isClick(r.px, px)) r.depth++;
    else this.run = { px, room: u.room, of, depth: 0 };
    let depth = this.run!.depth;
    if (depth >= DEPTHS.length) {
      const behind = this.picker.under(px).find((x) => !('room' in x) || x.room !== u.room);
      if (behind) {
        this.run = null;
        this.picker.take(behind);
        return true;
      }
      depth = this.run!.depth = 0;
    }
    const space = DEPTHS[depth]!;
    state.pickRooms([u.room]);
    state.setSpace(space);
    // One space alone may have no thing by that name: what of it is at the pointer, then.
    this.pick(u.grab && (again(this.d, u.grab, { whole: true, space }) ?? (depth > 0 ? (under(this.d, px, null)?.grab ?? null) : u.grab)));
    if (depth > 0) ctx.status(TEXT.interior.hands.space[space]);
    return true;
  }

  /** Picks a thing, or lets go of it. An opening is picked as the joint it is too, so that the card shows it open. */
  private pick(g: api.Grab | null, made: Made | null = null): void {
    const { state } = this.d;
    this.held.pick(g, made);
    const link = g && linkOf(g);
    if (link !== null) state.pickLink(link);
    else if (this.link !== null && state.link === this.link) state.pickLink(null);
    this.link = link;
  }
  /** The joint that was picked by its rim. */
  private link: string | null = null;

  /** The second click of a double click: enter persistent step-inside scope on the room and pick the exact part. */
  double(px: Px): boolean {
    if (!this.usable) return false;
    const { view, selection } = this.d.ctx;
    const hit = partHit(view.scene, view.viewport.ray(px), view.shown.unpickable());
    const row = hit && this.d.state.view?.rooms.find((r) => r.own.includes(hit.part) || r.contents.includes(hit.part));
    if (!hit || !row) return false;
    this.run = null;
    this.d.state.enterRoom(row.id);
    selection.set([hit.part], true);
    this.d.ctx.status(TEXT.outliner.insideStatus(row.name, labelOf(this.d.host(), hit.part) ?? `#${hit.part}`));
    return true;
  }

  /** Esc: out of persistent step-inside room scope to its room, from one of the two spaces to both, from a thing to the room. */
  key(e: KeyboardEvent): boolean {
    const { state, ctx } = this.d;
    if (e.code !== 'Escape' || !this.usable || ctx.view.busy() || ctx.view.element.classList.contains('box-armed')) return false;
    const scope = state.insideRoom;
    this.run = null;
    if (scope !== null) {
      state.leaveRoom();
      state.pickRooms([scope]);
    } else if (state.rooms.length && state.space !== 'both') state.setSpace('both');
    else if (this.held.picked) this.pick(null);
    else return false;
    return true;
  }

  // ------------------------------------------------------------------ pulling

  start(from: Px): ActiveDrag | null {
    if (this.crew) return null;
    const { mark, under: u } = this.look(from);
    this.marks.light(null);
    this.run = null;
    const grab = mark?.grab ?? u?.grab ?? null;
    if (mark?.end !== undefined) return (this.drag = this.stretch(mark, mark.end, from));
    const { rooms } = this.d.state;
    // By the floor of one of several that are picked, or by one too small to have a floor of its own, they all go.
    if (u && rooms.length > 1 && rooms.includes(u.room) && (!grab || grab.held === 'floor')) return this.moved(rooms, u.at, from);
    if (grab) return this.pulled(grab, mark?.at ?? u!.at, mark?.kind === 'ring', from);
    return u && this.moved([u.room], u.at, from);
  }

  /** A thing pulled. */
  private pulled(grab: api.Grab, at: api.Vec3, ring: boolean, from: Px): ActiveDrag | null {
    const { d } = this;
    const room = roomOfGrab(grab);
    if (grab.held === 'floor' && hullHas(d, room)) return this.stays();
    const snapper = this.snapper(at, [grab.room]);
    const own = wayOf(d, { grab, at, ring }, grab.held === 'floor' ? [placeOf(d, [room])?.at ?? at, ...anchorsOf(d, room)] : [], from, snapper);
    const way = own && grab.held === 'floor' ? this.ontoCeilings(own, [room], at, snapper) : own;
    if (!way) return snapper.dispose(), null;
    const t = TEXT.interior.hands;
    const degrees = ring || grab.held === 'middle';
    const twin = { ...(bothSides() ? { twin: true } : {}), ...pullSettings() };
    const toOf = (p: Pulled, typed: number | null): api.PullTo => ({ ...lifted(typedTo(grab, p.to, typed), p, typed), ...twin });
    let means: api.PullMeans | null = null;
    let sent: api.PullTo | null = null;
    const was = piecesNow(d, grab.room);
    const says = (p: Pulled, typed: number | null): string => lineFor(grab, means, d.ctx.units(), { caught: typed === null ? p.caught : null, ...(p.plane ? { plane: p.plane } : {}), turnsOver: means?.what === 'closed' && turnsOver(recordOf(d, room), grab.space), name: (r) => this.nameOf(r) });
    const drag = new EditDrag<Pulled>(d, {
      rooms: [room],
      label: () => t.label.pull[means?.what ?? (grab.held === 'floor' ? 'move' : 'wall')],
      edits: (p, typed) => {
        const to = toOf(p, typed);
        return still(to) ? null : [api.pullRoom(grab, (sent = to))];
      },
      want: { rooms: [grab.room] },
      typedAs: degrees ? 'degrees' : 'length',
      says: (p, typed) => `${means ? `${says(p, typed)}. ` : ''}${degrees ? t.freeTurn : t.free}`,
      ended: () => this.done(snapper),
    });
    return this.follow({
      way, from, snapper, drag,
      tell: (p, px) => {
        const to = toOf(p, drag.typed);
        means = still(to) ? null : meansOf(d.host(), grab, to);
        this.held.hold(true, means);
        this.line.show(says(p, drag.typed), means?.why != null);
      },
      release: () => {
        const what = means;
        void drag.release().then((is) => is && sent && this.afterPull(grab, sent, what, was));
      },
    });
  }

  /** Rooms moved as a whole: all that are picked, or one whose parts are too small on the screen to be told apart. */
  private moved(rooms: readonly RoomId[], at: api.Vec3, from: Px): ActiveDrag | null {
    const { d } = this;
    const place = placeOf(d, rooms);
    if (rooms.some((r) => hullHas(d, r))) return this.stays();
    const refs = refsOf(rooms);
    const snapper = this.snapper(at, refs);
    const own = place && overFloor(d, at, place.up, [place.at, ...rooms.flatMap((r) => anchorsOf(d, r))], from, snapper);
    const way = own && this.ontoCeilings(own, rooms, at, snapper);
    if (!way) return snapper.dispose(), null;
    const t = TEXT.interior.hands;
    const as = { held: 'floor', out: [1, 0, 0], up: place.up } as const;
    const gone = (p: Pulled, typed: number | null): api.Vec3 => lifted(typedTo(as, p.to, typed), p, typed).by ?? [0, 0, 0];
    const words = (p: Pulled, typed: number | null): string => lineFor({ ...as, room: refs[0]!, of: '', at, stretch: [0, 0], lines: [], found: false, whole: false }, { what: 'move', others: [], feet: size(gone(p, typed)), joins: null, walked: null, why: null }, d.ctx.units(), { caught: p.caught });
    const drag = new EditDrag<Pulled>(d, {
      rooms,
      label: () => t.label.move(rooms.length),
      edits: (p, typed) => (still({ by: gone(p, typed) }) ? null : [api.moveRooms(refs, shifted(gone(p, typed)))]),
      want: { rooms: refs },
      says: (p, typed) => `${words(p, typed)}. ${t.free}`,
      ended: () => this.done(snapper),
    });
    return this.follow({
      way, from, snapper, drag,
      tell: (p, px) => {
        this.held.hold(true);
        this.line.show(words(p, drag.typed));
      },
      release: () => void drag.release().then((is) => is && d.state.pickRooms(rooms)),
    });
  }

  /** `way` of a room by its floor: one that hangs upside down and comes over another stands on that one's ceiling. */
  private ontoCeilings(way: Way, rooms: readonly RoomId[], at: api.Vec3, snapper: Snapper): Way {
    const { d } = this;
    return (px, mods) => {
      const p = way(px, mods);
      if (!p?.to.by || still(p.to) || !snapper.on(mods)) return p;
      const on = ceilingUnder(d, rooms, shifted(p.to.by), SNAP_PX * d.ctx.view.viewport.feetPerPixelAt(at));
      return on ? { ...p, lift: on.by, caught: TEXT.interior.hands.caught.ceiling(this.nameOf(on.room)) } : p;
    };
  }

  private stays(): null {
    this.d.ctx.status(TEXT.interior.hands.hullTurns, 'warning');
    return null;
  }

  /** The part that every pull shares: the pointer with Shift's fine steps, the keys, and the line that says what it is now. */
  private follow(o: { readonly way: Way; readonly from: Px; readonly snapper: Snapper; readonly drag: EditDrag<Pulled>; tell(p: Pulled, px: Px): void; release(): void }): ActiveDrag {
    const fine = new FinePointer(o.from);
    let now: { readonly px: Px; readonly mods: Mods; readonly p: Pulled } | null = null;
    const move = (px: Px, mods: Mods): void => {
      const p = o.drag.live ? o.way(fine.at(px, mods.shift), mods) : null;
      if (!p) return;
      now = { px, mods, p };
      // Said first: the status bar and the step's name go by what it means.
      o.tell(p, px);
      o.drag.to(p);
    };
    this.again = () => now && move(now.px, now.mods);
    this.held.point(null);
    this.held.hold(true);
    return (this.drag = {
      move,
      key: (e) => {
        const taken = o.drag.key(e);
        if (taken && now && o.drag.live) {
          o.tell(now.p, now.px);
          o.drag.to(now.p);
        }
        return taken;
      },
      release: () => {
        o.snapper.clear();
        o.release();
      },
      cancel: () => o.drag.cancel(),
    });
  }
  /** The place is worked out again: points to catch on came, or Ctrl went down or up. */
  private again: () => void = () => undefined;

  private snapper(at: api.Vec3, leave: readonly api.RoomRef[]): Snapper {
    const s = new Snapper(this.d, () => this.again());
    s.look({ min: plus(at, [-LOOK_FT, -LOOK_FT, -LOOK_FT]), max: plus(at, [LOOK_FT, LOOK_FT, LOOK_FT]) }, leave);
    return s;
  }
  private done(snapper: Snapper): void {
    this.drag = null;
    this.again = () => undefined;
    snapper.dispose();
    this.line.hide();
    this.held.hold(false);
  }

  /** An end of the stretch that a pull of the wall takes along: nothing of the ship changes. */
  private stretch(mark: Mark, end: 0 | 1, from: Px): ActiveDrag | null {
    const { d, held } = this;
    const was = held.picked;
    const foot = mark.grab.lines[0];
    if (!was || !foot || foot.length < 2) return null;
    const along = minus(foot.at(-1)!, foot[0]!);
    const way = plus([0, 0, 0], along, 1 / (size(along) || 1));
    const fine = new FinePointer(from);
    const snapper = this.snapper(mark.at, []);
    let last: readonly [Px, Mods] | null = null;
    const done = (): void => {
      this.drag = null;
      this.again = () => undefined;
      snapper.dispose();
    };
    const move = (px: Px, mods: Mods): void => {
      last = [px, mods];
      const ft = gone(d, mark.at, way, from, fine.at(px, mods.shift));
      const by = ft + (snapper.along(plus(mark.at, way, ft), way, 'side', mods)?.byFt ?? 0);
      const [a, b] = was.stretch;
      const to: api.Vec2 = end === 0 ? [Math.min(a + by, b - LEAST_STRETCH_FT), b] : [a, Math.max(b + by, a + LEAST_STRETCH_FT)];
      held.pick(again(d, was, { whole: false, stretch: to }) ?? was);
    };
    this.again = () => last && move(...last);
    this.d.ctx.status(TEXT.interior.hands.over.stretch);
    return { move, release: done, cancel: () => (done(), held.pick(was)) };
  }

  // ------------------------------------------------------------------ what comes of a pull

  /** The pull of what is picked, by an amount: the card and the right click use it. One step; false when nothing came of it, which the status bar has said. */
  pull(to: api.PullTo): Promise<boolean> {
    return inTurn(this.d, () => {
      const grab = this.held.picked;
      return grab ? this.send(grab, { ...(bothSides() ? { twin: true } : {}), ...pullSettings(), ...to }) : Promise.resolve(false);
    });
  }
  /** Makes what was just pulled into something else that the pull could mean: the card's Bay, Hallway, Room. The pull is taken back and made anew, and one undo takes back both. */
  instead(what: api.As): Promise<boolean> {
    return inTurn(this.d, async () => {
      const { last, d } = this;
      const host = d.host();
      if (!last || last.host !== host || last.mark !== host.mark) {
        d.ctx.status(TEXT.interior.movedOn, 'warning');
        return false;
      }
      await host.undo();
      // It was asked about before, when it was pulled the first time.
      if (await this.send(last.grab, { ...last.to, as: what }, true)) return true;
      // Refused, which the bar has said: what was there comes back.
      await host.redo();
      this.afterPull(last.grab, last.to, meansOf(host, last.grab, last.to), last.was);
      return false;
    });
  }

  private async send(grab: api.Grab, to: api.PullTo, asked = false): Promise<boolean> {
    const { d } = this;
    const means = meansOf(d.host(), grab, to);
    const was = piecesNow(d, grab.room);
    const made = await commitRooms(d, TEXT.interior.hands.label.pull[to.as ?? means?.what ?? 'wall'], [roomOfGrab(grab)], [api.pullRoom(grab, to)], undefined, asked);
    if (made) this.afterPull(grab, to, means, was);
    return made;
  }

  /** Picks what the pull made. `was`: the pieces its room had before. */
  private afterPull(grab: api.Grab, to: api.PullTo, means: api.PullMeans | null, was: Added | null): void {
    const { d } = this;
    const host = d.host();
    this.last = { host, mark: host.mark, grab, to, was };
    let made: api.Grab | null = null;
    try {
      made = api.pullMade(host.design, host.companion, grab, to);
    } catch (e) {
      console.warn('what a pull made could not be told', e);
    }
    d.state.pickRooms([made ? roomOfGrab(made) : roomOfGrab(grab)]);
    // By the menu there was no line to say it.
    if (means?.what === 'closed' && turnsOver(recordOf(d, roomOfGrab(grab)), grab.space)) d.ctx.status(`${TEXT.interior.hands.turnsOver}.`, 'warning');
    // Of a room that this step took over it isn't known what it had: the piece that was made is told by its name.
    const now = piecesNow(d, grab.room);
    const own = made && /^(p\d+)\./.exec(made.of)?.[1];
    const added: Added | null = was && now ? { seen: now.seen.filter((p) => !was.seen.includes(p)), walked: now.walked.filter((p) => !was.walked.includes(p)) } : own && made?.room === grab.room ? { seen: [own], walked: [] } : null;
    this.pick(alone(made, d.state.space), means && { what: to.as ?? means.what, others: means.others, ...(added ? { added } : {}) });
  }

  private nameOf(room: string): string {
    return this.d.host().companion.rooms?.rooms[room]?.name ?? this.d.state.row(room)?.name ?? TEXT.interior.aRoom;
  }

  // ------------------------------------------------------------------ the tab's changes

  update(what: ReadonlySet<InteriorChange>): void {
    const { state } = this.d;
    const { picked } = this.held;
    if (what.has('design')) {
      this.held.point(null);
      this.seen = null;
      // A step or an undo: the same thing by its name, as it is now.
      if (picked) this.held.pick(again(this.d, picked));
    } else if (picked && (what.has('rooms') || what.has('tool'))) {
      if (state.tool !== null || state.rooms.length !== 1 || !isOf(this.d, picked, state.rooms[0]!)) this.held.pick(null);
    } else if (picked && what.has('space')) this.held.pick(again(this.d, picked, { space: state.space }));
    this.showSpaceBadge();
    this.marks.update(what);
  }
  dispose(): void {
    this.keys.dispose();
    this.drag?.cancel();
    this.marks.dispose();
    unbindPointerLine(this.d, this.line);
    this.line.dispose();
    this.spaceBadge.remove();
  }

  private showSpaceBadge(): void {
    const { space } = this.d.state;
    this.spaceBadge.hidden = space === 'both';
    if (space !== 'both') {
      const t = TEXT.interior.hands;
      setText(this.spaceBadge, t.spaceBadge(t.only[space]));
      this.spaceBadge.title = t.space[space];
    }
  }
}

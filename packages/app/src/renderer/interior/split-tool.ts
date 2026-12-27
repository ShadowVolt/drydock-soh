// SPDX-License-Identifier: MIT
// Split Room: a line of clicks across the picked room, on its floor; the halves are drawn before Enter or a double click makes them.
// Its stretches go to steps of 15° from the room's own axes, its walls and each other (side-guide.ts); a right click or Esc lets go of it (line-end.ts).
import * as api from '@drydock-soh/core/api';
import { isFound, roomRefOf, type RoomId } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import { reportRefusal } from '../workspaces';
import type { LevelSurface } from './level-surface';
import type { InteriorDeps, Mods, Px } from './deps';
import { Newest } from './drag';
import { pxOff } from './joint-marks';
import { INK, Sketchpad, frameSurface, piecesIn, pieceLines } from './draw';
import { LineEnd } from './line-end';
import { landOn } from './place-tool';
import { adoptions, commitRooms } from './room-edits';
import { sidesOf, type SidePlace } from './side-angles';
import { SideGuide } from './side-guide';
import { Snapper } from './snaps';
import type { InteriorChange } from './state';
import { ToolForm } from './tool-form';
import type { InteriorTool } from './tools';
import type { Drawing } from './undone';

/** What is split: where the room stands and what it encloses. A found room has no record, so its shape is asked for. */
interface Plan {
  readonly room: RoomId;
  readonly frame: api.Mat4;
  readonly seen: api.Space;
  /** Its walls are somebody's model, which a split leaves whole. */
  readonly model: boolean;
}

export class SplitTool implements InteriorTool {
  readonly panel: HTMLElement;
  private readonly form: ToolForm;
  private readonly pad: Sketchpad;
  private readonly snapper: Snapper;
  private readonly previews: Newest<{ readonly host: ReturnType<InteriorDeps['host']>; readonly edits: readonly api.Edit[] }, Awaited<ReturnType<ReturnType<InteriorDeps['host']>['preview']>>>;
  private room: RoomId | null = null;
  private plan: Plan | null = null;
  /** The shape of the found room is on its way. */
  private reading = false;
  private gone = false;
  /** The room's plan as a surface, its (u, v) the room's own x and y; null for a room with no outline. */
  private on: LevelSurface | null = null;
  private cut: readonly api.Vec2[] = [];
  private last: Px | null = null;
  private readonly guide: SideGuide;
  private readonly line = new LineEnd();
  private making = false;

  constructor(private readonly d: InteriorDeps) {
    const t = TEXT.interior.split;
    this.pad = new Sketchpad(d, 'split');
    this.snapper = new Snapper(d, () => this.draw());
    this.guide = new SideGuide(d, () => this.draw());
    this.previews = new Newest(
      ({ host, edits }) => host.preview(edits),
      (a, q) => {
        if (q.host !== d.host() || this.cut.length < 2) return;
        if (a.ok) d.previews.show(d, a);
        else if ('refused' in a) {
          d.previews.show(d, null);
          reportRefusal(Object.assign(new Error(a.refused), { name: 'SohError' }), d.ctx.status);
        }
      },
      (e) => reportRefusal(e, d.ctx.status),
    );
    this.form = new ToolForm(d, t.title);
    this.form.words(() => this.prompt());
    this.form.words(() => (this.on && this.plan?.model ? t.modelStays : ''));
    this.form.button(t.split, () => void this.make(), { primary: true, can: () => (this.cut.length > 1 ? true : t.needsLine) });
    this.panel = this.form.element;
    this.take();
  }
  prompt(): string {
    const t = TEXT.interior.split;
    if (this.room === null) return t.noRoom;
    if (!this.on) return this.reading ? TEXT.interior.room.reading : t.notDrawn;
    if (this.resting) return TEXT.interior.line.stopped;
    const words = this.cut.length > 1 ? t.more : t.prompt;
    return this.cut.length ? `${words} ${TEXT.interior.line.drawing}` : words;
  }
  hover(px: Px): void {
    this.last = px;
    this.draw();
  }
  left(): void {
    this.last = null;
    this.draw();
  }
  follows(): boolean {
    return this.on !== null && !this.resting;
  }
  whole(): boolean {
    return this.cut.length > 1;
  }
  letGo(): boolean {
    if (this.making || !this.cut.length || !this.line.stop()) return false;
    this.set(this.cut);
    return true;
  }
  drop(): boolean {
    if (!this.resting || this.making) return false;
    this.set([]);
    return true;
  }
  click(px: Px, _mods: Mods): boolean {
    // With no room to split, a click picks one.
    if (!this.on || this.making) return this.making;
    if (this.line.twice(px)) {
      if (this.cut.length > 1) void this.make();
      return true;
    }
    if (this.resting) {
      if (pxOff(this.d, this.on.toShip(this.cut.at(-1)!), px) !== null) this.line.go();
      this.last = px;
      this.set(this.cut);
      return true;
    }
    this.add(px);
    this.line.put(px);
    return true;
  }
  key(e: KeyboardEvent): boolean {
    if (e.code === 'Enter' || e.code === 'NumpadEnter') {
      if (this.guide.typing && this.last) this.add(this.last);
      else if (this.cut.length < 2) this.d.ctx.status(this.on ? TEXT.interior.split.needsLine : this.prompt(), 'warning');
      else void this.make();
      return true;
    }
    if (this.cut.length && !this.resting && this.guide.key(e)) return true;
    return e.code === 'Backspace' && this.back();
  }
  undo(): (() => void) | null {
    return this.cut.length ? () => void this.back() : null;
  }
  sketch(): Drawing {
    const { cut } = this;
    return { of: [cut], put: () => this.set(cut) };
  }
  back(): boolean {
    if (!this.cut.length || this.making) return false;
    if (this.guide.typing) {
      this.guide.reset();
      this.draw();
      return true;
    }
    this.set(this.cut.slice(0, -1));
    return true;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design') || what.has('rooms')) this.take();
    else if (what.has('snap')) this.draw();
  }
  dispose(): void {
    this.gone = true;
    this.previews.stop();
    this.snapper.dispose();
    this.guide.dispose();
    this.pad.dispose();
    this.form.dispose();
  }

  /** The picked room as the design has it now. The line stays while it is the same room in the same place. */
  private take(): void {
    if (this.making) return;
    const room = this.d.state.activeRoom;
    if (room !== null && isFound(room)) return void this.read(room);
    const r = room === null ? undefined : this.d.host().companion.rooms?.rooms[room];
    this.reading = false;
    this.took(room, room !== null && r ? { room, frame: r.frame, seen: r.seen, model: r.parts.some((p) => p.job === 'walked' && p.whose === 'user') } : null);
  }
  private async read(room: RoomId): Promise<void> {
    const host = this.d.host();
    this.reading = true;
    if (room !== this.room) this.took(room, null);
    const a = await host.interior<'room'>({ kind: 'room', room: roomRefOf(room) });
    if (this.gone || this.d.host() !== host || this.d.state.activeRoom !== room || (!a.ok && 'stale' in a)) return;
    this.reading = false;
    this.took(room, a.ok ? { room, frame: a.found.frame, seen: a.found.seen, model: true } : null);
  }
  private took(room: RoomId | null, plan: Plan | null): void {
    const on = plan && plan.seen.kind === 'pieces' && piecesIn(plan.seen).length ? frameSurface(plan.frame, plan.seen.pieces[0]!.floor.z) : null;
    const same = room === this.room && JSON.stringify(on?.frameAt([0, 0])) === JSON.stringify(this.on?.frameAt([0, 0]));
    [this.room, this.plan, this.on] = [room, plan, on];
    this.set(same ? this.cut : []);
  }
  private set(cut: readonly api.Vec2[]): void {
    this.cut = cut;
    this.guide.reset();
    if (!cut.length) this.line.go();
    this.form.show();
    this.d.ctx.status(this.prompt());
    this.draw();
    if (cut.length > 1 && this.room !== null) this.previews.want({ host: this.d.host(), edits: [...adoptions(this.d, [this.room]), api.splitRoom(roomRefOf(this.room), cut)] });
    else {
      this.previews.forget();
      this.d.previews.show(this.d, null);
    }
  }
  private at(px: Px): api.Vec2 | null {
    const land = this.on && landOn(this.d, px, { last: { on: this.on } });
    if (!land) return null;
    const sides = this.sides(land.uv);
    const point = this.guide.typing ? null : this.snapper.onLevel(land.on, land.uv);
    if (point) this.guide.show(land.on, point.uv, sides);
    return point?.uv ?? this.guide.fit(land.on, land.uv, sides, { snap: this.snapper.on() });
  }
  private add(px: Px): void {
    const uv = this.at(px);
    if (uv) this.set([...this.cut, uv]);
  }
  /** The stretch from the last point to `uv`, with the room's walls to count its angle from too. */
  private sides(uv: api.Vec2): SidePlace[] {
    const walls = piecesIn(this.plan?.seen).flatMap((p) => p.outline.flatMap((c, i) => {
      const n = p.outline[(i + 1) % p.outline.length]!;
      return c.bulge ? [] : [Math.atan2(n.at[1] - c.at[1], n.at[0] - c.at[0])];
    }));
    return sidesOf([...this.cut, uv].map((at) => ({ at })), false, this.cut.length).map((s) => ({ ...s, refs: walls }));
  }
  private get resting(): boolean {
    return this.line.stopped && this.cut.length > 0;
  }
  private draw(): void {
    const { plan } = this;
    const next = this.on && plan && this.last && !this.resting ? this.at(this.last) : null;
    if (!next || !this.cut.length) this.guide.hide();
    if (!this.on || !plan) return this.pad.clear();
    const says = next && this.cut.length ? this.guide.says() : '';
    if (says) this.d.ctx.status(`${says} ${TEXT.interior.line.right}`);
    const line = [...this.cut, ...(next ? [next] : [])].map((uv) => this.on!.toShip(uv));
    this.pad.lines([
      ...piecesIn(plan.seen).flatMap((p) => pieceLines(plan.frame, p)).map((points) => ({ points, color: INK.quiet })),
      { points: line, color: INK.shape },
    ]);
    this.pad.dots(this.cut.map((uv) => ({ at: this.on!.toShip(uv), color: INK.shape })));
  }
  private async make(): Promise<void> {
    const room = this.room;
    if (room === null || this.cut.length < 2 || this.making) return;
    this.making = true;
    this.previews.forget();
    let made = false;
    try {
      made = await commitRooms(this.d, TEXT.interior.split.label.split, [room], [api.splitRoom(roomRefOf(room), this.cut)]);
    } finally {
      this.making = false;
    }
    // A refusal leaves the line to be mended.
    if (made && this.d.state.tool === 'splitRoom') this.d.state.openTool(null);
  }
}

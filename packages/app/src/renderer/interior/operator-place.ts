// SPDX-License-Identifier: MIT
// Where the one who works the picked station is: asked once for the panel and the figure in the view, and put elsewhere by
// both the same way. A step writes the station's own bytes alone, so a room found in the ship isn't taken over for it.
import * as api from '@drydock-soh/core/api';
import { isFound, type OperatorNow, type OperatorWrong, type RoomId } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import { rowOf } from '../view/part-rows';
import type { InteriorDeps } from './deps';
import { Follower } from './follow';
import { commitRooms } from './room-edits';
import type { InteriorChange } from './state';

const P = api.PART_TYPES;
/** The parts a crew member works at. */
export const isManned = (type: number): boolean => (type >= P.StationCommand && type <= P.ConsoleTransporter) || type === P.Turret;
/** The height of a seat, as the game seats people (core's SEAT_HEIGHT_FT). */
export const SEAT_FT = 20 / 12;

const places = new WeakMap<InteriorDeps, OperatorPlace>();
/** The tab's one, which the panel and the grips share. */
export function operatorOf(d: InteriorDeps): OperatorPlace {
  let x = places.get(d);
  if (!x) places.set(d, (x = new OperatorPlace(d)));
  return x;
}

export class OperatorPlace {
  private found: OperatorNow | null = null;
  private readonly listeners = new Set<() => void>();
  private readonly follower: Follower<'operator'>;
  private users = 0;
  private offs: (() => void)[] = [];

  constructor(private readonly d: InteriorDeps) {
    this.follower = new Follower<'operator'>({
      host: () => d.host(),
      ask: () => (this.part === null ? null : { kind: 'operator', part: this.part }),
      got: (o) => {
        this.found = o;
        this.tell();
      },
    });
  }

  /** The one picked part, when somebody works at it. */
  get part(): number | null {
    const { ids } = this.d.ctx.selection;
    return ids.length === 1 && isManned(rowOf(this.d.host().design, ids[0]!)?.type ?? -1) ? ids[0]! : null;
  }
  get now(): OperatorNow | null {
    return this.found !== null && this.found.part === this.part ? this.found : null;
  }
  /** The station's room as the game finds it: the one that holds its operator, whatever its group; else the one it moves with. */
  get room(): RoomId | null {
    const { part, now } = this;
    const rooms = this.d.state.view?.rooms ?? [];
    return part === null ? null : ((rooms.find((r) => now !== null && now.inside !== null && r.parts.includes(now.inside)) ?? rooms.find((r) => r.contents.includes(part)))?.id ?? null);
  }
  /** What a step names as changed: a kept room, whose crew paths may go another way then. */
  get rooms(): readonly RoomId[] {
    return this.room !== null && !isFound(this.room) ? [this.room] : [];
  }
  /** Everything wrong with the place, in sentences. Whether crew get there comes from the checks, some time after a step. */
  wrongs(): readonly string[] {
    const { now } = this;
    if (!now) return [];
    const reach = this.d.host().checks.result?.problems.some((p) => p.id === 'station-unreachable' && p.parts.includes(now.part)) ?? false;
    return [...wrongWords(now), ...(reach ? [TEXT.interior.operator.wrong.unreached] : [])];
  }

  /** Moves or turns them, one step. */
  put(place: api.OperatorPlace, label: string): Promise<boolean> {
    const { part } = this;
    return part === null ? Promise.resolve(false) : commitRooms(this.d, label, this.rooms, [api.setOperatorPlace(part, place)]);
  }

  /** Follows the picked station for as long as somebody listens. */
  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    if (this.users++ === 0) {
      let host = this.d.host();
      let offChecks = host.onChecks(() => this.tell());
      this.offs = [
        this.d.ctx.selection.onChange(() => (this.follower.changed(), this.tell())),
        this.d.ctx.session.onState(() => {
          if (host === this.d.host()) return;
          offChecks();
          host = this.d.host();
          offChecks = host.onChecks(() => this.tell());
        }),
        () => offChecks(),
      ];
      this.follower.changed();
    }
    return () => {
      if (!this.listeners.delete(fn) || --this.users > 0) return;
      for (const off of this.offs.splice(0)) off();
      this.follower.stop();
      places.delete(this.d);
    };
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design')) this.follower.changed();
  }

  private tell(): void {
    for (const fn of [...this.listeners]) fn();
  }
}

/** Frames a station with who works it: alone it would fill the view, and leave them behind the camera. */
export async function frameWorked(d: InteriorDeps, part: number, box: api.Box): Promise<void> {
  const host = d.host();
  const a = await host.interior<'operator'>({ kind: 'operator', part });
  if (d.host() !== host || !d.ctx.selection.ids.includes(part)) return;
  const o = a.ok ? a.found : null;
  const round = o ? [-1, 1].flatMap((side) => [-2, 3].map((up) => o.at.map((x, i) => x + 1.5 * side * (1 - Math.abs(o.up[i]!)) + up * o.up[i]! * (up > 0 && !o.seated ? 2 : 1)))) : [];
  const end = (of: 'min' | 'max'): api.Vec3 => box[of].map((x, i) => Math[of](x, ...round.map((p) => p[i]!))) as unknown as api.Vec3;
  d.ctx.view.frameOn({ min: end('min'), max: end('max') });
}

/** What is wrong with a place, in sentences. */
export function wrongWords(o: OperatorNow): readonly string[] {
  const t = TEXT.interior.operator.wrong;
  return o.wrong.map((w) => (w.what === 'inWall' ? t.inWall(w.by) : t[w.what as Exclude<OperatorWrong, 'inWall'>]));
}

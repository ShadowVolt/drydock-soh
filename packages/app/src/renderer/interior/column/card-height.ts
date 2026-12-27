// SPDX-License-Identifier: MIT
// The card's "Gravity Height", of a platform: so high that a jump leaves it, up to the ceiling, or a height that is typed. It isn't there where the room round the platform has the
// same down, since one walks from the one's gravity into the other's. With several platforms picked it says what they share and sets it for all.
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { el } from '../../systems/dom';
import { formatLength } from '../../units';
import { reportRefusal } from '../../workspaces';
import type { InteriorDeps } from '../deps';
import { Choice, lengthField, type Field } from '../joint-form';
import { commitRooms, inTurn } from '../room-edits';
import type { CardRow, MakeRow } from './card-row';
import { recordOf } from './room-set';

const T = TEXT.interior.platform;

/** What a room is as a platform, by its record; null for one that is none. */
export function platformIn(r: Pick<api.RoomRecord, 'extra'> | null): api.PlatformMark | null {
  const mark = r?.extra?.platform as Partial<api.PlatformMark> | null | undefined;
  return mark?.gravity === undefined ? null : (mark as api.PlatformMark);
}

/** What the closed row says of the gravity of some platforms. */
export function heightWords(all: readonly api.GravityHeight[], length: (ft: number) => string): string {
  const [first] = all;
  if (first === undefined || all.some((h) => h !== first)) return TEXT.interior.card.differs;
  return first === 'jump-out' ? T.jumpOut : first === 'full' ? T.fullHeight : length(first);
}

interface Mine {
  readonly id: RoomId;
  readonly gravity: api.GravityHeight;
  readonly ft: number;
}

class HeightRow implements CardRow {
  readonly id = 'height';
  readonly element = el('div');
  private readonly choice: Choice<'jump-out' | 'full'>;
  private readonly height: Field<number>;
  private readonly offUnits: () => void;
  /** The picked platforms whose height can be set, asked once for each pick and each state of the design. */
  private known: { readonly of: readonly unknown[]; readonly mine: readonly Mine[] } | null = null;

  constructor(private readonly d: InteriorDeps, private readonly again: () => void) {
    this.choice = new Choice(T.gravityHeight, [['jump-out', T.jumpOut], ['full', T.fullHeight]], (to) => this.set(to), `${T.jumpOut}: ${T.jumpOutTip}\n${T.fullHeight}: ${T.fullTip}`);
    this.height = lengthField(() => d.ctx.units(), T.height, (ft) => this.set(ft), { least: 0.1 });
    this.element.append(this.choice.el, this.height.el);
    this.offUnits = d.ctx.view.onUnits(() => this.update());
    this.update();
  }

  says(): string | null {
    const mine = this.mine();
    return mine.length ? heightWords(mine.map((p) => p.gravity), (ft) => formatLength(ft, this.d.ctx.units())) : null;
  }
  update(): void {
    const mine = this.mine();
    const active = mine.at(-1);
    this.choice.show(typeof active?.gravity === 'string' && mine.every((p) => p.gravity === active.gravity) ? active.gravity : null);
    this.height.show(active?.ft ?? null, mine.map((p) => p.id).join(' '));
    this.again();
  }
  dispose(): void {
    this.offUnits();
    this.element.remove();
  }

  private mine(): readonly Mine[] {
    const host = this.d.host();
    const of = [host, host.mark, this.d.state.rooms];
    if (!this.known?.of.every((x, i) => x === of[i])) {
      const mine = this.d.state.rooms.flatMap((id): Mine[] => {
        const mark = platformIn(recordOf(this.d, id));
        if (!mark) return [];
        const { ft, shown } = api.platformHeight(host.design, host.companion, roomRefOf(id));
        return shown ? [{ id, gravity: mark.gravity, ft }] : [];
      });
      this.known = { of, mine };
    }
    return this.known!.mine;
  }
  private set(to: api.GravityHeight): void {
    const { d } = this;
    const ids = this.mine().flatMap((p) => (p.gravity === to ? [] : [p.id]));
    if (!ids.length) return;
    void inTurn(d, () => commitRooms(d, T.label.height, ids, ids.map((id) => api.setRoom(roomRefOf(id), { gravityHeight: to })))).catch((e: unknown) => reportRefusal(e, d.ctx.status)).then(() => this.update());
  }
}

export const heightRow: MakeRow = (d, again) => new HeightRow(d, again);

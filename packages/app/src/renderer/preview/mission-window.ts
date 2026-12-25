// SPDX-License-Identifier: MIT
// The Spacecraft window's Mission page (the game's AuMissionTool): the ship's orders, the one that stands first, the orders one can
// give, and the game's buttons. It opens on New with "Travel direct to" the home system under the cursor, so that one who is lost at
// warp gets home by the window's key and Enter.
import type { PreviewArrives, PreviewChange, PreviewOrders, PreviewShipOrder, PreviewWorld } from '@drydock-soh/core-rs';
import { TEXT } from '../../shared/text';
import { OrderWindow, stepped, type OrderModel, type OrderRow, type OrderWindowDeps } from './order-window';

const BUTTONS = ['complete', 'activate', 'hold', 'new', 'add', 'delete', 'clear'] as const;
type Button = (typeof BUTTONS)[number];

const FT_PER_KM = 3280.839895;
/** Orbit and Land on from farther than this take many minutes, as the crew don't warp for them: ten steps of warp, a twelfth of a parsec (rust: flight.rs WARP_FT_S, orders.rs lacks). */
export const FAR_FT = ((10 * 33 * 214.8 * 1.5) / 12) * FT_PER_KM;

export interface MissionWindowDeps extends OrderWindowDeps {
  send(change: PreviewChange): void;
  /** A person as the crew list names them, by their place in it; null before the list is here. */
  person(who: number): string | null;
}

/** What can be given in `world`: Travel Direct to each system, home first, then Orbit and Land on each globe, then Stay, and `attack` where there can be an enemy. */
export function givable(world: PreviewWorld, attack = false): PreviewShipOrder[] {
  const at = (kind: 'travelDirect' | 'orbit' | 'landOn', n: number): PreviewShipOrder[] => Array.from({ length: n }, (_, to) => ({ kind, to }));
  return [...at('travelDirect', world.stars.length), ...at('orbit', world.globes.length), ...at('landOn', world.globes.length), { kind: 'stay' }, ...(attack ? [{ kind: 'attack' } as const] : [])];
}

export function orderText(o: PreviewShipOrder, world: PreviewWorld | null): string {
  const t = TEXT.preview.orders.mission.order;
  if (o.kind === 'stay' || o.kind === 'attack') return t[o.kind];
  const name = (o.kind === 'travelDirect' ? world?.stars[o.to] : world?.globes[o.to])?.name ?? '';
  return t[o.kind](name);
}

export class MissionWindow extends OrderWindow {
  private button: Button = 'new';
  /** The order under the cursor among those that can be given. */
  private give = 0;
  /** The order of the mission under the cursor, for Delete, by its id. */
  private listed: number | null = null;
  private orders: PreviewOrders | null = null;
  private world: PreviewWorld | null = null;
  private arrives: PreviewArrives | null = null;

  constructor(private readonly m: MissionWindowDeps) {
    super(m, 'mission');
  }

  reset(): void {
    this.button = 'new';
    this.give = 0;
    this.listed = null;
  }

  take(orders: PreviewOrders): void {
    this.orders = orders;
    if (!orders.orders.some((l) => l.id === this.listed)) this.listed = orders.orders[0]?.id ?? null;
    this.draw();
  }

  /** From a frame: the world when there is a new one, and the way to the next waypoint. */
  follow(world: PreviewWorld | null, arrives: PreviewArrives | null): void {
    this.world = world ?? this.world;
    this.arrives = arrives;
    this.draw();
  }

  left(): void {
    this.choose(-1);
  }

  right(): void {
    this.choose(1);
  }

  private choose(by: 1 | -1): void {
    this.button = BUTTONS[stepped(BUTTONS.indexOf(this.button), by, BUTTONS.length)]!;
    this.draw();
  }

  up(): void {
    this.walk(-1);
  }

  down(): void {
    this.walk(1);
  }

  /** Delete walks the mission; every other button the orders to give. */
  private walk(by: 1 | -1): void {
    if (this.button === 'delete') {
      const list = this.orders?.orders ?? [];
      const at = list.findIndex((l) => l.id === this.listed);
      this.listed = list[stepped(at, by, list.length)]?.id ?? null;
    } else if (this.world) this.give = stepped(this.give, by, this.givable(this.world).length);
    this.draw();
  }

  enter(): void {
    const b = this.button;
    if (b === 'new' || b === 'add') {
      const order = this.world && this.givable(this.world)[this.give];
      if (order) this.m.send({ kind: b, order });
    } else if (b === 'delete') {
      if (this.listed !== null) this.m.send({ kind: 'delete', id: this.listed });
    } else this.m.send({ kind: b });
  }

  clickButton(at: number): void {
    this.button = BUTTONS[at] ?? this.button;
    this.enter();
    this.draw();
  }

  clickRow(list: number, at: number): void {
    if (list === 0) {
      this.listed = this.orders?.orders[at]?.id ?? this.listed;
      this.button = 'delete';
    } else {
      this.give = at;
      if (this.button === 'delete') this.button = 'new';
    }
    this.draw();
  }

  model(): OrderModel {
    const t = TEXT.preview.orders.mission;
    const { orders, world } = this;
    const list = orders?.orders ?? [];
    const deleting = this.button === 'delete';
    const head: string[] = [];
    if (orders) head.push(orders.active ? t.active : t.onHold);
    const a = this.arrives;
    if (a) head.push(t.arrives(this.boundName(a), a.seconds > 0 ? timeText(a.seconds) : t.atRest));
    if (orders && orders.con !== null) head.push(t.con(this.m.person(orders.con) ?? t.someone));
    const give: OrderRow[] = world ? this.givable(world).map((o) => ({ text: orderText(o, world), note: this.noteOf(o) })) : [];
    return {
      title: t.title,
      tab: t.tab,
      buttons: BUTTONS.map((b) => t.buttons[b]),
      button: BUTTONS.indexOf(this.button),
      head,
      lists: [
        { title: t.listTitle, rows: list.map((l) => ({ text: orderText(l.order, world) })), at: deleting ? list.findIndex((l) => l.id === this.listed) : null, empty: t.none },
        { title: t.giveTitle, rows: give, at: deleting ? null : this.give, empty: t.noWorld },
      ],
      warnings: (orders?.lacks ?? []).map((l) => t.lacks[l]),
      hint: t.hint,
    };
  }

  /** The order to attack is last, so that it moves no other row. */
  private givable(world: PreviewWorld): PreviewShipOrder[] {
    return givable(world, this.orders?.enemies === true);
  }

  private boundName(a: PreviewArrives): string {
    const t = TEXT.preview.orders.mission;
    const name = a.navPoint ? t.navPoint : ((a.to.kind === 'star' ? this.world?.stars[a.to.which] : this.world?.globes[a.to.which])?.name ?? '');
    return a.elsewhere ? t.elsewhere(name) : name;
  }

  /** How far it is, and for Orbit and Land on whether that is too far to go without warp. */
  private noteOf(o: PreviewShipOrder): string | undefined {
    const t = TEXT.preview.orders.mission;
    const orders = this.orders;
    if (!orders || o.kind === 'stay' || o.kind === 'attack') return undefined;
    const far = o.kind === 'travelDirect' ? undefined : (orders.globes[o.to] ?? 0) > FAR_FT || this.world?.globes[o.to]?.star !== orders.system;
    const ft = o.kind === 'travelDirect' ? orders.stars[o.to] : orders.globes[o.to];
    if (ft === undefined) return undefined;
    const range = t.range(Math.round(ft / FT_PER_KM).toLocaleString('en-US'));
    return far ? `${range}. ${t.far}` : range;
  }
}

export function timeText(seconds: number): string {
  const t = TEXT.preview.orders.mission.time;
  const s = Math.ceil(seconds);
  if (s < 60) return t.seconds(s);
  return s < 3600 ? t.minutes(Math.floor(s / 60), s % 60) : t.hours(Math.floor(s / 3600), Math.floor((s % 3600) / 60));
}

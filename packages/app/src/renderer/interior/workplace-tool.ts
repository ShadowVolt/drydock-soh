// SPDX-License-Identifier: MIT
// A whole working place with one click: the shelf's Helm, Navigator, Engineer and the others put the desk, the screen, the seat and the place of whoever works there on the wall or
// the floor that was clicked, as one undo step (api.addUse with `desk`, `seat` and `module`). A ghost shows it before. The kinds and what each takes are here once, for the shelf too.
//
// On an object that stands in the room, a console of the user's own say, no desk is made: the screen stands on it and goes along with it.
import * as api from '@drydock-soh/core/api';
import { playerSize } from './players';
import { FEET_PER_METER } from '../../shared/grid-snap';
import { roomRefOf, type RoomId } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import { el } from '../systems/dom';
import type { InteriorDeps, Mods, Px } from './deps';
import { dot, minus, plus } from './draw';
import { button } from './fields';
import { RoomAim, type Aimed } from './room-aim';
import { commitRooms } from './room-edits';
import type { InteriorChange } from './state';
import type { InteriorTool } from './tools';
import { LEVEL } from './things/at-pointer';
import { placeOn } from './things/attach-tool';

const P = api.PART_TYPES;
export type WorkKind = keyof typeof TEXT.interior.workplace.kinds;
/** The one module a sensor station can hold, by its catalog number (core-rs/rust/src/checks/data.rs, SENSOR_MODULE). */
const SENSOR_MODULE = 263;
/**
 * The station of each kind, in the shelf's order, and whether the one who works there sits: a medic and a transporter's operator stand, and get no seat. `module`: what the
 * station works, only where there is nothing to choose. A drive or a bay that has no volume yet can keep a ship from launching, so those stay the user's to choose.
 */
export const WORKPLACES: Readonly<Record<WorkKind, { readonly type: number; readonly sits: boolean; readonly module?: number }>> = {
  helm: { type: P.StationHelm, sits: true },
  navigator: { type: P.StationNavigator, sits: true },
  engineer: { type: P.StationEngineer, sits: true },
  fireControl: { type: P.StationFireControl, sits: true },
  sensor: { type: P.StationSensor, sits: true, module: SENSOR_MODULE },
  shield: { type: P.StationShield, sits: true },
  medic: { type: P.StationMedic, sits: false },
  transporter: { type: P.StationTransporter, sits: false },
  command: { type: P.StationCommand, sits: true },
  powerRelay: { type: P.StationPowerRelay, sits: true },
};
export const WORK_KINDS = Object.keys(WORKPLACES) as readonly WorkKind[];

/** On a wall the screen hangs where it was clicked, but no lower or higher than somebody can work at it: its middle over the floor, in feet, for a human. */
const SCREEN_LOW_FT = 0.9 * FEET_PER_METER, SCREEN_HIGH_FT = 1.5 * FEET_PER_METER;

/** The one edit that puts a working place of `kind` where the pointer aims; null on a ceiling, where nobody can work, and on a wall with no floor under it. */
export function workplaceAt(kind: WorkKind, on: Aimed, size = 1): api.Edit | null {
  const { type, sits, module } = WORKPLACES[kind];
  const up = dot(on.normal, on.up);
  if (on.object === null && up < -LEVEL) return null;
  let { point } = on;
  if (on.object === null && Math.abs(up) <= LEVEL) {
    if (!on.floor) return null;
    // Along the wall, up or down: it may lean, and in a ring up is another way at each place.
    const over = dot(minus(point, on.floor.at), on.up);
    const slope = plus(on.up, on.normal, -up);
    point = plus(point, slope, (Math.max(SCREEN_LOW_FT * size, Math.min(SCREEN_HIGH_FT * size, over)) - over) / dot(slope, on.up));
  }
  const at = placeOn(type, point, on.normal, on.up, on.toward, on.object === null);
  return api.addUse(roomRefOf(on.room), {
    kind: 'station', type, at,
    ...(on.object === null ? { desk: 'block' as const } : { attachTo: on.object }),
    ...(sits ? { seat: 'block' as const } : {}),
    ...(module === undefined ? {} : { module }),
  });
}

export class WorkplaceTool implements InteriorTool {
  readonly panel = el('div', 'attach-tool');
  private readonly kind: WorkKind | null;
  private readonly aim: RoomAim;

  /** The kind stands in the state: `toolWith.work`. */
  constructor(protected readonly d: InteriorDeps) {
    const t = TEXT.interior.workplace;
    this.kind = d.state.toolWith.work ?? null;
    this.aim = new RoomAim(d, () => (d.state.rooms.length === 1 ? d.state.activeRoom : null));
    if (this.kind) this.panel.append(el('p', 'what', t.kinds[this.kind]), el('p', 'note', `${t.tips[this.kind]} ${WORKPLACES[this.kind].sits ? t.whole : t.wholeStanding}`), button(TEXT.interior.uses.done, () => d.state.openTool(null)));
  }

  prompt(): string {
    return this.kind === null ? '' : TEXT.interior.workplace.prompt(TEXT.interior.workplace.kinds[this.kind]);
  }
  hover(px: Px): void {
    if (this.aim.busy) return;
    const put = this.placing(px);
    this.aim.show(put && 'edits' in put ? put : null);
  }
  left(): void {
    if (!this.aim.busy) this.aim.show(null);
  }
  click(px: Px, _mods: Mods): boolean {
    if (this.aim.busy || this.kind === null) return true;
    const t = TEXT.interior.workplace;
    const put = this.placing(px);
    if (put && 'edits' in put) void this.send(put.room, put.edits, t.label(t.kinds[this.kind]));
    else this.d.ctx.status(put ? put.why : TEXT.interior.place.nowhere, 'warning');
    return true;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design')) this.aim.again();
  }
  dispose(): void {
    this.aim.dispose();
  }

  private placing(px: Px): { readonly room: RoomId; readonly edits: readonly api.Edit[] } | { readonly why: string } | null {
    const on = this.kind && this.aim.at(px);
    if (!on) return null;
    if (on.room === null) return { why: TEXT.interior.uses.inNoRoom };
    const edit = workplaceAt(this.kind!, on, playerSize(this.d));
    return edit ? { room: on.room, edits: [edit] } : { why: TEXT.interior.workplace.noPlace };
  }

  /** One step; then the tool waits for the next place, and the bar has core's note on what is still to choose. */
  private async send(room: RoomId, edits: readonly api.Edit[], label: string): Promise<void> {
    await this.aim.sending(() => commitRooms(this.d, label, [room], edits, (notes) => [...notes, TEXT.interior.workplace.more].join(' ')));
  }
}

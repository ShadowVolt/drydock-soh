// SPDX-License-Identifier: MIT
// What every panel, tool and drawing of the Interior tab reads: the picked rooms, the floor the ship is cut at, the open tool, Snap,
// the newest list of rooms, and whether the game's parts show. One object owns it for the window, and there is one
// way to hear of a change: onChange, told once for each call with what changed. It is view state: nothing here is saved or
// undone. The picked parts stay the window's Selection; rooms and parts are never picked together (interior-workspace.ts).
import type * as api from '@drydock-soh/core/api';
import { isFound, type RoomId, type RoomListRow, type RoomsView } from '../../shared/interior-protocol';
import type { DocumentHost } from '../document';
import type { GamePartsControl } from '../workspaces';
import { Follower } from './follow';
import type { LevelSurface } from './level-surface';
import type { Hanging } from './things/hang-tool';
import type { WorkKind } from './workplace-tool';

/** The tools that wait for clicks or drags in the view (tools.ts has what each is). */
export type ToolId =
  | 'block' | 'outline' | 'useShape' | 'markEntrance' // place-tool.ts, outline-tool.ts, shape-tool.ts, entrance-tool.ts
  | 'door' | 'opening' | 'window' | 'corridor' | 'steps' | 'lift' // link-tool.ts, corridor-tool.ts, steps-tool.ts, lift-tool.ts
  | 'splitRoom' | 'tryShip' // split-tool.ts, ship-in-room.ts
  | 'platform' | 'firingPoint' // platform-tool.ts, firing-tool.ts
  | 'gravityCurve' // outline-tool.ts drawing a path for a room's down
  | 'walkedSpace' // outline-tool.ts drawing where people can walk
  | 'roomPieces' // pieces-tool.ts picking pieces of a room for an area of gravity or light
  | 'attach' | 'route' // uses-panel.ts, route-panel.ts
  | 'putOnWall' | 'arrange' // arrange-tool.ts
  | 'workplace' // workplace-tool.ts
  | 'thing'; // things/hang-tool.ts

/** What a tool is opened with by whoever opens it. */
export interface ToolWith {
  /** The steps tool: which kind it starts as (a gap's offer). */
  readonly steps?: api.StepsSpec['kind'];
  /** 'platform' (platform-tool.ts): how it is drawn. */
  readonly platform?: 'box' | 'corners' | 'floor';
  /** The lift tool: the lift a stop is added to; left out, it makes a new one. */
  readonly lift?: string;
  /** The steps and lift tools: the gap they are to close. It goes in the same step when they join its rooms. */
  readonly gap?: string;
  /** 'attach' (uses-panel.ts): the part that takes its place from the next click's object; or what is put where the next click is. 'firingPoint' (firing-tool.ts): the station. */
  readonly part?: number;
  /** `room`: the picked one; null: whichever the click falls in. */
  readonly use?: { readonly room: RoomId | null; readonly kind: api.UseSpec['kind']; readonly type: number };
  /** 'workplace' (workplace-tool.ts): what is worked there. */
  readonly work?: WorkKind;
  /** 'opening': to the outside, however far that is, and not to a room beside this one. */
  readonly space?: boolean;
  /** 'thing' (things/hang-tool.ts): what hangs at the pointer. */
  readonly thing?: Hanging;
  /** 'arrange' (arrange-tool.ts): which form. */
  readonly arrange?: 'row' | 'ring' | 'mirror' | 'align' | 'space';
  /** 'route' (route-panel.ts): the saved route it opens with. */
  readonly route?: string;
  /** 'gravityCurve': what is done with the path once it is ended; the tool itself sends no edit. */
  readonly drawn?: (path: { readonly corners: readonly api.Corner[]; readonly closed: boolean; readonly on: LevelSurface }) => void;
  /** 'roomPieces': the kept room whose pieces are picked, and what is done with them; the tool itself sends no edit. */
  readonly pieces?: { readonly room: string; readonly taken: (ids: readonly string[]) => void };
}

/**
 * What changed: the picked `rooms`, the picked `link`, the `floor` shown, the `view` (the list of rooms, new after each step), the
 * open `tool`, `snap`, which `space` of the room is meant, whether the `game` parts show, or the `design` itself (a step, before its `view` is there).
 */
export type InteriorChange = 'rooms' | 'link' | 'floor' | 'view' | 'tool' | 'snap' | 'turn' | 'space' | 'game' | 'design' | 'insideRoom';

/** Floors this near in height are one: the game's own distance for standing on the ground, as the core reads them (rust/src/interior/floors.rs). */
export const SAME_FLOOR_FT = 0.25;

export class InteriorState {
  private picked: readonly RoomId[] = [];
  private floorNow: number | null = null;
  private toolNow: ToolId | null = null;
  private withNow: ToolWith = {};
  private linkNow: string | null = null;
  private insideRoomNow: RoomId | null = null;
  private snapNow = true;
  private spaceNow: 'both' | 'seen' | 'walked' = 'both';
  private viewNow: RoomsView | null = null;
  private failedNow: string | null = null;
  private readonly listeners = new Set<(what: ReadonlySet<InteriorChange>) => void>();
  private follower: Follower<'rooms'> | null = null;
  private offGame: () => void = () => undefined;

  constructor(private readonly o: { host(): DocumentHost; gameParts?: GamePartsControl | undefined }) {}

  /** Calls `fn` after each change with what changed; answers what stops it. */
  onChange(fn: (what: ReadonlySet<InteriorChange>) => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  // ------------------------------------------------------------------ rooms

  /** The picked rooms, the last one the active one. */
  get rooms(): readonly RoomId[] {
    return this.picked;
  }
  get activeRoom(): RoomId | null {
    return this.picked.at(-1) ?? null;
  }
  /** Picks `ids` alone, or adds them, or turns each about ('toggle'). */
  pickRooms(ids: readonly RoomId[], how: 'only' | 'add' | 'toggle' = 'only'): void {
    const rest = how === 'only' ? [] : this.picked.filter((r) => !ids.includes(r));
    const more = how === 'toggle' ? ids.filter((r) => !this.picked.includes(r)) : ids;
    if (this.setRooms([...rest, ...new Set(more)])) this.showFloorOf(this.activeRoom);
  }
  /** The list as the worker last gave it, null before the first answer. While a step is on its way it is of the design before. */
  get view(): RoomsView | null {
    return this.viewNow;
  }
  /** Why there is no list, in core's words. */
  get failed(): string | null {
    return this.failedNow;
  }
  row(id: RoomId): RoomListRow | null {
    return this.viewNow?.rooms.find((r) => r.id === id) ?? null;
  }

  /** The picked joint, by its key: a lift, a gap or an entrance whose panel shows and whose handles are drawn. It stands beside the picked rooms. */
  get link(): string | null {
    return this.linkNow;
  }
  pickLink(key: string | null): void {
    if (key === this.linkNow) return;
    this.linkNow = key;
    this.tell('link');
  }

  /** Persistent step-inside room scope (double-click shell or click child row in SceneOutliner). */
  get insideRoom(): RoomId | null {
    return this.insideRoomNow;
  }
  enterRoom(id: RoomId): void {
    if (this.insideRoomNow === id) return;
    this.insideRoomNow = id;
    this.tell('insideRoom');
  }
  leaveRoom(): void {
    if (this.insideRoomNow === null) return;
    this.insideRoomNow = null;
    this.tell('insideRoom');
  }
  /** Clears `insideRoom` if that room is no longer present in the current view. */
  syncInsideRoom(): boolean {
    if (this.insideRoomNow !== null && this.viewNow && !this.viewNow.rooms.some((r) => r.id === this.insideRoomNow)) {
      this.insideRoomNow = null;
      return true;
    }
    return false;
  }

  // ------------------------------------------------------------------ floors

  /** The height of the floor the ship is cut open over, in the ship's feet; null: the ship whole. */
  get floor(): number | null {
    return this.floorNow;
  }
  /** The heights the rooms' floors are at, the lowest first. */
  get floors(): readonly api.RoomFloor[] {
    return this.viewNow?.floors ?? [];
  }
  /** Whether there is a floor to cut over. The row with the arrows and Whole Ship is there by this, and so is the cut. */
  get hasFloors(): boolean {
    return this.floors.length > 0;
  }
  /** The floor shown with the rooms on it; null for none, or where no room stands at that height any more. */
  get floorRow(): api.RoomFloor | null {
    const z = this.floorNow;
    return z === null ? null : (this.floors.find((f) => Math.abs(f.z - z) <= SAME_FLOOR_FT) ?? null);
  }
  showFloor(z: number | null): void {
    if (z === this.floorNow) return;
    this.floorNow = z;
    this.tell('floor');
  }
  /** The next floor there is, up or down; with none shown, the lowest. False at an end, or with no rooms. */
  stepFloor(by: 1 | -1): boolean {
    const now = this.floorNow;
    const zs = this.floors.map((f) => f.z);
    const next = now === null ? zs[0] : by > 0 ? zs.find((z) => z > now + SAME_FLOOR_FT) : zs.filter((z) => z < now - SAME_FLOOR_FT).at(-1);
    if (next === undefined) return false;
    this.showFloor(next);
    return true;
  }
  /** Whether a room is to be seen with the floor shown: it stands on it, or reaches up through it. A leaning room has no height of its own and always is. */
  atFloor(id: RoomId): boolean {
    const [z, row] = [this.floorNow, this.row(id)];
    if (z === null || !row || row.floorFt === null) return true;
    const over = z - row.floorFt;
    return Math.abs(over) <= SAME_FLOOR_FT || (over > 0 && row.plan !== null && row.plan.heightFt > over + SAME_FLOOR_FT);
  }
  /** The cut goes to a room's floor. */
  private showFloorOf(id: RoomId | null): void {
    const z = id === null ? null : (this.row(id)?.floorFt ?? null);
    if (z !== null) this.showFloor(z);
  }

  // ------------------------------------------------------------------ the tool, Snap, the game's parts

  get tool(): ToolId | null {
    return this.toolNow;
  }
  /** Opens a tool in place of the one open, or closes it with null (tools.ts makes and drops the tool itself). */
  openTool(id: ToolId | null, w?: ToolWith): void {
    if (id === this.toolNow) {
      if (id === null || !w) return;
      this.openTool(null);
    }
    this.toolNow = id;
    this.withNow = w ?? {};
    this.tell('tool');
  }
  /** What the open tool was opened with. */
  get toolWith(): ToolWith {
    return this.withNow;
  }
  /** Whether drags and placing snap; holding Ctrl turns it about (snaps.ts). */
  get snap(): boolean {
    return this.snapNow;
  }
  setSnap(on: boolean): void {
    if (on === this.snapNow) return;
    this.snapNow = on;
    this.tell('snap');
  }
  /**
   * How deep the pick is in the active room: all of it, or one of its two spaces, the one that is seen or the one where people can be. A second click in the
   * same place goes from one to the next, and the card says and sets it. Picking another room goes back to all of it. Single parts are the window's Selection.
   */
  get space(): 'both' | 'seen' | 'walked' {
    return this.spaceNow;
  }
  setSpace(space: 'both' | 'seen' | 'walked'): void {
    if (space === this.spaceNow) return;
    this.spaceNow = space;
    this.tell('space');
  }
  /** Keep turn was switched (arrange-tool.ts holds it): its tick and the menu's are drawn again. */
  turnKept(): void {
    this.tell('turn');
  }
  /** Whether the parts only the game reads show: the app's setting, which `ctx.gameParts.set` changes. */
  get gameParts(): boolean {
    return this.o.gameParts?.shown() ?? false;
  }

  // ------------------------------------------------------------------ the workspace's calls

  /** Interior is worked in: the list is asked for and followed. */
  start(): void {
    this.stop();
    this.fresh = new Promise((is) => (this.isFresh = is));
    this.follower = new Follower<'rooms'>({
      host: this.o.host,
      ask: () => ({ kind: 'rooms' }),
      got: (v) => this.took(v),
      failed: (why) => {
        this.failedNow = why;
        this.tell('view');
        this.isFresh();
      },
    });
    this.offGame = this.o.gameParts?.onChange(() => this.tell('game')) ?? (() => undefined);
    this.follower.changed();
  }
  /** Resolves once the list is of the design as it was at `start` or later, or can't be had. */
  fresh: Promise<void> = Promise.resolve();
  private isFresh: () => void = () => undefined;

  /** Nothing more is asked. What is picked and shown stays for the next time. */
  stop(): void {
    this.isFresh();
    this.follower?.stop();
    this.follower = null;
    this.offGame();
    this.offGame = () => undefined;
  }
  /** The design took a step. */
  stepped(): void {
    this.tell('design');
    this.follower?.changed();
  }
  /** Another design is open: its rooms are others, so nothing picked or shown carries over. Snap stays. */
  opened(): void {
    this.picked = [];
    this.spaceNow = 'both';
    this.floorNow = null;
    this.linkNow = null;
    this.insideRoomNow = null;
    this.toolNow = null;
    this.withNow = {};
    this.viewNow = null;
    this.failedNow = null;
    this.tell('rooms', 'space', 'link', 'floor', 'tool', 'view', 'design');
    this.follower?.changed();
  }

  /**
   * A new list. A found room that Drydock keeps track of now is followed to its new name, and back when that step is undone; what is gone
   * is no longer picked. The cut goes along with the picked room when that went up or down.
   */
  private took(v: RoomsView): void {
    const before = this.viewNow;
    this.viewNow = v;
    this.failedNow = null;
    const what: InteriorChange[] = ['view'];
    const active = this.activeRoom;
    const now = this.picked.flatMap((id) => {
      if (v.rooms.some((r) => r.id === id)) return [id];
      const parts = isFound(id) ? [Number(id.slice(5))] : (before?.rooms.find((r) => r.id === id)?.parts ?? []);
      const now = v.rooms.find((r) => (isFound(id) || r.key === null) && parts.some((p) => r.parts.includes(p) || r.own.includes(p)));
      return now ? [now.id] : [];
    });
    if (now.length !== this.picked.length || now.some((id, i) => id !== this.picked[i])) {
      this.picked = [...new Set(now)];
      what.push('rooms');
    }
    // By the name it had then: one that is kept from now on, or no longer, goes by another, and may stand on another floor.
    const [was, is] = [before?.rooms.find((r) => r.id === active)?.floorFt ?? null, v.rooms.find((r) => r.id === this.activeRoom)?.floorFt ?? null];
    if (this.floorNow !== null && was !== null && is !== null && was !== is && Math.abs(was - this.floorNow) <= SAME_FLOOR_FT) {
      this.floorNow = is;
      what.push('floor');
    }
    // With the last level floor gone, so is Whole Ship: the ship is whole again.
    if (this.floorNow !== null && !this.hasFloors) {
      this.floorNow = null;
      what.push('floor');
    }
    if (this.linkNow !== null && !Object.hasOwn(this.o.host().companion.rooms?.links ?? {}, this.linkNow)) {
      this.linkNow = null;
      what.push('link');
    }
    if (this.syncInsideRoom()) what.push('insideRoom');
    this.tell(...what);
    this.isFresh();
  }

  private setRooms(ids: readonly RoomId[]): boolean {
    if (ids.length === this.picked.length && ids.every((r, i) => r === this.picked[i])) return false;
    this.picked = ids;
    const deep = this.spaceNow !== 'both';
    this.spaceNow = 'both';
    this.tell('rooms', ...(deep ? (['space'] as const) : []));
    return true;
  }
  private tell(...what: InteriorChange[]): void {
    const set: ReadonlySet<InteriorChange> = new Set(what);
    for (const fn of [...this.listeners]) fn(set);
  }
}

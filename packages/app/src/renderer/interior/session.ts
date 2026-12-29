// SPDX-License-Identifier: MIT
// The working half of Interior, apart from its panels: the state, the open tool, the pointer, the drawings with what of them can
// be dragged, and the floor's cut. It stands while the tab shows, and on every other tab for as long as a command, a tool or a form
// of Interior needs it: a tool begun anywhere outlasts a change of tab, and ends the session with itself. What is here needs no panel.
import * as THREE from 'three';
import type { DocumentHost } from '../document';
import type { WorkspaceContext } from '../workspaces';
import { CorridorCorners } from './corridor-tool';
import { FloorCut } from './floor-cut';
import { onPageStart, takeKeys } from '../frame/page-parts';
import type { SlotTool } from '../frame/tool-slot';
import { thingsStand } from '../model/new-part-choice';
import { leavesKeys } from '../pressed-control';
import { roomRefOf } from '../../shared/interior-protocol';
import { el } from '../systems/dom';
import type { InteriorDeps, InteriorDrawing, InteriorPanel, Px } from './deps';
import { PreviewBoard, type GripSource } from './drag';
import { DragLinks } from './drag-links';
import { CrewView } from './crew/crew-view';
import { FitMarks } from './fit-marks';
import { GravityGrips } from './gravity-grips';
import { goBehind } from './land-aim';
import { Hands } from './hands/hands';
import { HeldThing } from './hands/held';
import { NewRoomDrag } from './hands/new-room';
import { registerRoomActions } from './hands/room-actions';
import { roomsSubject } from './hands/rooms-session';
import { WalkedGrips } from './hands/walked-grips';
import { LiftGrips } from './lift-tool';
import { OperatorGrips } from './operator-grips';
import { RoomCorners } from './hands/room-corners';
import { LevelView } from './look/level-view';
import { SolidMarks } from './people-panel';
import { BerthMarks } from './berth-marks';
import { CanopyMarks } from './canopy-marks';
import { DownArrows } from './look/down-arrows';
import { GlassHull } from './look/glass-hull';
import { NearWalls } from './look/near-walls';
import { Person } from './look/person';
import { InteriorPointer } from './pointer';
import { boxRooms } from './room-box';
import { RoomPick } from './room-pick';
import { InteriorState, type InteriorChange, type ToolId } from './state';
import { AtPointer } from './things/at-pointer';
import { ThingGrips } from './things/drag-thing';
import { ToolBox } from './tools';
import { setSubjectSource, subjectSource, type SubjectSource } from '../view/session-subject';

/** The state, kept while the window is open: leaving the tab and coming back shows the same rooms and floor. */
let state: InteriorState | null = null;
let stateOf: DocumentHost | null = null;

/** The window's Interior state, let go of what was picked and shown when another design was opened since. */
export function interiorState(ctx: WorkspaceContext): InteriorState {
  state ??= new InteriorState({ host: () => ctx.session.host, gameParts: ctx.gameParts });
  const another = stateOf !== null && stateOf !== ctx.session.host;
  // First: opened() tells its listeners, and one of them may ask for the state again.
  stateOf = ctx.session.host;
  if (another) state.opened();
  return state;
}

/** A form in the tool slot: Save room, Room light. */
export interface InteriorForm extends InteriorPanel {
  /** What of it can be dragged in the view while it stands, before all else there, and what the line at the pointer says of that. */
  readonly grips?: GripSource & { says(px: Px): string | null };
  /** It stands in the slot: the focus goes where typing starts. */
  shown?(): void;
}
/** Tools a panel of the tab is given the outcome of: they end with the tab. */
const PANELS_OWN: ReadonlySet<ToolId | null> = new Set<ToolId | null>(['gravityCurve', 'roomPieces']);
const ALL: ReadonlySet<InteriorChange> = new Set<InteriorChange>(['rooms', 'link', 'floor', 'view', 'tool', 'snap', 'space', 'game', 'design']);

let now: InteriorSession | null = null;
/** The session while it stands, else null. */
export const sessionNow = (): InteriorSession | null => now;
/** The session, begun when there is none. It ends by itself: see `with`, `enter` and the tools. */
export const beginSession = (ctx: WorkspaceContext): InteriorSession => (now ??= new InteriorSession(ctx));

export class InteriorSession {
  readonly d: InteriorDeps;
  readonly tools: ToolBox;
  readonly pointer: InteriorPointer;
  readonly cut: FloorCut;
  private readonly state: InteriorState;
  private readonly drawings: InteriorDrawing[] = [];
  private readonly offs: (() => void)[] = [];
  private host: DocumentHost;
  private offHost: () => void;
  private form: { readonly panel: InteriorForm; readonly held: SlotTool } | null = null;
  private tab = false;
  private works = 0;
  /** What lies under a place, for a click and for the right one. */
  readonly picker: RoomPick;
  readonly held = new HeldThing();
  readonly hands: Hands;
  private readonly newRoom: NewRoomDrag;
  /** The hull as glass, whose button stands in the view's row while the tab shows. */
  readonly glass: GlassHull;
  /** The ship as its crew have it: the view and the column of Crew read it. */
  readonly crew: CrewView;
  /** What the view's G, R, S, handles and Tab work on while rooms are picked, for as long as the tab shows. */
  private readonly subject: SubjectSource;

  constructor(private readonly ctx: WorkspaceContext) {
    const state = (this.state = interiorState(ctx));
    let cut: FloorCut | null = null;
    const overlay = new THREE.Group();
    overlay.name = 'interior';
    const d: InteriorDeps = (this.d = { ctx, state, host: () => ctx.session.host, surface: () => cut?.surface ?? null, previews: new PreviewBoard(), overlay, held: this.held, pull: (to) => this.hands.pull(to), instead: (what) => this.hands.instead(what) });
    this.subject = roomsSubject(d);
    ctx.view.scene.overlays.add(overlay);
    this.offs.push(() => void ctx.view.scene.overlays.remove(overlay));
    this.tools = new ToolBox(d);

    // Drawings, and what of them can be dragged: the first that takes a press has it.
    const draw = <D extends InteriorDrawing>(x: D): D => {
      this.drawings.push(x);
      return x;
    };
    this.cut = cut = draw(new FloorCut(d));
    this.glass = draw(new GlassHull(d));
    draw(new NearWalls(d));
    draw(new DownArrows(d));
    draw(new Person(d));
    const crew = (this.crew = draw(new CrewView(d)));
    draw(new LevelView(d));
    draw(new FitMarks(d));
    draw(new DragLinks(d));
    draw(new SolidMarks(d));
    draw(new BerthMarks(d));
    draw(new CanopyMarks(d));
    const hands = (this.hands = draw(new Hands(d, this.held)));
    hands.crewHas = (px) => crew.has(px);
    const corners = new RoomCorners(d);
    const newRoom = (this.newRoom = new NewRoomDrag(d));
    this.offs.push(() => newRoom.dispose());
    const grips: GripSource[] = [
      draw(new OperatorGrips(d)), draw(new GravityGrips(d)), draw(new LiftGrips(d)), draw(new ThingGrips(d, draw(new AtPointer(d)))), draw(new CorridorCorners(d)), draw(corners), draw(new WalkedGrips(d)), hands,
      newRoom,
    ];

    const picker = (this.picker = new RoomPick(d));
    const none: readonly GripSource[] = [];
    const onTab = (): boolean => this.tab;
    const formGrips = (): readonly GripSource[] => (this.form?.panel.grips ? [this.form.panel.grips, ...grips] : grips);
    this.pointer = new InteriorPointer(d, {
      tool: () => this.tools.current,
      right: () => this.tools.rightClick(),
      // Off the tab only the open tool has the pointer: what it leaves is the view's, and picks parts.
      get grips() {
        return onTab() ? formGrips() : none;
      },
      pick: (px, mods) => this.tab && ((ctx.jobs.interior.now === 'crew' && crew.click(px)) || hands.click(px, mods) || picker.pick(px, mods)),
      double: (px) => this.tab && (corners.double(px) || hands.double(px)),
      box: (ids, rect, how) => (this.tab ? boxRooms(d, ids, rect, how) : ids),
      name: (px) => {
        // A tool draws what the click would do and says whose place it is: the thing it goes by, where there is one.
        if (this.tools.current) return this.tools.current.name?.(px) ?? '';
        if (!this.tab) return null;
        // What a room is and does is said at the edge of the view (`pointed`). After the key for what lies behind, it is that thing's name.
        return this.newRoom.name;
      },
    });

    // The state's changes go to every part.
    this.offs.push(
      state.onChange((what) => this.changed(what)),
      ctx.slot.onChange(() => this.maybeOver()),
      ctx.session.onState(() => this.session()),
      // What the open tool has of its own is taken back before a step is: by the key and by Edit › Undo alike.
      ctx.actions.register('edit.undo', { takes: () => this.inTool('undo') !== null, run: () => this.inTool('undo')?.() }),
      registerRoomActions(d, () => this.tab),
      ctx.actions.register('edit.redo', { takes: () => this.inTool('redo') !== null, run: () => this.inTool('redo')?.() }),
    );
    this.host = ctx.session.host;
    this.offHost = this.host.onChange(() => state.stepped());
    state.start();
    this.changed(ALL);
  }

  /** The tab shows: it stays until `leave`. */
  enter(): void {
    this.tab = true;
    setSubjectSource(this.subject);
    // What a pull there would mean, or whose room it is, in one line at the edge of the view.
    this.ctx.view.pointed = (px) => {
      const said = px && !this.busy && this.tools.current === null ? (this.form?.panel.grips?.says(px) ?? this.hands.says(px)) : null;
      const first = said === null && px && !this.busy && this.tools.current === null && !this.crew.has(px) ? this.picker.under(px)[0] : undefined;
      const words = said || (first && 'room' in first ? (this.state.row(first.room)?.name ?? null) : null);
      this.hands.tell(words);
      return words ? 'elsewhere' : null;
    };
  }
  /** The tab is left. An open tool or form goes on, with the floor's cut it is used on. */
  leave(): void {
    this.tab = false;
    if (subjectSource() === this.subject) setSubjectSource(null);
    this.held.clear();
    this.ctx.view.pointed = null;
    if (PANELS_OWN.has(this.state.tool)) this.state.openTool(null);
    this.maybeOver();
  }

  /** Runs `work` on the list as it is now, and stands until it is done. */
  async with(work: () => void | Promise<unknown>): Promise<void> {
    this.works++;
    try {
      await this.state.fresh;
      await work();
    } finally {
      this.works--;
      this.maybeOver();
    }
  }

  /** Opens a form in the slot, in place of the tool or form there. `make` is given what closes it; `title` goes over one with none of its own. */
  openForm(name: string, make: (shut: () => void) => InteriorForm, title?: string): void {
    const { slot } = this.ctx;
    const panel = make(() => slot.closeOf(held));
    const element = el('div', 'interior-tool');
    element.append(...(title === undefined ? [] : [el('div', 'tool-title', title)]), panel.element);
    const held: SlotTool = {
      element,
      dispose: () => {
        if (this.form?.held === held) this.form = null;
        panel.dispose();
      },
    };
    this.works++; // closing what was open must not end the session under the new one
    try {
      slot.open(`interior.${name}`, held);
      this.form = { panel, held };
    } finally {
      this.works--;
    }
    panel.shown?.();
  }

  get busy(): boolean {
    return this.pointer.busy;
  }

  key(e: KeyboardEvent): boolean {
    if (this.pointer.key(e)) return true;
    // A field keeps what is typed into it; edit mode has its own keys.
    if (this.ctx.view.edit.on || (e.target instanceof HTMLElement && !leavesKeys(e.target) && e.target.closest('input, textarea, select, [contenteditable]'))) return false;
    if (!(this.tools.current?.key?.(e) ?? (this.tab && !this.ctx.slot.now && this.hands.key(e)))) return false;
    e.preventDefault();
    return true;
  }

  /** Whether something is being placed at the pointer: by the open tool, or by a drag that would draw a room. */
  get placing(): boolean {
    const px = this.ctx.view.pointer;
    if (!px || this.ctx.view.edit.on) return false;
    return this.tools.current !== null || (this.tab && !this.ctx.slot.now && this.newRoom.takes(px));
  }
  /** What lies behind the thing at the pointer is meant from now on. A drag that runs has the key itself (hands/new-room.ts). */
  behind(): void {
    const px = this.ctx.view.pointer;
    const tool = this.tools.current;
    if (!px || !this.placing) return;
    if (!tool) this.newRoom.behind(px);
    else {
      goBehind(px);
      tool.hover?.(px);
    }
    this.ctx.view.retip();
  }

  /** Ends once nothing needs it: looked at after what runs now, as one tool or form often opens another. */
  private maybeOver(): void {
    queueMicrotask(() => {
      if (now !== this || this.tab || this.works > 0 || this.form || this.state.tool !== null) return;
      now = null;
      this.dispose();
    });
  }

  private dispose(): void {
    this.state.stop();
    this.pointer.dispose();
    this.tools.dispose();
    this.state.openTool(null);
    this.offHost();
    for (const off of this.offs.splice(0)) off();
    for (const x of this.drawings.splice(0).reverse()) x.dispose();
    this.ctx.view.viewport.invalidate();
  }

  private changed(what: ReadonlySet<InteriorChange>): void {
    this.tools.update(what);
    // An open tool's presses are its own: no handles, and no drag that moves a part.
    if (what.has('tool')) this.ctx.view.setHandlesOff('interior', this.state.tool !== null);
    for (const x of this.drawings) x.update(what);
    this.form?.panel.update(what);
    // It was for what was picked, and nothing is.
    if (this.form?.panel.element.hidden) this.ctx.slot.closeOf(this.form.held);
    this.ctx.view.viewport.invalidate();
  }

  private inTool(way: 'undo' | 'redo'): (() => void) | null {
    return this.ctx.view.edit.on ? null : this.tools[way]();
  }

  private session(): void {
    if (this.ctx.session.host === this.host) return;
    this.offHost();
    this.held.clear();
    this.host = this.ctx.session.host;
    this.offHost = this.host.onChange(() => this.state.stepped());
    if (this.form) this.ctx.slot.closeOf(this.form.held);
    interiorState(this.ctx);
  }
}

/** Where a thing added with no place said stands: on the picked room's floor, at its middle, or on the floor shown, where the view looks. Null for neither. */
async function floorPicked(ctx: WorkspaceContext): Promise<readonly [number, number, number] | null> {
  const { rooms } = interiorState(ctx);
  if (rooms.length === 1) {
    const a = await ctx.session.host.interior<'room'>({ kind: 'room', room: roomRefOf(rooms[0]!) });
    if (a.ok) return a.found.middle;
  }
  const { viewport, scene } = ctx.view;
  const [w, h] = viewport.cssSize;
  const at = now?.d.surface()?.hit(viewport.ray([w / 2, h / 2]))?.at;
  const ship = scene.frameBox();
  return at && ship && at.every((x, i) => x >= ship.min[i]! && x <= ship.max[i]!) ? at : null;
}

// For the page's life: rooms and parts are never picked together, on any tab, so the newest pick is the one that counts; and an open
// tool has its keys wherever it is used.
onPageStart((ctx) => {
  thingsStand(floorPicked);
  const state = interiorState(ctx);
  // Alt+A and a click on nothing let go of the rooms too.
  ctx.selection.onNothing(() => state.pickRooms([]));
  state.onChange((what) => {
    if (!what.has('rooms') || !state.rooms.length) return;
    ctx.selection.set([]);
    ctx.references.set(null);
  });
  ctx.selection.onChange(() => {
    if (ctx.selection.ids.length) state.pickRooms([]);
  });
  ctx.references.onChange(() => {
    if (ctx.references.id !== null) state.pickRooms([]);
  });
  ctx.session.onState(() => void interiorState(ctx));
  takeKeys({
    key: (e) => now?.key(e) ?? false,
    keyUp: (e) => now?.pointer.keyUp(e),
    busy: () => now?.busy ?? false,
  });
});

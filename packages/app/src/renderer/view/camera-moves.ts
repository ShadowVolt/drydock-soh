// SPDX-License-Identifier: MIT
// The page's camera moves: Stand here and walk navigation, one of each per page, so each tab keeps its own. View state
// only: no undo step, nothing saved, no mark change. The view's own pointer code never sees these presses: the
// listeners here run first (capture), so view-pane.ts needs no hook of its own.
//
// Stand here comes from its mouse row (Alt+double-click by default, mouse-map.ts DoublePress) or from View › Stand Here,
// which waits for the next click. The floor is the drawn surface under the pointer the cut leaves (landing.ts partHit),
// facing what is up there (stand-here.ts floorAt). A walk (walk.ts) runs on its own key layer ('walk', keyContexts), takes pointer
// lock for mouse look when the window grants it, and ends with Enter or a left click (kept) or Esc or a right click
// (the camera back). Leaving the tab or the window puts the camera back; a step from the user or Claude leaves it going.
// Standing (after Stand here, or a walk kept) lasts until a drawn frame finds the camera moved from where it stood; a
// walk stands while it runs, and Esc out of it stands again only when it began standing. onStanding tells the page's
// cut (cut-view.ts CutView.stand), which rises meanwhile.
//
// A tab stands somebody in a room by standIn (WorkspaceContext.moves): a walk with bounds, whose Esc gives back the view from before.
// It leaves the page its keys but for its own (standKey), so that a step can be taken back meanwhile, and no pointer is locked: a drag
// looks round, pulling the picture along, and the wheel takes a step. It lasts until Esc, or until the camera is moved some other way.
//
// Prior art: Blender's Walk Navigation (a modal operator over pointer lock: confirm with a click or Enter, cancel with
// Esc or a right click, restoring the view) and its double-click handling in the keymap (event value DOUBLE_CLICK).
import type * as api from '@drydock-soh/core/api';
import { actionFor, ctrlHeld, withKeys, type ActionId, type Binding, type KeyContext } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import type { StatusFn } from '../status-message';
import { DoublePress, selectButton } from '../mouse-map';
import { eyeOf, windowCamera, type Orbit } from './camera-math';
import { isClick } from './navigation';
import { floorAt, standPose } from './stand-here';
import { heldOf, WalkSession, type WalkBounds, type WalkMove } from './walk';
import { swallowClicks } from './window-grab';

type Px = [number, number];

/** What the page lends the camera moves. */
export interface CameraMoveDeps {
  /** The view's element (#view): its canvas takes the presses, and `data-camera` and `data-walking` are set on it for the smoke test. */
  element: HTMLElement;
  viewport: { orbit: Orbit; basis(): { toward: api.Vec3 }; invalidate(): void; hideGrid?(by: 'stand', on: boolean): void };
  /** The drawn surface under `px` the cut leaves, with its world normal (landing.ts partHit); null for none. */
  surface(px: Px): { point: api.Vec3; normal: api.Vec3 } | null;
  /** The view's mode, for the mouse rows' contexts. */
  mode(): 'object' | 'edit';
  /** Whether a move, turn or resize runs: nothing here starts then. */
  busy(): boolean;
  /** Whether the pointer lock is another's (Preview's), which nothing here lets go of. */
  lockTaken?(): boolean;
  keymap(): readonly Binding[];
  /** Stand here's eye height, in feet (Settings.eyeHeightFt). */
  eyeFt(): number;
  status: StatusFn;
  /** The status bar's words now, so a wait that ends clears its own prompt and nothing another part wrote since. */
  statusNow(): string;
  /** Runs an action by id at a point (the registry's run), so a double press runs Stand here as its menu item does. */
  run(id: ActionId, at: Px): void;
  /** The user moved the camera: it stops following the design's box, and the worker is told (ViewPane.cameraMoved). */
  cameraMoved(): void;
  /** Calls `fn` before each draw (ViewPane.onDraw). */
  onDraw(fn: () => void): () => void;
}

/** Somebody who stands in a room: how fast they walk in feet a second, how far the picture turns with a drag, and how far a notch of the wheel takes them. */
const INSIDE_FT_S = 6;
const INSIDE_DEG_PX = 0.24;
const WHEEL_STEP_FT = 1.15;

/** Somebody in a room (standIn). */
interface Inside {
  readonly walk: WalkSession;
  /** The view from before, and whether it stood. */
  readonly before: Orbit;
  readonly stood: boolean;
  /** The camera as the walk had it last: another there means that somebody else moved it. */
  pose: Orbit;
  /** Where the pointer was last in a drag that looks round. */
  drag: Px | null;
}

export class CameraMoves {
  private readonly doubles = new DoublePress();
  /** View › Stand Here waits for a click: null, or the mode it waits in and the press it took (null before one). */
  private armed: { press: Px | null; button: number; mode: 'object' | 'edit'; prompt: string } | null = null;
  private walk: WalkSession | null = null;
  private readonly held = new Set<WalkMove>();
  private frame = 0;
  private last = 0;
  private locked = false;
  private stopSwallowing: () => void = () => undefined;
  private readonly offs: (() => void)[] = [];
  /** The camera as Stand here or a kept walk left it, while it stays there; null otherwise. */
  private stood: Orbit | null = null;
  /** Whether that is on a floor, at eye height over it. */
  private onFloor = false;
  /** Whether the walk under way began from a standing view. */
  private walkFromStood = false;
  private readonly standing = new Set<() => void>();
  private inside: Inside | null = null;
  /** The frame that walks on in a room, while a key is held. */
  private pace: number | null = null;
  /** What Stand here takes for a floor in place of the drawn surface alone: the surfaces of rooms that nothing is drawn on count too (landing.ts). */
  landsOn: CameraMoveDeps['surface'] | null = null;
  /** What is up for somebody on the surface at a place, given with its normal; left out or undefined, the ship's up (room-down.ts). */
  upOn: ((at: api.Vec3, normal: api.Vec3) => api.Vec3 | undefined) | null = null;

  constructor(private readonly d: CameraMoveDeps) {
    const opts = { capture: true };
    const on = (t: EventTarget, type: string, fn: (e: Event) => void): void => {
      t.addEventListener(type, fn, opts);
      this.offs.push(() => t.removeEventListener(type, fn, opts));
    };
    on(window, 'pointerdown', (e) => this.pointerDown(e as PointerEvent));
    on(window, 'pointerup', (e) => this.pointerUp(e as PointerEvent));
    on(window, 'pointermove', (e) => this.lookOn(e as PointerEvent));
    on(window, 'pointercancel', () => this.rest());
    on(window, 'mousemove', (e) => {
      if (this.walk) this.walk.look((e as MouseEvent).movementX, (e as MouseEvent).movementY);
    });
    on(d.element, 'wheel', (e) => {
      if (!this.walk && !this.inside) return;
      CameraMoves.eat(e);
      const { deltaY } = e as WheelEvent;
      if (!this.inside || deltaY === 0 || this.d.busy()) return;
      this.inside.walk.stride(deltaY < 0 ? WHEEL_STEP_FT : -WHEEL_STEP_FT, 0);
      this.seen(this.inside);
    });
    on(window, 'blur', () => {
      this.cancelWalk();
      this.rest();
    });
    on(document, 'pointerlockchange', () => {
      const now = document.pointerLockElement === this.canvas;
      // The window let the walk's lock go (Esc in some browsers takes it first): the walk ends as Esc ends it.
      if (this.locked && !now && this.walk) this.cancelWalk();
      // A lock granted after its walk ended goes at once.
      if (now && !this.walk && !this.d.lockTaken?.()) document.exitPointerLock();
      this.locked = now && this.walk !== null;
    });
    this.offs.push(
      d.onDraw(() => {
        d.element.dataset.camera = JSON.stringify(windowCamera(d.viewport.orbit)); // read by the smoke test
        // The camera moved away from where it stood (an orbit, a frame, a view preset): standing ends.
        if (this.stood && !sameOrbit(this.stood, d.viewport.orbit)) this.setStood(null);
        if (this.inside && !sameOrbit(this.inside.pose, d.viewport.orbit)) this.leaveRoom('stay');
      }),
    );
  }

  /** The eye while the camera stands or walks, else null. */
  get standingEye(): api.Vec3 | null {
    if (this.walk) return eyeOf(this.walk.pose);
    if (this.inside) return eyeOf(this.inside.pose);
    return this.stood ? eyeOf(this.stood) : null;
  }

  /** The feet of somebody who stands on a floor, and their up; null for a view that was walked to through the air, and while nobody stands. */
  get standingFeet(): { readonly at: api.Vec3; readonly up: api.Vec3 } | null {
    const pose = this.walk ? null : (this.inside?.pose ?? (this.onFloor ? this.stood : null));
    if (!pose) return null;
    const [eye, up, high] = [eyeOf(pose), pose.up ?? ([0, 0, 1] as const), this.d.eyeFt()];
    return { at: [eye[0] - up[0] * high, eye[1] - up[1] * high, eye[2] - up[2] * high], up };
  }

  /** Calls `fn` when standing begins or ends, and as a walk's eye moves; the returned function stops it. */
  onStanding(fn: () => void): () => void {
    this.standing.add(fn);
    return () => void this.standing.delete(fn);
  }

  private tellStanding(): void {
    for (const fn of [...this.standing]) fn();
  }

  private setStood(o: Orbit | null, onFloor = false): void {
    this.onFloor = onFloor;
    // A copy, so the camera's own object changing in place still reads as a move away.
    this.stood = o && { ...o, target: [o.target[0], o.target[1], o.target[2]] };
    this.tellStanding();
  }

  dispose(): void {
    this.dropWalk();
    for (const off of this.offs) off();
  }

  private get canvas(): HTMLCanvasElement | null {
    return this.d.element.querySelector('canvas');
  }

  private at(e: MouseEvent): Px {
    const r = (this.canvas ?? this.d.element).getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  }

  private onCanvas(e: Event): boolean {
    return e.target === this.canvas;
  }

  private static eat(e: Event): void {
    e.preventDefault();
    e.stopPropagation();
  }

  private pointerDown(e: PointerEvent): void {
    if (this.walk) {
      // A left click keeps the view and a right click goes back, wherever the pointer is (Blender's walk).
      CameraMoves.eat(e);
      if (e.button === 0) this.endWalk('keep');
      else if (e.button === 2) this.endWalk('cancel');
      else return;
      this.stopSwallowing();
      this.stopSwallowing = swallowClicks(false);
      return;
    }
    if (!this.onCanvas(e) || this.d.busy()) return;
    const px = this.at(e);
    // In a room the left and the middle button look round; the right one is the menus'.
    if (this.inside && !this.armed && e.button !== 2) {
      CameraMoves.eat(e);
      this.inside.drag = px;
      this.canvas?.setPointerCapture?.(e.pointerId);
      return;
    }
    if (this.armed) {
      // View › Stand Here: the select button's press is the click it waits for; any other press calls it off.
      if (e.button === selectButton(this.d.keymap())) {
        CameraMoves.eat(e);
        this.armed = { ...this.armed, press: px, button: e.button };
        return;
      }
      this.disarm();
    }
    const contexts: KeyContext[] = [this.d.mode(), 'window'];
    const a = this.doubles.press({ button: e.button, shift: e.shiftKey, ctrl: ctrlHeld(e), alt: e.altKey, at: px, timeMs: e.timeStamp }, contexts, this.d.keymap());
    if (a === null) return;
    CameraMoves.eat(e);
    this.d.run(a, px);
  }

  /** The pointer moves in a room: a drag pulls the picture along. */
  private lookOn(e: PointerEvent): void {
    const { inside } = this;
    if (!inside?.drag) return;
    CameraMoves.eat(e);
    const px = this.at(e);
    inside.walk.look(inside.drag[0] - px[0], inside.drag[1] - px[1]);
    inside.drag = px;
    this.seen(inside);
  }

  private pointerUp(e: PointerEvent): void {
    if (this.inside?.drag) {
      CameraMoves.eat(e);
      this.inside.drag = null;
      return this.d.cameraMoved();
    }
    this.doubles.up({ button: e.button, at: this.at(e) });
    const a = this.armed;
    if (!a?.press || e.button !== a.button) return;
    CameraMoves.eat(e);
    this.armed = null;
    const px = this.at(e);
    if (isClick(a.press, px)) this.standAt(px);
    else this.d.status('');
  }

  // ------------------------------------------------------------ Stand here

  /** View › Stand Here: the next click of the select button on the view stands there. */
  armStand(): void {
    if (this.walk) return;
    const prompt = withKeys(TEXT.camera.standPrompt, this.d.keymap());
    this.armed = { press: null, button: selectButton(this.d.keymap()) ?? 0, mode: this.d.mode(), prompt };
    this.d.status(prompt);
  }

  /** Calls off View › Stand Here's wait: true when it was waiting (tool.cancel goes no further then). */
  disarm(): boolean {
    const a = this.armed;
    if (!a) return false;
    this.armed = null;
    // Its prompt goes; words another part wrote since (edit mode's pick, on Tab) stay.
    if (this.d.statusNow() === a.prompt) this.d.status('');
    return true;
  }

  /** The view's mode may have changed (Tab): Stand Here's wait, made in the other mode, ends. */
  modeChanged(): void {
    if (this.armed && this.armed.mode !== this.d.mode()) this.disarm();
  }

  /** The tab shown or hidden: hidden, Stand Here's wait ends and a walk puts the camera back. */
  shown(on: boolean): void {
    if (on) return;
    this.disarm();
    this.cancelWalk();
    this.rest();
  }

  /** Stands at the floor under `px`: the camera at eye height, looking level the way the view faced, in perspective. */
  standAt(px: Px): void {
    this.armed = null;
    if (this.walk) return;
    const hit = (this.landsOn ?? this.d.surface)(px);
    const up = hit ? this.upOn?.(hit.point, hit.normal) : undefined;
    const r = floorAt(hit, up);
    if (r.floor === null) return this.d.status(r.why === 'notFloor' ? TEXT.camera.notFloor : TEXT.camera.nothingThere, 'note');
    // From a room this is another place to stand, and Esc no longer goes back.
    this.leaveRoom('stay');
    const t = this.d.viewport.basis().toward;
    const pose = standPose(r.floor, [-t[0], -t[1], -t[2]], this.d.eyeFt(), up);
    this.d.viewport.orbit = pose;
    this.d.status('');
    this.d.cameraMoved();
    this.setStood(pose, true);
  }

  // ------------------------------------------------------------ standing in a room

  /**
   * Stands on a floor point, looking along `facing`; Esc gives back the view from before. W A S D walk within `bounds`. Somebody who stands in
   * a room already goes to the new place, and Esc still gives back the view from before the first. In the middle of a drag it does nothing.
   */
  standIn(floor: api.Vec3, facing: api.Vec3, bounds: WalkBounds): void {
    if (this.d.busy()) return;
    this.disarm();
    this.cancelWalk();
    const { viewport } = this.d;
    const was = this.inside;
    const eyeFt = this.d.eyeFt();
    const walk = new WalkSession(standPose(floor, facing, eyeFt, bounds.upAt?.(floor)), { speedFtS: INSIDE_FT_S, turnDegPx: INSIDE_DEG_PX, within: { bounds, eyeFt } });
    this.rest();
    const inside: Inside = { walk, before: was?.before ?? viewport.orbit, stood: was?.stood ?? this.stood !== null, pose: walk.pose, drag: null };
    this.inside = inside;
    this.stood = null;
    viewport.hideGrid?.('stand', true);
    this.seen(inside);
    this.d.cameraMoved();
  }

  /** Whether somebody stands in a room by standIn: walking there too. */
  get standsIn(): boolean {
    return this.inside !== null;
  }

  /** Gives back the view from before standIn, as Esc does; with nobody in a room it does nothing. */
  stepOut(): void {
    this.leaveRoom('back');
  }

  /** A key press while somebody stands in a room: Esc goes back, and the walk's keys walk. True when taken: every other key, and any with Ctrl or Alt, is the page's. */
  standKey(e: KeyboardEvent): boolean {
    if (!this.inside || ctrlHeld(e) || e.altKey) return false;
    const k = { code: e.code, ctrl: false, shift: e.shiftKey, alt: false };
    if (actionFor(k, ['walk'], this.d.keymap()) === 'walk.cancel') {
      if (this.armed) return false;
      e.preventDefault();
      this.stepOut();
      return true;
    }
    const m = heldOf(k, this.d.keymap());
    if (!m) return false;
    e.preventDefault();
    this.held.add(m);
    this.goOn();
    return true;
  }
  standKeyUp(e: KeyboardEvent): void {
    if (this.inside) this.keyUp(e);
  }

  /** Walks on, a step a frame, while a key is held. */
  private goOn(): void {
    if (this.pace !== null) return;
    let last = performance.now();
    const step = (t: number): void => {
      this.pace = null;
      const { inside } = this;
      if (!inside) return;
      if (!this.held.size) return this.d.cameraMoved();
      inside.walk.tick(Math.min(0.1, Math.max(0, (t - last) / 1000)), this.held);
      last = t;
      this.seen(inside);
      this.pace = requestAnimationFrame(step);
    };
    this.pace = requestAnimationFrame(step);
  }

  /** The camera goes where the person is. */
  private seen(inside: Inside): void {
    inside.pose = inside.walk.pose;
    this.d.viewport.orbit = inside.pose;
    this.tellStanding();
  }

  /** Whoever stands in a room stands still, and no drag looks round: the window lost the keys and the pointer. */
  private rest(): void {
    if (!this.inside) return;
    this.held.clear();
    this.inside.drag = null;
  }

  /** Ends standing in a room: 'back' to the view from before, or with the camera where it is, for whoever has moved it. */
  private leaveRoom(how: 'back' | 'stay'): void {
    const { inside } = this;
    if (!inside) return;
    this.rest();
    this.inside = null;
    if (this.pace !== null) cancelAnimationFrame(this.pace);
    this.pace = null;
    this.d.viewport.hideGrid?.('stand', false);
    if (how === 'back') {
      this.d.viewport.orbit = inside.before;
      this.d.cameraMoved();
    }
    this.setStood(how === 'back' && inside.stood ? inside.before : null);
  }

  // ------------------------------------------------------------ walk

  /** Whether a walk runs: its keys are the page's then (keyContexts' `walking`). */
  get walking(): boolean {
    return this.walk !== null;
  }

  /** View › Walk Navigation (Shift+`): the walk starts from the view as it is. Somebody who stands in a room walks already. */
  startWalk(): void {
    if (this.walk || this.inside || this.d.busy()) return;
    this.armed = null;
    this.walkFromStood = this.stood !== null;
    this.stood = null;
    this.walk = new WalkSession(this.d.viewport.orbit, {});
    this.held.clear();
    this.d.element.dataset.walking = '1'; // read by the smoke test
    this.d.status(withKeys(TEXT.camera.walking, this.d.keymap()));
    // Mouse look under pointer lock where the window grants it; without it the mouse still looks, to the screen's edge.
    try {
      const p = this.canvas?.requestPointerLock() as unknown;
      if (p instanceof Promise) p.catch(() => undefined);
    } catch {
      // no lock: the walk goes on without it
    }
    this.last = performance.now();
    const step = (t: number): void => {
      if (!this.walk) return;
      this.walk.tick(Math.min(0.1, Math.max(0, (t - this.last) / 1000)), this.held);
      this.last = t;
      this.d.viewport.orbit = this.walk.pose;
      this.tellStanding();
      this.frame = requestAnimationFrame(step);
    };
    this.frame = requestAnimationFrame(step);
    this.tellStanding();
  }

  /** A key pressed while walking, as the walk layer reads it (`action`): Enter keeps, Esc goes back, the rest are held. */
  keyDown(e: KeyboardEvent, action: ActionId | null): void {
    e.preventDefault();
    if (action === 'walk.keep') return this.endWalk('keep');
    if (action === 'walk.cancel') return this.endWalk('cancel');
    const m = heldOf({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, this.d.keymap());
    if (m) this.held.add(m);
  }

  /** A key let go while walking. */
  keyUp(e: KeyboardEvent): void {
    const m = heldOf({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, this.d.keymap());
    if (m) this.held.delete(m);
  }

  /** Ends a walk with the camera back where it began (the tab hidden, the window left, Esc, a right click). */
  cancelWalk(): void {
    this.endWalk('cancel');
  }

  /** Ends a walk and leaves the camera as it is (another design in the tab, which frames itself). */
  dropWalk(): void {
    this.leaveRoom('stay');
    this.endWalk(null);
  }

  private endWalk(how: 'keep' | 'cancel' | null): void {
    const w = this.walk;
    if (!w) return;
    this.walk = null;
    this.held.clear();
    cancelAnimationFrame(this.frame);
    // The lock is let go here, so its change event, which may come after the next walk has started, ends nothing.
    this.locked = false;
    if (document.pointerLockElement === this.canvas) document.exitPointerLock();
    delete this.d.element.dataset.walking;
    this.d.status('');
    if (how === null) return this.setStood(null);
    const pose = how === 'keep' ? w.keep() : w.cancel();
    this.d.viewport.orbit = pose;
    this.d.cameraMoved();
    // Kept, the view stands where the walk ended; put back, it stands again only if it stood before the walk.
    this.setStood(how === 'keep' || this.walkFromStood ? pose : null);
  }
}

/** Whether two cameras are the same, value for value. */
function sameOrbit(a: Orbit, b: Orbit): boolean {
  return a.distance === b.distance && a.yaw === b.yaw && a.pitch === b.pitch && a.ortho === b.ortho && sameUp(a.up, b.up) && a.target.every((v, i) => v === b.target[i]);
}
const sameUp = (a: api.Vec3 | undefined, b: api.Vec3 | undefined): boolean => a === b || (a !== undefined && b !== undefined && a.every((v, i) => v === b[i]));

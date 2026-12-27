// SPDX-License-Identifier: MIT
// The window's one 3D view, shared by every workspace: the canvas, the camera, picking, hover names, G/R/S (on parts,
// or in edit mode on the picked points, edges or faces) and the drag handles with their toolbar. App.ts makes it once
// after the session starts; a workspace places `element` in its layout and leaves it alive when it unmounts, so the
// canvas keeps its WebGL context as it moves in the page. What it draws and lets be picked: part-flags.ts.
import * as api from '@drydock-soh/core/api';
import { ctrlHeld, withKeys, type ActionId } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import { bareMessage, commitEditsOrReport, commitOrReport, postConfirmed, SNAP_CODES, transformKeyRoute, type ViewContext } from '../workspaces';
import { orbitBy, panBy, viewOf } from './camera-math';
import { wheelOrbit } from './zoom';
import { ClaudeMarks } from './claude-marks';
import { handleAt, HandleGizmo, type HandleHit, type HandleTool } from './handles';
import { drawHandles, layoutIn, objectHandleSpot, type HandleSpot } from './handle-spot';
import { isClick, lostCaptureDrops } from './navigation';
import { buttonBit, otherButtonHeld, pressRoles, selectButton, WaitingPress } from '../mouse-map';
import { StepGate } from './held-steps';
import { ClickSwallower, grabWindow, passesGrab } from './window-grab';
import type { SnapMark, SnapMoving, SnapTargets } from './snap-targets';
import type { LoftInput } from './loft-input';
import { hitsAt, labelOf, labelWithProp } from './picking';
import { HoverTip, type Pointed } from './hover-tip';
import { Things } from './things';
import { pieceNow } from './turret-piece';
import { escapeClearsMarkers } from './markers';
import { partsInView } from './box-through';
import { actingTool, dragFields, handlePlace, storedToolAfter, ToolPointer, toolWords, ViewPress, type ClipWait, type DragStart } from './press';
import { noAnswer } from '../core-log';
import { ShipScene, type Box } from './ship-scene';
import { dropMoved, movableIds, pieceBegin, showMoved, TransformSession, type TransformMode, type TransformStart } from './transform';
import { elementsPivot, partsPivot, pivotKindFor, type PivotPlan } from './pivot';
import type { PivotKind } from './transform-choices';
import { firstFrame, GLOBAL_FRAME, viewFrames, type OrientationFrames } from './orientation';
import { snapToAxis, viewTextures, Viewport } from './viewport';
import { EditMode } from '../model/edit-mode';
import { tweakSide } from '../model/element-transform';
import { ElementDrag } from './element-drag';
import { SessionExtras } from './session-extras';
import { axesOf, subjectSource, type SessionSubject, type SubjectSource } from './session-subject';
import { FloatingMenu } from './floating-menu';
import { ModelMenus, rightClickOpens } from './context-menu';
import { showLinkedMenu } from './linked-menu';
import { putCopies } from './put-copies';
import { grayedBy, toolMenuAction, toolMenuChoices, type ModelTools } from './tool-menu';
import { interiorNow, interiorShows } from '../interior/actions';
import { AxisGizmo, BowMarker, bowArrowAngle, bowMarkerAt, HorizonMarks, horizonMarks, horizonTextPx, type GizmoView } from './axis-gizmo';
import { SymmetryPlanes } from './symmetry-plane';
import { planeColour, planeQuad } from '../model/symmetry-switch';
import { planeOf, planeSubject, planeTurnedTo } from '../model/reference-selection';
import { facingAt, MeasureTool, missedText } from '../model/measure-tool';
import { floorAlong, landingAt, surfaceAt, type LandingView } from './landing';
import { isField, LandingKeys } from './landing-keys';
import { ReferencePlanes } from './reference-planes';
import { SketchLines } from './sketch-lines';
import { AnnotateTool, type AnnotateTarget } from '../model/annotate';
import { MeasureOverlay } from './measure-overlay';
import { measureWords, placeMeasure } from './measure-words';
import { ClickPicks, type UvPair } from './click-picks';
import { ToolPreview } from './tool-preview';
import { PlaneGizmo, snapTargetAt } from './plane-gizmo';
import { ShownParts } from './part-flags';
import { makeToolbar, SHELF_ACTIONS, showTool } from './view-toolbar';
import { extrudeDrawn } from './strip-preview';
import { confirmExtrude, endExtrude, extrudeRun, pulledBy, showExtrude, type Extruded, type ExtrudeRun } from '../model/edge-extrude';
import { noteTransform, type LastTransform } from '../actions/repeat';
import { foldedNow } from './fold-preview';
import { PullArrow } from './pull-arrow';

/** The numpad action of each view the axis gizmo snaps to, so a click does what the key does. */
const VIEW_ACTIONS: Readonly<Record<GizmoView, ActionId>> = {
  front: 'view.front',
  back: 'view.back',
  right: 'view.right',
  left: 'view.left',
  top: 'view.top',
  bottom: 'view.bottom',
};

/** Who can hide the view's handles (ViewPane.setHandlesOff). */
export type HandlesOwner = 'surface' | 'interior' | 'tool';

/** The window's one 3D view: the canvas, the camera, picking, hover names and G/R/S, shared by every workspace. */
export class ViewPane {
  readonly element: HTMLElement;
  private readonly canvas: HTMLCanvasElement;
  private readonly tip: HoverTip;
  readonly scene: ShipScene;
  readonly viewport: Viewport;
  host: DocumentHost;
  private readonly offs: (() => void)[] = [];
  private unsubHost: () => void;
  // The view follows the window's size and the design's box until the user moves the camera themselves.
  private touched = false;
  // The camera sits on a named view (numpad), so its vectors are meant to be world axes.
  private named = false;
  private lastPx: [number, number] | null = null;
  /** A press for the measure tool, Set scale… or the loft. */
  private down: { px: [number, number]; button: number } | null = null;
  /** The left press, in object and edit mode: a click, a tweak of the selection, or a box (B and Shift+B arm it). */
  private readonly press: ViewPress;
  /** A press the view waits on (pressRoles): its click if let go in place, else its orbit or pan, or an ordinary press. */
  private drag: WaitingPress<PointerEvent> | null = null;
  private transform: TransformSession | null = null;
  /** The session whose tiles the scene was told. */
  private tiled: TransformSession | null = null;
  /** The last confirmed move, turn or resize of whole parts, which Edit › Repeat Last runs again (actions/repeat.ts). */
  lastTransform: LastTransform | null = null;
  /** A confirmed move's parts, drawn where the preview put them until its step (`sent` then true) or refusal answers. */
  private held: { ids: readonly number[]; sent: boolean; element?: number; copy?: true } | null = null;
  /** Shift+D or Alt+D (`linked`) is running: the session moves copies of the parts, drawn beside them (ShipScene.setCopyPreview). */
  private dup: { linked: boolean } | null = null;
  /**
   * The running session is G, R or S on edit mode's pick, or a slide of it: what it does to the points (no core call per
   * move) and the edit that does the same. Null for a session on whole parts.
   */
  private elements: ElementDrag | null = null;
  /** The running session is E on picked edges or faces (edge-extrude.ts): a move of what grows out of them, drawn by `drawn`. */
  private extruding: ExtrudeRun | null = null;
  /** The design's steps on their way to this view. */
  readonly steps = new StepGate(() => this.dropPress());
  private readonly marks: ClaudeMarks;
  private ungrab: () => void = () => undefined;
  private readonly swallower = new ClickSwallower();
  private readonly landingKeys = new LandingKeys(() => this.transform !== null);
  /** Snapping, sliding and proportional editing of the running session, and what they draw, with the lines of its lock. */
  private readonly extras: SessionExtras;
  /**
   * The toolbar's choice: which handles the selection shows, the measure tool, whose clicks pick points, or the
   * Annotate tool and the Eraser, whose drags draw and erase sketch strokes.
   */
  private tool: ViewTool = 'move';
  private readonly handlesHeld = new Set<HandlesOwner>(); // who hides them now: Move, Rotate and Scale act as Select, the chosen tool kept
  /** The Annotate tool's and the Eraser's drag; nothing it holds is stored until the release sends one edit. */
  readonly annotate = new AnnotateTool();
  /** The sketches drawn in the view (the companion's), and the stroke being drawn. */
  readonly sketchLines = new SketchLines();
  /** The reference pictures drawn in the view (the companion's planes). */
  readonly refPlanes: ReferencePlanes;
  /** The measure tool's points; nothing it holds is stored. */
  readonly measure = new MeasureTool();
  private readonly measureOverlay = new MeasureOverlay();
  /** A hull tool's preview (DocumentHost.preview's answer); the parts it redraws or removes are hidden while it shows. */
  readonly toolPreview = new ToolPreview((ids) => { this.scene.hideParts(ids); this.viewport.invalidate(); }, () => this.scene.clipPlanes(), (id) => this.scene.object(id));
  private readonly drawn = extrudeDrawn((edits) => this.host.preview(edits), this.toolPreview);
  /** What a click takes: a part with what belongs to it, or a group of the user's (things.ts). */
  readonly things = new Things(() => this.host);
  /** Hide, show and lock on the game's flags, and local view: what the view draws and lets be picked (part-flags.ts). */
  readonly shown = new ShownParts({ host: () => this.host, pane: this, status: (t, k) => this.ctx.status(t, k) });
  /** The hull tools' plane gizmo: the tool panel shows it for a plane row and is told each plane a drag of it reaches. */
  readonly planeGizmo: PlaneGizmo;
  /** What an open hull tool waits for from a press in the view: a line drawn across it, or a click (ViewPress). */
  readonly toolPointer = new ToolPointer();
  /** Asked once a frame while the pointer moves with no button held, and with null as it leaves the view: its words stand at the pointer in place of the part's name (hover-tip.ts). */
  retip(): void { this.tip.again(); }
  set pointed(fn: Pointed | null) {
    this.tip.pointed = fn;
  }
  /** A measure drag under way: the press's point (null when it landed nowhere), drawn to the pointer until the release. */
  private measureDrag: { from: api.Vec3 | null } | null = null;
  /** The running session moves this and no parts: the selected reference picture, or rooms (session-subject.ts). */
  private subject: SessionSubject | null = null;
  /** The clicks a command asks for in place of picking: Set scale…'s, or one place (click-picks.ts). */
  private readonly picks: ClickPicks;
  /** The loft panel's clicks, drags and keys while it is open (LoftInput); null while it is closed. */
  private stationPick: LoftInput | null = null;
  /** A press that took one of the loft's rings or dots: where it was, and whether it has gone past a click since. */
  private loftGrab: { press: [number, number]; moved: boolean } | null = null;
  /**
   * The tool buttons (#tools). They sit at the view's top left until the shared frame (model-workspace's viewFrame)
   * moves them into its tool shelf, where they stay. Their behaviour is the same wherever they are.
   */
  readonly toolbar: HTMLElement;
  private readonly gizmo = new HandleGizmo();
  /**
   * The running session came from a drag: a handle's (its axis) or a tweak's (axis null), its pivot, where the press
   * was and whether the pointer has gone past a click's few pixels since. Null while no session runs or a keyed one does.
   */
  private handleDrag: { axis: HandleHit | null; pivot: api.Vec3; press: readonly [number, number]; moved: boolean } | null = null;
  /** Edit mode on the active Hull or Mesh part (Tab); its picks and keys come first while it is on. */
  readonly edit: EditMode;
  readonly pull: PullArrow; // the arrow out of picked faces, an open tool's handle, and the number at the pointer
  /** The Object and Mesh menus: the right click, the app menu's actions and the state main is told (context-menu.ts). */
  private readonly modelMenus: ModelMenus;
  /** Select Linked's menu (Shift+L in object mode), and the tool menu (Shift+Space). */
  private readonly menu = new FloatingMenu();
  /**
   * The loft and the hull tools as tools the view's menus and shelf can open: set by the shared frame from its first
   * placing on (`can` says whether the loft can open now, in object mode).
   */
  private loftTool: ModelTools | null = null;
  private readonly loftToolListeners = new Set<() => void>();
  /** The ship's directions: the corner axis gizmo, the bow marker on the green line, and the words on the horizon. */
  private readonly axes: AxisGizmo;
  private readonly bow = new BowMarker();
  private readonly horizon = new HorizonMarks();
  /** The box the bow marker is placed past, and the design it was taken from. */
  private bowBox: { design: api.Design | null; box: Box | null } = { design: null, box: null };
  /** The live symmetry planes of the selected or edited parts. */
  private readonly planes = new SymmetryPlanes();
  /** Called before each draw, with the camera placed (a tool's own overlay that follows the camera). */
  private readonly drawHooks = new Set<() => void>();

  constructor(private readonly ctx: ViewContext) {
    this.element = document.createElement('div');
    this.element.id = 'view';
    this.canvas = document.createElement('canvas');
    this.tip = new HoverTip({ pointer: () => this.lastPx, size: () => this.viewport.cssSize, tool: (px) => this.pull.nameAt(px) ?? this.toolPointer.nameAt(px), part: (px) => this.nameUnder(px) });
    this.toolbar = makeToolbar({ keymap: () => ctx.keymap(), keyTip: (el, text) => ctx.keyTip(el, text), run: (a) => void ctx.actions.run(a, this.mode), tool: () => this.activeTool, handlesOff: () => this.handlesOff });
    this.axes = new AxisGizmo((v) => void ctx.actions.run(VIEW_ACTIONS[v], this.mode), {
      orbit: (dx, dy) => {
        if (this.transform) return;
        this.viewport.orbit = orbitBy(this.viewport.orbit, dx, dy);
        this.named = false;
        this.moved();
      },
      orbitEnd: () => this.tellView(),
      wheel: (e) => this.wheel(e),
    });
    this.element.append(this.canvas, this.horizon.element, this.bow.element, this.measureOverlay.element, this.axes.element, this.toolbar, this.tip.element);

    let viewport: Viewport | null = null;
    const loaded = (): void => (scene.texturesArrived(), viewport?.invalidate()); // a texture landed: maps and alpha to match
    const scene: ShipScene = (this.scene = new ShipScene(viewTextures({ loaded, doc: { libraryTexture: (t, m) => this.host.libraryTexture(t, m), ownTexture: (p, i) => this.host.ownTexture(p, i) }, warn: (t) => ctx.status(t, 'warning'), note: (t) => ctx.status(t) })));
    this.viewport = viewport = new Viewport(this.canvas, this.scene, ctx.gridSnap().gridFt);
    this.canvas.dataset.render = this.viewport.webgl ? 'webgl' : 'none'; // read by the smoke test
    this.refPlanes = new ReferencePlanes({
      read: async (file) => {
        const r = await window.drydock.readReference(file);
        return r.ok ? r.bytes : { reason: r.reason };
      },
      missing: (file) => ctx.status(TEXT.reference.missing(file), 'warning'),
      changed: () => {
        this.element.dataset.referencesMissing = this.refPlanes.missingFiles.join(','); // read by the smoke test
        this.viewport.invalidate();
      },
    });
    this.planeGizmo = new PlaneGizmo(this.viewport, { at: (e) => this.at(e), units: () => ctx.units(), snapFt: () => ctx.gridSnap().snapFt, invalidate: () => this.viewport.invalidate(), snapAt: (px) => snapTargetAt(this.viewport.ray(px), { scene: this.scene, also: [this.toolPreview.group], planes: this.refPlanes }), keymap: () => ctx.keymap(), number: () => this.pull.number });
    this.scene.overlays.add(this.gizmo.group, this.planes.group, this.refPlanes.group, this.sketchLines.group, this.measureOverlay.group, this.toolPreview.group, this.toolPreview.planes.group, this.planeGizmo.group, this.drawn.strip.object);
    this.press = new ViewPress({
      element: this.element, scene: this.scene, planes: this.refPlanes, selection: ctx.selection, references: ctx.references,
      companion: () => this.host.companion,
      ray: (px) => this.viewport.ray(px), skip: () => this.shown.unpickable(), withAlong: (ids) => this.shown.withAlong(ids), things: this.things,
      partsIn: (rect) => partsInView(this.viewport.gl, this.scene, this.viewport.placedCamera(), this.viewport.cssSize, rect, this.shown.unpickable()),
      transforming: () => this.transform !== null,
      gizmo: (px) => this.planeGizmo.press(px) || this.pull.press(px),
      gizmoTakes: (px) => this.planeGizmo.takes(px) || this.pull.takes(px),
      pointer: this.toolPointer,
      elements: () => (this.edit.on ? this.edit : null),
      tweak: (mode, press, px, mods, far) => {
        this.start(mode, { kind: 'tweak', press, far });
        this.transform?.pointer(px, mods);
        this.showTransform();
      },
    });
    this.viewport.beforeRender = () => {
      this.placeHandles();
      this.placeDirections();
      placeMeasure(this.measureOverlay, this.viewport, this.canvas, this.axes.element);
      this.planeGizmo.place(), this.pull.place();
      this.extras.face(this.viewport.camera.quaternion);
      for (const fn of this.drawHooks) fn();
    };
    if (!this.viewport.webgl) ctx.status(TEXT.status.noWebGL);

    this.marks = new ClaudeMarks({
      show: (ids) => {
        this.viewport.setClaudeMarks(ids);
        this.element.dataset.claudeMarks = ids.join(','); // read by the smoke test
      },
      status: (text) => ctx.status(text),
      drawn: (id) => this.scene.object(id) !== null,
    });
    this.host = ctx.session.host;
    this.things.keepOut(() => this.shown.setAside());
    ctx.selection.bringing(this.things);
    this.edit = new EditMode({
      pane: this,
      host: () => this.host,
      parts: ctx.selection,
      status: (t, kind) => ctx.status(t, kind),
      tell: () => this.tellView(),
      units: () => ctx.units(), keymap: () => ctx.keymap(),
    });
    this.extras = new SessionExtras({ ctx, element: this.element, edit: this.edit, landing: this.landing, companion: () => this.host.companion, session: () => this.transform, elements: () => this.elements, redraw: () => this.showTransform() });
    this.pull = new PullArrow(this, { at: (e) => this.at(e), open: (op) => this.loftTool?.hull(op), keymap: () => ctx.keymap() });
    this.scene.overlays.add(this.extras.group, this.pull.group);
    this.picks = new ClickPicks({ element: this.element, viewport: this.viewport, overlay: this.measureOverlay, status: ctx.status, keymap: () => ctx.keymap(), companion: () => this.host.companion });
    this.modelMenus = new ModelMenus({ element: this.element, edit: this.edit, host: () => this.host, selection: ctx.selection, status: ctx.status, menuPx: () => this.lastPx ?? [this.viewport.cssSize[0] / 2, this.viewport.cssSize[1] / 2], send: (st) => window.drydock.setModelState(st), keymap: () => ctx.keymap(), hull: (op) => this.loftTool?.hull(op), duplicate: (linked) => this.duplicate(linked), acted: () => this.marks.userActed(), unpickable: () => this.shown.setAside(), watchLeft: (ids) => this.shown.watchLeft(ids), ...(ctx.libraries ? { libraries: ctx.libraries } : {}) });
    this.offs.push(this.modelMenus.register(ctx.actions), ctx.actions.onChange(() => this.grayShelf()));
    this.toolbarShows();
    this.offs.push(this.edit.onChange(() => this.highlight()));
    this.offs.push(ctx.choices.onChange(() => this.showTransform())); // what it snaps to and its reach count at once
    this.unsubHost = this.bindHost();
    this.offs.push(ctx.session.onState(() => this.sessionChanged()));
    this.offs.push(
      ctx.selection.onChange(() => {
        this.highlight();
        this.marks.userActed();
        this.tellView();
      }),
      ctx.references.onChange(() => {
        this.showReferences();
        this.marks.userActed();
      }),
    );
    this.showReferences();

    // Lay out now, so the first Home frames at the real size; later sizes come from the observer.
    this.layout();
    this.frameAll();
    this.tellView();
    const ro = new ResizeObserver(() => this.layout());
    ro.observe(this.element);
    this.offs.push(() => ro.disconnect());

    this.toolPointer.onBegin(() => this.toolBegun());
    this.listen(this.canvas, 'pointerdown', (e) => this.pointerDown(e as PointerEvent));
    this.listen(this.canvas, 'pointermove', (e) => this.pointerMove(e as PointerEvent));
    this.listen(this.canvas, 'pointerup', (e) => this.pointerUp(e as PointerEvent));
    this.listen(this.canvas, 'pointerleave', () => {
      this.tip.left();
      this.toolPointer.left();
      if (!this.transform && [this.gizmo.setHover(null), this.edit.hoverAt(null)].some(Boolean)) this.viewport.invalidate();
    });
    this.listen(this.canvas, 'wheel', (e) => this.wheel(e as WheelEvent), { passive: false });
    this.listen(this.canvas, 'contextmenu', (e) => e.preventDefault());
    // A pointer the window stops following (Alt+Tab away mid-drag, or the system takes it) ends any drag: a transform is
    // cancelled, an orbit or a loop press is dropped, and edit mode's box goes without picking.
    this.listen(window, 'blur', () => this.dropPointer());
    this.listen(this.canvas, 'pointercancel', () => this.dropPointer());
    // Capture is lost after every release too; only a press still held is dropped (the system took the pointer).
    this.listen(this.canvas, 'lostpointercapture', (e) => {
      if (this.transform === null && lostCaptureDrops((e as PointerEvent).buttons)) this.dropPress();
    });
    this.showMarkers([]);
  }

  dispose(): void {
    this.landingKeys.forget(), this.cancel();
    this.menu.close();
    this.modelMenus.dispose();
    this.edit.dispose();
    this.swallower.stop();
    this.tip.hide();
    for (const off of this.offs) off();
    this.unsubHost();
    this.viewport.beforeRender = null;
    this.gizmo.dispose();
    this.extras.dispose();
    this.planeGizmo.dispose(), this.pull.dispose();
    this.drawn.strip.dispose();
    for (const x of [this.planes, this.refPlanes, this.sketchLines, this.measureOverlay, this.toolPreview]) x.dispose();
    this.scene.dispose();
    this.viewport.dispose();
    this.element.remove();
  }

  busy(): boolean {
    return this.transform !== null;
  }

  /** Object mode or edit mode, for the key route (KEYMAP's object and edit contexts). */
  get mode(): 'object' | 'edit' {
    return this.edit.on ? 'edit' : 'object';
  }

  /** Where the pointer was last over the canvas, CSS pixels from its top left; null before it has been. */
  get pointer(): [number, number] | null {
    return this.lastPx;
  }

  /** The selection outline: the selected parts in object mode; none in edit mode, where the points and edges show. */
  highlight(): void {
    if (this.edit.on) this.viewport.setHighlight([], null);
    else this.viewport.setHighlight(this.ctx.selection.whole, this.ctx.selection.active);
    this.showPlanes();
  }

  /**
   * The live symmetry plane of each selected part (the edited one in edit mode) whose switch is on, read from the
   * companion, so a change by hand, by Claude or by an undo shows at once.
   */
  private showPlanes(): void {
    const live = this.host.companion.symmetry;
    const ids = this.edit.on && this.edit.part !== null ? [this.edit.part] : this.ctx.selection.ids;
    const drawn = [];
    for (const id of ids) {
      const sym = Object.hasOwn(live, String(id)) ? live[String(id)] : undefined;
      const box = sym ? this.scene.boxOf([id]) : null;
      if (sym && box) drawn.push({ quad: planeQuad(box, sym), colour: planeColour(sym.axis) });
    }
    this.planes.show(drawn);
    this.element.dataset.planes = String(this.planes.count); // read by the smoke test
    this.viewport.invalidate();
  }

  /** Turns the axis gizmo with the camera and puts the bow marker where forward of the ship falls on screen. */
  private placeDirections(): void {
    const v = this.viewport;
    const b = v.basis();
    const [w, h] = v.cssSize;
    this.axes.update(b, h);
    const cam = v.camera;
    this.horizon.place(horizonMarks(b, { w, h, tanHalfFov: 'fov' in cam ? Math.tan((cam.fov * Math.PI) / 360) : null }), horizonTextPx(h));
    const d = this.host.design;
    if (this.bowBox.design !== d) this.bowBox = { design: d, box: this.scene.frameBox() };
    const at = bowMarkerAt(this.bowBox.box);
    if (!v.inFront(at)) return this.bow.place(null, null);
    const step = v.feetPerPixelAt(at) * 20;
    const px = v.project(at);
    this.bow.place(px, bowArrowAngle(px, v.project([at[0], at[1] + step, at[2]])));
  }

  // ------------------------------------------------------------ problem markers and jumps

  /**
   * Marks `points` with red crosses, the same size on screen at any zoom, over the ship; an empty list clears them.
   * They stay until set again, a new design opens, or Esc in any workspace.
   */
  showMarkers(points: readonly api.Vec3[]): void {
    this.scene.setMarkers(points);
    this.element.dataset.markers = String(points.length); // read by the smoke test
    this.viewport.invalidate();
  }

  get markerCount(): number {
    return this.scene.markerPoints().length;
  }

  /** Points the camera at `box`; the view then stays there when the window changes size, as after any camera move. */
  frameOn(box: Box): void {
    this.viewport.frameOn(box);
    this.moved();
    this.tellView();
  }

  /** Calls `fn` before each draw, with the camera placed; the returned function stops it. */
  onDraw(fn: () => void): () => void {
    this.drawHooks.add(fn);
    return () => void this.drawHooks.delete(fn);
  }

  private readonly unitListeners = new Set<() => void>();

  /** Called when the unit shown changes (the page tells the pane, which tells whatever shows lengths). */
  onUnits(fn: () => void): () => void {
    this.unitListeners.add(fn);
    return () => void this.unitListeners.delete(fn);
  }

  unitsChanged(): void {
    for (const fn of [...this.unitListeners]) fn();
  }

  // ------------------------------------------------------------ the document

  private bindHost(): () => void {
    // A tool preview answers for one design as it was: an open or any step clears it and shows every part again.
    this.toolPreview.show(null);
    this.shown.load(this.host.design);
    this.steps.bind(({ e, by, said, record, inPlace, users }): void => {
      const d = this.host.design;
      this.toolPreview.show(null);
      // The first step of the user's own after the confirmed edit went out is that edit: the held parts are drawn
      // from the design from here on. A step of Claude's meanwhile redraws its parts and leaves the held ones previewed.
      if (users && this.held?.sent) this.release();
      this.scene.applyChange(d, record);
      this.shown.changed(d, e); // hidden parts and those outside local view leave the drawing and the selection
      this.modelMenus.changed(); // Unlink follows the companion's links
      // A picture taken away (by an undo, or by Claude) is no longer selected.
      if (planeOf(this.host.companion, this.ctx.references.id) === null) this.ctx.references.set(null);
      this.highlight();
      this.showReferences();
      this.viewport.invalidate();
      // After the selection is settled: dropping a part Claude removed is not the user acting.
      this.marks.change(e, by, said);
      // The drawing is up to date: edit mode carries its pick to the part's new shape, keeping what Claude said in the
      // status line, or, with the part gone, goes back to object mode and says that instead.
      this.edit.onPartChanged(d, by === 'claude' && said !== undefined && said !== '', by, inPlace);
    });
    return this.host.onChange((e, by, said, record) => this.steps.take({ e, by, said, record, inPlace: this.host.inPlace }));
  }

  /** The guide panel's open step, which goes with the view to Claude's get_guide (app.ts sets it). */
  guideStep: () => string | null = () => null;

  /** Tells the document worker the selection and the camera, for Claude's get_selection and render_view. */
  tellView(): void {
    this.host.tell({ type: 'view', view: { ...viewOf(this.ctx.selection, this.viewport.orbit, this.edit.elementsView(), this.shown.localIds, this.scene.display, this.scene.clipPlanes()), iconParts: this.scene.iconParts, ship: this.scene.condition, ...(this.guideStep() === null ? {} : { guideStep: this.guideStep()! }) } });
    this.modelMenus.changed();
  }

  /** A new, opened or reloaded design: draw it afresh, drop the selection and frame it. */
  private sessionChanged(): void {
    if (this.ctx.session.host === this.host) return;
    this.landingKeys.forget(), this.cancel();
    this.release();
    this.menu.close();
    this.edit.reset();
    this.endScalePick();
    this.clearMeasure();
    this.dropStroke();
    this.unsubHost();
    this.host = this.ctx.session.host;
    // Each picture is read again for the new design, and a missing one is said again.
    this.refPlanes.forget();
    this.unsubHost = this.bindHost();
    this.press.forget();
    this.things.forget();
    this.marks.userActed();
    this.ctx.selection.click(null);
    this.ctx.references.set(null);
    this.showReferences();
    this.showMarkers([]);
    this.frameAll();
    this.tellView();
  }

  // ------------------------------------------------------------ the camera

  private layout(): void {
    const w = this.element.clientWidth;
    const h = this.element.clientHeight;
    const [ow, oh] = this.viewport.cssSize;
    if (w === ow && h === oh) return;
    this.viewport.resize(w, h);
    // frame() leaves the orbit alone on a zero size, so until the user moves the camera, every real size frames.
    if (!this.touched) {
      this.viewport.frameAll();
      this.tellView();
    }
    // A new size clears the canvas: draw it again now, before the page is shown, so no frame goes out blank.
    this.viewport.render();
  }

  frameAll(): void {
    this.touched = false;
    this.viewport.frameAll();
  }

  private moved(): void {
    this.touched = true;
  }

  /** The user acted: Claude's marks go (ClaudeMarks.userActed). */
  userActed(): void {
    this.marks.userActed();
  }

  /** The window's selection of parts. */
  get selection(): ViewContext['selection'] {
    return this.ctx.selection;
  }

  /** Whether the camera sits on a named view (numpad), so its vectors are meant to be world axes. */
  get onNamedView(): boolean {
    return this.named;
  }

  /** The user moved the camera: it stops following the design's box, and the worker is told; `named` sets onNamedView. */
  cameraMoved(named = this.named): void {
    this.named = named;
    this.moved();
    this.tellView();
  }

  /** Tab: edit mode on or off, any menu and press under way dropped. */
  toggleMode(): void {
    this.menu.close();
    this.press.cancel();
    this.edit.toggle();
  }

  /** B or Shift+B: the next drag draws a box that adds or takes away; with `clip` (Alt+B), the clipping box's region. */
  armBox(how: 'add' | 'remove', clip?: ClipWait): void {
    this.press.arm(how, clip);
  }

  /** Whether the loft is open (its clicks, drags and keys come to the view). */
  get loftOpen(): boolean {
    return this.stationPick !== null;
  }
  /** Whether the tool menu (Shift+Space) is the menu open: its keys come first (keyContexts). */
  get toolMenuOpen(): boolean {
    return this.menu.open && this.toolMenuShown;
  }
  private toolMenuShown = false;

  /** X or Delete over a ring: takes that cross-section out of the loft (not mid-drag). */
  removeLoftRing(): void {
    if (this.lastPx && !this.loftGrab) this.stationPick?.remove(this.lastPx);
  }

  // ------------------------------------------------------------ the pointer

  private at(e: MouseEvent): [number, number] {
    const r = this.canvas.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  }

  private pointerDown(e: PointerEvent): void {
    this.tip.hide();
    this.marks.userActed();
    const px = this.at(e);
    this.lastPx = px;
    if (this.transform) return; // the window's listeners own the pointer while a session runs
    // After B or Shift+B a middle drag draws the box (it takes away), not an orbit.
    if (e.button === 1 && this.press.middle(px, e.shiftKey, ctrlHeld(e))) {
      e.preventDefault();
      this.canvas.setPointerCapture(e.pointerId);
      return;
    }
    // Another button than the select button calls off a stroke or an erase, as it does a box, a line or a tool drag.
    const sel = selectButton(this.ctx.keymap());
    if (e.button !== sel && this.annotate.busy) {
      this.dropStroke();
      return void e.preventDefault();
    }
    if (e.button !== sel && this.press.cancel()) return void e.preventDefault(); // another press calls off a box, line or tool drag
    // Which button orbits, pans, opens the menu, picks a loop or selects: the keymap's (mouse-map.ts).
    const roles = pressRoles({ button: e.button, shift: e.shiftKey, ctrl: ctrlHeld(e), alt: e.altKey }, [this.mode, 'window'], this.ctx.keymap(), this.ctx.emulate());
    if (roles.drag || (roles.click && roles.click !== 'select')) {
      e.preventDefault();
      this.drag = new WaitingPress(roles, e, px);
      this.canvas.setPointerCapture(e.pointerId);
    } else if (roles.click === 'select') this.selectPress(e, px);
  }

  /** A press of the select button at `px` (`e`, the press): a tool's stroke or points, or a handle, tweak, box or click. */
  private selectPress(e: PointerEvent, px: [number, number]): void {
    if (e.button !== selectButton(this.ctx.keymap())) return;
    // The Annotate tool draws (Ctrl erases) and the Eraser erases, in object and edit mode alike.
    if ((this.tool === 'annotate' || this.tool === 'eraser') && !this.picks.active && !this.stationPick) {
      e.preventDefault();
      const target = this.tool === 'eraser' || ctrlHeld(e) ? null : this.annotateTarget(px);
      if (target === undefined) return this.ctx.status(TEXT.sketch.nowhere, 'problem');
      this.annotate.begin(px, target);
      // Claude's calls wait while the stroke or erase runs, as they do through a transform drag.
      this.host.tell({ type: 'busy', on: true });
      this.canvas.setPointerCapture(e.pointerId);
      return;
    }
    // The measure tool, Set scale… and the loft's stations take clicks, in object and edit mode alike.
    if (this.tool === 'measure' || this.picks.active || this.stationPick) {
      this.down = { px, button: e.button };
      // The measure tool's press may become a drag, which keeps following the pointer off the canvas.
      if (this.tool === 'measure' && !this.picks.active && !this.stationPick) this.canvas.setPointerCapture(e.pointerId);
      // A press on one of the loft's rings or dots may become a drag of it; in place, it does nothing.
      if (this.stationPick && !this.picks.active && this.stationPick.grab(px)) {
        this.loftGrab = { press: px, moved: false };
        this.canvas.setPointerCapture(e.pointerId);
      }
      return;
    }
    if (this.tool === 'annotate' || this.tool === 'eraser') return; // their presses during Set scale… or the loft go above
    // A press on a handle drags it at once; any other press waits to be a click, a tweak or a box (pressAction).
    const handle = this.press.left({ px, button: e.button, tool: actingTool(this.tool, this.handlesOff), handle: this.handleUnder(px), shift: e.shiftKey, ctrl: ctrlHeld(e), still: this.handlesOff });
    if (handle !== null && this.tool !== 'select') {
      e.preventDefault();
      this.start(this.tool, { kind: 'handle', axis: handle, press: px, shift: e.shiftKey });
    }
    this.canvas.setPointerCapture(e.pointerId);
  }

  private pointerMove(e: PointerEvent): void {
    const px = this.at(e);
    this.lastPx = px;
    if (this.transform) return;
    const held = buttonBit(selectButton(this.ctx.keymap()));
    if (this.drag) {
      const d = this.drag;
      const step = d.move(px);
      if (step === 'wait') return; // still a click: the view stays put
      if (step === 'press') {
        // Past it with no orbit (emulate off): an ordinary press of the select button from where it began, Alt held.
        this.drag = null;
        this.selectPress(d.e, d.at);
        return this.pointerMove(e);
      }
      const [dx, dy] = step;
      const v = this.viewport;
      if (d.roles.drag === 'orbit') {
        v.orbit = orbitBy(v.orbit, dx, dy);
        this.named = false;
      } else {
        v.orbit = panBy(v.orbit, dx, dy, v.cssSize[1]);
      }
      this.moved();
      return;
    }
    if (this.annotate.busy) {
      if (e.buttons & held) {
        this.annotate.move(px);
        this.showStroke();
      }
      return;
    }
    if (this.loftGrab && this.stationPick) {
      if (!(e.buttons & held)) return;
      if (!this.loftGrab.moved && isClick(this.loftGrab.press, px)) return;
      this.loftGrab.moved = true;
      this.stationPick.drag(px, { shift: e.shiftKey, ctrl: ctrlHeld(e) });
      return;
    }
    if (this.down && e.buttons & held && this.tool === 'measure' && !this.picks.active && !this.stationPick) {
      // Past a click's few pixels a measure press is a drag: from the press's point to the pointer's, drawn live.
      if (!this.measureDrag && isClick(this.down.px, px)) return;
      const ctrl = ctrlHeld(e);
      this.measureDrag ??= { from: this.landAt(this.down.px, ctrl) };
      this.dragMeasureTo(px, ctrl);
      return;
    }
    if (e.buttons & (held | 4) && this.press.move(px, { ctrl: ctrlHeld(e), shift: e.shiftKey })) return;
    if (e.buttons === 0) {
      this.stationPick?.hover(px);
      this.toolPointer.hovered(px, { ctrl: ctrlHeld(e), shift: e.shiftKey });
      const handle = this.gizmo.setHover(this.handleUnder(px));
      if ([this.planeGizmo.hover(px), this.pull.hover(px), handle, this.edit.hoverAt(px)].some(Boolean)) this.viewport.invalidate();
      this.tip.moved(px);
    }
  }

  private pointerUp(e: PointerEvent): void {
    const px = this.at(e);
    const sel = selectButton(this.ctx.keymap());
    if (this.drag) {
      const d = this.drag;
      this.drag = null;
      if (this.canvas.hasPointerCapture(e.pointerId)) this.canvas.releasePointerCapture(e.pointerId);
      const was = d.up();
      if (was === 'moved') return this.tellView();
      if (was === 'loop' || was === 'loopAdd') return this.edit.loopAt(d.at, was === 'loopAdd');
      if (was === 'cursor') return void this.ctx.actions.run('cursor.place', this.mode, d.at); // at the press (cursor-actions.ts)
      if (was === 'select') {
        // The select button shares its button with a drag here; let go in place, it is an ordinary click.
        this.selectPress(d.e, d.at);
        return this.pointerUp(e);
      }
      const idle = !this.transform && !this.measureDrag && !this.loftGrab;
      if (rightClickOpens({ click: was, down: d.at, up: px, idle }) && !this.toolPointer.menued(px)) this.modelMenus.open(px);
      return;
    }
    if (this.annotate.busy) {
      if (this.canvas.hasPointerCapture(e.pointerId)) this.canvas.releasePointerCapture(e.pointerId);
      // The release keeps the stroke, or the erase; any other button calls it off.
      if (e.button === sel) {
        this.annotate.move(px);
        this.finishStroke();
      } else this.dropStroke();
      return;
    }
    if (this.down && (this.tool === 'measure' || this.picks.active || this.stationPick)) {
      const down = this.down;
      this.down = null;
      if (this.canvas.hasPointerCapture(e.pointerId)) this.canvas.releasePointerCapture(e.pointerId);
      const grab = this.loftGrab;
      this.loftGrab = null;
      if (grab?.moved) {
        // The release keeps the loft drag; any other button calls it off.
        this.stationPick?.drop(e.button === sel);
        return;
      }
      if (grab) {
        // A press on a ring or dot that didn't move is never a click: only a click on empty ground adds one.
        this.stationPick?.drop(false);
        return;
      }
      if (this.measureDrag) {
        // The release ends the drag where it is.
        if (e.button === sel) this.dragMeasureTo(px, ctrlHeld(e));
        this.measureDrag = null;
        return;
      }
      if (e.button !== sel || this.transform || !isClick(down.px, px)) return;
      if (this.picks.active) this.picks.click(px);
      else if (this.stationPick) this.stationPick.click(this.viewport.ray(px));
      else this.measureClick(px, ctrlHeld(e));
      return;
    }
    if (this.press.up(px, e.button, e.shiftKey) && this.canvas.hasPointerCapture(e.pointerId)) this.canvas.releasePointerCapture(e.pointerId);
  }

  private wheel(e: WheelEvent): void {
    e.preventDefault();
    if (this.transform) return this.extras.wheel(e); // a proportional move's reach
    if (e.deltaY === 0) return;
    const px = this.at(e);
    if (this.toolPointer.wheeled(px, e.deltaY, e.deltaMode)) return; // loop cut's count, over an edge
    const o = wheelOrbit(e, px, { viewport: this.viewport, keymap: this.ctx.keymap(), toMouse: this.ctx.zoomToMouse?.() ?? true, surface: (r) => surfaceAt(this.landing(), r)?.point ?? null });
    if (!o) return;
    this.viewport.orbit = o;
    this.moved();
    this.tellView();
  }

  /** The part under `px` in words, with its prop's standing and what it belongs to; null over none. */
  private nameUnder(px: readonly [number, number]): string | null {
    const id = hitsAt(this.scene, this.viewport.ray(px))[0];
    const label = id === undefined ? null : labelOf(this.host, id);
    if (id === undefined || label === null) return null;
    const of = this.things.words(id, (x) => labelOf(this.host, x) ?? '');
    return [labelWithProp(label, this.host.companion, id, this.ctx.libraries?.status?.bind(this.ctx.libraries)), of].filter(Boolean).join(', ');
  }

  // ------------------------------------------------------------ keys and G/R/S

  /**
   * tool.cancel (Esc by default, through the registry): the first of these the view has is called off, and true. The
   * problem markers go (unless a box is under way, which goes first); a stroke or erase under way is dropped; a box being
   * drawn or B's wait; the measure's points or Set scale…; the loft, mid-drag putting the cross-section back. False when
   * none is there (an open hull tool's panel is next: model-workspace.ts). Last, one goes out of the group one is inside of.
   */
  cancelTool(): boolean {
    if (this.transform) return false;
    if (escapeClearsMarkers({ markers: this.markerCount, inField: false, transforming: false, boxing: this.press.busy })) this.showMarkers([]);
    else if (this.annotate.busy) this.dropStroke();
    else if (this.press.cancel()) return true;
    else if (this.picks.active) this.picks.end();
    else if (this.measure.points.length > 0) this.clearMeasure();
    else if (this.stationPick && this.loftGrab) {
      this.loftGrab = null;
      this.down = null;
      this.stationPick.drop(false);
    } else if (this.stationPick) this.stationPick.cancel();
    // Out of the group one is inside of, one level: the group is picked whole.
    else if (this.things.within !== null && this.mode === 'object') this.ctx.selection.set(this.things.out() ?? []);
    else return false;
    return true;
  }

  key(e: KeyboardEvent): boolean {
    if (this.landingKeys.takes(e)) return true;
    const s = this.transform;
    if (!s) {
      // tool.cancel's key runs through the registry (cancelTool), and loft.remove's X and Delete in the loft layer.
      if (isField(e.target) || !this.edit.key(e)) return false;
      this.marks.userActed();
      return true;
    }
    e.preventDefault();
    this.marks.userActed();
    const route = transformKeyRoute({ code: e.code, ctrl: e.ctrlKey, shift: e.shiftKey, alt: e.altKey, meta: e.metaKey }, s, this.ctx.keymap(), true);
    if (typeof route === 'object') this.extras.key(route.extra);
    else if (route === 'session') this.showTransform();
    else if (route === 'snap') this.resnap(true, e.shiftKey);
    else if (route === 'confirm') void this.confirm();
    else if (route === 'cancel') this.cancel();
    return true;
  }

  keyUp(e: KeyboardEvent): void {
    if (this.transform && SNAP_CODES.includes(e.code)) this.resnap(e.ctrlKey, e.shiftKey);
  }

  /** Ctrl went down or up: the change snaps, or stops snapping, at once, without waiting for the pointer to move. */
  private resnap(ctrl: boolean, shift: boolean): void {
    const s = this.transform;
    if (!s || !this.lastPx) return;
    if (this.handleDrag && !this.handleDrag.moved) return; // the handle was pressed, not dragged yet: nothing to snap
    s.pointer(this.lastPx, { ctrl, shift });
    this.showTransform();
  }

  /**
   * Starts a move, turn or resize of the selected parts that can be, or in edit mode of the pick (never the whole
   * part). From G, R or S the pointer drives it from where it is; from a drag (`drag`) it starts at the press and ends
   * at the release, locked to a handle's axis or, for a tweak, free.
   */
  start(mode: TransformMode, drag?: DragStart): void {
    if (this.edit.on) return this.startElements(mode, drag);
    // Copies are made of all of it; a move names what doesn't follow by itself, and one piece of a turret only the turret.
    const selection = this.ctx.selection;
    const sel = this.dup ? selection.whole : pieceNow(selection) !== 'whole' ? selection.ids : selection.moving;
    if (sel.length === 0) {
      // A selected picture moves as a part does, about its centre; with none, what else is picked (session-subject.ts).
      const p = this.selectedPlane();
      if (p && !p.shown) return;
      const s = p ? (p.locked ? { refused: TEXT.reference.lockedTip } : planeSubject(this.host, p, this.ctx.status, [this.refPlanes, this.sketchLines])) : (subjectSource()?.begin({ tool: mode, copies: !this.dup ? 'none' : this.dup.linked ? 'linked' : 'own' }) ?? null);
      if (s && 'refused' in s) return void this.ctx.status(s.refused, 'problem');
      if ((this.subject = s)) this.begin(mode, [], this.subject.pivot, drag, this.subject.even, this.subject.turns ? { turns: this.subject.turns } : {});
      return;
    }
    const d = this.host.design;
    const { ok, refused } = movableIds(d, sel);
    if (ok.length === 0) {
      const label = labelOf(this.host, refused[0]!);
      if (label !== null) this.ctx.status(TEXT.cantMove(label), 'problem');
      return;
    }
    const plan = this.partsPlan(pivotKindFor(this.ctx.choices.pivot, mode, drag?.kind === 'handle'), ok);
    if (!plan) return;
    const [m, ids, pivot, from, even, more] = pieceBegin(mode, ok, plan, drag, d, selection, this.ctx.choices.pivot);
    // Core takes a hull's lines with it, locked ones too: drawn so while it moves.
    const lines = this.dup || more.piece || selection.alone ? [] : this.things.linesOf(selection.ids);
    this.begin(m, ids, pivot, from, even, lines.length ? { ...more, carried: new Map(lines.map((id) => [id, this.things.mainOf(id)])) } : more);
  }

  /** The header's pivot for parts `ok` (pivot.ts partsPivot): the selection's center unless the choice says otherwise. */
  partsPlan(kind: PivotKind, ok: readonly number[]): PivotPlan | null {
    return partsPivot(kind, { ids: ok, boxOf: (ids) => this.scene.pickBox(ids), active: this.ctx.selection.active, cursor: this.host.cursor, leads: () => this.things.leads(ok, this.ctx.selection.alone) });
  }

  /**
   * Shift+D or Alt+D (`linked`), as Blender's: the selected parts' copies follow the pointer at once, as G moves parts,
   * drawn beside the parts (ShipScene.setCopyPreview); a click or Enter puts them down as one undo step, the copies
   * selected, and Esc or a right click makes none. Copies of parts that can't be moved are not made.
   */
  duplicate(linked: boolean): void {
    if (this.transform || this.edit.on || (!this.ctx.selection.ids.length && this.selectedPlane())) return;
    this.dup = { linked };
    this.start('move');
    if (!this.transform) this.dup = null;
  }

  /**
   * G, R, S, a handle drag or a tweak on edit mode's pick (points, edges or faces): the same session as on parts, about
   * the picked points' median, previewed by moving the part's drawn points and the overlay (ElementPreview, no core
   * call), both halves with live symmetry on. A tweak on the far half runs there and is mirrored onto the pick (tweakSide).
   * Nothing picked: nothing happens, as in Blender.
   */
  startElements(mode: TransformMode, drag?: DragStart): void {
    const sel = this.edit.selection;
    const plan = sel && elementsPivot(pivotKindFor(this.ctx.choices.pivot, mode, drag?.kind === 'handle'), { sel, cursor: this.host.cursor });
    const elements = sel?.elements();
    if (!sel || !plan || !elements) return;
    const { pivot, flip } = tweakSide(plan.center, this.edit.mirror(), drag?.kind === 'tweak' && drag.far === true);
    this.elements = new ElementDrag({ part: sel.part, t: sel.topology, elements, points: sel.pointIndices(), flip, islands: plan.islands, edit: this.edit, proportional: () => this.ctx.choices.proportional, on: () => ({ design: this.host.design, companion: this.host.companion }) });
    this.begin(mode, [sel.part], pivot, drag, false, plan.note ? { note: plan.note } : {});
  }

  /** Shift+V: the picked points or edges slide along what is beside them, a session as startElements'. */
  slide(): void {
    if (this.transform) return;
    this.startElements('move');
    const refused = this.extras.slide();
    if (refused) {
      this.cancel();
      refused();
    } else this.showTransform();
  }

  /** E on edges or faces of the pick: they follow the pointer from the pick's median, as G moves (Blender's Extrude), faces straight out until an axis is chosen. */
  extrude(what: Extruded): void {
    const sel = this.edit.selection;
    const pivot = sel?.pivot();
    if (this.transform || !sel || !pivot) return;
    const run = (this.extruding = extrudeRun(sel, what));
    this.begin('move', [sel.part], pivot, undefined, false, { called: TEXT.extrude.step, ...('way' in run ? { along: run.way } : {}) });
  }

  /**
   * Starts the session on `ids` about `pivot`, from a key at the pointer or from a drag (dragFields says how a handle or
   * a tweak locks and measures it). `even`: the thing moved resizes evenly only (a picture).
   */
  private begin(mode: TransformMode, ok: readonly number[], pivot: api.Vec3, drag?: DragStart, even = false, more: Pick<TransformStart, 'each' | 'note' | 'piece' | 'carried' | 'turns' | 'along' | 'called'> = {}): void {
    const v = this.viewport;
    const ftPerPx = v.feetPerPixelAt(pivot);
    let { right, up, toward } = v.basis();
    if (this.named) [right, up, toward] = [snapToAxis(right), snapToAxis(up), snapToAxis(toward)];
    const [w, h] = v.cssSize;
    const startPx = drag?.press ?? this.lastPx ?? [w / 2, h / 2];
    this.tip.hide();
    // A tweak starts once the press has gone past a click's 3 px, so it has moved already.
    this.handleDrag = drag ? { axis: drag.kind === 'handle' ? drag.axis : null, pivot, press: drag.press, moved: drag.kind === 'tweak' } : null;
    this.transform = new TransformSession({
      mode,
      ids: ok,
      pivot,
      viewRight: right,
      viewUp: up,
      viewToward: toward,
      ftPerPx,
      pivotPx: v.project(pivot),
      startPx,
      units: this.ctx.units(), snapFt: this.ctx.gridSnap().snapFt,
      ...dragFields(mode, drag, ftPerPx, [w, h]),
      frames: this.frames(),
      even,
      ...more,
      ...this.extras.begin(mode, { ids: ok, pivot, more, extruding: this.extruding, copies: this.dup !== null }),
    });
    document.body.dataset.state = 'transforming';
    this.host.tell({ type: 'busy', on: true });
    if (drag) this.grabDrag();
    else this.grabPointer();
    this.showTransform();
  }

  /**
   * While a session runs the window, not the canvas, takes the pointer: the preview keeps following over the project
   * list and the status bar, a left click anywhere but a header display toggle (passesGrab) confirms and a right click
   * cancels, and page controls see none of it. The click that ends the session is swallowed whole, so it opens nothing.
   */
  private grabPointer(): void {
    const move = (e: Event): void => {
      const px = this.at(e as PointerEvent);
      this.lastPx = px;
      this.transform?.pointer(px, { ctrl: (e as PointerEvent).ctrlKey, shift: (e as PointerEvent).shiftKey });
      this.showTransform();
    };
    const down = (e: Event): void => {
      const b = (e as PointerEvent).button; if (passesGrab(e.target)) return; // a header display toggle: the session goes on
      e.preventDefault();
      e.stopPropagation();
      this.tip.hide();
      if (b === 0) void this.confirm();
      else if (b === 2) this.cancel();
      else return;
      this.swallower.rest();
    };
    this.ungrab = grabWindow({ pointermove: move, pointerdown: down });
  }

  /**
   * A handle drag or a tweak, started by the select button: the window takes the pointer as for G, R and S, but the
   * select button's release confirms and another button's press (a second button while it is held) cancels. The pointer drives nothing until it is more than 3 px from
   * the press (isClick's radius), so a press and release in place moves nothing; the first move past it then carries
   * those 3 px at once, a step of 3 px of travel. Shift held gives fine steps; on a scale box it changes no lock (D1).
   */
  private grabDrag(): void {
    const move = (e: Event): void => {
      const pe = e as PointerEvent;
      const drag = this.handleDrag;
      if (!drag) return;
      if (otherButtonHeld(pe.buttons, selectButton(this.ctx.keymap()))) {
        // Another button pressed while the select button is held comes as a move with a second button down.
        e.preventDefault();
        e.stopPropagation();
        this.cancel();
        this.swallower.rest();
        return;
      }
      const px = this.at(pe);
      this.lastPx = px;
      if (!drag.moved && isClick(drag.press, px)) return;
      drag.moved = true;
      this.transform?.pointer(px, { ctrl: pe.ctrlKey, shift: pe.shiftKey });
      this.showTransform();
    };
    const down = (e: Event): void => {
      // The select button is held, so any press here is another button's, and it cancels.
      e.preventDefault();
      e.stopPropagation();
      this.cancel();
      this.swallower.rest();
    };
    const up = (e: Event): void => {
      e.preventDefault();
      e.stopPropagation();
      if ((e as PointerEvent).button === selectButton(this.ctx.keymap())) void this.confirm();
      else this.cancel();
      this.swallower.rest(true);
    };
    this.ungrab = grabWindow({ pointermove: move, pointerdown: down, pointerup: up, pointercancel: () => this.cancel() });
  }

  private showTransform(): void {
    const s = this.transform;
    if (!s) return;
    const el = this.elements;
    if (this.subject) this.subject.preview(s.matrix());
    else if (this.dup) this.scene.setCopyPreview(s.ids, s.matrix());
    else if (this.extruding) showExtrude(this.edit, this.extruding, pulledBy(s), this.drawn);
    else if (el && this.edit.bodyDrag.on) this.edit.bodyDrag.to(el.confirmed(s).edits); // a body's own points, lines and areas
    else if (el) {
      const { preview, way, folds } = el.now(s);
      const pos = preview.positionsTo(way);
      this.tilesFor([el.o.part], false);
      const folded = folds && foldedNow(folds, el.o.t, pos);
      this.scene.setElementPreview(el.o.part, pos, folded?.cuts);
      this.edit.previewPositions(pos, preview.movedSides(), folded);
    } else {
      if (s.mode === 'scale' && !s.piece) this.tilesFor(s.ids, true);
      showMoved(this.scene, this.host.design, s, this.host.companion);
    }
    this.extras.show(s);
    this.ctx.status(s.status());
    this.viewport.invalidate();
  }

  /** Tells the scene which faces keep the size of their tiles in this session: core is asked once. */
  private tilesFor(ids: readonly number[], scaled: boolean): void {
    if (this.tiled === this.transform) return;
    this.tiled = this.transform;
    try {
      this.scene.setTiles(api.tiledFaces(this.host.design, this.host.companion, ids, scaled));
    } catch (err) {
      // The drag shows them stretched then; the edit is the same.
      noAnswer('the tiles that keep their size', err);
    }
  }

  /** Ends the session; the parts are drawn where the design has them, or left previewed with `keep`. */
  private end(keep = false, busyOff = true): TransformSession | null {
    const s = this.transform;
    if (!s) return null;
    this.transform = null;
    this.handleDrag = null;
    const el = this.elements;
    this.elements = null;
    const subject = this.subject;
    this.subject = null;
    const dup = this.dup;
    this.dup = null;
    const ex = this.extruding;
    this.extruding = null;
    this.gizmo.setHover(null); // the pointer may have left the handle it pressed; the next move finds the one under it
    if (busyOff) this.host.tell({ type: 'busy', on: false });
    this.ungrab();
    this.ungrab = () => undefined;
    if (!keep) {
      if (subject) subject.preview(null);
      else if (dup) this.scene.setCopyPreview([], null);
      else if (ex) endExtrude(this.edit, ex, this.drawn);
      else if (el) this.dropElementPreview(el.o.part);
      else dropMoved(this.scene, s.drawnIds);
    }
    this.extras.end();
    this.ctx.status('');
    document.body.dataset.state = 'ready';
    this.viewport.invalidate();
    return s;
  }

  private async confirm(): Promise<void> {
    if (this.transform) await this.landingKeys.during(() => this.putDown());
  }

  private async putDown(): Promise<void> {
    const host = this.host;
    // The preview stays until the edit's own step clears it, just before the parts are rebuilt where the design now has
    // them (a preview left on the rebuilt meshes would move them twice).
    this.release();
    const el = this.elements;
    const subject = this.subject;
    const dup = this.dup;
    const ex = this.extruding;
    // busy stays on until the edit is posted: the port keeps order, so the user's move lands before a waiting Claude call.
    const s = this.end(true, false);
    if (!s) return;
    if (subject) {
      // One step for the whole drag or G, R, S: it stays previewed until the answer.
      await postConfirmed(host, s, this.ctx.status, () => undefined, (_h, x) => (x.isIdentity() && !dup ? Promise.resolve() : subject.commit(x.matrix()).then(() => undefined)));
      return subject.preview(null), this.viewport.invalidate();
    }
    if (dup) return putCopies({ ctx: this.ctx, things: this.things, shown: this.shown, hold: (h) => (this.held = h), letGo: (h) => { if (this.held === h) this.release(); } }, host, s, dup.linked);
    // It stays drawn until Extrude's step (or its refusal) comes back.
    if (ex) return postConfirmed(host, s, this.ctx.status, () => undefined, (_h, x, status) => confirmExtrude(this.edit, ex, pulledBy(x), status)).finally(() => endExtrude(this.edit, ex, this.drawn));
    const held = { ids: s.drawnIds, sent: false, ...(el ? { element: el.o.part } : {}) };
    this.held = held;
    let post: Parameters<typeof postConfirmed>[4];
    if (el) {
      const { edits, moves } = el.confirmed(s);
      // Where the picked points go, so the pick follows them through this move's step, its undo and its redo.
      if (!s.isIdentity()) this.edit.moves.expect(moves, host.mark);
      // The edit is built inside the post: handEdits can refuse it (a linked copy turned to a slant), and the refusal
      // must reach the status bar with busy going off and the preview dropped below, as a refusal from the step does.
      post = (h, x, status) => (x.isIdentity() ? Promise.resolve() : commitEditsOrReport(h, this.edit.body.step(x.label()), () => this.edit.body.commits(edits()), this.edit.body.putBack(status)).then(() => undefined));
    } else post = (h, x, status) => commitOrReport(h, x, status, undefined, this.shown.watchLeft(x.ids));
    if (!el) this.lastTransform = noteTransform(s, this.ctx.actions) ?? this.lastTransform;
    const done = postConfirmed(host, s, this.ctx.status, () => {
      held.sent = true;
    }, post);
    await done;
    // A refusal or no move at all: no step came, so the parts go back to where the design has them.
    if (this.held === held) {
      this.release();
      if (el) this.edit.moves.drop();
    }
  }

  /** Draws the held parts, the held points or the held copies where the design has them. */
  private release(): void {
    const h = this.held;
    if (!h) return;
    this.held = null;
    if (h.copy) this.scene.setCopyPreview([], null);
    else if (h.element !== undefined) this.dropElementPreview(h.element);
    else dropMoved(this.scene, h.ids);
    this.viewport.invalidate();
  }

  /** Puts part `part`'s drawn points, and edit mode's overlay, back where the design has them. */
  private dropElementPreview(part: number): void {
    this.scene.setElementPreview(part, null);
    this.edit.bodyDrag.end(), this.edit.previewPositions(null);
  }

  private cancel(): void {
    this.end();
  }

  private dropPointer(): void {
    this.cancel();
    this.dropPress();
  }

  /** Forgets a press still held on the canvas: an orbit, a loop press or edit mode's box, which picks nothing. */
  private dropPress(): void {
    this.drag = null;
    this.down = null;
    if (this.loftGrab) this.stationPick?.drop(false);
    this.loftGrab = null;
    this.measureDrag = null;
    this.dropStroke();
    this.edit.cancelGestures();
    this.press.cancel();
  }

  /**
   * Select Linked at the pointer: Material (every slot the active part shows), then each slot by its palette name.
   * The choice replaces the selection, keeps the active part active and says how many parts share it. No undo step.
   */
  openLinked(): void {
    const px = this.lastPx ?? [this.viewport.cssSize[0] / 2, this.viewport.cssSize[1] / 2];
    this.toolMenuShown = false;
    showLinkedMenu(this, { menu: this.menu, ctx: this.ctx, shown: this.shown }, px);
  }

  /** The tool menu at the pointer (Shift+Space): shared tools, then the active Interior job's tools or the mode's hull tools. */
  openToolMenu(): void {
    const px = this.lastPx ?? [this.viewport.cssSize[0] / 2, this.viewport.cssSize[1] / 2];
    const mode = this.mode;
    const interior = mode === 'object' && interiorShows() ? interiorNow()?.ctx.jobs.interior.now : undefined;
    const object = !interior && mode === 'object' ? { object: this.modelMenus.state() } : {};
    const choices = grayedBy(toolMenuChoices({ loft: this.loftOpens, handles: !this.handlesOff, ...(interior ? { interior } : { hull: mode }), ...object }, this.ctx.keymap()), (a) => this.ctx.actions.available(a, mode));
    this.menu.show(this.element, px, TEXT.tools.menu, choices, (c) => void this.ctx.actions.run(toolMenuAction(c.id), mode));
    this.toolMenuShown = true;
  }

  /** Sets (or clears, with null) the loft as a tool the menu and the shelf can open; see `loftTool`. */
  setLoftTool(tool: ModelTools | null): void {
    this.loftTool = tool;
    this.loftToolChanged();
  }

  /** Whether the loft can open now: in object mode. */
  get loftOpens(): boolean {
    return this.loftTool?.can() ?? false;
  }

  /** Opens the loft, where it can open. */
  openLoft(): void {
    if (this.loftOpens) this.loftTool?.open();
  }

  /** Calls `fn` when the loft's availability may have changed (its tools lent, edit mode on or off). */
  onLoftTool(fn: () => void): () => void {
    this.loftToolListeners.add(fn);
    return () => void this.loftToolListeners.delete(fn);
  }

  private loftToolChanged(): void {
    this.modelMenus.changed();
    for (const fn of [...this.loftToolListeners]) fn();
  }

  // ------------------------------------------------------------ reference pictures

  /** The selected reference picture as the companion has it now, or null. */
  selectedPlane(): api.ReferencePlane | null {
    return planeOf(this.host.companion, this.ctx.references.id);
  }

  /** Draws the companion's pictures, the selected one's frame amber, and the shown sketches over them and in the view. */
  private showReferences(): void {
    const planes = this.host.companion.references;
    this.refPlanes.sync(planes, this.ctx.references.id);
    this.sketchLines.sync(this.host.companion.sketches, planes);
    this.element.dataset.sketchStrokes = String(this.sketchLines.count); // read by the smoke test
    // Read by the smoke test: the planes drawn, and the one selected.
    this.element.dataset.references = String(this.refPlanes.count);
    this.element.dataset.referenceSelected = this.ctx.references.id ?? '';
    this.viewport.invalidate();
  }

  /** Set scale…'s two clicks on picture `id` (click-picks.ts); it takes the measure tool's place while they are asked for. */
  pickOnPlane(id: string, done: (pair: UvPair | null) => void): void {
    this.picks.end();
    if (this.tool === 'measure') this.setTool('move');
    this.picks.onPlane(id, done);
  }

  /** A tool that waits for clicks has begun: Measure, Annotate or the Eraser, which would take them all, lets go. */
  toolBegun(): void {
    if (this.tool === 'measure' || this.tool === 'annotate' || this.tool === 'eraser') this.setTool('move');
  }

  /** The status bar was Preview's and is empty now: a Measure that runs says again where it is. */
  remindMeasure(): void {
    if (this.tool === 'measure') this.showMeasure();
  }

  /** The next click in the view goes to `done`, as for a place a menu entry asks for; `prompt` says what it is for. */
  clickOnce(prompt: string, done: (px: [number, number]) => void): void {
    this.picks.next(prompt, done);
  }

  /** Nobody waits for that click any more. */
  clickOff(): void {
    this.picks.end();
  }

  /** Where a thing stands that a click at `px` puts there (landing.ts floorAlong), `skip` passed through: the thing itself. */
  floorUnder(px: readonly [number, number], skip: readonly number[]): api.Vec3 | null {
    return floorAlong(this.scene, this.viewport.ray(px), new Set([...this.shown.snapSkip(), ...skip]));
  }

  /**
   * The loft panel's clicks and drags: with `input`, a left click in the view (not a drag) gives its click the pointer's
   * ray instead of picking, a press on one of its rings or dots drags it, no handles show, X or Delete over a ring goes
   * to its remove, and Esc in the view to its cancel; null gives the clicks back.
   */
  pickStations(input: LoftInput | null): void {
    if (this.loftGrab) this.stationPick?.drop(false);
    this.loftGrab = null;
    this.stationPick = input;
    if (input) this.element.dataset.stationPick = '1'; // read by the smoke test
    else delete this.element.dataset.stationPick;
    this.viewport.invalidate();
  }

  /** Calls off the clicks asked for, if any are. */
  endScalePick(): void {
    this.picks.end();
  }

  /** Clears Set scale…'s marks once its length is in (or called off). */
  clearScaleMarks(): void {
    if (this.picks.active) return;
    this.measureOverlay.show(this.measure.points, measureWords(this.measure, this.host.design, this.ctx.units()));
    this.viewport.invalidate();
  }

  /**
   * Align to view: the selected picture turned to face the camera, keeping its centre; one companion edit. Its view
   * becomes a chosen one unless the camera already sits on that view.
   */
  async alignToView(): Promise<void> {
    const p = this.selectedPlane();
    if (!p || this.transform) return;
    if (p.locked) return void this.ctx.status(TEXT.reference.lockedTip, 'problem');
    const { right, up } = this.viewport.basis();
    // On a named view the camera's vectors are world axes; snapped, so the picture lands on that view's frame.
    const [r, u] = this.named ? [snapToAxis(right), snapToAxis(up)] : [right, up];
    try {
      const next = planeTurnedTo(p, r, u);
      if (next) await this.host.companionEdit(api.setReference(next));
    } catch (err) {
      this.ctx.status(bare(err), 'problem');
    }
  }

  // ------------------------------------------------------------ the measure tool

  /** Shows the measure tool's points and readout, and says where it is in the status bar. */
  private showMeasure(): void {
    const words = measureWords(this.measure, this.host.design, this.ctx.units());
    this.measureOverlay.show(this.measure.points, words);
    const n = this.measure.points.length;
    // Read by the smoke test: the points and the readout.
    this.element.dataset.measure = JSON.stringify({ points: this.measure.points, ...words });
    this.ctx.status(n === 0 ? TEXT.measure.start : n === 1 ? TEXT.measure.second : [words.distance, words.angle].filter(Boolean).join('  '));
    this.viewport.invalidate();
  }

  /** Clears the measure tool's points: Esc, leaving the tool, or a new design. No undo step either way. */
  clearMeasure(): void {
    this.measureDrag = null;
    if (this.measure.points.length === 0 && this.measureOverlay.shown === 0) return;
    this.measure.clear();
    this.measureOverlay.show([], { distance: null, angle: null });
    delete this.element.dataset.measure;
    this.viewport.invalidate();
  }

  /** Where a press at `px` lands (landing.ts): the measure tool's points and the 3D cursor's Shift+right-click. */
  landAt(px: readonly [number, number], ctrl: boolean): api.Vec3 | null {
    return landingAt(this.landing(), px, ctrl);
  }

  private readonly landing = (): LandingView => ({ viewport: this.viewport, scene: this.scene, refPlanes: this.refPlanes, skip: this.shown.snapSkip(), references: this.host.companion.references, design: this.host.design, gridFt: this.ctx.gridSnap().gridFt });

  /** What the pointer can snap to (SessionExtras.targetsFor), and the view's one mark on it: a move's, or the open knife's. */
  snapTargets(moving: SnapMoving, only?: number): SnapTargets {
    return this.extras.targetsFor(moving, only);
  }
  get snapMark(): SnapMark {
    return this.extras.mark;
  }

  /** A measure click at `px` (landAt). Where even that finds nothing, the points stay and the status bar says so. */
  private measureClick(px: [number, number], ctrl: boolean): void {
    const at = this.landAt(px, ctrl);
    if (at === null) return void this.ctx.status(missedText(ctrl));
    this.measure.click(at);
    this.showMeasure();
  }

  /** The measure drag's line, from the press's point to where `px` lands, with its distance; nothing when either is nowhere. */
  private dragMeasureTo(px: [number, number], ctrl: boolean): void {
    const from = this.measureDrag?.from ?? null;
    const to = from ? this.landAt(px, ctrl) : null;
    if (!from || !to) return void this.ctx.status(missedText(ctrl));
    this.measure.drag(from, to);
    this.showMeasure();
  }

  // ------------------------------------------------------------ the drag handles

  setTool(tool: ViewTool): void {
    // Leaving the measure tool clears it, as Blender's rulers go when they aren't kept.
    if (this.tool === 'measure' && tool !== 'measure') this.clearMeasure();
    if (tool !== this.tool) this.dropStroke();
    this.tool = tool = storedToolAfter(this.tool, tool, this.handlesOff);
    this.toolbarShows(), this.viewport.invalidate();
    this.ctx.status(toolWords(tool, this.handlesOff));
  }

  // ------------------------------------------------------------ the Annotate tool

  /**
   * Where a drawing press at `px` draws: on the shown picture under it, in that picture's frame, else on the plane
   * through the orbit target facing the camera as it is at the press (Blender's placement "View"). Undefined when
   * neither can be had (a camera looking along that plane).
   */
  private annotateTarget(px: [number, number]): AnnotateTarget | undefined {
    const v = this.viewport;
    const hit = this.refPlanes.hit(v.ray(px), (p) => p.shown);
    const plane = hit ? this.host.companion.references.find((r) => r.id === hit.id) : undefined;
    if (plane) return { on: { reference: plane.id }, at: (q) => ReferencePlanes.onPlane(plane, v.ray(q))?.uv ?? null };
    const target = [...v.orbit.target];
    const toward = [...v.basis().toward];
    const at = (q: readonly [number, number]): api.Vec3 | null => {
      const r = v.ray([q[0], q[1]]);
      return facingAt(r.origin.toArray(), r.direction.toArray(), target, toward);
    };
    return at(px) ? { on: 'world', at } : undefined;
  }

  /** Shows the stroke drawn so far, in world feet. */
  private showStroke(): void {
    const live = this.annotate.live;
    const on = live?.on;
    let pts: api.Vec3[] | null = null;
    if (live && on === 'world') pts = live.points.map((p) => [p[0]!, p[1]!, p[2]!]);
    else if (live && on && on !== 'world') {
      const id = on.reference;
      const r = this.host.companion.references.find((x) => x.id === id);
      if (r) pts = live.points.map((p) => api.picturePoint(r, [p[0]!, p[1]!]));
    }
    this.sketchLines.showLive(pts);
    this.viewport.invalidate();
  }

  /** The release of a stroke or an erase: its one edit is sent; core's refusal (a locked sketch) goes to the status bar. */
  private finishStroke(): void {
    const v = this.viewport;
    try {
      const out = this.annotate.end(this.host.companion, (p) => (v.inFront(p) ? v.project(p) : null));
      this.sketchLines.showLive(null);
      this.viewport.invalidate();
      if (out.edit) this.host.companionEdit(out.edit).catch((err: unknown) => this.ctx.status(bare(err), 'problem'));
      else if (out.lockedKept) this.ctx.status(TEXT.sketch.lockedKept);
    } finally {
      // Off once the edit is posted: the port keeps order, so the stroke lands before a waiting Claude call.
      this.host.tell({ type: 'busy', on: false });
    }
  }

  /** Calls off a stroke or an erase under way: nothing is drawn or erased. */
  private dropStroke(): void {
    if (!this.annotate.busy) return;
    this.annotate.cancel();
    this.host.tell({ type: 'busy', on: false });
    this.sketchLines.showLive(null);
    this.viewport.invalidate();
  }

  /** The tool acting now: the chosen one, but Select for Move, Rotate and Scale while the handles are off. The one reader of what shows. */
  get activeTool(): ViewTool {
    return actingTool(this.tool, this.handlesOff);
  }

  /** Calls `fn` after each change of the toolbar's tool, whether from its buttons, a key or the tool menu. */
  onToolChange(fn: () => void): void {
    this.toolListeners.push(fn);
  }

  private readonly toolListeners: (() => void)[] = [];

  /** Grays the shelf's buttons as the registry says, each by its tool's action (after each batch of registrations). */
  private grayShelf(): void {
    for (const b of this.toolbar.querySelectorAll<HTMLButtonElement>('button')) b.disabled = this.ctx.actions.available(SHELF_ACTIONS[b.dataset.tool as ViewTool], this.mode) !== true;
  }

  private toolbarShows(): void {
    this.element.dataset.tool = this.tool; // read by the smoke test
    for (const fn of this.toolListeners) fn();
    showTool(this.toolbar, this.activeTool); // Select shows while the handles are off
  }

  get handlesOff(): boolean {
    return this.handlesHeld.size > 0;
  }

  /**
   * Hides the handles for `who` (Surface while it shows, Interior while one of its tools is open, an open hull tool), or takes that back: they are off
   * while either wants them so. None drawn or pressed, drags always box, Move, Rotate and Scale act as Select; G, R and S work.
   */
  setHandlesOff(who: HandlesOwner, off: boolean): void {
    if (off === this.handlesHeld.has(who)) return;
    const was = this.handlesOff;
    if (off) this.handlesHeld.add(who);
    else this.handlesHeld.delete(who);
    if (was === this.handlesOff) return;
    this.ctx.status.swap?.(toolWords(this.tool, was), toolWords(this.tool, this.handlesOff)); // what a drag does changes with the tab
    this.press.cancel(); // a press held across the switch is dropped
    this.toolbarShows(), this.viewport.invalidate();
  }

  /** Where the handles are drawn, and which (press.ts's handlePlace): at the header's pivot (pivot.ts). */
  handlePlace(): HandleSpot | null {
    const off = !this.viewport.webgl || this.picks.active || this.stationPick !== null;
    const sel = this.edit.on ? this.edit.selection : null;
    const edit = sel && { pivot: () => elementsPivot(this.ctx.choices.pivot, { sel, cursor: this.host.cursor })?.center ?? null };
    return handlePlace({ tool: this.tool, handlesOff: this.handlesOff, off, session: this.transform, drag: this.handleDrag, edit, object: () => this.objectPivot(), frame: () => (this.ctx.choices.orientation === 'local' && this.otherSpot() ? axesOf(this.otherSpot()!.frame) : firstFrame(this.ctx.choices.orientation, this.viewState())) });
  }

  /** The frames the header's Orientation gives for the selection or pick now (orientation.ts viewFrames). */
  frames = (): OrientationFrames => (this.subject && this.ctx.choices.orientation === 'local' ? { first: { kind: 'local', frame: axesOf(this.subject.frame) }, second: { kind: 'global', frame: GLOBAL_FRAME } } : viewFrames(this.ctx.choices.orientation, this.viewState()));
  private viewState = (): Parameters<typeof viewFrames>[1] => ({ editing: this.edit.on, edit: this.edit.on ? this.edit.selection : null, companion: this.host.companion, selection: this.ctx.selection });

  /** Where the handles of what is picked and is no part stand (session-subject.ts); null while a part or a picture is. */
  private otherSpot(): ReturnType<SubjectSource['spot']> {
    const { tool } = this;
    return this.edit.on || this.ctx.selection.ids.length || this.selectedPlane() || !(tool === 'move' || tool === 'rotate' || tool === 'scale') ? null : (subjectSource()?.spot(tool) ?? null);
  }

  /** Object mode's handles: at the header's pivot for the selected parts that can be moved, or a selected picture's center. */
  private objectPivot(): { pivot: api.Vec3; only: null } | null {
    // The handles stand at one place, whatever each part turns about: asked at every draw, so without the question what goes with what.
    const { selection, choices: { pivot } } = this.ctx;
    const other = this.otherSpot();
    return other ? { pivot: other.pivot, only: null } : objectHandleSpot({ ids: pieceNow(selection) !== 'whole' ? selection.ids : selection.moving, plane: this.selectedPlane(), movable: (ids) => movableIds(this.host.design, ids).ok, plan: (ok) => this.partsPlan(pivot === 'individual' ? 'median' : pivot, ok) });
  }

  /** The axis of the handle under `px`, or null: there is none there, or none shown. */
  private handleUnder(px: readonly [number, number]): HandleHit | null {
    if (this.transform || this.tool === 'measure' || this.tool === 'annotate' || this.tool === 'eraser' || this.toolPointer.coversHandles(px)) return null;
    const at = this.handlePlace();
    return at ? handleAt(actingTool(this.tool, this.handlesOff), px, layoutIn(this.viewport, at)) : null;
  }

  /** Sizes and places the handles for this draw (the viewport calls it with the camera placed). */
  private placeHandles(): void {
    this.scene.sizeMarkers((p) => this.viewport.feetPerPixelAt(p));
    drawHandles(this.gizmo, this.viewport, this.element, this.tool, this.handlePlace());
  }

  private listen(
    target: EventTarget,
    type: string,
    fn: (e: Event) => void,
    opts?: AddEventListenerOptions,
  ): void {
    target.addEventListener(type, fn, opts);
    this.offs.push(() => target.removeEventListener(type, fn, opts));
  }
}

export type { LoftInput } from './loft-input';

/** What the toolbar picks: the handles' tools, the measure tool, the Annotate tool or the Eraser. */
export type ViewTool = HandleTool | 'measure' | 'annotate' | 'eraser';

/** Core's message without the edit number it starts with. */
const bare = (err: unknown): string => (err instanceof Error ? err.message : String(err)).replace(/^edit [0-9]+( \([A-Za-z]+\))?: /, '');
